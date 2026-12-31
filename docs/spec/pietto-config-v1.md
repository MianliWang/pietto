# Pietto Project Configuration v1

## Status

This document is the implemented contract of the `pietto.toml` project
configuration file. It replaces the Phase 8 design candidate that earlier
versions of this page described: the implementation accepts `schema_version`
1 to 4, has no `[project]` table, and treats `[sources].exclude` as optional.
Project configuration never changes single-file command meaning; single-file
CLI JSON remains version 1, while project check uses the separate
[version 2 envelope](project-cli-json-v2.md).

## Filename And Placement

The file is exactly `pietto.toml` at the root that a project command names
with `--project ROOT`. Pietto does not search parent directories, and a
directory given as a single-file path is not a project. There is no
configless project mode and no `--config` option.

The file must be a regular file, not a symbolic link, and UTF-8 TOML without
a byte-order mark. It is
read through the pinned project root, like the project sources (see
[Trusted source identity](../project-package.md#trusted-source-identity)).

## Schema Version

`schema_version` is a required top-level integer: `1`, `2`, `3` or `4`. A
string, a float, a Boolean, a missing value or another integer is
`config_schema`. The integer is the complete schema identifier: there is no
minor version, feature negotiation or silent migration, and changing the
number alone does not convert a project.

| `schema_version` | Mode | Top-level keys | Read by |
|---|---|---|---|
| `1` | legacy-flat | `schema_version`, `[sources]` | `check --project`, `emit-change --project` |
| `2` | explicit modules | `schema_version`, `[sources]`, `[contract]` | `check --project`, `emit-sql --project`, `emit-change --project`, `explain --project`, `fmt --project` |
| `3` | package root | `schema_version`, `[package]` | no command; set `4` and add an empty `[capability_environment]` to check, emit or explain it |
| `4` | package root with a capability environment | `schema_version`, `[package]`, `[capability_environment]`, `[contract]` | `check --project`, `emit-sql --project`, `explain --project`, `fmt --project` (the root package's modules), `pietto lsp` (`check`, `emit-sql`, `fmt` and `lsp`, and `explain`'s relation columns, from `0.2.5`) |

The last column names the main commands.
[Projects and packages](../project-package.md#schema-compatibility) says which
versions other commands read, and describes what each mode checks.

## Strict Key Policy

Parsing rejects, as `config_schema` at `pietto.toml`:

- an unknown top-level key, or one that the selected schema version does not
  use, such as `[sources]` in schema 3 or 4, `[package]` in schema 1 or 2,
  `[contract]` in schema 1 or 3, or `[project]` in any version;
- an unknown key inside a known table;
- a known key with the wrong TOML type.

Duplicate keys or tables are TOML errors (`config_parse`). Unknown keys are
never ignored or retained. A suggestion may accompany an error, but it never
turns an invalid key into an accepted one.

The SQL dialect is not configuration: `emit-sql --project` requires an
explicit `--dialect`, also in a project whose [contract table](#contract-table)
names the files of one database family only.

## Sources Table

Schema 1 and 2 require a `[sources]` table with only these keys:

| Key | Type | Rule |
|---|---|---|
| `include` | array of strings | Required and non-empty; the source-selection patterns |
| `exclude` | array of strings | Optional, default `[]`; a path that any of these patterns matches is not selected |

```toml
schema_version = 2

[sources]
include = ["models/**/*.pietto"]
exclude = ["models/scratch/*.pietto"]
```

[Project invocation and configuration](../project-package.md#project-invocation-and-configuration)
specifies the pattern syntax, the `.pietto`-only and hidden-file rules,
exclusion precedence, symbolic links, duplicate files and ordering.

## Package Table

Schema 3 and 4 require an exact `[package]` root table with these non-empty
string keys and no other:

| Key | Rule |
|---|---|
| `path` | Required: `"."` or a normalized project-relative directory that holds `pietto-package.toml` |
| `namespace` | Required; must equal the manifest's `namespace` |
| `name` | Required; must equal the manifest's `name` |
| `version` | Required: a strict SemVer 2.0.0 release that must equal the manifest's `version` |
| `sha256` | Optional (from `0.2.5`): 64 lowercase hexadecimal characters, the whole-package content digest |

Without `sha256` the root package is read under every trusted-read rule but
compared with no pin. With it, the root's content must match it, and a
mismatch is `project_resource` with a message that states the digest found
(`(found <64 hex>)`). Every `[[dependencies]]` pin of a package manifest stays
required and checked, and its mismatch states no digest.

[Laying out a package-root project](../project-package.md#laying-out-a-package-root-project)
gives a complete example, the manifest keys, and a script that computes the
digest.

## Capability Environment Table

Schema 4 also requires an exact `[capability_environment]` root table, which
may be empty. Its optional arrays are `[[capability_environment.profiles]]`,
each with optional `[[capability_environment.profiles.facts]]`, and
`[[capability_environment.targets]]`, each with optional
`[[capability_environment.targets.overlays]]`, each written as an
array-of-tables header of these bare keys, never as an inline array or with a
quoted key. There is no implicit or default profile or target.
These are all the keys; an unknown key, a missing required key, a blank
string or a value outside the listed ones is `config_schema`:

- A profile: `namespace`, `name`, `release`, `kind` (`base` or `overlay`),
  `database_family` and `database_release`, each a required nonblank
  string, and its optional `facts`. An `overlay` profile also requires
  `extension_identity`, `extension_release`, `base_namespace`, `base_name`
  and `base_release`, nonblank strings that a `base` profile must not have.
- A fact: `support` (`supported` or `explicitly_unsupported`), `domain`
  (`logical_type`, `literal`, `parameter`, `scalar_function`,
  `unary_operator`, `binary_operator`, `comparison`, `null_test`, `clause`,
  `aggregate`, `window_function`, `expression_stage`, `conversion`,
  `dialect_lowering` or `extension_signature`) and `operands`, an array of
  nonblank strings, are required; `subject`, `operation`, `context`,
  `dialect` and `extension` are optional nonblank strings. A fact names
  `subject` or `operation`, `extension` only beside `dialect`, and no two
  facts of one profile have the same `support` and key.
- A target: `database_family`, `database_release`,
  `base_profile_namespace`, `base_profile_name` and
  `base_profile_release`, each a required nonblank string, and its optional
  `overlays`.
- A target overlay: `namespace`, `name` and `release`, each a required
  nonblank string.

From `0.2.5` every command checks only this structure. The table appears in
no output; a profile or target is not checked against another, such as a
target's base profile against the profiles declared; and nothing that
`check`, `emit-sql` or `explain` does depends on it. `0.2.4` and earlier
evaluated it in `explain --project` only, a capability-portability report
that `0.2.5` retired with the refusals that only it made
([roadmap](../roadmap.md#package-compilation-pc)).

## Contract Table

Schema 2 and 4 may have a `[contract]` table. It holds one table for each
database family that the project targets, `[contract.postgres]`,
`[contract.mysql]`, `[contract.duckdb]` and `[contract.sqlite]`, and nothing
else: another family, or a key directly under `[contract]`, is
`config_schema`. There is no default family. Each family's table has only
these keys, both optional:

| Key | Names |
|---|---|
| `emission_contract` | the [emission contract](../project-package.md#emission-contract-values) of the family; the file may be absent until a draft writes it |
| `snapshot` | a [catalog snapshot](contract-snapshot-v1.md#the-snapshot) of the family's database |

```toml
schema_version = 2

[sources]
include = ["models/**/*.pietto"]

[contract.postgres]
emission_contract = "contracts/postgres.json"
snapshot = "snapshots/postgres.json"

[contract.mysql]
emission_contract = "contracts/mysql.json"
snapshot = "snapshots/mysql.json"
```

Each value is a normalized project-relative file path with `/` separators; an
absolute path or one with an empty, `.` or `..` part is `project_path`.
Reading the configuration opens neither file, so a missing or invalid one is
no configuration error. `pietto lsp` reads them, through the pinned project
root and never through a symbolic link, for its
[contract help](lsp-editor-facts-v1.md#contract-help). [`pietto package
update`](../project-package.md#what-a-new-version-changes) reads the
`snapshot` in the same way, for the entries that it reports. Every other
command takes its contract and its snapshots from its own options, such as
`--emission-contract`.

## Non-Executable Contract

`pietto.toml` never provides:

- command, build, lifecycle, pre-check, or post-emit hooks;
- shell commands or subprocess arguments;
- executable plugins or extension loading;
- arbitrary Python or module loading;
- expression evaluation or dynamic code evaluation;
- environment-variable interpolation or expansion;
- network requests or remote includes;
- includes from arbitrary filesystem paths;
- runtime, connector, SQL, or database execution.

String values are literal configuration data. Text such as `$HOME`,
`${TOKEN}`, `%USERPROFILE%`, or `$(command)` is never expanded or executed.

## Secrets And Database Boundary

The configuration accepts no credentials, passwords, API keys, access tokens,
database or connector URLs, secret references, network destinations, database
roles, transaction settings or execution permissions. Project configuration is
not an indirect entry point for SQL execution, database connections or
network access.

## Resource Limits

The configuration has no resource-budget setting. The limits are fixed. Two are per
file: each selected source holds at most 1 MiB (1,048,576 bytes) of UTF-8
(`PIE-P1006`) and 200,000 tokens (`PIE-P1007`). Two are shared by the files of the
project: 200,000 expressions that
[nested comparison chains](../language.md#nested-chain-limit) write again
(`PIE-P1000`) and 1,000,000 expression nodes that
[expansions](../language.md#expansion-limit) add (`PIE-S2399`). There is no limit on the
number of selected files, their total size, or the size of `pietto.toml`.
TOML nested too deeply to load is `project_resource`.

## Output And Artifacts

The configuration has no output table and no output-path field, and reading it
never writes a file. Project `emit-sql` writes a file only for an explicit
`--output FILE` (see the
[Slice13 contract](phase66-slice13-project-emit-sql-cli-explicit-contract-atomic-output-v1.md)).

## Errors

Configuration failures are project CLI errors. A `config_*` or
`project_resource` error, and a selection that matches no `.pietto` file, has
the `path` `"pietto.toml"`; an invalid pattern, `[package].path` or
`[contract.FAMILY]` path error has the offending pattern or path:

| Kind | Cause |
|---|---|
| `config_read` | The file is absent, not a regular file, a symbolic link, unreadable, or changed while it was read |
| `config_parse` | The bytes are not UTF-8, start with a UTF-8 byte-order mark, or are not valid TOML that Python's `tomllib` loads, such as a decimal integer longer than 4300 digits |
| `config_schema` | The document breaks the schema rules above |
| `project_path` | A `[sources]` pattern, `[package].path` or a `[contract.FAMILY]` file is not a normalized project-relative path with `/` separators |
| `project_glob` | A `[sources]` pattern uses unsupported glob syntax, or source selection fails, for example because it matches no `.pietto` file |
| `project_resource` | The TOML is nested too deeply to load |

The [project CLI error object](project-cli-json-v2.md#cli-error-object)
defines the JSON shape.
