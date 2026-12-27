### Declared facts of the data are verified before a server route runs a query

- `execute()`, `save`, `save_recoverable`, `recover` and `relay_live` on
  `postgres_rows`, `postgres_adbc` and `mysql_rows` now verify what the shapes
  declare and the query relies on, as each attempt opens: every field it reads
  that is never `None`, and every `unique(...)` key that a proof uses. Before,
  a NULL behind such a field or a repeated key could give a wrong result
  without an error.
- `PostgresDeploymentPremise` and `MySQLDeploymentPremise` take
  `verify="catalog"`, `"data"` or `"trust"` in place of `verify_keys`.
  `"catalog"`, the default, asks the database's catalog and reads no data.
  `"data"` scans what the catalog leaves, and each count that it reads counts
  against `max_bytes`. `"trust"` verifies nothing.
- New refusals, each `PIE-R2007`: `source_null_unproven` and
  `source_key_unproven` when the catalog does not prove a fact, and
  `source_null_found` when the data breaks it, beside `source_key_duplicate`.
- `Failure` has two more keyword-only fields: `field`, the column that may hold
  NULL, and `count`, how many rows hold NULL or how many key values repeat.

#### Changing your code

- `verify_keys=False`, the old default, is now `verify="trust"`, and
  `verify_keys=True` is `verify="data"`, which also checks fields for NULL. The
  old name is gone.
- A query over a table whose NOT NULL or unique key exists only in the shape is
  now refused by default. Add the constraint, on PostgreSQL also `VALIDATE` it;
  declare the field with `None` or take the key out of the shape; or pass
  `verify="data"`. A view proves no key, and on MySQL no index proves a `Float`
  key.
- `save`, `save_recoverable`, `recover` and `relay_live` refuse `verify="data"`
  with `PIE-R1002` `premise_verify_not_admitted`. When a declared fact is not
  proven, their reply's `terminal` is `FAILED` and its `failure` names the fact.
- A key that no proof uses is no longer checked, and a key that a query without
  a JOIN relies on now is.
