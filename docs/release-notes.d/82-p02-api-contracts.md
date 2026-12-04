### The Python API contracts leave alpha

From `0.2.3`, three contracts that were alpha are frozen within `0.2.x`
and change only as the compatibility policy allows:

- [`pietto.compiler`](../spec/python-compile-api-v1.md#status): its names
  `SqlEmission`, `compile_sql` and `compile_all_sql`, their signatures,
  `SqlEmission`'s fields `status` and `document`, its documents, equal to
  the project CLI JSON v2 emission documents, and its two exceptions,
  `TypeError` and `UnicodeEncodeError`. An executable batch,
  `compile_queries(...)`, is not part of it and may come later as a
  compatible addition.
- [`pietto.project-relation-columns.v1`](../spec/project-relation-columns-v1.md),
  with nothing narrowed: its fields, the type kinds `type_alias` and
  `unknown` and the `module` field of an `enum` or `shape` type. A new
  member comes only in a parallel new version that a caller chooses.
- In [`pietto.execution`](../execution.md): `compile_query`, `execute`,
  `load_bundle`, `export_bundle`, `CompiledQuery`, `QueryBundle`,
  `ResultBatch`, `ResultHandle`, `Outcome`, `Failure`, `ExecutionError`,
  `CompileRejected`, `RequestRejected`, `AttemptFailed`, `HandleMisuse`,
  `UnclosedHandleWarning`, `PostgresAccess`, `MySQLAccess`,
  `PostgresDeploymentPremise`, `MySQLDeploymentPremise` and
  `ExecutionLimits`, with the error classes and `PIE-R` codes; the
  [`detail` words](../execution.md#errors) may still change. The width
  refusal, `PIE-R1004` `LIMIT`, covers only the PostgreSQL and MySQL routes.

The rest of `pietto.execution` stays alpha, each group under the change
clause that [Execution](../execution.md) states. `DuckDBArrowInput` and
`SQLiteFileInput` stay alpha with the `duckdb_arrow` and `sqlite_file`
routes: a `0.2.x` release may change their route limits, `detail` words
and session settings, add a qualified release or build, and add optional
request inputs, while the route names, existing request fields and types,
error classes, `PIE-R` codes, `ResultBatch` and the result contract stay.
Their emission is frozen as the other targets' is: the `duckdb` and
`sqlite` dialect values, the `duckdb.arrow` and `sqlite.table` sources,
the contract targets, the admitted forms, the compile refusals with their
details and order, and the SQL
([DuckDB Arrow route](../spec/duckdb-arrow-route-v1.md#status),
[SQLite project mode](../spec/sqlite-project-v1.md#status)).
The saved-result, relay, job and R2 names stay alpha: a `0.2.x` release may
change the workspace and record format versions, limits, `detail` words and
the defaults of `budget_bytes`, `busy_seconds` and `sink_busy_seconds`,
while the existing names, the signatures apart from those defaults, error
classes, `PIE-R` codes, the meaning of R2 records and R2's statement time
stay: one UTC time per generation, read once by `save_recoverable` before
the first page and bound by every page of that attempt and of each later
`recover`.

A [bundle](../execution.md#query-bundles) from other code is still refused
with `PIE-R1005`, and a saved job from other code with `PIE-R1009`
(today with the `detail` `JOB_COMPATIBILITY`) by every call but
`inspect_job`; that refusal, rather than a misreading, is what the contract
promises, provided every process that imported Pietto restarts after the
installed code changes. How the code identity is computed is now stated as
an implementation detail. There is no
migration, and no promise that a version's bundle or job loads on every
supported installation of it.

`pietto.semantic`, `pietto.ir`, `pietto.parser_api` and the modules
`pietto.semantic.model`, `pietto.ir.model` and `pietto.sql.model` are now
documented as internal. Within `0.2.x` these stay: `analyze` and `build_ir`
with the `script`, `model`, `ir` and `diagnostics` of their results, which
build the input of `pietto.sql.emit_postgres_sql` as
`build_ir(analyzed.script, analyzed.model)`; `parse_source` with its result's
`ast` and `diagnostics`; and `SqlArtifact`, `SqlArtifactKind` and
`SqlResult` through `pietto.sql`. No name, `__all__` or behaviour changes.
