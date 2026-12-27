### Queries read the members of a model

A query reads the paths, dimensions and measures of a model as it reads fields:

```pietto
query by_nation:
    from orders
    group by customer.nation.n_name
    select:
        customer.nation.n_name
        order_count
        order_total
```

- A path is one LEFT JOIN, however often the query reads it, and the SQL is that of the same query with the JOINs
  written out, on PostgreSQL, MySQL, DuckDB and SQLite, in files and in projects. A module that reads a model needs no
  import of the relations and relationships behind it.
- `any(l.l_shipmode == "AIR" for l in lines)` asks whether a path reaches a row.
- A `let` may have the name of a path: after `let customer = customer.c_mktsegment`, `customer` is the `let` and
  `customer.c_nationkey` a field over the path.
- A measure takes each row of its relation once in each group, and a `sum` of a measure over no rows is 0.
- In `sum(1 for x in group if x.x < 2)`, the field `x` belongs to the measure's input even when
  a path joins the same relation again. The row variable can also share a name with a dimension.
  In `any(x.p.x < 3 for x in group)`, the measure follows path `p` from that row, whatever
  the name of its relation.
- A project keeps the source of an aggregate argument that tests a relationship, as in
  `sum(1 if Active(orders) else 0)`. Building the SQL could fail when that argument was copied.
  An imported measure uses the relationship its model calls, even if the reader declares
  another relationship of that name.
- `min` and `max` of a dimension take whatever it computes; an aggregate that no query takes, as `sum(year(o_orderdate))`, is
  PIE-S2315 at the read, with the name of the measure.
- New refusals, each at the read: a name with two meanings (PIE-S2905), a field over a path to many rows that has no one value
  there (PIE-S2906), a measure whose missing rows nothing tells (PIE-S2907), and a member in the `on` of a JOIN or a path as a value (PIE-S2909).
- PIE-S2381 and PIE-S2333 name a measure that counts each row once, where the model has one. A `count()`, or a count by
  a test such as `sum(1 for o in group if TEST)` or `sum(flag)` of a dimension `flag = 1 if TEST else 0`, beside a path to
  many rows is refused with it.
- A `check` reads members as a query does, in its body and in `ensure`. `select order_count` without a `group by` makes its
  rows one group, as `select n = count()` does. An unselected measure in `ensure` gives PIE-S2808 at the read.
- A block with relation lets refuses `any(... for l in orders.lines)` with PIE-S2334 just as it refuses the bare path.
  A separate block can still test the path.
- A count or sum in a table can mark its row as present even when an outer JOIN in the table finds no match
  or a subtotal omits a key of the same name on another input.
- PIE-S2102 gives the import of the model that has the unknown name.
- The JSON of `emit-sql` has the member [`measures`](../spec/project-cli-json-v2.md#measures) for a query that reads one.
- `sum(o.f for o in group if TEST)` and `sum(1 for o in group if TEST)` are accepted over JOIN rows too, where `f` may be a
  `Decimal` or `Float`, and `o` has the fields and the dimensions of every input; these were PIE-S2334.

- Rule set `v2` narrows a statement of a file beside a `check` over a table that the statement does not read, which
  it left as written.

In a project an aggregate in the `order by` of a query over JOIN rows is PIE-S2308 at that key, as in a file; it was PIE-S2333
at the query without a cause. In an `any(...)` predicate a row hides the input of its name even if the row
lacks the field. It also hides outer rows of that name. A path after `in` still reads the query input.
A bare field that only one visible input has reads that input, including in project lineage.
[Reading members in queries](../language.md#reading-members-in-queries) has the rules.
