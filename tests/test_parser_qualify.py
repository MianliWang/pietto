from __future__ import annotations

from pathlib import Path

import pytest

from pietto.parser_api import parse_source


REPO_ROOT = Path(__file__).resolve().parents[1]
GRAMMAR = REPO_ROOT / "grammar/Pietto.g4"


def _parse(source: str):
    return parse_source(source, path="phase63-slice11.pietto")


MINIMAL_PREFIX = """shape Row:
    item: Int
    qualify: Int
source rows: Row = postgres.table("rows")
"""


@pytest.mark.parametrize(
    "body",
    (
        "    qualify:\n        item > 0\n    qualify:\n        item < 10\n",
        "    qualify:\n        item > 0\n    having:\n        item > 0\n",
        "    order by:\n        item\n    qualify:\n        item > 0\n",
        "    limit 1\n    qualify:\n        item > 0\n",
        "    qualify:\n",
        "    qualify:\n        row_number() window named\n",
    ),
)
def test_qualify_clause_order_empty_duplicate_and_hidden_named_are_parser_negative(
    body: str,
) -> None:
    parsed = _parse(
        MINIMAL_PREFIX + "query bad:\n    from rows\n    select:\n        item\n" + body
    )
    assert parsed.diagnostics and parsed.diagnostics[0].code == "PIE-P1000"


@pytest.mark.parametrize(
    "body",
    (
        "    where row_number() window(\n        order by\n            item)\n",
        "    let bad = row_number() window(order by item)\n",
        "    group by:\n        row_number() window(\n            order by\n                item)\n",
    ),
)
def test_global_expression_contexts_still_reject_window_expression(body: str) -> None:
    parsed = _parse(
        MINIMAL_PREFIX + "query bad:\n"
        "    from rows\n" + body + "    select:\n"
        "        item\n"
    )
    assert parsed.diagnostics and parsed.diagnostics[0].code == "PIE-P1000"


def test_scope_kernel_generated_and_contract_boundaries_are_static() -> None:
    grammar = GRAMMAR.read_text(encoding="utf-8")
    assert "primaryExpression\n    : qualifyWindowExpression" not in grammar
    assert grammar.count("qualifyWindowExpression") == 2
    assert "qualifyWindowExpression\n    : dottedName callSuffix" in grammar


@pytest.mark.parametrize("operator", ("and", "or"))
def test_a_qualify_block_line_cannot_start_with_and_or_or(operator: str) -> None:
    parsed = _parse(
        MINIMAL_PREFIX + "query ranked:\n"
        "    from rows\n"
        "    select:\n"
        "        item\n"
        "    qualify:\n"
        "        row_number() window(order by item) <= 3\n"
        f"        {operator} item > 0\n"
    )
    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in parsed.diagnostics
    ] == [
        (
            "PIE-P1000",
            11,
            9,
            "A condition line cannot start with `and` or `or`; the lines of a "
            "condition block are joined with `and`, and parentheses continue one "
            "condition across lines.",
        )
    ]


_WINDOW_CALL_ROWS = (
    'shape R:\n    a: Int\n    b: Bool\nsource r: R = postgres.table("r")\n'
    "query q:\n    from r\n    select:\n        a\n"
)


def test_a_window_call_inside_a_window_calls_arguments_names_the_two_queries() -> None:
    result = parse_source(
        _WINDOW_CALL_ROWS
        + "    qualify:\n        f(lag(a) window(order by a)) window(order by a) > 1\n"
    )

    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in result.diagnostics
    ] == [
        (
            "PIE-P1000",
            10,
            18,
            "A window call cannot stand in another window call: name the inner one in a "
            "query, and use that name in a query that reads the first with `from`.",
        )
    ]
