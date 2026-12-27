### Draft and repair a contract entry from the editor

`pietto.toml` can name the emission contract and the catalog snapshot of each
database family that a project targets, and `pietto lsp` uses them where a
`source` is declared:

```toml
[contract.postgres]
emission_contract = "contracts/postgres.json"
snapshot = "snapshots/postgres.json"
```

- **Quick fixes.** On a `source` whose connector belongs to the family, `Draft
  the contract entry from snapshots/postgres.json` writes the entry that
  `pietto contract draft` writes, and creates the contract file when there is
  none. When the database or the shape changed, or on DuckDB and SQLite the
  connector, `Update the contract entry` drafts the entry again. The server
  checks each result as `pietto contract check` does before it offers it. If
  the shape and the database still disagree, the title names what the check
  finds, and if the entries of other sources still do not read, it names them.
  An update keeps the column of each field, and one that would undo a relation chosen
  by hand is not offered:
  after a PostgreSQL or MySQL connector changed, use `pietto contract draft
  --replace NAME` while the snapshot still has the old table, with a `--replace`
  for each entry that does not read.
- **Several quick fixes in a row** need no save between them in an editor that
  accepts new registrations, as VS Code does, on Windows with the server in
  WSL too: the server asks it for the text of the open contract. That text counts
  also after one edit of several files, such as a search and replace. In any other
  editor, save the contract before the next quick fix.
- **Hover** on a source shows the snapshot's columns with their types, whether
  each can hold NULL, and the keys.
- **`[contract]`** holds only `[contract.postgres]`, `[contract.mysql]`,
  `[contract.duckdb]` and `[contract.sqlite]`, each with the optional keys
  `emission_contract` and `snapshot`, in a `schema_version` 2 or 4 project.
  Another family or key is `config_schema`, and a value that is no normalized
  project-relative path is `project_path`.

`pietto contract check` now also reports an entry that no longer fits the
project, with the words of the `emit-sql` blockers:
`contract_nullability_mismatch` and `contract_storage_mismatch` after a change
of a field's type, and on DuckDB and SQLite `contract_relation_mismatch` when
the source names another table. `pietto contract draft --replace NAME` also
drafts an entry again that no longer reads because its shape changed.

The server reads the files when it is asked, never through a symbolic link,
connects to no database and writes nothing: the editor applies the edit. The
quick fixes and the hover are alpha, as the other editor features are; see
[contract help](../spec/lsp-editor-facts-v1.md#contract-help) and
[the contract table](../spec/pietto-config-v1.md#contract-table). Of the
commands only `pietto package update` reads `[contract]`, for its report. The
others still take `--emission-contract` and `--against`, and `emit-sql
--project` still requires `--dialect`.

**Compatibility.** The `initialize` answer adds `"codeActionProvider": true`.
`[contract]` was `config_schema` in every schema before, and still is in
schema 1 and 3.
