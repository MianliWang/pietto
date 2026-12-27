### `Decimal` division, averages, rounding and quantiles in SQLite projects

SQLite projects now have `/` and `%` with a `Decimal` operand, `avg`, `median` and
`quantile` of a `Decimal`, `round` with its six modes, and `Float(...)` of a
`Decimal`. SQLite has no exact decimal type; the values are exact all the same, with
the types and the digits of the other targets:

```pietto
query months:
    from lines
    group by region
    select:
        region
        mean = avg(price)
        cents = round(avg(price), 2)
        middle = median(price)
        rate = round(100 * sum(price) / sum(qty), 1)
```

For two lines with a `price` of 0.01 and 0.02 the `mean` is `0.015000000000`, `cents`
is `0.02` and `middle` is `0.015`. A `round` around one quotient or average rounds the
exact value once.

- A query can filter, group, join, sort and compute by a quotient or an average, also by
  one of an earlier query, and a window averages every frame exactly.
- The SQL holds these values as two 64-bit integers, the digits before the point and
  those after it. One above 4,000,000,000,000,000,000 fails the statement with
  `decimal_overflow`, as other values past [the limits](../spec/sqlite-project-v1.md#decimal-quotients-and-averages)
  do. No limit gives a wrong number. A zero divisor fails with
  `decimal_division_by_zero`; divide by `nullif(x, 0)` for a `None`.
- A computed value has at most 18 decimal places. Two quotients multiplied have 24, so
  round the first one: `round(a / b, 4) * (c / d)`.
- `price > level` compares a `Decimal` with a `Float`, as on the other targets.
- `price * (7.25 / 100)` multiplies by the exact 0.0725, and `price * (30.0 / 365)` by the
  12 decimal places that the quotient has on every target.

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql --project --dialect sqlite`, `/`, `%`, `round` and `Float(...)` of a `Decimal` | BLOCKED PIE-B1003 `expression_not_admitted` | VERIFIED |
| The same, `avg`, `median` and `quantile` of a `Decimal` | BLOCKED PIE-B1003 `aggregate_not_admitted` | VERIFIED |
| The same, a window `avg` of a `Decimal` | BLOCKED PIE-B1003 `window_not_admitted` | VERIFIED, in every frame |
| The same, two quotients multiplied | could not arise | BLOCKED PIE-B1002 `decimal_scale_limit_exceeded` |
| `sqlite_file`, a `Decimal` divided by zero | could not arise | PIE-R3003 `decimal_division_by_zero` |
