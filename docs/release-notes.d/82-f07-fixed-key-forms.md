### A WHERE that fixes a key by a `Text` literal, a `Float` cast or `not (x != c)`, and a reader's own WHERE, leave a project's key

In an EXPLICIT_MODULES project, a query without a JOIN reads four more
forms of WHERE that fix a value:

- A grouped query also leaves out of its key a GROUP BY key that a
  top-level `and` conjunct of WHERE or HAVING fixes as `x == c` of a
  `Text` key `x` and a `Text` literal, such as `where name == "a"`: every
  target compares it by its bytes (`COLLATE "C"`, `utf8mb4_0900_bin`,
  `COLLATE BINARY`, and the DuckDB route's empty default collation, which
  its session reads back), so the rows it keeps hold one string, which
  any collation groups once.
- WHERE fixes an `Int` key `x` as `Float(x) == c` with `c` an `Int` or
  `Float` literal below 2**53 in magnitude, such as
  `where Float(grp) == 1.0`: each `Int` up to 2**53 is its own double and
  any larger one casts to 2**53 or beyond, so one `Int` at most casts to
  `c`.
- Each of these and `x == c` of an `Int` key may also be written
  `not (x != c)`, as `where not (grp != 1)`: both keep the same rows, for
  both are NULL where `x` is.
- A query without a JOIN, grouped or not, reads its own WHERE the same
  way: a field of its input that such a conjunct, or `x is None`, fixes
  leaves each key of the input that holds it, which keeps the rest of
  that key as a key. A unique key that may hold NULL, whose NULL rows may
  repeat, leaves out only a field fixed to a value, never one that
  `x is None` fixes, and a WHERE that leaves every field out of a key, as
  `where id == 2` over a source keyed by `id`, keeps at most one row,
  keyed by no column.

So these programs, which `0.2.2` accepted through the first two outputs
of `p` and an earlier step of this release refused (see "A grouped query
is keyed by its GROUP BY items"), check again: `m` below, also with
`where 1 == grp`, `where grp == -1`, `where k > 0 and grp == 2`,
`where not (grp != 1)`, `where Float(grp) == 2.0`, `let g = grp` with
`where g == 1`, `where name == "b"` over `p` grouped by `key` and
`name`, or `where amt is None` over `p` grouped by `key` and `amt`; and
`p` with `where name == "a"` or `where not (name != "a")` with
`group by key, name`, with `where Float(grp) == 1.0`, `-1.0`, `-0.0`,
`1.5` or `where Float(amt) == 5.0`, with `where not (grp != 1)`, or with
`having name == "a"`:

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
    where grp == 1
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

These forms also check the programs that `0.2.2` refused: the same
`result` as a LEFT JOIN, `result` reading `p` itself with FROM where `p`
fixes the key, a query over `lhs` that JOINs `m` or `p` on both names of
its key, and a JOIN onto a query whose own WHERE fixes every column of
its input's key, such as `from rhs where id == 2`, grouped or not, which
keeps at most one row. On MySQL a `Float` cast in the input of an
aggregate over a JOIN stays PIE-B1003, as before; the SQL of every query
that emitted before is unchanged. `Float(x) == c` from 2**53 on (two
`Int` values cast to 9007199254740992.0), `Float(x) >= c`,
`not (x == c)`, `not` of `and` or `or`, `x != c`, `x > c`,
`x == c or y == d`, `x is not None` and `f == c` of a `Float` key `f`,
as `0.0 == -0.0`, fix nothing: such a program that counts a
row twice stays PIE-S2333. HAVING still reads no cast and no `not`
(PIE-S2327).

The bound of `Float(x) == c` reads the value of `c`. Under the bind-safe
literal policy `c` is a slot, and `execute(values=...)` derives the fix
again from the bound value: from 2**53 in magnitude on, `x` is not fixed.
Where the executed query checks only because that fix proves that its
aggregate reads no row a JOIN repeats, as `result` above does with `m`'s
`where Float(grp) == 2.0`, binding such a value, as
`9007199254740992.0`, is PIE-R1004 `BINDING_INVALID` before any
connection (see [Execution](../execution.md#values)). This refuses a
binding that `0.2.2` accepted: on PostgreSQL `0.2.2` compiled the
programs it accepted through the first two outputs of `p`, as `result`
above, and bound such a value, under which their count could read a row
twice; it refused the other programs. Every other binding binds as
before: such a value where no such proof reads the fix, as in a query
without an aggregate or the grouped query executed itself, and every
value below 2**53 in magnitude.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN whose `on` matches a key that one of these forms leaves, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l; match a unique key of m in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)``; `0.2.2` checked the programs it accepted, as above | none: the query checks |
| PIE-S2333 | a refused aggregate over a JOIN onto a query that one of these forms now keys, as a reader of `from rhs where id == 2`, where matching a unique key of the other input would still prove it | ``; match unique keys of lhs and r in `on`, use `any(...)` ...`` | ``; match a unique key of lhs in `on`, use `any(...)` ...`` |
| PIE-R1004 | `execute(values=...)` of a bind-safe query, accepted only through a key that `Float(x) == c` leaves as above, that binds `c` to 2**53 or more in magnitude | in a program `0.2.2` accepted, as `result` above, the value bound on PostgreSQL, and the count could read a row twice; in the others none: the query did not check (PIE-S2333) | `BINDING_INVALID`, before any connection |

No PIE code or detail is added.
