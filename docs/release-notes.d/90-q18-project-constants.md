### Top-level constants in projects

A module of a `schema_version = 2` project may now declare top-level constants,
with the meaning that they have in a single file; it was PIE-S2392 before.
Modules export and import them with the kind `constant`:

```pietto PIE-S2708
export constant cutoff

cutoff: Date = "2024-01-31"
```

```pietto PIE-S2708 PIE-S2102
from "limits.pietto" import constant cutoff

shape Order:
    id: Int
    placed: Date

source orders: Order = postgres.table("app.orders")

query recent:
    from orders
    where placed >= cutoff
    select:
        id
    order by id
```

- `--set NAME=VALUE` changes a constant for one run of `check`, `emit-sql`,
  `explain`, `capabilities`, `export-dbt` and `export-cube` with `--project`.
  `compile_sql`, `compile_all_sql` and `compile_query` take the same values as
  `constants={"cutoff": "2024-02-29"}`.
- An SQL emission document and a query bundle name each value that was set, as
  `constants` on its module. Without a set value both are what they were.
- Every target writes a `Date` or `Timestamp` constant as a typed literal, such
  as `CAST('2024-01-31' AS DATE)` for MySQL.
- `execute()` refuses a query that selects a `Timestamp` constant, or a value
  computed from such constants alone, as an output (PIE-R1004, detail
  `parameter_output_not_admitted`), as it refuses a PostgreSQL `Timestamp` parameter there. A
  `Date` constant there, and either type anywhere else in a query, runs.
- `check` gives a single file with constants the same answer as a project of
  that one module. Project SQL still refuses the operations that it refuses for
  a field or parameter of the type, such as `quarter`. SQLite projects emit
  constants; SQLite single files still refuse them.
- A constant may not have the name of a column that an import brings into its
  module (PIE-S2391).
- `constant` stays a free name everywhere but before the name of an import or
  export item. The PIE-P1000 that lists the kinds expected there lists it.
- A `schema_version = 1` project keeps PIE-S2392, whose text now names
  `schema_version = 2` as the way to have constants.

See [Constants in projects](../language.md#constants-in-projects).

### Date constants in a single file's `having`

A `Date` or `Timestamp` constant in `having`, such as `having latest >= cutoff`
over `latest = max(placed)`, passed `check` and then failed in `emit-sql` with
PIE-B1000. PostgreSQL and MySQL single files now emit it. Between a `Date` and a
`Timestamp` there, the date is the midnight that begins it.

### A long Text literal that is read often

`check` kept a copy of a `Text` constant's text for each read, and of a literal
in a `def` body for each call: a file of 486 KB took 15.6 GB. All reads now
share one text. Project SQL for PostgreSQL, MySQL and DuckDB measures the `Text`
literals of a statement before it builds it: when they alone pass the
`sql_bytes` limit, or as bound values the `artifact_bytes` limit, the statement
has the one blocker PIE-B1007 `sql_byte_limit_exceeded` or
`artifact_byte_limit_exceeded`, where it could list others before. The measure
holds the literal arguments of window functions, such as the default of a `lag`
or `lead`, and on DuckDB the literals of outputs that its SQL drops. So a query
whose unread window outputs hold more than 8 MiB of literals stays refused on DuckDB,
as in 0.2.7.
