# Review a legacy SQL query with Pietto

Start with a read-only inventory. Then choose one PostgreSQL query and a
matching source contract. The experimental `pietto-import` binary creates
a new Pietto project for review and leaves the old repository in place.
Keep running the existing pipeline until you have independently checked the
result, permissions and downstream consumers.

The binary runs locally on Linux. It does not connect to a database, execute
SQL, render templates, run dbt or install anything in the source repository.
Build it from the Pietto checkout with Cargo. The first build may download
locked dependencies. Add `--offline` to Cargo once they are cached.

## Try one report

From the root of this checkout, use the same shell for the following
commands. The example uses a private temporary directory and the
[example contract](../../examples/projects/postgres/contract.json).

```sh
pietto_import() {
    cargo run --quiet --locked --manifest-path tools/pietto-review/Cargo.toml \
        --bin pietto-import -- "$@"
}

work=$(mktemp -d)
mkdir "$work/legacy" "$work/reviews"
cat > "$work/legacy/report.sql" <<'SQL'
SELECT l.order_id, COUNT(*) AS n
FROM app.lines AS l
WHERE l.qty >= 2
GROUP BY l.order_id
SQL

pietto_import scan "$work/legacy" postgres
pietto_import postgres "$work/legacy/report.sql" warehouse \
    examples/projects/postgres/contract.json order_counts "$work/reviews/first"
```

The arguments after `postgres` are the SQL file, database name, contract,
Pietto query name and new output directory. Here the filter applies before
grouping. The report counts qualifying lines per order, including duplicates.
The query in `main.pietto` reads as follows.

```pietto
query order_counts:
    from lines
    where qty >= 2
    group by order_id
    select:
        order_id
        n = count()
```

For an example that stops at review, change the input to
`SELECT * FROM app.lines` and request a different output directory.
The scan can return `parsed_unbound`, but conversion rejects the wildcard
with `sql_unsupported`. List the intended columns explicitly after checking
their names and order. Keep unsupported queries in the existing project.

## Read an inventory

`scan PATH [DIALECT]` accepts a SQL file or directory. Choose `postgres`,
`mysql`, `duckdb` or `sqlite` for the whole scan. Omit the dialect to
find files needing a choice. For mixed repositories, scan each relevant
subdirectory with its own dialect. No contract is needed.

- `parsed_unbound` means sqlparser 0.64.0 recognized one top-level query.
  It says nothing about server acceptance, read-only behavior, binding or
  equivalence. A query can contain a modifying CTE.
- `sql_multiple` counts queries in a script. Empty files, templates,
  conditional comments, unsupported statements and parse failures get their
  own statuses. Inspect every entry even when the command succeeds.
- The scan includes regular `.sql` files and reports excluded directories.
  It skips `.git` and, for a dbt root, top-level `target`, `dbt_packages`
  and `logs`. Matching models appear in `models` with their source paths
  and dependencies. One model and its compiled file describe the same work.

Commands return JSON on stdout. A command failure writes a JSON error to
stderr and exits with code 2. Preserve the original files to investigate
reported gaps.

## Review a dbt model

Supply an existing dbt project with trusted artifacts from one build. The
pilot expects dbt-core 1.12.8, a v12 manifest and the PostgreSQL adapter.
The trial used dbt-postgres 1.11.0. Confirm that adapter version separately.
For a project named `trial` with `models/report.sql`, provide the source
file, `target/manifest.json` and
`target/compiled/trial/models/report.sql`.

```sh
pietto_import scan "$dbt_root" postgres
pietto_import dbt-postgres "$dbt_root" model.trial.report warehouse \
    examples/projects/postgres/contract.json order_counts "$work/reviews/dbt"
```

Set `dbt_root` to your project path and use its exact model ID and contract.
The example expects a project-owned SQL view whose query uses
`FROM {{ source('shop', 'lines') }} AS l`. That source must resolve to
`"warehouse"."app"."lines"` in the compiled SQL. Only one literal source
call is eligible. The rest of the SQL must match exactly.

`snapshot_matches_files` records agreement between the manifest, the model
and the compiled file. The model comparison normalizes line endings and
outer whitespace. The compiled file comparison is exact. If either file
has changed, obtain a consistent build from the project owner and scan
again. A matching snapshot alone cannot establish freshness. Conversion
also checks dependency edges, quoting, physical identity and expansion.
Conflicting objects, hooks, custom source macros, incremental models and
unsupported graph shapes block conversion. dbt retains responsibility for
materialization, scheduling, tests and grants.

## Check the limits

Use a [PostgreSQL emission contract](../../docs/project-package.md#writing-a-contract-for-an-existing-database)
for release 18.6 with one `relation_rows` source in `main.pietto`.
Supply field order, physical names, storage, nullability and premises.
The tool cannot verify the server version or database contents. Review
those facts separately. The example contract applies only to its example
schema.

Candidates use one schema-qualified relation. A three-part name must match
the supplied database. Supported forms include direct columns and aliases,
one integer-column comparison with a nonnegative signed 64-bit literal or
a column NULL test, and `COUNT(*)` with optional direct grouping keys.
The pilot rejects joins, CTEs, ordering, limits, windows, arithmetic and
unmapped storage such as `pg_numeric`. Conversion must also pass the
ordinary Pietto project checks and PostgreSQL emitter.

Use UTF-8 files and ordinary paths without parent traversal, symlinks or
hard-linked inputs. Keep each SQL file within 64 KiB and 256 non-whitespace
tokens. The parser also limits nesting and joins. The manifest limit is
16 MiB and the contract limit is 1 MiB. Large scans have additional
directory, file count and byte limits.

## Review changes before switching

Choose a private, existing output parent outside the legacy repository.
Keep it idle during generation. The tool refuses an existing destination.
The candidate contains `pietto.toml`, `main.pietto`, `contract.json`,
`original.sql`, `generated.sql` and `review.json`. For dbt, `original.sql`
holds the compiled query and `model.sql` preserves the original template.
Comments remain in the saved input. SQL, model text, identifiers, paths,
contracts and reports may contain sensitive information. Restrict access
and review them before sharing.

```sh
pietto_import changes "$work/reviews/first"
```

To review this exact candidate with [MCP](MCP.md), start the adapter
from the checkout root with the same directory and query name.

```sh
cargo run --quiet --locked --manifest-path tools/pietto-review/Cargo.toml \
    --bin pietto-mcp -- --project "$work/reviews/first" --module main.pietto \
    --query order_counts --dialect postgres --contract contract.json
```

The adapter checks the current Pietto project. It does not compare
`original.sql` or `review.json`. Verify the selected project and query
before using the default summary, which deliberately omits their names.

`changed_or_unreadable` compares those local files with hashes in the local
report. It does not authenticate the report, revisit upstream files or
detect extra files. Keep a trusted copy. For a new snapshot, generate into
a fresh directory and compare it with your reviewed project so manual edits
survive.

`check: passed` and `emission: VERIFIED` mean the generated project passed
the compiler checks under the supplied contract. Execution, readback,
policy and equivalence remain unknown. Compare column names, order, types,
NULLs, duplicates and row counts using the same authorized role, session
settings and data snapshot in a separate controlled environment. Verify
consumers, refresh behavior and rollback before changing ownership.
