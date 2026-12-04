# Phase82 route — the `0.2.x` public contract freeze

Phase82 owns the Phase 82 row of the
[roadmap](../../roadmap.md#future-roadmap-v6): the freeze of the public
schemas, API, CLI, syntax and support matrix within `0.2.x`, ruling on
each row of the [freeze ledger](../../roadmap.md#phase82-freeze-ledger).
Its Gate 1 is the owner's answers to the questions of the lead's plan for
Phase81–90, r18, and of its Phase82 Gate 1 sheet, all given before this
Gate 0, the owner's answer on the release numbers and the lead's
reading of it, which PL.127 records, and the lead's decisions that
PL.126 records; the [Gate 1 record](#gate-1-record) cites each by its
row and restates none. The plan, the sheet, the designs of the batches,
the candidates' notes and the lead's records are owner-held working
records outside Git; this route binds what they decide for Phase82.

Phase82's batches α1, the header rule's removal (B9), and α2, `fmt`'s
normalization (B8), may be fast-forward pushed under D77.06's conditions,
and its freeze batch γ only once the owner has said "冻结" (translated:
"freeze") (PL.99 (5), PL.120 (12)). P10-L4's repair is authorized item by
item (PL.120 (10)). On the owner's answer of 2026-12-02 (PL.124 (2)) α1,
α2 and P10-L4's repair were built as candidates before this Gate 1; they
are rebased onto the head that carries this record and composed into one
batch for Gate 2, and nothing of them lands on `main` before it. As the
lead reads the owner's answer of PL.127, no release comes before the
freeze release, which is `0.2.3`, and that batch lands before C2b;
Phase83 publishes `0.2.3` under PL.124 (3)'s conditional authorization
as PL.127 reads it. This route authorizes no tag, GitHub release, PyPI
upload or extension Marketplace release.

The Rust stage's Stage 2 opened on `191f0eed` (PL.119 (1)) and runs in its
sandbox, which never writes `main` (PL.112). Each change of behaviour that
Phase82 lands on `main` after `191f0eed` gets a Rust twin that the sandbox
registers as R-REPAIR, and it enters the Rust baseline through the
recaptures at γ's push and at `0.2.3` (PL.116 (iii), PL.119 (ii),
PL.127). Phase82 does not wait for the sandbox.

## Gate 0

Gate 0 binds the newest published head, which carries JF's J2 and J3, so
that Phase82's Gate 1 can open (PL.99 (1), PL.124 (1)): `main` at
`5233358b7a233b124f1c8b1e64a5fab4ebb1ffa6` (tree
`ba5b7e281b347ce03fb0dd53e683010cd56bc176`), the batch C2a of ten commits
on `191f0eed`, the head that closed Phase81. C2a brings JF's J2
(`ad6b2331`) with its two repairs of existing defects (`f2358f5e`,
`29ed2062`), PL.113's root fix, which keys a grouped query by its GROUP BY
items (`cb3eab0d`), two fixes of the live JOIN facts beside it
(`aec4ed83`, `21dd0e49`), the bounded reader of the saved-job store's
other rows (`aee68173`), the R2 journey's count of the relation it reads
(`620b1210`), J3, JF's closure (`9c9c4f21`, PL.118), and the records of
PL.119–PL.125 (`5233358b`). Its Python 3.13 Gate 2 on tree `ba5b7e28`
passed 37,353 tests with 326 skips, and it was pushed at 23:38Z on
2026-12-02 under PL.61 (4), PL.52 and PL.58. At the binding, at 23:44:07Z
on 2026-12-02, `git ls-remote` gave that commit for `refs/heads/main`,
local `main` equalled `origin/main`, the working tree was clean and no Git
operation was in progress. Its natural exact-head CI `46996419168` on
`5233358b` completed with success, so Gate 0 holds.

The lead reads that run's CI health, and the health of `46165658483`
that the [Phase81 audit](../phase-81/completion-audit.md#open-items-and-deferrals)
owes this Gate 1 for 81-A's CI, P04's cell cost and the ten-slowest
profile, under PL.07 with GET requests only when it fills the natural CI
fact, or records them NOT_OBSERVED with the reason if it holds no PL.07
token: NOT_OBSERVED for both `46996419168` and `46165658483`, since no
PL.07 token was held where this record was written. Their signals are
advisory and no proof of green. This closes the Phase81 audit's
deferral of those readings at its latest point (field 28).

Gate 0 consumes the [Phase81 completion
audit](../phase-81/completion-audit.md). Its Gate 1 cutoffs hold: T2 is on
`main`, E4B shipped in `0.2.2`, 81-A and 81-B are on `main`, and J2 and
J3 reached `main` in C2a. Its freeze inputs are the CPython matrix, the
Windows claim, P03's diagnostic catalog, row 20's refusal under PIE-R1004,
the Nullability decision, which PL.117 now reads as v1 frozen and v2 a
breaking item for the next breaking release after `0.3.0`, and P17's
import-time result (fields 3, 20 and 26). Of its open items, C2a closed
the saved-job store's other readers and the R2 journey's count, and J3
closed P02's row 19 part; PFX repairs P10-L4 (PL.120 (10)); the bare
PIE-S2104 of `round` of an unknown name goes to P05, the `STORE_BUSY` test's
hand-off stays the lead's test-only repair before γ, rows 1h and 6b of
the external audit go to P07, and the CI health readings are Gate 0's
(above); P15's per-call scope, P02's known low and the `[[file_costs]]`
rows keep their owners outside Phase82. JF's closure (PL.118) leaves
C2b, the proofs of PL.122 and the widening of `key_matches`, which brings
its class table to the owner and is merged after the α batch and before
the behaviour freeze (PL.116 (i), PL.127); row 19's ruling is the closed
decision that P08 audits.

These [engineering lessons](../../references/engineering-lessons.md) bind
the positions named: 79-3 (P10: run the consumer sample from the
installed wheel with γ's real commands on β first); 80-4 (the order of
the single writers of `docs/language.md` and `docs/spec/diagnostics.md`
is fixed before a dispatch, [Single writers](#single-writers-and-the-other-lines));
78-1 and 80-5 (the [midpoint](#midpoint) is a stop of the workflow
scripts, and its report is written into this route); 81-1 (the
`STORE_BUSY` hand-off is timed by its own timeline); 81-2 (each new claim
of β's pages is written from the public output it states, with its probe
kept beside the record); 81-3 (the matrix and the policy page say which
release carries each claim: from the freeze release `0.2.3`, or no
release yet); 81-4 (each `EXPLICITLY_UNSUPPORTED` is written where its
form is documented and tested by the detail it names); 78-11 (the
composed α batch lists the combinations of its three candidates, and α2
measures again on α1's token stream); and 77-5 (the engine endpoint is
checked and `DOCKER_HOST` set before a PFX dispatch that runs a
database).

## Gate 1 record

The owner answered every question of the Gate 1 sheet before this Gate 0,
so stop point 1 does not hold back any position.

| Id | Rule in this route | Position |
| --- | --- | --- |
| PL.99 (1); PL.124 (1) | Gate 1 waits for J2 on `main`, J3 closed and 81-A on `main`; C2a met the first two, and 81-A is on `main` | Gate 0 |
| PL.99 (2); PL.120 (3) | Each freeze ledger row's disposition as the plan proposed ([Ledger mapping](#ledger-mapping)); P01's classes of the module paths, the 54 names of `pietto.execution` and the schema identifiers, with the four v1 identifiers moved to internal and the identifiers found only in tests, scripts or CI given no class | P01, P02 |
| PL.99 (3) | Alpha surfaces freeze by default; `KEPT_ALPHA` goes only to named surfaces, whose change clauses return to the owner at the midpoint (M3) | P02, P05, P06, [Midpoint](#midpoint) |
| PL.99 (4); PL.109 (7); PL.120 (7) | A limited tool contract names only what the extension's sync script reads, `0.2.x`-only and bound to the implementation; `pietto.cli.main(argv)` a documented entry point; the other modules internal; row 6 freezes with the names along its path, `analyze`, `build_ir` and the attributes the path reads | P02, P05 |
| PL.99 (5) | Ledger P82 `C79/F765/D17,050/S8` under PL.15; α1 and α2 pushed under D77.06; γ only on "冻结" | [Budget](#budget), [Batches](#batches-and-pushes) |
| PL.99 (6), (7); PL.120 (6) | A compatibility policy page and a support matrix page join the public contracts; `AGENTS.md` names four dialects; the classifier stays `2 - Pre-Alpha`; the freeze record lists the contract pages, and every other page is a historical record but for the sentences the ledger names | P02, P07, P10 |
| PL.100; PL.120 (8) | What `0.2.x` may change after the freeze; the CLI's structure, exit codes and `--version` form freeze while its help texts may change | P02, P05 |
| PL.101 (1), (2), (5), (6); PL.120 (4), (5) | Bundles and jobs bound to the exact installed code; one set of accepted releases for each family, added after requalification; an extra's pin may move after requalification; the `Float` law documented as the `Int` law is; the declared-key field as PL.109 and PL.117 revise it | P01, P02, P06, P07 |
| PL.101 (3) | `fmt` normalizes the gaps inside a line and the head comment paragraph before its output freezes, or freezes as it stands past stop point 14 | P04 (α2) |
| PL.101 (4) | The header rule and its tokens leave the grammar with `migrate` and the PIE-P1000 hints equal to their bytes before the removal; one sync push of the extension, at most one repair push, no tag or Marketplace action | P03 (α1) |
| PL.102; PL.105 | The compile-time optimizer's wording; the ledger row under which default compilation keeps the authored form | P02 |
| PL.109 (5), (6), (8) | The Rust stage's reference, anchored to the freeze release, byte for byte on CPython 3.13.13; the thirteen freeze additions R1–R13; the optimizer and the declared-key field built on Rust | P01, P02, P05, P07, P10 |
| PL.113; PL.118; PL.122 | JF closed: row 19's ruling, PIE-S2333's narrowing, the key taken by the GROUP BY items; C2b follows with its proofs | P08 |
| PL.116; PL.117; PL.119 | Stage 2 opened on `191f0eed`; later changes of behaviour get Rust twins; `0.3.0` carries the parity switch only, and other breaking items wait for the next breaking release | All |
| PL.124 (3); PL.127 (the lead's reading) | No release before the freeze release, which is `0.2.3`; the α batch before C2b | [Batches](#batches-and-pushes) |
| PL.120 (9) | The external documentation review by Codex through a subagent once β's candidate contract is stable, each finding disposed of before γ | P09 |
| PL.120 (10) | P10-L4's repair before the freeze, one MySQL slot, listed as incompatible; its item-by-item authorization | PFX |
| PL.120 (12) | γ's seal notified with a one-page summary; "冻结" the same day | γ |
| PL.124 (2) | α1, α2 and P10-L4's repair built as candidates before Gate 1, rebased and composed into one batch after it | P03, P04, PFX |
| PL.126 (lead) | α1's token reader, byte reading, `Header` deletion, completion and start-of-file recovery; α2's rules T′ and L2, their known limit and two fixes, stop point 14 and the fallback's granularity; P10-L4's literal limit; β's drafted wording | P03, P04, PFX, β |
| The plan (lead) | The positions and batches below; the ledger mapping; the two new pages under `docs/spec/` (A1); compatibility checked by the current owner tests and an installed-wheel consumer sample, with no inventory lock (A2); the freeze record in the completion audit, its identity a commit and tree with no digest (A3); O1's hosted job as CI evidence of the cells it runs, never alone a qualification (G7); R1's corpus in P10 | All |

The items that the plan marks as the lead's stay the lead's, and the
owner may still change them. These existing decisions also bind Phase82:
D74.09 (two-database qualification), D75.14 (the layout items), D76.12
(the header rule, as PL.101 (4) revises its baseline), D76.17 (how D is
counted), D77.06 (push conditions), D77.19 (the Docker Engine), D77.70
(review rounds), PL.07 (CI health), PL.14 (engine slot locks), PL.15,
PL.57 (4) and PL.58 (4).

Not in Phase82: new features or admissions, whose cutoff is this Gate 1
(PL.58 (4)); new features on alpha surfaces; Nullability v2; a migrator,
bundles across versions or an upgrade-impact tool; a memo across calls;
the optimizer and the declared-key field, built on Rust after full parity;
scheduling, topology or CI placement; dependency or lock changes; and any
release, which Phase83 and the owner's authorizations own.

## Acceptance

Each item is checked as true (what a user observes), present (the material
it needs) and connected (the path that must run end to end).

| Id | True | Present | Connected |
| --- | --- | --- | --- |
| 82-A1 | A user can tell each promise, refusal and alpha boundary | Every ledger row ruled at γ's seal, the classes that G1 approved, the public-surface inventory | Inventory, source entry, test and document agree; no `PENDING_OWNER_DECISION`, `EVIDENCE_MISSING` or unclassified `PENDING` passes as closed; each `EXPLICITLY_UNSUPPORTED` has a connected refusal test |
| 82-A2 | A change of public API, syntax, serialization or output is detected | Current owner tests of the public names and signatures, CLI options and exit codes, JSON members, diagnostic codes, SQL goldens, the documentation blocks' `fmt` check and result Arrow schemas; a consumer sample that uses public surfaces only (R10) | The consumer sample runs from the installed wheel, asserts public behaviour and pins no version; the comparison with the last public release is Phase83's |
| 82-A3 | Support claims cover only verified cells | The support matrix, the refusal list and a qualification index whose cells each name a receipt | Each package's and batch's receipts feed the matrix; a CI skip or candidate code qualifies nothing |
| 82-A4 | Bundle and job refusals across versions are explained correctly | The policy text of PL.101 (1) and R6, the release notes' upgrade section | An old bundle is refused with PIE-R1005, as `0.2.1` refused `0.2.0`'s bundle (PL.46), and an old saved job with PIE-R1009 `JOB_COMPATIBILITY` |
| 82-A5 | Public changes and their history can be traced, and the external review's state is true | The archived release notes, valid links, the release tools on the archived layout, the review's findings and dispositions | The freeze baseline and the last public release can each be compared; each medium or worse finding has a disposition (D77.70, PL.57 (4), PL.120 (9)) |
| 82-A6 | There is one explicit freeze baseline | The freeze record in the completion audit: contract pages, matrix, alpha clauses, refusal list, the extension's compatibility identity and the breaking queue; the owner's "冻结" | Sealed tree, batch audit, Gate 2, the owner's word, push, green natural CI, the identity recorded; `main` carries no half-done freeze |

Regression covers every cell that `0.2.2` qualified, SQLite `Bool`
literals as PL.54 fixed them, MySQL's `CAST(... AS SIGNED)` extremes and
ranks (PL.67, PL.71, PL.73), the existing refusal codes and error types,
the single-file and project boundary, exact numeric and null behaviour,
result order and shape, PIE-R1005, the Windows, 3.12, 3.13 and 3.14
coverage, the documentation blocks' `fmt` check, the JOIN behaviour that
C2a set (PIE-S2333's narrowing and the sound forms it keeps, PL.113,
PL.118) and the nesting bounds of r11 and r11b, each bound to commands of
the current test owners when a position is expanded. The candidates add
their own: α1's differential corpus over well-formed header lines,
`migrate` and LSP, α2's sweep and fuzz of spoiled gaps with idempotence
and unchanged diagnostic codes, and P10-L4's native run on MySQL 8.4.12
with every other SQL byte unchanged.

## Positions and order

A position number is a place, not an order. Every position reads P01's
inventory; each, when expanded, binds its exact inputs, write set,
commands, acceptance and cost. Tests extend the owner of the deepest
product layer they observe, with no phase- or slice-named file, count
lock or completion-audit test, and each position with a user-visible
change writes one release-note fragment.

| Position | Delivers | Depends on |
| --- | --- | --- |
| P00 | Gate 0 and this Gate 1 record | C2a on `main` |
| P01 | The inventory refreshed on Gate 0's head ([P01's items](#p01s-items)): modules, CLI, schema identifiers, codes, grammar positions that accept only `identifier`, the ledger recount with the registrations of PL.109 (6) and (7), documentation that disagrees with behaviour, known defects, and R11's depths | Gate 0 |
| P02 | The API and schema contracts: the compile API, relation columns, `pietto.sql`, `pietto.execution` by the classes G1 approved, the module boundary, the bundle and job policy (R6), `compile_queries` outside the frozen surface; the compatibility policy page, with R12's section on the reference | P01 |
| P03 (α1) | The header rule and its seven tokens out of the grammar, the parser regenerated, the header lines read before the grammar (PL.126 (1)); `Header` deleted; the extension's sync on a scratch copy, pushed once under PL.101 (4) (b) after α1 lands; in β, the refusal checks of ledger rows 10, 12, 14 and 24 (PL.126 (1) (g)) | P01; candidate `547b9a74`, rebased |
| P04 (α2) | `fmt`'s rules T′ and L2 (PL.126 (2)), or its fallback; `docs/language.md`'s formatting section | P03 in the same batch, α2 rebased onto α1; candidate `45ce2188`, rebased |
| P05 | The diagnostics and run-time error contract, locked and unlocked orders (M2, with R4), R3's standing of texts and JSON bytes in parity; the LSP protocol freeze and the editor's alpha clauses; the five editor messages' catalog; row 21's tool contract (R5); `round` of an unknown name within the existing codes | P01; after α1 on the two LSP pages |
| P06 | Interop, nesting, exact numeric and Nullability v1 in the final matrix | P01 |
| P07 | The support matrix page: dialects and releases (G3), TLS, platforms, interpreters, execution routes, pins (G4), the refusal list, rows 1h and 6b; G5's two deferral rows as the lead reads them | P01; the receipts on `main` |
| P08 | The closure audit of trust and time semantics, ledger rows 16, 19, 20 and 22; no late architecture decision | P01; JF closed (PL.118) |
| P09 | The release notes' history archived; the release tools synced to the new layout; public documents and upgrade differences aligned; the external review's export, findings and repairs (PL.120 (9)) | P01; β's candidate contract stable, after the midpoint |
| P10 | The freeze closure: the consumer sample, the freeze record and its identity, every ledger row closed, `AGENTS.md`'s list, the R1 corpus, the acquisition review, the ten-slowest profile, Gate 2 durations, lessons, the handoff to Phase83 | P01–P09; PFX; the midpoint's answers; the owner's "冻结" |
| PFX | Repairs of known defects before the freeze, one defect batch each: P10-L4, MySQL `date_trunc` of a `Timestamp` as `DATETIME(6)` (PL.120 (10)); others only as the midpoint's M1 rules | Its owner's answer; candidate `7332ed4d` for P10-L4, rebased |

### Batches and pushes

| Batch | Content | When | Push |
| --- | --- | --- | --- |
| α | α1 (P03), α2 (P04) and P10-L4's repair (PFX), one commit each, rebased onto the head that carries this record (PL.124 (2)) | After this record and before C2b (PL.127) | α1 and α2 under D77.06 (PL.99 (5)); P10-L4 under PL.13 (b) with PL.120 (10)'s item authorization; composing them changes no push authority; the extension's sync push after it (PL.101 (4) (b)) |
| β | P01's record, P03's refusal checks and the pages of P02 and P05–P08 | Before the midpoint | Not pushed: candidate refs, exported for the review (PL.120 (9)) |
| PFX | Each further item the midpoint rules `FIX_BEFORE_FREEZE` | After the midpoint, beside the review | Under PL.13 (b), or its owner's item authorization if it changes public SQL or a carrier |
| γ | β, the review's repairs, P09 and P10 | Every dependency closed | Only once the owner has said "冻结" (PL.99 (5), PL.120 (12)) |

This record lands on `main` with the α batch, before C2b; no release
comes before the freeze release `0.2.3`, and PL.120 (2)'s interim
`0.2.3` and its stop lapse (PL.127). Each batch gets one Gate
2 on Python 3.13; generated, golden and package checks run when their
input closure changes: α runs the generator's reproducibility check, the
goldens and the package check for α1 and the goldens for P10-L4; γ runs
the package check with the consumer sample. A failed Gate 2 is repaired
and run once more on the new tree; a failed natural CI is kept and
repaired in a new child, never rerun.

## Ledger mapping

The owner approved the plan's disposition of each row of the freeze
ledger as proposed (PL.99 (2)), as the later answers cited below narrow
it; rows 29–32 came after the plan, and their positions are this route's
(lead). The position rules the row, and P10 closes every row.

| # | Row | Disposition | Position |
| ---: | --- | --- | --- |
| 1 | `pietto.compiler` | `FREEZE_CURRENT` | P02 |
| 2 | Relation columns v1 | `FREEZE_CURRENT`, not narrowed | P02 |
| 3 | The `fmt` output | `FIX_BEFORE_FREEZE`, then `FREEZE_CURRENT`, or its fallback (PL.101 (3)); a line width, options and a JSON output stay outside the frozen surface | P04 (α2) |
| 4 | `pietto lsp`, partial analysis, the five messages, `pietto.cli.main` | The protocol `FREEZE_CURRENT`; partial analysis and the messages `KEPT_ALPHA`, the messages in a catalog; `cli.main` a documented entry point (PL.99 (4)) | P05 |
| 5 | The E-C alpha surfaces | `KEPT_ALPHA` with its change clause (M3) | P05 |
| 6 | `pietto.sql.emit_postgres_sql` | `FREEZE_CURRENT` with the names along its path (PL.120 (7)) | P02 |
| 7 | `pietto.interop` | `FREEZE_CURRENT`, its pins under PL.120 (5); nesting beyond one level `EXPLICITLY_UNSUPPORTED` | P06 |
| 8 | The header rule and its tokens | `REMOVE_BEFORE_FREEZE` (PL.101 (4)) | P03 (α1) |
| 9 | Nested public format; grouping extensions, fan-out repair, a public aggregate state | The nested Arrow format `FREEZE_CURRENT`; MySQL nesting and the rest `EXPLICITLY_UNSUPPORTED` | P06 |
| 10 | PACKAGE_ROOT `def` and `relationship`; a built-in table function | `EXPLICITLY_UNSUPPORTED`, its refusal checked | P03 (β) |
| 11 | PostgreSQL extension functions, the SPI, user table functions, native array and JSON columns, `postgres_adbc` nesting | `EXPLICITLY_UNSUPPORTED` and `SUPPORT_MATRIX_ROW` | P07 |
| 12 | Project `matches(...)`; `Decimal` division and `avg`; `round` of a `Float` with digits | `EXPLICITLY_UNSUPPORTED` by target | P03 (β), P06 |
| 13 | PostgreSQL TLS | `SUPPORT_MATRIX_ROW` on the latest TLS receipt | P07 |
| 14 | Single files and projects | `FREEZE_CURRENT`, checked | P03 (β) |
| 15 | Bundles and saved jobs across versions | `FREEZE_CURRENT`: refused, never misread, a bundle with PIE-R1005 and a saved job with PIE-R1009 `JOB_COMPATIBILITY` by every call but `inspect_job`, provided every process that imported Pietto restarts after the installed code changes, the identity's basis an implementation detail (PL.101 (1), R6, PL.131 (e)) | P02 |
| 16 | Nullability v2 | v1 `FREEZE_CURRENT`; v2 for the next breaking release after `0.3.0` (PL.117) | P08 |
| 17 | The CPython matrix and the Windows claim | `SUPPORT_MATRIX_ROW` as Phase81 measured; macOS not verified | P07 |
| 18 | The release notes' history | `ARCHIVED` | P09 |
| 19 | JOIN key and grain facts | `FREEZE_CURRENT` after the closure audit (PL.61, PL.118) | P08 |
| 20 | A forged compiled aggregate | `FREEZE_CURRENT` after the audit of the final replay law | P08 |
| 21 | The sync script's imports | A limited tool contract, `0.2.x`-only and bound to the implementation (PL.99 (4), R5) | P05 |
| 22 | `now()`'s civil `Timestamp`; R2's statement time | `FREEZE_CURRENT` with the result contract and R2's clause | P08 |
| 23 | MySQL R2's refusals | `SUPPORT_MATRIX_ROW` with the refusals as they stand, since D19 qualified nothing (PL.106) | P07 |
| 24 | Wave A's paired MySQL forms | `SUPPORT_MATRIX_ROW`: the paired forms listed, and those a structural law replaced named by it | P03 (β), P07 |
| 25 | SQLite and `sqlite_file` | Emission `FREEZE_CURRENT`; the route `KEPT_ALPHA` with its clause (M3); B2's deferred forms and D78.15 (1)'s three kinds `EXPLICITLY_UNSUPPORTED` | P07 |
| 26 | The DuckDB Arrow route | As row 25, with `2.0.1` as its target and T2's audited refusals `EXPLICITLY_UNSUPPORTED` | P07 |
| 27 | `RequestRejected`'s PIE-R2xxx; PIE-R1004's width | `FREEZE_CURRENT` with the execution error classes | P05 |
| 28 | MC.10's MySQL forms | `EXPLICITLY_UNSUPPORTED` on MySQL, with no target | P07 |
| 29 | The PostgreSQL side of the `Float` law | `FREEZE_CURRENT`, documented as the `Int` law is (PL.101 (5)) | P06 |
| 30 | The declared-key field | Not in `0.2.x`: built on Rust after full parity, first released after `0.3.0` (PL.101 (6), PL.109 (8), PL.117) | P01 |
| 31 | The authored form and order | `FREEZE_CURRENT` for the default compile (PL.102, PL.105) | P02 |
| 32 | The reference that the Rust stage ports to | `FREEZE_CURRENT`: the compatibility policy's clauses on the reference, R3's standing of diagnostic texts and JSON bytes, which binds the reference and not users, and R12's anchor, interpreter and environment, as PL.109 (5) and (6) decide them; they govern only the `0.2.x` line and the stage's own parity target (PL.100 (ix)); the anchor is the freeze release `0.2.3` (PL.127), whose behaviour the recaptures at γ's push and at `0.2.3` bind, and only a change after it is a registered repair (PL.116 (ii), (iii)) | P02 (R12) and P05 (R3), on the policy page (PL.126 (4), PL.131 (b), (f)) |

The thirteen freeze additions of PL.109 (6) each have a place:

| Item | Place |
| --- | --- |
| R1, the conformance corpus | P10, anchored to the freeze release (field 24) |
| R2, the conformance class column | P01, a draft until 90A |
| R3, texts and JSON bytes in parity | P05 (PL.126 (4)) |
| R4, the unlocked orders that the corpus pins | P05, with M2 |
| R5, row 21's tool contract | P05 |
| R6, row 15's refusal rather than a misreading | P02 |
| R7, the conformance aids of the I group | P01, in G1's class table (PL.120 (3)) |
| R8, each matrix cell's corpus and the SQL or plan digest its receipt binds | P07 |
| R9, the LSP protocol's request and response records | P10, inside R1 |
| R10, the consumer sample on public surfaces | P10 |
| R11, the depth facts | P01 on Gate 0's head; final values on the frozen tree in P10's freeze record |
| R12, the reference's anchor, interpreter and environment | P02, on the policy page |
| R13, the routing key and family columns | P01, a draft until 90A |

## P01's items

P01 runs on Gate 0's head and writes its results into this route; the
inventory itself stays a working record outside Git.

1. Run the inventory's refresh again for modules, CLI, schema identifiers,
   codes, grammar and ledger facts.
2. Recount the ledger, 31 rows on `5233358b`, with row 19's text after
   C2a, and register R3, R5, R6 and R12 as PL.109 (6) and (7) ask.
3. Head the conformance class column "Conformance class (draft)", add the
   R2 column to the inventory's sections 4–7, and move R13's routing key
   and family columns into it, still drafts until 90A settles them.
4. Rebind the rulings of rows 16 and 30 to the ledger as PL.117 left them.
5. Count the schema identifiers again, and check the B group and row 15
   after C2a and again after C2b.
6. Check what the extension's sync script reads against α1's tree.
7. Gather M1's inputs: Phase81 P07's `is not None` in an INNER JOIN
   `on`, P10-L4's sibling of PL.126 (3) and the F5 and F7 residuals of
   the roadmap's project-mode follow-up, and check whether 81-A or 81-B
   closed the inventory's items 4, 5 and 10.
8. Merge Phase81's freeze inputs into the matrix draft, and rebind the
   matrix cells to the receipts after DEP and O1.
9. Measure R11 again on Gate 0's head, which carries r11 and r11b, and
   again on the frozen tree for its final values.
10. Close the inventory's low findings, and replace its line numbers with
    those of `main`.

## P01 record

P01 ran on `main` at `10d55d6cf6fc49794adf01f481f6bc7723232ca1` (tree
`5867efa830053ec7c5e2278a45b1458ee70cd052`): Gate 0's head `5233358b`
with this route's record `8154e1eb` and the α batch, `13eda9c7`,
`8a6617ec` and `10d55d6c`, on top. The refreshed inventory, its scripts
and logs and the fact sheets named below are P01's working record outside
Git.

| Surface | On `10d55d6c` | Since the inventory of `d2298193` |
| --- | --- | --- |
| Module paths without an underscore, other than `pietto.generated` | 93 | Unchanged; α1 deleted `Header` from `pietto.ast_nodes` |
| Names of `pietto.execution` | 54 | Unchanged |
| CLI | Six subcommands, their options and help, exit codes 0, 1 and 2 | Unchanged, byte for byte |
| Schema identifiers | 46 with a class, 5 P, 24 B and 17 I; 45 only in tests, scripts or CI, with none | Unchanged; C2a added or renamed none |
| PIE codes | 191 documented, 184 of them in `src/`, nine retired | Unchanged |
| Grammar rules with a position that only `identifier` fills | 39 | 41 before α1 removed `dialectDecl` and `encodingDecl`; `typeArgumentName` lost its `ENCODING` alternative |
| Freeze ledger rows | 32 | 31 on `5233358b`; row 32 is P01's |

The seven header words are now ordinary identifiers: each may name what
an `identifier` names, in the 39 rules, in every field, output, `let` and
parameter name, and as a top-level constant (`mode: Int = 1` parses),
while a file's opening header lines keep their PIE-P1000 hints, since the
parser reads them before the grammar.

**Registrations.** In the [freeze ledger](../../roadmap.md#phase82-freeze-ledger),
as PL.109 (6) and (7) ask and PL.126 (4) assigns, from the drafted (a)
texts of β's wording: row 32, R3 with R12, "The reference that the Rust
stage ports to", recorded by PL.100, PL.109 and PL.116, with R12's clause
written where the draft pointed to it, positioned R12 → P02 and R3 → P05;
R5's ruling in row 21 and R6's clause at the end of row 15, each now also
recorded by PL.109. No other ruling text changed. Row 32 has no
disposition yet and no row in the [Ledger mapping](#ledger-mapping), which
ends at row 31; both are the lead's. Rows 16 and 30 already read as PL.117
left them, and the inventory now cites them so. In the inventory the
conformance class column is headed as a draft, it reaches sections 4–7,
and R13's routing key and family columns sit beside it, all drafts until
90A; its low findings are closed and its line numbers are `10d55d6c`'s.

**R11 on `10d55d6c`** (deepest accepted / shallowest refused), measured as
field 15 says, on uv's CPython 3.13.13 with the runtime dependency only:

| Construct or reader | Draft on `90333319` | On `10d55d6c` |
| --- | --- | --- |
| Parentheses | 97/98 | 97/98 |
| A function call | 88/89 | 88/89 |
| `not`; a right-nested conditional | 242/243 | 242/243 |
| Unary minus | 323/324 | 323/324 |
| An addition chain, in a single file; in a project | 450/451; 492/493 | 450/451; 492/493 |
| `pietto lsp` | 1000/1001 | 1000/1001 |
| A bundle | 32/33 | 32/33 |
| A TOML array; an inline table | 493/494; 328/329 | 493/494; 328/329 |
| The emission contract file of the three families | — | 128/129, invalid JSON included |
| The saved-job store's rows | — | 32/33 |

These are values only; the limits stay r19's question 4.1, the owner's.

**The sync script.** Run read-only on `10d55d6c`, the extension's
`tests/sync_language.py` of `3487d9a1` reads the generated lexer and
parser, two functions of `pietto.indentation`, `parse_source` with its
diagnostics' codes and messages, the grammar's keyword rules and its
`identifier`, `softKeyword`, `typeArgumentName` and four header rules, the
built-in names of three semantic modules, the documentation's `pietto`
blocks and every `examples/**/*.pietto` file. It fails as expected:
`KeyError: 'versionDecl'` on its header rules, and without them its
"retired header" self-check fails; without both it runs, so every other
name it reads is present. The repair is the extension's sync push, the
lead's under PL.101 (4) (b).

**M1's inputs**, facts with a proposed reading where the sheet gives one,
never a ruling:

- Phase81 P07's F1 reproduces on both targets: `facts/m1-p07-f1.md`.
- P10-L4's sibling, a `Timestamp` constant without a fraction:
  `facts/m1-l4-sibling.md`.
- The F5 and F7 residuals: `facts/m1-f5-f7.md`.
- G5's two deferral rows with PL.58 (4) and PL.82, for the lead's
  reading: `facts/g5-deferral-rows.md`.
- The inventory's section 12: 81-A closed items 4 and 10, 81-B item 5.

**The matrix draft** holds Phase81's freeze inputs, with TLS rebound to
Psycopg `3.3.9`'s 18/18 and the interop cells to NumPy `2.5.5`. The
`sqlite_file`, saved-result and PostgreSQL R2 cells keep their
qualification receipts, with O1's `Qualified 3.13` job in natural CI
`46996419168` on `5233358b` as CI evidence beside them (G7); its job-level
figures are NOT_OBSERVED without PL.07's token.

**For P10**, the rows whose ruling text predates its disposition: 3 (its
line width, options and JSON output), 4, 5, 6, 7, 9, 10 (its
table-function half), 12 and 22–28.

**For C2b**, to check again: row 19's text, the B group of the schema
identifiers and row 15. C2a added or renamed no identifier and touched no
`project_compiled_*` module; a bundle built before it is refused across
the code identity (PIE-R1005).

## Midpoint

The midpoint comes after β's three candidate contracts, API, language
and support matrix, are drafted, before the review's export, and no later
than half the expected use. The lane workflows stop there; the
acquisition consolidation is reserved again. The lead's report, written
into this route, gives S/H/L/K, then Q; each row's state count; the
ledger; and the owner's four questions: M1, the known defects and the
documentation that disagrees with behaviour (Phase81 P07's `is not None`
in an INNER JOIN `on`, the F5 and F7 residuals, P10-L4's sibling of
PL.126 (3), and whatever P01 and the review add), each judged first by
its owner as intended or a defect, and then by the owner as
`FIX_BEFORE_FREEZE`, `EXPLICITLY_UNSUPPORTED` or a deferral; M2, the unlocked diagnostic
orders, kept or not promised, with those the corpus pins marked (R4); M3,
the `KEPT_ALPHA` clauses; and M4, the review's material under PL.120 (9).
C2b, α and the PFX items that M1 rules are what the behaviour freeze
waits for (PL.116 (i)).

## Midpoint record

On 2026-12-03 the owner answered the midpoint's questions in four dialogs
whose options the lead wrote, the lead's recommendation first in each
(PL.130), and the lead ruled the open points of β's batch audit (PL.131).
The times are those of the answers.

| Question | Answer | What it changes |
| --- | --- | --- |
| M1-1: Phase81 P07's F1, a top-level `x is not None` conjunct in a project INNER JOIN `on`, which `check --project` accepts and `emit-sql --project` refuses with PIE-B1002 `join_output_nullability_drift`, while a single file emits it | "冻结前修好" (translated: "fix it before the freeze"), about 07:16:33Z, against the recommendation | A PFX defect batch repairs it; no page states it as unsupported. Repaired by `9174b4a5` ([PFX record](#pfx-record)) |
| M1-2: the F5 and F7 residuals: after a failing `where` or `let:`, a project check reports fewer diagnostics than a single file | "冻结前修好", about 07:16:33Z, against the recommendation | A PFX defect batch, with the semantic layer's root fix that the roadmap's project-mode follow-up holds; the known difference that PIE-S2312's row states goes with it. Repaired by `7e7b4b41`, with the known limitations its fragment states ([PFX record](#pfx-record)) |
| M1-3: P10-L4's sibling: a MySQL `Timestamp` literal or constant without a fraction renders as `DATETIME`, so `max(t)` after `let t = stamp0` is a `DATETIME` column | "冻结前修好", about 07:16:33Z, against the recommendation; it authorizes the change of public MySQL SQL, listed as incompatible | A PFX defect batch; the known limitation of the fragment `82-f01` goes with it. Repaired by `09edd62b`, with the `nullif` neighbour of PL.132 (2) ([PFX record](#pfx-record)) |
| M1-4: E4B's MySQL `count` of a `Float` `+`, `-` or `*`, and any E4B `count` under a WHERE, refused | "冻结前修" (translated: "fix it before the freeze"), about 07:16:33Z, against the recommendation; it authorizes the first complete fix, MySQL SQL that computes the argument whatever the column's nullability, a change of public MySQL SQL listed as incompatible, with one MySQL slot and a chain C witness | A PFX defect batch. Repaired by `58c82995`, with the neighbours of PL.132 (3); the [support matrix](../../spec/support-matrix-v1.md#refusals)'s paragraph that named the refusal an open defect went with it ([PFX record](#pfx-record)) |
| C2b's remainder: four correct forms outside C2b's named classes that stay refused, and `0.2.2`'s defect that `having grp == k`, `k` a second name of the key, passes `check` and is INPUT_REJECTED at emission | "两项都在冻结前修（推荐）" (translated: "fix both before the freeze (recommended)"), about 07:31:32Z | PFX defect batches after C2b. Repaired by `2bb6160e` and `1420dfe8` ([PFX record](#pfx-record)) |
| M2-1: the orders of several diagnostics that no page locked | "按表逐项建议批（推荐）" (translated: "approve the table's recommendation item by item (recommended)"), about 07:28:25Z | [Order of diagnostics](../../spec/diagnostics.md#order-of-diagnostics) locks U1, U2's code order, U4 for the parse stage, U5 and U8, and names U2's equal codes and ties in all but text, U3, U3a, U4's order across files in semantic analysis, U6, U7 and U9 as not promised (PL.131 (g), (h)); [project JSON v2](../../spec/project-cli-json-v2.md#ordering) narrows its ordering clause for U3, U3a and semantic analysis's order across files; a test that fixes an instance of an order not promised stays as a regression check of the reference's bytes and changes with the repair that moves the order. No order is pinned by R1's corpus yet (R4): P10 registers it |
| M2-2: `AGENTS.md`'s "diagnostic codes and ordering" | "改成“诊断码与已锁定的顺序”（推荐）" (translated: "change it to 'diagnostic codes and the locked orders' (recommended)"), about 07:28:25Z | The sentence changes with γ (stop point 11); β leaves `AGENTS.md` alone |
| M3-1: the grouping of `pietto.execution`'s 54 names | "按三组批（推荐）" (translated: "approve the three groups (recommended)"), about 07:28:25Z | 21 names frozen; `DuckDBArrowInput` and `SQLiteFileInput` alpha with their routes; the 31 names of saved results, relay, jobs and R2 alpha ([execution](../../execution.md)) |
| M3-2: the editor's alpha clause | "按草稿批（推荐）" (translated: "approve it as drafted (recommended)"), about 07:28:25Z | The stability sections of [LSP diagnostics v1](../../spec/lsp-diagnostics-v1.md#stability) and [LSP editor facts v1](../../spec/lsp-editor-facts-v1.md#stability) and the [editor-only messages](../../spec/diagnostics.md#editor-only-messages)' paragraph, as drafted |
| M3-3: the in-process routes | "按草稿批（推荐）", about 07:30:28Z | Their emission frozen and the routes alpha under the drafted clause, which [execution](../../execution.md) and the [DuckDB Arrow route](../../spec/duckdb-arrow-route-v1.md#status) and [SQLite project mode](../../spec/sqlite-project-v1.md#status) pages state |
| M3-4: saved results, relay, jobs and R2 | "按草稿批（推荐）", about 07:30:28Z | The drafted clause, whose fixed side now states R2's statement time as the [P08 record](#p08-record) asks: one UTC time per generation, read once and bound by every page |
| M4: the external review's material | "合同页全文加 β 的 diff（推荐）" (translated: "the contract pages in full plus β's diff (recommended)"), about 07:30:28Z | P09 exports the contract pages in full and β's diff against its `main`, with a reading note |

**PFX.** P10-L4's repair landed with α. The midpoint adds six items, each
its own PFX defect batch on `main` before the behaviour freeze and γ
(PL.116 (i)): M1-1, M1-2, M1-3, M1-4 and C2b's two remainders. Each change
of public SQL carries its owner's item authorization, which M1-3 and M1-4
give (PL.100 (iii)); M1-4 takes one MySQL slot under PL.14. PFX lies
outside P82's ceiling ([Budget](#budget)). The behaviour freeze now waits
for C2b and these six batches, which land with β in one batch
([PFX record](#pfx-record)).

**The lead's rulings** (PL.131):

- (a) Row 6's path is `build_ir(analyzed.script, analyzed.model)`:
  `SemanticResult.script`, the analyzed script with every `def` call
  inlined, is what IR lowering reads, and the parsed `.ast` gives
  PIE-I1000 for a `def` call. `analyze` always sets it. The policy page
  names it; the docstrings of `pietto.semantic` and `pietto.ir` and
  `test_sql_postgres_api.py`, now with a `def` call, follow it.
- (b) R3, which the policy page states on P05's behalf, is P05's.
- (c) The date of the roadmap's two E4B deferral rows, "before the
  Phase82 freeze", is the owner's (PL.58 (4)), so M1-4 was asked (G5).
- (d) `pietto.sql-emission.batch.v1` is P, the public document of
  `emit-sql --project --all --format json` and `compile_all_sql`;
  `pietto.compiled-execution.content.v1` is B, the domain of the content
  pin that bundles and saved jobs carry and loading recomputes. 48
  identifiers now have a class: 6 P, 25 B and 17 I.
- (e) A saved job from other code is refused with PIE-R1009
  `JOB_COMPATIBILITY` by every call but `inspect_job`, a bundle with
  PIE-R1005, provided every process that imported Pietto restarts after
  the installed code changes; the freeze ledger's row 15, its row in the
  [Ledger mapping](#ledger-mapping) and the completion audit's 82-A4
  say so.
- (f) Row 32 is `FREEZE_CURRENT` with its row in the
  [Ledger mapping](#ledger-mapping).
- (g) U4 as P05's table described it, each stage's files in code-point
  path order, holds for the parse stage and the declaration checks but
  not for semantic analysis, which lists one pass's diagnostics with an
  imported module before the module that imports it and another pass's
  in path order. U4 stays locked for the parse stage; semantic analysis's
  order across files is not promised, as U3 already leaves different
  relations' errors. The owner kept U4 on the wrong description, so the
  lead reports this to the owner, who may keep U4 there instead with a
  change of the stage's order. The owner confirmed U4 for the parse stage
  only at about 14:18:46Z (PL.132 (1)).
- (h) U2's not-promised part also covers two diagnostics that agree in
  all that a locked order reads but their texts, since texts may change
  (PL.100 (ii)); among them two module resolution diagnostics that differ
  only by message.

β's batch audit also repaired the matrix's `Decimal` division row (a
quotient in a SELECT item fails `check`, one elsewhere is BLOCKED), its
aggregate-state row (PIE-S2311) and its fan-out link, the policy page's
alpha list and its wording of diagnostic texts (PL.100 (ii)), and the R2
clause above. The audit of β with this record repaired, besides (g) and
(h), the matrix's `matches(...)` and MySQL nesting rows, the compatibility
policy's exception for a target release added later, which now needs an
explicit later decision as PL.120 (4) says, the SQLite and compile API
"alpha" marks left in `language.md` and `project-package.md`, the
`sqlite_file` route in `execute()`'s route check, and a release-note line
for the DuckDB and SQLite emission freeze, and added a test of U1; U2's
code order is already fixed by two semantic owner tests.

## PFX record

The midpoint's six PFX items, each one defect batch of one commit on C2b's
head, land with C2b (PL.129) and β in one batch on `main` at `bae16d65`,
the CI repair's head (PL.128), in the order C2b, PFX, β; the lead composed
it under PL.132's rulings R1–R5. The neighbours of PL.132 (2) and (3) join
the batches of M1-3 and M1-4. Each change of public SQL carries its item
authorization (PL.130 (3), (4), PL.132 (2), (3)) and is listed as
incompatible in its fragment, and each item's known-limit text that its
repair ends is gone.

| Item | Commit (candidate) | Outcome | Fragment | What stays |
| --- | --- | --- | --- | --- |
| M1-1 | `9174b4a5` (`0b84d873`) | `emit-sql --project` and `compile_query` narrow, as a single file does, a nullable `Bool` field and `field is not None` that are top-level `and` operands of an INNER JOIN `on`, in a relationship's body too and, on PostgreSQL, over `unnest(...)`; the SQL of every query that emitted before is unchanged; `language.md` states the law in place of the known limitation; native PostgreSQL and MySQL witnesses and the campaign below | `82-f03` | Nothing; `0.1.3`'s notes keep the limitation they list |
| M1-2 | `7e7b4b41` (`84c492ea`) | A project relation with JOIN inputs whose `let:` or WHERE is refused reports the errors of its later clauses as a single file does, beside the refusal, and reads a binding the clause refused as written where a project reads `let` values; nothing that `check --project` accepted changes; PIE-S2312's row and the roadmap's follow-up of the F5 and F7 residuals go | `82-f04` | The known limitations the fragment lists: the differences that do not follow a refused clause, `0.1.8`'s among them, and, where a project reads no `let` value (QUALIFY outside a mixed aggregate relation, an aggregate window's argument, an `any(...)` predicate), a read of a binding such as `k = None` that reports nothing |
| M1-3 and PL.132 (2) | `09edd62b` (`a38420d6` without its `Date` part) | Single-file MySQL writes a `Timestamp` constant or `--set` value with six fractional digits, a `DATETIME(6)`; MySQL writes a `nullif` of `Timestamp` values cast back through its text, a `DATETIME(6)`, which also ends wrong results of `hour`, `minute`, `date_of`, `year`, `month`, `day` and `date_trunc` of it and of its comparison with a field for fractional seconds; native MySQL 8.4.12: 34 single-file and 7 project cells equal to the Pietto values, the four `Date` `nullif` cells with `main`'s SQL | `82-f05` | A single file's `nullif` of `Date` values, still `NULLIF(a, b)`, a `VARCHAR(10)` of the same dates, which PL.132 (2) does not name; a `nullif` of `Json`, `Bytes` or an enum keeps its first argument's protocol type; `main`'s ORDER BY of a MySQL ENUM `nullif` by label and single-file `year(x)` typed YEAR, each for its own owner answer |
| M1-4 and PL.132 (3) | `58c82995` (`7cb013ab`) | MySQL project SQL writes a counted E4B argument under `CASE WHEN TRUE THEN e END`, which opens the `count`s that PL.82 refused and their neighbours; native PostgreSQL 18.6 and MySQL 8.4.12 over E4B's chain C table: 49 statements, 784 cells equal to a float8 oracle | `82-f06` | The `count`s that the fragment and [E4B's cells](../../language.md#mysql-float-wider-cells) keep refused, with no target (the roadmap's row); R2's refusal of E4B forms |
| C2b's four forms | `2bb6160e` (`5d328a1f`) | A `Text` literal, `Float(x) == c` below 2**53 and `not (x != c)` fix a key, and a reader's own WHERE leaves its key, in a project; a binding of `c` from 2**53 is `BINDING_INVALID` only where the fix is what checks the query (R1); DuckDB in memory: 29 programs, 9 values, 200 instances, 0 differ | `82-f07` | The private guarded compiled path's refusal (PL.132 (4)) |
| `0.2.2`'s `having` defect | `1420dfe8` (`97deda1a`) | A `having` that reads an output of a GROUP BY key that another output selects emits SQL on every target, and so does each query that reads it, unless a blocker of the target refuses it as without the repeated key; PostgreSQL 18.6 and MySQL 8.4.12: 200 instances, 1,095 comparisons, 0 differ | `82-f08` | Nothing |

**R2's registrations** (PL.132 (5)). The generator's INNER JOIN `on` draws
`is not None` conjuncts as LEFT and RIGHT do, which changes 2 of the 80
registered cases and 48 of the differential's 1,000 narrow seeds:

| Registration | Before | After |
| --- | --- | --- |
| 80-case corpus (`CORPUS_SHA256` of `tests/_pietto_harness_generated_forms.py`) | `d3f51a41…` | `b843282bc9d706bacea67cfcbb9535d9684b84e72d1605bf417739262476ce03` |
| 1,000-seed differential corpus (`tests/_pietto_harness_generated_forms_differential.py`) | `e60e2655…` | `faad1c006fb8dfddd11394f967b16c4d345b1f1c95c974a4c9649e8c0d657c30` |
| Phase81 row 9's compile-time workload of 120 units ([its audit](../phase-81/completion-audit.md)) | `8b13703d…` | `d686aee1a20ebb9c3a60802e0e050ebd835946c5f354c0c0c5e1eb52425c1f27` |
| P07's offline corpus of 2,000 cases ([Phase81 route](../phase-81/route.md)) | `e486b5d8…` | `2051f68941b903ab4732a966e137e17cf893cd8273e24fd439c18cdfbcf51eca` |

The campaign of record ran on this batch, on a tree whose generator,
differential helper and pins this head keeps and whose `src` differs only
by the single-file MySQL `nullif` of `Date` values and by the external
review's repairs, the bound on a grouped query's key choices and the rule
of an EXCEPT of a query by itself, which the generator never draws (at
most two GROUP BY keys, no set operation or capturing let), through the
helper's own entry point on PostgreSQL 18.6 and
MySQL 8.4.12, each in its engine slot, from 23:02:00Z to 23:16:55Z:
complete, 1,000 cases (334 row, 328 JOIN, 338 aggregate), no disagreement
and no error, its report's SHA-256
`8ca5c67e1f2dc62e73fcfe5e391ab62c7ae52147ba566b25060496176a97445d`. Row 9's
baseline on the new workload, on M1-1's candidate on a quiet host: 120
compilations `VERIFIED` in each of five passes, the same output, a median
pass of 4.895 s. The offline P07 campaign over the new corpus, on M1-1's
candidate, found no disagreement in 2,000 cases. Phase81's records keep the
digests of the campaigns they record.

**C2b's landing**, checked again as the [P01 record](#p01-record) and the
[P08 record](#p08-record) ask: C2b and PFX add or rename no schema
identifier, so the B group keeps 25 and row 15 holds, a bundle built before
them refused across the code identity (PIE-R1005). Row 19's fence also
names C2b's compiled key links (`compiled_group_key_links`, from
`b78d0bd1`) and the compiled WHERE facts of C2b's four forms
(`compiled_where_fixed_ports`, from `2bb6160e`), which no adapter names; its five derivations, the tests that the P08
record lists and the texts `81-e03`, `81-e04` and `language.md` are those
of PL.129, and row 19 holds. The matrix's fan-out and `Decimal` division
rows hold on this batch, whose owner tests of them pass.

## MT2 record

The owner's answers of PL.133 to the three neighbours that the
[PFX record](#pfx-record)'s M1-3 row left for answers of their own: two
defect batches of one commit each on the PFX batch's head, and one known
limitation. Each change of public SQL carries its item authorization
(PL.133 (1), (2)), is listed as incompatible in fragment `82-f09` and gets
its Rust twin (PL.119 (ii)); like PFX, MT2 lies outside P82's ceiling.

| Item | Commit | Outcome | Fragment | What stays |
| --- | --- | --- | --- | --- |
| PL.133 (1) | `fix: cast a MySQL Date nullif back to DATE` | A single file's MySQL `nullif` of `Date` values renders `CAST(CAST(NULLIF(a, b) AS CHAR) AS DATE)`, a `DATE` column where it was a `VARCHAR(10)`, which also ends MySQL's reading of it as a number: a date of the years 1 to 99 with a two-digit year in `year`, `date_trunc`, `add_months` and a comparison with a field, and one of the years 100 to 999 as NULL in `date_trunc` and `add_months`; native MySQL 8.4.12: 14 cells over dates from `0001-01-01` to `9999-12-31` equal to the Pietto values, each `Date` column a `DATE` | `82-f09` | A MySQL project's refusal of a `Date` `nullif` (PIE-B1003) |
| PL.133 (2) | `fix: cast a MySQL single-file year to SIGNED`, with this record | Single-file MySQL `year(x)` renders `CAST(YEAR(x) AS SIGNED)`, project SQL's spelling, a signed `BIGINT` where it was MySQL's `YEAR` or an unsigned integer, which ends the CREATE TABLE AS refusal of a year outside 1901 to 2155 and the error 1690 of arithmetic on it that gives a negative value; native MySQL 8.4.12: 14 cells equal to the Pietto values, each year column a `BIGINT` | `82-f09` | Single-file MySQL `month`, `day`, `hour`, `minute` and `sign`, which MySQL returns as signed integers |
| PL.133 (3) | none | Single-file MySQL ordering by a key computed from enum values, a `nullif`, a `coalesce` or a conditional, sorts by label text where an enum field over an `ENUM` column sorts by declaration order; [Sources and relations](../../language.md#sources-and-relations) states it as a known limitation | none | Its design after the freeze, a [deferred subject](../../roadmap.md#deferred-subjects) |
| PL.133 (5) | none | Single-file MySQL comparison of enum values with `<`, `<=`, `>` or `>=` compares label text where PostgreSQL compares declaration order; [Sources and relations](../../language.md#sources-and-relations) states it beside (3) | none | Its design with (3)'s, a [deferred subject](../../roadmap.md#deferred-subjects) |

Nothing else's SQL changes. A recorder that rendered each single-file
MySQL call of the whole suite with the batch head's renderer beside the new
one, in every test process and the subprocesses it starts, found 4 changed
renders in 4 tests, each a `year` call or a `Date` `nullif`, and the
single-file SQL of the goldens, examples and documentation blocks is
byte-equal on PostgreSQL and MySQL.

## P03 refusal checks

β's refusal checks of ledger rows 10, 12, 14 and 24 (PL.126 (1) (g)) ran
on `10d55d6c`: each item is refused on a connected path, and the test named
asserts its code and the detail it names (82-A1, lesson 81-4). Pages are
under `docs/`, and each page line cited is `10d55d6c`'s; tests are under
`tests/`, and (new) marks a test or case that this check added.
PACKAGE_ROOT means `schema_version = 3` or `4`.

| Row | Item | Code and detail | Page | Test |
| --- | --- | --- | --- | --- |
| 10 | A `def` or `relationship` import or export item of a PACKAGE_ROOT package module, under `explain --project`, the one command that reads such a module; a `def` declaration there is explained unchecked and is not available | PIE-S2707 `Unsupported module item: def pos` (`relationship R`), suggestion `Package modules do not support def/relationship imports yet.`, at the item | `spec/diagnostics.md:363`; `project-package.md:434-437`; `language.md:4404-4409`, `6858-6860` | `test_project_package_loading.py::test_def_and_relationship_module_items_are_refused_in_a_package`; `test_project_explain_runtime.py::test_a_root_module_failure_still_reports_its_dependencies_after_it[module-item-refusal]` (new) |
| 10 | The same project under `check --project` and `emit-sql --project`, every dialect, before any module is read | `config_schema` at `pietto.toml`: `check --project reads schema_version 1 or 2 projects and emit-sql --project schema_version 2 ones; this schema_version 4 package-root project is read by explain --project.` (for 3, `... once converted to schema_version 4.`) | `project-package.md:91-98` | `test_project_source_selection.py::test_schema_v3_package_config_returns_before_candidate_discovery`, `::test_schema_v4_capability_environment_returns_before_candidate_discovery` |
| 10 | A built-in table function other than `generate_series`, such as `from range(1, 3, 1) as n`, in an EXPLICIT_MODULES project, before any target | PIE-S2373 `Only generate_series(Int, Int, Int) is an admitted table function.` at the name | `spec/diagnostics.md:324`; `language.md:2634-2644` | `test_project_table_function.py::test_each_rejected_table_function_shape_has_its_own_diagnostic[other_function]` |
| 10 | Any table-function FROM input, whatever its name, in a single file (`check`, `emit-sql`, `explain`) or a LEGACY_FLAT project | PIE-S2352 `Table-function FROM inputs are available only in EXPLICIT_MODULES projects (schema version 2).` at the FROM | `spec/diagnostics.md:303`; `language.md:385-389`, `2687-2694` | `test_project_table_function.py::test_single_file_commands_keep_the_pre_admission_gate`, `::test_table_functions_are_available_only_in_explicit_module_projects[1]` |
| 10 | A table-function call without its binding (`from range(1, 3, 1)`) or as a JOIN input (`inner join generate_series(1, 3, 1) as n on ...`), in every mode | PIE-P1000 `Unexpected end of line; expected 'as'.` and `Unexpected '('.` | `language.md:2291-2297`, `2634-2638`: only `from` reads a table function, with `as`; a JOIN reads a let | `test_parser_relations.py::test_table_function_from_keeps_its_call_and_binding_apart` (new assertions) |
| 12 | Project `matches(...)`, which `check --project` accepts; PostgreSQL and MySQL | PIE-B1003 `scalar_call_signature_not_admitted` at the call | `project-package.md:1181-1188`, `language.md:4274-4276`: BLOCKED, with no detail named (p06) | `test_sql_project_scalar_expressions.py::test_matches_and_decimal_division_pass_check_and_stay_blocked` (new); PostgreSQL inside a JOIN's input also `test_sql_joins.py::test_a_refused_call_in_a_query_a_join_reads_names_itself_on_postgresql` |
| 12 | The same on DuckDB | PIE-B1003 `duckdb_projection_not_admitted` (rule 7) in SELECT, `duckdb_filter_not_admitted` (rule 8) in `where` | `spec/duckdb-arrow-route-v1.md:913`, `917` | `test_sql_duckdb_emission.py::test_unsupported_shapes_are_blocked_in_rule_order[matches]`, `[matches_test]` (new) |
| 12 | The same on SQLite | PIE-B1003 `sqlite_expression_not_admitted` (rule 9) | `spec/sqlite-project-v1.md:449` | `test_sql_sqlite_project_emission.py::test_statement_refusals_at_their_first_site` (new case) |
| 12 | Project `Decimal` division in a `where` or an unread `let`, which `check --project` accepts; PostgreSQL and MySQL | PIE-B1003 `expression_evidence_unavailable` | `project-package.md:911-913`, `1181-1187`; `language.md:3390-3391`: refused, with no detail named (p06) | `test_sql_project_scalar_expressions.py::test_matches_and_decimal_division_pass_check_and_stay_blocked` (new) |
| 12 | The same on DuckDB's second tier and on SQLite | PIE-B1003 `duckdb_relation_shape_not_admitted` and `sqlite_relation_shape_not_admitted` (rule 5 of each: the plan is unavailable) | `spec/duckdb-arrow-route-v1.md:911`; `spec/sqlite-project-v1.md:442` | `test_sql_duckdb_emission.py::test_typed_forms_beyond_the_route_are_refused[decimal_division]` (new); `test_sql_sqlite_project_emission.py::test_decimal_division_and_avg_stay_refused` (new) |
| 12 | Project `Decimal` `avg`; PostgreSQL and MySQL | PIE-B1004 `decimal_aggregate_range_proof_missing` | `language.md:4658-4659`; `project-package.md:911-913`, `950-952`; `spec/diagnostics.md:413` | `test_sql_grouped.py::test_numeric_aggregate_domains_require_proofs_beyond_source_declarations` |
| 12 | The same on DuckDB's second tier | PIE-B1003 `duckdb_aggregate_not_admitted` (rule 7a) | `spec/duckdb-arrow-route-v1.md:914` | `test_sql_duckdb_emission.py::test_typed_forms_beyond_the_route_are_refused[avg_of_a_decimal]` (new) |
| 12 | The same on SQLite, which reads no `Decimal` field | PIE-B1003 `sqlite_field_type_not_admitted` (rule 7) at the field, then `sqlite_aggregate_not_admitted` (rule 10); the test's third blocker, PIE-B1002 `physical_storage_or_domain_mismatch`, is its fixture contract's, which stores the field as a `Float`, and any `Decimal` read of that fixture has it | `spec/sqlite-project-v1.md:447`, `451` | `test_sql_sqlite_project_emission.py::test_decimal_division_and_avg_stay_refused` (new) |
| 12 | `round` of a `Float` with digits, in single files and projects, every target | PIE-S2104 `Invalid arguments for function round: write round(value) with a Decimal or Float value, or round(value, digits) with a Decimal value and digits an Int literal from -30 to 30` at `check`, from the one semantic check both modes run before any target | `spec/diagnostics.md:243`; `language.md:4221-4223` | `test_semantic_functions.py::test_round_refusals_name_the_decimal_digits[round(ratio, 2)-expected0]` (a single file); `test_project_json_v2_semantic_diagnostics.py::test_a_legacy_flat_check_refuses_what_an_explicit_module_check_refuses[float_round_digits]` (new case: `check --project`, LEGACY_FLAT and EXPLICIT_MODULES, a `postgres.table` and a `mysql.table` source) |
| 14 | `select distinct:` in a single file, the first project-only form | PIE-S2334 `SELECT DISTINCT is available only when an EXPLICIT_MODULES project (schema version 2) completes it.` | `language.md:385-389`, `396-401` | `test_semantic_relations.py::test_single_file_select_distinct_names_the_project_that_completes_it` |

Row 12 is the project form of `matches`, `Decimal` division and `avg`: in a
single file PostgreSQL emits all three, MySQL emits the last two and
refuses `matches` (PIE-B1000), and SQLite refuses each (PIE-B1000). Row
14's rule stands at `language.md:396-401` as the ledger words it, its last
sentence the no-subset clause. Phase81 P10's opening agrees with it:
`min` and `max` of a numeric, `Date` or `Timestamp` `let` were refused in
single files by an aggregate rule (PIE-S2315), not as one of the listed
project-only forms, and projects already accepted them, so DISTINCT stays
the first of those forms to open.

For M1 (stop point 4): `check --project` refuses a `Decimal` quotient that
an output reads, such as `q = amount / 2`, `q = rid / amount` or `q =
sum(amount) / 2` over `amount: Decimal(9, 2)`, with PIE-S2333 `Project
relation semantic completion is unavailable: result` at the query, on
every target, where `project-package.md:1181-1187` says that `check
--project` accepts `Decimal` division; only a quotient that no output reads
passes `check` (above).

Row 24's list: the MySQL forms that open only as paired forms, names
aside, byte for byte, by the names their qualification pack gives them
(the comments above each module's `FORMS`), each slice with the test that
emits each of its forms and the test that keeps main's code and detail for
its near forms.

- Wave A S25, single files, seven (`src/pietto/sql/mysql_paired.py`;
  `language.md:626`, `2184-2187`): an asof JOIN beside a FULL JOIN in
  P-S25-2 to 8, `s25_full_before`, `s25_full_before_inner`,
  `s25_full_after`, `s25_full_after_inner`, `s25_between_fulls`,
  `s25_full_inner_ids` and `s25_two_fulls_inner`; P-S25-9
  `s25_full_on_asof` stays refused. A near file keeps PIE-B1000 `MySQL has
  no ASOF JOIN in a relation with a FULL JOIN yet; emit with --dialect
  postgres`.
  `test_sql_join_emission.py::test_mysql_emits_an_asof_join_beside_a_full_join_in_a_paired_file`,
  `::test_mysql_keeps_main_output_for_a_file_that_is_not_a_paired_form`,
  `::test_mysql_refuses_an_asof_join_in_a_relation_with_a_full_join`.
- Wave A, projects, 46 forms
  (`src/pietto/_project/project_sql_emission_paired.py`), each near form
  keeping main's PIE-B1003 details.
  `test_execution_compiled_families.py::test_mysql_emits_the_paired_forms`,
  `::test_mysql_unpaired_statements_keep_the_main_output`.
  - S16, a `Text` literal default of `lag` or `lead`, three
    (`project-package.md:1171-1172`): `s16_text_defaults`,
    `s16_quote_default` and `s16_x_metadata`;
    `window_default_literal_kind_not_realized_yet`.
  - S10, conditional counts and tests of a group, three, one per body
    (`language.md:6034-6036`; `project-package.md:1136-1138`,
    `1159-1161`): `s10_grouped` (with `s10_empty_grouped`), `s10_keyed`
    and `s10_ungrouped` (with `s10_empty_ungrouped`);
    `conditional_count_not_admitted_on_target` and
    `group_test_not_admitted_on_target`.
  - S08, `count`, `min` and `max` windows, eleven
    (`language.md:6499-6504`): `s08_count_star`, `s08_min_rows_frame`,
    `s08_min_partition`, `s08_count_named_window`, `s08_grouped_window`,
    `s08_qualify_count`, `s08_join_window`, `s08_temporal_candidate`,
    `s08_temporal_nullable`, `s08_temporal_partition` and
    `s08_temporal_peers`; `window_aggregate_approved_non_support_on_mysql`.
  - S11, `count_distinct` of several columns, eleven, one per body
    (`language.md:5596-5599`): `s11_join_left`, `s11_join_left_alias`,
    `s11_join_inner`, `s11_join_inner_alias`, `s11_join_text_bykey`,
    `s11_join_text_bykey_inner`, `s11_join_global`, `s11_join_collapse`,
    `s11_tuples` (with `s11_empty`), `s11_int_pair` and `s11_grouped`;
    `count_distinct_tuple_not_admitted_on_target`.
  - S14, conditionals beside a JOIN and scalar calls in aggregate
    arguments over JOIN rows, four (`project-package.md:664-670`,
    `1029-1035`; `language.md:5632-5636`): `s14_e2_joined_pred`,
    `s14_e2_from_pred`, `s14_e3_aggregate_calls` and `s14_e2e3_bind_safe`,
    the last under bind-safe literals;
    `scalar_projection_requires_later_slice`,
    `operator_not_implemented_in_slice6` and
    `join_shape_not_admitted_in_slice7`.
  - S17 with S18, `Decimal` and `Int` arithmetic and signs, fourteen
    (`language.md:3387-3389`; `project-package.md:913-916`): the bodies
    `dec_param_add`, `rsub`, `mul` and `rmul`, then `dec_int_add_sub`,
    `dec_int_left_add_sub`, `dec_times_int`, `dec_int_times`,
    `dec_times_literal`, `dec_neg`, `dec_pos`, `dec_neg_product`,
    `dec_different_scale` and `dec_65_30_product`;
    `arithmetic_requires_signed_int_operands`,
    `binary_operator_not_admitted` and `unary_sign_requires_int_operand`.
- No Wave A form was replaced by a structural law. MC's laws replaced the
  neighbours of Phase77 S03's nine `sum(Int)` forms, which are not Wave
  A's and match a statement by its structure, its SELECT items a subset
  of its form's in any order and under any names, not byte for byte; S03's
  own paragraph keeps their list as the rule (`language.md:5029`, its
  summary at `#mysql-project-sumint-forms`). A near form outside every law
  keeps main's blockers, such as PIE-B1004
  `sum_int_aggregate_range_proof_missing`. G4 (`language.md:4890`):
  relation aliases, an unread window, imported sources, qualified reads
  and an upstream other than T1's and T2's. G6 (`5067`): JOIN kinds, keys,
  carriers and ON orders beyond J1–J3, two `sum`s over a JOIN and source
  tables with extra fields. G7 (`5103`): C1–C4's conditional
  sums with compound tests, negative literals, C3 under
  `bind_safe_literals`, beside `count()` or a direct `sum`, parentheses and
  qualified reads. s03n (`5139`): the neighbours that G7 and G8 leave,
  Law C over C1 and Law T over T1 and T2.
  `test_sql_grouped.py::test_mysql_s03_forms_are_paired_under_other_names`,
  `::test_mysql_sums_outside_the_s03_forms_keep_main_refusal`,
  `::test_mysql_g4_forms_emit_the_guarded_sum`,
  `::test_mysql_g4_neighbours_keep_main_refusal`,
  `::test_mysql_g6_forms_emit_the_guarded_sum`,
  `::test_mysql_g6_neighbours_keep_main_refusal`,
  `::test_mysql_s03n_forms_emit_the_guarded_sum`,
  `::test_mysql_s03n_rule_two_keeps_main_refusal`;
  `test_sql_conditional_aggregates.py::test_mysql_g7_forms_emit_the_guarded_conditional_sum`,
  `::test_mysql_g7_neighbours_keep_main_refusal`.

## Stop points

The workflow scripts carry these stop points; none relies on a person
stopping a lane in a dialog.

1. A question of the Gate 1 sheet is unanswered: no implementation, and
   its rows stay `PENDING`. None is unanswered at this record; a row whose
   question or evidence is open stays `PENDING_OWNER_DECISION` or
   `EVIDENCE_MISSING`, and the freeze does not proceed.
2. The midpoint above.
3. A row needs behaviour beyond its slice: the owner chooses
   `FIX_BEFORE_FREEZE`, `EXPLICITLY_UNSUPPORTED` or a deferral to a
   breaking release.
4. A supported feature is found wrong, or a refusal undocumented: its
   semantic owner judges whether it is intended, and it goes to M1; it is
   never closed as a refusal.
5. A matrix cell has no receipt: it narrows to "not verified". A new
   qualification run needs its own authorization, PL.14's slot locks and
   an observed Docker Engine (D77.19).
6. Lapsed: no release comes before the freeze release `0.2.3`, so no
   Phase82 batch waits for a release commit (PL.127).
7. The owner gives a new instruction, or a current contract conflicts
   with this route.
8. The external review: a repair of a real bug (D77.70) is reviewed once
   more, and medium and low findings that are not real bugs close after
   one repair round; a late review holds γ, and the lead reports to the
   owner (PL.57 (4), PL.120 (9)).
9. A ledger figure reaches 80%: PL.15 raises it by 50%, recorded then and
   reported after; at a ceiling Phase82 stops for the owner.
10. γ's push needs the owner's "冻结" for its sealed tree.
11. A change of `AGENTS.md` beyond PL.99 (6)'s four dialects and P10's
    list goes to the owner.
12. After the freeze is declared and before Phase83's publication, a late
    review finding of medium or worse, a medium or worse finding of
    Phase83's audit, a freeze record that disagrees with `main` or an
    invalid receipt stops the line for the owner, who chooses a revised
    freeze record (a new γ″, again on "冻结"), a deferral to a breaking
    release, or an exception of the policy.
13. α1 is late and holds γ: the owner chooses whether γ waits for α1, or
    the removal moves after the freeze as a compatible opening (PL.126
    (1) (f)).
14. P04's stop: before α2's seal, if P04's D passes 2,500 or two review
    rounds leave it unclean, `fmt` freezes as it stands under PL.101 (3)'s
    fallback and P04 writes only its clause (PL.126 (2) (e), (f)).

## P08 record

P08 audited ledger rows 16, 19, 20 and 22 on `10d55d6c` (tree
`5867efa8`), the head that carries this route and the α batch, on CPython
3.13.13 with no database. Its probes built bundles with the test owners'
helpers and forged their records in memory, and its mutation runs broke a
scratch copy of `src` or patched the named functions for one run; none
changed a tracked file, and the lane's evidence keeps them outside Git. It
decides nothing: PL.61, PL.69, PL.113, PL.117, PL.118 and PL.122 stand,
and C2b's class table is the owner's (PL.120 (1)). Each row holds, so
nothing goes to M1; P08 adds one test, to an existing owner, where a
promise had none.

- **Row 16, Nullability v2.** The freeze keeps Nullability v1, and v2 is
  a breaking item for the next breaking release after `0.3.0` (PL.69,
  PL.117). No page promises v2 in `0.2.x` or `0.3.0`: the roadmap's
  Phase81 and Phase90 scopes and its ledger row name the next breaking
  release after `0.3.0`, and no other current page names v2. The v1
  rules that `docs/language.md` states and the tests that hold them:
  - a bare type is never None and `T | None` may be; an alias of
    `T | None` and the retired spellings are PIE-P1000:
    `tests/test_parser_types.py`
    (`test_bare_types_are_not_null_and_not_null_is_a_retired_spelling`,
    `test_type_alias_including_none_is_refused_where_the_alias_is_declared`);
  - LEFT, RIGHT, FULL and CROSS null-extension and a WHERE that never
    narrows a type, the v2 example `where x is not None`: the oracle of
    `tests/test_harness_generated_forms.py` states these premises
    (`test_oracle_restates_the_documents_without_pietto`), its corpus must
    reach each (`test_registered_corpus_reaches_every_oracle_rule`), and
    every public route's columns are compared with it
    (`test_generated_case_matches_the_oracle_on_every_route`); and
    `tests/test_ir_join_null_extensions.py`
    (`test_minimal_new_kinds_complete_exact_rows`,
    `test_join_on_and_later_where_keep_separate_authority`);
  - an INNER JOIN's `on` proving the direct field leaves of its top-level
    `and` operands non-null, a comparison's field operand, a Bool field
    or `field is not None`, and `or` proving nothing:
    `tests/test_semantic_join_conditions.py`
    (`test_sound_ordered_null_rejection_proofs` in a project,
    `test_single_file_inner_join_proofs_make_fields_non_null` in a single
    file). The oracle's corpus reaches that premise only through a
    comparison and states no `or` premise: its generator writes no Bool
    or `is not None` leaf in an INNER JOIN's `on`, whose project emission
    refuses an optional Bool one as `docs/language.md` states and the
    `is not None` one as Phase81's F1, which M1 gathers (P01's item 7);
  - a later INNER JOIN never clears an earlier outer JOIN's
    null-extension: the field invariant "Null-generated joined fields
    must be nullable." of `project_ir_properties.py`; a scratch copy whose
    JOIN law lets an INNER JOIN clear it failed 17 nodes of the whole
    suite at that invariant, among them
    `test_full_nulls_every_authored_prefix_binding_and_following_on_sees_it`
    of `tests/test_ir_join_null_extensions.py` and
    `test_project_predicate_uses_current_outer_join_nullability` of
    `tests/test_semantic_join_conditions.py`;
  - UNION combines nullability conservatively:
    `test_nullability_is_independent_of_type_identity` of
    `tests/test_ir_set_operations.py`;
  - a captured field is nullable when its outer input field is or an
    outer LEFT, RIGHT or FULL JOIN may null-extend its binding, and an
    `on` of the outer query does not narrow it:
    `test_a_captured_field_keeps_the_outer_type_and_join_null_extension`
    of `tests/test_project_let_relations.py` and, through load,
    `test_a_captured_field_an_on_condition_narrows_stays_nullable_through_load`
    of `tests/test_execution_api_queries.py`;
  - `scalar r.c` is always nullable, of a non-null `count()` column too:
    `test_scalar_reads_emit_one_column_subqueries_without_a_limit` and
    `test_a_source_read_only_through_a_scalar_read_is_a_statement_source`
    of `tests/test_sql_relation_scalar.py`; a scratch copy that keeps the
    column's own nullability fails 26 of the file's 49 nodes.

  The row holds. C2b changes no nullability rule.
- **Row 19, JOIN key and grain facts.** Live semantic analysis is the
  only authority for a project JOIN's keys, grain, fan-out and
  single-match facts, adapters read them only from the verified plan, and
  the compiled replay rebuilds them by the same law and refuses a
  mismatch (PL.61 (1)); a grouped query is keyed by its GROUP BY items
  (PL.113 (2)); programs that counted rows twice are refused with
  PIE-S2333 and listed in `0.2.3`'s notes with an example (PL.113 (1)).
  - The adapters: PL.62 (2)'s fence as J2 widened it,
    `tests/test_repo_static_checks.py`
    (`test_the_adapters_name_no_compiled_join_derivation`, which also
    checks that each name it lists exists, and
    `test_the_sqlite_adapter_reads_no_join_properties`).
  - The five compiled derivations, PL.62 (1)'s four and PL.109 (10)'s
    `boundary_grounds` in `_verify_compiled_match_inventory` of
    `project_sql_plan_verification.py`, are each named by that fence and
    compared with the live side together in
    `tests/test_execution_compiled_families.py`:
    `test_joins_onto_derived_inputs_replay_their_live_facts` (keys, FDs,
    grain, orphan-free dependencies, aggregate evidence and the selected
    output),
    `test_a_join_onto_a_materialized_input_replays_its_single_match_as_live`
    (single-match states, proofs and the guard requirement) and
    `test_a_replayed_join_onto_a_grouped_input_refuses_the_wider_facts`
    (C2b renames it
    `test_a_replayed_join_onto_a_grouped_input_refuses_facts_beyond_its_law`).
    A scratch copy whose `boundary_grounds` reads every key of the right
    input in place of `compiled_matched_keys` fails ten nodes of the
    second and none of the other 132 JOIN and grouping nodes of the file
    that P08 ran.
  - The GROUP BY items as the key: `tests/test_semantic_join_grouping.py`
    (`test_a_grouped_key_is_one_value_class_however_it_is_selected`,
    `test_a_query_over_a_grouped_query_keeps_the_keys_its_rows_have`,
    `test_a_keyless_except_all_is_its_own_row_domain`),
    `tests/test_ir_query_block_composition.py`
    (`test_a_grouped_key_is_read_from_its_group_items_on_every_route`,
    `test_a_nullable_unique_input_key_keys_its_groups_on_every_route`)
    and, on the compiled side, `test_a_proved_grouped_key_keeps_its_sql`.
  - PIE-S2333's narrowing:
    `test_joined_aggregates_admit_exactly_their_proved_rows` of
    `tests/test_semantic_join_grouping.py`, its `grouped_query_key_twice_*`
    cases. The fragment `81-e03` states it with its example, `result`
    over `p`'s key selected as `k` and `j`, and its table of changed
    diagnostics; `81-j02` states the replay's alignment with PL.61 with its
    example. Both are on `10d55d6c` for `0.2.3`'s notes.

  The row holds on `10d55d6c`. C2b (PL.122) is not on `main`, so row 19
  is audited on `10d55d6c` and is checked again after C2b (field 17): the
  fence's list with C2b's helpers, the five derivations changed and
  tested together with PL.122's proofs and `key_matches` over a completed
  query's keys (PL.118 (7)), the tests above, and the texts that C2b
  changes, `81-e03`'s paragraph on the forms refused although they count
  no row twice, `81-e04`'s `on` that does not match a `let` key where a
  JOIN reads the query, and `docs/language.md`'s sentences on a GROUP BY
  key that a WHERE, HAVING or `limit` fixes and on the keys an `on` does
  not match yet. Checked again in the [PFX record](#pfx-record).
- **Row 20, a forged compiled aggregate.** A bundle whose aggregate
  argument compile_query refuses is refused by `load_bundle` with
  PIE-R1004, and an alias `let:` name reads as its field (the roadmap
  row after Phase81 P09). The replay and its semantic verifier restate
  the source's argument law (`_source_argument`), PIE-S2355's law
  (`_reads_a_parameter`) and a group's field-only operands
  (`_field_operands`), held by `tests/test_execution_compiled_families.py`
  (`test_a_compiled_aggregate_argument_keeps_the_source_law`,
  `test_the_compiled_argument_law_is_the_semantic_one`,
  `test_a_compiled_read_of_a_computed_let_port_is_refused`,
  `test_a_compiled_aggregate_argument_never_reads_a_query_parameter`,
  `test_a_compiled_let_read_inside_an_argument_never_reads_a_query_parameter`,
  `test_a_compiled_string_agg_delimiter_never_reads_a_query_parameter`,
  `test_a_compiled_let_of_a_query_parameter_keeps_its_aggregates`). The
  two matters that Phase81 P09 left to this audit:
  1. `count`'s law accepts a `None` operand under `and` or `or`, as the
     semantic shape law does, while check refuses `count(flag and None)`
     with PIE-S2315. P08 forged VERIFIED bundles of `count(flag and True)`
     and `count(flag or True)` on PostgreSQL and MySQL, `True` on either
     side or inside an `and` under an `or`, into a `None` on the same site,
     whose reason was kept or written as a typed NULL's: `load_bundle`
     refuses each with PIE-R1004 `COMPILED_NULL_CONTEXT`, from the
     replay's typing of a NULL before the argument law, and renders no
     SQL; a scratch copy that gives such a `None` a `Bool` context in both
     the derivation and the verifier still refuses it, with
     `COMPILED_PHYSICAL_DOMAIN`. No test held that refusal, so P08 adds
     `test_a_compiled_count_of_none_under_and_or_or_is_refused` beside the
     tests above.
  2. The verifier calls the replay's `_source_argument`,
     `_reads_a_parameter` and `_field_operands`, so a defect in one of
     them would pass the replay, `load_bundle` and the verifier alike.
     Each is held against the source side rather than the replay: broken
     for the replay and the verifier together, `sum` admitting any
     argument, no parameter read or no field-only operand failed 4, 13 and
     5 nodes of the tests above, the first of them with
     `test_the_compiled_argument_law_is_the_semantic_one`, which compares
     `_source_argument` with the semantic layer's
     `is_supported_semantic_aggregate_argument_expression` over each form
     to depth two. The same comparison over 10,935 seeded random forms of
     depth three and four found no difference. Of the 112 forgeries that
     rename `count`, `avg`, `min` or `max` of a `let:` value that reads a
     query parameter to each other aggregate on both targets, `load_bundle`
     refused 108 (PIE-R1004 `COMPILED_AGGREGATE_ARGUMENT` or
     `COMPILED_AGGREGATE_TYPE`, PIE-R1008 `COMPILED_AGGREGATE_SIGNATURE`),
     whose source forms check refuses with PIE-S2355 or which rename one
     admitted form into another, and loaded the four that rename `min` and
     `max` into each other, whose SQL equals what compile_query emits for
     them.

  The row holds: no forged bundle loaded with SQL other than
  compile_query's. Row 20 reads no JOIN fact, so C2b checks nothing of it
  again.
- **Row 22, `now()` and R2's statement time.** `now()` is a `Timestamp`
  that is never None, the start of the running statement in UTC without
  a time zone, one value per statement. An output whose whole value is
  `now()` carries the result contract's own meaning `statement_clock`,
  the fixed civil `Timestamp` meaning (UTC, no zone, microseconds, Arrow
  `timestamp[us]`), with a `Timestamp` source field's carrying rules; a
  computed expression over `now()` stays refused with PIE-R1004
  `MEANING_OUTPUT` (D77.42). An
  R2 generation is one statement for `now()`: `save_recoverable` reads
  the server's UTC statement time once, before its first page, and records
  it with the generation, and every page of that attempt and of each later
  `recover` binds that value as a parameter, compared with nothing fresh.
  - `now()`: `test_now_is_a_never_none_timestamp_in_select_items_and_where`
    of `tests/test_semantic_functions.py`,
    `test_now_is_one_value_per_statement_so_a_repeated_argument_keeps_it`
    of `tests/test_semantic_inline_functions.py`,
    `test_now_is_the_statement_start_in_utc_whatever_the_session_time_zone`
    of `tests/test_sql_postgres_expressions.py`,
    `test_now_is_the_utc_statement_start_with_microseconds` of
    `tests/test_sql_mysql_expressions.py`, and
    `tests/test_results_timestamp_uuid.py`
    (`test_now_outputs_carry_the_statement_clock_meaning`,
    `test_now_output_beside_a_source_timestamp_runs_with_its_own_meaning`,
    `test_now_and_source_outputs_keep_their_own_meanings`).
  - R2 and `relay_live`: `tests/test_jobs_recovery.py`
    (`test_a_now_generation_records_the_time_every_recovery_binds`,
    `test_every_recovery_reader_refuses_a_changed_statement_time`),
    `test_public_recover_binds_the_recorded_statement_time` of
    `tests/test_execution_recovery.py`,
    `test_an_attempt_reads_its_statement_time_once_where_now_is_read` of
    `tests/test_execution_refinement_jit.py`,
    `test_every_page_of_an_attempt_binds_its_one_statement_time` of
    `tests/test_execution_refinement_enumeration.py`,
    `test_r2_pages_bind_one_statement_clock_for_every_now_read` of
    `tests/test_execution_refinement.py`,
    `tests/test_project_r2_proposal.py` (`test_r2_reads_now_on_postgres`,
    `test_mysql_r2_refuses_now_in_its_place`) and
    `test_relay_runs_a_now_read_as_one_statement` of
    `tests/test_execution_api_live_relay.py`.

  The row holds, and C2b changes nothing here. R2's alpha clause, which
  p02api drafts in `docs/execution.md` and the compose review checks
  against this record, must keep the statement time on its fixed side,
  with the result contract: one UTC statement time per generation, read
  once by `save_recoverable` before the first page, recorded with the
  generation and bound by every page of that attempt and of each later
  `recover`, whatever snapshot it reads, so that `now()` keeps the
  meaning above. What the clause lets change must not include that
  value, when it is read or how a page binds it.

## P09 record

P09 ran in γ, on the batch that carries C2b, PFX and β, as docs, tests
and the release tools, and changed no product behaviour.

**The release notes' history** (ledger row 18, `ARCHIVED`; PL.40 D10).
The notes of `0.1.2` to `0.2.2`, every section of `docs/release-notes.md`
before the freeze, moved verbatim, with every heading and anchor, into
[the archive](../../release-notes-archive.md); all 287 of their anchors
keep their section. `docs/release-notes.md` keeps its title and a pointer,
so `0.2.3`'s section is its first. A script that the lane's evidence keeps
outside Git, and that can run again after a rebase, pointed each of the
150 links of the documentation to an archived anchor at the archive. The
release tools follow the layout: `release_notes.py assemble` refuses a
version that the archive holds, `release_prep.py fill` fills a section
that is the last of the notes and `audit` checks a link to the archive
against the archive, an anchor moved there kept when its section is, each
with a test of `tests/test_repo_release_notes_fragments.py`; `bump` leaves
the archive, like the notes, out of the lines it lists for review, and
`publish_release.py` reads only the new section and needs no change. A dry
run of `0.2.3`'s `migrate`, `assemble`, `fill` and `audit` on a copy of the
tree, offline and with no token, found no problem.

**Upgrade differences** (82-A4). The fragments that `0.2.3`'s notes
assemble state that a bundle from other code is refused with PIE-R1005 and
a saved job with PIE-R1009 by every call but `inspect_job`, with no
migration, provided every process that imported Pietto restarts after the
installed code changes (`82-p02-api-contracts`), and the README's status
says so beside the policy and the matrix.

**The external review** (PL.120 (9), M4, PL.130 (12)). The export held the
19 contract pages in full and the batch's diff against `bae16d65`, with a
reading note, scrubbed of local paths and CI run numbers; the owner's
answer to sending it was "确认发送（推荐）" (translated: "confirm sending
(recommended)"), at 15:56Z on 2026-12-03. Codex read it with read-only
access, with an addendum for the reference sink's `fcntl` repair, and
returned 37 findings, 24 high, 12 medium and 1 low. The lead's verifiers
reproduced each from the public behaviour it names, and all 37 are real
(stop point 8):

| Findings | Disposition |
| --- | --- |
| CX-01, CX-03, CX-05, CX-07, CX-08, CX-09, CX-23, CX-36 | Repaired in the batch's commits, each reviewed again by its skeptics before the batch was composed |
| CX-02 | Repaired in the batch: one grouped query's key choices are bounded at 16, past which the keys are a subset of the true ones and fail closed, and each input key's choices list first the image `main` gave it, by the first GROUP BY key that compares each of its fields, so that past 16 too the groups keep that key. A key that stands for none of the keys `main` gave is flagged an alternative: a grouping keeps every choice while those of its groups and of its input's keys number at most 64 (`GROUPED_KEY_CHOICES`), and a JOIN pairs every key of its two inputs while the pairs number at most 64 (`JOIN_ALTERNATIVE_PAIRS`); past either budget it drops the alternatives, which both verifiers read from their inputs' keys, so that every key `main` gives still holds and the choices never multiply over nested groupings or a chain of JOINs (RC-01, which the batch's review found). When WHERE or HAVING fixes every GROUP BY key, `main`'s key of all GROUP BY keys stays beside the empty key where the outputs select them all, so that a JOIN that NULL-extends the query, which drops the empty key, keeps it (R1-R1-1, which a recheck of the batch found) |
| CX-04 | Repaired before the freeze on the owner's answer (PL.134), outside γ: an `on` equality matches a key only where its comparison keeps the key side's distinctions, between two fields of one type but `Any`, an `Int` and a `Decimal`, or a `Date` and a `Timestamp`, which PL.134 (4) reads as keeping them; a `Float` against an `Int` or `Decimal` key, or an `Any` field against any field, another `Any` included, matches no key and fails closed (fragment `82-f10`) |
| CX-18, CX-21 | The owner's answers (PL.134 (2), (3)): a security repair is listed at the top of its release notes, an embargo delaying the listing until disclosure; a new option never makes ambiguous an abbreviation that CLI JSON v1 documents or that is unique in `0.2.3`, which a CLI contract test pins |
| CX-13, CX-14, CX-17, CX-19, CX-20, CX-22, CX-26, CX-27, CX-28 | The policy and the pages it governs, bounded to what the code does |
| CX-16, CX-25, CX-30 to CX-35 | The support matrix, restated from the pages it cites |
| CX-06, CX-10, CX-11, CX-12, CX-15, CX-24, CX-29 | Older contract text, rewritten from the behaviour the verifiers reproduced |
| CX-37 | A test: every interop function refuses a field nested beyond the admitted level |

Each repair of a real bug is reviewed once more (stop point 8): the
batch's code repairs by their skeptics, and γ's text and test repairs by
γ's batch audit. No finding is open at γ's seal.

CX-17's incorporation is the lead's ruling (IMPLEMENTATION_FREEDOM) on
PL.120 (6), taken as one sentence of the policy's
[Scope](../../spec/compatibility-policy-v1.md#scope) rather than a
freeze-ledger row: the contract pages incorporate, at `0.2.3`, the
sections of historical pages that they cite for a frozen surface and the
capability page's `check`, refused and BLOCKED cells that the support
matrix's refusals rely on, and the contract page governs where they
differ.

## Budget

Phase82's ledger P82 is `C79/F765/D17,050/S8` (PL.99 (5)), with PL.15's
raise at 80% and a stop at a ceiling. It opens at this Gate 1; the lead
books on it, from the lanes' own records, the use of P01's preparation,
the Gate 1 sheet's lanes and the three candidates of PL.124 (2). The
mapping below is the plan's median, rebound at Gate 0; it is a planning
figure for each position, not a cap, and S8 is one shared pool.

| Position | C | F | D |
| --- | ---: | ---: | ---: |
| P00 | 0 | 3 | 400 |
| P01 | 1 | 25 | 1,000 |
| P02 | 5 | 70 | 1,600 |
| P03 | 10 | 100 | 2,000 |
| P04 | 12 | 95 | 1,900 |
| P05 | 4 | 45 | 900 |
| P06 | 2 | 35 | 700 |
| P07 | 2 | 40 | 1,000 |
| P08 | 1 | 20 | 550 |
| P09 | 6 | 50 | 1,200 |
| P10 | 4 | 50 | 1,200 |
| Reserve: rebases and the review's repairs | 6 | 40 | 800 |
| **Total** | **53** | **573** | **13,250** |

PFX lies outside that ceiling, as the plan sets it: each item that its
owner authorizes adds its own figure, about `C2–5/F20–50/D600–1,500`, and
P10-L4's is booked from PL.120 (10). Phase82 runs no database on its
normal path; P10-L4's native run took one MySQL slot.

## Single writers and the other lines

The lead sets the order and a later arrival rebases. `grammar/Pietto.g4`
and `src/pietto/generated/` have one writer, α1, through the documented
generator only; `src/pietto/source_format.py` has one, α2;
`src/pietto/sql/mysql_expressions.py` is P10-L4's in the α batch.
`docs/language.md` goes α1, α2, P10-L4, then β's positions one at a
time and P10; `docs/editor-lsp.md` and `docs/spec/lsp-editor-facts-v1.md`
go α1, then P05, which also writes `docs/spec/diagnostics.md`. The
documentation's `pietto` blocks and `docs/release-notes.d/` follow α2's
rules once α2 is on `main`. `docs/execution.md`, `docs/project-package.md` and
`docs/interop.md` go P02, then P06. `scripts/release*.py` and
`tests/test_repo_release_notes_fragments.py` go P09. The extension
repository's `main` takes only α1's sync. `docs/decisions.md` has one
writer, the lead; `docs/roadmap.md`, `docs/status.md` and `AGENTS.md`
have one writer at a time at integration. C2b (JF) writes its own
files and lands after α and before the behaviour freeze;
`pyproject.toml`, `uv.lock`, `ci.yml` and `ci/workloads.toml` are not
Phase82's. The Rust sandbox and its temporary CI branches never write
`main` (PL.112, PL.124 (4)). Containers follow PL.14, with the engine
endpoint checked and `DOCKER_HOST` set explicitly before each dispatch;
one Gate 2 runs on the integration host at a time.

## Initiation-gate fields

| # | Field | Binding |
| ---: | --- | --- |
| 1 | Live authority | Gate 0 above: `5233358b` (tree `ba5b7e28`), equal to `origin/main` and `git ls-remote`, clean, with no Git operation, its natural CI and CI health as Gate 0 records them; the owner rows that the Gate 1 record cites, and PL.126; the freeze ledger's 31 rows. |
| 2 | Outcome | Each public promise ruled row by row, with a compatibility baseline that detects a breach; from the support matrix a user tells whether a cell is qualified, compile-only, alpha, not verified or unsupported; the freeze release is the Rust stage's byte reference (PL.109 (5)). Not new features or admissions (PL.58 (4)), new features on alpha surfaces, bundles across versions, or any release or tag; `0.3.0` carries only the parity switch (PL.117). |
| 3 | Semantic model | Live semantic analysis is the only authority, and adapters read facts only from the verified plan (PL.61); `docs/language.md` and the diagnostics reference; a grouped query keyed by its GROUP BY items (PL.113 (2), on `main` since C2a); Nullability v1 frozen (PL.69, PL.117); `fmt` normalized before it freezes (PL.101 (3)). |
| 4 | Identity | The freeze: one commit and tree with the contract pages that G6 lists (PL.120 (6)), no digest (the plan's A3), its record placed when P10 expands (lead). Code: the bytes of every installed Pietto and ANTLR `.py` file, refused across identities with PIE-R1005, an implementation detail in the contract (R6). Diagnostics: code, severity, location and locked order (PL.100 (ii)). Schema identifiers: G1's classes (PL.120 (3)). The extension's compatibility identity. The reference's anchor: the freeze release's wheel and sdist by their published SHA-256 values (R12). Forbidden shortcut: an unclassified non-underscore surface is not internal; it stays `PENDING`. |
| 5 | Construction states | The nine dispositions: `FREEZE_CURRENT`, `FIX_BEFORE_FREEZE` or `REMOVE_BEFORE_FREEZE`, `ADMITTED`, `EXPLICITLY_UNSUPPORTED`, `SUPPORT_MATRIX_ROW`, `KEPT_ALPHA`, `ARCHIVED`, `DEFERRED_TO_0_3_0`, and `PENDING_OWNER_DECISION` or `EVIDENCE_MISSING`; after PL.117, `DEFERRED_TO_0_3_0` holds only what the switch needs (PL.109 (7)'s retirements), and any other breaking item is deferred to the next breaking release after `0.3.0`, which the freeze record says (lead). A batch is a candidate, Gate 2 passed, pushed and naturally green; β stays a candidate; γ is legal only after "冻结". The behaviour freeze is reached when C2b, α, with α2's fallback if it is taken, and the PFX items are on `main`, C1 and C2a being there already (PL.116 (i)). |
| 6 | Proof posture | Asserted: the decision rows. Derived: P01's draft classes and routing keys. Observed: R11's draft depths on `90333319`, the inventory on `d2298193`, α1's corpus, α2's sweep and fuzz, P10-L4's native run, C2a's Gate 2. Verified: each batch's Gate 2 and natural CI. Unknown: R11 on the frozen tree; Gate 0's CI health, NOT_OBSERVED; what C2b changes. Disproven: none. |
| 7 | Layer ownership | P02 the public Python API and the policy page; P03 the grammar, the generated parser, `parser_api` and `source_migration`; P04 `source_format.py`; P05 the diagnostics and LSP documents; P06 interop and the result contracts; P07 the matrix page; P08 its audit record; P09 the release notes and `scripts/release*`; P10 the completion audit and `AGENTS.md`'s list; P10-L4 the MySQL expression renderer. |
| 8 | Dependency direction | Unchanged: `pietto.execution` imports `_project`, never the reverse; emitters re-decide no semantic fact; tests import no test modules. α1 reads header lines in the parser layer only; α2 reads the tree that `fmt` already parses and walks; the freeze lets no downstream layer re-decide semantics. |
| 9 | Versioning and migration | After the freeze, `0.2.x` makes compatible additions only (PL.100); a breaking item waits for `0.3.0` if the switch needs it, else for the next breaking release (PL.117); correctness and fail-open repairs excepted, public SQL item by item (PL.100 (iii), PL.120 (10)); no migration of bundles or jobs (PL.101 (1)); no release before the freeze release `0.2.3`, which Phase83 publishes (PL.124 (3), PL.127); no `0.2.x` window after `0.3.0` (PL.100 (ix)). The next breaking release's number is the owner's before `0.3.0` is approved (PL.117 (iv)). |
| 10 | Requirements vs capabilities | The matrix writes only cells with receipts; a CI skip or candidate code qualifies nothing; one set of accepted releases for each family, PostgreSQL 18.6, MySQL 8.4.12, DuckDB 2.0.1 and SQLite 3.53.1, a release added after requalification (PL.120 (4)); an extra's pin moves after requalification (PL.120 (5)); O1's hosted job is CI evidence of the cells it runs (G7). |
| 11 | Interchange | No new process or serialization boundary. The review's export: the contract pages' texts and their diff in a new directory, with no local path, credential or private data, read by Codex with read-only access (PL.120 (9)). The extension's one sync push (PL.101 (4) (b)). R1's argv, exit codes, bytes and files are the Rust stage's handoff. |
| 12 | Execution | No new execution route; no database container on the normal path; PFX takes one MySQL slot for a native run (PL.14, PL.120 (10)), and any other receipt needs its own authorization. |
| 13 | Resource lifecycle | Lanes create their candidate refs, worktrees and scratch, and the lead removes them; containers hold PL.14's slot locks and are removed after; the acquisition consolidation is reserved at the start and at the midpoint and done before the final audit-only boundary. |
| 14 | Security and trust | γ only after "冻结"; the extension's one push and at most one repair push, with no tag or Marketplace action; the review's export carries no credential, private key or host path, and Codex reads it read-only; the anchor pins the wheel's and sdist's bytes; CI health only with PL.07's read-only token; lanes never read `~/.config/pietto/`; the Rust stage's temporary branches are PL.121 (3)'s and PL.124 (4)'s, not Phase82's. |
| 15 | Algorithms | α1's reader of the opening header lines over the token list, its value set from the ATN's FIRST set (PL.126 (1) (a)); α2's gaps classified in the tree walk that `fmt` already makes, and L2 (PL.126 (2)); R11's probe by bisection with a subprocess recheck. |
| 16 | Complexity | R11's drafts on `90333319`, deepest accepted and shallowest refused: parentheses 97/98, a function call 88/89, `not` and a right-nested conditional 242/243, unary minus 323/324, an addition chain 450/451 in a single file and 492/493 in a project, LSP 1000/1001, a bundle 32/33, a TOML array 493/494 and an inline table 328/329; final values on the frozen tree; the depth limits are r19's question, not this Gate 1's. α1's reader and α2's gaps are linear in tokens. |
| 17 | Invalidation | A new baseline reruns P01's refresh, ledger count, identifiers, the sync script's readings and line numbers; R11 is measured again on Gate 0's head and on the frozen tree; the candidates' corpora run again on their rebased base, and α2 on α1's token stream; C2b checks row 19 and the B group again; the sandbox recaptures its baseline at γ and at `0.2.3` (PL.116 (iii), PL.119 (ii), PL.127). |
| 18 | Cache | None added; the inventory's data and the sandbox's baselines are observations, not authority; no digest file (AGENTS.md). |
| 19 | Concurrency | The single writers above; one Gate 2 at a time on the integration host; Stage 2's lanes run in the sandbox, yield first near the weekly limit and stop during a release's drain (PL.116, PL.119 (i)). |
| 20 | Diagnostics | Codes and locked orders freeze, texts may change (PL.100 (ii)); unlocked orders by M2, with those the corpus pins marked (R4); α1 keeps every PIE-P1000 hint and `migrate` output on well-formed input, while malformed header-like lines and the recovery at a file's start change as its fragment lists (PL.126 (1)); PIE-S2333's narrowing is listed in `0.2.3`'s notes with an example (PL.113 (1)); P10-L4 changes no diagnostic; R3 states the place of texts and JSON bytes in parity (β). |
| 21 | Inspection | Internal identifiers may change in any `0.2.x` (PL.99 (2), PL.120 (3)); `pietto.sql-emission-observation.v1` and `pietto.package-inspection.v1` are conformance aids, not contracts (R7); `check`, `explain` and LSP stay read-only. |
| 22 | UX | No new spelling, so the canonical-form and usability-row item is `NOT_APPLICABLE`: no spelling is admitted, since this Gate 1 is the cutoff (PL.58 (4)); owner, the first Gate 1 that admits a spelling. α1 lets the seven header words serve as names, a compatible opening; α2 writes the layout of existing spellings, and T′ leaves two spellings of some gaps (PL.126 (2) (b)); `fmt --check` is listed as breaking, and LSP formatting changes the same way. |
| 23 | Conformance | The two new pages, provisionally `docs/spec/compatibility-policy-v1.md` and `docs/spec/support-matrix-v1.md` (the plan's A1, bound when P02 and P07 expand); the contract pages of G6; each current contract's change clause; R1–R13 (PL.109 (6)), each placed in the [Ledger mapping](#ledger-mapping); owner tests and an installed-wheel consumer sample (A2). |
| 24 | Differential and fuzz | R1's corpus, anchored to the freeze release's results, lands in P10; 81-A's generators and seeds; the sandbox's DRAFT baseline is recaptured at γ and at `0.2.3`; the candidates' differentials run again on their rebased base. |
| 25 | Packaging | α1 changes the grammar and regenerates the parser through the documented generator, with the reproducibility and package checks; γ runs the package check and the installed-wheel consumer sample; the classifier stays `2 - Pre-Alpha` (PL.99 (7)); no new dependency. |
| 26 | Support matrix | Phase81's freeze inputs: Linux x86-64 on CPython 3.12, 3.13 and 3.14, with 3.14's extras, SQLite build, `save` and R2 only as measured; Windows x86-64 for the CLI and `pietto.compiler` on 3.12 and 3.13, directory output from 3.12.4, execution and extras not claimed; macOS and Linux aarch64 not claimed; the target releases of field 10; the Rust stage's four platforms are `0.3.0`'s (PL.109 (3)), not this matrix's. |
| 27 | Release | No release before the freeze release (PL.127); γ only after "冻结"; the freeze release `0.2.3` by Phase83 (PL.124 (3), PL.127); deprecations in the documentation only (PL.100 (viii)); no `0.2.x` window after `0.3.0` (PL.100 (ix)). If γ's natural CI fails, the freeze does not hold; a repair of tests or CI only carries the owner's word, and one that changes a contract needs it again; stop point 12 is the unfreeze rule. |
| 28 | Readiness and deferrals | Closed: 81-A, C1 with Phase81's audit, DEP, O1, T2, E4B, MC, and C2a with J2, PL.113's root fix, J3, the saved-job store's other rows and the R2 journey's count; every Gate 1 question (Gate 1 record); the CI health readings that Phase81's audit deferred to this Gate 1, NOT_OBSERVED ([Gate 0](#gate-0)). Deferred, each with its owner and latest point: C2b, JF's lane with the owner's class table, before the behaviour freeze; the bare PIE-S2104 of `round` of an unknown name, P05, before γ; the `STORE_BUSY` hand-off, the lead, before γ; rows 1h and 6b, P07, before γ; G5's two deferral rows, the lead's reading, then the owner if it is the owner's, by the midpoint; the extension's sync push, P03 under the lead, after α lands and by Phase83's publication, or just after it if its tests need the released core (PL.101 (4) (b)); the freeze record's place, the lead, when P10 expands; the next breaking release's number, the owner, before `0.3.0` is approved. |
| 29 | Slice route | P01; the α batch with this record, before C2b; β (P02, P03's refusal checks, P05–P08) beside it; the midpoint; PFX; the review's export and repairs (P09); γ with P09 and P10 after "冻结". Ready positions batch: one Gate 2, one push, one natural CI, one commit each. |
| 30 | Repair and stop | The budget above under PL.15, PFX outside it; the stop points above; a failed Gate 2 repaired and run again on the new tree; a failed natural CI kept and repaired in a new child, never rerun; failed runs and their evidence kept. |

The second round, `J V K L → Q`, is the [Acceptance](#acceptance), the
[Midpoint](#midpoint), the [Stop points](#stop-points), the
[Budget](#budget), the [Single writers](#single-writers-and-the-other-lines)
and the [Closure](#closure-and-handoff). Its Q check: each ledger row has a
position, and R1–R13 each have a place ([Ledger mapping](#ledger-mapping)); the locked
choices are the [Gate 1 record](#gate-1-record); the ledger's median sits
inside its ceiling with PFX outside it; the positions' dependencies point
only to earlier positions, batches on `main` or owner answers, and the
one chain to the freeze release (α, C2b, γ, `0.2.3`) has no cycle;
and safe execution is fields 12–14 with stop points 5 and 10.

## Closure and handoff

Phase82 closes with P10's completion audit after the phase-end
acquisition review. It records the planned and actual positions, rework
and its causes, the three acceptance layers and regression, the ledger's
use, where each untaken item went, the applicable CI health, the
acquisition review, the ten-slowest profile, Gate 2 durations and the
questions that changed a decision, and it holds the freeze record: the
contract pages, the matrix, the alpha clauses, the refusal list, the
extension's compatibility identity and the breaking queue, with the
freeze's commit and tree. The handoff gives Phase83 the freeze baseline
as its first comparison and the last public release as its second, with
the consumer sample and 82-A2's owner tests as its material, and
the freeze release `0.2.3` to publish under PL.124 (3) and PL.127; it
gives the Rust stage the R1 corpus and the freeze release's results on
it, with the two recaptures; and it tells Phases 84–89 which additions
the freeze leaves compatible.
