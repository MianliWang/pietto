# Pietto Compatibility Policy v1

## Status

This policy holds from the freeze release `0.2.3`, which first carries it;
no earlier release makes these promises. It states what a later `0.2.x`
release may change after that release and what stays, and from `0.2.4`, the
switch to the native build, it governs the releases after `0.2.4` in the same
way ([The releases after `0.2.4`](#the-releases-after-024)).
Its rules come from
the owner's answers that the [decision record](../decisions.md) keeps as
PL.99–PL.102, PL.105, PL.109, PL.117, PL.120, PL.127, PL.130, PL.134,
PL.143, PL.152 and PL.158, with the readings recorded beside them and the lead's rulings of
PL.131; [Before the first stable release](#before-the-first-stable-release)
comes from PL.150 and governs where another section of this policy, or a
freeze clause of a contract page that [Scope](#scope) names, differs.
The wording of the paragraph on texts and JSON bytes under
[Diagnostics](#diagnostics), of the refusal under
[Bundles and saved jobs](#bundles-and-saved-jobs) and of
[The reference](#the-reference) is the lead's, which PL.126 records, and
the incorporation under [Scope](#scope) is the lead's reading of PL.120 (6).

## Scope

From the freeze release `0.2.3`, these pages are Pietto's public contracts:

- [CLI JSON v1](cli-json-v1.md), [diagnostics](diagnostics.md),
  [project CLI JSON v2](project-cli-json-v2.md),
  [semantic metadata artifact v1](semantic-metadata-artifact-v1.md),
  [configuration](pietto-config-v1.md),
  [golden fixtures](golden-fixture-policy-v1.md), the
  [relation column view](project-relation-columns-v1.md), the
  [Python compile API](python-compile-api-v1.md),
  [`pietto lsp`](../editor-lsp.md), [`pietto.interop`](../interop.md),
  the [DuckDB Arrow route](duckdb-arrow-route-v1.md) and
  [SQLite project mode](sqlite-project-v1.md);
- [execution](../execution.md), [LSP diagnostics v1](lsp-diagnostics-v1.md),
  [LSP editor facts v1](lsp-editor-facts-v1.md),
  [the language](../language.md) and
  [projects and packages](../project-package.md);
- this policy and the [support matrix](support-matrix-v1.md).

The [query capability report v1](capability-report-v1.md) joins this scope
from `0.2.7`.

Every other page is a historical record and promises nothing beyond the
sentences that the [freeze ledger](../roadmap.md#phase82-freeze-ledger)
names. The contract pages incorporate, as they stand at the freeze release
`0.2.3`, the sections of such pages that they cite for a frozen surface:
the [Phase66 Slice13 contract](phase66-slice13-project-emit-sql-cli-explicit-contract-atomic-output-v1.md)'s
sections behind `pietto.sql-emission.v1`, the
[Phase58 Slice8](phase58-slice8-project-explain-json-v1.md) and
[Slice14](phase58-slice14-project-explain-cli-text-json-v1.md) sections
behind `pietto.project-explain.v1` until `0.2.5` retired that document, and the
[capability page](../capabilities.md)'s `check`, refused and BLOCKED cells
that the [support matrix](support-matrix-v1.md#refusals) relies on. Where
such a page or section and a contract page conflict, the contract page
governs.

## Compatible changes

From the freeze release `0.2.3`, a later `0.2.x` release may make these
changes:

- An input, such as a configuration, an emission contract or a request,
  may gain optional keys.
- An output gains no member in its existing version. A new top-level or
  nested member comes only in a parallel new schema version that a caller
  chooses.
- A reserved word or built-in name may be added only where no existing
  program fails.
- A documented refusal may be opened when every program that succeeded
  keeps its diagnostics, SQL, JSON and results.
- New public names may be added, such as subcommands, options that are off
  by default, API functions and keyword-only arguments with defaults, while
  existing names keep their behavior. A new option never makes an
  abbreviation ambiguous that [the CLI](#the-cli) keeps.
- A new function of `pietto.interop` may raise `ValueError` for a value,
  after the [shared order of exceptions](../interop.md#errors), which the
  existing functions keep.

## Diagnostics

From the freeze release `0.2.3`, diagnostic codes, their severities by
check mode and context, the rules that place their locations and the
locked orders of diagnostics freeze, and a code is never reused for
another meaning; the texts of diagnostics, a message, a hint and a
suggestion, may change. The
[diagnostics reference](diagnostics.md#order-of-diagnostics) states which
orders are locked and which are not promised.

**Texts and JSON bytes in the parity reference.** The reference of the Rust
stage (see [The reference](#the-reference)) compares every output byte for
byte: the texts of diagnostics, the bytes of CLI JSON v1 and project JSON v2
documents, including the member order and whitespace that those contracts do
not promise, and SQL. That strictness binds the reference, not users. A user
may rely on what each contract states: codes, severities, locations and the
locked orders of diagnostics; the structure of JSON documents and the
encoding that their contracts promise. The texts of
diagnostics may change between `0.2.x` releases, and a JSON reader should
compare structure, as the [golden fixture
policy](golden-fixture-policy-v1.md) does for JSON fixtures; the conformance
corpus is not a golden fixture, and that policy is unchanged. A later
`0.2.x` release that changes a diagnostic's text, or the order of
diagnostics where it is not promised, or the member order or insignificant
whitespace of a JSON document whose contract promises neither, after the
freeze release `0.2.3` stays compatible under this policy; the Rust stage
registers the difference as a repair of its reference. A promised encoding
stays: the final newline that a contract promises, CLI JSON v1's
`ensure_ascii=True` and the canonical JSON of the
[relation column view](project-relation-columns-v1.md). A change to a JSON
value or field other than a diagnostic's text, or to an array order other
than an order of diagnostics that is not promised, stays breaking, as the
[CLI JSON v1 contract](cli-json-v1.md) states.

## The CLI

From the freeze release `0.2.3`, the subcommands, option names, option
values, defaults, positional arguments and mutual exclusions of the CLI
freeze, and so do the [exit codes](cli-json-v1.md#exit-codes) `0`, `1` and
`2` and the `pietto X.Y.Z` form of `pietto --version`. The descriptions in
its help may change. An abbreviation of an option that
[CLI JSON v1](cli-json-v1.md#stream-and-encoding-contract) documents, such
as `--fo` or `--proj`, and every abbreviation that is unique in the freeze
release `0.2.3` keep selecting their option: a new option never makes one
ambiguous.

## SQL

From the freeze release `0.2.3`, the same source, target, option values and
inputs give the same SQL bytes in every later `0.2.x` release, except for
a [correctness or fail-open repair](#correctness-and-fail-open-repairs) and
a security repair.

The default compile keeps these authored forms and orders:
`not in` is never an ANTI JOIN and a correlated read is never decorrelated
([relation blocks and relation references](../language.md#relation-blocks-and-relation-references)),
a condition is never moved to WHERE by a rewrite
([named inputs](../language.md#named-inputs-and-reusable-relationship-predicates)),
and the authored JOIN order is kept
([the canonical JOIN region](phase62-relationship-join-keys-fd-grain-fanout-multifact-architecture-source-audit-route-lock-v1.md#canonical-join-region-nulling-and-ordering)).
It keeps as well every other authored form or order that
[the language reference](../language.md) states the emitted SQL keeps,
such as a `not in` never rewritten to a literal list or a COALESCE and a
correlated read never rewritten to a JOIN or deduplicated by key.
A target's specified lowering, such as the `EXISTS` of a `where any(...)`
after a LEFT JOIN, MySQL's two branches of a FULL JOIN
([single-file JOINs](../language.md#single-file-joins)) or the optimizer
switches that every MySQL query pins
([MySQL's optimizer switches](../language.md#mysqls-optimizer-switches)),
is not a rewrite.
A compile-time optimizer's
rewrite keeps the rows, their types and names and every refusal, and
[`--rewrite-rules off`](../language.md#rewrite-rules) gives the authored form.
Since `0.2.9` its rule set `v2` is the default on PostgreSQL
and MySQL, in single files, projects and `compile_query`: it
[computes only what the result needs](../language.md#computes-only-what-the-result-needs), and
on MySQL it
[reads a relation once beside its own total](../language.md#one-read-of-a-relation-beside-its-own-total).
So the SQL text of a statement may change with a release where one of these
rules applies. A part that no result needs may stay uncomputed also where it would
fail, and a declared key or a check may choose between two forms that are both
right, never change a result. Every other rewrite, such as those of `v1`, comes
only by name. Through `0.2.8` no rewrite was a default.

The [lookups of a SQLite file](../language.md#sqlite-tables-queries-and-relation-lets)
belong to no rule set, so [no option turns them off](../language.md#forms-that-hold-under-every-value).
A declared key may choose one of them too, and never changes a result. The short page of a
SQLite project [leaves out sort columns](sqlite-project-v1.md#sql) behind a key that the
query relies on anyway, and `sqlite_file` tests that key before the query runs.

## Correctness and fail-open repairs

From the freeze release `0.2.3`, a later `0.2.x` release may repair a
correctness or fail-open defect as an exception to this policy. It lists
each such repair at the top of its release notes, and each change of public
SQL or of a carrier is authorized item by item.

A security repair is also an exception, and its release lists it at the top
of its release notes as it lists a correctness or fail-open repair; an
embargo may delay the listing until the defect is disclosed (PL.134).

## Python surface and module boundary

From `0.2.4`, these Python names are public:

- `pietto.compiler`: `compile_sql`, `compile_all_sql` and `SqlEmission`
  (the [Python compile API](python-compile-api-v1.md)).
- `pietto.parser_api.parse_source(source)`, with the `.diagnostics` of its
  result.
- `pietto.sql`: `SqlArtifact`, `SqlArtifactKind` and `SqlResult`. No public
  function of `0.2.4`, `0.2.5`, `0.2.6`, `0.2.7`, `0.2.8`, `0.2.9` or `0.2.10`
  returns them.
- `pietto.interop`: `to_pandas`, `to_polars`, `to_numpy`, `to_scipy_csr`,
  `plot_line` and `plot_scatter`. The seventh function, `to_scipy_coo`,
  joins them from `0.2.7`
  ([Python interoperability](../interop.md)).
- `pietto.execution`, with its names in the groups that the
  [execution reference](../execution.md) states.
- `pietto.cli.main(argv)`, a documented entry point.

No other Python module or name is public. The Python implementation left
the package in `0.2.4`: the compiler, the CLI, `pietto lsp`, execution and
`pietto.interop`'s checks run in the extension module `pietto._native`,
whose names are internal, and `pietto.semantic`, `pietto.ir`,
`pietto.ast_nodes`, `pietto.generated`, `pietto.indentation` and the other
modules of that implementation no longer exist. An executable batch
`compile_queries(...)` is not part of the frozen surface; a later release
may add it as a compatible new name.

`0.2.4` retired, as breaking items of that release (PL.109 (7)), the names
that `0.2.3` made public on the path that built the input of
`emit_postgres_sql`: the `.ast` of `parse_source`'s result and the AST
objects behind it, `pietto.semantic.analyze`, `pietto.ir.build_ir`,
`ScriptIR` and the `.script`, `.model` and `.ir` that the path read, and
`pietto.sql.emit_postgres_sql` itself; `pietto.generated` and
`pietto.indentation`; and the limited tool contract of the VS Code
extension's sync script, which held through `0.2.3` only. A sync script
reads the vocabulary file instead ([alpha surfaces](#alpha-surfaces)); the
extension's own script is ported to it at the extension's next sync.

## Schema identifiers

From the freeze release `0.2.3`, these versioned `pietto.*` identifiers
have these classes:

| Class | Rule | Identifiers |
| --- | --- | --- |
| P, public | Frozen with its contract; it changes only as [compatible changes](#compatible-changes) allow. | `pietto.emission-contract.v1`, `pietto.sql-emission.v1`, `pietto.sql-emission.v2`, `pietto.sql-emission.batch.v1`, `pietto.project-relation-columns.v1`; `pietto.project-explain.v1` until `0.2.5`, which retired it (no command writes it) |
| B, bound | Bound to the installed code and never misread: an artifact is refused when its format version differs or, for bundles and saved jobs, when the code that made it differs, as [bundles and saved jobs](#bundles-and-saved-jobs) states with its restart condition; a record embedded in a bundle or saved job is checked through the bundle or job that carries it; its version number may change. | `pietto.binding-vector.v2`, `pietto.compiled-build.v2`, `pietto.compiled-execution.v3`, `pietto.compiled-execution.content.v1`, `pietto.compiled-result-contract.v1`, `pietto.compiled-result-contract.v2`, `pietto.compiled-semantic-code.v1`, `pietto.coordinate-atoms.v1`, `pietto.extraction-spec.v1`, `pietto.job-workspace.v1` to `pietto.job-workspace.v8`, `pietto.publication.v1`, `pietto.reference-sink.v1`, `pietto.result-chunk.v1`, `pietto.result-contract.v1`, `pietto.result-contract.v2`, `pietto.scalar-meaning.v1`, `pietto.sink-layout.v1`, `pietto.sink-retention.v1` |
| I, internal | Any `0.2.x` release may change it. `pietto.sql-emission-observation.v1` is a conformance aid, not a contract; `pietto.package-inspection.v1`, one too, retired in `0.2.5`. | `pietto.capability-inspection.v1`, `pietto.capability-profile.v1`, `pietto.extension-catalog.v1`, `pietto.extension-catalog-differential.v1`, `pietto.extension-catalog-inspection.v1`, `pietto.module-inspection.v1`, `pietto.package-inspection.v1`, `pietto.phase62-inspection.v1`, `pietto.phase63-query-block-ir-inspection.v1`, `pietto.phase64-flat-relational-ir-inspection.v1`, `pietto.phase65-sql-plan-observation.v1`, `pietto.project-ir-inspection.v1`, `pietto.sql-emission-observation.v1`, `pietto.target-conformance-receipt.v1` to `pietto.target-conformance-receipt.v3`, `pietto.validation-resource-pressure.v1` |

An identifier that only the repository's tests, scripts or CI name gets no
class.

## Bundles and saved jobs

From the freeze release `0.2.3`, query bundles and saved jobs are bound to
the exact installed code. One made by other code is refused rather than
misread: a bundle with `PIE-R1005`, a saved job with `PIE-R1009` by every
call but `inspect_job`, which reads only its recorded metadata; today the
saved job's refusal carries the `detail` `job_code_mismatch`, which may
change as a `detail` may. This holds provided every process that imported
Pietto restarts after the installed code changes
([repeated calls and invalidation](../execution.md#repeated-calls-and-invalidation)):
a process that keeps running can label what it builds afterwards with the
new identity. There is no migration and no upgrade-impact tool, and no
promise that a version's bundle or job loads on every supported
installation of that version. How the code's identity is computed is an
implementation detail; [query bundles](../execution.md#query-bundles)
states the whole rule.

## Target releases and pins

Each SQL family has one accepted target release. The freeze release
`0.2.3` accepted PostgreSQL 18.6, MySQL 8.4.12, DuckDB 2.0.1 and SQLite
3.53.1; the [emission contract
values](../project-package.md#emission-contract-values) state today's. A
later release may replace one by a newer release of the same series.
Before a server's release is accepted, these have run on it and passed:
the [explicit target
conformance](../development.md#explicit-target-conformance), and for
each execution route of its family the execution probes, those of TLS
among them, the live row cases and the joint acceptance ([native
validation](../development.md#native-validation)). The [table of server
faults](../development.md#faults-of-the-servers) then says for each fault
whether that release has it, and a repair that it no longer needs is
deleted. Another receipt of
the [support matrix](support-matrix-v1.md#receipts) names the release
that it ran on until it runs again. An emission contract that names the
old release is then BLOCKED with `PIE-B1003` `target_release_mismatch`,
whose hint names the accepted one, and an execution route refuses a
server of the old release. The release notes state the move, what a
contract's author changes, and each difference in the SQL.

Within `0.2.x` an existing extra's exact pin may move once the cells of the
[support matrix](support-matrix-v1.md) that it covers are requalified; the
release notes' upgrade section lists the move, and no API or output
changes. The `duckdb` pin moves only with DuckDB's accepted release, as above.

## Alpha surfaces

From the freeze release `0.2.3`, every public surface freezes unless its
page names it kept alpha. A surface kept alpha carries its change clause on
its own page: [editor support](../editor-lsp.md), partial project analysis
in [LSP diagnostics v1](lsp-diagnostics-v1.md#stability) with the
[editor-only messages](diagnostics.md#editor-only-messages),
[LSP editor facts v1](lsp-editor-facts-v1.md#stability) with its
[contract help](lsp-editor-facts-v1.md#contract-help), the
[DuckDB Arrow route](duckdb-arrow-route-v1.md#status),
[SQLite project mode](sqlite-project-v1.md#status), the
[execution reference](../execution.md),
[`pietto fetch`](../project-package.md#fetching-dependencies) with the package
stream format and the manifest's `source` key,
[`pietto package`](../project-package.md#re-pinning-edited-packages), the
[dbt export](dbt-export-v1.md#status), [Cube export](cube-export-v1.md#status), the
[`pietto contract` commands and their documents](contract-snapshot-v1.md#status), the
[`pietto import` commands and their documents](../import.md), the
[vocabulary file](../editor-lsp.md#the-vocabulary-file-alpha), the
[rewrite rules option](../language.md#rewrite-rules),
[index advice and offline statistics](index-advice-v1.md#status) with
their `compile_sql` keywords, or
[column lineage](lineage-v1.md#status) with `pietto.compiler.lineage`,
[`model` blocks](../language.md#models-paths-and-measures), the
[semantic catalog](semantic-catalog-v1.md#status) of `pietto describe`, or
[requests](request-v1.md#status) with `pietto.compiler.compile_request`, or
[incremental compilation](python-compile-api-v1.md#incremental-parsing) with
`pietto.compiler.ProjectSession` and
[`emit-sql --project --session`](project-cli-json-v2.md#project-emission-sessions). A change outside its
clause is breaking.

## Breaking changes and versions

From the freeze release `0.2.3`, a later `0.2.x` release makes only the
changes that this policy allows; any other change is breaking. `0.2.4`,
the switch to the Rust implementation, carries only that switch and the
breaking items it needs (PL.152 (1)), such as the retirements under
[Python surface and module boundary](#python-surface-and-module-boundary),
which its release notes list at the top; every other breaking item waits
for the next breaking release
([The releases after `0.2.4`](#the-releases-after-024), PL.158 (3)).
A deprecation is written only in the documentation.

In the owner's words: "现在处于高速迭代状态，在1.0之前不承诺老版本兼容性。"
(translated: "We are iterating at high speed now; no compatibility of old
versions is promised before 1.0."). Before `1.0` no compatibility across
versions is promised beyond this policy, which governs changes inside the
`0.2.x` line only, and a release before `0.2.4` has no support window
after `0.2.4`.

## The releases after `0.2.4`

From `0.2.4`, every rule of this policy that names a later `0.2.x`
release applies in the same way to each release after `0.2.4`, measured
against `0.2.4`, but for the compatibility that it promises, which
no release owes before the first stable one
([Before the first stable release](#before-the-first-stable-release)):
such a release aims at compatible changes, compatible openings of
documented refusals and the repairs that
[correctness and fail-open repairs](#correctness-and-fail-open-repairs)
allow, and its release notes list each repair at the top and each other
difference in one line. Every release after `0.2.4` is a `0.2.x` release
until the owner names the switch to `0.3.x` (PL.158 (3)), and the work of
Phases 84 to 89 may first ship in one of them, as additions that are off
by default (PL.152 (2)). The breaking items that PL.117 deferred, such as
Nullability v2 and a default for the compile-time optimizer, wait for the
next breaking release, which has no version until the owner names one
(PL.143 (6), PL.158 (3)).

## Before the first stable release

Until Pietto's first stable release, no release owes compatibility with an
earlier one (PL.150). In the owner's words: "alpha都不用管过往版本，以后出了真正的稳定版再考虑，不过现在还没有稳定版本"
(translated: "alphas need not care about past versions; consider it once
there is a real stable version, and there is none yet"). The other sections
record what the freeze release `0.2.3` promised and what later releases
aim to keep; no later release owes the compatibility they promise, while
their rules on authorizing and listing repairs stay.

- **Oracle.** `0.2.3` is a regression oracle, not a contract. Equality with
  it stays the default: the conformance corpus runs against it, and an
  unexplained difference is investigated.
- **Defects.** A difference is a defect only where the later release is
  wrong: wrong values or SQL, a crash, unbounded resource use, a weaker
  trust or security check, such as path trust, identity, TLS, credentials,
  injection or admission, or a lost refusal of invalid input. A defect is
  repaired.
- **Recorded differences.** Any other difference, such as a refusal's
  detail or order, a depth threshold, an interpreter-version cell, an error
  text or the object surface of a Python-only class, is stated in one line
  of the release's notes, and a difference on a conformance corpus cell
  also in a register row.
- **Limits.** Depth and size limits exist, with no stack overflow and no
  unbounded growth; their thresholds need not equal `0.2.3`'s, which
  settles the depths that [The reference](#the-reference) leaves open.
- **Simplification.** A release may drop behaviour kept only for an
  earlier release's sake where that makes it simpler.

So `0.2.4` may differ from `0.2.3` wherever its answer is correct, and the
[support matrix](support-matrix-v1.md) states what it supports. What stays:
fail-closed refusals of unsupported input with deterministic diagnostics,
the trust boundaries, and the [support matrix](support-matrix-v1.md)'s rule
that a cell claims only what a receipt covers.

## The reference

This section governs only the `0.2.x` line and the Rust stage's own
parity target. It promises no compatibility across versions
before `1.0`.

- **Release.** The reference is the last release before `0.2.4`,
  anchored to the freeze release `0.2.3`, with every later repair
  registered. The anchor is the freeze release `0.2.3`'s wheel and sdist as
  published, identified by the SHA-256 values in that release's
  `SHA256SUMS`.
- **Interpreter.** The reference interpreter is CPython 3.13.13. Naming it
  changes no cell of the [support matrix](support-matrix-v1.md).
- **Environment.** Each cell of the conformance corpus, which records argv,
  exit codes, output bytes and written files by dialect, runs on Linux
  x86-64 with `LANG=C.UTF-8`, `TZ=UTC` and `COLUMNS=80`, with no `PG*`,
  `SSL*`, `OPENSSL_*`, `PYTHON*`, `LC_*` or `LANGUAGE` variable, with
  stdout and stderr as pipes or regular files, in a fixed relative working
  directory, and records its OS and stream kinds. Bytes that depend on a
  platform outside it, such as stderr's CRLF on Windows or a console's
  encoding, follow the [CLI JSON v1](cli-json-v1.md) and
  [project JSON v2](project-cli-json-v2.md) pages.
- **Daily reference and anchor.** The implementation in the repository is
  the daily reference, and the freeze release `0.2.3` is the anchor. Each
  difference between them is a registered repair, a compatible addition or
  a compatible opening.
- **After `0.2.4`.** `0.2.3`, the last release before `0.2.4`, stays the
  regression reference of `0.2.4` and the releases after it until the next
  breaking release
  (PL.143 (6), PL.158 (3)). The implementation in the repository is their
  daily reference and `0.2.4` their anchor. Each difference of such a
  release from `0.2.3` on the reference interpreter is a repair, a
  difference that the release notes of `0.2.4` or of a later release list
  in one line, with a register
  row where a conformance corpus cell shows it
  ([Before the first stable release](#before-the-first-stable-release)), a
  masked identity field such as the producer version that
  `pietto --version` and `pietto lsp` print, a compatible addition or a
  compatible opening.
- **Clauses in CPython's terms.** A contract clause that names the
  behaviour of the interpreter, such as the
  [Python compile API](python-compile-api-v1.md)'s usage messages, reads,
  for this parity target, as byte-identical to the reference release on
  the reference interpreter.
- **Depths.** The depths at which parsing, semantic analysis or a JSON or
  TOML reader refuses an input stay outside byte parity until the owner
  decides the depth limits; the reference records them meanwhile.
