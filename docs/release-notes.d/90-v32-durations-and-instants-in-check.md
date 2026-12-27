### Check durations, instants and time zones

`check`, in single files and projects, and the editor have two new types.
`Duration` is an exact, signed amount of time in microseconds, never months, and
`Instant` a point in time, apart from any zone:

- `b - a` of two `Timestamp`, two `Date` or two `Instant` values is a `Duration`,
  and a `Timestamp` or an `Instant` moves by one: `ts + minutes(30)`. A `Date`
  moves by `days(n)` or `weeks(n)`. Durations add, subtract, compare, multiply by
  an `Int` and divide by one.
- `microseconds(n)` to `weeks(n)` make a `Duration`, and `total_seconds(x)` is
  its exact `Decimal(18, 6)`. `sum`, `avg`, `min`, `max` and the windows take
  one.
- `date_bin(width, ts)` is the start of a bucket of a written width.
- `local(i, "America/New_York")` is the `Timestamp` that clocks there show at an
  `Instant`, and `instant(ts, zone)` the `Instant` of a `Timestamp`, with
  `"earlier"`, `"later"` or `"raise"` for a time that clocks skip or show twice.
  A zone is a literal name of the IANA list of release 2026f; a misspelled one
  names the listed one, which the editor offers as a quick fix. A zone read from
  a column is refused.

PostgreSQL, MySQL, SQLite and, in projects, DuckDB emit SQL for a `Duration` and, but for a SQLite
single file, for an `Instant`, as the entries on durations, instants and time zones say.
`emit-sql` refuses the rest with PIE-B1000 in a file and
PIE-B1003 in a project.

Compatibility:

- A `def` named `microseconds`, `milliseconds`, `seconds`, `minutes`, `hours`,
  `days`, `weeks`, `total_seconds`, `local`, `instant` or `date_bin` is now
  PIE-S2398, with a suggestion to rename it, and a top-level constant of one of
  these names, such as `days: Int = 30`, is PIE-S2391: rename it where it is
  declared, read, imported and given to `--set`. A field, a `let`, a parameter and
  an output keep such a name. A type, shape or enum named `Duration` or `Instant`
  keeps its meaning.
- Arithmetic on two times and with these calls passed no `check` before
  (PIE-S2105, PIE-S2103); it passes now.
- Messages changed: PIE-S2105 for a `Date` or a `Timestamp` names what it takes,
  PIE-S2314, PIE-S2315 and PIE-S2397 list the new types, PIE-S2104 for `abs` lists
  `Duration`, PIE-S2315 for `min`, `max`, `sum` or `avg` of such an operator names
  the way that PIE-S2105 names, PIE-S2104 for `second(5)` names `seconds(n)`, and PIE-S2103 for
  `datediff`, `date_diff`, `timestampdiff`, `age` and `epoch` names the Pietto
  form, also as the `suggestion`. PIE-S2002 for `TimestampTz` names `Instant`,
  and for `Interval` `Duration`.
