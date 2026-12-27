### SQLite respects a nested `any` before a checked comparison

In a single file or a project, consider
`any(any(w.k == t.k and w.ok for w in flags) and r.k == t.k and r.id == t.n * 2 for r in rates)`.
SQLite can still find a row of `rates` by an index on `k`. It tests the flag
before doubling `t.n`, also with `same_value` in place of `==`, in a `not any`
and in a Boolean output. A multiplication that runs and overflows still
fails the statement.
