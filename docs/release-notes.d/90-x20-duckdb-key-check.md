### Check a repeated DuckDB input key once per execution

When several JOIN inputs declare the same key over the same copied Arrow
columns in the same order, the DuckDB route reuses the first successful
check. Each source still has to satisfy its own contract. A later call
checks its own inputs from scratch.

The [DuckDB Arrow guide](../spec/duckdb-arrow-route-v1.md) now describes
the Rust hash set used to check keys before connecting. Its memory is
outside DuckDB's limit. Earlier measurements used a PyArrow sort.
