# Development

[Build](#install-from-a-checkout) · [Review and release](#lean-gate-v3) ·
[Runner requirements](#validation-runner-acceptance) · [Native validation](#native-validation) ·
[Review tools](#standalone-review-tools) · [Test acquisition](#phase-end-acquisition-consolidation) ·
[SQLite](#sqlite-target-validation) · [DuckDB](#duckdb-native-qualification) ·
[Target conformance](#explicit-target-conformance) · [All guides](README.md)

## Install from a checkout

Install `uv`, the Rust toolchain pinned in `rust-toolchain.toml` and a
C/C++ compiler. From the repository root, build Pietto in the locked
environment and prefix Pietto commands with `uv run --no-sync`.

```bash
uv sync --locked --no-editable
uv run --no-sync pietto --help
```

Repeat the sync after editing the source. To try the Arrow extra in a
separate environment on Linux or macOS, use a fresh directory.

```bash
arrow_env=$(mktemp -d)
UV_PROJECT_ENVIRONMENT="$arrow_env" uv sync --locked --no-editable --extra arrow
"$arrow_env/bin/pietto" --version
```

The checkout's `interop-matplotlib` and `analytics` extras build Pillow from
the [upstream fix](https://github.com/python-pillow/Pillow/commit/f1d7ae17507a9131ee5f7599dd045a6ef4d40e08)
for [GHSA-rr9w-vmjp-9cg9](https://github.com/python-pillow/Pillow/security/advisories/GHSA-rr9w-vmjp-9cg9).
Install the development headers for JPEG and zlib first (on Ubuntu,
`libjpeg-dev` and `zlib1g-dev`). The uv constraint and Matplotlib smoke
test pin the archive by SHA-256. Only the plot test builds this dependency.
On Ubuntu without system install privileges, prefix the build or validation
command with `bash ci/with-pillow-headers.sh`, as the two package jobs do.
If a compile and link check fails, it downloads matching development
packages from the configured APT repositories, extracts them for that
command and checks the headers and libraries again. The installed versions
of `libjpeg-turbo8` and `zlib1g` must be available in the package indexes.

The published wheel's extras still use the user's package index. They do
not carry the checkout constraint. When the fixed release reaches PyPI,
restore the registry lock and wheel hashes and remove the temporary source
and build constraints together.

## Working rules

Use the smallest change that preserves current compiler behavior. Reuse an
existing owner before adding a helper or framework. Keep focused regression
tests for parser/AST, semantic/IR, SQL, diagnostics, CLI/JSON, package behavior,
generated artifacts, and real trust boundaries. Do not preserve historical
repository shape, completed-phase prose, path counts, or self-authored hashes.

Ponytail is an installed runtime layer: use `FULL` for ordinary work, `ULTRA`
for minimization, `ponytail-review` for candidates, and periodic
`ponytail-audit` or `ponytail-debt` only when useful. Pietto overrides its
deletion-first default only for semantic identity/completeness, ordering,
multiplicity, availability, stable diagnostics/output, generated
reproducibility, and genuine content/trust identity.

Escalate user decisions only for product behavior, durable architecture,
public compatibility, or high-risk trust/algorithm assumptions. Exact file
layout, straightforward behavior-equivalent implementation, formatting, and
derived cleanup are implementation freedom.

Keep unexpected exits visible in code review. In new production modules
and in scopes cleared of legacy assertions, enforce the following with the
existing Clippy check. Apply the attribute at the smallest useful scope
where tests share a source file. Preserve errors through the callers.

```rust
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
```

Review unchecked indexing and explicit invariant failures separately.
These lints do not show that every possible input is panic-free.

## Before committing

Follow one changed example across the product. Write the expected result
from the contract before following the implementation. A shared helper can
give two callers the same wrong answer.

For a [lowering rule that removes work](architecture/zero-cost-lowering-v1.md#check-both-sides-of-the-proof),
pair the example with one that withdraws a single premise. Check the
fallback and the observable result independently of the generated SQL.

| When this changes | Check the downstream behavior | Keep in step |
| --- | --- | --- |
| Grammar, types or diagnostics | File and project checks, editor diagnostics, exact ranges and a refusal | Language examples, grammar outputs and editor vocabulary |
| Target SQL or binding | Compare preserved SQL and bound SQL, substitute a different value and replay the saved query. Check an unsupported target too. | Capability examples, execution rules and support receipts |
| CLI, Python or a wire format | Invoke the installed wheel, inspect exit status and JSON, load a prior fixture where compatibility applies | CLI and Python specifications, stubs and the upgrade guide |
| Dependencies or release inputs | Try missing and mismatched inputs, check the lock and the built package | Extras, platform claims, inventory and release instructions |

For example, replacing an ordinary negative literal must still leave the
minus sign in SQL. The signed minimum integer has no positive magnitude that
fits an Int slot. Check its absence from the binding list and rejection of
a surplus value, even when the emitted query alone looks correct.

Run `make precommit` locally from the root before committing the final
candidate of each slice or batch, and repeat after repairs. Use the native
build prerequisites below with `maturin` on PATH and Python 3.13 available
to uv. The first native build can take several minutes. Reuse Cargo's target
directory on subsequent runs.

The command runs Rust CLI replays and both binding oracles, requires passing
tests in each selected family, then builds a development wheel and installs
it into an isolated locked environment. It runs the same Pyright checks
for the package and tests as full validation, with both projects pointed
at that isolated environment even when a local editor environment exists.
The Python tests cover compiled query replay, the conformance register
and CI sample, synthetic PostgreSQL and MySQL receipts, scalar SQL, grouping,
examples, capability claims, links, release notes, dependency inventories,
static rules, server fault tags and their source paths, the time zone list
and native packaging. Add focused coverage for the affected rows above,
including real database checks where needed. Record what was exercised,
any unaffected surfaces and the reason, and remaining limits in the review.
Avoid duplicating the full validation below. Natural CI still runs the
complete suite.

Write checked examples in top-level fenced blocks, with up to three spaces
of indentation. Keep list and quote prefixes outside the fences. For a
deliberately invalid Pietto example, list the expected diagnostic codes
after `pietto` on the opening fence, in reporting order.

## Lean Gate v3

**Gate 0 — sync.** Fetch, require clean worktree/index, no active Git
operation, and a synchronized fast-forward `main`; freeze the baseline.

**Gate 1 — decisions.** Record only substantive product, durable architecture,
public compatibility, or high-risk trust/algorithm decisions. Do not make a
decision record for mechanical implementation detail.

**Gate 2 — build.** Implement the minimum solution, run focused checks, review
the complete candidate, group real findings by root cause, consolidate the
repair batch, follow the active dispatch cumulative budget, run proportionate
final validation, and seal the candidate
by its Git tree OID. Stop for unresolved material findings, trust/data-loss or
security regressions, unreproducible candidate content, validation failure, or
out-of-scope behavior.

**Gate 3 — publish.** Rebind the baseline, stage exactly the sealed tree, make
one ordinary fast-forward commit and push, then require natural exact-head CI.
If CI fails, preserve that head and repair in a child commit; never rerun the
failed head as a substitute for a repair.

**Batched publication.** Several ready slices may publish as one batch. Each
slice stays its own commit; the batch's final tree gets one authoritative
validation; one fast-forward push publishes the commits together; and natural
exact-head CI runs on the batch head only. Commits inside the batch have no CI
result of their own and take the batch head's result.

**Continuous integration.** A lane starts from the latest integration head
and is rebased onto the head again before it is delivered, so the batch
takes each delivered lane as a fast-forward. The batch is sealed by one Gate 2
on its final tree and published with one natural CI run.

**Release-note fragments.** A slice that changes what a program can observe
writes its notes as one fragment,
`docs/release-notes.d/<phase>-<slice>-<topic>.md`, for example
`76-s03-window-keys.md`: the phase number, the slice id (one lowercase letter
and two digits) and a lowercase hyphenated topic. A fragment holds that
slice's subsections of the next release: each starts with a `###` heading and
says what a program can now observe, its compatibility rows and its new
refusals. It has no `#` or `##` heading, every diagnostic code keeps its
`PIE-` prefix, and every `pietto` block is written as `pietto fmt` writes it;
`UV_PYTHON=3.13.13 uv run python scripts/release_notes.py check` checks this, and the docs gates
read the fragments as they read `docs/release-notes.md`. A later slice that
changes the same notes edits the fragment. The release commit runs
`UV_PYTHON=3.13.13 uv run python scripts/release_notes.py assemble --version X --title T`, which
puts `## T — X` above the previous release in `docs/release-notes.md`, follows
it with the fragments ordered by phase, slice and topic, and deletes them; it
then writes the section's status, highlights, upgrading and known limitations.
It also adds the release's breaking changes and upgrading steps to
[`docs/upgrading.md`](upgrading.md), each with the release that made it, and
reviews the page's mentions of the old version, which
`scripts/release_prep.py bump` lists with the others.
The notes of `0.1.2` to `0.2.2`, published before the Phase82 freeze, are
archived verbatim, with every heading and anchor, in
[`docs/release-notes-archive.md`](release-notes-archive.md), which no release
changes; `0.2.3`'s section is the first that follows the notes' pointer to it.
Between releases, README links to repository files stay on `blob/main` and
`tree/main`; the release commit pins them to `vX.Y.Z`, and the post-release
documentation commit moves them back to `main`.

**Record release evidence.** Reconcile the published features against
the [support matrix](spec/support-matrix-v1.md), [capability overview](capabilities.md),
installation guidance and upgrade examples. Distinguish compiler support,
a platform build and a route receipt. Keep separate tools out of the
installed command list. Before sealing the release, link the versioned
GitHub tag, checksums and PyPI project in the matrix. The release-note
tests check those destinations against the package version offline.
Label forthcoming links as pending until both channels have been read
back. Review each feature and its supporting evidence by hand. Neither
the link check nor the publication script verifies that mapping.

Before the release gate, replay the two Linux editor sessions named in
the reason for `RG-0002` in the [register](../tests/conformance/register.toml).
Their projects have paths that differ only in case. Check the previous
wheel's full replies against the reviewed bytes. For a version bump,
derive the expected replies from those bytes by changing only
`serverInfo.version` in the `initialize` response and its content length
if needed. Compare the candidate replies byte for byte. Review any other
difference separately. Keep the frozen reference and comparison rules
intact and record the tool revision that pins the reviewed replies.

After publication, use the
[0.2.8 record](releases/0.2.8.md) as a template for the exact commit, tree,
tag, validation counts and skips, interpreter, times, workflow links,
artifact digests, rebuilds, channel readback and dispositions of failures.
Keep credentials and raw process logs out of public records.

For a dependency or packaging change, compare the
[offline inventories](supply-chain.md) for both Rust workspaces, the
Python lock and each wheel target. Keep the
[distribution experiment](../tools/distribution/README.md) separate from
publication. The [signed handoff rehearsal](../tools/publishing/README.md)
is inactive. It does not authorize signing or replace any release check.

**Release scripts.** The release commit also uses `scripts/release_prep.py`
(link migration, the version bump, the notes' hand-written parts, the anchor
audit of the notes and their archive, and the join-differential manifest
digest). `scripts/publish_release.py`
binds the four wheels of the release-wheel run on the release commit (no sdist)
to the Gate 2 tree, checks them against that run's `SHA256SUMS`, and requires
its Linux x86-64 wheel to have the member list and file contents of the wheel
Gate 2 installed. Supply `--gate2-run RUN` for both dry runs and publication.
Use the completed launcher's run directory with `--gate2-wheel` pointing
to the Linux x86-64 wheel from that run. Keep `RESULT`, `logs/launcher.log`,
`logs/validate.exit` and `logs/validate.log` together. The preflight checks
the starting commit and tree and the final PASS against Git. The launcher
and validation logs must agree on the wheel name and digest, successful
validation exit and test summary. Retain the final timing lines from
`validate.py --timings`. The preflight recounts Python 3.13 pytest progress
marks against the collection, pass and skip totals. Missing or contradictory
evidence stops publication.

By default the script runs offline and writes `SHA256SUMS` in a new
`--out` directory. A successful preflight also writes `gate2.json` there.
It contains the commit, tree, wheel and log digests, Python version, test
counts and result. Review and retain this summary with the release record.
It contains no raw logs or local paths. A reviewer with the logs can check
their digests. The file itself cannot authenticate the runner. The script
does not upload the summary or change the release assets. Only `--execute`
tags and publishes; it reads its two tokens from the environment, never prints
them, and is refused where `CI` or `GITHUB_ACTIONS` is set. It stops at the
first failure and undoes nothing: a stop after the tag push can leave the tag
on the remote, the GitHub release a draft or public, and PyPI without some of
the wheels. A rerun then stops at its remote check, so the operator finishes
the release by hand. Before it tags, `--execute` checks three green runs on the
release commit. Natural CI is the one `push` run of `ci.yml` on `main`, attempt 1,
with exactly `--ci-jobs` jobs, all successful (43 from CI topology 8,
PL.158 (1) and PL.160). The Windows workflow, which from topology 7 holds the
Windows jobs, on a Windows wheel of its own (PL.153 (4)), and from topology 8
also macOS's native jobs, runs on no push (PL.140), so once `main` is the release
commit and its natural CI is green, the operator dispatches it on `main`
(`gh workflow run windows.yml --ref main`), which triggers CI under the
release's authorization; `--execute` then needs its one `workflow_dispatch`
run on that commit, attempt 1, with all 15 jobs successful, and every other
Windows run on that commit, such as a daily run while it was `main`'s head,
completed and green on attempt 1. From L4 the release wheels' workflow,
`rust-release.yml`, runs on no push either (PL.141 (3)): the operator
dispatches it on `main` too (`gh workflow run rust-release.yml --ref main`),
and `--execute` holds it to the same rule with all 13 jobs successful, then
fetches that run's `release-wheels-<commit>` artifact by the run's id and
requires its bytes, the digest GitHub recorded, to hold exactly the files of
`--dist-dir`. A failed Windows or release-wheel run, daily or dispatched, is
kept and repaired in a child commit, as a failed natural CI is; it is not
dispatched again on the same commit. `scripts/rebuild_release_wheel.py` lets
the lead rebuild the Linux x86-64 wheel twice on the host in the image the
workflow pins, which must be the digest whose SQLite build was qualified, and
requires both builds byte-equal to CI's. CI runs only their tests, in
`tests/test_repo_release_notes_fragments.py`, which read no credential and use
no network.

**Batch audit.** The audit of a batch is one round over the whole batch,
aimed at issues between slices: shared owners, edits that conflict or depend
on their order, and documents or fragments that disagree. Only a finding of
medium or worse severity opens a second round. Each slice is still checked by
its own independent verifier before it is delivered. A check whose findings
are all low counts as clean: the lows are fixed in the same commit without
another round, and the batch audit and Gate 2 cover the fixes, except a fix
that changes public output, a diagnostic, SQL or a frozen experiment, which
gets its own review or is deferred (D77.51).

**Database campaigns.** A real-database campaign holds one of its engine's
six slot locks for the whole run, so up to six PostgreSQL and six MySQL
containers may run at the same time, and a campaign owns at most one
container per engine (PL.14, raised from three on 2026-12-22). Slot 1 is `flock` on
`/tmp/claude-1000/pietto-docker-campaign-postgres.lock` for PostgreSQL or
`/tmp/claude-1000/pietto-docker-campaign-mysql.lock` for MySQL; slots 2 to 6
add `-slot2` to `-slot6` before `.lock`. A campaign never holds two slots of
one engine, and one that needs both engines takes the PostgreSQL lock first.
These locks replace the single `pietto-docker-campaign.lock`.
Development campaigns may also run on the owner's cluster, with up to 48
servers of each engine there, of the same pinned versions. Their results are
development evidence only: Gate 2 runs its databases on the integration host.

**Phase records.** A phase keeps its route and completion audit in
`docs/phases/phase-NN/` and its owner decisions in [decisions](decisions.md).
The completion audit ends with the next-phase handoff; there is no separate
handoff file. The [roadmap](roadmap.md) lists only future work: a delivered
item leaves it, and the completion audit records it. Records of completed
phases that no current work reads leave the tree; Git history keeps them, and
a link to one is a GitHub URL pinned to a commit that holds it. The records of
Phase67 to Phase72 and the plans of `docs/plan/` left the tree in Phase76;
their links are pinned to `8e7c43f1852b2c26318b3217268a1f7416f44965`, the
`v0.1.10` release commit.

Git is the publication mechanism. The conceptual states are
`DIRTY_LOCAL_CANDIDATE`, `CLEAN_PRE_PUSH`, and `SHALLOW_PUSHED_HEAD`; no
repository simulator is required. `origin/HEAD` is not publication authority.

## SHA policy v2

For ordinary work, baseline identity is the Git parent, candidate content is
the Git tree OID, and changed paths are derived from Git diff. Do not add
patch, manifest, evidence-file, historical repository, path, count, or
reader-of-reader digests. Keep hashes only when they bind a real cross-boundary
artifact: dependency/lock integrity, pinned GitHub Actions, generated artifact
or vendored-tool reproducibility, trusted opened bytes, or package/dependency
product identity. Product `sha256` semantics are unchanged.

## Validation tiers

Use the layered policy in
[Workflow Lifecycle Reader And Validation Efficiency v1](spec/workflow-lifecycle-reader-validation-efficiency-v1.md):
keep dirty-stage checks focused, run one complete review, then run the
authoritative Python 3.13 validator exactly once, on the candidate's wheel
([native validation](#native-validation)). Run generated, golden, and
package-smoke audits locally only when their owned risk surfaces change, and
the other [native checks](#native-validation) when their input closure changes.
Natural CI remains the final independent Python 3.13 and 3.14 coverage owner:
`.github/workflows/ci.yml` on each push and pull request, and, from CI topology 5
(PL.140), its Windows jobs, seven from topology 7 (PL.153 (4)), and from
topology 8 macOS's six native jobs with the Linux wheel and A/B they read, in
`.github/workflows/windows.yml`, which runs each day on `main`'s head and on
each release commit. From the `0.2.4` switch every Python job of both runs a
wheel built from the commit.

The separate [macOS fetch check](../.github/workflows/macos-fetch.yml) builds
the Unix unit tests of `pietto-fetch` and exercises the two named-pipe
cases on pull requests and pushes to `main` that change the crate, its
dependencies or its build inputs. Update the paths when the local
dependencies in `cargo tree --locked -p pietto-fetch --target aarch64-apple-darwin`
change. The daily and release workflows retain full platform coverage.

The current runtime shards (six per Python) and completion consumers are
specified by [CI governance](architecture/ci-workload-governance-v1.md); older monolithic
and no-gain records below retain their historical applicability.

The [CI sharding no-gain record](spec/validation-performance-interlude-iv-slice1-ci-horizontal-sharding-and-gate-decomposition-v1.md)
measured the then-monolithic suite, where every independent pytest invocation
paid a shared acquisition floor of roughly 470.64s; it stays historically
accurate. The current topology already confines that floor to the
shared-acquisition shard. The
[post-Phase68 performance interlude](spec/post-phase68-performance-interlude-v1.md)
reopened scheduling under its own authority: `loadfile` units are handed out by
the reviewed `[[file_costs]]` estimates in `ci/workloads.toml`, and both Pyright
gates run with `--threads 4`. Further scheduler, sharding, worker-ceiling or
file-splitting changes still need fresh measurements and separate authority;
they are not routine review conclusions.

When a test file's real cost moves far from its estimate (the CI health
`slowest_groups_summed_seconds` and worker finish spread show it), re-derive
the table from one complete local four-worker session run with pytest's own
`--durations=0 --durations-min=0`: sum each file's setup/call/teardown durations
and keep files of at least 20 seconds, rounded to 10 seconds. A stale or missing estimate only changes the order, never which tests
run.

The local validator chooses its pytest worker count from usable CPUs and memory:
one GiB per worker after reserving max(1 GiB, total / 5), at most twenty
(`PYTEST_MAX_RESOURCE_WORKERS`). Hosted runtime jobs stay capped at four
workers. The example assumes that `.venv` uses a CPython 3.13.13 build
whose standard library passes the SQLite checks below. If you keep an older
build for historical comparisons, set `UV_PYTHON` to the absolute path of the
qualified interpreter, set `UV_PROJECT_ENVIRONMENT` to its separate virtual
environment and invoke that environment's Python. The usual authoritative entry is
`UV_PYTHON=3.13.13 UV_NO_SYNC=1 UV_LOCKED=1 .venv/bin/python scripts/validate.py --wheel <wheel> --timings --oom-guard on --pytest-workers 20`,
where `<wheel>` is the candidate's wheel. Before any gate, `--wheel` syncs
the interpreter's environment from `uv.lock` with `--no-install-project`,
installs the wheel over it with `--no-deps --reinstall`, prints its SHA-256
and runs every later `uv run` in that environment unsynced, so that the gates
import Pietto from the wheel; a checkout has no extension and fails at import.
An explicit count bypasses the memory estimate, so it needs the owner. On
2026-11-10 the owner asked to try a cap of 20, with 24 at most, and the lead
adopted twenty as the integration host's standing explicit count after a
measured 20-worker full run passed in 270 s with MemAvailable at or above
14.9 GB (D77.17). Add
`--pytest-maxprocesses N` to leave room on a shared machine. The OOM guard
still stops a gate under sustained memory pressure, and registry standalone
nodes run as separate units so that extra workers are not stuck behind them.

The validator declares `--pietto-storage-class=qualified` and
`--pietto-sqlite-class=qualified` for its pytest gate only, so hosted
`ci_validation.py run` commands never inherit them. Before the
first gate it checks the storage profile of pytest's temporary root
(`PYTEST_DEBUG_TEMPROOT` or the system temporary directory). An unqualified
profile, or a `PIETTO_STORAGE_CLASS` or `PIETTO_SQLITE_CLASS` other than
`qualified`, stops it with exit 2 before any gate runs, and that is not a
validation start. A
non-authoritative run on other storage calls pytest directly and gets the
`report` class (see the S11 job store section below).

Verification budget: within one top-level call each memoized structural
verifier runs at most once for the same exact arguments, and every new call
verifies again, but for an immutable value that keeps the mark of its own check
(call-scoped verification, see the
[interlude record](spec/post-phase68-performance-interlude-v1.md)). The
principal test, `rust/crates/pietto-exec/tests/forge_l5fp_plan2/test_project_verification_scope.rs`,
makes the public calls of its `ROUTES` and runs each check again that a mark
skips; none may fail. Every scope entry in its `ENTRIES` must run inside one of
these routes, and every memoized check that runs there must stand in its
`MEMOIZED`, so a new entry or memoized verifier adds its name, and a route
where none reaches it. Hot verifier loops are bounded by
count laws, never by wall-time thresholds.

## Validation runner acceptance

[Validation Runner Acceptance v1](spec/validation-runner-acceptance-v1.md)
judges every runner, the integration host included, by the same premises: a
runner executes a domain as part of a Gate 2 validation only when its
environment record satisfies that domain's premises. These rules take effect
once natural exact-head CI passes on the head that publishes the parallelism
interlude closure, or on the batch head when the closure is pushed in a batch.
Only the integration host qualifies, except for the Teach part that the VR2
acceptance below accepts for a successor of its recorded bootstrap, so every
other part of a Gate 2 validation runs there as this document describes. A
non-authoritative run on another runner, such as a
development loop, never counts toward or stands in for any part of a Gate 2
validation, and the specification's credential and trust rules still apply to
it. Under these premises hosted CI currently runs no part of a Gate 2
validation and keeps its Gate 3 role as natural exact-head CI. Natural CI's
`Qualified 3.13` job (PL.108) runs on CPython 3.13.13 from `actions/setup-python`, the integration
host's patch, and observes the premises of rows 3 and 9 on its runner, but it
is not a runner of the table: row 0 keeps hosted CI out of every Gate 2
part, so the domain rows 3 and 9 do not apply to it, and its results are
Gate 3 evidence only. The hosted runner image mounts its root ext4, which
holds `$RUNNER_TEMP`, with `nobarrier`, which row 3 excludes. So the job
first prints the runner's mount facts and then mounts an ext4 of its own, a
sparse image under `$RUNNER_TEMP` loop-mounted read-write, which holds its
temporary directory, pytest's base temporary directory and the joint
step's directory and house; its storage pre-check observes that mount. The
image file lies on the runner's root, so whether a sync reaches the device
stays the external premise that the job store never verifies. Where this
document calls validation work or its reports local, it means the integration
host.

VR1 preparation may export a dirty candidate tree from an exact temporary
index, reconstruct it independently over a baseline checkout, bind static gate
and coverage evidence to both identities, and evaluate an environment
assertion. Its terminals remain explicitly non-qualified.

The owner-approved VR2 bootstrap is sealed first on this integration host by
ordinary Gate 2 validation, ordinary commit and fast-forward push, then a
natural exact-head `push`/`main` attempt-1 success for the expected CI workflow
and its complete required consumer inventory. The bootstrap binds the published
bytes of the eight acceptance rule paths: `.github/workflows/ci.yml`,
`ci/workloads.toml`, `scripts/ci_workloads.py`, `scripts/validate.py`,
`scripts/ci_validation.py`, `scripts/validation_runner_receiver.py`, this
document and the [specification](spec/validation-runner-acceptance-v1.md). A
candidate that changes any of them cannot use the recorded bootstrap: the split
stays void until such a change is itself sealed on this host (ordinary Gate 2
validation, ordinary commit, fast-forward push) and its natural exact-head CI
is recorded as a new bootstrap with `validation_runner_receiver.py
bootstrap-observe`. Only a successor whose base descends from that published
head may use the split. For that successor, `scripts/validation_runner_receiver.py`
captures explicit `ci_workload` provenance from an independent collection:
unmarked or special nodes stay local; only explicitly declared ordinary
`general-runtime` nodes may appear in Teach's exact plan subset, never one of
`tests/test_harness_validation_runner_receiver.py`, which tests these rules
(`LOCAL_ACCEPTANCE_FILES`). The plan keeps
the six existing partitions and proves each remote/local complement is complete
and disjoint. Teach runs only static gates and its nonempty subset using
`scripts/ci_validation.py run --nodes-file`, on the wheel that Gate 2 built
(PL.143 (11)): `validation_runner_receiver.py create --wheel` binds that
wheel's name and SHA-256 into the manifest, and refuses any wheel but a
`manylinux_2_28` x86-64 one, the tag of the digest-pinned image that builds it
(PL.144 (6)) and the glibc floor that Teach meets; the host sends the wheel
with the candidate; `teach-produce --wheel` and the host's `host-produce
--wheel` refuse other bytes or another name, then install it as the
validator's `--wheel` does, `uv.lock` synced with `--no-install-project` and
the wheel over it, before their first gate; and the receipt records the
SHA-256, which `accept` requires to be the manifest's. The host keeps all
local nodes, storage positives, native/database, generated, golden, package
and installed consumer work, and accepts the final receipt. Its local
complement declares the validator's `qualified` storage and SQLite classes,
and acceptance refuses any `PIETTO_NOT_RUN` skip in it except the counted
`PIETTO_NOT_RUN sqlite-native ARROW` line of the SQLite file route's cells,
which Gate 2's arrow-ready run qualifies on this host
([SQLite target validation](#sqlite-target-validation)). The accepted
owner-controlled Teach account/scheduler is an execution trust premise;
returned JSON and hashes bind bytes but do not independently prove execution.
Natural CI, with its Windows workflow, still owns final Python 3.13 and 3.14
coverage.

## Standalone review tools

[Review tools](../tools/pietto-review/README.md) use a separate
[lock and dependency inventory](../tools/pietto-review/DEPENDENCIES.md).
From the repository root on Linux, run the same commands as the
`Native / Rust lint` job.

```sh
manifest=tools/pietto-review/Cargo.toml
cargo fmt --manifest-path "$manifest" --all --check
cargo clippy --locked --manifest-path "$manifest" --all-targets -- -D warnings
cargo test --locked --manifest-path "$manifest" --all-targets
```

The job compares the tested tree with the pull request base or the
previous push tip. It skips these commands only if the base is present
and the tools, compiler inputs, project examples and CI inputs are
unchanged. A shallow checkout without that base runs the checks.

Linux ARM64 also runs the MCP and import command tests from the
`native_tests` jobs shard after saving its workspace cache. To reproduce
that check on Linux, run this from `rust/`.

```sh
cargo test --locked --manifest-path ../tools/pietto-review/Cargo.toml --target-dir target --test mcp --test import
```

After their existing comparisons, Linux ARM64 and macOS ARM64 run
`python -m pytest -q @ci/arm-wheel-tests.txt` in a separate environment
with the locked development dependencies and that job's downloaded wheel.
This covers compile-only warehouse targets, a recursive walk executed
by the DuckDB oracle, project sessions, statistics and fixed reports.
The tests require no database credentials. They confer no new platform
qualification.

[Dependabot](../.github/dependabot.yml) groups weekly Cargo patch and
minor version proposals separately for each workspace. Review major
versions independently. In the wheel workspace, review `duckdb` and
`libduckdb-sys` separately because the vendored patch and engine contract
must agree. Check the exact manifest pins, both resolutions, upstream
notices and the [support matrix](spec/support-matrix-v1.md) before merging.
A dependency proposal grants no permission to change a target version.

## Speed gate

[The speed gate](../tools/speed-gate/README.md) compiles its programs with two
wheels, for the four targets, as files and as projects, runs the pairs whose
SQL differs, and shows both plans of each program that became more than 1.1
times slower. Run it for a change that touches emitted SQL, on the wheel of the
change and the wheel of the commit that it stands on:

```bash
uv sync --locked --no-install-project --group engine-oracle --extra execute-duckdb
.venv/bin/python tools/speed-gate/gate.py OLD.whl NEW.whl --out /tmp/speed
```

It needs Docker with the pinned server images, a Python with the
[accepted SQLite](#sqlite-target-validation), no credential and no network; on
one computer it takes about ten minutes for each engine at most, and `--runner`
takes it to other machines. A slower program is a finding for the change, not a
gate of Gate 2 or of CI, and its times are development evidence only.

## Recorded Rust test inputs

Large text recordings under `rust/crates/*/tests/vectors/` use zstd.
Inspect one with `zstd -dc FILE.zst`. The shared test reader in
`pietto-ast/tests/vectors/mod.rs` decodes it before the ordinary test
parser runs. A test with an external override still reads that file as
plain text. To move a recording, compare its decompressed bytes with the
original and run all its readers, including readers in other crates.
The decoder is a development dependency.

## Native validation

Before starting a full run, check the external comparison tools against
the last accepted run. The corpus reader must understand the candidate's
register selectors. Check the execution and engine harnesses' PyArrow pins
and the offline probe wheelhouse against the candidate's `arrow` extra
and the wheel hash in `uv.lock`. A stale harness can cause a dependency
refusal even when the candidate environment has the right wheel. For the
plotting check, verify the [Pillow build prerequisites](#install-from-a-checkout)
on the runner with a cold cache.

From the `0.2.4` switch, Pietto is the Rust workspace `rust/` under the glue
package `src/pietto`, and `pyproject.toml` builds its one wheel with maturin,
its build back end (`[tool.maturin]`; PL.109 (3) and the
[Phase90 route](phases/phase-90/route.md)). Every Gate 2 validation builds
that wheel, or takes an earlier Gate 2's as below, and runs the
authoritative validation on it; with the other checks below, that is the
validation. The native checks are:

- `cargo fmt --manifest-path rust/Cargo.toml --all --check`;
- `cargo clippy --locked --workspace --all-targets -- -D warnings`, run in
  `rust/` with the features the native wheel builds;
- the crate graph and the crate policy, `python3 -I scripts/crate_graph.py rust`
  after `cargo fetch --locked` in `rust/` and, from L3, after the vendored
  duckdb's check below, which fetches the index entry of the path-taken
  `duckdb` that a cold cargo home lacks;
- the wheel, `maturin build --release --locked` with maturin installed by
  hash from `ci/maturin-requirements.txt`, in the digest-pinned
  `manylinux_2_28` image on the host (PL.144 (6)), then installed by
  `scripts/validate.py --wheel`, which runs every gate on it, and in a clean
  environment, where its RECORD lists no `.py` file outside the glue,
  `pietto._native.code_identity()` answers and every public entry resolves
  into `pietto._native`;
- the privacy scan, `python -I scripts/privacy_scan.py --base <rev>`, over the
  lines a candidate adds over `<rev>` and the messages of the commits it adds:
  it fails on a home-directory path, the Rust sandbox's directory name, an
  agent's configuration directory, an e-mail address other than the commit
  identity's or a GitHub or PyPI token, and on CJK text in code and code
  comments (`rust/`, `src/`, `scripts/`, and `tests/` except the fixtures that
  are inputs), never in documentation, which may quote the owner in Chinese.
  A file it allows is named, never matched by a pattern.

`grammar/Pietto.g4` stays the authority of the native parser through the
parser that ANTLR generates from it, which `make generate-parser` writes to
`tools/parser_oracle/` for development only (no package ships it, and
`scripts/check_generated.py` requires its regeneration to give the same
bytes), and three tools that read it. `scripts/gen_parser_tables.py` writes the
generated Rust parser tables in
`rust/crates/pietto-diag/src/generated/pietto_parser.rs`, token and rule
indices in `rust/crates/pietto-syntax/src/tokens.rs` and error recovery
sets in `rust/crates/pietto-syntax/src/follow.rs` from it, and
`scripts/gen_vocabulary.py` writes `grammar/vocabulary.json` from it and from
the native semantic catalogs: they are those files' documented generation, and
regenerating them must give the same bytes. `scripts/dump_parse.py` writes the
parse oracle's sources, the repository's Pietto sources and their mutants; for
each, the `oracle_parse` test of `pietto-syntax` writes the tree the
hand-written parser keeps with the types of the tokens it read, and
`scripts/dump_parse.py --check` requires the generated parser's tree of those
tokens to be the same, in development and in natural CI. Gate 2 runs them with
the native checks. `scripts/privacy_scan.py`, `scripts/dump_parse.py` and
`scripts/gen_parser_tables.py` land with L1.

`scripts/gen_vocabulary.py`, which lands with L4, writes the
[vocabulary file](editor-lsp.md#the-vocabulary-file-alpha) as
`grammar/vocabulary.json` and as the packaged copy `src/pietto/vocabulary.json`
that both build entries ship; `--check` compares both and writes nothing, and
`tests/test_parser_vocabulary_export.py` checks that the installed package's
copy equals the tree's.

`scripts/gen_time_zones.py` writes the time zone names that Pietto knows and
their IANA version,
`rust/crates/pietto-semantic/src/generated/time_zones.rs`, from the `tzdata`
distribution that the `dev` dependency group pins. It refuses a release in
which a zone changes its offset twice within 48 hours, because `instant`
reads a zone's offset one day before and one day after a time.
`tests/test_repo_time_zones.py` runs its `--check`, which compares and writes
nothing, in `make precommit` and in each Python leg of `ci.yml`. A change
of the pin, also one that Dependabot proposes, runs the generator again, and
its release notes name the new version. So does a change of a database image's or
DuckDB's pin run `tools/time_zones/campaign.py`: it converts in each listed zone on one
target through `execute()`, around each change of offset from 1800 to 2100, and compares with
Python. A rule that differs from 1970 on fails it. On a server it holds that engine's
slot, as `engine-slot mysql -- uv run python tools/time_zones/campaign.py mysql` does. The sentences
on the servers' rules in [Time zones](language.md#time-zone-sql) state what it found.

Three generators wrote Rust tables from Python sources that the switch to the
native implementation removed: `scripts/gen_capability_tables.py` and
`scripts/gen_portable_records.py`, from L2,
`rust/crates/pietto-semantic/src/generated/capability_tables.rs` and
`rust/crates/pietto-plan/src/_project/project_sql_plan_portable/records.rs`,
and `scripts/gen_driver_tables.py`, from L3, the PostgreSQL, MySQL and SQLite
tables of `pietto-drivers` from the drivers that `0.2.3` ran. They retired with
the switch: each of their files says so in a comment and is kept by hand, as
are `pietto-ir`'s `oracle_codec.rs` and the `record_refs` function of
`pietto-emit`'s `project_scalar_meaning.rs`, which a tool once generated from
other Rust (PL.144 (9)).

One more tool lands with L3: `scripts/vendor_duckdb.py` rebuilds
`rust/vendor/duckdb`, the crates.io `duckdb` crate plus
`rust/vendor/patches/duckdb-<version>-pending.patch`, which adds DuckDB's
pending result and a scan whose strings stay in the captured batch. With
`--check` it compares and writes nothing; Gate 2 and natural CI's
`Native / Rust lint` run it before the crate graph.

The validation on the wheel runs in every Gate 2, and so does the wheel's
build, but for a Gate 2 whose candidate differs from the commit of the
newest passing Gate 2 only in `docs/`, `tests/` and `AGENTS.md`, and in no
file of the input closure below, and whose image id and build script are
that Gate 2's: it may take that Gate 2's wheel, checked by its sha256,
instead of building it again. A release's Gate 2 and one that runs the
native checks with no change in their closure always build it (PL.154 (1)).
The other native checks' input closure is `rust/`; the build back end, `[build-system]` and
`[tool.maturin]` in `pyproject.toml`, with `ci/maturin-requirements.txt` and
the root `rust-toolchain.toml`; `src/pietto/**/*.py`, the glue that the build
hashes into its code identity; the root `.gitignore`, which maturin's walk of
`src/pietto` honours, and the root's `.cargo/`, `rustfmt.toml` and
`.rustfmt.toml`, which cargo and `rustfmt` would read; the checks' own tools,
`scripts/crate_graph.py`, `scripts/privacy_scan.py`, `scripts/dump_parse.py`,
`scripts/gen_parser_tables.py`, `scripts/gen_vocabulary.py` and
`scripts/vendor_duckdb.py`, with the `tools/parser_oracle/` they read,
`grammar/Pietto.g4`, the source of the oracle parser that it holds, and
`uv.lock`, which locks the tools; the full-corpus comparison's divergence
register, `tests/conformance/register.toml`; and
`tests/phase66_target_pins.json`, which names the servers that the cells with
a server run. As the generated, golden and package checks
do, they join the one authoritative validation on the integration host, with
the Rust toolchain that `rust-toolchain.toml` pins and a C/C++ compiler,
whenever a candidate's tree differs in that closure from its base, the
published `main` it builds on; a base that does not resolve counts as a
difference, and a candidate that changes nothing in it runs none of them.
Natural CI runs every native check but the privacy scan, plus every crate's
tests on four platforms in four shards each (`pietto-exec`, `pietto-execution`,
`pietto-jobs` and the rest but `pietto-native`, which has no test), built at
`opt-level` 1,
with the DuckDB feature's two test targets and DuckDB unit tests on Linux in a
job of their own, and the parity harness and the in-tree comparison on each
platform's wheel, with its exec cells but on Windows. A shard builds once, and
`scripts/ci_rust_tests.py` runs its slowest test binaries beside its other
tests, unit tests and doc tests. Both invocations of the Linux DuckDB job
select `pietto-drivers` and `pietto-execution` together so Cargo can reuse
their dependencies. Only the Arrow integration run filters by test name.

The native jobs build on a two-layer cache,
`.github/actions/rust-cache` (PL.153 (4)): the third-party crates' build,
keyed by the job, the runner, the month, the toolchain, `rust/Cargo.lock`,
`rust/Cargo.toml`, `rust/.cargo/config.toml` and `rust/vendor/`, and Pietto's
crates' build, keyed by the `rust/` tree on top of it. A key never decides
freshness: `scripts/ci_rust_cache.py` dates back the `rust/` files that the
restored layer holding their crate built, and deletes each path crate's build
whose sources are newer, so that cargo rebuilds them; it then dates every
Pietto build it keeps to one instant, now, so that a third-party layer saved
again after an eviction does not make cargo rebuild them. Every run but a pull
request's saves: a push, and `windows.yml`'s daily and dispatched runs, the
only ones that build macOS; a pull request only restores, and no release or
Gate 2 build reads a cache. Each saving run looks the third-party layer it hit
up again when its job ends, so that GitHub's evictions, least recently used
first, take the Pietto layers the run supersedes before a third-party layer it
still uses. Before saving a new third-party layer, `ci_rust_cache.py` omits
the hard links Cargo places in the profile directory for Pietto's CLI and
native extension. Cargo recreates those links from the Pietto layer even
when it has nothing to compile. With `ar` available, the script also omits
loose DuckDB objects listed in the static libraries. It keeps the objects
if an archive is thin or cannot be listed.

The Linux wheel that natural CI's Linux jobs install, `Qualified 3.13` and
the Linux comparison among them, is built by the release recipe in the
release's pinned image, so that its bundled SQLite is the qualified build
(PL.138 (8)): its cache is named after the image, whose compilers no cargo
fingerprint holds, and it builds with a fixed `SOURCE_DATE_EPOCH`, since cc's
build scripts rerun when that changes. The other platforms' comparisons hold
each exec cell of the `sqlite_file` route, which admits Linux x86-64 only, to
the route's refusal there (`PIE-R2002` `engine_build_mismatch`) instead of to
the Linux outcome, and compare its other parts but SQLite's own companion files
(`-journal`, `-wal`, `-shm`) of its databases that only the Linux run changed,
since the refusal opens no file.

Each Gate 2 that runs the native checks, and no other, also runs the
full-corpus comparison on the host, with the Rust stage's sandbox pools
paused: the candidate's wheel, installed in a clean environment of CPython
3.13.13 that passes the wheel's three checks above, must give the stored
bytes of `0.2.3` on every corpus cell outside the candidate's divergence
register, `tests/conformance/register.toml`
([Phase90 route](phases/phase-90/route.md#batches-and-pushes)); an
unregistered difference fails the Gate 2. The comparison's tool and the stored
bytes come from the sandbox at a commit that the Gate 2 records, and a local
change to them there fails the comparison.

A row holds its cells whatever their difference becomes, so a later change can
give a cell another outcome than the one that the row's reason speaks of. The
tree's own comparison (`tests/_pietto_harness_conformance_ab.py`) refuses that:
`tests/_pietto_harness_conformance_shows.py` gives for each row with cells a
regular expression, taken from the row's reason, that today's outcome of each of
its cells has to match, such as a diagnostic code, a word or a piece of SQL.
Where the reason allows it, `0.2.3`'s outcome does not match; where it does, the
entry shows only that the cell is still of the row's kind. An entry for a text
that is gone also says what stands there now: the cell passes, or reports one of
the codes or messages that the row's cells have left. An entry for a warning asks
that the cell still passes, or is refused for a code that it had already. An
entry for a detail word names each word that the row's cells show. So no entry
matches an empty failure or an outcome that is only a refusal which the row does
not know. A crash fails whatever the cell printed before it and whatever its rows
name: an exit status other than 0 to 3, a traceback, an internal exception such as
`AttributeError` out of a public call, or the internal error that `pietto lsp`
reports on stderr and survives. A cell that no longer matches is printed with its row
and with what it shows now; it leaves the row, for the one that names what it
shows. A new row needs its entry, and an entry goes with its row. The rows of an
order with ties (`EVERY`) must hold each registered cell that shows their
refusal. The comparison checks every row that names a cell, even if another
row already explains a difference in that cell.

An entry does not see each change: a cell can keep the words of its row and get
other SQL, or a further refusal beside them. To see what a change did to the cells that rows already held, compare
the `--outcomes` of a run before it with those of a run after it:

    python -I tests/_pietto_harness_conformance_ab.py changed BEFORE AFTER

It prints each such cell with its rows, what it showed and shows or the parts
whose bytes changed, and how many of the cells that a row holds only one of the
two runs has. A bundle in which only the build's identity is another counts as
unchanged.

Where Pietto accepts another server release than `0.2.3` did, the two change
places in each contract that a cell reads, and back again wherever the cell
prints a release, so that every other byte still compares
(`tests/_pietto_harness_conformance_compare.py`). The Rust tests keep the
releases of `0.2.3` instead, through `pietto-observe`'s test-only feature
`forge-release`: its recorded fixtures name them, many only inside a digest.
The server cells below, which compare with a live `0.2.3`, stay on its
servers for the same reason, PostgreSQL 18.6 and MySQL 8.4.12.

From L3 Gate 2 builds its native wheel by the release recipe: in the PyPA
`manylinux_2_28` image pinned by digest, which only the lead pulls, from a
clean export of the candidate with `SOURCE_DATE_EPOCH` its commit's time,
so that its bundled SQLite is the qualified build (PL.138 (8), PL.143 (4),
PL.144 (6)); a rehearsal's wheel of the same tree, checked by sha256, is
its cross-check. From L5 the recipe is the tree's own
`tools/native/release/build-manylinux.sh`, as the release workflow runs it.
L3's and L4's Gate 2 also ran, on that wheel, PL.123's SQLite campaign on
the candidate's tests and the drivers' requalification under r19's 3.5 B
(PL.141 (2)): the carried SQL-text cells, compared with the Python
implementation, and the 1,212 engine cells. From L5 every Python cell runs
on the wheel and no Python implementation is left to compare with: the
carried cells retire, the engine cells stay and the probes cell below
joins them, and the SQLite campaign's evidence is the validation's qualified storage and
`tests/test_execution_api_sqlite_file.py` with
`--pietto-sqlite-class=qualified`, admitting no skip, in an environment of
the wheel with the `execute-duckdb` extra and the `engine-oracle`
dependency group. In that environment Gate 2 also runs
`tests/test_sql_duckdb_emission.py` and each test file with a case that needs
PyArrow, admitting no skip and no failure.
`grep -l 'importorskip("pyarrow' tests/test_*.py` lists these files, among them
`tests/test_execution_api_duckdb_arrow.py`, the `duckdb_arrow` route's owner.
The authoritative validation has no PyArrow and skips such a case, and natural
CI runs only those in the files of its `Qualified 3.13` job.
With the full-corpus comparison, Gate 2 runs, on that wheel and with the
sandbox's tools and stored bytes at the commit that it records: the full
corpus's database-free execution cells; the 1,212 engine cells against
PostgreSQL and MySQL under PL.14's slot locks; the tests of
`pietto-execution` and `pietto-jobs`, built in the same image and run on
the host's qualified ext4, their two qualified-storage tests first; from
L5 the probes cell, which joins the engine cells in the drivers'
requalification (PL.141 (2)); and the server cells, the PostgreSQL and
MySQL routes' owner tests of `pietto-exec` in release builds, whose
records and server logs must equal the `0.2.3` oracle's, run by up to
three PostgreSQL and two MySQL workers, each a campaign of its own that
holds one of its engine's slot locks. The probes cell runs the tree's execution probes on the
wheel, in fresh prefixes made from the lock's exact wheels under CPython
3.13.13, those that need a server against the pinned PostgreSQL 18.7 and
MySQL 8.4.13 images under PL.14's slot locks, each family judged by its
own checker, and every family must be accepted: the six families of
`tests/_pietto_execution_api_probe.py`, among them `postgres_tls`, the
TLS cells of both PostgreSQL routes with two CAs and three server
certificates that the cell makes at run time, equal to `0.2.3`'s facts
but for RG-SW-23's registered cell; the MySQL witness
`tests/_pietto_execution_api_mysql_native.py`; the rows routes' public
port `tests/_pietto_execution_rows_public.py`; the Phase70 joint
acceptance on both engines; and the DuckDB matrix's public producer
`tests/_pietto_execution_duckdb_native_public.py`, whose public sub-cases
pass but RD-PL150-5's, whose shadowing
`_duckdb` module the route no longer checks. The probes cell runs after
the other cells and before the server cells, and each starts with the host's load below 8 and
the sandbox pools paused; the server cells read the oracle's bytes from a
cache that the lead refills from a live oracle before the Gate 2, byte
for byte against any entry it holds; an entry counts only where its key,
the digest of every input of the oracle's run, equals the run's, and a
run whose bytes depend on the clock is never cached. Every other
difference fails the Gate 2 unless the candidate's register holds it.

From L4 the release recipe is in the tree, and its workflow
`.github/workflows/rust-release.yml` runs each day on `main`'s head and, by
`workflow_dispatch`, on the release commit, never on a push (PL.141 (3)). It
builds each of the four platforms' wheels twice, in independent jobs: Linux
x86-64 and aarch64 in the `manylinux_2_28` images pinned by digest by
`tools/native/release/build-manylinux.sh` (Rust from `rustup-init` checked by
sha256, maturin by hash, `auditwheel`), the same command that builds Gate 2's
qualified wheel; macOS arm64 at deployment target 11.0, checked by
`delocate-listdeps` (delocate by hash, `tools/native/release/requirements-macos-check.txt`)
and its `LC_BUILD_VERSION`; Windows x86-64 with MSVC and a static CRT, checked
by its import table, its C++ compiled with `-experimental:deterministic`
from `0.2.5`, so that the names MSVC gives anonymous namespaces and
lambdas do not depend on the runner image. Each wheel passes
`tools/native/release/check_wheel.py`
(tag, abi3 floor, one extension, RECORD and selected build paths) and, for the
first replica, `tools/native/release/smoke.py` on CPython 3.13 and 3.14.
The Linux and macOS checks reject the workspace and toolchain prefixes
listed in the release workflow. MSVC can retain the fixed Windows runner
paths in the extension. This check does not exclude every path.
The compare job requires each platform's two wheels byte-equal and keeps one
set with its `SHA256SUMS` as the run's artifact; the installs job resolves
`pietto` from that set and `0.2.3`'s pure wheel with pip and uv on each
platform's interpreters, where CPython 3.12, below the abi3 floor (SW-28), and
free-threaded 3.14t must get the pure wheel (`tools/native/release/install_matrix.py`). Nothing is
cached, signed or uploaded elsewhere, and the token is read-only.
`tests/test_release_native_wheels.py` owns the two checks' rules and
`tests/test_ci_workflow.py` the workflow's pins. The release profile,
`[profile.release]` in `rust/Cargo.toml`, keeps `overflow-checks` off
(lead, 2026-12-12; PL.161 (9)): the audit found no path where an integer
that a user writes wraps, since parsing checks every range and the proofs
use checked arithmetic, while turning overflow checks on costs 15–25% in
the measured workloads and changes the wheel's bytes with no visible effect.

The [native size comparison](references/native-size.md) records the
package-specific release settings, their tradeoffs and how to repeat
the measurements.

The crate graph layers the crates: base crates depend only on base crates,
compile crates also on compile crates, runtime crates also on runtime crates,
nothing depends on the shell `pietto-native`, and only the shell depends on
pyo3. Pietto's own crates forbid `unsafe` except at reviewed FFI sites:
`pietto-winfs`, `pietto-adbc` and, from L3, `pietto-native` deny it
instead, and each site allows it itself with a `SAFETY:` comment, in
`pietto-native` only the Arrow C Data import of `src/arrow_ffi.rs`
(R-W9-27). Third-party `unsafe` and
bundled C/C++ fall under the crate policy: every registry requirement is
exact; every locked package is a member, a crates.io package with a checksum
or a vendored crate at `rust/vendor/<name>` with its reviewed patch; and each
that is not a member has an allowed licence and was published at least 14
days earlier. What the wheel builds, the shell's normal and build graph,
enables no test-only `forge-*` feature and holds no crate admitted as a
dev-dependency only, such as `ruzstd`. The toolchain runtimes that the wheels link are admitted as
such, never as a crate's licence (SW-26): the GCC runtime parts that the
Linux wheels' GCC toolset links in, under GPL-3.0-or-later WITH
GCC-exception-3.1, and the Windows wheel's static MSVC runtime, under
Microsoft's terms for Visual Studio's distributable code; each wheel carries
their notices, which `tools/native/release/check_wheel.py` checks. No
document claims "100% safe Rust".

In Pietto's own crates too, a list or table copied from another project's
files or read from its server, and code that follows another project's code,
get a row in
[THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md#wheels-and-dependencies).
Copy the project's license text unchanged to `LICENSES/`, record it in
`LICENSES/SOURCES.md` and list it under `license-files` in `pyproject.toml`.
`tests/test_release_packaging_smoke.py` checks that these agree. The names,
codes and limits that Pietto's own code picks to work with another system
need no row.

Rust tests live in their crates, and the cross-implementation conformance
corpus in `tests/conformance/`. Output of the Rust sandbox enters `main` only
through Gate 2 and natural CI.

## Phase-end acquisition consolidation

Reuse observations and compatible preparation under explicit input/lifetime
boundaries; rerun independent assertions. Existing owners come first:
`tests/_pietto_repo_facts.py` for process-local immutable source observations.
Session scope is per worker; it does not establish cross-worker sharing.

1. During a Slice, reuse an existing owner when it fits. Briefly record each new
   exceptional acquisition's actual input, assurance purpose, freshness/isolation,
   resource need and owner. Do not force a broad refactor on every Slice.
2. At Phase start/midpoint reserve consolidation effort in the existing route.
   Before the final audit-only boundary and authoritative seal, inspect new or
   changed tests/helpers relative to the actual Phase baseline, including direct
   existing consumers of changed shared owners.
3. Classify repeated acquisition, fixtures/preparation, copying/serialization and
   resource affinity. Consolidate significant compatible work; preserve fresh
   identity, mutation, process-portability and independent source/wheel witnesses.
   Keep evidence-based low-value exceptions with a reason and owner.
4. Reuse current timings and operation counts. Measure bounded before/after only
   for unanswered questions; integrate the ordinary final validation and evidence
   selection, without another mandatory full profile or database matrix. One
   bounded profile is required: the ten slowest in-process nodes of the Phase's
   final natural CI health, each alone under cProfile on a quiet host, reporting
   verifier runs per top-level call, functions called far more often than their
   inputs, and top self time. Each finding is fixed (with a budget or op-count
   test), recorded as debt (owner, latest point) or kept deliberately (reason);
   child-dominated nodes are recorded as such and an unchanged node reuses the
   previous review. The review is advisory.
5. Review exact equivalence/coverage, changed/add/remove/overlay detection,
   duplicate-work reduction, memory and measured total/critical-path cost. Report
   structural improvement, wall-time improvement and no-gain separately.
6. The Phase handoff summarizes migrated/shared/fresh readers, exceptions and
   remaining debt. A material new duplication burden cannot remain unexamined;
   low-value repetition does not justify a new framework. Formal end-to-end
   dispatches include implementation scope/budget before an audit-only closeout.

This routine review does not require a CI health alert. `ci_workload` and
`ci/workloads.toml` remain the execution-requirement/placement owners; sharing
notes never select tests. Scheduler/topology/resource-policy changes still need
existing evidence and separate authority. [C01](spec/validation-consolidation-c01-v1.md)
bootstraps this procedure without rewriting closed Phase67/S03 history.

## Performance observations

`tests/_pietto_harness_performance.py` holds three explicit observations,
none of them a test or a CI gate: the compile-time benchmark (`compile`), the
startup observation (`startup`) and the ten-node profile (`profile`). Its
docstring is their method and validity rule; timings are never assertions.
An installed release is observed through a product root whose `src` links to
the installation's `site-packages`, so two releases run on one interpreter:

```bash
mkdir REL && ln -s "$VENV/lib/python3.13/site-packages" REL/src
PYTHONHASHSEED=0 python tests/_pietto_harness_performance.py startup --directory OUT --product-root REL --wheel WHEEL
python tests/_pietto_harness_performance.py compare BASE/report.json OUT/report.json
```

The native startup baseline, taken on 2026-12-12 with the `startup` command
of this file on Linux x86-64 (WSL2, 32 CPUs), CPython 3.13.13,
`PYTHONHASHSEED=0`, one warmup and five timed passes, the two releases one
after the other and every pass ending at a one-minute load of 3.1 to 3.26
(both reports valid): the `0.2.3` pure-Python wheel against the `0.2.5`
release wheel `pietto-0.2.5-cp313-abi3-manylinux_2_28_x86_64.whl`
(43,613,141 bytes, SHA-256 `afc59662ff1db6ebf8d6d4e8a15b6732a605dc09c7319739674cca6580a78949`).
Each command runs in a fresh interpreter; the time is the median from start
to exit and the memory the peak resident set size.

| Command | `0.2.3` | `0.2.5` |
| --- | ---: | ---: |
| `pietto --version` | 179 ms, 37.9 MiB | 38 ms, 30.9 MiB |
| `pietto check --project` | 456 ms, 58.0 MiB | 41 ms, 43.8 MiB |
| `pietto emit-sql --project` (one owner) | 680 ms, 74.8 MiB | 47 ms, 53.9 MiB |
| installed `pietto` package | 15,411,961 bytes | 112,757,642 bytes |

About 20 ms of the native `--version` goes to `importlib.metadata`, which the
CLI imports to look up its own version (measured alone in a fresh
interpreter): recorded as the measured lever, not scheduled.

## SQLite target validation

The Linux runtime jobs and the Windows `sql-h-z` shard use
[`scripts/ci_sqlite.py`](../scripts/ci_sqlite.py) for the standard library's
`sqlite3`. It checks the `libsqlite3-sys` archive against `rust/Cargo.lock`
before compiling its SQLite amalgamation into the job's temporary directory.
Each job checks the loaded version and calls `percentile_cont` before the
plan and value tests run. The wheel builds its own copy of SQLite.

For qualification on Linux x86-64 use CPython 3.13.13 with a dynamically
linked `_sqlite3`. In a fresh test environment with the wheel installed,
run `python scripts/ci_sqlite.py --qualified` with a fresh `RUNNER_TEMP`
and a writable `GITHUB_ENV` file. The optional `--crate PATH` supplies
the same locked archive offline. The script builds a shared library with
the release image's compiler and checks the full identity in a subprocess.
Use the resulting `LD_LIBRARY_PATH` in the test environment. Verify it
again in any worker that starts with a clean environment. An interpreter
with SQLite built in cannot select that library by changing the search path.
Keep the original interpreter for creating frozen 0.2.3 database fixtures.
SQLite records the writer version in their file headers.

`tests/test_sql_sqlite_native.py` qualifies the SQL of
[SQLite single files](language.md#sqlite-single-files) and
[SQLite projects](language.md#sqlite-projects) in process (D78.03, PL.47).
Each cell emits one program, as a single file with the SQLite backend or as a
project module with the SQLite project adapter, runs the SQL with the
standard-library `sqlite3` on a test-owned `:memory:` database of `STRICT`
tables, and judges the raw result against an oracle written before the run: a
literal expected result, the pure BAG/NULL equality oracle, or Python's own
comparison operators with NULL as unknown. A test without SQLite checks that
each literal `where` oracle of one comparison, NULL test or bare `Bool` field
keeps the rows those operators keep. The cells cover each form of the subset
on `Int`, `Text`, `Bool` and `Float` values with NULLs, duplicates, order with
its NULL placement, `limit`, empty inputs and the reviewed golden, and premise
controls break one premise each. A coverage law reads the emitted bytes and
requires a cell for each clause and value type of every comparison, NULL
test, connective and order direction in the emitter's vocabulary, not one
cell per operator. Native errors, for a name the database lacks and for the
`STRICT` and `NOT NULL` fixture premises, are judged by class, code,
`sqlite_errorname` and text.

Project cells run the program of each single-file law cell again as the
module of an explicit-module project whose emission contract describes the
fixture table, with the same oracle. Parameter cells add a query parameter of
each type in `select` and `where`, an optional one bound to NULL and to a
value, numbers given by first read rather than declaration, the signed 64-bit
extremes, a negative zero and a decomposed accent; each value is bound at the
`server_index` and carried by the `physical_type` of the document's
`parameter_uses`. Aliased cells read a table whose name holds a backtick and
whose contract maps each field to another column, with a backtick, a space,
a double quote, a keyword or another field's name, so the SQL must name the
contract's table and columns. Project SQL writes `COLLATE BINARY` where
single files assume the `BINARY` collation, so each project cell that reads a
`Text` field runs again on a `COLLATE NOCASE` column with the same oracle; the
`Bool` and `REAL` premise controls keep their meaning in project mode. A
second coverage law reads the adapter's SQL AST of each verified project
artifact, which renders its bytes, requires a cell for each clause and type
of every column, query parameter, comparison, NULL test, connective and key
direction, for each literal type and aggregate in the adapter's
vocabulary and for a table that an `or` reads
[through a subquery](spec/sqlite-project-v1.md#indexes-of-an-or-over-texts-and-times).
It asserts that `COLLATE BINARY` stands exactly at each `Text` comparison
and key, or for a comparison at the column in that subquery that decides
it, and that each aliased statement names the contract's
table and columns. A project record keeps the values it bound, and the judge
refuses a record of other values.

Each native test makes one native observation and records it as a user
property: a cell its source, fixture, SQL bytes and raw rows (`cell`), a
project cell these and its bound values (`project_cell`), a golden statement
its name, fixture, SQL bytes and raw rows (`golden`), and a
native error its source or insert, its SQL or parameters and the class, code,
name and text (`native_error`, `premise_error`). The build observation is the
`sqlite_build` property. A runtime witness fails a native test at teardown
unless it made exactly one observation on the measured build, whatever class
is declared, or none on a refused build, where only `hosted-refusal` lets a
native test start; so a cell that returns before it runs is never passed.
Once the library is built, the cells need no Docker, engine lock, network
access or external server.

The target requires release `3.53.2`, its source id and all 46 ordered
compile options, including `COMPILER=gcc-14.2.1 20250110 (Red Hat 14.2.1-11)`.
`QUALIFIED_SQLITE_BUILD` in `tests/_pietto_sql_sqlite.py`, the wheel and the
job store check that identity independently. The authoritative pytest
gate uses CPython 3.13.13. Row 9 of validation runner acceptance records
the observed build. The cells run only when the running library is
that build. On any other build an explicit SQLite class decides what the
observed refusal does, as the storage classes of the
[job store](#phase68-s11-job-store-validation) do for their own premise:

- `hosted-refusal`: the asserted refusal is the result, and no cell runs;
- `qualified`: the test fails with `PIETTO_SQLITE_REQUIRED <category>`;
- `report`: the test skips with `PIETTO_NOT_RUN sqlite-native <category>`, so
  a cell that did not run is counted, never passed.

The category names the first part of the identity that differs:
`SQLITE_BUILD_RELEASE`, `SQLITE_BUILD_SOURCE` or `SQLITE_BUILD_OPTIONS`.
`--pietto-sqlite-class` or `PIETTO_SQLITE_CLASS` declares the class; a conflict
or an unknown value fails closed, and the storage class never declares it.
With neither, hosted CI (`GITHUB_ACTIONS=true`) is `hosted-refusal` and any
other run is `report`; hosted `verify` refuses any `PIETTO_NOT_RUN` skip. A run
meant to qualify the build declares `qualified`, so a missing build fails it.
The authoritative validator declares `qualified` for its pytest gate
([validation tiers](#validation-tiers)) and refuses a conflicting
`PIETTO_SQLITE_CLASS` before any gate, as it refuses a conflicting storage
class. It has no pre-check of the SQLite build: its storage pre-check
observes the job store's build constant, not this one, so on another build
that passes that pre-check the native tests fail the pytest gate, and the
validation has started. On every runner
the judge's self-test with fabricated outputs, the forged-build refusals, the
class resolution, the Python oracle agreement and the coverage laws run, and
the laws emit the program of each cell except the premise controls; so do the
SQL and golden byte tests of `tests/test_sql_sqlite_emission.py`. A cell
emits its own program only under `hosted-refusal` or on the measured build:
under `qualified` or `report` on another build the module fixture fails or
skips before the cell starts.
[Validation runner acceptance](spec/validation-runner-acceptance-v1.md) row 9
states where the premise holds.

`tests/test_execution_api_sqlite_file.py` qualifies the
[SQLite file route](execution.md#sqlite-file-route) under the same class,
with the platform as one more part of the identity (`SQLITE_PLATFORM` when
it is not Linux x86-64). Its native cells run the route over files that
each test builds under pytest's base temporary directory, malformed and
hostile ones included, and need the `arrow` extra, which is an installation
premise and not the build's: the authoritative validator's pytest
environment, like every CI job's but the `Qualified 3.13` job's, installs no
extra, and `tests/test_ci_results_governance.py` requires it to be
Arrow-free. Without
PyArrow, `qualified` and `report` skip these cells with the counted line
`PIETTO_NOT_RUN sqlite-native ARROW`, while another build or platform still
fails `qualified`. Under
`hosted-refusal` the `native` fixture checks the route's own refusal before
any file opens. A different build or platform gives `PIE-R2002`
`engine_build_mismatch`. On the measured build without PyArrow the fixture
requires `PIE-R2001` `dependency_missing` for both a query that reads a
table and one that reads only literals. After checking the refusal it skips
the native cells. With both premises met the cells run. Each defence and value check has a
cell that breaks it, on a file where a file can, and the session's cell
checks that the attempt installs its own authorizer before `BEGIN`.
Control cells show the harm behind several: an index that returns a row
its table lacks, a planted type or NULL, an index expression that the
integrity check runs past the authorizer and between two deadline checks,
`immutable=1` reading old rows, a writer during the attempt. The
judge in `tests/_pietto_sql_sqlite.py` compares each result's column
names, types and nullability and each value's Python type and zero sign,
which Python's `==` would let through, and
`tests/test_harness_execution_api.py` requires it on every runner to accept
the honest result and refuse every fabricated shape. Gate 2 qualifies the
route's cells in an arrow-ready run: on the integration host it runs
`tests/test_execution_api_sqlite_file.py` once more with
`--pietto-sqlite-class=qualified` in an environment with the `arrow` extra
on the measured build, and accepts that run only with no skipped test.
Natural CI's `Qualified 3.13` job runs the file in its environment with the
`arrow` extra under the qualified class, requires a case of it that ran and
admits no skip in it; every other CI job that runs it asserts the refusal.

`tests/fixtures/sqlite/postgres_replay_v1.json` keeps the PostgreSQL byte
replay (D78.08): the rows that one campaign on a PostgreSQL 18.6
image returned for the PostgreSQL bytes of every law cell and golden
statement, each program with `sqlite.table` swapped for `postgres.table`.
It holds each entry's statement sha256, columns, type OIDs, rows and
divergences, the fixture tables the run loaded, the run's identity and the
file's own regeneration method. On every runner, with no database,
`test_each_postgres_replay_binds_the_bytes_it_ran` re-emits each PostgreSQL
statement from the tree and compares its sha256, checks the fixture rows,
and judges the saved rows against the cell's prewritten oracle by the replay
rule: Pietto types kept, carriers by type OID (`numeric` only in a column
that projects a bare `Float` literal), rows as a sequence or a bag, and a
zero sign as the one declared divergence `ZERO_SIGN`, because a `STRICT`
`REAL` column stores `-0.0` as `0.0` while PostgreSQL keeps the sign. No
command regenerates the file
([golden-fixture policy](spec/golden-fixture-policy-v1.md)): when an
entry's bytes, fixture rows, oracle or carriers change, the test fails, the
changed entries run again under a reviewed preregistration delta and
D78.08's conditions, and a reviewed edit replaces only those entries and
the source block; every unchanged entry keeps its saved rows.

`tests/fixtures/checks/check_replay_v1.json` keeps the rows that the
PostgreSQL 18.6 and MySQL 8.4.12 images returned for the fixed statements of the
[data rules of a project](language.md#data-rules-of-a-project): for each rule of
the two projects of `tests/_pietto_sql_check_project.py` the sha256 of its two
statements, the count and the violating rows, with the seed and the rows of the
tables; `keys` holds the same of the one `references` rule of that file's `keys`
project, whose `Decimal` keys have other digits, and `chars` that of the three rules of its `chars`
project, which compares a `char(n)` with a `varchar`, from the images of PostgreSQL 18.7 and
MySQL 8.4.13.1. On every runner, with no database,
`test_the_saved_server_rows_are_those_of_the_oracle` and
`test_a_char_beside_a_varchar_has_the_saved_rows_of_their_values` emit the statements again,
compare each sha256 and judge the saved rows by the Python oracle
`tests/_pietto_sql_check_oracle.py` or the values of the two columns. No command writes the file: when a
statement changes, the test fails, the statements run again on both images, where
none may give a warning, and a reviewed edit replaces the entries.

`tests/fixtures/sqlite/postgres_replay_r1.json` keeps SQLite B2's replay
(R1) by the same rules for what the first file does not hold: the
single-file T2 cells and every project cell that the PostgreSQL project
pipeline emits, each over a PostgreSQL contract derived from the cell's
SQLite contract, with its bound arguments and the type OID, format and bytes
the client sent for each. It also lists the project cells that pipeline
refuses and what R1 does not verify.
`test_each_r1_postgres_replay_binds_the_bytes_it_ran` derives each contract
again, re-emits each statement and its arguments, requires every refused
cell to stay refused, decodes the sent arguments, and judges the saved rows
by the same rule, where a cancelling `avg` may differ from the compensated
oracle only as one of the left-to-right sums the file lists (`AVG_ORDER`).

`tests/fixtures/sqlite/postgres_replay_r2.json` keeps the replay of SQLite
B2's second tier (R2) by the same rules: each cell of S14's range-proved
arithmetic and S15's windows that the PostgreSQL project pipeline emits,
none with an argument, the cells that pipeline refuses with each blocker's
code and detail, and what R2 does not verify.
`test_each_r2_postgres_replay_binds_the_bytes_it_ran` binds it as R1's test
binds the project cells, requires each refused cell to keep its blockers,
and admits no declared divergence other than `ZERO_SIGN`.
`test_each_r2_row_number_entry_has_no_peers` runs each `row_number`
entry's SQLite statement again on the measured build with `RANK()` in its
place and requires the same rows, so a saved number does not depend on how
peers are ordered.

`tests/fixtures/sqlite/postgres_replay_r3.json` keeps the replay of the
JOINs of SQLite B2's second tier (R3) by the same rules: each JOIN cell
that the PostgreSQL project pipeline emits, S14's arithmetic over joined
rows among them, over the two tables of its fixture and a contract of two
sources, none with an argument; the cells that pipeline refuses at a
`Bool` key, with each blocker's code and detail; and what R3 does not
verify. `test_each_r3_postgres_replay_binds_the_bytes_it_ran` binds it as
R2's test binds its cells, each fixture table by table, and requires each
refused cell to keep its blockers.

`tests/fixtures/time/engine_replay_v1.json` keeps what a server returned for
the calendar calls, one entry in `targets` for each server that ran them,
today PostgreSQL 18.6 and MySQL 8.4.12 images: the values and the type of every form
of `tests/_pietto_sql_time.py` over its rows, in a single file and a project,
and the failure of each row whose result leaves the calendar. Its `filtered`
keeps what PostgreSQL 18.7 did with an `add_months` beside a condition that excludes
the row, and with a test inside the call. `duration_replay_v1.json` beside it keeps the
same of PostgreSQL 18.7 and MySQL 8.4.13 for the forms of
`tests/_pietto_sql_durations.py`, and `instant_replay_v1.json` for those of
`tests/_pietto_sql_instants.py`, for each storage of an `Instant`.
`tests/test_sql_time_engine_replay.py` emits both statements of a form, compares
their sha256 and judges the values by Python's `datetime`. No command regenerates
these files, by the same rules.

## DuckDB native qualification

The [DuckDB Arrow route](spec/duckdb-arrow-route-v1.md) is qualified in
process (D79.07) by a matrix preregistered and frozen before any cell ran.
`tests/_pietto_execution_duckdb_native_cases.py` names its fixtures and
cells: dependency identity, the request checks, the capture's caps, types
and values, every comparison operator, caller mutation after the call, the
read-back of each session setting, close, cancellation, deadline and setup
failure, the absence of any extension, file or network effect, and result
labels and multiplicity; for B2 grouping and aggregates with the `sum`
boundaries, `having`, order and limit, predicates, literals and
parameters, labels named like capture columns, the capture and memory
bounds at the limits, every other entry point, and rule two; and for the
second tier (preregistration v7) `Date`, `Timestamp` and `Decimal` values,
literals, parameters and their refusals, `Int` and `Float` arithmetic with
its checked failures, batch reading at the byte and row boundaries, around
the reader's end and at its peak, several inputs and JOINs, one source read
twice, the declared key check and its peak, and refused JOIN forms.
`_pietto_execution_duckdb_native_oracle.py` writes the expected values
without DuckDB or PyArrow, evaluating B2's and the second tier's statements
by Pietto's own laws.
`_pietto_execution_duckdb_native_probe.py`, which ran each installation
unit, U0 without the extra, U1 the tree's code with the pinned `duckdb` and
`pyarrow`, U2 and U3 the installed wheel on CPython 3.13.13 and 3.12.13,
instrumented the Python implementation's private objects and retired with
it in `0.2.4`; preregistration v8's results stay its record.
`_pietto_execution_duckdb_native_public.py run` runs the frozen U2 unit's
processes through `pietto.execution`'s public names and PyArrow alone,
without the sub-cells that only the Python implementation had, each in a
fresh `-I -B` interpreter, the no-effect cell in a network namespace with
empty `HOME`, `TMPDIR` and working directory, and adds two public cells,
cancellation from another thread and a deadline; `judge` judges the facts
of one run, or compares two runs, with the frozen checker's own matchers
against the regenerated oracle. Preregistration v10 froze the four helpers
with v8's `expected.json`, unchanged, and ran `run` and `judge` once on
`0.2.4`'s native wheel on CPython 3.13.13, beside `pietto-execution`'s
session witness `the_session_reads_back_what_0_2_3_sets` (now
`the_session_reads_back_what_it_sets`, over several `resources`), which reads
the extensions, settings and catalogs on the route's own connection:
every public sub-case passed but C24's `overflow after batches forward`
(RD-R-W9-51) and C03 c, whose shadowing `_duckdb` module the route no
longer checks or loads, so its query completes (RD-PL150-5), and
cancellation and the deadline ended as `CANCELLED` and `DEADLINE` (its one
unit accepted on its first attempt on 2026-12-09).
`_pietto_execution_duckdb_native_check.py` judges only the saved outputs,
rows as bags, as tie classes under `order by`, as sub-multisets of the
boundary class at a `limit` and as sub-multisets of the whole result where
a statement fails after whole batches: ACCEPTED, DEGRADED, the first law
that refused, or VOID, which keeps every output; a void or failed attempt
is never rerun under its run id. No Docker, engine lock or network access
is used.

Preregistration v11 keeps the U2 cases, fixtures and checker. The public
producer generates v8's expectations in isolation, then applies five
explicit changes. C23 sums cents to `0.36` with nullable
`decimal128(38, 2)`. C26 matches one pair on equal Decimal keys, giving
the non-null integer 1. Its three unsupported right joins still fail
with an updated suggestion about differing precision or scale. Freeze
the new expectations and the current specification separately from the
historical oracle's specification digest. Compare all other facts with
the previous run, including the two recorded divergences.

Preregistration v14 keeps all 633 public cases and the frozen matcher.
The public producer builds on v11. C24 now expects the ten signed rows
of `int sign forward`. C26 expects six rows for `right join forward`,
including both unmatched customers. Fourteen other refusals in C22,
C23, C24 and C26 keep their codes and locations with updated suggestions.
Freeze these expectations before the run and keep both recorded divergences.
Qualification requires the formal Gate 2 run on the candidate wheel and
its accepted receipt. The focused Arrow tests cover the additional forms
outside this matrix.

Preregistration v15 retains all 633 cases and v14's matcher. Only the two
C26 refusals for a RIGHT JOIN with a parameter or NUL in its condition
change their suggestion about supported relations. Derive both new document
digests from the prior bytes by changing that sentence alone. Check the
additional windows, set operations, relations and aggregates separately on
the installed wheel.

Preregistration v16 retains the 633 cases and matcher. C22 A3 reaches the
input check, where an unexpected NULL prevents execution. In C23 the
unsupported decimal field still fails and the hint also lists UUID. In C24,
`range forward` reaches the engine and fails on overflow, while
`int param forward` returns its ten sums. Derive each new document from
a baseline run on a bounded input and independently check the restored
domains and SQL spans. Retain the other expectations and both recorded
divergences. Check table-free VALUES and the arithmetic combinations
outside the matrix in the route and emission tests.

Preregistration v17 retains the 633 cases, their fixtures and the matcher,
and applies one rule in `read_fields`: the capture holds and checks the
fields that a statement reads, an input has no limit of rows, and the
attempt checks declared keys. P0's filter reads `id`, `amount` and
`price`, so the input without `ok` in C02b, the eight forged `note`
columns of C06 and the inputs of C05 b, d and g are now admitted, and so
are the two inputs of C27 that were beyond a limit. The four C26 inputs
that repeat a key end the attempt with `PIE-R2007`
`source_key_duplicate` in the phase `source`, before the statement.
Neither matrix nor fixtures then reach the byte limit; the route tests
check it, and the refusal of each forged column, on a query that reads
the column. Retain the other expectations and both recorded divergences.

Preregistration v18 retains the 633 cases, their fixtures and the matcher,
and applies one rule in `read_fields`: the attempt checks only the keys on
which the statement relies. `count()` counts the joined rows themselves, so
three of the four C26 inputs that repeat a key return the rows that the
oracle computes: `key zeros`, `self join key repeated` and `key shared input`.
`key repeated` also sums a field of `orders`, relies on the key of
`customers`, and is still refused. Retain the other expectations and both
recorded divergences.

Preregistration v19 retains the 633 cases, their fixtures and the matcher, and
changes one column type: the `sum` of a `Decimal(12, 2)` in C23 `sum decimal
forward` is a `decimal128(31, 2)`, as on PostgreSQL and MySQL, where it was a
`decimal128(38, 2)`. Its value is the same. Retain the other expectations and
both recorded divergences.

Preregistration v20 retains the names of the 633 cases and the matcher, and follows
the rules that changed since v19. A `limit` needs an order in which no rows
tie (`PIE-S2389`): four statements order by one more column, and C19's `tie
boundary` and `no order limit` are refused. A Float key, `min` and `max` show 0.0
for either zero. C22's A1 and T3, C23's `wide decimal` and `having timestamp`, C24's
`mixed` and C26's `right join parameter` compile and return the rows that the
oracle computes, C22's A2 stops at its unbound parameter, and the NUL alone refuses
C26's `right join nul`. C24's two
overflows after the first rows end the attempt before its first batch, under the
engine's class (`InvalidInputException`), because the route fills DuckDB's buffer
first. Of the two recorded divergences only C03 c's (RD-PL150-5) is left.

Preregistration v21 changes the installed U2 PyArrow identity from 26.0.1 to
27.0.0. It keeps DuckDB 2.0.1, v20's 633 public cases, fixtures, expected
results and matcher, including the single C03 c divergence (RD-PL150-5).
Both public cancellation and deadline checks must pass.

On every runner, `tests/test_harness_execution_api.py` regenerates the
oracle in a fresh interpreter with no DuckDB and requires the checker to
accept each unit's honest report and refuse every fabricated shape. Where
PyArrow is installed it also runs the statements of C15, C17 to C24 and C26 on
the candidate wheel and judges them, so that a change of a rule changes its
expectation in the same commit. The
four helpers are the bytes that a preregistration freezes and its run
runs: a change to one of them, to the specification or to a pin needs a new
preregistration and a new run. The route's pytest owner
`tests/test_execution_api_duckdb_arrow.py` skips its PyArrow cells when
PyArrow is absent. Those cells use the engine bundled with the candidate
wheel. Natural CI's arrow-ready cell runs seven real `duckdb_arrow`
queries covering filters, a grouped aggregate with `having`, `order by`
with `limit`, predicate arguments, `Int` arithmetic, `Date` and `Decimal`
fields filtered by a `Date` parameter, and an inner JOIN over two inputs.
The generated forms' engine owner
`tests/test_harness_generated_forms_engines.py` also needs the Python
`duckdb` oracle from the `engine-oracle` dependency group, included in
`dev`. The integration host installs that group alongside `execute-duckdb`
and uses `--pietto-sqlite-class=qualified` with no skips. The `Qualified 3.13`
job requires all cases to pass, at least one case for each of the four
DuckDB functions and at least one other case per file.
[Validation runner acceptance](spec/validation-runner-acceptance-v1.md)
row 10 states where the premise holds.

## Explicit target conformance

After the Phase66 Slice2 infrastructure publication, applicable acceptance needs
both the existing compiler gates and successful PostgreSQL/MySQL conformance.
The [case manifest](../tests/_pietto_target_conformance_cases.py) covers 75
cases per target. The [emission fixtures](../tests/_pietto_sql_emission.py)
define 277 API documents and six console witnesses per target. Read
`expected_status` with the target supplied. A fixture's original name can
still include `blocked` after its SQL becomes supported. For example, both
targets now return the original IDs, including ties, for
`V_result_blocked/order_expression` ordered by `id + 1`.

Use the receipt for the commit under review for the outcome counts.
The earlier slice counts below apply only to their original manifests.
Default pytest remains offline; it runs the fixture/observer/config/receipt unit
checks without Docker or database discovery. Real execution is explicit and
installs the given maturin wheel of the checkout (CI passes its run's own) into
a fresh environment, whose children must load only its glue and extension:

```text
UV_PYTHON=3.13.13 uv run python tests/_pietto_target_conformance.py run --target postgres --wheel dist/pietto-*.whl --pins tests/phase66_target_pins.json --evidence-dir /tmp/pietto-target-postgres-new --run-id local-check --run-attempt 1
UV_PYTHON=3.13.13 uv run python tests/_pietto_target_conformance.py run --target mysql --wheel dist/pietto-*.whl --pins tests/phase66_target_pins.json --evidence-dir /tmp/pietto-target-mysql-new --run-id local-check --run-attempt 1
```

Use new owned evidence directories outside the repository. The fixed pins,
local Docker endpoint, linux/amd64 platform, finite cases, deadlines and exact
resource cleanup are specified by the [facility contract](spec/phase66-isolated-target-conformance-facility-v1.md).
The same checked-in pins run on a historical or a containerd-backed Docker image
store, because the [image identity compatibility contract](spec/phase66-target-facility-docker-image-identity-compatibility-v1.md)
verifies whichever immutable identity that store actually exposes and binds the
owned container to the exact validated runtime image. No daemon reconfiguration,
image-store switch or repin is needed or permitted.
No arbitrary DSN/image/SQL input, missing-environment skip, automatic retry of a
failed target, host administration or shared-image cleanup is provided.
`verify-receipts` is data-only; CI verifies both same-run receipts, transferred
bytes and successful compiler/target prerequisites through its strict aggregate.
Local compiler, local target, CI compiler and CI target results are separate.
This facility preserves its six Slice2 legacy/control cases and also consumes
the installed Slice3 scan/projection pipeline: production public artifact bytes,
independent data-only decoding, unchanged submission and complete typed BAG
observations. Slice3 added twelve cases and thirteen public artifact variants;
the [Slice4 contract](spec/phase66-slice4-named-shared-producer-scopes-terminal-output-emission-v1.md)
extended its publication manifest to fifteen cases and twenty-six public documents per
target, including six successful named-chain variants and seven structural-only
BLOCKED variants. Compiler failures have independent no-submission evidence.
The decoder checks actual immediate CTE terminals while retaining final physical
source provenance. Environment observations include identifier limits/case; pins,
acquisition limits and workflow commands remain unchanged. R03 joint JOIN/ORDER/SET
execution remains assigned to Slices7/10/11.


The [Slice5 fixed-value/native contract](spec/phase66-slice5-fixed-values-physical-type-anchors-server-parameter-use-mapping-v1.md)
set the A–S19-case/46-public-document denominator:30 VERIFIED,
3 INPUT_REJECTED and13 BLOCKED per target. Private receipts require v2 native
prepare/execute/session/argument/terminal/close-send evidence and exact harness inputs;
historical v1 is not new transport proof. MySQL query submissions use pinned low-level
native methods, including zero parameters. Fixed BEGIN/rollback and identified manager
operations retain their ordinary purpose. A native failure never falls back to a cursor.
Part A focused prerequisite and final whole-candidate target manifests are separate.


The [Slice6 row stage contract](spec/phase66-slice6-row-scalar-let-where-on-context-emission-v1.md)
emits one generated SELECT per actual original stage block: ordered LET bodies, a
TRUE-only filter body and the final projection, with explicit pass-through columns and
`p{index}` / `s{n}` / `t{n}` / `c{i}` naming. Admitted row values are field and LET
references, existing literals and parameters, unary signs, signed-Int `+` `-` `*`,
approved same-logical-type comparisons, `is null`/`is not null` and Boolean `and`/`or`.
Scalar Bool stays three-valued and only a predicate root consumes TRUE. A finite
emission-local interval is checked at every node against the actually selected physical
type, so an overflowing intermediate is rejected even when the final result fits. The
old single-projection shapes keep byte-identical SQL. The current exact denominator is
T–V22 cases and61 public documents per target:39 VERIFIED,3 INPUT_REJECTED,19 BLOCKED.
`L_emission_blocked/where_later` and `O_named_later/producer_filter` migrate from the
not-yet-implemented WHERE blocker to independently checked successful queries, and
`T_row_direct/truth_table` witnesses all nine ordered three-valued AND/OR pairs on both
fixed targets. A focused run of one or more cases uses repeated `--case` arguments and
its receipt records `full_manifest: false`; only a complete manifest is acceptance
evidence.


The [Slice7 value-bridge/JOIN/EXISTS contract](spec/phase66-slice7-value-bridge-join-exists-outer-nulling-terminal-output-emission-v1.md)
emits one generated SELECT per JOIN occurrence with capture-free `m{n}` input aliases,
the ordered effective ON of retained relationship equalities then the authored
predicate, and EXISTS/NOT EXISTS around the complete right terminal. A published port
keeps its carrier's storage and value domain and only gains the possibility of NULL;
only a matched-pairs INNER narrows a nullable carrier, and only for a direct comparison
operand of a top-level AND conjunct. PostgreSQL admits all seven kinds inside their
approved domains including restricted FULL; MySQL FULL stays a typed non-support with
no usable SQL while its neighbouring kinds still emit. The current exact denominator is
W–V25 cases and69 public documents per target, and it splits by target for the first
time: postgres49 VERIFIED,3 INPUT_REJECTED,17 BLOCKED; mysql48 VERIFIED,3
INPUT_REJECTED,18 BLOCKED. `O_named_later/self_join` and `V_row_blocked/match_join`
migrate from the not-yet-implemented JOIN blocker to independently checked successful
queries. R03 repeated/shared JOIN joint execution is delivered here; ORDER and SET
joint execution remain with Slices10/11, and the amended R11/C09 membership differences
remain with Slices8/9/10/11. Grouping, windows, DISTINCT, ORDER/LIMIT and SET remain
BLOCKED for their own Slices.


The [Slice8 grouped/global aggregate contract](spec/phase66-slice8-grouped-global-satisfying-aggregate-emission-v1.md)
adds native GROUPED/GLOBAL aggregation, its satisfying stage and the aggregate result
representations. `GROUP BY` binds the actual input expression rather than an output
alias or an ordinal, GLOBAL emits none, and ONLY_FULL_GROUP_BY stays on with no
`ANY_VALUE` or representative-row repair. `count`, `count_distinct`, `min` and `max`
emit their own spellings; `sum`/`avg` keep one exact typed blocker everywhere,
including behind a named producer or a membership right side. The current exact
denominator is V–Z35 cases and107 public documents per target: postgres81 VERIFIED,3
INPUT_REJECTED,23 BLOCKED; mysql79 VERIFIED,3 INPUT_REJECTED,25 BLOCKED. Five fixed
aggregation relations are loaded by the same fixture manager. Only the GROUPED/GLOBAL
branch of the amended R11/C09 ledger closes here; window/QUALIFY, LIMIT and SET
membership remain with Slices9/10/11, and windows, DISTINCT, ORDER/LIMIT and SET
remain BLOCKED for their own Slices.


The [Slice12 complete-artifact contract](spec/phase66-slice12-complete-emission-artifact-dual-denominator-sql-range-queries-v1.md)
adds no emitter, no public format change and no target case. It adds one private
inspection module, `project_sql_emission_inspection`, whose factory binds a runtime
artifact to its prepared request only after the complete verifier passes and then answers
forward (subject or origin to SQL ranges with their source associations) and reverse (byte
position or half-open byte interval to every overlapping range) queries by bounded linear
scans of the retained ranges. The installed emission probe exercises that view inside the
generation child before export, so the required same-child origins include it; the target
denominator stays 60 cases and 181 public documents per target.


The [Slice13 project emit-SQL CLI contract](spec/phase66-slice13-project-emit-sql-cli-explicit-contract-atomic-output-v1.md)
adds the installed public `pietto emit-sql --project ...` command through one private
coordinator, `project_sql_emission_cli`, over the unchanged plan, emission, verification
and serialization owners. The package smoke runs the installed console as a real
subprocess over the README example project (JSON, text with `--output`, one rejection).
The target facility adds the `CLI_console_emission` case: the copied emission probe in
`console` mode runs the installed console entrypoint through `runpy` inside the isolated
installed interpreter for six frozen witnesses, and the receipt identifies each console
document by SHA-256 against the API record of the same input. The target denominator is
61 cases and 187 public documents per target (181 API-generated and 6 console documents).


The [Slice14 private emission observation contract](spec/phase66-slice14-private-emission-observation-process-integration-v1.md)
adds the private module `project_sql_emission_portable_schema` (the closed record table,
limits and primitive encoders, data only) and two test helpers that the wheel does not ship:
`tests/_pietto_sql_emission_pure_boundary.py` (bounded raw and parsed-mapping decoding,
documented relations, a records-only re-rendering that the SQL, tokens and ranges must
equal, with its own copy of the pipeline's tables, scalar call templates and aggregate
spellings (D77.54, PL.60), and the immutable range-lookup view; it imports only the
schema and the shared MySQL sum form law (`project_sql_emission_sum_forms`), neither of
which imports the compiler) and
`tests/_pietto_sql_emission_portable.py` (runtime export from a verified artifact and
independent runtime correspondence). The differential process registry gains the `phase66`
matrix family, whose probe copies `_pietto_sql_emission.py`, `_pietto_sql_emission_differential.py`
and both helpers into relocated and installed cells and reports the three modules' same-child
origins under `phase66_module_import_origins`: the schema from the cell's source and the
helpers from beside the cell's batch child. Six
requests are added per available interpreter and no cells; the target denominator is
unchanged and no private document enters a receipt.
Both helpers and the registry's `phase66` family retired with the compiler-differential
family at the native switch (`0.2.4`).

The [Slice15 conformance contract](spec/phase66-slice15-expanded-target-differential-metamorphic-conformance-v1.md)
adds the target case `M_metamorphic_composition` and `cases.check_relations`, which checks
ten metamorphic law families across the VERIFIED submissions of every full-manifest run
(after the case loop, as a `case_execution` failure) and in strict receipt verification;
the laws read no case oracle and add no receipt bytes. The receipt file ceiling is 33 MiB
(34,603,008 bytes). The target denominator is 62 cases and 190 public documents per target
(184 API-generated and 6 console documents).

The unnumbered [pre-Slice16 corrective closure](spec/phase66-pre-slice16-completion-corrective-closure-v1.md)
adds the case `G_scan_row_domains` (PostgreSQL inheritance, a view and a partitioned root,
created by `cases.row_domain_setup` after every inherited relation) and the variants
`A_window_named/use_local` and `V_join_full/null_keys`; each witness declares only the
fields it reads so every document stays inside the unchanged 33 MiB ceiling. The target
denominator is 63 cases and 195 public documents per target (189 API-generated and 6
console documents). Its partitioned-root witness also executes a wide `lag` default, so each
target's own window value width is checked by the full manifest.

The current post-Phase69 receipt reader reserves 34 MiB (35,651,584 bytes).
The expanded successful scalar/temporal corpus measured 34,646,977 bytes for
PostgreSQL and 34,659,873 bytes for MySQL; the bounded reserve covers those
complete receipts. The historical Slice15/Slice16 sizes above remain their
original measurements.

The current receipt format is `pietto.target-conformance-receipt.v3`, which the
owner approved on 2026-10-14. v3 stores each public emission document once, in its
`generation.emission.records[]` entry. Before v3, each `cases[].variants[]` entry
also held a byte-identical copy of that document. A v3 variant keeps only
`variant`, `public_sha256` and its submission counts. Strict verification binds
each variant to the single generation record with the same case id and variant,
checks that the variant's digest matches that record's bytes, and reads only the
record's bytes for every later check. A v2 reader rejects a v3 receipt at the format
identity, and a v3 reader rejects a v2 receipt the same way. A v3 variant that still
carries `public` is refused. The 34 MiB reserve does not change, and the format
change adds no compression, sharding or document trimming. When v3 was introduced,
the harness's offline synthetic receipts measured 34,647,171 bytes (PostgreSQL) and
34,660,067 bytes (MySQL) in v2 and 17,642,772 and 18,184,260 bytes in v3, 49.08% and
47.54% smaller. With the Phase70 batch-2 variants, the early native full-manifest run
on 38865a75 wrote v3 receipts of 20,884,179 bytes (PostgreSQL) and 21,305,016 bytes
(MySQL).


The post-publication residual supplement keeps that denominator and receipt format. Its
`A_window_frame/range` witness retains both original outputs and adds one literal-carrier
window output with an independent all-ones/int8-or-LONGLONG oracle. R-A expression versus
materialized-field rules, R-B independent row images and R-C multiple scoped window owners
are documented in the [current corrective disposition](spec/phase66-pre-slice16-completion-corrective-closure-v1.md#post-publication-residual-supplement).
Changed production or authenticated probe bytes require fresh full target receipts; old
successful receipts remain historical evidence, not proof of the supplement.

Phase71 adds the case `L_relation_collect` (S08 AC-F7, delivered by S12): twelve Collect
programs (`closed`, `captured`, `topk`, `ties`, `hidden_nullable_key`, `siblings`,
`distinct_let`, `grouped_let`, `parent_order_limit`, `text_quoting`, `int4_child`,
`decimal_child`) over three relations that `cases.collect_setup` loads on PostgreSQL only.
PostgreSQL emits and executes each one; MySQL refuses each Collect read with one
`PIE-B1003 collect_not_admitted`, so no MySQL relation is loaded and no MySQL
query is submitted. Each PostgreSQL result is checked against the literal oracle
(`_pietto_execution_nested_oracle`), which states the expected values from the authored
rows and a hand-written model of each program, never from Pietto's SQL. Tied rows have no
compared order, a LIMIT boundary tie accepts any member of the right size, and each
parent row of a closed let is judged on its own. The strict public decoder reads every
nested range, column, `R27` demand and lateral `R23` requirement and refuses any other
shape. Receipt v3 keeps its format: the observer writes a PostgreSQL array as one closed
`{"kind": "array", "items": [...]}` cell of scalar or null cells (a NULL array is the
`null` cell), and the strict reader refuses any other cell. The target denominator is 72
cases and 235 public documents per target (229 API-generated and 6 console documents):
PostgreSQL 201 VERIFIED, 25 BLOCKED and 3 INPUT_REJECTED; MySQL 182 VERIFIED, 44 BLOCKED
and 3 INPUT_REJECTED. The variants need a fresh full PostgreSQL 18.7 target run (D71.11).

The retained-collection case `L_retained_collection` adds two PostgreSQL
programs over three separately authored relations: cross-module Unnest retaining
a sibling through an ordinary JOIN, and outer JOIN carry with both present and
absent containers. Its independent oracle compares physical count/array cells,
BAG multiplicity, logical nullability and exact column/OID correspondence; a NULL
container is distinct from count 0. MySQL refuses both programs before submission
(two Collect blockers, plus one Unnest blocker in the expansion variant).
It brought the full denominator to 73 cases and 237 public documents per target
(231 API-generated and 6 console): PostgreSQL 203 VERIFIED, 25 BLOCKED and
3 INPUT_REJECTED; MySQL 182 VERIFIED, 46 BLOCKED and 3 INPUT_REJECTED.
Later cases and MySQL forms brought it to 74 cases and 280 public documents
(274 API-generated and 6 console), which this guide did not record: PostgreSQL
256 VERIFIED, 15 BLOCKED and 3 INPUT_REJECTED; MySQL 197 VERIFIED, 74 BLOCKED
and 3 INPUT_REJECTED.

The case `V_join_nullsafe` (Phase77 S06) joins two aggregation relations with
`same_value` in the `on` of an INNER, a LEFT and a RIGHT JOIN, with NULL keys on
both sides, and both targets emit and execute all three. Its oracle states the
matched NULL pair, the null-extended rows and the public nullability, which
`same_value` narrows under no kind. With MC E4B's two `Float` fields as a whole
SELECT item, `V_row_blocked/float_arithmetic` (`ratio + ratio`) also emits on
MySQL. The manifest at that point had 75 cases and 283 public documents per
target. Of the 277 API documents, PostgreSQL had 259 VERIFIED, 15 BLOCKED
and 3 INPUT_REJECTED. MySQL had 201 VERIFIED, 73 BLOCKED and 3 INPUT_REJECTED.

The execution-API native family additionally exercises all eight child types,
source-free retained siblings, and a grouped child producer expanded and filtered
by an actual bound header parameter. The server's log shows that an attempt with a list asks
for its encoding alone before the statement.

The S13 final-flat Unnest domain is additionally exercised by the existing
PostgreSQL execution-API native family: CROSS, INNER, LEFT, a source-free LEFT
bundle, and a refusal of `max_rows`. Those cases use
the independent basic-leaf literal oracle and scalar PostgreSQL metadata;
they do not stand in for this complete target manifest or for the Collect
carrier/IPC consumers. A synthetic receipt-checker unit result is never native
execution evidence.

## Faults of the servers

[`scripts/server_faults.toml`](../scripts/server_faults.toml) has one row for each fault of PostgreSQL
and MySQL that the emitted SQL or a route works around; its head says what a row holds. A comment
`// server fault: NAME` stands at each place of the Rust code that decides or writes the repair, and
`tests/test_repo_server_faults.py` holds the tags to be exactly the faults that the accepted releases have.
Single files and projects often write the same repair by two pieces of code, and each has a tag; where one
mode has none, `one_mode` in the row says why. A verifier states the rule by itself and has no tag.

```text
python3 scripts/server_faults.py mysql
python3 scripts/server_faults.py postgres --image postgres@sha256:... NAME ...
```

This runs the rows on the accepted release, or on the image named, and prints `there`, `gone`,
`REPAIR FAILS` or `WITHHOLD` for each. It needs Docker, the image on this computer and nothing else,
starts one container without a network, and takes two to three minutes; on the integration host start it
under `engine-slot`. The exit code is 1 where Pietto's own form gives other rows than the table expects or
where a row must be withheld, and 2 where a row's setup fails or no server runs, such as without the image.

- **A new repair** brings its row and its tags in the same commit: the smallest statement that
  you found, run on the accepted release, and the repaired text with the form that `pietto emit-sql`
  writes for a program over the same tables. Write that program and look: a repair that covers some
  values and not others says so in its row. `FORMS` in the test holds such programs.
- **A new release** is run before it is accepted. Add it to `wrong` or `right` of each row. The
  test then fails for a fault that is gone until its repair is deleted, with the verifier's rule and the
  sentences of the pages. One statement shows that a fault is there, and not that all of it is gone:
  before you delete a repair, run the campaign that its entry in [the decisions](decisions.md) names.
- **A row without SQL** says `withheld`: its statement can lose the connection, by itself or under a
  setting that any session may make, and the vendor has published no repair. The script also runs each
  public statement with `big_tables` and with a small `tmp_table_size`, and prints `WITHHOLD` where one
  loses its connection: take its SQL out of the row before you commit it. Give the script a table of your
  own with `--withheld FILE`; without one it prints `not run`.

## Preregistered plans for a MySQL form

A form opens in MySQL SQL only after a differential against PostgreSQL that was
fixed before it ran. `tests/_pietto_harness_generated_forms_plan.py` is that
differential. A plan is a Python file that names the form:

```python
from _pietto_harness_generated_forms_plan import Plan

PLAN = Plan(form="the product of two Floats", expression="{x} * {y}", type="Float")
```

The expression reads the fields of the tables `t` and `u` (`FIELDS`). The tool
writes the form at every clause of its template, alone and beside each admitted
form of `BESIDE` that can stand there, as a single file and as a project; `kind`
is `"aggregate"` for `sum({x})` and `"window"` for `sum({x}) window(...)`. It
draws the tables: empty ones, both zeros beside equal wide Text keys, duplicates
and NULL, extreme values, Floats whose sums leave the range, 3,000 rows, and
one-row tables for the combinations of the values in `EDGE`, at most 200 of
them. The one-row tables run only for the form alone, and only in the default
session and in the one with MEMORY tables. `clauses`, `edge`, `pool`,
`programs`, `data` and `settings` narrow or extend that. A `Program` may also
hold the two statements themselves, for a shape that no program emits yet.

A test between fields of two kinds, as `{a} == {m}` over an `Int64` and a
`Decimal(12, 2)`, can go wrong in MySQL where one side is looked up in a key of
the other. For such an expression the tool draws values that a key of the other
kind, or the one type that MySQL compares both in, takes for equal: 2 beside 1.5,
0 beside -0.01, 25,000,000,000 beside 9,999,999,999.99, a day beside the half second
before it. It writes the test in one row and across two, against a source and against
a relation that MySQL stores. It writes each of them again with either side pinned to
each of these values, as `m == 1.5`, because MySQL hands the constant on to the other
side and looks it up there. The report names a pin as a neighbour. `pool` replaces
the values, and with them the pins. A `Timestamp(n)` field has n digits of a second;
only a single file reads it.

Install the wheel that emits the form, then:

```bash
python tests/_pietto_harness_generated_forms_plan.py prepare PLAN.py... --directory NEW
engine-slot postgres -- engine-slot mysql -- \
  python tests/_pietto_harness_generated_forms_plan.py run --directory NEW
python tests/_pietto_harness_generated_forms_plan.py report --directory NEW
```

`prepare` fixes the digest of each plan (its programs, tables, settings and
rule of sameness), refuses a plan with a mistake, such as a value that its column
would not give back, compiles, and prints how many statements each target
refuses, before any slot is taken. `engine-slot`, a tool
of the integration host, holds the slot locks. `run` starts one container of
each engine from the local images, compares every MySQL result with
PostgreSQL's in twelve sessions, and stops within 14 minutes. One hold takes
about 1,000 statements through every setting: one plan with the whole template,
or several narrow ones. The settings that it did not reach run in the next `run`
of the same directory. It refuses a plan that changed after `prepare`, and
`report` says so. The exit status is 0 only for a complete run of unchanged plans
without a difference, in which each statement was judged over some table with
rows, no hold of the directory lost a server and the last one cleaned up its
containers; the report names what failed.

The MySQL sessions are those of `SETTINGS`: the semijoin strategies with
TempTable and with MEMORY tables, temporary tables that must go to disk, small
buffers, other join orders, and each `optimizer_switch` turned but those of
`UNTURNED`. Each connects with `utf8mb4_0900_ai_ci`, an ordinary client's
collation, which must not decide about a text; the columns have
`utf8mb4_0900_bin`. Each session reads its values back before its results
count. The switches of `PINS` are turned off only for a statement that fixes
them itself.

Rows are compared in order only where the program promises it, with NULL where
the target puts it, and otherwise as a multiset; a Float by its bits; a failure
by its kind. A merged column, a group key say, shows `0.0` for either zero ([one
zero](language.md#one-zero)), so a `-0.0` there is a difference. A sum or an
average of Floats may differ by as much as another order of adding the members
of its class can round, and the cell then counts as `same within rounding`; the
number of rows and every other column are compared as always.

The template asks PostgreSQL for the members of each summed class: the rows that
a group read, or the partition of a window, also where its frame is smaller. All
rows are one class where a key of the partition is computed, and for a group
over the window. A form that computes with a `min`, `max`, `sum` or `avg` of
Floats, as `max({x}) * 2.0` does, gets no class: each sign of a zero and each
rounding counts as a difference, the report says so, and the plan then needs
programs of its own. A `Program` of your own names such columns in `merged` and
`sums`, counted from 0,
and may give the query of the summed values in `members`; without it, all
the values of the fields that the program names are one class, which is right
for a sum of plain fields alone.
A
column of `sums` that the statement does not have leaves that program unjudged;
`merged` may name more columns than there are.

Four outcomes judge nothing: `left to the plan`, where one engine fails to
compute a value that a plan may leave uncomputed; `left to the row order`, where
one engine fails because its order of adding Floats leaves the range; a
timeout; and `no room`, where the disk or the memory of the server was full
(MySQL's errors 1021, 1030 and 1114, PostgreSQL's 53100 and 53200). A statement
that MySQL cannot run is always a difference. `report.json` keeps the failure
behind each difference beside its outcome.

The report counts the cells by clause, neighbour, mode and setting, and shows
each kind of difference as one program with few rows, or says that it has no
example yet; another `run` makes more. Read its last part before you open a
form: what a target refuses, the pairs and forms that the template never writes,
the cells that nothing judged, the settings that did not run, left statements out
or wrote nothing to disk, the plan steps that never showed, and the clauses where
both engines always fail.

## Local runtime OOM protection

The [Interlude V Slice1 guard](spec/validation-performance-interlude-v-slice1-wsl-oom-emergency-guard-v1.md)
adds `--oom-guard {auto,on,off}` to the validator. Local supported Linux/WSL auto mode
supervises each gate in its own process group; CI auto mode and explicit off retain the
old execution path. The guard leaves startup worker selection, its ceiling
(`PYTEST_MAX_RESOURCE_WORKERS`, under [validation tiers](#validation-tiers)) and loadfile
unchanged. A resource-pressure abort is not a semantic/test failure. It is an incomplete
validation start and must be recorded distinctly as exit 75 / `RESOURCE_PRESSURE_ABORTED`.
There is no automatic retry or dynamic resizing; later recovery requires explicit task
authority. Missing optional PSI/events does not disable available-memory protection.
This safety guard claims no speed gain or guarantee against every OOM.

## CI test placement and reporting

Ordinary tests enter the independent full collection automatically. Declare
special execution needs with `ci_workload` and register their placement in
`ci/workloads.toml`. Explain what the tests cover, how they fail and what
resources they use. See [CI workload governance](architecture/ci-workload-governance-v1.md)
for the current partitions and completion checks.

When updating a Python patch release, move every report producer and
consumer in the same interpreter family together. Reports compare the full
`python_version`. Keep the logical `--python` label and artifact names
stable. [Workflow tests](../tests/test_ci_workflow.py) check the pins.
The separate `Qualified 3.13` job uses the integration host's patch release
and does not produce a partition coverage report.

Coverage checks reconcile the independent collection against all partitions
and their outcomes. Timings and health reports inform investigation only.
They cannot remove tests, retry jobs or establish a database result.
[Validation history](development-history.md) records the earlier partition
schemes, result checks and execution experiments.

<a id="phase68-s11-job-store-validation"></a>

## Job store validation

The job workspace tests call `execution.create_workspace` on a disposable
directory. The observed platform, SQLite build and file system determine
whether the test can exercise a real workspace. The storage class controls
how the tests report an observed refusal of that profile
(`workspace_platform_mismatch`, `workspace_engine_mismatch` or
`internal_workspace_profile_filesystem`).

| Storage class | Outcome on refusal |
| --- | --- |
| `hosted-refusal` | Assert the refusal and stop before the positive case. |
| `qualified` | Fail with `PIETTO_STORAGE_REQUIRED <category>`. |
| `report` | Count a skip with `PIETTO_NOT_RUN storage-positive <category>`. |

Set `--pietto-storage-class` or `PIETTO_STORAGE_CLASS`. Unknown or conflicting
values fail. With neither declaration, `GITHUB_ACTIONS=true` selects
`hosted-refusal` and other environments select `report`. Hosted `verify`
rejects any `PIETTO_NOT_RUN` skip. The [validator](#validation-tiers)
requires qualified storage before starting its gates. Natural CI's
`Qualified 3.13` job includes the `arrow` extra for cases that need PyArrow.

Use disposable workspaces for process termination, fork and contention
tests. Keep the [SQLite target checks](#sqlite-target-validation) separate.
Passing one profile cannot qualify the other.

## Public execution alpha witnesses

The [execution alpha](execution.md) keeps ordinary pytest offline: no database,
Docker, network or installation. `tests/test_execution_api_postgres_rows.py` and
`tests/test_execution_api_errors.py` drive the real public layer and private
owners through request refusals and their order, refused environment and
`PSYCOPG_IMPL`, a missing PyArrow or driver, shadowing psycopg and
psycopg_binary copies, psycopg's own implementation choice (a `psycopg_c` copy
that calls itself binary, whether findable before psycopg is imported or
selected by an earlier import, and the ctypes fallback, each with a control in
which plain psycopg hands it the password), the exact libpq options (channel
binding with TLS) and the 10 second statement limit of the startup options and
of each statement.
Against a loopback protocol stub, the core profile's pinned psycopg shows that
only SCRAM-SHA-256 reaches authentication and no password, hash or token is
sent, and inotify shows that `require` opens no `~/.postgresql` file and a
GSSAPI request no Kerberos input; each law has an unpinned control that proves
the observation sees the unpinned behavior. A stand-in owner drives the
handle's lifecycle: terminal outcomes that stay as reached, finalization and
cleanup failures (`PIE-R3006`, `PIE-R5001`) and dropped handles.
`tests/test_execution_api_queries.py` covers query bundles and values: export
and load under the caller's own records (each record required, the installed
code compared before the bytes are read, changed bytes, mixed records and SQL
text refused, changed inputs under the accepted producer refused before
anything compiles), exact values per slot, repeated calls that share
only the template, invalidation by a patched code identity and the snapshot of
a compiled project, and a fresh `-I` process that loads a bundle whose project
is gone without reading a project file or connecting. These tests need
loopback TCP and Linux inotify, which the integration host and hosted CI
provide. `tests/test_harness_execution_api.py` runs the probe's database-free
consumer cases against the checkout and gives every law of the checker a
damaged fact that it must refuse with that law's reason.
`tests/test_execution_api_results.py` owns public result-schema export,
caller-owned batches and bounded consumption: schema export is non-consuming,
PyArrow is pinned by release and file origin, and no whole-result or stream
surface is added. The original Arrow/result owners continue to cover values,
types, ownership and whole-batch refusal.

Real evidence runs explicitly through `tests/_pietto_execution_api_probe.py`;
its independent checker `_pietto_execution_api_check` judges the raw facts
against literal oracles. `consumer` (Validation Runner Acceptance R4 row 7)
materializes a core and an `execute-postgres` prefix of the candidate wheel from
the S18 wheelhouse and runs the database-free cases installed: among them the
bundle records, loaded facts and refusals, the export and load under a stray
`*.dist-info`, a code change through a copied and edited `pietto` package, and
a loaded bundle refused in the core prefix. `postgres` (row
4: Docker and the pinned PostgreSQL 18.7 image) sets up the server as
documented (the relation, the reader role and its `\password` verifier, TLS
on, the `hostssl` and loopback `host` lines first), adds one role per refused
authentication method, then runs the documented example as written (TLS,
channel binding, SCRAM) and on loopback with `disable`, a bind-safe query and an
early stop (no thread, workspace module or file left), an out-of-domain result,
the trust, password and md5 refusals, the 10 second statement limit while
another session holds a lock (a 60 second deadline and no server-side limit for
the role, so only Pietto's limit can end it; the exact 10 000 ms is pinned
offline) and a dropped handle (its TLS session while the worker runs, the exit
delay of the deadline timer, no session afterwards). It also exports a bundle
from a project copy that it then deletes, loads it once in an empty working
directory and runs it step by step (values 1 and 3, a refused role, the
reader's `SELECT` revoked and granted again, a refused value), and runs the
documented `bundle_query.py`. Natural CI runs the offline
tests of these two families only; its `Qualified 3.13` job runs one shape of
the joint acceptance below on PostgreSQL 18.7. Both families run on the exact candidate wheel before the Slice's
Gate 2 seal, and again whenever any of their inputs changes:
`src/pietto/execution`, `project_public_execution`, the PostgreSQL rows owner,
the shared request and environment checks in `project_execution` (including
`pinned_modules`, `refuse_ambient` and `verify_postgres_deployment`),
`project_compiled_schema`, `project_execution_template`,
`project_arrow_result`, the Example, Query bundles and server-setup blocks of
[Execution](execution.md), or `tests/_pietto_execution_api*.py`. Each
`report.json` records the probe, docs and wheel digests and is archived with
the checker's verdict. Production edits change the semantic build identity, so
installed witnesses use the final code.

What a server's catalog proves for `verify="catalog"` is judged on real servers
by two ignored tests of `pietto-exec`, one for each engine:

```bash
cargo test --locked -p pietto-exec --test premise_verification -- \
  --ignored --exact live_postgres_cells live_mysql_cells
```

They hold unvalidated constraints, partial, expression, invalid, invisible,
wider and `INCLUDE` indexes, views and inheritance against what `"data"` finds
in the same rows, on each route and under both isolation levels. The server and
the ADBC driver come from the environment variables that their comments name.
They run before the Gate 2 seal whenever
`project_premise_verification.rs`, `project_premise_proof.rs`, or the statements
`NOT_NULL_SQL` and `UNIQUE_INDEXES_SQL` change. Natural CI runs only the cases
of the scripted servers and the pinned conditions of those statements.

The Phase70 joint acceptance (S17) runs explicitly through
`tests/_pietto_execution_joint_acceptance.py run --directory NEW --wheel WHEEL
--interpreter CPYTHON --house DIR [--target postgres|mysql|all]
[--shape NAME]...` (row 4: Docker with both pinned images, nothing pulled)
and `... check --report REPORT [--report REPORT]`. One prefix of the candidate wheel with the three route extras serves both targets;
each target then gets one owned container with the public R2 witnesses'
retained-source fixture, and a fresh `-I -B` worker in the prefix runs every
shape of the module's table on each route: compile, bundle export and load, a
pre-connect probe of each operation (a loopback port that only counts
connections, a workspace and a sink that do not exist), the parameter
negatives, then for real each operation whose probe passed: execute, save, the
four R1 entries, save_recoverable then recover (only for a shape of more than
eight rows, so that the prefix fails), and relay_live, with the saved binding's
parameters restated wrongly to R1 and R2 as well. The independent checker
`_pietto_execution_joint_acceptance_check` judges the raw facts against
literal oracles (codes, words, row bags with NULL, and for a `scalar` read of
several rows the server's failure, SQLSTATE 21000, with each route's terminal
facts); it answers ACCEPTED only for the native facts of both targets, from
one campaign or from two single-target campaigns of the same probe, checker,
docs and wheel judged together, and MATCHED otherwise. `--shape` limits a
campaign to the named shapes, and the checker then answers MATCHED with each
other shape pending. Natural CI's `Qualified 3.13` job runs `--target
postgres --shape param_r2` on every pull request and push to `main`, on CPython
3.13.13, with the PostgreSQL image pulled by its pinned platform digest into
the runner's empty image store, as `Target postgres` pulls it. The table holds one shape per admitted family: relation lets
(chain, hidden source, reuse and forward reads), named parameters with their
S04r and S04w positions, computed group keys without and with JOIN, typed VALUES
beside a source and alone (MySQL BLOCKED), closed `exists`, `scalar` (no row,
one row, several rows) and `in`/`not in` reads, correlated `exists`, `scalar`
and `in`/`not in` reads, CROSS, INNER and LEFT LATERAL joins (with a top-1 let),
`in` over correlated ORDER BY/LIMIT lets,
`generate_series` alone and joined with a source (MySQL BLOCKED), header
parameters read inside lets with capture lines, `intersect all` and `except all`
of two JOINs over columns without an index, and one parameterized query
that R2 recovers. `tests/test_harness_execution_api.py` runs each shape's
database-free facts against the checkout and the native steps against a
stand-in owner bound to the real public signatures. Each target's worker stops
after 3,600 seconds; on the batch-3 table, one campaign per target, run side by
side, took about 19 minutes for PostgreSQL (both routes) and 13 for MySQL.

### D71 local native offline profile

The owner-approved local exception uses `PIETTO_NATIVE_OFFLINE=1` with the
existing `UV_PYTHON=3.13.13`, offline dependency cache, whole-campaign `flock`,
one PostgreSQL container, and two-hour ceiling. The default CI profile remains
its existing NAT network and verified cold-cache image acquisition.

The local profile requires the pinned image already in Docker's cache and
uses `--pull=never`. Its sole internal network and the container's IPv4/IPv6
route tables are recorded and checked; an active default route is refused.
The container stays on CPUs 0–7. The default bridge uses the installed `socat`
tool to forward an owned, bounded loopback listener to the verified private
IPv4 endpoint; it neither parses nor terminates TLS. Docker Desktop cannot
publish from this internal-only network, so the withdrawn `published-loopback`
proposal is not a supported transport. The owner-approved Desktop option is
instead `PIETTO_NATIVE_OFFLINE_TRANSPORT=exec-stdio`, usable only with
`PIETTO_NATIVE_OFFLINE=1` and PostgreSQL. It opens an owned host listener on
`127.0.0.1`; each client starts the fixed, non-TTY Docker exec command in the
same verified container, where `/bin/bash` connects only to its
`127.0.0.1:5432` and relays raw bytes. There is no published port, host network,
extra image/container, mount, download, arbitrary host shell, DSN or credential
argv/logging. The listener and no more than sixteen owned Docker CLI children
are closed and reaped before the container/network cleanup. Missing tools,
missing cache, identity drift or cleanup failure cannot become offline evidence.

The target receipt and API offline journal readers rederive the image, sole
network, routes, selected transport, owned container, fixed exec-command
identity, local listener and cleanup chain. A NAT receipt continues to mean the
default CI profile; it is never evidence for this local exception. Earlier
IPE/B4 functional observations remain recorded with their original identities,
while their former offline description is superseded by the explicit
owner-approved isolation recovery and fresh qualified witnesses.
