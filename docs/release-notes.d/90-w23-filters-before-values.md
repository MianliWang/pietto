### A row that a filter leaves out fails no statement on PostgreSQL and DuckDB

- A `where` keeps a row from failing the statement also where a later query tests the value.
  With `(id, quantity)` rows `(1, 5)`, `(2, 0)`, `(3, 50)`, the result below is
  `(1, 20)`. In 0.2.8 PostgreSQL tested the cheaper condition first and reported
  `division by zero` on the second row.

  ```text
  query rates:
      from lines
      where abs(quantity) + abs(quantity) + abs(quantity) > 0
      select id, rate = 100 / quantity

  query high:
      from rates
      where rate > 3
      select id, rate
  ```

  DuckDB could also fail when a later filter used `any`, `in`, a scalar call or a
  comparison of different numeric types. MySQL has had this rule since `0.2.8`.
- The SQL of such a statement changes. On PostgreSQL the value stands in
  `CASE WHEN <the filter> THEN <value> END`, and an earlier query has one more column, `kept` or `__pietto_kept`; a
  query can end in `OFFSET 0` to test an `any` or `in` once before a later condition. On DuckDB the later filter
  stands in a stage before the value. When a JOIN reads the same table twice,
  each condition can move only to the input it reads. A comparison between
  the two rows stays at the JOIN, even if the inputs share a stored result.
- On PostgreSQL a file that groups a filtered JOIN by a calculated key
  uses the same guarded expression in `grouping` and `grouping_id` as
  in `group by`. PostgreSQL can now match the flags to their keys.
- When `having` tests a calculated output such as `v = 100 % id`, a
  single file also groups by the filter that protects the calculation
  if it reads an ungrouped column. Rows with different values of that
  column still belong to the same group when they pass the filter.
- A PostgreSQL outer JOIN can now tell a missing row of a set operation
  or `values` from a matching row with NULLs. The internal marker stays
  out of the result and cannot change which rows compare equal.
- On PostgreSQL every filter counts, also one of another table. [The
  page](../language.md#filtered-values-on-postgresql) lists the few that do not, such as one with a
  parameter, and those of [DuckDB](../language.md#filtered-values-on-duckdb).
