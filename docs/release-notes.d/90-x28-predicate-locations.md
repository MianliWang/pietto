### Predicate locations in project queries

`check --project` and `emit-sql --project` now report errors in each independent
`any(...)` or `not any(...)` test in a `where` before a JOIN or in a query
that needs a separate window stage. If two predicates use a non-Bool `let`
name, PIE-S2202 points to both uses. Previously, Pietto could report one
error at the declaration.
