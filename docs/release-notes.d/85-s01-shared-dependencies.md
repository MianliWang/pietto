### Packages share a dependency that they declare alike

Two packages of a `schema_version = 4` package tree may now declare one
dependency: when their `[[dependencies]]` entries name the same namespace,
name, version and `sha256` and their paths resolve to the same
project-relative path, such as `deps/model` in the root's manifest and
`../model` in `deps/queries/pietto-package.toml`, the dependency is one
package, verified and checked once, and each of them imports it with its own
`package:` target. `check`, `emit-sql`, `explain` and `fmt` with
`--project`, `pietto lsp`, `pietto.compiler.compile_sql` and `compile_all_sql`,
and `pietto.execution.compile_query` read such a tree. `0.2.6` and earlier
refuse it as `project_path`
`Dependency diamond: ... the no-winner policy rejects deduplication.`, a text
that no command gives any more.

Entries that differ still refuse the tree, as
[Projects and packages](../project-package.md#what-is-checked) lists: another
version or `sha256`, two directories for one namespace and name, one
directory at two project paths, or a package's second entry for the
dependency that differs from its first in path or `source`. Pietto selects no
version: two versions of one package in a tree stay refused. A conflict now
names every entry that reached the package, in the order the graph is
walked, then the conflicting one, where it named only the first and the
conflicting one; a stale pin in one of two entries is refused naming its
declarer, as its own `project_resource` when its entry is reached first and
as a conflict otherwise.

| Case | Before | After |
| --- | --- | --- |
| two packages declare one dependency alike | `project_path`: `Dependency diamond: ...` | accepted: one package with an edge from each |
| a conflict after a package accepted two entries | names the first entry and the conflicting one | names all three |

In the conformance corpus, the five cells of
`harvest-project/120f92471068713e` (`check --project` JSON and text,
`fmt --project --check`, and `explain --project` JSON and text), a tree whose
root module does not parse and whose packages share a dependency, now report
the root module's PIE-P1000 diagnostics (exit 1) instead of the diamond
refusal (exit 2); they stay registered differences from `0.2.3` (RG-PC-1,
RG-PC2-1, RG-PC2-3).
