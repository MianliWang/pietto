### Read `nullif` of a computed constant in MySQL single files

In a single file, `nullif(-1.5, ratio) is None` was true for every row on MySQL,
and `is not None` for none; `same_value(x, nullif(-1.5, ratio))` could keep
wrong rows. MySQL 8.4 computes a constant such as `-1.5`, `1.0 + 0.5` or
`len("ab")` once, and in a condition the `IS NULL` of a `NULLIF` that compares
it with a number of another MySQL type, such as a `DOUBLE` column or a `SUM`,
took it for NULL.

MySQL SQL now writes ``COALESCE(NULLIF((-1.5), `ratio`))`` where the first value
of a `nullif` is a number computed from constants. A `nullif` whose first value
is a literal such as `1.5`, a field or a value of another type keeps its SQL, as
do projects and the other targets, which were right. Where a query tests a
`nullif` for `None` whose first value is a `Float` column that an earlier table
computes from constants, such as `k = -1.5`, that table now ends in
`LIMIT 18446744073709551615`, so that MySQL does not merge it into the query.
