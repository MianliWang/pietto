### `Decimal` division, averages and rounding have one exact answer

`/` and `%` with a `Decimal` operand, `avg` of a `Decimal` and `round` now give
the same digits on PostgreSQL, MySQL and DuckDB
([Decimal division](../language.md#decimal-division)). A quotient and an average
have 12 decimal places, or as many as the finer operand when it has more, and are
rounded once, a tie away from zero. With `price: Decimal(12, 2)` and `qty: Int`,
`price / qty` and `avg(price)` are a `Decimal(22, 12)`. Projects refused these
forms; a single file wrote the database's own `/` and `AVG`, whose digits differ:
PostgreSQL kept at least 16 significant digits, as in `0.01333333333333333333`,
and MySQL four more decimal places than the operand, `0.013333`. Both now give
`0.013333333333`. A zero of 12 places prints as `0E-12` in Python.

A `round` around one quotient or average rounds the exact value once, and takes
a [mode](../language.md#rounding-modes) as its third argument:

```pietto
shape Sale:
    region: Text
    price: Decimal(12, 2)
    cost: Decimal(12, 2)

source sales: Sale = postgres.table("sales")

query margins:
    from sales
    group by region
    select:
        region
        mean = round(avg(price), 2)
        margin = round(100 * sum(price - cost) / sum(price), 1, "half_even")
```

The modes are `"half_away_from_zero"`, the default, `"half_even"`,
`"toward_zero"`, `"away_from_zero"`, `"floor"` and `"ceiling"`.
PIE-S2115 warns where a value is rounded twice, as in `round(avg(x) / avg(y), 3)`.

A zero divisor now fails the statement on MySQL too, with the detail
`decimal_division_by_zero`. A report that relied on MySQL's NULL writes
`price / nullif(qty, 0)`.

| Surface | Before | Now |
| --- | --- | --- |
| `check --project`, a selected `Decimal` quotient | PIE-S2333 | a `Decimal` with its digits |
| `emit-sql --project`, `Decimal` `/`, `%`, `avg` and a rounding mode | BLOCKED | emitted for PostgreSQL, MySQL and DuckDB |
| `emit-sql FILE`, `a / b` and `avg(a)` of `Decimal(p, s)` fields | `"a" / "b"`, `AVG("a")` | `CAST(round(div(("a" * 10000000000000), "b") * 0.0000000000001, 12) AS pg_catalog.numeric(24, 12))` and the same of `SUM("a")` and `COUNT("a")`; on MySQL `ROUND` of its quotient |
| `check`, `a / b` of a `Decimal` and a `Float`, and `(a / 2) % f` with a `Float` field `f` | accepted | PIE-S2105, as for `+`, `-` and `*` |
| MySQL, `avg` of values of 47 to 61 digits in a single file, without `group by` or over a window | emitted | PIE-B1000: its sum can pass 65 digits |
| MySQL, `avg` of values of 44 to 46 digits, more than 43 of them before the point, in a single file | emitted | PIE-B1000: the 12 decimal places have no room; `round(avg(x), 6)` and `sum(x) / count(x)` have |
| MySQL, the message for a `sum` in a single file of values of more than 46 digits, and for an `avg` of them with `group by` or of more than 61 digits | `no MySQL form of such a sum exists yet`, or `of such an average` | the way past it: select each value as `Decimal(x, 46, s)` in an earlier query, for an average with `s` below 3 as `Decimal(x, 43 + s, s)`, and with fewer digits where its decimal places need the room |
| A MySQL quotient whose digits pass nine groups of nine | MySQL's own digits | PIE-B1000, in a project PIE-B1004 `decimal_digits_limit_exceeded` |
| A DuckDB project, a `let` name as the digits of a `round` or the unit of a `date_trunc` | BLOCKED | emitted |
| Project JSON, the ranges of such a value | none | the range `decimal_recipe` of texts with the role `decimal_recipe_text`, and `aggregate_parts_open` and `aggregate_parts_close` around the sum and the count of an average that a later block rounds |

A product of quotients adds up their places: of four on every target, and of three
on MySQL, round the first product, `round(q1 * q2, 12) * q3`. Two targets have a
limit of their own, which the message names with a way past it.
MySQL refuses a third quotient around two others, as `a / b / c / d`, in a
project: name the inner ones with `let`. A PostgreSQL or MySQL project also refuses a query
parameter in the value of a `round` whose mode is neither the default nor `"toward_zero"`,
with the same way out. A DuckDB project refuses, with PIE-B1004
`decimal_digits_limit_exceeded`, a quotient whose divisor has about 20 decimal
places or more: divide by `round(b, 4)`, or round the quotient to fewer places.

A DuckDB project now also compares two `Decimal` values that no type of 38 digits
holds together, such as a `sum` and an `avg`, in every condition, also by
`same_value`, which took only two values of one type outside a JOIN.

A quotient of two number literals has 12 decimal places too, in every target.

A bare `Decimal` field of a single file declares no digits and keeps the
database's own `/`, `%` and `avg`; `check` warns where they can differ.
