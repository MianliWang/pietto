from __future__ import annotations

from typing import Any


import pytest

from pietto.parser_api import parse_source


@pytest.mark.parametrize(
    "source",
    [
        'source : User is postgres.table("public.users")\n',
        'source users: is postgres.table("public.users")\n',
        'source users User is postgres.table("public.users")\n',
        'source users: User postgres.table("public.users")\n',
        "source users: User =\n",
        'source users: User = postgres.table("public.users") extra\n',
        "source users:\n",
    ],
)
def test_malformed_sources_return_syntax_diagnostic(source: str) -> None:
    result = parse_source(source)

    assert _has_code(result, "PIE-P1000")


def test_unclosed_connector_call_reports_the_open_parenthesis() -> None:
    result = parse_source('source users: User = postgres.table("public.users"\n')

    assert [
        (item.code, item.message, item.location.line, item.location.column)
        for item in result.diagnostics
    ] == [("PIE-P1008", "'(' is never closed.", 1, 36)]


def test_source_rejects_old_postfix_nullability() -> None:
    result = parse_source('source users: User? is postgres.table("public.users")\n')

    assert _has_code(result, "PIE-P1000")


def test_source_brace_block_reports_unsupported_brace() -> None:
    result = parse_source('source users: User = postgres.table("public.users") {\n}\n')

    assert _has_code(result, "PIE-P1005")


def _has_code(result: Any, code: str) -> bool:
    return any(diagnostic.code == code for diagnostic in result.diagnostics)


def test_modern_source_refuses_old_binding_before_ast_normalization() -> None:
    result = parse_source('source users: User is postgres.table("public.users")\n')
    assert len(result.diagnostics) == 1
    diagnostic = result.diagnostics[0]
    assert (diagnostic.location.line, diagnostic.location.column) == (1, 20)
    assert diagnostic.suggestion == "Bind the source with '=' instead of 'is'."


def test_modern_rewrite_diagnostics_keep_all_original_occurrences() -> None:
    result = parse_source(
        "type A = Int nullable ensure value is null\n"
        "type B = Bool ensure true or false\n"
    )
    assert [item.location.line for item in result.diagnostics] == [1, 1, 2, 2]
    assert [item.suggestion for item in result.diagnostics] == [
        "Declare 'type Name = T' and write 'Name | None' where a value may be None.",
        "Write 'is None' or 'is not None'.",
        "Use True.",
        "Use False.",
    ]
    # Text output prints only the message, so it states the same fix.
    assert [item.message for item in result.diagnostics] == [
        "This spelling is not accepted by the modern syntax. Declare 'type Name = T' "
        "and write 'Name | None' where a value may be None.",
        "This spelling is not accepted by the modern syntax. Write 'is None' or "
        "'is not None'.",
        "This spelling is not accepted by the modern syntax. Use True.",
        "This spelling is not accepted by the modern syntax. Use False.",
    ]


@pytest.mark.parametrize(
    ("operator", "suggestion"),
    [
        ("==", "Write 'is None'."),
        ("!=", "Write 'is not None'."),
    ],
)
def test_modern_null_equality_reports_the_matching_null_test_rewrite(
    operator: str, suggestion: str
) -> None:
    result = parse_source(f"type T = Bool ensure value {operator} null\n")

    assert [
        (item.code, item.location.column, item.suggestion)
        for item in result.diagnostics
    ] == [("PIE-P1000", 31, suggestion)]


@pytest.mark.parametrize(
    "source",
    [
        "type T = Bool ensure value == null + 1\n",
        "type T = Bool ensure value == other == null\n",
    ],
)
def test_modern_null_outside_a_single_complete_equality_operand_keeps_literal_hint(
    source: str,
) -> None:
    result = parse_source(source)

    assert [item.suggestion for item in result.diagnostics] == ["Use None."]


@pytest.mark.parametrize(
    ("written", "suggestion"),
    [
        ("1e-4", "Write `0.0001`."),
        ("1.5E+2", "Write `150`."),
        ("2e3", "Write `2000`."),
        (".5", "Write `0.5`."),
        ("5.", "Write `5.0`."),
        (".5e3", "Write `500`."),
        ("5.e-3", "Write `0.0050`."),
        # No number is meant, or none that a Decimal holds.
        ("1e999", None),
        ("1.5.", None),
        (".5e999", None),
        ("5.each", None),
        ("1 e4", None),
    ],
)
def test_a_number_that_the_grammar_refuses_names_its_spelling(
    written: str, suggestion: str | None
) -> None:
    result = parse_source(f"type T = Decimal ensure value > {written}\n")

    assert [(item.code, item.suggestion) for item in result.diagnostics] == [
        ("PIE-P1000", suggestion)
    ]
