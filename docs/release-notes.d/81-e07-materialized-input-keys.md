### An `on` matches the keys of every query a JOIN reads

In an EXPLICIT_MODULES project, an `on` equality now matches the keys of
every query a JOIN reads, as `check` derives them. Before, it matched only
the keys of a query that carries them from its FROM input through
`select`, `where`, `order by` and `limit`; the keys of a query with a `let`,
a window, QUALIFY, `select distinct`, an `any(...)` filter or relationship
call in WHERE, a JOIN, a set operation, a FROM over a query block, or of a
grouped query or a query that reads one, reached no `on`, and only an
aggregate's fan-out proof read a grouped query's GROUP BY keys. So an
aggregate over a JOIN whose `on` matches such a key now checks, such as
`result` below, where `m` renames its key with a `let`, and which checks
with `select id` in `m`:

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query m:
    from rhs
    let z = id
    select:
        id = z

query result:
    from lhs
    let r = m
    inner join r on r.id == lhs.key
    group by lhs.grp
    select:
        g = lhs.grp
        c = count(lhs.id)
```

So do `m` as `select distinct: id`, a window beside `id`, a JOIN of `rhs`
onto another source that keeps `rhs.id`, and a grouped query read through
a reader with such a `let`, each matched on its key, and the forms of "A
relation of at most one row is keyed by no column" and "A GROUP BY key that
WHERE or HAVING fixes leaves a grouped query's key" joined from the other
side. A computed `let`, such as `id = z` after `let z = id + 1`, and a
UNION keep no key, so such a JOIN stays refused, and a single file keeps its
rules (PIE-S2381).

Such a JOIN's own facts follow: each row of its left input matches at most
one row of such a query, as of a source keyed by the matched field. A
refused aggregate's PIE-S2333 now also asks to match the key of such a
query where matching it would prove the aggregate and the query keeps a
key among its outputs, as
``... (an aggregate may read rows repeated by JOIN orders; match a unique
key of paid_rows in `on`, use `any(...)` for an input that only filters
rows, or aggregate in a separate query first)``. A capturing let's keys
are read too: where an `on` matches them, a refusal no longer names that
JOIN among the JOINs that repeat rows, and its remedy may ask to match a
unique key of the let or of another input, as ``... (an aggregate may read
rows repeated by JOIN o; match a unique key of o in `on`, use `any(...)`
...)`` where it named `JOIN x and JOIN o` before. A query that keeps no
key among its outputs, as a window query that does not select its
source's key, is not named. The compiled replay derives the same facts
from a bundle's records by the same law. `emit-sql --project` writes each such query as the
same JOIN without the aggregate emits; the SQL of every query that emitted
before is unchanged.

The compiled replay now orders the keys and FDs of a JOIN's input as the
JOIN does. So `pietto.execution.compile_query` of a query whose JOIN reads
a query that lists its value classes out of the order of its input, or a
key's classes out of the order of its outputs, compiles to the SQL that
`emit-sql` writes: a projection such as
`select: i = id, y = grp, x = key` over a keyed source or
`select: a = lhs.id, b = x.id, k = lhs.key` after
`inner join x on x.id == lhs.id`, a grouped query that selects its GROUP
BY keys out of their order, as `select: amt, grp` after
`group by: grp, amt`, read by a JOIN whose `on` matches it to a key of
the other input, a grouped query with `where key is None`, and a LATERAL
let's reader among them. `0.2.2` and this release so far refused it with
PIE-R1004 QUERY_NOT_EXECUTABLE (detail
`COMPILED_PROPERTY_KEY_FD_DERIVATION`).

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN whose `on` matches a key of a query with a `let`, a window, QUALIFY, `select distinct`, an `any(...)` filter, a JOIN, a set operation or a FROM over a query block, or of a grouped query or a reader of one, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN r; use `any(...)` for an input that only filters rows, or aggregate in a separate query first)`` | none: the query checks |
| PIE-S2333 | a refused aggregate over a JOIN onto such a query, or with FROM over one, that keeps a key among its outputs whose match would prove it | the clause ``; use `any(...)` for an input that only filters rows, or aggregate in a separate query first``, or no clause, as ``... (an aggregate may read rows repeated by JOIN r)`` | ``; match a unique key of <query> in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first`` |
| PIE-S2333 | a refused aggregate over a JOIN onto such a query, now that its key is read, where matching a unique key of the other input, or keys of both inputs, would prove it, as `sum(r.n)` beside `count(lhs.id)` over `from lhs` with `let r` a reader of a grouped query | the clause ``; use `any(...)` for an input that only filters rows, or aggregate in a separate query first`` | ``; match a unique key of lhs in `on`, use `any(...)` ...``, or ``; match unique keys of lhs and r in `on`, use `any(...)` ...`` |
| PIE-S2333 | a refused aggregate over a JOIN onto a capturing let whose key the `on` matches, and a later JOIN that repeats rows | ``... repeated by JOIN x and JOIN o; use `any(...)` ...``, or ``... repeated by JOIN o; use `any(...)` ...`` | ``... repeated by JOIN o; match a unique key of o in `on`, use `any(...)` ...``, or with `x` in place of `o`, or naming the rows that JOIN x keeps without a match where it is a LEFT JOIN |
| PIE-R1004 | `compile_query` of a query whose JOIN reads a query that lists its value classes out of the order of its input, or a key's classes out of the order of its outputs, as above | QUERY_NOT_EXECUTABLE (detail `COMPILED_PROPERTY_KEY_FD_DERIVATION`) | none: it compiles to the SQL `emit-sql` writes |

No PIE code or detail is added.
