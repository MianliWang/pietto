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
| `id` | `bigint` → `pg_int8` | signed `BIGINT` → `my_bigint` | `int64` → `arrow_int64` | `INTEGER` → `sqlite_integer` |
| `amount` | `numeric(12,2)` → `pg_numeric` | `DECIMAL(12,2)` → `my_decimal` | `decimal128(12,2)` → `arrow_decimal128` | No `Decimal` mapping |

- `Int` runs from −9223372036854775808 to 9223372036854775807.
  MySQL `BIGINT UNSIGNED` and DuckDB `HUGEINT` exceed this domain.
  Declaring a smaller range does not turn an unsigned column into a
  signed one. For a signed 32-bit column, keep `Int` and declare
  `pg_int4` or `my_int` as appropriate. A PostgreSQL single file has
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
  simply `numeric` gives no fixed precision and scale to copy.
- Use `Float` only when binary floating-point approximation is acceptable.
  Keep money in fixed-point form when it must be exact.

### Exact amounts in SQLite

The [SQLite project contract](spec/sqlite-project-v1.md#emission-contract-values)
requires a `STRICT` table. If you control the schema, an `INTEGER` column
of cents can represent `10.00` exactly as `1000`. Use a separate `Int`
field such as `amount_cents` and document the unit. A column declared
`NUMERIC` cannot be used as a fixed-scale `Decimal` input on this route.

Check the [integer sum rules](spec/sqlite-project-v1.md#aggregate-inputs-and-integer-sums)
before aggregating. An unrestricted signed field with both positive and
negative values may fail to compile. A nonnegative range, a required
sign filter or a suitable unique key can supply the missing proof.
`avg(Int)` uses floating point. Keep counts and exact integer totals if
you must choose the rounding rule yourself.

## Check the operation as well as the field

These examples use direct fields and ordinary aggregates in projects on
the three targets that map `Decimal`. A join, a window or an expression inside an aggregate can add
conditions. See [aggregates and grouping](language.md#aggregates-and-grouping)
and the [DuckDB route](spec/duckdb-arrow-route-v1.md).

| Operation | PostgreSQL | MySQL | DuckDB over Arrow |
| --- | --- | --- | --- |
| `count(amount)`, `min(amount)`, `max(amount)` | Supported | Supported | Supported |
| `sum(amount)` | Checked `numeric(31,2)` | `DECIMAL(34,2)` with the key and query restrictions below | `decimal128(38,2)` with one source read and no joins |
| `avg(amount)` | Blocked | Blocked | Blocked |
| `sum` of a signed 64-bit field | Checked signed 64-bit result | Checked signed 64-bit result for [admitted forms](language.md#mysql-project-sumint-forms) | Checked signed 64-bit result |
| `avg` of a signed 64-bit field | Approximate `Float` | Approximate `Float` for admitted forms | Approximate `Float` |
| `y / z` of two `Float` fields | Fails on a zero divisor ([`Float` division](language.md#float-division)) | Fails on a zero divisor | Fails on a zero divisor |
| `a / b` and `a % b` of two `Int` fields | Fails on a zero divisor ([`Int` division](language.md#int-division)) | Fails on a zero divisor | Fails on a zero divisor |

The table is for projects. A single PostgreSQL or MySQL file writes
`avg(amount)` as the target's own `AVG`, with the rounding of the next
section.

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

A computed `Decimal` has the same type on PostgreSQL, MySQL and DuckDB, in a
project and in a single file ([Decimal results](language.md#decimal-results)). For
the `amount` above:

| Expression | Type |
| --- | --- |
| `amount + 1`, `amount * 2` | `Decimal(13, 2)` |
| `amount * quantity` with an `Int` field `quantity` | `Decimal(31, 2)` |
| `round(amount, 1)` | `Decimal(12, 1)` |
| `coalesce(amount, 0)`, `amount if paid else 0` | `Decimal(12, 2)` |
| `amount * (1 - rate)` with a `Decimal(4, 2)` `rate` | `Decimal(17, 4)` |

A result has at most 38 digits, or as many as a wider field that it reads. A
value that needs more fails the statement with PIE-R3003 `decimal_overflow`, and
no digit is lost without an error. Two limits stop a query before it runs:

- More than 38 decimal places, for example the product of three
  `Decimal(18, 15)` fields, is PIE-S2116 in a single file. Round a factor first:
  `round(a * b, 15) * c`.
- MySQL holds at most 30 decimal places, and computes `+`, `-` and `*` in nine
  groups of nine digits. Past them it would drop decimal places without an error,
  so Pietto refuses the operation.

### Summing money

For a whole-source sum, the example amounts give `10.00` on every
admitted route. An empty input or all NULLs gives NULL. Preserve the
target's result type when saving or transferring this value.

- PostgreSQL checks the final sum against `Decimal(p + 19, s)`. Precision
  46 fits the 65-digit ceiling. Precision 47 exceeds it.
- MySQL requires a declared unique key on one non-null `Int`. For example,
  add `invoice_key = unique(id)` to the shape above. The declaration must
  hold for the source, including a view. Select only the sum directly
  over that source, with no filter, parameters or other clauses. The
  result uses `Decimal(p + 22, s)` for input precision up to 43 and
  scale up to `min(p, 30)`.
  [See the complete example](language.md#aggregates-and-grouping).
  A single file gives the sum of a `Decimal(p, s)` the type
  `Decimal(p + 19, s)`, of at most 38 digits or `p`, on both targets, and a
  wider total fails. A MySQL one refuses the sum of a value of more than 46
  digits with PIE-B1000: MySQL clamps a stored total past 65 digits
  without an error, and fewer than 2^63 values of at most 46 digits stay
  within 65. It counts a computed value as
  [Aggregates and grouping](language.md#aggregates-and-grouping) states and
  refuses a sum of one that it does not count. A bare `Decimal` adds no
  digits, so a sum of a value that reads one keeps its `SUM` unless the rest
  of the value already passes precision 46. MySQL can still clamp that sum
  where the digits or the decimal places of the bare field's column take the
  value past it.
- DuckDB uses `Decimal(38, s)`. Even if the final value fits, an
  intermediate sum can overflow and fail the query. Decimal and `Int` fields
  can also serve as equality keys in
  [admitted JOINs](spec/duckdb-arrow-route-v1.md#admission), where one type of
  at most 38 digits holds both.
  A Decimal sum over the joined rows remains unsupported.

### Why a money average needs a rounding policy

A project blocks `avg(Decimal)`: PostgreSQL and MySQL projects with PIE-B1004
`decimal_aggregate_range_proof_missing` and DuckDB projects with PIE-B1003
`aggregate_not_admitted`; SQLite projects, whose inputs hold no
Decimal, refuse an `avg` of anything but an `Int` or a `Float` with PIE-B1003
`aggregate_not_admitted`. A single file writes the target's own
`AVG`, whose result this section shows.
Try this native SQL on the original database when reviewing a report,
including compiled SQL from a dbt model.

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
exact `9007199254740993.015`. For an exact average, preserve the total
and the non-NULL count over the same rows. Return NULL for a zero count
and choose the result scale and rounding rule before dividing.

### Integer range and averages

1. **Range.** Adding 1 to 9223372036854775807 in a sum exceeds the
   project `Int` result. A MySQL single file can return the exact larger
   `DECIMAL` from native `SUM`. A checked project sum raises an error.
   Without grouping, an ordinary sum over an empty input or only NULLs
   returns NULL.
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
