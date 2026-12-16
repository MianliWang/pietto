### Keep SQL null tests and labels distinct during import

The experimental `pietto-import` tool refuses postfix null tests that
could turn into column renames on PostgreSQL, DuckDB and SQLite.
It also distinguishes MySQL clock expressions such as `UTC_DATE` from
qualified column reads. Conversion checks keyword placement, PostgreSQL
numeric token boundaries and ambiguous whitespace. Offline inventory
still classifies syntax without certifying conversion.
