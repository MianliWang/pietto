# Review SQL writes and migrations offline

Use `review-effects FILE DIALECT` on one legacy script before choosing what to
migrate. Choose `postgres`, `mysql`, `duckdb` or `sqlite`. Run the experimental
Linux tool from the Pietto checkout. It reads one file, prints JSON, leaves the
original intact and creates no project. It never connects to a server, runs
SQL, invokes a migration runner or follows a file path embedded in SQL.

```sh
work=$(mktemp -d)
cat > "$work/move.sql" <<'SQL'
BEGIN;
WITH moved AS (DELETE FROM app.orders WHERE archived RETURNING id)
INSERT INTO history.orders SELECT id FROM moved;
COMMIT;
SQL
cargo run --quiet --locked --manifest-path tools/pietto-review/Cargo.toml \
    --bin pietto-import -- review-effects "$work/move.sql" postgres
```

The second statement has two potential writes. Its `effect.target` names
`history.orders` and `effect.ctes[0].effect.target` names `app.orders`. Keep
both operations together for review. Confirm the predicate, destination
columns, triggers and transaction behavior in the original system. Avoid
turning the final `SELECT` into a standalone read. For ordinary read candidates
see the [query import guide](../../docs/import.md).

## Read the report

- Compare `bytes` and `sql_sha256` with the exact source you reviewed. Keep
  the report private. Names and aliases can disclose sensitive identifiers.
- `parsed_unbound` means sqlparser parsed the full script using the requested
  dialect profile. The parser may accept syntax the selected server version
  rejects. Check each `statements` entry against the original SQL. Ordinals,
  lines and columns start at 1. A byte order mark at the start of the file has
  no column. The end coordinate is exclusive. Statement
  spans exclude adjacent whitespace, comments and separating semicolons.
- `effect.kind` describes syntax. `impact` flags a potential area of change.
  Inspect nested CTEs, sources, set branches, view definitions and wrapped
  statements too. Their textual order makes no guarantee about evaluation.
  A query or function call can write data. Binding, read-only status, affected
  rows and transaction outcome stay `unknown`. Execution stays `not_run`.
- Names use ordered identifier segments with `name` and `quote`. A quoted
  `"a.b"` is one segment. Resolve case, namespace and aliases with the actual
  catalog. A null target, an unknown action or an unsupported statement needs
  manual review. Never assume such a statement has no effect.
- `evidence` records explicit table factors, CTE blocks and set operations in
  the traversed syntax. Names can include aliases, CTE references and write
  targets. Check the original expressions, views, policies, grants, implicit
  inputs and source boundaries separately. Even zero unresolved shapes leave
  complete lineage unknown.

## What to check in the original

| Observed syntax | Next check |
| --- | --- |
| `INSERT`, `UPDATE`, `DELETE` | Check replace, overwrite, conflict actions, filters, keys and returning values. `where_present` only records the presence of a clause. `ignore` is true for `INSERT IGNORE` and `INSERT OR IGNORE`. `conflict` is `unknown` for `INSERT OR ABORT`, `OR FAIL` and `OR ROLLBACK`. An `UPDATE` with one of these four words, or a MySQL `UPDATE` or `DELETE` with `IGNORE`, `LOW_PRIORITY` or `QUICK`, is reported without it. Look for them in the original: with `IGNORE` a row that breaks a key or a `CHECK` is skipped without an error, and MySQL stores another value where one does not fit its column. |
| Joined updates and multi-target deletes | Resolve each `assignment_targets` entry or `target_aliases` name against its scope. Joined updates keep a null target. A tuple assignment keeps its columns grouped. |
| `MERGE`, `TRUNCATE`, `COPY`, `SELECT INTO` | Inspect each merge condition, identity reset, cascade and transfer destination. Only plain PostgreSQL identifier destinations of `SELECT INTO` are named. COPY file or program arguments are omitted. |
| `CREATE TABLE`, `ALTER TABLE`, `RENAME TABLE`, `DROP` | Compare every name and ordered alteration with a schema snapshot. Review defaults, constraints, dependencies, data loss and rollback manually. Unclassified alterations stay in place as `unknown`. |
| Views, indexes and triggers | Inspect the owning table, view definition or index definition and any deferred actions. Inline trigger statements appear under `deferred_body` when available. External trigger functions require separate review. |
| Transactions, savepoints, locks, grants and revocations | Check isolation, implicit commits, privileges, lock scope and error handling on the actual deployment. A written rollback cannot establish that an operation is reversible. |
| `PREPARE`, `EXPLAIN`, `EXECUTE`, `CALL`, procedural or unfamiliar forms | Review the wrapped command, dynamic SQL and external code separately. `analyze_present` includes explicit `ANALYZE FALSE` and gives no execution guarantee. |

For an ordinary INSERT, compare the ordered `columns` with the schema.
An empty list leaves the physical mapping unresolved. For direct VALUES,
`values_widths` counts the expressions in each row. A mismatch with an
explicit column count or between rows sets `width_mismatch_observed`.
A false value gives no assurance about types or whether the target accepts
the statement. `returning` records the presence of a RETURNING clause.
The report withholds literal values.

## When review stops

Exit 2 with a JSON error on stderr indicates a command or input failure.
Use a regular UTF-8 `.sql` file up to 64 KiB. Symlinks and parent traversal
are rejected. Exit 0 means a report is available. Always inspect `status` and
`issue` before using its entries.

An empty script, tokenizer or parser failure, a missing statement boundary,
a recognized `COPY FROM STDIN` payload or a parser limit produces
`status: unknown` and an empty statement list. Statement errors include the
ordinal and starting position when known. A boundary error also points to
the unexpected token. File-wide checks can fail before any statement is
parsed. They exclude NULs, template opening markers, conditional comments and
optimizer hint markers even inside strings. The one exception is the
[hint](../../docs/language.md#mysqls-optimizer-switches) that Pietto writes into
each MySQL query, byte for byte: it chooses how the server computes the rows and
not which rows are right, and every command reads the query as if it were absent.
DuckDB ends a `--` comment at a carriage return, and the parser reads on to the end of
the line. A DuckDB file with a carriage return inside such a comment stops with
`sql_conditional_comment`: save it with LF or CRLF line ends. The shared parser limits the
whole file to 2,048 non-whitespace tokens, 32 JOIN keywords, 32 open brackets and a
parser recursion limit of 128. Review unsupported scripts in their original
toolchain, keeping delimiters, transaction boundaries and raw bytes intact.
