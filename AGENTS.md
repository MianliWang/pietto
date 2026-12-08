# AGENTS.md

## Pietto

Pietto is a gradual, semantic SQL authoring DSL and compiler. It turns Pietto
source into a parsed AST, semantic facts, immutable IR, and explicitly selected
PostgreSQL, MySQL, DuckDB or SQLite SQL, with CLI text or JSON output.

Pietto is not a database, runtime language, job scheduler, concurrency
framework, transaction manager, runtime query optimizer, web UI, DML executor,
or a way to run arbitrary Python, network, or file I/O from Pietto programs.
Its compile-time optimizer chooses only among SQL forms proven equivalent to
the authored query, from explicit compiler inputs such as a statistics
snapshot; it never connects to, observes, hints or executes a database.

Communicate with users in Chinese by default. Keep code, identifiers, paths,
commands, diagnostics, and commit messages in English.

## Language and product rules

- Use Python-style `:` plus spaces-only indentation. Do not introduce braces
  as block delimiters, tabs, or gratuitous keywords.
- Keep accepted syntax readable and minimal. Unsupported semantics or selected
  backend shapes must fail closed with deterministic diagnostics.
- Preserve parser/AST source locations, semantic identity, complete collections,
  source and authority ordering, multiplicity, and availability. Do not choose
  arbitrary winners for collisions, omissions, grafts, or cycles.
- Preserve public CLI/JSON shapes, diagnostic codes and the locked orders, stable SQL
  output, and, until `0.3.0`, the public PostgreSQL emitter, unless explicitly
  authorized. Until the first stable release no release owes compatibility with
  an earlier one (PL.150): `0.2.3` is a regression oracle, not a contract, and a
  difference from it is a defect only where the answer is wrong, crashes, grows
  without bound, weakens a trust or security check or accepts invalid input;
  record any other difference in the release notes and, on a conformance
  corpus cell, in a register row that the lead approves. PL.150 opens no new
  feature or spelling, which still needs its own authority, and product
  semantics stay USER_DECISION_REQUIRED.
- Treat trusted opened bytes, package/dependency identity, generated artifacts,
  and pinned external actions as trust boundaries. Git detects ordinary edits;
  add a digest only when a real cross-boundary consumer needs content identity.
- Pietto's own crates forbid `unsafe` except at reviewed FFI sites; third-party
  `unsafe` and bundled C/C++ fall under the crate policy, and no document
  claims "100% safe Rust".

## Working rules

- Prefer deletion, existing code, the standard library, and the smallest
  behavior-equivalent change. Fix causal roots rather than sibling symptoms.
- Keep production behavior, parser/AST, semantics, IR, SQL, diagnostics, CLI,
  JSON, package behavior, and generated reproducibility covered by current
  behavior tests. Do not retain historical repository-shape snapshots.
- Reuse compatible test acquisition through existing owners. Complete the
  [phase-end acquisition review](docs/development.md#phase-end-acquisition-consolidation)
  before the final audit-only boundary; retain justified fresh witnesses.
- Place each test by product function in the owner of the deepest product
  layer it observes; a test that drives the CLI belongs to that layer's owner
  unless it asserts the CLI contract itself. Extend the existing owner;
  add an owner only for a new feature or a measured aspect split, named
  `tests/test_<area>_<feature>[_<aspect>].py` (areas: parser, semantic,
  project, ir, plan, sql, cli, results, execution, jobs, release, ci, repo,
  harness). Never add phase-, slice- or interlude-named test files,
  route-lock or completion-audit tests, changed-path or count locks, or
  per-slice version or prose pins. New shared helpers are flat
  `tests/_pietto_<area>_*.py`, and tests do not import test modules; the
  Phase72 whole-tree pass left no phase-named helper or test-to-test import.
  Rust tests live in their crates, and the conformance corpus in
  `tests/conformance/`.
- Do not edit generated parser files by hand. Change the grammar and run the
  documented generation and reproducibility checks. For the hand-written Rust
  parser, `grammar/Pietto.g4` stays the authority: change `.g4` first, then
  the parser; the generated oracle, used only in development and CI, checks
  that they agree.
- Use focused tests and Ruff while implementing. Before a normal Gate 2 seal,
  run the authoritative Python 3.13 validation exactly once, each part on a
  runner whose environment record qualifies for the domains that part executes
  ([validation runner acceptance](docs/development.md#validation-runner-acceptance)).
  Run generated, golden, package, and native checks when their actual input
  closure changes; the native checks (Rust fmt and clippy, the crate graph and
  crate policy, the native wheel, the privacy scan) join that one validation
  whenever `rust/`, the second build entry or the `.py` files the native build
  hashes change ([native validation](docs/development.md#native-validation)).
  Current CI may own independent auxiliary checks as specified by the active
  dispatch. Publication/Git infrastructure needs a depth-one validation.
  Natural CI owns final Python 3.12, 3.13 and 3.14 coverage in two workflows:
  `ci.yml` on each push, and `windows.yml`, its Windows and native 3.13 jobs,
  each day and on each release commit; no runner report stands in for either.

## Decisions and authority

Classify work as follows:

- `USER_DECISION_REQUIRED`: product semantics, public compatibility, durable
  architecture, or high-risk trust/algorithm choices.
- `ARCHITECTURE_DECISION`: a long-lived internal boundary with material
  alternatives; present alternatives and assumptions.
- `IMPLEMENTATION_FREEDOM`: the simplest behavior-equivalent local choice.
- `DERIVED_MECHANICAL`: formatting, stale references, dead imports, and other
  consequences of an approved change.

Do not promote implementation details into user decisions. Every retained
abstraction needs a current caller or invariant.

## Lean Gate v3

- Gate 0: synchronize `main`, verify a clean repository and no active Git
  operation, then freeze the baseline.
- Gate 1: record only substantive decisions; no historical authority dump.
- Gate 2: implement the minimum change, run focused checks, review the complete
  finding set, consolidate repairs by root cause, run appropriate final
  validation, and seal the Git tree. Slice dispatches own cumulative repair
  budgets. Closed Phase68 S01–S20, C01, post-Phase68 performance interlude and
  parallelism interlude counts stay closed. Diagnosed in-scope repairs and
  qualified mechanical reader-reserve updates proceed under the active dispatch.
- Gate 3: rebind the baseline, stage exactly the sealed tree, make one ordinary
  commit, fast-forward push, and require natural exact-head CI. A failed head
  is preserved; repair a new child and push it normally. Do not rerun it.
  Ready slices may also publish as one batch: each slice stays one commit, the
  batch's final tree gets the one authoritative validation, one fast-forward
  push publishes the commits together, and natural CI runs only on the batch
  head; commits inside the batch have no CI result of their own and take its
  result.
- Continuous integration: every lane starts from the latest integration head
  and is rebased onto it again before delivery; a batch gets one Gate 2 and
  one natural CI. Output of the Rust sandbox enters `main` only through Gate 2
  and natural CI.
- Each slice writes its release notes as a fragment in `docs/release-notes.d/`;
  the release commit assembles the fragments and deletes them. A `0.2.x`
  release commit assembles only `0.2.x` fragments; native-only ones wait in
  `docs/release-notes.d/native/` for `0.3.0`.
- A batch audit is one round focused on cross-slice issues; a second round
  runs only after a medium or worse finding. Each slice keeps its independent
  verification.
- Database campaigns may run up to three PostgreSQL and three MySQL
  containers at the same time; each campaign owns at most one container per
  engine and holds one of that engine's three slot locks.
- A phase keeps only its route, its decisions and its completion audit, which
  ends with the next-phase handoff. The roadmap lists only future work;
  historical phase plans live in Git history.

Default records are a concise decision note when needed, Gate 2 baseline/tree/
validation facts, and Git plus natural CI for Gate 3. Mechanical counts,
paths, formatting, and ordinary hashes do not require new authority.

## Git and runtime safety

- Never commit, push, tag, publish, sign, attest, or trigger external CI unless
  explicitly authorized. Before publication verify `HEAD`, tracked tree,
  staging, remote, and fast-forward status. Outside natural CI, validation jobs
  on runners other than the integration host are explicit external execution
  under the active dispatch; such runners hold no GitHub write credentials or
  model tokens anywhere, keep private keys out of their work directories and
  job environments, and never write the canonical worktree.
- `origin/HEAD` is not publication authority. The published branch and natural
  exact-head CI are.
- Use the installed Ponytail runtime: `FULL` for normal work, `ULTRA` for
  minimization, and `ponytail-review` for a candidate review. Do not copy its
  rules here; Pietto's overrides are the semantic, output, and trust boundaries
  above.

## Current documentation

- [Product architecture](docs/architecture/product-architecture-v1.md): durable
  cross-phase product boundaries and layer ownership.
- [Phase initiation gate](docs/architecture/phase-initiation-gate-v1.md):
  mandatory review contract for new phases.
- [Identity and authority laws](docs/architecture/identity-and-authority-laws-v1.md)
  and [layering and coupling laws](docs/architecture/layering-and-coupling-laws-v1.md):
  durable semantic identity and dependency rules.
- [Product design lessons](docs/references/product-design-lessons-v1.md):
  synthesis of already-reviewed external evidence.
- [Language](docs/language.md): source surface and semantic boundaries.
- [Project and package](docs/project-package.md): projects, modules, packaging,
  trusted loading, and identity.
- [Capabilities](docs/capabilities.md): a hand-kept snapshot of what `check`
  and `emit-sql` do for each feature family by mode and target; not authority.
- [Development](docs/development.md): validation, generated artifacts, and
  Lean Gate v3.
- [Roadmap](docs/roadmap.md): authorized future work.
- [Status](docs/status.md): current lifecycle state; live Git and CI are the
  publication authority.
- Current public contracts, from the freeze release `0.2.3`:
  [CLI JSON v1](docs/spec/cli-json-v1.md),
  [diagnostics](docs/spec/diagnostics.md), [project JSON v2](docs/spec/project-cli-json-v2.md),
  [semantic metadata artifact v1](docs/spec/semantic-metadata-artifact-v1.md),
  [configuration](docs/spec/pietto-config-v1.md),
  [golden fixtures](docs/spec/golden-fixture-policy-v1.md), the
  [relation column view](docs/spec/project-relation-columns-v1.md), the
  [Python compile API](docs/spec/python-compile-api-v1.md),
  [`pietto lsp`](docs/editor-lsp.md), [`pietto.interop`](docs/interop.md),
  the [DuckDB Arrow route](docs/spec/duckdb-arrow-route-v1.md),
  [SQLite project mode](docs/spec/sqlite-project-v1.md),
  [execution](docs/execution.md), [LSP diagnostics v1](docs/spec/lsp-diagnostics-v1.md),
  [LSP editor facts v1](docs/spec/lsp-editor-facts-v1.md),
  [the language](docs/language.md), [projects and packages](docs/project-package.md),
  the [compatibility policy](docs/spec/compatibility-policy-v1.md) and the
  [support matrix](docs/spec/support-matrix-v1.md); every other page is a
  historical record, but for the sections that the policy's
  [Scope](docs/spec/compatibility-policy-v1.md#scope) names and the sentences
  that the [freeze ledger](docs/roadmap.md#phase82-freeze-ledger) names. Kept
  alpha, each under the change clause on its page
  ([alpha surfaces](docs/spec/compatibility-policy-v1.md#alpha-surfaces)):
  the editor features of `pietto lsp`, its partial project analysis with the
  editor-only messages, the `duckdb_arrow` and `sqlite_file` routes,
  saved results, relay, jobs and R2, and the vocabulary file
  `pietto/vocabulary.json` for the editor extension.

## CI workloads and phase planning

- Declare special execution requirements with `ci_workload`; class/family/group/profile
  are separate from placement in `ci/workloads.toml`. Ordinary new tests stay included.
- Preserve independent full collection, exact v2 coverage and managed acquisition
  locality. Health/timing/history are advisory and never filter tests or change CI.
- Follow [CI workload governance](docs/architecture/ci-workload-governance-v1.md)
  for new-test requirements, bounded evidence and reviewed placement changes.
- Phase starts consume applicable [engineering lessons](docs/references/engineering-lessons.md)
  and eligible health; use the macro process and technical checks in the phase-initiation gate.
  Routine phase-end acquisition consolidation does not require a health alert.
  Scheduler/topology/resource-policy maintenance still requires its existing
  evidence and separate authority. Expand only Slices inside the current authorization group.
