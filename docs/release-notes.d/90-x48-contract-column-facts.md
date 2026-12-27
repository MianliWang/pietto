### PostgreSQL collation names and DuckDB fields across files

`pietto contract draft`, `pietto import convert` and `pietto import dbt`
now report `draft_input_mismatch` when PostgreSQL snapshots disagree on
the first name to declare for a text column or on which other names prove
its collation. A draft that took `en_US.utf8` from one snapshot could
fail a check against another that listed only `default`. A schema dump
still leaves the names for `default` to a snapshot of the same table.

On DuckDB these commands also reject inputs that disagree on whether a
column can have fields. For example, describing one column as `INTEGER`
and as `STRUCT(id BIGINT)` could make the order of the files decide
whether `contract draft --queries` proposed a relationship.
