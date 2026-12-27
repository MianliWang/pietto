### Compute with durations in SQLite single files

`emit-sql FILE --dialect sqlite` takes a `Duration`, and gives the values that a SQLite
project and PostgreSQL give:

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

- `stopped - started`, `ts + hours(2)`, `d + days(7)`, `date_bin(minutes(15), ts)`, and
  `+`, `-` and `*` of durations have the SQL of a [SQLite
  project](../spec/sqlite-project-v1.md#durations). `d / 2` gives the values of a project
  too. Data rules take them all.
- A result holds whole microseconds in an INTEGER. A `Duration` is a key of `group by`,
  `order by`, windows and joins, and `sum`, `min`, `max`, `count` and the windows take one.
- A result outside its range fails the statement, whose error names the range that it
  left: `Pietto Duration overflow`, `Pietto Timestamp out of range` or `Pietto Date out of
  range`. A divisor of 0 is `Pietto Duration division by zero`.

For an average of durations, write `sum(d) / count(d) if count(d) > 0 else None`.
The guard keeps an empty input or a group of only None from dividing by zero.
The sum itself must fit in a `Duration`. A SQLite single file still refuses
`avg(d)` and `total_seconds(d)` (PIE-B1000). The latter returns a `Decimal`.

A SQLite single file has no way to write a time to subtract. `ts - "2024-01-01 00:00:00"` is
PIE-S2105, whose hint names a top-level constant, and such a file takes none. Subtract a
column, or write the query in a project.
