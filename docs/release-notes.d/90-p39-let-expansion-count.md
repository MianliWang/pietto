### Keep the let expansion limit for very large expansions

In a single file, a relation whose `let` bindings each read the previous
binding twice doubles its inlined size at every step. Past 2**63 expression
nodes, after 62 such bindings, the count wrapped below the limit. `check`
then accepted the file or did not finish, and `emit-sql` ran out of memory.
A `def` argument that read such a binding could report `PIE-S2395` in place
of the limit.

Such a relation now reports `PIE-S2328`, as every other expansion over
100000 expression nodes does. Projects were not affected.
