### A sum over no rows is 0, not None

`sum(x)` is 0 where there is nothing to add: over no rows, and over rows whose values are all None. Its type is
never None. It was None before, unlike Python's `sum([])` and unlike `sum(1 for o in group if t)`.

```pietto
query big_orders:
    from orders
    where total > 1000
    select n = count(), s = sum(total), a = avg(total)
```

Where no order is above 1000 the row is `(0, 0.00, None)`. Before, it was `(0, None, None)`.

- The rule applies to queries, groups, conditional sums, measures and
  [subtotals](../language.md#subtotals-and-totals) on every target. A `sum` of an `Int`, a `Float`,
  a `Decimal` or a `Duration` gives the zero of its type.
- In a [window](../language.md#windows), an empty frame and a frame with only None values
  both give 0 for `sum(x)` and None for `avg(x)`. To tell an empty sum from values that add
  up to 0, check `count(x)` over the same window.
- `avg`, `min`, `max`, `median`, `quantile`, `first`, `last`, `string_agg` and the deviations stay None over no value.
- **Your results can change.** `having sum(x) <= 0` now keeps a group whose values are all None, and `order by`
  places such a sum as 0. `sum(x) is None` is never true, and `coalesce(sum(x), 5)` never gives 5: `check`
  warns of these two (PIE-S2403). To keep None, write `sum(x) if count(x) > 0 else None`;
  `pietto migrate --since 0.2.8 --list FILE` shows each place. With several alternatives, the editor
  keeps every fallback of `coalesce` in its original order. The quick fix changes
  only the first sum. Use [`migrate --since`](../language.md#keeping-an-older-meaning)
  to check sums in the fallbacks too.
  The warning also points to a sum tested in `ensure`, including after `group by`,
  and to a grouped or window sum tested in `qualify`, including by its output alias.
  Migration leaves a zero fallback such as `+0`, `Float(0)` or `seconds(0)` alone and recognizes a matching
  `count` even when its argument is spaced differently. For a chain of queries, migration
  checks the result of its last allowed rewrite before reporting that more are needed.
  For a `Decimal` sum on SQLite, including this migration, use a project with a
  [storage contract](../spec/sqlite-project-v1.md#decimal-values). A single file still refuses the sum.
- **A quotient by such a sum fails.** `sum(a) / sum(b)` and `sum(x) / count(x)` over no value were None and are 0 / 0
  now, a division by zero, which fails the statement on every target. Write
  `sum(a) / sum(b) if sum(b) != 0 else None`; `avg(x)` is None there, as before.
- A row that a `left join` does not find still has no sum: after `left join totals on ...`, `totals.s` can be None.
- The SQL gets a COALESCE only where a sum can have nothing to add. A `sum` of a value that is never None in a
  group of `group by` keeps the SQL of its call. PostgreSQL and MySQL can omit
  special handling for None when sorting by a sum, so an index or a top-N sort
  can serve the order. DuckDB and SQLite still write the position of None explicitly.
- `pietto import` follows: `COALESCE(SUM(x), 0)` of SQL becomes `sum(x)`, and a `SUM(x)` that can be NULL
  becomes `sum(x) if count(x) > 0 else None`. A `CASE` that tests `MAX(x) IS NULL`
  before `COALESCE(SUM(x), 0)` needs plain calls on the same column. Import
  refuses an ordering inside `MAX` or an ODBC function escape there.
- On DuckDB, a sum over a field converted to a narrower Decimal now returns the precision
  [specified for that field](../spec/duckdb-arrow-route-v1.md#decimal-sums). The Arrow reader could
  previously reject a correct amount with PIE-R3005.
- Compile a [saved bundle](../execution.md) again: one that an older release compiled is refused by its version.

[A sum over no rows](../language.md#a-sum-over-no-rows) has the rule.
