### Projects aggregate earlier fields after an asof JOIN

A project now accepts an aggregate of earlier fields after an asof JOIN, as a
single file does. It was PIE-S2333 unless the `==` tests alone matched a
unique key of the joined source.

```pietto
query quantities:
    from orders
    let price = prices
    asof left join price on orders.product_id == price.product_id and orders.ordered_at >= price.valid_from
    group by orders.product_id
    select product_id = orders.product_id, quantity = sum(orders.quantity)
```

The proof is the unique that the JOIN requires already, here
`unique(product_id, valid_from)` on `prices`: an order has one latest price at
most, so no order counts twice. A run verifies that unique, and
`emit-sql --kind check` writes the statement that finds its duplicates.

In both modes the unique also counts where a FULL JOIN on a key of the order and
a later JOIN follow the asof JOIN. A single file refused such an aggregate with
PIE-S2381.

An aggregate of a joined field, such as `sum(price.amount_cents)`, may count one
price for several orders and stays refused (PIE-S2333). Each target keeps its
other limits of an aggregate. No SQL that was emitted before changes
([Backward asof JOIN](../language.md#backward-asof-join)).
