### Invalid PostgreSQL numeric modifiers

For a PostgreSQL `numeric` column, `pietto contract draft` now leaves out
the field and reports `source_column_unrepresentable` if the snapshot's
`typmod` contains reserved bits, an invalid precision or an invalid scale.
`pietto contract check` reports `source_column_type_mismatch` for an
existing field. A modifier of `-1` still means unconstrained `numeric`,
and a valid negative scale still accepts a `Decimal(p, s)` you declare.
