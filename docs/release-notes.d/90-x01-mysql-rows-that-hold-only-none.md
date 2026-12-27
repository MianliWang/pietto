### MySQL projects distinguish a missing row from a row with `None` in its keys

In 0.2.8, MySQL could report error 1690 for an order that an INNER JOIN removes.
For example, give customers 1 and 2 orders with quantities 5 and 4, and add an order
with no customer and quantity 0. This query now returns shares 20 and 25.

```pietto
shape Customer:
    id: Int
    customer_key = unique(id)

source customers: Customer = mysql.table("app.customers")

shape Order:
    id: Int
    customer_id: Int | None
    quantity: Int | None
    order_key = unique(id)

source orders: Order = mysql.table("app.orders")

table placed:
    from orders
    let c = customers
    inner join c on c.id == orders.customer_id
    select customer = orders.customer_id, quantity = orders.quantity

table shares:
    from customers
    let p = placed
    left join p on p.customer == customers.id and p.quantity > 0
    select customers.id, share = 100 / coalesce(p.quantity, 0), quantity = p.quantity, customer = p.customer

query q:
    from shares
    where share is not None and quantity > 1
    select id, share, customer
```

MySQL can test `share` before the INNER JOIN removes the order. A missing partner
of the LEFT JOIN has a NULL customer, but so does that order. Pietto now uses a
column that has a value even before the INNER JOIN. Where none is available, the
relation carries the constant 1 as `row`. Only a missing partner has NULL there.
Pietto adds the constant after a plain DISTINCT so MySQL can still skip repeated
keys in an index.

A filter also protects a value through several JOINs, even when the last JOINs
read none of the columns that the filter tests.

A column that nothing reads no longer fails a statement on MySQL where its relation ends in
`LIMIT 18446744073709551615` for it, as beside a LEFT JOIN on a computed value: the relation
keeps the LIMIT and loses the column.

| Surface | Before | Now |
| --- | --- | --- |
| project SQL for MySQL, the test of a missing row in a guard | ``(`m1`.`c0` IS NULL AND `m1`.`c1` IS NULL OR ...)`` over the columns read | ``(`m1`.`row` IS NULL OR ...)``, with ``1 AS `row` `` in the relation, where the SQL needs a separate marker |
| Project JSON, `ranges` of such a statement | no role `kept_row` | `kept_row` for the `1`; the `row` that a guard asks has the role `kept_missing_column` |
