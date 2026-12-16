# Visibility comparison results

The [visibility witness](../../references/legacy-query-review.md#visibility)
shows why the same projection can reveal different rows. The
[comparison](route.md) distinguishes a caller from an owner, and a denied
grant from a missing observation. The documented example returned
`hold` with no observations, `manual_review` with matching synthetic facts
and `hold` after changing only the proposed view authority.

[Tests](../../../tools/pietto-review/src/bin/pietto-import/plan.rs)
vary role, tenant, filter, mask, table and column grants. A self-join
whose observations disagree between aliases stays on hold. Plan inputs
cannot grant privileges, and a match cannot establish that the submitted
observations are truthful or current.

## Handoff

For [event replay](../phase-97/route.md) supply only authorized synthetic
traces. An online policy service or enforcement in generated SQL would
require explicit authority and a separate decision about freshness and
revocation.
