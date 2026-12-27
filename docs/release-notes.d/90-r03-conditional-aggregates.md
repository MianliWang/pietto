### A conditional inside every aggregate, also behind JOINs

`sum`, `avg`, `count`, `min`, `max` and `count_distinct` take
`VALUE if TEST else VALUE`, in single files and projects of every target. A
pivot, a share or a promotion total needed a query of its own for the
conditional before; now it is one query:

```pietto
query revenue_by_month:
    from lines
    let i = items
    inner join i on i.id == lines.item_id
    group by lines.month
    select:
        month = lines.month
        promotion = sum(lines.price * (1 - lines.discount) if i.kind like "PROMO%" else 0)
        share = sum(lines.price if i.kind like "PROMO%" else 0) * 100 / sum(lines.price)
        late = sum(1 if lines.received > lines.promised else 0)
        buyers = count_distinct(lines.buyer_id if lines.price > 100 else None)
```

`check` answered such a call with PIE-S2315. The value, the type and the
failures are those of the longer text, and `else None` leaves a row out. TEST is
any test that a conditional takes in a `select`, `any(...)` included, but for the
other relation reads of a project: `x in relation` (PIE-S2350), `exists relation`
(PIE-S2349) and `scalar relation.column` (PIE-S2348), whose messages name the longer
text. `having` and `order by` read the output, and an output can compute over such
aggregates. A project keeps each relationship with the aggregate that uses
it, including in expressions such as `sum(1 if Paid(orders) else 0) + count()`.
`having` may also hold the aggregate itself, in a project without an `any(...)`. See
[Aggregates and grouping](../language.md#conditionals-inside-aggregates).

- **Over JOIN rows** each value is judged as the argument of the plain aggregate
  is, and the test like a `where`. So `sum(1 if o.priority == "1-URGENT" else 0)`
  counts the lines of urgent orders, and `sum(o.total if l.flag == "R" else 0)`
  is refused where `sum(o.total)` is, with a message that names `o.total`.
- **No key where none is needed**: a query of a project whose aggregates are all
  `count_distinct`, `min`, `max` or counts of joined rows no longer asks what makes
  a row of an input unique (PIE-S2333), also over rows from VALUES.
- **Set operations** join a `Decimal` field and a computed `Decimal`, such as a sum
  or a product, and `Decimal` columns [of other sizes](../language.md#types-of-set-columns).
  `select distinct` takes a computed `Decimal` too.
- **An error inside the conditional**, such as an unknown function in TEST, is reported at
  its place, and no longer as an argument without a type (PIE-S2315).
- **`any(...)` beside a `let`**: a project takes both in one argument, and a single file
  takes a `let` name inside the `any(...)`.
- **SQLite projects** take `count`, `count_distinct`, `min` and `max` of a
  conditional of each type that they group by, dates included.
- A generator with `min`, `max`, `avg` or `count_distinct`, such as
  `max(o.day for o in group if o.paid)`, is still refused, and its message now
  names `max(day if paid else None)`.
- **An error beside a `let` with an `any(...)`**: a project that refuses another
  aggregate of the same query names that error; it said only that the relation is
  unavailable (PIE-S2333).
