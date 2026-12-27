### Precision of a rounded quotient or average

The [language reference](../language.md#one-rounding) now explains how
`round` counts digits when it rounds an exact fraction once. With
`amount: Decimal(12, 2)`, both `round(amount / 3, 2)` and
`round(avg(amount), 2)` keep 10 integer digits and two decimal places.

A staged average now keeps those digits beside a rounded value, a median
or a quantile. With `a: Decimal(6, 2)`,
`round(total(avg(a)) * round(max(a), 2), 2)` gives `Decimal(11, 2)`.
A SQLite project also counts the written digits of a signed integer literal.
With the same field, `round(avg(a) * coalesce(max(a), -999999), 2)` gives
`Decimal(13, 2)`. An integer read by name still counts 19 digits.
