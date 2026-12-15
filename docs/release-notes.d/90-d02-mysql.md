### MySQL projects can combine counts, group tests and window aggregates

MySQL project SQL now checks the operands of a conditional count,
`any` or `all` over a group, and multi-column `count_distinct` independently
of the surrounding query's exact layout. For example, a query can select
`sum(1 for r in group if r.flag)` beside `count_distinct(text, flag)`.
Only true predicates contribute to the count. On empty input the count
is zero, `any` is false and `all` is true. A distinct tuple can read
signed `Int`, `Bool` and binary-collated, non-padding `Text` fields.
A NULL in any position excludes that row from the distinct count.

Windows can count rows or a direct `Int`, `Date`, `Timestamp` or `UUID`
field, and take `min` or `max` of `Int`, `Date` or `Timestamp` fields.
An empty frame returns zero for counts and NULL for extrema. Pietto
casts window extrema of `SMALLINT` and `INT` to `SIGNED` so the result
has the same 64-bit representation through a derived table.
Several calls can use the same named frame with literal offsets. Pietto
keeps each use and its place in the literal policy during compiled replay.

When MySQL rejects a conditional count, group test, distinct tuple or
window aggregate, the suggestion points to the supported operands or
functions. A tuple containing a Decimal field still needs PostgreSQL.
