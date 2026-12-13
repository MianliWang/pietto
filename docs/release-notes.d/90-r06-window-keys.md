### Computed window keys

Over an ungrouped input without JOINs, write a row expression directly in a
window's `partition by` or `order by`, as in
`row_number() window(order by score + 1 desc, id)`. Scalar `def` calls,
named windows and windows in QUALIFY follow the same rules as explicit
row `let` keys. Existing restrictions on window arguments, frame bounds,
query parameters and target SQL still apply.
