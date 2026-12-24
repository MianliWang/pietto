### Read a relation more than once on MySQL without losing rows

MySQL keeps a grouped, DISTINCT, limited or windowed relation, a set, `values` or a
relation with an `any` in an output in one temporary table for the whole statement.
When a statement read such a relation twice and that table left memory, as it does
past `tmp_table_size`, 16 MiB by default, MySQL 8.4.12 lost rows of the second read
without an error, or failed with error 1146. Here a FULL JOIN reads `newest` twice:

```pietto
table newest:
    from orders
    select id, customer
    order by placed desc
    limit 100

query result:
    from customers
    let n = newest
    full join n on n.customer == customers.id
    select customer = customers.id, order_id = n.id
```

Each read of such a relation now stands in a SELECT of all its rows, in projects and
in single files, and MySQL computes the relation once for all of them:

```sql
... JOIN (SELECT * FROM `p4` LIMIT 18446744073709551615) AS `m3` ON ...
```

Generated programs with two to nine such reads gave the rows of PostgreSQL on MySQL
8.4.12 and 8.4.13. MySQL copies the
stored rows for each read: a query with two reads takes as long as with 0.2.7, up to
about three times as long where each keeps a few of 50,000 rows (423 ms for 244 ms), and one that
reads a window over 150,000 rows four times took 2.1 s, for 0.7 s with 0.2.7.
Leave the LIMIT, MySQL's largest, in place when you run the SQL yourself: without it
MySQL can still lose the rows.

Error 1146 stays possible, as with 0.2.7: a statement that reads a stored relation more
than once fails with it when the server has no memory left for temporary tables, because
other sessions hold its `temptable_max_ram`. No row is wrong then. On `mysql_rows` the
failure now has the `detail` `temporary_table_memory_limit_exceeded` beside PIE-R3003.
Run the statement again, raise `temptable_max_ram`, or send `SET SESSION big_tables = ON`
before SQL that you run yourself, which takes 2.4 to 2.9 times the time.

This also corrects wrong rows of another kind. In a project MySQL merged into each read
a relation that has a `sum` window beside a `row_number` or a similar one, that joins a
`let` with a `limit`, or whose `where` reads one with `capture` lines, and picked for each read among tied rows: two reads of
one relation gave one key two row numbers. Where a statement reads such a relation more
than once, its SQL now ends in `LIMIT 18446744073709551615`, and all reads share one
choice. MySQL then computes the relation for all its rows: a query for a few rows of 50,000
took 0.9 s, for 0.5 ms with 0.2.7. End the `order by` of the `let` or the window with the
fields of a `unique(...)` key of its source, such as `order by placed desc, id desc`: then
no rows tie, and the SQL and its time stay as they were.

**A second read of an `intersect` or `except` whose rows hold no `Float` is now
refused** in a project, with PIE-B1003 `relation_read_limit_exceeded`: MySQL lost rows
of it even in memory, and no form of the SQL kept them. A FULL JOIN reads each of its
inputs twice, and an `Int` `/` or `%` and a `Float` `*` or `/` each of its operands at
least twice. Read the set in one relation
that MySQL stores, such as `table w:` with `from common` and `select distinct id, key`,
and read `w` in its place, or emit the statement for PostgreSQL. Over an `intersect all`
or `except all`, select `id`, `key` and `n = row_number() window(order by id)` in `w`,
as `distinct` would merge equal rows.

`save_recoverable` and `recover` refuse on MySQL, with PIE-R1004
`recovery_form_not_admitted`, a query that reads more than once a stored relation with a
`limit`, a window that picks among tied rows or a parameter in its SQL. In project JSON the two parts
around the name are additive `syntax` ranges of the roles `shared_open` and
`shared_close`. Other statements keep their SQL. Details:
[MySQL relations that a statement reads twice](../language.md#mysql-relations-that-a-statement-reads-twice).
