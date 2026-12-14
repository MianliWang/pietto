### Independent ORDER BY errors in project queries

In a simple query with a known input and unique output names,
`select id, y = nosuch + 1` followed by `order by k` now reports
PIE-S2102 at both `nosuch` and `k` when both fields are missing.
Writing `order by y` reports only the original error at `nosuch`.
This extra check covers bare keys in explicit modules and leaves
computed keys, joins, filters, bindings, grouping and windows alone.
