### SQL from package-root projects

`pietto emit-sql --project`, its `--all` form and `pietto.compiler`'s
`compile_sql` and `compile_all_sql` now compile a package-root project
(`schema_version = 4`) with its whole package tree, as `check --project`
checks it. Each module is named by its project-relative path. Only the root
package's tables and queries are emitted; `--module` naming a module of a
dependency package is refused as `emission_selector`, and a contract's
`sources[].module` may name a dependency's module. `--output` is also refused
as `output_path` for any package manifest. `pietto.execution.compile_query`
compiles such a query to SQL only: it raises `PIE-R1004` with `detail`
`PACKAGE_ROOT_ENTRY` once the emission is VERIFIED, before any template, so
bundles, saved results, relay and R2 stay out of reach, and keeps
`CompileRejected` with the command's document when the emission is refused.
Every `schema_version = 2` project emits exactly as before.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `emit-sql --project`, `compile_sql`, `compile_all_sql` | `schema_version = 4` root | INPUT_REJECTED, `config_schema` | compiled; the root package's tables and queries |
| `emit-sql --project`, `compile_sql` | `--module` names a dependency package's module | — | INPUT_REJECTED, `emission_selector` |
| `compile_query` | VERIFIED emission of a `schema_version = 4` root | `CompileRejected`, `config_schema` | `RequestRejected`, `PIE-R1004` `PACKAGE_ROOT_ENTRY` |
| `compile_query` | refused emission of a `schema_version = 4` root | `CompileRejected`, `config_schema` | `CompileRejected` with the command's document |
