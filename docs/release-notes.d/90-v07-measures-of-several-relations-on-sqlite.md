### Measures of several relations in one query on SQLite

SQLite projects and single files take the queries of
[Measures of several relations in one query](../language.md#measures-of-several-relations-in-one-query)
as PostgreSQL does, and the `sqlite_file` route runs those of a project. Each stored row counts once in its group, and
a statement relies on the same keys, which the route checks.

A single file for SQLite reads no `Decimal`, as before.
[Measures of several relations](../spec/sqlite-project-v1.md#measures-of-several-relations) has the SQL and the limits.
