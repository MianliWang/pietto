### A grouped query is keyed by its GROUP BY items

In an EXPLICIT_MODULES project, the rows of a grouped query are now keyed
by its GROUP BY items. `0.2.2` keyed them by the first outputs of the
select list, as many as there are GROUP BY items, whatever those outputs
select. Where a query selects one GROUP BY key under two names before, or
without, another GROUP BY key, such as `k` and `j` in `p` below, those two
names were its key though `p` has a row per `key` and `grp`. So an
aggregate over a JOIN whose `on` matches both names, such as
`count(l.id)` in `result`, checked, and `emit-sql --project` wrote VERIFIED
SQL that counts each `lhs` row once for each `grp` of its key. It is now
refused, as a single file refuses it (PIE-S2381), whether or not another
query of the project joins `p`:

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

The same holds for a computed or constant key selected twice
(`let k = 1`, `group by k, grp`, `select k, j = k, grp`), for P11's `let`
spelling (`let k = key`, new in this release), and for every reader of `p`
that keeps its rows: a `where`, a `def` call, a window, QUALIFY, `order by`
and `limit`, `select distinct` of every output, INTERSECT, EXCEPT, a
`where any(...)`, a `let` and two such readers in a row. `count_distinct`,
`min` and `max`, which repeated rows cannot change, stay accepted.

Some forms that count no row twice, but that only the first outputs
accepted, are refused as well, since no proof covers them: a project never
leaves a GROUP BY key out of the key because a WHERE, HAVING or `limit`
fixes it, or because it is computed from another GROUP BY key. So `result`
above is refused also where `p` fixes `grp` (`where grp == 1`,
`where grp == key`, `having grp == 1`, or `where amt is None` with
`group by key, amt`), where `p` computes its other key from `key`
(`let g = key + 1`, `group by key, g`), and where `order by k, grp` and
`limit 1` leave `p` one row. So are a computed key selected twice whose
expression keeps a unique field unique, such as `let k = id + 1`,
`group by k, grp`, `select k, j = k, grp` over a source keyed by `id`, and
an `except all p, p` reader, whose rows are none.

A query keeps the keys its rows do have:

- Every output that selects one GROUP BY key is one value of the key,
  however it is spelled: the field, `x = id`, a `let` that renames the
  field, or the `let` of a computed key. An `on` that matches either of two
  outputs that select one key matches it, so `on g.x == lhs.key` over
  `select id, x = id` and `on g.k == lhs.key` over `let k = id`,
  `group by k`, `select k` let an aggregate after the JOIN check, where
  `check --project` and `0.2.2` refused it (P11's `let` key is new). A
  single file still asks for every name (PIE-S2381).
- GROUP BY items that hold a key of the grouped query's own input, such as
  `id` of `group by id, grp` over a source keyed by `id`, key the groups
  too, so `select k = id, j = id, grp` read through a query and matched on
  `k` and `j` checks. A nullable unique key, such as `unique(key)` of a
  `key: Int | None`, keys the groups whose key is not NULL, which alone
  `==` matches, so `p` above over such a source still checks, and so does
  `result` reading `p` directly, which was refused.
- A `select distinct` query's whole row is a key of its rows, so a reader
  `select distinct: k, j` of `p` above, matched on `k` and `j` with FROM,
  checks, and so does an aggregate over a JOIN onto such a reader grouped
  by its whole row, such as `group by r.k` (`k` and `j` select one key) or
  `group by r.k, r.grp` over `select distinct: k, grp`.
- An INTERSECT or EXCEPT ALL whose left input has no strict key is its own
  row domain, as a source's rows are, where its rows had no grain at all.
  An aggregate over a JOIN onto it, or one that reads it with FROM, gets
  the ordinary fan-out proof: `count_distinct`, `min` and `max` check, and
  so does any aggregate of its rows that the JOIN cannot repeat, such as
  `count(r.id)` or `count()` after `inner join r on r.key == lhs.id`, or
  `sum(x.amt)` over `from x` after `inner join l on l.id == x.key`, where
  `lhs` is keyed by `id`; another aggregate's refusal now names the JOIN
  that repeats its rows.
- A key's outputs are a set, in any order. A query that lists the outputs
  of the key of the query it reads in another order, such as
  `select g, k` over `group by key, grp`, `select k = key, g = grp`, keeps
  that key, so an aggregate over a JOIN grouped by one of its outputs
  checks, or reports PIE-S2333, as the same program with the outputs in
  the key's order does. `check --project` and `emit-sql --project` ended
  such a program with a traceback, from `0.2.2` on, and a
  `select distinct` reader so ordered lost its key.

These keys and row domains enter every fan-out proof that reads an input's
keys. An `on` still matches the key of a query that a JOIN reads only as
before (a query that carries its key from its FROM input through only
`select`, `where`, `order by` and `limit`, and a grouped query itself).

`emit-sql --project` writes each such query as the same JOIN without the
aggregate emits, and keeps that JOIN's blocker where it has one: on MySQL a
`sum` of an `Int` field keeps PIE-B1004
`sum_int_aggregate_range_proof_missing`, and a computed key keeps PIE-B1002
after an INNER JOIN and on MySQL. The SQL of every query that emitted
before and still checks is unchanged.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate that repeated rows change, over a JOIN whose `on` matches the two names of one GROUP BY key of a query read as above, its other GROUP BY key selected | none: the query checked, and `emit-sql --project` was VERIFIED | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l; use `any(...)` for an input that only filters rows, or aggregate in a separate query first)`` |
| PIE-S2333 | the same, the other GROUP BY key not selected | none, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l)`` |
| PIE-S2333 | P11's `let k = key`, `group by k, grp`, `select k, j = k, grp`, read and joined as above | ``Project relation semantic completion is unavailable: p`` in `0.2.2` | the first row's PIE-S2333 at `result` |
| PIE-S2333 | the forms above that count no row twice: a WHERE or HAVING that fixes the other GROUP BY key, another key computed from the key selected twice, `order by` and `limit 1`, a computed key that keeps a unique field unique, an `except all p, p` reader | none: the query checked, and `emit-sql --project` was VERIFIED or kept the JOIN's blocker | the first or the second row's PIE-S2333 |
| PIE-S2333 | an aggregate over a JOIN whose `on` matches one output of a GROUP BY key selected twice, a `let` that renames the field or a computed key, as in the first item above | ``Project relation semantic completion is unavailable: q (an aggregate may read rows repeated by JOIN g; ...)`` | none: the query checks |
| PIE-S2333, traceback | a query over `group by id, grp` that selects `id` and is matched on it, and a direct JOIN onto a grouped query matched on a nullable unique key of its input, as in the second item | PIE-S2333, or for a plain reader `ValueError: Contextual factors require the exact active universe.` and exit code 1 | none |
| PIE-S2333 | a `select distinct` reader matched on its whole row with FROM, or grouped by its whole row after a JOIN onto it, as in the third item | PIE-S2333 | none |
| PIE-S2333 | an aggregate over a JOIN onto a keyless INTERSECT or EXCEPT ALL, or one that reads it with FROM | ``Project relation semantic completion is unavailable: result``, no reason | none for `count_distinct`, `min`, `max` and an aggregate of rows the JOIN cannot repeat; for another, PIE-S2333 that names the repeating JOIN, as ``... (an aggregate may read rows repeated by JOIN r)``, with the remedy clause where one applies |
| traceback | an aggregate over a JOIN grouped by an output of a query that lists a key's outputs in another order, as in the last item | `ValueError: Group protection requires complete exact key evidence.` and exit code 1, or PIE-S2333 for a `select distinct` reader | as with the outputs in the key's order: none, or PIE-S2333 |
| PIE-S2102 | a query whose aggregate these keys now prove and that has another error, such as `row_number() window(order by lhs.id)` after `group by lhs.id` | PIE-S2333 at the relation | that error, as ``Unknown field: lhs.id``, at its field |
| PIE-S2333 | other refused aggregates over a JOIN onto a grouped query or a query that reads one | the clause with or without ``; use `any(...)` for an input that only filters rows, or aggregate in a separate query first`` | that clause added or dropped where the input's key changed |

No PIE code or detail is added.
