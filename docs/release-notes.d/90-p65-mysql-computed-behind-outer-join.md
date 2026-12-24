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
or ends the relation in `LIMIT 18446744073709551615`: a constant, a `coalesce`, an
`is None`, a `same_value`, a conditional with one of them as a result and a value
that reads another relation, and each computed value of a FULL JOIN. Behind a LEFT or
RIGHT JOIN, a value that is None wherever the fields that it reads are, such as
`price - cost`, keeps its SQL, and so MySQL still plans the JOIN as an inner one under
a condition such as `where k.margin > 5`;
[the language page](../language.md#mysql-project-values-behind-an-outer-join) lists
both kinds. A LATERAL let with that LIMIT is computed again for each outer row.
`mysql_rows` refuses `MEMORY` temporary tables and computed source view columns.

A value longer than the whole `max_bytes` now fails the attempt with
PIE-R3004 like any read past the limit, with a PIE-R5001 cleanup failure where
the cleanup's own read is then refused. Such values include a long text
in a `NOT NULL` column on `mysql_rows`, a catalog value on `postgres_rows`, a key-scan value, which is
new with `verify_keys`, and a guard statement's argument, such as a long text
parameter. Earlier releases gave the unclassified PIE-R3999 for a catalog value, for a
guard statement's argument, for a session-context value on `mysql_rows`
(measured at budgets of 1 to 32 bytes) and for that text, where it also rolled
the attempt back. The read just before COMMIT, the epoch read of `mysql_rows`
and the context read of `postgres_rows` and `postgres_adbc`, now also fails the
attempt with PIE-R3004 when it crosses `max_bytes`, after the delivered batches
and without COMMIT. The same read before the ROLLBACK of an early `close()`
raises nothing, sends no ROLLBACK, and is `outcome.primary` PIE-R3004
(before: PIE-R3006 for both).

On `mysql_rows` `max_rows` no longer counts the rows of catalog reads, so
`max_rows=1` takes a query with `limit 1`, which was refused with PIE-R3004.
A handle closed after the one batch that held every row now has the `end`
`STOPPED_EARLY`, as on the PostgreSQL routes, where it was `FAILED` without
a `primary`.

Other targets keep their SQL. MySQL statements without such a value behind an
outer JOIN keep theirs apart from the
[optimizer hint](../language.md#mysqls-optimizer-switches) that every MySQL
query now has.
