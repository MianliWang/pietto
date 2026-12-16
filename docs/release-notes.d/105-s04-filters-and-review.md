### Review SQL filters and CTE usage before migration

The separate Rust tool `pietto-import` accepts signed integer comparisons,
column NULL tests and combinations of `AND` and `OR` on its four targets.
Project emission can still refuse a literal or a combination of clauses.
Each candidate's `review.json` now includes the source blocks, joins,
filters, grouping, projections and sort choices. Generate and review a
fresh proposal before applying it. This outline cannot certify equivalence.
