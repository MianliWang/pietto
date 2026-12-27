### Rows that a MySQL project lost over a `union distinct`

On MySQL, a project's `union distinct` that another relation reads below `any(...)` could lose
rows without an error, `VERIFIED` and `COMPLETE`. In MySQL's stored table of its own UNION DISTINCT,
once that table is on disk, a semijoin takes different rows for one. With the default settings
that needs a set of more than 16 MiB; on a server whose memory for temporary tables other
sessions use up, or with `big_tables` on, three rows are enough.

Now such a set is a SELECT DISTINCT over the UNION ALL of its operands, which it was already where
a column may hold None. A `union distinct` that is the query itself keeps MySQL's own. The SQL of
these projects changes, and their rows only where some were lost. Over 200,000 to 400,000 rows a
side it took 0.9 to 1.5 times as long, and 2.5 times in one `any(...)` over few values.
[Set operations on MySQL](../language.md#mysql-union-distinct) has the form.
