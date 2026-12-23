### Draft contracts from schema dumps, dbt, Arrow and Parquet files

`pietto contract draft --from` read only a catalog snapshot, which someone
with access to the database had to take. It now also reads files that state
a part of one, each recognized by its content:

- a schema dump of `--dialect`: `pg_dump --schema-only`,
  `mysqldump --no-data --databases`, DuckDB's `EXPORT DATABASE`, SQLite's
  `.schema`, or DDL written by hand in the same words;
- `manifest.json` and `catalog.json` of dbt Core 1.12.8, named together,
  whose `not_null`, `unique` and `relationships` tests become promises;
- for `duckdb`, an Arrow IPC file or stream, or a Parquet file. No PyArrow
  and no extra is needed.

```sh
pg_dump --schema-only shop > schema.sql
pietto contract draft --project . --dialect postgres --from schema.sql \
    --queries reports.sql --emission-contract contract.json --module tables.pietto --write
```

The new `--queries FILE` option limits the new module to the tables and
columns that your SELECT statements read and proposes a relationship for
each join on a key. What an input leaves open is in the review: the columns
of a view, a collation that the database decides, the statements of a dump
that are not read (`ddl_statement_not_admitted`), each dbt test and each
join. A dump of the TPC-H schema drafts the same contract as the snapshot of
its database on all four targets.
See [offline contracts](../spec/contract-snapshot-v1.md#other-inputs).

**Compatibility.** These are alpha surfaces. The error kind
`draft_input_not_admitted` is new, and a `--from` file that is neither JSON
nor a schema dump now has it in place of `snapshot_format_mismatch`. The
first line of a drafted module and the notes of a relation that no input has
say "input" where they said "snapshot", since the file may be another one.
A new module's review has one item for the columns of one type that a shape
leaves out, with the columns in `related`. A key whose name is a keyword or
a field of the shape is named after its columns, and columns whose types
Pietto does not compare get no relationship: such a module did not check
before. A module over the parser's limits is refused.
A DuckDB or SQLite constraint that spells a column in another letter case
than the table keeps its key and its relationship.
The wheel links two more crates, `sqlparser` 0.64.0 and `log` 0.4.35.
