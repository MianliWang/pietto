from __future__ import annotations

from typing import Any


import pytest

from pietto.parser_api import parse_source


@pytest.mark.parametrize(
    "source",
    [
        "shape User:\n    index on email\n",
        "shape User:\n    index user_email_idx email\n",
        "shape User:\n    index user_email_idx on\n",
        "shape User:\n    user_email_idx = index(, email)\n",
        "shape User:\n    user_email_idx = index(email,)\n",
        "shape User:\n    user_email_idx = index(email,, tenant_id)\n",
        "shape User:\n    user_email_idx = index(email tenant_id)\n",
        "shape User:\n    user_email_idx = index(email when)\n",
        "shape User:\n    lower_email_idx = index(lower(email))\n",
        "shape User:\n    user_email_idx = index(email using btree)\n",
        "shape User:\n    user_email_idx = index(email include tenant_id)\n",
        "shape User:\n    user_email_idx = index(email desc)\n",
    ],
)
def test_malformed_shape_indexes_return_syntax_diagnostic(source: str) -> None:
    result = parse_source(source)

    assert _has_code(result, "PIE-P1000")


def test_shape_index_rejects_old_postfix_nullability() -> None:
    result = parse_source(
        "shape User:\n    email: Email?\n    user_email_idx = index(email)\n"
    )

    assert _has_code(result, "PIE-P1000")


def test_shape_index_brace_block_reports_unsupported_brace() -> None:
    result = parse_source(
        "shape User:\n    email: Email\n    user_email_idx = index(email) {\n    }\n"
    )

    assert _has_code(result, "PIE-P1005")


def _has_code(result: Any, code: str) -> bool:
    return any(diagnostic.code == code for diagnostic in result.diagnostics)
