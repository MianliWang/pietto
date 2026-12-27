### Foreign keys across contract inputs

`pietto contract draft --module` now resolves foreign keys across all
`--from` files. For example, a SQLite reference to `Parts("ITEM CODE")`
finds the column `Item Code` of `parts` in another file, in either input
order. DuckDB and MySQL also match columns across files without regard to
ASCII letter case. MySQL uses the snapshot's `lower_case_table_names` for
schema and table names. PostgreSQL still matches catalog names exactly.

If several tables or columns match, the draft leaves the relationship out
and reports `relationship_unproven`. DuckDB still refuses two sources with
the same Arrow key. A query that joins the same columns keeps the declared
foreign key's column order.
