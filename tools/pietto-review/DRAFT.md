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
| `ddl FILE postgres`, `ddl FILE mysql`, `ddl FILE sqlite` | One `CREATE TABLE` with named columns. Constraints, defaults and storage options are [read past and listed](#ddl-parts-the-draft-reads-past). SQLite permits an omitted column type. | Declared order and spelling under that dialect. SQLite affinity alone cannot establish storage for every row. |
| `arrow FILE` | A standalone [Arrow integration schema](https://arrow.apache.org/docs/format/Integration.html) object with a `fields` array | DuckDB Arrow registration. Check the actual arrays too. Dictionary, extension and nested values need review. |
| `dbt FILE source.PROJECT.SOURCE.TABLE` | A [manifest v12](https://schemas.getdbt.com/dbt/manifest/v12/index.html) from dbt Core 1.12.8 with the PostgreSQL adapter, selecting one enabled source in that project. The same ID in `disabled` blocks the draft. | Declared columns only. The map can be incomplete. Field order and nullability stay unknown, even for columns with data tests. |

The Arrow input for a single integer column looks like this.

```json
{"fields":[{"name":"customer_id","nullable":false,"type":{"name":"int","bitWidth":64,"isSigned":true},"children":[]}]}
```

For SQL, keep the original file. The reader refuses extra statements,
generated and identity columns, temporary tables and every form that takes
its columns from elsewhere: `AS SELECT`, `LIKE`, `INHERITS` and
`PARTITION OF`. Request a simple schema snapshot if needed. DuckDB takes
Arrow schemas because the compiler expects an Arrow registration. Use the
[inventory](IMPORT.md) separately for SQL queries and dbt models.

Name the dialect that wrote the file. After a column's type or constraints
the reader refuses `AUTO_INCREMENT` under `postgres` or `sqlite`,
`AUTOINCREMENT` under `postgres` or `mysql` and a bare `IDENTITY` under
each of the three. The named database would reject the statement or, on
SQLite, take the word into the type name.

### DDL parts the draft reads past

A schema dump usually declares keys, defaults and storage options beside
the columns. The draft keeps the declared columns, their order and types,
and lists every other part under `relation.unread`. Table parts come
first, then column parts in column order.

```sql
CREATE TABLE app.patients (
  row_id INT,
  gender VARCHAR(5) NOT NULL,
  note TEXT DEFAULT '',
  CONSTRAINT patients_pk PRIMARY KEY (row_id)
) WITH (fillfactor = 70);
```

```json
[{"part":"primary_key","scope":"table"},
 {"part":"table_options","scope":"table"},
 {"column":"note","part":"default","scope":"column"}]
```

| Scope | Parts |
| --- | --- |
| Table | `if_not_exists`, `primary_key`, `unique`, `foreign_key`, `check`, `index`, `table_options`, `partition_by`, `strict`, `without_rowid` |
| Column | `primary_key`, `default`, `unique`, `references`, `check`, `comment`, `character_set`, `collation`, `on_update`, `auto_increment` |

A key changes one fact. PostgreSQL and MySQL store no NULL in a primary key
column, so `row_id` above has `nullable: false`. A PostgreSQL `SERIAL`,
`BIGSERIAL` or `SMALLSERIAL` column is an integer that is NOT NULL too, and
so is a MySQL `AUTO_INCREMENT` column, also outside the primary key.
SQLite keeps NULL in a key column that is not the rowid, so the draft
reports `nullable: null` there. A key, serial or auto-increment column
declared `NULL`, and a key over an undeclared column, are refused.

`gender` has `suggestion: null`. The draft suggests no storage for a
PostgreSQL `VARCHAR(n)`, `CHAR(n)` or `TIMESTAMP(0)` and does not substitute
another type. A contract can name the first two with
[storages of their own](../../docs/project-package.md#text-storages); the
compiler has none for `TIMESTAMP(0)`. MySQL `VARCHAR(n)` up to 16,383 characters
becomes `my_varchar` with that `length`. Its character set and collation
come from the column, the table options or the server, so check them.
MySQL `DOUBLE` becomes `my_double`, and a display width as in `INT(11)`
keeps the integer's storage.

For SQLite, `CREATE TABLE t (x, y NOT NULL)` leaves both type suggestions
unknown. The draft reports `nullable: null` for `x` and `nullable: false`
for `y`.

## Review before migration

* Check `input.sha256` against the bytes you reviewed. The input may describe
  an earlier schema. Only `ddl` has a rendered SQL table name. Confirm
  identifier folding, catalog, namespace and column mapping on the target.
* Check every entry of `relation.unread` against the DDL. A default, a
  check or a foreign key can constrain the values that a report reads, and
  the draft records only that it was there.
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
limits of nesting and of 256 non-whitespace tokens in the whole statement.
`CREATE TABLE t (` and `);` take six tokens, a schema before the table
name two more, and a column written as `c INT NOT NULL,` five. With the
final `;`, 50 such columns fit in `t` and 49 in `app.t`, and a wider table
returns `sql_limit`. A draft needs 1 through 256 distinct columns, also
distinct after ASCII case folding. A rejected input returns exit 2, a JSON
error on stderr and no draft.
