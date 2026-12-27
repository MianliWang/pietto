### `duckdb_arrow` and `sqlite_file` check only what a query relies on

- `execute()` on `duckdb_arrow` and `sqlite_file` checks each `unique(...)` key
  on which the query [relies](../language.md#the-rules-that-a-query-relies-on),
  with or without a JOIN, and no other key. It had checked every declared key of
  a query that aggregates JOIN rows, on `duckdb_arrow` also of a query with an
  ordered aggregate, and on `sqlite_file` each key that bounds a sum or an
  order. A query whose unused key repeats now runs, and so does a `count()`
  without an argument over JOIN rows, which counts the joined rows themselves.
- On `duckdb_arrow` an asof JOIN relies on the (key, time) key of its joined
  source. An input that repeats one is now refused with `PIE-R2007`
  `source_key_duplicate`; the query had returned every tied row.
- `sqlite_file` checks only the columns that the query reads and those of a
  checked key, as `duckdb_arrow` does. A NULL, another value or another type in
  a column that it does not read changes nothing, and the connection refuses a
  read of that column. The checks of the table itself stay.
- A refusal says what it found, as on the server routes: `failure.relation`,
  `failure.field` or `failure.key_fields`, and `failure.count`, the number of
  NULLs or of repeated key values. `key_fields` are in the key's own order. The
  text of a refused NULL or repeated key names the ways to fix it, also on these
  two routes.
- On every route a `PIE-R3005` that a value causes has the label of its result
  column in `failure.field`.
- The SQL of `first` and `last` on SQLite lists, in the query that ranks the
  rows, only the columns that the clauses around it name. Its rows do not
  change.
- An aggregate over JOIN rows of a DuckDB project is no longer refused, with
  `PIE-B1003` `query_shape_not_admitted`, because a source declares a key over
  a `Json` field. No query can rely on such a key.
