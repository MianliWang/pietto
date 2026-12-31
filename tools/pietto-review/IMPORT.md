# Review a converted report

The [`pietto import`](../../docs/import.md) command in the current checkout
lists SQL files, compares contracts and compares result files. Before converting
SQL or a dbt project, check the [platform and file system requirements](../../docs/import.md#try-one-report).
The separate Linux binary `pietto-import` checks the directory of a converted report
for edits. It does not read the review of a T-SQL or dbt conversion or of a draft
(`review_format`): compare their digests yourself, as with `sha256sum`.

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

Follow [Try one report](../../docs/import.md#try-one-report) to create the
candidate below in a private directory outside the legacy repository.
Keep the output parent idle during generation and reserve names beginning
with `.pietto-` for staging.
Read [the conversion report](../../docs/import.md#review-the-new-project)
and compare the generated SQL with `original.sql`, including its comments.
Keep the directory private and review its contents before sharing them.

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
report. After a conversion with `--project` the directory holds no `pietto.toml`,
`main.pietto` or `contract.json`, so it always lists these three.
It does not authenticate the report, revisit upstream files or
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
