### DuckDB and SQLite emit every calendar call, and SQLite single files read a `Date` and a `Timestamp`

DuckDB projects, SQLite projects and SQLite single files now emit SQL for the
calendar calls that PostgreSQL does, with the same values:

```pietto
shape Visit:
    id: Int
    started_at: Timestamp
    joined_on: Date

source visits: Visit = sqlite.table("visits")

query cohorts:
    from visits
    where started_at >= "2026-01-01 00:00:00"
    select:
        id
        week = date_trunc("week", started_at)
        weekday = weekday(started_at)
        tenure = months_between(joined_on, date_of(started_at))
        reminder = add_months(started_at, 6)
```

- `quarter`, `weekday`, `day_of_year`, `iso_year`, `iso_week`, `second`,
  `microsecond`, `months_between`, `add_months` of a `Timestamp` and the
  `date_trunc` units `"quarter"`, `"week"` and `"second"` are new on DuckDB and
  SQLite, and `add_months` of a `Date` and every other unit of `date_trunc` are
  new on SQLite.
- SQLite projects now also take a part in `Int` arithmetic, as in
  `year(d) * 100 + month(d)`: its range is known.
- `pietto emit-sql FILE --dialect sqlite` reads `Date` and `Timestamp` fields.
  They compare, group, order and feed `min`, `max`, `count_distinct`,
  `select distinct`, `coalesce` and conditionals. The SQL assumes `TEXT` columns
  that hold `YYYY-MM-DD` and `YYYY-MM-DD HH:MM:SS.ffffff`, with all six decimals
  ([premises](../language.md#sqlite-single-files)), and writes a `Text` literal
  beside such a field in that form. SQLite's own `CURRENT_TIMESTAMP` has no
  decimals, so store such a value with them. Run a calendar call on SQLite
  3.46.0 or later.

In a DuckDB project, a condition such as
`o.customer_id == customers.id and year(o.day) == 1997` inside `any` keeps
the equality visible to the planner. DuckDB can use a hash join. If the
argument of `year` can fail, the SQL still guards it with `CASE`.

A statement whose `add_months` or week leaves Pietto's calendar fails, as on
PostgreSQL: `execute()` reports `PIE-R3003` on `duckdb_arrow` and
`sqlite_file` with the `detail` `date_out_of_range`, or for a `Timestamp`
`timestamp_out_of_range`. SQLite itself says `bad JSON path: 'Pietto Date out of
range: ...'` ([calendar calls](../spec/sqlite-project-v1.md#calendar-calls)).

| Surface | Before | Now |
| --- | --- | --- |
| A new call or unit, DuckDB project | PIE-B1003 `select_expression_not_admitted` | SQL |
| A new call or unit, or `Int` arithmetic over a part, SQLite project | PIE-B1003 `expression_not_admitted` | SQL |
| A `Date` or `Timestamp` field, also in a `unique` rule, SQLite file | PIE-B1000 | SQL |
| `select distinct` of a `Date` or `Timestamp` field, SQLite file | PIE-S2334 | SQL |
