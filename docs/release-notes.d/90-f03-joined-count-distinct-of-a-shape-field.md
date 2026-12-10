### `count_distinct` of several fields over JOIN rows, one of them a shape

`count_distinct(a, b, ...)` over JOIN rows in a project, where an argument
reads a field whose type is a shape, such as
`count_distinct(orders.status, customers.id)` where `status` is an `Order`,
is now refused at its first refused argument as a single file refuses it:
`PIE-S2314` for the shape, `PIE-S2104` for a field written twice,
`PIE-S2315` for an expression argument, or the error of a later argument
that names no field. `check`, `explain` and `emit-sql` of the project and
the compile API report it. `0.2.4` stopped there: `check --project` with an
internal error, while `explain --project`, `emit-sql --project` and the
compile API refused the project as unavailable.
