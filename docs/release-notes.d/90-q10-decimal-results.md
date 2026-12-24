### A computed `Decimal` has one type on every database

The type of `amount + 1`, `price * (1 - discount)`, `round(amount, 1)` or
`coalesce(amount, 0)` now follows from the declared types alone, and is the same
in a single file and a project and on PostgreSQL, MySQL and DuckDB
([Decimal results](../language.md#decimal-results)). An `Int` value counts as 19
digits and an `Int` literal as the digits that it writes, so `amount + 1` over a
`Decimal(12, 2)` is a `Decimal(13, 2)`. It was `Decimal(13, 2)` in a PostgreSQL
project, `Decimal(23, 2)` in a MySQL one and `Decimal(22, 2)` in a DuckDB one. A
number that the operation reads by a name, such as `k` after `let k = 1` or a
constant, counts as 19 digits, so no value that `--set` gives changes a type.

A result has at most 38 digits, or as many as a wider field that it reads.
Where an operation may need more, the statement now checks the value and fails
with PIE-R3003 `decimal_overflow` only if it does need them, so TPC-H's
`price * (1 - discount) * (1 + tax)` runs on all three:

```pietto
shape Item:
    id: Int
    price: Decimal(15, 2)
    discount: Decimal(15, 2)
    tax: Decimal(15, 2)
    paid: Bool

source items: Item = postgres.table("items")

query charges:
    from items
    where price > 0 and discount in (0, 1)
    select:
        id
        charge = price * (1 - discount) * (1 + tax)
        received = price if paid else 0
```

SQL converts each selected result to its type, also in single files, so every
client reads the same digits. MySQL's `CAST` would clamp a value that is too wide
without an error, so MySQL SQL converts one that may be with `JSON_VALUE(... ERROR
ON ERROR)`, which reads it once and fails with error 1690. In a single file that
includes a value that reads a `sum` of `Int` values, such as `price * ks` with
`ks = sum(j)`, since MySQL computes that sum as a `DECIMAL` that can pass 64 bits.
A view's `Int` column can be a `DECIMAL` too, so there `price * (qty * days)` over source
columns gets a `CAST` with all the digits that it can have. A source column whose own
value passes signed 64 bits, such as a view's `SUM` or a `BIGINT UNSIGNED`, is no `Int`,
and beside it MySQL still cuts the `Decimal` with only a warning. MySQL
computes the outputs of a relation with a `qualify` before it knows which rows stay, so
a value past its type fails the statement also in a row that the `qualify` leaves out.
Compute it in a relation that reads the kept rows.

MySQL SQL no longer finds two unlike numbers equal. In a JOIN, `in` over a query
or `any(...)` without an index, MySQL 8.4 compares a `Decimal(12, 0)` with a
`Decimal(12, 2)` in a type that does not hold every value of the first, and only
warns, so `25000000000` matched a stored `9999999999.99`; and an index of an
`Int` rounds `1.5` to `2`. In a project, whose `mysql_rows` route fails for the
warning, an equality of two exact numbers of different digits now reads the side
with fewer decimal places in the type that holds both,
``CAST(`o`.`whole` AS DECIMAL(14, 2)) = `p`.`money` ``. In a single file it has
the two bounds beside it, `a = b AND a <= b AND a >= b`, but in the condition of a
conditional or in an argument, which MySQL computes as it is written.

Projects now emit forms that they refused:

- on MySQL, `+`, `-`, `*` and signs over computed `Decimal` values, such as
  `price * (1 - discount)`, also with an `Int` parameter, where they took fields
  and literals alone;
- on DuckDB, `Decimal` arithmetic whose worst case passes 38 digits, and
  comparisons in `where` and `having` and JOIN keys of `Decimal` values of
  different digits and with `Int` values (the equality keys of an ASOF JOIN still
  need equal digits);
- on PostgreSQL and MySQL, comparisons, inclusive chains and `in` lists of
  `Decimal` values of different digits, with `Int` values and with `Int`
  literals, and on PostgreSQL a `Decimal` parameter in all of these;
- on every target, a conditional, `coalesce`, `nullif`, `max(a, b)` and
  `min(a, b)` that mix `Decimal` and `Int` values, such as
  `price if paid else 0`. `check` refused a `Decimal` beside an `Int` there with
  PIE-S2105 or PIE-S2104, in single files too.

New refusals name what a database would lose without an error:

| Refusal | Where | Reason |
| --- | --- | --- |
| PIE-S2116 | `check` of a single file | the exact result has more than 38 decimal places: round an operand first, `round(a * b, 15) * c`, which is also the JSON `suggestion` |
| PIE-B1002 `decimal_scale_limit_exceeded` | projects | the same, and on MySQL more than its 30 decimal places. DuckDB projects gave PIE-B1003 `select_expression_not_admitted` |
| PIE-B1004 `decimal_digits_limit_exceeded` | MySQL projects | a `+`, `-` or `*` whose digits fill more than MySQL's nine groups of nine, past which it drops decimal places, which a MySQL single file refuses with PIE-B1000; or an equality with a `Decimal` of 65 digits that has the most decimal places, such as a `Decimal(65, 30)` beside a `Decimal(38, 0)` |

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql FILE`, a selected `amount * 2` | `"amount" * 2` | `CAST("amount" * 2 AS pg_catalog.numeric(13, 2))`, on MySQL `AS DECIMAL(13, 2)` |
| `emit-sql FILE`, `sum(amount)` of a `Decimal(12, 2)` | `SUM("amount")` | `CAST(SUM("amount") AS pg_catalog.numeric(31, 2))` |
| `emit-sql FILE`, a MySQL `sum` whose 19 more digits pass 38 | `SUM(x)` | `JSON_VALUE(CAST(SUM(x) AS JSON), '$' RETURNING DECIMAL(38, 2) ERROR ON ERROR)`, error 1690 past its type |
| Project JSON, precision of a computed `Decimal` column on MySQL and DuckDB | by the target, up to 65 on MySQL | the one type, narrower for a literal and never above 38 for narrower fields |
| Project JSON, the R05 evidence of an operation that may pass its type | BLOCKED | `{"overflow": "target_checked_decimal_overflow"}` |
| Project JSON, the ranges of a converted value | roles `decimal_arithmetic_open`, `decimal_arithmetic_close` | `decimal_cast_open`, `decimal_cast_close`, and on MySQL `decimal_guard_open` and `decimal_guard_close`, and `cast_open` and `cast_close` for a side of an equality |
| `round(x, n)` with more places than `x` has | the digits of `x` | `n` decimal places, with zeros |
| PIE-S2343 of a computed `Decimal` operand | `a Decimal without a known precision and scale` | `a computed Decimal, whose digits a set operation does not read` |
| `failure.detail` of a value past its type | `None` | `decimal_overflow` where nothing else in the statement can fail so |

PIE-B1005 `decimal_comparison_parameter_conflict`, PIE-B1002
`decimal_result_outside_physical_range` and PIE-B1002
`round_result_outside_physical_range` no longer occur, so they have no new detail
word.
