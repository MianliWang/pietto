### A number with a dot is an exact decimal

`0.5` was a `Float`. It is now a `Decimal(1, 1)`, which counts the digits that
it writes, and Python reads it as `decimal.Decimal('0.5')`
([number literals](../language.md#number-literals)). A number takes the type of
the value beside it, so beside a `Float` it is the binary value that it was;
beside an `Int` or a `Decimal` the result is exact:

```pietto
shape Order:
    id: Int
    qty: Int
    price: Decimal(12, 2)
    score: Float

fee_rate: Decimal(5, 4) = 0.0001

source orders: Order = postgres.table("orders")

query fees:
    from orders
    where price > score and qty * 0.1 + 0.2 == 0.3
    select:
        id
        fee = price * fee_rate
        half = qty * 0.5
        capped = Decimal(price * 0.0001, 12, 6)
        ratio = Float(price) * score
        doubled = score * 2
```

Here `fee` is a `Decimal(17, 6)`, `half` a `Decimal(20, 1)`, and the filter
finds the rows whose `qty` is 1, which binary arithmetic would miss. New are:

- an exact number in projects, single files, typed `values(...)` cells and
  constants, on PostgreSQL and MySQL, and in DuckDB projects;
- `Decimal(x)`, `Decimal("0.0001")` and `Decimal(x, precision, scale)`. The last
  never drops decimal places: it wants `Decimal(round(x, 2), 10, 2)`, and an
  integer part that does not fit fails the statement with PIE-R3003
  `decimal_overflow`;
- `Float(x)` of a `Decimal`, the nearest binary64;
- `price > score`, a `Decimal` compared with a `Float`, which means
  `Float(price) > score`;
- `Float`, `Text`, `coalesce` and `nullif` of `Int` numbers alone in DuckDB projects,
  such as `Float(9)` and `Float(n)` of a constant `n: Int = 9`;
- an `Int` number beside a `Float`, such as `score > 1` or `score in (1, 2)`, in
  projects, `score % 2` and `coalesce(score, 0)`;
- `lag(price, 1, 0)`, and a constant, `Decimal("0.5")`, `Float(1)` or a
  calculation of numbers such as `-1` as the default of `lag` and `lead`. A single
  file and a SQLite project take a default beside a `Decimal`; the other projects
  refuse it with PIE-B1003;
- `Decimal` and `Decimal(p, s)` constants, also with `--set`, `Decimal(p, s)`
  columns of `values(...)`, and a number for a `Decimal(p, s)` or `Float`
  parameter of a `def`. Each takes only a number that fits it exactly: for
  `rate: Decimal(5, 4) = 0.00015` PIE-S2391 names `Decimal(6, 5)`.

Pietto computes an expression of numbers, also through `let` names, exactly when
it compiles: `0.1 + 0.2 == 0.3` is true, and `x * (1 - 0.05)` is the SQL of
`x * 0.95`. Beside a `Float` the exact result becomes a binary value once, so
`score * (5.0 / 9)` multiplies by the binary value nearest to 5/9. That is what a
PostgreSQL file did; a MySQL file cut the quotient to about nine decimal places,
and gave 117.77777766 for a `score` of 212 where it now gives 117.77777777777779.
A `round` divides once by the exact fraction, also of several quotients, as in
`round(price * (1.0 / 1.05 + 1.0 / 1.05 / 1.05), 2)`. It reads a fraction that a
calculation makes from one or more quotients, not one quotient alone, as a rounded number
where it has more than 17 digits, such as 15 years at 5 percent, and PIE-S2115 warns of it. The suggestion of PIE-P1000 for `1e-4`, `.5` and `5.` is the number
to write.

On MySQL a `Float` number is now a DOUBLE, as on PostgreSQL. A MySQL file so also
takes `round` of a `Float` that is a number, or that a table computes from one,
which was refused. It no longer returns a row for `any(...)` where one of two
compared comparisons is NULL, as for an empty `qty` in
`any(other where (other.qty == 0.5) == (qty == 0.5))`.

An exact number does not turn into a `Float` later, so these forms, which were
accepted, are refused, and the message names the way:

| Refused | Code | Write |
| --- | --- | --- |
| `qty * 0.5 + score`, with a `Float` `score` | PIE-S2105 | `Float(qty) * 0.5 + score` |
| `coalesce(score, qty * 0.5)`, `score if test else qty * 0.5`, `nullif(score, qty * 0.5)`, `max(score, qty * 0.5)`, also `min` | PIE-S2105 | `Float(qty) * 0.5` |
| `score in (qty * 0.5, 1.0)`, `qty * 0.5 in (score, 1.0)`, also `not in` | PIE-S2105 | `Float(qty) * 0.5` |
| `score * (5.0 / n)`, `score * (n * 0.1)`, with an `Int` constant `n: Int = 9` or a `let n = 9` | PIE-S2105 | `n: Float = 9`, `let n = 9.0` or `score * (5.0 / Float(n))`; `score * Float(n * 0.1)` |
| `count() * 100.0` beside a `Float` aggregate, such as `/ sum(score)` | a project's PIE-S2333 | `count() * Float(100.0) / sum(score)` |
| a set operation of a project over `1.5` or `qty + 1.0` beside a `Float` field | PIE-S2343 | `Float(1.5)`, `Float(qty) + 1.0` |

A PostgreSQL or MySQL project never emitted SQL for an `Int` beside a number with
a dot, so only its `check` changes there.

SQLite has no exact decimal type. A SQLite project keeps a number with a dot
exactly all the same, with at most 18 decimal places: see [`Decimal` values](../spec/sqlite-project-v1.md#decimal-values).
A SQLite single file still takes a number beside a `Float`, and refuses one alone
or beside an `Int`: write `Float(1.5)`, which is a `Float` on every target.

| Surface | Before | Now |
| --- | --- | --- |
| The type of `0.5`, `qty * 0.5` and `sum(qty * 0.5)` in JSON, contracts and Python | `Float` | `Decimal` |
| `emit-sql FILE`, `score * 0.5` | `"score" * 0.5` | `"score" * CAST('0.5' AS pg_catalog.float8)`, on MySQL `0.5e0` |
| `emit-sql FILE`, `score * 2` | `"score" * 2` | `"score" * CAST('2.0' AS pg_catalog.float8)`, on MySQL `2.0e0` |
| `emit-sql FILE --dialect mysql`, `(price > x) == flag` for a number `x` of more than 30 decimal places | a DOUBLE, `1e-31` | PIE-B1000: MySQL has no such `DECIMAL` |
| `emit-sql FILE`, `amount + 2 * 3` | `"amount" + (2 * 3)` | `"amount" + 6` |
| Project JSON, evidence of a literal alone | the outcomes of a `Float` literal | `unmapped_proposition`, as for each other `Decimal` value |
| Project JSON under `--literal-policy bind-safe` | a `Float` parameter | a `Decimal` parameter for a number that is a `Decimal`; an `Int` number read as a `Float` and an `Int` constant in a `Decimal` operation stay in the SQL |
