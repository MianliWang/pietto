### SQLite single files write backward asof JOINs

`pietto emit-sql FILE --dialect sqlite` now writes `asof left join` and
`asof inner join`, which were PIE-B1000:

```pietto
shape Order:
    id: Int
    product_id: Int
    ordered_at: Timestamp

shape Price:
    product_id: Int
    valid_from: Timestamp
    cents: Int
    price_key = unique(product_id, valid_from)

source orders: Order = sqlite.table("orders")

source prices: Price = sqlite.table("prices")

query order_prices:
    from orders
    let price = prices
    asof left join price on orders.product_id == price.product_id and orders.ordered_at >= price.valid_from
    select order_id = orders.id, cents = price.cents
```

The rows are those of [every other target](../language.md#backward-asof-join): each
order keeps the latest price at or before it, a `None` key or time matches nothing,
and where the declared `unique(...)` does not hold, each of the tied rows stays. The
JOIN may stand among INNER, LEFT, RIGHT, FULL and CROSS JOINs. Before another JOIN
it counts as three of the 64 tables that SQLite joins. Keys are `Int`, `Text`, `Bool`,
`Date`, `Timestamp` or `Bytes`, both sides of one type.

The SQL has the window of the [other dialects](90-q45-single-file-asof-joins.md) in one
derived table, as in a [SQLite project](90-q46-sqlite-asof-joins.md). At 26,244 × 20,666
rows it takes 0.2 to 0.3 s, whichever of the measured indexes the tables have, with or
without `ANALYZE`. At 1,000,000 × 1,000,000 it takes 11 to 20 s. It takes
[longer](../language.md#backward-asof-join) where the query reads many wide fields of the
joined table. No SQL that was emitted before changes.
