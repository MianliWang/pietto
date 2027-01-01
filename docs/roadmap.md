# Roadmap

For the next work, go to [open topics](#tentative-later-ownership) and
[migration evidence](#suggested-sequence-for-migration-evidence).
The numbered owner map below includes original design constraints from
earlier releases. Check [what shipped](status.md) and the
[supported targets](spec/support-matrix-v1.md) before treating a proposal
as an available feature.

The first item of 0.2.11 is decided: new code from the public protocol
documents replaces the
[PostgreSQL and MySQL clients](decisions.md#the-origin-of-the-database-clients-2026-12-30).

Pietto is a readable, typed, modular SQL authoring compiler. Future work must
be selected by current user/product need, not by an inherited phase number.
Every substantive slice begins by identifying its authority roots, current
invariants, compatibility boundary, and the smallest behavior that is actually
needed.

This roadmap holds only what lies ahead: the phase owners, the decisions that
shape later phases, the open follow-ups and the inputs of the Phase82 freeze.
What is published, at which commit and with which natural CI, is in
[status](status.md). Each phase's route, completion audit and handoff are
under `docs/phases/`, the [release notes](release-notes.md) describe every
release, and Git history keeps the earlier text of this roadmap. The
[Phase77 completion audit](phases/phase-77/completion-audit.md) records its
delivered scope and next-phase handoff; Git and natural CI own its
publication. D77.01–D77.83 and AD77.01–AD77.03 remain in the
[decision record](decisions.md), and the open items that reach beyond
Phase77 are written into the sections below.

Durable cross-phase product and architecture laws enter through [product
architecture](architecture/product-architecture-v1.md), the [phase initiation
gate](architecture/phase-initiation-gate-v1.md), [identity and authority
laws](architecture/identity-and-authority-laws-v1.md), and [layering and
coupling laws](architecture/layering-and-coupling-laws-v1.md). This roadmap
owns phase-level future ownership and release milestones. Published phase
specs own exact phase and slice contracts, while [`docs/plan/`](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/plan/README.md)
is historical planning evidence rather than current authority.

The compiler core has no ambient database execution, credentials, remote
loading, registry, dependency solving, runtime evaluation or installation
discovery; execution is the separate, explicit, read-only plane that Phase68
introduced. Numerical operations require compiler-owned or qualified
physical evidence; caller-declared ranges alone do not prove arithmetic
safety. Future work must preserve established identity, complete
collection, provenance, ordering, trust, and diagnostic boundaries unless a
new explicit product decision changes them.

## Carrying forward the work through Phase90

Use the [three work packages](decisions.md#work-before-phase91--december-14-2026)
through Phase90 as the baseline. Reconsider 88B and Phase89 only
when independent measurements address the recorded regressions.
Keep row expansion explicit.

Extend dialect coverage in the [agreed order](decisions.md#dialect-coverage-before-phase91).
For each family record the difference between checking the source, emitting
the selected SQL, executing it and reading the exact declared result. Keep
a counterexample or the missing premise for each remaining refusal.

## Future Roadmap v6

These rows assign one phase-level owner to every retained subject. A row
authorizes no slice route or implementation; each phase's Gate 1 sets its
scope. The
[Phase 63 Slice 1 contract](spec/phase63-joined-query-block-product-architecture-source-audit-future-roadmap-route-lock-v1.md)
keeps the complete old-owner to new-owner ledger of the former Phase63–70
map.

| Phase | Owner |
| ---: | --- |
| 63 | Joined Query Block semantic completion and QUALIFY |
| 64 | Flat relational algebra: generic ON/refinement; CROSS/RIGHT/FULL/SEMI/ANTI; DISTINCT; UNION/INTERSECT/EXCEPT; private single-match request/proof/obligation |
| 65 | Target-neutral ProjectSQLPlan, parameters, source maps, legality and capability requirements |
| 66 | PostgreSQL/MySQL baseline multi-relation SQL and Project emit-SQL |
| 67 | Arrow interchange foundation and Pietto result contract |
| 68 | Explicit executor SPI, ADBC/DBAPI, streaming/cancellation/backpressure |
| 69 | Public alpha release engineering and unified safe entrypoints |
| 70 | Open/composite plans, nonrecursive CTE/subqueries, VALUES/table functions, outer captures, EXISTS/IN, LATERAL, bounded decorrelation, effect authority |
| 71 | NestedRelation, Collect, Unnest, flatten, outer/inner grain, nested Arrow |
| 72 | Advanced equality/types/nullability and temporal/range/ASOF relationships |
| 73 | Explicit two-level aggregation, conditional and list aggregates, per-group detail lists, nested GROUP/DISTINCT keys, project aggregate windows and parity, `median`/`quantile` and small scalar features |
| 74 | Cross-module reuse of `def` and relationships, relationship parameters that take table/query rows, MySQL catch-up, `variance`/`pvariance`/`pstdev`, group `all`/`any`, `first`/`last` and multi-column `count_distinct` |
| 75 | Formatter follow-ups, `pietto lsp` editor diagnostics with partial analysis, diagnostic hints, compile API, relation column view and header-line retirement |
| 76 | PostgreSQL deep adaptation: project SQL for more forms that `check --project` accepts, `%` of `Float` operands, `Decimal` times `Int`, computed `let` keys in single files, scalars over aggregates, and a caller CA for PostgreSQL connections |
| 77 | MySQL deep adaptation |
| 78 | SQLite deep adaptation |
| 79 | DuckDB deep adaptation, with the limited local analysis path that `0.2.0` requires |
| 80 | pandas/Polars/NumPy/SciPy/Matplotlib interoperability and the Python user surface |
| 81 | High-intensity real-DB/differential/metamorphic/fuzz/performance assurance, the diagnostic review, and the CPython, Windows and re-verification decisions |
| 82 | Public schemas/API/CLI/syntax/support-matrix freeze within `0.2.x`, ruling on the [freeze ledger](#phase82-freeze-ledger) |
| 83 | Release audit and publication after the freeze, of the then `0.2.x` release |
| 84 | Packages by pin, transport and one-way dbt and Cube exports. See the [Phase84 route](phases/phase-84/route.md) and its [deferrals](phases/phase-84/route.md#deferrals). |
| 85 | PL.161 (3) opens exact sharing at a single project path. The manifest pin chain locks the bytes. [Package compilation](#package-compilation-pc) records when to revisit version selection and a separate lock file. See the [Phase85 route](phases/phase-85/route.md). |
| 86 | RDKit/geospatial/sparse/DLPack/device-framework adapters; PL.161 (4) opens sparse COO (`to_scipy_coo`) and a DLPack ruling, the others deferral rows; see the [Phase86 route](phases/phase-86/route.md) |
| 87 | Run-time verification of declared keys (PL.161 (5)), whose ownership table sends the statistics snapshot to Phase88's 88B, catalog constraints, declared facts as rewrite premises, foreign-key and inclusion dependencies and the chase to Phase88's Gate 1 or the tentative Phase93, and dbt data tests to the export line, and keeps new key spellings and data quality beyond keys as deferral rows. See the [Phase87 route](phases/phase-87/route.md). |
| 88 | Compile-time logical optimizer: memo, join-order/hypergraph search and equivalence rewrites over a closed rule set. See the [Phase88 route](phases/phase-88/route.md). |
| 89 | SQL-expressible physical strategies for the Phase88 optimizer: Yannakakis semi-join reduction and exact predicate transfer; WCOJ and Free Join need an execution engine and stay out; see the [Phase89 route](phases/phase-89/route.md) |
| 90 | The Rust rewrite in sub-phases 90A–90H: a Rust core behind a PyO3 shell, byte parity with `0.2.3`, native wheel matrix; releases `0.2.4` (PL.152) |

On 2026-11-26 the owner changed `AGENTS.md`: Pietto has a compile-time
optimizer and never a runtime one, so rows 88 and 89 work inside that
boundary (PL.102, PL.105). The editor line is a work package of its own
beside these phases (see below).

On 2026-12-12 the owner set row 86's scope (PL.161 (4)): sparse arrays
beyond `to_scipy_csr`'s 4,096 per dimension come as
`pietto.interop.to_scipy_coo` ([SciPy](interop.md#scipy)), DLPack gets a
paragraph of Pietto facts with no capsule export and no zero-copy promise
([NumPy](interop.md#numpy)), and geospatial, RDKit and device-framework
adapters are [deferred subjects](#deferred-subjects) whose latest point is the
next breaking release's Gate 1, which has no date until the owner names the
switch to `0.3.x` (PL.158 (3)). PL.109 (2)'s choice for Phase86 between
waiting for Rust and thin glue is overtaken: Rust has been the only
implementation since `0.2.4`, and an adapter follows PL.138 (2)'s split, its
checks in `pietto-interop`, its data through PyArrow and its library calls in
the PyO3 shell.

Phase77's implementation is complete under its
[completion audit](phases/phase-77/completion-audit.md), whose handoff
names Phase78 next. On 2026-11-10 the owner
approved the Gate 1 of Phase78 SQLite B1, Phase79 DuckDB B1, Phase80 and the
editor core work package E-C, which run beside Phase77 under the shared rows
PL.01–PL.06 of the
[decision record](decisions.md#phase7880-and-editor-core-gate-1--owner-decisions-2026-11-10):
see the [Phase78 route](phases/phase-78/route.md), the
[Phase79 route](phases/phase-79/route.md), the
[Phase80 route](phases/phase-80/route.md) and the
[E-C route](editor/ed03-route.md).

The owner's answers of 2026-11-07 settled the rules below, and on
2026-11-16 the owner changed their release numbers (PL.51); the
[decision record](decisions.md#roadmap-after-0110--owner-decisions-2026-11-07)
gives each with its source.

### Versions

`0.1.10` carries Phase73, Phase74 and Phase75. Pietto core `0.1.11` carries
Phase76 and the repairs ready at its cut, and Phase77's remaining slices
continue into `0.1.12` (PL.21) with two new slices, `now()` as an output
column (D77.42) and `now()` in `relay_live` and R2 (D77.43, D77.49); `0.1.11` was published on 2026-11-13
(PL.26), and `0.1.12` was published on 2026-11-14 (PL.29). Phase78–80 ship as
`0.2.0`, which was published on 2026-11-15 (PL.36, PL.37), and `0.2.1`,
which carries the leftovers of Phase80 and earlier with the MySQL `Float`
`same_value` in a JOIN `on` (PL.43), was published the same day (PL.45,
PL.46). `0.2.2`, which carries all the work before Phase81, the MySQL
catch-up included (PL.55), was published on 2026-11-27 (PL.96, PL.97).
Phase81's commits reach `main` only after the `0.2.2` release commit
(PL.57).
The first tiers of SQLite B2 and DuckDB B2 and the interop relief are in
`0.2.2` (PL.47, PL.55), and so are DuckDB B2's second tier and JF's
J1, and E4B, the part of C04's E4 that MC.04 left to the owner's plan,
whose lists had all qualified when `0.2.2`'s final assembly started (PL.85
(2)); SQLite B2's second tier reached `main` after `0.2.2` and is in
`0.2.3` (PL.61, PL.64), and no release came before the freeze release,
which is `0.2.3`. Phase83 published it on 2026-12-04 under the owner's
conditional authorization, PL.124 (3) as PL.127 reads it, after Phase82's
freeze (PL.137); its wheel and sdist, identified by its `SHA256SUMS`, are
the anchor of the Rust stage's reference. The release
ledger REL covers every `0.2.x` release after the freeze release and
before `0.2.4` (PL.98 (4), PL.127).
Phase82 and Phase83 also used `0.2.x`, and no release is called `1.0`:
Phase90, the Rust rewrite, planned to release as `0.3.0` (PL.51), released
as `0.2.4`, which PL.152 (1) numbers so, on 2026-12-10 under PL.153 (1)
(PL.155). Every release after it is a `0.2.x` until the owner names the
switch to `0.3.x` (PL.158 (3)); PL.152 (2) had made `0.3.0` the release
after the work of Phases 84–89. `0.2.5`, which carries the
package-compilation work package PC and its package-root completion PC2
(PL.156 (2)), was published on 2026-12-11 (PL.157), and `0.2.6`, which
carries the repairs that the external review of `0.2.5` asked for
(PL.161 (8)), on 2026-12-13 (PL.162). The [0.2.7 release](release-notes.md#reviewing-changes-and-migrating-reports--027)
followed on 2026-12-16, [0.2.8](release-notes.md#reliable-mysql-answers-and-wider-sql-coverage--028)
on 2026-12-24, [0.2.9](releases/0.2.9.md) on 2026-12-28 and
[0.2.10](releases/0.2.10.md) on 2026-12-31. The extension follows its own
version line.

`0.2.0` requires PostgreSQL and MySQL within the MySQL cadence below, one
local analysis path (the limited DuckDB path of Phase79, not a complete third
dialect) and the Phase80 interoperability with five libraries and its Python
surface. It does not require editor facts; the editor ships on its own
extension versions.

Until the Phase82 freeze a release may carry breaking changes: it lists them
at the top of its release notes with a pin to the previous exact version and
keeps recompiling, reading saved results and running again apart, and
bundles and saved jobs, which stay bound to the exact installed code, are
not migrated (D76.13, PL.101 (1)). The VS Code extension has versions of
its own (see the editor work package). Each release is approved on its
own.

### After the Phase82 freeze

Phase82 freezes concrete semantics and compatibility rules: each public
contract states what a later `0.2.x` release may add and what stays, and an
addition that can break a working program or reader, such as a new reserved
name or a JSON field, counts as a compatibility change. After the freeze a
`0.2.x` release only adds compatibly, and a breaking change waits for
`0.3.0` if the switch to Rust needs it and otherwise for the next breaking
release after it (PL.51, PL.117), except a correctness or fail-open repair,
which its release lists at the top of its notes, with each change of public
SQL or a carrier authorized item by item (PL.100 (iii)). Phase82 writes into
its compatibility policy the rules that the owner answered on 2026-11-26
(PL.100): an input may gain optional keys, while a new output member comes
only in a parallel schema version that a caller chooses; diagnostic codes
and locked orders freeze, while their texts may change; a reserved word or
built-in name is added only where no existing program fails; opening a
documented refusal, where every program that succeeded keeps its
diagnostics, SQL, JSON and results, and a new public name, where existing
names keep their behavior, are compatible additions; SQL bytes stay stable
except under such repairs and security repairs, and an optimizer's rewrite
comes only behind an explicitly enabled option; and a deprecation is
written in the documentation only. A target release accepted at the
freeze can be replaced by a newer release of its series (V5-8 and V5-11, which
replace PL.101 (2)). As the lead reads the
owner's answer, which the owner may correct, `0.2.x` has no support window
after `0.3.0`, and no compatibility across versions is promised before
`1.0` (PL.100 (ix)). Phases 84–90 and the tentative owners below work
inside those rules.

### MySQL cadence

MySQL support may trail PostgreSQL by about two to three phases (D76.10). New
features reach PostgreSQL first, which finds the problems, and MySQL catches
up in later batches; until then each MySQL path fails closed with a
deterministic diagnostic. Semantics and IR stay dialect-neutral, a form opens
on MySQL only after a passing two-database run (D74.09), and the capability
page and the release notes list what MySQL refuses. Project `sum(Int)`
(J12, D76.10) is an approved exception: Phase77 opened it in the S01 and
S03 forms, and the MySQL catch-up work package MC, which closed with its
[completion audit](mysql-catchup/completion-audit.md), opened more of its
forms family by family, each only after its own two-database
qualification (D77.76, MC.03). Every MySQL project `sum(Int)` form that MC
did not open keeps the exception with no target, listed under J12 (3) in
each release, and the [Phase82 freeze ledger](#phase82-freeze-ledger)
rules on it (MC.10). E4B, the part of C04's E4 that MC.04 left to the
owner's plan (PL.58 (4), PL.75), opened E4's wider positions in
[E4B's cells](language.md#mysql-float-wider-cells), each chain after its
own raw and emitted campaigns (PL.78, PL.79). E4B's MySQL `count`s of a
`Float` `+`, `-` or `*`, of a non-null value, of one nesting, of a `*` of
two fields and under a WHERE that compares a `Float` literal with an
operation of a field and a literal or the `-` of a field opened before the
Phase82 freeze with PL.82's first complete fix, MySQL SQL that computes the
argument whatever the column's nullability (Phase82 M1-4 and its
neighbours, PL.130 (4), PL.132); the other E4B `count`s stay refused as
[E4B's cells](language.md#mysql-float-wider-cells) state, and a `*` beside
a header parameter (PL.76), a `Float` operation in a JOIN `on` (PL.68) and
every other position of PostgreSQL's E4 keep their refusal with no target,
listed under J12 (3) (MC.10). MySQL R2's first page that ends `FAILED`
stays as it is, though the outcome names its reason since `0.2.9`, since D19 did not extend D77.80's
precheck ([MC completion audit](mysql-catchup/completion-audit.md#d19)):
MC2, the MySQL catch-up after the freeze, measures it again with D19's
three repairs and the corrected codes of MySQL's source refusals, and
D19's extension does not ship before then (PL.106). `stddev`
of an `Int` (J12, D76.10) is one with no target phase (D77.34), and MySQL
nested results (D71.05) one with the target of the separate later nested
work package (D77.32). The MySQL `UUID` header parameter stays withdrawn,
with no target (D77.79). Each release request lists the MySQL forms beyond
the cadence (D76.09).

### Editor work package

The editor line is its own work package beside Phases 76–80, tied to none of
them. The core semantic owner provides the facts and the extension consumes
them. [LSP diagnostics v1](spec/lsp-diagnostics-v1.md) describes the diagnostic
protocol of `pietto lsp`, and
[LSP editor facts v1](spec/lsp-editor-facts-v1.md) the hover, go-to-definition
and document symbols that ED.01 and ED.02 selected, from an ephemeral
in-process snapshot with the existing metadata formats unchanged. The
diagnostic protocol is frozen. Editor features remain alpha. The editor core work package E-C added formatting,
workspace symbols, import-path links, completion and the hover and
definition facts that the analysis retains, all alpha, and closed on
2026-11-16; its
[completion audit](editor/ed03-completion-audit.md#handoff-to-the-next-editor-step)
hands off what the next editor steps take. Each remaining step needs its own
Gate 1. Extend the [ED.06 query capability report](spec/capability-report-v1.md)
only with evidence for the particular backend and layer. It currently
separates the project check and SQL emission for one query on every project
target. Execution and result reading remain unknown. Further work includes
qualification evidence and consumption by editors. Keep unsupported,
unknown and unqualified cases distinct.

The owner's VS Code extension (`MianliWang/pietto-vscode-extension`) takes
its diagnostics from `pietto lsp` and versions apart from Pietto, with a
minimum Pietto version that its own checks enforce: small changes ship as
patch versions, a minor version comes only with a user-visible editor
feature, and no Marketplace pre-release channel is used. Its current version
is in [status](status.md), and its Marketplace timing is the owner's. Each
Pietto phase that changes the grammar or the built-in
catalog carries the extension sync, made by the lead. The extension
repository's small fixes join the extension changes that Phase81 decides,
under one authorization (PL.40, D11).

### Third dialect

The owner selected AD78.01 on 2026-11-08: small Pietto-owned target adapters,
with sqlglot only as a test oracle, and the limited DuckDB path before SQLite.
The existing PostgreSQL/MySQL emitters retain their SQL-byte and semantic
authority; sqlglot is not a runtime dependency. Phase numbers stay unchanged.
On 2026-11-10 AD78.02 revised that schedule: Phase78 SQLite B1 is implemented
in parallel with Phase77 and Phase79 and publishes after Phase79 DuckDB B1,
and AD78.03 fixes the third-dialect seam the two share. On 2026-11-14 both
B1 batches were published together in one fast-forward push, ending at
`94b4097a`, which meets that order (PL.32). The
[Phase78 route](phases/phase-78/route.md) and the
[Phase79 route](phases/phase-79/route.md) bind each B1's supported forms,
pinned dependencies, error ownership and qualification; this architecture
decision does not open a dialect by itself. `0.2.0` carries DuckDB B1
only: the owner answered on 2026-11-14 that it needs no B2 (`group by` with
`count`, `sum`, `min` and `max`, then `order by` and `limit`), after the
owner's `0.2.0` request of that day (PL.31, PL.33). The
[Phase79 B1 audit](phases/phase-79/completion-audit.md#phase79-b2-handoff)
hands B2 over.

On 2026-11-15 the owner answered the Gate 1 sheets of both B2 parts
(PL.47). Each starts at its own Gate 0 on the head where `v0.2.1` is
published and the natural CI of its post-release documentation commit has
passed. SQLite B2, Phase78's project mode, is a separate SQLite project
adapter. Its first tier opens project mode with `having`, `count_distinct`
and `avg` of an `Int`, which single files also gain, and a project `sum` of
an `Int` only where the contract's `int_range` lies on one side of zero.
Project SQL writes `COLLATE BINARY` at each `Text` comparison, ordering,
grouping, deduplication and `min` or `max`,
in place of D78.02's premise, which single files keep, and one PostgreSQL
replay joins its in-process qualification. The tier also opens read-only
execution of a caller's SQLite file of `STRICT` tables on the one qualified
SQLite build, on Linux x86-64 with CPython 3.12.13 and 3.13.13: eleven
defences, at most 128 MiB, 1,048,576 rows per source table and a run's
default 20 seconds, and before each run a bounded check of the file's values
and integrity that refuses text holding NUL. SQLite B2 integrates after
batch 2, and
Phase78 closes with its closeout slice S16. DuckDB B2 is Phase79's second
slice, replayed onto batch 2's head and implemented in T01–T08, which enter
`0.2.2` (PL.55,
[B2 audit](phases/phase-79/b2-completion-audit.md)): grouped `count`, `sum`, `min` and
`max`, `having`, `order by` and `limit`, comparisons with literals, `and`,
`or` and `not`, and filters with several parameters, with capture limits of
1,048,576 rows and 256 MiB of the selected columns and a fixed
`memory_limit` of 1 GiB in place of D79.04's, and refusal texts rewritten
without "yet", in the version that the owner approved (PL.50). Both B2
parts write NULLS clauses that place NULL as PostgreSQL does. At their
midpoints the owner sent JOINs and the other forms of each second tier to
the owner's plan for the later phases (PL.54), where they come before
the Phase82 freeze, each with its own Gate 1, and Phase79's completion
audit waited for DuckDB's (PL.57, PL.58). DuckDB B2's first tier
is published, ending at `107df991` (PL.52); its midpoint was answered after
T06–T08 had run, since its dispatch had no stop there. DuckDB's second
tier is published, ending at `df8817d3`, and its
[completion audit](phases/phase-79/t2-completion-audit.md) closes Phase79
(D79.23). SQLite B2's first tier
is complete: S06–S12 are published as one batch ending at `31859bc6`
(PL.59); R1, the tier's one PostgreSQL replay (PL.47), passed on
2026-11-17 once the host reached Docker Desktop's Engine; and its closeout
S16 closes Phase78 with its
[completion audit](phases/phase-78/completion-audit.md). R1 and S16
were published as one batch ending at `300f0a93` (PL.59), whose Gate 2
and natural CI the completion audit records. SQLite B2's second tier
(D78.14), on its own ledger P78T2, is implemented and qualified in two
batches: S14's range-proved `Int` arithmetic, S15's windows over one source
read and the replay R2 in the first, and S13a's INNER and LEFT JOINs of
sources, S13b's route over them, the replay R3 and the closeout in the
second. Both replays passed on 2026-11-18, on the batches' heads before
their rebase, and count for a rebased tree only while its replay binding
tests pass; the batches were published after the `0.2.2` release commit,
which carries no commit of the tier, and `0.2.3` carries them (PL.64,
[second tier record](phases/phase-78/route.md#b2-second-tier-record)).
SQLite B2 also makes single-file SQLite SQL write `Bool`
literals as `1` and `0`, a change to the bytes that `0.2.0` and `0.2.1`
publish, which its release lists as incompatible (PL.54).

### Interop relief

The interop relief (IR) is a work package with its own ledger that widens
D80.03's admission table (PL.47). Its slices are implemented (PL.53) and
are in `0.2.2` (PL.55);
[Field admission](interop.md#field-admission) gives the widened table. `UUID`
fields reach pandas and Polars as their 16 bytes, unchanged; `decimal256`
reaches pandas only, and Polars keeps refusing it with a fix that names
`to_pandas`; one level of nesting, a list of structs of admitted flat fields,
reaches pandas and Polars, which revises PL.39 for that level, while deeper
or other shapes stay refused; `to_numpy` takes a nullable `Float` with NaN at
each null, while a nullable `Int` or `Bool` stays refused; the plots take
nullable `Int` and `Float` fields, where a null breaks the line and draws no
point; and `to_scipy_csr` takes `Float` values, stored as float64 with
`-0.0` kept, beside its `Int` coordinates. The Windows claim still leaves
out the extras (PL.40, D5).

### Phase81 scope

Phase81 follows the new route of the owner's draft plan for the later
phases, which bundles several phases for parallel scheduling and which the
lead reviewed, in its next revision, r17, which the lead drafted and the
owner reviewed and dispatched on 2026-11-17; the [Phase81
route](phases/phase-81/route.md) binds its Gate 0 and positions, and its
implementation ran beside `0.2.2` (PL.54, PL.58, PL.65, PL.66).
On 2026-11-16 the owner answered the lead's
Phase81 Gate 1 sheet (PL.50), taking every recommendation except that the
release tools move into the repository, and later adopted every answer
again in that route (PL.58). In them CPython 3.14 gets full CI parity
(30 jobs) and joins the
verified profile. On Windows
x86-64 the CLI and `pietto.compiler` are declared supported with execution
NOTRUN, batch directory output gets a writer that holds the new directory's
handle, the extension repository's CI gains a native Windows job and, in
the same push, the extension's preview drops the `None:1:1` prefix of a
diagnostic without a path (PL.44 (c), PL.66), and the
classifiers name Linux and Windows. A verification result is reused only
inside one public call, and a stored or cross-process result is verified
again when loaded. The diagnostic review fixes texts, hints, positions, order
and severity within the existing codes. The assurance work uses
a bounded, seeded generator and shrinker with no new dependency and no
network. The release tools move into `scripts/`, where CI runs only their
dry run and self-tests. Phase81 keeps the sheet's ledger,
`C206/F618/D11,950/S14`, under PL.15, and PL.52's push authorization
applies to its batches since the `0.2.2` release commit was pushed, before
which no Phase81 commit was pushed (PL.57, PL.58).

Phase81 decides the CPython matrix (3.14 into CI and the verified profile;
until then 3.12 and 3.13, with no upper bound on `requires-python`), the
Windows scope and a re-verification policy that reuses a verification result
only for the same immutable input (version, configuration and identity),
with the trust evidence recorded. It holds the diagnostic review that was
planned for Phase82. Natural CI has run the platform-neutral tests on
Windows with Python 3.12 and 3.13 since the 2026-11-06 maintenance
(`e961ddb6`). Of the Windows scope, P05 landed the path-based batch
directory writer and the CLI and compile claim, with execution not claimed
and the extras left out (PL.40, D5;
[platforms and qualification](capabilities.md#platforms-and-qualification));
P06 landed the editor acceptance, the extension's `windows-latest` job on
PyPI's `0.2.2` wheel, and nothing of the scope remains. Nullability v2
changes a public type contract, as Phase81's review found, so the freeze
keeps the v1 rules and v2 waits, as a breaking item, for the next breaking
release after `0.3.0` (PL.69, PL.117).

From the `0.2.1` lanes (PL.44), Phase81's editor work takes the rest of
the fault tolerance of `pietto lsp` and the overlap diagnostic for a
project root nested in another through a symbolic link. With
[P12](phases/phase-81/route.md#p12-record), an internal error outside the
analysis of a document or a root, while the server answers a request or
stores and publishes an analysis, no longer ends the server, and a failed
analysis no longer leaves its old diagnostics on the new text. With
[P13](phases/phase-81/route.md#p13-record), each spelling of a file that
two such roots select publishes only the overlap diagnostic, as for roots
nested as written.

Phase81 also takes three semantic extensions that the owner decided on
2026-11-15 for `let` names in aggregates and under GROUP BY (PL.48), in
place of questions that PL.44 left to its diagnostic review. Items
(1) and (4) are semantic extensions that both modes accept: (1) a `let`
name inside an aggregate's expression argument is read by its value, so
`sum`, `avg`, `count`, `count_distinct` and `string_agg` accept with a
`let` name, as in `sum(d + 1)` after `let d = qty`, the arguments that they
accept with a field, and other aggregates report what they report for the
field; and
(4) a `let` that only renames a field may be selected or projected in a
relation with GROUP BY, as `k` or `x = k` after `let k = qty` and
`group by k`. Item (3) is also a semantic extension: single files accept
`min` and `max` of a numeric `let`, which projects already accept. Each
extension takes a slice of its own with a two-database verification, and
none reaches `main` before the `0.2.2` release commit (PL.57). The three
landed with [P09](phases/phase-81/route.md#p09-record),
[P10](phases/phase-81/route.md#p10-record) and
[P11](phases/phase-81/route.md#p11-record), item (3) for a `Date` or
`Timestamp` `let` too (D81.03) and item (4) also when GROUP BY writes the
field it renames (D81.04), and the
[diagnostics reference](spec/diagnostics.md) states them.

### Phase90 scope

On 2026-11-28 the owner made Phase90 a full Rust rewrite (PL.109). The
compiler, the CLI, `pietto lsp`, the execution drivers and `pietto.interop`
move to Rust, and Python keeps only a PyO3 shell. From 2026-12-02 every part
is ported at once, from `main` at `191f0eed`, toward full parity within two
weeks (PL.119), and Phases 84, 87, 88 and 89 are built on Rust after full
parity (PL.117).
Rust lands on `main` layer by layer behind a second build entry, while
the default install stays the Python implementation and every release stays
a `0.2.x`. One switch after full parity releases `0.2.4`, retires the Python
implementation and ships native wheels for Linux x86-64 and aarch64, macOS
arm64 and Windows x86-64, qualified only on the frozen matrix.

On 2026-12-04 the owner kept two parts out of that move (PL.138 (2),
(3)): `pietto.interop`'s checks and refusals move to Rust while its data
goes through PyArrow and its glue stays Python, and `postgres_adbc` loads
the C++ driver of the user's PyPI package through ADBC's C interface.

The port is equal byte for byte to the last `0.2.x` release before `0.2.4`,
anchored to the freeze release with every later repair registered, in every
output, diagnostic texts and JSON included, with CPython 3.13.13's behaviour
as the reference; the [Phase82 freeze ledger](#phase82-freeze-ledger) gains
the rows, columns and clauses that check it. `0.2.4` carries only the
parity switch and what the switch needs (PL.117). The compile-time
optimizer of Phases 88 and 89 and Phase87's field that verifies declared
keys are built on Rust after full parity, off by default and first released
in a `0.2.x` after the switch (PL.152 (2)), so the switch does not carry
them; the field's default turns on in the breaking release after its first
release.
`0.2.4` retires, as breaking items, the interfaces that only the Python
implementation gives meaning: `parser_api`'s AST objects,
`pietto.generated`, `pietto.indentation`, the `pietto.semantic` and
`pietto.ir` exports and `pietto.sql.emit_postgres_sql` over IR objects;
every other breaking item, Nullability v2 and the optimizer's default among
them, waits for the next breaking release. The extension's sync script then
reads a vocabulary export, which 90G delivers in the repository and, as an
alpha surface, in the wheel (PL.143 (5), (10)).

On 2026-12-05 the owner made `0.4.0` the next breaking release: `0.3.x`
keeps `0.2.x`'s rules, the work of Phases 84–89 may first ship off by
default in a `0.3.x`, and the last `0.2.x` wheel stays the regression
reference until `0.4.0`; `0.3.0` publishes wheels only, with no sdist
(PL.143 (6), (7)).

On 2026-12-08 the owner ruled that until the first stable release no
release owes compatibility with an earlier one (PL.150): equality with
`0.2.3` stays the corpus's default, a difference that is no defect may
ship in `0.3.0` as a release-note line and, on a corpus cell, a register
row that the lead approves, and `0.3.x` keeps `0.2.x`'s rules except for
the compatibility they promise, the last `0.2.x` wheel staying the
regression reference until `0.4.0`; the byte equality and the parity
switch in this section read so.

On 2026-12-08 the owner also renumbered the releases (PL.152): the switch,
planned as `0.3.0`, is `0.2.4`, and every release until the work of Phases
84–89 has shipped is a `0.2.x`, the first releases of Phase87's field and
of the optimizer of Phases 88 and 89 among them. PL.152 (2) made `0.3.0`
the release after all of it, but on 2026-12-11 the owner made every later
release a `0.2.x` until the owner names the switch to `0.3.x`
(PL.158 (3)), and what PL.143 (6) kept for `0.4.0`, Nullability v2 and the
optimizer's default among it, has no version until the owner names one,
as the lead reads PL.158 (3). Where this page says `0.3.0` for the switch
it reads `0.2.4`; a `0.2.x` for a release before the switch reads a
release before `0.2.4`; a `0.3.x` that PL.143 (6) or PL.150 names reads a
`0.2.x` after `0.2.4`; `0.4.0`, and a `0.3.0` after the work of Phases
84–89, read the next breaking release, which has no version until the
owner names one (PL.158 (3)); and the last `0.2.x` release or wheel is
`0.2.3`, which stays the regression reference.

On 2026-11-29 the owner chose that the stage builds Rust in a sandbox off
`main` by the flow of Google's `migrate-to-rust` skill (PL.112). There no
slice takes Gate 1, 2 or 3, a skeptic review or a ledger of its own: one
total usage ceiling and a weekly progress report to the owner govern the
work, which is done when it equals the frozen `0.2.x` byte for byte. The
skill's Stage 0, which records the baseline outputs of the Python
implementation, and Stage 1, its blueprint, start before the freeze, and
the lead counts them within the `D30,000` that the owner gave the
preparation before the freeze (PL.111, PL.112). Stage 2, the port, opened
on 2026-12-02 in the sandbox, from `main` at `191f0eed`, before the
behaviour freeze, for full parity within two weeks, execution,
`pietto.interop`, `pietto lsp` and the four platforms' wheels included,
while `0.3.0` waited for `0.2.3` (PL.119, PL.127). The port yields
first near the weekly usage limit and stops entirely during a release's
drain; a later change of behaviour on `main` gets its Rust twin and
enters the baseline, which is recaptured at the freeze push and at
`0.2.3`, and only one after `0.2.3` is registered as a later repair
(PL.109, PL.116, PL.119, PL.127). Stage 2 has `D300,000` for its first
two weeks, with a report to the owner at `D240,000`; the lead then
reports its measured cost, and the owner sets its total (PL.114, PL.119).
The sub-phases below name the parts of that work by scope, and the sandbox's
flow sets their order; they are not phases with Gates, routes, decisions,
completion audits or ledgers of their own. On `main` the stage is one phase,
Phase90, which runs the phase initiation gate and its Gate 0 and Gate 1
once, before the first landing, and keeps a route, decisions and a
completion audit (PL.115). Each landing of Rust code on `main`, about five,
is a batch of that phase that takes Gate 2 and natural CI, as each PyPI
release does, and an authorized push; its review is the comparison byte for
byte over the whole corpus and one round of focused batch review of
identity, trust boundaries, the crate dependencies and layering, `unsafe`
and panics, and the supply chain, with no refuter or skeptic for each slice
(PL.115). Questions of product semantics, compatibility and trust still go
to the owner under `AGENTS.md`.

| Sub-phase | Scope | Live in the native build at its exit |
| --- | --- | --- |
| 90A | The base: the second build entry, the code identity of native bytes, the dispatch and its build-time route table, the parity harness, corpus and kit, and the calibration of the estimates | the pure evaluators of the calibration |
| 90B | The front end: the parser, `fmt` and `migrate` | parsing |
| 90C | The single-file core: semantics, IR and PostgreSQL, MySQL and SQLite SQL | the single-file commands |
| 90D | Project core I: packages, configuration and trusted loading, modules, capabilities, project semantics and the Project IR stage | project checks (`90-C1`) |
| 90E | Project core II: query-block IR, plans, SQL for four dialects, compiled bundles and Explain, with their verifiers | project emission (`90-CP`) |
| 90F-D | Rust drivers and TLS behind the Python orchestration, `postgres_adbc` through the user's C++ driver (PL.138 (3)), requalified | the drivers |
| 90F-R | Execution orchestration, results, jobs and `pietto.interop`'s checks and refusals, its data through PyArrow (PL.138 (2)) | the runtime |
| 90G | The CLI and its argparse-compatible front end, `pietto lsp`, the final shell, the wheels of the four platforms and the final CI | the public surfaces |
| 90H | The switch: the parity gate, the removal of the Python implementation, the maturin back end and `0.2.4` | `90-PG`, `90-SW` |

The events are `90-C1`, when project checks go
live in the native build; `90-CP`, compiler-core parity, when the native
build equals the Python build of the same tree on every single-file and
project compile cell of the corpus and no native lag is open; `90-PG`, the
parity gate, when a candidate with the native default equals the last
`0.2.x` release on every corpus cell outside the registered divergences and
the converted test suite passes natural CI; `90-BL`, the last point at which
a breaking item joins the next breaking release, a point that PL.117
places after `0.2.4`; and `90-SW`, the switch commit, which makes the
native implementation the default, removes the Python one, moves the build
back end to maturin and releases `0.2.4`.

Until `90-PG` the native build's default output changes only for parity:
work built on Rust sits behind new names or options that are off by default
and equal the Python build while off, new public names wait for 90G, and no
breaking item lands. A `0.2.x` repair lands with its Rust counterpart or
opens a registered lag, and every Gate 2 and natural CI compares the native
build with its reference, where an unregistered difference blocks. Where a
record names Phase90's Gate 1 as a latest point, the lead reads it as the
point before the `90-SW` landing on `main`, when the owner approves
`0.2.4`, and for the breaking items that the switch does not need and the
optimizer's default as `90-BL`, which lies after `0.2.4` (PL.109, PL.112,
PL.117).

Phase90 closed with its
[completion audit](phases/phase-90/completion-audit.md) after `0.2.4`'s
publication. Its handoff gives PC and the next phase, PC2, the Rust core
and `0.2.4`, gives Phases 84–89 the breaking queue for `0.3.0`, and names
an owner and a latest point for each item that the switch did not take.

### Package compilation (PC)

On 2026-12-05 the owner opened PACKAGE_ROOT `def` and `relationship` items
in the release after the switch (SW-07), which PL.152 (1) numbers `0.2.5`,
and chose for it the full package-compilation work package of PL.98 (2),
semantic imports across packages; that release waits for PC, and the switch
`0.2.4` carries none of it (PC.01). PC compiles the package tree of a `schema_version = 4` project as
one set of explicit modules: `check --project`, `emit-sql --project`,
`compile_sql` and `compile_all_sql` read it, and a module imports every kind
from a direct dependency with a `package:NS/NAME/PATH` target (PC.02; see
[Compiling a package-root project](project-package.md#compiling-a-package-root-project)).
Its slices reach `main` after the `0.2.4` release commit as one batch, with
one Gate 2 and one natural CI (PC.03). The next phase, PC2, package-root
completion, followed PC (PL.151 (2)) and ships with it in `0.2.5` (PL.156;
PC2.01, PC2.02, PC2.07 to PC2.09): it opened `fmt --project`, the relation
columns of `explain --project`, the alpha `pietto lsp`, `collect` and
`unnest` in package modules, and `compile_query` with `execute()` on a
package-root project, made the root package's pin optional, and retired the
package explain document.

PC and PC2 leave these to later owners:

| Subject | Owner | Latest point |
| --- | --- | --- |
| Bundles, saved results, saved jobs, relay and R2 on a package-root project, which need package identity in compiled records | the owner | `0.3.0`'s Gate 1 |
| Emitting a dependency's tables and queries; a command that shows the package graph; a package-qualified module path in output | the owner | `0.3.0`'s Gate 1 |
| Evaluating `[capability_environment]`: the capability-portability report that PC2.09 retired, with the refusals only its evaluation made, each a `config_schema` error of `explain --project` on a `schema_version = 4` root unless named: a duplicated capability profile reference; a profile availability blocker, such as an ambiguous profile reference; a target whose base profile is unresolved, is not a `base` profile or names another database family or release; a target overlay listed twice, unresolved, not an `overlay` profile, naming another family or release, or repeating another overlay's extension identity; a blocked profile composition, such as a cycle or a base chain with no root; a target selected twice; `not_evidenced`; and `extension_catalog_target_mismatch` | the owner | the Gate 1 of the phase that restores it |
| Version selection, starting with root overrides and then minimal version selection, when independent publishers' version or layout differences block a named project even after repinning | the owner | `0.3.0`'s Gate 1 |
| Version ranges, a version index and constraint solving once a package index exists | the owner | the Gate 1 that opens an index |
| A derived and verified lock file, recording locations and its use by fetch, when version selection opens or a named consumer needs a whole-graph record across a boundary | the owner | the Gate 1 that opens version selection, otherwise `0.3.0`'s Gate 1 |
| Two versions of one package once `package:` targets can name versions or aliases | the owner | `0.3.0`'s Gate 1 |
| A shared store outside the root or wider fetch placement once module paths can identify their packages | the owner | `0.3.0`'s Gate 1 |
| Pinning catalogs and capability profiles as managed assets when evaluation of `[capability_environment]` returns | the phase that restores evaluation | that phase's Gate 1 |
| Proxies, credentials, other schemes, system roots, HTTP/2 and redirects on a host that requires them | the owner | `0.3.0`'s Gate 1 |
| Source address filtering after an internal host is reached or a user requests it | the owner | `0.3.0`'s Gate 1 |
| A response-parser fuzz harness after a defect outside the current vectors | the lead | the next Gate 1 after the defect |
| Windows fetch after a reviewed handle-relative writer, macOS and Linux aarch64 command receipts | the lead | `0.3.0`'s Gate 1 |
| Signing, revocation, yanking and publisher identity if an index opens, publishers multiply or a pin is substituted | the owner | `0.3.0`'s Gate 1 |
| Release attestation and Trusted Publishing if the owner reopens PL.153 (3) or a consumer needs them | the owner | `0.3.0`'s Gate 1 |
| Bundle signing and Arrow IPC frame trust | execution | the first Gate 1 where these cross a trust boundary |
| Persistent cache keys over packages | tentative Phase91 | Phase91's Gate 1 |

PC and PC2 closed with their
[completion audit](package-compilation/completion-audit.md) after
`0.2.5`'s publication. Its handoff keeps the owners and latest points
above and lists the public surfaces to keep,
reshape or retire before the first stable release.

### Tests and maintenance

Batch 2 (M11–M16), one maintenance batch after the `v0.2.1` tag that
`v0.2.1` does not carry, completed the third whole-tree test pass and the
CI scheduler fix for module fixtures built in several shards (F3), under the
[CI workload governance](architecture/ci-workload-governance-v1.md)
(PL.40, D14; PL.49). The pass left three items to later owners (PL.49),
and one remains: the naming exception of
`tests/_pietto_mysql_native_prepared.py` waits until a line refreezes the
qualification packages that name it, the nested work package or a later
one, since MC refreezes none of them (MC.13). MC settled the surviving
mutants of Phase77 S12's allowlisted guards in `src/pietto/_project` with
the repeated MySQL cell derivation ([MC completion
audit](mysql-catchup/completion-audit.md#pl49s-two-items)), and the pure
verifier fidelity repair (PL.20, D77.54) settled those in the pure reader,
as the
[Slice14 contract](spec/phase66-slice14-private-emission-observation-process-integration-v1.md#coverage)
records. With [P17](phases/phase-81/route.md#p17-record),
`import pietto.execution` loads only its access, input, premise and limit
classes, and each other name imports its owner when first read (PL.40,
D15). Each completion audit records the Gate 2 duration.

### Deferred subjects

Each subject has an owner and a latest decision point; none is scheduled
before its owner's Gate 1 takes it.

| Subject | Owner and latest point |
| --- | --- |
| Grouping extensions (ROLLUP, CUBE, GROUPING SETS) | the aggregation semantic owner, at a named use case (J8); refused at the Phase82 freeze, as the [support matrix](spec/support-matrix-v1.md#refusals) lists them |
| Automatic fan-out repair or reaggregation of plain aggregates, and a public aggregate state | the joined-aggregation and aggregation semantic owners, at the first Gate 1 that admits one or at a consumer; refused at the Phase82 freeze, as the [support matrix](spec/support-matrix-v1.md#refusals) lists them |
| PostgreSQL extension functions; the function/plugin SPI and user-written table functions | a Gate 1 with a named use case (D76.11); not supported at the Phase82 freeze, as the [support matrix](spec/support-matrix-v1.md#refusals) lists them |
| A new built-in table function | the first Gate 1 that names a case (D74.12); refused at the Phase82 freeze, as the [support matrix](spec/support-matrix-v1.md#refusals) lists it |
| Database-native array and JSON columns; the `postgres_adbc` nested route | unscheduled; not supported at the Phase82 freeze, as the [support matrix](spec/support-matrix-v1.md#refusals) lists them (D76.11, D80.06, PL.39) |
| MySQL nested output and `JSON_TABLE` | the separate nested work package, at its own Gate 1 (D71.05, D77.32) |
| pandas and Polars nesting; the Arrow data-analysis example; `compile_queries(...)`; `round` of a `Float` with digits | the owner's answer of 2026-11-15 to the lead's `0.2.1` plan, and for the example the lead's ruling under the owner's later instruction that day (J25, D75.03, D76.05, D80.06, PL.39): one level of nesting to the interop relief (PL.47, which revises PL.39 for that level), and other nesting to a Gate 1 after the nested work package that took Phase77 S24 (D77.32), which admits it before the Phase82 freeze or leaves it refused by the `pietto.interop` ledger row; `compile_queries(...)` after the forged-compiled trust decision, which PL.70 took, at the latest the Phase82 freeze; `round` to its Phase82 freeze ledger row; and the example, whose inputs Phase79 B1 and Phase80 S02 deliver, is delivered by the `0.2.1` interop guidance in [An Arrow table through DuckDB](interop.md#an-arrow-table-through-duckdb) |
| Geospatial adapters: points, GeoArrow or WKB, GeoPandas and CRS | the owner, at a named use case, with a Bytes or geometry carrier for WKB or GeoArrow and a CRS stated as a declared fact, never inferred from values; at the latest the next breaking release's Gate 1 (PL.161 (4)) |
| RDKit adapters: molecules from SMILES, Mol blocks, InChI and fingerprints | the owner, at a named use case and the owner's acceptance that RDKit's in-process C++ parsing may crash unpredictably and its logs may write the source text to stderr; at the latest the next breaking release's Gate 1 (PL.161 (4)) |
| Device frameworks: GPU arrays, a DLPack or Arrow C Device export | the owner, at a named use case, with a GPU qualification host that the owner names, a device lifecycle contract and a reviewed FFI site; at the latest the next breaking release's Gate 1 (PL.161 (4)) |
| `pietto.interop`'s data through the Arrow PyCapsule interface without PyArrow, which PL.138 (2) leaves for later | the owner, when a named library wants the data without PyArrow; at the latest the next breaking release's Gate 1 (PL.138 (2); the lead's reading at Phase86's Gate 1) |
| pydata/sparse, Binsparse and n-dimensional sparse arrays | the lead, at the first Gate 1 that names a consumer |
| Nested fuzz and high-intensity differential work; a readability benchmark | Phase81 (J25); its compile-time benchmark is delivered ([P08 record](phases/phase-81/route.md#p08-record)) |
| The nested public format | frozen at the Phase82 freeze (`FREEZE_CURRENT`), by its [ledger](#phase82-freeze-ledger) row |
| Multi-level collections and the refused nested combinations; a capture let that reads another capture let | the NestedRelation semantic owner and the ProjectSQLPlan owner; the scope and capture semantic owner; each at its first admission Gate 1 |
| Nested `==`, ORDER BY and set-operation dedup, kept refused (D73.06) | the nested-value semantic owner, at the first Gate 1 that admits one |
| Child-level recovery, R2 and nested sink effects | a later execution and recovery owner, after a durable coordinate, effect and ACK contract |
| Decorrelation, CSE and every other rewrite; the scalar-function effect catalog (D70.06) | Phase88; formal rewrite certification is the tentative Phase93 |
| [Cube export](spec/cube-export-v1.md) beyond alpha, including joins, primary keys and time-zone handling | the owner at `0.3.0`'s Gate 1, requalification by the lead at Cube Core 1.9 GA |
| Cube export to other dialects, JSON or Python on a named request | export owner at `0.3.0`'s Gate 1 |
| Statistics, join ordering and new rewrite premises | [Phase88 follow-up](phases/phase-88/route.md#deferrals) under separate decisions |
| dbt export beyond its alpha ([dbt export](spec/dbt-export-v1.md)): `ref()` between models, a key outside the output, `uuid` columns, MySQL and SQLite, JSON or a Python API, a macOS writer | the export owner, each with the trigger of Phase84's deferral rows |
| Wildcard imports, `constraint` and `derive` exports, qualified calls | the module owner, until a Gate 1 admits one (D74.12) |
| Conversions other than `Float(value)` and `Text(value)` of an `Int` | their later owner; unscheduled |
| SQL-to-Pietto conversion | the limited [offline trial](phases/phase-105/route.md) and proposed follow-up below |
| SQLite RIGHT, FULL, CROSS and asof JOINs, a JOIN to a query or relation `let`, other `on` forms, `Float` keys, relationship matches, single-match obligations and `any` and `not any` reads; `qualify`, `lag`, `lead`, `ntile`, the value functions, `percent_rank`, `cume_dist`, a window `avg`, named windows, windows over grouped or joined rows, a window `sum` in another frame and `count()` with no partition or order key in a frame other than the default | a later SQLite Gate 1 with a use case; each untaken one a Phase82 freeze input (D78.14; [second tier record](phases/phase-78/route.md#b2-second-tier-record)) |
| SQLite run-time guarded and `Float` arithmetic, `/` and `%`, and arithmetic that reads a parameter; arithmetic in `having`, SQLite emission of arithmetic arguments to `min` or `max`, and `abs` in an aggregate's argument; `Text` that holds NUL; SQLite bundles, saved results, relay, jobs and R2; other SQLite builds and platforms; the SQLite capability-facts profile | a later Gate 1 with a use case for the arithmetic; the owner for what `check` refuses, since opening it changes the `check` that every target shares (D78.15 (1), P5 of the [second tier stops](phases/phase-78/route.md#b2-second-tier-order-and-stop-points)); a later SQLite execution Gate 1 for NUL; the later execution and recovery owners; the Phase82 support matrix, where each is not qualified; the editor capability-facts Gate 1; each untaken one a Phase82 freeze input ([B2 deferred owners](phases/phase-78/route.md#b2-deferred-owners)) |
| The MySQL project `sum(Int)` forms that MC did not open | no target: an approved exception listed under J12 (3) in each release, and the Phase82 freeze ledger's MC.10 row (D77.76, MC.10; [MC completion audit](mysql-catchup/completion-audit.md#handoff)) |
| The E4B `count`s that M1-4's fix leaves refused on MySQL: one under any other WHERE (`where x + w > 0.0`, `where id > 1`), beside an aggregate other than such a `count` (`count()`, `max(y)`) or a `let`, ordered, under HAVING, of a `let` name, a `count_distinct` and a composition, and under `bind_safe_literals` any such `count` under a WHERE | no target: kept refused and stated (owner, 2026-12-03; PL.130 (4), PL.132; [E4B's cells](language.md#mysql-float-wider-cells)) |
| Every other position of PostgreSQL's E4 on MySQL, outside E4B's positions, such as two levels of nesting, `/` or an aggregate other than `count` of an operation, a `*` beside a header parameter or `Float` arithmetic in a JOIN `on` | no target (MC.04, MC.10, PL.68, PL.76) |
| Three MySQL project forms that PostgreSQL emits: an `Int` `/` by an `Int` literal of magnitude 2 or more over any dividend that MySQL admits, beyond the [R08 cell](language.md#expressions) (sound, since such a quotient's magnitude is at most 2**62; which proofs count is the lead's choice under D77.31; a `my_bigint` product is refused before its division, PIE-B1002); an `Int` `sum` window through the guarded `SUM` (`avg` needs frames that do not slide or a `windowing_use_high_precision` premise); and `string_agg` through `GROUP_CONCAT`, with a length guard or a stated `group_concat_max_len` premise (D77.23) | candidates that the lead's MC2 draft lists for the owner to name or leave at MC2's Gate 1 (PL.98 (1)); refused until then, as [capabilities](capabilities.md) states (D74.09) |
| The MySQL order of a key computed from enum values, a `nullif`, a `coalesce` or a conditional, which sorts by label text where an enum field over an `ENUM` column sorts by declaration order, and the MySQL comparison of enum values, which compares label text where PostgreSQL compares declaration order ([Sources and relations](language.md#sources-and-relations)) | the MySQL emission owner, at a Gate 1 after the Phase82 freeze; known limitations until then (owner for a `nullif` and for a comparison, the lead's reading for a `coalesce` and a conditional, 2026-12-04; PL.133 (3), (4), (5)) |
| A selective emission batch: any N named owners in one `compile_all_sql` or `emit-sql --project --all` call, beside today's exact AND filter of `module`, `kind` and `name` (one preparation per call, [Python compile API](spec/python-compile-api-v1.md)). The [project session](spec/python-compile-api-v1.md#incremental-parsing) shares only local syntax across calls | the compile API owner, at the first Gate 1 with a named user, at the latest `0.3.0`'s Gate 1 (PL.161 (9), EXT-1 A); Phase88's keyword-only arguments on the same calls (P88-3) leave room for it and do not decide it |

## Phase82 freeze ledger

Phase82 rules on each row; it does not collect them anew. From Phase76 on,
each completion audit adds the freeze inputs of its phase here. On
2026-11-26 the owner approved as proposed the disposition of each row in
the lead's plan for Phase81–90, which Phase82's Gate 1 records (PL.99
(2)).

| Subject | Ruling Phase82 makes | Recorded by |
| --- | --- | --- |
| `pietto.compiler` (the Python compile API) | freezes (owner, 2026-11-07) | D75.02 |
| `pietto.project-relation-columns.v1`, with the kinds `type_alias` and `unknown` and the `module` field of type objects | freezes (owner, 2026-11-07) | D75.01 (owner answer B1-1, 2026-11-07) |
| The `fmt` output, its layout items (the gaps between the tokens of a line, a head comment paragraph attached to the first declaration), a line width, options and a JSON output | frozen (`FREEZE_CURRENT`) after α2 normalized the gaps inside a line and the head comment paragraph (PL.101 (3), PL.126 (2)), with the layout that [formatting source](language.md#formatting-source) describes; a line width, options and a JSON output stay outside the frozen surface | D75.05, D75.14, PL.101 |
| `pietto lsp`, editor partial analysis and the five editor-only messages; whether `pietto.cli.main(argv)` is a documented entry point | the diagnostic protocol frozen (`FREEZE_CURRENT`); partial analysis and the five editor-only messages kept alpha (`KEPT_ALPHA`) under the clause of [LSP diagnostics v1](spec/lsp-diagnostics-v1.md#stability), the messages in the [catalog](spec/diagnostics.md#editor-only-messages) without PIE codes (M3-2); `pietto.cli.main(argv)` a documented entry point (PL.99 (4), [editor support](editor-lsp.md)) | D75.09–D75.12, Phase76 handoff, PL.99 |
| The E-C alpha surfaces of `pietto lsp` (formatting of the open buffer, workspace symbols, import-path document links, completion from the static vocabulary and the open buffer's identifiers, and the hover and definition facts of LSP editor facts v1); the VS Code extension's use of `pietto.cli.main(argv)` to start the server | kept alpha (`KEPT_ALPHA`) under the clauses of [LSP editor facts v1](spec/lsp-editor-facts-v1.md#stability) and [editor support](editor-lsp.md) (M3-2); the extension starts the server through `pietto.cli.main(argv)`, as the row above decides | ED.03, ED.09, ED.11 |
| `pietto.sql.emit_postgres_sql` | frozen (`FREEZE_CURRENT`) with the names along its path, `pietto.parser_api.parse_source`, `pietto.semantic.analyze`, `pietto.ir.build_ir` and the attributes that the path reads ([compatibility policy](spec/compatibility-policy-v1.md#python-surface-and-module-boundary); PL.120 (7), PL.131 (a)) | owner, 2026-11-07 |
| `pietto.interop`: its five adapters (six functions), the D80.03 admission table as the interop relief widened it ([Field admission](interop.md#field-admission): a `UUID` as its 16 bytes in pandas and Polars, `decimal256` in pandas only, one level of nesting in both, a nullable `Float` in `to_numpy` and nullable `Int` and `Float` fields in the plots as NaN, and `Float` values in `to_scipy_csr`), with nested fields beyond its one level refused, the D80.04 exception order, and the five `interop-*` extras with their pins | frozen (`FREEZE_CURRENT`): the six functions, their admission table and exception order as [Python interoperability](interop.md) states them, an extra's pin moving only after requalification (PL.120 (5)); nested fields beyond one level refused (`EXPLICITLY_UNSUPPORTED`) | D80.02–D80.06, D80.08, D80.09, AD80.01, PL.47, PL.53; [Phase80 audit](phases/phase-80/completion-audit.md) |
| The header rule and its tokens retained by Phase76 | decided (PL.101 (4)): removed under the migration/hint compatibility contract, with `migrate` and the PIE-P1000 hints equal to their bytes just before the removal | D75.06, D76.12, PL.101; [Phase76 audit](phases/phase-76/completion-audit.md) |
| The nested public format; grouping extensions, automatic fan-out repair and a public aggregate state | the nested Arrow format frozen (`FREEZE_CURRENT`); MySQL nesting, grouping extensions, automatic fan-out repair and a public aggregate state refused at the freeze (`EXPLICITLY_UNSUPPORTED`). Q15 subsequently opened [explicit measures](language.md#models-paths-and-measures). [Plain aggregates](spec/support-matrix-v1.md#refusals) retain their fan-out check. | Phase71 route, Phase74 handoff, [Q15](decisions.md#models-what-a-declaration-means-2026-12-21) |
| `def` and `relationship` items in PACKAGE_ROOT modules; a built-in table function | for the `def` and `relationship` items, decided (PL.98 (2), SW-07): kept refused through the switch `0.2.4` and opened in `0.2.5` (PL.152 (1)) by [package compilation](#package-compilation-pc) (PC), a compatible opening (PL.100 (v)); for a built-in table function other than `generate_series(Int, Int, Int)`, kept refused (`EXPLICITLY_UNSUPPORTED`): PIE-S2373 in projects and PIE-S2352 in single files (Phase82 P03 refusal checks) | D74.07, D74.12, PL.98, SW-07, PC.01 |
| PostgreSQL extension functions, the function/plugin SPI, user-written table functions, database-native array and JSON columns, the `postgres_adbc` nested route | the Phase82 support matrix lists each one no Gate 1 took as not supported | D76.11, D80.06, PL.51 |
| SQLite `matches(...)`, `Decimal` division and `avg`, and `round` of a `Float` with digits | Target-specific refusals (`EXPLICITLY_UNSUPPORTED`) in the [support matrix](spec/support-matrix-v1.md#refusals). PostgreSQL, MySQL and DuckDB projects use their native regular expression rules. | D76.03, D76.05, D80.06 |
| The PostgreSQL TLS profile of `PostgresAccess.ca_file` | a support-matrix row | D76.07 |
| Single files and projects | frozen (`FREEZE_CURRENT`) and checked: [language.md](language.md#single-files-and-projects) states the rule that single files open project-only forms one at a time, DISTINCT first, with no promise that they stay a subset of projects, and a single file's `select distinct:` is PIE-S2334 (Phase82 P03 refusal checks) | owner, 2026-11-07 |
| Bundles and saved jobs across versions; an upgrade-impact tool | decided (PL.101 (1)): the Phase82 compatibility and migration policy keeps them bound to the exact installed code, so that one from other code is refused rather than misread, a bundle with PIE-R1005 and a saved job with PIE-R1009 by every call but `inspect_job`, today with the detail `job_code_mismatch`, provided every process that imported Pietto restarts after the installed code changes, as the policy's [bundles and saved jobs](spec/compatibility-policy-v1.md#bundles-and-saved-jobs) states; there is no migration and no upgrade-impact tool before the freeze, and no promise that a version's bundle or job loads on every supported installation of it; what freezes is that refusal rather than a misreading: the identity on which it rests, today the bytes of every installed Pietto and ANTLR runtime `.py` file, is an implementation detail that a later release may compute otherwise (PL.109 (6)) | D76.13, Phase76 reminder 7, PL.51, PL.101, PL.109, PL.131 |
| Nullability v2 | frozen at the v1 rules; v2 is a breaking item for the next breaking release after `0.3.0` (PL.69, PL.117) | D73.13, owner, 2026-11-07, PL.50, PL.51, PL.69, PL.117 |
| The CPython matrix and the Windows claim | a support-matrix row (`SUPPORT_MATRIX_ROW`) as Phase81 measured it: Linux x86-64 on CPython 3.12, 3.13 and 3.14, Windows x86-64 compile-only on 3.12 and 3.13, macOS not verified ([support matrix](spec/support-matrix-v1.md#interpreters-and-platforms)) | owner, 2026-11-07 |
| The release notes' history before the freeze, which keeps its file layout until then | archived (`ARCHIVED`): the notes of `0.1.2` to `0.2.2` moved verbatim, with every heading and anchor, into the [archive](release-notes-archive.md) (Phase82 P09) | PL.40 (D10), PL.51 |
| Compiled replay and live analysis give different JOIN key and grain facts for equal SQL bytes | decided (PL.61): live semantic analysis is the only authority, and adapters read the facts only from the verified plan; JF's J2 aligned the compiled replay with the same law, PL.113's root fix keyed a grouped query by its GROUP BY items, JF closed with J3 (PL.118), C2b added the proofs that the owner asked for on 2026-12-02 and the widening of `key_matches` (PL.129), and Phase82 audits the closed decision | Phase74 handoff, Phase76 reminder 8, PL.61, PL.62, PL.113, PL.118, PL.129 |
| A forged compiled aggregate whose argument reads a `let:` name in a form that `compile_query` refuses for that aggregate, such as `sum(t)` with `let t = value % 2`, loads with consistent SQL | fixed: `load_bundle` refuses such a bundle (`PIE-R1004`): the compiled replay and its semantic verifier judge a `let:` name that is a whole aggregate argument by the value it holds, except under `min` and `max`, which read it as a field, judge one inside an aggregate argument by the value written in place (PL.48 (1); the bundle of `sum(d + 1)` after `let d = id * 2` loads, and the one edited to `id % 2` is refused), refuse a computed `let:` value as an aggregate `order by` key, or in the test or the summed field of a conditional count or sum and the test of `any` or `all` over a group, and read a window's value only from a field; a `let:` name that only renames a field reads as that field, so an edited bundle that reads one where `compile_query` refuses the name, such as `median(d)` with `let d = value`, loads as a known equivalence of the field form, `median(value)`, with equivalent SQL; Phase82 audits the closed row | Phase74 handoff, Phase76 reminder 8, PL.70 |
| The VS Code extension's sync script imports the generated lexer and parser from `pietto.generated` and two functions from `pietto.indentation`, modules that no public contract names | decided (PL.99 (4), PL.109 (7)): a limited tool contract names only what the script reads, and the other modules are internal; the contract lasts only until the switch and is bound to the implementation, and the switch, `0.2.4` (PL.152 (1)), retires it with `pietto.generated`, `pietto.indentation` and `parser_api`'s AST objects, after which the script reads a vocabulary export | PL.38, PL.44, PL.99, PL.109, PL.152 |
| The fixed civil `Timestamp` meaning of a `now()` output; the statement time that R2 records and `recover` binds | frozen (`FREEZE_CURRENT`) with the result contract and R2's alpha clause, whose fixed side keeps one UTC statement time per generation, read once and bound by every page (Phase82 P08 record, M3-4) | D77.42, D77.49; [Phase77 audit](phases/phase-77/completion-audit.md) |
| MySQL R2 refuses every form that `0.1.11` refused (`recovery_form_not_admitted`, by rule two) and every paired form (`recovery_paired_form_not_admitted`) | a support-matrix row (`SUPPORT_MATRIX_ROW`) with the refusals as they stand, since D19 qualified nothing (PL.106); the [support matrix](spec/support-matrix-v1.md#refusals) lists them | D77.46, D77.67, D77.68 |
| MySQL qualification of ASOF next to FULL in a single file and recovery for historical project forms | The [support matrix](spec/support-matrix-v1.md#mysql-paired-forms) lists the paired forms (`SUPPORT_MATRIX_ROW`). Project SQL emission checks expression and result facts. | D77.36 and [dialect coverage](decisions.md#dialect-coverage-before-phase91) |
| SQLite SQL and the `sqlite_file` route: single-file `emit-sql FILE --dialect sqlite` with the successful CLI JSON v1 `dialect` value `"sqlite"`, the PIE-B1000 SQLite reasons, the declared premises and `Bool` literals written `1` or `0`; the `sqlite.table("name")` spelling with its PIE-S2306 texts; the project dialect `sqlite` with the contract target `{"family": "sqlite", "release": "3.53.1"}`, the `main` namespace, the scan `"relation_rows"` and the storage kinds, the compile refusals and their order with their details and suggestions, and the first tier's forms with their SQL spellings (`COLLATE BINARY`, the NULLS clauses, `AVG(CAST(x AS REAL))`, the one-sided `sum`) and the second tier's (range-proved `Int` arithmetic with `ABS(x)` and a negative `Int` literal written signed, windows over one source read written inline as `OVER (...)` with their frames, and INNER and LEFT equality JOINs of sources with the aliases `s0` to `sN` and `COLLATE BINARY` at each `Text` key); `compile_query(dialect="sqlite")` and `execute(route="sqlite_file")` with `SQLiteFileInput` and `premise=None`, its defences and its value and integrity check on each source table a statement reads, the bounded read of a statement that joins sources, the check of declared `unique(...)` keys before a joined aggregate, the authorizer's ranking functions, the limits of 128 MiB, 1,048,576 rows per source table and `limits.seconds`, the side files of a WAL file's read, and its detail words, `engine_call_failed:<n>` and `int_overflow` among them | the emission frozen (`FREEZE_CURRENT`); the `sqlite_file` route kept alpha (`KEPT_ALPHA`) under the clause of [SQLite project mode](spec/sqlite-project-v1.md#status) (M3-3); B2's deferred forms and D78.15 (1)'s three kinds refused (`EXPLICITLY_UNSUPPORTED`); the [support matrix](spec/support-matrix-v1.md) lists the qualified SQLite build on Linux x86-64 under CPython 3.13.13 and 3.12.13 and every other build and platform as not qualified | D78.01–D78.04, D78.12, D78.14–D78.17, PL.47, PL.54, PL.59, PL.64; Phase78 B1 closeout; [Phase78 audit](phases/phase-78/completion-audit.md); [second tier record](phases/phase-78/route.md#b2-second-tier-record) |
| The DuckDB Arrow route: the `duckdb.arrow("key")` spelling with its PIE-S2306 texts, the project dialect `duckdb`, the contract target `{"family": "duckdb", "release": "2.0.1"}` with `scan` `"arrow_registration"`, the `arrow` namespace and the `arrow_*` storage kinds, the DuckDB compile refusals and their order with B2's details and suggestions, B2's forms (grouping with `count`, `sum`, `min` and `max`, `having`, `order by` with its NULLS clauses, the static `limit`, and predicates over literals and parameters of four types) and the second tier's (`Date`, `Timestamp` and `Decimal(p, s)` fields with `p` at most 38 and their `arrow_date32`, `arrow_timestamp_us` and `arrow_decimal128` storages, `Int` arithmetic by range proof and `Float` arithmetic with its overflow and underflow checks in the final projection, and `inner` and `left` equality JOINs, one source read twice included) with their SQL spellings and `physical_type` values, `execute(route="duckdb_arrow")` with a `DuckDBArrowInput` or a tuple of them and `premise=None`, the capture limits of 1,048,576 rows per input and 256 MiB of the selected columns over all inputs with their check order and the declared key check, the reading of every result in batches with its charge and `transaction`, the session settings with the 1 GiB `memory_limit` and the `default_collation` read-back, the detail words and the `execute-duckdb` extra | as the SQLite row, with `2.0.1` as the target: the emission frozen (`FREEZE_CURRENT`), the `duckdb_arrow` route kept alpha (`KEPT_ALPHA`) under the clause of the [DuckDB Arrow route](spec/duckdb-arrow-route-v1.md#status) (M3-3) and T2's audited refusals refused (`EXPLICITLY_UNSUPPORTED`); the [support matrix](spec/support-matrix-v1.md) lists `duckdb` `2.0.1` with `pyarrow` `26.0.1` on the qualified platforms and every other release and platform as not qualified | D79.01–D79.15, D79.17–D79.30, D79.32, AD79.01, PL.47, PL.50, PL.92; [Phase79 B1 audit](phases/phase-79/completion-audit.md), [B2 audit](phases/phase-79/b2-completion-audit.md), [Phase79 completion audit](phases/phase-79/t2-completion-audit.md) |
| `RequestRejected` also carries the PIE-R2xxx refusals of the checks that `execute()` runs itself (`PIE-R2003` on `mysql_rows` and `postgres_adbc`, `PIE-R2001` and `PIE-R2002` of the loaded PyArrow on `duckdb_arrow`, `PIE-R2002` `engine_build_mismatch` on `sqlite_file`), and the PIE-R1004 width refusal (`LIMIT`) covers only the PostgreSQL and MySQL routes | frozen (`FREEZE_CURRENT`) with the execution error classes ([Errors](execution.md#errors), [diagnostics](spec/diagnostics.md)) | D79.11; [Phase79 B1 audit](phases/phase-79/completion-audit.md) |
| The MySQL project `sum(Int)` forms that the MySQL catch-up work package MC did not open, and the E4 forms that neither E4's narrow cell nor E4B opens, `Float` arithmetic in a JOIN `on` (PL.68) and a `*` beside a header parameter (PL.76) among them | the support matrix states MySQL as unsupported for each, or gives it a target after the freeze | MC.10, PL.68, PL.76; [MC completion audit](mysql-catchup/completion-audit.md#handoff) |
| Whether PostgreSQL fails a statement over an out-of-range `Float` value that the plan may leave uncomputed, as in the shapes that E4B keeps refused because the plan fixes their computed rows (a `let` that a WHERE beside it does not read, a comparison beside another WHERE condition): the [`Float` law](language.md#float-values) does not say, while the `Int` law says that whether and when such a statement fails depends on the plan ([Aggregates and grouping](language.md#aggregates-and-grouping)) | decided (PL.101 (5)): the `Float` law's PostgreSQL side is documented as the `Int` law is written, with no change of behavior; an uncertainty of `main`, not an observed defect | PL.75 (2), PL.101; [MC completion audit](mysql-catchup/completion-audit.md#e4b) |
| What the PostgreSQL and MySQL deployment premises verify, and whether they do so by default | decided and built: by default each attempt checks in the catalog the facts that its statement relies on; [`verify`](execution.md#declared-key-verification) also reads the data or trusts the declarations | PL.101, PL.109, PL.117, PL.152, PL.161 (5) |
| Statements that the emitted SQL keeps an authored form or order, such as a correlated read never rewritten to a JOIN or decorrelated, `not in` never an ANTI JOIN, and the authored JOIN order | frozen for the default compile; an explicitly enabled compile-time optimizer option may emit a form proven equivalent to the authored one that `language.md` lists for that option, while results, diagnostics, types, nullability and the errors a statement can raise stay as promised | owner, 2026-11-26; PL.102, PL.105 |
| The reference that the Rust stage ports to: the standing in it of diagnostic texts and JSON bytes, and its release, interpreter and environment | decided (PL.109 (5), (6)): the compatibility policy states that the reference compares every output byte for byte, diagnostic texts and JSON bytes included, while what a user may rely on stays as each contract states it; and it states the reference's anchor, interpreter and environment: the freeze release's wheel and sdist by their published SHA-256 values, CPython 3.13.13 and the corpus environment; the in-tree implementation is the daily reference, the freeze release the anchor, and each difference between them a registered repair, addition or opening; a contract clause in CPython's terms reads as byte-identical to the reference release on the reference interpreter; and refusal depths stay outside byte parity until the depth question is answered. These clauses govern only the `0.2.x` line and the stage's own parity target and promise no compatibility across versions before `1.0` (PL.100 (ix)) | PL.100, PL.109, PL.116 |

## Project-mode follow-up

The owner decided in October 2026 to document these project-mode limits first
and implement them later:

- Explain for explicit-module (`schema_version = 2`) projects. Phase75 added
  their relation columns (alpha; see
  [Listing relation columns](project-package.md#listing-relation-columns)).
  Source columns, canonical type names, `Decimal` precision and scale, and
  single-file relations with a JOIN, let, capture or Collect stay with this
  follow-up (D75.14); `schema_version = 4` columns came with PC2 (`0.2.5`).
- Wider project SQL emission. Of the forms that `check --project` accepts
  but `emit-sql --project` refuses, listed in
  [Project SQL emission](project-package.md#project-sql-emission), Phase76
  takes those of D76.02 on PostgreSQL and the Phase77 Gate 1 takes MySQL,
  each form with reviewed SQL and a real-database run. The forms of D76.03
  stay refused, and MySQL FULL JOIN stays an approved non-support.

This remaining cost informs the editor latency budget:

- Measure consumers that request complete functional-dependency indexes
  for many JOIN steps. Sharing the input structure within an analysis
  still leaves each requested index responsible for its own witnesses.

The differences from a single file that the
[0.1.8 release notes](release-notes-archive.md#project-mode-quality-public-alpha-release-notes--018)
list without a refused or failing `where` or `let:`, such as the order of some
diagnostics and the severity of PIE-S2304, have no scheduled home. After a
SELECT error, only independently provable missing ORDER BY keys in simple
queries are covered by the additional project diagnostic.

The other [known limitations of 0.1.7](release-notes-archive.md#known-limitations)
have no scheduled home yet.

## Follow-up after the single-file JOIN demo

The post-0.1.4 stability repair kept two conservative refusal classes: D-11,
the documented sound outer-JOIN aggregate cases, and D-12, the documented
NULL-arithmetic cases that PostgreSQL or MySQL execute correctly. Phase72
restored the cases that its Gate 1 case list accepted (see the
[0.1.9 release notes](release-notes.md)); real fan-out and the cases that list
did not accept stay refused. The remaining relaxation stays with the Pietto
lead, with a full review before any further one. It is not permission to
restore incorrect SQL.

## Tentative later ownership

The remaining owners authorize no implementation on their own. Follow the
[legacy report decision](decisions.md#reviewing-legacy-reports-and-compiler-reuse-december-16-2026)
and [local follow-up](decisions.md#offline-migration-review-december-16-2026).
The next evidence should come from permitted projects with repeatable
inputs and readers. Keep 98 and 99 to check and compile without database
credentials. Database writes, continuous services and automatic deployment
remain outside the current scope.
Use the [review examples](references/legacy-query-review.md) when a report
depends on recursion, multiple providers, policies or side effects.

| Tentative phase | Owner |
| ---: | --- |
| 91 | Extend [session reuse](references/incremental-compilation.md) to edits of a used declaration. Preserve scope, diagnostics and source positions for every reader. Evaluate a versioned representation before sharing partial analyses across processes. |
| 92 | Compare cheaper forms of [shortest distances over tables](language.md#walk-costs), whose time can grow with the square of the reached vertices where a cycle is reachable. Require evidence for equality, termination, engine limits and target verification before adding a form or a vertex type or increasing walk bounds. |
| 93 | Extend the [rewrite proofs](phases/phase-93/route.md) when a new rule or changed premise needs certification. |
| 94 | Validate [provider evidence](phases/phase-94/completion-audit.md) against coordinated snapshots before proposing physical transport. Keep the [synthetic join](../tools/pietto-review/FEDERATION.md#run-a-synthetic-join) separate from live providers. |
| 95 | Extend [change blocks](phases/phase-95/completion-audit.md) with checked target bindings, transaction premises and recovery evidence before considering any execution. |
| 96 | Recheck [reader evidence](phases/phase-96/completion-audit.md) against actual policy versions, grants and revocations for permitted projects. |
| 97 | Use [finite event traces](phases/phase-97/completion-audit.md) to specify recovery, retention and delivery before considering continuous operation. |
| 98 | Check [MCP review](../tools/pietto-review/MCP.md) with additional clients. Evaluate cancellation during compilation while preserving response ordering and the disclosure limits of each grant. |
| 99 | Recheck the [review skill](../skills/pietto-review/SKILL.md) when the CLI workflow changes. |
| 100 | Evaluate [manual proposals](phases/phase-100/completion-audit.md) with operators. Keep publication and deployment decisions separate. |
| 101 | Extend [model rollups](models.md) only where a measure has an exact combination rule across grains. Require explicit evidence for disjointness, missing groups and fan-out. |
| 102 | Assess nested results against reports needing more than one grain. Specify empty, NULL and ordering behavior before adding syntax. |
| 103 | Prioritize missing expressions by blocked reports. Check source versions, target arithmetic, collation and NULL handling against native engines. |
| 104 | Extend the [offline contract comparison](import.md#compare-two-contracts) with evidence from user model tests and reader dependencies. Verify key and nullability assumptions against permitted data. |
| 105 | Measure whole-report effort and incorrect acceptances on held-out dbt and plain SQL repositories before expanding [SQL import](import.md#see-what-converts) to more engine versions, providers or report families. |
| 106 | Result browsing and multi-host presentation |

### Suggested sequence for migration evidence

1. Inventory old SQL, templates and dependencies separately. Record the
   source dialect, version, session settings and unresolved files. Keep a
   pinned parser and use other parsers as independent cross-checks.
2. Include generated SQL from existing tools in the test corpus. Check
   explicit CTE column lists, integer casts, quoted column names and
   positional grouping against their exact types and column order.
   For each report, distinguish parsed structure, bound columns, verified
   assumptions and gaps needing human repair. Preserve the original.
   Report the fraction of whole reports recovered and the time to review
   them, including refusals.
3. Compare original and candidate on permitted snapshots and small
   counterexamples with empty inputs, NULLs, duplicate keys and fan-out.
   Check types, multiplicity and meaningful order. Send general rewrite
   claims to Phase 93. Successful samples alone cannot justify a rule.
4. Recheck dependent files, readers and grants before suggesting a
   replacement. Use the same checks for later refactors and downstream
   dbt or Cube handoffs. Defer broader presentation work until review
   bottlenecks are measured.

Compiler acceptance, private capability facts, backend support, database
installation, public exposure, local graph behavior, remote I/O, solving, and
release operations remain separate authorities. No phase or roadmap row
implicitly grants a tag, release, package publication, signing, or attestation.

Use the current source, tests, retained normative contracts, Git state, and
natural CI as authority. Git history contains completed planning and delivery
history; it is not duplicated as a second current roadmap.
