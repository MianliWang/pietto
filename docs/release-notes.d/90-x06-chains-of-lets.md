### A chain of `let` values no longer doubles the work of a compilation

Where each `let` reads the one before it twice, as in `let b = a + a` and then
`let c = b + b`, some steps of a compilation followed every path through the chain. The
time, and with a JOIN the memory too, doubled with each `let`, so that 30 short lines could
stop a server that compiles queries for its users. Each step now reads each `let` once:

| | 0.2.8 | Now |
| --- | --- | --- |
| `pietto check` of a file with 28 such values below a `sum` | 25 s, then PIE-S2328 | 0.01 s, then PIE-S2328 |
| `pietto check` of a project that groups by the last of 22 such constants | 10 s | 0.02 s |
| `pietto check` of a project with 20 such values below a JOIN and a `max` | 3.6 s and 579 MiB | 0.01 s and 63 MiB |

The same holds for `emit-sql`, `compile_query` and saved bundles, for values that read the
two before them, for chains of conditionals, `coalesce` and `max(a, b)`, and for a total over a
table that has such a chain or stores a JOIN. The SQL stays the same: a project keeps each such
`let` as a column, and a file refuses a query of more than 100,000 expression nodes. An error
that writes a total for a query without its `let`s, as PIE-S2333 does where a JOIN repeats rows,
says in words what to do where the text would have more than 2,000 characters.

One thing is new in a single file. PIE-S2328 also counts what is in the test of an
`any(...)`, for a `let` as `ok = any(o.n == 1 and x and x for o in orders)`. Before, `check`
accepted a chain of them, and `emit-sql` wrote each one again for each read: 18 took 14 s
and 6.9 GiB before PIE-B1000 refused them. Now both commands refuse 14 or more at once, with one
error for the chain. A project keeps these as columns too and takes them.
