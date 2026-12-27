### Compute with durations on PostgreSQL

`emit-sql` and `execute()` take a `Duration` on PostgreSQL, in single files and
projects:

```pietto
query slow_jobs:
    from jobs
    where stopped - started > minutes(30)
    group by worker
    select:
        worker
        busy = sum(stopped - started)
        longest = total_seconds(max(stopped - started))
```

- `stopped - started` is the exact difference of two `Timestamp` or two `Date`
  values. `ts + hours(2)` and `d + days(7)` move a time, and
  `date_bin(minutes(15), ts)` groups it.
- Durations add, subtract and compare, multiply by an `Int`, and are keys of
  `group by`, `order by`, joins and set operations. `sum`, `min`, `max`, `count` and
  the windows take them. A data rule may compute one, as in
  `check(stopped - started <= hours(8))`.
- `execute()` returns one as Arrow `duration[us]`, a `datetime.timedelta` in Python,
  which `to_pandas` and `to_polars` keep and `pietto import compare-results` compares.
  The SQL holds whole microseconds in a `bigint`, exact over the whole range of a
  `Timestamp`.
- A result outside its range fails by name: PIE-R3003 with the new detail
  `duration_overflow` past 999999999999.999999 seconds, and with
  `timestamp_out_of_range` or `date_out_of_range` for a time that leaves 1000-01-01
  to 9999-12-31.

A single file refuses a field that a source declares as a `Duration`, since no column
holds one: declare an `Int` and read it as `microseconds(n)`.
