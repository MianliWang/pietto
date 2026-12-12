### `--all` selectors that match no owner

`emit-sql --project --all`, and `compile_all_sql`, whose selectors match
no owner said `No public project owner matches the supplied selectors.`,
although a batch emits every module-level table and query, exported or
not. It now says `No project owner matches the supplied selectors.`, and
when `--module` names a module of a dependency package, it says what a
single owner's selection says: `deps/model/model.pietto is a module of
dependency package example/model@1.0.0; emit-sql --project emits only the
root package's tables and queries.` Both stay `INPUT_REJECTED` (exit 2)
with the error kind `emission_selector`. `compile_all_sql`'s docstring
now says `every module-level table and query, exported or not` too.
