from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest

import pietto.cli as cli
from pietto.parser_api import parse_source


VALID_SOURCE_PREFIX = (
    "shape Order:\n"
    "    id: Int\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    status: Text\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize(
    "body",
    [
        (
            "    from orders\n"
            "    where amount > 0\n"
            "\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        amount\n"
        ),
        (
            "    from orders\n"
            "    group by:\n"
            "        status\n"
            "\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        status\n"
        ),
        (
            "    from orders\n"
            "    select:\n"
            "        amount\n"
            "\n"
            "    let gross = amount + tax\n"
        ),
        (
            "    from orders\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total_amount = sum(amount)\n"
            "    having:\n"
            "        total_amount > 0\n"
            "\n"
            "    let gross = amount + tax\n"
        ),
        (
            "    from orders\n"
            "    select:\n"
            "        amount\n"
            "    order by:\n"
            "        amount\n"
            "\n"
            "    let gross = amount + tax\n"
        ),
        (
            "    from orders\n"
            "    select:\n"
            "        amount\n"
            "    limit 10\n"
            "\n"
            "    let gross = amount + tax\n"
        ),
    ],
)
def test_misplaced_let_blocks_are_parser_errors(body: str) -> None:
    result = parse_source(f"query bad:\n{body}", path="bad_let.pietto")

    assert _has_code(result, "PIE-P1000")


@pytest.mark.parametrize(
    "body",
    [
        ("    from orders\n    let:\n    select:\n        amount\n"),
        ("    from orders\n\n    let amount AS gross\n    select:\n        amount\n"),
        (
            "    from orders\n"
            "\n"
            "    let (gross, net) = amount\n"
            "    select:\n"
            "        amount\n"
        ),
        (
            "    from orders\n"
            "\n"
            "    let gross, net = amount\n"
            "    select:\n"
            "        amount\n"
        ),
        (
            "    from orders\n"
            "\n"
            "    let gross = net = amount\n"
            "    select:\n"
            "        amount\n"
        ),
        (
            "    from orders\n"
            "\n"
            "    let gross: Int = amount\n"
            "    select:\n"
            "        amount\n"
        ),
    ],
)
def test_rejected_let_binding_shapes_are_parser_errors(body: str) -> None:
    result = parse_source(f"query bad:\n{body}", path="bad_binding.pietto")

    assert _has_code(result, "PIE-P1000")


def test_cli_check_accepts_supported_parsed_let(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source_path = tmp_path / "with_let.pietto"
    source_path.write_text(
        VALID_SOURCE_PREFIX
        + "query enriched_orders:\n"
        + "    from orders\n"
        + "    let gross = amount + tax\n"
        + "    select:\n"
        + "        amount\n",
        encoding="utf-8",
    )

    exit_code = cli.main(["check", str(source_path)])
    captured = capsys.readouterr()

    assert exit_code == 0
    assert captured.err == ""
    assert f"OK: {source_path}" in captured.out


def _has_code(result: Any, code: str) -> bool:
    return any(diagnostic.code == code for diagnostic in result.diagnostics)
