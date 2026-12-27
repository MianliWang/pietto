from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_sql_mysql_case import mysql_lower
import _pietto_cli_public as cli_public

SOURCE_SHAPE = (
    "shape Order:\n"
    "    region: Text\n"
    "    status: Text\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    score: Float\n"
    "    weight: Float\n"
)


@pytest.mark.parametrize(
    ("connector", "dialect", "expected_order", "forbidden_order_sql"),
    [
        ("postgres.table", "postgres", '    "region" ASC', '"total"'),
        (
            "mysql.table",
            "mysql",
            "    ANY_VALUE(`orders`.`region`) COLLATE utf8mb4_0900_bin ASC",
            "`total`",
        ),
    ],
)
def test_grouped_order_by_bare_group_key_output_renders_field_expression(
    connector: str,
    dialect: str,
    expected_order: str,
    forbidden_order_sql: str,
    tmp_path: Path,
) -> None:
    sql = _emit(
        tmp_path,
        _grouped_source(
            connector,
            projections=("region", "total = count()"),
            order_items=("region asc",),
        ),
        dialect,
    )

    order_by = _order_by_clause(sql)
    assert order_by == expected_order
    assert forbidden_order_sql not in order_by


@pytest.mark.parametrize(
    ("connector", "dialect", "expected_order", "forbidden_order_sql"),
    [
        (
            "postgres.table",
            "postgres",
            '    "orders"."region" DESC',
            '"r"',
        ),
        (
            "mysql.table",
            "mysql",
            "    ANY_VALUE(`orders`.`region`) COLLATE utf8mb4_0900_bin DESC",
            "`r`",
        ),
    ],
)
def test_grouped_order_by_aliased_group_key_renders_underlying_field(
    connector: str,
    dialect: str,
    expected_order: str,
    forbidden_order_sql: str,
    tmp_path: Path,
) -> None:
    sql = _emit(
        tmp_path,
        _grouped_source(
            connector,
            group_keys=("orders.region",),
            projections=("r = orders.region", "total = count()"),
            order_items=("r desc",),
        ),
        dialect,
    )

    order_by = _order_by_clause(sql)
    assert order_by == expected_order
    assert forbidden_order_sql not in order_by


@pytest.mark.parametrize(
    (
        "projection",
        "order_item",
        "expected_postgres",
        "expected_mysql",
        "forbidden_alias",
    ),
    [
        ("total = count()", "total desc", "COUNT(*) DESC", "COUNT(*) DESC", "total"),
        (
            "total = sum(amount)",
            "total desc",
            'CAST(SUM(CAST("amount" AS pg_catalog.int8)) AS pg_catalog.int8) DESC',
            "SUM(`amount`) DESC",
            "total",
        ),
        (
            "average_score = avg(score)",
            "average_score asc",
            'SUM("score" + 0.0) / COUNT("score") ASC',
            "(CASE WHEN ABS(SUM(`score`)) < 1e300 THEN SUM(`score`) + 0e0 ELSE SUM(`score` * 0.5e0) * 2e0 END / COUNT(`score`)) IS NULL, CASE WHEN ABS(SUM(`score`)) < 1e300 THEN SUM(`score`) + 0e0 ELSE SUM(`score` * 0.5e0) * 2e0 END / COUNT(`score`) ASC",
            "average_score",
        ),
        (
            "total = sum(amount + tax)",
            "total desc",
            'CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8) DESC',
            "SUM((`amount` + `tax`)) DESC",
            "total",
        ),
        (
            "normalized = count_distinct(lower(trim(status)))",
            "normalized desc",
            'COUNT(DISTINCT lower(trim("status"))) DESC',
            f"COUNT(DISTINCT {mysql_lower('TRIM(`status`)')} COLLATE utf8mb4_0900_bin) DESC",
            "normalized",
        ),
    ],
)
def test_grouped_order_by_aggregate_outputs_render_underlying_expressions(
    projection: str,
    order_item: str,
    expected_postgres: str,
    expected_mysql: str,
    forbidden_alias: str,
    tmp_path: Path,
) -> None:
    for dialect, expected_order, quote in (
        ("postgres", expected_postgres, '"'),
        ("mysql", expected_mysql, "`"),
    ):
        sql = _emit(
            tmp_path,
            _grouped_source(
                f"{dialect}.table",
                projections=("region", projection),
                order_items=(order_item,),
            ),
            dialect,
        )

        order_by = _order_by_clause(sql)
        assert order_by == f"    {expected_order}"
        assert f"{quote}{forbidden_alias}{quote}" not in order_by


@pytest.mark.parametrize(
    ("connector", "dialect", "expected_sql"),
    [
        (
            "postgres.table",
            "postgres",
            "SELECT\n"
            '    "region" AS "region",\n'
            '    CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8) AS "total"\n'
            'FROM "orders"\n'
            "GROUP BY\n"
            '    "region"\n'
            "HAVING\n"
            '    CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8) > 1000\n'
            "ORDER BY\n"
            '    CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8) DESC,\n'
            '    "region" ASC\n'
            "LIMIT 10",
        ),
        (
            "mysql.table",
            "mysql",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
            "    ANY_VALUE(`region`) AS `region`,\n"
            "    SUM((`amount` + `tax`)) AS `total`\n"
            "FROM `orders`\n"
            "GROUP BY\n"
            "    `region` COLLATE utf8mb4_0900_bin\n"
            "HAVING\n"
            "    SUM((`amount` + `tax`)) > 1000\n"
            "ORDER BY\n"
            "    SUM((`amount` + `tax`)) DESC,\n"
            "    ANY_VALUE(`orders`.`region`) COLLATE utf8mb4_0900_bin ASC\n"
            "LIMIT 10",
        ),
    ],
)
def test_grouped_satisfying_order_by_and_limit_render_in_clause_order(
    connector: str,
    dialect: str,
    expected_sql: str,
    tmp_path: Path,
) -> None:
    sql = _emit(
        tmp_path,
        _grouped_source(
            connector,
            projections=("region", "total = sum(amount + tax)"),
            satisfying="total > 1000",
            order_items=("total desc", "region asc"),
            limit="10",
        ),
        dialect,
    )

    assert sql == expected_sql
    assert sql.index("GROUP BY") < sql.index("HAVING") < sql.index("ORDER BY")
    assert sql.index("ORDER BY") < sql.index("LIMIT")


@pytest.mark.parametrize(
    ("connector", "dialect", "expected_order"),
    [
        (
            "postgres.table",
            "postgres",
            '    COUNT(*) DESC,\n    "region" ASC,\n    COUNT(*) ASC',
        ),
        (
            "mysql.table",
            "mysql",
            "    COUNT(*) DESC,\n"
            "    ANY_VALUE(`orders`.`region`) COLLATE utf8mb4_0900_bin ASC,\n"
            "    COUNT(*) ASC",
        ),
    ],
)
def test_grouped_order_preserves_duplicate_items_and_source_order(
    connector: str,
    dialect: str,
    expected_order: str,
    tmp_path: Path,
) -> None:
    sql = _emit(
        tmp_path,
        _grouped_source(
            connector,
            projections=("region", "total = count()"),
            order_items=("total desc", "region", "total asc"),
        ),
        dialect,
    )

    assert _order_by_clause(sql) == expected_order


@pytest.mark.parametrize(
    ("connector", "dialect", "expected_order"),
    [
        ("postgres.table", "postgres", '    "amount" DESC'),
        ("mysql.table", "mysql", "    `amount` DESC"),
    ],
)
def test_no_group_sql_order_by_still_uses_input_scope(
    connector: str,
    dialect: str,
    expected_order: str,
    tmp_path: Path,
) -> None:
    sql = _emit(
        tmp_path,
        _source_prefix(connector) + "table sorted_orders:\n"
        "    from orders\n"
        "    select:\n"
        "        amount_alias = amount\n"
        "    order by:\n"
        "        amount desc\n",
        dialect,
    )

    assert _order_by_clause(sql) == expected_order


def test_no_group_projection_alias_order_restates_the_output_expression(
    tmp_path: Path,
) -> None:
    source = (
        "table sorted_orders:\n"
        "    from orders\n"
        "    select:\n"
        "        sort_key = lower(status)\n"
        "    order by:\n"
        "        sort_key\n"
    )

    postgres = _emit(tmp_path, _source_prefix("postgres.table") + source, "postgres")
    mysql = _emit(tmp_path, _source_prefix("mysql.table") + source, "mysql")

    # Before: PIE-S2102 said an ORDER BY key outside a grouped query cannot
    # name a SELECT output. The key now reads the output, and the SQL
    # restates its expression instead of naming the alias.
    assert _order_by_clause(postgres) == '    lower("status") ASC'
    assert (
        _order_by_clause(mysql)
        == f"    {mysql_lower('`status`')} COLLATE utf8mb4_0900_bin ASC"
    )


def test_unsupported_grouped_order_source_fails_semantically_before_sql(
    tmp_path: Path,
) -> None:
    run = cli_public.check(
        tmp_path,
        _grouped_source(
            "postgres.table",
            projections=("region", "total = count()"),
            order_items=("sum(amount)",),
        ),
    )

    assert run.code == 1
    assert [
        (diagnostic["code"], diagnostic["message"])
        for diagnostic in run.json["diagnostics"]
        if diagnostic["severity"] == "error"
    ] == [
        (
            "PIE-S2321",
            "Unsupported grouped ORDER BY item; expected a supported select output name",
        )
    ]


def _grouped_source(
    connector: str,
    *,
    projections: tuple[str, ...],
    order_items: tuple[str, ...],
    group_keys: tuple[str, ...] = ("region",),
    satisfying: str | None = None,
    limit: str | None = None,
) -> str:
    group_block = "".join(f"        {key}\n" for key in group_keys)
    projection_block = "".join(f"        {projection}\n" for projection in projections)
    satisfying_block = (
        "" if satisfying is None else f"    having:\n        {satisfying}\n"
    )
    order_block = "".join(f"        {item}\n" for item in order_items)
    limit_block = "" if limit is None else f"    limit {limit}\n"
    return (
        _source_prefix(connector) + "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        f"{group_block}"
        "    select:\n"
        f"{projection_block}"
        f"{satisfying_block}"
        "    order by:\n"
        f"{order_block}"
        f"{limit_block}"
    )


def _source_prefix(connector: str) -> str:
    return SOURCE_SHAPE + f'source orders: Order = {connector}("orders")\n'


def _emit(tmp_path: Path, source: str, dialect: str) -> str:
    """The SQL of the source's one relation; the run must succeed."""
    run = cli_public.emit_sql(tmp_path, source, dialect, "--format", "json")
    assert (run.code, run.err) == (0, b""), run.out
    (artifact,) = run.json["artifacts"]
    return artifact["sql"]


def _order_by_clause(sql: str) -> str:
    _before, order_by = sql.split("ORDER BY\n", maxsplit=1)
    return order_by.split("\nLIMIT", maxsplit=1)[0]


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.
