from __future__ import annotations

from typing import Any


import pytest

from pietto.parser_api import parse_source


@pytest.mark.parametrize(
    "source",
    [
        "shape User:\n    unique on email\n",
        "shape User:\n    unique user_email email\n",
        "shape User:\n    unique user_email on\n",
        "shape User:\n    user_email = unique(, email)\n",
        "shape User:\n    user_email = unique(email,)\n",
        "shape User:\n    user_email = unique(email,, tenant_id)\n",
        "shape User:\n    user_email = unique(email tenant_id)\n",
        "shape User:\n    unique email\n",
    ],
)
def test_malformed_shape_uniques_return_syntax_diagnostic(source: str) -> None:
    result = parse_source(source)

    assert _has_code(result, "PIE-P1000")


def test_shape_unique_rejects_old_postfix_nullability() -> None:
    result = parse_source(
        "shape User:\n    email: Email?\n    user_email = unique(email)\n"
    )

    assert _has_code(result, "PIE-P1000")


def test_shape_unique_brace_block_reports_unsupported_brace() -> None:
    result = parse_source(
        "shape User:\n    email: Email\n    user_email = unique(email) {\n    }\n"
    )

    assert _has_code(result, "PIE-P1005")


def _has_code(result: Any, code: str) -> bool:
    return any(diagnostic.code == code for diagnostic in result.diagnostics)
