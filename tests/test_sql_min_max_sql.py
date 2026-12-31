from __future__ import annotations

import importlib.util
import json
from collections.abc import Callable
from pathlib import Path
from types import ModuleType
from typing import cast

import pytest

import _pietto_cli_public as cli_public
from _pietto_sql_emission_document import MYSQL_HINT

import pietto.cli as cli

REPO_ROOT = Path(__file__).resolve().parents[1]
GOLDEN_ROOT = REPO_ROOT / "tests" / "fixtures" / "golden"
CHECK_GOLDENS_PATH = REPO_ROOT / "scripts" / "check_goldens.py"

POSTGRES_INPUT = Path("tests/fixtures/phase22/postgres_min_max_aggregate.pietto")
MYSQL_INPUT = Path("tests/fixtures/phase22/mysql_min_max_aggregate.pietto")
POSTGRES_GROUPED_INPUT = Path(
    "tests/fixtures/phase22/postgres_grouped_min_max_aggregate.pietto"
)
MYSQL_GROUPED_INPUT = Path(
    "tests/fixtures/phase22/mysql_grouped_min_max_aggregate.pietto"
)
POSTGRES_GOLDEN = "emit_sql_min_max_aggregate.sql"
MYSQL_GOLDEN = "emit_mysql_min_max_aggregate.sql"
POSTGRES_GROUPED_GOLDEN = "emit_sql_grouped_min_max_aggregate.sql"
MYSQL_GROUPED_GOLDEN = "emit_mysql_grouped_min_max_aggregate.sql"

MIN_MAX_CLI_CASES: tuple[tuple[Path, str, str, str], ...] = (
    (POSTGRES_INPUT, "postgres", POSTGRES_GOLDEN, "order_extremes"),
    (MYSQL_INPUT, "mysql", MYSQL_GOLDEN, "order_extremes"),
    (
        POSTGRES_GROUPED_INPUT,
        "postgres",
        POSTGRES_GROUPED_GOLDEN,
        "order_extremes_by_status",
    ),
    (
        MYSQL_GROUPED_INPUT,
        "mysql",
        MYSQL_GROUPED_GOLDEN,
        "order_extremes_by_status",
    ),
)

HISTORICAL_SQL_CASES: tuple[tuple[Path, str, str], ...] = (
    (
        Path("tests/fixtures/phase19/postgres_count_aggregate.pietto"),
        "emit_sql_count_aggregate.sql",
        "postgres",
    ),
    (
        Path("tests/fixtures/phase19/mysql_count_aggregate.pietto"),
        "emit_mysql_count_aggregate.sql",
        "mysql",
    ),
    (
        Path("tests/fixtures/phase20/postgres_sum_avg_aggregate.pietto"),
        "emit_sql_sum_avg_aggregate.sql",
        "postgres",
    ),
    (
        Path("tests/fixtures/phase20/mysql_sum_avg_aggregate.pietto"),
        "emit_mysql_sum_avg_aggregate.sql",
        "mysql",
    ),
)


@pytest.mark.parametrize(
    ("input_path", "golden_name", "dialect", "artifact_name"),
    [
        (POSTGRES_INPUT, POSTGRES_GOLDEN, "postgres", "order_extremes"),
        (MYSQL_INPUT, MYSQL_GOLDEN, "mysql", "order_extremes"),
        (
            POSTGRES_GROUPED_INPUT,
            POSTGRES_GROUPED_GOLDEN,
            "postgres",
            "order_extremes_by_status",
        ),
        (
            MYSQL_GROUPED_INPUT,
            MYSQL_GROUPED_GOLDEN,
            "mysql",
            "order_extremes_by_status",
        ),
    ],
)
def test_direct_backend_min_max_sql_matches_reviewed_golden(
    input_path: Path,
    golden_name: str,
    dialect: str,
    artifact_name: str,
) -> None:
    run = cli_public.run("emit-sql", input_path, "--dialect", dialect, cwd=REPO_ROOT)

    assert (run.code, run.err) == (0, b"")
    assert run.text.startswith(f"-- {artifact_name}\n")
    assert run.out == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("input_path", "dialect", "golden_name", "artifact_name"),
    MIN_MAX_CLI_CASES,
)
def test_cli_text_min_max_sql_matches_reviewed_golden(
    input_path: Path,
    dialect: str,
    golden_name: str,
    artifact_name: str,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    del artifact_name
    monkeypatch.chdir(REPO_ROOT)

    assert cli.main(["emit-sql", str(input_path), "--dialect", dialect]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.encode("utf-8") == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("input_path", "dialect", "golden_name", "artifact_name"),
    MIN_MAX_CLI_CASES,
)
def test_cli_json_min_max_sql_success_preserves_v1_shape(
    input_path: Path,
    dialect: str,
    golden_name: str,
    artifact_name: str,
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
    assert result["path"] == str(input_path)  # the platform's spelling
    assert result["dialect"] == dialect
    assert result["diagnostics"] == []
    assert result["cli_errors"] == []
    assert result["output"] is None
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert artifacts == [
        {
            "kind": "relation",
            "name": artifact_name,
            "sql": _golden_sql(golden_name),
        }
    ]
    assert set(artifacts[0]) == {"kind", "name", "sql"}
    sql = cast(str, artifacts[0]["sql"])
    assert "MIN" in sql
    assert "MAX" in sql


@pytest.mark.parametrize(
    ("input_path", "dialect", "golden_name", "artifact_name"),
    MIN_MAX_CLI_CASES,
)
def test_cli_json_min_max_sql_output_writes_exact_sql(
    input_path: Path,
    dialect: str,
    golden_name: str,
    artifact_name: str,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    output_path = tmp_path / f"{dialect}-{artifact_name}.sql"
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
    assert result["cli_errors"] == []
    assert result["output"] == {"path": str(output_path), "written": True}
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert artifacts[0]["name"] == artifact_name
    assert artifacts[0]["sql"] == _golden_sql(golden_name)
    assert output_path.read_bytes() == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("golden_name", "expected_fragments"),
    [
        (
            POSTGRES_GOLDEN,
            (
                'MIN("amount") AS "smallest_amount"',
                'MAX("score") + 0 AS "highest_score"',
                'MIN("orders"."order_date") AS "first_order_date"',
                'MAX("orders"."created_at") AS "latest_created_at"',
            ),
        ),
        (
            MYSQL_GOLDEN,
            (
                "MIN(COALESCE(`amount`)) AS `smallest_amount`",
                "MAX(COALESCE(`score`)) + 0 AS `highest_score`",
                "MIN(COALESCE(`orders`.`order_date`)) AS `first_order_date`",
                "MAX(COALESCE(`orders`.`created_at`)) AS `latest_created_at`",
            ),
        ),
        (
            POSTGRES_GROUPED_GOLDEN,
            (
                'MIN("amount") AS "smallest_amount"',
                'MAX("created_at") AS "latest_created_at"',
                "GROUP BY",
            ),
        ),
        (
            MYSQL_GROUPED_GOLDEN,
            (
                "MIN(`amount`) AS `smallest_amount`",
                "MAX(`created_at`) AS `latest_created_at`",
                "GROUP BY",
            ),
        ),
    ],
)
def test_min_max_goldens_lock_extrema_function_and_qualification_shape(
    golden_name: str,
    expected_fragments: tuple[str, ...],
) -> None:
    sql = _golden_text(golden_name)

    for fragment in expected_fragments:
        assert fragment in sql


@pytest.mark.parametrize(("input_path", "golden_name", "dialect"), HISTORICAL_SQL_CASES)
def test_historical_count_sum_avg_sql_goldens_remain_byte_stable(
    input_path: Path,
    golden_name: str,
    dialect: str,
) -> None:
    run = cli_public.run("emit-sql", input_path, "--dialect", dialect, cwd=REPO_ROOT)

    assert (run.code, run.err) == (0, b"")
    assert run.out == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("dialect", "connector"),
    [
        ("postgres", "postgres.table"),
        ("mysql", "mysql.table"),
    ],
)
@pytest.mark.parametrize(
    ("case_name", "select_body", "expected_code"),
    [
        ("unsupported_type", "        value = max(status)\n", "PIE-S2314"),
        (
            "expression_argument",
            "        value = min(amount % amount)\n",
            "PIE-S2315",
        ),
    ],
)
def test_invalid_min_max_emit_sql_json_output_fails_before_sql_without_writing(
    dialect: str,
    connector: str,
    case_name: str,
    select_body: str,
    expected_code: str,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source_path = tmp_path / f"{dialect}-{case_name}.pietto"
    output_path = tmp_path / f"{dialect}-{case_name}.sql"
    output_path.write_text("existing SQL\n", encoding="utf-8")
    source_path.write_text(
        _invalid_min_max_source(connector, select_body),
        encoding="utf-8",
    )
    monkeypatch.chdir(REPO_ROOT)

    assert (
        cli.main(
            [
                "emit-sql",
                str(source_path),
                "--dialect",
                dialect,
                "--format",
                "json",
                "--output",
                str(output_path),
            ]
        )
        == 1
    )

    result = _read_json(capsys)
    diagnostics = cast(list[dict[str, object]], result["diagnostics"])
    codes = [diagnostic["code"] for diagnostic in diagnostics]

    assert result["ok"] is False
    assert result["artifacts"] == []
    assert result["cli_errors"] == []
    assert result["output"] == {"path": str(output_path), "written": False}
    assert output_path.read_text(encoding="utf-8") == "existing SQL\n"
    assert codes == [expected_code]
    assert expected_code.startswith("PIE-S")
    assert "PIE-B1000" not in codes


@pytest.mark.parametrize(
    ("connector", "dialect", "quote"),
    [
        ("postgres.table", "postgres", '"'),
        ("mysql.table", "mysql", "`"),
    ],
)
@pytest.mark.parametrize("grouped", [False, True])
def test_min_max_of_a_let_name_is_written_as_its_value(
    connector: str, dialect: str, quote: str, grouped: bool, tmp_path: Path
) -> None:
    """PL.48 (3): a single file accepts `min` and `max` of a whole `let` name
    of an `Int`, `Float`, `Decimal`, `Date` or `Timestamp` value, as a
    project does, and inlines the value."""

    (artifact,) = _emitted(
        tmp_path,
        "shape Order:\n    status: Text\n    amount: Int\n    score: Float\n"
        "    price: Decimal(9, 2)\n    placed: Date | None\n    seen: Timestamp\n"
        f'source orders: Order = {connector}("orders")\n'
        "table order_extremes:\n    from orders\n"
        "    let doubled = amount * 2\n    let rate = score\n    let cost = price\n"
        "    let day = placed\n    let stamp = seen\n"
        + ("    group by:\n        status\n" if grouped else "")
        + "    select:\n"
        + ("        status\n" if grouped else "")
        + "        high = max(doubled)\n        low = min(rate)\n"
        "        top = max(cost)\n        first = min(day)\n"
        "        last = max(stamp)\n",
        dialect,
    )

    def q(name: str) -> str:
        return f"{quote}{name}{quote}"

    amount = 'CAST("amount" AS bigint)' if dialect == "postgres" else q("amount")
    select = f"SELECT {MYSQL_HINT}" if dialect == "mysql" else "SELECT"
    key = shown = q("status")
    if dialect == "mysql":
        key, shown = f"{key} COLLATE utf8mb4_0900_bin", f"ANY_VALUE({key})"
    assert artifact["sql"] == (
        f"{select}\n"
        + (f"    {shown} AS {q('status')},\n" if grouped else "")
        + f"    MAX(({amount} * 2)) AS {q('high')},\n"
        f"    MIN({q('score')}) + 0 AS {q('low')},\n"
        f"    MAX({q('price')}) AS {q('top')},\n"
        f"    MIN({q('placed')}) AS {q('first')},\n"
        f"    MAX({q('seen')}) AS {q('last')}\n"
        f"FROM {q('orders')}" + (f"\nGROUP BY\n    {key}" if grouped else "")
    )


def test_postgresql_min_max_of_an_integer_let_value_is_bigint(tmp_path: Path) -> None:
    """PostgreSQL types `MAX(5)` as integer, whose `*` and `+` fail beyond 32
    bits, so the argument is cast, as a widened operand is. Before the cast:
    `MAX(5) * 1000000000`, `integer out of range`."""

    (artifact,) = _emitted(
        tmp_path,
        "shape Order:\n    amount: Int\n    flag: Bool\n"
        'source orders: Order = postgres.table("orders")\n'
        "table order_extremes:\n    from orders\n"
        "    let five = 5\n    let pick = 5 if flag else 6\n    select:\n"
        "        high = max(five) * 1000000000\n"
        "        low = min(pick) + 2147483647\n        top = max(amount)\n",
        "postgres",
    )

    assert artifact["sql"] == (
        "SELECT\n"
        '    MAX(CAST(5 AS bigint)) * 1000000000 AS "high",\n'
        '    MIN(CAST(CASE WHEN "flag" THEN 5 ELSE 6 END AS bigint)) + 2147483647'
        ' AS "low",\n'
        '    MAX("amount") AS "top"\n'
        'FROM "orders"'
    )


def test_mysql_max_of_a_timestamp_date_trunc_is_datetime6(tmp_path: Path) -> None:
    """A Timestamp is `DATETIME(6)` on MySQL, so its `date_trunc` is cast to
    it. Before: `MAX(TIMESTAMP(...))`, a `DATETIME` without fractional
    seconds digits."""

    (artifact,) = _emitted(
        tmp_path,
        "shape Order:\n    seen: Timestamp\n"
        'source orders: Order = mysql.table("orders")\n'
        "table order_extremes:\n    from orders\n"
        '    let start = date_trunc("month", seen)\n    select:\n'
        "        last = max(start)\n",
        "mysql",
    )

    assert artifact["sql"] == (
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
        "    MAX(CAST(TIMESTAMP(DATE_SUB(DATE(`seen`), INTERVAL"
        " (DAYOFMONTH(`seen`) - 1) DAY)) AS DATETIME(6))) AS `last`\n"
        "FROM `orders`"
    )


def test_phase22_min_max_goldens_are_registered_and_audited() -> None:
    goldens = _check_goldens()
    sql_fixtures = cast(frozenset[str], getattr(goldens, "SQL_FIXTURES"))
    fixture_inputs = cast(
        dict[str, tuple[str, ...]],
        getattr(goldens, "FIXTURE_INPUTS"),
    )
    reference_tests = cast(tuple[Path, ...], getattr(goldens, "REFERENCE_TESTS"))
    audit = cast(Callable[[Path], tuple[str, ...]], getattr(goldens, "audit"))

    assert {
        POSTGRES_GOLDEN,
        MYSQL_GOLDEN,
        POSTGRES_GROUPED_GOLDEN,
        MYSQL_GROUPED_GOLDEN,
    } <= sql_fixtures
    assert fixture_inputs[POSTGRES_GOLDEN] == (POSTGRES_INPUT.as_posix(),)
    assert fixture_inputs[MYSQL_GOLDEN] == (MYSQL_INPUT.as_posix(),)
    assert fixture_inputs[POSTGRES_GROUPED_GOLDEN] == (
        POSTGRES_GROUPED_INPUT.as_posix(),
    )
    assert fixture_inputs[MYSQL_GROUPED_GOLDEN] == (MYSQL_GROUPED_INPUT.as_posix(),)
    assert Path("tests/test_sql_min_max_sql.py") in reference_tests
    assert audit(REPO_ROOT) == ()


def _invalid_min_max_source(connector: str, select_body: str) -> str:
    return (
        "shape Order:\n"
        "    status: Text\n"
        "    amount: Int\n"
        f'source orders: Order = {connector}("orders")\n'
        "table order_extremes:\n"
        "    from orders\n"
        "    select:\n"
        f"{select_body}"
    )


def _check_goldens() -> ModuleType:
    spec = importlib.util.spec_from_file_location(
        "pietto_phase22_check_goldens",
        CHECK_GOLDENS_PATH,
    )
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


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
    document = json.loads(captured.out)
    assert isinstance(document, dict)
    return cast(dict[str, object], document)


def _emitted(directory: Path, source: str, dialect: str) -> list[dict[str, str]]:
    """The artifacts of `pietto emit-sql --format json`, which must succeed cleanly."""
    run = cli_public.emit_sql(directory, source, dialect, "--format", "json")
    assert (run.code, run.json["diagnostics"]) == (0, []), run.out
    return run.json["artifacts"]


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.
