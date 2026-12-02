### Single-file MySQL `date_trunc` of a `Timestamp` is `DATETIME(6)`

Single-file MySQL SQL now casts each `date_trunc` of a `Timestamp` to
`DATETIME(6)`, the MySQL type of a `Timestamp` field, so
`date_trunc("month", at)` is

``CAST(TIMESTAMP(DATE_SUB(DATE(`at`), INTERVAL (DAYOFMONTH(`at`) - 1) DAY)) AS DATETIME(6))``

and `max(t)` after `let t = date_trunc("month", at)` is the `MAX` of that.
Before, the value was `TIMESTAMP(...)` alone, a `DATETIME` without
fractional seconds digits, so its column, or the column of its `min` or
`max`, was a `DATETIME` where a `Timestamp` field's column is a
`DATETIME(6)`; the values were the same. A native MySQL 8.4.12 run of each
unit as a row value and as a `min` and a `max`, a grouped `max` of the
`month`, a `Timestamp | None` at the `hour` and a `day` around a `minute`
returns the same rows as before, now in `DATETIME(6)` columns.

- Breaking: each single-file MySQL statement with a `date_trunc` of a
  `Timestamp` has new SQL, and the column of that value, or of a value
  computed from it such as its `min` or `max`, a `coalesce` or a
  conditional, is a `DATETIME(6)`, which MySQL prints with six fractional
  digits (`2025-01-01 00:00:00.000000`) where the `DATETIME` printed none
  (`2025-01-01 00:00:00`). The owner authorized this change of the public
  SQL as an item of its own.
- Unchanged: a `date_trunc` of a `Date`, PostgreSQL SQL, and MySQL project
  emission, which still refuses a `date_trunc` (PIE-B1003
  `scalar_call_signature_not_admitted`).

Compatibility: these outputs of single-file `emit-sql --dialect mysql`
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | `date_trunc(unit, x)` of a `Timestamp` `x`, for each unit | `TIMESTAMP(...)` | `CAST(TIMESTAMP(...) AS DATETIME(6))` |
| MySQL column type | such a value, or a value computed from it such as its `min` or `max`, a `coalesce` or a conditional | `DATETIME` | `DATETIME(6)` |

No diagnostic code is added and no JSON shape changes.

Known limitations:

- A `Timestamp` constant or `--set` value without fractional seconds, or
  whose fractional seconds are zero (also when written `.000000`), is
  still written without them, as `TIMESTAMP '2024-01-31 08:30:00'`, which
  MySQL types as a `DATETIME(0)`: the column of such a value, or of its
  `min` or `max`, stays a `DATETIME`, not a `DATETIME(6)`. A value with
  nonzero fractional seconds is written with six digits
  (`TIMESTAMP '2024-01-31 08:30:00.250000'`) and is a `DATETIME(6)`.
