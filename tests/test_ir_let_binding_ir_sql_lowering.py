from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

from pietto import cli


SOURCE_PREFIX = (
    "shape Order:\n"
    "    id: Int\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    status: Text\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize(
    ("body", "expected_code"),
    [
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        smallest = min(gross + 1)\n",
            "PIE-S2315",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        gross\n"
            "    select:\n"
            "        status\n"
            "        total = sum(amount)\n",
            "PIE-S2318",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total = sum(amount)\n"
            "    having:\n"
            "        gross > 0\n",
            "PIE-S2324",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total = sum(amount)\n"
            "    order by:\n"
            "        gross\n",
            "PIE-S2321",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    select:\n"
            "        amount\n"
            "    limit gross\n",
            "PIE-S2307",
        ),
        (
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    let net = orders.gross\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2102",
        ),
        (
            # Two `let` of one name: the modern query-name normalizer refuses
            # the second before any semantic check runs.
            "    from orders\n"
            "    let gross = amount + tax\n"
            "    let gross = amount - tax\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2604",
        ),
        (
            "    from orders\n    let amount = tax\n    select:\n        amount\n",
            "PIE-S2329",
        ),
        (
            "    from orders\n"
            "    let gross = gross + tax\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
        ),
        (
            "    from orders\n"
            "    let gross = net + tax\n"
            "    let net = amount\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
        ),
        (
            "    from orders\n"
            "    let gross = net\n"
            "    let net = gross\n"
            "    select:\n"
            "        amount\n",
            "PIE-S2330",
        ),
        (
            "    from orders\n"
            "    select:\n"
            "        gross = amount + tax\n"
            "        net = gross - 5\n",
            "PIE-S2102",
        ),
    ],
)
def test_unsupported_let_cases_fail_closed_without_sql_artifacts(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    expected_code: str,
) -> None:
    source_path = _write_source(tmp_path, "unsupported.pietto", "query bad:\n" + body)

    exit_code = cli.main(
        [
            "emit-sql",
            str(source_path),
            "--dialect",
            "postgres",
            "--format",
            "json",
        ]
    )
    captured = capsys.readouterr()
    document = json.loads(captured.out)
    diagnostics = cast(list[dict[str, object]], document["diagnostics"])
    codes = [diagnostic["code"] for diagnostic in diagnostics]

    assert exit_code == 1
    assert captured.err == ""
    assert document["ok"] is False
    assert document["artifacts"] == []
    assert expected_code in codes
    assert "PIE-S2328" not in codes


def _write_source(tmp_path: Path, filename: str, relation_source: str) -> Path:
    path = tmp_path / filename
    path.write_text(SOURCE_PREFIX + relation_source, encoding="utf-8")
    return path
