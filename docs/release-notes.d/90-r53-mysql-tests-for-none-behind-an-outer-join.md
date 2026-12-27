### A MySQL query with a test for `None` does not fail for a row that a filter removed

This query returned its rows once and could then end with error 1690 (`BIGINT value is
out of range`) at each later run in the same session, for an order that the `where` of
`priced` leaves out:

```pietto
shape Order:
    id: Int
    customer: Int
    quantity: Int
    order_key = unique(id)

source orders: Order = mysql.table("orders")

table priced:
    from orders
    where quantity < 1000
    select customer, total = quantity * 1000000000000

table totals:
    from priced
    group by total
    select total, customer = max(customer)

query result:
    from orders
    left join totals on totals.customer == orders.id
    where (totals.total is None or totals.total < 5000000000000) and totals.total > 0
    select orders.id, totals.total
```

MySQL makes the `left join` an inner one, as no row without a match passes `total > 0`,
and moves the condition into `totals`. There `total` is never NULL, and MySQL computes
`total IS NULL` while it plans the statement, over the last row that it read from the
table. The SQL now tests `total <=> NULL`, which MySQL computes for each row that the
filter keeps.

It is so in files and projects, for a value that can fail, such as an `Int` product or
sum, a `Float` product or a `Duration`, where it is a key of the groups, of the windows
or of the `distinct` of a relation behind an outer JOIN, also through several such
relations, and for `not (x is not None)`.

A project could fail in the same way without a JOIN, in a test of a column of a
`union` of which one operand can be `None` and another computes such a value:

```pietto
shape Order:
    id: Int
    quantity: Int
    stock: Int
    bonus: Int | None
    order_key = unique(id)

source orders: Order = mysql.table("orders")

table priced:
    from orders
    where quantity <= stock
    select id, total = quantity * 1000000000000

table extra:
    from orders
    select id, total = bonus

table amounts:
    union all priced, extra

query result:
    from amounts
    where total is None or total < 5000000000000
    select id, total
```

The SQL of a project with a `union` now tests `total <=> NULL` there too. A file ends
such a `union` in a LIMIT, into which MySQL moves no condition. The rows are the same,
and no other SQL changes.
