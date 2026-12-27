### Compute with instants

`emit-sql`, `execute()` and `check()` take an `Instant`, a point in time that every clock
shares, on the four targets; on SQLite in projects:

```pietto
query expiring:
    from sessions
    where last_seen + hours(2) < instant("2024-03-10 09:00:00", "UTC")
    select:
        id
        idle = instant(now(), "UTC") - last_seen
        seen_on = date_of(local(last_seen, "UTC"))
```

- PostgreSQL reads an `Instant` from a `timestamptz`, MySQL from a `TIMESTAMP` or from a
  `DATETIME` that holds UTC, DuckDB from Arrow `timestamp[us, tz=UTC]`, and a SQLite project from
  the text of a timestamp or an integer of microseconds since 1970.
- `j - i` is a `Duration`, `i + hours(2)` an `Instant`, `local(i, "UTC")` a `Timestamp` and
  `instant(ts, "UTC")` the way back. An `Instant` compares, is a key, and stands in
  aggregates, windows, JOINs and the time test of an `asof` JOIN, as a `Timestamp` does.
  `collect` does not take one yet (PIE-S2803): collect `local(i, "UTC")`.
- A moved `Instant` outside 1000-01-01 to 9999-12-31 23:59:59.499999 in UTC fails with PIE-R3003
  `instant_out_of_range`.
- `execute()` returns Arrow `timestamp[us, tz=UTC]`, which `pietto.interop` hands to pandas and
  Polars.
- `pietto contract draft` gives a `timestamptz`, a MySQL `TIMESTAMP` or an Arrow
  `timestamp[us, tz=UTC]` column the type `Instant`, where it left the column out. The contract
  of a MySQL `TIMESTAMP` needs the premise `session_time_zone` with the value `"+00:00"`, which the draft
  adds; without it `emit-sql` gives PIE-B1004 `session_time_zone_premise_missing`, and with
  another value PIE-B1005 `session_time_zone_premise_mismatch`.
- `pietto import compare-results` compares such columns of two result files, in a CSV file
  with their offset from UTC, as in `2024-03-10 09:00:00+00`, and `pietto import` declares one
  as an `Instant`.

The entry on time zones says what converts in another zone than `"UTC"`. The `duckdb_arrow` route now sets DuckDB's `TimeZone` to `UTC` in its
own session.

### Read times of any precision

A project reads a `timestamp`, `timestamp(3)`, `DATETIME` or `DATETIME(3)` column as a `Timestamp`,
and the same precisions of `timestamptz` and MySQL `TIMESTAMP` as an `Instant`. Before, a contract
took six decimal places alone, and `pietto contract draft` left the others out. The contract states
the places as `fractional_seconds`, 0 to 6, and each attempt compares them with the column's. The
values of a result are microseconds, as before.

On MySQL the SQL reads a `TIMESTAMP` as `CAST(... AS DATETIME(6))`, since MySQL would convert the
other side of a comparison to look it up in an index. A comparison with times that the query writes
and the column can hold, such as `seen >= instant("2024-01-01 00:00:00", "UTC")`, reads the column
itself, so that an index serves it.
