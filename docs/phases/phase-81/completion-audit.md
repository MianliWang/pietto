# Phase81 completion audit

Phase81 is the pre-freeze assurance and limited platform work of its
[route](route.md), under PL.50, adopted again on r17's route (PL.58,
PL.66). This audit is P16, the last Phase81 commit of batch 81-B, after
81-A. It checks the acceptance items 81-A1 to 81-A10 against the position
records, records the final qualification, the phase-end acquisition
review, the ten-node profile's NOT_RUN and the Gate 2 durations, gives
the cause of P04's CPython 3.14.5 `STORE_BUSY`, and ends with the handoff
to Phase82.
It publishes nothing: live `main` and its natural exact-head CI remain the
lifecycle authority. A run-dependent fact is stated once, in the record of
the run that completes it (MC-5, MC-7); this audit cites those records.

## Baseline and batches

| Step | Fact |
| --- | --- |
| Gate 0 | The route's [Gate 0](route.md#gate-0): bound first on `300f0a93`, then on `900e8915`, and last on the head 81-A was rebased onto, each with its green natural CI. |
| Gate 1 | PL.50, adopted again on r17's route (PL.58 (1), PL.66); the owner's later rows are the route's [Gate 1 record](route.md#gate-1-record). |
| Midpoint | Accepted by the owner on 2026-11-21 (PL.87): Phase81 continued by the rebuild plan ([Midpoint](route.md#midpoint)). |
| 81-A | 16 commits on `d2298193`, ending at `588d909321ee5c495af4eedecff38f8a645b5df7` (tree `bdc446a43f38f13d38139ff32f3d19ada7d7a52e`); Gate 2 `post022-p81a-seal` on that tree: 37,156 passed, 293 skipped; pushed at 13:52:46Z on 2026-11-28 under PL.52; natural exact-head CI `46151800984`, push/main attempt 1, failure, 22 of 30 jobs passed: the three Windows jobs failed in the installed package smoke, which compared the MySQL JSON golden's POSIX path with the path that the CLI spells as Windows does, and CPython 3.14.10's three runtime shards failed 14 cases where argparse asked a closed stdout whether it is a terminal and one where `json` parsed a message of 100,000 nested arrays that the LSP test expected to be refused as unparsable; two aggregate jobs failed for want of their artifacts. The run is kept and was not rerun. |
| 81-A's repair | Its repair child, three commits on `588d9093`, one per root: the Windows smoke compares paths as Windows spells them, argparse's help and errors stay plain on CPython 3.14, and `pietto lsp` refuses a message nested past 1,000 levels on every Python (fragment `81-r01-lsp-nesting-bound.md`), ending at `3b604f68029712d8c19ebe5a49caf72c6ceca94c` (tree `ea1ae2d66faea0e141cc79e8c090021a45c68b8b`); Gate 2 `post022-p81-cirepair` on that tree: 37,159 passed, 326 skipped; pushed at about 16:32Z under PL.52; natural exact-head CI `46165658483`, push/main, success, 30 of 30 jobs. |
| Batch B | No Phase81 position: the dependency batch (PL.107), the MySQL catch-up audit's three remaining records (PL.97), O1 (PL.108) and the records of the Rust stage (PL.109), four commits on `3b604f68` ending at `a5f58c66`, whose natural CI `46180291647` failed only in `Qualified 3.13`, where the runner's root filesystem is mounted `nobarrier` and the storage profile refuses it, and their repair child `90333319`, which gives that job an ext4 filesystem of its own and whose natural CI `46192781915` passed all 31 jobs. It moved the driver gate to Psycopg 3.3.9 before rows 1b and 9 ran. |
| Extension | P06's one push of the extension repository, `3487d9a1` on `680e4a72` on 2026-11-28, whose natural CI `46095112598` completed with success, as the [P06 record](route.md#p06-record) records it. |
| 81-B | On `90333319`: the nesting bounds of the emission contract readers and of six kinds of the saved-job store's rows on every Python (fragment `81-r11-json-nesting-bounds.md`), the records of batch B's natural CI, the Windows output fragment's CPython 3.14 job, `AGENTS.md`'s CPython 3.14 line and this audit, which a records commit follows in the same push; the Gate 2 of the batch's final tree and its natural CI are recorded outside this commit, as every batch's own are. |

## Positions

Every position closed or moved out with its reason, as the route's P16
row requires. Each record holds its inputs, commands and evidence.

| Position | Delivered | Record |
| --- | --- | --- |
| P01 | Gate 0, CI health, the 30 fields, the lessons that bind, the ledger mapping, S00's measurements rebound, P17's target | [P01](route.md#p01-record) |
| P02 | The Nullability v2 review (v2 goes to `0.3.0`, PL.69); row 20's refusal of forged aggregate arguments, published in `0.2.2` as an existing-defect repair (PL.70); L113; row 19's part, which moved to JF's J3 by the lead's ruling of 2026-11-28 (below) | [P02](route.md#p02-record) |
| P03 | The diagnostic review within the existing codes: two documentation items, five changes each with a test, the editor message catalog; one item left open (below) | [P03](route.md#p03-record) |
| P04 | CPython 3.14 in CI (30 jobs), the differential harness's third interpreter, the classifier, badge and verified profile; extras, the SQLite build, `save` and R2 measured only | [P04](route.md#p04-record) |
| P05 | The Windows directory writer and the CLI and compiler claim on Windows x86-64, execution not claimed, no extras | [P05](route.md#p05-record) |
| P06 | The extension repository's Windows job on an installed wheel, D11 A's fixes and PL.44 (c) | [P06](route.md#p06-record) |
| P07 | The bounded seeded generator and its independent oracles | [P07](route.md#p07-record) |
| P08 | The shrinker, the metamorphic relations, the in-process engine oracles, the two-database differential, the compile-time benchmark and the ten-node profile tool, in 81-A | [P08](route.md#p08-record) |
| P09–P11 | H3 (1), (3) and (4) of PL.48, each with its two-database verification and, in P11's record, their combinations (78-11) | [P09](route.md#p09-record), [P10](route.md#p10-record), [P11](route.md#p11-record) |
| P12, P13 | `pietto lsp` survives internal errors and drops stale diagnostics; the overlap diagnostic of a root nested through a link | [P12](route.md#p12-record), [P13](route.md#p13-record) |
| P14 | The release tools in `scripts/`, run in CI only as dry run and self-tests | [P14](route.md#p14-record) |
| P15 | `verify_project_sql_plan` once per plan in `emit-sql --project` and `compile_sql`; the `compile_query` residual moved to `0.3.0` (below) | [P15](route.md#p15-record) |
| P16 | This audit | [P16](route.md#p16-record) |
| P17 | `import pietto.execution` from about 0.49 s to about 0.009 s on the host's measure, T1–T3 PASS | [P17](route.md#p17-record) |

**Rework and its causes.** The positions were written in parallel on
`6fa66291` from 2026-11-17 and stopped at the midpoint; the old disk's
loss took the first records and P06's extension candidate with them. The
chain was then rebuilt in three trials and rebased onto `0.2.2`'s release
commit, onto SQLite B2's second tier and, at the seal, onto
`d2298193`: the route's rebase reserve, sized for two rebases, did not
cover them ([Budget](route.md#budget)). The P08 review found eight
roots of eleven mediums before P08 was assembled. 81-A's review rounds
found mainly new text that the public CLI did not bear out, such as a
stage and code a JOIN ORDER BY sentence named and a count cell's field
written as a plain `Float`; each repair round probed the CLI first and
rewrote the text to its output (seven review and seven repair rounds,
the fourth repair a claims sweep, then the seal's final check and one
seal fix whose scoped check was clean). Lesson 81-2 below takes this.
81-A's natural CI then failed on three roots that no run before the
push had reached: the Windows package smoke, which P05 added to the
Windows jobs and which had not run before, and on CPython 3.14
argparse's terminal check of a closed stdout and the LSP server's
reading of 100,000 nested arrays. Natural CI pins CPython 3.14.10. The
integration host's Gate 2 runs the suite on CPython 3.13.13 and only its
differential child cells on 3.14.5, so `tests/test_cli_output.py` and
`tests/test_cli_lsp.py` ran on 3.13.13 alone, and uv's 3.14.5 fails the
same 15 cases, the LSP one with a 64 MB stack. These three roots
therefore surfaced first in natural CI, and 81-A's repair child fixed
each root with its test (the batch rows above).

## Questions that changed a decision

Each answer below changed what the route had decided, but one that a
later ruling withdrew; the record cited holds it, and the lead's records,
outside Git, hold the dialogs.

| Question | Position | Answer | What changed |
| --- | --- | --- | --- |
| Nullability v2, at stop point 4: does narrowing after `x is not None` enter Phase81? | P02 | PL.69, the owner, 2026-11-17 | v2 changes a public type contract and goes to `0.3.0`; Phase81 opens no Nullability position, and the midpoint no longer carries the question ([P02 record](route.md#p02-record)) |
| Row 20, at stop point 4: is a forged bundle whose aggregate argument `compile_query` refuses refused at load? | P02 | PL.70 (1), the owner, 2026-11-17 | The replay refuses it with PIE-R1004 and its existing details, as an existing-defect repair outside P02, in place of r17's "P02 implements row 20's refusal" |
| A forgery read through a `let` still loaded after that repair's review | P02 | PL.70 (2), the owner, 2026-11-18 | The repair waited until that gap was fixed too and shipped as one item, `e15846fb`, in `0.2.2` |
| CPython 3.14 and the differential harness, at stop point 2 | P04 | The owner, 2026-11-18 ([P04 record](route.md#p04-record)) | 3.14 is a full member of the differential harness, the change to the integration host's Gate 2 topology is accepted, and the lead added about `C10/F8/D150` to P04 under PL.15 |
| D6's MySQL sentence and the reading of (d) (a) | P03 | D81.01, the owner, 2026-11-18 | The sentence stands as P03 landed it, and P03's narrower reading of (d) (a) revises PL.50 Q7 (d) (a) and PL.44 (d) ([P03 record](route.md#p03-record)) |
| Windows stdout, the batch writer's residual risk and the Linux column | P05 | D81.02, the owner, 2026-11-18 | The lines the CLI itself writes to stdout end with LF on Windows too, the residual risk stays as the [P05 record](route.md#p05-record) states it, and the capability page's Linux column says `supported` in its Python compile API and `pietto lsp` rows |
| `min` and `max` of a `Date` or `Timestamp` `let` in single files | P10 | D81.03, the owner, 2026-11-18 | Single files accept them, as projects do, where they reported PIE-S2315, which widens PL.48 (3) ([P10 record](route.md#p10-record)) |
| Two readings of a `let` that renames a grouped field, wider than PL.48 (4)'s example | P11 | D81.04, the owner, 2026-11-18 | Both are kept ([P11 record](route.md#p11-record)) |
| Four of row 20's negative cases were forms that P09 admits | P09 | The lead ([P09 record](route.md#p09-record)) | They became positive cases |
| Phase81's reconstruction after the disk loss, and the midpoint report | P04, P06, P08 | PL.87, the owner, 2026-11-21 | P08's code adopted after an independent review, with its specification page's assurance material kept in its route record; core `0.2.2` added to the extension's matrix and Windows job; CPython 3.14.5 installed on the integration host; the report accepted, and Phase81 continued by the rebuild plan |
| JF's J3 not closed when 81-B seals, where the route has P16 wait for J3 through P02 | P16 | The lead, 2026-11-28 (R-W9-4) | J3 had not closed when 81-B sealed, so P16 closes first and P02's row 19 part moves to JF's J3 (open items); Phase81's closure does not wait for JF |
| A native Windows editor acceptance, with no native Windows runner on the integration host | P16 | The lead, 2026-11-28 (R-W9-5), withdrawn the same day (R-W9-7) | Nothing: R-W9-5 moved it to the editor work package's next Gate 1, and R-W9-7 withdrew that, since the [P06 record](route.md#p06-record) shows that it landed, the extension's `windows-latest` job in its natural CI `46095112598` passing `node --test`, 55 of 56 with one skipped, and `test:host`'s 30 steps, the two-roots step among them, against PyPI's `0.2.2` wheel; the roadmap's [Phase81 scope](../../roadmap.md#phase81-scope) says that P06 landed it, and the capability page's `pietto lsp` row names that job |

## Acceptance

Each item is checked as the route's [Acceptance](route.md#acceptance)
states it: true (what a user observes), present (the material it needs)
and connected (the path that runs end to end). "81-A's Gate 2" and "81-A's
CI" are the runs of the batch row above.

| Id | True | Present | Connected |
| --- | --- | --- | --- |
| 81-A1 | A forged compiled bundle whose aggregate argument `compile_query` refuses is refused at load with PIE-R1004 and its existing details; P15's reuse and P17's deferred imports change no outcome | Row 20's decision and its negative cases (`tests/test_execution_compiled_families.py`); L113's disposition; P15's tests that a changed input never hits and that count checks per case; P17's T3 | Public compile, `export_bundle`, `load_bundle`, refusal; P09 widens the replay's restated law with a compiled case; 81-A's Gate 2 and CI |
| 81-A2 | Codes, their order, PIE-B1004 by (d) (a) and the five editor messages mean what the documents say, the LSP contract's three overlap messages as P16 aligns them (below); `round` of an unknown name keeps its extra PIE-S2104 (open items) | P03's table of entry, case, cause, change and test; the catalog in the [diagnostics reference](../../spec/diagnostics.md) | Each item measured at `check`, `check --project` or `emit-sql --project` before its change; no P03 item is a run-time message; `pietto lsp` publishes `check`'s diagnostics and no PIE-B code (D75.09; read from the code, as no test asserts it); the catalog's owners `tests/test_cli_lsp.py` and `tests/test_project_check_partial.py` |
| 81-A3 | Core and CI install and run on CPython 3.14, with 3.12 and 3.13 unchanged | P04's lock reading for the 17 pins, classifier, badge and the 30-job matrix | 81-A's CI with its 3.14 jobs, whose CPython 3.14.10 failed 15 cases outside the Gate 2's 3.14.5 child cells, and its repair child's CI, which passed them; 81-A's Gate 2 with the 3.14.5 child cells; the 3.14 extras, SQLite build, `save` and R2 stated as measured, never inferred; P04's 3.14.5 `STORE_BUSY` has its cause (below) |
| 81-A4 | The CLI, `pietto.compiler` and directory output work on Windows x86-64; execution is not claimed and the extras stay out | P05's writer with its failure, cleanup and path negatives, the claim matrix and the Windows package smoke | The three Windows jobs of 81-A's CI, which a Linux Gate 2 does not stand in for and where the PL.95 rows and crossed cells that P05 lets run on Windows first met the real writer; the jobs' installed package smoke failed on its own comparison of the golden's path, and they passed in the repair child's CI; directory output needs CPython 3.12.4 or later |
| 81-A5 | The extension's call chain works with core `0.2.x` and on Windows | The extension's CI matrix and Windows job of the push in the batch row above, `.gitattributes`, `node --test` on `windows-latest`, the next version's documentation and test items and the preview without `None:1:1` | The extension's natural CI on its one push, as the P06 record records it |
| 81-A6 | Bounded errors are found and reduced reproducibly | P07's registered seeds and bounds; P08's shrinker, metamorphic relations, engine oracles and differential with its registered campaign | Generate, `compile_sql` and `compile_query`, compare, reduce, with no new dependency and no network in the default tests; the campaign of record on 2026-11-28 over all 1,000 seeds, `COMPLETE` with no disagreement and both cleanups `success`, on PostgreSQL 18.6 and MySQL 8.4.12 ([P08 record](route.md#p08-record)) |
| 81-A7 | H3 (1), (3) and (4) each deliver PL.48's meaning and no more | P09–P11's laws, their public differences and the 78-11 combinations in P11's record, each with a test | Each from `check` and `emit-sql` to both databases: the runs on PostgreSQL 18.6 and MySQL 8.4.12 that the [P09](route.md#p09-record), [P10](route.md#p10-record) and [P11](route.md#p11-record) records give |
| 81-A8 | `pietto lsp` stays up after an internal error while storing or publishing, leaves no stale diagnostic after a failed analysis, and reports the overlap of a root nested through a link | P12's and P13's negative cases and the [LSP diagnostics contract](../../spec/lsp-diagnostics-v1.md) | A bad request, its response and the next request; several roots, canonicalization and the published diagnostic, in `tests/test_cli_lsp.py` |
| 81-A9 | The release tools are maintained in the repository and self-test offline with no external write | `scripts/publish_release.py` and `scripts/release_prep.py`, their self-tests and failure-path tests, `--execute` refused under `CI` or `GITHUB_ACTIONS` before a token is read | CI runs only the dry run and self-tests; 81-A's CI |
| 81-A10 | No unknown fact is frozen as a promise; each result can be checked again | The Nullability report (P02), P15's paired measure, P17's target and measurement, the CI health of 81-A's CI, NOT_OBSERVED, since no PL.07 reading of `46151800984` or `46165658483` was made before this audit (open items), the acquisition review, the ten-node profile's rule (NOT_RUN) and the Gate 2 durations below, this audit and its lessons | The fresh baseline of each position, each batch's one Gate 2, the capability page as the public matrix, the handoff below |

**Regression.** 81-A's Gate 2 and its repair child's Gate 2 and CI cover
the qualified scope that `0.2.1` and `0.2.2` publish, SQLite B2's second
tier on `main` and the existing refusal codes and error types. Before the
seal's rebase onto `d2298193`, the cross-slice reruns passed T2's four
SQLite owners qualified on CPython 3.13.13 and 3.12.13, 678 cases on
each, and E4B's owners with P49's per-guard witnesses and P09–P11's
owners, 10,753 cases with 12 skips; after it the seal ran P04's, P05's
and P09's owners, P11's DuckDB emission owner and P08's engine owner
again. The lead's records of the seal hold them.

**Not changed by Phase81.** No grammar, PIE code or detail, CLI JSON v1 or
project JSON v2 shape, compiled record or `VERSIONS` changed (stop point
5 never fired), and no dependency was added.

## Documents aligned

Of the external audit of `0.2.2`, the lead gave rows 1b, 9, 11, 1h and 6b
to P16.

- **Row 11.** Since `0.1.10`, project PostgreSQL SQL has refused a
  `count()` window with no partition or order key, and with no frame, a
  ROWS frame or a RANGE frame without an offset, with PIE-B1004
  `window_result_anchor_missing`, while a single file emits it, unframed
  as `COUNT(*) OVER ()`. With no order key a RANGE offset is refused
  first, with PIE-B1003 `offset_range_requires_exactly_one_order_key`, and
  a GROUPS frame is PIE-S2104 at `check`. D78.15 (2) names the refusal and
  `0.1.10`'s release notes state it, but neither the language reference
  nor the capability page did. The
  [language reference](../../language.md#windows) and the project
  PostgreSQL cell of the [capability page](../../capabilities.md) now
  state it, and `tests/test_sql_windows.py` asserts each frame's detail
  beside `count(id)`. Project MySQL refuses each such window, as every
  aggregate window outside its eleven paired forms, with PIE-B1003.
- **Rows 1b and 9** belong to the final qualification below.
- **Rows 1h and 6b** (optional, low value) move to Phase82's support
  matrix work: a documented `save_recoverable`, `inspect_job` and
  `recover` example is worth writing only as an executed block over the
  joint acceptance's retained-source fixture, and a `postgres_rows` UUID
  and Collect example with `to_pandas` and `to_polars` needs the row-4
  cases' extras and re-trigger inputs extended first.

The [LSP diagnostics contract](../../spec/lsp-diagnostics-v1.md#diagnostics)
wrote `two` in its three overlap messages and put all three lists in
code-point order, an item that P03 left to P12 or P13 and neither took; it
now gives the count, `two` or digits, and the roots in their
`projectRoots` order, as `src/pietto/_lsp.py` writes them and the
diagnostics reference's catalog already says. The post-Phase68 interlude
record counted seven memoized checks; it now counts P15's eighth. The
roadmap's row of `compile_query`'s residual checks names `0.3.0` as its
owner.

In 81-B the records of batch B's natural CI cite run `46192781915` in
PL.107 and in the status page's Dependency maintenance row, the Windows
output fragment names natural CI's Windows CPython 3.14.10 job, where 3.14
is tested but not claimed, and `AGENTS.md` names CPython 3.14 in natural
CI's final coverage, the line that the [P04 record](route.md#p04-record)
left to the lead.

## Final qualification

- **81-A.** Its Gate 2 and CI and its repair child's, in the batch rows
  above.
- **R2 on P16's final wheel (row 1b).** The public journey runner's
  `recoverable` flow and the joint acceptance `run --target all` once on
  P16's final candidate wheel, after the psycopg and NumPy batch moved the
  driver gate to psycopg 3.3.9, with the S18 wheelhouse derived again under
  PL.10 (b), each under PL.14's slot locks, on 2026-11-29 on the
  integration host. The wheel, `pietto-0.2.2-py3-none-any.whl` (SHA-256
  `70151a9d…`), is the one this commit's tree builds; it was installed
  with the three route extras into a prefix of uv's CPython 3.13.13 from
  the wheelhouse, whose eight artifacts, Psycopg 3.3.9 among them, matched
  `uv.lock`'s sizes and hashes, so nothing was downloaded. Each run held
  one slot lock of each engine and owned one PostgreSQL 18.6 and one
  MySQL 8.4.12 container of the pinned images, nothing pulled, which it
  removed with their networks (cleanups `success`). The joint acceptance
  ran from 23:04:31Z to 23:43:18Z over all 24 shapes on the three routes,
  and its checker gave `ACCEPTED` with nothing pending, also when run
  again on its own. The journey runner ran from 23:44:01Z to 23:48:25Z:
  each route's ordinary journey met its checks, and each route's R2 cycle
  gave a `FAILED` prefix, the four trust refusals in order, a `COMPLETED`
  recovery with two closings, R1 `SAVED_SCOPE_EXHAUSTED` and 9 rows
  exported and published. Its checker rejected the report
  (`R2_postgres_rows`, status `FAILED`), since it expects 12 rows: it
  counts the four rows of the target-conformance fixture, while the R2
  query reads the relation that `setup_target` installs, whose three rows
  all pass `id > 0`, so its CROSS JOIN gives 3 × 3 = 9 rows on each
  route. The failure is the runner's stale count, not the product's; it
  is kept as run (open items). A first try of each reached no route and
  is kept too: the joint acceptance's harness ran on a CPython without the
  drivers that its container setup connects with, and the runner ran
  under `-I`, which leaves its own directory off the path. A run on an
  81-A head does not count.
- **Compile-time baseline (row 9).** Valid, on 2026-11-29 from 23:00:12Z
  to 23:00:43Z on the integration host (32 CPUs, CPython 3.13.13,
  `PYTHONHASHSEED=0`, `nice -n 19`): P08's `compile` over the `pietto`
  package of the wheel above, which equals this tree's `src/pietto` file
  for file (`--product-root`), one warmup and five timed passes over the
  registered corpus, seeds 0 to 39 of both profiles (corpus SHA-256
  `d3f51a41…`, workload SHA-256 `8b13703d…`), 120 compilations a pass,
  each `VERIFIED` with the same output in every pass. The median pass
  took 5.034 s (4.973 s to 5.108 s), and the one-minute load was 0.70 at
  the start and 2.48 at the end, under 4 at the end of every pass. P08's
  harness voids a report whose pass ends at a one-minute load of 4 or
  more; a missing baseline is NOT_RUN with the load, not a result, and
  neither 81-A nor 81-B makes the benchmark a fixed environment.
- **81-B.** The Gate 2 of its batch's final tree and its natural CI.

## Acquisition consolidation

The review covers the tests and helpers that the other positions add or
change against 81-A's base, 13 files added and 78 changed under `tests/`,
with the direct consumers of the shared helpers they change, under the
[phase-end acquisition
consolidation](../../development.md#phase-end-acquisition-consolidation).

- **New owners and helpers (P07, P08).** The generator's helper holds the
  registered corpus, seeds 0 to 39 of both profiles, which every owner
  reads; the oracle restates the documents without `pietto`. P07's owner
  (`tests/test_harness_generated_forms.py`, 83 nodes, 31.5 s summed at four
  workers on 2026-11-27) and the metamorphic owner (83 nodes, 157.7 s) each
  compile the same original cases with `compile_sql` and `compile_query`;
  the two files are separate `loadfile` units, so no session fixture could
  share the work, and each owner's assertion reads its own fresh output.
  Kept as a low-value repetition (about 30 s summed); owner the metamorphic
  owner, revisited at the next whole-tree pass.
- **Changed shared helpers.** They change 14. Twelve only admit CPython
  3.14 (P04): the differential families' `SUPPORTED_INTERPRETERS`,
  `COMBINED_RELOCATED_CELLS` and request manifest, the extension-catalog
  witness, and the version checks of the interop and Arrow compatibility
  cells; their 26 direct consumers, tests, scripts and the CI workflow,
  acquire as before but for the 3.14 cells below.
  `tests/_pietto_ci_coverage.py` loses two names that none of its
  consumers read, and `tests/_pietto_sql_emission.py` gains P09's refusal
  case `count_sign_reads_let`, which only the two readers of its E4B
  refusals, `tests/test_sql_rows.py` and
  `tests/test_execution_compiled_bundle.py`, compile.
- **CPython 3.14 in the differential harness (P04).** Its input is every
  other supported interpreter on `PATH`, now 3.14 too; its purpose the
  interpreter-portability witness of the historical differential families,
  each request in its exact cell of interpreter, seed and mode; its
  freshness a child interpreter per cell, kept, since the interpreter is
  the identity the witness checks. The registry grows from 98 logical
  requests in 16 cells to 135 in 23, so a 3.13 Gate 2 also runs 3.14's
  seven cells as children, natural CI's 3.12 and 3.13 runtime and
  collection jobs run 16 managed shared-acquisition cells in place of 9,
  from the hosted image's `python3.14`, and the extension-catalog witness
  starts one more child. Its resource affinity: a runner of a Gate 2 part
  needs a CPython 3.14 on `PATH`, as row 2 of the [validation runner
  acceptance](../../spec/validation-runner-acceptance-v1.md) states. Its
  cost: NOT_OBSERVED, since it is read from the managed observations of
  81-A's natural CI health, which no PL.07 reading had read before this
  audit (open items), and no Gate 2 log of the integration host separates
  a cell's seconds. Owner: the acquisition owner,
  `tests/_pietto_differential_process_acquisition.py`.
- **Other exceptional acquisition.** P08's campaign owns two containers
  per run through `tests/_pietto_target_conformance_resources.py`'s
  `Resources`, never in a default test; the profile starts one fresh
  process per node. P14's release tool tests build throwaway Git
  repositories for the dry-run witnesses, a fresh-process and
  fresh-identity witness, kept. The cases that P05, P12 and P13 add start
  no process.
- **Structural improvement.** P08's
  `tests/_pietto_project_verification_bodies.py` takes the verifier bodies
  out of `tests/test_project_verification_scope.py`, so the profile tool
  imports no test module; P04's differential families read the
  acquisition's `COMBINED_RELOCATED_CELLS` and its request manifest in
  place of copies, and two copies that nothing read were deleted.
- **Loadfile cost estimates.** The MC audit's four owners
  (`tests/test_sql_grouped.py`, `tests/test_execution_compiled_bundle.py`,
  `tests/test_sql_rows.py` and `tests/test_sql_project_scalar_expressions.py`),
  P07's owner and P08's metamorphic owner have no `[[file_costs]]`
  estimate. One four-worker session of the four on 81-A's head, on
  2026-11-28 from 04:58Z to 05:04Z at a one-minute load of 8 to 10 (not
  quiet), with each file's tests spread over the workers rather than
  handed out whole as `--dist=loadfile` does, summed pytest's setup, call
  and teardown durations to 619.6 s, 303.8 s, 204.7 s and 128.2 s; 81-A's
  own four-worker runs of 2026-11-27, spread the same way, give the
  metamorphic owner 157.7 s and P07's owner 31.5 s. These are sums, not
  measured `loadfile` units. `tests/test_sql_grouped.py` would be the
  second costliest unit after `tests/test_harness_plan_portability.py`
  (730 s), and without an estimate it is handed out after every estimated
  file. An estimate changes only the order of `loadfile` units, never
  which tests run, so the rows wait for `ci/workloads.toml`'s single
  writer, who may measure them as units or take them from 81-A's CI
  health instead.
- **After 81-A.** 81-A's repair child adds cases to four owners
  (`tests/test_release_packaging_smoke.py`, `tests/test_cli_output.py`,
  `tests/test_sql_compile_api.py` and `tests/test_cli_lsp.py`), and 81-B's
  nesting bounds to three (`tests/test_cli_project_emit_sql.py`,
  `tests/test_jobs_store.py` and `tests/test_jobs_recovery.py`) and P16's
  keyless `count()` window cases to `tests/test_sql_windows.py`; each case
  acquires as its neighbours in its existing owner do, the LSP one inside
  the existing protocol test over one server process and the others in
  process, and no helper, owner or process is added.
- **Result.** No significant compatible repetition to consolidate; one
  structural improvement (above); no wall-time gain claimed.

### Ten-slowest profile

NOT_RUN: its nodes come from the health of the final natural CI, here
`46165658483` of 81-A's repair child, which no PL.07 reading had read
before this audit (open items). The rule takes the ten slowest in-process
nodes of that health and runs each alone under cProfile
on a quiet host through `tests/_pietto_harness_performance.py profile
--nodes-file NODES`, which reports verifier runs per top-level call, the
product functions called most often and the top self time; a
child-dominated node is recorded as such, and the result states the
host's load. The review is advisory and selects no test.

### Gate 2 durations

Both ran on the integration host with `gate2-p81.sh`, CPython 3.13.13
and its 3.14.5 child cells, and passed with every cell's exit code 0.

| Gate 2 | Tree | Start and end (2026-11-28) | `validate.py` | Its tests | Package smoke | The other cells |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| `post022-p81a-seal` (81-A) | `bdc446a4` | 13:37:21Z to 13:51:25Z | 682.3 s | 637.2 s, 20 workers | 98 s | 62 s |
| `post022-p81-cirepair` (its repair child) | `ea1ae2d6` | 16:16:16Z to 16:30:45Z | 692.3 s | 645.3 s, 20 workers | 106 s | 70 s |

The other cells are the six interop cells, the SQLite Arrow cell, the
DuckDB extra and the generated engines. 81-B's own Gate 2 is recorded
outside this commit.

## `STORE_BUSY` on CPython 3.14.5

P04's whole-repository run on CPython 3.14.5 with 8 workers failed once in
`tests/test_jobs_delivery_histories.py::test_two_processes_submitting_one_key_insert_it_once[duplicate]`
with the second writer's `STORE_BUSY` ([P04 record](route.md#p04-record)).
The cause is the test's hand-off, not the product or the interpreter. The
first writer holds the sink's write transaction until the parent writes a
`go` file, 0.5 s after the second writer prints that it is submitting; the
second writer's `BEGIN IMMEDIATE` waits for the lock for its five seconds
of `busy_seconds`, as the sink's contract states, and then the product
reports `STORE_BUSY`. So the test fails whenever the hand-off from the
second writer's line to the first writer's commit (the parent's sleep and
wake-up, the `go` file, the first writer's 10 ms poll and its WAL commit)
ends more than five seconds after the second writer reaches its
`BEGIN IMMEDIATE`, which a stall of the shared host can cause. Measured
on the integration host on 2026-11-28 with a scratch driver that runs the
test's own children with timestamps, on CPython 3.14.5 and 3.13.13 with
the same SQLite 3.53.1 build and compile options:

- in 164 runs of the hand-off, 82 on each interpreter, idle and with
  bytecode written as an `xdist` run leaves it, and on CPython 3.13.13
  also beside a four-worker run of the jobs owners, the second writer
  waited at most 0.53 s and every run gave `DUPLICATE`; a fresh child
  spends about 1.3 to 1.5 s before its `BEGIN IMMEDIATE` importing the
  compiler for its first `check_effect`, and with written bytecode about
  0.5 s, so the wait the test's comment names often does not happen at
  all;
- with the first writer held 7 s after `go`, the second writer waited
  5.006 to 5.009 s and failed with `STORE_BUSY` on both interpreters, three
  of three each; held 3 s, it waited about 2.1 to 2.2 s and passed.

P04's run logs went with the old disk, so the stall that met the margin
that night is not named. The product is not changed. A test-only repair,
a longer `busy_seconds` for the second writer (the sink admits up to 30 s)
and a barrier after its first `check_effect`, is the lead's to schedule
(open items).

## Open items and deferrals

| Item | Owner | Latest point |
| --- | --- | --- |
| `compile_query`'s 38 plan checks on PostgreSQL and 70 on MySQL in one call: its emission and the document's serialization in `pietto.execution` run outside any call scope ([P15 record](route.md#p15-record)) | `0.3.0`, the Rust rewrite; a scope there is a product change outside P16 | `0.3.0` |
| `round` of an unknown name, as `round(nosuch, 2)`, `round(bad, 2)` or `round(sum(nosuch), 2)`, still reports a bare PIE-S2104 beside PIE-S2102 ([P03 record](route.md#p03-record)) | the lead, a check that tells a missing name from a field of unknown type, within the existing codes | Phase82's freeze |
| The `STORE_BUSY` test's hand-off (above) | the lead, a test-only repair | Phase82's freeze |
| `[[file_costs]]` rows of the owners above | `ci/workloads.toml`'s single writer | its next reviewed change |
| The public journey runner's R2 count (above): `_cross_extent` in `tests/_pietto_execution_recovery_cases.py` and the checker's 12 in `tests/_pietto_execution_public_journey_check.py` count the target-conformance fixture's four rows, not the three of the R2 relation that the runner's query has read since `8dcc610c` | the lead, a test-only repair and a new run of the runner | `0.2.3`'s release commit |
| Rows 1h and 6b of the external audit | Phase82's support matrix work | Phase82's freeze |
| P02's row 19 part: the freeze ledger row, PL.61, PL.62 and J1 agree, and it closes with JF's J3 ([P02 record](route.md#p02-record)) | JF's J3, by the lead's ruling of 2026-11-28 (above) | Phase82's Gate 1 |
| The CI health of 81-A's CI, P04's cell cost and the ten-slowest profile, each from a PL.07 reading of the health of `46165658483` (above) | the lead | Phase82's Gate 1 |
| The saved-job store's other readers of stored rows, in `project_job_publication`, `project_job_capture`, `project_job_sink` and `project_job_collection`, still leave a row's nesting depth to `json`, whose limit is the interpreter's | the lead, each through the store's bounded reader with its own test | Phase82's freeze |
| P10-L4, MySQL `date_trunc` precision | the MySQL date and time owner, with a native run | its next Gate 1 |
| P02's known low: an `operation` record's `operator` string of other than two characters gives PIE-R1999, not PIE-R1008 | kept as a known low; the load fails closed | the compiled records' next change |
| macOS | not claimed | — |

## Lessons

The [engineering lessons](../../references/engineering-lessons.md#phase81)
keep these, with the evidence above:

- **81-1 — Time a cross-process hand-off by its own timeline.**
- **81-2 — Write a record's sentence from the public output it states.**
- **81-3 — Say which release carries a new claim.**
- **81-4 — Document a refusal where the form is documented.**

## Budget

Phase81's ledger P81 is `C206/F618/D11,950/S14` (PL.58 (3)), counted from
zero since 2026-11-17 (PL.63) and raised under PL.15. P16's mapping is
`C4/F10/D300`. Use: at the ledger's latest status row before this audit
was sealed, on 2026-11-30 at 00:05Z, P81 had used
`C162/F≈3,149.5/D≈27,963.5/S5` against
`C206/F4,690/D40,330/S14`, after PL.15 raised F and D, F being a lower
bound; of it, P16's preparation, its review rounds and their skeptics are
`C10/F40/D≈1,347/S0`, past its mapping. The later lanes of 81-B, its
final qualification among them, are booked in the lead's records outside
Git. Every failed run stays counted.

## Failed histories kept

P04's failed 3.14.5 run, whose cause is given above; trials 1 to 3 of the
rebuild and their review rounds; the P08 review's findings; 81-A's review
and repair rounds; 81-A's natural CI `46151800984`, which its repair
child answered; row 1b's public journey run, which the runner's stale
count rejected, and the first tries of row 1b's two runs. Each stays on
the ledger and in the lead's records outside Git; none is rerun into a
pass.

## Handoff

- **Phase82 Gate 1 cutoffs** (B1 A″): T2, SQLite B2's second tier, is on
  `main`; E4B is in `0.2.2` (PL.85 (2)); JF's J2 and J3 are owed, and
  P02's row 19 part moved to J3 (open items) (PL.58 (4), PL.61); 81-A is
  on `main` at `588d9093`, with its repair child `3b604f68`. 81-B may
  overlap Phase82's Gate 1; a Gate 1 that cannot read this audit records
  it as NOT_APPLICABLE under PL.01.
- **Freeze inputs.** The CPython matrix: 3.12, 3.13 and 3.14 on Linux
  x86-64 in natural CI and the verified profile, with 3.14's extras,
  SQLite build, `save` and R2 measured only; natural CI pins CPython
  3.14.10, while the integration host's Gate 2 runs the suite on 3.13.13
  and only its differential child cells on 3.14.5, so a 3.14 difference in
  any other test shows first in natural CI, as 81-A's two 3.14 roots did.
  The Windows claim: the CLI and `pietto.compiler` on Windows x86-64 on
  CPython 3.12 and 3.13, directory output from CPython 3.12.4, execution
  not claimed and no extras; natural CI also runs the Windows tests on
  3.14, tested but not claimed. The diagnostic catalog of P03. Row 20's
  refusal under PIE-R1004, in `0.2.2`. The Nullability decision: v1
  frozen, v2 to `0.3.0` (PL.69). The import-time result of P17, PASS on
  the integration host, other interpreters and platforms observed only.
- **Acquisition.** Shared readers: P04's families read the acquisition's
  cells and request manifest. Migrated: P08's verifier bodies, from
  `tests/test_project_verification_scope.py` into
  `tests/_pietto_project_verification_bodies.py`. Fresh, each kept: P04's
  CPython 3.14 cells, P08's campaign containers and profile processes, and
  P14's throwaway Git repositories. Debt: the `[[file_costs]]` rows and
  the repetition of P07's owner and the metamorphic owner, each with its
  owner above.
- **`0.2.3`.** Released after P16 closes and before the Phase82 freeze
  (PL.94, PL.98 (3)); the lead asks the owner at this closure, and REL
  keeps its ledger.
- **`STORE_BUSY`.** Its cause is given before Phase82's freeze, as r18
  asks; if it recurs on a release head, its repair is a test-only one with
  its cause known.
- **After 81-A.** The owner's O1 (c), a hosted job on uv-managed CPython
  3.13.13 with the qualified classes and one PostgreSQL 18.6 R2 shape,
  landed in batch B (PL.108), and its repair child gave the job an ext4
  filesystem of its own; MC2's re-registration and re-measure of D19 with
  its fix are ahead.
- **The Rust stage.** Phase90 is the Rust stage of PL.109: the owner's
  R1 to R4 of 2026-11-28, a full rewrite (R1), the core ported first after
  the freeze (R2), one switch after parity that releases `0.3.0` (R3) and
  a spike off `main` (R4), and the owner's answers to the first batch of
  the lead's plan r19 ([Phase90 scope](../../roadmap.md#phase90-scope)).
  Row 9's compile-time baseline above is its Python performance
  reference, with its tree, wheel, interpreter, corpus and load.
