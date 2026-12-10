from __future__ import annotations

from typing import Any


import pytest

from pietto.parser_api import parse_source


@pytest.mark.parametrize(
    "source",
    [
        "constraint (x: Int) -> Bool:\n    x > 0\n",
        "constraint positive x: Int -> Bool:\n    x > 0\n",
        "constraint positive(x) -> Bool:\n    return x > 0\n",
        "constraint positive(x: Int) Bool:\n    return x > 0\n",
        "constraint positive(x: Int) -> :\n    return x > 0\n",
        "constraint positive(x: Int) -> Bool\n    return x > 0\n",
        "constraint positive(x: Int) -> Bool:\nx > 0\n",
        "constraint positive(x: Int) -> Bool:\n",
    ],
)
def test_malformed_constraints_return_syntax_diagnostic(source: str) -> None:
    result = parse_source(source)

    assert _has_code(result, "PIE-P1000")


def test_constraint_brace_block_reports_unsupported_brace() -> None:
    result = parse_source("constraint c() -> Bool {\n    return True\n}\n")

    assert _has_code(result, "PIE-P1005")


def test_constraint_one_line_body_returns_on_the_header_line() -> None:
    one_line = parse_source("constraint positive(x: Int) -> Bool: return x > 0\n")
    block = parse_source("constraint positive(x: Int) -> Bool:\n    return x > 0\n")

    assert one_line.diagnostics == block.diagnostics == ()


def test_constraint_one_line_body_starts_with_return() -> None:
    result = parse_source("constraint positive(x: Int) -> Bool: x > 0\n")

    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in result.diagnostics
    ] == [("PIE-P1000", 1, 38, "Unexpected 'x'; expected 'return' or end of line.")]


def test_constraint_rejects_multiple_body_expressions() -> None:
    result = parse_source(
        "constraint positive(x: Int) -> Bool:\n    return x > 0\n    x < 10\n"
    )

    assert _has_code(result, "PIE-P1000")


def test_a_constraint_block_body_nests_as_deep_as_the_other_expressions() -> None:
    # Its `return` is taken by its own token, so the depth that every position
    # accepts (tests/test_parser_diagnostics.py) is left to the expression.
    result = parse_source(
        "constraint c(a: Int) -> Bool:\n    return " + "-" * 314 + "a\n"
    )

    # The minus signs are written together, so they warn once that `--` is
    # no comment (PIE-P1009).
    assert [item.code for item in result.diagnostics] == ["PIE-P1009"]


@pytest.mark.parametrize("body", ["return and True", "return.size > 1"])
def test_a_constraint_body_reading_the_name_return_keeps_its_refusal(
    body: str,
) -> None:
    result = parse_source(f"constraint c(return: Bool) -> Bool:\n    {body}\n")

    assert [
        (
            item.code,
            item.location.line,
            item.location.column,
            item.message,
            item.suggestion,
        )
        for item in result.diagnostics
    ] == [
        (
            "PIE-P1000",
            2,
            5,
            "This spelling is not accepted by the modern syntax. "
            "Add 'return' before the body expression.",
            "Add 'return' before the body expression.",
        )
    ]


def _has_code(result: Any, code: str) -> bool:
    return any(diagnostic.code == code for diagnostic in result.diagnostics)
