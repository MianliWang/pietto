from __future__ import annotations

from pathlib import Path

import pytest

from pietto import cli


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_cli_emit_sql_succeeds_for_grouped_ir(
    dialect: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    connector = "postgres.table" if dialect == "postgres" else "mysql.table"
    path = tmp_path / f"grouped-{dialect}.pietto"
    path.write_text(
        _grouped_source(
            connector=connector,
            group_keys=("status",),
            select_body="        status\n        total = count()\n",
        ),
        encoding="utf-8",
    )

    assert (
        cli.main(["emit-sql", str(path), "--dialect", dialect, "--format", "json"]) == 0
    )

    captured = capsys.readouterr()
    assert captured.err == ""
    assert '"ok": true' in captured.out
    assert '"diagnostics": []' in captured.out
    assert "GROUP BY" in captured.out


def _grouped_source(
    *,
    connector: str,
    group_keys: tuple[str, ...],
    select_body: str,
) -> str:
    keys = "".join(f"        {key}\n" for key in group_keys)
    return (
        _prefix(connector) + "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        f"{keys}"
        "    select:\n"
        f"{select_body}"
    )


def _prefix(connector: str) -> str:
    return (
        "shape Order:\n"
        "    status: Text\n"
        "    region: Text | None\n"
        "    amount: Int\n"
        "    score: Float\n"
        f'source orders: Order = {connector}("orders")\n'
    )
