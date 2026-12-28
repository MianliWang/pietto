### Recheck cross-database plans offline

The standalone Linux `pietto-import` tool adds `plan-federation` and
`verify-federation` for the [review-plan subset](../../tools/pietto-review/FEDERATION.md).
It compares independent provider snapshots with the completed review,
preserves self-join occurrences and records the proposed reads, transfers
and evaluation. A held review, inconsistent evidence or altered plan
fails without a partial proposal. A matching plan still needs human
review. Neither command connects to a database or authorizes execution.
