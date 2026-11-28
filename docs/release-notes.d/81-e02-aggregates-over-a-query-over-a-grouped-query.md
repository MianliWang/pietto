### Aggregates over a JOIN onto a query that reads a grouped query

In an EXPLICIT_MODULES project, `check --project` no longer ends with a
traceback (`ValueError: Contextual factors require the exact active
universe.`, exit code 1) for an aggregate over a JOIN of any kind onto a
query that reads a query grouped by a `unique(...)` key, such as
`count(r.n)` in `result` below. It accepts `count(r.n)`, `count()` and
`max(r.n)` there, as over the same JOIN onto `per_id` itself, and
`count(lhs.id)` stays PIE-S2333: only a JOIN onto a grouped query itself
matches its GROUP BY keys for an aggregate's fan-out. `emit-sql --project`
writes the accepted ones, and `compile_query` compiles them, on PostgreSQL
and on MySQL, except a FULL JOIN on MySQL, which stays PIE-B1003
`mysql_full_join_approved_non_support`.

```pietto
shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query per_id:
    from rhs
    group by:
        id
    select:
        id
        n = count()

query over_id:
    from per_id
    select:
        id
        n

query result:
    from lhs
    let r = over_id
    inner join r on r.id == lhs.key
    group by lhs.id
    select:
        k = lhs.id
        m = count(r.n)
```

`check` already accepted such a query in a project where another query joins
`per_id` itself, but `compile_query` refused it there.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R1999 | `compile_query` of such a query beside a JOIN onto `per_id` | `REQUEST_UNCLASSIFIED` (cause `ValueError`) | compiled |

No PIE code or detail is added, and every other query checks, emits and
compiles as before.
