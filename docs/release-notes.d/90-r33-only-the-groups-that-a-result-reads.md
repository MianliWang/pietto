### Compute only the groups that a result reads

On PostgreSQL and MySQL a query that groups a whole table, or numbers its rows by
partitions, now computes only the groups and partitions that its reader can keep. No
program has to change:

```pietto
query part_average:
    from sales
    group by part_id
    select part_id, average = avg(quantity)

query small_sales:
    from sales
    inner join parts on parts.part_id == sales.part_id
    inner join part_average on part_average.part_id == sales.part_id
    where:
        parts.brand == "Brand#23"
        sales.quantity * 5 < part_average.average
    select sales.sale_id, sales.quantity
```

The SQL of `part_average` in this statement reads the sales of that brand's parts alone. The
same holds for the last event of each user where the reader wants purchases only. It works in single
files and projects, and in what `compile_query()` compiles for `execute()`. Saved results
(`save()`, `save_recoverable()`, relay) run the statement as authored, as before.

**On MySQL the shape names the index.** The grouped column has to begin an `index(...)` or a `unique` key
that the shape of its table declares, here `by_part = index(part_id)` in the shape of `sales`. MySQL
then begins with the few keys. Where the table has no such index it would look each of its rows up in the
joined table, 1.8 seconds in place of 0.5 for the last statement below, so without the declaration the
statement stays as it was. The first row or the latest row of each key needs no index.
For groups without windows, MySQL skips the second read where the
grouped field alone is unique or a filter already selects its value.

Times in ms with `--rewrite-rules off` and without it (TPC-H at scale 0.4 on PostgreSQL and
0.1 on MySQL with the index declared, 1,000,000 events; the same rows):

| Program | PostgreSQL | MySQL |
| --- | --- | --- |
| TPC-H 17: small orders against the average of the part | 1,436 to 26 | 484 to 11 |
| the first row of each event, purchases only, with the rate of the day | 1,098 to 385 | 9,222 to 1,143 |
| the ten parts of a brand with the largest quantity | 1,291 to 326 | 473 to 91 |

**When it is slower.** The condition reads a table a second time. Where the reader's test
keeps almost every key, that is lost: in the slowest of our measurements, over many small groups,
such a statement took twice as long on PostgreSQL and three times on MySQL. MySQL also looks the
rows of each key of a joined table up through an index: where a test that seems to pick few parts kept
all 20,000, a statement took 1.8 seconds in place of 0.3. So the condition is written only where the
program says that a test picks few keys, by `==`, `in`, a range or `like` with a fixed beginning,
and on MySQL a range of a joined table needs both bounds. A test of a Bool does not count.

Where the reader asks for one group itself, as in `totals.customer_id == 17`, the servers compute only
that one already, and the statement stays as it was. A range of a key goes into the first query with
the condition: the totals of each customer and day since the first of January, for the customers of one city, took 40 ms
in place of 653 on PostgreSQL and 78 in place of 3,542 on MySQL.

**What else changes.**

- `emit-sql` of a file takes `--rewrite-rules`, as that of a project does. Its new value `v2`
  is the default in both, in `compile_sql`, `compile_all_sql` and, as the new keyword
  `rewrite_rules`, in `compile_query`. `off`, the default before, writes each statement as authored. `v1`
  still names the two rules of projects on PostgreSQL.
- A statement in which something can fail stays as it was, wherever it stands: a test such as
  `10 / quotas.parts > 1` or `stock.available * 2 > sold.total` with an `Int`, the sum of an `Int`, a quotient. Beside fewer groups a
  server may read other rows of another table, and fail for one of them. What the result itself shows may
  fail, if it has no `limit`. The product, sum or difference of a `Decimal`, as `sales.quantity * 5` above, cannot fail where
  its type has room, nor can a conditional or a `coalesce` between two numbers. A `Decimal(38, 0)` beside 1.5 has none.
- On MySQL the sum of an `Int` may stand in the first query where the statement joins only one more table. Such
  a sum can pass its type for a group that no result row needs: the statement could fail, and now gives its rows.
- A statement stays as it was where the first query, or one that reads its rows, adds up Floats or takes the mean of
  an `Int`: the last digits depend on the order in which a server adds the rows. The mean of a `Decimal`, as above, is exact.
- The SQL text of such a statement is another one, and only of such a statement. Names,
  types and order of the columns, warnings and refusals are as before.

[The language page](../language.md#computes-only-what-the-result-needs) has the rule, its
premises and why the rows stay the same.
