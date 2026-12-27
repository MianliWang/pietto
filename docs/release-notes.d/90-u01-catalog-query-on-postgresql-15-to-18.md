### The catalog query on PostgreSQL 15 to 18

- `pietto contract snapshot-query --dialect postgres` prints one query for
  PostgreSQL 15, 16, 17 and 18. Before, a server before 18 refused it with
  `column ... does not exist`. On 18.7 it returns the same snapshot as before,
  byte for byte. PostgreSQL 15 to 17 keep no constraint for a `NOT NULL`:
  there the query reads the column's own flag, and a column of a table proves
  nothing where an inheritance child allows NULL. See [The catalog
  query](../spec/contract-snapshot-v1.md#the-catalog-query).
- The SQL that `emit-sql --kind check` and `export-dbt --data-tests` write for
  the collation of a PostgreSQL column has another text with the same result.
  It runs on PostgreSQL 15 and 16 too, which refused the old one.
- A contract still accepts PostgreSQL 18.7 alone. `draft` and `check` list a
  snapshot of an older server as `server_version_mismatch`, and `execute()`
  refuses that server.
