### Check calendar parts, `months_between` and more `date_trunc` units

`check`, in single files and projects, and the editor admit the calendar
calls of a `Date` or a `Timestamp`, with Python's meanings:

- `quarter(x)`, `weekday(x)` (Monday 0 to Sunday 6), `day_of_year(x)`,
  `iso_year(x)` and `iso_week(x)` of a `Date` or a `Timestamp`, and
  `second(t)` (whole seconds) and `microsecond(t)` (the fraction alone) of a
  `Timestamp`, each an `Int`;
- `months_between(a, b)` of two `Date` or two `Timestamp` values, the largest
  whole `n` with `add_months(a, n) <= b`, an `Int`;
- `add_months(t, n)` of a `Timestamp`, which keeps the time of day;
- `date_trunc` to a `"quarter"`, a `"week"` (the ISO week, from its Monday)
  or, for a `Timestamp`, a `"second"`.

No target emits them yet. Single-file `emit-sql` refuses each with
PIE-B1000, and project `emit-sql` blocks it with PIE-B1003, whose detail as a
SELECT item is `call_signature_not_admitted` or
`date_trunc_unit_not_admitted` on PostgreSQL and MySQL,
`select_expression_not_admitted` on DuckDB and `expression_not_admitted`
on SQLite; in WHERE, ORDER BY or a window it is the detail of that position.

A wrong argument is PIE-S2104, which names the position and both types, and
a `Date` beside a `Timestamp` in `months_between` names `date_of(ts)`. An
aggregate over such a call reports it too: `count(year(None + n))` of an `Int`
`n` was PIE-S2315, which says nothing of the argument's type. A SQL
or pandas spelling of a part is PIE-S2103 with a hint, also the JSON
`suggestion`, that names the Pietto part: `dayofweek`, `day_of_week`, `dow`
and `isodow` name `weekday(x)`, `weekofyear` and `week` name `iso_week(x)`,
and `dayofyear` and `doy` name `day_of_year(x)`. The editor completes the
eight new names, and the vocabulary file `pietto/vocabulary.json` lists them.

Compatibility:

- A `def` named `second`, `microsecond`, `quarter`, `weekday`,
  `day_of_year`, `iso_year`, `iso_week` or `months_between` is now PIE-S2398,
  with a suggestion to rename it; a call of that name now means the built-in.
- `add_months` of a `Timestamp`, `date_trunc` with the `"quarter"`, `"week"`
  and `"second"` units and calls of the new names passed no `check` before
  (PIE-S2104, PIE-S2103); they pass now, and emission refuses them.
- PIE-S2104 for `add_months` no longer says `add_months takes a Date`; its
  first argument is `expected Date or Timestamp`. The `date_trunc` hint lists
  the new units, and the rename suggestion for a `def add_months` reads `the
  month arithmetic on Date and Timestamp`.
