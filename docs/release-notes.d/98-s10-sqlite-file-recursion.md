### Reachable vertices on the SQLite file route

In an explicit-module project, `sqlite_file` now runs verified queries
that use [`recursive union distinct` over source columns](../language.md#recursive-relation-lets).
Previously, `execute()` could fail with `PIE-R3003` (`engine_call_failed:23`).
[`check()`](../execution.md#data-checks) can also count and sample violations
over such a query. Each statement is authorized separately. The SQL and
the checks on source tables, columns and views are unchanged.
