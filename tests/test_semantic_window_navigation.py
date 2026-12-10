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
        "shape Row:\n    id: Int\n    status: Status\n"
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
    """A computed column such as `v = m + 1` has a known type and an unknown
    nullability; a later relation's `lag`, `lead`, `first_value`,
    `last_value` and `nth_value` of it give a nullable column of that type.
    `lag(v, 0)` and `lag(v, 1, 0)`, whose result would have the column's
    unknown nullability, stay PIE-S2104. Before, every one was PIE-S2104
    `value type must be concrete`."""
    window = "window(\n            order by\n                id)\n"
    source = (
        "shape Row:\n    id: Int\n    m: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "table computed:\n    from rows\n    select:\n        id\n        v = m + 1\n"
        "query later:\n    from computed\n    select:\n        id\n"
        f"        previous = lag(v) {window}"
        f"        following = lead(v, 2) {window}"
        f"        first = first_value(v) {window}"
        f"        last = last_value(v) {window}"
        f"        nth = nth_value(v, 2) {window}"
        "query refused:\n    from computed\n    select:\n        id\n"
        f"        same = lag(v, 0) {window}"
        f"        defaulted = lag(v, 1, 0) {window}"
    )
    lines = source.splitlines()

    assert _located(check(tmp_path, source)) == [
        (
            "PIE-S2104",
            "Invalid arguments for function lag: value type must be concrete",
            lines.index("        same = lag(v, 0) window(") + 1,
            16,
        ),
        (
            "PIE-S2104",
            "Invalid arguments for function lag: value type must be concrete",
            lines.index("        defaulted = lag(v, 1, 0) window(") + 1,
            21,
        ),
    ]
    # explain gives no metadata for a file with errors: the accepted part alone.
    accepted = source[: source.index("query refused:")]
    assert _located(check(tmp_path, accepted)) == []
    assert _explained_types(tmp_path)["later"] == {
        "id": ("Int", "builtin", "non_null"),
        **{
            name: ("Int", "builtin", "nullable")
            for name in ("previous", "following", "first", "last", "nth")
        },
    }


# Phase 53 Slice 13 reader migration.


_ANY_WINDOW = """shape Order:
    id: Int
    amount: Int
source orders: Order = postgres.table("orders")
source refunds: Order = postgres.table("refunds")
query q:
    from orders
    select:
        id
        w = {call} window(order by id)
"""


@pytest.mark.parametrize(
    ("call", "function", "role"),
    (
        ("lag(any(r.id == 1 for r in refunds))", "lag", "value"),
        ("lead(amount, 1, any(r.id == 1 for r in refunds))", "lead", "default"),
        ("first_value(any(r.id == 1 for r in refunds))", "first_value", "value"),
        ("nth_value(any(r.id == 1 for r in refunds), 2)", "nth_value", "value"),
    ),
)
def test_an_any_test_as_window_value_or_default_is_refused_at_the_call(
    tmp_path: Path,
    call: str,
    function: str,
    role: str,
) -> None:
    """An `any(...)` test is no direct field: PIE-S2104 at the call in a
    single file, and a project fails closed at the call, never raising."""

    source = _ANY_WINDOW.format(call=call)
    assert _located(check(tmp_path, source)) == [
        (
            "PIE-S2104",
            f"Invalid arguments for function {function}: {role} must be a direct "
            "field or Bool, Text, Int, Float, or NULL literal",
            10,
            13,
        )
    ]
    root = project(tmp_path, {"main.pietto": source})
    checked = run("check", "--project", root, "--format", "json")
    code, document = checked.code, checked.json
    # A project reads a window over `any` as a call (PIE-S2103); only its
    # place is asserted here.
    assert (
        code,
        [
            (d["severity"], d["location"]["line"], d["location"]["column"])
            for d in document["diagnostics"]
        ],
    ) == (1, [("error", 10, 13)])


_LET_WINDOW = """shape Order:
    id: Int
    amount: Int
    status: Text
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
        ("amount + 1", "first_value(k)", ("first_value", "value")),
        ("None", "lag(k)", ("lag", "value")),
        ("1", "last_value(k)", ("last_value", "value")),
        ("lower(status)", "nth_value(k, 2)", ("nth_value", "value")),
        ('"x"', "lag(status, 1, k)", ("lag", "default")),
        ("amount + 1", "lead(id, 1, k)", ("lead", "default")),
        # A `let` of a field is that field.
        ("amount", "lead(k, 1, k)", None),
    ),
)
def test_a_value_or_default_naming_a_let_of_no_field_is_refused_at_the_call(
    tmp_path: Path,
    value: str,
    call: str,
    expected: tuple[str, str] | None,
) -> None:
    """Such a value or default reads the `let` value written there, which is
    no direct field, as `first_value(amount + 1)` is: PIE-S2104 at the call,
    naming the `let`, in a single file and in a project, not PIE-S2102. A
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
                "a direct field or Bool, Text, Int, Float, or NULL literal, not the "
                "`let` name k",
                11,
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
                    6,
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
            [("PIE-S2102", "Unknown field: o.missing", 11, 17)],
        ),
        (
            '    select:\n        v = lag(o.a, 1, "x") window(order by o.id)\n',
            [
                (
                    "PIE-S2104",
                    "Invalid arguments for function lag: value and default "
                    "must have the same exact type",
                    11,
                    13,
                )
            ],
        ),
        (
            "    select:\n"
            "        v = lag(any(z.id == o.id for z in s2)) window(order by o.id)\n",
            [
                (
                    "PIE-S2104",
                    "Invalid arguments for function lag: value must be a direct "
                    "field or Bool, Text, Int, Float, or NULL literal",
                    11,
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
    PIE-S2102, and a default of another type or an `any(...)` test the
    PIE-S2104 of its real cause, in both."""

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
