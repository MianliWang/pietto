### `add_months` fails where its result is no Pietto date

`add_months(d, n)` now fails its statement where the result is before
1000-01-01 or after 9999-12-31. `add_months(d, 1)` of 9999-12-15 gave
10000-01-15 on PostgreSQL and in DuckDB, which is no Pietto `Date`, and NULL in
MySQL's own SQL, so that a filter such as `where add_months(due, 1) > limit_on`
kept the row on one database and dropped it on the other. `execute()` reports it
on `postgres_rows`, `postgres_adbc`, `mysql_rows` and `duckdb_arrow` as
`PIE-R3003` with the new `detail` `date_out_of_range`
([errors](../execution.md#errors)).

Keep such rows from the call. Where `add_months` stands in `select`, a `where` of
the same relation or an earlier one does that. Where it stands in a `where`, or a
later `where` or `on` reads the shifted column, put the test around the comparison,
since a second condition is not always tested first: an `any` or `in` in the same
`where` comes last on every target, and MySQL can test a later table's condition
before an earlier one's. A row beyond a `limit` can reach the call too, and does on
DuckDB where the query sorts: put `order by` and `limit` in an earlier table than
the shift. Over a DuckDB source, read `invoices` below through a table: both queries
are refused where they read such a source themselves and have no `let`
(PIE-B1003). The language page
says [which forms hold](../language.md#dates-out-of-range).

```pietto
shape Invoice:
    id: Int
    due: Date
    limit_on: Date

source invoices: Invoice = postgres.table("invoices")

query late:
    from invoices
    where (add_months(due, 1) < limit_on) if year(due) < 9999 else False
    select id

query reminders:
    from invoices
    where year(due) < 9999
    select id, again = add_months(due, 1)
```

The SQL holds the check, in a single file, in a project and in either parameter
policy. Every result inside the range is the same as before, NULL for a NULL
argument included. PostgreSQL and MySQL write a table's columns into each read of
them, so the check reads its date once: a chain of tables or `let`s that each
shift the date before grows by one check a step, in its SQL and in its time. On
1,000,000 rows PostgreSQL takes about as long as before and MySQL about twice as
long. Each call adds 0.6 to 1.6 microseconds a row on MySQL: 40 tables that each
shift the date before take 4 to 7 s for 100,000 rows there, where they took 0.5 s.

On both a call counts as about 30 expression nodes toward the
[limit of 100,000](../language.md#statements-too-large-for-the-server), where it
counted as 2. Only a value that each step's SQL reads more than once comes near it.
With each `let` reading the one before, `let next = add_months(last, 1) if n > 0
else last` is refused from the 12th on, not from the 14th, and `let next =
month(add_months(due, last))` from the 6th on on MySQL, whose check reads the months
five times, and from the 8th on on PostgreSQL, whose check reads them three times;
28 compiled before. In a single file a chain of 191 `let`s that each shift the
date before now exceeds MySQL's thread stack (error 1436), and one of 400 tables
PostgreSQL's `max_stack_depth`.

`add_months` of a `Timestamp` still checks and emits no SQL.

| Surface | Before | Now |
| --- | --- | --- |
| `add_months` past 9999-12-31, PostgreSQL and DuckDB | a later date | the statement fails, `date_out_of_range` |
| `add_months` past 9999-12-31, MySQL | NULL in SQL that you run yourself; on `mysql_rows` `PIE-R3999` with the `detail` `MYSQL_PROTOCOL_STATUS` | the statement fails with error 1690, `date_out_of_range` |
| `add_months` in a `select` with `order by` and `limit`, where only a row beyond the limit leaves the range | the rows | the statement fails on DuckDB, and can on PostgreSQL and MySQL |
| `add_months` before 1000-01-01, every target | an earlier date, and on MySQL as above before the year 0 | the statement fails, `date_out_of_range` |
| An `n` that is no 32-bit number, PostgreSQL and DuckDB | an unnamed conversion error, `failure.detail` `None` | `date_out_of_range` |
| `emit-sql` text of an `add_months`, PostgreSQL, MySQL and DuckDB | the sum alone | the sum with its check |
