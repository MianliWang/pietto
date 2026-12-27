### Filter a union before reading a quotient on PostgreSQL

- Filtering a `union all` on `id` lets PostgreSQL exclude rows before it
  computes a different column such as `a / b`. This also works with
  `count()`, `count(v)`, `sum(v)` and `avg(v)`. A zero divisor still fails
  when the result needs that quotient.
- A test such as `(a / b) not in ()` can succeed without computing the
  quotient. A later use still gets the [guard](../language.md#filtered-values)
  of the intervening filters.
- PostgreSQL can join filtered rows before it groups or sorts by their quotient.
  On DuckDB, a later `any` can stay between an inner join and a division,
  so that it tests only the joined rows.
