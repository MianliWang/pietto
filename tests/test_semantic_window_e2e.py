from __future__ import annotations

from pathlib import Path

import _pietto_cli_public as cli


PREFIX = """shape Row:
    id: Int
    value: Int | None
    category: Text | None
    id_key = unique(id)
"""

POSTGRES_NATIVE = (
    PREFIX
    + """source rows: Row = postgres.table("rows")
query result:
    from rows
    let child = window base
    let unused = window(order by id)
    let base = window(partition by group_name order by total desc)
    group by:
        category
    select:
        group_name = category
        total = sum(value)
        ranking = row_number() window child
        first = first_value(group_name) respect nulls window child
        nth = nth_value(group_name, 2) from first respect nulls window child
        previous = lag(group_name, 1, group_name) respect nulls window child
    having:
        total > 0
    order by:
        ranking
        group_name
    limit 5
"""
)

POSTGRES_FALLBACK = (
    PREFIX
    + """source rows: Row = postgres.table("rows")
query result:
    from rows
    let derived = window framed
    let framed = window(partition by category order by id desc groups between 1 preceding and current row exclude ties)
    select:
        result = nth_value(value, 2) from first respect nulls window derived
"""
)

POSTGRES_FALLBACK_INLINE = (
    PREFIX
    + """source rows: Row = postgres.table("rows")
query result:
    from rows
    select:
        result = nth_value(value, 2) from first respect nulls window(partition by category order by id desc groups between 1 preceding and current row exclude ties)
"""
)

POSTGRES_FRAMES = (
    PREFIX
    + """source rows: Row = postgres.table("rows")
query result:
    from rows
    select:
        rows_value = last_value(value) respect nulls window(order by id rows between 1 preceding and current row exclude current row)
        range_value = first_value(value) window(order by id range current row exclude group)
"""
)

MYSQL_NATIVE = (
    PREFIX
    + """source rows: Row = mysql.table("rows")
query result:
    from rows
    let child = window base
    let unused = window(order by value)
    let base = window(partition by category order by id desc)
    select:
        result = nth_value(value, 2) from first respect nulls window child(rows between 1 preceding and current row)
"""
)

POSTGRES_NATIVE_SQL = """SELECT
    "category" AS "group_name",
    COALESCE(CAST(SUM(CAST("value" AS pg_catalog.int8)) AS pg_catalog.int8), 0) AS "total",
    ROW_NUMBER() OVER "child" AS "ranking",
    FIRST_VALUE("category") OVER ("child" RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW EXCLUDE NO OTHERS) AS "first",
    NTH_VALUE("category", 2) OVER ("child" RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW EXCLUDE NO OTHERS) AS "nth",
    LAG("category", 1, "category") OVER "child" AS "previous"
FROM "rows"
GROUP BY
    "category"
HAVING
    COALESCE(CAST(SUM(CAST("value" AS pg_catalog.int8)) AS pg_catalog.int8), 0) > 0
WINDOW
    "base" AS (PARTITION BY "category" ORDER BY COALESCE(CAST(SUM(CAST("value" AS pg_catalog.int8)) AS pg_catalog.int8), 0) DESC),
    "child" AS ("base")
ORDER BY
    "ranking" ASC,
    "category" ASC
LIMIT 5"""

POSTGRES_FALLBACK_SQL = '''SELECT
    NTH_VALUE("value", 2) OVER (PARTITION BY "category" ORDER BY "id" DESC GROUPS BETWEEN 1 PRECEDING AND CURRENT ROW EXCLUDE TIES) AS "result"
FROM "rows"'''

POSTGRES_FRAMES_SQL = '''SELECT
    LAST_VALUE("value") OVER (ORDER BY "id" ASC ROWS BETWEEN 1 PRECEDING AND CURRENT ROW EXCLUDE CURRENT ROW) AS "rows_value",
    FIRST_VALUE("value") OVER (ORDER BY "id" ASC RANGE CURRENT ROW EXCLUDE GROUP) AS "range_value"
FROM "rows"'''

MYSQL_NATIVE_SQL = """SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    NTH_VALUE(`value`, 2) FROM FIRST RESPECT NULLS OVER (`child` ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS `result`
FROM `rows`
WINDOW
    `child` AS (`base`),
    `base` AS (PARTITION BY `category` COLLATE utf8mb4_0900_bin ORDER BY `id` DESC)"""


def _sql(tmp_path: Path, source: str, dialect: str) -> str:
    run = cli.emit_sql(tmp_path, source, dialect, "--format", "json")
    assert run.code == 0 and run.json["diagnostics"] == []
    (artifact,) = run.json["artifacts"]
    return artifact["sql"]


def test_postgresql_native_reorder_is_proved_from_real_authored_source(
    tmp_path: Path,
) -> None:
    sql = _sql(tmp_path, POSTGRES_NATIVE, "postgres")

    assert sql == POSTGRES_NATIVE_SQL
    assert "unused" not in sql
    assert sql.index("\nHAVING\n") < sql.index("\nWINDOW\n")
    assert sql.index("\nWINDOW\n") < sql.index("\nORDER BY\n")
    assert sql.index("\nORDER BY\n") < sql.index("\nLIMIT 5")


def test_postgresql_exact_inline_fallback_matches_independent_authored_source(
    tmp_path: Path,
) -> None:
    named_sql = _sql(tmp_path, POSTGRES_FALLBACK, "postgres")
    inline_sql = _sql(tmp_path, POSTGRES_FALLBACK_INLINE, "postgres")

    assert named_sql == inline_sql == POSTGRES_FALLBACK_SQL
    assert "\nWINDOW\n" not in named_sql


def test_postgresql_authored_frame_corpus_reaches_exact_sql(tmp_path: Path) -> None:
    assert _sql(tmp_path, POSTGRES_FRAMES, "postgres") == POSTGRES_FRAMES_SQL


def test_mysql_native_preserve_is_proved_from_real_authored_source(
    tmp_path: Path,
) -> None:
    sql = _sql(tmp_path, MYSQL_NATIVE, "mysql")

    assert sql == MYSQL_NATIVE_SQL
    assert "unused" not in sql
