### A GROUP BY key that WHERE or HAVING fixes leaves a grouped query's key

In an EXPLICIT_MODULES project, a grouped query without a JOIN now reads
three facts about its GROUP BY keys:

- A top-level `and` conjunct of its WHERE or HAVING that is `x == c` of an
  `Int` GROUP BY key `x` and an `Int` literal `c`, a negative one such as
  `-1` included, or `x is None`, fixes
  `x`: its groups hold one value of `x`, so `x` leaves the key. A conjunct
  `x == y` of two `Int` GROUP BY keys makes them one value: their outputs
  are one value class, as the outputs of one key are. A HAVING name reads
  the output it names, a WHERE name the key that it, or a `let` alias of
  it, names; nothing else of WHERE or HAVING is read, not `or`,
  `!=` or another comparison, nor `not` but of `!=` (see "A WHERE that
  fixes a key by a `Text` literal, a `Float` cast or `not (x != c)`, and a
  reader's own WHERE, leave a project's key"), and a key that `on` matches
  is still matched only by an `on` equality.
- A GROUP BY key that is a closed `Int` form of another GROUP BY key's
  field, `x + c`, `c + x`, `x - c`, `c - x`, `x * c` or `c * x` with `c` an
  `Int` literal, not 0 for `*`, or `-x`, nested and through `let` names, is
  determined by that key and determines it: the groups are keyed by
  either, by each choice of one key of every such set while the choices
  number at most 16, and with more only by the first GROUP BY key of each
  set; the same bound holds for the images of an input key below, which
  past it also key the groups by the GROUP BY keys that name the key's
  fields themselves. A grouping keeps these other choices only while those
  of its groups and of its input's keys number at most 64 in all, and a
  JOIN pairs them only while its pairs of keys number at most 64, so that
  they never multiply over nested groupings or a chain of JOINs.
- A computed GROUP BY key that no such conjunct makes equal to another,
  that is no closed `Int` form of a field, and whose value reads only
  literals and `Int` fields of the query's input that are GROUP BY keys
  themselves, such as `let g = key % 3`, `coalesce(key, 0)` or
  `key * key` with `group by key, g`, is fixed by those keys: it leaves
  the key, as a key that WHERE fixes does. One that reads a header
  parameter stays in the key.
- Such a form of a field that holds a key of the grouped query's input
  keys the groups as that field does, as `let k = id + 1` with `group by k`
  over a source keyed by `id`.

On `Int` each form is one to one, and gives NULL only for NULL: an overflow
fails the statement on PostgreSQL and MySQL, and SQLite writes no such
arithmetic without a range proof. So the forms below, which `0.2.2`
accepted through the first two outputs of `p` and an earlier step of this
release refused (see "A grouped query is keyed by its GROUP BY items"),
check again: `p` with `where grp == 1`, as below, or `where grp == 2 and key
is not None`, `where grp == key`, `having grp == 1`, `where amt is None`
with `group by key, amt`, `let g = key + 1`, `key % 3`, `coalesce(key, 0)`
or `key * key` with `group by key, g`, and `let k = id + 1`, `id + 0`,
`id * 2` or `id * -1` with `group by k, grp`,
`select k, j = k, grp`:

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
    where grp == 1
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

These facts also check programs that `0.2.2` refused: the same `result` as
a LEFT JOIN, `result` reading `p` itself with FROM, and an `on` that
matches one output alone, such as `g = grp` beside `k = key` under
`where grp == key`, or `g` under `let g = key * 3` with `group by key, g`.
A computed key keeps PIE-B1002 after an INNER JOIN and on MySQL, as
before; the SQL of every query that emitted before is unchanged.

Under the bind-safe literal policy the `c` of such an `x * c` or `c * x`
is a slot, and `execute(values=...)` derives the key's facts again from
the bound values: bound to 0, the key is no longer one to one. Where the
executed query checks only because that key proves that its aggregate
reads no row a JOIN repeats, as `result` does over `let k = id * 2` with
`group by k, grp`, the bound SQL would count rows twice, so binding 0 is
PIE-R1004 `BINDING_INVALID` before any connection, as the MySQL `/` cell
refuses a divisor below 2. Such a query did not check before. Every other
binding binds as before: 0 where no such proof reads the key, as in a
reader without an aggregate or the grouped query executed itself, and
every value other than 0. A key such
as `id % 3` of a field that is no GROUP BY key, a filter
`grp == 1 or grp == 2`, `grp != 1` or `grp is not None`, and an equality
with a field that is no GROUP BY key, such as `where grp == id`, fix
nothing: such a program that counts a row twice stays PIE-S2333.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN whose `on` matches a grouped query's key once a GROUP BY key fixed by WHERE or HAVING, equal to another, computed from one by a closed `Int` form or computed from `Int` keys alone leaves it, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l; use `any(...)` for an input that only filters rows, or aggregate in a separate query first)`` | none: the query checks |
| PIE-R1004 | `execute(values=...)` of a bind-safe query, accepted only through the key of a GROUP BY `x * c` or `c * x` of a field as above, that binds 0 to that `c` | none: the query did not check (PIE-S2333) | `BINDING_INVALID`, before any connection |

No PIE code or detail is added.
