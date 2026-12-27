### Compute with durations on DuckDB

`emit-sql --project`, `execute()` and `check()` take a `Duration` on DuckDB, as on
PostgreSQL:

```pietto
query busy_quarters:
    from jobs
    let took = stopped - started
    let quarter_hour = date_bin(minutes(15), started)
    where took > minutes(5)
    group by quarter_hour
    select:
        quarter_hour
        busy = sum(took)
        longest = total_seconds(max(took))
```

- `stopped - started`, `ts + hours(2)`, `d + days(7)`, `date_bin`, `total_seconds` and
  arithmetic, comparisons, keys, aggregates and windows of a `Duration` stand in every
  clause, also over the tables of a query.
- The SQL computes with a `BIGINT` of microseconds, and `execute()` returns Arrow
  `duration[us]`.
- A result outside its range fails with PIE-R3003 `duration_overflow`,
  `timestamp_out_of_range` or `date_out_of_range`. Where the values cannot leave the
  range, as in `stopped - started`, the SQL has no test.
