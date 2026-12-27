### Index a `DATETIME` of any precision

A MySQL project that filters, joins, orders or groups by a `DATETIME`, `DATETIME(3)` or any other
column of fewer than six decimal places of the seconds, or takes its `min`, `max` or `count_distinct`,
uses the column's index, as it does for a `DATETIME(6)`:

```pietto
query orders_between(start: Timestamp, stop: Timestamp):
    from orders
    where start <= created < stop
    select id, created
    order by created desc, id desc
    limit 20
```

MySQL rounds the other side of an equality to the type of the column to look it up: with an index on
`created DATETIME`, `created = TIMESTAMP '2024-01-01 00:00:00.500000'` gives the row of `00:00:01`. So
the SQL writes `created == at` as `created IN (at, NULL)`, a range as two comparisons, and an equality
of two columns of different precision with a second test in `DATETIME(6)`. The rows are those of
PostgreSQL, whose SQL does not change with the precision. No index serves `same_value`, `!=` with a
time that the column may not hold, or `in` over the column of another relation.
[Emission rules](../project-package.md#mysql-times-of-fewer-places) lists the forms.

`save_recoverable` refuses a MySQL query that returns such a column, with PIE-R1004
`refinement_sql_not_admitted`; `execute()`, `save()` and `relay_live()` take it.
