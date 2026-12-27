### One text for a JOIN in single files and projects, on every target

Some queries compiled in a single file and not in a project, or on one target
and not on another, and the message named no reason. These forms now mean the
same in both modes and compile where the longer form did.

- **Bare names in `on` are keys.** A single file refused
  `sum(quantity)` with PIE-S2381 when the `on` of a JOIN wrote a key without its
  binding, as in `inner join customers on customer_id == customers.id`. A name
  that one input has is that input's field there, as in a project.
- **Bare names in `any(...)`.** `any(quantity > 5 for l in lineitem)` reads the
  field of `l` in a project too, where it was PIE-S2102. A name that two visible
  rows have stays PIE-S2102, and the message names both:
  `Ambiguous field in ANY predicate: price; write items.price or o.price`.
- **An output that is the field itself is no second meaning.** `select z` with
  `qualify z == 0.0` no longer gives PIE-S2102 in a single file.
- **A relation of aggregates without `group by` has one row.** A JOIN with it
  repeats nothing, whatever its `on`, so `sum(quantity)` beside
  `cross join totals` is admitted, and an order needs no key of it. A `full join`
  of two such relations can have two rows, so a sum of a third input beside it
  stays refused.
- **`cross join` beside a Timestamp or UUID field.** PostgreSQL and MySQL
  projects refused it with PIE-B1003 `field_meaning_not_admitted` and asked for
  `inner join x on True`. Both spellings now give the same rows.
- **Typed `values(...)` and `let` relations in a MySQL single file.**
  `check` and `emit-sql --dialect mysql` take them as they do for PostgreSQL,
  with the types and rows of a project's statement. PIE-B1000 refuses what MySQL
  does not take: a `Decimal` column of more than 30 decimal places, and two
  columns whose names differ only in case.
- **A `let` captures a relation that holds JOINs.** `capture o` beside
  `where i.order_id == o.id` compiles when `o` joins two tables, also where `id`
  is a value that `o` computes. It was PIE-S2369.
- **A `check` of a relation with an `asof` JOIN** may test an output in
  `ensure`. It was refused with PIE-S2336 for a condition that its `on` does not
  hold.

**Compatibility.** No query is newly refused. No emitted SQL of a query that
compiled before changes. A program that matches the text of PIE-S2102 needs
the new one.
