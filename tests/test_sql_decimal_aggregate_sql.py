from __future__ import annotations

import importlib.util
from collections.abc import Callable
from pathlib import Path
from types import ModuleType
from typing import cast

import pytest

import _pietto_cli_public as cli_public


REPO_ROOT = Path(__file__).resolve().parents[1]
GOLDEN_ROOT = REPO_ROOT / "tests" / "fixtures" / "golden"
CHECK_GOLDENS_PATH = REPO_ROOT / "scripts" / "check_goldens.py"

POSTGRES_INPUT = Path("tests/fixtures/phase24/postgres_decimal_aggregate.pietto")
MYSQL_INPUT = Path("tests/fixtures/phase24/mysql_decimal_aggregate.pietto")
POSTGRES_GROUPED_INPUT = Path(
    "tests/fixtures/phase24/postgres_grouped_decimal_aggregate.pietto"
)
MYSQL_GROUPED_INPUT = Path(
    "tests/fixtures/phase24/mysql_grouped_decimal_aggregate.pietto"
)
POSTGRES_GOLDEN = "emit_sql_decimal_aggregate.sql"
MYSQL_GOLDEN = "emit_mysql_decimal_aggregate.sql"
POSTGRES_GROUPED_GOLDEN = "emit_sql_grouped_decimal_aggregate.sql"
MYSQL_GROUPED_GOLDEN = "emit_mysql_grouped_decimal_aggregate.sql"

DECIMAL_SQL_CASES: tuple[
    tuple[Path, str, str, str],
    ...,
] = (
    (POSTGRES_INPUT, POSTGRES_GOLDEN, "postgres", "decimal_order_stats"),
    (MYSQL_INPUT, MYSQL_GOLDEN, "mysql", "decimal_order_stats"),
    (
        POSTGRES_GROUPED_INPUT,
        POSTGRES_GROUPED_GOLDEN,
        "postgres",
        "decimal_order_stats_by_status",
    ),
    (
        MYSQL_GROUPED_INPUT,
        MYSQL_GROUPED_GOLDEN,
        "mysql",
        "decimal_order_stats_by_status",
    ),
)
PHASE24_DECIMAL_SQL_GOLDENS = {
    POSTGRES_GOLDEN,
    MYSQL_GOLDEN,
    POSTGRES_GROUPED_GOLDEN,
    MYSQL_GROUPED_GOLDEN,
}


@pytest.mark.parametrize(
    ("input_path", "golden_name", "dialect", "artifact_name"),
    DECIMAL_SQL_CASES,
)
def test_direct_backend_decimal_aggregate_sql_matches_reviewed_golden(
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
    ("golden_name", "expected_fragments"),
    [
        (
            POSTGRES_GOLDEN,
            (
                'SUM("amount") AS "total_amount"',
                'SUM("orders"."amount") AS "total_amount_qualified"',
                'AVG("amount") AS "average_amount"',
                'AVG("orders"."amount") AS "average_amount_qualified"',
                'MIN("amount") AS "smallest_amount"',
                'MIN("orders"."amount") AS "smallest_amount_qualified"',
                'MAX("amount") AS "largest_amount"',
                'MAX("orders"."amount") AS "largest_amount_qualified"',
            ),
        ),
        (
            MYSQL_GOLDEN,
            (
                "SUM(`amount`) AS `total_amount`",
                "SUM(`orders`.`amount`) AS `total_amount_qualified`",
                "AVG(`amount`) AS `average_amount`",
                "AVG(`orders`.`amount`) AS `average_amount_qualified`",
                "MIN(`amount`) AS `smallest_amount`",
                "MIN(`orders`.`amount`) AS `smallest_amount_qualified`",
                "MAX(`amount`) AS `largest_amount`",
                "MAX(`orders`.`amount`) AS `largest_amount_qualified`",
            ),
        ),
        (
            POSTGRES_GROUPED_GOLDEN,
            (
                'SUM("amount") AS "total_amount"',
                'AVG("amount") AS "average_amount"',
                'MIN("amount") AS "smallest_amount"',
                'MAX("orders"."amount") AS "largest_amount"',
                "GROUP BY",
                '    "status"',
            ),
        ),
        (
            MYSQL_GROUPED_GOLDEN,
            (
                "SUM(`amount`) AS `total_amount`",
                "AVG(`amount`) AS `average_amount`",
                "MIN(`amount`) AS `smallest_amount`",
                "MAX(`orders`.`amount`) AS `largest_amount`",
                "GROUP BY",
                "    `status`",
            ),
        ),
    ],
)
def test_decimal_aggregate_goldens_lock_no_cast_function_shape(
    golden_name: str,
    expected_fragments: tuple[str, ...],
) -> None:
    sql = _golden_text(golden_name)

    for fragment in expected_fragments:
        assert fragment in sql
    assert "CAST(" not in sql
    assert "::" not in sql


def test_phase24_decimal_aggregate_goldens_are_registered_and_audited() -> None:
    goldens = _check_goldens()
    sql_fixtures = cast(frozenset[str], getattr(goldens, "SQL_FIXTURES"))
    fixture_inputs = cast(
        dict[str, tuple[str, ...]],
        getattr(goldens, "FIXTURE_INPUTS"),
    )
    reference_tests = cast(tuple[Path, ...], getattr(goldens, "REFERENCE_TESTS"))
    audit = cast(Callable[[Path], tuple[str, ...]], getattr(goldens, "audit"))

    assert PHASE24_DECIMAL_SQL_GOLDENS <= sql_fixtures
    assert fixture_inputs[POSTGRES_GOLDEN] == (POSTGRES_INPUT.as_posix(),)
    assert fixture_inputs[MYSQL_GOLDEN] == (MYSQL_INPUT.as_posix(),)
    assert fixture_inputs[POSTGRES_GROUPED_GOLDEN] == (
        POSTGRES_GROUPED_INPUT.as_posix(),
    )
    assert fixture_inputs[MYSQL_GROUPED_GOLDEN] == (MYSQL_GROUPED_INPUT.as_posix(),)
    assert Path("tests/test_sql_decimal_aggregate_sql.py") in reference_tests
    assert audit(REPO_ROOT) == ()


def _check_goldens() -> ModuleType:
    spec = importlib.util.spec_from_file_location(
        "pietto_phase24_decimal_check_goldens",
        CHECK_GOLDENS_PATH,
    )
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _golden_text(name: str) -> str:
    return (GOLDEN_ROOT / name).read_text(encoding="utf-8")


def _golden_bytes(name: str) -> bytes:
    return (GOLDEN_ROOT / name).read_bytes()


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.
