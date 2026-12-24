### Keep the rows of an outer JOIN with an existence test on MySQL

On MySQL, `any(...)` in the `on` of a LEFT or RIGHT JOIN could give wrong rows
without an error, in single files and projects:

```pietto
query large_orders:
    from customers
    let o = orders
    left join o on o.customer_id == customers.id and any(p.order_id == o.id and p.amount > 100 for p in payments)
    select customer = customers.id, order_id = o.id
```

MySQL 8.4 makes a semijoin of the test, which loses `p.amount > 100` or repeats
a row for each match where an outer JOIN NULL-extends the rows. The same
happened to `any(...)`, `exists name` and `value in name` in a `where` or an
`on` before a RIGHT or FULL JOIN, and in a relation that an outer JOIN reads
and MySQL merges into it.
A `not any(...)` there lost rows when its test compared one column with a
column of each side of the JOIN, as `p.order_id == o.id and p.order_id ==
customers.id` does: MySQL applied their equality to the JOIN.

MySQL SQL now writes `<> 0` after these tests, and MySQL evaluates them once for
each row whose values they read: index the columns that a large subquery
compares. Tests under `or`, other places and the other targets keep their SQL,
and so do the tests of such a relation that ends with
`LIMIT 18446744073709551615`.
