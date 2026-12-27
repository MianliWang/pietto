### Rounding and conditions with totals

A Decimal quotient inside `round(max(a) / max(b) * total(max(c)), 2)` keeps its
exact value until the final rounding. With 1.00, 12.00 and 0.06 the result is
0.01. The same rule applies when the total supplies the quotient.

A Decimal quotient or average now rounds once beside an integer factor such
as `total(n2) / n2`, where a model declares `n = count()` and `n2 = n`.
The fix also covers integer division in the model itself and integer
operands such as `coalesce(None, n)`, `sign(n)` and `n % 13`. These no
longer trigger a spurious PIE-S2115 warning.

The integer factor may also use an `Int` query parameter or a window
count, rank, row number or bucket number. With one group and one row,
`total(count()) / count() window()` is 1. Multiplying the fraction above
by this factor still gives 0.01 after rounding.

The same rule covers a grouped average next to a window, even without
a total. With one group of twelve non-null amounts that add up to 1.00,
`round(avg(amount) * 0.06 * count() window(), 2)` gives 0.01.
An average over a window still keeps its own rounding. A second fraction
in the product also makes the two fractions round separately. The result
type uses the original argument's digits, including a conditional with
an integer fallback such as `avg(amount if paid else 0)`.

In a MySQL file, when that product would exceed MySQL's precision,
Pietto can multiply in whole units. For two factors in hundredths it
divides by 10,000 times the non-null count. If the conversions or the
resulting fraction still exceed the limit, the file gets PIE-B1000.

In a MySQL project the [limits on repeated Decimal operands](../language.md#one-rounding)
still apply. If a grouped query uses a parameter `n` as a divisor,
write `let k = n` before `group by`, include `k` in the grouping keys
and divide by `k`.

The measure plan lists totals in the order that the query first reads
them. Reads through an output alias in `having` keep that alias, including
repeated reads. Group keys such as `orders.id` and `customers.id` keep
their paths when the short name alone would be ambiguous.

A condition can guard a calculation that reads a total. For example,
`2 / total(sum(x), by k) if sum(x) != 0 else None` gives None for a group
whose sum is zero. A division by zero in the selected arm still fails.
