### MySQL projects can sum a Decimal field exactly

For a [whole-source sum](../language.md#aggregates-and-grouping), a project
can select `total = sum(amount)` alone when the source declares a unique
key on one non-null `Int` and `amount` is `Decimal(p, s)` with `p <= 43`
and `s <= min(p, 30)`. The key bounds every partial sum. It is trusted,
including when the source is a view.

MySQL emits native `SUM`. For example, `Decimal(12, 2)` yields a nullable
`Decimal(34, 2)`. The result is NULL for empty or all-NULL input.
`mysql_rows` checks the result's precision and scale before delivery.
Wider inputs, missing key evidence and other MySQL Decimal sum forms
keep `PIE-B1004`.
