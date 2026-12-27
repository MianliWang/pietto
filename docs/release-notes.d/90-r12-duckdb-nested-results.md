### Nested results in DuckDB projects

A DuckDB project now takes [`collect`, `unnest` and lists of one
row](../language.md#nested-relations-collect-and-unnest), as a PostgreSQL project
does: `emit-sql --project`, `compile_query`, bundles and the route `duckdb_arrow`.
The rows, their order, the Arrow types and the nullability are those of
`postgres_rows`.

```pietto
query customers_with_orders:
    let open_orders:
        capture customers
        from orders
        where orders.customer_id == customers.id
        select id, amount
        order by id
    from customers
    select:
        name
        orders = collect open_orders
```

- The SQL holds each list as one column, a DuckDB list of structs
  ([Collected lists](../spec/duckdb-arrow-route-v1.md#collected-lists)). In the
  document its `representation` has the new carrier `arrow_list_of_structs_v1`.
- The 64 parents, 16 children and 256 bytes of `Text` that `postgres_rows` admits are
  no bounds of `duckdb_arrow`. `max_rows` counts parents, and `max_bytes` and
  `batch_bytes` count the children's bytes. One row with its lists must fit in
  `batch_bytes`, at most 8 MiB; for `batch_limit_exceeded`, lower `batch_rows` or raise
  `batch_bytes`, and read longer lists flat.
- Lists that would take more than `memory_bytes` allows fail the attempt before its
  statement, with `PIE-R3003` `memory_limit_exceeded`: DuckDB's own limit does not
  count them.
- The refusals of MySQL, SQLite and single files (`collect_not_admitted`,
  `unnest_not_admitted`, `query_shape_not_admitted`, PIE-S2801) now say what to write
  there: join the rows and read them flat. A `schema_version = 1` project has no JOIN,
  and its refusal names the way to `schema_version = 2` alone.
- `group by xs, id`, a nested key beside a unique one, compiles for PostgreSQL. 0.2.8
  emitted its SQL and refused it in `compile_query` with `PIE-R1004`.
