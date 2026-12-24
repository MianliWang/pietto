### Declare data rules with `check` blocks

A module can now declare a data rule as a top-level `check NAME:` block: the
clauses of a query body, `from`, JOINs, `let`, `where`, `group by`, `select` and
`having`, ending with `ensure CONDITION`. Each row of the body, or each group
where the body groups, must make the condition true; false or None is a
violation, so a field that may be None needs `x is None or`.

```pietto
check lines_have_orders:
    from lineitem
    ensure any(LineOrder(lineitem, o) for o in orders)

check one_row_per_order:
    from orders
    group by o_orderkey
    ensure count() == 1
```

`pietto check`, `pietto check --project`, `pietto fmt` and the editor server read
checks: a check's errors are reported where they stand, and its symbol has the
detail `check NAME`. Every other command that checks a file or project
(`emit-sql`, `explain`, `capabilities`, `export-dbt`, `emit-change`, the compile
APIs) refuses one with an invalid check as `check` does. The new PIE-S2808
refuses a check whose condition is not `Bool`, whose condition over groups
reads outside them, whose condition after a window holds `any(...)`, `now()`,
an `exists`, `scalar` or `in` relation read or a nested relation field, or
whose `select` holds a `collect` output or a nested relation field, and every
check of a file or project whose checks could not be analysed, such as one
with a condition deeper than a query's WHERE may be. A condition's read of a
`select` output that an input field also names is the ORDER BY ambiguity
PIE-S2102. PIE-S2001 refuses a check named
like another check or a table or query of its module, or of any module of a
schema-1 project (``Duplicate symbol name in check namespace: NAME``). A check
body refuses `order by`, `limit`, `qualify`, set operations, `values`, relation
lets (PIE-P1000 where they stand) and `select distinct` (PIE-P1000 at
`distinct`). No declaration reads a check, and no check changes the SQL or the
result of a query; no command emits or runs a check in this release.

Upgrading: a top-level line that starts `check NAME:` was a syntax error and is
now a check block; `check` stays a name everywhere else, such as a field or a
shape's `check(...)` item. Recovery from a syntax error now resumes at a `check`
where a declaration may start, as at any other declaration keyword, so such a
file can report a later error that earlier releases did not reach, such as a missing
`select:` clause.

A `schema_version = 1` project is now held to the single-file limits: 450 nested
levels in an expression, and chains such as 492 tables that each read one defined
after it. Its files are analyzed as one, and past a limit `check --project`,
`emit-change --project` and the editor skipped that analysis without a word, so
`where amount` over a Float passed beside a WHERE of 450 terms. They now report
`PIE-S2006` over the file that nests deepest. To check such a project, put
parentheses around the halves of a long expression, `(a and b) and (c and d)`,
which work in every clause, and define each table or type alias before the one
that reads it.
