### Package modules accept `def` and `relationship` items

A module of a PACKAGE_ROOT package may now import and export `def` and
`relationship` items. `pietto explain --project` no longer refuses each such
item with PIE-S2707 (`Unsupported module item: ...`), and every command that
reads a package-root project resolves and checks them. Every project that
does not write such an item is unchanged in this respect. PIE-S2707 keeps its
EXPLICIT_MODULES meanings and is not reused.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2707 | `explain --project` on a package module that imports or exports a `def` or `relationship` item | ERROR at each item | accepted |
