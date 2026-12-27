from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

from _pietto_sql_mysql_case import mysql_lower
import _pietto_cli_public as cli_public

import pietto.cli as cli

# MySQL's product of two Float values stands under its underflow guard.
WEIGHTED = (
    "(CASE WHEN (`score` * `weight`) = 0 AND `score` <> 0 AND `weight` <> 0"
    " THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED)"
    " ELSE `score` * `weight` END)"
)

BASE_SHAPE = (
    "shape Order:\n"
    "    status: Text\n"
    "    region: Text\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    score: Float\n"
    "    weight: Float\n"
    "    price: Decimal\n"
)


@pytest.mark.parametrize(
    ("projection", "expected_postgres", "expected_mysql"),
    [
        (
            "total = sum(amount + tax)",
            'COALESCE(CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8), 0)',
            "COALESCE(SUM((`amount` + `tax`)), 0)",
        ),
        (
            "weighted = avg(score * weight)",
            'SUM(("score" * "weight") + 0.0) / COUNT(("score" * "weight"))',
            f"CASE WHEN ABS(SUM({WEIGHTED})) < 1e300 THEN SUM({WEIGHTED}) + 0e0 ELSE SUM({WEIGHTED} * 0.5e0) * 2e0 END / COUNT({WEIGHTED})",
        ),
        # `count` takes what `sum` does.
        (
            "floats = count(-Float(amount))",
            'COUNT((-(CAST("amount" AS double precision))))',
            "COUNT((-(CAST(`amount` AS DOUBLE))))",
        ),
        (
            'halves = count(price * Decimal("0.5", 2, 1))',
            'COUNT(("price" * 0.5))',
            "COUNT((`price` * 0.5))",
        ),
        (
            "decimal_total = sum(price + price)",
            'COALESCE(SUM(("price" + "price")), 0)',
            "COALESCE(SUM((`price` + `price`)), 0)",
        ),
        (
            "mixed_decimal_total = sum(price + amount)",
            'COALESCE(SUM(("price" + "amount")), 0)',
            "COALESCE(SUM((`price` + `amount`)), 0)",
        ),
        (
            "decimal_average = avg(price - price)",
            'AVG(("price" - "price"))',
            "AVG((`price` - `price`))",
        ),
        (
            "mixed_decimal_average = avg(price - amount)",
            'AVG(("price" - "amount"))',
            "AVG((`price` - `amount`))",
        ),
        (
            "decimal_product_total = sum(price * price)",
            'COALESCE(SUM(("price" * "price")), 0)',
            "COALESCE(SUM((`price` * `price`)), 0)",
        ),
        (
            "decimal_product_average = avg(price * price + amount)",
            'AVG((("price" * "price") + "amount"))',
            "AVG(((`price` * `price`) + `amount`))",
        ),
        (
            "normalized = count_distinct(lower(status))",
            'COUNT(DISTINCT lower("status"))',
            f"COUNT(DISTINCT {mysql_lower('`status`')} COLLATE utf8mb4_0900_bin)",
        ),
        (
            "trimmed = count_distinct(trim(status))",
            'COUNT(DISTINCT trim("status"))',
            "COUNT(DISTINCT TRIM(`status`) COLLATE utf8mb4_0900_bin)",
        ),
        (
            "normalized_trimmed = count_distinct(lower(trim(status)))",
            'COUNT(DISTINCT lower(trim("status")))',
            f"COUNT(DISTINCT {mysql_lower('TRIM(`status`)')} COLLATE utf8mb4_0900_bin)",
        ),
    ],
)
def test_direct_renderers_render_supported_expression_argument_aggregates(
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
            '    COALESCE(CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8), 0) AS "total",\n'
            '    SUM(("score" * "weight") + 0.0) / COUNT(("score" * "weight")) AS "weighted",\n'
            '    COALESCE(SUM(("price" + "price")), 0) AS "decimal_total",\n'
            '    AVG(("price" - "price")) AS "decimal_average",\n'
            '    COUNT(DISTINCT lower("status")) AS "normalized"\n'
            'FROM "orders"',
        ),
        (
            "mysql.table",
            "mysql",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
            "    COALESCE(SUM((`amount` + `tax`)), 0) AS `total`,\n"
            f"    CASE WHEN ABS(SUM({WEIGHTED})) < 1e300 THEN SUM({WEIGHTED}) + 0e0 ELSE SUM({WEIGHTED} * 0.5e0) * 2e0 END / COUNT({WEIGHTED}) AS `weighted`,\n"
            "    COALESCE(SUM((`price` + `price`)), 0) AS `decimal_total`,\n"
            "    AVG((`price` - `price`)) AS `decimal_average`,\n"
            f"    COUNT(DISTINCT {mysql_lower('`status`')} COLLATE utf8mb4_0900_bin) AS `normalized`\n"
            "FROM `orders`",
        ),
    ],
)
def test_backends_emit_no_group_aggregate_expression_argument_sql(
    connector: str,
    dialect: str,
    expected_sql: str,
    tmp_path: Path,
) -> None:
    source = _source(
        connector,
        "total = sum(amount + tax)\n"
        "        weighted = avg(score * weight)\n"
        "        decimal_total = sum(price + price)\n"
        "        decimal_average = avg(price - price)\n"
        "        normalized = count_distinct(lower(status))",
    )

    assert _emit(tmp_path, source, dialect) == [expected_sql]


@pytest.mark.parametrize(
    ("connector", "dialect", "expected_sql"),
    [
        (
            "postgres.table",
            "postgres",
            "SELECT\n"
            '    "region" AS "region",\n'
            '    CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8) AS "total",\n'
            '    COUNT(DISTINCT lower(trim("status"))) AS "normalized"\n'
            'FROM "orders"\n'
            "GROUP BY\n"
            '    "region"',
        ),
        (
            "mysql.table",
            "mysql",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
            "    ANY_VALUE(`region`) AS `region`,\n"
            "    SUM((`amount` + `tax`)) AS `total`,\n"
            f"    COUNT(DISTINCT {mysql_lower('TRIM(`status`)')} COLLATE utf8mb4_0900_bin) AS `normalized`\n"
            "FROM `orders`\n"
            "GROUP BY\n"
            "    `region` COLLATE utf8mb4_0900_bin",
        ),
    ],
)
def test_backends_emit_grouped_aggregate_expression_argument_sql(
    connector: str,
    dialect: str,
    expected_sql: str,
    tmp_path: Path,
) -> None:
    source = _source(
        connector,
        "region\n"
        "        total = sum(amount + tax)\n"
        "        normalized = count_distinct(lower(trim(status)))",
        grouped=True,
    )

    assert _emit(tmp_path, source, dialect) == [expected_sql]


@pytest.mark.parametrize(
    ("connector", "dialect", "expected_sql", "forbidden_alias"),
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
            '    CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8) > 1000',
            '"total" > 1000',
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
            "    SUM((`amount` + `tax`)) > 1000",
            "`total` > 1000",
        ),
    ],
)
def test_grouped_satisfying_uses_underlying_aggregate_expression_not_alias(
    connector: str,
    dialect: str,
    expected_sql: str,
    forbidden_alias: str,
    tmp_path: Path,
) -> None:
    source = _source(
        connector,
        "region\n        total = sum(amount + tax)",
        grouped=True,
        satisfying="total > 1000",
    )

    (sql,) = _emit(tmp_path, source, dialect)

    assert sql == expected_sql
    assert forbidden_alias not in sql


@pytest.mark.parametrize(
    ("connector", "dialect", "expected_sql"),
    [
        (
            "postgres.table",
            "postgres",
            "SELECT\n"
            '    COALESCE(CAST(SUM(CAST((CAST("orders"."amount" AS bigint) + "orders"."tax") AS pg_catalog.int8)) AS pg_catalog.int8), 0) AS "total",\n'
            '    COUNT(DISTINCT lower("orders"."status")) AS "normalized"\n'
            'FROM "physical_orders" AS "orders"',
        ),
        (
            "mysql.table",
            "mysql",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
            "    COALESCE(SUM((`orders`.`amount` + `orders`.`tax`)), 0) AS `total`,\n"
            f"    COUNT(DISTINCT {mysql_lower('`orders`.`status`')} COLLATE utf8mb4_0900_bin) AS `normalized`\n"
            "FROM `physical_orders` AS `orders`",
        ),
    ],
)
def test_backends_preserve_source_aliases_for_qualified_expression_leaves(
    connector: str,
    dialect: str,
    expected_sql: str,
    tmp_path: Path,
) -> None:
    source = _source(
        connector,
        "total = sum(orders.amount + orders.tax)\n"
        "        normalized = count_distinct(lower(orders.status))",
        table_name="physical_orders",
    )

    assert _emit(tmp_path, source, dialect) == [expected_sql]


@pytest.mark.parametrize(
    ("dialect", "connector", "projection", "expected_sql"),
    [
        (
            "postgres",
            "postgres.table",
            "total = sum(amount + tax)",
            'SELECT\n    COALESCE(CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8), 0) AS "total"\nFROM "orders"',
        ),
        (
            "postgres",
            "postgres.table",
            "normalized = count_distinct(lower(status))",
            "SELECT\n"
            '    COUNT(DISTINCT lower("status")) AS "normalized"\n'
            'FROM "orders"',
        ),
        (
            "mysql",
            "mysql.table",
            "total = sum(amount + tax)",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    COALESCE(SUM((`amount` + `tax`)), 0) AS `total`\nFROM `orders`",
        ),
        (
            "mysql",
            "mysql.table",
            "normalized = count_distinct(lower(status))",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
            f"    COUNT(DISTINCT {mysql_lower('`status`')} COLLATE utf8mb4_0900_bin) AS `normalized`\n"
            "FROM `orders`",
        ),
    ],
)
def test_cli_text_emits_supported_expression_argument_sql(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    dialect: str,
    connector: str,
    projection: str,
    expected_sql: str,
) -> None:
    path = _write(
        tmp_path,
        f"{dialect}-aggregate-expression.pietto",
        _source(connector, projection),
    )

    assert cli.main(["emit-sql", str(path), "--dialect", dialect]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out == f"-- aggregate_stats\n{expected_sql};\n"


@pytest.mark.parametrize(
    ("dialect", "connector", "projection", "expected_sql"),
    [
        (
            "postgres",
            "postgres.table",
            "total = sum(amount + tax)",
            'SELECT\n    COALESCE(CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8), 0) AS "total"\nFROM "orders"',
        ),
        (
            "postgres",
            "postgres.table",
            "normalized = count_distinct(lower(status))",
            "SELECT\n"
            '    COUNT(DISTINCT lower("status")) AS "normalized"\n'
            'FROM "orders"',
        ),
        (
            "mysql",
            "mysql.table",
            "total = sum(amount + tax)",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    COALESCE(SUM((`amount` + `tax`)), 0) AS `total`\nFROM `orders`",
        ),
        (
            "mysql",
            "mysql.table",
            "normalized = count_distinct(lower(status))",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
            f"    COUNT(DISTINCT {mysql_lower('`status`')} COLLATE utf8mb4_0900_bin) AS `normalized`\n"
            "FROM `orders`",
        ),
    ],
)
def test_cli_json_output_writes_supported_expression_argument_sql(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    dialect: str,
    connector: str,
    projection: str,
    expected_sql: str,
) -> None:
    path = _write(
        tmp_path,
        f"{dialect}-aggregate-expression.pietto",
        _source(connector, projection),
    )
    output_path = tmp_path / f"{dialect}.sql"

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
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
    artifacts = cast(list[dict[str, object]], result["artifacts"])

    assert result["ok"] is True
    assert result["diagnostics"] == []
    assert result["cli_errors"] == []
    assert result["output"] == {"path": str(output_path), "written": True}
    assert artifacts == [
        {
            "kind": "relation",
            "name": "aggregate_stats",
            "sql": expected_sql,
        }
    ]
    assert (
        output_path.read_text(encoding="utf-8")
        == f"-- aggregate_stats\n{expected_sql};\n"
    )


DECIMAL_PRODUCT_SOURCE = (
    "type Money = Decimal(12, 2)\n"
    "type Cash = Money\n"
    "shape Line:\n"
    "    region: Text\n"
    "    price: Decimal(12, 2)\n"
    "    rate: Decimal(10, 4) | None\n"
    "    fee: Money\n"
    "    cash: Cash\n"
    "    qty: Int\n"
    'source lines: Line = {connector}("lines")\n'
    "query decimal_products:\n"
    "    from lines\n"
    "    let gross = price * rate\n"
    "    let gross_again = gross\n"
    "    group by:\n"
    "        region\n"
    "    select:\n"
    "        region\n"
    "        direct = sum(price * rate)\n"
    "        average = avg(price * price)\n"
    "        aliased = sum(fee * cash)\n"
    "        nested = avg(price * rate + qty)\n"
    "        bound = sum(gross)\n"
    "        chained = avg(gross_again)\n"
    "    having:\n"
    "        direct > 0\n"
)


def _checked_total(total: str, scale: int) -> str:
    """A MySQL total that may need more than 38 digits, which a CAST would clamp."""
    returning = f"RETURNING DECIMAL(38, {scale}) ERROR ON ERROR"
    return f"JSON_VALUE(CAST({total} AS JSON), _utf8mb4'$' {returning})"


@pytest.mark.parametrize(
    ("dialect", "connector", "expected_sql"),
    [
        (
            "postgres",
            "postgres.table",
            "SELECT\n"
            '    "region" AS "region",\n'
            '    CAST(COALESCE(SUM(("price" * "rate")), 0) AS pg_catalog.numeric(38, 6)) AS "direct",\n'
            '    CAST(round(div((SUM(("price" * "price")) * 10000000000000), '
            'COUNT(("price" * "price"))) * 0.0000000000001, 12) '
            'AS pg_catalog.numeric(32, 12)) AS "average",\n'
            '    CAST(SUM(("fee" * "cash")) AS pg_catalog.numeric(38, 4)) AS "aliased",\n'
            '    CAST(round(div((SUM((("price" * "rate") + "qty")) * 10000000000000), '
            'COUNT((("price" * "rate") + "qty"))) * 0.0000000000001, 12)'
            ' AS pg_catalog.numeric(32, 12)) AS "nested",\n'
            '    CAST(COALESCE(SUM(("price" * "rate")), 0) AS pg_catalog.numeric(38, 6)) AS "bound",\n'
            '    CAST(round(div((SUM(("price" * "rate")) * 10000000000000), '
            'COUNT(("price" * "rate"))) * 0.0000000000001, 12)'
            ' AS pg_catalog.numeric(28, 12)) AS "chained"\n'
            'FROM "lines"\n'
            "GROUP BY\n"
            '    "region"\n'
            "HAVING\n"
            '    CAST(COALESCE(SUM(("price" * "rate")), 0) AS pg_catalog.numeric(38, 6)) > 0',
        ),
        (
            "mysql",
            "mysql.table",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n"
            "    ANY_VALUE(`region`) AS `region`,\n"
            f"    {_checked_total('COALESCE(SUM((`price` * `rate`)), 0)', 6)} AS `direct`,\n"
            "    CAST(ROUND((SUM((`price` * `price`)) + 0.0000000000000) / "
            "COUNT((`price` * `price`)), 12) AS DECIMAL(32, 12)) AS `average`,\n"
            f"    {_checked_total('SUM((`fee` * `cash`))', 4)} AS `aliased`,\n"
            "    CAST(ROUND((SUM(((`price` * `rate`) + `qty`)) + 0.0000000000000) / "
            "COUNT(((`price` * `rate`) + `qty`)), 12)"
            " AS DECIMAL(32, 12)) AS `nested`,\n"
            f"    {_checked_total('COALESCE(SUM((`price` * `rate`)), 0)', 6)} AS `bound`,\n"
            "    CAST(ROUND((SUM((`price` * `rate`)) + 0.0000000000000) / "
            "COUNT((`price` * `rate`)), 12)"
            " AS DECIMAL(28, 12)) AS `chained`\n"
            "FROM `lines`\n"
            "GROUP BY\n"
            "    `region` COLLATE utf8mb4_0900_bin\n"
            "HAVING\n"
            f"    {_checked_total('COALESCE(SUM((`price` * `rate`)), 0)', 6)} > 0",
        ),
    ],
)
def test_cli_emits_decimal_product_sum_and_avg_arguments(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    dialect: str,
    connector: str,
    expected_sql: str,
) -> None:
    path = _write(
        tmp_path,
        f"{dialect}-decimal-products.pietto",
        DECIMAL_PRODUCT_SOURCE.format(connector=connector),
    )

    assert cli.main(["emit-sql", str(path), "--dialect", dialect]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out == f"-- decimal_products\n{expected_sql};\n"


@pytest.mark.parametrize(
    ("projection", "expected_code"),
    [
        ("value = sum(amount / tax)", "PIE-S2315"),
        ("value = sum(amount % tax)", "PIE-S2315"),
        ("value = count_distinct(len(status))", "PIE-S2315"),
        ("value = count_distinct(lower(amount))", "PIE-S2315"),
        # Phase 39 Slice 3 accepts "value = count(amount + tax)" semantically.
        ("value = count(1)", "PIE-S2315"),
        ("value = min(amount % tax)", "PIE-S2315"),
        ("value = max(abs(score))", "PIE-S2315"),
        ("value = sum(avg(amount))", "PIE-S2311"),
        (
            "value = sum(amount) if any(o.amount > 0 for o in orders) else 1",
            "PIE-S2310",
        ),
    ],
)
def test_unsupported_semantic_shapes_stop_before_sql_without_artifacts(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    projection: str,
    expected_code: str,
) -> None:
    output_path = tmp_path / "unsupported.sql"
    path = _write(tmp_path, "unsupported.pietto", _source("postgres.table", projection))

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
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
    # A `/` of two Int values also warns that it truncates (PIE-S2106).
    assert codes == [expected_code, *(["PIE-S2106"] if "/" in projection else [])]
    assert "PIE-B1000" not in codes
    assert result["artifacts"] == []
    assert result["output"] == {"path": str(output_path), "written": False}
    assert not output_path.exists()


@pytest.mark.parametrize(
    ("connector", "dialect"),
    [("postgres.table", "postgres"), ("mysql.table", "mysql")],
)
@pytest.mark.parametrize("grouped", [False, True])
def test_a_let_name_inside_an_aggregate_argument_is_written_as_its_value(
    connector: str, dialect: str, grouped: bool, tmp_path: Path
) -> None:
    """PL.48 (1): a single file reads a `let:` name inside an aggregate's
    expression argument as its value and inlines it, so its SQL is the SQL of
    the value written in place (before: PIE-S2102 `Unknown field`)."""

    def sql(lets: str, body: str) -> str:
        (artifact,) = _emit(
            tmp_path,
            BASE_SHAPE
            + f'source orders: Order = {connector}("orders")\n'
            + "table aggregate_stats:\n    from orders\n"
            + lets
            + ("    group by:\n        region\n" if grouped else "")
            + "    select:\n"
            + ("        region\n" if grouped else "")
            + body,
            dialect,
        )
        return artifact

    assert sql(
        "    let d = amount * 2\n    let e = d + tax\n    let l = lower(status)\n"
        "    let f = score\n",
        "        s = sum(d + 1)\n        a = avg(e - d)\n        c = count(-e)\n"
        "        u = count_distinct(trim(l))\n        w = sum(f * 2.0)\n",
    ) == sql(
        "",
        "        s = sum(amount * 2 + 1)\n        a = avg(amount * 2 + tax - amount * 2)\n"
        "        c = count(-(amount * 2 + tax))\n        u = count_distinct(trim(lower(status)))\n"
        "        w = sum(score * 2.0)\n",
    )


def test_string_agg_preserves_all_internal_order_keys_and_refuses_mysql(
    tmp_path: Path,
) -> None:
    def source(connector: str) -> str:
        return (
            "shape Order:\n"
            "    status: Text\n"
            "    period_end: Int\n"
            "    sequence: Int\n"
            "    order_key = unique(period_end, sequence)\n"
            f'source orders: Order = {connector}("orders")\n'
            "table aggregate_stats:\n"
            "    from orders\n"
            "    select:\n"
            '        summary = string_agg(orders.status, "//", order by '
            "orders.period_end desc, orders.sequence asc)\n"
        )

    assert _emit(tmp_path, source("postgres.table"), "postgres") == [
        "SELECT\n"
        '    string_agg("orders"."status", \'//\' ORDER BY '
        '"orders"."period_end" DESC, "orders"."sequence" ASC) AS "summary"\n'
        'FROM "orders" AS "orders"'
    ]

    mysql = cli_public.emit_sql(
        tmp_path, source("mysql.table"), "mysql", "--format", "json"
    )
    assert mysql.code == 1
    assert mysql.json["artifacts"] == []
    assert [(item["code"], item["severity"]) for item in mysql.json["diagnostics"]] == [
        ("PIE-B1000", "error")
    ]
    assert "string_agg" in mysql.json["diagnostics"][0]["message"]


@pytest.mark.parametrize(
    ("connector", "dialect", "expected_round", "expected_text_cast"),
    [
        (
            "postgres.table",
            "postgres",
            'round("price", (-2))',
            'CAST("amount" AS text)',
        ),
        (
            "mysql.table",
            "mysql",
            "ROUND(`price`, (-2))",
            "CAST(`amount` AS CHAR)",
        ),
    ],
)
def test_signed_decimal_scale_reaches_both_sql_backends_from_source(
    connector: str,
    dialect: str,
    expected_round: str,
    expected_text_cast: str,
    tmp_path: Path,
) -> None:
    (sql,) = _emit(
        tmp_path,
        _source(
            connector,
            "rounded = round(price, -2)\n        identifier = Text(amount)",
        ),
        dialect,
    )

    assert expected_round in sql
    assert expected_text_cast in sql


def test_mysql_source_preserves_proven_artifact_and_refuses_string_agg(
    tmp_path: Path,
) -> None:
    source = (
        BASE_SHAPE
        + 'source orders: Order = mysql.table("physical_orders")\n'
        + "table allowed:\n"
        + "    from orders\n"
        + "    select:\n"
        + "        rounded = round(price, -2)\n"
        + "        identifier = Text(amount)\n"
        + "table refused:\n"
        + "    from orders\n"
        + "    select:\n"
        + '        summary = string_agg(status, ",", order by status)\n'
    )

    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 1
    artifacts = run.json["artifacts"]
    assert [artifact["name"] for artifact in artifacts] == ["allowed"]
    assert "ROUND(`price`, (-2))" in artifacts[0]["sql"]
    assert "CAST(`amount` AS CHAR)" in artifacts[0]["sql"]
    assert [(item["code"], item["severity"]) for item in run.json["diagnostics"]] == [
        ("PIE-B1000", "error")
    ]


def _source(
    connector: str,
    select_body: str,
    *,
    table_name: str = "orders",
    grouped: bool = False,
    satisfying: str | None = None,
) -> str:
    group_block = "    group by:\n        region\n" if grouped else ""
    having_block = (
        f"    having:\n        {satisfying}\n" if satisfying is not None else ""
    )
    return (
        BASE_SHAPE + f'source orders: Order = {connector}("{table_name}")\n'
        "table aggregate_stats:\n"
        "    from orders\n"
        f"{group_block}"
        "    select:\n"
        f"        {select_body}\n"
        f"{having_block}"
    )


def _emit(tmp_path: Path, source: str, dialect: str) -> list[str]:
    run = cli_public.emit_sql(tmp_path, source, dialect, "--format", "json")
    assert (run.code, run.err) == (0, b""), run.out
    return [artifact["sql"] for artifact in run.json["artifacts"]]


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path


def _read_json(capsys: pytest.CaptureFixture[str]) -> dict[str, object]:
    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.startswith("{")
    return cast(dict[str, object], json.loads(captured.out))
