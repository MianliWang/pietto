# AGENTS.md

## Pietto

Pietto is a gradual, semantic SQL authoring DSL and compiler. It turns Pietto
source into a parsed AST, semantic facts, immutable IR, and explicitly selected
PostgreSQL, MySQL, DuckDB or SQLite SQL, with CLI text or JSON output.

Pietto supports explicit DML and DDL in file-local `change` blocks. Check
them with the file and emit their SQL only through `emit-change`. Keep their
typed statements separate from read-only query execution. The
compiler and review tools never apply database changes, acquire credentials,
manage transactions or infer permission to execute from a successful check.
Pietto is not a database, runtime language, job scheduler, concurrency
framework, transaction manager, runtime query optimizer, web UI, or a way
to run arbitrary Python, network, or file I/O from Pietto programs.
Its compile-time optimizer chooses only among SQL forms proven equivalent to
the authored query, from explicit compiler inputs such as a statistics
snapshot. It never connects to, observes or executes a database. Only a MySQL
statement may carry an optimizer setting. It may pin a setting for correctness
where a recorded measurement shows a defect. At or above a measured number of
joined relations, it may also use a setting that only shortens planning if a
recorded differential test showed that the rows were the same.

The implementation is the Rust workspace under `rust/`. The Python package in
`src/pietto` is thin glue over the extension module `pietto._native`, and
maturin builds both into one native wheel per platform for CPython 3.13 and
later.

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
- Preserve public CLI/JSON shapes, diagnostic codes and the locked orders, and
  stable SQL output, unless explicitly authorized. Until the first stable
  release no release owes compatibility with an earlier one (PL.150): `0.2.3`
  is a regression oracle, not a contract, and a difference from it is a
  defect only where the answer is wrong, crashes, grows without bound,
  weakens a trust or security check or accepts invalid input; record any
  other difference in the release notes and, on a conformance corpus cell, in
  a register row that the lead approves. PL.150 opens no new feature or
  spelling, which still needs its own authority, and product semantics stay
  USER_DECISION_REQUIRED.
- Treat trusted opened bytes, package/dependency identity, generated artifacts,
  and pinned external actions as trust boundaries. Git detects ordinary edits;
  add a digest only when a real cross-boundary consumer needs content identity.
- A route's optional dependencies are the exact pins of its extra, and extras
  exist only in `pyproject.toml` and the lock. Before its first I/O the route
  checks them as the
  [optional dependency plane](docs/architecture/layering-and-coupling-laws-v1.md#optional-dependency-plane)
  states, or refuses with its dependency code. The compiler, CLI, workspace
  metadata, saved replay, publication and collection need no extra.
- Claim support only as far as the
  [support matrix](docs/spec/support-matrix-v1.md) qualifies it by a receipt;
  a platform whose wheel CI builds and smokes, but which has no receipt, is
  installable and unverified.
- Pietto's own crates forbid `unsafe` except at reviewed FFI sites; third-party
  `unsafe` and bundled C/C++ fall under the crate policy, and no document
  claims "100% safe Rust".

## Rust workspace and Python glue

- Put product logic in a crate. Keep the crate roles, exact registry pins and
  the other rules that `scripts/crate_graph.py` checks: only `pietto-native`
  reaches PyO3, and no test-only `forge-*` feature or dev-only crate reaches
  the wheel.
- `src/pietto` is glue only: the public Python names, the CLI entry, the
  documentation surface of the native classes, and `pietto._extras`, which
  runs each route's pinned-dependency checks in the interpreter. Glue imports
  the standard library and `pietto._native`; PyArrow and a route's pinned
  driver modules load only through `_extras`'s checks or `pietto.interop`'s
  data path. A checkout without the built extension fails closed at import.
  The wheel's RECORD lists no `.py` file outside the glue,
  `pietto._native.code_identity()` answers, and every public entry resolves
  into `pietto._native`.
- maturin is the build back end. A release publishes exactly four
  `cp313-abi3` wheels, for the platforms of the
  [support matrix](docs/spec/support-matrix-v1.md#interpreters-and-platforms),
  with their `SHA256SUMS` and no sdist; changing that set is a public
  compatibility decision.
- `grammar/Pietto.g4` stays the parser authority: change `.g4` first, then
  the hand-written Rust parser in `pietto-syntax`. The Python parser that
  ANTLR generates into `tools/parser_oracle/` is used only in development and
  CI, ships in no package, and is the oracle that checks the two agree.
- Do not edit generated files by hand, among them `tools/parser_oracle/`, the
  Rust parser tables `rust/crates/pietto-diag/src/generated/pietto_parser.rs`,
  `grammar/vocabulary.json` with its packaged copy `src/pietto/vocabulary.json`,
  and `LICENSES/Rust-crates.txt` from `scripts/gen_native_notices.py`.
  Change their input, then run the documented generation and its
  reproducibility check. A file whose comment says its generator retired is
  kept by hand together with the code it mirrors.

## Working rules

- Prefer deletion, existing code, the standard library, and the smallest
  behavior-equivalent change. Fix causal roots rather than sibling symptoms.
- During normal Pietto development, skip further work on any issue already
  reported to the responsible upstream maintainers or vendor. This applies
  to all projects, including MySQL, PostgreSQL and `psql`, SQLite and DuckDB.
  The owner's confirmation or an existing submission record is enough.
  When needed, match the trigger and observed result against `reported` in
  `scripts/server_faults.toml` or other available reports. A draft or a shared
  error code alone is insufficient. Continue the original task without
  reproducing, investigating or reporting the issue again while awaiting
  an upstream fix. Keep regression checks enabled and flag new Pietto failures.
- New Rust production modules and each cleaned-up scope deny
  `clippy::panic`, `clippy::unwrap_used` and `clippy::expect_used`.
  Return typed failures for invalid input or missing evidence. Keep narrow
  foreign-function boundaries and explain any unavoidable internal invariant.
  Do not replace a failure with a default value to silence a lint.
- Keep production behavior, parser/AST, semantics, IR, SQL, diagnostics, CLI,
  JSON, package behavior, and generated reproducibility covered by current
  behavior tests. Do not retain historical repository-shape snapshots.
- Python tests run against the installed wheel, but for a test of a checkout
  without the extension, and test behavior through Pietto's public names and
  commands, or through `pietto._native` and the glue where a check needs them;
  test in its crate any behavior that none of them reaches. Rust tests live
  in their crates, and the conformance corpus in `tests/conformance/`.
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
  `tests/_pietto_<area>_*.py`, and tests do not import test modules.
- For every behavior change, trace it from its owner to all affected consumers.
  Include an independent negative case, update the relevant examples and
  support claims, and record evidence or explain why a surface is unaffected.
  Run [`make precommit`](docs/development.md#before-committing) locally on
  the final candidate before committing a slice or batch. Repeat after
  repairs. This check complements Gate 2 and natural CI.
- Use focused tests, Ruff, `cargo fmt` and `cargo clippy` while implementing.
  Before a normal Gate 2 seal, run the authoritative Python 3.13 validation
  exactly once on the candidate's wheel
  ([native validation](docs/development.md#native-validation)), each part on a
  runner whose environment
  record qualifies for the domains that part executes
  ([validation runner acceptance](docs/development.md#validation-runner-acceptance));
  a remote part installs that same wheel, bound by its SHA-256.
- Run generated, golden, and package checks when their actual input closure
  changes. The other native checks (Rust fmt and clippy, the crate graph and
  crate policy, the parser oracle and tables, the vendored DuckDB check, the
  privacy scan and the full-corpus comparison) join that one validation
  whenever their input closure changes: `rust/`; the build back end and the
  build configuration that
  [native validation](docs/development.md#native-validation) lists; the glue
  `.py` files the build hashes; `grammar/Pietto.g4` and `tools/parser_oracle/`;
  the checks' own tools; the divergence register; and the database servers'
  pins, `tests/phase66_target_pins.json`.
- Current CI may own independent auxiliary checks as specified by the active
  dispatch. Publication/Git infrastructure needs a depth-one validation.
- Natural CI owns final Python 3.13 and 3.14 coverage in two workflows, each
  Python job on a wheel built from the commit: `ci.yml` on each push, and
  `windows.yml`, with its own Windows wheel and macOS's native jobs, each day
  and on each release commit; no runner report stands in for either.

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
  budgets. Diagnosed in-scope repairs and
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
  the release commit assembles the fragments and deletes them.
- A batch audit is one round focused on cross-slice issues; a second round
  runs only after a medium or worse finding. Each slice keeps its independent
  verification.
- Database campaigns may run up to six PostgreSQL and six MySQL containers at
  the same time on the integration host; each campaign owns at most one
  container per engine and holds one of that engine's six slot locks.
  Development campaigns may also run on the owner's cluster, with up to 48
  servers of each engine there; they are never Gate 2 or CI evidence.
- A phase keeps only its route, its decisions and its completion audit, which
  ends with the next-phase handoff. The roadmap lists only future work;
  historical phase plans live in Git history.

Default records are a concise decision note when needed, Gate 2 baseline/tree/
validation facts, and Git plus natural CI for Gate 3. Mechanical counts,
paths, formatting, and ordinary hashes do not require new authority.

## Releases

- Every release is a `0.2.x` until the owner names the switch to `0.3.x`
  (PL.158 (3)).
- A release's approval names its scope, bytes and channel, and its version
  follows the owner's numbering rule; a change the owner did not make to any
  of them goes back to the owner (PL.154 (1)).
- A release needs natural CI (`ci.yml` and `windows.yml`) and
  `rust-release.yml` (which runs each day and, by `workflow_dispatch`, on the
  release commit) green on its release commit; no runner report stands in for
  any of them. The released Linux x86-64 wheel must equal Gate 2's wheel in
  its members and each member's contents, and the lead's two local rebuilds by
  `scripts/rebuild_release_wheel.py`, in the same image digest, must equal
  CI's byte for byte.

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

- [Documentation guide](docs/README.md), [reference index](docs/spec/README.md)
  and [historical records](docs/history.md) separate current usage from earlier evidence.
- [Standalone Linux review tools](tools/pietto-review/README.md) use a
  [separate validation path](docs/development.md#standalone-review-tools).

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
- [Development](docs/development.md): validation, native validation, the
  release recipe, generated artifacts, and Lean Gate v3.
- [Roadmap](docs/roadmap.md): authorized future work.
- [Status](docs/status.md): current lifecycle state; live Git and CI are the
  publication authority.
- Current public contracts, set by the freeze release `0.2.3` and read under
  the policy's [Before the first stable release](docs/spec/compatibility-policy-v1.md#before-the-first-stable-release):
  [CLI JSON v1](docs/spec/cli-json-v1.md),
  [diagnostics](docs/spec/diagnostics.md), [project JSON v2](docs/spec/project-cli-json-v2.md),
  [semantic metadata artifact v1](docs/spec/semantic-metadata-artifact-v1.md),
  [query capability report](docs/spec/capability-report-v1.md),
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
  saved results, relay, jobs and R2, `pietto fetch` with the package stream
  format and the manifest's `source` key, the `pietto package` and
  `pietto import` commands, models (`model` blocks, `pietto describe` and
  `--request`), `pietto export-dbt`, `pietto export-cube`,
  the `pietto contract` commands with their documents, the vocabulary file
  `pietto/vocabulary.json` for the editor extension, the
  `--rewrite-rules` option of project `emit-sql` with its `rewrite_rules`
  keyword, and column lineage with `pietto.compiler.lineage`.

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
