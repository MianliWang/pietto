### MySQL project arithmetic uses native Decimal widths

Projects can combine signed integer fields, integer literals and typed
integer parameters with direct Decimal fields using `+`, `-` or `*`.
Decimal signs preserve the input precision and scale. Addition and
subtraction can also combine Decimal fields of different scales.

For `cash: Decimal(9, 2)`, `cash * 2` now reports `Decimal(29, 2)` in the
result schema, up from `Decimal(28, 2)`. The SQL stays the same. MySQL
assigns 20 digits to an integer cast to `SIGNED` and 19 to a `BIGINT`
column. A literal or parameter therefore gives `Decimal(23, 2)` for
`cash + n` and `Decimal(29, 2)` for `cash * n`. A `BIGINT` column gives
`Decimal(22, 2)` and `Decimal(28, 2)`. A result requiring more than
65 digits or 30 fractional digits is blocked with PIE-B1002.
