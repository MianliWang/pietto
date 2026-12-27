### PostgreSQL and MySQL project asof JOINs find their latest rows with one window

A project's backward asof JOIN on PostgreSQL and MySQL was a `LEFT JOIN` or
`INNER JOIN` whose `ON` also tested `NOT EXISTS` for a later matching row. Its
time grew with the pairs of rows: 26,244 orders against 20,666 rates took more
than 30 s on both servers, with an index and without. The SQL now
[finds the latest time of every earlier row](../language.md#backward-asof-join) with
one window over both inputs, and joins to it each joined row at that time. At
100 × 1,000,000, 26,244 × 20,666, 980,000 × 20,666 and 1,000,000 × 1,000,000 rows it
took at most 0.4, 0.2, 2.2 and 4.1 s on PostgreSQL 18.6 and 2.7, 0.3, 7.5 and 22 s on
MySQL 8.4.12, without an index, for `asof left join` and `asof inner join` alike.
A chain of eight asof JOINs of 20,000 rows each took at most 0.7 and 1.8 s.

MySQL keeps the `NOT EXISTS` test for a JOIN whose keys have two types, such as an `Int`
beside a `Decimal` or decimals of other digits, and in a statement that would nest or join
more than MySQL takes with the windows, such as a chain of more than 16 asof JOINs. The
time of such JOINs still grows with the pairs of rows.

A query that takes few rows after the asof JOIN was fast with an index on the joined source. It
still is where a `where` tests the earlier rows alone and without arithmetic, as such a test
now runs before the window: one row of 1,000,000 by its key takes 0.0006 s at most. By a
`limit`, a later JOIN, an `any(...)` over a table, or a `where` that reads the joined row too,
the query now computes the window of the whole earlier relation: 1,000,000 rows beside 100,000
joined ones took 0.02 s at most and now take 1.3 to 1.6 s on PostgreSQL 18.7 and 3.7 to 6.1 s
on MySQL 8.4.13. Choose the earlier rows first, in a table of their own, and write the asof
JOIN [from that table](../language.md#backward-asof-join): it then takes about 0.01 s. Keep the
query's own `where` and `limit`. A `where` that stays and that the table does not have, such as a test of
the joined row, drops rows after the `limit` has counted them. An `asof inner join` drops the rows without a match, so before one
choose the rows of a `limit` among those that have a match, by
`where any(p.product_id == orders.product_id and p.valid_from <= orders.ordered_at for p in prices)`
in that table: 0.03 s at most. With the `limit` alone there, the result has other rows. Where
another JOIN or an `any(...)` reads a relation with an asof JOIN on MySQL, the joined source
needs an index on its keys and time.

The SQL of every other PostgreSQL and MySQL project asof JOIN changes, and its
[`ranges`](../spec/project-cli-json-v2.md) have the new `asof_*` roles. Every row is as it
was: each tied latest row is kept, and a `None` key or time matches nothing. Diagnostic
codes and `requirements` do not change, and no statement is refused for its window. Emit
the SQL of such a statement again.
