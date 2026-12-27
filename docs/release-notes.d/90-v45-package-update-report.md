### See what an updated package changes

- `pietto package update` also reports what the version that it took changes,
  as text and in members of its JSON document:
  - `exports`: each declaration that the package exports and that was added,
    removed or changed, with the fields and types that differ. A query whose
    text is the same is listed when a table, function, constant or type that it
    uses has changed, also one that the package does not export. A field counts
    as changed too when its enum has other labels or an `ensure` of its type
    has changed. A declaration that only moved to another module of the package
    counts as the same.
  - `contracts`: each source of the project whose emission contract entry is
    out of date, with the fields to add, drop or retype. When
    `[contract.FAMILY]` in `pietto.toml` names a catalog snapshot, the new entry
    is drafted from it. No contract file is written.
  - `readers`: every output, filter, join and other row role that reads a
    changed field, as `pietto explain --lineage --uses` lists them.
- A project that is already written for the new version does not check before
  the update. The package is then compared alone, and `compared` says `package`.
  See [What a new version
  changes](../project-package.md#what-a-new-version-changes).
