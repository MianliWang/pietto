### MySQL emits the calendar parts, `months_between` and `add_months` of a `Timestamp`

Single files and projects for MySQL now emit SQL for the calendar calls that
PostgreSQL does, and `execute()` returns the same values on `mysql_rows`:

```pietto
shape Visit:
    id: Int
    started_at: Timestamp
    joined_on: Date

source visits: Visit = mysql.table("visits")

query cohorts:
    from visits
    select:
        id
        week = date_trunc("week", started_at)
        weekday = weekday(started_at)
        tenure = months_between(joined_on, date_of(started_at))
        reminder = add_months(started_at, 6)
```

- `quarter`, `weekday`, `day_of_year`, `iso_year`, `iso_week`, `second`,
  `microsecond` and `months_between` are signed integers, so that a difference
  of two of them may be negative.
- `months_between(a, b)` is Pietto's count, not that of MySQL's
  `TIMESTAMPDIFF(MONTH, a, b)`: from 2024-01-31 to 2024-02-29 it is 1, where
  MySQL's is 0.
- `date_trunc` takes the units `"quarter"` and `"week"`, and `"second"` for a
  `Timestamp`, whose result is a `DATETIME(6)`.

MySQL gives NULL where an `add_months` leaves its range, and a date before
1000-01-01 where a week does. Pietto's SQL fails the statement instead, with
error 1690: `execute()` reports `PIE-R3003` with the `detail`
`timestamp_out_of_range`, or for a `Date` `date_out_of_range`, as on PostgreSQL
([errors](../execution.md#errors)). A `where` in the relation that computes the call
keeps such a row out ([which filters do](../language.md#filtered-values)). Elsewhere
MySQL may compute the call for a row that no result reads, so put the test inside the
call, as in `add_months(t, 1 if year(t) < 9999 else None)`.

| Surface | Before | Now |
| --- | --- | --- |
| A new part, `months_between`, `add_months` of a `Timestamp`, MySQL file | PIE-B1000 | SQL |
| The same, MySQL project | PIE-B1003 `call_signature_not_admitted` | SQL |
| `date_trunc` to a `"quarter"`, `"week"` or `"second"`, MySQL | PIE-B1000, or PIE-B1003 `date_trunc_unit_not_admitted` | SQL |
