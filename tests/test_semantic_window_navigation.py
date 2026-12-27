from __future__ import annotations

from pathlib import Path


import pytest

from _pietto_cli_public import Run, check, project, run


# Populated from the binding plan before the pre-formatter audit.


def _located(result: Run) -> list[tuple[str, str, int, int]]:
    """Code, message, line and column of each diagnostic of a JSON check."""
    return [
        (d["code"], d["message"], d["location"]["line"], d["location"]["column"])
        for d in result.json["diagnostics"]
    ]


def _explained_types(directory: Path) -> dict[str, dict[str, tuple[str, str, str]]]:
    """Each relation's projections in `pietto explain main.pietto --format json`:
    type name, type kind and nullability by projection name."""
    explained = run("explain", "main.pietto", "--format", "json", cwd=directory)
    assert explained.code == 0
    return {
        relation["name"]: {
            item["name"]: (
                item["type"]["name"],
                item["type"]["kind"],
                item["type"]["nullability"],
            )
            for item in relation["projections"]
        }
        for relation in explained.json["metadata"]["relations"]
    }


@pytest.mark.parametrize(
    "call",
    (
        "lag(status)",
        "lead(status, 2)",
        "lag(None, 1, status)",
        "lead(status, 1, status)",
    ),
)
def test_an_enum_result_keeps_its_declaration_for_later_readers(
    tmp_path: Path, call: str
) -> None:
    """A lag or lead result has the type T binds to, the enum's declaration
    included, as a first_value result has, so a later relation may combine
    its column with a field of that enum. Before, the result named the enum
    without its declaration: `coalesce(previous, status)` was PIE-S2104 and
    the conditional PIE-S2105."""
    source = (
        "enum Status:\n    active\n    paused\n"
        "shape Row:\n    id: Int\n    status: Status\n    id_key = unique(id)\n"
        'source rows: Row = postgres.table("rows")\n'
        "table navigated:\n    from rows\n    select:\n        id\n        status\n"
        f"        previous = {call} window(\n            order by\n"
        "                id)\n"
        "query later:\n    from navigated\n    select:\n        id\n"
        "        v = coalesce(previous, status)\n"
        "        w = previous if previous is None else status\n"
    )
    assert _located(check(tmp_path, source)) == []
    types = _explained_types(tmp_path)
    # Only a non-null default over a non-null value gives a non-null result.
    nullability = "non_null" if call == "lead(status, 1, status)" else "nullable"
    assert types["navigated"]["previous"] == ("Status", "enum", nullability)
    assert [types["later"][name] for name in ("v", "w")] == [
        ("Status", "enum", "non_null"),
        ("Status", "enum", nullability),
    ]


def test_a_computed_column_of_an_earlier_relation_is_a_window_value(
    tmp_path: Path,
) -> None:
    """A computed column such as `v = m + 1` is a value of a later relation's `lag`,
    `lead`, `first_value`, `last_value` and `nth_value`, which give a column of
    its type, nullable but where the result is null only if the column, or a
    default, is: `lag(v, 0)`, `lag(v, 1, 0)` and `lag(m, 1, v)`. Before, these
    three were PIE-S2104 `value type must be concrete`."""
    window = "window(\n            order by\n                id)\n"
    calls = {
        "previous": ("lag(v)", "nullable"),
        "following": ("lead(v, 2)", "nullable"),
        "absent": ("lag(v, 1, None)", "nullable"),
        "first": ("first_value(v)", "nullable"),
        "last": ("last_value(v)", "nullable"),
        "nth": ("nth_value(v, 2)", "nullable"),
        "same": ("lag(v, 0)", "non_null"),
        "defaulted": ("lag(v, 1, 0)", "non_null"),
        "ahead": ("lead(v, 1, m)", "non_null"),
        "by_default": ("lag(m, 1, v)", "non_null"),
    }
    source = (
        "shape Row:\n    id: Int\n    m: Int\n    id_key = unique(id)\n"
        'source rows: Row = postgres.table("rows")\n'
        "table computed:\n    from rows\n    select:\n        id\n        m\n"
        "        v = m + 1\n"
        "query later:\n    from computed\n    select:\n        id\n"
        + "".join(
            f"        {name} = {call} {window}" for name, (call, _) in calls.items()
        )
        + "query grouped:\n    from computed\n    group by v\n    select:\n        v\n"
        "        n = count()\n        before = lag(v, 1, 0) window(order by v)\n"
        "    order by before, v\n"
    )

    assert _located(check(tmp_path, source)) == []
    assert _explained_types(tmp_path)["later"] == {
        "id": ("Int", "builtin", "non_null"),
        **{name: ("Int", "builtin", kind) for name, (_, kind) in calls.items()},
    }
    # The type still has to be that of the default.
    wrong = source.replace("lag(v, 1, 0)", 'lag(v, 1, "a")', 1)
    assert [item[:2] for item in _located(check(tmp_path, wrong))] == [
        (
            "PIE-S2104",
            "Invalid arguments for function lag: value and default must have the same "
            "exact type",
        )
    ]


# Phase 53 Slice 13 reader migration.


_ANY_WINDOW = """shape Order:
    id: Int
    amount: Int
    id_key = unique(id)
source orders: Order = postgres.table("orders")
source refunds: Order = postgres.table("refunds")
query q:
    from orders
    select:
        id
        w = {call} window(order by id)
"""


@pytest.mark.parametrize(
    "call",
    (
        "lag(any(r.id == 1 for r in refunds))",
        "lead(amount > 1, 1, any(r.id == 1 for r in refunds))",
        "first_value(any(r.id == 1 for r in refunds))",
        "nth_value(any(r.id == 1 for r in refunds), 2)",
    ),
)
def test_a_window_reads_an_any_test_in_a_file_and_not_in_a_project(
    tmp_path: Path, call: str
) -> None:
    """A project computes the value in a relation of the query's own, which takes
    no `any(...)`: the message names the longer queries."""

    source = _ANY_WINDOW.format(call=call)
    assert _located(check(tmp_path, source)) == []
    root = project(tmp_path, {"main.pietto": source})
    assert _located(run("check", "--project", root, "--format", "json")) == [
        (
            "PIE-S2103",
            "A window over computed values, or inside an expression, needs a query of "
            "its own, and a relation of a project's own query takes no `any` value: "
            "compute the values in one query, take the windows in another that reads it "
            "with `from`, and compute over them in a third",
            11,
            13,
        )
    ]


_LET_WINDOW = """shape Order:
    id: Int
    amount: Int
    status: Text
    id_key = unique(id)
source orders: Order = postgres.table("orders")
query q:
    from orders
    let k = {value}
    select:
        id
        w = {call} window(order by id)
"""


@pytest.mark.parametrize(
    ("value", "call", "expected"),
    (
        ("amount + 1", "first_value(k)", None),
        ("None", "lag(k)", ("lag", "value")),
        ("1", "last_value(k)", ("last_value", "value")),
        ("lower(status)", "nth_value(k, 2)", None),
        ('"x"', "lag(status, 1, k)", ("lag", "default")),
        ("amount + 1", "lead(id, 1, k)", None),
        # A `let` of a field is that field.
        ("amount", "lead(k, 1, k)", None),
    ),
)
def test_a_value_or_default_naming_a_let_without_a_field_is_refused_at_the_call(
    tmp_path: Path,
    value: str,
    call: str,
    expected: tuple[str, str] | None,
) -> None:
    """Such a value or default reads the `let` value written there, which reads
    no row, unlike `first_value(amount + 1)`: PIE-S2104 at the call, naming the
    `let`, in a single file and in a project, not PIE-S2102. A
    project relation over `k = None`, a binding of unknown type, still fails
    closed with PIE-S2333 (see PIE-S2103)."""

    source = _LET_WINDOW.format(value=value, call=call)
    located = (
        []
        if expected is None
        else [
            (
                "PIE-S2104",
                f"Invalid arguments for function {expected[0]}: {expected[1]} must be "
                "a direct field or Bool, Text, Int, Float, Decimal, or NULL literal, not the "
                "`let` name k",
                12,
                13,
            )
        ]
    )
    assert _located(check(tmp_path, source)) == located
    root = project(tmp_path, {"main.pietto": source})
    checked = run("check", "--project", root, "--format", "json")
    code, document = checked.code, checked.json
    assert (
        code,
        [
            (d["code"], d["message"], d["location"]["line"], d["location"]["column"])
            for d in document["diagnostics"]
        ],
    ) == (
        (
            1,
            [
                (
                    "PIE-S2333",
                    "Project relation semantic completion is unavailable: q",
                    7,
                    1,
                )
            ],
        )
        if value == "None"
        else (1 if located else 0, located)
    )


_JOINED_WINDOW = """shape Row:
    id: Int
    a: Int | None
    id_key = unique(id)
source s1: Row = postgres.table("s1")
source s2: Row = postgres.table("s2")
query q:
    from s1
    let o = s2
    inner join o on s1.id == o.id
{tail}"""


@pytest.mark.parametrize(
    ("tail", "expected"),
    (
        ("    select:\n        v = lag(o.a) window(order by o.id)\n", []),
        ("    select:\n        v = lead(s1.id, 1, o.a) window(order by o.id)\n", []),
        ("    select:\n        v = first_value(o.a) window(order by o.id)\n", []),
        ("    select:\n        v = nth_value(o.a, 2) window(order by o.id)\n", []),
        ("    select x = s1.id\n    qualify lag(o.a) window(order by o.id) > 1\n", []),
        (
            "    select:\n        v = lag(o.missing) window(order by o.id)\n",
            [("PIE-S2102", "Unknown field: o.missing", 12, 17)],
        ),
        (
            '    select:\n        v = lag(o.a, 1, "x") window(order by o.id)\n',
            [
                (
                    "PIE-S2104",
                    "Invalid arguments for function lag: value and default "
                    "must have the same exact type",
                    12,
                    13,
                )
            ],
        ),
    ),
)
def test_a_window_value_reads_a_field_of_any_join_binding(
    tmp_path: Path,
    tail: str,
    expected: list[tuple[str, str, int, int]],
) -> None:
    """Over a joined row a window value or default reads a field of any
    binding, in a single file as in a project; an unknown one is only
    PIE-S2102, and a default of another type the PIE-S2104 of its real cause,
    in both."""

    source = _JOINED_WINDOW.format(tail=tail)
    assert _located(check(tmp_path, source)) == expected
    root = project(tmp_path, {"main.pietto": source})
    checked = run("check", "--project", root, "--format", "json")
    code, document = checked.code, checked.json
    assert (
        code,
        [
            (d["code"], d["message"], d["location"]["line"], d["location"]["column"])
            for d in document["diagnostics"]
        ],
    ) == (1 if expected else 0, expected)


def _texts(tmp_path: Path, name: str, body: str) -> list[str]:
    """The text of each diagnostic of a file of `body`, which a project gives too."""
    source = (
        "shape Order:\n    id: Int\n    customer_id: Int\n    n: Int\n    v: Decimal(12, 4)\n    f: Float\n"
        "    order_key = unique(id)\n\nshape Customer:\n    id: Int\n"
        "    customer_key = unique(id)\n\n"
        'source orders: Order = postgres.table("orders")\n'
        f'source customers: Customer = postgres.table("customers")\n\nquery q:\n{body}'
    )
    found = _located(check(tmp_path, source))
    root = project(tmp_path / name, {"main.pietto": source})
    checked = run("check", "--project", root, "--format", "json").json
    messages = [item["message"] for item in checked["diagnostics"]]
    assert [message for _, message, *_ in found] == messages
    return messages


_TWO_ORDERS = """    from customers
    let o = orders
    let p = orders
    inner join o on o.customer_id == customers.id
    inner join p on p.customer_id == customers.id
"""


def test_a_window_over_a_computed_value_names_what_the_author_wrote(
    tmp_path: Path,
) -> None:
    """The value is a column of a private relation, where `p.n` is `n_2` and `o.id` is `b`."""

    def windows(first: str, second: str) -> str:
        over = "window(partition by o.n * 2 order by"
        return (
            f"{_TWO_ORDERS}    select a = customers.id, b = o.id, c = p.id, "
            f"r = row_number() {over} {first}), s = 1 + row_number() {over} {second})\n"
        )

    keys = "customers.id, o.id, p.id"
    first, second = _texts(tmp_path, "tied", windows("o.n", "p.n"))
    for message, order in ((first, "o.n"), (second, "p.n")):
        assert f"Rows that tie on `order by {order}` can change" in message
        assert "end it with `o.id, p.id`, use `rank()`" in message
    assert _texts(tmp_path, "keys", windows("o.n, o.id, p.id", f"p.n, {keys}")) == []

    for name, over in (("groups", ""), ("computed", "partition by id * 2 ")):
        (message,) = _texts(
            tmp_path,
            name,
            "    from orders\n    group by orders.n, id\n    select k = orders.n, id, "
            f"c = count(), r = 1 + row_number() window({over}order by n)\n",
        )
        assert "Rows that tie on `order by n` can change" in message

    # Two computed values and `v` tell the rows apart, but an order can name only `v`.
    *_, message = _texts(
        tmp_path,
        "limit",
        "    from orders\n    select w = lag(n * 2) window(order by customer_id, n), "
        "v = row_number() window(partition by n * 2, customer_id * 2 order by n)\n"
        "    order by w\n    limit 3\n",
    )
    assert "order by w` can change which 3 rows" in message
    assert "end it with the fields of a `unique(...)` key of each source" in message


@pytest.mark.parametrize("value", ["", "1 + "], ids=["window", "computed"])
def test_a_limit_beside_a_window_over_groups_names_keys_that_the_query_takes(
    tmp_path: Path, value: str
) -> None:
    """Its order reads outputs alone, so a key that it lacks is selected first."""
    for number, (keys, key, order, named) in enumerate(
        [
            ("customer_id", "", "customer_id", "key `customer_id`"),
            ("customer_id", "", "count()", "key `customer_id`"),
            ("orders.customer_id, n", "n, ", "n", "key `orders.customer_id`"),
            ("customer_id, n", "", "count()", "keys `customer_id, n`"),
        ]
    ):
        head = f"    from orders\n    group by {keys}\n    select "
        shown = (
            f"t = count(), most = max(v), w = {value}rank() window(order by {order})"
        )
        ordered = f"    order by {key}t\n    limit 3\n"
        (message,) = _texts(tmp_path, f"tied{number}", f"{head}{key}{shown}\n{ordered}")
        assert f"end it with the group {named}, which the query must select" in message
        names = named.split("`")[1]
        way = f"    order by {key}t, {names.replace('orders.', '')}\n    limit 3\n"
        body = f"{head}{key}{names}, {shown}\n{way}"
        assert _texts(tmp_path, f"way{number}", body) == []
    # An output shows the key by its own name.
    body = f"    from orders\n    group by n\n    select k = n, t = count(), w = {value}rank() window(order by n)\n"
    (message,) = _texts(tmp_path, "shown", f"{body}    order by t\n    limit 3\n")
    assert "end it with `k`, keep the rows" in message


def test_a_repair_beside_a_window_names_the_fields_that_the_author_wrote(
    tmp_path: Path,
) -> None:
    ranked = "rank() window(order by o.n)"
    values = (f"{name} = {name}.v * {name}.f + {ranked}" for name in "op")
    messages = _texts(
        tmp_path, "mixed", f"{_TWO_ORDERS}    select {', '.join(values)}\n"
    )

    for message, name in zip(messages, "op", strict=True):
        assert f"write Float({name}.v) * {name}.f" in message


def test_a_second_rounding_names_the_field_that_the_author_wrote(
    tmp_path: Path,
) -> None:
    ranked = "rank() window(order by part.id, p.id)"
    body = (
        "    let part:\n        from orders\n        select id, n, t = v / 3\n"
        "    from part\n    let p = part\n    inner join p on p.n == part.n\n"
        f"    select a = round(part.t, 1) + {ranked}, b = round(p.t, 1) + {ranked}\n"
    )

    messages = _texts(tmp_path, "rounds", body)
    assert len(messages) == 2
    for message in messages:
        assert "such as `t = round(a / b, 1)`" in message


_TIED = (
    "Rows that tie on `order by placed` can change the values of `{}`: the order "
    "ends in no unique key of its rows{}; end it with `id`, "
)
_OR_ALL = "or order by every column that the query reads"
_FRAMED = "sum(amount) window(order by {} rows unbounded preceding)"


@pytest.mark.parametrize(
    ("item", "message"),
    [
        *(
            pytest.param(
                f"{call} window(partition by region order by {order})",
                message,
                id=f"{call} by {order}",
            )
            for call in (
                "ntile(4)",
                "lag(amount)",
                "lead(amount, 2)",
                "first_value(amount)",
                "last_value(amount)",
                "nth_value(amount, 2)",
            )
            for order, message in (
                ("placed, id", None),
                (
                    "placed",
                    _TIED.format(call.split("(")[0], " within a partition") + _OR_ALL,
                ),
            )
        ),
        pytest.param(_FRAMED.format("placed, id"), None, id="rows frame by a key"),
        pytest.param(
            _FRAMED.format("placed"),
            _TIED.format("sum", "")
            + f"use a `range` frame, which takes the rows that tie together, {_OR_ALL}",
            id="rows frame with ties",
        ),
        pytest.param(
            "sum(amount) window(rows unbounded preceding)",
            "No `order by` says in which order `sum` takes its rows, so two runs may "
            "give other values; add an `order by`: end it with `id`, or name every "
            "column that the query reads in it",
            id="rows frame without an order",
        ),
        pytest.param(
            "first_value(amount) window(order by placed range between 1 preceding and"
            " current row)",
            _TIED.format("first_value", "").removesuffix("end it with `id`, ")
            + "a `range` frame with an offset takes one key: use a `rows` frame, and "
            "end it with `id`",
            id="range frame with an offset",
        ),
        # The rows that tie take one frame, and agree on what is read of it.
        pytest.param("sum(amount) window(order by placed)", None, id="range sum"),
        pytest.param("last_value(placed) window(order by placed)", None, id="the key"),
        pytest.param(
            "max(amount) window(order by placed rows between unbounded preceding and"
            " unbounded following)",
            None,
            id="whole partition",
        ),
    ],
)
def test_a_window_over_single_rows_needs_an_order_whose_ties_change_no_value(
    tmp_path: Path, item: str, message: str | None
) -> None:
    source = (
        "shape Order:\n    id: Int\n    region: Text\n    placed: Int\n    amount: Int\n"
        '    id_key = unique(id)\nsource orders: Order = postgres.table("orders")\n'
        f"query result:\n    from orders\n    select:\n        id\n        v = {item}\n"
    )
    expected = [] if message is None else [("PIE-S2389", message, 12, 13)]
    found = _located(check(tmp_path, source))
    # A file does not emit an offset, which is another matter.
    assert [item for item in found if item[0] != "PIE-S2385"] == expected
