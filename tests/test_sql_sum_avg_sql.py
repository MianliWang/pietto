from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

import _pietto_cli_public as cli_public
import pietto.cli as cli

REPO_ROOT = Path(__file__).resolve().parents[1]
GOLDEN_ROOT = REPO_ROOT / "tests" / "fixtures" / "golden"
POSTGRES_INPUT = Path("tests/fixtures/phase20/postgres_sum_avg_aggregate.pietto")
MYSQL_INPUT = Path("tests/fixtures/phase20/mysql_sum_avg_aggregate.pietto")
POSTGRES_GOLDEN = "emit_sql_sum_avg_aggregate.sql"
MYSQL_GOLDEN = "emit_mysql_sum_avg_aggregate.sql"


@pytest.mark.parametrize(
    ("input_path", "dialect", "golden_name"),
    [
        (POSTGRES_INPUT, "postgres", POSTGRES_GOLDEN),
        (MYSQL_INPUT, "mysql", MYSQL_GOLDEN),
    ],
)
def test_cli_text_sum_avg_sql_matches_reviewed_golden(
    input_path: Path,
    dialect: str,
    golden_name: str,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    monkeypatch.chdir(REPO_ROOT)

    assert cli.main(["emit-sql", str(input_path), "--dialect", dialect]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.encode("utf-8") == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("input_path", "dialect", "golden_name"),
    [
        (POSTGRES_INPUT, "postgres", POSTGRES_GOLDEN),
        (MYSQL_INPUT, "mysql", MYSQL_GOLDEN),
    ],
)
def test_cli_json_sum_avg_sql_success_preserves_v1_shape(
    input_path: Path,
    dialect: str,
    golden_name: str,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    monkeypatch.chdir(REPO_ROOT)

    assert (
        cli.main(
            [
                "emit-sql",
                str(input_path),
                "--dialect",
                dialect,
                "--format",
                "json",
            ]
        )
        == 0
    )

    result = _read_json(capsys)

    assert set(result) == {
        "schema_version",
        "command",
        "ok",
        "path",
        "dialect",
        "diagnostics",
        "cli_errors",
        "artifacts",
        "output",
    }
    assert result["schema_version"] == 1
    assert result["command"] == "emit-sql"
    assert result["ok"] is True
    assert result["dialect"] == dialect
    assert result["diagnostics"] == []
    assert result["cli_errors"] == []
    assert result["output"] is None
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert artifacts == [
        {
            "kind": "relation",
            "name": "paid_order_stats",
            "sql": _golden_sql(golden_name),
        }
    ]


@pytest.mark.parametrize(
    ("input_path", "dialect", "golden_name"),
    [
        (POSTGRES_INPUT, "postgres", POSTGRES_GOLDEN),
        (MYSQL_INPUT, "mysql", MYSQL_GOLDEN),
    ],
)
def test_cli_json_sum_avg_sql_output_writes_exact_sql(
    input_path: Path,
    dialect: str,
    golden_name: str,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    output_path = tmp_path / f"{dialect}-sum-avg.sql"
    monkeypatch.chdir(REPO_ROOT)

    assert (
        cli.main(
            [
                "emit-sql",
                str(input_path),
                "--dialect",
                dialect,
                "--format",
                "json",
                "--output",
                str(output_path),
            ]
        )
        == 0
    )

    result = _read_json(capsys)

    assert result["ok"] is True
    assert result["diagnostics"] == []
    assert result["output"] == {"path": str(output_path), "written": True}
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert artifacts[0]["sql"] == _golden_sql(golden_name)
    assert output_path.read_bytes() == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("select_body", "expected_code"),
    [
        ("        revenue = sum(1)\n", "PIE-S2315"),
        ("        average = avg(1)\n", "PIE-S2315"),
        ("        revenue = sum(status)\n", "PIE-S2314"),
        ("        average = avg(status)\n", "PIE-S2314"),
        ("        revenue = sum(avg(amount))\n", "PIE-S2311"),
        ("        revenue = sum(amount) if True else 1\n", "PIE-S2310"),
        ("        status\n        revenue = sum(amount)\n", "PIE-S2312"),
    ],
)
def test_invalid_sum_avg_shapes_stop_before_sql_without_artifacts(
    select_body: str,
    expected_code: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = tmp_path / "invalid-sum-avg.pietto"
    path.write_text(
        "shape Order:\n"
        "    status: Text\n"
        "    amount: Int\n"
        "    price: Decimal\n"
        'source orders: Order = postgres.table("orders")\n'
        "table paid_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"{select_body}",
        encoding="utf-8",
    )

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format",
                "json",
            ]
        )
        == 1
    )

    result = _read_json(capsys)
    diagnostics = cast(list[dict[str, object]], result["diagnostics"])
    codes = [diagnostic["code"] for diagnostic in diagnostics]

    assert result["ok"] is False
    assert codes == [expected_code]
    assert "PIE-B1000" not in codes
    assert result["artifacts"] == []


_MYSQL_READINGS = (
    "shape Reading:\n"
    "    id: Int\n"
    "    station: Int\n"
    "    level: Float | None\n"
    "    hits: Int\n"
    "\n"
    'source readings: Reading = mysql.table("readings")\n'
    "\n"
)


def test_mysql_float_totals_fail_where_mysql_reads_an_overflow_as_zero(
    tmp_path: Path,
) -> None:
    # MySQL 8.4 gives an overflowed DOUBLE SUM or AVG to the client as 0.0, and `* 1e0` raises
    # error 1690 for it; inside an expression the guarded total is one operand. avg(Int)
    # cannot overflow and keeps its SQL.
    path = cli_public.source(
        tmp_path,
        _MYSQL_READINGS + "query station_levels:\n"
        "    from readings\n"
        "    group by station\n"
        "    select:\n"
        "        station\n"
        "        total = sum(level)\n"
        "        share = 2.0 / sum(level)\n"
        "        lowered = -avg(level)\n"
        "        mean_hits = avg(hits)\n"
        "        lowest = min(level)\n"
        "    having total > 1.0\n"
        "    order by total desc\n",
    )

    run = cli_public.run("emit-sql", path, "--dialect", "mysql")

    assert (run.code, run.err) == (0, b"")
    assert run.text == (
        "-- station_levels\n"
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
        "    `station` AS `station`,\n"
        "    SUM(`level`) * 1e0 AS `total`,\n"
        "    2.0 / (SUM(`level`) * 1e0) AS `share`,\n"
        "    -(AVG(`level`) * 1e0) AS `lowered`,\n"
        "    AVG(CAST(`hits` AS DOUBLE)) AS `mean_hits`,\n"
        "    MIN(`level`) AS `lowest`\n"
        "FROM `readings`\n"
        "GROUP BY\n"
        "    `station`\n"
        "HAVING\n"
        "    (SUM(`level`) * 1e0) > 1.0\n"
        "ORDER BY\n"
        "    SUM(`level`) * 1e0 DESC;\n"
    )


@pytest.mark.parametrize("function", ["sum", "avg"])
def test_mysql_float_window_total_is_refused(function: str, tmp_path: Path) -> None:
    # Over a window MySQL 8.4 keeps an overflowed DOUBLE total at the largest DOUBLE, which no
    # guard can tell from a value; PostgreSQL raises SQLSTATE 22003 and emits it.
    query = (
        "query running:\n"
        "    from readings\n"
        "    select:\n"
        "        id\n"
        f"        total = {function}(level) window(order by id)\n"
    )
    path = cli_public.source(tmp_path, _MYSQL_READINGS + query)

    run = cli_public.run("emit-sql", path, "--dialect", "mysql", "--format", "json")

    assert run.code == 1
    assert run.codes == ["PIE-B1000"]
    assert run.json["artifacts"] == []
    assert run.json["diagnostics"][0]["message"] == (
        "MySQL SQL emission is not implemented for RelationIR: running. MySQL clamps the "
        f"running total of a Float {function} over a window at the largest DOUBLE instead of "
        "failing; no MySQL form of it exists yet"
    )
    postgres = cli_public.source(
        tmp_path,
        _MYSQL_READINGS.replace("mysql.table", "postgres.table") + query,
        "postgres.pietto",
    )
    run = cli_public.run("emit-sql", postgres, "--dialect", "postgres")
    assert (run.code, run.err) == (0, b"")
    assert (
        f'{function.upper()}("level") OVER (ORDER BY "id" ASC) AS "total"' in run.text
    )


def test_mysql_windows_of_other_totals_keep_their_sql(tmp_path: Path) -> None:
    path = cli_public.source(
        tmp_path,
        _MYSQL_READINGS + "query running:\n"
        "    from readings\n"
        "    select:\n"
        "        id\n"
        "        lowest = min(level) window(order by id)\n"
        "        mean_hits = avg(hits) window(order by id)\n"
        "        hit_total = sum(hits) window(order by id)\n",
    )

    run = cli_public.run("emit-sql", path, "--dialect", "mysql")

    assert (run.code, run.err) == (0, b"")
    assert run.text == (
        "-- running\n"
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
        "    `id` AS `id`,\n"
        "    MIN(`level`) OVER (ORDER BY `id` ASC) AS `lowest`,\n"
        "    AVG(CAST(`hits` AS DOUBLE)) OVER (ORDER BY `id` ASC) AS `mean_hits`,\n"
        "    SUM(`hits`) OVER (ORDER BY `id` ASC) AS `hit_total`\n"
        "FROM `readings`;\n"
    )


def _golden_text(name: str) -> str:
    return (GOLDEN_ROOT / name).read_text(encoding="utf-8")


def _golden_sql(name: str) -> str:
    """The SQL of a one-artifact golden, without its `--` name line and `;`."""

    return _golden_text(name).split("\n", 1)[1].removesuffix(";\n")


def _golden_bytes(name: str) -> bytes:
    return (GOLDEN_ROOT / name).read_bytes()


def _read_json(capsys: pytest.CaptureFixture[str]) -> dict[str, object]:
    captured = capsys.readouterr()
    assert captured.err == ""
    return cast(dict[str, object], json.loads(captured.out))
