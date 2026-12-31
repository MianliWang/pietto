# Execution

This document describes the public API of `0.2.10`. See [upgrading](upgrading.md)
for guidance on server checks, workspaces, bundles and saved jobs.

Use `pietto.execution.compile_query()` to compile one project query.
Call `execute()` with an explicit read-only route to obtain typed Arrow
batches and a terminal outcome. A [change block](language.md#change-blocks)
cannot be an execution input. The CLI can emit its SQL for review only.

| Task | Guide |
| --- | --- |
| Set up an environment | [Route support](#support-matrix) · [Install](#install) · [Example](#example) |
| Choose a data source | [PostgreSQL or MySQL](#connection-and-trust-requirements) · [DuckDB Arrow](#duckdb-arrow-route) · [SQLite file](#sqlite-file-route) |
| Check assumptions | [Premises](#premise-verification) · [Values](#values) · [Parameters](#parameters) |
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

Use a [query bundle](#query-bundles) to move a compiled query under your own
trust records. A `bind-safe` query
can run with explicit parameter values.

`compile_query()` is the ordinary live-query compiler entry. It has no R2
mode, guard constructor, refinement constructor or source-recovery authority.
R2 is a separate live-only workflow that starts from such a query and takes
its own complete ordered source declarations and, for recovery, fresh
caller-held trust records.

To get only the SQL emission document of a project's tables and queries,
without preparing an execution, use `pietto.compiler.compile_sql()` or
`compile_all_sql()` ([Python compile API](spec/python-compile-api-v1.md)).

For repeated compilation, `compile_query()` and `compile_checks()` accept
the same [ProjectSession](spec/python-compile-api-v1.md#incremental-parsing)
as the SQL compiler. The session can reuse syntax, whole-project analysis
and verified plans after checking the current inputs. Every call prepares
its own execution artifacts. An existing compiled query or bundle keeps
its own inputs and gains no dependency on the session.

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
`DuckDBArrowInput`, `DuckDBArrowResources` and `SQLiteFileInput`. A `0.2.x`
release may change their route limits, such as the defaults and ceilings of
`DuckDBArrowResources`, their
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

`compile_checks`, `check` and their results are alpha as
[Data checks](#data-checks) says.

`RowSecurity`, the item of `Outcome.row_security`, is alpha: a `0.2.x` release may add
members to it.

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
using the wheel's own SQLite (see [SQLite file route](#sqlite-file-route)).
For the PostgreSQL
and MySQL routes the only qualified native profile recorded here is CPython
3.13.13 on Linux x86-64 with the lock's exact artifacts on the qualified
integration host; `duckdb_arrow` is qualified on CPython 3.13.13
(see the support matrix), and `sqlite_file` runs only on Linux x86-64 with
the [required SQLite build](spec/support-matrix-v1.md#targets-and-accepted-releases).
Execution is not claimed on Windows: no route,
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
| `postgres_rows` | PostgreSQL 18.7; `pyarrow==27.0.0`; the client is built into the wheel (`0.2.3` and earlier connect through `psycopg[binary]`: `3.3.9`, and the published `0.1.10` selects `3.3.5` and `26.0.0`, and `0.1.11` to `0.2.2` select `3.3.8`) | One TCP host, `PostgresAccess`, `PostgresDeploymentPremise`, and SCRAM-SHA-256; TLS `require`, or `verify-full` against a caller-supplied `ca_file`. | Linux x86-64, CPython 3.13.13 with 3.3.5/26.0.0; the new pins passed the maintenance runs listed above, on PostgreSQL 18.6; on PostgreSQL 18.7, the receipt [PostgreSQL 18.7](spec/support-matrix-v1.md#feature-and-historical-receipts). | Windows native execution; another PostgreSQL release, libpq closure or TLS profile (client certificates, revocation lists, `verify-ca`, a system CA store). |
| `mysql_rows` | MySQL 8.4.13; `pyarrow==27.0.0`; the client is built into the wheel (`0.2.3` and earlier connect through `mysql-connector-python==26.10.0`, and the published `0.1.10` selects PyArrow `26.0.0`) | One TCP host, `MySQLAccess`, `MySQLDeploymentPremise`, and caller-supplied CA with certificate and server-identity verification. | Linux x86-64, CPython 3.13.13 with 26.0.0; the new pin passed the maintenance runs listed above, on MySQL 8.4.12; on MySQL 8.4.13, the receipt [MySQL 8.4.13](spec/support-matrix-v1.md#feature-and-historical-receipts). | Windows native execution; another MySQL release, connector version or provider profile. |
| `postgres_adbc` | PostgreSQL 18.7; `adbc-driver-postgresql==1.13.0`, whose driver library the ADBC driver manager built into the wheel loads; `pyarrow==27.0.0` (`0.2.3` and earlier also select `adbc-driver-manager==1.13.0`, and the published `0.1.10` selects PyArrow `26.0.0`) | PostgreSQL TCP access, deployment premise, SCRAM profile with the same two TLS profiles as `postgres_rows`, and the selected driver closure. | Linux x86-64, CPython 3.13.13 with 26.0.0; the new pin passed the maintenance runs listed above, on PostgreSQL 18.6; on PostgreSQL 18.7, the receipt [PostgreSQL 18.7](spec/support-matrix-v1.md#feature-and-historical-receipts). | Windows native execution; another ADBC/libpq closure, PostgreSQL release, TLS profile or platform. |
| `duckdb_arrow` | DuckDB `2.0.1` in process, built into the wheel; `pyarrow==27.0.0` (`0.2.3` selects `duckdb==2.0.1` and the published `0.2.2` `duckdb==2.0.0`) | A query compiled with `--dialect duckdb` and `premise=None`. Supply `DuckDBArrowInput(name, table)` or a tuple with one input per key. Use `access=()` for verified table-free VALUES. | Linux x86-64, CPython 3.13.13 with the locked closure: the in-process native matrices of Phase79 S06 for B1, T06 for B2's first tier and U06 for its second tier, every unit accepted on its first attempt on 2026-11-14 (D79.07), 2026-11-16 (PL.47) and 2026-11-18, on `duckdb` `2.0.0`; preregistration v8's run of that matrix on `2.0.1` (every unit accepted on its first attempt on 2026-11-27), these on CPython 3.13.13 and 3.12.13 with the Python route of `0.2.x`; preregistration v10's run of its public sub-cases on `0.2.4`'s native wheel on CPython 3.13.13 (its one unit accepted on its first attempt on 2026-12-09); and the `arrow-ready` cell of natural CI on CPython 3.13 and 3.14. | Any form beyond the [DuckDB Arrow route](spec/duckdb-arrow-route-v1.md); another DuckDB release, Windows, macOS and platforms other than Linux x86-64 with glibc 2.28 or later. |
| `sqlite_file` | SQLite `3.53.2` in the wheel with the required source ID and compile options, plus `pyarrow==27.0.0` | A query compiled with `--dialect sqlite` and `premise=None`. Pass `SQLiteFileInput(path)` even for table-free VALUES. Each source must map to a table, `STRICT` or not, or to a view. | See [SQLite qualification](spec/support-matrix-v1.md#execution-routes) on Linux x86-64 under CPython 3.13.13. | Any other SQLite build or platform, which `execute()` refuses; the library's memory safety on a malformed file; any form beyond [SQLite project mode](spec/sqlite-project-v1.md). |

The qualified profile is the integration host with the lock's exact artifacts.
Installing an extra selects no route, grants no execution, opens no source and
does not qualify storage. A missing or wrong selected dependency is refused
before connection; another route's driver is never a fallback. The PyArrow pin
does not bound allocator retention. No route is claimed on Windows (above),
and a Windows run of the CLI or `pietto.compiler` establishes no job,
database execution or supported Windows execution profile.

## Install

The `0.2.10` distribution exposes `pietto.execution`. Install the extra of the
route you use from PyPI into a fresh virtual environment:

```bash
pip install "pietto[execute-postgres]==0.2.10"
```

| Extra | Route | Adds |
| --- | --- | --- |
| `execute-postgres` | `postgres_rows` | nothing more: the PostgreSQL client is built into the wheel (`0.2.3` adds `psycopg[binary]==3.3.9`) |
| `execute-postgres-adbc` | `postgres_adbc` | `adbc-driver-postgresql==1.13.0`, whose driver library the ADBC driver manager built into the wheel loads; the driver package's own `adbc-driver-manager` dependency is installed but never imported (`0.2.3` adds `adbc-driver-manager==1.13.0`) |
| `execute-mysql` | `mysql_rows` | nothing more: the MySQL client is built into the wheel (`0.2.3` adds `mysql-connector-python==26.10.0`) |
| `execute-duckdb` | `duckdb_arrow` | nothing more: the DuckDB engine is built into the wheel (`0.2.3` adds `duckdb==2.0.1`, the published `0.2.2` `2.0.0`) |
| `arrow` | `sqlite_file` | nothing more: SQLite is built into the wheel (`0.2.3` uses the SQLite that CPython's `sqlite3` links) |

Each extra selects `pyarrow==27.0.0` in both `0.2.9` and `0.2.10`.
Version `0.2.8` selected `pyarrow==26.0.1`. Captured results use Arrow IPC.
Reading saved results without a database driver needs only `pietto[arrow]`.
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
Then restart each process that had loaded PyArrow or the ADBC driver, such as a
notebook's kernel: it keeps what it has loaded and is refused with `PIE-R2002` too.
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
v8 workspace. `open_workspace(root, *, expected_identity) -> WorkspaceRef`
reopens only the named v8 or v7 identity and never migrates it; a v7 workspace,
of a release before this format, keeps
[no reason of a failed run](#why-a-saved-or-relayed-run-failed). `new_operation() ->
str` allocates a caller-held durable-operation identity, and
`operation_result(workspace, operation) -> OperationReply | None` only reads
the recorded first step. `WorkspaceRef` is an opaque `(root, identity)` value;
it is not a SQLite connection and cannot be copied or pickled.

The `root` of a workspace or of a [reference sink](#relay-into-a-reference-sink) is an
absolute path without links, `.`, `..` or a doubled or trailing `/`, on an ext4 file system
that is mounted read-write.
The directory above it exists, belongs to you, and nobody else can write to it. Your home
directory is usually such a one, while a directory that `mkdir` makes under the umask `0002`
needs `chmod go-w` first. For a create call the root itself is new. Another root is refused
with `PIE-R1009`, and the text says what is asked.

An operation names one call: take a new one for each. For a call without a `job` the
workspace compares only the query. So with an operation that another call with this query
used, such as a `save`, or a relay into another sink or with other values, a call does
nothing and answers `REPLY_LOST_OR_PARTIAL`.

`inspect_job(workspace, *, job) -> JobObservation` returns one immutable,
consistent recorded-metadata view. `JobObservation` has `job`, `revision` and
generations in durable creation order. Each `GenerationObservation` has
`identity`, `route`, `isolation`, `checkpoint`, `frontier`, `committed`,
`holes`, `observed_end`, every recorded terminal attempt ID in ordered
`closings`, in `notes` the words of the `Outcome.notes` of those attempts and in
`row_security` the items of their `Outcome.row_security`, each once. It refuses a concurrent revision change instead of merging
observations, with `PIE-R1009` (`internal_job_revision`), as beside a running save of the job:
call it again. This is recorded metadata only: it does not read saved rows,
open a source, claim a publisher, write state, verify a member, select a
closing, or grant execution, source, trust, publication, retention, recovery
or ACK authority. In particular, multiple `closings` remain multiple facts;
the observation never chooses a successful or publishable one.

`save(workspace, query, *, operation, route, access, premise,
limits=ExecutionLimits(), isolation="stable", values=None, job=None,
parameters=None) -> SaveReply` makes one ordinary capture. It is not R2. A repeated `operation` is
looked up before a later claim or generation write and returns the factual
`REPLY_LOST_OR_PARTIAL` observation; it never infers completion or retries. With a `job`, a
call at the same moment can be refused with `PIE-R1009` (`internal_publisher_busy`) or
`PIE-R1010` (`internal_operation_conflict`) instead: make it again to get that observation.
One generation holds at most 256 batches, so `limits.batch_rows` bounds the rows of
one save, one relay, or one `save_recoverable` with the `recover` calls that continue it:
65,536 rows with the default of 256, 1,048,576 with the most, 4,096. One batch more
ends the run `FAILED` with `PIE-R1009` (`saved_batch_limit_exceeded`), after the work of
the others, so give a large result a larger `batch_rows` from the start. A relay of so many
rows also needs [more `seconds`](#relay-into-a-reference-sink) than the default 20. A save can
need more too: for each batch it waits for five flushes of the disk, one after the other. For 256
batches they take 1.3 seconds where a flush takes 1 ms, and 26 where it takes 20 ms. `save`,
`save_recoverable` and `relay_live` refuse `limits.seconds` of more than 86,400, one day, with
`PIE-R1009` (`internal_runtime_unit_bound`). `execute()` takes more.

The bytes of a call have a limit too. Its batches, stored in Arrow's format, may take 64 MiB,
or half of what `budget_bytes` leaves beyond 4 MiB where that is less: 30 MiB in a workspace of
64 MiB. A batch past the limit ends the run `FAILED` with `PIE-R1009`
(`saved_size_limit_exceeded`), after the work of the others, which stays saved and keeps its
room. After a `save_recoverable`, each `recover` may store as much again while the workspace has
room for it. Otherwise save the result into a new workspace, and one of more than 64 MiB in
parts, for example by a [parameter](#parameters) for each range of its key.

A run begins only while `budget_bytes` has room for all that the call may store and 4 MiB more.
The batches of a failed call count too, and so does the database in which Pietto keeps the
records of each call. So for large or several results give a budget of all batches, all records
and at least 72 MiB more. The records take:

- for a `save` of 256 batches about 6 MiB, however many rows it has. They grow with the square of
  the batches, so a larger `batch_rows` takes less;
- for a `save_recoverable` with the `recover` calls that continue it some 0.1 KiB more for each
  row that has an integer key, and more for a longer key. The batches hold the keys too;
- for a `relay_live` some 0.6 KiB more for each row.

`SaveReply` has `workspace`, `operation`, `job`, `generation`, `admission`,
`terminal`, `settlement`, `cleanup` and `failure`, which says
[why the run failed](#why-a-saved-or-relayed-run-failed). `operation` is `None` where the
workspace could not be read again after the run. A
`FAILED_REMOTE_UNOBSERVED` reply may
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
advances its frontier. `rows` is at most `batch_rows`, and `next` joins the saved batches that
hold these rows into one of at most 8 MiB. It refuses more with `PIE-R1009`
(`batch_limit_exceeded`), and the same reader goes on when you ask for fewer rows. In a workspace
of 8 or 9 MiB the log of a long read can use the budget up (`workspace_budget_limit_exceeded`):
close the reader and open it again, and it goes on. Close the
reader (or use `with`) to release its local
reader and publisher resources. `release_saved_read(workspace, *, job,
generation, checkpoint, consumer, operation, expected_pin, accepted_producer,
accepted_compatibility, values, scope="complete_capture", extent, purpose,
route, batch_rows, seconds, parameters=None) -> OperationReply` is the separate retention
release. R1 does not access a source, manufacture an ACK, or release retention
when a reader merely exhausts its local extent.

Both R1 calls take `expected_pin`, `accepted_producer` and
`accepted_compatibility` as fresh caller-held scalar strings; the public API
does not infer them from a workspace, checkpoint or inspection result.

For these calls and `verified_export`, `extent` is the generation's `frontier`. The scope
`complete_capture` takes only a generation that holds the whole result and refuses another one with
`PIE-R1009` (`internal_consumer_scope`). The scope `committed_prefix` also takes the rows that a run
saved before it failed or its process ended.

`verified_export(workspace, *, job, generation, checkpoint, scope, extent,
purpose, route, values, expected_pin, accepted_producer,
accepted_compatibility, seconds, batch_rows, parameters=None) ->
VerifiedExport` is a distinct,
read-only source-free reader of one fixed snapshot. Iterate it or use `with`;
its `close()` closes its local reader and workspace. It has no caller operation,
does not acquire a coordinator, and writes no row, delivery, ACK or retention
fact.

Use a `SavedRead` or a `VerifiedExport` only in the thread that opened it, also for `close()`
and the end of a `with`. In another thread every call on it raises `PanicException`, which
`except Exception` does not catch, and it stays open. A web framework that runs the steps of a
generator in a pool of threads makes such calls.

R2 is live same-source recovery only. `R2SourceInput(namespace, name,
provider, version, revision, registry_namespace, registry_name, definition,
token_columns, role, provider_guarantee)` declares one qualified source. R2
requires an ordinary live `CompiledQuery` from `compile_query`; a loaded bundle
is refused, and callers cannot manufacture a guard or refinement. Its
`source_requirements` must be one `R2SourceInput`
([what it names](#recoverable-saves)) for every compiled source,
in the order of the contract's `sources`, including guarded and refined sources and sources
read only inside a relation let or through an `exists`, `scalar` or `in`
read; a partial, reordered or substituted tuple is refused. It is not an option
on `compile_query`. A source read only inside a let with `capture` lines is a
compiled source like any other. After that source
check, `save_recoverable` and `recover` refuse unsupported R2 shapes with
`PIE-R1004` before any workspace access or connection. They first refuse a
query that computes its measures [in several SELECTs](language.md#measures-of-several-relations-in-one-query)
or has a [total](language.md#totals-and-shares),
or reads a table or query that does (`measure_plan_not_admitted`). A query whose
measures stand in one SELECT, which `emit-sql --format json` shows as the `plan`
`"direct"`, is judged as the same query with its JOINs written out. They then check
whether the query, or a relation it reads, groups by
a value that relation's own `let` computes, or by [several grouping
sets](language.md#subtotals-and-totals), whose totals have no key (detail
`recovery_group_key_not_admitted`). Next, on PostgreSQL and MySQL they reject
a key that no output shows and that computes its value, such as `select id`
followed by `order by -id` (`recovery_order_key_not_admitted`). Using `id` as the
recovery coordinate would reverse the page order. On MySQL the last of these
checks also refuses a key that names an output, a plain field included, such as
`k = id` followed by `order by k`; order by the input field instead.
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
They refuse in the same way a query that MySQL would merge into more than
100,000 expression nodes, since a page [stores none of its
relations](language.md#relations-that-pietto-has-the-server-store).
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
the query's SQL (see the R2 boundary below). This check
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
attempt whose end could not be written stays open, that of an ordinary `save` too:
its process ended first, for example by SIGKILL or with the reply's `cleanup` not closed, a write
into the workspace failed (`internal_store_commit_unknown`), the disk had less than some 4 MiB
free, or another program held the workspace's write lock for more than some 15 seconds
(`internal_store_busy`). For that job
`recover` and a further `save` or `save_recoverable` answer `FAILED` with `PIE-R1009`
(`internal_attempt_open`), so start a new job in the same workspace. The generation of that attempt
can be neither retired nor published, but its rows can still be read, with
`scope="committed_prefix"`. The other generations of the
job can still be retired and published. Before any workspace access, `recover` requires a non-empty,
printable `purpose` of at most 256 UTF-8 bytes and integer `seconds` from 1 to
86400. In both calls `source_requirements` is caller-supplied and in the
order of the contract's `sources`, with one declaration for every source, including
guarded and refined sources. An ordinary `save`, a source-free reader/export,
and a loaded bundle never acquire this authority. R2 uses the same factual
operation replay and possible `SaveCloseHandle` rule as ordinary save.

R2 does not send the query's own SQL. It writes pages, statements that find the
same rows with a key for each row, so that a page starts after the last row of
the page before. `recover` [begins at the first row again](#recoverable-saves).
A page keeps every rule that keeps the rows of the query's SQL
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

The tests that protect [a calculation used only in branches](language.md#conditional-reads)
are part of the query's SQL. A recovery page can compute the value on other rows as well.
A page does not have the tests that keep a value from being computed for a row that a
`where` removes ([values behind a filter](language.md#filtered-values)). Where such a row
holds a value past its type, such as the product of two `Decimal` fields, or on PostgreSQL a zero
divisor, the database can fail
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
statement time, and these count toward the `parameters` limit. They refuse in the
same way a query whose page would be [too large for its
server](language.md#statements-too-large-for-the-server). A page writes each
window out and reads its sources through relations of its own, so it can pass a
limit that the query's own SQL keeps: on MySQL, 127 window calls in one SELECT,
also over one window, and 64 SELECTs inside one another, of which a chain of
some 30 queries that each filter the one before needs more. A source view that
reads another view adds a SELECT that only the server sees; a page that passes
the limit by it still fails with `PIE-R3003`.

Each R2 attempt takes the caller's values, access and deployment premise anew.
`save`, `save_recoverable`, `recover` and `relay_live` verify the premises of
each attempt from the catalog, or trust them, as the premise's `verify` says.
They refuse a premise with `verify="data"` with `PIE-R1002`
(`premise_verify_not_admitted`) at the premise's place among their argument
checks, before they open a workspace, sink or connection. No saved, relay or R2
record says what an attempt verified. When a premise fails, the reply's
`terminal` is `FAILED` and its `failure` is the `PIE-R2007` that `execute()`
raises, with the relation and the field or key.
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
write. If you have lost the reply, publish once more with a new `operation`: the call
publishes, or it is refused with `PIE-R1009` (`internal_generation_published`) because
the first one had published. Publication also takes the three fresh caller-held scalar trust inputs
`expected_pin`, `accepted_producer` and `accepted_compatibility`; `closing` is
an explicit caller choice subject to publication validation, never an
`inspect_job` selection. It names an attempt that ended `COMPLETED`: right after such a reply, the
last one in `closings`. `retire_generation(workspace, *, job, generation, operation) ->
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
input. `RelayReply` has the save-like factual fields, `failure` among them, and
may carry a `RelayCloseHandle`: its `close()` tries a row that the sink refused once more and
[lets the relay go on](#why-a-saved-or-relayed-run-failed), with
the same bound. A reference sink is not a general callback facility and a relay
does not promise delivery to arbitrary sink code.
[Relay into a reference sink](#relay-into-a-reference-sink) has an example, and says what a
sink holds and how large it must be.

### Why a saved or relayed run failed

A call that refuses its request raises `RequestRejected`. Once its run has
begun, `save`, `save_recoverable`, `recover` and `relay_live` return a reply, and
the reply's `failure` says why the run failed. It is the `Failure` that
`execute()` raises for the same cause, with its code, detail word, phase,
SQLSTATE, cause and, for a stale contract or a premise, the relation, field or
key, or for a refused value the result column.

```python
reply = save(workspace, query, operation=operation, route="postgres_rows",
             access=access, premise=premise)
if reply.failure is not None:
    print(reply.terminal, reply.failure)
```

- `failure` is `None` where nothing failed. A run that its `seconds` ended has
  `PIE-R3001`, unless it is a relay whose sink refused a row (below). Its `terminal` is `STOPPED`
  or `FAILED`, so test `failure.code`. A `FAILED_REMOTE_UNOBSERVED` reply whose rows were all read has
  the `PIE-R5001` of the cleanup that is not finished.
- A run that finds no room in the workspace does not begin, and nothing waits for `seconds`.
  Where the workspace cannot even record the call, it raises `RequestRejected`; else the
  reply comes at once, with `terminal` `REFUSED`. Both have `PIE-R1009`.
  `workspace_budget_limit_exceeded` means that `budget_bytes` leaves no room for
  [what one call may store](#saved-result-api), `workspace_record_limit_exceeded` that the
  workspace holds as many records of one kind as it can, such as 1,024 jobs, and
  `local_disk_limit_exceeded` that the disk has less than some 8 MiB free. A disk without any
  room stops the calls that only read a workspace too, with the same word.
- A relay ends where its sink can take no more rows, and the sink keeps the rows that it
  took. `terminal` is `FAILED`, and the `failure` is that of the first row that is missing. A
  full sink gives `PIE-R1002` (`sink_budget_limit_exceeded`).
  `PIE-R1009` has `internal_sink_retention_expired` or `internal_retention_expired` when the
  sink's retention has ended, `internal_sink_object` when the directory of the sink is gone or
  closed to the process or its database is deleted or replaced, and `internal_sink_commit_unknown`
  when the disk did not confirm the commit of a row, which the sink then holds or not.
- A relay whose sink refuses a row for a cause that can pass replies with
  `terminal` `None`, a `cleanup` handle and the refusal as its `failure`. The cause is
  most often another process that writes into the sink: the relay waits
  `sink_busy_seconds` for that row, which can last beyond its `seconds`, tries no later one,
  and has `PIE-R1002` (`sink_in_use_conflict`). A full disk is such a cause too, with
  `PIE-R1009` (`local_disk_limit_exceeded`). `close()` of the handle
  tries once more and lets the relay go on to its end if the sink takes the row.
  While the sink still refuses it, `close()` is refused with `PIE-R1009`
  (`internal_runtime_close_unjoined`), until the relay ends when its `seconds` pass.
  They also pass while the computer sleeps. A relay that its `seconds` end while the sink
  refuses a row keeps that refusal as its `failure`, and its `terminal` is `STOPPED` or `FAILED`.
- **A `close()` that returns does not say that the rows were delivered.** It returns without
  an error when the relay has ended, however it ended: also when its `seconds` have passed, or
  the source or a later step failed. Make the same call with the same `operation`, and inspect
  the job. If the answer has the `failure` `None` and `inspect_job()` shows one entry in the
  `closings` of the reply's `generation`, the sink has every row. Otherwise rows can be
  missing. A v7 workspace keeps no reason, so there this does not tell.
- Another step of a run can notice the same cause: `cause` and `phase` can then
  differ from those of `execute()`.
- A failure of the workspace, or of the reference sink, has the code and word
  that a call on them raises, such as `PIE-R1009`
  (`workspace_budget_limit_exceeded`) for a workspace that fills during the run.
  So a `COMPLETED` reply can have a `failure`: the rows were saved, and a later step of
  the run could not be recorded. Where the workspace's `store.sqlite` is deleted during the run,
  or another file takes its name, the run ends at its next step with `PIE-R1009`, mostly
  `internal_workspace_object`: `FAILED`, or `COMPLETED` if it had saved all rows by then. In its
  last moments a run does not notice the loss, and the reply is `COMPLETED` without a failure.
  Its `operation` is then `None`, and `inspect_job` is refused. What it saved is lost. A sink
  keeps the rows that it took.
- `recover` compares the source with the saved rows. Where the server describes a
  source differently, or those rows or their number are others, it has `PIE-R1009`
  (`recovery_source_mismatch`): start a new job. A source that no longer fits
  the contract is `PIE-R2007`, as in `execute()`. A generation without a saved page, because
  `save` made it or its `save_recoverable` failed before the first page, has `PIE-R1009`
  (`saved_page_missing`): call `save_recoverable` again.
- The workspace keeps the failure with the end of the attempt. The same call with
  the same `operation`, in this process or a later one, answers
  `REPLY_LOST_OR_PARTIAL` with that `failure`. `recover` continues a generation
  under an operation of its own, so its `failure` is about its own attempt. A
  `recover` that failed before that attempt began has used no operation: the same
  call runs again.
- That later reply has `None` although the run failed when the workspace has no
  record: the run ended before its attempt began, for example because the
  workspace had no room or another process held it; the process died first; the
  end of the run could not be written; or the workspace is v7.
- The record holds no message of a server or driver, no value, address or path.
  A reply shows only codes, the detail words that belong to its code, phases, and
  names that the query itself holds. A record that holds anything else is refused
  with `PIE-R1009` (`internal_attempt_failure`). Three parts are checked by their
  form alone: an `internal_` word, an SQLSTATE and, in `cause`, the name of an
  exception class. A program that can write the workspace can choose these.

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

A workspace takes one `save`, `save_recoverable`, `recover`, `relay_live` or
`retire_generation` at a time, whether they come from one process or several. Another one is
refused meanwhile with `PIE-R1009` (`internal_runtime_busy`). A refused `save`,
`save_recoverable` or `relay_live` has used its `operation`: call again with a new one. It has
also left a job without rows, and a workspace holds at most 1,024 jobs, so wait before you call
again. A `save` or `save_recoverable` can take that job in place of a new one:
`job=operation_result(workspace, operation).job`, where `operation` is the refused one. A
reply with a `cleanup` holds the workspace until `close()` returns, also after its run has
ended. If the program loses that handle, the workspace stays taken until the process exits.
A job takes one call at a time too, and an open `SavedRead` holds its job until it is closed
(`internal_publisher_busy`), or until the process exits if the program drops it without `close()`.
Runs in different workspaces are independent, and several relays
can write into one sink: each waits up to `sink_busy_seconds` for its turn.

A child process that is forked while a run goes on or a `SavedRead` is open keeps the workspace
or the job taken until it exits, also after the run has ended or the reader is closed. A
`multiprocessing.Pool` on Linux forks by default under CPython 3.13: start it before, or with
`multiprocessing.get_context("spawn")`.

Workspace and sink locks, coordinators, SQLite connections, native owners,
credentials, queues and schedulers remain private. No call performs automatic
retry, general collection, age-based deletion, fallback, or acknowledgement.

### Relay into a reference sink

A relay runs a query and puts each row of its result once into a reference sink, a
directory with a SQLite database that `create_reference_sink` makes. A sink takes rows for
`retention_seconds` from then on, and keeps them after that. `relay_live` compares the
identity, namespace, epoch, retention and budget that you give with those of the sink, so that
no row goes into another one. This script goes on from the [example](#example), with its
`query`, `access` and `premise`:

```python
from pathlib import Path

from pietto.execution import (
    create_reference_sink,
    create_workspace,
    new_operation,
    relay_live,
)

home = Path.home().resolve()
workspace = create_workspace(home / "relayed", budget_bytes=64 * 1024 * 1024)
sink = create_reference_sink(
    home / "item-sink",
    namespace="items",
    epoch=1,
    retention_seconds=7 * 86400,
)
reply = relay_live(
    workspace,
    query,
    operation=new_operation(),
    route="postgres_rows",
    access=access,
    premise=premise,
    sink_root=sink.root,
    expected_sink_identity=sink.identity,
    sink_namespace=sink.namespace,
    sink_epoch=sink.epoch,
    sink_retention=sink.retention,
    sink_budget_bytes=sink.budget_bytes,
)
if reply.terminal != "COMPLETED":
    raise RuntimeError(reply.failure)
print(reply.generation)
```

The create calls make new directories, so a second run of the script needs other names.
Keep `workspace.identity` and the values of `sink` with your own records: a later process
opens the workspace with `open_workspace` and relays into the same sink.

No public call reads a sink back, and its files are private to Pietto: a later release may
keep the rows in another way. Use [`save()`](#saved-result-api) for rows that you want to read
again.

- A sink holds each row of a relay once, with its typed values, under the `generation` of the
  relay and the position of the row in the result.
- **Only the generations of relays that were `COMPLETED` are whole.** The sink does not know
  whether a relay finished. The rows of a relay that failed, or whose process died, stay in
  it, and some can be missing in between. A new `operation` delivers the whole result again
  beside them, under a new `generation`. Keep `reply.generation` of each completed relay. For
  one that ended in `close()`, [ask the workspace](#why-a-saved-or-relayed-run-failed).
- Each row is a commit of its own, which waits for the disk. So a relay takes at least as
  long as your disk needs for so many flushes, one after the other: in the default 20
  `seconds` at most 20,000 rows where a flush takes 1 ms, and 1,000 where it takes 20 ms.
  Raise `seconds` for more rows.
- As the sink keeps them, in JSON, one row may have 8 MiB and one batch 16 MiB. There each
  byte of `Bytes` takes two characters, and a control character of a `Text` up to six. A
  relay fails with `PIE-R1009` at a larger row (`internal_sink_effect`) and at a larger batch
  (`internal_stream_batch_limit`), for which a smaller `batch_rows` helps. `save()` has
  neither limit.
- `budget_bytes`, 256 MiB if you give none, bounds all files of the sink. It takes no space
  before the rows do, so give plenty. A row takes more there than its values, because the sink
  keeps a description of the columns and the keys of the row with it: some 850 bytes with two
  short columns, and some 5,000 with ten. Beside the rows some 8 MiB and three times the
  largest row must be free, for SQLite's log and as a reserve, and more while another process
  reads the file. So the default takes some 300,000 rows of the first kind and 50,000 of the
  second, and one relay into a sink of the smallest budget, 8 MiB, only some 200 of the first.
- The workspace needs room too, as it [records each row](#saved-result-api): its 64 MiB in the
  example are enough for some 40,000 rows. Past that the relay fails with `PIE-R1009`
  (`workspace_budget_limit_exceeded`), so give the workspace more for more rows.

### Recoverable saves

`save_recoverable` keeps the rows that it has saved when its run fails, and `recover` goes on with
them, in this process or a later one. For this the source must still give the same rows. So each
source of the query is a view that you declare with an `R2SourceInput`: which view it is, which
version of the data it shows, and which columns tell its rows apart.

This example goes on from the [example](#example). Its table holds one row twice, so the rows first
get a number, which the view shows; a table with an integer key needs none. `items_v1_source` is the
registration of the view, one row that says which data it shows:

```sql
ALTER TABLE fixture.items ADD COLUMN row_id int8 GENERATED ALWAYS AS IDENTITY;
CREATE VIEW fixture.items_v1 AS SELECT row_id, item_id, item_label FROM fixture.items;
CREATE TABLE fixture.items_v1_source (provider text, version_tag text, active int4, revision text);
INSERT INTO fixture.items_v1_source VALUES ('shop', '2026-12', 1, 'r1');
GRANT SELECT ON fixture.items_v1, fixture.items_v1_source TO pietto_reader;
```

In `contract.json` give the source the `relation` `{"namespace": "fixture", "name": "items_v1"}`.
Write the text of the view into a file, exactly as the server gives it:

```sh
psql -XAtq -d app -c "SET search_path = pg_catalog" \
  -c "SELECT pg_get_viewdef('fixture.items_v1'::regclass, true)" > items_v1.sql
```

The script goes on with the `query`, `access` and `premise` of `run_query.py`. Its first call may
read only three rows, so that it fails and leaves something to do:

```python
from pathlib import Path

from pietto.execution import (
    ExecutionLimits,
    R2SourceInput,
    create_workspace,
    export_bundle,
    inspect_job,
    new_operation,
    recover,
    save_recoverable,
)

items = R2SourceInput(
    namespace="fixture",
    name="items_v1",
    provider="shop",
    version="2026-12",
    revision="r1",
    registry_namespace="fixture",
    registry_name="items_v1_source",
    definition=Path("items_v1.sql").read_text(encoding="utf-8").removesuffix("\n"),
    token_columns=("row_id",),
    role=access.user,
    provider_guarantee="the shop changes no row of 2026-12",
)
workspace = create_workspace(
    Path.home().resolve() / "recoverable", budget_bytes=64 * 1024 * 1024
)
reply = save_recoverable(
    workspace,
    query,
    source_requirements=(items,),
    operation=new_operation(),
    route="postgres_rows",
    access=access,
    premise=premise,
    limits=ExecutionLimits(batch_rows=1, max_rows=3),
)
bundle = export_bundle(query)
job = inspect_job(workspace, job=reply.job)
saved = next(item for item in job.generations if item.identity == reply.generation)
print(reply.terminal, reply.failure.code, saved.frontier)

reply = recover(
    workspace,
    job=job.job,
    generation=saved.identity,
    checkpoint=saved.checkpoint,
    query=query,
    source_requirements=(items,),
    operation=new_operation(),
    route=saved.route,
    access=access,
    premise=premise,
    limits=ExecutionLimits(),
    expected_pin=bundle.pin,
    accepted_producer=bundle.producer,
    accepted_compatibility=bundle.compatibility,
    purpose="finish the failed save",
    seconds=60,
    isolation=saved.isolation,
)
print(reply.terminal)
```

It prints `FAILED PIE-R3004 3` and then `COMPLETED`. The generation now has all four rows:
`inspect_job()` shows its last checkpoint, with which you
[read it](#saved-workflow-and-observation-boundary). Leave out the test
`len(generation.closings) != 1` there: this generation has one closing for each of its two attempts.

`source_requirements` is a tuple with one `R2SourceInput` for each source that the query reads, in the
order of the contract's `sources`. Another number of them is refused with `PIE-R1004`
(`recovery_source_closure_mismatch`), and another order with `recovery_source_order_mismatch`.

| Field of `R2SourceInput` | What it names | `detail` where it does not fit |
| --- | --- | --- |
| `namespace`, `name` | The source, as the `relation` of the contract does. It is a view, on PostgreSQL also a materialized view, which proves no column that is never `None`: declare its fields with `None` or use `verify="trust"`. Put a view over a table. [PostgreSQL views](#postgresql-views) says which views `save_recoverable` takes | `recovery_source_order_mismatch` for another name. For a table those of the next row, on MySQL `PIE-R3003` |
| `definition` | The text of the view as the server gives it. On PostgreSQL that is `pg_get_viewdef(..., true)` under the `search_path` of the example, on MySQL the column `Create View` of `SHOW CREATE VIEW` in a session whose database is the `database` of the access | `internal_source_domain`, `internal_source_domain_or_token` |
| `registry_namespace`, `registry_name` | A table or view that holds the registration of this source and no other row. The premise must name its schema too, and the user needs `SELECT` on it. Where [row security](#row-security) holds for it or for a table below it, the source needs the premise `row_security`. Its columns are `provider`, `version_tag`, `active` and `revision`, where `active` is the integer 1. A `failure` about the registration has no `relation` | `internal_source_version_or_retention`, `premise_scope_mismatch`, `source_row_security_not_admitted` |
| `provider`, `version`, `revision` | Texts of your own, the same as in the registration, which has the `version` in `version_tag` | `internal_source_version_or_retention` |
| `token_columns` | A tuple of one to sixteen columns of the view which together tell each row from every other, and are never NULL. Their type is `int2`, `int4` or `int8`, on MySQL a signed `SMALLINT`, `INT` or `BIGINT`. The contract need not describe them | `internal_source_tokens` for a list or another number, `internal_source_token_profile_not_delivered` for the type, `internal_source_token_not_injective`, `internal_source_domain_or_token` |
| `role` | The `user` of the `PostgresAccess`, or the `account` of the `MySQLAccess` | `internal_source_role` |
| `provider_guarantee` | A text of your own, such as who keeps the rows as they are. Pietto records it and does not check it | |

- **Change the registration before the data.** Set `active` to 0, or give the row a new `revision`:
  each attempt that begins under the old declaration then ends with `PIE-R2007`
  (`internal_source_version_or_retention`), and `recover` can go on once the row and the data are as
  before. A change of the data that no registration shows cannot mix two states either. An attempt
  reads one snapshot, and `recover` compares each saved row with it: where one differs, it ends with
  `PIE-R1009` (`recovery_source_mismatch`). What
  [an attempt does not notice](#what-an-attempt-does-not-notice) still can.
- **Give `recover` what the save had.** `route` and `isolation` are those of the generation, which
  `inspect_job()` shows. Another isolation is refused with `PIE-R1009`
  (`internal_acceptance_isolation`), and another declaration with `internal_extraction_specification`,
  before a run begins. With another route the run ends `FAILED` (`internal_runtime_route`). The right
  call still works after each of them.
- **`recover` reads the whole result again**, from its first row, to compare it, and only then adds
  rows. So its `max_rows` and `max_bytes` must hold the whole result: with those that ended the save it
  gets no further. Under the same `seconds` it can get further, since it does not write the saved rows
  again, but only until reading them takes all of the time: give it more.
- **Each page runs the query again**, and each attempt first checks the token columns over the whole
  view. A query that groups 2,000,000 rows to 50,000 took 1 second with `save`, but 30 with
  `save_recoverable` and 30 more with `recover` (PostgreSQL 18.7, `batch_rows=256`). With
  `batch_rows=4096` these two took 4 to 5 seconds each. For a query that costs the server much, take
  the largest `batch_rows`, 4,096, or `save`.
- `recover` cannot go on after a run whose process was killed, or whose end could not be written:
  [its attempt stays open](#saved-result-api).
- **Give the workspace room for one more run.** `recover` is refused with `PIE-R1009`
  (`workspace_budget_limit_exceeded`) where the saved batches and the records leave less than
  [a run needs](#saved-result-api): 68 MiB, or half of `budget_bytes` and 2 MiB where that is less.

### Saved workflow and observation boundary

The ordinary capture part of a saved workflow is public. It reuses the live
`query`, `access` and `premise` from the example above and needs a real qualified
route; it does not fabricate a saved result when a database is unavailable.

```python
from pathlib import Path

from pietto.execution import create_workspace, new_operation, save

workspace = create_workspace(
    Path.home().resolve() / "saved-results", budget_bytes=64 * 1024 * 1024
)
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
  literal_policy="preserve", rewrite_rules="v2", constants=None) -> CompiledQuery` takes the
  arguments of `pietto emit-sql --project` and runs the same pipeline;
  `rewrite_rules="off"` turns the default
  [rewrite rules](language.md#rewrite-rules) (alpha) off, as the saved-result calls and relay
  do in any case;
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
  before they open a workspace, sink or connection: a bundle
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
  parameter value.
- `PostgresAccess(host, port, database, user, password, sslmode="require",
  ca_file=None)` is the explicit connection input; `repr()` and `str()` show
  `password=<redacted>`, and it cannot be pickled or copied. `ca_file` is the
  path of a PEM file of the CAs you trust: with it, both PostgreSQL routes
  also verify the server's certificate chain and its name (see [PostgreSQL
  rows](#postgresql-rows)).
- `PostgresDeploymentPremise(schemas, *, verify="catalog")` is your operator's commitment: from before
  source discovery until the last possible remote use, administrative paths keep
  the definitions and security of the relations in these schemas stable (row
  data may change). Some changes [go unnoticed](#what-an-attempt-does-not-notice).
  `schemas` is a tuple that covers the schema of every source
  of the query and of every relation that a view or a [row security](#row-security)
  policy among them reads, and must include `pg_catalog`, because qualification checks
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
  Pietto does not look the function up at run time. `verify`
  (keyword-only; exactly `"catalog"`, `"data"` or `"trust"`, else `PIE-R1002`)
  says how an attempt verifies what the contract and the shapes declare and the
  query relies on: the types of the columns it reads, the fields it reads that
  are never `None`, and the `unique(...)` keys that a proof uses (see
  [Premise verification](#premise-verification)). `repr()` shows it only when it
  is not the default.
- `MySQLAccess(host, port, database, user, password, ca_file, account,
  roles="NONE")` is the explicit MySQL connection input. It redacts its
  password and cannot be pickled or copied. `ca_file` is required; Pietto
  verifies both the certificate and server identity. `account` and `roles`
  are checked against the freshly observed session context.
- `MySQLDeploymentPremise(schemas, *, verify="catalog")` is the same operator
  commitment for the query's MySQL sources. The schemas must cover every source
  and cannot name `mysql`, `sys`, `information_schema` or
  `performance_schema`. `verify` is as on the PostgreSQL premise (see
  [Premise verification](#premise-verification)).
  The MySQL route accepts a verified statement with only typed VALUES
  inputs. Its source qualification checks an empty set of objects and
  edges only for a plan that actually contains VALUES and has no scan or
  table function. Keep the regular deployment and access configuration.
  Session, binding, read-only transaction and result checks still apply.
  Other queries without physical input are refused before connection
  (`PIE-R1003`). A MySQL query with a table-function input is BLOCKED by `compile_query`
  (`PIE-B1003`) even beside a physical source.
- `ExecutionLimits(batch_rows=256, batch_bytes=1 MiB, max_rows=1048576,
  max_bytes=64 MiB, seconds=20.0, second_run=True)` bounds one attempt; `second_run` is
  whether a `mysql_rows` attempt may [run its statement once more](#mysql-second-run)
  when the server has no memory left for its temporary tables; `seconds` is its
  deadline, `max_bytes` also counts the route's qualifying profile and catalog
  reads, and on the PostgreSQL routes each statement runs with a server-side
  timeout of at most 10 seconds that Pietto sets itself (only the statement that returns
  [lists](#bounded-collect-and-unnest) has the time that is left); `mysql_rows` sets no
  server-side timeout and waits at most 10 seconds for each read from the
  server, past which the `detail` is
  [`read_wait_limit_exceeded`](#server-limits). The deadline and `cancel()`
  [end an attempt in every phase](#when-a-deadline-or-a-cancel-ends-an-attempt).
  While a PostgreSQL server compiles a statement with JIT it holds to no timeout; Pietto
  [turns JIT off for large statements](#jit-of-postgresql), but some smaller ones
  compile for longer than 2 s too.
  `ExecutionLimits` is the read-limit contract: Pietto has no other read limit that
  you set, and [Results](#results) states what each limit bounds and what it
  does not.
- `execute(query, *, route, access, premise, limits=ExecutionLimits(),
  isolation="stable", values=None, parameters=None, resources=None) ->
  ResultHandle` checks the request before
  any connection and returns an unopened handle. The driver is checked when the
  attempt opens. So are the refused environment variables on `postgres_rows`, while
  `mysql_rows` and `postgres_adbc` refuse them in `execute()` itself. On
  `duckdb_arrow` the loaded PyArrow is checked by
  `execute()` itself, before it copies the input, and the driver when the
  attempt opens. `route`, `access` and `premise` have no
  default. There is no parameter that takes SQL text. Each call binds afresh and
  is a new attempt with its own `attempt` identifier. `isolation` is `stable`
  (REPEATABLE READ READ ONLY) or `serializable` (SERIALIZABLE READ ONLY).
  `values` gives one value per slot of the query (see [Values](#values)) and
  `parameters` one value per declared parameter, by name (see
  [Parameters](#parameters)). `resources` belongs to `duckdb_arrow` alone (see
  [its route](#duckdb-arrow-route)).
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
  the handle. `pa.schema(batch)` gives its schema and `num_rows` its size.
- `Outcome` carries `attempt`, `route`, `end`, the layered `source`,
  `transaction`, `delivery` and `cleanup` states, `remote_source_use_end`,
  `rows`, `batches`, `bytes`, `deadline_expired`, `primary`,
  `cleanup_failures`, `cancel_requested`, `cancel_sent`, `cancel_observed`,
  the two declarations above as `premise_compliance` and
  `native_definition_lifetime_exclusion`, `resources`, the limits that a
  `duckdb_arrow` attempt runs under (`None` on the other routes), `notes`, a tuple with
  a word for each thing that a reader of the rows should know of how the attempt went, and
  `row_security`, [whose rows](#row-security) a PostgreSQL attempt saw. `notes` is
  empty but for one case: `second_run_with_big_tables`, of a `mysql_rows` attempt that
  [ran its statement a second time](#mysql-second-run). `row_security` is empty where no row
  depends on the role.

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

#### When a deadline or a cancel ends an attempt

The deadline and `cancel()` hold in every phase of an attempt: while it connects,
reads the catalogs, waits for a lock, checks premises, runs its statement or reads
the result. They end it within about two seconds on every route, but for the cases
below. A server drops a cancel that arrives between two statements, so the PostgreSQL
routes send it again, five times a second for up to three seconds. `postgres_adbc` also
sends another one after each that took longer than 2 seconds: such a one can have got lost.

- **A server or network that does not answer, or answers slowly.** `postgres_rows` closes
  its connection 1.5 seconds after the deadline or the cancel, `mysql_rows` both of its
  own after 2 seconds, whatever they still wait for, and the call returns; `transaction`
  is then `UNKNOWN`. That holds too for a deadline or a cancel that comes while the
  attempt ends and waits for the answer to its `COMMIT` or `ROLLBACK`: Pietto sends no
  cancel then, and an answer within that time still counts. Without a deadline or a
  cancel, the end of an attempt has the time that every read has, which on `mysql_rows`
  is 10 seconds. `postgres_adbc` has no way to do either: its call waits until the server
  answers the statement or the connection ends, while a `cancel()` returns after at most 2
  seconds. The driver sends a cancel over a connection of its own, which can stay without an
  answer too, as where the server takes no new connection. If it still waits when the statement
  or its connection has ended, the call returns within 12 seconds with the end
  `FAILED_REMOTE_UNOBSERVED`. The handle is then not closed: each `close()`, and the end of a
  `with`, waits up to 12 seconds more for the cancel, and finishes once that has its end. A
  `save` or a relay ends `STOPPED` within some 24 seconds, as does a `recover` whose `seconds`
  have passed, and its job can take another run. A `recover` with `seconds` left replies with a
  [`cleanup` handle](#saved-result-api). Until the connection of the cancel or your program
  ends, the attempt can keep its session on the server, with the transaction and its locks on the
  sources, also after a `save` or a relay has returned. A server that works
  can be silent too: while PostgreSQL compiles a statement with JIT it holds to neither
  its statement timeout nor a cancel, and ends the statement once it has compiled it.
  The routes [turn JIT off for large statements](#jit-of-postgresql), but some smaller
  ones compile for longer than 2 s too.
- **An attempt that waits for your code.** Between two reads no statement runs, so
  there is nothing to cancel. On the PostgreSQL routes the attempt keeps its session
  and rolls back at your next read or when you close the handle. The statement of a
  result with [lists](#bounded-collect-and-unnest) still runs then. It is canceled, but a
  server that waits for room to send heeds no cancel. So Pietto gives the connection up
  if you do not read on within 1.5 seconds: it reads and drops what the server still
  sends, and the server ends the statement, the transaction and the session while your
  code goes on. `transaction` is then `UNKNOWN`.
- **Ctrl-C, and other signals.** While entering a handle of `postgres_rows` or its
  `next()` waits on Python's main thread, signal handlers run as they do between two calls.
  One that raises, as Ctrl-C's does with `KeyboardInterrupt`, ends the attempt, and its
  exception leaves the call once the statement is canceled and the attempt closed, also
  while the handle still opens. `primary` is `PIE-R3008`, or `PIE-R3007` for an
  `Exception`, and `end` is `CANCELLED`, or `FAILED` if the signal came when nothing was
  left to cancel. Any other handler changes nothing. It can call `cancel()`; any other use
  of the same handle waits there until the call ends. The other routes, `save` and
  `check()` run a handler once the call has ended.
- **One large group on `duckdb_arrow`.** DuckDB does not look for a cancel while it
  finishes a `median`, a `quantile` or a `string_agg` with an `order by` over one group.
  The attempt ended up to 3 seconds after the deadline or the cancel with 50,000,000 rows
  in the group, and up to 8 seconds (`median`), 13 (five quantiles) or 26 (`string_agg`)
  with 200,000,000.
- **An equality that DuckDB plans without end.** DuckDB looks for a cancel between two steps of
  its planning, and one step can grow without end. It needs two fields that a JOIN makes equal, a
  constant for one of them, a further JOIN, and an `==` of the one with a conditional value that
  reads the other. For example, a table joins `on c.id == orders.customer_id`, keeps
  `orders.customer_id == 7` and selects both fields, and a query joins it with another table and
  tests `customer_id == min(max(c_id, 1), 9)`. The attempt then passes its deadline and takes more
  and more memory, until the system ends the process. Write `>=` and `<=` for the `==`. A value
  that reads the field it is compared with, as in `customer_id == min(max(customer_id, 1), 9)`,
  helps too where the test itself holds it, but not where it stands in a `let` or in an earlier
  relation.
- **A server that does not answer to a connection.** The call returns and leaves the
  attempt to connect on a thread of its own, which ends after at most 10 seconds
  and closes a connection that comes too late.

If manual cancellation wins, the later public operation reports `PIE-R3009`
and the settled end is `CANCELLED`. Sending a request and observing it are
separate facts; neither alone establishes a server acknowledgement. A cancel
after another terminal has settled is late: it selects no other terminal and is not
recorded. On `postgres_rows` and `mysql_rows` it still limits the wait for a
[server that does not answer](#when-a-deadline-or-a-cancel-ends-an-attempt), which can
leave `transaction` `UNKNOWN` and end a complete result as `FAILED` with `PIE-R3006`.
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

A route can refuse a healthy session after `BEGIN`, for example because of a
setting of the role (`session_context_mismatch`). `postgres_rows` and
`postgres_adbc` then send `ROLLBACK`: `transaction` is `ROLLBACK_ACK`, with no
cleanup failure. `mysql_rows` sends none and closes its connections, which ends
the transaction on the server: `transaction` is `UNKNOWN`, and `cleanup` is
`FAILED` with one `PIE-R5001` cleanup failure in phase `transaction`.

On `mysql_rows` only SQL NULL in a date or time column gives `None`.
A result that contains a MySQL zero date in a `DATE`, `DATETIME` or
`TIMESTAMP` column fails when read. A [contract](project-package.md#emission-contract-values)
requires valid dates even when the column allows NULL.

On `mysql_rows` a statement error, such as error 1242 of a `scalar` read of
more than one row, does not end the transaction: finalization checks that it is
still the transaction the attempt opened and sends `ROLLBACK`, so `transaction`
is `ROLLBACK_ACK` once the server acknowledges it, with no cleanup failure for
it. The error keeps its `sqlstate` whether it arrives when the statement runs
or after some of its rows were read. After a read that gets nothing for
[10 seconds](#server-limits) the session is still busy, so Pietto sends no
`ROLLBACK` and closes the connection: `transaction` is `UNKNOWN`, and `cleanup`
is `LOCAL_CLOSED_REMOTE_UNOBSERVED` with no cleanup failure. The statement can
run on at the server until it ends.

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
`float_overflow` (a result outside binary64) or `float_underflow` (a product
or quotient of non-zero values that rounds to zero). An `Int` `/` or `%` by zero is
`int_division_by_zero`; the smallest `Int` divided by -1, like every other
`Int` overflow, is `int_overflow` on `sqlite_file` and has no `detail`
elsewhere. `duckdb_arrow` and
`sqlite_file` always name them, by the text of their own check or of DuckDB's
error for a zero divisor. A `Decimal` value that is wider than its type
([Decimal results](language.md#decimal-results)), or on `sqlite_file` than its
[64-bit integers](spec/sqlite-project-v1.md#decimal-values), is `PIE-R3003` with
the `detail` `decimal_overflow`; of a PostgreSQL
[`numeric` without digits](project-package.md#numeric-without-digits) it names the column. A `Decimal` `/` or `%` by zero has
`decimal_division_by_zero`. A server gives
one SQLSTATE to several failures, so `postgres_rows`, `postgres_adbc` and
`mysql_rows` name a kind only where nothing else that the compiled statement
records can have raised that error, and otherwise leave `detail` as `None`:

- PostgreSQL's 22012 where the statement divides values of two of the types
  `Int`, `Decimal` and `Float`, by `/` or `%`.
- PostgreSQL's 22003 of any statement with a `Float` `*`, `/` or `avg`, which
  gives an overflow and an underflow alike, so `float_underflow` is a word of
  `mysql_rows`, `duckdb_arrow` and `sqlite_file` alone.
- PostgreSQL's 22003 of another `Float` operation or a `Float` `sum` beside an
  `Int` or `Decimal` result that PostgreSQL bounds.
- Either of them where a view or generated column that the statement reads
  computes a number.
- A MySQL underflow beside an `Int` `sum`, whose guard raises the same text.

An `add_months` whose result is outside 1000-01-01 to 9999-12-31 is
`PIE-R3003` with the `detail` `date_out_of_range` on every route. The
guard in the SQL raises its own error, so the word does not depend on what else
the statement computes. A `date_trunc` to a `week` that starts before 1000-01-01
is the same, and so are both of a `Timestamp`, whose `detail` is
`timestamp_out_of_range`. On every target a time that a
[`Duration`](language.md#duration-sql) moves out of that range has the same two words,
or for an [`Instant`](language.md#instant-sql) `instant_out_of_range`. A `Duration` past
999999999999.999999 seconds has `duration_overflow`, and one divided
by 0 has `duration_division_by_zero`. A conversion between
[time zones](language.md#time-zone-sql) has `timestamp_out_of_range` or
`instant_out_of_range` where the zone takes a time out of the range, `time_zone_out_of_range` on
MySQL for a time outside 1970 to 2037, and with `"raise"` `local_time_missing` or
`local_time_duplicate`. The text of a time out of the range or a longer `Duration`
says to filter the rows first; not every
filter or `limit` acts [before the shift](language.md#dates-out-of-range), but a
test inside the call does.
A `where` in the relation that computes such a value keeps a row from failing the
statement, also where a later relation tests the value
([which filters do](language.md#filtered-values)).
The guard of a project `lpad` whose width can leave the signed 32-bit range
does the same: a result above 268,435,454 characters is `PIE-R3003` with the
`detail` `lpad_result_limit_exceeded` on `postgres_rows` and `postgres_adbc`.

A MySQL statement that reads a stored relation more than once fails with error 1146, which
names a temporary table of the server (`'./tmp/#sql...'`), when the server has no memory left
for such tables. `mysql_rows` then [runs it once more](#mysql-second-run) by itself, with
these tables on disk. Where it does not, or the second run fails so too, that is `PIE-R3003`
with the `detail` `temporary_table_memory_limit_exceeded`: no table of yours is missing, and
no row was wrong. Execute the query again, or raise the server's `temptable_max_ram`
([MySQL relations that a statement reads twice](language.md#mysql-relations-that-a-statement-reads-twice)).

An [`lpad`](language.md#expressions) whose text is past MySQL's
`max_allowed_packet` fails on `mysql_rows` as `PIE-R3003` with the `detail`
`lpad_result_limit_exceeded`. A larger packet or a smaller width avoids it.

<a id="server-limits"></a>A limit of the database server that ends a statement
is `PIE-R3003` on every server route, also where a check that `execute()` runs
before the statement meets it, and its `detail` names the limit, by MySQL's
error number or PostgreSQL's SQLSTATE. The
[table of detail words](spec/diagnostics.md#detail-words) says which setting
raises each one:

| `detail` | MySQL error | PostgreSQL SQLSTATE |
| --- | --- | --- |
| `server_memory_limit_exceeded` | 1037 | 53200 |
| `connection_memory_limit_exceeded` | 4082 | |
| `global_connection_memory_limit_exceeded` | 4081 | |
| `sort_memory_limit_exceeded` | 1038 | |
| `temporary_space_limit_exceeded` | 1114 | 53400 |
| `disk_space_limit_exceeded` | | 53100 |
| `join_size_limit_exceeded` | 1104 | |
| `lock_wait_limit_exceeded` | 1205 | 55P03 |
| `statement_time_limit_exceeded` | 3024 | |
| `transaction_time_limit_exceeded` | | 25P04 |
| `transaction_idle_limit_exceeded` | | 25P03 |
| `packet_size_limit_exceeded` | 1153 | |
| `prepared_statement_limit_exceeded` | 1461 | |
| `account_limit_exceeded` | 1226 | |
| `stack_depth_limit_exceeded` | 1436 | 54001 |
| `matches_time_limit_exceeded` | 3699 | |
| `matches_stack_limit_exceeded` | 3698 | |
| `recursion_depth_limit_exceeded` | 3636 | |

A setting that you raise with `SET GLOBAL`, or with `ALTER ROLE ... SET` on
PostgreSQL, holds for the sessions that start after it, and each attempt starts
its own. PostgreSQL's statement timeout (57014) is `PIE-R3002`. An error that
does not say which limit it met has no word: PostgreSQL's 54000, any fixed limit
such as 1 GB for a text, and MySQL's error 3, which a full disk under `tmpdir`
gives as any other error of a file does. In a statement that makes a
[list](#bounded-collect-and-unnest), 54000 is `collection_limit_exceeded`, and so is the
XX000 by which PostgreSQL refuses a list whose text alone passes 1 GB.

Behind the settings for time stands Pietto's own limit of 10 seconds. On the
PostgreSQL routes it is the statement timeout, `PIE-R3002`, so a `lock_timeout`
longer than that changes nothing; the statement that returns
[lists](#bounded-collect-and-unnest) has the time that is left instead. Both routes set
`statement_timeout` themselves, so a shorter one of the role or the database does not hold.
To bound an account, set its `transaction_timeout`. It also counts the time that your
program takes for each batch, the last one included. It ends the attempt with `PIE-R3003`,
or, on `postgres_adbc` once all batches have arrived, with `PIE-R3006`. A program
bounds its own attempt with `limits.seconds`. A statement that another session cancels,
with `pg_cancel_backend`, has the SQLSTATE and the code of the statement timeout.
`mysql_rows` waits at most 10 seconds for each read of a query. If a socket
timeout arrives when the attempt's own `limits.seconds` has expired, the
attempt ends with `DEADLINE`. A read that reaches the 10 second limit while
the attempt still has time fails with `PIE-R3003` and the `detail`
`read_wait_limit_exceeded`. By default MySQL has no `max_execution_time` and
waits longer than that for a lock, so a statement that sends nothing for 10
seconds, before its first row or after some of its rows, has this word there,
whether it computes or waits for a lock. A server that stops answering while an
attempt makes its second connection has it too, after 10 seconds for the whole
connection; at the first connection the failure is `PIE-R2004` without a word.
A pause of the caller between two batches that is longer than MySQL's
`net_write_timeout`, 60 seconds by default, or its `wait_timeout` can end the
session. The failure is then `PIE-R3003` with the `detail` `session_missing`, as it
is for each session that the server ends, at a shutdown or by an administrator, and
where the connection breaks. On `postgres_adbc` the `detail` comes only where the
server reports the end before the first rows: a connection that breaks, and any end
after the first rows, has none there, as the driver reports no SQLSTATE then.

Each attempt on `mysql_rows` opens two connections, so an account with a
`MAX_USER_CONNECTIONS` needs two for each attempt that runs at the same time. A
statement that `read_wait_limit_exceeded` leaves behind holds one more until it
ends at the server.

On `duckdb_arrow` a statement beyond its memory limit is
`memory_limit_exceeded`. `sqlite_file` gives SQLite's result code, such as
`engine_call_failed:13` for a full disk and `engine_call_failed:18` for a value
beyond SQLite's length limit; it sets no memory limit, and an allocation that
fails has the `cause` `MemoryError` and no `detail`.

`Failure` also has ten optional keyword-only fields. `explanation` is what the
exception text says of this failure in place of the explanation of its code: the
type of a [`Decimal` slot](#values) and the digits that a refused value needs, why the
route does not read a view ([PostgreSQL](#postgresql-views), [MySQL](#mysql-views),
[SQLite](#sqlite-views)), a type of
PostgreSQL or, on `mysql_rows`, a [generated column](#mysql-generated-columns). It
is `None` where the words follow from the code and the detail alone, as for most
details. `rule` and `rule_kind` name
the data rule of a [`check()`](#data-checks) call that failed. When one source of
the query is not as its contract states it, cannot be read by the route, or has a
[premise](#premise-verification) that is not proven or does not hold,
`failure.relation` is
the physical `(namespace, relation_name)` pair (schema on PostgreSQL,
database on MySQL, `"arrow"` and the input's name on DuckDB, `"main"` and the
table on SQLite). For a view it is the view that the query reads, whichever
relation beneath it is refused, and on `sqlite_file` also where a calculation of the view fails.
`failure.field` is the physical
column that is missing, has another type, has a type, a collation or, as a virtual
generated column, an expression that the route does not read, may hold NULL or holds a
value outside its domain, or whose value or total has other digits than its field
(`decimal_overflow`), or
`failure.key_fields` the tuple of the physical
columns of the key, in the key's order. `failure.count` is how many
rows hold NULL in the field, or on SQLite another value that the field does not read,
or how many key values more than one row has; it
is `None` when no data was read. For a column of another type,
`failure.found_type` is the type that it has, as the database or PyArrow writes
it, and `failure.expected_type` the one that the contract states: its storage on
PostgreSQL and MySQL, the Arrow type of that storage on DuckDB and the declared
type on SQLite, where the first is `""` for a column without one. There the two also name
the types, as `typeof` does, of a value that
a view or a table which is not `STRICT` keeps and of the field's own. `expected_type` is `None`
for a type that no contract can state (`source_type_not_admitted`).
`failure.function` names the function for which a view or a row security policy is refused: on PostgreSQL the function or the
operator as the server writes it, `app.twice(integer)`, and on SQLite also the table function or
table of SQLite's own that the view reads. On `PIE-R3005` for a value that does not fit
its result column, `failure.field` is the label of that column, and the other
six are `None`. `outcome.primary` carries the same fields, and a failure that a
saved job gives later all but the two types, the function and the explanation; it names the
relation alone where the
column is one that the contract does not state.

The exception text gives each of these fields that is set, but `explanation` and
`rule_kind`, by its name:

```text
PIE-R1002 INPUT_INVALID: the column has another Arrow type than the contract's
storage: cast the column, or correct the contract
(detail=source_column_type_mismatch, relation="arrow"."orders", field="total",
found_type="string", expected_type="int64")
```

`repr(failure)` includes none of the ten, and no
value of the data is ever returned. `rule` and `rule_kind` are `None` on a failure
outside `check()`, and the other seven on any failure that is not about one source.

`RequestRejected` (PIE-R1xxx) means nothing connected; it also carries the
PIE-R2xxx refusals of the checks that `execute()` runs itself: `PIE-R2003`
on `mysql_rows` and `postgres_adbc`, and `PIE-R2001` and `PIE-R2002` of the
loaded PyArrow on `duckdb_arrow`, and `PIE-R2002` `engine_build_mismatch` on
`sqlite_file`. `AttemptFailed` (PIE-R2xxx and PIE-R3xxx
once an attempt opens) ends the attempt and carries its `outcome`;
`HandleMisuse` (PIE-R4xxx) leaves the attempt unchanged.
`execute()` first checks that `query`, `route`, `access`, `premise` and
`limits` are given and have the right type, that `resources` is `None` or, on
`duckdb_arrow` only, a `DuckDBArrowResources`, and that `isolation` is given, in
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
values of `resources` follow those of `limits`, the
input names are checked against the contract's relation names right after
`access`, and the loaded PyArrow (`PIE-R2001`, `PIE-R2002`) and the capture
(`PIE-R1002`) after `resources`, in the order of the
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
opens the file. On the PostgreSQL routes and `mysql_rows` the
premises are verified as the last step of opening: after the session checks,
the source qualification with its catalog checks, the server's encoding for a
list, the source admissions, the guards and a refinement's first preparation, and
before the first statement or batch, so every refusal of those steps comes
first ([Premise verification](#premise-verification)).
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
the query's own, and for a DuckDB or SQLite query all that the attempt checks
of its sources and result. It refuses with `PIE-R1004`:

| `detail` | Meaning |
| --- | --- |
| `bundle_inputs_unrepresentable` | a module of the query is longer than 1 MiB in canonical form, the whole bundle than 32 MiB, or the emission document of the canonical form than its limit: 16 MiB, or the contract's `artifact_bytes`. The document holds source positions, so a query just below that limit as you wrote it can be over it in canonical form |
| `internal_bundle_mismatch` | the bundle does not give the same query. This is a defect in Pietto: please report it |

Error text never contains a password, a path, driver message, SQL text, value or bundle
content, only names of the query's relations, columns, types and rules, and a public error is not chained to the private or driver exception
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
`Int`, `Float`, `Decimal` or `Text`, in slot order, the order in which `execute()`
takes their values. Compiled with `bind-safe`, the example's `1` in `where id > 1` is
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
  finite `float`, never an `int`; `Decimal` a finite `decimal.Decimal`, or an
  `int` that is not a `bool`; `Text` a `str` that UTF-8 can encode. On
  PostgreSQL it contains no NUL character, which `text` cannot hold; MySQL
  receives, compares and returns one like any other character. A list or any
  other type is refused with `PIE-R1002` (`values_type_mismatch`). A tuple of
  another length is refused with
  `PIE-R1006` and `detail` `slot_count_mismatch`, and a value outside its
  slot's type
  or range with `PIE-R1006` and `detail` `slot_value_mismatch:<ordinal>:<tag>`,
  where `<ordinal>` is the 0-based slot number; neither shows the value.
- A slot for an [enum label](language.md#enum-order) has type `Text`. Its value
  must spell one of the declared labels exactly, including in a range or an
  `in` or `not in` list. With `enum Mood: sad, ok, happy`, the slot in
  `mood < "ok"` takes `"happy"`. Binding `"OK"` gives `PIE-R1004`
  `slot_value_out_of_range` before a connection opens.
- An exact number, such as `0.05`, is a `Decimal` slot. As an operand of
  arithmetic, a value of an `if` or a selected value it has the type of the
  digits in the query, and every value has that type: the slot of
  `price * 0.0001` is a `Decimal(4, 4)`, so the result keeps its type, and
  `values=(Decimal("0.00015"),)` is `PIE-R1004` `slot_value_out_of_range`. The
  exception text says `slot 0 holds Decimal(4, 4); the value needs 5 decimal
  places`, and the value is never rounded. In a comparison, a `between` or an
  `in` list its digits are part of no type, and the slot takes at most 35
  digits before the decimal point and 30 after it. `fixed_values` gives the
  type of each `Decimal` slot in `parameters`.
- A number whose digits decide a type, or that SQL can write more than once, is
  no slot and stays in the text. So does each literal that the query reads more than
  once, since every read must have one value:
  - an `Int` beside a `Decimal` in arithmetic or in the values of an `if`, such as
    the `1` of `1 - discount`;
  - each number inside a `Decimal` `/`, `%` or `Decimal(...)`, and each exact number
    inside an operand of a `Float` `*`, `/` or `%`;
  - each number inside a `Decimal` computation that can need more than 38 digits, as
    `price * 0.05` can for a `Decimal(38, 4)`. A computation counts as one where the
    query does not say how many digits an operand has: a column that is a `Decimal`
    without digits, a quotient, a `round`, an `avg` or a column of a `union`;
  - a `Decimal` constant, and the digits and the mode of a `round`;
  - a compared number of more than 35 digits before the decimal point or 30 after it;
  - a number that is compared with a `Float`, such as the `5` of `ratio > 5`, which SQL has
    as the `Float` `5.0`. In a chain whose value is exact, such as
    `9007199254740993 <= id <= ratio`, a number that a `Float` cannot tell from every value
    is compared exactly: it is a slot, which takes every `Int`;
  - the literals of a number that Pietto computes when it compiles the query: `0.95` for
    `price * (1 - 0.05)` and `3` for `id > 2 + 1`;
  - each number of a `let` that is a constant and that an operator, a call or a value of
    an `if` reads, such as the `1.5` of `let limit = 1.5` with `where price > limit`. SQL
    has the number itself there. A constant that is only selected stays a slot;
  - a literal in an argument that a call reads twice, in the text once to compare and once
    to return: each argument of `max` and `min`, and an argument of a `def` that names its
    parameter more than once. Equal literals in the body of one `def`, as in
    `return x + 2 if x > 2 else x`, count as one literal and stay in the text too;
  - a literal in the middle of a chain, such as the `5` of `low < 5 < high`;
  - a top-level constant, and a literal in the body of a `def`, that one read has in the
    text for any of these reasons: then every read has it there. With `rate: Int = 40`,
    `where id > rate` alone has a slot, and has none beside `max(units, rate)`,
    `id < rate + 10`, `sum(units * rate)` or `limit rate`. A digit of a type, such as the
    `places` of a parameter `low: Decimal(9, places)`, an argument of `generate_series`
    and the text of a `Decimal(wanted)` are such reads too.

  To vary such a number, declare a [parameter](#parameters). Where MySQL SQL would
  write the parameter again, bind it to a `let` name and compute with that.
- Every binding of a query sends the same SQL text and gives the same column
  types; only the arguments differ.
- A slot is one literal at one place of the query, and no other read of the literal stays
  in the text. In `where id > -1` the slot holds `1` and the minus
  stays part of the query, so `values=(5,)` means `id > -5`. `LIMIT` counts,
  window frames and the depths and filters generated for a
  [recursive walk](language.md#recursive-relation-lets) are part of the
  query, never slots. Where a top-level constant has slots,
  each read of it is a slot of its own, as each call of a `def` has its own slots for the
  literals of the body: to change such a literal, give each of its slots the same value.
  Two window functions with the same input, such as `amount * 2`, read one column and so
  one slot.
- A slot can be a column of a table, a relation `let` or a page, such as
  `held = 1.50`. What reads the column takes every value that the slot takes: the
  type is that of the literal in the query, and no later expression counts the digits or
  the characters of the value that stands there. On MySQL a `concat` or a `replace` that
  reads such a column gives up to 16,383 characters, or 16,777,216 where the query as it
  is written already needs more than 16,383; a value that could give more is `PIE-R1004`
  `slot_value_out_of_range`, and a shorter one than the literal always fits.
- On PostgreSQL and MySQL, a key that no output shows, such as `amount + 1`
  after `select amount`, keeps its literals in the text. Its `1` adds no slot.
  If you select `amount, fee = amount + 1`, both `order by fee` and
  `order by amount + 1` read the selected result. Under
  `bind-safe`, replacing the one slot in the selection affects both the
  returned value and the order. Two separately selected copies of an
  expression can have independent slots. Where this could change which rows
  a [limit](language.md#rows-that-tie-in-an-order) keeps, emission reports
  PIE-S2389 before any values are bound.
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
- The two `Float` literal slots of one `+`, `-` or `*`, as in
  `Float(1.5) * Float(2.0)`,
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
- The same proof reads what a test can be by the numbers in it: `qty > 5 and qty < 3`
  is true of no row, so `where (lines.qty > 5 and lines.qty < 3) or lines.order_id is None`
  after a `left join lines` keeps the orders without a line, and `sum(orders.amount)`
  adds each once. A binding proves this again from its values. With 0 and 100 the
  lines from 1 to 99 pass and an order would count once for each, so the binding is
  `PIE-R1004` `slot_value_out_of_range`, as `check` refuses a query with these two
  numbers (PIE-S2333). Compile that query by itself for such values.
- When a column chooses among constants or None, as in `open = 1 if qty > 0 else 0`,
  keep the 0 in a branch or fallback if a later `sum` adds the column. A `let` naming
  a choice of constants follows the same rule. The proof that the `sum` adds no
  row twice may rely on a row with 0 adding nothing (see
  [Through a table](language.md#through-a-table)). Another number there is `PIE-R1004`
  `slot_value_out_of_range`. This holds even without a JOIN and includes a filtered sum such as
  `sum(row.open for row in group if row.active)`. The filter itself adds no value.
  The `1` and a 0 selected on its own (`open = 0`) can change.
  So can the 0 beside a field value, as in `qty if qty > 0 else 0`,
  unless the field can be fixed to None. For example, after `where qty is None`,
  `qty if active else 0` shows only None or 0. The binding check also keeps the 0 if it finds
  a written `None` in the value beside it, even through earlier tables. It can keep a 0
  that the proof did not need.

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
  SQLSTATE 22003. An operator over a parameter that is `None` gives `None`,
  whatever range the other values would give, so `low - high` with
  `low = None` takes each `high`.
- On MySQL a `concat` or a `replace` that reads a parameter gives up to 16,383
  characters, or 16,777,216 where the rest of the call already needs more, a text
  parameter counted as one character: `concat(lpad(code, 20000, "0"), suffix)` takes
  every `suffix` of up to 16,757,216 characters. A value that could give more is
  `PIE-R1004` `slot_value_out_of_range`. With the longer result the server's
  `max_allowed_packet` must be 16 MiB or more, or the attempt fails before the query
  runs.
- Every binding derives the query again and checks that its SQL text is the
  template's, as it is for each value that these checks accept. A binding that
  fails a check which no value decides is a defect of Pietto to report:
  `PIE-R1004` with an
  [`internal_<label>`](spec/diagnostics.md#detail-words), such as
  `internal_binding_template_bytes`.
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
  through other modules, those that declare the [models](language.md#models-paths-and-measures)
  it reads included, and of the query's own module. The text is in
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
  attempt; on `duckdb_arrow` and `sqlite_file` the premise is None. No SQL text enters through a bundle: bytes that are not a bundle,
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
  wheel's build recorded while the extension, its marker
  `pietto/_native.marker` and every `.py` file of the package have the bytes
  that the wheel's `RECORD` lists, and otherwise a digest of these files, so
  a change of any of them, which includes every Pietto release, refuses
  earlier records. The other installed files, such as the license texts, do
  not count. Where the installed extension is a symbolic link, as uv's
  `--link-mode symlink` makes it, the files beside its target count.
  Export the bundle again from the project with the new code, or keep the
  environment that built it to run it; there is no migration and no
  compatibility between versions, and no promise that a version's bundle or
  job loads on every supported installation of that version.

## Repeated calls and invalidation

A `CompiledQuery` can be executed any number of times, one call after another.
Each `execute()` binds the query afresh and is a new attempt; the calls share
only the immutable compiled query. Values, access, role, premise, limits and
isolation come from that call, and each attempt qualifies the sources and meets
the server's privilege checks itself. A refused call creates nothing and changes
nothing, and a failed attempt does not affect the next one. Pietto caches no
binding, request, qualification, accepted bundle or failure.

A query needs the SELECT privilege on each column that its SQL names, also in a
let that it reads only through `exists`. A source that `exists` names directly
needs it on the table or on at least one of its columns. PostgreSQL shows its
catalog to every user, so without a column's privilege it refuses the statement
during the attempt (SQLSTATE `42501`), reported as `PIE-R3003`. MySQL refuses it
with SQLSTATE `42000`, reported as `PIE-R3003` too.

On MySQL a query also needs a privilege on each table as a whole, because each
attempt reads the table's definition with `SHOW CREATE TABLE`. SELECT on the table
is enough for both. [MySQL rows](#mysql-rows) names a narrower grant and the grants
of the route itself. A user with privileges on columns alone is refused as the
attempt opens, with the same code and SQLSTATE. A table on which the user has no
privilege is `PIE-R2007` `source_relation_missing`. A privilege such as SHOW VIEW
or DELETE on the table shows none of its columns: then a column that the query
reads and on which the user has no privilege is `source_column_missing`, and a
table of which the user sees no column is `source_relation_missing`.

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
| The installed extension, its marker, a `.py` file of the package or their rows in `RECORD`, including any upgrade | `PIE-R1005` for every query compiled or loaded before; it works again when the code is restored. | The old records: `PIE-R1005`. The old bytes relabeled with the new compatibility: `PIE-R1008`. |
| The bundle bytes | Nothing for a query already loaded; it keeps what it loaded. | Changed bytes under the old pin: `PIE-R1007`. Under a new pin and the old producer: `PIE-R1008`. |
| The project's source files or contract | Nothing for a query already compiled: it is a snapshot, and the edits take effect with the next `compile_query`. | A new export has another producer and pin; records of two exports mixed together are refused (`PIE-R1007`, `PIE-R1008`). A change only to comments, to formatting, to modules that the query's module does not import, or to how the contract describes sources the query does not read keeps the producer and pin, so that query's bundle and saved jobs stay valid. |

## Bounded Collect and Unnest

`compile_query` and `load_bundle` prepare the admitted PostgreSQL collection
shapes without connecting. `execute(..., route="postgres_rows")` supports
parallel Collect fields with Int, Bool, finite Text, finite Float, Decimal,
Date, Timestamp and UUID children. One CROSS, INNER or LEFT Unnest can expand
one collection while the result retains another collection, in the selected
query or in a table or query that it reads. Named and imported producers,
ordinary JOIN carry, scalar filtering and header parameters preserve the whole
nested field. Grouped child producers are admitted; a collection itself is
never a scalar grouping, comparison or ordering key. The public live path uses
the compiled graph, as does a loaded bundle.

Each collection keeps its child's authored ordering, which
[has no ties that could change it](language.md#rows-that-tie-in-an-order). A missing outer-JOIN container is `None`, distinct
from an empty `[]`. Float keeps binary64 bits; Decimal keeps its precision and
scale, using decimal128 or decimal256 as needed. Date stays within
1000-01-01..9999-12-31, Timestamp is timezone-free civil microseconds, and UUID
keeps its exact 16 bytes. An `Instant` column, which no collection holds, is Arrow
`timestamp[us, tz=UTC]`, in Python a `datetime.datetime` with its time zone. Pietto's own PostgreSQL sessions set and verify
`extra_float_digits=1` and the `ISO` style of dates, including existing flat requests; on `postgres_rows` and
`postgres_adbc` the order of day and month stays the server's ([PostgreSQL views](#postgresql-views)).

A list may hold any number of elements, and a table any number of rows. Before the
statement the attempt checks `server_encoding = UTF8` and counts nothing; what bounds a
result with lists is what arrives:

| Bound | What it bounds |
| --- | --- |
| `batch_bytes`, 1 MiB by default and at most 8 MiB | one row with its lists: the bytes that the server sends for it, and those of the Arrow batch that it makes, each at most `batch_bytes`. The server states the length of a row before it sends it, so a longer row is refused before it is read |
| 1,048,576 elements | the lists of all rows of the attempt together, counted as they arrive. An element with several fields counts once |
| `max_rows` | the rows of the result, not the elements |
| `max_bytes` | the Arrow bytes of all batches |

Past one of the first two the attempt fails with `PIE-R3004` `collection_limit_exceeded`,
and the message holds the numbers:

```text
a row of the result holds 2,300,416 bytes, more than batch_bytes (1,048,576): raise batch_bytes
in ExecutionLimits, up to 8 MiB, or collect fewer rows
```

For a row of more than 8 MiB, which no `batch_bytes` lets through, it names the ways that are
left: collect fewer rows, or read the elements as rows of a query of their own.

A batch ends before the row that would take it past `batch_bytes`, so it can have fewer rows
than `batch_rows`, and the rows before a refused one still arrive; no list is split across
batches, and none is cut. Read longer lists flat,
one row for each element. PostgreSQL itself makes no value of more than 1 GB: a list that
reaches this limit on the server fails with `PIE-R3003` and the same `detail`. The SQLSTATE is
54000, or XX000 where the list fits and only its text, in which it is sent, does not: a
quotation mark or a backslash in an element takes two bytes there.

The server sends the rows of a result with lists while you read them, and Pietto holds the
batch that it makes and at most one row more, never the whole result as for a flat one. This
has four effects:

- The statement has the time that is left of `seconds`, not at most 10 seconds, and your own
  work between two batches is part of it. The catalog reads and the
  [checks of the data](#premise-verification) before it keep the 10 seconds. The deadline and
  `cancel()` reach it there too, and
  [close the connection](#when-a-deadline-or-a-cancel-ends-an-attempt) if you do not read on
  within 1.5 seconds.
- The server looks once a second whether your program is still there
  (`client_connection_check_interval`), and ends the statement of one that is gone. A server on
  Windows cannot look: there it ends when it next sends, or with the time that was left.
- An error that the server meets late, such as a division by zero, comes after the batches that
  were complete by then.
- Closing the handle early cancels the statement, and `transaction` is `ROLLBACK_ACK` as after
  any early stop. A server that does not end it within 1.5 seconds loses the connection, and
  `transaction` is `UNKNOWN`.

A query can read a list in any relation below it, also in one that it reads by `any`, `in` or
`scalar`, such as `any(o.k == k and o.n > 1 for o in counted)` over a query with
`n = len(orders.items)`. A list that nothing reads [is not in the
SQL](language.md#columns-that-nothing-reads). A result without a list, such as that of an
`unnest`, is bounded as any flat result.

On `duckdb_arrow` a query of a DuckDB project returns the same collections, with
the same Arrow types, nullability and values, and an Unnest runs there too. Only a
flat `matches`, and a `/` or `%` by anything but a written number, such as `a / b`, can
differ: it is not nullable there where its operands are not, and nullable on `postgres_rows`. That route bounds a
list in its own way: DuckDB runs in this process and hands over Arrow
columns, so no wire row can grow past a buffer, the rows of each source are
[examined and counted when they are captured](spec/duckdb-arrow-route-v1.md#execute-api),
and the bytes of a batch are known before Pietto passes it on. `max_rows` and
`batch_rows` count top-level rows, and `max_bytes` and `batch_bytes` count each
child value and list offset with the rest: a batch past one of them fails the
attempt with `PIE-R3004`, and no list is cut. So one row with its lists must fit in
`batch_bytes`, at most 8 MiB: lower `batch_rows` or raise `batch_bytes`, and read
longer lists flat, one row for each child. Lists that need more memory than a
quarter of `memory_bytes` at one time fail the attempt before its statement, with
`PIE-R3003` `memory_limit_exceeded`
([collected lists](spec/duckdb-arrow-route-v1.md#collected-lists)).

`postgres_rows` and `duckdb_arrow` are the routes of a collection. `postgres_adbc` refuses
one before a connection with `PIE-R1003` `collection_route_not_admitted`; only
[`check()`](#data-checks), which returns none, runs a rule that reads one there. A
MySQL project
refuses every Collect read and Unnest when it is compiled (`PIE-B1003`
`collect_not_admitted` and `unnest_not_admitted`; from
`compile_query`, a `CompileRejected` that carries them), so `mysql_rows`
never runs one, and a PostgreSQL query given to `mysql_rows` is `PIE-R1003`
`route_dialect_mismatch`, as any query compiled for another dialect is.
SQLite projects refuse a Collect read as a query shape they do
not admit (`PIE-B1003` `query_shape_not_admitted`).
There is one collection layer: collecting a let whose field is itself
collected is PIE-S2803, so no result holds a list inside a list. Ordinary
`save(..., route="postgres_rows")` preserves admitted
nested results in the existing workspace, including final-flat Unnest.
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

<a id="declared-key-verification"></a>

## Premise verification

A shape declares facts of the stored data, and the compiler never reads the
data: a field without `None` holds no NULL, and no two rows are equal in a
`unique(...)` key. SQL that relies on a fact that does not hold gives a wrong
result without an error. An emission contract declares one fact more, the
[collation](project-package.md#text-collation) of each `Text` column. On `postgres_rows`, `postgres_adbc` and `mysql_rows`
each attempt therefore verifies, as it opens, the facts that its statement
relies on: each field that the statement reads and that is never `None`,
each key that a proof of the compiler uses, such as the key that keeps a JOIN
from repeating the rows of a `sum`, also [a JOIN behind a table or an earlier
query](language.md#each-stored-row-once), or the one by which a path of a
[model](language.md#models-paths-and-measures) reaches one row, and the collation of each `Text` field that
the statement compares, orders or groups, or gives to `lower`, `upper` or
`matches`. A field that the statement does not read, a key that no proof
uses and the collation of a field that is only shown are not verified.
`pietto emit-sql --kind check` prints statements that check the same facts for
SQL that you run yourself, and [`check()`](#data-checks) runs them.

The contract also states where the data is. Before those facts, each attempt
compares each source with the database's catalog: its relation
(`source_relation_missing`), each column that the statement reads
(`source_column_missing`), and that column's type
(`source_column_type_mismatch`), which must be one that the contract's
`storage` describes by the table of
[column types](spec/contract-snapshot-v1.md#types). So a contract that no
longer fits the database, as after a renamed column, is refused before the
statement runs, with the words of
[`pietto contract check`](spec/contract-snapshot-v1.md#check), which finds the
same in a snapshot, for every field at once.

The deployment premise's `verify` says how:

| `verify` | What the attempt does |
| --- | --- |
| `"catalog"` (default) | It reads the database's catalog. A fact that the catalog does not prove is refused: `source_null_unproven` or `source_key_unproven`. No data is read. |
| `"data"` | It reads the catalog, and then the data for each fact that the catalog left. One that does not hold is refused: `source_null_found` or `source_key_duplicate`. |
| `"trust"` | The declarations are yours to keep. The attempt still checks for missing relations and columns that the statement reads, and checks the type of a `Timestamp`, `Instant`, `UUID`, `pg_char` or `enum` field and of a PostgreSQL `char(n)` column. For an [enum](project-package.md#enum-storages) it checks the ordered labels, including whether MySQL distinguishes them under the column's collation. |

Except under `"trust"`, the attempt first converts one time in each [time
zone](language.md#time-zone-sql) that the statement names, as `local(i, "Europe/Paris")` does. A
server without the rules of one is refused with `PIE-R2006` `time_zone_missing`, and
`failure.field` is the name of the zone. Under `"trust"`, and in a rule of [`check()`](#data-checks), the
statement itself fails, with `PIE-R3003` and the same word.

A refusal of a fact, a relation or a column is `PIE-R2007`, before any batch. The
[failure](#errors) names the relation and the field or key.

A column that nobody reads stops nothing, whatever its type, its collation or its
declaration: the table of a query that selects `film_id` and `title` may also have a
domain, an array and a `tsvector`, and a drifted type of `rating` stops only the
queries that read `rating`. A column is read when the statement names it, in a filter
or an `order by` as well as in the `select`, and when a view below the query filters
by it or computes with it. A view that only hands a column on, as `select *` does,
reads it for the queries that read it there. The same holds, by the column's name, for
each partition and inheritance child, and for a virtual generated column, except that a
view whose text names one always reads it, and that MySQL may read an [indexed generated
column](#mysql-generated-columns) that nobody names. The relation as a whole is checked as
before: its kind, its owner, its [row security](#row-security) and what a
[PostgreSQL view](#postgresql-views) calls, read or not.

To fix a stale contract, give the table the column that the contract states, or
correct what no longer fits:

| The column has | Correct |
| --- | --- |
| Another name | The field's `column` in the contract. A draft finds a column by the field's name and never guesses a rename. |
| A type that another storage of the same field type describes, such as another `varchar` length | The field's `storage`: `pietto contract draft --replace NAME` drafts the entry of the source `NAME` again. |
| Another precision or scale, or a type of another field type | The field's type in the shape, such as `Decimal(12, 2)` for a `numeric(12, 2)`, and then the entry with `--replace NAME`. |
| No digits, as a PostgreSQL `numeric` without precision and scale, or more than 65 | `Decimal(p, s)` in the shape with the digits that its values have, which [the SQL checks](project-package.md#numeric-without-digits), and then the entry with `--replace NAME`. |
| Other labels of an [enum](project-package.md#enum-storages), or another order of them (`source_enum_labels_mismatch`) | The `enum` of the module in the order of the database, and then the entry with `--replace NAME`. |
| A MySQL `ENUM` whose collation takes two of its labels for one, such as `ok` and `OK` (`source_column_type_mismatch`) | Choose a collation that distinguishes every label, such as `utf8mb4_0900_bin`. A case-sensitive collation alone gives no such guarantee. |
| A type that no storage describes, such as an array | The column's type, or leave the column out of the query, which then reads the table; on PostgreSQL a type that the server brings can also be read through a [view](#postgresql-views) that casts it. `verify="trust"` refuses most types without a storage as well (`PIE-R3005` `result_metadata_mismatch` or `PIE-R2007` `source_type_not_admitted`). |

A draft leaves out a field whose column it does not find or cannot describe, and
a contract without a field of the shape does not compile
(`contract_fields_mismatch`): read the draft's `review` before `--write`
replaces an entry.

To fix a fact, make the declaration true or the
catalog prove it: declare the field with `None` or take the key out of the
shape, or add the constraint to the table (on PostgreSQL also `VALIDATE` it);
or, with `execute()` or `check()`, pass `verify="data"`. A collation is a fact of the
catalog alone, so both `"catalog"` and `"data"` refuse another one than the
contract declares, `source_collation_mismatch`, before the relation's other
facts: declare the column's own collation in the contract, as
`pietto contract draft` writes it.

- **What a catalog proves.** On PostgreSQL a column holds no NULL when a
  validated NOT NULL constraint names it, as each column of a primary key has;
  one that is `NOT VALID` proves nothing. A view's column is proven when it is
  a plain reference to a proven column of a table or of another such view, and
  not when an expression, a `UNION ALL`, a WITH query, a group or the side of an outer
  JOIN that may be missing gives it. A key is proven by a valid
  unique index of the table over columns that the key has, without a predicate
  or an expression; its `INCLUDE` columns do not count. A table with
  inheritance children needs each child's constraint for a column, and its
  indexes prove no key, since they do not cover the children's rows; the index
  of a partitioned table covers its partitions. On MySQL a column holds no NULL
  when `information_schema` says `IS_NULLABLE` is `NO` for a table or a [plain projection](#mysql-views) of one. A
  key is proven by a unique index of the table over whole columns that the key
  has, not by a prefix or an expression. A `Float` key is never proven there.
  On neither server does a view prove a key, nor does a materialized view, whatever
  its indexes: use `verify="data"`, or read the
  table. A catalog says what its server enforces. Rows that were loaded with
  the enforcement switched off, such as those of a deferrable PostgreSQL key
  under `session_replication_role = replica` or of a MySQL key under
  `unique_checks = 0`, can break a key that every mode takes as proven; the
  statements of `emit-sql --kind check` find them.
- **What proves a collation.** On MySQL `information_schema` names the column's
  own, and it is the declared one. On PostgreSQL it is the declared one too, a name
  of the schema `pg_catalog`: `POSIX` does not prove `C`, nor `en_US` the rule of
  `en_US.utf8`, as PostgreSQL refuses to compare two such columns with each other.
  A column with the collation `default` has the rule of its database, so there
  each name with the same provider, locale and ICU rules holds, and `default` does
  in every database: in one with the locale `en_US.utf8` or `en_US.UTF-8` the
  contract declares `en_US.utf8`, `en_US` or `default`, and `C` is refused.
  A nondeterministic collation has none: the PostgreSQL routes refuse a query that
  reads such a column in every mode, with the same word and the column in the failure.
  Where a view below the query compares or sorts by the column, the failure names the
  view alone: give the column a collation of `pg_catalog`, or leave it out of the query and
  of what the view computes, and [nobody reads it](#premise-verification).
- **How the data is read.** One statement per source counts the NULLs of its
  fields, `SELECT count(*) FILTER (WHERE "a" IS NULL), ... FROM
  "schema"."relation"`, and on MySQL ``COUNT(CASE WHEN `a` IS NULL THEN 1
  END)``. One statement per key looks for two equal rows: `SELECT 1 FROM
  "schema"."relation" WHERE ("k1" IS NOT NULL) AND ("k2" IS NOT NULL) GROUP
  BY "k1" COLLATE "C", "k2" HAVING (count(*) > 1) LIMIT 1`, with `COLLATE
  "C"` on `Text` fields only. On `mysql_rows` it is ```SELECT /*+
  MAX_EXECUTION_TIME(n)
  SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
  SQL_BIG_RESULT 1 AS `` FROM `schema`.`relation` WHERE
  (`k1` IS NOT NULL) AND (`k2` IS NOT NULL) GROUP BY `k1` COLLATE
  utf8mb4_0900_bin, CASE WHEN `k2` = 0 THEN 0e0 ELSE `k2` END HAVING
  (count(*) > 1) LIMIT 1```, with `COLLATE utf8mb4_0900_bin` on `Text` fields
  and the `CASE` on `Float` fields, since MySQL can group `-0.0` apart from
  `0.0` beside a wide key or in a `MEMORY` temporary table. When it finds two,
  one more statement counts such key values for `failure.count`, which is
  `None` when that count fails. `n` is the attempt's time left in milliseconds,
  rounded up and at most 10,000, so the server ends the statement itself by the
  deadline or after 10 seconds, also when the client has stopped reading;
  `SQL_BIG_RESULT` makes MySQL group by sorting, which on a large relation is
  much faster than its default temporary table. MySQL warns where a key column
  has the name of an output, so the `1` has the empty name, as no column can.
  Equality is Pietto's `==`: a row with a NULL in the key takes no part, `Text`
  compares by its bytes (`'a'` differs from `'A'` and from `'a '`), and a
  `Float` `-0.0` equals `0.0`. PostgreSQL also groups `NaN` with `NaN`, so two
  `NaN` rows are refused, values outside the `finite_float` domain that the
  source already promises.
- **Order.** The verification is the last step of opening, on the attempt's own
  connection in its READ ONLY transaction, so it and the statement read one
  snapshot of the data. It takes the relations in the compiled query's source
  order, and in each the collations, the fields in the shape's order and then the
  keys; the first that fails ends the attempt. The columns' names and types come
  earlier, in the reads that qualify the sources, in the same order. Two sources
  of one relation are verified together, and keys over the same columns once. `check()`
  verifies the facts of each rule just before that rule's statement instead, each
  fact once in the attempt, and one that fails ends only the rules that rely on it.
- **Bounds.** A statement of the verification that the 10 second statement
  limit ends is `PIE-R3002`, one that the attempt's deadline ends `PIE-R3001`,
  and a server error, such as a role without `SELECT` on a key column,
  `PIE-R3003`, as for any statement. On `mysql_rows` one that its own limit
  ends, with MySQL's error 3024, is `PIE-R3002` too, while the statement itself stays
  `PIE-R3003` with it, and its detail is `statement_time_limit_exceeded`. The client
  waits 15 seconds for the first, so that the server ends it and the connection
  stays usable, and 10 seconds for the statement, `read_wait_limit_exceeded`.
  Its rows count under `max_bytes` with the qualifying reads.
- **Locks.** On `mysql_rows` under `serializable`, InnoDB holds a shared
  lock on every row that `verify="data"` reads until the attempt's transaction
  ends, READ ONLY as it is, so a writer to those rows waits for the attempt, up
  to its `innodb_lock_wait_timeout` (50 seconds by default). `stable` takes no
  lock.
- **Cost.** `"catalog"` adds at most three catalog reads for each relation. The
  columns' types add one for each source on PostgreSQL, in every mode, and
  none on MySQL.
  `"data"` reads every row of a relation, or every row that its
  view gives, once for its fields and once for each key that the catalog left.
  On PostgreSQL 18.6 with a container's default settings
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
- **Scope.** What an attempt verified holds for its own snapshot: it is never
  cached, saved or made compiled evidence, and `premise_compliance` stays
  `NOT_INDEPENDENTLY_VERIFIED`. Domains and the contract's other promises are
  not verified. `save`, `save_recoverable`, `recover` and `relay_live` take
  `"catalog"` and `"trust"` only (see [Saved-result API](#saved-result-api)).
  `duckdb_arrow` and `sqlite_file` take no premise and always check the data:
  the fields that the statement reads and the keys on which it relies ([DuckDB](spec/duckdb-arrow-route-v1.md#declared-keys),
  [SQLite](spec/sqlite-project-v1.md#attempt)).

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
`customers` and the orders `(10, 1, 5)` and `(11, 2, 7)`, an attempt with
`verify="trust"` returns `north` with `total` 10, the order of customer 1
counted twice, and `south` with 7. The default refuses it with
`source_key_unproven`, since `customers` has no unique key on `cid`, and
`verify="data"` finds the rows:

```python
premise = PostgresDeploymentPremise(schemas=("shop", "pg_catalog"), verify="data")
try:
    with execute(query, route="postgres_rows", access=access, premise=premise) as result:
        batches = list(result)
except AttemptFailed as error:
    assert error.failure.code == "PIE-R2007"
    assert error.failure.detail == "source_key_duplicate"
    assert error.failure.relation == ("shop", "customers")
    assert error.failure.key_fields == ("cid",)
    assert error.failure.count == 1
    assert error.outcome.primary == error.failure
```

### PostgreSQL views

`postgres_rows` and `postgres_adbc` read a view when what it computes follows from its rows
alone. `big_orders` below runs over a view with two JOINs, a group and a `sum`:

```sql
CREATE VIEW shop.orders_total AS
SELECT o.id, c.name, sum(l.price * l.qty)::numeric(12, 2) AS total
FROM shop.orders o
JOIN shop.customers c ON c.id = o.customer_id
JOIN shop.lines l ON l.order_id = o.id
GROUP BY o.id, c.name;
```

```pietto
shape OrderTotal:
    id: Int | None
    name: Text | None
    total: Decimal(12, 2) | None

source orders_total: OrderTotal = postgres.table("orders_total")

query big_orders:
    from orders_total
    where total > 1000
    select id, name, total
```

Before the statement runs, the route reads the stored query of the view, and that of each view
below it, from PostgreSQL's catalog. No list of functions decides, but what the catalog says of
each function, operator, type and collation in it, wherever it stands: in a filter, a sort, a
frame, a WITH query or an output that nobody reads.

| A view that | What the route says (`detail`) | What to do |
| --- | --- | --- |
| calls a function, an operator or an aggregate that is not PostgreSQL's own, one of an extension included, computes with a type of yours that is no enum, such as a domain, or with an enum that a cast of yours turns into `json` or `text`, or uses a collation (`COLLATE`) or a text search configuration of yours | `view_call_not_admitted` | read the tables below the view, or write the calculation in Pietto |
| calls a `volatile` function, `random()`, `nextval()`, `clock_timestamp()` or `gen_random_uuid()`, or `statement_timestamp()`, which each statement of an attempt answers otherwise | `view_call_not_admitted` | store the rows in a table or a materialized view |
| calls a function that reads the server and not the rows: `current_setting()`, `version()`, `current_database()`, `table_to_xml()`, each `stable` function with a name in `pg_...` or `has_...`, and a value of a type such as `regclass` | `view_call_not_admitted` | read the tables below the view |
| calls a text search function without a configuration, such as `to_tsvector(body)` or `body @@ 'word'`, whose answer follows the server's `default_text_search_config` | `view_call_not_admitted` | name it: `to_tsvector('english', body)`. A configuration that comes from a column is refused as well |
| holds `FOR UPDATE`, `TABLESAMPLE`, `XMLTABLE`, `JSON_TABLE`, an SQL/JSON form such as `JSON_OBJECT(...)`, `CYCLE`, a whole row or a system column, or calls a function of several rows other than `generate_series` and `unnest` | `view_expression_not_admitted` | read the tables below the view |

`failure.function` names the function or the operator, and the text of the error the view that
holds it, which may be one below the view that the query reads:

```text
PIE-R2007 SOURCE_QUALIFICATION: view shop.orders_v calls shop.twice(integer), which is
not PostgreSQL's own, so Pietto cannot tell what it does: read the tables below the view,
or write the calculation in Pietto (detail=view_call_not_admitted,
relation="shop"."orders_v", function="shop.twice(integer)", phase=admission,
cause=ExecutionError)
```

- **A view that may choose its rows is scanned once.** Two scans of a view with `LIMIT`, `OFFSET`,
  `DISTINCT ON`, a window function, `ARRAY(SELECT ...)` or an aggregate that follows the order of its
  rows, such as `string_agg`, `array_agg` or the `sum` of a `double precision`, may give two answers:
  PostgreSQL need not take the same ones of equal rows twice, and a scan of a large table begins where the
  last one stood. The `LIMIT` of an `EXISTS` chooses nothing, and neither does an aggregate that sorts by its own
  values, as `string_agg(name, ', ' ORDER BY name)` or `array_agg(DISTINCT id)`. A statement that may scan such a view, or a view over one, more than once is refused with
  `view_read_twice_not_admitted`:

  | The statement | What to do |
  | --- | --- |
  | reads the view twice | read it in a query of its own, and read that query twice: Pietto's SQL then names the view once, and PostgreSQL stores its rows |
  | reads the view in an `any`, an `in`, an `exists`, a `scalar` or as the parent of a rule `references`, also through queries that nothing else reads: PostgreSQL copies such a subquery to each place that names its value, and may run it by two plans | join the view, or store its rows in a table or a materialized view |
  | reads two views over one such view | store the rows of that one |
  | names a column of a view that its select list computes by a subquery with the `LIMIT` or its like, as `(SELECT s.word FROM shop.status s WHERE s.id = o.id LIMIT 1) AS word`: PostgreSQL runs the subquery anew for each place that names `word` | store the rows, or put that query into a WITH query of the view, `WITH r AS (SELECT ...) SELECT * FROM r`: PostgreSQL then computes each value once, where the view itself names it once |
  | reads a view over a table with partitions or inheritance children, whose condition has the form in an `EXISTS` that is no join, as `WHERE paid OR EXISTS (SELECT 1 FROM shop.latest l WHERE l.id = o.id)`: PostgreSQL has two plans for it, and each partition takes one | write the condition with `IN`, or store the rows of the view |

  Where the statement joins the view with another relation, PostgreSQL may run the one scan again for
  each row of the other; where the view has the form in a subquery of a condition or beside a JOIN of its
  own, each parallel worker may run it for itself. One process finds the rows in one order each time, but
  parallel workers do not, so the attempt runs such a statement without them. A `LIMIT` right in an
  `EXISTS`, and an array of which only `= ANY` or `<> ALL` reads the elements, choose nothing.
- **`verify="data"` reads the view before the statement does.** What it finds in a view that may
  choose its rows says nothing of the rows that the statement gets, so it is refused as a second read,
  where the catalog leaves something to test. Store the rows in a table or a materialized view, or
  declare what the query needs so that nothing is left: the fields with `| None`, and no key. In a
  [`check()`](#data-checks) rule over such a view the count and the sample rows are two reads.
- **A materialized view is read as a table.** What its query calls does not matter, since its rows
  are stored. One that was created `WITH NO DATA` and never refreshed ends the attempt with
  `PIE-R3003` `source_view_rows_missing`. PostgreSQL locks no materialized view before a snapshot, so a
  `REFRESH` while an attempt opens is `source_relation_conflict`, also of one below a view
  ([Locks](#locks)); `REFRESH ... CONCURRENTLY` disturbs no attempt.
- **A virtual generated column** that the query or a view reads follows the same rules.
- **Times are those of UTC.** Both routes set the session's time zone to UTC, so `ts::date`,
  `date_trunc('day', ts)` and `to_char(ts, ...)` over a `timestamptz` give the day in UTC, whatever zone
  the server has. `now()` and `current_date` are those of the attempt.
- **Other settings are the server's.** A cast such as `day::date` of a text reads `06/01/2024` in the order
  of day and month that `DateStyle` has for the database and the role, as every other client does. So hold
  the names of `TM` and the signs of `L`, `D` and `G` in `to_char`, and the text of an `interval`, a `bytea`
  and a `money`. The routes set two: a date and a time become a text in the `ISO` style, and a
  `double precision` with as many digits as tell it from every other (`extra_float_digits=1`).
- **`save_recoverable` and `recover`** read a source again for each page, and `recover` in another
  transaction. They refuse a view that may choose its rows (`view_read_twice_not_admitted`) and one that
  calls a function which PostgreSQL does not declare `immutable`, such as `now()` or `date_trunc` over a
  `timestamptz`, or casts by one, as from a text to a date, whose `'today'` is another day tomorrow
  (`view_call_not_admitted`). `recover` compares the roles too. Where since the save a membership, the
  name, `SUPERUSER`, `INHERIT` or `BYPASSRLS` has changed of the reader, of the owner of a relation that
  the query reads, or of a role that one of them belongs to, it ends with `PIE-R1009`
  `recovery_source_mismatch`, even if the rows are the same: start a new job. An owner that is no
  superuser gets a membership with each login that it creates.
- **Bounds.** The sources and what their views and policies read may be 128 relations, such as one table
  with 127 partitions or inheritance children, each of at most 1,024 columns, a view's stored query
  262,144 values that nest 256 deep, and all catalog rows 8 MiB. The roles may be 128 in 64 levels of
  membership: the reader, the owner of each of these relations, and every role that one of them belongs
  to, directly or through another. Past one of these the attempt ends with `PIE-R3004`
  `source_resource_limit_exceeded`. The word is `resource_limit_exceeded` where a smaller
  `limits.max_bytes` ends the check, and on `postgres_adbc` for a relation with more columns. A relation
  may lie 64 levels below its source; one level more ends the attempt with `PIE-R2007`
  `view_cycle_found`, although there is no cycle. Each relation is judged once for the same columns,
  however many sources and views read them, and the levels below it do not count a second time. A view
  that joins eight WITH queries of 40 columns each has 72,000 values, and its check took 0.2 s on
  PostgreSQL 18.7. `limits.seconds` and `cancel()` hold for the check too.
- **An owner in many roles.** PostgreSQL makes a role with `CREATEROLE` that is no superuser, such as
  the administrator of a hosted server, a member of each role that it creates, and only a superuser can
  take it out again. With 128 such roles no attempt reads its tables and views any more. Give them to a
  role that belongs to no other. The old owner, here `dba`, which owns the schema too, can do this:

  ```sql
  CREATE ROLE app_owner;
  GRANT app_owner TO dba;                   -- ALTER ... OWNER TO asks for this
  GRANT CREATE ON SCHEMA app TO app_owner;  -- and for this
  ALTER TABLE app.orders OWNER TO app_owner;
  ALTER VIEW app.orders_v OWNER TO app_owner;
  ```

  By the first grant `dba` keeps the rights of an owner. If the reader belongs to too many roles, let
  another login read. Each role takes two reads of the catalog: with 126 of them and a server 10 ms away
  an attempt took 3.8 s on `postgres_rows` and 7.5 s on `postgres_adbc`, and 0.5 s and 0.9 s without them.

### Row security

A PostgreSQL table with row security gives each role other rows. So the contract names the role that
reads such a source, in the source's `premises`:

```json
{"key": "row_security", "scope": "source", "value": "app_reader"}
```

```sql
ALTER TABLE app.orders ENABLE ROW LEVEL SECURITY;
CREATE POLICY mine ON app.orders USING (who = current_user);
```

A query over `app.orders`, of whose ten rows five are `app_reader`'s, gives `app_reader` these five.

- **The role of the contract reads, and no other.** The route compares it with the role of the
  connection before the first row and refuses another one (`PIE-R2007`
  `source_row_security_role_mismatch`). A source without the premise is refused where its table, or
  a table below its view, has row security (`source_row_security_not_admitted`), also for a role that no
  policy binds, and beside another source over the same table that has the premise. The premise holds for
  the source's [registration](#recoverable-saves) too.
- **`outcome.row_security` says whose rows the attempt saw**, with one `RowSecurity` for each such
  table and each role that reads it: `relation`, `role`, `policies_of` and `active`. A view applies the
  policies of its owner, and one `WITH (security_invoker = on)` those of the caller: `policies_of` names
  the role. `active` is False where that role reads past the policies: the owner of the table without
  `FORCE ROW LEVEL SECURITY`, a role with `BYPASSRLS`, a superuser. A view that tests `current_user`
  itself needs no premise and is listed too, with `policies_of` None. A saved run keeps the list, and
  `inspect_job()` shows it. The list is what the check found: a right that a role gets or loses while the
  attempt runs is [not noticed](#what-an-attempt-does-not-notice).
- **A policy is judged as a view is.** A policy that holds for the role may compute what a
  [PostgreSQL view](#postgresql-views) may, and read other tables in a subquery, for which PostgreSQL
  asks the same role for `SELECT`; their own row security counts as well. A policy that calls a function
  of yours, such as Supabase's `auth.uid()`, a volatile one, or one that reads the server, such as
  `current_setting()` or `session_user`, is refused by name (`policy_call_not_admitted`). A direct
  connection carries no login of your web application, so such a policy would show an empty table that
  looks right. Read the table as a role that the policy does not bind, `service_role` there, or write the
  policy with `current_user`.
- **A policy that chooses rows is judged as a view that does.** Where a policy's subquery holds `LIMIT`
  or one of [its like](#postgresql-views), itself or in a view that it reads, a statement may read the
  table once. A second read, `verify="data"` and a recoverable save are refused
  (`view_read_twice_not_admitted`), and so is the form in an `EXISTS` on a table with partitions.
- **The premise names each schema that a policy reads.** Where a policy reads `private.members`,
  `schemas` holds `"private"` too. The error of a missing one names the policy and the table
  (`premise_scope_mismatch`).
- **A policy may not need itself.** Where the policies of a table read the table again, itself or by a
  view of a role whom a policy with a subquery binds, in `USING` or in `WITH CHECK`, PostgreSQL ends each
  query with an infinite recursion, and Pietto refuses it first (`view_cycle_found`).
- **A role without a policy is refused.** PostgreSQL shows no row at all to a role for which row security
  is active and no permissive policy for `SELECT` holds, which looks like an empty table. The attempt
  ends with `source_row_security_policy_missing`: write a policy for the role, or read the table as a
  role that has one. A policy that holds and hides every row gives an empty result.
- **A partition's own policies do not hold** for a query of its parent, nor do those of an inheritance
  child: PostgreSQL applies the policies of the relation that a query names.
- **Keys hold, references may not.** Hidden rows break no `unique` key and no field without `| None`. The
  row that a `references` rule names may be hidden: a `left join` then gives None on its right side.
  [`check()`](#data-checks) tests the rows that the role sees, and counts a row whose named row is
  hidden as a violation.
- The SQL is the same with and without the premise. In a single file, and where you run the SQL yourself,
  the server applies its policies to the role that runs it.

### MySQL views

`mysql_rows` reads a view when what it computes follows from its rows alone. `big_orders` below runs over
a view with two JOINs, a group and a `sum`:

```sql
CREATE VIEW shop.orders_total AS
SELECT o.id, c.name, SUM(l.price * l.qty) AS total
FROM shop.orders o JOIN shop.customers c ON c.id = o.customer_id JOIN shop.`lines` l ON l.order_id = o.id
GROUP BY o.id, c.name;
```

```text
query big_orders:
    from orders_total
    where total > 1000
    select id, name, total
```

For a `DECIMAL(12,2)` price and a `BIGINT` quantity MySQL gives `total` the type `decimal(53,2)`, so
its field is `Decimal(53, 2) | None`. `pietto contract draft --module` writes such a shape.

Before the statement runs, the route reads the text of the view, and that of each view below it, as
`SHOW CREATE VIEW` prints it. The view may have JOINs, groups, `HAVING`, `DISTINCT`, `ORDER BY`, `LIMIT`,
`WITH`, windows, `UNION`, subqueries, `CASE`, `IN`, `BETWEEN`, `LIKE`, `CAST`, `INTERVAL` and the like, and
call functions of MySQL's own that answer from their arguments. MySQL has no catalog of those, so the
route has a list of 207 names. MySQL prints a function of yours in backquotes, and
`information_schema.VIEW_ROUTINE_USAGE` is the second witness for one.

| A view that | What the route says (`detail`) | What to do |
| --- | --- | --- |
| calls `current_user()` outside a `WHERE`, `HAVING` or JOIN condition | `view_call_not_admitted` | keep the account test in the condition and leave it out of the result |
| calls a stored function | `view_call_not_admitted` | read the tables below the view, or write the calculation in Pietto |
| calls `rand()`, `uuid()`, `uuid_short()`, `random_bytes()` or `sysdate()` | `view_call_not_admitted` | store its rows in a table |
| calls a function that reads the server and not the rows, such as `version()`, `database()` or `get_lock()` | `view_call_not_admitted` | read the tables below the view |
| holds `WITH RECURSIVE`, `WITH ROLLUP`, `INTERSECT`, `EXCEPT`, `LATERAL`, `JSON_TABLE`, `ANY`, `ALL`, `MATCH`, `STRAIGHT_JOIN`, an index hint, a partition or a bit operator | `view_expression_not_admitted` | read the tables below the view |
| reads, on the side of a LEFT JOIN of its own that may have no row and outside the condition of that JOIN, a column that another query computes | `view_computed_column_not_admitted` | give that query a `DISTINCT` or a `LIMIT`, or read the tables below the view |

`failure.function` names the function, and the text of the error the view that holds it, which may be
one below the view that the query reads:

```text
PIE-R2007 SOURCE_QUALIFICATION: view shop.scored calls rand(), which may give another value at
each call: read the tables below the view, or store its rows in a table
(detail=view_call_not_admitted, relation=shop.orders_v, function=rand, cause=ExecutionError)
```

- **A view that may choose its rows is read once.** Two reads of a view with `LIMIT` or a window
  function may give two answers, as MySQL need not take the same ones of equal rows twice. The same holds for
  `group_concat`, `json_arrayagg`, `json_objectagg`, `any_value` and the deviations, for a `sum` or `avg` of
  a `DOUBLE`, and for a group, a `DISTINCT`, a `UNION`, a `min` or a `max` over values of which two may be equal and
  differ: a text whose collation takes `a` and `A` for one, as MySQL's default does, a `DOUBLE` or
  a `FLOAT`, and JSON. A statement for which MySQL reads such a view, or a view over one, more than once is refused with
  `view_read_twice_not_admitted`. This includes two sources that share a view and two paths to it inside
  one source. MySQL merges a plain query into each of its readers, so a query that only
  selects from the view does not help. Give it a `limit` or a `select distinct`, whose rows MySQL
  stores, and read that query twice.
- **A computed column behind an outer JOIN.** MySQL merges a view into the statement and may compute
  `coalesce(x, 0)`, a `CASE`, `x IS NULL`, `CAST(1 AS SIGNED)` or a constant also for a row that has no
  partner, where it is None ([why](language.md#mysql-project-values-behind-an-outer-join)). A statement
  that reads such a column of a view on the side of an outer JOIN that may have no row is refused with
  `view_computed_column_not_admitted`; on the other side, and without an outer JOIN, the column is
  read. JOIN a query that reads the view with a `select distinct` or a `limit`, or create the view with
  `ALGORITHM=TEMPTABLE`. A view with a group, `DISTINCT`, a `LIMIT`, a window or a `UNION` has no such
  column, since MySQL stores its rows first, and a function that is NULL with its argument, such as
  `upper(name)` or `price * 2`, makes none. A subquery among its columns is one.
  `ANY_VALUE` alone does not force MySQL to store the rows.
- **Counting distinct values.** MySQL may count the single result of a subquery once per row or count
  a NULL. A statement with `COUNT(DISTINCT ...)` that reads such a column of a merged view is refused
  with `view_computed_column_not_admitted`. Use a view created with `ALGORITHM=TEMPTABLE`.
- **`verify="data"` reads the view before the statement does.** What it finds in a view that may choose
  its rows, or that calls `now()`, whose time is that of each statement, says nothing of the rows that the
  statement gets. It is refused, where the catalog leaves something to test, with
  `view_read_twice_not_admitted` or `view_call_not_admitted`. Store the rows in a table, or declare what the
  query needs so that nothing is left: the fields with `| None`, and no key. In a
  [`check()`](#data-checks) rule over such a view the count and the sample rows are two reads.
- **`save_recoverable` and `recover`** read a source again for each page. They refuse a view that
  may choose its rows, one that calls `now()` or its like, and one of which the query reads a
  computed column.
- **What a view proves.** A view proves no key. The route accepts `IS_NULLABLE = NO` as proof only for a
  plain selection of columns from one table, possibly through other plain selections. An expression,
  JOIN, group, filter or limit anywhere in that chain ends the proof. A catalog snapshot carries no view
  definition, so `pietto contract draft` treats view columns as nullable. Allow `None` in the field, or
  use `verify="data"` where the route can scan the view twice.
- **Types.** The contract states the type that the catalog gives a column of the view, as `pietto contract
  draft` does. MySQL may send an integer that the view computes in another width, such as `BIGINT` for a `CASE` that
  the catalog calls `INT`; the route takes each and checks the values.
- **The session that made the view.** MySQL keeps its `character_set_client` and `collation_connection` with
  the view, and its columns and constants have that collation, whoever reads it. The first must be `utf8mb4`
  and the second one of the `utf8mb4_` collations, as with the `mysql` client and MySQL's drivers, or the view is
  refused with `view_lexical_context_mismatch`: create or replace it after `SET NAMES utf8mb4`.
  The collation of each `Text` column of the view is a fact that the contract states, as for a table, and
  `pietto contract draft` copies it. One kind of text has the collation of whoever reads the view: what a function makes
  of another value, as `dayname(d)`, `date_format(d, '%M')`, `hex(n)` and `md5(t)` do. A view made under a collation that ignores
  case finds `dayname(d) = 'MONDAY'` for the `mysql` client and not for this route, so it is refused with
  `view_lexical_context_mismatch`. Give the function's result a collation in the view, for example
  `dayname(d) COLLATE utf8mb4_0900_ai_ci`. This also works when two adjacent names such as
  `MondayJanuary` would otherwise be compared with `'Mondayjanuary'`.
  If admission or the first refusal depends on English month or weekday names, the route checks that
  `lc_time_names` is `en_US` on the reading connection. It leaves the setting unchanged.
  Sorting, range comparisons, substring searches and patterns such as `'%Day'` can depend on
  the reader even when the letters agree. For example, `date_format(d, '%Y-%m') > '2024-01'`
  compares digits at the same positions. With `'2024+01'` the order of punctuation can decide
  the answer. A substring can end in a space that changes equality even after `lower` or
  `upper`. A separator in `group_concat` or an escape in a `like` pattern can also change
  which letters the comparison has to match.
  A `CAST(n AS CHAR)` has `utf8mb4_0900_ai_ci` when the view is
  read, whichever collation the catalog names. That changes rows where the catalog names `utf8mb4_0900_bin`, so a
  view with such a cast that was made under that collation is refused in the same way. A column that
  the view itself gives a `COLLATE` can be read and not compared: MySQL takes no comparison of two texts that
  each have one (error 1267, `PIE-R3003`).
- <a id="mysql-view-switches"></a>**Optimizer switches.** A statement's own hint answers for its text, which does not show what a
  view holds. So the attempt turns off, with `SET SESSION optimizer_switch`, what gave wrong rows on MySQL
  8.4.13 over a view of such a shape, and nothing for a view that needs none:

  | The view, or one below it, has | Off for the session | What can go wrong |
  | --- | --- | --- |
  | a group, `DISTINCT`, `UNION` or `PARTITION BY` over values of which two may be equal and differ | `derived_condition_pushdown` | a condition such as `name == "a"` moved below the group, which then counted the rows of `a` without those of `A` |
  | a condition | `index_merge_intersection` | [rows were lost](language.md#mysql-index-intersections): a JOIN gave 100 of its 500 |
  | an `EXISTS` or an `IN` over a query | `materialization` | on the side of an outer JOIN that may have no row, the test was lost: rows came back that it leaves out, in one statement of five |
  | such a test, a JOIN or a `UNION DISTINCT` | `duplicateweedout`, with `optimizer_search_depth` at its default, 62, which the switch needs | beside an `any` and a `not any`, rows came back once for each match. A semijoin could also lose rows of a `UNION DISTINCT` stored on disk |
  | a JOIN | `batched_key_access` | under batched lookups MySQL matched a NULL to an indexed value |
  | an `EXISTS` or an `IN` over a query | `block_nested_loop` | a hash join inside a test kept a match from a previous row or lost a match |

  A subquery in the condition of a LEFT JOIN can make MySQL return a row once for each match of an
  `any` beside a `not any`. The route refuses that combination with `view_expression_not_admitted`,
  including a test inside any source view where it cannot tell the two forms apart. Store the rows in a table.

  MySQL can miss a NULL in a view's `UNION DISTINCT` even with these switches. For example,
  `a = b OR a IS NULL` can lose rows, and `b NOT IN (SELECT a FROM v)` can admit extra rows.
  The route refuses the union with `view_expression_not_admitted` if the statement or any of its
  views uses `IN` over a query, or combines a NULL test with `OR` or with `AND` and `NOT`.
  This includes `ISNULL` and `<=>`. Store the rows of the union in a table first.

  In a measurement of the first four switches over 100,000 rows, 14 of 17 statements took no longer. Two that count all rows of a view with an
  `EXISTS` or a `NOT EXISTS` took 280 ms instead of 96 and 144 instead of 89, and a filter on one name of a grouped view
  146 ms instead of 0.4, since MySQL now groups all rows first.
- **Settings of the server.** The attempt runs in UTC, so `now()` and `curdate()` are those of UTC.
  `dayname`, `monthname` and the names in `date_format`, as of `%M` and `%a`, are in the server's `lc_time_names`, and
  `/` has its `div_precision_increment`. Where MySQL warns, as for a `group_concat` that it cuts at
  `group_concat_max_len` or a `CAST` of a text that is no number, the attempt ends with `PIE-R3003`
  `statement_warning_found`.
- **Wrong rows of the view itself.** The route compares nothing with what the view was meant to give: where a fault of MySQL
  gives a view other rows than its SQL says, for whoever reads it, `mysql_rows` hands these rows on.

## Data checks

`check()` runs the [data rules of a project](language.md#data-rules-of-a-project)
over the data and counts what violates each. `emit-sql --kind check` prints the
same statements for SQL that you run yourself. With the name of a table or query it
also prints the [rules that the query relies on](language.md#the-rules-that-a-query-relies-on);
their checks of a collation run from that SQL only, not in `check()`.

```python
from pietto.execution import DuckDBArrowInput, check, compile_checks

checks = compile_checks("shop", dialect="duckdb", emission_contract="contract.json")
report = check(
    checks,
    route="duckdb_arrow",
    access=DuckDBArrowInput("orders", orders),
    premise=None,
    samples=5,
)
for result in report.results:
    if result.status == "FAILED":
        print(result.module, result.name, result.violations, result.samples)
assert report.status == "PASSED"
```

`compile_checks(project, *, dialect, emission_contract, module=None, name=None,
constants=None)` compiles every rule of the root package, or the rules of
`module`, which may belong to a dependency package, and of these the ones named
`name`: a rule's own name, not a table's or a query's. `constants` sets top-level
constants as for `compile_query()`. A selection without a rule, or with a rule that
the target refuses, raises `CompileRejected`; the text of the error starts with the
kind, the name and the module of the first refused rule. Compile the other rules by
`module` and `name` then. `CompiledChecks` has `dialect` and `rules`, each rule as
`(module, name, kind)`. It cannot be pickled or copied, and it has no bundle.
The time to compile grows faster than the number of rules, because Pietto looks through the whole
selection for each one: in one measurement 100 checks of one source took 3 seconds, 400 took 15 and 800
took 60. `module` and `name` select fewer, and each call of `check()` then has a snapshot of its own.

`check(checks, *, route, access, premise, limits=None, samples=0, resources=None)`
takes `route`, `access`, `premise`, `limits` and `resources` as `execute()` does and
returns when every rule has run. Its `CheckReport` has `status`, `results` in the
order of `rules`, `route` and `elapsed` in seconds. Each `CheckResult` has:

| Field | Value |
| --- | --- |
| `module`, `name`, `kind` | the rule, as in `rules` |
| `source` | the module and the name of the source that the rule is about; for a declared check over a table or a query, that one's |
| `relation` | the physical `(namespace, relation_name)` of that source, or `None` |
| `columns` | the physical names of the fields that the rule names: the field, the key fields, or the child fields of a `references` check; empty otherwise |
| `status` | `PASSED`, `FAILED` or `UNPROVEN` |
| `violations` | the number of violating rows, or for a `unique` rule the number of keys that more than one row has; `None` for `UNPROVEN` |
| `sample_columns`, `samples` | the names of the values of a violating row, and at most `samples` such rows |
| `elapsed` | seconds |
| `failure` | why a rule has no count, or why a `FAILED` rule has no samples; else `None` |

- **A violated rule is a result, not an error.** `report.status` is `FAILED` when
  a rule is, otherwise `UNPROVEN` when one is, and otherwise `PASSED`, which alone
  says that every rule holds.
- **`UNPROVEN`: the rule has no count.** A `not_null`, `unique` or `domain` rule,
  and a `references` rule over two sources, relies on nothing that the contract or
  the shapes say of the rows. Any other rule is a query of the project and relies
  on the same facts as a query: a field without `None` that it reads, a key that a
  proof uses, and on a server the declared collation of a `Text` field that it
  compares, orders or groups. The premise's `verify` applies to these facts
  ([Premise verification](#premise-verification)); `duckdb_arrow` and
  `sqlite_file` always check the data, and with it the contract's domains of the
  fields that the rule reads, such as a `Float` without NaN. When such a fact is not
  proven or does not hold, the rule's count could be wrong, so the rule is `UNPROVEN`
  and its `failure` names the relation and the field or key. The `not_null`, `unique` or
  `domain` rule of that field or key gives the violations; no rule covers a collation, which the contract has to name as the
  database does. A rule is `UNPROVEN` too when its own statement fails with
  `PIE-R3003`, such as an overflow or, on `mysql_rows`, a warning
  (`statement_warning_found`), or reaches the 10 second statement limit,
  `PIE-R3002`. The other rules are counted as usual.
- **One attempt, one snapshot.** All rules run in one attempt, one after another:
  in one READ ONLY transaction with a snapshot on `postgres_rows`,
  `postgres_adbc`, `mysql_rows` and `sqlite_file`, and over one capture of the
  inputs on `duckdb_arrow`. No other session reloads a source in the middle of it
  ([Locks](#locks)). The attempt first qualifies the sources of all
  rules, as `execute()` does those of a query, and refuses a source whose schema
  is not in `premise.schemas` before it connects (`PIE-R1002`
  `premise_scope_mismatch`). A count reads the columns that its rule names, and a
  sampled row those that it shows, so without `samples` the role or the input needs no
  other, with one exception on the server routes: a declared check, a shape's `check` and
  a type's `ensure` can need one column more of a relation to count its rows by, the first
  that is never None ([Columns that nothing reads](language.md#columns-that-nothing-reads)).
  A column that a rule reads and
  that the database no longer has, or has as another type than the contract states,
  ends the attempt there, as it does for a query
  ([Premise verification](#premise-verification)).
  `limits.seconds` bounds the attempt and `limits.max_bytes` everything that it
  reads. Pietto changes nothing.
- **`AttemptFailed`** means that the attempt ended early, for example at its
  deadline or because the connection broke. There is no report then.
  `failure.rule` and `failure.rule_kind` name the rule that was running, or are
  `None` where none was. The text of the error names the rule.
- **Samples are your data.** Without `samples` only counts leave the database.
  With `samples=N`, from 0 to `limits.max_rows`, a second statement of each violated
  rule reads at most N of its rows, in no order: a row of the source for a
  `not_null`, `type`, `domain` or `references` rule, a key and its number of rows for
  a `unique` rule, and the `select` of a declared check, where a `Duration` is a
  `datetime.timedelta`. That statement can rely on more than the count does. When it
  cannot run, the rule stays `FAILED` with its count, `samples` is empty and `failure`
  says why. A date or a time that Python's type cannot hold, such as a PostgreSQL date after
  the year 9999 or `infinity`, comes as the text that the database shows, and on
  `postgres_adbc` and `duckdb_arrow` as the driver's number of days or
  microseconds. On `postgres_adbc` the number of an `infinity` has wrapped: a date
  gives -2147472692, and -2147472691 for `-infinity`. A MySQL date that no calendar
  has, such as `0000-00-00` or February 31, comes as its text too.

These names are alpha: `compile_checks`, `check`, `CompiledChecks`, `CheckReport`
and `CheckResult`. A `0.2.x` release may add a field, a value of `status` or an
optional argument and change the `detail` words. The names, the existing fields and
what counts as a violation stay.

## Results

Each `ResultBatch` has the query's result schema: one uniquely labelled field
per selected column, in select order, with the contract's Arrow type and
nullability. A `Duration` is Arrow `duration[us]`, a `datetime.timedelta` in
Python. Values are checked before their batch is returned. Rows keep the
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
`max_rows` counts the rows of the result, none of a catalog read and no element of a
[list](#bounded-collect-and-unnest).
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
`load_bundle` still accept it. `save` and `relay_live` preserve the Arrow types of
`Duration` and `Instant` columns returned by `execute()`. A saved read and
`verified_export` return those same types. On PostgreSQL, `save_recoverable`
also preserves them. On MySQL, `save_recoverable` and `recover` refuse queries
that read or compute either type, even if it does not appear in the result. For a `Timestamp` that `local(i, "UTC")`
gives, the saved result contract names the meaning `zone_conversion`, as it names that of
`now()` `statement_clock`.

The caller owns a returned batch independently of its handle and attempt. An
import through PyArrow shares the batch's buffers, but each export copies a
column that carries a validity bitmap without a null in it, as a
`duckdb_arrow` batch does for every column that has no null. The imported data
remains valid after the `ResultBatch` or its handle closes. Exporting a closed
`ResultBatch` is refused (`PIE-R4002`). Pietto has no call that materializes a
whole result in one object.

The PostgreSQL rows route receives a flat native result whole at the first
`next()`, before Pietto checks or counts a batch. Thus `max_rows` and
`max_bytes` bound delivery, not the native result already received. A result with
[lists](#bounded-collect-and-unnest) arrives row by row as you read it. The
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
  `pyarrow==27.0.0`. The DuckDB `2.0.1` engine is built into the wheel, so
  an installed `duckdb` package of any release is neither checked nor
  imported (`0.2.3` adds `duckdb==2.0.1` and refuses another installed one,
  `2.0.0` from `0.2.2` included, with `PIE-R2002`). An emission contract whose
  target names `2.0.0` rather than `2.0.1` is BLOCKED with `PIE-B1003`.
- **Query.** Read `duckdb.arrow("key")` sources or use typed VALUES. Fields can
  be `Int`, `Text`, `Bool`, finite `Float`, `Date`, `Timestamp`, `Instant`, `Decimal(p, s)`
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
  intermediate overflow fails execution. A
  [sum of a `Decimal(p, s)`](spec/duckdb-arrow-route-v1.md#decimal-sums)
  returns non-null `decimal128(P, s)` with `P = min(p + 19, 38)`.
  This includes sums of expressions and sums over JOIN rows and windows.
  With no values to add, the sum is zero at scale `s`.
  For the available computations see
  [scalar expressions](spec/duckdb-arrow-route-v1.md#scalar-expressions)
  and [arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic).
  Compile with `--dialect duckdb` and `--literal-policy preserve`. Without
  `order by` a result is a bag; with it,
  rows that tie have no promised order. `0.2.0` and `0.2.1` take only a
  direct projection with at most one comparison of an `Int` field with one
  `Int` parameter.
- **Input.** `access=DuckDBArrowInput(name, table)`, whose `name` is the
  source's key, or a tuple of them, one for each key that the query reads,
  matched by name (a missing name is `PIE-R1002` `source_relation_missing`, a
  repeated or extra one `source_schema_mismatch`), and `premise=None`. `DuckDBArrowInput` does no I/O
  and cannot be copied or pickled. `isolation` is `"stable"`. For a
  verified query without tables use `access=()`. PyArrow is still required.
- **Capture.** `execute()` copies the columns that the query reads before it
  returns, so a later change of your buffers does not reach the query. Change
  none while it runs: it checks the values first and then copies them. It
  refuses, in this order, a column that is missing or has another type than the
  contract's storage (`source_column_missing`, `source_column_type_mismatch`), columns of more than
  1 GiB of PyArrow `nbytes` together over all inputs
  (`capture_limit_exceeded`, unless `resources` raises the limit) and a null, NaN, infinity, invalid UTF-8 or
  out-of-domain value (`source_null_found` for a null in a field without `| None`,
  whose failure also counts the nulls,
  else `source_value_out_of_range`), all `PIE-R1002` and each with the input and
  the column in its [fields](#errors). A column that PyArrow's `validate(full=True)` refuses,
  as in a damaged IPC stream, which PyArrow reads without that check, is
  `source_value_out_of_range` too. A field that
  the query [does not read](spec/duckdb-arrow-route-v1.md#capture) is neither
  checked nor copied, also when the source's shape declares it, and the number
  of rows has no limit. Until `0.2.8` every declared field was checked and
  copied, the limit was 256 MiB, and an input of more than 1,048,576 rows was
  refused.
- **Resources.** `resources=DuckDBArrowResources(input_bytes=...,
  memory_bytes=..., threads=...)` changes what one attempt may use; a field
  you leave out keeps its default:

  | Field | Default | Ceiling |
  | --- | --- | --- |
  | `input_bytes`, the captured columns | 1 GiB | 16 GiB |
  | `memory_bytes`, the memory of DuckDB and of the lists that it returns, in whole GiB | 2 GiB | 32 GiB |
  | `threads` | 4 | 16 |

  A result with long `Text`, `Json` or `Bytes` values takes
  [memory beside these](spec/duckdb-arrow-route-v1.md#results-with-long-values). One
  column of 1 MB values took up to 10 GiB, and four such columns took 31 GiB.
  A query with an `avg` of an `Int` or a `Float`, or a `Float` `sum`, variance or
  standard deviation, runs on one thread unless you set `threads`, because the last
  bits of such a value depend on the order in which the rows are added. With
  more than one thread, the order of rows without `order by`, and of rows that
  tie in it, changes from run to run. The rows and their values do not: an order
  that they depend on [has no such ties](language.md#rows-that-tie-in-an-order),
  as long as the data keep the declared keys. End
  the order with a unique field, or pass `threads=1`, for the same rows in the
  same order. A value above a ceiling is
  `PIE-R1002` `resources_out_of_range`. `outcome.resources` holds what the
  attempt used ([the route's page](spec/duckdb-arrow-route-v1.md#resources)).
- **Declared keys.** An input that repeats a `unique(...)` key on which the
  query relies ends the attempt before the statement (`PIE-R2007`
  [`source_key_duplicate`](spec/duckdb-arrow-route-v1.md#declared-keys)). A key
  that no proof of the query uses is not checked.
- **Session.** Each attempt opens its own `:memory:` database, turns off
  extension install and load, external access, caller-frame scans and
  temporary spill, sets the memory limit and the threads, locks
  the configuration and reads every value back, `default_collation` as the
  empty string included (`PIE-R2006`), runs the compiled statement once,
  reads its result one batch at a time, so a result beyond `max_rows` or
  `max_bytes` stops at its first batch beyond them, and closes.
- **Failures.** DuckDB errors become `AttemptFailed` with the existing codes
  (`PIE-R3003`, also for an `Int` sum outside signed 64 bits or a Decimal
  sum whose total has more digits than its type, `PIE-R3009` for
  a cancellation, `PIE-R3001` for the
  deadline) and no DuckDB message. A statement beyond the memory limit is
  `PIE-R3003` with the detail `memory_limit_exceeded`. A non-finite `Float` result of `+`, `-`,
  `*`, `/` or a guarded aggregate fails with `PIE-R3003` and the detail
  `float_overflow`. A product of two non-zero values, or a quotient of
  a non-zero value, that rounds to 0 fails with `float_underflow`, and
a `/` by zero with `float_division_by_zero`. An `Int` `/` or `%` by zero
  fails with `int_division_by_zero`. An `add_months` or a week outside
  1000-01-01 to 9999-12-31 fails with `date_out_of_range`, or for a `Timestamp`
  with `timestamp_out_of_range`
  ([the filters that prevent it](language.md#dates-out-of-range)), an `Instant` out of its
  range with `instant_out_of_range`, and `instant(ts, zone, "raise")` with `local_time_missing`
  or `local_time_duplicate`. A computed
  `Decimal` that is wider than its type fails with `decimal_overflow`, and a
  `Decimal` `/` or `%` by zero with `decimal_division_by_zero`. The
  failure's text is that of any `PIE-R3003`, and the hint for an underflow, to compute with
  `Int` or scale the values, is in the
  [route's arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic). A result
  that does not match the compiled one is
  `PIE-R3005`.
- **Elsewhere.** A DuckDB query has a [bundle](#query-bundles), and a loaded
  query runs as the compiled one does. `save`, `save_recoverable`, `recover`,
  `relay_live` and the job store do not take the route (`PIE-R1003`).

## SQLite file route

`sqlite_file` runs one read-only project query over
one SQLite file that your program names, in process, through SQLite
`3.53.2` in the wheel. The file's content
is treated as untrusted. [SQLite project mode](spec/sqlite-project-v1.md#execution)
states every rule; in short:

- **Install.** `pip install "pietto[arrow]==0.2.10"` adds `pyarrow==27.0.0`.
  The route needs no database driver. It requires Linux x86-64 and the
  [exact SQLite build](spec/support-matrix-v1.md#targets-and-accepted-releases).
  With any other platform or build, `execute()` refuses (`PIE-R2002`
  `engine_build_mismatch`) before any file opens.
- **Query.** Use typed VALUES, `sqlite.table("name")` sources, tables and
  queries over them, INNER, LEFT, RIGHT, FULL or CROSS JOINs of these, and
  `any(...)` over these, in the forms of
  [admission](spec/sqlite-project-v1.md#admission), compiled with
  `--dialect sqlite`. `compile_query(dialect="sqlite")` compiles it.
- **Input.** `access=SQLiteFileInput(path)` and `premise=None`;
  `SQLiteFileInput` does no I/O and cannot be copied or pickled.
  `isolation` is `"stable"`. A `Text` parameter cannot hold NUL. A
  table-free query still requires a checked file. Store dates and
  timestamps as [canonical text](spec/sqlite-project-v1.md#civil-dates-and-timestamps),
  UUIDs as 16-byte BLOBs in network order and a `Decimal` in the
  [storage that the contract names](spec/sqlite-project-v1.md#decimal-values).
  UUID results use `pa.uuid()` and `Decimal` ones `decimal128`.
- **The file.** A regular file of more than one byte, and of at most 128 MiB with its `-wal`
  file, whose `-wal`, `-journal` and `-shm` files, where present, are
  regular files, the `-shm` file with no other link, opened read-only
  through its percent-encoded `file:` URI with `mode=ro`, in defensive
  mode, with trusted schema, extensions and memory mapping off,
  `query_only` on and an authorizer that allows only the reads, functions
  and checks the attempt needs.
- **The source.** Before running the statement, the reader verifies UTF-8
  encoding and checks each source in the same read transaction. Each source
  must be a table or [a view](#sqlite-views) of `main` with the contract's name, for each column that the
  statement reads a declared type
  [whose affinity its field can have](spec/sqlite-project-v1.md#emission-contract-values),
  such as `VARCHAR(10)` for a `Text` or `DATETIME` for a `Timestamp`,
  no generated column and no expression or partial index. It can be `STRICT` or not. The table must
  pass `PRAGMA integrity_check` and contain at most 1,048,576 rows.
  In each field that the statement reads every row must satisfy the declared
  domain, including rows that a filter would discard: a table that is not `STRICT`
  keeps `'abc'` in an `INT` column, where `n > 100` holds for it. A field that it does not
  read is not checked, and the authorizer refuses a read of it.
  NULL requires a nullable field. An `Int` must fit its
  `int_range`, a `Bool` must be 0 or 1, a `Float` must be finite and a
  `Decimal` must have its digits in the exact form of its storage.
  `Bytes` requires a BLOB and `UUID` a BLOB of exactly 16 bytes. `Text`
  requires valid UTF-8 without NUL and within `max_characters`.
  `Date` and `Timestamp` require valid civil values in the canonical formats
  above, and an `Instant` the same text, or an INTEGER within that range. Then the reader checks each `unique(...)` key on which the statement
  relies with one bounded scan, comparing as Pietto's `==` does (`Text` by its
  bytes, `-0.0` equal to `0.0`): the key that keeps a JOIN from repeating the
  rows of an aggregate, one by which a path of a
  [model](language.md#models-paths-and-measures) reaches one row, one that proves a
  [sum bound](spec/sqlite-project-v1.md#aggregate-inputs-and-integer-sums), and one that
  keeps an order from having [ties](language.md#rows-that-tie-in-an-order).
  A key that no proof uses is not checked.
  A table that an `any(...)` reads is a source the statement reads, checked
  as each one is.
  A failed check is `PIE-R2007` (`source_null_found` for a NULL in a field
  without `| None`, `source_value_out_of_range` for another value outside its
  domain, `source_key_duplicate` for a duplicate key; the failure names the table,
  the field or key and the count of the rows or key values, and for a value of
  another type than the field's the two types, as `found_type="text"` and
  `expected_type="integer"`)
  or, for the limits,
  `PIE-R3004`; a missing or irregular file is `PIE-R2004`.
- **Failures.** An error that SQLite raises is `PIE-R2004` before the first
  read and `PIE-R3003` after it, with the detail `engine_call_failed:<n>` of
  its extended result code, or `int_overflow` for a `sum` or an `Int` operation
  past signed 64 bits, `decimal_overflow` for a `Decimal` one,
  `int_division_by_zero` for an `Int` divided by zero, or for a [checked `Float`
  result](spec/sqlite-project-v1.md#checked-float-results) `float_overflow`,
  `float_underflow` or `float_division_by_zero`, and no SQLite message. Where
  a name, a type or a default value in the definition of the table is no UTF-8,
  `PIE-R3003` has no detail. The same holds for a literal or a comment in the definition of a
  view, while the name of a table or a column there gives `engine_call_failed:23`. A
  result value that does not fit
  its compiled column is `PIE-R3005` `result_value_mismatch`, with the column's
  label in `failure.field`, in the phase
  `result`, or `query` for a statement that joins sources, has a set
  operation, gives subtotals or [walks a table](language.md#vertices-from-tables), which checks
  each row as it reads it. A deadline or `cancel()` interrupts
  the running statement (`PIE-R3001`, `PIE-R3009`) or the wait for a lock
  that your writer holds. SQLite looks for both between its instructions, and one
  call is one instruction: `contains(a, b)` of two fields
  with hundreds of thousands of characters can run for seconds past the limit.
- **Effects.** The whole result is read, the transaction committed and the
  file closed before the first batch; a statement that joins sources, has a
  set operation, gives subtotals or walks a table reads
  its result only up to the first batch that crosses `max_rows`,
  `max_bytes` or `batch_bytes`, which delivery then refuses (`PIE-R3004`),
  so an error that a later row would raise may not be seen. Until then the
  attempt holds SQLite's read lock: in rollback-journal mode your writers
  fail with `database is locked` meanwhile. On a WAL file SQLite writes the
  `-shm` file on every read: it creates missing `-wal` and `-shm` files and
  leaves them, and rebuilds an existing `-shm` file in place when no other
  connection has the file open; in a directory that cannot be written, a
  WAL file whose `-wal` and `-shm` files are missing cannot be read
  (`PIE-R2004`). When a sort, a grouping, a `count_distinct` or an index that SQLite
  makes for a JOIN, an `in` or a `references` [check](#data-checks) outgrows its
  memory, SQLite writes temporary files to its temporary directory, each
  deleted as it is opened. Where it can write none, the attempt ends with
  `PIE-R3003` `engine_call_failed:6410`. Pietto writes nothing else. The rows of a
  [view](#sqlite-views) stand in memory, and so does the result: up to that batch, or
  for any other statement whole, which can take many times the bytes of the file.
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
- **Elsewhere.** A SQLite query has a [bundle](#query-bundles), and a loaded
  query runs as the compiled one does. `save`, `save_recoverable`, `recover`,
  `relay_live` and the job store do not take the route (`PIE-R1003`).


### SQLite views

A `sqlite.table("name")` source can name a view of the file, with JOINs, groups,
windows, `WITH`, `LIMIT` and whatever else SQLite takes. For example, over
`create view big_orders as select o.id, c.name, sum(l.cents * l.qty) as total from ... group by o.id, c.name`:

```pietto
shape BigOrder:
    id: Int
    name: Text
    total: Int | None

source big_orders: BigOrder = sqlite.table("big_orders")
```

- **Read once.** Before the checks, the attempt copies the file into memory, reads each
  source view once, in the read transaction, and puts its rows under its name into the copy.
  The checks and the statement read these rows. SQLite may choose the rows of a `LIMIT` without
  a unique order, of a window with ties or of a column beside `GROUP BY` for each reader, by the columns
  that it names: here all of them see one choice. A query may read the view any number of
  times. Another run can get other rows.
- **Shared views.** A source view can read another source view. Two sources can also read
  a third view. If the shared view can choose rows, the attempt reads it once before either
  source. For example, a view that groups the rows of `latest` by customer sees the same
  orders as a query that joins it with `latest`. A simple selection without a choice of rows
  can run for each source. Within a single view definition SQLite decides how to evaluate
  repeated references.
- **What it can call.** Each function of the view, and of every view below it, must be one of
  SQLite's own whose value follows from its arguments, as `PRAGMA function_list` marks it, or an
  aggregate or window function. `random()`, `changes()`, `CURRENT_TIMESTAMP`, `sqlite_version()` and a function that
  your program registered are refused with PIE-R2007 `view_call_not_admitted`, and
  `failure.function` names the function, also where the query does not read the column that calls it.
- **Dates.** `date`, `strftime` and the other date functions are read, but not in a view with the
  text `'now'`, `'localtime'` or `'utc'`, or with a call that leaves out the time. SQLite also
  reads the clock for `'subsec'` and `'subsecond'` in place of a time, as in `unixepoch('subsec')`.
  Use them only as modifiers after a time, as in `unixepoch(at, 'subsec')`, or as a format.
  Compare with a
  [parameter](language.md#query-header-parameters-in-explicit-module-projects) in Pietto instead. A text that the file holds, or that the view
  puts together, is not searched: `now` there is the time of the attempt, and `localtime` the zone of the computer.
- **What it can read.** Tables and views of the file. Each table below the view passes the
  checks of a source: no generated column, no expression or partial index, `integrity_check` and
  at most 1,048,576 rows; the error text names the table, and `failure.relation` the view. A table function such as
  `json_each` or `pragma_table_info`, one of SQLite's own tables such as `sqlite_schema`, and a view that SQLite
  cannot compile are `view_expression_not_admitted`. The `sqlite3` shell adds some functions,
  such as `generate_series`, that the route does not have.
- **Columns.** SQLite states no type for a column that the view computes, such as `total`. A
  field of any type can read it, and the attempt checks its values as those of any other column.
  SQLite can report `NUM`, for example when both arms of a `UNION` use `CAST(n AS REAL)`.
  An `Int`, `Float`, `Bool`, `Date`, `Timestamp` or `Instant` field can read it, as can a
  `Decimal` kept as a number.
  A column that states another type follows the
  [table of affinities](spec/sqlite-project-v1.md#emission-contract-values). To give a field
  another type, write the conversion in the view, as `CAST(total AS REAL)`. A view that gives a `Float` field the whole number 0,
  as `coalesce(price, 0)` does, is refused for its value: write `coalesce(price, 0.0)`.
- **Limits.** At most 1,048,576 rows (`source_row_limit_exceeded`) and, over all the views of a statement,
  128 MiB of extra pages for stored rows, including shared views (`view_resource_limit_exceeded`).
  The limit on one value or a row that SQLite sorts is the smaller of 128 MiB and 512 MiB
  divided by the number of steps that make or copy values in the view's compiled program.
  A longer value gives the same error, with the limit in bytes. This limits large intermediate
  values. SQLite can use additional memory for functions, sorts and temporary tables.
- **Time.** While reading a view, SQLite checks for the deadline and `cancel()` at intervals
  of 100 instructions. It can finish a row or a long function call before it checks again.
  For example, `instr` over two long texts can take seconds. While it compiles a view, SQLite
  hardly checks. Twelve views of 1,900 columns that each read the one below twice fit
  into a file of 37 KB, and took nearly two minutes and 7 GB under a limit of one second.
  Read a view only where you trust
  its author with your time, memory and temporary disk space. The file alone decides whether a
  source is a table or a view, and a contract cannot refuse a view. So run a file from
  somebody else in a process that you can end.
- **Errors.** A calculation of a view that fails, such as `json_extract` over a text that is no JSON, ends the attempt
  with PIE-R3003, `int_overflow` where a number is past 64 bits, and `failure.relation` is the view.
- A view proves no key and no value without NULL. The attempt checks those on which the
  statement relies, as for a table.

## Connection and trust requirements

### MySQL rows

`mysql_rows` accepts only a query compiled for MySQL 8.4.13 and an explicit
`MySQLAccess` plus `MySQLDeploymentPremise`. It has no fallback to a PostgreSQL
route, cursor API or whole-result materializer.

- **One verified TCP connection profile.** `host` is one hostname or IP address;
  `/...`, `@...` and comma-separated forms are refused before any connection.
  The caller supplies `ca_file`; certificate and hostname verification are
  always enabled, including loopback. The certificate that MySQL makes for
  itself names no host, so with the server's own `ca.pem` every attempt fails
  with `PIE-R2004`. A server certificate that is its own CA (`CA:TRUE`), as
  `openssl req -x509` makes it by default, is refused too. Issue the server a
  certificate from a separate CA in `ca_file`, list `host` in its subject
  alternative name (`DNS:db.example.com`, or `IP:127.0.0.1` for an address), and
  start the server with it (`--ssl-cert`, `--ssl-key`).
- **Account and grants.** The account signs in with `caching_sha2_password`,
  MySQL's default. Grant it:
  - `SELECT` on `performance_schema.threads` and
    `performance_schema.events_transactions_current`, where each attempt watches
    its own transaction. If one of the two is missing, every attempt fails as it
    opens with `PIE-R3003` and SQLSTATE `42000`.
  - `SELECT` and `SHOW VIEW` on each view that the query reads, also on one
    below a view.
  - `SELECT` on each table that the query or such a view reads. To keep other
    columns of a table from the reader, grant `REFERENCES` on the table instead,
    and `SELECT` on the columns that are read. `REFERENCES` shows the definition of
    the table and no row; an account that may create tables can also use it for a
    foreign key. Where only views with `SQL SECURITY DEFINER`, MySQL's default,
    read the table, `REFERENCES` alone is enough.

  The server must record transactions, as it does by default. With
  `performance_schema=OFF`, or with the consumer `events_transactions_current` or
  the instrument `transaction` switched off, every attempt fails with `PIE-R3999`
  `internal_transaction_observation_required`.
- **Explicit context and premise.** `account` and `roles` are not inferred from
  `user`. Each attempt observes its own data and control sessions, requalifies
  its compiled sources, and treats the schemas declaration as an explicit managed
  deployment premise, not a grant or proof of compliance. They are exactly what
  `CURRENT_USER()` and `CURRENT_ROLE()` return in the session, such as
  `reader@%` and `NONE`, or a default role as MySQL quotes it; another value
  fails the attempt as it opens with `PIE-R3999` `session_account_mismatch`.
- **Time zones.** A query that names a [time zone](language.md#time-zone-sql) other than
  `"UTC"` needs the server's time zone tables, which `mysql_tzinfo_to_sql` loads. The
  account needs no right to read them.
- **SQL mode and tables.** The session's `sql_mode` must be exactly
  `ONLY_FULL_GROUP_BY,STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION`, and
  `sql_quote_show_create` must be on. Pietto does not set them, and MySQL's
  default `sql_mode` is another one, so start the server with
  `--sql-mode=ONLY_FULL_GROUP_BY,STRICT_ALL_TABLES,NO_ENGINE_SUBSTITUTION`;
  otherwise every attempt fails as it opens with `PIE-R3999`
  `session_context_mismatch`. Each relation of the query must exist
  (`PIE-R2007` `source_relation_missing`), and so must each table that a view
  among them reads, and the user must be able to see it
  (`PIE-R3999` `source_catalog_missing`). All these tables use
  InnoDB (`PIE-R3999` `source_engine_not_admitted`).
- **Optimizer switches.** The route admits a session with any
  `optimizer_switch`. Each statement that reads your rows, a guard or key check
  too, pins the switches that a right answer depends on, and one with an
  INTERSECT or EXCEPT turns `hash_set_operations` off, because with it on the
  statement can fail
  with error 1037 or lose its connection. One that MySQL may
  plan again for each row turns `index_merge_intersection` off, and one in which it
  may misread the stored rows of a test `materialization`, one in which it may lose or keep the
  duplicates of a test `duplicateweedout`, with `optimizer_search_depth` at its default, or `semijoin` in its place, and one in
  which it may look a None up in an index as another value `batched_key_access`, because with these on
  the statement can return wrong rows. A JOIN of nine or more relations that MySQL stores
  and one relation more sets [`optimizer_search_depth`](language.md#mysql-search-depth) to 4 to 7, which
  shortens its planning and can make MySQL miss the fastest order. It turns `semijoin`
  off so a test in a view cannot repeat rows at that depth, and `block_nested_loop` off
  so a hash JOIN cannot keep a match from the preceding run of the test. The SQL that `emit-sql` writes for you to run
  elsewhere has the same settings, except as the body of a view
  ([MySQL's optimizer switches](language.md#mysqls-optimizer-switches)). With
  `subquery_to_derived=on`, which is not MySQL's default, MySQL refuses some
  statements with its error 3973, and the attempt fails with `PIE-R3003`.
- **Internal temporary tables.** An attempt whose session has
`internal_tmp_mem_storage_engine` set to `MEMORY` fails as it opens, before
  any source is read, with `PIE-R3999` and the detail
  `session_context_mismatch`: with `MEMORY` tables MySQL 8.4.12 lost rows of a FULL JOIN over a relation
  that it stores, 8.4.12 and 8.4.13 can fail with error 1062 where a DISTINCT
  or GROUP BY meets both zeros of a `Float`, and no hint sets this variable for
  an account without `SESSION_VARIABLES_ADMIN` or `SYSTEM_VARIABLES_ADMIN`. On
  8.4.12 the default `TempTable` tables lose such rows too once a table leaves
  memory, as it does when it outgrows `tmp_table_size` or with `big_tables` on,
  so a statement that Pietto compiles takes each of several reads of such a relation
  from a SELECT of all its rows
  ([MySQL relations that a statement reads twice](language.md#mysql-relations-that-a-statement-reads-twice)).
- <a id="mysql-second-run"></a>**A second run when the memory for temporary tables is used up.**
  While other sessions hold the server's `temptable_max_ram`, a statement that reads a
  [stored relation twice](language.md#mysql-relations-that-a-statement-reads-twice) fails with
  MySQL's error 1146. If the attempt has not handed out a batch yet, it ends its transaction,
  sends `SET SESSION big_tables = ON` in its own session, which any account may, and begins
  again: a new transaction, all checks of the sources and the premises, and the statement,
  whose temporary tables are then on disk. The session ends with the attempt, so the setting
  reaches no other.
  - With these tables on disk MySQL would count a value that it computes once for each row. The SQL
    [keeps a `count_distinct` of such a value right](language.md#mysql-count-of-one-value), but for one
    that reads a `NOT NULL` column in a test for None. Turn the second run off for that one.
  - The rows are those of the moment of the second run, and `outcome.notes` holds
    `second_run_with_big_tables`. `save` and `relay_live` do the same, and `inspect_job` shows the word
    in the `notes` of the generation.
  - An attempt with a second run took one to four times as long as one in memory: 1.1 to 2.6 times
    while other sessions held the memory, and 1.8 to 4.2 times with twelve such attempts at once
    (medians). `limits.seconds` bounds both runs together, and `limits.max_bytes` counts anew.
  - There is one second run at most. If it fails for the same reason, the error says
    `the second run with big_tables failed too`; any other failure is reported as it is.
  - None follows once a batch was handed out, in `save_recoverable` and `recover`, whose pages
    belong to one snapshot, and in [`check()`](#data-checks), where the rule is `UNPROVEN`.
  - `ExecutionLimits(second_run=False)` turns it off: the attempt then fails with
    `temporary_table_memory_limit_exceeded` after its first run.
- <a id="mysql-sources"></a>**Views and tables as sources.** Which views the route reads, and how, is in [MySQL views](#mysql-views).
  Each attempt reads `SHOW CREATE VIEW` for every source that is a view and every view that such a
  view reads. A query must not read a `VIRTUAL` generated column of a table among the sources, nor a
  view one of a table below it; a `STORED` one is admitted, and either kind stops nothing
  where neither the statement nor a view names it, but for [an index over a type that
  rounds](#mysql-generated-columns). Such a
  refusal fails the attempt as it opens: entering the handle that `execute()`
  returns raises `PIE-R2007` with the refusal's word as the detail, such as
  `source_generated_column_not_admitted` for a generated column that is read so or
  `view_call_not_admitted` for a view that calls `rand()`, and `save`
  and `save_recoverable` end with `terminal` `FAILED` and the same `failure`.
  Nor can a query read a `TINYBLOB`, `MEDIUMBLOB` or `LONGBLOB` column, also where it only
  compares it or tests it for `None`: the attempt ends with `PIE-R3005`
  (`result_metadata_mismatch`) before the first row, and `pietto contract check` does not
  report the column. The SQL of `emit-sql` holds for these types in another client.
  Reading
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
- <a id="mysql-generated-columns"></a>**Generated columns with an index.** MySQL reads such a column,
  `STORED` or `VIRTUAL`, in place of its expression: beside a constant in a `WHERE`, and as a key of an
  order or a group. It does not ask whether the column's type holds the value, and two `CAST`s of one
  operand are the same to it whatever digits each has. With `balance FLOAT
  GENERATED ALWAYS AS (credit - debit)` and an index on `balance`, `credit - debit = 0.4e0` finds no row
  (measured on 8.4.13), although neither the statement names `balance` nor MySQL reports anything. So
  the attempt is refused, with `source_generated_column_not_admitted` and the column in the error
  text, also one on which the account has no privilege, where all of this holds:
  - an index has the column, in whatever place;
  - the statement, or a view that it reads, names each column of the expression;
  - the expression can stand in the SQL as it is, such as `credit - debit`, `abs(amount)`,
    `coalesce(seen, created)` or `trim(name)`;
  - the type of the column does not hold each value of the expression: a `FLOAT`, or a `DOUBLE` with
    digits, for a `Float`; a `DECIMAL` or a `DATETIME` of fewer places; a text column of another
    collation, a `CHAR`, or a `VARCHAR` shorter than an operand, since MySQL cuts spaces at the end
    without an error; a `BINARY` of another length; a type of another kind. Or a `CAST` anywhere in the expression has fewer places
    than its operand, as `CAST(price * rate AS DECIMAL(12,2))` over four places has, or makes a
    `FLOAT` of a number. Or the column is a `TIMESTAMP` over a `DATETIME` or a `DATE`, or the
    expression has `CAST(created AS DATETIME(6))` of a `TIMESTAMP`, or the `FROM_UNIXTIME(...)` of a
    view: the value is then the one of the time zone in which the row was written.

  MySQL also looks into a `CAST`, a `COLLATE` or both around the whole expression, and to it `DATE(x)`
  is a `CAST`. It reads the column of `DATE(x)` in place of `x` too. With an index on
  `day DATE GENERATED ALWAYS AS (DATE(COALESCE(shipped, ordered)))`, a test for one moment
  `COALESCE(shipped, ordered)` finds no row, and a group by the moment holds the whole day. The attempt
  is refused there as well, where `x` can stand in the SQL and the type or the collation does not hold
  its value:
  - a `DATE`, `TIME`, `YEAR`, `SIGNED`, `UNSIGNED` or `CHAR` for a value of another kind, and an
    `UNSIGNED` for an `Int`;
  - a `DECIMAL` for a `Float`, or a `DOUBLE` for an `Int` or a `Decimal`;
  - for a text in `utf8mb4_0900_bin`, another collation. A `CHAR` without a `COLLATE` can have one;
  - for a value that only a view computes, such as `CONVERT_TZ(ordered, '+00:00', '-05:00')`,
    `CONCAT(first, ' ', last)` or `COALESCE(shipped, ordered)` of two `TIMESTAMP`s, every type and every
    collation. The path of a JSON document is an exception, as described below.

  A `CAST` of a column alone, such as `DATE(created)`, stops nothing: MySQL puts no column in the place
  of another.

  The check knows which columns a query names, not what it does with them. So with this index each query
  that names both `shipped` and `ordered` is refused, also one that only reads them or groups by the day
  itself. To use the index, compute the day in a view, `SELECT id, DATE(COALESCE(shipped, ordered)) AS
  day FROM orders`. The list above does not apply to a view that has a column of `x` only within the
  whole expression of the index, unless the value depends on a session. A `CHAR` without a `COLLATE` has
  the collation of the session that made the table, or that made the view. A `TIMESTAMP` and
  `FROM_UNIXTIME(...)` give the time in the zone of the session that wrote the row.

  An index over an expression, `KEY ((CAST(price * rate AS DECIMAL(12,2))))`, is read in the same way.
  Its type is the one of the expression, so only what a `CAST`, a `COLLATE` or a time zone loses
  counts there; the error text names the index.

  Give the column, and each `CAST` in its expression, a type that holds the value, such as `DOUBLE` or
  `DECIMAL(20,4)`, or drop the index; for a time zone only the latter helps. In place of an index over
  `DATE(COALESCE(shipped, ordered))` take one over the moment, `KEY ((COALESCE(shipped, ordered)))`,
  which serves a range of one day too. To keep an index on a column `day`, write `DATE` twice in its
  expression, `DATE(DATE(COALESCE(shipped, ordered)))`: MySQL looks into no `CAST` around a second one,
  and reads the column only where a query names it. This is also the way for a value that only a view
  computes: the check does not know the type of `CONVERT_TZ(...)` or `LOWER(...)`, and refuses such a view
  beside an index over the value itself. A column over
  `price * quantity` of `DECIMAL`s without a `CAST`, a path of a JSON document, `lower(email)` or
  `date(created)` in a `DATE` stops nothing: Pietto's SQL has the first only within a `CAST` and never
  has the next two as they stand, and the last holds its value, or, of a `TIMESTAMP`, stands in no SQL
  of Pietto. A product that a view's text computes counts, though, and so does a `TIMESTAMP` that it
  compares. Whether the value of a row fits is otherwise the writer's part: a session without strict
  mode stores the largest `INT` for a sum beyond it.

  The check admits two kinds of view whose rows can be wrong. One has the `CAST` of the index with other
  digits, such as `CAST(price * rate AS DECIMAL(12,0))` beside an index on
  `CAST(price * rate AS DECIMAL(20,6))`: a filter, a group and an order by it go by the digits of the
  index. Give both the same digits, or write `ROUND(price * rate)` in the view. The other groups or
  orders by the text of a JSON path beside an index on a `CAST` of that path, and gets the groups of the
  `CAST`. Write `CONCAT(doc->>'$.price')` there, or group by the `CAST` of the index.

  The check knows arithmetic, comparisons, `CASE`, `abs`, `coalesce`, `nullif` and `trim`. It does not
  refuse a column or an index over another function that you copied from Pietto's SQL, such as
  `SUBSTRING(code, CAST(1 AS SIGNED), CAST(3 AS SIGNED))`, nor over an expression with a `COLLATE`
  inside it. Give such a column the type and the collation of its expression, and put no `CAST` around
  it. SQL of `emit-sql` that you run elsewhere has no such check: look for these columns there yourself.
- **Selected dependency and ambient inputs.** Only `pyarrow==27.0.0` is
  accepted: the MySQL client is built into the wheel, so no
  `mysql-connector-python` is checked or imported (`0.2.3` accepted only
  `mysql-connector-python==26.10.0` and its own `mysql.connector.connection`
  file). A missing selected dependency is
  `PIE-R2001`; a wrong, shadowed or unloadable selected file is `PIE-R2002`.
  While `SSLKEYLOGFILE`, `OPENSSL_CONF` or `OPENSSL_MODULES` is set, `execute()`
  is refused with `PIE-R2003`; their values are never read.
- **Connection metadata.** Neither the data nor the control connection sends
  connection attributes. The prepared binary row protocol and its EOF remain the native
  completion evidence; statement close-send is not a server acknowledgement.

### PostgreSQL ADBC rows

`postgres_adbc` reuses `PostgresAccess` and `PostgresDeploymentPremise`, but
selects exactly `adbc-driver-postgresql==1.13.0` and `pyarrow==27.0.0`; the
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

The driver's libpq writes the notices and warnings of the server, such as the
one about another collation version at each login, to the standard error of
your program. `postgres_rows` writes none.

An attempt opens two connections, one after the other: over the first the driver reads
the version and the types of the server, and the second is the attempt's own. Beside the
files that the table of [Effects](#effects) lists for `postgres_rows`, the route reads
`/proc/self/maps`, the `METADATA` and `RECORD` of `adbc-driver-postgresql` and its driver
library, whose OpenSSL reads the system `openssl.cnf`.

### PostgreSQL rows

Pietto uses only what you pass: no environment variable, service file, password
file or certificate supplies a connection setting.

- **TCP only.** `host` is one host name or IP address. A Unix-socket directory
  (`/...`), an abstract socket (`@...`) or a host list (a comma) is refused with
  `PIE-R1002` before any connection. Host names are resolved by the system
  resolver configuration.
- **SCRAM-SHA-256 only.** A server that asks for trust, peer, `password`, `md5`,
  GSSAPI or SSPI authentication is refused before the password is sent
  (`PIE-R2004`), and so is one that opens a session without finishing SCRAM, or that
  sends a message of more than 30,000 bytes before the login ends. With TLS, Pietto
  requires channel binding (SCRAM-SHA-256-PLUS), which ties the login to the TLS
  connection.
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
- **Verifying the server with `ca_file`.** With `ca_file`, both routes connect
  as with `sslmode=verify-full` and that file as the only root: the server's
  certificate must chain to a CA in the file and name `host`. For
  `postgres_adbc`, whose client is libpq, the file must hold the root of the
  chain. `postgres_rows` also takes a file with only an intermediate CA. They
  match `host` against the certificate's subject alternative names of its kind,
  IP addresses when `host` is an address and DNS names otherwise.
  `postgres_rows` reads nothing else. `postgres_adbc` also takes a DNS name
  that is written as the address, and the common name when the certificate has
  no subject alternative name of that kind. `postgres_rows` also refuses a
  server certificate that is marked as a CA, such as a self-signed one that
  `openssl req -x509` makes and that is its own `ca_file`; `postgres_adbc`
  takes it. If one of these checks fails, the attempt fails with `PIE-R2004` during
  or right after the TLS handshake, before the startup message, so neither the
  user name nor the password leaves the client; a missing or unreadable file
  fails the same way. The file is read each time a connection opens, and a
  relative path is relative to the working directory. Pietto reads no default
  or system CA: `ca_file="system"` (libpq's name for the system's trusted
  roots), an empty `ca_file` and a `ca_file` with `sslmode="disable"` are
  refused with `PIE-R1002` before any connection. Channel binding stays on,
  and Pietto still names no revocation list, client certificate or key.
- **Refused environment.** With any `PG*` variable, `SSLKEYLOGFILE`,
  `OPENSSL_CONF` or `OPENSSL_MODULES` set, opening an attempt is refused with
  `PIE-R2003` before the driver is loaded. Pietto compares the names and never
  reads the values. It also sees a variable that C code or `os.putenv()` set
  after startup, which `os.environ` does not show.
  Other modules of your program can read the variables before Pietto refuses
  them. CPython's OpenSSL reads `OPENSSL_CONF` at `import hashlib`. PyArrow does so
  at `import pyarrow.fs`, which `pyarrow.parquet` and `pyarrow.dataset` import too,
  and creates the file of `SSLKEYLOGFILE` there. `postgres_rows`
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
  `pyarrow 27.0.0` distribution's own files: a missing package is `PIE-R2001`,
  and another release or a shadowing copy is `PIE-R2002`, before connecting. So
  is another release that the process loaded before you installed this one. The same
  holds for the driver library of `postgres_adbc`, even if you installed the same
  version again. Pietto finds the library's removed file in `/proc/self/maps`. So it
  does not notice this in a sandbox without `/proc`, or on a network file system that
  keeps the removed file under another name.
- **Code identity.** Each compile, bundle load and attempt identifies the
  installed Pietto code from the installed files and the `RECORD` of the
  `pietto` distribution that owns the extension at that moment; restart a
  running process after they change (see [Repeated calls and
  invalidation](#repeated-calls-and-invalidation)). Pietto looks for that
  distribution only beside the installed package, so a `*.dist-info` in the
  working directory changes nothing. A second `pietto` `*.dist-info` beside
  the package whose `RECORD` also lists the extension makes the identity that
  of the installed code instead of the build's, and `load_bundle` refuses
  the bundles exported before with `PIE-R1005`.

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
- each column of a `select distinct` and of a set operation but `union all`, and each
  key of a `group by`, as 13;
- each aggregate, over a window too, as 4 more;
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

The count does not bound how long PostgreSQL compiles a statement of up to 1,350 nodes: it
compiles the expressions again for each partition of a table, which the SQL does not show.
A filter of 20 terms, 188 nodes in all, over a table of 120 partitions kept JIT. On
PostgreSQL 18.6 it held a call with `seconds=2.0` for 11 s, and with the default limits it
failed after 11 s. Without JIT the query took at most 1.6 s.

If you send such queries, turn JIT off for the account of the route:
`ALTER ROLE reader SET jit = off`.

### Setting up the server

For `sslmode="require"` the server needs TLS: `ssl = on` and a certificate and
key in `postgresql.conf` (`ssl_cert_file`, `ssl_key_file`). For clients that
pass `ca_file`, issue the certificate from a separate CA in that file and list the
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

The following table describes direct execution; its rows for an attempt are
those of `postgres_rows`. The saved-result calls have
their separate workspace, lock and retention effects in
[Effects and resource end](#effects-and-resource-end); they are not covered by
the no-state statement below.

| Call | Database and network | Reads | Threads | Imports |
| --- | --- | --- | --- | --- |
| `import pietto.execution` | none | whether `OPENSSL_ia32cap` or `OPENSSL_armcap` is in `os.environ`, before the extension loads (see below); Python modules; reading a name other than an access, input, premise or limit class first imports its owner | none | no driver, no PyArrow, no saved-result job module (reading a saved-result name such as `save` or `create_workspace` first imports its owner) |
| `compile_query(...)` | none; no schema is read | `pietto.toml`, the selected sources and the contract under the project root; the installed Pietto files and the `pietto` distribution's `RECORD` | none | none |
| attributes, `repr()` of the value objects, `CompiledQuery`, `QueryBundle` and an unopened handle | none | none | none | none |
| `export_bundle(...)` | none | none; the bytes are encoded and compiled in memory | none | none |
| `load_bundle(...)` | none | the installed Pietto files and the `RECORD` of the `pietto` distribution, for the code identity; no project file, nothing looked up next to the bytes and no environment variable | none | none |
| `execute(...)`, with or without `values` | none | the installed code and its `RECORD` again, to bind afresh | none | none |
| `compile_checks(...)` | as `compile_query(...)` | as `compile_query(...)` | none | none |
| `check(...)` | as an attempt from `execute(...)` to the last batch; every rule's statements run in place of the one statement, and on `postgres_rows` and `postgres_adbc` beside `SAVEPOINT` and `ROLLBACK TO SAVEPOINT`, all in its READ ONLY transaction | as that attempt | as that attempt | as that attempt |
| `pa.schema(result)` | none | the `METADATA` and `RECORD` of pyarrow | none | PyArrow 27.0.0 if it was not already imported |
| entering, or the first `next()` | one TCP connection: TLS with channel binding unless `disable`, verified against `ca_file` when you give one, SCRAM-SHA-256; `BEGIN ... READ ONLY`; [`LOCK TABLE`](#locks) on the sources; a settings read; catalog reads that qualify the sources, between two reads of the session context | environment variable names; the `METADATA` and `RECORD` of pyarrow; the type of `/dev/null`; with `ca_file`, that file | one non-daemon `pietto-deadline-<attempt>` timer | PyArrow 27.0.0 |
| the first `next()` | a read of the session context, the statement timeout (`set_config`), then one prepared statement of at most 10 s; the whole result is read into client memory. A statement whose result has [lists](#bounded-collect-and-unnest) has the time that is left and a second `set_config`, of `client_connection_check_interval`, and its rows are read as you ask for them | none | as above | none |
| each later `next()` | a read of the session context before the batch is returned; with lists, more rows of the open statement | none | as above | none |
| the end of the result, or `close()` | a read of the session context, then `COMMIT` at the end, `ROLLBACK` before it; the connection closes. Before the end of a result with lists, `close()` cancels the statement over a second connection and sends `ROLLBACK` | none | the timer is joined (at most 3 s) | none |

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

### Locks

An attempt on `postgres_rows` or `postgres_adbc` first locks the relations that it
reads, with the tables under its views and the partitions of its tables, in
`ACCESS SHARE` mode, the lock that any `SELECT` takes, and only then takes its
snapshot. A session that truncates, rewrites or drops one of them waits until the
attempt ends; without the lock the snapshot, which is older than such a change, would
read the table as empty. An attempt that opens while another session is at such a
change waits for it, at most the 10 seconds of the statement timeout (`PIE-R3002`) or
the server's `lock_timeout` ([Server limits](#server-limits)). Reads and ordinary
writes wait for nothing.

PostgreSQL refuses `LOCK TABLE` for a materialized view, and to a role that has `SELECT` on some
columns of a table only. The attempt then locks its other sources, takes the missing locks right after its
snapshot, by a `SELECT` of no row, and ends with `PIE-R2007` `source_relation_conflict` where another
session reloaded, replaced or renamed a relation in between; run it again. It does so as well for what
`LOCK TABLE` does not reach: a materialized view below a view, and the tables that a
[row security](#row-security) policy reads. A row
security policy that was changed or dropped in between, and row security that was switched on or off, end
the attempt too. That such a table gets a policy more in that moment is not found.

On `mysql_rows` the reads that open the attempt hold each table's metadata lock until it ends, and MySQL
refuses a snapshot that is older than the table.

#### What an attempt does not notice

On PostgreSQL these changes wait for no attempt, and an attempt does not notice one that comes between its
check and its last statement. Make none of them while an attempt runs:

- **A role gets or loses a right** by which [row security](#row-security) decides: `BYPASSRLS`,
  `SUPERUSER` or the membership in another role, of the reader or of the owner of a view. The attempt may
  then read by the old right or by the new one, and `outcome.row_security` still says the old one. A role
  that no policy admits any more can get an empty result, where a new attempt is refused
  (`source_row_security_policy_missing`). `save_recoverable` runs a statement for each page, so a job that
  completes can hold rows of both.
- **A schema takes the name of a source's schema.** After `ALTER SCHEMA live RENAME TO old` and
  `ALTER SCHEMA staging RENAME TO live` the statement reads the table of the new `live`. The attempt has
  checked nothing of it, no type, no key and no row security, and finds it empty if it was loaded after
  the attempt began. Exchange the tables instead: `ALTER TABLE ... SET SCHEMA` and
  `ALTER TABLE ... RENAME` wait until the attempt ends.
- **A table gets a partition or a child** by `ATTACH PARTITION`, `INHERIT` or `INHERITS`. The statement
  reads its rows too, and the attempt has not checked it. Where the table has a default partition,
  `ATTACH PARTITION` waits until the attempt ends.
- **Two labels of an enum change places** by `ALTER TYPE ... RENAME VALUE`. A filter that names one of
  them then finds the rows of the other. A label that is gone ends the attempt with an error.

### Dropped handles

Garbage-collecting an open handle without closing it issues an
`UnclosedHandleWarning` (`PIE-R5002`) whose `outcome` has `end` `DROPPED`; a
handle that is still open at interpreter exit is reported the same way. It is a
`ResourceWarning`, which Python hides by default: run with
`-W default::ResourceWarning` or `-X dev` to see it. Pietto does no network I/O
at that point. The server session and its read-only transaction stay open until
the attempt's resources are garbage-collected after its deadline timer ran, or
until the process exits; the deadline itself cancels a statement that is
still running, and on `postgres_rows` it closes the connection of one that goes on
for 1.5 seconds after that. An attempt without a running statement keeps both. Interpreter exit waits for the deadline timer, up to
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
  the first `next()`, but for a result with [lists](#bounded-collect-and-unnest), whose rows
  it reads as you ask for them; `max_rows` and `max_bytes` limit only what is delivered to
  you, and exceeding them refuses the whole batch (`PIE-R3004`) instead of
  truncating it. Use `limit` to bound the native result.
- On PostgreSQL and MySQL, `Timestamp` and `UUID` source fields require the
  [qualified physical mapping](language.md#timestamp-and-uuid-source-meaning).
  PostgreSQL uses `timestamp without time zone` and `uuid`.
  MySQL uses `DATETIME` and `BINARY(16)`. Each attempt compares the decimal places of the
  seconds with those that the contract states.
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
  `pg_text` is refused with `PIE-R2007` (`source_column_type_mismatch`) before
  the statement, or under `verify="trust"` with `PIE-R3005`
  (`result_metadata_mismatch`). A `char(n)` column that is not declared
  `pg_char`, or a `pg_char` field over another type, is refused before the
  statement in every mode, whatever the query does with it once it reads it.
- A `string_agg` result of PostgreSQL has no declared width. Only the limits
  bound it: a row that needs more than `batch_bytes` fails the attempt with
  `PIE-R3004`.
- `Bytes` fields stored as PostgreSQL `bytea`, MySQL `BLOB` or `VARBINARY(n)`,
  or SQLite `BLOB` read as Arrow `binary`. Empty bytes and SQL NULL remain distinct.
  The PostgreSQL rows reader accepts both `hex` and `escape` bytea output.
  SQLite checks that each value is a BLOB. MySQL checks the
  binary character set, type flags and declared width before reading bytes.
  Each MySQL `BLOB` value must fit in 65,535 bytes and each `VARBINARY(n)`
  value in `n` bytes, also where MySQL returns it as `BLOB`. `mysql_rows` does not read a
  [`TINYBLOB`, `MEDIUMBLOB` or `LONGBLOB`](#mysql-sources) column.
  PostgreSQL `json` and `jsonb`, and MySQL `JSON`, read as Arrow `string`
  with the exact UTF-8 JSON text sent by the database. A database can
  reorder keys and change whitespace when storing JSON. SQL NULL becomes
  a null Arrow slot and JSON null becomes the four-character string `null`.
  Both Arrow types use 32-bit offsets. A saved result and a relay preserve
  these distinctions, including for a `union all`. See the
  [storage contracts](project-package.md#emission-contract-values).
- A query whose single-match requirements need runtime enforcement is blocked
  when compiled (`PIE-B1006`), as with `pietto emit-sql --project`.
- `compile_query` refuses a query in which a `let`
  [captures](language.md#relation-blocks-in-projects) a column of a table whose
  inner JOIN leaves out each row where that column is `None`, if the column
  comes from a set operation, a recursive walk or a `let` of that table, or from
  a value computed over a JOIN or over one of these. The code is `PIE-R1004`
  with `internal_compiled_export_requirement_expression_type`; `emit-sql` takes
  the query. An example is `customer_id` of a table that reads a `union all` and
  has `inner join customers on orders.customer_id == customers.id`. Let that
  table select the column of the other table, here `customers.id`, or a
  `coalesce` of its own.
- Only the literals of a `bind-safe` query can take other values (see
  [Values](#values)); a `preserve` query always runs with the literal values of
  its source. Declared parameters (see [Parameters](#parameters)) take the
  types that each route admits: on PostgreSQL and MySQL `Bool`, `Int`,
  `Float`, `Text`, `Decimal`, `Date`, `Timestamp` and `UUID`.
  [DuckDB](spec/duckdb-arrow-route-v1.md#admission) and
  [SQLite](spec/sqlite-project-v1.md#admission) accept `Int`, `Text`, `Bool`,
  `Float`, `Date`, `Timestamp` and `UUID`. DuckDB also accepts
  `Decimal(p, s)` up to 38 digits. Both routes take a UUID parameter
  as a result and in every condition. Supply every parameter by name,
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
  Version `0.2.10` refuses a bundle or saved-job record made under `0.2.9`
  or earlier because the code identity has changed.
  `load_bundle` refuses such a bundle's
  records with `PIE-R1005`, and every call given such a `job` but
  `inspect_job` refuses it with `PIE-R1009` and `detail`
  `job_code_mismatch`: `save` or `save_recoverable` with that `job`,
  `recover`, `retire_generation`, `open_saved_read`, `release_saved_read`,
  `publish_saved_generation` and `verified_export`. `recover` compares the records
  that it is given with the query first, so with those that you kept from the old
  release it gives `PIE-R1008` (`recovery_trust_mismatch`). The old bytes are
  preserved; use their matching old environment. Pietto supplies no
  migration or rewrite.
  `0.1.11` changed compiled marks from `(7, 1, 7, 1)` to `(8, 1, 8, 1)`
  once, and `0.1.12`, `0.2.0`, `0.2.1`, `0.2.2`, `0.2.3`, `0.2.4`, `0.2.5`,
  `0.2.6`, `0.2.7`, `0.2.8`, `0.2.9` and `0.2.10` keep them.
  Keep `pietto==0.2.9` for its retained bundles and jobs and `pietto==0.2.8`
  for its own. Recompile from source in the new environment.
  Recompiling does not convert saved results or rerun a query. Reading old
  results follows their separate format, code-identity and trust contract;
  rerunning is a new database execution (see
  [upgrading](project-package.md#installing-a-release)).
- The pin and the producer of a bundle are content identities, not signatures,
  and protect the bytes only when they come from your own records. There is no
  signing, registry or revocation.
- R2 reads the SQL of every page before it sends it: the relations, keys, orders,
  windows and placeholders of its own, and each value of the query as Pietto's emitter
  writes it there. So a page takes every value that the emitted SQL can hold, such as a
  conditional, `coalesce`, `nullif`, a range or a chained comparison, `in` and `not in`
  with a list, `not`, `same_value`, also in a JOIN `on`, a cast, a function call, an
  ordered `first` or `last`, `now()` inside another value, and a header parameter as a
  LIMIT, an argument of a window function or the offset of a frame. Before a workspace or a connection,
  `save_recoverable` and `recover` compare how the first page and the emitted SQL write
  each value, and refuse a query with PIE-R1004 `refinement_sql_not_admitted` when they
  differ or when the emitted SQL has a part that the pages do not know. They refuse an
  aggregate over a window, such as `count() window(order by id)`, with the same word,
  a set operation that [converts an operand's column](language.md#types-of-set-columns)
  or gives a `None` its type, and a MySQL query that returns a [`DATETIME` column of
  fewer than six decimal places](project-package.md#mysql-times-of-fewer-places).
  It is the last of their preparation checks, so a query that another of them
  refuses keeps that refusal, and `recover` makes it before its trust check
  (`recovery_trust_mismatch`) and only when its restated values and parameters
  bind; otherwise the workspace refuses the restatement. Should R2 still not read a
  first page on MySQL, the attempt ends `FAILED` there, with the same `PIE-R1004`
  `refinement_sql_not_admitted` in `failure`; on PostgreSQL the query is refused before.
- `save_recoverable` and `recover` take no query whose measures need
  [several SELECTs](language.md#measures-of-several-relations-in-one-query) or that has a
  [total](language.md#totals-and-shares), nor one that reads such a table or
  query: PIE-R1004 `measure_plan_not_admitted`, before any workspace
  access or connection. No recovery token has been qualified over rows that several
  aggregated relations join. `execute()`, `save`, `relay_live` and bundles take it.
- On both servers `save_recoverable` and `recover` refuse a query over a source whose
  contract gives a column as an [`enum`](project-package.md#enum-storages), read or not,
  with PIE-R1004 `recovery_form_not_admitted`: no page keeps the order of a declaration.
- On MySQL, `save_recoverable` and `recover` refuse a query in a form that
  `0.1.11` refused, including a header parameter in a place or of a type
  that `0.1.11` did not admit, a predicate or projection that requires
  the direct `Int` lower bound, the forms that Phase77 opens in `0.1.12`, each
  `Duration` and each `Instant`, also one that no output shows, each
  `same_value` in a JOIN `on`, a `Float` key of GROUP BY, DISTINCT or a window, a
  [set of `Float` rows](language.md#mysql-float-sets) other than `union all`, a column that
  holds [a number with a point](language.md#number-literals) in one of these places or in an
  equality with another such column, since `0.1.11` read the number as a `Float`, a set
  operation on `Decimal` columns of two types, but for a `union all` of numbers with a point,
  any set on `Date` or `UUID`, an `intersect` or `except` on `Timestamp`, the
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
  values and parameters bind, a `Timestamp` output
  [whose times are all constants of the file](language.md#timestamp-and-uuid-source-meaning)
  (`parameter_output_not_admitted`, as in `save()`).
  `recover` makes the check also when its restated values or parameters
  cannot bind. This check does not apply to ordinary execution, an ordinary
  `save`, bundles or PostgreSQL, and it takes every MySQL query that `0.1.11`
  compiled. Every page has an order, so it tests a `Float` for a value that
  can be zero
  [as an emitted statement with an order does](language.md#a-float-equality-that-mysql-answers-from-an-index).
  R2 takes a query with some forms that `0.1.11` refused alone: a comparison of an `Int`
  or `Decimal` with a `Decimal` of another type or of a number with a literal of another
  type, an aggregate in `having`, such as `count() > 1`, and under `distinct` or in a set
  operation a `+` or `-` of two `Decimal` fields of one type or a `*` of two `Decimal`
  fields. In a query that also
  holds a `not`, an `in` list, an inclusive chain, a conditional or a call such as
  `coalesce`, they are refused with the same word. So is a `Float` field beside an `Int`
  or `Decimal` field in each query.
- R2 refines a `where any(...)` or `where not any(...)` test, the rewrite of
  a retired `semi join` or `anti join`, as the JOIN it replaces only when it
  is an AND-composed part of a WHERE. `save_recoverable` and `recover` refuse
  one under `or` or in a `select` item, one over a let with `capture` lines
  and one whose predicate reads another block with `PIE-R1004`
  (`refinement_relation_read_not_admitted`); ordinary execution, an ordinary
  `save` and bundles accept them.
- `cancel()` asks the route's control owner to cancel a running attempt and
  returns `None`; its `Outcome` keeps the observed cancellation, transaction and
  cleanup facts. A deadline and server-side statement limit remain separate. On
  `postgres_adbc` neither bounds a server or network that stops responding:
  `execute()`, `save` and the other runs then return only when the server answers
  or the connection ends, which can be long after `seconds`. The other routes
  [end within about two seconds](#when-a-deadline-or-a-cancel-ends-an-attempt).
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
