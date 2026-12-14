### Computed window keys

Over an ungrouped input without JOINs, write a row expression directly in a
window's `partition by` or `order by`, as in
`row_number() window(order by score + 1 desc, id)`. Scalar `def` calls,
named windows and windows in QUALIFY follow the same rules as explicit
row `let` keys. Existing restrictions on window arguments, frame bounds,
query parameters and target SQL still apply.

A deeply nested arithmetic key can now reach the normal row-expression
limits. A key that previously stopped at `PIE-S2103` may instead reach
`PIE-S2006` during SQL generation or `PIE-R1004` when preparing a
compiled query for execution.
