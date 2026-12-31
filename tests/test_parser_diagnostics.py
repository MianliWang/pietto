from __future__ import annotations

import re
import sys
from pathlib import Path
from typing import Any

import pytest

import pietto.parser_api as parser_api
from pietto.parser_api import parse_source


def test_malformed_type_reports_generic_syntax_error() -> None:
    result = parse_source("type = Int\n")

    assert _has_code(result, "PIE-P1000")


def test_parser_diagnostic_uses_canonical_code_format() -> None:
    result = parse_source("type = Int\n")

    assert result.diagnostics[0].code == "PIE-P1000"


def test_brace_block_reports_unsupported_brace_diagnostic() -> None:
    result = parse_source("type Age = Int {\n    ensure self >= 0\n}\n")

    assert _has_code(result, "PIE-P1005")


def test_tab_indentation_reports_tab_diagnostic() -> None:
    result = parse_source("type Age = Int:\n\tensure self >= 0\n")

    assert _has_code(result, "PIE-P1004")


def test_inconsistent_dedent_reports_indentation_diagnostic() -> None:
    result = parse_source(
        "type Age = Int:\n    ensure self >= 0\n  ensure self <= 130\n"
    )

    assert _has_code(result, "PIE-P1003")


def test_case_expression_is_not_supported_yet() -> None:
    result = parse_source("type Age = Int ensure case self\n")

    assert _has_code(result, "PIE-P1000")


def test_assignment_is_not_a_general_expression() -> None:
    result = parse_source("type Age = Int ensure self = 1\n")

    assert _has_code(result, "PIE-P1000")


def test_invalid_string_escape_returns_diagnostic() -> None:
    result = parse_source(r'type Pattern = Text(default = "\x")' "\n")

    assert _has_code(result, "PIE-P1000")
    assert "escape" in result.diagnostics[0].message.lower()


@pytest.mark.parametrize("ending", ["\n", "\r\n", "\r"], ids=["lf", "crlf", "cr"])
@pytest.mark.parametrize("quote", ['"', "'"])
def test_a_backslash_cannot_join_two_lines_of_a_literal(ending, quote) -> None:
    source = f"title: Text = {quote}é\\{ending}b{quote}{ending}"
    found = parse_source(source).diagnostics
    message = (
        "Unterminated string literal; close it with a matching quote on the same line."
    )
    assert [(d.code, d.location.line, d.location.column, d.message) for d in found] == [
        ("PIE-P1000", 1, 15, message),
        ("PIE-P1000", 2, 2, message),
    ]
    valid = f"title: Text = {quote}é\\n\\r\\t\\\\{quote}{ending}"
    assert not parse_source(valid).diagnostics


def test_string_escape_diagnostics_quote_controls_at_the_backslash() -> None:
    for value, display in (("\t", r"\t"), ("\x1b", r"\x1b"), ("\u202e", r"\u202e")):
        (error,) = parse_source(f'title: Text = "é\\{value}"\n').diagnostics
        assert (error.code, error.location.line, error.location.column) == (
            "PIE-P1000",
            1,
            17,
        )
        assert error.message == f'Unsupported string escape "\\{display}".'


def test_overly_long_integer_literal_returns_diagnostic() -> None:
    result = parse_source(
        "type Huge = Int(max = " + "9" * 5000 + ")\n",
        path="huge-integer.pietto",
    )

    assert len(result.diagnostics) == 1
    diagnostic = result.diagnostics[0]
    assert diagnostic.code == "PIE-P1000"
    assert diagnostic.location.path == "huge-integer.pietto"
    assert "maximum supported length" in diagnostic.message


def test_overly_long_decimal_literal_returns_diagnostic() -> None:
    result = parse_source(
        "type Huge = Float(max = " + "9" * 2500 + "." + "9" * 2500 + ")\n"
    )

    assert len(result.diagnostics) == 1
    assert result.diagnostics[0].code == "PIE-P1000"
    assert "maximum supported length" in result.diagnostics[0].message


def test_non_finite_decimal_literal_returns_diagnostic() -> None:
    result = parse_source("type Huge = Float(max = " + "9" * 1000 + ".0)\n")

    assert len(result.diagnostics) == 1
    assert result.diagnostics[0].code == "PIE-P1000"
    assert "finite" in result.diagnostics[0].message


def test_deep_unary_expression_returns_parser_diagnostic() -> None:
    result = parse_source(
        "derive deep() -> Int:\n    return " + "+" * 1500 + "1\n",
        path="deep-unary.pietto",
    )

    assert len(result.diagnostics) == 1
    diagnostic = result.diagnostics[0]
    assert diagnostic.code == "PIE-P1000"
    assert diagnostic.location.path == "deep-unary.pietto"
    assert "recursion limit" in diagnostic.message


def test_empty_enum_reports_syntax_error() -> None:
    result = parse_source("enum Status:\n")

    assert _has_code(result, "PIE-P1000")


def test_missing_indentation_after_colon_reports_syntax_error() -> None:
    result = parse_source("enum Status:\ndraft\n")

    assert _has_code(result, "PIE-P1000")


@pytest.mark.parametrize(
    ("source", "line"),
    [
        ("mode checked\nmode strict\n", 2),
        ("encoding utf8\nmode checked\n", 2),
        # Only a header line is read as one: these lines start with a name.
        ("mode fast\n", 1),
        ("dialect mode\n", 1),
        ("Mode loose\n", 1),
        ("pietto 1 2\n", 1),
    ],
)
def test_a_line_that_only_looks_like_a_header_line_is_a_syntax_error(
    source: str, line: int
) -> None:
    result = parse_source(source)

    word = source.splitlines()[line - 1].split()[0]
    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in result.diagnostics
    ] == [
        (
            "PIE-P1000",
            line,
            1,
            f"Unexpected '{word}'; expected a declaration, end of file or end of line.",
        )
    ]


@pytest.mark.parametrize(
    ("source", "lines"),
    [
        ("foo\nfoo\nfoo\n", [1, 2, 3]),
        ("\nfoo\nshape A:\n    id: Int\nbaz\n", [2, 5]),
        ("foo bar\nqux x\nshape A:\n    id: Int\n", [1]),
        ("mode fast\npietto x\nshape A:\n    id: Int\n", [1]),
        ("mode\ndialect postgres\nshape A:\n    id: Int\n", [1, 2]),
    ],
)
def test_recovery_from_an_error_before_the_first_declaration(
    source: str, lines: list[int]
) -> None:
    assert [item.location.line for item in parse_source(source).diagnostics] == lines


# An indentation or brace error is the cause: its declaration gets no parser
# error beside it.
_LINE_END_CASES = {
    "tab": (
        "type Age = Int:\n    ensure self >= 0\n\tensure self < 9\n",
        [("PIE-P1004", 3, 1), ("PIE-P1003", 3, 2)],
    ),
    "dedent": (
        "type Age = Int:\n    ensure self >= 0\n  ensure self <= 130\n",
        [("PIE-P1003", 3, 3)],
    ),
    "brace": (
        "type A = Int\n\ntype Age = Int {\n",
        [("PIE-P1005", 3, 16)],
    ),
    "escape": (
        'type A = Int\ntype P = Text(default = "a\\q")\n',
        [("PIE-P1000", 2, 27)],
    ),
}


@pytest.mark.parametrize("ending", ["\n", "\r\n", "\r"], ids=["lf", "crlf", "cr"])
@pytest.mark.parametrize("case", sorted(_LINE_END_CASES))
def test_lf_crlf_and_lone_cr_each_end_one_line_in_diagnostics(
    case: str, ending: str
) -> None:
    source, expected = _LINE_END_CASES[case]
    result = parse_source(source.replace("\n", ending))

    assert [
        (item.code, item.location.line, item.location.column)
        for item in result.diagnostics
    ] == expected


def test_mixed_line_ends_each_end_one_line_in_diagnostics() -> None:
    result = parse_source(
        "type A = Int\r\r\n\rtype Age = Int:\n"
        "    ensure self >= 0\r\tensure self < 9\r\n"
    )

    assert [
        (item.code, item.location.line, item.location.column)
        for item in result.diagnostics
    ] == [("PIE-P1004", 6, 1), ("PIE-P1003", 6, 2)]


@pytest.mark.parametrize("ending", ["\n", "\r\n", "\r"], ids=["lf", "crlf", "cr"])
def test_a_syntax_error_at_a_line_end_reads_the_same_for_every_ending(
    ending: str,
) -> None:
    result = parse_source(f"type A = Int{ending}{ending}type B ={ending}")

    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in result.diagnostics
    ] == [("PIE-P1000", 3, 9, "Unexpected end of line.")]


def _has_code(result: Any, code: str) -> bool:
    return any(diagnostic.code == code for diagnostic in result.diagnostics)


_ORDER = (
    "a relation body lists from, joins, let, where, group by, select, having, "
    "qualify, order by and limit in that order."
)
_SHAPE = 'shape R:\n    a: Int\nsource r: R = postgres.table("r")\n'
_SUBQUERY = (
    "A subquery is not written in parentheses: declare it as a relation let "
    "`let x:` at the start of the body and read it with `in x`, `exists x` or "
    "`scalar x.c` (EXPLICIT_MODULES projects). A test that also reads the outer row is "
    "`any(u.id == o.id for u in users)`, in a single file too."
)
_QUALIFY_BLOCK = "Write the `qualify:` condition in an indented block on the next line."
_GROUP_BY = (
    "`group by` lists names: select the value under a name in one query, then "
    "group by that name in another that reads it with `from`."
)
_SUBTOTALS = (
    "Subtotals are items of `group by` in lower case that hold names: `rollup(a, b)`, "
    "`cube(a, b)` or `grouping sets((a, b), (a), ())`."
)
_FROM = (
    "A FROM reads a named relation: declare a subquery as a relation let `let x:` "
    "at the start of the body and write `from x`."
)


_COLLECT = "A Collect read is a whole select item: `name = collect relation`."
_TESTED = (
    "The test of a generator is an `if` behind its source, as in "
    "`sum(o.m for o in group if o.b)`."
)
_COMPARE = (
    "Compare with `==`; `=` only names a select output, a let binding or a type "
    "argument."
)
_CHANGE = "expected 'create', 'alter', 'drop', 'insert', 'update' or 'delete'."
_NOT_NULL = "Write 'T' instead of 'T not null'; a bare type is never None."
_ITEMS = (
    "Names come from a file of the project, each with its kind: "
    '`from "file.pietto" import (source name)`.'
)
_LINE_BREAK = "A line break ends the clause unless it is inside parentheses."


def _query(body: str) -> str:
    return _SHAPE + "query q:\n    from r\n" + body


_ROWS_MODERN = (
    'shape R:\n    a: Int\nsource r: R = postgres.table("r")\nquery q:\n    from r\n'
)


PRESENTATION_CASES = {
    "not_a_signature_or_an_alias": (
        "table nested: (with x as y)\n"
        "query q:\n    from r\n    inner join c orders on .id\n    select x\n",
        [
            (1, 15, "Unexpected '('; expected end of line."),
            (4, 18, "Unexpected 'orders'."),
        ],
    ),
    "entry_signatures": (
        "query q():\n    from r\n    select id\n"
        "table t(id: Int):\n    from r\n    select id\n"
        "query filtered(\n    low: Int\n    high: Int\n):\n    from r\n    select id\n",
        [
            (
                1,
                9,
                "Unexpected ')'; expected a name. Omit the parentheses for a query "
                "without parameters, as in `query name:`.",
            ),
            (
                4,
                8,
                "Unexpected '('; expected ':'. Only an entry query can declare "
                "parameters. Write `table name:` for a table.",
            ),
            (9, 5, "Missing ',' before 'high'."),
        ],
    ),
    "input_aliases": (
        "query q:\n    from users as u\n    select id\n"
        "query q2:\n    from users\n    left join orders as o on users.id == o.user_id\n    select id\n"
        "query q3:\n    from users\n    inner join orders o on users.id == o.user_id\n    select id\n"
        "query source_name as output:\n    from users\n    select id\n"
        "query repeated:\n    from r as r\n    select id\n",
        [
            (2, 16, "Unexpected 'as'. First `let u = users`, then `from u`."),
            (
                6,
                22,
                "Unexpected 'as'. First `let o = orders`, then `left join o on ...`.",
            ),
            (
                10,
                23,
                "Unexpected 'o'. First `let o = orders`, then `inner join o on ...`.",
            ),
            (12, 19, "Unexpected 'as'; expected ':'."),
            (16, 12, "Unexpected 'as'. Use `from r` directly."),
        ],
    ),
    # SQL's LATERAL and ONLY name no relation, but a relation can have such a name.
    "lateral_and_only_are_no_relation": (
        "query q:\n    from r\n    left join lateral orders on True\n    select id\n"
        "query q2:\n    from r\n    inner join ONLY orders on True\n    select id\n"
        "query q3:\n    from r\n    inner join lateral as o on True\n    select id\n",
        [
            (3, 23, "Unexpected 'orders'."),
            (7, 21, "Unexpected 'orders'."),
            (
                11,
                24,
                "Unexpected 'as'. First `let o = lateral`, then `inner join o on ...`.",
            ),
        ],
    ),
    # Build-time messages come in source order, also within one clause.
    "trailing_comma_before_the_block_after_it": (
        _query("    select id,\n        amount\n"),
        [
            (
                6,
                14,
                "A trailing comma does not continue a list on the next line; "
                "remove the comma.",
            )
        ],
    ),
    "window_call_before_its_window_use": (
        _query('    select:\n        n = lag("\\q") window(order by a)\n'),
        [(7, 18, 'Unsupported string escape "\\q".')],
    ),
    "type_before_its_ensure": (
        'type T = Text(max = "\\q") ensure self == "\\z"\n',
        [(1, 22, 'Unsupported string escape "\\q".')],
    ),
    "condition_line_before_the_lines_after_it": (
        _query('    where:\n        "\\q" == a\n        and b\n    select a\n'),
        [(7, 10, 'Unsupported string escape "\\q".')],
    ),
    "header_line_item_before_its_trailing_comma": (
        _query('    select x = "\\q",\n'),
        [(6, 17, 'Unsupported string escape "\\q".')],
    ),
    "block_line_item_before_its_trailing_comma": (
        _query('    select:\n        x = "\\q",\n'),
        [(7, 14, 'Unsupported string escape "\\q".')],
    ),
    "number_before_its_trailing_comma": (
        _query("    select x = 1" + "0" * 5000 + ",\n"),
        [
            (
                6,
                16,
                "Numeric literal exceeds the maximum supported length of 4096 "
                "characters.",
            )
        ],
    ),
    "ordinal_group_by_before_its_trailing_comma": (
        _query("    group by 1,\n    select a\n"),
        [(6, 14, "Ordinal GROUP BY expressions are not supported.")],
    ),
    # Whitespace the lexer does not know is the cause in a line's indentation.
    "form_feed_in_indentation": (
        _query("\x0c    select a\n"),
        [(6, 1, "Unexpected character U+000C in indentation; indent with spaces.")],
    ),
    "no_break_space_in_indentation": (
        _query("\u00a0   select a\n"),
        [(6, 1, "Unexpected character U+00A0 in indentation; indent with spaces.")],
    ),
    "stray_character_starts_its_own_declaration": (
        "shape A:\n    id Int\n$\nshape B:\n    id: Int\n",
        [
            (2, 8, "Missing ':' before 'Int'."),
            (
                3,
                1,
                "Unexpected '$'; expected a declaration, end of file or end of line.",
            ),
        ],
    ),
    # Build-time messages appear only without parser errors, first in the file.
    "only_the_first_build_message": (
        'type T = Text(max = "\\q")\nenum A: a, b,\nenum B: c, d,\n',
        [(1, 22, 'Unsupported string escape "\\q".')],
    ),
    # An unexpected top-level line still ends the parse: the later lines,
    # a broken one and a constant, report nothing.
    "top_level_let_constant": (
        "d: Int = 4\nlet a = 1\nquery q\nfoo bar\n",
        [
            (
                2,
                1,
                "Unexpected 'let'; expected a declaration, end of file or end of "
                "line. Write a top-level constant as `name: Type = literal`, "
                "without `let`.",
            ),
        ],
    ),
    "top_level_const_constant": (
        "const b: Int = 2\nd: Int = 4\n",
        [
            (
                1,
                1,
                "Unexpected 'const'; expected a declaration, end of file or end of "
                "line. Write a top-level constant as `name: Type = literal`, "
                "without `const`.",
            ),
        ],
    ),
    "top_level_untyped_constant": (
        "c = 3\nd: Int = 4\n",
        [
            (
                1,
                1,
                "Unexpected 'c'; expected a declaration, end of file or end of "
                "line. A top-level constant names its type: `name: Type = literal`.",
            ),
        ],
    ),
    # Only a line `name: ... = ...` is a constant; a name line without `=`
    # stays an unexpected name, which ends the parse as before.
    "top_level_name_line_without_value": (
        "cutoff: Date\nfoo bar\nquery q:\n",
        [
            (
                1,
                1,
                "Unexpected 'cutoff'; expected a declaration, end of file or end "
                "of line.",
            ),
        ],
    ),
    "build_messages_wait_for_parser_errors": (
        "enum A a, b,\ntype T = = Int\n",
        [(2, 10, "Unexpected '='.")],
    ),
    "clause_after_select": (
        _query("    select:\n        a\n    where a > 1\n"),
        [(8, 5, "Clause `where` is out of order or repeated; " + _ORDER)],
    ),
    "repeated_clause": (
        _query("    where a > 1\n    where a < 9\n    select a\n"),
        [(7, 5, "Clause `where` is out of order or repeated; " + _ORDER)],
    ),
    # Lets and WHEREs may precede a JOIN in any order; after the last JOIN
    # only lets and then one WHERE, which a `let:` block may not follow.
    "let_after_the_where_of_a_body_without_joins": (
        _ROWS_MODERN + "    where a > 1\n    let b = a\n    select a\n",
        [(7, 5, "Clause `let` is out of order or repeated; " + _ORDER)],
    ),
    "second_where_after_the_last_join": (
        _ROWS_MODERN + "    let s = r\n    inner join s on r.a == s.a\n"
        "    where r.a > 1\n    where r.a < 9\n    select r.a\n",
        [(9, 5, "Clause `where` is out of order or repeated; " + _ORDER)],
    ),
    "let_block_after_a_where": (
        _ROWS_MODERN + "    where any(r.a == x.a for x in r)\n"
        "    let:\n        b = 1\n    select r.a\n",
        [(7, 5, "Clause `let` is out of order or repeated; " + _ORDER)],
    ),
    "unknown_clause_with_hint": (
        _query("    select a\n    with t\n"),
        [
            (
                7,
                5,
                "Unknown clause 'with'; "
                + _ORDER
                + " Write a relation let `let x:` at the start of the body instead "
                "of WITH.",
            )
        ],
    ),
    # `having` follows `select`; written before it, it is out of order.
    "having_before_select": (
        _query("    having a > 1\n    select a\n"),
        [(6, 5, "Clause `having` is out of order or repeated; " + _ORDER)],
    ),
    "missing_select_located_after_the_last_clause": (
        _query("    where a > 1\n\n"),
        [(6, 16, "Missing `select:` clause; " + _ORDER)],
    ),
    "header_line_then_block": (
        _query("    select a\n        b\n"),
        [
            (
                7,
                9,
                "For an indented list, end the header with ':' and put every item in the block.",
            )
        ],
    ),
    "unexpected_indentation": (
        "    type T = Int\n",
        [(1, 5, "Unexpected indentation.")],
    ),
    "expected_block": (
        "enum Status:\ndraft\n",
        [(2, 1, "Expected an indented block after ':'.")],
    ),
    # The clauses of a relation body without its indentation are not out of their order.
    "expected_relation_block": (
        "table t:\nquery q:\n    let x:\n        from r\n        select a\n"
        "    from x\n    select a\n"
        "query q2:\n    let x:\n    from r\n    select a\n    from x\n    select a\n"
        "query q3:\nfrom r\n",
        [
            (2, 1, "Expected an indented block after ':'."),
            (10, 5, "Expected an indented block after ':'."),
            (15, 1, "Expected an indented block after ':'."),
        ],
    ),
    # The parser goes on at a word inside a line that broke off, as at `table` or `import`. The
    # declaration behind the line shows its own first error, or none.
    "a_line_that_breaks_off": (
        'source a: R == postgres.table("a")\n'
        'source b: R as postgres.table("b")\n'
        "query q:\n    from r\n    where a = 1\n    select a\n"
        'from "b.pietto" import r\n'
        "shape S:\n    a: Int\n"
        "import a.b\n"
        "import c.d\n"
        "query q2:\n    from r\n    select a\n",
        [
            (1, 13, "Unexpected '=='; expected 'is' or '='."),
            (2, 13, "Missing 'is' or '=' before 'as'."),
            (5, 13, "Unexpected '='; expected end of line. " + _COMPARE),
            (7, 24, "Unexpected 'r'."),
            (10, 8, "Unexpected 'a'; expected a string. " + _ITEMS),
            (11, 8, "Unexpected 'c'; expected a string. " + _ITEMS),
        ],
    ),
    # Two of them in a row, and lines that end before their value or name.
    "lines_that_break_off_before_a_right_one": (
        'from "b.pietto" import r\n'
        'from "b.pietto" import s\n'
        "query q:\n    from r\n    select a\n"
        "source a: R =\n"
        'source b: R = postgres.table("b")\n'
        'from "b.pietto" import source\n'
        "def f(x: Int) -> Int: return x + 1\n"
        "cutoff: Int =\n"
        "query q2:\n    from r\n    select a\n"
        "type T = Int\n",
        [
            (1, 24, "Unexpected 'r'."),
            (6, 14, "Unexpected end of line; expected an expression. " + _LINE_BREAK),
            (8, 30, "Unexpected end of line; expected a name."),
            (10, 14, "Unexpected end of line; expected an expression. " + _LINE_BREAK),
        ],
    ),
    "missing_colon": (
        "query q\n    from r\n    select a\n",
        [(1, 8, "Missing ':' before end of line.")],
    ),
    "block_header_without_colon": (
        _query("    select\n        a\n"),
        [
            (
                6,
                11,
                "Unexpected end of line. A clause lists its items on its header "
                "line, or in an indented block after ':'.",
            )
        ],
    ),
    # A single-line clause omits ':' (`group by a`, `qualify n <= 3`), so a
    # header without ':' is an error only before an indented block.
    "list_header_without_colon": (
        _query("    group by\n        a\n    select a\n"),
        [
            (
                6,
                13,
                "Unexpected end of line. A clause lists its items on its header "
                "line, or in an indented block after ':'.",
            )
        ],
    ),
    # A computed GROUP BY key names the two-query route, wherever it breaks.
    "group_by_computed_key": (
        _query(
            '    group by date_trunc("month", a)\n    select a\n'
            "query q2:\n    from r\n    group by m = a\n    select a\n"
            "query q3:\n    from r\n    group by a * 2\n    select a\n"
            "query q4:\n    from r\n    group by:\n        lower(a)\n    select a\n"
            "query q5:\n    from r\n    group by -a\n    select a\n"
        ),
        [
            (6, 24, "Unexpected '('; expected ',' or end of line. " + _GROUP_BY),
            (10, 16, "Unexpected '='; expected ',' or end of line. " + _GROUP_BY),
            (14, 16, "Unexpected '*'; expected ',' or end of line. " + _GROUP_BY),
            (19, 14, "Unexpected '('; expected ',' or end of line. " + _GROUP_BY),
            (23, 14, "Unexpected '-'. " + _GROUP_BY),
        ],
    ),
    # rollup, cube and grouping sets list names, as a plain GROUP BY does.
    "group_by_forms_of_no_name": (
        _query(
            "    group by rollup(lower(a))\n    select a\n"
            "query q2:\n    from r\n    group by cube()\n    select a\n"
            "query q3:\n    from r\n    group by grouping sets\n    select a\n"
            "query q4:\n    from r\n    group by a.rollup(a)\n    select a\n"
        ),
        [
            (6, 26, "Unexpected '('; expected ')' or ','. " + _GROUP_BY),
            (10, 19, "Unexpected ')'; expected a name."),
            (14, 23, "Unexpected 'sets'; expected ',' or end of line."),
            (18, 22, "Unexpected '('; expected ',' or end of line. " + _GROUP_BY),
        ],
    ),
    # Subtotals in another case, inside a form or under a name are told their spelling: no query
    # can select them under a name.
    "subtotals_in_another_case_or_place": (
        _query(
            "    group by ROLLUP(a)\n    select a\n"
            "query q2:\n    from r\n    group by:\n        a\n        Cube (a)\n    select a\n"
            "query q3:\n    from r\n    group by GROUPING SETS((a))\n    select a\n"
            "query q4:\n    from r\n    group by rollup(a, cube(a))\n    select a\n"
            "query q5:\n    from r\n    group by grouping sets((a), ROLLUP(a))\n    select a\n"
            "query q6:\n    from r\n    group by grouping sets(grouping sets((a)))\n    select a\n"
            "query q7:\n    from r\n    group by (rollup(a))\n    select a\n"
            "query q8:\n    from r\n    group by k = grouping sets((a))\n    select a\n"
            "query q9:\n    from r\n    group by rollup(a, (b, c))\n    select a\n"
            "query q10:\n    from r\n    group by cube((a, b), c)\n    select a\n"
        ),
        [
            (6, 20, "Unexpected '('; expected ',' or end of line. " + _SUBTOTALS),
            (12, 14, "Unexpected '('; expected ',' or end of line. " + _SUBTOTALS),
            (16, 23, "Unexpected 'SETS'; expected ',' or end of line. " + _SUBTOTALS),
            (20, 28, "Unexpected '('; expected ')' or ','. " + _SUBTOTALS),
            (24, 39, "Unexpected '('; expected ')' or ','. " + _SUBTOTALS),
            (28, 37, "Unexpected 'sets'; expected ')' or ','. " + _SUBTOTALS),
            (32, 14, "Unexpected '('. " + _SUBTOTALS),
            (36, 16, "Unexpected '='; expected ',' or end of line. " + _SUBTOTALS),
            (40, 24, "Unexpected '('. " + _SUBTOTALS),
            (44, 19, "Unexpected '('; expected a name. " + _SUBTOTALS),
        ],
    ),
    # A def of the file with such a name is a function: its value is a computed key.
    "group_by_a_def_named_like_subtotals": (
        "def cube(x: Int) -> Int: return x * x * x\n"
        + _query(
            "    group by k = cube(a)\n    select k\n"
            "query q2:\n    from r\n    group by k = rollup(a)\n    select k\n"
        ),
        [
            (7, 16, "Unexpected '='; expected ',' or end of line. " + _GROUP_BY),
            (11, 16, "Unexpected '='; expected ',' or end of line. " + _SUBTOTALS),
        ],
    ),
    "group_by_an_imported_def_named_like_subtotals": (
        'from "./m.pietto" import def cube, def f as Rollup\n'
        + _query(
            "    group by a, -cube(a)\n    select a\n"
            "query q2:\n    from r\n    group by Rollup(a)\n    select a\n"
        ),
        [
            (7, 17, "Unexpected '-'. " + _GROUP_BY),
            (11, 20, "Unexpected '('; expected ',' or end of line. " + _GROUP_BY),
        ],
    ),
    "qualify_header_without_colon": (
        _query(
            "    select:\n        a\n        n = row_number() window(order by a)\n"
            "    qualify\n        n <= 3\n"
        ),
        # A `qualify:` body is an indented block only: the qualify hint, not
        # the clause-header hint.
        [(9, 12, "Unexpected end of line. " + _QUALIFY_BLOCK)],
    ),
    # Inside parentheses a header word heads no clause.
    "header_word_inside_parentheses": (
        _query("    select:\n        a\n        x = (let k = 1)\n"),
        [(8, 18, "Unexpected 'k'; expected ')'.")],
    ),
    "expression_set_and_line_break_hint": (
        _query("    where a > 1 and\n    select a\n"),
        [
            (
                6,
                20,
                "Unexpected end of line; expected an expression. A line break "
                "ends the clause unless it is inside parentheses.",
            )
        ],
    ),
    "declaration_set": (
        _SHAPE + "-- note\n",
        [
            (
                4,
                1,
                "Unexpected '-'; expected a declaration, end of file or end of "
                "line. Comments start with `#`.",
            )
        ],
    ),
    "assignment_compares_with_double_equals": (
        _query("    where a = 1\n    select a\n"),
        [
            (
                6,
                13,
                "Unexpected '='; expected end of line. Compare with `==`; `=` "
                "only names a select output, a let binding or a type argument.",
            )
        ],
    ),
    # `=` between two values compares wherever they stand. After a type, the name of an argument
    # or of a window, or the word of a clause it does not.
    "a_single_equals_sign_between_two_values": (
        _query("    where any(s.a = r.a for s in r)\n    select a\n")
        + "query q2:\n    from r\n    group by a\n"
        "    select a, n = sum(o.a for o in group if o.a = 1)\n"
        "query q3:\n    from r\n    where (a = 1)\n    select a\n"
        "query q4:\n    from r\n    select n = round(1.5, digits = 1)\n"
        "def f(x: Int = 3) -> Int: return x\n"
        "query q5(x: Int = 3):\n    from r\n    select a\n"
        "query q6:\n    from r\n    select a\n    order by (a = 1)\n"
        "query q7:\n    from r\n    select n = count()\n    having (n = 1)\n"
        "query q8:\n    from r\n    select a\n    qualify (a = 1)\n"
        "query q9:\n    from r\n    select a\n"
        "    qualify rank() window(order by a = 1) == 1\n"
        "query q10:\n    from r\n    select distinct (a = 1)\n"
        "query q11:\n    from r\n    where a like (a = 1)\n    select a\n"
        "query q12:\n    from r\n    let w = window(order by a = 1)\n    select a\n"
        "model r:\n    paid = a = 1\n"
        "shape S:\n    a: Int\n    k = check(a > 0 and a = 1)\n"
        "derive d(x: Int) -> Bool:\n    return (x = 1)\n"
        "query q13:\n    from r\n    select = a\n"
        "query q14:\n    from r\n    let w = window first = second\n    select a\n"
        "query q15:\n    from r\n    select (a = 1)\n"
        "shape S2:\n    a: Bool derive (a = 1)\n",
        [
            (6, 19, "Unexpected '='. " + _COMPARE),
            (11, 49, "Unexpected '='; expected ')'. " + _COMPARE),
            (14, 14, "Unexpected '='; expected ')'. " + _COMPARE),
            (
                18,
                34,
                "Unexpected '='. The arguments of a function have no names, as in "
                "`round(d, 1)`; `==` compares.",
            ),
            (19, 14, "Unexpected '='."),
            (20, 17, "Unexpected '='; expected ')'."),
            (26, 17, "Unexpected '='; expected ')'. " + _COMPARE),
            (30, 15, "Unexpected '='; expected ')'. " + _COMPARE),
            (34, 16, "Unexpected '='; expected ')'. " + _COMPARE),
            (38, 38, "Unexpected '='; expected ')'. " + _COMPARE),
            (41, 24, "Unexpected '='. " + _COMPARE),
            (44, 21, "Unexpected '='; expected ')'. " + _COMPARE),
            (48, 31, "Unexpected '='; expected ')'. " + _COMPARE),
            (51, 14, "Unexpected '='. " + _COMPARE),
            (54, 27, "Unexpected '='; expected ')'. " + _COMPARE),
            (56, 15, "Unexpected '='. " + _COMPARE),
            (
                59,
                12,
                "Unexpected '='. A clause lists its items on its header line, or in an "
                "indented block after ':'.",
            ),
            (62, 26, "Unexpected '='."),
            (66, 15, "Unexpected '='; expected ')'. " + _COMPARE),
            (68, 23, "Unexpected '='; expected ')'. " + _COMPARE),
        ],
    ),
    # `=<` and `=>` turn a comparison round, but for SQL's `name => value` in a call.
    "a_comparison_turned_round": (
        _query("    where a =< 1\n    select a\n")
        + "query q2:\n    from r\n    select n = 1 if a => 1 else 0\n"
        "query q3:\n    from r\n    where any(s.a =< r.a for s in r)\n    select a\n"
        "query q4:\n    from r\n    select n = coalesce(a =< 1, False)\n"
        "query q5:\n    from r\n    select n = round(1.5, digits => 1)\n"
        "change c:\n    delete from t:\n        where a =< 1\n",
        [
            (6, 13, "Unexpected '='; expected end of line. Write `<=`."),
            (10, 23, "Unexpected '='; expected 'else'. Write `>=`."),
            (13, 19, "Unexpected '='. Write `<=`."),
            (17, 27, "Unexpected '='. Write `<=`."),
            (
                20,
                34,
                "Unexpected '='. The arguments of a function have no names, as in "
                "`round(d, 1)`; `==` compares.",
            ),
            (
                23,
                17,
                "Unexpected '='; expected 'is' or '=='. Use `==` to compare a column "
                "with a value.",
            ),
        ],
    ),
    # The test of `x if test else y` is told its slip as every condition is. Only a value that
    # ends without its `else` is told that one is missing.
    "a_slip_in_the_test_of_a_conditional": (
        _query("    select n = 1 if a > 1 AND a < 9 else 0\n")
        + "query q2:\n    from r\n    select n = 1 if a = 1 else 0\n"
        "query q3:\n    from r\n    select n = 1 if a > 1 ELSE 0\n"
        'query q4:\n    from r\n    select n = 1 if a ILIKE "b" else 0\n'
        "query q5:\n    from r\n    select n = 1 if a > 1 && a < 9 else 0\n"
        "query q6:\n    from r\n    select n = 1 if a > 1 then 2\n"
        "query q7:\n    from r\n    select n = 1 if a > 1 2\n"
        "query q8:\n    from r\n    select n = 1 if a > 1\n        else 0\n"
        "query q9:\n    from r\n    select n = (1 if a > 1) else 0\n"
        "query q10:\n    from r\n    select a, n = max(1 if a > 1, 2)\n"
        "query q11:\n    from r\n    select a\n    order by a if a > 1 desc\n"
        "query q12:\n    from r\n    group by a\n"
        "    select a, n = sum(o.a if o.a > 1 for o in group)\n",
        [
            (
                6,
                27,
                "Unexpected 'AND'; expected 'else'. Keywords are lowercase: write `and`.",
            ),
            (9, 23, "Unexpected '='; expected 'else'. " + _COMPARE),
            (
                12,
                27,
                "Unexpected 'ELSE'; expected 'else'. Keywords are lowercase: write "
                "`else`.",
            ),
            (
                15,
                23,
                "Unexpected 'ILIKE'; expected 'else'. For a match without case, write "
                '`lower(x) like "%text%"`.',
            ),
            (
                18,
                27,
                "Unexpected '&'; expected 'else'. Pietto has no `&`: write `and` between "
                "two tests; `1 % 2` is the last bit of a number that is not negative.",
            ),
            (21, 27, "Unexpected 'then'; expected 'else'."),
            (24, 27, "Missing 'else' before '2'."),
            (
                27,
                26,
                "Unexpected end of line; expected 'else'. A line break ends the clause "
                "unless it is inside parentheses.",
            ),
            (31, 27, "Unexpected ')'; expected 'else'."),
            (
                34,
                33,
                "Unexpected ','; expected 'else'. Every `if` has its `else`: write "
                "`1 if a > 1 else None`.",
            ),
            (
                38,
                25,
                "Missing 'else' before 'desc'. Every `if` has its `else`: write "
                "`... else None`.",
            ),
            (
                42,
                38,
                "Unexpected 'for'; expected 'else'. " + _TESTED,
            ),
        ],
    ),
    # The parser reads `any(...)` as far as it can and then stops at a word before the fault: the
    # place is there, and the message names the fault. A token that is no word is not told as one.
    "a_slip_in_a_generator": (
        _query("    where any(s.a == r.a for s IN r)\n    select a\n")
        + "query q2:\n    from r\n"
        "    select n = 1 if any(s.a == r.a for s IN r) else 0\n"
        "query q3:\n    from r\n    where any(s.a == r.a for s in r IF s.a > 1)\n"
        "    select a\n"
        "query q4:\n    from r\n    group by a\n"
        "    select a, n = sum(o.a for o IN group)\n"
        "query q5:\n    from r\n    where any(s.a == r.a for s of r)\n    select a\n"
        "query q6:\n    from r\n    where any((s.a == r.a) for s IN r)\n    select a\n"
        "query q7:\n    from r\n"
        "    where any((s.a == r.a) and s.a in [1, 2] for s in r)\n    select a\n"
        "query q8:\n    from r\n    where any(\n        (s.a == r.a)\n"
        "        for s IN r\n    )\n    select a\n"
        "query q9:\n    from r\n    where any(s.a == r.a for \u202e IN r)\n    select a\n"
        "query q10:\n    from r\n    where any(s.a == r.a for s in r WHERE s.a > 1)\n"
        "    select a\n",
        [
            (6, 26, "Unexpected 'IN'. Keywords are lowercase: write `in`."),
            (10, 36, "Unexpected 'IN'. Keywords are lowercase: write `in`."),
            (13, 26, "Unexpected 'IF'. Keywords are lowercase: write `if`."),
            (
                18,
                33,
                "Unexpected 'IN'; expected 'in'. Keywords are lowercase: write `in`.",
            ),
            (21, 26, "Unexpected 'of'."),
            (25, 26, "Unexpected 'IN'. Keywords are lowercase: write `in`."),
            (
                29,
                26,
                "Unexpected '['. Write the values in parentheses, `s.a in (1, 2)`.",
            ),
            (34, 20, "Unexpected 'IN'. Keywords are lowercase: write `in`."),
            (40, 26, "Unexpected '\\u202e'. Names use ASCII letters, digits and `_`."),
            (44, 26, "Unexpected 'WHERE'. " + _TESTED),
        ],
    ),
    # The same hint where the parser expects no word, and none where the test is behind the source.
    "a_test_in_front_of_a_generator": (
        _query(
            "    group by a\n    select:\n        a\n"
            "        n = sum(o.a if o.a > 1 for o in group)\n"
            "        m = max(o.a if o.a > 1 else 0 if o.b for o in group)\n"
        )
        + "query q2:\n    from r\n    where any(s.a == r.a if s.a > 1 for s in r)\n"
        "    select a\n"
        "query q3:\n    from r\n    group by a\n    select:\n        a\n"
        "        n = sum(o.a for o in group if o.a > 1 for p in r)\n"
        "query q4:\n    from r\n    group by a\n    select:\n        a\n"
        "        n = sum(o.a, 1 for o in group)\n",
        [
            (9, 32, "Unexpected 'for'. " + _TESTED),
            (13, 37, "Unexpected 'for'. " + _TESTED),
            (20, 47, "Unexpected 'for'; expected ')'."),
            (26, 24, "Unexpected 'for'."),
        ],
    ),
    # A word of a change is a keyword there alone, and is shown and told as every other.
    "the_words_of_a_change": (
        "change c:\n    INSERT INTO t:\n        id = 1\n"
        "change c2:\n    insert INTO t:\n        id = 1\n"
        "change c3:\n    update t:\n        id = 1\n"
        "change c4:\n    rename t\n"
        "CHANGE c5:\n    drop table t\n",
        [
            (
                2,
                5,
                f"Unexpected 'INSERT'; {_CHANGE} Keywords are lowercase: write "
                "`insert`.",
            ),
            (
                5,
                12,
                "Unexpected 'INTO'; expected 'into'. Keywords are lowercase: write "
                "`into`.",
            ),
            (9, 9, "Missing 'set' before 'id'."),
            (11, 5, f"Unexpected 'rename'; {_CHANGE}"),
            (
                12,
                1,
                "Unexpected 'CHANGE'; expected a declaration, end of file or end of "
                "line. Keywords are lowercase: write `change`.",
            ),
        ],
    ),
    # A token that the parser alone names is no keyword.
    "a_name_of_the_parser": (
        "Constant_Name x: Int = 3\n",
        [
            (
                1,
                1,
                "Unexpected 'Constant_Name'; expected a declaration, end of file or end "
                "of line.",
            )
        ],
    ),
    # A text of a change stands between `"` and holds no backslash, so some have no spelling.
    "texts_of_a_change": (
        "change c:\n    insert into t:\n        name = 'O''Brien'\n"
        "change c2:\n    insert into t:\n        name = 'a' 'b'\n"
        "change c3:\n    delete from t:\n        where name == 'O''Brien'\n"
        'change c4:\n    insert into t:\n        name = "say ""hi"""\n'
        "change c5:\n    insert into t:\n        name = 'a' '\"b\"'\n",
        [
            (
                3,
                19,
                "Unexpected ''Brien''; expected end of line. A quote in a text is not "
                'doubled: write `"O\'Brien"`.',
            ),
            (
                6,
                20,
                "Unexpected ''b''; expected end of line. Write one text, `\"ab\"`.",
            ),
            (
                9,
                26,
                "Unexpected ''Brien''; expected end of line. A quote in a text is not "
                'doubled: write `"O\'Brien"`.',
            ),
            (12, 22, "Unexpected '\"hi\"'; expected end of line."),
            (15, 20, "Unexpected ''\"b\"''; expected end of line."),
        ],
    ),
    # SQL's `NOT NULL` and `NULL` behind a type, in any case. In an expression `NOT` is `not`.
    "null_behind_a_type": (
        "change c:\n    create table t:\n        a: Int NOT NULL\n"
        "change c2:\n    create table t:\n        a: Int not NULL\n"
        "change c3:\n    create table t:\n        a: Decimal(5, 2) NULL\n"
        "shape S:\n    a: Int NOT NULL\n"
        "shape S2:\n    a: Int not None\n"
        "shape S3:\n    a: Int null\n"
        "shape S4:\n    a: Int | NULL\n"
        "shape S5:\n    a: Int ensure a NOT IN (1, 2)\n"
        "shape S6:\n    a: Int | None not null\n",
        [
            (3, 16, f"Unexpected 'NOT'; expected end of line. {_NOT_NULL}"),
            (6, 20, f"Unexpected 'NULL'; expected 'null'. {_NOT_NULL}"),
            (9, 26, "Unexpected 'NULL'; expected end of line. Write `T | None`."),
            (
                11,
                12,
                "Unexpected 'NOT'; expected 'derive', 'ensure', '@' or end of line. "
                + _NOT_NULL,
            ),
            (13, 16, f"Unexpected 'None'; expected 'null'. {_NOT_NULL}"),
            (
                15,
                12,
                "Unexpected 'null'; expected 'derive', 'ensure', '@' or end of line. "
                "Write `T | None`.",
            ),
            (17, 14, "Unexpected 'NULL'; expected 'None'. Write `None`."),
            (
                19,
                21,
                "Unexpected 'NOT'; expected 'ensure', '@' or end of line. Keywords are "
                "lowercase: write `not`.",
            ),
            (
                21,
                19,
                "Unexpected 'not'; expected 'derive', 'ensure', '@' or end of line.",
            ),
        ],
    ),
    "uppercase_keyword": (
        _query("    where a > 1 AND a < 9\n    select a\n"),
        [
            (
                6,
                17,
                "Unexpected 'AND'; expected end of line. Keywords are lowercase: "
                "write `and`.",
            )
        ],
    ),
    # SQL in capitals is told the way at once, where the lowercase word is refused too.
    "sql_in_capitals": (
        _query("    select a * 2 AS b\n")
        + "query q2:\n    from r AS s\n    select a\n"
        + "query q3:\n    from r\n    left join r AS s on s.a == r.a\n    select r.a\n"
        + "query q4:\n    from r\n    left join r s ON s.a == r.a\n    select r.a\n"
        + "query q5:\n    from r\n    cross join r AS s\n    select r.a\n"
        + "query q6:\n    from r\n    asof left join r AS s on r.a >= s.a\n"
        "    select r.a\n"
        + "query q7:\n    from r\n    JOIN r ON r.a == r.a\n    select r.a\n"
        + "query q8:\n    from r\n    left JOIN r on r.a == r.a\n    select r.a\n"
        + "query q9:\n    from r\n    select n = EXTRACT(YEAR FROM a)\n"
        + "query q10:\n    from r\n    select n = COUNT(DISTINCT a)\n"
        + "query q11:\n    from r\n    select n = SUBSTRING(a FROM 1 FOR 2)\n"
        + "export CONSTANT most\n"
        + 'from "b.pietto" import MODEL r\n',
        [
            (
                6,
                18,
                "Unexpected 'AS'; expected ',' or end of line. Name a select output with "
                "`name = expression`.",
            ),
            (8, 12, "Unexpected 'AS'. First `let s = r`, then `from s`."),
            (
                12,
                17,
                "Unexpected 'AS'. First `let s = r`, then `left join s on ...`.",
            ),
            (16, 17, "Unexpected 's'. First `let s = r`, then `left join s on ...`."),
            (20, 18, "Unexpected 'AS'. First `let s = r`, then `cross join s`."),
            (
                24,
                22,
                "Unexpected 'AS'; expected 'on' or end of line. First `let s = r`, then "
                "`asof left join s on ...`.",
            ),
            (
                28,
                5,
                "Unknown clause 'JOIN'; "
                + _ORDER
                + " A JOIN starts with its kind: `inner`, `left`, `cross`, `right` "
                "or `full`.",
            ),
            (32, 10, "Unexpected 'JOIN'. Keywords are lowercase: write `join`."),
            (36, 29, "Unexpected 'FROM'. Write `year(x)` instead of EXTRACT."),
            (
                39,
                31,
                "Unexpected 'a'. Write `count_distinct(x)` for COUNT(DISTINCT x), "
                "or `count_distinct(x, y)` for several columns.",
            ),
            (
                42,
                28,
                "Unexpected 'FROM'. A part of a Text is `substr(x, start, count)`, whose "
                "first character is at 1.",
            ),
            (43, 8, "Unexpected 'CONSTANT'. Keywords are lowercase: write `constant`."),
            (44, 24, "Unexpected 'MODEL'. Keywords are lowercase: write `model`."),
        ],
    ),
    # `NOT` is a name, so the word after it is one too many.
    "uppercase_not": (
        _query("    where NOT a\n    select a\n")
        + "query q2:\n    from r\n    where note a\n    select a\n",
        [
            (
                6,
                15,
                "Unexpected 'a'; expected end of line. Keywords are lowercase: "
                "write `not`.",
            ),
            (10, 16, "Unexpected 'a'; expected end of line."),
        ],
    ),
    # `null` is retired, so no message offers it.
    "is_a_word": (
        _query("    where a is TRUE\n    select a\n")
        + "query q2:\n    from r\n    where a is not false\n    select a\n"
        + "query q3:\n    from r\n    where a is b\n    select a\n",
        [
            (
                6,
                16,
                "Unexpected 'TRUE'; expected 'not' or 'None'. `is` tests None only: "
                "write `coalesce(a, 0) != 0`.",
            ),
            (
                10,
                20,
                "Unexpected 'false'; expected 'None'. `is` tests None only: "
                "write `coalesce(a, 1) != 0`.",
            ),
            (14, 16, "Unexpected 'b'; expected 'not' or 'None'."),
        ],
    ),
    "star_count_distinct_over_case_as": (
        _query(
            "    select n = count(*)\n"
            "query q2:\n    from r\n    select n = count(distinct a)\n"
            "query q3:\n    from r\n    select n = rank() over (a)\n"
            "query q4:\n    from r\n    select n = case when a\n"
            "query q5:\n    from r\n    select a * 2 as b\n"
        ),
        [
            (
                6,
                22,
                "Unexpected '*'. `*` is not supported; write `count()` or list "
                "the fields.",
            ),
            (
                9,
                31,
                "Unexpected 'a'. Write `count_distinct(x)` for COUNT(DISTINCT x), "
                "or `count_distinct(x, y)` for several columns.",
            ),
            (
                12,
                23,
                "Unexpected 'over'. Write a window function as "
                "`rank() window(order by ...)` or `rank() window name`, not OVER (...).",
            ),
            (
                15,
                21,
                "Unexpected 'when'. Write `a if condition else b` instead of CASE.",
            ),
            (
                18,
                18,
                "Unexpected 'as'; expected ',' or end of line. Name a select output with "
                "`name = expression`.",
            ),
        ],
    ),
    # Only the count of the different values has a function.
    "distinct_in_another_aggregate": (
        _query("    select n = SUM(DISTINCT a)\n")
        + "query q2:\n    from r\n    select n = max(distinct a)\n",
        [
            (6, 29, "Unexpected 'a'."),
            (9, 29, "Unexpected 'a'."),
        ],
    ),
    "count_distinct_of_a_tuple": (
        _query(
            "    select n = count_distinct((a, b))\n"
            "query q2:\n    from r\n    select n = len(set((o.a, o.b) for o in group))\n"
        ),
        [
            (
                6,
                33,
                "Unexpected ','. Write `count_distinct(a, b)` for the distinct "
                "combinations of several columns.",
            ),
            (
                9,
                28,
                "Unexpected ','. Write `count_distinct(a, b)` for the distinct "
                "combinations of several columns.",
            ),
        ],
    ),
    "within_group": (
        _query("    select n = percentile_cont(0.5) within group (order by a)\n"),
        [
            (
                6,
                37,
                "Unexpected 'within'. Pietto has no ordered-set `WITHIN GROUP`; "
                "write `quantile(x, q)` with q a Float literal from 0.0 to 1.0, or "
                "`median(x)`.",
            ),
        ],
    ),
    "not_equal_semicolon_and_join_kind": (
        _query(
            "    where a <> 1\n    select a\n"
            "query q2:\n    from r\n    select a;\n"
            "query q3:\n    from r\n    join r as s:\n        from r\n    select a\n"
        ),
        [
            (
                6,
                14,
                "Unexpected '>'; expected an expression. Write `!=` for not-equal.",
            ),
            (10, 13, "Unexpected ';'. Lines do not end with `;`."),
            (
                13,
                5,
                "Unknown clause 'join'; "
                + _ORDER
                + " A JOIN starts with its kind: `inner`, `left`, `cross`, `right` "
                "or `full`.",
            ),
        ],
    ),
    # D71.01/D71.02: a wrong nested-relation spelling points to its form. A
    # Collect item that goes on after its relation name is reported at the
    # name, where 0.1.5 reported it when `collect` was only a name.
    "nested_relation_spellings_point_to_their_form": (
        _query("    select x = collect r.a\n")
        + "query q2:\n    from r\n    select:\n        a\n        y = collect r extra\n"
        + "query q3:\n    from r\n    select a, x = collect r(1)\n"
        + "query q4:\n    from r\n    select:\n        collect r\n"
        + "query q5:\n    from r\n    cross join unnest(r.a)\n    select a\n",
        [
            (6, 24, "Unexpected 'r'; expected ',' or end of line. " + _COLLECT),
            (11, 21, "Unexpected 'r'; expected ',' or end of line. " + _COLLECT),
            (14, 27, "Unexpected 'r'; expected ',' or end of line. " + _COLLECT),
            (18, 17, "Unexpected 'r'. " + _COLLECT),
            (
                21,
                22,
                "Unexpected '('. Write `let o = unnest(binding.field)` before the "
                "JOIN, then join `o`.",
            ),
        ],
    ),
    # A name `collect` keeps the ordinary hints, not the Collect one, no
    # Collect hint goes outside a select line, and `Collect` is not a
    # miscased keyword.
    "a_name_collect_keeps_its_hints": (
        _query("    select:\n        collect;\n")
        + 'query q2:\n    from r\n    select:\n        x = collect || "a"\n'
        + "query q3:\n    from r\n    select:\n        x = collect AND 1\n"
        + "query q4:\n    from r\n    where collect;\n    select a\n"
        + "query q5:\n    from r\n    where collect rows\n    select a\n"
        + "def collect x:\n    return 1\n"
        + "shape S:\n    id: Int Collect\nshape T:\n    id: Int COLLECT\n",
        [
            (7, 16, "Unexpected ';'. Lines do not end with `;`."),
            (
                11,
                21,
                "Unexpected '|'. Write `concat(a, b)` to join Text, or `or` for a "
                "condition.",
            ),
            (
                15,
                21,
                "Unexpected 'AND'; expected ',' or end of line. Keywords are "
                "lowercase: write `and`.",
            ),
            (
                18,
                18,
                "Unexpected ';'; expected end of line. Lines do not end with `;`.",
            ),
            (22, 19, "Unexpected 'rows'; expected end of line."),
            (24, 13, "Unexpected 'x'."),
            (
                27,
                13,
                "Unexpected 'Collect'; expected 'derive', 'ensure', '@' or end of line.",
            ),
            (
                29,
                13,
                "Unexpected 'COLLECT'; expected 'derive', 'ensure', '@' or end of line.",
            ),
        ],
    ),
    # A SQL subquery, CTE or VALUES list points to the Pietto project form.
    "sql_subqueries_point_to_relation_lets": (
        _query("    with x as (from r)\n    select a\n")
        + "query q2:\n    from (select a from r)\n    select a\n"
        + "query q3:\n    from r\n    where a in (select a from r)\n    select a\n"
        + "query q4:\n    from r\n    select n = (SELECT count() FROM r)\n"
        + "query q5:\n    values (1, 2)\n",
        [
            (
                6,
                5,
                "Unknown clause 'with'; "
                + _ORDER
                + " Write a relation let `let x:` at the start of the body instead "
                "of WITH.",
            ),
            (9, 10, "Missing a name before '('. " + _FROM),
            (13, 24, "Unexpected 'a'; expected ')' or ','. " + _SUBQUERY),
            (17, 24, "Unexpected 'count'; expected ')'. " + _SUBQUERY),
            (
                19,
                13,
                "Unexpected '1'; expected a name. A VALUES body has a typed header, "
                "`values(id: Int, label: Text | None):`, and one row per "
                "line below it.",
            ),
        ],
    ),
    # Each of those hints holds only where its habit does: WITH starts a line,
    # a clause header is never inside parentheses, and a parenthesized FROM
    # gets the FROM hint whatever follows the parenthesis.
    "sql_hints_hold_only_where_the_habit_does": (
        "shape S:\n    t: Timestamp with time zone\n"
        + _query("    where a in (let x)\n    select a\n")
        + "query q2:\n    from r\n    where exists (select * from r)\n"
        + "    select a\n"
        + "query q3:\n    from (r)\n    select a\n"
        + "query q4:\n    from (SELECT a FROM r)\n    select a\n",
        [
            (
                2,
                18,
                "Unexpected 'with'; expected 'derive', 'ensure', '@' or end of line.",
            ),
            (8, 21, "Unexpected 'x'; expected ')' or ','."),
            (12, 33, "Unexpected 'r'; expected ')' or ','. " + _SUBQUERY),
            (15, 10, "Unexpected '('; expected a name. " + _FROM),
            (18, 10, "Unexpected '('; expected a name. " + _FROM),
        ],
    ),
    # Fields may be named select, from or with, so only a query in
    # parentheses gets the subquery hint: `(select`, `(with x as`, or
    # `(from x` with `as` or a relation clause, where the error is, and not
    # in a call's or a cast's parentheses (`exists` and `scalar` read one).
    "a_subquery_hint_needs_a_query_in_its_parenthesis": (
        "shape E:\n    from: Int\n    to: Int\n"
        "    with: Text\n    select: Int\n"
        'source e: E = postgres.table("e")\n'
        + "".join(
            f"query q{number}:\n    from e\n{body}"
            for number, body in enumerate(
                (
                    "    where (from > 1 and to < 3 4)\n    select to\n",
                    "    select x = lower(with to)\n",
                    "    select x = coalesce(select 1)\n",
                    "    select x = cast(with to as Text)\n",
                    "    where to in (from to)\n    select to\n",
                    "    where to in (with to)\n    select to\n",
                    "    where exists (from e where to > 1)\n    select to\n",
                    "    where to in (from e as f where to > 1)\n    select to\n",
                    "    where EXISTS (SELECT 1 FROM e)\n    select to\n",
                    "    select x = scalar (select to from e)\n",
                    "    where to in (with x as (select to from e) select to from x)\n"
                    "    select to\n",
                ),
                start=1,
            )
        ),
        [
            (9, 32, "Unexpected '4'; expected ')'."),
            (13, 27, "Unexpected 'to'."),
            (16, 32, "Unexpected '1'."),
            (19, 26, "Unexpected 'to'."),
            (22, 23, "Unexpected 'to'; expected ')' or ','."),
            (26, 23, "Unexpected 'to'; expected ')' or ','."),
            (30, 24, "Unexpected 'e'; expected ')' or ','. " + _SUBQUERY),
            (34, 23, "Unexpected 'e'; expected ')' or ','. " + _SUBQUERY),
            (38, 26, "Unexpected '1'; expected ')' or ','. " + _SUBQUERY),
            (42, 31, "Unexpected 'to'. " + _SUBQUERY),
            (45, 23, "Unexpected 'x'; expected ')' or ','. " + _SUBQUERY),
        ],
    ),
    # `qualify a > 1` is the one-line form; after `qualify:` only a block.
    "double_pipe_is_no_concatenation_and_qualify_takes_a_block": (
        _query('    select b = "x" || "y"\n')
        + "query q2:\n    from r\n    select a\n    qualify a > 1\n"
        + "query q3:\n    from r\n    select a\n    qualify: a > 1\n",
        [
            (
                6,
                20,
                "Unexpected '|'; expected ',' or end of line. Write `concat(a, b)` "
                "to join Text, or `or` for a condition.",
            ),
            (14, 14, "Unexpected 'a'; expected end of line. " + _QUALIFY_BLOCK),
        ],
    ),
    "unterminated_string_hides_its_follow_on_errors": (
        _query('    where lower(a == "paid\n    select a\n'),
        [
            (
                6,
                22,
                "Unterminated string literal; close it with a matching quote on "
                "the same line.",
            )
        ],
    ),
    "controls_and_invisible_marks_are_escaped": (
        "type \u009bT = Int\ntype U\u2028 = Int\ntype V\x1b = Int\ntype W\x7f = Int\n",
        [
            (
                1,
                6,
                "Unexpected '\\u009b'. Names use ASCII letters, digits and `_`.",
            ),
            (
                2,
                7,
                "Unexpected '\\u2028'. Names use ASCII letters, digits and `_`.",
            ),
            # C0 controls and DEL use the CLI's \xNN spelling.
            (3, 7, "Unexpected '\\x1b'."),
            (4, 7, "Unexpected '\\x7f'."),
        ],
    ),
}


# Cases whose message only the private 0.1.4 legacy reader still builds.
@pytest.mark.parametrize("case", sorted(PRESENTATION_CASES))
def test_syntax_errors_name_the_problem_once_per_declaration(case: str) -> None:
    source, expected = PRESENTATION_CASES[case]
    result = parser_api.parse_source(source)
    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in result.diagnostics
    ] == [("PIE-P1000", *item) for item in expected]


_UNJOINED_PIPE = "String concatenation with `||` is not supported yet."
_PIPE = "Write `concat(a, b)` to join Text, or `or` for a condition."


@pytest.mark.parametrize(
    ("declaration", "hint"),
    [
        ("def concat(x: Text) -> Text: return x\n", _UNJOINED_PIPE),
        ("constraint concat(x: Text) -> Bool:\n    return x == x\n", _UNJOINED_PIPE),
        ("derive concat(x: Text) -> Text:\n    return x\n", _UNJOINED_PIPE),
        ("relationship concat(row: R):\n    row.a > 0\n", _UNJOINED_PIPE),
        # A relationship that is no template, and a call, declare no callable.
        ("relationship concat: r.a == r.a\n", _PIPE),
        ("def wrap(x: Text) -> Text: return concat(x, x)\n", _PIPE),
    ],
    ids=["def", "constraint", "derive", "template", "relationship", "call"],
)
def test_double_pipe_keeps_the_0_1_7_hint_where_concat_names_a_callable(
    declaration: str, hint: str
) -> None:
    # There `concat(...)` names the file's own callable, declared before or
    # after the `||`.
    result = parse_source(_query('    select b = "x" || "y"\n') + declaration)

    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in result.diagnostics
    ] == [("PIE-P1000", 6, 20, "Unexpected '|'; expected ',' or end of line. " + hint)]


# One logical line on which every item is a syntax error of its own.


def test_brace_blocks_report_only_the_braces() -> None:
    result = parse_source("shape R {\n    a: Int\n}\nshape S\n")

    assert [(item.code, item.location.line) for item in result.diagnostics] == [
        ("PIE-P1005", 1),
        ("PIE-P1005", 3),
        ("PIE-P1000", 4),
    ]


_EARLIER = (
    'constraint valid(email: Text) -> Bool:\n    return matches(email, ".+@.+":)\n'
)
_LATER = (
    "query tagged:\n    from generate_series(3, 1:, -1) as n\n    select:\n        n\n"
)


def test_syntax_error_text_does_not_depend_on_earlier_parses() -> None:
    # Recovering from the stray ':' used to grow the expected-token set that
    # ANTLR caches for the whole process, so a later file listed operators and
    # clauses that cannot follow its own ':'.
    expected = "Unexpected ':'; expected ')' or ','."
    for source in (_LATER, _EARLIER, _LATER, _EARLIER):
        assert [item.message for item in parse_source(source).diagnostics] == [expected]


_ANNOTATION_CALL = 'shape User:\n    id: UUID @pii("yes")\n'
_CAPTURE_ONLY_LET = "query result:\n    let same:\n        capture second\n"
_FIRST_PARSE_MESSAGES = {
    _ANNOTATION_CALL: [
        ("PIE-P1000", 2, 18, "Unexpected '('; expected 'ensure', '@' or end of line.")
    ],
    _CAPTURE_ONLY_LET: [
        (
            "PIE-P1000",
            3,
            23,
            "Unexpected end of block; expected 'from', 'let', 'union', "
            "'intersect', 'except', 'values', 'capture' or end of line.",
        )
    ],
}


def test_a_file_parsed_again_after_another_keeps_its_exact_messages() -> None:
    for source in (_ANNOTATION_CALL, _CAPTURE_ONLY_LET, _ANNOTATION_CALL):
        assert [
            (item.code, item.location.line, item.location.column, item.message)
            for item in parse_source(source).diagnostics
        ] == _FIRST_PARSE_MESSAGES[source]


# The deepest nesting each shape reached in some position before the layout
# rules; every position must still accept it.


# In an argument list the parser itself sets the limit; these are the depths a
# caller at module level reached there before the layout rules.


def test_recursion_exhaustion_is_reported_at_its_declaration() -> None:
    source = _query("    select y = " + "(" * 400 + "a" + ")" * 400 + "\n")
    limit = sys.getrecursionlimit()
    try:
        located = []
        for budget in (limit, limit + 500):
            sys.setrecursionlimit(budget)
            located.append(parse_source(source).diagnostics)
    finally:
        sys.setrecursionlimit(limit)
    assert located[0] == located[1]
    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in located[0]
    ] == [
        (
            "PIE-P1000",
            4,
            1,
            "Parser recursion limit exceeded while processing source.",
        )
    ]


# Retired spellings named by a word: modern source keeps `nullable`, `is null`,
# `null`, `true`, `false`, `satisfying`, `let:` blocks, `window:` blocks,
# `between` but in a frame, `cast` and `semi`/`anti` JOINs only for refusal and migration. A
# complete form is also fed through the modern spelling admission below, so a
# retirement that the admission learns (such as a later one of `not null`) is
# caught without a word.
_RETIRED = (
    r"\bnullable\b|\bis (?:not )?null\b|^null$|\b(?:true|false)\b"
    r"|\bsatisfying\b|\blet:|\bwindow:|(?<!rows )\bbetween\b|\bcast\b|\bsemi\b|\banti\b"
)
# Where a fragment can stand: a condition, a clause line, a select item, a
# clause after select, a type, a type modifier and a declaration.
_FRAGMENT_SOURCES = (
    "query q:\n    from r\n    where {}\n    select x\n",
    "query q:\n    from r\n    {}\n    select x\n",
    "query q:\n    from r\n    select {}\n",
    "query q:\n    from r\n    select x\n    {}\n",
    "shape S:\n    f: {}\n",
    "shape S:\n    f: Int {}\n",
    "shape S:\n    {}\n",
    "{}\n",
)


def _teaches_retired_spelling(fragment: str) -> bool:
    """Whether a code fragment of a message spells something retired.

    ``\\0`` stands for a value filled in when the message is made, so such a
    fragment is checked by its words only. A complete form that one position
    accepts is modern; otherwise a refusal by the modern spelling admission
    says it is retired.
    """

    import re

    if re.search(_RETIRED, fragment.replace("\0", " ")):
        return True
    if "\0" in fragment:
        return False
    results = [parse_source(form.format(fragment)) for form in _FRAGMENT_SOURCES]
    if any(result.diagnostics == () for result in results):
        return False
    return any(
        item.message.startswith("This spelling is not accepted by the modern syntax.")
        for result in results
        for item in result.diagnostics
    )


REPO_ROOT = Path(__file__).resolve().parents[1]
_RUST_TOKEN = re.compile(
    r'//[^\n]*|/\*.*?\*/|b?r(#*)"(.*?)"\1|b?"((?:[^"\\]|\\.)*)"'
    r"|'(?:[^'\\\n]|\\.)'",
    re.S,
)


def _rust_strings(source: str) -> list[tuple[int, int, str]]:
    """Each string literal of a Rust source: its start, end and text, with
    each `format!` argument slot as ``\\0`` (comments and chars skipped)."""

    found = []
    for match in _RUST_TOKEN.finditer(source):
        if match[2] is not None:
            text = match[2]
        elif match[3] is not None:
            text = re.sub(r"\\\n\s*", "", match[3])
            text = re.sub(
                r"\\(.)", lambda m: {"n": "\n", "t": "\t"}.get(m[1], m[1]), text
            )
        else:
            continue
        text = re.sub(r"\{[^{}]*\}", "\0", text.replace("{{", "\1").replace("}}", "\2"))
        found.append(
            (match.start(), match.end(), text.replace("\1", "{").replace("\2", "}"))
        )
    return found


def _message_fragments() -> list[tuple[str, str]]:
    """Each backticked fragment of a string in the compiler's Rust sources, and
    each quoted fragment of a retired-spelling suggestion that is not the
    spelling it replaces (after `instead of`), with the file and line it comes
    from."""

    root = REPO_ROOT / "rust" / "crates"
    admission = root / "pietto-syntax" / "src" / "parser_api.rs"
    found: list[tuple[str, str]] = []
    for path in sorted(root.glob("*/src/**/*.rs")):
        if "generated" in path.relative_to(root).parts:
            continue
        source = path.read_text(encoding="utf-8")
        strings = _rust_strings(source)
        for start, _, value in strings:
            items = re.findall(r"`([^`]+)`", value)
            if not items:
                continue
            where = f"{path.relative_to(root).as_posix()}:{source.count(chr(10), 0, start) + 1}"
            found.extend((item, where) for item in items)
        if path == admission:
            # The admission's suggestions: `found = Some((at, "..."))`.
            spans = {start: stop for start, stop, _ in strings}
            for site in re.finditer(r"found = Some\(", source):
                depth, end = 0, site.end()
                while depth >= 0:  # to the `)` that closes `Some(`
                    if end in spans:
                        end = spans[end]
                        continue
                    depth += {"(": 1, ")": -1}.get(source[end], 0)
                    end += 1
                for start, stop, value in strings:
                    if site.end() <= start and stop <= end:
                        kept = re.sub(r"instead of '[^']*'", "", value)
                        line = source.count(chr(10), 0, start) + 1
                        found.extend(
                            (item, f"{path.relative_to(root).as_posix()}:{line}")
                            for item in re.findall(r"'([^']+)'", kept)
                        )
    return found


def test_message_and_suggestion_templates_teach_only_modern_spelling() -> None:
    assert _teaches_retired_spelling("x is null")
    assert _teaches_retired_spelling("T nullable")
    assert _teaches_retired_spelling("let:")
    assert _teaches_retired_spelling("source s is c(1)")  # refused by admission
    assert not _teaches_retired_spelling("x is None")
    assert not _teaches_retired_spelling("source s = c(1)")
    fragments = _message_fragments()
    assert any(fragment == "let name = expression" for fragment, _ in fragments)
    retired = {
        fragment
        for fragment in {fragment for fragment, _ in fragments}
        if _teaches_retired_spelling(fragment)
    }
    assert [
        (fragment, where) for fragment, where in fragments if fragment in retired
    ] == []


_ASOF_ON = (
    "orders.product_id == price.product_id and orders.ordered_at >= price.valid_from"
)


@pytest.mark.parametrize(
    ("join", "position", "message"),
    [
        (
            f"inner asof join price on {_ASOF_ON}",
            (7, 11),
            "Unexpected 'asof'. Write `asof inner join NAME on ...`; `asof` comes "
            "before the kind.",
        ),
        (
            f"left asof join price on {_ASOF_ON}",
            (7, 10),
            "Unexpected 'asof'. Write `asof left join NAME on ...`; `asof` comes "
            "before the kind.",
        ),
        (
            f"right asof join price on {_ASOF_ON}",
            (7, 11),
            "Unexpected 'asof'. Write `asof left join` or `asof inner join`.",
        ),
        (
            f"asof join price on {_ASOF_ON}",
            (7, 10),
            "Missing 'inner' or 'left' before 'join'. Write `asof left join` or "
            "`asof inner join`.",
        ),
        (
            f"asof foo join price on {_ASOF_ON}",
            (7, 10),
            "Unexpected 'foo'; expected 'inner' or 'left'. Write `asof left join` "
            "or `asof inner join`.",
        ),
        (
            f"asof Left join price on {_ASOF_ON}",
            (7, 10),
            "Unexpected 'Left'; expected 'inner' or 'left'. Keywords are "
            "lowercase: write `left`.",
        ),
        (
            f"asof JOIN price on {_ASOF_ON}",
            (7, 10),
            "Unexpected 'JOIN'; expected 'inner' or 'left'. Write `asof left join` or "
            "`asof inner join`.",
        ),
        (
            f"asof LEFT JOIN price ON {_ASOF_ON}",
            (7, 10),
            "Unexpected 'LEFT'; expected 'inner' or 'left'. Keywords are "
            "lowercase: write `left`.",
        ),
        (
            f"asof left join prices as p on {_ASOF_ON}",
            (7, 27),
            "Unexpected 'as'; expected 'on' or end of line. First `let p = "
            "prices`, then `asof left join p on ...`.",
        ),
        (
            "asof left join price by product_id on orders.ordered_at >= price.valid_from",
            (7, 26),
            "Unexpected 'by'; expected 'on' or end of line. Match keys in `on`: "
            "`on orders.k == price.k and orders.t >= price.t`.",
        ),
        (
            "asof left join price on orders.product_id == price.product_id and\n"
            "        orders.ordered_at >= price.valid_from",
            (7, 70),
            "Unexpected end of line; expected an expression. Write the asof `on` "
            "on one line.",
        ),
        (
            "asof left join price on orders.product_id == price.product_id\n"
            "        and orders.ordered_at >= price.valid_from",
            (8, 9),
            "Unexpected indentation. Write the asof `on` on one line.",
        ),
        (
            "asof left join price on (orders.product_id == price.product_id) and "
            "orders.ordered_at >= price.valid_from",
            (7, 29),
            "This spelling is not accepted by the modern syntax. Write the asof "
            "`on` on one line without parentheses.",
        ),
        (
            "asof left join price on (orders.product_id == price.product_id\n"
            "        and orders.ordered_at >= price.valid_from)",
            (7, 29),
            "This spelling is not accepted by the modern syntax. Write the asof "
            "`on` on one line without parentheses.",
        ),
    ],
    ids=[
        "inner_asof",
        "left_asof",
        "other_kind_asof",
        "no_kind",
        "unknown_kind",
        "capital_kind",
        "no_kind_in_capitals",
        "capital_kind_and_join",
        "as_alias",
        "by_keys",
        "break_after_and",
        "leading_and",
        "parentheses",
        "parentheses_lines",
    ],
)
def test_asof_join_lines_in_another_form_are_refused_with_the_asof_form(
    join: str, position: tuple[int, int], message: str
) -> None:
    let = "" if " as p" in join else "    let price = prices\n"
    source = (
        'shape R:\n    id: Int\nsource orders: R = postgres.table("o")\n'
        'source prices: R = postgres.table("p")\nquery q:\n    from orders\n'
        f"{let}    {join}\n    select id = orders.id\n"
    )
    position = (position[0] + bool(let), position[1])
    found = parse_source(source, path="asof.pietto").diagnostics
    assert [
        (item.code, (item.location.line, item.location.column), item.message)
        for item in found
    ] == [("PIE-P1000", position, message)]


@pytest.mark.parametrize(
    "lines",
    [
        "shape S:\n    {name}:\n",
        "shape S:\n    {name}: Timestamp\n        id: Int\n",
        "shape S:\n    {name} Int\n",
        "query q:\n    from orders\n    select:\n        {name} =\n",
        "query q:\n    from orders\n    select:\n        {name} = orders.id +\n",
        "query q:\n    from orders\n    select:\n        {name} = orders.id as x\n",
        "query q:\n    from orders\n    select:\n        {name} = orders.id by x\n",
        "query q:\n    from orders\n    select:\n        {name} = orders.id\n"
        "            id = orders.id\n",
        "query q:\n    from orders\n    {name}\n    select id = orders.id\n",
        "query q:\n    from orders\n    {name} = 1\n    select id = orders.id\n",
        "query q:\n    {name} = 1\n    from orders\n    select id = orders.id\n",
        "query q:\n    from orders\n    select id = orders.id\n    {name} = 1\n",
        "query q:\n    from orders\n    group by orders.id\n    {name}\n"
        "    select id = orders.id\n",
        "query q:\n    let t:\n        {name}: Int\n        from orders\n"
        "        select id = orders.id\n    from t\n    select id = t.id\n",
    ],
    ids=[
        "field_no_type",
        "field_then_indent",
        "field_no_colon",
        "select_no_value",
        "select_line_break",
        "select_as",
        "select_by",
        "select_then_indent",
        "step_alone",
        "step_assign",
        "before_from",
        "after_select",
        "after_group_by",
        "let_block_before_from",
    ],
)
def test_an_invalid_line_that_names_asof_keeps_the_message_of_any_other_name(
    lines: str,
) -> None:
    def found(name: str) -> list[tuple[str, int, int, str]]:
        source = 'shape R:\n    id: Int\nsource orders: R = postgres.table("o")\n'
        return [
            (item.code, item.location.line, item.location.column, item.message)
            for item in parse_source(
                source + lines.format(name=name), path="asof.pietto"
            ).diagnostics
        ]

    other = found("tick")
    assert other
    assert found("asof") == [
        (
            code,
            line,
            column,
            message.replace("'tick'", "'asof'").replace("let tick", "let asof"),
        )
        for code, line, column, message in other
    ]


@pytest.mark.parametrize("line", ["    {name}\n", "    {name} = 1\n"])
def test_a_capitalized_asof_line_gets_the_keyword_case_hint_as_left_does(
    line: str,
) -> None:
    def found(name: str) -> list[tuple[str, int, int, str]]:
        source = (
            'shape R:\n    id: Int\nsource orders: R = postgres.table("o")\n'
            "query q:\n    from orders\n"
            + line.format(name=name)
            + "    select id = orders.id\n"
        )
        return [
            (item.code, item.location.line, item.location.column, item.message)
            for item in parse_source(source, path="asof.pietto").diagnostics
        ]

    other = found("Tick")
    assert len(other) == 1
    for name in ("Asof", "Left"):
        assert found(name) == [
            (
                code,
                line_number,
                column,
                message.replace("'Tick'", f"'{name}'").split(" A value gets")[0]
                + f" Keywords are lowercase: write `{name.lower()}`.",
            )
            for code, line_number, column, message in other
        ]


@pytest.mark.parametrize(
    "before",
    [
        "    select id = orders.id\n",
        "    let w = window(order by orders.id)\n    where orders.id > 1\n",
    ],
)
def test_an_asof_join_out_of_order_is_a_join_clause_out_of_order(before: str) -> None:
    source = (
        'shape R:\n    id: Int\nsource orders: R = postgres.table("o")\n'
        "query q:\n    from orders\n    let price = orders\n"
        + before
        + "    asof left join price on orders.id >= price.id\n"
        + ("" if "select" in before else "    select id = orders.id\n")
    )
    (found,) = parse_source(source, path="asof.pietto").diagnostics
    assert (found.code, found.message) == (
        "PIE-P1000",
        "Clause `join` is out of order or repeated; " + _ORDER,
    )


def test_parse_source_diagnostics_are_the_public_records() -> None:
    """R-L5-2: ``parse_source(source).diagnostics`` stays public with 0.2.3's
    records (fields, ``repr``, equality, hash, no ordering); the rest of the
    result does not. A lone surrogate in the source reaches the message."""
    warned = parse_source(
        "query q:\n    from t\n    select:\n        x  -- y\n", path="m.pietto"
    )
    refused = parse_source("query q:\n    from t\udc80\n")

    assert type(warned.diagnostics) is tuple and not hasattr(warned, "ast")
    assert [repr(found) for found in warned.diagnostics + refused.diagnostics] == [
        "Diagnostic(code='PIE-P1009', severity=<Severity.WARNING: 'warning'>, "
        "message='`--` is not a comment in Pietto: it is two minus signs, so "
        "`a -- b` is `a - (-b)`; start a comment with `#`, or write `- -b` for "
        "the minus signs', location=SourceLocation(path='m.pietto', line=4, "
        "column=12, end_line=4, end_column=14), suggestion=None)",
        "Diagnostic(code='PIE-P1000', severity=<Severity.ERROR: 'error'>, "
        "message=\"Unexpected '\\udc80'; expected '(' or end of line. Names use "
        'ASCII letters, digits and `_`.", location=SourceLocation(path=None, '
        "line=2, column=11, end_line=None, end_column=None), suggestion=None)",
    ]
    (found,) = warned.diagnostics
    assert found == parser_api.Diagnostic(
        "PIE-P1009",
        parser_api.Severity.WARNING,
        found.message,
        parser_api.SourceLocation("m.pietto", 4, 12, 4, 14),
    )
    assert hash(found) == hash(
        ("PIE-P1009", "warning", found.message, found.location, None)
    )
    assert refused == parse_source("query q:\n    from t\udc80\n")
    with pytest.raises(TypeError):
        _ = found < found  # pyright: ignore[reportOperatorIssue]
