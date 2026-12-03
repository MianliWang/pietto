### A relation of at most one row is keyed by no column

In an EXPLICIT_MODULES project, a relation whose `limit` is 0 or 1 keeps at
most one row, and an EXCEPT of a query by itself, such as
`except all p, p`, keeps none. Such a relation now has the key of at most
one row, which holds no column, beside the keys it keeps, and an `on`
equality that reads the relation matches it: an INNER or LEFT JOIN that
reads such a relation, or that it reads with FROM, repeats no row of the
other input. So `result` below, an aggregate over a JOIN onto a
reader of `p` keyed by `k` and `j` alone, checks, as `0.2.2` accepted it
through the first two outputs of `p` and an earlier step of this release
refused it (see "A grouped query is keyed by its GROUP BY items"); its LEFT
JOIN form, which `0.2.2` refused, checks too:

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    group by:
        key
        grp
    select:
        k = key
        j = key
        grp
        v = count()
    order by:
        k
        grp
    limit 1

query m:
    from p
    select:
        k
        j
        grp
        v

query result:
    from m
    let l = lhs
    inner join l on l.key == m.k and l.key == m.j
    group by m.k
    select:
        k = m.k
        c = count(l.id)
```

`m` written as `except all p, p` over the same `p` without its `order by`
and `limit`, whose rows are none, checks as well. The two reads of `p` are
one CTE, which PostgreSQL computes once and MySQL computes once or merges
into each read; `p` reads no capturing let with a `limit`, which a merged
read runs again and which may pick other tied rows, so both reads give the
same rows. A `limit` of 2 or more keeps the keys of its input only.

The key holds no more than that. A JOIN that NULL-extends such a relation,
a LEFT JOIN onto it or a FULL JOIN of it, keeps its other keys only: the
rows it NULL-extends repeat, and a FULL JOIN of two such relations keeps two
rows where neither matches. An `on` that reads no field of the relation
matches the key of no input. A capturing let's `limit`, as in a LATERAL
let that ends in `limit 1`, keeps at most one row for each outer row only,
which is no key of the let's rows, and an EXCEPT of a query by itself that
reads such a let, itself or through the relations and blocks it reads,
keeps its other keys only. An INTERSECT ALL of a query by itself keeps its
rows. Aggregates that would count rows twice there stay PIE-S2333.

`emit-sql --project` writes such queries as the same JOIN without the
aggregate emits; the SQL of every query that emitted before is unchanged.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN whose `on` has an equality, onto or with FROM over a relation with a `limit` of 0 or 1, or an EXCEPT of a query by itself, as `result` above or `inner join r on r.key == lhs.key` onto `let r = p` with `p` a `limit 1` query | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l; use `any(...)` for an input that only filters rows, or aggregate in a separate query first)``, or with the JOIN's own name | none: the query checks |
| PIE-S2333 | an aggregate that stays refused over a JOIN onto or with FROM over such a relation, as `sum(r.grp)` beside `count(lhs.id)` over `inner join r on r.key == lhs.key`, or `count(lhs.id)` over `cross join r` | ``... (an aggregate may read rows repeated by JOIN r; match unique keys of lhs and r in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)``, or ``... (an aggregate may read rows repeated by JOIN r)`` | the remedy names only the inputs whose key the `on` leaves unmatched: ``... (an aggregate may read rows repeated by JOIN r; match a unique key of lhs in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)`` where an `on` equality with the other input reads the relation, and ``match a unique key of r`` or ``match unique keys of lhs and r`` where none does, as under `cross join r`, `on True` or `on r.grp == 1` |

No PIE code or detail is added.
