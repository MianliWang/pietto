# Local evidence for provider changes

The [plan comparison](route.md) detects the mixed epochs in the
[40 plus 90 example](../../references/legacy-query-review.md#different-providers)
even when both sides describe the same mixed selection. Tests also vary
the proposed provider, transfer grant, type, time zone, order and precision.
The supported direct JOIN records columns used only in the ON clause.
Replacing a projected column in both supplied schemas cannot remove the
corresponding SQL requirement.

The [binary tests](../../../tools/pietto-review/tests/import.rs) include
a changed SQL file, reordered self-join inputs and duplicate JSON keys.
[Comparison tests](../../../tools/pietto-review/src/bin/pietto-import/plan.rs)
hold on unknown reads, including an expression subquery and locking read.
A completed comparison always leaves authorization and equivalence unknown.

## Handoff

Review [write effects](../phase-95/route.md) separately. A real transfer
would require an authorized data source, a verifiable coordinated cut,
typed transport and failure recovery. The examples use local synthetic
data. They do not demonstrate a distributed transaction.
