### A stale contract is refused before a server route runs a query

- `execute()`, `save`, `save_recoverable`, `recover` and `relay_live` on
  `postgres_rows`, `postgres_adbc` and `mysql_rows` now compare each source with
  the database's catalog as an attempt opens. A relation that the database does
  not have, a column that the query reads and the relation does not have, and
  such a column with another type than the contract's are refused with
  `PIE-R2007`: `source_relation_missing`, `source_column_missing` and
  `source_column_type_mismatch`, the words of `pietto contract check`.
  `failure.relation` and `failure.field` name the place. Before, a renamed
  column was the server's error 42703 on PostgreSQL and `PIE-R3999` on MySQL,
  and neither named the column.
- A column that the query does not read stops nothing. Before, a changed
  `Timestamp` or `UUID` column stopped every query of its table, with
  `source_temporal_storage_mismatch`. That word is gone.
- On MySQL, a column that the user has no privilege on is
  `source_column_missing` too, because MySQL hides it from the user.
- `pietto contract check` proves NOT NULL and keys by the same rule as the
  routes, and both take a column's type from one table. So `contract check` now
  accepts, as the routes always did, a `Bool` field over a MySQL `TINYINT` of any
  display width, and `contract draft` writes the entry of such a field. A new
  shape still takes only `TINYINT(1)` for a `Bool`.

#### Changing your code

- A column whose type is not exactly the one that the contract states, such as
  a `varchar(20)` under another length, an unconstrained `numeric` under
  `pg_numeric(18, 2)` or a MySQL text of another character set than `utf8mb4`,
  such as `latin1` or `utf8mb3`, is now refused by default.
  [What to correct](../execution.md#premise-verification) depends on the column:
  `pietto contract draft --replace NAME` writes another `varchar` length, another
  precision needs the field's type in the shape changed first, and a `numeric`
  without a precision has no storage, so give the column one.
  Or pass `verify="trust"`, which tests only the types of `Timestamp` and `UUID`
  fields and of PostgreSQL `char(n)` columns.
