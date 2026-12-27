### SQLite projects run backward asof JOINs

`asof left join` and `asof inner join` were PIE-B1003 on SQLite projects
(`query_shape_not_admitted` and `join_condition_not_admitted`). They are now
admitted in `emit-sql` and through the `sqlite_file` route, over sources, tables
and queries, among other JOINs, and below a later query.
The rule is the one of every target: each tied latest row is kept, and a `None`
key or time matches nothing.

The [SQL](../spec/sqlite-project-v1.md#sql) finds the latest time of each key and
time with one window over both inputs, and then the joined rows of that time. At
26,244 × 20,666 rows it takes 0.2 s, with and without indexes and `ANALYZE`; the page
names two states of the joined table that take longer. At
1,000,000 × 1,000,000 it takes 14 to 19 s. The time also grows with the width of the
[joined fields](../language.md#backward-asof-join) that the query reads.

An asof JOIN relies on the (key, time) `unique(...)` of its joined source, so
`sqlite_file` checks that key, and an input that repeats one is refused with
`PIE-R2007` `source_key_duplicate`.

Still refused: a `UUID` key (PIE-B1003 `join_condition_not_admitted`). No SQL that
was emitted before changes. For a single file see
[its own note](90-q47-sqlite-single-file-asof-joins.md).
