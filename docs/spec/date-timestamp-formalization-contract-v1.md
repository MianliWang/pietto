# Date / Timestamp Formalization Contract v1

## Reading this contract with current source

Current examples of temporal predicates use `None`, scalar `let`, `having`
and inclusive chains rather than retired source keywords. These spelling
changes add no conversion, timezone or backend guarantee. The temporal
physical-source meaning introduced after this Phase 30 record is documented in
[Timestamp and UUID source meaning](../language.md#timestamp-and-uuid-source-meaning);
its exact source qualification and target limits remain required. Builtin names
alone do not supply those physical facts.

The phase status, pinned baselines, decisions, delivery gates and later-slice
handoffs below are retained historical records. They do not select a source
syntax or a new release version. Current source defaults to the
[modern language](../language.md); `pietto NUMBER` remains metadata. Retired
spelling is read only for diagnostics/migration, and
[`pietto migrate`](../language.md#migrating-old-source) writes a complete result
or a manual-refusal diagnostic without editing the input. Exact diagnostic,
SQL, JSON and internal enum/opcode spellings remain unchanged.


## Status

Phase 30 Slice 5 is complete as Date / Timestamp formalization contract,
static audit, and status work only.

This contract defines the current v0.2 Date and Timestamp scalar boundary for
Pietto compile-time scalar names, temporal trait vocabulary, frozen direct-field
extrema aggregate behavior, current generic comparison posture, predicate
handoff, and SQL portability boundaries.

Slice 5 does not change source implementation, grammar, generated files, type
resolution, expression typing, predicate validation, diagnostics, IR, SQL
lowering, CLI behavior, JSON behavior, public APIs, fixtures, goldens,
package metadata, or CI.

## Trusted Baseline

Slice 5 starts from the completed Phase 30 Slice 4 baseline:

- HEAD: `2a47dfef6c5c0dd8302cdef5a1f253e52ecb1275`;
- commit: `Document Bool and predicate semantics contract`;
- CI run: `27887558604 success`.

Phase 30 Slice 1 is complete as candidate decision, type-system contract,
static audit, and status work only. Phase 30 Slice 2 is complete as canonical
scalar type registry contract, static audit, and status work only. Phase 30
Slice 3 is complete as nullability propagation contract, static audit, and
status work only. Phase 30 Slice 4 is complete as Bool and predicate semantics
contract, static audit, and status work only. Phase 30 Slice 6 is complete as
Decimal precision / scale contract, static audit, and status work only. v0.2
is not complete yet. Phase 30 Slice 7 is complete as operator and comparison
matrix contract, static audit, and status work only. Phase 30, Phase 31, and
Phase 32 remain required before v0.2 stable completion.

## Candidate Decision

| Candidate | Fit | Risk | Decision |
|---|---:|---:|---|
| Slice 5 docs/spec/static-audit/status only | High | Low | Chosen. |
| Tests-only hardening | Medium | Medium | Rejected for Slice 5; existing Phase 22, Phase 17, Phase 25, and Phase 30 tests already cover the relevant current behavior surfaces. |
| Minimal implementation artifact | Low | Medium | Rejected; no consumer needs a new temporal helper, registry object, type carrier, or dialect metadata object. |
| Broad behavior implementation | Low | High | Rejected; it could change semantic, diagnostic, predicate, IR, SQL, CLI, JSON, fixture, golden, aggregate, and public API behavior. |

The selected Slice 5 direction is contract-first. It records current behavior
only and does not add temporal comparison rules, temporal literal syntax,
casts, temporal arithmetic, SQL lowering changes, or dialect-specific temporal
guarantees.

## Scalar Facts

`Date` is a current built-in scalar name.

`Timestamp` is a current built-in scalar name. `Timestamp` is the current
canonical v0.2 spelling for date+time values.

`Timestamp` does not model timezone semantics, timestamp precision, runtime
timezone interpretation, native database metadata, or physical storage
guarantees.

Slice 5 does not introduce `DateTime` as a primitive or alias. It also does
not introduce `TimestampTZ`, `Instant`, `Time`, or `Interval`.

Slice 5 does not define Date or Timestamp literal syntax. Current stable
Date/Timestamp facts are centered on fields, direct-field extrema aggregates,
and current expression/predicate typing.

## Temporal Trait Vocabulary

The Slice 2 canonical scalar registry contract records `Date` and `Timestamp`
under the `temporal` trait.

The `temporal` trait is contract vocabulary only in Phase 30 Slice 5. It does
not add a scalar registry object, trait enum, registry API, operator behavior,
comparison behavior, predicate behavior, diagnostic behavior, SQL lowering
behavior, CLI behavior, JSON behavior, public API behavior, runtime behavior,
native metadata, or dialect metadata.

## Extrema Aggregate Facts

Current accepted Date/Timestamp aggregate behavior is limited to the frozen
direct-field extrema aggregate surface:

| Aggregate form | Current compile-time result fact |
|---|---|
| `min(Date)` / `max(Date)` | `Date NULLABLE` |
| `min(Timestamp)` / `max(Timestamp)` | `Timestamp NULLABLE` |

The accepted source shape remains direct-field `min(field)` / `max(field)` or
supported single-input qualified direct-field `min(source.field)` /
`max(source.field)` in direct aliased aggregate projections.

Slice 5 does not widen `min(expression)` / `max(expression)`, does not add
temporal aggregate functions, and does not change aggregate validation,
aggregate diagnostics, aggregate IR, aggregate SQL lowering, fixtures, or
goldens.

## Comparison Posture

Current comparison handling is not Date/Timestamp-specific.

The comparison family check in `operator-comparison-matrix-contract-v1.md`
places `Date` and `Timestamp` in one temporal family. Known temporal operands
compared with each other, or with a `Text` literal or a `let` name bound to
one, return `Bool UNKNOWN`; known temporal operands compared with numeric,
`Bool`, `UUID`, `Bytes` or `Json` operands, an enum or a shape, or with any
other `Text` operand, such as a field
or a call (since a later defect fix), report `PIE-S2105` and produce unknown
value type. Current inclusive-chain handling applies the same
check to each bound and returns `Bool UNKNOWN` when all child value types are
known and accepted.

`Bool UNKNOWN` is Pietto `EffectiveNullability.UNKNOWN`: the value type is
known to be `Bool`, but compile-time nullability is not proven. It is not SQL
three-valued logic `UNKNOWN`. A comparison and an inclusive chain now join the
nullabilities of their operands, in every place: see the
[propagation rules](nullability-propagation-contract-v1.md#propagation-rules).

Slice 5 does not define a Date/Timestamp-specific comparison compatibility
matrix, does not add temporal comparison rules, does not add casts, does not
add temporal literal syntax, and does not add dialect-specific comparison
guarantees. Slice 7 owns the final operator and comparison matrix.

## Predicate Boundary

Date/Timestamp values interact with row-level `where`, shape `check`, index
`when`, and result-level `having` only through existing expression typing
that produces known Bool predicates under current rules.

Known Bool predicate acceptance remains a compile-time type-level fact. It
does not prove non-nullness, does not evaluate runtime truth, and does not
collapse SQL three-valued logic.

Slice 5 does not change predicate validation, predicate diagnostics,
`having` result-predicate support, SQL predicate rendering, or SQL
three-valued logic lowering.

## SQL Portability Boundary

PostgreSQL/MySQL portability in Slice 5 means only current SQL generation
compatibility for the already accepted Date/Timestamp direct-field extrema
aggregate surface.

Slice 5 does not imply:

- runtime timezone interpretation;
- database introspection;
- native temporal metadata;
- physical storage guarantees;
- casts between `Date` and `Timestamp`;
- date extraction or truncation functions;
- temporal arithmetic;
- timestamp precision modeling;
- dialect-specific temporal comparison guarantees;
- runtime/database execution.

## Later Slice Handoff

Slice 5 feeds later Phase 30 and Phase 31 work without implementing it:

- Slice 6 Decimal Precision / Scale Contract records current logical Decimal
  behavior and precision/scale deferral.
- Slice 7 Operator And Comparison Matrix owns the full supported, rejected,
  and deferred matrix for temporal and non-temporal operators and comparisons.
- Phase 31 may carry Date/Timestamp SQL compatibility hardening after Phase 30
  contracts are accepted.

Slice 6 is complete as Decimal precision / scale contract, static audit, and
status work only. Slice 7 is complete as operator and comparison matrix
contract, static audit, and status work only. Slice 8 is complete as
completion audit and status lock work only. Phase 30 is complete as
docs/spec/static-audit/status work only, but v0.2 is not complete. Phase 31
and Phase 32 remain required before v0.2 stable completion.

## Explicit Non-Goals

Slice 5 does not authorize:

- source implementation changes;
- grammar, generated ANTLR, AST, or parser changes;
- semantic implementation or semantic behavior changes;
- type-system behavior changes;
- diagnostic behavior changes;
- predicate behavior changes;
- IR implementation or IR model changes;
- SQL backend or SQL lowering changes;
- SQL three-valued logic lowering changes;
- CLI behavior, command, option, help, exit-code, or output changes;
- JSON v1 changes or JSON v2 implementation;
- public API changes or public MySQL API expansion;
- aggregate expansion or aggregate behavior changes;
- fixture, golden, script, dependency, lockfile, package metadata, CI, or
  package version changes;
- release tags, release artifacts, publishing, upload, signing, or
  attestation;
- project or multi-file implementation;
- schema introspection, database pull, SQL execution, connector execution, or
  runtime/database behavior;
- relationship or JOIN implementation;
- DateTime primitive or alias;
- TimestampTZ or Instant primitive;
- Time or Interval primitive;
- timezone semantics;
- temporal arithmetic;
- date/time functions, extraction, or truncation;
- Date/Timestamp literal syntax;
- casts between Date and Timestamp;
- timestamp precision modeling;
- native database type metadata or physical storage guarantees;
- Currency or Money primitives;
- semantic annotation syntax;
- UUID implementation or broader UUID behavior;
- Enum implementation or broader Enum behavior;
- Bytes or Json behavior expansion.
