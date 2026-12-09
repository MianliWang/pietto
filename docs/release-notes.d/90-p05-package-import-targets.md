### Imports across packages

In a package-root project (`schema_version = 4`), a module imports from a
package that its own package declares in `[[dependencies]]` with a
`package:` target: the dependency's namespace and name, and the path of the
module in that package, each separated by `/`. Every kind crosses (`type`,
`enum`, `shape`, `source`, `table`, `query`, `def` and `relationship`), and an
importer sees every export of every module of a direct dependency, re-exports
included. Inside a package a target stays the path of a module of that
package, relative to the package directory; it is never read as a
project-relative path. `check --project` and `emit-sql --project` read these
targets once they compile a package-root project; `explain --project` still
only parses them. A `package:` target in a `schema_version = 2` project or a
single file reads as it did.

```pietto
from "package:example/model/shop.pietto" import def large, relationship PlacedBy
```

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2701 | a `package:` target naming a module of a direct dependency | not reachable (schema 4 refused) | resolved |
| PIE-S2701 | a dependency of a dependency, the importer's own package, or a project-relative path in a package module | not reachable (schema 4 refused) | ERROR at the target, suggesting only targets the module can write |
| PIE-S2701 | a `package:` target that two direct dependencies spell (a namespace or name containing `/`) | not reachable (schema 4 refused) | ERROR naming every candidate; none chosen |
