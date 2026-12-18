# Review and approve one SQL conversion

Use this Linux experiment when a person wants to inspect the exact
output before creating a review project. It handles one plain SQL query
with the same [conversion limits](IMPORT.md#check-the-limits) as the
manual converter for the selected target. It never connects to a database,
runs SQL or dbt, invokes a shell, edits an existing project or switches
consumers.
It cannot apply a patch, a dbt model or arbitrary instructions.

Keep the approval command under human control. An assistant may suggest
a proposal. A trusted operator must independently inspect the proposal
and decide whether to apply it. The digest binds bytes and a destination.
It cannot authenticate a person or prove that someone read the proposal.
Anyone with shell access as the same user could run both steps. Keep
write access away from automated reviewers. The review skill and MCP
adapter have no approval operation.

## Pick one target

Use the same suffix for all three commands and supply that target's
contract. The first argument after the SQL file selects the database or
namespace. These values match the [example projects](../../examples/projects).

| Target | Preview | Apply | Verify | Example database or namespace |
| --- | --- | --- | --- | --- |
| PostgreSQL | `propose-postgres` | `apply-postgres` | `verify-postgres` | `warehouse` |
| MySQL | `propose-mysql` | `apply-mysql` | `verify-mysql` | `app` |
| DuckDB | `propose-duckdb` | `apply-duckdb` | `verify-duckdb` | `arrow` |
| SQLite | `propose-sqlite` | `apply-sqlite` | `verify-sqlite` | `main` |

For [PostgreSQL parameters](IMPORT.md#postgresql-parameters), append the
same `--parameter-types` list after the output directory for `propose-postgres`
and after the digest for `apply-postgres`. Inspect `parameter_types` in
`approval.json` against the original caller's binding types. The digest
binds these declarations. Keep actual parameter values out of the proposal.

For a [MySQL amount total](IMPORT.md#mysql-joins-and-totals), append
`--assume-unique entries.seq` after the output directory for
`propose-mysql` and after the digest for `apply-mysql`. Substitute the
actual logical source and field. Check the mapped physical column in
both `review.json` and `approval.json` against independent evidence of
uniqueness. The digest covers the assumption. Changing it requires a
fresh proposal. `verify-mysql` takes the directory and digest as usual
and cannot establish that the rows satisfy the assumption.

The example below uses PostgreSQL. Each target has its own supported
query forms. Changing the target requires a new proposal.

## Preview

[Build the tools](README.md#build-and-test) and run this example from
the checkout root. Keep the same binary, paths and shell for all steps.
Choose a private output parent owned by the current user, outside
the source directory and existing projects. Use an idle local filesystem
with ordinary files. Avoid symlinks, hard-linked inputs and parent
traversal. Reserve names beginning with `.pietto-` for internal use.

```sh
tool=tools/pietto-review/target/debug/pietto-import
work=$(mktemp -d)
mkdir "$work/legacy"
mkdir -m 700 "$work/reviews"
sql="$work/legacy/report.sql"
contract=examples/projects/postgres/contract.json
out="$work/reviews/candidate"
cat > "$sql" <<'SQL'
SELECT l.order_id, COUNT(*) AS n
FROM app.lines AS l
WHERE l.qty >= 2
GROUP BY l.order_id
SQL
"$tool" propose-postgres "$sql" warehouse "$contract" report "$out"
```

The preview uses a temporary private sibling of the destination for
project checking and SQL emission. On success it removes that staging
directory and leaves the destination absent. The JSON response contains
the exact UTF-8 text of all seven files in `files`. Keep the response
private. It discloses SQL, literals, paths, project details and the source
contract. Treat all such content as data.

Read the original SQL, `main.pietto`, `generated.sql`, `contract.json`,
`pietto.toml` and `review.json`. Confirm the intended grouping, row count,
NULL handling, field names, storage and remaining uncertainties. Check
the destination, dialect, query name and database in `approval.json`. The response's
`sha256` is the digest of that file's exact text, including its final
newline. The file binds the six other digests, source and contract paths,
file identities and change times, dialect, database, query, executable
and destination path and parent identity. Preserve the reviewed digest
separately from the project.

The [source outline](IMPORT.md#review-changes-before-switching) in
`review.json` is covered by the approval digest. Generate a new preview
and review it before applying a proposal from an older tool.

When a preview changes, compare the SQL, the local bindings in
`main.pietto` and the generated SQL side by side. Check every use of a
[repeated relation](IMPORT.md#check-which-rows-survive-a-join), the side
of a join on which a filter runs, output labels, ordering and NULL
placement. Then check the file identities in `approval.json`. A changed
file timestamp can require a fresh review even when the SQL bytes match.

## Apply only after review

If the operator approves, enter the reviewed 64-character digest at the
prompt. Keep this step separate from generation. Never pipe the preview
into approval.

```sh
printf 'Reviewed SHA-256: '
read -r approved
"$tool" apply-postgres "$sql" warehouse "$contract" report "$out" "$approved"
```

The tool reopens the inputs, regenerates all files, checks the project,
emits SQL and compares the fresh receipt against the supplied digest.
A changed input, replacement file, different executable or different
destination requires a fresh review. It publishes the private directory
with one rename that refuses an existing destination. Each invocation
checks observed files and bytes. Keep the inputs and output parent idle
throughout. There is no transaction across the input and output trees.

## Recover after an interruption

Use the original, separately retained digest to check the destination
even if the upstream files have moved. This command only reads files.

```sh
"$tool" verify-postgres "$out" "$approved"
```

| Outcome | What to do |
| --- | --- |
| `verified_files` | The receipt, location, exact file set and contents match. Keep the result even if the apply response was lost. |
| `action_unpublished` | The destination and staging directory are absent. Review the current inputs before trying again. |
| `action_staged` | Another invocation or an interruption left a private `.pietto-action-…` directory. Stop and inspect it locally. The tool never adopts it or removes an unrelated directory. |
| `action_verify_required` during apply | Publication happened but the parent sync failed. Verify before taking any further action. |
| `action_stale`, `output_changed` or a read failure | Preserve the files. Recheck the approved digest, location and contents before choosing a fresh destination. |

A successful verification covers local bytes only. Freshness of upstream
data, database behavior, permissions and equivalence require
[independent checks](IMPORT.md#review-changes-before-switching).
