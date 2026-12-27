### Subtotals and totals in projects on PostgreSQL and MySQL

`rollup`, `cube`, `grouping sets`, `grouping` and `grouping_id` work in projects as in
[single files](../language.md#subtotals-and-totals): in `check`, `emit-sql`, `compile_query` and the routes that run its
statement, with the same rows on both servers, also for an empty input.

- PIE-S2390 and the warning PIE-S2393 follow a key that a row may total through the modules of the project. A `sum`
  that adds up rows of several sets again is PIE-S2333, and over a JOIN each set is asked by itself.
- A `schema_version = 1` project refuses the forms (PIE-S2319), and `save_recoverable` and `recover` refuse such a query
  (PIE-R1004 `recovery_group_key_not_admitted`).
- Several sets stand beside no as-of JOIN, `let` with `capture` or `any(...)` inside a value of the same query
  (PIE-S2103).

A window over groups keeps a selected group key as a column even when its `let` binds a
constant. This can change the SQL of a split query and lets an `order by` its output
name establish a unique order for `limit`. A subtotal that omits the key has None there,
including in sort expressions and window keys.

A window can order or partition by a Text expression that combines a constant
grouping flag with such a key, also in a MySQL single file. When a projection and a
window key share an aggregate, each `def` argument keeps its type and
nullability checks. A plain field alias in `median` or `quantile` keeps
its meaning in either order. An invalid inner argument is reported once,
and each unsupported aggregate argument in a computed key has its own location.
PIE-S2333 names the measure used in the window expression even when another
measure has the same formula.

A subtotal and its windows now reuse the same group key or aggregate through
an inline function. This preserves None on PostgreSQL and avoids a separate
SQL column for each identical argument. MySQL keeps constant Text keys such
as `"a"` and `"A"` distinct in a rollup even on a case-insensitive connection.
When a window argument cannot be displayed, PIE-S2333 abbreviates the call.
