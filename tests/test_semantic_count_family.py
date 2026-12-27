from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

from _pietto_sql_mysql_case import mysql_lower
from _pietto_semantic_public import codes, output_types, sql

import pietto.cli as cli
import pietto.sql as sql_api


SOURCE_PREFIX = (
    "enum Status:\n"
    "    active\n"
    "    paused\n"
    "shape Order:\n"
    "    region: Text\n"
    "    status: Text\n"
    "    enum_status: Status\n"
    "    active: Bool\n"
    "    optional_active: Bool | None\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    payload: Json\n"
    "    raw: Bytes\n"
    "    id: UUID\n"
    "    anything: Any | None\n"
)

ACCEPTED_SELECT_BODY = (
    "total = count()\n"
    "        known_amount = count(amount)\n"
    "        qualified_status = count(orders.status)\n"
    "        payloads = count(payload)\n"
    "        raws = count(raw)\n"
    "        ids = count(id)\n"
    "        amount_tax = count(amount + tax)\n"
    "        lowered = count(lower(status))\n"
    "        active_expr = count(active and True)\n"
    "        optional_active_expr = count(active or optional_active)\n"
    "        unique_ids = count_distinct(id)\n"
    "        unique_normalized = count_distinct(lower(trim(status)))"
)

ACCEPTED_ALIASES = (
    "total",
    "known_amount",
    "qualified_status",
    "payloads",
    "raws",
    "ids",
    "amount_tax",
    "lowered",
    "active_expr",
    "optional_active_expr",
    "unique_ids",
    "unique_normalized",
)

EMIT_SQL_KEYS = {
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

POSTGRES_COUNT_FAMILY_FRAGMENTS = (
    'COUNT(*) AS "total"',
    'COUNT("amount") AS "known_amount"',
    'COUNT("orders"."status") AS "qualified_status"',
    'COUNT("payload") AS "payloads"',
    'COUNT("raw") AS "raws"',
    'COUNT("id") AS "ids"',
    'COUNT((CAST("amount" AS bigint) + "tax")) AS "amount_tax"',
    'COUNT(lower("status")) AS "lowered"',
    'COUNT(("active" AND TRUE)) AS "active_expr"',
    'COUNT(("active" OR "optional_active")) AS "optional_active_expr"',
    'COUNT(DISTINCT "id") AS "unique_ids"',
    'COUNT(DISTINCT lower(trim("status"))) AS "unique_normalized"',
)

MYSQL_COUNT_FAMILY_FRAGMENTS = (
    "COUNT(*) AS `total`",
    "COUNT(`amount`) AS `known_amount`",
    "COUNT(`orders`.`status`) AS `qualified_status`",
    "COUNT(`payload`) AS `payloads`",
    "COUNT(`raw`) AS `raws`",
    "COUNT(`id`) AS `ids`",
    "COUNT((`amount` + `tax`)) AS `amount_tax`",
    f"COUNT({mysql_lower('`status`')}) AS `lowered`",
    "COUNT((`active` AND TRUE)) AS `active_expr`",
    "COUNT((`active` OR `optional_active`)) AS `optional_active_expr`",
    "COUNT(DISTINCT `id`) AS `unique_ids`",
    f"COUNT(DISTINCT {mysql_lower('TRIM(`status`)')} COLLATE utf8mb4_0900_bin) AS `unique_normalized`",
)


def test_count_family_accepted_matrix_has_int_non_null_semantic_results() -> None:
    source = _accepted_source("postgres.table")

    assert codes(source) == []
    types = output_types(source, "count_family_matrix")
    assert list(types) == list(ACCEPTED_ALIASES)
    assert set(types.values()) == {("Int", "non_null")}


@pytest.mark.parametrize(
    ("dialect", "connector", "expected_fragments"),
    [
        ("postgres", "postgres.table", POSTGRES_COUNT_FAMILY_FRAGMENTS),
        ("mysql", "mysql.table", MYSQL_COUNT_FAMILY_FRAGMENTS),
    ],
)
def test_count_family_accepted_matrix_sql_fragments_remain_stable(
    dialect: str,
    connector: str,
    expected_fragments: tuple[str, ...],
) -> None:
    (emitted,) = sql(_accepted_source(connector), dialect).values()
    for fragment in expected_fragments:
        assert fragment in emitted


@pytest.mark.parametrize(
    ("dialect", "connector", "expected_fragments"),
    [
        ("postgres", "postgres.table", POSTGRES_COUNT_FAMILY_FRAGMENTS),
        ("mysql", "mysql.table", MYSQL_COUNT_FAMILY_FRAGMENTS),
    ],
)
def test_count_family_cli_json_artifact_success_remains_generic(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    dialect: str,
    connector: str,
    expected_fragments: tuple[str, ...],
) -> None:
    path = _write(
        tmp_path,
        f"{dialect}-count-family-regression-matrix.pietto",
        _accepted_source(connector),
    )

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                dialect,
                "--format=json",
            ]
        )
        == 0
    )

    result = _read_json(capsys)
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    sql = cast(str, artifacts[0]["sql"])

    assert set(result) == EMIT_SQL_KEYS
    assert result["schema_version"] == 1
    assert result["command"] == "emit-sql"
    assert result["ok"] is True
    assert result["path"] == str(path)
    assert result["dialect"] == dialect
    assert result["diagnostics"] == []
    assert result["cli_errors"] == []
    assert result["output"] is None
    assert artifacts[0]["kind"] == "relation"
    assert artifacts[0]["name"] == "count_family_matrix"
    for fragment in expected_fragments:
        assert fragment in sql


@pytest.mark.parametrize(
    ("projection", "expected_code"),
    [
        ("value = count(1)", "PIE-S2315"),
        ('value = count("x")', "PIE-S2315"),
        ("value = count(True)", "PIE-S2315"),
        ("value = count(1 + 2)", "PIE-S2315"),
        ("value = count_if(active)", "PIE-S2103"),
        ("value = count(enum_status)", "PIE-S2314"),
        ("value = count(anything)", "PIE-S2314"),
        ("value = count(amount > 1)", "PIE-S2315"),
        ("value = count(1 <= amount <= 10)", "PIE-S2315"),
        ("value = count(amount is None)", "PIE-S2315"),
        ('value = count(matches(status, "active"))', "PIE-S2315"),
        ("value = count_distinct(amount + tax)", "PIE-S2315"),
        ("value = min(amount % tax)", "PIE-S2315"),
        ("value = max(amount % tax)", "PIE-S2315"),
        ("value = count(count())", "PIE-S2311"),
        (
            "value = count(amount) if any(o.amount > 0 for o in orders) else 1",
            "PIE-S2310",
        ),
    ],
)
def test_count_family_rejected_semantic_matrix_remains_fail_closed(
    projection: str,
    expected_code: str,
) -> None:
    assert codes(_projection_source(projection)) == [expected_code]


def test_projection_aliases_remain_excluded_as_count_argument_leaves() -> None:
    source = _source(
        "postgres.table",
        "subtotal = amount + tax\n        value = count(subtotal + tax)",
    )

    assert codes(source) == ["PIE-S2102"]


@pytest.mark.parametrize(
    "projection",
    [
        "value = count(distinct id)",
        "value = count(amount) filter where amount > 0",
        "value = count(amount) FILTER (WHERE amount > 0)",
    ],
)
def test_sql_style_distinct_and_filter_syntax_remain_unsupported(
    projection: str,
) -> None:
    assert "PIE-P1000" in codes(_projection_source(projection), None)


def test_the_public_mysql_surface_remains_out_of_scope() -> None:
    assert not hasattr(sql_api, "emit_mysql_sql")


def _accepted_source(connector: str) -> str:
    return _source(connector, ACCEPTED_SELECT_BODY)


def _projection_source(projection: str) -> str:
    return _source("postgres.table", projection)


def _source(connector: str, select_body: str) -> str:
    return (
        SOURCE_PREFIX + f'source orders: Order = {connector}("orders")\n'
        "table count_family_matrix:\n"
        "    from orders\n"
        "    select:\n"
        f"        {select_body}\n"
    )


def _read_json(capsys: pytest.CaptureFixture[str]) -> dict[str, object]:
    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.startswith("{")
    assert captured.out.endswith("}\n")
    assert captured.out.count("\n") == 1
    result = json.loads(captured.out)
    assert isinstance(result, dict)
    return cast(dict[str, object], result)


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path
