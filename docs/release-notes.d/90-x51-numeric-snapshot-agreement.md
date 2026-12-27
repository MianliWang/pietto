### Conflicting PostgreSQL numeric facts in a snapshot

`pietto import dbt` now refuses to substitute an enforced model's query
when a PostgreSQL snapshot shows `numeric(14,2)` but its `typmod` says
`numeric(14,3)`. The distinction matters for a value such as `0.004`,
which the first type rounds to zero.

Conflicting type identity, precision or scale also leaves the field out of
`pietto contract draft` and gives `source_column_type_mismatch` in
`pietto contract check`. A second input with consistent facts gives
`draft_input_mismatch` in either order. A display of just `numeric`
still lets a valid modifier supply the digits.
