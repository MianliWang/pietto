# Phase87 completion audit

## Scope and baseline

The [route](route.md) assigns Phase87 the opt-in check of declared keys on
`postgres_rows`, `postgres_adbc` and `mysql_rows` (PL.161 (5)). Integration
started at `b00496febb664d3fa96660d884528dd125fbd557`, tree
`da3db39c20f1513d75f95a4a49f24cf987e5c393`. Natural push run
`49067823080` passed there. The owner excluded a release from this batch.

The PostgreSQL and MySQL checks landed in `15165db57` and `3c7d28927`.
The structured failure names are in `141d46c36`. No release number is
assigned by this audit.

S0 established the transaction hook and checked the grouping assumptions.
S1 added the shared reader of the verified request and both PostgreSQL
routes. S2 added the MySQL scan. Each slice carries the refusals and
documentation for its own premise. The shared pages cover
[execution](../../execution.md#declared-key-verification),
[diagnostics](../../spec/diagnostics.md),
[capabilities](../../capabilities.md) and the
[support matrix](../../spec/support-matrix-v1.md).

## Acceptance

These are focused observations from development. The batch record below
covers the regression corpus and publication.

| Route check | Observation |
| --- | --- |
| J1, default off | Both deployment premises accept a keyword-only Boolean and default to `False`. The off path retains the previous representation. PostgreSQL recorded no key scan on any off attempt. In 32 pairs where both attempts succeeded, the statement sequences matched after removing the new scans and their corresponding timeout adjustments. The MySQL test compared the general log for each session. |
| J2, enabled | A JOIN and an aggregate or aggregate window may occur in different blocks. Tests distinguish each trigger from a JOIN alone, an aggregate alone and a ranking window. The verified `source_unique` records cover unread keys and the minimal key set. A key on `id` covers one on `(id, region)`. A repeated reference to one relation does not duplicate its scan. The cross-route test compares the PostgreSQL and SQLite choices. |
| J3, refusal | A non-Boolean reaches PIE-R1002 before connection. With verification on, `save`, `save_recoverable`, `recover` and `relay_live` refuse with PIE-R1002 `PREMISE_VERIFY_KEYS` before effects. The save test also uses an unopened workspace to detect an early access. |
| J4, example | Both PostgreSQL transports returned `north\|10` and `south\|7` with verification off. The duplicate customer row doubled the north total. Both refused at open with verification on, before the first batch. |

The checks run last during opening, after admissions, on the attempt's own
connection and read-only transaction. The first duplicate stops the attempt
with PIE-R2007 and the route's fixed `POSTGRES_SOURCE_UNIQUE` or
`MYSQL_SOURCE_UNIQUE` detail. The public failure carries no key values.
`Outcome.premise_compliance` remains `NOT_INDEPENDENTLY_VERIFIED`. A scan
produces no reusable evidence for compilation, rewrites or later attempts.

The owner required optional structured names on December 13. On the
first duplicate, `relation` holds the physical namespace and relation
as a pair, and `key_fields` holds the physical columns in scan order.
The two fields stay out of text and repr. In the three Rust owners,
42 of 218 attempts returned these identifiers. The other 176 returned
none. On CPython 3.13.13, 18 live calls across the three routes
checked compiled and reloaded queries, compound physical names, NULLs,
zero delivered rows, default behavior and independence of a new outcome
from a mutated exception. RG-P87-1 records two changes to inspection of values and one
change to the execution module description.

## Service evidence and limits

The consolidated Rust test binary passed its six offline tests. The two
live tests normally require explicit selection. Each ran separately on a
fresh, pinned service with a local engine slot. The counts below include
expected refusals. Repeated development runs are counted once.

| Service | Observed attempts |
| --- | --- |
| PostgreSQL 18.6 | 118 attempts and 124 scans. Each transport had 43 successes, 11 duplicate refusals, four source qualification refusals and one deadline. |
| MySQL 8.4.12 | 48 off/on pairs and four time or locking checks, 100 attempts in all. All off attempts succeeded. With verification on, 28 succeeded and 20 found a duplicate. |

The in-process equality reference excludes a key containing NULL, compares
text by bytes and treats both signs of zero alike. Additional PostgreSQL
probes showed the effect of column privileges. SQLSTATE 42501 appeared on
the first read with verification off and at open with it on. Two NaNs
also produced a duplicate under PostgreSQL grouping.

The MySQL signed-zero probe covered 24 key shapes in four temporary-table
and sorting configurations. All 96 checks with the approved `CASE` matched
the reference. Raw grouping missed 46 duplicates. Adding `0e0` passed
the numerical probe as well, so the SQL test independently checks the
approved expression. The server limit fired after 10.064 seconds under a
30-second attempt budget. A two-second attempt ended after 2.016 seconds
with a disconnected driver. A separate attempt saw 3024 at the deadline.
The route distinguishes scan limit PIE-R3002 from attempt deadline
PIE-R3001. Under serializable isolation a competing writer reached lock
timeout 1205. It succeeded under stable isolation.

## Review and acquisition

The review checked source and key identity, the verified request boundary,
timing relative to the transaction, fixed failure details and use of the
existing drivers. The switch introduces no crate, dependency, lockfile,
unsafe code, catalog shortcut or extra compilation step. The initial
Python refusal fixture shadowed its route variable. The MySQL variant also
lacked the query's required parameters. Correcting both let the tests
reach the intended premise check. All 53 focused execution API tests
passed on the installed wheel. The two refusal cases passed again after
the shared fixture was simplified.

Seven isolated mutations failed their controls as intended. They removed
the signed-zero normalization, substituted addition on a wide key,
removed text collation, removed the server limit, moved the scan before
the transaction, changed the classification of 3024 or skipped the MySQL
save refusal. An eighth mutation omitted normalization on a single-column
Float key. The live MySQL MEMORY case exposed the missed duplicate.

Preparation now shares a compiled template across checks of the same
project and query. PostgreSQL's main matrix fell from 28 template builds
to 14. MySQL's fell from 48 to 16 across 24 combinations of query, data
and session setting. The offline switch test saved one more build. In all,
this removed 47 compilations and 22 project writes. The independent
reference, fresh attempts and transactions, server logs, driver probes,
admission order and isolation witnesses remain separate.

The consolidated offline, PostgreSQL and MySQL tests took 4.46, 23.76
and 41.59 seconds respectively on the development host. The additional
PostgreSQL probe took 3.31 seconds. Those are test times only. Parallel
work and compilation preclude deriving review effort from their sum.

## Budget and integration

The route sets P87 at `C20/F120/D2,400/S3` under PL.15. The recovered
lane ledger records D116 for S0 and D262 for S1. The S1 iterations report
F3, F13 and F5. These are partial bookings. The interrupted verification
and MySQL lanes have no final booking in that ledger.

The remaining command and review costs cannot be reconstructed from
the partial handoff. No increase is recorded. The review above covers
the implementation and the [handoff](#handoff) retains deferred work.

The [joint validation and profile](../phase-84/completion-audit.md#integration-and-validation)
cover this phase on the same tree, wheel and natural CI run.

## Lessons

An SQL shape and its data-level effect need separate witnesses when two
expressions agree on all sampled inputs. A deadline case also needs the
attempt clock and the exception site. MySQL can report the same error
number for a statement limit and an attempt that has already expired.

## Handoff

- Phase88B owns the statistics snapshot under the
  [six laws](route.md#one-owner-per-subject). The caller supplies it
  explicitly. The compiler never captures it. It cannot establish
  legality, proofs, types, nullability or diagnostics. Identical inputs
  give identical SQL. Names identify facts. The format must be versioned
  and reject invalid inputs. Counts come first and values require a
  separate owner decision.
- Phase88 owns any rule that needs catalog constraints, declared facts,
  foreign keys or inclusion evidence. Tentative Phase93 receives the
  remaining cases, including the chase. The switch supplies no premise to
  88A. The composite-key grouping limitation remains in the
  [deferrals](route.md#deferrals).
- Phase87 hands the semantics of dbt tests to the export line. Phase84
  returns the decision on their scope to the owner under EQ4 A.
  A key test returns violating rows
  under Pietto equality and excludes rows with a NULL key component.
- The owner decides any change of default at the corresponding breaking
  release's Gate 1. The execution and recovery owner retains the four
  alpha calls and their current refusals until a named use case warrants
  a decision.
