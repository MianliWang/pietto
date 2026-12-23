### A JOIN on `same_value` everywhere that `==` stands

A JOIN `on` takes `same_value`, which matches two NULLs, wherever it takes `==`:
over fields, literals and computed values, under `and`, `or` and `not`, in
INNER, LEFT, RIGHT and FULL JOINs, in single files and in projects, on
PostgreSQL, MySQL, DuckDB and SQLite.

```pietto
query matched:
    from old_rows
    let new = new_rows
    full join new on same_value(old_rows.region, new.region) and old_rows.day == new.day
    select:
        old_id = old_rows.id
        new_id = new.id
```

Before, a PostgreSQL or MySQL project took it in a few fixed statements and
refused the others with PIE-B1003 `join_on_expression_not_admitted`, and a
single file refused it in a FULL JOIN with PIE-B1000 (PIE-S2385 in `check`). A
DuckDB project refused it in every `on` (`query_shape_not_admitted`), and a
SQLite project refused it for `Date` and `Timestamp`
(`join_condition_not_admitted`). SQLite also takes it between two `Bytes`
fields, and in a project between two `UUID`, `Date` or `Timestamp` fields,
outside an `on`.

A `same_value` on a unique key does not show that a row matches at most one row,
as `==` does: an aggregate after the JOIN that needs this is still refused
(PIE-S2381, in a project PIE-S2333).

**The PostgreSQL SQL of these JOINs changes.** PostgreSQL cannot hash or merge a
JOIN on `IS NOT DISTINCT FROM`. A `same_value` between the two inputs, alone or
under `and`, is now written
`((a IS NULL) = (b IS NULL) AND COALESCE(a, 0) = COALESCE(b, 0))`, with a
constant of the type in place of `0`. The rows are the same. A `same_value`
under `or` or `not`, or beside a literal, keeps its SQL. In a single
file, a `Text` field over a PostgreSQL column of another type, such as an enum
or `uuid`, now fails on the server in such an `on`.

A MySQL FULL JOIN without an `==` finds the unmatched rows of its right input by a
generated value beside the left input, because a matched row can have only NULL
keys there. MySQL keeps `<=>`. In a MySQL project, `same_value` of two `Float`
row values stays refused where `==` is, in an `any(...)` and in the `on` of a JOIN
that reads a query or an earlier JOIN (PIE-B1003 `comparison_types_not_admitted`).

**MySQL no longer keeps a pair of NULLs that an `==` rejects.** MySQL 8.4 drops
`a = b` where it looks `b` up in an index by `a <=> b`, so a statement with both
`same_value(t.a, r.a)` and `t.a == r.a`, in a JOIN, a `where` or an `any(...)`,
could return rows whose two values are NULL, or with batched key access a NULL
beside a 0. Where a statement compares two fields by `==`, `!=` or `in`, and one
of them can be NULL, each `same_value` of two fields of the same type is now
written `(COALESCE(a) <=> b AND a <=> COALESCE(b))`. Such statements that were
accepted before change their MySQL SQL, and their rows where MySQL was wrong.

An asof JOIN keeps its fixed `on` (PIE-S2336). MySQL R2 `save_recoverable` and
`recover` refuse a query with `same_value` in an `on` with PIE-R1004
`recovery_form_not_admitted`.
