from __future__ import annotations

from typing import Any


import pytest

from pietto.parser_api import parse_source


@pytest.mark.parametrize(
    "source",
    [
        "derive (x: Text) -> Text:\n    x\n",
        "derive normalized x: Text -> Text:\n    x\n",
        "derive normalized(x) -> Text:\n    return x\n",
        "derive normalized(x: Text) Text:\n    return x\n",
        "derive normalized(x: Text) -> :\n    return x\n",
        "derive normalized(x: Text) -> Text\n    return x\n",
        "derive normalized(x: Text) -> Text:\nx\n",
        "derive normalized(x: Text) -> Text:\n",
    ],
)
def test_malformed_derives_return_syntax_diagnostic(source: str) -> None:
    result = parse_source(source)

    assert _has_code(result, "PIE-P1000")


def test_derive_one_line_body_returns_on_the_header_line() -> None:
    result = parse_source("derive successor(x: Int) -> Int: return x + 1\n")
    missing = parse_source("derive successor(x: Int) -> Int: x + 1\n")

    assert result.diagnostics == ()
    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in missing.diagnostics
    ] == [("PIE-P1000", 1, 34, "Unexpected 'x'; expected 'return' or end of line.")]


def test_derive_rejects_multiple_body_expressions() -> None:
    result = parse_source(
        "derive normalize(x: Text) -> Text:\n    return trim(x)\n    lower(x)\n"
    )

    assert _has_code(result, "PIE-P1000")


def test_derive_brace_block_reports_unsupported_brace() -> None:
    result = parse_source(
        "derive normalize(x: Text) -> Text {\n    return trim(x)\n}\n"
    )

    assert _has_code(result, "PIE-P1005")


def _has_code(result: Any, code: str) -> bool:
    return any(diagnostic.code == code for diagnostic in result.diagnostics)


@pytest.mark.parametrize(
    ("source", "line", "column", "message"),
    (
        ("def f() -> Int: 1\n", 1, 17, "Unexpected '1'."),
        (
            "def f() -> Int:\n    1\n",
            2,
            5,
            "Unexpected '1'; expected 'return' or end of line.",
        ),
        (
            "def f() -> Int:\n    return 1\n    return 2\n",
            3,
            5,
            "Unexpected 'return'; expected end of block.",
        ),
        ("def f():\n    return 1\n", 1, 8, "Unexpected ':'."),
        ("def f -> Int: return 1\n", 1, 7, "Unexpected '->'."),
    ),
)
def test_def_bodies_are_exactly_one_return(
    source: str, line: int, column: int, message: str
) -> None:
    result = parse_source(source)

    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in result.diagnostics
    ] == [("PIE-P1000", line, column, message)]


_ADD_RETURN = "Add 'return' before the body expression."


# `return` is also a name.  A block body reads it as the keyword when the rest
# of the body is an expression, and otherwise as a name, which the modern
# syntax refuses; a body that neither reading fits reports its first token
# that neither accepts.
@pytest.mark.parametrize(
    ("body", "column", "message", "suggestion"),
    [
        (
            "return * 2",
            5,
            "This spelling is not accepted by the modern syntax. " + _ADD_RETURN,
            _ADD_RETURN,
        ),
        (
            "return",
            5,
            "This spelling is not accepted by the modern syntax. " + _ADD_RETURN,
            _ADD_RETURN,
        ),
        (
            "return(1, 2)",
            5,
            "This spelling is not accepted by the modern syntax. " + _ADD_RETURN,
            _ADD_RETURN,
        ),
        ("return - a b", 16, "Unexpected 'b'.", None),
    ],
)
def test_a_block_body_reading_the_name_return_keeps_its_refusal(
    body: str, column: int, message: str, suggestion: str | None
) -> None:
    result = parse_source(f"derive d(return: Int, a: Int) -> Int:\n    {body}\n")

    assert [
        (item.code, item.location.line, item.location.column, item.message)
        for item in result.diagnostics
    ] == [("PIE-P1000", 2, column, message)]
    assert [item.suggestion for item in result.diagnostics] == [suggestion]
