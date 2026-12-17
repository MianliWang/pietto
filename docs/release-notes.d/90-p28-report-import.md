### Review more SQL and dbt reports offline

The separate Linux importer preserves fixed-point columns for PostgreSQL,
MySQL and DuckDB. It can follow a chain of local PostgreSQL CTEs in one
compiled dbt model and convert selected MySQL integer joins and grouped
counts. A single whole-table MySQL decimal sum requires an explicit
`--assume-unique` key. Review the logical and physical column in the
proposal. The tool records the assumption without checking the data.
