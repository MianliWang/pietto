# Phase88 route — sub-phase 88A, opt-in rewrites

The [roadmap](../../roadmap.md) assigns the compile-time optimizer to
Phase88. PL.161 (P88-1 A) separated the opt-in rewrites in this route
(88A), join-order search with a memo and a statistics snapshot (88B)
and automatic flattening (88F). The owner closed the 88F proposal on
December 14, 2026. 88B still needs a Gate 1 addendum. PL.105 limits
the compiler to a choice among equivalent forms of the authored query.
It never connects to, observes or executes a database, and it hints one
only where a MySQL statement pins, for its correctness alone, an optimizer
switch whose defect a recorded measurement shows.

## Gate 0

Integration starts from `main` at `b00496febb664d3fa96660d884528dd125fbd557`,
tree `da3db39c20f1513d75f95a4a49f24cf987e5c393`. The remote head matched.
Natural CI run `49067823080` passed. The integration checkout started
clean. The earlier Phase84 midpoint read run `48997922199` as WATCH with
insufficient evidence for a scheduling change. No new health observation
is inferred from a green run.

The batch uses [native validation](../../development.md#native-validation),
one acquisition review per line, one combined tree for Gate 2 and one
natural push run. The owner's December 13 instruction authorizes a
fast-forward after Gate 2 and excludes a release.

B6 (`b16e2234c..088dc1f1c`) moved four seams that the Gate 1 draft
cites: `project_sql_emission_cli.rs`, `compiler.rs`, `project_sql_plan.rs`
and `project_ir_relational_properties.rs`, by byte-identical performance
changes and E3's message. Each lane re-reads the lines it relies on at its
base and reports a changed fact; none reopens an answer.

## Gate 1 record

| Record | Binds |
| --- | --- |
| PL.161, P88-1 A | 88A: one option for PostgreSQL 18.6 project `emit-sql`, `compile_sql` and `compile_all_sql`; other dialects BLOCKED; rules R1 (a top-level `x not in r` over an uncorrelated `r` to a `NOT EXISTS` triple with two NULL guards; a correlated `r` keeps its form) and R3 (a `select distinct` over input already distinct to a plain SELECT); a certificate for each rewrite, rechecked by an independent check; 88B and 88F deferred with addenda due at 88A's completion audit |
| PL.161, P88-2 A | Premises only from structural facts that hold for any data (GROUP BY, DISTINCT, `limit` 0/1, global aggregates); declared `unique(...)` and declared non-null are unknown; upstream keys and FDs carry a provenance marker; one written lemma per rule, a certificate check per rewrite, the bounded BAG/NULL oracle and a PostgreSQL on/off differential; no new execution error, only fewer of those the authored statement may raise by plan |
| PL.161, P88-3 A | `--rewrite-rules {off,v1}` and the Python keyword `rewrite_rules`, default `off`, alpha; with `v1`, a VERIFIED text output gains one echo line and JSON is unchanged; other dialects get PIE-B1003 `rewrite_rules_not_admitted_on_target`; v1 is fixed and new rules go to `v2`; one `AGENTS.md` "Kept alpha" clause, the detail word and 15 register rows approved |
| PL.161, P88-4 A | Ledger P88A `C39/F235/D4,250/S6` under PL.15, the P0 probe and the spikes included |
| PL.161, P87-1 A | The ownership table: the statistics snapshot's format goes to 88B's addendum under Phase87's six laws; catalog constraints as evidence, declared facts as premises, foreign-key or inclusion dependencies and the chase go to Phase88 (what it does not take, to the tentative Phase93); see [Deferrals](#deferrals) |
| Lead (Gate 1 draft D11–D21) | No new crate: the marker in `pietto-project-core`, rewriter and check in `pietto-plan`, renderers and the verifier's rewritten-site role in `pietto-emit`; effect catalog v1 consulted only when on; a rejected certificate is an internal error, never a fallback; no egg, egglog or solver; default emission first, so a BLOCKED or INPUT_REJECTED default is the outcome unchanged; an over-limit rewrite keeps the authored statement; the observation schema files kept by hand (AGENTS.md, retired generator) |
| Lead (S0) | The typed rewrite marker stays in `pietto-project-core`. R1 uses three existence tests with no LIMIT in the right operand. F1 retains the existing key list until 88B. The text echo is `rewrite_rules: v1`. Each of the 15 usage changes has its own register row. |

## Scope

In: the option, its echo and refusals; the typed provenance marker
(internal); rewrite records, certificates and their check; the emission
verifier's rewritten-site role; effect catalog v1 (internal); R1 and R3
with their renderers, lemmas, cells and differential; the observation
schema files; the docs that field 23 names, the support-matrix rows, the
alpha lists and the release-note fragments.

Out: default-on (the owner names its version, PL.158 (3)); 88B and 88F;
R2 and R4; MySQL, DuckDB and SQLite (refused); single files;
`compile_query`, `execute()`, bundles, jobs, relay and R2 (the route);
declared facts as premises; any solver; any hint, session setting,
order-forcing spelling or CTE fence; a statistics input; a JSON echo; a
performance claim in public pages. Nothing new in PIE codes, crates,
dependencies or `Cargo.lock`.

## Slices

| Slice | Content | Crates | C/F/D/S share |
| --- | --- | --- | --- |
| S0 | Gate 0; the P0 and spike records; lane briefs fixing the marker type | lead | 1/10/120/0, plus D201 already used by P0 (70) and the spikes (131) |
| S1 | The option, the PIE-B1003 detail, the echo, usage and help texts with the 15 register rows, the docs skeleton and alpha lines | `pietto-emit`, `pietto-cli-core`, `pietto-native`, `src/pietto`, docs | 5/30/370/1 |
| S2 | The provenance marker on every output key and value FD; no default byte moves | `pietto-project-core`, `pietto-qbir` | 4/25/330/1 |
| S3 | Default emission first; record kinds, certificates and the independent check; the verifier's role; catalog v1; the over-limit rule; forbid tests; observation files; the oracle | `pietto-plan`, `pietto-project-core`, `pietto-emit`, `pietto-observe`, `tests` | 10/60/800/1 |
| S4 | R1: lemma, case, certificate, renderer, verifier extension, cells, differential | `pietto-plan`, `pietto-emit`, `tests` | 7/40/540/1 |
| Midpoint | Stop when S2, S3 and S4 are VERIFIED: S/H/L/K/Q, CI health, acquisition reserve | lead | from the lead's D70 |
| S5 | R3, in S4's shape, citing an every-state key | as S4 | 6/35/450/1 |
| S6 | Determinism campaign; acquisition consolidation; 88A's completion audit, closing 88A and not Phase88 | lead and a lane | 2/15/110 + lead 70/1 |
| Verification | One independent lane per slice (v1–v6); verify and mutate, never fix | lanes | D660 in all |
| Close | Batch audit, Gate 2, Gate 3, natural CI. This batch excludes a release. | lead | 4/20/350/0 |

S1, S2 and S3 run in parallel from `088dc1f1c`; S4 after S1 and S3; S5
after S2 and S3, beside S4, integrating after the midpoint; S6 after S4
and S5. Each slice is one commit in `landings/P88A/`.

## Acceptance

- **J1, option.** With `v1` on a PostgreSQL project with no rule site,
  JSON equals `off`'s byte for byte and text differs only by the echo
  line; `off` and an absent option give today's bytes; MySQL, DuckDB and
  SQLite give BLOCKED with the new detail at its fixed position; an
  unknown value gives the `usage` document, exit 2; a single file gives
  an unrecognized argument; the API returns the CLI's bytes and raises
  only `TypeError` and `UnicodeEncodeError`.
- **J2, each rule.** The listed form at each site whose premises hold
  and nowhere else; equal bags in the oracle and the PostgreSQL 18.6
  on/off differential; each nearest wrong form refuted; an Unknown
  premise keeps the authored form; a statement the default blocks
  returns the default's document; an over-limit rewrite keeps the
  authored statement.
- **J3, check.** Every mutated certificate is an internal error with
  nothing emitted; every mutated rewritten emission is refused by the
  emission verifier; forbid tests show no search and no provenance
  computation in the rewriter or the check.
- **J4, determinism and default.** Equal bytes under reversed iteration,
  another hash seed and two hosts. The option changes 15 help and usage
  cells (RG-P88A-01 through RG-P88A-15). The compiler module inspection
  also sees the two new keyword parameters (existing RG-EXT-E3).

## Stop points

Stop and report to the lead when: 88A moves any other corpus cell;
a rule needs a declared fact, an Unknown effect, a fact the upstream does
not supply, a new PIE code, a JOIN change, another target or a rule
outside R1 and R3; with `v1` a PostgreSQL BLOCKED or INPUT_REJECTED
document differs from `off`'s; the check would need to search; a byte
differs between determinism runs; a figure reaches its ceiling after
PL.15.

## Budget

P88A is `C39/F235/D4,250/S6` under PL.15 (P88-4 A); D counts one per
shell command (D76.17). Lanes D3,260 (slices 2,600, verification 660);
the lead's S0 D120, midpoint and audit D70, close D300 and release D50;
P0 and the spikes D201, already used; reserve D249 for amends past a
share, Gate 2 repairs and a second audit round. C, F and S follow the
slice shares above; the verification lanes book none.

## Join-order evidence for 88B

The December 2026 experiment used PostgreSQL 18.6 at default planner
settings. Each cell compared three legal orders on synthetic integer
inner joins for 15 rounds. Ratios use the median of paired planning plus
execution times. In the first 120 cells, putting the filtered input early
won all 540 rounds with 9, 11 or 12 inputs and 1% retention. At 90%
retention it lost on median time in five of the corresponding 36 cells.

The independent data test fixed a rule before timing 48 new chain cells.
Reverse a 9-, 11- or 12-input chain with a filter on its last input if
each table has at least 1,000 rows, the largest has at most twice the
smallest's count and each join column has at most 5% nulls and at least
95 distinct values per 100 non-null rows. Otherwise keep authored order.
All three orders preserved the output bags. Of the 36 selected cells,
23 were faster than authored order and nine took over 5% longer with at
least 12 losses in 15 rounds. This fails the required 80% win rate and
zero such regressions against each alternative.

Two unindexed nine-input cells had identical single-column histograms
and the same 25 result rows. Moving the filter onto a key with 160
matches on each side of the last edge changed the reverse-to-authored
time ratio from 0.716 to 4.396. Earlier joins remove those matches.
Seeing a different join tree therefore settles only part of the
question. Before proposing a selector, show how an explicit compiler
input distinguishes filter overlap and intermediate fan-out, then
repeat the comparison on independent data including stale estimates.
Keep authored order by default. No statistics interface is approved.

### Testing overlap and stale inputs

A further 72 PostgreSQL 18.6 cells compared authored order A, reversal C,
the same filter at both ends H and that filter on every input X. The
chains had 5, 9 or 11 inputs, two new seeds, four index layouts and three
key populations. All four output bags matched an independent calculation
before and after 15 paired rounds per cell. A win required a median
planning plus execution time ratio at most 0.95 and 12 or more wins.
A regression required at least 1.05 and 12 or more losses.

The selector used exact synthetic key frequencies. It required retention
at most 3%, a peak joined suffix at most 15% of the largest input and a
peak joined prefix at least half that input. With no indexes and at least
nine inputs it chose C. With all inputs indexed it chose
[X](../phase-89/route.md#propagating-a-key-filter). Otherwise it kept A.
Missing or known stale facts also kept A.

All four fresh C choices beat A, taking 0.554 to 0.626 times as long.
None beat H by the required margin. Reusing the narrow distribution for
the other populations selected eight more C cases, four of which regressed
against H. Reopen selection only with evidence that discriminates between
these legal alternatives and bounds the effect of stale inputs.

## Deferrals

| Item | Owner | Trigger | Latest point |
| --- | --- | --- | --- |
| 88B: join-order search, the per-call memo, the statistics snapshot (format under Phase87's six laws), the "best" page, non-authored join trees, R2 and R4 | Phase88, 88B (ledger P88B) | its Gate 1 addendum; a probe showing a target that keeps an emitted join order with a gain | addendum to the owner at 88A's completion audit, or back to the owner with its trigger |
| 88F, automatic flattening | Owner decision of December 14, 2026 | Closed. Keep collection expansion and the choice of JOIN explicit. | No implementation scheduled |
| Catalog constraints as compile-time evidence | Phase88, the sub-phase whose rule needs it (else the tentative Phase93) | a named rule needing a key the source cannot author | 88B's addendum, else Phase88's completion audit |
| Foreign-key or inclusion declarations and `AT_LEAST_ONE` coverage | as above | a rule that needs coverage | as above |
| Declared facts as premises | Phase88, a later rule-set version | the owner's answer on trust, or checked evidence reaching `emit-sql` | as above |
| A chase, SAT or SMT for premises (`NO_CURRENT_USE` in 88A) | the tentative Phase93, or the sub-phase whose rule needs it | a rule the key and FD closure cannot prove | that rule's addendum, else Phase93's Gate 1 |
| R1 over a correlated `r` (P0: no gain) | Phase88, a later rule-set version | a probe with a gain | Phase88's completion audit |
| R1 restricted to sites past PostgreSQL's hash_mem cliff | 88B | a statistics snapshot | 88B's addendum |
| A marker-aware key list (F1) | Phase88 | a named site that needs it, or 88B's R2 | 88B's addendum |
| D70.06's decorrelations, CSE, filter and LIMIT moves, set reassociation, outer-join reordering | Phase88 (a later version, or 88B) | a probe with a gain; laws with premises | Phase88's completion audit |
| v1 on MySQL, DuckDB and SQLite | each target's later Gate 1 | a two-database run | unscheduled; refused until then |
| Single files; `compile_query`, `execute()`, bundles, jobs, relay and R2 | the owner | the repeated plan checks measured; the option in compiled identity | the Gate 1 of the release that adds it |
| A JSON echo | the owner | a parallel schema version or an approved exception | unscheduled |
| Default-on | the owner | — | the owner names the version (PL.158 (3)) |
| Formal certification; persistent caches and memos | the tentative Phases 93 and 91 | — | their Gate 1 |

## Closure and handoff

S6's completion audit closes 88A only. It hands 88B the marker, the
certificate form and the verifier's role. The tentative Phase93 inherits
the law records. The 88B addendum and the default remain owner decisions.
Phase89 (paper, PL.161 P89-1 C) reads 88A's framework as its I88-1 to
I88-7 answers.
