# Review a converted report

[`pietto import`](../../docs/import.md) of the installed CLI lists SQL files,
converts a plain SQL file or a dbt project and compares contracts, on every platform.
This page covers what the separate Linux binary `pietto-import` adds: the check of a
converted directory for edits.

The binary does not connect to a database, execute SQL
or install anything in the source repository. Build it from the Pietto checkout
with Cargo. The first build may download locked dependencies. Add `--offline` to
Cargo once they are cached.

```sh
pietto_import() {
    cargo run --quiet --locked --manifest-path tools/pietto-review/Cargo.toml \
        --bin pietto-import -- "$@"
}
```

Commands return JSON on stdout. A command failure writes a JSON error to
stderr and exits with code 2. Preserve the original files to investigate
reported gaps.

## Review changes before switching

The `outline` in `review.json` describes the source query as normalized
by the parser. Read `original.sql` for exact spelling and comments.
`blocks` lists CTE definitions in declaration order, followed by the
outer query with `cte: null`. Each block lists every input in order,
including repeated aliases, the join kind and `on` condition, then
`where`, `group_by`, `select` and `order_by`. A CTE input's `cte`
identifies its definition. For PostgreSQL and DuckDB, sort keys record direction,
NULL placement and whether each was explicit. Row count remains unknown.
Use the outline to compare intent with the generated SQL. It provides
no proof of equivalence or business meaning.

Choose a private, existing output parent outside the legacy repository.
Reserve names beginning with `.pietto-` for staging.
Keep it idle during generation. The tool refuses an existing destination.
The candidate contains the files of
[`pietto import convert`](../../docs/import.md#try-one-report).
Comments remain in the saved input. SQL, identifiers, paths,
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

## Moved to `pietto import`

These subjects are in the page of the installed command.

### Read an inventory

[`pietto import scan`](../../docs/import.md#read-an-inventory).

### Review a dbt model

[`pietto import dbt`](../../docs/import.md#convert-a-dbt-project).

### Try one report

[Convert a report](../../docs/import.md#try-one-report).

### Check which rows survive a join

[A left join to a filtered CTE](../../docs/import.md#check-which-rows-survive-a-join).

### Check the limits

[The admitted forms of each target](../../docs/import.md#check-the-limits).

### DuckDB sums

[The sums that keep their type](../../docs/import.md#duckdb-sums).

### Compare two contracts

[`pietto import compare-contracts`](../../docs/import.md#compare-two-contracts).
