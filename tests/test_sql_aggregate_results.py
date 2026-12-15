from pathlib import Path

import pytest

import _pietto_cli_public as cli_public
from _pietto_sql_aggregate_results import MATRIX_SHAPE

_SUM = 'CAST(SUM(CAST("amount" AS pg_catalog.int8)) AS pg_catalog.int8)'
_STDDEV = 'SQRT(CAST(VAR_SAMP("score") AS double precision))'
_MY_STDDEV = "STDDEV_SAMP(`score`)"


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize("grouped", [False, True])
@pytest.mark.parametrize(
    "expression,type_name,nullability,postgres,mysql",
    [
        (
            "coalesce(sum(amount), 0)",
            "Int",
            "non_null",
            f"COALESCE({_SUM}, 0)",
            "COALESCE(SUM(`amount`), 0)",
        ),
        (
            "sum(amount) * 100 / count()",
            "Int",
            "unknown",
            f"({_SUM} * 100) / COUNT(*)",
            "(SUM(`amount`) * 100) DIV COUNT(*)",
        ),
        (
            "round(avg(price), 2)",
            "Decimal",
            "nullable",
            'round(AVG("price"), 2)',
            "ROUND(AVG(`price`), 2)",
        ),
        (
            "coalesce(sum(amount), count())",
            "Int",
            "non_null",
            f"COALESCE({_SUM}, COUNT(*))",
            "COALESCE(SUM(`amount`), COUNT(*))",
        ),
        (
            "sum(amount) + sum(amount)",
            "Int",
            "unknown",
            f"{_SUM} + {_SUM}",
            "SUM(`amount`) + SUM(`amount`)",
        ),
        ("count() + 1", "Int", "unknown", "COUNT(*) + 1", "COUNT(*) + 1"),
        (
            "count_distinct(customer_id) + 1",
            "Int",
            "unknown",
            'COUNT(DISTINCT "customer_id") + 1',
            "COUNT(DISTINCT `customer_id`) + 1",
        ),
        (
            "min(amount) + 1",
            "Int",
            "unknown",
            'CAST(MIN("amount") AS bigint) + 1',
            "MIN(`amount`) + 1",
        ),
        (
            "year(min(created_at))",
            "Int",
            "nullable",
            'CAST(EXTRACT(YEAR FROM MIN("created_at")) AS bigint)',
            "CAST(YEAR(MIN(`created_at`)) AS SIGNED)",
        ),
        (
            "round(stddev(score))",
            "Float",
            "nullable",
            f"CASE WHEN abs(({_STDDEV} - trunc({_STDDEV}))) >= 0.5 "
            f"THEN trunc({_STDDEV}) + CASE WHEN {_STDDEV} < 0 THEN -1.0 ELSE 1.0 END "
            f"ELSE trunc({_STDDEV}) END",
            f"CASE WHEN ABS({_MY_STDDEV} - TRUNCATE({_MY_STDDEV}, 0)) >= 0.5 "
            f"THEN TRUNCATE({_MY_STDDEV}, 0) + CASE WHEN {_MY_STDDEV} < 0 "
            f"THEN -1.0 ELSE 1.0 END ELSE TRUNCATE({_MY_STDDEV}, 0) END",
        ),
    ],
)
def test_scalar_aggregate_results_keep_types_and_every_leaf(
    dialect: str,
    grouped: bool,
    expression: str,
    type_name: str,
    nullability: str,
    postgres: str,
    mysql: str,
    tmp_path: Path,
) -> None:
    source = MATRIX_SHAPE + f'source orders: Order = {dialect}.table("orders")\n'
    source += "query q:\n    from orders\n"
    if grouped:
        source += "    group by status\n"
    source += f"    select value = {expression}\n"

    root = cli_public.project(tmp_path, {"main.pietto": source})
    explain = cli_public.run("explain", "--project", root, "--format", "json")
    assert explain.code == 0, explain.out
    ((column,),) = [relation["columns"] for relation in explain.json["relations"]]
    assert (column["name"], column["type"]["name"], column["nullability"]) == (
        "value",
        type_name,
        nullability,
    )

    run = cli_public.emit_sql(tmp_path, source, dialect, "--format", "json")
    assert run.code == 0, run.out
    (artifact,) = run.json["artifacts"]
    quote = '"' if dialect == "postgres" else "`"
    projection = postgres if dialect == "postgres" else mysql
    assert f"\n    {projection} AS {quote}value{quote}\n" in artifact["sql"]


@pytest.mark.parametrize("key", ["amount", "amount + tax"])
def test_aggregate_composition_reads_the_exact_grouped_let_key(
    key: str, tmp_path: Path
) -> None:
    source = MATRIX_SHAPE + 'source orders: Order = postgres.table("orders")\n'
    source += f"query q:\n    from orders\n    let bucket = {key}\n    group by bucket\n    select value = bucket + coalesce(sum(amount), 0)\n    order by value\n"
    run = cli_public.emit_sql(tmp_path, source, "postgres", "--format", "json")
    assert run.code == 0, run.out
    assert "GROUP BY" in run.json["artifacts"][0]["sql"]
