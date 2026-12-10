### Package-root projects: formatting, relation columns, the editor and execution

`pietto fmt --project`, `pietto explain --project`, the alpha `pietto lsp`
and `pietto.execution.compile_query` now read a package-root project
(`schema_version = 4`) as `check --project` reads it, with its whole package
tree, and a package module may use `collect` and `unnest`. Bundles, saved
results and jobs, relay and R2 still refuse such a project's queries, and
`schema_version = 3` stays refused everywhere. Every `schema_version = 1` and
`2` project behaves as before, except the output of `explain --project` on a
schema 1 project and on a configuration that does not load (below).

`fmt --project` covers the root package's own modules, in module order, read
from the bytes the package step verified, and `--check` and `--write` exit as
on `schema_version = 2`. A dependency package's module, every manifest and
`pietto.toml` are never written and nothing is re-pinned, so after `--write`
a root that keeps its own `[package] sha256` needs a new pin or can leave it
out. A stale pin anywhere, or a root module over the size limit, refuses the
whole run with the errors `check --project` reports.

`pietto lsp` checks a package root as its package tree: diagnostics, hover,
definitions, symbols and links for the root package's and every dependency's
modules at their project-relative paths, following `package:` imports, with
partial analysis of at most five passes. An unsaved buffer stands in only for
a root package module; a dependency module is always read from the bytes its
pin verified, and a pin that no longer matches is reported at its package's
`pietto-package.toml` with the error `check --project` reports. The server
never writes a pin, and a `schema_version = 3` root keeps its `config_schema`
refusal.

`collect` reads and Unnest lets in a package module, root or dependency,
check and emit as in an explicit-module project: PostgreSQL emits them, and
MySQL, DuckDB and SQLite report them BLOCKED with PIE-B1003, as in a
`schema_version = 2` project, and `explain --project` no longer reports them
as PIE-S2801.

`pietto.execution.compile_query` returns a CompiledQuery for a query of a
package-root project, which `execute()` runs on `postgres_rows`,
`postgres_adbc`, `mysql_rows`, `duckdb_arrow` and `sqlite_file`.
`export_bundle`, `save`, `save_recoverable`, `recover` and `relay_live` still
refuse it with PIE-R1004 `PACKAGE_ROOT_ENTRY`, before any effect: a compiled
record holds no package identity yet.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `fmt --project` | `schema_version = 4` root | `config_schema`: `fmt --project needs schema_version = 2 (explicit modules); this project uses schema_version 4. Select the package's modules with a schema_version = 2 pietto.toml in the package directory.` | the root package's modules formatted; exit 0, 1 or 2 |
| `pietto lsp` | `schema_version = 4` root | `config_schema` at `pietto.toml` | checked as its package tree |
| `check --project`, `emit-sql --project`, `compile_sql`, `compile_all_sql` | `collect` or an Unnest let in a package module | not reachable (schema 4 refused) | checked; emitted on PostgreSQL, BLOCKED PIE-B1003 elsewhere |
| `explain --project` | `collect` or an Unnest let in a package module | ERROR PIE-S2801 | checked as `check --project` checks it |
| `compile_query` | VERIFIED emission of a `schema_version = 4` root | `CompileRejected`, `config_schema` | a CompiledQuery that `execute()` runs |
| `export_bundle`, `save`, `save_recoverable`, `recover`, `relay_live` | a query of a `schema_version = 4` root | not reachable (`compile_query` refused) | `RequestRejected`, PIE-R1004 `PACKAGE_ROOT_ENTRY`, before any effect |

### An optional root package pin

A package-root project's `pietto.toml` may now leave out `[package] sha256`:
the root package is then read under every trusted-read rule but not compared
with a pin, so formatting or editing its modules no longer needs a re-pin. A
root pin that is present is checked as before, and its mismatch error now
states the digest found. Every `[[dependencies]]` pin stays mandatory and
checked, and its mismatch error states no digest.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| every command that reads a package root | `[package]` without `sha256` | `config_schema` at `pietto.toml` | accepted; the root package is not compared with a pin |
| every command that reads a package root | `schema_version = 3` root whose `[package]` has no `sha256` | `config_schema`: `Project [package].sha256 must be a non-empty string.` | `config_schema`: the command's own refusal of `schema_version = 3` |
| every command that reads a package root | a stale root pin | `project_resource`: `Package content digest does not match the declared root sha256.` | `project_resource`: `Package content digest does not match the declared root sha256 (found <64 hex>).` |

### Relation columns for every project; the package explain document retires

`explain --project` writes `pietto.project-relation-columns.v1` for every
project: a `schema_version = 4` package root lists the tables and queries of
its root package's modules, each `module` a project-relative path, leaving a
dependency package's tables and queries out as `emit-sql --project --all`
does; a configuration that does not load, or `schema_version = 3`, fails with
exit 2 and the CLI errors `check --project` reports, and
`schema_version = 1` fails with exit 2 and a `config_schema` error of its
own, with no source diagnostics. No command writes the Project Explain
Artifact v1 (`pietto.project-explain.v1`) any more, so a reader no longer
branches on `format`.

With that document three surfaces go:

- No command shows a package root's package graph any more.
- No command displays a package's content digest any more, except a stale
  root pin's error; pin a dependency with the digest script in the project
  and package guide.
- No command evaluates `[capability_environment]` beyond its configuration
  format any more: the capability-portability report is gone until a later
  phase restores it, and with it the refusals only that evaluation made (a
  duplicated capability profile reference, `not_evidenced`,
  `extension_catalog_target_mismatch`). Such a root now lists its relation
  columns.

The built-in pg_trgm and pgvector extension catalogs, which only that
evaluation read, are gone too, so a native wheel no longer carries
`LICENSES/pgvector-0.8.6.txt` or the notices' two catalog rows; the
PostgreSQL license text stays for the PostgreSQL interface data.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `explain --project` | `schema_version = 4` root | `pietto.project-explain.v1`: package graph, digests, capability portability; modules parsed, not checked | `pietto.project-relation-columns.v1`: the root package's relations, from the full check; exit 0, 1 or 2 |
| `explain --project` | `schema_version = 1` project | `pietto.project-explain.v1` failure, `config_schema`: `Project Explain runtime requires project schema version 2 or 4. ...` | `pietto.project-relation-columns.v1` failure, `config_schema`: `explain --project reads a schema version 2 explicit-module project or a schema version 4 package-root project. ...`, no diagnostics |
| `explain --project` | `schema_version = 3` root, or a configuration that does not load | `pietto.project-explain.v1` failure | `pietto.project-relation-columns.v1` failure with the CLI errors `check --project` reports |
