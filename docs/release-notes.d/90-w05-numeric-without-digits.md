### Read PostgreSQL's `numeric` columns without digits

A PostgreSQL project reads a column that is only `numeric`, or whose digits no `Decimal` has, such as
`numeric(100, 2)`. The shape says which digits the values have, and the SQL checks them:

```pietto
shape Payment:
    id: Int
    amount: Decimal(20, 4)
```

Before, no contract could state such a column (`source_column_unrepresentable`), and the way was a view with a cast,
which rounds 1.00005 and lets a NaN pass. Now a value that a query shows or computes with and that does not fit the field
fails the statement with PIE-R3003 `decimal_overflow`. The failure names the relation and the column.
A test beside an `Int` or a `Decimal`, a key and a count read the stored values, so an index can serve
them. The check for `sum`, `avg`, `min` and `max` applies to the group result.

`pietto contract draft` writes the storage for a field that you declare. A new shape (`--module`) leaves the column out and says
`numeric without digits: declare the field as Decimal(p, s) and draft again`.
The [emission rules](../project-package.md#numeric-without-digits) describe each use of the column.
