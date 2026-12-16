# Compare effective access for one report reader

Collect observations for the original and proposed policy paths, including
the exact view or base object, role, tenant, authority, policy revision,
row filter, ordered column permissions and masks. Supply them to the
[same comparison](../../../tools/pietto-review/PLAN.md) as the transfer
evidence. Keep every alias and JOIN occurrence. An approval to read one
column cannot authorize moving that column or reading the underlying table.

Use a new comparison after a policy change or for another reader. Require
explicit evidence for every referenced column. Hold when the query scope
cannot be resolved, a grant is missing or denied, a view would change
authority or repeated inputs disagree. Keep actual access control with
the provider.
