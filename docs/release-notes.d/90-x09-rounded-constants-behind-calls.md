### `round` warns of a rounded constant behind a call, a name or a field

After `let k = 2.0 / 3` a `round` reads `k` as the exact quotient, as in
`round(k * price, 3)`. Where a call, a conditional, a `def`, a second `let` name or a
field of another table or query hands the constant on, its value is `0.666666666667`,
with the 12 decimal places of its type. A `round` of that rounds twice, and from about
a thousand million on the third decimal place can be wrong. PIE-S2115 warns of it, as
it does for a quotient of two fields:

```pietto
shape Sale:
    id: Int
    price: Decimal(12, 2)

source sales: Sale = postgres.table("sales")

query shares:
    from sales
    let k = 2.0 / 3
    let size = abs(k)
    select:
        id
        once = round(k * price, 3)
        twice = round(size * price, 3)
```

`twice` has the warning and `once` has none. Write the `round` around the constant
itself, such as `abs(round(k * price, 3))`.

The warning now also covers these places, for a quotient of two fields as well:

- the body of a `def` where `max(a, b)`, `min(a, b)`, `Decimal(...)`, a top-level constant or
  a call of another `def` stands between the quotient and the `round`. PIE-S2106 warns there
  in the same way of a `/` of two `Int` values, such as `n / DAYS` with `DAYS: Int = 7`;
- in a project, a field of a set operation whose first operand holds no quotient, and the
  default of a `lag` or a `lead`;
- a value beside a `Decimal` that declares no digits, where the `round` keeps fewer than 12
  decimal places.

A message that repeats a calculation keeps the `let` names in it: it says
`write Float(abs(k)) * weight`, not the digits of `k`, and the editor offers that text.
