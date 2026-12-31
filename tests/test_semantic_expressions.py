from __future__ import annotations

import json
from pathlib import Path
import re

import pytest

import _pietto_cli_public as cli_public
from _pietto_semantic_check import check, projections
from pietto import cli

from _pietto_semantic_expressions import expression_facts

SOURCE_64 = """shape Row:
    id: Int

source rows: Row = postgres.table("rows")

query q:
    from rows
    select:
        id
        {}
"""
SOURCE = (
    "shape User:\n"
    "    id: UUID\n"
    "    email: Text | None\n"
    'source users: User = postgres.table("users")\n'
)
Q1_SOURCE = (
    "shape User:\n"
    "    count: Int\n"
    "    name: Text | None\n"
    "    active: Bool | None\n"
    'source users: User = postgres.table("users")\n'
)
_MODES = ("loose", "checked", "strict")


def _items(text: str, relation: str = "projected") -> dict[str, tuple[str, str, str]]:
    """`explain`'s (type name, nullability, status) of each select item of `relation`."""
    return {
        name: (item.type.name, item.type.nullability, item.type.status)
        for name, item in projections(text)[relation].items()
    }


@pytest.mark.parametrize(
    ("literal", "type_name"),
    [('"hello"', "Text"), ("42", "Int"), ("1.5", "Decimal"), ("True", "Bool")],
)
def test_literal_expression_maps_to_builtin_type(literal: str, type_name: str) -> None:
    items = _items(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        id\n"
        f"        value = {literal}\n"
    )
    assert items["value"] == (type_name, "non_null", "known")


def test_bare_field_uses_row_field_type_and_nullability() -> None:
    items = _items(
        SOURCE + "table projected:\n    from users\n    select:\n        email\n"
    )
    assert items["email"] == ("Text", "nullable", "known")


def test_unknown_bare_field_reports_pie_s2102_and_records_unknown() -> None:
    result = check(
        SOURCE + "table projected:\n    from users\n    select:\n        missing\n"
    )
    assert [
        (diagnostic.code, diagnostic.severity) for diagnostic in result.diagnostics
    ] == [("PIE-S2102", "error")]


def test_unknown_input_schema_suppresses_unknown_field_diagnostic() -> None:
    result = check(
        'source raw = postgres.table("raw")\n'
        "table projected:\n"
        "    from raw\n"
        "    select:\n"
        "        missing\n",
        "main.pietto",
        "--check-mode",
        "loose",
    )
    assert result.diagnostics == ()


@pytest.mark.parametrize("operator", ["is None", "is not None"])
def test_is_null_expression_maps_to_non_null_bool(operator: str) -> None:
    items = _items(
        SOURCE + "table projected:\n"
        "    from users\n"
        f"    where email {operator}\n"
        "    select:\n"
        "        id\n"
        f"        value = email {operator}\n"
    )
    assert items["value"] == ("Bool", "non_null", "known")


def test_simple_comparison_maps_to_bool_and_types_operands() -> None:
    items = _items(
        SOURCE + "table projected:\n"
        "    from users\n"
        '    where email >= "m"\n'
        "    select:\n"
        "        id\n"
        '        value = email >= "m"\n'
        "        email\n"
    )
    assert items["value"] == ("Bool", "nullable", "known")
    assert items["email"] == ("Text", "nullable", "known")


def test_q1_conditional_membership_and_explicit_cast_have_closed_types() -> None:
    items = _items(
        Q1_SOURCE + "table projected:\n"
        "    from users\n"
        "    where count in ()\n"
        "    select:\n"
        "        membership = count in ()\n"
        '        label = "present" if name is not None else "missing"\n'
        "        converted = Float(count)\n"
    )
    assert items == {
        "membership": ("Bool", "non_null", "known"),
        "label": ("Text", "non_null", "known"),
        "converted": ("Float", "non_null", "known"),
    }


def test_q1_not_and_like_preserve_sql_nullability() -> None:
    source = (
        Q1_SOURCE + "table projected:\n"
        "    from users\n"
        "    where not (name is None)\n"
        "    select:\n"
        "        where_not = not (name is None)\n"
        '        matching = name like "A%"\n'
    )
    assert check(source).diagnostics == ()
    assert _items(source) == {
        "where_not": ("Bool", "non_null", "known"),
        "matching": ("Bool", "nullable", "known"),
    }


def test_q1_local_null_contexts_record_typed_children_and_three_valued_membership() -> (
    None
):
    # A None in a typed context takes the type beside it: the results keep
    # the operand's type and SQL's three-valued nullability.
    items = _items(
        Q1_SOURCE + "table projected:\n"
        "    from users\n"
        "    where count not in (1, None)\n"
        "    select:\n"
        "        membership = count not in (1, None)\n"
        "        filled = coalesce(None, count)\n"
        "        absent = nullif(count, None)\n"
        '        label = "present" if None else name\n'
    )
    assert items == {
        "membership": ("Bool", "nullable", "known"),
        "filled": ("Int", "non_null", "known"),
        "absent": ("Int", "nullable", "known"),
        "label": ("Text", "nullable", "known"),
    }


def test_q1_all_null_and_unknown_names_do_not_gain_contextual_types() -> None:
    result = check(
        Q1_SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        all_null = coalesce(None, None)\n"
        "        unknown = coalesce(missing, count)\n"
    )
    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2102"]


def test_a_case_coalesce_or_nullif_of_only_nulls_takes_the_type_beside_it() -> None:
    # Before: each such value was of unknown type, so `v` and the operands of
    # `+`, `==` and `in` were too, and check accepted all of them; PostgreSQL
    # types the inner CASE, COALESCE or NULLIF as text and rejected
    # `"v" + 1` (operator does not exist: text + integer). The wrong `nullif`
    # arity was reported only by emission (PIE-B1000).
    projected = (
        Q1_SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        count\n"
        "        v = name if active else (None if active else None)\n"
    )
    result = check(
        projected + "query reader:\n"
        "    from projected\n"
        "\n"
        "    let k = None if count > 1 else None\n"
        "    select:\n"
        "        r = v + 1\n"
        "        s = (v if count > 1 else (None if count > 1 else None)) + 1\n"
        "        x = coalesce(v, coalesce(None, None)) == 1\n"
        "        y = nullif(v, k) + 1\n"
        '        z = count in (1, "x", nullif(None, None))\n'
        "        a = nullif(count, coalesce(None, None), 1)\n"
    )
    # The operator matrix owns the `+` message: here the one of a Text + Int.
    ((_, numeric),) = expression_facts("status + amount")[1]
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
    ] == [
        ("PIE-S2105", numeric, 16, 13),
        ("PIE-S2105", numeric, 17, 13),
        (
            "PIE-S2105",
            "Invalid operands for operator ==: expected comparable operands, "
            "got Text and Int; compare a Text with a Text, such as a quoted literal",
            18,
            13,
        ),
        ("PIE-S2105", numeric, 19, 13),
        (
            "PIE-S2105",
            "Invalid operands for operator in: expected same canonical "
            "membership operands",
            20,
            13,
        ),
        (
            "PIE-S2104",
            "Invalid arguments for function nullif: expected 2, got 3",
            21,
            13,
        ),
    ]
    assert _items(projected)["v"] == ("Text", "nullable", "known")


def test_a_call_over_a_row_of_unknown_type_counts_its_arguments() -> None:
    result = check(
        'source items = postgres.table("items")\n'
        "query q:\n    from items\n    select:\n"
        "        a = nullif(x, 1, 2)\n        b = coalesce(x)\n        c = lower(x, 1)\n"
        "        d = nullif(x, 1)\n        e = coalesce(x, y, None)\n"
    )
    assert [
        (d.code, d.message, d.location.line)
        for d in result.diagnostics
        if d.severity == "error"
    ] == [
        ("PIE-S2104", "Invalid arguments for function nullif: expected 2, got 3", 5),
        (
            "PIE-S2104",
            "Invalid arguments for function coalesce: expected at least 2, got 1",
            6,
        ),
        ("PIE-S2104", "Invalid arguments for function lower: expected 1, got 2", 7),
    ]


def test_null_value_reads_bound_shared_dags_by_identity() -> None:
    # Each let reads the one before it twice: a traversal that expanded a
    # shared read twice would visit 2**18 calls.
    depth = 18
    source = (
        Q1_SOURCE
        + "table projected:\n    from users\n\n    let a0 = None\n"
        + "".join(
            f"    let a{i} = coalesce(a{i - 1}, a{i - 1})\n"
            for i in range(1, depth + 1)
        )
        + "    select:\n        count\n"
    )
    assert check(source).diagnostics == ()


def test_null_value_reads_terminate_composite_self_references() -> None:
    result = check(
        "shape Row:\n"
        "    id: Int\n"
        'source items: Row = postgres.table("items")\n'
        "table projected:\n"
        "    from items\n"
        "\n"
        "    let a = coalesce(a, a)\n"
        "    select:\n"
        "        v = coalesce(a, 0)\n"
    )
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
    ] == [
        ("PIE-S2330", "Let binding cannot reference itself: a", 7, 22),
        ("PIE-S2330", "Let binding cannot reference itself: a", 7, 25),
    ]


def test_null_value_reads_keep_alias_visibility_and_binding_scope() -> None:
    # A let that only names a None let is a None read, of no type.
    source = (
        Q1_SOURCE + "table projected:\n"
        "    from users\n"
        "\n"
        "    let a = None\n"
        "    let b = a\n"
        "    select:\n"
        "        v = b\n"
    )
    assert check(source).diagnostics == ()
    assert _items(source) == {"v": (None, "unknown", "unknown")}


@pytest.mark.parametrize("bound", [False, True], ids=["inline", "let"])
@pytest.mark.parametrize(
    "context",
    [
        "coalesce({value}, 1)",
        "nullif({value}, 1)",
        "{value} if True else 1",
        "1 in ({value}, 1)",
        "coalesce({value}, amount / 2)",
        "coalesce({value}, {value}, 1)",
    ],
    ids=[
        "coalesce",
        "nullif",
        "conditional",
        "membership",
        "numeric-coalesce",
        "repeated",
    ],
)
def test_null_context_preserves_error_suppression(bound: bool, context: str) -> None:
    source = (
        "shape Row:\n"
        "    id: Int\n"
        "    amount: Decimal(10, 2)\n"
        'source items: Row = postgres.table("items")\n'
        "table projected:\n"
        "    from items\n"
    )
    erroneous = "None if missing else None"
    if bound:
        source += f"\n    let k = {erroneous}\n"
    value = "k" if bound else f"({erroneous})"
    source += (
        "    select:\n"
        f"        v = lower({context.format(value=value)})\n"
        "        independent = lower(1)\n"
    )
    lines = source.splitlines()
    unknowns = [
        ("PIE-S2102", "Unknown field: missing", line_number, column + 1)
        for line_number, line in enumerate(lines, 1)
        for column in range(len(line))
        if line.startswith("missing", column)
    ]
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in check(source).diagnostics
    ] == unknowns + [
        (
            "PIE-S2104",
            "Invalid argument type for function lower at position 1: expected Text, got Int",
            len(lines),
            23,
        ),
    ]


def test_null_context_preserves_known_types_beside_child_errors() -> None:
    # The argument types in the PIE-S2104 messages are the known types kept
    # beside each child's own error.
    result = check(
        "shape Row:\n"
        "    id: Int\n"
        'source items: Row = postgres.table("items")\n'
        "table projected:\n"
        "    from items\n"
        "    select:\n"
        "        conditional = lower(1 if (missing is None) else 2)\n"
        "        membership = lower((absent is None) in (True, False))\n"
        "        branch_mismatch = True if (nosuch is None) else 1\n"
        "        sibling = lower(coalesce(None, unknown_sibling is None))\n"
        "        nullable_branch = lower(None if (other is None) else 1)\n"
        "        erroneous_null = lower(coalesce(None if (bad is None) else None, 1))\n"
    )
    wrong_type = (
        "Invalid argument type for function lower at position 1: expected Text, got {}"
    )
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
    ] == [
        ("PIE-S2104", wrong_type.format("Int"), 7, 23),
        ("PIE-S2102", "Unknown field: missing", 7, 35),
        ("PIE-S2104", wrong_type.format("Bool"), 8, 22),
        ("PIE-S2102", "Unknown field: absent", 8, 29),
        (
            "PIE-S2105",
            "Invalid operands for operator conditional: expected same canonical branch "
            "types, got Bool and Int",
            9,
            27,
        ),
        ("PIE-S2102", "Unknown field: nosuch", 9, 36),
        ("PIE-S2104", wrong_type.format("Bool"), 10, 19),
        ("PIE-S2102", "Unknown field: unknown_sibling", 10, 40),
        ("PIE-S2104", wrong_type.format("Int"), 11, 27),
        ("PIE-S2102", "Unknown field: other", 11, 42),
        ("PIE-S2102", "Unknown field: bad", 12, 50),
    ]


@pytest.mark.parametrize(
    "erroneous", [False, True], ids=["valid-null", "binding-error"]
)
def test_null_binding_name_suppression_is_not_error_evidence(erroneous: bool) -> None:
    source = (
        Q1_SOURCE + "table projected:\n"
        "    from users\n"
        "\n"
        f"    let k = {'None if missing else None' if erroneous else 'None'}\n"
        "    select:\n"
        "        v = coalesce(k, 1)\n"
    )
    if erroneous:
        # The binding's own error is the only one: its use adds none.
        assert [
            (d.code, d.message, d.location.line, d.location.column)
            for d in check(source).diagnostics
        ] == [("PIE-S2102", "Unknown field: missing", 9, 21)]
    else:
        assert _items(source) == {"v": ("Int", "non_null", "known")}


def test_q1_new_type_checks_expand_source_aliases_without_changing_child_identity() -> (
    None
):
    source = (
        "type Age = Int\n"
        "type Flag = Bool\n"
        "type Moment = Timestamp\n"
        "type Money = Decimal(9, 2)\n"
        "shape Event:\n"
        "    age: Age\n"
        "    flag: Flag\n"
        "    happened: Moment\n"
        "    amount: Money\n"
        'source events: Event = postgres.table("events")\n'
        "table projected:\n"
        "    from events\n"
        "    where not flag\n"
        "    select:\n"
        "        converted = Float(age)\n"
        "        choice = 1 if flag else 2\n"
        "        direction = sign(age)\n"
        "        calendar = year(happened)\n"
        "        magnitude = abs(amount)\n"
    )
    assert not [
        diagnostic
        for diagnostic in check(source).diagnostics
        if diagnostic.severity == "error"
    ]
    assert [name for name, _, _ in _items(source).values()] == [
        "Float",
        "Int",
        "Int",
        "Int",
        "Decimal",
    ]


def test_q1_nominal_enum_is_not_a_bool_alias() -> None:
    result = check(
        "enum Flag:\n"
        "    yes\n"
        "shape Event:\n"
        "    flag: Flag\n"
        'source events: Event = postgres.table("events")\n'
        "table projected:\n"
        "    from events\n"
        "    where not flag\n"
        "    select:\n"
        "        flag\n"
    )
    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2105"]


@pytest.mark.parametrize(
    ("expression", "code", "message"),
    [
        ("1 if count else 2", "PIE-S2105", "expected Bool condition"),
        ('coalesce(count, "unknown")', "PIE-S2104", "expected same canonical type"),
        (
            'nullif(count, "unknown")',
            "PIE-S2104",
            "expected same canonical comparable type",
        ),
        ("name like count", "PIE-S2105", "expected Text operands"),
        (
            'name not like "Hello!"',
            "PIE-S2105",
            "does not end in the escape character !",
        ),
        ('substr("abc", 0, 2)', "PIE-S2104", "start must be a positive Int literal"),
    ],
)
def test_q1_closed_expression_rules_fail_with_deterministic_diagnostics(
    expression: str,
    code: str,
    message: str,
) -> None:
    result = check(
        Q1_SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        f"        value = {expression}\n"
    )

    matching = [
        diagnostic
        for diagnostic in result.diagnostics
        if diagnostic.code == code and message in diagnostic.message
    ]
    assert len(matching) == 1


def test_like_patterns_with_paired_or_inner_escapes_are_accepted() -> None:
    result = check(
        Q1_SOURCE + "table projected:\n"
        "    from users\n"
        '    where name like "100!!" or name like "wow!%"\n'
        "    select:\n"
        "        name\n"
    )

    # Before: `like "Hello!"` also checked OK although PostgreSQL rejects it.
    assert result.diagnostics == ()


@pytest.mark.parametrize(
    ("body", "line", "column"),
    [
        ("    where name like pattern\n    select:\n        name\n", 11, 11),
        ("    where name not like (alias)\n    select:\n        name\n", 11, 11),
        ("    select:\n        name\n        m = name like pattern\n", 13, 13),
        (
            "    let m = name like alias\n    where m\n    select:\n        name\n",
            11,
            13,
        ),
        ("    let m = name like pattern\n    select:\n        name\n", 11, 13),
    ],
    ids=("where", "parenthesized-chain", "select", "let-read", "let-unread"),
)
def test_let_bound_like_pattern_ending_in_the_escape_is_refused(
    body: str,
    line: int,
    column: int,
) -> None:
    result = check(
        Q1_SOURCE + "table projected:\n"
        "    from users\n"
        "\n"
        '    let pattern = "abc!"\n'
        "    let alias = pattern\n" + body
    )

    # Before: a let-bound "abc!" passed check and emitted the SQL the direct
    # literal is refused for; inside another binding it still passed, since
    # let bodies were typed without the earlier bindings' expressions.
    assert [
        (diagnostic.code, diagnostic.location.line, diagnostic.location.column)
        for diagnostic in result.diagnostics
    ] == [("PIE-S2105", line, column)]


@pytest.mark.parametrize(
    "body",
    [
        "    select:\n        count\n        value = Float(nothing)\n",
        "    let value = Float(nothing)\n"
        "    select:\n        count\n        copy = value\n",
    ],
    ids=("select", "let"),
)
def test_let_bound_null_cast_is_refused_like_the_null_literal(body: str) -> None:
    result = check(
        Q1_SOURCE + "table projected:\n"
        "    from users\n"
        "\n"
        "    let nothing = None\n" + body
    )

    # Before: `cast(nothing as Float)` passed check and emission refused it,
    # and inside another binding it still passed.
    assert [
        (diagnostic.code, diagnostic.message) for diagnostic in result.diagnostics
    ] == [
        (
            "PIE-S2105",
            "Invalid cast from null to Float: Float takes an Int or a Decimal",
        )
    ]


@pytest.mark.parametrize(
    ("expression", "attempted"),
    [
        ("Float(Float(count))", "Float to Float"),
        ("Float(None)", "null to Float"),
    ],
)
def test_invalid_cast_echoes_the_attempted_pair(
    expression: str,
    attempted: str,
) -> None:
    result = check(
        "type Age = Int\n"
        "shape Person:\n"
        "    count: Int\n"
        "    ratio: Float\n"
        "    name: Text\n"
        "    age: Age\n"
        'source people: Person = postgres.table("people")\n'
        "table projected:\n"
        "    from people\n"
        "    select:\n"
        f"        value = {expression}\n"
    )

    assert [
        (diagnostic.code, diagnostic.message, diagnostic.location.column)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ] == [
        (
            "PIE-S2105",
            f"Invalid cast from {attempted}: Float takes an Int or a Decimal",
            17,
        )
    ]


_WINDOW_HINT = "in a SELECT item)"
_CAST_HINT = "Float takes an Int or a Decimal"
_SUBSTR_BOUNDS_MESSAGE = (
    "Invalid arguments for function substr: start must be a positive Int literal "
    "(the first character is at 1) and count must be a non-negative Int literal"
)


@pytest.mark.parametrize(
    ("expression", "code", "message"),
    [
        ("frob(None)", "PIE-S2103", "Unknown function: frob"),
        ("frob(price / 2)", "PIE-S2103", "Unknown function: frob"),
        (
            "month(price / 2, price / 2)",
            "PIE-S2104",
            "Invalid arguments for function month: expected 1, got 2",
        ),
        (
            "Float(None)",
            "PIE-S2105",
            f"Invalid cast from null to Float: {_CAST_HINT}",
        ),
        (
            "row_number()",
            "PIE-S2103",
            "Window function needs a `window` specification: row_number (write "
            f"`row_number() window(order by ...)` {_WINDOW_HINT}",
        ),
        (
            "lag(count)",
            "PIE-S2103",
            "Window function needs a `window` specification: lag (write "
            f"`lag(...) window(order by ...)` {_WINDOW_HINT}",
        ),
        (
            "first_value(price / 2)",
            "PIE-S2103",
            "Window function needs a `window` specification: first_value (write "
            f"`first_value(...) window(order by ...)` {_WINDOW_HINT}",
        ),
        ("substr(coalesce(None, None), 0, 2)", "PIE-S2104", _SUBSTR_BOUNDS_MESSAGE),
        ("lower(None)", None, None),
        ("substr(coalesce(None, None), 1, 2)", None, None),
    ],
)
def test_type_independent_call_and_cast_checks_ignore_unknown_operands(
    expression: str, code: str | None, message: str | None
) -> None:
    result = check(
        "shape Person:\n"
        "    count: Int\n"
        "    price: Decimal\n"
        'source people: Person = postgres.table("people")\n'
        "table projected:\n"
        "    from people\n"
        "    select:\n"
        f"        value = {expression}\n"
    )

    assert [
        (diagnostic.code, diagnostic.message, diagnostic.location.column)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ] == ([] if code is None else [(code, message, 17)])


@pytest.mark.parametrize(
    ("source", "expected"),
    (
        # The operand reported its own error: no PIE-S2105 beside it.
        (
            "shape Person:\n"
            "    count: Int\n"
            'source people: Person = postgres.table("people")\n'
            "table projected:\n"
            "    from people\n"
            "    select:\n"
            "        value = Float(missing)\n",
            [("PIE-S2102", "Unknown field: missing")],
        ),
        # An unknown input row explains no cast but the Float one, which alone
        # reads the operand's type.
        (
            'source people = postgres.table("people")\n'
            "table projected:\n"
            "    from people\n"
            "    select:\n"
            "        value = Float(x)\n",
            [],
        ),
    ),
)
def test_only_an_operand_error_explains_an_unknown_cast_operand(
    source: str, expected: list[tuple[str, str]]
) -> None:
    result = check(source, "main.pietto", "--check-mode", "loose")

    assert [
        (diagnostic.code, diagnostic.message) for diagnostic in result.diagnostics
    ] == expected


@pytest.mark.parametrize(
    ("relation", "expression", "expected"),
    [
        ("people", "foo(amount)", [("PIE-S2103", "Unknown function: foo", 5, 17)]),
        (
            "people",
            "lag(amount)",
            [
                (
                    "PIE-S2103",
                    "Window function needs a `window` specification: lag (write "
                    f"`lag(...) window(order by ...)` {_WINDOW_HINT}",
                    5,
                    17,
                )
            ],
        ),
        (
            "people",
            "row_number(amount)",
            [
                (
                    "PIE-S2103",
                    "Window function needs a `window` specification: row_number "
                    f"(write `row_number(...) window(order by ...)` {_WINDOW_HINT}",
                    5,
                    17,
                )
            ],
        ),
        (
            "people",
            "sign(amount, amount)",
            [
                (
                    "PIE-S2104",
                    "Invalid arguments for function sign: expected 1, got 2",
                    5,
                    17,
                )
            ],
        ),
        (
            "people",
            "year(amount, amount)",
            [
                (
                    "PIE-S2104",
                    "Invalid arguments for function year: expected 1, got 2",
                    5,
                    17,
                )
            ],
        ),
        # The callee is resolved first: an unknown caller is reported, and
        # an argument keeps its own error.
        (
            "people",
            "foo(bar(amount))",
            [
                ("PIE-S2103", "Unknown function: foo", 5, 17),
                ("PIE-S2103", "Unknown function: bar", 5, 21),
            ],
        ),
        (
            "nowhere",
            "foo(amount)",
            [
                ("PIE-S2301", "Unknown relation: nowhere", 3, 5),
                ("PIE-S2103", "Unknown function: foo", 5, 17),
            ],
        ),
        (
            "people",
            "substr(amount, 0, -1)",
            [("PIE-S2104", _SUBSTR_BOUNDS_MESSAGE, 5, 17)],
        ),
        (
            "people",
            "substr(amount, start, 2)",
            [("PIE-S2104", _SUBSTR_BOUNDS_MESSAGE, 5, 17)],
        ),
        # Checks that read an argument's type stay gradual.
        ("people", "upper(amount)", []),
        ("people", "sign(amount)", []),
        ("people", "year(amount)", []),
        ("people", "substr(amount, 1, 2)", []),
        ("people", "lower(trim(amount))", []),
        ("people", "Float(amount)", []),
    ],
)
def test_unknown_input_row_hides_no_type_independent_call_check(
    relation: str, expression: str, expected: list[tuple[str, str, int, int]]
) -> None:
    result = check(
        'source people = postgres.table("people")\n'
        "table projected:\n"
        f"    from {relation}\n"
        "    select:\n"
        f"        value = {expression}\n",
        "main.pietto",
        "--check-mode",
        "loose",
    )

    assert [
        (
            diagnostic.code,
            diagnostic.message,
            diagnostic.location.line,
            diagnostic.location.column,
        )
        for diagnostic in result.diagnostics
    ] == expected


def test_unused_let_over_an_unknown_input_row_keeps_its_call_errors() -> None:
    # As over a shaped source, an unused binding is still checked.
    result = check(
        'source people = postgres.table("people")\n'
        "table projected:\n"
        "    from people\n"
        "\n"
        "    let x = foo(amount)\n"
        "    let y = lag(amount)\n"
        "    let z = sign(amount, amount)\n"
        "    let s = substr(amount, 0, 2)\n"
        "    select:\n"
        "        id\n",
        "main.pietto",
        "--check-mode",
        "loose",
    )

    assert [
        (
            diagnostic.code,
            diagnostic.message,
            diagnostic.location.line,
            diagnostic.location.column,
        )
        for diagnostic in result.diagnostics
    ] == [
        ("PIE-S2103", "Unknown function: foo", 5, 13),
        (
            "PIE-S2103",
            "Window function needs a `window` specification: lag (write "
            f"`lag(...) window(order by ...)` {_WINDOW_HINT}",
            6,
            13,
        ),
        ("PIE-S2104", "Invalid arguments for function sign: expected 1, got 2", 7, 13),
        ("PIE-S2104", _SUBSTR_BOUNDS_MESSAGE, 8, 13),
    ]


def test_a_conditional_condition_known_not_to_be_bool_is_refused_beside_unknowns() -> (
    None
):
    """A condition of a known type that is not Bool is PIE-S2105 also beside a
    branch of unknown type, and over an unknown input row a built-in call is
    a condition of the result type its signature fixes, also as a `let:`
    value (before: each accepted). A condition of unknown type stays
    accepted, and a branch with an error of its own still explains it."""
    unknown_row = check(
        'source people = postgres.table("people")\n'
        "table projected:\n"
        "    from people\n"
        "\n"
        "    let c = len(name)\n"
        "    select:\n"
        "        a = 1 if len(name) else 2\n"
        "        b = name if 5 else 2\n"
        "        d = 1 if 'x' else name\n"
        "        e = 1 if c else 2\n"
        "        f = 1 if name else 2\n"
        "        g = 1 if contains(name, 'x') else 2\n",
        "main.pietto",
        "--check-mode",
        "loose",
    )
    known_row = check(
        "shape Person:\n"
        "    count: Int\n"
        'source people: Person = postgres.table("people")\n'
        "table projected:\n"
        "    from people\n"
        "    select:\n"
        "        a = missing if 5 else 2\n"
        "        b = 1 if count else missing\n"
    )

    condition = "Invalid operands for operator conditional: expected Bool condition"
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in (*unknown_row.diagnostics, *known_row.diagnostics)
    ] == [
        *(
            (
                "PIE-S2105",
                f"{condition}; a condition is a test: write `{way}`",
                line,
                13,
            )
            for line, way in (
                (7, "x != 0"),
                (8, "x != 0"),
                (9, 'x != ""'),
                (10, "c != 0` for `c"),
            )
        ),
        ("PIE-S2102", "Unknown field: missing", 7, 13),
        ("PIE-S2102", "Unknown field: missing", 8, 29),
    ]


COMPARISON_SOURCE = (
    "type Age = Int\n"
    "enum Status:\n"
    "    active\n"
    "enum Phase:\n"
    "    active\n"
    "    done\n"
    "type Stage = Status\n"
    "shape Point:\n"
    "    x: Int\n"
    "shape Item:\n"
    "    count: Int\n"
    "    ratio: Float\n"
    "    amount: Decimal\n"
    "    name: Text\n"
    "    email: Text | None\n"
    "    active: Bool\n"
    "    born: Date\n"
    "    created_at: Timestamp\n"
    "    token: UUID\n"
    "    payload: Json | None\n"
    "    blob: Bytes | None\n"
    "    anything: Any | None\n"
    "    home: Point | None\n"
    "    status: Status\n"
    "    phase: Phase\n"
    "    stage: Stage\n"
    "    age: Age\n"
    'source items: Item = postgres.table("items")\n'
    "table projected:\n"
    "    from items\n"
)
COMPARISON_WHERE_LINE = COMPARISON_SOURCE.count("\n") + 1


# The PIE-S2105 comparison hints: a literal takes the other operand's type; two reads need one type.
LIT = "write the literal in the other operand's type"
TWO = "compare two values of one type; in a JOIN `on`, match keys of one type"
NUM = "compare a number with a number, such as an unquoted literal"


@pytest.mark.parametrize(
    ("predicate", "operator", "column", "got"),
    [
        ('count == "x"', "==", 11, ", got Int and Text; " + NUM),
        ("active == 1", "==", 11, ", got Bool and Int; " + LIT),
        ('active != "true"', "!=", 11, ", got Bool and Text; " + LIT),
        ("token == 1", "==", 11, ", got UUID and Int; " + LIT),
        ("created_at == 5", "==", 11, ", got Timestamp and Int; " + LIT),
        ("born < 5", "<", 11, ", got Date and Int; " + LIT),
        ("ratio > active", ">", 11, ", got Float and Bool; " + TWO),
        ("amount <= created_at", "<=", 11, ", got Decimal and Timestamp; " + TWO),
        ("token >= born", ">=", 11, ", got UUID and Date; " + TWO),
        ('email is None or count == "x"', "==", 28, ", got Int and Text; " + NUM),
        ('1 <= count <= "z"', "between", 11, ", got Int and Text; " + NUM),
        # One null bound leaves the other to check (before: not checked).
        ('None <= count <= "z"', "between", 11, ", got Int and Text; " + NUM),
        ('"z" <= count <= None', "between", 11, ", got Int and Text; " + NUM),
        # Before: an enum, a shape, `Bytes` or `Json` operand was not
        # checked, and PostgreSQL rejected `"status" = 1` (operator does not
        # exist: status = integer). An enum compares with its own enum and
        # its labels, and a shape with its shape.
        ("status == 1", "==", 11, ", got Status and Int; " + LIT),
        ("count != status", "!=", 11, ", got Int and Status; " + TWO),
        ("stage < 1", "<", 11, ", got Status and Int; " + LIT),
        ("status == phase", "==", 11, ", got Status and Phase; " + TWO),
        ('status == "done"', "==", 11, ", got Status and Text; " + LIT),
        ("status == name", "==", 11, ", got Status and Text; " + TWO),
        ('"active" <= status <= 1', "between", 11, ", got Status and Int; " + LIT),
        ("home == 1", "==", 11, ", got Point and Int; " + TWO),
        ('home == "x"', "==", 11, ", got Point and Text; " + TWO),
        ("blob == 1", "==", 11, ", got Bytes and Int; " + LIT),
        ("payload > count", ">", 11, ", got Json and Int; " + TWO),
        # Before: any Text operand, not only a literal, was accepted against
        # a type whose only constant form is a Text literal, and PostgreSQL
        # rejected `"born" = "name"` (operator does not exist: date = text).
        ("born == name", "==", 11, ", got Date and Text; " + TWO),
        ("created_at >= lower(name)", ">=", 11, ", got Timestamp and Text; " + TWO),
        ("token == email", "==", 11, ", got UUID and Text; " + TWO),
        ("blob == name", "==", 11, ", got Bytes and Text; " + TWO),
        ("payload == name", "==", 11, ", got Json and Text; " + TWO),
    ],
)
def test_comparison_operands_of_different_families_report_s2105(
    predicate: str,
    operator: str,
    column: int,
    got: str,
) -> None:
    for mode in _MODES:
        result = check(
            _comparison_source(predicate), "main.pietto", "--check-mode", mode
        )

        assert [
            (
                diagnostic.code,
                diagnostic.severity,
                diagnostic.message,
                diagnostic.location.line,
                diagnostic.location.column,
            )
            for diagnostic in result.diagnostics
        ] == [
            (
                "PIE-S2105",
                "error",
                f"Invalid operands for operator {operator}: "
                f"expected comparable operands{got}",
                COMPARISON_WHERE_LINE,
                column,
            )
        ], mode


NULL_LET_SOURCE = (
    COMPARISON_SOURCE + "\n    let nothing = None\n    let alias = nothing\n"
)


@pytest.mark.parametrize(
    ("predicate", "operator", "remedy", "column"),
    [
        ("email == None", "==", "is None", 11),
        ("None == email", "==", "is None", 11),
        ("email != None", "!=", "is not None", 11),
        ("count < None", "<", None, 11),
        ("count <= None", "<=", None, 11),
        ("None > count", ">", None, 11),
        ("count >= None", ">=", None, 11),
        ("email == nothing", "==", "is None", 11),
        ("email != alias", "!=", "is not None", 11),
        # Before: null against null also suggested `is null`/`is not null`,
        # although `null is null` is TRUE.
        ("None == None", "==", None, 11),
        ("nothing != alias", "!=", None, 11),
        ("alias == None", "==", None, 11),
        ('name == "x" and not (email == None)', "==", "is None", 32),
        ("1 <= None <= count", "between", None, 11),
        ("nothing <= count <= alias", "between", None, 11),
        ("count in (None, nothing)", "in", "is None", 11),
        ("count not in (None)", "not in", "is not None", 11),
        ("None in (1, count)", "in", None, 11),
        ("nothing not in (1)", "not in", None, 11),
    ],
)
def test_comparison_with_null_is_refused_as_never_true(
    predicate: str,
    operator: str,
    remedy: str | None,
    column: int,
) -> None:
    source = f"{NULL_LET_SOURCE}    where {predicate}\n    select:\n        count\n"
    message = (
        f"Invalid operands for operator {operator}: comparison with null is never true"
    )
    if remedy is not None:
        message += f"; write `{remedy}` instead"
    for mode in _MODES:
        result = check(source, "main.pietto", "--check-mode", mode)

        # Before: each passed check and emitted a test such as `= NULL`.
        assert [
            (
                diagnostic.code,
                diagnostic.severity,
                diagnostic.message,
                diagnostic.location.line,
                diagnostic.location.column,
            )
            for diagnostic in result.diagnostics
        ] == [("PIE-S2105", "error", message, COMPARISON_WHERE_LINE + 3, column)]


@pytest.mark.parametrize(
    "predicate",
    [
        "None <= count <= 10",
        "1 <= count <= nothing",
        "count in (1, None)",
        "count not in (1, nothing)",
        "None in ()",
    ],
)
def test_null_operands_that_can_be_false_or_match_are_not_refused(
    predicate: str,
) -> None:
    result = check(
        f"{NULL_LET_SOURCE}    where {predicate}\n    select:\n        count\n",
        "main.pietto",
        "--check-mode",
        "strict",
    )

    # A None option written in a list is accepted with a warning that it
    # never matches (PIE-S2107).
    assert [(item.code, item.severity) for item in result.diagnostics] == (
        [("PIE-S2107", "warning")] if predicate == "count in (1, None)" else []
    )


@pytest.mark.parametrize(
    "predicate",
    [
        "count == 1",
        "ratio > 1",
        "amount > 10.5",
        "amount >= count",
        'name == "x"',
        "name < email",
        "active == False",
        "born <= created_at",
        'created_at >= "2024-01-01"',
        'token == "00000000-0000-0000-0000-000000000000"',
        "token != token",
        "payload == payload",
        'payload == "{}"',
        'blob != "x"',
        "anything == anything",
        "anything == 1",
        'anything == "x"',
        "home == home",
        'status == "active"',
        "status == stage",
        'stage != "active"',
        '"active" <= status <= "active"',
        "age > 18",
        "email == name",
        'coalesce(email, None) == "x"',
        'email is None or email == "x"',
        "1 <= count <= 10",
        "None <= count <= 10",
        "1 <= count <= None",
    ],
)
def test_comparable_or_unchecked_operands_keep_bool(predicate: str) -> None:
    result = check(
        _comparison_source(predicate), "main.pietto", "--check-mode", "strict"
    )

    assert result.diagnostics == ()
    items = _items(
        f"{COMPARISON_SOURCE}    select:\n        count\n        value = {predicate}\n"
    )
    may_be_none = {"email", "payload", "anything", "home", "blob", "None"}
    nullable = may_be_none & set(re.findall(r"\w+", predicate))
    assert items["value"] == ("Bool", "nullable" if nullable else "non_null", "known")


@pytest.mark.parametrize(
    "predicate",
    [
        "count if active else None <= count <= 1",
        "count if active else 0 <= count <= None",
    ],
)
def test_a_between_with_one_null_bound_is_a_bool_where_it_is_used(
    predicate: str,
) -> None:
    """A `between` with one null bound is a `Bool`, so a conditional with an
    `Int` branch is refused. Before, it had no type and the WHERE passed, and
    PostgreSQL rejected the emitted `CASE WHEN ... THEN "count" ELSE ...`."""
    result = check(_comparison_source(predicate))

    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
    ] == [
        (
            "PIE-S2105",
            "Invalid operands for operator conditional: expected same canonical "
            "branch types, got Int and Bool",
            COMPARISON_WHERE_LINE,
            11,
        )
    ]


@pytest.mark.parametrize(
    "predicate",
    ["email is None", "token is not None", "created_at is None", "payload is not None"],
)
def test_null_tests_have_no_operand_pair_to_check(predicate: str) -> None:
    result = check(
        _comparison_source(predicate), "main.pietto", "--check-mode", "strict"
    )

    assert result.diagnostics == ()
    items = _items(
        f"{COMPARISON_SOURCE}    select:\n        count\n        value = {predicate}\n"
    )
    assert items["value"] == ("Bool", "non_null", "known")


# Single-file row fields keep alias names; `years` is a two-step alias chain.
ALIAS_COMPARISON_SOURCE = (
    "type Age = Int\n"
    "type Years = Age\n"
    "type Tag = Text\n"
    "shape Person:\n"
    "    id: Int\n"
    "    age: Age\n"
    "    years: Years\n"
    "    tag: Tag\n"
    '{check}source people: Person = postgres.table("people")\n'
    "table projected:\n"
    "    from people\n"
    "{clauses}"
)


@pytest.mark.parametrize(
    ("named_check", "clauses", "operator", "line", "column", "got"),
    [
        (
            "",
            '    where years == "x"\n    select:\n        id\n',
            "==",
            12,
            11,
            ", got Int and Text; " + NUM,
        ),
        (
            "",
            '    select:\n        id\n        flag = age == "x"\n',
            "==",
            14,
            16,
            ", got Int and Text; " + NUM,
        ),
        (
            "",
            "\n    let bad = tag > 5\n    where bad\n    select:\n        id\n",
            ">",
            13,
            15,
            ", got Text and Int; compare a Text with a Text, such as a quoted literal",
        ),
        (
            '    named = check(\n        age == "x")\n',
            "    select:\n        id\n",
            "==",
            10,
            9,
            ", got Int and Text; " + NUM,
        ),
        (
            "",
            '    select:\n        id\n    order by:\n        years == "x"\n',
            "==",
            15,
            9,
            ", got Int and Text; " + NUM,
        ),
        (
            "",
            '    where "a" <= years <= "b"\n    select:\n        id\n',
            "between",
            12,
            11,
            ", got Int and Text; " + NUM,
        ),
    ],
)
def test_alias_operands_are_compared_as_their_expansion(
    named_check: str,
    clauses: str,
    operator: str,
    line: int,
    column: int,
    got: str,
) -> None:
    result = check(ALIAS_COMPARISON_SOURCE.format(check=named_check, clauses=clauses))

    assert [
        (
            diagnostic.code,
            diagnostic.message,
            diagnostic.location.line,
            diagnostic.location.column,
        )
        for diagnostic in result.diagnostics
    ] == [
        (
            "PIE-S2105",
            f"Invalid operands for operator {operator}: expected comparable operands{got}",
            line,
            column,
        )
    ]


@pytest.mark.parametrize(
    ("named_check", "clauses"),
    [
        ("", '    where years >= age and tag == "x"\n    select:\n        id\n'),
        ("", "    select:\n        id\n        flag = years == 18\n"),
        (
            "",
            '\n    let ok = tag < "m"\n    where ok\n    select:\n        id\n',
        ),
        ("    named = check(\n        age >= 18)\n", "    select:\n        id\n"),
        ("", "    select:\n        id\n    order by:\n        years >= 18\n"),
        ("", "    where age <= years <= 10\n    select:\n        id\n"),
    ],
)
def test_alias_operands_of_one_family_keep_bool(named_check: str, clauses: str) -> None:
    result = check(
        ALIAS_COMPARISON_SOURCE.format(check=named_check, clauses=clauses),
        "main.pietto",
        "--check-mode",
        "strict",
    )

    assert result.diagnostics == ()


ALIAS_SATISFYING_CLAUSES = (
    "    group by:\n"
    "        age\n"
    "    select:\n"
    "        age\n"
    "        n = count()\n"
    "    having:\n"
    "        {predicate}\n"
)


def test_alias_group_keys_in_satisfying_are_compared_as_their_expansion() -> None:
    rejected, accepted = (
        check(
            ALIAS_COMPARISON_SOURCE.format(
                check="",
                clauses=ALIAS_SATISFYING_CLAUSES.format(predicate=predicate),
            ),
            "main.pietto",
            "--check-mode",
            "strict",
        )
        for predicate in ('age == "x"', "age > 1")
    )

    assert [
        (
            diagnostic.code,
            diagnostic.message,
            diagnostic.location.line,
            diagnostic.location.column,
        )
        for diagnostic in rejected.diagnostics
    ] == [
        (
            "PIE-S2105",
            "Invalid operands for operator ==: expected comparable operands, got Int "
            "and Text; " + NUM,
            18,
            9,
        )
    ]
    assert accepted.diagnostics == ()


def test_unknown_call_is_reported_before_its_bare_name_arguments() -> None:
    result = check(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    where unknown_call(missing) >= 1\n"
        "    select:\n"
        "        id\n"
    )

    # The callee is resolved first; a bare name it is given, which may name a
    # row, is no field read.
    assert [
        (diagnostic.code, diagnostic.message) for diagnostic in result.diagnostics
    ] == [("PIE-S2103", "Unknown function: unknown_call")]


@pytest.mark.parametrize(
    "line_one,column",
    # An indented first code line is a parse error (PIE-P1000), so line 1
    # starts a semantic file at column 1, after spaces or after a comment.
    [
        ("", 1),
        ("\n", 1),
        ("    \n", 5),
        ("# head\n", 7),
        ("   # head\n", 10),
    ],
    ids=["plain", "empty", "spaces", "comment", "spaced_comment"],
)
def test_deep_binary_expression_returns_semantic_recursion_diagnostic(
    line_one: str, column: int
) -> None:
    # The whole file: line 1 from its first character other than a space, or
    # from just after its last one when it holds only spaces and a comment.
    expression = " + ".join(["1"] * 1200)
    result = check(f"{line_one}derive total() -> Int:\n    return {expression}\n")

    assert len(result.diagnostics) == 1
    diagnostic = result.diagnostics[0]
    assert diagnostic.code == "PIE-S2006"
    assert diagnostic.severity == "error"
    assert "recursion limit" in diagnostic.message
    location = diagnostic.location
    assert (
        location.line,
        location.column,
        location.end_line,
        location.end_column,
    ) == (1, column, 2 + line_one.count("\n"), 4809)


_NESTING_SOURCES = (
    "shape A:\n"
    "    id: Int\n"
    'source xs: A = postgres.table("xs")\n'
    'source ys: A = postgres.table("ys")\n'
)
_S2006_MESSAGE = "Semantic analysis recursion limit exceeded while processing source."


def _nested_source(position: str, levels: int) -> str:
    """Return a file whose deepest expression nests exactly ``levels`` levels."""

    if position == "where":
        conjuncts = " and ".join(["id == 1"] * (levels - 1))
        return (
            f"{_NESTING_SOURCES}table q:\n    from xs\n    where {conjuncts}\n"
            "    select:\n        id\n"
        )
    if position == "select":
        terms = " + ".join(["id"] * levels)
        return f"{_NESTING_SOURCES}table q:\n    from xs\n    select:\n        x = {terms}\n"
    if position == "relationship":
        conjuncts = " and ".join(["a.id == b.id"] * (levels - 1))
        return f"{_NESTING_SOURCES}relationship r(a: A, b: A):\n    {conjuncts}\n"
    if position == "frame":
        # The window use is one level and its frame offset the rest.
        offset = " + ".join(["1"] * (levels - 1))
        return (
            f"{_NESTING_SOURCES}query q:\n"
            "    from xs\n"
            "    select:\n"
            "        r = last_value(id) window(\n"
            "            order by\n"
            "                id\n"
            f"            range between {offset} preceding and current row)\n"
        )
    conjuncts = " and ".join(["self > 0"] * (levels - 1))
    return f"type Positive = Int:\n    ensure {conjuncts}\n"


@pytest.mark.parametrize(
    "position", ["where", "select", "relationship", "ensure", "frame"]
)
def test_an_expression_nested_past_450_levels_is_s2006_wherever_it_is(
    position: str,
) -> None:
    # Before, the limit was wherever Python's recursion limit happened to fall
    # for the caller: about 990 levels in a relationship or a type rule, and
    # about 490 in a window frame offset, which the first bound did not read.
    accepted = check(_nested_source(position, 450))
    source = _nested_source(position, 451)
    refused = check(source)
    # The file's span ends after its last character.
    lines = source.rstrip("\n").split("\n")

    # A computed RANGE offset is refused (PIE-S2104), but not past the bound.
    assert [diagnostic.code for diagnostic in accepted.diagnostics] == (
        ["PIE-S2104"] if position == "frame" else []
    )
    assert [
        (
            diagnostic.code,
            diagnostic.severity,
            diagnostic.message,
            diagnostic.location.line,
            diagnostic.location.column,
            diagnostic.location.end_line,
            diagnostic.location.end_column,
        )
        for diagnostic in refused.diagnostics
    ] == [
        (
            "PIE-S2006",
            "error",
            _S2006_MESSAGE,
            1,
            1,
            len(lines),
            len(lines[-1]) + 1,
        )
    ]


@pytest.mark.parametrize("position", ["where", "frame"])
def test_every_command_treats_an_expression_past_the_bound_alike(
    position: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    # Before, `emit-sql` wrote SQL for a WHERE that `check` refused, and every
    # command accepted a frame offset just past the bound.
    text_commands = (
        ["check"],
        ["emit-sql", "--dialect", "postgres"],
        ["emit-sql", "--dialect", "mysql"],
        ["explain"],
    )
    json_commands = (
        ["check", "--format", "json"],
        ["emit-sql", "--dialect", "postgres", "--format", "json"],
        ["explain", "--format", "json"],
    )
    accepted = tmp_path / "accepted.pietto"
    accepted.write_text(_nested_source(position, 450), encoding="utf-8")
    refused = tmp_path / "refused.pietto"
    refused.write_text(_nested_source(position, 451), encoding="utf-8")

    for command in (*text_commands, *json_commands):
        assert cli.main([*command, str(refused)]) == 1, command
        captured = capsys.readouterr()
        if command in text_commands:
            assert (captured.out, captured.err) == (
                "",
                f"{refused}:1:1 PIE-S2006 error: {_S2006_MESSAGE}\n",
            )
        else:
            diagnostics = json.loads(captured.out)["diagnostics"]
            assert [(d["code"], d["message"]) for d in diagnostics] == [
                ("PIE-S2006", _S2006_MESSAGE)
            ]
    for command in (["check"], ["emit-sql", "--dialect", "postgres"], ["explain"]):
        status = cli.main([*command, str(accepted)])
        assert "PIE-S2006" not in capsys.readouterr().err
        # A computed RANGE offset is refused (PIE-S2104).
        assert status == int(position == "frame")


def _comparison_source(predicate: str) -> str:
    return f"{COMPARISON_SOURCE}    where {predicate}\n    select:\n        count\n"


@pytest.mark.parametrize("mode", _MODES)
def test_join_tail_expressions_use_unique_fields_and_outer_nullability(
    mode: str,
) -> None:
    source = (
        Q1_SOURCE + "shape Tag:\n"
        "    rank: Int\n"
        "    label: Text\n"
        'source tags: Tag = postgres.table("tags")\n'
        "def echo(x: Text | None) -> Text | None: return x\n"
        "table projected:\n"
        "    from users\n"
        "    let tag = tags\n"
        "    left join tag on users.count == tag.rank\n"
        "    let copied = tag.label\n"
        "    where label is None\n"
        "    select:\n"
        "        user_count = users.count\n"
        "        tag_rank = tag.rank\n"
        "        caption = label\n"
        "        echoed = echo(copied)\n"
        "    order by:\n"
        "        label\n"
    )
    assert check(source, "main.pietto", "--check-mode", mode).diagnostics == ()
    # Only user_count is non-null: a def of a non-null parameter refuses the
    # three fields the LEFT JOIN may null.
    reader = (
        "def need_int(x: Int) -> Int: return x\n"
        "def need_text(x: Text) -> Text: return x\n"
        "query reader:\n"
        "    from projected\n"
        "    select:\n"
        "        a = need_int(user_count)\n"
        "        b = need_int(tag_rank)\n"
        "        c = need_text(caption)\n"
        "        d = need_text(echoed)\n"
    )
    line = source.count("\n") + 7
    assert [(d.code, d.location.line) for d in check(source + reader).diagnostics] == [
        ("PIE-S2395", line),
        ("PIE-S2395", line + 1),
        ("PIE-S2395", line + 2),
    ]


def test_relation_expression_typing_uses_the_supplied_joined_input_row() -> None:
    source = (
        Q1_SOURCE + "shape Peer:\n"
        "    extra: Int\n"
        'source peers: Peer = postgres.table("peers")\n'
        "table projected:\n"
        "    from users\n"
        "    let peer = peers\n"
        "    left join peer on users.count == peer.extra\n"
        "    where extra > 0\n"
        "    select:\n"
        "        extra = users.count\n"
        "        peer_count = peer.extra\n"
        "        computed = extra + 1\n"
        "    order by:\n"
        "        extra\n"
    )
    # The bare ORDER BY key finds the joined row's peer.extra beside the
    # SELECT output `extra`, so it names neither (S2); the bare WHERE read is
    # the joined row's peer.extra, which the LEFT JOIN may null.
    assert [
        (
            item.code,
            item.severity,
            item.message,
            item.location.line,
            item.location.column,
            item.location.end_line,
            item.location.end_column,
        )
        for item in check(source).diagnostics
    ] == [
        (
            "PIE-S2383",
            "warning",
            "`extra` is None where `left join peer` finds no match, so this WHERE "
            "test is never True on those rows and drops them, as `inner join peer` "
            "would; to keep them, move the test into the JOIN's `on`, or write "
            "`inner join peer` if only matched rows are wanted",
            13,
            11,
            13,
            20,
        ),
        (
            "PIE-S2102",
            "error",
            "Ambiguous field: extra is both the input field peer.extra and a "
            "SELECT output; write peer.extra, or give the output another name",
            19,
            9,
            19,
            14,
        ),
    ]


@pytest.mark.parametrize(
    ("declared", "nullability"),
    [("Int", "non_null"), ("Int | None", "nullable"), ("Count", "non_null")],
)
def test_float_constructor_uses_existing_cast_type_and_argument_identity(
    declared: str, nullability: str
) -> None:
    source = (
        "type Count = Int\n"
        f"shape Row:\n    count: {declared}\n"
        'source rows: Row = postgres.table("rows")\n'
        "query projected:\n    from rows\n    select:\n"
        "        value = Float(count)\n"
    )
    assert check(source).diagnostics == ()
    assert _items(source) == {"value": ("Float", nullability, "known")}


@pytest.mark.parametrize("operand", ['"text"', "True", "None", "Float(1)"])
def test_float_constructor_retains_existing_conversion_boundary(operand: str) -> None:
    result = check(
        "shape Row:\n    id: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query projected:\n    from rows\n    select:\n"
        f"        value = Float({operand})\n"
    )
    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2105"]
    assert result.diagnostics[0].message.endswith(": Float takes an Int or a Decimal")
    assert result.diagnostics[0].location.column == 17


def test_float_constructor_unknown_row_and_erroneous_argument_keep_cast_rules() -> None:
    unknown = check(
        'source rows = postgres.table("rows")\n'
        "query projected:\n    from rows\n    select:\n"
        "        value = Float(count)\n"
    )
    assert [
        (diagnostic.code, diagnostic.severity) for diagnostic in unknown.diagnostics
    ] == [("PIE-S2303", "warning")]
    erroneous = check(
        "shape Row:\n    count: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query projected:\n    from rows\n    select:\n"
        "        value = Float(missing)\n"
    )
    assert [diagnostic.code for diagnostic in erroneous.diagnostics] == ["PIE-S2102"]


def test_float_constructor_arity_errors_are_known_and_source_ordered() -> None:
    result = check(
        'source rows = postgres.table("rows")\n'
        "query projected:\n    from rows\n    select:\n"
        "        first = Float()\n"
        "        second = Float(Float(), 2)\n"
    )
    assert [
        (diagnostic.code, diagnostic.message, diagnostic.location.line)
        for diagnostic in result.diagnostics
    ] == [
        ("PIE-S2104", "Invalid arguments for constructor Float: expected 1, got 0", 5),
        ("PIE-S2104", "Invalid arguments for constructor Float: expected 1, got 2", 6),
        ("PIE-S2104", "Invalid arguments for constructor Float: expected 1, got 0", 6),
    ]


def test_a_single_file_int_literal_is_signed_64_bit(tmp_path: Path) -> None:
    source = SOURCE_64.format(
        "a = 9223372036854775807\n        b = -9223372036854775808\n"
        "        c = 9223372036854775808\n        d = -9223372036854775809\n"
        "        e = +9223372036854775808\n"
        "        f = id + 99999999999999999999 if id > 0 else 0"
    )
    errors = [
        (item.code, item.location.line, item.location.column, item.message)
        for item in check(source).diagnostics
        if item.severity == "error"
    ]

    outside = "is outside the signed 64-bit range from -9223372036854775808 to "
    assert errors == [
        (
            "PIE-S2364",
            line,
            column,
            f"Int literal {value} {outside}9223372036854775807.",
        )
        for line, column, value in (
            (12, 13, "9223372036854775808"),
            (13, 13, "-9223372036854775809"),
            (14, 13, "9223372036854775808"),
            (15, 18, "99999999999999999999"),
        )
    ]
    # A limit out of range keeps its own error alone.
    limited = check(SOURCE_64.format("a = 1") + "    limit 9223372036854775808\n")
    assert [item.code for item in limited.diagnostics] == ["PIE-S2307"]
    # A warning is no other error: an lpad width or substr index beyond the
    # range is PIE-S2385 and PIE-S2364.
    for call, column in (
        ('lpad("x", 99999999999999999999, "0")', 23),
        ('substr("x", 99999999999999999999, 1)', 25),
    ):
        called = check(SOURCE_64.format(f"a = {call}"))
        assert [(item.code, item.location.column) for item in called.diagnostics] == [
            ("PIE-S2385", 13),
            ("PIE-S2364", column),
        ]
    # A project writes its own SQL and reports none of them.
    project = cli_public.project(tmp_path, {"main.pietto": source})
    checked = cli_public.run("check", "--project", str(project), "--format", "json")
    assert (checked.code, checked.json["diagnostics"]) == (0, [])


def test_single_file_reports_the_first_overflowing_sign(tmp_path: Path) -> None:
    source = SOURCE_64.format(
        "a = - -9223372036854775808\n"
        "        b = - - -9223372036854775808\n"
        "        c = -(+(-9_223_372_036_854_775_808))\n"
        "        d = --9223372036854775808"
    )
    diagnostics = check(source).diagnostics
    assert [(d.code, d.location.line, d.location.column) for d in diagnostics] == [
        ("PIE-P1009", 13, 13),
        ("PIE-S2364", 10, 13),
        ("PIE-S2364", 11, 15),
        ("PIE-S2364", 12, 13),
        ("PIE-S2364", 13, 13),
    ]
    assert diagnostics[1].message == (
        "Negating -9223372036854775808 exceeds the signed 64-bit Int range."
    )
    project = cli_public.project(tmp_path, {"main.pietto": source})
    checked = cli_public.run("check", "--project", project, "--format", "json")
    assert (checked.code, checked.codes) == (0, ["PIE-P1009"])


def test_single_file_overflow_follows_constants_lets_and_inlined_arguments() -> None:
    source = (
        "cutoff: Int = -9223372036854775808\n"
        "def echo(v: Int) -> Int: return v\n"
        "def invert(v: Int) -> Int: return -v\n"
        "def fixed() -> Int: return -9223372036854775808\n"
        "def twice(v: Int) -> Int: return v + v\n"
    ) + SOURCE_64.replace(
        "    select:", "    let low = +cutoff\n    let lo = echo(low)\n    select:"
    ).format(
        "a = -cutoff\n"
        "        b = -fixed()\n"
        "        c = invert(-9223372036854775808)\n"
        "        d = -echo(-9223372036854775808)\n"
        "        e = -lo\n"
        "        f = twice(-lo)"
    )
    assert [
        (d.code, d.location.line, d.location.column) for d in check(source).diagnostics
    ] == [
        ("PIE-S2364", 17, 13),
        ("PIE-S2364", 18, 13),
        ("PIE-S2364", 19, 13),
        ("PIE-S2364", 20, 13),
        ("PIE-S2364", 21, 13),
        ("PIE-S2364", 22, 19),
    ]
    # A fixed error belongs to its declaration, even across repeated calls.
    definitions = (
        "def hidden() -> Int: return -(-9223372036854775808)\n"
        "def nested() -> Int: return hidden()\n"
    )
    for expression in ("id", "nested() + hidden()"):
        result = check(definitions + SOURCE_64.format(f"a = {expression}"))
        assert [(d.code, d.location.line) for d in result.diagnostics] == [
            ("PIE-S2364", 1)
        ]
    # A positive out-of-range argument keeps the error at its own literal.
    positive = "def invert(v: Int) -> Int: return -v\n" + SOURCE_64.format(
        "a = invert(9223372036854775808)"
    )
    assert [(d.code, d.location.column) for d in check(positive).diagnostics] == [
        ("PIE-S2364", 20)
    ]


def test_single_file_negation_stops_at_other_operations_and_errors() -> None:
    valid = SOURCE_64.format(
        "a = - -9223372036854775807\n"
        "        b = + -9223372036854775808\n"
        "        c = -(id + -9223372036854775808)\n"
        "        d = -id\n"
        "        e = - -9223372036854775808.0"
    )
    assert check(valid).diagnostics == ()
    scoped = SOURCE_64.replace(
        "    select:", "    let lo = -9223372036854775808\n    select:"
    ).format("a = lo")
    scoped += "query peer:\n    from rows\n    let lo = -1\n    select x = -lo\n"
    assert check(scoped).diagnostics == ()
    erroneous = SOURCE_64.format("a = -(-9223372036854775808)\n        b = missing")
    assert [d.code for d in check(erroneous).diagnostics] == ["PIE-S2102"]


def test_single_file_negation_uses_the_overridden_constant(tmp_path: Path) -> None:
    source = "cutoff: Int = 1\n" + SOURCE_64.format("a = -cutoff")
    assert check(source).diagnostics == ()
    result = cli_public.emit_sql(
        tmp_path,
        source,
        "postgres",
        "--format",
        "json",
        "--set",
        "cutoff=-9223372036854775808",
    )
    assert (result.code, result.codes, result.json["artifacts"]) == (
        1,
        ["PIE-S2364"],
        [],
    )
    restored = source.replace("Int = 1", "Int = -9223372036854775808")
    assert check(restored, "main.pietto", "--set", "cutoff=-1").diagnostics == ()


LINES = (
    "type Money = Decimal(15, 2)\n"
    "shape Line:\n"
    "    id: Int\n"
    "    price: Money\n"
    "    qty: Int\n"
    "    flag: Text\n"
    "    note: Text\n"
    "    shipped: Date\n"
    "    seen: Timestamp\n"
    'source lines: Line = postgres.table("lines")\n'
    "query q:\n"
    "    from lines\n"
)
TIMESTAMP_PARTS = (
    "write `ts + minutes(n)` to move it, add_months to move it by months, or read "
    "its parts with year, quarter, month, day, hour, minute, second, microsecond, "
    "weekday, day_of_year, iso_year, iso_week, date_trunc or date_of"
)
TEXT_WITH_TEXT = "compare a Text with a Text, such as a quoted literal"


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    select id, v = price * Float(1.5)\n",
            (
                "PIE-S2105",
                "Invalid operands for operator *: a Decimal does not mix with a Float "
                "in `+`, `-` or `*`, here Decimal and Float; write "
                "Float(price) * Float(1.5)",
                "write Float(price) * Float(1.5)",
            ),
        ),
        (
            "    let rate = Float(qty)\n    select id, v = price * rate\n",
            (
                "PIE-S2105",
                "Invalid operands for operator *: a Decimal does not mix with a Float "
                "in `+`, `-` or `*`, here Decimal and Float; write Float(price) * rate",
                "write Float(price) * rate",
            ),
        ),
        (
            "    group by id\n    select id\n    having sum(price) * avg(Float(qty)) > 1\n",
            (
                "PIE-S2105",
                "Invalid operands for operator *: a Decimal does not mix with a Float "
                "in `+`, `-` or `*`, here Decimal and Float; write "
                "Float(sum(price)) * avg(Float(qty))",
                "write Float(sum(price)) * avg(Float(qty))",
            ),
        ),
        (
            "    let rate = Float(1.5)\n    select id, v = price * rate\n",
            (
                "PIE-S2105",
                "Invalid operands for operator *: a Decimal does not mix with a Float "
                "in `+`, `-` or `*`, here Decimal and Float; write Float(price) * rate",
                "write Float(price) * rate",
            ),
        ),
        (
            "    select id, v = Float(qty) if qty > 1 else qty\n",
            (
                "PIE-S2105",
                "Invalid operands for operator conditional: expected same canonical "
                "branch types, got Float and Int",
                None,
            ),
        ),
        (
            "    select id, v = Float(note)\n",
            (
                "PIE-S2105",
                "Invalid cast from Text to Float: Float takes an Int or a Decimal",
                None,
            ),
        ),
        (
            "    select id, d = seen + seen\n",
            (
                "PIE-S2105",
                "Invalid operands for operator +: a Timestamp takes only `+` and `-` of "
                "a Duration, and `-` of another Timestamp; " + TIMESTAMP_PARTS,
                TIMESTAMP_PARTS,
            ),
        ),
        (
            "    where flag == 1\n    select id\n",
            (
                "PIE-S2105",
                "Invalid operands for operator ==: expected comparable operands, got "
                "Text and Int; " + TEXT_WITH_TEXT,
                TEXT_WITH_TEXT,
            ),
        ),
        (
            "    select id, v = lowr(note)\n",
            (
                "PIE-S2103",
                "Unknown function: lowr; did you mean `lower`?",
                "did you mean `lower`?",
            ),
        ),
        # `second` is a builtin, which a call in capitals means.
        (
            "    select id, s = SECOND(seen)\n",
            (
                "PIE-S2103",
                "Unknown function: SECOND; write `second(ts)` in lowercase",
                "write `second(ts)` in lowercase",
            ),
        ),
        (
            "    select id, s = epoch(seen)\n",
            (
                "PIE-S2103",
                "Unknown function: epoch; write `total_seconds(ts - start)`, the "
                "seconds from a Timestamp `start` to `ts`",
                "write `total_seconds(ts - start)`, the seconds from a Timestamp "
                "`start` to `ts`",
            ),
        ),
        (
            "    where qtty > 1\n    select id\n",
            (
                "PIE-S2102",
                "Unknown field: qtty; did you mean `qty`?",
                "did you mean `qty`?",
            ),
        ),
        # A window function is a candidate: `lags` means `lag`.
        (
            "    select id, v = lags(qty)\n",
            (
                "PIE-S2103",
                "Unknown function: lags; did you mean `lag`?",
                "did you mean `lag`?",
            ),
        ),
        # A SQL name Pietto lacks is no misspelling of a near Pietto name: its own
        # hint where Pietto has a spelling, none otherwise.
        (
            '    select id, v = rpad(note, 5, "x")\n',
            ("PIE-S2103", "Unknown function: rpad", None),
        ),
        (
            "    select id, v = power(qty, 2)\n",
            ("PIE-S2103", "Unknown function: power", None),
        ),
        # The names of the engines' catalogues near a Pietto name of another meaning.
        *(
            (
                f"    select id, v = {name}(qty)\n",
                ("PIE-S2103", f"Unknown function: {name}", None),
            )
            for name in ("bin", "mad", "map", "row", "sem", "wavg", "date_eq", "loread")
        ),
        # A catalogue name of the same meaning keeps its guess.
        (
            "    select id, v = fsum(qty)\n",
            (
                "PIE-S2103",
                "Unknown function: fsum; did you mean `sum`?",
                "did you mean `sum`?",
            ),
        ),
        (
            "    select id, v = cast(qty)\n",
            (
                "PIE-S2103",
                "Unknown function: cast; Pietto has no cast: `Float(n)` and "
                "`Decimal(n, p, s)` convert a number, `Text(n)` writes an Int as Text, "
                "and `date_of(ts)` gives a Timestamp's Date",
                "Pietto has no cast: `Float(n)` and `Decimal(n, p, s)` convert a number, "
                "`Text(n)` writes an Int as Text, and `date_of(ts)` gives a Timestamp's Date",
            ),
        ),
        (
            "    select id, v = mid(note, 1, 2)\n",
            (
                "PIE-S2103",
                "Unknown function: mid; write `substr(s, start, count)`, which counts "
                "from 1",
                "write `substr(s, start, count)`, which counts from 1",
            ),
        ),
        (
            "    select id, v = btrim(note)\n",
            (
                "PIE-S2103",
                "Unknown function: btrim; write `trim(s)`, which trims both ends",
                "write `trim(s)`, which trims both ends",
            ),
        ),
    ],
)
def test_an_operand_refusal_names_the_types_and_the_way(
    tmp_path: Path, body: str, expected: tuple[str, str, str | None]
) -> None:
    found = cli_public.check(tmp_path, LINES + body).json["diagnostics"]
    assert [(d["code"], d["message"], d["suggestion"]) for d in found] == [expected]


@pytest.mark.parametrize(
    ("defs", "call", "expected"),
    [
        # The file's def is as near as a builtin: no guess between them.
        ("def lowx(s: Text) -> Text: return trim(s)\n", "lowe(note)", None),
        # The def alone is near.
        ("def tidy(s: Text) -> Text: return trim(s)\n", "tidi(note)", "tidy"),
        # Inside its own body a def is no candidate: it cannot call itself.
        (
            "def tidy(s: Text) -> Text: return tidi(s)\n",
            "tidy(note)",
            None,
        ),
    ],
)
def test_a_near_name_counts_the_files_defs(
    tmp_path: Path, defs: str, call: str, expected: str | None
) -> None:
    source = (
        LINES.replace("query q:", defs + "query q:") + f"    select id, v = {call}\n"
    )
    found = cli_public.check(tmp_path, source).json["diagnostics"]
    unknown = [d for d in found if d["code"] == "PIE-S2103"]
    assert [d["suggestion"] for d in unknown] == [
        None if expected is None else f"did you mean `{expected}`?"
    ]
