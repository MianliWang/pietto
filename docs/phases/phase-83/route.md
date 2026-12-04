# Phase83 route — the freeze release `0.2.3`

Phase83 owns the Phase 83 row of the roadmap: the release audit and
publication, after the freeze, of the then `0.2.x` release, which is the
freeze release `0.2.3` (PL.127). It publishes under PL.124 (3)'s
conditional pre-authorization as PL.127 reads it, whose gates are PL.56's
gates, every acceptance item of Phase83 passed and the external review's
findings disposed of; any change of version, scope, bytes or channel, or
any gate that fails as the owner's byte reading defines it (PL.135 (3)),
turns it back into a decision sheet that the owner approves. The release's
wheel and sdist, as published and identified by `SHA256SUMS`, become the
anchor of the Rust stage's reference (PL.109 (5), the compatibility
policy's "The reference"). Phase83 adds no feature, admission, pin or
platform, and no product code beyond the version owners.

Its Gate 1 is the owner's answers of 2026-12-04, which PL.135 records, and
the lead's decisions that PL.136 records; the
[Gate 1 record](#gate-1-record) cites the answers already given by their
rows. The start pack (the Gate 0 prefill, the Gate 1 decisions, the
release runbook with its steps G0–E and stop rule S1–S16, and the risk
register), the run records and the lead's records are owner-held working
records outside Git; this route binds what they decide for Phase83.

## Gate 0

Gate 0 binds the newest published head, the freeze batch γ: `main` at
`91e531ed2a93ed7fe9ea15aa20a3165aaf5d6acd` (tree
`d1c75eff61619bbe8e21c7e3888d3cf0173d7bc2`), ten commits on `87ec5f80`,
the head of the batch of C2b, PFX, β, MT2's repairs and the repairs of
CX-02 and CX-04, whose natural CI `47353449096` passed all 43 jobs. γ's
Python 3.13 Gate 2, `post022-gamma2`, ran from 14:45:31Z to 15:07:53Z on
2026-12-04 on tree `d1c75eff` and passed 37,826 tests with 328 skips,
every extra cell with exit code 0. The owner said "冻结" (translated:
"freeze") at 16:00:00Z on 2026-12-04 for that sealed tree (PL.99 (5),
PL.120 (12)), and γ was pushed at 16:00:16Z. At the binding, at 17:20:08Z
on 2026-12-04, `git ls-remote` gave that commit for `refs/heads/main`,
local `main` equalled `origin/main`, the working tree and index were clean
and no Git operation was in progress. Its natural exact-head CI
`47371061946`, push/main attempt 1, completed with success, all 43 jobs
from 16:00:19Z to 16:18:58Z (about 18.7 minutes), so Gate 0 holds.

CI health: NOT_OBSERVED, since no PL.07 reading was made: the lead does
not read the owner's configuration, a standing rule; its signals are
advisory and no proof of green (PL.07). The ten-slowest profile that the
[Phase82 audit](../phase-82/completion-audit.md#ten-slowest-profile) hands
to this Gate 0 is NOT_RUN, since its nodes come from that health; it is
owed to Phase90's Gate 0, the next phase to open.

The Rust sandbox's recapture at γ's push (PL.116 (iii), PL.119 (ii)) is
pending: the lead queued it at 16:05Z (sandbox `01ec1f11`), its run from
tree `d1c75eff` was in progress at the binding, and no sandbox commit held
it yet (sandbox `main` at `8fd29155`). Phase83's completion audit names
the sandbox commit that holds it, with its cell counts and the cells that
changed against the last baseline with their classes, and P07 compares the
recapture at `0.2.3` with it.

R11's values, which the
[Phase82 audit](../phase-82/completion-audit.md#r1-r4-r9-and-r11) leaves
for the lead to confirm after γ's rebase, are equal to the audit's list:
Phase82 P01's depth probe ran from 13:39:52Z to 13:41:12Z on 2026-12-04 on
γ's rebased candidate, whose `src` tree `f79d2aa0` γ keeps, with every
part byte-equal to its run on `10d55d6c`, and `87ec5f80..91e531ed` changes
no `src`, `pyproject.toml` or `uv.lock`.

The extension's compatibility identity is the Pietto extension for VS Code
`0.4.0`, which requires Pietto `0.1.10` or later, on its `main` at x-01
`3ee304f5` (tree `4167b596`, parent `3487d9a1`), its sync after the header
rule's removal, pushed at 16:47:51Z on 2026-12-04 under PL.101 (4) (b).
Its natural CI `47379975442`, push attempt 1, passed all 7 jobs, Pietto
`0.1.10` to `0.2.2` and `windows`, from 16:47:54Z to 16:51:38Z; it has no
`0.2.3` cell. The audit named `3487d9a1`, with that sync still to come.

Gate 0 consumes the
[Phase82 completion audit](../phase-82/completion-audit.md), its lessons
82-1 to 82-3, and the lessons that round 1 of the
[macro rounds](#macro-rounds-the-initiation-gates-full-tier) names. It
opens the release window: until `83-D2-EXIT` (D2 exited 0, the tag pushed,
D3a byte-equal) `main` takes only Phase83's batches and their repair
children. Phase-end acquisition consolidation is reserved against this
head; Phase83 plans only version-derived test values.

## Gate 1 record

The owner answered Phase83's four Gate 1 questions in one dialog on
2026-12-04, each with the lead's recommendation (PL.135), so stop point 2
holds back no position.

| Id | Rule in this route | Position |
| --- | --- | --- |
| PL.124 (3); PL.127 | The freeze release is `0.2.3`; its tag, GitHub release (wheel, sdist, `SHA256SUMS`, checked by download) and PyPI upload are pre-authorized under PL.56's gates, Phase83's acceptance items and the review's dispositions; any change of version, scope, bytes or channel, or any gate that fails as PL.135 (3) reads it, is a decision sheet | P03, P06, stop points |
| PL.56; PL.42 | The gates: Gate 2 PASS on the exact release tree, a batch audit with no open real bug, `main` unmoved; natural CI all green, every checklist item and the wheel smoke before the tag; no other agent session or workflow while a credential is in a publication process; a failure after the tag push undoes nothing | P04–P06 |
| PL.98 (4); PL.127; PL.135 (1) | REL covers only later `0.2.x` releases; P83 `C16/F150/D8,000/S4` under PL.15 is this phase's ledger | [Budget](#budget) |
| PL.99 (7) | Classifier `2 - Pre-Alpha` | P04, P06 |
| PL.100 (iii); PL.134 (2); PL.113 (1); PL.106 (1) | Correctness, fail-open and security repairs and the breaking items at the top of the notes with a pin to `0.2.2`; PIE-S2333's narrowing with an example; D19's codes | P01, P02 |
| PL.89; PL.92; PL.107; PL.120 (4), (5) | The pins that moved since `0.2.2` in the upgrade section; no pin moves in `0.2.3` (PL.124 (3), baseline F; #134–#137 as PL.135 reports) | P01, P02 |
| PL.101 (4) (b) | Spent: the extension's one sync push, x-01 `3ee304f5`, at 16:47:51Z on 2026-12-04 (the lead; its tests do not need `0.2.3`); its CI `47379975442` passed 7/7 (Pietto `0.1.10`–`0.2.2`, `windows`); the one repair push unused; no tag or Marketplace | Outside the positions |
| PL.109 (5); PL.116 (iii); PL.119 (i), (ii) | The anchor; the recapture at `0.2.3`; the sandbox stops during the drain | P07 |
| PL.112 | The sandbox never writes `main` | P07 |
| PL.07; PL.84 (3) | CI health only with the read token: NOT_OBSERVED at Gate 0, and the ten-slowest profile NOT_RUN | P00, P08 |
| PL.10 (b) | Downloads | P01, P06 |
| D77.70 | Review rounds | P03 |
| PL.135 (2) | The release batch, the closure batch and their repair children are fast-forward pushed in PL.56's shape under D77.06's conditions; a failed natural CI keeps its head and is repaired in a child, never rerun | [Batches](#batches-and-pushes) |
| PL.135 (3) | A failure of Gate 2 or natural CI on the release path is not a failed gate when its cause is known and recorded in this route, its repair touches only `tests/`, `.github/`, `ci/` or `scripts/`, the wheel's and sdist's members and contents are unchanged and the final tree's Gate 2 and natural CI pass; the completion audit lists each case; any other failure is a decision sheet | P03–P05, stop points 6–7 |
| PL.135 (4) | Credentials and the quiet host as for `0.2.2`: the gh login token and the host's PyPI credential file, with no separate confirmation; every Pietto workflow and sandbox lane stopped, idle editor processes allowed and the process list recorded | P06 |
| PL.135 (reported) | #134–#137 outside `0.2.3` and untouched in the window; the GitHub release a pre-release, the publication script unchanged; x-01 pushed with no `0.2.3` cell in the extension's CI, so the release commit's support matrix states the cores that CI covers | P02, P06, outside the scope |
| The lead's defaults | Windows evidence from the release head's natural CI only, with no post-release Windows read-back; the `0.2.2` saved job across versions NOT_RUN, PIE-R1009 resting on its owner tests | P04, P06 |
| PL.136 (lead) | The baselines' mechanism; the acceptance split, 83-A1–83-A5 gating the tag; no host PostgreSQL receipt on the release tree; CX-01's erratum ([Baselines](#baselines)). The window, the batching, the drain, the recapture's check and the read-back matrix are derived or the lead's implementation choices, not recorded | All |

Not in Phase83: features, admissions, pins (#134–#137: PL.135's report),
platforms, a Windows host read-back, signing, attestation or Trusted
Publishing (Phase84's subjects), an extension release or Marketplace
action, a release branch, a PyPI yank, and any change of a frozen
contract.

## Acceptance

Each item is checked as true (what a user observes), present (the
material) and connected (the path that runs end to end). 83-A1 to 83-A5
gate the tag; 83-A6 and 83-A7 pass only after it and close the phase
(PL.136 (2), the lead's reading of PL.124 (3)).

| Id | True | Present | Connected |
| --- | --- | --- | --- |
| 83-A1 | The release is the freeze plus its version | γ's commit and tree; list F; the release commit | `git diff` γ..release inside list F; goldens, grammar, generated parser, `.github`, `ci`, `scripts` unchanged (but list F7's recorded paths); `src` only `_FALLBACK_VERSION`; contract pages only version lines |
| 83-A2 | The notes disclose every difference from `0.2.2` | The two-way map; the 48 fragments assembled; the hand-written parts | Consumer sample on `0.2.2`'s wheel and on the release wheel, 82-A2's owner tests' changed expectations and goldens since `v0.2.2`, each mapped to a note and back; breaking items at the top with `pietto==0.2.2` |
| 83-A3 | The wheel and sdist work in clean environments as the matrix claims | `DIST` from the one Gate 2; install logs | Gate 2's package check with the consumer sample in every cell; fresh installs from `DIST` on CPython 3.12.13, 3.13.13, 3.14.5; the release head's natural CI Windows 3.12/3.13 jobs for the compile-only cells |
| 83-A4 | Bundles and saved jobs from `0.2.2` are refused, never misread | `0.2.2`'s bundle; the owner tests of PIE-R1009 | `0.2.2` export → `0.2.3` load: PIE-R1005; saved job: `tests/test_execution_api_retirement.py` (a live one NOT_RUN unless the lead takes one PostgreSQL slot; the Gate 1 record) |
| 83-A5 | Only the authorized version and bytes are published, under every gate of PL.124 (3) | PL.124 (3), PL.127, PL.135 (4); C12's map of the review's 37 dispositions; D1's check; D0's process list | Each of the 37 dispositions placed in `REL` (C12 lens 5, a D0 input); the authorization's version and channels, `REL`, `TREE` and the two SHA-256 equal the D2 arguments and `sha256sum DIST/*`; otherwise nothing runs |
| 83-A6 | The channels carry the audited bytes | GitHub assets, PyPI files, `SHA256SUMS`, read-back logs | Download → digest → `cmp` with `DIST`; fresh PyPI installs on 3.12.13, 3.13.13, 3.14.5; README quick start; extras; upgrade and pin back |
| 83-A7 | The records and the anchor match what was published | Status, roadmap, the publication PL row, the completion audit, the recapture's sandbox commit | README back on `main`; the anchor's SHA-256 named; the recapture at `0.2.3` differs from γ's only in version strings and code identity |

Regression: every contract the freeze record lists, bound to the owner
tests that the release tree's Gate 2 runs and to natural CI's 43 jobs; the
published `0.2.x` bytes never change and no version number is reused.

## Baselines

**Baseline F** (the freeze, PL.136 (1)). List F, the only changes the
release batch may make on γ:

| Class | Paths and content |
| --- | --- |
| F1 Version owners | What `release_prep.py bump ROOT 0.2.2 0.2.3` changes: `pyproject.toml` version and Documentation link, `src/pietto/cli.py` `_FALLBACK_VERSION`, `uv.lock`'s pietto version, `tests/_pietto_results_consumer.py`, `THIRD_PARTY_NOTICES.md` (three lines), README's badge, version sentence, wheel name and its 52 `main` links pinned to `v0.2.3` |
| F2 Version-derived values | `tests/_pietto_project_join_differential.py`'s `EXPECTED_COMMON_MANIFEST_SHA256`, only if its manifest carries the version |
| F3 Hand-written version lines | The lines the runbook's C7 lists, each classified in the run record |
| F4 Status lines | Forward-looking sentences that `0.2.3` makes past; none in `docs/spec/` but C7's named ones |
| F5 Notes | `docs/release-notes.md`'s one assembly, fill and the fragments' deletion |
| F6 Phase83 records | `docs/phases/phase-83/`, the PL rows, `docs/status.md`, `docs/roadmap.md` |
| F7 Repairs under PL.135 (3) | The paths under `tests/`, `.github/`, `ci/` or `scripts/` that a repair of a failed Gate 2 or natural CI changed, each with its cause recorded in this route and the published bytes unchanged (the runbook's `distcmp`); empty unless such a repair happens |

**Baseline P** (`0.2.2`, PL.136 (1)): the consumer sample, 82-A2's owner
tests and goldens, and the fragments, mapped both ways (runbook P1–P2,
C13b).

**CX-01's erratum** (PL.136 (4)). Phase82's
[P09 record](../phase-82/route.md#p09-record) lists CX-01 as "Repaired in
the batch's commits", but no commit repaired it, as C12's check of the
review's dispositions found: under a declared `resource_limits.sql_bytes`
that lies between the old and the new length of the MySQL project SQL that
`82-f05` (a `Timestamp` `nullif`) or `82-f06` (E4B's `count(-x)`) changes,
a program that `0.2.2` verifies is BLOCKED on the freeze, with PIE-B1007
`sql_byte_limit`, or PIE-B1003 `unary_sign_requires_int_operand` for the
`count`. The refusal enforces the caller's own cap and no code changes:
PL.132 (4) R1 reads with that exception, the `0.2.3` notes carry the
Status rows, and PL.132 and Phase82's route keep their text. A freeze
record that disagrees with `main` is stop point 15's case, so the lead
reports it to the owner.

## Positions and order

A position is a place, not an order; each binds its exact inputs, write
set, commands and cost when expanded. Phase83 adds no test file.

| Position | Delivers | Depends on |
| --- | --- | --- |
| P00 | Gate 0 and this Gate 1 record, `REC`; the ten-slowest profile NOT_RUN (Gate 0) | γ's CI green; the owner's answers |
| P01 | Baseline P: `0.2.2`'s side, the two-way map, the notes draft | Gate 0 |
| P02 | The release commit: migrate, assemble once, fill, audit, bump, hand-written lines, version-derived values; baseline F | P00, P01 |
| P03 | The independent check and the batch audit, one round, with the review's 37 dispositions mapped to `REL`; a medium or worse finding stops for the owner (stop point 15); its repairs | P02 |
| P04 | The one Gate 2 on the release tree (`DIST`); the install audit and baseline P's `0.2.3` side | P03; the drain |
| P05 | Gate 3: the release batch's push and natural CI | P04; PL.135 (2) |
| P06 | D0–D3: gates, quiet host, rehearsal and authorization check, publication, read-back; `83-D2-EXIT` | P05; PL.135 (4) |
| P07 | The recapture at `0.2.3` in the sandbox, recorded by its commit | P06's D3a; γ's recapture committed (Gate 0) |
| P08 | D4 and the completion audit: README back to `main`, status, roadmap, project-package, the publication row, the audit and handoff; Gate 2, push, natural CI | P06, P07; PL.135 (2) |

### Batches and pushes

| Batch | Content | Push |
| --- | --- | --- |
| Release | `REC` (P00) and `REL` (P02–P04), `REL` its head and the tag's target | Fast-forward under PL.135 (2) and D77.06's conditions; then the tag under PL.124 (3) |
| Closure | D4 and the completion audit (P08) | Fast-forward under PL.135 (2) and D77.06's conditions |

One Gate 2 and one natural CI per batch; a failed Gate 2 is repaired and
run once more on the new tree; a failed natural CI is kept and repaired in
a child, never rerun. Either failure on the release batch is read by bytes
(PL.135 (3)): a repair that meets its conditions (cause known and recorded
in this route, only `tests/`, `.github/`, `ci/` or `scripts/`, the
published bytes unchanged, the final Gate 2 and natural CI green) proceeds
under the pre-authorization and is listed in the completion audit, and any
other repair is a decision sheet.

## Stop points

The workflow scripts carry these; the runbook's table S1–S16 gives each
action.

1. γ's natural CI is not green: no Gate 0 (Phase82 field 27's repair
   rule).
2. A Gate 1 answer is missing: its default.
3. Baseline F finds a path or line outside list F.
4. Baseline P finds a difference with no note, or a note with no
   difference; a behaviour difference with no decision is a real bug and
   goes to the owner (Phase82 stop point 12).
5. The check or audit finds a real bug, or a repair would change product
   bytes.
6. Gate 2 fails. 7. Natural CI fails (for both, the tag then as PL.135 (3)
   reads a failed gate). 8. `main` moved since rebind.
9. D0 is not met. 10. D1's authorization check mismatches. 11. D2 fails
   (before or after the tag push). 12. The read-back fails twice.
13. The recapture at `0.2.3` differs from γ's beyond version strings and
    code identity.
14. A ledger figure reaches 80% (PL.15 raise, reported) or a ceiling
    (stop).
15. A late review finding of medium or worse, a medium or worse finding of
    Phase83's audit (C12's independent check and batch audit), a freeze
    record that disagrees with `main` or an invalid receipt: Phase82 stop
    point 12; the line stops and the owner chooses a revised freeze
    record, a deferral to a breaking release or an exception of the
    policy.
16. The owner gives a new instruction, or a current contract conflicts
    with this route.

## Budget

Phase83's ledger P83 is `C16/F150/D8,000/S4` under PL.15 (PL.135 (1)),
opened at this Gate 1; the lead books on it, from the lanes' own records,
the start pack and every later Phase83 run. The recapture's work books to
Stage 2. Planning medians, not caps:

| Position | C | F | D |
| --- | ---: | ---: | ---: |
| P00 (with the ten-slowest profile) | 0 | 12 | 550 |
| P01 | 1 | 12 | 1,200 |
| P02 | 1 | 8 | 800 |
| P03 | 4 | 30 | 1,500 |
| P04 | 0 | 8 | 250 |
| P05 | 0 | 0 | 100 |
| P06 | 0 | 2 | 400 |
| P07 (the record only) | 0 | 0 | 100 |
| P08 | 2 | 20 | 1,100 |
| Reserve: one repair round, one more Gate 2 | 4 | 28 | 350 |
| **Total** | **12** | **120** | **6,350** |

## Single writers and the other lines

`docs/release-notes.md` has one writer, P02 (assemble once, fill once);
`README.md` P02 (pin) and P08 (unpin); the version owners only through
`bump`; `docs/decisions.md`, `docs/status.md`, `docs/roadmap.md` and
`docs/phases/phase-83/` the lead. No product code, grammar, generated
file, golden, `ci.yml`, `ci/workloads.toml`, `pyproject.toml` dependency
or `uv.lock` pin is Phase83's. The sandbox and its temporary CI branches
never write `main` (PL.112, PL.124 (4)). One Gate 2 on the integration
host at a time; no database container on the normal path.

## Macro rounds (the initiation gate's FULL tier)

**Round 1 — R A C → B J0 → D E F G → H I S.**

- **R, review.** (1) Phase82 ruled all 32 ledger rows; the owner said "冻结"
  at 16:00:00Z and γ was pushed at 16:00:16Z. (2) The external review
  returned 37 findings, all real, on pages that had passed their own
  rounds (82-1). (3) `0.2.2`'s release needed four Gate 2 runs on release
  trees (`v022-c12` FAIL on a typing error, then `c12b`, `c12c` and `c12d`
  PASS around the batch audit's repairs), plus D4's, and waited about 4
  hours at D2 for the owner on idle editor processes. (4) The ten-slowest
  profile was NOT_RUN in Phase81 and Phase82 for lack of a PL.07 reading.
  (5) The sandbox's corpus stood at 73,020/73,061 on `87ec5f80`; its
  recapture at γ's push was running at Gate 0. Lessons taken: bound each
  universal sentence of the notes by the code and write each new claim
  from public output (82-1, 81-2); ask every day-of-release trust question
  at Gate 1 (PL.135 (4)), not at D0; rehearse the real commands on the
  draft (79-3: P09's dry run of `migrate`, `assemble`, `fill`, `audit` on
  γ found nothing, and P02 reruns it on `REC` before C4).
- **A, capabilities.** Present: the repository's release tools on the
  archived layout, the consumer sample in every package cell, `gate2.sh`,
  the publication script with offline tests, `0.2.2`'s read-back scripts.
  Missing: a PL.07 reading of γ's CI health (NOT_OBSERVED at Gate 0), and
  with it the ten-slowest profile; a Windows host read-back (not claimed;
  the Gate 1 record).
- **C, cost.** P83 `C16/F150/D8,000/S4`; wall time about 1–1.5 days from
  Gate 0, of which the owner's answers, Gate 2 (about 25 min), natural CI
  (about 17 min, twice), D2 (about 3 min), D3 (about 30 min after a
  10-minute wait) and the recapture (about 48 min, sandbox).
- **B, J0, the stage goal.** The `0.2.x` freeze ends in a published anchor
  for the Rust stage's byte parity (`0.3.0`, PL.117). Success: `0.2.3` on
  GitHub and PyPI, byte-equal to the audited `DIST`, equal to the freeze
  but for its version, with notes that disclose every difference from
  `0.2.2`. It does not include any new pin (PL.135's report), the
  extension's release or a Windows host read-back.
- **D E F G, mission, scope, readiness, external evidence.** Mission and
  scope above; readiness: Phase82 closed, the review disposed of (each
  disposition checked again in C12 lens 5), the tools synced, γ's Gate 2
  passed; G: `NOT_APPLICABLE`, Phase83 enters no new domain; publication
  trust (signing, Trusted Publishing) is Phase84's Gate 1.
- **H I S, risks and deferrals.** The three highest: a failed gate turns
  into a decision sheet and lengthens the window (put to the owner, who
  chose the byte reading, PL.135 (3)); a failure after the tag push cannot
  be undone; a note missed or wrong across 48 fragments. Deferrals, each
  with its owner and latest point: the dependency batch for #134–#137,
  whose versions are decided then (the lead prepares it, after
  `83-D2-EXIT`; it ships with the next `0.2.x`); the extension CI's
  `0.2.3` cell (the owner, before Phase83's completion audit); the
  ten-slowest profile, NOT_RUN for lack of a PL.07 reading (Phase90's Gate
  0, the next phase to open); Phase82's untaken items (their owners, as
  its audit lists).

**Round 2 — J V K L → Q.** J: [Acceptance](#acceptance). V: the regression
line above. K, the agents' short rules: read only through the runbook's
commands; no tag, upload or push outside PL.135 (2) and PL.124 (3); never
read the owner's configuration; scratch under `~/.pietto-host/tmp/`; every
failure kept. L: [Closure and handoff](#closure-and-handoff). Midpoint:
none (Phase83 is small); the stop points are the workflow's ends.
Unfreeze: stop point 15. **Q**: every requirement of the Phase 83 row and
of Phase82's handoff (two comparisons, the consumer sample, 82-A2's owner
tests, the notes after the archive's pointer, PL.124 (3)) has a position;
the locked choices are the Gate 1 record; the medians sit inside P83; the
dependencies point only to earlier positions, γ or owner answers, with no
cycle; safe execution is fields 12–14 with stop points 9–11.

## Initiation-gate fields

| # | Field | Binding |
| ---: | --- | --- |
| 1 | Live authority | Gate 0: `91e531ed` (tree `d1c75eff`) equal to `origin/main` and `git ls-remote`, clean, no Git operation, natural CI `47371061946` success, CI health NOT_OBSERVED; the rows the Gate 1 record cites; the 19 contract pages of the freeze record |
| 2 | Outcome | `0.2.3` published on the GitHub release and PyPI, the audited bytes, equal to the freeze but for its version, its notes complete against `0.2.2`. Not: features, pins, platforms, an extension release, signing |
| 3 | Semantic model | Unchanged: the frozen contracts; no product code changes but `_FALLBACK_VERSION` |
| 4 | Identity | The freeze: γ's commit and tree, no digest (Phase82 A3). The release: `REL`, `TREE`, the tag `v0.2.3` and its tag object, the wheel's and sdist's SHA-256 in `SHA256SUMS`, the anchor (policy "The reference"). Forbidden shortcut: a rebuilt "same version" artifact; only `DIST` is published |
| 5 | Construction states | `CANDIDATE` → `AUDITED` (C12) → `SEALED` (C13) → `PUSHED` (C14) → `CI_GREEN` (C15) → `PUBLISHED` (D2) → `READ_BACK` (D3) → `RECORDED` (D4); `PARTIAL_FAILURE` after a post-tag stop. Publication is legal only from `CI_GREEN` with A1–A5 passed |
| 6 | Proof posture | Asserted: the PL rows. Derived: list F, the two-way map. Observed: P1's `0.2.2` run, C13b, the read-back, the recapture. Verified: Gate 2, natural CI, D2's byte checks. Unknown: γ's CI health (NOT_OBSERVED). Disproven: none |
| 7 | Layer ownership | Release tools (`scripts/release*.py`, `publish_release.py`): unchanged; the notes: P02; records: the lead; read-back and recapture: outside the repository |
| 8 | Dependency direction | Unchanged; the sandbox reads the published wheel and never writes `main` |
| 9 | Versioning and migration | `0.2.3` = the freeze; later `0.2.x` add compatibly only (PL.100); breaking items wait for `0.3.0` or the next breaking release (PL.117); no migration of bundles or jobs (PL.101 (1)); no window after `0.3.0` (PL.100 (ix)) |
| 10 | Requirements vs capabilities | The matrix's cells and receipts unchanged (its extension row restated in the release commit: the extension's CI covers Pietto `0.1.10` to `0.2.2`, C7); no pin moves (PL.124 (3), baseline F); one accepted release per family (PL.120 (4)) |
| 11 | Interchange | What crosses: the wheel, sdist and `SHA256SUMS` to GitHub and PyPI; the recapture reads the PyPI wheel; nothing else |
| 12 | Execution | No database on the normal path; D3's installs only; the `duckdb_arrow` example in process |
| 13 | Resource lifecycle | Release worktree, `base-wt`, venvs `v023-release` and read-back venvs created and removed by the lead; the drain from C13 to D3a; acquisition consolidation reserved at Gate 0 (Phase83 changes only version-derived test values) and done in P08 |
| 14 | Security and trust | Credentials as PL.135 (4) settles them, only in D2's process environment, never printed or written; quiet host; the script's own guards (no `CI`/`GITHUB_ACTIONS`, tokens stripped, upload URL fixed); CI health only with PL.07's token; lanes never read the owner's configuration |
| 15 | Algorithms | None new |
| 16 | Complexity | No algorithm changes; R11's limits as Phase82's audit lists them, equal at Gate 0. `NOT_APPLICABLE` for new complexity budgets: Phase83 changes no algorithm; owner: Phase90's Gate 1, the next phase to open (PL.117) |
| 17 | Invalidation | A change after C12 reruns C1, C5's review grep, C6, C7's greps, C10, C11's manifest digest when it touches `src` or `tests`, C11b (list F), the probes it touched, a `git diff --stat` over `src tests scripts pyproject.toml uv.lock`, and C13; a change after C13 reruns C13 and invalidates `DIST`; a change after C15 invalidates the tag's gates (as PL.135 (3) reads them) |
| 18 | Cache | None added; the uv cache and `DIST` are inputs, not authority |
| 19 | Concurrency | One Gate 2 at a time; the drain; no other push in the window; one D2 |
| 20 | Diagnostics | Unchanged: codes and locked orders frozen (PL.100 (ii)); the notes list every code change since `0.2.2` (D19's, PIE-S2333's narrowing, PIE-S2381/PIE-S2333 for CX-04) |
| 21 | Inspection | Unchanged |
| 22 | UX | No new spelling: `NOT_APPLICABLE`, Phase83 admits none; owner: Phase90's Gate 1, the next phase to open (PL.117 keeps `0.3.0` to parity). The user's experience here is the notes and the install |
| 23 | Conformance | The 19 contract pages, the policy and the matrix at the `0.2.3` revision; the corpus recaptured at `0.2.3` |
| 24 | Differential and fuzz | No new campaign; the recapture's comparison γ ↔ `0.2.3` |
| 25 | Packaging | `DIST` from the one Gate 2, sdist members checked by the package smoke's `_inspect_sdist`, the wheel's `Generator` recorded (C13), classifier `2 - Pre-Alpha`; no new dependency |
| 26 | Support matrix | Unchanged: Linux x86-64 on CPython 3.12, 3.13, 3.14 as the matrix states; Windows compile-only on 3.12 and 3.13; macOS and aarch64 not verified |
| 27 | Release, deprecation and EOL | `0.2.3` under PL.124 (3); a GitHub pre-release (PL.135's report); deprecations in the documentation only; no `0.2.x` window after `0.3.0`; a post-tag failure is not undone |
| 28 | Readiness and deferrals | Closed: Phase82, γ's Gate 2, the extension's sync push (x-01 `3ee304f5`, CI green). Checked, not assumed: the review's 37 dispositions, each placed in `REL` by C12 lens 5 and bound at D0. Pending: the recapture at γ's push (Gate 0; the completion audit names its commit). Deferred with owners and latest points: the extension CI's `0.2.3` cell (the owner, before the completion audit); the dependency batch for #134–#137 (the lead, after `83-D2-EXIT`, with the next `0.2.x`); the ten-slowest profile (Phase90's Gate 0); Phase82's rows 1h and 6b and the ENUM limitations (their owners, their next Gate 1) |
| 29 | Slice route | Gate 0 → P00's Gate 1 record ∥ P01 → P02 → P03 → P04 → P05 → P06 → P07 → P08, as the positions table's dependencies state; two batches |
| 30 | Repair and stop | [Stop points](#stop-points); the budget under PL.15; a failed Gate 2 repaired and run again on the new tree; a failed CI kept and repaired in a child; the tag after either as PL.135 (3) reads it; every failed run kept and counted |

## Closure and handoff

Phase83 closes with P08's completion audit after the acquisition review
(version-derived values only, unless a repair adds more). It records the
positions and their rework, the acceptance's three layers and regression,
the two baselines, the publication (tag object, times, CI runs, both
SHA-256), the read-back, the recapture at γ's push and at `0.2.3` with
their sandbox commits and difference classes, the ledger's use, the
ten-slowest profile (NOT_RUN at Gate 0 and deferred to Phase90's Gate 0,
or run if a PL.07 reading comes first), any repair under PL.135 (3), Gate
2 durations, lessons and the untaken items. Its handoff gives the Rust
stage the anchor and the recaptures; gives Phase84 the release procedure
and the compatible-change rules; and gives the lead the dependency batch
for #134–#137 and the extension CI's `0.2.3` cell if the owner asks for
it.
