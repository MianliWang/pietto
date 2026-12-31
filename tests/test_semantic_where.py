from __future__ import annotations

from contextlib import closing
from pathlib import Path
import sqlite3

import pytest

import _pietto_cli_public as cli

SOURCE = (
    "shape Row:\n"
    "    text: Text\n"
    "    count: Int\n"
    "    optional_text: Text | None\n"
    'source rows: Row = postgres.table("rows")\n'
)
EXPECTED_BOOL = "Expected Bool expression in where clause"


def _not_a_test(way: str) -> str:
    return f"{EXPECTED_BOOL}; a condition is a test: write `{way}`"


def _diagnostics(tmp_path: Path, source: str, *options: str) -> list[dict]:
    return cli.check(tmp_path, source, *options).json["diagnostics"]


def _errors(tmp_path: Path, source: str) -> list[tuple[str, int, int, str]]:
    return [
        (d["code"], d["location"]["line"], d["location"]["column"], d["message"])
        for d in _diagnostics(tmp_path, source)
    ]


def _filtered(where: str, kind: str = "table") -> str:
    return (
        SOURCE + f"{kind} filtered:\n"
        "    from rows\n"
        f"    where {where}\n"
        "    select:\n"
        "        text\n"
    )


@pytest.mark.parametrize("operator", ["is None", "is not None"])
def test_is_null_where_expression_is_bool(tmp_path: Path, operator: str) -> None:
    assert _diagnostics(tmp_path, _filtered(f"optional_text {operator}")) == []


def test_simple_comparison_where_expression_is_bool(tmp_path: Path) -> None:
    assert _diagnostics(tmp_path, _filtered("count >= 1")) == []


@pytest.mark.parametrize(
    ("field_name", "way"), [("text", 'text != ""'), ("count", "count != 0")]
)
def test_known_non_bool_table_where_reports_pie_s2202(
    tmp_path: Path, field_name: str, way: str
) -> None:
    diagnostics = _diagnostics(tmp_path, _filtered(field_name))

    assert [(d["code"], d["severity"], d["message"]) for d in diagnostics] == [
        ("PIE-S2202", "error", _not_a_test(way))
    ]


@pytest.mark.parametrize(
    ("test", "way"),
    [
        ("not count", "not count != 0"),
        ("count and count < 2", "count != 0 and count < 2"),
        ("count < 1 or count", "count < 1 or count != 0"),
        ("count < 2 and not count", "count < 2 and not count != 0"),
    ],
)
def test_a_number_beside_an_operator_is_named_with_its_test(
    tmp_path: Path, test: str, way: str
) -> None:
    """The message stands at more than the number. The way in the place of the number alone keeps
    the rows that SQLite gives for the number itself."""
    (error,) = _diagnostics(tmp_path, _filtered(test))

    assert error["code"] == "PIE-S2105"
    assert (
        error["suggestion"] == "a condition is a test: write `count != 0` for `count`"
    )
    run = cli.emit_sql(
        tmp_path, _filtered(way).replace("postgres.", "sqlite."), "sqlite"
    )
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute('create table rows("text", "count", "optional_text")')
        db.executemany(
            "insert into rows values (?, ?, null)", enumerate([0, 1, -3, 2, 0])
        )
        own = db.execute(f'select "text" from rows where {test}').fetchall()
        assert db.execute(run.text).fetchall() == own != []


@pytest.mark.parametrize("negated", [False, True])
@pytest.mark.parametrize("truth", ["true", "FALSE"])
def test_a_truth_test_of_a_number_is_named_with_its_rows(
    tmp_path: Path, truth: str, negated: bool
) -> None:
    """SQL's `IS TRUE` tests a number against 0, and NULL is neither true nor false."""
    test = f"size is {'not ' if negated else ''}{truth}"
    source = _filtered("{}").replace("    count: Int\n", "    size: Int | None\n")
    (error,) = _diagnostics(tmp_path, source.format(test))

    assert error["code"] == "PIE-P1000"
    way = error["suggestion"].split("`")[3]
    run = cli.emit_sql(
        tmp_path, source.format(way).replace("postgres.", "sqlite."), "sqlite"
    )
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute('create table rows("text", "size", "optional_text")')
        db.executemany(
            "insert into rows values (?, ?, null)", enumerate([0, 1, None, -3, 0])
        )
        own = db.execute(f'select "text" from rows where {test}').fetchall()
        assert db.execute(run.text).fetchall() == own != []


def test_non_bool_where_diagnostic_uses_expression_span(tmp_path: Path) -> None:
    (diagnostic,) = _diagnostics(tmp_path, _filtered("text"))

    assert diagnostic["code"] == "PIE-S2202"
    assert diagnostic["location"] == {
        "path": "main.pietto",
        "line": 8,
        "column": 11,
        "end_line": 8,
        "end_column": 15,
    }


def test_unknown_field_suppresses_bool_cascade(tmp_path: Path) -> None:
    diagnostics = _diagnostics(tmp_path, _filtered("missing"))

    assert [d["code"] for d in diagnostics] == ["PIE-S2102"]


def test_unknown_input_schema_suppresses_field_and_bool_diagnostics(
    tmp_path: Path,
) -> None:
    source = (
        'source raw = postgres.table("raw")\n'
        "table filtered:\n"
        "    from raw\n"
        "    where missing\n"
        "    select:\n"
        "        missing\n"
    )

    assert _diagnostics(tmp_path, source, "--check-mode", "loose") == []


def test_known_non_bool_query_where_reports_pie_s2202(tmp_path: Path) -> None:
    diagnostics = _diagnostics(tmp_path, _filtered("text", kind="query"))

    assert [d["code"] for d in diagnostics] == ["PIE-S2202"]


def test_unknown_function_suppresses_bool_diagnostic(tmp_path: Path) -> None:
    diagnostics = _diagnostics(tmp_path, _filtered("unknown_call(text)"))

    assert [d["code"] for d in diagnostics] == ["PIE-S2103"]


def test_a_built_in_call_over_an_unknown_row_is_a_condition_of_its_result_type(
    tmp_path: Path,
) -> None:
    """Over a source without a shape a built-in call whose signature fixes its
    result type has that type to a condition whatever its arguments are, also
    as a `let:` value: `where len(t)` and `where lower(t)` are PIE-S2202, as
    over a source with a shape, and a known operand of `and`, `or` or `not`
    that is not a Bool is PIE-S2105 beside an operand of unknown type, such
    as a line of a `where:` block (before: each accepted, and emission wrote
    a WHERE that is not Bool). A value of unknown type stays accepted."""
    source = (
        'source raw = postgres.table("raw")\n'
        "table a:\n    from raw\n    where len(t)\n    select:\n        id\n"
        "table b:\n    from raw\n    where lower(t)\n    select:\n        id\n"
        "table c:\n    from raw\n    let w = year(t)\n    let v = w\n"
        "    where v\n    select:\n        id\n"
        "table d:\n    from raw\n    where:\n        t\n        5\n    select:\n"
        "        id\n"
        "table e:\n    from raw\n    where t == 1 or upper(t)\n    select:\n"
        "        id\n"
        "table f:\n    from raw\n    where not lower(t)\n    select:\n        id\n"
        "table g:\n    from raw\n    where:\n        t\n        coalesce(t, u)\n"
        "        contains(t, 'x')\n        matches(t, 'y')\n    select:\n        id\n"
    )

    assert _errors(tmp_path, source) == [
        ("PIE-S2303", 1, 1, "Source raw has no bound shape; row schema is unknown"),
        ("PIE-S2202", 4, 11, _not_a_test("x != 0")),
        ("PIE-S2202", 9, 11, _not_a_test('x != ""')),
        ("PIE-S2202", 16, 11, _not_a_test("v != 0")),
        (
            "PIE-S2105",
            22,
            9,
            "Invalid operands for operator and: expected Bool operands",
        ),
        (
            "PIE-S2105",
            28,
            11,
            'Invalid operands for operator or: expected Bool operands; a condition is a test: write `x != ""`',
        ),
        (
            "PIE-S2105",
            33,
            11,
            'Invalid operands for operator not: expected Bool operand; a condition is a test: write `x != ""`',
        ),
    ]


def test_a_built_in_call_of_null_values_is_a_condition_of_its_result_type(
    tmp_path: Path,
) -> None:
    """A built-in call is a condition of its result type also where an
    always-null argument leaves its type unknown, written by hand or through
    a `let:` name (before: accepted). An error of its own explains an unknown
    type, also one of a binding it reads, so it adds nothing there."""
    source = SOURCE + (
        "table a:\n    from rows\n    where lower(coalesce(None, None))\n"
        "    select:\n        text\n"
        "table b:\n    from rows\n    let k = None\n"
        "    let j = len(coalesce(k, k))\n    where j\n    select:\n        text\n"
        "table c:\n    from rows\n    where len(missing)\n    select:\n        text\n"
        "table d:\n    from rows\n    where missing and 1\n    select:\n        text\n"
        "table e:\n    from rows\n    let e = lower(1)\n    where len(e)\n"
        "    select:\n        text\n"
    )

    assert _errors(tmp_path, source) == [
        ("PIE-S2202", 8, 11, _not_a_test('x != ""')),
        ("PIE-S2202", 15, 11, _not_a_test("j != 0")),
        ("PIE-S2102", 20, 15, "Unknown field: missing"),
        ("PIE-S2102", 25, 11, "Unknown field: missing"),
        (
            "PIE-S2104",
            30,
            13,
            "Invalid argument type for function lower at position 1: "
            "expected Text, got Int",
        ),
    ]


def test_a_built_in_call_over_an_unknown_row_has_its_result_type_everywhere(
    tmp_path: Path,
) -> None:
    """Over a source without a shape a built-in call whose signature fixes its
    result type has that type wherever it is read, and each of its arguments
    of known type is checked. Before, the call was of unknown type outside a
    condition and an argument of unknown type hid the others: `lower(t) + 1`
    and `matches(t, 1)` passed and PostgreSQL rejected the SQL, `where len(t)
    + 1` passed, `substr(t, "a", 1)` reported only its bounds, and a `count`
    output with an argument was of unknown type to `satisfying`;
    `coalesce(t, 1, "x")` passed too, whose arguments of known type do not
    compare. Arguments of unknown type alone stay accepted (`contains(t, u)`,
    `year(t) + 1`, `coalesce(t, null, 1)`), and so do arguments of known type
    that compare (`coalesce(t, 1, 2.5)`), and a read of a binding whose error
    is reported where it is bound adds nothing."""
    source = (
        'source raw = postgres.table("raw")\n'
        "table a:\n    from raw\n    where len(t) + 1\n    select:\n        id\n"
        "table b:\n    from raw\n    select:\n"
        "        x = lower(t) + 1\n"
        "        y = matches(t, 1)\n"
        '        z = substr(t, "a", 1)\n'
        "        w = contains(t, u)\n"
        "        v = year(t) + 1\n"
        '        s = sign(t) + "x"\n'
        "        r = len(t) / 2\n"
        '        q = coalesce(t, 1, "x")\n'
        "        o = coalesce(t, None, 1)\n"
        "        n = coalesce(t, 1, 2.5)\n"
        "table c:\n    from raw\n    group by g\n    select:\n        g\n"
        "        n = count(t)\n        m = count_distinct(t)\n"
        "    having n and m > 1\n"
        "table d:\n    from raw\n    let j = lower(k)\n    let k = t\n"
        "    select:\n        p = j + 1\n"
    )
    # The `+` message of a Text + Int.
    plus = (
        "Invalid operands for operator +: expected numeric operands; "
        "use `concat(...)` with `Text(n)` to join Text values"
    )

    assert _errors(tmp_path, source) == [
        ("PIE-S2303", 1, 1, "Source raw has no bound shape; row schema is unknown"),
        ("PIE-S2202", 4, 11, _not_a_test("x != 0")),
        ("PIE-S2105", 10, 13, plus),
        (
            "PIE-S2104",
            11,
            13,
            "Invalid argument type for function matches at position 2: "
            "expected Text, got Int",
        ),
        (
            "PIE-S2104",
            12,
            13,
            "Invalid argument type for function substr at position 2: "
            "expected Int, got Text",
        ),
        ("PIE-S2105", 15, 13, plus),
        # `len(t)` is an Int, so `len(t) / 2` warns that it truncates.
        (
            "PIE-S2106",
            16,
            13,
            "`/` of two Int values truncates in SQL (`7 / 2` is 3, not 3.5); "
            "write `Float(x) / y`, or `Decimal(x) / y` except on SQLite, for a fractional result",
        ),
        (
            "PIE-S2104",
            17,
            13,
            "Invalid argument types for function coalesce: expected same "
            "canonical type",
        ),
        (
            "PIE-S2105",
            27,
            12,
            "Invalid operands for operator and: expected Bool operands; a condition is a test: write `n != 0` for `n`",
        ),
        ("PIE-S2330", 30, 19, "Let binding cannot reference a later binding: k"),
    ]
