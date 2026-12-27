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
            "nullable",
            f"({_SUM} * 100) / COUNT(*)",
            "CASE WHEN COUNT(*) = 0 AND (SUM(`amount`) * 100) IS NOT NULL "
            "THEN CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED) ELSE "
            "(SUM(`amount`) * 100) DIV CAST(COUNT(*) AS DECIMAL(65, 0)) END",
        ),
        (
            "round(avg(price), 2)",
            "Decimal",
            "nullable",
            'round(div((SUM("price") * 1000), COUNT("price")) * 0.001, 2)',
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
            "non_null",
            f"{_SUM} + {_SUM}",
            "SUM(`amount`) + SUM(`amount`)",
        ),
        ("count() + 1", "Int", "non_null", "COUNT(*) + 1", "COUNT(*) + 1"),
        (
            "count_distinct(customer_id) + 1",
            "Int",
            "non_null",
            'COUNT(DISTINCT "customer_id") + 1',
            "COUNT(DISTINCT `customer_id`) + 1",
        ),
        (
            "min(amount) + 1",
            "Int",
            "nullable",
            'CAST(MIN("amount") AS bigint) + 1',
            "MIN(`amount`) + 1",
        ),
        (
            "year(min(created_at))",
            "Int",
            "nullable",
            "CAST(date_part('year', MIN(\"created_at\")) AS bigint)",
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
        (
            "sum(amount) if count() > 1 else 0",
            "Int",
            "non_null",
            f"CASE WHEN (COUNT(*) > 1) THEN {_SUM} ELSE 0 END",
            "CASE WHEN (COUNT(*) > 1) THEN SUM(`amount`) ELSE 0 END",
        ),
        (
            "max(amount) if count() > 1 else None",
            "Int",
            "nullable",
            'CASE WHEN (COUNT(*) > 1) THEN MAX("amount") ELSE NULL END',
            "CASE WHEN (COUNT(*) > 1) THEN MAX(`amount`) ELSE NULL END",
        ),
        ("count() > 1", "Bool", "non_null", "COUNT(*) > 1", "COUNT(*) > 1"),
        (
            "max(amount) is not None",
            "Bool",
            "non_null",
            'MAX("amount") IS NOT NULL',
            "MAX(`amount`) IS NOT NULL",
        ),
        (
            "count() in (1, 2) or not (count() > 1)",
            "Bool",
            "non_null",
            "(COUNT(*) IN (1, 2)) OR (NOT (COUNT(*) > 1))",
            "(COUNT(*) IN (1, 2)) OR (NOT (COUNT(*) > 1))",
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
    if not grouped:  # over no rows a sum is 0, and a group has a row
        for call in (_SUM, "SUM(`amount`)"):
            projection = projection.replace(call, f"COALESCE({call}, 0)")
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


_GROUPED = (
    MATRIX_SHAPE + 'source orders: Order = {dialect}.table("orders")\n'
    "query other:\n    from orders\n    select status\n"
    "query q:\n    from orders\n    let net = amount - tax\n"
    "    group by status, net\n    select:\n"
)


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize("window_first", [False, True])
@pytest.mark.parametrize(
    "output",
    [
        "coalesce(sum(amount), 0) + 1",
        "net + count()",
        "any(o.amount > 1 for o in group)",
        "all(o.amount > 1 for o in group)",
    ],
)
def test_a_window_reads_the_keys_beside_only_composed_aggregates_or_group_tests(
    output: str, dialect: str, window_first: bool, tmp_path: Path
) -> None:
    items = ["status", f"total = {output}"]
    items.insert(1 if window_first else 2, "place = rank() window(order by status)")
    source = _GROUPED.format(dialect=dialect)
    source += "".join(f"        {item}\n" for item in items)

    run = cli_public.emit_sql(tmp_path, source, dialect, "--format", "json")
    assert run.code == 0, run.out
    assert [artifact["name"] for artifact in run.json["artifacts"]] == ["other", "q"]
    sql = run.json["artifacts"][1]["sql"].replace("`", '"')
    # MySQL groups and sorts by the key's bytes, and reads the key itself by ANY_VALUE.
    key = (
        'ANY_VALUE("status") COLLATE utf8mb4_0900_bin'
        if dialect == "mysql"
        else '"status"'
    )
    assert f"RANK() OVER (ORDER BY {key} ASC)" in sql
    assert 'GROUP BY\n    "status"' in sql


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize(
    "window", ["", "        place = rank() window(order by kind)\n"]
)
def test_a_quotient_of_a_decimal_aggregate_emits_also_beside_a_window(
    window: str, dialect: str, tmp_path: Path
) -> None:
    source = (
        "shape Sale:\n    kind: Text\n    price: Decimal(9, 2)\n\n"
        f'source sales: Sale = {dialect}.table("sales")\n\n'
        "query other:\n    from sales\n    select kind\n\n"
        "query q:\n    from sales\n    group by kind\n    select:\n"
        f"        kind\n        mean = sum(price) / count()\n{window}"
    )
    run = cli_public.emit_sql(tmp_path, source, dialect, "--format", "json")
    assert (run.code, run.codes) == (0, []), run.out
    name, quote = (
        ("DECIMAL", "`") if dialect == "mysql" else ("pg_catalog.numeric", '"')
    )
    sql = run.json["artifacts"][1]["sql"]
    assert f"AS {name}(38, 12)) AS {quote}mean{quote}" in sql
    assert ("RANK()" in sql) == bool(window)


def test_a_window_reads_a_composed_aggregate(tmp_path: Path) -> None:
    source = _GROUPED.format(dialect="postgres")
    source += "        status\n        total = coalesce(sum(amount), 0)\n"
    source += "        place = rank() window(order by total)\n"

    run = cli_public.emit_sql(tmp_path, source, "postgres")
    assert run.code == 0, run
    assert 'RANK() OVER (ORDER BY "total" ASC) AS "place"' in run.text
    assert "HAVING" not in run.text and run.text.count("GROUP BY") == 1


def test_a_refused_composition_reports_nothing_about_the_window_beside_it(
    tmp_path: Path,
) -> None:
    source = _GROUPED.format(dialect="postgres")
    source += "        status\n        total = coalesce(max(amount), amount)\n"
    source += "        place = rank() window(order by total)\n"

    for run in (
        cli_public.check(tmp_path, source),
        cli_public.emit_sql(tmp_path, source, "postgres", "--format", "json"),
    ):
        assert (run.code, run.codes) == (1, ["PIE-S2318"])
