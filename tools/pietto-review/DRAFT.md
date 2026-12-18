# Prepare a source contract from a local snapshot

Run the standalone [Linux review tool](README.md) from this directory. Each
command reads one file and prints a JSON draft. It never runs SQL, starts
dbt, reads a catalog or writes a project. The output includes column names
and relation metadata. Share it only with readers of the original schema.

For a small DDL example, save the following as `payments.sql`.

```sql
CREATE TABLE app.payments (
  customer_id BIGINT NOT NULL,
  amount_cents BIGINT
);
```

```bash
cargo build --locked --bin pietto-import
target/debug/pietto-import draft ddl payments.sql postgres
```

Look at `fields`. The first field has ordinal 0, the name `customer_id`,
`nullable: false` and a proposed `Int` stored as `pg_int8`. The second has
ordinal 1 and allows NULL. Compare the [completed PostgreSQL example](../../docs/payments/postgres/contract.json).
A complete contract also identifies the module, relation, field mapping,
read assumptions, value domains, target release and environment.

## Accepted snapshots

| Command arguments following `draft` | Input | How to read the result |
| --- | --- | --- |
| `ddl FILE postgres`, `ddl FILE mysql`, `ddl FILE sqlite` | One plain `CREATE TABLE` with named columns and optional `NULL` or `NOT NULL`. SQLite permits an omitted column type. | Declared order and spelling under that dialect. SQLite affinity alone cannot establish storage for every row. |
| `arrow FILE` | A standalone [Arrow integration schema](https://arrow.apache.org/docs/format/Integration.html) object with a `fields` array | DuckDB Arrow registration. Check the actual arrays too. Dictionary, extension and nested values need review. |
| `dbt FILE source.PROJECT.SOURCE.TABLE` | A [manifest v12](https://schemas.getdbt.com/dbt/manifest/v12/index.html) from dbt Core 1.12.8 with the PostgreSQL adapter, selecting one enabled source in that project. The same ID in `disabled` blocks the draft. | Declared columns only. The map can be incomplete. Field order and nullability stay unknown, even for columns with data tests. |

The Arrow input for a single integer column looks like this.

```json
{"fields":[{"name":"customer_id","nullable":false,"type":{"name":"int","bitWidth":64,"isSigned":true},"children":[]}]}
```

For SQL, keep the original file. The reader refuses extra statements, table
constraints, defaults, generated columns and derived tables. Request a simple
schema snapshot if needed. DuckDB takes Arrow schemas because the compiler
expects an Arrow registration. Use the [inventory](IMPORT.md) separately
for SQL queries and dbt models.

For SQLite, `CREATE TABLE t (x, y NOT NULL)` leaves both type suggestions
unknown. The draft reports `nullable: null` for `x` and `nullable: false`
for `y`.

## Review before migration

* Check `input.sha256` against the bytes you reviewed. The input may describe
  an earlier schema. Only `ddl` has a rendered SQL table name. Confirm
  identifier folding, catalog, namespace and column mapping on the target.
* Check every field. A null `suggestion` means that the type needs a decision.
  A null `ordinal` or `nullable` means the fact was unavailable. Ordinals start
  at zero. Preserve duplicate rows and investigate keys separately.
* Check each item under `review`. This list stays present even when every field
  has a proposed type. Verify the environment, versions and premises before
  authoring the contract. The compiler cannot use `pietto_source_draft` as
  an emission contract. Execution remains unknown.
* Compare the resulting contract with the last accepted snapshot using
  [`compare-contracts`](IMPORT.md) and recompile the selected report.

Inputs use the importer's bounded file reader. Limits are 64 KiB for DDL,
1 MiB for an Arrow schema and 16 MiB for a manifest. DDL shares the SQL
token and depth limits. A draft needs 1 through 256 distinct columns,
also distinct after ASCII case folding. A rejected input returns exit 2,
a JSON error on stderr and no draft.
