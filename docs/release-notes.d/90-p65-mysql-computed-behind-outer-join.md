### Keep computed columns None where an outer JOIN finds no row on MySQL

In a MySQL project, a computed value could stay set in a row that an outer
JOIN fills with NULL, so conditions on it returned wrong rows. This query
returned no row:

```pietto
table known:
    from customers
    select id, found = 1

query strangers:
    from orders
    let k = known
    left join k on k.id == orders.customer
    where k.found is None
    select id = orders.id
```

The JOIN now writes such a column as ``IF(`m1`.`c0` IS NULL, NULL, `m1`.`c1`)``,
or ends the relation in `LIMIT 18446744073709551615`. MySQL keeps such a
relation, like grouped, DISTINCT, windowed and set ones, in one temporary table
and lost rows of a second read once it left memory. Each of two
reads now reads its own copy, at about twice the time; a third read, or a
second of an `intersect` or `except` without a `Float`, a relation whose SQL
holds a parameter or one that picks among tied rows, is refused (PIE-B1003
`relation_read_limit_exceeded`, PIE-B1000 in single files). A LATERAL let
with that LIMIT is computed again for each outer row. `mysql_rows` refuses
`MEMORY` temporary tables and computed source view columns.

A value longer than the whole `max_bytes` now fails the attempt with
PIE-R3004 like any read past the limit, with a PIE-R5001 cleanup failure where
the cleanup's own read is then refused. Such values include a long text
in a `NOT NULL` column on `mysql_rows`, a catalog value on `postgres_rows`, a key-scan value, which is
new with `verify_keys`, and a guard statement's argument, such as a long text
parameter. `0.2.3` gave the unclassified PIE-R3999 for a catalog value, for a
guard statement's argument, for a session-context value on `mysql_rows`
(measured at budgets of 1 to 32 bytes) and for that text, where it also rolled
the attempt back. The read just before COMMIT, the epoch read of `mysql_rows`
and the context read of `postgres_rows` and `postgres_adbc`, now also fails the
attempt with PIE-R3004 when it crosses `max_bytes`, after the delivered batches
and without COMMIT. The same read before the ROLLBACK of an early `close()`
raises nothing, sends no ROLLBACK, and is `outcome.primary` PIE-R3004
(`0.2.3`: PIE-R3006 for both).

On `mysql_rows` `max_rows` no longer counts the rows of catalog reads, so
`max_rows=1` takes a query with `limit 1`, which `0.2.3` refused with PIE-R3004.
A handle closed after the one batch that held every row now has the `end`
`STOPPED_EARLY`, as on the PostgreSQL routes, where `0.2.3` said `FAILED` without
a `primary`.

Other targets keep their SQL. MySQL statements without such a value behind an
outer JOIN or a second read of such a relation keep theirs apart from the
[optimizer hint](../language.md#mysqls-optimizer-switches) that every MySQL
query now has.
