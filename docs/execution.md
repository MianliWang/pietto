# Execution

This document describes the public API of `0.2.8`. The [GitHub pre-release](https://github.com/MianliWang/pietto/releases/tag/v0.2.8)
and [PyPI](https://pypi.org/project/pietto/0.2.8/) carry the same wheels.

Use `pietto.execution.compile_query()` to compile one project query.
Call `execute()` with an explicit read-only route to obtain typed Arrow
batches and a terminal outcome. A [change block](language.md#change-blocks)
cannot be an execution input. The CLI can emit its SQL for review only.

| Task | Guide |
| --- | --- |
| Set up an environment | [Route support](#support-matrix) · [Install](#install) · [Example](#example) |
| Choose a data source | [PostgreSQL or MySQL](#connection-and-trust-requirements) · [DuckDB Arrow](#duckdb-arrow-route) · [SQLite file](#sqlite-file-route) |
| Check assumptions | [Declared keys](#declared-key-verification) · [Values](#values) · [Parameters](#parameters) |
| Consume a result | [Results](#results) · [Errors](#errors) · [Python libraries](interop.md) |
| Repeat or save work | [Repeated calls](#repeated-calls-and-invalidation) · [Bundles](#query-bundles) · [Saved results](#saved-result-api) · [Limits](#known-limitations) |

<details>
<summary>Earlier dependency pins and validation history</summary>

The published `0.1.2` distributions select `pyarrow==25.0.1`; the published
`0.1.3`, `0.1.4`, `0.1.5`, `0.1.6`, `0.1.7`, `0.1.8`, `0.1.9`
and `0.1.10` distributions select `pyarrow==26.0.0`, and the published
`0.1.11`, `0.1.12`, `0.2.0`, `0.2.1`, `0.2.2`, `0.2.3`, `0.2.4` and `0.2.5` distributions, `0.2.6`, `0.2.7` and `0.2.8` select `pyarrow==26.0.1`. The published `0.1.5` distributions select
`mysql-connector-python==26.7.0`, `adbc-driver-postgresql==1.12.0` and
`adbc-driver-manager==1.12.0`; the published `0.1.6`, `0.1.7`, `0.1.8`,
`0.1.9`, `0.1.10`, `0.1.11`, `0.1.12`, `0.2.0`, `0.2.1`, `0.2.2` and `0.2.3` distributions select `mysql-connector-python==26.10.0` and
`1.13.0` of both ADBC packages, and `0.2.4`, `0.2.5`, `0.2.6`, `0.2.7` and `0.2.8` select `adbc-driver-postgresql==1.13.0` alone; `0.2.0` added the `execute-duckdb` extra with
`duckdb==2.0.0`, which `0.2.1` and `0.2.2` keep; the published `0.2.3` selects the DuckDB
maintenance's `duckdb==2.0.1` (D79.32), and `0.2.4`, `0.2.5`, `0.2.6`, `0.2.7` and `0.2.8` build DuckDB `2.0.1` into the wheel. The historical `0.1.1` wheel does
not provide this surface.

The dependency maintenance of `0.1.11` pins `pyarrow==26.0.1` and
`psycopg[binary]==3.3.8`; the published `0.1.10` distributions select `26.0.0`
and `3.3.5`. Fresh native runs on the integration host (Linux x86-64, CPython
3.13.13, the lock's exact artifacts) passed these selected cases with the new
pins: against MySQL 8.4.12, the six `mysql_rows` native cases (rows, empty,
schema, bundle, cancel and deadline), and against PostgreSQL 18.6 the 18
CA-verification cells of `postgres_rows` and `postgres_adbc`, bounded delivery,
early close, cancellation and a typed `Timestamp` on `postgres_rows`, and the
lifetime of an exported Arrow batch on `postgres_adbc`. They do not rerun
nested results or the other column types with the new pins; the published
`0.1.10` evidence is unchanged.

The dependency maintenance after `0.2.2` pins `psycopg[binary]==3.3.9`,
which `0.2.3` selects; the published `0.1.11` to `0.2.2` distributions
select `3.3.8`. Fresh native
runs on the integration host (Linux x86-64, CPython 3.13.13, the lock's exact
artifacts) passed the same PostgreSQL 18.6 cases with `3.3.9`: the 18
CA-verification cells of `postgres_rows` and `postgres_adbc`, bounded
delivery, early close, cancellation and a typed `Timestamp` on
`postgres_rows`, and the lifetime of an exported Arrow batch on
`postgres_adbc`. PyArrow and `mysql-connector-python` did not change, so the
MySQL cases were not rerun.

</details>

For eligible PostgreSQL and MySQL queries, use a [query bundle](#query-bundles)
to move a compiled query under your own trust records. A `bind-safe` query
can run with explicit parameter values.

`compile_query()` is the ordinary live-query compiler entry. It has no R2
mode, guard constructor, refinement constructor or source-recovery authority.
R2 is a separate live-only workflow that starts from such a query and takes
its own complete ordered source declarations and, for recovery, fresh
caller-held trust records.

To get only the SQL emission document of a project's tables and queries,
without preparing an execution, use `pietto.compiler.compile_sql()` or
`compile_all_sql()` ([Python compile API](spec/python-compile-api-v1.md)).

From the freeze release `0.2.3` these names of `pietto.execution` are
frozen: `compile_query`, `execute`, `load_bundle`, `export_bundle`,
`CompiledQuery`, `QueryBundle`, `ResultBatch`, `ResultHandle`, `Outcome`,
`Failure`, `ExecutionError`, `CompileRejected`, `RequestRejected`,
`AttemptFailed`, `HandleMisuse`, `UnclosedHandleWarning`, `PostgresAccess`,
`MySQLAccess`, `PostgresDeploymentPremise`, `MySQLDeploymentPremise` and
`ExecutionLimits`. Within `0.2.x` they change only as the compatibility
policy allows, while the `detail` words of their errors may change (see
[Errors](#errors)). The other names stay alpha, each group under its own
change clause.

The `duckdb_arrow` and `sqlite_file` routes stay alpha, with
`DuckDBArrowInput` and `SQLiteFileInput`. A `0.2.x` release may change their
route limits, such as DuckDB's capture limits and `memory_limit`, their
`detail` words and session settings, accept a newer qualified release or
build of their family in place of today's, and add optional request inputs.
Their route names, existing request fields and their types, the error classes
and `PIE-R` codes of their refusals, `ResultBatch` and the result contract stay.

Saved results, relay, jobs and R2 stay alpha: `save`, `SaveReply`,
`SaveCloseHandle`, `SavedBatch`, `SavedRead`, `SavedReadEnd`,
`open_saved_read`, `release_saved_read`, `WorkspaceRef`, `create_workspace`,
`open_workspace`, `new_operation`, `operation_result`, `OperationReply`,
`inspect_job`, `JobObservation`, `GenerationObservation`,
`publish_saved_generation`, `PublicationReply`, `retire_generation`,
`create_reference_sink`, `ReferenceSinkDescriptor`,
`new_consumer_identity`, `relay_live`, `RelayReply`, `RelayCloseHandle`,
`verified_export`, `VerifiedExport`, `save_recoverable`, `recover` and
`R2SourceInput`. A `0.2.x` release may change the versions of the workspace
and record formats, which other code already refuses, the group's limits
and `detail` words, and the defaults of the tuning parameters
`budget_bytes`, `busy_seconds` and `sink_busy_seconds`. Their existing
public names, their signatures apart from those defaults, the error classes
and `PIE-R` codes and the meaning of R2 records stay, and so does R2's
statement time: one UTC statement time for each generation, which
`save_recoverable` reads once before the first page and records with the
generation, and which every page of that attempt and of each later
`recover` binds, whatever snapshot it reads, so that `now()` keeps its
meaning ([Expressions](language.md#expressions)).

- `Managed operator compliance: NOT_INDEPENDENTLY_VERIFIED`
- `Native all-definition lifetime exclusion: NOT_DEMONSTRATED / NOT CLAIMED`

Pietto checks the deployment premise you declare against the compiled query and
requalifies the sources on every attempt, but it cannot verify that the operator
keeps the premise, and it does not claim that native definitions stay unchanged
for the attempt's whole lifetime.

Execution covers `postgres_rows` and `postgres_adbc`, against PostgreSQL 18.7,
and `mysql_rows`, against MySQL 8.4.13. Both PostgreSQL routes use the same
explicit TCP inputs and deployment premise; `postgres_adbc` selects only its
pinned ADBC driver closure. `duckdb_arrow` runs one limited query in process
over the Arrow tables that you supply, on DuckDB `2.0.1`, with no connection or
premise (see [DuckDB Arrow route](#duckdb-arrow-route)). `sqlite_file` runs
one limited query in process over one SQLite file that you name, read-only,
on one measured SQLite build (see [SQLite file route](#sqlite-file-route)).
For the PostgreSQL
and MySQL routes the only qualified native profile recorded here is CPython
3.13.13 on Linux x86-64 with the lock's exact artifacts on the qualified
integration host; `duckdb_arrow` is qualified on CPython 3.13.13
(see the support matrix), and `sqlite_file` runs only on Linux x86-64 with
the measured SQLite build. Execution is not claimed on Windows: no route,
saved result, job or extra is qualified there. The `sqlite_file` route
refuses there (PIE-R2002); the PostgreSQL routes refuse an attempt before it
connects, after the refused environment variables and the pins, since
Windows has no null device to name in libpq's file options (`postgres_rows`
PIE-R3999 `null_device_missing`, `postgres_adbc` PIE-R2003, see
[Errors](#errors)); the workspace and saved-result names need `fcntl`, which
Windows CPython lacks, and `create_reference_sink` refuses (PIE-R1009);
`mysql_rows` and `duckdb_arrow` are not refused.
Running the CLI or `pietto.compiler` on Windows is no execution, job or
database support. Saved-result workflows are local workspace APIs, and the
reference sink is a local bounded endpoint. There is no CLI command that
connects to a database.

Saved-result APIs are public alpha surface. Their Python calls are explicit:
callers name a workspace, durable operation identities, records and any source
or sink authority. The CLI remains compilation-only; it neither opens a
workspace nor connects to a database. The workspace and saved-result calls are
Linux-only (see [Known limitations](#known-limitations)).

## Support matrix

| Route | Selected target and dependencies | Explicit prerequisites | Qualified native evidence | Not claimed |
| --- | --- | --- | --- | --- |
| `postgres_rows` | PostgreSQL 18.7; `pyarrow==26.0.1`; the client is built into the wheel (`0.2.3` and earlier connect through `psycopg[binary]`: `3.3.9`, and the published `0.1.10` selects `3.3.5` and `26.0.0`, and `0.1.11` to `0.2.2` select `3.3.8`) | One TCP host, `PostgresAccess`, `PostgresDeploymentPremise`, and SCRAM-SHA-256; TLS `require`, or `verify-full` against a caller-supplied `ca_file`. | Linux x86-64, CPython 3.13.13 with 3.3.5/26.0.0; the new pins passed the maintenance runs listed above, on PostgreSQL 18.6; on PostgreSQL 18.7, the receipt [PostgreSQL 18.7](spec/support-matrix-v1.md#feature-and-historical-receipts). | Windows native execution; another PostgreSQL release, libpq closure or TLS profile (client certificates, revocation lists, `verify-ca`, a system CA store). |
| `mysql_rows` | MySQL 8.4.13; `pyarrow==26.0.1`; the client is built into the wheel (`0.2.3` and earlier connect through `mysql-connector-python==26.10.0`, and the published `0.1.10` selects PyArrow `26.0.0`) | One TCP host, `MySQLAccess`, `MySQLDeploymentPremise`, and caller-supplied CA with certificate and server-identity verification. | Linux x86-64, CPython 3.13.13 with 26.0.0; the new pin passed the maintenance runs listed above, on MySQL 8.4.12; on MySQL 8.4.13, the receipt [MySQL 8.4.13](spec/support-matrix-v1.md#feature-and-historical-receipts). | Windows native execution; another MySQL release, connector version or provider profile. |
| `postgres_adbc` | PostgreSQL 18.7; `adbc-driver-postgresql==1.13.0`, whose driver library the ADBC driver manager built into the wheel loads; `pyarrow==26.0.1` (`0.2.3` and earlier also select `adbc-driver-manager==1.13.0`, and the published `0.1.10` selects PyArrow `26.0.0`) | PostgreSQL TCP access, deployment premise, SCRAM profile with the same two TLS profiles as `postgres_rows`, and the selected driver closure. | Linux x86-64, CPython 3.13.13 with 26.0.0; the new pin passed the maintenance runs listed above, on PostgreSQL 18.6; on PostgreSQL 18.7, the receipt [PostgreSQL 18.7](spec/support-matrix-v1.md#feature-and-historical-receipts). | Windows native execution; another ADBC/libpq closure, PostgreSQL release, TLS profile or platform. |
| `duckdb_arrow` | DuckDB `2.0.1` in process, built into the wheel; `pyarrow==26.0.1` (`0.2.3` selects `duckdb==2.0.1` and the published `0.2.2` `duckdb==2.0.0`) | A query compiled with `--dialect duckdb` and `premise=None`. Supply `DuckDBArrowInput(name, table)` or a tuple with one input per key. Use `access=()` for verified table-free VALUES. | Linux x86-64, CPython 3.13.13 with the locked closure: the in-process native matrices of Phase79 S06 for B1, T06 for B2's first tier and U06 for its second tier, every unit accepted on its first attempt on 2026-11-14 (D79.07), 2026-11-16 (PL.47) and 2026-11-18, on `duckdb` `2.0.0`; preregistration v8's run of that matrix on `2.0.1` (every unit accepted on its first attempt on 2026-11-27), these on CPython 3.13.13 and 3.12.13 with the Python route of `0.2.x`; preregistration v10's run of its public sub-cases on `0.2.4`'s native wheel on CPython 3.13.13 (its one unit accepted on its first attempt on 2026-12-09); and the `arrow-ready` cell of natural CI on CPython 3.13 and 3.14. | Any form beyond the [DuckDB Arrow route](spec/duckdb-arrow-route-v1.md); another DuckDB release, Windows, macOS and platforms other than Linux x86-64 with glibc 2.28 or later. |
| `sqlite_file` | SQLite `3.53.1` with the measured source id and compile options, in process through the wheel's own SQLite; `pyarrow==26.0.1` | A query compiled with `--dialect sqlite` and `premise=None`. Pass `SQLiteFileInput(path)` even for table-free VALUES. Each source must map to a `STRICT` table. | Linux x86-64 under CPython 3.13.13, qualified by the route's native cells ([SQLite project mode](spec/sqlite-project-v1.md#qualification)). | Any other SQLite build or platform, which `execute()` refuses; the library's memory safety on a malformed file; any form beyond [SQLite project mode](spec/sqlite-project-v1.md). |

The qualified profile is the integration host with the lock's exact artifacts.
Installing an extra selects no route, grants no execution, opens no source and
does not qualify storage. A missing or wrong selected dependency is refused
before connection; another route's driver is never a fallback. The PyArrow pin
does not bound allocator retention. No route is claimed on Windows (above),
and a Windows run of the CLI or `pietto.compiler` establishes no job,
database execution or supported Windows execution profile.

## Install

The `0.2.8` distribution exposes `pietto.execution`. Install the extra of the
route you use from PyPI into a fresh virtual environment:

```bash
pip install "pietto[execute-postgres]"
```

| Extra | Route | Adds |
| --- | --- | --- |
| `execute-postgres` | `postgres_rows` | nothing more: the PostgreSQL client is built into the wheel (`0.2.3` adds `psycopg[binary]==3.3.9`) |
| `execute-postgres-adbc` | `postgres_adbc` | `adbc-driver-postgresql==1.13.0`, whose driver library the ADBC driver manager built into the wheel loads; the driver package's own `adbc-driver-manager` dependency is installed but never imported (`0.2.3` adds `adbc-driver-manager==1.13.0`) |
| `execute-mysql` | `mysql_rows` | nothing more: the MySQL client is built into the wheel (`0.2.3` adds `mysql-connector-python==26.10.0`) |
| `execute-duckdb` | `duckdb_arrow` | nothing more: the DuckDB engine is built into the wheel (`0.2.3` adds `duckdb==2.0.1`, the published `0.2.2` `2.0.0`) |
| `arrow` | `sqlite_file` | nothing more: SQLite is built into the wheel (`0.2.3` uses the SQLite that CPython's `sqlite3` links) |

Each extra also selects `pyarrow==26.0.1` (the published `0.1.10` selects
`26.0.0`), because captured results are Arrow IPC; saved-result use without any database driver needs only `pietto[arrow]`.
Extras combine, for example `pip install "pietto[execute-postgres,execute-mysql]"`,
and a wheel built from the matching checkout takes the same extras (see
[install from a checkout](development.md#install-from-a-checkout)). Compiling,
exporting and loading a bundle and an unopened `execute()` on the PostgreSQL
and MySQL routes need none of these extras; on `duckdb_arrow`, `execute()`
itself checks the loaded PyArrow. Without the selected route closure,
opening an attempt is refused before
any connection: an absent pinned driver with `PIE-R2001`
(`dependency_missing`) and another installed version with the route's
version refusal `PIE-R2002`; another installed driver is never a fallback.
An environment that keeps the pins of an earlier release, such as `pyarrow
26.0.0` from `0.1.10`, is refused with `PIE-R2002`;
upgrading `pietto` alone does not upgrade an extra's packages, so reinstall
with the extra, for example `pip install -U "pietto[execute-postgres]"`.
The published 3.3.5/26.0.0 extras were verified on CPython 3.13.13, Linux
x86-64, with the lock's exact artifacts; the 3.3.8/26.0.1 that `0.1.11` to
`0.2.2` select passed the maintenance runs listed at the top of this guide,
and so did the `3.3.9` of the later maintenance.
Other platforms, interpreters and driver versions are not covered.

The examples use current source syntax. Follow the documentation for your
installed release. [Legacy headers](language.md#source-structure) such as
`pietto NUMBER` are rejected outside migration.
Source migration, when needed, is the separate stdout-only `pietto migrate PATH`
command. It does not migrate compiled bundles or saved-job records, whose code
identity and compatibility requirements remain unchanged.

## Example

A project `demo-exec` with one source and one table, and a script next to it:

```text
demo-exec/
    pietto.toml
    main.pietto
    contract.json
run_query.py
```

`demo-exec/pietto.toml`:

```toml
schema_version = 2

[sources]
include = ["*.pietto"]
```

`demo-exec/main.pietto`:

```pietto
shape Item:
    id: Int
    label: Text

source items: Item = postgres.table("fixture.items")

table active_items:
    from items
    where id > 1
    select:
        id
        label
```

`demo-exec/contract.json` maps the source to the physical relation
`fixture.items`:

```json
{
  "format": "pietto.emission-contract.v1",
  "target": {"family": "postgres", "release": "18.7"},
  "sources": [{
    "selector": {"module": "main.pietto", "kind": "source", "name": "items"},
    "relation": {"namespace": "fixture", "name": "items"},
    "scan": "relation_rows",
    "fields": [
      {"ordinal": 0, "name": "id", "column": "item_id",
       "representation": {"storage": {"kind": "pg_int8"}, "nullable": false,
                          "domain": {"kind": "int_range", "min": "0", "max": "100"}}},
      {"ordinal": 1, "name": "label", "column": "item_label",
       "representation": {"storage": {"kind": "pg_text"}, "nullable": false,
                          "domain": {"kind": "text", "max_characters": 64,
                                     "encoding": "UTF8", "collation": "C",
                                     "padding": "NO PAD"}}}
    ],
    "premises": [
      {"key": "row_domain_matches", "scope": "source", "value": true},
      {"key": "read_only_object", "scope": "source", "value": true}
    ]
  }],
  "environment": [
    {"key": "client_encoding", "scope": "statement", "value": "UTF8"},
    {"key": "operator_environment", "scope": "statement", "value": "builtin_only"},
    {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"},
    {"key": "parameter_protocol", "scope": "statement", "value": "postgres_extended"}
  ]
}
```

The relation in the database `app`, with rows that keep the contract's
domains (ids from 0 to 100, labels of at most 64 characters):

```sql
CREATE SCHEMA fixture;
CREATE TABLE fixture.items (item_id int8 NOT NULL, item_label text COLLATE "C" NOT NULL);
INSERT INTO fixture.items VALUES (0, 'zero'), (1, 'one'), (2, 'two'), (2, 'two'), (3, 'three'), (5, 'five');
```

`run_query.py` compiles the table, runs it and prints the rows and the
terminal state. Run it from the directory that holds both, as
`python -I run_query.py HOST PORT DATABASE USER [SSLMODE [CA_FILE]]`.
Supply the password on standard input. Pietto reads no environment variable
for it. See [Setting up the server](#setting-up-the-server).

**For a remote server, pass the CA file explicitly.** For example, run
`python -I run_query.py db.example.org 5432 app reader require /etc/app/ca.pem`
with your server's host name and your trusted CA bundle. The default
`require` alone encrypts the connection without verifying the certificate.
Adding `ca_file` checks both the chain and the host name. Pietto selects
the equivalent of PostgreSQL's [`verify-full`](https://www.postgresql.org/docs/18/libpq-ssl.html)
through these two arguments. See [PostgreSQL rows](#postgresql-rows).

```python
import sys

import pyarrow as pa

from pietto.execution import (
    PostgresAccess,
    PostgresDeploymentPremise,
    RequestRejected,
    compile_query,
    execute,
)

query = compile_query(
    "demo-exec",
    module="main.pietto",
    kind="table",
    name="active_items",
    dialect="postgres",
    emission_contract="contract.json",
)
print(query)
access = PostgresAccess(
    host=sys.argv[1],
    port=int(sys.argv[2]),
    database=sys.argv[3],
    user=sys.argv[4],
    password=sys.stdin.readline().rstrip("\n"),
    sslmode=sys.argv[5] if len(sys.argv) > 5 else "require",
    ca_file=sys.argv[6] if len(sys.argv) > 6 else None,
)
premise = PostgresDeploymentPremise(schemas=("fixture", "pg_catalog"))
with execute(query, route="postgres_rows", access=access, premise=premise) as result:
    for batch in result:
        with batch:
            print(pa.record_batch(batch).to_pylist())
outcome = result.outcome
print(outcome.end, outcome.transaction, outcome.cleanup)
try:
    execute(query, route="postgres_rows", access=access, premise=None)
except RequestRejected as error:
    print(error.code, error.category)
```

## API

### Saved-result API

These APIs stay alpha under the clause of saved results, relay, jobs and
R2 above. They do not add a CLI database command. Existing `check`, `emit-sql`, text output and JSON output keep their
contracts: JSON uses `ensure_ascii=True` and one trailing newline, while
`--output` reports its clear output error through the established CLI result
rather than opening a database or workspace.

`create_workspace(root, *, budget_bytes) -> WorkspaceRef` creates exactly one
v7 workspace. `open_workspace(root, *, expected_identity) -> WorkspaceRef`
reopens only the named v7 identity and never migrates it. `new_operation() ->
str` allocates a caller-held durable-operation identity, and
`operation_result(workspace, operation) -> OperationReply | None` only reads
the recorded first step. `WorkspaceRef` is an opaque `(root, identity)` value;
it is not a SQLite connection and cannot be copied or pickled.

`inspect_job(workspace, *, job) -> JobObservation` returns one immutable,
consistent recorded-metadata view. `JobObservation` has `job`, `revision` and
generations in durable creation order. Each `GenerationObservation` has
`identity`, `route`, `isolation`, `checkpoint`, `frontier`, `committed`,
`holes`, `observed_end` and every recorded terminal attempt ID in ordered
`closings`. It refuses a concurrent revision change instead of merging
observations. This is recorded metadata only: it does not read saved rows,
open a source, claim a publisher, write state, verify a member, select a
closing, or grant execution, source, trust, publication, retention, recovery
or ACK authority. In particular, multiple `closings` remain multiple facts;
the observation never chooses a successful or publishable one.

`save(workspace, query, *, operation, route, access, premise,
limits=ExecutionLimits(), isolation="stable", values=None, job=None,
parameters=None) -> SaveReply` makes one ordinary capture. It is not R2. A repeated `operation` is
looked up before a later claim or generation write and returns the factual
`REPLY_LOST_OR_PARTIAL` observation; it never infers completion or retries.
`SaveReply` has `workspace`, `operation`, `job`, `generation`, `admission`,
`terminal`, `settlement` and `cleanup`. A `FAILED_REMOTE_UNOBSERVED` reply may
carry a `SaveCloseHandle`; call its `close()` to make one bounded cleanup
resume/await attempt. It waits up to 60 seconds for the retried cleanup; one that
fails again is refused at once, and `close()` may be called again. Until that
returns, `closed` is false and the remote outcome remains `UNKNOWN`; this is
not an ACK.

R1 is source-free replay of one fixed saved checkpoint. Allocate a caller-held
identity with `new_consumer_identity()`, then call
`open_saved_read(workspace, *, job, generation, checkpoint, consumer,
register_operation=None, open_operation, expected_pin, accepted_producer,
accepted_compatibility, values, scope="complete_capture", extent, purpose,
route, batch_rows, seconds, parameters=None) -> SavedRead`. `SavedRead.next(rows, *, operation)`
returns `SavedBatch | SavedReadEnd`; only `SavedRead.ack(batch, *, operation)`
advances its frontier. Close the reader (or use `with`) to release its local
reader and publisher resources. `release_saved_read(workspace, *, job,
generation, checkpoint, consumer, operation, expected_pin, accepted_producer,
accepted_compatibility, values, scope="complete_capture", extent, purpose,
route, batch_rows, seconds, parameters=None) -> OperationReply` is the separate retention
release. R1 does not access a source, manufacture an ACK, or release retention
when a reader merely exhausts its local extent.

Both R1 calls take `expected_pin`, `accepted_producer` and
`accepted_compatibility` as fresh caller-held scalar strings; the public API
does not infer them from a workspace, checkpoint or inspection result.

`verified_export(workspace, *, job, generation, checkpoint, scope, extent,
purpose, route, values, expected_pin, accepted_producer,
accepted_compatibility, seconds, batch_rows, parameters=None) ->
VerifiedExport` is a distinct,
read-only source-free reader of one fixed snapshot. Iterate it or use `with`;
its `close()` closes its local reader and workspace. It has no caller operation,
does not acquire a coordinator, and writes no row, delivery, ACK or retention
fact.

R2 is live same-source recovery only. `R2SourceInput(namespace, name,
provider, version, revision, registry_namespace, registry_name, definition,
token_columns, role, provider_guarantee)` declares one qualified source. R2
requires an ordinary live `CompiledQuery` from `compile_query`; a loaded bundle
is refused, and callers cannot manufacture a guard or refinement. Its
`source_requirements` must be one `R2SourceInput` for every compiled source,
in the compiled source order, including guarded and refined sources and sources
read only inside a relation let or through an `exists`, `scalar` or `in`
read; a partial, reordered or substituted tuple is refused. It is not an option
on `compile_query`. A source read only inside a let with `capture` lines is a
compiled source like any other. A `scalar` or `in` read of a let that ends in
ORDER BY or LIMIT is PostgreSQL only: `compile_query` for MySQL refuses it
with `PIE-B1003` before any connection or workspace. After that source
check, `save_recoverable` and `recover` refuse unsupported R2 shapes with
`PIE-R1004` before any workspace access or connection. They first check
whether the query, or a relation it reads, groups by
a value that relation's own `let` computes (detail
`recovery_group_key_not_admitted`). Next, on PostgreSQL and MySQL they reject
a calculation performed only for ordering, such as `select id` followed
by `order by -id` (`recovery_order_key_not_admitted`). Using `id` as the
recovery coordinate would reverse the page order. MySQL also excludes
newly supported calculation aliases under its final qualification check.
The following checks reject a query with a typed VALUES body, even
one read beside a physical source (`recovery_values_not_admitted`: a
fixed row has no recovery coordinate), then a query with a table-function
input, even one read beside a physical source
(`recovery_table_function_not_admitted`: a generated row has none
either), then a query with an `exists`, `scalar` or `in` read, including such
a read of a let with `capture` lines, with or without its ORDER BY and LIMIT,
or with an `any` or `not any` test that is not an AND-composed part of a
WHERE, that reads a let with `capture` lines, or whose predicate reads a
block (`exists`, `scalar`, `in` or another `any`)
(`refinement_relation_read_not_admitted`), then a query with a JOIN that reads
a let with `capture` lines LATERAL, with or without its ORDER BY and LIMIT
(`refinement_lateral_join_not_admitted`). Before these five shapes, they refuse
a MySQL query in one of the paired forms (Wave A
[S16](release-notes-archive.md#text-literal-defaults-of-lag-and-lead-in-three-mysql-project-forms),
[S10](release-notes-archive.md#conditional-counts-and-tests-of-a-group-in-three-mysql-project-forms),
[S08](release-notes-archive.md#count-min-and-max-over-a-window-in-eleven-mysql-project-forms),
[S11](release-notes-archive.md#distinct-counts-of-several-columns-in-eleven-mysql-project-forms),
[S14](release-notes-archive.md#conditionals-beside-a-join-and-calls-in-aggregate-arguments-in-four-mysql-project-forms) and
[S17](release-notes-archive.md#decimal-and-int-arithmetic-and-signs-in-fourteen-mysql-project-forms)) with
`recovery_paired_form_not_admitted`, since its refined statement is no form.
These checks
read the live query alone, so `recover` makes them in this order also when
its restated `values` or `parameters` cannot bind. Then, on MySQL, they refuse
a query in a form that `0.1.11` refused, one that
Phase77 opened in `0.1.12`, or one that reads more than once a stored relation
with a `limit`, a window that picks among tied rows or a parameter in its SQL, or
that reads such a relation itself, with `recovery_form_not_admitted` (see the R2
boundary below); `compile_query` records which forms those are, so
`recover` makes this check also when its restated values or parameters
cannot bind. Last, they render the bound query's first page. They refuse a
query with `refinement_sql_not_admitted` when that page does not keep a rule of
the query's SQL (see below) and, on PostgreSQL, when R2 does not read the page
(see the R2 boundary below); a PostgreSQL query that reads `now()` has
`recovery_statement_time_not_admitted` instead. This check
renders the bound query, so `recover` makes it only when its restated values
and parameters bind.
Ordinary execution on every route, an ordinary
`save` and bundles accept them. Before all of these R2 checks,
`save_recoverable`, and `recover` when its restated values and parameters
bind, refuse a result wider than one batch (see [Results](#results)) with
`PIE-R1004` (`result_width_limit_exceeded`).
A `where any(...)` or `where not any(...)` test, with or without a later JOIN,
alone or AND-composed with other filters, refines as the semi or anti JOIN it
stands for: R2 reads the tested source or relation through its own refined
input, and the rows the test keeps keep their recovery coordinates.
`save_recoverable(workspace, query, *, source_requirements, operation, route,
access, premise, limits, isolation="stable", values=None, job=None,
parameters=None) -> SaveReply` records R2 retention before progress. `recover(workspace, *, job,
generation, checkpoint, query, source_requirements, operation, route, access,
premise, limits, expected_pin, accepted_producer, accepted_compatibility,
purpose, seconds, isolation="stable", values=None, parameters=None) ->
SaveReply` validates the
recorded checkpoint and trust inputs, requalifies the sources and continues one
new R2 attempt. It continues a capture whose last attempt recorded its end. An
attempt whose process died first, for example by SIGKILL, stays open: for that
job `recover` and a further `save_recoverable` answer `FAILED`, so start a new
job in the same workspace. Before any workspace access, `recover` requires a non-empty,
printable `purpose` of at most 256 UTF-8 bytes and integer `seconds` from 1 to
86400. In both calls `source_requirements` is caller-supplied and in
the compiled source order, with one declaration for every source, including
guarded and refined sources. An ordinary `save`, a source-free reader/export,
and a loaded bundle never acquire this authority. R2 uses the same factual
operation replay and possible `SaveCloseHandle` rule as ordinary save.

R2 does not send the query's own SQL. It writes pages, statements that find the
same rows with a key for each row, so that a later page starts after the last
row it saved. A page keeps every rule that keeps the rows of the query's SQL
right, such as the CAST of a computed `Decimal` to its type and the optimizer
hint of a MySQL statement. It leaves out the `+ 0e0` that MySQL SQL writes beside
some `Float` comparisons, which only `MEMORY` temporary tables need: no route
reads your rows in a session that has them. A query whose SQL needs a rule that a
page does not have is refused with `refinement_sql_not_admitted` before any
workspace access or connection; `execute` and `save` accept it.

MySQL can lose rows of a relation that it stores when a statement reads it twice,
so a MySQL page defines such a relation once for each read and computes it once
for each. A relation whose JOINs MySQL would run again for each row is computed
once, behind a `LIMIT`, and every page computes it again: on tables of 200,000
rows a page of such a query took 4.2 to 4.6 seconds (measured with 10,000 rows,
more than a page holds), where `execute` took 1 to 2 for the whole result. Save a
large result of one with the largest `batch_rows`, 4096, or with `save`.
Such copies multiply with the inputs of an `intersect all` or `except all`: on
MySQL one of four or more inputs, and some with three or with another such set
inside, mostly where the inputs are JOINs, are refused with
`refinement_resource_limit_exceeded` before any workspace access or connection. The
pages of these two compare the rows of an input with each other, so at some hundred
rows an input, or some 40 with three inputs or such a set inside, a page can pass the
10 second limit of a statement, and the attempt ends `FAILED`. `execute` and `save`
run the query's own SQL, which numbers equal rows instead.

A page does not have the tests that keep a value from being computed for a row that a
`where` removes ([values behind a filter](language.md#filtered-values)). Where such a row
holds a value past its type, such as the product of two `Decimal` fields, MySQL can fail
the page, and the attempt ends `FAILED`, though `execute` returns the rows. On MySQL it
also ends `FAILED`, without a reason and as in `0.2.7`, for a query with an `in` list, a
conditional or a `nullif`. Use `save` for these.

The database chooses which of several tied rows a `limit` or a numbering takes,
so for such a query a saved result can hold other tied rows than one `execute`.

R2 pages bind their own placeholders beside the query's: every page binds its
row count, and a continuation page one value per recovery coordinate wherever
its predicate reads it. `save_recoverable` and `recover` refuse a query whose
largest page would bind more placeholders than the contract's `parameters`
resource limit with `PIE-R1004` (`refinement_resource_limit_exceeded`) when
they prepare
it, before any workspace access or connection. A query that reads `now()`
binds one more placeholder at each `now()` read, the generation's recorded
statement time, and these count toward the `parameters` limit.

Each R2 attempt takes the caller's values, access and deployment premise anew.
`save`, `save_recoverable`, `recover` and `relay_live` take no premise with
`verify_keys=True`: they refuse one with `PIE-R1002`
(`premise_verify_not_admitted`)
at the premise's place among their argument checks, before they open a
workspace, sink or connection, since no saved, relay or R2 record carries the
check.
`recover` also takes fresh caller-held scalar `expected_pin`,
`accepted_producer` and `accepted_compatibility` inputs; `save_recoverable`
uses the current live query's records. Neither call derives R2 authority,
values, trust, or a premise from inspection metadata. `recover` binds the
generation's recorded statement time, the one value it takes from the
workspace, as a parameter; nothing fresh is compared with it.

`publish_saved_generation(workspace, *, job, generation, checkpoint, closing,
purpose, route, isolation, values, expected_pin, accepted_producer,
accepted_compatibility, seconds, operation, parameters=None) ->
PublicationReply` makes one
complete local publication after accepting a fixed captured generation.
`PublicationReply` names the workspace, operation, job, generation,
checkpoint, closing, extent, retention and terminal. Repeating the preparation
operation reports `REPLY_LOST_OR_PARTIAL`; it does not guess a later visibility
write. Publication also takes the three fresh caller-held scalar trust inputs
`expected_pin`, `accepted_producer` and `accepted_compatibility`; `closing` is
an explicit caller choice subject to publication validation, never an
`inspect_job` selection. `retire_generation(workspace, *, job, generation, operation) ->
OperationReply` retires only a caller-owned unpublished generation's implicit
latest-checkpoint root. It is neither general garbage collection nor a release
of another retention.

`create_reference_sink(root, *, namespace, epoch, retention_seconds,
budget_bytes=..., busy_seconds=5.0) -> ReferenceSinkDescriptor` creates and
reads back the minimal local reference-sink descriptor. The descriptor holds
no open sink resource and carries `root`, `identity`, `namespace`, `epoch`,
`retention`, `budget_bytes` and `busy_seconds`.
`relay_live(workspace, query, *, operation, route, access, premise, sink_root,
expected_sink_identity, sink_namespace, sink_epoch, sink_retention,
sink_budget_bytes, sink_busy_seconds=5.0, limits=None,
isolation="stable", values=None, parameters=None) -> RelayReply` starts one fresh live
capture/relay to that exact descriptor; earlier saved results are not its
input. `RelayReply` has the save-like factual fields and may carry a
`RelayCloseHandle`; close it only to settle the retained relay cleanup, with
the same bound. A reference sink is not a general callback facility and a relay
does not promise delivery to arbitrary sink code.

### Effects and resource end

| Call | Source and database use | Local workspace/sink effect | Caller end or release |
| --- | --- | --- | --- |
| direct `execute()` | one fresh route attempt | none | close `ResultHandle` and batches |
| `inspect_job()` | no source or database access | read-only recorded metadata; no publisher claim | no retained public handle |
| `save()` | one admitted fresh attempt | job, generation, chunks and checkpoints | terminal capture; close a returned cleanup handle |
| R1 `open_saved_read()` | no source or database access | holds the reader/publisher resources for its fixed scope | close the `SavedRead`; release retention separately when authorized |
| `verified_export()` | no source or database access | read-only fixed-snapshot reader; no coordinator | close the export |
| R2 `save_recoverable()` / `recover()` | one qualified live same-source attempt | R2 retention plus capture/recovery facts | terminal capture; close a returned cleanup handle |
| `publish_saved_generation()` | no source or database access | local publication and its retention fact | no retained public handle |
| `retire_generation()` | no source or database access | only the eligible unpublished root | no retained public handle |
| `create_reference_sink()` | no database access | creates and closes a local sink before returning its descriptor | descriptor owns no handle |
| `relay_live()` | one qualified fresh route attempt | a submission to the named local sink | close a returned relay cleanup handle |

Workspace and sink locks, coordinators, SQLite connections, native owners,
credentials, queues and schedulers remain private. No call performs automatic
retry, general collection, age-based deletion, fallback, or acknowledgement.

### Saved workflow and observation boundary

The ordinary capture part of a saved workflow is public. It reuses the live
`query`, `access` and `premise` from the example above and needs a real qualified
route; it does not fabricate a saved result when a database is unavailable.

```python
from pietto.execution import create_workspace, new_operation, save

workspace = create_workspace("saved-results", budget_bytes=64 * 1024 * 1024)
operation = new_operation()
reply = save(
    workspace,
    query,
    operation=operation,
    route="postgres_rows",
    access=access,
    premise=premise,
)
if reply.terminal != "COMPLETED":
    raise RuntimeError(reply.terminal)
assert reply.job is not None and reply.generation is not None
```

`reply.settlement` is a state word such as `RELEASED`, not an operation or
snapshot identity. Inspect the recorded job, locate the generation named by the
reply, and make the completeness decision explicitly. `frontier` is the saved
extent only when the caller has checked `checkpoint is not None`, `holes == ()`
and `observed_end == frontier`. `closings` preserves every recorded terminal
attempt and does not pick one; this ordinary example refuses zero or multiple
closings rather than selecting a winner. It is not an R2 closing-selection
procedure. A save that ended `FAILED` after some batches can pass these checks for
the rows before its failure, so they do not replace the check of
`reply.terminal`. Without the reply, keep the scope `complete_capture`, the
default of `open_saved_read`: it refuses such a generation with `PIE-R1009`.

```python
from pietto.execution import (
    export_bundle,
    inspect_job,
    new_consumer_identity,
    open_saved_read,
    release_saved_read,
    SavedReadEnd,
    verified_export,
)

# Trust and values are caller-held public records; inspect_job never supplies them.
bundle = export_bundle(query)
expected_pin = bundle.pin
accepted_producer = bundle.producer
accepted_compatibility = bundle.compatibility
values = ()  # The preceding preserve query has no value slots.

observed = inspect_job(workspace, job=reply.job)
generation = next(item for item in observed.generations if item.identity == reply.generation)
if (
    generation.checkpoint is None
    or generation.frontier <= 0
    or generation.holes != ()
    or generation.observed_end != generation.frontier
    or len(generation.closings) != 1
):
    raise RuntimeError("generation is not a complete single-closing capture")

checkpoint = generation.checkpoint
extent = generation.frontier
consumer = new_consumer_identity()

with open_saved_read(
    workspace,
    job=observed.job,
    generation=generation.identity,
    checkpoint=checkpoint,
    consumer=consumer,
    register_operation=new_operation(),
    open_operation=new_operation(),
    expected_pin=expected_pin,
    accepted_producer=accepted_producer,
    accepted_compatibility=accepted_compatibility,
    values=values,
    extent=extent,
    purpose="read-saved-result",
    route=generation.route,
    batch_rows=256,
    seconds=60,
) as reader:
    while True:
        item = reader.next(256, operation=new_operation())
        if isinstance(item, SavedReadEnd):
            break
        with item.batch:
            print(item.batch.num_rows)
        reader.ack(item, operation=new_operation())

release_saved_read(
    workspace,
    job=observed.job,
    generation=generation.identity,
    checkpoint=checkpoint,
    consumer=consumer,
    operation=new_operation(),
    expected_pin=expected_pin,
    accepted_producer=accepted_producer,
    accepted_compatibility=accepted_compatibility,
    values=values,
    extent=extent,
    purpose="read-saved-result",
    route=generation.route,
    batch_rows=256,
    seconds=60,
)

with verified_export(
    workspace,
    job=observed.job,
    generation=generation.identity,
    checkpoint=checkpoint,
    scope="complete_capture",
    extent=extent,
    purpose="export-saved-result",
    route=generation.route,
    values=values,
    expected_pin=expected_pin,
    accepted_producer=accepted_producer,
    accepted_compatibility=accepted_compatibility,
    seconds=60,
    batch_rows=256,
) as exported:
    for batch in exported:
        batch.close()
```

The example deliberately does not turn recorded facts into verified members,
native completion, ACK or trust. It also does not use private attributes,
SQLite files or test helpers. It does not select a `closing` for publication:
multiple recorded closings remain multiple facts. Publication, when separately
authorized by its caller, requires an explicit caller-supplied closing that its
own validation accepts. R2 recovery still requires its caller-held checkpoint
and fresh trust, source, value and deployment inputs.

- `compile_query(project, *, module, kind, name, dialect, emission_contract,
  literal_policy="preserve", constants=None) -> CompiledQuery` takes the
  arguments of `pietto emit-sql --project` and runs the same pipeline;
  `constants={"cutoff": "2024-02-29"}` is `--set cutoff=2024-02-29`
  ([Constants in projects](language.md#constants-in-projects)). When the project input
  is refused it raises `CompileRejected`: its `emission` is the command's JSON
  failure document byte for byte, its `status` that document's status and its
  `str()` the command's `--format text` report. It raises `RequestRejected`
  instead for an argument that is `None` (`PIE-R1001`) or invalid (`PIE-R1002`),
  checked before the project is read (where the command prints its usage
  error), and when a verified query cannot become an execution (`PIE-R1004`,
  `PIE-R1005`). From `0.2.5` a query of a package-root project
  (`schema_version = 4`) compiles as one of an explicit-module project (origin
  `live`, `module` the path of a root package module), and `execute()` runs it
  on every route; `export_bundle`, `save`, `save_recoverable`, `recover` and
  `relay_live` refuse it with `PIE-R1004` and `detail`
  `package_root_query_not_admitted`
  before they open a workspace, sink or connection (`export_bundle` of a
  DuckDB or SQLite query gives `bundle_dialect_not_admitted` first): a bundle
  holds no package identity yet. A refused emission is
  `CompileRejected` as above.
- `compile_query` checks the whole emission contract as the command does, so
  a contract the command refuses is refused in the same way, also for a source
  the query does not read. It then compiles the query with the query's
  contract: the contract's sources that the query reads, in contract order,
  and every premise scoped to the statement, to one of those sources or to an
  expression over one, wherever the contract declares it (one declared in the
  entry of a source the query does not read moves to `environment`), written
  as canonical JSON (sorted keys, no whitespace). The query's `emission` and
  bundle carry that contract, so changing how the contract describes a source
  the query does not read never changes the bundle or its records. The command
  keeps echoing the whole contract, with the same SQL.
- A `CompiledQuery` exposes `origin` (`"live"` from `compile_query`, `"bundle"`
  from `load_bundle`), `module`, `kind`, `name`, `dialect`, `release`,
  `literal_policy`, `slots` (the tag of each value slot, see [Values](#values)),
  `parameters` (each declared query parameter as `(name, tag, nullable)`, see
  [Parameters](#parameters)) and `emission`, the `pietto.sql-emission.v1`
  artifact the command prints for the query's contract, or
  `pietto.sql-emission.v2` for a query that declares parameters (`None` for a
  loaded bundle). Only `compile_query` and `load_bundle` create one, and it
  cannot be pickled or copied. It is a snapshot of what was
  compiled; see [Repeated calls and
  invalidation](#repeated-calls-and-invalidation).
- `export_bundle(query) -> QueryBundle` returns the query as bundle bytes,
  `payload`, and three records that name them, `pin`, `producer` and
  `compatibility`. `load_bundle(payload, *, expected_pin, accepted_producer,
  accepted_compatibility) -> CompiledQuery` loads exactly the bytes your
  records name. See [Query bundles](#query-bundles). A bundle holds no
  parameter value; a DuckDB or SQLite query exports none.
- `PostgresAccess(host, port, database, user, password, sslmode="require",
  ca_file=None)` is the explicit connection input; `repr()` and `str()` show
  `password=<redacted>`, and it cannot be pickled or copied. `ca_file` is the
  path of a PEM file of the CAs you trust: with it, both PostgreSQL routes
  also verify the server's certificate chain and its name (see [PostgreSQL
  rows](#postgresql-rows)).
- `PostgresDeploymentPremise(schemas, *, verify_keys=False)` is your operator's commitment: from before
  source discovery until the last possible remote use, administrative paths keep
  the definitions and security of the relations in these schemas stable (row
  data may change). `schemas` is a tuple that covers the schema of every source
  of the query and must include `pg_catalog`, because qualification checks
  built-in definitions there; other `pg_*` schemas and `information_schema` are
  refused. Pietto binds it to the compiled query's own sources on every call.
  A query whose only inputs are typed VALUES bodies or table functions has no
  source relation: its qualification still verifies the session context
  (server version, `search_path`, isolation level and read-only transaction)
  under a premise that includes `pg_catalog`, and records that it has no
  relation root and checked no relation catalog. A query with a
  `generate_series` input, alone or beside a physical source, also records that
  the function's identity is fixed by its schema-qualified emission with
  explicit `pg_catalog.int8` casts and that no catalog check was made for it:
  Pietto does not look the function up at run time. With `verify_keys=True`
  (keyword-only; exactly a `bool`, else `PIE-R1002`) an attempt of a statement
  that joins sources and aggregates also checks the data of each source it
  reads against the source's declared `unique(...)` keys as it opens, and
  fails with `PIE-R2007` when two rows are equal under one (see
  [Declared-key verification](#declared-key-verification)). Off, the default,
  the attempt and the premise's `repr()` are as without the field.
- `MySQLAccess(host, port, database, user, password, ca_file, account,
  roles="NONE")` is the explicit MySQL connection input. It redacts its
  password and cannot be pickled or copied. `ca_file` is required; Pietto
  verifies both the certificate and server identity. `account` and `roles`
  are checked against the freshly observed session context.
- `MySQLDeploymentPremise(schemas, *, verify_keys=False)` is the same operator
  commitment for the query's MySQL sources. The schemas must cover every source
  and cannot name `mysql`, `sys`, `information_schema` or
  `performance_schema`. `verify_keys` is as on the PostgreSQL premise: with
  `verify_keys=True` an attempt of a statement that joins sources and
  aggregates checks the data of each source it reads against its declared
  `unique(...)` keys as it opens, and fails with `PIE-R2007` when two rows are
  equal under one (see [Declared-key verification](#declared-key-verification)).
  The MySQL route accepts a verified statement with only typed VALUES
  inputs. Its source qualification checks an empty set of objects and
  edges only for a plan that actually contains VALUES and has no scan or
  table function. Keep the regular deployment and access configuration.
  Session, binding, read-only transaction and result checks still apply.
  Other queries without physical input are refused before connection
  (`PIE-R1003`). A MySQL query with a table-function input is BLOCKED by `compile_query`
  (`PIE-B1003`) even beside a physical source.
- `ExecutionLimits(batch_rows=256, batch_bytes=1 MiB, max_rows=1048576,
  max_bytes=64 MiB, seconds=20.0)` bounds one attempt; `seconds` is its
  deadline, `max_bytes` also counts the route's qualifying profile and catalog
  reads, and on the PostgreSQL routes each statement runs with a server-side
  timeout of at most 10 seconds that Pietto sets itself; `mysql_rows` sets no
  server-side timeout and waits at most 10 seconds for each read from the
  server. While a PostgreSQL server compiles a statement with JIT it holds to
  neither the timeout nor the deadline, and the call waits for it. Pietto
  [turns JIT off for large statements](#jit-of-postgresql), but some smaller ones
  compile for longer than 2 s too.
  `ExecutionLimits` is the read-limit contract: Pietto has no other read limit that
  you set, and [Results](#results) states what each limit bounds and what it
  does not.
- `execute(query, *, route, access, premise, limits=ExecutionLimits(),
  isolation="stable", values=None, parameters=None) -> ResultHandle` checks the
  request before
  any connection and returns an unopened handle; the driver and the environment
  are checked when the attempt opens, except MySQL's refused OpenSSL names,
  which are checked while its bridge is prepared before the private native
  module imports `ssl`. On `duckdb_arrow` the loaded PyArrow is checked by
  `execute()` itself, before it copies the input, and the driver when the
  attempt opens. `route`, `access` and `premise` have no
  default. There is no parameter that takes SQL text. Each call binds afresh and
  is a new attempt with its own `attempt` identifier. `isolation` is `stable`
  (REPEATABLE READ READ ONLY) or `serializable` (SERIALIZABLE READ ONLY).
  `values` gives one value per slot of the query (see [Values](#values)) and
  `parameters` one value per declared parameter, by name (see
  [Parameters](#parameters)).
- `ResultHandle` runs that one attempt. Entering a `with` block or calling
  `next()` for the first time opens it. Iterate until the handle reports the
  end of the result. Closing it after receiving a batch can still stop
  delivery early, even if the batch contains the last row. Check the
  transaction outcome separately. `pa.schema(result)` gives the schema
  of its batches without opening or consuming the attempt. `outcome` returns a
  fresh `Outcome` snapshot. Use a handle from one thread; it cannot be pickled.
- `ResultBatch` is one checked batch you own. Export it through the Arrow
  PyCapsule interface, for example `pyarrow.record_batch(batch)`; the imported
  Arrow batch shares its buffers and stays valid after you close the batch or
  the handle. `num_rows` gives its size.
- `Outcome` carries `attempt`, `route`, `end`, the layered `source`,
  `transaction`, `delivery` and `cleanup` states, `remote_source_use_end`,
  `rows`, `batches`, `bytes`, `deadline_expired`, `primary`,
  `cleanup_failures`, `cancel_requested`, `cancel_sent`, `cancel_observed` and
  the two declarations above as `premise_compliance` and
  `native_definition_lifetime_exclusion`.

### Terminal states

| `end` | Meaning |
| --- | --- |
| `NOT_STARTED` | Not opened yet, or closed before it was opened. |
| `OPEN` | Opened and not closed. |
| `COMPLETE` | Read to the end of the result and committed (`transaction` is `COMMIT_ACK`), with no failure. |
| `STOPPED_EARLY` | Closed before delivery reached the end. Inspect `transaction` for the outcome of the read. |
| `DEADLINE` | `limits.seconds` expired. |
| `CANCELLED` | `cancel()` won before the attempt completed. |
| `FAILED` | A failure ended it; `primary` says which. This includes a result read to the end and committed whose cleanup then failed (see below). |
| `FAILED_REMOTE_UNOBSERVED` | PostgreSQL ADBC cleanup has failed or timed out and remains available only for an explicit `close()` retry. The handle is not closed, but cannot read, reopen or claim remote completion. |
| `DROPPED` | Only in an `UnclosedHandleWarning`: the open handle was garbage-collected, or was still open at interpreter exit. |

On [SQLite](spec/sqlite-project-v1.md), the read transaction can already
have committed when the first batch is delivered. A consumer that stops
then can see `STOPPED_EARLY`, `COMMIT_ACK` and `INCOMPLETE` together.
On [DuckDB Arrow](spec/duckdb-arrow-route-v1.md), an early stop before
the reader reports the end can leave `transaction` at `UNKNOWN`.

For a remote database, `transaction` is `COMMIT_ACK` or `ROLLBACK_ACK` only after the server
acknowledged it; `UNKNOWN` stays `UNKNOWN`, and `remote_source_use_end` is then
`REMOTE_QUIESCENCE_UNCONFIRMED`. It is `REMOTE_QUIESCENCE_UNCONFIRMED` for an
attempt that never connected too: Pietto reports the end of remote use only
when the server acknowledged it. Closing a handle is not an acknowledgement and
does not make an early stop complete. Once an attempt is closed its outcome no
longer changes; an exception raised afterwards inside the `with` block passes
through without being recorded.

`ResultHandle.cancel()` returns `None` and is the one handle operation a
controller thread may call while another thread consumes the handle. It records
whether manual cancellation was requested, sent to the driver and observed by
the attempt in `outcome.cancel_requested`, `cancel_sent` and `cancel_observed`.
The same facts also record a deadline's private cancellation request; they do
not by themselves select a terminal. A request that loses to completion, close
or another failure changes no settled terminal. A request without an observed
cancellation does not claim remote quiescence.

If manual cancellation wins, the later public operation reports `PIE-R3009`
and the settled end is `CANCELLED`. Sending a request and observing it are
separate facts; neither alone establishes a server acknowledgement. A cancel
after another terminal has settled is a no-op and cannot change the outcome.
When PostgreSQL reports a cancelled statement after it has entered an aborted
transaction, the outcome retains `transaction=UNKNOWN`; on `postgres_rows` it
also retains failed cleanup and its `PIE-R5001` transaction failure, and on
`postgres_adbc` cleanup is `LOCAL_CLOSED_REMOTE_UNOBSERVED` with no cleanup
failure. Cancellation observation is not a rollback ACK or a remote-quiescence
claim.

When PostgreSQL reports an error inside the transaction (a failing statement,
the 10 second statement limit, or the cancel a deadline sends), the transaction
is aborted. Pietto then does not send `ROLLBACK`: it reports `transaction`
`UNKNOWN` and closes the connection, which ends the transaction on the server.
On `postgres_rows`, `cleanup` is then `FAILED` with one `PIE-R5001` cleanup
failure in phase `transaction`. `postgres_adbc` sends no further command on
that connection, so `cleanup` is `LOCAL_CLOSED_REMOTE_UNOBSERVED` with no
cleanup failure; the error keeps its `sqlstate` whether it arrives when the
statement runs or while its result is read.

On `mysql_rows` a statement error, such as error 1242 of a `scalar` read of
more than one row, does not end the transaction: finalization checks that it is
still the transaction the attempt opened and sends `ROLLBACK`, so `transaction`
is `ROLLBACK_ACK` once the server acknowledges it, with no cleanup failure for
it. The error keeps its `sqlstate` whether it arrives when the statement runs
or after some of its rows were read.

A cleanup step that fails at the end is reported by where it happened. If the
result was read to the end and the server acknowledged `COMMIT`, but a cleanup
step then failed (closing the connection, for example), the attempt ends
`FAILED`: `source` `EOF`, `transaction` `COMMIT_ACK`, `delivery` `FAILED`,
`cleanup` `FAILED`, `primary` `PIE-R3006` in phase `finalization` (cause
`ExecutionError`), and the step that failed only as a `PIE-R5001` entry in
`cleanup_failures`. The same failure in `close()` before the end leaves
`STOPPED_EARLY` with no `primary`, `cleanup` `FAILED` and that `PIE-R5001`
entry.

When PostgreSQL ADBC cleanup cannot complete, its public end is
`FAILED_REMOTE_UNOBSERVED` while `closed` remains false. The original failure,
`UNKNOWN` transaction state and remote-unobserved cleanup facts remain in the
outcome; `next()` and re-entry are refused with `PIE-R4001`. A later explicit `close()` retries
only the established cleanup and does not resume execution or replace those
facts with an acknowledgement.

A `KeyboardInterrupt` or other `BaseException` during finalization first runs
the bounded cleanup available to the route, records its resulting terminal and
cleanup facts, then propagates the original exception unchanged. It is never
replaced by an execution error.

### Errors

Errors carry a `PIE-R` code (see [Diagnostics](spec/diagnostics.md)), its
`category`, and a `failure` with the `detail` word (see
[Detail words](spec/diagnostics.md#detail-words); `None` for a failure that
the driver or the server reports), the `phase`, the
server's `sqlstate` and the exception class as `cause`. Code against `code`:
the error classes and `PIE-R` codes are frozen from the freeze release
`0.2.3`, while `detail` may change in any release. A `scalar` read of more
than one row is the database's own runtime error: `PIE-R3003` with
`sqlstate` `21000`, in no promised order relative to other runtime errors of
the statement.

A `Float` operation, `sum` or `avg` that fails its statement is `PIE-R3003`
too, and its `detail` names what failed: `float_division_by_zero`,
`float_overflow` (a result outside binary64) or `float_underflow` (a product or
quotient of non-zero values that rounds to zero). An `Int` `/` or `%` by zero is
`int_division_by_zero`; the smallest `Int` divided by -1, like every other
`Int` overflow, has no `detail`. A `Decimal` value that is wider than its type
([Decimal results](language.md#decimal-results)) is `decimal_overflow`.
`duckdb_arrow` always names them, by the text of its own check or of DuckDB's
error for a zero divisor or a wide `Decimal`, and `sqlite_file` always names the
`Float` ones, by the text of its own check. A server gives one SQLSTATE to
several failures, so `postgres_rows`, `postgres_adbc` and `mysql_rows` name one
only where nothing else that the compiled statement records can have raised
that error, and otherwise leave `detail` as `None`:

- PostgreSQL's 22012 where the statement divides both an `Int` and a `Float`, by
  `/` or `%`.
- PostgreSQL's 22003 of any statement with a `Float` `*`, `/` or `avg`, which
  gives an overflow and an underflow alike, so `float_underflow` is a word of
  `mysql_rows`, `duckdb_arrow` and `sqlite_file` alone.
- PostgreSQL's 22003 of another `Float` operation or a `Float` `sum` beside an
  `Int` or `Decimal` result that PostgreSQL bounds.
- Either of them where a view or generated column that the statement reads
  computes an `Int`.
- A MySQL underflow beside an `Int` `sum`, whose guard raises the same text.

An `add_months` whose result is outside 1000-01-01 to 9999-12-31 is
`PIE-R3003` with the `detail` `date_out_of_range` on `postgres_rows`,
`postgres_adbc`, `mysql_rows` and `duckdb_arrow`. The
guard in the SQL raises its own error, so the word does not depend on what else
the statement computes. The text says to filter the rows first; not every filter
or `limit` acts [before the shift](language.md#dates-out-of-range).
A `where` in the relation that computes such a value keeps a row from failing the
statement, on MySQL also where a later relation tests the value
([which filters do](language.md#filtered-values)).
The guard of a project `lpad` whose width can leave the signed 32-bit range
does the same: a result above 268,435,454 characters is `PIE-R3003` with the
`detail` `lpad_result_limit_exceeded` on `postgres_rows` and `postgres_adbc`.

A MySQL statement that reads a stored relation more than once fails with error 1146, which
names a temporary table of the server (`'./tmp/#sql...'`), when the server has no memory left
for such tables. On `mysql_rows` that is `PIE-R3003` with the `detail`
`temporary_table_memory_limit_exceeded`: no table of yours is missing, and no row was
wrong. Execute the query again, or raise the server's `temptable_max_ram`
([MySQL relations that a statement reads twice](language.md#mysql-relations-that-a-statement-reads-twice)).

An [`lpad`](language.md#expressions) whose text is past MySQL's
`max_allowed_packet` fails on `mysql_rows` as `PIE-R3003` with the `detail`
`lpad_result_limit_exceeded`. A larger packet or a smaller width avoids it.

`Failure` also has two optional keyword-only fields. When a
[declared-key check](#declared-key-verification) finds a duplicate on
`postgres_rows`, `postgres_adbc` or `mysql_rows`, `failure.relation` is
the physical `(namespace, relation_name)` pair (schema on PostgreSQL,
database on MySQL). `failure.key_fields` is a tuple of physical column
names in scan order. `outcome.primary` carries the same names. Neither
the exception text nor `repr(failure)` includes these names. No key
values are returned. Both fields are `None` on other failures.

`RequestRejected` (PIE-R1xxx) means nothing connected; it also carries the
PIE-R2xxx refusals of the checks that `execute()` runs itself: `PIE-R2003`
on `mysql_rows` and `postgres_adbc`, and `PIE-R2001` and `PIE-R2002` of the
loaded PyArrow on `duckdb_arrow`, and `PIE-R2002` `engine_build_mismatch` on
`sqlite_file`. `AttemptFailed` (PIE-R2xxx and PIE-R3xxx
once an attempt opens) ends the attempt and carries its `outcome`;
`HandleMisuse` (PIE-R4xxx) leaves the attempt unchanged.
`execute()` first checks that `query`, `route`, `access`, `premise` and
`limits` are given and have the right type and that `isolation` is given, in
this order; right after the route's type it checks that the route is
the selected route and the query was compiled for its selected dialect
(`postgres_rows` or `postgres_adbc`/`postgres`, `mysql_rows`/`mysql`,
`duckdb_arrow`/`duckdb`, or `sqlite_file`/`sqlite`, `PIE-R1003`). It
then checks that `values` is `None` or a tuple and `parameters` is `None` or a
dict with string keys (`PIE-R1002`), binds the query to the values and
parameters (`PIE-R1006`, `PIE-R1004`), reads the installed code identity
again (`PIE-R1005`), refuses a result wider than one batch on the PostgreSQL
and MySQL routes (`PIE-R1004` `result_width_limit_exceeded`, see
[Results](#results)) and checks
the values of `premise`, `access`, `isolation` (its type included) and
`limits`, in this order, and raises the first refusal. On `duckdb_arrow` the
input names are checked against the contract's relation names right after
`access`, and the loaded PyArrow (`PIE-R2001`, `PIE-R2002`) and the capture
(`PIE-R1002`) after `limits`, in the order of the
[DuckDB Arrow route](spec/duckdb-arrow-route-v1.md#execute-api). On
`sqlite_file` the path (`PIE-R1002` `access_not_admitted`), `isolation` and
`limits` are checked after the binding, and then the platform and SQLite
build (`PIE-R2002` `engine_build_mismatch`, whose text names the measured build
and
says that the driver and PyArrow are not involved); `execute()` opens no file
([SQLite project mode](spec/sqlite-project-v1.md#request)). Neither of these
two routes refuses a result for its width: `PIE-R1004`
`result_width_limit_exceeded` for a result
wider than one batch covers only the PostgreSQL and MySQL routes.
When an attempt opens, refused environment variables run first; then the
pinned driver and its selected implementation; then pinned PyArrow; all run
before a connection. On Windows, which has no null device to name in
libpq's file options, the PostgreSQL routes then fail the attempt before any
connection: `postgres_rows` with `PIE-R3999` `null_device_missing`, and
`postgres_adbc` with `PIE-R2003` `ambient_connection_profile_conflict`, a
connection profile that the route cannot isolate. On `duckdb_arrow`,
`execute()` has already checked PyArrow, and the attempt checks the pinned
driver before its session. On
`sqlite_file` the attempt checks pinned PyArrow, then the file, before it
opens the file. On the PostgreSQL routes and `mysql_rows` with
`verify_keys=True`, the declared-key checks are the last step of opening: after the session checks,
the source qualification with its catalog checks, the collection preflight,
the source admissions, the guards and a refinement's first preparation, and
before the first statement or batch, so every refusal of those steps comes
first ([Declared-key verification](#declared-key-verification)).
`pyarrow.schema(result)` can instead raise `HandleMisuse`
`PIE-R4004` when it cannot export the schema, without changing the attempt.

`load_bundle()` checks `payload`, `expected_pin`, `accepted_producer` and
`accepted_compatibility` in this order, each given (`PIE-R1001`) and then of
the right type (`PIE-R1002`). Then it checks, in this order:

| `code` | `detail` | What is wrong |
| --- | --- | --- |
| `PIE-R1005` | `accepted_compatibility_mismatch` | the installed code is not the code `accepted_compatibility` names |
| `PIE-R1002` | `bundle_size_out_of_range` | the payload is empty or larger than 32 MiB |
| `PIE-R1007` | `bundle_pin_mismatch` | the payload is not the bytes `expected_pin` names |
| `PIE-R1008` | `bundle_format_mismatch` | the payload is not one `pietto.compiled-execution.v3` document in canonical JSON, or it says in another way what `export_bundle` writes (see below) |
| `PIE-R1008` | `bundle_compatibility_mismatch` | the payload names other code than `accepted_compatibility` |
| `PIE-R1008` | `bundle_producer_mismatch` | the inputs in the payload are not the ones `accepted_producer` names |
| `PIE-R1008` | `bundle_inputs_failed` | the inputs in the payload do not compile |

Nothing is compiled before `accepted_producer` is confirmed. One query has one
bundle, so a payload that compiles is still refused with
`bundle_format_mismatch` when `export_bundle` of its query would write other
bytes: a module's text is not in canonical form, or the payload holds a module
that the query's module does not import, or a part of the contract that the
query does not read. The compiled query then becomes an execution template
(`PIE-R1004`). A saved job that holds a
bundle which fails one of these checks is refused with `PIE-R1009` and the same
`detail`.

`export_bundle()` checks that `query` is given (`PIE-R1001`) and is a
`CompiledQuery` (`PIE-R1002`), builds the bundle, compiles it as `load_bundle`
does and compares the SQL, the slots with their values and the parameters with
the query's own. It refuses with `PIE-R1004`:

| `detail` | Meaning |
| --- | --- |
| `bundle_inputs_unrepresentable` | a module of the query is longer than 1 MiB in canonical form, the whole bundle than 32 MiB, or the emission document of the canonical form than its limit: 16 MiB, or the contract's `artifact_bytes`. The document holds source positions, so a query just below that limit as you wrote it can be over it in canonical form |
| `internal_bundle_mismatch` | the bundle does not give the same query. This is a defect in Pietto: please report it |

Error text never contains a password, driver message, SQL text, value or bundle
content, and a public error is not chained to the private or driver exception
it classifies. A
`KeyboardInterrupt` or another `BaseException` that is not an `Exception`
passes through unchanged after bounded cleanup and is recorded as `PIE-R3008`.
If it arrives while the attempt commits, rolls back or closes its connection,
the outcome also records that step's `PIE-R3006` or `PIE-R5001` cleanup failure;
the original exception still propagates.

## Values

With `literal_policy="bind-safe"`, the literals that Pietto sends to the server
as parameters of the prepared statement are the query's slots; the SQL text is
the same for every value. `query.slots` gives the tag of each slot, `Bool`,
`Int`, `Float` or `Text`, in slot order, the order in which `execute()` takes
their values. Compiled with `bind-safe`, the example's `1` in `where id > 1` is
its only slot: `query.slots` is `('Int',)`, and `values=(3,)` returns the rows
with `id > 3`. A `preserve` query writes its literals into the SQL text and has
no slots.

Slot order is the compiler's order of the literals:

- The tables and queries that the query reads come first, each after the ones
  it reads, then the query itself. This is the compiler's schedule, not the
  order in which the query names its inputs: in `union all a, b`, the
  literals of `b` come first when `b` is declared before `a`. A table that the
  query reads twice contributes its literals once. The relation
  lets of a table or query come before it, each after the lets it reads and
  otherwise in the order they are written; a let read twice also contributes
  its literals once.
- In a simple row query, literals of scalar `let` values precede WHERE and
  SELECT literals; each expression is read from left to right. With
  `let bonus = id + 30`, `where id > 1 and label != "x"` and
  `select more = bonus + 7`, the slots are `30`, `1`, `"x"` and `7`.
  For expressions containing nested ANY or scalar expansion, consume the
  compiler's actual `fixed_values` and `parameter_uses`; source name order is
  not an alternative binding order.
- The live query's `emission` shows every slot: `fixed_values[i]` is slot `i`
  with its tag and compiled value, and the `ranges` entry of kind `parameter`
  whose `subject` is that record's `site` locates the literal in your source
  file through its origin's `location` (`path`, `line` and `column`). A loaded
  bundle has no `emission` but keeps the slot order of the query it was
  exported from, so keep this mapping with your records if you need it.

The values:

- `values=None`, the default, binds the values the query was compiled with
  (for a loaded bundle, the values recorded in it).
- Otherwise `values` is a tuple with exactly one value per slot, in slot order,
  each of its slot's exact type; nothing is converted. `Bool` takes a `bool`;
  `Int` an `int` that is not a `bool`, from `-2**63` to `2**63 - 1`; `Float` a
  finite `float`, never an `int`; `Text` a `str` that UTF-8 can encode. On
  PostgreSQL it contains no NUL character, which `text` cannot hold; MySQL
  receives, compares and returns one like any other character. A list or any
  other type is refused with `PIE-R1002` (`values_type_mismatch`). A tuple of
  another length is refused with
  `PIE-R1006` and `detail` `slot_count_mismatch`, and a value outside its
  slot's type
  or range with `PIE-R1006` and `detail` `slot_value_mismatch:<ordinal>:<tag>`,
  where `<ordinal>` is the 0-based slot number; neither shows the value.
- A slot is one literal. In `where id > -1` the slot holds `1` and the minus
  stays part of the query, so `values=(5,)` means `id > -5`. `LIMIT` counts and
  window frames are part of the query, never slots.
- On PostgreSQL and MySQL, `select amount` followed by `order by amount + 1`
  uses a fixed ordering expression. Its `1` adds no slot. If you select
  `amount, fee = amount + 1`, both `order by fee` and an exact, unique
  match such as `order by amount + 1` read the selected result. Under
  `bind-safe`, replacing the one slot in the selection affects both the
  returned value and the order.
- The direct lower bound `-9223372036854775808` stays in PostgreSQL and
  MySQL project SQL even under `bind-safe`. Its magnitude would exceed
  the largest `Int` slot value. With only `where id >= -9223372036854775808`,
  `query.slots` is empty and `values=(5,)` fails with `PIE-R1006`
  (`slot_count_mismatch`). In `where id >= -9223372036854775808 and id > -1`,
  only the `1` occupies a slot. Passing `values=(5,)` changes the second
  comparison to `id > -5`. To vary the lower bound itself, declare
  `query result(low: Int):` and use `where id >= low` with
  `parameters={"low": 5}`. An existing plain `Int` slot can itself
  receive the minimum. For example, `where id >= 0` with
  `values=(-9223372036854775808,)` keeps its one slot.
- A value of the right type can still make the query impossible to prepare:
  under a sign or inside arithmetic, a slot accepts only values whose result
  stays representable for every value that the contract's domains allow, so
  `-2**63` under that minus is refused. That is `PIE-R1004` with `detail`
  `slot_value_out_of_range`, which does not name the slot. On PostgreSQL a
  `bigint`
  result that may leave signed 64 bits but meets them binds instead, as
  project SQL emission admits it (see [Language](language.md)): PostgreSQL's
  checked `bigint` operators refuse a value outside signed 64 bits, so the
  attempt may fail after connecting, with `PIE-R3003` and SQLSTATE 22003,
  while PostgreSQL plans or runs the statement, and never returns a wrong
  value. PostgreSQL SQL emitted for single-file and project `sum(Int)` uses
  the same checked `int8` boundary: a physical `bigint` sum outside signed 64
  bits may likewise report SQLSTATE 22003, with no promise of when it does.
  A result wholly outside signed 64 bits, as that of `-2**63` under
  the minus, is still refused.
- A slot that is the dividend or the divisor of an `Int` `/` or `%` takes every
  signed 64-bit value, on PostgreSQL and MySQL alike. A divisor bound to 0
  fails when the statement runs, with `PIE-R3003` and the detail
  `int_division_by_zero`, unless the dividend is `None`
  ([`Int` division](language.md#int-division)).
- A project's GROUP BY key that is a closed `Int` form of a field with a
  product `x * c` or `c * x` in it, nested and through `let` names, as
  `id * 2`, `(id + 1) * 2`, `3 - -id * 2` or `let a = id * 2` and then
  `let k = a + 1`, in a grouped query without a JOIN, is one to one where
  `c` is not 0, and the proof that an aggregate reads no row a JOIN
  repeats may read that (see [Language](language.md)). A binding derives
  the key's facts again from its values, so where the executed query
  checks only through that proof, 0 for its `c` is `PIE-R1004`
  `slot_value_out_of_range`, whatever the contract's domains. Every other
  binding binds as before, 0 included where no such proof reads the key; MySQL
  emits no such key.
- The two `Float` literal slots of one `+`, `-` or `*`, as in `1.5 * 2.0`,
  take only a pair whose binary64 result is finite and, for a product of two
  non-zero values, does not round to zero, on PostgreSQL and MySQL alike; any
  other pair is `PIE-R1004` `slot_value_out_of_range`. A subnormal product or a
  zero factor binds.
- A top-level `and` conjunct `Float(x) == c` of a project WHERE without a
  JOIN, `x` an `Int` field, fixes `x` where `c` is below 2**53 in
  magnitude, as from 2**53 on two `Int` values cast to one double, and the
  proof that an aggregate reads no row a JOIN repeats may read that (see
  [Language](language.md)). A binding derives the fix again
  from the value of `c`'s slot, so where the executed query checks only
  through that proof, a value of 2**53 or more in magnitude is `PIE-R1004`
  `slot_value_out_of_range`. Every other binding binds as before, such a value
  included where no such proof reads the fix.

## Parameters

A query can declare named parameters in its header, for example
`query since(low: Int, note: Text | None):`, and read them wherever a literal
of their type can stand, LIMIT and window frame offsets included (see
[where a parameter cannot stand](language.md#where-a-parameter-cannot-stand)).
Pietto sends each parameter to the server as a
parameter of the prepared statement, under either literal policy, so the SQL
text is the same for every binding: PostgreSQL reuses one `$n` per parameter,
MySQL sends one `?` per read. `compile_query` gives the `pietto.sql-emission.v2`
artifact of the unbound statement as `emission`, and `query.parameters` names
each parameter as `(name, tag, nullable)` in declaration order, for example
`(('low', 'Int', False), ('note', 'Text', True))`. A query without a header has
`parameters == ()`.

`execute(query, ..., parameters={"low": 5, "note": None})` binds them:

- `parameters` is a dict with exactly one entry per declared parameter, keyed
  by its name. `None`, the default, is an empty dict. Anything but a dict, or a
  key that is not a `str`, is refused with `PIE-R1002`
  (`parameters_type_mismatch`).
  A missing or extra name is refused with `PIE-R1006` and `detail`
  `parameter_names_mismatch`.
- Each value has its parameter's exact type, as for slots (see
  [Values](#values)); nothing is converted. `None` is accepted only for a
  parameter declared with `| None` and sends a typed NULL. Any other value is
  refused with `PIE-R1006` and `detail`
  `parameter_value_mismatch:<ordinal>:<tag>`, where
  `<ordinal>` is the 0-based declaration position; neither shows the value.
- A `Decimal(p, s)` parameter takes a finite `decimal.Decimal` that is exactly
  a `numeric(p, s)`: at most `s` fraction digits and `p - s` integer digits;
  nothing is rounded, so `Decimal("0.001")` for `Decimal(9, 2)` is refused.
  A `Date` parameter takes a `datetime.date` (not a `datetime.datetime`) from
  `1000-01-01`, a `Timestamp` parameter a naive `datetime.datetime` from
  `1000-01-01 00:00:00` to `9999-12-31 23:59:59.499999` (the civil interval
  of a Date or Timestamp source), and a `UUID` parameter a `uuid.UUID`. Any
  other value, a string included, is `PIE-R1006`
  `parameter_value_mismatch:<ordinal>:<tag>`. Each such value is sent as its
  canonical text on `postgres_rows`, `postgres_adbc` and `mysql_rows`.
  The statement converts the text to the parameter's physical type.
  The spelling is a Decimal without exponent or
  trailing zero (`Decimal("12.50")` is sent as `12.5`, `-0.00` as `0`), an ISO
  date, an ISO timestamp with a space and six fractional digits, and the
  lower-case UUID.
- `query.parameters` names such a parameter by its type name alone, for
  example `('floor', 'Decimal', False)`.
- A value-dependent check that the template could not decide, listed as the
  artifact's `binding_obligations` (an `Int` result range, a `Text` result
  width or the interval of a count), is checked for each binding. A value it
  does not accept, such as `low = 2**63 - 1` under `low + 1`, a negative LIMIT
  or a bucket count of 0 ([the intervals](language.md#query-header-parameters-in-explicit-module-projects)),
  is `PIE-R1004` with `detail` `slot_value_out_of_range`; a count on
  `duckdb_arrow` and `sqlite_file` is `PIE-R1006` with
  `parameter_value_mismatch:<ordinal>:<tag>`. On PostgreSQL an `Int` result range that meets signed 64 bits is accepted, as for a slot
  (see [Values](#values)), such as `low = 1` under `low + qty` over a
  `bigint` field, and the attempt may then fail with `PIE-R3003` and
  SQLSTATE 22003. Every binding derives the query again and checks that its
  SQL text is the template's.
- `values` and `parameters` are independent: a `bind-safe` query takes both.
- Every route binds them the same way: `postgres_rows` and `postgres_adbc`
  send one `$n` per parameter, `mysql_rows` one `?` per read, in the order the
  artifact's `parameter_uses` give. PostgreSQL project SQL numbers each `$n`
  in the order the SQL first writes the parameter (its `server_index` in
  `parameter_uses`), not in header order: for `query q(d0: Date, d1: Date):`
  with `where day < d1 and day >= d0`, `$1` is `d1`. `execute()` binds by name, so this
  matters only to a caller that runs the emitted SQL with its own driver,
  who binds by `server_index`.

All of these checks run in `execute()`, before any connection.

A bundle holds no parameter value. `load_bundle` returns a query with the same
`parameters`, and each `execute()` of it binds anew (see
[Query bundles](#query-bundles)).

The saved-result calls take the same `parameters` argument; anything but
`None` or a dict with string keys is `PIE-R1002` (`parameters_type_mismatch`)
before the workspace opens.

- `save`, `save_recoverable` and `relay_live` start a new generation, so they
  bind the given parameters like `execute()`: a missing, extra, mistyped,
  illegal NULL or out-of-range value is refused before the workspace opens or
  any connection is made. Each new binding, also one added to an existing
  `job`, may use new values.
- `open_saved_read`, `release_saved_read`, `publish_saved_generation`,
  `verified_export` and `recover` restate the saved generation's binding:
  `parameters` must name every parameter of a saved binding that has them,
  each with a value equal to the saved one and of the same type (`True` is not
  `1`, `-0.0` is not `0.0`, and `None` is a NULL of the declared type; a
  Decimal is equal by value whatever its scale, so `Decimal("12.5")` restates
  `Decimal("12.50")`; a `datetime.datetime` is not a `date`, and a UUID's text
  is not a `uuid.UUID`). Any
  difference, a missing or extra name included, is `PIE-R1009` with `detail`
  `saved_binding_mismatch`, exactly as for `values`. A saved binding holds at
  most 4 MiB of values, as the job records them; a save of more is `PIE-R1009`
  with `saved_binding_limit_exceeded`. The rule of a difference holds in `recover`
  also for
  a value that cannot bind at all (mistyped, illegal NULL, out of range) once
  the query declares parameters or `parameters` names any. The other inputs
  are still checked first, in the same order as for a value that binds: the
  access, premise, limits and isolation and, for R2, the live query, its
  `source_requirements` and the five shapes R2 refuses (see above) before the
  workspace opens, then
  the workspace's own checks; then the saved binding refuses the
  restatement. Only a `recover` without parameters still refuses a `values`
  entry that cannot bind before the workspace opens, as before. A saved
  binding without parameters takes `parameters=None` (or `{}`) as before.
- `save_recoverable` and `recover` keep their own shape rules: a query whose
  result has no recoverable coordinate basis is refused as before.
- The workspace records the parameter values with the slot values in the
  binding's typed vector (`pietto.binding-vector.v2`, NULL with its tag), and
  the generation description names each parameter, its type and its
  placeholder positions. A Decimal, Date, Timestamp or UUID value is stored as
  `[tag, text]` with the canonical text above; the vector format stays
  `pietto.binding-vector.v2` and the generation description keeps interface
  `parameter` 1. A binding without parameters is recorded exactly as
  before. A workspace or job from an earlier release is not migrated.

## Query bundles

`export_bundle(query)` returns a `QueryBundle`: `payload`, the bundle bytes,
and three records of 64 lowercase hexadecimal characters each:

- `pin`, the content identity of exactly these bytes;
- `producer`, the identity of the inputs in the bytes and of the code that
  compiled them;
- `compatibility`, the identity of the Pietto code that was installed when
  the query was compiled; only installed code with that identity loads and
  runs the bytes.

The bytes are what the compiler read, not what it made of it. A
`pietto.compiled-execution.v3` bundle is one canonical JSON document with:

- the full text of every module that the query's module imports, directly or
  through other modules, and of the query's own module. The text is in
  canonical form: without comments, in one formatting;
- beside the text of a module, the constants of it that `constants` gave a
  value, each with its name and its value in one spelling. A module without
  one has no such member, and a constant of a module that the query does not
  import is not named;
- the emission contract as far as the query reads it (see `compile_query` in
  [API](#api));
- the query's module, kind and name, the dialect, the literal policy and the
  code identity.

`load_bundle` compiles these inputs again. So comments, formatting and modules
that the query's module does not import leave the bundle and its records as
they were, and a bundle that is changed after its export is refused: what
loads is what the inputs named by `producer` compile to. A bundle of the
example is about 2 KB.

`load_bundle(payload, *, expected_pin, accepted_producer,
accepted_compatibility)` returns a `CompiledQuery` with `origin` `"bundle"`
that runs exactly like the query it was exported from: the same SQL, the same
slots and, for `values=None`, the same values. It reads no project file. A
load takes about as long as the compile of the query, and an export up to about
twice as long, because it writes each module in canonical form and loads its own
bytes to check them. Each load is a new query, and nothing about an accepted
bundle is remembered, so keep the loaded query to run it more than once. A query
that declares parameters has the same `parameters` after the load; each
`execute()` binds them anew. The bundles of earlier releases
(`pietto.compiled-execution.v1` and `.v2`) are not read: export the query again.

`bundle_query.py` sits next to `run_query.py` in the example. It builds the
bundle from `demo-exec` with `bind-safe` literals, then loads it and runs it
with two values. Run it like `run_query.py`, with the password on standard
input:

```python
import sys

import pyarrow as pa

from pietto.execution import (
    PostgresAccess,
    PostgresDeploymentPremise,
    compile_query,
    execute,
    export_bundle,
    load_bundle,
)

# Build: compile, export and write the bundle bytes.
bundle = export_bundle(
    compile_query(
        "demo-exec",
        module="main.pietto",
        kind="table",
        name="active_items",
        dialect="postgres",
        emission_contract="contract.json",
        literal_policy="bind-safe",
    )
)
with open("active_items.bundle", "wb") as file:
    file.write(bundle.payload)
# Keep these three records in your own records, not next to the bundle file.
records = dict(
    expected_pin=bundle.pin,
    accepted_producer=bundle.producer,
    accepted_compatibility=bundle.compatibility,
)

# Run: load exactly the bytes the records name, then run them twice.
with open("active_items.bundle", "rb") as file:
    query = load_bundle(file.read(), **records)
print(query.origin, query.slots)
access = PostgresAccess(
    host=sys.argv[1],
    port=int(sys.argv[2]),
    database=sys.argv[3],
    user=sys.argv[4],
    password=sys.stdin.readline().rstrip("\n"),
    sslmode=sys.argv[5] if len(sys.argv) > 5 else "require",
    ca_file=sys.argv[6] if len(sys.argv) > 6 else None,
)
premise = PostgresDeploymentPremise(schemas=("fixture", "pg_catalog"))
for value in (1, 3):
    ids = []
    with execute(
        query, route="postgres_rows", access=access, premise=premise, values=(value,)
    ) as result:
        for batch in result:
            with batch:
                ids.extend(pa.record_batch(batch).column("id").to_pylist())
    print(value, sorted(ids), result.outcome.end)
```

It prints `bundle ('Int',)`, then `1 [2, 2, 3, 5] COMPLETE` and
`3 [5] COMPLETE`.

A bundle never vouches for itself. Each entry has its own trust basis:

| Entry | What it trusts | Where that comes from |
| --- | --- | --- |
| `compile_query` | the project files under the root you name, read once when compiling, and the installed code | your own project |
| `load_bundle` | exactly the bytes `expected_pin` names, holding the inputs `accepted_producer` names, for the code `accepted_compatibility` names; all three are computed from the bytes or the installed code and compared before anything is compiled | your own records, typically taken from `export_bundle` when you build the bundle and kept apart from where the bytes travel |

- The three records are required keyword arguments without a default. Pietto
  never takes them from the bytes, a file beside them or the environment, and
  it has no function that turns bytes you pass, or the installed code alone,
  into a record: records come only from `export_bundle` of a query that you
  compiled or loaded yourself. The producer is computed from the bytes and the
  compatibility is read from them; both are compared with yours, never adopted.
- The pin and the producer are content identities, not signatures. They
  protect the bytes only when they come from your own records: whoever can
  change the bytes can also compute both for the changed bytes, and changed
  bytes loaded with such records are accepted when they compile. With either
  record from your own export they are refused. Keep the records where the
  sender of the bytes cannot change them. Pietto has no signing, registry or
  revocation. The records are deterministic identities of the content, not
  secrets: they confirm a guess of the query's literals and names, so where
  the literals matter, keep the records as confidential as the bundle.
- A bundle is source: it holds the canonical text of every module that the
  query's module imports, with its own, in clear text, also the definitions
  that the query does not read, and the query's emission contract. It holds no
  comment, no module outside those imports, nothing of how the contract
  describes a source the query does not read, and never an access, a premise, a
  credential or the state of an attempt: exporting before and after attempts
  gives the same bytes. Give a bundle only to those who may read these
  modules. Pietto never shows its
  content: errors carry category words only, and `repr()` of a `QueryBundle`
  shows only the length of its payload.
- A loaded query is an ordinary direct query: every `execute()` takes its own
  access and premise, the premise's `schemas` must cover the bundle's own
  sources (`PIE-R1002` otherwise), and the sources are requalified in every
  attempt. No SQL text enters through a bundle: bytes that are not a bundle,
  SQL text included, are refused with `PIE-R1008` even under their own pin.
- Only queries that `compile_query` can produce are loaded, because a load is
  a compile.
- The same query of the same project files, contract and literal policy,
  compiled by the same installed code, gives byte-identical bundles wherever
  the project directory is, and whatever its comments, formatting and
  modules outside the imports of the query's module are.
- A bundle loads only while the installed code has the identity that its
  compatibility names. A bundle from other code is refused with `PIE-R1005`,
  and a saved job from other code with `PIE-R1009` (`detail`
  `job_code_mismatch`) by every call but `inspect_job`, which reads only its
  recorded metadata (see [Known limitations](#known-limitations)); neither is
  read as if the code were the same: that refusal, rather than a misreading,
  is what this contract promises, provided every process that imported
  Pietto restarts after the installed code changes
  ([Repeated calls and invalidation](#repeated-calls-and-invalidation)); a
  process that keeps running can label what it builds afterwards with the
  new identity. How the identity is computed is an
  implementation detail; this implementation takes the digest that the
  wheel's build recorded while every installed file keeps the bytes that the
  wheel's `RECORD` lists, and otherwise a digest of the installed files, so
  a change of any of them, which includes every Pietto release, refuses
  earlier records.
  Export the bundle again from the project with the new code, or keep the
  environment that built it to run it; there is no migration and no
  compatibility between versions, and no promise that a version's bundle or
  job loads on every supported installation of that version.

## Repeated calls and invalidation

A `CompiledQuery` can be executed any number of times, one call after another.
Each `execute()` binds the query afresh and is a new attempt; the calls share
only the immutable compiled query. Values, access, role, premise, limits and
isolation come from that call, and each attempt qualifies the sources and meets
the server's privilege checks itself. Qualification does not check column
privileges: a source the query reads only through `exists`, directly or inside
a let read that way, needs the SELECT privilege on the table or on at least one
of its columns (a `scalar` read needs it on the column it reads and an `in`
read on the column it compares with, like any other read), and without it the
database refuses the statement during the attempt (PostgreSQL SQLSTATE `42501`,
MySQL error `1142`), reported as `PIE-R3003`. A refused call creates nothing
and changes nothing, and a failed attempt does not affect the next one. Pietto
caches no binding, request, qualification, accepted bundle or failure.

The code identity is that of the installed Pietto files at
the moment of each call, not that of the modules a running process has already
imported. After the installed code changes, for example by an upgrade, restart
every process that imported Pietto before it compiles, exports, loads or
executes again. A process that keeps running refuses what it compiled or
loaded before the change (`PIE-R1005`), but a query it compiles afterwards, and
a bundle it exports from it, carries the new identity although its old modules
built them; such a bundle may differ from the bundle the new code builds, or be
refused by it.

| What changes after `compile_query` or `load_bundle` | A later `execute()` | A later `load_bundle()` |
| --- | --- | --- |
| The values | Each call binds its own. | Not applicable. |
| The access, role, password or premise | Each call uses its own; the server authorizes each attempt. | Not applicable. |
| Database definitions, privileges or rows | Requalified and authorized in each attempt (`PIE-R2007`, `PIE-R3003`). | Not applicable. |
| An installed Pietto file or its `RECORD`, including any upgrade | `PIE-R1005` for every query compiled or loaded before; it works again when the code is restored. | The old records: `PIE-R1005`. The old bytes relabeled with the new compatibility: `PIE-R1008`. |
| The bundle bytes | Nothing for a query already loaded; it keeps what it loaded. | Changed bytes under the old pin: `PIE-R1007`. Under a new pin and the old producer: `PIE-R1008`. |
| The project's source files or contract | Nothing for a query already compiled: it is a snapshot, and the edits take effect with the next `compile_query`. | A new export has another producer and pin; records of two exports mixed together are refused (`PIE-R1007`, `PIE-R1008`). A change only to comments, to formatting, to modules that the query's module does not import, or to how the contract describes sources the query does not read keeps the producer and pin, so that query's bundle and saved jobs stay valid. |

## Bounded Collect and Unnest

`compile_query` and `load_bundle` prepare the admitted PostgreSQL collection
shapes without connecting. `execute(..., route="postgres_rows")` supports
parallel Collect fields with Int, Bool, finite Text, finite Float, Decimal,
Date, Timestamp and UUID children. One CROSS, INNER or LEFT Unnest can expand
one collection while the result retains another collection. Named and imported
producers, ordinary JOIN carry, scalar filtering and header parameters preserve
the whole nested field. Grouped child producers are admitted; a collection itself
is never a scalar grouping, comparison or ordering key. The public live path
uses the compiled graph, as does a loaded bundle.

Each collection keeps its child's authored ordering, including the documented
lack of a tie-break guarantee. A missing outer-JOIN container is `None`, distinct
from an empty `[]`. Float keeps binary64 bits; Decimal keeps its precision and
scale, using decimal128 or decimal256 as needed. Date stays within
1000-01-01..9999-12-31, Timestamp is timezone-free civil microseconds, and UUID
keeps its exact 16 bytes. Pietto's own PostgreSQL sessions set and verify
`extra_float_digits=1` and `DateStyle=ISO,MDY`, including existing flat requests.

After source qualification and before the main SQL, the attempt checks
`server_encoding = UTF8`, bounded physical-root counts and actual Text octet
lengths in the same owned read-only REPEATABLE READ or SERIALIZABLE snapshot.
A physical parent root is at most 64 rows; a root used by a collected child is
at most 16 rows (the tighter cap applies when one root has both roles). Each
Text field is at most 256 UTF-8 bytes. Computed Text needs an independently
bounded representation. An unknown or unsupported bound is refused, and a
source or value beyond a bound of this check, or of the next paragraph, fails
the attempt with `PIE-R3004` `collection_limit_exceeded`; no
protective LIMIT is added to the query. A declared Text size alone is not a
runtime size guarantee.

Preflight bounds every emitted DataRow field, batch/total bytes and retained
child occurrences. Physical roots are counted once, but each JOIN edge and each
retained occurrence contributes to the bound. `batch_rows` and `max_rows` count
top-level result rows, including expansion after Unnest. Outer JOIN bounds also
account for unmatched rows and absent containers. Filtering need not shrink the
conservative bound, so a query can be refused even when its actual result would
fit. These are result-transport bounds, not bounds on server executor memory or
all protocol, driver or Arrow allocation costs. A parent collection is never
split across batches.

`postgres_rows` is the only route of a collection. `postgres_adbc` refuses
one before a connection with `PIE-R1003` `collection_route_not_admitted`. A
MySQL project
refuses every Collect read and Unnest when it is compiled (`PIE-B1003`
`collect_not_admitted` and `unnest_not_admitted`; from
`compile_query`, a `CompileRejected` that carries them), so `mysql_rows`
never runs one, and a PostgreSQL query given to `mysql_rows` is `PIE-R1003`
`route_dialect_mismatch`, as any query compiled for another dialect is.
DuckDB and SQLite projects refuse a Collect read as a query shape they do
not admit (`PIE-B1003` `query_shape_not_admitted`, on DuckDB with
`select_expression_not_admitted`).
There is one collection layer: collecting a let whose field is itself
collected is PIE-S2803, so no result holds a list inside a list. Ordinary
`save(..., route="postgres_rows")` preserves admitted
nested results in the existing v7 workspace, including final-flat Unnest.
Source-free R1 and independent `verified_export` read the fixed saved checkpoint
with the original nested schema and complete child lists. Checkpoint extents,
batch row limits and ACKs count top-level parent occurrences; children have no
separate cursor or ACK. An empty capture retains its schema-bearing EOF member.
Each exported member is verified before its first returned slice; a zero-row
export returns no slice, and exhaustion is only the end of its local scope.
`save_recoverable` and `recover`, R2's guarded and refined execution, refuse
a collection with `PIE-R1004` `recovery_collection_not_admitted`, and
`relay_live`, whose sink would take nested effects, refuses it with `PIE-R1004`
`relay_collection_not_admitted`.
Nested IPC remains an internal checked transport, not a public IPC API.

## Declared-key verification

**Estimate the read and lock cost before enabling `verify_keys`.** This
option arrived in 0.2.7 and defaults to `False` on both PostgreSQL routes
and `mysql_rows`. A check can scan the entire relation. With MySQL
`serializable`, shared locks can delay writers until the attempt ends.
The option applies to live `execute()` calls. It cannot certify future data.

DuckDB uses a separate [capture check](spec/duckdb-arrow-route-v1.md#capture).
For a JOIN with an aggregate it checks declared keys on the copied inputs.
An identical ordered key on the same copied columns can reuse a successful
check within that capture. Both DuckDB and SQLite require `premise=None`.

A `unique(...)` key in a shape is a trusted declaration: the compiler admits
an aggregate over JOIN rows when the keys prove that the JOIN repeats no row
the aggregate reads, and it never reads the data. A source that breaks such a
key gives a wrong result without an error. On the PostgreSQL routes and on
`mysql_rows`, `PostgresDeploymentPremise(schemas, verify_keys=True)` and
`MySQLDeploymentPremise(schemas, verify_keys=True)` check the declared keys
against the data each time the following condition holds.

- **When.** The compiled query must contain a JOIN and at least one aggregate
  or aggregate window (`sum`, `count`, `avg`, `min` or `max` with `window(...)`).
  They may appear in different query blocks. With `verify_keys=False`, the default, no attempt
  sends a check, and statements, results, `Outcome`, errors and `repr()` are
  as without the field.
- **Which keys.** Each source the statement reads contributes all its
  declared `unique(...)` keys, including keys the statement does not use.
  Pietto reads them from the verified compiled query and never consults
  the database catalog for keys. Repeated reads of one source share its
  checks. Within each source declaration, checking a key also covers any
  key that contains all of its fields. Across declarations of the same
  physical relation, only identical sets of physical columns share a scan.
  The first remaining key for that column set determines the column order
  in the scan and in `failure.key_fields`.
  For example, if one source declares keys on `id`, on `(id, region)`
  and on `email`, checking `id` also covers `(id, region)`. Checking
  `email` costs another statement even if the query reads only `id`.
- **How.** One statement per key, in the compiled query's source order and
  then its key order, on the attempt's own connection in its READ ONLY
  transaction, as the last step of opening: `SELECT 1 FROM
  "schema"."relation" WHERE ("k1" IS NOT NULL) AND ("k2" IS NOT NULL) GROUP
  BY "k1" COLLATE "C", "k2" HAVING (count(*) > 1) LIMIT 1`, with `COLLATE
  "C"` on `Text` fields only. On `mysql_rows` it is ``SELECT /*+
  MAX_EXECUTION_TIME(n)
  SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
  SQL_BIG_RESULT 1 FROM `schema`.`relation` WHERE
  (`k1` IS NOT NULL) AND (`k2` IS NOT NULL) GROUP BY `k1` COLLATE
  utf8mb4_0900_bin, CASE WHEN `k2` = 0 THEN 0e0 ELSE `k2` END HAVING
  (count(*) > 1) LIMIT 1``, with `COLLATE utf8mb4_0900_bin` on `Text` fields
  and the `CASE` on `Float` fields, since MySQL can group `-0.0` apart from
  `0.0` beside a wide key or in a `MEMORY` temporary table. `n` is the
  attempt's time left in milliseconds, rounded up and at most 10,000, so the
  server ends the check itself by the deadline or after 10 seconds, also when
  the client has stopped reading; `SQL_BIG_RESULT` makes MySQL group by
  sorting, which on a large relation is much faster than its default
  temporary table. The checks and the statement read one snapshot.
  Equality is Pietto's `==`: a row with a NULL in the key takes no part,
  `Text` compares by its bytes (`'a'` differs from `'A'` and from `'a '`), and
  a `Float` `-0.0` equals `0.0`. PostgreSQL also groups `NaN` with `NaN`, so
  two `NaN` rows are refused, values outside the `finite_float` domain that
  the source already promises.
- **Refusal.** The first key that finds two equal rows fails the attempt as
  it opens with `PIE-R2007` (`source_key_duplicate`), before any
  batch. The
  [failure](#errors) names the relation and key fields without their values. A check that the 10 second statement limit ends is `PIE-R3002`,
  one that the attempt's deadline ends `PIE-R3001`, and a server error, such
  as a role without `SELECT` on a key column, `PIE-R3003`, as for any
  statement. On `mysql_rows` a check that its own limit ends, with MySQL's
  error 3024 or at the route's 10 second read wait, is `PIE-R3002` too, while
  error 3024 of the statement itself stays `PIE-R3003`. A check's one possible row counts under `max_bytes` with the
  qualifying reads; there is no row cap. A PostgreSQL relation with row-level
  security does not qualify as a source (`PIE-R2007`), with the check or
  without it.
- **Locks.** On `mysql_rows` under `serializable`, InnoDB holds a shared
  lock on every row that a check reads until the attempt's transaction ends,
  READ ONLY as it is, so a writer to those rows waits for the attempt, up to
  its `innodb_lock_wait_timeout` (50 seconds by default). `stable` takes no
  lock.
- **Cost.** A check reads every row of its relation, or every row that its
  view gives. On PostgreSQL 18.6 with a container's default settings
  (`shared_buffers` 128 MB, `work_mem` 4 MB, two parallel workers per
  gather, JIT on), a check of a `Text` key, the slowest kind measured, read
  about 3.5 million rows a second (16 million rows in 4.6 s; an `int8` key
  in 2.4 s), so one check within the 10 second limit covers about 35 million
  rows. On MySQL 8.4.12 with a container's default settings (InnoDB buffer
  pool 128 MiB, `tmp_table_size` 16 MiB, `temptable_max_ram` 1.41 GiB,
  `temptable_max_mmap` 0), a check of a `Text` key, again the slowest kind
  measured, read about 1.4 million rows a second (8 million rows in 5.9 s; a
  `bigint` key in 3.1 s), so one check within its 10 second limit covers
  about 13 million rows.
- **Scope.** The observation lives in its attempt only: it is never cached,
  saved or made compiled evidence, and `premise_compliance` stays
  `NOT_INDEPENDENTLY_VERIFIED`. Nullability, domains and the other
  declarations are not checked, and `save`, `save_recoverable`, `recover` and
  `relay_live` refuse the field on (see [Saved-result API](#saved-result-api)).

For example, `customers` maps to `shop.customers` and declares `unique(cid)`
but holds two rows with `cid` 1, and `revenue` sums the orders of each region:

```pietto
shape Customer:
    cid: Int
    region: Text
    c_cid = unique(cid)

shape Order:
    id: Int
    cid: Int
    amount: Int

source customers: Customer = postgres.table("customers")

source orders: Order = postgres.table("orders")

query revenue:
    from orders
    let c = customers
    inner join c on orders.cid == c.cid
    group by:
        c.region
    select:
        region = c.region
        total = sum(orders.amount)
```

With the rows `(1, "north")`, `(1, "north")` and `(2, "south")` in
`customers` and the orders `(10, 1, 5)` and `(11, 2, 7)`, the default attempt
returns `north` with `total` 10, the order of customer 1 counted twice, and
`south` with 7; with `verify_keys=True` the attempt is refused:

```python
premise = PostgresDeploymentPremise(schemas=("shop", "pg_catalog"), verify_keys=True)
try:
    with execute(query, route="postgres_rows", access=access, premise=premise) as result:
        batches = list(result)
except AttemptFailed as error:
    assert error.failure.code == "PIE-R2007"
    assert error.failure.detail == "source_key_duplicate"
    assert error.failure.relation == ("shop", "customers")
    assert error.failure.key_fields == ("cid",)
    assert error.outcome.primary == error.failure
```

## Results

Each `ResultBatch` has the query's result schema: one uniquely labelled field
per selected column, in select order, with the contract's Arrow type and
nullability. Values are checked before their batch is returned. Rows keep the
server's order and duplicates; only an `order by` fixes that order.
`pa.schema(result)` returns this schema before any row, including for an
empty result, without opening the handle. Pass batches rather than a handle to
libraries: a library that accepts an iterable can iterate a handle and thereby
open and consume its attempt. `pietto.interop` converts one batch into a pandas
or Polars DataFrame, a NumPy array, a SciPy CSR or COO array or
a Matplotlib artist ([Python interoperability](interop.md)).

A collected field is an Arrow `list<item: struct<...> not null>`: one
non-null struct for each child row, in the collection's order, whose fields
are the child fields in order with their own types and nullability, such as
`list<item: struct<i: int64 not null, b: bool, t: string> not null>`. The
list is null only for a missing outer-JOIN container
([Bounded Collect and Unnest](#bounded-collect-and-unnest)). From `0.2.3`
this result format, flat and nested, is frozen within `0.2.x`.

`batch_rows` and `batch_bytes` bound one batch; `max_rows` and `max_bytes` bound
the whole attempt. All are finite positive integers; their defaults are 256
rows, 1 MiB, 1,048,576 rows and 64 MiB. `batch_rows` is at most 4096 and
`batch_bytes` at most 8 MiB; `max_rows` and `max_bytes` have no upper cap.
`max_rows` counts the rows of the result and none of a catalog read. For a query
that reads a collection, also in a relation whose collection it does not select, it
applies to a bound on those rows, which the attempt takes from its sources before the
statement runs and which can be higher
([Bounded Collect and Unnest](#bounded-collect-and-unnest)).
`max_bytes` includes the route's qualifying profile and catalog reads plus every
delivered batch, including one you have closed. A batch that would cross a bound
is refused whole (`PIE-R3004`); it is never truncated, and batches already
delivered remain valid. On `postgres_rows`, `postgres_adbc` and `mysql_rows` the
read before `COMMIT`, or before the `ROLLBACK` of an early `close()`, counts
too: past the bound the attempt ends `FAILED` with `PIE-R3004` in phase
`transaction` and sends neither. An early `close()` does not raise it;
`outcome.primary` reports it. Only `outcome.end == "COMPLETE"` means every row
was delivered.

On the PostgreSQL and MySQL routes one batch holds at most 64 Arrow fields,
and a collected field counts once for itself and once for each of its child
fields; `duckdb_arrow` does not make this check. `execute()`, `save`,
`save_recoverable` and `relay_live` refuse a query whose result needs more
with `PIE-R1004` (`detail` `result_width_limit_exceeded`) while they prepare it,
before any
workspace access or connection; `compile_query`, `export_bundle` and
`load_bundle` still accept it.

The caller owns a returned batch independently of its handle and attempt. An
import through PyArrow shares the batch's buffers, but each export copies a
column that carries a validity bitmap without a null in it, as a
`duckdb_arrow` batch does for every column that has no null. The imported data
remains valid after the `ResultBatch` or its handle closes. Exporting a closed
`ResultBatch` is refused (`PIE-R4002`). Pietto has no call that materializes a
whole result in one object.

The PostgreSQL rows route receives its native result into libpq at the first
`next()`, before Pietto checks or counts a batch. Thus `max_rows` and
`max_bytes` bound delivery, not the native result already received. The
PostgreSQL witness observes four native rows when it delivers one row from the
documented query ordered by `id` with `max_rows=1`, and one native row when the
same ordered query has `limit 1`. Bound the query with `limit` first, then use
the delivery limits.
PyArrow's allocator may retain freed memory, and its import reads its documented
`ARROW_*` resource inputs.

`consume_query.py` sits next to `run_query.py`. Run it in the same way, with the
password on standard input:

```python
import sys

import pyarrow as pa

from pietto.execution import (
    AttemptFailed,
    ExecutionLimits,
    PostgresAccess,
    PostgresDeploymentPremise,
    compile_query,
    execute,
)

query = compile_query(
    "demo-exec",
    module="main.pietto",
    kind="table",
    name="active_items",
    dialect="postgres",
    emission_contract="contract.json",
)
access = PostgresAccess(
    host=sys.argv[1],
    port=int(sys.argv[2]),
    database=sys.argv[3],
    user=sys.argv[4],
    password=sys.stdin.readline().rstrip("\n"),
    sslmode=sys.argv[5] if len(sys.argv) > 5 else "require",
    ca_file=sys.argv[6] if len(sys.argv) > 6 else None,
)
premise = PostgresDeploymentPremise(schemas=("fixture", "pg_catalog"))


def read_table(limits):
    batches = []
    with execute(
        query, route="postgres_rows", access=access, premise=premise, limits=limits
    ) as result:
        schema = pa.schema(result)
        for batch in result:
            with batch:
                batches.append(pa.record_batch(batch))
    return pa.Table.from_batches(batches, schema=schema), result.outcome


table, outcome = read_table(
    ExecutionLimits(batch_rows=2, max_rows=100, max_bytes=1024 * 1024)
)
print(table.schema)
print(outcome.end, table.num_rows, sorted(table.column("id").to_pylist()))
try:
    read_table(ExecutionLimits(batch_rows=2, max_rows=3))
except AttemptFailed as error:
    print(error.code, error.outcome.end, error.outcome.rows)
```

```text
id: int64 not null
label: string not null
COMPLETE 4 [2, 2, 3, 5]
PIE-R3004 FAILED 2
```

## DuckDB Arrow route

`duckdb_arrow` runs one read-only project query in process on DuckDB `2.0.1`.
The query can use Arrow tables supplied by your program or typed VALUES
with no physical inputs.
The [DuckDB Arrow route](spec/duckdb-arrow-route-v1.md) states every rule; in
short:

- **Install.** `pip install "pietto[execute-duckdb]"` adds
  `pyarrow==26.0.1`. The DuckDB `2.0.1` engine is built into the wheel, so
  an installed `duckdb` package of any release is neither checked nor
  imported (`0.2.3` adds `duckdb==2.0.1` and refuses another installed one,
  `2.0.0` from `0.2.2` included, with `PIE-R2002`). An emission contract whose
  target names `2.0.0` rather than `2.0.1` is BLOCKED with `PIE-B1003`.
- **Query.** Read `duckdb.arrow("key")` sources or use typed VALUES. Fields can
  be `Int`, `Text`, `Bool`, finite `Float`, `Date`, `Timestamp`, `Decimal(p, s)`
  with at most 38 digits, `UUID`, `Bytes` or `Json`. Supply UUIDs as
  `pa.binary(16)` in network order. Results use `pa.uuid()`. Supply binary data as Arrow
  binary and JSON text as Arrow UTF-8. JSON preserves the supplied text,
  including the difference between a JSON `null` and SQL NULL.
  Join sources by equality with `inner`, `left`, `right` or `full join`,
  use `cross join`, or match a time with a backward ASOF JOIN.
  Decimal keys of an ASOF JOIN must have the same precision and scale.
  Filter, project,
  select distinct rows, group, order and limit the result under the
  [admission rules](spec/duckdb-arrow-route-v1.md#admission).
  `count_distinct` skips rows with any NULL argument.
  `sum` and `avg` take direct `Int` and `Float` fields. The
  [staged forms](spec/duckdb-arrow-route-v1.md#multiple-stages) also
  accept checked integer expressions such as `sum(amount + id)`. An
  intermediate overflow fails execution. A `sum` of a
  `Decimal(p, s)` field requires one source read and no joins and returns
  nullable `decimal128(38, s)`. For the available computations see
  [scalar expressions](spec/duckdb-arrow-route-v1.md#scalar-expressions)
  and [arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic).
  Compile with `--dialect duckdb` and `--literal-policy preserve`. Without
  `order by` a result is a bag; with it,
  rows that tie have no promised order. `0.2.0` and `0.2.1` take only a
  direct projection with at most one comparison of an `Int` field with one
  `Int` parameter.
- **Input.** `access=DuckDBArrowInput(name, table)`, whose `name` is the
  source's key, or a tuple of them, one for each key that the query reads,
  matched by name (a repeated, missing or extra name is `PIE-R1002`
  `source_schema_mismatch`), and `premise=None`. `DuckDBArrowInput` does no I/O
  and cannot be copied or pickled. `isolation` is `"stable"`. For a
  verified query without tables use `access=()`. PyArrow is still required.
- **Capture.** `execute()` copies the selected columns before it returns, so
  a later change of your buffers does not reach the query. It refuses, in
  this order, a table of more than 1,048,576 rows
  (`capture_limit_exceeded`), a column or type that does not fit the
  compiled source (`source_schema_mismatch`), selected columns of more than
  256 MiB of PyArrow `nbytes` together over all inputs
  (`capture_limit_exceeded`), a null, NaN, infinity, invalid UTF-8 or
  out-of-domain value (`source_null_found` for a null in a field without
  `| None`,
  else `source_value_out_of_range`) and, when the query aggregates
  JOIN rows, an input that breaks a `unique(...)` key its shape declares
  (`source_key_duplicate`), all `PIE-R1002`; a table field that the source
  does not read does not count. `0.2.0` and `0.2.1` refuse more than 65,536
  rows or 16 MiB of the whole table, before the schema.
- **Session.** Each attempt opens its own `:memory:` database, turns off
  extension install and load, external access, caller-frame scans and
  temporary spill, sets one engine thread and a 1 GiB memory limit, locks
  the configuration and reads every value back, `default_collation` as the
  empty string included (`PIE-R2006`), runs the compiled statement once,
  reads its result one batch at a time, so a result beyond `max_rows` or
  `max_bytes` stops at its first batch beyond them, and closes.
- **Failures.** DuckDB errors become `AttemptFailed` with the existing codes
  (`PIE-R3003`, also for an `Int` sum outside signed 64 bits, a Decimal
  sum that overflows during accumulation or in the final result, or a
  statement beyond the memory limit, `PIE-R3009` for a cancellation, `PIE-R3001` for the
  deadline) and no DuckDB message. A non-finite `Float` result of `+`, `-`,
  `*`, `/` or a guarded aggregate fails with `PIE-R3003` and the detail
  `float_overflow`. A product of two non-zero values, or a quotient of
  a non-zero value, that rounds to 0 fails with `float_underflow`, and
  a `/` by zero with `float_division_by_zero`. An `Int` `/` or `%` by zero
  fails with `int_division_by_zero`, an `add_months` outside
  1000-01-01 to 9999-12-31 with `date_out_of_range`
  ([the filters that prevent it](language.md#dates-out-of-range)), and a
  computed `Decimal` that is wider than its type with `decimal_overflow`. The
  failure's text is that of any `PIE-R3003`, and the hint for an underflow, to
  compute with `Int` or scale the values, is in the
  [route's arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic). A result
  that does not match the compiled one is
  `PIE-R3005`.
- **Elsewhere.** `export_bundle` refuses a DuckDB query (`PIE-R1004`), and
  `save`, `save_recoverable`, `recover`, `relay_live` and the job store do
  not take the route (`PIE-R1003`).

## SQLite file route

`sqlite_file` runs one read-only project query over
one SQLite file that your program names, in process, through the SQLite
that the wheel carries, the measured `3.53.1` build. The file's content
is treated as untrusted. [SQLite project mode](spec/sqlite-project-v1.md#execution)
states every rule; in short:

- **Install.** `pip install "pietto[arrow]"` adds `pyarrow==26.0.1`; the
  route needs no database driver. It runs only on Linux x86-64, whose
  wheel carries the measured build: elsewhere, and with any other SQLite
  build, `execute()` refuses (`PIE-R2002` `engine_build_mismatch`) before any
  file opens.
- **Query.** Use typed VALUES, one `sqlite.table("name")` source or INNER,
  LEFT, RIGHT, FULL or CROSS JOINs of such sources, with `any(...)` over
  such sources, in the forms of
  [admission](spec/sqlite-project-v1.md#admission), compiled with
  `--dialect sqlite`. `compile_query(dialect="sqlite")` compiles it.
- **Input.** `access=SQLiteFileInput(path)` and `premise=None`;
  `SQLiteFileInput` does no I/O and cannot be copied or pickled.
  `isolation` is `"stable"`. A `Text` parameter cannot hold NUL. A
  table-free query still requires a checked file. Store dates and
  timestamps as [canonical text](spec/sqlite-project-v1.md#civil-dates-and-timestamps)
  and UUIDs as 16-byte BLOBs in network order. UUID results use `pa.uuid()`.
- **The file.** A non-empty regular file of at most 128 MiB with its `-wal`
  file, whose `-wal`, `-journal` and `-shm` files, where present, are
  regular files, the `-shm` file with no other link, opened read-only
  through its percent-encoded `file:` URI with `mode=ro`, in defensive
  mode, with trusted schema, extensions and memory mapping off,
  `query_only` on and an authorizer that allows only the reads, functions
  and checks the attempt needs.
- **The source.** Before running the statement, the reader verifies UTF-8
  encoding and checks each source in the same read transaction. Each source
  must be a `STRICT` table of `main` with the contract's name and column types,
  no generated column and no expression or partial index. The table must
  pass `PRAGMA integrity_check` and contain at most 1,048,576 rows.
  Every row must satisfy its declared domains, including rows that a filter
  would discard. NULL requires a nullable field. An `Int` must fit its
  `int_range`, a `Bool` must be 0 or 1 and a `Float` must be finite.
  `Bytes` requires a BLOB and `UUID` a BLOB of exactly 16 bytes. `Text`
  requires valid UTF-8 without NUL and within `max_characters`.
  `Date` and `Timestamp` require valid civil values in the canonical formats
  above. A statement that joins sources and aggregates then checks each
  `unique(...)` key that the verified plan keeps for each
  source (the smallest declaration that supports it) with one bounded
  scan, comparing as Pietto's `==` does (`Text` by its bytes, `-0.0` equal
  to `0.0`): a duplicate key would make a JOIN repeat rows that an
  aggregate then counts twice. Without a JOIN, the reader checks the FROM
  table's keys used to prove a [sum bound or a unique order](spec/sqlite-project-v1.md#aggregate-inputs-and-integer-sums).
  A table that an `any(...)` reads is a source the statement reads, checked
  as each one is.
  A failed check is `PIE-R2007` (`source_null_found` for a NULL in a field
  without `| None`, `source_value_out_of_range` for another value outside its
  domain, `source_key_duplicate` for a duplicate key) or, for the limits,
  `PIE-R3004`; a missing or irregular file is `PIE-R2004`.
- **Failures.** An error that SQLite raises is `PIE-R2004` before the first
  read and `PIE-R3003` after it, with the detail `engine_call_failed:<n>` of
  its extended result code, or `int_overflow` for a `sum` past
  signed 64 bits, or for a [checked `Float`
  result](spec/sqlite-project-v1.md#checked-float-results) `float_overflow`,
  `float_underflow` or `float_division_by_zero`, and no SQLite message. A
  result value that does not fit
  its compiled column is `PIE-R3005` `result_value_mismatch`, in the phase
  `result`, or `query` for a statement that joins sources, which checks
  each row as it reads it. A deadline or `cancel()` interrupts
  the running statement (`PIE-R3001`, `PIE-R3009`); a lock that your writer
  holds until the deadline ends the attempt there (`PIE-R3001`), and while
  the attempt waits for that lock `cancel()` takes effect only at the
  deadline (`PIE-R3009`).
- **Effects.** The whole result is read, the transaction committed and the
  file closed before the first batch; a statement that joins sources reads
  its result only up to the first batch that crosses `max_rows`,
  `max_bytes` or `batch_bytes`, which delivery then refuses (`PIE-R3004`),
  so an error that a later row would raise may not be seen. Until then the
  attempt holds SQLite's read lock: in rollback-journal mode your writers
  fail with `database is locked` meanwhile. On a WAL file SQLite writes the
  `-shm` file on every read: it creates missing `-wal` and `-shm` files and
  leaves them, and rebuilds an existing `-shm` file in place when no other
  connection has the file open; in a directory that cannot be written, a
  WAL file whose `-wal` and `-shm` files are missing cannot be read
  (`PIE-R2004`). When a sort, a grouping or `count_distinct` outgrows its
  memory, SQLite writes temporary files to its temporary directory, each
  deleted as it is opened. Pietto writes nothing else.
- **One SQLite per file in a process.** Pietto runs SQLite through its own
  copy, linked into its extension, not through the standard library's
  `sqlite3`. SQLite on Linux and macOS locks a database with POSIX advisory
  locks, which belong to the whole process: two copies of SQLite that open
  one file in one process do not see each other's locks, and closing the
  file in either drops the locks of both, which can corrupt the database.
  Before it opens a `sqlite_file` input, a workspace's `store.sqlite` or a
  reference sink's `sink.sqlite`, Pietto reads `/proc/self/fd` and refuses
  when another descriptor of the process has that file open (`PIE-R2004`
  `file_open_conflict` on `sqlite_file`, `PIE-R1009`
  `workspace_open_conflict` or `sink_open_conflict` for a workspace or sink);
  it refuses any such descriptor, not only another SQLite's, since closing any
  of them drops the locks just the same. It cannot see a file that your
  code, or another library, opens while a Pietto call has it open (from
  another thread, say), nor a second open while another Pietto call of the
  process holds the file, and where `/proc/self/fd` cannot be read (a
  sandbox without `/proc`) it opens the file without the check. So do not
  open these files with `sqlite3`, or any other SQLite library, in a
  process that runs Pietto calls on them: use another process, whose locks
  both copies see. Windows locks belong to the handle that takes them, so
  the hazard does not arise there; today Pietto opens these files on Linux
  x86-64 only.
- **Elsewhere.** `export_bundle` refuses a SQLite query (`PIE-R1004`), and
  `save`, `save_recoverable`, `recover`, `relay_live` and the job store do
  not take the route (`PIE-R1003`).

## Connection and trust requirements

### MySQL rows

`mysql_rows` accepts only a query compiled for MySQL 8.4.13 and an explicit
`MySQLAccess` plus `MySQLDeploymentPremise`. It has no fallback to a PostgreSQL
route, cursor API or whole-result materializer.

- **One verified TCP connection profile.** `host` is one hostname or IP address;
  `/...`, `@...` and comma-separated forms are refused before the connector is
  imported. The caller supplies `ca_file`; certificate and hostname verification
  are always enabled, including loopback.
- **Explicit context and premise.** `account` and `roles` are not inferred from
  `user`. Each attempt observes its own data and control sessions, requalifies
  its compiled sources, and treats the schemas declaration as an explicit managed
  deployment premise, not a grant or proof of compliance. They are exactly what
  `CURRENT_USER()` and `CURRENT_ROLE()` return in the session, such as
  `reader@%` and `NONE`, or a default role as MySQL quotes it; another value
  fails the attempt as it opens with `PIE-R3999` `session_account_mismatch`.
- **SQL mode and tables.** The session's `sql_mode` must be exactly
  `ONLY_FULL_GROUP_BY,STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION`, and
  `sql_quote_show_create` must be on. Pietto does not set them, and MySQL's
  default `sql_mode` is another one, so start the server with
  `--sql-mode=ONLY_FULL_GROUP_BY,STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION`;
  otherwise every attempt fails as it opens with `PIE-R3999`
  `session_context_mismatch`. Every table that the query or its views read must
  exist (`PIE-R3999` `source_catalog_missing`) and use InnoDB (`PIE-R3999`
  `source_engine_not_admitted`).
- **Optimizer switches.** The route admits a session with any
  `optimizer_switch`. Each statement that reads your rows, a guard or key check
  too, pins the two switches that a right answer depends on, and one with an
  INTERSECT or EXCEPT turns `hash_set_operations` off, because with it on the
  statement can fail with error 1037 or lose its connection. One that MySQL may
  plan again for each row turns `index_merge_intersection` off, because with it on
  the statement can return wrong rows. The SQL that `emit-sql` writes for you to run
  elsewhere sets the same switches, except as the body of a view
  ([MySQL's optimizer switches](language.md#mysqls-optimizer-switches)). With
  `subquery_to_derived=on`, which is not MySQL's default, MySQL refuses some
  statements with its error 3973, and the attempt fails with `PIE-R3003`.
- **Internal temporary tables.** An attempt whose session has
  `internal_tmp_mem_storage_engine` set to `MEMORY` fails as it opens, before
  any source is read, with `PIE-R3999` and the detail `session_context_mismatch`:
  with `MEMORY` tables MySQL 8.4.12 lost rows of a FULL JOIN over a relation
  that it stores, 8.4.12 and 8.4.13 can fail with error 1062 where a DISTINCT
  or GROUP BY meets both zeros of a `Float`, and no hint sets this variable for
  an account without `SESSION_VARIABLES_ADMIN` or `SYSTEM_VARIABLES_ADMIN`. On
  8.4.12 the default `TempTable` tables lose such rows too once a table leaves
  memory, as it does when it outgrows `tmp_table_size` or with `big_tables` on,
  so a statement that Pietto compiles takes each of several reads of such a relation
  from a SELECT of all its rows
  ([MySQL relations that a statement reads twice](language.md#mysql-relations-that-a-statement-reads-twice)).
- **Views and tables as sources.** Each attempt reads `SHOW CREATE VIEW` for
  every source that is a view and every view that such a view reads, and
  admits the view only when MySQL reports `character_set_client` `utf8mb4` and
  `collation_connection` `utf8mb4_0900_bin` for it. MySQL keeps these values
  from the session that ran `CREATE VIEW`, not from the server's or the
  schema's defaults: the `mysql` client started with
  `--default-character-set=utf8mb4` creates views under `utf8mb4_0900_ai_ci`
  even on a server started with `--collation-server=utf8mb4_0900_bin`. Create
  or replace such a view after `SET NAMES utf8mb4 COLLATE utf8mb4_0900_bin`. A
  table among the sources, or read by such a view, must not have a `VIRTUAL`
  generated column; a `STORED` one is admitted. Each column of such a view
  must be a column of what the view reads, a bare literal or an operation that
  is NULL when such a column is: MySQL merges the view into the query and may
  compute another column, such as `CAST(1 AS SIGNED)` or `(m IS NULL)`, for a
  row that an outer JOIN adds without a partner, which Pietto's SQL cannot see
  ([why](language.md#mysql-project-values-behind-an-outer-join)). Such a
  refusal fails the attempt as it opens: entering the handle that `execute()`
  returns raises `PIE-R2007` with the refusal's word as the detail, such as
  `view_lexical_context_mismatch` for a view's recorded values,
  `source_generated_column_not_admitted` for a `VIRTUAL` generated column or
  `view_computed_column_not_admitted` for such a computed column, and `save`
  and `save_recoverable` end with `terminal` `FAILED`. Reading
  `SHOW CREATE VIEW` needs MySQL's `SHOW VIEW` privilege on each such view as
  well as `SELECT`: with `SELECT` alone, MySQL refuses it (error `1142`) and
  the attempt fails as it opens with `PIE-R3003` and SQLSTATE `42000`. Pietto
  reads these definitions within fixed bounds that no option changes. Sources
  beyond one of the following fail the attempt the same way with `PIE-R3004`
  and the bound's word as the detail: more than 128 tables and views among the
  sources and the objects that their views read (`view_object_limit_exceeded`),
  more than 262,144 bytes of their `SHOW CREATE` text
  (`view_definition_limit_exceeded`), a view text of more than 32,768 tokens
  (`view_token_limit_exceeded`), more than 1,024 relation references in one
  view
  or in all of them (`view_edge_limit_exceeded`), a view's syntax tree beyond
  the
  reader's depth or size bound (`view_resource_limit_exceeded`), and invocation
  paths through the views beyond its depth or count bound
  (`view_security_limit_exceeded`). Two other bounds of depth are reported with
  words that also name another refusal, and take that word's code: parentheses
  or expressions in a view's text nested deeper than the reader parses, such
  as more than 48 nested parentheses, are `PIE-R2007` with
  `view_nesting_limit_exceeded`, the word of an unbalanced parenthesis, and a
  table or view that the reader reaches more than 48 levels below a source is
  `PIE-R3999` with `view_cycle_found`, the word of a cycle among
  views. The reader takes the query's sources in contract order, then the
  registry relation of each R2 source input in the same order. It reads each
  view once, on the first path that reaches it, following each view's
  references in the order of its text, and does not read below that view again
  on a later path. A table or view that only such a later path puts more than
  48 levels below a source, under a view that the reader has already read on a
  shorter path, is bounded only as part of that invocation path, `PIE-R3004`
  with `view_security_limit_exceeded`.
- **Selected dependency and ambient inputs.** Only `pyarrow==26.0.1` is
  accepted: the MySQL client is built into the wheel, so no
  `mysql-connector-python` is checked or imported (`0.2.3` accepted only
  `mysql-connector-python==26.10.0` and its own `mysql.connector.connection`
  file). A missing selected dependency is
  `PIE-R2001`; a wrong, shadowed or unloadable selected file is `PIE-R2002`.
  `SSLKEYLOGFILE`, `OPENSSL_CONF` and `OPENSSL_MODULES` are refused before the
  private MySQL module imports `ssl`; their values are never read. Earlier
  process imports remain outside that boundary.
- **Connection metadata.** Pietto disables Connector/Python default connection
  attributes and OpenTelemetry context propagation on both data and control
  connections. The prepared binary row protocol and its EOF remain the native
  completion evidence; statement close-send is not a server acknowledgement.

### PostgreSQL ADBC rows

`postgres_adbc` reuses `PostgresAccess` and `PostgresDeploymentPremise`, but
selects exactly `adbc-driver-postgresql==1.13.0` and `pyarrow==26.0.1`; the
ADBC driver manager is built into the wheel, so no `adbc-driver-manager` is
checked or imported (`0.2.3` also selects `adbc-driver-manager==1.13.0`). It
uses the same bound
query, `ResultHandle`, `ResultBatch`, schema protocol and `Outcome` as the
other rows routes; it exposes no ADBC connection, reader, URI, driver path or
fallback to `postgres_rows`. Its private bridge creates the route-bound ADBC
premise from the binding's exact ordered sources on every call.

The route refuses `PG*`, `SSLKEYLOGFILE`, `OPENSSL_CONF` and `OPENSSL_MODULES`
before importing its native owner. It uses the documented PostgreSQL TCP SCRAM
profile, including `require_auth=scram-sha-256`, and the same TLS profiles,
`require` and `verify-full` against `ca_file`; an ADBC service witness is the
acceptance evidence for a successful SCRAM exchange and pre-response rejection
of non-SCRAM methods. The selected Linux driver library is checked as adjacent
to the pinned driver package, which is found but never imported; Pietto makes
no broader transitive-libpq or
platform claim.

### PostgreSQL rows

Pietto uses only what you pass: no environment variable, service file, password
file or certificate supplies a connection setting.

- **TCP only.** `host` is one host name or IP address. A Unix-socket directory
  (`/...`), an abstract socket (`@...`) or a host list (a comma) is refused with
  `PIE-R1002` before any connection. Host names are resolved by the system
  resolver configuration.
- **SCRAM-SHA-256 only.** A server that asks for trust, peer, `password`, `md5`,
  GSSAPI or SSPI authentication is refused before the password is sent
  (`PIE-R2004`). With TLS, Pietto requires channel binding
  (SCRAM-SHA-256-PLUS), which ties the login to the TLS connection.
- **TLS encrypts; `ca_file` also verifies the server.** `sslmode="require"`,
  the default and the only mode for other hosts, encrypts the connection.
  Without `ca_file` it does not check the server's certificate: Pietto names no
  CA, revocation list, client certificate or key, so libpq reads none of them,
  including those in `~/.postgresql`. Channel binding means that an attacker
  who terminates this unverified TLS cannot relay your login to the real
  server, and SCRAM fails if the other side does not know the role's password
  verifier. Such an attacker still sees one SCRAM exchange and can try to guess
  a weak password offline, so give the role a long random password, or pass
  `ca_file`. `sslmode="disable"` is accepted only for `127.0.0.1` and `::1`.
- **Verifying the server with `ca_file`.** With `ca_file`, libpq connects with
  `sslmode=verify-full` and that file as its only root: the server's
  certificate must chain to a CA in the file and name `host`. libpq matches
  `host` against the certificate's subject alternative names of its kind, IP
  addresses when `host` is an address and DNS names otherwise, and against the
  common name only when the certificate has no subject alternative name of
  that kind. If either check fails, the attempt fails with `PIE-R2004` during
  or right after the TLS handshake, before the startup message, so neither the
  user name nor the password leaves the client; a missing or unreadable file
  fails the same way. libpq reads the file each time it opens a connection, and a
  relative path is relative to the working directory. Pietto reads no default
  or system CA: `ca_file="system"` (libpq's name for the system's trusted
  roots), an empty `ca_file` and a `ca_file` with `sslmode="disable"` are
  refused with `PIE-R1002` before any connection. Channel binding stays on,
  and Pietto still names no revocation list, client certificate or key.
- **Refused environment.** With any `PG*` variable, `SSLKEYLOGFILE`,
  `OPENSSL_CONF` or `OPENSSL_MODULES` set, opening an attempt is refused with
  `PIE-R2003` before the driver is loaded. Pietto checks the names in
  `os.environ` only and never reads their values; a variable that C code or
  `os.putenv()` sets after startup is not in `os.environ` and is not seen.
  Reading any name of `pietto.execution` but its seven access, input,
  premise and limit classes, such as `compile_query`, `load_bundle` or
  `execute`, imports `hashlib`, so CPython's OpenSSL has already read
  `OPENSSL_CONF` or the system `openssl.cnf` (and may have loaded the
  modules it names) before any refusal; the refusal keeps libpq's OpenSSL
  from connecting under them. PyArrow reads `OPENSSL_CONF` and creates the
  `SSLKEYLOGFILE` file when it is imported, so a program that imports PyArrow
  earlier has done so before Pietto can refuse the variables. `postgres_rows`
  connects with the client built into the wheel: it imports no psycopg, so
  `PSYCOPG_IMPL`, `PSYCOPG_WAIT_FUNC` and an installed or shadowing psycopg,
  psycopg-binary or `psycopg_c` change nothing (`0.2.3` refused
  `PSYCOPG_IMPL` other than `binary` and a findable `psycopg_c` with
  `PIE-R2002`).
- **Pinned driver and Arrow files.** A route's imported driver must be files
  recorded by its pinned distribution; a shadowing copy on `PYTHONPATH` or in
  the working directory is refused with `PIE-R2002` before it receives any
  connection value. This stops accidental shadowing, not a deliberately
  constructed environment, which can run arbitrary code anyway. Run scripts
  with `python -I` to keep the working directory and `PYTHONPATH` out of the
  import path. PyArrow must be the installed
  `pyarrow 26.0.1` distribution's own files: a missing package is `PIE-R2001`,
  and another release or a shadowing copy is `PIE-R2002`, before connecting.
- **Code identity.** Each compile, bundle load and attempt identifies the
  installed Pietto code from the installed files and the `RECORD` of the
  `pietto` distribution that owns the extension at that moment; restart a
  running process after they change (see [Repeated calls and
  invalidation](#repeated-calls-and-invalidation)). Run scripts with
  `python -I`, so that no `*.dist-info` in the working directory joins the
  path on which the identity is read: a second `pietto` `*.dist-info`
  there whose `RECORD` also lists the extension makes the identity that of
  the installed files instead of the build's, and `load_bundle` refuses the
  bundles exported before with `PIE-R1005`.

### JIT of PostgreSQL

PostgreSQL compiles the expressions of a statement whose cost it estimates as high
(its setting `jit`, on by default), and obeys neither a timeout nor a cancel while it
does. `postgres_rows` and `postgres_adbc` turn `jit` off for

- a statement of more than 1,350 nodes: the query, in `execute` as in `save`, and a
  separate statement that proves a JOIN's or a key's premise first;
- each page of `save_recoverable` and `recover`, whatever its size.

The nodes are those of [the limit of a statement](language.md#statements-too-large-for-the-server),
but of all its expressions and not of the largest. PostgreSQL also compiles what no
expression shows, so these count as nodes too:

- each subquery and window function, and each relation that stays apart from its reader,
  as 40;
- each JOIN as 20;
- each column of a `select distinct` and each key of a `group by`, as 13;
- each window, as one for each column of its relation, which it hands on;
- each JOIN, and each `any` and `in` of a filter, as half a node for each column of a table
  that the query reads through it.

For these they send `SELECT pg_catalog.set_config('jit','off',true)` in the attempt's
read-only transaction right before the statement and read the value back. If it is not
`off`, the statement is not sent and the attempt fails with `session_context_mismatch`
(`PIE-R2006` on `postgres_rows`, `PIE-R3999` on `postgres_adbc`). The setting ends with
the transaction, so it also holds for what the attempt runs after that statement. Any
other statement, a [check of a declared key](#declared-key-verification) among them, runs
with the setting of the server, the database and the account. Pietto never turns `jit`
on, so it stays off where an administrator turned it off.

A scan of many rows above the limit loses what JIT saved it. On PostgreSQL 18.7, over
40,000,000 rows, eight sums of conditionals with 1,544 nodes took 12.2 s without JIT and
5.0 s with it, so such a query can now reach the 10 second limit of a statement. Split
it into queries of fewer nodes.

The count does not bound how long PostgreSQL compiles a statement of up to 1,350 nodes. These
kept JIT and compiled for more than 2 s:

- A filter of 20 terms, 188 nodes in all, over a table of 120 partitions. PostgreSQL compiles
  the expressions again for each partition, which the SQL does not show. On PostgreSQL 18.6 it
  held a call with `seconds=2.0` for 11 s, and with the default limits it failed after 11 s.
  Without JIT the query took at most 1.6 s.
- `union distinct`, `intersect` and `except` over many columns: on PostgreSQL 18.7 a union of
  100 Decimal columns took 2.4 s and one of 300 took 7 s.
- Many aggregates in one query: 250 to 400 sums or minimums took 2 to 3 s.

If you send such queries, turn JIT off for the account of the route:
`ALTER ROLE reader SET jit = off`.

### Setting up the server

For `sslmode="require"` the server needs TLS: `ssl = on` and a certificate and
key in `postgresql.conf` (`ssl_cert_file`, `ssl_key_file`). For clients that
pass `ca_file`, issue the certificate from a CA in that file and list the
`host` they use in its subject alternative name: `DNS:db.example.com`, or
`IP:192.0.2.10` for an address. Certificate signatures with ECDSA P-521,
ECDSA with SHA-512 or ML-DSA, and handshake signatures with ECDSA P-521 or
ML-DSA, now verify, as the client runs on AWS-LC. Channel binding still needs a
certificate signed with a digest-based algorithm such as RSA or ECDSA and a
direct connection to PostgreSQL: with a certificate signed with Ed25519, Ed448
or ML-DSA, or through a TLS-terminating proxy or pooler that does not offer
SCRAM-SHA-256-PLUS, every connection fails with `PIE-R2004`. Then, connected
as a superuser with `psql`, create a login role without a password and let it
read the source relations:

```sql
CREATE ROLE pietto_reader LOGIN;
GRANT CONNECT ON DATABASE app TO pietto_reader;
GRANT USAGE ON SCHEMA fixture TO pietto_reader;
GRANT SELECT ON fixture.items TO pietto_reader;
```

Set its password in the same `psql` session. `\password` asks for it twice and
sends the server only a SCRAM-SHA-256 verifier computed by `psql`, so the
password itself never reaches the server log or your shell history, as it would
with `CREATE ROLE ... PASSWORD '...'` (`password_encryption` is
`scram-sha-256` by default; its `SET` makes sure of it). Treat the verifier as a
secret too: whoever holds it can pose as the server to a client that does not
verify the server's certificate. The first two `SET` commands keep this
superuser session from logging the statement that carries it:

```psql
SET log_statement = 'none';
SET log_min_error_statement = 'panic';
SET password_encryption = 'scram-sha-256';
\password pietto_reader
```

Allow the role in `pg_hba.conf`. The server uses the first line whose
connection type, database, role and client address match and ignores the
rest, so put these lines above every other line that could match the same
connection; a fresh `initdb` cluster, for example, starts with `trust` lines
for `127.0.0.1/32` and `::1/128`, and some distributions use `ident` or `peer`.
A `hostssl` line accepts only TLS connections. Keep `host` lines, which also
accept unencrypted connections, for the `sslmode="disable"` case from the same
machine, with one line for IPv4 and one for IPv6 loopback (they also match TLS
connections from there, which still use SCRAM with channel binding):

```conf
# TYPE   DATABASE  USER           ADDRESS        METHOD
hostssl  app       pietto_reader  192.0.2.0/24   scram-sha-256
host     app       pietto_reader  127.0.0.1/32   scram-sha-256
host     app       pietto_reader  ::1/128        scram-sha-256
```

Replace `app` with your database and `192.0.2.0/24` with your clients'
addresses, leave out the `host` lines if you do not use `sslmode="disable"`, and
reload the configuration (`SELECT pg_reload_conf();`). A failed connection or
authentication is `PIE-R2004`.

## Effects

The following table describes direct execution. The saved-result calls have
their separate workspace, lock and retention effects in
[Effects and resource end](#effects-and-resource-end); they are not covered by
the no-state statement below.

| Call | Database and network | Reads | Threads | Imports |
| --- | --- | --- | --- | --- |
| `import pietto.execution` | none | whether `OPENSSL_ia32cap` or `OPENSSL_armcap` is in `os.environ`, before the extension loads (see below); Python modules; reading any name but `PostgresAccess`, `MySQLAccess`, `DuckDBArrowInput`, `SQLiteFileInput`, `PostgresDeploymentPremise`, `MySQLDeploymentPremise` and `ExecutionLimits` first imports its owner and `hashlib`, which lets CPython's OpenSSL read `OPENSSL_CONF` or the system `openssl.cnf` | none | no driver, no PyArrow, no saved-result job module (reading a saved-result name such as `save` or `create_workspace` first imports its owner) |
| `compile_query(...)` | none; no schema is read | `pietto.toml`, the selected sources and the contract under the project root; the installed Pietto files and the `pietto` distribution's `RECORD` | none | none |
| attributes, `repr()` of the value objects, `CompiledQuery`, `QueryBundle` and an unopened handle | none | none | none | none |
| `export_bundle(...)` | none | none; the bytes are encoded and compiled in memory | none | none |
| `load_bundle(...)` | none | the installed Pietto files and the `RECORD` of the `pietto` distribution, for the code identity; no project file, nothing looked up next to the bytes and no environment variable | none | none |
| `execute(...)`, with or without `values` | none | the installed code and its `RECORD` again, to bind afresh | none | none |
| `pa.schema(result)` | none | the `METADATA` and `RECORD` of pyarrow | none | PyArrow 26.0.1 if it was not already imported |
| entering, or the first `next()` | one TCP connection: TLS with channel binding unless `disable`, verified against `ca_file` when you give one, SCRAM-SHA-256; `BEGIN ... READ ONLY`; a settings read; catalog reads that qualify the sources, between two reads of the session context | environment variable names and the value of `PSYCOPG_IMPL`; with it unset, whether a `psycopg_c` module is loaded or can be found on the import path (it is not imported); the `METADATA` and `RECORD` of psycopg, psycopg-binary and pyarrow; the type of `/dev/null`; with `ca_file`, that file (libpq reads it) | one non-daemon `pietto-deadline-<attempt>` timer | psycopg 3.3.9 and PyArrow 26.0.1 |
| the first `next()` | a read of the session context, the statement timeout (`set_config`), then one prepared statement of at most 10 s; the whole result is read into client memory | none | as above | none |
| each later `next()` | a read of the session context before the batch is returned | none | as above | none |
| the end of the result, or `close()` | a read of the session context, then `COMMIT` at the end, `ROLLBACK` before it; the connection closes | none | the timer is joined (at most 3 s) | none |

Direct compilation, bundle and `execute()` calls write no file and keep no
state between calls. Saved-result calls write only their caller-named local
workspace or reference-sink roots. `help()` runs pydoc, which reads `HOME` and
other variables itself.

The first import of any `pietto` module, and so every `pietto` command, fails
with `ImportError`, before the extension loads, while `OPENSSL_ia32cap` or
`OPENSSL_armcap` is set, even to an empty value, on every platform; unset both
to use Pietto. When the extension loads, AWS-LC, its TLS library, reads
`OPENSSL_ia32cap` on x86-64 and `OPENSSL_armcap` on ARM64 as an override of
the CPU capabilities it detects: it stops the process with `abort()` when the
value asks for a capability that the CPU lacks, or is empty, and any other
value changes which of its code runs. The check reads only the names in
`os.environ`, so a variable that C code or `os.putenv()` sets after startup
is not seen.

### Dropped handles

Garbage-collecting an open handle without closing it issues an
`UnclosedHandleWarning` (`PIE-R5002`) whose `outcome` has `end` `DROPPED`; a
handle that is still open at interpreter exit is reported the same way. It is a
`ResourceWarning`, which Python hides by default: run with
`-W default::ResourceWarning` or `-X dev` to see it. Pietto does no network I/O
at that point. The server session and its read-only transaction stay open until
the attempt's resources are garbage-collected after its deadline timer ran, or
until the process exits; the deadline itself only cancels a statement that is
still running. Interpreter exit waits for the deadline timer, up to
`limits.seconds`. Use `with`.

Modern query constructs still cross the same compile/execute boundary.
Shape-typed relationships are compile-time predicates over explicit row inputs;
`any(predicate for row in relation)` is a non-null Bool value whose binder stays
local. Neither form writes to a database or promises foreign-key coverage.
An iterable source used only inside ANY is not exempt from source qualification.
The selected target, deployment premise, retained physical facts and applicable
execution/recovery route must all admit the compiled query. Syntax acceptance
or a successful semantic check alone establishes none of those premises.

## Known limitations

- The PostgreSQL rows route reads the whole native result into client memory at
  the first `next()`; `max_rows` and `max_bytes` limit only what is delivered to
  you, and exceeding them refuses the whole batch (`PIE-R3004`) instead of
  truncating it. Use `limit` to bound the native result.
- On PostgreSQL and MySQL, `Timestamp` and `UUID` source fields require the
  [qualified physical mapping](language.md#timestamp-and-uuid-source-meaning).
  PostgreSQL uses `timestamp(6) without time zone` and `uuid`.
  MySQL uses `DATETIME(6)` and `BINARY(16)`.
  `compile_query` still refuses a field whose meaning it
  cannot derive, for example one declared through an alias of `Timestamp`
  (`CompileRejected` with status `BLOCKED` and `PIE-B1004`), and a contract
  that declares other storage for it (status `INPUT_REJECTED`); each attempt
  checks the actual catalog types of these columns before the query runs
  (`PIE-R2007`). There is no string, integer, binary, timezone, precision or
  implicit UUID fallback.
- On MySQL, `lag`, `lead`, `first_value`, `last_value` and `nth_value`
  over a UUID can return binary `VAR_STRING` metadata. The rows route
  accepts this description for a result traced through the window's
  value to the same UUID source, or for a direct `UUID_TO_BIN(?, 0)` result
  traced to the same header parameter. Both require a binary flag, binary
  character set and 16-byte width; the only other flags may be the group flag
  that DISTINCT adds and the part-key flag that a later join or `in` adds when
  it reads the value. A source must still be `BINARY(16)` and each
  non-NULL result must contain exactly 16 bytes. Ordering by a UUID alone
  gives no such permission.
- MySQL describes a computed column by the type of its operands, and a
  column by the type of the temporary table that holds it wherever MySQL
  materializes a step, such as DISTINCT, GROUP BY, a set, a window, a join, a
  lateral read or a derived table with LIMIT. The rows route takes the
  descriptions that MySQL 8.4.13 gives: `TINYINT`, `INT` or `BIGINT` for a
  computed `Bool`; `SMALLINT`, `INT` or `BIGINT` for a computed `Int` whose
  compiled range fits; `TEXT` or a longer text type for `Text`, and `CHAR` for
  `Text` computed from `CHAR(n)` columns; and `BLOB` for
  `Bytes` stored as `VARBINARY(n)` with `n` over 512. The Arrow type stays that of
  `pa.schema(result)`, and every value is checked against the compiled range
  or width. MySQL would compute the negation of a negative constant, such as
  `-(-7)`, in `DECIMAL`, which does not fail where the signed 64-bit operation
  overflows, so Pietto writes it as
  [`CAST(0 AS SIGNED) - x`](language.md#aggregates-and-grouping), a `BIGINT`.
- On both PostgreSQL routes a `Text` result column that reads a source column
  must have the type of its declared
  [storage](project-package.md#text-storages): a `varchar` column declared
  `pg_text` is refused with `PIE-R3005` (`result_metadata_mismatch`). The catalog
  tells a `char(n)` column, whatever the query does with it: one that is not
  declared `pg_char`, or a `pg_char` field over another type or over no column,
  is refused with `PIE-R2007` (`source_column_type_mismatch`) before the
  statement.
- A `string_agg` result of PostgreSQL has no declared width. Only the limits
  bound it: a row that needs more than `batch_bytes` fails the attempt with
  `PIE-R3004`.
- `Bytes` fields stored as PostgreSQL `bytea`, MySQL `BLOB` or `VARBINARY(n)`,
  or SQLite `BLOB` read as Arrow `binary`. Empty bytes and SQL NULL remain distinct.
  The PostgreSQL rows reader accepts both `hex` and `escape` bytea output.
  SQLite checks BLOB storage in a STRICT table. MySQL checks the
  binary character set, type flags and declared width before reading bytes.
  Each MySQL `BLOB` value must fit in 65,535 bytes and each `VARBINARY(n)`
  value in `n` bytes, also where MySQL returns it as `BLOB`.
  PostgreSQL `json` and `jsonb`, and MySQL `JSON`, read as Arrow `string`
  with the exact UTF-8 JSON text sent by the database. A database can
  reorder keys and change whitespace when storing JSON. SQL NULL becomes
  a null Arrow slot and JSON null becomes the four-character string `null`.
  Both Arrow types use 32-bit offsets. See the
  [storage contracts](project-package.md#emission-contract-values).
- A query whose single-match requirements need runtime enforcement is blocked
  when compiled (`PIE-B1006`), as with `pietto emit-sql --project`.
- Only the literals of a `bind-safe` query can take other values (see
  [Values](#values)); a `preserve` query always runs with the literal values of
  its source. Declared parameters (see [Parameters](#parameters)) take the
  types that each route admits: on PostgreSQL and MySQL `Bool`, `Int`,
  `Float`, `Text`, `Decimal`, `Date`, `Timestamp` and `UUID`.
  [DuckDB](spec/duckdb-arrow-route-v1.md#admission) and
  [SQLite](spec/sqlite-project-v1.md#admission) accept `Int`, `Text`, `Bool`,
  `Float`, `Date`, `Timestamp` and `UUID`. DuckDB also accepts
  `Decimal(p, s)` up to 38 digits. Both routes allow a UUID parameter
  in a direct projection, a NULL test or an equality or inequality test
  with a UUID field in `where` or `select`. Supply every parameter by name,
  including optional ones, which accept `None`. Queries do not pass
  parameters to each other.
- A compiled query is a snapshot of the project files `compile_query` read;
  edits take effect with the next `compile_query`, and a bundle keeps the query
  it was exported from.
- A bundle loads only while the installed code has the identity that its
  compatibility names, so every Pietto release needs a new export (or the
  environment that built it); there is no migration between versions. The
  identity is read from the installed files at each call, so restart running
  processes after the installed code changes.
  A bundle or saved-job record made under `0.2.7` or earlier is refused under
  `0.2.8` by the changed code identity: `load_bundle` refuses such a bundle's
  records with `PIE-R1005`, and every call given such a `job` but
  `inspect_job` refuses it with `PIE-R1009` and `detail`
  `job_code_mismatch`: `save` or `save_recoverable` with that `job`,
  `recover`, `retire_generation`, `open_saved_read`, `release_saved_read`,
  `publish_saved_generation` and `verified_export`. The old bytes are
  preserved; use their matching old environment. Pietto supplies no
  migration or rewrite.
  `0.1.11` changed compiled marks from `(7, 1, 7, 1)` to `(8, 1, 8, 1)`
  once, and `0.1.12`, `0.2.0`, `0.2.1`, `0.2.2`, `0.2.3`, `0.2.4`, `0.2.5`,
  `0.2.6`, `0.2.7` and `0.2.8` keep them. Keep `pietto==0.2.7` for its retained bundles and jobs; a new matching
  environment requires recompilation from source.
  Recompiling does not convert saved results or rerun a query. Reading old
  results follows their separate format, code-identity and trust contract;
  rerunning is a new database execution (see
  [upgrading](project-package.md#installing-a-release)).
- The pin and the producer of a bundle are content identities, not signatures,
  and protect the bytes only when they come from your own records. There is no
  signing, registry or revocation.
- R2 checks every page against its own reading of native SQL. Its existing
  unsupported expression domain includes conditional CASE, BETWEEN,
  literal-list IN, CAST, scalar calls other than `now()` and NOT, and R2 does
  not read the null-safe comparison of `same_value` wherever it appears (a
  SELECT item, WHERE, a `let` or a JOIN `on`, where PostgreSQL writes it with
  `COALESCE`), an ordered `first` or `last`,
  or a LIMIT or window function argument that reads a header parameter either. It
  reads the CAST that Pietto itself adds to a computed `Decimal` or to an equality
  of two exact numbers. Modern
  source spellings such as an inclusive comparison chain or `Float(value)`
  still lower to the corresponding SQL operations and do not remove this
  boundary. On PostgreSQL, `save_recoverable` and `recover` render the first
  page when they prepare a query and refuse one whose statement contains such
  a form with PIE-R1004 `refinement_sql_not_admitted`
  (`recovery_statement_time_not_admitted`
  for a query that reads `now()`) before any workspace access or connection.
  It is the last of their preparation checks, so a query that another of them
  refuses keeps that refusal, and `recover` makes it before its trust check
  (`recovery_trust_mismatch`) and only when its restated values and parameters
  bind;
  otherwise the workspace refuses the restatement. On MySQL, an R2 attempt of
  a query that `0.1.11` compiled and whose statement contains such a form
  still fails closed at its first page, with `terminal` `FAILED` and no
  public reason.
- On MySQL, `save_recoverable` and `recover` refuse a query in a form that
  `0.1.11` refused, including a header parameter in a place or of a type
  that `0.1.11` did not admit, a predicate or projection that requires
  the direct `Int` lower bound, the forms that Phase77 opens in `0.1.12`, each
  `same_value` in a JOIN `on`, a `Float` key of GROUP BY, DISTINCT or a window, a
  [set of `Float` rows](language.md#mysql-float-sets) other than `union all`, the
  `Float` [`+`, `-`, `*`, `/` and signs](language.md#mysql-float-arithmetic-cell),
  values computed from aggregates, such as `count() + 1`, and a query that
  [reads more than once](language.md#mysql-relations-that-a-statement-reads-twice) a
  relation that MySQL stores and that has a `limit`, a window that picks among tied rows
  or a parameter in its SQL, or that reads such a relation itself, with
  PIE-R1004 `recovery_form_not_admitted` before any workspace access or
  connection: no native qualification has run R2's refined statement of any
  of them. Only the check that a first page keeps the rules of the query's SQL
  comes after it, so a query that another one refuses
  keeps that refusal: a paired form (`recovery_paired_form_not_admitted`), a
  query that reads `now()` (`recovery_statement_time_not_admitted`), a
  [`Float` key](language.md#mysql-float-keys) of GROUP BY or DISTINCT,
  a computed `Float` ORDER BY key or a `distinct` set of `Float` rows
  (`refinement_comparison_not_admitted`)
  when they prepare it, and, when its
  values and parameters bind, an
  [S09](release-notes-archive.md#mysql-project-decimal-date-and-timestamp-parameters) `Timestamp`
  parameter selected as an output (`parameter_output_not_admitted`, as in
  `save()`).
  `recover` makes the check also when its restated values or parameters
  cannot bind. This check does not apply to ordinary execution, an ordinary
  `save`, bundles or PostgreSQL, and it takes every MySQL query that `0.1.11`
  compiled. Every page has an order, so it tests a `Float` for a value that
  can be zero
  [as an emitted statement with an order does](language.md#a-float-equality-that-mysql-answers-from-an-index).
- R2 refines a `where any(...)` or `where not any(...)` test, the rewrite of
  a retired `semi join` or `anti join`, as the JOIN it replaces only when it
  is an AND-composed part of a WHERE. `save_recoverable` and `recover` refuse
  one under `or` or in a `select` item, one over a let with `capture` lines
  and one whose predicate reads another block with `PIE-R1004`
  (`refinement_relation_read_not_admitted`); ordinary execution, an ordinary
  `save` and bundles accept them.
- `cancel()` asks the route's control owner to cancel a running attempt and
  returns `None`; its `Outcome` keeps the observed cancellation, transaction and
  cleanup facts. A deadline and server-side statement limit remain separate, and
  neither bounds a server or network that stops responding.
- The real-database witness of the PostgreSQL routes uses CPython 3.13.13 on
  Linux x86-64 and PostgreSQL 18.7 with TLS, channel binding and
  SCRAM-SHA-256, with and without `ca_file` on both routes, and the loopback
  `sslmode="disable"` case; other interpreters, platforms, server
  versions and setups are not covered by it.
- The workspace and saved-result names of `pietto.execution` are Linux-only:
  reading one imports the POSIX `fcntl` module, which Windows CPython does not
  have. On Windows, reading any of them, from `create_workspace`, `save` and
  `open_saved_read` to `verified_export`, `recover` and `inspect_job`, raises
  `ModuleNotFoundError` for `fcntl`, and so does
  `from pietto.execution import *`. `import pietto.execution`,
  `compile_query`, `execute`, `export_bundle`, `load_bundle`, their access,
  error and result names, and `create_reference_sink` with
  `ReferenceSinkDescriptor` do not import `fcntl`.
