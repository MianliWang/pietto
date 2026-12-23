# Offline contracts: catalog snapshots, drafts and checks v1

## Status

The [alpha policy](compatibility-policy-v1.md#alpha-surfaces) applies to the
`pietto contract` commands, the catalog queries they print and the three
documents `pietto.catalog-snapshot.v1`, `pietto.contract-draft.v1` and
`pietto.contract-check.v1`. A `0.2.x` release may change any of them and
records each change in its release notes.

Pietto never connects to a database here. `snapshot-query` prints a
read-only catalog query, you run it with your own client, and `draft` and
`check` read the file it writes. Each target family (`postgres`, `mysql`,
`duckdb`, `sqlite`) has its own snapshot and its own
[emission contract](../project-package.md#emission-contract-values).

## The catalog query

```text
pietto contract snapshot-query --dialect {postgres,mysql,duckdb,sqlite} [--schema NAME ...]
```

prints one `SELECT` that reads only the catalog and returns one JSON value,
the snapshot. Without `--schema` it reads every schema but the server's
own: on PostgreSQL every schema but `information_schema` and those whose
name starts with `pg_`; on MySQL every database but `mysql`,
`information_schema`, `performance_schema` and `sys`; on DuckDB every schema
of the open database but `information_schema` and `pg_catalog`; on SQLite
`main`. `--schema` names the schemas to read instead (MySQL: databases,
SQLite: attached databases), each once, written in the query as the target's
string literal. A name the target cannot hold, empty or with NUL, is a usage
error.

| Target | Run it with | Measured |
|---|---|---|
| PostgreSQL 18.6 | `PGCLIENTENCODING=UTF8 psql -X -At -v ON_ERROR_STOP=1 -f snapshot.sql > catalog.json` | 27 relations, 55 KB, 150 ms |
| MySQL 8.4.12 | `mysql --default-character-set=utf8mb4 -N -B -r < snapshot.sql > catalog.json` | 11 relations, 27 KB, 153 ms |
| DuckDB 2.0.1 | `duckdb -readonly -noheader -list FILE.duckdb < snapshot.sql > catalog.json` | 11 relations, 10 KB, 23 ms through the Python API |
| SQLite 3.53.1 | `sqlite3 -readonly FILE.sqlite < snapshot.sql > catalog.json` | 16 relations, 11 KB, 1.5 ms through the Python API |

`pietto contract snapshot-query --help` repeats these lines. `psql` and
`mysql` convert the result to the client's character set, so their lines ask
for UTF-8: in another character set a name outside it fails the query or
becomes `?`, and a snapshot that is not UTF-8 is refused.

## The snapshot

A snapshot is the query's JSON value: `format`
(`"pietto.catalog-snapshot.v1"`), `dialect`, `server` and `relations`. The
members of `server` and of each relation are the target's own catalog
facts; `draft` and `check` read exactly the members the query writes and
refuse any other document with `snapshot_format_mismatch`, a snapshot of
another target with `snapshot_dialect_mismatch` and one over 16 MiB with
`snapshot_limit_exceeded`.

| Fact | PostgreSQL | MySQL | DuckDB | SQLite |
|---|---|---|---|---|
| Relations and kinds | `pg_class`: table, partitioned table, view, materialized view, foreign table, whether a table has inheritance children, and whether a foreign table is among its partitions or inheritance children | `information_schema.TABLES` | `duckdb_tables()`, `duckdb_views()` | `pragma_table_list`, with `STRICT` and `WITHOUT ROWID` |
| Ordered columns and exact types | `format_type`, type oid and typmod | `COLUMN_TYPE`, length, precision, scale, fractional digits, character set | `data_type`, precision, scale | declared type, generated |
| Not null | a valid NOT NULL constraint of a table (`convalidated`), but a NO INHERIT one of a table with inheritance children; never a view's or a foreign table's column, nor one of a table with a foreign table among its partitions or inheritance children | `IS_NULLABLE`, also the server's derivation for a view column | `is_nullable` of a table column | `notnull`, a rowid alias (not `INTEGER PRIMARY KEY DESC`, which keeps NULL) and a WITHOUT ROWID key column |
| Collation | the column's, `default` read through the database's provider and locale | the column's | none: DuckDB SQL compares bytes | none: SQLite SQL writes `COLLATE BINARY` |
| Keys | primary key and unique constraints, each with its index's validity (`indisvalid`), unique indexes with `valid`, partial and expression flags | unique indexes with prefix and expression parts | primary key and unique constraints | primary key, every index with its origin, uniqueness, `WHERE` clause and expression parts |
| Foreign keys | with `valid` and `enforced` | rows of `KEY_COLUMN_USAGE` | `duckdb_constraints()` | `pragma_foreign_key_list`, enforced per connection |
| Server | `server_version_num`, encoding, `datcollate`, `datctype`, `datlocprovider`, `datlocale` | version, character set and collation, `lower_case_table_names`, `sql_mode`, `time_zone` | version, `default_collation` | version, encoding |

A key proves uniqueness only when it is valid (on PostgreSQL its index
too), not partial, has no expression or prefix part, and its columns are
among the key's; a foreign key that is not valid or not enforced, and every
SQLite foreign key, proves no relationship. A read of a PostgreSQL table also
returns the rows of its partitions and inheritance children. A table's keys,
its foreign keys and a NOT NULL that is NO INHERIT do not cover its
inheritance children, so a table with children proves none of them; a
partitioned table's valid keys and its foreign keys cover its partitions. A
key that `ALTER TABLE ONLY` adds to a partitioned table is not valid until
every partition's index is attached to its index. A foreign table's NOT NULL
is a declaration about remote rows, so a table with a foreign table among
its partitions or inheritance children, at any depth, proves no NOT NULL.

`sqlite_file` reads only a `STRICT` table that has no generated column and
no index with a `WHERE` clause or an expression key, named exactly as the
contract names it ([SQLite admission](sqlite-project-v1.md#admission)).
For another relation, a view included, `draft` writes no entry and `check`
reports it, with the word the route reports: `source_object_mismatch`, or
`source_columns_mismatch` for a generated column.

## Types

One table per target gives the storages that describe a catalog type, the
same for `draft` and `check`; a type outside it has no storage and is
reported, never replaced by another type.

| Target | Catalog type | Storage, logical type |
|---|---|---|
| PostgreSQL | `smallint`, `integer`, `bigint` | `pg_int2`, `pg_int4`, `pg_int8`, `Int` |
| | `boolean`, `text`, `double precision`, `date`, `uuid`, `bytea`, `json`, `jsonb` | `pg_bool`, `pg_text`, `pg_float8`, `pg_date`, `pg_uuid`, `pg_bytea`, `pg_json`, `pg_jsonb` |
| | `varchar(n)`, `varchar`, `char(n)` | `pg_varchar` with `length` `n` or `null`, `pg_char` with `length` `n`, `Text` |
| | `numeric(p, s)` with `1 <= p <= 65` and `0 <= s <= p` | `pg_numeric`, `Decimal(p, s)` |
| | `timestamp(6)` | `pg_timestamp`, `Timestamp` |
| MySQL | signed `smallint`, `int`, `bigint` | `my_smallint`, `my_int`, `my_bigint`, `Int` |
| | `tinyint(1)` | `my_bool01`, `Bool` |
| | `utf8mb4` `varchar(n)`, `n <= 16383` | `my_varchar` with `length` `n`, `Text` |
| | `utf8mb4` `char(n)`, `n >= 1`; `tinytext`, `text`, `mediumtext`, `longtext` | `my_char` with `length` `n`; `my_text` with the column's bytes as `length`, `Text` |
| | `decimal(p, s)`, `double`, `date`, `datetime(6)`, `json` | `my_decimal`, `my_double`, `my_date`, `my_datetime`, `my_json` |
| | `tinyblob`, `blob`, `mediumblob`, `longblob`; `varbinary(n)`; `binary(16)` | `my_blob`; `my_varbinary`; `my_uuid_bytes`, `UUID` |
| DuckDB | `BIGINT`, `BOOLEAN`, `VARCHAR`, `DOUBLE`, `DATE`, `TIMESTAMP`, `BLOB`, `JSON`, `DECIMAL(p, s)` with `p <= 38` | the Arrow storage of the type DuckDB exports to Arrow: `arrow_int64`, `arrow_bool`, `arrow_string`, `arrow_float64`, `arrow_date32`, `arrow_timestamp_us`, `arrow_binary`, `arrow_json_utf8`, `arrow_decimal128` |
| SQLite | a column of a table `sqlite_file` reads, declared `INT` or `INTEGER` | `sqlite_integer`, `Int`, or `sqlite_bool01` for a `Bool` field |
| | declared `TEXT` | `sqlite_text`, `Text`, or `sqlite_date_text` and `sqlite_timestamp_text_us` for a `Date` and a `Timestamp` field |
| | declared `REAL`; declared `BLOB` | `sqlite_real`, `Float`; `sqlite_blob`, `Bytes`, or `sqlite_uuid_blob` for a `UUID` field |

The PostgreSQL and MySQL `Timestamp` and `UUID` rows are the catalog types
the routes require ([execution](../execution.md#known-limitations)), and the
SQLite rows the declared types `sqlite_file` admits; a test holds the table
to the routes' own type codes and rules. PostgreSQL `real`, `timestamptz`,
`timestamp` without a precision, `timestamp(p)` with `p < 6` and a `numeric`
that is unconstrained or wider than 65 digits, MySQL `float`, `timestamp` and
unsigned integers, DuckDB `INTEGER` (DuckDB exports it as `int32`) and `UUID`
(exported as a string), and SQLite `ANY` columns have no storage yet.

## Draft

```text
pietto contract draft --project ROOT --dialect D --from FILE [--from FILE ...]
                      --emission-contract FILE [--module PATH] [--replace NAME ...] [--write]
```

reads the project as `check --project` does, every `--from` snapshot of `D`
and the contract file when it exists, and prints a
`pietto.contract-draft.v1` document on stdout. Two snapshots may describe
one relation only identically, and the server only identically
(`draft_input_mismatch`).

- **Entries.** Each project source whose connector is `D`'s and whose
  string names a snapshot relation gets an entry: PostgreSQL and SQLite
  names match exactly (`sqlite_file` reads only the exact name, and a SQLite
  table whose name differs only in letter case is named in the review), MySQL
  names exactly unless `lower_case_table_names` folds them, DuckDB names
  ASCII case-insensitively. A string without a schema matches the one
  relation of that name in any schema read; a string that matches two is
  refused with `draft_relation_conflict`, which names both. The entry has
  the source's `selector`, the relation (PostgreSQL and MySQL from the
  catalog; SQLite `main` and the connector's name; DuckDB `arrow` and the
  key), the target's `scan`, one field per shape field in shape order,
  matched with a column by name (exactly on PostgreSQL; on the other targets
  ASCII case-insensitively when one column matches) and written with the
  catalog's spelling, the source premises `row_domain_matches` and
  `read_only_object`, and with no contract file the target's statement
  premises and accepted release. A SQLite relation that `sqlite_file` does
  not read gets no entry.
- **Representations.** The field's logical type picks its storage from the
  type table; its `nullable` is the field's. `int_range` is the storage's
  full range, a Text `max_characters` the column's length (MySQL `varchar`)
  or the type's largest value (PostgreSQL 1,073,741,823, DuckDB 2,147,483,647,
  SQLite 1,000,000,000), and the Text `encoding`, `collation` and `padding`
  are the target's.
- **Kept entries.** With a contract file, its environment and every entry
  stay as they are, but for the sources each `--replace NAME` names, which are
  drafted again in place. A source without an entry gets a new one at the end.
- **A new module.** `--module PATH` names a new project-relative `.pietto`
  file that the project selects: its `[sources]` include it and exclude it
  not, through no linked directory, or the draft is refused with
  `output_path` (a package-root project selects only the modules its
  manifest lists). For each snapshot relation that no source names, but a
  SQLite relation `sqlite_file` does not read, it declares a shape (the
  PascalCase of the relation's name) with a field per column that has a
  storage (`T | None` unless the catalog proves the column not null), the
  primary key as `<relation>_key = unique(...)` and each other proven key by
  its own name, a `source` with the target's connector, and for each foreign
  key between two of its relations
  `relationship <Child><Parent>(child: Child, parent: Parent): child.a == parent.b and ...`,
  with an `export` line; two foreign keys of one table to one parent are
  named `<Child><Parent><Columns>`, after the PascalCase of each key's
  columns. A name that is no Pietto name, a keyword, a built-in type's name
  such as `Date`, or that two generated declarations would share refuses the
  draft with `draft_relation_conflict`, naming the relations.
- **`--write`** writes the contract, two spaces a level, and the module,
  which must not exist; it refuses a contract that changed since it was read
  and a path that leaves the project root, and lists the paths it wrote in
  `written`. Without `--write` nothing is written.

The document is `{"format", "ok", "dialect", "diagnostics", "errors",
"contract", "module": {"path", "source"} | null, "review": [...],
"written": [...]}`. Each `review` item is `{"detail", "source": {"module",
"name"} | null, "relation": {"namespace", "name"} | null, "field", "column",
"related", "note"}`: what the draft could not take from the snapshot, or
drafted as a promise.

| Detail | The draft |
|---|---|
| `source_relation_missing` | found no relation for the source; it writes no entry |
| `source_object_mismatch`, `source_columns_mismatch` | found a SQLite relation that `sqlite_file` does not read; it writes no entry, and a new module declares no shape for it |
| `source_column_missing` | found no column for the field (`related`, on the document's first such item of each relation only: the relation's columns that an entry with a missing column does not map, in ordinal order); the field is left out |
| `source_column_type_mismatch` | found a column whose type describes another logical type than the field's; the field is left out |
| `source_column_unrepresentable` | found a column type, or a field type, that no storage describes; the field is left out |
| `source_null_unproven` | wrote a field that is not `None` over a column the catalog does not prove not null |
| `source_key_unproven` | found no valid key of the catalog among a shape key's columns, or left a key out of a new shape |
| `source_collation_mismatch` | wrote the target's binary collation for a Text column with another collation |
| `source_domain_unproven` | wrote a range or length that is the storage's widest, or a `bool01` or `finite_float` domain the column type does not enforce |
| `premise_unproven` | wrote a premise, a promise about the rows or the session |
| `relationship_unproven` | wrote a relationship whose foreign key does not hold for every row, or wrote none for a foreign key that leaves the module |

## Check

```text
pietto contract check --project ROOT --emission-contract FILE --against SNAPSHOT [--format {text,json}]
```

reads the project, its contract (as project `emit-sql` reads it) and a
snapshot of the contract's target (another target's snapshot is
`snapshot_dialect_mismatch`), and reports, entry by entry, what the contract
states that the snapshot does not show, finding each `column` exactly as the
routes read it. It exits 0 when there is
nothing to report, 1 with findings and 2 on an input error. `--format json`
prints `{"format": "pietto.contract-check.v1", "ok", "dialect", "contract",
"snapshot", "diagnostics", "errors", "findings": [...]}` with items of the
review shape; the text format prints one line per finding, which ends with the
`related` columns of a `source_column_missing`.

| Detail | The snapshot shows |
|---|---|
| `source_relation_missing` | no relation of the entry, or a DuckDB key in two schemas (the relations named on the key's first such finding only) |
| `source_object_mismatch`, `source_columns_mismatch` | a SQLite relation that `sqlite_file` does not read; the entry's fields are not checked |
| `source_column_missing` | no column of a field (`related`, on the document's first such finding of each relation only: the relation's columns that an entry with a missing column does not map, in ordinal order); it never guesses a rename |
| `source_column_type_mismatch` | a column type the contract's storage does not describe |
| `source_null_unproven` | no valid NOT NULL behind a field that is not `None` |
| `source_key_unproven` | no valid, complete, expression-free key among a shape key's columns (on MySQL, never for a key with a `Float` field) |
| `source_collation_mismatch` | a Text column whose collation is not the one the contract declares, PostgreSQL `default` through the database's provider and locale |
| `contract_field_missing` | (the project shows) a shape field the entry does not describe |

## Input errors

The `errors` of both documents are CLI error objects
([project JSON v2](project-cli-json-v2.md#cli-error-object)): the project's
own kinds, `emission_contract_read`, `emission_contract_schema` and
`emission_selector` for the contract, `output_path` and `output_write` for
`--write`, and `snapshot_format_mismatch`, `snapshot_dialect_mismatch`,
`snapshot_limit_exceeded`, `draft_input_mismatch` and
`draft_relation_conflict`. A project that does not check prints its
diagnostics. Both cases exit 2.
