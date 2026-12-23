### `Float` totals on MySQL, one zero, and averages without a sum of squares

A MySQL project now emits `sum` and `avg` of a `Float`, over the whole relation,
grouped, over JOIN rows without fan-out, in later stages and over a window. They
were BLOCKED with PIE-B1004 `float_aggregate_finite_result_proof_missing`. A
single MySQL file writes the same SQL and keeps a `Float` total over a window.

```pietto
query totals:
    from readings
    group by station
    select:
        station
        total = sum(level)
        mean = avg(level)
```

MySQL 8.4 raises no error where a DOUBLE sum leaves binary64. The client gets
`0.0`, and a window or a temporary table keeps the largest DOUBLE. `0.2.7`
returned those wrong totals from single files. MySQL SQL now adds the halves too:

```sql
CASE WHEN ABS(SUM(`level`)) < 1e300 THEN SUM(`level`) + 0e0 ELSE SUM(`level` * 0.5e0) * 2e0 END
```

An overflowed total fails the statement with error 1690 (SQLSTATE 22003), and
`failure.detail` is `float_overflow`. A total in range keeps its value.

**The SQL of every `Float` `sum` and `avg` changes on PostgreSQL and MySQL**, and
a bundle or saved job of such a query needs a new compile, as for any new build:

| Surface | `0.2.7` | Now |
| --- | --- | --- |
| PostgreSQL project, `sum(x)` | `SUM(x)` | `SUM(x) + 0.0` |
| PostgreSQL project, `avg(x)` | `AVG(x)` | `(SUM(x) + 0.0) / COUNT(x)` |
| PostgreSQL single file, `sum(x)` | `SUM(x)` | `SUM(x + 0.0)` |
| PostgreSQL single file, `avg(x)` | `AVG(x)` | `SUM(x + 0.0) / COUNT(x)` |
| MySQL single file, `sum(x)` | `SUM(x)` | the guarded sum above |
| MySQL single file, `avg(x)` | `AVG(x)` | the guarded sum `/ COUNT(x)` |
| MySQL project, `sum(x)` and `avg(x)` | BLOCKED PIE-B1004 | VERIFIED, as a single file |
| MySQL, a window `sum` or `avg` of a `Float` or `avg` of an `Int` | the session's `windowing_use_high_precision` | the statement sets it `ON` |
| Project JSON, the R13 evidence of a PostgreSQL `avg` | `overflow` | `overflow`, `underflow` |

Totals and averages keep their values, but for these:

- A `sum` of only `-0.0` is `0.0`, as on DuckDB and SQLite. PostgreSQL gave `-0.0`,
  and so did MySQL where it grouped in a temporary table.
- A PostgreSQL `avg` no longer fails where the sum of squares overflows, about
  |x| > 1e154. It now fails where the mean of a sum that is not zero rounds to
  zero; MySQL gives `0.0` or `-0.0` there.
- Over a PostgreSQL `real` column, which only a single file can read, a `sum` is
  now added in double precision. `SUM(x)` added in `real`: it gave 16777216 for
  40 million rows of `1.0`, and it failed past 3.4e38.
- Over a PostgreSQL integer column that a single file declares `Float`, a `sum` is
  now a `numeric` with one decimal place, `4.0`, where it was a whole number, and an
  average of large `bigint` values can show one more decimal place.
- Over a MySQL `DECIMAL` or `BIGINT` column that a single file declares `Float`,
  the values are still added exactly, but the total is then rounded to a DOUBLE,
  where it was a DECIMAL. `avg` divides that DOUBLE: the average of `0.01`, `0.01`
  and `0.02` is `0.013333333333333334`, and was `0.013333`. A grouped total past
  MySQL's 65 digits still becomes the largest number of 65 digits without an error,
  which only `DECIMAL` values of more than 46 digits can reach: a column that wide, or
  a computed value, such as a product of two narrower columns.
- Over a PostgreSQL integer column that a single file declares `Float`, a `sum` is
  now a `numeric`, `4294967298.0` where it was the `bigint` `4294967298`, and an
  `avg` of large `bigint` values can show one more decimal place.

Near 1e308 a partial sum can still leave binary64 where the total or the mean is
finite. It depends on the order in which the database adds the rows, so one
database can fail where another gives the value
([Float totals](../language.md#float-totals)).

In project JSON the forms add the `syntax` roles `total_zero`, `mean_open`,
`mean_close`, `mean_divide`, `total_guard_open`, `total_guard_small`,
`total_guard_else`, `total_guard_half` and `total_guard_close`.
