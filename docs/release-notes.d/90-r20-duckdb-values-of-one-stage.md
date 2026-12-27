### DuckDB: the sign of a zero, the type of a `nullif` and the smallest `Int`

- A query with `position = row_number() window(...)` and `qualify position <= 1` that
  shows a `Float` and another column returned `0.0` for a `-0.0` on `duckdb_arrow`,
  because DuckDB 2.0.1 takes such rows by an aggregate that loses the sign. The SQL
  now keeps the sign, as PostgreSQL does.
- `nullif(0, price)` with a `Decimal` `price` compiled and then failed on `duckdb_arrow`
  with PIE-R3005, because DuckDB gave it the type of the `0`. It has the type of
  [its result](../language.md#decimal-results) now. One stage cannot write that, so
  beside a `count_distinct` of several fields it is refused (PIE-B1003
  `aggregate_not_admitted`), as `coalesce` of two `Decimal` types is there. A query over
  the grouped one is refused too: [count distinct
  rows](../language.md#aggregates-and-grouping) instead.
- A query on DuckDB that needs stages, such as one over another query, takes the literal
  `-9223372036854775808`, as one stage does. It was refused with PIE-B1003
  (`select_expression_not_admitted`, or `filter_predicate_not_admitted` in a `where`).
