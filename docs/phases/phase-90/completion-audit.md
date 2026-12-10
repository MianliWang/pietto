# Phase90 completion audit

Phase90 brought the Rust rewrite that PL.109 decided to `main` in five
landings under its [route](route.md), the Phase 90 row of the
[roadmap](../../roadmap.md#phase90-scope), and released `0.2.4`, the
switch that makes the native build the only implementation (PL.117,
PL.152 (1)). This audit checks each landing against the route's
[Gate 1 record](route.md#gate-1-record), its
[stop points](route.md#stop-points) and the acceptance items 90-L1 to
90-L5; it records each landing with its rework, the register's rows by
class, the corpus comparisons, the measured CI wall against the 20-minute
line, the applicable CI health, the acquisition review with the bounded
ten-slowest profile, the Gate 2 durations, the review cost and the
ledger, the lessons and the untaken items, and it ends with the handoff
to the package-compilation work package PC, to the next phase, PC2, and
to Phases 84–89. The start pack, the sandbox's records and the lead's
records are owner-held working records outside Git; the
[decision record](../../decisions.md) holds the owner's answers that the
route cites. Live `main` and its natural exact-head CI remain the
lifecycle authority.

## Baseline and batches

All times are UTC. Each push followed a passing Gate 2 on its exact tree.

| Step | Fact |
| --- | --- |
| Gate 0 | `a3f6f748` (tree `79897c30`), Phase83's closure batch, with its natural CI `47429568599` green, bound at 21:53:53Z on 2026-12-04 ([Gate 0](route.md#gate-0)) |
| Gate 1 | The owner's answers that PL.138, PL.141, PL.143, PL.145 and PL.147–PL.154 record and the lead's rulings that PL.139, PL.144 and PL.146 record, with the rows that the [Gate 1 record](route.md#gate-1-record) cites |
| L1 | 12 commits to `31e0bbdb` (tree `734df935`), pushed at 05:11:46Z on 2026-12-05; its natural CI `47482566952` failed only in a Windows test that L1 added (21.4 minutes). The repair child `3193d33a` (tree `1b93744f`; `47486947402`, 61 jobs, 20.75 minutes) and topology 5's child `b0b96c04` (tree `40cc637c`; `47496834917`, 52 jobs, 18.7 minutes) are green |
| L2 | 21 commits to `b8015539` (tree `ba1c925b`), pushed at 07:24:36Z on 2026-12-06 (`47622727457`, 43 jobs, 18.0 minutes); `90-C1` and `90-CP` became `main` events; PL.146's child `41bab00d` (tree `ffd60ad2`; `47627906225`, 19.6 minutes) |
| L3 | 29 commits to `f5e4e250` (tree `9b1d6927`), pushed at 22:00:18Z on 2026-12-07 after its second Gate 2 (`47929226006`, 43 jobs, 50.35 minutes) |
| L4 | 20 commits to `f1c098ab` (tree `e383f1fc`), pushed at 11:16:12Z on 2026-12-08; its natural CI `48048090530` passed 42 of its 43 jobs, `Native / Rust checks` cancelled at its 60-minute limit, and the head stays as it is. The repair child `6033c2a0` (tree `a13b356b`), pushed at 12:46:49Z, passed all 43 jobs in 46.95 minutes (`48063166729`) |
| L5, the switch batch | 18 commits to `f45007a9` (tree `65a190a9`) on `6033c2a0`, pushed at 02:48:25Z on 2026-12-10 after Gate 2 `p90-l5` passed 12,707 tests with 203 skips; its naturally green head is `90-PG`: `48459443997`, push/main attempt 1, all 45 jobs of topology 7 in 68.38 minutes, with no red head and no repair child |
| Release batch | The release commit `6252e048` (tree `c329de22`) on `90-PG`, pushed at 11:56:35Z on 2026-12-10, after `90-PG`'s natural CI had ended green at 03:56:54Z; its Gate 2 `p90-rel024d` passed 12,707 tests with 203 skips after three failed runs ([Gate 2 durations](#gate-2-durations)); its natural CI `48540473123`, push/main attempt 1, passed all 45 jobs in 16.02 minutes; `windows.yml`'s `48543307165` passed its 7 jobs and `rust-release.yml`'s `48543312528` its 13, both dispatched on it at 12:13Z (PL.153 (1), PL.155) |
| Publication | The release script's second execution, from 13:40:19Z to 13:42:46Z on 2026-12-10: the annotated tag `v0.2.4` (tag object `0b7d2600`, tagged at 13:41:36Z), the GitHub pre-release published at 13:41:54Z with the four wheels and `SHA256SUMS`, and the four wheels uploaded to PyPI from 13:42:01Z to 13:42:10Z, every file downloaded back byte-identical; its first execution, at 13:36:10Z, stopped before the tag with nothing published (PL.155). The read-back from PyPI, from 13:53:08Z to 13:53:20Z, passed: fresh installs on CPython 3.13.13 and 3.14.5 found `0.2.4`, CPython 3.12 found `0.2.3`, and on 3.13.13 the README quick start's SQL was the README's byte for byte (PL.155). |
| Closure batch | Two commits on the release commit, the post-release documentation and this audit; the batch's Gate 2 is stated by its tree and counts in the audit commit's message, outside the tree it validates, and its natural CI is the batch's record |

From Gate 0 to `6033c2a0`, 86 commits reached `main`; L1–L4 took eleven
Gate 2 runs with a result, three of them failed, beside two launches that
stopped with none, and eight natural CI runs, two of them red, each red
head kept and repaired in a child. L5 and the release commit brought 19
more, 105 from Gate 0 to the release commit, with five Gate 2 runs, three
of them failed, all on the release path, and two natural CI runs, both
green, beside the two runs dispatched on the release commit.

## Landings and their rework

| Landing | Delivered | Rework and its causes |
| --- | --- | --- |
| L1 Base | The second build entry, `[tool.maturin]` beside `uv_build`, with `pietto._native` claiming no key, the dispatch with no fallback and the code identity under R-W9-52 and R-W9-53; the seven base crates and the L1 shell; the crate-graph tool over 33 crates; the 18 native jobs as topology 4; `AGENTS.md`'s native clauses and the native validation ([L1](route.md#l1-base)) | One Windows test that L1 added failed in its natural CI: the repair child. Both runs passed the 20-minute line, set by a queue of 48 jobs against about 40 slots: topology 5's child took the nine Windows jobs off every push (PL.140) |
| L2 Compile side | The 17 compile crates and the shell's compile seams; 15 keys; the parity harness and the in-tree corpus; the register's first rows; topology 6, the native 3.13 context off every push (PL.145) ([L2](route.md#l2-compile-side)) | L2's natural CI measured the Linux wheel ending after the Rust checks, so PL.140's queue-order gate gained nothing: PL.146's child removed it |
| L3 Runtime side | The runtime crates with `pietto-adbc`, 33 members; the vendored `duckdb` with its one patch; 20 keys; every store and sink entry switched in one commit; the register's L3 rows; the pure build's repair of `mysql_rows`' CA trust ([L3](route.md#l3-runtime-side)) | The first Gate 2 failed on the execution cell `requests/r2/selected`, which the sandbox's baseline had gained with a fix that L3's Rust branch did not hold; the fix joined L3, which was cut and rehearsed again before the second Gate 2 |
| L4 Surfaces | The depth bounds that follow the caller's frames; `api.cli`, 21 keys; the vocabulary export; the release recipe and `rust-release.yml`'s 13 jobs; RG-D-L3N2-2 rewritten (PL.149 (1)) ([L4](route.md#l4-surfaces)) | Gate 2 passed on its fourth launch: the first stopped while the sandbox's pools still worked, the second failed when the sandbox's head moved under the corpus step, the third failed in one of the 14 server sets. Its natural CI built `Native / Rust checks` cold past that job's 60-minute limit: the repair child gave it 90 minutes |
| L5 Switch | The native build as the only implementation; the Python implementation, `_dispatch` and the route table removed; the build back end on maturin; PL.109 (7)'s retirements; CPython 3.13 as the floor; CI topology 7; `AGENTS.md`'s full rewrite; the four wheels and `0.2.4` ([L5](route.md#l5-switch)) | None on `main`: its one Gate 2 passed on the tree that was pushed, and its head's natural CI passed at its first attempt. Its cut was rebuilt as L5g after the host's reboot on 2026-12-09, and its rehearsals on `rust-ci/**` are development evidence. The release commit's first three Gate 2 runs failed: one for want of the masking row RG-0002, two in the sandbox's server cells, a race on Docker's published port and the oracle cache's provenance after that race's repair |

## Gate 1 rows by landing

| Landing | Rows carried | How they hold |
| --- | --- | --- |
| L1 | PL.121 (2), (4); PL.128; PL.138 (4), (5), (10); PL.139 (1); PL.140 | The 18 jobs beside topology 3's 43, 61 in all, then topology 5's 52 per push; the parser's oracle generated from `Pietto.g4` as a development and CI gate; `AGENTS.md`'s clauses (i)–(vi); R-W9-53 in L1's candidate, so stop point 16 never fired |
| L2 | PL.144; PL.145; PL.146 | RG-0001 (MASKED) and the R-REPAIR rows RG-L2DEBTS-1 and RG-L2DEBTS-2; topology 6; the gate removed on L2's measurement |
| L3 | PL.123; PL.138 (1)–(3), (8), (9); PL.139 (3)–(5); PL.141 (1), (2); PL.143 (1)–(3); PL.147; PL.148 (3), (4) | The qualified SQLite campaign, the drivers' requalification, the execution cells and the server cells in Gate 2 on its qualified wheel; the two-SQLite guard with R-W9-43's words; interop's data through PyArrow; `postgres_adbc` through the user's driver library with its `RECORD` check; the vendored `duckdb` (RD-R-W9-51); DuckDB's `icu`, `json` and `parquet` |
| L4 | PL.141 (3); PL.143 (5), (10); PL.149 (1); PL.150 | `rust-release.yml` off every push, each day and on the release commit; `grammar/vocabulary.json` and its packaged copy; the metadata-only psycopg check; the remaining over-refusals as lines of L4's native fragment, with no register row |
| L5 | PL.109 (7); PL.117; PL.143 (4), (6), (7), (11); PL.148 (1), (4); PL.149 (2)–(4); PL.151 (1); PL.152; PL.153; PL.154 | The switch and its retirements; no sdist; Teach's Gate 2 subset in the validation rules; RG-SW-15 registered; the 3.13 floor and the two toolchain runtimes' notices; the optional-dependency law's new wording; `0.2.4` and every later release a `0.2.x` until Phases 84–89 have shipped; topology 7, release trust A′ plus C and the wheel table; the approved `AGENTS.md`. `90-PG`'s natural CI ran topology 7's 45 jobs green |

The defaults of r19's 3.4 (its DuckDB half), 4.1, 7.1, 5.1, 5.2, 2.5 (b)
and S-3 held as the Gate 1 record states them, 4.1's as PL.150 revises
it. r19's 4.2 held: no `0.2.x` before `0.2.4` carried a native artifact.

## Stop points

| Stop point | Fired | Outcome |
| --- | --- | --- |
| 1 Missing answer | No | Every question was answered before the landing that needed it |
| 2 Unregistered cell | Twice, in Gate 2 | L3's first Gate 2: the cell `requests/r2/selected`; L3 stopped, was cut again with the fix and passed. The release's first, `p90-rel024`: the cells that print the version, `pietto --version` and `pietto lsp`'s `serverInfo`, once the version moved; RG-0002 masks them (R-L5-7) |
| 3 Candidate drift | No | No landing stopped on it; L4's prerequisites record the sandbox's L3 landing equal to `main`'s on all 5,745 files |
| 4 R-LAG rows over 3 | No | The register holds no R-LAG row at the switch |
| 5 Medium or worse finding | L3; L5; the release batch; L1 (the Gate 0/1 record's review, three medium and one from its skeptic; the rules commit's, three medium, two of them rated high by its skeptic, and two more that its skeptic rated medium; the focused round, one high and five medium; the CI child's, one medium; all repaired before L1's push or in its children, one low left to the register); L2 (the focused round, two high and five medium on non-UTF-8 carries, repaired by one lane; the composition's first round three high, its second one high and two medium, one of which a focused read of the five FFI sites closed with no finding of medium or worse; the CI child's one medium; all repaired, one low of the first round with no recorded disposition); L4 (no finding recorded for its round on code; its documentation and records reviews found three high, two of them the Gate 2 line a message keeps for Gate 2, and twelve medium, all repaired before the push) | L3's review of `arrow_ffi.rs` found that four older blocks could read released or mismatched capsules; repaired in L3's crates with their witnesses and reviewed again before the push. L5's code review found one medium, a corrupt compressed archive that the privacy scan reported as a hit, and its documentation review, by the reviewers' ratings, twelve in its first round and one in its second, development.md's topology-6 job counts; all were repaired before the cut, and the delta review of the final cut found none. The release batch's audit found three medium in its first round and one in its second, each fixed in the release commit, and its third round was clean |
| 6 Gate 2 failed | L3 once; L4 twice, after one launch stopped; the release three times | Each repaired or relaunched and run again on the tree that was pushed; the release's read under PL.135 (3), the wheel's members and file contents unchanged (PL.155) |
| 7 Natural CI failed | L1 and L4 | Each head kept and repaired in a child, never rerun |
| 9 CI over 20 minutes | L1, L3, L4, L5 | L1 by topology 5 (18.7 minutes); before L2 the owner chose topology 6 on the lanes' projection; L3's 50.35 and L4's 60.25 and 46.95 minutes under PL.148 (3); L5's topology 7 measured, `90-PG` 68.38 minutes, and SW-19 returns to the owner ([below](#ci-wall-and-the-20-minute-line)) |
| 10 Owner questions | Yes | PL.141, PL.143, PL.145 and PL.147–PL.154; under PL.150 the lead approved the register rows that are no defect |
| 13 Ledger | No C, F or D count was booked on P90 or on L5 and the release, so no figure is shown to have reached 80% or a ceiling and no PL.15 raise was asked; Stage 2's lane ledger, outside P90, used D91,352 of D300,000 (30%) | See [Budget](#budget) |
| 14 L5's approval | No | PL.153 (1) gave it under conditions, and the `90-SW` sheet was answered |
| 15 New instruction | Yes | PL.150, the alpha compatibility rule, and PL.152, the renumbering, each read into the route by its Gate 1 row |
| 16 R-W9-53 | No | It landed in L1's candidate |

No record shows stop point 8, 11 or 12 firing; on the switch candidate
`scripts/vendor_duckdb.py --check` verified the vendored DuckDB
`1.20001.0` with the pending C API that R-W9-51's patch calls.

## Acceptance

| Id | Result | Evidence |
| --- | --- | --- |
| 90-L1 | The default install was unchanged, and the native install answered as the pure one, claiming no key | Gate 2 `p90-l1`'s native validation on the same suite as the pure one (37,863 passed, 328 skipped in each); the 18 jobs green on the repair child's head |
| 90-L2 | The CLI's commands, `pietto.compiler` and `pietto lsp` byte-equal in the native build | Gate 2 `p90-l2`'s corpus step on CPython 3.13.13 against `0.2.3`'s outcomes ([below](#corpus-comparisons)); `90-C1` and `90-CP` on L2's green head |
| 90-L3 | Bundles, execution, jobs, sinks and interop byte-equal, and no store opened through two SQLite copies | Gate 2 `p90-l3b`: the corpus, the execution cells, the 14 server sets and the qualified cell on the qualified wheel, each exit 0; the guard's reproducer among the register's |
| 90-L4 | Every public surface ran in the native build, byte-equal but for the register's rows and the lines of the native fragments | Gate 2 `p90-l4` as L3's with 21 keys; the native-default candidate on `rust-ci/**`: all 24 jobs at `5a71ee0a` (`48065166005`) |
| 90-L5 | `0.2.4` installs the native build only, on the four platforms | `90-PG` on the switch head's natural CI `48459443997`; the release commit `6252e048` after it; `rust-release.yml`'s `48543312528` built each platform's wheel twice, byte for byte equal, and installed it; the released Linux x86-64 wheel holds the members and file contents of the wheel that `p90-rel024d` built and installed; before the tag that wheel installed in fresh environments on CPython 3.13.13 and 3.14.5, printed `pietto 0.2.4` and imported without PyArrow, and on 3.13.13 emitted the README quick start's SQL byte for byte. The read-back from PyPI, from 13:53:08Z to 13:53:20Z, passed: fresh installs on CPython 3.13.13 and 3.14.5 found `0.2.4`, CPython 3.12 found `0.2.3`, and on 3.13.13 the README quick start's SQL was the README's byte for byte (PL.155). |

Regression: the pure build's full suite on CPython 3.13.13 in each Gate 2
before the switch, and the native suite beside it from L1; the 43 jobs of
each push and the Windows jobs in their own workflow; the A/B of pure
against native on each push's wheels from L2. After the switch the one
implementation is compared with `0.2.3`'s stored outcomes, the comparison
that the register's rows call `anchor~current`.

## The register

At the switch the register held 15 rows, which pass 588 cells of the
pack; the release commit added RG-0002, so it holds 16 rows, which pass
1,804 cells. Every row with no cell names its reproducer, a test or a
crate test in the tree.

| Class | Rows | Cells | Added |
| --- | --- | ---: | --- |
| MASKED | RG-0001, the bundle's code-identity and producer fields; RG-0002, the version that `pietto --version` and `pietto lsp`'s `serverInfo` print | 580; 1,216 | L2 (PL.125 (1), PL.144 (3)); the release commit (R-L5-7) |
| R-REPAIR | RG-L2DEBTS-1, `pietto lsp`'s help text without "(alpha)"; RG-L2DEBTS-2, an unreadable code file refused with PIE-R1005; RG-L3MYSQLCA-1, `mysql_rows` trusting only the caller's CA file | 6 | L2, L2, L3 |
| KNOWN_DIFFERENCE | RD-R-W9-35, two SQLite copies in one process; RD-R-W9-42, the ADBC driver library checked against its `RECORD`; RD-R-W9-51, the DuckDB batches before a later error; RG-SW-13, the code identity's two cases; RG-SW-14, `VerifiedExport`'s object surface; RG-SW-23 and RG-SW-23-MYSQL, the TLS common-name checks; RG-D-L3N2-2, the metadata-only psycopg check; RG-SW-15, job storage refused on Linux aarch64; RD-PL150-5, a shadowing `_duckdb` module that `duckdb_arrow` no longer checks | 1 | L3 (L4 rewrote RG-D-L3N2-2); RG-SW-15 (PL.148 (4)) and RD-PL150-5 (PL.150 (5)) at L5 |
| R-BRK | RG-PL109-7, `pietto.sql`'s module surface without `emit_postgres_sql` | 1 | L5 (PL.109 (7)) |

Open rows for the lead after the switch: every KNOWN_DIFFERENCE row stays
until its difference is removed or the row is withdrawn; RD-R-W9-51 goes
with the vendored `duckdb` crate ([Handoff](#handoff)).

## Corpus comparisons

Each Gate 2 from L2 compared the native install with `0.2.3`'s outcomes
on CPython 3.13.13.

| Gate 2 | Compile corpus | LSP records and tests | Execution and servers |
| --- | --- | --- | --- |
| `p90-l1` | No key claimed: trivially equal | — | — |
| `p90-l2` | 73,061 cells: 72,475 identical, 580 masked (RG-0001), 6 registered (RG-L2DEBTS-1) | 1,099 and 131 identical | — |
| `p90-l3b` | As L2's | As L2's | The execution cells, the qualified SQLite cell and the 14 PostgreSQL and MySQL server sets, each exit 0 |
| `p90-l4` | As L2's | As L2's | As L3's |
| `p90-l5` | As L2's: 73,061 cells, 72,475 identical, 580 masked (RG-0001), 6 registered (RG-L2DEBTS-1), none unregistered | 1,099 and 131 identical | 942 execution cells in eight families, 940 identical and 2 registered (RD-R-W9-51, RG-PL109-7); the qualified cell; the 14 server sets, the 13 owner sets' oracle from the cache; the probes cell's 10 families accepted; each exit 0 |
| `p90-rel024d`, the release's | 73,061 cells: 72,473 identical, 582 masked (RG-0001's 580, RG-0002's 2), 6 registered | 1,099: 3 identical, 1,096 masked; 131: 11 identical, 120 masked by the version mask (R-L5-7), 118 of them RG-0002's and 2 outside the pack | As `p90-l5`'s |

The platform rehearsals compared each platform's native wheel too, as the
route's landing entries record; they are development evidence and never
Gate 2.

## CI wall and the 20-minute line

| Head | Run | Jobs | Wall (minutes) | Against the line |
| --- | --- | ---: | ---: | --- |
| L1 `31e0bbdb` | `47482566952` | 61 | 21.4 | Over; red (one Windows test) |
| L1's repair `3193d33a` | `47486947402` | 61 | 20.75 | Over: a queue of 48 jobs against about 40 slots |
| Topology 5 `b0b96c04` | `47496834917` | 52 | 18.7 | Under |
| L2 `b8015539` | `47622727457` | 43 | 18.0 | Under |
| PL.146 `41bab00d` | `47627906225` | 43 | 19.6 | Under |
| L3 `f5e4e250` | `47929226006` | 43 | 50.35 | Over, cold after the new `Cargo.lock`; allowed by PL.148 (3) |
| L4 `f1c098ab` | `48048090530` | 43 | 60.25 | Over; red (`Native / Rust checks` at its limit) |
| L4's repair `6033c2a0` | `48063166729` | 43 | 46.95 | Over: `Native / Rust checks` built without the cache that the cancelled run never saved |
| `90-PG` `f45007a9` | `48459443997` | 45 | 68.38 | Over: a push that changes `rust/` (PL.148 (3)); its longest job, the Windows wheel, 47.82 |
| Release `6252e048` | `48540473123` | 45 | 16.02 | Under, with its one-line change to `rust/` |

Topology 7, L5's, was rehearsed in three pushes of an earlier cut of the
switch candidate before L5's push, each 45 jobs with no job queued longer
than 0.1 minutes: a cold push took 54.1 minutes (`48213950675`), set by the
Windows wheel's 52.5; a push that changes `rust/` 37.4 (`48221069748`),
set by the macOS `execution` test shard, whose own Pietto crate chain
takes 28 minutes to compile even with the third-party layer restored; and
a push that leaves `rust/` alone 16.6 (`48225851563`), 11.2 without its
one shard that ran cold. The cold push stored 6.81 GB of cache, the
second 3.81 GB more, and the repository's cache stopped at 10.62 GB, near
its limit, after evicting every entry of `main`. So a push that changes
`rust/` stays over the line on topology 7, and more test shards would not
shorten the compile chain of Pietto's own crates that sets it; SW-19
returns to the owner with these numbers and `90-PG`'s measured wall, as
PL.148 (3) answered. These runs are development evidence; their four red
jobs each time were defects of that cut, which later cuts repaired.

## CI health

The one PL.07 reading that PL.149 (4) allowed was taken on L3's head,
`47929226006`: INSUFFICIENT_EVIDENCE and WATCH, with no comparable
sample, since the test set changed in all three runtimes; advisory and no
proof of green (PL.07). Its slowest shard ran 981 seconds
(`general-runtime-2` on 3.13) and its slowest node 384 seconds
(`tests/test_harness_plan_conformance.py`, `shared-acquisition` on
3.13). No reading of a later run was made, so the health of L4's runs and
of `90-PG` is NOT_OBSERVED.

## Acquisition consolidation

The review covers the tests and helpers changed from Gate 0's `a3f6f748`
to the switch head, with the direct consumers of the shared helpers they
change, under the [phase-end acquisition
consolidation](../../development.md#phase-end-acquisition-consolidation).

- **Inventory.** The switch's test conversion dominates: of Gate 0's 575
  test owners 238 were deleted, 312 changed and 7 added, leaving 344; of
  its 199 helpers 119 were deleted, 52 changed and 13 added, leaving 93.
  The new owners are the conformance harness
  (`tests/test_harness_conformance.py` with its seven
  `tests/_pietto_harness_conformance_*.py` helpers and
  `tests/conformance/`), `tests/test_release_native_build.py`,
  `tests/test_release_native_wheels.py`, `tests/test_repo_crate_graph.py`,
  `tests/test_repo_privacy_scan.py`, `tests/test_parser_vocabulary_export.py`
  and `tests/test_ir_outcome_vectors.py`; the other new helpers are the
  public-surface helpers that the conversion shares
  (`tests/_pietto_cli_public.py`, `tests/_pietto_semantic_check.py`,
  `tests/_pietto_semantic_public.py` and three execution helpers). The
  forged-input tests moved into the crates as Rust tests (PL.148 (1),
  PL.150 (4)). The counts are the switch head's,
  `f45007a9`'s, equal to the candidate's.
- **Consolidated.** In `tests/test_harness_target_conformance.py` every
  tampered receipt revalidated the same public artifacts; a module fixture
  now enters the existing memo, an altered artifact is still validated in
  full, and a memo witness still counts each distinct artifact. In
  `tests/test_harness_execution_api.py` the DuckDB public-entry test ran
  the frozen oracle's subprocess again on the checker test's input; it now
  runs once per module, still in a fresh interpreter. The performance
  helper's profile counts `pietto._native`'s functions as product calls,
  which the switch made built-ins. Development measurements on two local
  workers cut `test_harness_target_conformance.py` by about 55–64% and the
  two files' wall by about 45%, which moved the critical path to
  `test_harness_execution_api.py`.
- **Kept fresh or as exceptions.** The identity tests of an edited install
  copy (R-W9-53) and the conformance harness's hash-seed subprocess stay
  fresh. `tests/_pietto_semantic_check.py` and
  `tests/_pietto_semantic_public.py` do the same preparation with two
  record shapes; merging them rewrites 19 consumers for no time, so they
  stay as an exception for the semantic owner's next review.
- **Result.** Structural: the conversion runs the public CLI in process,
  with no per-test subprocess, and keeps the conformance harness in one
  acquisition group. Wall time: the two harness files above; the suite's
  node time fell with the conversion itself, which is the switch's, not
  the consolidation's.

### Ten-slowest profile

The ten slowest in-process nodes of the PL.07 reading, the
`general-runtime-*` partitions, each node at its slowest runtime, that
survive in the switch candidate's tree, as test functions that it still
defines: `tests/test_harness_execution_api.py`'s
`test_the_duckdb_native_checker_accepts_honest_units_and_refuses_each_fabricated_shape`
(166.0 seconds); `tests/test_harness_target_conformance.py`'s
`test_data_only_receipt_controls_have_nonempty_positive_denominators[postgres]`
(121.0) and `test_empty_text_anchor_requires_the_observed_var_string_type`
(34.0); five of `tests/test_harness_validation_runner_receiver.py`,
`test_acceptance_uses_only_explicit_core_and_requires_bootstrap` (44.7),
`test_full_collection_derives_remote_subset_and_rejects_false_closure`
(38.0), `test_candidate_transport_refuses_tampered_tree_or_remote_baseline`
(37.7), `test_static_producer_and_environment_remain_asserted_not_qualified`
(37.4) and `test_create_binds_candidate_repository_script_and_rebuilds_tree[True]`
(35.2); `tests/test_repo_reader_acquisition.py`'s
`test_shared_facts_match_legacy_text_ast_import_and_identifier_acquisition`
(38.1); and `tests/test_repo_test_layout.py`'s
`test_no_test_reads_the_mutable_status_or_roadmap` (30.0). Seven slower
nodes did not survive the conversion, among them the source-free
compiled corpus's two (135.2 and 95.0 seconds) and two of the compiled
families' (81.8 and 66.4).

No profile of these nodes ran before this audit was sealed: none of the
release's Gate 2 runs carried one, and the host was not quiet after
`90-PG`, so the profile is a debt (below). Expected from the development
runs: the target-conformance nodes are the receipt validation that the
consolidation above merges; the DuckDB checker node makes no product
call, and its time is the frozen Phase79 checker copying the honest
report for each fabricated shape, kept deliberately (lead), since
changing it reopens that preregistration.

### Gate 2 durations

Every Gate 2 ran on the integration host with `gate2.sh` and CPython
3.13.13, from L1 with the native checks and from L2 with the corpus.

| Gate 2 | Tree | Start and end | Minutes | Result | Pure suite | Native suite |
| --- | --- | --- | ---: | --- | ---: | ---: |
| `p90-l1` | `734df935` | 04:42:37Z to 05:11:01Z, 2026-12-05 | 28 | PASS | 37,863 / 328 | 37,863 / 328 |
| `p90-l1-repair` | `1b93744f` | 05:35:07Z to 06:03:01Z | 28 | PASS | 37,863 / 328 | 37,863 / 328 |
| `p90-ci20` (topology 5) | `40cc637c` | 07:20:36Z to 07:59:19Z | 39 | PASS | 37,881 / 328 | 37,881 / 328 |
| `p90-l2` | `ba1c925b` | 06:18:29Z to 07:23:55Z, 2026-12-06 | 65 | PASS | 37,895 / 328 | 37,895 / 328 |
| `p90-gaterm` (PL.146) | `ffd60ad2` | 08:09:59Z to 08:26:17Z | 16 | PASS | 37,895 / 328 | not run |
| `p90-l3` | — | 16:51:06Z to 18:39:00Z, 2026-12-07 | 108 | FAIL (one execution cell) | — | — |
| `p90-l3b` | `9b1d6927` | 20:12:24Z to 21:59:27Z | 107 | PASS | 37,912 / 339 | 37,906 / 345 |
| `p90-l4`, second launch | — | 07:03:03Z to 07:33:54Z, 2026-12-08 | 31 | FAIL (the sandbox's head moved under the corpus step) | — | — |
| `p90-l4`, third launch | — | 07:35:27Z to 09:21:56Z | 107 | FAIL (one server set) | — | — |
| `p90-l4`, fourth launch | `e383f1fc` | 09:23:12Z to 11:15:49Z | 113 | PASS | 37,983 / 339 | 37,976 / 346 |
| `p90-l4fix` | `a13b356b` | 12:29:46Z to 12:46:34Z | 17 | PASS | 37,983 / 339 | not run |
| `p90-l5` | `65a190a9` | 01:03:41Z to 02:47:45Z, 2026-12-10 | 104 | PASS | after the switch, one suite: 12,707 / 203 | — |
| `p90-rel024` | `24ed4ef1` | 04:25:22Z to 04:59Z | 34 | FAIL (one test: the version's cells outside the register; stopped by the lead) | 12,706 / 203, 1 failed | — |
| `p90-rel024b` | `c329de22` | 05:00:19Z to 06:44:43Z | 104 | FAIL (one server set: Docker's published port) | 12,707 / 203 | — |
| `p90-rel024c` | `c329de22` | 06:46:26Z to 09:42:25Z | 176 | FAIL (the owner sets' oracle ran live, not from the cache) | 12,707 / 203 | — |
| `p90-rel024d` | `c329de22` | 10:10:02Z to 11:55:50Z | 106 | PASS | 12,707 / 203 | — |

The counts are passed / skipped. Two launches that stopped with no
result are not rows: L4's first, at its preflight while the sandbox's
pools still worked, and `p90-l4fix`'s first, whose validation stopped
under resource pressure. A child that changes nothing in the native
closure ran no native checks and no corpus.

## Review cost

PL.115 asked the lead to measure each landing's review and report L1's.
Git holds no measured review cost of any landing, and the midpoint report
found no count booked on P90 per landing; what the records show is the
Gate 2 time above, one focused round per landing, and the repairs in the
rework column. L5's reviews, by the reviewers' ratings: the code review
of the privacy scan and the retired differential, 18 confirmed (one
medium, ten low, seven nit); the documentation review, 30 confirmed in its
first round (twelve medium, sixteen low, two nit) and 8 in its second
(one medium, development.md's topology-6 job counts, four low, three
nit), and by the batch-audit rule no third round; and the delta review
of the final cut, 9 findings with none medium or worse. The release
batch's audit ran three rounds (three medium, one, none). Neither L1's
review cost nor any later landing's was measured or reported to the
owner, so PL.115's report is a debt (below).

## Budget

Phase90's ledger P90 is `C45/F700/D16,000/S6` under PL.15 (PL.138 (7)),
through L4; L5 and the release had `C20/F220/D9,350` on top of it
(PL.148 (2)), which PL.153 (7) let the lead revise from L1–L4's
measurements. P90's actuals in C, F and D were not tallied for L1–L3 (the
[midpoint report](route.md#report-lead-with-l4s-records-2026-12-08)).
The lead did not compute the revised figure that PL.153 (7) left to
it: the dialog went out with the figure open and no count was booked
afterwards, so the use at the last status row is not known, and no
PL.15 raise was asked; the tally is a debt (below). Stage 2's lane
ledger, outside P90 (PL.114, PL.119), recorded D91,352 used of its
D300,000 at 13:52Z on 2026-12-10, against D35,090 at Gate 0. Every
failed run stays counted.

## Lessons

The [engineering lessons](../../references/engineering-lessons.md#phase90)
keep these:

- **90-1 — A corpus cell and its fix enter a landing together.**
- **90-2 — Freeze a Gate 2's inputs for the whole run.**
- **90-3 — Size a native job's limit by its cold build.**

The midpoint report's other lessons stand in the
[route](route.md#report-lead-with-l4s-records-2026-12-08).

## Debts and untaken items

| Item | Owner | Latest point |
| --- | --- | --- |
| SW-19: a push that changes `rust/` stays over 20 minutes on topology 7 (37.4 minutes in rehearsal; `90-PG` 68.38, the release commit's one-line change 16.02), set by the chain of Pietto's own crates in the macOS `execution` shard, and the cache fills the repository's 10 GB after one such push | the owner, with these numbers (PL.148 (3)) | PC's batch, the next push that changes `rust/` |
| The cache's eviction: L5 restores each job's Pietto layer before its third-party layer, so a superseded Pietto layer is the least recently used; whether a later eviction still removes a third-party layer, after which a Windows wheel builds cold for about 50 minutes, is open | the lead | before the cache next evicts an entry of `main` |
| The roadmap's deferred `verify_project_sql_plan` runs, 38 in one `compile_query` call on PostgreSQL and 70 on MySQL as the Python build measured them, which it gave to the Rust rewrite: `0.2.4`, a parity switch, did not take it, and the port was not measured; `rust/crates` holds 55 call expressions, about 9 of them outside tests | PC2, its measurement slice (lead) | PC2's Gate 1 |
| Rust code with no production caller in `0.2.4`, found by PC2's scan of `pietto-package` and `pietto-capability`: `config.rs`'s `_is_exact_int`, `discovery.rs`'s `discover_project_inputs` with its nine helpers and constants, `_PackageContentLoadResult::ok`, `package_manifest.rs`'s three `ok` and `_toml_values_equivalent`, the `ALL` of two extension-catalog enums, and the extension catalog context that production always passes as none | PC2, beside the closure that its relation-columns change retires | PC2's batch |
| From PC2's relation columns: every `explain --project` writes the relation-column view, so the package explain document's package graph, digest display and capability-portability report are lost until a later phase restores them; the owner accepted the loss, recorded in PC2's notes | PC2, then the phase that restores them | PC2's batch; restoring, its own Gate 1 |
| The vendored `duckdb` crate with R-W9-51's one patch and RD-R-W9-51 | the lead | once `duckdb-rs` has an equivalent interface at least 14 days old |
| Rust 1.100.1, eligible after 2026-12-11 (R11) | the lead | an upgrade of its own with the full corpus |
| An upstream contribution of R-W9-51's patch, an external write | the owner | the owner's word |
| Stage 2's total after its first two weeks | the owner (PL.114) | the two-week report |
| r19's 2.7b; 2.7c; the process for Phases 84, 87, 88 and 89 | Phase86's Gate 1; MC2's opening Gate 1; Phase84's Gate 0 | as field 28 states |
| The ten slowest nodes' profile (R-L5-12), run in no Gate 2 of Phase90 | the lead | the next phase's Gate 0 |
| PL.115's measured review cost, measured and reported for no landing | the lead | the next phase's first landing |
| P90's C, F and D actuals, booked for no landing, and PL.153 (7)'s revised figure for L5 and the release, never computed | the lead | the next phase's Gate 0 |
| macOS, Linux aarch64 and Windows read-backs on a host | not claimed: the wheels' installs run in `rust-release.yml` | — |

## Handoff

- **PC** gets the Rust core and `0.2.4`: it compiles a
  `schema_version = 4` root's package tree as one project on its own line,
  rebased on the switch, and lands as one batch with one Gate 2 and one
  natural CI before its release, `0.2.5` (PL.143 (8), (9), (13), PL.152
  (1)).
- **PC2**, the next phase, package-root completion (PL.151 (2)), whose
  release is `0.2.6` (PL.152 (1)), gets its Gate 1 drafted on paper, the
  owner's answers that its batch records, the measurement slice for
  `verify_project_sql_plan` and the two PC2 rows of the debts above; it
  lands after PC's batch.
- **Phases 84–89** get the Rust core and `0.2.4`, with the breaking queue
  for the next breaking release, `0.3.0`, which follows the work of
  Phases 84–89: Nullability v2, the optimizer's default and the declared-key
  field's default among it (PL.117, PL.143 (6), PL.152 (2)); before the
  first stable release no release owes compatibility with an earlier one
  (PL.150), and `0.2.3` stays the regression oracle.
- **The extension** gets the vocabulary export, `grammar/vocabulary.json`
  in the repository and `pietto/vocabulary.json` in each wheel, an alpha
  surface (PL.143 (5), (10)).
- **The lead** gets the register's open rows, the vendored `duckdb`
  crate, SW-19's answer, the open question whether a later cache
  eviction still removes a third-party layer, and the toolchain upgrade.
