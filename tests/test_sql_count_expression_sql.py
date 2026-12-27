from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_sql_mysql_case import mysql_lower
import _pietto_cli_public as cli_public

BASE_SHAPE = (
    "shape Order:\n"
    "    region: Text\n"
    "    status: Text\n"
    "    active: Bool\n"
    "    optional_active: Bool | None\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    score: Float\n"
    "    weight: Float\n"
)


@pytest.mark.parametrize(
    ("projection", "expected_postgres", "expected_mysql"),
    [
        (
            "amount_tax = count(amount + tax)",
            'COUNT((CAST("amount" AS bigint) + "tax"))',
            "COUNT((`amount` + `tax`))",
        ),
        (
            "amount_one = count(amount + 1)",
            'COUNT((CAST("amount" AS bigint) + 1))',
            "COUNT((`amount` + 1))",
        ),
        (
            "positive_amount = count(+amount)",
            'COUNT((+"amount"))',
            "COUNT((+`amount`))",
        ),
        (
            "modulo_amount = count(amount % tax)",
            'COUNT((CAST("amount" AS bigint) % "tax"))',
            "COUNT((CASE WHEN `tax` = 0 AND `amount` IS NOT NULL "
            "THEN CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED) ELSE "
            "`amount` % `tax` END))",
        ),
        (
            "weighted = count(score * weight)",
            'COUNT(("score" * "weight"))',
            "COUNT((CASE WHEN (`score` * `weight`) = 0 AND `score` <> 0"
            " AND `weight` <> 0 THEN CAST(9223372036854775807 AS SIGNED)"
            " + CAST(1 AS SIGNED) ELSE `score` * `weight` END))",
        ),
        (
            "lowered = count(lower(status))",
            'COUNT(lower("status"))',
            f"COUNT({mysql_lower('`status`')})",
        ),
        (
            "trimmed = count(trim(status))",
            'COUNT(trim("status"))',
            "COUNT(TRIM(`status`))",
        ),
        (
            "length_status = count(len(status))",
            'COUNT(CAST(length("status") AS bigint))',
            "COUNT(CHAR_LENGTH(`status`))",
        ),
        (
            "active_count = count(active and True)",
            'COUNT(("active" AND TRUE))',
            "COUNT((`active` AND TRUE))",
        ),
        (
            "optional_active_count = count(active or optional_active)",
            'COUNT(("active" OR "optional_active"))',
            "COUNT((`active` OR `optional_active`))",
        ),
    ],
)
def test_direct_renderers_render_count_expression_arguments(
    projection: str,
    expected_postgres: str,
    expected_mysql: str,
    tmp_path: Path,
) -> None:
    alias = projection.split(" = ")[0]

    assert _emit(tmp_path, _source("postgres.table", projection), "postgres") == [
        f'SELECT\n    {expected_postgres} AS "{alias}"\nFROM "orders"'
    ]
    assert _emit(tmp_path, _source("mysql.table", projection), "mysql") == [
        f"SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    {expected_mysql} AS `{alias}`\nFROM `orders`"
    ]


@pytest.mark.parametrize(
    ("connector", "dialect", "expected_sql"),
    [
        (
            "postgres.table",
            "postgres",
            "SELECT\n"
            '    "region" AS "region",\n'
            '    COUNT((CAST("amount" AS bigint) + "tax")) AS "amount_tax",\n'
            '    COUNT(lower("status")) AS "lowered",\n'
            '    COUNT(("active" OR "optional_active")) AS "active_count"\n'
            'FROM "orders"\n'
            "GROUP BY\n"
            '    "region"',
        ),
        (
            "mysql.table",
            "mysql",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
            "    ANY_VALUE(`region`) AS `region`,\n"
            "    COUNT((`amount` + `tax`)) AS `amount_tax`,\n"
            f"    COUNT({mysql_lower('`status`')}) AS `lowered`,\n"
            "    COUNT((`active` OR `optional_active`)) AS `active_count`\n"
            "FROM `orders`\n"
            "GROUP BY\n"
            "    `region` COLLATE utf8mb4_0900_bin",
        ),
    ],
)
def test_backends_emit_grouped_count_expression_sql(
    connector: str,
    dialect: str,
    expected_sql: str,
    tmp_path: Path,
) -> None:
    source = _source(
        connector,
        "region\n"
        "        amount_tax = count(amount + tax)\n"
        "        lowered = count(lower(status))\n"
        "        active_count = count(active or optional_active)",
        grouped=True,
    )

    assert _emit(tmp_path, source, dialect) == [expected_sql]


@pytest.mark.parametrize(
    ("projection", "expected_code"),
    [
        ("value = count(1)", "PIE-S2315"),
        ('value = count("x")', "PIE-S2315"),
        ("value = count(True)", "PIE-S2315"),
        ("value = count(1 + 2)", "PIE-S2315"),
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
        ("value = count_if(active)", "PIE-S2103"),
    ],
)
def test_deferred_count_family_forms_stop_before_sql(
    projection: str,
    expected_code: str,
    tmp_path: Path,
) -> None:
    source = _source("postgres.table", projection)

    check = cli_public.check(tmp_path, source)
    assert check.code == 1
    assert _error_codes(check.json) == [expected_code]

    emit = cli_public.emit_sql(tmp_path, source, "postgres", "--format", "json")
    assert emit.code == 1
    assert _error_codes(emit.json) == [expected_code]
    assert emit.json["artifacts"] == []


def _source(
    connector: str,
    projections: str,
    *,
    grouped: bool = False,
) -> str:
    group_by = "    group by:\n        region\n" if grouped else ""
    return (
        BASE_SHAPE + f'source orders: Order = {connector}("orders")\n'
        "table order_counts:\n"
        "    from orders\n"
        f"{group_by}"
        "    select:\n"
        f"        {projections}\n"
    )


def _emit(tmp_path: Path, source: str, dialect: str) -> list[str]:
    run = cli_public.emit_sql(tmp_path, source, dialect, "--format", "json")
    assert (run.code, run.err) == (0, b""), run.out
    return [artifact["sql"] for artifact in run.json["artifacts"]]


def _error_codes(payload: dict[str, list[dict[str, str]]]) -> list[str]:
    return [
        diagnostic["code"]
        for diagnostic in payload["diagnostics"]
        if diagnostic["severity"] == "error"
    ]
