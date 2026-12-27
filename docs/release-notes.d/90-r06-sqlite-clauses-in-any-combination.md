### SQLite projects take the clauses of a query in any combination

A SQLite project knew a fixed list of query shapes and refused every other one
with PIE-B1003 `query_shape_not_admitted`, although each of its clauses was
admitted alone. The list is gone. A query can now hold `let`, JOINs, `where`,
`group by`, `having`, windows, `qualify`, `distinct`, `order by` and `limit` in
every combination that `check` accepts, and the SQL has a `WITH` relation where
one SELECT cannot hold two of them. Among the new ones is
`select distinct` of computed values, aggregates and windows:

```pietto
query busy_days:
    from visits
    let day = date_of(seen)
    group by day, room
    select distinct day, visits = count()
    order by visits desc, day
    limit 10
```

Two rules of the types are wider too:

- `Date` and `Timestamp` values stand where the other values do: under
  `distinct`, in `count_distinct`, in a conditional, `coalesce`, `nullif` and
  `same_value`, and in `lag`, `lead`, `first_value`, `last_value`, `nth_value`
  and a window `min` or `max`. They compare by their fixed-width text with
  `COLLATE BINARY`.
- PIE-B1003 `field_type_not_admitted` is for the fields that the query reads. A
  shape that declares a `Json` column or a `Decimal` of more than 18 digits no
  longer refuses the queries that leave it alone, also where they read it through
  another query. Its
  [contract entry](../spec/sqlite-project-v1.md#emission-contract-values) still
  describes the field.

A window over groups now stands beside outputs that compute over aggregates and an
`order by` that reads them, such as `v = sum(price) / count(price)` with
`order by v`. A `having`, an `order by`, a window and an expression can read a `first`
or a `last` too, as in `coalesce(first(price, order by id), 0.0)`. Before, a query with one
had no `having`.

Five kinds of statements that were emitted before have other SQL now. Their rows are
the same:

- SQLite writes a computed value of a relation, with its check, into each place that
  reads it. So `sum(v)` beside `sum(v * tax)` over a query with
  `v = price * (1.0 - discount)` computed `v` many times for each row. Where the
  aggregates or the `distinct` of a query read each checked value of a relation of at
  most six tables for every row, and repeat one that often, the SQL now has
  `AS MATERIALIZED`, in projects and in single files. SQLite then computes the value once for each row: measured
  statements over 600,000 rows take between 0.3 and 0.9 times as long. A value that a
  test guards, as in `sum(v if units > 0 else None)` for `v = cost / units`, keeps its
  SQL, since a relation computed once would fail on the row that the test leaves out.
- An aggregate that reads an `any(...)` over a query from the relation below it, as in
  `sum(1 for r in group if r.known)`, also reads that relation `AS MATERIALIZED`, in
  projects and in single files. SQLite built no index for the test there and read the
  whole query for each row. After a `where` or a JOIN, the rows that the `group by` reads
  have a `WITH` relation of their own for it. The test still has no index where the
  aggregates guard a checked value of that relation, or a `limit` or a `having` could
  leave out a row with one. SQLite now computes the relation for the rows of every group,
  so a test of a group key alone is faster in the `where` than in the `having`.
- In both modes a `having` such as `a == 2 and 100 / b > 3` over `group by a, b` can
  discard the other groups before dividing, even when `a` is absent from the outputs.
  The SQL uses `BETWEEN 2 AND 2` for the early test so the equality still guards the
  division. [Filter before grouping](../language.md#conditions-on-groups) if another
  test reads a key computed with a check. SQLite can run an `any(...)` in a total
  again for each read of that total in a test.
- An `any(...)` over a query beside a window of the same SELECT has a `WITH` relation
  of its own in projects, for the same reason.
- A `let` that only names a field, as in `let word = note` with `where word is not None`,
  no longer makes a `WITH` relation in projects.
- A RIGHT or FULL JOIN whose rows without a match a later test leaves out is
  `INNER JOIN` now, in projects and in single files: after `from orders right join
  customers on customers.id == orders.cust`, both `where orders.id > 0` and `inner
  join items on items.id == orders.item` do so. SQLite builds no index for the
  outer ones, and saw this itself for a `where` alone. Without an index on
  `customers.id` it read all customers for each order with the second JOIN.

Queries with windows over each other whose expressions nest more than 980 levels
together are now refused with PIE-B1007 `generated_structure_limit_exceeded` in
projects. SQLite refuses most of that SQL with `Expression tree is too large`. The
count is an estimate: a few chains that SQLite could still run are refused too, also
long ones of simple queries, and a few that SQLite refuses still pass.

The suggestions of `query_shape_not_admitted`, `window_not_admitted`,
`aggregate_not_admitted` and `field_type_not_admitted` name the wider rules.
