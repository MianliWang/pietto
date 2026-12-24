### Read `nullif` of a computed constant in MySQL single files

In a single file, `nullif(-1.5, ratio) is None` was true for every row on MySQL,
and `is not None` for none; `same_value(x, nullif(-1.5, ratio))` could keep
wrong rows. MySQL 8.4 computes a constant such as `-1.5`, `1.0 + 0.5` or
`len("ab")` once, and in a condition the `IS NULL` of a `NULLIF` that compares
it with a number of another MySQL type, such as a `DOUBLE` column or a `SUM`,
took it for NULL.

MySQL SQL now writes ``COALESCE(NULLIF((-1.5), `ratio`))`` where the first value
of a `nullif` is a number computed from constants. A `nullif` whose first value
is a literal such as `1.5`, a field of a source or a value of another type keeps
its SQL, as do projects and the other targets, which were right.

MySQL merges an earlier table without groups, a limit or windows into the query
that reads it and finds the constant again. So with `k = -1.5` in such a table,
`nullif(k, ratio)` is written ``COALESCE(NULLIF(`k`, `ratio`))`` too, and with
`k = -1.5` or `k = 1.5` also `nullif(k + 1.0, ratio)`. This holds through
several tables and in an `any`, such as
`any(nullif(r.k, r.ratio) is None for r in rates)`.

MySQL also computes an `any` once that reads no column of the query around it, or
only such constants. The first value of
`nullif(k if any(r.id == 3 for r in rates) else 2.5, ratio)` is therefore a constant
too, and is written in the same form.
