### Window count literals beyond signed 64 bits in a project

A project now refuses an `ntile` bucket count, a `lag` or `lead` offset or
an `nth_value` position written as an `Int` literal above
9223372036854775807, such as `ntile(9223372036854775808)`, as a single file
does: `PIE-S2104` at the call, ``Invalid arguments for function ntile:
integer literal must not exceed 9223372036854775807``, in a selected, named,
QUALIFY or joined window and in projects of either schema version. `check`,
`explain` and `emit-sql` of the project and the compile API report it, and,
as any semantic error does, it blocks every table and query of the project,
not only the one that holds the window. `0.2.5` accepted such a literal in a
project: `check --project` passed, PostgreSQL SQL was blocked with
`PIE-B1002`, and MySQL SQL wrote a literal that MySQL rejects when the query
runs.
