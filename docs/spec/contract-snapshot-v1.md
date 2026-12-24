# Offline contracts: catalog snapshots, drafts and checks v1

## Status

The [alpha policy](compatibility-policy-v1.md#alpha-surfaces) applies to the
`pietto contract` commands, the catalog queries they print and the three
documents `pietto.catalog-snapshot.v1`, `pietto.contract-draft.v1` and
`pietto.contract-check.v1`. A `0.2.x` release may change any of them and
records each change in its release notes.

Pietto never connects to a database here. `snapshot-query` prints a
read-only catalog query, you run it with your own client, and `draft` and
`check` read the file it writes; without a database at hand `draft` reads
[files that state a part of a snapshot](#other-inputs) instead. Each target family (`postgres`, `mysql`,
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
| Foreign keys | with `valid` and `enforced`; one to a partitioned table once, not again for each partition | rows of `KEY_COLUMN_USAGE` | `duckdb_constraints()` | `pragma_foreign_key_list`, enforced per connection |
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

## Other inputs

A catalog snapshot states the most, so take one where you can. `draft`
also reads these files, each recognized by its content and not by its name,
and `check --against` reads a snapshot only:

| Input | Recognized by | It states | Limits |
|---|---|---|---|
| Schema dump of `--dialect` | text that is not JSON | what the dump writes: tables, ordered columns and types, NOT NULL, keys, unique indexes, foreign keys, partitions and inheritance, collations | 16 MiB, 10,000 relations, 500,000 columns, 4,096 columns and 4,096 keys of a relation, 100,000 keys that partitions take from their tables, 16 schemas of a search path, 5,000,000 tables and keys that the statements which drop, rename or change a constraint pass over |
| `manifest.json` and `catalog.json` of dbt Core 1.12.8, both of one project | the `metadata` of a dbt artifact | the catalog's ordered columns and types; the project's tests as promises | 16 MiB each, 64 levels; PostgreSQL, MySQL and DuckDB |
| Arrow IPC file or stream | its first bytes | `duckdb` only: the columns, their types and which the schema calls not nullable | 1 MiB of schema metadata, 4,096 columns |
| Parquet | its first bytes | `duckdb` only: the columns, the type DuckDB reads each as and which the file calls `REQUIRED` | a footer of 16 MiB, 4,096 columns |

A file over the 16 MiB of a text input is refused with
`snapshot_limit_exceeded`, JSON that is neither a snapshot nor a dbt
artifact with `snapshot_format_mismatch`, and any other file or a file over
another limit with `draft_input_not_admitted`, which names the line where a
dump cannot be read. Two inputs may name one relation when a draft takes
the same from both: they may differ in the order of its keys, the names of
its foreign keys and how each spells a type. An input that names a relation
without its columns leaves them to the other. A snapshot beside a dump of
another database states nothing of the dump's tables: their default
collation stays unresolved.

**Dumps.** The dump is what the target's own tool writes without rows,
or DDL written by hand in the same words:

| Target | Write it with |
|---|---|
| PostgreSQL | `pg_dump --schema-only DATABASE > schema.sql` |
| MySQL | `mysqldump --no-data --databases DATABASE > schema.sql` |
| DuckDB | `EXPORT DATABASE 'directory'`, whose `schema.sql` it is |
| SQLite | `sqlite3 FILE.sqlite .schema > schema.sql` |

The reader follows the server's rules: PostgreSQL names fold to lower case
and `search_path` places a name without a schema, as `SET schema`,
`SET search_path` and `USE` do on DuckDB, MySQL's `REAL` is `float` under
the SQL mode `REAL_AS_FLOAT`, which `ANSI` includes, and has no storage under
a mode that the text does not decide, `ALTER TABLE` adds the keys and
constraints that a dump writes after its tables, MySQL ignores a `REFERENCES`
that stands behind a column and, on MyISAM, each foreign key, and an unnamed
key gets the server's name, as far as the text decides it: on PostgreSQL the
names of all tables and indexes of the schema count for that, and on MySQL
those of the table's keys, in any letter case. Indexes that are not `UNIQUE`
have such names too. A `CREATE INDEX IF NOT EXISTS` whose name an index of
the schema has makes none. PostgreSQL makes one key of the equal keys of one
`CREATE TABLE`, and takes a foreign key there as valid, also a `NOT VALID` one,
since the table has no row yet. A partition
takes the keys, the foreign keys and the NOT NULL of the table it is created
in or attached to; one that is detached keeps the keys that its own
statements give it. A new name of a table, a view, an index or a PostgreSQL
schema moves what is read of it, and a foreign key follows a renamed table,
but for a DuckDB table's own to itself and SQLite's after
`PRAGMA legacy_alter_table = ON`, unless `foreign_keys` is on too, which keep
the old name. On PostgreSQL `DROP TABLE ... CASCADE` drops the foreign keys
to the table and, for a partition, to the partitioned tables above it.
`DROP INDEX ... CASCADE` drops the partitions' indexes with a partitioned
table's and the foreign keys that rest on one of them. A foreign key rests on
the first unique index of its columns that could carry it when it was made;
where the text does not decide which one that is, the draft leaves the
foreign key out and lists the statement. `ALTER CONSTRAINT` and
`VALIDATE CONSTRAINT` change the partitions' foreign keys with their table's.
A MySQL dump names its databases with `USE`, which `--databases` writes. Rows
are skipped. SQLite's `.schema` lists indexes by name, so a new shape's keys
can stand in another order than a snapshot drafts them in; beside a snapshot
they stand in the order of the input named first. What the dump leaves open
is in the review: each kind of statement it is not read from
(`ddl_statement_not_admitted`, with the lines), the columns of a view, a
materialized view, a table that `CREATE TABLE ... AS` or PostgreSQL's
`SELECT ... INTO` makes or an inheritance child, which a dump states only as
a query or in another table, a MySQL text column whose character set neither it
nor its table states, and, on PostgreSQL, the database's default collation
and the partitions and inheritance children that a dump of some tables
(`pg_dump -t`) leaves out. A `CHECK`, a `DEFAULT` and a storage option, such
as `WITH (fillfactor = 70)`, are not in the review, since a contract states
none of them. A table that an `ALTER TABLE` changes in a way
that is not read, such as `DROP COLUMN` or `RENAME COLUMN`, is listed without
its columns, as are its partitions and inheritance children, and a
`CREATE TABLE` that cannot be read refuses the dump. A table is also listed
without its columns where a temporary table or view of the text has its name,
or a temporary table's index that the text names has that of one of its
indexes, since the server finds the temporary one first, and where a
`DROP INDEX` or, on PostgreSQL, an `ALTER INDEX ... RENAME` may have named one
of its keys by a name that the text does not decide: that of an index which
the server named beside one whose name is not read, such as an index over an
expression on PostgreSQL and the index of a foreign key on MySQL. There a
`DROP INDEX` of the primary key, or of a key that the table does not have,
does it too.

**dbt.** The catalog's `errors` must be empty, its relations must all be
in the manifest, and the manifest's adapter must be the target's.
`not_null` and `unique` with their default settings draft a field that is
not `None` and a key, and `relationships` a relationship; each is a
promise in the review, since a test proves the rows of its last run and
the database enforces nothing. A test with a `where`, a `limit`, a
threshold or a `warn` severity, one on an expression, one that a project's
own macro replaces and every other test are counted in one review item.
The types are those the adapter reports, and a `numeric` that it reports
without a precision has no storage. A model, seed, snapshot or source of
the manifest that the catalog does not list, since it was not built, is
one `source_relation_missing` item with their number, and the tests of
such relations are counted in another item.

**Arrow and Parquet.** The relation is the file's name without its last
extension, in the schema `main`, which is the key of
`duckdb.arrow("...")`. The columns are those of this file, and other data
under the same name may differ (`premise_unproven`): a Parquet writer
calls a column `REQUIRED` when the file holds no NULL in it. Pietto reads
an Arrow file's schema message and no row. DuckDB, which is part of the
package, reads a Parquet file's footer in an engine of its own that opens
this file only, loads no extension and has no network; neither needs
PyArrow or an extra. DuckDB takes `*`, `?` and `[` in a path for a
pattern: a Parquet file with one in its name is refused when it is not the
only file that the pattern matches. DuckDB also ignores the letter case of
names, so a file with the columns `a` and `A` is refused.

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
                      [--queries FILE ...] --emission-contract FILE [--module PATH]
                      [--replace NAME ...] [--write]
```

reads the project as `check --project` does, every `--from` input of `D`
and the contract file when it exists, and prints a
`pietto.contract-draft.v1` document on stdout. Two inputs that describe
one relation so that a draft takes other facts from each, or the server
differently, are refused (`draft_input_mismatch`).

- **Entries.** Each project source whose connector is `D`'s and whose
  string names a relation of the inputs gets an entry: PostgreSQL and SQLite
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
  manifest lists). For each relation of the inputs that no source names,
  but a SQLite relation `sqlite_file` does not read, it declares a shape
  (the PascalCase of the relation's name) with a field per column that has
  a storage (`T | None` unless the catalog proves the column not null),
  the primary key as `<relation>_key = unique(...)` and each other proven
  key by its own name, or as `<columns>_key` where that is no Pietto name
  or a field or key of the shape has it, a `source` with the target's
  connector, and for each foreign key between two of its relations
  `relationship <Child><Parent>(child: Child, parent: Parent): child.a ==
  parent.b and ...`, with an `export` line; two foreign keys of one table
  to one parent are named `<Child><Parent><Columns>`, after the PascalCase
  of each key's columns. Columns whose types Pietto does not compare, such
  as Text with Int, get no relationship. A module over the parser's limits
  of 1,048,576 bytes and 200,000 tokens refuses the draft with
  `draft_input_not_admitted`: limit it with `--queries`. A name that is no
  Pietto name, a keyword, a built-in type's name such as `Date`, or that
  two generated declarations would share refuses the draft with
  `draft_relation_conflict`, naming the relations.
- **What the queries read.** `--queries FILE` limits the new module to the
  relations and columns that the file's SELECT statements read, and adds a
  relationship for each join of two relations on equal columns that covers a
  key of exactly one of them, the parent, unless a foreign key already says
  so. Such a relationship is a promise (`relationship_unproven`), and a join
  that covers no key or a key of each side is listed and not drafted. The
  queries decide no type and no key. A name that no input has is listed as
  `source_relation_missing` or `source_column_missing`, with the statement's
  line. Columns are followed through aliases, common table expressions and
  subqueries, and USING and NATURAL compare the tables that the target
  compares: on SQLite the first table on each side that has the column, and
  on DuckDB the tables that an earlier one merged before any other. A bare
  name in a join's ON is a column of the join's own tables if one of them has
  it: those in its brackets, or behind the last comma of FROM. The columns of
  `*` stand in the target's order, which matters where a common table
  expression or a derived table names its columns again: a merged column
  comes before the others of its join on PostgreSQL and MySQL and at its
  first table's place on SQLite and DuckDB, or before that table in a
  bracketed join of SQLite. MySQL begins with the right side of a RIGHT JOIN
  that merges columns, or whose result another join merges columns of.
  NATURAL does not see MySQL's INVISIBLE columns, and `*` has one only where
  USING names it and no later USING or NATURAL joins the result. `*` leaves
  out the right side of DuckDB's SEMI and ANTI JOIN. Behind a table whose
  columns no input has, a column that is named again by its place is followed
  no further. The file holds statements of the target's dialect, apart by
  `;`; anything but a SELECT, and a construct that is not followed, refuses
  the draft with `draft_input_not_admitted`. The limits are 1 MiB a file,
  10,000,000 output columns over all files and, a statement, 10,000 tokens,
  128 joins, and in one FROM 128 with its commas, 50 nested levels and 100,000
  output columns, to which NATURAL and USING add each pair of columns that they
  compare. An existing source's entry has its shape's fields, whatever the
  queries read.
- **`--write`** writes the contract, two spaces a level, and the module,
  which must not exist; it refuses a contract that changed since it was read
  and a path that leaves the project root, and lists the paths it wrote in
  `written`. Without `--write` nothing is written.

The document is `{"format", "ok", "dialect", "diagnostics", "errors",
"contract", "module": {"path", "source"} | null, "review": [...],
"written": [...]}`. Each `review` item is `{"detail", "source": {"module",
"name"} | null, "relation": {"namespace", "name"} | null, "field", "column",
"related", "note"}`: what the draft could not take from the inputs, or
drafted as a promise.

| Detail | The draft |
|---|---|
| `ddl_statement_not_admitted` | read a schema dump past statements of this kind, which state nothing that the draft takes, or left out a foreign key that they may have dropped |
| `source_relation_missing` | found no relation for the source; it writes no entry. Or found a query that reads a relation no input has, or dbt relations that the catalog does not list |
| `source_object_mismatch`, `source_columns_mismatch` | found a SQLite relation that `sqlite_file` does not read; it writes no entry, and a new module declares no shape for it |
| `source_column_missing` | found no column for the field (`related`, on the document's first such item of each relation only: the relation's columns that an entry with a missing column does not map, in ordinal order); the field is left out. Or found a query that reads a column no input has |
| `source_column_type_mismatch` | found a column whose type describes another logical type than the field's; the field is left out |
| `source_column_unrepresentable` | found a column type, or a field type, that no storage describes; the field is left out. A new shape has one such item for a relation's columns of one type, with the columns in `related`. Or found a relation whose columns the input does not state; it writes no entry |
| `source_null_unproven` | wrote a field that is not `None` over a column the catalog does not prove not null; a dbt catalog proves none |
| `source_key_unproven` | found no valid key of the catalog among a shape key's columns, or left a key out of a new shape; or the input states no key, or may leave out rows that a key does not cover |
| `source_collation_mismatch` | wrote the target's binary collation for a Text column with another collation |
| `source_domain_unproven` | wrote a range or length that is the storage's widest, or a `bool01` or `finite_float` domain the column type does not enforce |
| `premise_unproven` | wrote a premise, a promise about the rows or the session; or a dbt test as a promise, or found dbt tests that it does not read as one, or wrote the columns of a file as those of all data under its name |
| `relationship_unproven` | wrote a relationship whose foreign key does not hold for every row, or that a dbt test or a query's join states; or wrote none for a foreign key that leaves the module, a join that names no one parent or columns whose types Pietto does not compare |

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
`snapshot_limit_exceeded`, `draft_input_not_admitted`, `draft_input_mismatch`
and `draft_relation_conflict`. A project that does not check prints its
diagnostics. Both cases exit 2. A contract that names another release than the
[accepted one](support-matrix-v1.md#targets-and-accepted-releases) is
`emission_contract_schema`: change its `release` first. Neither command
compares the server version in a snapshot with the accepted release, so take
the snapshot from a server of that release.
