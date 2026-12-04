# Phase82 completion audit

Phase82 froze the public contracts of `0.2.x` under its [route](route.md),
ruling on every row of the [freeze ledger](../../roadmap.md#phase82-freeze-ledger).
This audit is P10, the last commit of the freeze batch γ. It checks the
acceptance items 82-A1 to 82-A6 against the position records, holds the
freeze record, closes the ledger, records the acquisition review, the
ten-slowest profile's NOT_RUN and the Gate 2 durations, and ends with the
handoff to Phase83. γ reaches `main` only once the owner has said "冻结"
(translated: "freeze") for its sealed tree (PL.99 (5), PL.120 (12)). It
publishes nothing: live `main` and its natural exact-head CI remain the
lifecycle authority.

## Baseline and batches

| Step | Fact |
| --- | --- |
| Gate 0 | `5233358b` (tree `ba5b7e28`), C2a's head, with its natural CI `46996419168` green ([Gate 0](route.md#gate-0)) |
| Gate 1 | The owner's answers that the [Gate 1 record](route.md#gate-1-record) cites, and PL.126 |
| α | The route's record, the header rule's removal (α1), `fmt`'s normalization (α2) and P10-L4's repair, on `main` at `10d55d6c`, whose Gate 2 on tree `5867efa8` passed 37,373 tests with 326 skips; P01 ran on that head ([P01 record](route.md#p01-record)) |
| Midpoint | The owner's answers of 2026-12-03 (PL.130) and the lead's rulings (PL.131) ([Midpoint record](route.md#midpoint-record)) |
| C2b, PFX and β | One batch (PL.129, PL.132) with MT2's repairs of a single file's MySQL `Date` `nullif` and `year` (PL.133) and CX-04's repair (PL.134), on `main` at `87ec5f80`, whose Gate 2 on tree `1f47e19e` passed 37,797 tests with 328 skips ([PFX record](route.md#pfx-record), [MT2 record](route.md#mt2-record)) |
| γ | The review's repairs, P09 and P10, ten commits on that head; their Gate 2, which runs the package check and the consumer sample, is stated by its tree and counts in the last commit's message, outside the tree it validates, and Phase83's Gate 0 records it with the freeze's commit and tree |

## Positions

| Position | Delivered | Record |
| --- | --- | --- |
| P00 | Gate 0 and the Gate 1 record | [Gate 0](route.md#gate-0) |
| P01 | The inventory refreshed on `10d55d6c`, row 32 registered, R11 on that head | [P01 record](route.md#p01-record) |
| P02 | The [compatibility policy](../../spec/compatibility-policy-v1.md), the API contracts, the bundle and job refusal (R6) and the reference (R12) | fragments `82-p02-*` |
| P03 | α1, and in β the refusal checks of rows 10, 12, 14 and 24 | [P03 refusal checks](route.md#p03-refusal-checks) |
| P04 | α2: `fmt` normalizes the gaps inside a line and the head comment paragraph | the α batch |
| P05 | The diagnostics and run-time error contract, the locked and unlocked orders (M2), R3, the LSP protocol's freeze and the editor's alpha clauses, the editor messages' catalog, row 21's tool contract (R5), `round` of an unknown name | fragment `82-p05-diagnostic-and-lsp-contracts` |
| P06 | Interop, the nested format, exact numeric and Nullability v1 in the matrix | fragment `82-p06-*` |
| P07 | The [support matrix](../../spec/support-matrix-v1.md); rows 1h and 6b not taken (below) | fragment `82-p07-support-matrix` |
| P08 | The audit of rows 16, 19, 20 and 22 | [P08 record](route.md#p08-record) |
| P09 | The release notes archived, the release tools synced, the upgrade differences, the external review's 37 findings and their dispositions | [P09 record](route.md#p09-record) |
| P10 | This audit: the consumer sample, the freeze record, the ledger closed, `AGENTS.md`'s three changes, R1, R4, R9 and R11, the acquisition review, the lessons and the handoff | below |
| PFX | P10-L4 with α, and the midpoint's six defect batches | [PFX record](route.md#pfx-record) |
| MT2 | PL.133's two defect batches, a single file's MySQL `Date` `nullif` and `year`, and the MySQL order and comparison of enum values stated as known limitations | [MT2 record](route.md#mt2-record) |

Rework and its causes: the midpoint added six PFX defect batches, the
owner's `FIX_BEFORE_FREEZE` for M1-1 to M1-4 against the lead's
recommendation of a known limitation and for C2b's two remainders as
recommended (PL.130 (1)–(5)); the owner's answers of PL.133 added MT2's
two defect batches; the external review added the repairs above and one
more owner decision (PL.134), and a fix round rebuilt the batch's chain
around its code repairs; γ's build was interrupted once and rebuilt from
its verified commits.

## Questions that changed a decision

- M1-1 to M1-4: the owner chose to fix each before the freeze, against
  the lead's recommendation (PL.130 (1)–(4)); C2b's two remainders were
  fixed before the freeze as recommended (PL.130 (5)).
- U4: the owner kept the parse stage's file order locked and left
  semantic analysis's order across files unpromised (PL.131 (g),
  PL.132 (1)).
- MT2: the owner chose to fix a single file's MySQL `Date` `nullif` and
  `year` before the freeze, as recommended (PL.133 (1), (2)).
- CX-04: the owner chose to repair `Float` key equality before the freeze;
  CX-18 and CX-21: the owner chose to list a security repair at the top of
  its notes and to keep the existing abbreviations usable (PL.134).

## Acceptance

Each result merges the route's three layers: the Result column states
what a user observes and the material present, and the Evidence column
names the connected path that runs end to end.

| Id | Result | Evidence |
| --- | --- | --- |
| 82-A1 | Every ledger row is ruled (below) and none is `PENDING_OWNER_DECISION`, `EVIDENCE_MISSING` or unclassified `PENDING`; each refused form of an `EXPLICITLY_UNSUPPORTED` row names, in the matrix, its code or detail and the page that documents it, and has a connected refusal test or rests on what the table below states | [P03 refusal checks](route.md#p03-refusal-checks) for rows 10, 12, 14 and 24; the table below for rows 7, 9, 11, 25, 26 and 28; the [support matrix's refusals](../../spec/support-matrix-v1.md#refusals); the ledger |
| 82-A2 | The current owner tests that the route's 82-A2 names cover the public names and signatures, CLI options and exit codes, JSON members, diagnostic codes, SQL goldens, the documentation blocks' `fmt` check and the result Arrow schemas; the consumer sample runs from the installed wheel in the package check, asserts public behaviour and pins no version | `tests/_pietto_release_consumer.py`, run by `scripts/package_smoke.py` in the core cell and each extra cell, and checked by `tests/test_release_installation.py`; `tests/test_cli_entrypoint.py` for the abbreviations of `0.2.3`; the comparison with `0.2.2` is Phase83's |
| 82-A3 | Each matrix cell names its receipt or says "not verified"; a CI skip or candidate code qualifies nothing | the [support matrix](../../spec/support-matrix-v1.md#receipts) |
| 82-A4 | A bundle from other code is refused with PIE-R1005 and a saved job with PIE-R1009 by every call but `inspect_job`, never misread, with no migration, provided every process that imported Pietto restarts after the installed code changes | the policy's [bundles and saved jobs](../../spec/compatibility-policy-v1.md#bundles-and-saved-jobs); fragment `82-p02-api-contracts`; the README's status |
| 82-A5 | The notes before the freeze are archived with their anchors, links valid, the release tools on the archived layout, the review's 37 findings each disposed of | [P09 record](route.md#p09-record) |
| 82-A6 | One freeze baseline: the freeze record below, γ's sealed tree, its batch audit and Gate 2, the owner's "冻结", the push and its natural CI | below; the identity is recorded by Phase83's Gate 0 |

Regression is the route's list, bound to the current owner tests that
each batch's Gate 2 runs.

82-A1's connected refusal tests for the `EXPLICITLY_UNSUPPORTED` rows that
the P03 refusal checks did not take; tests are under `tests/`:

| Row | Refused forms | Connected test |
| --- | --- | --- |
| 7 | A field nested beyond the level that `pietto.interop` admits, in each of its six functions | the `deeper` cases of `_pietto_results_interop.py` (CX-37), run in each interop cell at its extra's pin, whose report `test_results_interop.py::test_the_report_checker_refuses_every_incomplete_or_changed_report` checks |
| 9 | MySQL nesting; grouping extensions; automatic fan-out repair; a public aggregate state | `test_sql_nested_relations.py::test_mysql_refuses_the_collect_that_a_list_operation_reads` (`collect_not_admitted_on_target`) and `::test_compile_query_refuses_an_unnest_program_with_the_command_document[mysql]` (`unnest_not_admitted_on_target`); `test_parser_diagnostics.py::test_syntax_errors_name_the_problem_once_per_declaration[group_by_extensions]` (PIE-P1000 for ROLLUP, CUBE and GROUPING SETS); `test_semantic_join_fanout.py::test_an_aggregate_that_may_read_repeated_rows_is_refused_at_its_call` (PIE-S2381); `test_semantic_aggregate_expression_argument_semantics.py::test_nested_aggregate_and_composition_boundaries_remain_unchanged` (PIE-S2311) |
| 11 | PostgreSQL extension functions; user-written table functions; the `postgres_adbc` nested route; the SPI; database-native array and JSON columns | `test_cli_lsp.py::test_the_completion_oracle_is_what_check_accepts` (`similarity` and `cosine_distance` PIE-S2103 at `check`); row 10's PIE-S2373 and PIE-S2352 tests; `test_execution_nested_relations_admission.py::test_public_execute_admits_a_collection_only_on_postgres_rows` (`COLLECTION_ROUTE`); the SPI has no spelling, so nothing accepts it; an array or JSON column rests on the emission contract's closed set of storage kinds, whose refusal of another kind no PostgreSQL or MySQL owner test names, only `test_sql_duckdb_emission.py` for DuckDB's kinds |
| 25 | SQLite: B2's deferred forms and what `check` refuses on every target (D78.15 (1)) | `test_sql_sqlite_project_emission.py::test_statement_refusals_at_their_first_site`, `::test_window_refusals_at_their_first_site` and `::test_arithmetic_outside_the_tier_is_rule_9`; `test_semantic_grouped_aggregate_interaction.py::test_grouped_projection_boundaries_remain_rejected` (PIE-S2327) and `test_semantic_aggregate_expression_argument_semantics.py::test_unsupported_aggregate_expression_arguments_use_s2315` (PIE-S2315) |
| 26 | DuckDB: T2's audited refusals | `test_sql_duckdb_emission.py::test_unsupported_shapes_are_blocked_in_rule_order` and `::test_unadmitted_arithmetic_is_blocked` |
| 28 | MySQL: MC.10's forms | `test_sql_grouped.py::test_a_refused_g3_neighbour_with_an_int_extreme_keeps_main_refusal` (`sum(Int)`); `test_sql_rows.py::test_mysql_e4b_neighbours_keep_their_refusal` (E4's other positions, a `Float` operation in a JOIN `on` among them, PL.68); `test_execution_compiled_bundle.py::test_each_mysql_e4b_p7_law_refuses_alone` (a `*` beside a header parameter, PL.76) |

## Freeze record

- **Contract pages** (G6, PL.120 (6)), from the freeze release `0.2.3`:
  [CLI JSON v1](../../spec/cli-json-v1.md),
  [diagnostics](../../spec/diagnostics.md),
  [project JSON v2](../../spec/project-cli-json-v2.md),
  [semantic metadata artifact v1](../../spec/semantic-metadata-artifact-v1.md),
  [configuration](../../spec/pietto-config-v1.md),
  [golden fixtures](../../spec/golden-fixture-policy-v1.md), the
  [relation column view](../../spec/project-relation-columns-v1.md), the
  [Python compile API](../../spec/python-compile-api-v1.md),
  [editor support](../../editor-lsp.md),
  [`pietto.interop`](../../interop.md), the
  [DuckDB Arrow route](../../spec/duckdb-arrow-route-v1.md),
  [SQLite project mode](../../spec/sqlite-project-v1.md),
  [execution](../../execution.md),
  [LSP diagnostics v1](../../spec/lsp-diagnostics-v1.md),
  [LSP editor facts v1](../../spec/lsp-editor-facts-v1.md),
  [the language](../../language.md),
  [projects and packages](../../project-package.md), the
  [compatibility policy](../../spec/compatibility-policy-v1.md) and the
  [support matrix](../../spec/support-matrix-v1.md). Every other page is a
  historical record, but for the sections that the policy's
  [Scope](../../spec/compatibility-policy-v1.md#scope) names and the
  sentences that the ledger names. `AGENTS.md` lists them.
- **The matrix**: the [support matrix](../../spec/support-matrix-v1.md),
  with its receipts.
- **Alpha clauses** (M3): of `pietto.execution`'s 54 names, 21 frozen,
  `DuckDBArrowInput` and `SQLiteFileInput` alpha with their routes, and the
  31 names of saved results, relay, jobs and R2 alpha (M3-1, M3-4); the
  editor's features and partial analysis with its messages (M3-2); the
  `duckdb_arrow` and `sqlite_file` routes, whose emission is frozen
  (M3-3). The policy's
  [alpha surfaces](../../spec/compatibility-policy-v1.md#alpha-surfaces)
  point to each clause.
- **Refusals**: the matrix's [refusals](../../spec/support-matrix-v1.md#refusals),
  with the `check`, refused and BLOCKED cells of the capability page as
  they stand at `0.2.3`.
- **The extension's compatibility identity**: the Pietto extension for
  VS Code `0.4.0`, which requires Pietto `0.1.10` or later, on its `main`
  at `3487d9a1`; its sync after the header rule's removal is the lead's one
  push (PL.101 (4) (b)), and its check against `0.2.3` comes with that
  sync (the matrix: no release yet).
- **The breaking queue**: `DEFERRED_TO_0_3_0` holds only what the switch
  needs, PL.109 (7)'s retirements of `parser_api`'s AST objects,
  `pietto.generated`, `pietto.indentation`, the `pietto.semantic` and
  `pietto.ir` exports and `emit_postgres_sql` over IR objects, with the
  sync script's tool contract; Nullability v2 and the declared-key
  field's default wait for the next breaking release after `0.3.0`
  (PL.117).
- **Identity**: the commit that carries this audit and its tree, which
  Phase83's Gate 0 records once γ is on `main`; no digest (the plan's A3)
  and no γ′ push (the lead's ruling).

## Ledger

All 32 rows are ruled, the 31 of Gate 0 and row 32, which P01 registered;
the "Ruling" text of rows 3–7, 9, the table-function half of 10, 12, 14,
15, 17, 18 and 22–27 now states the disposition taken.
Row 28, MC.10's MySQL forms, keeps its text (PL.132 (8)): `EXPLICITLY_UNSUPPORTED`
on MySQL with no target. Row 30, the declared-key field, is outside
`0.2.x` (PL.117).

## R1, R4, R9 and R11

- **R1**, the conformance corpus (field 24), and **R9**, the LSP request
  and response records inside it, are the Rust sandbox's database-free
  corpus, registered here by its place and anchor. Its place is the Rust
  sandbox's own repository, off `main` (PL.112): the cells and inputs
  under `baseline/corpus`, with each recapture's results beside them; its
  identity at γ's push is the sandbox commit that holds that recapture,
  which Phase83's Gate 0 records with the freeze's commit and tree. Its
  cells run argv, exit codes, output bytes and written files as the policy's
  [reference](../../spec/compatibility-policy-v1.md#the-reference) states,
  their results are captured from the `0.2.3` wheel at its recapture and
  from γ's tree at γ's push (PL.116 (iii), PL.119 (ii)), and no corpus
  bytes are on `main` (the lead's ruling).
- **R4**: the corpus compares every byte (R3), so it holds the instances
  of the unlocked orders that its cells contain as reference bytes only;
  no order becomes locked, and the
  [order of diagnostics](../../spec/diagnostics.md#order-of-diagnostics)
  is unchanged.
- **R11** on γ's tree, with P01's probe on CPython 3.13.13 (uv), the
  runtime dependency only: every value equals P01's on `10d55d6c`, since γ
  and the batch before it change no parser, JSON or TOML reader's depth.
  Parentheses 97/98, a call 88/89, `not` and a right-nested conditional
  242/243, unary minus 323/324, an addition chain 450/451 in a single file
  and 492/493 in a project, `pietto lsp` 1000/1001, a bundle 32/33, a TOML
  array 493/494 and an inline table 328/329, the emission contract
  128/129 on the three families and the saved-job store's rows 32/33. The
  limits stay r19's question 4.1, the owner's; the lead confirms the values
  after γ's rebase.

## Acquisition consolidation

The review covers the tests and helpers changed from Gate 0's `5233358b`
to γ's tree on the batch's final head, 78 changed and one added under
`tests/`, with the direct consumers of the shared helpers they change,
under the [phase-end acquisition
consolidation](../../development.md#phase-end-acquisition-consolidation).

- **Changed shared helpers.** `tests/_pietto_sql_emission.py` and
  `tests/_pietto_sql_emission_pure_boundary.py` gain PFX's cases of M1-1,
  M1-3 and M1-4; their consumers compile them in process as their other
  cases. The generator draws `is not None` conjuncts in an INNER JOIN `on`
  too (M1-1), so its helper and its differential carry new registered
  digests (PL.132 (5)); the three differential helpers that C2b and M1-2
  touch change a recorded field, digest or expectation;
  `tests/_pietto_results_interop.py` gains a mocked batch for the
  deeper-field refusal (CX-37), read once per cell;
  `tests/_pietto_semantic_join_facts.py` passes the model's type
  expansions to the fan-out reading for CX-04's rule (PL.134), and its
  consumers analyze in process as before. None adds a process, fixture
  or acquisition. Two CI helpers changed with the CI job split on
  `main` (`fb1df674`), outside Phase82's positions.
- **New helper.** `tests/_pietto_release_consumer.py`, the consumer sample
  (R10): its input is the installed wheel of each package-check cell, its
  purpose the public-surface witness of 82-A2, its freshness one child
  interpreter per cell started with `-I`, kept, since the installed wheel
  is the identity it checks; on the checkout it runs in process.
- **Other exceptional acquisition.** The release tools' tests build small
  trees in `tmp_path`; the `STORE_BUSY` test keeps its two processes, now
  with a busy wait of 30 s for the second.
- **Result.** No significant compatible repetition to consolidate; no
  wall-time gain claimed.

### CI health

NOT_OBSERVED: no PL.07 reading of the health of any Phase82 natural CI
was made, as Gate 0 recorded for `46996419168` and `46165658483`
([Gate 0](route.md#gate-0)); their signals are advisory and no proof of
green. Each batch's natural exact-head CI is its record, and γ's comes
after this audit.

### Ten-slowest profile

NOT_RUN: its nodes come from the health of the phase's final natural CI,
γ's, which runs after this audit, and no PL.07 reading of any Phase82 CI
health was made (Gate 0: NOT_OBSERVED). Phase83's Gate 0 runs it on that
health, under the rule that Phase81's audit states.

### Gate 2 durations

The batch before γ ran on the integration host with `gate2.sh`, CPython
3.13.13 and its 3.14.5 child cells, and passed with every cell's exit
code 0.

| Gate 2 | Tree | Start and end (2026-12-04) | `validate.py` | Its tests | Package smoke | The other cells |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| `post022-w61` (C2b, PFX and β) | `1f47e19e` | 13:32:59Z to 13:56:37Z | 1,162.7 s | 1,107.7 s, 20 workers | 150 s | 104 s |

The other cells are the six interop cells, the SQLite Arrow cell, the
DuckDB extra and the generated engines. γ's own Gate 2 is recorded
outside this commit's tree, as the batches above say.

## Untaken items and where they went

| Item | Owner | Latest point |
| --- | --- | --- |
| Rows 1h and 6b of `0.2.2`'s external audit, optional and of low value: a `save_recoverable`, `inspect_job` and `recover` example worth writing only as an executed block over the retained-source R2 fixture (1h), and a `postgres_rows` UUID and Collect example with `to_pandas` and `to_polars`, which needs a live PostgreSQL and the row-4 cases' extras and re-trigger inputs (6b); not taken, since γ runs no database | the execution documentation owner (1h) and the interop owner (6b), at their next Gate 1 | their next Gate 1 |
| PL.133's MySQL ENUM order and comparison limitations | the MySQL emission owner, as the roadmap's [deferred subject](../../roadmap.md#deferred-subjects) names it | a Gate 1 after the Phase82 freeze |
| The ten-slowest profile (above) | Phase83 | its Gate 0 |
| The extension's sync push | the lead (PL.101 (4) (b)) | Phase83's publication, or just after it if its tests need the released core |
| macOS | not claimed | — |

## Lessons

The [engineering lessons](../../references/engineering-lessons.md#phase82)
keep these:

- **82-1 — Bound each universal sentence of a contract by the code.**
- **82-2 — Keep a parallel lane's anchors.**
- **82-3 — Script an edit that a rebase must repeat.**

## Budget

Phase82's ledger P82 is `C79/F765/D17,050/S8` (PL.99 (5)), under PL.15;
PFX lies outside that figure: each of the ten items that the owner
authorized, PFX's seven and MT2's and CX-04's three, added `C5/F50/D1,500`
to the ceiling ([Budget](route.md#budget)), and PL.15 then raised F from
1,265 to 1,897. Use: at the ledger's latest status row before this audit
was sealed, on 2026-12-04 at 14:23Z, P82 had used
`C89/F1,208.5/D≈20,769.27/S1`, those items' stages included, against
`C129/F1,897/D32,050/S8`, F being a lower bound. Later runs are booked in
the lead's records outside Git. Every failed run stays counted.

## Handoff

- **Phase83** compares `0.2.3` first with the freeze baseline, the commit
  and tree of this audit that its Gate 0 records, and second with `0.2.2`,
  using the consumer sample and 82-A2's owner tests; it publishes the
  freeze release `0.2.3` under PL.124 (3) as PL.127 reads it, and its
  notes start in `docs/release-notes.md` after the archive's pointer.
- **The Rust stage** gets R1 and its results from the freeze release, with
  the recaptures at γ's push and at `0.2.3`; every later change of
  behaviour is a registered repair.
- **Phases 84–89** may add what the policy's
  [compatible changes](../../spec/compatibility-policy-v1.md#compatible-changes)
  allow: optional input keys, a parallel new schema version, new names,
  options off by default and openings of documented refusals; anything
  else waits for a breaking release.
