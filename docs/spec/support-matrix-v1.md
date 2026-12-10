# Pietto Support Matrix v1

## Status

This page states, for each platform, interpreter, target and surface,
whether Pietto supports it, which release carries that statement and on
which receipt it rests. It joins the public contracts at the `0.2.x`
freeze, beside the [compatibility policy](compatibility-policy-v1.md), and
it is the authority for support claims; the
[capability page](../capabilities.md) stays a hand-kept snapshot of what
`check` and `emit-sql` do, of which only the `check`, refused and BLOCKED
cells that [Refusals](#refusals) relies on are incorporated, at the `0.2.3`
revision, as the compatibility policy's
[Scope](compatibility-policy-v1.md#scope) states. The page adds no
capability: each cell restates
what the page it links states, narrowed to what a receipt covers. A CI
skip or candidate code qualifies nothing.

Each cell has one status:

- **qualified**: a receipt names the release or build, the interpreter and
  the platform, and the cell claims no more than that receipt ran.
- **compile-only**: the CLI and `pietto.compiler` run there, as on Windows;
  no execution route, saved result, job or extra is claimed.
- **alpha**: the surface stays alpha at the freeze, and its change clause
  is on the page that the cell links; the cell names its receipt.
- **not verified**: no receipt qualifies it; it may work, and nothing is
  promised.
- **unsupported**: Pietto refuses it, with the code, detail or error that
  the cell names.

Each cell also says which release carries it:

- **from 0.2.3**: the freeze release `0.2.3` is the first release that
  carries the cell as this page states it. Until `0.2.3` is published the
  cell describes `main`; an earlier release states its own claims in its
  own pages and [release notes](../release-notes.md).
- **no release yet**: no release carries the cell, and none is named to
  carry it yet; the cell says what it waits for.
- **from 0.3.0**: the switch release `0.3.0`, not yet published, changes
  the cell as stated; until then `main`'s default install and every
  `0.2.x` keep the rest of the cell.

A cell that names no release is `from 0.2.3`. The receipts named in the
cells are listed under [Receipts](#receipts).

## Interpreters and platforms

| Interpreter | Linux x86-64 | Windows x86-64 | macOS | Linux aarch64 and other architectures |
| --- | --- | --- | --- | --- |
| CPython 3.12 | qualified: compiler and CLI (CI, setup-python's 3.12.14); **from 0.3.0** unsupported, see below | compile-only (CI, 3.12.10); **from 0.3.0** unsupported | not verified; **from 0.3.0** unsupported | not verified; **from 0.3.0** unsupported |
| CPython 3.13 | qualified: compiler and CLI (CI, 3.13.15; Gate 2, 3.13.13) | compile-only (CI, 3.13.15) | not verified | not verified |
| CPython 3.14 | qualified: compiler and CLI (CI, 3.14.10); its extras, SQLite build, `save` and R2 not verified, stated only as measured (P04) | not verified: Windows is claimed on 3.12 and 3.13 only; CI's `Windows 3.14` job runs the Windows tests on 3.14.10, which qualifies nothing | not verified | not verified |
| CPython 3.11 and older | unsupported: the distribution declares `requires-python = ">=3.12"`, so an installer refuses it | unsupported, as on Linux | unsupported, as on Linux | unsupported, as on Linux |
| Another Python implementation | not verified | not verified | not verified | not verified |

**From 0.3.0**, CPython 3.12 is unsupported on every platform and for
every surface that this page claims on it: `0.3.0`'s wheels are built for
CPython 3.13's stable ABI and declare `requires-python = ">=3.13"`, so an
installer on CPython 3.12 takes a `0.2.x` release instead (PL.149 (2)).

The compiler and CLI are `check`, `emit-sql`, `fmt` and `explain` of
single files and projects, `migrate` of one file and the diagnostic
protocol of `lsp`, with `pietto.compiler`; the rest of `lsp` is alpha
([Features by target](#features-by-target)).
The surfaces beyond them narrow as follows; a surface not named on a
platform is not verified there.

| Surface | Linux x86-64 | Windows x86-64 | macOS and other platforms |
| --- | --- | --- | --- |
| `emit-sql --project ROOT --all --output DIR` | qualified on CPython 3.12, 3.13 and 3.14 on supported Linux filesystems (CI) | compile-only on CPython 3.12 from 3.12.4, which the writer needs, and on 3.13 (CI runs 3.12.10 and 3.13.15); with an earlier CPython unsupported: `batch_output_platform` | macOS unsupported: `batch_output_platform`; write to stdout, one `--output FILE` or `compile_all_sql(...)` instead ([project invocation](project-cli-json-v2.md#project-invocation)); Linux aarch64 not verified |
| `postgres_rows`, `postgres_adbc`, `mysql_rows` | qualified on CPython 3.13.13 with the lock's exact artifacts (DEP, MySQL witness); CPython 3.12 and 3.14 not verified | not verified: not qualified and not refused | not verified |
| Saved results, relay, jobs and R2 | alpha on CPython 3.13.13 over the PostgreSQL routes (MySQL: [Features by target](#features-by-target)), with the job store's exact SQLite build and ext4 mounted read-write (Gate 2; Qualified 3.13 beside it); CPython 3.12 and 3.14 not verified | unsupported: each workspace and saved-result name raises `ModuleNotFoundError` for `fcntl` ([known limitations](../execution.md#known-limitations)); `create_reference_sink` and `ReferenceSinkDescriptor` import, and a call refuses with `PIE-R1009` (`RequestRejected`) | not verified |
| `duckdb_arrow` | alpha on CPython 3.13.13 and 3.12.13 with glibc 2.28 or later (DuckDB v8); CPython 3.14 not verified | not verified | not verified |
| `sqlite_file` | alpha on CPython 3.13.13 and 3.12.13 with the measured SQLite build (SQLite native); any other build unsupported: `PIE-R2002` `SQLITE_BUILD` | unsupported: `PIE-R2002` `SQLITE_BUILD` | unsupported: `PIE-R2002` `SQLITE_BUILD` |
| SQLite SQL run in process by the native cells | qualified on the measured build under CPython 3.13.13 and 3.12.13 (SQLite native) | not verified | not verified |
| `pietto.interop` with an `interop-*` extra | qualified on CPython 3.12 and 3.13 with glibc 2.28 or later, only with the pins of its [table](../interop.md#installing), on the batches that its receipts build (CI, DEP); beside a route's extra not verified ([Features by target](#features-by-target)) | not verified: CI runs only the interop tests that need no PyArrow | not verified |

On Windows, trusted reads treat directory junctions as symbolic links, and
the fallbacks that reading sources and `fmt --write` use there do not
detect every directory race
([trusted source identity](../project-package.md#trusted-source-identity)).
The package's classifiers name Linux and Windows and no other operating
system.

## Targets and accepted releases

Each family has one set of accepted releases. At the freeze each set holds
one release. An emission contract names one release of its family; a
contract that names another is BLOCKED with `PIE-B1003`
`target_release_not_reviewed`. How a release joins a set, and what its SQL
must then equal, is the [compatibility policy](compatibility-policy-v1.md)'s.

| Family | Accepted releases | Identity | Contract target | Receipt |
| --- | --- | --- | --- | --- |
| PostgreSQL | 18.6 | server 18.6, image `postgres:18.6-bookworm` by the digests in `tests/phase66_target_pins.json` | `{"family": "postgres", "release": "18.6"}` | Targets, DEP, Gate 2 |
| MySQL | 8.4.12 | server 8.4.12, image `container-registry.oracle.com/mysql/community-server:8.4.12` by the digests in `tests/phase66_target_pins.json` | `{"family": "mysql", "release": "8.4.12"}` | Targets, MC families, MySQL witness |
| DuckDB | 2.0.1 | the engine built into the wheel, with `pyarrow==26.0.1`; it reports `v2.0.1` with source id `8d78114e90` ([pin facts](duckdb-arrow-route-v1.md#duckdb-201-pin-facts-d7932)) | `{"family": "duckdb", "release": "2.0.1"}` | DuckDB v8 |
| SQLite | 3.53.1 as its exact build | source id `2026-05-05 10:34:17 c88b22011a54b4f6fbd149e9f8e4de77658ce58143a1af0e3785e4e6475127e9` and the 46 compile options of `QUALIFIED_SQLITE_BUILD` in `src/pietto/sql/sqlite.py` | `{"family": "sqlite", "release": "3.53.1"}` | SQLite native |

Each extra pins exact releases, which the [execution guide](../execution.md#install)
and the [interop guide](../interop.md#installing) list. An environment with
another release of a route's pinned driver, or another PyArrow, is refused
with `PIE-R2002` before any connection: on `duckdb_arrow` another PyArrow
by `execute()` as `RequestRejected`, on `sqlite_file` another build
(`SQLITE_BUILD`) by `execute()` as `RequestRejected`, and every other pin
as `AttemptFailed` when the attempt opens ([Errors](../execution.md#errors)).
When an existing extra's pin may move is the compatibility policy's.

## Features by target

| Surface | PostgreSQL 18.6 | MySQL 8.4.12 | DuckDB 2.0.1 | SQLite 3.53.1 |
| --- | --- | --- | --- | --- |
| `check` | qualified, the same for every target (CI, Gate 2) | as PostgreSQL | as PostgreSQL | as PostgreSQL |
| Single-file `emit-sql FILE --dialect` | qualified (CI, Gate 2) | qualified (CI, Gate 2), with the refusals of [Refusals](#refusals) and the forms that the [capability page](../capabilities.md) marks refused at the `0.2.3` revision | unsupported: `--dialect` takes `postgres`, `mysql` or `sqlite`, so `--dialect duckdb` is a usage error (exit 2), and a single file refuses `duckdb.arrow` with `PIE-S2306` | qualified for the forms of [SQLite single files](../language.md#sqlite-single-files) on the measured build (SQLite native); CI checks the same SQL text elsewhere, where no build is qualified |
| Project `emit-sql --project` | qualified (CI, Gate 2, Targets), with the [Refusals](#refusals) and the forms that the [capability page](../capabilities.md) marks BLOCKED at the `0.2.3` revision | qualified (Targets, MC families, PFX E4B count), MC's families and E4B's cells included, the `count`s of an operation that M1-4 opens by PFX E4B count alone, with the [Refusals](#refusals) and the forms that the [capability page](../capabilities.md) marks BLOCKED at the `0.2.3` revision | qualified for the forms of the [DuckDB Arrow route](duckdb-arrow-route-v1.md#admission); every other form BLOCKED (DuckDB v8) | qualified for the forms of [SQLite project mode](sqlite-project-v1.md#admission) (SQLite native); its three forms with no PostgreSQL reference and its JOINs on `Bool` keys rest on native cells alone ([qualification](sqlite-project-v1.md#qualification)) |
| Execution routes with `compile_query` and `execute` | `postgres_rows`, `postgres_adbc`: qualified ([Execution routes](#execution-routes)) | `mysql_rows`: qualified | `duckdb_arrow`: alpha (DuckDB v8; [status](duckdb-arrow-route-v1.md#status)) | `sqlite_file`: alpha (SQLite native; [status](sqlite-project-v1.md#status)) |
| Query bundles (`export_bundle`, `load_bundle`) | qualified (Gate 2) | qualified (Gate 2, MySQL witness) | unsupported: `PIE-R1004` `DUCKDB_BUNDLE_ENTRY` | unsupported: `PIE-R1004` `SQLITE_BUNDLE_ENTRY` |
| `save`, `save_recoverable`, `recover`, `relay_live` and jobs | alpha (Gate 2; Qualified 3.13 beside it; [saved-result API](../execution.md#saved-result-api)) | not verified: no receipt runs them on MySQL; R2 refuses the forms of [Refusals](#refusals), and an R2 attempt whose first page holds a form that R2 does not read ends `FAILED` with no public reason ([known limitations](../execution.md#known-limitations)) until MC2 measures it again: no release yet | unsupported: `PIE-R1003` ([DuckDB Arrow route](../execution.md#duckdb-arrow-route)) | unsupported: `PIE-R1003` ([SQLite file route](../execution.md#sqlite-file-route)) |
| TLS | qualified: `require` with SCRAM-SHA-256, which without a caller's `ca_file` encrypts but does not verify the server, and with one is libpq's `verify-full` against it (DEP; [TLS](#tls)) | qualified: one profile, a caller's CA with certificate and server-identity verification (MySQL witness; [TLS](#tls)) | —: in process, with no connection | —: in process, with no connection |
| `pietto.interop` | the five adapters are qualified on the batches that their receipts build, on the platforms above (CI, DEP; [field admission](../interop.md#field-admission)); a `postgres_rows` or `postgres_adbc` batch, with the route's extra beside an interop extra, is not verified: it is expected to work but not tested on its own ([installing](../interop.md#installing)) | as PostgreSQL, for a `mysql_rows` batch | as PostgreSQL, for a `duckdb_arrow` batch | as PostgreSQL, for a `sqlite_file` batch |
| `pietto lsp` | qualified: the diagnostic protocol (CI); alpha (CI): partial analysis, the five editor-only messages, formatting of the open buffer, document symbols, workspace symbols, import links, completion, hover and definition ([editor support](../editor-lsp.md)) | as PostgreSQL | as PostgreSQL | as PostgreSQL |
| The VS Code extension | not verified with `0.2.3`: the [extension](../editor-lsp.md#the-pietto-extension-for-vs-code) `0.4.0` requires Pietto `0.1.10` or later; its unreleased sync after the header rule's removal matches its language lists to this release's grammar, and its CI runs its tests with Pietto `0.1.10` to `0.2.2` | as PostgreSQL | as PostgreSQL | as PostgreSQL |

## Execution routes

| Route | Target and pins | Status | Receipt |
| --- | --- | --- | --- |
| `postgres_rows` | PostgreSQL 18.6; `pyarrow==26.0.1`; the client is built into the wheel | qualified on Linux x86-64, CPython 3.13.13 | DEP with `3.3.9`: TLS 18/18, bounded delivery, early close, cancellation and a typed `Timestamp`; nested results and the other column types last ran with the `0.1.10` pins ([support matrix](../execution.md#support-matrix)); Qualified 3.13 beside it |
| `postgres_adbc` | PostgreSQL 18.6; `adbc-driver-postgresql==1.13.0`; `pyarrow==26.0.1`; the ADBC driver manager is built into the wheel | qualified on Linux x86-64, CPython 3.13.13 | DEP: its TLS cells and the lifetime of an exported Arrow batch; Qualified 3.13 beside it |
| `mysql_rows` | MySQL 8.4.12; `pyarrow==26.0.1`; the client is built into the wheel | qualified on Linux x86-64, CPython 3.13.13 | MySQL witness |
| `duckdb_arrow` | DuckDB 2.0.1 in process, built into the wheel; `pyarrow==26.0.1` | alpha on Linux x86-64, CPython 3.13.13 and 3.12.13, glibc 2.28 or later | DuckDB v8; CI's Arrow readiness cell runs seven real queries on CPython 3.12 and 3.13 |
| `sqlite_file` | SQLite 3.53.1, the measured build, through the standard library's `sqlite3`; `pyarrow==26.0.1` | alpha on Linux x86-64, CPython 3.13.13 and 3.12.13 | SQLite native; Qualified 3.13 beside it |

### TLS

`postgres_rows` and `postgres_adbc` take TLS `sslmode="require"`, with
SCRAM-SHA-256 ([PostgreSQL rows](../execution.md#postgresql-rows)). By
default, with no `ca_file`, the connection is encrypted but the server's
certificate is not checked; with a `ca_file` that the caller supplies in
`PostgresAccess` it is libpq's `verify-full` against that file. The latest
receipt is DEP's: the 18 TLS cells of both routes, 4 of them without a CA,
passed with `psycopg[binary]==3.3.9` on PostgreSQL 18.6.
`sslmode="disable"`, with no TLS, is accepted only for `127.0.0.1` and
`::1`. Any other `sslmode`, such as `verify-ca` or `verify-full`, and
`ca_file="system"`, libpq's system CA store, are unsupported: `PIE-R1002` `EXECUTION_ACCESS_PROFILE`
before any connection. Client certificates and revocation lists have
*no spelling*: `PostgresAccess` has no field for them, and Pietto names
none to libpq.

`mysql_rows` takes one profile: the `ca_file` that the caller supplies in
`MySQLAccess`, with certificate and host-name verification always on,
loopback included ([MySQL rows](../execution.md#mysql-rows)). The MySQL
witness's six cases ran through it.

## Refusals

Each form below is unsupported on the targets named, with the code or detail
that Pietto reports and the page that documents it. A refusal that `check`
makes holds for every target. Forms marked *no spelling* have no syntax or
API, so nothing accepts them. The [capability page](../capabilities.md)
lists further forms that a target refuses, in its `check`, refused and
BLOCKED cells; each is unsupported as its cell states at the `0.2.3`
revision, which the compatibility policy's
[Scope](compatibility-policy-v1.md#scope) incorporates, and this list does
not repeat them. Where such a cell and a contract page differ, the
contract page governs.

| Form | Targets | Refusal | Documented in |
| --- | --- | --- | --- |
| Nested results (`collect`, `unnest`) | MySQL projects | BLOCKED `PIE-B1003` `collect_not_admitted_on_target` or `unnest_not_admitted_on_target` | [Nested relations](../language.md#nested-relations-collect-and-unnest) |
| Nested results | single files | check `PIE-S2801` | [Nested relations](../language.md#nested-relations-collect-and-unnest) |
| Nested results on `postgres_adbc` | PostgreSQL | `PIE-R1003` `COLLECTION_ROUTE` before any connection | [Bounded Collect and Unnest](../execution.md#bounded-collect-and-unnest) |
| Grouping extensions (ROLLUP, CUBE, GROUPING SETS) | all | *no spelling*: `group by rollup(...)` is `PIE-P1000` | [Aggregates and grouping](../language.md#aggregates-and-grouping) |
| Automatic fan-out repair or reaggregation | all | an aggregate that may read rows a JOIN repeats is refused: `PIE-S2333` in projects, or `PIE-S2381` after `PIE-S2312` in a project relation that mixes an aggregate with another projection without GROUP BY; `PIE-S2381` in single files; `count()`, `min`, `max` and `count_distinct` are never refused | [Aggregates and grouping](../language.md#aggregates-and-grouping), [diagnostics](diagnostics.md#semantic-diagnostics) |
| A public aggregate state | all | *no spelling*: an aggregate gives its finished value only, and an aggregate inside another is check `PIE-S2311` | [Aggregates and grouping](../language.md#aggregates-and-grouping), [Deferred subjects](../roadmap.md#deferred-subjects) |
| A `def` or `relationship` item in a PACKAGE_ROOT module | all | `explain --project` `PIE-S2707` at each `def` or `relationship` import or export item (exit 1); `check --project` refuses schema 3 and 4 with `config_schema` | [Inline functions](../language.md#inline-functions-def) |
| A built-in table function other than `generate_series(Int, Int, Int)`, and a user-written table function | all | check `PIE-S2373` in projects; a single file refuses every table function with `PIE-S2352` | [Relation blocks](../language.md#relation-blocks-and-relation-references) |
| `generate_series(Int, Int, Int)` | MySQL, DuckDB and SQLite projects | MySQL BLOCKED `PIE-B1003` `table_function_not_admitted_on_target`; DuckDB and SQLite BLOCKED `PIE-B1003` `duckdb_relation_shape_not_admitted` or `sqlite_relation_shape_not_admitted`, beside the details that the statement's shape draws, such as `duckdb_source_count_not_admitted` or `sqlite_source_count_not_admitted` when it is the only input | [Relation blocks](../language.md#relation-blocks-and-relation-references), [DuckDB compile refusals](duckdb-arrow-route-v1.md#compile-refusals), [SQLite compile refusals](sqlite-project-v1.md#compile-refusals) |
| A PostgreSQL extension function, such as `similarity` | all | check `PIE-S2103` `Unknown function` | [diagnostics](diagnostics.md#semantic-diagnostics) |
| A function or plugin SPI | all | *no spelling* | [Deferred subjects](../roadmap.md#deferred-subjects) |
| Database-native array and JSON columns | projects | an emission contract has no storage kind for them: INPUT_REJECTED `emission_contract_schema`; Pietto has no array type, and `Json` is a deferred built-in whose single-file surface its [posture page](any-bytes-json-support-posture-v1.md#current-accepted-surfaces) states | [Emission contract values](../project-package.md#emission-contract-values) |
| `matches(...)` | all projects | BLOCKED `PIE-B1003`: `scalar_call_signature_not_admitted` on PostgreSQL and MySQL, `duckdb_projection_not_admitted` in a SELECT item and `duckdb_filter_not_admitted` in a `where` on DuckDB, `sqlite_expression_not_admitted` on SQLite | [Emission rules](../project-package.md#emission-rules) |
| `Decimal` division | all projects | a SELECT item that reads the quotient: check `PIE-S2333` at the relation; a quotient elsewhere, as in a `where`, passes check and is BLOCKED `PIE-B1003`: `expression_evidence_unavailable` on PostgreSQL and MySQL, `duckdb_relation_shape_not_admitted` on DuckDB, `sqlite_relation_shape_not_admitted` on SQLite | [Emission rules](../project-package.md#emission-rules) |
| `avg` of a `Decimal` | PostgreSQL and MySQL projects | grouped or whole-relation: BLOCKED `PIE-B1004` `decimal_aggregate_range_proof_missing`; in a window: PostgreSQL `PIE-B1004` `decimal_aggregate_range_proof_missing`, MySQL `PIE-B1003` `window_aggregate_approved_non_support_on_mysql` | [Aggregates and grouping](../language.md#aggregates-and-grouping), [Emission rules](../project-package.md#emission-rules) |
| `round` of a `Float` with digits | all | check `PIE-S2104` | [Expressions](../language.md#expressions) |
| `right`, `full` and `cross` JOINs, another `on` form, `Decimal` keys, `distinct` and a table that reads another | DuckDB | BLOCKED `PIE-B1003` `duckdb_relation_shape_not_admitted` | [Compile refusals](duckdb-arrow-route-v1.md#compile-refusals) |
| `/` and `%` (a `Decimal` division is refused as above), `Decimal` arithmetic and nested arithmetic in a SELECT item | DuckDB | BLOCKED `PIE-B1003` `duckdb_projection_not_admitted` | [Compile refusals](duckdb-arrow-route-v1.md#compile-refusals) |
| Arithmetic outside a SELECT item | DuckDB | BLOCKED `PIE-B1003`: `duckdb_filter_not_admitted` in a `where`; `duckdb_aggregate_not_admitted` in an aggregate's argument; `duckdb_order_not_admitted` as an `order by` key, or `duckdb_relation_shape_not_admitted` (rule 5) when the key names an arithmetic output; `duckdb_relation_shape_not_admitted` in a `let`, a derived table or a JOIN `on`; in a `having`, check `PIE-S2327` as below | [Compile refusals](duckdb-arrow-route-v1.md#compile-refusals) |
| `sum` and `avg` of a `Float` or `Decimal`, and `avg` of an `Int` | DuckDB | BLOCKED `PIE-B1003` `duckdb_aggregate_not_admitted`; in a window, as every window, `duckdb_relation_shape_not_admitted` and `duckdb_projection_not_admitted` | [Compile refusals](duckdb-arrow-route-v1.md#compile-refusals) |
| A `having` over a `Date`, `Timestamp` or `Decimal` output | DuckDB | BLOCKED `PIE-B1003` `duckdb_filter_not_admitted` | [Compile refusals](duckdb-arrow-route-v1.md#compile-refusals) |
| `UUID` and nested fields, `--literal-policy bind-safe`, and the other forms that the route's compile refusals list | DuckDB | BLOCKED with the detail that [Compile refusals](duckdb-arrow-route-v1.md#compile-refusals) gives | [Compile refusals](duckdb-arrow-route-v1.md#compile-refusals) |
| Bundles; saved results, relay, jobs and R2 | DuckDB | `PIE-R1004` `DUCKDB_BUNDLE_ENTRY`; `PIE-R1003` | [DuckDB Arrow route](../execution.md#duckdb-arrow-route) |
| Single-file DuckDB | DuckDB | `--dialect duckdb` is a usage error (exit 2); `duckdb.arrow` in a single file is `PIE-S2306` | [DuckDB local path](../capabilities.md#duckdb-local-path) |
| Another DuckDB release | DuckDB | BLOCKED `PIE-B1003` `target_release_not_reviewed`; another installed `duckdb` `PIE-R2002` | [DuckDB Arrow route](../execution.md#duckdb-arrow-route) |
| RIGHT, FULL, CROSS and asof JOINs, another `on` form, `Float` keys and relationship matches | SQLite projects | BLOCKED `PIE-B1003` `sqlite_join_not_admitted` (rule 5a) | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| A JOIN to a query or relation `let` | SQLite projects | BLOCKED `PIE-B1003` `sqlite_relation_shape_not_admitted` (rule 5) beside `sqlite_join_not_admitted` (rule 5a) | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| `any` and `not any` | SQLite projects | BLOCKED `PIE-B1003` `sqlite_relation_shape_not_admitted` (rule 5), `sqlite_source_count_not_admitted` (rule 6) and `sqlite_expression_not_admitted` (rule 9) | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| `qualify`; a window over joined rows | SQLite projects | BLOCKED `PIE-B1003` `sqlite_relation_shape_not_admitted` (rule 5), beside `sqlite_window_not_admitted` (rule 5b) for a ranking function over joined rows | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| `lag`, `lead`, `ntile`, the value functions, `percent_rank`, `cume_dist`, a window `avg`, named windows, windows over grouped rows, and `count()` with no partition or order key in a frame other than the empty window's | SQLite projects | BLOCKED `PIE-B1003` `sqlite_window_not_admitted` (rule 5b); over grouped rows beside rules 5 and 11 | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| A window `sum` in another frame | SQLite projects | BLOCKED `PIE-B1003` `sqlite_window_sum_frame_not_admitted` (rule 5c) | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| `Float` arithmetic, `/`, `%`, arithmetic that reads a parameter, and a `Text` literal that holds NUL | SQLite projects | BLOCKED `PIE-B1003` `sqlite_expression_not_admitted` (rule 9) | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| `Int` arithmetic that no range proves, which other targets guard at run time | SQLite projects | BLOCKED `PIE-B1004` `int_arithmetic_range_proof_missing` (rule 9b) | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| Arithmetic in `having`; arithmetic as the argument of `min` or `max`; `abs` in an aggregate's argument | all | check `PIE-S2327`; check `PIE-S2315`; check `PIE-S2315` | [SQLite projects](../language.md#sqlite-projects), [Deferred subjects](../roadmap.md#deferred-subjects) |
| Bundles; saved results, relay, jobs and R2 | SQLite | `PIE-R1004` `SQLITE_BUNDLE_ENTRY`; `PIE-R1003` | [SQLite file route](../execution.md#sqlite-file-route) |
| Another SQLite build or platform | SQLite | `PIE-R2002` `SQLITE_BUILD` before any file opens | [SQLite file route](../execution.md#sqlite-file-route) |
| `Text` that holds NUL | SQLite projects | a literal: BLOCKED `PIE-B1003` `sqlite_expression_not_admitted`; a parameter: `PIE-R1006` `BINDING_PARAMETER:<i>:<tag>`; a stored value: `PIE-R2007` `SQLITE_SOURCE_VALUES` | [Differences from PostgreSQL and MySQL](sqlite-project-v1.md#differences-from-postgresql-and-mysql), [Execution](sqlite-project-v1.md#execution) |
| A SQLite capability-facts profile for editors | SQLite | *no spelling* | [Deferred subjects](../roadmap.md#deferred-subjects) |
| A project `sum` of an `Int` outside the forms of MC's families | MySQL projects | BLOCKED `PIE-B1004` `sum_int_aggregate_range_proof_missing`; of `Int` arithmetic that may leave 64 bits (`sum(qty * 2)`), `PIE-B1002` `arithmetic_outside_physical_range` | [MySQL project sum(Int) forms](../language.md#mysql-project-sumint-forms), [capability page](../capabilities.md) |
| `Float` arithmetic and signs outside E4's cell and E4B's cells, in a JOIN `on` and beside a header parameter's `*` among them | MySQL projects | BLOCKED `PIE-B1003`: `float_literal_operands_required` for `+`, `-` and `*`; `unary_sign_requires_int_operand` for a sign; `float_division_not_realized` for `/`; `float_remainder_exact_binary64_not_realized` for `%` outside its one cell | [E4B's cells](../language.md#mysql-float-wider-cells), [capability page](../capabilities.md) |
| FULL JOIN | MySQL projects | BLOCKED `PIE-B1003` `mysql_full_join_approved_non_support` | [Aggregates and grouping](../language.md#aggregates-and-grouping) |
| `stddev` of an `Int` | MySQL | BLOCKED `PIE-B1003` `stddev_int_not_admitted_on_target` in projects; refused `PIE-B1000` in single files | [Emission rules](../project-package.md#emission-rules) |
| R2 (`save_recoverable`, `recover`) of a form that `0.1.11` refused, of the forms opened since, and of MC's and E4B's forms | MySQL | `PIE-R1004` `PUBLIC_R2_UNQUALIFIED_FORM` before any workspace access or connection; it is R2's last check, so a query that an earlier one refuses keeps that refusal (`PUBLIC_R2_PAIRED_FORM`, `PUBLIC_R2_STATEMENT_SNAPSHOT` for `now()`, `REFINEMENT_COMPARISON_DOMAIN`, `MEANING_OUTPUT`) | [Known limitations](../execution.md#known-limitations) |
| R2 of a paired form | MySQL | `PIE-R1004` `PUBLIC_R2_PAIRED_FORM` | [Saved-result API](../execution.md#saved-result-api) |

### MySQL paired forms

These MySQL forms open only as statements equal, names aside, byte for byte
to one of their paired forms; every other statement of the family keeps its
refusal, and R2 refuses each paired project form with
`PUBLIC_R2_PAIRED_FORM`.

| Family | Paired forms | Documented in |
| --- | ---: | --- |
| An asof JOIN beside a FULL JOIN in a single file | 7 | [Backward asof JOIN](../language.md#backward-asof-join) |
| A `Text` literal default of `lag` or `lead` | 3 | [Emission rules](../project-package.md#emission-rules) |
| Conditional counts and tests of a group | 3 | [Emission rules](../project-package.md#emission-rules) |
| `count`, `min` and `max` over a window | 11 | [Windows](../language.md#windows) |
| `count_distinct` of several columns | 11 | [Aggregates and grouping](../language.md#aggregates-and-grouping) |
| Conditionals beside a JOIN and scalar calls in aggregate arguments over JOIN rows | 4 | [Emission rules](../project-package.md#emission-rules) |
| `Decimal` and `Int` arithmetic and signs | 14 | [Expressions](../language.md#expressions) |

## Receipts

A receipt is named by the cells it covers. Its corpus is what it ran; its
SQL or plan digest is the one that the receipt binds and that this page can
cite from the repository, and `not bound` where there is none. Natural
CI's `Qualified 3.13` job is CI evidence of the cells it runs, beside the
integration host's receipts; alone it qualifies no cell.

| Receipt | Build, interpreter and platform | Corpus | SQL or plan digest | Cells |
| --- | --- | --- | --- | --- |
| CI | [natural exact-head CI `46996419168`](https://github.com/MianliWang/pietto/actions/runs/46996419168) on `5233358b`, green: `Compiler / Package 3.12`, the six `Runtime 3.12` partitions and `Python 3.12` on CPython 3.12.14, the same jobs on 3.13.15 and on 3.14.10, all on `ubuntu-latest`; `Windows 3.12`, `Windows 3.13` and `Windows 3.14` on `windows-latest` with 3.12.10, 3.13.15 and 3.14.10 | the test areas of each job in `.github/workflows/ci.yml` at that head; on Windows the parser, semantic, IR, plan, SQL, project, CLI and results tests, the `sqlite_file` route's tests, which there assert its refusal, and the package smoke without an extra | not bound | compiler and CLI, `check`, `emit-sql`, `lsp` and interop on Linux; compile-only on Windows |
| Qualified 3.13 | the same run's `Qualified 3.13` job: uv's CPython 3.13.13 on `ubuntu-latest`, with the `arrow` extra | the files that apply the storage class or the SQLite class, and one R2 shape, `param_r2`, on `postgres_rows` and `postgres_adbc` against PostgreSQL 18.6, judged MATCHED | not bound | evidence beside Gate 2 for saved results, jobs, R2, `sqlite_file` and the PostgreSQL routes |
| Targets | the same run's `Target postgres` and `Target mysql` jobs on CPython 3.13.15, against the images that `tests/phase66_target_pins.json` pins, and its `Target conformance aggregate` job, which verifies both receipts | the target manifest: 60 cases and 181 public documents per target ([explicit target conformance](../development.md#explicit-target-conformance)) | not bound | project `emit-sql` on PostgreSQL and MySQL |
| Gate 2 | the Python 3.13 Gate 2 on tree `ba5b7e28` of `5233358b`: 37,353 passed, 326 skipped, on the integration host, CPython 3.13.13, Linux x86-64 ([Gate 0](../phases/phase-82/route.md#gate-0)) | the whole repository | not bound | Linux CPython 3.13 cells |
| DEP | runs on the integration host after `0.2.2` with `psycopg[binary]==3.3.9`: CPython 3.13.13, Linux x86-64, PostgreSQL 18.6 ([execution guide](../execution.md), [status](../status.md)) | the 18 TLS cells of both PostgreSQL routes, 4 of them without a CA, and the lifecycle cases; the NumPy interop cells with `numpy==2.5.5` | not bound | the PostgreSQL routes, TLS, interop |
| MySQL witness | the six `mysql_rows` native cases (rows, empty, schema, bundle, cancel and deadline) with `pyarrow==26.0.1`: CPython 3.13.13, Linux x86-64, MySQL 8.4.12; not rerun after `0.2.2`, since no MySQL pin changed ([execution guide](../execution.md)) | those six cases | not bound | `mysql_rows`, MySQL TLS |
| MC families | MC's and E4B's preregistered two-database matrices on PostgreSQL 18.6 and MySQL 8.4.12 ([MC qualification](../mysql-catchup/completion-audit.md#qualification)) | each family's frozen list | not bound | MySQL project emission of those forms |
| PFX E4B count | M1-4's native run ([PFX record](../phases/phase-82/route.md#pfx-record)): the statements that `emit-sql --project` writes for its forms byte for byte (checked on CPython 3.13.13, Linux x86-64), run once against the pinned PostgreSQL 18.6 and MySQL 8.4.12 images | 49 `count` forms, 31 of them neighbours, over E4B's chain C table, its nullable-declared `DOUBLE` columns `NOT NULL` and then nullable and holding NULLs, on 16 seeds: each result equal to a float8 oracle in 784 cells, both databases failing with 22003 in the same 191 | not bound | MySQL project emission of the `count`s of an operation that M1-4 opens, and their `CASE` SQL |
| DuckDB v8 | preregistration v8's run of Phase79's native matrix on `duckdb` `2.0.1`, every unit accepted on its first attempt on 2026-11-27: CPython 3.13.13 and 3.12.13, Linux x86-64 ([DuckDB native qualification](../development.md#duckdb-native-qualification)) | `tests/_pietto_execution_duckdb_native_cases.py` | not bound | `duckdb_arrow`, DuckDB emission |
| SQLite native | the native cells of `tests/test_sql_sqlite_native.py` and `tests/test_execution_api_sqlite_file.py` on the measured build under CPython 3.13.13 and 3.12.13, Linux x86-64 ([qualification](sqlite-project-v1.md#qualification)) | those cells; the PostgreSQL replays R1–R3 of the forms that PostgreSQL also emits | each replayed entry's `postgres_sql_sha256` in `tests/fixtures/sqlite/postgres_replay_r1.json`, `postgres_replay_r2.json` and `postgres_replay_r3.json` | `sqlite_file`, SQLite emission |
| P04 | Phase81 P04's measurements on CPython 3.14.4 and 3.14.5 ([P04 record](../phases/phase-81/route.md#p04-record)) | its runs | not bound | none: CPython 3.14's extras, SQLite build, `save` and R2 stay not verified |
