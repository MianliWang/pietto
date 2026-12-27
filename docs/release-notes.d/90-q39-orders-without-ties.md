### An order whose ties could change the result is refused

Rows that are equal in every key of an order come back in any order. So
`order by placed desc` with `limit 10` could keep other orders of the last day on each
run, and `row_number()` could number them in another way. Pietto now refuses such a
query, in single files, in projects and in every check mode, and says how to end the
order:

```text
error[PIE-S2389]: Rows that tie on `order by placed` can change which 10 rows `limit 10`
keeps: the order ends in no unique key of its rows; end it with `id`, keep the rows that
tie with `rank() <= 10`, or order by every selected column
```

The rule holds for `limit`, with and without `order by`, for `row_number`, `ntile`,
`lag`, `lead`, `first_value`, `last_value` and `nth_value`, for an aggregate over a
`rows` frame (all PIE-S2389), for `string_agg` (PIE-S2104) and for the relation let that
`collect` reads (PIE-S2804). An order is admitted where its keys lead to one row, by a
`unique(...)` key, the keys of a `group by` or a `select distinct`, also through JOINs
and other queries, or where the rows that tie agree on every value that the result reads
([Rows that tie in an order](../language.md#rows-that-tie-in-an-order)).

- **What to change.** Add the fields that the message names to the end of the order.
  A computed key such as `-total` names no row, so end that order with a key too. For a key
  that may be `None`, add `k is not None` to the query's `where`. A `limit`
  without `order by` needs an order, unless the relation has one row of aggregates or
  never more rows than the `limit`. Use `rank()` to keep every row that ties at the end.
  Over the SQLite sources of a project, two windows with ties need a key also where both
  name one `Text`, `Date` or `Timestamp` field, as SQLite sorts for each, but not
  `row_number`, `lag` and `rows unbounded preceding`, for which it sorts once.
- **What stays.** A final `order by` without `limit`, `rank`, `dense_rank`,
  `percent_rank`, `cume_dist`, the `range` and `groups` frames and a running extreme of an
  order key, as in `min(amount) window(order by amount rows unbounded preceding)` or
  `max(amount) window(order by amount rows 1 preceding)`, may
  have ties, as they give the same result for each order of the rows that tie. The SQL of
  each admitted query is unchanged.
- **Rules that a query relies on.** The keys by which these orders are admitted are
  rules of `emit-sql --kind check --name QUERY` and premises of `explain --lineage`,
  with the new role `total_order`, or `collect_order` for a `collect`. `execute()` tests
  them on each route as it tests the other rules, so `duckdb_arrow` and `sqlite_file` now
  refuse an input that repeats such a key (`PIE-R2007` `source_key_duplicate`).
- **Exports.** As the rows of a `limit` no longer depend on the database's choice, the
  model descriptions of `pietto export-dbt` and `pietto export-cube` no longer say that they do.
