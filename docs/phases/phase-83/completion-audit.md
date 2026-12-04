# Phase83 completion audit

Phase83 published the freeze release `0.2.3` under its [route](route.md),
the Phase 83 row of the roadmap. This audit is P08, carried by the closure
batch with the post-release documentation. It checks the acceptance items
83-A1 to 83-A7 against the run records, records both baselines, the
publication, the read-back, the recaptures and the anchor, the
acquisition review, the ten-slowest profile's NOT_RUN and the Gate 2
durations, lists the debts, and ends with the handoff to Phase84 and the
Rust stage. The run records, the read-back and the lead's records are
owner-held working records outside Git, and
[PL.137](../../decisions.md) records the publication in Git. Live `main`
and its natural exact-head CI remain the lifecycle authority.

## Baseline and batches

| Step | Fact |
| --- | --- |
| Gate 0 | `91e531ed` (tree `d1c75eff`), the freeze batch γ, pushed at 16:00:16Z on 2026-12-04 on the owner's "冻结" (translated: "freeze"), with its natural CI `47371061946` green, bound at 17:20:08Z ([Gate 0](route.md#gate-0)) |
| Gate 1 | The owner's answers of PL.135 and the lead's decisions of PL.136, with the rows that the [Gate 1 record](route.md#gate-1-record) cites |
| Release batch | The record commit `28f49325` and the release commit `6e2883f3a7bde65d786d53a2f2f2d2f3a405c8d0` (tree `fa4d18829006cbd2c1d7a4fb45ca19b6a14e61cf`) on `91e531ed`; its one Gate 2 `p83-rel` on that tree passed 37,826 tests with 328 skips; pushed at 19:08:00Z under PL.135 (2); natural exact-head CI `47405077146`, push/main attempt 1, success, all 43 jobs, in about 19.8 minutes |
| Publication | From 19:28:56Z to 19:29:28Z: the tag `v0.2.3` (tag object `c4602b3c404a82c8d0c26a0b5b5ab99a1d51a4fe`), the GitHub pre-release and the PyPI upload; the read-back passed (PL.137) |
| Closure batch | This commit, the post-release documentation and this audit, on the release commit; its Gate 2 is stated by its tree and counts in its message, outside the tree it validates, and its natural CI is the batch's record |

## Positions

| Position | Delivered | Record |
| --- | --- | --- |
| P00 | Gate 0 and the Gate 1 record, the record commit; CI health NOT_OBSERVED and the ten-slowest profile NOT_RUN | [Gate 0](route.md#gate-0), [Gate 1 record](route.md#gate-1-record) |
| P01 | Baseline P's `0.2.2` side, the two-way map and the notes draft | [Baselines](#baselines) |
| P02 | The release commit: the 48 fragments migrated, assembled once and filled, the version bump, the hand-written version lines and the join differential's manifest digest; baseline F | [Baselines](#baselines) |
| P03 | The independent check and the batch audit, one round of five lenses with skeptics, and the external review's 37 dispositions placed in the release commit; one fix round; CX-01 to the owner at stop point 15 | [Questions that changed a decision](#questions-that-changed-a-decision) |
| P04 | The one Gate 2 on the release tree, whose wheel and sdist are the files published; the install audit and baseline P's `0.2.3` side | [Gate 2 durations](#gate-2-durations), [Baselines](#baselines) |
| P05 | The release batch's push and natural CI | the batch rows above |
| P06 | D0 to D3: the gates, the quiet host, the dry run, the publication and the read-back | [Publication and read-back](#publication-and-read-back) |
| P07 | The recapture at `0.2.3` in the Rust sandbox, by its sandbox commit | [Recaptures and the anchor](#recaptures-and-the-anchor) |
| P08 | README's links back on `main`, the status, roadmap and project-package records, PL.137 and this audit | this commit |

Rework and its causes: the batch audit's lows were fixed in one round on
the first release commit; its medium, CX-01, then rebuilt both commits of
the batch around the erratum (the record commit gained PL.136 (4) and the
route's paragraph, the release commit the notes' text), and the Gate 2
line of the release commit was filled after its one Gate 2. No Gate 2 or
natural CI on the release path failed, so no repair under PL.135 (3) was
made and list F7 stayed empty.

## Questions that changed a decision

- **CX-01, at stop point 15.** The batch audit's check of the external
  review's dispositions found that Phase82's
  [P09 record](../phase-82/route.md#p09-record) lists CX-01 as repaired
  while no commit repaired it: under a declared
  `resource_limits.sql_bytes` that lies between the old and the new length
  of the MySQL project SQL that `82-f05` or `82-f06` changes, a program
  that `0.2.2` verifies is BLOCKED on the freeze. The lead ruled an
  erratum with no code change (PL.136 (4)) and asked the owner, who
  answered "修正后继续发布（推荐）" (translated: "correct it and continue
  the release (recommended)") at 18:49:45Z (PL.137): PL.132 (4) R1 reads
  with that exception, and the `0.2.3` notes say so at the top and in a
  Status row of each of the two sections.
- The four Gate 1 answers (PL.135) each took the lead's recommendation and
  set the route before any position ran; none changed a decision taken.

## Acceptance

Each result merges the route's three layers: the Result column states
what a user observes and the material present, and the Evidence column
names the connected path that runs end to end. 83-A1 to 83-A5 gated the
tag; 83-A6 and 83-A7 close the phase (PL.136 (2)).

| Id | Result | Evidence |
| --- | --- | --- |
| 83-A1 | The release commit is the freeze plus its version: every path and line that it changes against γ lies in list F, `src` changes only `_FALLBACK_VERSION`, goldens, grammar, the generated parser, `.github`, `ci` and `scripts` are unchanged, and the contract pages change only in their version lines | [baseline F](#baselines), on each candidate of the release commit and on the tree that the Gate 2 built |
| 83-A2 | The notes disclose every difference from `0.2.2`: the 48 fragments assembled once, the breaking changes and repairs at the top with the pin to `pietto==0.2.2`, and CX-01's exception | [baseline P](#baselines): the two-way map with no difference without a note and no note without a difference, closed by the install audit's run of the consumer sample |
| 83-A3 | The wheel and sdist work in clean environments as the matrix claims | the Gate 2's package check with the consumer sample in every cell; fresh installs of its wheel on CPython 3.12.13, 3.13.13 and 3.14.5, each printing `pietto 0.2.3`, importing without PyArrow, classified `2 - Pre-Alpha` and running the sample with exit 0, and the sdist built and run on 3.13.13; the release head's natural CI Windows CPython 3.12 and 3.13 jobs for the compile-only cells |
| 83-A4 | Bundles and saved jobs from `0.2.2` are refused, never misread | a PostgreSQL bundle that `0.2.2`'s published wheel exported, refused by the Gate 2's wheel and by PyPI's `0.2.3` with PIE-R1005 (`CODE_IDENTITY`, detail `PUBLIC_BUNDLE_CODE_IDENTITY`); saved jobs by `tests/test_execution_api_retirement.py`'s PIE-R1009 tests in the Gate 2; a live saved job across versions NOT_RUN, the lead's default of the Gate 1 record |
| 83-A5 | Only the authorized version and bytes were published, under every gate of PL.124 (3) | the 37 dispositions placed at their paths and lines in the release commit, CX-01 by its erratum; at D0 every gate held and the process list was recorded; the release script's dry run named version `0.2.3`, the release commit, its tree and the two SHA-256 of the Gate 2's files, which `SHA256SUMS` and the execute run then carried (PL.137) |
| 83-A6 | The channels carry the audited bytes | each file downloaded back from GitHub and PyPI byte-identical to the file uploaded; `sha256sum -c SHA256SUMS` on the GitHub assets and the PyPI files equal to them at 19:29:39Z; the read-back below |
| 83-A7 | The records and the anchor match what was published | this commit: README's 52 links back on `main`, the status page, the roadmap's versions, project-package's channel paragraph, PL.137 and this audit; the anchor's SHA-256 below; the recapture at `0.2.3`, sandbox commit `e11c2c9e`, compared with γ's [below](#recaptures-and-the-anchor) |

Regression is the route's line: the contracts that the freeze record lists,
bound to the owner tests that the release tree's Gate 2 ran and to its
natural CI's 43 jobs. The published bytes of every earlier `0.2.x` are
unchanged: the closure batch's audit read GitHub's assets and PyPI's files
of `0.2.0`, `0.2.1` and `0.2.2` on 2026-12-04 after the publication, and
each carried the SHA-256 that PL.37, PL.46 or PL.97 records, at its
original upload time. PyPI had no `0.2.3` before the upload.

## Baselines

**Baseline F** (the freeze). The release commit's `git diff` against γ
touches 16 paths and deletes the 48 fragments, each path in list F: the
version owners that the bump changes (F1); the join differential's
reviewed manifest digest, whose manifest carries the package version, so
only that field changed (F2); the hand-written version lines that the run
record classifies (F3, F4); the notes' one assembly, fill and the
fragments' deletion (F5); and Phase83's records (F6). The check ran on the
first release commit and again on each later candidate, the last the
tree that the Gate 2 built, with the same path set. One path is not named
by list F's text: `docs/phases/phase-81/route.md`, where the notes'
migration moved two links to deleted fragments to their sections of the
notes; it is F5 by derivation, flagged to the lead and not stop point 3.
The CX-01 text, two sentences at the top of the notes and two Status
rows, lies outside F5's assembly, fill and deletion and entered under the
owner's answer (PL.137). F7 is empty.

**Baseline P** (`0.2.2`). The freeze's consumer sample, unchanged, ran on
`0.2.2`'s PyPI wheel and exited 1 only because `0.2.2` reviews DuckDB
`2.0.0` while the sample's contract names `2.0.1`; with `2.0.0` it exited
0, and its PostgreSQL single-file and project emission equalled the
freeze's. No golden file changed since `v0.2.2`. The changed expectations
of 82-A2's owner tests, the extras' pins, the `cp314` wheel tags, the
classifier, the entry point and the abbreviations, each map to a note.
Of the 97 commits from `v0.2.2` to γ, the 50 that touch `src`,
`pyproject.toml` or `uv.lock` each map to a fragment or are classified,
and the other 47 touch only documentation, tests, CI or scripts, none of
which changes the package's code: `README.md`, which four of them change,
reaches the wheel only as its description. Each of the 48 fragments maps
back to its commit.
No difference was left without a note or a note without a difference
(stop point 4 never fired). The install audit closed the `0.2.3` side:
the sample exited 0 on the Gate 2's wheel on all three interpreters and
the `0.2.2` bundle was refused as the notes state. After the erratum the
map gained CX-01's row: the MySQL E4B `count(-x)` forms grow from 135 to
159 and from 247 to 295 bytes and the project `Timestamp` `nullif` from
90 to 125 bytes, so a cap between those lengths turns VERIFIED into
BLOCKED.

## Publication and read-back

| Step | Fact |
| --- | --- |
| D0 | At about 19:28Z: `main` was the release commit, neither the tag nor PyPI's `0.2.3` existed, the natural CI was green, 83-A1 to 83-A5 had passed, and the quiet host held under PL.135 (4) |
| D1 | The release script's dry run: no preflight failure; its `SHA256SUMS` equalled the Gate 2's files |
| D2 | 19:28:56Z to 19:29:28Z: the CI confirmed, the tag pushed (tagged 19:29:00Z) and peeled to the release commit, the GitHub pre-release with three assets downloaded back byte-equal, the wheel and the sdist on PyPI at 19:29:11Z and 19:29:13Z, downloaded back byte-equal |
| D3a | 19:29:39Z: the GitHub assets passed `sha256sum -c SHA256SUMS` and the PyPI files equalled them; the release window closed |
| D3b–e | From 19:39:30Z, after the ten-minute wait, to 19:41:01Z, every install at its first attempt: PyPI installs on CPython 3.12.13, 3.13.13 and 3.14.5; the README quick start byte for byte; the extras and the `duckdb_arrow` example to `COMPLETE`; the README's combined install pinned to `0.2.3`; `0.2.2` to `0.2.3` and back, the `0.2.2` bundle refused and the consumer sample on the PyPI install (PL.137) |

No Windows host read-back was made: the Windows evidence is the release
head's natural CI (the Gate 1 record).

## Recaptures and the anchor

- **At γ's push** (PL.116 (iii), PL.119 (ii)). Sandbox commit `7e8465a1`,
  the sandbox integrator's report of 18:09:51Z on 2026-12-04, holds the
  recapture from γ's tree `d1c75eff` installed on CPython 3.13.13: 11
  database-free baselines with 75,230 cells, the corpus's 73,061, the LSP
  records' 1,099, the LSP tests' 131 and the execution baselines' 939 in
  process, each captured twice, in forward and reversed order, with equal
  results. Against the last baseline, the sandbox's capture at `191f0eed`,
  the cells that changed fall in three classes: the registered drift of
  the behaviour changes on `main` since `191f0eed`, each registered to
  its Rust twin, 116 corpus cells (diagnostic texts 20, `explain` texts
  10, `fmt` and `migrate` 35, JSON 51), 12 LSP record cells and 1 LSP
  test cell;
  code identity only, 580 bundle cells whose build identity, producer and
  pin differ and which are equal with those masked; and the module
  docstrings of `pietto.compiler`, `pietto.execution` and
  `pietto.interop`, 3 execution-surface cells, where "alpha" became
  "frozen from 0.2.3". No cell changed outside these classes. The engine
  cells, which need PostgreSQL or MySQL containers, were not recaptured.
- **At `0.2.3`** (PL.116 (iii); 83-A7). Sandbox commit `e11c2c9e`
  holds the recapture from PyPI's `0.2.3` wheel, whose SHA-256 equals
  `SHA256SUMS`, on CPython 3.13.13, compared with γ's: its 11
  container-free baselines, 75,230 cells, differ only in version strings
  (2 corpus cells, 1,096 LSP cells and 120 LSP-test cells) and in the 580
  bundle cells whose code-identity fields the divergence register masks
  (R-W9-26). A difference beyond version strings and code identity would
  have been stop point 13.
- **The anchor** of the [reference](../../spec/compatibility-policy-v1.md#the-reference):
  `0.2.3`'s wheel and sdist as published, identified by their SHA-256 in
  that release's `SHA256SUMS`: `pietto-0.2.3-py3-none-any.whl`
  `5c2da5bfd50b3164414a39a789ebc3f6853bf15558187a8f11da9e07c3ff6ac2`
  (3,095,213 bytes) and `pietto-0.2.3.tar.gz`
  `4229cc733eee6804b6ca22e2ad816c77d0753d06f42ca6e58e66dfb796b04574`
  (2,901,982 bytes); `SHA256SUMS` itself is 182 bytes with SHA-256
  `79af558eaee5e4695ae1cd482b273a57e0d2646dbe8a099cc247a392cf23c69f`.
  The tag `v0.2.3` points at the release commit, whose tree built them.

## Acquisition consolidation

The review covers the tests and helpers changed from Gate 0's `91e531ed`
to this commit's tree, with the direct consumers of the shared helpers
they change, under the [phase-end acquisition
consolidation](../../development.md#phase-end-acquisition-consolidation).

- **Changed shared helpers.** Two, one version-derived line each, both in
  the release commit: `tests/_pietto_project_join_differential.py`'s
  reviewed manifest digest, read by `tests/test_harness_join_differential.py`
  and `tests/test_harness_differential_runtime.py`, and rewritten by
  `scripts/release_prep.py` with the helper's own digest function; and
  `tests/_pietto_results_consumer.py`'s expected installed version, read by
  `tests/test_results_consumer.py`, `tests/_pietto_results_product.py`,
  `tests/_pietto_execution_matrix_probe.py` and the CI workflow, rewritten
  by `scripts/release_prep.py`, with the helper registered among the
  helpers that `scripts/phase68_executor_premise.py` loads. Each consumer
  reads the value as before; neither change adds a process, fixture or
  acquisition.
- **New helpers and owners.** None: Phase83 adds no test file, and this
  commit changes no test.
- **Result.** No compatible repetition to consolidate; no structural or
  wall-time gain claimed.

### CI health

NOT_OBSERVED: no PL.07 reading of γ's natural CI `47371061946` or of the
release head's `47405077146` was made, since the lead does not read the
owner's configuration; their signals are advisory and no proof of green.

### Ten-slowest profile

NOT_RUN: its nodes come from the health of the phase's final natural CI,
and no PL.07 reading of any Phase83 CI health was made. It is owed to
Phase90's Gate 0, the next phase to open, under the rule that Phase81's
audit states.

### Gate 2 durations

The release batch's Gate 2 ran on the integration host with `gate2.sh`,
CPython 3.13.13 and its 3.14.5 child cells, and passed with every cell's
exit code 0.

| Gate 2 | Tree | Start and end (2026-12-04) | `validate.py` | Its tests | Package smoke | The other cells |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| `p83-rel` (the release batch) | `fa4d1882` | 18:50:39Z to 19:06:28Z | 766.3 s | 719.3 s, 20 workers | 104 s | 78 s |

The other cells are the six interop cells, the SQLite Arrow cell, the
DuckDB extra and the generated engines. The closure batch's own Gate 2 is
recorded outside this commit's tree, as the batch rows say.

## Debts and untaken items

| Item | Owner | Latest point |
| --- | --- | --- |
| `pietto --help` describes `lsp` as "(alpha)" (`src/pietto/cli.py`), while its diagnostic protocol is frozen; a help description may change in any `0.2.x` ([the CLI](../../spec/compatibility-policy-v1.md#the-cli)), and changing it in `0.2.3` would have changed the published bytes | the lead | the first `0.2.x` release after `0.2.3` (REL) |
| A test docstring, `tests/test_semantic_join_grouping.py`'s known-limitation pin, names the deleted fragment `82-f04-f5f7.md`; it should name the notes' section [A project JOIN relation is checked past a refused `where` or `let:`](../../release-notes.md#a-project-join-relation-is-checked-past-a-refused-where-or-let); list F kept it out of the release | the lead | the first commit after `0.2.3` that touches `tests`, the dependency batch at the latest |
| From Phase82's batch, V1-D1: past the 64-choice budget a grouping whose HAVING fixes every GROUP BY key keeps `main`'s key but drops its key of no column, so a program whose input keys add 63 or more choices is refused with PIE-S2333 where the batch's earlier candidate accepted it; `main` before the batch refused it too, so it fails closed. Keeping the key of no column beside the first group would open it | the grouped-key owner, as a compatible opening | its next Gate 1 |
| From Phase82's batch, R1-R1-2: the [language reference](../../language.md)'s sentence on what each key keeps past the 64-choice budget is narrower than the code, which keeps the first choice of the groups and of each input key, so it calls refused some programs that `0.2.3` accepts | the lead, a documentation repair | the first `0.2.x` release after `0.2.3` (REL) |
| From Phase82's batch, R1-R1-3 and R1-R1-4: for some grouped results a compiled bundle's loaded key facts hold a dependency twice, and for some groupings read by a JOIN the live grain lacks a dependency that the loaded grain holds, so the compiled tests' live-against-loaded law fails for them; present before the batch and widened by it; only the compiled properties differ, and the SQL and the bundle's loading agree | the compiled-replay owner | its next Gate 1; in the Rust stage a change is a registered repair |
| The dependency batch for #134–#137, whose versions it decides | the lead (PL.135) | the next `0.2.x` release |
| A `0.2.3` cell in the extension's CI, a further push | the owner, who has not asked for it | the owner's word |
| The ten-slowest profile (above) | Phase90 | its Gate 0 |
| Phase82's rows 1h and 6b and PL.133's MySQL ENUM limitations | their owners, as the [Phase82 audit](../phase-82/completion-audit.md#untaken-items-and-where-they-went) lists them | their next Gate 1 |
| macOS and a Windows host read-back | not claimed | — |

## Lessons

The [engineering lessons](../../references/engineering-lessons.md#phase83)
keep these:

- **83-1 — Place each disposition at its line before the release.**
- **83-2 — Settle a release's trust questions at its Gate 1.**
- **83-3 — Finish the audit and its repairs before the one Gate 2.**

## Budget

Phase83's ledger P83 is `C16/F150/D8,000/S4` under PL.15 (PL.135 (1)),
opened at its Gate 1; the recapture's work books to Stage 2. Use: at the
ledger's latest status row before this audit was sealed, on 2026-12-04 at
20:19Z, P83 had used `C1/F≈21/D≈2,075.33/S0` against `C16/F150/D8,000/S4`,
with no PL.15 raise; F and D are partly estimated, and the counted part is
`C1/F16/D≈1,515.33`. Later runs are booked in the lead's records outside
Git. Every failed run stays counted.

## Handoff

- **The Rust stage** gets the anchor above, `0.2.3`'s wheel and sdist by
  their SHA-256, with the recaptures at γ's push and at `0.2.3`; every
  later change of behaviour on `main` is a registered repair. Phase90's
  Gate 0 binds this closure batch's head once its natural CI is green and
  runs the ten-slowest profile on that health if a PL.07 reading comes
  first; its first landing on `main` follows its Gate 1.
- **Phase84** and the later phases get the release procedure that
  published `0.2.3` (the repository's release tools, one Gate 2 on the
  release tree, natural CI before the tag, the quiet host and the
  read-back) and the compatibility policy's
  [compatible changes](../../spec/compatibility-policy-v1.md#compatible-changes):
  optional input keys, a parallel new schema version, new names, options
  off by default and openings of documented refusals; anything else waits
  for a breaking release. Signing, attestation and Trusted Publishing are
  Phase84's Gate 1 subjects.
- **The lead** gets the dependency batch for #134–#137 and the debts
  above that name the lead, on the REL ledger.
