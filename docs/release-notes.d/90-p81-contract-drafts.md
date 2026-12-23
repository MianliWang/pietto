### Draft and check emission contracts offline

A contract for an existing database had to be written by hand, and a stale
one surfaced only when the SQL ran, as a PostgreSQL error that named no
column. The new `pietto contract` commands draft and check contracts
without Pietto connecting to anything:

```sh
pietto contract snapshot-query --dialect postgres --schema app > snapshot.sql
PGCLIENTENCODING=UTF8 psql -X -At -v ON_ERROR_STOP=1 -f snapshot.sql > catalog.json
pietto contract draft --project . --dialect postgres --from catalog.json \
    --emission-contract contract.json --write
pietto contract check --project . --emission-contract contract.json --against catalog.json
```

- `snapshot-query` prints one read-only catalog query for PostgreSQL 18.6,
  MySQL 8.4.12, DuckDB 2.0.1 or SQLite 3.53.1. Your own client runs it (its
  `--help` gives each client's line, which asks for UTF-8); its one JSON
  value is a `pietto.catalog-snapshot.v1` snapshot of the relations,
  ordered columns with exact types, collations, validated NOT NULL, keys,
  foreign keys and server settings.
- `draft` writes a complete contract entry for each project source whose
  connector names a snapshot relation, keeps the entries of an existing
  contract unless `--replace` names them, and with `--module PATH` declares
  a shape, source, keys and relationships for every other relation. What
  the snapshot cannot show it drafts in its safe form, the storage's full
  range or the type's longest text, and lists every such member, each
  promise and each column it cannot describe in the `review` list of its
  `pietto.contract-draft.v1` document. It drafts a column only as the routes
  read it: PostgreSQL `timestamp(6)`, not `timestamp`; on SQLite only a
  `STRICT` table without a generated column or an index with a `WHERE` clause
  or an expression key, named exactly. On the TPC-H schema of each target
  the draft verifies the same queries as the hand-written contract, with the
  same SQL, and differs from it only in reviewed ranges and lengths.
- `check` reports, field by field, a relation or column the database no
  longer has (with the relation's unmapped columns, never a guessed
  rename), a type the storage does not describe, a NOT NULL, key or
  collation the catalog does not prove, and a shape field the contract
  leaves out, as a `pietto.contract-check.v1` document or text lines; the
  line of a missing column ends with the unmapped ones. It exits 1 with
  findings.

The commands and their documents are [kept alpha](../spec/compatibility-policy-v1.md#alpha-surfaces);
see [offline contracts](../spec/contract-snapshot-v1.md). Types without a
storage kind yet, such as PostgreSQL `real` and `timestamptz` and MySQL
`float` and `timestamp`, are listed for review and left out of the draft.

**Compatibility.** The main parser's usage, help and invalid-choice texts
list the new `contract` command; exit codes are unchanged. Project
JSON v2 error objects of the new commands add the kinds
`snapshot_format_mismatch`, `snapshot_dialect_mismatch`,
`snapshot_limit_exceeded`, `draft_input_mismatch` and
`draft_relation_conflict`.
