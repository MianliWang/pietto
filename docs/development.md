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

After publication, use the
[0.2.7 record](releases/0.2.7.md) as a template for the exact commit, tree,
tag, validation counts and skips, interpreter, times, workflow links,
artifact digests, rebuilds, channel readback and dispositions of failures.
Keep credentials and raw process logs out of public records.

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
three slot locks for the whole run, so up to three PostgreSQL and three MySQL
containers may run at the same time, and a campaign owns at most one
container per engine (PL.14). Slot 1 is `flock` on
`/tmp/claude-1000/pietto-docker-campaign-postgres.lock` for PostgreSQL or
`/tmp/claude-1000/pietto-docker-campaign-mysql.lock` for MySQL; slots 2 and 3
add `-slot2` and `-slot3` before `.lock`. A campaign never holds two slots of
one engine, and one that needs both engines takes the PostgreSQL lock first.
These locks replace the single `pietto-docker-campaign.lock`.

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
workers. The usual authoritative entry is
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
verifies again (call-scoped verification, see the
[interlude record](spec/post-phase68-performance-interlude-v1.md)). The
principal `tests/test_project_verification_scope.py` counts
complete runs with `sys.monitoring` and prints up to three call paths for each
over-budget object. Every scope entry must run inside one of its routes (an entry
only an execution owner's attempt reaches is listed with that reason), so a new
entry or memoized verifier adds its route there; a second complete check inside
one call needs a written allowance. Hot verifier loops are bounded by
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
`Qualified 3.13` job (PL.108) runs on uv's CPython 3.13.13, the integration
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

[Dependabot](../.github/dependabot.yml) groups weekly Cargo patch and
minor version proposals separately for each workspace. Review major
versions independently. In the wheel workspace, review `duckdb` and
`libduckdb-sys` separately because the vendored patch and engine contract
must agree. Check the exact manifest pins, both resolutions, upstream
notices and the [support matrix](spec/support-matrix-v1.md) before merging.
A dependency proposal grants no permission to change a target version.

## Native validation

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
`rust/vendor/patches/duckdb-<version>-pending.patch`. With `--check` it
compares and writes nothing; Gate 2 and natural CI's `Native / Rust lint`
run it before the crate graph.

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
`uv.lock`, which locks the tools; and the full-corpus comparison's
divergence register,
`tests/conformance/register.toml`. As the generated, golden and package checks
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
tests, unit tests and doc tests. Its native jobs build on a two-layer cache,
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
still uses.
The Linux wheel that natural CI's Linux jobs install, `Qualified 3.13` and
the Linux comparison among them, is built by the release recipe in the
release's pinned image, so that its bundled SQLite is the qualified build
(PL.138 (8)): its cache is named after the image, whose compilers no cargo
fingerprint holds, and it builds with a fixed `SOURCE_DATE_EPOCH`, since cc's
build scripts rerun when that changes. The other platforms' comparisons hold
each exec cell of the `sqlite_file` route, which admits Linux x86-64 only, to
the route's refusal there (`PIE-R2002` `SQLITE_BUILD`) instead of to the Linux
outcome, and compare its other parts but SQLite's own companion files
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
dependency group. In that environment Gate 2 also runs the `duckdb_arrow`
route's pytest owner `tests/test_execution_api_duckdb_arrow.py` with
`tests/test_sql_duckdb_emission.py`, admitting no skip and no failure.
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
3.13.13, those that need a server against the pinned PostgreSQL 18.6 and
MySQL 8.4.12 images under PL.14's slot locks, each family judged by its
own checker, and every family must be accepted: the six families of
`tests/_pietto_execution_api_probe.py`, among them `postgres_tls`, the
TLS cells of both PostgreSQL routes with two CAs and three server
certificates that the cell makes at run time, equal to `0.2.3`'s facts
but for RG-SW-23's registered cell; the MySQL witness
`tests/_pietto_execution_api_mysql_native.py`; the rows routes' public
port `tests/_pietto_execution_rows_public.py`; the Phase70 joint
acceptance on both engines; and the DuckDB matrix's public producer
`tests/_pietto_execution_duckdb_native_public.py`, whose public sub-cases
pass but RD-R-W9-51's and RD-PL150-5's, the one whose shadowing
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
(tag, abi3 floor, one extension, RECORD, no build-host path) and, for the
first replica, `tools/native/release/smoke.py` on CPython 3.13 and 3.14.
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
direction and for each literal type and aggregate in the adapter's
vocabulary, and asserts that `COLLATE BINARY` stands exactly at each `Text`
comparison and key and that each aliased statement names the contract's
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
native test start; so a cell that returns before it runs is never passed. No
Docker, engine lock, network access or new dependency is used, and no
PostgreSQL or MySQL statement runs.

The target is one measured build: release `3.53.1` together with the source id
and compile options that `QUALIFIED_SQLITE_BUILD` in `tests/_pietto_sql_sqlite.py`
records, the interpreter's SQLite with `COMPILER=clang-22.1.3` (pietto-sql's
constant of that name records the wheel's build, which differs only in
`COMPILER=`). A
version alone is no identity, and the job store's constant is neither imported
nor borrowed. PL.47 qualifies it under CPython 3.13.13 and 3.12.13, which
link that build alike; the authoritative pytest gate runs the cells under
3.13.13, and row 9 of validation runner acceptance records where each
interpreter was observed. The cells run only when the running library is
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
`hosted-refusal` the `native` fixture asserts the route's own refusal
(`PIE-R2002` `SQLITE_BUILD`, before any file opens) and skips the
cell, which has nothing else to run. Each defence and value check has a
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
replay (D78.08): the rows that one campaign on the pinned PostgreSQL 18.6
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
session witness `the_session_reads_back_what_0_2_3_sets`, which reads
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

On every runner, `tests/test_harness_execution_api.py` regenerates the
oracle in a fresh interpreter with no DuckDB and requires the checker to
accept each unit's honest report and refuse every fabricated shape. The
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
`duckdb` oracle from the `engine-oracle` dependency group. The integration
host installs that group alongside `execute-duckdb` and uses
`--pietto-sqlite-class=qualified` with no skips. The `Qualified 3.13` job
admits only the skips for the three DuckDB functions in that file,
each with its reason.
[Validation runner acceptance](spec/validation-runner-acceptance-v1.md)
row 10 states where the premise holds.

## Explicit target conformance

After the Phase66 Slice2 infrastructure publication, applicable acceptance needs
both the existing compiler gates and successful PostgreSQL/MySQL conformance.
Since Slice11 the target denominator is 60 cases and 181 public documents per
target, including the admitted window families, the DISTINCT/ORDER/LIMIT result
boundaries, the six SET forms and their exact non-support boundaries.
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
`PIE-B1003 collect_not_admitted_on_target`, so no MySQL relation is loaded and no MySQL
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
and 3 INPUT_REJECTED. The variants need a fresh full PostgreSQL 18.6 target run (D71.11).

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
MySQL. The current full denominator is 75 cases and 283 public documents per
target (277 API-generated and 6 console): PostgreSQL 259 VERIFIED, 15 BLOCKED
and 3 INPUT_REJECTED; MySQL 201 VERIFIED, 73 BLOCKED and 3 INPUT_REJECTED.

The execution-API native family additionally exercises all eight child types,
source-free retained siblings, and a grouped child producer expanded and filtered
by an actual bound header parameter. Its structural preflight bounds are checked
independently from actual output rows; the parameter does not reduce those bounds.

The S13 final-flat Unnest domain is additionally exercised by the existing
PostgreSQL execution-API native family: CROSS, INNER, LEFT, a source-free LEFT
bundle, and conservative preflight refusal before main SQL. Those cases use
the independent basic-leaf literal oracle and scalar PostgreSQL metadata;
they do not stand in for this complete target manifest or for the Collect
carrier/IPC consumers. A synthetic receipt-checker unit result is never native
execution evidence.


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
This safety guard claims no speed gain or guarantee against every OOM. Interlude IV's
NO_GAIN sharding conclusion remains historical; S2's current evidence can inform a
separately dispatched S3 decision without changing CI here.


## Phase66 G8 native window membership evidence

本节保留 G8 当时的交付边界；当前 Phase66 已完成，后续安排见下方 Interlude V three-Slice route。

[Unnumbered G8 evidence closure](spec/phase66-pre-slice16-g8-window-qualify-native-membership-evidence-closure-v1.md)
补齐 R11/C09 的 native window/QUALIFY membership witness；原 Slice16 re-audit HOLD 是
证据缺口，发现时没有证明 product defect。只加强 A_window_qualify 的两个既有 variants：
selected→SEMI、hidden→ANTI，完整 right terminal 决定 membership，最终只输出左列。
独立 BAG 分别为 [0,1] 与 [BIG,BIG]，F9 同时检查分区、disjoint supports 和独立 ranking。
63 cases/195 documents、189 API+6 console、原 status counts 和33 MiB ceiling 全部不变。

G8 is `COMPLETED / PUBLISHED` only upon successful natural exact-head CI and strict raw
receipt verification on its ordinary publication. Phase66 remains `ACTIVE`; Slice16
requires a fresh re-audit from the G8 publication; its prior HOLD remains history.
N66=16，package/CLI=0.1.0。Phase67 NOT STARTED；v4 planning accepted candidate, not activated。
G8 历史交付当时选择先完成 evidence closure；下列调度状态不替代当前 Interlude V route：
Interlude V Slice1 COMPLETED / PUBLISHED，future slices NOT AUTHORIZED / NOT STARTED。
不要自动重启 Slice16 或 Phase67，也不重新贴回旧 HOLD candidate。


## Interlude V three-Slice execution route

S2 交付时 Interlude V `ACTIVE`, total route = 3：S1 OOM guard 已发布；
[S2 current-suite measurement and runtime optimization](spec/validation-performance-interlude-v-slice2-runtime-cost-reduction-v1.md)
把测量与单一 cell-coordination 优化合并交付，`performance_outcome=MEASURED_GAIN`；
S2 `COMPLETED / PUBLISHED` 以 guarded validation、ordinary publication、自然 exact-head
五-job CI 和 fresh raw receipts strict verification 为条件。S3 `NEXT / NOT STARTED`，
将 CI gate decomposition、evidence-dependent sharding、Dependabot grouping、最终 benchmark
和 closure 合为一个另行 dispatch 的 Slice。Phase66 COMPLETED / N66=16；Phase67 NOT STARTED；
accepted v4 retained；package/CLI=0.1.0。

同四个消费者的 pytest 观察为 562.66s → 176.46s，16 cells/98 requests 在本机可用解释器集合下
逐 request 身份、cell 内顺序和原始输出不变。共享 acquisition 生产窗口为 553.711s → 168.707s，
生产 wall 之和为 568.418s → 656.885s；收益来自已有四 workers 重叠生产，未减少观察工作。
无新增 pool、持久结果 cache、阈值或 admission policy。短实验不能替代 full suite/CI 时间。

本次两次自动重建 `.venv` 是保留的执行偏差；用户只前瞻接受已重建的 CPython3.13.13/locked
环境继续同一 S2。before/after 存在 environment/cache instance discontinuity，不是 fully controlled
比较，不能把数值差异全部归因于补丁。当前依赖版本/import locations 已核对，旧环境未保留的
metadata 仍未知。任务外部 launcher 对所有 project-level uv 命令统一设置 `UV_PYTHON=3.13.13`；
廉价 Ruff 使用已核验 `.venv/bin/ruff`。仅 `--locked` 不禁止环境同步，`--no-sync` 也不证明环境正确。
解释器固定应覆盖所有工具；显式 3.12/3.13 probe children、seed/mode 和 fixture-owned 安装保持不变。
详见 S2 spec 对 Phase66 J04/J05/J06 的消费和 S3 cost/coverage handoff。


## Interlude V CI closure

[S3 decomposition and closure](spec/validation-performance-interlude-v-slice3-ci-decomposition-and-closure-v1.md)
关闭三-Slice Interlude；S1/S2/S3 COMPLETED / PUBLISHED 以最终 sealed publication、全部11个
自然 CI jobs、逐版本 coverage reconciliation 与两份 native raw receipts strict verification 为条件。
Phase66 COMPLETED / N66=16；Phase67 NEXT / NOT STARTED，accepted v4 retained，需要新的
rebind/repository freeze 授权；package/CLI0.1.0。不自动进入 Phase67，不追加 S4。

普通本地 `scripts/validate.py --timings --oom-guard on` 仍执行全部六 gates；CI 使用明确标为
partial 的 `scripts/ci_validation.py gates/run/collect/verify`。S3 当时采用两个分区；后续独立的
[CI remaining-tail maintenance](spec/ci-remaining-tail-rebalance-v1.md) 采用每版本三个 invocations：
`matrix/loadfile`、`standalone/load`、`remaining/loadfile`。仅 Phase65/66 六个独立 mode 节点
使用 native load，从单独 job 的启动即参与逐 node 分发，不再按同文件绑定。共享矩阵成员与
loadfile 不变，各分区保留 resource policy、ceiling4 和独立新鲜根，不复制 semantic observations。
检查与 runtime jobs 并行，Python3.12/3.13/3.14 完成 jobs 必须同时核对依赖 success 和完整报告，
最后 target aggregate 才接收 complete compiler status。无新的池或持久结果 cache。

`collect` 独立获取未分区 U；每个真实分区记录 full-collection identity、实际选中 IDs 及
setup/call/teardown 终态，跨 job 消费者验证 disjoint union 和全部终态。原有 test skips 仍记录，
job 的 skipped/cancelled/failed/missing 不能由报告 PASS 覆盖。JSON report 每份最多8 MiB，
只含 IDs、状态和小型既有 manifest properties，不含 SQL/semantic graphs；一日保留，current
run/attempt/checkout/runtime 绑定，使用既有 pinned raw artifact transport 和 digest-mismatch:error。
它不是来源权威、数据库 receipt 或跨运行结果缓存。

共同 lock/Ruff 由3.12 checks job 执行一次。Pyright 的 effective imports/stubs 没有被证明等价，
因此 production/test typing 均在两版本保留。generated/golden/package smoke 同样各保留一次；
pytest 中的真实 generated-guard consumer 也要求 runtime jobs 保留 Java21。
CI maintenance 的 Gate2 使用一次 Python3.13 coverage-equivalent rehearsal：全部 static gates、
独立完整 collection、三个新鲜分区串行执行并对账，随后 generated/golden/installed smoke 各一次；
所有重负载使用 guard on。
这消耗一个 full-suite-equivalent start，不能再额外跑 monolithic suite 作为“保险”。

当时的 Dependabot 配置（现行 Cargo 策略见[独立工具](#standalone-review-tools)）保留两生态的 daily/timezone/open-PR-limit；仅将 Ruff、Pyright、pytest、pytest-cov、
pytest-xdist 的 minor/patch version updates 组成 tooling group，并将 Actions minor/patch 分组。
major 独立，driver/runtime/target pins 不入 tooling group；不忽略安全更新、不自动合并、不升级版本。
分组节省尚未观察，只能报告配置与代表性匹配检查。

S1/S2 的计数和 S2 环境事件保留在独立历史记录。S3 使用新的受限 ledger；每个 project-level uv
命令仍由任务外部 launcher 固定已核验 CPython3.13.13，CI 使用各自明确的 interpreter。
决策教训是区分 waiting/CPU、invocation-local reuse、runtime-dependent gates 和真实 node coverage；
冻结前还必须查全 script inventories 的直接 readers。具体时长分开记录 pytest、gate、job、critical
path 与 summed runner time，不从一次 hosted run 推出版本因果或稳定 p95。

CI 的 setup-python 对每个逻辑 family 使用确切 patch（3.12.14 / 3.13.15 / 3.14.10），因为 coverage/report
上下文按完整 `python_version` 严格相等核对：PR #81 的 3.12 collection 记录 3.12.14，而同 family
的聚合消费者被浮动 `"3.12"` 解析为 3.12.15，因此被拒绝。升级 patch 时同一 family 的全部
producer/consumer/target 站点一起改（`tests/test_ci_workflow.py` 守护）；不放宽相等性，
不回到 minor 浮动选择；`--python` 逻辑标签与 artifact 名称不变。
Windows job 不产生 report，不属于这些 family；3.12 安全补丁没有 Windows 构建，Windows 3.12
固定为最后一个有 Windows 构建的 3.12.10，Windows 3.13、3.14 与 Linux 同为 3.13.15、3.14.10。
`Qualified 3.13` job 不用 setup-python：uv 0.11.19 安装集成主机的 CPython 3.13.13（PL.108），
它也不产生 coverage report，不属于这些 family。

CI runtime 使用 `--durations=30 --durations-min=1`，另从实际 pytest reports 输出有界的慢节点、
文件累计耗时和 worker 摘要；setup/call/teardown 与 child start/finish 分开，时序不取自 parent
收到报告的时间。计时不进入 coverage schema 或 native receipts，也不决定成员。fixture 依赖分组
与耗时平衡是不同问题：同文件封装可能串行化独立测试，完整报告正确不代表调度已最优。


## 当前 CI workload governance 与 Phase67

[CI governance v1](architecture/ci-workload-governance-v1.md) 取代R1的当前placement；旧段落保留历史。
当前六个分区是 shared-acquisition/loadfile、
general-runtime-1/2/3/4/5/loadfile（general-runtime/default 拆成五份，拆法见上面的治理文档，
三分片的来历见[插段记录](spec/post-phase68-performance-interlude-v1.md)，五分片见治理文档）。普通local validator仍不改变selection；pytest.ini只注册marker。
新special节点用ci_workload声明class/family/group/profile，registry负责placement；无placement即拒绝。
新ordinary自动纳入实际U。添加测试时说明扩展的assurance、预计资源影响及正负检查，不要求精确秒数。

coverage v2保存resolved descriptor table/indices与policy身份，独立于health v1；旧coverage v1只属历史。
managed canonical store与它的passive observer随compiler-differential族在`0.2.4`退役，现在没有测试产生managed
production；owner shard至多一个独立cell manifest且production等于它，synthetic stores与memo reads不算重复。
health通过required报告与GitHub Job Summary进入正常CI；最终aggregate只读获取current runtime summaries
和bounded main history，artifact字节按ID/size/digest/context验证。只有此job有actions:read，无写权限。
health不足历史可为INSUFFICIENT_EVIDENCE；slow正确结果不失败，不自动调参、改配置、retry或省略测试。

三个Package jobs各在独立环境跑真实PyArrow26.0.1 probe，completion要求完整readiness；core安装与CLI
仍无Arrow。开发机统一外部launcher固定既有project解释器，隔离实验明确指定现有解释器，禁止环境重建。
本次Gate2仅一次3.13完整equivalent：static、独立U、四分区串行、全部对账/health、auxiliary和精确输入匹配的
两解释器小probe；不能另加monolithic/full3.12/cold-matrix。本期 [brief](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/brief.md)、
[Slice01](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-01.md) 与 [lessons](references/engineering-lessons.md) 供后续phase消费。

## Phase67 private result product checks

From `0.2.4` these checks are retired: the installed result product run
(`_pietto_results_product` and `_pietto_results_consumer`, its steps in the
three `Package` jobs, completion's `--product` and
`ci_validation.py check-product`) and the aggregate's replay of the
Phase67 consumer (Slice14) left with the Python implementation that they
observed, and the Rust crates' tests and the conformance corpus witness the
result layer. This section and the Slice sections after it, through
Slice16, record what the checks did while they ran.

[Slice02](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-02.md) 在普通 Arrow-free tests 中检查 retained contract/producer identity；
三个 Package jobs 另在 fresh isolated3.12/3.13/3.14 环境安装 locked core dependencies、candidate wheel，
然后按原 hash lock 安装 PyArrow25.0.1（Slice02历史路径；当前S13见下）。原九组 SDK probe 保持；新增 installed product consumer 使用 `-I`，
核验全部实际 Pietto import origins、当前 source input closure、14组测值/负例及 run context。
completion 必须消费独立 product artifact；coverage、health 和 SDK report schema 不变。
新增 src 文件改变 native package input fingerprint，必须取得当前 head 的 fresh native receipts。

协作约定：用户提交 terminal Slice report 后，协调 ChatGPT 在同一回复审查并给出下一份完整 English prompt；
HOLD 则给出 focused continuation 或 consolidated decision sheet。执行代理在当前授权终态停止，
不因这条协调约定自动开始下一 Slice，也不引入 scheduler/automation service。


## Slice03 private result contract 与轻量过程记录

[Slice03](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-03.md) 增加三private owners：stdlib-only pure boundary、checked exporter、独立runtime correspondence。三个Package jobs及completion沿用现有required product report；不得把pure PASS、metadata或canonical bytes当作producer binding authority。比较两runtime的完整documents，排除外部evidence envelope；native inputs随新模块改变，必须消费fresh自然CI receipts。

每个后续Slice在原外部ledger旁记录轻量JSONL步骤及中文成本摘要：meaningful step的start/end/recovered/note，workflow/step/parent、起止/monotonic elapsed、timing basis、purpose、sanitized action、outcome/reason/retry、evidence refs、budget categories。长命令启动前写start，结束后写同step end；ledger仍唯一计数权威，raw logs留外部。报告区分Slice观察窗口、命令时间、HOLD/user wait、CI wall与runner sum，parent/child不重复相加；缺失时间明确unknown。终态附evidence-linked步骤/成本摘要和下一Slice至多三条改进建议，历史缺口不否定正确执行的product gates，不自动增加benchmark、豁免或scope。

## Slice04 scalar result检查

[Slice04](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-04.md) 沿用同一private consumer，默认Arrow保留signed producer width，显式request按完整int_range判断无损；Bool行carrier与logical batch不同，finite Float64按IEEE bits验证signed zero。原23product与9SDK案例独立保留，新案例通过同一report/damage/input-origin链；core仍Arrow-free，codec格式及batch limits保持。native普通文件准备统一预检，不重跑已绿gates改善计时。

## Slice05 Text result检查

[Slice05](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-05.md) 沿用required product consumer：38个命名案例与36个report-damage controls，同步末端exact assertions；原9 SDK组、30product cases和6份canonical文档保留。新增4份Text/mixed文档完整bytes在local及downloaded CI报告跨runtime比较。UTF-8/offset资源和NULL槽由真实PyArrow25.0.1验证（已封存的Slice05测量）；普通pytest保持Arrow-free，fresh native receipts仍绑定当前input closure。

## Slice06 Decimal result checks

[Slice06](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-06.md) 的shared参数域扩展与private结果层属于一个候选、一次author/Ponytail review和一次完整3.13 equivalent。required product报告扩展至47个命名案例/45个damage controls，两个local与natural-CI运行时比较原10份及新增4份canonical完整bytes。context/traps/flags、实际scaled coefficients、retained-buffer先检查与constructor/checker拒绝层均有独立见证；core保持Arrow-free。

## Slice07 private meaning与结果验证

[Slice07](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-07.md) 先以Arrow-free acquisition/preparation/result vertical关闭Q2，再跑Timestamp/UUID矩阵；public/default缺meaning仍拒绝。new scalar owner改变package input closure，因此仍需fresh native CI，旧native manifest未扩为新高precision/temporal查询。required product消费者验证56cases/54damage controls，原14份与新增4份canonical完整bytes跨local/CI双runtime比较；默认UUID与显式binary16具有同一neutral contract。

## Slice08 finite scalar与midpoint验证

[Slice08](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-08.md) 在原required consumer新增8组，精确64product/62damage controls，保留9SDK和原18份完整canonical documents，新增4份mixed/nullable文档。positional snapshots同时记录ordinal、label、type、values与validity；重复label不用dict列oracle。合法empty absent buffer先经full structural validation再跳过零长度值扫描，非空检查不减。actual文档scanner与current lifecycle读者在full前执行；midpoint文档进入final tested tree，费用/raw/native终态保留外部ledger。

## Slice09 bounded finite reader验证

[Slice09](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-09.md) 复用S08 fixtures和单一scalar checker，usage由同一次validated traversal返回；verify_batch原返回None行为保持。required product精确74groups/72damage controls，9SDK组及22份neutral完整documents不变，新增reader模块由实际installed origins/input closure消费。source失败使用真实from_batches iterable；稀有close/StopIteration/控制流异常明确标为test injection。初组就覆盖unknown/short/extra、empty≠EOF、late error及cleanup；actual doc scanners/current reader/typing inventory在full前执行。四分区、自然15jobs及fresh native receipts仍必需，native package-members新增reader路径不豁免33MiB限制。

## Slice10 CPU协议验证

[S10](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-10.md) 将required product扩为84groups/82实质damage controls，保留9SDK和22全文。真实consumer与wrapper计数/注入控制分别标明；native输入closure随interop模块刷新。自然CI观察允许foreground串行预取已上传raw，最终required inventory/context/bytes与三个data-only native strict仍完整执行，提前下载不证明成功。

## Slice11 ingress验证

[S11](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-11.md) 沿用required consumer，严格92product/90damage及9SDK，原22documents四runtime全文一致。独立SDK native fixture与producer rows配对，不经producer mapper重建Arrow输入；接受点、原raw-reader lease、source/delivery终态与layout-specific cost分别观测。S09/S10直接manifest readers、typing/lifecycle及实际doc scanner在full前检查。

## Slice12 private IPC验证

[Slice12](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-12.md) required product为102groups/100实质damage controls，九SDK和22份完整neutral文档保持。S01 boundary-prefix见证仅说明Arrow短流可读；产品framing与caller extent各自拒绝对应损坏。原S11 launcher/guard验证双runtime实际wheel/origins，Git/network由supervisor闭合；local candidate不宣称发布或native执行。

## Slice13 optional Arrow extra 与安装隔离

[Slice13](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-13.md) 通过唯一 `pietto[arrow]` 选择精确
`pyarrow==26.0.1`（已发布 `0.1.10` 为 `26.0.0`），默认 locked setup 与既有core `.venv` 保持Arrow-free。
三个Package jobs由 `scripts/package_smoke.py --dist-dir ... --extra-env ...`
各构建一个wheel/sdist，先在全新core环境验证无PyArrow、lazy imports、真实缺依赖
拒绝及原CLI/SQL，再在另一个全新prefix以候选wheel的 `[arrow,execute-duckdb]` 安装
（D79.07；裸 `--extra-env PATH` 即该arrow-ready单元，其installed check另跑七条真实
`duckdb_arrow` 查询并核对字面结果：B1的过滤，B2的分组聚合加`having`、`order by`
加`limit`、字面量与两参数过滤，第二层的`Int`算术、按`Date`参数过滤的`Date`与
`Decimal`字段及输入元组上的inner JOIN），每个 `--extra-env interop-X=PATH`
另在全新prefix安装 `[arrow,interop-X]`（D80.05）；各单元只按自身locked closure取
`ci/` 哈希允许清单中的块预装。hash-pinned
requirements仅预置并校验tested dependencies，随后wheel extra完整解析，不使用 `--no-deps`
绕过selector。独立SDK9、product102/100及原22份neutral全文仍走既有required reports。

已发布 `0.1.10` 的实测矩阵只覆盖Linux x86-64、CPython3.12/3.13、PyArrow26.0.0；本checkout的PyArrow26.0.1由三个Package jobs在CPython3.12/3.13/3.14上检查；不是环境marker或其他平台
支持承诺。安装日志记录exact wheel SHA、distribution metadata与resolved site-packages
origins；raw/native闭合分别证明CI产物与既有native设施；除arrow-ready单元那几条进程内
DuckDB查询外，不宣称数据库执行安装测试。

## Slice14 fixture与captured-native replay

[S14](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-14.md) 在原installed product consumer加入八组，固定110/108，
保留九SDK及22份neutral全文；普通pytest仍offline。新helper仅显式加载闭合test-helper集合，
小child复制该集合并移动TABLE projects，production origins必须来自同一installed wheel。

原aggregate严格验两份完整native receipts后，复用S13 `_install_extra` 安装当前wheel[arrow]
到独立3.13环境，再消费八个原执行观察；不重跑110组或SDK。sidecar≤2MiB且位于pair-only
目录外，raw artifact总数28；其自身失败、上传或identity失败均使aggregate失败。native
receipt schema/fixtures/queries及15-job图不变。自然CI后同一helper在保留的两个final local
extra环境重放当前receipt，比较semantic observations及typed BAG，不比较路径/偶然fetch顺序。
只有该closure后才清理owned环境。外层driver与child都固定已核验解释器，所有失败累计记录。

## Slice15 whole-result laws

[S15](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-15.md) 将当前required product扩至120groups/118damage；
core-only checker保持Arrow-free，两个installedruntime运行真实七类whole-result routes和独立值oracle。
S14 helper加载/复制/input closure同步闭合新helper；原八native-replay cells、sidecar和28raw总数保持。
22neutral全文须比较当前双runtime与verified S14 expected bytes；IPC bytes不作canonical承诺。
先cheapfocused、一次完整review/repair与follow-up，再原guarded full/package/publication/current-replay。
完整support/readiness矩阵和所有预算见唯一S15合同，S16/Phase68不自动开始。

## Slice16 audit与最终回归

[完成审计](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/completion-audit.md)使用原owner/probes，普通新principal仅offline检查
引用、支持和边界，不以18行/PASS文字证明完成。原120/118、SDK9、22neutral全文、八replay cells、
15jobs/28raw保持；新的pytest数只取真实collection。四个clean core/extra cells消费同candidate wheel，
完整全文同时比较当前双runtime及verified S15 expected；历史结果不代替新执行。
最终closure与cleanup顺序见[唯一规则](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/slice-16.md#唯一闭环规则)，S16外部ledger累计所有失败。
Phase68需独立FULL gate，本次不执行该gate；不得新增skip、benchmark或性能interlude。

## Phase68 explicit local premise experiments

[S01](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-01.md) adds an intentionally invoked test-only `scripts/phase68_executor_premise.py` and an offline data-only checker. Experimental dependencies are isolated by `ci/phase68-executor-premise-requirements.txt`; they never enter core or the four clean Phase67 regression cells. Local observed facts are not newly exercised hosted-CI driver support.
Ordinary new tests remain in independent full collection with no workload placement change. The S01 contract retains guarded3.13 final equivalence, two-runtime SDK9/120118/22documents, exact natural CI28raw/native/current replay. The one external ledger counts all failures and starts; complete unsupported and inconclusive environment have different terminals.

## Phase68 S02 historical validation and repair policy

[S02](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-02.md) used its closed dispatch Section 8 as its sole
execution-budget authority: causal corrections/focused starts have approved
24/24 headroom. Historical S01 counts and unconditional local install matrix
remain historical. A consolidated review finding set permits later diagnosed
in-scope repairs within that cumulative authority; no unchanged luck retries.

Select auxiliary local gates by their registered input closure and actual CI
consumer, not merely by absence of production edits. Record NOT_REQUIRED_LOCAL,
CURRENT_CI or REUSED_UNCHANGED with origin; never a fabricated local PASS.
Focused behavior/direct readers, appropriate Ruff/Pyright, one authoritative
Python3.13 full regression and exact-head natural CI remain current. The normal
`scripts/validate.py --timings --oom-guard on --pytest-maxprocesses 4` path runs its six
gates once; selecting it does not additionally run an equivalent partition suite.
Natural CI retains independent collection, four partitions, managed acquisition,
all package/native/replay consumers and existing worker limits unchanged.

S02 explicit experiment entry is the isolated pinned interpreter followed by
`scripts/phase68_recovery_premise.py run --directory <new-owned-root> --ledger
<single-S02-ledger> --tree <actual-tree> --family all`. Ordinary pytest only
uses stdlib temporary storage/processes and data-only checks; no source DB or
optional-driver discovery. Source/store/sink results remain local evidence.

## Phase68 S03 execution and validation record

[S03](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-03.md) uses its single dispatch Section 9 and external
cumulative ledger. P1/P2 qualification and the route predicate enabled its private
PostgreSQL implementation in the same dispatch. Diagnosed in-envelope corrections,
delta checks and the authorized ordinary publication proceed under that authority;
closed S02 budgets and evidence remain unchanged.

Invoke `scripts/phase68_slice3_probe.py all --directory <new-owned-root> --ledger
<single-S03-ledger> --tree <actual-tree>` with the recorded isolated Python and
pinned dependencies, after installing the current ordinary wheel there. The
worker exercises source and installed production origins; the independent data
checker consumes the report. Ordinary pytest neither discovers credentials nor
starts a DB. New execution modules remain private and driver/Arrow imports lazy.

Current focused checks, direct inventories, Ruff/Pyright and the guarded unfiltered
Python3.13 validator are local obligations. New `src` members change wheel/sdist
and native package fingerprints: exact-head natural CI owns both clean core/Arrow
cells, SDK/product complete-document comparisons, fresh native receipts and their
captured replay. Local native experiments are separately required; hosted old
native families do not certify S03. Generated/golden inputs are unchanged except
the explicit script inventories, checked locally and again by CI. No duplicate
local full partition run or untriggered CI-maintenance work is added.

## Validation Consolidation C01 current closure

C01 is separate test/development maintenance after published Phase68 S03; S04
remains unimplemented. Its dispatch Section 10 and single external ledger own
all cumulative budgets. The measured cohort keeps original nodes/assertions and
injection seams. The current unfiltered guarded Python3.13 validator remains
required, followed by natural exact-head CI and its actual consumers. Native
S01–S03 campaigns and production inputs are not changed or rerun here.

## Phase68 S05 output bridge validation

[S05](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-05.md) uses its one external ledger and dispatch Section9.
Its explicit `scripts/phase68_slice5_probe.py campaign` consumes the selected pinned
isolated Python, current ordinary wheel and registered disposable fixtures. General
output correspondence, metadata and lossless carrier checks feed the existing scalar,
batch and Arrow consumers; source/installed PG and test-only MySQL/ADBC claims stay
separate. The finite named query/type manifest preserves original target exclusions.
The campaign defaults to both targets; an explicit `--target postgres` keeps the
complete PostgreSQL rows source/installed and ADBC workers while recording the selected
target in its report. It is not evidence for MySQL.
Shared binder/decoder changes require current dependent native acceptance. Ordinary
pytest remains offline; focused/direct readers, full typing/Ruff, required package
smoke and the complete guarded unfiltered Python3.13 validator remain local gates.
Exact-head natural CI owns both runtimes and its unchanged mandatory package, native
and captured-replay consumers. Acquisition handoff remains S10 review, S19 integration,
S20 audit-only; this adds no scheduler or performance-maintenance authority.


## Phase68 S06 refinement validation

[S06](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-06.md) keeps the original dispatch Section10 ledger and its
explicit four-path PostgreSQL structural-argument amendment. The original HOLD and
native 42883 observations remain immutable. Complete source/installed, three-route,
fresh-process and independent-checker evidence precedes publication; a range fix or
unverified render is not S06 completion. Internal native fields/work consume the
existing request limits, and no page bound is a source extent oracle.

Protect the accepted core before every core-targeted uv/validator invocation with
command-scoped `UV_PYTHON=3.13.13 UV_NO_SYNC=1 UV_LOCKED=1`; retain separate lock
checking and the unfiltered guarded validator. Explicit isolated installs retain
their own scope. Shared admission/verifier/reader changes require current dependent
acceptance; exact-head CI still owns all existing runtime/partition/native/package
consumers. Compatible fixtures and passive observations are reused; source/wheel,
mutation and fresh-process identities are not merged or replaced by a PASS cache.


## Phase68 S07 guarded execution validation

[S07](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-07.md) uses one cumulative ledger across its original dispatch,
multi-hop amendment and explicit budget corrections. Preserve earlier HOLDs and failed raw.
Before the complete three-route/source-installed campaign, freeze current producing inputs
and obtain `GREEN_FOR_CURRENT_INPUTS` from bounded fixture/native/control/reader preflight.
A changed producer or checker meaning invalidates affected readiness; a full campaign or
full validator is not a diagnostic. Reuse unchanged observations only with exact input reasons.

The explicit S07 launcher owns sequential disposable databases and fresh origin workers.
Independent checks include complete main and auxiliary sessions, statements, nested writer
attempts, native terminals and actual-record damage. Driver close returning is followed by
the existing bounded server-session absence observation; timeout remains failure. Ordinary
pytest stays offline. Required focused/Ruff/typing and the unfiltered guarded Python3.13 full
validator remain local; exact-head CI retains all existing runtime/package/native/replay
consumers. Core no-sync protection and the S19/S20 acquisition boundary remain unchanged.


## Phase68 S08 private MySQL acquisition

[S08](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-08.md) requires an explicit scoped
`MySQLDeploymentPremise` before source discovery. Every owned attempt requalifies
actual definitions, complete supported dependencies and the current native context.
The premise supplies definition/security stability only; native lifetime exclusion
is `NOT_DEMONSTRATED` and compliance is `NOT_INDEPENDENTLY_VERIFIED`.

`scripts/phase68_slice8_probe.py` owns serial source/installed workers and disposable
MySQL fixtures. Native records retain prepare/execute/binary EOF, commit/delivery,
control and cleanup separately. Its independent checker must reconcile actual
native context replies as well as copied observations before complete acceptance.
The resumed instance retains full 50/52/54 per-origin acceptance,
authoritative unfiltered Python3.13 validation and natural exact-head CI as closure obligations.
Ordinary pytest opens no database. Core/profile and cumulative-budget restrictions
continue across resumptions; no new execution profile is implied.


## Phase68 S09 private PostgreSQL ADBC acquisition

[S09](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-09.md) adds a separate explicit PG deployment premise
and bounded source/registry qualification before evaluating reads. The retained
raw catalog replies and actual data-session context are checked independently;
operator compliance and native definition lifetime exclusion remain unproved.
`scripts/phase68_slice9_probe.py` uses the existing serial owned-worker/resource
protocol. It captures producing bytes, loaded origins and pinned runtime identity,
requires matching readiness for the complete source/installed campaign, and keeps
native EOF, transaction ACK/UNKNOWN, delivery and cleanup distinct. Checked Arrow
batches are owned independently of the closed source handles. TLS `require` retains
its encryption-only policy and cannot inherit user CA/CRL/client-key defaults.
The full denominator is derived from current S05/S06/S07 PostgreSQL owners;
small preflight, controls and same-version fresh-process refinement retain separate
histories. Core full validation stays unfiltered; natural CI owns its unchanged
auxiliary partitions. S10 must freshly accept the route-specific premise and
qualify native sources; S19 consolidation and S20 audit-only remain unchanged.


## Phase68 S10 compiled inputs and acquisition review

[S10](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-10.md) keeps one cumulative dispatch/amendment ledger.
The complete original pure corpus and no-source corruption checks precede native
expansion. Small actual three-route representatives precede one integrated review
and exact-input readiness; the complete named live/bundle/source/installed matrix
precedes the authoritative unfiltered Python 3.13 validator and natural exact-head CI.
Source building belongs to the external reference or the new live build boundary;
the isolated bundle runtime receives explicit bytes/pins/values/access, never source
graphs or source-rebuilding helpers. Preserve failed attempts and reconsume complete
unchanged raw when only an independent checker changes.

Phase-end acquisition review: reuse S04/S05/S06/S07 cases and literal oracles,
S01 resource/runtime identities, S08 registered process ownership, original
metadata/scalar/native/page consumers, and the existing two isolated prefixes.
Fresh compiled roots, authorization, qualification, native attempts, installed
origins and fault cuts remain fresh. Passive tracing is restricted to actual
native boundaries; expensive semantic validation remains inside the owner timer.
S19 must consolidate observer assembly and repeated pure reference acquisition
without caching live qualification or collapsing occurrence/attempt histories.
S20 stays audit-only. Current code/member/package changes require current
installed and core-only source-free checks; unchanged grammar/golden producers
retain their declared independent CI responsibility.


## Phase68 S11 job store validation

[S11](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-11.md) keeps one cumulative dispatch ledger. Ordinary
tests cover the qualified-profile positive branch on the measured local build and
the explicit refusal on any other runtime (the SQLite of setup-python's
interpreters in CI included). Natural CI's `Qualified 3.13` job declares
`qualified` on uv's CPython 3.13.13 and runs the positives in an environment
with the `arrow` extra
([CI workload governance](architecture/ci-workload-governance-v1.md)); 39
of them need PyArrow, and Gate 2's Arrow-free core run skips them (PL.108). An
explicit storage environment class decides what an observed refusal does; it
never grants qualification, because the observed profile still decides:

- `hosted-refusal`: the asserted refusal is the result;
- `qualified`: the test fails with `PIETTO_STORAGE_REQUIRED <category>`;
- `report`: the test skips with `PIETTO_NOT_RUN storage-positive <category>`, so
  a positive that did not run is counted, never passed.

`--pietto-storage-class` or `PIETTO_STORAGE_CLASS` declares the class; a
conflict or an unknown value fails closed. With neither, hosted CI
(`GITHUB_ACTIONS=true`) is `hosted-refusal` and any other run is `report`.
Hosted `verify` refuses any `PIETTO_NOT_RUN` skip. No class ever simulates a
durable PASS. Real process kill/reap, fork and contention
histories use disposable owned workspaces only. The bounded native bridge
(`scripts/phase68_slice11_probe.py`) registers in one process and executes from a
fresh source-free process; S10's original consumers recheck values/SQL/sessions and
the S11 checker reads a static backup copy against raw records and literal oracles.
Store code changes the semantic build identity, so current bundles and installed
witnesses are rebuilt on the final code closure; docs-only changes rerun nothing.


## Phase68 S12 capture validation

[S12](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-12.md) keeps one cumulative dispatch ledger. The core
environment has no Arrow, so ordinary tests cover the pure chunk-frame, coordinate
and coverage laws on every host, plus v1/v2, file protocol, fence, hole, replay,
retention and real SIGKILL histories on the qualified local profile (explicit
refusal elsewhere). Storage mechanics use a labelled Arrow-free storage step;
real checked Arrow captures run only in the execution profile through
`scripts/phase68_slice12_probe.py` (`suite`, `bridge`, `representatives`), whose
S10 consumers and S12 checker read a static backup plus the chunk bytes. Store or
capture code changes the semantic build identity, so current bundles and installed
witnesses are rebuilt on the final code closure.


## Phase68 S13 replay validation

[S13](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-13.md) keeps one cumulative dispatch ledger. Ordinary
tests stay Arrow-free: pure interval laws run on every host, and v1/v2/v3,
acceptance, registration, session supersession, issuance, acknowledgement,
expiry clocks, late authority changes, fences, faults and real SIGKILL cursor
cuts run on the qualified local profile through the labelled
ARROW_FREE_REPLAY_STEP (explicit refusal elsewhere). Real checked Arrow replay
runs through `scripts/phase68_slice13_probe.py` (`suite`, `bridge`,
`representatives`) with two explicit profiles: native capture (pinned executor
requirements) and Arrow-only replay (pinned Arrow requirements, no drivers).
Bridges stop and remove the source database before any replay; the S10 literal
consumer and the S13 checker read the recovered rows, a static backup and the
chunk bytes. Replay code changes the semantic build identity, so current
bundles and installed witnesses are rebuilt on the final code closure.


## Phase68 S14 extraction-recovery validation

[S14](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-14.md) keeps one cumulative dispatch ledger. Ordinary
tests have no Arrow or database: the segment law is exhaustive over small layouts,
every admitted R2 family rebuilds one exact specification from live and loaded
roots, and v4 boundaries, initial basis, barrier/predecessor/extent rules, fresh
authority, commit ambiguity, coverage, independent history damage, R1 handoff and
real SIGKILL cuts run on the qualified profile through the labelled
SYNTHETIC_OPEN_OWNER, ARROW_FREE_MEMBER_CHECK and ARROW_FREE_PAGE_STEP (the real
step, fences, barrier, publication and verifier still run). Real evidence runs
through `scripts/phase68_slice14_probe.py`: `matrix` R2-captures every admitted
family per route and live/bundle, source/installed in an isolated S10 subject,
abandons it, recovers it in a new subject with another page size, judges the
complete fresh enumeration with S10's raw checker and the S06/S07 oracles and the
R2 laws with the S14 checker, then reads every recovered store source-offline in
a fresh Arrow-only process (guarded groups add a fresh-guard drift refusal);
`histories` runs real SIGKILL histories A-I and L per route. Extraction code
changes the semantic build identity, so bundles and installed witnesses are
rebuilt on the final code closure.


## Phase68 S15 cooperative-delivery validation

[S15](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-15.md) keeps one cumulative dispatch ledger. Ordinary
tests have no Arrow or database: pure key, interval and frontier laws run on every
host, and v5 and sink boundaries, typed sink effects, window chains, issuance,
frontier holes, changed batch sizes, lost replies and bounded reconciliation,
conflicts, authority and clocks, injected faults, protection and retirement, the
S13 bridge, the relay backpressure step and independent history damage run on the
qualified profile through the labelled ARROW_FREE_REPLAY_STEP and
ARROW_FREE_PAYLOAD_STEP (the sink's own transactions, windows, issuance,
confirmations, fences and the verifier still run); real SIGKILL cuts and
two-process submissions run in registered children. Real evidence runs through
`scripts/phase68_slice15_probe.py`: `suite` captures seven-scalar, duplicate,
empty and late-failure cases with SIMULATED_NATIVE_IO in the Arrow-only profile,
relays committed chunks to a sink before the source ends, redelivers them in a
fresh process with batch sizes 1/2/3/whole and through the S13 bridge, and an
independent checker decodes chunk bytes and sink rows itself against the S12
literal oracle and refuses coordinated damage; `native` runs per route a joined
R2 history (relay before EOF, SIGKILL, S14 recovery, next window into the same
sink, source deletion, driver-free Arrow-only R1 bridge). Delivery code changes
the semantic build identity, so bundles and installed witnesses are rebuilt on the
final code closure.


## Phase68 S16 complete-publication validation

[S16](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-16.md) keeps one cumulative dispatch ledger. Ordinary
tests have no Arrow or database: the pure completion truth table, the three route
cleanup vocabularies and the coverage model run on every host, and v6
boundaries, closing observations, ordinary, empty and R2 publication, the refusal
matrix, holes and open attempts, member damage, cancel ordering, stale publishers,
authority and clocks, injected faults, history retention, protection, S13/S15
adjacency and independent history damage run on the qualified profile through the
labelled SYNTHETIC_CLOSED_OWNER and ARROW_FREE_MEMBER_CHECK (the truth table,
fences, preparation, the publication transaction, queries and the verifier still
run); real SIGKILL cuts, notification loss, two-process snapshots and both
cancel/publish orders run in registered children. Real evidence runs through
`scripts/phase68_slice16_probe.py`: `suite` captures seven-scalar, duplicate,
empty and late-failure cases with SIMULATED_NATIVE_IO in the Arrow-only profile,
publishes or refuses them, reads every publication in a fresh process through
S13, refuses member damage before visibility and shows the archived S15 wheel
refusing v6; `native` runs per route, entry and source a joined R2 history (S15
prefix relay, SIGKILL, refused publication before R2, S14 recovery whose real
owner records the closing observation, source deletion, driver-free Arrow-only
publish, query and S13 read) plus ordinary, empty, refined and guarded
publications, and an independent checker recomputes eligibility, members, lineage
and correspondence from raw relations and refuses coordinated damage. Publication
code changes the semantic build identity, so bundles and installed witnesses are
rebuilt on the final code closure.


## Phase68 S17 bounded-runtime and collection validation

[S17](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-17.md) keeps one cumulative dispatch ledger. Ordinary
tests have no Arrow or database: the exhaustive admission/settlement and
reader/collector lifetime models run on every host; the v7 boundary, claims,
leases, admissions and settlements, retirement, every protection root alone and
combined, the retired-generation collection positive with its history intact,
S13/S14/S15/S16 adjacency, aliases and foreign, replaced, symlinked or missing
objects, injected deletion cuts and lost-reply queries, root races, storage
pressure, and the coordinator's overlap, same-job conflict, last-credit races,
rollback, admission ambiguity, relay and replay high-water marks, explicit
acknowledgement, control under saturation, deadlines, bounded overtaking and
close/replacement run on the qualified profile through the labelled
ARROW_FREE_STORAGE_STEP, SIMULATED_NATIVE_IO, SYNTHETIC_CLOSED_OWNER,
ARROW_FREE_MEMBER_CHECK and ARROW_FREE_READER steps; an independent checker
recomputes the S17 laws from raw rows, files and runtime events and names the
law that rejects each coordinated damage. Separate-process reader/collector
orders, real SIGKILL at the five collection cuts, coordinator death with
replacement and an inherited lease run in registered children. Real evidence
runs through `scripts/phase68_slice17_probe.py`: `suite` drives the runtime in
the Arrow-only profile with real Arrow, IPC and chunks (overlap, a stalled sink,
explicit replay acknowledgements, publication, control under saturation,
retirement with a surviving root, real cross-process reader/collector races, a
checksum-valid typed-value damage and the archived S16 wheel refusing v7);
`native` runs per route, entry and source a native R2 relay held by a stalled
sink beside a mixed-route contention capture (and, for bundles, the S16
distinctions), a SIGKILL, a replacement runtime's recovery with fresh
qualification while another relay is cancelled under pressure and a same-job
unit meets the publisher lock, source deletion, then a driver-free Arrow-only
runtime that publishes, replays and collects. Runtime and collection code
changes the semantic build identity, so bundles and installed witnesses are
rebuilt on the final code closure.


## Phase68 S18 installation and compatibility validation

[S18](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-18.md) keeps one cumulative dispatch ledger. Ordinary
tests have no Arrow, database or network: exact extras, lock entries and the
locked closure of each selection, artifact METADATA with requirement extras and
its coordinated damages, the controlled pinned-driver decision table (absent,
other version, broken transitive or native import, string-prefix traps), each
route's pins against its declared selection, the PG rows binary-libpq rule, the
runtime refusing an unavailable selected route before any admission or worker
without application mutation, a direct owner refusing before it connects, lazy
imports, the v1-v7 capability matrix and the envelope/schema programs in a fresh
registered interpreter on the qualified profile, and every law of the
independent checker with each damage rejected by its designated law. Real
evidence runs through `scripts/phase68_slice18_probe.py`: `install` verifies the
lock's exact cp313 Linux artifacts into a wheelhouse, materializes six fresh
prefixes from the one candidate wheel with a single normal resolver command each
(`--no-index`, the wheelhouse, exact constraints, no `--no-deps`), runs `uv pip
check` and an installed fact worker (distributions, every module's bytes against
the wheel, lazy imports, CLI agreement, each route's driver check, union
no-fallback controls), two failing resolutions and four damaged-installation
checks; `compat` compares the current and archived S17 installed capability
matrices, refuses unknown envelopes before SQLite, a recognized schema damage and
an S18 v7 workspace under the archived S16 runtime, and separates S17 compiled
code (refused) from a fresh current subject (accepted). Its `native` family
(the S17 joined histories in each route's installation, the routed union, a real
sink lost reply and the driver-free Arrow tail) drove the Python job modules and
retired with them at the native switch. Registered workers force
`PSYCOPG_IMPL=binary`; the damaged binary is also observed without that
override. Production edits change the semantic build identity, so bundles and
installed witnesses use the final code.


## Phase68 S19 joint-assurance validation

[S19](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-19.md) keeps one cumulative dispatch ledger. Its
joint-assurance campaign (`scripts/phase68_slice19_probe.py`, the matrix producer
and checker, and the tests of their laws) drove the Python job modules and
retired with them at the native switch; the S19 record above keeps its laws and
evidence. Its `consumer` family, a local run of CI's installed-consumer steps,
went with it: those steps run in `ci.yml`'s jobs.


## Phase68 S20 completion-audit validation

[S20](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-20.md) is audit-only and keeps one cumulative dispatch ledger; it adds no product,
dependency, native-campaign, database-lifecycle or performance work. The
[completion audit](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/completion-audit.md) consumes S19 campaign04 and check02 under their original
producing and checking identities. Its data-only recounts read JSON reports and raw files only (never a SQLite store,
WAL or backup) and re-verify the digests those reports already recorded. Its offline drift principal,
`tests/test_phase68_slice20_completion_audit.py`, was removed by the post-Phase69 functional test reorganization
(`8dcc610c`). It had checked that owner modules and named callables resolve, the audit's matrix accounting follows the
S19 checker's independent `required()` derivation, every brief requirement has one disposition, the closure rule is
singular, product code imports neither changed transitive dependency, and lesson links resolve; it proved no historical
execution, and no current test repeats that drift check.
Package, generated and golden auxiliaries are not required locally while the sdist/wheel inputs (`pyproject.toml` and
everything it packages: `README.md`, its `license-files`, `src/**`) and generator inputs are unchanged; natural CI still runs every hosted consumer on the exact
publication. The S19 native-qualified profile (importlib-resources 6.5.2, typing-extensions 4.15.0) and the S20
locked profile (7.1.0, 4.16.0) stay separate, and a real PostgreSQL ADBC query under the updated pair is NOT_OBSERVED.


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
text refused, guarded or refined bundles refused, the honest limit of a pin
computed from changed bytes), exact values per slot, repeated calls that share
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
4: Docker and the pinned PostgreSQL 18.6 image) sets up the server as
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
the joint acceptance below on PostgreSQL 18.6. Both families run on the exact candidate wheel before the Slice's
Gate 2 seal, and again whenever any of their inputs changes:
`src/pietto/execution`, `project_public_execution`, the PostgreSQL rows owner,
the shared request and environment checks in `project_execution` (including
`pinned_modules`, `refuse_ambient` and `verify_postgres_deployment`),
`project_compiled_loading`, `project_execution_template`,
`project_arrow_result`, the Example, Query bundles and server-setup blocks of
[Execution](execution.md), or `tests/_pietto_execution_api*.py`. Each
`report.json` records the probe, docs and wheel digests and is archived with
the checker's verdict. Production edits change the semantic build identity, so
installed witnesses use the final code.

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
postgres --shape param_r2` on every pull request and push to `main`, on uv's CPython
3.13.13, with the PostgreSQL image pulled by its pinned platform digest into
the runner's empty image store, as `Target postgres` pulls it. The table holds one shape per admitted family: relation lets
(chain, hidden source, reuse and forward reads), named parameters with their
S04r and S04w positions, computed group keys without and with JOIN, typed VALUES
beside a source and alone (MySQL BLOCKED), closed `exists`, `scalar` (no row,
one row, several rows) and `in`/`not in` reads, correlated `exists`, `scalar`
and `in`/`not in` reads, CROSS, INNER and LEFT LATERAL joins (with a top-1 let),
`in` over correlated ORDER BY/LIMIT lets (MySQL BLOCKED at each read),
`generate_series` alone and joined with a source (MySQL BLOCKED), header
parameters read inside lets with capture lines, and one parameterized query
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
