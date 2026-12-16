# Pietto release notes

The notes of each release from the freeze release `0.2.3` start below,
the newest first. The notes of `0.1.2` to `0.2.2`, published before the
Phase82 freeze, are in the [archive](release-notes-archive.md), unchanged,
with every heading and anchor. [Upgrading](upgrading.md) lists the changes
since `0.2.2` in one place, each with the release that made it.

[0.2.7](#reviewing-changes-and-migrating-reports--027) ·
[0.2.6](#the-external-review-public-alpha-release-notes--026) ·
[0.2.5](#the-package-compilation-public-alpha-release-notes--025) ·
[0.2.4](#the-native-switch-public-alpha-release-notes--024) ·
[0.2.3](#the-02x-freeze-public-alpha-release-notes--023)

## Reviewing changes and migrating reports — 0.2.7

**Public alpha.** Pietto 0.2.7 adds checked changes, finite recursive
queries and more project SQL across the four targets. It ships as four
native wheels for CPython 3.13 and later. Check the
[support matrix](spec/support-matrix-v1.md) for the combinations with
receipts. Publication requires the matching files on the versioned GitHub
pre-release and on PyPI.

Jump to [upgrade steps](#upgrading-from-026), [exports](#export-postgresql-projects-to-cube),
[package fetching](#pietto-fetch-over-https), [SQLite](#sqlite-adds-joins-value-windows-and-expressions),
[DuckDB](#duckdb-arrow-supports-more-predicates-expressions-aggregates-and-joins),
[MySQL](#mysql-project-arithmetic-uses-native-decimal-widths),
[PostgreSQL](#compute-postgresql-integer-expressions-in-64-bits),
[capabilities](#check-whether-one-project-query-can-emit-sql),
[recursion](#express-graph-traversal-in-a-relation),
[changes](#review-changes-alongside-a-query),
[migration tools](#review-legacy-sql-and-dbt-reports-offline) or
[known limitations](#known-limitations-of-027).

### Breaking changes and repairs against 0.2.6

- Recompile from source after upgrading. Bundles and saved jobs belong
  to the installed code that produced them. Keep a matching environment
  with `pietto==0.2.6` for old state. There is no in-place conversion.
- Review generated SQL, diagnostic snapshots and result schemas.
  PostgreSQL can widen an integer before arithmetic. MySQL uses its
  native decimal result widths. Project checking can now warn about a
  filter dropping unmatched left rows or locate a missing sort key
  alongside an independent projection error.
- Verify package sources and update the [chain of dependency pins](project-package.md)
  when changing the graph. Pietto has no separate lock file. Check declared keys before relying on them.
  On PostgreSQL and MySQL, `verify_keys` defaults to false.
- Read the target-specific sections below before moving a query. A shared
  spelling can use different storage, precision, overflow and regular
  expression rules. The [compatibility policy](spec/compatibility-policy-v1.md)
  describes changes before the first stable release.

### Highlights

- Review DML and DDL next to the queries that use their shapes.
  `pietto check` checks a file, and `pietto emit-change` emits the SQL
  for one named change. No command applies that change to a database.
- Express a finite graph walk with an anchor, a step and an explicit
  choice between distinct results and bounded repeated walks.
- Explore project capabilities and use the new [examples](../examples/README.md)
  to compare generated SQL and emission contracts. PostgreSQL project
  rewrites require an explicit selection.
- Fetch pinned dependencies and export supported PostgreSQL projects to
  dbt or Cube. Separate [development tools](../tools/pietto-review/README.md)
  help review an existing warehouse, compare readers and inspect SQL
  migration candidates. Build these from the source tree.

### Upgrading from 0.2.6

Install `pietto==0.2.7` in a fresh environment with the extras your route
uses. Restart the editor server. Check the project, inspect emitted SQL
and compare results on representative inputs before running a replacement.
For changes to existing workflows see [Upgrading](upgrading.md).

### Export PostgreSQL projects to Cube

The alpha command `pietto export-cube --project ROOT --emission-contract FILE`
writes a YAML model to standard output. It maps sources to physical tables,
keeps VERIFIED SQL for tables and queries, and exposes fields as dimensions.
Map every source field in declaration order, even with `--kind source`.
A refusal leaves standard output empty. See [Cube export](spec/cube-export-v1.md)
for selectors, reserved names, text literal restrictions and an example
that adds a measure in a separate file.

### Package manifests are checked in linear time

Every command that loads a package, `check --project` and `pietto fetch`
among them, now checks the `[[assets]]`, `[[dependencies]]`,
`[[capability_requirements.entries]]` and `[[extension_signature_selectors]]`
entries of a package manifest, and the capability profile, fact, target and
overlay entries of a project's `pietto.toml`, in time that grows with their
number, where `0.2.5` took time that grew with its square: a manifest near
its 1 MiB limit, with about 18,000 assets, took seconds each time it was
read. The diagnostics do not change.

### A dependency's `source` and the package stream

A `[[dependencies]]` entry of a package manifest, in schemas 1 to 3, may now
name a `source`: an https location such as `https://pkgs.example/streams`,
under which the dependency's stream is the file named by its pin. Every
command that reads the package tree checks its spelling, and only
`pietto fetch --sources` reads the location. Two entries of one manifest that differ only in their `source` now
conflict, and the conflict names each `source` after the entry's resolved
path (`resolved='deps/geo' source='https://pkgs.example/streams'`).
[Projects and packages](project-package.md#laying-out-a-package-root-project)
gives the grammar and a standard-library script, `package_pack.py`, that
writes a package's stream: the one file whose SHA-256 is the package's pin.
A manifest without `source` reads exactly as before. `0.2.6` and earlier
refuse a manifest whose entry has a `source`, even in a package placed by
hand.

| Case | Before | After |
| --- | --- | --- |
| an entry with a valid `source` | `config_schema`: `Package manifest dependencies[N] contains unsupported key: source.` | accepted; only `pietto fetch --sources` reads the location |
| an entry with an invalid `source` | the same `config_schema` | `config_schema`: `Package manifest dependencies[N].source is not a valid https location: <reason>.`, or `... .source must be a string when present.` for a value that is not a string |
| two entries that differ only in `source` | the same `config_schema` | `project_path`: `Dependency conflict (non-identical dependency occurrences converge on one authority): ...`, naming each `source` |

### `pietto fetch` places pinned dependency packages

A new command, `pietto fetch --project ROOT --from DIR`, places each
dependency package of a `schema_version = 4` project whose directory is
missing, from the package's stream in a local directory: the file that
`package_pack.py` writes, named by the package's pin. `--from` may be given
more than once and is tried in order. Each stream must match its pin and
pass every rule that loading the package checks before anything is written;
fetch only creates, never overwrites, and on any refusal removes what the run
created. After the project loads as `check --project` loads it, fetch prints
`placed NS/NAME@VER at <mount> from <location>` or
`present NS/NAME@VER at <mount>` for each package. It writes text only, is
refused on Windows, and is kept alpha with the stream format and the
manifest's `source` key
([Fetching dependencies](project-package.md#fetching-dependencies)).

| Case | Before | After |
| --- | --- | --- |
| `pietto fetch ...` | usage error: `pietto: error: argument command: invalid choice: 'fetch' (choose from check, emit-sql, explain, migrate, fmt, lsp)`, exit 2 | the run described above; a refusal prints `pietto fetch: error: <kind>: <text>` (`fetch_location`, `fetch_content` or `fetch_destination`) or the loader's errors as `check --project` prints them, exit 2 |
| `pietto fetch --sources ...` without `--ca-file` | the same usage error | usage error: `pietto fetch: error: --sources needs --ca-file`, exit 2 |
| `pietto fetch` on Windows | the same usage error | `fetch_destination`: `pietto fetch is unavailable on Windows; place each package directory by hand.`, exit 2 |
| `pietto --help`, and the usage line of every error of the main parser | `{check,emit-sql,explain,migrate,fmt,lsp}` | `{check,emit-sql,explain,migrate,fmt,lsp,fetch,export-dbt,export-cube,capabilities,emit-change}`; `--help` also lists `fetch` with its help line |

### `pietto fetch` over HTTPS

`pietto fetch` now also takes https locations, `--from
https://pkgs.example/streams --ca-file ca.crt`, and with `--sources` fetches
a dependency that is in no `--from` location from the `source` of the entry
that declares it. Each GET is `GET <location>/<pin>`, one per connection and
one at a time, over TLS 1.3 or 1.2 verified against the CA file alone, with
no proxy, credential, cookie, compression, retry or redirect; only a 200 with
one `Content-Length` of at most 64 MiB is taken, a 404 or 410 moves on to the
next location, and the stream must still match its pin before any of it is
decoded. A GET has 60 seconds and the run 10 minutes, counted only while
fetch waits on the network. A `source` may name only a DNS name on port 443;
the CA file is the boundary for what it may reach
([Fetching dependencies](project-package.md#fetching-dependencies)).
GitHub release assets answer with a redirect, which fetch does not follow:
download them with `gh release download` or `curl -L` and pass the directory
with `--from DIR`.

| Case | Before | After |
| --- | --- | --- |
| `pietto fetch --from https://... --ca-file FILE` | usage error: `pietto: error: argument command: invalid choice: 'fetch' (choose from check, emit-sql, explain, migrate, fmt, lsp)`, exit 2 | the GETs described above; without `--ca-file`, `fetch_location`: `Location <LOCATION> is an https location; pass --ca-file.`, exit 2 |
| `pietto fetch --sources --ca-file FILE ...` | the same usage error | each dependency in no `--from` location comes from its declarer's `source` |
| a transport failure of `pietto fetch` | the same usage error | `fetch_transport`: the host is not resolved or connected, TLS fails (`certificate` or `handshake`), another HTTP status (3xx included), a malformed response (with its stage), the time limit, or an unusable CA file; exit 2, and nothing of the run is left |

### dbt models from a PostgreSQL project (alpha)

`pietto export-dbt --project ROOT --emission-contract FILE --prefix NAME
--output DIR [--module LOGICAL_MODULE] [--kind {table,query}] [--name NAME]`
writes the selected tables and queries of a PostgreSQL project as a new dbt
package ([dbt export](spec/dbt-export-v1.md)): one model
`<prefix>_<name>` per statement whose SQL is the statement's VERIFIED `sql`
after one `-- depends_on: {{ source(...) }}` line per relation it reads,
`models/_pietto_models.yml` with an enforced column contract and
`config.meta.pietto`, `models/_pietto_sources.yml` with the relations the
models read, and `dbt_project.yml` with
`require-dbt-version: [">=1.12.0", "<2.0.0"]`, written last. A statement
that ends in ORDER BY or LIMIT keeps it; its keys go into
`config.meta.pietto.order_by` and the model's description. The run writes
nothing on any refusal: a statement that is not VERIFIED, and every refusal
that `emit-sql --project --all` makes, print as there; the export's own
refusals print `pietto export-dbt: error: dbt_statement: ...` (exit 1) or
`dbt_input` (exit 2), among them query header parameters, an order key
outside the output, `collect` and `uuid` columns, names that are not
lowercase snake case or longer than 51 bytes, model names that dbt would
build over a relation of the contract, and characters that YAML or Jinja
would read; a tree over 64 MiB is `batch_output_limit`. It writes on Linux
and Windows and refuses on macOS with `batch_output_platform`. It is
witnessed with dbt Core `1.12.8` and dbt-postgres `1.11.0` on Linux x86-64:
a package that it writes parses offline and builds against PostgreSQL 18.6
as views and as tables, in dbt's default mode and under `--warn-error`,
each model holding the rows of its VERIFIED SQL
([support matrix](spec/support-matrix-v1.md#features-by-target)); no
other dbt minor or materialization is verified. It exports
no data tests, no `ref()` and no other dialect, and has no JSON output or
Python API. If several sources map to a physical table that a model reads,
the exporter checks the column names from all its contract mappings in
contract order, even if the model uses only one alias. An exact repeat
names one column. A case-folding collision or a forbidden column name
refuses the export with `dbt_input` (exit 2) before writing any files.
The command, the tree and its texts are alpha. `pietto --help`
and the main parser's usage and invalid-choice messages now list
`export-dbt`.

### Packages share a dependency that they declare alike

Two packages of a `schema_version = 4` package tree may now declare one
dependency: when their `[[dependencies]]` entries name the same namespace,
name, version and `sha256` and their paths resolve to the same
project-relative path, such as `deps/model` in the root's manifest and
`../model` in `deps/queries/pietto-package.toml`, the dependency is one
package, verified and checked once, and each of them imports it with its own
`package:` target. `check`, `emit-sql`, `explain` and `fmt` with
`--project`, `pietto lsp`, `pietto.compiler.compile_sql` and `compile_all_sql`,
and `pietto.execution.compile_query` read such a tree. `0.2.6` and earlier
refuse it as `project_path`
`Dependency diamond: ... the no-winner policy rejects deduplication.`, a text
that no command gives any more.

Entries that differ still refuse the tree, as
[Projects and packages](project-package.md#what-is-checked) lists: another
version or `sha256`, two directories for one namespace and name, one
directory at two project paths, or a package's second entry for the
dependency that differs from its first in path or `source`. Pietto selects no
version: two versions of one package in a tree stay refused. A conflict now
names every entry that reached the package, in the order the graph is
walked, then the conflicting one, where it named only the first and the
conflicting one; a stale pin in one of two entries is refused naming its
declarer, as its own `project_resource` when its entry is reached first and
as a conflict otherwise.

| Case | Before | After |
| --- | --- | --- |
| two packages declare one dependency alike | `project_path`: `Dependency diamond: ...` | accepted: one package with an edge from each |
| a conflict after a package accepted two entries | names the first entry and the conflicting one | names all three |

In the conformance corpus, the five cells of
`harvest-project/120f92471068713e` (`check --project` JSON and text,
`fmt --project --check`, and `explain --project` JSON and text), a tree whose
root module does not parse and whose packages share a dependency, now report
the root module's PIE-P1000 diagnostics (exit 1) instead of the diamond
refusal (exit 2); they stay registered differences from `0.2.3` (RG-PC-1,
RG-PC2-1, RG-PC2-3).

### Fetching a shared dependency

`pietto fetch` places a shared dependency once and checks every declaration
against the installed bytes. For a directory declared by the root it uses
the root's pin and, after all `--from` locations, only the root's `source`
with `--sources`. A conflicting coordinate or pin fails as `project_path`.

For a dependency declared only by other packages, the first declaration
reached supplies the source hint. Every root dependency leading to that
directory must allow its placement. A violation gives `fetch_destination`
and fetch cleans up its new entries. The
[shared model example](project-package.md#sharing-the-model-between-two-packages)
shows how to keep the pins aligned.

On Linux a missing parent declared by the root can also follow a nested
dependency using the [creation check](project-package.md#fetching-dependencies).
Fetch leaves pre-existing package directories untouched.

### `to_scipy_coo`: sparse arrays beyond 4,096

`pietto.interop.to_scipy_coo(batch, row, column, value, shape)` turns one
open `ResultBatch` into a canonical `scipy.sparse.coo_array` whose shape may
reach 2147483647 (`2**31 - 1`) in each dimension, where `to_scipy_csr` stops
at 4096: coordinates such as user and item ids. It admits what
`to_scipy_csr` admits, three distinct non-nullable fields, `Int` row and
column coordinates and an `Int` or `Float` value, and refuses everything
else in the same order, with the same messages but for its own name and
shape bound. Each record is one entry, in row-major order, with int32
coordinates and the value field's dtype; a repeated coordinate is refused
before SciPy is imported, never summed. The arrays share no memory with the
batch, and `has_canonical_format` is set only after Pietto has checked the
order of the built coordinates. A coordinate that two batches repeat is
summed by SciPy when you add their arrays; grouping the query by both
coordinate fields prevents it
([SciPy](interop.md#scipy)).
The function needs the `interop-scipy` extra, whose pin is unchanged, and it
is frozen from this release with the rest of `pietto.interop`; the other six
functions are unchanged.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `pietto.interop` | `__all__` and the module's docstring | six functions | seven: `to_scipy_coo` added; a difference from `0.2.3` (RG-P86-1) |
| `pietto.interop.to_scipy_coo` | a batch of admitted fields | `AttributeError` | a canonical `coo_array` |

### Declared-key checks on the PostgreSQL routes

`PostgresDeploymentPremise` takes `verify_keys`, keyword-only and `False` by
default. With `verify_keys=True`, an `execute()` attempt on `postgres_rows` or
`postgres_adbc` of a statement that joins sources and aggregates, an
aggregate window over JOIN rows included, checks every declared
`unique(...)` key of each source relation that it reads, under Pietto's `==`,
as the last step of opening: one `GROUP BY ... HAVING (count(*) > 1) LIMIT 1`
statement per key in the attempt's own READ ONLY transaction, before any
statement or batch. Two rows equal under a key fail the attempt with
`PIE-R2007` and `detail` `POSTGRES_SOURCE_UNIQUE`; the error carries no
value ([Declared-key verification](execution.md#declared-key-verification)).

On a duplicate, `failure.relation` gives the physical namespace and
relation as a pair and `failure.key_fields` gives the column names in
scan order. Both optional fields default to `None` and stay out of `repr`.

With the field off nothing changes: no statement is added, and the
premise's `repr()` is as before. A `verify_keys` that is not exactly a `bool`
is `PIE-R1002`, with the premise's `POSTGRES_DEPLOYMENT_PREMISE_SCOPE` or
`POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE` detail, before any connection, and
`save`, `save_recoverable`, `recover` and `relay_live` refuse a premise with
`verify_keys=True` with `PIE-R1002` `PREMISE_VERIFY_KEYS` before they open a
workspace, sink or connection. `0.2.6` and earlier have no such field there:
passing it raises `TypeError`.

**Upgrading Python snapshots.** Rebuild any application cache that used
Python pickle to store `Failure` objects from earlier versions. Such
objects may load without the two new fields and then raise
`AttributeError` during comparison or hashing. Pietto's saved results
and compiled bundles do not use these snapshots.

### Declared-key checks on `mysql_rows`

`MySQLDeploymentPremise` takes `verify_keys`, keyword-only and `False` by
default, as `PostgresDeploymentPremise` does. With `verify_keys=True`, an
`execute()` attempt on `mysql_rows` of a statement that joins sources and
aggregates checks every declared `unique(...)` key of each source relation
that it reads, under Pietto's `==`, as the last step of opening: one
statement per key in the attempt's own READ ONLY transaction, before any
statement or batch, with `COLLATE utf8mb4_0900_bin` on `Text` fields and a
`CASE` that groups a `Float` `-0.0` with `0.0`. Two rows equal under a key
fail the attempt with `PIE-R2007` and `detail` `MYSQL_SOURCE_UNIQUE`; the
error carries no value
([Declared-key verification](execution.md#declared-key-verification)).

Each check carries `MAX_EXECUTION_TIME` of the attempt's time left, at most
10 seconds, so the server ends it itself; a check that this limit ends is
`PIE-R3002`, or `PIE-R3001` once the attempt's deadline has passed. Under
`serializable`, InnoDB holds a shared lock on every row that a check reads
until the attempt's transaction ends; `stable` takes none.

On a duplicate, `failure.relation` gives the physical namespace and
relation as a pair and `failure.key_fields` gives the column names in
scan order. Both optional fields default to `None` and stay out of `repr`.

With the field off nothing changes: no statement is added, and the
premise's `repr()` is as before. A `verify_keys` that is not exactly a `bool`
is `PIE-R1002` with the premise's `MYSQL_DEPLOYMENT_PREMISE_SCOPE` detail
before any connection, and `save`, `save_recoverable`, `recover` and
`relay_live` refuse a MySQL premise with `verify_keys=True` with `PIE-R1002`
`PREMISE_VERIFY_KEYS` before they open a workspace, sink or connection.
`0.2.6` and earlier have no such field there: passing it raises `TypeError`.

### A WHERE test that drops unmatched rows in a project

An EXPLICIT_MODULES project now gets the single-file warning `PIE-S2383`
for one ordinary `left join` when a WHERE test such as `o.amount > 100`
rejects its unmatched rows. Project checking, compilation diagnostics and
the editor identify the first such test once per relation. A condition
in `on` can keep customers without a qualifying order. An `inner join`
makes the intent to keep only matches explicit. The warning itself changes
no SQL or exit codes. Its bytes count toward the document
and batch limits. A document near its limit may exceed it and trigger
the usual fallback or refusal. Conformance row `RG-R-12` covers the
text and JSON diagnostics of project `check` and `explain`.

### The `--rewrite-rules` option (alpha)

`emit-sql --project`, in both forms, takes `--rewrite-rules {off,v1}`, and
`compile_sql` and `compile_all_sql` take the keyword `rewrite_rules`, `"off"`
or `"v1"` ([rewrite rules](language.md#rewrite-rules)). `off`, the
default, keeps every byte of the default compile. A rule set asks for the
compiler's rewrites on PostgreSQL 18.6 project emission only. A PostgreSQL
emission with `v1` and no site of a `v1` rule gives the default compile's
JSON document, and its VERIFIED text output gains only the line
`rewrite_rules: v1` after its `literal_policy:` line. No JSON document gains
a member. The option, its keyword and values and its text line are alpha.

With a value other than `off`, a MySQL, DuckDB or SQLite emission is BLOCKED
with PIE-B1003 `rewrite_rules_not_admitted_on_target` at the statement,
beside its other blockers: on DuckDB and SQLite as rule 3a of their rule
tables, after `literal_policy_not_admitted_on_target`, and on MySQL after the
contract's `inconsistent_declared_scope` blockers and
`target_release_not_reviewed` and before every other blocker of the default's
document, alone for a statement that the default verifies. Its suggestion is,
on MySQL, `MySQL emission takes --rewrite-rules off only; rewrite rules are
reviewed for PostgreSQL 18.6`, and the same with `DuckDB` or `SQLite`. A value
outside `off` and `v1` is a `usage` error (exit 2), which `compile_sql` and
`compile_all_sql` return as its document; a single file, `check` and
`explain` report the option as an unrecognized argument, and
`compile_query`, `execute()`, bundles, jobs and relay take no such argument.

The help and usage texts that list the option change: `emit-sql --help`, the
project `--help` of both forms and the usage text of a text-format usage
error, fifteen corpus cells registered under PL.150 (2) (`RG-P88A-01` to
`RG-P88A-15`), and the signatures of `compile_sql` and `compile_all_sql`.

### Rule set `v1`: `not in` as guarded NOT EXISTS reads (alpha)

With `--rewrite-rules v1` (or `rewrite_rules="v1"`), a PostgreSQL 18.6
project emission writes each `x not in r` that rule R1 proves as three
NOT EXISTS reads of the same relation, `(NOT EXISTS (SELECT 1 FROM <block>
AS e<n> WHERE e<n>.<column> = x) AND NOT EXISTS (SELECT 1 FROM <block> AS
e<n> WHERE e<n>.<column> IS NULL) AND (x IS NOT NULL OR NOT EXISTS (SELECT 1
FROM <block> AS e<n>)))`, in place of `(x NOT IN (SELECT ...))`. WHERE keeps
the same rows ([rewrite rules](language.md#rewrite-rules), R1's law). Both
rules first check evaluation safety across the entire statement.
A remainder in an upstream projection, a row let or another WHERE test
can otherwise introduce a division by zero. When the check cannot prove
safety, the statement keeps its original SQL. R1 then proves a test that
is the WHERE's condition or one of its `and` conjuncts,
whose `x` is a field read or a literal written inline (no placeholder), and
whose `r` is a source or a chain of single-input projections with only row
lets and filters. All their expressions must be field reads or inline literals
because the NULL guard can run before the outer scan. Every other test
keeps the default compile's form. A rewritten
statement's JSON document differs from the default's only in its `sql` and
`ranges`, whose new roles are `not_in_match_open`, `not_in_match_equal`,
`not_in_null_open`, `not_in_null_close`, `not_in_empty_open`, `not_in_close`,
`not_in_from`, `not_in_where` and `not_in_sentinel`; a statement that the
default compile does not verify, or whose rewritten SQL would pass a
contract limit, keeps its default document. `off`, the default, changes no
byte.

### Rewrite rule R3: a DISTINCT over distinct input (alpha)

Rule set `v1` of `--rewrite-rules` (and `rewrite_rules="v1"` of `compile_sql`
and `compile_all_sql`) gains its rule R3
([rewrite rules](language.md#rewrite-rules)). On PostgreSQL 18.6
project emission, after the statement passes the evaluation safety check,
a `select distinct` whose input already carries a key over
the fields it compares, unique in every database state with NULLs equal, is
written as a plain `SELECT`: the keys of a GROUP BY, the row of a
`select distinct` below, the empty key of a `limit 0` or `limit 1` input, and
their images through the operators that keep them. A key that rests on an
authored `unique(...)`, one whose origin the compiler cannot trace, one that
the selection drops and the DISTINCT's own key never serve; such a DISTINCT
keeps its form, as does one over a GLOBAL aggregate, whose row carries no key
yet, and one over a GROUP BY whose input's declared key survives the grouping.
A fallible projection such as `1 % v` also keeps the original statement.
Removing DISTINCT could otherwise let LIMIT skip the division by zero.
The rewritten statement's JSON document differs from the default compile's
only in its `sql` and that SQL's `ranges`; a statement that the default
compile blocks keeps the default's document. With `off`, the default, nothing
changes.

### Deduplicate direct columns and compare Boolean values

Single files can use `select distinct` on direct columns of one typed
PostgreSQL, MySQL or SQLite source, including nullable columns and
aliases. Only visible keys can order the rows. All three admit `Bool`,
`Int` and `Text`. PostgreSQL and SQLite also admit `Float`, and PostgreSQL
and MySQL also admit `Date`, `Timestamp`, `Decimal` and `UUID`. MySQL
still reports PIE-S2334 for a `Float` column in this form.

SQLite single files can count distinct finite floats and filter with
inclusive ranges and `in` or `not in` lists of the same type. A NULL in
the list leaves a non-match unknown.

PostgreSQL and MySQL projects accept all six Boolean comparisons,
including `where paid == True`. Use `same_value(a, b)` to match two NULLs.

### MySQL projects can combine counts, group tests and window aggregates

MySQL project SQL now checks the operands of a conditional count,
`any` or `all` over a group, and multi-column `count_distinct` independently
of the surrounding query's exact layout. For example, a query can select
`sum(1 for r in group if r.flag)` beside `count_distinct(text, flag)`.
Only true predicates contribute to the count. On empty input the count
is zero, `any` is false and `all` is true. A distinct tuple can read
signed `Int`, `Bool` and binary-collated, non-padding `Text` fields.
A NULL in any position excludes that row from the distinct count.

Windows can count rows or a direct `Int`, `Date`, `Timestamp` or `UUID`
field, and take `min` or `max` of `Int`, `Date` or `Timestamp` fields.
An empty frame returns zero for counts and NULL for extrema. Pietto
casts window extrema of `SMALLINT` and `INT` to `SIGNED` so the result
has the same 64-bit representation through a derived table.
Several calls can use the same named frame with literal offsets. Pietto
keeps each use and its place in the literal policy during compiled replay.

When MySQL rejects a conditional count, group test, distinct tuple or
window aggregate, the suggestion points to the supported operands or
functions. A tuple containing a Decimal field still needs PostgreSQL.

### MySQL projects can truncate dates, shift months and reuse the statement clock

`date_trunc("month", d)` keeps a `Date`. Truncating a `Timestamp` also
supports hours and minutes and returns `DATETIME(6)`. Calls can nest.
`add_months(d, n)` uses MySQL's end-of-month rule, so January 31 moves
to February 29 in a leap year. `now()` and `date_of(now())` use the same
UTC statement time in SELECT expressions and WHERE predicates.

`lag` and `lead` accept static text defaults on a `VARCHAR` using
`utf8mb4_0900_bin` with NO PAD. The column's length and the literal's
UTF-8 byte length must each be at most 512. A larger result can change
the wire type when the query reads it from a derived table.

### SQLite adds joins, value windows and expressions

Use `select distinct` on direct Int, Text, Bool and Float fields of one
SQLite source or of supported joins. Repeated NULLs in a column compare
alike for DISTINCT. Projects compare Text byte for byte even on columns
declared with `NOCASE`. Single files assume `BINARY` collation.
`count_distinct` now accepts a finite Float field and ignores NULLs.

An inclusive range such as `1 <= amount <= 10`, and `in` and `not in`
lists, accept operands of one type. A NULL option keeps SQL's three-valued
logic. For example, `amount not in (1, None)` passes no rows.

Both SQLite entry points now emit conditional expressions, `coalesce`,
`nullif`, `same_value`, `concat`, `trim`, `contains` and `starts_with`.
Projects can also use `len`, `substr` and `replace` on text columns.
Single files need a literal text input for `len` and `substr`, and a
literal search string for `replace`, since SQLite can store embedded NUL.

Use `sign`, `Float` and `Text` on an Int, unary `+` on either numeric type
and unary `-` or `abs` on a Float. Signed integer literals include the
64-bit minimum. Project `count`, `min` and `max` also accept Int arithmetic
when every intermediate value stays in range. Windows can count Text
and Bool fields or average an Int field over a cumulative frame or a
whole partition.

SQLite projects can also use RIGHT, FULL and CROSS joins. Match two
Int, Text, Bool or Float fields of the same type using `==` or `same_value`.
Only `same_value` matches two NULL keys. CROSS pairs every row with
every row of the new input and takes no `on` clause.

Projects can use `lag`, `lead`, `first_value`, `last_value` and `nth_value`
with a direct field from one source. Projects also support `percent_rank`,
`cume_dist` and `ntile`.
Window offsets, positions, bucket counts and defaults must be literals.

The PIE-B1003 suggestions for unsupported query shapes, expressions and
aggregates describe the [SQLite project limits](spec/sqlite-project-v1.md#admission).

SQLite single files and projects can read `Bytes` from `BLOB` columns.
Test for NULL or compare two such columns with `==` and `!=`. The project
contract uses `sqlite_blob` storage and the `bytes` domain. The file route
returns Arrow binary data, preserving embedded zero bytes and empty values.

### DuckDB Arrow supports more predicates, expressions, aggregates and joins

- DuckDB Arrow projects can use `select distinct`, `count_distinct` of one
  or more direct fields, same-type field comparisons, Boolean tests,
  inclusive ranges and value lists. A multi-field count skips a row when
  any argument is NULL. A distinct result can order by selected fields.
- DuckDB also emits one level of [scalar expressions](spec/duckdb-arrow-route-v1.md#scalar-expressions)
  over fields or group keys, including date and time extraction, text
  operations, NULL handling, conditionals and integer conversions. Boolean
  calls can filter source rows. Refusal hints for relations, projections,
  aggregates and field types reflect these additions.
- DuckDB now proves integer signs, division and remainder from input ranges
  and widens exact Decimal operands before addition, subtraction or
  multiplication. Decimal results must fit 38 digits. `avg(Int)` casts
  inputs to `DOUBLE`. Float sums, averages, variance and standard deviation
  reject non-finite results with `DUCKDB_FLOAT_OVERFLOW`.
- DuckDB supports `right`, `full` and `cross` JOINs, plus both backward
  `asof` forms. The latest-row test keeps all latest ties when the
  declared key is unchecked. Outer joins preserve unmatched rows.
- `Bytes` and `Json` can be read directly and tested for NULL. Binary
  equality compares octets. JSON keeps its validated text, so `null`
  remains distinct from SQL NULL. `matches` uses DuckDB's regular
  expression syntax and character classes.

### MySQL project arithmetic uses native Decimal widths

Projects can combine signed integer fields, integer literals and typed
integer parameters with direct Decimal fields using `+`, `-` or `*`.
Decimal signs preserve the input precision and scale. Addition and
subtraction can also combine Decimal fields of different scales.

For `cash: Decimal(9, 2)`, `cash * 2` now reports `Decimal(29, 2)` in the
result schema, up from `Decimal(28, 2)`. The SQL stays the same. MySQL
assigns 20 digits to an integer cast to `SIGNED` and 19 to a `BIGINT`
column. A literal or parameter therefore gives `Decimal(23, 2)` for
`cash + n` and `Decimal(29, 2)` for `cash * n`. A `BIGINT` column gives
`Decimal(22, 2)` and `Decimal(28, 2)`. A result requiring more than
65 digits or 30 fractional digits is blocked with PIE-B1002.

### Comparisons and expressions beside a JOIN

PostgreSQL and MySQL projects allow one `None` bound on an inclusive
comparison chain. The result is false if the other bound fails and NULL
otherwise. Both targets recognize `Timestamp(6)` source fields with the
existing microsecond contract.

In MySQL projects a JOIN can read a filtered query whose predicate uses
a conditional. Aggregates over a JOIN can use calls such as
`count(lower(r.label))`. Changing a comment or adding an unrelated definition
leaves their SQL unchanged. The checks on a joined WHERE or ON still apply.

MySQL single files combining ASOF and FULL JOIN now tolerate whole-line
comments, blank lines, CRLF and repeated spaces in the query. Both the
source form and emitted SQL still have to match a qualified example.

### Compose MySQL text expressions

Use `concat(code, "雪", code)` with a bounded text column. MySQL projects
cast the result to the sum of the character bounds in the shared text
profile. A NULL argument makes the result NULL. Pietto checks the width
against the server packet limit before execution.

You can also use `lpad(code, 6, "0")` inside a filter or a query with
joins, ordering or a limit. A longer code passes through unchanged. Use
a row `let` to name a calculated input before padding it. The width must
be proven between 0 and 256.

### Project sources can return binary fields and JSON documents

Read `Bytes` on PostgreSQL, MySQL, DuckDB and SQLite. Test for SQL NULL
or compare byte fields for equality and inequality, including empty values
and embedded zero bytes. PostgreSQL, MySQL and DuckDB also support direct
`Json` reads and SQL null tests. The result carries the database's JSON
text. JSON `null` remains a present value.

Invalid storage declarations now list the new storage choices. The SQLite
single-file diagnostic for unsupported types identifies the field or
expression and its type. Error codes and source locations stay the same.

See the [project storage contracts](project-package.md) for the
corresponding representations.

### MySQL project rounding preserves ties and Decimal result widths

`round(price, 1)` rounds a Decimal halfway between two tenths away
from zero. Both literal policies return the same precision and scale,
including when a carry adds a whole digit. For example, rounding
`9999999.99` of type `Decimal(9, 2)` to tenths gives `10000000.0`.

`round(ratio)` rounds a Float field or literal to the nearest whole
number. A literal can have one leading sign. For example, `round(-2.5)`
gives `-3.0`. The generated formula reads the operand several times,
so a nested Float call stays blocked with PIE-B1003.

### MySQL projects accept typed UUID parameters

`where identifier == wanted` compares the binary UUID field with
`UUID_TO_BIN(?, 0)` when `wanted` is a UUID parameter. The field remains
unchanged, and each read binds the corresponding canonical UUID in SQL
order. A direct SELECT item can return a parameter as an Arrow UUID,
including a nullable parameter. The driver checks its parameter origin,
binary metadata and sixteen-byte width.

### PostgreSQL and MySQL support native regular expression searches

`matches(text, pattern)` now works in PostgreSQL and MySQL projects and
in MySQL single files. It uses PostgreSQL's `~` operator or MySQL's
`REGEXP_LIKE` with case-sensitive matching. A NULL input gives NULL.
Both operands may be project Text parameters. The selected engine
interprets the pattern at execution time. Pattern syntax and errors can
differ between engines.

### DuckDB projects can combine analytical queries

Use ranking, navigation and aggregate windows, derived tables, local
relations and set operations over Arrow inputs. Ordered frames retain
their bounds. UNION, INTERSECT and EXCEPT retain the requested ALL or
DISTINCT semantics. A nonempty typed VALUES relation can accompany an
Arrow source. Scalar subqueries return NULL for no rows and fail on a
second row. The [route specification](spec/duckdb-arrow-route-v1.md#admission)
lists the supported combinations, aggregates, types and remaining limits.

DuckDB also supports case-sensitive `like` and `not like`, UTC statement
time, calendar month shifts and rounding with ties away from zero. The
hints on refused relation and JOIN shapes now name the relevant limits.

### SQLite accepts more text, aggregate and join expressions

Single files and projects support native `lower` and `upper`, which
change ASCII letters only. For example, `lower("ÉCOLE")` gives `"École"`.
They also accept literal suffix tests, filtered counts, group `any`
and `all`, and ordered `string_agg`. Projects gain case-sensitive
literal patterns, bounded padding and more JOIN conditions.

A SQLite project may sum mixed signs when the compiler proves that
every partial sum fits. A bound can follow from a filter, a group or
partition key, or a declared unique key with a sufficiently small
domain. The file route checks supporting keys. A duplicate fails with
`PIE-R2007` and `SQLITE_SOURCE_UNIQUE` before the query runs. See
[SQLite project SQL](spec/sqlite-project-v1.md).

Conformance row RG-R-31 covers nested ASCII functions and the remaining
Date field refusal.

### MySQL projects keep unmatched rows and check integer frame sums

A [FULL JOIN](language.md#mysql-project-full-join) on supported field
equalities keeps duplicates and unmatched rows from both sides.
Integer window `sum` checks the signed 64-bit limits and `avg` converts
each input to DOUBLE. Both return NULL for an empty frame. Direct
finite DOUBLE fields support `stddev`, `variance`, `pvariance` and
`pstdev`. Overflow can fail the statement. Conformance rows RG-R-27
and RG-R-28 record the newly verified forms.

### MySQL projects can run typed VALUES without a physical table

SQL generation, query export and execution accept a verified VALUES
statement with no physical input. Deployment, session, parameter and
result checks still apply. Recovery still refuses VALUES with
`PIE-R1004`. Conformance rows RG-R-29 and RG-R-33 cover the table-free form
and the compile request. RG-R-30 records the remaining Float equality
refusals after the source blocker is removed.

### Decimal parameter declarations use the source type limits

`Decimal(p, s)` parameters accept up to 65 total digits with scale
from zero through the precision. Invalid declarations retain `PIE-S2353`
with the revised bound. SQL generation checks the selected target even
when a parameter goes unread. PostgreSQL project fields, parameters and
results may use all 65 fractional digits. DuckDB supports up to 38 total
digits. Result verification also rejects wider DuckDB decimal128 metadata,
even at scale zero. MySQL still limits scale to 30 and reports an unsupported
parameter at emission with `PIE-B1003`. An execution binding must fit
exactly. See [numeric types](numeric-types.md#choosing-a-precision-and-scale).

Conformance row RG-R-32 records the `PIE-S2353` message change for
invalid declarations in project checks and explanations.

### More integer calculations and window results

MySQL and DuckDB can emit more project arithmetic on signed 64-bit values.
Some previously blocked expressions now fail at execution if an actual
operand causes overflow. Aggregate inputs must preserve intermediate checks.
Very deep MySQL integer expressions that previously stopped at the range
check (`PIE-B1002`) can now reach the existing recursion limit (`PIE-S2006`).
DuckDB also accepts integer medians and the 0.5 quantile.
PostgreSQL and MySQL support more numeric inputs to window aggregates.

MySQL projects now support single-column DISTINCT and `count_distinct`
on a finite DOUBLE. Both treat `-0.0` and `0.0` as one value. A composite
DISTINCT key containing a Float remains unsupported.

MySQL recoverable execution keeps its existing eligibility rules.
Repeated column references such as `n + n` remain valid. When loading
a MySQL bundle, Pietto rejects a single read record reused in place of
two independent operands.

### Local queries with typed rows and calendar fields

A project can run a verified table-free VALUES query on DuckDB with
`access=()` or on SQLite with a checked file. SQLite projects also gain
[date and timestamp fields](spec/sqlite-project-v1.md#civil-dates-and-timestamps),
additional bounded integer calculations, window frames and ordered aggregates.
Use canonical text storage for the new calendar fields.

Both engines can read UUIDs, bind UUID parameters, compare UUIDs with
`==` or `!=` and test for NULL. Use 16 bytes in network order in Arrow
`fixed_size_binary[16]` inputs or SQLite BLOBs. Results use Arrow UUID.

### Run a query for each target

The [quick start](../README.md#quick-start) counts orders while keeping
customers without orders. The [examples](../examples/README.md) include
complete projects with contracts for order totals, running balances, wait
times and calendar fields. The guide identifies the commands that also
work with 0.2.6. Run them from the repository root.

### A file checks JOIN repetition from the aggregated value

In a single file, an internal `order by` key or a `string_agg` delimiter
could hide a JOIN that repeated the aggregated value. The compiler now
follows the value alone through `let` bindings when applying the
[fan-out rule](language.md#aggregates-and-grouping), as a project
already does. This can reject a previously accepted file with `PIE-S2381`.
The diagnostic still suggests how to aggregate in two steps.

| Aggregate | Over | `0.2.6` and earlier | Now | Project (unchanged) |
| --- | --- | --- | --- | --- |
| `string_agg(prod.name, ", ", order by lines.id)`, grouped by `lines.order_id` | `lines` joined to `prod` by its key | accepted | `PIE-S2381`: rows repeated by `JOIN prod`; match a unique key of `lines` in `on` | `PIE-S2333`, the same cause |
| `string_agg(prod.name, lines.sku, order by prod.id)`, grouped by `lines.order_id` | `lines` joined to `prod` by its key | accepted | `PIE-S2381` | `PIE-S2333` |
| `string_agg(orders.code, ", ", order by li.product_id)`, grouped by `orders.customer_id` | `orders` joined to its lines `li` | accepted, each code once per line (`A, A, B`) | `PIE-S2381`: rows repeated by `JOIN li`; match a unique key of `li` in `on` | `PIE-S2333`, the same cause |
| `string_agg("x", ",", order by orders.id)`, a value that reads no input | `orders` joined to `customers` by its key | accepted | `PIE-S2381` as for `sum(1)`: rows that a JOIN repeats; match a unique key of `orders` in `on` | `PIE-S2315` |
| `first(prod.name, order by lines.id)`, `last` alike, grouped by `lines.order_id` | `lines` joined to `prod` by its key | `PIE-S2334` | `PIE-S2381` alone, as `first(prod.name, order by prod.id)` already was | `PIE-S2333` and `PIE-S2334` |
| `first("x", order by lines.id)`, also `last` | `lines` joined to `prod` by its key | `PIE-S2315` | `PIE-S2315` and `PIE-S2381` | `PIE-S2315` |

Both modes continue to reject `first` and `last` over JOIN rows.

### Check whether one project query can emit SQL

The new [`pietto capabilities` command](spec/capability-report-v1.md)
reports project checking and SQL emission separately for a query in a
schema-version-2 project. Pass the same module, query name, dialect
(`postgres` or `mysql`) and emission contract as for `emit-sql`. The JSON
report identifies an unsupported MySQL FULL JOIN and preserves the locations
of all blockers. Execution and result reading remain unknown. The main
help and command-choice errors now list `capabilities`.

### Updated data frame extras

The `interop-pandas` extra now requires pandas 3.1.2. The `interop-polars`
extra requires Polars 2.2.0, which installs polars-runtime-32 2.2.0.
When upgrading Pietto, include the extras you use so the installer
updates their exact versions. The locked Matplotlib test environment
also moves to fonttools 4.69.1.

The database conformance tests use Psycopg 3.3.10 with libpq 18.7 against
PostgreSQL 18.6. The `postgres_rows` route still uses its built-in client.

### Composing row predicates

A `relationship` can now call a visible `relationship` with its own
shape-typed row parameters. Single files, explicit modules and package
projects accept these calls, including same-module forward references.
Imported predicates retain their defining scope. Row bindings and JOIN
proofs follow the expanded expression in its original clause.

PIE-S2604 reports invalid row arguments, shape mismatches, cycles and
excessive expansion. Existing scalar calls, diagnostic codes and command
output formats are unchanged.

### Percentiles accept a renamed field

A chain of row-level `let` bindings may give a field a shorter name for
`median` and `quantile`. For example, after `let w = orders.amount`,
`median(w)` reads the same column as `median(orders.amount)`. The direct
field's type and target requirements still apply. A computed value still
requires an upstream projection. The fraction in `quantile(w, 0.9)` must
still be a literal in the call.

### Grouped relationship parameters

You can now write `relationship same(a, b: Order): a.id == b.id`. The
roles bind in the same order as in `same(a: Order, b: Order)`. Both
forms keep their spelling through `fmt` and editor formatting.

Each group requires a shape. Duplicate parameters still give PIE-S2604.
Extra copies of shared shape names above 1,048,576 UTF-8 bytes per source
give PIE-P1000. See [relationship predicates](language.md#named-inputs-and-reusable-relationship-predicates).

### Hints for repeated aggregates

When HAVING or ORDER BY repeats a selected aggregate in a simple grouped
query, Pietto suggests its alias if exactly one matches. For example,
after `select revenue = sum(amount)`, the hint suggests writing
`having revenue > 0`. The editor, the CLI and its JSON `suggestion` field
share the hint. Diagnostic codes and source ranges stay the same.

### Compute a numeric row value inside min or max

You can write `min(amount + tax)` and `max(score * weight)` directly in a
grouped or ungrouped projection over one input of known shape. They follow
the numeric argument rules of `sum` and `avg`. The SQL target still checks
the expression's range. JOIN and window argument rules stay the same.

### Computed window keys

Over an ungrouped input without JOINs, write a row expression directly in a
window's `partition by` or `order by`, as in
`row_number() window(order by score + 1 desc, id)`. Scalar `def` calls,
named windows and windows in QUALIFY follow the same rules as explicit
row `let` keys. Existing restrictions on window arguments, frame bounds,
query parameters and target SQL still apply.

A deeply nested arithmetic key can now reach the normal row-expression
limits. A key that previously stopped at `PIE-S2103` may instead reach
`PIE-S2006` during SQL generation or `PIE-R1004` when preparing a
compiled query for execution.

### Either field can come first in an asof JOIN

In a single file or a project, you can write
`asof left join price on price.product_id == orders.product_id and price.valid_from <= orders.ordered_at`.
The key and time tests can each be swapped independently. An `asof inner join`
allows the same forms. The time test still comes last and includes an exact
match. A repeated key in either order still gives PIE-S2336.

### PostgreSQL DISTINCT in a single file

A table or query over one typed `postgres.table` source can now select
distinct `Int` columns, including nullable columns. For example,
`select distinct customer = orders.customer_id` returns one row for
each customer and at most one NULL. ORDER BY can name the selected
columns or their aliases, then LIMIT applies to the distinct rows.
A hidden ORDER key now gives PIE-S2340 at the key. Other single-file
DISTINCT forms and schema version 1 projects keep PIE-S2334.

### Typed VALUES and local relations in a PostgreSQL file

Single-file `check` and PostgreSQL `emit-sql` now accept fixed rows with
typed columns. For example, `values(id: Int, label: Text | None)` declares
an empty relation. Add a colon and indented rows for a nonempty one.
Duplicate rows keep their multiplicity. A typed `Float` cell preserves
the sign of `-0.0`. Invalid rows now receive specific VALUES diagnostics,
such as PIE-S2364 for `None` in an `Int` column.

A `let name:` block can name an intermediate relation inside one table or
query. Repeated reads share one CTE and the block produces no separate
statement. A cycle gives PIE-S2302 and an unused block gives PIE-S2359.
Keep `any(...)` filters in declarations without local relation blocks.
See [single-file relations](language.md#typed-values-and-local-relations-in-a-single-file)
for the limits. Files with non-PostgreSQL sources, single-file `explain`,
MySQL and SQLite emission and schema-version-1 projects keep PIE-S2345
and PIE-S2347. Captures, set operations and query header parameters still
require a project.

### Independent ORDER BY errors in project queries

In a simple query with a known input and unique output names,
`select id, y = nosuch + 1` followed by `order by k` now reports
PIE-S2102 at both `nosuch` and `k` when both fields are missing.
Writing `order by y` reports only the original error at `nosuch`.
This extra check covers bare keys in explicit modules and leaves
computed keys, joins, filters, bindings, grouping and windows alone.

### Project emission builds its source lookups and reads every module once per call

Each time project emission built or verified an owner's source map, seven times per owner, it
indexed the whole project's attribution (declarations, imports, facades, references and their
provenance) and read every module's syntax tree again, so in
`pietto emit-sql --project ROOT --all` (and the Python compile API's `compile_all_sql`) the
indexing and the reading grew with the square of the project. Both now happen once per call:
the attribution lookups are built with the project's attribution facts, every module is read
once, and the call's owners share them. The owner's decision PL.161 (9) allows this reuse of
the modules' reading inside one call only, so it ends with the call and is never kept across
calls. On Linux x86-64 with pietto-cli-core's standalone `pietto` binary,
`emit-sql --project ROOT --all` over 240 queries in eight modules takes 1.2 s instead of 3.1 s
in 0.2.6 and 7.3 s in 0.2.5, and over 480 queries in sixteen modules 3.4 s instead of 11.3 s
and 41 s; the installed command adds about 35 ms per command. A batch still grows faster than
linearly with the project: each owner's plan and source maps still read records of the whole
project. Every output is byte-identical.

### Reuse successful plan checks within one compile_query call

`compile_query` now shares one verification scope across SQL emission,
live template preparation and serialization. Only a successful check of the
same objects can be reused. A changed input or a new call requires a fresh
check. Execution attempts still have their own verification boundaries.

### Project checks share the inputs to layered JOINs

When a query joins two earlier queries with common inputs, project checking
and editor analysis can now keep each JOIN once. A plain projection no
longer builds a separate list of row-grain factors for every path through
those inputs. Each JOIN still distinguishes its left and right uses,
including their NULL extensions. A consumer that needs individual paths,
such as a grouped aggregate or IR verification, still reads the full
ordered list. Its size can grow exponentially with the number of layers.

### Project checks defer functional dependencies on keyed JOINs

A projection over a chain of keyed JOINs can now share the inputs to each
step's functional dependencies within one analysis. When a proof needs
those dependencies, Pietto maps them to that step's own fields in the
original order. Reading a later step no longer builds an index at each
earlier step. Compiled replay still verifies the complete facts and
indexes, and requests for all proofs still incur their full cost.

JOINs and their proofs no longer keep each other alive after a check or
editor analysis finishes. This applies even when no index was requested.

### Release shared inputs when a project check ends

Project checks and editor analyses now release intermediate inputs when
the last JOIN using them goes away. This prevents repeated checks of
queries with shared inputs from retaining earlier JOINs and their proofs.
The compiler still checks that each consumer uses the original input and
its exact properties.

### Update the development tools

The development lock updates pytest-xdist from 3.8.0 to 3.9.0 and
Ruff from 0.17.6 to 0.17.7. Runtime requirements and the selection
and scheduling of tests are unchanged.

### Build the package fetch tests on macOS

The Unix tests for `pietto fetch` now use `mkfifo` to create named pipes.
This fixes a macOS test build failure and keeps both checks. Fetch refuses
a named pipe as a package stream and skips it when the package is already
present. The command's behavior is unchanged.

A focused macOS workflow builds these tests and runs the two named-pipe
cases when their build inputs change.

### Check Ruff in the development lock

The installation tests check that the development group includes Ruff
and the lock records its version. A Ruff update no longer requires a
matching edit to the tests. The checks of runtime and extra versions
are unchanged.

### Keep project work counters in test builds

The compiler no longer counts copied syntax nodes, hashed ledger tuples
or plan entries read during ordinary project analysis. The Rust tests
still measure how this work grows with the number of queries.

### Try the examples with their emission contracts

The [bike-share tutorial](worked-example.md) now includes the PostgreSQL
contract for each of its two projects. The [join examples](../examples/README.md#which-customers-should-stay)
show how to spot a repeated measure and a filter that removes customers
with no orders. The project example uses the same inputs to check a query,
inspect its [capability report](spec/capability-report-v1.md) and emit SQL.

The installation examples pin the requested version so an incompatible
platform cannot silently install an older wheel.

### Choose numeric fields and check aggregate results

The [numeric guide](numeric-types.md) compares signed integers and
fixed-point amounts on PostgreSQL, MySQL and DuckDB over Arrow. It shows
when a sum overflows and how averaging two integers can lose precision.
The accepted types and SQL are unchanged.

### Read MySQL UUID results from value windows

The MySQL rows route can now read a UUID returned by `lag`, `lead`,
`first_value`, `last_value` or `nth_value`, including through a later
projection. MySQL can describe these results as variable-length binary
data. Such a result used to fail with `PIE-R3005`. Pietto checks the
value's origin, the reported width and the actual bytes. A source still
requires `BINARY(16)`.

### Check a repeated DuckDB input key once per execution

When several JOIN inputs declare the same key over the same copied Arrow
columns in the same order, the DuckDB route reuses the first successful
check. Each source still has to satisfy its own contract. A later call
checks its own inputs from scratch.

The [DuckDB Arrow guide](spec/duckdb-arrow-route-v1.md) now describes
the Rust hash set used to check keys before connecting. Its memory is
outside DuckDB's limit. Earlier measurements used a PyArrow sort.

### Compute PostgreSQL integer expressions in 64 bits

Single-file PostgreSQL SQL now widens potentially narrow `Int` operands
before `+`, `-`, `*`, `/`, `%`, unary `-` and `abs`. For example, adding
1 to an `integer` column holding 2147483647 now yields 2147483648.
These expressions can return `bigint` where PostgreSQL used to report
`smallint` or `integer`, even for an empty result. Direct reads,
`min(x)`, `max(x)`, `lag(x)`, `first(x, order by id)` and
`last(x, order by id)` keep their original widths. Integer division
still truncates toward zero. A zero divisor or a result outside signed
64 bits can still raise a PostgreSQL error.

### Join and sum exact decimals on DuckDB

DuckDB now accepts direct Decimal fields as equality keys in inner and left
joins when both sides have the same precision and scale. NULL keys never
match. Duplicate keys keep every matching pair.

With one source read and no joins, `sum(amount)` on a `Decimal(p, s)` field
returns a nullable `Decimal(38, s)`. An empty input or an all-NULL group
gives NULL. DuckDB can report overflow during accumulation even if the
final sum would fit. The route reports PIE-R3003 in the query phase.

The PIE-B1003 suggestions for unsupported joins and aggregates describe
these limits. See the [DuckDB Arrow route](spec/duckdb-arrow-route-v1.md#admission).

### MySQL projects can sum a Decimal field exactly

For a [whole-source sum](language.md#aggregates-and-grouping), a project
can select `total = sum(amount)` alone when the source declares a unique
key on one non-null `Int` and `amount` is `Decimal(p, s)` with `p <= 43`
and `s <= min(p, 30)`. The key bounds every partial sum. It is trusted,
including when the source is a view.

MySQL emits native `SUM`. For example, `Decimal(12, 2)` yields a nullable
`Decimal(34, 2)`. The result is NULL for empty or all-NULL input.
`mysql_rows` checks the result's precision and scale before delivery.
Wider inputs, missing key evidence and other MySQL Decimal sum forms
keep `PIE-B1004`.

### Reuse expression analysis and prepare only the requested test inputs

The expression tests now read types and diagnostics from the same analysis.
The row execution tests prepare only the examples under test when checking
the result judge. Full database runs still prepare every case, and the
judge still reports missing cases independently of the supplied results.

### Exercise aggregate argument errors in the semantic crate

Rust tests check the aggregate argument matrix directly. The installed
CLI tests also verify the diagnostic code and source range for a missing
argument, an unsupported argument type and an unknown field.

### Share execution error definitions

The Python execution helpers use the Rust definitions of the existing
`PIE-R` codes, categories and explanations. The public exceptions and
their text stay the same.

### Reduce repeated PyArrow metadata work

Within one dependency check, Pietto can reuse the parsing of identical
`RECORD` text. It still reads the installation records and checks the
version and file ownership of each module separately.

### Check join rewrites with stale estimates

The [join-order](phases/phase-88/route.md#testing-overlap-and-stale-inputs)
and [filter propagation](phases/phase-89/route.md#propagating-a-key-filter)
experiments found substantial gains on some indexed chains and slowdowns
when the assumed indexes were missing. The optimizer options and emitted
join order stay unchanged.

### Lower memory use when publishing project SQL

`pietto emit-sql --project --all --output` writes each artifact directly
from the batch it has already built. PostgreSQL and MySQL emission also
avoids duplicating the entire contract when building each JSON document.
The manifest, artifacts and checks before publication stay the same.

### Parse a project emission contract once per call

PostgreSQL and MySQL project emission can reuse a successful JSON parse
of the same opened contract across a batch. Each table and query still
checks the contract and its own source bindings. The ordinary compile
API rereads the files on every call.

### Inspect repeated SQL batches locally

The optional Linux developer tool `pietto-cache` rechecks an explicit-module
project on each request and can reuse the last successful batch JSON in
a session or private local directory. The CLI and Python APIs keep their
fresh-call behavior. The tool is built separately from the wheel.

### Compare recursive rows and paths

The standalone Linux command [`pietto-import replay-graph`](../tools/pietto-review/GRAPH.md)
shows how a finite graph changes under vertex deduplication, deduplication
by vertex and depth, or one row per walk. It lists the contributing
anchors and edges and distinguishes reaching a depth limit from leaving
more rows to discover. The last two modes require an explicit depth
bound. Exceeding the row or derivation limit rejects the entire report.

### Express graph traversal in a relation

A [recursive let](language.md#recursive-relation-lets) distinguishes
reachable vertices from repeated visits. Use a literal graph for
distinct reachability or bounded walks. Explicit-module PostgreSQL, MySQL
and DuckDB projects can also follow integer source columns for a stated
number of steps. No depth is inferred for a table.

### Check duplicate and NULL handling in project rewrites

The [rewrite review](phases/phase-93/route.md) adds reproducible checks
for removing redundant DISTINCT and filtering with NOT IN. Regression
tests cover reordered composite keys and repeated fields. PostgreSQL
project rewrites remain opt-in with the same SQL and diagnostics.

### Review a proposed evaluation across providers

The separate [plan review](../tools/pietto-review/PLAN.md) compares
declared snapshots, ordered column contracts and transfer permissions for
each occurrence in a selected SQL report. Missing evidence or a changed
epoch holds the plan. The tool opens no provider connection.

### Inspect a legacy SQL migration before translating its queries

[Review effects](../tools/pietto-review/EFFECTS.md) in script order.
The offline tool records DML and DDL, nested statements, locks and
transaction boundaries. It preserves unknown effects and discards a
partial list on parse failure. The tool never executes the script.

### Review changes alongside a query

A [change block](language.md#change-blocks) can create, alter or drop
a table and insert, update or delete rows. Share plain shapes in the
same file. The new [`emit-change`](spec/cli-json-v1.md#emit-change)
command returns one checked block as ordered SQL and review information
for an explicit target. Top-level help and usage list the command.
Existing query commands never execute a change.

### Compare the original and proposed reader

[Review plans](../tools/pietto-review/PLAN.md) also check per-reader
evidence for roles, view authority, policies, filters, column masks and
grants. A matching report leaves authorization with the provider.

### Hold migration plans with ambiguous column references

Regenerate offline `review-plan` observations for queries using unqualified
SQLite `TRUE` or `FALSE`, MySQL `UTC_DATE`, `UTC_TIME`, `UTC_TIMESTAMP`
or double quotes, or ambiguous whitespace on any target.
These forms can hide a column read or be mistaken for one. The tool now
reports `unresolved_query` and keeps the plan on hold.

### Distinguish closing a result from completing delivery

The [execution guide](execution.md) explains why an early stop on
SQLite can leave delivery incomplete after the read transaction has
committed. The [report review examples](references/legacy-query-review.md)
show where recursive rows, snapshot timing and view access change a
result. These examples add no database operations to the compiler.

### Check late arrivals and retractions

The standalone Linux command [`pietto-import replay-events`](../tools/pietto-review/STREAM.md)
reviews a finite JSON trace. It shows which arrivals changed the count
for each key and which windows settled under the supplied watermarks.
Windows still open at the end of the file remain pending. Conflicting
IDs, unknown retraction targets and decreasing watermarks reject the trace.

### Check a local project from an MCP client

Build `pietto-mcp` separately on Linux to check a fixed project and compile
one selected query over stdio. The default summary omits SQL and source
text. The launcher can explicitly allow detailed compiler documents.
The client cannot choose other inputs or execute SQL.

### Review a query using the installed CLI

The optional [Pietto review skill](../skills/pietto-review/SKILL.md)
walks through checking and compiling a selected file or project. It covers
missing rows after a left join, blocked SQL generation and the limits of
compiler evidence. The skill is available in the source tree. The wheel
and command interface are unchanged.

### Approve one reviewed SQL conversion

The separate [proposal workflow](../tools/pietto-review/ACTIONS.md)
previews a plain SQL conversion for any of the four supported profiles.
A trusted operator can confirm the exact proposal locally, write a new
review directory and verify its contents after an interruption. Existing
projects, the MCP adapter and the installed CLI stay unchanged.

### Review legacy SQL and dbt reports offline

The standalone Linux tool `pietto-import` inventories SQL and dbt projects.
For a small PostgreSQL SELECT with an explicit source contract it can
create a separate Pietto candidate, check it and generate SQL. The original
report stays in place. Database comparison and cutover remain manual.

### Review SQL candidates on four targets

The experimental Linux tool `pietto-import` can now convert selected
PostgreSQL joins, filters, aggregates, ordering and nonrecursive CTEs.
It also accepts direct single-input projections on MySQL, DuckDB and
SQLite. Each conversion requires a matching contract and a new review
directory. A filtered CTE on the right of a left join keeps its filter
inside the CTE. The dbt path still requires one PostgreSQL source
without joins or `WITH`. Compare results independently before switching
an existing report.

### Keep SQL null tests and labels distinct during import

The experimental `pietto-import` tool refuses postfix null tests that
could turn into column renames on PostgreSQL, DuckDB and SQLite.
It also distinguishes MySQL clock expressions such as `UTC_DATE` from
qualified column reads. Conversion checks keyword placement, PostgreSQL
numeric token boundaries and ambiguous whitespace. Offline inventory
still classifies syntax without certifying conversion.

### Review SQL filters and CTE usage before migration

The separate Rust tool `pietto-import` accepts signed integer comparisons,
column NULL tests and combinations of `AND` and `OR` on its four targets.
Project emission can still refuse a literal or a combination of clauses.
Each candidate's `review.json` now includes the source blocks, joins,
filters, grouping, projections and sort choices. Generate and review a
fresh proposal before applying it. This outline cannot certify equivalence.

### Known limitations of 0.2.7

Single files and projects have different coverage. Target checks can
refuse a checked query. Finite recursive lets do not support general
table traversal. Review a change separately with the database owner
for permissions, transactions and recovery.

The SQL import trial covers a subset of SELECT queries. Recompilation
checks a candidate against a Pietto contract. Confirm meaning against
the original version, session, data and readers. No generated plan
certifies equivalence, grants access, transfers data between providers
or runs a continuous service. See the [roadmap](roadmap.md) for open
work.

## The external review public alpha release notes — 0.2.6

**Status:** These notes cover `0.2.6`, the release of the repairs that an
external review of `0.2.5` asked for: corrected platform and contract
pages, an upgrading page and fuller user guides, import hints that name the
remedy (PL.159), a clearer error for an `--all` selection that matches no
owner, parse recovery that stays linear on two more error shapes, and
faster project preparation and batch emission; with them CI topology 8
(PL.160), which no program observes, and project mode's refusal of window
count literals beyond signed 64 bits (PL.158 (2)). It is released under the
owner's pre-authorization of every `0.2.x` that carries Phase84, Phases 87
to 89 or an out-of-phase batch already landed, under `0.2.5`'s conditions
(PL.161 (8), P87-4). It is still a public alpha: the package keeps the
`Development Status :: 2 - Pre-Alpha` classifier, and its GitHub release is
a pre-release. Until the first stable release no release owes
compatibility with an earlier one
([compatibility policy](spec/compatibility-policy-v1.md#before-the-first-stable-release)):
`0.2.3` stays the regression oracle, and each difference from `0.2.5` is
listed below. Publication requires the four accepted wheels on GitHub and
PyPI, `SHA256SUMS` on GitHub and the annotated `v0.2.6` tag; there is no
sdist. `0.2.6` keeps `0.2.5`'s platforms: it requires CPython 3.13 or
later, the compiler and CLI are qualified on CPython 3.13 and 3.14 for
Linux x86-64 and are compile-only on Windows x86-64 with CPython 3.13,
Linux aarch64 and macOS arm64 install and are not verified, and the
[support matrix](spec/support-matrix-v1.md) states every cell.

### Breaking changes and repairs against 0.2.5

These changes against `0.2.5` can change what a program, a script or an
environment that worked with `0.2.5` gets; no release before the first
stable one owes compatibility (PL.150 (2)). To keep the behaviour of
`0.2.5`, pin that exact version, for example `pip install "pietto==0.2.5"`,
or `pip install "pietto[execute-postgres]==0.2.5"` with an extra.

- **Window count literals beyond signed 64 bits in a project (a new
  refusal).** A project refuses an `ntile` bucket count, a `lag` or `lead`
  offset or an `nth_value` position written as an `Int` literal above
  9223372036854775807 with PIE-S2104 at the call, as a single file does,
  and the error blocks every table and query of the project; `0.2.5`'s
  `check --project` passed such a literal, its PostgreSQL SQL was blocked
  with PIE-B1002 and its MySQL SQL wrote a literal that MySQL rejects. See
  [Window count literals beyond signed 64 bits in a project](#window-count-literals-beyond-signed-64-bits-in-a-project).
- **Import hints.** The message and the JSON `suggestion` of PIE-S2103 for
  a call of a def or relationship that the calling module cannot import no
  longer say `declare it in this module`, and a relation or type import of
  a def or relationship is PIE-S2705 `Imported declaration has another
  kind`, where `0.2.5` said `Unknown imported declaration`; every program
  checks as before, with the same codes, locations and order. See
  [Import hints name the remedy, never a second declaration](#import-hints-name-the-remedy-never-a-second-declaration).
- **The `--all` selector error.** `emit-sql --project --all` and
  `compile_all_sql` whose selectors match no owner say
  `No project owner matches the supplied selectors.`, no longer
  `No public project owner ...`, and name the dependency package when
  `--module` names one of its modules; the status, exit code and error kind
  stay, and `compile_all_sql`'s docstring changes. See
  [`--all` selectors that match no owner](#--all-selectors-that-match-no-owner).
- **The documented refusals on Windows, and two differences from
  `0.2.3`.** What `0.2.5` does with the PostgreSQL routes on Windows
  does not change, but its pages said otherwise: both routes refuse an
  attempt there before connecting, which the
  [support matrix](spec/support-matrix-v1.md#interpreters-and-platforms)
  now marks unsupported where it said not verified, and the PIE-R2003 row
  of [diagnostics](spec/diagnostics.md) now also covers `postgres_adbc`'s
  connection profile that the route cannot isolate. Two differences from
  `0.2.3` since `0.2.4`, which `0.2.4`'s notes did not list, are listed
  now: `postgres_adbc` on Windows refuses with PIE-R2003 where `0.2.3` gave
  PIE-R3999, and `pietto lsp` writes no traceback after an internal error.
  See [The PostgreSQL routes refuse on Windows before connecting](#the-postgresql-routes-refuse-on-windows-before-connecting),
  [`pietto lsp` writes no traceback after an internal error](#pietto-lsp-writes-no-traceback-after-an-internal-error)
  and [Documentation corrections](#documentation-corrections), which also
  lists the refusals of `explain --project` that `0.2.5` retired beyond the
  three its notes name.
- **Compiled bundles and saved jobs** made under `0.2.5` or earlier are
  refused, as with every release: `load_bundle` refuses such a bundle with
  PIE-R1005, and every call given such a saved job but `inspect_job`
  refuses it with PIE-R1009 `JOB_COMPATIBILITY`. Recompile from source, or
  keep an exact `pietto==0.2.5` environment for them.
- **Repairs of growth.** Parse recovery from a bad token after each item of
  a comma list, or from a run of declarations that each end early, takes
  time that grows with the input's length, where `0.2.5` took time that
  grew with its square
  ([parse recovery](#parse-recovery-no-longer-slows-quadratically-on-comma-lists-and-declarations));
  project preparation no longer copies the syntax tree per relation or
  searches the plan per node
  ([project preparation](#project-preparation-no-longer-copies-the-syntax-tree-or-searches-the-plan-per-node)),
  and a project emission checks the project's query-block analysis once
  per call
  ([project emission](#project-emission-checks-the-projects-query-block-analysis-once-per-call)).
  Every diagnostic and every output stay byte for byte.

### Highlights

- **Faster projects.** On Linux x86-64 with pietto-cli-core's
  standalone `pietto` binary (the installed command adds about 35 ms
  per command),
  `check --project` of one module with 960 small queries takes 0.29 s
  instead of 2.6 s in `0.2.5`, and
  `emit-sql --project ROOT --all` over 240 queries in eight modules 3.2 s
  instead of 7.2 s, with byte-identical outputs. See
  [project preparation](#project-preparation-no-longer-copies-the-syntax-tree-or-searches-the-plan-per-node)
  and [project emission](#project-emission-checks-the-projects-query-block-analysis-once-per-call).
- **Import hints that name the remedy.** A call that cannot bind an
  imported def or relationship says why and what to write: move the
  declaration to a module that both import, write the right kind in the
  import, or import it under another name. See
  [Import hints name the remedy, never a second declaration](#import-hints-name-the-remedy-never-a-second-declaration).
- **One upgrading page.** [Upgrading](upgrading.md) lists the changes since
  `0.2.2` in one place, each with the release that made it, and the
  [project and package guide](project-package.md) covers offline and
  restricted installs, one `compile_all_sql` call per batch, the importable
  kinds and which emission contract members are the user's promises.
- **Linear parse recovery.** Many repeated syntax errors in comma lists
  and declarations no longer slow `check` and `pietto lsp`. See
  [parse recovery](#parse-recovery-no-longer-slows-quadratically-on-comma-lists-and-declarations).

### Upgrading from 0.2.5

- **Projects with a window count literal above 9223372036854775807.**
  Write the count within the signed 64-bit range; `0.2.5` blocked such a
  query's PostgreSQL SQL, and MySQL rejects the MySQL SQL it wrote.
- **Scripts that compare diagnostics.** Update the expected messages and
  `suggestion` of PIE-S2103 and PIE-S2705 for imports of defs and
  relationships, and the `--all` selector error.
- **Platforms, interpreters and extras.** Unchanged from `0.2.5`.
- **Bundles and saved jobs.** Export again from the projects with `0.2.6`;
  restart every process that imported Pietto.

### Window count literals beyond signed 64 bits in a project

A project now refuses an `ntile` bucket count, a `lag` or `lead` offset or
an `nth_value` position written as an `Int` literal above
9223372036854775807, such as `ntile(9223372036854775808)`, as a single file
does: `PIE-S2104` at the call, ``Invalid arguments for function ntile:
integer literal must not exceed 9223372036854775807``, in a selected, named,
QUALIFY or joined window and in projects of either schema version. `check`,
`explain` and `emit-sql` of the project and the compile API report it, and,
as any semantic error does, it blocks every table and query of the project,
not only the one that holds the window. `0.2.5` accepted such a literal in a
project: `check --project` passed, PostgreSQL SQL was blocked with
`PIE-B1002`, and MySQL SQL wrote a literal that MySQL rejects when the query
runs.

### The PostgreSQL routes refuse on Windows before connecting

Windows has no null device to name in libpq's file options, so both
PostgreSQL routes refuse an attempt there before it connects, after the
refused environment variables and the pins: `postgres_rows` with
`AttemptFailed` PIE-R3999 `EXECUTION_NULL_DEVICE`, as `0.2.3` did, and
`postgres_adbc` with PIE-R2003 `EXECUTION_AMBIENT_CONNECTION_PROFILE`, where
`0.2.3` gave PIE-R3999 with the cause `FileNotFoundError`, a difference from
`0.2.3` since `0.2.4` that its notes did not list. The pages that said these
routes are not refused on Windows now state the refusals, the
[support matrix](spec/support-matrix-v1.md#interpreters-and-platforms) marks
both routes unsupported there, where it said not verified, and the PIE-R2003
row of [diagnostics](spec/diagnostics.md) also covers a connection profile
that the route cannot isolate. `mysql_rows` and `duckdb_arrow` are still not
refused there, and nothing is claimed for them.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R2003 | `postgres_adbc` on Windows, with no refused variable and the pinned driver | `0.2.3`: PIE-R3999, cause `FileNotFoundError`; `0.2.4` and `0.2.5`: PIE-R2003, documented as not refused | PIE-R2003, documented |
| PIE-R3999 | `postgres_rows` on Windows, with no refused variable and pinned PyArrow | `EXECUTION_NULL_DEVICE`, documented as not refused | `EXECUTION_NULL_DEVICE`, documented |

### `pietto lsp` writes no traceback after an internal error

From `0.2.4`, after an error inside Pietto, the native server writes only
`pietto lsp: internal error; continuing` to standard error, where `0.2.3`
also wrote the Python traceback; the session, its replies and its
diagnostics are unchanged.
[LSP diagnostics v1](spec/lsp-diagnostics-v1.md#transport-and-lifecycle)
now says so.

### Documentation corrections

- PIE-S2701 suggests no target for a dependency of a dependency, the
  importing package's own `package:` spelling, a project-relative path in a
  package module or a `..` target that leaves the package: it suggests only
  paths that the importing module can write, in another spelling of the
  target. `0.2.5`'s notes said that such a target got such suggestions.
- `0.2.5` retired more refusals with the evaluation of
  `[capability_environment]` than the three that its notes name.
  `explain --project`, the only command that read a `schema_version = 4`
  root through `0.2.4`, also refused with `config_schema` a profile
  availability blocker, such as an ambiguous profile reference; a target
  whose base profile is unresolved, is not a `base` profile or names
  another database family or release; a target overlay listed twice,
  unresolved, not an `overlay` profile, naming another family or release,
  or repeating another overlay's extension identity; a blocked profile
  composition, such as a cycle or a base chain with no root; and a target
  selected twice. Every command now checks only the table's structure, and
  restoring any of these refusals stays with the phase that restores the
  evaluation ([roadmap](roadmap.md#package-compilation-pc)).
- An error in any selected module of a project, one that no other module
  imports included, blocks the emission of every table and query, unchanged;
  [project SQL emission](project-package.md#project-sql-emission) now states
  this and the `[sources].exclude` way around it.

### Project preparation no longer copies the syntax tree or searches the plan per node

Preparing a project (`pietto check --project`, `pietto emit-sql --project` and the Python
compile API) no longer copies the whole syntax tree for each relation whose select list or
`where` clause it types, nor for each expression it types alone: a copy now shares the tree
until it adds a node. It also searched the whole project plan for each plan node's row output,
operator and input when it derived relational properties, and the validation of each module's
canonical inspection document rebuilt the set of a scope's recorded names for each record and
each deferred reference it checked; both now build what they look up once. On Linux x86-64
with pietto-cli-core's standalone `pietto` binary, `check --project` of one module with 960
small queries takes 0.29 s instead of 2.6 s in 0.2.5, and of one module with 480 queries, 160
of them grouped, 0.19 s instead of 1.7 s; the installed command adds about 35 ms per command.
Every output is byte-identical.

### Import hints name the remedy, never a second declaration

A call of a def or relationship that the calling module cannot import got
the hint of `0.1.9`, `...which a module cannot import: declare it in this
module`, although modules import defs and relationships since `0.1.10`;
a second declaration is another declaration, not the imported one.
PIE-S2103 now says why the call does not bind and what to write, and
PIE-S2705 names the kind of a def or relationship imported under a
relation or type kind. Only messages and the JSON `suggestion` change:
every program checks as before, with the same codes, locations and order
([PIE-S2103, PIE-S2705](spec/diagnostics.md)). A def gets the same texts
with `def`.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2705 | `from "a.pietto" import source OrderCustomer`, where `a.pietto` exports `relationship OrderCustomer` (any relation or type kind) | `Unknown imported declaration: source OrderCustomer from "a.pietto"` | `Imported declaration has another kind: source OrderCustomer from "a.pietto" is a relationship; write relationship OrderCustomer` |
| PIE-S2103 | a call of `OrderCustomer` after that import | `...of a.pietto, which a module cannot import: declare it in this module` | `...exported by a.pietto, but this module imports it as a source: write relationship OrderCustomer` |
| PIE-S2103 | a call whose only declaring module imports the calling one | `...of a.pietto, which a module cannot import: declare it in this module` | `...of a.pietto, which imports this module: move it to a module that both import` |
| PIE-S2103 | a call whose only declaring module has a path that is not valid UTF-8 | `...which a module cannot import: declare it in this module` | `...whose path no Pietto string spells: move it to a module that both import` |
| PIE-S2103 | a call of a name that the calling module declares, such as `shape OrderCustomer`, or imports otherwise | `...of a.pietto, which a module cannot import: declare it in this module` | `...exported by a.pietto, a name this module already declares or imports: import it with from "a.pietto" import relationship OrderCustomer as <name>, then call <name>(...)` |

### `--all` selectors that match no owner

`emit-sql --project --all`, and `compile_all_sql`, whose selectors match
no owner said `No public project owner matches the supplied selectors.`,
although a batch emits every module-level table and query, exported or
not. It now says `No project owner matches the supplied selectors.`, and
when `--module` names a module of a dependency package, it says what a
single owner's selection says: `deps/model/model.pietto is a module of
dependency package example/model@1.0.0; emit-sql --project emits only the
root package's tables and queries.` Both stay `INPUT_REJECTED` (exit 2)
with the error kind `emission_selector`. `compile_all_sql`'s docstring
now says `every module-level table and query, exported or not` too.

### Parse recovery no longer slows quadratically on comma lists and declarations

Every command that parses Pietto source, `check` and `pietto lsp` among
them, now recovers from two more shapes of syntax error in time that
grows with their length, where `0.2.5` took time that grew with its
square: a bad token after each item of a comma list, such as `a b, `
repeated in an `order by`, `group by` or `partition by` line, a select
or `let` line, an `in (...)` list, the arguments of a call or a type,
the parameters of a relationship, an import or export list, an enum
line, the fields of a `unique` or `index` declaration or a one-line set
operation; and a run of declarations that each end early, such as many
`source` lines that each end after their `=`. This lifts the known
limitation of `0.2.5` on such repeated errors. The diagnostics do not
change.

### Project emission checks the project's query-block analysis once per call

Emitting project SQL re-derived the whole project's combined query-block topology and
reachability to check them before each plan, inspection and emission step of each owner, so in
`pietto emit-sql --project ROOT --all` (and the Python compile API's `compile_all_sql`) that
check grew faster than the square of the project. The check now runs once for these exact
objects inside one call, as the other call-scoped verifications do: once for one owner's
emission, and once for a whole batch, whose owners each keep their own verification scope
otherwise. On Linux x86-64 with pietto-cli-core's standalone `pietto` binary,
`emit-sql --project ROOT --all` over 240 queries in eight modules takes 3.2 s instead of 7.2 s
in 0.2.5; the installed command adds about 35 ms per command. A batch still grows faster than
linearly with the project: each owner's source maps still read every module. Every output is
byte-identical.

### Known limitations of 0.2.6

- A batch's SQL emission, `emit-sql --project ROOT --all` and
  `compile_all_sql`, still grows faster than linearly with the project:
  each owner's source maps still read every module.
- A single file counts a table that a `string_agg`'s internal `order by`
  reads among the aggregate's inputs, so it accepts a fan-out that a
  project refuses with PIE-S2333, such as
  `string_agg(prod.name, ", ", order by lines.id)` over `lines` joined to
  `prod` by `prod`'s key. The documented rule counts only the value's
  inputs, and PL.161 (9) (EXT-2) has a later release refuse such a
  fan-out in a single file too, with PIE-S2381.
- No fan-out proof uses a GROUP BY key that fixes only part of a declared
  composite unique key: such an aggregate is refused, with PIE-S2381 in a
  single file and PIE-S2333 in a project, although each row is read at
  most once in a group
  ([joined aggregates](language.md#aggregates-and-grouping)).
- A package-root project's queries compile and run on the direct routes
  only: `export_bundle`, saved results and jobs, relay and R2 refuse them
  with PIE-R1004 `PACKAGE_ROOT_ENTRY` (`export_bundle` of a DuckDB or
  SQLite query keeps its route's detail). Only the root package's tables
  and queries are emitted; no command computes a pin (a stale root pin's
  error states the digest found) or shows the package graph; a diamond
  in the package graph is refused, and remote packages, version ranges
  and lockfiles are absent; `schema_version = 3` stays refused
  everywhere ([what stays refused](project-package.md#what-stays-refused)).
- Some refusals name too few readers, as in `0.2.5`: `fmt --project` on a
  `schema_version = 3` root, `emit-sql --project` on schema 1 and the
  shared schema 3 refusal
  ([known limitations of 0.2.5](#known-limitations-of-025)).
- The capability-portability report of `[capability_environment]` is gone
  until a later phase restores it.
- The check that refuses a SQLite file held by the calling process reads
  `/proc/self/fd`; where it cannot, or when the file is opened after
  Pietto's open, it is not seen: do not open these files with another
  SQLite library in a process that runs Pietto calls on them
  ([SQLite file route](execution.md#sqlite-file-route)).
- A job lock that the process released stays held while a child process
  that another thread started during the call that held it is alive and
  has not replaced its image: briefly for a subprocess, but until it exits
  for a forked worker such as `multiprocessing`'s fork start method on
  Linux; until then every claim of that lock is refused as busy
  (PIE-R1009).
- Linux aarch64 and macOS arm64 are not verified; Windows stays
  compile-only, and both PostgreSQL routes refuse there.
- CPython 3.15 installs and nothing is verified there.
- The [known limitations of 0.2.5](#known-limitations-of-025) that the
  subsections above do not change still hold, but for its parse recovery
  item, which
  [parse recovery](#parse-recovery-no-longer-slows-quadratically-on-comma-lists-and-declarations)
  lifts, and with them those of `0.2.4` and `0.2.3` that it carries
  forward.

## The package compilation public alpha release notes — 0.2.5

**Status:** These notes cover `0.2.5`, the release of package compilation:
the work package PC, which compiles a package-root project
(`schema_version = 4`) with its whole package tree, PC2, which completes
such projects for formatting, relation columns, the editor and execution,
the repairs of the fixes batch, and the Windows wheel's deterministic C++
names (PL.156 (2), (3)). It is still a public alpha: the package keeps the
`Development Status :: 2 - Pre-Alpha` classifier, and its GitHub release is
a pre-release. Until the first stable release no release owes
compatibility with an earlier one
([compatibility policy](spec/compatibility-policy-v1.md#before-the-first-stable-release)):
`0.2.3` stays the regression oracle, and each difference from `0.2.4` is
listed below. Publication requires the four accepted wheels on GitHub and
PyPI, `SHA256SUMS` on GitHub and the annotated `v0.2.5` tag; there is no
sdist. `0.2.5` keeps `0.2.4`'s platforms: it requires CPython 3.13 or
later, the compiler and CLI are qualified on CPython 3.13 and 3.14 for
Linux x86-64 and are compile-only on Windows x86-64 with CPython 3.13,
Linux aarch64 and macOS arm64 install and are not verified, and the
[support matrix](spec/support-matrix-v1.md) states every cell.

### Breaking changes and repairs against 0.2.4

These changes against `0.2.4` can change what a program, a script or an
environment that worked with `0.2.4` gets; no release before the first
stable one owes compatibility (PL.150 (2)). The correctness repair among
them comes first, as the compatibility policy lists such
[repairs](spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs).
To keep the behaviour of `0.2.4`, pin that exact version, for example
`pip install "pietto==0.2.4"`, or
`pip install "pietto[execute-postgres]==0.2.4"` with an extra.

- **A job lock that the process released is free (correctness repair).**
  In `0.2.4` a saved-result or job call that claimed a job lock right after
  its own process had released it could be refused as busy with PIE-R1009
  while another thread of the process opened a SQLite file; it now claims
  the lock, as `0.2.3` did. See
  [A job lock that the process released is free](#a-job-lock-that-the-process-released-is-free).
- **The package explain document retires.** `explain --project` writes
  `pietto.project-relation-columns.v1` for every project, and no command
  writes the Project Explain Artifact v1 (`pietto.project-explain.v1`) any
  more: a `schema_version = 4` root lists its root package's relation
  columns instead of its package graph, content digests and
  capability-portability report, and `schema_version = 1`,
  `schema_version = 3` and a configuration that does not load fail in the
  relation-column document. No command shows the package graph or a
  package's digest any more, but for a stale root pin's error, or evaluates
  `[capability_environment]` beyond its configuration format, and the
  refusals that only that evaluation made go with it (a duplicated
  capability profile reference, `not_evidenced`,
  `extension_catalog_target_mismatch`). See
  [Relation columns for every project; the package explain document retires](#relation-columns-for-every-project-the-package-explain-document-retires).
- **The pg_trgm and pgvector catalogs are gone.** The built-in extension
  catalogs, which only that evaluation read, leave the wheels, and with
  them `LICENSES/pgvector-0.8.6.txt` and the third-party notices' two
  catalog rows. See
  [Relation columns for every project; the package explain document retires](#relation-columns-for-every-project-the-package-explain-document-retires).
- **The root package's pin is optional.** A package-root project whose
  `pietto.toml` leaves out `[package] sha256`, which `0.2.4` refused with
  `config_schema`, is read under every trusted-read rule but compared with
  no pin (PC2.08); a root pin that is present is checked as before, and
  every `[[dependencies]]` pin stays mandatory. See
  [An optional root package pin](#an-optional-root-package-pin).
- **Reworded refusals.** The `config_schema` refusal of
  `schema_version = 3` by `check --project`, `emit-sql --project` and
  `pietto lsp` names `check --project`, `emit-sql --project` and
  `explain --project` as readers of schema 4; `fmt --project`'s
  refusal of it says to format each module with `pietto fmt FILE`; a stale
  root pin's `project_resource` error states the digest found; a
  `schema_version = 3` root without a root pin gets the command's own
  refusal of schema 3; and `compile_query` refuses a schema 4 root's
  emission with the command's document, no longer `config_schema`. See
  [`fmt --project` on `schema_version = 3` roots](#fmt---project-on-schema_version--3-roots),
  [`check --project` on package-root projects](#check---project-on-package-root-projects)
  and [SQL from package-root projects](#sql-from-package-root-projects).
- **Compiled bundles and saved jobs** made under `0.2.4` or earlier are
  refused, as with every release: `load_bundle` refuses such a bundle with
  PIE-R1005, and every call given such a saved job but `inspect_job`
  refuses it with PIE-R1009 `JOB_COMPATIBILITY`. Recompile from source, or
  keep an exact `pietto==0.2.4` environment for them.
- **Repairs.** A project aggregate whose argument applies a scalar
  function to a predicate that reads an unknown relation reports that
  relation's PIE-S2301
  ([an aggregate over a predicate of an unknown relation](#an-aggregate-over-a-predicate-of-an-unknown-relation)),
  and a project `count_distinct` of several fields over JOIN rows, one of
  them a shape, is refused at its first refused argument as a single file
  refuses it
  ([`count_distinct` over JOIN rows](#count_distinct-of-several-fields-over-join-rows-one-of-them-a-shape)),
  where `0.2.4`'s `check --project` stopped with an internal error and its
  other entry points refused the project as unavailable; and parse
  recovery no longer slows quadratically on three error shapes
  ([parse recovery](#parse-recovery-no-longer-slows-quadratically-on-three-error-shapes)).

### Highlights

- **Package compilation.** `check --project`, `emit-sql --project` with
  or without `--all`, `compile_sql` and `compile_all_sql` compile a
  package-root project with its whole package tree, each module named by
  its project-relative path; only the root package's tables and queries
  are emitted. See
  [`check --project` on package-root projects](#check---project-on-package-root-projects)
  and [SQL from package-root projects](#sql-from-package-root-projects).
- **Imports across packages.** A package module imports every kind, `def`
  and `relationship` items among them, from a direct dependency with a
  `package:` target. See [Imports across packages](#imports-across-packages)
  and
  [Package modules accept `def` and `relationship` items](#package-modules-accept-def-and-relationship-items).
- **Package-root completion.** `fmt --project` (the root package's
  modules), the relation columns of `explain --project`, the alpha
  `pietto lsp`, `collect` and `unnest` in package modules, and
  `compile_query` with `execute()` on the direct routes read a package-root
  project as `check --project` reads it. See
  [Package-root projects: formatting, relation columns, the editor and execution](#package-root-projects-formatting-relation-columns-the-editor-and-execution).
- **Reproducible Windows wheel.** Two builds of one commit on two Windows
  runner images that ship the same compiler give the same wheel. See
  [The Windows wheel's C++ names no longer depend on the runner image](#the-windows-wheels-c-names-no-longer-depend-on-the-runner-image).

### Upgrading from 0.2.4

- **Readers of `pietto.project-explain.v1`.** Read
  `pietto.project-relation-columns.v1`
  ([project relation columns](spec/project-relation-columns-v1.md)); to pin
  a package, compute its digest with the
  [digest script](project-package.md#laying-out-a-package-root-project).
- **Package-root projects.** `0.2.4`'s `explain --project` parsed a schema
  4 root's modules without checking them; run `pietto check --project` on
  it, which now checks the whole package tree. A root may leave out its own
  pin; one that keeps it needs a new pin after `fmt --project --write`
  changes a module.
- **Platforms, interpreters and extras.** Unchanged from `0.2.4`.
- **Bundles and saved jobs.** Export again from the projects with `0.2.5`;
  restart every process that imported Pietto.

### An aggregate over a predicate of an unknown relation

An aggregate whose argument applies a scalar function to a predicate that
reads an unknown relation, such as
`count(lower(any(None for candidate in others)))` where `others` is not a
relation, is now reported as that relation's `PIE-S2301` by `check`,
`explain` and `emit-sql` of the project and by the compile API, as the
same predicate without the scalar function is. `0.2.4` stopped there:
`check --project` with an internal error, while `explain --project`,
`emit-sql --project` and the compile API refused the project as
unavailable.

### A job lock that the process released is free

This is a correctness repair: as the
[compatibility policy](spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs)
asks, the release notes list it at the top.

In `0.2.4` a saved-result or job call that claims one of a job's locks
right after the same process released it, such as a `save` to the
workspace that an earlier `save` has just returned from, could be refused
as busy when another thread of the process opened a SQLite file at that
moment: the check that refuses a SQLite file that another descriptor of
the process holds open
([one SQLite per file](execution.md#sqlite-file-route)) kept the
released lock's file open for a few microseconds. A claim now waits for
such a check in flight, so the lock is free, as in `0.2.3`. A lock that
is still held is refused as before.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R1009 | a claim of a job lock that the calling process has just released, while another of its threads opens a SQLite file | at times `PUBLISHER_BUSY`, `RUNTIME_BUSY` or `LEASE_BUSY` | claims the lock |

### `count_distinct` of several fields over JOIN rows, one of them a shape

`count_distinct(a, b, ...)` over JOIN rows in a project, where an argument
reads a field whose type is a shape, such as
`count_distinct(orders.status, customers.id)` where `status` is an `Order`,
is now refused at its first refused argument as a single file refuses it:
`PIE-S2314` for the shape, `PIE-S2104` for a field written twice,
`PIE-S2315` for an expression argument, or the error of a later argument
that names no field. `check`, `explain` and `emit-sql` of the project and
the compile API report it. `0.2.4` stopped there: `check --project` with an
internal error, while `explain --project`, `emit-sql --project` and the
compile API refused the project as unavailable.

### Parse recovery no longer slows quadratically on three error shapes

Every command that parses Pietto source, `check` and `pietto lsp` among
them, now recovers from three shapes of syntax error in time that grows
with their length, where `0.2.4` took time that grew with its square, or
faster: a long run of the operands of a `union all:` block, such as
`from` repeated there, or of the lines of a `check`, `where`, `having:`
or `qualify:` body, written without their line breaks; and one bad line
repeated in a query, set operation, relationship or window body. This
lifts the known limitation of `0.2.4` on `from` repeated inside a
`union all:` block. Other errors repeated many times can still take
longer than in `0.2.3`, such as many `source` lines that each end after
their `=`. The diagnostics do not change.

### The Windows wheel's C++ names no longer depend on the runner image

The release build of the Windows x86-64 wheel now compiles its C++ with
MSVC's `-experimental:deterministic`. Without it the compiler hashed a
value of the runner image into the names it gives anonymous namespaces
and the lambdas inside them, so two builds of one commit on two Windows
images could link DuckDB's C++ in another order and differ, and the
release workflow's check that each platform's two wheels are equal byte
for byte failed for Windows. The flag changes only those internal names,
not the code: `pietto` behaves as before.

### Package modules accept `def` and `relationship` items

A module of a PACKAGE_ROOT package may now import and export `def` and
`relationship` items. `pietto explain --project` no longer refuses each such
item with PIE-S2707 (`Unsupported module item: ...`), and every command that
reads a package-root project resolves and checks them. Every project that
does not write such an item is unchanged in this respect. PIE-S2707 keeps its
EXPLICIT_MODULES meanings and is not reused.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2707 | `explain --project` on a package module that imports or exports a `def` or `relationship` item | ERROR at each item | accepted |

### `fmt --project` on `schema_version = 3` roots

`pietto fmt --project` still refuses a `schema_version = 3` package-root
project with `config_schema` and writes nothing, but its hint now says to
format each package module with `pietto fmt FILE`. It no longer suggests a
`schema_version = 2` `pietto.toml` in the package directory, which for a root
package at `.` would replace the project's own configuration.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `fmt --project` | `schema_version = 3` root | `config_schema`: `fmt --project needs schema_version = 2 (explicit modules); this project uses schema_version N. Select the package's modules with a schema_version = 2 pietto.toml in the package directory.` | `config_schema`: `fmt --project needs schema_version = 2 (explicit modules); this project uses schema_version N. Format each package module with pietto fmt FILE.` |

### `check --project` on package-root projects

`pietto check --project` now checks a package-root project
(`schema_version = 4`) with its whole package tree: every module of every
package is parsed once, from the bytes the package step verified, and checked
as an explicit module under its project-relative path (the package directory,
`/`, its asset path), which names it in `inputs`, in every diagnostic and in
text output. Any error in any module fails the check. A package tree that
cannot be loaded is reported as `cli_errors` only, with `inputs: []` and exit
2, with the messages that `explain --project` gave the same failure in
`0.2.4`: a stale pin as `project_resource` (a stale root pin's message now
also states the digest found) and a module over the size limit or not valid
UTF-8 as `source_read`, its kinds too, and a dependency cycle, conflict or
diamond as `project_path`, which it reported under a code of its own. Three
refusals it never reached are `project_path` too: two packages' modules at one
path, one physical file listed by two packages, and a dependency path that
resolves to no valid project path. `pietto check DIR` and
`pietto emit-sql DIR` on such a directory now hint at `--project`.
`schema_version = 3` stays refused; the shared refusal now names
`check --project`, `emit-sql --project` and `explain --project`. Every other
project checks exactly as before.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `check --project` | `schema_version = 4` root | exit 2, `config_schema` | checked with its package tree; exit 0, 1 or 2 |
| `check DIR`, `emit-sql DIR` | `DIR/pietto.toml` with `schema_version = 4` | no hint | `hint: for a project use pietto ... --project DIR` |
| `check --project`, `emit-sql --project`, `pietto lsp` | `schema_version = 3` root | `config_schema`: `check --project reads schema_version 1 or 2 projects and emit-sql --project schema_version 2 ones; this schema_version N package-root project is read by explain --project...` | `config_schema`: `check --project reads schema_version 1, 2 or 4 projects and emit-sql --project schema_version 2 or 4 ones; this schema_version N package-root project is read by check --project, emit-sql --project and explain --project...` |

### Imports across packages

In a package-root project (`schema_version = 4`), a module imports from a
package that its own package declares in `[[dependencies]]` with a `package:`
target: the dependency's namespace and name, and the path of the module in
that package, each separated by `/`. Every kind crosses (`type`, `enum`,
`shape`, `source`, `table`, `query`, `def` and `relationship`), and an
importer sees every export of every module of a direct dependency, re-exports
included. Inside a package a target stays the path of a module of that
package, relative to the package directory; it is never read as a
project-relative path. `check --project`, `emit-sql --project`,
`explain --project` and `pietto lsp` resolve these targets. A `package:`
target in a `schema_version = 2` project or a single file reads as it did.

```pietto
from "package:example/model/shop.pietto" import def large, relationship PlacedBy
```

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2701 | a `package:` target naming a module of a direct dependency | not reachable (schema 4 refused) | resolved |
| PIE-S2701 | a dependency of a dependency, the importer's own package, or a project-relative path in a package module | not reachable (schema 4 refused) | ERROR at the target, suggesting only targets the module can write |
| PIE-S2701 | a `package:` target that two direct dependencies spell (a namespace or name containing `/`) | not reachable (schema 4 refused) | ERROR naming every candidate; none chosen |

### SQL from package-root projects

`pietto emit-sql --project`, its `--all` form and `pietto.compiler`'s
`compile_sql` and `compile_all_sql` now compile a package-root project
(`schema_version = 4`) with its whole package tree, as `check --project`
checks it. Each module is named by its project-relative path. Only the root
package's tables and queries are emitted; `--module` naming a module of a
dependency package is refused as `emission_selector`, and a contract's
`sources[].module` may name a dependency's module. `--output` is also refused
as `output_path` for any package manifest. `pietto.execution.compile_query`
keeps `CompileRejected` with the command's document when such an emission is
refused.
Every `schema_version = 2` project emits exactly as before.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `emit-sql --project`, `compile_sql`, `compile_all_sql` | `schema_version = 4` root | INPUT_REJECTED, `config_schema` | compiled; the root package's tables and queries |
| `emit-sql --project`, `compile_sql` | `--module` names a dependency package's module | — | INPUT_REJECTED, `emission_selector` |
| `compile_query` | refused emission of a `schema_version = 4` root | `CompileRejected`, `config_schema` | `CompileRejected` with the command's document |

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
refuse it with PIE-R1004 `PACKAGE_ROOT_ENTRY`, before any effect (a DuckDB or
SQLite query's `export_bundle` keeps its route's detail): a compiled record
holds no package identity yet.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `fmt --project` | `schema_version = 4` root | `config_schema`: `fmt --project needs schema_version = 2 (explicit modules); this project uses schema_version 4. Select the package's modules with a schema_version = 2 pietto.toml in the package directory.` | the root package's modules formatted; exit 0, 1 or 2 |
| `pietto lsp` | `schema_version = 4` root | `config_schema` at `pietto.toml` | checked as its package tree |
| `check --project`, `emit-sql --project`, `compile_sql`, `compile_all_sql` | `collect` or an Unnest let in a package module | not reachable (schema 4 refused) | checked; emitted on PostgreSQL, BLOCKED PIE-B1003 elsewhere |
| `explain --project` | `collect` or an Unnest let in a package module | ERROR PIE-S2801 | checked as `check --project` checks it |
| `compile_query` | VERIFIED emission of a `schema_version = 4` root | `CompileRejected`, `config_schema` | a CompiledQuery that `execute()` runs |
| `export_bundle`, `save`, `save_recoverable`, `recover`, `relay_live` | a query of a `schema_version = 4` root | not reachable (`compile_query` refused) | `RequestRejected`, PIE-R1004 `PACKAGE_ROOT_ENTRY`, before any effect (a DuckDB or SQLite query's `export_bundle` keeps its route's detail) |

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

### Known limitations of 0.2.5

- A package-root project's queries compile and run on the direct routes
  only: `export_bundle`, saved results and jobs, relay and R2 refuse them
  with PIE-R1004 `PACKAGE_ROOT_ENTRY` (`export_bundle` of a DuckDB or
  SQLite query keeps its route's detail), since a compiled record holds no
  package identity yet. Only the root package's tables and queries are
  emitted; no command computes a pin (a stale root pin's error states the
  digest found) or shows the package graph; a
  diamond in the package graph is refused, and remote packages, version
  ranges and lockfiles are absent; `schema_version = 3` stays refused
  everywhere ([what stays refused](project-package.md#what-stays-refused)).
- Some refusals name too few readers: `fmt --project` on
  a `schema_version = 3` root says it needs `schema_version = 2` and
  points to `pietto fmt FILE`, where converting the root to 4 also works;
  `emit-sql --project` on schema 1 says it needs schema 2; and the shared
  schema 3 refusal does not list `fmt --project` and `pietto lsp` among
  the commands that read a schema 4 root.
- The capability-portability report of `[capability_environment]` is gone
  until a later phase restores it.
- Parse recovery can still take longer than in `0.2.3` on other errors
  repeated many times, such as many `source` lines that each end after
  their `=`; the diagnostics are the same.
- The check that refuses a SQLite file held by the calling process reads
  `/proc/self/fd`; where it cannot, or when the file is opened after
  Pietto's open, it is not seen: do not open these files with another
  SQLite library in a process that runs Pietto calls on them
  ([SQLite file route](execution.md#sqlite-file-route)).
- A job lock that the process released stays held while a child process
  that another thread started during the call that held it is alive and
  has not replaced its image: briefly for a subprocess, but until it exits
  for a forked worker such as `multiprocessing`'s fork start method on
  Linux; until then every claim of that lock is refused as busy
  (PIE-R1009).
- Linux aarch64 and macOS arm64 are not verified; Windows stays
  compile-only.
- CPython 3.15 installs and nothing is verified there.
- The [known limitations of 0.2.4](#known-limitations-of-024) that the
  subsections above do not change still hold, and with them those of
  `0.2.3` that it carries forward.

## The native switch public alpha release notes — 0.2.4

**Status:** These notes cover `0.2.4`, the switch of Pietto to its native
build. It is still a public alpha: the package keeps the
`Development Status :: 2 - Pre-Alpha` classifier, and its GitHub release is
a pre-release (PL.153 (1)). Until the first stable release no release owes
compatibility with an earlier one
([compatibility policy](spec/compatibility-policy-v1.md#before-the-first-stable-release)):
`0.2.3` is the regression oracle, and each difference from it is listed
below in one line. Publication requires the four accepted wheels on GitHub
and PyPI, `SHA256SUMS` on GitHub and the annotated `v0.2.4` tag; there is
no sdist. `0.2.4` requires CPython 3.13 or later. The compiler and CLI are
qualified on CPython 3.13 and 3.14 for Linux x86-64 and are compile-only on
Windows x86-64 with CPython 3.13; Linux aarch64 and macOS arm64 install and
are not verified, and the [support matrix](spec/support-matrix-v1.md)
states every cell.

### Breaking changes and repairs against 0.2.3

These changes against `0.2.3` can change what a program, a script or an
environment that worked with `0.2.3` gets. The correctness and fail-open
repairs among them are listed here, as the compatibility policy lists such
[repairs](spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs).
To keep the behaviour of `0.2.3`, pin that exact version, for example
`pip install "pietto==0.2.3"`, or
`pip install "pietto[execute-postgres]==0.2.3"` with an extra.

- **The Python implementation is retired.** `parse_source(...).ast`,
  `pietto.semantic`, `pietto.ir`, `pietto.sql.emit_postgres_sql`,
  `pietto.generated` and `pietto.indentation` are gone, and with them the
  tool contract that `0.2.3` kept for the VS Code extension's sync script;
  `antlr4-python3-runtime` leaves the install. See
  [The Python implementation is retired](#the-python-implementation-is-retired).
- **CPython 3.13 or later.** On CPython 3.12 an installer keeps `0.2.3`.
  See [CPython 3.13 or later](#cpython-313-or-later).
- **Only four native wheels, and no sdist.** CPython 3.13 or later on Linux
  x86-64 or aarch64 with glibc 2.28 or later, macOS arm64 11.0 or later and
  Windows x86-64. Free-threaded CPython, another Python implementation,
  musl, macOS x86-64 and Windows arm64 get no `0.2.4`; an installer there
  finds `0.2.3` or nothing. See
  [Native wheels for four platforms, and no sdist](#native-wheels-for-four-platforms-and-no-sdist).
- **Known differences from `0.2.3`.** A few inputs that `0.2.3` accepted
  are refused: a server certificate that names the host only in its common
  name; a bundle exported before an installed file's `RECORD` row was
  edited, and a package that holds a directory that cannot be listed; a
  SQLite file that the calling process itself holds open; an ADBC driver
  library whose bytes are not those that its `RECORD` lists; the job store
  on Linux aarch64. A `VerifiedExport` behaves differently as a Python
  object, a DuckDB error after the first chunk comes before any batch, on
  CPython 3.14 a few values follow CPython 3.13.13's tables, after a
  syntax error the parser can report other diagnostics with the same
  codes, `pietto lsp` can answer at other times when its input comes
  faster than it reads or breaks off, `pietto.compiler` words its answer
  to a project path that holds NUL differently, and some nesting limits
  differ
  ([Nesting limits in the native build](#nesting-limits-in-the-native-build)).
  See [Known differences from 0.2.3](#known-differences-from-023).
- **The extras pin no Python driver.** `execute-postgres`, `execute-mysql`
  and `execute-duckdb` install PyArrow alone, and `execute-postgres-adbc`
  PyArrow and `adbc-driver-postgresql`; `psycopg`,
  `mysql-connector-python`, `duckdb` and `adbc-driver-manager` are no longer
  pinned or checked, and only `adbc-driver-manager` still comes in, as the
  driver package's own dependency. See
  [PostgreSQL without psycopg](#postgresql-without-psycopg),
  [MySQL without mysql-connector-python](#mysql-without-mysql-connector-python),
  [DuckDB without the duckdb package](#duckdb-without-the-duckdb-package) and
  [ADBC without adbc-driver-manager](#adbc-without-adbc-driver-manager).
- **SQLite's qualification follows the wheel.** `sqlite_file` and the job
  store run and check the wheel's own SQLite, so on Linux x86-64 the
  interpreter's SQLite no longer matters. See
  [Native wheels for four platforms, and no sdist](#native-wheels-for-four-platforms-and-no-sdist).
- **Three contract sentences restated.** The command line's usage text,
  the certificate checks of `postgres_rows` and `mysql_rows`, and the
  SQLite that `sqlite_file`, the job store and reference sinks run are
  stated without CPython's `argparse`, libpq's, OpenSSL's or `sqlite3`'s
  wording; what they promise is unchanged. See
  [The Python implementation is retired](#the-python-implementation-is-retired).
- **Compiled bundles and saved jobs** made under `0.2.3` or earlier are
  refused, as with every release: `load_bundle` refuses such a bundle with
  PIE-R1005, and every call given such a saved job but `inspect_job`
  refuses it with PIE-R1009 `JOB_COMPATIBILITY`. Recompile from source, or
  keep an exact `pietto==0.2.3` environment for them.
- **Repairs.** An installed code file that cannot be read refuses the
  code identity with PIE-R1005 `COMPILED_CODE_ORIGIN` instead of failing
  with PIE-R1999
  ([an unreadable installed code file](#an-unreadable-installed-code-file-refuses-the-code-identity));
  `mysql_rows` trusts only the caller's `ca_file`, no longer the system's
  CA store as well, a fail-open repair
  ([`mysql_rows` and its CA file](#mysql_rows-trusts-only-the-callers-ca-file));
  a project that reads a member of a relation cycle in a WHERE reports the
  cycle's PIE-S2302 where `0.2.3` stopped with an internal error
  ([a read of a relation cycle member](#a-read-of-a-relation-cycle-member));
  and `pietto --help` no longer calls `pietto lsp` alpha
  ([the help text](#pietto---help-no-longer-calls-pietto-lsp-alpha)).

### Highlights

- **One implementation, the same bytes.** The compiler, the CLI,
  `pietto lsp`, execution and `pietto.interop`'s checks run natively, and
  give `0.2.3`'s stdout, stderr, exit codes, JSON, SQL and files byte for
  byte on the reference interpreter, on every one of the conformance
  corpus's 75,382 cells but for the breaking changes and repairs above,
  the version that `pietto --version` and `pietto lsp` print, and a
  compiled bundle's identity records, which name the build.
- **Four platforms.** Native wheels for Linux x86-64 and aarch64, macOS
  arm64 and Windows x86-64; Linux aarch64 and macOS arm64 install and are
  not verified, as with `0.2.3`.
- **No runtime dependency.** The core package needs no other distribution.
- **The editor vocabulary.** The wheel carries `pietto/vocabulary.json` for
  the VS Code extension ([the vocabulary file](#the-vocabulary-file),
  alpha).

### Upgrading from 0.2.3

- **Python names.** Replace `pietto.sql.emit_postgres_sql(build_ir(...))`
  with `pietto emit-sql FILE --dialect postgres` or, for a project,
  `pietto.compiler.compile_sql(...)`; use `parse_source(source).diagnostics`
  for diagnostics only.
- **Environments off the four wheels.** Upgrading there keeps `0.2.3`; pin
  it explicitly to make that visible.
- **Extras.** Unchanged names; each pins only what its route loads (above).
- **`antlr4-python3-runtime`, `psycopg`, `psycopg-binary`,
  `mysql-connector-python` and `duckdb`** stay installed after an upgrade
  until removed; nothing of Pietto uses them (`adbc-driver-manager` stays
  as `adbc-driver-postgresql`'s own dependency).
- **Bundles and saved jobs.** Export again from the projects with `0.2.4`;
  restart every process that imported Pietto.

### The native build

Pietto's wheel holds the extension module `pietto._native`, which the
Rust workspace under `rust/` builds, beside the Python package that calls
it. A checkout builds it with `maturin build --release --locked`, with
maturin 1.16.0 installed by hash from `ci/maturin-requirements.txt`, the
Rust toolchain that `rust-toolchain.toml` pins and a C/C++ compiler; an
install whose extension cannot be imported fails at import.

An install identifies its code by its build: its compiled bundles and
saved jobs carry the digest that its build recorded while every installed
code file keeps the bytes that its wheel's `RECORD` lists, and a new
identity after an installed file changes.

Every change of Pietto is built and tested natively in CI: the Rust
crates' tests run on Linux x86-64 and aarch64, macOS arm64 and Windows
x86-64, the native wheel is built and smoked on each of them, and the
whole test suite and the package checks run on the Linux x86-64 native
wheel.

### The compiler in the native build

Pietto now compiles in Rust: `check`, `explain`, `fmt` and
`migrate` of single files; `emit-sql` of single files for PostgreSQL,
MySQL and SQLite; `check` and `fmt` of projects, their relation column
view and their Explain; `emit-sql` of projects, `compile_sql` and
`compile_all_sql` for PostgreSQL and MySQL; and `pietto lsp`. Each gives
the bytes that `0.2.3` gives, its diagnostics, SQL and JSON
included, but for the [known differences](#known-differences-from-023).

### `pietto --help` no longer calls `pietto lsp` alpha

`pietto --help` now describes the `lsp` command as "serve editor
diagnostics over the Language Server Protocol", without the "(alpha)"
that `0.2.3` printed: from the freeze release `0.2.3` its protocol is
frozen, and only the editor features that
[editor support](editor-lsp.md) names stay alpha. Only the help text
changes, as [the CLI](spec/compatibility-policy-v1.md#the-cli) allows
in a `0.2.x` release; the command, its options and its output are
unchanged.

### An unreadable installed code file refuses the code identity

This is a correctness repair: as the
[compatibility policy](spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs)
asks, the release notes list it at the top (PL.144 (3)).

An install whose package holds a code file that cannot be read, such
as a directory named like a module (`*.py`), now refuses the installed
code's identity, as a symlinked code file already refused it: every call that reads the identity, such as
`compile_query`, `load_bundle` and `execute`, refuses with the detail
`COMPILED_CODE_ORIGIN`. Before, it failed on the `OSError` of the read,
which the execution API reported as the unclassified PIE-R1999. An install
whose code files can all be read keeps its identity.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R1005 | `compile_query` or `load_bundle` on an install whose package holds a `*.py` entry that cannot be read | PIE-R1999 | PIE-R1005 `COMPILED_CODE_ORIGIN` |

### `mysql_rows` trusts only the caller's CA file

This is a fail-open repair: as the
[compatibility policy](spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs)
asks, the release notes list it at the top (PL.100 (iii), PL.147).

`MySQLAccess.ca_file` is the one trust anchor that `mysql_rows` promises.
In `0.2.3` the pinned `mysql-connector-python` also trusted the
system's default CAs (OpenSSL's default store, which `SSL_CERT_FILE` and
`SSL_CERT_DIR` can name), so it sent the handshake response, with the
account's credentials, to a server whose certificate chained only to one of
them. The connection's TLS context now trusts only `ca_file`. The TLS
versions, the certificate and host name checks and the refusal of a
`ca_file` that cannot be read are unchanged but for the
[known differences](#known-differences-from-023).

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R2004 | `mysql_rows` against a server whose certificate chains to a system CA and not to `ca_file` | connects | PIE-R2004 `CONNECTION_FAILED` in the TLS handshake |

### Execution and interop in the native build

Pietto now also runs its runtime in Rust:
`compile_query`, `export_bundle` and `load_bundle`; `execute` on every
route, with its handles and batches; the workspace, job and sink calls,
`save` and `relay_live`, publication and R2, `open_saved_read` and
`verified_export`; the six functions of `pietto.interop`; and project
`emit-sql`, `compile_sql` and `compile_all_sql` for SQLite and DuckDB.
Each gives the bytes that `0.2.3` gives, its refusals included,
but for the [known differences](#known-differences-from-023). `ResultBatch`, `ResultHandle`,
`SavedRead` and `VerifiedExport` are the native module's classes, which
carry the documented surface of `0.2.3`'s: their docs,
signatures and dataclass fields, subclassing and the interpreter's own
`TypeError` for a call that does not bind.

The drivers are compiled into the native module, their versions pinned
in its code identity, while each route still needs its extra and refuses
a missing one as `0.2.3` did: `postgres_rows` and `mysql_rows`
use the native module's own clients, with TLS through `rustls` trusting
only the caller's CA; `sqlite_file`, the job store and the sink use the
native build's own SQLite 3.53.1; `duckdb_arrow` runs DuckDB `2.0.1`
with `icu`, `json` and `parquet` beside its core functions, as the
`duckdb` package does, so its extensions and collations are
`0.2.3`'s; and `postgres_adbc` loads the installed
`adbc-driver-postgresql` library through ADBC's C interface. Pietto
never opens a job store, sink or SQLite file through two SQLite
copies on Pietto's own paths.

### The command line in the native build

Pietto now reads the command line in Rust: every `pietto`
command and `pietto.compiler` parse their arguments with Pietto's
own port of `argparse`, which gives the values that the running
interpreter's `argparse` gives and writes its usage, help and error
texts at the terminal's width. On a CPython release outside those whose
`argparse` it was read from, 3.13.12 to 3.13.18 and 3.14.0 to 3.14.10,
those texts may differ from that release's own.

### Nesting limits in the native build

The native build bounds how deeply an expression may nest with limits of
its own, so that deep nesting is refused rather than overflowing the
stack. They follow the limits that Python's recursion set in `0.2.3` on
CPython 3.13.13, where `pietto.execution.compile_query` also moves them
with the caller's Python frames and `sys.getrecursionlimit()`, and the
native build refuses as `0.2.3` does, but earlier in these cases:

- a joined query's `on` that chains a comparison and Boolean fields with
  `and`, as `on rows.id == r.id and rows.flag and rows.flag`: one level
  earlier;
- in a project with `schema_version = 1`, a `let` value chained with `+`
  that only `select` reads, in `pietto lsp`: one level earlier;
- `compile_query` after `sys.setrecursionlimit` raises the limit past
  1000 plus the caller's frames: the limits that 1000 sets;
- a nest that a closing token ends, such as parentheses, `abs(abs(…))`,
  `coalesce(…, 1)`, `id + (id + (…))` or `id in (id in (…))`: 6 to 20
  levels earlier than a `0.2.3` process that parses it for the first
  time, and earlier still than one that has parsed such nests before;
- a chain of unary operators before `any(…)` or before an aggregate's
  arguments after `order by`, in some positions, such as a type argument
  or a select item, as `- - … any(id for c in rows)`: one level
  earlier.

### The vocabulary file

The wheel now carries `pietto/vocabulary.json`, which
`importlib.resources.files("pietto").joinpath("vocabulary.json")` reads:
the token and rule names of the generated lexer and parser and the
built-in function, type, aggregate and window function names. The Pietto
extension for VS Code reads it in place of `pietto.generated` and the
semantic modules, which `0.2.4` retires. It is alpha and for the editor
extension only: its name, location and format may change in any release,
as [editor support](editor-lsp.md#the-vocabulary-file-alpha)
states.

### ADBC without adbc-driver-manager

`pietto[execute-postgres-adbc]` no longer pins `adbc-driver-manager`: the
`postgres_adbc` route loads the driver library of the pinned
`adbc-driver-postgresql==1.13.0` with the ADBC driver manager built into the
wheel, finds the driver package without importing it, and neither checks
nor imports `adbc_driver_manager`. The driver package still installs its
own `adbc-driver-manager` dependency, of whatever version it accepts, where
`0.2.3` refused any version but `1.13.0` with `PIE-R2002`
`POSTGRES_ADBC_DRIVER_PROFILE`. A shadowing `adbc_driver_postgresql` package
is still refused with that code, now before it is imported, and the driver
library must still be the file that the pinned distribution's `RECORD`
lists.

### A read of a relation cycle member

When a table or query reads a member of a relation cycle, such as a
relation `let` that reads itself, with an `in` or `scalar` read in its
WHERE, `check`, `explain` and `emit-sql` of the project now report the
cycle's PIE-S2302, and a `scalar` read's PIE-S2348 as for a read of any
failing relation. `0.2.3` stopped there with an internal ValueError
(`explain` and `emit-sql` refused the project).

### DuckDB without the duckdb package

`pietto[execute-duckdb]` now installs `pyarrow==26.0.1` alone: the
`duckdb_arrow` route runs the DuckDB `2.0.1` engine built into the wheel,
so the extra no longer installs `duckdb` and the route neither checks nor
imports a `duckdb` or `_duckdb` module. An environment without the package
runs the route, and an installed one of another release, `2.0.0` from
`0.2.2` included, or a shadowing copy changes nothing: `0.2.3` refused them
with `PIE-R2001` `EXECUTION_DEPENDENCY_MISSING` or `PIE-R2002`
`EXECUTION_DRIVER_VERSION`. The engine must still report `v2.0.1` and its
source id (`PIE-R2002` `DUCKDB_DRIVER_PROFILE`). `THIRD_PARTY_NOTICES.md` no
longer lists the `duckdb` package; the engine's own notices stay under
"Native wheels".

### Known differences from 0.2.3

Until the first stable release no release owes compatibility with an
earlier one
([compatibility policy](spec/compatibility-policy-v1.md#before-the-first-stable-release)):
`0.2.3` is the regression oracle, and `0.2.4` differs from it only where
its own answer is also correct. Each difference is one line here; those
that a conformance corpus cell or a reproducer test shows are also rows of
`tests/conformance/register.toml`, named in parentheses.

- `postgres_rows` and `mysql_rows` with a `ca_file` refuse in the TLS
  handshake, with `PIE-R2004` `CONNECTION_FAILED`, a server certificate
  that names the host only in its common name, which libpq or OpenSSL
  accepted, and any other certificate that Pietto's TLS client refuses
  (RG-SW-23, RG-SW-23-MYSQL).
- `postgres_rows` neither checks nor imports psycopg, so `PSYCOPG_IMPL`, a
  findable `psycopg_c` or another psycopg no longer refuses
  ([PostgreSQL without psycopg](#postgresql-without-psycopg); RG-D-L3N2-2).
- `postgres_adbc` refuses a driver library whose bytes differ from what
  `adbc-driver-postgresql`'s `RECORD` lists, with the detail
  `POSTGRES_ADBC_DRIVER_PROFILE`, where `0.2.3` loaded it (RD-R-W9-42).
- A `sqlite_file` input, a workspace's `store.sqlite` or a reference sink's
  `sink.sqlite` that another descriptor of the calling process holds open
  is refused before it is opened, with `PIE-R2004` `SQLITE_FILE_IN_PROCESS`,
  `PIE-R1009` `WORKSPACE_IN_PROCESS` or `SINK_IN_PROCESS`, since two copies
  of SQLite in one process can corrupt it
  ([one SQLite per file](execution.md#sqlite-file-route)) (RD-R-W9-35).
- `duckdb_arrow` fails at the first read, with no batch, when DuckDB raises
  an error after the result's first chunk, where `0.2.3` first delivered
  the batches that DuckDB had buffered; both fail with `PIE-R3003`
  (RD-R-W9-51).
- `duckdb_arrow` neither checks nor imports duckdb or `_duckdb`, so a
  shadowing `_duckdb` module first on `sys.path` or another duckdb
  release no longer stops a query, which runs the engine built into the
  wheel ([DuckDB without the duckdb package](#duckdb-without-the-duckdb-package);
  RD-PL150-5).
- On Linux aarch64 `create_workspace` refuses the wheel's SQLite build with
  `PIE-R1009` `WORKSPACE_PROFILE_SQLITE`, where `0.2.3` accepted a
  qualified ext4 mount (RG-SW-15).
- An installed code file whose `RECORD` row was edited while the file is
  unchanged gives the code a new identity, so `load_bundle` refuses a bundle
  exported before with `PIE-R1005` `PUBLIC_BUNDLE_CODE_IDENTITY`; a
  directory under the package that cannot be listed makes `compile_query`
  and `load_bundle` refuse with `PIE-R1005` (RG-SW-13).
- A `VerifiedExport` has the default `repr`, `dataclasses.replace`,
  `asdict` and `astuple` raise `AttributeError` on it, and calling the
  class raises `TypeError`; its fields and the rows it delivers are the
  same (RG-SW-14).
- On CPython 3.14 and later Pietto answers as `0.2.3` does on CPython
  3.13.13 where `0.2.3` followed the interpreter: a `Timestamp` constant or
  `--set` value at `24:00:00` is refused, and module import names and R2's
  `purpose` are read with Unicode 15.1's tables.
- After a syntax error the parser can report other diagnostics than
  `0.2.3`, and both refuse the source with the same diagnostic codes:
  the first diagnostic can name an earlier token or another expectation,
  as `Unexpected 'f0'.` where `0.2.3` reported
  `Unexpected 'f0'; expected 'in'.`; in a deep nest that also holds a
  syntax error, either one can report
  `Parser recursion limit exceeded while processing source.` where the
  other reports the syntax error; and the follow-on diagnostics can be
  fewer or other ones.
- Nesting depth stays bounded, and a too-deep expression or project module
  is refused with the same diagnostics, but some thresholds differ from
  `0.2.3`'s ([nesting limits](#nesting-limits-in-the-native-build)).
- `compile_sql` and `compile_all_sql` of `pietto.compiler`, given a
  project path that holds a NUL character, return `INPUT_REJECTED` with
  the `project_root` error "Project root does not exist or is not
  accessible." where `0.2.3` said "Project root could not be pinned."
- `pietto lsp` still analyses only when its input falls idle, but it
  reads faster than `0.2.3`: when a client writes faster than the server
  reads, it can publish diagnostics earlier and answer deferred requests
  in another order, and when the input breaks or ends, requests still
  waiting for an idle point can go unanswered where `0.2.3` answered
  them, or the other way round. Every answer that both give and the
  diagnostics of each document version are the same.
- Compiled bundles and saved jobs that an earlier release made are refused,
  as between any two releases: `load_bundle` with `PIE-R1005`, and every
  call given such a saved job but `inspect_job` with `PIE-R1009`
  `JOB_COMPATIBILITY`.

### MySQL without mysql-connector-python

`pietto[execute-mysql]` now installs `pyarrow==26.0.1` alone: the
`mysql_rows` route connects with the MySQL client built into the wheel, so
the extra no longer installs `mysql-connector-python` and the route neither
checks nor imports it. An environment without it runs the route, and an
installed one of another version or a shadowing `mysql` package changes
nothing: `0.2.3` refused them with `PIE-R2001`
`EXECUTION_DEPENDENCY_MISSING` or `PIE-R2002` `EXECUTION_DRIVER_VERSION`.
The route checks PyArrow instead: an absent one is `PIE-R2001` and another
release `PIE-R2002`, before any connection, and a job of the route is
refused for them when it is submitted. `THIRD_PARTY_NOTICES.md` no longer
lists `mysql-connector-python`.

### Native wheels for four platforms, and no sdist

`0.2.4` publishes four wheels, each a `cp313-abi3` wheel that installs on
CPython 3.13 or later ([CPython 3.13 or later](#cpython-313-or-later)), and
no sdist (PL.143 (7)):

| Platform | Wheel tag | Support |
| --- | --- | --- |
| Linux x86-64, glibc 2.28 or later | `manylinux_2_28_x86_64` | as `0.2.3` claimed it |
| Windows x86-64 | `win_amd64` | as `0.2.3` claimed it: compile-only |
| Linux aarch64, glibc 2.28 or later | `manylinux_2_28_aarch64` | installs; not verified |
| macOS arm64, macOS 11.0 or later | `macosx_11_0_arm64` | installs; not verified |

The [support matrix](spec/support-matrix-v1.md#interpreters-and-platforms)
keeps every claim that `0.2.3` made on CPython 3.13 and 3.14 and adds no
qualified cell; the package
classifiers still name Linux and Windows only. There is no wheel for
free-threaded CPython such as `3.14t`, for another Python implementation,
for Linux with musl or with glibc before 2.28, for macOS x86-64, for
Windows arm64 or for another architecture. With no sdist, an installer
there does not build Pietto from source: it finds `0.2.3`'s pure wheel or
installs nothing: pip 26.1.1 and uv 0.11.19 both resolve to that wheel
there, measured offline, but on free-threaded CPython, where only pip was
measured. CPython 3.15 installs the abi3 wheel, and nothing is
verified there.

Each wheel builds in Pietto's native code, its own SQLite 3.53.1 and its
DuckDB engine with the extensions that the `duckdb==2.0.1` package of
`0.2.3` loads, `core_functions`, `icu`, `json` and `parquet`. The
execution extras pin only what their route loads: PyArrow, and for
`execute-postgres-adbc` also `adbc-driver-postgresql`, whose driver
library that route loads. The native build imports none of `psycopg`,
`mysql-connector-python`, `duckdb` or `adbc-driver-manager`, and no route
checks them ([PostgreSQL without psycopg](#postgresql-without-psycopg)).

SQLite's qualification now follows the wheel, not the interpreter.
`sqlite_file` and the job store check the SQLite that the wheel carries,
the measured build of SQLite 3.53.1 compiled by the release recipe, and no
longer the SQLite that CPython's `sqlite3` links. On Linux x86-64 an
interpreter whose own SQLite did not qualify, such as one that links the
system's SQLite, now passes the check. On every other platform
`sqlite_file` still refuses with `PIE-R2002` `SQLITE_BUILD`, and the job
store stays unavailable: on Linux aarch64 `create_workspace` refuses with
`PIE-R1009` `WORKSPACE_PROFILE_SQLITE`, a known difference, on macOS with
`WORKSPACE_PROFILE_PLATFORM`, and on Windows reading a workspace or
saved-result name from `pietto.execution` raises `ModuleNotFoundError` for
`fcntl`, both as in `0.2.3`. Saved results, relay, jobs, R2 and
`sqlite_file` stay alpha, qualified on CPython 3.13.13.

Each wheel carries in its `.dist-info/licenses/` the license texts of the
code that it builds in, which `THIRD_PARTY_NOTICES.md` lists under Native
wheels: the Rust crates and the Rust standard library, DuckDB and the code
that it bundles, and the C++ runtime of the wheel's platform. The ANTLR
texts leave the wheel with the generated parser that `0.2.3` shipped.

### PostgreSQL without psycopg

`pietto[execute-postgres]` now installs `pyarrow==26.0.1` alone: the
`postgres_rows` route connects with the PostgreSQL client built into the
wheel, so the extra no longer installs `psycopg[binary]`, and the route
neither checks nor imports psycopg, psycopg-binary or a `psycopg_c`
module. An environment without psycopg runs the route, and an installed
psycopg of another version, a shadowing copy, `PSYCOPG_IMPL` and a
findable `psycopg_c` change nothing: `0.2.3` refused them with
`PIE-R2001` `EXECUTION_DEPENDENCY_MISSING`, `PIE-R2002`
`EXECUTION_DRIVER_VERSION` or `PIE-R2002` `POSTGRES_DRIVER_LIBRARY`. An
absent PyArrow is still `PIE-R2001` and another release `PIE-R2002`,
before any connection, and a job of the route is refused for them when it
is submitted. `THIRD_PARTY_NOTICES.md` no longer lists psycopg or
psycopg-binary.

### CPython 3.13 or later

`0.2.4` requires CPython 3.13 or later; Python 3.12 users stay on `0.2.3`.
Its wheels are `cp313-abi3` wheels that declare `Requires-Python: >=3.13`
(PL.149 (2)), so pip and uv on CPython 3.12 resolve `pietto` to
`0.2.3`'s pure wheel, which keeps working there, and refuse a `0.2.4` wheel
named on the command line for its Python requirement. On CPython 3.12 a
daemon thread still inside a call into the native extension when the
interpreter exits can end the process with `SIGABRT` (CPython gh-87135,
fixed from 3.13), which the extension cannot prevent.

### The Python implementation is retired

`0.2.4` switches Pietto to its native build. Every install now runs the
compiler, the CLI, `pietto lsp`, execution and the checks of
`pietto.interop` in the extension module `pietto._native`, and the Python
implementation that `0.2.3` shipped has left the package. `0.2.3` is the
regression oracle, not a contract
([before the first stable release](spec/compatibility-policy-v1.md#before-the-first-stable-release)):
for every program, project, request and file, `0.2.4` gives the bytes that
`0.2.3` gives on CPython 3.13.13 on Linux x86-64, its stdout and stderr,
exit codes, JSON, SQL, diagnostic texts and written files, but for the
[breaking changes and repairs](#breaking-changes-and-repairs-against-023)
and the [known differences from 0.2.3](#known-differences-from-023), the
version that `pietto --version` and `pietto lsp`'s `serverInfo` print, and
a compiled bundle's identity records (`QueryBundle`'s `pin`, `producer`
and `compatibility`), which name the build. The
conformance corpus in `tests/conformance/` checks this against `0.2.3`'s
stored outcomes (on every change of Pietto, CI compares a fixed subset
of 399 of its 75,382 cells on CPython 3.13.13 on Linux x86-64: 366 of
the CLI's commands and `pietto.compiler`, 3 bundle exports, 8 of
`pietto lsp` and 22 execution sessions; Linux aarch64 then runs the
same 399 cells against that run's Linux x86-64 outcomes, and macOS arm64
the same 399 and Windows x86-64 the 369 that are neither `pietto lsp`
cells nor execution sessions against `0.2.3` on the same runner, macOS's
execution sessions against the Linux x86-64 outcomes; aarch64 and macOS
refuse the two `sqlite_file` sessions by design with PIE-R2002
`SQLITE_BUILD`, as the comparison expects).

The switch retires the Python names that only the Python implementation
gave a meaning (PL.109 (7)); `0.2.3`'s documentation marked them
deprecated:

- the `.ast` of the result of `pietto.parser_api.parse_source(source)` and
  the AST objects behind it; `parse_source(source).diagnostics` stays;
- `pietto.semantic`, `pietto.ir` and their exports, among them `analyze`,
  `build_ir` and `ScriptIR`, and `pietto.sql.emit_postgres_sql`, which
  took that IR: compile with `pietto emit-sql` or
  [`pietto.compiler`](spec/python-compile-api-v1.md) instead;
  `pietto.sql`'s `SqlArtifact`, `SqlArtifactKind` and `SqlResult` stay;
- `pietto.generated` and `pietto.indentation`, and with them the tool
  contract that `0.2.3` kept for the VS Code extension's sync script. The package
  carries the [vocabulary file](editor-lsp.md#the-vocabulary-file-alpha)
  `pietto/vocabulary.json` for the extension instead, an alpha surface
  whose name and format may change in any release;
- every other module of the Python implementation, none of them public:
  341 files and 371,767 lines are deleted from `src/pietto`, the
  generated parser moves to `tools/parser_oracle/` for development only,
  and 23 small Python modules stay, which call the extension.

The [compatibility policy](spec/compatibility-policy-v1.md#python-surface-and-module-boundary)
lists the Python names that stay public. `antlr4-python3-runtime` leaves
the install: the core package depends on no other distribution.

`pietto.execution`'s `ResultBatch`, `ResultHandle`, `SavedRead` and
`VerifiedExport` are now classes of the extension module. They keep their
names, documentation, signatures and data; how a `VerifiedExport` object
behaves as a Python object differs, as the known differences state.

Three contract sentences written in the Python implementation's terms are
restated without changing what they promise:

- the command line's usage messages are the text of the running
  interpreter's `argparse` as Pietto has read it, for CPython 3.13.12 to
  3.13.18 and 3.14.0 to 3.14.10; a later micro version
  prints the text of the newest one read in its minor version, and CPython
  3.15 or later that of 3.14.10
  ([Python compile API](spec/python-compile-api-v1.md#equality-law));
- `postgres_rows` checks a server's certificate with Pietto's own TLS
  client, no longer with libpq, and `mysql_rows` no longer with OpenSSL
  ([TLS](spec/support-matrix-v1.md#tls));
- `sqlite_file`, the job store and reference sinks run the SQLite that the
  wheel carries, no longer the standard library's `sqlite3`
  ([SQLite file route](execution.md#sqlite-file-route)).

`0.2.4` also requires CPython 3.13 or later: on CPython 3.12 an installer
keeps `0.2.3` ([CPython 3.13 or later](#cpython-313-or-later)).

The releases after `0.2.4` stay `0.2.x` until the work of Phases 84 to 89
has shipped. They follow the compatibility policy's rules on repairs and
how they are listed, although no release before the first stable one owes
compatibility, and the breaking items planned after the switch, such as
Nullability v2, wait for `0.3.0`
([the releases after `0.2.4`](spec/compatibility-policy-v1.md#the-releases-after-024)).

### Known limitations of 0.2.4

- The check that refuses a SQLite file held by the calling process reads
  `/proc/self/fd`; where it cannot, or when the file is opened after
  Pietto's open, it is not seen: do not open these files with another
  SQLite library in a process that runs Pietto calls on them
  ([SQLite file route](execution.md#sqlite-file-route)).
- The parser can take much longer than `0.2.3` to refuse a source with a
  long run of tokens that it must skip, such as `from` repeated inside a
  `union all:` block: the diagnostic is the same, but the time grows with
  the square of the run's length, about 39 s against `0.2.3`'s 2.4 s at
  20,000 repetitions. A fix is planned.
- Linux aarch64 and macOS arm64 are not verified; Windows stays
  compile-only.
- CPython 3.15 installs and nothing is verified there.
- The [known limitations of 0.2.3](#known-limitations-of-023) that the
  subsections above do not change still hold, MySQL beyond the cadence,
  MySQL enum values and the key-choice bounds among them.

## The 0.2.x freeze public alpha release notes — 0.2.3

**Status:** These notes cover `0.2.3`, the freeze release of the `0.2.x`
line. It is still a public alpha: the package keeps the
`Development Status :: 2 - Pre-Alpha` classifier. Its package code is
that of the `0.2.x` freeze but for its version. From `0.2.3` a later
`0.2.x` release changes only what the
[compatibility policy](spec/compatibility-policy-v1.md) allows, and the
[support matrix](spec/support-matrix-v1.md) states what is supported and
on which receipt. Publication requires the accepted wheel and sdist on
GitHub and PyPI and the annotated `v0.2.3` tag. The compiler and CLI are
qualified on CPython 3.12, 3.13 and 3.14 for Linux x86-64, and they are
compile-only on Windows x86-64 with CPython 3.12 and 3.13; macOS, Linux
aarch64 and other platforms are not verified.

### Breaking changes and repairs against 0.2.2

These changes against `0.2.2` can change what a program, a script or an
environment that worked with `0.2.2` gets. The correctness and fail-open
repairs among them are listed here, as the compatibility policy lists such
[repairs](spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs),
and each change of public SQL among them was authorized as an item of its
own. To keep the behaviour of `0.2.2`, pin that exact version, for example
`pip install "pietto==0.2.2"`, or
`pip install "pietto[execute-postgres]==0.2.2"` with an extra, or
`pietto==0.2.2` in a requirements file. Recompiling, reading saved results
and running again stay separate, as the upgrading steps below describe.

- **Compiled bundles and saved jobs** made under `0.2.2` or earlier are
  refused under `0.2.3`, as with every release: `load_bundle` refuses such
  a bundle with PIE-R1005, and every call given such a saved job but
  `inspect_job` refuses it with PIE-R1009 `JOB_COMPATIBILITY`. That
  refusal, not a misreading, is what the contract promises, provided every
  process that imported Pietto restarts after the installed code changes.
  Pietto neither migrates nor rewrites them: keep an exact `pietto==0.2.2`
  environment for retained `0.2.2` bundles and saved jobs, or recompile
  from source. See
  [The Python API contracts leave alpha](#the-python-api-contracts-leave-alpha).
- **Joined aggregates that could count a row twice are refused.** In an
  EXPLICIT_MODULES project `0.2.2` keyed the rows of a grouped query by
  its first outputs, as many as its GROUP BY items. A query that selects
  one GROUP BY key under two names beside another key, as
  `select: k = key, j = key, grp` under `group by: key, grp`, was so keyed
  by `k` and `j`, although it has a row per `key` and `grp`. An aggregate
  over a JOIN whose `on` matches both names, as `count(l.id)` after
  `inner join l on l.key == m.k and l.key == m.j` over a reader `m` of
  that query, checked, and `emit-sql --project` wrote VERIFIED SQL that
  counts each `l` row once for each `grp` of its key. Such an aggregate is
  now refused with PIE-S2333, as a single file refuses it with PIE-S2381.
  A grouped query is now keyed by its GROUP BY items; many forms whose rows
  do not repeat keep checking through the keys that the subsections after
  it add, and the SQL of every query that emitted before and still checks
  is unchanged. A bind-safe query that `0.2.2` accepted so, and that now
  checks only because a WHERE `Float(x) == c` fixes a key, refuses at
  `execute(values=...)` a value of `c` from 2**53 in magnitude with
  PIE-R1004 `BINDING_INVALID` before any connection, where `0.2.2` bound
  it on PostgreSQL. See
  [A grouped query is keyed by its GROUP BY items](#a-grouped-query-is-keyed-by-its-group-by-items),
  whose example this is, and
  [the WHERE forms that fix a key](#a-where-that-fixes-a-key-by-a-text-literal-a-float-cast-or-not-x--c-and-a-readers-own-where-leave-a-projects-key).
- **A `Float` `==` an `Int` or `Decimal` key no longer matches the key**,
  a correctness repair. From 2**53 on one `Float` equals two such keys, so
  an aggregate over the `Float` side of such an `on` could read a row
  twice: with customers 2**53 and 2**53 + 1 and one order whose
  `customer_ref` is 2**53, the SQL that `0.2.2` emits counts that order
  twice on PostgreSQL 18.6. Such an aggregate, and one with
  an `Any` field on either side, is now PIE-S2381 at `check` and
  `emit-sql` of a single file, which wrote SQL for PostgreSQL and MySQL
  before, and PIE-S2333 at `check --project`; `explain --project` of such
  a project now fails with exit code 1. See
  [the `Float` key repair](#a-float--an-int-or-decimal-key-no-longer-matches-the-key).
- **MySQL source refusals of Pietto's reader.** On `mysql_rows`, a source
  that Pietto's own reader refuses as the attempt opens, with the cause
  `ViewSourceError`, now raises `AttemptFailed` with PIE-R2007
  (`SOURCE_QUALIFICATION`) and the reader's word as the detail, or with
  PIE-R3004 (`RESOURCE_LIMIT`) for one of six fixed bounds, where `0.2.2`
  reported PIE-R3003 with no detail; the bounds on the number of tables
  and views and on the size of their `SHOW CREATE` text are PIE-R3004
  where they were PIE-R3999. See
  [MySQL source refusals](#mysql-source-refusals-of-piettos-reader-are-pie-r2007-or-pie-r3004).
- **DuckDB 2.0.1.** The `execute-duckdb` extra installs `duckdb==2.0.1`,
  and `execute(route="duckdb_arrow")` refuses an environment that keeps
  DuckDB `2.0.0` with PIE-R2002 before any statement; reinstall with the
  extra, for example `pip install -U "pietto[execute-duckdb]"`. A DuckDB
  emission contract that names release `2.0.0` is BLOCKED with PIE-B1003
  `target_release_not_reviewed` by `emit-sql --project --dialect duckdb`,
  `compile_sql` and `compile_query`: write `2.0.1` in the contract. The
  DuckDB SQL is unchanged. See [DuckDB 2.0.1](#duckdb-arrow-route--duckdb-201).
- **Single-file MySQL `Timestamp` values are `DATETIME(6)`.** Each
  `date_trunc` of a `Timestamp` is cast to `DATETIME(6)`, and a read of a
  `Timestamp` constant or `--set` value whose fractional seconds are zero
  is written with six fractional digits, as
  `TIMESTAMP '2024-01-31 08:30:00.000000'`. The column of such a value,
  or of a value computed from it such as its `min` or `max`, is a
  `DATETIME(6)` where it was a `DATETIME`, and MySQL prints it with six
  fractional digits; the values are the same. See
  [`date_trunc`](#single-file-mysql-date_trunc-of-a-timestamp-is-datetime6)
  and [constants](#single-file-mysql-timestamp-constants-are-datetime6).
- **MySQL `nullif` of `Timestamp` values**, a correctness repair, is
  written `CAST(CAST(NULLIF(a, b) AS CHAR) AS DATETIME(6))` in single
  files and projects. Its column was a `VARCHAR(26)`, and `hour`,
  `minute`, `date_of`, `year`, `month`, `day` and `date_trunc` of it, and
  its comparison with a field, read it rounded to the second, so they
  could be wrong for a value with fractional seconds; the execution reader
  refused such a column of a project query. Under a declared
  `resource_limits.sql_bytes` at least the length of a MySQL project
  query's `0.2.2` SQL and below that of its new SQL, such a query that
  `0.2.2` verified is BLOCKED with PIE-B1007 `sql_byte_limit`. See
  [`Timestamp` `nullif`](#mysql-nullif-of-timestamp-values-keeps-its-type-and-value).
- **Single-file MySQL `nullif` of `Date` values**, a correctness repair,
  is written `CAST(CAST(NULLIF(a, b) AS CHAR) AS DATE)`. Its column was a
  `VARCHAR(10)`, and its `year`, its `date_trunc` by year or month, its
  `add_months` and its comparison with a field were wrong for a date of
  the years 1 to 99, and the `date_trunc`s and `add_months` were NULL for
  the years 100 to 999. See
  [`Date` `nullif`](#single-file-mysql-nullif-of-date-values-keeps-its-type).
- **Single-file MySQL `year`** is written `CAST(YEAR(x) AS SIGNED)`, as
  MySQL project SQL writes it. Its column is a signed `BIGINT` where it
  was MySQL's `YEAR` or an unsigned integer, so a CREATE TABLE AS keeps a
  year outside 1901 to 2155 and `year(day) - 3000` returns its negative
  value where MySQL failed. See
  [`year`](#single-file-mysql-year-is-a-signed-integer).
- **MySQL project `count` of a `Float` operation** in E4B's cells is
  written with its argument under `CASE WHEN TRUE THEN e END`, so the
  `COUNT((-x))` of a nullable `Float` field is
  `COUNT(CASE WHEN TRUE THEN (-x) END)`, with the same count. MySQL could
  count a row without computing an argument that leaves binary64, where
  PostgreSQL fails the statement; now it fails it too. Project JSON v2
  gives such an argument the `syntax` roles `aggregate_evaluate_open` and
  `aggregate_evaluate_close`. Under a declared `resource_limits.sql_bytes`
  at least the length of its `0.2.2` SQL and below that of its new SQL,
  such a `count(-x)` that `0.2.2` verified is BLOCKED with PIE-B1003
  `unary_sign_requires_int_operand`. See
  [MySQL `count`s](#mysql-project-count-of-a-float-operation-computes-its-argument).
- **`min` and `max` of a `let` in a `schema_version = 1` project**, a
  fail-open repair. Its check now types such a call in a relation without
  GROUP BY as an aggregate, as a single file does: a projection without an
  aggregate beside it, as `z = amount` beside `m = max(w)`, which passed
  in `0.2.2`, is PIE-S2312, and an expression over it reports its errors
  and warnings, as `max(w) + "a"` (PIE-S2105). See
  [`min` and `max` of a `let`](#min-and-max-of-a-let-name-in-single-files).
- **CLI stdout on Windows.** The line ends that the CLI writes to stdout
  are LF on Windows, in text and JSON format alike, where they were CRLF.
  stderr keeps CRLF there, and `fmt` and `migrate` keep the source's line
  endings; `--output` files and stdout on other platforms are unchanged.
  See [Windows support](#windows-support-for-the-cli-and-piettocompiler).
- **`pietto fmt --check`** may report a file that `0.2.2` accepted as
  formatted, such as one with `def f(x:Int)`, `a+b` or `Text(max = 255)`,
  since `fmt` now normalizes the spaces inside a line. Run
  `pietto fmt --write`, or `pietto fmt --write --project ROOT`, once after
  upgrading; the program does not change. See
  [`fmt`](#fmt-normalizes-the-spaces-inside-a-line).
- **Diagnostics of programs that stay refused.** Some programs that are
  refused in both releases get other codes, details, locations or a
  different number of diagnostics, and scripts that compare them must
  follow. `check --project` reports `min` or `max` of a `let` of a type
  they refuse with PIE-S2314 at the call instead of PIE-S2333; `round` of
  an aggregate that is refused, or of a name that is no field, no longer
  adds PIE-S2104; and a project JOIN relation whose `let:` or WHERE is
  refused also reports the errors of its later clauses
  ([refused programs](#diagnostics-of-refused-programs-say-what-stops-them),
  [`round`](#round-of-a-name-that-is-no-field-reports-that-names-error-alone),
  [JOIN relations](#a-project-join-relation-is-checked-past-a-refused-where-or-let)).
  At the start of a file, a line that only looks like a header line gets
  a PIE-P1000 that names its first word, and a file whose first line
  starts no declaration may get more or fewer syntax errors after it
  ([the header rule](#the-header-rule-leaves-the-grammar)). Refused `let`
  names in aggregate arguments and under GROUP BY report other codes
  ([aggregate arguments](#let-names-inside-aggregate-arguments),
  [grouped `let`s](#a-let-that-renames-a-grouped-field-can-be-selected)),
  and SQLite project refusals have new details and suggestions
  ([JOINs](#joins-in-sqlite-projects-alpha),
  [arithmetic](#sqlite-project-mode--range-proved-int-arithmetic-alpha),
  [windows](#windows-in-sqlite-projects-alpha)). No PIE code is added or
  retired.

### Highlights

`0.2.3` is the freeze release: the public contracts that `0.2.2` left in
alpha are frozen within `0.2.x`, and the pages below state what a later
`0.2.x` release may change. The subsections below give each change from
`0.2.2` and its limits; the notes of `0.1.2` to `0.2.2` are in the
[archive](release-notes-archive.md).

- **The freeze.** The [compatibility policy](spec/compatibility-policy-v1.md)
  states what a later `0.2.x` release may change and what stays, and the
  [support matrix](spec/support-matrix-v1.md) states each platform,
  interpreter, target and surface with the receipt it rests on.
  `pietto.compiler`, the project relation-column document, the compile,
  bundle, execute and error names of `pietto.execution` with its PIE-R
  codes, `pietto.interop` with the Arrow result format, the protocol of
  `pietto lsp` and the SQLite and DuckDB emission leave alpha, and the
  diagnostic codes freeze with their locked orders. The `duckdb_arrow` and
  `sqlite_file` routes, the saved-result, relay, job and R2 names and the
  editor features of `pietto lsp` stay alpha, each under the change clause
  of its page. See
  [the Python API contracts](#the-python-api-contracts-leave-alpha),
  [diagnostics and `pietto lsp`](#what-freezes-in-diagnostics-and-pietto-lsp),
  [`pietto.interop`](#piettointerop-and-the-result-format-are-frozen) and
  [the compatibility policy](#the-compatibility-policy).
- **CPython 3.14.** The compiler and CLI are verified with CPython 3.14 on
  Linux x86-64, beside 3.12 and 3.13, and the package declares the 3.14
  classifier; there its extras, the SQLite build, `save` and R2 are stated
  only as measured. On 3.14 the help, usage and usage errors of `pietto`
  stay plain text when the environment or a terminal asks argparse for
  colour, and `compile_sql` and `compile_all_sql` return their documents
  when stdout is closed. See [CPython 3.14](#cpython-314).
- **Windows, compile-only.** The CLI and `pietto.compiler` are supported on
  Windows x86-64 with CPython 3.12 and 3.13; no execution route, saved
  result, job or extra is claimed there.
  `emit-sql --project ROOT --all --output DIR` writes its directory there
  with CPython 3.12.4 or later. See
  [Windows support](#windows-support-for-the-cli-and-piettocompiler).
- **SQLite's second tier.** SQLite projects emit INNER and LEFT JOINs of
  `sqlite.table` sources, which the `sqlite_file` route (alpha) runs,
  range-proved `Int` arithmetic and windows over one source read without
  `group by`, each qualified on the measured SQLite 3.53.1 build under
  CPython 3.13.13 and 3.12.13 on Linux x86-64. See
  [JOINs](#joins-in-sqlite-projects-alpha),
  [the route](#joins-on-the-sqlite_file-route-alpha),
  [arithmetic](#sqlite-project-mode--range-proved-int-arithmetic-alpha) and
  [windows](#windows-in-sqlite-projects-alpha).
- **JOIN facts.** In an EXPLICIT_MODULES project, `check` and a compiled
  bundle's replay derive the keys of the queries that a JOIN reads by one
  law: a grouped query is keyed by its GROUP BY items, a `let` that renames
  a key keeps it, a relation of at most one row is keyed by no column, a
  GROUP BY key that WHERE or HAVING fixes leaves the key, and an `on`
  matches the keys of every query a JOIN reads. Aggregates over such JOINs
  that `0.2.2` refused now check, and `compile_query` compiles queries
  whose replay `0.2.2` refused. See
  [compiled JOIN facts](#compiled-bundles-rebuild-join-facts-as-check-derives-them)
  and the subsections from
  [grouped query keys](#a-grouped-query-is-keyed-by-its-group-by-items) to
  [a repeated GROUP BY key](#a-having-over-a-repeated-group-by-key-emits-sql).
- **`let` names.** An aggregate reads a `let` name inside its argument as
  the name's value, a single file accepts `min` and `max` of a `let` name,
  and a grouped relation can select a `let` that renames a field it groups
  by. See [aggregate arguments](#let-names-inside-aggregate-arguments),
  [`min` and `max`](#min-and-max-of-a-let-name-in-single-files) and
  [grouped `let`s](#a-let-that-renames-a-grouped-field-can-be-selected).
- **MySQL `count`s of E4B's operations.** MySQL projects emit a `count` of
  each `Float` operation of E4B's cells, beside GROUP BY keys that are
  fields and under a WHERE of one comparison, which `0.2.2` refused. See
  [MySQL `count`s](#mysql-project-count-of-a-float-operation-computes-its-argument).
- **Repairs.** `save`, `save_recoverable`, `recover` and `relay_live`
  return where a failed coordinator made them wait forever
  ([job coordinator](#a-failed-job-coordinator-ends-its-attempt-instead-of-waiting-forever));
  `check --project` no longer ends with a traceback for a `string_agg`
  over JOIN rows of a value that reads no field
  ([`string_agg`](#string_agg-over-join-rows-of-a-value-that-reads-no-field))
  or for an aggregate over a JOIN onto a query that reads a grouped query
  ([grouped readers](#aggregates-over-a-join-onto-a-query-that-reads-a-grouped-query));
  and project emission writes an INNER JOIN whose `on` null tests prove
  its fields non-null
  ([null tests](#an-inner-joins-on-null-tests-narrow-in-projects-as-in-a-single-file))
  and a `having` over a repeated GROUP BY key
  ([`having`](#a-having-over-a-repeated-group-by-key-emits-sql)), which
  `0.2.2` refused.
- **Editor.** `pietto lsp` continues after an internal error and reports
  the overlap of project roots nested through a symbolic link. See
  [internal errors](#editor-sessions-that-outlive-any-internal-error) and
  [linked roots](#editor-project-roots-nested-through-a-symbolic-link).
- **Faster `import pietto.execution`.** See
  [the import](#faster-import-piettoexecution).

### Upgrading from 0.2.2

- **Source.** `0.2.3` retires no spelling, and the retired header words
  `pietto`, `mode`, `dialect`, `encoding`, `loose`, `checked` and `strict`
  are now ordinary names. A program that a breaking change above refuses
  must change as its subsection says, and where `pietto fmt --check` runs,
  run `pietto fmt --write` once.
- **Nesting bounds.** Three bounds now hold on every interpreter, where
  the interpreter decided the depth before: an emission contract nested
  deeper than 128 levels is refused with the nesting reason, also when it
  is not valid JSON; a saved-job row nested deeper than 32 levels, which
  only a damaged or edited `store.sqlite` holds, is refused as a row that
  is not JSON is; and `pietto lsp` answers a message body nested deeper
  than 1000 levels with `-32700`. See
  [contracts and saved-job rows](#emission-contracts-and-saved-job-rows-nested-too-deeply),
  [other saved-job rows](#other-saved-job-rows-nested-too-deeply) and
  [editor messages](#editor-messages-nested-more-than-1000-deep).
- **SQL text changes.** The MySQL changes above are the changes of SQL
  that `0.2.2` emitted that these notes list; elsewhere a subsection adds
  SQL only for statements that `0.2.2` refused. None of the golden files
  changes. In project JSON v2 the MySQL `count`s above gain the `syntax`
  roles `aggregate_evaluate_open` and `aggregate_evaluate_close`
  ([project JSON v2](spec/project-cli-json-v2.md)).
- **Programs refused before.** The subsections list the forms that now
  check or emit: aggregates over JOINs whose keys the JOIN facts prove,
  `let` names in aggregate arguments, `min` and `max` of a `let` name and
  grouped `let` selections, SQLite JOINs, arithmetic and windows, MySQL
  `count`s of E4B's operations, an INNER JOIN's `on` null tests in
  projects and a `having` over a repeated GROUP BY key.
- **Execution.** The `execute-postgres` extra installs
  `psycopg[binary]==3.3.9`, and `postgres_rows` refuses an environment
  that keeps `3.3.8` with PIE-R2002 before connecting; `interop-numpy`
  installs `numpy==2.5.5`, and `to_numpy` with `2.5.4` is expected to run
  but is no longer qualified; `execute-duckdb` installs `duckdb==2.0.1`,
  as above. Upgrading `pietto` alone leaves an extra's packages in place,
  so reinstall with each extra, for example
  `pip install -U "pietto[execute-postgres]"`. The `sqlite_file` route
  runs SQLite JOINs and windows, and a statement that joins sources and
  aggregates first checks each declared `unique(...)` key of each source
  (PIE-R2007 `SQLITE_SOURCE_UNIQUE`). The DuckDB session reads back the
  setting `logging_sink`, which DuckDB `2.0.0` named `logging_storage`.
  See [Psycopg and NumPy](#dependency-maintenance-psycopg-339-and-numpy-255).
- **Dependencies.** The package's classifiers add CPython 3.14 and name
  `Operating System :: POSIX :: Linux` and
  `Operating System :: Microsoft :: Windows` in place of
  `Operating System :: OS Independent`; `requires-python` stays `>=3.12`,
  and the core install's requirements are unchanged. The development lock
  updates `packaging` from 26.3 to 26.4 and `ruff` from 0.17.5 to 0.17.6.
- **Compiled bundles and saved jobs.** See the breaking changes above:
  recompile from source, and restart each process that imported Pietto
  once `0.2.3` is installed. Reading saved results follows their own
  format, code-identity and trust contract, and running again is a new
  database execution; recompiling does neither.
- Tools that compare exact diagnostics or JSON should update their
  expected diagnostics of the refused programs above, the SQLite details
  and suggestions, the MySQL SQL above and its new `syntax` roles. From
  `0.2.3`, diagnostic codes, severities, locations and the locked orders
  stay within `0.2.x`, while the texts of diagnostics may change.
- From `0.2.3`, a later `0.2.x` release changes only what the
  [compatibility policy](spec/compatibility-policy-v1.md) allows; the
  surfaces it names [alpha](spec/compatibility-policy-v1.md#alpha-surfaces)
  change under the clauses of their pages.

### MySQL source refusals of Pietto's reader are `PIE-R2007` or `PIE-R3004`

On the `mysql_rows` route, when Pietto's own MySQL source reader refuses
a source as the attempt opens, entering the handle that `execute()` returns
now raises `AttemptFailed` with the refusal's word as the detail:
`PIE-R3004` (`RESOURCE_LIMIT`) with one of the six words of the reader's
fixed bounds below, as PostgreSQL's and SQLite's source limits are, and
`PIE-R2007` (`SOURCE_QUALIFICATION`) for every other refusal with the
cause `ViewSourceError`. Among the latter are:

- a source view, or a view that such a view reads, that MySQL records under
  another `character_set_client` or `collation_connection` than `utf8mb4`
  and `utf8mb4_0900_bin` (`MYSQL_VIEW_LEXICAL_CONTEXT`), or whose text lies
  outside the profile the reader admits (another `MYSQL_VIEW_` word, such as
  `MYSQL_VIEW_UNQUALIFIED_CALL` for a call of a function other than
  `current_user()`);
- a base table among the sources, or read by such a view, with a `VIRTUAL`
  generated column (`MYSQL_SOURCE_READ_TIME_GENERATED`);
- parentheses or expressions in a view's text nested deeper than the reader
  parses, such as more than 48 nested parentheses
  (`MYSQL_VIEW_NESTING`, which also names an unbalanced parenthesis).

The fixed bounds are more than 128 tables and views among the sources and
the objects that their views read (`MYSQL_VIEW_OBJECT_LIMIT`), more than
262,144 bytes of their `SHOW CREATE` text (`MYSQL_VIEW_DEFINITION_SIZE`), a
view text of more than 32,768 tokens (`MYSQL_VIEW_TOKEN_LIMIT`), more than
1,024 relation references in one view or in all of them
(`MYSQL_VIEW_EDGE_LIMIT`), a view's syntax tree beyond the reader's depth or
size bound (`MYSQL_VIEW_RESOURCE_LIMIT`), and invocation paths through the
views beyond its depth or count bound (`MYSQL_VIEW_SECURITY_LIMIT`). Two
other bounds of depth take the code of another refusal that their word also
names: nesting deeper than the reader parses is `PIE-R2007` with
`MYSQL_VIEW_NESTING`, as above, and a table or view that the reader
reaches more than 48 levels below a source is `PIE-R3999` with
`MYSQL_VIEW_DEPENDENCY_CYCLE`, the word of a cycle among views. The reader
reads each view once, on the first path that reaches it, so a table or view
that only a later path puts that deep, under a view already read on a
shorter path, is bounded only by `MYSQL_VIEW_SECURITY_LIMIT`, `PIE-R3004`.

- Breaking: `0.2.2` reported each refusal with the cause `ViewSourceError`
  as `PIE-R3003` (`SERVER_ERROR`, the server or the open connection
  reported an error) with no detail, although the server reported none; it
  is now `PIE-R2007` with its word, or `PIE-R3004` with one of the six
  words of a fixed bound.
- Breaking: `0.2.2` reported the bounds on the number of tables and views
  and on the size of their `SHOW CREATE` text, which the attempt checks as
  it reads the definitions, with the cause `ExecutionError`, as `PIE-R3999`
  (`ATTEMPT_UNCLASSIFIED`) with the words `MYSQL_VIEW_OBJECT_LIMIT` and
  `MYSQL_VIEW_DEFINITION_SIZE`; they are now `PIE-R3004` with the same
  words.
- Unchanged: the attempt fails at the same point, with the phase
  `admission` and the same cause; only the code, its category and the
  detail change. When the attempt's deadline has passed, `PIE-R3001` still
  wins, now with the reader's word as its detail. A source refused with
  another cause or word keeps its code, such as a MyISAM table, `PIE-R3999`
  with the detail `MYSQL_SOURCE_ENGINE`, or a table or view that the
  reader reaches more than 48 levels below a source, `PIE-R3999` with
  `MYSQL_VIEW_DEPENDENCY_CYCLE`. `save` and `save_recoverable` still end
  such an attempt with `terminal` `FAILED` and no public code.

Compatibility: these outputs of `execute()` on `mysql_rows` change:

| Code or output | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R2007 `SOURCE_QUALIFICATION` | a refusal of the reader with the cause `ViewSourceError` and a word other than the six of the fixed bounds, such as `MYSQL_VIEW_LEXICAL_CONTEXT`, `MYSQL_VIEW_UNQUALIFIED_CALL`, `MYSQL_SOURCE_READ_TIME_GENERATED` or `MYSQL_VIEW_NESTING` for nesting deeper than the reader parses | `PIE-R3003`, no detail | `PIE-R2007` with the word |
| PIE-R3004 `RESOURCE_LIMIT` | a view beyond a fixed bound of the reader, with the cause `ViewSourceError` (`MYSQL_VIEW_TOKEN_LIMIT`, `MYSQL_VIEW_EDGE_LIMIT`, `MYSQL_VIEW_RESOURCE_LIMIT`, `MYSQL_VIEW_SECURITY_LIMIT`) | `PIE-R3003`, no detail | `PIE-R3004` with the word |
| PIE-R3004 `RESOURCE_LIMIT` | more than 128 tables and views, or more than 262,144 bytes of their `SHOW CREATE` text, with the cause `ExecutionError` (`MYSQL_VIEW_OBJECT_LIMIT`, `MYSQL_VIEW_DEFINITION_SIZE`) | `PIE-R3999` with the word | `PIE-R3004` with the word |
| PIE-R3001 `DEADLINE` | such a refusal with the cause `ViewSourceError` after the attempt's deadline has passed | no detail | the word as the detail |

No diagnostic code is added and no JSON shape changes.

[MySQL rows](execution.md#mysql-rows) now states the requirements that
the reader checks and its fixed bounds. A view among a query's sources, or
read by one, must be created or replaced after
`SET NAMES utf8mb4 COLLATE utf8mb4_0900_bin`, since MySQL keeps the
creating session's values with the view; the `mysql` client started with
`--default-character-set=utf8mb4` creates views under
`utf8mb4_0900_ai_ci`, also on a server started with
`--collation-server=utf8mb4_0900_bin`. A table among a query's sources, or
read by such a view, must not have a `VIRTUAL` generated column; a `STORED`
one is admitted.

### Native SQLite, storage and R2 cells in natural CI

Natural CI gains one Linux job, `Qualified 3.13`, which needs no other job
and which no job needs. It runs on the CPython 3.13.13 that uv installs,
which links the measured SQLite `3.53.1` build, in one locked environment
with the `arrow` extra. There it runs every test file that applies the
storage class or the SQLite class with both classes declared `qualified`,
so a drifted interpreter, SQLite build or filesystem fails the job instead
of taking the refusal, and it admits only the skips it lists. Its temporary
roots are on an ext4 filesystem of its own, a sparse image loop-mounted
read-write, because the hosted runner mounts its root filesystem
`nobarrier`, which the job store's storage profile refuses. It then runs
the `param_r2` shape of the joint acceptance on `postgres_rows` and
`postgres_adbc` against the pinned PostgreSQL 18.6 image. This is CI
evidence only: no capability, platform or support claim changes
([CI workload governance](architecture/ci-workload-governance-v1.md)).

### JOINs on the `sqlite_file` route (alpha)

The `sqlite_file` route now runs a SQLite project statement that joins
`sqlite.table` sources, over one caller's file. See
[SQLite project mode](spec/sqlite-project-v1.md#attempt).

- Each source table that the statement reads passes every check that one
  source passes, in the attempt's one read transaction: its object,
  columns, indexes and integrity, its row limit and the domain of each
  value. The authorizer allows the reads of each source's contract
  columns.
- A statement that joins sources and aggregates first checks each
  declared `unique(...)` key of each source, as the verified plan keeps it,
  with one bounded scan that compares as Pietto's `==` does: `Text` by its
  bytes, also on a `COLLATE NOCASE` column, and `-0.0` equal to `0.0`. A
  duplicate key fails the attempt with PIE-R2007 `SQLITE_SOURCE_UNIQUE`
  before the statement runs, since it would make the JOIN repeat rows that
  the aggregate then counts again. A JOIN that does not aggregate is not
  scanned.
- Such a statement reads its result only up to the first batch that crosses
  `max_rows`, `max_bytes` or `batch_bytes`, which delivery then refuses
  with PIE-R3004, so a JOIN's fan-out cannot fill memory beyond the limits
  and one batch. An error that only a later row would raise may then not be
  seen. Each row read passes the result check as it is read, so a
  PIE-R3005 `SQLITE_RESULT_CHECK` of such a statement has the phase
  `query`, not `result`. A statement over one source runs as before.

Compatibility: the route runs a statement over one source as before, and
`0.2.2` refused every statement that joins sources.

Known limitations:

- The route over a JOIN is qualified by native cells on the measured
  SQLite library, under CPython 3.13.13 and 3.12.13 on Linux x86-64; it
  writes no SQL of its own, so no PostgreSQL replay reaches it.
- A statement that joins sources and aggregates checks every declared
  `unique(...)` key of each source, so a file that breaks a key the
  statement does not use is refused too.

### JOINs in SQLite projects (alpha)

`pietto emit-sql --project ... --dialect sqlite`, `compile_sql`,
`compile_all_sql` and `compile_query(dialect="sqlite")` now write INNER and
LEFT JOINs of `sqlite.table` sources. See
[SQLite project mode](spec/sqlite-project-v1.md#admission).

- `inner join x on ...` and `left join x on ...` of a source bound by
  `let x = source`, a self-join included, one after another. An `on` is
  one or more equalities joined with `and`, each of a field of the joined
  source and a field of an earlier input, the two of one type, `Int`,
  `Text` or `Bool`.
- After the JOINs, `where`, `select`, `group by`, `having`, `order by` and
  `limit` read the fields of every input as they read one source's; an
  aggregate over rows that a JOIN may repeat stays refused by `check`
  (PIE-S2333), as on every target.
- Each input has its own alias, `s0`, `s1`, ... in input order, and each
  `Text` equality writes `COLLATE BINARY`, so a `COLLATE NOCASE` key column
  still matches by its bytes. A LEFT JOIN's right fields are nullable in
  the result, and each column that reads a field names the `join_port` of
  its input.

New refusal: `sqlite_join_not_admitted` (PIE-B1003) for a RIGHT, FULL,
CROSS or asof JOIN, a JOIN to a table, query or relation `let`, a
relationship match, or any other `on`.

Compatibility: PostgreSQL, MySQL and DuckDB SQL bytes, contracts and
diagnostics are unchanged, and so are a statement's bytes over one source.
Against `0.2.2`, which refused every JOIN of `sqlite.table` sources, these
outputs change:

- A statement with an INNER or LEFT JOIN of sources, which `0.2.2` refused
  with `sqlite_relation_shape_not_admitted` and with the other rules that
  its clauses broke, such as `sqlite_source_count_not_admitted`, is now
  emitted, or reports only the rules it breaks, such as
  `sqlite_join_not_admitted` at the JOIN.
- A RIGHT, FULL or CROSS JOIN of two sources, which `0.2.2` refused with
  `sqlite_relation_shape_not_admitted` and `sqlite_source_count_not_admitted`,
  now reports `sqlite_join_not_admitted` alone, at the JOIN.
- A JOIN to a table or query still reports
  `sqlite_relation_shape_not_admitted`, now at that JOIN rather than at an
  earlier JOIN of sources, and also `sqlite_join_not_admitted` there. Such
  a statement no longer reports `sqlite_source_count_not_admitted` or the
  rules 9, 9b and 10 to 13 that read fields, such as
  `sqlite_expression_not_admitted` and `sqlite_order_not_admitted`.
- The suggestions of `sqlite_relation_shape_not_admitted` and
  `sqlite_source_count_not_admitted` change for every statement they refuse,
  and scripts that match their text must follow. They now read `SQLite
  emission admits one source read, or INNER and LEFT JOINs of sources, with
  where, group by, having, order by, limit and select, and windows over one
  source read without group by; qualify, distinct, set operations, relation
  lets and reads of another table or query are not available on SQLite` and
  `read one sqlite.table source, or join sqlite.table sources`.

Known limitations:

- These forms are qualified on the measured SQLite library of the first
  tier, release `3.53.1` with its source id and compile options, under
  CPython 3.13.13 and 3.12.13 on Linux x86-64, by native cells and a
  PostgreSQL replay of their bytes; no other build or platform is
  qualified.
- An INNER or LEFT JOIN on a `Bool` key has native cells only, since
  PostgreSQL project emission refuses every `Bool` comparison.
- A `Float` key and a window over joined rows are not available on SQLite.

### SQLite project mode — range-proved `Int` arithmetic (alpha)

SQLite project mode now admits `Int` arithmetic whose range the contract
proves. `+`, `-`, `*`, unary `-` and `abs(x)` over `Int` fields and literals
may appear in `select` and `where`, and all but `abs` also as the argument
of `avg` and `sum` (`check` refuses `abs` there with PIE-S2315), when the
contract's `int_range` bounds keep every result inside signed 64 bits.
SQLite turns an `Int` result outside them into a `REAL` without an error,
so the proof covers every intermediate result and an aggregate's argument
row by row. The bounds are computed operation by operation, each field read
on its own, so `x - x` over the full range is refused although it is 0. See
[SQLite project mode](spec/sqlite-project-v1.md#compile-refusals).

- A unary `-` before an `Int` literal is written as one signed literal, so
  `-9223372036854775808` is SQLite's `INTEGER` minimum; `abs` is `ABS(x)`,
  and `avg` and `sum` of arithmetic are `AVG(CAST(... AS REAL))` and
  `SUM(...)`.
- A `sum` of arithmetic needs bounds on one side of zero, as a `sum` of a
  field does (PIE-B1004 `sum_int_aggregate_range_proof_missing`).
- New refusal: arithmetic whose bounds leave signed 64 bits, such as `x + 1`
  over the full `int_range` or `abs(x)` over one that holds the minimum, is
  BLOCKED with PIE-B1004 `int_arithmetic_range_proof_missing`. Arithmetic on
  parameters or aggregates, `Float` arithmetic, `/`, `%`, unary `+` and an
  `Int` literal outside signed 64 bits stay PIE-B1003
  `sqlite_expression_not_admitted`, and `count` of arithmetic stays
  `sqlite_aggregate_not_admitted`.

Compatibility: PostgreSQL, MySQL and DuckDB SQL bytes, contracts and
diagnostics are unchanged, and so is the SQL of every SQLite statement that
emitted before. Only SQLite programs that were refused change:

| Code or output | Case | Before | After |
| --- | --- | --- | --- |
| PIE-B1003 | `Int` `+`, `-`, `*`, unary `-` or `abs` over `Int` fields and literals in `select` or `where`, or all but `abs` as the argument of `avg` or `sum` | `sqlite_expression_not_admitted`, and `sqlite_aggregate_not_admitted` for the `avg` or `sum` | neither: the statement emits unless a row below or another rule refuses it |
| PIE-B1004 | such arithmetic whose bounds leave signed 64 bits at some result | the PIE-B1003 details above | `int_arithmetic_range_proof_missing` at the first such operation |
| PIE-B1004 | a `sum` of such arithmetic whose bounds, every result inside signed 64 bits, hold values of both signs | the PIE-B1003 details above | `sum_int_aggregate_range_proof_missing` |
| PIE-B1003 | `count` of such arithmetic | `sqlite_expression_not_admitted` and `sqlite_aggregate_not_admitted` | `sqlite_aggregate_not_admitted`, after `int_arithmetic_range_proof_missing` where the bounds leave signed 64 bits |
| suggestion (JSON) and `hint:` (text) | `sqlite_expression_not_admitted` | `use fields, literals, parameters, comparisons of two values of one type, and, or, not and is None; arithmetic, signs, in, ranges, conditionals, casts and function calls are not available on SQLite` | `use fields, literals, parameters, comparisons of two values of one type, and, or, not, is None, and Int +, -, *, unary - and abs of fields and Int literals; Float arithmetic, /, %, arithmetic on parameters or aggregates, in, ranges, conditionals, casts and other function calls are not available on SQLite` |
| suggestion (JSON) and `hint:` (text) | `sqlite_aggregate_not_admitted` | `use count, count_distinct of an Int, Text or Bool field, min or max of an Int or Float field, or avg or sum of an Int field, each over one field of the source` | `use count, count_distinct of an Int, Text or Bool field, min or max of an Int or Float field, or avg or sum of an Int field or of Int arithmetic, each over the fields of the source` |

Known limitations:

- These forms are qualified on the measured SQLite library of the first
  tier, release `3.53.1` with its source id and compile options, under
  CPython 3.13.13 and 3.12.13 on Linux x86-64, by native cells and a
  PostgreSQL replay of their bytes; no other build or platform is
  qualified.
- The `Int` minimum written as one signed literal has native cells only,
  since PostgreSQL project emission does not write it.
- `check` refuses arithmetic in `having` (PIE-S2327) and as the argument of
  `min` or `max` (PIE-S2315) on every target.

### Windows in SQLite projects (alpha)

`pietto emit-sql --project ... --dialect sqlite`, `compile_sql`,
`compile_all_sql` and `compile_query(dialect="sqlite")` now write windows
over one `sqlite.table` source read without `group by` or an aggregate,
and the `sqlite_file` route runs them. See
[SQLite project mode](spec/sqlite-project-v1.md#admission).

- `row_number`, `rank` and `dense_rank`; `count()`; and `count`, `min` and
  `max` of an `Int` or `Float` field, keyed by fields of the source, in a
  `rows`, `range` or `groups` frame. `count()` with no partition or order
  key takes only the default frame, where it counts every row, since
  another frame counts rows in the order SQLite scans them.
- `sum` of an `Int` field whose contract `int_range` lies on one side of
  zero, in a frame from `unbounded preceding` to `current row` or
  `unbounded following`, the omitted frame included. It fails with
  SQLite's `integer overflow` exactly where PostgreSQL's exact sum raises
  SQLSTATE 22003, except that under a `limit` without an `order by` a
  partial sum that no delivered row needs may overflow with no error.
- Each window is written inline as `OVER (...)`, with `COLLATE BINARY` at
  each `Text` key, a NULLS clause at each order key and the frame the plan
  resolves written out; `exclude no others`, which excludes nothing, is
  left out.

New refusals, each BLOCKED with PIE-B1003: `sqlite_window_not_admitted` for
any other window, a named window, a window over grouped rows, a `range`
offset, `count()` with no key in another frame, or an `exclude` other than
`exclude no others`, which SQLite computes again for every row; and
`sqlite_window_sum_frame_not_admitted` for a window `sum` in another frame,
which SQLite can fail where every frame's sum fits. A window `sum` over a
mixed-sign `int_range` is PIE-B1004 `sum_int_aggregate_range_proof_missing`.

Compatibility: PostgreSQL, MySQL and DuckDB SQL bytes, contracts and
diagnostics are unchanged. Against `0.2.2`, which refused every window over
a `sqlite.table` source, these outputs change:

- A statement with windows that `0.2.2` refused as a whole with
  `sqlite_relation_shape_not_admitted` is now emitted, or reports only the
  rules it breaks, such as `sqlite_window_not_admitted` or
  `sqlite_window_sum_frame_not_admitted` at the window, or
  `sum_int_aggregate_range_proof_missing` at a window `sum`. A window over
  grouped rows still reports `sqlite_relation_shape_not_admitted`, now
  beside `sqlite_window_not_admitted` at the window.
- The suggestion of `sqlite_relation_shape_not_admitted` changes for every
  statement it refuses, a JOIN or `distinct` included, and scripts that
  match its text must follow. It now reads `SQLite emission admits one
  source read, or INNER and LEFT JOINs of sources, with where, group by,
  having, order by, limit and select, and windows over one source read
  without group by; qualify, distinct, set operations, relation lets and
  reads of another table or query are not available on SQLite`.
- The `sqlite_file` route's authorizer also allows the functions
  `row_number`, `rank` and `dense_rank`.

Known limitations:

- These forms are qualified on the measured SQLite library of the first
  tier, release `3.53.1` with its source id and compile options, under
  CPython 3.13.13 and 3.12.13 on Linux x86-64, by native cells and a
  PostgreSQL replay of their bytes; no other build or platform is
  qualified.
- A window `count`, `min` or `max` of a `Float` and `count()` over a window
  with no partition or order key have native cells only, since PostgreSQL
  project emission does not write them.
- `qualify`, `lag`, `lead`, `ntile`, `first_value`, `last_value`,
  `nth_value`, `percent_rank`, `cume_dist`, a window `avg` and windows over
  joined rows are not available on SQLite.

### DuckDB Arrow route — DuckDB 2.0.1

- The `execute-duckdb` extra now installs `duckdb==2.0.1` instead of
  `2.0.0`, with `pyarrow==26.0.1` as before. The core install is unchanged
  and still needs no Arrow.
- `execute(route="duckdb_arrow")` accepts only `duckdb` `2.0.1`. An
  environment that keeps `duckdb` `2.0.0` is refused when the attempt opens,
  before any statement: with `PIE-R2002` (`EXECUTION_DRIVER_VERSION`) for the
  installed distribution, or with `PIE-R2002` (`DUCKDB_DRIVER_PROFILE`) for
  an engine that does not report `v2.0.1` with source id `8d78114e90`.
  Upgrading `pietto` alone leaves the extra's packages in place, so
  reinstall with the extra, for example
  `pip install -U "pietto[execute-duckdb]"`.
- The DuckDB emission contract's target becomes
  `{"family": "duckdb", "release": "2.0.1"}`. A contract that still names
  `2.0.0` is BLOCKED with `PIE-B1003` (`target_release_not_reviewed`) by
  `emit-sql --project --dialect duckdb`, `compile_sql` and `compile_query`,
  and the suggestion now reads `the reviewed duckdb release is "2.0.1"`;
  write `2.0.1` in the contract. This is a compatibility change of the
  emission contract, as D79.05 states for a pin upgrade. PostgreSQL, MySQL
  and SQLite contracts are unchanged.
- DuckDB `2.0.1` names the logging setting `logging_sink` where `2.0.0`
  named it `logging_storage`, with the same value `memory`, so the session
  reads back `logging_sink`; every other setting that the route sets and
  reads back has the value it had. SQL output, result values and limits are
  unchanged. See
  [Session and attempt](spec/duckdb-arrow-route-v1.md#session-and-attempt).
- The route is qualified with `duckdb` `2.0.1` and `pyarrow` `26.0.1` on
  CPython 3.12 and 3.13, Linux x86-64 with glibc 2.28 or later
  (every unit accepted on its first attempt on 2026-11-27).

### `string_agg` over JOIN rows of a value that reads no field

In an EXPLICIT_MODULES project, `check --project` no longer ends with a
traceback (`ValueError: Aggregate argument requires exact namespace
typing.`, exit code 1) when the value of a `string_agg` over JOIN rows reads
no field of the JOIN's inputs, such as `string_agg(lower(None), ",", order by
orders.id)`, `string_agg("x", ",", order by orders.id)` or `string_agg(v,
",", order by orders.id)` after `let v = upper("x")`. It reports PIE-S2315
(`Aggregate function string_agg requires a direct field argument; expression
arguments are not supported yet`) at the call, as it reports
`count(lower(None))` and `sum(1)` over JOIN rows, and `emit-sql --project`
reports that diagnostic (`BLOCKED`) where it was `INPUT_REJECTED` with
`Project planning roots are unavailable.`

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2315 | a project's `string_agg` over JOIN rows whose value reads no field | `ValueError` from `check --project` | PIE-S2315 at the call |

A `string_agg` value that reads a field, such as `lower(c.name)`, a value
that reads no field without a JOIN, a single file and `min` or `max` of a
`let` name that reads no field are unchanged. No PIE code or detail is
added.

### Aggregates over a JOIN onto a query that reads a grouped query

In an EXPLICIT_MODULES project, `check --project` no longer ends with a
traceback (`ValueError: Contextual factors require the exact active
universe.`, exit code 1) for an aggregate over a JOIN of any kind onto a
query that reads a query grouped by a `unique(...)` key, such as
`count(r.n)` in `result` below. It accepts `count(r.n)`, `count()` and
`max(r.n)` there, as over the same JOIN onto `per_id` itself, and
`count(lhs.id)` stays PIE-S2333: only a JOIN onto a grouped query itself
matches its GROUP BY keys for an aggregate's fan-out. `emit-sql --project`
writes the accepted ones, and `compile_query` compiles them, on PostgreSQL
and on MySQL, except a FULL JOIN on MySQL, which stays PIE-B1003
`mysql_full_join_approved_non_support`.

```pietto
shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query per_id:
    from rhs
    group by:
        id
    select:
        id
        n = count()

query over_id:
    from per_id
    select:
        id
        n

query result:
    from lhs
    let r = over_id
    inner join r on r.id == lhs.key
    group by lhs.id
    select:
        k = lhs.id
        m = count(r.n)
```

`check` already accepted such a query in a project where another query joins
`per_id` itself, but `compile_query` refused it there.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R1999 | `compile_query` of such a query beside a JOIN onto `per_id` | `REQUEST_UNCLASSIFIED` (cause `ValueError`) | compiled |

No PIE code or detail is added, and every other query checks, emits and
compiles as before.

### A grouped query is keyed by its GROUP BY items

In an EXPLICIT_MODULES project, the rows of a grouped query are now keyed
by its GROUP BY items. `0.2.2` keyed them by the first outputs of the
select list, as many as there are GROUP BY items, whatever those outputs
select. Where a query selects one GROUP BY key under two names before, or
without, another GROUP BY key, such as `k` and `j` in `p` below, those two
names were its key though `p` has a row per `key` and `grp`. So an
aggregate over a JOIN whose `on` matches both names, such as
`count(l.id)` in `result`, checked, and `emit-sql --project` wrote VERIFIED
SQL that counts each `lhs` row once for each `grp` of its key. It is now
refused, as a single file refuses it (PIE-S2381), whether or not another
query of the project joins `p`:

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    group by:
        key
        grp
    select:
        k = key
        j = key
        grp
        v = count()

query m:
    from p
    select:
        k
        j
        grp
        v

query result:
    from m
    let l = lhs
    inner join l on l.key == m.k and l.key == m.j
    group by m.k
    select:
        k = m.k
        c = count(l.id)
```

The same holds for a computed or constant key selected twice
(`let k = 1`, `group by k, grp`, `select k, j = k, grp`), for P11's `let`
spelling (`let k = key`, new in this release), and for every reader of `p`
that keeps its rows: a `where`, a `def` call, a window, QUALIFY, `order by`
and `limit`, `select distinct` of every output, INTERSECT, EXCEPT, a
`where any(...)`, a `let` and two such readers in a row. `count_distinct`,
`min` and `max`, which repeated rows cannot change, stay accepted.

A query keeps the keys its rows do have:

- Every output that selects one GROUP BY key is one value of the key,
  however it is spelled: the field, `x = id`, a `let` that renames the
  field, or the `let` of a computed key. An `on` that matches either of two
  outputs that select one key matches it, so `on g.x == lhs.key` over
  `select id, x = id` and `on g.k == lhs.key` over `let k = id`,
  `group by k`, `select k` let an aggregate after the JOIN check, where
  `check --project` and `0.2.2` refused it (P11's `let` key is new). A
  single file still asks for every name (PIE-S2381).
- GROUP BY items that hold a key of the grouped query's own input, such as
  `id` of `group by id, grp` over a source keyed by `id`, key the groups
  too, so `select k = id, j = id, grp` read through a query and matched on
  `k` and `j` checks. A nullable unique key, such as `unique(key)` of a
  `key: Int | None`, keys the groups whose key is not NULL, which alone
  `==` matches, so `p` above over such a source still checks, and so does
  `result` reading `p` directly, which was refused.
- A `select distinct` query's whole row is a key of its rows, so a reader
  `select distinct: k, j` of `p` above, matched on `k` and `j` with FROM,
  checks, and so does an aggregate over a JOIN onto such a reader grouped
  by its whole row, such as `group by r.k` (`k` and `j` select one key) or
  `group by r.k, r.grp` over `select distinct: k, grp`.
- An INTERSECT or EXCEPT ALL whose left input has no strict key is its own
  row domain, as a source's rows are, where its rows had no grain at all.
  An aggregate over a JOIN onto it, or one that reads it with FROM, gets
  the ordinary fan-out proof: `count_distinct`, `min` and `max` check, and
  so does any aggregate of its rows that the JOIN cannot repeat, such as
  `count(r.id)` or `count()` after `inner join r on r.key == lhs.id`, or
  `sum(x.amt)` over `from x` after `inner join l on l.id == x.key`, where
  `lhs` is keyed by `id`; another aggregate's refusal now names the JOIN
  that repeats its rows.
- A key's outputs are a set, in any order. A query that lists the outputs
  of the key of the query it reads in another order, such as
  `select g, k` over `group by key, grp`, `select k = key, g = grp`, keeps
  that key, so an aggregate over a JOIN grouped by one of its outputs
  checks, or reports PIE-S2333, as the same program with the outputs in
  the key's order does. `check --project` and `emit-sql --project` ended
  such a program with a traceback, from `0.2.2` on, and a
  `select distinct` reader so ordered lost its key.

These keys and row domains enter every fan-out proof that reads an input's
keys, and an `on` matches them wherever a JOIN reads the query (see "An
`on` matches the keys of every query a JOIN reads").

`emit-sql --project` writes each such query as the same JOIN without the
aggregate emits, and keeps that JOIN's blocker where it has one: on MySQL a
`sum` of an `Int` field keeps PIE-B1004
`sum_int_aggregate_range_proof_missing`, and a computed key keeps PIE-B1002
after an INNER JOIN and on MySQL. The SQL of every query that emitted
before and still checks is unchanged.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate that repeated rows change, over a JOIN whose `on` matches the two names of one GROUP BY key of a query read as above, its other GROUP BY key selected | none: the query checked, and `emit-sql --project` was VERIFIED | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l; match a unique key of m in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)`` |
| PIE-S2333 | the same, the other GROUP BY key not selected | none, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l)`` |
| PIE-S2333 | P11's `let k = key`, `group by k, grp`, `select k, j = k, grp`, read and joined as above | ``Project relation semantic completion is unavailable: p`` in `0.2.2` | the first row's PIE-S2333 at `result` |
| PIE-S2333 | an aggregate over a JOIN whose `on` matches one output of a GROUP BY key selected twice, a `let` that renames the field or a computed key, as in the first item above | ``Project relation semantic completion is unavailable: q (an aggregate may read rows repeated by JOIN g; ...)`` | none: the query checks |
| PIE-S2333, traceback | a query over `group by id, grp` that selects `id` and is matched on it, and a direct JOIN onto a grouped query matched on a nullable unique key of its input, as in the second item | PIE-S2333, or for a plain reader `ValueError: Contextual factors require the exact active universe.` and exit code 1 | none |
| PIE-S2333 | a `select distinct` reader matched on its whole row with FROM, or grouped by its whole row after a JOIN onto it, as in the third item | PIE-S2333 | none |
| PIE-S2333 | an aggregate over a JOIN onto a keyless INTERSECT or EXCEPT ALL, or one that reads it with FROM | ``Project relation semantic completion is unavailable: result``, no reason | none for `count_distinct`, `min`, `max` and an aggregate of rows the JOIN cannot repeat; for another, PIE-S2333 that names the repeating JOIN, as ``... (an aggregate may read rows repeated by JOIN r)``, with the remedy clause where one applies |
| traceback | an aggregate over a JOIN grouped by an output of a query that lists a key's outputs in another order, as in the last item | `ValueError: Group protection requires complete exact key evidence.` and exit code 1, or PIE-S2333 for a `select distinct` reader | as with the outputs in the key's order: none, or PIE-S2333 |
| PIE-S2102 | a query whose aggregate these keys now prove and that has another error, such as `row_number() window(order by lhs.id)` after `group by lhs.id` | PIE-S2333 at the relation | that error, as ``Unknown field: lhs.id``, at its field |
| PIE-S2333 | other refused aggregates over a JOIN onto a grouped query or a query that reads one | the clause with or without ``; use `any(...)` for an input that only filters rows, or aggregate in a separate query first`` | that clause added or dropped where the input's key changed |

No PIE code or detail is added.

### A query's `let` that renames a field keeps the field's key

In an EXPLICIT_MODULES project, a query that selects a `let` that renames
a field of its FROM input, such as `id = z` after `let z = id` in `m`
below, now keeps the key and the value of that field for every fan-out
proof that reads the query's keys. So an aggregate over a JOIN onto `m`
grouped by `m`'s key, such as `count(lhs.id)` in `result` grouped by
`r.id`, checks, and so does one over a JOIN that reads `m` with FROM and
whose `on` matches its key; `emit-sql --project` writes them on PostgreSQL
and MySQL, where `check --project` and `0.2.2` refused them:

```pietto
shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    group by:
        id
    select:
        id
        n = count()

query m:
    from p
    let z = id
    select:
        id = z
        n

query result:
    from lhs
    let r = m
    inner join r on r.id == lhs.key
    group by r.id
    select:
        k = r.id
        c = count(lhs.id)
```

The compiled replay already rebuilt that key, so it now matches the facts
`check` derives.

An `on` matches that key where a JOIN reads `m` too (see "An `on` matches
the keys of every query a JOIN reads"), so `result` grouped by `lhs.grp`
instead of `r.id` checks, as over `select id`.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN onto such a query grouped by its key, or over a JOIN that reads it with FROM and whose `on` matches its key, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN r)`` | none: the query checks |
| PIE-S2333 | an aggregate over a JOIN onto such a query whose `on` matches its key, such as `result` grouped by `lhs.grp` | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN r)`` | none: the query checks |

No PIE code or detail is added, and no SQL changes.

### A relation of at most one row is keyed by no column

In an EXPLICIT_MODULES project, a relation whose `limit` is 0 or 1 keeps at
most one row, and an EXCEPT of a query by itself, such as
`except all p, p`, keeps none. Such a relation now has the key of at most
one row, which holds no column, beside the keys it keeps, and an `on`
equality that reads the relation matches it: an INNER or LEFT JOIN that
reads such a relation, or that it reads with FROM, repeats no row of the
other input. So `result` below, an aggregate over a JOIN onto a
reader of `p` keyed by `k` and `j` alone, checks, as `0.2.2` accepted it
through the first two outputs of `p` and an earlier step of this release
refused it (see "A grouped query is keyed by its GROUP BY items"); its LEFT
JOIN form, which `0.2.2` refused, checks too:

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    group by:
        key
        grp
    select:
        k = key
        j = key
        grp
        v = count()
    order by:
        k
        grp
    limit 1

query m:
    from p
    select:
        k
        j
        grp
        v

query result:
    from m
    let l = lhs
    inner join l on l.key == m.k and l.key == m.j
    group by m.k
    select:
        k = m.k
        c = count(l.id)
```

`m` written as `except all p, p` over the same `p` without its `order by`
and `limit`, whose rows are none, checks as well. The two reads of `p` are
one CTE, which PostgreSQL computes once and MySQL computes once or merges
into each read; `p` reads no capturing let with a `limit`, which a merged
read runs again and which may pick other tied rows, so both reads give the
same rows. A `limit` of 2 or more keeps the keys of its input only.

The key holds no more than that. A JOIN that NULL-extends such a relation,
a LEFT JOIN onto it or a FULL JOIN of it, keeps its other keys only: the
rows it NULL-extends repeat, and a FULL JOIN of two such relations keeps two
rows where neither matches. An `on` that reads no field of the relation
matches the key of no input. A capturing let's `limit`, as in a LATERAL
let that ends in `limit 1`, keeps at most one row for each outer row only,
which is no key of the let's rows, and an EXCEPT of a query by itself that
reads such a let, itself or through the relations and blocks it reads,
keeps its other keys only. An INTERSECT ALL of a query by itself keeps its
rows. Aggregates that would count rows twice there stay PIE-S2333.

`emit-sql --project` writes such queries as the same JOIN without the
aggregate emits; the SQL of every query that emitted before is unchanged.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN whose `on` has an equality, onto or with FROM over a relation with a `limit` of 0 or 1, or an EXCEPT of a query by itself, as `result` above or `inner join r on r.key == lhs.key` onto `let r = p` with `p` a `limit 1` query | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l; use `any(...)` for an input that only filters rows, or aggregate in a separate query first)``, or with the JOIN's own name | none: the query checks |
| PIE-S2333 | an aggregate that stays refused over a JOIN onto or with FROM over such a relation, as `sum(r.grp)` beside `count(lhs.id)` over `inner join r on r.key == lhs.key`, or `count(lhs.id)` over `cross join r` | ``... (an aggregate may read rows repeated by JOIN r; match unique keys of lhs and r in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)``, or ``... (an aggregate may read rows repeated by JOIN r)`` | the remedy names only the inputs whose key the `on` leaves unmatched: ``... (an aggregate may read rows repeated by JOIN r; match a unique key of lhs in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)`` where an `on` equality with the other input reads the relation, and ``match a unique key of r`` or ``match unique keys of lhs and r`` where none does, as under `cross join r`, `on True` or `on r.grp == 1` |

No PIE code or detail is added.

### A GROUP BY key that WHERE or HAVING fixes leaves a grouped query's key

In an EXPLICIT_MODULES project, a grouped query without a JOIN now reads
three facts about its GROUP BY keys:

- A top-level `and` conjunct of its WHERE or HAVING that is `x == c` of an
  `Int` GROUP BY key `x` and an `Int` literal `c`, a negative one such as
  `-1` included, or `x is None`, fixes
  `x`: its groups hold one value of `x`, so `x` leaves the key. A conjunct
  `x == y` of two `Int` GROUP BY keys makes them one value: their outputs
  are one value class, as the outputs of one key are. A HAVING name reads
  the output it names, a WHERE name the key that it, or a `let` alias of
  it, names; nothing else of WHERE or HAVING is read, not `or`,
  `!=` or another comparison, nor `not` but of `!=` (see "A WHERE that
  fixes a key by a `Text` literal, a `Float` cast or `not (x != c)`, and a
  reader's own WHERE, leave a project's key"), and a key that `on` matches
  is still matched only by an `on` equality.
- A GROUP BY key that is a closed `Int` form of another GROUP BY key's
  field, `x + c`, `c + x`, `x - c`, `c - x`, `x * c` or `c * x` with `c` an
  `Int` literal, not 0 for `*`, or `-x`, nested and through `let` names, is
  determined by that key and determines it: the groups are keyed by
  either, by each choice of one key of every such set while the choices
  number at most 16, and with more only by the first GROUP BY key of each
  set; the same bound holds for the images of an input key below, which
  past it also key the groups by the GROUP BY keys that name the key's
  fields themselves. A grouping keeps these other choices only while those
  of its groups and of its input's keys number at most 64 in all, and a
  JOIN pairs them only while its pairs of keys number at most 64, so that
  they never multiply over nested groupings or a chain of JOINs.
- A computed GROUP BY key that no such conjunct makes equal to another,
  that is no closed `Int` form of a field, and whose value reads only
  literals and `Int` fields of the query's input that are GROUP BY keys
  themselves, such as `let g = key % 3`, `coalesce(key, 0)` or
  `key * key` with `group by key, g`, is fixed by those keys: it leaves
  the key, as a key that WHERE fixes does. One that reads a header
  parameter stays in the key.
- Such a form of a field that holds a key of the grouped query's input
  keys the groups as that field does, as `let k = id + 1` with `group by k`
  over a source keyed by `id`.

On `Int` each form is one to one, and gives NULL only for NULL: an overflow
fails the statement on PostgreSQL and MySQL, and SQLite writes no such
arithmetic without a range proof. So the forms below, which `0.2.2`
accepted through the first two outputs of `p` and an earlier step of this
release refused (see "A grouped query is keyed by its GROUP BY items"),
check again: `p` with `where grp == 1`, as below, or `where grp == 2 and key
is not None`, `where grp == key`, `having grp == 1`, `where amt is None`
with `group by key, amt`, `let g = key + 1`, `key % 3`, `coalesce(key, 0)`
or `key * key` with `group by key, g`, and `let k = id + 1`, `id + 0`,
`id * 2` or `id * -1` with `group by k, grp`,
`select k, j = k, grp`:

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    where grp == 1
    group by:
        key
        grp
    select:
        k = key
        j = key
        grp
        v = count()

query m:
    from p
    select:
        k
        j
        grp
        v

query result:
    from m
    let l = lhs
    inner join l on l.key == m.k and l.key == m.j
    group by m.k
    select:
        k = m.k
        c = count(l.id)
```

These facts also check programs that `0.2.2` refused: the same `result` as
a LEFT JOIN, `result` reading `p` itself with FROM, and an `on` that
matches one output alone, such as `g = grp` beside `k = key` under
`where grp == key`, or `g` under `let g = key * 3` with `group by key, g`.
A computed key keeps PIE-B1002 after an INNER JOIN and on MySQL, as
before; the SQL of every query that emitted before is unchanged.

Under the bind-safe literal policy the `c` of such an `x * c` or `c * x`
is a slot, and `execute(values=...)` derives the key's facts again from
the bound values: bound to 0, the key is no longer one to one. Where the
executed query checks only because that key proves that its aggregate
reads no row a JOIN repeats, as `result` does over `let k = id * 2` with
`group by k, grp`, the bound SQL would count rows twice, so binding 0 is
PIE-R1004 `BINDING_INVALID` before any connection, as the MySQL `/` cell
refuses a divisor below 2. Such a query did not check before. Every other
binding binds as before: 0 where no such proof reads the key, as in a
reader without an aggregate or the grouped query executed itself, and
every value other than 0. A key such
as `id % 3` of a field that is no GROUP BY key, a filter
`grp == 1 or grp == 2`, `grp != 1` or `grp is not None`, and an equality
with a field that is no GROUP BY key, such as `where grp == id`, fix
nothing: such a program that counts a row twice stays PIE-S2333.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN whose `on` matches a grouped query's key once a GROUP BY key fixed by WHERE or HAVING, equal to another, computed from one by a closed `Int` form or computed from `Int` keys alone leaves it, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l; use `any(...)` for an input that only filters rows, or aggregate in a separate query first)`` | none: the query checks |
| PIE-R1004 | `execute(values=...)` of a bind-safe query, accepted only through the key of a GROUP BY `x * c` or `c * x` of a field as above, that binds 0 to that `c` | none: the query did not check (PIE-S2333) | `BINDING_INVALID`, before any connection |

No PIE code or detail is added.

### An `on` matches the keys of every query a JOIN reads

In an EXPLICIT_MODULES project, an `on` equality now matches the keys of
every query a JOIN reads, as `check` derives them. Before, it matched only
the keys of a query that carries them from its FROM input through
`select`, `where`, `order by` and `limit`; the keys of a query with a `let`,
a window, QUALIFY, `select distinct`, an `any(...)` filter or relationship
call in WHERE, a JOIN, a set operation, a FROM over a query block, or of a
grouped query or a query that reads one, reached no `on`, and only an
aggregate's fan-out proof read a grouped query's GROUP BY keys. So an
aggregate over a JOIN whose `on` matches such a key now checks, such as
`result` below, where `m` renames its key with a `let`, and which checks
with `select id` in `m`:

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query m:
    from rhs
    let z = id
    select:
        id = z

query result:
    from lhs
    let r = m
    inner join r on r.id == lhs.key
    group by lhs.grp
    select:
        g = lhs.grp
        c = count(lhs.id)
```

So do `m` as `select distinct: id`, a window beside `id`, a JOIN of `rhs`
onto another source that keeps `rhs.id`, and a grouped query read through
a reader with such a `let`, each matched on its key, and the forms of "A
relation of at most one row is keyed by no column" and "A GROUP BY key that
WHERE or HAVING fixes leaves a grouped query's key" joined from the other
side. A computed `let`, such as `id = z` after `let z = id + 1`, and a
UNION keep no key, so such a JOIN stays refused, and a single file keeps its
rules (PIE-S2381).

Such a JOIN's own facts follow: each row of its left input matches at most
one row of such a query, as of a source keyed by the matched field. A
refused aggregate's PIE-S2333 now also asks to match the key of such a
query where matching it would prove the aggregate and the query keeps a
key among its outputs, as
``... (an aggregate may read rows repeated by JOIN orders; match a unique
key of paid_rows in `on`, use `any(...)` for an input that only filters
rows, or aggregate in a separate query first)``. A capturing let's keys
are read too: where an `on` matches them, a refusal no longer names that
JOIN among the JOINs that repeat rows, and its remedy may ask to match a
unique key of the let or of another input, as ``... (an aggregate may read
rows repeated by JOIN o; match a unique key of o in `on`, use `any(...)`
...)`` where it named `JOIN x and JOIN o` before. A query that keeps no
key among its outputs, as a window query that does not select its
source's key, is not named. The compiled replay derives the same facts
from a bundle's records by the same law. `emit-sql --project` writes each such query as the
same JOIN without the aggregate emits; the SQL of every query that emitted
before is unchanged.

The compiled replay now orders the keys and FDs of a JOIN's input as the
JOIN does. So `pietto.execution.compile_query` of a query whose JOIN reads
a query that lists its value classes out of the order of its input, or a
key's classes out of the order of its outputs, compiles to the SQL that
`emit-sql` writes: a projection such as
`select: i = id, y = grp, x = key` over a keyed source or
`select: a = lhs.id, b = x.id, k = lhs.key` after
`inner join x on x.id == lhs.id`, a grouped query that selects its GROUP
BY keys out of their order, as `select: amt, grp` after
`group by: grp, amt`, read by a JOIN whose `on` matches it to a key of
the other input, a grouped query with `where key is None`, and a LATERAL
let's reader among them. `0.2.2` and this release so far refused it with
PIE-R1004 QUERY_NOT_EXECUTABLE (detail
`COMPILED_PROPERTY_KEY_FD_DERIVATION`).

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN whose `on` matches a key of a query with a `let`, a window, QUALIFY, `select distinct`, an `any(...)` filter, a JOIN, a set operation or a FROM over a query block, or of a grouped query or a reader of one, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN r; use `any(...)` for an input that only filters rows, or aggregate in a separate query first)`` | none: the query checks |
| PIE-S2333 | a refused aggregate over a JOIN onto such a query, or with FROM over one, that keeps a key among its outputs whose match would prove it | the clause ``; use `any(...)` for an input that only filters rows, or aggregate in a separate query first``, or no clause, as ``... (an aggregate may read rows repeated by JOIN r)`` | ``; match a unique key of <query> in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first`` |
| PIE-S2333 | a refused aggregate over a JOIN onto such a query, now that its key is read, where matching a unique key of the other input, or keys of both inputs, would prove it, as `sum(r.n)` beside `count(lhs.id)` over `from lhs` with `let r` a reader of a grouped query | the clause ``; use `any(...)` for an input that only filters rows, or aggregate in a separate query first`` | ``; match a unique key of lhs in `on`, use `any(...)` ...``, or ``; match unique keys of lhs and r in `on`, use `any(...)` ...`` |
| PIE-S2333 | a refused aggregate over a JOIN onto a capturing let whose key the `on` matches, and a later JOIN that repeats rows | ``... repeated by JOIN x and JOIN o; use `any(...)` ...``, or ``... repeated by JOIN o; use `any(...)` ...`` | ``... repeated by JOIN o; match a unique key of o in `on`, use `any(...)` ...``, or with `x` in place of `o`, or naming the rows that JOIN x keeps without a match where it is a LEFT JOIN |
| PIE-R1004 | `compile_query` of a query whose JOIN reads a query that lists its value classes out of the order of its input, or a key's classes out of the order of its outputs, as above | QUERY_NOT_EXECUTABLE (detail `COMPILED_PROPERTY_KEY_FD_DERIVATION`) | none: it compiles to the SQL `emit-sql` writes |

No PIE code or detail is added.

### Compiled bundles rebuild JOIN facts as `check` derives them

The replay of a compiled bundle now derives each JOIN's keys, grain and
fan-out facts by the rule that `check` uses: live semantic analysis is the
only authority for them ([decision record](decisions.md), PL.61). An
`on` that matches a key of a JOIN input, such as the GROUP BY keys of a
grouped query, proves in the replay that a row matches at most one row only
where `check` proves it, and a JOIN onto a grouped query's GROUP BY keys
proves an aggregate's fan-out in the replay as it does in `check`.

`compile_query` now compiles a query that joins a query grouped by keys
that cover a declared `unique(...)` key and then aggregates, such as
`result` below, on PostgreSQL and on MySQL, and `export_bundle` and
`load_bundle` accept its bundle; `0.2.2` refused it:

```pietto
shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query per_id:
    from rhs
    group by:
        id
    select:
        id
        n = count()

query result:
    from lhs
    let g = per_id
    inner join g on g.id == lhs.key
    group by lhs.id
    select:
        k = lhs.id
        n = count(lhs.id)
        m = count(g.n)
```

Changed diagnostics (queries `0.2.2` refused; no other outcome changes):

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R1999 | `compile_query` of a query described above | `REQUEST_UNCLASSIFIED` | compiled |

No PIE code or detail name is added. What `check` reports and what
`emit-sql` writes, its SQL bytes included, are unchanged, and each query
whose bundle loaded and replayed still compiles, and its new bundle loads
and replays the same SQL.

### Dependency maintenance: Psycopg 3.3.9 and NumPy 2.5.5

- `execute-postgres` now installs `psycopg[binary]==3.3.9` instead of
  `3.3.8`, and `interop-numpy` installs `numpy==2.5.5` instead of `2.5.4`.
  The core install and every other extra are unchanged.
- Only the new Psycopg pin is accepted: `postgres_rows` refuses an
  environment that keeps `psycopg 3.3.8` with `PIE-R2002` before
  connecting. Upgrading `pietto` alone leaves an extra's packages in place,
  so reinstall with the extra, for example
  `pip install -U "pietto[execute-postgres]"`. Pietto checks no NumPy
  version: `to_numpy` with `2.5.4` is expected to run but is no longer
  qualified, and `pip install -U "pietto[arrow,interop-numpy]"` moves to
  `2.5.5`.
- SQL output, result values and saved-result formats are unchanged. The
  `postgres_rows` and `postgres_adbc` routes passed fresh local runs with
  `3.3.9` against PostgreSQL 18.6, and the NumPy interop cells passed with
  `2.5.5`.

### Diagnostics of refused programs say what stops them

Five diagnostics of programs that stay refused now name their cause. No
code or detail is added or removed, and no JSON shape changes.

- `check --project` reports `min` or `max` of a `let` whose known type they
  refuse, such as `max(l)` after `let l = label` (`Text`), a `Bool`, `UUID`
  or enum `let`, or a computed one such as `lower(label)`, as a single file
  does: PIE-S2314 at the call, in place of the bare PIE-S2333 at the
  relation. A project still accepts `max(l)` after `let l = qty`, with
  and without GROUP BY.
- `round` of an aggregate that its position or its own check refuses
  reports that refusal alone, in single files and projects, without the
  bare PIE-S2104 `Invalid arguments for function round` at the call, for
  example `round(avg(x), 2) if True else 0` (PIE-S2310), `round(avg(x), 2)`
  in `where` (PIE-S2308), `round(avg(avg(x)), 2)` (PIE-S2311),
  `round(avg(label), 2)` of a `Text` field (PIE-S2314),
  `round(avg(None), 2)` (PIE-S2315) and `round(quantile(x, 2.0), 2)` (the
  PIE-S2104 of `quantile` itself). With two arguments, as
  `round(avg(label), "x")`, the digits are checked once the aggregate is
  fixed.
- A null-safe JOIN `on` statement of the emitted forms whose emission
  contract has no `operator_environment` or `identifier_case`, or another
  value, reports each such premise after the shape refusals it reported
  before.
- A statement refused while its stages are built, on PostgreSQL or MySQL,
  that reads the source `rows` and whose one inline capturing `let` reads
  the source `other`, or whose two read `other` and `third`, no longer
  reports the `identifier_case` premise, which it does not need once
  emitted as one unit. One whose `let` reads the query `up`, alone or
  beside one over `other`, keeps it, as that query is a named stage.
- On MySQL, the suggestion of PIE-B1004
  `sum_int_aggregate_range_proof_missing` ends with a sentence that names
  the [summary of the MySQL project `sum(Int)` forms](language.md#mysql-project-sumint-forms).

Changed diagnostics (programs refused before):

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | `check --project`, `min` or `max` of a `let` whose known type they refuse | the bare PIE-S2333 at the relation | PIE-S2314 at the call, as in a single file |
| PIE-S2104 | `round` of an aggregate that its position or its own check refuses, such as by PIE-S2308, PIE-S2310, PIE-S2311, PIE-S2314, PIE-S2315 or the aggregate's own PIE-S2104 | `Invalid arguments for function round` at the call beside that refusal | that refusal alone |
| PIE-B1004, PIE-B1005 | `emit-sql --project`, a null-safe JOIN `on` statement of the emitted forms, PostgreSQL or MySQL, whose contract has no `operator_environment` or `identifier_case`, or another value | PIE-B1003 `scalar_projection_requires_later_slice` for each SELECT item, `match_condition_not_in_row_domain` and `join_shape_not_admitted_in_slice7` | after those PIE-B1003, `operator_environment_declaration_missing` (PIE-B1004) or `operator_environment_declaration_mismatch` (PIE-B1005), then `identifier_case_declaration_missing` (PIE-B1004) or `identifier_case_declaration_mismatch` (PIE-B1005) |
| PIE-B1004, PIE-B1005 | `emit-sql --project`, PostgreSQL or MySQL, a statement refused while its stages are built (such as PIE-B1002 `arithmetic_outside_physical_range` on PostgreSQL or PIE-B1003 `float_division_not_realized` on MySQL) that reads a source and whose one or two `let` values capture the selected input and read sources | its refusal, then `identifier_case_declaration_missing` (PIE-B1004) or `identifier_case_declaration_mismatch` (PIE-B1005) | its refusal alone |
| PIE-B1004 | `emit-sql --project --dialect mysql`, `sum_int_aggregate_range_proof_missing` | the suggestion ``Keep this expression in check/plan, or select a direct field with a reviewed carrier: the compiler lacks the required proof. Do not invent a range, meaning or bound in the contract.`` | the same, followed by ``On MySQL, the project sum(Int) forms that emit are listed in docs/language.md#mysql-project-sumint-forms.`` |

### CPython 3.14

The compiler and CLI are now verified with CPython 3.14 on Linux x86-64,
beside 3.12 and 3.13. On 3.14, as on each of them, CI runs a compiler
job, a package job, seven runtime partitions, a completion job and three
Windows shards: 43 jobs in all with the three target jobs and the
`Qualified 3.13` job, which stay on 3.13. The package
declares the `Programming Language :: Python :: 3.14` classifier, and
`requires-python` stays `>=3.12`.

- On CPython 3.14 the extras, the SQLite build, `save` and R2 are stated
  only as measured, not claimed: uv's CPython 3.14.5 links the qualified
  SQLite 3.53.1 build, while a CPython 3.14 that links another SQLite, as
  Ubuntu's does, is refused by `save`, the saved-result calls, R2 and the
  `sqlite_file` route, as on any other build
  ([platforms and qualification](capabilities.md#platforms-and-qualification)).

### Windows support for the CLI and `pietto.compiler`

On Windows x86-64 the CLI (`check`, `emit-sql`, `fmt`, `explain` and `lsp`)
and `pietto.compiler` are now supported with CPython 3.12 and 3.13. CI runs
their tests there and smoke-tests the installed wheel without any extra on
CPython 3.12.10 and 3.13.15, and also on 3.14.10, where they are tested but
not claimed. Execution is not claimed on Windows: no
route, saved result, job or extra is qualified there. The `sqlite_file`
route refuses there (PIE-R2002), the workspace and saved-result names need
`fcntl`, which Windows CPython lacks, and the other routes are not refused,
so nothing that worked there is newly refused. The package's classifiers now
name `Operating System :: POSIX :: Linux` and
`Operating System :: Microsoft :: Windows` in place of
`Operating System :: OS Independent`; macOS is not claimed. See
[platforms and qualification](capabilities.md#platforms-and-qualification).

`emit-sql --project ROOT --all --output DIR` now writes its directory on
Windows with CPython 3.12.4 or later, where it returned
`batch_output_platform` before. It writes by path: it creates DIR and
`DIR/artifacts` with access for only their owner, SYSTEM and Administrators,
holds both open without delete sharing while it writes, refuses either one
when it is a reparse point such as a junction, checks both against their
paths before each step, creates each file exclusively under a temporary
`.pietto-*.tmp` name, checks it again and renames it into place without
replacing an existing name, checks the installed name, and writes
`manifest.json` last. DIR's ancestors, and DIR until the command holds it,
are resolved by path, so someone who can delete entries in DIR's parent can
move the output elsewhere, though no existing file is replaced; the owner's
other processes and Administrators can still change files in DIR, and so
can every local user on a volume that keeps no access lists, such as FAT32
or exFAT. Its
failures use the existing `output_path` and `output_write` kinds. See
[project CLI JSON v2](spec/project-cli-json-v2.md).

On Windows, the line ends that the CLI itself writes to stdout are now LF,
in text and JSON format alike, as `--output` files already did; the output
that the CLI wrote there through its text stream ended its lines with CRLF
before. `fmt` and `migrate` still keep the source's line endings, and stderr
keeps the platform's newline, CRLF on Windows. See
[CLI JSON v1](spec/cli-json-v1.md).

Compatibility: on Windows, a reader that expected CRLF on stdout now gets
LF; the bytes of every `--output` file, batch artifact and manifest are
unchanged, and so is stdout outside Windows. On other platforms, macOS among
them, `--output DIR` still returns `batch_output_platform`, as does Windows
with an earlier CPython; its message now reads `Safe batch directory output
requires Windows with CPython 3.12.4 or later or a supported Linux
filesystem; use stdout instead.`

### `let` names inside aggregate arguments

An aggregate reads a `let` name inside its expression argument as the
name's value, as it already read a `let` name that is its whole argument
(PL.48 (1)). In a single file and in an EXPLICIT_MODULES project, `s` below
is accepted, as `sum(qty * 2 + 1)` is, and the single file's SQL on
PostgreSQL and on MySQL is that of `sum(qty * 2 + 1)`:

```pietto
query totals:
    from orders
    let d = qty * 2
    select:
        s = sum(d + 1)
```

A single file inlines the value. An EXPLICIT_MODULES project reads the `let`
column of its row stage, also over JOIN rows, and its compiled bundle replays
and loads as the emitted query does. A `schema_version = 1` project reads
such a name as its value in a relation without GROUP BY.

- Over a source with a shape, a single file reported PIE-S2102
  `Unknown field` for `sum(d + 1)`, `avg(d + 1)` and `count(d + 1)` after
  `let d = qty * 2` and for `count_distinct(lower(l))` after
  `let l = label`, which it now accepts, and for
  `first(d + 1, order by id)` after `let d = qty`, `count_distinct(len(l))`
  after `let l = status` and, after `let d = qty % 2`, `sum(d + 1)`, which
  are now PIE-S2315, as their values written in place are. `min(d + 1)`,
  `max(abs(d))` and `median(d * 2.0)` keep PIE-S2315 there.
- Over a source without a shape, where `sum(d + 1)`, `min(d + 1)` and
  `median(d * 2.0)` after `let d = x` reported PIE-S2102, the name is read
  as its value too: `sum(d + 1)` is accepted, and `min(d + 1)` and
  `median(d * 2.0)` are PIE-S2315, as their values written in place are.
  `min(d)`, `max(d)`, `median(d)`, `quantile(d, 0.5)` and `stddev(d)` still
  report PIE-S2102 there.
- An EXPLICIT_MODULES project without JOIN inputs reported the bare
  PIE-S2333 for `sum(d + 1)` after `let d = qty * 2`, which it now accepts,
  and for `min(d + 1)` after `let d = qty`, which is now PIE-S2315, as
  `min(qty + 1)` is. With the JOIN input
  `inner join c on c.id == orders.id`, which matches the unique key of
  `customers`, it reported PIE-S2315 for `sum(d + 1)`, `avg(d + 1)` and
  `count(d + 1)` after `let d = orders.qty * 2` and for
  `count_distinct(lower(l))` and
  `string_agg(lower(l), ",", order by orders.id)` after
  `let l = orders.label`, which it now accepts, as their values written in
  place. Read from `customers` with `inner join o on o.qty == customers.id`,
  which may repeat the rows of `customers`, `sum(d + 1)` after
  `let d = customers.id` reported PIE-S2315 and now reports PIE-S2333 at
  the relation, as `sum(customers.id + 1)` does.
- A SQLite or DuckDB EXPLICIT_MODULES project, which admits no relation
  `let` stage, reported the bare PIE-S2333 for `n = count(d + 1)` after
  `let d = id`, and PIE-S2315 for it after `let d = orders.id` over
  `inner join c on c.id == orders.id`. It now passes
  `pietto check --project` for both, as for `count(id + 1)` and
  `count(orders.id + 1)`, and its emission is BLOCKED with PIE-B1003
  `sqlite_relation_shape_not_admitted` or
  `duckdb_relation_shape_not_admitted` at the `let`.
- A MySQL project keeps such a `let` as a column of its row stage: with
  `x` a nullable `Float` field, `count(-t)` after `let t = x`, which
  reported the bare PIE-S2333, passes `pietto check --project` and is
  BLOCKED with PIE-B1003 `unary_sign_requires_int_operand`, as
  `let t = -x` with `count(t)` is, while `count(-x)` emits.
- A `let` name passed to a `def` inside the argument must fit its parameter
  as the value written in place must: for `sum(nn(d) + 1)`, where `d` may be
  None and `nn` takes an `Int`, an EXPLICIT_MODULES project without JOIN
  inputs reports the bare PIE-S2333, and one with JOIN inputs or a single
  file PIE-S2395; a single file's says `got null` for a `let` bound to
  `None`.
- `string_agg(lower(d), ",", order by id)` after `let d = None` keeps the
  bare PIE-S2333 in an EXPLICIT_MODULES project, with and without JOIN
  inputs, where a single file accepts it; without JOIN inputs such a
  project accepts `string_agg(lower(None), ",", order by id)`.

In `0.2.2`, `load_bundle` refused with `PIE-R1004`
(`COMPILED_AGGREGATE_ARGUMENT`) a bundle whose aggregate argument, or
`string_agg` delimiter, is an operation that reads a `let:` name with a
computed value. The compiled replay and its independent verifier now read
such a name as its value and judge the value written in place by the same
argument law: the bundle that `compile_query` exports for `s` above loads
and renders its SQL, while one edited to read `let d = qty % 2`, or renamed
to `min(d + 1)`, is still refused, as `compile_query` refuses those sources
(`PIE-S2315`). A computed `let:` value read in a generator, as an
`order by` key or in a window's value, and a query parameter read through a
`let:` name inside an argument (`PIE-S2355`), are refused as before.

Changed diagnostics (bundles that `0.2.2` refused):

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R1004 | `load_bundle` of a bundle whose aggregate argument is an operation that reads a computed `let:` value the aggregate admits written in place, such as `sum(d + 1)` with `let d = qty * 2` | `COMPILED_AGGREGATE_ARGUMENT` | loads |

### `min` and `max` of a `let` name in single files

A single file now accepts a `let` name of an `Int`, `Float`, `Decimal`,
`Date` or `Timestamp` value as the whole argument of `min` or `max`, as an
EXPLICIT_MODULES project already did (PL.48 (3)), and inlines the value, so
`hi` below is PostgreSQL's `MAX(("qty" * 2))` and `earliest` is
`MIN("order_date")`:

```pietto
query extremes:
    from orders
    let doubled = qty * 2
    let placed = order_date
    select:
        hi = max(doubled)
        earliest = min(placed)
```

- A single file that reported PIE-S2315 for such a call, with or without
  GROUP BY, now accepts it, also for a computed value such as `qty * 2`,
  `qty % 2`, `abs(qty)` or `order_date if paid else None` and for a literal
  such as `let w = 3`, although `max(qty * 2)` and `max(3)` written in place
  stay PIE-S2315. On MySQL `max(w)` after `let w = qty * 2` is
  ``MAX((`qty` * 2))``; PostgreSQL casts a value it may type as `integer`
  to `bigint` (`MAX(CAST(3 AS bigint))` after `let w = 3`). SQLite writes a
  `let` that renames a field as that field (``MAX(`orders`.`qty`)``) and
  refuses a computed or literal value at `emit-sql` (PIE-B1000), which
  `check` now passes, and it refuses `max(w)` after `let w = day` at
  `emit-sql`, as it refuses `max(day)`.
- A `schema_version = 1` project check now types such a call in a relation
  without GROUP BY as an aggregate, as a single file does: an expression
  over it there reports its errors and warnings (`max(w) + "a"` is
  PIE-S2105), a projection without an aggregate beside it is PIE-S2312
  (`z = amount` beside `m = max(w)`, which passed before), and a relation
  that reads its output `m` reports its errors and warnings too (`m + "a"`
  is PIE-S2105), while `lag(m) window(order by m)` there passes instead of
  PIE-S2103, as in an EXPLICIT_MODULES check.
- A `let` name bound to `None` keeps PIE-S2315 in a single file, and one of a
  `Text` or `Bool` value PIE-S2314. `max(w + 1)` after `let w = qty`,
  `median(w)` after `let w = price` and `max(w) window(order by id)` after
  `let w = qty` keep PIE-S2315, PIE-S2315 and PIE-S2104 in a single file,
  and an EXPLICIT_MODULES project checks `max(w)` after `let w = qty * 2`
  as before.

### A `let` that renames a grouped field can be selected

A relation with `group by` can now select a `let` that renames a field it
groups by, whether `group by` writes the field (`group by status`) or the
`let` name (`group by state`): by its name (`state`), as another output's
whole value (`label = state`), and `order by` and `having` read that
output, except a project's `order by` of the name itself with JOIN inputs
(below). It selects that field's key, as selecting the field does. The
query below checks and emits in a single file on PostgreSQL and MySQL, and
an explicit-module project and a LEGACY_FLAT project check accept it. Over
the published `BIGINT` contract, `pietto emit-sql --project`, `compile_sql`
and `compile_query` accept `k` after `let k = key` and `group by k` on both
targets. A project keeps such a `let` as a column of its row stage, so on
MySQL the guarded `sum` of an `Int` field (PIE-B1004
`sum_int_aggregate_range_proof_missing`), the `count` of the sign of a
nullable `Float` field (PIE-B1003 `unary_sign_requires_int_operand`) and a
`Float` group key (PIE-B1003
`group_key_type_outside_reviewed_comparison_domain`) keep their blockers
beside it, where the field-spelled query emits.
A single file emits for the query below the SQL of `state = status` under
`group by status`, on PostgreSQL and MySQL, and a SQLite single file emits
`a` after `let a = amount` and `group by a` as `a = amount` under
`group by amount`. SQLite and DuckDB explicit-module projects now pass
`pietto check --project` for `a` after `let a = amount` and
`group by amount`, and refuse it at emission with PIE-B1003
`sqlite_relation_shape_not_admitted` or `duckdb_relation_shape_not_admitted`
at the `let`, where `a = amount` emits.

```pietto
shape Order:
    id: Int
    status: Text

source orders: Order = postgres.table("orders")

query by_status:
    from orders
    let state = status
    group by state
    select:
        state
        n = count()
    order by state
```

Compatibility: these outputs change, each for a program that was refused
before:

| Code or output | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2329 | a single file selects such a `let` by its name, as `state` above | ``Let binding conflicts with projection output name: state; a query with GROUP BY cannot select a `let` name here yet: write status in place of state`` | none: the query checks and emits |
| PIE-S2102 | a single file projects it, as `label = state`, or a LEGACY_FLAT check does when `group by` writes the field | ``Unknown field: state; a query with GROUP BY cannot select a `let` name here yet: write status in place of state`` | none |
| PIE-S2321 | `order by state` beside such a refused selection | `Unsupported grouped ORDER BY item; expected a supported select output name` | none |
| PIE-S2333 | an explicit-module project relation without JOIN inputs that selects or projects such a `let` | `Project relation semantic completion is unavailable: <relation>` at `check --project`, and `emit-sql --project` BLOCKED with it | none: VERIFIED on PostgreSQL, and on MySQL but beside the three MySQL cells above, which keep their blockers; `n = sum(nope)` reports PIE-S2102, as in a single file |
| PIE-S2333 | the same relation in a SQLite or DuckDB explicit-module project | as above | `check --project` passes, and the artifact is BLOCKED with PIE-B1003 `sqlite_relation_shape_not_admitted` or `duckdb_relation_shape_not_admitted` |
| PIE-S2102 | without JOIN inputs, a grouped window beside such a selection orders by the `let`, as `r = row_number() window(order by state)` | `Unknown field: state` at the window, in such a project in place of the PIE-S2333 above and in a single file beside the PIE-S2102 of a projection such as `label = state` | none beside `state`, `label2 = state` or `status = state`; beside `label = state` alone, over a field `label`, a single file and such a project still report `Unknown field: state` at the window |
| PIE-S2326 | `having` reads such an output, as `having label == "open"`, or, without JOIN inputs, the field selected under `group by state`, as `having status == "open"` | `Having output is not a group-key or direct aggregate projection: <output>` in a single file; for `having status == "open"` also in such a project, where `having label == "open"` reported the bare PIE-S2333 above; with JOIN inputs, in a single file | none |
| PIE-S2329, PIE-S2102 | a single file over a source without a shape selects such a `let` by its name or projects it | `Let binding conflicts with projection output name: state` without a hint, or the second row's PIE-S2102 with its hint | none: `check` reports only PIE-S2303 and `emit-sql` refuses it with PIE-B1000, as with the field |
| PIE-S2317 | `group by state, status` with `state` selected | the PIE-S2329 above in a single file, PIE-S2333 in a project | `Duplicate GROUP BY key: status`, as for `group by status, status` |
| other errors | a single file's other SELECT items beside such a `let` and an aggregate, such as `status` (PIE-S2318) or `next = lower(state)` (PIE-S2319) | reported beside the PIE-S2329 | none: they read the key |
| PIE-S2329, PIE-S2102 | a single file's query without aggregates that computes an output from such a `let`, as `next = lower(state)` beside `state` or `status`, and a LEGACY_FLAT check of it when `group by` writes the field; also a single file's item without an alias that reads such a `let` beside an aggregate or is one, as `lower(state)` beside `n = count()`, or `sum(m)` after `let m = qty` and `group by m` | PIE-S2319 beside the PIE-S2329 above for `state`, beside `Unknown field: state` for `status` and in the LEGACY_FLAT check; for the item without an alias, its PIE-S2319 or PIE-S2313 beside `Unknown field: state` or `Unknown field: m` | PIE-S2319 alone, with the output's own errors, as for `next = lower(status)`; for the item without an alias, its PIE-S2319 or PIE-S2313 alone |

The hint ``a query with GROUP BY cannot select a `let` name here yet: write
<field> in place of <name>`` no longer appears; scripts that match it must
follow. These stay refused, with their codes and texts:

- a `let` that is no GROUP BY key, as `let state = status` beside
  `group by id`: in a single file PIE-S2329 for `state` and PIE-S2102 for
  `label = state`, each with the hint `state is not a GROUP BY key`, and in an
  explicit-module project PIE-S2333;
- with JOIN inputs, an explicit-module project's `order by` of such a
  `let` that it selects by its name, as `state` then `order by state`:
  PIE-S2321 at `pietto check --project`, as before, with the text
  `Unsupported grouped ORDER BY item; expected a supported select output
  name`; `label = state` then `order by label` is accepted, and a single
  file accepts both;
- a `let` that names a computed `let`, as `let state = trimmed` beside
  `let trimmed = lower(status)` and `group by state`, with its two-query
  hint.

### Editor sessions that outlive any internal error

The alpha `pietto lsp` server no longer stops when an error inside Pietto
occurs outside the analysis of a document or a project root: while it
stores or publishes an analysis's result, answers a request or handles a
notification. As for an error in the analysis itself, it writes
`pietto lsp: internal error; continuing` and the traceback to standard
error, and the session goes on. A request that the error stopped receives
JSON-RPC `-32603` `Internal error`, and a notification that it stopped is
handled no further. When an error stops an analysis, or the storing or
publishing of its result, the document or root clears every diagnostic set
it had published and keeps no editor facts, so the diagnostics of an older
text no longer stay on the new one; the next change analyses it again.
Closed standard output still ends the session with exit code 1, and an
interrupt is not caught. A standard error that cannot be written changes
none of this.

Before (measured at `6fa66291` on Linux with CPython 3.13.13, in a
`pietto lsp` process whose analysis, publishing and completion were made
to raise `RuntimeError` for marked texts): after version 1 of a document
published its diagnostics, an error in the analysis of version 2 left them
on version 2's text, and an error while publishing version 3's result ended
the server with exit code 1 and the traceback, so later messages got no
reply. After: version 2's set is cleared, the completion request whose
answer fails receives `-32603`, the later versions publish their
diagnostics, and `shutdown` and `exit` end the session with exit code 0.
The CLI commands, CLI JSON and PIE codes are unchanged. The surface is
alpha until the Phase82 freeze.

### Editor project roots nested through a symbolic link

The alpha `pietto lsp` server now reports the overlap of a project root
nested in another root through a symbolic link. Two roots select one file
when its path under one root, with that root replaced by its real path, is
the real-path form of a path that the other root selects, so each root's
spelling of that file receives only `This file belongs to two project
roots: <root 1> and <root 2>. Keep one of them in projectRoots.`, as for
roots nested as written. Either root may be the link. The file's own links
are still never resolved.

Before (measured at `6fa66291` on Linux with CPython 3.13.13): with
`"projectRoots": ["/work/port", "/work/link"]`, where `/work/port` selects
`**/*.pietto` and `/work/link` is a symbolic link to the project
`/work/port/sub`, the server published the ordinary diagnostics of
`sub/inner.pietto`, an unresolved import, at both
`file:///work/port/sub/inner.pietto` and `file:///work/link/inner.pietto`,
without the overlap diagnostic. After: both URIs show only the overlap
diagnostic.

This removes the known limitation of `0.2.2` and earlier for such roots. A
document that the editor opens under a spelling that no root selects as
written is still checked alone, as before: under a third spelling, under
the real paths of both roots but under neither as written, or under the
outer root's spelling of a file that only the inner root selects. A root
reached through a link checks its own spelling's open buffer while the
other root reads the file from disk. Roots as written, the other
conflict diagnostics, the CLI commands, CLI JSON and PIE codes are
unchanged. The surface is alpha until the Phase82 freeze.

### A keyless `count()` window's project refusal is documented

The language reference and the capability page now say that project
PostgreSQL SQL refuses a `count()` window with no partition or order key,
and with no frame, a ROWS frame or a RANGE frame without an offset, with
PIE-B1004 `window_result_anchor_missing`, as it has since `0.1.10`, while
a single file emits it, unframed as `COUNT(*) OVER ()`. With no order key
a RANGE offset is refused first, with PIE-B1003
`offset_range_requires_exactly_one_order_key`, and a GROUPS frame is
PIE-S2104 at `check`. Project MySQL refuses each such window with
PIE-B1003, as every aggregate window outside its eleven paired forms.
Nothing a program checks or emits changes.

### Faster `import pietto.execution`

`import pietto.execution` now loads only its seven access, input, premise
and limit classes: `PostgresAccess`, `MySQLAccess`, `DuckDBArrowInput`,
`SQLiteFileInput`, `PostgresDeploymentPremise`, `MySQLDeploymentPremise` and
`ExecutionLimits`. Every other name, from `compile_query` and `execute` to
`R2SourceInput` and the error and result classes, imports its owner, and
with it the project compiler and `hashlib`, when it is first read, as the
saved-result names already did.
`__all__`, the names and the objects they read as are unchanged. See the
[effects of execution](execution.md#effects).

### Editor messages nested more than 1000 deep

The alpha `pietto lsp` server now reads a message body only when its arrays
and objects nest at most 1000 deep, counted outside strings before the body
is decoded. A deeper body receives JSON-RPC `-32700` `Parse error` with a
null id, as invalid JSON does, and the session goes on. Until now the
Python interpreter decided: its `json` refused a body only past its own
recursion limit, so the depth that became a parse error differed between
interpreters and platforms.

Before (measured at `588d9093` on Linux with uv's CPython 3.12.13, 3.13.13
and 3.14.5, by the answer of a `pietto lsp` process to one framed body of
nested arrays, of nested objects or of both): a body was a parse error
from 9998 levels on 3.12.13, from 9999 on 3.13.13 and from 40124 on
3.14.5, while natural CI's CPython 3.14.10 on Linux read a body of
100,000 levels and answered `-32600`. After: on each of the three a body
of 1000 levels is read and one of 1001 levels is a parse error; the bound,
not the interpreter, decides. A body that any of the three refused is
still refused. The CLI commands, CLI JSON and PIE codes are unchanged. The
surface is alpha until the Phase82 freeze.

### Emission contracts and saved-job rows nested too deeply

`emit-sql --project` and the Python compile API now read an emission
contract only when its arrays and objects nest at most 128 levels deep,
counted outside strings before the JSON is decoded, for every dialect.
Deeper bytes are refused as `emission_contract_schema` with `Emission
contract nests deeper than 128 levels.`, the reason that a valid contract
nested that deep already received, also when they are not valid JSON, even
where their first fault comes before the deep part; bytes that start with
a byte-order mark or are not UTF-8 keep those reasons. Until now such
invalid bytes got the `json` module's reason, such as `Invalid JSON
emission input: Expecting value (line 1, column 130).`, up to the
interpreter's own recursion limit, so the same bytes got different reasons
on different interpreters. Before (measured at `90333319` on Linux with
uv's CPython 3.12.13, 3.13.13 and 3.14.5, for `[` repeated d times then
`x`, through the PostgreSQL, DuckDB and SQLite readers alike): the nesting
reason from d = 9997 on 3.12.13, from 9998 on 3.13.13 and from about
40,100 on 3.14.5, whose limit follows the stack. After: from d = 129 on
each of the three. A contract nested at most 128 levels reads as before;
the exit code, the error kind, the CLI JSON shape and the PIE codes are
unchanged.

Six kinds of saved-result workspace row are now read under a bound of 32
levels, which no Pietto store exceeds, so only a damaged or edited
`store.sqlite` holds a deeper one: an operation's request and result, an
attempt's outcome as a job record or checkpoint snapshot reads it, a job's
compatibility record, a binding vector and an extraction specification.
Such a row nested deeper than 32 levels is now refused before it is
decoded, exactly as a row that is not JSON is: `operation_result` and
`inspect_job` raise `PIE-R1009` with cause `JSONDecodeError`, and the other
readers of these rows refuse it as they refuse one that is not JSON. Until
now the interpreter decided: `operation_result` returned a result row 9998
levels deep on 3.13.13 and 3.14.5 but refused it on 3.12.13 with cause
`RecursionError` (measured as above). On all three, `inspect_job` read a
compatibility row 400 levels deep and refused one of 600 levels with cause
`RecursionError`. After: such rows are refused from 33 levels on each of
the three, and a row at most 32 levels deep reads as before.

### Other saved-job rows nested too deeply

The bound of 32 levels that "Emission contracts and saved-job rows nested
too deeply" puts on six kinds of saved-result workspace row now also holds
for every other row that is decoded: no saved-job row is now decoded deeper
than 32 levels. The rows newly bounded are a closing attempt's outcome as a
publication reads it, the failure and the cleanup that its closing
observation recorded, a retention's scope, the files that a decided
collection pinned, and a delivery stream's row layout with the coordinate
scheme that it records, which the reference sink checks with each effect's
row. No Pietto store holds one of them deeper than 32 levels either, so
only a damaged or edited `store.sqlite` does. Such a row nested deeper than
32 levels is now refused before it is decoded, exactly as a row that is not
JSON is: `publish_saved_generation` raises `PIE-R1009` with cause
`JSONDecodeError`; the reference sink's check refuses the effect as
`SINK_EFFECT` when its layout or row nests that deep, as when either is not
JSON, and lets `JSONDecodeError` out when the coordinate scheme in the
layout does, as when that scheme is not JSON; and the other readers of
these rows refuse it as they refuse one that is not JSON. Until now the
interpreter and the caller's stack decided (measured as above, by each
reader over a damaged store): each of these readers read such a row up to
json's limit, just under 10,000 levels on 3.12.13 and 3.13.13 and about
40,000 on 3.14.5, where it also moved between identical runs, and failed on
a deeper one with `RecursionError`, which the sink's check reports as
`SINK_EFFECT` for a layout or row but lets out for the scheme. So a
publication refused a closing failure 10,000 levels deep as
`PUBLICATION_PRIMARY` on 3.14.5 but with cause `RecursionError` on the
other two, and the reference sink's check accepted an effect whose layout
nested 10,000 levels on 3.14.5 but refused it on the other two. After: such
rows are refused from 33 levels on each of the three, and a row at most 32
levels deep reads as before. The reference sink loads the store's reader
only when it checks an effect, so `create_reference_sink` and
`ReferenceSinkDescriptor` still import without the POSIX `fcntl` module,
which Windows CPython lacks, as
[the execution guide](execution.md#known-limitations) says. No PIE code
or public shape changes.

### Single-file MySQL `date_trunc` of a `Timestamp` is `DATETIME(6)`

Single-file MySQL SQL now casts each `date_trunc` of a `Timestamp` to
`DATETIME(6)`, the MySQL type of a `Timestamp` field, so
`date_trunc("month", at)` is

``CAST(TIMESTAMP(DATE_SUB(DATE(`at`), INTERVAL (DAYOFMONTH(`at`) - 1) DAY)) AS DATETIME(6))``

and `max(t)` after `let t = date_trunc("month", at)` is the `MAX` of that.
Before, the value was `TIMESTAMP(...)` alone, a `DATETIME` without
fractional seconds digits, so its column, or the column of its `min` or
`max`, was a `DATETIME` where a `Timestamp` field's column is a
`DATETIME(6)`; the values were the same. A native MySQL 8.4.12 run of each
unit as a row value and as a `min` and a `max`, a grouped `max` of the
`month`, a `Timestamp | None` at the `hour` and a `day` around a `minute`
returns the same rows as before, now in `DATETIME(6)` columns.

- Breaking: each single-file MySQL statement with a `date_trunc` of a
  `Timestamp` has new SQL, and the column of that value, or of a value
  computed from it such as its `min` or `max`, a `coalesce` or a
  conditional, is a `DATETIME(6)`, which MySQL prints with six fractional
  digits (`2025-01-01 00:00:00.000000`) where the `DATETIME` printed none
  (`2025-01-01 00:00:00`). The owner authorized this change of the public
  SQL as an item of its own.
- Unchanged: a `date_trunc` of a `Date`, PostgreSQL SQL, and MySQL project
  emission, which still refuses a `date_trunc` (PIE-B1003
  `scalar_call_signature_not_admitted`).

Compatibility: these outputs of single-file `emit-sql --dialect mysql`
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | `date_trunc(unit, x)` of a `Timestamp` `x`, for each unit | `TIMESTAMP(...)` | `CAST(TIMESTAMP(...) AS DATETIME(6))` |
| MySQL column type | such a value, or a value computed from it such as its `min` or `max`, a `coalesce` or a conditional | `DATETIME` | `DATETIME(6)` |

No diagnostic code is added and no JSON shape changes.

### A failed job coordinator ends its attempt instead of waiting forever

`save`, `save_recoverable`, `recover` and `relay_live` run their attempt
through the workspace's private coordinator, whose control lane admits the
attempt and stops it at its deadline (`limits.seconds`, or the `seconds` of
`recover`). When that lane failed, nothing admitted or stopped the attempt
and the call waited forever, past its deadline. Now a failed control lane
ends each attempt that it has not started with the terminal `REFUSED`,
stops one that runs as closing the coordinator does (`STOPPED`), and refuses
any later attempt of that coordinator, so the call returns: with that
terminal in its reply, or, when the lane failed before the call submitted
its attempt, with `PIE-R1009` and the detail `RUNTIME_CLOSED`. A `REFUSED`
attempt that the lane was admitting has the settlement `UNKNOWN`, since its
admission may be recorded; a later coordinator settles it.

One way the lane could fail was its first open of the workspace.
Each SQLite connection to `store.sqlite` keeps the files `store.sqlite-wal`
and `store.sqlite-shm`, and SQLite removes them when the last connection
closes. An open of the workspace lists its files and then checks each one,
so when another connection's last close removed a `-wal` or `-shm` file
between the two, the open refused with `WORKSPACE_OBJECT`. Opening a
workspace, and opening a reference sink with its `sink.sqlite-wal` and
`sink.sqlite-shm`, now passes over such a file that is gone, or being
removed, when it is checked. Every other file, and a `-wal` or `-shm` file
that is there, is checked as before.

- Fixed: a public call on a workspace (or on a reference sink) that another
  thread or process closed at the same moment could fail with `PIE-R1009`
  and the detail `WORKSPACE_OBJECT` (or `SINK_OBJECT`); it now proceeds.
- Fixed: `save`, `save_recoverable`, `recover` and `relay_live` could hang
  when the coordinator's control lane failed, for this or any other reason;
  they now return as above.
- Unchanged: no diagnostic code, terminal name or JSON shape is added; an
  attempt that the coordinator admits and runs ends as before.

### An INNER JOIN's `on` null tests narrow in projects as in a single file

`emit-sql --project` and `compile_query` now narrow every field that an
INNER JOIN's `on` proves non-null, as a single file does: besides a
comparison's field operand, a nullable `Bool` field that is a top-level
`and` operand of the `on` (`and r.flag`) and the field of `field is not
None` as such an operand (`and r.note is not None`), also in the body of a
relationship the `on` calls and, on PostgreSQL, in the `on` of an INNER
JOIN over `unnest(...)`. Each such field is a non-null column of the result
unless an earlier outer JOIN NULL-extended it or a later RIGHT or FULL JOIN
NULL-extends it, and the emitted `ON` keeps the test that proves it.
`0.2.2` checked these programs but BLOCKED them at emission with PIE-B1002
`join_output_nullability_drift` on PostgreSQL and MySQL, the known
limitation that `0.1.3` lists for the `Bool` field; they now emit, as
`result` below does with `f` and `x` non-null:

```pietto
shape Row:
    id: Int
    flag: Bool | None
    note: Text | None

source rows: Row = postgres.table("rows")

query result:
    from rows
    let r = rows
    inner join r on rows.id == r.id and r.flag and r.note is not None
    select:
        a = rows.id
        f = r.flag
        x = r.note
```

The SQL of every program that emitted before is unchanged. The same test in
WHERE still narrows nothing, nor does `is None`, a test inside `or` or `not`,
or a test of a computed value such as `lower(r.note) is not None`. SQLite and
DuckDB projects keep refusing an `on` that is not equalities of fields.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-B1002 | `emit-sql --project` or `compile_query` of an INNER JOIN whose `on`, or the body of a relationship it calls, has a nullable `Bool` field, or `field is not None`, as a top-level `and` operand (an INNER JOIN over `unnest(...)` too, on PostgreSQL) | `join_output_nullability_drift` | none: the query emits |

No PIE code or detail is added.

### A project JOIN relation is checked past a refused `where` or `let:`

In an explicit-module project, a relation with JOIN inputs whose `let:`
clause or WHERE is refused now reports the errors of its later clauses as a
single file does, beside that refusal. Before, it stopped there: it
reported the refusal alone, with the errors of its SELECT items at most, so
it missed PIE-S2312 and PIE-S2381 of a mixed aggregate projection (the 20
cases the PIE-S2312 row listed), the errors of its aggregates, windows,
QUALIFY and ORDER BY keys, and the PIE-S2335 of an ambiguous read after a
refused `let:`. The relation stays refused: nothing that `check --project`
accepted changes, and `emit-sql --project` emits no SQL for it.

- Beside `let z = o.nosuch` or `where o.nosuch > 1`,
  `select: k = items.id, n = sum(items.price)` now also reports PIE-S2312;
  beside `let z = nosuch` or `where nosuch > 1` also PIE-S2381. As in a
  single file, PIE-S2381 is not reported when the refused clause reads a
  name that several inputs have or a dotted name of no field, and a refused
  WHERE's `o.id is None` still keeps only the unmatched rows of LEFT JOIN
  `o`.
- A read of a binding that the `let:` clause refuses for its value reports
  nothing in a SELECT item, WHERE, QUALIFY, an `any(...)` predicate or the
  argument of an aggregate or aggregate window, is PIE-S2102 as a grouped
  output, a GROUP BY key or a window key whose value is a name, and
  PIE-S2103 as a window key whose value is computed, as in a single file.
  As an ORDER BY key beside an aggregate it is its written value, as in a
  single file: an input field (PIE-S2380) when that value reads one, such
  as `o.nosuch`, and none when it reads no field, such as `nosuch`. A
  binding that PIE-S2329 refuses by name is reported nowhere, and as such
  a key reads the field it shadows. One without an error of its own that
  the clause does not admit, such as `k = None`, is read as its written
  value where a project reads a `let` value, as in a single file: as a
  grouped output or GROUP BY key it is PIE-S2102 with the hint of a
  computed value, as an ORDER BY key beside an aggregate a constant key
  (PIE-S2380), and as an aggregate's argument PIE-S2315.
- In any grouped JOIN relation, a computed output that GROUP BY refuses
  (PIE-S2319) now also reports its own errors, as a single file does: for
  example `x = abs(o.nosuch, 1)` reports PIE-S2104, PIE-S2319 and
  PIE-S2102.

Compatibility: only the project diagnostics of programs that already
report an error change: those of `check --project`, `emit-sql --project`,
`explain --project`, `compile_sql`, `compile_query`'s `CompileRejected` and
the project diagnostics that `pietto lsp` publishes:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| Diagnostics | JOIN relation whose `let:` or WHERE is refused | the refusal, and the errors of its SELECT items without aggregates or windows | the refusal and the errors of every later clause: those a single file reports, and a project's own refusals of a later clause (below) |
| Diagnostics | grouped JOIN computed output | PIE-S2319 | its own errors and PIE-S2319, in single-file order |

No diagnostic code is added and no JSON shape changes.

Known limitations: the differences from a single file that do not follow a
refused clause stay after one too: those the 0.1.8 notes list (the order
of some diagnostics, PIE-S2333 for an aggregate's fan-out without
PIE-S2312, ORDER BY keys and PIE-S2321 after a SELECT error, PIE-S2304's
severity, PIE-S2332 in QUALIFY) and others, such as the ORDER BY of a
SELECT output, a grouped output that reads a `let` name (PIE-S2333 in a
project), an aggregate window whose argument is a `let` name of no field,
the PIE-S2381 of an aggregate whose argument has an error of its own, such
as `count(None)`, and an asof JOIN that a project does not lower
(PIE-S2336), which stops the relation before its later clauses, a refused
`let:` clause or WHERE included. Where a project reads no `let` value, a
read of a binding without an error of its own that a refused `let:` clause
does not admit, such as `k = None`, reports nothing, where a single file
types it as written: in QUALIFY, except beside an aggregate without GROUP
BY, as an aggregate window's argument and in an `any(...)` predicate
(`k > 1` is PIE-S2105 and `sum(k) window(...)` PIE-S2315 in a single
file). An ORDER BY key beside an aggregate that names a binding that
PIE-S2329 refuses, where several inputs have that field, reports its
PIE-S2335 alone, as without the binding, where a single file also reports
PIE-S2380. As a refused clause no longer stops the relation, a project's
own refusal of a later clause is now reported beside it where a single
file reports the refusal alone: an ORDER BY key that names a SELECT output
beside JOIN inputs (PIE-S2102 `...; a project relation with JOIN inputs
cannot order by a SELECT output yet ...`), and PIE-S2331 for a QUALIFY
without a window beside an aggregate, which a single file accepts. A
project still types an `any(...)` whose predicate has an error as unknown,
where a single file types it Bool, also through a refused binding, so the
type errors of the expressions that read it are missing; and where a
single file reads a refused `z = nosuch` inside an `any(...)` predicate,
it reports `nosuch` once more as an ANY field, at the binding, which a
project does not.

### Single-file MySQL `Timestamp` constants are `DATETIME(6)`

Incompatible change of the public MySQL SQL: single-file MySQL SQL now
writes every read of a `Timestamp` constant or `--set` value with six
fractional digits, also when they are zero, so after
`stamp0: Timestamp = "2024-01-31 08:30:00"` a read of `stamp0` is
`TIMESTAMP '2024-01-31 08:30:00.000000'` where it was
`TIMESTAMP '2024-01-31 08:30:00'`. MySQL types such a literal by its
fractional digits, so the old spelling was a `DATETIME` without fractional
seconds digits where a `Timestamp` field's column is a `DATETIME(6)`: the
column of such a read, or of a value computed only from such reads, such as
its `min` or `max` (`max(t)` after `let t = stamp0`), a conditional or a
two-argument `min` or `max` of them, was a `DATETIME`. It is now a
`DATETIME(6)`, which MySQL prints with six fractional digits
(`2024-01-31 08:30:00.000000`); the values are the same. The `date_trunc`
repair of this release made the same change for `date_trunc`, and the
`nullif` repair below makes it for a `nullif` of such reads.

- Breaking: each single-file MySQL statement that reads a `Timestamp`
  constant or `--set` value whose fractional seconds are zero (also when
  written `.000000`) has new SQL, wherever the constant is read: SELECT
  items, `let` values, WHERE, a GROUP BY or ORDER BY key computed from it,
  comparisons and function arguments. A column whose `Timestamp` value
  is computed only from such reads is a `DATETIME(6)` where it was a
  `DATETIME`. The owner authorized this change of the public SQL as an
  item of its own.
- Unchanged: a value with nonzero fractional seconds, which was already
  written with six digits, PostgreSQL SQL, and MySQL project emission,
  which refuses constants (PIE-S2392).

A native MySQL 8.4.12 run of such a read as a row value, as a `min` and a
`max`, as a grouped `max`, in a WHERE comparison and equality, in a GROUP BY
key and an ORDER BY key, in `coalesce`, a two-argument `max`, a
conditional, `date_trunc`, `hour` and `date_of`, and of a `--set` value,
and a review run of a conditional and a two-argument `min` of two such
reads, return the same rows as before, each `Timestamp` column now a
`DATETIME(6)`.

Compatibility: these outputs of single-file `emit-sql --dialect mysql`
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | a read of a `Timestamp` constant or `--set` value whose fractional seconds are zero | `TIMESTAMP '2024-01-31 08:30:00'` | `TIMESTAMP '2024-01-31 08:30:00.000000'` |
| MySQL column type | a column whose `Timestamp` value is computed only from such reads, such as the read, its `min` or `max`, a conditional or a two-argument `min` or `max` of them | `DATETIME` | `DATETIME(6)` |

No diagnostic code is added and no JSON shape changes.

### MySQL `nullif` of `Timestamp` values keeps its type and value

Incompatible change of the public MySQL SQL: single-file MySQL SQL now
writes a `nullif` of `Timestamp` values as
``CAST(CAST(NULLIF(`a`, `b`) AS CHAR) AS DATETIME(6))``, where it wrote
``NULLIF(`a`, `b`)``, and MySQL project SQL writes it the same way. MySQL
types a `NULLIF` of two `DATETIME` values as a `VARCHAR`, so the column of
such a `nullif`, or of its `min`, `max` or `coalesce`, was a
`VARCHAR(26)`, where `nullif(T, T)` is a `T`. Where MySQL needs a
temporal value from it, as in `hour`, `minute`, `date_of`, `year`,
`month`, `day` or `date_trunc` of the `nullif` or in its comparison with
a field, it read it as a number rounded to the second, so such results
could be wrong for a value with fractional seconds: with a different
`maybe`, `hour(nullif(at, maybe))` was 11 and `minute(nullif(at, maybe))`
0 for an `at` of `2024-12-31 10:59:59.999999`;
`date_of(nullif(at, maybe))` was `2025-01-01`, and `year`, `month` and
`day` of it 2025, 1 and 1, for an
`at` of `2024-12-31 23:59:59.999999`, and each was the next day's for any
`at` from 23:59:59.5 on; and `nullif(at, maybe) == at` was false for an
`at` of `2024-03-01 10:00:00.123456`. A MySQL project's `hour`, `minute`,
`date_of`, `year`, `month` and `day` of such a `nullif` and its comparison
with a field were wrong the same way, and the execution reader refused the
column of a query returning such a `nullif` (`EXECUTION_METADATA`): its
compiled column is a `DATETIME(6)` and a `VARCHAR` arrived, or a `NULL`
column for `nullif(None, x)`. The text of the `NULLIF` is exact, so its
cast back keeps the value and gives the declared type; a `CAST` of the
`NULLIF` itself would round it as the functions did.

- Breaking: each MySQL statement with a `nullif` of `Timestamp` values
  has new SQL, and its column, or the column of a value computed from it
  such as its `min`, `max` or `coalesce`, is a `DATETIME(6)` where it was
  a `VARCHAR(26)`. The owner authorized this change of the public MySQL
  SQL as an item of its own.
- Fixed: `hour`, `minute`, `date_of`, `year`, `month`, `day` and
  `date_trunc` of a `Timestamp` `nullif`, and its comparison with a field,
  read its exact value, single-file and in a MySQL project; the column of a
  MySQL project query that returns such a `nullif` now arrives as a
  `DATETIME`, the metadata the execution reader accepts.
- Unchanged: PostgreSQL SQL; a MySQL project's refusal of a `nullif` of
  `Date` values (PIE-B1003 `scalar_call_signature_not_admitted`), whose
  single-file SQL the `Date` `nullif` repair of this release changes; a
  MySQL `nullif` of any other type, which MySQL already returns with the
  protocol type of its first argument.

A native MySQL 8.4.12 run of single-file SQL of a `Timestamp` `nullif` as
a row value, with a constant first, in `hour`, `minute`, `date_of`, `year`,
`month`, `day` and `date_trunc`, compared with a constant and with a field,
under WHERE, as a `min` and `max`, as a GROUP BY and an ORDER BY key, in
`coalesce` and nested, and of MySQL project SQL of a `Timestamp`
`nullif` as a row value, in `hour`, `minute`, `date_of`, `year`, `month`
and `day`, compared with a field, in `coalesce`, nested and with `None`
first, over values with fractional seconds at the end of a minute, an
hour, a day and a year, returns the values of the Pietto `nullif` in each
case, each such column a `DATETIME(6)`.

Compatibility: these outputs change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | single-file MySQL `nullif(a, b)` of `Timestamp` values | ``NULLIF(`a`, `b`)`` | ``CAST(CAST(NULLIF(`a`, `b`) AS CHAR) AS DATETIME(6))`` |
| SQL | MySQL project `nullif(a, b)` of `Timestamp` values | ``NULLIF(`s0`.`a`, `s0`.`b`)`` | ``CAST(CAST(NULLIF(`s0`.`a`, `s0`.`b`) AS CHAR) AS DATETIME(6))`` |
| MySQL column type | such a `nullif`, or a value computed from it such as its `min`, `max` or `coalesce` | `VARCHAR(26)` | `DATETIME(6)` |
| Values | `hour`, `minute`, `date_of`, `year`, `month`, `day` or `date_trunc` of a `Timestamp` `nullif`, or its comparison with a field, for a value with fractional seconds | computed from the value rounded to the second | computed from the value |
| Execution reader | the column of a MySQL project query that returns a `Timestamp` `nullif` | a `VARCHAR`, or `NULL` for `nullif(None, x)`, refused (`EXECUTION_METADATA`) | a `DATETIME`, accepted |
| Status | a MySQL project query with such a `nullif`, under a declared `resource_limits.sql_bytes` at least the length of its `0.2.2` SQL and below that of its new SQL | VERIFIED | BLOCKED PIE-B1007 `sql_byte_limit` |

No diagnostic code is added and no JSON shape changes.

### MySQL project `count` of a `Float` operation computes its argument

- Breaking: MySQL project SQL now writes the argument of each `count`
  of a `Float` operation in [E4B's cells](language.md#mysql-float-wider-cells)
  as `CASE WHEN TRUE THEN e END`, so the `count(-x)` of a nullable `Float`
  field that `0.2.2` emitted as ``COUNT((-`s0`.`x`))`` is now
  ``COUNT(CASE WHEN TRUE THEN (-`s0`.`x`) END)``. Its count is the same.
  The owner authorized this change of the public SQL as an item of its own
  (Phase82 M1-4, 2026-12-03).
- MySQL may count a row without computing an argument that it types
  non-nullable, as over the `DOUBLE NOT NULL` column of a `Float` field or
  one that a `Float | None` declaration describes, which the contract
  allows, where PostgreSQL computes the argument and fails the statement
  with SQLSTATE 22003 if it leaves binary64. MySQL types the `CASE`
  nullable and so computes the argument on every row it counts, whatever
  the column's nullability, and fails the same statements with error 1690
  (SQLSTATE 22003).
- MySQL project emission therefore opens the `count`s that `0.2.2`
  refused for that reason (PL.82) and their neighbours (owner, 2026-12-03):
  a `count` of any operation of E4B's cells, that is a `+`, `-` or `*` of a
  `DOUBLE` field and a `Float` literal or of two such fields, the `-` of
  such a field, or one level of nesting of these (`(x * 2.0) + 1.0`,
  `-(x * 2.0)`, `x * (w + 1.0)`), whether its value is nullable or not,
  ungrouped or beside GROUP BY keys that are fields (`n = count(x * 2.0)`,
  `n = count(-y)`, `group by g`, `n = count(x * w)`), alone or beside
  other such `count`s (`n = count(x * 2.0)`, `m = count(w + 1.0)`), and
  such a `count` under a WHERE that is one comparison, or its `not`, of a
  `Float` literal with an operation of a field and a literal or the `-` of
  a field (`where x * 2.0 > 1.0`, `n = count(x - w)`). Each `*` keeps E4's
  underflow guard inside the `CASE`, and the WHERE filters in its own CTE
  below the count. These programs were BLOCKED with PIE-B1003
  `float_literal_operands_required` (`unary_sign_requires_int_operand` at
  a sign) and now emit; PostgreSQL emitted them before and its SQL is
  unchanged. Under `bind_safe_literals` a literal inside the `count` stays
  inline, as on PostgreSQL, since an aggregate argument is a specialized
  position, so such a `count` with no WHERE emits the same SQL under both
  policies; a WHERE literal becomes a bind-safe `?`, which no E4B cell
  holds, so a `count` under a WHERE stays refused there.
- A native run of 49 such statements, 31 of them the neighbours, on
  PostgreSQL 18.6 and MySQL 8.4.12 over E4B's chain C table, created once
  with its nullable-declared `DOUBLE` columns `NOT NULL` and once nullable
  and holding NULLs, its non-null ones `NOT NULL` in both, on 16 seeds of
  finite, overflowing and underflowing arguments, inner and outer
  operations, and overflows on rows a WHERE keeps or drops, gave each
  database's result equal to a float8 oracle in all 784 cells, both
  failing with 22003 in the same 191; the same MySQL SQL without the
  `CASE` returned a count in 140 cells where PostgreSQL failed.
- Kept refused, with the blockers they have without this note: a `count`
  under any other WHERE, such as one over two fields (`where x + w > 0.0`)
  or a field (`where id > 1`), beside an aggregate other than such a
  `count` (`count()`, `max(y)`) or a `let`,
  ordered, under HAVING, of a `let` name, a `count_distinct` and a
  composition. R2 `save_recoverable` and `recover` refuse the new forms
  with PIE-R1004 (`detail` `PUBLIC_R2_UNQUALIFIED_FORM`), as every E4B
  form.

Compatibility: these outputs of `emit-sql --project` with a MySQL target
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | `count(-x)` of a nullable `Float` field in E4B's cell | `COUNT((-x))` | `COUNT(CASE WHEN TRUE THEN (-x) END)` |
| Status | a `count` above of a `+`, `-` or `*`, of a nesting or of a non-null value, or under such a WHERE | BLOCKED PIE-B1003 `float_literal_operands_required` (`unary_sign_requires_int_operand` at a sign) | VERIFIED, its argument under the `CASE` |
| Status | the `count(-x)` above, under a declared `resource_limits.sql_bytes` at least the length of its `0.2.2` SQL and below that of its new SQL | VERIFIED | BLOCKED PIE-B1003 `unary_sign_requires_int_operand`, one for each such `count` |
| JSON | the emission's `syntax` roles around such an argument | none | `aggregate_evaluate_open` (`CASE WHEN TRUE THEN `) and `aggregate_evaluate_close` (` END`) ([project JSON v2](spec/project-cli-json-v2.md)) |

No diagnostic code is added and no other JSON shape changes.

### A WHERE that fixes a key by a `Text` literal, a `Float` cast or `not (x != c)`, and a reader's own WHERE, leave a project's key

In an EXPLICIT_MODULES project, a query without a JOIN reads four more
forms of WHERE that fix a value:

- A grouped query also leaves out of its key a GROUP BY key that a
  top-level `and` conjunct of WHERE or HAVING fixes as `x == c` of a
  `Text` key `x` and a `Text` literal, such as `where name == "a"`: every
  target compares it by its bytes (`COLLATE "C"`, `utf8mb4_0900_bin`,
  `COLLATE BINARY`, and the DuckDB route's empty default collation, which
  its session reads back), so the rows it keeps hold one string, which
  any collation groups once.
- WHERE fixes an `Int` key `x` as `Float(x) == c` with `c` an `Int` or
  `Float` literal below 2**53 in magnitude, such as
  `where Float(grp) == 1.0`: each `Int` up to 2**53 is its own double and
  any larger one casts to 2**53 or beyond, so one `Int` at most casts to
  `c`.
- Each of these and `x == c` of an `Int` key may also be written
  `not (x != c)`, as `where not (grp != 1)`: both keep the same rows, for
  both are NULL where `x` is.
- A query without a JOIN, grouped or not, reads its own WHERE the same
  way: a field of its input that such a conjunct, or `x is None`, fixes
  leaves each key of the input that holds it, which keeps the rest of
  that key as a key. A unique key that may hold NULL, whose NULL rows may
  repeat, leaves out only a field fixed to a value, never one that
  `x is None` fixes, and a WHERE that leaves every field out of a key, as
  `where id == 2` over a source keyed by `id`, keeps at most one row,
  keyed by no column.

So these programs, which `0.2.2` accepted through the first two outputs
of `p` and an earlier step of this release refused (see "A grouped query
is keyed by its GROUP BY items"), check again: `m` below, also with
`where 1 == grp`, `where grp == -1`, `where k > 0 and grp == 2`,
`where not (grp != 1)`, `where Float(grp) == 2.0`, `let g = grp` with
`where g == 1`, `where name == "b"` over `p` grouped by `key` and
`name`, or `where amt is None` over `p` grouped by `key` and `amt`; and
`p` with `where name == "a"` or `where not (name != "a")` with
`group by key, name`, with `where Float(grp) == 1.0`, `-1.0`, `-0.0`,
`1.5` or `where Float(amt) == 5.0`, with `where not (grp != 1)`, or with
`having name == "a"`:

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    group by:
        key
        grp
    select:
        k = key
        j = key
        grp
        v = count()

query m:
    from p
    where grp == 1
    select:
        k
        j
        grp
        v

query result:
    from m
    let l = lhs
    inner join l on l.key == m.k and l.key == m.j
    group by m.k
    select:
        k = m.k
        c = count(l.id)
```

These forms also check the programs that `0.2.2` refused: the same
`result` as a LEFT JOIN, `result` reading `p` itself with FROM where `p`
fixes the key, a query over `lhs` that JOINs `m` or `p` on both names of
its key, and a JOIN onto a query whose own WHERE fixes every column of
its input's key, such as `from rhs where id == 2`, grouped or not, which
keeps at most one row. On MySQL a `Float` cast in the input of an
aggregate over a JOIN stays PIE-B1003, as before; the SQL of every query
that emitted before is unchanged. `Float(x) == c` from 2**53 on (two
`Int` values cast to 9007199254740992.0), `Float(x) >= c`,
`not (x == c)`, `not` of `and` or `or`, `x != c`, `x > c`,
`x == c or y == d`, `x is not None` and `f == c` of a `Float` key `f`,
as `0.0 == -0.0`, fix nothing: such a program that counts a
row twice stays PIE-S2333. HAVING still reads no cast and no `not`
(PIE-S2327).

The bound of `Float(x) == c` reads the value of `c`. Under the bind-safe
literal policy `c` is a slot, and `execute(values=...)` derives the fix
again from the bound value: from 2**53 in magnitude on, `x` is not fixed.
Where the executed query checks only because that fix proves that its
aggregate reads no row a JOIN repeats, as `result` above does with `m`'s
`where Float(grp) == 2.0`, binding such a value, as
`9007199254740992.0`, is PIE-R1004 `BINDING_INVALID` before any
connection (see [Execution](execution.md#values)). This refuses a
binding that `0.2.2` accepted: on PostgreSQL `0.2.2` compiled the
programs it accepted through the first two outputs of `p`, as `result`
above, and bound such a value, under which their count could read a row
twice; it refused the other programs. Every other binding binds as
before: such a value where no such proof reads the fix, as in a query
without an aggregate or the grouped query executed itself, and every
value below 2**53 in magnitude.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN whose `on` matches a key that one of these forms leaves, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l; match a unique key of m in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)``; `0.2.2` checked the programs it accepted, as above | none: the query checks |
| PIE-S2333 | a refused aggregate over a JOIN onto a query that one of these forms now keys, as a reader of `from rhs where id == 2`, where matching a unique key of the other input would still prove it | ``; match unique keys of lhs and r in `on`, use `any(...)` ...`` | ``; match a unique key of lhs in `on`, use `any(...)` ...`` |
| PIE-R1004 | `execute(values=...)` of a bind-safe query, accepted only through a key that `Float(x) == c` leaves as above, that binds `c` to 2**53 or more in magnitude | in a program `0.2.2` accepted, as `result` above, the value bound on PostgreSQL, and the count could read a row twice; in the others none: the query did not check (PIE-S2333) | `BINDING_INVALID`, before any connection |

No PIE code or detail is added.

### A `having` over a repeated GROUP BY key emits SQL

In an EXPLICIT_MODULES project, a grouped query whose `having` reads an
output that selects a GROUP BY key that another output selects too, such
as `k` or `j` in `p` below, now emits SQL on PostgreSQL, MySQL, SQLite
and DuckDB, and so does each query that reads it, unless a blocker of
the target refuses the query, as it does without the repeated key (the
table below). The `having` reads that key's one result whichever name
it uses, as a single file does (`HAVING "grp" = "key"`):

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    group by:
        key
        grp
    select:
        k = key
        j = key
        grp
        n = count()
    having grp == k
```

In `0.2.2` and earlier releases, on each target of their project mode
(SQLite's came in `0.2.2`), `check --project` passed such a project,
while `emit-sql --project` refused the query and each query that reads
it, and `compile_query` raised `CompileRejected` with the same
document. Other queries of the project were not affected. A query
that reads such a `p` over a JOIN and checks only through "A GROUP BY
key that WHERE or HAVING fixes leaves a grouped query's key", such as
`count(lhs.id)` over `inner join r on r.j == lhs.key` with
`where grp == 1` and `having k == 2` in `p`, was PIE-S2333 in `0.2.2`;
it now checks and emits SQL too. Executions of the new SQL on
PostgreSQL 18.6 and MySQL 8.4.12, in DuckDB and in SQLite return the
rows of the query's meaning.

| Output | Case | Before | After |
| --- | --- | --- | --- |
| `emit-sql --project`, `compile_query` on PostgreSQL, MySQL and SQLite | a grouped query whose `having` reads an output of a GROUP BY key that another output selects too, such as `having grp == k`, `having j == 1` or `having n > j` above, and each query that reads it | `INPUT_REJECTED` with `emission_selector` `Project planning roots are unavailable.` | `VERIFIED`, or the target's own blockers, such as MySQL's PIE-B1004 for a `sum` and SQLite's PIE-B1003 `sqlite_relation_shape_not_admitted` for a query that reads another query |
| `emit-sql --project`, `compile_query` on DuckDB | the same queries | the same | `VERIFIED` for a `having` that DuckDB admits, such as `having j == 1`; otherwise the target's own blockers, as without the repeated key, such as PIE-B1003 `duckdb_filter_not_admitted` for the comparison of two outputs in `having grp == k` and `duckdb_relation_shape_not_admitted` for a query that reads another query |

No PIE code or detail is added, `check` does not change, and SQL that
was emitted before does not change.

### Single-file MySQL `nullif` of `Date` values keeps its type

Incompatible change of the public MySQL SQL: single-file MySQL SQL now
writes a `nullif` of `Date` values as
``CAST(CAST(NULLIF(`a`, `b`) AS CHAR) AS DATE)``, where it wrote
``NULLIF(`a`, `b`)``, as it writes one of `Timestamp` values cast back to
a `DATETIME(6)`. MySQL types a `NULLIF` of two `DATE` values as a
`VARCHAR`, so the column of such a `nullif`, or of a value computed from
it such as its `max`, its `coalesce` or a GROUP BY or ORDER BY key of it,
was a `VARCHAR(10)`, and that of `nullif(None, d)` had MySQL's `NULL`
type, where `nullif(T, T)` is a `T`. In `year`, a comparison with a
field, `date_trunc("year", ...)`, `date_trunc("month", ...)` and
`add_months` of such a `nullif` MySQL read it as a number. It read a date
of the years 1 to 99, such as `0024-06-06`, as the number 240606 with a
two-digit year, so without a warning `year` gave 2024, the `date_trunc`s
and `add_months` gave dates of the year 2024, and `nullif(a, b) == a` was
false. It read a date of the years 100 to 999, such as `0999-12-31`, as
no date, so the `date_trunc`s and `add_months` were NULL, with warning
1292, and a CREATE TABLE AS of them failed. Its other values, such as its
`month`, its `day` and its comparison with a constant, were the same. The
text of the `NULLIF` is exact, so its cast back keeps the value and gives
the declared type.

- Breaking: each single-file MySQL statement with a `nullif` of `Date`
  values has new SQL, and its column, or the column of a value computed
  from it such as its `max` or `coalesce`, is a `DATE` where it was a
  `VARCHAR(10)`. The owner authorized this change of the public MySQL
  SQL as an item of its own.
- Fixed: `year`, `date_trunc`, `add_months` and a comparison with a field
  of a `Date` `nullif` read its exact value, also for a date of the years
  1 to 999.
- Unchanged: PostgreSQL SQL, and a MySQL project's refusal of a `nullif`
  of `Date` values (PIE-B1003 `scalar_call_signature_not_admitted`).

A native MySQL 8.4.12 run of single-file SQL of a `Date` `nullif` as a
row value, with a constant first and with `None` first, in `year`,
`month`, `day`, `date_trunc` by year, by month and by day and
`add_months`, compared with a constant and with a field, under WHERE, as
a `max`, as a GROUP BY and an ORDER BY key and in `coalesce`, over dates
from `0001-01-01` to `9999-12-31`, returns the values of the Pietto
`nullif` in each case, each such `Date` column a `DATE`; before, `year`,
the `date_trunc`s by year and by month, `add_months` and the comparisons
with a field were wrong for the dates of the years 1 to 99, and the
`date_trunc`s and `add_months` were NULL for those of the years 100 to
999.

Compatibility: these outputs of single-file `emit-sql --dialect mysql`
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | `nullif(a, b)` of `Date` values | ``NULLIF(`a`, `b`)`` | ``CAST(CAST(NULLIF(`a`, `b`) AS CHAR) AS DATE)`` |
| MySQL column type | such a `nullif`, or a value computed from it such as its `max` or `coalesce` | `VARCHAR(10)`, or `NULL` for `nullif(None, d)` | `DATE` |
| Values | `year`, `date_trunc` by year or month, `add_months` or a comparison with a field, of a `Date` `nullif` of a date of the years 1 to 99 | those of the date read with a two-digit year, such as 2024 for `year` of `0024-06-06` and false for `nullif(a, b) == a` | those of the date |
| Values | `date_trunc` by year or month, or `add_months`, of a `Date` `nullif` of a date of the years 100 to 999 | NULL, with warning 1292 | those of the date |

No diagnostic code is added and no JSON shape changes.

### Single-file MySQL `year` is a signed integer

Incompatible change of the public MySQL SQL: single-file MySQL SQL now
writes `year(x)` as ``CAST(YEAR(`x`) AS SIGNED)``, where it wrote
``YEAR(`x`)``, the spelling MySQL project SQL already has. MySQL types
`YEAR(x)` as its `YEAR` type, an unsigned year from 1901 to 2155, where
`year` gives an `Int`: the column of `year(x)`, or of its `max` or `min`,
a conditional of it or a GROUP BY or ORDER BY key of it, was such a
`YEAR` column, or an unsigned integer, and a CREATE TABLE AS of it failed
(error 1264) for a year outside 1901 to 2155, such as 1000 or 9999.
Arithmetic on it was unsigned, so `year(day) + 1` was an `INT UNSIGNED`
column and `year(day) - 3000` failed (error 1690, `BIGINT UNSIGNED value
is out of range`) where Pietto's value is negative. Each such column is
now a signed `BIGINT`, the type of an `Int` field, and
`year(day) - 3000` returns its value; the other values are the same.

- Breaking: each single-file MySQL statement that calls `year` has new
  SQL, and the column of `year(x)`, or of a value computed from it such
  as its `max`, `min`, a conditional of it, its `coalesce` or
  `year(x) + 1`, is a `BIGINT` where it was a `YEAR` or an unsigned
  integer, or, for its `coalesce` with an `Int`, a signed integer that a
  CREATE TABLE AS made an `INT`. The owner authorized this change of the
  public MySQL SQL as an item of its own.
- Fixed: a CREATE TABLE AS of a `year` outside 1901 to 2155 keeps the
  year, and arithmetic on `year` that gives a negative value, such as
  `year(day) - 3000`, returns it where MySQL refused it.
- Unchanged: PostgreSQL SQL; MySQL project SQL, which already writes
  `CAST(YEAR(x) AS SIGNED)`; and single-file MySQL `month`, `day`,
  `hour`, `minute` and `sign`, which MySQL returns as signed integers.

A native MySQL 8.4.12 run of single-file SQL of `year` of a `Timestamp`
and a `Date` field, of nullable fields, of a constant and a `--set`
value, of a `Timestamp` and a `Date` `nullif`, in `+ 1` and `- 3000`,
under WHERE, as a GROUP BY and an ORDER BY key, as a `max` and a `min`,
in `coalesce` and in a conditional, over years from 999 to 9999, returns
the values of the Pietto `year` in each case, each such column a signed
`BIGINT` that a CREATE TABLE AS keeps; before, 11 of these 14 statements
had a `YEAR` or unsigned column, 7 of them failed in a CREATE TABLE AS
(error 1264), and `year(day) - 3000` failed (error 1690).

Compatibility: these outputs of single-file `emit-sql --dialect mysql`
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | `year(x)` | ``YEAR(`x`)`` | ``CAST(YEAR(`x`) AS SIGNED)`` |
| MySQL column type | `year(x)`, or a value computed from it such as its `max`, `min`, a conditional of it, its `coalesce` or `year(x) + 1` | `YEAR`, or an unsigned integer; for its `coalesce` with an `Int`, a signed integer that a CREATE TABLE AS makes an `INT` | `BIGINT` |
| CREATE TABLE AS | such a column holding a year outside 1901 to 2155 | error 1264 | the year |
| Values | arithmetic on `year(x)` that gives a negative value, such as `year(day) - 3000` | error 1690 | the value |

No diagnostic code is added and no JSON shape changes.

### A `Float` `==` an `Int` or `Decimal` key no longer matches the key

This is a correctness repair: as the
[compatibility policy](spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs)
asks, the release notes list it at the top (PL.134 (1)).

An `on` equality now matches a unique key only where its comparison keeps
the key side's distinctions: its two fields have the same type, one is an
`Int` and the other a `Decimal`, which PostgreSQL and MySQL compare
exactly, or one is a `Date` and the other a `Timestamp`, where a date
compares as its midnight. They compare a `Float` with an `Int` or a
`Decimal` in binary64, where from 2**53 on one `Float` equals two keys:
`9007199254740992.0` equals both `9007199254740992` and
`9007199254740993`. `0.2.2` read such an equality as a match of the key, so
a single file checked and emitted an aggregate over the `Float` side that
could read a row twice. With customers 2**53 and 2**53 + 1 in region `r`
and one order of `customer_ref` 2**53 and `amount` 10, the SQL that `0.2.2`
emits for `total_by_region` below returns `r | 2 | 20` on PostgreSQL 18.6,
where the answer is `r | 1 | 10`; the SQL it emits for the same program
over `mysql.table` sources returns the same on MySQL 8.4.12 over a
`customers` table with no index on `id`, and `r 1 10` where MySQL looks
`id` up in a PRIMARY KEY. An `Any` field may hold such a `Float`, so it
matches no key either, also against another `Any` field. Now each aggregate
is PIE-S2381, the refusal of an aggregate whose JOIN matches no key, and
`emit-sql` writes no SQL:

```pietto
shape Customer:
    id: Int
    region: Text
    customer_key = unique(id)

shape Order:
    id: Int
    customer_ref: Float
    amount: Int
    order_key = unique(id)

source customers: Customer = postgres.table("customers")

source orders: Order = postgres.table("orders")

query total_by_region:
    from orders
    inner join customers on orders.customer_ref == customers.id
    group by customers.region
    select:
        region = customers.region
        n = count(orders.id)
        total = sum(orders.amount)
```

- Breaking: a program whose aggregate was proved only by an `on` equality
  of a `Float` and an `Int` or `Decimal` key, either way round, or with an
  `Any` field on either side, also in the body of a relationship
  that the `on` or WHERE calls, and also where a LEFT JOIN's `on` matches
  the key of an earlier input, is refused. In a single file it is
  PIE-S2381 at `check` and `emit-sql`; it checked before and emitted SQL
  for PostgreSQL and MySQL, while the `emit-sql` of a `sqlite.table` file
  was PIE-B1000, as SQLite single-file SQL has no JOIN. In a project it is
  PIE-S2333 at `check --project`, which checked before;
  `explain --project`, whose relation column document was `ok` with exit
  0, fails with exit 1; and the `emit-sql --project` document, BLOCKED
  with exit 1 before and after, carries the PIE-S2333 diagnostic and no
  blocker in place of its blockers (PIE-B1003
  `comparison_type_pair_not_admitted` on PostgreSQL and MySQL). In a
  project this covers each key that a JOIN matches, a source's, a grouped
  or filtered query's, the key of a query that keeps at most one row, such
  as one ending in `limit 1`, and an earlier input's key that a LEFT JOIN's
  `on` matches.
- Unchanged: an equality of two fields of one type but `Any` (an alias as
  the type it names), of an `Int` and a `Decimal`, or of a
  `Date` and a `Timestamp` matches the key as before, and the SQL of every
  program that still checks is the same. No project SQL changes: project
  emission of a comparison of two types was BLOCKED before, and for a
  program that still checks it stays PIE-B1003
  `comparison_type_pair_not_admitted`. No example, golden fixture,
  documentation example or test program outside this repair's own
  regression rows changes outcome.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2381 | single-file `check` or `emit-sql` of an aggregate over a JOIN whose `on` matches a unique key only by a `Float` `==` an `Int` or `Decimal` key, or one with an `Any` field on either side, as `total_by_region` above | none: the query checks and emits for PostgreSQL and MySQL | ``An aggregate may read rows repeated by JOIN customers; match a unique key of customers in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first; two-level route: ...`` |
| PIE-S2333 | `check --project` of the same aggregate, of one over a JOIN onto a query that keeps at most one row matched only so, or of one over a LEFT JOIN whose `on` matches an earlier input's key only so | none: the query checks | ``Project relation semantic completion is unavailable: total_by_region (an aggregate may read rows repeated by JOIN customers; match a unique key of customers in `on`, ...)`` |
| PIE-S2333 | `explain --project` of such a project | none: `ok`, exit 0 | the same diagnostic, `ok` false, exit 1 |
| PIE-S2333 | `emit-sql --project` of such a query | BLOCKED with PIE-B1003 blockers and no diagnostic, exit 1 | BLOCKED with the same diagnostic and no blocker, exit 1 |

No PIE code or detail is added.

### The Python API contracts leave alpha

From `0.2.3`, three contracts that were alpha are frozen within `0.2.x`
and change only as the compatibility policy allows:

- [`pietto.compiler`](spec/python-compile-api-v1.md#status): its names
  `SqlEmission`, `compile_sql` and `compile_all_sql`, their signatures,
  `SqlEmission`'s fields `status` and `document`, its documents, equal to
  the project CLI JSON v2 emission documents, and its two exceptions,
  `TypeError` and `UnicodeEncodeError`. An executable batch,
  `compile_queries(...)`, is not part of it and may come later as a
  compatible addition.
- [`pietto.project-relation-columns.v1`](spec/project-relation-columns-v1.md),
  with nothing narrowed: its fields, the type kinds `type_alias` and
  `unknown` and the `module` field of an `enum` or `shape` type. A new
  member comes only in a parallel new version that a caller chooses.
- In [`pietto.execution`](execution.md): `compile_query`, `execute`,
  `load_bundle`, `export_bundle`, `CompiledQuery`, `QueryBundle`,
  `ResultBatch`, `ResultHandle`, `Outcome`, `Failure`, `ExecutionError`,
  `CompileRejected`, `RequestRejected`, `AttemptFailed`, `HandleMisuse`,
  `UnclosedHandleWarning`, `PostgresAccess`, `MySQLAccess`,
  `PostgresDeploymentPremise`, `MySQLDeploymentPremise` and
  `ExecutionLimits`, with the error classes and `PIE-R` codes; the
  [`detail` words](execution.md#errors) may still change. The width
  refusal, `PIE-R1004` `LIMIT`, covers only the PostgreSQL and MySQL routes.

The rest of `pietto.execution` stays alpha, each group under the change
clause that [Execution](execution.md) states. `DuckDBArrowInput` and
`SQLiteFileInput` stay alpha with the `duckdb_arrow` and `sqlite_file`
routes: a `0.2.x` release may change their route limits, `detail` words
and session settings, add a qualified release or build, and add optional
request inputs, while the route names, existing request fields and types,
error classes, `PIE-R` codes, `ResultBatch` and the result contract stay.
Their emission is frozen as the other targets' is: the `duckdb` and
`sqlite` dialect values, the `duckdb.arrow` and `sqlite.table` sources,
the contract targets, the admitted forms, the compile refusals with their
details and order, and the SQL
([DuckDB Arrow route](spec/duckdb-arrow-route-v1.md#status),
[SQLite project mode](spec/sqlite-project-v1.md#status)).
The saved-result, relay, job and R2 names stay alpha: a `0.2.x` release may
change the workspace and record format versions, limits, `detail` words and
the defaults of `budget_bytes`, `busy_seconds` and `sink_busy_seconds`,
while the existing names, the signatures apart from those defaults, error
classes, `PIE-R` codes, the meaning of R2 records and R2's statement time
stay: one UTC time per generation, read once by `save_recoverable` before
the first page and bound by every page of that attempt and of each later
`recover`.

A [bundle](execution.md#query-bundles) from other code is still refused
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

### The compatibility policy

The [compatibility policy](spec/compatibility-policy-v1.md) is a new
public contract, which holds from `0.2.3`, the freeze release. It states
what a later `0.2.x` release may change and what stays:

- An input may gain optional keys; an output gains a member only in a
  parallel schema version that a caller chooses.
- Diagnostic codes, severities, locations and the locked orders stay, and
  a code is never reused; the texts of diagnostics may change.
- The CLI's subcommands, options, option values, defaults, positional
  arguments, mutual exclusions, exit codes and `pietto X.Y.Z` form of
  `--version` stay; its help descriptions may change. A documented
  abbreviation such as `--fo` or `--proj`, and every abbreviation unique
  in `0.2.3`, keeps selecting its option: a new option never makes one
  ambiguous.
- The same source, target, option values and inputs give the same SQL
  bytes, except for a correctness or fail-open repair, listed at the top of
  its release notes and authorized item by item where it changes public
  SQL, and a security repair, also listed at the top of its release notes,
  where an embargo may delay the listing until disclosure. The default
  compile keeps the authored forms and orders that the page and the
  language reference state, such as `not in` never an ANTI JOIN, a
  correlated read never decorrelated, a condition never moved to WHERE
  and the authored JOIN order.
- The page names the public Python names and module boundary, the classes
  of the schema identifiers, the binding of bundles and saved jobs to the
  installed code, the accepted target releases, which are only added to,
  how an extra's pin may move, the alpha surfaces, the breaking releases,
  and the Rust stage's parity reference, which binds that stage only and
  promises no compatibility across versions before `1.0`.

No output changes.

### The header rule leaves the grammar

The grammar no longer has the retired header lines or their seven words.
`pietto`, `mode`, `dialect`, `encoding`, `loose`, `checked` and `strict`
are ordinary names now, so a type, enum or enum member, shape, source,
query, constant or `def` may take one of them, and so may a reference to
a type or relation, as in `type mode = Int`, `mode: Int = 1` or
`from mode`, which the grammar refused before. Fields, `let` names and
`def` parameters already could.

A header line at the start of a file is still refused with PIE-P1000 in
every command, check mode, project and dependency package, with the same
message and suggestion as before, and `pietto migrate` still deletes each
header line that has no effect and refuses `mode loose` or `mode strict`
with PIE-P1011, writing the same bytes.

A line that only looks like a header line is still PIE-P1000, and at the
start of a file its message now names its first word, as any other line's
that starts no declaration: `mode fast`, `mode` alone, `pietto x`,
`pietto 1 2`, `dialect mode`, `encoding strict`, `dialect None`,
`dialect null` and `encoding True` each get ``Unexpected 'mode'; expected
a declaration, end of file or end of line.`` with its own first word,
instead of an error at the value; `dialect = 1` also gets ``A top-level
constant names its type: `name: Type = literal`.``; and `Mode`, `Dialect`
and `PIETTO` no longer get ``Keywords are lowercase: write `mode`.`` Header
lines out of order, repeated, indented or after a declaration keep their
messages.

Without the header rule at its start, the grammar recovers differently
from a syntax error before the first declaration. Where the first line
that is not blank or a comment starts no declaration, a later line or
declaration with an error may now get its own PIE-P1000 where the rest of
the file was skipped before: three lines `foo` get three errors where they
got two, and a blank line, `foo`, a valid `shape` and then `baz` get two
where they got one. In a file without lines that look like header lines,
every error reported before is still reported. Those lines take part like
any other line: `mode fast` then `pietto x` gets one error where it got
two, as `foo bar` then `qux x` always did, and `mode` then
`dialect postgres` gets two where it got one, the second ``Unexpected
'dialect'``.

`pietto lsp` completion now offers these words from the open buffer as
identifiers, like any other name. `pietto.ast_nodes.Header` and the
`header` field of `Script`, internal names, are gone.

### `fmt` normalizes the spaces inside a line

`pietto fmt` now writes no space before `,`, `)` and `:`, after `(`,
around `.` and the `=` of a named type argument, or after a unary `+` or
`-` or the `@` of an annotation; one space after `,` and `:` before
another token on the line other than `)`; one space on each side of
`==`, `!=`, `<=`, `>=`, `<`, `>`, any other `=`, `->`, `|`, `*`, `/`,
`%` and a binary `+` or `-`; and one space for any other gap that holds
spaces or tabs.

A named type argument is written as a keyword argument is in Python:
`Decimal(9, scale=2)` stays as it is, and `Text(max = 255)` becomes
`Text(max=255)`. The gap between two `-` signs, or between a unary sign
and the sign after it, becomes one space if it holds spaces or tabs and
stays empty if it holds none, so `a - -b`, `+ +x` and `- +x` stay as
they are and never become `a --b`, `++x` or `-+x`, and `a--b`, which
becomes `a --b`, keeps its PIE-P1009 warning.

A blank line written under the comment lines that open a file, such as a
license, now stays, one at most, instead of that comment joining the
first declaration.

The formatting edit of `pietto lsp` (alpha) changes the same way, since it
gives the bytes that `pietto fmt` prints.

- Breaking: `pietto fmt --check` and `pietto fmt --check --project` may
  report a file that the last release accepted as formatted, such as one with
  `def f(x:Int)`, `a+b` or `Text(max = 255)`. Run `pietto fmt --write` (or
  `pietto fmt --write --project ROOT`) once after upgrading.
- Unchanged: the program stays the same, so `check` reports the same
  diagnostics apart from their positions and `emit-sql` writes the same
  SQL.

### What freezes in diagnostics and `pietto lsp`

From this release, each diagnostic code, its severity in each check mode
and context and the rule that places its location are frozen, and so are
the orders of several diagnostics that the [diagnostics
reference](spec/diagnostics.md#order-of-diagnostics) lists; it also names
the orders that are not promised, such as that of different relations'
errors in a project check. Message and hint texts and suggestions may change
in any `0.2.x` release, and a code is never reused for another meaning, so
the retired PIE-S2316 and PIE-S2322 are not reused either. The PIE-R codes
of `pietto.execution` freeze with its error classes: `RequestRejected`,
which also carries the PIE-R2xxx refusals of the checks that `execute()`
runs itself, `AttemptFailed` and `HandleMisuse`; the PIE-R1004 refusal of a
result wider than one batch (`LIMIT`) stays on the PostgreSQL and MySQL
routes only.

The protocol of `pietto lsp` is frozen: the command, the JSON-RPC framing,
the lifecycle, initialization and project roots, full-document
synchronization, UTF-16 positions, documents and their freshness, how
compiler diagnostics are published, and its resource and trust boundaries
([stability](spec/lsp-diagnostics-v1.md#stability)). Its editor features
stay alpha: hover, go-to-definition, document and workspace symbols, links
on import paths, completion and formatting of the open buffer, with partial
project analysis and the five editor-only messages. A `0.2.x` release may
change the capabilities that `initialize` advertises for them, what
completion offers, the text of a hover, the details of a symbol, which
diagnostics partial analysis publishes and the text of an editor-only
message; formatting always gives what `pietto fmt` prints.

`pietto.cli.main(argv: Sequence[str] | None = None) -> int`, which runs the
`pietto` command and which the VS Code extension calls to start the server,
is a documented entry point. The extension's language sync script gets a
tool contract that holds only within `0.2.x`: it names the lexer, parser,
indentation and `parse_source` names and the files that the script reads,
and `0.3.0` retires it
([editor support](editor-lsp.md#the-pietto-extension-for-vs-code)).

- This change is to documentation only: it changes no output, diagnostic
  or message of `pietto lsp`, and no code is added or removed.

### `round` of a name that is no field reports that name's error alone

`round` of a value whose type is unknown because it reads a name that is
no field, directly or in an aggregate, or because it is a `let` name whose
binding has an error of its own, outside an aggregate's argument, now
reports that error alone, in single files, projects of schema version 1
and 2 and `pietto lsp`, without the bare PIE-S2104 `Invalid arguments for
function round` at the call. For example, `select cut = round(nosuch, 2)`
over a row without `nosuch` reported PIE-S2104 `Invalid arguments for
function round` at `round`, then PIE-S2102 `Unknown field: nosuch` at
`nosuch`; it now reports the PIE-S2102 alone.

- Unchanged: a value of unknown type without an error of its own, such as
  a field of a source without a shape, `None` or a `let` bound to `None`,
  keeps `Invalid arguments for function round`, which is the only refusal
  there. So does a value with another error of its own, such as
  `round(lower(1), 2)`; a `let` with an error in an aggregate's argument,
  such as `sum(round(bad, 2))`, also with a `window`; and, in a schema
  version 2 project, an aggregate of a `let` with an error, such as
  `round(sum(bad), 2)`, or a `scalar` read of no column, such as
  `round(scalar t.nosuch, 2)`. No program that checked before is refused
  now, and the other diagnostics keep their text and order.

Changed diagnostics (programs refused before):

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2104 | `round(nosuch, 2)`, `round(nosuch)`, `round(nosuch + 1, 2)` or `round(values.nosuch, 2)`, also in `where` | the bare PIE-S2104 at the call beside PIE-S2102 | PIE-S2102 alone |
| PIE-S2104 | `round(sum(nosuch), 2)` or `round(avg(nosuch))`, with or without GROUP BY | the bare PIE-S2104 at the call beside PIE-S2102 | PIE-S2102 alone |
| PIE-S2104 | `round(bad, 2)` after `let bad = nosuch + 1`, outside an aggregate's argument | the bare PIE-S2104 at the call beside the `let`'s error | the `let`'s error alone |

No diagnostic code is added and no JSON shape changes.

### `pietto.interop` and the result format are frozen

From `0.2.3` the contract of `pietto.interop` is frozen within `0.2.x`: its
six functions and what each returns, what each admits, the order of its
errors and its five `interop-*` extras with their pins
([Python interoperability](interop.md)). A pin moves only after the cells
that it covers are requalified, with the move in the release notes' upgrade
section, and a function added later may raise a `ValueError` for a value
after the order that the six keep. The guide and the module are no longer
marked alpha. The Arrow result format of `pietto.execution` is frozen the
same way, a collected field's `list<item: struct<...> not null>` included
([Results](execution.md#results)).

These stay unsupported, each now stated where its form is documented, with
the code or detail that refuses it:

- a field nested beyond one level, in each `pietto.interop` function that
  reads it (a `ValueError` whose fix is `leave it out of the query`); no
  Pietto query makes one, since collecting a collected field is PIE-S2803;
- a collection on MySQL (PIE-B1003 `collect_not_admitted_on_target` and
  `unnest_not_admitted_on_target`), on DuckDB and SQLite (PIE-B1003
  `duckdb_relation_shape_not_admitted` with `duckdb_projection_not_admitted`,
  and `sqlite_relation_shape_not_admitted`), on `postgres_adbc` (PIE-R1003
  `COLLECTION_ROUTE`), in R2's `save_recoverable` and `recover` (PIE-R1004
  `PUBLIC_R2_COLLECTION`) and in `relay_live` (PIE-R1004 `COLLECTION_ENTRY`)
  ([Bounded Collect and Unnest](execution.md#bounded-collect-and-unnest));
- ROLLUP, CUBE and GROUPING SETS (PIE-P1000), a fan-out that Pietto would
  repair itself (PIE-S2381 in a single file, PIE-S2333 with its cause in a
  project) and a public aggregate state (an aggregate in another is
  PIE-S2311) ([Aggregates and grouping](language.md#aggregates-and-grouping));
- project `matches(...)`, `Decimal` division and `avg`, and `round` of a
  `Float` with digits, on each target with its code
  ([emission rules](project-package.md#emission-rules)).

The [`Float` law](language.md#float-values) now states its PostgreSQL
side as the `Int` law does: whether and when PostgreSQL fails a statement
over an out-of-range value that the plan may leave uncomputed depends on the
plan, and no wrong value is returned. The language reference also states
that Nullability v1 and the exact numeric rules freeze with `0.2.3`.

The project guide no longer says that `check --project` accepts every
`Decimal` division: a SELECT item that reads a `Decimal` quotient fails it
with the bare PIE-S2333.

No behavior, SQL, diagnostic or JSON output changes.

### The support matrix

A new page, the [support matrix](spec/support-matrix-v1.md), states for
each platform, interpreter, target and surface whether Pietto supports it:
qualified, compile-only, alpha, not verified or unsupported, with the
receipt that each claim rests on and the release that carries it. It lists
the accepted target releases, PostgreSQL 18.6, MySQL 8.4.12, DuckDB 2.0.1
and the SQLite 3.53.1 build, the pins and receipts of each execution route,
the TLS profiles of the PostgreSQL and MySQL routes, and each refused
form with its code or detail and the page that documents it. It is the
authority for support claims; the [capability page](capabilities.md)
stays a hand-kept snapshot, of which the `check`, refused and BLOCKED cells
that the matrix relies on hold as they stand at `0.2.3`. The page changes no
behaviour, code, detail or output.

### The notes before the freeze are archived

The notes of the releases `0.1.2` to `0.2.2` moved, unchanged and with
every heading and anchor, into the
[archive of the release notes](release-notes-archive.md); these notes
start with this release, and the documentation's links to an anchor of an
earlier release's notes point to the archive. No behaviour, code,
diagnostic or output changes.

### Known limitations of 0.2.3

- **MySQL beyond the cadence.** MySQL support trails PostgreSQL. A MySQL
  project `sum` of an `Int` outside the forms of the MySQL catch-up's
  families, and MySQL project `Float` arithmetic and signs outside E4's
  and E4B's cells, have no target: they are BLOCKED with the codes that
  the [support matrix](spec/support-matrix-v1.md#refusals) lists. A MySQL
  project `count` of an E4B operation stays refused under a WHERE other
  than one comparison, or its `not`, of a `Float` literal with an
  operation of a field and a literal or the `-` of a field; beside an
  aggregate other than such a `count`, or beside a `let`; ordered, under
  HAVING, of a `let` name, as a `count_distinct` or in a composition; and
  with a WHERE under `bind_safe_literals`. R2 `save_recoverable` and
  `recover` refuse every E4B form with PIE-R1004.
- **MySQL enum values.** On MySQL a key computed from enum values, such as
  `nullif(status, old_status)`, `coalesce(old_status, status)` or a
  conditional of them, sorts by label text, also in a window's
  `order by`, where an enum field sorts by its declaration order as on
  PostgreSQL; and a comparison of enum values with `<`, `<=`, `>` or `>=`
  compares label text on MySQL, where PostgreSQL compares declaration
  order. Both are to be designed after the freeze
  ([sources and relations](language.md#sources-and-relations)).
- **Key choices.** A grouped query keeps its other choices of keys while
  they number at most 16, a grouping keeps them while those of its groups
  and its input's keys number at most 64, and a JOIN pairs the keys of its
  inputs while the pairs number at most 64. Past these bounds a project
  keeps fewer keys, so an aggregate over a JOIN whose rows do not repeat
  may still be refused with PIE-S2333. See
  [fixed keys](#a-group-by-key-that-where-or-having-fixes-leaves-a-grouped-querys-key).
- **Platforms.** Execution routes, saved results, jobs and extras are
  claimed on Linux x86-64 only, each on the interpreters and builds that
  the [support matrix](spec/support-matrix-v1.md) names; Windows is
  compile-only, and macOS and Linux aarch64 are not verified.
- The [known limitations of 0.2.2](release-notes-archive.md#known-limitations-of-022)
  that the subsections above do not change still hold, MySQL's refused
  forms, the project diagnostic order and the scope of the
  [DuckDB local path](capabilities.md#duckdb-local-path) among them.
