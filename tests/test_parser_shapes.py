from __future__ import annotations

from typing import Any


import pytest

from pietto.parser_api import parse_source


@pytest.mark.parametrize(
    "source",
    [
        "shape :\n    id: UUID\n",
        "shape User\n    id: UUID\n",
        "shape User:\nid: UUID\n",
        "shape User:\n    : UUID\n",
        "shape User:\n    id UUID\n",
        "shape User:\n    id:\n",
        "shape User:\n",
        "shape User:\n    id: UUID not\n",
        "shape User:\n    id: UUID None\n",
        "shape User:\n    id: UUID | None not null\n",
        "shape User:\n    id: UUID?\n",
        "shape User:\n    id: UUID @\n",
        'shape User:\n    id: UUID @pii("yes")\n',
        "shape User:\n    id: UUID ensure\n",
        "shape User:\n    id: UUID derive\n",
        "shape User:\n    id: UUID derive normalize(id) derive normalize(id)\n",
        "shape User:\n    id: UUID @pii derive normalize(id)\n",
    ],
)
def test_malformed_shapes_return_syntax_diagnostic(source: str) -> None:
    result = parse_source(source)

    assert _has_code(result, "PIE-P1000")


def test_unclosed_derive_call_reports_the_open_parenthesis() -> None:
    result = parse_source("shape User:\n    id: UUID derive normalize(\n")

    assert [
        (item.code, item.message, item.location.line, item.location.column)
        for item in result.diagnostics
    ] == [("PIE-P1008", "'(' is never closed.", 2, 30)]


def test_shape_brace_block_reports_unsupported_brace() -> None:
    result = parse_source("shape User {\n    id: UUID\n}\n")

    assert _has_code(result, "PIE-P1005")


def test_shape_field_derive_brace_block_reports_unsupported_brace() -> None:
    result = parse_source(
        "shape User:\n"
        "    email_norm: Text derive normalized_email(email) {\n"
        "        email\n"
        "    }\n"
    )

    assert _has_code(result, "PIE-P1005")


def _has_code(result: Any, code: str) -> bool:
    return any(diagnostic.code == code for diagnostic in result.diagnostics)


SOFT_KEYWORD_FIELD_NAMES = (
    "type",
    "source",
    "mode",
    "index",
    "limit",
    "check",
    "unique",
    "from",
    "where",
    "select",
    "table",
    "query",
    "on",
    "is",
    "when",
    "shape",
    "enum",
    "constraint",
    "derive",
    "ensure",
    "pietto",
    "dialect",
    "encoding",
    "loose",
    "checked",
    "strict",
)


@pytest.mark.parametrize(
    "name", ("and", "or", "not", "None", "True", "False", "like", "between", "window")
)
def test_operator_literal_and_window_words_stay_reserved_field_names(
    name: str,
) -> None:
    result = parse_source(f"shape Row:\n    {name}: Text\n")
    assert {item.code for item in result.diagnostics} == {"PIE-P1000"}
