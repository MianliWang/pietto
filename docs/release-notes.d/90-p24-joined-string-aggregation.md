### Preserve the delimiter and ordering of joined string aggregates

PostgreSQL, SQLite and multi-stage DuckDB projects can now emit `string_agg`
over supported JOINs. The SQL plan keeps the value, delimiter and each
ordering expression separate, including repeated keys and their directions.
SQLite and DuckDB still require a literal separator. MySQL and single-stage
DuckDB JOINs retain `PIE-B1003` and now report the target's aggregate
restriction when the plan has all its expression types.
