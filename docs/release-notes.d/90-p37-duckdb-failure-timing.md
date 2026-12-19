### State when a DuckDB failure can arrive

The [DuckDB route](../spec/duckdb-arrow-route-v1.md#execute-api) now states
that a statement can fail before any batch arrives, even when the failing
row comes late in the input. The number of batches delivered first is not
part of the contract. Behavior is unchanged.
