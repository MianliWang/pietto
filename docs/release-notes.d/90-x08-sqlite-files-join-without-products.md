### SQLite files read joined queries without a product of their rows

For a join such as `inner join orders on wanted.k + 1 == orders.id`, a file
can use the range of `k` in a `values` table to prove that adding one is safe.
SQLite can then test the join before a correlated `not any(...)` would scan
the table for each pair of rows. An addition that can overflow still waits
for the filter.

This is about files in which one table or query joins others, which SQLite files refused in
0.2.8. SQLite expects few rows of a query with `group by` and of the rows that
`row_number() window(...) == 1` picks, however many there are, and could pair them with every
row of another table, as in this query over sales with an index on `cust` and on `prod`:

```pietto
query result:
    from sales
    inner join prod on prod.id == sales.prod
    inner join latest on latest.cust == sales.cust
    select sales.id, prod.cat, latest.qty
```

SQLite could visit a product of rows here. The SQL has ``CROSS JOIN `latest` AS `latest` ON
...``, which SQLite leaves behind the inputs before it. A file keeps the authored `from`.
For a sale that finds one product and one customer, an order by product and sale
can keep both lookups after the sale so SQLite need not start from customers.
When a reader looks up a join by a later input, SQLite can index the fields of that join
before computing checked outputs. An unmatched row of a `left join` then need not run a
multiplication that would overflow.

An order such as `order by sales.id, g.m` after a JOIN of `g`, one row for each customer,
could also make SQLite pair every group with every sale. The SQL can use
``ORDER BY +`sales`.`id` `` to let SQLite sort the matches instead. Where two inner
joins look up a table and a group by the same integer field, the SQL can also compare
their keys directly.
Where the group joins the result of a join on that same field, a private column
can make both keys available without changing the result.
A small page can keep its indexed order when the lookup itself
picks the latest rows. Some plans can still take longer, particularly where SQLite
would otherwise start from a group and read it without storing it.
[Files over tables and queries](../language.md#sqlite-tables-queries-and-relation-lets) says where
each of these stands.

### A guard before a column that can fail holds in SQLite projects

A SQLite project could fail for a row that the left side of `and` or `or` decides, where the
right side reads a column that another table or query computes with a check:

```pietto
table costs:
    from orders
    select id, sample = price == 1, total = amount * 1000000

query result:
    from costs
    select id, small = sample or total < 5000000
```

A sample whose `amount` times a million leaves 64 bits ended the query with `integer overflow`,
although `sample` decides its row. The SQL now tests the left side first, as it did where the right
side computes the product itself, and so it does for the lower end of a range, as in
`0 <= id <= total`. A guard that reads an `any(...)` through a column also holds where
only a `where` reads the result. Nested `and` and `or` can test their operands once, in order,
so alternating them no longer doubles the SQL at every step. 0.2.8 refuses such projects.

### A test of a constant on SQLite takes no effect from the guard before it

On SQLite this query could end with `integer overflow` for an order that `stock != 0` leaves
out, without an index on `stock`, in 0.2.8 too:

```pietto
query result:
    from orders
    where stock != 0 and amount * 1000000 > 1 and stock == 2
    select id
```

SQLite writes the 2 of the last test into the first one, which is then true for every row. The SQL
of such a test is now `stock IS 2`, which SQLite writes nowhere else and by which it finds the rows in
an index as before. It is so in a `where`, in the `on` of an INNER JOIN and in an `any(...)`, only where
an operation that can fail stands before the test and another part of the condition reads the
column, including through an alias. A test on an unrelated column keeps its equality and can
still use an index, even with a value such as `nullif(2, 1)`.
