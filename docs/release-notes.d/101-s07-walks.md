### Shortest distances on table graphs

Use [`recursive union distinct as distances`](../language.md#vertices-from-tables)
to find the nearest seed's distance to every reachable vertex. This works
in PostgreSQL, MySQL and SQLite files and projects, and in DuckDB projects.
The database counts distinct edges in the same statement. This bounds
the search even on cyclic graphs. Database resource limits still apply,
including MySQL's `cte_max_recursion_depth`.

Bounded table walks and paths now accept depths from 0 through 12.
Use `all limit N as distances` for distances within that bound.
