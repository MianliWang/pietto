### Emit a `let` whose whole value is one `any(...)`

In a project, `check --project` accepted a row `let` such as
`let paid = any(Pays(p, orders) for p in payments)`, but a table or query
without a JOIN did not emit it. With this relationship call, PostgreSQL and
MySQL answered `Invalid current planning roots.`, and DuckDB and SQLite ended
in an internal error that `except Exception` does not catch. With the test
written out, the answer was `PIE-B1003`, on PostgreSQL and MySQL with the
detail `expression_evidence_missing`.

Both spellings now emit the same SQL on PostgreSQL, MySQL and DuckDB, as in
[Boolean existence](../language.md#boolean-existence-with-any). SQLite refuses
them with `PIE-B1003`, as any other `any(...)` of a project. Other statements
keep their SQL. `select distinct` with an `order by` of such a `let` had the
same failure, where only the relationship call was affected, and emits too.

A `let` with `capture` lines that tests a captured field of a shape, such as
`people.home is None`, no longer refuses every table and query of the project
with `Project planning roots are unavailable.`; only its own query is refused,
with that query's blockers.

### Check a computed window key in a module with a relationship

`check --project` ended in an internal error when a module that declares or
imports a `relationship` had a window over a computed key, such as
`row_number() window(order by id + 1)`, in a query with `qualify` and no JOIN.
Every table and query of the project was then refused with
`Project planning roots are unavailable.` The window key keeps its place
beside the relationship now, in `select` and in `qualify`.

### Unnest a collection that another relation hands on

`check --project` ended in an internal error (`Unnest nested fields require one
exact Collect authority`) when a query unnested a collected field that its
relation only selects from another one, such as `rows = parent.nested`. It
checks now, and PostgreSQL emits it where the relation that hands the collection
on has a CROSS, INNER or LEFT JOIN, groups by the field or is a
`select distinct`. A relation that selects it without these is still BLOCKED
with PIE-B1003 `expression_evidence_missing`.

`emit-sql` also emits the Unnest of a relation with two collections behind
another JOIN, which was PIE-B1008 `internal_plan_ast_correspondence`, and
`compile_query` takes an Unnest in a `table`, which `emit-sql` had verified.
