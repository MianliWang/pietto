### Reachable vertices from tables

In single-file PostgreSQL, MySQL and SQLite queries and in
explicit-module PostgreSQL, MySQL, DuckDB and SQLite projects,
`recursive union distinct` now accepts a seed column and a pair of edge
columns from sources declared in the same file. For a single `Int` or
`Int | None` key, a recursive CTE returns each reachable `vertex`
once, even across cycles or parallel edges. NULL appears at most once
and never matches an edge. MySQL can fail a long walk at its session
recursion limit. The compiler leaves that setting unchanged.

Compile a single file with `pietto emit-sql`. The project CLI and Python
API use the same source checks and SQL.
