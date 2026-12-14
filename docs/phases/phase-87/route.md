# Phase87 route — declared-key verification on the PostgreSQL and MySQL premises

Phase87 owns the Phase 87 row of the roadmap ("catalog, constraints,
statistics, runtime data quality, chase"). It builds the one item already
decided, PL.101 (6) as PL.109 (8), PL.117 and PL.152 (2) revise it: a
switch, off by default, that verifies declared keys on the PostgreSQL and
MySQL deployment premises. It rules on the rest of the row and gives each
subject one owner. It adds no PIE code, `Outcome` or JSON member, source
spelling, crate, dependency or `Cargo.lock` change, and no compile-side
change: `check`, `emit-sql`, `compile_sql`, `compile_query`, explain and
the LSP keep their bytes. With the switch off, server statements,
results and rendered errors stay unchanged. The three API inspection
differences are listed under [Acceptance](#acceptance).

The Gate 1 draft, the owner's sheet, the S0 spike and probe records and the
lane records are owner-held working records outside Git; this route binds
what they decide for Phase87.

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

## Gate 1 record

The owner answered the consolidated sheet at 2026-12-12T22:05:29Z: "先全部
按推荐来吧" (translated: "For now, go with all the recommendations."),
which PL.161 records.

| Id | Rule in this route |
| --- | --- |
| PL.161, P87-1 A | Scope: the switch on `postgres_rows`, `postgres_adbc` and `mysql_rows`, the rulings below and the [owner table](#one-owner-per-subject) |
| PL.161, P87-2 A | The switch's design ([Design](#design)) |
| PL.161, P87-3 A | Ledger P87 `C20/F120/D2,400/S3` under PL.15 |
| PL.161, P88-2 A | Phase88's rewrites rest on structural facts only, so no rule rests on the switch and Q2's default-on cost holds |
| D78.14 (6); D79.24 | The trigger and "every declared key", as on `sqlite_file` and `duckdb_arrow` |
| PL.61; PL.105; PL.150 | Keys only from the verified request; no compile-side change; off preserves server statements, results and rendered errors |
| P87.01 onward (lead) | The lead's readings: one reader over compiled records, nothing shared with `sqlite_file`; the scan as the last step of `_open`; messages without values; the slice split below; ER 3024's code; `SQL_BIG_RESULT` |

## Design

- `verify_keys: bool = False`, keyword-only, on `PostgresDeploymentPremise`
  and `MySQLDeploymentPremise`; a value that is not exactly `bool` is
  PIE-R1002 before any connection; `repr` unchanged while off.
- With it on, an `execute()` attempt of a statement that joins sources and
  aggregates (an aggregate window over JOIN rows counts) checks every
  declared `unique(...)` key of each source it reads, read from the
  verified compiled request's `source_unique` records through their
  minimal frontier, one pair per (relation, key) in source then key order.
- Each pair is one `GROUP BY ... HAVING count(*) > 1 LIMIT 1` scan under
  Pietto's `==` (`IS NOT NULL` per field; byte collation on `Text`; on
  MySQL `CASE WHEN d = 0 THEN 0e0 ELSE d END` on `Float` and
  `MAX_EXECUTION_TIME`), on the attempt's own connection inside its READ
  ONLY transaction, as the last step of opening, before any statement or
  batch.
- A duplicate is PIE-R2007 `POSTGRES_SOURCE_UNIQUE` or
  `MYSQL_SOURCE_UNIQUE`, naming the physical relation and columns through
  `Failure.relation` and `Failure.key_fields`, never a value. A
  bound, cancel or server error fails the attempt with its existing code;
  a key is never skipped.
- `save`, `save_recoverable`, `recover` and `relay_live` refuse a premise
  with the switch on: PIE-R1002 `PREMISE_VERIFY_KEYS`, before any effect.
- `Outcome.premise_compliance` stays `NOT_INDEPENDENTLY_VERIFIED`. The
  observation is never cached, stored or promoted to compiled evidence.

## Slices and order

| Slice | Delivers | Owner | Depends on |
| --- | --- | --- | --- |
| S0 | Gate 0; the hook spike and probes P1-P4 (done 2026-12-12, D116); lane briefs; this route and the P87 rows | lead | PL.161 |
| S1 | The PostgreSQL switch, the reader, the scans on both PostgreSQL routes, the alpha-call refusal, the PostgreSQL docs and J4; fragment `87-s01` | lane p87-s1, verified by p87-v1 | S0 |
| S2 | The MySQL switch and scan, its refusal and docs; fragment `87-s02` | lane p87-s2, verified by p87-v2 | S1 |
| Midpoint | S1 and S2 verified: stop points, CI health, acquisition consolidation | lead | S1, S2 |
| S4 | `docs/capabilities.md`, the support-matrix cells, the roadmap rows (freeze-ledger release, row 87's rulings, the owner table, Phase88's inputs); the completion audit and handoff | lead | midpoint |
| Close | One batch-audit round (a second only after a medium finding); Gate 2 with the server cells; Gate 3; natural CI; no release in this batch under the owner's December 13 instruction | lead | S4 |

The draft's S3 is split by lesson 82-1: each behaviour's docs and the
alpha-call refusal ride in the slice that changes it, so no commit accepts
a switch that it ignores; the shared pages go to S4. One batch,
`landings/P87`, each slice one commit.

## Acceptance

| Id | True | Present | Connected |
| --- | --- | --- | --- |
| J1 off | Absent or `False`, each route sends today's statements (PostgreSQL statement log, MySQL general log); results, `Outcome`, errors, `repr` unchanged; only the three API inspection cells in `RG-P87-1` change against `0.2.3` | Existing tests plus one off-cell per engine | `docs/execution.md`: off by default, today's bytes |
| J2 on | A joined aggregation over a source with a duplicate under a declared key, one the statement does not read included, is PIE-R2007 before any batch on all three routes; the draft's distinguishing cells (NULL keys, `'a'`/`'A'`, `'a'`/`'a '`, `-0.0`/`0.0`, the trigger, aggregate windows, views, one scan per relation, the frontier, order against guards and admissions, MySQL's wide-`Text`-plus-`Float` shapes, both isolation levels); the cross-route cell equals `sqlite_file`'s pairs and trigger; an in-process `==` reference agrees; a scan past the bound ends with its code | `pietto-exec` tests; live cells in `key_verification.rs` | `docs/execution.md`, `diagnostics.md`, the narrowed `language.md` sentences, fragments |
| J3 refusals | The four alpha calls refuse before any effect; a non-`bool` is PIE-R1002 before any connection | The save, relay and errors owners | The saved-result sentence |
| J4 example | A two-table joined `sum` over a source with one duplicate key counts a row twice off and is refused on | J2's live cell | Linked from the premise bullets |

The owner clarified P87-2 on December 13. `RG-P87-1` records the
three inspection differences for the two premises and `Failure`, including
the list of attributes visible on a failed DuckDB attempt. Phase87 changes
no execution result on SQLite or DuckDB. With the switch off, server
records and logs must equal the `0.2.3` oracle's.

## Stop points

1. Phase87 changes a compile output or a corpus cell outside `RG-P87-1`.
2. A route would check fewer than all declared keys, or a declared key is
   missing from the compiled records' frontier.
3. A compile crate, a catalog read, a PIE code, a spelling or any further
   member beyond the approved switch and the two optional `Failure`
   fields is needed.
4. A key type that a documented example uses would be refused, or a probe
   refutes an equality the design assumes.
5. An alpha call needs the switch instead of refusing it.
6. A ledger figure reaches 80% (PL.15 raise, reported) or a ceiling (stop).
7. The owner revises the clarified scope, or Phase88's or Phase89's Gate 1 takes a
   rewrite posture that rests on the switch (Q2 is asked again).

## Budget

P87 is `C20/F120/D2,400/S3` under PL.15. Shares are planning figures, not
caps; the lead books C, F, D and S per lane and its own commands under S0,
S4 and Close.

| Position | C | F | D | S |
| --- | ---: | ---: | ---: | ---: |
| S0 (spike D116 booked) | 2 | 10 | 250 | 0 |
| S1 | 8 | 48 | 950 | 1 |
| S1 verification | 1 | 10 | 160 | 0 |
| S2 | 4 | 24 | 400 | 1 |
| S2 verification | 1 | 6 | 110 | 0 |
| S4 | 1 | 6 | 150 | 0 |
| Close (audit, Gate 2, Gate 3, CI, release) | 2 | 8 | 220 | 1 |
| Reserve (repairs, a second audit round, one more Gate 2) | 1 | 8 | 160 | 0 |
| **Total** | **20** | **120** | **2,400** | **3** |

The Gate 0 estimate is C13/F90/D1,600/S1. The switch's PostgreSQL and
MySQL server checks run under separate engine slots in Gate 2.

## Deferrals

Every `0.3.0` latest point has no calendar bound while releases stay
`0.2.x` (PL.158 (3)).

| Item | Owner | Precondition | Latest point |
| --- | --- | --- | --- |
| The switch's default turned on | the owner | the owner names the breaking release | that release's Gate 1 |
| The switch in `save`, `save_recoverable`, `recover`, `relay_live` | the later execution and recovery owner | a named user of saved, relay or R2 runs with checked keys | the Gate 1 that turns the default on |
| Catalog shortcut (a qualifying unique index passes without a scan) | the owner | a named user whose source hits the statement bound | the Gate 1 that turns the default on |
| `NULLS NOT DISTINCT`, partial unique keys, keys on tables and queries | the owner (new spelling) | a named use case | `0.3.0`'s Gate 1 |
| Runtime data quality beyond keys (domains, nullability, finite `Float`, `check(...)`) | the owner | a named user, or a wrong result from a broken domain premise | `0.3.0`'s Gate 1 |
| Profiling, discovery and suggestions (`UNVERIFIED_HINT` until promoted) | tentative Phase104 | Phase104 opens | its Gate 1 |
| Which declared keys a statement relies on, as output | the owner | a named consumer and a parallel schema version | `0.3.0`'s Gate 1 |
| Known limitation: a GROUP BY that fixes only part of a declared composite key (`unique(order_id, product_id)`, `group by order_id`) is refused by the fan-out rule in both modes though sound (`docs/language.md`, composite-key note) | the owner; tentative Phase93 under the owner table's FD and chase row | a named user, or a reported refusal | `0.3.0`'s Gate 1 |
| The offline contract draft generator (E14) | the owner | the owner asks for it | not taken (PL.161: P87-1 A without it) |

## One owner per subject

| Subject | Owner | Latest point |
| --- | --- | --- |
| The switch | Phase87 | this batch |
| Statistics snapshot: format, producer, identity, trust, use | Phase88, 88B's own addendum, under the six laws below | 88B's addendum, at the latest Phase89's Gate 1 |
| Catalog constraints as evidence; declared facts as rewrite premises; foreign-key and inclusion declarations with coverage; the chase | Phase88's Gate 1; tentative Phase93 for what it does not take; no chase now (`NO_CURRENT_USE`) | Phase88's Gate 1 |
| dbt data tests from declared facts, every kind | the export line (Phase84) | Phase84's completion audit |

The statistics laws handed to 88B: (1) an explicit caller-supplied input,
never captured by the compiler; (2) never authority (`n_distinct = -1` is
not a key); (3) the same bytes give the same SQL; (4) keyed by name, never
by attribute number or OID; (5) versioned and validated fail-closed;
(6) counts before values, values only by the owner's decision.

## Closure and handoff

The completion audit records the ledger's actuals, PL.115's review cost,
CI health at closeout and the lessons. Handoff: to Phase88 the six laws
and the owner table's rows; to the owner's breaking release the default
and the alpha calls; to the export line the switch's scan as the
reference shape of a key test (rows are violations, Pietto's NULL policy
and `==`).
