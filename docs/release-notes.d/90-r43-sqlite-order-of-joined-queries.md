### SQLite projects read joined queries in an order without products

This is about queries that join other queries, which SQLite projects refused in
0.2.8. SQLite expects few rows of a query with `group by` and of the rows that
`row_number() window(...) == 1` picks, however many there are, and could pair them
with every row of another table. The time then grew with the square of the rows.
The SQL writes `CROSS JOIN ... ON` where a JOIN must stand behind the inputs before
it, and now does so in more cases. The rows are the same:

- The query that joins the numbered rows computes the test itself, as in
  `let newest = ranked.pos == 1` with `where newest`, or a query that reads it
  does, also where the numbered rows come by a LEFT, RIGHT or FULL JOIN whose other
  rows the test leaves out. A program with an index on every key and `ANALYZE` took
  6.5 seconds over 40,000 sales, and takes 0.08 seconds now, as with
  `where ranked.pos == 1`.
- A joined query joins tables itself, as `sold` does in `from latest inner join sold
  on sold.id == latest.id`: SQLite could pair `latest` with the second table of
  `sold`. Beside such few expected rows the SQL of the joined query begins with the
  table by which its reader finds it, so with `cust` in `inner join wide on
  wide.cust == latest.cust` where `wide` joins `sales`, `prod` and `cust` and has
  `cust = cust.id`.
- An `on` compares fields of two such inputs, or one of them and one of another
  input.
- A test compares a `Bool` field of a query with a window, `distinct` or `limit`
  with `True` or `False`.

SQLite 3.53.1 also took a product where such joined rows are sorted, grouped,
numbered or made distinct by keys of two inputs and one key is the primary key of a
table, as in `order by sales.id, totals.last`. A `+` before that key prevents it:
``ORDER BY +`s0`.`id` ASC NULLS LAST, 2 ASC NULLS LAST``. Such a query over 40,000
sales, 400 products and 2,000 totals took 2.6 seconds, and takes 0.05 seconds now.
Beside a `limit` of up to 1,000 rows no `+` stands where SQLite can stop early
without a product. It cannot where a `where` reads another table than that of the
first key, nor where the first key is a `unique` field and each JOIN of a table
finds one row by a `unique` field, as in `inner join prod on prod.id ==
sales.prod`. Such a query reads and sorts all rows of the join.

A test that keeps few rows of an input behind a `CROSS JOIN` does not spare the rows
before it. Where that matters, make this input the `from` input. The
[SQL section](../spec/sqlite-project-v1.md#sql) has the whole rule.
