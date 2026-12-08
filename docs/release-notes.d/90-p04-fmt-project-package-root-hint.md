### `fmt --project` on `schema_version = 3` roots

`pietto fmt --project` still refuses a `schema_version = 3` package-root
project with `config_schema` and writes nothing, but its hint now says to
format each package module with `pietto fmt FILE`. It no longer suggests a
`schema_version = 2` `pietto.toml` in the package directory, which for a root
package at `.` would replace the project's own configuration.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `fmt --project` | `schema_version = 3` root | `config_schema`: `fmt --project needs schema_version = 2 (explicit modules); this project uses schema_version N. Select the package's modules with a schema_version = 2 pietto.toml in the package directory.` | `config_schema`: `fmt --project needs schema_version = 2 (explicit modules); this project uses schema_version N. Format each package module with pietto fmt FILE.` |
