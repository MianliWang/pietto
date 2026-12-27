### A single-file asof JOIN returns every tied latest row

In a single file, a backward asof JOIN whose joined table breaks its declared
`unique(...)` returned one of the tied latest rows, and which one could change from
run to run. It now returns each of them, as in a project. An aggregate of earlier
fields after it then counts such an earlier row once for each tied row. Where the
declared unique holds, the rows are the same.

PostgreSQL and MySQL SQL no longer has a `LATERAL` subquery with `LIMIT 1` for each
earlier row. It
[finds the latest time of every earlier row](../language.md#backward-asof-join) with
one window over both inputs, whose rows hold the columns of the earlier relation, and
joins to them each joined row at that time. Without
an index, 26,244 orders against 20,666 rates took 10 to 17 s on PostgreSQL 18.6 and
more than 60 s on MySQL 8.4.12; they now take 0.10 s and 0.29 s. 980,000 orders took
more than 60 s on both and now take 2.0 s and 9 s. With an index on the joined keys and
time the old SQL was faster where few earlier rows meet many joined ones: 100 rows
against 1,000,000 took 2 ms on PostgreSQL and now take 0.3 s.

The old SQL also did little work where the query keeps few of its earlier rows. A test
of the query's `where` that reads only inputs before the asof JOIN now runs before the
window, but where a RIGHT or FULL JOIN follows, and on MySQL not a test with an
`any(...)`. And where a `limit` counts only those
rows, as after `asof left join` with an `order by` of their fields, the SQL chooses them
first, in a CTE named `__pietto_first`: the first 20 of 1,000,000 orders take 0.001 s on
PostgreSQL and 0.002 s on MySQL. In every other query the window runs over every earlier
row. Where few of them stay and an index serves the joined keys and time, the statement can then be
1,000 times slower than before and more. Seconds for 1,000,000 orders beside 100,000 prices with such
an index:

| | PostgreSQL 18.7: `0.2.8` | now | MySQL 8.4.13: `0.2.8` | now |
| --- | --- | --- | --- | --- |
| The first 20 of an `asof inner join` | 0.002 | 1.4 | 0.02 | 4.2 |
| A later JOIN that keeps 20 | 0.0005 | 1.5 | over 40 | 5.6 |
| An `any(...)` over a table that keeps 20 | 0.0005 | 0.0008 | over 40 | 5.8 |
| One order, before a `right join` that follows the asof JOIN | 0.004 | 1.6 | 0.0004 | 6.2 |
| `(orders.id == 42 and price.cents > 1) or orders.id == 43` | 3.4 | 1.3 | 0.0003 | 3.9 |

Choose the rows in a table of their own before the asof JOIN, as in `table chosen:` with
`from orders`, `where id in (42, 43)` and `select id, product_id, ordered_at`, and write the
asof JOIN `from chosen`. All but the first then took 0.004 s at most on both servers. Keep the query's
own `where` and `limit`: a `right join` after the asof JOIN would else add rows without an order. For
the first 20 of an `asof inner join`, a table with the `limit` alone gives other rows, since the JOIN
drops the orders without a price. Choose the first 20 that have one, by
`where any(p.product_id == orders.product_id and p.valid_from <= orders.ordered_at for p in prices)`
in the table: 0.03 s at most.

On MySQL an earlier relation that MySQL stores in one temporary table, such as one
with grouping, DISTINCT, a `limit` or a window, is computed once for both reads of the
window. MySQL also stores each step of a chain of asof JOINs once: two
of them over 20,000 such rows took 13.4 s and now take 0.4 s, and five in a row 36 s and
now 1.0 s. MySQL takes about 0.1 s longer to plan a chain of eight and 0.5 s one of ten. In a
longer one, or one of ten with other tables between the JOINs, each window reads every joined
row: MySQL 8.4.13 answers such a chain of two reads for each step with error 4169.
MySQL nests the windows of 16 asof JOINs. In a longer chain the first JOINs, as many as must,
find the last time with a subquery for each earlier row, and so does every JOIN with a key
of type `Json` or `Any`. With an index on the joined keys and time that takes less than
the old SQL (5,000 rows of each table with an `Any` key 0.06 in place of 0.15 s), but a chain of
62 takes longer. An
`order by` of the query itself needs MySQL to sort a document larger than its sort buffer
(error 1038) where the old SQL could follow an index.

PostgreSQL computes the rows before the JOIN once too, for both reads of the window: where they
have an `any(...)`, a test or a JOIN of a table of the file, or an `in` or a bound for a key, a CTE
of the window stores them. The one row that a `where` keeps of a table with 1,000,000 rows takes
0.001 s. The second read has the tests of the keys again, in a project too, so that PostgreSQL reads
the joined rows of these keys alone: the 150 orders of one product take 0.002 s beside 1,000,000
prices. A bound that keeps most keys costs time, as the rows are stored all the same: where every
order passes `orders.product_id >= 0`, 300,000 of them take 2.6 s in place of 1.8 and 1,000,000
take 5.1 s in place of 3.1, against 2.1 and 8.5 s with the SQL of 0.2.8.

With an `Any` key MySQL hashes the latest rows, also beside a second key of a few values, but not
for one order by its `unique` key, for the orders of a `limit` or before a RIGHT JOIN: 20,000 orders
beside as many prices take 0.3 to 0.4 s. [Two cases stay slow](../language.md#backward-asof-join): few
orders beside a large joined table, 200 of them 0.9 s beside 1,000,000 prices, and a
`right join` by a field of the orders. Declare the type of the key there.

PostgreSQL computes each window once: the SQL has a `LEFT JOIN` for both kinds of asof JOIN,
with the test of an `asof inner join` in the `WHERE`, and ends the relation in `OFFSET 0`,
or stores it with `AS MATERIALIZED`, where another one reads it. One case stays slow:
where PostgreSQL expects one row of 20,000 on both sides of a later JOIN with that relation,
as behind three tests such as `orders.id + 0 == orders.id`, the JOIN takes 24 s in place
of 0.07.

The SQL of every single-file asof JOIN changes, also in the seven qualified files
with a FULL JOIN. Diagnostic codes do not change, and MySQL still refuses an asof JOIN
beside a FULL JOIN in every other file. Emit the SQL of such a query again.
