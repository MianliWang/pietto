### Keep the order of MySQL's distinct rows

**Emit such SQL again.** At MySQL's default settings a `select distinct` with an `order by` could
return its rows in another order, without an error. Release 0.2.8 writes such SQL too.

MySQL can read the rows in the order of an index and drop the equal ones in a temporary
table. Once that table outgrows `tmp_table_size` (16 MiB by default) the rows come in the
order of the table: 1,500,000 rows with `order by id desc` came as 1, 2, 3. This held for a
project's `select distinct` over a JOIN, for one over a single table with a `limit`, and for
a file whose source is a view with a JOIN. A `limit` kept the right rows, in the wrong order.

The last SELECT of a statement now sorts such rows once more after it has them, outside a
derived table that holds the SELECT with its ORDER BY and LIMIT:

```sql
SELECT `__pietto_order`.`c0` AS `kind`, `__pietto_order`.`c1` AS `day`
FROM (SELECT DISTINCT ... ORDER BY `t0`.`c1` DESC LIMIT 10) AS `__pietto_order`
ORDER BY `__pietto_order`.`c1` DESC
```

Rows of one source whose outputs hold a `unique(...)` key of it are a GROUP BY without a
`limit`, which reads them in the order of the key's index:

```sql
SELECT `t0`.`c0` AS `id`, `t0`.`c1` AS `kind` FROM ... GROUP BY `t0`.`c0`, `t0`.`c1` ORDER BY `t0`.`c0` DESC
```

MySQL still skips the rows that a DISTINCT does not need: 2,000 customers of a JOIN with
2,000,000 orders took 64 ms, as before, and `limit 10` over 1,500,000 rows 0.2 ms. The
second sort has a price where nearly every row is distinct: 1,500,000 rows of a LEFT JOIN
took 7.5 s for 6.2 s, a `limit` of 100,000 of them 0.28 s for 0.24 s, and one table whose
shape declares no key 3.8 s for 2.4 s. With the key declared that table took 1.6 s. Rows of
more than 256 KiB need a larger `sort_buffer_size`, else MySQL ends with error 1038, as it
did where no index gave the order, but for rows with a `MEDIUMTEXT` or a larger column, which it
sorts by their position. [The page](../language.md#the-order-of-distinct-rows-on-mysql)
has the rule and the times.

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql`, MySQL, both modes, `select distinct` with an `order by` | `SELECT DISTINCT ... ORDER BY` | that SELECT, with its LIMIT, in the derived table `__pietto_order`, and its ORDER BY once more |
| `emit-sql`, MySQL, both modes, rows of one source with a key of it and no `limit` | `SELECT DISTINCT ... ORDER BY` | `SELECT ... GROUP BY ... ORDER BY` |
| Project JSON, the `ranges` of such a DISTINCT | `distinct`, `label` | [the roles](../spec/project-cli-json-v2.md) from `distinct_group_by` on, or `sorted_open`, `sorted_scope`, `sorted_qualifier`, `sorted_column`, `sorted_name`, `sorted_close` and `sorted_table` |

`compile_query`, bundles and the statements that `mysql_rows` sends change alike. A DISTINCT
with a `Float`, or one that already was a GROUP BY, keeps its SQL, and so does a relation that
another one reads.
