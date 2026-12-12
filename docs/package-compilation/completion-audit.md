# Package compilation completion audit (PC and PC2)

PC, the package-compilation work package, and PC2, its package-root
completion and the next phase after Phase90, are work packages with no
phase number (PC.01, PL.151 (2)) that shipped together in `0.2.5`
(PL.156 (2), PL.157). PC compiles the package tree of a
`schema_version = 4` root as one set of explicit modules, and PC2 opened
on such roots what PC left refused
([roadmap](../roadmap.md#package-compilation-pc)). This audit checks
each batch against its Gate 1 rows, PC.01–PC.03 and PC2.01–PC2.09, and
against the acceptance items J1–J6 of PC2's Gate 1; it records each
landing with its rework, the register's rows that they added, the corpus
comparisons, the measured CI wall against the 20-minute line, the CI
health, the acquisition inventory, the Gate 2 durations, the review cost
and both ledgers, the lessons and the untaken items, and it ends with the
handoff that PC2's Gate 1 planned: the remaining package deferrals, a
paper pre-stable surface list, S5's deferral with the ten-slowest
profile, and the lessons. One audit covers both, since PC2 opened only
what PC left refused on the same roots and both shipped in one release.
It lives beside its subject's records under `docs/package-compilation/`,
as the MySQL catch-up's lives under `docs/mysql-catchup/` (MC.01): a
work package with no phase number has no `docs/phases/` directory. The
sandbox's records and the lead's records are owner-held working records
outside Git; the [decision record](../decisions.md) holds the owner's
answers. Live `main` and its natural exact-head CI remain the lifecycle
authority.

## Baseline and batches

All times are UTC. Each push followed a passing Gate 2 on its exact tree.

| Step | Fact |
| --- | --- |
| Gate 1, PC | The owner's answers of 2026-12-05 that PC.01 and PC.02 record and the lead's PC.03; the ledger `C40/F240/D4,000/S6` (PC.02) |
| Gate 1, PC2 | The owner's answers of 2026-12-08 that PC2.01–PC2.04 and PC2.06–PC2.09 record and the lead's PC2.05; the ledger `C38/F230/D3,800/S6` (PC2.03); PL.156, which moves PC2 into `0.2.5` and defers S5 |
| PC | Nine commits PC0–PC8 to `c5abc6105` (tree `45bc8e0d`) on `ae375a58`, Phase90's closure batch, whose natural CI `48579027117` had passed; pushed at 17:23:56Z on 2026-12-10 after Gate 2 `p90-pc` passed 12,915 tests with 203 skips; its natural CI `48603662206`, push/main attempt 1, passed all 45 jobs in 35.32 minutes |
| Fixes batch | Not PC's or PC2's, between them on `main`: 11 commits to `640804f29` (tree `714362ce`), PL.156's record, five Rust fixes, the Windows flag of PL.156 (3) and the Gate 2 speed lane's four commits, pushed at 00:30:04Z on 2026-12-11 after Gate 2 `fix025` passed 12,917 tests with 203 skips; its natural CI `48682103800` passed all 45 jobs in 36.03 minutes |
| PC2 | Eight commits to `26b04e0c9` (tree `68dbe504`) on `640804f29`, pushed at 04:12:56Z on 2026-12-11 after its second Gate 2, `p90-pc2b`, passed 12,944 tests with 205 skips; its natural CI `48711546142`, push/main attempt 1, failed 5 of its 45 jobs in 37.77 minutes, and the head stays as it is |
| Release batch | The repair child `83b3ee07a` (tree `44019e72`) and the release commit `4e7828fd4` (tree `c7b08e06`) on `26b04e0c9`, pushed at 06:10:39Z after Gate 2 `p90-rel025c` passed 12,944 tests with 205 skips; its natural CI `48726256103`, push/main attempt 1, passed all 45 jobs in 16.03 minutes; dispatched on it at 06:27Z, `rust-release.yml`'s `48728401527` passed its 13 jobs and `windows.yml`'s `48728398454` failed 2 of its 7, and the release commit stays as it is (PL.157) |
| Release child | `b16e2234c` (tree `0d871178`), pushed at 07:36:11Z after Gate 2 `p90-rel025d` passed 12,944 tests with 205 skips; its natural CI `48737690324`, push/main attempt 1, passed all 45 jobs in 30.80 minutes; dispatched on it at 07:36Z, `windows.yml`'s `48737707849` passed its 7 jobs and `rust-release.yml`'s `48737711127` its 13, and the scheduled runs `48754555043` and `48748317249` passed on it too |
| Publication | The release script's execution, from 23:24:40Z to 23:27:00Z on 2026-12-11: the annotated tag `v0.2.5` (tag object `54569e41`, tagged at 23:25:53Z) on `b16e2234c`, the GitHub pre-release published at 23:26:09Z with the four wheels and `SHA256SUMS`, and the four wheels uploaded to PyPI from 23:26:15Z to 23:26:24Z, every file downloaded back byte-identical. The read-back from PyPI, from 23:37:05Z to 23:37:14Z, passed: fresh installs on CPython 3.13.13 and 3.14.5 found `0.2.5`, CPython 3.12 found `0.2.3`, and the README quick start's SQL was the README's byte for byte (PL.157) |
| Closure batch | Two commits on `b16e2234c`, the post-release documentation and this audit; the batch's Gate 2 is stated by its tree and counts in the audit commit's message, outside the tree it validates, and its natural CI is the batch's record |

From `ae375a58` to `b16e2234c`, 31 commits reached `main`: PC's nine,
the fixes batch's 11, PC2's eight and the release path's three. PC and
PC2 took three Gate 2 runs with a result, one of them failed, and the
release path four, two of them stopped by the lead with none. Of the
five natural CI runs on these heads one was red, and of the four runs
dispatched on the release path one was red; each red head is kept and
repaired in a child, never rerun.

## Landings and their rework

| Landing | Delivered | Rework and its causes |
| --- | --- | --- |
| PC | `check --project`, `emit-sql --project`, `compile_sql` and `compile_all_sql` on a `schema_version = 4` root, which compile its package tree as one set of explicit modules; every kind across packages through a `package:NS/NAME/PATH` target of a direct dependency; `def` and `relationship` items in package modules (PC.01, PC.02); the register's rows RG-PC-1 to RG-PC-4 | Built on a sandbox line of its own beside L2–L5 and rebased onto the switch, `0.2.4`'s release commit and Phase90's closure (PC.03); before its landing review, its batch audit's two rounds, 13 defects (five medium) and then 12 (two medium), each repaired before the next; four landing review rounds, each round's repairs in place, the last clean; on `main` its one Gate 2 passed on the tree that was pushed and its head's natural CI at its first attempt, but one PC test failed `windows.yml` on the release commit: the child `b16e2234c` (the Release row) |
| PC2 | On a `schema_version = 4` root: `fmt --project` (S1), the relation columns (S2) that every `explain --project` now writes (PC2.09), the alpha `pietto lsp` (S3), `collect` and `unnest` in package modules (S4), and `compile_query` with `execute()` on the direct routes (PC2.02); the root package's optional pin (PC2.08); the pages, the register and the notes (S6) | Its first Gate 2 failed in one server set on a Docker port that never accepted a connection, a fault of the sandbox's server scripts, which were repaired outside the repository before the second; its natural CI failed in PC2.02's test of the direct routes, which opened a job workspace on hosted storage, as development runs on unqualified storage had shown since 2026-12-10, where the failure was filed as environmental: the repair child `83b3ee07a`. Its batch review's first round found one high and two medium, all repaired before its Gate 2, and its second none medium or worse |
| Release | `0.2.5`: version owners, the assembled release notes and the documentation (`4e7828fd4`) | Two Gate 2 runs stopped by the lead as the batch audit's repairs overtook their trees; the audit's first round found one high, the `Qualified 3.13` list that `83b3ee07a` needed, and its second none medium or worse. `windows.yml` on the release commit failed in a PC test that wrote its sources with Windows line endings: the child `b16e2234c`, which the tag names |

## Gate 1 rows by landing

| Landing | Rows carried | How they hold |
| --- | --- | --- |
| PC | PC.01; PC.02 (1)–(4); PC.03 | The `package:` spelling and the eight kinds across packages; the six readings, `compile_query`'s `PACKAGE_ROOT_ENTRY` refusal among them, which PC2.02 later narrowed to bundles, saved jobs, relay and R2; one batch after `0.2.4`'s release commit with one Gate 2 and one natural CI; the ledger in [Budget](#budget) |
| PC2 | PC2.01–PC2.09; PL.156 (2), (3) | PC2.01's four openings and PC2.02's execution opening landed; PC2.04 and PC2.06: PC2's push after PC's batch was on `main`, and its release is `0.2.5`'s under PL.156 (2); PC2.05's lanes and one batch; PC2.07–PC2.09 as landed, with PC2.09's losses in the release notes; S5 unopened and deferred (PL.156 (3)); the ledger in [Budget](#budget) |

## Acceptance

| Id | Result | Evidence |
| --- | --- | --- |
| PC | The four compile surfaces read a `schema_version = 4` root's package tree, and a `package:` target imports every kind from a direct dependency | Gate 2 `p90-pc`: the corpus's registered moves of RG-PC-1 to RG-PC-4 and none unregistered; PC7's witnesses of the M1, M3 and M4 laws |
| J1 fmt | `fmt --project` formats the root package's own modules, read from the bytes the package front half verified; a pinned dependency's module is never rewritten | S1 `c825fd68b`; RG-PC2-1's 42 cells |
| J2 relation columns | Every `explain --project` writes `pietto.project-relation-columns.v1`, schema 4 roots included; schemas 1 and 3 and unloadable configurations report as errors in it (PC2.09) | S2 `6ed63a988`, PC2.09 `a43070e24`; RG-PC2-3 to RG-PC2-6 |
| J3 LSP | `pietto lsp` checks a schema 4 root as `check --project` does, unsaved content applied to the root package's modules only | S3 `9bb70c100`; RG-PC2-2's 4 cells |
| J4 collect and unnest | Package modules check and emit `collect` and `unnest` as a schema 2 project does | S4 `b4b86f0e3` |
| J5 plan checks | Not run: S5 stayed unopened and is deferred past `0.2.5` (PL.156 (3)) | The roadmap's row on `verify_project_sql_plan` |
| J6 execution | `compile_query` and `execute()` run a schema 4 root's queries on the direct routes; bundles, saved jobs, relay and R2 refuse with a named detail | PC2.02 `a1037f4f4`; its route test runs where a workspace opens (`83b3ee07a`) |
| `0.2.5` | The release installs on the four platforms | `rust-release.yml`'s `48737711127` built each platform's wheel twice, byte for byte equal, and installed it; the released Linux x86-64 wheel is byte-identical to the wheel that `p90-rel025d` built; the read-back from PyPI passed (PL.157) |

Regression: each Gate 2 with a result ran the whole suite on CPython
3.13.13 and, but for `p90-rel025d`, compared the native install with
`0.2.3`'s stored outcomes; every push ran its 45 jobs, and the release
path its Windows and release-wheel runs.

## The register

At Phase90's close the register held 16 rows, which pass 1,804 cells of
the pack. PC added RG-PC-1 to RG-PC-4 and moved four `pietto lsp` explain
sessions from RG-0002 to RG-PC-4; PC2 moved RG-PC-3's 42
`schema_version = 4` cells to RG-PC2-1 and RG-PC-4's four to RG-PC2-2,
retired RG-PC-4 and added RG-PC2-1 to RG-PC2-6. The register now holds 25
rows, which pass 3,135 cells. The lead approved RG-PC-1 to RG-PC-4 after
PC's landing review rounds 1 and 2, before round 3, which reviewed them, and
RG-PC2-1 to RG-PC2-6 after PC2's rounds 1 and 2, revising RG-PC-1 and
RG-PC-3 with PC2's batch.

| Row | Class | Cells | What moves |
| --- | --- | ---: | --- |
| RG-PC-1 | R-OPEN | 92 | `check --project` admits a schema 4 root (PC4) |
| RG-PC-2 | R-OPEN | 38 | The shared schema refusal names the commands that read schema 4 (PC4, PC6) |
| RG-PC-3 | R-REPAIR | 61, then 19 | `fmt --project`'s hint on a package root; S1 moved its schema 4 cells to RG-PC2-1 |
| RG-PC-4 | R-OPEN | 4, then none | Four `pietto lsp` explain sessions (PC4); S3 moved them to RG-PC2-2, and the row is retired |
| RG-PC2-1 | R-OPEN | 42 | `fmt --project` formats a schema 4 root (S1) |
| RG-PC2-2 | R-OPEN | 4 | `pietto lsp` checks a schema 4 root (S3) |
| RG-PC2-3 | R-OPEN | 143 | `explain --project` writes the relation columns of a schema 4 root (PC2.09) |
| RG-PC2-4 | R-OPEN | 908 | `explain --project` on a schema 1 project fails with one `config_schema` error (PC2.09) |
| RG-PC2-5 | R-OPEN | 44 | `explain --project` on a schema 3 root reports `check --project`'s errors (PC2.09) |
| RG-PC2-6 | R-OPEN | 45 | `explain --project` reports a configuration that does not load in the relation-column view (PC2.09) |

## Corpus comparisons

Each Gate 2 with a result but `p90-rel025d` compared the native install
with `0.2.3`'s outcomes on CPython 3.13.13; none found an unregistered
cell.

| Gate 2 | Compile corpus | LSP records and tests | Execution and servers |
| --- | --- | --- | --- |
| `p90-pc` | 73,061 cells: 72,282 identical, 582 masked (RG-0001's 580, RG-0002's 2), 197 registered (RG-PC-1 92, RG-PC-2 38, RG-PC-3 61, RG-L2DEBTS-1 6) | 1,099: 3 identical, 1,092 masked, 4 registered (RG-PC-4); 131: 11 identical, 120 masked | 942 execution cells, 940 identical and 2 registered (RD-R-W9-51, RG-PL109-7); the qualified cell; the server sets, each owner set's oracle from the cache; the probes cell; each exit 0 |
| `fix025` | As `p90-pc`'s | As `p90-pc`'s | As `p90-pc`'s |
| `p90-pc2b` | 73,061 cells: 71,142 identical, 582 masked, 1,337 registered (RG-PC-1 92, RG-PC-2 38, RG-PC-3 19, RG-PC2-1 42, RG-PC2-3 143, RG-PC2-4 908, RG-PC2-5 44, RG-PC2-6 45, RG-L2DEBTS-1 6) | 1,099: 3 identical, 1,092 masked, 4 registered (RG-PC2-2); 131 as `p90-pc`'s | As `p90-pc`'s, from the refilled cache, with no container replaced |
| `p90-rel025c`, the release's | As `p90-pc2b`'s | As `p90-pc2b`'s | As `p90-pc2b`'s |
| `p90-rel025d`, the child's | Not run: its native closure was unchanged | — | — |

## CI wall and the 20-minute line

| Head | Run | Jobs | Wall (minutes) | Against the line |
| --- | --- | ---: | ---: | --- |
| PC `c5abc6105` | `48603662206` | 45 | 35.32 | Over: a push that changes `rust/` (PL.148 (3)) |
| Fixes `640804f29` | `48682103800` | 45 | 36.03 | Over: a push that changes `rust/` |
| PC2 `26b04e0c9` | `48711546142` | 45 | 37.77 | Over; red (one test on hosted storage) |
| Release `4e7828fd4` | `48726256103` | 45 | 16.03 | Under, with its one-line change to `rust/` |
| Child `b16e2234c` | `48737690324` | 45 | 30.80 | Over, with a change to one test file only; the cause was not read |

The wall is the first job's start to the last job's end. The release
path's dispatched runs took 4.97 and 4.95 minutes (`windows.yml`) and
53.95 and 55.33 minutes (`rust-release.yml`). Phase90's audit gave SW-19,
a push that changes `rust/` staying over the line on topology 7, to the
owner with its numbers at PC's batch, the next such push; PC's 35.32
minutes is that number. The lead put SW-19 back to the owner on
2026-12-10 at about 23:30Z with the walls measured since L5 (cold caches
54–68 minutes, pushes that change `rust/` 35–38, docs or tests only
16–31); on 2026-12-11 the owner chose a CI speed lane whose target is
20–25 minutes for a push that changes `rust/` (PL.158 (1)).

## CI health

No PL.07 reading was taken on these heads, so their CI health is
NOT_OBSERVED.

## Acquisition consolidation

- **Inventory.** From Phase90's closure `ae375a58`, 344 test owners and
  93 helpers, to `b16e2234c`: one owner added,
  `tests/test_project_package_compilation.py`, and 19 changed, 345 in
  all; two helpers added, `tests/_pietto_project_package.py` and
  `tests/_pietto_project_package_compilation.py`, and four changed, 95 in
  all. PC's and PC2's other witnesses are Rust tests in their crates.
- **Review.** A lane of PC's repair round ran PC's phase-end acquisition
  review on 2026-12-07, over the 17 test and helper files that PC added
  or changed and their 210 new nodes, and kept each acquisition with its
  reason. PC2's route put PC2's review at its batch audit, S7, and no
  record shows one for PC2's tests; it is a debt (below).

### Ten-slowest profile

Phase90's debts gave the profile of the ten slowest nodes (R-L5-12) to
the lead at the next phase's Gate 0, PC2's. No record shows it run then,
in any Gate 2 above, or since; it is still owed
([Handoff](#handoff)).

### Gate 2 durations

Every Gate 2 ran on the integration host with `gate2.sh` and CPython
3.13.13; from `p90-pc2` on, with the speed lane's launcher (PL.156 (1)),
installed at about 01:00Z on 2026-12-11.

| Gate 2 | Tree | Start and end | Minutes | Result | Suite |
| --- | --- | --- | ---: | --- | ---: |
| `p90-pc` | `45bc8e0d` | 15:40:26Z to 17:23:28Z, 2026-12-10 | 103 | PASS | 12,915 / 203 |
| `fix025`, not PC's or PC2's | `714362ce` | 22:51:55Z to 00:29:39Z | 98 | PASS | 12,917 / 203 |
| `p90-pc2` | `68dbe504` | 02:01:44Z to 02:53:50Z, 2026-12-11 | 52 | FAIL (one server set: a Docker port that never accepted a connection) | 12,944 / 205 |
| `p90-pc2b` | `68dbe504` | 03:21:31Z to 04:12:41Z | 51 | PASS | 12,944 / 205 |
| `p90-rel025` | `9a89c8b9` | 04:54:05Z, stopped before 05:10:05Z | — | Stopped by the lead before a verdict | — |
| `p90-rel025b` | `0284edce` | 05:10:05Z to 05:17:39Z | 8 | Stopped by the lead before a verdict | — |
| `p90-rel025c` | `c7b08e06` | 05:19:11Z to 06:10:19Z | 51 | PASS | 12,944 / 205 |
| `p90-rel025d` | `0d871178` | 07:23:27Z to 07:35:59Z | 13 | PASS; native closure unchanged, so no native checks, corpus, execution, qualified, probes or server cells | 12,944 / 205 |

The counts are passed / skipped.

## Review cost

Before its landing review, PC's batch audit ran two rounds: 13 defects
in the first, on 2026-12-06 (five medium, eight low), and 12 in the
second, on 2026-12-07 (two medium, ten low), each repaired before the
next; its records count 39 agents for the first round and keep no other
agent, token or tool-call count. PC's landing review ran four rounds, by
the verifiers' ratings: 19 confirmed in the first (four medium, eleven
low, four nit), 15 in the second (three medium, seven low, five nit), 5
in the third (one medium, one low, three nit) and one nit in the fourth,
which was clean; its records count 20 agents, 2,847,602 tokens and 999
tool calls for the four rounds. PC2's batch review ran two rounds: 22
confirmed in the first (one high, two medium, nine low, ten nit) and 12
in the second (seven low, five nit), and by the batch-audit rule no
third. The release batch's audit ran two: 10 confirmed in the first (one
high, three low, six nit) and 4 in the second (two low, two nit). The
records of PC2's and the release's rounds keep no agent, token or
tool-call counts. PL.115's measured review cost is thus that of PC's
landing review alone. The lead had not reported it to the owner; it
reports this audit's figures with the audit, on 2026-12-12.

## Budget

PC's ledger is `C40/F240/D4,000/S6` under PL.15 (PC.02); PC2's is
`C38/F230/D3,800/S6` under PL.15 (PC2.03), inside which the lead moved D
between PC2's lanes. D counts one per shell command (D76.17), from the
lanes' records; C, F and S are as the lead booked them.

| Ledger | Ceiling | C | F | D | S |
| --- | --- | ---: | ---: | ---: | ---: |
| PC | `C40/F240/D4,000/S6` | 9, the design and Gate 1 workflows of 2026-12-05 | none booked | 3,761 by 36 lanes, 94% | none booked |
| PC2 | `C38/F230/D3,800/S6` | none booked | none booked | 2,396 by 21 lanes before this audit's, 63% | none booked |

PC's lanes used more than 80% of its D ceiling, D3,200, so PL.15 raised
that figure by half, to D6,000, of which the lanes used 63%. The lead
did not report the raise when it happened; it reports it with this
audit, on 2026-12-12. C beyond PC's C9, F and S were not booked, so no
figure but PC's D is shown to have reached 80% or a ceiling. The lead's
own commands for the landings, the Gate 2 runs and the release are
booked on neither ledger. Stage 2's lanes (PL.114, PL.119) had recorded
D92,970 of its D300,000 at 23:52Z on 2026-12-11. Every failed run stays
counted. Phase90's debt of P90's C, F and D actuals and PL.153 (7)'s
revised figure for L5 and the release fell due at the next phase's
Gate 0, PC2's, and was not paid then or since; it is carried below.

## Lessons

The [engineering lessons](../references/engineering-lessons.md#package-compilation-pc-and-pc2)
keep these:

- **PC-1 — Write a byte-compared test's inputs as bytes.**
- **PC-2 — Check a test's storage class before it opens a workspace.**
- **PC-3 — A file that applies a class joins its qualified list in the
  same commit.**
- **PC-4 — A readiness wait ends in a stated failure, never a
  fall-through.**
- **PC-5 — Keep the lead's worktrees and agents out of the sandbox while
  a Gate 2 runs.**
- **PC-6 — Check every release condition by script, not by memory.**

## Debts and untaken items

Phase84's Gate 0, on 2026-12-12, came before this audit landed and took
none of the five lead debts below that fell due at a Gate 0, apart from
starting to book C, F and S per lane; the lead gives those five
Phase84's midpoint.

| Item | Owner | Latest point |
| --- | --- | --- |
| Bundles, saved results, saved jobs, relay and R2 on a package-root project, which need package identity in compiled records | the owner | the next breaking release's Gate 1 |
| Emitting a dependency's tables and queries; a command that computes or shows pins, or shows the package graph; a package-qualified module path in output | the owner | the next breaking release's Gate 1 |
| Evaluating `[capability_environment]`: the capability-portability report that PC2.09 retired, with the refusals only its evaluation made | the owner | the Gate 1 of the phase that restores it |
| `schema_version = 3` package roots, refused by every command (RG-PC-2, RG-PC-3, RG-PC2-5) | the owner | the next breaking release's Gate 1 |
| Diamonds and version solving | Phase85 | Phase85's Gate 1 |
| Remote packages | Phase84 | Phase84's Gate 1 |
| Persistent cache keys over packages | tentative Phase91 | Phase91's Gate 1 |
| S5: the `verify_project_sql_plan` runs that one `compile_query` call repeats, 38 on PostgreSQL and 70 on MySQL as the Python build measured them, unmeasured on the port | a release after `0.2.5` (PL.156 (3)) | that release's Gate 1 |
| The ten slowest nodes' profile (R-L5-12), owed since Phase90 | the lead | Phase84's midpoint (lead) |
| The phase-end acquisition review of PC2's tests | the lead | Phase84's midpoint (lead) |
| Rust code with no production caller: the items that Phase90's audit named, all still present; the verified-root family and the extension catalog context that PC2's dead-code lane kept; and the closure past `pietto-package` and `pietto-capability`, `pietto-observe`'s three pure-boundary modules and `pietto-semantic`'s two built-in extension catalogs | the lead | Phase84's midpoint (lead) |
| PL.115's review cost for PC's batch-audit rounds, but the first round's 39 agents, and for PC2's and the release's rounds, not measured | the lead | Phase84's first landing (lead) |
| C, F and S of both ledgers, booked for neither but PC's C9 | the lead | Phase84's midpoint (lead) |
| P90's C, F and D actuals, booked for no landing, and PL.153 (7)'s revised figure for L5 and the release, owed since Phase90 | the lead | Phase84's midpoint (lead) |
| PL.153 (3)'s two local rebuilds of the Linux x86-64 wheel, which `0.2.4`'s and `0.2.5`'s publications skipped (PC-6) | the lead | closed: run on 2026-12-12, each byte-equal to CI's wheel, and accepted by the owner as the correction (PL.157) |

## Handoff

- **(a) Package deferrals.** The first seven rows above keep the owners
  and latest points of the roadmap's
  [table](../roadmap.md#package-compilation-pc) and, for the schema 3
  row, which the table does not list, of PC2's Gate 1. Where those name
  `0.3.0` or `0.4.0`, they mean the next breaking release, which has no
  version until the owner names one (PL.158 (3)).
- **(b) The pre-stable surface list,** on paper, the lead's (PC2.01);
  it authorizes nothing, and each line waits for its owner's Gate 1.

  | Surface | Keep, reshape or retire | Owner | Latest point |
  | --- | --- | --- | --- |
  | CLI JSON v1, diagnostics, project JSON v2, the configuration, the semantic metadata artifact v1, the golden fixtures, the compatibility policy and the support matrix | keep | the owner | the first stable release's Gate 1 |
  | The relation column view v1, which every `explain --project` now writes | keep | the owner | the first stable release's Gate 1 |
  | The language, apart from Nullability v2 for its type contracts | keep | the owner | the first stable release's Gate 1 |
  | Nullability v2 for the language's type contracts | reshape (PL.69, PL.117) | the owner | the next breaking release's Gate 1 |
  | The compile-time optimizer's default and the declared-key field's default | reshape (PL.143 (6)) | the owner | the next breaking release's Gate 1 |
  | Projects and packages: schema 1, 2 and 4 manifests, `package:` targets and the optional root pin | keep | the owner | the first stable release's Gate 1 |
  | Schema 3 package roots, refused | retire or open | the owner | the next breaking release's Gate 1 |
  | The Python compile API; execution and its routes | keep; package identity in compiled records reshapes bundles, saved jobs, relay and R2 | the owner | the next breaking release's Gate 1 |
  | The alpha surfaces: `pietto lsp`'s editor features and partial analysis, the `duckdb_arrow` and `sqlite_file` routes, saved results, relay, jobs and R2 | keep alpha under their change clauses | the owner | the first stable release's Gate 1 |
  | The SQLite emission of SQLite project mode and the DuckDB emission of the DuckDB Arrow route, which their pages freeze beside those alpha routes | keep | the owner | the first stable release's Gate 1 |
  | LSP diagnostics v1 and `pietto lsp` apart from its alpha features; `pietto.interop` | keep | the owner | the first stable release's Gate 1 |
  | The vocabulary export | keep alpha | the extension | its next version's Gate 1 |
  | The package explain document `pietto.project-explain.v1` and the package graph, digest display and capability-portability report it carried | retired by PC2.09; a later phase may restore the report | the owner | that phase's Gate 1 |

- **(c) S5 and the profile.** S5 stays out of `0.2.5` (PL.156 (3)): the
  roadmap's row gives it to a release after `0.2.5`, at its Gate 1, with
  its measurement first and reuse only inside one public call. The
  ten-slowest profile is still owed and goes to Phase84's midpoint (lead).
- **(d) Lessons.** PC-1 to PC-6 above, in the engineering lessons.
- **Phase84** is open: its Gate 1 has the owner's answers (PL.158), its
  common part, local fetch by pin, is under way, and its network slice
  and a Cube and dbt export line wait for the owner's answers on the
  lead's addendum and export plan.
- **The lead** gets the register's R-OPEN and R-REPAIR rows of PC and
  PC2, the debts above that name the lead, and the dead code that PC2's
  lane listed.
