### Typed VALUES and local relations in a PostgreSQL file

Single-file `check` and PostgreSQL `emit-sql` now accept fixed rows with
typed columns. For example, `values(id: Int, label: Text | None)` declares
an empty relation. Add a colon and indented rows for a nonempty one.
Duplicate rows keep their multiplicity. A typed `Float` cell preserves
the sign of `-0.0`. Invalid rows now receive specific VALUES diagnostics,
such as PIE-S2364 for `None` in an `Int` column.

A `let name:` block can name an intermediate relation inside one table or
query. Repeated reads share one CTE and the block produces no separate
statement. A cycle gives PIE-S2302 and an unused block gives PIE-S2359.
Keep `any(...)` filters in declarations without local relation blocks.
See [single-file relations](../language.md#typed-values-and-local-relations-in-a-single-file)
for the limits. Files with non-PostgreSQL sources, single-file `explain`,
MySQL and SQLite emission and schema-version-1 projects keep PIE-S2345
and PIE-S2347. Captures, set operations and query header parameters still
require a project.
