# Sub-phase 88A completion audit

This closes [88A](route.md) under PL.161 (6). Phase88 remains open.
The default is off. The `v1` option covers PostgreSQL 18.6 projects through
`emit-sql`, `compile_sql` and `compile_all_sql`.

## Evidence and repairs

- S1 verified the option, CLI and API agreement, usage and the rejection
  of unsupported targets. Twelve golden cases and three carry cases in
  the option comparison account for RG-P88A-01 through RG-P88A-15. A separate
  inspection of `pietto.compiler` sees two changed signatures under the
  existing RG-EXT-E3.
- S2 and S3 track the provenance of keys and functional dependencies
  through plan and compiled records. The default emission must succeed
  first. The checker independently reads each certificate and the
  verifier checks the emitted SQL. Unknown evidence preserves the authored
  form. Forged certificates fail closed. A resource overrun returns the
  original statement in full.
- S4 checks a top-level negated membership test. The extra reads must
  preserve NULL and empty-input behavior and cannot introduce an error
  on a path the original query could skip. Six division witnesses cover
  that risk. An independent review reproduced an undercount of generated
  nodes. Both the builder and verifier now charge the extra reads, tests
  and repeated operand. A field example taking 30 nodes before rewriting
  falls back at 40 and rewrites at 41.
- S5 removes DISTINCT only under a structural proof that holds in every
  state. Tests distinguish source declarations from structural evidence,
  including the effect of outer joins. A minimal key set can hide a wider
  proof. A missed rewrite in that case is conservative.
- PostgreSQL 18.6 gave equal row multisets on 100 seeds per rule. A
  separate integration check made 161 queries over 76 comparisons,
  including a single-file DISTINCT ordering and LIMIT control. These
  observations support correctness on the tested inputs. They give no
  general speed guarantee.
- S6 compared 340 inputs across the integration host and Teach. The text
  and JSON results agreed. The acquisition review merged repeated
  contract preparation and writes while keeping independent corruption,
  budget and backend witnesses.

The [joint validation and profile](../phase-84/completion-audit.md#integration-and-validation)
cover this phase on the same tree, wheel and natural CI run.

The transferred ledger lists D1,693 in completed entries, including D201
for the probes. Review entries V2 through V5 account for D289 of the
subtotal. The S3 second iteration has only a D172 checkpoint. V1 and V6
were still assigned at handoff and the V3 report has one extra command.
The records identify 101 test launches across the reported work and
three confirmed repair roots before the node undercount. The subtotal
excludes unreturned entries and subsequent integration work. No accurate
full-phase cost can be inferred from the test count.

## Lessons and handoff

Count the generated operations independently of rendering and check a
boundary on both sides. Repeated reads can change when an error becomes
observable even when the two result multisets agree on ordinary data.

- **88B.** Retain the provenance marker, certificate and independent check.
  The trigger remains a target that preserves the emitted join order with
  a measured benefit under its normal settings. The Phase89 predicate
  experiment does not establish that result. Return the trigger to the
  owner. Require a Gate 1 addendum before join search, R2 or R4. A caller's
  statistics snapshot may rank legal plans only, under Phase87's six laws.
- **88F.** The design note returns a single-collection projection to the
  owner for review. The proposed expansion has one row per element and
  zero for an empty or absent collection. Retaining parent rows would
  require an explicit left expansion. Multiplicity, naming and collisions
  need approval before implementation.
- Keep the [deferred rules](route.md#deferrals) with their named owners.
  The tentative Phase93 inherits the proof-law questions. Phase89 has
  the framework for its paper. Changing the default requires the owner
  to name the version.
