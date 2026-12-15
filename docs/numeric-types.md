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

## Match the actual column

| Field | PostgreSQL | MySQL | DuckDB over Arrow |
| --- | --- | --- | --- |
| `id` | `bigint` → `pg_int8` | signed `BIGINT` → `my_bigint` | `int64` → `arrow_int64` |
| `amount` | `numeric(12,2)` → `pg_numeric` | `DECIMAL(12,2)` → `my_decimal` | `decimal128(12,2)` → `arrow_decimal128` |

- `Int` runs from −9223372036854775808 to 9223372036854775807.
  MySQL `BIGINT UNSIGNED` and DuckDB `HUGEINT` exceed this domain.
  Declaring a smaller range does not turn an unsigned column into a
  signed one. For a signed 32-bit column, keep `Int` and declare
  `pg_int4` or `my_int` as appropriate.
- `Decimal(p, s)` has `p` total digits and `s` fractional digits.
  The type syntax admits `1 ≤ p ≤ 65` and `0 ≤ s ≤ p`. PostgreSQL and
  MySQL project contracts here require `s ≤ 30`. The DuckDB Arrow
  route requires `p ≤ 38` for fields. A query parameter also requires
  `s ≤ 30`, including on DuckDB.
  For example, DuckDB can read a `Decimal(38, 38)` field but the query
  header rejects a parameter of that type. A PostgreSQL column declared
  simply `numeric` gives no fixed precision and scale to copy.
- Use `Float` only when binary floating-point approximation is acceptable.
  Keep money in fixed-point form when it must be exact.

## Check the operation as well as the field

These examples use direct fields and ordinary aggregates in explicit
projects. A join, a window or an expression inside an aggregate can add
conditions. See [aggregates and grouping](language.md#aggregates-and-grouping)
and the [DuckDB route](spec/duckdb-arrow-route-v1.md).

| Operation | PostgreSQL | MySQL | DuckDB over Arrow |
| --- | --- | --- | --- |
| `count(amount)`, `min(amount)`, `max(amount)` | Supported | Supported | Supported |
| `sum(amount)` | Checked `numeric(31,2)` for this field | Blocked | Blocked |
| `avg(amount)` | Blocked | Blocked | Blocked |
| `sum` of a signed 64-bit field | Checked signed 64-bit result | Checked signed 64-bit result for [admitted forms](language.md#mysql-project-sumint-forms) | Checked signed 64-bit result |
| `avg` of a signed 64-bit field | Approximate `Float` | Approximate `Float` for admitted forms | Blocked |

Three examples show why result types matter.

1. **Precision.** PostgreSQL project `sum` of an eligible direct decimal
   field uses `p + 19` digits at scale `s`. Precision 46 fits the 65-digit
   ceiling. Precision 47 exceeds it. An admitted sum can still overflow.
2. **Range.** Adding 1 to 9223372036854775807 in a sum exceeds the
   project `Int` result. A MySQL single file can return the exact larger
   `DECIMAL` from native `SUM`. A checked project sum raises an error.
   Without grouping, an ordinary sum over an empty input or only NULLs
   returns NULL.
3. **Rounding.** The two ends of the `Int` range average to −0.5 exactly.
   PostgreSQL and MySQL `avg(Int)` convert each input to binary64 first.
   The positive endpoint rounds up, so averaging this pair gives 0.0.
   Rounding the final result cannot recover the lost half.

Run [the project checks](../README.md#check-a-query-before-generating-sql)
for each target with its own source and contract. For DuckDB, use
`emit-sql --project` directly. Then test the execution route with boundary
values, NULLs and empty groups. A successful emission establishes the SQL
under the stated assumptions. It does not inspect the database.
