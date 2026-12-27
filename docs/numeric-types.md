# Choosing numeric types across databases

For a signed SQL `BIGINT`, write `Int`. For a fixed-point amount with 12
digits including two fractional digits, write `Decimal(12, 2)`. Keep the
database's storage type in the project's
[emission contract](project-package.md#emission-contract-values).

```pietto
shape Invoice:
    id: Int
    amount: Decimal(12, 2) | None
```

A missing amount and a zero amount mean different things. For amounts
`10.00`, `0.00` and NULL, `count()` returns 3, `count(amount)` returns 2
and `min(amount)` returns `0.00`.

Start with [physical storage](#match-the-actual-column), then check the
[operation](#check-the-operation-as-well-as-the-field). The examples cover
[precision and scale](#choosing-a-precision-and-scale),
[computed amounts](#computing-with-money),
[money totals](#summing-money) and [averages](#integer-range-and-averages).

## Match the actual column

| Field | PostgreSQL | MySQL | DuckDB over Arrow | SQLite |
| --- | --- | --- | --- | --- |
| `id` | `bigint` → `pg_int8` | `BIGINT` → `my_bigint`, or `BIGINT UNSIGNED` → `my_ubigint` | `int64` → `arrow_int64` | `INTEGER` → `sqlite_integer` |
| `amount` | `numeric(12,2)` → `pg_numeric` | `DECIMAL(12,2)` → `my_decimal` | `decimal128(12,2)` → `arrow_decimal128` | `TEXT` → `sqlite_decimal_text`, or [two other ways](#exact-amounts-in-sqlite) |

- `Int` runs from −9223372036854775808 to 9223372036854775807.
  DuckDB `HUGEINT` exceeds this domain, and so do the upper values of
  MySQL `BIGINT UNSIGNED`: a project reads such a column as `my_ubigint`,
  and a statement that computes with or returns a value above the
  largest `Int` fails by name. Each unsigned and each small integer of MySQL
  and `YEAR` has [a storage of its own](project-package.md#mysql-integers),
  and `qty - 6` over one is negative where it should be. For a signed 32-bit
  column, keep `Int` and declare `pg_int4` or `my_int` as appropriate. A PostgreSQL single file has
  no such contract. It widens operands that could overflow early,
  so `id + 1` on a 32-bit column can produce 2147483648. Reading `id`
  directly keeps its storage width. A true 64-bit overflow still fails.
  In a PostgreSQL or MySQL project, write the lower bound directly,
  for example `where id >= -9223372036854775808`. Both literal policies
  keep this constant in SQL. For a variable threshold, use a named
  `Int` parameter (see [binding values](execution.md#values)). The positive magnitude `9223372036854775808`
  exceeds the range of `Int`, even inside `-(+9223372036854775808)`.
- `Decimal(p, s)` has `p` total digits and `s` fractional digits.
  Both source fields and query parameters require `1 ≤ p ≤ 65` and
  `0 ≤ s ≤ p`. Emission then checks the selected target's limits.
  A PostgreSQL column declared
  simply `numeric` gives no digits to copy: in a project declare those that its
  values have, and the SQL
  [checks them](project-package.md#numeric-without-digits).
- Use `Float` only when binary floating-point approximation is acceptable.
  Keep money in fixed-point form when it must be exact.
- `total_seconds(ended - started)` is the exact length of a
  [`Duration`](language.md#durations-instants-and-time-zones) in seconds, a
  `Decimal(18, 6)`, on PostgreSQL and MySQL and in DuckDB and SQLite projects. Compute with it as with an
  amount: `total_seconds(sum(d)) / count(d)` is the average of a `Duration` in seconds with
  12 decimal places, where `avg(d)` is a `Duration` of whole microseconds. Where there is no `d` the first fails, as
  0 / 0 does, and `avg(d)` is None.
- A number with a dot in a query is an exact `Decimal` of the digits that it
  writes, and beside a `Float` the nearest binary64
  ([Number literals](language.md#number-literals)). `Float(amount)` converts a
  `Decimal`, and `Decimal(amount, 14, 4)` gives a value another precision and
  scale without rounding it.

### Exact amounts in SQLite

SQLite has no decimal type: a column declared `DECIMAL(10,2)` keeps `10.10` as the
REAL 10.1 and cannot hold a `Decimal` field. The
[SQLite project contract](spec/sqlite-project-v1.md#emission-contract-values) says how the
file keeps a `Decimal` of at most 18 digits: an `INTEGER` column of cents holds
`10.00` as `1000` (`sqlite_decimal_integer`), a `TEXT` column as `10.00`
(`sqlite_decimal_text`), and a `REAL` column as the nearest binary64, for at most
15 digits (`sqlite_decimal_real`). The file reader checks each value first, and
the SQL computes on 64-bit integers
([`Decimal` values](spec/sqlite-project-v1.md#decimal-values)): `sum(amount)` is
exact, and a product past 64 bits fails the statement. A quotient and an `avg`
have [two integers](spec/sqlite-project-v1.md#decimal-quotients-and-averages) and
the 12 decimal places of the other targets, and `round(avg(amount), 2)` is one
rounding of the exact value. A column declared `NUMERIC` cannot be used.

A `sum` of an `Int` is exact in any order of the rows, or fails where the total
leaves signed 64 bits
([integer sums](spec/sqlite-project-v1.md#aggregate-inputs-and-integer-sums)).
A nonnegative `int_range`, a required sign filter or a suitable unique key
makes its SQL shorter and faster.
`avg(Int)` uses floating point. Keep counts and exact integer totals if
you must choose the rounding rule yourself.

## Check the operation as well as the field

These examples use direct fields and ordinary aggregates in projects on
the three targets with a decimal type. A join, a window or an expression inside an aggregate can add
conditions. See [aggregates and grouping](language.md#aggregates-and-grouping)
and the [DuckDB route](spec/duckdb-arrow-route-v1.md).

| Operation | PostgreSQL | MySQL | DuckDB over Arrow |
| --- | --- | --- | --- |
| `count(amount)`, `min(amount)`, `max(amount)` | Supported | Supported | Supported |
| `sum(amount)` | `numeric(31,2)` | `DECIMAL(31,2)` | `decimal128(31,2)` |
| `avg(amount)` | Exact, `Decimal(22, 12)` | The same | The same |
| `median(amount)`, `quantile(amount, 0.95)` | Exact, `Decimal(13, 3)` and `Decimal(14, 4)` ([medians](#medians-of-money)) | The same | The same |
| `amount / qty` and `amount % qty` | Exact, `Decimal(22, 12)` and `Decimal(12, 2)`; fails on a zero divisor ([Decimal division](language.md#decimal-division)) | The same | The same |
| `sum` of a signed 64-bit field | Checked signed 64-bit result | [Checked](language.md#mysql-project-sumint-forms) signed 64-bit result | Checked signed 64-bit result |
| `avg` of a signed 64-bit field | Approximate `Float` | Approximate `Float` for admitted forms | Approximate `Float` |
| `y / z` of two `Float` fields | Fails on a zero divisor ([`Float` division](language.md#float-division)) | Fails on a zero divisor | Fails on a zero divisor |
| `a / b` and `a % b` of two `Int` fields | Fails on a zero divisor ([`Int` division](language.md#int-division)) | Fails on a zero divisor | Fails on a zero divisor |

The table is for projects, with `amount: Decimal(12, 2)` and `qty: Int`. A
single PostgreSQL or MySQL file gives the same averages and quotients of a
`Decimal(p, s)` field. Over a [bare `Decimal`](language.md#bare-decimal-division)
field, which declares no digits, it writes the target's own `AVG` and `/`, whose
digits differ, and warns with PIE-S2114.

### Choosing a precision and scale

The table compares exact casts on PostgreSQL 18.6, MySQL 8.4.12 and DuckDB
2.0.1. Each test cast a string with `s` ones after the decimal point and
compared the full returned value. These are also the width limits Pietto
applies to otherwise supported fixed-point fields and query parameters.

| Declaration | PostgreSQL | MySQL | DuckDB |
| --- | --- | --- | --- |
| `Decimal(30, 30)` | exact | exact | exact |
| `Decimal(31, 31)`, `Decimal(38, 38)` | exact | scale exceeds 30 | exact |
| `Decimal(39, 31)`, `Decimal(65, 65)` | exact | scale exceeds 30 | precision exceeds 38 |
| `Decimal(65, 30)` | exact | exact | precision exceeds 38 |

Choose `p ≤ 38` and `s ≤ 30` when all three targets must store the same
type. For example, `Decimal(38, 38)` represents a fraction strictly between
−1 and 1. A DuckDB query can bind that parameter in a comparison with a
field of the same type. A MySQL project can check the declaration, but
emission rejects the parameter even if it is unused. Reducing its scale
would discard significant digits. No target rounds it to fit.

### Computing with money

A computed `Decimal` has the same type on every target, in a
project and in a single file ([Decimal results](language.md#decimal-results)). For
the `amount` above:

| Expression | Type |
| --- | --- |
| `amount + 1`, `amount * 2` | `Decimal(13, 2)` |
| `amount * 0.0725` | `Decimal(16, 6)` |
| `amount * quantity` with an `Int` field `quantity` | `Decimal(31, 2)` |
| `round(amount, 1)` | `Decimal(12, 1)` |
| `amount / quantity`, `amount / 3` | `Decimal(22, 12)` |
| `coalesce(amount, 0)`, `amount if paid else 0` | `Decimal(12, 2)` |
| `amount * (1 - rate)` with a `Decimal(4, 2)` `rate` | `Decimal(17, 4)` |

A result has at most 38 digits, or as many as a wider field that it reads. A
value that needs more fails the statement with PIE-R3003 `decimal_overflow`, and
no digit is lost without an error. Three limits stop a query before it runs:

- More than 38 decimal places, for example the product of three
  `Decimal(18, 15)` fields, is PIE-S2116 in a single file. Round a factor first:
  `round(a * b, 15) * c`.
- MySQL holds at most 30 decimal places, and computes `+`, `-` and `*` in nine
  groups of nine digits. Past them it would drop decimal places without an error,
  so Pietto refuses the operation.
- A SQLite project holds at most 18 decimal places. There a `round` beside a constant
  quotient of many digits, such as `1.0` divided 10 times by 1.05, can fail for ordinary
  amounts; [round the constant](spec/sqlite-project-v1.md#a-round-beside-a-constant-quotient).

### Summing money

The example amounts give `10.00` on every route. With no rows or only
NULL amounts, `sum(amount)` gives `0.00` and `avg(amount)` gives `None`.
A [missing group](language.md#a-sum-over-no-rows) on the right of a
`left join` can still give `None` for both columns.
The sum of a `Decimal(p, s)` has 19 digits more, capped at 38 unless `p`
itself is larger. Here `sum(amount)` is a `Decimal(31, 2)`. It is exact, or
the statement fails with PIE-R3003 `decimal_overflow`. Projects write it so on
each target, for a field or a computed value such as
`amount * (1 - rate)`, over groups, joined rows, windows and earlier queries, and
single files on PostgreSQL and MySQL.

- MySQL adds values of at most 46 digits: it clamps a stored total past 65
  digits without an error. A project refuses a wider one with PIE-B1004
  `decimal_sum_limit_exceeded`, a single file with PIE-B1000. A single file
  counts a computed value as
  [Aggregates and grouping](language.md#aggregates-and-grouping) states and
  refuses a sum of one that it does not count. A bare `Decimal` adds no
  digits, so a sum of a value that reads one keeps its `SUM` unless the rest
  of the value already passes precision 46. MySQL can still clamp that sum
  where the digits or the decimal places of the bare field's column take the
  value past it.
- DuckDB adds in 128 bits. Where a running total may not fit, the statement
  adds the values above zero and those below zero apart, so it also fails where
  the values of one sign alone have a sum of more than 38 digits. A window with
  a moving frame adds two halves of each value instead, which is slower. Declare
  the bounds of a wide field in the contract to keep the plain sum
  ([Decimal sums](spec/duckdb-arrow-route-v1.md#decimal-sums)). Decimal and
  `Int` fields can also serve as equality keys in
  [admitted JOINs](spec/duckdb-arrow-route-v1.md#admission), where one type of
  at most 38 digits holds both.

### Medians of money

`median(amount)` is halfway between the two middle amounts, and the median of
`0.01` and `0.02` is `0.015`, a `Decimal(13, 3)`. No target rounds it.
`quantile(amount, 0.95)` has the two decimal places of its fraction more, a
`Decimal(14, 4)`. Round the result where fewer are wanted:
`round(median(amount), 2)` is one rounding of the exact value. For the binary64
value write `median(Float(amount))`. Most tools give a rounded or an
approximate median: DuckDB's own `median` of the two amounts above is `0.01`.
See
[Aggregates](language.md#aggregates-and-grouping).

### Why a money average needs a rounding policy

The databases do not agree on the digits of an average or a quotient. Pietto
gives [one answer](language.md#decimal-averages): the exact value, rounded once
to 12 decimal places, or to those of the amounts when they have more, a tie away
from zero, or once to the places and by the [mode](language.md#rounding-modes)
of a `round` around it, as in `round(avg(amount), 2)`.

Try this native SQL on the original database when reviewing an older report,
including compiled SQL from a dbt model. It shows the target's own `/` and
`AVG`, which Pietto writes only over a bare `Decimal` field of a single file.

```sql
WITH payments AS (
    SELECT CAST(0.01 AS DECIMAL(12, 2)) AS amount
    UNION ALL SELECT CAST(0.01 AS DECIMAL(12, 2))
    UNION ALL SELECT CAST(0.02 AS DECIMAL(12, 2))
)
SELECT MIN(amount) / 3 AS third, AVG(amount) AS mean FROM payments
```

| Database and session | Third | Mean |
| --- | --- | --- |
| PostgreSQL 18.6 | `0.00333333333333333333` | `0.01333333333333333333` |
| MySQL 8.4.12, `div_precision_increment = 4` | `0.003333` | `0.013333` |
| MySQL 8.4.12, `div_precision_increment = 9` | `0.00333333333` | `0.01333333333` |
| DuckDB 2.0.1, both results `DOUBLE` | `0.0033333333333333335` | `0.013333333333333334` |

On MySQL, check `SELECT @@SESSION.div_precision_increment` in the session
running the report: a Decimal `AVG` or division keeps that many more decimal
places than its argument, 4 by default. `SET SESSION div_precision_increment
= 18` gives PostgreSQL's places in the table. Do not simply take 30, the
largest value: MySQL keeps at most 65 digits of an average or a quotient that
it stores (over a window, or in a CTE, a derived table or a UNION ALL) and
clamps a larger one to a wrong value without an error. The setting, the digits
of the values and, in a division, the decimal places of the divisor together
must not pass 65: at most 27 for an average of `DECIMAL(38, 2)` values.
Where a sum or an average reads such results, as an average of averages does,
the limit is 46: a setting of 18 then needs values of at most 28 digits, and
`DECIMAL(38, 2)` values need a setting of at most 8
([Aggregates](language.md#aggregates-and-grouping)).
The `mysql_rows` route sets only the time zone and the transaction, so it
runs with the server's value. On DuckDB, even the whole units can change. Two
`DECIMAL(24, 2)` amounts of `9007199254740993.01` and
`9007199254740993.02` averaged to `9007199254740994.0` instead of the
exact `9007199254740993.015`, which `avg(amount)` gives on each target.

### Integer range and averages

1. **Range.** Adding 1 to 9223372036854775807 in a sum exceeds the
   project `Int` result. A MySQL single file can return the exact larger
   `DECIMAL` from native `SUM`. A product of totals can have more than 65
   digits as a plain result. [Using it as a sort key or storing it in the
   query](language.md#mysql-file-int-totals) then fails with error 1690.
   A checked project sum raises an error past signed 64 bits.
   A sum over no rows, or over None alone, is [0](language.md#a-sum-over-no-rows).
2. **Rounding.** The two ends of the `Int` range average to −0.5 exactly.
   PostgreSQL, MySQL and DuckDB convert each `avg(Int)` input to binary64 first.
   The positive endpoint rounds up, so averaging this pair gives 0.0.
   Rounding the final result cannot recover the lost half.

Run the project checks for [PostgreSQL](../examples/README.md#postgresql),
[MySQL](../examples/README.md#mysql), [DuckDB](../examples/README.md#duckdb)
or [SQLite](../examples/README.md#sqlite) with the corresponding source and
contract. Then test the execution route with boundary
values, NULLs and empty groups. A successful emission establishes the SQL
under the stated assumptions. It does not inspect the database.
