from __future__ import annotations

from pathlib import Path

import pytest

from pietto.parser_api import parse_source


@pytest.mark.parametrize(
    "body",
    [
        "    select:\n        id\n",
        "    from input_relation\n",
        "    from input_relation\n    select:\n",
        "    from input_relation\n    select:\n        alias =\n",
    ],
)
def test_table_and_query_malformed_body_diagnostics_are_consistent(
    body: str,
) -> None:
    path = Path("examples/relations/malformed.pietto")
    table_result = parse_source(f"table broken:\n{body}", path=path)
    query_result = parse_source(f"query broken:\n{body}", path=path)
    assert table_result.diagnostics == query_result.diagnostics
    assert table_result.diagnostics
    assert all(
        diagnostic.code == "PIE-P1000"
        and diagnostic.severity.value == "error"
        and diagnostic.location.path == str(path)
        for diagnostic in table_result.diagnostics
    )


@pytest.mark.parametrize("kind", ["table", "query"])
@pytest.mark.parametrize(
    "clause",
    [
        "    join accounts on row.account_id == accounts.id\n",
        "    having count(id) > 1\n",
        "    order by id\n",
        "    window recent\n",
        "    expect:\n        id is not null\n",
        "    union other_relation\n",
    ],
)
def test_relations_reject_not_yet_supported_clauses(
    kind: str,
    clause: str,
) -> None:
    result = parse_source(
        f"{kind} projected:\n    from input_relation\n{clause}    select:\n        id\n"
    )

    assert any(diagnostic.code == "PIE-P1000" for diagnostic in result.diagnostics)


@pytest.mark.parametrize(
    "source",
    [
        (
            "query q:\n    let a:\n        let b:\n            from r\n"
            "            select:\n                id\n        from b\n"
            "        select:\n            id\n    from a\n    select:\n        id\n"
        ),
        (
            "query q:\n    from d:\n        from r\n        select:\n"
            "            id\n    select:\n        id\n"
        ),
        (
            "query q:\n    query a:\n        from r\n        select:\n"
            "            id\n    from a\n    select:\n        id\n"
        ),
        "query q:\n    capture r\n    from r\n    select:\n        id\n",
        (
            "query q:\n    let a:\n        from r\n        capture r\n"
            "        select:\n            id\n    from a\n    select:\n        id\n"
        ),
        (
            "query q:\n    let a:\n        capture a, b\n        from r\n"
            "        select:\n            id\n    from a\n    select:\n        id\n"
        ),
        (
            "query q:\n    from r\n    let a:\n        from r\n"
            "        select:\n            id\n    select:\n        id\n"
        ),
    ],
    ids=[
        "nested_let",
        "inline_from_block",
        "local_query_declaration",
        "capture_in_top_level_body",
        "capture_after_let_from",
        "capture_list",
        "let_relation_after_from",
    ],
)
def test_unapproved_relation_block_spellings_are_syntax_errors(source: str) -> None:
    result = parse_source(source)

    assert any(item.code == "PIE-P1000" for item in result.diagnostics)


@pytest.mark.parametrize("kind", ["table", "query"])
def test_typed_values_body_has_rows_or_a_zero_row_header(kind: str) -> None:
    for source in (
        "query q:\n    values():\n        1\n",
        "query q:\n    values:\n        1\n",
        "query q:\n    values(id: Int):\n",
        "query q:\n    values(id: Int):\n        1,\n",
    ):
        result = parse_source(source)
        assert any(item.code == "PIE-P1000" for item in result.diagnostics)


def test_table_function_from_keeps_its_call_and_binding_apart() -> None:
    # A call needs its binding, and only FROM reads one: a JOIN reads a let.
    for body, at, message in (
        (
            "    from generate_series(1)\n",
            (2, 28),
            "Unexpected end of line; expected 'as'.",
        ),
        (
            "    from rows\n"
            "    inner join generate_series(1, 3, 1) as n on n == rows.id\n",
            (3, 31),
            "Unexpected '('.",
        ),
    ):
        refused = parse_source(f"query q:\n{body}    select:\n        n\n")
        assert [
            (d.code, (d.location.line, d.location.column), d.message)
            for d in refused.diagnostics
        ] == [("PIE-P1000", at, message)]


# Python-style layout: header-line suites, comma lists, condition blocks and
# implicit line joining build the long form's AST; only spans differ.
def _query(body: str) -> str:
    return "query q:\n    from orders\n" + body


LAYOUT_REJECTIONS = {
    "trailing_comma": (
        _query("    select id\n    order by a, b,\n"),
        "A trailing comma does not continue a list on the next line; remove the comma.",
        4,
        18,
    ),
    "header_line_then_block": (
        _query("    select id\n        name\n"),
        "This clause already has its content on the header line after ':'; "
        "an indented block cannot follow it.",
        4,
        9,
    ),
    "condition_header_line_then_block": (
        _query("    where a\n        b\n    select id\n"),
        "A `where` condition ends with its line; write one condition per line "
        "in a `where:` block, or continue a condition inside parentheses.",
        4,
        9,
    ),
    "where_line_then_block": (
        _query("    where a\n        and b\n    select id\n"),
        "A `where` condition ends with its line; write one condition per line "
        "in a `where:` block, or continue a condition inside parentheses.",
        4,
        9,
    ),
    "window_item_on_header_line": (
        _query(
            "    let w = window(\n        order by id)\n    select n = row_number() window w\n"
        ),
        "A window item must be on its own line in a `select:` block.",
        5,
        12,
    ),
    "window_item_after_other_items": (
        _query(
            "    select:\n"
            "        id, n = row_number() window(\n"
            "            order by id)\n"
        ),
        "Unexpected 'window'; expected ',' or end of line. A window call is a "
        "whole `select:` item on a line of its own.",
        4,
        30,
    ),
    "condition_line_starts_with_and": (
        _query("    where:\n        a\n        and b\n    select id\n"),
        "A condition line cannot start with `and` or `or`; the lines of a "
        "condition block are joined with `and`, and parentheses continue one "
        "condition across lines.",
        5,
        9,
    ),
    "condition_line_starts_with_or": (
        _query("    group by a\n    select a\n    having:\n        or a\n"),
        "A condition line cannot start with `and` or `or`; the lines of a "
        "condition block are joined with `and`, and parentheses continue one "
        "condition across lines.",
        6,
        9,
    ),
    "ordinal_group_by": (
        _query("    group by region, 1\n    select region\n"),
        "Ordinal GROUP BY expressions are not supported.",
        3,
        22,
    ),
}


@pytest.mark.parametrize(
    "case", sorted(LAYOUT_REJECTIONS), ids=sorted(LAYOUT_REJECTIONS)
)
def test_python_style_layout_mistakes_have_targeted_messages(case: str) -> None:
    source, message, line, column = LAYOUT_REJECTIONS[case]
    result = parse_source(source, path="layout.pietto")
    assert [
        (item.code, item.message, item.location.line, item.location.column)
        for item in result.diagnostics
    ] == [("PIE-P1000", message, line, column)]


@pytest.mark.parametrize(
    ("body", "line", "column", "message"),
    (
        ("    where:\n    select id\n", 4, 5, "Expected an indented block after ':'."),
        ("    select a = b = c\n", 3, 18, "Unexpected '='."),
        ("    select:\n", 3, 12, "Expected an indented block after ':'."),
        ("    select id\n    order by a,, b\n", 4, 16, "Unexpected ','."),
        (
            "    select id\n    order by ,\n",
            4,
            14,
            "Unexpected ','. A clause lists its items on its header line, or in "
            "an indented block after ':'.",
        ),
    ),
)
def test_malformed_python_style_layouts_stay_syntax_errors(
    body: str, line: int, column: int, message: str
) -> None:
    result = parse_source(_query(body))
    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in result.diagnostics
    ] == [("PIE-P1000", line, column, message)]
