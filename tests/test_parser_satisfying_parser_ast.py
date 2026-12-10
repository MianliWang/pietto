from __future__ import annotations

from typing import Any

import pytest

from pietto.parser_api import parse_source


@pytest.mark.parametrize(
    "body",
    [
        (
            "    from orders\n"
            "    having:\n"
            "        total_amount > 1000\n"
            "    select:\n"
            "        total_amount = sum(amount)\n"
        ),
        (
            "    from orders\n"
            "    select:\n"
            "        total_amount = sum(amount)\n"
            "    having:\n"
            "        total_amount > 1000\n"
            "    having:\n"
            "        total_amount < 5000\n"
        ),
        "    from orders\n    select:\n        total_amount\n    having:\n",
    ],
)
def test_invalid_satisfying_shapes_are_parser_errors(body: str) -> None:
    result = parse_source(f"query bad:\n{body}", path="satisfying.pietto")

    assert _has_code(result, "PIE-P1000")


def _has_code(result: Any, code: str) -> bool:
    return any(diagnostic.code == code for diagnostic in result.diagnostics)
