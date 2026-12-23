### Read the first rows for each outer row on MySQL

A `scalar`, `in` or `not in` read can now take a `let` with `capture` lines that ends
in `order by`, `limit` or both in a MySQL project too. PostgreSQL already emitted it;
MySQL refused the query with PIE-B1003 `mysql_correlated_order_or_limit_read_not_admitted`.

```pietto
query result:
    let newest:
        capture customers
        from orders
        where orders.customer_id == customers.id
        select id
        order by:
            placed desc
            id desc
        limit 1
    from customers
    select id, newest_order = scalar newest.id
```

The SQL has the form that PostgreSQL has: the `order by` and the `limit` stand in a
derived table inside the read, once for each outer row. In a preregistered test of
301,470 cells under 30 MySQL settings, no cell of MySQL 8.4.12 had other rows than
PostgreSQL 18.6; 2,128 cells ended in a timeout or in an error of MySQL's own.

- End the `order by` with a field that is unique among the rows. Among tied rows each
  database picks its own. Ascending keys put None first on MySQL and last on PostgreSQL,
  so a key that may be None can keep other rows.
- A `scalar` read of more than one row stays the database's own error (PIE-R3003).
  Under the query's own `order by` and `limit` MySQL reads it for every row and
  PostgreSQL only for the rows that it keeps, so MySQL can report the error where
  PostgreSQL returns rows.
- In a `where`, MySQL SQL writes `(value IN (...)) = 1`. Without the
  comparison MySQL 8.4.12 lost rows and added others where the statement also joined
  or tested a table larger than the join buffer (256 KiB by default).
- Such a read counts as one read of the relation that the `let` reads. MySQL project
  SQL still refuses a statement that reads a stored relation three times.
- `save_recoverable` and `recover` still refuse a query with such a read.

`compile_query`, `load_bundle` and execution also take such a read now, and a JOIN of
such a `let`, when the statement reads another relation with an `order by` or `limit`
of its own. On both databases they refused the SQL that `emit-sql` had verified, with
PIE-R1004 `COMPILED_ALIASES`.

MySQL project SQL now also writes `EXISTS (...) = 1` and `(value IN (...)) = 1` for a
test of a `let` that reads a captured field and selects a value with a relation read
in it, such as `select known = id in ids`. The bare test had the same fault.

On both databases `emit-sql` could print SQL that read the wrong column, as VERIFIED,
where the `select` of a `let` read a captured field and both the query that declares
the `let` and another relation of the statement had a JOIN: the `let`'s own derived
table could have the alias of the row that the field names. That derived table now is
`b<n>` in place of `t<n>` where the two would meet; other SQL text is as before.
`compile_query` had refused such SQL with PIE-R1004 `COMPILED_ALIASES`, also where no
captured field stood in the `select` and the SQL was right, and now takes it. If you
kept SQL that `emit-sql` printed for such a query, print it again.
