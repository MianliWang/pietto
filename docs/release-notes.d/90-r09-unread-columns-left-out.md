### PostgreSQL and MySQL project SQL leaves out what nothing reads

A column of a table, query, `let` relation or JOIN that no later step, test, key, order
or output reads is no longer in the SQL of a project. A JOIN carried every column of its
sources through each later stage before. For this query over a table `lineitem` of 16
columns and a table `orders` of 9:

```pietto
query late_orders:
    from lineitem
    inner join orders on lineitem.l_orderkey == orders.o_orderkey
    where lineitem.l_shipdate > orders.o_orderdate
    select orders.o_orderkey, lineitem.l_quantity
```

```sql
WITH "p0" AS (SELECT "m0"."l_quantity" AS "c4", "m0"."l_shipdate" AS "c10", "m1"."o_orderkey" AS "c16", "m1"."o_orderdate" AS "c20" FROM ...
```

The server reads and computes less. On 38 comparison queries the statements have 54
percent of the bytes that they had with these columns.

**The rows of a statement that ran do not change, but for the last digits of a `Float` total.
A statement that failed for a value in a column that nothing reads, such as a division by zero
or an overflow, now runs.** A server adds up `Float` values in an order that it chooses, and
MySQL no longer takes that of a `median` that nothing reads
([Float totals](../language.md#float-totals)). The server chooses the order of JOINs and tests
that nothing keeps apart, and which rows below a `limit` it computes, and it can choose again
for the shorter statement: test the divisor in the value itself.
[The page](../language.md#columns-that-nothing-reads) says which columns stay:

- those of `distinct`, of set operations and of `values`;
- one that holds a query parameter, or a literal that `--literal-policy bind-safe` makes
  one, or reads a relation with one, with its error;
- a window, and on MySQL a subquery, quantile, `first` or `last`, that keeps its relation
  apart, where the server could otherwise compute a value that can fail, such as the
  `100 / amount` of a later `where` or of a `scalar` in it, for a row that an earlier JOIN or
  `where`, or on PostgreSQL an `intersect`, drops;
- on MySQL a column that is never `None`, which tells the rows that an outer JOIN misses, in a
  relation of which a `full join` reads a computed value, or another outer JOIN one such as a
  `coalesce` or a division, which does not become `None` there by itself or can fail in Pietto's
  own check;
- on PostgreSQL a window beside a `sum` or `avg` window that is read and a later test of
  another window;
- every column where a relation is kept apart for a second read or for its length and such a
  value is read;
- in the count of the `Text` literals of a statement, which refuses more than 8 MiB of
  them before the SQL is built, those of the columns left out; a lower limit that the
  contract declares holds for the SQL as it is written;
- on MySQL every column of a statement that would read an `intersect` or `except` a second
  time without them, which it refuses.

On MySQL a relation that only such a window or subquery kept stored ends in `HAVING TRUE` in its
place, where the server would else search its tables again for each row of another relation,
without an index or as a product: a relation with a JOIN or a test of its own that is joined or
tested, also inside an `or`, and one of a single table that a JOIN compares by more than equal columns, or that an
`any`, a `scalar` or a `let` with a `capture` reads by no declared key.

A relation, also a `let` with a `capture`, that ends in `LIMIT 18446744073709551615` on MySQL for the missing rows of a value
that nothing reads, such as a `coalesce`, keeps that LIMIT without the value where MySQL could
otherwise compute one that can fail for a row that a filter removes.

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql --project`, PostgreSQL and MySQL, an unread column | in each CTE after its source | not in the SQL; the labels of a CTE can have gaps, such as `c4`, `c10` |
| The same, a table, query or `let` that only such columns read | a CTE | not in the SQL |
| Project JSON, `ranges` and the entries of `requirements` with `denominator` `generated` | tell of every column | tell of the columns in the SQL |
| `export-dbt`, a source that only left-out columns read | among the model's `depends_on` and the package's sources | not there |
| `execute()` and the other routes, `source_column_missing` and `source_column_type_mismatch` | for every column of the sources of a JOIN | for the columns that the SQL names |
| `execute()`, `collection_limit_exceeded` | for each collection of the relations that the query reads | for each collection in the SQL |
