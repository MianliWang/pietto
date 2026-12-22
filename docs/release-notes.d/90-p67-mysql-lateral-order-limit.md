### Return every row of `order by` and `limit` after a MySQL JOIN that drops rows

On MySQL a query could return too few rows, or none, without an error when
`order by` and `limit` followed such a JOIN:

```pietto
query largest_orders:
    from orders
    let price = prices
    asof inner join price on orders.product_id == price.product_id and orders.ordered_at >= price.valid_from
    select order_id = orders.id, price_cents = price.amount_cents
    order by orders.quantity desc
    limit 10
```

MySQL 8.4 took ten orders before the JOIN dropped those without a price. In a
project the same happened after a `cross join` or `inner join` of a let with
`capture` lines and a `limit`, and of one that selects a value such as
`customer_id in known_ids`, there also after a `left join` with a `where`.

MySQL SQL now tests a column of each such `inner` or `cross` JOIN, with or
without a later `limit`: `NULLIF(x, x) IS NULL`, true for every row. The second
kind of let also ends in `LIMIT 18446744073709551615`, which keeps every row,
under a `left join` too. Other JOINs and the other targets keep their SQL.
