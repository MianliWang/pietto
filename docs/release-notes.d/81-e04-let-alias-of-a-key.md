### A query's `let` that renames a field keeps the field's key

In an EXPLICIT_MODULES project, a query that selects a `let` that renames
a field of its FROM input, such as `id = z` after `let z = id` in `m`
below, now keeps the key and the value of that field for every fan-out
proof that reads the query's keys. So an aggregate over a JOIN onto `m`
grouped by `m`'s key, such as `count(lhs.id)` in `result` grouped by
`r.id`, checks, and so does one over a JOIN that reads `m` with FROM and
whose `on` matches its key; `emit-sql --project` writes them on PostgreSQL
and MySQL, where `check --project` and `0.2.2` refused them:

```pietto
shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    group by:
        id
    select:
        id
        n = count()

query m:
    from p
    let z = id
    select:
        id = z
        n

query result:
    from lhs
    let r = m
    inner join r on r.id == lhs.key
    group by r.id
    select:
        k = r.id
        c = count(lhs.id)
```

The compiled replay already rebuilt that key, so it now matches the facts
`check` derives.

An `on` still does not match that key where a JOIN reads `m`: a project
matches the key of a query that a JOIN reads only where the query carries
it from its FROM input through only `select`, `where`, `order by` and
`limit`, and a `let` is none of these. So `result` grouped by `lhs.grp`
instead of `r.id` stays refused, though over `select id` it checks.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN onto such a query grouped by its key, or over a JOIN that reads it with FROM and whose `on` matches its key, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN r)`` | none: the query checks |
| PIE-S2333 | another refused aggregate over a JOIN onto such a query, such as `result` grouped by `lhs.grp` | that clause | the clause with ``; use `any(...)` for an input that only filters rows, or aggregate in a separate query first`` |

No PIE code or detail is added, and no SQL changes.
