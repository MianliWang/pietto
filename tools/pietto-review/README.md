# Pietto review tools

These Linux developer tools live in a separate Cargo workspace. Build
them from the same checkout as the compiler. They are local experiments
and do not ship in the Python wheel or extend the installed `pietto` CLI.

| Task | Guide |
| --- | --- |
| List SQL files, convert one supported query or compare two emission contracts | `pietto import` of the installed CLI ([import](../../docs/import.md)) |
| Check a converted directory for edits | [pietto-import](IMPORT.md) |
| Draft a contract from a catalog snapshot, a schema dump, dbt artifacts, an Arrow IPC file or a Parquet file | `pietto contract draft` of the installed CLI ([offline contracts](../../docs/spec/contract-snapshot-v1.md)) |
| Inspect the locked dependencies and Apache notice | [Dependency inventory](DEPENDENCIES.md) |
| Locate data changes, schema changes, locks and transaction boundaries | [Script review](EFFECTS.md) |
| Compare providers, transfer evidence and reader policies | [Review plans](PLAN.md) |
| Build and recheck an offline cross-database plan, or test joins, filters, aggregates and ordering on approved synthetic SQLite images | [Federation review](FEDERATION.md) |
| Replay reachability or path counts over a finite graph | [Graph replay](GRAPH.md) |
| Review late events, retries and retractions in a finite trace | [Event replay](STREAM.md) |
| Inspect a proposal and approve one new candidate directory locally | [Human approval](ACTIONS.md) |
| Check a fixed project, trace a query's fields, inspect its capabilities, compile it or filter, sort and page authorized model fields from a local client | [pietto-mcp](MCP.md) |
| Inspect a project batch repeatedly in a session or using a private disk store | [pietto-cache](CACHE.md) |

Start with [the example projects](../../examples/projects) and the
[review checklist](../../docs/references/legacy-query-review.md).
The [review skill](../../skills/pietto-review/SKILL.md) can also be used
on its own. The tools never contact a database server or execute the
submitted SQL. Only [`run-federation`](FEDERATION.md#run-a-synthetic-join)
reads SQLite images. It uses fixed queries on read-only copies in memory.

## Build and test

Run these commands from the Pietto checkout root. Use the repository
Rust toolchain. Cargo needs a registry cache or network access for the
first build. Once cached, add `--offline` for an offline build.

```sh
manifest=tools/pietto-review/Cargo.toml
cargo build --locked --manifest-path "$manifest" --bins
cargo test --locked --manifest-path "$manifest" --all-targets
cargo clippy --locked --manifest-path "$manifest" --all-targets -- -D warnings
cargo fmt --manifest-path "$manifest" --all --check
```

The workspace has its own lockfile. Run these checks separately from
wheel validation when changing a tool or its compiler inputs. The guides
describe what each tool reads, discloses or writes. A successful compile
does not establish equivalence with a production report.
