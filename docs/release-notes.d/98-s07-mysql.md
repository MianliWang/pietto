### MySQL membership tests under `materialization=off`

For a project query over plain source fields, MySQL SQL can read a
one-column `Int` relation through `SELECT DISTINCT` when a nullable
`not in` or a membership test in a result or under `or` would otherwise
scan it repeatedly. This retains NULLs, empty inputs and the original
rows for other readers. For a nested `any` over such a filtered relation,
Pietto can also compare the inner `EXISTS` with zero to let MySQL hash
the outer equality. Both forms keep the statement's correctness settings.
The [conditions and timings](../language.md#mysql-tests-stored-together)
include a case where the indexed plan took longer. No new syntax or
refusal applies.

### MySQL window compilation

File queries reuse the rendered window clause and release single-use
window text before writing the select list. Both window strategies keep
their checks against the statement budget. SQL, diagnostics and the
64 MiB statement limit are unchanged.
