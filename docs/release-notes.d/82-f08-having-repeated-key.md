### A `having` over a repeated GROUP BY key emits SQL

In an EXPLICIT_MODULES project, a grouped query whose `having` reads an
output that selects a GROUP BY key that another output selects too, such
as `k` or `j` in `p` below, now emits SQL on PostgreSQL, MySQL, SQLite
and DuckDB, and so does each query that reads it, unless a blocker of
the target refuses the query, as it does without the repeated key (the
table below). The `having` reads that key's one result whichever name
it uses, as a single file does (`HAVING "grp" = "key"`):

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    group by:
        key
        grp
    select:
        k = key
        j = key
        grp
        n = count()
    having grp == k
```

In `0.2.2` and earlier releases, on each target of their project mode
(SQLite's came in `0.2.2`), `check --project` passed such a project,
while `emit-sql --project` refused the query and each query that reads
it, and `compile_query` raised `CompileRejected` with the same
document. Other queries of the project were not affected. A query
that reads such a `p` over a JOIN and checks only through "A GROUP BY
key that WHERE or HAVING fixes leaves a grouped query's key", such as
`count(lhs.id)` over `inner join r on r.j == lhs.key` with
`where grp == 1` and `having k == 2` in `p`, was PIE-S2333 in `0.2.2`;
it now checks and emits SQL too. Executions of the new SQL on
PostgreSQL 18.6 and MySQL 8.4.12, in DuckDB and in SQLite return the
rows of the query's meaning.

| Output | Case | Before | After |
| --- | --- | --- | --- |
| `emit-sql --project`, `compile_query` on PostgreSQL, MySQL and SQLite | a grouped query whose `having` reads an output of a GROUP BY key that another output selects too, such as `having grp == k`, `having j == 1` or `having n > j` above, and each query that reads it | `INPUT_REJECTED` with `emission_selector` `Project planning roots are unavailable.` | `VERIFIED`, or the target's own blockers, such as MySQL's PIE-B1004 for a `sum` and SQLite's PIE-B1003 `sqlite_relation_shape_not_admitted` for a query that reads another query |
| `emit-sql --project`, `compile_query` on DuckDB | the same queries | the same | `VERIFIED` for a `having` that DuckDB admits, such as `having j == 1`; otherwise the target's own blockers, as without the repeated key, such as PIE-B1003 `duckdb_filter_not_admitted` for the comparison of two outputs in `having grp == k` and `duckdb_relation_shape_not_admitted` for a query that reads another query |

No PIE code or detail is added, `check` does not change, and SQL that
was emitted before does not change.
