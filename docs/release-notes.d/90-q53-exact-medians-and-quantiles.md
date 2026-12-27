### Exact medians and quantiles, on MySQL too

`median` and `quantile` take a `Decimal` field and give the exact value between
the two nearest amounts, on PostgreSQL, MySQL and DuckDB, and MySQL has both
aggregates now, in projects and in single files:

```pietto
shape Order:
    id: Int
    priority: Text
    qty: Int
    price: Decimal(12, 2)

source orders: Order = postgres.table("orders")

query spending:
    from orders
    group by priority
    select:
        priority
        typical = median(price)
        high = quantile(price, 0.95)
        shown = round(median(price), 2)
        per_piece = Float(sum(price)) / count(price)
        spread = stddev(Float(price))
```

The median of `0.01` and `0.02` is `0.015`. `typical` is a `Decimal(13, 3)` and
`high` a `Decimal(14, 4)`: the result has the decimal places of the fraction more,
and no target rounds it. DuckDB's own `median` gives `0.01`, and PostgreSQL's
`percentile_cont` a binary64. See
[Aggregates and grouping](../language.md#aggregates-and-grouping) and
[Medians of money](../numeric-types.md#medians-of-money).

- `Float(...)` may be the argument of `sum`, `avg`, `median`, `quantile`,
  `stddev`, `variance`, `pstdev` and `pvariance`, and may stand around an aggregate.
  A refusal names it with the argument as you wrote it: PIE-S2314 of a `Decimal`
  says `stddev(Float(orders.price))`, and PIE-S2315 of `sum(price * rate)`, with a
  `Float` `rate`, says ``write `Float(price) * rate` ``.
- The `median` and `quantile` of a `Float` are emitted in projects on every
  target. The median of `-1.7e308` and `1.7e308` is `0.0`, where
  `percentile_cont` gives an infinity; a PostgreSQL single file keeps that function
  and adds [`+ 0`](../language.md#one-zero), so a median that is zero is `0.0`, whichever
  zero PostgreSQL met first.
- DuckDB projects take every fraction from 0.0 to 1.0, not only 0.5.

| Surface | Before | Now |
| --- | --- | --- |
| `check` and `emit-sql`, `median(price)` or `quantile(price, q)` of a `Decimal` | PIE-S2314 | the exact `Decimal` |
| `check` and `emit-sql`, `avg(Float(price))` and the like | PIE-S2315 | accepted |
| `check` and `emit-sql`, `Float(sum(price))` | PIE-S2310 | accepted |
| `check` and `emit-sql`, `median(price * 2)` | PIE-S2314, `expects Int or Float field argument`; of an `Int` or a `Float` PIE-S2315, `requires a direct field argument` | PIE-S2315, ``takes a field or `Float(...)` ``, and the query to compute it in first |
| `check` and `emit-sql`, `max(price * rate)` with a `Float` `rate`, and `min` | PIE-S2315, `requires a direct field argument; expression arguments are not supported yet` | PIE-S2315 with the rule of `sum` and the way, ``write `Float(price) * rate` `` |
| `emit-sql FILE --dialect mysql`, `median` and `quantile` | PIE-B1000 | the ranked rows of each group |
| `emit-sql --project`, MySQL, the same | BLOCKED PIE-B1003 `quantile_not_admitted` | VERIFIED; the word is gone |
| `emit-sql --project`, PostgreSQL, those of a `Float` | BLOCKED PIE-B1004 `float_aggregate_range_proof_missing` | VERIFIED |
| `emit-sql --project`, DuckDB and SQLite, those of a `Float` | BLOCKED PIE-B1003 `aggregate_not_admitted` | VERIFIED |
| `emit-sql --project`, DuckDB, `quantile` of an `Int` at another fraction than 0.5 | BLOCKED PIE-B1003 `aggregate_not_admitted` | VERIFIED |
| `emit-sql --project`, DuckDB, `stddev`, `variance`, `pstdev` and `pvariance` of a `Float` beside a computed argument or the `avg` of a `Decimal` | BLOCKED PIE-B1003 `aggregate_not_admitted` | VERIFIED |

A target that cannot hold the digits of the exact result refuses the fraction,
for example MySQL a result of more than 30 decimal places: PIE-S2104 in a single
file, PIE-B1002 `decimal_scale_limit_exceeded` or PIE-B1004
`decimal_digits_limit_exceeded` in a project. DuckDB computes in at most 37 digits, those
of the value and of the fraction together, and takes a fraction of at most 19 decimal
places. The message names the ways out that help: fewer digits in the fraction,
`Float(...)`, or a value of fewer digits from an earlier query.
