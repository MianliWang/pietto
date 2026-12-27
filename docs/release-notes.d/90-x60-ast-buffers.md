### Fewer temporary allocations during semantic analysis

Pietto reuses temporary storage as it visits and rewrites syntax trees.
Repeated arguments still appear in source order, and unchanged subtrees
keep their identity.
