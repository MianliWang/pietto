### Compute with durations in SQLite projects

`emit-sql --project` and `execute()` on `sqlite_file` take a `Duration` in a SQLite
project, with the values that PostgreSQL gives:

```pietto
query slow_jobs:
    from jobs
    where stopped - started > minutes(30)
    group by worker
    select:
        worker
        busy = sum(stopped - started)
        longest = max(stopped - started)
```

- `stopped - started` is the exact difference of two `Timestamp` or two `Date`
  values. `ts + hours(2)` and `d + days(7)` move a time, and
  `date_bin(minutes(15), ts)` groups it.
- Durations add, subtract and compare, multiply by an `Int`, and are keys of
  `group by`, `order by`, `distinct` and joins. `sum`, `min`, `max`, `count` and the
  windows take them.
- The SQL holds whole microseconds in an INTEGER, and `execute()` returns Arrow
  `duration[us]`, a `datetime.timedelta` in Python.
- `total_seconds(d)` is the exact seconds of one, a `Decimal(18, 6)`, which takes part in
  arithmetic, keys and aggregates as any `Decimal` does.
- A result outside its range fails by name: PIE-R3003 with `duration_overflow`,
  `timestamp_out_of_range` or `date_out_of_range`. A `sum` fails only where its total
  leaves the range, not where a partial sum does.

An operation with a literal `None`, such as `ts - None`, is still refused there
(PIE-B1003). The suggestions of the PIE-B1003 details
`query_shape_not_admitted`, `window_not_admitted`, `expression_not_admitted`,
`aggregate_not_admitted` and `group_key_not_admitted` now name `Duration`.
