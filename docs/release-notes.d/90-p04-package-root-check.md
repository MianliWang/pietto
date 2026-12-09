### `check --project` on package-root projects

`pietto check --project` now checks a package-root project
(`schema_version = 4`) with its whole package tree: every module of every
package is parsed once, from the bytes its pinned `sha256` verified, and
checked as an explicit module under its project-relative path (the package
directory, `/`, its asset path), which names it in `inputs`, in every
diagnostic and in text output. Any error in any module fails the check.
`collect` and `unnest` in a package module stay refused as `PIE-S2801`. A
package tree that cannot be loaded is reported as `cli_errors` only, with
`inputs: []` and exit 2, with the messages `explain --project` gives the same
failure: a stale pin as `project_resource` and a module over the size limit
or not valid UTF-8 as `source_read`, explain's kinds too, and a dependency
cycle, conflict or diamond as `project_path`, which explain reports under a
code of its own. Three refusals explain never reaches are `project_path`
too: two packages' modules at one path, one physical file listed by two
packages, and a dependency path that resolves to no valid project path.
`pietto check DIR` and `pietto emit-sql DIR` on such a directory now hint at
`--project`. `pietto lsp`, `fmt --project` and the relation columns of
`explain --project` still refuse the root, and `schema_version = 3` stays
refused; the shared refusal now names the commands that read a schema 4 root.
Every other project checks exactly as before.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `check --project` | `schema_version = 4` root | exit 2, `config_schema` | checked with its package tree; exit 0, 1 or 2 |
| `check DIR`, `emit-sql DIR` | `DIR/pietto.toml` with `schema_version = 4` | no hint | `hint: for a project use pietto ... --project DIR` |
| `check --project`, `emit-sql --project`, `pietto lsp` | `schema_version = 3` root; `pietto lsp` on a `schema_version = 4` root | `config_schema`: `check --project reads schema_version 1 or 2 projects and emit-sql --project schema_version 2 ones; this schema_version N package-root project is read by explain --project...` | `config_schema`: `check --project reads schema_version 1, 2 or 4 projects and emit-sql --project schema_version 2 or 4 ones; this schema_version N package-root project is read by check --project, emit-sql --project and explain --project...` |
