### Tables with row security on PostgreSQL

- `postgres_rows` and `postgres_adbc` read a table with row security when the contract names the role:
  `{"key": "row_security", "scope": "source", "value": "app_reader"}` in the source's `premises`. Before,
  each such table, and each view over one, was refused for every role.
- The route compares the role with that of the connection and refuses another one
  (`source_row_security_role_mismatch`). The new `Outcome.row_security` says whose policies applied to each
  table and whether they bind that role; a saved run keeps it, and `inspect_job()` shows it.
- What would only look like an empty table is refused by name: a policy that calls a function of yours,
  such as `auth.uid()`, or reads a setting (`policy_call_not_admitted`), and a role for which no
  permissive policy holds (`source_row_security_policy_missing`). The error says what to do.
- A table whose policy chooses rows, by `LIMIT` for example, is read under the rules for such views: once in a
  statement, and without parallel workers.
- A partitioned table whose partitions have row security of their own needs no premise: PostgreSQL applies
  the policies of the table that a query names. Before, it was refused.
- A view `WITH (security_invoker = on)` is read, in each spelling that PostgreSQL takes; before, only `true`
  and `false` were known.
- No SQL changes. See [Row security](../execution.md#row-security).
