### A MySQL file compares integer columns and `Json` chains rightly

Several tests in a MySQL single file could give wrong rows without an error.

**A `Decimal` without places beside a number with some.** A `BIGINT UNSIGNED` column is
declared as a `Decimal(20, 0)`. MySQL rounds a number to look it up in an index of such a
column, 2.5 to 3, and can then drop the test:

```pietto
shape Order:
    id: Int
    boxes: Decimal(20, 0)
    weight: Decimal(21, 1)

source orders: Order = mysql.table("orders")

source crates: Order = mysql.table("crates")

query result:
    from orders
    left join crates on crates.boxes == orders.weight
    where orders.weight == 2.5
    select orders.id, crate = crates.id
```

With an index on `boxes` this returned the crates with 3 boxes. The JOIN now has the second
test that an `Int` beside a `Decimal` already had, that `boxes` is both `<=` and `>=` the
weight. A `min` or `max` without `group by` read such a column at the wrong end of a range
too: `max(boxes)` with `where 0 <= boxes <= 2.5` was `None`. It now reads `COALESCE(boxes)`,
as for an `Int`. This also covers a column declared as a bare `Decimal` and a
computed bound such as `-low` when `low` is `-3.5`. A range between two spellings
of one such number, as in `2.5 <= boxes <= 2.50`, keeps both bounds.

**Numbers of opposite signs in a list.** `boxes not in (-1, 2.5)` now keeps a row
with the largest BIGINT UNSIGNED. MySQL took its bits for those of `-1`.
The SQL compares the integer option as a DECIMAL. In the conformance
corpus this changes the negative option of `n not in (amount, -3)` (RG-EN66-1).

**A constant on each side of a comparison.** After two left joins to a table
that selects `hit = 1`, `where coalesce(b.hit, 0) != coalesce(s.hit, 0)` now
finds the rows where just one join found a match. The SQL keeps a table
separate where MySQL would take both sides of a WHERE or ON test for one.

**A chain of `Json` values.** `low <= value <= high` over three `Json` fields was one
`BETWEEN`, which MySQL does not support for JSON: it compared 10 with 9 and 11 as texts. It
is now two tests in SQL, as `low <= value and value <= high` was.

A project uses the storage types in its contract. MySQL and PostgreSQL projects
refuse a comparison of two `Json` values, including a chain (`PIE-B1003`).
See [how MySQL compares two types](../language.md#mysql-comparisons-of-two-types).
