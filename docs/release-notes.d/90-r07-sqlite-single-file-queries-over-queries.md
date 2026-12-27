### Queries over queries, `any`, `like`, windows and `qualify` in SQLite single files

In `pietto emit-sql FILE --dialect sqlite` a table or query can now read any
other of its file, alone or in a JOIN, and a relation let or `values(...)` body of its own.
It takes the windows of the other targets, `qualify`, `any(...)` and `like`:

```pietto
shape Customer:
    id: Int
    name: Text
    customer_key = unique(id)

shape Payment:
    id: Int
    customer: Int
    amount: Float
    payment_key = unique(id)

source customers: Customer = sqlite.table("customers")

source payments: Payment = sqlite.table("payments")

query latest:
    from payments
    select:
        customer
        amount
    qualify row_number() window(partition by customer order by id desc) == 1

query paying:
    from customers
    let last = latest
    inner join last on last.customer == customers.id
    where name like "A%" and any(p.customer == customers.id for p in payments)
    select:
        name
        amount = last.amount
```

- Each relation that a statement reads is one common table expression (CTE) in front of
  it, also one that groups, orders, limits or deduplicates. SQLite computes a CTE
  once with `AS MATERIALIZED`, by the
  [rules of project SQL](../spec/sqlite-project-v1.md#queries-over-tables-and-queries).
  A CTE holds only the outputs that the statement reads.
- `any(...)` and `not any(...)` are `EXISTS` tests, and `like` a `GLOB`, which tells
  upper from lower case. A checked operation repeats its operands, so an operand with an
  `any(...)` is a column of a first CTE, `__pietto_rows`, that each check reads. So is an
  `any(...)` over a table or query of the file beside a window, or in an aggregate by group,
  which SQLite would test without an index. Such a test runs for the rows of every group: a
  `having` that tests a group key alone belongs in the `where`.
- A statement that would read one table more than 65,534 times, SQLite's limit, is refused,
  in a file with PIE-B1000 and in a project with PIE-B1007
  `generated_structure_limit_exceeded`. SQLite reported `too many references` before.
- A check in the `on` of a JOIN no longer fails, in a file or a project, for a row that the
  joined relation leaves out by an `any(...)`.
- `len`, `substr` and `lpad` take a `Text` field. The premises of a
  single file now say that no `Text` value holds a NUL character
  ([premises](../language.md#sqlite-single-files)).
- `row_number`, `rank`, `dense_rank`, `percent_rank`, `cume_dist`, `ntile`, `lag`,
  `lead`, `first_value`, `last_value`, `nth_value`, and `count`, `min`, `max`, `sum` and
  `avg` over a window are written, also beside `group by`, and their NULL keys sort as on the
  other targets. An `Int` total past signed 64 bits ends the statement with
  `integer overflow`.
- `qualify` takes a selected window or one that is not selected.
- An `order by` takes a computed value, and a `group by` a computed `let`.
- A [data rule](../language.md#the-sql-of-data-rules) can use all of them. A
  `values(...)` body implies no rules, on any target.
- A MySQL single file writes a relation let too, as a CTE, and
  [`values(...)` rows](90-r05-one-text-for-files-and-projects.md).

Still refused with PIE-B1000 on SQLite: a `range` frame with an offset, `exclude`,
`ignore nulls`, `from last`, a moving frame of a `Float` total or an average,
`median`, `quantile`, the aggregates `first` and `last`, a `count_distinct` of several fields,
top-level constants and a `None` that stands alone
([SQLite single files](../language.md#sqlite-single-files)).

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql FILE --dialect sqlite`, a table or query that reads another | PIE-B1000 | emitted, one CTE for each |
| `emit-sql FILE`, a relation let, on SQLite and MySQL | PIE-S2345 | emitted, one CTE for each |
| `emit-sql FILE --dialect sqlite`, a `values(...)` body | PIE-S2347 | emitted |
| The same, `any(...)` over a relation, `like`, `len`, `substr` and `lpad` of a field | PIE-B1000 | emitted |
| The same, a window other than a `Float` total; `qualify` | PIE-B1000 | emitted, a total checked |
