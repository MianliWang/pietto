### Verified project queries that `compile_query` refused

`compile_query` ended in PIE-R1004 with an `internal_` word for these queries, whose SQL
`emit-sql` had verified. It now compiles them:

- **A list of computed numbers, on PostgreSQL.** `unnest` takes a list whose field is a
  `sum(amount)` of a `Decimal`, also one over a window, and a list with a `percent_rank()` or
  `cume_dist()`:

  ```pietto
  shape Line:
      id: Int
      customer: Int
      amount: Decimal(12, 2)
      line_key = unique(id)

  source lines: Line = postgres.table("lines")

  query totals:
      from lines
      group by customer
      select customer, total = sum(amount)

  query held:
      let own:
          capture lines
          from totals
          where totals.customer == lines.customer
          select totals.customer, totals.total
          order by totals.customer
      from lines
      select id, list = collect own

  query result:
      from held
      let o = unnest(held.list)
      cross join o
      select held.id, o.total
  ```

- **Long conditions and sums, on PostgreSQL and MySQL.** A `where` or `where:` block of more
  than 255 conditions, a sum of more than 256 terms and other expressions of that many levels
  compile. `emit-sql` takes about 320 such conditions and refuses more with PIE-S2006.
- **Wide tables, on PostgreSQL and MySQL.** A query over a source that declares more than 512
  fields compiles, also one that selects two of them. So do JOINs of tables that have more
  together, a query with a step of more columns, and a `group by` with more than 509
  aggregates. The limits that `emit-sql` names stay, and so do the 64 columns of a result.
- **Tables with many unique keys, on PostgreSQL and MySQL.** A query compiles however many
  `unique(...)` fields its tables declare and however often it reads them. Before, a table of
  400 fields was refused from about 500 keys on, and a `union all` that reads one of 100
  fields five times from about 550.

`string_agg` of a literal or a top-level constant, such as `string_agg("x", ",", order by id)`,
is emitted for PostgreSQL. It ended in PIE-B1002 with an `internal_` word.
