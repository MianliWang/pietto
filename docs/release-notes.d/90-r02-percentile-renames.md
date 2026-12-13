### Percentiles accept a renamed field

A chain of row-level `let` bindings may give a field a shorter name for
`median` and `quantile`. For example, after `let w = orders.amount`,
`median(w)` reads the same column as `median(orders.amount)`. The direct
field's type and target requirements still apply. A computed value still
requires an upstream projection. The fraction in `quantile(w, 0.9)` must
still be a literal in the call.
