### Single-file MySQL `Timestamp` constants are `DATETIME(6)`

Incompatible change of the public MySQL SQL: single-file MySQL SQL now
writes every read of a `Timestamp` constant or `--set` value with six
fractional digits, also when they are zero, so after
`stamp0: Timestamp = "2024-01-31 08:30:00"` a read of `stamp0` is
`TIMESTAMP '2024-01-31 08:30:00.000000'` where it was
`TIMESTAMP '2024-01-31 08:30:00'`. MySQL types such a literal by its
fractional digits, so the old spelling was a `DATETIME` without fractional
seconds digits where a `Timestamp` field's column is a `DATETIME(6)`: the
column of such a read, or of a value computed only from such reads, such as
its `min` or `max` (`max(t)` after `let t = stamp0`), a conditional or a
two-argument `min` or `max` of them, was a `DATETIME`. It is now a
`DATETIME(6)`, which MySQL prints with six fractional digits
(`2024-01-31 08:30:00.000000`); the values are the same. The `date_trunc`
repair of this release made the same change for `date_trunc`, and the
`nullif` repair below makes it for a `nullif` of such reads.

- Breaking: each single-file MySQL statement that reads a `Timestamp`
  constant or `--set` value whose fractional seconds are zero (also when
  written `.000000`) has new SQL, wherever the constant is read: SELECT
  items, `let` values, WHERE, a GROUP BY or ORDER BY key computed from it,
  comparisons and function arguments. A column whose `Timestamp` value
  is computed only from such reads is a `DATETIME(6)` where it was a
  `DATETIME`. The owner authorized this change of the public SQL as an
  item of its own.
- Unchanged: a value with nonzero fractional seconds, which was already
  written with six digits, PostgreSQL SQL, and MySQL project emission,
  which refuses constants (PIE-S2392).

A native MySQL 8.4.12 run of such a read as a row value, as a `min` and a
`max`, as a grouped `max`, in a WHERE comparison and equality, in a GROUP BY
key and an ORDER BY key, in `coalesce`, a two-argument `max`, a
conditional, `date_trunc`, `hour` and `date_of`, and of a `--set` value,
and a review run of a conditional and a two-argument `min` of two such
reads, return the same rows as before, each `Timestamp` column now a
`DATETIME(6)`.

Compatibility: these outputs of single-file `emit-sql --dialect mysql`
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | a read of a `Timestamp` constant or `--set` value whose fractional seconds are zero | `TIMESTAMP '2024-01-31 08:30:00'` | `TIMESTAMP '2024-01-31 08:30:00.000000'` |
| MySQL column type | a column whose `Timestamp` value is computed only from such reads, such as the read, its `min` or `max`, a conditional or a two-argument `min` or `max` of them | `DATETIME` | `DATETIME(6)` |

No diagnostic code is added and no JSON shape changes.

### MySQL `nullif` of `Timestamp` values keeps its type and value

Incompatible change of the public MySQL SQL: single-file MySQL SQL now
writes a `nullif` of `Timestamp` values as
``CAST(CAST(NULLIF(`a`, `b`) AS CHAR) AS DATETIME(6))``, where it wrote
``NULLIF(`a`, `b`)``, and MySQL project SQL writes it the same way. MySQL
types a `NULLIF` of two `DATETIME` values as a `VARCHAR`, so the column of
such a `nullif`, or of its `min`, `max` or `coalesce`, was a
`VARCHAR(26)`, where `nullif(T, T)` is a `T`. Where MySQL needs a
temporal value from it, as in `hour`, `minute`, `date_of`, `year`,
`month`, `day` or `date_trunc` of the `nullif` or in its comparison with
a field, it read it as a number rounded to the second, so such results
could be wrong for a value with fractional seconds: with a different
`maybe`, `hour(nullif(at, maybe))` was 11 and `minute(nullif(at, maybe))`
0 for an `at` of `2024-12-31 10:59:59.999999`;
`date_of(nullif(at, maybe))` was `2025-01-01`, and `year`, `month` and
`day` of it 2025, 1 and 1, for an
`at` of `2024-12-31 23:59:59.999999`, and each was the next day's for any
`at` from 23:59:59.5 on; and `nullif(at, maybe) == at` was false for an
`at` of `2024-03-01 10:00:00.123456`. A MySQL project's `hour`, `minute`,
`date_of`, `year`, `month` and `day` of such a `nullif` and its comparison
with a field were wrong the same way, and the execution reader refused the
column of a query returning such a `nullif` (`EXECUTION_METADATA`): its
compiled column is a `DATETIME(6)` and a `VARCHAR` arrived, or a `NULL`
column for `nullif(None, x)`. The text of the `NULLIF` is exact, so its
cast back keeps the value and gives the declared type; a `CAST` of the
`NULLIF` itself would round it as the functions did.

- Breaking: each MySQL statement with a `nullif` of `Timestamp` values
  has new SQL, and its column, or the column of a value computed from it
  such as its `min`, `max` or `coalesce`, is a `DATETIME(6)` where it was
  a `VARCHAR(26)`. The owner authorized this change of the public MySQL
  SQL as an item of its own.
- Fixed: `hour`, `minute`, `date_of`, `year`, `month`, `day` and
  `date_trunc` of a `Timestamp` `nullif`, and its comparison with a field,
  read its exact value, single-file and in a MySQL project; the column of a
  MySQL project query that returns such a `nullif` now arrives as a
  `DATETIME`, the metadata the execution reader accepts.
- Unchanged: PostgreSQL SQL; a single-file MySQL `nullif` of `Date`
  values, still ``NULLIF(`a`, `b`)``, which MySQL types as a
  `VARCHAR(10)` of the same dates, and a MySQL project's refusal of one
  (PIE-B1003 `scalar_call_signature_not_admitted`); a MySQL `nullif` of
  any other type, which MySQL already returns with the protocol type of
  its first argument.

A native MySQL 8.4.12 run of single-file SQL of a `Timestamp` `nullif` as
a row value, with a constant first, in `hour`, `minute`, `date_of`, `year`,
`month`, `day` and `date_trunc`, compared with a constant and with a field,
under WHERE, as a `min` and `max`, as a GROUP BY and an ORDER BY key, in
`coalesce` and nested, and of MySQL project SQL of a `Timestamp`
`nullif` as a row value, in `hour`, `minute`, `date_of`, `year`, `month`
and `day`, compared with a field, in `coalesce`, nested and with `None`
first, over values with fractional seconds at the end of a minute, an
hour, a day and a year, returns the values of the Pietto `nullif` in each
case, each such column a `DATETIME(6)`.

Compatibility: these outputs change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | single-file MySQL `nullif(a, b)` of `Timestamp` values | ``NULLIF(`a`, `b`)`` | ``CAST(CAST(NULLIF(`a`, `b`) AS CHAR) AS DATETIME(6))`` |
| SQL | MySQL project `nullif(a, b)` of `Timestamp` values | ``NULLIF(`s0`.`a`, `s0`.`b`)`` | ``CAST(CAST(NULLIF(`s0`.`a`, `s0`.`b`) AS CHAR) AS DATETIME(6))`` |
| MySQL column type | such a `nullif`, or a value computed from it such as its `min`, `max` or `coalesce` | `VARCHAR(26)` | `DATETIME(6)` |
| Values | `hour`, `minute`, `date_of`, `year`, `month`, `day` or `date_trunc` of a `Timestamp` `nullif`, or its comparison with a field, for a value with fractional seconds | computed from the value rounded to the second | computed from the value |
| Execution reader | the column of a MySQL project query that returns a `Timestamp` `nullif` | a `VARCHAR`, or `NULL` for `nullif(None, x)`, refused (`EXECUTION_METADATA`) | a `DATETIME`, accepted |

No diagnostic code is added and no JSON shape changes.
