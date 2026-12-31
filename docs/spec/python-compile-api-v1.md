# Pietto Python Compile API v1

## Status

This interface is frozen from the freeze release `0.2.3`. Within `0.2.x`
these change only as the compatibility policy allows: its names
`SqlEmission`, `compile_sql` and `compile_all_sql`, their signatures under
[Entry Points](#entry-points), `SqlEmission`'s two fields `status` and
`document`, the [Equality Law](#equality-law) and the two exceptions under
[Raised Exceptions](#raised-exceptions), `TypeError` and
`UnicodeEncodeError`. By the equality law each document is a
[project CLI JSON v2](project-cli-json-v2.md#emit-sql-result) emission
document, whose own contract is unchanged. `compile_request`, whose
document is about a [request](request-v1.md#the-result), `lineage` and
[`ProjectSession`](#incremental-parsing) are kept alpha. An executable batch,
`compile_queries(...)`, is not part of it; it may come later as a
compatible addition.

## Entry Points

```python
from pietto.compiler import (
    ProjectSession,
    SqlEmission,
    compile_all_sql,
    compile_request,
    compile_sql,
)

compile_sql(project, *, module, kind, name, dialect, emission_contract,
            literal_policy="preserve", rewrite_rules="v2",
            constants=None, index_advice=False, statistics=None) -> SqlEmission
compile_all_sql(project, *, dialect, emission_contract, module=None,
                kind=None, name=None, literal_policy="preserve",
                rewrite_rules="v2", constants=None) -> SqlEmission
compile_request(project, *, request, dialect, emission_contract,
                literal_policy="preserve", rewrite_rules="v2",
                constants=None) -> SqlEmission
```

`compile_request` (alpha) compiles a query over one model that a JSON document asks for, as
`emit-sql --request` does ([Request v1](request-v1.md#python)); the laws below hold for it with
`--request REQUEST` in place of the selectors.

`rewrite_rules` corresponds to the alpha option `--rewrite-rules`. It accepts
`"v2"` (the default since `0.2.9`), `"off"` or `"v1"`
([rewrite rules](../language.md#rewrite-rules)). `constants`, added after
`0.2.7`, maps the name of each top-level constant to change to the text that
`--set NAME=VALUE` gives it, such as `constants={"cutoff": "2024-02-29"}`
([Constants in projects](../language.md#constants-in-projects)).

The [offline index options](index-advice-v1.md) are alpha on `compile_sql`
only. `index_advice=True` adds `--index-advice`. A `statistics` string
adds `--statistics=JSON` with the given inline document. Neither default
adds an argument. Both options work with `ProjectSession` and are scoped
to one call. They do not change execution or batch compilation.

`SqlEmission` is a frozen value with two fields: `status`, one of
`VERIFIED`, `BLOCKED` and `INPUT_REJECTED`, and `document`, the complete JSON
document as `bytes`, final newline included.

## Equality Law

For arguments of the right Python types, `compile_sql` returns as `document`
exactly the stdout bytes that the CLI writes when it runs in the same process
with the argv of

```text
pietto emit-sql --project PROJECT --module MODULE --kind KIND --name NAME
  --dialect DIALECT --emission-contract CONTRACT --literal-policy POLICY
  --rewrite-rules RULES [--set NAME=VALUE ...] [--index-advice] [--statistics=JSON] --format json
```

and `compile_all_sql` those of the same command with `--all`, where only the
selectors that are not `None` are given: the same parsing and serialization,
on the same files with the same interpreter. A child process that runs the
command gives the same bytes when every argument can be a process argument
and its stdout accepts the output. An argument that contains NUL or a
surrogate that cannot be encoded can be no process argument; the call
returns the `INPUT_REJECTED` document that the in-process CLI prints for
it. `status` is the document's top-level `status`, and
the command's exit code is 0, 1 or 2 for `VERIFIED`, `BLOCKED` and
`INPUT_REJECTED`. `compile_sql` gives `pietto.sql-emission.v1`, or
`pietto.sql-emission.v2` for a VERIFIED query with header parameters, or
`pietto.check-emission.v1` for a VERIFIED
[data rule](../language.md#data-rules-of-a-project), whose `kind` is `"check"`, or
for `kind="check"` with the name of a table or query, the
[rules that it relies on](../language.md#the-rules-that-a-query-relies-on), and
`compile_all_sql` gives `pietto.sql-emission.batch.v1`. A document lists the
warnings of the tables and queries whose SQL it holds, not those of every
other one of the project
([emission documents](project-cli-json-v2.md#emit-sql-result)); `check
--project` lists them all.

Each value is passed as its string value (a `str` subclass included) in one
`--option=value` argument, so a value that looks like an option, such as
`-h`, `--` or `--all`, stays a value; the command reads such a value only in
that spelling. Usage messages are the text that the running interpreter's
`argparse` prints, as Pietto has read it from CPython's sources at the
micro versions 3.13.12 to 3.13.18 and 3.14.0 to 3.14.10 (`0.2.3` also
read 3.12.8 to 3.12.16): a later micro version prints the text of the newest one read in
its minor version, and CPython 3.15 or later that of 3.14.10. So their text
can differ between Python versions, as the command's does.

## Returned Outcomes

Every outcome that the command prints as a JSON document is returned, never
raised. This includes an out-of-domain dialect, kind, literal policy or rule
set and an empty project root (`usage`), project, configuration and contract
rejections, an absent or ambiguous selector (`emission_selector`), BLOCKED
documents, and a batch over 64 MiB (`batch_output_limit`).

## Raised Exceptions

- `TypeError` when `project` is not a `str` or `os.PathLike[str]` (a `bytes`
  path included). `index_advice` requires `bool`, `statistics` requires
  `str` or `None` and `constants` takes a mapping of strings or `None`.
  Other option values are strings. `compile_all_sql` also
  accepts `None` for `module`, `kind` and `name`, and the `request` of
  `compile_request` may be an `os.PathLike[str]` or `bytes`. A missing keyword argument
  is Python's own `TypeError`. Nothing is read first.
- `UnicodeEncodeError` when the document cannot be encoded. The command then
  prints `pietto: error: terminal output could not be encoded` on stderr and
  no document, with exit 2, so this case is outside the equality law.
- Any other exception is an internal error. It propagates unchanged and is
  never reported as a status.

## Offline warehouse targets

Pietto 0.2.10 accepts `snowflake`, `bigquery`, `trino` and `redshift`
for a named table or query, a batch and [model requests](request-v1.md).
The [warehouse document](warehouse-sql-v1.md#limits-and-artifacts) gives
SQL and column metadata. The ordinary CLI equality law applies. The
execution API refuses these dialects.

## Incremental parsing

The published 0.2.9 wheel reuses local syntax in schema 2 projects.
Pietto 0.2.10 adds the package, analysis and plan reuse described below.

`ProjectSession(project)` is an optional, in-memory project path. Pass the
same instance to `compile_sql`, `compile_all_sql` and `compile_request`
across edits. The [execution API](../execution.md) can share that session
when compiling a query or data checks with `compile_query` and
`compile_checks`. The ordinary path arguments and return types still
work as before.

```python
from pietto.compiler import ProjectSession, compile_all_sql, compile_sql

project = ProjectSession("examples/projects/postgres")
options = dict(dialect="postgres", emission_contract="contract.json")
before = compile_all_sql(project, **options)
# Edit a module, then compile against the current project.
after = compile_sql(project, module="main.pietto", kind="query",
                    name="order_totals", **options)
```

Each call resolves the path from the current directory and reopens the
configuration, selected sources, request file and contract it needs.
Schema-4 package trees go through manifest, asset and dependency pin checks
on each call. The extent of reuse depends on what changed.

* For an unchanged module, the pinned root, relative path and exact source
  text must match. It still spends its share of the project's parser budget.
  An edit, even to whitespace, requires a new parse of that module.
* For the whole analysis, the ordered selection, file identities, opened
  sources, package tree and compilation inputs must match. These include
  the generated request module, constant settings, target and available
  recursion budget. The session can reuse the same semantic identities,
  IR and verified plans for matching owners and literal policies.
* When two model requests alternate on an unchanged project, the session
  can keep both analyses. For example, a report can switch between
  `examples/models/request.json` and `examples/models/request_total.json`
  and reuse the first plan on return. The generated module selects the
  candidate. Each response uses the current request path, bytes and source
  locations, even when a change in JSON spacing leaves that module unchanged.
* For named schema-2 tables and queries, `compile_sql` can share upstream
  analysis between different selections and keep each verified plan after
  some edits in the selected module or its transitive imports. An edit in a
  module that imports a model or a constant, or that declares a constant, a
  `model`, a `relationship` or a `check`, always takes the full analysis.

  A private projection with no readers can change `select raw_id = id`
  to `select new_id = id` or `select id`. It can switch between direct
  source fields of the same built-in type and nullability. The input,
  binding and number of fields must stay the same and output names must
  stay unique. A trailing private projection can move across blank lines
  or change layout if other declarations keep their locations.

  A private table can also change `where qty > 1` to `where qty > 20`
  for an `Int` source field while other private projections read it.
  This requires the same ordered output names and field references. The
  compiler checks every downstream use. All readers must be unselected
  direct projections in the same module. A join, set operand, expression
  subquery, hidden check, export or path to the selected query requires
  a full check. Selecting any of those readers later picks up the new
  threshold.

  The compiler still checks the edited input and reports its current
  digest and byte count. It checks the full project again if you replace
  a file, change the size of a source record or edit a project whose last
  analysis reported diagnostics. A duplicate label or an unknown field in
  another module can still block the selected query. Selecting the edited
  query itself, compiling a batch or preparing execution requires the full
  current analysis.

The contract and rendering are evaluated again. The session keeps one
project analysis or up to two recent request analyses within limits on
their combined source bytes and syntax tree nodes. All retained plans
share one expression budget and the session holds at most eight of them.
It retains no emitted SQL or execution results and writes no cache files.
Discard it to release retained inputs, syntax and analysis. A concurrent
call can compile independently. Reuse must preserve the complete document
and status of a fresh call.

The [CLI session](project-cli-json-v2.md#project-emission-sessions)
uses the same in-memory reuse with fixed arguments. Both session interfaces
are alpha and may change within `0.2.x` with release notes.

## Resources And Scope

Each call reads `pietto.toml`, the sources and the emission contract afresh,
with the same pinned reads and identity checks as the command. A plain
path keeps no state between calls. The compiler writes no file, produces no
text format, and opens no database or network connection. The 64 MiB batch
limit bounds the returned bytes, not peak memory. This interface makes no
thread-safety claim.

With a plain path, each `compile_sql` call prepares the whole project.
One `compile_all_sql` call shares that preparation across all matching
owners. With a session, both calls can reuse prior work under the rules
above. Narrowing the batch selectors limits the owners emitted. Every
selected module still contributes to project checks.

## Related Entries

- `pietto.execution.compile_query` compiles one query into a `CompiledQuery`
  for [execution](../execution.md). It raises `RequestRejected` for invalid
  arguments (PIE-R1001/R1002) and for a VERIFIED query that cannot become an
  execution (PIE-R1004/R1005), and `CompileRejected` for the other statuses.
  `compile_sql` prepares no execution and returns those documents instead.
  From `0.2.5` a query of a package-root project (`schema_version = 4`)
  compiles as one of an explicit-module project, and `execute()` runs it;
  `export_bundle`, `save`, `save_recoverable`, `recover` and `relay_live`
  refuse it with PIE-R1004 `package_root_query_not_admitted` before any effect.
- A single file is compiled with the CLI, `pietto emit-sql FILE --dialect ...`.
- `pietto.compiler.lineage(path=None, *, project=None, module=None, uses=None,
  emission_contract=None)` returns the `bytes` of
  `pietto explain --lineage ... --format json` for one file or one project,
  `pietto.lineage.v1`; it is alpha and outside this frozen interface
  ([column lineage](lineage-v1.md)). It raises `TypeError` unless exactly one
  of `path` and `project` is given, for `module` or `emission_contract`
  without `project` and for an argument that is not a `str` (a path may be an
  `os.PathLike[str]`).
- `pietto.sql.emit_postgres_sql`, which took IR input and had no MySQL
  counterpart, was retired in `0.2.4`
  ([Python surface](compatibility-policy-v1.md#python-surface-and-module-boundary)).
