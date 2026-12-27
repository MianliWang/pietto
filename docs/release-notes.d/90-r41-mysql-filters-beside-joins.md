### A filter before a JOIN keeps MySQL from failing the statement

In a single file for MySQL, a statement failed with error 1690 for a row that a `where`
leaves out, if a LEFT or RIGHT JOIN reads the filtered relation, a later condition tests
a value that fails for None too, and the row has None in each column that is read:

```pietto
shape Order:
    id: Int
    state: Int
    kind: Int | None
    fee: Int | None

source orders: Order = mysql.table("orders")

source refunds: Order = mysql.table("refunds")

table paid:
    from refunds
    where state != 0
    select ref = kind, fee

table shares:
    from orders
    let p = paid
    left join p on p.ref == orders.kind
    select orders.id, share = 7 % coalesce(p.fee, 0), fee = p.fee

query result:
    from shares
    where share > 0 and fee > 1
    select id, share
```

MySQL took the removed row for one that the JOIN misses. The SQL now asks a column that is
never None: one of the relation or, as `__pietto_row`, one of its table, else the constant 1. A
test in the `on` of a LEFT or RIGHT JOIN asks such a column too, but for a source that declares
no field that is never None.

It failed as well where the filtered relation ends in a `limit` and the JOIN compares the
divisor, as in `inner join s on s.qty == plans.qty` with `where 100 / s.qty > 5`: MySQL divided
by the `qty` of a row of `plans` that has no match. The value now reads a column of `s` first.

A project statement of about 600 or more merged values and operations could be refused with
PIE-B1008 `internal_sql_bytes_or_ranges` where only the guards of its values made it so large.
It is emitted.

Behind a LEFT or RIGHT JOIN, a project for MySQL no longer writes `price * (100 -
coalesce(discount, 0))` over `Int` or `Float` fields as `IF(<missing>, NULL, <value>)`. A
condition on it lets MySQL plan an inner JOIN again.

| MySQL SQL | Before | Now |
| --- | --- | --- |
| a guard above a LEFT or RIGHT JOIN in a single file, where the reader reads `a` and `b`, which can be None | ``IF((`r`.`a` IS NULL AND `r`.`b` IS NULL) OR `r`.`__pietto_kept`, ...)`` | ``IF(`r`.`id` IS NULL OR `r`.`__pietto_kept`, ...)``, or `__pietto_row` for `id` |
| a value over a column that a JOIN compares, of a filtered relation with a `limit` | the value | ``IF(`s`.`__pietto_kept`, ...)``, with `1 AS __pietto_kept` in the relation |
| `price * (100 - coalesce(discount, 0))` behind a LEFT JOIN in a project | `IF(<missing>, NULL, <value>)` | the value |

### MySQL computes no `Decimal` as an integer

In a single file for MySQL, `nullif(qty, price)` of an `Int` and a `Decimal` was an integer, and
so was `nullif(total, price)` of a `Decimal(20, 0)` that MySQL stores as an integer. A product
with it past 64 bits failed with error 1690 where PostgreSQL gives the value, and over
`BIGINT UNSIGNED` columns `nullif(qty, price) * days` between 2^63 and 2^64 came out 2^64 too
small, without an error. The value is now a `DECIMAL`.

An `Int` column must still hold signed 64-bit values. Declare a `BIGINT UNSIGNED` column that
holds larger ones as a `Decimal(20, 0)`, and a view's `SUM` as a `Decimal(38, 0)`
([why](../language.md#decimal-results)).

| Single-file MySQL SQL of | Before | Now |
| --- | --- | --- |
| `nullif(qty, price)` | ``NULLIF(`qty`, `price`)`` | ``(NULLIF(`qty`, `price`) + 0.0)``; `+ CAST(0 AS DECIMAL(1, 0))` for an `Int` beside a `Decimal` without places |
| a checked value that MySQL can compute as an integer, such as `total * total` of a `Decimal(20, 0)`, or `Decimal(total, 12, 2)` | ``JSON_VALUE(CAST(`total` * `total` AS JSON), ...)`` | ``JSON_VALUE(CAST(`total` * `total` + 0.0 AS JSON), ...)`` |
