"""Pure inline ``def`` functions: definition checks, call checks and inlining.

A call is replaced by the def body with each argument in place of its
parameter before any call site is typed. SQL byte identity lives with the SQL
owners; project checks live with the project owners.
"""

from __future__ import annotations

from unittest.mock import ANY
import json
from pathlib import Path

import pytest


from _pietto_cli_public import emit_sql
from _pietto_semantic_check import diagnostics
from _pietto_semantic_messages import aggregate_argument, untyped

SHAPES = (
    "shape Row:\n"
    "    id: Int\n"
    "    n: Int | None\n"
    "    text: Text\n"
    "    note: Text | None\n"
    "    amount: Decimal(9, 2)\n"
    'source rows: Row = postgres.table("rows")\n'
)
DEFS = (
    "def pos(x: Int) -> Bool | None: return x > 0\n"
    "def up(t: Text) -> Text: return upper(t)\n"
)
# The first line of a relation written after SHAPES and DEFS.
BODY_LINE = 10
SCALARS = (
    "Bool, Int, Float, Decimal, Text, Date, Timestamp or UUID, without arguments, "
    "or an alias of one declared in this file without arguments or `ensure`"
)
NOT_PROVEN = (
    "; a body is proven non-null when every value it reads is non-null, except "
    "through `/`, `%`, `and`, `or`, `nullif` or `matches`"
)


def _errors(source: str) -> list[tuple[str, int, int, str]]:
    return [
        (d.code, d.location.line, d.location.column, d.message)
        for d in diagnostics(source, "m.pietto")
    ]


def _sql(tmp_path: Path, source: str) -> str:
    """The PostgreSQL that `emit-sql` writes for `source`, which must check clean."""
    result = emit_sql(tmp_path, source, "postgres")
    assert result.code == 0 and result.err == b"", result
    return result.text


DEFINITION_ERRORS = {
    "direct_recursion": (
        "def f(x: Int) -> Int | None: return f(x) + 1\n",
        [("PIE-S2396", 1, 1, "Recursive def calls are not available: f -> f")],
    ),
    "mutual_recursion_one_error_per_group": (
        "def f(x: Int) -> Int | None: return g(x)\n"
        "def g(x: Int) -> Int | None: return h(x) + f(x)\n"
        "def h(x: Int) -> Int | None: return x\n"
        "def c(x: Int) -> Int | None: return c(x)\n",
        [
            ("PIE-S2396", 1, 1, "Recursive def calls are not available: f -> g -> f"),
            ("PIE-S2396", 4, 1, "Recursive def calls are not available: c -> c"),
        ],
    ),
    "row_typed_parameter": (
        "shape Row:\n    id: Int\ndef f(r: Row, x: Int) -> Int: return x\n",
        [
            (
                "PIE-S2397",
                3,
                7,
                "Def f parameter r is not used in its body; "
                "every parameter must be used",
            ),
            (
                "PIE-S2397",
                3,
                10,
                "Def f parameter r has row type Row; row-typed "
                "def parameters and results are not available yet",
            ),
        ],
    ),
    "row_typed_result": (
        "shape Row:\n    id: Int\ndef f(x: Int) -> Row: return x\n",
        [
            (
                "PIE-S2397",
                3,
                18,
                "Def f result has row type Row; row-typed def "
                "parameters and results are not available yet",
            )
        ],
    ),
    "enum_any_and_type_arguments": (
        "type Percent = Int\n"
        "enum Status: a, b\n"
        "def f(p: Percent, s: Status, a: Any, d: Decimal(9, 2)) -> Bool: return p is None and s is None and a is None and d is None\n",
        [
            (
                "PIE-S2397",
                3,
                22,
                f"Def f parameter s has type Status; a def "
                f"parameter or result type is exactly {SCALARS}",
            ),
            (
                "PIE-S2397",
                3,
                33,
                f"Def f parameter a has type Any; a def "
                f"parameter or result type is exactly {SCALARS}",
            ),
            (
                "PIE-S2397",
                3,
                41,
                f"Def f parameter d has type Decimal(...); a def "
                f"parameter or result type is exactly {SCALARS}",
            ),
        ],
    ),
    "unused_parameter": (
        "def f(a: Int, b: Int) -> Int: return a\n",
        [
            (
                "PIE-S2397",
                1,
                15,
                "Def f parameter b is not used in its body; "
                "every parameter must be used",
            )
        ],
    ),
    "aggregate_and_qualified_name": (
        "def f(a: Int) -> Int | None: return sum(a) + rows.id\n",
        [
            (
                "PIE-S2397",
                1,
                37,
                "Def f body uses the aggregate sum; a def body "
                "reads only its parameters and calls scalar functions",
            ),
            (
                "PIE-S2397",
                1,
                46,
                "Def f body uses the qualified name rows.id; a "
                "def body reads only its parameters and calls scalar functions",
            ),
        ],
    ),
    "free_name": (
        "def f(a: Int) -> Bool | None: return id > a\n",
        [("PIE-S2102", 1, 38, "Unknown field: id")],
    ),
    "builtin_aggregate_and_window_names": (
        "def lower(a: Text) -> Text: return a\n"
        "def count(a: Int) -> Int: return a\n"
        "def rank(a: Int) -> Int: return a\n"
        # Lane F: `stddev` is an aggregate, so it is reserved like `count`.
        "def stddev(a: Int) -> Int: return a\n",
        [
            (
                "PIE-S2398",
                line,
                1,
                f"Def {name} has the name of a built-in "
                "function; a def cannot shadow one",
            )
            for line, name in (
                (1, "lower"),
                (2, "count"),
                (3, "rank"),
                (4, "stddev"),
            )
        ],
    ),
    "callable_namespace_duplicates": (
        "derive d(a: Int) -> Int:\n"
        "    return a\n"
        "def d(a: Int) -> Int: return a\n"
        "def f(a: Int, a: Int) -> Int | None: return a + a\n"
        "def f(a: Int) -> Int: return a\n",
        [
            ("PIE-S2001", 3, 1, "Duplicate symbol name in callable namespace: d"),
            ("PIE-S2001", 4, 15, "Duplicate parameter name in def f: a"),
            ("PIE-S2001", 5, 1, "Duplicate symbol name in callable namespace: f"),
        ],
    ),
    "result_type": (
        "def f(a: Int) -> Text: return a\n",
        [
            (
                "PIE-S2402",
                1,
                31,
                "Def f body type Int does not match declared return type Text",
            )
        ],
    ),
    "result_nullability_is_proven": (
        "def f(a: Text | None) -> Text: return lower(a)\n"
        "def g(a: Int) -> Bool: return a > 1\n"
        'def h(a: Text | None) -> Text: return coalesce(a, "")\n',
        [
            (
                "PIE-S2402",
                1,
                39,
                "Def f body may be null, but its declared return type is not null"
                + NOT_PROVEN,
            )
        ],
    ),
    # A body of unknown nullability, such as an `or`, is not proven non-null;
    # a call of a def is read as its expansion (`g(a)` is `a > 1`).
    "result_nullability_unknown_is_not_proven": (
        "def f(a: Bool, b: Bool) -> Bool: return a or b\n"
        "def g(a: Int) -> Bool | None: return a > 1\n"
        "def h(a: Int) -> Bool: return g(a)\n",
        [
            (
                "PIE-S2402",
                1,
                41,
                "Def f body is not proven non-null, but its declared return type "
                "is not null; add `| None` to the result type" + NOT_PROVEN,
            ),
        ],
    ),
    "calls_inside_a_body": (
        "def g(t: Text) -> Text: return upper(t)\n"
        "def f(a: Text | None) -> Text | None: return g(a)\n"
        "def h(a: Text) -> Text: return g(a, a)\n"
        "def k(a: Text) -> Text: return frob(a)\n"
        "derive d(a: Int) -> Int:\n"
        "    return a\n"
        "def m(a: Int) -> Int: return d(a)\n",
        [
            (
                "PIE-S2395",
                2,
                46,
                "Invalid argument for def g at position 1 (t): "
                "expected Text, got Text | None",
            ),
            ("PIE-S2395", 3, 32, "Invalid arguments for def g: expected 1, got 2"),
            ("PIE-S2103", 4, 32, "Unknown function: frob"),
            (
                "PIE-S2103",
                7,
                30,
                "Unknown function: d; d is a derive, which cannot be called; "
                "write a `def` instead",
            ),
        ],
    ),
    # A body is checked at the def, where an error in a call's argument is
    # reported at each use that the expansion makes.
    "an_error_in_a_call_inside_a_body": (
        "def twice(b: Bool | None) -> Bool | None: return b or b\n"
        "def h(y: Int | None) -> Bool | None: return twice(y == None)\n",
        [
            (
                "PIE-S2105",
                2,
                51,
                "Invalid operands for operator ==: comparison with null is "
                "never true; write `is None` instead",
            )
        ]
        * 2,
    ),
    # The value of an inclusive chain is not itself copied.
    "an_error_in_the_value_of_an_inclusive_chain_inside_a_body": (
        "def dbl(x: Int | None) -> Int | None: return x + x\n"
        "def h(y: Int) -> Bool | None: return 0 <= dbl(y + nope) <= 10\n",
        [("PIE-S2102", 2, 51, "Unknown field: nope")] * 2,
    ),
    # A copied chain operand suppresses equal errors anywhere in its text,
    # including an inclusive chain nested in that operand.
    "an_error_in_an_inclusive_chain_that_is_a_copied_operand_inside_a_body": (
        "def dbl(x: Int | None) -> Int | None: return x + x\n"
        "def h(y: Int) -> Bool | None: return False != (0 <= dbl(y + nope) <= 10) != True\n",
        [("PIE-S2102", 2, 61, "Unknown field: nope")],
    ),
    # Conversely, an inclusive value that holds a copied chain suppresses the
    # error in that nested chain operand.
    "an_error_in_a_copied_chain_inside_an_inclusive_value_inside_a_body": (
        "def dbl(x: Int | None) -> Int | None: return x + x\n"
        "def h(y: Int) -> Bool | None: return False <= (0 < dbl(y + nope) < 10) <= True\n",
        [("PIE-S2102", 2, 60, "Unknown field: nope")],
    ),
    # A nested copied chain does not suppress a separate error in the same
    # inclusive value when that error is outside its copied operand text.
    "an_error_outside_a_copied_chain_inside_an_inclusive_value_inside_a_body": (
        "def dup(b: Bool | None) -> Bool | None: return b or b\n"
        "def h(y: Int) -> Bool | None: return False <= dup(nope or (0 < y < 10)) <= True\n",
        [("PIE-S2102", 2, 51, "Unknown field: nope")] * 2,
    ),
    "expansion_size": (
        "def f0(x: Int) -> Int | None: return x + x\n"
        + "".join(
            (f"def f{i}(x: Int) -> Int | None: return f{i - 1}(x) + f{i - 1}(x)\n")
            for i in range(1, 10)
        ),
        [
            (
                "PIE-S2399",
                9,
                38,
                "The expansion of def f8 has 1023 expression nodes "
                "nested 10 deep; an expansion, with its arguments, has at most 1000 "
                "nodes nested at most 64 deep",
            )
        ],
    ),
    "expansion_depth": (
        "def f0(x: Int) -> Int | None: return x + 1\n"
        + "".join(
            (f"def f{i}(x: Int) -> Int | None: return f{i - 1}(x) + 1\n")
            for i in range(1, 64)
        ),
        [
            (
                "PIE-S2399",
                64,
                39,
                "The expansion of def f63 has 129 expression nodes "
                "nested 65 deep; an expansion, with its arguments, has at most 1000 "
                "nodes nested at most 64 deep",
            )
        ],
    ),
}


@pytest.mark.parametrize(
    ("source", "expected"), DEFINITION_ERRORS.values(), ids=DEFINITION_ERRORS
)
def test_each_definition_error_is_reported_at_the_def(
    source: str, expected: list[tuple[str, int, int, str]]
) -> None:
    assert _errors(source) == expected


def test_only_a_def_named_for_a_new_builtin_is_told_to_rename() -> None:
    found = diagnostics(
        "def stddev(a: Int) -> Int: return a\ndef avg(a: Int) -> Int: return a\n"
        "def lpad(a: Text) -> Text: return a\n"
        "def add_months(a: Int) -> Int: return a\n"
        "def median(a: Int) -> Int: return a\n"
        "def quantile(a: Float, q: Float) -> Float: return a * q\n"
        "def variance(a: Int) -> Int: return a\n"
        "def pvariance(a: Int) -> Int: return a\n"
        "def pstdev(a: Int) -> Int: return a\n",
        "m.pietto",
    )
    assert [(d.code, d.suggestion) for d in found] == [
        (
            "PIE-S2398",
            "Rename this def: `stddev` is now the built-in sample standard "
            "deviation aggregate, and a call to stddev always means it.",
        ),
        ("PIE-S2398", None),
        (
            "PIE-S2398",
            "Rename this def: `lpad` is now the built-in left pad of Text, and a "
            "call to lpad always means it.",
        ),
        (
            "PIE-S2398",
            "Rename this def: `add_months` is now the built-in month arithmetic "
            "on Date and Timestamp, and a call to add_months always means it.",
        ),
        (
            "PIE-S2398",
            "Rename this def: `median` is now the built-in interpolated median "
            "aggregate, and a call to median always means it.",
        ),
        (
            "PIE-S2398",
            "Rename this def: `quantile` is now the built-in interpolated quantile "
            "aggregate, and a call to quantile always means it.",
        ),
        (
            "PIE-S2398",
            "Rename this def: `variance` is now the built-in sample variance "
            "aggregate, and a call to variance always means it.",
        ),
        (
            "PIE-S2398",
            "Rename this def: `pvariance` is now the built-in population variance "
            "aggregate, and a call to pvariance always means it.",
        ),
        (
            "PIE-S2398",
            "Rename this def: `pstdev` is now the built-in population standard "
            "deviation aggregate, and a call to pstdev always means it.",
        ),
    ]


_CALENDAR_RENAMES = {
    "second": "the built-in second of a Timestamp",
    "microsecond": "the built-in microsecond of a Timestamp",
    "quarter": "the built-in quarter of a Date or Timestamp",
    "weekday": "the built-in day of the week of a Date or Timestamp",
    "day_of_year": "the built-in day of the year of a Date or Timestamp",
    "iso_year": "the built-in ISO year of a Date or Timestamp",
    "iso_week": "the built-in ISO week of a Date or Timestamp",
    "months_between": "the built-in count of whole months between two Dates or two "
    "Timestamps",
}


def test_a_def_named_for_a_calendar_builtin_is_told_to_rename() -> None:
    """Each calendar builtin is a name a def cannot take, with the rename
    suggestion; a def of a near name, such as `seconds`, stays a def."""
    found = diagnostics(
        "".join(f"def {name}(a: Int) -> Int: return a\n" for name in _CALENDAR_RENAMES)
        + "def seconds(a: Int) -> Int: return a\n",
        "m.pietto",
    )
    assert [
        (d.code, d.location.line, d.location.column, d.message, d.suggestion)
        for d in found
    ] == [
        (
            "PIE-S2398",
            line,
            1,
            f"Def {name} has the name of a built-in function; a def cannot shadow one",
            f"Rename this def: `{name}` is now {meaning}, and a call to {name} "
            "always means it.",
        )
        for line, (name, meaning) in enumerate(_CALENDAR_RENAMES.items(), 1)
    ]


def test_a_def_now_is_told_to_rename_for_the_new_builtin() -> None:
    # `now` is a builtin, so a `def now`, which named no builtin before,
    # is refused with a rename suggestion.
    found = diagnostics("def now() -> Int: return 1\n", "m.pietto")
    assert [(d.code, d.message, d.suggestion) for d in found] == [
        (
            "PIE-S2398",
            "Def now has the name of a built-in function; a def cannot shadow one",
            "Rename this def: `now` has become the built-in UTC time of the "
            "running query, and a call to now always means it.",
        )
    ]


def test_a_body_comparison_or_arithmetic_of_non_null_operands_is_non_null() -> None:
    """In a body a comparison, `between` or `+`, `-`, `*` of non-null operands
    is non-null, and so is what reads it as it reads any non-null value; `/`,
    `%`, `and` and `or` are not, and an argument fits a call as it does
    outside a body."""
    source = (
        "def lt(a: Int, b: Int) -> Bool: return a < b\n"
        "def in_2026(t: Timestamp) -> Bool:\n"
        '    return "2026-01-01 00:00:00" <= t <= "2026-12-31 23:59:59"\n'
        "def grow(x: Float) -> Float: return (x + 1.0) * 2.0 - x\n"
        "def flip(x: Int) -> Bool: return not lt(x, 1)\n"
        "def dist(a: Int, b: Int) -> Int: return abs(a - b)\n"
        "def pick(x: Int) -> Int: return 1 if x > 1 else -(x * 2)\n"
        "def half(x: Int) -> Int: return x / 2\n"
        "def rest(x: Int) -> Int: return x % 2\n"
        "def both(x: Int) -> Bool: return x > 0 and x < 9\n"
        "def maybe(x: Int | None) -> Bool: return x > 1\n"
        "def fit(y: Int) -> Bool: return lt(y + 1, 2)\n"
    )
    assert _errors(source) == [
        (
            "PIE-S2402",
            line,
            column,
            f"Def {name} body is not proven non-null, but its declared return type "
            "is not null; add `| None` to the result type" + NOT_PROVEN,
        )
        for line, column, name in (
            (8, 33, "half"),
            (9, 33, "rest"),
            (10, 34, "both"),
            (11, 42, "maybe"),
        )
    ] + [
        (
            "PIE-S2395",
            12,
            33,
            "Invalid argument for def lt at position 1 (a): "
            "expected Int, got Int of unknown nullability",
        )
    ]


def test_a_body_argument_fits_its_parameter_as_it_does_outside_a_body() -> None:
    """Every part of an argument is typed as it is outside a body, also under
    `-`, `not`, `abs` or `nullif`, with each call's own mismatch; an argument
    that fits counts for a non-null result as any other value read."""
    source = (
        "def lt(a: Int, b: Int) -> Bool: return a < b\n"
        "def g(x: Int) -> Int: return x\n"
        "def gb(x: Bool) -> Bool: return x\n"
        "def idn(x: Int | None) -> Int | None: return x\n"
        "def neg(a: Int, b: Int) -> Int: return g(-(a + b))\n"
        "def nope(a: Int, b: Int) -> Bool: return gb(not (a < b))\n"
        "def zero(a: Int, b: Int) -> Int: return g(nullif(a + b, 0))\n"
        "def two(a: Int, b: Int) -> Int: return g(-(a + b)) + g(a + b)\n"
        "def near(y: Int) -> Bool: return lt(abs(y + 1), 2)\n"
        "def same(a: Int, b: Int) -> Int: return idn(-(a + b))\n"
    )
    unknown = "of unknown nullability"
    assert _errors(source) == [
        (
            "PIE-S2395",
            line,
            column,
            f"Invalid argument for def {name} at position 1 ({parameter}): "
            f"expected {expected}, got {expected} {unknown}",
        )
        for line, column, name, parameter, expected in (
            (5, 40, "g", "x", "Int"),
            (6, 42, "gb", "x", "Bool"),
            (7, 41, "g", "x", "Int"),
            (8, 40, "g", "x", "Int"),
            (8, 54, "g", "x", "Int"),
            (9, 34, "lt", "a", "Int"),
        )
    ]


CALL_ERRORS = {
    "where_nullability": (
        "table t:\n    from rows\n    where pos(n)\n    select:\n        id\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 2,
                11,
                "Invalid argument for def pos at "
                "position 1 (x): expected Int, got Int | None",
            )
        ],
    ),
    "where_type_is_not_converted": (
        "table t:\n    from rows\n    where pos(amount) and pos(text)\n"
        "    select:\n        id\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 2,
                11,
                "Invalid argument for def pos at "
                "position 1 (x): expected Int, got Decimal",
            ),
            (
                "PIE-S2395",
                BODY_LINE + 2,
                27,
                "Invalid argument for def pos at "
                "position 1 (x): expected Int, got Text",
            ),
        ],
    ),
    "select_and_order_by": (
        "table t:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "        u = up(id)\n"
        "    order by up(note) asc\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 4,
                13,
                "Invalid argument for def up at position 1 (t): expected Text, got Int",
            ),
            (
                "PIE-S2395",
                BODY_LINE + 5,
                14,
                "Invalid argument for def up at "
                "position 1 (t): expected Text, got Text | None",
            ),
        ],
    ),
    "row_let": (
        "table t:\n"
        "    from rows\n"
        "    let v = up(note)\n"
        "    select:\n"
        "        id\n"
        "        w = v\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 2,
                13,
                "Invalid argument for def up at "
                "position 1 (t): expected Text, got Text | None",
            )
        ],
    ),
    "satisfying": (
        "table t:\n"
        "    from rows\n"
        "    group by text\n"
        "    select:\n"
        "        text\n"
        "        m = max(n)\n"
        "    having pos(m)\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 6,
                12,
                "Invalid argument for def pos at "
                "position 1 (x): expected Int, got Int | None",
            )
        ],
    ),
    "satisfying_aggregate_let": (
        "def nn(x: Int) -> Int: return x\n"
        "table t:\n"
        "    from rows\n"
        "\n"
        "    let f = n\n"
        "    group by text\n"
        "    select:\n"
        "        text\n"
        "        c = count(f)\n"
        "    having count(nn(f)) > 0\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 9,
                18,
                "Invalid argument for def nn at "
                "position 1 (x): expected Int, got Int | None",
            )
        ],
    ),
    # A `let:` name passed to a def it does not fit is PIE-S2395 alone as an
    # aggregate argument, as the field written in its place is; it is no
    # expression argument (PIE-S2315), as one that fits shows.
    "unfit_aggregate_let": (
        "def nn(x: Int) -> Int: return x\n"
        "def ni(x: Int | None) -> Int | None: return x\n"
        "table g:\n"
        "    from rows\n"
        "\n"
        "    let w = n\n"
        "    group by id\n"
        "    select:\n"
        "        id\n"
        "        c = count(nn(w))\n"
        "        d = count(nn(n))\n"
        "        e = count(ni(w))\n"
        "table s:\n"
        "    from rows\n"
        "\n"
        "    let w = n\n"
        "    select:\n"
        "        t = sum(nn(w))\n"
        "        u = sum(nn(n))\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + line,
                column,
                "Invalid argument for def nn at "
                "position 1 (x): expected Int, got Int | None",
            )
            for line, column in ((9, 19), (10, 19), (17, 17), (18, 17))
        ],
    ),
    # So is one whose binding reads another `let:` name, checked with the type
    # its binding has (before: also PIE-S2315).
    "unfit_aggregate_chained_let": (
        "def nn(x: Int) -> Int: return x\n"
        "table g:\n"
        "    from rows\n"
        "\n"
        "    let j = n\n"
        "    let w = j + 1\n"
        "    group by id\n"
        "    select:\n"
        "        id\n"
        "        c = count(nn(w))\n"
        "        s = sum(nn(w))\n"
        "table a:\n"
        "    from rows\n"
        "\n"
        "    let j = n\n"
        "    let w = j + 1\n"
        "    select:\n"
        "        c = count(nn(w))\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + line,
                column,
                "Invalid argument for def nn at position 1 (x): "
                "expected Int, got Int of unknown nullability",
            )
            for line, column in ((9, 19), (10, 17), (17, 19))
        ],
    ),
    # And so is any other argument written in an aggregate's place, which
    # reports its PIE-S2395 (before: PIE-S2315 alone), in a form the aggregate
    # accepts for some argument type (`n + 1`); in a form it accepts for none
    # it is also PIE-S2315, as `count(coalesce(note, 'z'))` is.
    # An aggregate argument that passes no def keeps PIE-S2315 alone
    # (`count(lower(n))`).
    "unfit_aggregate_expression": (
        "def nn(x: Int) -> Int: return x\n"
        "def ni(x: Int | None) -> Int | None: return x\n"
        "table g:\n"
        "    from rows\n"
        "    group by id\n"
        "    select:\n"
        "        id\n"
        "        c = count(nn(n + 1))\n"
        "        d = count(ni(coalesce(note, 'z')))\n"
        "        e = count(lower(n))\n"
        "table a:\n"
        "    from rows\n"
        "    select:\n"
        "        s = sum(nn(n + 1))\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 7,
                19,
                "Invalid argument for def nn at position 1 (x): "
                "expected Int, got Int of unknown nullability",
            ),
            (
                "PIE-S2315",
                BODY_LINE + 8,
                13,
                "Aggregate function count requires a direct field argument; "
                "expression arguments are not supported yet",
            ),
            (
                "PIE-S2395",
                BODY_LINE + 8,
                19,
                "Invalid argument for def ni at position 1 (x): "
                "expected Int | None, got Text",
            ),
            (
                "PIE-S2315",
                BODY_LINE + 9,
                13,
                "Aggregate function count requires a direct field argument; "
                "expression arguments are not supported yet",
            ),
            (
                "PIE-S2395",
                BODY_LINE + 13,
                17,
                "Invalid argument for def nn at position 1 (x): "
                "expected Int, got Int of unknown nullability",
            ),
        ],
    ),
    # So is a `let:` name that the aggregate reads as a value in such a form,
    # a constant included, grouped or not, as the value written in its place
    # is (before: PIE-S2395 alone).
    "unfit_aggregate_form": (
        "def nn(x: Int) -> Int: return x\n"
        "table g:\n"
        "    from rows\n"
        "\n"
        "    let w = upper(text)\n"
        "    let v = 1.5\n"
        "    group by id\n"
        "    select:\n"
        "        id\n"
        "        c = count(nn(w))\n"
        "        d = count(nn(upper(text)))\n"
        "        s = sum(nn(v))\n"
        "        e = count_distinct(nn(n + 1))\n"
        "table a:\n"
        "    from rows\n"
        "\n"
        "    let w = upper(text)\n"
        "    select:\n"
        "        c = count(nn(w))\n",
        [
            item
            # A call that does not fit its def has no type: `sum` says so.
            for function, line, column, actual, way in (
                ("count", 9, 19, "Text", None),
                ("count", 10, 19, "Text", None),
                ("sum", 11, 17, "Float", untyped("sum")),
                ("count_distinct", 12, 28, "Int of unknown nullability", None),
                ("count", 18, 19, "Text", None),
            )
            for item in (
                (
                    "PIE-S2315",
                    BODY_LINE + line,
                    13,
                    aggregate_argument(function, way),
                ),
                (
                    "PIE-S2395",
                    BODY_LINE + line,
                    column,
                    "Invalid argument for def nn at position 1 (x): "
                    f"expected Int, got {actual}",
                ),
            )
        ],
    ),
    # A def argument that is only a part of the aggregate's argument, or the
    # value of a `let:` name the aggregate reads, is unknown to it alike: its
    # PIE-S2395 is kept (before: `count(nn(n + 1) + 1)` was PIE-S2315 alone),
    # and the aggregate adds PIE-S2315 only in a form it accepts for no
    # argument type, as `min(n + 1)` and `count_distinct(n + 1)` (before:
    # `min(nn(n) + 1)` was PIE-S2395 alone and `count(w)` PIE-S2315 too).
    "unfit_aggregate_part": (
        "def nn(x: Int) -> Int: return x\n"
        "def inc(x: Int) -> Int | None: return x + 1\n"
        "table g:\n"
        "    from rows\n"
        "\n"
        "    let w = nn(n + 1)\n"
        "    group by id\n"
        "    select:\n"
        "        id\n"
        "        c = count(nn(n + 1) + 1)\n"
        "        m = min(nn(n) + 1)\n"
        "        v = count(w)\n"
        "        i = count(inc(n))\n"
        "        d = count_distinct(inc(n))\n"
        "table a:\n"
        "    from rows\n"
        "    select:\n"
        "        c = count(nn(n + 1) + 1)\n",
        [
            (
                code,
                BODY_LINE + line,
                column,
                f"Aggregate function {name} requires a direct field argument; "
                "expression arguments are not supported yet"
                if code == "PIE-S2315"
                else f"Invalid argument for def {name} at position 1 (x): "
                f"expected Int, got {actual}",
            )
            for code, line, column, name, actual in (
                ("PIE-S2395", 5, 13, "nn", "Int of unknown nullability"),
                ("PIE-S2395", 9, 19, "nn", "Int of unknown nullability"),
                ("PIE-S2315", 10, 13, "min", ""),
                ("PIE-S2395", 10, 17, "nn", "Int | None"),
                ("PIE-S2395", 12, 19, "inc", "Int | None"),
                ("PIE-S2315", 13, 13, "count_distinct", ""),
                ("PIE-S2395", 13, 28, "inc", "Int | None"),
                ("PIE-S2395", 17, 19, "nn", "Int of unknown nullability"),
            )
        ],
    ),
    "shape_check_and_field_derive": (
        "shape S:\n"
        "    a: Int | None\n"
        "    b: Text | None\n"
        "    c: Text derive up(b)\n"
        "    k = check(pos(a))\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 3,
                20,
                "Invalid argument for def up at "
                "position 1 (t): expected Text, got Text | None",
            ),
            (
                "PIE-S2395",
                BODY_LINE + 4,
                15,
                "Invalid argument for def pos at "
                "position 1 (x): expected Int, got Int | None",
            ),
        ],
    ),
    "nested_call_argument": (
        "table t:\n    from rows\n    where pos(len(up(note)))\n"
        "    select:\n        id\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 2,
                19,
                "Invalid argument for def up at "
                "position 1 (t): expected Text, got Text | None",
            )
        ],
    ),
    "arity": (
        "table t:\n    from rows\n    where pos(id, id)\n    select:\n        id\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 2,
                11,
                "Invalid arguments for def pos: expected 1, got 2",
            )
        ],
    ),
    "oversized_window_argument": (
        "def t2(x: Int | None) -> Int | None: return x + x\n"
        "query q:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "    qualify:\n"
        "        t2(lag(coalesce(" + ", ".join(["n"] * 500) + ")) window(\n"
        "            order by\n"
        "                id)\n"
        "        ) > 0\n",
        [
            (
                "PIE-S2399",
                BODY_LINE + 6,
                9,
                "The expansion of def t2 has 1009 expression nodes nested 5 deep; "
                "an expansion, with its arguments, has at most 1000 nodes nested "
                "at most 64 deep",
            )
        ],
    ),
    "oversized_call_reports_once": (
        "def f(x: Int | None) -> Int | None: return x + x + x + x\n"
        "table t:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "        v = f(f(f(f(f(f(id))))))\n",
        [
            (
                "PIE-S2399",
                BODY_LINE + 5,
                15,
                "The expansion of def f has 2047 "
                "expression nodes nested 16 deep; an expansion, with its arguments, "
                "has at most 1000 nodes nested at most 64 deep",
            )
        ],
    ),
}


@pytest.mark.parametrize(
    ("relation", "expected"), CALL_ERRORS.values(), ids=CALL_ERRORS
)
def test_each_call_is_checked_where_its_expansion_is_typed(
    relation: str, expected: list[tuple[str, int, int, str]]
) -> None:
    assert _errors(SHAPES + DEFS + relation) == expected


def test_an_alias_argument_matches_its_canonical_type() -> None:
    source = (
        "type Percent = Int\n"
        "shape P:\n"
        "    pct: Percent\n"
        'source ps: P = postgres.table("ps")\n'
        "def pos(x: Int) -> Bool | None: return x > 0\n"
        "table t:\n"
        "    from ps\n"
        "    where pos(pct)\n"
        "    select:\n"
        "        pct\n"
    )
    assert _errors(source) == []


ALIASES = (
    "type Percent = Int\n"
    "type Share = Percent\n"
    "type Positive = Int:\n"
    "    ensure self > 0\n"
    "type Code = Text(max = 3)\n"
    "type Tag = Code\n"
    "enum Status: a, b\n"
    "type State = Status\n"
)


def test_a_def_reads_an_alias_of_its_file_as_the_type_it_expands_to() -> None:
    """A signature alias is its base type, as an operator reads one: the
    body and every argument are checked against that type."""
    source = (
        ALIASES + SHAPES + "def bump(p: Share | None) -> Percent | None: return p + 1\n"
        "table t:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "        b = bump(bump(n))\n"
        "        c = bump(text)\n"
    )
    assert _errors(source) == [
        (
            "PIE-S2395",
            22,
            13,
            "Invalid argument for def bump at position 1 (p): "
            "expected Int | None, got Text",
        )
    ]


def test_a_def_refuses_an_alias_with_ensure_or_type_arguments_or_of_an_enum() -> None:
    source = ALIASES + (
        "def f(a: Positive, b: Tag) -> State | None: return a > 0 and b == ''\n"
    )
    assert _errors(source) == [
        (
            "PIE-S2397",
            9,
            column,
            f"Def f {role} has type {name}; a def parameter or result type is "
            f"exactly {SCALARS}",
        )
        for column, role, name in (
            (10, "parameter a", "Positive"),
            (23, "parameter b", "Tag"),
            (31, "result", "State"),
        )
    ]


def test_keywords_name_a_def_and_its_parameter() -> None:
    source = (
        SHAPES + "def def(return: Int) -> Int | None: return return + 1\n"
        "table t:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "        v = def(id)\n"
    )
    assert _errors(source) == []


def test_a_parameter_named_like_a_function_never_replaces_the_call(
    tmp_path: Path,
) -> None:
    shapes = (
        "shape T:\n"
        "    id: Int\n"
        "    lower: Text\n"
        "    note: Text | None\n"
        'source t: T = postgres.table("t")\n'
    )
    called = _sql(
        tmp_path,
        shapes + "def f(upper: Text | None) -> Text | None: return upper(upper)\n"
        "table r:\n"
        "    from t\n"
        "    select:\n"
        "        a = f(lower)\n"
        "        b = f(trim(note))\n",
    )
    written = _sql(
        tmp_path,
        shapes + "table r:\n    from t\n    select:\n        a = upper(lower)\n"
        "        b = upper(trim(note))\n",
    )
    assert called == written
    assert (
        _errors(
            shapes + "def f(upper: Text | None) -> Text | None: return upper(upper)\n"
            "table r:\n"
            "    from t\n"
            "    select:\n"
            "        a = f(note)\n"
            "        b = f(trim(note))\n"
        )
        == []
    )


def test_a_def_call_can_compute_inline_and_named_window_keys() -> None:
    assert (
        _errors(
            SHAPES + DEFS + "query q:\n"
            "    from rows\n"
            "    let w = window(order by up(text))\n"
            "    select:\n"
            "        id\n"
            "        r = row_number() window(partition by up(text) order by id)\n"
            "        n = rank() window w\n"
        )
        == []
    )


REFUSED = {
    "window_call": (
        "query q:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "        r = pos(id) window(\n"
        "            order by id)\n",
        (BODY_LINE + 4, 13, "a window computation", "pos"),
    ),
    "window_argument": (
        "query q:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "        r = lag(up(text)) window(\n"
        "            order by id)\n",
        (BODY_LINE + 4, 17, "a window computation", "up"),
    ),
    "limit": (
        "table t:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "    order by id\n"
        "    limit up(3)\n",
        (BODY_LINE + 5, 11, "LIMIT", "up"),
    ),
    "grouped_order": (
        "table t:\n"
        "    from rows\n"
        "    group by text\n"
        "    select:\n"
        "        text\n"
        "        c = count()\n"
        "    order by up(text)\n",
        (BODY_LINE + 6, 14, "the ORDER BY of a grouped relation", "up"),
    ),
    "type_argument": (
        "shape S:\n    a: Decimal(abs(pos(9)), 2)\n",
        (BODY_LINE + 1, 20, "a type argument", "pos"),
    ),
    "grouped_window_key": (
        "query q:\n"
        "    from rows\n"
        "    group by text\n"
        "    select:\n"
        "        text\n"
        "        n = count()\n"
        "        r = row_number() window(order by up(text))\n",
        (BODY_LINE + 6, 42, "a window computation", "up"),
    ),
    "window_frame": (
        "query q:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "        r = sum(id) window(\n"
        "            order by id\n"
        "            rows between up(1) preceding and current row)\n",
        (BODY_LINE + 6, 26, "a window computation", "up"),
    ),
    "source_connector": (
        'source s: Row = postgres.table(up("x"))\n',
        (BODY_LINE, 32, "a source connector", "up"),
    ),
}


@pytest.mark.parametrize(("relation", "expected"), REFUSED.values(), ids=REFUSED)
def test_a_def_call_is_refused_where_the_written_form_has_its_own_rule(
    relation: str, expected: tuple[int, int, str, str]
) -> None:
    line, column, position, name = expected
    assert _errors(SHAPES + DEFS + relation) == [
        (
            "PIE-S2397",
            line,
            column,
            f"A def call is not available in {position}: {name}",
        )
    ]


# Def arguments that read ARG in a compound expression; a `let:` name four
# characters long, as `null` is, keeps every column when the literal is
# written in its place.
NULL_LET_ARGUMENTS = (
    "def bb(p: Bool) -> Bool: return p is None\n"
    "table t:\n"
    "    from rows\n"
    "\n"
    "    let nill = None\n"
    "    where pos(coalesce(ARG, n))\n"
    "    select:\n"
    "        id\n"
    "        a = up(lower(ARG))\n"
    "        b = pos(ARG if id > 0 else 1)\n"
    "        c = bb(id in (ARG, 2))\n"
    "        d = pos(len(up(ARG)))\n"
)
# Def arguments that read `let:` names whose values read one bound to null;
# each placeholder is the name, or its value written in its place.
WRITTEN_LETS = (
    "def bb(p: Bool) -> Bool: return p is None\n"
    "def same(x: Int | None) -> Int | None: return x\n"
    "table t:\n"
    "    from rows\n"
    "\n"
    "    let nill = None\n"
    "    let j1 = coalesce(nill, n)\n"
    "    let j2 = j1 + 1\n"
    "    let j3 = nill if id > 0 else 1\n"
    "    let j4 = lower(nill)\n"
    "    let j5 = id in (nill, 2)\n"
    "    let j6 = same(nill)\n"
    "    where pos({J1})\n"
    "    select:\n"
    "        id\n"
    "        a = pos({J2})\n"
    "        b = pos({J3})\n"
    "        c = up({J4})\n"
    "        d = bb({J5})\n"
    "        e = pos({J6})\n"
)
WRITTEN = {
    "J1": "coalesce(None, n)",
    "J2": "coalesce(None, n) + 1",
    "J3": "None if id > 0 else 1",
    "J4": "lower(None)",
    "J5": "id in (None, 2)",
    "J6": "same(None)",
}
# Def arguments that read `let:` names whose values are ill-typed once the
# null they read takes its type; each placeholder is the name, or its value
# written in its place, which starts where the name does. `m` reads one
# outside a def argument.
ILL_TYPED_LETS = (
    "def nt(x: Text) -> Text: return x\n"
    "def bb(p: Bool) -> Bool: return p is None\n"
    "def tw(x: Text) -> Bool | None: return x == x\n"
    "table t:\n"
    "    from rows\n"
    "\n"
    "    let nill = None\n"
    "    let i1 = coalesce(nill, 1)\n"
    "    let i2 = upper(nill) + 1\n"
    "    let i3 = lower(nill) * 2\n"
    "    let i4 = not lower(nill)\n"
    "    let i5 = coalesce(nill, text, 1)\n"
    "    let i6 = text if nill else 1\n"
    "    let i7 = len(nill) + text\n"
    "    let i8 = lower(i1)\n"
    "    let i9 = lower(i1) is None\n"
    "    where pos({I2})\n"
    "    select:\n"
    "        id\n"
    "        a = nt(lower({I1}))\n"
    "        b = pos({I3})\n"
    "        c = bb({I4})\n"
    "        d = pos({I5})\n"
    "        e = pos({I6})\n"
    "        f = pos({I7})\n"
    "        g = nt({I8})\n"
    "        h = tw(lower({I1}))\n"
    "        k = nt(nt(lower({I1})))\n"
    "        m = i2\n"
    "        n = bb(lower({I1}) is None)\n"
    "        o = bb({I9})\n"
    "        p = bb(coalesce(lower({I1}) == 'a', False))\n"
    "        q = nt(text if lower({I1}) == 'a' else 'b')\n"
    "        r = bb(lower({I1}) == 'a')\n"
    "        s = nt(substr(lower({I1}), 1))\n"
)
ILL_TYPED = {
    "I1": "coalesce(None, 1)",
    "I2": "upper(None) + 1",
    "I3": "lower(None) * 2",
    "I4": "not lower(None)",
    "I5": "coalesce(None, text, 1)",
    "I6": "text if None else 1",
    "I7": "len(None) + text",
    "I8": "lower(coalesce(None, 1))",
    "I9": "lower(coalesce(None, 1)) is None",
}
NOT_NUMERIC = "Invalid operands for operator {}: expected numeric operands"
# `+` of a Text and an Int is PIE-S2105; the operator matrix owns its message.
TEXT_PLUS = ANY
LOWER_OF_INT = (
    "Invalid argument type for function lower at position 1: expected Text, got Int"
)
# The bindings of ILL_TYPED_LETS, ill-typed at their own positions.
ILL_TYPED_BINDING_ERRORS = [
    ("PIE-S2105", BODY_LINE + 8, 14, TEXT_PLUS),
    ("PIE-S2105", BODY_LINE + 9, 14, NOT_NUMERIC.format("*")),
    (
        "PIE-S2105",
        BODY_LINE + 10,
        14,
        "Invalid operands for operator not: expected Bool operand",
    ),
    (
        "PIE-S2104",
        BODY_LINE + 11,
        14,
        "Invalid argument types for function coalesce: expected same canonical type",
    ),
    (
        "PIE-S2105",
        BODY_LINE + 12,
        14,
        "Invalid operands for operator conditional: "
        "expected same canonical branch types, got Text and Int",
    ),
    ("PIE-S2105", BODY_LINE + 13, 14, TEXT_PLUS),
    ("PIE-S2104", BODY_LINE + 14, 14, LOWER_OF_INT),
    ("PIE-S2104", BODY_LINE + 15, 14, LOWER_OF_INT),
]
# The errors of the values written by hand where ILL_TYPED_LETS reads them.
ILL_TYPED_ERRORS = [
    ("PIE-S2105", BODY_LINE + 16, 15, TEXT_PLUS),
    ("PIE-S2104", BODY_LINE + 19, 16, LOWER_OF_INT),
    ("PIE-S2105", BODY_LINE + 20, 17, NOT_NUMERIC.format("*")),
    (
        "PIE-S2105",
        BODY_LINE + 21,
        16,
        "Invalid operands for operator not: expected Bool operand",
    ),
    (
        "PIE-S2104",
        BODY_LINE + 22,
        17,
        "Invalid argument types for function coalesce: expected same canonical type",
    ),
    (
        "PIE-S2105",
        BODY_LINE + 23,
        17,
        "Invalid operands for operator conditional: "
        "expected same canonical branch types, got Text and Int",
    ),
    ("PIE-S2105", BODY_LINE + 24, 17, TEXT_PLUS),
    ("PIE-S2104", BODY_LINE + 25, 16, LOWER_OF_INT),
    ("PIE-S2104", BODY_LINE + 26, 16, LOWER_OF_INT),
    ("PIE-S2104", BODY_LINE + 27, 19, LOWER_OF_INT),
    ("PIE-S2104", BODY_LINE + 29, 16, LOWER_OF_INT),
    ("PIE-S2104", BODY_LINE + 30, 16, LOWER_OF_INT),
    ("PIE-S2104", BODY_LINE + 31, 25, LOWER_OF_INT),
    ("PIE-S2104", BODY_LINE + 32, 24, LOWER_OF_INT),
    (
        "PIE-S2395",
        BODY_LINE + 33,
        13,
        "Invalid argument for def bb at position 1 (p): "
        "expected Bool, got Bool of unknown nullability",
    ),
    ("PIE-S2104", BODY_LINE + 33, 16, LOWER_OF_INT),
    (
        "PIE-S2104",
        BODY_LINE + 34,
        16,
        "Invalid arguments for function substr: expected 3, got 2",
    ),
    ("PIE-S2104", BODY_LINE + 34, 23, LOWER_OF_INT),
]
NULLS = {
    "null_argument": (
        "table t:\n"
        "    from rows\n"
        '    where pos(None) and up(None) == "A"\n'
        "    select:\n"
        "        id\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 2,
                11,
                "Invalid argument for def pos at "
                "position 1 (x): expected Int, got null",
            ),
            (
                "PIE-S2395",
                BODY_LINE + 2,
                25,
                "Invalid argument for def up at "
                "position 1 (t): expected Text, got null",
            ),
        ],
    ),
    "null_only_argument": (
        "table t:\n"
        "    from rows\n"
        "    where pos(coalesce(None, None))\n"
        "    select:\n"
        "        id\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 2,
                11,
                "Invalid argument for def pos at "
                "position 1 (x): expected Int, got null",
            )
        ],
    ),
    "null_into_nullable": (
        "def opt(x: Int | None) -> Int | None: return coalesce(x, 0)\n"
        "table t:\n"
        "    from rows\n"
        "    where opt(None) > 0\n"
        "    select:\n"
        "        id\n",
        [],
    ),
    "null_body": (
        "def f(x: Int) -> Text: return None if x > 0 else None\n"
        "def g(x: Int) -> Text | None: return None if x > 0 else None\n",
        [
            (
                "PIE-S2402",
                BODY_LINE,
                31,
                "Def f body is always null, but its declared return type is not null",
            )
        ],
    ),
    "null_operand_argument": (
        "table t:\n"
        "    from rows\n"
        "    where pos(id + None) and pos(-None)\n"
        "    select:\n"
        "        id\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 2,
                column,
                "Invalid argument for def pos at "
                "position 1 (x): expected Int, got null",
            )
            for column in (11, 30)
        ],
    ),
    "null_comparison_argument": (
        "def same(x: Text | None) -> Text | None: return x\n"
        "def flag(b: Bool | None) -> Bool | None: return b\n"
        "table t:\n"
        "    from rows\n"
        "    where flag(id == (id + None))\n"
        "    select:\n"
        "        id\n"
        "        v = same(id == (id + None))\n"
        "        w = up(id == (id + None))\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + line,
                13,
                f"Invalid argument for def {name} at position 1 ({parameter}): "
                f"expected Text{nullability}, got Bool of unknown nullability",
            )
            for line, name, parameter, nullability in (
                (7, "same", "x", " | None"),
                (8, "up", "t", ""),
            )
        ],
    ),
    # A comparison with the null literal is never true (PIE-S2105), in an
    # argument as by hand: it is reported once at the argument, however many
    # times the body uses it, as any error inside an argument is, and the
    # argument is then not checked against the parameter, so no PIE-S2395
    # restates it.
    "null_literal_comparison_argument": (
        "def flag(b: Bool) -> Bool | None: return b or b\n"
        "table t:\n"
        "    from rows\n"
        "    where flag(id == None)\n"
        "    select:\n"
        "        id\n"
        "        w = up(text != None)\n",
        [
            (
                "PIE-S2105",
                BODY_LINE + 3,
                16,
                "Invalid operands for operator ==: comparison with null is "
                "never true; write `is None` instead",
            ),
            (
                "PIE-S2105",
                BODY_LINE + 6,
                16,
                "Invalid operands for operator !=: comparison with null is "
                "never true; write `is not None` instead",
            ),
        ],
    ),
    # A null argument makes a comparison of the body never true; it is
    # reported where the expansion is typed, at the call.
    "null_argument_in_a_body_comparison": (
        "def low(x: Int | None) -> Bool | None: return x < 3\n"
        "table t:\n"
        "    from rows\n"
        "    where low(None)\n"
        "    select:\n"
        "        id\n",
        [
            (
                "PIE-S2105",
                BODY_LINE + 3,
                11,
                "Invalid operands for operator <: comparison with null is never true",
            )
        ],
    ),
    # A null argument for a nullable parameter makes a cast of the body a cast
    # of null; one that does not fit its non-null parameter is PIE-S2395 alone.
    "null_argument_in_a_body_cast": (
        "def fl(x: Int) -> Float | None: return Float(x)\n"
        "def fn(x: Int | None) -> Float | None: return Float(x)\n"
        "table t:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "        a = fl(None)\n"
        "        b = fn(None)\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 6,
                13,
                "Invalid argument for def fl at position 1 (x): expected Int, got null",
            ),
            (
                "PIE-S2105",
                BODY_LINE + 7,
                13,
                "Invalid cast from null to Float: only Int-to-Float conversion is supported",
            ),
        ],
    ),
    # A `let:` name bound to null, also through other lets, is the null
    # literal wherever the expansion reads it, as emission inlines it.
    "null_let_argument": (
        "table t:\n"
        "    from rows\n"
        "\n"
        "    let k = None\n"
        "    let k2 = k\n"
        "    let k3 = k2\n"
        "    where pos(k) and pos(k3)\n"
        "    select:\n"
        "        id\n"
        "        a = up(k2)\n"
        "        b = pos(k + 1)\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + line,
                column,
                f"Invalid argument for def {name} at position 1 ({parameter}): "
                f"expected {expected}, got null",
            )
            for line, column, name, parameter, expected in (
                (6, 11, "pos", "x", "Int"),
                (6, 22, "pos", "x", "Int"),
                (9, 13, "up", "t", "Text"),
                (10, 13, "pos", "x", "Int"),
            )
        ],
    ),
    # Such a let that does not fit its non-null parameter is PIE-S2395
    # alone, also where the body compares or casts it; for a nullable
    # parameter the cast is a cast of null, as with the literal.
    "null_let_argument_in_a_body_cast_or_comparison": (
        "def fl(x: Int) -> Float | None: return Float(x)\n"
        "def fn(x: Int | None) -> Float | None: return Float(x)\n"
        "table t:\n"
        "    from rows\n"
        "\n"
        "    let k = None\n"
        "    let k2 = k\n"
        "    where pos(k2)\n"
        "    select:\n"
        "        id\n"
        "        a = fl(k)\n"
        "        b = fn(k2)\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 7,
                11,
                "Invalid argument for def pos at position 1 (x): "
                "expected Int, got null",
            ),
            (
                "PIE-S2395",
                BODY_LINE + 10,
                13,
                "Invalid argument for def fl at position 1 (x): expected Int, got null",
            ),
            (
                "PIE-S2105",
                BODY_LINE + 11,
                13,
                "Invalid cast from null to Float: only Int-to-Float conversion is supported",
            ),
        ],
    ),
    # An argument that reads such a let is checked as emission writes it: the
    # null literal in the let's place takes its type from where it stands, and
    # a call inside the argument that it does not fit is the one error.
    "null_let_inside_an_argument": (
        NULL_LET_ARGUMENTS.replace("ARG", "nill"),
        [
            (
                "PIE-S2395",
                BODY_LINE + line,
                column,
                f"Invalid argument for def {name} at position 1 ({parameter}): "
                f"expected {expected}, got {actual}",
            )
            for line, column, name, parameter, expected, actual in (
                (5, 11, "pos", "x", "Int", "Int | None"),
                (8, 13, "up", "t", "Text", "Text | None"),
                (9, 13, "pos", "x", "Int", "Int | None"),
                (10, 13, "bb", "p", "Bool", "Bool | None"),
                (11, 21, "up", "t", "Text", "null"),
            )
        ],
    ),
    # A let bound to another always-null value is null too; one whose binding
    # has an error of its own, also through an alias, is not checked, as an
    # argument with an error of its own is not.
    "always_null_let_argument": (
        "def nn(x: Int) -> Int: return x\n"
        "def plusn(x: Int | None) -> Int | None: return x + 1\n"
        "table t:\n"
        "    from rows\n"
        "\n"
        "    let m = id + None\n"
        "    let m2 = -None\n"
        "    let m3 = coalesce(None, None)\n"
        "    let m4 = plusn(None)\n"
        "    let m5 = m + 1\n"
        "    let e = id == None\n"
        "    let f = nn(None)\n"
        "    let g = f\n"
        "    let h = zz + None\n"
        "    select:\n"
        "        id\n"
        "        a = pos(m)\n"
        "        b = pos(m2)\n"
        "        c = pos(m3)\n"
        "        d = pos(m4)\n"
        "        q = pos(m5)\n"
        "        w = pos(e)\n"
        "        x = pos(f)\n"
        "        y = pos(g)\n"
        "        z = pos(h)\n",
        [
            (
                "PIE-S2105",
                BODY_LINE + 10,
                13,
                "Invalid operands for operator ==: comparison with null is "
                "never true; write `is None` instead",
            ),
            (
                "PIE-S2395",
                BODY_LINE + 11,
                13,
                "Invalid argument for def nn at position 1 (x): expected Int, got null",
            ),
            ("PIE-S2102", BODY_LINE + 13, 13, "Unknown field: zz"),
            *(
                (
                    "PIE-S2395",
                    BODY_LINE + line,
                    13,
                    "Invalid argument for def pos at position 1 (x): "
                    "expected Int, got null",
                )
                for line in range(16, 21)
            ),
        ],
    ),
    # A `let:` name that an aggregate reads is checked with its binding's type
    # and is null where its value is, so `sum(nn(nill))` is PIE-S2395 and
    # PIE-S2315, as `sum(nn(null))` is (before: PIE-S2315 alone). A single
    # file's `min` and `max` read no `let:` name: it is checked the same way,
    # and the aggregate is PIE-S2315 (before: an unknown field, PIE-S2102).
    "null_let_in_an_aggregate_argument": (
        "def nn(x: Int) -> Int: return x\n"
        "table t:\n"
        "    from rows\n"
        "\n"
        "    let nill = None\n"
        "    where pos(nill)\n"
        "    group by id\n"
        "    select:\n"
        "        id\n"
        "        c = sum(nn(nill))\n"
        "        m = max(nn(nill))\n"
        "        l = min(nill)\n",
        [
            (
                "PIE-S2395",
                BODY_LINE + 5,
                11,
                "Invalid argument for def pos at position 1 (x): "
                "expected Int, got null",
            ),
            (
                "PIE-S2315",
                BODY_LINE + 9,
                13,
                "Aggregate function sum takes a field, or fields joined by `+`, `-` and `*`, of an Int, Float or Decimal type; a number literal may join them only in an Int or Float result",
            ),
            (
                "PIE-S2395",
                BODY_LINE + 9,
                17,
                "Invalid argument for def nn at position 1 (x): expected Int, got null",
            ),
            (
                "PIE-S2315",
                BODY_LINE + 10,
                13,
                "Aggregate function max requires a direct field argument; "
                "expression arguments are not supported yet",
            ),
            (
                "PIE-S2395",
                BODY_LINE + 10,
                17,
                "Invalid argument for def nn at position 1 (x): expected Int, got null",
            ),
            (
                "PIE-S2315",
                BODY_LINE + 11,
                13,
                "Aggregate function min requires a direct field argument; "
                "expression arguments are not supported yet",
            ),
        ],
    ),
    # Each argument reads a `let:` name whose value reads one bound to null;
    # it is checked with every value written in, as emission writes it.
    "let_reading_a_null_let": (
        WRITTEN_LETS.format(**{key: key.lower() for key in WRITTEN}),
        [
            (
                "PIE-S2395",
                BODY_LINE + line,
                column,
                f"Invalid argument for def {name} at position 1 ({parameter}): "
                f"expected {expected}, got {actual}",
            )
            for line, column, name, parameter, expected, actual in (
                (12, 11, "pos", "x", "Int", "Int | None"),
                (15, 13, "pos", "x", "Int", "Int of unknown nullability"),
                (16, 13, "pos", "x", "Int", "Int | None"),
                (17, 13, "up", "t", "Text", "Text | None"),
                (18, 13, "bb", "p", "Bool", "Bool | None"),
                (19, 13, "pos", "x", "Int", "null"),
            )
        ],
    ),
    "null_comparison_body": (
        "def f(x: Int | None) -> Bool | None: return x == None\n",
        [
            (
                "PIE-S2105",
                BODY_LINE,
                45,
                "Invalid operands for operator ==: comparison with null is "
                "never true; write `is None` instead",
            )
        ],
    ),
    "null_operand_body": (
        "def f(x: Int) -> Int | None: return x + None\n"
        "def g(x: Int) -> Int: return x + None\n",
        [
            (
                "PIE-S2402",
                BODY_LINE + 1,
                30,
                "Def g body is always null, but its declared return type is not null",
            )
        ],
    ),
    "unknown_body": (
        "def f(x: Int) -> Int | None: return -None if x > 0 else x\n",
        [
            (
                "PIE-S2402",
                BODY_LINE,
                37,
                "Def f body type is not known, so it "
                "cannot match declared return type Int",
            )
        ],
    ),
    # Before: PIE-S2402 as an unknown body. A coalesce of only nulls takes the
    # type of the branch beside it, as `null if x > 0 else x` does.
    "null_coalesce_branch_body": (
        "def f(x: Int) -> Int | None: return coalesce(None, None) if x > 0 else x\n",
        [],
    ),
}


@pytest.mark.parametrize(("source", "expected"), NULLS.values(), ids=NULLS)
def test_null_is_nullable_and_an_unknown_body_fits_no_result(
    source: str, expected: list[tuple[str, int, int, str]]
) -> None:
    assert _errors(SHAPES + DEFS + source) == expected


def test_an_argument_reads_a_null_let_as_the_literal_written_in_its_place() -> None:
    """The literal itself, written where the let is read, gives the same
    errors: one at the innermost call it does not fit, after which it is
    Unknown to every call around it. Written as a list option, it also warns
    that it never matches (PIE-S2107), which a `let:` name bound to it does
    not."""
    assert [
        error
        for error in _errors(SHAPES + DEFS + NULL_LET_ARGUMENTS.replace("ARG", "None"))
        if error[0] != "PIE-S2107"
    ] == NULLS["null_let_inside_an_argument"][1]


def test_an_argument_reads_each_let_as_its_value_written_in_its_place() -> None:
    """The values themselves, written where their names are read, give the
    same errors at the same calls; a None written as a list option also
    warns that it never matches (PIE-S2107)."""
    assert [
        error
        for error in _errors(SHAPES + DEFS + WRITTEN_LETS.format(**WRITTEN))
        if error[0] != "PIE-S2107"
    ] == NULLS["let_reading_a_null_let"][1]


@pytest.mark.parametrize(
    ("spelling", "expected"),
    [
        (
            {key: key.lower() for key in ILL_TYPED},
            ILL_TYPED_BINDING_ERRORS
            + [
                error
                for error in ILL_TYPED_ERRORS
                # Reads of a name whose binding has those errors.
                if error[1] - BODY_LINE not in {16, 20, 21, 22, 23, 24, 25, 30}
            ],
        ),
        (ILL_TYPED, ILL_TYPED_BINDING_ERRORS + ILL_TYPED_ERRORS),
    ],
    ids=["let_names", "values_written_in"],
)
def test_a_let_value_ill_typed_once_the_null_it_reads_has_a_type_is_an_error(
    spelling: dict[str, str], expected: list[tuple[str, int, int, str]]
) -> None:
    """A `let:` value is typed as written: a `let:` name bound to null takes
    its type from where it stands, as `null` does, so a value ill-typed only
    then reports its errors in its binding, at their own positions, also
    inside a value whose type is known without them (`is null`), whether a
    def argument, another read (`m = i2`) or nothing reads it, and a read of
    it adds nothing. A value written by hand where a name would be read
    reports them there, once however many times the body uses it, also
    inside a value whose type is known without them (`is null`,
    `coalesce(..., false)`, a conditional's condition), next to an error of
    its own (`substr`), and is checked against its parameter when it still
    has a type (`r`)."""
    assert _errors(SHAPES + DEFS + ILL_TYPED_LETS.format(**spelling)) == expected


# Def arguments that read `let:` names whose values are ill-typed once the
# null they read takes its type but still have a type (`w`, `c`), or that
# meet an error of another message at the same call (`substr`), or that have
# an error of their own (`zz`, `lower(1)`); each placeholder is the name, or
# its value written in its place, which starts where the name does.
KEPT_TYPE_LETS = (
    "def nn(x: Int) -> Int: return x\n"
    "def bb(p: Bool) -> Bool: return p is None\n"
    "table t:\n"
    "    from rows\n"
    "\n"
    "    let nill = None\n"
    "    let j = coalesce(nill, 1)\n"
    "    let e = lower(j)\n"
    "    let w = e is None\n"
    "    let c = e == 'a'\n"
    "    select:\n"
    "        id\n"
    "        a = nn({W})\n"
    "        b = bb({C})\n"
    "        d = bb(len({C}) > 0)\n"
    "        f = bb(substr({J}, 0, 1) is None)\n"
    "        g = nn({NILL} + zz)\n"
    "        h = nn({NILL} + lower(1))\n"
)
KEPT_TYPE = {
    "W": "lower(coalesce(None, 1)) is None",
    "C": "lower(coalesce(None, 1)) == 'a'",
    "J": "coalesce(None, 1)",
    "NILL": "None",
}


@pytest.mark.parametrize(
    ("spelling", "written_in"),
    [({key: key.lower() for key in KEPT_TYPE}, False), (KEPT_TYPE, True)],
    ids=["let_names", "values_written_in"],
)
def test_an_argument_is_checked_with_the_type_its_let_value_still_has(
    spelling: dict[str, str], written_in: bool
) -> None:
    """A `let:` value ill-typed once the null it reads takes its type keeps
    the type it still has, so its argument is checked against its parameter
    as the value written by hand is; the value's error is in its binding
    (`e`), and once more at each read where the value is written by hand,
    also where another error is at the same call (`substr`); and an argument
    with an error of its own is not checked against its parameter, as the
    literal spelling is not."""
    lower_of_int = (
        "Invalid argument type for function lower at position 1: expected Text, got Int"
    )
    unknown_nullability = (
        "Invalid argument for def bb at position 1 (p): "
        "expected Bool, got Bool of unknown nullability"
    )
    written = [lower_of_int] if written_in else []
    assert _errors(SHAPES + KEPT_TYPE_LETS.format(**spelling)) == [
        ("PIE-S2104", BODY_LINE + 5, 13, lower_of_int),
        (
            "PIE-S2395",
            BODY_LINE + 10,
            13,
            "Invalid argument for def nn at position 1 (x): expected Int, got Bool",
        ),
        *(("PIE-S2104", BODY_LINE + 10, 16, message) for message in written),
        ("PIE-S2395", BODY_LINE + 11, 13, unknown_nullability),
        *(("PIE-S2104", BODY_LINE + 11, 16, message) for message in written),
        ("PIE-S2395", BODY_LINE + 12, 13, unknown_nullability),
        (
            "PIE-S2104",
            BODY_LINE + 12,
            16,
            "Invalid argument type for function len at position 1: "
            "expected Text, got Bool",
        ),
        *(("PIE-S2104", BODY_LINE + 12, 20, message) for message in written),
        (
            "PIE-S2104",
            BODY_LINE + 13,
            16,
            "Invalid argument type for function substr at position 1: "
            "expected Text, got Int",
        ),
        ("PIE-S2102", BODY_LINE + 14, 23, "Unknown field: zz"),
        ("PIE-S2104", BODY_LINE + 15, 23, lower_of_int),
    ]


def test_a_deep_let_value_read_deep_in_an_expression_is_written_in() -> None:
    """A `let:` value is written in where typing starts, not where the
    argument stands deep in its expression, so its depth adds to none."""
    chain = " + 1" * 300
    source = SHAPES + (
        "def nn(x: Int) -> Int: return x\n"
        "table t:\n"
        "    from rows\n"
        "\n"
        "    let nill = None\n"
        f"    let jj = coalesce(nill, n){chain}\n"
        "    select:\n"
        "        id\n"
        f"        a = nn(jj){chain}\n"
    )
    assert _errors(source) == [
        (
            "PIE-S2395",
            16,
            13,
            "Invalid argument for def nn at position 1 (x): "
            "expected Int, got Int of unknown nullability",
        )
    ]


def test_an_unknown_type_without_an_error_stays_unchecked() -> None:
    """Gradual typing: nothing is known about a field of a shapeless source,
    so its argument is not checked, as the same expression by hand is not."""
    source = (
        'source raw = postgres.table("raw")\n'
        + DEFS
        + "table t:\n    from raw\n    where pos(zz)\n    select:\n        zz\n"
    )
    assert [code for code, *_ in _errors(source)] == ["PIE-S2303"]


def test_a_let_bound_to_null_is_null_over_an_unknown_row() -> None:
    """A `let:` name is its value over a shapeless source too, as emission
    inlines it: one bound to null is null, and one bound to a field of
    unknown type stays unchecked."""
    source = (
        'source raw = postgres.table("raw")\n' + DEFS + "table t:\n"
        "    from raw\n"
        "\n"
        "    let k = None\n"
        "    let z = zz\n"
        "    where pos(z) and pos(k)\n"
        "    select:\n"
        "        zz\n"
    )
    assert _errors(source) == [
        ("PIE-S2303", 1, 1, "Source raw has no bound shape; row schema is unknown"),
        (
            "PIE-S2395",
            9,
            22,
            "Invalid argument for def pos at position 1 (x): expected Int, got null",
        ),
    ]


def test_unknown_grouped_fields_in_def_arguments_do_not_add_type_cascades() -> None:
    """An undeclared grouped input stays unknown inside a def argument;
    typing the argument must not invent a second def-type error."""
    source = (
        SHAPES + "def nn(x: Int) -> Int: return x\n"
        "table t:\n"
        "    from rows\n"
        "\n"
        "    group by:\n"
        "        id\n"
        "    select:\n"
        "        id\n"
        "        a = nn(unknownk)\n"
        "        b = nn(unknownk + 1)\n"
        "        c = count(n)\n"
    )
    assert _errors(source) == [
        ("PIE-S2102", BODY_LINE + 6, 16, "Unknown field: unknownk"),
        ("PIE-S2102", BODY_LINE + 7, 16, "Unknown field: unknownk"),
        (
            "PIE-S2319",
            BODY_LINE + 7,
            16,
            "Grouped scalar projection expressions are not supported yet; select the GROUP BY keys and aggregates by name here, then compute or add the column in another query that reads this one with `from` and has no `group by`",
        ),
    ]


def test_a_call_typed_beside_an_unknown_argument_is_checked_for_its_type_alone() -> (
    None
):
    """Over a shapeless source a built-in call whose signature fixes its result
    type has that type, so a def checks it (before: unknown and unchecked):
    `tx(len(t))` does not fit, while `abs(t)`, which keeps its argument's
    type, is a number of unknown type, which `nn(abs(t))` does not check. Its
    nullability follows from the argument of unknown type and is not checked,
    as that argument's is not, also through an operator, a conditional or a
    `let:` name, and beside a field of unknown type that an upstream error
    explains; a comparison stays a `Bool` of unknown nullability, as before."""
    source = (
        SHAPES + 'source raw = postgres.table("raw")\n'
        "def nn(x: Int) -> Int: return x\n"
        "def tn(x: Text) -> Text: return x\n"
        "def tx(x: Text | None) -> Text | None: return x\n"
        "def bn(x: Bool) -> Bool: return x\n"
        "table t:\n"
        "    from raw\n"
        "\n"
        "    let k = lower(t)\n"
        "    let m = len(t) + 1\n"
        "    select:\n"
        "        id\n"
        "        a = tn(lower(t))\n"
        "        b = nn(m)\n"
        "        c = tn(k)\n"
        "        d = nn(year(None))\n"
        '        e = bn(contains(t, "x"))\n'
        "        f = nn(len(t) if len(u) > 0 else 0)\n"
        "        g = tx(len(t))\n"
        "        h = nn(abs(t))\n"
        "        i = bn(t == 1)\n"
        "table bad:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "        x = text + 1\n"
        "query reads:\n"
        "    from bad\n"
        "    select:\n"
        "        y = tn(lower(x))\n"
    )
    text_plus_int = (
        "Invalid operands for operator +: expected numeric operands; "
        "use `concat(...)` with `Text(n)` to join Text values"
    )
    assert _errors(source) == [
        ("PIE-S2303", 8, 1, "Source raw has no bound shape; row schema is unknown"),
        *(
            (
                "PIE-S2395",
                line,
                13,
                f"Invalid argument for def {name} at position 1 (x): "
                f"expected {expected}, got {actual} of unknown nullability",
            )
            for line, name, expected, actual in (
                (26, "tx", "Text | None", "Int"),
                (28, "bn", "Bool", "Bool"),
            )
        ),
        ("PIE-S2105", 33, 13, text_plus_int),
    ]


def test_a_let_value_that_reads_no_field_is_known_over_an_unknown_row() -> None:
    """Over a shapeless source a `let:` value that does not depend on the row,
    or whose type does not (`a is null`), has its type where it is read, in
    a def argument or not (`len(u3)`), as the value written by hand has; one
    derived from a field of unknown type stays unchecked."""
    source = (
        'source raw = postgres.table("raw")\n'
        "def nn(x: Int) -> Int: return x\n"
        "def tn(x: Text) -> Text: return x\n"
        "table t:\n"
        "    from raw\n"
        "\n"
        "    let u3 = a is None\n"
        "    let u8 = coalesce(a, 1)\n"
        "    let u9 = 1 > 2\n"
        "    let u0 = True\n"
        "    select:\n"
        "        id\n"
        "        x = nn(u0)\n"
        "        y = tn(u9)\n"
        "        z = nn(u3)\n"
        "        w = nn(u8)\n"
        "        m = len(u3)\n"
    )
    assert _errors(source) == [
        ("PIE-S2303", 1, 1, "Source raw has no bound shape; row schema is unknown"),
        *(
            (
                "PIE-S2395",
                line,
                13,
                f"Invalid argument for def {name} at position 1 (x): "
                f"expected {expected}, got {actual}",
            )
            for line, name, expected, actual in (
                (13, "nn", "Int", "Bool"),
                (14, "tn", "Text", "Bool of unknown nullability"),
                (15, "nn", "Int", "Bool"),
            )
        ),
        (
            "PIE-S2104",
            17,
            13,
            "Invalid argument type for function len at position 1: "
            "expected Text, got Bool",
        ),
    ]


def test_an_aggregate_reads_a_let_value_with_its_type_over_an_unknown_row() -> None:
    """Over a shapeless source an aggregate that reads a `let:` name as its
    value has the binding's type, so a def it is passed to checks it, as
    `count(wrapn(n is not null))` is (before: unchecked)."""
    source = (
        'source raw = postgres.table("raw")\n'
        "def wrapn(x: Int) -> Int: return x\n"
        "table g:\n"
        "    from raw\n"
        "\n"
        "    let w = n is not None\n"
        "    group by id\n"
        "    select:\n"
        "        id\n"
        "        o = count(wrapn(w))\n"
    )
    assert _errors(source) == [
        ("PIE-S2303", 1, 1, "Source raw has no bound shape; row schema is unknown"),
        (
            "PIE-S2395",
            10,
            19,
            "Invalid argument for def wrapn at position 1 (x): expected Int, got Bool",
        ),
    ]


def test_a_global_aggregate_over_an_unknown_row_checks_its_let_argument() -> None:
    """Over a shapeless source a global aggregate that reads a `let:` name
    bound to a constant passes the constant to the def, which refuses it
    (PIE-S2395), and the aggregate refuses a constant as its argument
    (PIE-S2315), as once the argument fits: `count(tt(w))` is PIE-S2315
    (before: PIE-S2395 alone)."""
    source = (
        'source raw = postgres.table("raw")\n'
        "def nn(x: Int) -> Int: return x\n"
        "def tt(x: Text) -> Text: return x\n"
        "table g:\n"
        "    from raw\n"
        "\n"
        "    let w = 'x'\n"
        "    select:\n"
        "        c = count(nn(w))\n"
        "table f:\n"
        "    from raw\n"
        "\n"
        "    let w = 'x'\n"
        "    select:\n"
        "        c = count(tt(w))\n"
    )
    expression_argument = (
        "Aggregate function count requires a direct field argument; "
        "expression arguments are not supported yet"
    )
    assert _errors(source) == [
        ("PIE-S2303", 1, 1, "Source raw has no bound shape; row schema is unknown"),
        ("PIE-S2315", 9, 13, expression_argument),
        (
            "PIE-S2395",
            9,
            19,
            "Invalid argument for def nn at position 1 (x): expected Int, got Text",
        ),
        ("PIE-S2315", 15, 13, expression_argument),
    ]


def test_a_null_aggregate_argument_reports_its_def_mismatch() -> None:
    """A null argument of a def inside an aggregate, `null` itself, an
    always-null value or a `let:` name whose value written in is one, keeps
    its PIE-S2395 at the call, as outside an aggregate (before: dropped, and
    PIE-S2315 alone), grouped or not; the aggregate adds PIE-S2315 only in a
    form it accepts for no argument type: `count(nn(n + null))` is
    PIE-S2395 alone. An argument with an error of its own is not checked,
    nor is one that reads a binding with one, as outside an aggregate, and
    one that fits its nullable parameter is no mismatch."""
    source = SHAPES + (
        "def nn(x: Int) -> Int: return x\n"
        "def ni(x: Int | None) -> Int | None: return x\n"
        "table g:\n"
        "    from rows\n"
        "\n"
        "    let nill = None\n"
        "    let w = n + None\n"
        "    let bad = lower(n)\n"
        "    let v = bad + None\n"
        "    group by id\n"
        "    select:\n"
        "        id\n"
        "        a = sum(nn(None))\n"
        "        b = count(nn(n + None))\n"
        "        c = count(nn(coalesce(None, None)))\n"
        "        d = max(nn(None))\n"
        "        e = sum(nn(nill))\n"
        "        f = count(nn(w))\n"
        "        g = sum(nn(w))\n"
        "        h = count(nn(lower(n) + None))\n"
        "        i = count(nn(v))\n"
        "        j = sum(ni(None))\n"
        "table a:\n"
        "    from rows\n"
        "    select:\n"
        "        s = sum(nn(None))\n"
        "table o:\n"
        "    from rows\n"
        "\n"
        "    let nill = None\n"
        "    let w = n + None\n"
        "    let bad = lower(n)\n"
        "    let v = bad + None\n"
        "    select:\n"
        "        id\n"
        "        p = nn(None)\n"
        "        q = nn(w)\n"
        "        r = nn(nill)\n"
        "        s = nn(v)\n"
        "        u = nn(lower(n) + None)\n"
    )

    def expression_argument(
        function: str, line: int, way: str | None = None
    ) -> tuple[str, int, int, str]:
        return ("PIE-S2315", line, 13, aggregate_argument(function, way))

    def null_argument(line: int, column: int) -> tuple[str, int, int, str]:
        return (
            "PIE-S2395",
            line,
            column,
            "Invalid argument for def nn at position 1 (x): expected Int, got null",
        )

    assert _errors(source) == [
        ("PIE-S2104", 15, 15, LOWER_OF_INT),
        expression_argument("sum", 20, ""),
        null_argument(20, 17),
        null_argument(21, 19),
        expression_argument("count", 22),
        null_argument(22, 19),
        expression_argument("max", 23),
        null_argument(23, 17),
        expression_argument("sum", 24, ""),
        null_argument(24, 17),
        null_argument(25, 19),
        expression_argument("sum", 26, untyped("sum")),
        null_argument(26, 17),
        expression_argument("count", 27),
        null_argument(28, 19),
        expression_argument("sum", 29, ""),
        expression_argument("sum", 33, ""),
        null_argument(33, 17),
        ("PIE-S2104", 39, 15, LOWER_OF_INT),
        null_argument(43, 13),
        null_argument(44, 13),
        null_argument(45, 13),
        null_argument(46, 13),
        ("PIE-S2104", 47, 16, LOWER_OF_INT),
    ]


def test_a_selected_field_passed_to_a_def_it_does_not_fit_has_no_type() -> None:
    """A field passed to a def it does not fit is unknown, so a select item
    that outputs it, a group key or an unaliased or qualified name included,
    has no type, as a computed output with an error has: a relation that
    reads it is not checked against the field's type (before: PIE-S2104 at
    each `lower`). One that fits keeps the field's type."""
    source = SHAPES + (
        "def nn(x: Int) -> Int: return x\n"
        "def ni(x: Int | None) -> Int | None: return x\n"
        "table g:\n"
        "    from rows\n"
        "    group by n\n"
        "    select:\n"
        "        k = nn(n)\n"
        "        c = count()\n"
        "table q:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n"
        "        nn(n)\n"
        "        m = nn(rows.n)\n"
        "table fit:\n"
        "    from rows\n"
        "    group by n\n"
        "    select:\n"
        "        k = ni(n)\n"
        "        c = count()\n"
        "table r:\n"
        "    from g\n"
        "    select:\n"
        "        a = lower(k)\n"
        "table s:\n"
        "    from q\n"
        "    select:\n"
        "        a = lower(n)\n"
        "        b = lower(m)\n"
        "table t:\n"
        "    from fit\n"
        "    select:\n"
        "        a = lower(k)\n"
    )
    assert _errors(source) == [
        *(
            (
                "PIE-S2395",
                line,
                column,
                "Invalid argument for def nn at position 1 (x): "
                "expected Int, got Int | None",
            )
            for line, column in ((14, 13), (20, 9), (21, 13))
        ),
        ("PIE-S2104", 40, 13, LOWER_OF_INT),
    ]


def test_a_def_argument_that_reads_a_null_let_has_its_written_type_around_it() -> None:
    """With `k = null` and `j = coalesce(k, 1)`, the argument `j` is `Int not
    null`, as `coalesce(null, 1)` is, also to the call around the def, so
    `lower(ident(j))` is PIE-S2104 at `lower`, as the value written by hand
    is (before: unchecked, and emission wrote `lower(COALESCE(NULL, 1))`)."""
    source = (
        SHAPES + "def ident(x: Int) -> Int: return x\n"
        "table q:\n"
        "    from rows\n"
        "\n"
        "    let k = None\n"
        "    let j = coalesce(k, 1)\n"
        "    select:\n"
        "        v = lower(ident(j))\n"
        "        w = lower(ident(coalesce(None, 1)))\n"
    )
    assert _errors(source) == [
        ("PIE-S2104", line, 13, LOWER_OF_INT) for line in (15, 16)
    ]


def test_each_error_of_a_let_value_is_reported_in_its_binding() -> None:
    """A `let:` value ill-typed once the null it reads takes its type reports
    each of its errors in its binding, at its own position, as the value
    written by hand reports them where it is written, and a def argument or
    another read of it adds nothing (before: one PIE-S2104 at the start of
    the argument `d`, and none for `z = d`)."""
    source = (
        SHAPES + "def nn(x: Int) -> Int: return x\n"
        "table q:\n"
        "    from rows\n"
        "\n"
        "    let k = None\n"
        "    let j = coalesce(k, 1)\n"
        "    let d = len(j) + len(j)\n"
        "    select:\n"
        "        y = nn(d)\n"
        "        z = d\n"
    )
    len_of_int = (
        "Invalid argument type for function len at position 1: expected Text, got Int"
    )
    assert _errors(source) == [
        ("PIE-S2104", 14, 13, len_of_int),
        ("PIE-S2104", 14, 22, len_of_int),
    ]


def test_a_satisfying_argument_matches_its_alias_canonical_type() -> None:
    source = (
        "type Percent = Int\n"
        "shape P:\n"
        "    pct: Percent\n"
        'source ps: P = postgres.table("ps")\n' + DEFS + "table t:\n"
        "    from ps\n"
        "    group by pct\n"
        "    select:\n"
        "        pct\n"
        "        c = count()\n"
        "    having pos(pct)\n"
    )
    assert _errors(source) == []


def test_each_use_of_an_argument_reports_at_the_argument_once() -> None:
    source = (
        SHAPES
        + "def twice(x: Int | None) -> Int | None: return x + x\n"
        + "table t:\n    from rows\n    select:\n        id\n"
        + "        d = twice(nope + 1)\n"
    )
    assert _errors(source) == [
        ("PIE-S2102", BODY_LINE + 3, 19, "Unknown field: nope; did you mean `note`?")
    ]


REPEATING_DEFS = (
    "def twice(b: Bool | None) -> Bool | None: return b or b\n"
    "def thrice(b: Bool | None) -> Bool | None: return b and b or not b\n"
    "def either(a: Bool | None, b: Bool | None) -> Bool | None: return a or b or a\n"
    "def dbl(x: Int | None) -> Int | None: return x + x\n"
    "def sum2(x: Int) -> Int | None: return x + x\n"
    "def low(x: Int | None) -> Bool | None: return x < 3 or x < 4\n"
    "def one(b: Bool | None) -> Bool | None: return b\n"
    "def listed(x: Int | None) -> Bool | None: return x in (1, 2) or x in (7)\n"
)
NULL_TEST = "comparison with null is never true"
IS_NULL = f"Invalid operands for operator ==: {NULL_TEST}; write `is None` instead"
ONCE = {
    "where": (
        "    where twice(id == None)\n    select:\n        id\n",
        [("PIE-S2105", 2, 17, IS_NULL)],
    ),
    "three_uses": (
        "    select:\n        id\n        a = thrice(n != None)\n",
        [
            (
                "PIE-S2105",
                4,
                20,
                f"Invalid operands for operator !=: {NULL_TEST}; "
                "write `is not None` instead",
            )
        ],
    ),
    "let": (
        "    let k = twice(nope == 1)\n    select:\n        id\n        a = k\n",
        [("PIE-S2102", 2, 19, "Unknown field: nope; did you mean `note`?")],
    ),
    "order_by": (
        "    select:\n        id\n    order by:\n        dbl(len(substr(text, 0, 2)))\n",
        [
            (
                "PIE-S2104",
                5,
                17,
                "Invalid arguments for function substr: start must be a positive "
                "Int literal and count must be a non-negative Int literal",
            )
        ],
    ),
    "grouped_select": (
        "    group by id\n    select:\n        id\n        a = twice(id == None)\n",
        [
            (
                "PIE-S2319",
                5,
                13,
                "Grouped scalar projection expressions are not supported yet; select the GROUP BY keys and aggregates by name here, then compute or add the column in another query that reads this one with `from` and has no `group by`",
            ),
            ("PIE-S2105", 5, 19, IS_NULL),
        ],
    ),
    "aggregate_argument": (
        "    group by id\n    select:\n        id\n        s = dbl(sum(nope))\n",
        [
            ("PIE-S2102", 5, 21, "Unknown field: nope; did you mean `note`?"),
        ],
    ),
    "unknown_function": (
        "    select:\n        id\n        a = twice(nope(id) == 1)\n",
        [("PIE-S2103", 4, 19, "Unknown function: nope")],
    ),
    "operand_type": (
        "    select:\n        id\n        a = dbl(id + 'x')\n",
        [
            (
                "PIE-S2105",
                4,
                17,
                TEXT_PLUS,
            )
        ],
    ),
    "nested_call": (
        "    select:\n        id\n        a = twice(twice(id == None))\n",
        [("PIE-S2105", 4, 25, IS_NULL)],
    ),
    # Every copy's error still keeps the always-null argument of sum2 from
    # being checked against its not-null parameter: no PIE-S2395.
    "nested_always_null": (
        "    select:\n        id\n        a = sum2(dbl(nope + None))\n",
        [("PIE-S2102", 4, 22, "Unknown field: nope; did you mean `note`?")],
    ),
    "same_text_in_two_arguments": (
        "    select:\n        id\n        a = either(id == None, id == None)\n",
        [("PIE-S2105", 4, 20, IS_NULL), ("PIE-S2105", 4, 32, IS_NULL)],
    ),
    "same_text_in_two_calls": (
        "    select:\n"
        "        id\n"
        "        a = twice(id == None)\n"
        "        c = twice(id == None)\n",
        [("PIE-S2105", 4, 19, IS_NULL), ("PIE-S2105", 5, 19, IS_NULL)],
    ),
    # Two body comparisons that a null argument makes never true are both at
    # the call, and reported once there, also for a call inside an argument.
    "body_at_the_call": (
        "    where low(None) and twice(id == None)\n    select:\n        id\n",
        [
            ("PIE-S2105", 2, 11, f"Invalid operands for operator <: {NULL_TEST}"),
            ("PIE-S2105", 2, 31, IS_NULL),
        ],
    ),
    "body_at_a_call_in_an_argument": (
        "    where one(low(None)) and low(None)\n    select:\n        id\n",
        [
            ("PIE-S2105", 2, 15, f"Invalid operands for operator <: {NULL_TEST}"),
            ("PIE-S2105", 2, 30, f"Invalid operands for operator <: {NULL_TEST}"),
        ],
    ),
    "body_at_the_call_in_satisfying": (
        "    group by id\n"
        "    select:\n"
        "        id\n"
        "        c = count()\n"
        "    having listed(c)\n",
        [
            (
                "PIE-S2327",
                6,
                12,
                "Unsupported having expression form: `in` list",
            )
        ],
    ),
}


@pytest.mark.parametrize(("relation", "expected"), ONCE.values(), ids=ONCE)
def test_an_error_in_a_call_is_reported_once_however_often_it_is_typed(
    relation: str, expected: list[tuple[str, int, int, str]]
) -> None:
    """The expansion types the body at the call and its argument once per use,
    each copy at the argument's own text; the call is written once, so each
    error in it is reported once at its text. Different arguments or calls are
    different text."""
    first = BODY_LINE + REPEATING_DEFS.count("\n")
    source = SHAPES + DEFS + REPEATING_DEFS + "table t:\n    from rows\n" + relation
    assert _errors(source) == [
        (code, first + line, column, message)
        for code, line, column, message in expected
    ]


def test_an_equal_error_outside_a_def_call_is_still_repeated() -> None:
    """Only a repeat inside the text of a def call is dropped: an index that
    names an unknown field twice reports it twice, as without a def, and the
    call in its predicate reports its error once."""
    source = (
        "shape S:\n"
        "    a: Int | None\n"
        "    i = index(missing, missing) when twice(a == None)\n"
        "def twice(b: Bool | None) -> Bool | None: return b or b\n"
    )
    unknown = ("PIE-S2502", 3, 5, "Unknown target field in shape S: missing")
    assert _errors(source) == [
        unknown,
        unknown,
        ("PIE-S2503", 3, 5, "Duplicate target field in index i: missing"),
        ("PIE-S2105", 3, 44, IS_NULL),
    ]


_SELECT = "table t:\n    from rows\n    select:\n        id\n"
_BAD_DEF = "def bad(x: Int) -> {}: return {}\n" + _SELECT + "        a = bad(id)\n"
CHAIN_ONCE = {
    "analysis": (
        _SELECT + "        a = 0 < id < nope < 10\n",
        [("PIE-S2102", 4, 22, "Unknown field: nope; did you mean `note`?")],
    ),
    "argument_of_a_call": (
        _SELECT + "        a = 0 < dbl(nope + 1) < 10\n",
        [("PIE-S2102", 4, 21, "Unknown field: nope; did you mean `note`?")],
    ),
    "def_call_check": (
        _SELECT + "        a = 0 < dbl(1, 2) < 10\n",
        [("PIE-S2395", 4, 17, "Invalid arguments for def dbl: expected 1, got 2")],
    ),
    "constructor_check": (
        _SELECT + "        a = 0 < Float(1, 2) < 10\n",
        [
            (
                "PIE-S2104",
                4,
                17,
                "Invalid arguments for constructor Float: expected 1, got 2",
            )
        ],
    ),
    "any_check": (
        _SELECT
        + "    qualify:\n        False == any(r.id > 0 for r in rows) == True\n",
        [("PIE-S2334", 5, 18, "ANY is not supported in this context")],
    ),
    "admission_check": (
        _SELECT + "        a = False == (id in rows) == True\n",
        [
            (
                "PIE-S2350",
                4,
                23,
                "IN relation reads are available only inside a FROM-based relation "
                "body in EXPLICIT_MODULES projects (schema version 2).",
            )
        ],
    ),
    "having": (
        "table t:\n    from rows\n    group by id\n    select:\n        id\n"
        "        c = count()\n    having 0 < count() < 3\n",
        [
            (
                "PIE-S2308",
                6,
                16,
                "Aggregate count() is not allowed in having clause; use it only as "
                "a direct aliased select projection; `having` reads it by the name its select item gives it in a query with `group by`, such as `having total > 0` after `total = count(x)`",
            )
        ],
    ),
    "def_body": (
        _BAD_DEF.format("Bool | None", "0 < x + nope < 10"),
        [("PIE-S2102", 0, 48, "Unknown field: nope")],
    ),
    "def_body_call": (
        _BAD_DEF.format("Bool | None", "0 < dbl(x, 1) < 10"),
        [("PIE-S2395", 0, 44, "Invalid arguments for def dbl: expected 1, got 2")],
    ),
    # Outside a chain the def check reports such an error at each use of the
    # argument of dbl (an_error_in_a_call_inside_a_body); inside it, once.
    "def_body_call_argument": (
        _BAD_DEF.format("Bool | None", "0 < dbl(x + nope) < 10"),
        [("PIE-S2102", 0, 52, "Unknown field: nope")],
    ),
}


@pytest.mark.parametrize(("tail", "expected"), CHAIN_ONCE.values(), ids=CHAIN_ONCE)
def test_an_error_in_a_chain_operand_is_reported_once(
    tail: str, expected: list[tuple[str, int, int, str]]
) -> None:
    """A comparison chain ``a < b < c`` builds its inner operand ``b`` again
    for its second comparison, a copy of a new occurrence that every check
    reads on its own. ``b`` is written once, so each error in it is reported
    once, by analysis and by each check that refuses a script before it, as
    for text that a def call's expansion repeats."""
    first = BODY_LINE + REPEATING_DEFS.count("\n")
    source = SHAPES + DEFS + REPEATING_DEFS + tail
    assert _errors(source) == [
        (code, first + line, column, message)
        for code, line, column, message in expected
    ]


_ROW = 'shape Row:\n    id: Int\nsource rows: Row = postgres.table("rows")\n'
_BIG = "def big(v: Int) -> Bool: return v > 1\n"
_ARITY = "Invalid arguments for constructor Float: expected 1, got 2"
_MISSING = "Unknown relationship parameter field: row.missing"
CHAIN_ONCE_IN_TEXT_ORDER = {
    "relationship_before_a_chain": (
        _ROW
        + "relationship Broken(row: Row):\n    0 < Float(1, 2) < 10\n"
        + "query q:\n    from rows\n    select ok = 0 < id < 10\n",
        [("PIE-S2104", 5, 9, _ARITY)],
    ),
    "query_before_a_relationship_chain": (
        "relationship First(row: Row):\n    row.id > 0\n"
        + _ROW
        + "query q:\n    from rows\n    select ok = 0 < Float(1, 2) < 10\n"
        + "relationship Later(row: Row):\n    0 < row.id < 10\n",
        [("PIE-S2104", 8, 21, _ARITY)],
    ),
    "relationship_before_a_def_call": (
        _ROW
        + _BIG
        + "relationship Broken(row: Row):\n    0 < row.missing < 10\n"
        + "query q:\n    from rows\n    select ok = big(id)\n",
        [("PIE-S2604", 6, 9, _MISSING)],
    ),
    "relationship_before_a_def_and_its_call": (
        _ROW
        + "relationship Broken(row: Row):\n    0 < row.missing < 10\n"
        + _BIG
        + "query q:\n    from rows\n    where big(id)\n    select id\n",
        [("PIE-S2604", 5, 9, _MISSING)],
    ),
    "type_error_before_a_def_call": (
        _ROW
        + _BIG
        + 'relationship Broken(row: Row):\n    0 < row.id + "a" < 10\n'
        + "query q:\n    from rows\n    select ok = big(id)\n",
        [
            (
                "PIE-S2105",
                6,
                9,
                ANY,
            )
        ],
    ),
}


@pytest.mark.parametrize(
    ("source", "expected"),
    CHAIN_ONCE_IN_TEXT_ORDER.values(),
    ids=CHAIN_ONCE_IN_TEXT_ORDER,
)
def test_an_error_in_a_chain_operand_is_reported_once_whatever_follows_it(
    source: str, expected: list[tuple[str, int, int, str]]
) -> None:
    """A script keeps its relationships apart from its other declarations,
    which interleave with them in the text. The repeated text of a chain
    operand or a def call is placed in text order across them, so an error
    in a chain operand is reported once also when a later declaration of the
    other kind holds a chain or a def call."""
    assert _errors(source) == expected


_AMBIGUOUS_CHAIN_OPERAND = (
    _ROW
    + 'source b: Row = postgres.table("b1")\n'
    + 'source b: Row = postgres.table("b2")\n'
    + "query q:\n    from rows\n"
    + "    let flag = False == any(True for x in b) == True\n"
    + "{lets}    select id\n"
)
_AMBIGUOUS_B = ("PIE-S2604", 8, 25, "Ambiguous ANY input: b")
CHAIN_ONCE_IN_ANY_ORDER = {
    "after_a_later_error": (
        "    let z = 1\n    let z = 2\n",
        [("PIE-S2604", 10, 5, "Duplicate query local name: z"), _AMBIGUOUS_B],
    ),
    "alone": ("", [_AMBIGUOUS_B]),
}


@pytest.mark.parametrize(
    ("lets", "expected"), CHAIN_ONCE_IN_ANY_ORDER.values(), ids=CHAIN_ONCE_IN_ANY_ORDER
)
def test_an_error_in_a_chain_operand_is_reported_once_after_a_later_error(
    lets: str, expected: list[tuple[str, int, int, str]]
) -> None:
    """Analysis reports a later duplicate local name before the ANY input
    error of an earlier chain operand; that error is still reported once."""
    assert _errors(_AMBIGUOUS_CHAIN_OPERAND.format(lets=lets)) == expected


UNKNOWN_ROW = (
    'source u = postgres.table("u")\n'
    "def twice(a: Int | None) -> Int | None: return a + a\n"
    "def same(a: Text | None) -> Bool | None: return a == a\n"
    "table t:\n"
    "    from u\n"
    "    select:\n"
    "        v = {call}\n"
)
NO_SHAPE = ("PIE-S2303", 1, 1, "Source u has no bound shape; row schema is unknown")
UNKNOWN_ROW_ONCE = {
    "unknown_function": ("twice(foo(x))", "PIE-S2103", "Unknown function: foo"),
    "window_without_window": (
        "twice(lag(x))",
        "PIE-S2103",
        "Window function needs a `window` specification: lag (write `lag(...) "
        "window(order by ...)` in a SELECT item)",
    ),
    "arity": (
        "twice(sign(x, x))",
        "PIE-S2104",
        "Invalid arguments for function sign: expected 1, got 2",
    ),
    "substr_bounds": (
        "same(substr(x, 0, 1))",
        "PIE-S2104",
        "Invalid arguments for function substr: start must be a positive Int "
        "literal and count must be a non-negative Int literal",
    ),
}


@pytest.mark.parametrize(
    ("call", "code", "message"), UNKNOWN_ROW_ONCE.values(), ids=UNKNOWN_ROW_ONCE
)
def test_a_check_that_reads_no_argument_type_runs_once_in_a_call_over_an_unknown_row(
    call: str, code: str, message: str
) -> None:
    """A field of a source without a shape is of unknown type, which hides no
    check that reads no argument's type: as written by hand, it is reported
    at the argument, and once, though the body uses the argument twice."""
    column = 13 + call.index("(") + 1
    assert _errors(UNKNOWN_ROW.format(call=call)) == [
        NO_SHAPE,
        (code, 7, column, message),
    ]


def _plus(levels: int, first: str) -> str:
    """``first + 1 + ... + 1``, nesting ``levels`` levels with ``first`` deepest."""
    return " + ".join([first, *["1"] * (levels - 1)])


DEEP_DEF = "def deep(x: Int | None) -> Int | None: return " + _plus(60, "x") + "\n"
UNUSED = "Def bad parameter x is not used in its body; every parameter must be used"
RECURSION_LIMIT = "Semantic analysis recursion limit exceeded while processing source."


@pytest.mark.parametrize(
    ("levels", "extra", "expected"),
    [
        (391, "", []),
        (392, "", [("PIE-S2006", 1, 1, RECURSION_LIMIT)]),
        (
            392,
            "def bad(x: Int | None) -> Int | None: return 1\n",
            [("PIE-S2397", 2, 9, UNUSED)],
        ),
    ],
    ids=["450_levels", "451_levels", "def_error_first"],
)
def test_the_expression_bound_counts_a_call_as_its_expansion(
    levels: int, extra: str, expected: list[tuple[str, int, int, str]]
) -> None:
    """The call sits `levels` deep and its body nests 60 more levels, so the
    written expression stays far below 450 levels while the inlined one, which
    analysis reads, reaches 450 and then 451. A def error stops the check
    before the bound is measured."""
    source = (
        DEEP_DEF
        + extra
        + SHAPES
        + "table t:\n    from rows\n    select:\n"
        + f"        v = {_plus(levels, 'deep(n)')}\n"
    )
    assert _errors(source) == expected


CASCADES = {
    "where": (
        "table t:\n    from rows\n    where f(note)\n    select:\n        id\n",
        [(BODY_LINE + 2, 11)],
    ),
    "three_uses_in_a_let": (
        "table t:\n"
        "    from rows\n"
        "    let v = g(note)\n"
        "    select:\n"
        "        id\n"
        "        w = v\n",
        [(BODY_LINE + 2, 13)],
    ),
    "satisfying_first_use_unsupported": (
        "table t:\n"
        "    from rows\n"
        "    group by note\n"
        "    select:\n"
        "        note\n"
        "        c = count()\n"
        "    having f(note)\n",
        [(BODY_LINE + 6, 12)],
    ),
}


@pytest.mark.parametrize(("relation", "calls"), CASCADES.values(), ids=CASCADES)
def test_a_mismatched_repeated_argument_is_reported_once(
    relation: str, calls: list[tuple[int, int]]
) -> None:
    """Every use of the argument fits nothing after the mismatch, so the
    expansion reports no operator error the user never wrote."""
    source = (
        SHAPES
        + "def f(x: Int | None) -> Bool | None: return x is None or x > 0\n"
        + "def g(x: Int | None) -> Int | None: return x + x * x\n"
        + relation
    )
    errors = [error for error in _errors(source) if error[0] != "PIE-S2327"]
    assert errors == [
        (
            "PIE-S2395",
            line,
            column,
            f"Invalid argument for def {'g' if 'let' in relation else 'f'} at "
            "position 1 (x): expected Int | None, got Text | None",
        )
        for line, column in calls
    ]


NESTED = {
    "operator": (
        "table t:\n    from rows\n    where twice(pos(note))\n    select:\n"
        "        id\n",
        ("pos", "x", 5, "Int", "Text | None"),
    ),
    "builtin": (
        "table t:\n    from rows\n    select:\n        id\n        a = dbl(up(n))\n",
        ("up", "t", 7, "Text", "Int | None"),
    ),
    "identity": (
        "table t:\n    from rows\n    select:\n        id\n        a = dbl(idt(n))\n",
        ("idt", "s", 7, "Text", "Int | None"),
    ),
}


@pytest.mark.parametrize(("relation", "error"), NESTED.values(), ids=NESTED)
def test_a_mismatched_inner_call_in_a_repeated_argument_is_reported_once(
    relation: str, error: tuple[str, str, int, str, str]
) -> None:
    """Each copy of the argument keeps the inner call's parameter too, so
    no copy reports an operator or function error the user never wrote; an
    identity def's argument is not checked again for the call around it."""
    name, parameter, line, expected, got = error
    source = (
        SHAPES
        + DEFS
        + "def twice(b: Bool | None) -> Bool | None: return b and b\n"
        + "def dbl(t: Text | None) -> Text | None: return coalesce(t, t)\n"
        + "def idt(s: Text) -> Text: return s\n"
        + relation
    )
    assert _errors(source) == [
        (
            "PIE-S2395",
            BODY_LINE + line,
            17,
            f"Invalid argument for def {name} at position 1 ({parameter}): "
            f"expected {expected}, got {got}",
        )
    ]


def test_a_window_call_may_be_a_repeated_qualify_argument() -> None:
    """Inlining copies each window frame; its own validation remains intact."""
    source = (
        SHAPES
        + "def twice(x: Int) -> Bool | None: return x <= 2 and x <= 3\n"
        + "query q:\n    from rows\n    select:\n        id\n    qualify:\n"
        + "        twice(row_number() window(\n            order by\n"
        + "                id\n            rows between 1 preceding and current row)\n"
        + "        )\n"
    )
    assert _errors(source) == [
        (
            "PIE-S2104",
            14,
            15,
            "Invalid window frame for function row_number: explicit ROWS frame "
            "is not allowed",
        )
    ]


@pytest.mark.parametrize(
    ("head", "item", "code", "column"),
    [
        (
            "def tw(x: Int | None) -> Int | None: return x + x\n",
            "tw(upper(k) + 1)",
            "PIE-S2105",
            16,
        ),
        (
            "def nn(x: Int) -> Int: return x\n",
            "nn(k)",
            "PIE-S2395",
            13,
        ),
        (
            "def nn(x: Int) -> Int: return x\n",
            "nn(None)",
            "PIE-S2395",
            13,
        ),
    ],
    ids=[
        "argument_error_used_twice",
        "let_argument_mismatch",
        "null_argument_mismatch",
    ],
)
def test_each_item_reports_its_argument_errors_without_comparing_earlier_ones(
    head: str, item: str, code: str, column: int
) -> None:
    """Each item reports its argument's error once, although a body may use
    the argument twice."""
    items = 12
    source = (
        SHAPES
        + head
        + "table t:\n    from rows\n\n    let k = None\n"
        + "    select:\n        id\n"
        + "".join(f"        v{number} = {item}\n" for number in range(items))
    )
    assert [(error[0], error[1], error[2]) for error in _errors(source)] == [
        (code, BODY_LINE + 5 + number, column + len(str(number)))
        for number in range(items)
    ]


def test_concurrent_analyses_check_only_their_own_arguments() -> None:
    """Two programs whose calls share every source position each report only
    the parameters of their own def."""
    relation = "table t:\n    from rows\n    where f(n)\n    select:\n        id\n"
    for name in ("Int", "Text"):
        program = SHAPES + (f"def f(x: {name}) -> Bool: return x is None\n") + relation
        assert _errors(program) == [
            (
                "PIE-S2395",
                BODY_LINE + 1,
                11,
                f"Invalid argument for def f at position 1 (x): expected {name}, "
                "got Int | None",
            )
        ]


@pytest.mark.parametrize(
    ("function", "hint"),
    [
        ("random", ""),
        ("current_timestamp", "; write `now()`, the UTC time when the query runs"),
        ("gen_random_uuid", ""),
    ],
)
def test_no_volatile_function_reaches_a_repeated_argument(
    function: str, hint: str
) -> None:
    """A parameter used twice writes its argument twice in SQL, which keeps
    its meaning because Pietto has no volatile function to pass."""
    source = SHAPES + (
        "def twice(v: Int | None) -> Bool | None: return v > 0 and v < 9\n"
        "table t:\n"
        "    from rows\n"
        f"    where twice({function}())\n"
        "    select:\n"
        "        id\n"
    )
    assert _errors(source) == [
        ("PIE-S2103", BODY_LINE + 1, 17, f"Unknown function: {function}{hint}")
    ]


def test_now_is_one_value_per_statement_so_a_repeated_argument_keeps_it() -> None:
    """`now()` is the statement's snapshot, not a volatile call, so a
    parameter used twice writes it twice with one value."""
    source = SHAPES + (
        "def same(v: Timestamp) -> Bool: return v <= v\n"
        "table t:\n"
        "    from rows\n"
        "    where same(now())\n"
        "    select:\n"
        "        id\n"
    )
    assert _errors(source) == []


def test_scalar_def_does_not_consume_same_named_row_predicate(tmp_path: Path) -> None:
    # A def and a relationship template of one name: a row argument calls the
    # template, any other argument the def.
    sql = _sql(
        tmp_path,
        "shape Row:\n    id: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "def Positive(x: Int) -> Bool | None: return x > 0\n"
        "relationship Positive(row: Row):\n    row.id > 0\n"
        "query q:\n    from rows\n    select:\n"
        "        row_ok = Positive(rows)\n        scalar_ok = Positive(1)\n",
    )
    assert '"rows"."id" > 0 AS "row_ok"' in sql
    assert '1 > 0 AS "scalar_ok"' in sql


@pytest.mark.parametrize("kind", ("semi", "anti"))
def test_hidden_join_binding_does_not_defer_same_named_scalar_function(
    tmp_path: Path, kind: str
) -> None:
    negation = "not " if kind == "anti" else ""
    sql = _sql(
        tmp_path,
        f"""shape Row:
    id: Int
    hidden: Int
source rows: Row = postgres.table("rows")
source others: Row = postgres.table("others")
def Match(x: Int) -> Bool | None: return x > 0
relationship Match(row: Row):
    row.id > 0
query q:
    from rows
    let hidden = others
    where {negation}any(rows.id == hidden.id for hidden in hidden)
    select:
        ok = Match(hidden)
""",
    )
    # The scalar def, not the relationship template, reads the field.
    assert '"hidden" > 0 AS "ok"' in sql
    assert f"WHERE {negation.upper()}EXISTS (" in sql


def test_order_by_scalar_call_is_not_deferred_as_a_row_predicate(
    tmp_path: Path,
) -> None:
    sql = _sql(
        tmp_path,
        """shape Row:
    rows: Int
source rows: Row = postgres.table("rows")
def Key(x: Int) -> Int: return x
relationship Key(row: Row):
    row.rows > 0
query q:
    from rows
    select:
        rows
    order by:
        Key(rows)
""",
    )
    assert sql.endswith('ORDER BY\n    "rows" ASC;\n')


@pytest.mark.parametrize("after", [False, True], ids=["before-call", "after-call"])
@pytest.mark.parametrize(
    ("declaration", "call", "value"),
    [
        ("def Float(x: Int) -> Int: return x\n", "Float(1)", "1"),
        ("def Float() -> Int: return 7\n", "Float()", "7"),
    ],
)
def test_authored_float_function_wins_regardless_of_order_or_arity(
    tmp_path: Path, after: bool, declaration: str, call: str, value: str
) -> None:
    query = (
        "shape Row:\n    id: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query q:\n    from rows\n    select:\n"
        f"        value = {call}\n"
    )
    sql = _sql(tmp_path, query + declaration if after else declaration + query)
    assert f'    {value} AS "value"\n' in sql


def test_shadowed_float_wrong_arity_is_a_user_function_error() -> None:
    source = (
        "def Float(x: Int) -> Int: return x\n"
        'source rows = postgres.table("rows")\n'
        "query q:\n    from rows\n    select:\n"
        "        value = Float(1, 2)\n"
    )
    errors = _errors(source)
    assert [(code, message) for code, _, _, message in errors] == [
        ("PIE-S2395", "Invalid arguments for def Float: expected 1, got 2")
    ]


def test_float_constructor_expansion_preserves_each_argument_obligation_and_target(
    tmp_path: Path,
) -> None:
    sql = _sql(
        tmp_path,
        "def twice(x: Float | None) -> Float | None: return x + x\n"
        "shape Row:\n    count: Int | None\n"
        'source rows: Row = postgres.table("rows")\n'
        "query q:\n    from rows\n    select:\n"
        "        value = twice(Float(count))\n",
    )
    cast = 'CAST("count" AS double precision)'
    assert f'({cast}) + ({cast}) AS "value"' in sql


@pytest.mark.parametrize("kind", ["constraint", "derive"])
def test_float_constructor_does_not_take_an_existing_callable_name(kind: str) -> None:
    errors = _errors(
        f"{kind} Float(x: Int) -> Int:\n    return x\n"
        'source rows = postgres.table("rows")\n'
        "query q:\n    from rows\n    select:\n"
        "        value = Float(1)\n"
    )
    assert errors[-1] == (
        "PIE-S2103",
        7,
        17,
        f"Unknown function: Float; Float is a {kind}, which cannot be called; "
        "write a `def` instead",
    )


def test_float_constructor_keeps_relationship_and_qualified_calls(
    tmp_path: Path,
) -> None:
    sql = _sql(
        tmp_path,
        "shape Row:\n    id: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "relationship Float(row: Row):\n    row.id > 0\n"
        "query q:\n    from rows\n    select:\n"
        "        value = Float(rows)\n",
    )
    assert '"rows"."id" > 0 AS "value"' in sql
    assert _errors(
        'source rows = postgres.table("rows")\n'
        "query q:\n    from rows\n    select:\n"
        "        value = other.Float(1)\n"
    ) == [
        ("PIE-S2303", 1, 1, "Source rows has no bound shape; row schema is unknown"),
        ("PIE-S2103", 5, 17, "Unknown function: other.Float"),
    ]


_CONCAT_ROWS = (
    "shape Row:\n    id: Int\n    a: Text\n    b: Text\n"
    'source rows: Row = postgres.table("rows")\n'
)


@pytest.mark.parametrize("after", [False, True], ids=["before-call", "after-call"])
def test_authored_concat_function_wins_regardless_of_order_or_arity(
    tmp_path: Path, after: bool
) -> None:
    declaration = "def concat(x: Text) -> Int: return len(x)\n"
    query = "query q:\n    from rows\n    select:\n        v = concat(a)\n"
    sql = _sql(
        tmp_path, _CONCAT_ROWS + (query + declaration if after else declaration + query)
    )
    assert 'CAST(length("a") AS bigint) AS "v"' in sql


def test_shadowed_concat_wrong_arity_is_a_user_function_error() -> None:
    source = (
        _CONCAT_ROWS
        + 'def concat(x: Text, y: Text) -> Text: return lower(x) if y == "" else y\n'
        "query q:\n    from rows\n    select:\n        v = concat(a, b, a)\n"
    )
    assert _errors(source) == [
        ("PIE-S2395", 10, 13, "Invalid arguments for def concat: expected 2, got 3")
    ]


@pytest.mark.parametrize(
    ("kind", "declaration"),
    [
        (
            "constraint",
            "constraint concat(x: Text, y: Text) -> Bool:\n    return x == y\n",
        ),
        ("derive", "derive concat(x: Text, y: Text) -> Text:\n    return x\n"),
    ],
)
def test_concat_does_not_take_an_existing_callable_name(
    kind: str, declaration: str
) -> None:
    # Each call is the 0.1.7 unknown function, its rows unread, and another
    # spelling keeps the 0.1.7 hint in such a file.
    source = (
        _CONCAT_ROWS + declaration + "query q:\n    from rows\n    select:\n"
        "        v = concat(a, b) + 1\n"
        "        w = not concat(rows, 1)\n"
        "        u = Concat(a, b)\n"
    )
    uncallable = (
        f"Unknown function: concat; concat is a {kind}, which cannot be called; "
        "write a `def` instead"
    )
    assert _errors(source) == [
        ("PIE-S2103", 11, 13, uncallable),
        ("PIE-S2103", 12, 17, uncallable),
        (
            "PIE-S2103",
            13,
            13,
            "Unknown function: Concat; string concatenation is not supported yet",
        ),
    ]


def test_concat_relationship_template_keeps_its_meaning(tmp_path: Path) -> None:
    relationship = "relationship concat(row: Row):\n    row.id > 0\n"
    query = (
        "query q:\n    from rows\n    where concat(rows)\n    select:\n        v = a\n"
    )
    assert _sql(tmp_path, _CONCAT_ROWS + relationship + query).endswith(
        'WHERE "rows"."id" > 0;\n'
    )
    # Where no relationship call binds it, the name is the 0.1.7 unknown
    # function, also in a def body.
    unknown = "Unknown function: concat; string concatenation is not supported yet"
    assert _errors(
        _CONCAT_ROWS + relationship + query + "    order by:\n        concat(a, b)\n"
    ) == [("PIE-S2103", 14, 9, unknown)]
    assert _errors(
        _CONCAT_ROWS
        + relationship
        + "def wrap(x: Text) -> Text: return concat(x, x)\n"
        + query
        + "        w = wrap(a)\n"
    ) == [("PIE-S2103", 8, 35, unknown)]


@pytest.mark.parametrize(
    "name", ["median", "quantile", "variance", "pvariance", "pstdev"]
)
def test_a_median_or_quantile_callable_keeps_or_yields_its_meaning(
    tmp_path: Path, name: str
) -> None:
    rows = 'shape Row:\n    id: Int\n    a: Int\nsource rows: Row = postgres.table("rows")\n'
    # A relationship template of the name keeps its meaning where it binds.
    sql = _sql(
        tmp_path,
        rows
        + f"relationship {name}(row: Row):\n    row.id > 0\n"
        + f"query q:\n    from rows\n    where {name}(rows)\n    select:\n"
        + f"        v = a\n        b = {name}(rows)\n",
    )
    assert '"rows"."id" > 0 AS "b"' in sql and sql.endswith('WHERE "rows"."id" > 0;\n')
    # A constraint or derive of the name cannot be called, so a call of the
    # name, PIE-S2103 before, is now the aggregate.
    call = f"{name}(a, 0.5)" if name == "quantile" else f"{name}(a)"
    for declaration in (
        f"constraint {name}(x: Int) -> Bool:\n    return x > 0\n",
        f"derive {name}(x: Int) -> Int:\n    return x\n",
    ):
        assert (
            _errors(
                rows
                + declaration
                + f"query q:\n    from rows\n    select:\n        m = {call}\n"
            )
            == []
        )


@pytest.mark.parametrize(
    ("body", "where"),
    [
        (
            "    let o = rows\n    inner join o on o.id == rows.id and now(o)\n",
            'ON ("o"."id" = "rows"."id") AND ("o"."id" > 0);\n',
        ),
        ("    let ok = now(rows)\n    where ok\n", 'WHERE "rows"."id" > 0;\n'),
    ],
    ids=["join", "let"],
)
def test_now_relationship_template_keeps_its_meaning(
    tmp_path: Path, body: str, where: str
) -> None:
    # The builtin `now()` takes no argument, so `now(o)` stays the call of
    # the file's own relationship template, also where `now()` is refused.
    sql = _sql(
        tmp_path,
        _CONCAT_ROWS
        + "relationship now(row: Row):\n    row.id > 0\n"
        + "query q:\n    from rows\n"
        + body
        + "    select:\n        v = rows.a\n",
    )
    assert sql.endswith(where)


@pytest.mark.parametrize(
    "declaration",
    [
        'def concat(x: Text, y: Text) -> Text: return lower(x) if y == "" else y\n',
        "constraint concat(x: Text, y: Text) -> Bool:\n    return x == y\n",
        "derive concat(x: Text, y: Text) -> Text:\n    return x\n",
        "relationship concat(row: Row):\n    row.id > 0\n",
    ],
    ids=["def", "constraint", "derive", "relationship"],
)
def test_text_plus_keeps_the_0_1_7_hint_where_concat_names_a_callable(
    declaration: str,
) -> None:
    # There `concat(...)` names the file's own callable, so `+` of a Text
    # points to it beside no operand.
    first = (_CONCAT_ROWS + declaration).count("\n") + 4
    unjoined = (
        "Invalid operands for operator +: expected numeric operands; "
        "string concatenation is not supported yet"
    )
    assert _errors(
        _CONCAT_ROWS + declaration + "query q:\n    from rows\n    select:\n"
        "        v = a + b\n        w = id + a\n        x = a + None\n"
        "        y = a + True\n"
    ) == [("PIE-S2105", first + index, 13, unjoined) for index in range(4)]


def test_float_constructor_leaves_a_window_or_table_function_call() -> None:
    # A window call named Float stays a call, while its argument is the cast.
    assert _errors(
        "shape Row:\n    id: Int\n"
        'source rows: Row = postgres.table("rows")\n'
        "query q:\n    from rows\n    select:\n"
        "        w = Float(Float(id)) window(order by id)\n"
        "        v = Float(id)\n"
    ) == [("PIE-S2103", 7, 13, "Unknown function: Float")]


_ROWS = 'shape Row:\n    id: Int\nsource rows: Row = postgres.table("rows")\n'
_ANY = "any(True for x in rows)"
_ANY_V1 = (
    "any(...): a schema_version = 1 project has no any(...) in the current "
    "syntax; set schema_version = 2 to check it."
)
_MODES = ("single", "emit-sql", "v1", "v2")
# Each source names the window's or table function's own call `{f}`; per
# mode, the diagnostics as (code, line, column, end line, end column,
# message), where `{f}` in a message is that name.
_Found = list[tuple[str, int, int, int, int, str]]
_OWN_CALLS: dict[str, tuple[str, dict[str, _Found]]] = {
    "select": (
        "    select:\n        id\n        w = {f}(id) window(order by id)\n",
        dict.fromkeys(_MODES, [("PIE-S2103", 8, 13, 8, 22, "Unknown function: {f}")]),
    ),
    "select_two_arguments": (
        "    select:\n        id\n        w = {f}(id, id) window(order by id)\n",
        dict.fromkeys(_MODES, [("PIE-S2103", 8, 13, 8, 26, "Unknown function: {f}")]),
    ),
    "select_named_window": (
        "    let ordered = window(order by id)\n"
        "    select:\n        id\n        w = {f}(id) window ordered(partition by id)\n",
        dict.fromkeys(_MODES, [("PIE-S2103", 9, 13, 9, 22, "Unknown function: {f}")]),
    ),
    "select_float_argument": (
        "    select:\n        id\n        w = {f}(Float(id)) window(order by id)\n",
        dict.fromkeys(_MODES, [("PIE-S2103", 8, 13, 8, 29, "Unknown function: {f}")]),
    ),
    "select_any_argument": (
        f"    select:\n        id\n        w = {{f}}({_ANY}) window(order by id)\n",
        {
            **dict.fromkeys(
                _MODES, [("PIE-S2103", 8, 13, 8, 43, "Unknown function: {f}")]
            ),
            "v1": [
                ("PIE-S2334", 8, 19, 8, 42, _ANY_V1),
                ("PIE-S2103", 8, 13, 8, 43, "Unknown function: {f}"),
            ],
        },
    ),
    "qualify": (
        "    select id\n    qualify {f}(id) window(order by id) > 0\n",
        dict.fromkeys(
            _MODES,
            [("PIE-S2103", 7, 13, 7, 22, "Unknown function: {f}")],
        ),
    ),
    "qualify_comparison_chain": (
        "    select id\n    qualify 0 < {f}(id) window(order by id) < 10\n",
        dict.fromkeys(
            _MODES,
            [("PIE-S2103", 7, 17, 7, 26, "Unknown function: {f}")],
        ),
    ),
    "qualify_any_argument": (
        f"    select id\n    qualify {{f}}({_ANY}) window(order by id) > 0\n",
        {
            **dict.fromkeys(
                _MODES,
                [("PIE-S2334", 7, 19, 7, 42, "ANY is not supported in this context")],
            ),
            "v1": [
                ("PIE-S2334", 7, 19, 7, 42, _ANY_V1),
                ("PIE-S2103", 7, 13, 7, 43, "Unknown function: {f}"),
            ],
        },
    ),
    "table_function": (
        "",
        {
            **dict.fromkeys(
                _MODES,
                [
                    (
                        "PIE-S2352",
                        5,
                        5,
                        5,
                        23,
                        "Table-function FROM inputs are available only in "
                        "EXPLICIT_MODULES projects (schema version 2).",
                    )
                ],
            ),
            "v2": [
                (
                    "PIE-S2373",
                    5,
                    10,
                    5,
                    15,
                    "Only generate_series(Int, Int, Int) is an admitted table function.",
                ),
            ],
        },
    ),
}


@pytest.mark.parametrize("name", ["Float", "other"])
@pytest.mark.parametrize("mode", _MODES)
@pytest.mark.parametrize("case", list(_OWN_CALLS))
def test_float_as_a_window_or_table_function_is_an_unknown_function(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    case: str,
    mode: str,
    name: str,
) -> None:
    """``Float`` as a window's or a table function's own call reports what
    an unknown name of its length (``other``) does, in each mode."""

    import pietto.cli as cli

    body, expected = _OWN_CALLS[case]
    source = _ROWS + (
        "query q:\n    from rows\n" + body
        if body
        else "query q:\n    from {f}(1) as n\n    select n\n"
    )
    source = source.replace("{f}", name)
    if mode in ("single", "emit-sql"):
        path = tmp_path / "m.pietto"
        path.write_text(source, encoding="utf-8")
        command = ["check", "--format", "json", str(path)]
        if mode == "emit-sql":
            command[:1] = ["emit-sql", "--dialect", "postgres"]
    else:
        (tmp_path / "pietto.toml").write_text(
            f'schema_version = {mode[1]}\n\n[sources]\ninclude = ["*.pietto"]\n',
            encoding="utf-8",
        )
        (tmp_path / "main.pietto").write_text(source, encoding="utf-8")
        command = ["check", "--project", str(tmp_path), "--format", "json"]
    found = [
        (code, line, column, end_line, end_column, message.replace("{f}", name))
        for code, line, column, end_line, end_column, message in expected[mode]
    ]
    assert cli.main(command) == (1 if found else 0)
    diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
    assert [
        (
            item["code"],
            item["location"]["line"],
            item["location"]["column"],
            item["location"]["end_line"],
            item["location"]["end_column"],
            item["message"],
        )
        for item in diagnostics
    ] == found
