# Pietto Support Matrix v1

## Status

**Pietto 0.2.10 is a public alpha.** The four native wheels are available
on the [GitHub pre-release](https://github.com/MianliWang/pietto/releases/tag/v0.2.10)
with its [checksums](https://github.com/MianliWang/pietto/releases/download/v0.2.10/SHA256SUMS)
and on [PyPI](https://pypi.org/project/pietto/0.2.10/).
The [publication record](../releases/0.2.10.md) lists the verified files.
See [changes in 0.2.10](#changes-in-0210) and the
[upgrade checklist](../upgrading.md#moving-from-029-to-0210).

Pin `pietto==0.2.10` and check `pietto --version`. Without the pin, a
machine that cannot use a native wheel may install the older pure Python
release `0.2.3`.

Start with [platforms](#interpreters-and-platforms), then check the
[database version](#targets-and-accepted-releases), [feature](#features-by-target)
and [execution route](#execution-routes). A release can include a compiler
feature even when a particular runtime or platform has no qualification.

| Status | What the evidence covers |
| --- | --- |
| Qualified | Only the build, interpreter, platform and behavior named by the [receipt](#receipts). |
| Compile-only | Compiler and CLI only. No execution route, saved result, job or extra is claimed. |
| Alpha | The linked surface has its own change rules. Its evidence applies within the limits shown. |
| Not verified | No qualification for this combination. A wheel can install and pass a smoke test here. |
| Unsupported | No compatible wheel or spelling, or a refusal as described below. |

This page is the authority for support claims under the
[compatibility policy](compatibility-policy-v1.md#scope). The
[capability guide](../capabilities.md) describes example queries.
[Refusals](#refusals) explains which historical examples enter the contract.
A skipped test or a development build alone cannot qualify a release.

### Changes in 0.2.9

| Surface | Scope | Evidence and limits |
| --- | --- | --- |
| Project sessions | Alpha. Python and the language server can reuse parsed local modules of schema 2 projects. Every request still checks the full project. | [Session rules](python-compile-api-v1.md#incremental-parsing), [compiler tests](../../tests/test_sql_compile_api.py), [query tests](../../tests/test_execution_api_queries.py) and [check tests](../../tests/test_execution_data_checks.py). |
| Models and imports | Alpha. Describe models, request measures, import supported SQL and compare contracts or results offline. | [Features by target](#features-by-target), [order reports](../models.md) and [import limits](../import.md). |
| Query results | Empty sums, decimal literals, byte comparisons, ordering and ties can affect existing reports. PostgreSQL and MySQL use rewrite rules `v2` by default. | [Upgrade checklist](../upgrading.md#moving-from-028-to-029) and [rewrite rules](../language.md#rewrite-rules). Check generated SQL against the declared keys and types. |
| Execution | The Arrow and execution extras select PyArrow 27.0.0. Server routes check the catalog by default. | [Route pins and receipts](#execution-routes) and [premise verification](../execution.md#premise-verification). Existing platform limits still apply. |

### What shipped in 0.2.8

| Surface | Scope | Evidence and limits |
| --- | --- | --- |
| Database servers | PostgreSQL 18.7 and MySQL 8.4.13 in place of 18.6 and 8.4.12 | [Targets and accepted releases](#targets-and-accepted-releases). |
| MySQL answers | Repairs of rows that MySQL gave wrong or lost without an error | [Release notes](../release-notes.md), [upgrade checklist](../upgrading.md#results-that-change). |
| Expressions and columns | One `Decimal` type on every database, constants and parameters in projects, `varchar`, `char(n)` and MySQL `TEXT` columns | [Numeric guide](../numeric-types.md), [language](../language.md), [Features by target](#features-by-target). |
| Commands | `explain --lineage`, alpha; [`pietto contract`](contract-snapshot-v1.md), alpha; [`check` blocks](../language.md) | The rows under [Features by target](#features-by-target) name their receipts. |

### What shipped in 0.2.7

| Surface | Published scope | Evidence and limits |
| --- | --- | --- |
| Change review | File-local [change blocks](../language.md#change-blocks) and `emit-change` for all four SQL dialects | [Change JSON](cli-json-v1.md#emit-change). Checks and SQL for review only. No database changes are applied. |
| Recursive relations | [Literal and source-backed graph walks](../language.md#recursive-relation-lets) | See [Features by target](#features-by-target) for the differences between files and projects. |
| `pietto capabilities` | [One query](capability-report-v1.md) in a schema 2 project, PostgreSQL or MySQL | Separate checking and SQL emission results. Execution and result reading stay unknown. |
| Packages and exports | [Fetch](../project-package.md#fetching-dependencies), [`pietto package`](../project-package.md#re-pinning-edited-packages), the manifest `source` key, the package stream, [dbt](dbt-export-v1.md) and [Cube](cube-export-v1.md) export | Alpha. See the Fetch, dbt 1.12 and Cube 1.8 receipts. Both exporters take PostgreSQL contracts. |
| Keys and rewrites | Declared-key checks on PostgreSQL and MySQL and opt-in PostgreSQL rewrites | Declared keys and Rewrites receipts. In 0.2.7 `verify_keys` defaulted to false and rewrites were off by default. See [changes in 0.2.9](#changes-in-029). |
| Numbers and expressions | Single-file PostgreSQL integer widening, MySQL and DuckDB Decimal sums, DuckDB Decimal join keys of equal precision and scale, and more forms on all four targets | [Numeric guide](../numeric-types.md), [release notes](../release-notes.md), Numeric checks and Dialect checks. Earlier qualification covers only the forms it measured. |
| Time zone names | [Time zones](../language.md#time-zone-sql): IANA 2026f, 598 names, checked by name | Each server keeps its own rules for a zone; SQLite has none. |
| Local queries | Additional DuckDB Arrow predicates, expressions, grouping, windows, joins and set operations. SQLite adds join conditions, windows and calendar fields. Both project targets admit verified VALUES without a physical source and 16-byte UUIDs. | [DuckDB](duckdb-arrow-route-v1.md#admission) and [SQLite](sqlite-project-v1.md#admission) describe the limits. The execution routes remain alpha. |
| Interop | [`to_scipy_coo`](../interop.md#scipy) | Sparse COO receipt. Use the pinned Arrow and SciPy extras. |

The wheel installs the `pietto` CLI. Use `pietto migrate` for Pietto source
and `pietto import` for SQL. The [review tools](../../tools/pietto-review/README.md),
including `pietto-cache` and the local MCP server, are separate source builds.

For earlier versions see the [release notes](../release-notes.md).
The support contract starts at `0.2.3`, native wheels at `0.2.4` and
package-root compilation at `0.2.5`.

## Interpreters and platforms

Pietto ships one `cp313-abi3` wheel per platform below and no source
distribution. The native wheels require GIL-enabled CPython 3.13 or later
and include SQLite and DuckDB. The tables distinguish wheel availability, CI coverage and qualified uses. A platform without a matching wheel
cannot install the pinned release.

| Platform | Wheel | Status |
| --- | --- | --- |
| Linux x86-64 with glibc 2.28 or later | `manylinux_2_28_x86_64` | as the tables below state |
| Windows x86-64 | `win_amd64` | as the tables below state |
| Linux aarch64 with glibc 2.28 or later | `manylinux_2_28_aarch64` | not verified: it installs, and CI builds and smokes it; nothing else is claimed |
| macOS arm64, macOS 11.0 or later | `macosx_11_0_arm64` | not verified: it installs, and CI builds and smokes it; nothing else is claimed |
| Linux with musl or with glibc before 2.28, macOS x86-64, Windows arm64 and other architectures | none | unsupported: no wheel from `0.2.4` on; an installer finds `0.2.3`'s pure wheel or installs nothing; pip 26.1.1 and uv 0.11.19 resolve to that wheel on each, measured offline |
| Free-threaded CPython, such as `3.14t`, and another Python implementation | none | unsupported: the wheels need CPython's stable ABI with the GIL; an installer finds `0.2.3`'s pure wheel or installs nothing; pip 26.1.1 resolves to it on CPython 3.14t, measured offline, and other implementations were not measured |

On Linux the extension loads the system's `libstdc++.so.6` and `libgcc_s.so.1`, which the
`manylinux` tags presume and a stripped container image can lack. The import then fails: the first
`ImportError` of the traceback names the missing library, and Pietto's own, which follows it, does
not.

| Interpreter | Linux x86-64 | Windows x86-64 | macOS arm64 | Linux aarch64 |
| --- | --- | --- | --- | --- |
| CPython 3.12 | Unsupported since 0.2.4. An unpinned install may resolve to 0.2.3, whose compiler and CLI ran on 3.12.14. | Unsupported since 0.2.4. Version 0.2.3 covered compilation on 3.12.10. | Unsupported | Unsupported |
| CPython 3.13 | qualified: compiler and CLI (CI, 3.13.15; Gate 2, 3.13.13) | compile-only (CI, 3.13.15) | not verified | not verified |
| CPython 3.14 | qualified: compiler and CLI (CI, 3.14.10); its extras, SQLite build, `save` and R2 not verified, stated only as measured (P04) | not verified: Windows is claimed on 3.13 only; CI's `Windows 3.14` job runs the Windows tests on 3.14.10, which qualifies nothing | not verified | not verified |
| CPython 3.15 and later | Not verified. The wheel tag permits later GIL-enabled CPython versions. CLI usage follows 3.14.10 and TOML follows 3.13 (TOML 1.0). | Not verified | Not verified | Not verified |
| CPython 3.11 and older | unsupported: the distribution declares `requires-python = ">=3.13"` (`0.2.3`: `">=3.12"`), so an installer refuses it | unsupported, as on Linux | unsupported, as on Linux | unsupported, as on Linux |
| Another Python implementation | unsupported, from 0.2.4: no wheel (see above) | as on Linux | as on Linux | as on Linux |
| Subinterpreters with their own GIL (`concurrent.interpreters`, `InterpreterPoolExecutor`) | unsupported: importing `pietto` there raises `ImportError`; use threads or worker processes | as on Linux | as on Linux | as on Linux |

The native build uses CPython 3.13.13 as the reference for the time and
Unicode cases listed in the `0.2.4` [release notes](../release-notes.md).
Usage text follows the [CLI rules for the running interpreter](python-compile-api-v1.md#equality-law).

Compiler and CLI coverage includes `check`, `emit-sql`, `fmt` and `explain`
for files and projects, `migrate` for files, `migrate --since` for files and with `--list` for projects, `pietto.compiler` and the
diagnostic protocol of `lsp`. For additions in `0.2.7` through `0.2.9` use the scope and
tests under [Features by target](#features-by-target) and [Receipts](#receipts).
For those in `0.2.10` see [Changes in 0.2.10](#changes-in-0210).
Platform-specific restrictions below also apply. An unlisted combination
is unverified.

| Surface | Linux x86-64 | Windows x86-64 | macOS and other platforms |
| --- | --- | --- | --- |
| `emit-sql --project ROOT --all --output DIR` | qualified on CPython 3.13 and 3.14 on supported Linux filesystems (CI) | compile-only on CPython 3.13 (CI runs 3.13.15) | macOS unsupported: `batch_output_platform`; write to stdout, one `--output FILE` or `compile_all_sql(...)` instead ([project invocation](project-cli-json-v2.md#project-invocation)); Linux aarch64 not verified |
| `postgres_rows`, `postgres_adbc` | qualified on CPython 3.13.13 with the lock's exact artifacts (DEP); CPython 3.14 not verified | unsupported: with no null device to name in libpq's file options, both routes refuse an attempt before it connects, after the refused environment variables (`PIE-R2003`) and the pins (`PIE-R2001`, `PIE-R2002`); `postgres_rows` with `PIE-R3999` `null_device_missing` (`AttemptFailed`; CI); `postgres_adbc` with `PIE-R2003` `ambient_connection_profile_conflict` from 0.2.4 (`0.2.3`: `PIE-R3999`, cause `FileNotFoundError`) | not verified |
| `mysql_rows` | qualified on CPython 3.13.13 with the lock's exact artifacts (MySQL witness); CPython 3.14 not verified | not verified: not qualified and not refused | not verified |
| Saved results, relay, jobs and R2 | alpha on CPython 3.13.13 over the PostgreSQL routes (MySQL: [Features by target](#features-by-target)), with the wheel's own SQLite build and ext4 mounted read-write. See [SQLite qualification](#targets-and-accepted-releases). CPython 3.14 is unverified | unsupported: reading a workspace or saved-result name from `pietto.execution` raises `ModuleNotFoundError` for `fcntl`, as in `0.2.3` ([known limitations](../execution.md#known-limitations)); `create_reference_sink` and `ReferenceSinkDescriptor` import, and a call refuses with `PIE-R1009` (`RequestRejected`) | unsupported on Linux aarch64, from 0.2.4: the job store refuses its SQLite build (`workspace_engine_mismatch`) where `0.2.3` accepted a qualified ext4 mount (L3's rehearsal run `47816895531`; PL.148 (4)), a difference that the release notes of `0.2.4` list; on macOS refused with `workspace_platform_mismatch`, as in `0.2.3`; elsewhere not verified |
| `duckdb_arrow` | alpha on CPython 3.13.13 with glibc 2.28 or later (DuckDB v10); CPython 3.14 not verified | not verified | not verified |
| `sqlite_file` | Alpha on CPython 3.13.13 with the [required SQLite build](#targets-and-accepted-releases). Other builds give `PIE-R2002` `engine_build_mismatch` | unsupported: `PIE-R2002` `engine_build_mismatch` | unsupported: `PIE-R2002` `engine_build_mismatch` |
| SQLite SQL run in process by the native cells | See [SQLite qualification](#targets-and-accepted-releases) for the SQL tests under CPython 3.13.13. | Not verified | Not verified |
| `pietto fetch`, local directories and https locations | alpha on CPython 3.13 and 3.14 (Fetch), its https cases against a loopback server with a test CA; the manifest's `source` key is checked on every platform | unsupported: refused before any location or CA file is read (`fetch_destination`) | command unverified. The Linux aarch64 and macOS arm64 jobs cover the crate, including its transport |
| `pietto package pack` and `repin` | alpha; no receipt yet | the same; pins are written through paths, not directory descriptors | the same as Linux |
| `pietto package update` | alpha; no receipt yet | unsupported: refused before anything is read (`fetch_destination`) | the same as Linux |
| `pietto.interop` with an `interop-*` extra | qualified on CPython 3.13 with glibc 2.28 or later, only with the pins of its [table](../interop.md#installing), on the batches that its receipts build (CI, DEP); beside a route's extra not verified ([Features by target](#features-by-target)) | not verified: CI runs only the interop tests that need no PyArrow | not verified |

On Windows, trusted reads treat directory junctions as symbolic links, and
the fallbacks that reading sources and `fmt --write` use there do not
detect every directory race
([trusted source identity](../project-package.md#trusted-source-identity)).
The package's classifiers name Linux and Windows and no other operating
system; the macOS arm64 wheel adds none, since macOS is not verified.

Version 0.2.8 adds the [`analytics` extra](../interop.md#installing).
It selects the same pins as `arrow` and the five `interop-*` extras together,
without the PostgreSQL ADBC driver. The individual qualifications above
remain unchanged. There is no separate qualification for the combined
environment.

## Targets and accepted releases

Pietto accepts one release per target family. Pietto 0.2.7 and earlier
accept PostgreSQL 18.6 and MySQL 8.4.12 where the table names 18.7 and
8.4.13. The MySQL image is tagged `8.4.13.1`; its server calls itself
`8.4.13`, and so does a contract. The server of the older image tagged
`8.4.13` answers the same to `VERSION()`, the only value that Pietto compares,
so Pietto accepts both; `SELECT @@version_with_update` tells them apart
(`8.4.13.1` and `8.4.13.0`). Every receipt for 8.4.13 ran on `8.4.13.1`, so use
that one.
A contract naming a different release of
the selected family is BLOCKED with `PIE-B1003` `target_release_mismatch`.
The [compatibility
policy](compatibility-policy-v1.md#target-releases-and-pins) says what has
run on a release before Pietto accepts it.

The [three-projection patch comparison](../references/patch-projections.md)
is a development experiment. The release checks still apply to every query,
including those projections.

Update a PostgreSQL 18.6 server also when it only runs SQL that Pietto 0.2.7
or earlier emitted: 18.6 can return wrong rows for three outer JOINs with a
constant test and for a JOIN of a table with itself on a unique key, and 18.7
does not. The same holds for MySQL 8.4.12, which can lose rows where such SQL
reads a grouped, DISTINCT, limited or windowed relation twice; 8.4.13 does not.

SQL for MySQL is written for 8.4.13, also that of a single file, which names no
release. Other releases are not verified. In a development test 8.0.46 gave wrong
rows without an error, for example for a `count_distinct` of a `Float` that holds
both zeros, and MariaDB 12.3 refused one statement in eight and gave other values
for some.

| Family | Accepted releases | Identity | Contract target | Receipt |
| --- | --- | --- | --- | --- |
| PostgreSQL | 18.7 | server 18.7, image `postgres:18.7-bookworm` by the digests in `tests/phase66_target_pins.json` | `{"family": "postgres", "release": "18.7"}` | PostgreSQL 18.7; on 18.6 before it Targets, DEP, Gate 2 |
| MySQL | 8.4.13 | server 8.4.13, image `container-registry.oracle.com/mysql/community-server:8.4.13.1` by the digests in `tests/phase66_target_pins.json` | `{"family": "mysql", "release": "8.4.13"}` | MySQL 8.4.13; on 8.4.12 before it Targets, MC families, MySQL witness |
| DuckDB | 2.0.1 | the engine built into the wheel, with `pyarrow==27.0.0`; it reports `v2.0.1` with source id `8d78114e90` ([pin facts](duckdb-arrow-route-v1.md#duckdb-201-pin-facts-d7932)) | `{"family": "duckdb", "release": "2.0.1"}` | DuckDB v10 |
| SQLite | 3.53.2 with exact build checks | Source ID `2026-06-03 19:12:13 d6e03d8c777cfa2d35e3b60d8ec3e0187f3e9f99d8e2ee9cac695fd6fcdf1a24` and 46 compile options. See below. | `{"family": "sqlite", "release": "3.53.2"}` | [SQLite 3.53.2](#receipts), measured cases only |

Pietto 0.2.10 replaces SQLite 3.53.1 with 3.53.2. See the
[upgrade checklist](../upgrading.md#moving-from-029-to-0210).
See the [SQLite 3.53.2 receipt](#receipts) for emitted SQL, `sqlite_file`
and the job store on Linux x86-64 under CPython 3.13.13. The earlier
SQLite native receipt covers 3.53.1 only.

The [SQLite target tests](../development.md#sqlite-target-validation) use
Python's `sqlite3` with a separate shared library. The `sqlite_file` route
and the job store use the wheel's own SQLite. Both builds use the SQLite
source in `libsqlite3-sys` 0.38.2. The [SQL fixture](../../tests/_pietto_sql_sqlite.py),
[route](../../rust/crates/pietto-sql/src/sql/sqlite.rs) and
[job store](../../rust/crates/pietto-jobs/src/_project/project_job_workspace.rs)
each require the same release, source ID and all 46 compile options in order,
including `COMPILER=gcc-14.2.1 20250110 (Red Hat 14.2.1-11)`. Running emitted
SQL on an older SQLite can give [other rows](sqlite-project-v1.md).

Each extra pins exact releases, which the [execution guide](../execution.md#install)
and the [interop guide](../interop.md#installing) list. An environment with
another release of a route's pinned driver, or another PyArrow, is refused
with `PIE-R2002` before any connection: on `duckdb_arrow` another PyArrow
by `execute()` as `RequestRejected`, on `sqlite_file` another build
(`engine_build_mismatch`) by `execute()` as `RequestRejected`, and every other
pin
as `AttemptFailed` when the attempt opens ([Errors](../execution.md#errors)).
When an existing extra's pin may move is the compatibility policy's.

## Changes in 0.2.10

The published wheels contain these changes. The [standalone review tools](#standalone-review-tools)
require their own Linux build. The development checks below do not
extend the [platform qualifications](#interpreters-and-platforms).

| Surface | Scope | Evidence and limits |
| --- | --- | --- |
| Query results | Repairs of queries that could give wrong rows without an error, on each of the four databases and over models. | [Upgrade checklist](../upgrading.md#find-the-queries-that-could-give-wrong-rows). Compile them again and check saved results. |
| Project sessions | Alpha. Explicit [CLI](project-cli-json-v2.md#project-emission-sessions) and [Python sessions](python-compile-api-v1.md#incremental-parsing) can reuse parses, analysis, IR and up to eight verified plans in schema 2 and 4 projects. Two alternating model requests can retain both analyses within the shared budget. | Each call checks current inputs, package pins and contract. Sessions retain no emitted SQL or execution results and write no cache files. The language server can reuse local module parses in schema 2. See [request tests](../../tests/test_cli_emit_sql_request.py) and [CLI tests](../../tests/test_cli_project_emit_sql.py). |
| Selected tables and queries | In schema 2, a named selection can retain its plan after edits to private projections in the same module or its imports, including certain integer filters whose readers stay private and outside the selection. | [Compiler tests](../../tests/test_sql_compile_api.py) compare fresh and reused results. Selecting the edited declaration, compiling a batch or preparing [queries](../../tests/test_execution_api_queries.py) or [checks](../../tests/test_execution_data_checks.py) for execution requires current analysis. |
| Graph keys and outputs | One to four integer or text components. DISTINCT can return shortest distances from the nearest seed. ALL preserves visits and can return paths or bounded distances. | [Literal graphs](../language.md#paths-and-distances) accept depths 0–12 for paths and 0–256 for other ALL forms, subject to expansion limits. Text must match exactly. A NULL prevents an edge match. |
| Table walks | [DISTINCT](../language.md#vertices-from-tables) finds reachable vertices or shortest distances over the whole graph. ALL accepts depths 0–12. Both work in projects on all four engines and in PostgreSQL, MySQL and SQLite files. | [File checks](../../tests/test_sql_file_sets.py) and [project checks](../../tests/test_sql_compile_api.py). For shortest distances the statement counts the reached vertices. Database limits, including MySQL's recursion depth, still apply. Plain [`explain`](semantic-metadata-artifact-v1.md#recursive-walks) describes walks in supported files. |
| SQL Server reports | Alpha. With `--dialect tsql`, [`import scan`](../import.md#convert-a-sql-server-report) lists the batches of T-SQL scripts, and `import convert` turns one read-only report into a new project for PostgreSQL, MySQL, DuckDB or SQLite. SQL Server is an input only. It has no target, connection or execution route. | [Tests](../../tests/test_project_sql_import.py) compile a converted report for each target and run the intermediate and the generated SQL of one on SQLite. No SQL Server has run an original, and no receipt compares the rows of an original with those of its conversion. |
| Model reports | [`--request` or `--fixed-member`](request-v1.md#generate-a-report-for-one-member) for dbt and Cube on PostgreSQL and for Cube on SQLite. Select a declared dimension, measure, path or named strict key. | Keep the [full grain](../models.md#export-one-report-at-its-original-grain). [Measure plans](project-cli-json-v2.md#measures) describe when to recompute a selected model measure. The [export checks](#fixed-report-checks) cover synthetic data. |
| Index advice and MySQL statistics | Alpha. [`--index-advice`](index-advice-v1.md) for one named PostgreSQL or MySQL project query or table, and [`--statistics`](index-advice-v1.md#where-the-options-apply) for a MySQL one. | [Tests](../../tests/test_sql_index_advice.py). Advice and counts are estimates. They prove no key and no plan, and no receipt covers them. |
| Editor | Alpha. [Signature help, inlay hints, semantic tokens and rename](../editor-lsp.md#optional-editor-features), and incremental edits. A client asks for each when it connects. | [Server tests](../../tests/test_cli_lsp.py). No receipt covers an editor. |
| `explain FILE` | [Written JOINs](semantic-metadata-artifact-v1.md#joined-relations), [local tables](semantic-metadata-artifact-v1.md#local-relations) and [walks](semantic-metadata-artifact-v1.md#recursive-walks) of a single file. | [Tests](../../tests/test_cli_let_binding_cli_json_metadata.py). An explicit VALUES body, a set operation, a JOIN from a model path, `total(...)` and grouping sets are refused. |

### Fixed report checks

On 2026-12-30 a Pietto development wheel generated dbt packages and
Cube YAML on Linux x86-64 with CPython 3.13.13. Separate test clients
ran the queries against synthetic data.

* **[dbt](dbt-export-v1.md#fixed-reports)** on PostgreSQL 18.7.
  dbt Core 1.12.8 with dbt-postgres 1.11.0 built 12 packages under
  `--warn-error`. All 156 data tests passed and the 154 report rows
  matched independent calculations. Nullable text retained `C` collation.
  A deliberately duplicated line key failed its test. These fixed reports
  supply SQL models without reusable MetricFlow metrics.
* **[Cube](cube-export-v1.md#fixed-reports)** with Node 22.24.0 and
  `@cubejs-backend/schema-compiler` 1.8.40. The offline planner's SQL
  matched direct requests on 257 data sets for each of 20 PostgreSQL
  18.7 reports and 17 SQLite 3.53.1 reports. Checks compared all columns
  together, including multiplicities, and each dimension alone. A single
  dimension can combine equal values from different keys. The checks
  used local engines and did not exercise a hosted Cube service.
* **[SQLite limits](cube-export-v1.md#sqlite-reports)** apply with
  `export-cube --dialect sqlite`. Integer, decimal text, date text and
  text outputs become string dimensions. Time dimensions, ordered or
  limited reports and SQL containing reserved template characters are
  refused. Three further SQLite reports hit this last check because
  their decimal overflow guards contained braces.

### Standalone review tools

Build the [Linux review tools](../../tools/pietto-review/README.md)
separately. They operate outside the installed CLI and Python API.

* [`pietto-cache`](../../tools/pietto-review/CACHE.md#explain-a-hit-or-miss)
  can explain a hit, miss or bypass on stderr. Its optional private local
  store holds one complete successful batch, which can contain SQL and
  literals. Package projects bypass the store. It cannot reuse individual
  declarations across processes.
* [`pietto-mcp`](../../tools/pietto-review/MCP.md#try-the-protocol)
  uses local stdio. Python SDK 1.30.0 exercised the 2025-11-25
  handshake and sent typed 2025-06-18 messages. SDK 2.4.1 exercised
  2026-07-28 request metadata and legacy mode.
  The launcher fixes one query or a set of model fields. Only detailed
  query review exposes [field lineage](../../tools/pietto-review/MCP.md#trace-query-fields).
  SQL and source paths stay hidden by default. The server offers no
  database execution or network listener.
* [`pietto-import`](../../tools/pietto-review/FEDERATION.md) can plan a
  report over several databases and recheck the plan offline. Its
  `run-federation` command [evaluates two to four approved SQLite files](../../tools/pietto-review/FEDERATION.md#run-a-synthetic-join)
  with synthetic data in memory. It contacts no server.

### Offline warehouse compilation

[Snowflake, BigQuery, Trino and Redshift](warehouse-sql-v1.md) are
compile-only targets. The CLI accepts a file or a schema 2 project.
Python accepts a project, batch or model request. Files and projects
can use [integer totals](warehouse-sql-v1.md#integer-totals),
[ranking windows](warehouse-sql-v1.md#ranking-windows),
[navigation, moving aggregates and `qualify`](warehouse-sql-v1.md#navigation-aggregates-and-window-filters),
[integer literal walks](warehouse-sql-v1.md#literal-graphs) and
[one keyed backward ASOF join on dates](warehouse-sql-v1.md#backward-asof-joins).
Projects can read [typed query parameters](warehouse-sql-v1.md#query-parameters)
of type `Int`, `Bool`, `Text` or `Date`, including nullable forms. Each
emitted read has its own placeholder. Automatic literal binding is unavailable.

The [offline checks](warehouse-sql-v1.md#evidence) compared portable SQL
on SQLite 3.53.1 and adapted statements on DuckDB 2.0.1.

Separate smoke tests ran SQL from the earlier 0.2.10 candidate `bac74d10`
directly against synthetic data outside Pietto. BigQuery and Snowflake
each ran one statement wrapping 20 queries. Both checks matched all 122
expected rows, including duplicates, without comparing final row order.
On local Trino 484, 143 queries returned the expected rows and three
failed with the expected numeric overflow. No query ran on Redshift.
On 2026-12-30 local Trino 484 also ran 2,191 random statements from a
development build of 0.2.10. All returned the rows of an independent
calculation. One of them ran into the time limit until
`enable_dynamic_filtering` was `false`.

**All four services remain unverified.** These checks do not qualify
any service version or establish performance. Pietto provides no driver,
data check, change, execution route or result reader for these targets.
The table below covers PostgreSQL, MySQL, DuckDB and SQLite.

## Features by target

| Surface | PostgreSQL 18.7 | MySQL 8.4.13 | DuckDB 2.0.1 | SQLite 3.53.2 |
| --- | --- | --- | --- | --- |
| `check` | qualified, dialect-independent (CI, Gate 2). A project checks [ties](../language.md#rows-that-tie-in-an-order) before binding a `limit` parameter | as PostgreSQL | as PostgreSQL | as PostgreSQL |
| Single-file `emit-sql FILE --dialect` | Qualified within [single-file limits](../capabilities.md) (CI, Gate 2) | Qualified within single-file limits (CI, Gate 2), including [integer totals and sort keys](../language.md#mysql-file-int-totals) | Unsupported. The command rejects this dialect with exit 2. A single-file `duckdb.arrow` source gives `PIE-S2306`. | [SQLite single files](../language.md#sqlite-single-files). See [build and qualification](#targets-and-accepted-releases). |
| Project `emit-sql --project` | Qualified for the tested forms (CI, Gate 2, Targets). Checks [ties](../language.md#rows-that-tie-in-an-order) with independent `bind-safe` slots. | Qualified for the tested forms (Targets, MC families, PFX E4B count). Same check for `bind-safe` slots. [FULL JOIN](../language.md#mysql-project-full-join) takes direct, supported cross-input equalities. | Qualified for the [forms in DuckDB v10](duckdb-arrow-route-v1.md#admission). See [0.2.7 additions](#what-shipped-in-027) for later forms. | [SQLite forms](sqlite-project-v1.md#admission). Some cases, including Boolean join keys, rely on [native tests only](sqlite-project-v1.md#qualification). |
| [`emit-change`](cli-json-v1.md#emit-change) | One named change in a file, or in a selected module of a schema 1 or 2 project | Same | Same, including single files | Same |
| [Model measures](../models.md) in project queries, including a [JSON request](request-v1.md) | Alpha. Direct and merged plans and totals (Order reports) | Alpha. Direct and merged plans and totals within the [repeated-read limits](../language.md#mysql-relations-that-a-statement-reads-twice) (Order reports) | Alpha. Direct and merged plans and totals in [stages](duckdb-arrow-route-v1.md#multiple-stages) (Order reports) | Alpha. Direct and [merged plans](sqlite-project-v1.md#measures-of-several-relations) and totals with integer-backed Decimal inputs (Order reports) |
| [`describe`](semantic-catalog-v1.md) | The models of a file or project, dialect-independent (CI, Gate 2) | as PostgreSQL | as PostgreSQL | as PostgreSQL |
| [Recursive `let`](../language.md#recursive-relation-lets) over literals | Single file and explicit-module project | Same | Explicit-module project | Same as PostgreSQL |
| Recursive `let` over source columns, `union distinct` ([0.2.10](#changes-in-0210)) | Reachability or shortest distances in a single file or explicit-module project | Same, subject to MySQL's recursion limit | Both forms in explicit-module projects only | Same as PostgreSQL |
| Recursive `let` over source columns, `union all limit` | Explicit-module project, depth 0–8 in 0.2.9. [0.2.10](#changes-in-0210) accepts 0–12 in files and projects. | Same | Explicit-module project only, depth 0–8 in 0.2.9 and 0–12 in 0.2.10 | Same as PostgreSQL |
| [`numeric` without digits](../project-package.md#numeric-without-digits) | A project checks values against the declared `Decimal(p, s)` on `postgres_rows` and `postgres_adbc`. No receipt covers this storage. | No such storage | No such storage | No such storage |
| [`Duration`](../language.md#duration-sql) | Single files and projects, returned by `postgres_rows` and `postgres_adbc`; no receipt runs one, and CI replays what a server of this release returned | The same, returned by `mysql_rows` | [Projects](duckdb-arrow-route-v1.md#durations), returned by `duckdb_arrow` (alpha); no receipt runs one | [Single files](../language.md#sqlite-single-files) and [projects](sqlite-project-v1.md#durations), whose results `sqlite_file` returns (alpha). The 3.53.2 tests include duration results and failures |
| [`Instant`](../language.md#instant-sql) and the zone `"UTC"` | Single files and projects, returned by `postgres_rows` and `postgres_adbc`; no receipt runs one, and CI replays what a server of this release returned | The same, returned by `mysql_rows` | [Projects](duckdb-arrow-route-v1.md#instants), returned by `duckdb_arrow` (alpha); no receipt runs one | [Projects](sqlite-project-v1.md#instants), returned by `sqlite_file` (alpha). The 3.53.2 tests include UTC results and reloading a bundle. Single files refuse it |
| Another [time zone](../language.md#time-zone-sql) than `"UTC"` | Single files and projects, by the server's rules, returned by `postgres_rows` and `postgres_adbc`; no receipt runs one, and CI replays what a server of this release returned | The same from 1970 to 2037, with the server's time zone tables, returned by `mysql_rows` | [Projects](duckdb-arrow-route-v1.md#instants), by the rules of the DuckDB in the wheel, returned by `duckdb_arrow` (alpha); no receipt runs one, and CI runs the SQL | No |
| [`capabilities --project`](capability-report-v1.md) | One schema 2 query and its contract | Same | Same from 0.2.8, usage error on 0.2.7 | Same from 0.2.8, usage error on 0.2.7 |
| `--rewrite-rules v2`, the default of `emit-sql`, `compile_sql`, `compile_all_sql` and `compile_query` | alpha ([computes only what the result needs](../language.md#computes-only-what-the-result-needs)); files and projects | as PostgreSQL, and [reads a relation once beside its own total](../language.md#one-read-of-a-relation-beside-its-own-total) | no rule: the statement of `off` | no rule: the statement of `off` |
| `--rewrite-rules v1` of project `emit-sql`, `compile_sql` and `compile_all_sql` | alpha ([rewrite rules](../language.md#rewrite-rules), Rewrites); rule set `v1` holds R1, `not in` as guarded NOT EXISTS reads, and R3, a DISTINCT over distinct input as a plain SELECT | unsupported: BLOCKED `PIE-B1003` `rewrite_rules_not_admitted` | as MySQL | as MySQL |
| [Cube export](cube-export-v1.md) | Alpha, stdout YAML including [model views](cube-export-v1.md#models) on Linux x86-64 (Cube 1.8). [Fixed reports](#fixed-report-checks) in 0.2.10. | unsupported | unsupported | Unsupported in 0.2.9. 0.2.10 accepts [fixed reports only](cube-export-v1.md#sqlite-reports). |
| [`pietto contract`](contract-snapshot-v1.md) `snapshot-query`, `draft`, `check` | alpha: the catalog query run with `psql` in the pinned image; draft and check of its snapshot (Contract snapshots); draft from a `pg_dump` schema dump (Contract inputs) | alpha: as PostgreSQL, with `mysql` and `mysqldump` | alpha: the query run through DuckDB's Python API (the `duckdb` client is not measured); draft from `EXPORT DATABASE`, dbt artifacts, Arrow IPC and Parquet (Contract inputs) | alpha: the query run through Python's `sqlite3` (the `sqlite3` client is not measured); draft from the text that its `.schema` prints, taken from `sqlite_schema` |
| [`pietto import`](../import.md) `scan`, `convert`, `dbt`, `compare-contracts`, `compare-results` | alpha: [the forms of its page](../import.md#see-what-converts), seven of ten TPC-H reports among them with the keys of the tables, into a new project or [a module of one](../import.md#add-a-report-to-a-project), checked by tests that compile each converted project (CI, Gate 2); no receipt compares the rows of the original and the converted query. [T-SQL reports](#changes-in-0210) convert to each of the four targets. `dbt` reads the artifacts of dbt Core 1.12.8, checked over fixtures that it compiled with dbt-postgres 1.11.0 | alpha: as PostgreSQL; no project of a real dbt-mysql was tried with `dbt` | alpha: as PostgreSQL, without `trim` and `round` of an average or a quotient; `dbt` untried | alpha: as PostgreSQL, with [SQLite's own spelling of days](../import.md#duckdb-and-sqlite), without `round` and casts to a date, a text or a decimal type; a `Decimal` that the file keeps as an integer or as text is read only where its value does not count; `dbt` refuses the target |
| Verification of never-`None` fields and keys by `execute()` | By default from the catalog, with `verify="data"` from the data, over `postgres_rows` or `postgres_adbc` (Declared keys) | The same over `mysql_rows` (Declared keys) | Automatic checks of the data, for the fields that the statement reads and the keys on which it relies | The same as on DuckDB |
| [`compile_checks` and `check`](../execution.md#data-checks) | alpha over `postgres_rows` and `postgres_adbc` (Data checks) | alpha over `mysql_rows` (Data checks) | alpha over `duckdb_arrow` (Data checks) | alpha over `sqlite_file`; a rule outside SQLite's project forms is refused by `compile_checks` (Data checks) |
| `pietto export-dbt` | alpha ([dbt export](dbt-export-v1.md#status)): on Linux x86-64 with dbt Core `1.12` (dbt-core `1.12.8`, dbt-postgres `1.11.0`), its package parsed and built with the `view` and `table` materializations, in dbt's default mode and under `--warn-error` (dbt 1.12). [Semantic models](dbt-export-v1.md#semantic-models) and metrics were also checked with MetricFlow 0.214.0 on views (dbt semantic models). See [fixed report checks](#fixed-report-checks) for 0.2.10. Another dbt minor or materialization is unverified. Packages are written on Linux and Windows and refused on macOS. | unsupported: the contract must be PostgreSQL's (`emission_contract_schema`) | unsupported: as MySQL | unsupported: as MySQL |
| Execution routes with `compile_query` and `execute` | `postgres_rows`, `postgres_adbc`: qualified ([Execution routes](#execution-routes)) | `mysql_rows`: qualified | `duckdb_arrow`: alpha (DuckDB v10; [status](duckdb-arrow-route-v1.md#status)) | [`sqlite_file`](sqlite-project-v1.md#status) (alpha). See [execution routes](#execution-routes). |
| Query bundles (`export_bundle`, `load_bundle`) | qualified (Gate 2) | qualified (Gate 2, MySQL witness) | alpha, with the route; not verified: DuckDB v10 predates it | Alpha with the route. The 3.53.2 tests cover export and reload |
| `save`, `save_recoverable`, `recover`, `relay_live` and jobs | alpha (Gate 2; Qualified 3.13 beside it; [saved-result API](../execution.md#saved-result-api)) | not verified: no receipt runs them on MySQL; R2 refuses the forms of [Refusals](#refusals) ([known limitations](../execution.md#known-limitations)) | unsupported: `PIE-R1003` ([DuckDB Arrow route](../execution.md#duckdb-arrow-route)) | unsupported: `PIE-R1003` ([SQLite file route](../execution.md#sqlite-file-route)) |
| TLS | qualified: `require` with SCRAM-SHA-256, which without a caller's `ca_file` encrypts but does not verify the server, and with one verifies the server's certificate and host name against it (DEP; [TLS](#tls)) | qualified: one profile, a caller's CA with certificate and server-identity verification (MySQL witness; [TLS](#tls)) | —: in process, with no connection | —: in process, with no connection |
| `pietto.interop` | the functions of the five extras are qualified on the batches that their receipts build, on the platforms above (CI, DEP, Sparse COO; [field admission](../interop.md#field-admission)); a `postgres_rows` or `postgres_adbc` batch, with the route's extra beside an interop extra, is not verified: it is expected to work but not tested on its own ([installing](../interop.md#installing)) | as PostgreSQL, for a `mysql_rows` batch | as PostgreSQL, for a `duckdb_arrow` batch | as PostgreSQL, for a `sqlite_file` batch |
| `pietto lsp` | qualified: the diagnostic protocol (CI); alpha (CI): partial analysis, the editor-only messages, formatting of the open buffer, document symbols, workspace symbols, import links, completion, hover, definition, references and the [contract help](lsp-editor-facts-v1.md#contract-help) ([editor support](../editor-lsp.md)) | as PostgreSQL | as PostgreSQL | as PostgreSQL |
| The VS Code extension | [Extension `0.5.0`](../editor-lsp.md#the-pietto-extension-for-vs-code) requires Pietto `0.1.10` or later. [CI](https://github.com/MianliWang/pietto-vscode-extension/actions/runs/52589708857) checked [`e8fc0b5`](https://github.com/MianliWang/pietto-vscode-extension/commit/e8fc0b53edf386dffe37087a49ac68ebf96ababa) with Pietto `0.1.10` through `0.1.12` and `0.2.0` through `0.2.9` on Linux, plus the Windows host with `0.2.9`. See [vocabulary sync](../editor-lsp.md#the-vocabulary-file-alpha). | as PostgreSQL | as PostgreSQL | as PostgreSQL |

A successful [change report](cli-json-v1.md#emit-change) still says
`catalog: not_read` and `execution: not_run`. Its SQL includes literal values.
It gives no evidence of binding, permissions or the rows affected.
For recursion, `union distinct` returns each reachable vertex once.
Over sources it uses a recursive CTE. MySQL ends one after 1,000 steps by
its default `cte_max_recursion_depth`: a walk over 1,000 or more edges, and
with `as distances` also each walk that reaches a cycle and more than 1,000
vertices. No platform receipt covers this form yet.
`union all limit N` keeps paths through the inclusive depth. Over sources
it expands to joins and UNION ALL. Depth does not bound the number of rows.
The new key and output forms have no platform receipt yet.

## Execution routes

| Route | Target and pins | Status | Receipt |
| --- | --- | --- | --- |
| `postgres_rows` | PostgreSQL 18.7; `pyarrow==27.0.0`; the client is built into the wheel | qualified on Linux x86-64, CPython 3.13.13 | PostgreSQL 18.7; on 18.6 DEP with `3.3.9`: TLS 18/18, bounded delivery, early close, cancellation and a typed `Timestamp`; nested results and the other column types last ran with the `0.1.10` pins ([support matrix](../execution.md#support-matrix)); Qualified 3.13 beside it |
| `postgres_adbc` | PostgreSQL 18.7; `adbc-driver-postgresql==1.13.0`; `pyarrow==27.0.0`; the ADBC driver manager is built into the wheel | qualified on Linux x86-64, CPython 3.13.13 | PostgreSQL 18.7; on 18.6 DEP: its TLS cells and the lifetime of an exported Arrow batch; Qualified 3.13 beside it |
| `mysql_rows` | MySQL 8.4.13; `pyarrow==27.0.0`; the client is built into the wheel | qualified on Linux x86-64, CPython 3.13.13 | MySQL 8.4.13; on 8.4.12 MySQL witness |
| `duckdb_arrow` | DuckDB 2.0.1 in process, built into the wheel; `pyarrow==27.0.0` | alpha on Linux x86-64, CPython 3.13.13, glibc 2.28 or later | DuckDB v10; CI's Arrow readiness cell runs seven real queries on CPython 3.13 and 3.14 |
| `sqlite_file` | SQLite 3.53.2 in the wheel with `pyarrow==27.0.0` | alpha on Linux x86-64, CPython 3.13.13 | See [build and qualification](#targets-and-accepted-releases). |

### TLS

`postgres_rows` and `postgres_adbc` take TLS `sslmode="require"`, with
SCRAM-SHA-256 ([PostgreSQL rows](../execution.md#postgresql-rows)). By
default, with no `ca_file`, the connection is encrypted but the server's
certificate is not checked; with a `ca_file` that the caller supplies in
`PostgresAccess` the server's certificate must chain to that file and name
the host. `postgres_adbc` checks it as libpq's `verify-full`, which reads
the certificate's common name when it has no subject alternative name of the host's
kind (IP address or DNS name);
from 0.2.4 `postgres_rows` checks it with its own TLS client, which reads
only the subject alternative names and takes no server certificate that is
marked as a CA, so a certificate that names the host only in its common name
is refused there ([release notes](../release-notes.md)). The last receipt
before the switch is L4's Gate 2 on tree `e383f1fc` of `f1c098ab`, which
passed at 11:15:49Z on 2026-12-08, as L3's on tree `9b1d6927` of
`f5e4e250` passed at 21:59:27Z on 2026-12-07, each on its qualified wheel:
no `PostgresAccess` in the 1,212 engine cells of either names a CA, and the
1,021 cells that ask `postgres_rows` or `postgres_adbc` for `require` gave
`0.2.3`'s records byte for byte against PostgreSQL 18.6 with TLS on; with
a CA, `postgres_rows`' own TLS client ran only RG-SW-23's reproducer,
refusing such a certificate in the handshake, against a test server, not
PostgreSQL, with a CA that the test makes; before
it, DEP's 18 TLS cells of both routes, 4 of them without a CA,
passed with `psycopg[binary]==3.3.9` on PostgreSQL 18.6. On PostgreSQL
18.7 the same TLS cells passed in the receipt
[PostgreSQL 18.7](#feature-and-historical-receipts), RG-SW-23's difference
among them.
`sslmode="disable"`, with no TLS, is accepted only for `127.0.0.1` and
`::1`. Any other `sslmode`, such as `verify-ca` or `verify-full`, and
`ca_file="system"`, a system CA store, are unsupported: `PIE-R1002`
`access_profile_not_admitted`
before any connection. Client certificates and revocation lists have
*no spelling*: `PostgresAccess` has no field for them, and Pietto names
none to either client.

`pietto fetch` and `pietto package update` take TLS 1.3 or 1.2 from one
client of Pietto's own for https locations and fetch's sources: the server's certificate must chain to a certificate
of the CA file passed with `--ca-file`, the only roots it trusts, and name
the location's host or IP address in a subject alternative name, before any
request byte is sent; it reads no system store, environment variable or
proxy, sends no client certificate, checks no revocation and resumes no
session
([Fetching dependencies](../project-package.md#fetching-dependencies)).
Like every `pietto` command, it does not start while `OPENSSL_ia32cap` or
`OPENSSL_armcap` is set ([Effects](../execution.md#effects)).

`mysql_rows` takes one profile: the `ca_file` that the caller supplies in
`MySQLAccess`, with certificate and host-name verification always on,
loopback included ([MySQL rows](../execution.md#mysql-rows)); the
system's CA store is never trusted beside it. From 0.2.4 the host name is
read only from the certificate's subject alternative names, never from its
common name. A server certificate that is its own CA is refused. The MySQL
witness's six cases ran through it, on 8.4.12 and again
in the receipt [MySQL 8.4.13](#feature-and-historical-receipts).

The TLS clients of `postgres_rows`, `mysql_rows`, `pietto fetch` and `pietto
package update` are rustls with the AWS-LC crypto provider (`aws-lc-rs`), compiled into the
wheel; `postgres_adbc` keeps the TLS of the installed driver's libpq. They
offer the hybrid post-quantum key exchange X25519MLKEM768 first, with
X25519, P-256 and P-384 after it, and also verify certificate signatures with
ECDSA P-521, ECDSA with SHA-512 or ML-DSA, and handshake signatures with ECDSA
P-521 or ML-DSA; the TLS versions, cipher suites, trusted roots and checks
above are unchanged. The channel binding of `postgres_rows` still
needs a server certificate signed with RSA or ECDSA, so one signed with
ML-DSA fails with `PIE-R2004`, as one signed with Ed25519 or Ed448 does.
Their receipts above predate this provider and ran with *ring*, which
offered X25519, P-256 and P-384 only; AWS-LC has so far run only against
the TLS test servers of Pietto's own tests.

## Refusals

A refusal during `check` holds for every target. *No spelling* means that
there is no syntax or API for the feature. For additional examples see
[capabilities by mode](../capabilities.md). The
[compatibility policy](compatibility-policy-v1.md#scope) incorporates the
relevant `check`, refused and BLOCKED examples from the `0.2.3` revision.
Later releases can open a refusal under that policy. The current contract
page for a feature governs when a historical example differs.

| Form | Targets | Refusal | Documented in |
| --- | --- | --- | --- |
| `--rewrite-rules v1` | MySQL, DuckDB and SQLite projects | BLOCKED `PIE-B1003` `rewrite_rules_not_admitted` | [Rewrite rules](../language.md#rewrite-rules) |
| Nested results (`collect`, `unnest`) | MySQL and SQLite projects | BLOCKED `PIE-B1003` `collect_not_admitted` or `unnest_not_admitted`, on SQLite `query_shape_not_admitted`; join the rows and read them flat | [Nested relations](../language.md#nested-relations-collect-and-unnest) |
| Nested results | single files | check `PIE-S2801` | [Nested relations](../language.md#nested-relations-collect-and-unnest) |
| Nested results on `postgres_adbc` | PostgreSQL | `PIE-R1003` `collection_route_not_admitted` before any connection | [Bounded Collect and Unnest](../execution.md#bounded-collect-and-unnest) |
| Grouping extensions (ROLLUP, CUBE, GROUPING SETS) | `schema_version = 1` projects | check `PIE-S2319`; projects of schema 2 on every target and single files take them, including [measures computed in parts](../language.md#measures-of-several-relations-in-one-query). A key after `by` in `total` must be present in every set | [Subtotals and totals](../language.md#subtotals-and-totals) |
| Automatic fan-out repair or reaggregation of a plain aggregate | all | an aggregate, or an aggregate window, that may read rows a JOIN repeats is refused, also where the JOIN stands in a table or an earlier query that it reads, and the message has a text for each reading: `PIE-S2333` in projects, or `PIE-S2381` after `PIE-S2312` in a project relation that mixes an aggregate with another projection without GROUP BY; `PIE-S2381` in single files; `count()`, `sum(1 for ...)`, `min`, `max` and `count_distinct` are exempt from this check on explicit JOINs. In the block of the JOIN itself `first`, `last` and the `any` and `all` of a group are `PIE-S2334`. Over a table or query that has the JOIN, `any` and `all` are exempt, and `first` and `last` are `PIE-S2104`. [Implicit paths to many rows](../language.md#aggregates-beside-a-model) also restrict counts of rows. A model measure reads each row of its relation once per group, even [where the query repeats them](../language.md#measures-of-several-relations-in-one-query) | [Aggregates and grouping](../language.md#aggregates-and-grouping), [diagnostics](diagnostics.md#semantic-diagnostics) |
| A public aggregate state | all | *no spelling*: an aggregate gives its finished value only, and an aggregate inside another is check `PIE-S2311` | [Aggregates and grouping](../language.md#aggregates-and-grouping), [Deferred subjects](../roadmap.md#deferred-subjects) |
| A dependency's table or query selected for project SQL, or a package-root statement used for a bundle, saved results, jobs, relay or R2 | Package roots (schema 4) | A dependency selector gives `emission_selector`. Unsupported execution entries give `PIE-R1004` `package_root_query_not_admitted`. Schema 3 as a project gives `config_schema`. | [Compiling a package-root project](../project-package.md#compiling-a-package-root-project) |
| A built-in table function other than `generate_series(Int, Int, Int)`, and a user-written table function | all | check `PIE-S2373` in projects; a single file refuses every table function with `PIE-S2352` | [Relation blocks](../language.md#relation-blocks-and-relation-references) |
| `generate_series(Int, Int, Int)` | MySQL, DuckDB and SQLite projects | MySQL BLOCKED `PIE-B1003` `table_function_not_admitted`; DuckDB and SQLite BLOCKED `PIE-B1003` `query_shape_not_admitted`, on DuckDB beside the details that the statement's shape draws, such as `source_count_not_admitted` when it is the only input | [Relation blocks](../language.md#relation-blocks-and-relation-references), [DuckDB compile refusals](duckdb-arrow-route-v1.md#compile-refusals), [SQLite compile refusals](sqlite-project-v1.md#compile-refusals) |
| A PostgreSQL extension function, such as `similarity` | all | check `PIE-S2103` `Unknown function` | [diagnostics](diagnostics.md#semantic-diagnostics) |
| A function or plugin SPI | all | *no spelling* | [Deferred subjects](../roadmap.md#deferred-subjects) |
| Database-native arrays on all targets and JSON on SQLite | projects | No array type or corresponding project storage. SQLite has no JSON storage contract. See the supported JSON and binary representations on the other targets. | [Emission contract values](../project-package.md#emission-contract-values) |
| `matches(...)` | SQLite | Project emission is BLOCKED with `PIE-B1003` `expression_not_admitted`. Single files refuse with `PIE-B1000`. | [Emission rules](../project-package.md#emission-rules) |
| A `Decimal` `/` or `%` whose divisor, or whose dividend that can be `None`, reads a header parameter | MySQL projects | BLOCKED `PIE-B1003` `decimal_operand_not_admitted`: MySQL SQL tests it and so writes it twice; bind it to a `let` name | [Decimal division](../language.md#decimal-division) |
| More than 61 inputs to one SELECT | MySQL single files | `PIE-B1000`, including JOINs that compute totals | [Statement limits](../language.md#statements-too-large-for-the-server) |
| A `sum` or an `avg` of a `Decimal` whose argument has more than 46 digits, or of a value whose digits Pietto does not count | MySQL single files | `PIE-B1000`: MySQL clamps a stored DECIMAL total past 65 digits without an error | [Aggregates and grouping](../language.md#aggregates-and-grouping) |
| `first_value`, `last_value` or `nth_value` with EXCLUDE TIES over a ROWS frame that leaves out the current row, where PostgreSQL can misread it | PostgreSQL | BLOCKED `PIE-B1003` `window_first_value_exclude_ties_not_admitted`, or with the name of the other function, in projects; refused `PIE-B1000` in single files | [Windows](../language.md#windows) |
| `round` of a `Float` with digits | all | check `PIE-S2104` | [Expressions](../language.md#expressions) |
| A read of a relation `let` with `capture` lines by `exists`, `in` or `scalar` | DuckDB and SQLite projects | BLOCKED `PIE-B1003` `query_shape_not_admitted`. Write the test as `any(i.k == a.k and i.n > 1 for i in items)`. | [DuckDB compile refusals](duckdb-arrow-route-v1.md#compile-refusals), [SQLite compile refusals](sqlite-project-v1.md#compile-refusals) |
| `--literal-policy bind-safe` | DuckDB and SQLite projects | BLOCKED `PIE-B1003` `literal_policy_not_admitted`. Use declared parameters with the default `preserve` policy. | [Examples by mode](../capabilities.md#compare-the-same-file-in-two-modes), [DuckDB](duckdb-arrow-route-v1.md#compile-refusals), [SQLite](sqlite-project-v1.md#compile-refusals) |
| Decimal arithmetic with more than 38 decimal places | DuckDB | BLOCKED `PIE-B1002` `decimal_scale_limit_exceeded`, at the operation. Admitted integer and Decimal operations check overflow, and integer ones a zero divisor, at execution, and admitted `Float` operations, `/` included, a result outside binary64, a zero divisor and a non-zero result rounded to 0. | [Arithmetic](duckdb-arrow-route-v1.md#arithmetic) |
| A `UUID` as an asof JOIN key or the return value of `first`, `last` or a window | DuckDB and SQLite projects | BLOCKED `PIE-B1003` with the detail of the clause, such as `aggregate_not_admitted`. Both targets admit `UUID` as a `group by`, `order by`, DISTINCT or window key and as the argument of `count` and `count_distinct`. Conditions and conditional values take a `UUID` as on PostgreSQL. | [DuckDB admission](duckdb-arrow-route-v1.md#admission), [SQLite admission](sqlite-project-v1.md#admission) |
| Saved results, relay, jobs and R2 | DuckDB | `PIE-R1003` | [DuckDB Arrow route](../execution.md#duckdb-arrow-route) |
| Single-file DuckDB query SQL | DuckDB | `emit-sql FILE --dialect duckdb` is a usage error (exit 2). A `duckdb.arrow` source in a single file gives `PIE-S2306`. Use `emit-change` for a change block. | [DuckDB local path](../capabilities.md#duckdb-local-path) |
| Another DuckDB release | DuckDB | BLOCKED `PIE-B1003` `target_release_mismatch`. From `0.2.4`, the wheel uses its bundled engine. An installed `duckdb` package is ignored. | [DuckDB Arrow route](../execution.md#duckdb-arrow-route) |
| An asof JOIN with a `UUID`, `Decimal` or `Bytes` key | SQLite projects | BLOCKED `PIE-B1003` `join_condition_not_admitted`. Every other `on` takes each test that a `where` takes. | [Admission](sqlite-project-v1.md#admission) |
| A read of a field of an `enum` | DuckDB and SQLite projects | BLOCKED `PIE-B1003` `enum_storage_not_admitted`. Declare the field as `Text`. PostgreSQL and MySQL projects read one. MySQL must distinguish the labels under the column's collation. | [Emission contract values](../project-package.md#enum-storages) |
| A read of a `Json` or nested field, or of a `Decimal` of more than 18 digits or without digits | SQLite projects | BLOCKED `PIE-B1003` `field_type_not_admitted`. A shape may declare such a field that the query does not read. | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| A moving window `avg` of an `Int` or a `Float` | SQLite projects | BLOCKED `PIE-B1003` `window_not_admitted`. Named and inline windows over rows and groups can use supported keys. | [Admission](sqlite-project-v1.md#admission) |
| A window `sum` of a `Float` without a cumulative frame or a whole partition | SQLite projects | BLOCKED `PIE-B1003` `window_sum_frame_not_admitted` | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| `round` or `%` of a `Float`, a chain that begins or ends with a `Float`, holds a `Decimal` and is not [one `BETWEEN`](../language.md#chains-with-a-float), as `f <= price <= cost` with more than 15 digits, `like` with a pattern that is no literal, or a `Text` literal that holds NUL | SQLite projects | BLOCKED `PIE-B1003` `expression_not_admitted` | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| `abs` in an aggregate's argument | all | check `PIE-S2315` | [SQLite projects](../language.md#sqlite-projects), [Deferred subjects](../roadmap.md#deferred-subjects) |
| Saved results, relay, jobs and R2 | SQLite | `PIE-R1003` | [SQLite file route](../execution.md#sqlite-file-route) |
| A different SQLite build or a platform other than Linux x86-64 | `sqlite_file` execution | `PIE-R2002` `engine_build_mismatch` before any file opens | [SQLite file route](../execution.md#sqlite-file-route) |
| `Text` that holds NUL | SQLite projects | a literal: BLOCKED `PIE-B1003` `expression_not_admitted`; a parameter: `PIE-R1006` `parameter_value_mismatch:<i>:<tag>`; a stored value: `PIE-R2007` `source_value_out_of_range` | [Differences from PostgreSQL and MySQL](sqlite-project-v1.md#differences-from-postgresql-and-mysql), [Execution](sqlite-project-v1.md#execution) |
| A SQLite capability-facts profile for editors | SQLite | *no spelling* | [Deferred subjects](../roadmap.md#deferred-subjects) |
| A `sum` or an `avg` of a `Decimal` value of more than 46 digits | MySQL projects | BLOCKED `PIE-B1004` `decimal_sum_limit_exceeded`: MySQL clamps a total past 65 digits without an error | [Aggregates and grouping](../language.md#mysql-project-sumint-forms) |
| An `Int` `/` or `%` whose [guard](../language.md#int-division) repeats an operand's read of an `intersect` or `except` whose rows hold no `Float` | MySQL projects | BLOCKED `PIE-B1003` [`relation_read_limit_exceeded`](../language.md#mysql-relations-that-a-statement-reads-twice); a divisor that stands in the SQL as a literal other than 0 and, for `/`, 1 has no guard | [`Int` division](../language.md#int-division) |
| A `Float` `*` or `/` whose operand reads a header parameter, a bind-safe `?`, another relation other than by `scalar r.field`, or by it a relation over an `intersect` or `except` whose rows hold no `Float`, and a `Float` `%` | MySQL projects | BLOCKED `PIE-B1003`: `float_operand_parameter_not_admitted` for the parameter or `?`; `float_operand_relation_not_admitted` for the other relation; `relation_read_limit_exceeded` for such a set; `float_remainder_not_admitted` for `%` outside its one cell | [`Float` arithmetic](../language.md#mysql-float-arithmetic-cell), [capability page](../capabilities.md) |
| FULL JOIN on anything but `==` or `same_value` of two `Int`, `Float` or `Duration` fields, joined by `and` | PostgreSQL projects | BLOCKED `PIE-B1003` `full_join_operand_type_not_admitted` for a field of another type, such as `Text`, `Date` or `Decimal`, which the other three project targets take, `full_join_operand_not_admitted` for an equality with a constant or a computed value, such as `o.status == "open"`, and `full_join_condition_not_admitted` for an inequality, an `or` or another filter, such as `o.amount > 5`. Write the JOIN as [a `union all`](../project-package.md#a-full-join-as-a-union-all). | [Emission rules](../project-package.md#emission-rules) |
| FULL JOIN on an inequality or a disjunction | MySQL projects | BLOCKED `PIE-B1003` `full_join_not_admitted`. Supported direct cross-input equalities, `==` or `same_value`, joined by `and` can emit SQL. | [MySQL project FULL JOIN](../language.md#mysql-project-full-join) |
| `stddev` of an `Int` | MySQL | BLOCKED `PIE-B1003` `stddev_int_not_admitted` in projects; refused `PIE-B1000` in single files | [Emission rules](../project-package.md#emission-rules) |
| A `Float` key of GROUP BY, of a `select distinct` of several columns or of a window, or a `Float` column of a UNION DISTINCT, INTERSECT or EXCEPT, that comes from a `stddev`, `variance`, `pvariance` or `pstdev` result, or from a test of one | MySQL projects | BLOCKED `PIE-B1003` `variance_key_not_admitted`: the two databases compute its last digits differently | [MySQL's `Float` keys](../language.md#mysql-float-keys) |
| R2 when the final sort computes a key that no output shows, such as `select id` then `order by -id` | PostgreSQL and MySQL | `PIE-R1004` `recovery_order_key_not_admitted` before workspace access or connection. Ordinary execution and bundles retain the calculation. | [Saved-result API](../execution.md#saved-result-api) |
| R2 (`save_recoverable`, `recover`) of a form that `0.1.11` refused, of the forms opened since, of MC's forms and `Float` arithmetic, and of a query whose SQL [reads a relation twice by its name](../language.md#mysql-relations-that-a-statement-reads-twice) | MySQL | `PIE-R1004` `recovery_form_not_admitted` before any workspace access or connection; only the check of the first page (`refinement_sql_not_admitted`) comes after it, so a query that an earlier one refuses keeps that refusal (`recovery_paired_form_not_admitted`, `recovery_statement_time_not_admitted` for `now()`, `refinement_comparison_not_admitted`, `parameter_output_not_admitted`) | [Known limitations](../execution.md#known-limitations) |
| R2 of a query whose measures need [several SELECTs](../language.md#measures-of-several-relations-in-one-query) or that has a [total](../language.md#totals-and-shares) | PostgreSQL and MySQL | `PIE-R1004` `measure_plan_not_admitted` before workspace access or connection; `save` takes it | [Saved-result API](../execution.md#saved-result-api) |
| R2 of a paired form | MySQL | `PIE-R1004` `recovery_paired_form_not_admitted` | [Saved-result API](../execution.md#saved-result-api) |
| An `Int` `/` or `%` of which an operand reads a parameter or a bind-safe `?` and can be `None` for another reason, or holds the body of a `let` with capture lines in a query with a `?`; an `Int` `/` with such a read whose dividend can be `None` and whose divisor holds arithmetic, a conversion, `abs` or a relation read | MySQL projects | BLOCKED `PIE-B1003` `binary_operator_not_admitted` | [`Int` division](../language.md#int-division) |

### MySQL paired forms

The first row still limits single-file emission. The remaining rows identify
the original project examples for recovery checks. Project emission now
checks operands, result types and statement context independently of those
examples. R2 still refuses each paired project form with
`recovery_paired_form_not_admitted`. Passing the emission checks alone does not
qualify a statement for recovery.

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

### Release evidence for 0.2.7

The [publication record](../releases/0.2.7.md)
binds these checks to release commit
[`0b11f5c31`](https://github.com/MianliWang/pietto/commit/0b11f5c31661cf941358ae4f88b17d8423a47664).
A green workflow establishes only what its jobs ran.

| Evidence | Scope |
| --- | --- |
| [Linux CI](https://github.com/MianliWang/pietto/actions/runs/49871380520) and [Windows and macOS](https://github.com/MianliWang/pietto/actions/runs/49874295661) | See [compiler tests for change reports](../../tests/test_cli_emit_change.py), [recursive relation emission](../../tests/test_sql_compile_api.py) and [capability reports](../../tests/test_cli_capabilities.py). These are checks of compilation and diagnostics. |
| [macOS fetch](https://github.com/MianliWang/pietto/actions/runs/49871380696) | Targeted build and named-pipe checks. The macOS CLI remains unverified. |
| [Release wheels](https://github.com/MianliWang/pietto/actions/runs/49874300799) and [checksums](https://github.com/MianliWang/pietto/releases/download/v0.2.7/SHA256SUMS) | Four native wheels. The publication record links the Linux x86-64 wheel to release Gate 2 and two local rebuilds. |

### Feature and historical receipts

The receipts named CI, Qualified 3.13, Targets and Gate 2 below identify
historical runs. They do not give the totals for `0.2.7`. For example,
DuckDB v10 predates the additional [emission](../../tests/test_sql_duckdb_emission.py)
and [execution](../../tests/test_execution_api_duckdb_arrow.py) cases in
`0.2.7`. Keep each receipt limited to the cases it actually measured.

A receipt is named by the cells it covers. Its corpus is what it ran; its
SQL or plan digest is the one that the receipt binds and that this page can
cite from the repository, and `not bound` where there is none. Natural
CI's `Qualified 3.13` job is CI evidence of the cells it runs, beside the
integration host's receipts; alone it qualifies no cell.

A receipt holds for the server release that it names. PostgreSQL 18.7 and
MySQL 8.4.13 replaced 18.6 and 8.4.12 on 2026-12-23, and what ran on them
before that is in the receipts `PostgreSQL 18.7` and `MySQL 8.4.13`. Unless
a receipt names a later release, its server runs, including CI's,
`Qualified 3.13`, Targets, Gate 2, DEP and MySQL witness, used
18.6 and 8.4.12. The two-database matrices of `MC families` and `PFX E4B
count` have not run on the new releases.

The SQLite native receipt used 3.53.1, source ID
`2026-05-05 10:34:17 c88b22011a54b4f6fbd149e9f8e4de77658ce58143a1af0e3785e4e6475127e9`.
Of its 46 compile options, only the compiler differed between the SQL tests
(`COMPILER=clang-22.1.3`) and the Linux x86-64 wheel
(`COMPILER=gcc-14.2.1 20250110 (Red Hat 14.2.1-11)`).

From 0.2.4 a receipt that ran the pure build before the switch stays the
receipt of a cell whose SQL text, plan or records the native build gives
byte for byte, which the conformance corpus checks against `0.2.3`; the
execution families whose driver changed, `postgres_rows`, `mysql_rows`,
`duckdb_arrow`, `sqlite_file` and the job store's SQLite, were qualified
again on the native build (PL.141 (2); the receipt is the drivers'
[requalification](../development.md#native-validation) in L3's Gate 2 on
tree `9b1d6927` of `f5e4e250` on 2026-12-07, on the native wheel that it
built by the release recipe, under CPython 3.13.13 on Linux x86-64:
PL.123's SQLite campaign, in which the job store and `sqlite_file`
accepted the wheel's SQLite as the qualified build, the 33 files of that
tree's `Qualified 3.13` job ran 1,883 tests with no failure and 90 listed
skips, and `tests/test_execution_api_sqlite_file.py` ran 110 tests with no
skip; the 724 emissions of `tests/test_sql_sqlite_native.py`, all native
and each equal to the Python implementation's document, 692 of them with
the SQL that their receipts bind and 32 of them refusals; and the 1,212
engine cells against the pinned PostgreSQL 18.6 and MySQL 8.4.12 images
and the 942 database-free execution cells, `duckdb_arrow`'s and
`sqlite_file`'s among them, equal to `0.2.3`'s stored records but
RD-R-W9-51's one registered cell, the engine cells 1,200 byte for byte and
R-W9-37's 12 timing cells; L4's Gate 2 ran it again on the wheel that it
built, on tree `e383f1fc` of `f1c098ab` on 2026-12-08, with the same
counts but 1,884 `Qualified 3.13` tests; beside it, the PostgreSQL and
MySQL execution probes ported to the native build, on `main` since L4,
ran on native wheels before L5 only as development evidence, outside
Gate 2; and the CI, `Qualified 3.13`, Targets and Gate 2 rows below are
still the pure build's runs on `5233358b`).

| Receipt | Build, interpreter and platform | Corpus | SQL or plan digest | Cells |
| --- | --- | --- | --- | --- |
| PostgreSQL 18.7 | Linux x86-64, CPython 3.13.13, on 2026-12-23: the server image `postgres:18.7-bookworm` by the digests in `tests/phase66_target_pins.json`, and native wheels of the integration tree that moved the release, one built by the release recipe and one development build | [Explicit target conformance](../development.md#explicit-target-conformance), 75 cases; the [execution probes](../../tests/_pietto_execution_api_probe.py) of `postgres_rows` and `postgres_adbc` with their TLS cells; 72 [live row cases](../../tests/_pietto_execution_rows_public.py) on both routes; the 24 shapes of the [joint acceptance](../../tests/_pietto_execution_joint_acceptance.py) on both routes, saved results and R2 among them, judged MATCHED; the catalog query of [offline contracts](contract-snapshot-v1.md) and the exported query; the 255 PostgreSQL replays of the SQLite cells, each with the stored rows, names and types; two sets of 100 seeds of the rewrite differential and 300 seeds of the two-database differential, no difference; the live test of declared keys; the golden dbt package, built as views and as tables | not bound | project `emit-sql` on PostgreSQL, `postgres_rows`, `postgres_adbc`, TLS, saved results, R2 |
| MySQL 8.4.13 | the same platform, day and two wheels, and the server image `container-registry.oracle.com/mysql/community-server:8.4.13.1` by the digests in `tests/phase66_target_pins.json` | [Explicit target conformance](../development.md#explicit-target-conformance), 75 cases; the [execution probes](../../tests/_pietto_execution_api_probe.py) of `mysql_rows`; the six cases of the MySQL witness below ([its program](../../tests/_pietto_execution_api_mysql_native.py)), with TLS; 112 [live row cases](../../tests/_pietto_execution_rows_public.py); the 24 shapes of the [joint acceptance](../../tests/_pietto_execution_joint_acceptance.py), judged MATCHED; the catalog query of [offline contracts](contract-snapshot-v1.md), a draft and its check; the 300 seeds of the two-database differential, with PostgreSQL 18.7; the live test of declared keys | not bound | project `emit-sql` on MySQL, `mysql_rows`, TLS |
| Order reports | Development wheel on Linux x86-64, CPython 3.13.13, 2026-12-25 | [Five queries and the equivalent request for the first](../models.md#run-the-five-reports), [project checks](../../tests/test_repo_docs_examples.py) | not bound | Four-target project emission and the [worked rows](../models.md#check-the-numbers) on PostgreSQL 18.7, MySQL 8.4.13, DuckDB 2.0.1 and SQLite 3.53.1. No qualification of a release, execution route or export. |
| Dialect checks | CPython 3.13.13 on Linux x86-64, PostgreSQL 18.6, MySQL 8.4.12, DuckDB 2.0.1 with PyArrow 26.0.1, SQLite 3.53.1 | [PostgreSQL and MySQL rows](../../tests/_pietto_execution_rows_public.py), [DuckDB Arrow](../../tests/test_execution_api_duckdb_arrow.py) and [SQLite SQL](../../tests/test_sql_sqlite_native.py) | not bound | Focused checks on development builds. The rows campaign passed 56 PostgreSQL cases on both routes with each of the hex and escape bytea formats, and 77 MySQL cases. The Arrow and SQLite SQL tests exercise binary fields, predicates, joins and aggregate results. These checks do not qualify a release wheel. |
| Numeric checks | CPython 3.13.13 on Linux x86-64, PostgreSQL 18.6, MySQL 8.4.12, DuckDB 2.0.1 with PyArrow 26.0.1, SQLite 3.53.1 | [PostgreSQL expressions](../../tests/test_sql_postgres_expressions.py), [MySQL public rows](../../tests/_pietto_execution_rows_public.py), [DuckDB Arrow execution](../../tests/test_execution_api_duckdb_arrow.py), [SQLite SQL](../../tests/test_sql_sqlite_native.py) and [SQLite file execution](../../tests/test_execution_api_sqlite_file.py) | not bound | PostgreSQL `Int` operands, exact Decimal sums and the checked `Int` totals of MySQL, Decimal join keys of DuckDB, and the checked `Float` operations, sums and averages of SQLite projects, also compared with PostgreSQL 18.6, and their `Decimal` fields in each storage, also compared with Python's `decimal`. The one type of a computed `Decimal`: 2,000 generated Decimal statements gave the same rows on all three ([generated forms](../../tests/_pietto_harness_generated_forms_differential.py)). The failures of a `Float` `/` and of a `Decimal` past its type, and their `detail`: the rows campaign passed 69 PostgreSQL cases on both routes and 112 MySQL cases, and the Arrow tests cover DuckDB |
| CI | [natural exact-head CI `46996419168`](https://github.com/MianliWang/pietto/actions/runs/46996419168) on `5233358b`, green: `Compiler / Package 3.12`, the six `Runtime 3.12` partitions and `Python 3.12` on CPython 3.12.14, the same jobs on 3.13.15 and on 3.14.10, all on `ubuntu-latest`; `Windows 3.12`, `Windows 3.13` and `Windows 3.14` on `windows-latest` with 3.12.10, 3.13.15 and 3.14.10 | the test areas of each job in `.github/workflows/ci.yml` at that head; on Windows the parser, semantic, IR, plan, SQL, project, CLI and results tests, the `sqlite_file` route's tests, which there assert its refusal, and the package smoke without an extra | not bound | compiler and CLI, `check`, `emit-sql`, `lsp` and interop on Linux; compile-only on Windows |
| Qualified 3.13 | the same run's `Qualified 3.13` job: uv's CPython 3.13.13 on `ubuntu-latest`, with the `arrow` extra | the files that apply the storage class or the SQLite class, and one R2 shape, `param_r2`, on `postgres_rows` and `postgres_adbc` against PostgreSQL 18.6, judged MATCHED | not bound | evidence beside Gate 2 for saved results, jobs, R2, `sqlite_file` and the PostgreSQL routes |
| Targets | the same run's `Target postgres` and `Target mysql` jobs on CPython 3.13.15, against the images that `tests/phase66_target_pins.json` pins, and its `Target conformance aggregate` job, which verifies both receipts | the target manifest: 60 cases and 181 public documents per target ([explicit target conformance](../development.md#explicit-target-conformance)) | not bound | project `emit-sql` on PostgreSQL and MySQL |
| Gate 2 | the Python 3.13 Gate 2 on tree `ba5b7e28` of `5233358b`: 37,353 passed, 326 skipped, on the integration host, CPython 3.13.13, Linux x86-64 ([Gate 0](../phases/phase-82/route.md#gate-0)) | the whole repository | not bound | Linux CPython 3.13 cells |
| DEP | runs on the integration host after `0.2.2` with `psycopg[binary]==3.3.9`: CPython 3.13.13, Linux x86-64, PostgreSQL 18.6 ([execution guide](../execution.md), [status](../status.md)) | the 18 TLS cells of both PostgreSQL routes, 4 of them without a CA, and the lifecycle cases; the NumPy interop cells with `numpy==2.5.5` | not bound | the PostgreSQL routes, TLS, interop |
| MySQL witness | the six historical `mysql_rows` native cases (rows, empty, schema, bundle, cancel and deadline) with `pyarrow==26.0.1`: CPython 3.13.13, Linux x86-64, MySQL 8.4.12 before the native wheel requalification above ([execution guide](../execution.md)) | those six cases | not bound | `mysql_rows`, MySQL TLS |
| MC families | MC's and E4B's preregistered two-database matrices on PostgreSQL 18.6 and MySQL 8.4.12 ([MC qualification](../mysql-catchup/completion-audit.md#qualification)) | each family's frozen list | not bound | MySQL project emission of those forms |
| PFX E4B count | M1-4's native run ([PFX record](../phases/phase-82/route.md#pfx-record)): the statements that `emit-sql --project` writes for its forms byte for byte (checked on CPython 3.13.13, Linux x86-64), run once against the pinned PostgreSQL 18.6 and MySQL 8.4.12 images | 49 `count` forms, 31 of them neighbours, over E4B's chain C table, its nullable-declared `DOUBLE` columns `NOT NULL` and then nullable and holding NULLs, on 16 seeds: each result equal to a float8 oracle in 784 cells, both databases failing with 22003 in the same 191 | not bound | MySQL project emission of the `count`s of an operation that M1-4 opens, and their `CASE` SQL |
| DuckDB v10 | preregistration v10's run of Phase79's native matrix through `pietto.execution`'s public names on the native wheel, DuckDB `2.0.1` in the extension, its one unit accepted on its first attempt on 2026-12-09: cancellation and a deadline ended as `CANCELLED` and `DEADLINE`, and every public sub-case passed but C24's `overflow after batches forward` (RD-R-W9-51) and C03 c, whose shadowing `_duckdb` module the route no longer checks or loads (RD-PL150-5); beside it, a Rust probe of the engine's extensions, collations, functions and settings; CPython 3.13.13, Linux x86-64 (v8's run binds `0.2.3`'s Python route; [DuckDB native qualification](../development.md#duckdb-native-qualification)) | `tests/_pietto_execution_duckdb_native_cases.py` | not bound | `duckdb_arrow`, DuckDB emission |
| DuckDB resources | CPython 3.13.13 on Linux x86-64, development wheels, on 2026-12-22: the defaults on the integration host (glibc 2.43), the ceilings on a 40-core cluster node | At the [defaults](duckdb-arrow-route-v1.md#resources), 37 queries over TPC-H and shop data at scales 0.1 and 1, all complete under `ExecutionLimits` of 2,097,152 rows, 512 MiB and 600 seconds (at scale 1 one of them returns 1,500,000 rows, above the default `max_rows`); the 37 at scale 0.1, and the 28 at scale 1 that ran under the limits before, gave the same rows. At the ceilings, a capture of 16 GiB, 16 threads, and a statement that fails under a memory limit of 16 GiB and completes under 32 GiB | not bound | `duckdb_arrow`'s `resources`, their defaults and ceilings |
| SQLite 3.53.2 | Linux x86-64, CPython 3.13.13, PyArrow 27.0.0, read-write ext4, 2026-12-31. A development wheel built by the release recipe and a separate shared library with the [same source ID and options](#targets-and-accepted-releases). | The seven files of `Qualified 3.13` ran locally with 2,553 passes and no skips, including 1,458 [SQL](../../tests/test_sql_sqlite_native.py) and 279 [file execution](../../tests/test_execution_api_sqlite_file.py) cases. | not bound | SQL, `sqlite_file` and the job store for the cases run. Release CI and wheel reproduction are separate checks. |
| SQLite native | Original SQLite 3.53.1 SQL and execution cases on Linux x86-64 under CPython 3.13.13 and 3.12.13. Native wheels were requalified on 3.13.13 as recorded above. See [qualification](sqlite-project-v1.md#qualification). | Cases of `tests/test_sql_sqlite_native.py` and `tests/test_execution_api_sqlite_file.py` at the time of each run, plus the PostgreSQL replays R1–R3 for the recorded forms. | each replayed entry's `postgres_sql_sha256` in `tests/fixtures/sqlite/postgres_replay_r1.json`, `postgres_replay_r2.json` and `postgres_replay_r3.json` | `sqlite_file`, SQLite emission |
| Contract snapshots | Linux x86-64, CPython 3.13.13, native development wheel, PostgreSQL 18.6 and MySQL 8.4.12 in their pinned images, DuckDB 2.0.1 and SQLite 3.53.1 through their Python APIs, on 2026-12-21 | Each target's catalog query over TPC-H as the hand contracts of the scoring model describe it (on SQLite in `STRICT` tables), with keys, foreign keys and tables of edge cases: each snapshot read back with the facts that the draft and check rules use (not PostgreSQL's `indnullsnotdistinct`, MySQL's `max_sort_length` or SQLite's `foreign_keys` setting); the draft of each target's TPC-H project differs from the hand contract only in reviewed ranges and lengths, and verifies the same queries with the same SQL (PostgreSQL 18, MySQL 10, DuckDB 25, SQLite 11 statements); `check` exits 0 on each unchanged database and reports `source_column_missing` after a column is renamed on PostgreSQL and MySQL | not bound | [Offline contracts](contract-snapshot-v1.md) |
| Contract inputs | Linux x86-64, CPython 3.13.13, native development wheel, dumps of `pg_dump` 18.6 and `mysqldump` 8.4.12 in the pinned images, DuckDB 2.0.1's `EXPORT DATABASE`, the statements of SQLite 3.53.1's `sqlite_schema`, dbt Core 1.12.8 with dbt-duckdb 1.12.0, PyArrow 26.0.1 and DuckDB 2.0.1 as writers, on 2026-12-22 | Each schema dump of the databases of Contract snapshots drafts the module and contract that the snapshot of the same database drafts, but for the relations whose columns a dump does not state, each named in the review; the dbt artifacts of one DuckDB project, an Arrow IPC file and stream and a Parquet file draft their columns, with every promise in the review; dbt artifacts of the PostgreSQL and MySQL adapters are not measured | not bound | [Offline contracts](contract-snapshot-v1.md#other-inputs) |
| Cube 1.8 | Linux x86-64, Node 22.24.0, `@cubejs-backend/schema-compiler` 1.8.40 and the native wheel under CPython 3.13.13 on 2026-12-13 | Offline compilation of 331 different YAML documents covering 336 cubes. All 943 dimensions retained their types and one-dimension SQL included the original query or physical table. A separate file added a count measure to each cube. Against PostgreSQL 18.6, the six golden cubes matched direct queries on all 30 dimensions and six counts. The compiler rejected a duplicate cube and a brace in SQL. The 64-byte alias control exceeded PostgreSQL's identifier bound. | not bound | [Cube export](cube-export-v1.md) |
| [Cube model views](cube-export-v1.md#models) | Linux x86-64, CPython 3.13.13, Node 22.24.0 with `@cubejs-backend/schema-compiler` 1.8.40 and Node 24.24.0 with 1.6.79 on 2026-12-25 | Both compilers accepted the TPC-H models offline. On PostgreSQL 18.7 the planners' SQL for `orders_view` matched the rows of `m03` and `by_ship_mode` with multiplicity, including on empty inputs and TPC-H at scale 0.1. Both planners also distinguished missing rows from matched rows in groups on calculated dimensions. See the [name restrictions](cube-export-v1.md#models) and [limit on ambiguous path entries](cube-export-v1.md#refusals). | not bound | [Cube export](cube-export-v1.md) |
| Fetch | Linux x86-64, [push CI on `ceac5fee1`](https://github.com/MianliWang/pietto/actions/runs/49196976909), native wheels on CPython 3.13.15 and 3.14.10 | Local and loopback HTTPS sources, CA and pin checks, placement and refusal before output. | not bound | [Package fetch](../project-package.md#fetching-dependencies) |
| Data checks | Linux x86-64, CPython 3.13.13, native development wheels, PostgreSQL 18.6 and MySQL 8.4.12 in their pinned images with their default collations, DuckDB 2.0.1 in process, and SQLite 3.53.1 as the release recipe builds it, on 2026-12-22 | `check()` over 44 rules of two modules (42 on `mysql_rows` and 40 on `sqlite_file`) and pairs of seeded tables with NULLs, repeated keys, orphans and values that break a type, a domain or a condition: 25 pairs on each server route, 12 on `duckdb_arrow`, 8 on `sqlite_file`. Each count and each sample is one that the rules' oracle computes from the same rows, or the rule is `UNPROVEN` over a field or a key that these rows break. The statement logs show one READ ONLY transaction for each attempt, and no statement for violating rows unless `samples` asks for them. | not bound | [Data checks](../execution.md#data-checks) |
| Rewrites | Linux x86-64, native development wheel, PostgreSQL 18.6 on 2026-12-13 | Two sets of 100 seeds compared result bags. The four-target checks compare project CLI and API behavior, including refusals. | not bound | [Rewrite rules](../language.md#rewrite-rules) |
| Sparse COO | Linux x86-64, CPython 3.13.13, native wheel at `b801604c5` with the pinned SciPy extra | Sparse batch with the release consumer and adapter tests of coordinate ordering, duplicates, bounds and copy semantics. | not bound | [SciPy](../interop.md#scipy) |
| Declared keys | Linux x86-64, Gate 2 Rust tests on `ceac5fee1` ([declared-key audit](../phases/phase-87/completion-audit.md#acceptance)), PostgreSQL 18.6 and MySQL 8.4.12 on 2026-12-13 | Execution tests checked scans in the attempt's transaction, duplicate and nullable keys, composite keys, signed zero and text comparisons, error paths and the unchanged statement stream with the option off. | not bound | [Declared-key verification](../execution.md#declared-key-verification) |
| dbt semantic models | Linux x86-64, development wheel, PostgreSQL 18.7 with `C` collation, on 2026-12-25 | A PostgreSQL project with related orders, lines, customers and nations. dbt-core 1.12.8 and dbt-postgres 1.11.0 parsed and built the exported views under `--warn-error`. With dbt-metricflow 0.16.0 and MetricFlow 0.214.0, `mf validate-configs` passed and `mf query` across all 12 metrics agreed with Pietto on six questions, including empty tables, in UTC and America/Sao_Paulo. | not bound | [Semantic models](dbt-export-v1.md#semantic-models) |
| dbt 1.12 | `pietto export-dbt` of the native `manylinux_2_28_x86_64` wheel built from the integration candidate, under CPython 3.13.13 on Linux x86-64, on 2026-12-13; dbt-core `1.12.8` with dbt-postgres `1.11.0` (dbt-adapters `1.25.0`, psycopg2-binary `2.9.13`) in a hash-locked environment of 60 packages under CPython 3.13.13; PostgreSQL 18.6 ([dbt versions](dbt-export-v1.md#dbt-versions)) | the package that it writes for the golden project of `pietto-emit`'s dbt export tests, four models over the nine storages of [Types](dbt-export-v1.md#mapping), an ordered `limit` query among them: `dbt parse` offline, its manifest equal to the export's contracts, column types and quoting, sources, `depends_on` edges, `meta.pietto` and descriptions; `dbt build` as views and as tables, each in the default mode and under `--warn-error`, every model holding the rows of its VERIFIED SQL run directly and every view column's catalog type equal to its `data_type`; two negative controls, a `bigint` declared over `integer` failing dbt's check and an `integer` declared over `smallint` passing it but not the catalog check; R10's refusal | not bound | `pietto export-dbt` |
| P04 | Phase81 P04's measurements on CPython 3.14.4 and 3.14.5 ([P04 record](../phases/phase-81/route.md#p04-record)) | its runs | not bound | none: CPython 3.14's extras, SQLite build, `save` and R2 stay not verified |
