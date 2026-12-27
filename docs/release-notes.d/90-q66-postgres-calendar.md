### PostgreSQL emits the calendar parts, `months_between` and `add_months` of a `Timestamp`

Single files and projects for PostgreSQL now emit SQL for every calendar call
that `check` admits, with Python's meanings:

```pietto
shape Visit:
    id: Int
    started_at: Timestamp
    joined_on: Date

source visits: Visit = postgres.table("visits")

query cohorts:
    from visits
    select:
        id
        week = date_trunc("week", started_at)
        weekday = weekday(started_at)
        tenure = months_between(joined_on, date_of(started_at))
        reminder = add_months(started_at, 6)
```

- `quarter`, `weekday`, `day_of_year`, `iso_year` and `iso_week` of a `Date` or
  a `Timestamp`, `second` and `microsecond` of a `Timestamp`, and
  `months_between` are a `bigint`.
- `add_months(t, n)` of a `Timestamp` keeps the time of day and moves the day to
  the end of a shorter month.
- `date_trunc` takes the units `"quarter"` and `"week"`, and `"second"` for a
  `Timestamp`.

A statement whose `add_months` or week leaves Pietto's calendar fails, as an
`add_months` of a `Date` does: `execute()` reports `PIE-R3003` on
`postgres_rows` and `postgres_adbc`, with the new `detail`
`timestamp_out_of_range` for a `Timestamp` before 1000-01-01 or after
9999-12-31 23:59:59.499999, and with `date_out_of_range` for a `Date`
([errors](../execution.md#errors)). Only the first five days of the year 1000
have a week that starts too early. PostgreSQL may test a condition on such a
call before another condition or JOIN that excludes the row, so put the test
inside the call, as in `add_months(t, 1 if year(t) < 9999 else None)`.

A `group by` key may be such a call, and an output may compute further on it, in
a single file as in a project: `next = add_months(week, 1)` beside
`group by week` with `let week = date_trunc("week", started_at)`. `order by` may
name that output, and in a single file `having` may too. Another key may read
the first: `let age = months_between(week, joined_at)` with `group by week, age`.

MySQL, DuckDB and SQLite emit them too, under the next headings
([Expressions](../language.md#expressions)).

| Surface | Before | Now |
| --- | --- | --- |
| A new part, `months_between`, `add_months` of a `Timestamp`, PostgreSQL file | PIE-B1000 | SQL |
| The same, PostgreSQL project | PIE-B1003 `call_signature_not_admitted` | SQL |
| `date_trunc` to a `"quarter"`, `"week"` or `"second"`, PostgreSQL | PIE-B1000, or PIE-B1003 `date_trunc_unit_not_admitted` | SQL |
