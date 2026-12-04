### Single-file MySQL `nullif` of `Date` values keeps its type

Incompatible change of the public MySQL SQL: single-file MySQL SQL now
writes a `nullif` of `Date` values as
``CAST(CAST(NULLIF(`a`, `b`) AS CHAR) AS DATE)``, where it wrote
``NULLIF(`a`, `b`)``, as it writes one of `Timestamp` values cast back to
a `DATETIME(6)`. MySQL types a `NULLIF` of two `DATE` values as a
`VARCHAR`, so the column of such a `nullif`, or of a value computed from
it such as its `max`, its `coalesce` or a GROUP BY or ORDER BY key of it,
was a `VARCHAR(10)`, and that of `nullif(None, d)` had MySQL's `NULL`
type, where `nullif(T, T)` is a `T`. In `year`, a comparison with a
field, `date_trunc("year", ...)`, `date_trunc("month", ...)` and
`add_months` of such a `nullif` MySQL read it as a number. It read a date
of the years 1 to 99, such as `0024-06-06`, as the number 240606 with a
two-digit year, so without a warning `year` gave 2024, the `date_trunc`s
and `add_months` gave dates of the year 2024, and `nullif(a, b) == a` was
false. It read a date of the years 100 to 999, such as `0999-12-31`, as
no date, so the `date_trunc`s and `add_months` were NULL, with warning
1292, and a CREATE TABLE AS of them failed. Its other values, such as its
`month`, its `day` and its comparison with a constant, were the same. The
text of the `NULLIF` is exact, so its cast back keeps the value and gives
the declared type.

- Breaking: each single-file MySQL statement with a `nullif` of `Date`
  values has new SQL, and its column, or the column of a value computed
  from it such as its `max` or `coalesce`, is a `DATE` where it was a
  `VARCHAR(10)`. The owner authorized this change of the public MySQL
  SQL as an item of its own.
- Fixed: `year`, `date_trunc`, `add_months` and a comparison with a field
  of a `Date` `nullif` read its exact value, also for a date of the years
  1 to 999.
- Unchanged: PostgreSQL SQL, and a MySQL project's refusal of a `nullif`
  of `Date` values (PIE-B1003 `scalar_call_signature_not_admitted`).

A native MySQL 8.4.12 run of single-file SQL of a `Date` `nullif` as a
row value, with a constant first and with `None` first, in `year`,
`month`, `day`, `date_trunc` by year, by month and by day and
`add_months`, compared with a constant and with a field, under WHERE, as
a `max`, as a GROUP BY and an ORDER BY key and in `coalesce`, over dates
from `0001-01-01` to `9999-12-31`, returns the values of the Pietto
`nullif` in each case, each such `Date` column a `DATE`; before, `year`,
the `date_trunc`s by year and by month, `add_months` and the comparisons
with a field were wrong for the dates of the years 1 to 99, and the
`date_trunc`s and `add_months` were NULL for those of the years 100 to
999.

Compatibility: these outputs of single-file `emit-sql --dialect mysql`
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | `nullif(a, b)` of `Date` values | ``NULLIF(`a`, `b`)`` | ``CAST(CAST(NULLIF(`a`, `b`) AS CHAR) AS DATE)`` |
| MySQL column type | such a `nullif`, or a value computed from it such as its `max` or `coalesce` | `VARCHAR(10)`, or `NULL` for `nullif(None, d)` | `DATE` |
| Values | `year`, `date_trunc` by year or month, `add_months` or a comparison with a field, of a `Date` `nullif` of a date of the years 1 to 99 | those of the date read with a two-digit year, such as 2024 for `year` of `0024-06-06` and false for `nullif(a, b) == a` | those of the date |
| Values | `date_trunc` by year or month, or `add_months`, of a `Date` `nullif` of a date of the years 100 to 999 | NULL, with warning 1292 | those of the date |

No diagnostic code is added and no JSON shape changes.

### Single-file MySQL `year` is a signed integer

Incompatible change of the public MySQL SQL: single-file MySQL SQL now
writes `year(x)` as ``CAST(YEAR(`x`) AS SIGNED)``, where it wrote
``YEAR(`x`)``, the spelling MySQL project SQL already has. MySQL types
`YEAR(x)` as its `YEAR` type, an unsigned year from 1901 to 2155, where
`year` gives an `Int`: the column of `year(x)`, or of its `max` or `min`,
a conditional of it or a GROUP BY or ORDER BY key of it, was such a
`YEAR` column, or an unsigned integer, and a CREATE TABLE AS of it failed
(error 1264) for a year outside 1901 to 2155, such as 1000 or 9999.
Arithmetic on it was unsigned, so `year(day) + 1` was an `INT UNSIGNED`
column and `year(day) - 3000` failed (error 1690, `BIGINT UNSIGNED value
is out of range`) where Pietto's value is negative. Each such column is
now a signed `BIGINT`, the type of an `Int` field, and
`year(day) - 3000` returns its value; the other values are the same.

- Breaking: each single-file MySQL statement that calls `year` has new
  SQL, and the column of `year(x)`, or of a value computed from it such
  as its `max`, `min`, a conditional of it, its `coalesce` or
  `year(x) + 1`, is a `BIGINT` where it was a `YEAR` or an unsigned
  integer, or, for its `coalesce` with an `Int`, a signed integer that a
  CREATE TABLE AS made an `INT`. The owner authorized this change of the
  public MySQL SQL as an item of its own.
- Fixed: a CREATE TABLE AS of a `year` outside 1901 to 2155 keeps the
  year, and arithmetic on `year` that gives a negative value, such as
  `year(day) - 3000`, returns it where MySQL refused it.
- Unchanged: PostgreSQL SQL; MySQL project SQL, which already writes
  `CAST(YEAR(x) AS SIGNED)`; and single-file MySQL `month`, `day`,
  `hour`, `minute` and `sign`, which MySQL returns as signed integers.

A native MySQL 8.4.12 run of single-file SQL of `year` of a `Timestamp`
and a `Date` field, of nullable fields, of a constant and a `--set`
value, of a `Timestamp` and a `Date` `nullif`, in `+ 1` and `- 3000`,
under WHERE, as a GROUP BY and an ORDER BY key, as a `max` and a `min`,
in `coalesce` and in a conditional, over years from 999 to 9999, returns
the values of the Pietto `year` in each case, each such column a signed
`BIGINT` that a CREATE TABLE AS keeps; before, 11 of these 14 statements
had a `YEAR` or unsigned column, 7 of them failed in a CREATE TABLE AS
(error 1264), and `year(day) - 3000` failed (error 1690).

Compatibility: these outputs of single-file `emit-sql --dialect mysql`
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | `year(x)` | ``YEAR(`x`)`` | ``CAST(YEAR(`x`) AS SIGNED)`` |
| MySQL column type | `year(x)`, or a value computed from it such as its `max`, `min`, a conditional of it, its `coalesce` or `year(x) + 1` | `YEAR`, or an unsigned integer; for its `coalesce` with an `Int`, a signed integer that a CREATE TABLE AS makes an `INT` | `BIGINT` |
| CREATE TABLE AS | such a column holding a year outside 1901 to 2155 | error 1264 | the year |
| Values | arithmetic on `year(x)` that gives a negative value, such as `year(day) - 3000` | error 1690 | the value |

No diagnostic code is added and no JSON shape changes.
