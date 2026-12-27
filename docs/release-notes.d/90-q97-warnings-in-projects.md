### A project gives the warnings of a single file

`pietto check --project` was silent about five habits that `pietto check FILE` warns of.
An EXPLICIT_MODULES project and a package root now give each of them too, at the same
expression, in every module that they check, and so does the editor:

| Code | What it says |
| --- | --- |
| `PIE-S2106` | `/` of two `Int` values truncates |
| `PIE-S2107` | a `None` in an `in` or `not in` list never matches |
| `PIE-S2115` | a `round` rounds a quotient or an average a second time, also one that an earlier table or query computes |
| `PIE-S2384` | `not in` is never true for a field that is `None` |
| `PIE-S2388` | `count` of a `Bool` counts the False rows too |

`PIE-S2383`, a `where` test that drops the rows a `left join` keeps, came in a project only
beside exactly one JOIN. It now looks at each `left join` of a query, `asof left join` and
`left join` of an `unnest` included, and matches a test by the input that it reads, so a
self-join warns for the right side alone. A LEGACY_FLAT project gives `PIE-S2384` too.

`PIE-S2385` comes in a project where the SQL of every target refuses a relation: beside an
output that is `None` without a type, now also at a window with `ignore nulls` or
`from last`, and at an operation over `None` alone in a `where`, an `on`, an order or a
query with a JOIN.

A text names only forms that emit where it is read. In a project `PIE-S2106` names
`Float(x) / y`, for `100 / n` `x / Float(y)`, and for `7 / 2` the number itself. In a
`def` it says to take the values as `Float` parameters, unless a value like `x % 3` needs an
`Int` one, and where a query's header parameter is divided it adds how MySQL takes one.
One text changes in a single file too, for a place where the form that it named is refused:

```pietto PIE-S2388
shape Order:
    customer_id: Int
    amount: Int
    paid: Bool

source orders: Order = postgres.table("orders")

query totals:
    from orders
    group by customer_id
    select:
        customer_id
        share = count(paid) * 100
```

- `share`: ``select `sum(1 for o in group if o.paid)` by itself and compute with it in a
  query that reads this one``. Over JOIN rows the text names two queries, and for the name of a
  `let` it names the field.

No warning changes an exit code, the SQL or a document's `ok`. A project's JSON documents
list the new warnings among their `diagnostics`, in the order of the source.

An emission document of a project, and its text, no longer lists the warnings of tables and
queries that its statement does not read, nor those inside a `check` block, a `check` of a
shape or a type's `ensure` unless the document is that rule's. Every error, and every warning
elsewhere, as in a `def`, stands in each. Before, each document of `emit-sql --project --all`
repeated every warning of the project, so that a project of some hundred queries could reach
the limit of 64 MiB by its warnings alone; now only hundreds of warnings in `def`s and derived
fields beside hundreds of queries can. `pietto check --project` and `explain` list them all, as
before. The same holds for `--kind check`, for `compile_sql` and for `compile_all_sql`.

`PIE-S2383` and `PIE-S2384` read a query that has a window inside a larger value as it is
written: a `where note is not None` silences `note not in (...)` beside such a window too, in
single files and projects.
