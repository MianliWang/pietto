# Pietto review tools

These Linux developer tools live in a separate Cargo workspace. Build
them from the same checkout as the compiler. They are local experiments
and do not ship in the Python wheel or extend the installed `pietto` CLI.

| Task | Guide |
| --- | --- |
| Inventory a dbt or SQL repository and try one supported PostgreSQL report | [pietto-import](IMPORT.md) |
| Check a fixed project and compile a selected query from a local client | [pietto-mcp](MCP.md) |
| Inspect a project batch repeatedly in a session or using a private disk store | [pietto-cache](CACHE.md) |

Start with [the example projects](../../examples/projects) and the
[review checklist](../../docs/references/legacy-query-review.md).
The [review skill](../../skills/pietto-review/SKILL.md) can also be used
on its own. None of the tools connects to a database or runs SQL.

## Build and test

Run these commands from the Pietto checkout root. Use the repository
Rust toolchain. Cargo needs a registry cache or network access for the
first build. Once cached, add `--offline` for an offline build.

```sh
manifest=tools/pietto-review/Cargo.toml
cargo build --locked --manifest-path "$manifest" --bins
cargo test --locked --manifest-path "$manifest" --all-targets
cargo clippy --locked --manifest-path "$manifest" --all-targets --no-deps -- -D warnings
cargo fmt --manifest-path "$manifest" --check
```

The workspace has its own lockfile. Run these checks separately from
wheel validation when changing a tool or its compiler inputs. The guides
describe what each tool reads, discloses or writes. A successful compile
does not establish equivalence with a production report.
