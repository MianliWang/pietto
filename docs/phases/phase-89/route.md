# Phase89 route — exact predicate transfer, on paper and measured

Phase89 owns the Phase 89 row of the [roadmap](../../roadmap.md):
SQL-expressible physical strategies for the Phase88 optimizer, Yannakakis
semi-join reduction and exact predicate transfer. The owner chose paper and
measurement only
([PL.161](../../decisions.md#phases-84-to-89-and-the-external-review--owner-answers-2026-12-12)
(7), P89-1 = C): this route keeps TRANSFER's design
and its laws on paper, records the two measurements that decided the scope,
and states when each strategy may reopen. It adds no product code, test,
option value, diagnostic or corpus cell. Phase89 stays open (the lead's
ruling P89-1): row 89 stays future work, and each strategy comes back only
through a Gate 1 addendum under its [deferral row](#deferrals).

## Gate 0

Gate 0 binds the base of the batch this route rides, the first lane batch
after the `0.2.6` release commit and its post-release documentation,
Phase86's (the lead's ruling P89-1): `main` at
`b00496feb`, equal to origin, clean, with no Git operation, whose natural
exact-head CI `49067823080`, push/main attempt 1, passed all 43 jobs. CI
health: NOT_OBSERVED, since PL.07's read-only token is not on the host and
no lane reads health artifacts (lead ruling G9). It consumes the
[Phase90 completion audit](../phase-90/completion-audit.md)'s handoff
to Phases 84 to 89 and the
[PC and PC2 audit](../../package-compilation/completion-audit.md).

## Gate 1 record

| Id | Rule in this route | Where |
| --- | --- | --- |
| PL.161 (7), P89-1 = C | Paper and measurement only; no product code | All |
| PL.161 (7), P89-2 = A | The P89 ledger `C4/F25/D850/S0`, under PL.15; SP-1's and SP-2's commands book to it (D76.17) | [Budget](#budget) |
| PL.102; PL.105 | A compile-time optimizer only; an option that changes bytes needs its own Gate 1 | [TRANSFER](#transfer-kept-on-paper) |
| PL.158 (3) | No version for any default change until the owner names one | [Deferrals](#deferrals) |
| The lead's rulings P89-1, G9 | Phase89 stays open on paper, and its route rides the first lane batch after `0.2.6`; CI health is NOT_OBSERVED until PL.07's read-only token is on the host | All |

The lead's rulings of 2026-12-12 are working records outside Git; this
route binds what they decide for Phase89.

The lead's design readings of the Gate 1 draft (the admission bar, the
implicit-fence reading, declared keys that only steer) are part of the
paper below. They bind nothing until a Gate 1 opens TRANSFER, which asks
them again.

Not in Phase89 now: Phase88's option and rules; the value `v2`; any target,
route or region kind; FULL; the oracle extension and law tests of SP-2,
which no product behaviour would call (they stay in the owner-held records
and land with the slice that adds TRANSFER).

## TRANSFER, kept on paper

TRANSFER would be one rule of Phase88's closed rule set, shipped as the
rule-set value `v2` of Phase88's option on PostgreSQL project emission (the
routes that option reaches, and no other). Its design holds five
commitments:

1. **Compile-time positive conditions only.** A hop needs a copied filter
   on a plain source and a class predicate that the compiler can see.
2. **No statistics.** The compiler never reads a measurement or a
   database; measurement only decides which classes a Gate 1 admits.
3. **Declared keys steer, never prove.** A declared candidate key decides
   where TRANSFER applies (class T1), never whether it is sound. An
   undeclared key is unknown, not "not a key"; a wrong declaration can make
   SQL slower, never wrong.
4. **No hidden optimization fence.** Never `MATERIALIZED` or
   `NOT MATERIALIZED`, hints, settings, a second statement, or a CTE that a
   reducer makes referenced twice (PostgreSQL materializes it). Further hops
   nest `EXISTS` over plain sources.
5. **One value `v2`.** Off by default; option off and `v1` keep every byte;
   results, diagnostics, types, nullability and possible errors are
   promised equal, speed never.

**Form.** Each reduced input becomes one CTE unit with an explicit column
list, read by the authored JOIN unit in place of its producer. Its WHERE
adds a top-level `EXISTS (SELECT 1 FROM <plain source> WHERE <authored ON
equalities> AND <copied filters>)`; a second hop nests the next `EXISTS`
inside. Authored JOINs, their kinds and order, ON, WHERE, ORDER BY and
LIMIT stay as written.

**Region and graph.** A region is a maximal run of INNER JOINs whose ON
holds at least one mandatory equality of two exactly resolved field reads.
Its graph has the inputs as vertices and those authored equalities as
edges; ACYCLIC means a forest. Classes: **T1** one hop, the filtered side's
equality columns a declared candidate key; **T2** one hop otherwise; **T3**
two or more hops along the unique path of an ACYCLIC region through plain
sources.

### Laws

Phase64's record shape; evidence is paper plus SP-2's bounded oracle, and
finite cases only refute. σW is the block's WHERE; θ′ the top-level ON
equalities between Ri and S; f the WHERE conjuncts that read only S.

| Id | Law | Premises | Counterexample when a premise drops |
| --- | --- | --- | --- |
| L89-1 | σW(Q) = σW(Q[Ri := Ri ⋉θ′ σf(S)]), and for a nested k-hop reducer | P1-P10 | θ′ from inside an OR drops a row kept by the other branch; f copied across a later RIGHT or FULL JOIN that null-extends S, f not null-rejecting: 0 rows become 1; without σW on both sides the equation fails |
| L89-2 | R LEFT θ S = R LEFT θ (S ⋉θ R) | P1-P10; R never reduced | reducing R drops a row due NULL-extended |
| L89-3 | R SEMI θ S = R SEMI θ (S ⋉θ R), and for ANTI | P1-P10 | none; it gains nothing in SQL |
| L89-4 | Never reduce either side of FULL, a `not in` or an `in` read | negative | FULL: two NULL-extended rows lose one; `not in`: a NULL in S keeps the test UNKNOWN |
| L89-5 | Never reduce across LIMIT/OFFSET, a window, QUALIFY, an aggregate, DISTINCT, a set operation, `first`/`last`, Collect/Unnest | negative | `order by x limit 1` over ties read twice returns different rows |
| L89-6 | Reducers commute and are idempotent | P1-P10 | — |
| L89-7 | After the full reducer on an ACYCLIC region every kept row joins | ACYCLIC; authored equalities | a triangle has no full reducer; a join tree over a derived equality is none |

CROSS JOIN is P1's scope, not a law: it has no authored equality, so it
gets no reducer. T3's ACYCLIC premise asks for a unique path, not for
soundness: SP-2's 166,768 k-hop checks in cyclic regions found no
counterexample.

**Premises.** P1 only mandatory top-level authored ON equalities, rendered
with their own operator and types, no derived equality. P2 a reducer
re-evaluates only authored ON equalities, so adds no error. P3 copied
filters are top-level AND conjuncts on one plain source,
deterministic, free of side effects and `cannot_error` in
Phase88's effect catalog, free of placeholders (header parameters,
`bind-safe` literals), and either S is never null-extended in the block or
f is null-rejecting. P4 reducers only as top-level AND terms. P5 L89-5's
barriers and the region ends. P6 only plain sources inside a reducer. P7
`in`/`not in`, `any`/`not any`, correlated reads, the JOIN order and kinds
and ORDER BY untouched. P8 a reduced form whose flattened relation count
(inputs plus one per pulled-up `EXISTS` level) exceeds PostgreSQL's
collapse limits (8) or reaches its GEQO threshold (12) where the authored
one does not, or whose statement would exceed the emission contract's size
limits, keeps the authored form. P9 PostgreSQL project emission under `v2`
only. P10 errors as Phase88's answer reads them.

## Measurement record

**SP-1** (PostgreSQL 18.6, default planner, `work_mem` 4MB; S = 200,000
items, L = 20× S; nominal filters of 1% and 90%). Each ratio is the median
of 15 alternated paired rounds, reduced over authored (below 1 is faster).
Every reduced form returned the authored bag (count and digest).

| Class | Verdict | Evidence |
| --- | --- | --- |
| T1 | No gain, no loss | Plan-identical in all four cells (0.99-1.02): 18.6 turns the reducer on the unique key into an inner join and removes it as a self-join of the authored JOIN (`enable_self_join_elimination`) |
| T2 | Loses | 1.31-2.49, one more relation; the reduced form won 0 of 15 rounds in every cell |
| T3 | Loses | 1.29-3.39 (nested `EXISTS`, both levels pulled up as semi-joins, 5 relations for 3); 0 of 15 rounds won |
| T3 as a CTE chain (measured only) | No gain from materialization | at best equal (L, 1%: 1.01), otherwise 1.45-3.48; `NOT MATERIALIZED` plans as the nested form |
| FULL (recorded for 88B) | Sign is a data property | many-to-many chain with dangling rows 0.28-0.57 (15 of 15 won); PK-FK star 3.03-4.52 (0 won) |

On this data TRANSFER's forms gained only under an order the planner
keeps (`join_collapse_limit = 1`, standing in for a region past the
collapse limits) with a selective filter:
1% gave 0.11-0.46 against the authored form under that order, while 90%
lost 13-148%; no reduced form beat the authored form planned freely (p50).
The width is visible at compile time; the selectivity is data. Not
measured: other `work_mem`, FK columns without indexes, skewed or
correlated data, a real region past the limits or GEQO, self-join
elimination turned off (planned only), PostgreSQL 17 or older, a `Text`
filter, MySQL, DuckDB, SQLite, wall time with result transfer.

**SP-2** (the bounded BAG/NULL oracle extended to RIGHT, FULL, CROSS, SEMI
and ANTI, three-valued predicates, n-way blocks of up to 5 inputs and LIMIT
ties; 64 pinned seeds per campaign; 204 tests passed).

| Law | Result within the bounds |
| --- | --- |
| L89-1 | Confirmed on 1,377,093 TRANSFER programs (4,063,614 checks; 774,460 k-hop; 277,567 with S null-extended above); counterexamples (a), (b) and the equation without σW reproduced |
| L89-2, L89-3, L89-6 | Confirmed, 5,120,000 cases each; L89-2's "R never reduced" is needed |
| L89-4 | FULL and `not in` counterexamples reproduced; no CROSS counterexample (hence the CROSS sentence above) |
| L89-5 | LIMIT-ties counterexample reproduced; the other barriers not modelled |
| L89-7 | Confirmed on 576,732 acyclic cases; triangle and derived-equality counterexamples reproduced |

Not modelled: errors (P2, P10), placeholders, collation beyond one
case-folding domain, `Float`, derived inputs read twice beyond LIMIT ties,
P8's sizes. The raw evidence, harnesses and the oracle diff are owner-held
working records outside Git.

### Independent data check, December 2026

On PostgreSQL 18.6 with the default planner, a second experiment
compared synthetic integer queries for 15 rounds per cell, checking
the full output bags before and after timing. The primary measure was
the median paired ratio of planning plus execution time. SP-1 used
execution alone. A win required a ratio at most 0.95 and at least
12 faster rounds. A loss required at least 1.05 and 12 slower rounds.

For 32 nine-input chains and stars, consider authored order A, two-hop
TRANSFER X and a legal order C placing the filtered input early.
The data varied size, skew, indexes and filter retention. Each ratio
below is the median across cells. Win counts compare X to each baseline.

| Retention | Cells | X/A | Wins | C/A | X/C | Wins |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| About 2% | 16 | 0.756 | 16 | 0.415 | 1.768 | 4 |
| About 80% | 16 | 1.034 | 4 | 0.846 | 1.219 | 3 |

X can win against A beyond the collapse limit. The compiler still
lacks a reliable way to select it. On one 4,000-row star at high
retention, X/A moved from 0.710 without indexes to 1.284 with indexes.
The output was the same 3,072 rows. X read both additional inputs
in all 480 plans. Require an independently tested selection rule that
accounts for planning time and compares X with legal reordering as
well as A before proposing a product change.

Six further cells compared FULL with a three-input chain. With fan-out
14, changing the fraction of middle rows matching both sides from 1%
to 50% changed the total ratio from 0.832 to 1.145 despite identical
single-column frequencies. At fan-out 6 and 1% matching, execution
alone improved to 0.769 but the total rose to 1.178. Revisit FULL
only with evidence for joint matches and the cost of shared CTEs.
These data checks leave the deferrals and the public option unchanged.

### Propagating a key filter

In the [72-cell chain comparison](../phase-88/route.md#testing-overlap-and-stale-inputs),
placing the last input's integer range filter on every input (X) beat
authored SQL in 15 cells and regressed in 56. With fresh facts the
selector chose X six times. It beat both authored and reversed order in
all six and the two-end filter in five. The ratios to authored SQL
ranged from 0.355 to 0.775.

Undetected changes in key frequencies added 12 choices, six slower than
authored SQL. Separately, assuming every index still existed added 18
choices, 16 slower, with a worst ratio of 33.039. The measured gain
depends on index availability as well as overlap. Revisit this narrower
rule with independently validated index and distribution evidence before
offering it. The compiler makes no database observations.

## Deferrals

"The optimizer-default Gate 1" is the Gate 1 of the release that turns the
optimizer on by default; PL.158 (3) leaves its version to the owner.

| Item | Owner | Opening condition | Latest point |
| --- | --- | --- | --- |
| TRANSFER on PostgreSQL (the draft's A) | Phase89, by a Gate 1 addendum | Phase88's 88A core on `main` (option, rewrite records, certificate check, effect catalog); and an SP-1 rerun on the same protocol shows a class with a measured win whose predicate the compiler can see, or the owner admits on proof of equivalence alone. Rerun when 88B's Gate 1 lands a snapshot (a class "past the collapse limits under a selective filter") or when the matrix's PostgreSQL version moves | the optimizer-default Gate 1 |
| TRANSFER's further reach (the draft's B): MySQL, DuckDB, SQLite; the null-supplying side of LEFT; cyclic multi-hop; derived equalities | Phase89 B, otherwise the owner | TRANSFER open on PostgreSQL; Phase88's option opened on that target; MySQL after a two-database qualification with `Float` and wide `Text` keys excluded or qualified; DuckDB and SQLite after a measured win over their runtime join filters, with `EXISTS` and CTE nodes in their adapters; an authored-order path tie-break; a transitivity law per target and comparison domain | the optimizer-default Gate 1 |
| FULL, Yannakakis' full reducer | Phase89, by an addendum once 88B exists | 88B's snapshot and cost model estimate fan-out and dangling fractions; the owner rules on the implicit fences of FULL's shared units; L89-7, the forest check and SP-1's FULL record carried | 88B's Gate 1 addendum |
| AGM and worst-case output bounds | Phase88's 88B cost model | a statistics snapshot | 88B's Gate 1 addendum |
| Filters on, and hops through, derived inputs | Phase89, a later rule-set version | a law for evaluation-independent producers (P6) and a reference-count rule | the optimizer-default Gate 1 |
| A report of the rules applied | the owner | a named consumer and a parallel schema version | the optimizer-default Gate 1 |
| Formal certification of L89-1 to L89-7 | tentative Phase93 | Phase93 opened | Phase93's Gate 1 |
| WCOJ, Free Join, Bloom or min-max transfer, factorized execution, backend join and materialization strategies | NO_CURRENT_USE | an execution engine or hints, which `AGENTS.md` excludes | none |

AGM and worst-case output bounds belong to Phase88's 88B cost model, under
their row above.

## Slices and acceptance

| Slice | Content | Share C/F/D/S |
| --- | --- | --- |
| S0 | Gate 0, status's Next sentence and the lane briefs (lead) | 1/5/200/0 |
| S1 | SP-1 and SP-2 (run before the answers) and this route: the paper, the measurement record, the deferral rows; roadmap row 89 links here | 2/15/550/0 |
| Close | Verification, the batch audit's share, repairs | 1/5/100/0 |

| Id | True | Present | Connected |
| --- | --- | --- | --- |
| 89-A1 | The paper states TRANSFER's five commitments, the laws with counterexamples and the premises, and SP-2's corrections | This route | Each law cites SP-2's result |
| 89-A2 | Every measured number equals its record, and no sentence claims more than chosen data on PostgreSQL 18.6 | This route; the owner-held records | Independent verification |
| 89-A3 | Each deferred strategy has an owner, an opening condition and a latest point | [Deferrals](#deferrals) | Roadmap row 89 links here |
| 89-A4 | Nothing else moves | This commit's diff: this route, roadmap row 89's link and status's Phase89 sentence | The batch's Gate 2 and natural CI |

The slice rides any batch as one docs-only commit; it moves no corpus cell
and needs no release note.

## Budget

| Item | C | F | D | S |
| --- | ---: | ---: | ---: | ---: |
| Ledger (PL.161 (7)) | 4 | 25 | 850 | 0 |
| SP-1, SP-2 (spent) | 0 | 7 | 79 | 0 |

The lanes booked D66 (p89-s1) and D32 (p89-v1) in the sandbox's lane table;
no PL.15 raise. Later work books at its own close.
