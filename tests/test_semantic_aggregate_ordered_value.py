"""`first` and `last`: the value of a direct field at the first or last
member row of a group in an order that ends in a unique key (Phase74 S12).

Its order is proven total statically: each key is a direct field, and the keys
with the field GROUP BY keys that are never None (by type or a top-level WHERE
conjunct `k is not None`) cover one `unique(...)` of the FROM source. A single file and a schema_version = 2 project report the
same diagnostics; a schema_version = 1 project refuses the call."""

from __future__ import annotations

import json

import pytest

from _pietto_semantic_public import Checked, checked, output_types

PREFIX = """shape Sale:
    id: Int
    shop_id: Int
    seq: Int
    customer_id: Int | None
    plant: Text
    pot: Text | None
    price_cents: Int
    weight: Float | None
    discount: Decimal(12, 2)
    paid: Bool
    flagged: Bool | None
    sold_at: Timestamp
    day: Date
    token: UUID
    sale_key = unique(id)
    shop_seq = unique(shop_id, seq)
    customer_seq = unique(customer_id, seq)
shape Shop:
    id: Int
    name: Text
    shop_key = unique(id)
source sales: Sale = postgres.table("nursery.sales")
source shops: Shop = postgres.table("nursery.shops")
"""
LINE = PREFIX.count("\n") + 6  # the line of `_grouped`'s call


def _grouped(call: str, *, where: str = "", key: str = "shop_id") -> str:
    return (
        f"query q:\n    from sales\n{where}    group by {key}\n    select:\n"
        f"        {key}\n        v = {call}\n"
    )


def _analyze(body: str) -> Checked:
    return checked(PREFIX + body)


def _rows(result: Checked) -> list[tuple[str, int, int | None, str, str | None]]:
    return [
        (
            item.code,
            item.located.line,
            item.located.column,
            item.message,
            item.suggestion,
        )
        for item in result.diagnostics
    ]


def _output(result: Checked, name: str = "v") -> tuple[str | None, str]:
    return output_types(result.source, "q")[name]


@pytest.mark.parametrize(
    ("call", "expected"),
    [
        ("first(plant, order by sold_at, id)", ("Text", "non_null")),
        ("last(plant, order by sold_at, id)", ("Text", "non_null")),
        ("first(pot, order by sold_at, id)", ("Text", "nullable")),
        ("first(price_cents, order by id)", ("Int", "non_null")),
        ("last(discount, order by id)", ("Decimal", "non_null")),
        ("first(weight, order by id)", ("Float", "nullable")),
        ("first(paid, order by id)", ("Bool", "non_null")),
        ("last(flagged, order by id)", ("Bool", "nullable")),
        ("first(day, order by id desc)", ("Date", "non_null")),
        ("first(sold_at, order by price_cents desc, id)", ("Timestamp", "non_null")),
        ("last(token, order by sold_at, sales.id)", ("UUID", "non_null")),
    ],
)
def test_a_grouped_first_or_last_has_its_fields_type(
    call: str, expected: tuple[str, str]
) -> None:
    result = _analyze(_grouped(call))

    assert result.diagnostics == ()
    assert _output(result) == expected


def test_without_group_by_the_value_may_be_none() -> None:
    result = _analyze(
        "query q:\n    from sales\n    select:\n"
        "        v = first(plant, order by sold_at, id)\n        n = count()\n"
    )

    assert result.diagnostics == ()
    assert _output(result) == ("Text", "nullable")


@pytest.mark.parametrize(
    ("call", "where", "key"),
    [
        # The field GROUP BY keys seed the walk: (shop_id, seq) is unique.
        ("first(plant, order by seq)", "", "shop_id"),
        ("last(plant, order by sold_at, seq)", "", "shop_id"),
        ("first(plant, order by seq, sold_at)", "", "shop_id"),
        # A key after a complete unique key never changes the order.
        ("first(plant, order by id, sold_at)", "", "shop_id"),
        # A key that may be None has its place in the order; the unique key decides.
        ("first(plant, order by weight, id)", "", "shop_id"),
        ("last(plant, order by weight desc nulls first, id)", "", "shop_id"),
        # A top-level WHERE conjunct proves that a field of the unique key is never None.
        (
            "first(plant, order by customer_id, seq)",
            "    where paid and customer_id is not None\n",
            "day",
        ),
        (
            "first(plant, order by sales.customer_id desc, sales.seq)",
            "    where sales.customer_id is not None\n",
            "day",
        ),
        # ... and so a nullable field GROUP BY key.
        (
            "first(plant, order by seq)",
            "    where customer_id is not None\n",
            "customer_id",
        ),
    ],
)
def test_an_order_that_ends_in_a_unique_key_is_admitted(
    call: str, where: str, key: str
) -> None:
    assert _rows(_analyze(_grouped(call, where=where, key=key))) == []


def test_a_let_name_of_a_field_reads_as_that_field() -> None:
    result = _analyze(
        "query q:\n    from sales\n    let t = sold_at\n    let w = weight\n"
        "    let p = pot\n    let known = w is not None\n    where known\n"
        "    group by shop_id\n    select:\n        shop_id\n"
        "        v = first(p, order by t, w, id)\n"
    )

    assert result.diagnostics == ()
    assert _output(result) == ("Text", "nullable")


_NOT_UNIQUE = (
    "The order of {name} does not end in a unique key, so rows that tie have no "
    "promised order"
)
_UNIQUE_HINT = (
    "end the `order by` with the fields of a `unique(...)` key of its source, "
    "such as `id`"
)
_MAY_TIE = "Order key customer_id of first may be None, and rows with None in a unique key may tie"
_NONE_HINT = (
    "add `customer_id is not None` to the query's `where` as a top-level `and` test, "
    "or end the `order by` with a unique key that is never None"
)


def _refusal(code: str, column: int, message: str, hint: str | None = None):
    return (
        code,
        LINE,
        column,
        message if hint is None else f"{message}; {hint}",
        hint,
    )


@pytest.mark.parametrize(
    ("call", "where", "key", "expected"),
    [
        (
            "first(plant)",
            "",
            "shop_id",
            _refusal(
                "PIE-S2104",
                13,
                "Invalid arguments for aggregate first: expected ORDER BY key",
                "a group's rows have no order: write `first(x, order by k, id)`",
            ),
        ),
        (
            "last(plant, order by sold_at)",
            "",
            "shop_id",
            _refusal("PIE-S2104", 13, _NOT_UNIQUE.format(name="last"), _UNIQUE_HINT),
        ),
        # A nullable GROUP BY key does not count: NULL keys repeat.
        (
            "first(plant, order by seq)",
            "",
            "customer_id",
            _refusal("PIE-S2104", 13, _NOT_UNIQUE.format(name="first"), _UNIQUE_HINT),
        ),
        (
            "first(plant, order by customer_id, seq)",
            "",
            "day",
            _refusal("PIE-S2104", 35, _MAY_TIE, _NONE_HINT),
        ),
        # Only a top-level `and` conjunct proves it.
        (
            "first(plant, order by customer_id, seq)",
            "    where customer_id is not None or paid\n",
            "day",
            _refusal("PIE-S2104", 35, _MAY_TIE, _NONE_HINT),
        ),
        (
            "first(plant, order by price_cents + 1, id)",
            "",
            "shop_id",
            _refusal("PIE-S2104", 35, "Order key of first must be a direct field"),
        ),
        (
            "first(lower(plant), order by id)",
            "",
            "shop_id",
            _refusal(
                "PIE-S2315",
                13,
                "Aggregate function first requires a direct field argument; "
                "expression arguments are not supported yet",
            ),
        ),
        (
            "first(o.plant for o in group)",
            "",
            "shop_id",
            _refusal(
                "PIE-S2334",
                13,
                "first takes no generator",
                "write `first(x, order by k, id)`",
            ),
        ),
        (
            "max(price_cents, order by id)",
            "",
            "shop_id",
            _refusal(
                "PIE-S2104",
                13,
                "Internal ORDER BY is only supported by string_agg, first and last",
            ),
        ),
    ],
    ids=[
        "no_order",
        "not_unique",
        "nullable_group_key",
        "nullable_key",
        "nullable_key_or",
        "expression_key",
        "expression_value",
        "generator",
        "other_aggregate_order",
    ],
)
def test_each_refused_order_or_value_is_one_diagnostic(
    call: str, where: str, key: str, expected: tuple
) -> None:
    body = _grouped(call, where=where, key=key)
    line = LINE + where.count("\n")
    assert _rows(_analyze(body)) == [(expected[0], line, *expected[2:])]


def test_an_enum_value_is_refused_by_type() -> None:
    result = _analyze(
        "enum Size:\n    small\n    large\nshape Pot:\n    id: Int\n    size: Size\n"
        '    pot_key = unique(id)\nsource pots: Pot = postgres.table("pots")\n'
        "query q:\n    from pots\n    select:\n"
        "        v = first(size, order by id)\n"
    )

    assert [(item.code, item.message) for item in result.diagnostics] == [
        (
            "PIE-S2314",
            "Aggregate function first expects Bool, Int, Float, Decimal, Text, "
            "Date, Timestamp, Duration, Instant, or UUID field argument, got Size",
        )
    ]


def test_an_input_whose_fields_are_not_known_is_refused() -> None:
    """No key of a source without a shape, or of a query over one, is proven
    a field, never None or unique."""
    text = (
        'source raw = postgres.table("x.raw")\n'
        "query q:\n    from raw\n    group by shop_id\n    select:\n"
        "        shop_id\n        v = first(plant, order by sold_at)\n"
        "query base:\n    from raw\n    select:\n        id\n        plant\n"
        "query later:\n    from base\n    select:\n"
        "        v = last(plant, order by id)\n"
    )
    unknown = (
        "The order of {name} reads an input whose fields are not known, so rows "
        "that tie have no promised order"
    )
    shape_hint = (
        "give its source a shape with a `unique(...)` key and end the `order by` "
        "with its fields"
    )
    source_hint = (
        "last reads the `unique(...)` keys of a source: read the source with "
        "`from`, not a table or query"
    )
    assert [row for row in _rows(checked(text)) if row[0] != "PIE-S2303"] == [
        (
            "PIE-S2104",
            7,
            13,
            f"{unknown.format(name='first')}; {shape_hint}",
            shape_hint,
        ),
        (
            "PIE-S2104",
            16,
            13,
            f"{unknown.format(name='last')}; {source_hint}",
            source_hint,
        ),
    ]


def test_join_rows_and_a_query_input_are_refused() -> None:
    result = _analyze(
        "query q:\n    from sales\n    let s = shops\n"
        "    inner join s on s.id == sales.shop_id\n    group by s.name\n"
        "    select:\n        name = s.name\n"
        "        v = first(sales.plant, order by sales.id)\n"
        "query base:\n    from sales\n    select:\n        id\n        plant\n"
        "query later:\n    from base\n    select:\n"
        "        v = last(plant, order by id)\n"
    )

    join_hint = (
        "select `rn = row_number() window(partition by ... order by ...)` with the "
        "group keys and its order, which must end in fields that together are "
        "unique in each group, then keep the rows with `rn == 1` in another "
        "query that reads this one with `from`"
    )
    source_hint = (
        "last reads the `unique(...)` keys of a source: read the source with "
        "`from`, not a table or query"
    )
    assert _rows(result) == [
        (
            "PIE-S2334",
            LINE + 2,
            13,
            f"first over JOIN rows is not available yet; {join_hint}",
            join_hint,
        ),
        (
            "PIE-S2104",
            LINE + 11,
            13,
            f"{_NOT_UNIQUE.format(name='last')}; {source_hint}",
            source_hint,
        ),
    ]


@pytest.mark.parametrize(
    ("item", "expected"),
    [
        # One diagnostic: the window admits no internal ORDER BY.
        (
            "v = first(plant, order by id) window(partition by shop_id)",
            [
                (
                    "PIE-S2104",
                    "Internal ORDER BY is not supported in a window; for one value "
                    "per group, drop the `window(...)`",
                    "for one value per group, drop the `window(...)`",
                )
            ],
        ),
        (
            "v = last(plant) window(partition by shop_id)",
            [
                (
                    "PIE-S2103",
                    "Aggregate window functions are not implemented: last; window "
                    "aggregates are sum, count, avg, min and max",
                    None,
                )
            ],
        ),
        # Two independent defects, as before.
        (
            "v = max(price_cents, order by id) window(partition by shop_id)",
            [
                ("PIE-S2104", "Internal ORDER BY is not supported in a window", None),
                (
                    "PIE-S2104",
                    "Internal ORDER BY is only supported by string_agg, first and last",
                    None,
                ),
            ],
        ),
        (
            'v = string_agg(plant, ",", order by id) window(partition by shop_id)',
            [("PIE-S2104", "Internal ORDER BY is not supported in a window", None)],
        ),
    ],
)
def test_a_window_form_reports_its_window_refusal(item: str, expected: list) -> None:
    result = _analyze(
        f"query q:\n    from sales\n    select:\n        id\n        {item}\n"
    )

    assert [
        (row.code, row.message, row.suggestion) for row in result.diagnostics
    ] == expected


def test_a_first_outside_a_select_item_is_an_aggregate_out_of_place() -> None:
    result = _analyze(
        'query q:\n    from sales\n    where first(plant, order by id) == "x"\n'
        "    select:\n        id\n"
    )

    assert [(row.code, row.message) for row in result.diagnostics] == [
        (
            "PIE-S2308",
            "Aggregate first() is not allowed in where clause; use it only as a direct aliased select projection; to test each group, select it under a name after `group by`, such as `total = first(x)`, and write `having total > 0`",
        )
    ]


@pytest.mark.parametrize(
    ("name", "hint"),
    [
        *(
            (
                name,
                "Pietto never picks an arbitrary row; write `first(plant, order by id)` "
                "(not on MySQL); it leaves out `price_cents`",
            )
            for name in ("any_value", "nth", "head", "ANY_VALUE")
        ),
        *(
            (
                name,
                "write `first(plant, order by price_cents desc, id)` (not on MySQL)",
            )
            for name in ("arg_max", "argmax", "max_by", "idxmax")
        ),
        *(
            (name, "write `first(plant, order by price_cents, id)` (not on MySQL)")
            for name in ("arg_min", "argmin", "min_by", "idxmin")
        ),
    ],
)
def test_an_arbitrary_row_or_arg_max_habit_names_first(name: str, hint: str) -> None:
    result = _analyze(_grouped(f"{name}(plant, price_cents)"))

    assert _rows(result)[0] == (
        "PIE-S2103",
        LINE,
        13,
        f"Unknown function: {name}; {hint}",
        hint,
    )


@pytest.mark.parametrize("name", ["first", "last"])
def test_a_def_named_first_or_last_must_be_renamed(name: str) -> None:
    result = _analyze(
        f"def {name}(x: Int) -> Int:\n    return x + 1\n"
        "query q:\n    from sales\n    select:\n        id\n"
    )

    adjective = "first" if name == "first" else "last"
    assert _rows(result) == [
        (
            "PIE-S2398",
            PREFIX.count("\n") + 1,
            1,
            f"Def {name} has the name of a built-in function; a def cannot shadow one",
            f"Rename this def: `{name}` is now the built-in ordered {adjective}-value "
            f"aggregate, and a call to {name} always means it.",
        )
    ]


def _joined(call: str) -> str:
    return (
        "query q:\n    from sales\n    let s = shops\n"
        "    inner join s on s.id == sales.shop_id\n    group by s.name\n"
        f"    select:\n        name = s.name\n        v = {call}\n"
    )


# A call with an error inside it, of its value or of an order key, reports
# that error alone: no order proof or JOIN refusal follows it.
TWO_DEFECT_BODIES = (
    (
        _grouped("first(plant, order by sold_att, id)"),
        [("PIE-S2102", LINE, 35, "Unknown field: sold_att")],
    ),
    (
        _joined("first(lower(sales.plant), order by sales.id)"),
        [
            (
                "PIE-S2315",
                LINE + 2,
                13,
                "Aggregate function first requires a direct field argument",
            )
        ],
    ),
    (
        _joined("first(sales.plant, order by sales.sold_att)"),
        [("PIE-S2102", LINE + 2, 41, "Unknown field: sales.sold_att")],
    ),
    (
        _joined('string_agg(sales.plant, ",", order by sales.sold_att)'),
        [("PIE-S2102", LINE + 2, 51, "Unknown field: sales.sold_att")],
    ),
    # The rule is per call: the next call of the relation is still proven.
    (
        _grouped("first(plant, order by sold_att, id)")
        + "        w = last(plant, order by sold_at)\n",
        [
            ("PIE-S2102", LINE, 35, "Unknown field: sold_att"),
            ("PIE-S2104", LINE + 1, 13, _NOT_UNIQUE.format(name="last")),
        ],
    ),
)


@pytest.mark.parametrize(("body", "expected"), TWO_DEFECT_BODIES)
def test_a_call_with_an_error_inside_it_reports_that_error_alone(
    body: str, expected: list
) -> None:
    # Each message up to its first `; `, which starts a hint.
    assert [row[:3] + (row[3].split("; ")[0],) for row in _rows(_analyze(body))] == (
        expected
    )


_SEED = """table seed:
    values(k: Text, n: Int, m: Int | None):
        "x", 5, 1
        "y", 5, 2
"""


def _whole(source: str, call: str, *, where: str = "") -> str:
    return f"query q:\n    from {source}\n{where}    select v = {call}\n"


PROJECT_BODIES = (
    _grouped("first(plant, order by sold_at, id)")
    + _grouped("last(pot, order by weight, id)").replace("query q:", "query r:"),
    _grouped("first(plant, order by sold_at)"),
    _grouped("first(plant, order by customer_id, seq)", key="day"),
    _grouped("first(plant)"),
    _grouped("first(o.plant for o in group)"),
    _joined("first(sales.plant, order by sales.id)"),
    *(body for body, _ in TWO_DEFECT_BODIES),
    # A `let:` name in the call: a computed value or key, or a key the proof
    # refuses, is the file's diagnostic alone.
    _grouped("last(k, order by id)", where="    let k = lower(plant)\n"),
    "query q:\n    from sales\n    let k = lower(plant)\n    select:\n"
    "        v = last(k, order by id)\n",
    _grouped("first(plant, order by k, id)", where="    let k = lower(plant)\n"),
    _grouped("last(plant, order by t)", where="    let t = sold_at\n"),
    _grouped(
        "last(plant, order by c, seq)", where="    let c = customer_id\n", key="day"
    ),
    # Beside a let/projection name conflict (PIE-S2329): a value that reads a
    # refused binding is that refusal alone; another is typed and proven.
    _grouped("first(k, order by id)", where="    let k = plant\n")
    + "        k = count()\n",
    _grouped("last(k, order by id)", where="    let k = pot\n").replace("v = ", "k = "),
    _grouped("first(k, order by sold_at)", where="    let k = plant\n")
    + "        k = count()\n",
    _grouped("first(k, order by id)", where="    let k2 = plant\n    let k = k2\n")
    + "        k2 = count()\n",
    _grouped("last(k, order by sold_at)", where="    let k = plant\n    let v = pot\n"),
    # An order key that reads a refused binding is no direct field.
    _grouped("first(plant, order by k, id)", where="    let k = seq\n")
    + "        k = count()\n",
    _grouped("last(plant, order by k)", where="    let k = seq\n")
    + "        k = count()\n",
    # An order proof's error or JOIN refusal comes among its relation's other
    # errors in source order.
    _grouped("first(plant, order by sold_at)") + "        c = sum(nope)\n",
    _grouped("first(plant, order by k, id)", where="    let k = seq\n")
    + "        k = count()\n        c = sum(plant)\n",
    _joined("first(sales.plant, order by sales.id)") + "        c = sum(sales.plant)\n",
    # A value that reads a binding with an error of its own, or one that reads
    # such a binding, has no known type: no proof runs, as in a file.
    _grouped("first(k, order by sold_at)", where="    let k = plantt\n"),
    _grouped(
        "first(k, order by sold_at)", where="    let k2 = plantt\n    let k = k2\n"
    ),
    # A call inside a composed select item is proven as one that stands alone.
    _grouped('coalesce(first(pot, order by sold_at), "none")'),
    _grouped(
        "last(seq, order by id) + first(seq, order by customer_id, seq)", key="day"
    ),
    # The rows of VALUES, and of a table over VALUES or a JOIN, have no unique key.
    _SEED + _whole("seed", "first(k, order by n)"),
    _SEED + _whole("seed", "last(k, order by m)"),
    _SEED + _whole("seed", "last(k, order by m)", where="    where m is not None\n"),
    _SEED + _whole("seed", "first(k, order by o)", where="    let o = n\n"),
    _SEED + _whole("seed", "first(k, order by o)", where="    let o = n + 1\n"),
    _SEED
    + "table again:\n    from seed\n    select k, n\n"
    + _whole("again", "first(k, order by n)"),
    "table sold:\n    from sales\n    let s = shops\n    left join s on s.id == shop_id\n"
    "    select k = s.name, n = sales.id\n" + _whole("sold", "first(k, order by n)"),
)


@pytest.mark.parametrize("body", PROJECT_BODIES)
def test_a_schema_version_2_project_reports_what_a_file_does(
    tmp_path, capsys, body: str
) -> None:
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(PREFIX + body)
    found = []
    for argv in (
        ["check", "--project", str(tmp_path), "--format", "json"],
        ["check", str(tmp_path / "main.pietto"), "--format", "json"],
    ):
        code = cli.main(argv)
        found.append(
            (
                code,
                [
                    (
                        row["code"],
                        row["location"]["line"],
                        row["location"]["column"],
                        row["message"],
                        row["suggestion"],
                    )
                    for row in json.loads(capsys.readouterr().out)["diagnostics"]
                ],
            )
        )
    assert found[0] == found[1]
    assert (found[0][0] == 0) is (body == PROJECT_BODIES[0])


_SHOPS = "table own:\n    from sales\n    select k = plant, n = id\n"


@pytest.mark.parametrize(
    "body",
    [
        *(
            _SHOPS
            + f"table both:\n    {operator} own, own\n"
            + _whole("both", "first(k, order by n)")
            for operator in ("union all", "union distinct", "intersect distinct")
        ),
        _whole("generate_series(1, 3, 1) as n", "last(n, order by n)"),
        _whole("walk", "first(vertex, order by depth)").replace(
            "    from",
            "    let walk:\n        recursive union all limit 3:\n            anchor 1\n"
            "            step 1, 2\n    from",
        ),
    ],
    ids=["union all", "union distinct", "intersect distinct", "series", "walk"],
)
def test_a_project_proves_no_order_over_a_set_a_series_or_a_walk(
    tmp_path, capsys, body: str
) -> None:
    """A single file has none of these inputs. No `unique(...)` names one of their rows,
    also where the operation leaves no two rows the same."""
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(PREFIX + body)

    assert cli.main(["check", "--project", str(tmp_path), "--format", "json"]) == 1
    rows = json.loads(capsys.readouterr().out)["diagnostics"]
    assert [row["code"] for row in rows] == ["PIE-S2104"]
    assert "does not end in a unique key" in rows[0]["message"]


# A project lists another relation's projection error first, as in `0.2.0`;
# an order proof's error comes after its relation's errors that precede it in
# source, just before the first of its relation's listed after all of those,
# so before any listed between them, else last, as in `0.2.0`.
OTHER = "query r:\n    from sales\n    select:\n        id\n        z = nope7\n"
FIRST_X = _grouped("first(plant, order by sold_at)").replace("query q:", "query x:")


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            _grouped("first(plant, order by sold_at)").replace(
                "        v = ", "        c = sum(nope)\n        v = "
            )
            + OTHER,
            [("PIE-S2102", LINE + 6), ("PIE-S2102", LINE), ("PIE-S2104", LINE + 1)],
        ),
        (
            _grouped("first(plant, order by sold_at)")
            + "        c = sum(nope)\n"
            + OTHER,
            [("PIE-S2102", LINE + 6), ("PIE-S2104", LINE), ("PIE-S2102", LINE + 1)],
        ),
        (
            _grouped("first(plant, order by sold_at)") + OTHER,
            [("PIE-S2102", LINE + 5), ("PIE-S2104", LINE)],
        ),
        (
            _grouped("first(plant, order by sold_at)")
            + FIRST_X.replace("        v = ", "        c = sum(nope)\n        v = "),
            [("PIE-S2102", LINE + 6), ("PIE-S2104", LINE), ("PIE-S2104", LINE + 7)],
        ),
        (
            _grouped("first(plant, order by sold_at)")
            + FIRST_X
            + "        c = sum(nope)\n",
            [("PIE-S2104", LINE + 6), ("PIE-S2102", LINE + 7), ("PIE-S2104", LINE)],
        ),
        (
            _grouped("first(plant, order by sold_at)").replace(
                "        v = ", "        c = sum(nope)\n        v = "
            )
            + "        c = count()\n",
            [("PIE-S2305", LINE + 2), ("PIE-S2102", LINE), ("PIE-S2104", LINE + 1)],
        ),
    ],
)
def test_a_project_lists_an_order_proof_error_within_its_relation(
    tmp_path, capsys, body: str, expected: list
) -> None:
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(PREFIX + body)

    assert cli.main(["check", "--project", str(tmp_path), "--format", "json"]) == 1
    assert [
        (row["code"], row["location"]["line"])
        for row in json.loads(capsys.readouterr().out)["diagnostics"]
    ] == expected


def test_a_project_places_an_order_proof_error_among_its_own_files(
    tmp_path, capsys
) -> None:
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "a.pietto").write_text(PREFIX + FIRST_X)
    (tmp_path / "b.pietto").write_text(
        PREFIX + FIRST_X.replace("        v = ", "        c = sum(nope)\n        v = ")
    )

    assert cli.main(["check", "--project", str(tmp_path), "--format", "json"]) == 1
    assert [
        (row["code"], row["location"]["path"], row["location"]["line"])
        for row in json.loads(capsys.readouterr().out)["diagnostics"]
    ] == [
        ("PIE-S2102", "b.pietto", LINE),
        ("PIE-S2104", "a.pietto", LINE),
        ("PIE-S2104", "b.pietto", LINE + 1),
    ]


def test_a_schema_version_1_project_has_no_first_or_last(tmp_path, capsys) -> None:
    from pietto import cli

    (tmp_path / "pietto.toml").write_text(
        'schema_version = 1\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (tmp_path / "main.pietto").write_text(
        PREFIX
        + _grouped("first(plant, order by sold_at, id)")
        + _grouped("last(plant)").replace("query q:", "query r:")
    )

    assert cli.main(["check", "--project", str(tmp_path), "--format", "json"]) == 1
    assert [
        (row["code"], row["location"]["line"], row["message"])
        for row in json.loads(capsys.readouterr().out)["diagnostics"]
    ] == [
        (
            "PIE-S2334",
            line,
            f"{name}(...): a schema_version = 1 project has no {name}(...) in the "
            "current syntax; set schema_version = 2 to check it.",
        )
        for name, line in (("first", LINE), ("last", LINE + 6))
    ]
