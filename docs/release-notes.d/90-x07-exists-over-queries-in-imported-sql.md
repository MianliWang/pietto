### `pietto import` converts an `EXISTS` over a derived table or a CTE

- `EXISTS (SELECT 1 FROM (SELECT ...) y WHERE y.x = t.a)`, `NOT EXISTS`, and the
  same over a CTE, become `any(...)` over a `table` of the module.
- An `EXISTS` can stand in a statement that has a derived table, a CTE, an `IN` or
  a scalar subquery anywhere else. The compiler takes no `any(...)` in a query with
  a `let` block, so the module of such a statement has a `table` above the query
  for each block.
- An `EXISTS` beside a CTE or subquery that reads a parameter such as `$1` is
  refused with `PIE-M1002` and that reason, and so is a scalar subquery in the
  `WHERE` of the `EXISTS` itself: read it as a column of the derived table.

### `pietto import` refuses a key that MySQL reads as another output

- `SELECT id, rank() OVER (ORDER BY v) AS r, u AS v FROM (SELECT id, b AS v, a AS u
  FROM app.t1) x` ranks by `u` on MySQL: it reads a key as the label of an output
  that shows a column of a derived table, CTE or view which the server merges. It
  also takes an expression such as `a + 1` for the first output that has the same
  text, over whatever column. The importer refuses such a key of a window, of
  `GROUP BY` and of `ORDER BY`, where another output has the label or the text, with
  `PIE-M1002` `sql_construct_not_admitted`.
  [The page](../import.md#keys-that-mysql-reads-as-outputs) says how to write it. No
  other server is affected.
- A label in `EXISTS (SELECT x.u AS v ...)` can rename `x.u` for an outer key.
  On MySQL the importer refuses this when a merged derived table or CTE passes
  the column through directly. A computed column or a query kept separate by
  `DISTINCT` keeps its name. A label inside a further subquery in that projection
  can also change a rank. If it cannot be ruled out, write `SELECT 1`.
- For a column of a contract relation, a label that would affect a key if the
  relation were a view requires `base_table`. This includes labels on columns
  inside expressions passed through merged queries.
- Two keys that differ only in a constant text, as `CASE WHEN s LIKE 'A%' THEN 1
  ELSE 0 END` and the same with `'a%'`, are one key to MySQL where the collation of
  the connection holds the texts equal, as its default does. The certificates of
  such keys, of such a key and an output, of two outputs of a `DISTINCT` and of two
  such values in a `WHERE` have the premise `text_collation`. This covers deep
  expressions, Boolean conditions, either side of a single-item `IN` and
  equalities on the same column, including those inside `OR`.
- Independent branches of a set operation no longer interfere when they reuse
  a table name. Removing a redundant `OR` branch when a join moves to `ON`
  leaves no comparison from that branch in the certificate.

### `pietto import` names the time zone that a MySQL `TIMESTAMP` rests on

Each read of a `TIMESTAMP` column has the premise `session_time_zone` in
`review.json`. MySQL shows, sorts and groups such a column in the time zone of the
session that runs the original, and Pietto's SQL in UTC.
