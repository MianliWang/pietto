### Views and materialized views on PostgreSQL

- `postgres_rows` and `postgres_adbc` read the views that people have: with JOINs, groups,
  windows, `CASE`, `IN`, `coalesce`, casts, WITH queries, `UNION`, subqueries, `LIMIT` and
  the rest of ordinary SQL. Before, a view could use 26 functions, and one JOIN, `<` or `IS NOT NULL`
  refused it with `view_call_not_admitted` or `view_expression_not_admitted`.
- What a view calls decides now, by PostgreSQL's catalog and not by a list: each function,
  operator and type must be PostgreSQL's own and answer from the rows alone. A function of
  yours or of an extension, a volatile one such as `random()`, one that reads the server such as
  `current_setting()`, and `to_tsvector(body)` without a configuration are refused. The error names the
  view and the function and says what to do; `Failure.function` holds the function's name.
- A materialized view is read as a table, whatever its query calls. One that was never filled is
  `PIE-R3003` `source_view_rows_missing`, and one that is refreshed while the attempt opens
  `source_relation_conflict`, also below a view.
- A view with `LIMIT`, a window function, `string_agg` or the like may choose other rows for each
  scan. A statement that may scan it twice is refused with `view_read_twice_not_admitted`: one that names it
  twice, reads it in an `any`, an `in`, an `exists` or a `scalar`, or reads two views over it, and one that names a column which
  a view computes by a subquery with such a form. The error says what to do: read the view once, in a query of its own, and read
  that query twice, join it, or store its rows. `verify="data"` over such a view is refused where the catalog
  does not prove what the query relies on: its scan would test other rows than the query reads.
  A JOIN with such a view runs without parallel workers, so that each row of the other relation sees the
  same choice.
- `postgres_rows` and `postgres_adbc` keep the server's order of day and month (`DateStyle`), which a
  view's cast of a text to a date follows; before, they set it to `MDY`.
- A virtual generated column may compute with any function of PostgreSQL's own that answers from the
  row alone.
- The check takes larger views: 262,144 values in a stored query for 32,768, nested 256 deep for 64.
- No SQL changes. See [PostgreSQL views](../execution.md#postgresql-views).
