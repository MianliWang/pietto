### Convert in time zones

`local(i, zone)` and `instant(ts, zone)` take each time zone of the IANA list on PostgreSQL and MySQL,
in single files and projects, and on DuckDB:

```pietto
query orders_by_day:
    from orders
    let day = date_of(local(placed_at, "Europe/Paris"))
    where placed_at >= instant("2024-01-01 00:00:00", "Europe/Paris")
    group by day
    select:
        day
        orders = count()
```

- A local time that the clocks show twice is the first of the two, or the second with
  `instant(ts, zone, "later")`; one that they skip is moved past the gap. `"raise"` fails instead,
  with PIE-R3003 `local_time_duplicate` or `local_time_missing`.
- An index of an `Instant` column serves a comparison with an `instant(...)` of a time that the
  query writes, as above.
- The rules are those of the database server, or of the DuckDB in the wheel. The two server
  images and DuckDB gave Python's answers for every listed zone from 1970 on.
- MySQL converts from 1970 to 2037 and fails for another time with PIE-R3003
  `time_zone_out_of_range`. It needs its time zone tables, which `mysql_tzinfo_to_sql` loads.
- PostgreSQL takes its rules from the operating system's files, which on Debian and Ubuntu lack older
  names such as `US/Eastern` without the package `tzdata-legacy`.
- In a single file convert a converted time in [a table of its own](../language.md#time-zone-sql).
- `execute()` asks the server for the zones of a query before it runs it, and refuses a missing
  one with PIE-R2006 `time_zone_missing`, whose `failure.field` is the zone. With `verify="trust"`,
  in `check()` and in SQL that you run yourself the statement fails by itself.
- SQLite has no time zones: a project refuses each but `"UTC"` with PIE-B1003
  `time_zone_not_admitted`.
