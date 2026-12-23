### JOINs, arithmetic and sums in SQLite single files

`pietto emit-sql FILE --dialect sqlite` now writes INNER, LEFT, RIGHT, FULL
and CROSS JOINs of `sqlite.table` sources, `Int` and `Float` arithmetic,
`sum`, filtered sums and the `avg` of a `Float`:

```pietto
shape Item:
    order_id: Int
    qty: Int
    price: Float

shape Order:
    id: Int
    region: Text
    order_key = unique(id)

source items: Item = sqlite.table("items")

source orders: Order = sqlite.table("orders")

query sales:
    from items
    let o = orders
    inner join o on o.id == items.order_id
    group by o.region
    select:
        region = o.region
        units = sum(items.qty)
        revenue = sum(items.qty * items.price)
```

A result that its type cannot hold fails the statement, as on PostgreSQL.
SQLite itself turns an `Int` result outside signed 64 bits into a `REAL`, and
its own `sum` of integers fails on a partial sum although the total fits. The
SQL tests each `+`, `-`, `*` and unary `-` of `Int` values, and adds the high
and the low 32 bits of a `sum` apart. So the result is exact, or the statement
ends with SQLite's `integer overflow`. A `Float` result past the finite range,
a product or quotient that rounds to zero and a division by zero end it with
`bad JSON path: 'Pietto Float overflow'`, `'Pietto Float underflow'` or
`'Pietto Float division by zero'`, as in
[project SQL](../spec/sqlite-project-v1.md#checked-float-results).

`x if test else y`, `and`, `or` and the lower bound of a range keep a check
from a row that does not need it. The parts of a `where` or an `on` have no
fixed order, so put a guard inside the part:
`where (1.0 / x > 0.5 if x != 0.0 else False)`.

Still refused with PIE-B1000: `/` of two `Int` values (write `Float(a) / b`),
`%`, arithmetic over an aggregate, windows, asof JOINs, a relation `any(...)`,
a table or query that reads another, more than 64 joined tables, and an
expression past SQLite's 1,000 levels, which a chain of about 320 checked
operations reaches, or past what its parser holds, which about 350 nested tests
reach. A FULL JOIN takes only equalities of `Int` fields, as on
the other targets ([SQLite single files](../language.md#sqlite-single-files)).

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql FILE --dialect sqlite`, a JOIN | PIE-B1000 `... has no JOIN yet` | emitted; each input is named by its binding |
| The same, `+`, `-` and `*` of two `Int` values; unary `-` and `abs` of an `Int` | PIE-B1000 | emitted, checked |
| The same, `+`, `-`, `*` and `/` with a `Float` | PIE-B1000 `... has no arithmetic yet` | emitted, checked |
| The same, `sum` and a filtered `sum`; `avg` of a `Float` | PIE-B1000 | emitted, checked |
| The reason of an operation that stays refused | `... has no arithmetic yet` | names its operands, such as `... has no Int / Int yet` |
| Every statement emitted before | as it was | unchanged |
