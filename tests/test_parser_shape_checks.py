from __future__ import annotations

from typing import Any

import pytest

from pietto.parser_api import parse_source


@pytest.mark.parametrize(
    "source",
    [
        "shape Order:\n    check :\n        amount >= 0\n",
        "shape Order:\n    check valid_amount\n        amount >= 0\n",
        "shape Order:\n    check valid_amount:\n    amount >= 0\n",
        "shape Order:\n    check valid_amount:\n",
    ],
)
def test_malformed_shape_checks_return_syntax_diagnostic(source: str) -> None:
    result = parse_source(source)

    assert _has_code(result, "PIE-P1000")


def test_shape_check_brace_block_reports_unsupported_brace() -> None:
    result = parse_source(
        "shape Order:\n"
        "    amount: Decimal\n"
        "    check valid_amount {\n"
        "        amount >= 0\n"
        "    }\n"
    )

    assert _has_code(result, "PIE-P1005")


def _has_code(result: Any, code: str) -> bool:
    return any(diagnostic.code == code for diagnostic in result.diagnostics)
