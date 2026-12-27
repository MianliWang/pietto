### Windows and conditions on groups that compute, in one query

A window over computed values, a value computed from a window, and a `having`
that computes each needed a second or third query. They are one query now, in
single files and projects, on every target that has the window or the function:

```pietto
shape Order:
    id: Int
    shop: Text
    placed: Date
    amount: Int
    order_key = unique(id)

source orders: Order = postgres.table("orders")

query yearly:
    from orders
    let placed_year = year(placed)
    group by shop, placed_year
    select:
        shop
        placed_year
        total = sum(amount)
        change = sum(amount) - lag(sum(amount)) window(partition by shop order by placed_year)
        place = rank() window(partition by placed_year order by sum(amount) desc)
    having total > 2 * max(amount)
    qualify place <= 3
```

- **A window reads computed values.** The value of `lag`, `lead`,
  `first_value`, `last_value` and `nth_value`, the argument of an aggregate
  window in a project, and the partition and order keys of a window over a JOIN
  take an expression, a `let` name or a `def` call. They were PIE-S2104, PIE-S2103
  or PIE-S2397. A `min` or `max` window also takes a `let` that only renames a
  field (it was PIE-S2104).
- **A window over groups reads computed keys.** A `let` that is a GROUP BY key
  is a key and a value of a window (it was PIE-S2103 or PIE-S2102), and so is an
  expression over keys. Aggregates can stand in the window as calls, selected or not.
- **A window stands inside a larger value** of `select:` and of a condition of
  `qualify`, as in `amount - lag(amount) window(order by id)`; it was PIE-P1000.
  An aggregate inside a window or beside one in `qualify` can be a call too.
- **`having` computes**: arithmetic, `in`, `is None`, `not`, conditionals, casts and
  calls over keys, aggregates and selected outputs. It was PIE-S2327, PIE-S2326 for
  a computed key, or PIE-S2308 for an aggregate that is not selected.
- **`range` frames with an offset in single files**, as in
  `sum(amount) window(order by day range 6 preceding)`: PostgreSQL and MySQL SQL of a file
  refused them with PIE-B1000. As in a project the frame needs one `Int` key, which
  on MySQL is never None.
- **One rule over a JOIN.** A project refused (PIE-S2102) a window that read a
  selected `let` key by its own name, and a file one that read it by another output
  name. Both take both.
- **`qualify` in a project reads every output**, a computed one and a computed key
  included; those were PIE-S2332. In a single file the `qualify` and the `order by` of
  such a query may read a computed `group by` key too, or an output over one; those
  were PIE-B1000.

Pietto writes such a query in stages, as the same queries written one below the
other, and says so in [Windows over computed values](../language.md#windows-over-computed-values)
and [Conditions on groups](../language.md#conditions-on-groups). A query that compiled
before keeps its SQL. `explain` of a single file lists each stage as a table whose
name starts with `$`.

A window call inside another window call or inside the argument of an aggregate
stays refused, and the message names the two queries to write. So does a
`where`, `let`, `on`, `having`, `group by` or `order by` with a window call.
