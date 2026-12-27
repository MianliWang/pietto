### SQLite projects read grouped, limited, windowed and computed queries

A table or query of a SQLite project can now read another one that groups,
deduplicates, orders, limits, filters by a window, joins, tests `any(...)` or
computes a column. `emit-sql --project`, `compile_sql`, `compile_query` and the
`sqlite_file` route take such a query, as on the other targets. Before, it was
BLOCKED with PIE-B1003 `query_shape_not_admitted`, or with PIE-B1004 where it
computed over an `Int` of the query below.

```pietto
shape Order:
    id: Int
    note: Text | None
    price: Float

source orders: Order = sqlite.table("orders")

query best:
    from totals
    where total > 10.0
    select:
        note
        total
    order by total desc, note
    limit 3

query totals:
    from orders
    group by note
    select:
        note
        total = sum(price)
```

- Each such query is one common table expression, `WITH q0 AS (...)`, before
  the queries that read it
  ([queries over tables and queries](../spec/sqlite-project-v1.md#queries-over-tables-and-queries)).
  A query that only renames fields and filters rows still folds into the one
  that reads it, and its SQL keeps its bytes.
- The order of the definitions in the file no longer matters. A query that
  stood before the table it reads was refused for that alone.
- The `int_range` of a field and the bounds of `Int` arithmetic, counts, ranks
  and sums carry over, so `next = n + 1` over `n = count()` of a query below
  is written without a check.
- An `any(...)` in the `where` or `select` of a query below is admitted too.
- [Data rules](../language.md#the-sql-of-data-rules) that group or read a query
  have SQLite SQL.
- A JOIN reads a table or query on either side, with the fan-out rules of a
  JOIN of sources. `any(...)` reads one too, or a VALUES relation. A query that
  several inputs or tests read runs once.
- `exists r`, `value in r`, `value not in r` and `scalar r.c` read a whole
  source, VALUES relation, table, query or `let` relation in `where` and in
  `select`. SQLite takes the first of several rows where the other targets
  fail, so `scalar` needs a relation that is known to have at most one: an
  aggregate without `group by`, or `limit 1`.
