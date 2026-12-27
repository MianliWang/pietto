### One exact `Decimal` sum, and every `Int` sum, in PostgreSQL, MySQL and DuckDB projects

Projects sum `Decimal` values by one rule on the three targets. The `sum` of a
`Decimal(p, s)` has 19 digits more, but at most 38, or `p` where that is larger,
and is exact or fails the statement, on a declared route as PIE-R3003
`decimal_overflow`. The value is a field or computed, over a whole relation,
groups, JOIN rows whose fan-out is proved, earlier queries and windows.
Single files have this rule on PostgreSQL and MySQL. The `avg` of a
`Decimal` takes the same values.

MySQL no longer needs a unique key or a query of the whole source for it. It
sums values of at most 46 digits; a wider one is PIE-B1004
`decimal_sum_limit_exceeded`, whose suggestion now names what helps: round the
values in an earlier query, or declare the digits that they have. The detail
`decimal_aggregate_range_proof_missing` is gone. DuckDB adds the values above
zero and those below zero apart where the
digits, the bounds and the input limit do not show that a running total fits its
128 bits, so whether mixed signs fail no longer depends on the order of the
rows.

A MySQL project now emits `sum` of an `Int`, also a conditional one, wherever it
admits an aggregate: the check of the total no longer waits for a listed query
shape. It also emits the `sum` of a column that an earlier query or `let` block
computed from a header parameter.

A number may stand in the `Decimal` argument of a `sum`, an `avg`, a
`min` or a `max`: `sum(price * (1 - discount))` and `max(price * 2)` pass
`check`, and single files and projects emit them, in a window too:
`sum(price * 2) window(...)`.

A DuckDB contract may give the `domain` of a `Decimal` field a `min`, a `max` or
both, as decimal text such as `"0"`. The route checks each value against them
(PIE-R1002 `source_value_out_of_range`), and a wide field with bounds keeps
DuckDB's own, faster `sum`.

| Surface | Before | Now |
| --- | --- | --- |
| DuckDB project, `sum` of a `Decimal(p, s)` | `Decimal(38, s)` | `Decimal(p + 19, s)`, at most 38 digits |
| MySQL project, `sum` of a `Decimal(p, s)` | `Decimal(p + 22, s)` | `Decimal(p + 19, s)`, at most 38 digits or `p` |
| PostgreSQL project, `sum` of a `Decimal` of 20 digits or more | `Decimal(p + 19, s)`, `p` at most 46 | at most 38 digits or `p`, `p` at most 65 |
| The evidence of that sum's requirement | `target_checked_decimal_overflow` for every `p` | only where `p + 19` passes the type's digits |
| MySQL project, `sum` of an `Int` outside the listed shapes | BLOCKED PIE-B1004 | VERIFIED |
| `pietto-import`, the Arrow type that its report gives `SUM(amount)` of a `Decimal(p, s)` | `Decimal(38, s)` | `Decimal(p + 19, s)`, at most 38 digits |
| `sum(price * (1 - discount))` and `max(price * 2)` of `Decimal` fields | PIE-S2315 | accepted |
| Single file, `sum(price * 2) window(...)` of a `Decimal` field | PIE-S2104 | accepted |
