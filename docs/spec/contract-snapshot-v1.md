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

A project can name both files in its [`[contract.FAMILY]`
table](pietto-config-v1.md#contract-table). `pietto lsp` then drafts and
updates the entry of one source with the rules of this page, as the [contract
help](lsp-editor-facts-v1.md#contract-help) states, and [`pietto package
update`](../project-package.md#what-a-new-version-changes) reports the entries
that a new version of a package needs; the commands below still take each file
as an option.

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

| Target measured | Run it with | Measured |
|---|---|---|
| PostgreSQL 18.6 | `PGCLIENTENCODING=UTF8 psql -X -At -v ON_ERROR_STOP=1 -f snapshot.sql > catalog.json` | 27 relations, 55 KB, 150 ms |
| MySQL 8.4.12 | `mysql --default-character-set=utf8mb4 -N -B -r < snapshot.sql > catalog.json` | 11 relations, 27 KB, 153 ms |
| DuckDB 2.0.1 | `duckdb -readonly -noheader -list FILE.duckdb < snapshot.sql > catalog.json` | 11 relations, 10 KB, 23 ms through the Python API |
| SQLite 3.53.1 | `sqlite3 -readonly FILE.sqlite < snapshot.sql > catalog.json` | 16 relations, 11 KB, 1.5 ms through the Python API |

Use the [current release for each contract](../project-package.md#emission-contract-values),
including SQLite 3.53.2 for a SQLite project.
The PostgreSQL query is one text for PostgreSQL 15 to 18. A PostgreSQL contract accepts
18.7 alone, so `draft` and `check` list a snapshot of another release as
`server_version_mismatch`, and the execution routes refuse that server.

`pietto contract snapshot-query --help` repeats these lines. `psql` and
`mysql` convert the result to the client's character set, so their lines ask
for UTF-8: in another character set a name outside it fails the query or
becomes `?`, and a snapshot that is not UTF-8 is refused.

Run the query with an ordinary account, not as a superuser. On PostgreSQL every role
that can connect reads the same snapshot as a superuser, and on MySQL an account with
`SELECT` on the databases reads the same one as `root`. Nothing that another role has
created runs with the query, whatever the `search_path` of the session is:

- The PostgreSQL text names the schema `pg_catalog` at each function, operator, type and
  relation. This was measured on PostgreSQL 14 to 19.
- MySQL calls its own function where a stored one has the same name.
- The DuckDB text names `system.main`, and the SQLite text `temp`, before each function
  that a macro or a view of the file could replace.

The text that an earlier release printed does not name them all, so print the query again.

SQLite keeps a view whose table, column or function is gone. The snapshot has it with no
columns, and the same goes for each view that SQLite lists after it. `draft` and `check`
report these views (`source_column_unrepresentable`) and go on with all other relations.
Drop or repair the view whose `SELECT * FROM NAME` fails, and take the snapshot again.
Beside a virtual table whose module your SQLite lacks, or in an attached file with a name
that a file before it has too, such a view can still fail the whole query with SQLite's error.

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
| Ordered columns and exact types | `format_type`, type oid and typmod, and the labels of an enum type in its order | `COLUMN_TYPE`, length, precision, scale, fractional digits, character set, `enum_duplicate` for label comparisons | `data_type`, precision, scale | declared type, generated |
| Not null | a valid NOT NULL constraint of a table (`convalidated`), but a NO INHERIT one of a table with inheritance children; never a view's or a foreign table's column, nor one of a table with a foreign table among its partitions or inheritance children; PostgreSQL 15 to 17 keep no such constraint, and there `attnotnull` of a table's column, but not where an inheritance child at any depth allows NULL | `IS_NULLABLE` on a base table. The snapshot has no view definition with which to prove a [plain projection](../execution.md#mysql-views) | `is_nullable` of a table column | `notnull`, a rowid alias (not `INTEGER PRIMARY KEY DESC`, which keeps NULL) and a WITHOUT ROWID key column |
| Collation | the column's, and the names of `pg_catalog` that a contract can declare for it: its own, and for `default` each of the database's provider, locale and ICU rules | the column's | none: DuckDB SQL compares bytes | none: SQLite SQL writes `COLLATE BINARY` |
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

`sqlite_file` reads a view, or a table, `STRICT` or not, that has no generated column and
no index with a `WHERE` clause or an expression key, named exactly as the
contract names it ([SQLite admission](sqlite-project-v1.md#admission)).
For another relation `draft` writes no entry and `check`
reports it, with the word the route reports: `source_object_mismatch`, or
`source_columns_mismatch` for a generated column. A snapshot does not say what a SQLite view
calls and which tables it reads, so only the route finds
[a view that it does not read](../execution.md#sqlite-views). A new shape leaves out a column that the view
computes when SQLite states no type, `BLOB` or `NUM`. Declare its field yourself.

A snapshot of PostgreSQL states the columns and the kind of a view and of a materialized view,
and not what a view calls: the routes name
[a view that they do not read](../execution.md#postgresql-views) when the query runs.
Nor does a clean `check` of a MySQL contract say that `mysql_rows` reads all of it. The route
refuses a table that is not InnoDB, which a snapshot does not state, and a query that
[reads](../execution.md#mysql-sources) a `VIRTUAL` generated column or a `TINYBLOB`, `MEDIUMBLOB`
or `LONGBLOB` column. `check` reports none of these.

## Other inputs

A catalog snapshot states the most, so take one where you can. `draft`
also reads these files, each recognized by its content and not by its name,
and `check --against` reads a snapshot only:

| Input | Recognized by | It states | Limits |
|---|---|---|---|
| Schema dump of `--dialect` | text that is not JSON | what the dump writes: tables, ordered columns and types, the labels of PostgreSQL's enum types, NOT NULL, keys, unique indexes, foreign keys, partitions and inheritance, collations | 16 MiB, 10,000 relations, 500,000 columns, 4,096 columns and 4,096 keys of a relation, 100,000 keys that partitions take from their tables, 16 schemas of a search path, 5,000,000 tables, keys and names that the statements which drop, rename, change a constraint or leave an index without a name pass over |
| `manifest.json` and `catalog.json` of dbt Core 1.12.8, both of one project | the `metadata` of a dbt artifact | the catalog's ordered columns and types; the project's tests as promises | 16 MiB each, 64 levels; PostgreSQL, MySQL and DuckDB |
| Arrow IPC file or stream | its first bytes | `duckdb` only: the columns, their types and which the schema calls not nullable | 1 MiB of schema metadata, 4,096 columns |
| Parquet | its first bytes | `duckdb` only: the columns, the type DuckDB reads each as and which the file calls `REQUIRED` | a footer of 16 MiB, 4,096 columns |

`pietto import convert --from` reads the same files but the artifacts of dbt: in a [new project](../import.md#give-the-keys-of-the-tables)
for the unique keys, the other columns and the collations of its tables, and with `--project` to
[draft the tables that the project does not have](../import.md#add-a-report-to-a-project).

A file over the 16 MiB of a text input is refused with
`snapshot_limit_exceeded`, JSON that is neither a snapshot nor a dbt
artifact with `snapshot_format_mismatch`, and any other file or a file over
another limit with `draft_input_not_admitted`, which names the line where a
dump cannot be read. Two inputs may describe one relation when the draft
takes the same facts from both. Key order, foreign key names and the
spelling of a type can differ. When comparing foreign keys, the draft uses
the [same rules as when resolving them](#draft) for the parent's schema
and table and for columns on both sides. The snapshot's MySQL
`lower_case_table_names` applies even when that file follows both dumps.
The order of columns within a key still matters.

For a PostgreSQL `Text` column, snapshots must agree on the first name in
`collation_names`, which the draft writes, and on the other names that
`check` accepts, in any order. An empty list in a snapshot means that no
name proves the collation. A schema dump leaves the names for `default`
open, so a snapshot of the same table can supply them in either input order.

On DuckDB the inputs must agree on whether a column can have fields, even
when the new shape leaves the column out. In a subquery, `customer.id` can
name a field of a local `STRUCT` column called `customer` and hide the
outer table of that name. A local `INTEGER` column cannot do that.

On DuckDB and SQLite only a dump states a column's collation. An input
that names a relation without its columns leaves them to the other. A
snapshot beside a dump of another database leaves the default collation
of the dump's tables unresolved. Two inputs describing an enum column
must agree on the ordered labels and on the PostgreSQL type name and
schema or the MySQL collation. A disagreement in either input order
gives `draft_input_mismatch`. When merging files, the draft names the two
inputs that supplied conflicting facts, in input order. For example, if
a snapshot gives no collation but two dumps give different ones for the
same column, the message names the dumps.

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
have such names too. The name that PostgreSQL gives an index over an
expression is not known, and no other name counts it. A `CREATE INDEX` or
`CREATE TABLE` with `IF NOT EXISTS` makes nothing where a table, a view or an
index of the schema has the name. The text does not always decide that: the
name can be one that the server gave to an index, or may have given to one over
an expression or to a partition's, or the index can be of a table that is
listed without its columns. Such a `CREATE INDEX` is listed as not read, and
such a new table without its columns. Not looked at are the names of sequences
and types, of the indexes that `LIKE` copies, of the constraints of an
inheritance child, and those that the server cut or gave before a table got a
new name. PostgreSQL makes one key of the equal keys of one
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
not `None` and a key, and `relationships`, of a model, a seed or a source, a
relationship; each is a promise in the review, since a test proves the rows of its last run and
the database enforces nothing. A test with a `where`, a `limit`, a
threshold or a `warn` severity, one on an expression, one that a project's
own macro replaces and every other test are counted in one review item.
The types are those the adapter reports, and a `numeric` that it reports
without a precision takes only a field that you declare. A model, seed, snapshot or source of
the manifest that the catalog does not list, since it was not built, is
one `source_relation_missing` item with their number, and the tests of
such relations are counted in another item. A catalog that lists a relation under another schema or name
than the manifest, as one of another target does, is refused with `draft_input_mismatch`. [`pietto import dbt`](../import.md#convert-a-dbt-project)
reads the same two files and converts the models too.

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
| | `numeric`, and one of any other digits | `pg_numeric` with `precision` and `scale` `null`, for a `Decimal(p, s)` field that you declare |
| | `timestamp`, `timestamp(p)` | `pg_timestamp`, `Timestamp`, with `fractional_seconds` `p`, or 6 where the type states none |
| | `timestamptz`, `timestamptz(p)` | `pg_timestamptz`, `Instant`, with `fractional_seconds` as for `timestamp` |
| | a type of `CREATE TYPE ... AS ENUM` | `pg_enum` with the type's `schema` and `name`, an [`enum`](../project-package.md#enum-storages) |
| MySQL | `tinyint`, `smallint`, `mediumint`, `int`, `bigint` | `my_tinyint`, `my_smallint`, `my_mediumint`, `my_int`, `my_bigint`, `Int`; for a new shape `tinyint(1)` is `my_bool01`, `Bool` |
| | the same `unsigned`, with or without `zerofill`; `year` | `my_utinyint`, `my_usmallint`, `my_umediumint`, `my_uint`, `my_ubigint`; `my_year`, `Int` |
| | `utf8mb4` `enum(...)` with labels proved distinct under its collation | `my_enum`, an [`enum`](../project-package.md#enum-storages) |
| | `utf8mb4` `varchar(n)`, `n <= 16383` | `my_varchar` with `length` `n`, `Text` |
| | `utf8mb4` `char(n)`, `n >= 1`; `tinytext`, `text`, `mediumtext`, `longtext` | `my_char` with `length` `n`; `my_text` with the column's bytes as `length`, `Text` |
| | `decimal(p, s)`, `double`, `date`, `json` | `my_decimal`, `my_double`, `my_date`, `my_json` |
| | `datetime`, `datetime(p)` | `my_datetime`, `Timestamp`, or an `Instant` field that you declare, which promises that the column holds UTC; with `fractional_seconds` `p`, or 0 where the type states none |
| | `timestamp`, `timestamp(p)` | `my_timestamp`, `Instant`, with `fractional_seconds` as for `datetime`; the draft adds the premise `session_time_zone` |
| | `tinyblob`, `blob`, `mediumblob`, `longblob`; `varbinary(n)`; `binary(16)` | `my_blob`; `my_varbinary`; `my_uuid_bytes`, `UUID` |
| DuckDB | `BIGINT`, `BOOLEAN`, `VARCHAR`, `DOUBLE`, `DATE`, `TIMESTAMP`, `TIMESTAMP WITH TIME ZONE`, `BLOB`, `JSON`, `DECIMAL(p, s)` with `p <= 38` | the Arrow storage of the type DuckDB exports to Arrow: `arrow_int64`, `arrow_bool`, `arrow_string`, `arrow_float64`, `arrow_date32`, `arrow_timestamp_us`, `arrow_timestamp_us_utc` (`Instant`), `arrow_binary`, `arrow_json_utf8`, `arrow_decimal128` |
| SQLite | a column of a table `sqlite_file` reads, of `INTEGER` [affinity](sqlite-project-v1.md#emission-contract-values), such as `BIGINT` | `sqlite_integer`, `Int`, `sqlite_bool01` for a `Bool` field, `sqlite_instant_integer_us` for an `Instant` field, or `sqlite_decimal_integer` for a `Decimal` field of at most 18 digits |
| | of `TEXT` affinity, such as `VARCHAR(10)` | `sqlite_text`, `Text`, `sqlite_date_text`, `sqlite_timestamp_text_us` and `sqlite_instant_text_us` for a `Date`, a `Timestamp` and an `Instant` field, or `sqlite_decimal_text` for a `Decimal` field of at most 18 digits |
| | of `REAL` affinity, such as `DOUBLE`; of `BLOB` affinity | `sqlite_real`, `Float`, or `sqlite_decimal_real` for a `Decimal` field of at most 15 digits; `sqlite_blob`, `Bytes`, or `sqlite_uuid_blob` for a `UUID` field; for a new shape no column without a type |
| | of `NUMERIC` affinity, such as `DATETIME`, `DATE`, `BOOLEAN` or `DECIMAL(10,2)` | `sqlite_timestamp_text_us`, `sqlite_date_text`, `sqlite_instant_text_us`, `sqlite_bool01` or `sqlite_integer`, for a field of that type; for a new shape a `Timestamp`, a `Date` or a `Bool` where the declared type says so, and else none |

The server routes compare the columns that a query reads with the PostgreSQL
and MySQL rows of this same table as an attempt opens
([execution](../execution.md#premise-verification)), and the
SQLite rows are the declared types `sqlite_file` admits, which reads the same table;
a test holds it to the other routes' own type codes and rules. PostgreSQL `real`, MySQL `float`, `time`, `bit` and `set` and
unsigned `decimal` and `double`, DuckDB `INTEGER` (DuckDB exports it as `int32`) and `UUID`
(exported as a string), and SQLite `ANY` columns have no storage yet.

A MySQL `tinyint` is an integer, and `BOOL` is another name for it. MySQL keeps
the width 1 of a column declared `BOOL` or `TINYINT(1)`, and only such a column
is a `Bool` in a new shape; every other one is an `Int`. The type that you declare decides for
both: an `Int` field gets `my_tinyint` also over a `tinyint(1)`, and a field that you declare
`Bool` gets `my_bool01` over any of them that is not `UNSIGNED`, which promises that the column holds only 0 and 1: of another
value `where stars` keeps the row and `where stars == True` does not.

A new shape leaves out a PostgreSQL `numeric` that states no digits, or others than a `Decimal` has, since the
catalog does not say which ones its values have; the review tells you to declare the field as `Decimal(p, s)` and to
draft again. The digits that you declare are a promise, listed in the review, that
[the SQL checks](../project-package.md#numeric-without-digits).

The `int_range` of a `my_ubigint` ends at 9223372036854775807, the greatest `Int`, and the review says
so: [a larger value fails](../project-package.md#mysql-integers) where a statement computes with it or
returns it.

## Draft

```text
pietto contract draft --project ROOT --dialect D --from FILE [--from FILE ...]
                      [--queries FILE ...] --emission-contract FILE [--module PATH]
                      [--replace NAME ...] [--write]
```

reads the project as `check --project` does (with `--module`, also one whose
`[sources]` select no `.pietto` file yet), every `--from` input of `D`
and the contract file when it exists, and prints a
`pietto.contract-draft.v1` document on stdout. Two inputs that describe
one relation so that a draft takes other facts from each, or the server
differently, are refused (`draft_input_mismatch`). So are two dumps of DuckDB
or SQLite with other collations for one text column: a draft takes none, but
[`pietto import convert`](../import.md) names it. `NOCASE` and `nocase` are one.

- **Entries.** Each project source whose connector is `D`'s and whose
  string names a relation of the inputs gets an entry: PostgreSQL and SQLite
  names match exactly (`sqlite_file` reads only the exact name, and a SQLite
  table whose name differs only in letter case is named in the review), MySQL
  names exactly unless `lower_case_table_names` folds them, DuckDB names
  ASCII case-insensitively. A string without a schema can match a table in
  any schema read. On PostgreSQL a dot can belong to either name. For
  example, both `"a.b"."c"` and `"a"."b.c"` give `postgres.table("a.b.c")`.
  A connector that still matches several tables after consulting the old
  entries is refused with `draft_relation_conflict`. The entry has
  the source's `selector`, the relation (PostgreSQL and MySQL from the
  catalog; SQLite `main` and the connector's name; DuckDB `arrow` and the
  key), the target's `scan`, one field per shape field in shape order,
  matched with a column by name (exactly on PostgreSQL; on the other targets
  ASCII case-insensitively when one column matches), or by the
  [name that a new module gives the column](#names-of-a-new-module), and written
  with the catalog's spelling, the source premises `row_domain_matches` and
  `read_only_object`, and with no contract file the target's statement
  premises and accepted release. A SQLite relation that `sqlite_file` does
  not read gets no entry.
- **Representations.** The field's logical type picks its storage from the
  type table; its `nullable` is the field's. `int_range` is the storage's
  full range, a Text `max_characters` the column's length (MySQL `varchar`)
  or the type's largest value (PostgreSQL 1,073,741,823, DuckDB 2,147,483,647,
  SQLite 1,000,000,000), and the Text `encoding` and `padding` are the target's.
  The `collation` is the column's own on PostgreSQL and MySQL
  ([what it changes](../project-package.md#text-collation)). For `default` it is a
  collation of `pg_catalog` with the database's provider, locale and ICU rules,
  such as `en_US.utf8` in a libc database with the locale `en_US.UTF-8`, and
  `default` where `pg_catalog` has none.
- **Kept entries.** With a contract file, its environment and every entry
  stay as they are, but for the sources each `--replace NAME` names, which are
  drafted again in place, also when the old entry no longer reads because the
  shape changed. Each field keeps the
  [column that the old entry names](#the-column-of-a-field). Any other entry that does not read refuses the draft; name
  each source whose shape changed. The entry of a source that is gone must be
  deleted by hand. A source without an entry gets a new one at the end.
- **Replacing an entry.** On PostgreSQL and MySQL, when the connector still
  names the old entry's schema and table, the draft keeps that pair. If
  the inputs have only other matches, the draft reports
  `draft_relation_conflict` and writes nothing. For example, if
  `postgres.table("orders")` reads `sales.orders` and only `archive.orders`
  remains, even a repeated `--replace orders --write` leaves the contract
  intact. The same rule protects `"a.b"."c"` if only `"a"."b.c"` remains.
  On MySQL, the old server may have ignored ASCII letter case. The contract
  records the table it chose, but neither the original connector spelling
  nor that server's setting. A difference in ASCII case alone in the table
  name, the schema or both cannot establish a rename. For example,
  `mysql.table("Orders")` may have read `sales.orders`. A case-sensitive
  snapshot or schema dump with only `archive.Orders` now gives a conflict.
  So does `mysql.table("Sales.Orders")` with only `Sales.Orders` in that
  input and the same old entry. The current input's case rules still decide
  which tables the connector matches and whether they are the same table.
  To select the other table, change the connector to name it explicitly,
  for example `mysql.table("archive.Orders")`, edit the entry's `relation`
  or remove the entry before drafting again.
  When the connector matches no table at all, the draft still reports
  `source_relation_missing` and omits the entry.
- **A new module.** `--module PATH` names a new project-relative `.pietto`
  file that the project selects: its `[sources]` include it and exclude it
  not, through no linked directory, or the draft is refused with
  `output_path` (a package-root project selects only the modules its
  manifest lists). In a project without a `.pietto` file it needs a new contract
  file too, since an old one describes sources that are gone. For each relation
  of the inputs that no source names,
  but a SQLite relation `sqlite_file` does not read, it declares a shape
  (the PascalCase of the source's name) with a field per column that has
  a storage (`T | None` unless the catalog proves the column not null),
  the primary key as `<source>_key = unique(...)` and each other proven
  key by its own name, or as `<fields>_key` where that is no Pietto name
  or a field or key of the shape has it, a `source` of the relation's name with
  the target's connector, and for each foreign key between two of its relations
  `relationship <Child><Parent>(child: Child, parent: Parent): child.a ==
  parent.b and ...`, with an `export` line; two foreign keys of one table
  to one parent are named `<Child><Parent><Fields>`, after the PascalCase
  of each key's fields, and two that join the same columns are one
  relationship. The draft resolves each foreign key across all `--from`
  inputs, before `--queries` limits the module. It pairs columns in the
  order of the key. Names follow the rules for entries above, except that
  SQLite matches a table in `REFERENCES` without regard to ASCII letter case.
  For example, a SQLite key naming `Parts("ITEM CODE")` can refer to
  `parts` and its column `Item Code` in another file. If the parent or
  any column has more than one match, the draft lists
  `relationship_unproven` and leaves the relationship out.
  Columns whose types Pietto does not compare, such as Text with Int, get
  no relationship. On SQLite, `REFERENCES p` uses the
  primary key of `p`. A reference to an empty column name, `REFERENCES p("")`,
  gets no relationship because the shape leaves that column out.
  A module over the parser's limits
  of 1,048,576 bytes and 200,000 tokens refuses the draft with
  `draft_input_not_admitted`: limit it with `--queries`. A name that no
  declaration can have, or that another one has, becomes
  [another name](#names-of-a-new-module). On DuckDB two relations of one name in
  two schemas have one Arrow key, and refuse the draft with
  `draft_relation_conflict`: limit it to one of them.
- **Enums.** A new module declares an `enum` for each PostgreSQL enum type of its columns, with the type's name,
  as `Mood` for `app.mood`, and for each MySQL `ENUM` column, with the names of the table and the column,
  as `PersonMood`, by the [same rules](#names-of-a-new-module) where that is no Pietto name. The labels stand in the order of the database. A type with a label that no `enum` can declare, such as
  `in progress`, gives a `source_column_unrepresentable` item with the way to read it as a `Text`, also where a shape of yours has the
  field. A dump's `ALTER TYPE ... ADD VALUE` and `RENAME VALUE` are read; after any other
  change of the type, but for its owner, its columns are left out. For a field that you declare, the entry gets the
  labels of the database, also where your `enum` has others: `emit-sql` then says `enum_labels_mismatch`. A PostgreSQL snapshot
  that the query of an earlier release made has no labels. The item of such a column says to take a new one.
  The current PostgreSQL query writes `enum_labels` for every column, with `null` where
  the type has no labels. An array must contain at least one label and cannot have duplicates or nulls.

  The MySQL query writes `enum_duplicate` for each column. It compares the labels of a
  `utf8mb4` `ENUM` under the column's own collation when the query knows that collation,
  `max_characters` is 1 through 255 and the labels contain only ASCII letters, digits and
  underscores. Otherwise it writes `null`. An empty array means that all labels differ.
  For the first group of equal labels in declaration order, the array gives the first and
  last positions in that group, counting from one. An array describes only the comparison.
  For example, `enum('','a')` and `enum('1','01')` give `[]` under `utf8mb4_0900_ai_ci`,
  and `enum('1a','1A')` gives `[1,2]`. The labels still have to be Pietto names to declare
  an `enum`. The reader rejects an array that contradicts the column width or label positions
  and accepts older snapshots without this member.

  For the ASCII names of an `enum`, a dump or older snapshot suffices with `utf8mb4_bin`,
  `utf8mb4_0900_bin`, `utf8mb4_0900_as_cs`, `utf8mb4_general_ci` or `utf8mb4_0900_ai_ci`.
  The last two agree on these names and are the two possible defaults of an explicit
  `CHARACTER SET utf8mb4` in a dump. For other collations take a new snapshot. Without a proof,
  `draft` leaves the column out and `check` reports `source_column_type_mismatch`. The execution
  route obtains its own evidence even under `verify="trust"`.
- **What a new shape leaves out.** Where one catalog type is the storage of
  two logical types, the shape has the first of the [type table](#types):
  SQLite `TEXT` is `Text` and `INTEGER` is `Int`, also for a date, a flag or a
  decimal number; write the other type by hand. A SQLite column of `NUMERIC` affinity has
  the type that its declared one names, and `DECIMAL(10,2)` or `NUMERIC` no field. A NOT NULL that the catalog does not prove
  for every row, as on a PostgreSQL parent whose children need not have it,
  gives `T | None`. The snapshot of DuckDB has a table's constraints but not
  its `CREATE UNIQUE INDEX` indexes; write such a key by hand. Every column,
  key and foreign key that the snapshot has and the module leaves out is in
  the review.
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
  the draft with `draft_input_not_admitted`. So does a carriage return within a
  `--` comment on DuckDB, which ends the comment there: save the file with LF or
  CRLF line ends. The limits are 1 MiB a file,
  10,000,000 output columns over all files and, a statement, 10,000 tokens,
  128 joins, and in one FROM 128 with its commas, 50 nested levels and 100,000
  output columns, to which NATURAL and USING add each pair of columns that they
  compare. An existing source's entry has its shape's fields, whatever the
  queries read.
- **`--write`** writes the contract, two spaces a level, and the module, which
  must not exist, and creates the directories of either that are missing. A
  contract that would exceed 1 MiB that way, which nothing
  reads, is written on one line instead, and refused if it still exceeds it.
  `--write` also refuses a contract that changed since it was read and a path
  that leaves the project root. Of two drafts that write one contract at the same
  moment, the second is refused. Windows, and a file system without locks, cannot
  tell: run them one after the other there. Do not lock the contract yourself, as in
  `flock contract.json pietto contract draft ...`: the draft is then refused too. Lock
  another file, since each draft replaces the contract. The command lists the paths it wrote
  in `written`; without `--write` nothing is written.

### Names of a new module

A name of the catalog that is a Pietto name stays. Any other gets one, which the
review lists as `source_name_mapped`; the contract holds the exact name of the
table and the column, and the SQL reads that.

| In the database | In the module |
|---|---|
| Table `app."User"` with the column `"Unit Price"` | `shape User`, `source user`, the field `unit_price` |
| Column `größe` | `gr_e` |
| Columns `"Unit Price"` and `"unit-price"`, in this order | `unit_price` and `unit_price_2` |
| Table `select`, column `exists` | `source select_`, the field `exists_` |
| Table `2024 sales` | `shape _2024Sales`, `source _2024_sales` |
| Table `date` | `shape DateRow`, `source date` |
| Tables `eu.orders` and `us.orders` | `shape Orders` and `shape Orders_2`, `source orders` and `source orders_2` |

- ASCII capitals become small letters, and each run of characters other than
  letters of ASCII, digits and `_` becomes one `_` between the rest. A leading
  digit gets a `_` before it, and a keyword one after it. A field can have the
  name of most keywords, such as `type` and `order`. Where nothing is left the
  name is `field` or `relation`.
- A name that is taken gets `_2`, `_3` and so on, in the order of the catalog. A
  name that stays is taken first. Every column counts, also one that the shape
  leaves out or that no query of `--queries` reads, so the queries change no
  name. Adding or dropping a column can change a name. For example, `语文`
  and `英语` get `field` and `field_2` if both names are free. Numbering skips
  names already taken. With columns `id`, `field_2`, `语文` and `英语`, the
  original `field_2` keeps its name and `英语` gets `field_3`.
- A source whose name is that of its shape, as for a table `User`, takes the
  small letters. A shape that would have the name of a built-in type gets `Row`;
  `Duration` and `Instant` do only where a field of the module has the type,
  since a declaration of the name replaces it.
- An enum of PostgreSQL whose name is taken gets the name of its schema before it, as
  `AppMood`, and then a number; one of MySQL gets a number.
- To use another name, change it in the module and in the contract, where `name`
  is the field and `column` the column. No draft renames a source or a field
  that exists.
- A MySQL table whose name or schema contains `.`, `/` or `\` or ends in ASCII
  whitespace, and a SQLite table whose name is empty, has a `.` or starts
  with `sqlite_`, have no source. The review lists them as
  `source_identifier_unrepresentable`. A shape leaves out a SQLite column
  whose name is empty.

### The column of a field

- An entry that is drafted again, by `--replace` or the
  [quick fix](../editor-lsp.md) of an editor, keeps the column of each field that
  the shape still has, whether you or a draft chose it, and whatever columns
  the table has gained. Where the table no longer has that column, the field is
  left out (`source_column_missing`), also when another column has the field's
  name by now. Write the new column into the entry by hand.
- When the connector names another table than the entry, the entry counts only
  for the columns that the new table has too. The other fields are drafted as
  fields that no entry describes. The old column still counts if the entry
  lacks a `relation`, `namespace` or `name`, or the target cannot use the old
  namespace or name. Only a valid name can identify a different table, even
  when that table is gone. MySQL rejects a database, table or column name
  ending in ASCII whitespace (U+0009 through U+000D or U+0020). A tab inside
  the name or a non-breaking space (U+00A0) at the end is valid.
- A field that no entry describes reads the column of its own name. Without one,
  it reads the column that gets the field's name by the rules above, as a field
  `order_date` that you add for `Order Date`; the review lists it as
  `source_name_mapped`. That is so only where one column of the table alone
  would get the name, and the column's name has an ASCII letter or digit. In any
  other case the field is left out: write its column into the entry by hand.
- No two fields read one column. A new field `net` is left out while the entry
  gives the column `net` to the field `amount`, and the `note` names both fields.
  Each item identifies its own field. The review summarizes long lists,
  counting every name it omits. Only the first note spells out a long name
  of the field that takes priority. That field can still fail the type check.
  If two fields name a column with the same spelling, the entry cannot be read.
  The draft counts all entries of that source, including fields since removed
  from the shape, and looks up each remaining field of the pair by its own
  name. A record whose `name` is missing, empty or invalid as a shape field
  (such as `no.such`) cannot repeat a mapping. If two fields use
  different spellings of the same column, as with `Net` and `net` on DuckDB,
  the draft leaves both out.
- A field for which a contract names two columns, as after a merge that kept both
  sides, is left out, and the `note` names the columns. All entries count. A repeated
  spelling still counts when another entry uses a different case for that field.

The document is `{"format", "ok", "dialect", "diagnostics", "errors",
"contract", "module": {"path", "source"} | null, "review": [...],
"written": [...]}`. Each `review` item is `{"detail", "source": {"module",
"name"} | null, "relation": {"namespace", "name"} | null, "field", "column",
"related", "note"}`: what the draft could not take from the inputs, or
drafted as a promise.

| Detail | The draft |
|---|---|
| `ddl_statement_not_admitted` | read a schema dump past statements of this kind, which state nothing that the draft takes, or left out a foreign key that they may have dropped |
| `server_version_mismatch` | read the snapshot of a PostgreSQL or MySQL server of another release than the contract names |
| `source_relation_missing` | found no relation for the source; it writes no entry. Or found a query that reads a relation no input has, or dbt relations that the catalog does not list |
| `source_object_mismatch`, `source_columns_mismatch` | found a SQLite relation that `sqlite_file` does not read; it writes no entry, and a new module declares no shape for it |
| `source_column_missing` | found no column for the field, or none that is [its own](#the-column-of-a-field), which the `note` says (`related`, on the document's first such item of each relation only: the relation's columns that an entry with a missing column does not map, in ordinal order); the field is left out. Or found a query that reads a column no input has |
| `source_name_mapped` | gave a table or a column [another name](#names-of-a-new-module), which the `note` says |
| `source_identifier_unrepresentable` | found a table that no source of the target can name; a new module declares no shape for it |
| `source_column_type_mismatch` | found a column whose type describes another logical type than the field's; the field is left out. For a column that only an `Instant` describes, such as a MySQL `TIMESTAMP`, the note says to declare one |
| `source_column_unrepresentable` | found a column type, or a field type, that no storage describes; the field is left out. A new shape has one such item for a relation's columns of one type, with the columns in `related`. Or found a relation whose columns the input does not state; it writes no entry |
| `source_null_unproven` | wrote a field that is not `None` over a column the catalog does not prove not null; a dbt catalog proves none |
| `source_key_unproven` | found no valid key of the catalog among a shape key's columns, or left a key out of a new shape; or the input states no key, or may leave out rows that a key does not cover |
| `source_collation_mismatch` | wrote the target's binary collation for a Text column whose own no contract can name: one outside `pg_catalog`, or a nondeterministic one |
| `source_domain_unproven` | wrote a range or length that is the storage's widest, the digits of a field over a `numeric` that states none, or a `bool01` or `finite_float` domain the column type does not enforce |
| `premise_unproven` | wrote a premise, a promise about the rows or the session; or kept a `session_time_zone` that a MySQL `TIMESTAMP` column does not take; or a dbt test as a promise, or found dbt tests that it does not read as one, or wrote the columns of a file as those of all data under its name |
| `relationship_unproven` | A relationship rests on a foreign key that may fail for some rows, a dbt test or a query join. The draft also reports a relationship it omits because the parent or a column is missing or ambiguous, the key leaves the module, or Pietto cannot compare the column types |

## Check

```text
pietto contract check --project ROOT --emission-contract FILE --against SNAPSHOT [--format {text,json}]
```

reads the project, its contract (as project `emit-sql` reads it) and a
snapshot of the contract's target (another target's snapshot is
`snapshot_dialect_mismatch`), and reports, entry by entry, what the contract
states that the snapshot does not show, finding each `column` exactly as the
routes read it, and what no longer fits the project's shapes and connectors,
with the words of `emit-sql`'s blockers. It exits 0 when there is
nothing to report, 1 with findings and 2 on an input error. `--format json`
prints `{"format": "pietto.contract-check.v1", "ok", "dialect", "contract",
"snapshot", "diagnostics", "errors", "findings": [...]}` with items of the
review shape; the text format prints one line per finding, which ends with the
`related` columns of a `source_column_missing`.

| Detail | The snapshot, or for `contract_...` the project, shows |
|---|---|
| `server_version_mismatch` | a PostgreSQL or MySQL server of another release than the contract names |
| `source_relation_missing` | no relation of the entry, or a DuckDB key in two schemas (the relations named on the key's first such finding only) |
| `source_object_mismatch`, `source_columns_mismatch` | a SQLite relation that `sqlite_file` does not read; the entry's fields are not checked |
| `source_column_unrepresentable` | no columns of a SQLite view, since SQLite cannot compile it or [another view](#the-catalog-query); the entry's fields are not checked |
| `source_column_missing` | no column of a field (`related`, on the document's first such finding of each relation only: the relation's columns that an entry with a missing column does not map, in ordinal order); it never guesses a rename |
| `source_column_type_mismatch` | a column type the contract's storage does not describe |
| `source_enum_labels_mismatch` | an enum column with other labels than the entry's, or with another order of them |
| `source_null_unproven` | no valid NOT NULL behind a field that is not `None` |
| `source_key_unproven` | no valid, complete, expression-free key among a shape key's columns (on MySQL, never for a key with a `Float` field) |
| `source_collation_mismatch` | a Text column whose collation the contract does not name. The execution routes prove the [same names](../execution.md#premise-verification) |
| `contract_field_missing` | a shape field the entry does not describe |
| `contract_nullability_mismatch` | a shape field that can be `None` where the entry's `nullable` is `false`, or that cannot where it is `true` |
| `contract_storage_mismatch` | a shape field whose type the entry's `storage` or `domain` does not fit, as after a change of the type; on PostgreSQL and MySQL only where `nullable` agrees, since their SQL stops at the first |
| `enum_labels_mismatch` | a shape field whose `enum` has other labels than the entry's, or another order of them |
| `contract_relation_mismatch` | (DuckDB, SQLite) a connector that names another relation than the entry; a PostgreSQL or MySQL entry may name any relation |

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
`emission_contract_schema`: change its `release` first. A snapshot of a
PostgreSQL or MySQL server of another release gives one `server_version_mismatch`
in both reports, which names that release: the draft still writes the accepted one,
and no execution route takes the other server.
