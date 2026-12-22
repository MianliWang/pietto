### Refuse the EXCLUDE TIES frames that PostgreSQL misreads

PostgreSQL 18.6 reads `first_value`, `last_value` and `nth_value` with
`exclude ties` as if the current row were in the frame. Over a `rows` frame
that leaves it out, such as `rows between 1 following and unbounded following
exclude ties`, a query passed `check`, emitted SQL and returned NULL or the
value of a wrong row, or failed with SQLSTATE XX000.

PostgreSQL SQL is now refused for the frames where that can happen: PIE-B1000
in a single file, and PIE-B1003 in a project with a detail such as
`window_first_value_exclude_ties_approved_non_support_on_postgres`. Write
`exclude group` instead, which keeps the same rows over such a frame. The
[language page](../language.md#windows) lists the frames.

Other frames and exclusions, aggregates over the same frame, and DuckDB keep
their SQL. `check` still accepts the query.
