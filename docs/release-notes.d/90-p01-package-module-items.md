### Package modules accept `def` and `relationship` items

A module of a PACKAGE_ROOT package may now import and export `def` and
`relationship` items. `pietto explain --project` no longer refuses each such
item with PIE-S2707 (`Unsupported module item: ...`); it still only parses
the package, so the items are not resolved or checked there. Every other
explain output, and every project that does not write such an item, is
unchanged. PIE-S2707 keeps its EXPLICIT_MODULES meanings and is not reused.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2707 | `explain --project` on a package module that imports or exports a `def` or `relationship` item | ERROR at each item | accepted |
