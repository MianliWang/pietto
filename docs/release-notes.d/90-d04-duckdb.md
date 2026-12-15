### DuckDB Arrow supports more predicates, expressions, aggregates and joins

- DuckDB Arrow projects can use `select distinct`, `count_distinct` of one
  or more direct fields, same-type field comparisons, Boolean tests,
  inclusive ranges and value lists. A multi-field count skips a row when
  any argument is NULL. A distinct result can order by selected fields.
- DuckDB also emits one level of [scalar expressions](../spec/duckdb-arrow-route-v1.md#scalar-expressions)
  over fields or group keys, including date and time extraction, text
  operations, NULL handling, conditionals and integer conversions. Boolean
  calls can filter source rows. Refusal hints for relations, projections,
  aggregates and field types reflect these additions.
- DuckDB now proves integer signs, division and remainder from input ranges
  and widens exact Decimal operands before addition, subtraction or
  multiplication. Decimal results must fit 38 digits. `avg(Int)` casts
  inputs to `DOUBLE`. Float sums, averages, variance and standard deviation
  reject non-finite results with `DUCKDB_FLOAT_OVERFLOW`.
- DuckDB supports `right`, `full` and `cross` JOINs, plus both backward
  `asof` forms. The latest-row test keeps all latest ties when the
  declared key is unchecked. Outer joins preserve unmatched rows.
- `Bytes` and `Json` can be read directly and tested for NULL. Binary
  equality compares octets. JSON keeps its validated text, so `null`
  remains distinct from SQL NULL. `matches` uses DuckDB's regular
  expression syntax and character classes.
