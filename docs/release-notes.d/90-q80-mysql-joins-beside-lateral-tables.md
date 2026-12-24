### Return the right rows on MySQL from a JOIN beside a joined top-k `let` or an asof JOIN

MySQL 8.4.12 could return wrong rows, without an error, for SQL that earlier
versions wrote as VERIFIED: values of another row, and rows repeated or lost.
Three conditions met:

- the query joins a `let` with `capture` lines and a `limit`, or one without a
  limit that selects a value of a field and another relation, such as
  `known = customer_id in known_ids`; or it is a single file with an `asof` JOIN;
- another `inner join` or `cross join`, or an `any`, `exists` or `in` that a
  condition requires, stands beside it: in the same query, in a table that it
  reads or in a query that reads it. A `left join` or `right join` counts too
  where a later condition drops its rows without a partner;
- MySQL runs that other JOIN without an index, and the columns that it holds in
  memory outgrow `join_buffer_size`, 256 KiB by default.

MySQL adds bytes of its own to each row in memory. At the default settings the rows
were right with 5,500 rows in each table and wrong with 6,000 where the query read
two integer columns of each, about 100 KB of values; with wider rows or a smaller
`join_buffer_size` it can begin sooner. Here each order gets the two lowest
offers for the kind of its part. With 40,000 orders and 40,000 parts MySQL
returned 76,538 rows instead of 53,270:

```pietto
query order_offers:
    let lowest:
        capture parts
        from offers
        where offers.kind == parts.kind
        select price
        order by price
        limit 2
    from orders
    inner join parts on parts.id == orders.part_id
    let l = lowest
    left join l on True
    select id = orders.id, price = l.price
```

If you keep SQL from an earlier version, or a view made from it, emit it again. A
result saved from such a query may be wrong too. PostgreSQL was right.

Look at the last SELECT of each view that you make from MySQL SQL. Where it joins a
`LATERAL (...)` that ends in a `LIMIT`, the view must end in `HAVING TRUE`, or after
an `ORDER BY` in `LIMIT 18446744073709551615`, before another query JOINs it or
reads it in `any`, `exists` or `in`: MySQL merges it into that query, and Pietto
cannot tell a view from a table. An `asof` JOIN is such a table, and so is a `let`
that Pietto itself ends in `LIMIT 18446744073709551615`, as it now does where a
`left join` reads one that selects a captured field or a computed value and neither a
field of its own table that is never `None` nor one that the `on` compares.

In projects and single files MySQL SQL now keeps the two apart: the relation with
the other JOIN ends in `HAVING TRUE`, or in `LIMIT 18446744073709551615` where it
has an `order by` or a later condition drops rows of an outer JOIN in it, and in a
single file it can be a derived table `__pietto_chain`. MySQL stores its rows first: with 100,000 rows in
each table, queries took 0.8 to 2.6 times as long, and the first ten rows of an asof
JOIN that an index had served 0.5 seconds instead of 8 milliseconds. Without an index
a `left join` whose rows without a partner a later condition drops can take far
longer where the joined table holds an `any` or a JOIN, more than 60 seconds instead
of 9 in one case: write `inner join` there, which returns the same rows. Other MySQL
statements, and those for other targets, keep their SQL.

The project emission JSON has one additive `ranges` role for it, the `syntax`
role `kept_apart`.

**Two kinds of MySQL statements are now refused** with PIE-B1003
`relation_read_limit_exceeded`: with literals as parameters, one that reads such a
relation twice where the relation's own SQL holds a parameter; and one that reads
such a relation more than 61 times, also in the parts of a `union all`. Read the
relation less often, or declare it again under another name. A relation of a single
file whose `asof` JOIN stands beside another JOIN, one of them an outer JOIN, is now
read at most twice (PIE-B1000) where an outer JOIN or a test reads it, as "Return the
right rows on MySQL from a relation with an outer JOIN and another JOIN" says. In a
single file each `__pietto_chain` also counts toward the 64 nested SELECTs that MySQL
takes, so PIE-B1000 now refuses a chain of more than about 30 such relations, each
read through the next. Details:
[MySQL JOINs beside a LATERAL table](../language.md#mysql-joins-beside-a-lateral-table).
