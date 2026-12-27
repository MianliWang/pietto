### Compute with durations on MySQL

`emit-sql` and `execute()` take a `Duration` on MySQL as on PostgreSQL, in single files
and projects, with the same values and the same failures:

```pietto
query slow_jobs:
    from jobs
    let quarter = date_bin(minutes(15), stopped)
    let until = stopped + hours(2)
    where stopped - started > minutes(30)
    group by worker
    select:
        worker
        busy = sum(stopped - started)
        last_quarter = max(quarter)
        due = max(until)
```

- The SQL holds whole microseconds in a `BIGINT`, exact over the whole range of a
  `Timestamp`, and `mysql_rows` returns them as Arrow `duration[us]`, a
  `datetime.timedelta` in Python. A data rule may compute one too.
- A result outside its range fails with PIE-R3003 and the detail `duration_overflow`,
  `timestamp_out_of_range` or `date_out_of_range`. Where you run the SQL yourself, the
  statement ends with error 1690, and the sum that MySQL quotes begins with
  8223372036854775808, 8939359512055275808 or 9223372036851488626. Inside an
  `INSERT .. SELECT` or a `CREATE TABLE .. AS`, a product or a `sum` past 64 bits ends with
  error 1292.
- In a project a `full join` takes a `Duration` as a key, on MySQL and on PostgreSQL.
