### An INNER JOIN's `on` null tests narrow in projects as in a single file

`emit-sql --project` and `compile_query` now narrow every field that an
INNER JOIN's `on` proves non-null, as a single file does: besides a
comparison's field operand, a nullable `Bool` field that is a top-level
`and` operand of the `on` (`and r.flag`) and the field of `field is not
None` as such an operand (`and r.note is not None`), also in the body of a
relationship the `on` calls and, on PostgreSQL, in the `on` of an INNER
JOIN over `unnest(...)`. Each such field is a non-null column of the result
unless an earlier outer JOIN NULL-extended it or a later RIGHT or FULL JOIN
NULL-extends it, and the emitted `ON` keeps the test that proves it.
`0.2.2` checked these programs but BLOCKED them at emission with PIE-B1002
`join_output_nullability_drift` on PostgreSQL and MySQL, the known
limitation that `0.1.3` lists for the `Bool` field; they now emit, as
`result` below does with `f` and `x` non-null:

```pietto
shape Row:
    id: Int
    flag: Bool | None
    note: Text | None

source rows: Row = postgres.table("rows")

query result:
    from rows
    let r = rows
    inner join r on rows.id == r.id and r.flag and r.note is not None
    select:
        a = rows.id
        f = r.flag
        x = r.note
```

The SQL of every program that emitted before is unchanged. The same test in
WHERE still narrows nothing, nor does `is None`, a test inside `or` or `not`,
or a test of a computed value such as `lower(r.note) is not None`. SQLite and
DuckDB projects keep refusing an `on` that is not equalities of fields.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-B1002 | `emit-sql --project` or `compile_query` of an INNER JOIN whose `on`, or the body of a relationship it calls, has a nullable `Bool` field, or `field is not None`, as a top-level `and` operand (an INNER JOIN over `unnest(...)` too, on PostgreSQL) | `join_output_nullability_drift` | none: the query emits |

No PIE code or detail is added.
