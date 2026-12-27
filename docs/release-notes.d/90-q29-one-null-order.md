### `None` sorts last on every target, and `nulls first` puts it first

An order used to leave the place of `None` to the target, so one query could
give other rows on MySQL than on PostgreSQL, DuckDB and SQLite. Now `None`
sorts after every other value, ascending and descending, on every target, in
single files and projects. Write `nulls first` after a key to put it before
them:

```pietto
query payments:
    from orders
    select id, paid_at, amount
    order by paid_at desc nulls first, id
```

The rule and the words hold in a relation's `order by`, in a window's, and in
the `order by` of `string_agg`, `first` and `last`
([The place of `None` in an order](../language.md#the-place-of-none-in-an-order)).
`nulls last` is the default and may be written; `pietto fmt` removes it.

- **What changes for a query written before.** Only an order whose key may be
  `None`: ascending on MySQL and descending on PostgreSQL, DuckDB and SQLite.
  There `None` moves from the start of the order to its end, so a `limit`, a
  `row_number()`, a running total or a `lag` can take other rows. Write
  `nulls first` after the key to keep the old rows.
- **SQL.** PostgreSQL gets `k DESC NULLS LAST` and MySQL gets `k IS NULL, k ASC`
  for such a key. A key that is never `None`, by its type or because the query's
  own `where` tests `k is not None`, keeps the plain `k ASC` or `k DESC`. SQLite
  and DuckDB SQL writes `NULLS LAST` or
  `NULLS FIRST` after every key, as before.
- **Cost.** PostgreSQL and MySQL do not read an ordinary index in the order of
  `k DESC NULLS LAST` and `k IS NULL, k`. Over 200,000 rows a query of the
  first 10 rows took 21 ms instead of 0.1 ms on PostgreSQL 18.6 and 28 ms
  instead of 0.02 ms on MySQL 8.4.12. Declare the field without `| None` where
  the column holds no NULL, add `where k is not None` where you do not need the
  other rows, or write `nulls first`, which is the plain order for `desc` on
  PostgreSQL and for an ascending key on MySQL.
- **`first` and `last` accept a key that may be `None`.** The order still ends
  in a unique key that is never `None`, else it is PIE-S2104 as before.
- **A `range` frame with an offset accepts a key that may be `None`** in project
  SQL for PostgreSQL and DuckDB. MySQL refuses it as before.
- **MySQL single files compute the order of a grouped relation with a window in
  an outer SELECT.** MySQL 8.4.12 can return such groups in the order of the
  GROUP BY keys where a sort key is an expression, such as `k IS NULL`, and a
  LIMIT then keeps other groups.
- **`last(x, order by t, id)` is no longer `first(x, order by t desc, id desc)`
  for a `t` that may be `None`.** `last` reads the same order from its other end,
  so it takes a row whose `t` is `None`; `last(x, order by t nulls first, id)`
  takes the latest one. Both forms were refused for such a `t` before.
- **`pietto explain` does not show the place of `None`**, in text or JSON: its
  `order_by` entries give the direction only, as the
  [semantic metadata artifact](../spec/semantic-metadata-artifact-v1.md) states.
- **Recorded facts.** In the emission document the requirement
  `order_null_posture` and each order item say `last` or `first` in place of
  `target_defined`. `export-dbt` writes the same words in `order_by`. Recompile
  a saved bundle, and start a saved extraction job that orders by a key again:
  a job started by an earlier version is not continued.
- **The `pietto-import` review tool** writes `nulls first` where the SQL query
  puts the NULLs of a nullable key first, and accepts either placement on
  every key.
