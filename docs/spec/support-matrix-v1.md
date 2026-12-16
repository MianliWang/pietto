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
- **from 0.2.4**: `0.2.4`, the first release of the native build, is the
  first release that carries the cell as this page states it; until it is
  published the cell describes `main`.
- **from 0.2.5**: `0.2.5`, the first release of package compilation, is
  the first release that carries the cell as this page states it; until it
  is published the cell describes `main`.
- **no release yet**: no release carries the cell, and none is named to
  carry it yet; the cell says what it waits for.

The additions on `main` for `fetch` and manifest sources, dbt and Cube
export, `to_scipy_coo`, `verify_keys` and `--rewrite-rules v1` (including
its refusals) have **no release yet**. They wait for the first release
that includes them. For these additions use the named
[receipts](#receipts) below, even in a cell shared with an older feature.
Single-file PostgreSQL integer widening, MySQL and DuckDB project
Decimal sums and DuckDB same-type Decimal join keys also have **no
release yet**. For their exact scope see the [numeric guide](../numeric-types.md).
Use the numeric checks below for these additions. DuckDB v10 covers
the earlier forms. The [DuckDB Arrow route](duckdb-arrow-route-v1.md#admission)
also admits additional predicates, DISTINCT, scalar expressions, arithmetic,
aggregates and JOINs, plus binary and JSON fields. These additions have
**no release yet**. See [DuckDB emission tests](../../tests/test_sql_duckdb_emission.py),
[Arrow execution tests](../../tests/test_execution_api_duckdb_arrow.py)
and [native qualification](../development.md#duckdb-native-qualification)
for their checks. The earlier receipt covers only the forms tested then.
Other cells that name no release are `from 0.2.3`.

## Interpreters and platforms

From `0.2.4` Pietto ships only native wheels: one `cp313-abi3` wheel for
each platform below, which installs on CPython 3.13 or later (PL.149 (2)), and
no sdist (PL.143 (7)). Each wheel builds its native code, its SQLite and its DuckDB
engine in. From 0.2.4:

| Platform | Wheel | Status |
| --- | --- | --- |
| Linux x86-64 with glibc 2.28 or later | `manylinux_2_28_x86_64` | as the tables below state |
| Windows x86-64 | `win_amd64` | as the tables below state |
| Linux aarch64 with glibc 2.28 or later | `manylinux_2_28_aarch64` | not verified: it installs, and CI builds and smokes it; nothing else is claimed |
| macOS arm64, macOS 11.0 or later | `macosx_11_0_arm64` | not verified: it installs, and CI builds and smokes it; nothing else is claimed |
| Linux with musl or with glibc before 2.28, macOS x86-64, Windows arm64 and other architectures | none | unsupported: no wheel from `0.2.4` on; an installer finds `0.2.3`'s pure wheel or installs nothing; pip 26.1.1 and uv 0.11.19 resolve to that wheel on each, measured offline |
| Free-threaded CPython, such as `3.14t`, and another Python implementation | none | unsupported: the wheels need CPython's stable ABI with the GIL; an installer finds `0.2.3`'s pure wheel or installs nothing; pip 26.1.1 resolves to it on CPython 3.14t, measured offline, and other implementations were not measured |

| Interpreter | Linux x86-64 | Windows x86-64 | macOS | Linux aarch64 and other architectures |
| --- | --- | --- | --- | --- |
| CPython 3.12 | unsupported, from 0.2.4: the wheels declare `Requires-Python: >=3.13` (PL.149 (2)), so an installer resolves to `0.2.3`, whose cells cover it (qualified: compiler and CLI, CI on 3.12.14) | as on Linux (`0.2.3`: compile-only, CI on 3.12.10) | as on Linux | as on Linux |
| CPython 3.13 | qualified: compiler and CLI (CI, 3.13.15; Gate 2, 3.13.13) | compile-only (CI, 3.13.15) | not verified | not verified |
| CPython 3.14 | qualified: compiler and CLI (CI, 3.14.10); its extras, SQLite build, `save` and R2 not verified, stated only as measured (P04) | not verified: Windows is claimed on 3.13 only; CI's `Windows 3.14` job runs the Windows tests on 3.14.10, which qualifies nothing | not verified | not verified |
| CPython 3.15 and later | not verified, from 0.2.4: the abi3 wheel installs, and nothing is verified there; the command line's usage text is that of CPython 3.14.10 ([Python compile API](python-compile-api-v1.md#equality-law)), and `pietto.toml` and other TOML inputs are read as CPython 3.13's `tomllib` reads them (TOML 1.0) | as on Linux x86-64, not verified | not verified | not verified |
| CPython 3.11 and older | unsupported: the distribution declares `requires-python = ">=3.13"` (`0.2.3`: `">=3.12"`), so an installer refuses it | unsupported, as on Linux | unsupported, as on Linux | unsupported, as on Linux |
| Another Python implementation | unsupported, from 0.2.4: no wheel (see above) | as on Linux | as on Linux | as on Linux |

On every interpreter the native build answers as CPython 3.13.13, the
reference interpreter, where the pure build followed the interpreter it
ran on, in the cells that the release notes of `0.2.4` list
(a `Timestamp` at `24:00:00`, and module import names and R2's `purpose`, read with Unicode 15.1's tables); the command line's usage text still
follows the interpreter's own `argparse`, as the
[Python compile API](python-compile-api-v1.md#equality-law) states.

The compiler and CLI are `check`, `emit-sql`, `fmt` and `explain` of
single files and projects, `migrate` of one file and the diagnostic
protocol of `lsp`, with `pietto.compiler`; the rest of `lsp` is alpha
([Features by target](#features-by-target)).
The surfaces beyond them narrow as follows; a surface not named on a
platform is not verified there.

| Surface | Linux x86-64 | Windows x86-64 | macOS and other platforms |
| --- | --- | --- | --- |
| `emit-sql --project ROOT --all --output DIR` | qualified on CPython 3.13 and 3.14 on supported Linux filesystems (CI) | compile-only on CPython 3.13 (CI runs 3.13.15) | macOS unsupported: `batch_output_platform`; write to stdout, one `--output FILE` or `compile_all_sql(...)` instead ([project invocation](project-cli-json-v2.md#project-invocation)); Linux aarch64 not verified |
| `postgres_rows`, `postgres_adbc` | qualified on CPython 3.13.13 with the lock's exact artifacts (DEP); CPython 3.14 not verified | unsupported: with no null device to name in libpq's file options, both routes refuse an attempt before it connects, after the refused environment variables (`PIE-R2003`) and the pins (`PIE-R2001`, `PIE-R2002`); `postgres_rows` with `PIE-R3999` `EXECUTION_NULL_DEVICE` (`AttemptFailed`; CI); `postgres_adbc` with `PIE-R2003` `EXECUTION_AMBIENT_CONNECTION_PROFILE` from 0.2.4 (`0.2.3`: `PIE-R3999`, cause `FileNotFoundError`) | not verified |
| `mysql_rows` | qualified on CPython 3.13.13 with the lock's exact artifacts (MySQL witness); CPython 3.14 not verified | not verified: not qualified and not refused | not verified |
| Saved results, relay, jobs and R2 | alpha on CPython 3.13.13 over the PostgreSQL routes (MySQL: [Features by target](#features-by-target)), with the wheel's own SQLite build and ext4 mounted read-write (Gate 2; Qualified 3.13 beside it); CPython 3.14 not verified, although from 0.2.4 the SQLite build check passes on every interpreter | unsupported: reading a workspace or saved-result name from `pietto.execution` raises `ModuleNotFoundError` for `fcntl`, as in `0.2.3` ([known limitations](../execution.md#known-limitations)); `create_reference_sink` and `ReferenceSinkDescriptor` import, and a call refuses with `PIE-R1009` (`RequestRejected`) | unsupported on Linux aarch64, from 0.2.4: the job store refuses its SQLite build (`WORKSPACE_PROFILE_SQLITE`) where `0.2.3` accepted a qualified ext4 mount (L3's rehearsal run `47816895531`; PL.148 (4)), a difference that the release notes of `0.2.4` list; on macOS refused with `WORKSPACE_PROFILE_PLATFORM`, as in `0.2.3`; elsewhere not verified |
| `duckdb_arrow` | alpha on CPython 3.13.13 with glibc 2.28 or later (DuckDB v10); CPython 3.14 not verified | not verified | not verified |
| `sqlite_file` | alpha on CPython 3.13.13 with the wheel's own SQLite build, the measured build (SQLite native); any other build unsupported: `PIE-R2002` `SQLITE_BUILD` | unsupported: `PIE-R2002` `SQLITE_BUILD` | unsupported: `PIE-R2002` `SQLITE_BUILD` |
| SQLite SQL run in process by the native cells | qualified on the measured build under CPython 3.13.13 (SQLite native) | not verified | not verified |
| `pietto fetch`, local directories and https locations | alpha on CPython 3.13 and 3.14 (Fetch), its https cases against a loopback server with a test CA; the manifest's `source` key is checked on every platform | unsupported: refused before any location or CA file is read (`fetch_destination`) | command unverified. The Linux aarch64 and macOS arm64 jobs cover the crate, including its transport |
| `pietto.interop` with an `interop-*` extra | qualified on CPython 3.13 with glibc 2.28 or later, only with the pins of its [table](../interop.md#installing), on the batches that its receipts build (CI, DEP); beside a route's extra not verified ([Features by target](#features-by-target)) | not verified: CI runs only the interop tests that need no PyArrow | not verified |

On Windows, trusted reads treat directory junctions as symbolic links, and
the fallbacks that reading sources and `fmt --write` use there do not
detect every directory race
([trusted source identity](../project-package.md#trusted-source-identity)).
The package's classifiers name Linux and Windows and no other operating
system; the macOS arm64 wheel adds none, since macOS is not verified.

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
| DuckDB | 2.0.1 | the engine built into the wheel, with `pyarrow==26.0.1`; it reports `v2.0.1` with source id `8d78114e90` ([pin facts](duckdb-arrow-route-v1.md#duckdb-201-pin-facts-d7932)) | `{"family": "duckdb", "release": "2.0.1"}` | DuckDB v10 |
| SQLite | 3.53.1 as its exact build | source id `2026-05-05 10:34:17 c88b22011a54b4f6fbd149e9f8e4de77658ce58143a1af0e3785e4e6475127e9` and the 46 compile options of `QUALIFIED_SQLITE_BUILD` in `rust/crates/pietto-sql/src/sql/sqlite.rs`, with the release recipe's `COMPILER=gcc-14.2.1 20250110 (Red Hat 14.2.1-11)`; from 0.2.4 the wheel's own SQLite is that build on Linux x86-64 | `{"family": "sqlite", "release": "3.53.1"}` | SQLite native |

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
| Project `emit-sql --project` | qualified (CI, Gate 2, Targets), with the [Refusals](#refusals) and the forms that the [capability page](../capabilities.md) marks BLOCKED at the `0.2.3` revision | qualified (Targets, MC families, PFX E4B count), MC's families and E4B's cells included, the `count`s of an operation that M1-4 opens by PFX E4B count alone, with the [Refusals](#refusals) and the forms that the [capability page](../capabilities.md) marks BLOCKED at the `0.2.3` revision | qualified for the DuckDB v10 forms of the [DuckDB Arrow route](duckdb-arrow-route-v1.md#admission), with the unreleased additions described above. Other forms BLOCKED | qualified for the forms of [SQLite project mode](sqlite-project-v1.md#admission) (SQLite native); its three forms with no PostgreSQL reference and its JOINs on `Bool` keys rest on native cells alone ([qualification](sqlite-project-v1.md#qualification)) |
| `--rewrite-rules v1` of project `emit-sql`, `compile_sql` and `compile_all_sql` | alpha ([rewrite rules](../language.md#rewrite-rules), Rewrites); rule set `v1` holds R1, `not in` as guarded NOT EXISTS reads, and R3, a DISTINCT over distinct input as a plain SELECT | unsupported: BLOCKED `PIE-B1003` `rewrite_rules_not_admitted_on_target` | as MySQL | as MySQL |
| [Cube export](cube-export-v1.md) | alpha, stdout YAML on Linux x86-64 (Cube 1.8) | unsupported | unsupported | unsupported |
| `execute()` with the deployment premise's `verify_keys=True` | opt-in for joined aggregations over `postgres_rows` or `postgres_adbc` (Declared keys) | opt-in over `mysql_rows` (Declared keys) | no such switch | automatic key checks for joined aggregations |
| `pietto export-dbt` | alpha ([dbt export](dbt-export-v1.md#status)): on Linux x86-64 with dbt Core `1.12` (dbt-core `1.12.8`, dbt-postgres `1.11.0`), its package parsed and built with the `view` and `table` materializations, in dbt's default mode and under `--warn-error` (dbt 1.12); another dbt minor or materialization is not verified; written on Linux and Windows, refused on macOS | unsupported: the contract must be PostgreSQL's (`emission_contract_schema`) | unsupported: as MySQL | unsupported: as MySQL |
| Execution routes with `compile_query` and `execute` | `postgres_rows`, `postgres_adbc`: qualified ([Execution routes](#execution-routes)) | `mysql_rows`: qualified | `duckdb_arrow`: alpha (DuckDB v10; [status](duckdb-arrow-route-v1.md#status)) | `sqlite_file`: alpha (SQLite native; [status](sqlite-project-v1.md#status)) |
| Query bundles (`export_bundle`, `load_bundle`) | qualified (Gate 2) | qualified (Gate 2, MySQL witness) | unsupported: `PIE-R1004` `DUCKDB_BUNDLE_ENTRY` | unsupported: `PIE-R1004` `SQLITE_BUNDLE_ENTRY` |
| `save`, `save_recoverable`, `recover`, `relay_live` and jobs | alpha (Gate 2; Qualified 3.13 beside it; [saved-result API](../execution.md#saved-result-api)) | not verified: no receipt runs them on MySQL; R2 refuses the forms of [Refusals](#refusals), and an R2 attempt whose first page holds a form that R2 does not read ends `FAILED` with no public reason ([known limitations](../execution.md#known-limitations)) until MC2 measures it again: no release yet | unsupported: `PIE-R1003` ([DuckDB Arrow route](../execution.md#duckdb-arrow-route)) | unsupported: `PIE-R1003` ([SQLite file route](../execution.md#sqlite-file-route)) |
| TLS | qualified: `require` with SCRAM-SHA-256, which without a caller's `ca_file` encrypts but does not verify the server, and with one verifies the server's certificate and host name against it (DEP; [TLS](#tls)) | qualified: one profile, a caller's CA with certificate and server-identity verification (MySQL witness; [TLS](#tls)) | —: in process, with no connection | —: in process, with no connection |
| `pietto.interop` | the functions of the five extras are qualified on the batches that their receipts build, on the platforms above (CI, DEP, Sparse COO; [field admission](../interop.md#field-admission)); a `postgres_rows` or `postgres_adbc` batch, with the route's extra beside an interop extra, is not verified: it is expected to work but not tested on its own ([installing](../interop.md#installing)) | as PostgreSQL, for a `mysql_rows` batch | as PostgreSQL, for a `duckdb_arrow` batch | as PostgreSQL, for a `sqlite_file` batch |
| `pietto lsp` | qualified: the diagnostic protocol (CI); alpha (CI): partial analysis, the five editor-only messages, formatting of the open buffer, document symbols, workspace symbols, import links, completion, hover and definition ([editor support](../editor-lsp.md)) | as PostgreSQL | as PostgreSQL | as PostgreSQL |
| The VS Code extension | [Repository CI](https://github.com/MianliWang/pietto-vscode-extension/actions/runs/49889649582) checks the [language sync](https://github.com/MianliWang/pietto-vscode-extension/commit/15404eac982ddf322accf3d34acde1469e43fdd7) with Pietto `0.2.7`. This evidence applies to that extension commit. The [published extension](../editor-lsp.md#the-pietto-extension-for-vs-code) `0.4.0` requires Pietto `0.1.10` or later. Its separate CI covered through `0.2.2`. See [vocabulary sync](../editor-lsp.md#the-vocabulary-file-alpha). | as PostgreSQL | as PostgreSQL | as PostgreSQL |

## Execution routes

| Route | Target and pins | Status | Receipt |
| --- | --- | --- | --- |
| `postgres_rows` | PostgreSQL 18.6; `pyarrow==26.0.1`; the client is built into the wheel | qualified on Linux x86-64, CPython 3.13.13 | DEP with `3.3.9`: TLS 18/18, bounded delivery, early close, cancellation and a typed `Timestamp`; nested results and the other column types last ran with the `0.1.10` pins ([support matrix](../execution.md#support-matrix)); Qualified 3.13 beside it |
| `postgres_adbc` | PostgreSQL 18.6; `adbc-driver-postgresql==1.13.0`; `pyarrow==26.0.1`; the ADBC driver manager is built into the wheel | qualified on Linux x86-64, CPython 3.13.13 | DEP: its TLS cells and the lifetime of an exported Arrow batch; Qualified 3.13 beside it |
| `mysql_rows` | MySQL 8.4.12; `pyarrow==26.0.1`; the client is built into the wheel | qualified on Linux x86-64, CPython 3.13.13 | MySQL witness |
| `duckdb_arrow` | DuckDB 2.0.1 in process, built into the wheel; `pyarrow==26.0.1` | alpha on Linux x86-64, CPython 3.13.13, glibc 2.28 or later | DuckDB v10; CI's Arrow readiness cell runs seven real queries on CPython 3.13 and 3.14 |
| `sqlite_file` | SQLite 3.53.1, the measured build, in process through the wheel's own SQLite; `pyarrow==26.0.1` | alpha on Linux x86-64, CPython 3.13.13 | SQLite native; Qualified 3.13 beside it |

### TLS

`postgres_rows` and `postgres_adbc` take TLS `sslmode="require"`, with
SCRAM-SHA-256 ([PostgreSQL rows](../execution.md#postgresql-rows)). By
default, with no `ca_file`, the connection is encrypted but the server's
certificate is not checked; with a `ca_file` that the caller supplies in
`PostgresAccess` the server's certificate must chain to that file and name
the host. `postgres_adbc` checks it as libpq's `verify-full`, which reads
the certificate's common name when it has no subject alternative name;
from 0.2.4 `postgres_rows` checks it with its own TLS client, which reads
only the subject alternative names, so a certificate that names the host
only in its common name is refused there
([release notes](../release-notes.md)). The last receipt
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
passed with `psycopg[binary]==3.3.9` on PostgreSQL 18.6.
`sslmode="disable"`, with no TLS, is accepted only for `127.0.0.1` and
`::1`. Any other `sslmode`, such as `verify-ca` or `verify-full`, and
`ca_file="system"`, a system CA store, are unsupported: `PIE-R1002` `EXECUTION_ACCESS_PROFILE`
before any connection. Client certificates and revocation lists have
*no spelling*: `PostgresAccess` has no field for them, and Pietto names
none to either client.

`pietto fetch` takes TLS 1.3 or 1.2 from its own client for https
locations and sources: the server's certificate must chain to a certificate
of the CA file passed with `--ca-file`, the only roots it trusts, and name
the location's host or IP address in a subject alternative name, before any
request byte is sent; it reads no system store, environment variable or
proxy, sends no client certificate, checks no revocation and resumes no
session
([Fetching dependencies](../project-package.md#fetching-dependencies)).

`mysql_rows` takes one profile: the `ca_file` that the caller supplies in
`MySQLAccess`, with certificate and host-name verification always on,
loopback included ([MySQL rows](../execution.md#mysql-rows)); the
system's CA store is never trusted beside it. From 0.2.4 the host name is
read only from the certificate's subject alternative names, never from its
common name. The MySQL witness's six cases ran through it.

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
| `--rewrite-rules v1` | MySQL, DuckDB and SQLite projects | BLOCKED `PIE-B1003` `rewrite_rules_not_admitted_on_target` | [Rewrite rules](../language.md#rewrite-rules) |
| Nested results (`collect`, `unnest`) | MySQL projects | BLOCKED `PIE-B1003` `collect_not_admitted_on_target` or `unnest_not_admitted_on_target` | [Nested relations](../language.md#nested-relations-collect-and-unnest) |
| Nested results | single files | check `PIE-S2801` | [Nested relations](../language.md#nested-relations-collect-and-unnest) |
| Nested results on `postgres_adbc` | PostgreSQL | `PIE-R1003` `COLLECTION_ROUTE` before any connection | [Bounded Collect and Unnest](../execution.md#bounded-collect-and-unnest) |
| Grouping extensions (ROLLUP, CUBE, GROUPING SETS) | all | *no spelling*: `group by rollup(...)` is `PIE-P1000` | [Aggregates and grouping](../language.md#aggregates-and-grouping) |
| Automatic fan-out repair or reaggregation | all | an aggregate that may read rows a JOIN repeats is refused: `PIE-S2333` in projects, or `PIE-S2381` after `PIE-S2312` in a project relation that mixes an aggregate with another projection without GROUP BY; `PIE-S2381` in single files; `count()`, `min`, `max` and `count_distinct` are never refused | [Aggregates and grouping](../language.md#aggregates-and-grouping), [diagnostics](diagnostics.md#semantic-diagnostics) |
| A public aggregate state | all | *no spelling*: an aggregate gives its finished value only, and an aggregate inside another is check `PIE-S2311` | [Aggregates and grouping](../language.md#aggregates-and-grouping), [Deferred subjects](../roadmap.md#deferred-subjects) |
| A package-root project (`schema_version = 4`) beyond `check --project`, `emit-sql --project`, `explain --project` (the root package's relation columns), `fmt --project` (the root package's modules), `pietto lsp`, `compile_sql`, `compile_all_sql`, and `compile_query` with `execute()` as on schema 2 | all | from 0.2.5: `export_bundle`, saved results and jobs (`save`), `relay_live` and R2 (`save_recoverable`, `recover`) `RequestRejected` `PIE-R1004` `PACKAGE_ROOT_ENTRY` (a DuckDB or SQLite query's `export_bundle` keeps its route's detail); `schema_version = 3` `config_schema`; a dependency package's table or query `emission_selector` | [Compiling a package-root project](../project-package.md#compiling-a-package-root-project) |
| A built-in table function other than `generate_series(Int, Int, Int)`, and a user-written table function | all | check `PIE-S2373` in projects; a single file refuses every table function with `PIE-S2352` | [Relation blocks](../language.md#relation-blocks-and-relation-references) |
| `generate_series(Int, Int, Int)` | MySQL, DuckDB and SQLite projects | MySQL BLOCKED `PIE-B1003` `table_function_not_admitted_on_target`; DuckDB and SQLite BLOCKED `PIE-B1003` `duckdb_relation_shape_not_admitted` or `sqlite_relation_shape_not_admitted`, beside the details that the statement's shape draws, such as `duckdb_source_count_not_admitted` or `sqlite_source_count_not_admitted` when it is the only input | [Relation blocks](../language.md#relation-blocks-and-relation-references), [DuckDB compile refusals](duckdb-arrow-route-v1.md#compile-refusals), [SQLite compile refusals](sqlite-project-v1.md#compile-refusals) |
| A PostgreSQL extension function, such as `similarity` | all | check `PIE-S2103` `Unknown function` | [diagnostics](diagnostics.md#semantic-diagnostics) |
| A function or plugin SPI | all | *no spelling* | [Deferred subjects](../roadmap.md#deferred-subjects) |
| Database-native arrays on all targets and JSON on SQLite | projects | No array type or corresponding project storage. SQLite has no JSON storage contract. See the supported JSON and binary representations on the other targets. | [Emission contract values](../project-package.md#emission-contract-values) |
| `matches(...)` | SQLite | Project emission is BLOCKED with `PIE-B1003` `sqlite_expression_not_admitted`. Single files refuse with `PIE-B1000`. | [Emission rules](../project-package.md#emission-rules) |
| `Decimal` division | all projects | a SELECT item that reads the quotient: check `PIE-S2333` at the relation; a quotient elsewhere, as in a `where`, passes check and is BLOCKED `PIE-B1003`: `expression_evidence_unavailable` on PostgreSQL and MySQL, `duckdb_relation_shape_not_admitted` on DuckDB, `sqlite_relation_shape_not_admitted` on SQLite | [Emission rules](../project-package.md#emission-rules) |
| `avg` of a `Decimal` | PostgreSQL and MySQL projects | grouped or whole-relation: BLOCKED `PIE-B1004` `decimal_aggregate_range_proof_missing`; in a window: PostgreSQL `PIE-B1004` `decimal_aggregate_range_proof_missing`, MySQL `PIE-B1003` `window_aggregate_approved_non_support_on_mysql` | [Aggregates and grouping](../language.md#aggregates-and-grouping), [Emission rules](../project-package.md#emission-rules) |
| `round` of a `Float` with digits | all | check `PIE-S2104` | [Expressions](../language.md#expressions) |
| JOIN conditions outside the [admitted forms](duckdb-arrow-route-v1.md#admission), `Decimal` keys of different precision or scale, windows, set operations and a table that reads another | DuckDB | BLOCKED `PIE-B1003` `duckdb_relation_shape_not_admitted` | [Compile refusals](duckdb-arrow-route-v1.md#compile-refusals) |
| `Int` division or remainder without the [required range proof](duckdb-arrow-route-v1.md#arithmetic), `Decimal` arithmetic needing more than 38 digits and nested arithmetic in a SELECT item | DuckDB | BLOCKED `PIE-B1003` `duckdb_projection_not_admitted` | [Compile refusals](duckdb-arrow-route-v1.md#compile-refusals) |
| Arithmetic outside a SELECT item | DuckDB | BLOCKED `PIE-B1003`: `duckdb_filter_not_admitted` in a `where`; `duckdb_aggregate_not_admitted` in an aggregate's argument; `duckdb_order_not_admitted` as an `order by` key, or `duckdb_relation_shape_not_admitted` (rule 5) when the key names an arithmetic output; `duckdb_relation_shape_not_admitted` in a `let`, a derived table or a JOIN `on`; in a `having`, check `PIE-S2327` as below | [Compile refusals](duckdb-arrow-route-v1.md#compile-refusals) |
| `sum` of a `Decimal` over JOIN rows and `avg` of a `Decimal` | DuckDB | BLOCKED `PIE-B1003` `duckdb_aggregate_not_admitted`. In a window, as for every window, `duckdb_relation_shape_not_admitted` and `duckdb_projection_not_admitted` | [Compile refusals](duckdb-arrow-route-v1.md#compile-refusals) |
| A `having` over a `Date`, `Timestamp` or `Decimal` output | DuckDB | BLOCKED `PIE-B1003` `duckdb_filter_not_admitted` | [Compile refusals](duckdb-arrow-route-v1.md#compile-refusals) |
| `UUID` and nested fields, `--literal-policy bind-safe`, and the other forms that the route's compile refusals list | DuckDB | BLOCKED with the detail that [Compile refusals](duckdb-arrow-route-v1.md#compile-refusals) gives | [Compile refusals](duckdb-arrow-route-v1.md#compile-refusals) |
| Bundles; saved results, relay, jobs and R2 | DuckDB | `PIE-R1004` `DUCKDB_BUNDLE_ENTRY`; `PIE-R1003` | [DuckDB Arrow route](../execution.md#duckdb-arrow-route) |
| Single-file DuckDB | DuckDB | `--dialect duckdb` is a usage error (exit 2); `duckdb.arrow` in a single file is `PIE-S2306` | [DuckDB local path](../capabilities.md#duckdb-local-path) |
| Another DuckDB release | DuckDB | BLOCKED `PIE-B1003` `target_release_not_reviewed`. From `0.2.4`, the wheel uses its bundled engine. An installed `duckdb` package is ignored. | [DuckDB Arrow route](../execution.md#duckdb-arrow-route) |
| asof JOINs, relationship matches and `on` forms outside field `==` and `same_value` matches joined by `and` | SQLite projects | BLOCKED `PIE-B1003` `sqlite_join_not_admitted` (rule 5a) | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| A JOIN to a query or relation `let` | SQLite projects | BLOCKED `PIE-B1003` `sqlite_relation_shape_not_admitted` (rule 5) beside `sqlite_join_not_admitted` (rule 5a) | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| `any` and `not any` | SQLite projects | BLOCKED `PIE-B1003` `sqlite_relation_shape_not_admitted` (rule 5), `sqlite_source_count_not_admitted` (rule 6) and `sqlite_expression_not_admitted` (rule 9) | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| `qualify`; a window over joined rows | SQLite projects | BLOCKED `PIE-B1003` `sqlite_relation_shape_not_admitted` (rule 5), beside `sqlite_window_not_admitted` (rule 5b) for a ranking function over joined rows | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| A window `avg` outside a cumulative or whole-partition frame, named windows, windows over grouped rows, and `count()` with no partition or order key in a frame other than the empty window's | SQLite projects | BLOCKED `PIE-B1003` `sqlite_window_not_admitted` (rule 5b); over grouped rows beside rules 5 and 11 | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| A window `sum` outside a cumulative or whole-partition frame | SQLite projects | BLOCKED `PIE-B1003` `sqlite_window_sum_frame_not_admitted` (rule 5c) | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| Binary `Float` arithmetic, `/`, `%`, binary arithmetic that reads a parameter, and a `Text` literal that holds NUL | SQLite projects | BLOCKED `PIE-B1003` `sqlite_expression_not_admitted` (rule 9) | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| `Int` arithmetic that no range proves, which other targets guard at run time | SQLite projects | BLOCKED `PIE-B1004` `int_arithmetic_range_proof_missing` (rule 9b) | [Compile refusals](sqlite-project-v1.md#compile-refusals) |
| Arithmetic in `having` and `abs` in an aggregate's argument | all | check `PIE-S2327` and `PIE-S2315` respectively | [SQLite projects](../language.md#sqlite-projects), [Deferred subjects](../roadmap.md#deferred-subjects) |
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

The first row still limits single-file emission. The remaining rows identify
the original project examples for recovery checks. Project emission now
checks operands, result types and statement context independently of those
examples. R2 still refuses each paired project form with
`PUBLIC_R2_PAIRED_FORM`. Passing the emission checks alone does not qualify
a statement for recovery.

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
| Dialect checks | CPython 3.13.13 on Linux x86-64, PostgreSQL 18.6, MySQL 8.4.12, DuckDB 2.0.1 with PyArrow 26.0.1, SQLite 3.53.1 | [PostgreSQL and MySQL rows](../../tests/_pietto_execution_rows_public.py), [DuckDB Arrow](../../tests/test_execution_api_duckdb_arrow.py) and [SQLite SQL](../../tests/test_sql_sqlite_native.py) | not bound | Focused checks on development builds. The rows campaign passed 56 PostgreSQL cases on both routes with each of the hex and escape bytea formats, and 77 MySQL cases. The Arrow and SQLite SQL tests exercise binary fields, predicates, joins and aggregate results. These checks do not qualify a release wheel. |
| Numeric checks | CPython 3.13.13 on Linux x86-64, PostgreSQL 18.6, MySQL 8.4.12, DuckDB 2.0.1 with PyArrow 26.0.1 | [PostgreSQL expressions](../../tests/test_sql_postgres_expressions.py), [MySQL public rows](../../tests/_pietto_execution_rows_public.py) and [DuckDB Arrow execution](../../tests/test_execution_api_duckdb_arrow.py) | not bound | PostgreSQL `Int` operands, MySQL whole-source Decimal sums, DuckDB single-read Decimal sums and equal-type Decimal join keys |
| CI | [natural exact-head CI `46996419168`](https://github.com/MianliWang/pietto/actions/runs/46996419168) on `5233358b`, green: `Compiler / Package 3.12`, the six `Runtime 3.12` partitions and `Python 3.12` on CPython 3.12.14, the same jobs on 3.13.15 and on 3.14.10, all on `ubuntu-latest`; `Windows 3.12`, `Windows 3.13` and `Windows 3.14` on `windows-latest` with 3.12.10, 3.13.15 and 3.14.10 | the test areas of each job in `.github/workflows/ci.yml` at that head; on Windows the parser, semantic, IR, plan, SQL, project, CLI and results tests, the `sqlite_file` route's tests, which there assert its refusal, and the package smoke without an extra | not bound | compiler and CLI, `check`, `emit-sql`, `lsp` and interop on Linux; compile-only on Windows |
| Qualified 3.13 | the same run's `Qualified 3.13` job: uv's CPython 3.13.13 on `ubuntu-latest`, with the `arrow` extra | the files that apply the storage class or the SQLite class, and one R2 shape, `param_r2`, on `postgres_rows` and `postgres_adbc` against PostgreSQL 18.6, judged MATCHED | not bound | evidence beside Gate 2 for saved results, jobs, R2, `sqlite_file` and the PostgreSQL routes |
| Targets | the same run's `Target postgres` and `Target mysql` jobs on CPython 3.13.15, against the images that `tests/phase66_target_pins.json` pins, and its `Target conformance aggregate` job, which verifies both receipts | the target manifest: 60 cases and 181 public documents per target ([explicit target conformance](../development.md#explicit-target-conformance)) | not bound | project `emit-sql` on PostgreSQL and MySQL |
| Gate 2 | the Python 3.13 Gate 2 on tree `ba5b7e28` of `5233358b`: 37,353 passed, 326 skipped, on the integration host, CPython 3.13.13, Linux x86-64 ([Gate 0](../phases/phase-82/route.md#gate-0)) | the whole repository | not bound | Linux CPython 3.13 cells |
| DEP | runs on the integration host after `0.2.2` with `psycopg[binary]==3.3.9`: CPython 3.13.13, Linux x86-64, PostgreSQL 18.6 ([execution guide](../execution.md), [status](../status.md)) | the 18 TLS cells of both PostgreSQL routes, 4 of them without a CA, and the lifecycle cases; the NumPy interop cells with `numpy==2.5.5` | not bound | the PostgreSQL routes, TLS, interop |
| MySQL witness | the six `mysql_rows` native cases (rows, empty, schema, bundle, cancel and deadline) with `pyarrow==26.0.1`: CPython 3.13.13, Linux x86-64, MySQL 8.4.12; not rerun after `0.2.2`, since no MySQL pin changed ([execution guide](../execution.md)) | those six cases | not bound | `mysql_rows`, MySQL TLS |
| MC families | MC's and E4B's preregistered two-database matrices on PostgreSQL 18.6 and MySQL 8.4.12 ([MC qualification](../mysql-catchup/completion-audit.md#qualification)) | each family's frozen list | not bound | MySQL project emission of those forms |
| PFX E4B count | M1-4's native run ([PFX record](../phases/phase-82/route.md#pfx-record)): the statements that `emit-sql --project` writes for its forms byte for byte (checked on CPython 3.13.13, Linux x86-64), run once against the pinned PostgreSQL 18.6 and MySQL 8.4.12 images | 49 `count` forms, 31 of them neighbours, over E4B's chain C table, its nullable-declared `DOUBLE` columns `NOT NULL` and then nullable and holding NULLs, on 16 seeds: each result equal to a float8 oracle in 784 cells, both databases failing with 22003 in the same 191 | not bound | MySQL project emission of the `count`s of an operation that M1-4 opens, and their `CASE` SQL |
| DuckDB v10 | preregistration v10's run of Phase79's native matrix through `pietto.execution`'s public names on the native wheel, DuckDB `2.0.1` in the extension, its one unit accepted on its first attempt on 2026-12-09: cancellation and a deadline ended as `CANCELLED` and `DEADLINE`, and every public sub-case passed but C24's `overflow after batches forward` (RD-R-W9-51) and C03 c, whose shadowing `_duckdb` module the route no longer checks or loads (RD-PL150-5); beside it, a Rust probe of the engine's extensions, collations, functions and settings; CPython 3.13.13, Linux x86-64 (v8's run binds `0.2.3`'s Python route; [DuckDB native qualification](../development.md#duckdb-native-qualification)) | `tests/_pietto_execution_duckdb_native_cases.py` | not bound | `duckdb_arrow`, DuckDB emission |
| SQLite native | the native cells of `tests/test_sql_sqlite_native.py` and `tests/test_execution_api_sqlite_file.py` on the measured build under CPython 3.13.13 and 3.12.13, Linux x86-64 ([qualification](sqlite-project-v1.md#qualification)) | those cells; the PostgreSQL replays R1–R3 of the forms that PostgreSQL also emits | each replayed entry's `postgres_sql_sha256` in `tests/fixtures/sqlite/postgres_replay_r1.json`, `postgres_replay_r2.json` and `postgres_replay_r3.json` | `sqlite_file`, SQLite emission |
| Cube 1.8 | Linux x86-64, Node 22.24.0, `@cubejs-backend/schema-compiler` 1.8.40 and the native wheel under CPython 3.13.13 on 2026-12-13 | Offline compilation of 331 different YAML documents covering 336 cubes. All 943 dimensions retained their types and one-dimension SQL included the original query or physical table. A separate file added a count measure to each cube. Against PostgreSQL 18.6, the six golden cubes matched direct queries on all 30 dimensions and six counts. The compiler rejected a duplicate cube and a brace in SQL. The 64-byte alias control exceeded PostgreSQL's identifier bound. | not bound | [Cube export](cube-export-v1.md) |
| Fetch | Linux x86-64, [push CI on `ceac5fee1`](https://github.com/MianliWang/pietto/actions/runs/49196976909), native wheels on CPython 3.13.15 and 3.14.10 | Local and loopback HTTPS sources, CA and pin checks, placement and refusal before output. | not bound | [Package fetch](../project-package.md#fetching-dependencies) |
| Rewrites | Linux x86-64, native development wheel, PostgreSQL 18.6 on 2026-12-13 | Two sets of 100 seeds compared result bags. The four-target checks compare project CLI and API behavior, including refusals. | not bound | [Rewrite rules](../language.md#rewrite-rules) |
| Sparse COO | Linux x86-64, CPython 3.13.13, native wheel at `b801604c5` with the pinned SciPy extra | Sparse batch with the release consumer and adapter tests of coordinate ordering, duplicates, bounds and copy semantics. | not bound | [SciPy](../interop.md#scipy) |
| Declared keys | Linux x86-64, Gate 2 Rust tests on `ceac5fee1` ([declared-key audit](../phases/phase-87/completion-audit.md#acceptance)), PostgreSQL 18.6 and MySQL 8.4.12 on 2026-12-13 | Execution tests checked scans in the attempt's transaction, duplicate and nullable keys, composite keys, signed zero and text comparisons, error paths and the unchanged statement stream with the option off. | not bound | [Declared-key verification](../execution.md#declared-key-verification) |
| dbt 1.12 | `pietto export-dbt` of the native `manylinux_2_28_x86_64` wheel built from the integration candidate, under CPython 3.13.13 on Linux x86-64, on 2026-12-13; dbt-core `1.12.8` with dbt-postgres `1.11.0` (dbt-adapters `1.25.0`, psycopg2-binary `2.9.13`) in a hash-locked environment of 60 packages under CPython 3.13.13; PostgreSQL 18.6 ([dbt versions](dbt-export-v1.md#dbt-versions)) | the package that it writes for the golden project of `pietto-emit`'s dbt export tests, four models over the nine storages of [Types](dbt-export-v1.md#mapping), an ordered `limit` query among them: `dbt parse` offline, its manifest equal to the export's contracts, column types and quoting, sources, `depends_on` edges, `meta.pietto` and descriptions; `dbt build` as views and as tables, each in the default mode and under `--warn-error`, every model holding the rows of its VERIFIED SQL run directly and every view column's catalog type equal to its `data_type`; two negative controls, a `bigint` declared over `integer` failing dbt's check and an `integer` declared over `smallint` passing it but not the catalog check; R10's refusal | not bound | `pietto export-dbt` |
| P04 | Phase81 P04's measurements on CPython 3.14.4 and 3.14.5 ([P04 record](../phases/phase-81/route.md#p04-record)) | its runs | not bound | none: CPython 3.14's extras, SQLite build, `save` and R2 stay not verified |
