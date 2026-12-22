### Refuse change statements that reach PostgreSQL's own tables

PostgreSQL searches its own `pg_catalog` before the schemas of the search
path. A [change block](../language.md#change-blocks) that created a table
`pg_settings` without a namespace went on to change the system view of that
name: `alter table pg_settings rename column name to title` renamed a column
of the view when a superuser ran it, and `update pg_settings` changed the
settings of any role's session, while the new table stayed as it was.

`emit-change --dialect postgres` now refuses a table name that starts with
`pg_` and has no namespace, with the new error kind `reserved_name` and exit
code 2. It also refuses names that PostgreSQL does not use today, such as
`pg_notes`. Write the namespace, as in `app.pg_notes`, or use another name.
The other databases keep their SQL.

A change block accepted `true` and `false` for `True` and `False`, though the
check for retired spellings names them. `check`, `fmt` and `emit-change` now
refuse them with `PIE-P1000`, as in a query.

The [language page](../language.md#change-blocks) lists the column and table
names that a database refuses itself, the size of a MySQL `Text` column and
the columns that a table can have.
