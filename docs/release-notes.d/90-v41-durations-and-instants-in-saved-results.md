### Save and relay durations and instants

On PostgreSQL and MySQL, `save` and `relay_live` accept queries that return a `Duration` or
an `Instant`. PostgreSQL also supports `save_recoverable` and `recover` for these queries.
A saved read and `verified_export` preserve the Arrow type returned by `execute()`,
`duration[us]` or `timestamp[us, tz=UTC]`, with microsecond precision. You can publish
these results like any other saved result.

- In a reference sink a `Duration` is the number of its microseconds, and an `Instant` the ISO text
  of its time in UTC, such as `2024-01-31T09:00:00+00:00`.
- On MySQL, `save_recoverable` and `recover` refuse a query that reads or computes a `Duration` or an `Instant` with PIE-R1004
  `recovery_form_not_admitted`. `save` takes it.
