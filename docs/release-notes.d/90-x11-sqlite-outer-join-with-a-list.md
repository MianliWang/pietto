### SQLite: a `left join` with a list matches no `None` with `None`

**Emit such SQL again.** On SQLite the SQL that Pietto `0.2.8` writes, and in projects that of
earlier releases, could return wrong rows, without an error, for a program like this one:

```pietto
shape Order:
    id: Int
    item: Int | None

shape Stock:
    id: Int
    item: Int | None
    shop: Int

source orders: Order = sqlite.table("orders")

source stock: Stock = sqlite.table("stock")

query found:
    from orders
    left join stock on stock.item == orders.item and stock.shop in (1, 2)
    select first = orders.id, second = stock.id
```

An order without an item could match the stock without an item, beside its row with `None`. It took:

- a `left join`, or in a project a `full join`, whose `on` has an `==` with a value that can be `None`;
- for the joined table a list, `in (...)`, or an `or` of `==`, in the `on` or in the `where` of a
  joined table or query;
- an index that begins with the field of the `==` and goes on with that of the list, such as
  `(item, shop)`.

A `None` in one list, or a field in it that can be `None`, did the same for a second list.

The fault is SQLite's: 3.46.1, 3.53.1 and 3.53.2 have it. For an order without an item it gives the row
without a partner, and then goes on with the list where the order before it stopped.

**The text of these statements changes.** The value that can be `None` stands as one that is never NULL
and equals nothing (the empty blob `x''` beside a text), and the index serves the JOIN as before:

```sql
LEFT JOIN `main`.`stock` AS `s1` ON (`s1`.`item` = COALESCE(`s0`.`item`, '')) AND (`s1`.`shop` IN (1, 2))
```

Such a `left join` stands as `INNER JOIN` where the `where` leaves out each row without a partner.
