### Bundles of DuckDB and SQLite queries

`export_bundle` takes a query that `compile_query` compiled for DuckDB or
SQLite, and `load_bundle` returns it. Until now only PostgreSQL and MySQL
queries had a bundle: the others were refused with `PIE-R1004`
`bundle_dialect_not_admitted`, and this word is gone.

The loaded query runs on `duckdb_arrow` or `sqlite_file` as the compiled one
does, with the same SQL and the same checks of your tables or your file. You
pass the tables or the file, the parameters and the limits to `execute()` as
before; the bundle holds none of them. To export or load a bundle needs no
PyArrow and opens no database.

The bundle holds the text of the query's modules and its contract, as for the
other targets, so give it only to those who may read them. A query of a package
root still has no bundle (`package_root_query_not_admitted`). `save`,
`save_recoverable`, `recover` and `relay_live` still take PostgreSQL and MySQL
queries only.
