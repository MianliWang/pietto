### `pietto.interop` and the result format are frozen

From `0.2.3` the contract of `pietto.interop` is frozen within `0.2.x`: its
six functions and what each returns, what each admits, the order of its
errors and its five `interop-*` extras with their pins
([Python interoperability](../interop.md)). A pin moves only after the cells
that it covers are requalified, with the move in the release notes' upgrade
section, and a function added later may raise a `ValueError` for a value
after the order that the six keep. The guide and the module are no longer
marked alpha. The Arrow result format of `pietto.execution` is frozen the
same way, a collected field's `list<item: struct<...> not null>` included
([Results](../execution.md#results)).

These stay unsupported, each now stated where its form is documented, with
the code or detail that refuses it:

- a field nested beyond one level, in each `pietto.interop` function that
  reads it (a `ValueError` whose fix is `leave it out of the query`); no
  Pietto query makes one, since collecting a collected field is PIE-S2803;
- a collection on MySQL (PIE-B1003 `collect_not_admitted_on_target` and
  `unnest_not_admitted_on_target`), on DuckDB and SQLite (PIE-B1003
  `duckdb_relation_shape_not_admitted` with `duckdb_projection_not_admitted`,
  and `sqlite_relation_shape_not_admitted`), on `postgres_adbc` (PIE-R1003
  `COLLECTION_ROUTE`), in R2's `save_recoverable` and `recover` (PIE-R1004
  `PUBLIC_R2_COLLECTION`) and in `relay_live` (PIE-R1004 `COLLECTION_ENTRY`)
  ([Bounded Collect and Unnest](../execution.md#bounded-collect-and-unnest));
- ROLLUP, CUBE and GROUPING SETS (PIE-P1000), a fan-out that Pietto would
  repair itself (PIE-S2381 in a single file, PIE-S2333 with its cause in a
  project) and a public aggregate state (an aggregate in another is
  PIE-S2311) ([Aggregates and grouping](../language.md#aggregates-and-grouping));
- project `matches(...)`, `Decimal` division and `avg`, and `round` of a
  `Float` with digits, on each target with its code
  ([emission rules](../project-package.md#emission-rules)).

The [`Float` law](../language.md#float-values) now states its PostgreSQL
side as the `Int` law does: whether and when PostgreSQL fails a statement
over an out-of-range value that the plan may leave uncomputed depends on the
plan, and no wrong value is returned. The language reference also states
that Nullability v1 and the exact numeric rules freeze with `0.2.3`.

The project guide no longer says that `check --project` accepts every
`Decimal` division: a SELECT item that reads a `Decimal` quotient fails it
with the bare PIE-S2333.

No behavior, SQL, diagnostic or JSON output changes.
