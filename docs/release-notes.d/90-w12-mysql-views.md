### Views on MySQL

- `mysql_rows` can read views with JOINs, groups, `HAVING`, `DISTINCT`, windows, `CASE`,
  `IN`, `coalesce`, casts, `WITH`, `UNION`, subqueries, `LIMIT` and functions of MySQL's own. Before, a
  view could select columns, compare and add; a JOIN, a `count(*)` or a `LIKE` ended the attempt.
- A view that calls a function of yours, `rand()`, or one that reads the server such as `version()` is
  refused with `view_call_not_admitted`. The error names the view and the function and says what to do;
  `Failure.function` holds the function's name. A form that the route does not read, such as `WITH ROLLUP`, is
  `view_expression_not_admitted`, and the text names it; before, the detail was a word such as `internal_view_syntax`.
- A view can still test `current_user()` in a condition. Returning the account as a column
  gives `view_call_not_admitted`, even if the query leaves that column out.
- A view with a `CASE` or a `coalesce` was refused whatever the query read. Now
  `view_computed_column_not_admitted` applies when a query reads such a column on the side of an outer
  JOIN that may have no row, where MySQL can compute it for the missing row. A constant column counts too: `1 AS found`
  or `DATE '2024-01-01' AS day` in a view could give a query with a `left join` wrong rows.
- A view with `LIMIT`, a window function or `group_concat` may choose other rows for each read, as may one that
  groups by a text under a collation that takes `a` and `A` for one. A statement that reads it twice is refused with
  `view_read_twice_not_admitted`: read it once, in a query of its own with a `limit` or `select distinct`.
- Views made by the `mysql` client and by drivers are read as they are: the session that made the
  view can use any `utf8mb4_` collation. The route refuses expressions that can give another
  answer under the reader’s collation, including a comparison of `dayname(d)` with `'MONDAY'`.
  This also covers adjacent month and weekday names, mismatched date separators and trailing
  spaces after case conversion. A comparison that relies on English names requires
  `lc_time_names = 'en_US'`. Give the text an explicit `COLLATE` in the view to fix its collation.
- MySQL 8.4 gives wrong rows for some statements over a view, such as a filter `name == "a"` over a view that groups by
  a name under the default collation. For each affected view the route disables the optimizer
  strategies that gave wrong rows in its session. SQL run outside the route has no such protection.
- A MySQL view proves no key. Only plain projections can prove a column never holds NULL.
  A snapshot has no view definition, so a draft now allows `None` for view columns.
- A distinct count over a column computed by a subquery, or subquery tests over a view
  with a subquery in a LEFT JOIN condition, can give wrong answers. MySQL can also miss
  a NULL in a view's `UNION DISTINCT` under `IN` or `OR`. See the
  [refusals and switches](../execution.md#mysql-view-switches).
- A view made under the collation `utf8mb4_0900_bin` with a `CAST(n AS CHAR)` is refused with
  `view_lexical_context_mismatch`: MySQL's catalog names that collation for the column and reads it with another, so a
  `select distinct` over it took `a` and `A` for one. Create or replace the view after `SET NAMES utf8mb4`.
- The SQL emitted for the query stays the same. See [MySQL views](../execution.md#mysql-views).
