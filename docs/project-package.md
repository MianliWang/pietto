# Projects and packages

Pietto checks a local project at the root you specify. Checking and
compiling work offline. To download pinned dependencies, use
[`pietto fetch`](#fetching-dependencies) explicitly. A project grants
no authority to execute SQL.

| Task | Start here |
| --- | --- |
| Start a project | [Configuration](#project-invocation-and-configuration) · [Schema versions](#schema-compatibility) · [Modules](#modules) |
| Share definitions | [Package layout](#laying-out-a-package-root-project) · [Compilation](#compiling-a-package-root-project) · [Fetching dependencies](#fetching-dependencies) |
| Review a query | [List columns](#listing-relation-columns) · [Emit SQL](#project-sql-emission) · [Map physical fields](#emission-contract-values) |
| Export models and reports | [dbt package](#exporting-a-dbt-package) · [Cube YAML](#exporting-a-cube-model) · [SQLite Cube reports](spec/cube-export-v1.md#sqlite-reports) |
| Review a change | [Change blocks](language.md#change-blocks) · [Select a module and change](spec/cli-json-v1.md#emit-change) |
| Install a wheel | [Installation](#installing-a-release) · [Route dependencies](execution.md#install) |

## Project invocation and configuration

Project commands receive an explicit root:

```bash
pietto check --project PATH
```

Pietto does not silently discover a project from the working directory.
Configuration is declarative and fail closed. The current schema and JSON
contracts are [configuration v1](spec/pietto-config-v1.md) and
[project CLI/JSON v2](spec/project-cli-json-v2.md).

A minimal configuration, `pietto.toml` at the root, selects the files of an
explicit-module project:

```toml
schema_version = 2

[sources]
include = ["models/*.pietto"]
```

`exclude` is optional and defaults to `[]`. Use explicit modules for
JOINs, `any(...)` and `emit-sql --project`. Schema 2 selects local modules.
[Schema 4](#compiling-a-package-root-project) also supports dependencies.
`schema_version = 1` selects the older legacy-flat mode, which checks no
JOIN and no `any(...)` and emits no SQL; keep it only for an existing
legacy-flat project (see [Schema compatibility](#schema-compatibility)).

Selection is deterministic and project-relative. Paths use `/`, are checked
lexically, and are contained by the pinned root before trusted reads. A
`[sources]` pattern follows these rules:

- It is relative to the project root and uses `/`. It may not be empty,
  absolute, a drive or UNC path, end with `/`, contain a backslash, `$`, a
  backtick, or an empty, `.` or `..` segment, or have a segment that starts
  with `~` or `!`.
- `*` matches any characters inside one path segment, and `?` matches exactly
  one character. A segment that is exactly `**` matches any number of whole
  path segments, including none. Brackets, braces, extended globs such as `@(...)`, and `**`
  inside a longer segment, such as `a**b`, are rejected.
- Only files whose names end in `.pietto` are selected, so `models/*`
  selects the `.pietto` files in `models/`.
- A file or directory whose name starts with `.` matches only a pattern segment
  that also starts with `.`. `*`, `?` and `**` never match it, so `**` does
  not enter hidden directories.
- A path that any `exclude` pattern matches is not selected, even when an
  `include` pattern matches it.
- Selection does not enter symbolic-link directories. A selected symbolic-link
  file must resolve to a regular file inside the root. Selecting the same
  physical file through two paths is an error.
- Selected files are read in code-point order of their project-relative paths.
  A selection that matches no `.pietto` file is an error that names the
  `include` and `exclude` patterns.
- Selection does not list a directory that no `include` pattern can reach, or
  one that an `exclude` pattern covers completely, such as `dir/**`, so an
  unreadable directory there is no error. An unreadable directory that could
  hold a selected file is a `project_glob` error.

Two resource limits are per file: a selected source may hold at most
1 MiB (1,048,576 bytes) of UTF-8, or it is `PIE-P1006`, and at most 200,000
tokens, or it is `PIE-P1007`. The files of a project share two more: the
[nested comparison chains](language.md#nested-chain-limit) write at most 200,000
expressions again (`PIE-P1000`), and the
[expansions](language.md#expansion-limit) of `def`, `max(a, b)`, `min(a, b)` and
the conditions of `check` blocks add at most 1,000,000 expression nodes
(`PIE-S2399`). Files that are each valid alone can therefore pass a limit
together. Pietto does not limit the number of selected
files, their total size, or the size of `pietto.toml`, so the time and memory
a project command uses grow with the project. Failures remain ordered project
diagnostics rather than partial success.

The memory for one query grows faster than the number of its JOINs, and with the
number of fields of the joined tables. With five fields in each, `check --project`
takes about 280 MiB for a chain of 256 LEFT JOINs and 2.3 GiB for one of 384 FULL
JOINs. With 20 fields the LEFT JOINs take 910 MiB. A process that gets no more
memory ends without a diagnostic. Split such a query into tables of about 32 JOINs
each that pass few fields on. Parts that pass most fields on can take more memory
than the one query.

The selected source files use the current [Pietto language](language.md):
source binding with `=`, explicit `from`, query names introduced by `let`, and
shape-typed relationship predicates. The retired `pietto NUMBER` header line is
refused (PIE-P1000); it never selected a syntax. Project schema versions below
select project and package behavior; they do not restore retired source
spelling.

## Schema compatibility

- Schema v1 preserves the legacy-flat project model.
- Schema v2 activates explicit logical modules and module-local semantic facts.
- Schema v3 selects the package-root activation branch.
- Schema v4 retains the exact package-root activation and requires a
  `[capability_environment]` table, which
  [may be empty](spec/pietto-config-v1.md#capability-environment-table).

Each project command reads only some schema versions:

| `schema_version` | Top-level tables | `check --project` | `emit-sql --project` | `explain --project` | `fmt --project` |
|---|---|---|---|---|---|
| `1` legacy-flat | `[sources]` | yes | no | no | no |
| `2` explicit modules | `[sources]`, `[contract]` | yes | yes | yes: [relation columns](#listing-relation-columns) | yes |
| `3` package root | `[package]` | no | no | no; convert it to `4` | no |
| `4` package root | `[package]`, `[capability_environment]`, `[contract]` | yes: [every package](#compiling-a-package-root-project) | yes: the root package's tables and queries | yes: the root package's [relation columns](#listing-relation-columns) | yes: the root package's modules |

`describe`, `migrate` and [`lsp`](editor-lsp.md) read the versions that `check`
reads, and `contract draft`, `contract check`, `export-dbt` and `export-cube`
those that `emit-sql` reads. `emit-change --project` reads versions `1` and
`2`, and `capabilities --project` only `2`. Each of these commands reports
`config_schema` for another version; `explain --project` writes that failure in
the relation columns document. The optional
[`[contract]` table](spec/pietto-config-v1.md#contract-table) names the
emission contract and the catalog snapshot of each database family for
[the editor](editor-lsp.md#contract-entries-for-a-source); of the commands, only
[`pietto package update`](#what-a-new-version-changes) reads its `snapshot`.
Schema 3 and 4 select no source files, so `[sources]` is rejected there; they
name one package instead, whose manifest lists its modules (see
[Laying out a package-root project](#laying-out-a-package-root-project) and
[Compiling a package-root project](#compiling-a-package-root-project)).

The modes are explicit compatibility boundaries. A newer branch does not
silently fall back to an older catalog or source-selection path, and private
facts do not automatically become public CLI/JSON/IR/SQL fields.

A legacy-flat (`schema_version = 1`) project check retains its historical
scalar semantic checks over selected files, read as one file in selected
order, so a declaration can use one of another file: `Int + Text`, an invalid
cast, an unknown field, an invalid relationship declaration or a repeated enum
member gets the diagnostic that a single file gets, except inside a JOIN or an
`any(...)`, which such a project refuses (see below). These follow the
diagnostics of the legacy-flat project model, which they do not repeat.
An always-null numeric expression beside numbers of other types takes the
widest of them in this mode, as in a single file and in an EXPLICIT_MODULES
project (D-12).
Legacy-flat projects do not emit SQL, so the check types as an explicit-module
check does and skips the refusals that only single-file SQL needs: a field of
an alias of an enum is typed as that enum (so `lag` over it passes); a `let`
name selected unaliased in a relation with GROUP BY (`lo` for `lo = lower(t)`),
an expression past the let
inline expansion limit (PIE-S2328), an ungrouped ORDER BY key that is a bare constant other
than an integer literal, such as `-1` or `"a"`, and a `min` or `max` whose
argument is a `let` name in a relation without GROUP BY (`m = max(w)` with
`w = None`; one of an `Int`, `Float`, `Decimal`, `Date` or `Timestamp` `w`
passes a single file too) all pass it (the key `1` is PIE-P1000 in every check); and a
source connector gets the diagnostics of an
explicit-module check, without the single-file table-name checks, so
`postgres.table("app.src.x")` and `postgres.table(app.src)` pass it while
`postgres.table(1)` and `postgres.table("a", "b")` are PIE-S2306. A `min` or
`max` of a `let` name of such a type in a relation without GROUP BY is typed
as an aggregate, as in a single file: an expression over it in that relation
reports its errors and warnings (`max(w) + "a"` is PIE-S2105, `max(w) / 2`
warns PIE-S2106), a projection without an aggregate beside it is PIE-S2312
(`z = amount` beside `m = max(w)`), and a relation that reads its output `m`
reports its errors and warnings too (`m + "a"` is PIE-S2105, `m / 2` warns
PIE-S2106), where each passed before; a window over `m`, such as
`lag(m) window(order by m)`, passes instead of PIE-S2103, as in an
EXPLICIT_MODULES check.
As in a single file, an ungrouped ORDER BY key reads input fields, `let`
bindings and a SELECT output named alone, so with `x = n + 1` and a window
result `w` selected the keys `w` and `x` pass, while `w + 1`, `-w` and `x + 1` are
PIE-S2102, and so is a key `n` with `n = n + 1` selected, which names both an
input field and a SELECT output of another value. Legacy-flat retains its narrower
row-typing boundary for JOIN binding fields, computed `let` group keys and
aggregates of `let` names in grouped relations. Modern single-file JOIN/ANY
support does not widen this project mode. A missing deeper field diagnostic
inside an unavailable relation, such as one for `r.t + 1`, does not establish
that the relation is supported; its own admission/completion diagnostics remain
authoritative.
The selected files are analyzed as one, so an analysis that reaches the
single-file bound, such as one with an expression nested past 450 levels in any
selected file, checks none of them: PIE-S2006, over the file that nests deepest,
follows the project model's diagnostics, and the project does not check. A
`schema_version = 2` or `4` project is not held to that bound. The
diagnostics that a check mode selects (PIE-S2303 for a source without a shape,
and PIE-S2304) are not reported, as project commands take no check mode. `emit-sql --project` and the forms that only explicit modules
admit, `collect` and `unnest` included, need `schema_version = 2` or `4`
([Compiling a package-root project](#compiling-a-package-root-project)).

A legacy-flat project checks no JOIN and no `any(...)` of the current syntax.
Each JOIN, of any kind and whatever its target, is one PIE-S2334: at its `on`,
a call of a relationship predicate included, or at the JOIN when it has no
`on`, with the text
``JOIN customer: a schema_version = 1 project has no JOIN in the current syntax; set schema_version = 2 to check it.``.
Each `any(...)`, before a JOIN or after it, nested or not, in any clause, is
one PIE-S2334 at the `any(...)`, with the text
``any(...): a schema_version = 1 project has no any(...) in the current syntax; set schema_version = 2 to check it.``.
They come in source order, also in a relation that reads a field of a JOIN
binding, whose other diagnostics the check omits. 0.1.4 refused this spelling
of JOIN and `any(...)` with PIE-P1000, so this refusal removes nothing that
0.1.4 accepted. The relationship JOINs that
0.1.4 checked in a `schema_version = 1` project, such as
`inner join customers as customer`, a
JOIN `via` a relationship and the other forms written with `as`, are
therefore no longer available; a legacy-flat project never emitted SQL for
them. To check such a JOIN again, rewrite it in
the current spelling, with a `let` that names its input and an `on` that calls
a relationship predicate or states the condition (`pietto migrate` reports
each old JOIN with PIE-P1011; see
[Migrating old source](language.md#migrating-old-source)), then set
`schema_version = 2`. In a project of several files, each module then imports
what it reads from another module, which exports it (see [Modules](#modules)),
including a def or relationship it calls (`from "models/a.pietto" import
relationship OrderCustomer`).

Schema v4 has no implicit or default target or compiler profile. Package
manifest v2 capability requirements remain owned by their declaring packages;
the profile/target environment is project-owned. From `0.2.5` Pietto bundles
no extension catalog.

Package manifest schema v3 retains the exact v2 semantic requirements and adds
a separate package-owned typed physical selector sidecar for
`EXTENSION_SIGNATURE` occurrences. The selector is not part of `CapabilityKey`,
does not select a catalog, and is covered by the existing whole-package content
digest. Schema-v2 extension requirements remain valid legacy unbound data.

## Listing relation columns

`pietto explain --project ROOT [--format json]` on a `schema_version = 2`
project, or on the root package of a `schema_version = 4` project, lists the
output columns of every table and query, in the order
`emit-sql --project --all` emits them: each column's name, its type and
whether it may be None (`non_null`, `nullable`, or `unknown` where the check
does not compute it). An enum or shape type also names the module that
declares it, so two modules' enums of one name stay apart. A `collect` column
is a `collection` of the collected `let`'s columns:

```text
$ pietto explain --project shop
models/queries.pietto query customers_with_orders
  customer_id: Int kind=builtin nullability=non_null
  recent_orders: collection nullability=non_null
    id: Int kind=builtin nullability=non_null
```

The JSON form is `pietto.project-relation-columns.v1`, defined with its
failure states by the [relation columns contract](spec/project-relation-columns-v1.md).
It reads the facts `check --project` computes and lists no columns while the
project has an error: with `--format text` diagnostics and errors then go to
stderr in the `check --project` style, and with `--format json` they are the
document's `diagnostics` and `cli_errors`, with exit 1 for a source error and
exit 2 for a root, configuration or file problem. A configuration that does
not load, and a schema 1 or 3 project, fail with exit 2 in the same document,
with the
errors `check --project` reports (schema 1 has a `config_schema` error of its
own, naming `check --project` and the conversion to schema 2). On a package
root the list holds the root package's tables and queries only, as
`emit-sql --project --all` emits them, each `module` a project-relative path;
a dependency's enum or shape names the dependency module's path. Other
explain for explicit-module projects remains a
[roadmap](roadmap.md#project-mode-follow-up) item.

### Column lineage

`pietto explain --lineage --project ROOT [--module MODULE]` reports, for each
table and query, what every output column reads and which reads decide the
rows, through JOINs, lets, relation lets, upstream queries, imports and
packages, and the
[declared keys, non-null fields and checks](spec/lineage-v1.md#premises) that it
relies on, each with its module; `--uses SOURCE.FIELD` lists every output and row role of the whole
tree, dependency packages included, that reads one source field. It reads
only what `check --project` resolved, so it needs no dialect and no emission
contract:

```text
$ pietto explain --lineage --project shop --uses orders.amount
uses models/sources.pietto/orders.amount
models/queries.pietto query region_sales filter 7:11
models/queries.pietto query region_sales.sales aggregate 11:21
```

`--emission-contract FILE` adds the physical column of each source field that
the contract maps, `source.field [namespace.relation.column]` in the text
form. `emit-sql --project` compares each statement's plan with this lineage
and refuses a statement whose two answers differ
([check](spec/lineage-v1.md#check-in-project-emission)).

The JSON form, `pietto.lineage.v1`, the OpenLineage form and
`pietto.compiler.lineage(...)` are defined by the
[column lineage contract](spec/lineage-v1.md); the same command reads a single
file without `--project`. [`pietto lsp`](editor-lsp.md) shows the same source
fields, readers and rules in the editor, and `export-dbt` and `export-cube`
write the fields and rules with `--lineage`.

## Laying out a package-root project

A `schema_version = 4` project names one package, the root package, whose
manifest lists its modules. A schema 3 project converts in one step: set
`schema_version = 4` and add an empty `[capability_environment]` table. In
this layout the package is the README quick-start file:

```text
shop/
├── pietto.toml            schema 4: pietto check --project shop
└── pkg/
    ├── pietto-package.toml
    └── shop.pietto
```

`shop/pkg/pietto-package.toml` lists every module of the package as an asset,
with a normalized package-relative path:

```toml
schema_version = 1
namespace = "example"
name = "shop"
version = "1.0.0"

[[assets]]
kind = "module_source"
path = "shop.pietto"
```

`shop/pietto.toml` names the package directory and repeats its namespace, name
and version, which must equal the manifest's. `version` is a strict SemVer
release:

```toml
schema_version = 4

[package]
path = "pkg"
namespace = "example"
name = "shop"
version = "1.0.0"
sha256 = "<the pin that pietto package pack prints>"

[capability_environment]
```

`sha256` is optional. Without it the root package is read under every
trusted-read rule (containment, read-only regular files, no aliases, one
read, the verified snapshot) but compared with no pin, so editing or
formatting its modules needs no new pin. With it, it pins the exact bytes of
the manifest and every asset, framed as described in
[Package activation](#package-activation-manifest-normalization-and-root-validation),
and every command that reads the tree checks it. A dependency's pin
(`[[dependencies]]`, below) is always required. `pietto package pack` prints
the pin of one package directory and writes the package's stream:

```bash
pietto package pack shop/pkg --output shop.stream
```

`DIR` is read under the same trusted-read rules as a root without a pin, and
`FILE` must be a new name outside `DIR`. The pin, 64 lowercase hexadecimal
digits, is the only line on stdout. A `pack` that is killed can leave a part of
`FILE`: remove it before you pack again. Ctrl-C does not stop `pack`: `FILE` is
whole then, and only the pin is not printed. [Re-pinning edited
packages](#re-pinning-edited-packages) writes new pins into a project.

`pack` refuses a stream over 64 MiB, which is more than
[`pietto fetch`](#fetching-dependencies) takes; `repin` still writes the pin of
such a package in a project. `pack` does not look at the names of the files:
fetch creates none with a leading dot or a colon, for example, none that
Windows reserves, such as `con.pietto`, and none deeper than 64 names.

Re-pin after every edit of the manifest or a module of a pinned package: a
stale root pin is `project_resource` ("Package content digest does not match
the declared root sha256 (found <64 hex>).", with the digest the files have
now), and a stale dependency pin states no digest, so that a pin is never
copied from the error into another package's manifest unseen.

The pin is the SHA-256 of the package's stream: one file that carries the
package, framed as the same section describes (the tag, then the manifest's
record, then each asset's record in the manifest's order). So `sha256sum` of
the file prints the pin too.

A stream holds nothing else: no directory entry, link, file mode or
compression, and no file that its manifest does not list.

`[capability_environment]` is read as configuration only: no command
evaluates the portability of its targets (the capability-portability report of
`explain --project` was retired in `0.2.5`). A target looks like this:

```toml
[[capability_environment.profiles]]
namespace = "profiles"
name = "base"
release = "r1"
kind = "base"
database_family = "PostgreSQL"
database_release = "18"

[[capability_environment.targets]]
database_family = "PostgreSQL"
database_release = "18"
base_profile_namespace = "profiles"
base_profile_name = "base"
base_profile_release = "r1"
```

[Configuration](spec/pietto-config-v1.md#capability-environment-table) lists
profile facts, overlays and the other keys. Every command checks only their
structure: the table appears in no output, a profile or target is not checked
against another, and nothing that `check`, `emit-sql` or `explain` does
depends on it. A package may also declare
`[[dependencies]]` (`namespace`, `name`, `version`, `sha256`, and a `path` to
the dependency's directory relative to the declaring package), each pinned by
its own digest, which is required; the next section has an example.

An entry may also name a `source`, where the dependency's stream can be
fetched: an https location such as `https://pkgs.example/streams`, under
which the stream is the file named by its pin. A `source` is `https://`, a
host name of at most 253 bytes in two or more labels of 1 to 63 lowercase
letters, digits and hyphens (none starting or ending with a hyphen, the last
not a number: neither all digits nor `0x` followed by any hex digits), then
any number of `/` segments of letters, digits, `-`, `.`, `_` and `~`, at most
1,024 bytes in all, with one spelling: no port, IP address, user
information, query, fragment, percent-escape, `.` or `..` segment, or
trailing `/`. The pin alone decides what is accepted, whatever the source
serves. Every command checks the spelling, and an invalid one is
`config_schema` (`Package manifest dependencies[N].source is not a valid https
location: <reason>.`, where the reason is `length`, `scheme`, `character`,
`query or fragment`, `user information`, `host`, `port` or `path`); only
[`pietto fetch --sources`](#fetching-dependencies) reads the location, and
without `--sources` fetch names it when no `--from` location holds the stream.
Two entries of one manifest that differ only in their `source` conflict, and
the conflict names each `source`. Different packages can give different
sources for a shared dependency. `0.2.6` and earlier
refuse a manifest whose entry has a `source`.

## Compiling a package-root project

`check --project`, `emit-sql --project`, `pietto.compiler.compile_sql` and
`compile_all_sql` compile a `schema_version = 4` project: the root package and
every package it depends on are checked as one set of explicit modules, and a
module may import from a package that its own package declares in
`[[dependencies]]`. Through `0.2.4` these commands refused schema 4 with
`config_schema`; `0.2.5`, which opened package compilation, reads it.
`explain --project` lists the root package's
[relation columns](#listing-relation-columns) from the same check,
`fmt --project` formats the root package's modules, `pietto lsp` checks the
tree as `check --project` does, and `pietto.execution.compile_query` compiles
a query of the root package for `execute()` ([What is emitted](#what-is-emitted)).

This layout splits the README quick start in two packages, a model package
with the shapes, the sources and the relationship, and the root package with
the queries:

```text
shop/
├── pietto.toml              schema 4: the root package is "."
├── pietto-package.toml      example/shop: queries.pietto and one dependency
├── queries.pietto
└── deps/
    └── model/
        ├── pietto-package.toml  example/model: types.pietto, shop.pietto
        ├── types.pietto
        └── shop.pietto
```

`shop/pietto-package.toml` lists the root's module and declares the model
package, with the path of its directory relative to the declaring package and
its pin:

```toml
schema_version = 1
namespace = "example"
name = "shop"
version = "1.0.0"

[[assets]]
kind = "module_source"
path = "queries.pietto"

[[dependencies]]
namespace = "example"
name = "model"
version = "1.0.0"
sha256 = "<the pin of shop/deps/model>"
path = "deps/model"
```

`shop/pietto.toml` names the root package; this one also pins it, which is
optional:

```toml
schema_version = 4

[package]
path = "."
namespace = "example"
name = "shop"
version = "1.0.0"
sha256 = "<the pin of shop>"

[capability_environment]
```

[`pietto package pack`](#laying-out-a-package-root-project) prints each pin. A
dependency's pin is part of the manifest that declares it, so pin from the
leaves up: the model package first, then the root, whose digest covers the new
pin. An edit of a module or a manifest needs a new pin for its package and for
every package above it, the root only while it keeps its own pin:
[`pietto package repin`](#re-pinning-edited-packages) writes them all. A stale
pin fails the load, either on verification or as a
[conflict](#what-is-checked) with another declaration.

### Imports across packages

Inside a package, an import target is the path of a module of that package
relative to its directory, as its manifest lists it, so
`deps/model/shop.pietto` imports its shapes `from "types.pietto"`. A module
imports from a direct dependency with a `package:` target: `package:`, the
dependency's namespace and name, and the path of the module in that package,
each separated by `/`:

```pietto PIE-S2708 project PIE-S2701
from "package:example/model/shop.pietto" import (
    source customers,
    source orders,
    relationship PlacedBy,
)
```

- Packages can share `type`, `enum`, `shape`, `source`, `table`, `query`,
  `def`, `relationship`, `constant` and `model`. A `change` stays local to its file.
  An importer sees every export of every module of
  a direct dependency, re-exports included, under the rules of
  [Modules](#modules).
- Only a dependency that the importer's own package declares is a target. A
  dependency of a dependency is not, but the direct dependency may re-export
  its declarations, or the importer's package may declare it too. Packages
  share a dependency that they declare alike: when their entries name the
  same namespace, name, version and `sha256` and their paths resolve to the
  same project-relative path, such as `deps/model` in the root's manifest and
  `../model` in `deps/queries/pietto-package.toml`, it is one package,
  verified and checked once, and each imports it with its own `package:`
  target.
- A target is never a project-relative path: in the root above,
  `"deps/model/shop.pietto"` is PIE-S2701, although it names that file. When
  two direct dependencies spell one target, which happens only when a
  namespace or name contains `/`, it is PIE-S2701 naming each candidate;
  Pietto never picks one.
- Elsewhere a `package:` string is an ordinary target: in a
  `schema_version = 2` project it is an ordinary project-relative path,
  PIE-S2701 unless a selected source has that path, and in a single file a
  warning like any import (PIE-S2708).

### What is checked

The commands and APIs that load a package tree (`check`, `emit-sql`,
`explain` and `fmt` with `--project`, `pietto lsp`,
`pietto.compiler.compile_sql`, `compile_all_sql` and
`pietto.execution.compile_query`) resolve it anew on every load. They use
the files at the paths in the manifests and verify their pins. No index,
network, clock, cache or absolute host path enters resolution. For the same
compiler inputs, the same bytes at the same project-relative paths give the
same packages, module paths and outputs. Each dependency pin covers the
package's exact bytes, including its own manifest's pins. This chain of pins
serves as the lock. There is no separate lock file. `pietto fetch` places
bytes and runs the same load to verify them.

- The whole tree, all or nothing: every module of every package, imported or
  not, with the forms of an explicit-module project, `collect` and `unnest`
  included. An error in any module fails `check --project` and makes
  `emit-sql --project` BLOCKED.
- A module's path is its package's directory, `/` and its path in the
  package, or that path alone in a package at `.`, so the layout above has
  `deps/model/shop.pietto`, `deps/model/types.pietto` and `queries.pietto`, in
  that order. `inputs[].path`, diagnostic locations, `--module` and the
  `module` values of an emission contract use it, and moving a dependency's
  directory moves them, as moving a file does in a `schema_version = 2`
  project. A message prints an import target as written and names a module
  to import from as the importing module spells it, such as
  `package:example/model/shop.pietto` in a hint for `queries.pietto`.
- Before it parses a module, the check verifies every pinned package against
  its pin (every dependency, and the root when it keeps a pin) and builds the
  package graph. A failure there is a project error with no
  inputs (exit 2) at a project-relative path, and the text of an error in a
  located dependency's manifest, assets or pin starts with
  `In dependency package NAMESPACE/NAME@VERSION:`, except the errors in its
  `[[dependencies]]` entries that the structure check of its manifest does
  not report (below). A malformed `version` or `sha256` of `[package]` is
  `config_schema`, at `pietto.toml`. A stale pin is `project_resource`, and a stale root pin
  states the digest found; a module over the size limit or not valid UTF-8 is
  `source_read`, at the module's path; a cycle or conflicting declarations in
  the package graph is `project_path`, at the declaring package's
  `pietto-package.toml`. Entries for one package conflict when they differ in
  version or `sha256`, when one namespace and name resolve to two
  directories or one directory to two paths, or when a package's second
  entry for it differs from its first, in path or `source`; the conflict
  names every entry that reached the package, in the order the graph is
  walked, then the conflicting one. Which of two refusals a stale pin of a
  shared package gives follows that order: the pin's own `project_resource`
  when its entry comes first, else a conflict; both name its declarer. Once
  the pin, graph, refusal and collision steps
  pass, the check lists every module that is not valid UTF-8, in path order
  across packages. Three more refusals
  are `project_path` naming the occurrences: two modules at one path and one
  file that two packages list, each at the later module's path, and a
  dependency path that resolves to no valid project path. An error in a
  `[[dependencies]]` entry has the prefix and the path of the step that finds
  it. The structure check of the declaring manifest (`Package manifest ...`)
  gives the declaring package's prefix, when that package is a located
  dependency, and lies at its `pietto-package.toml`, or, for a path that
  breaks the path policy, at its directory joined to the path as written,
  such as `deps/geo//abs`. A malformed version or sha256
  (`Package dependency ...`), a path that escapes the project root or
  resolves to no valid project path, that refusal included, and a missing
  dependency directory have no prefix and lie at the declaring package's
  directory joined to the path as written, such as `app/../geo`. A located
  dependency that does not match the entry's namespace, name or version, or
  its pin, is that dependency's error: its text starts with the prefix of the
  coordinate the entry declares, at that dependency's `pietto-package.toml`.
  An import cycle between modules stays PIE-S2703.
- `[capability_environment]` is read as configuration only: no command
  evaluates portability, and an extension function still fails with
  PIE-S2103.
- `pietto lsp` (alpha) checks the same tree as `check --project`, and
  publishes each module's diagnostics at its project-relative path; it
  follows `package:` imports for links, definitions and hover. An unsaved
  buffer stands in only for a module of the root package: a dependency's
  module is always read from the bytes its pin verified, and a pin that no
  longer matches after a save is reported at its package's
  `pietto-package.toml` with the error `check --project` reports, while the
  root selects no module. The server never writes a pin.
- `fmt --project` formats the root package's modules, read from the bytes
  the package step verified, in module order, and exits as on
  `schema_version = 2`. A dependency's modules, every manifest and
  `pietto.toml` are never written, and nothing is re-pinned: after
  `--write` a root that keeps its own `sha256` needs
  [a new pin](#re-pinning-edited-packages) or can leave it out. A failure of
  the package step refuses the whole run with the errors `check --project`
  reports, and a root module over the size limit is `source_read`.

### What is emitted

- `emit-sql --project` emits the root package's tables and queries
  ([Project SQL emission](#project-sql-emission)). `--all` covers them in
  project authority order, `--module` naming a module of a dependency fails
  as `emission_selector`, and a contract's `sources[].module` names a source's
  module by its path, such as `deps/model/shop.pietto`. `--output` refuses to
  write over a package manifest or module. `compile_sql` and
  `compile_all_sql` return the command's bytes.
- The SQL is the SQL that the same modules emit in a `schema_version = 2`
  project at the same root, with each target written as that module's path.
- `pietto.execution.compile_query` compiles a query of a package-root
  project as it compiles one of an explicit-module project, and `execute()`
  runs it on every route. `export_bundle`, `save`, `save_recoverable`,
  `recover` and `relay_live` refuse it with `RequestRejected` `PIE-R1004`,
  detail `package_root_query_not_admitted`, before they open a workspace, sink
  or connection: a bundle holds no package identity yet. A
  refused emission fails as for an explicit-module project, a BLOCKED query
  with `CompileRejected` and the command's document.

### What stays refused

- `schema_version = 3` (`config_schema`; convert it to `4`);
- `capabilities --project` and `emit-change --project` (`config_schema`; for a
  change use [`emit-change FILE`](language.md#change-blocks));
- emitting a dependency's tables and queries;
- bundles, saved results and jobs, relay and R2 (`PIE-R1004`
  `package_root_query_not_admitted`);
- version selection (two versions of one package or a version no entry
  names), version ranges and lockfiles
  ([roadmap](roadmap.md#package-compilation-pc)).

### Sharing the model between two packages

To share the model above, move the `order_customers` query into a package
`example/queries@1.0.0` at `deps/queries`. List `queries.pietto` as its
module and give it the root's dependency entry for `example/model@1.0.0`
with the same `sha256` and the path `../model`. In the root manifest keep
`deps/model` and add `deps/queries` with its own pin.

Both `deps/queries/queries.pietto` and the root's `report.pietto` import
from `"package:example/model/shop.pietto"`. Export `query order_customers`
from the queries package. The report can then import it with
`from "package:example/queries/queries.pietto" import query order_customers`
and select its `name` column alongside a separate query on the model's
`customers`. `pietto check --project shop` checks the model once.

After editing the model, `pietto package repin --project shop example/model`
updates both model pins, then the queries pin in the root and finally the
optional root pin. Leaving the old model pin in `queries` fails the check and
the error names `example/queries`.

### Usability

| Spelling | Canonical form | Works with | Errors | Discoverability |
| --- | --- | --- | --- | --- |
| `from "package:example/model/shop.pietto" import def large, relationship PlacedBy` in a module of a package-root project | As written; `pietto fmt` keeps the string byte for byte | `check --project`, `emit-sql --project`, `explain --project`, `compile_sql`, `compile_all_sql`, `compile_query` and `pietto lsp` on `schema_version = 4` | A target that names no module of a direct dependency, or that two dependencies spell: PIE-S2701; an export that is missing or of another kind: PIE-S2705; a name bound twice: PIE-S2706 | This section, [Modules](#modules), the PIE-S2701 row of the [diagnostics](spec/diagnostics.md#semantic-diagnostics) and the release notes |

## Fetching dependencies

**Choose download locations before enabling `--sources`.** In 0.2.8 this
flag lets dependency manifests name HTTPS hosts. A name can resolve to an
internal or loopback address. To keep control of the destinations, use
only `--from`. Review the CA roots before allowing manifest locations.
The pins identify exact package contents. Fetch does not choose versions
or generate a separate lockfile.

**A successful fetch can print nothing.** A valid `schema_version = 2`
project selects local modules and has no package dependencies to place.
From a checkout, `pietto fetch --project examples/projects/postgres`
exits 0 with empty stdout and stderr. Use `pietto check --project
examples/projects/postgres` to check the project. A successful fetch
alone gives no evidence that a package was downloaded. The location
and CA checks below still apply when you supply those options.

`pietto fetch` places each dependency package of a `schema_version = 4`
project whose directory is missing, from the package's stream (the file that
`pietto package pack` writes), found in a local directory or at an https
location:

```bash
pietto fetch --project shop --from streams
pietto fetch --project shop --from https://pkgs.example/streams --ca-file ca.crt
```

Each `--from` is a directory of streams or an https location under which
each stream is named by its pin (`streams/<pin>`,
`https://pkgs.example/streams/<pin>`); give `--from` again to try several in
order. An https location is spelled as a [`source`](#laying-out-a-package-root-project)
is, except that a `--from` may also name an IPv4 address and a port other
than 443 (`https://127.0.0.1:8443/streams`), and it needs `--ca-file`. Every
directory is opened, and the CA file read, at the start of the run, so a
missing or mistyped one stops the run before anything is read or contacted.
With `--sources`, which also needs `--ca-file`, a dependency that is in no
`--from` location is fetched from the `source` of the entry that declares it,
after every `--from`. This lets dependency manifests choose hosts your
machine contacts. Use only `--from` to limit all downloads to locations
you name yourself. Review the CA file and the [fetch rules](#fetching-dependencies)
before enabling manifest locations.

Fetch walks the dependencies as compiling does, from
the root package, in declaration order:

- a package whose directory exists is verified against its pin as every
  command verifies it, then its own dependencies are walked; fetch never
  changes it and contacts nothing for it;
- for a missing one, fetch reads the stream named by its pin from the first
  location that has it: only a missing file, or an HTTP 404 or 410, moves on
  to the next location, and anything else, such as a file that is not
  regular, a host that cannot be reached or any other HTTP status, stops the
  run. The stream must match the pin before any of it is decoded, and the
  package must then pass every rule that loading it checks; fetch then
  creates its directory and files and walks its own dependencies.

Fetch places a shared dependency once. For a directory the root declares,
fetch uses the root's first entry even if another package reaches it first.
It tries each `--from`, then, with `--sources`, only that root entry's
`source`. An entry with a different coordinate or pin fails as a
`project_path` conflict before fetch writes anything for that entry. For a
shared dependency only other packages declare, the first entry reached
supplies the sole `source` hint. Changing the order can change whether the
stream is found. Every declarer's pin must still match the same bytes.

If a manifest declares a package and one inside its directory, list the
outer one first for portability. Linux can also place the inner one first,
whichever packages declare the two, when the outer directory is missing.
This needs inotify and `/proc/self/fd` to verify the creation of that
directory. Only a directory created by this run and still containing its
own unchanged child directories qualifies. The outer package's modules may
lie in a folder on the way to the inner one, but not in the inner one's own
directory. An outer directory that was there before is always verified as
present, even when empty. Other platforms without this creation check cannot
place a package around another that came first.

When every package is in place, the project is loaded as `check --project`
loads it, and only then does fetch print one line per package, each after
its own dependencies, and exit 0:

```text
placed example/model@1.0.0 at deps/model from https://pkgs.example/streams
present example/geo@1.0.0 at deps/geo
```

From then on every command reads these directories as it reads packages
placed by hand, and a rerun reads and contacts no location. Fetch only
creates: it never overwrites or renames anything. It writes each file once,
through directory descriptors opened from the project root down without
following links, so a directory swapped for a link while it writes fails the
run and nothing is written outside the root. On any refusal fetch removes
what the run created, newest first, each only while the entry at its path is
still the one it created (for a directory, the one it found there right after
creating it) and, for a file, still as the run wrote it, prints the refusal on
stderr and exits 2. Any other entry that it finds at such a path stays, and
fetch names it: it can hold your own work, so look at it before you remove it.
Ctrl-C before the lines print works the same way: the run removes what it
created and the interrupt is not caught. This can take some seconds, and longer
with thousands of modules, since fetch does not stop while it verifies a
package or, at the end, the whole project. Entries that another writer moves
during a run stay where they went, and fetch names them, if at all, by the paths
it created them at.

Do not start `fetch` while another `fetch`, a `repin` or an `update` runs on
the same project. All of them can fail, and a `fetch` that fails removes what
it created, also a package that another run has listed as `present`. Run
`fetch` once more then.

A run that is killed leaves what it had created. Run `fetch` again. If it
refuses a package that was left incomplete, it names a path in it, such as
`deps/model/pietto-package.toml`: remove the directory of that package, with
all that is in it, and run `fetch` again, until it succeeds.

For an https location, fetch sends one request per connection, one
connection at a time, `GET <location>/<pin>` with exactly the headers `Host`,
`Accept-Encoding: identity`, `Connection: close` and `User-Agent: pietto`: no
cookie, credential, proxy, compression or retry, and no environment variable
such as `HTTPS_PROXY` or `SSL_CERT_FILE` is read. Like every `pietto` command,
fetch does not start while `OPENSSL_ia32cap` or `OPENSSL_armcap` is set
([Effects](execution.md#effects)). Before the request is sent,
TLS 1.3 or 1.2 must verify the server's certificate against the certificates
of the CA file alone, at most 1 MiB of PEM certificates that must all load,
for the location's host or IP address as its subject alternative names give
it; no system store is trusted, no session is resumed, and no client
certificate is sent. The server's own certificate must be within its dates. The
dates of an issuer in the CA file are not checked: one that has expired there
stays trusted. Fetch then takes only an HTTP/1.1 or 1.0 200 with exactly one
`Content-Length` of at most 64 MiB, no `Transfer-Encoding` and no
`Content-Encoding` but `identity`, in a head of at most 64 KiB and 100 fields,
at most 4 interim responses included, and reads exactly that many body bytes.
No redirect is followed: a 3xx stops the run as any other status does. A GitHub
release asset answers with a redirect, so download it first with
`gh release download` or `curl -L` into a directory, named by its pin, and pass
that directory with `--from DIR`.

Each GET has 60 seconds, from resolving the host to the last body byte, and
the run 10 minutes in all, with no option to change them; a stream of 64 MiB
must so arrive at about 1.1 MiB/s, and a slower host is served by `curl` and
`--from DIR`. Both limits bind only while fetch waits on the network: a run
that reads only local directories never fails on time. Ctrl-C during such a
wait takes effect within a second, or, while fetch waits for a connection to
open, within the GET's 60 seconds.

`--sources` lets the manifests of the root and of verified packages choose
which hosts your machine contacts. A `source` may name only a DNS name of two
or more labels on port 443, never an IP address, a port or a single-label
name such as `localhost`, but fetch does not check the addresses that a name
resolves to, so the CA file is the real boundary: a system bundle such as
`/etc/ssl/certs/ca-certificates.crt` also holds the corporate root of a
managed machine and the mkcert root of a development machine. A verified
manifest whose `source` is `https://jenkins.corp.example/job/x` then makes an
internal service, which corporate DNS resolves and the corporate root
certifies, receive an unauthenticated `GET /job/x/<pin>`; and
`https://app.localhost/x` reaches a local development server whose mkcert
certificate validates when the system resolves that name to loopback. Pass
`--sources` only with a CA file whose roots you accept for every package's
publisher; without it, a package that needs its source is refused with a
text that names the flag, and a CA file passed for your own mirror admits no
host that a package names.

Fetch prints the loader's errors exactly as `check --project` prints them,
and its own as `pietto fetch: error: <kind>: <text>`, with every authored
string escaped as the CLI escapes them and no computed digest, server
message, TLS alert or redirect target:

| Kind | Text |
| --- | --- |
| `fetch_location` | `No --from location and no source holds the pinned stream of NS/NAME@VER.` |
| `fetch_location` | `Location <LOCATION> could not be read.` |
| `fetch_location` | `Location <LOCATION> is not a local directory or a valid https location: <reason>.` (a location with a URI scheme other than a valid `https:` one; the reasons are a `source`'s) |
| `fetch_location` | `The stream of NS/NAME@VER at <LOCATION> is not a regular file.` |
| `fetch_location` | `Location <LOCATION> is an https location; pass --ca-file.` |
| `fetch_location` | `NS/NAME@VER is in no --from location; pass --sources to fetch it from its source <URL>.` |
| `fetch_content` | `The stream of NS/NAME@VER at <LOCATION> exceeds the stream size limit.` (64 MiB, read from the file or announced by `Content-Length`) |
| `fetch_content` | `The stream of NS/NAME@VER at <LOCATION> does not match its pin.` |
| `fetch_content` | `The stream of NS/NAME@VER at <LOCATION> is malformed: <stage>.` (`tag`, `record length`, `manifest not first`, `records differ from the manifest's assets`, `trailing bytes`) |
| `fetch_content` | `The project's dependencies exceed fetch's limit on <packages or bytes>.` (128 packages, present ones included, and 256 MiB of streams per run) |
| `fetch_transport` | `Fetch could not resolve <HOST> for NS/NAME@VER.` |
| `fetch_transport` | `Fetch could not connect to <HOST> for NS/NAME@VER.` (no address that the host resolves to accepted a connection) |
| `fetch_transport` | `TLS with <HOST> failed for NS/NAME@VER: <reason>.` (`certificate`, the server's certificate refused, or `handshake`) |
| `fetch_transport` | `<URL> answered HTTP status <NNN> for NS/NAME@VER.` (any final status but 200, 404 and 410, 3xx included) |
| `fetch_transport` | `<URL> sent a malformed response for NS/NAME@VER: <stage>.` (`status line`, `header line`, `header section too large`, `too many header fields`, `interim responses`, `content length`, `transfer encoding`, `content encoding`, `incomplete body`: the connection ended or failed before the last body byte) |
| `fetch_transport` | `<URL> did not finish within fetch's time limit for NS/NAME@VER.` |
| `fetch_transport` | `CA file <FILE> is unusable: <reason>.` (`read`, `size` over 1 MiB, `no certificate`, or `certificate N` for the first of its PEM certificates that does not load) |
| `fetch_destination` | `Mount <mount> of NS/NAME@VER is outside <parent>, the directory of the dependency the project declares.` |
| `fetch_destination` | `Path <path> of NS/NAME@VER has a name that fetch does not create: <reason>.` (`a leading dot`, `a colon`, `a control or bidirectional character`, `a Windows device name`, `a trailing dot or space`, `a short-name form`, `a Windows reserved character`, `a place deeper than 64 names`) |
| `fetch_destination` | `Path <path> changed while fetch wrote it.` |
| `fetch_destination` | `Path <path> could not be created.` (also a path of 4096 bytes or more, before its package is written) |
| `fetch_destination` | `pietto fetch is unavailable on Windows; place each package directory by hand.` |
| `fetch_destination` | `Fetch could not remove <path>, which it created; remove it by hand.` |
| `fetch_destination` | `Fetch left <path>, which another program may have changed; look at it before you remove it.` (the entry is no longer as fetch made it, cannot be reached, or is a directory that is not empty) |

`<URL>` is the location as given or the `source`, never the request's
target.

Fetch places packages only where their declarers may put them. A dependency
the root does not declare must be placed beneath the parent directory of
**every** root dependency through which it is reached. For example,
`vendor/acme` can place `../acme-util` but cannot place `../../src/x`.
If a later branch breaks this rule, fetch removes its new entries.
No directory
or file created for such a dependency, and no module file of any fetched
package, may start with `.`; the directory of a dependency that the root
declares may. No name that fetch creates may hold a colon, a control or
bidirectional character, be a Windows device name (`CON`, `PRN`, `AUX`,
`NUL`, `COM1` to `COM9`, `COM¹` to `COM³`, `LPT1` to `LPT9` or `LPT¹` to
`LPT³`, in any case, with any extension, also after spaces as in
`NUL .pietto`), end in `.` or a space, have the short-name form `~` and
digits, or hold one of `<`, `>`, `"`, `|`, `?` and `*`. Nothing that fetch
creates may lie deeper than 64 names from the project directory, and its path
from there must be shorter than 4096 bytes, since no command could read a
longer one; `deps/model/shop.pietto` is 3 names deep and has 22 bytes. Within
one package, no module may lie beneath the name of another file, the manifest
included, and no two paths may differ only by case, as Unicode case mapping
folds it. Fetch checks names before writing each package. The number of
directories has no limit: a package of 2 MB can have some 350,000, which take
about 1.5 GB on ext4.
`check` and the other commands keep their own read-side rules.

`--sources` without `--ca-file` is a usage error (`pietto fetch: error:
--sources needs --ca-file`, exit 2). On Windows fetch is refused before any
location or CA file is read. Like `migrate` and `fmt`, fetch
writes text only and is outside
[project JSON v2](spec/project-cli-json-v2.md#project-invocation). The pin is
the only trust root: a pin copied from a compromised page pins the attacker's
bytes, at every pin update, and fetch verifies neither who published a
package nor whether it was withdrawn; TLS authenticates only the host that
serves the bytes.

`pietto fetch`, https locations, `--ca-file`, `--sources`, the stream format
and the manifest's `source` key are kept alpha: a later `0.2.x` release may
change or remove them, and its release notes say so.

### From a package directory to a checked project

Suppose `shop` declares `deps/model`, and the model declares `deps/geo`
inside its directory. Start with a trusted, complete copy in `original`.
Pack each with [`pietto package pack`](#laying-out-a-package-root-project),
and check the pin it prints against the pin in the declaring manifest before
sharing either stream.

```bash
mkdir streams
for path in deps/model/deps/geo deps/model
do
    pin=$(pietto package pack "original/$path" --output package.stream)
    echo "$path $pin"
    mv package.stream "streams/$pin"
done
```

In a fresh copy of the project without `deps`, keep the root manifest,
its modules, `pietto.toml` and the PostgreSQL emission contract
`contract.json`. Fetch the two dependencies, check the project and emit
its queries.

```bash
pietto fetch --project shop --from streams
pietto check --project shop --format json
pietto emit-sql --project shop --all --dialect postgres --emission-contract contract.json --format json
```

For the same result over HTTPS, serve the files under `/streams/`. With
a loopback server whose certificate covers `127.0.0.1` and chains to
`ca.crt`, use a second fresh copy and replace the fetch command with

```bash
pietto fetch --project shop --from https://127.0.0.1:8443/streams --ca-file ca.crt
```

To use manifest locations instead, give both dependency entries
`source = "https://pkgs.example/streams"` before packing, substituting
your server's DNS name on port 443. Update pins from child to root after
editing the manifests. With the streams at that base, run these commands
on a fresh copy.

```bash
pietto fetch --project shop --sources --ca-file ca.crt
pietto check --project shop --format json
pietto emit-sql --project shop --all --dialect postgres --emission-contract contract.json --format json
```

Changing a byte in the geo stream under its old filename makes fetch
stop with `fetch_content` because the stream fails the pin in the model.
Even a valid server certificate cannot authorize that change. Test with
a fresh copy because fetch verifies already present packages locally.

## Re-pinning edited packages

Pietto `0.2.9` adds commands for editing packages. `pietto package repin`
writes the new pins of the packages that you edited in place into a
`schema_version = 4` project:

```bash
pietto package repin --project shop example/geo
```

```text
repinned example/geo@1.0.0 at deps/model/deps/geo 07200e01... -> 7e5fbd52...
repinned example/model@1.0.0 at deps/model dea6d0a2... -> a1187d6f...
repinned example/shop@1.0.0 at . a7f651cc... -> aca9fbef...
```

Name each edited package as `NAMESPACE/NAME`. Every manifest that declares it
gets its new `sha256`, so each of those packages gets a new pin too, up to the
root, whose `sha256` in `pietto.toml` changes when it has one. No version
changes. The lines give the full pins, each package after its own
dependencies; several old pins of one package are separated by commas, and
`unchanged` stands before a named package whose pins cover its bytes already.
`--format json` writes one `pietto.package-update.v1` document instead, with
`namespace`, `name`, `version`, `path`, `old_pins` and `new_pin` of each
package.

Only what you name is pinned anew. Any other package of the tree, the root
with a `sha256` included, must match its pins, or the run stops before it
writes: look at the change, then name that package as well. A new
`[[dependencies]]` entry can start with 64 zeros as its `sha256`: name its
package, and the package whose manifest got the entry unless that is a root
without a `sha256`, and `repin` writes the pins. An entry's `source` stays as it
is, so put the new stream there too before others fetch the project.

A value is rewritten in place, and nothing else in the file changes. That
needs `sha256` on its own line as `sha256 = "..."`; another spelling is
refused. When the pins are written, the project is checked as `pietto check
--project` checks it, and the warnings of that check go to stderr. If it does
not check, or a file cannot be written, every file gets its old bytes back,
newest first. A file that another program changed meanwhile keeps what it has,
and an error names it. Ctrl-C does not stop `repin`: it runs to its end, and
only what it prints is lost. A run that is killed between two files leaves some
pins new, and perhaps a temporary file: run it again and name each package that
it reports. Do not start two `repin` or `update` runs on one project at the
same time: they can leave a mix of both, which you repair in the same way.

`pack` and `repin` exit 0, or 2 with the reason on stderr and nothing on
stdout. They print the loader's errors as `check --project` does, and their
own as `pietto package COMMAND: error: <kind>: <text>`:

| Kind | When |
| --- | --- |
| `package_input` | `DIR` is not a readable directory or its stream is over fetch's 64 MiB; `FILE` exists, is inside `DIR` or cannot be written; a name is not `NAMESPACE/NAME` |
| `package_selection` | the project names no root package, is still of `schema_version = 3`, or has no such package; the named root has no `sha256` |
| `package_manifest` | a package that is not named has changes; a pin cannot be rewritten in place; a manifest or `pietto.toml` cannot be written or restored |
| `package_check` | the project does not check with the new pins; its errors follow |

Neither `pack` nor `repin` contacts a host. Both are kept alpha: a later `0.2.x` release
may change or remove them, and its release notes say so.

### Updating a dependency

`pietto package update` replaces one dependency of a `schema_version = 4`
project by the version that you name, from that version's stream:

```bash
pietto package update --project shop example/geo --version 1.1.0 --from streams
```

```text
updated example/geo@1.0.0 -> 1.1.0 at deps/model/deps/geo 7e5fbd52... -> 7b50094f...
repinned example/model@1.0.0 at deps/model a1187d6f... -> e10ba36b...
repinned example/shop@1.0.0 at . aca9fbef... -> 4864f930...
```

Each `--from` is a location as [`pietto fetch`](#fetching-dependencies) takes
it; repeat it to give several. In a local directory `update` reads every file
whose name is 64 hex digits, and takes the stream of that package and version
whose SHA-256 is its name. Two different streams of one version are refused,
with both pins. `--pin SHA` names the stream instead. An https location has no
list, so it needs `--pin` as well as `--ca-file`. `update` never reads an
entry's `source`, and it leaves that key as it is.

`update` picks no version: it takes any one that you name, an older one too.
It writes the version and pin into every manifest that declares the package,
and the new pins up to the root, as `repin` does. Then it checks the project.
If it does not check, the version is not taken. If it does, the warnings of
that check go to stderr, as for `repin`.

A version may declare a package that the project does not hold, and so may that
package in its turn. `update` places each of them, from the same `--from`
locations, by the pin of the manifest that declares it. The report has a line
for each after the first one:

```text
updated example/geo@1.0.0 -> 1.1.0 at deps/model/deps/geo 7e5fbd52... -> 7b50094f...
placed example/units@2.0.0 at deps/model/deps/geo/deps/units 41c09a3e...
```

If no location holds one of the streams, `update` refuses before it writes
anything, and names each package that is missing, with its pin. The names, the
limits and the places are those of [`pietto fetch`](#fetching-dependencies). A
package that stands at its place already, with the right pin, is taken as it
is. If the project does not check, the placed packages go again, and nothing
that was there before.

Three kinds of version need steps of yours:

- One that breaks another package that reads it. First edit that package, and
  write its new pin, which `pietto package pack` prints, into each manifest
  that declares it, and so on up to the root. Then run `update`.
- One that leads to a package outside the directory that holds the root's own
  dependency: a new one, or one that the project has and the old version did not
  lead to. `fetch` places nothing there for that dependency, so `update` refuses
  such a version. Declare each package that the message lists in the root manifest
  too, in that order, with its version, its pin and its place, and write the
  root's new pin into `pietto.toml` if that holds one. The message gives the place
  from the project directory, and a manifest gives it from its own directory. Run
  [`pietto fetch`](#fetching-dependencies) with the streams, then `update` again.
  Keep these entries: without them `fetch` cannot place the packages in a fresh
  copy of the project.
- One that declares another version of a package which the project holds.
  Update that package first, then this one.

Two new versions may each need the other, a new dependency may belong where the
old version has another package, or the new version may have files of its own
where the old one had another package. Then take both by hand. Write the versions
and their pins into each manifest that declares them, and the new pins into the
manifests above. Move the old directories out of the project, and run `pietto
fetch` with the streams of both and of every package that was inside those
directories. Fetch places a package only beneath the directory that holds the
root's own dependency, and only on Linux around another that came first. So
declare one that lies elsewhere in the root manifest too, and elsewhere than on
Linux one that lies around another, before every other entry there, and list
each directory before those inside it.

Every package of the tree must match its pins before the run, and the directory
that is replaced may hold nothing but the package's own files and other
packages. Those packages stay where they are, also when nothing declares them
any more. The report then has a line such as `undeclared example/geo@1.0.0 at
deps/model/deps/geo`, and you can remove that directory unless a package that
the project still declares is inside it. So nothing that no pin covers is
deleted. Two packages that have files in one directory cannot be
updated. The new package is written beside the old one, as `NAME.pietto-new`,
and the old one waits as `NAME.pietto-old` until the project checks. If anything
fails, or you press Ctrl-C before then, every name and byte is as it was. The
check of the project does not stop for Ctrl-C: the old version goes back when it
has ended. After a later Ctrl-C the new version stays, and the report is printed
first; one that comes while the report is printed ends it there.

The directories are renamed. In a container image, a project that an earlier
layer holds may refuse that: copy the project, and update the copy.

A run that is killed can leave either directory, a file such as
`.pietto-0123abcd.tmp`, packages that it placed, and some manifests with new
values. If the project checks, remove what is left of `NAME.pietto-new`,
`NAME.pietto-old` and the file. Otherwise put `NAME.pietto-old` back in its
place, with the packages that were inside it, remove the placed packages, and
restore the manifests from your version control. The next `update` of that
package refuses to start while either directory is there.

After the lines of the pins the command says [what the new version
changes](#what-a-new-version-changes).

The kinds are those of `repin`, and `fetch_location`, `fetch_content`,
`fetch_transport` and `fetch_destination` with the texts of
[`pietto fetch`](#fetching-dependencies) after `pietto package update: error:`.
`--format json` writes `pietto.package-update.v1` with `command` `update`, the
package in `updated` (`namespace`, `name`, `path`, `old_version`,
`new_version`, `old_pin`, `new_pin`), the packages that came with it in `placed`
(`namespace`, `name`, `version`, `path`, `pin`), the re-pinned ones in
`packages`, those that nothing declares any more in `undeclared` (`namespace`,
`name`, `version`, `path`), and the members of the next section. On Windows
`update` is refused before it reads anything. It is alpha as `repin` is.

#### What a new version changes

`update` checks the project before and after, and compares the two. Say that
version 1.1.0 of `example/geo` gives its shape `Country` a field `population`
and more digits to `area`:

```text
changed export shape Country in deps/geo/geo.pietto: added population Int | None; retyped area Decimal(12, 2) -> Decimal(14, 2)
changed export source countries in deps/geo/geo.pietto: added population Int | None; retyped area Decimal(12, 2) -> Decimal(14, 2)
changed export query listed in deps/geo/geo.pietto, through table sized in deps/geo/geo.pietto
postgres contract entry of source countries in deps/geo/geo.pietto to change: added population Int | None; retyped area Decimal(12, 2) -> Decimal(14, 2)
  drafted from snapshots/postgres.json: {"selector":{"module":"deps/geo/geo.pietto",...
added field deps/geo/geo.pietto/countries.population
retyped field deps/geo/geo.pietto/countries.area
  read by shop.pietto table report.size rename 13:16
```

- **Exports** (`exports` in JSON): what the modules of the package export, each
  `added`, `removed` or `changed`, and its `fields`: those of a shape or
  source, or the columns of a table or query. A type is given past its aliases.
  An export is changed when its text is, comments and spacing apart (of an enum
  only its labels), when a type of its fields is, or `through` another
  declaration that it names, directly or not: here a table that the query reads
  and that the package does not export. Of a shape whose source a table or
  query reads, only the `unique`, `check` and `ensure` count there, since most
  readers of a shape do not read the field that changed; the last list tells who
  does. A `model` names what its paths, dimensions and measures read, and a query
  the models whose members it reads. A declaration that the new version keeps in
  another module is compared with the one that went from the old place, unless
  several of its kind and name went or came.
- **Types that are written the same** can still have changed: a field is
  `retyped` `through` its enum when that has other labels, the same ones in
  another order, or is another enum of the same name, and `through` an alias when
  the words of its `ensure` are others:
  `retyped status Status through enum Status in deps/geo/geo.pietto`.
  `through` can also name what such an `ensure` uses, as a constant. A column
  has the `ensure` of a field only when it shows the field as it is: none that
  is computed from it, and no list. The last list has these columns too.
- **Contract entries** (`contracts`): every source of the project, in any
  package, whose fields, or whose connector, are not what they were. Its entry
  in the [emission contract](#emission-contract-values) of that database family
  is out of date. `moved` is a field with the same type at another `ordinal`; the
  text gives only their number. An entry says nothing of an enum's labels or of
  an `ensure`, so a change of these alone leaves it as it is. When
  `[contract.FAMILY]` of `pietto.toml` names a
  [`snapshot`](spec/pietto-config-v1.md#contract-table), the entry is drafted
  from it with the [rules and the `review`](spec/contract-snapshot-v1.md#draft)
  of `pietto contract draft --replace`, so it keeps the
  [column of each field](spec/contract-snapshot-v1.md#the-column-of-a-field) that the
  old entry names. The draft computes ranges afresh. On PostgreSQL and MySQL
  the old entry's schema can distinguish tables with the same name. On
  PostgreSQL the entry can also tell which side of a dot belongs to the
  schema. If only a namesake of the original table remains, the report
  gives `draft_relation_conflict` in the source's `error` and no proposed
  entry. On MySQL this includes a change in ASCII letter case alone
  in the schema or table name when the new snapshot distinguishes the two.
  To switch tables, change the connector to name the new table
  explicitly, edit the old entry's `relation` or remove that entry.
  If two fields in the old contract name the same column with the same
  spelling and the new version removes one of them, the draft looks up the
  remaining field by name. A missing or invalid field name cannot count as
  a removed field. `update` writes no contract. First delete
  each entry `to remove` by hand: the contract does not read while it has an
  entry of a source that is gone. Then take over what you need of the others,
  or run `pietto contract draft` with `--write` and a `--replace NAME` for each
  entry `to change`. Take the snapshot again before that when the database has
  changed too.
- **Readers** (`readers`): each field of these sources that was added, retyped or
  removed, with every output and row role that reads it, as [`explain --lineage
  --uses`](spec/lineage-v1.md#readers---uses) lists them: those of the old
  project for a removed field, and else those of the new one.

In JSON an export has `change`, `module`, `kind`, `name`, `fields` and `through`;
a contract entry `change`, `family`, `module`, `source`, `old_relation` and
`new_relation` (what the connector is called with), `fields`, and `snapshot`,
`entry`, `review` and `error` of the draft; and a changed field `change`, `uses`,
`through` and `readers`. A field has `change`, `name`, `ordinal`, `through`, and
`old` and `new` with `type` and `nullability`. What does not apply is `null`, or
an empty list.

A project whose own modules are already written for the new version does not
check before the update. Then only the package and its dependencies are compared
with their old text (`compared` is `package`, not `project`). The other modules
count as they are now, so the report has nothing of what you changed in them
yourself: a source there is listed when its shape, or a type in its own shape,
comes from the package and changed, and the readers of a removed field are only
those inside the package and its dependencies. Where they do not check alone
either, nothing is compared: the text says `not compared`, and the four members
are `null`. A version that changes none of this adds no line, and its lists are
empty. The update stands in each case.

## Trusted source identity

The project root, configuration file, and selected sources are opened through
checked descriptors. Pietto validates path containment, regular-file posture,
pre/post-read identity, byte limits, and UTF-8 before accepting source text.
Symlink and replacement races fail closed. On Windows, directory junctions and
other name-surrogate reparse points are treated as symbolic links: trusted
reads refuse to traverse them, source selection does not descend into them,
and a link whose target Windows cannot read fails closed as an inaccessible
source. Windows CPython reports a different `st_ctime` meaning for path-based
and descriptor-based stat (creation time versus change time), so Windows
trusted reads do not use ctime as an identity fact; device and inode identity,
file type, size, and modification time are still compared. The Windows
trusted-open fallback checks the parent directories before and after opening;
a concurrent writer inside the project tree that swaps an intermediate
directory and restores it within that window is not detected.

The trusted-source SHA-256 is computed over the exact accepted opened bytes.
It is product content identity, not governance hashing. Module/package layers
may derive private identity and lookup facts from it without reopening the
source or treating equal rendered text as equal authority.

An editor's unsaved buffer is not a trusted read. [`pietto lsp`](editor-lsp.md)
checks the buffer of a selected file in place of the file, only to report
diagnostics and facts and to [draft a contract
entry](editor-lsp.md#contract-entries-for-a-source); emission, compiled builds
and package code refuse buffer text by type.

## Modules

Each selected explicit-module input has a stable logical module identity and a
source-ordered local catalog. Imports, aliases, exports, and re-exports retain
exact declaration kind, owner, target, occurrence, and source order.

Module source uses Python-style lists with an explicit kind on every item.
For example, a module may import and re-export these kinds (`model`, the tenth, is
in [Models, paths and measures](language.md#models-paths-and-measures)):

```pietto PIE-S2708 PIE-S2708 project PIE-S2701
from "models.pietto" import (
    type UserId,
    enum Status,
    shape User,
    source users,
    table active_users,
    query report as ImportedReport,
    def is_active,
    relationship SameUser,
    constant page_size,
)
export (
    type UserId,
    enum Status,
    shape User,
    source users,
    table active_users,
    query ImportedReport,
    def is_active,
    relationship SameUser,
    constant page_size,
)
```

An import target is the path of another selected source of the project,
relative to the project root and written with `/` separators, exactly as
`inputs[].path` reports it: no `./`, no leading `/`, no `..` and no `\`.
So with `include = ["models/*.pietto"]`, `models/orders.pietto` imports from
`"models/types.pietto"`, not from `"types.pietto"`, and a source that
`[sources]` excludes cannot be imported. An unresolved target is PIE-S2701,
which names the selected paths it may have meant. Import and export
statements are read only in a `schema_version = 2` project and in the package
modules of a `schema_version = 4` one: a LEGACY_FLAT project check refuses
each one, and a single-file command warns at each one (PIE-S2708).

In a package-root project the modules of every package are checked as one set
of explicit modules, each keyed by its project-relative path. A module's
target is the path of a module of its own package, relative to the package
directory, or `package:NAMESPACE/NAME/PATH` for a module of a package that its
package declares in `[[dependencies]]`; each package keeps its own module
namespace, so two packages' `shop.pietto` never meet, and a target is never
read as a project-relative path
([Imports across packages](#imports-across-packages)). PIE-S2701's
suggestions there are only targets the importing module can write.

The target module must export the requested declarations, with the kind they
are exported as; a module may re-export an imported declaration, and such
re-exports chain through any number of modules. Kinds are `type`, `enum`,
`shape`, `source`, `table`, `query`, `def`, `relationship`, `constant` and `model` in an
EXPLICIT_MODULES project, and across packages in a package-root project;
`constraint` and `derive` declarations are not importable or exportable.
Through `0.2.4` a package module refused each `def` or `relationship` item
(PIE-S2707). [Constants in projects](language.md#constants-in-projects) gives
the rules of a constant.
A relationship call uses the exact declared shapes and actual row occurrences,
including identities reached through imported shape/source aliases. A table or
query row binds by its output columns, as in a single file, also one imported
from another module; in a project, a table or query whose output row is known
only after completion, such as a query with a JOIN read by `any(...)`, is not
yet taken (`Unavailable row argument for relationship R parameter p`), while
the same condition written out is. It does not
create a public link object, infer a FROM input or grant a foreign-key promise.

Put the declarations that several modules share, their shapes, sources,
`def`s, relationships and constants among them, in a module that those modules import,
and import each under the kind it is exported as. Never put them in a hub
module that imports those modules: a module cannot import from a module that
imports it (PIE-S2703), and a copy declared in each module is a declaration
of its own, with an identity of its own.

The module graph preserves complete import evidence separately from canonical
edges. Cycles, missing targets, collisions, blocked resolution, diamonds, and
multi-hop provenance do not select an arbitrary winner. Cross-module type,
enum, shape, source, table, and query resolution preserves nominal identity,
row facts, origin, provenance, lineage, and deterministic diagnostics.

Module catalogs, binding environments, graphs, attribution, package-neutral
identity, and inspection documents are private compiler facts. Public output
changes require a separate compatibility decision.

## Package activation, manifest normalization, and root validation

Schema v3 carries one immutable package-root activation. The current private
manifest normalizer accepts caller-supplied bytes for the logical
`pietto-package.toml` input; it performs no filesystem access.

The normalizer:

- requires the exact root array-of-table structure for assets; dependencies
  are optional and normalize to an empty tuple when absent;
- enforces UTF-8, TOML, size, key, value, and lexical-path boundaries;
- preserves occurrence order and multiplicity;
- reports the complete deterministic error set;
- rejects foreign or mixed-root construction at the canonical boundary; and
- retains each nonempty declared dependency `sha256` field without yet
  verifying it against loaded package content.

A second private pure boundary runs only after successful normalization. It
defines logical package identity as the exact, case-sensitive, Unicode-exact
`(namespace, name)` pair; validates and preserves one strict SemVer 2.0.0
release string; forms the exact identity-plus-version coordinate; requires the
activation and manifest identity/version declarations to agree exactly; and,
when the activation declares a `sha256`, validates it as exactly 64 lowercase
hexadecimal characters. Dependency declarations remain structurally retained and otherwise
unvalidated.

A third private pure boundary types the already-normalized root assets without
tightening structural normalization. Structural manifests continue to retain
every nonempty asset kind, source order, and multiplicity. The typed boundary
accepts only the exact `module_source` kind, requires its normalized
package-relative path to end in lowercase `.pietto`, and rejects every later
occurrence of an already-declared package-local path. A successful catalog
retains the exact validated root package and one source-ordered typed value per
manifest asset. It performs no filesystem access, content read, digest work, or
module construction.

A fourth private boundary locates the explicit schema-v3 root package beneath
the exact pinned project root. It rejects symbolic-link directory traversal,
pins the canonical local directory and its filesystem identity, and retains the
exact caller root and activation authorities. Location does not read the
manifest or assets, compute package-content digests, or resolve dependencies.

A fifth private boundary trusted-reads the non-symlink regular manifest and
typed assets, verifies their inspected/opened/final identities, and rejects
physical aliases between distinct declared assets. Whole-package content uses
the frozen byte framing:

```text
b"pietto-package-content-v1\0"
|| RECORD("pietto-package.toml", exact_manifest_bytes)
|| RECORD(asset_0.path, exact_asset_0_bytes)
|| ...

RECORD(path, content) =
    U64_BE(len(path.encode("utf-8"))) || path.encode("utf-8")
    || U64_BE(len(content)) || content
```

`U64_BE` is exactly eight unsigned big-endian bytes. Assets retain typed-manifest
source order. No newline, Unicode, or TOML normalization occurs; host, project,
activation, and canonical filesystem paths never enter the digest, so
relocation does not change it. When the root activation declares a pin, only
a digest matching it may produce package-owned, package-local modules; a root
without a pin yields its verified snapshot uncompared. Dependency declarations
remain retained manifest data and are not loaded or validated in this boundary.

A sixth private boundary validates every ordered dependency occurrence as one
exact identity, strict SemVer coordinate, whole-package digest pin, and local
directory locator. Authored `.` and `..` components normalize relative to the
declaring package directory; escape above the pinned project root fails closed.
Each dependency then uses the same contained-directory, trusted-byte, D1, pin,
and parsed-module loading as the root package.

The local load plan uses iterative declaration-order DFS and emits successful
packages in postorder, including the root as the final entry, each package
once. Exact duplicate occurrences remain separate edges, and so does every
occurrence that shares a loaded package: one with its coordinate and pin whose
path resolves to its project path, from a declaring package that has no other
occurrence of it or an identical one. Cycles and conflicting identities/
releases/digests/physical roots/occurrences produce private blocker evidence
without selecting a winner; Slice 9 owns their final diagnostic product.
Each loaded package keeps its own module namespace, and equal package-local
module paths are never flattened or merged; a module imports from another
package only through a direct dependency
([Compiling a package-root project](#compiling-a-package-root-project)).

The seventh private boundary converts existing load-plan blockers into ordered,
canonical rejection diagnostics without re-running traversal or filesystem
loading. Cycle messages retain the DFS occurrence chain; conflict facts retain
every evidenced cause and every occurrence the package accepted before the
conflicting one. Diagnostic text uses only package coordinates, authored
and resolved logical paths, and occurrence positions—never host paths,
filesystem identities, or object ids. Exact duplicate and shared edges
accepted by the planner remain accepted and produce no rejection.

This is a private package foundation, not a package manager. It adds no version
ranges, solver, remote or registry access, installation beyond the pinned
packages that [`pietto fetch`](#fetching-dependencies) and
[`pietto package update`](#updating-a-dependency) place,
lockfile, public package graph, public diagnostic code, recovery behavior, database behavior, or
public package API.

The private package inspection that this foundation once derived from a
load-plan result, its `pietto.package-inspection.v1` canonical bytes, its
pure evaluator and its frozen differential vectors retired in `0.2.5` with
the package explain document, their only consumer.

The settled Phase 55 local package foundation is one explicit compiler-only
chain: schema-v3 activation -> structural manifest -> exact identity and typed
assets -> trusted loading and D1 content identity -> exact local dependency
plan -> deterministic rejection. Later ownership remains separate: Phase 59
owns richer local package graph, provenance, and lineage. The current roadmap
assigns reusable local semantic assets to Phase 74, remote assets and trust to
Phase 84 and exact shared dependencies to Phase 85. The
[package compilation roadmap](roadmap.md#package-compilation-pc) gives the
triggers for version selection and a separate lock file.
Phase 67 owns result interchange and Phase 68 owns explicit execution.

## Inspection and portable boundaries

Private module inspection serializes current compiler facts canonically and
without host-path or authority leakage. The portable pure boundary and
differential vectors protect deterministic representation, exact construction,
and anti-graft behavior. They are retained current invariants even though some
test owners still have historical Phase names.

## Evidence-path compatibility

Some private capability facts intentionally carry exact retained spec, plan,
and test paths as evidence identity. Those paths remain tracked until a
separately authorized product change migrates the facts and their consumers.
Their historical-looking names do not make them lifecycle status authority;
[status](status.md) and live Git/CI own lifecycle state.

## Project SQL emission

`pietto emit-sql --project ROOT --module LOGICAL_MODULE --kind {table,query,check} --name NAME
--dialect {postgres,mysql,duckdb,sqlite,snowflake,bigquery,trino,redshift} --emission-contract FILE`
compiles exactly one declaration of an explicit-module project (schema 2) or the [root package](#compiling-a-package-root-project)
of a schema 4 project into the `pietto.sql-emission.v1` artifact
(`pietto.sql-emission.v2` for a VERIFIED query with header parameters, see
[project CLI JSON v2](spec/project-cli-json-v2.md#emit-sql-result)).
The last four dialects take tables and queries only, and their VERIFIED artifact
is `pietto.warehouse-sql.v1` ([warehouse SQL](spec/warehouse-sql-v1.md)).
With `--kind check` it compiles one
[data rule of the project](language.md#data-rules-of-a-project) into the
`pietto.check-emission.v1` document, or, where NAME is a table or query, the
[rules that it relies on](language.md#the-rules-that-a-query-relies-on).
`--module` is the module's project-relative path with `/` separators, such as
`models/queries.pietto`; when nothing matches, the error lists the project's
modules, or the declarations of that kind in the module.
The emission contract is a normalized project-relative JSON file read once through the
same pinned-root trust rules as project sources; legacy-flat projects and
`schema_version = 3` package roots are rejected as `config_schema`. See the
[PostgreSQL example](../examples/README.md#postgresql)
and the [Slice13 contract](spec/phase66-slice13-project-emit-sql-cli-explicit-contract-atomic-output-v1.md).

For repeated compilations with fixed arguments, add
[`--format json --session`](spec/project-cli-json-v2.md#project-emission-sessions)
and write a `compile` line for each response. Each request reopens the
project and contract. The process can reuse verified compiler work in memory.

`--request FILE`, in place of `--module`, `--kind` and `--name`, compiles a query over one
[model](language.md#models-paths-and-measures) that a JSON document asks for, and no module holds
([Request v1](spec/request-v1.md)).

Use [`emit-change`](spec/cli-json-v1.md#emit-change) for a file-local
change. `emit-sql --all` selects tables, queries and data rules only. A
[recursive relation let](language.md#recursive-relation-lets) belongs to
its enclosing relation and has no independent selector.

The project is checked as a whole before any owner is emitted, so one
module's error stops every owner: a parse or semantic error in any selected
module, one that no other module imports included, makes every table and
query BLOCKED with every diagnostic of the project in order, and `--all` then
returns that failure document with no items
([project CLI JSON v2](spec/project-cli-json-v2.md#emit-sql-result)). The
document of one owner carries the warnings that stand in no table, query or data
rule and those of the relations whose SQL its statement holds, and the document
of a data rule those of its own text; `check --project` lists all of them.
`explain --project`, `compile_sql`, `compile_all_sql` and `compile_query`
follow the same rule, and `fmt --project` refuses the whole run for a module
that does not parse. A target's refusal is per owner instead: a PIE-B
blocker blocks its owner and every owner whose SQL reads the refused
relation, and the others stay VERIFIED, as does a set operation that gives a
`None` output of the refused relation
[its type](language.md#types-of-set-columns); only `--all --output DIR`, which
writes nothing unless every item is VERIFIED, needs them all. A relation that
only such a set reads can be a relation `let` of the set's query, which is no
item. To emit while a
module is broken, leave it out of the selection with `[sources].exclude`,
together with every module that imports it, and drop its entries from the
emission contract.

A package-root project (`schema_version = 4`) is compiled with its whole
package tree, as `check --project` checks it
([Compiling a package-root project](#compiling-a-package-root-project)), and
each module is named by its project-relative path. It is all or nothing: a
package of the tree that does not load, with the error `check --project`
reports, makes the emission INPUT_REJECTED, and an error in any module
BLOCKED. Only the root package's tables and queries are emitted: `--module`
names a module of the root package, a module of a dependency package is
refused as `emission_selector`, and `--all` covers the root package's tables
and queries in project authority order. The data rules of a dependency's module,
whose rows are in your database as much as the root's are, are selected with
`--kind check` and `--module`. A contract's `sources[].module` names
any module by its project-relative path, a dependency's too. `--output` that
names any package's manifest, the root's included, is refused as `output_path`,
as one that names the configuration, a source or the contract is.

`--output FILE` writes the JSON artifact in either `--format`: with
`--format text`, the readable presentation goes to stdout and the file still
holds the JSON document. Only a VERIFIED artifact is written.

`--all` selects all module-level tables and queries, exported or not, never
a relation `let`, or the exact AND
filter supplied by any of `--module`, `--kind`, and `--name`, in project
authority order. After them come the checks that the modules declare, or with
`--kind check` every data rule alone; there a `--name` that no rule has selects
the tables and queries of that name, each with the
[rules that it relies on](language.md#the-rules-that-a-query-relies-on).
With `--format json`, stdout is `pietto.sql-emission.batch.v1`;
`--format text` concatenates the existing per-item text/error presentations.
Every JSON item embeds
the byte-identical single-owner document. Its `--output DIR` creates a
new directory on Windows and on supported Linux
filesystems, writes numbered
JSON artifacts atomically without replacing existing names, and writes the
batch `manifest.json` last. On Windows it writes by path and resolves DIR's
ancestors by path ([project CLI JSON v2](spec/project-cli-json-v2.md)). Other
platforms, macOS among them, do not
support `--output DIR`: they use batch
stdout, or call `compile_all_sql(...)`
of the [Python compile API](#getting-project-sql-from-python), which returns
the batch document that `--all --format json` prints, and write the files
themselves. An
existing path is refused and a directory without its manifest is incomplete.
The complete batch JSON is limited to 64 MiB, including its envelope and final
newline, for text, JSON and directory output alike. Exceeding the limit returns
INPUT_REJECTED / exit 2 with no items or output directory; narrow the selectors.
The existing per-item limit and calls without `--all` are unchanged.

Every emitted blocker includes an actionable `suggestion`, also rendered as its
text hint. This is an additive change to failure documents after 0.1.6; older
strict JSON readers must upgrade. VERIFIED documents gain no suggestion field.

In a PostgreSQL or MySQL project a JOIN changes nothing about where a scalar
call, a cast, a conditional, a literal list or a comparison chain may stand: an
`on`, a WHERE, a `let`, a `qualify`, a SELECT item and the test of a group's rows
all take it, in the query with the JOIN and in the queries beside it. Each
operation must have a supported argument and result representation on the
selected target. An `on` keeps the filter with its
JOIN: `left join r on l.id == r.id and lower(r.label) == "x"` returns every row
of `l`. A FULL JOIN takes only
[equalities of fields](language.md#mysql-project-full-join), `==` or `same_value`.
Every set form takes each type whose [values compare](language.md#equal-rows-of-a-set), and
`union all` also `Bytes` and `Json`. The result contract gives a `Timestamp` or an `Instant`
six decimal places, however few the column of an operand has. A finite `Float` column takes part in
every set form on PostgreSQL, comparing by Float equality (`-0.0 == 0.0`; see
[Float values](language.md#float-values)), and so does a window
`percent_rank`/`cume_dist` result. MySQL takes both in every set form too,
where it writes a set other than UNION ALL as
[groups](language.md#mysql-float-sets), because its own set operations keep
`-0.0` and `0.0` apart.

### Getting project SQL from Python

`pietto.compiler` returns the same JSON document without a subprocess
(see the [Python compile API](spec/python-compile-api-v1.md)):

```python
import json
from pietto.compiler import compile_sql

emission = compile_sql("shop", module="models/queries.pietto", kind="query",
                       name="orders", dialect="postgres",
                       emission_contract="contract.json")
if emission.status == "VERIFIED":
    sql = json.loads(emission.document)["sql"]
```

`emission.document` is byte for byte what `emit-sql --project ... --format json`
prints for the same arguments, `constants={"cutoff": "2024-02-29"}` is
`--set cutoff=2024-02-29`, and `emission.status` is its `status`.
`compile_all_sql(...)` is `--all`, with optional `module`, `kind` and `name`
selectors. Only a wrong Python argument type raises `TypeError`; rejected
values, absent selectors, BLOCKED and the batch limit are returned documents.

With a plain path, each `compile_sql(...)` call prepares the whole project.
One `compile_all_sql(...)` call shares the preparation across all matching
owners and returns each owner's single-owner document as an item.
Both accept a [`ProjectSession`](spec/python-compile-api-v1.md#incremental-parsing)
to reuse unchanged compiler work across calls.
The selectors are an exact AND filter: `module` alone takes every table and
query of that module, `module` with `kind="query"` its queries, and `name`
alone the owners of that name in every module; narrowing them shortens the
emission, not the preparation, and no selector names an arbitrary set of
owners. This is how the current release works, not a promise
([Resources And Scope](spec/python-compile-api-v1.md#resources-and-scope)).

### Exporting a dbt package

Reserve a separate target schema before running dbt. It can replace models
and remove temporary and backup tables there. Pietto checks for conflicts
with relations in the contract. Other tables can be invisible to the export.

`pietto export-dbt --project ROOT --emission-contract FILE --prefix NAME
--output DIR` writes the selected tables and queries of a PostgreSQL project,
each VERIFIED, as a new dbt package: one model per statement, whose SQL is its
VERIFIED `sql`, with its source lineage and an enforced column contract,
written all or nothing on Linux and Windows. It is alpha; the
[dbt export page](spec/dbt-export-v1.md) gives its layout, mapping and
refusals. Use `--request` or `--fixed-member` to write one
[fixed report](spec/dbt-export-v1.md#fixed-reports).

Use [`--model-checks`](spec/dbt-export-v1.md#model-checks) to include
dependencies between selected models and dbt tests for required fields
and eligible grouping keys. The SQL body still reads its original inputs.
Use [`--data-tests`](spec/dbt-export-v1.md#source-data-tests) to have dbt test
the source tables before it builds the models: the rules that their shapes, types
and contract state, and the project's `check` blocks.
Pietto writes files only. Running dbt is a separate operation. The
[tested combination](spec/dbt-export-v1.md#status) is dbt Core 1.12
with dbt-postgres 1.11.0 on Linux x86-64.

### Exporting a Cube model

`pietto export-cube --project ROOT --emission-contract FILE` writes one
YAML document to standard output. This alpha command maps PostgreSQL
sources to physical relations and verified tables and queries to SQL.
A Pietto model adds keys, joins, dimensions, measures and a view rooted
at its relation. Use that view for requests and read `meta.pietto.omitted`
for paths or members the [mapping](spec/cube-export-v1.md#models) leaves out.
Date and timestamp dimensions default to strings. Pass `--time-dimensions`
for calendar grouping and check the database and Cube time zones together.

Even with `--kind source`, map every declared field once in declaration
order. An incomplete, empty or reordered list gives `cube_input`, exit 2
and no YAML. Cube reserves `constructor` for cube names and `sql` and
`sql_table` for dimension names. See [Cube export](spec/cube-export-v1.md)
for selectors, SQL literal limits and an example.

For one [fixed report](spec/cube-export-v1.md#fixed-reports), supply
`--request` or `--module MODULE --name MODEL --fixed-member MEMBER`.
PostgreSQL is the default. Pass `--dialect sqlite` for the
[SQLite subset](spec/cube-export-v1.md#sqlite-reports).

### Emission contract values

The contract `target` is `{"family": "postgres", "release": "18.7"}`,
`{"family": "mysql", "release": "8.4.13"}`,
`{"family": "duckdb", "release": "2.0.1"}` or
`{"family": "sqlite", "release": "3.53.2"}`. Its family must equal `--dialect`.
`export-dbt` always takes `postgres` and `export-cube` defaults to it.
A mismatch gives `emission_contract_schema` before reading the rest and names the
[commands that write one](#writing-a-contract-for-an-existing-database) for
that target, as it does for a file that is not there and as each command that
needs the option does without it. Another release is
BLOCKED with `PIE-B1003`. A DuckDB source has the `scan`
`"arrow_registration"` and the `relation` `{"namespace": "arrow", "name":
KEY}`, whose name is its `duckdb.arrow` key, and DuckDB emission admits only
the limited forms of the [DuckDB Arrow route](spec/duckdb-arrow-route-v1.md).
A SQLite source has the `scan` `"relation_rows"` and the `relation`
`{"namespace": "main", "name": NAME}`, whose name is its `sqlite.table`
string, and SQLite emission admits only the forms of
[SQLite project mode](spec/sqlite-project-v1.md). A statement that
joins sources needs one entry for each source it reads, a self-join's
source once, and each entry is checked as a single source's is.
Each source field's `representation` gives its
`storage`, its `nullable` (`false` for a non-null field, `true` for an optional
one) and its `domain`:

| Logical type | PostgreSQL `storage` | MySQL `storage` | DuckDB `storage` | SQLite `storage` | `domain` |
|---|---|---|---|---|---|
| `Int` | `pg_int2`, `pg_int4`, `pg_int8` | `my_tinyint`, `my_smallint`, `my_mediumint`, `my_int`, `my_bigint`; unsigned `my_utinyint`, `my_usmallint`, `my_umediumint`, `my_uint`, `my_ubigint`; `my_year` ([MySQL's integers](#mysql-integers)) | `arrow_int64` | `sqlite_integer` | `int_range`, with string `min` and `max` inside the storage range, which ends at 9223372036854775807 for `my_ubigint` and is 0 to 2155 for `my_year` |
| `Bool` | `pg_bool` | `my_bool01` | `arrow_bool` | `sqlite_bool01` | `bool01` |
| `Text` | `pg_text`, `pg_varchar`, `pg_char` | `my_varchar`, `my_char`, `my_text` ([`length`](#text-storages)) | `arrow_string` | `sqlite_text` | `text`, with `max_characters`, `encoding` `UTF8` (MySQL `utf8mb4`, SQLite `UTF-8`), `collation` the [column's own](#text-collation), such as `C` or `en_US.utf8` (MySQL `utf8mb4_0900_bin` or another `utf8mb4_` one; SQLite `BINARY`, DuckDB `C`), and `padding` `NO PAD`, or `PAD SPACE` where another collation than the binary one pads |
| `Decimal(p, s)` | `pg_numeric`, with `precision` and `scale` `null` for a [`numeric` without digits](#numeric-without-digits) | `my_decimal` | `arrow_decimal128`, `p` at most 38 | `sqlite_decimal_integer` or `sqlite_decimal_text`, `p` at most 18, or `sqlite_decimal_real`, `p` at most 15 ([Decimal values](spec/sqlite-project-v1.md#decimal-values)) | `decimal`; the domain's `precision` and `scale` are `p` and `s`, and so are the storage's when it specifies digits. SQLite storage has only its `kind`. On DuckDB and SQLite the domain may also have `min`, `max` or both, as exact decimal text such as `"0"` ([Decimal sums](spec/duckdb-arrow-route-v1.md#decimal-sums)) |
| `Float` | `pg_float8` | `my_double` | `arrow_float64` | `sqlite_real` | `finite_float`, with `format` `binary64` |
| `Timestamp` | `pg_timestamp` | `my_datetime` | `arrow_timestamp_us` | `sqlite_timestamp_text_us` | `timestamp`, with the decimal places of the column's seconds, 0 to 6, as `fractional_seconds` of the PostgreSQL and MySQL storage |
| `Instant` | `pg_timestamptz` | `my_datetime`, which holds UTC, or `my_timestamp` | `arrow_timestamp_us_utc` | `sqlite_instant_text_us`, the text of a timestamp in UTC, or `sqlite_instant_integer_us`, the microseconds since 1970-01-01 00:00:00 UTC | `instant`, with `fractional_seconds` as for a `Timestamp` |
| `Date` | `pg_date` | `my_date` | `arrow_date32` | `sqlite_date_text` | `date` |
| `UUID` | `pg_uuid` | `my_uuid_bytes` | `arrow_uuid_fixed_size_binary_16` | `sqlite_uuid_blob` | `uuid`, with `encoding` `standard_bytes` |
| `Bytes` | `pg_bytea` | `my_blob`, of which `mysql_rows` [reads a `BLOB` column alone](execution.md#mysql-sources), or `my_varbinary` with a `length` of 1 to 65535 bytes | `arrow_binary` | `sqlite_blob` | `bytes` |
| `Json` | `pg_json`, `pg_jsonb` | `my_json` | `arrow_json_utf8` | none | `json` |
| an `enum` | `pg_enum`, with the `schema` and the `name` of the type | `my_enum` | none | none | [`enum`](#enum-storages), with its `labels` in the order of the database |

<a id="text-storages"></a>
On PostgreSQL and MySQL a `Text` field's `storage` names the type of its
column. `length` is the length in the column's DDL, and `max_characters` is at
most that `length`:

| Column | `storage` |
|---|---|
| PostgreSQL `text` | `{"kind": "pg_text"}` |
| PostgreSQL `varchar(n)` | `{"kind": "pg_varchar", "length": n}`, `n` from 1 to 10485760 |
| PostgreSQL `varchar` without a length | `{"kind": "pg_varchar", "length": null}` |
| PostgreSQL `char(n)` | `{"kind": "pg_char", "length": n}`, `n` from 1 to 10485760 |
| MySQL `VARCHAR(n)` | `{"kind": "my_varchar", "length": n}`, `n` up to 16383 |
| MySQL `CHAR(n)` | `{"kind": "my_char", "length": n}`, `n` from 1 to 255 |
| MySQL `TINYTEXT`, `TEXT`, `MEDIUMTEXT`, `LONGTEXT` | `{"kind": "my_text", "length": n}`, `n` the column's bytes: 255, 65535, 16777215 or 4294967295 |

The value of a `char(n)` column is its text without the trailing spaces, on
both targets, so no value of one equals `"ab "`. PostgreSQL pads such a column
with spaces that some of its operations ignore and others keep, so Pietto's SQL
reads it as `CAST(column AS pg_catalog.text)` in each place. An index on the
column itself does not serve such a read; one on `(column::text)` does. The fixed statements of
[data rules](language.md#data-rules-of-a-project) read the column itself where the spaces change nothing: to
test it for NULL, to count its characters, to group by it and beside another `char(n)`. The
cast hides the type of the column, so both PostgreSQL routes compare it with the
catalog before a statement that reads it, also under `verify="trust"`: a
`pg_char` field over a column that is not a `char(n)`, and a `char(n)` column
under another storage, are refused with `PIE-R2007` (`source_column_type_mismatch`).

MySQL gives a `CHAR` value without the spaces, and its SQL reads the column as
it is, with two exceptions. In an index on the column `ab ` stands as `ab`, and
so does `ab c` in an index on the first three characters. MySQL answers two
shapes wrongly out of such an index:

- `<`, `<=`, `>` and `>=` are written over
  `CAST(column AS CHAR CHARACTER SET utf8mb4)`, unless the other side is a
  literal in the SQL whose characters all sort after the space (U+0020).
- A filtered `min` or `max` without `group by` is written over
  `COALESCE(argument)`.

MySQL can look up one column by another that a set or an equality ties to it.
So where a source that the query reads has a `my_char` field, even a field that the
query does not use, the two hold for every `Text` column, a `VARCHAR` one
included, and for every such `min` and `max`. That comparison finds no range in
an index, and that `min` or `max` reads each row that passes the filter. A shape
without the `CHAR` column avoids both.

Every other rule for `Text` is the same for each of these columns: what a page
says of a `VARCHAR` column holds for a `CHAR` one too. MySQL project emission
refuses a `my_text` column in more places:

- `count_distinct` of several columns;
- `first` and `last`, as the value or in their `order by`;
- `lag` and `lead` with a default;
- the `on` of a FULL JOIN.

It also refuses a `concat`, `replace`, `lower` or `upper` whose result can pass
16777216 characters ([Expressions](language.md#expressions)). Declare the length that the data has, not the bytes that the
column holds: `{"kind": "my_text", "length": 4294967295}` with a `max_characters` of
2000 takes them all.

A MySQL `recursive union distinct`, or a table walk with `as distances`, can combine
`my_text` with `my_varchar` or `my_char`. Each `Text` component of the vertex gets a working column wide
enough for both the anchor and the step destination. If either can exceed
16383 characters, emission refuses the component with `PIE-B1002`
(`set_column_storage_mismatch`). The join compares the incoming edge key
without storing it in the vertex.

A result column names the type of the target's text values, not of the column
it reads: `pg_text`, `my_varchar` or `my_utf8mb4_text`.

DuckDB and SQLite store UUIDs as 16 bytes in network order. For instance,
`00112233-4455-6677-8899-aabbccddeeff` starts with bytes `00 11 22 33`.
In Python, supply `uuid.UUID` parameters. Use `u.bytes` for a stored
value. For an Arrow input column choose `pa.binary(16)`.

`Bytes` preserves the exact byte sequence, including zero bytes. Compare two
byte fields with `==` or `!=`. An empty sequence is distinct from SQL NULL.
For example, a nullable MySQL VARBINARY(32) has the representation
`{"storage":{"kind":"my_varbinary","length":32},"nullable":true,"domain":{"kind":"bytes"}}`.

Read a `Json` field directly or test whether it is SQL NULL. Results preserve
the JSON text returned by the engine. A SQL NULL gives a null slot, a JSON
null gives the four characters `null`, and a JSON string containing those
characters gives `"null"` including its quotes. The database can change
whitespace, key order and duplicate keys before Pietto sees the document.
For example, PostgreSQL `jsonb` can collapse duplicate keys that `json`
preserves. JSON has no implicit comparison or conversion to `Text`.

<a id="enum-storages"></a>
A field of an `enum` reads a column of a type that `CREATE TYPE app.mood AS ENUM (...)` made
on PostgreSQL, or a MySQL column `ENUM(...)` of the character set `utf8mb4`:

```json
{"storage": {"kind": "pg_enum", "schema": "app", "name": "mood"}, "nullable": false,
 "domain": {"kind": "enum", "labels": ["sad", "ok", "happy"]}}
```

On MySQL the storage is `{"kind": "my_enum"}`. The `labels` are those of the column in the order in
which the server sorts them, and the module's `enum` has the same labels in the same order. Another
order is BLOCKED with `PIE-B1001` `enum_labels_mismatch`, since `<` and `order by` go by the
[order of the declaration](language.md#enum-order). Before a query that reads the column a route compares the
contract's labels with the catalog, also under `verify="trust"`, and refuses others with `PIE-R2007`
`source_enum_labels_mismatch`. `pietto contract draft` writes the `enum` and the entry; a label that
no `enum` can declare, such as `in progress` or the empty one, leaves the column out, and its review item says how
to read it as a `Text`. On PostgreSQL use a view with `st::text`. On MySQL the route refuses a view with
`CAST(st AS CHAR)`, even though it can read a view with `CAST(n AS SIGNED)` for an integer column `n`.
Give the label a column of its own with `ADD COLUMN st_text VARCHAR(11) CHARACTER SET utf8mb4 AS (CAST(st
AS CHAR CHARACTER SET utf8mb4)) STORED`.

On MySQL, `pietto contract` and the route refuse an `ENUM` whose collation takes two labels for one,
such as `'ok'` and `'OK'` under `utf8mb4_0900_ai_ci`. Its groups and indexes can merge the two. Give the column
a collation that tells them apart, such as `utf8mb4_0900_as_cs` for this pair. If the column repeats the
same spelling, remove the duplicate first. Even a case-sensitive collation can merge labels.
For example, `utf8mb4_hu_0900_as_cs` treats `Ccs` and `CsCs` as equal. The
[snapshot query](spec/contract-snapshot-v1.md#the-snapshot) and each execution ask MySQL to compare
the labels under the column's own collation. If a dump or an older snapshot cannot prove that the
labels differ, take a new snapshot with `pietto contract snapshot-query`.

On PostgreSQL, `pietto contract draft` and `pietto contract check` see the labels in the snapshot. The snapshot says
nothing about casts or operator classes. Before reading the column, both PostgreSQL routes check the live
catalog, even under `verify="trust"`. They refuse the enum with `PIE-R2007` `source_type_not_admitted` if
you added an implicit cast from it, a cast from it to `text` or `json` through a function, or a default B-tree or
hash operator class for it. These can change how SQL converts or compares the labels.

A result has the label as a text. Two enums compare only where they are one `enum` and, on
PostgreSQL, one type of the database. MySQL stores `''` for a text that is no label where its SQL mode is not strict:
the rule [`SOURCE.FIELD.enum.ENUM`](language.md#data-rules-of-a-project) finds such a row, and a query that
returns it fails with `PIE-R3005`. A query that only tests or counts it does not fail: no `<`, `==` or `in`
beside a label is True for it, `is not None` is, and a group of its own has it. On DuckDB and SQLite an `enum` has no storage
(`PIE-B1003` `enum_storage_not_admitted`): declare the field as `Text` and test its labels with a
[`check`](language.md#data-rules).

`finite_float` excludes NaN and ±Infinity: `row_domain_matches` declares
that every stored Float is finite. A row that holds one violates that premise
and its results are undefined.

Premises declare facts about the database that the compiler cannot see. A
source premise goes in that source's `premises` with `"scope": "source"`; a
statement premise goes in `environment` with `"scope": "statement"`:

| Key | Scope | PostgreSQL value | MySQL value | DuckDB value | SQLite value | Needed |
|---|---|---|---|---|---|---|
| `row_domain_matches` | source | `true` | `true` | `true` | `true` | on every source the statement reads, but for a [data rule](language.md#data-rules-of-a-project) that tests it; otherwise `PIE-B1001` |
| `read_only_object` | source | `true` | `true` | `true` | `true` | on every source the statement reads; otherwise `PIE-B1001` |
| `row_security` | source | the name of the role that reads the source, such as `"app_reader"` | none: BLOCKED with `PIE-B1003` `premise_not_admitted` on a source that the statement reads | none: BLOCKED with the same word | none: BLOCKED as on DuckDB | on a source whose table, or a table below its view, has [row security](execution.md#row-security): the SQL is the same without it, and the attempt is refused |
| `client_encoding` | statement | `"UTF8"` | `"utf8mb4"` | `"UTF8"` | `"UTF-8"` | whenever the statement reads a source |
| `operator_environment` | statement | `"builtin_only"` | `"builtin_only"` | `"builtin_only"` | `"builtin_only"` | when the SQL computes more than the selected columns, for example a value, a filter, an ordering or a limit; on DuckDB only when the statement has a `where`, a `having` or arithmetic in its final projection |
| `identifier_case` | statement | `"quoted_exact"` | `"lower_case_table_names=0"` | none: BLOCKED with `PIE-B1003` `premise_not_admitted` | none: BLOCKED as on DuckDB | when the SQL needs named stages (a `WITH` clause), for example for `where`, `group by`, `order by`, `limit`, a window, a JOIN, a relation `let`, a set operation, or a read of another table |
| `session_time_zone` | statement | not used | `"+00:00"` | none: BLOCKED with `PIE-B1003` `premise_not_admitted` | none: BLOCKED as on DuckDB | on MySQL when a source that the statement reads has a field in `my_timestamp`, whose values MySQL shows in the session's time zone |
| `parameter_protocol` | statement | `"postgres_extended"` | `"mysql_prepared"` | `"duckdb_prepared"` | `"sqlite_prepared"` | when the artifact has a placeholder: a literal under `--literal-policy bind-safe`, or a read of a header parameter |

If you run SQL with placeholders on MySQL through `mysql-connector-python`
26.10.0 yourself, connect with `use_pure=True`. The C extension of that release
writes past the end of its list of values when a `Decimal` stands in the second
half of them, and the process can crash. The [`mysql_rows` route](execution.md#mysql-rows)
has a client of its own.

A needed statement premise that is missing is BLOCKED with `PIE-B1004`, and
one with another value with `PIE-B1005`. A plain projection of source columns
needs only the source premises and `client_encoding`. The statement premise
`resource_limits` (an object that lowers `sql_bytes`, `artifact_bytes`,
`nodes`, `parameters` or `columns`) and `session_sql_mode` are optional; a
DuckDB or SQLite contract that declares `session_sql_mode` is BLOCKED like one
that declares `identifier_case`. The field premises `value_domain`,
`encoding`, `collation`, `padding` and `comparison_prefix_bytes` are optional
and must agree with the field's `domain`.

A premise declared again with the same bound scope, key and canonical value
is an exact repeat, and it is accepted, in any number of copies: within
`environment`, within one source's `premises`, or across both. Each copy is
still checked on its own, so a field premise that disagrees with the field's
`domain` is BLOCKED with `PIE-B1005` however many copies there are. A
`{"kind": "source", "selector": ...}` scope binds the same scope as `"source"`
inside that source's description, and values compare as canonical JSON, so the
order of an object's keys does not matter. The SQL is unchanged.
`request.contract` echoes every declaration in input order, as
`target.environment` does for those in `environment`, and a requirement that
uses the premise cites the position of each copy (positions count
`environment` first, then each source's `premises`). Two declarations of one
key in one bound scope with different canonical values are BLOCKED with
`PIE-B1005`, also on a source the statement does not read. A source is
described once: a second description of it is INPUT_REJECTED
(`emission_selector`, `Duplicate source description.`).

For a MySQL example, declare `source items: Item = mysql.table("fixture.items")`
in `main.pietto`. The shape has required fields `id: Int` and `label: Text`
in that order. The contract maps them to `item_id` and `item_label`.

```json
{
  "format": "pietto.emission-contract.v1",
  "target": {"family": "mysql", "release": "8.4.13"},
  "sources": [{
    "selector": {"module": "main.pietto", "kind": "source", "name": "items"},
    "relation": {"namespace": "fixture", "name": "items"},
    "scan": "relation_rows",
    "fields": [
      {"ordinal": 0, "name": "id", "column": "item_id",
       "representation": {"storage": {"kind": "my_bigint"}, "nullable": false,
                          "domain": {"kind": "int_range", "min": "0", "max": "100"}}},
      {"ordinal": 1, "name": "label", "column": "item_label",
       "representation": {"storage": {"kind": "my_varchar", "length": 64}, "nullable": false,
                          "domain": {"kind": "text", "max_characters": 64,
                                     "encoding": "utf8mb4", "collation": "utf8mb4_0900_bin",
                                     "padding": "NO PAD"}}}
    ],
    "premises": [
      {"key": "row_domain_matches", "scope": "source", "value": true},
      {"key": "read_only_object", "scope": "source", "value": true}
    ]
  }],
  "environment": [
    {"key": "client_encoding", "scope": "statement", "value": "utf8mb4"},
    {"key": "operator_environment", "scope": "statement", "value": "builtin_only"},
    {"key": "identifier_case", "scope": "statement", "value": "lower_case_table_names=0"}
  ]
}
```

#### Writing a contract for an existing database

The compiler never connects to a database. Take a catalog snapshot with
your own client and let Pietto draft the contract from it:

```sh
pietto contract snapshot-query --dialect postgres --schema app > snapshot.sql
PGCLIENTENCODING=UTF8 psql -X -At -v ON_ERROR_STOP=1 -f snapshot.sql > catalog.json
pietto contract draft --project . --dialect postgres --from catalog.json \
    --emission-contract contract.json --write
```

Run the query with an [ordinary account](spec/contract-snapshot-v1.md#the-catalog-query), not as a superuser.
With `--module PATH` the draft also declares the snapshot's other tables in that
file, which may be the project's first. A table or a column whose name is no Pietto name, such as
`"Unit Price"`, gets [another one](spec/contract-snapshot-v1.md#names-of-a-new-module) there, `unit_price`,
and the contract keeps the name in the database. The draft's `review` list names every member it could not take from the
catalog; [offline contracts](spec/contract-snapshot-v1.md) give the rules.
Without access to the database, `--from` also takes a schema dump
(`pg_dump --schema-only`, `mysqldump --no-data --databases`, DuckDB's
`EXPORT DATABASE`, sqlite3's `.schema`), dbt's `manifest.json` with
`catalog.json` and, for DuckDB, an Arrow IPC or Parquet file, which
[state less](spec/contract-snapshot-v1.md#other-inputs); the review lists
what each leaves open. With `--module`, `--queries queries.sql` declares only
the tables and columns that your existing SELECT statements read, with a
relationship for each join on a key.
`pietto contract check --project . --emission-contract contract.json
--against catalog.json` later reports where the database has drifted from
the contract, such as a renamed column; the server routes refuse a query that
reads such a column with the [same words](execution.md#premise-verification).
A contract may also be written by hand. Its members come from three places:

- **The project and the target.** Each entry's `selector` and `scan`, the
  fields' `ordinal`s and `name`s in shape order, each `nullable`, which
  follows the field, each `domain` kind, a `Decimal(p, s)` field's
  `precision` and `scale`, and a `Text` domain's `encoding`, which are the
  target's values in the table above, as are its `collation` and `padding` on
  DuckDB and SQLite. The premise values are those of the premise table.
- **The database's catalog.** The `relation`'s namespace and name and each
  field's `column`; on PostgreSQL and MySQL the contract is the only
  authority for these names, so a source may read a table other than the
  one its connector string names, while a SQLite or DuckDB relation repeats
  its connector's name. Also an `Int` column's width, which picks its
  `storage` and bounds its `int_range`, and a `Text` column's type,
  length ([`Text` storages](#text-storages)) and, on PostgreSQL and MySQL, its
  [collation](#text-collation).
- **Your promises, which no catalog states.** Every premise is a fact about the
  database that the compiler cannot see: `row_domain_matches` promises
  that every stored row fits its fields as declared, with no NULL behind a
  non-null field, only finite `Float` values and no `Int` outside its
  `int_range`, which the `not_null` and `domain`
  [data rules](language.md#data-rules-of-a-project) test before you promise it,
  and `client_encoding`, `operator_environment`,
  `identifier_case` and `parameter_protocol` promise the session that runs
  the SQL. On PostgreSQL `operator_environment` promises that no operator or function
  of another role comes before the server's own, for which the routes set `search_path`
  to `pg_catalog`. Set it too if you run the SQL yourself in a database where another
  role can create objects. An `int_range` or `max_characters` narrower than the column
  allows is a promise too; on SQLite a narrowed `int_range` is the evidence
  that admits `sum` and arithmetic
  ([SQLite project mode](spec/sqlite-project-v1.md#emission-contract-values)).
  The compiler takes your word for each promise. On PostgreSQL and MySQL
  `execute()` verifies two parts by default: that no NULL stands behind a
  non-null field that the query reads, and that each `Text` column that it
  compares, orders or groups, or whose letters it reads, has the declared collation
  ([Premise verification](execution.md#premise-verification)).

<a id="text-collation"></a>A `Text` value has [one equality and one
order](language.md#text-collation), those of its bytes, on every target. The
`collation` of a PostgreSQL or MySQL field says what the column has, and the SQL
follows from it:

| Declared `collation` | The SQL |
|---|---|
| binary: `C`, `POSIX`, `ucs_basic` or `pg_c_utf8` on PostgreSQL, `utf8mb4_0900_bin` on MySQL | uses the column as it is, and so its indexes, on PostgreSQL but for a comparison with [a computed text or a column of another collation](language.md#postgresql-text-indexes) |
| another: any other deterministic collation of the schema `pg_catalog`, such as `en_US.utf8`, or any other `utf8mb4_` collation, such as MySQL 8.4's default `utf8mb4_0900_ai_ci` | writes `COLLATE "C"` or `COLLATE utf8mb4_0900_bin` after the field, on MySQL in every equality, a JOIN's `on` and `x in r` too, and on both in an `order by`, `<`, `between` and `like`, in a `matches`, in a `group by`, `distinct`, `partition by` and `count_distinct`, and in a set operation that compares rows, and on PostgreSQL after a field that `x if test else y`, `coalesce` or `nullif` can give [beside a literal](language.md#text-collation). [`lower` and `upper`](language.md#text-collation) name the declared one again where the SQL has changed it on PostgreSQL, and the binary one on MySQL |

In a PostgreSQL `union all`, a `None` operand takes its type from the other
operands and leaves their collation in place. For example, in a
[recursive walk](language.md#recursive-relation-lets) the seed has no
`path_1` yet. Calling `lower(path_1)` uses the destination column's
collation on every step that supplies a value.

A MySQL contract that declares `utf8mb4_0900_bin` for a column with
`utf8mb4_0900_ai_ci` can give SQL that takes `'a'` and `'A'` for one text.
Draft the contract from the database. If you run the SQL yourself, run the
[collation checks](language.md#the-rules-that-a-query-relies-on) first.
PostgreSQL's deterministic collations all compare `==` by the bytes, so there only two
fields with two collations get it. A literal or parameter beside a field has none either in a
`==`, `!=`, `in` or `not in`, and in a range where the field's collation is binary: the
comparison takes the field's own, and an index over the field serves it. In `low <= p <= "m"` the
literal stands beside the parameter alone, so it has one. `pietto contract draft` copies each column's
collation. For a PostgreSQL `default` it takes the first name of `pg_catalog` that
has the locale of the database, such as `en_US.utf8`, or `default` itself where
none has it, as on a server that lists no collations of its operating system. Give
every name as the catalog spells it, in the same letter case. `en_US.utf8` and
`en_US` have one order, but PostgreSQL refuses to compare a column of the one with
a column of the other (`42P22`), so each column is declared with its own. A
misdeclared collation can give wrong rows without an error if you run the SQL
yourself or rely on the declaration with `verify="trust"`. `pietto contract check`
compares the declaration with a snapshot. For the collations a query relies on,
`pietto emit-sql --kind check --name QUERY` writes catalog checks. With
`verify="catalog"` (the default) or `verify="data"`, the routes refuse a mismatch
(`PIE-R2007` `source_collation_mismatch`). A column with a collation outside `pg_catalog` is
`source_collation_not_admitted` on `postgres_rows` and `postgres_adbc`, for the
queries that read it.

SQLite project SQL compares `Text` by its bytes. It names `COLLATE BINARY` at
each comparison, key and `count_distinct` argument, or at the column in
[a subquery](spec/sqlite-project-v1.md#indexes-of-an-or-over-texts-and-times),
so a column's declared collation does not matter there. DuckDB SQL writes no
`COLLATE` and compares bytes under the default collation that the
`duckdb_arrow` route's session reads back.

The emitter names what a contract lacks. A source that the statement reads
and the contract does not describe is BLOCKED with `PIE-B1001`
`source_mapping_missing`, an entry that leaves out a shape field with
`contract_fields_mismatch`, whose related locations are the fields that
are not at their place there, beginning with the first one left out or out of
order, and a missing premise with a suggestion that gives the JSON to add, such as
`add {"key":"row_domain_matches","scope":"source","value":true} to the source's "premises"`.

### Emission rules

The next rules cover PostgreSQL and MySQL projects. For the other targets
see [DuckDB admission](spec/duckdb-arrow-route-v1.md#admission) and
[SQLite admission](spec/sqlite-project-v1.md#admission).

Timestamp requires PostgreSQL `timestamp without time zone` or MySQL
`DATETIME` and the fixed civil law, and an `Instant` PostgreSQL `timestamptz`, MySQL
`TIMESTAMP`, or a MySQL `DATETIME` that `row_domain_matches` promises to hold UTC. The contract
states the decimal places of the column's seconds as `fractional_seconds`: 6 for a PostgreSQL
column without a precision, 0 for such a MySQL one. [Below](#mysql-times-of-fewer-places) stands
how MySQL SQL reads such a column. UUID requires PostgreSQL `uuid` or MySQL
`BINARY(16)` and standard big-endian bytes. The compiler infers neither law from a
declared logical type, result metadata, or a compatible-looking backend value.
The same boundary admits the closed Q1 scalar surface and the bounded Q2 numeric
results only when their retained carrier/range facts close. PostgreSQL `substr`
requires statically proved signed-`int32` start and count bounds before its
selected-project argument casts. `date_of` accepts only the exact qualified
Timestamp carrier and emits a derived Date with PostgreSQL `DATE` or MySQL
`DATE`, preserving NULL. A `Date` source field requires PostgreSQL `date` or
MySQL `DATE` and the civil range 1000-01-01 to 9999-12-31 without a time zone,
which `row_domain_matches` declares. A source or derived Date supports
carrying, `==` and `!=`, `count`, `count_distinct`, DISTINCT, GROUP BY and
`year`/`month`/`day`, `quarter`, `weekday`, `day_of_year`, `iso_year`,
`iso_week` and `months_between` ([Expressions](language.md#expressions)), and a source Date field is an equality JOIN key
(INNER, LEFT, RIGHT). Both targets also admit a Date column derived by
`date_of(ts)` in a table or query that the JOIN reads. Use `add_months`
for calendar offsets. Date has no literal of its own: a
[`Text` literal beside a Date or a Timestamp](language.md#date-and-timestamp-literals)
is read as the value it spells. It has no parsing, general arithmetic
operators or time-zone conversion. Two Date values of one carrier also make a
conditional (`a if c else b`), so `max(a, b)` and `min(a, b)` of two Date
values, a `coalesce` and a `nullif`. Timestamp and Date values of one carrier
also compare with `<`, `<=`, `>`, `>=` and an inclusive comparison chain, in
WHERE and in a JOIN ON condition alike, order a result or a window, and are
`min` and `max` arguments, whose result keeps the carrier and admits NULL
(MySQL `MIN` and `MAX` return `DATETIME(6)`, microseconds kept, and `DATE`);
Timestamp, Date and UUID values partition a window by equality, as
GROUP BY compares them. UUID values of one carrier also compare with `<`,
`<=`, `>`, `>=` and an inclusive comparison chain and order a result or a
window, by their 16 bytes compared as unsigned big-endian values (the order of
PostgreSQL `uuid_cmp`, of MySQL `BINARY(16)` comparison and of Python
`uuid.UUID`). A [`Text` literal beside a UUID](language.md#uuid-literals)
is the UUID that it spells. `min`/`max` of a UUID stay refused
(`PIE-S2314`). A Date compares with a Timestamp as the midnight that begins it.
[MySQL project FULL JOINs](language.md#mysql-project-full-join) accept
direct equality keys of type Date, Timestamp and UUID.
A PostgreSQL FULL JOIN matches `Int` fields of any two widths, `Float` fields and
`Duration` fields, and takes no field of another type as its key. It carries every
Timestamp, Date and UUID field of its inputs.
Either target's CROSS JOIN carries every field, as `inner join x on True` does.
A `where any(...)` or `not any(...)` filter
before a JOIN (a SEMI or ANTI JOIN) admits a Timestamp or UUID field that the
statement does not read, which [its SQL leaves out](language.md#columns-that-nothing-reads),
and a Date field, read or not. A statement with such a filter that reads a Timestamp or UUID field of any
input through any of its JOINs is BLOCKED (`PIE-B1003`
`field_meaning_not_admitted`, at the first such filter). A `let` with `capture`
lines reads the fields of the captured input that it names, and no other. The
hint names the way that keeps the rows:

- The filter goes to the `where` after the last JOIN. Where a RIGHT or FULL
  JOIN follows, whose unmatched rows it never tested, it goes with the JOINs
  before it to an earlier query, which this one reads with `from`.
- [A filter that reads a header parameter](#a-filter-that-reads-a-header-parameter)
  becomes a JOIN in a `let` block.

Q1 conditionals retain SQL `CASE` order for parameter occurrences (condition,
true branch, false branch); a bind-safe artifact therefore requires its exact
`fixed_values` and `parameter_uses`, rather than SQL text alone. Q2 accepts
only independently proved numeric realizations: signed-range Int arithmetic and direct `avg(Int)` with an input range and a
target Float carrier, and, on PostgreSQL, the `Int` results its checked
`bigint` operations bound. MySQL uses
[checked arithmetic and guarded sums](language.md#aggregates-and-grouping).
PostgreSQL sums a direct `Int` input exactly. Where a sum can have
[no values to add](language.md#a-sum-over-no-rows), the SQL is
`CAST(COALESCE(SUM(CAST(x AS pg_catalog.int8)), 0) AS pg_catalog.int8)`.
Where the group always has a value, the SQL omits the `COALESCE`.
Both forms give a non-null `Int` with storage `pg_int8` over the whole
signed 64-bit range. An `Int` sign, `+`, `-`, `*` or
`abs` over `bigint` operands whose exact range leaves signed 64 bits but meets
them is emitted unchanged, and its result keeps the part of that range inside
signed 64 bits. Neither ever returns a wrong value: a sum or result outside
signed 64 bits may make the statement fail at run time with SQLSTATE 22003
(`bigint out of range`). Whether and when it fails depends on the execution
plan: a LIMIT may stop before the value is computed, and a group or row that
a later filter drops may still raise it. The generated requirement of each
such aggregate (R13) or operation (R05) carries the evidence
`{"overflow": "target_checked_signed64_narrowing"}`, and the emission
observation lists the token in that requirement's `evidence`. PostgreSQL may
also raise the error while planning, wherever it reduces an operation's
operands to constants, such as `(9223372036854775807 if True else 0) + 1`,
or through a bound slot or parameter value: the statement then fails even
over no rows, or with the operation in a branch no row takes. A range wholly
outside signed 64 bits, such as that of a constant, stays `PIE-B1002`, as
such an operation could only fail. Single-file PostgreSQL `emit-sql` uses the
same checked `sum(Int)` spelling, so a sum of a `bigint` column outside signed
64 bits also fails with 22003 rather than returning an out-of-range `numeric`.
MySQL can check a signed operation such as `id + 1` on a full-range
`BIGINT`. If the computed range falls wholly outside signed 64 bits,
emission is BLOCKED with `PIE-B1002`. MySQL's unguarded
`CAST(DECIMAL AS SIGNED)` would clamp an out-of-range sum, so every `Int`
total carries [its own check](language.md#mysql-project-sumint-forms).
PostgreSQL, MySQL and DuckDB emit `+`, `-`, `*` and signs of `Decimal` and `Int`
values, and `round`, `coalesce`, `nullif`, a conditional, `max(a, b)` and
`min(a, b)` that give a `Decimal`, with the types of
[Decimal results](language.md#decimal-results). The digits come from the declared
types and not from a storage kind, an `int_range` or the target: an `Int` read
counts 19 digits also from a `pg_int2` or `my_int` column, and `amount + 1` over
a `Decimal(12, 2)` is a `Decimal(13, 2)` on every target. Operands may be computed
themselves. SQLite does this arithmetic on
[64-bit units](spec/sqlite-project-v1.md#decimal-values). Each value is converted to its type, and where it may need more
digits than its type has, the statement fails instead (SQLSTATE 22003): the
requirement's evidence is then `{"overflow": "target_checked_decimal_overflow"}`.

An operation is BLOCKED with `PIE-B1002` `decimal_scale_limit_exceeded` where its
exact result has more decimal places than 38 or its widest operand, on MySQL
more than 30 and on SQLite more than 18, and with `PIE-B1004`
`decimal_digits_limit_exceeded` for a MySQL
`+`, `-` or `*` whose digits fill more than nine groups of nine. MySQL counts the
digits before the decimal point and the decimal places of each operand in their
own groups, so round an operand to fewer places first. A MySQL equality of two
exact numbers that MySQL cannot keep apart has the second detail too: where the
type that holds both needs more than 65 digits and the side with the most decimal
places already has 65.

PostgreSQL and MySQL admit an Int or a Decimal parameter wherever they admit a
field of its type in this arithmetic and in comparisons, but for the
[places where a parameter cannot stand](language.md#where-a-parameter-cannot-stand).
A `None` operand of Decimal arithmetic is refused with `PIE-B1003`
`decimal_operand_not_admitted`.
[Decimal division](language.md#decimal-division), the remainder and `avg` of a
`Decimal` are exact on every target.
These rules apply independently of the surrounding SELECT items.

`sum` of a `Decimal(p, s)` value is a non-null `Decimal(P, s)` on PostgreSQL, MySQL
and DuckDB, where `P` is `p + 19`, but at most 38 or `p` where that is larger.
The sum is exact, or the statement fails with SQLSTATE 22003 (`PIE-R3003`
`decimal_overflow` on a declared route). PostgreSQL usually casts the sum to
`pg_catalog.numeric(P, s)`, with `COALESCE(SUM(x), 0)` when the sum can be empty.
For a [`numeric` without digits](#numeric-without-digits), it checks the total first
and a mismatch gives SQLSTATE 22P02. MySQL casts the sum too, and where
`p + 19` passes `P` it tests the total first, because MySQL's `CAST` clamps.
Where the total may need more digits than `P`, for a `p` of 20 or more, the
requirement's evidence is `{"overflow": "target_checked_decimal_overflow"}`;
a smaller `p` needs none, as no input has 10^19 rows. MySQL sums values of at
most 46 digits; a wider one is `PIE-B1004` `decimal_sum_limit_exceeded`. None of
the three needs a key or a query shape for it: the value is a field or computed,
over a whole relation, groups, JOIN rows whose fan-out is proved, earlier
queries and windows. SQLite gives the total the same type and
[adds it in two parts](spec/sqlite-project-v1.md#decimal-values).

The `avg` of a `Decimal` takes each value that its `sum` takes. It is
[the exact sum over the count](language.md#decimal-averages), and MySQL refuses
it too for values of more than 46 digits, or of more than 43 before the point.

The earlier qualified scalar-expression rules postdate the published `0.1.2` (GitHub
pre-release `v0.1.2` and PyPI `0.1.2`) and are not part of those
distributions; the published `0.1.3`, `0.1.4`, `0.1.5`, `0.1.6`, `0.1.7`,
`0.1.8` and `0.1.9` include them. The Date source, temporal and UUID ordering, checked `bigint`
and PostgreSQL `sum(Int)` rules are new in `0.1.7`, are listed in its
[release notes](release-notes-archive.md#nested-results-and-project-emission-public-alpha-release-notes--017) and are included in the published `0.1.7`,
`0.1.8`, `0.1.9` and `0.1.10`. The Phase76 openings are new in `0.1.11`,
not additions to the `0.1.10` distribution.
Git publication and natural exact-head CI remain the lifecycle authority.

Since `0.1.11`, aggregate composition uses these same qualified
carriers for scalar calls and arithmetic over direct aggregate results,
group keys and literals. For `qty: Int | None`, a PostgreSQL project can
select `most = coalesce(max(qty), 0)` without a second query. Every aggregate
still needs its own argument, carrier and JOIN fan-out proof; a Decimal
operation keeps its established carrier and operation-specific proof.
Grouped outputs without aggregate leaves are admitted only beside a real
SELECT aggregate and only over group keys and literals. `having` takes aggregates
and calculations [of its own](language.md#conditions-on-groups); ORDER BY takes only
the names of selected outputs.

MySQL project emission admits an authored outer composition when it admits each of its aggregates and scalars alone. SQLite projects have
[their own rules](spec/sqlite-project-v1.md#outputs-computed-over-aggregates).
The existing two-query route remains available within its target's existing
rules. Nested aggregates are not admitted. A
parameter may stand in a composition, but an emission observation
containing parameter reads remains `OUTSIDE_SCHEMA` for portable export.
When one authored literal has a specialized use across SELECT and HAVING,
all reads derived from that identity preserve its value. Equal literal text
at a different source occurrence does not share that restriction; this is
not a blanket refusal of bind-safe slots.

These proofs belong to project SQL emission, not to `check --project`: the
check accepts, for example, `sum` over a `Decimal` field of 50 digits on MySQL,
and `emit-sql --project` then
reports the table or query BLOCKED with `PIE-B1004`. Single-file
`emit-sql` keeps its own target-native aggregate rules.

PostgreSQL project SQL emits a `Float` `+`, `-` or `*` that reads a value of a
row, such as `price * 2.0`, `price + cost` or
`cost - price * price`, and a sign on a `Float` value, such as `-price`, as
`(a * CAST('2.0' AS pg_catalog.float8))`, `(a + b)` and `(-a)`, uncast. The
result is a `Float` (`pg_float8`, `finite_float`) whose value is Python's
binary64 result, the sign of a zero included: `-price` of `0.0` is `-0.0`
and `0.0 * -2.0` is `-0.0`, and projection keeps those bits. PostgreSQL's
float8 operators refuse a result outside binary64 with SQLSTATE 22003
(`value out of range: overflow`), and a product of two non-zero values that
rounds to zero with SQLSTATE 22003 (`value out of range: underflow`), where
Python would give `0.0`: the statement fails and never returns an infinity
or a wrong value, and, as for checked `bigint`, it may fail while
PostgreSQL plans it where it reduces the operands to constants. The R05
requirement of each such `+`, `-` or `*` carries the evidence
`{"overflow": "target_checked_binary64_overflow"}`, a `*` also
`{"underflow": "target_checked_binary64_underflow"}`, and the emission
observation lists them; a sign carries none, as it never fails. Arithmetic of
two `Float` literals, such as `Float(1.5) * Float(2.0)`, is folded and checked
when the SQL is emitted: a
result outside binary64, or a product of two non-zero literals that rounds to
zero, is `PIE-B1002` `float_result_out_of_range`, and a typed `None` operand keeps
`PIE-B1003` `float_operand_not_admitted`. The same arithmetic is
admitted inside an aggregate argument (`sum(price * 2.0)`) and a `let`, so a
computed `Float` `let` may be a GROUP BY key.

Project SQL on both targets also takes a `Float` as a window `partition by` or
`order by` key, and takes a window `percent_rank` or `cume_dist` result read
from another relation as a `group by` key, a `select distinct:` column and a
window key ([MySQL's `Float` keys](language.md#mysql-float-keys) are written
`x + 0e0`). PostgreSQL project SQL also takes a `Float` as a `string_agg` order
key and in a FULL JOIN equality
(alone or in its AND tree beside `Int` equalities), and takes such a window
result as a relation `order by` key. Each compares by Float equality
(`-0.0 == 0.0`) and orders by real value, as the
[Float values](language.md#float-values) contract states: `-0.0` and `0.0`
are one partition and peers of a window order, a FULL JOIN matches them, and
a merged row shows [`0.0`](language.md#one-zero). PostgreSQL's float8 `=` and btree
order compare them equal and its float8 hash hashes both as one value, so
this holds whatever plan PostgreSQL picks. A `percent_rank` or `cume_dist`
result is a finite value in [0, 1] and never `-0.0`, so another relation
that reads it computes with it as with a `Float` field: `+`, `-`, `*`, `/`,
`%` and a sign, with the same evidence. An offset `RANGE` frame
still needs an `Int` order key, and every aggregate of a distribution result itself
stays BLOCKED, over groups and over a window.

Project SQL emits `sum` and `avg` of a finite `Float` (`pg_float8`,
`my_double`) as [Float totals](language.md#float-totals). Both return a
`Float` of the same storage and domain. When no values contribute, `sum`
gives `0.0` and `avg` gives `None`. Both carry the R13 evidence
`{"overflow": "target_checked_binary64_overflow"}`, to which PostgreSQL's `avg`
adds `{"underflow": "target_checked_binary64_underflow"}`: a total outside
binary64 fails the statement (SQLSTATE 22003, error 1690 on MySQL).
PostgreSQL project SQL emits `count` and
`count_distinct` of a `Text`, `Bool`, `Float` or `Decimal` argument and `min`
and `max` of a `Float` or `Decimal` argument as `COUNT(x)`,
`COUNT(DISTINCT x)`, `MIN(x)` and `MAX(x)`, of a `Float` `MIN(x) + 0e0` and
`MAX(x) + 0e0`, when the argument's carrier satisfies the GROUP BY key law (so
`-0.0` and `0.0` are one distinct value, and an extreme that is zero is
[`0.0`](language.md#one-zero)); `min` and `max` keep the
argument's carrier and become nullable. An aggregate whose argument is a row
expression (`sum(qty * 2)`, `count(lower(label))`) is lowered by the same rules
as a `let` in the ordinary case. For example, `sum(qty * 2)` has the same
admission as `let t = qty * 2` with `sum(t)`. An argument that reads a `let`
name inside it, such as `sum(t + 1)`, reads that `let`'s column of the row
stage, as `sum(t)` does (PL.48 (1)). A MySQL `count` of a `Float` operation
computes it on [every row that it counts](language.md#mysql-float-arithmetic-cell).
Over JOIN rows both PostgreSQL and MySQL emit an
aggregate argument that holds a scalar call such as `lower`, `trim` or `len`
(`count(lower(r.label))`), written there or read from a joined `let`. MySQL
emits the same `count`, `count_distinct`, `min` and `max` forms, with a
non-null `my_bigint` count and the argument's own nullable carrier for an
extreme, and row expression arguments such as `count(lower(label))`
and `sum(qty * 2)`. MySQL supports `count_distinct` on a
[single finite DOUBLE](language.md#float-values).

PostgreSQL project SQL emits `stddev`, `variance`, `pvariance` and `pstdev` of
one direct `Int` field, whose carrier is `int2`, `int4` or `int8`, as
`SQRT(CAST(VAR_SAMP(x) AS pg_catalog.float8))`,
`CAST(VAR_SAMP(x) AS pg_catalog.float8)`, `CAST(VAR_POP(x) AS
pg_catalog.float8)` and `SQRT(CAST(VAR_POP(x) AS pg_catalog.float8))`,
VERIFIED with no `int_range` requirement: the variance of any signed 64-bit
input is below 2^128, so the cast is finite. The result is a nullable `Float`
(`pg_float8`, `finite_float`). Of a direct `Float` field they use the same
forms; their R13 requirement carries the evidence
`{"overflow": "target_checked_binary64_overflow"}`: PostgreSQL refuses an
overflowing accumulation with SQLSTATE 22003, so a returned variance or
deviation is finite, and the statement may fail where the sum of squares
overflows (about |x| > 1e154) even when the result itself is finite. MySQL
project SQL keeps all four BLOCKED for an `Int` argument with `PIE-B1003`
(`stddev_int_not_admitted`, `variance_int_not_admitted`,
`pvariance_int_not_admitted`, `pstdev_int_not_admitted`).
MySQL project SQL emits all four on a direct finite DOUBLE field,
nullable or required. This includes filtered and grouped queries with
multiple statistics. The functions `STDDEV_SAMP`, `VAR_SAMP`, `VAR_POP` and
`STDDEV_POP` take uncast arguments. Each result is a nullable `Float`
(`my_double`, `finite_float`). The same R13 evidence
`{"overflow": "target_checked_binary64_overflow"}` applies. MySQL fails
an overflowing sum of squares with SQLSTATE 22003 (error 1690).
As a key of GROUP BY, a DISTINCT of several columns or a window, or as a column
of a UNION DISTINCT, INTERSECT or EXCEPT, such a result is BLOCKED on MySQL with
`PIE-B1003` `variance_key_not_admitted`
([MySQL's `Float` keys](language.md#mysql-float-keys)).
On both targets the argument can be `Float(x)` too, which is the way for a
`Decimal`, and for an `Int` on MySQL.
A composition over one, such as `coalesce(stddev(x), 0.0)`, is emitted where
the target admits the function itself.

PostgreSQL project SQL emits `median` and `quantile` of a direct `Int` field,
whose carrier is `int2`, `int4` or `int8`, as
`PERCENTILE_CONT(0.5) WITHIN GROUP (ORDER BY CAST(x AS pg_catalog.float8))`,
the fraction of a `quantile` an anchored Float literal such as
`CAST('0.9' AS pg_catalog.float8)` in place of `0.5` (a literal under either
literal policy, as an aggregate argument is). It is VERIFIED with no
`int_range` requirement and no R13 evidence: the float8 image of any signed
64-bit value is finite, and so is an interpolation between two of them. Its
result is a nullable `Float` (`pg_float8`, `finite_float`). Of a `Decimal` or a
`Float` it reads two elements of the sorted array of a group's values, as
PostgreSQL has no exact percentile and interpolates between two finite values
more than the largest float8 apart to an infinity without an error. That of a
`Float` ends in [`+ 0e0`](language.md#one-zero), and its R13 requirement carries the
evidence `{"underflow": "target_checked_binary64_underflow"}`: a product of a value
that is not zero and its part fails the statement where it rounds to zero. The result of
a `Decimal(p, s)` is a nullable `Decimal(p + k, s + k)`, k the decimal places
of the fraction and 1 for a `median`, and nothing is rounded. MySQL project SQL
emits both of an `Int`, a `Float` and a `Decimal` over a derived table that
ranks each value in its group. A fraction with
more decimal places than the target holds of the result is BLOCKED with `PIE-B1002`
(`decimal_scale_limit_exceeded`) or `PIE-B1004`
(`decimal_digits_limit_exceeded`) at the fraction. Live and loaded
templates carry them unchanged (the compiled description holds a
`quantile` fraction as its second, literal argument).
See [Aggregates](language.md#aggregates-and-grouping).

PostgreSQL project SQL emits the conditional count of a group,
`sum(1 for o in group if TEST)`, as `COUNT(CASE WHEN TEST THEN 1 END)` and
the conditional sum, `sum(o.f for o in group if TEST)` of one direct `Int`
field, as `COALESCE(CAST(SUM(CASE WHEN TEST THEN CAST(f AS pg_catalog.int8)
END) AS pg_catalog.int8), 0)`, TEST written as the same row expression in a
WHERE would be and reading at least one field (a test that reads none,
such as `if True`, is BLOCKED with `PIE-B1003`
`conditional_test_field_missing`, suggestion ``Test a field of the member,
such as `if o.paid`: a test that reads no field is the same for every
row.``). Both results are a non-null `Int` (`pg_int8`): the count's domain
is the count premise `0` to `9223372036854775807`, the sum's the signed
64-bit range, bounded by its checked CAST, whose R13 requirement carries the
evidence `{"overflow": "target_checked_signed64_narrowing"}` (a sum outside
signed 64 bits fails with SQLSTATE 22003). MySQL project SQL emits the same
conditional count when the predicate reads a field and has a proven
`Bool` representation. Its conditional
sum is a non-null `my_signed_int`, the
[checked total](language.md#mysql-project-sumint-forms) under
`COALESCE(..., 0)`, with the same R13 evidence. Live and loaded
templates carry them unchanged: the compiled `aggregate_value` function is
`filtered_count` with the test as its one argument, or `filtered_sum` with
the field read, then the test.

PostgreSQL project SQL emits the test of a group, `any(TEST for o in group)`
and `all(TEST for o in group)`, as `(COUNT(CASE WHEN TEST THEN 1 END) > 0)`
and `(COUNT(CASE WHEN TEST THEN NULL ELSE 1 END) = 0)`, TEST as the
conditional count's (a test that reads no field, such as `any(True for o in
group)`, is BLOCKED on both targets with `PIE-B1003`
`group_test_field_missing`, suggestion ``Test a field of the member, such
as `any(o.paid for o in group)`: a test that reads no field is the same for
every row.``). The result is a non-null `Bool` (`pg_bool`, domain `bool01`)
with no R13 evidence. MySQL projects use the same forms with a non-null
computed Boolean result. NULL fails the test for `all`. On an empty group,
`any` returns False and `all` returns True.
Live and loaded templates carry it unchanged: the compiled
`aggregate_value` function is `group_any` or `group_all` with the test as its
one argument.

MySQL projects emit `COUNT(DISTINCT a, b, ...)` for a tuple of direct signed
`Int` and `Bool` fields and text fields of `VARCHAR` and `CHAR` columns. The SQL compares a text as
`utf8mb4_0900_bin`, whatever the column's collation is. A tuple containing a NULL is skipped. Windows support `count()`
with a partition or order key and `count` over `Int`, `Float`, `Decimal`,
`Text`, `Bool`, `Date`, `Timestamp`, `Instant`, `Duration` and `UUID` fields. Window `min`
and `max` support `Int`, `Float`, `Decimal`, `Date`, `Timestamp`, `Instant` and
`Duration` fields. A narrow
integer extremum is cast to `SIGNED`. [Windows](language.md#windows) states
their results.

PostgreSQL projects also emit signed-`Int` `/` and `%`, same-type `Float`
`/` and exact binary64 `%`, and a `Text` literal or header parameter as the default of `lag` or
`lead`, when their physical realization and required evidence close. A zero
divisor raises the PostgreSQL error 22012; Float arithmetic can also fail
with checked 22003. MySQL projects emit `Float` `/` of two finite `my_double`
values under a guard that raises error 1690 where PostgreSQL fails
([Float division](language.md#float-division)). MySQL projects accept such a `Text` default for
`lag` and `lead` over a `VARCHAR` or `CHAR` column.
The result width is the greater of the input's VARCHAR length and the
literal's UTF-8 byte length. Both must be at most 512. The logical value
bound uses the character count of the literal. Wider results can appear
as BLOB through a derived table and stay blocked with PIE-B1003. A header
parameter as the default gives the width when it is bound, up to 16383
characters: a longer value fails with `PIE-R1004` `slot_value_out_of_range`
before a connection. Beside a computed value that can itself pass 16383 characters it is
refused as a literal is.

MySQL projects also emit signed-`Int` `/` (as `DIV`) and `%`, whose zero
divisor raises error 1690 under a guard unless the dividend is NULL
([Int division](language.md#int-division)), and `Float %` over two `DOUBLE`
fields in the `0.1.12` (Phase77 S15) cell that the [language page](language.md)
states, where a zero divisor returns NULL.
A `Text` default that a field gives remains refused.

`check --project` also accepts the following forms, which
`emit-sql --project` reports BLOCKED on both dialects whatever the contract
declares:

- a `Text` default of `lag` or `lead` that a field gives;
- `Int` arithmetic whose range lies wholly outside signed 64 bits, such as
  `9223372036854775807 + 1`, with `PIE-B1002`.
  The range uses the storage type, not the declared `int_range`. On
  PostgreSQL an operation on `pg_int2`/`pg_int4` operands whose result may
  leave that type is computed in `bigint` (`CAST(x AS pg_catalog.int8)` on its
  first operand), so `id + id`, `id * id`, `-id` and `abs(id)` over `pg_int4`
  are admitted, as they are over `my_int`, and `qty + 1` over `pg_int8` or
  `my_bigint` is admitted with the checked `bigint` rules above.

Projects search with the [native regular expressions](language.md#expressions)
of PostgreSQL, MySQL and DuckDB. PostgreSQL and MySQL require two
`Text` operands with compatible text domains. SQLite blocks `matches`
with PIE-B1003 `expression_not_admitted`.

Projects keep these numeric restrictions on all targets.

- `round(value, digits)` of a `Float`, such as `round(level, 2)` or
  `round(avg(level), 2)`, fails `check` with `PIE-S2104` (`Invalid arguments
  for function round: ...`), in a single file too.
- SQLite computes a `Decimal` field, and what `+`, `-` and `*` make of it, on
  64-bit integers: a field has at most 18 digits, a computed value at most 18
  decimal places, and a value past 64 bits fails the statement
  ([Decimal values](spec/sqlite-project-v1.md#decimal-values)). A quotient and an
  average stand in
  [two integers](spec/sqlite-project-v1.md#decimal-quotients-and-averages).

In a single file PostgreSQL emits `matches(...)` as `~` and MySQL as
`REGEXP_LIKE`. Both emit the same exact division and `avg` of `Decimal(p, s)`
fields as a project, and `/` and `AVG` over a
[bare `Decimal`](language.md#bare-decimal-division).
SQLite refuses `matches(...)`, `%` of a `Float` and a `Decimal`
field with `PIE-B1000`. DuckDB has no single file.

On MySQL `emit-sql --project` also reports BLOCKED the `Float` forms that
PostgreSQL emits (above): a `*` or `/` with an [operand that its guard cannot read again](language.md#mysql-float-arithmetic-cell), and a relation `order by` over a window
`percent_rank` or `cume_dist` result. MySQL has no project `string_agg`.
A [project FULL JOIN](language.md#mysql-project-full-join) needs comparable
direct keys. Every comparison, `in` and `not in` of `Float` values emits on both
dialects; MySQL compares the sums of its operands with zero where
it may look one of them up in a temporary table, and the column otherwise
([Float values](language.md#mysql-float-equality)).
On MySQL 8.4.12 and 8.4.13, UNION DISTINCT kept
`-0.0` and `0.0` apart beside a `VARCHAR(1000)` key, and INTERSECT and
EXCEPT compared them as different values. So a Float
[key](language.md#mysql-float-keys) and a Float
[set](language.md#mysql-float-sets) are grouped by `x + 0e0`, one key
for both zeros. A relation
`order by` over a `Float` is emitted on both dialects: MySQL's sort key writes
`-0.0` and `0.0` alike, so they tie, as the Float order law says.

Admitting these forms needs reviewed SQL and a real-database differential on
PostgreSQL and MySQL, which the PostgreSQL/MySQL parity batch plans (see the
[roadmap](roadmap.md#project-mode-follow-up)).

Supported modern relationship and Boolean ANY expressions use these same
project-emission premises. ANY binders are local to their parentheses and do not
become output row inputs. Tail WHERE ANY remains a scalar value; only ordered
AND-composed filters before a later JOIN filter the rows at that JOIN prefix,
as the retired `semi join` and `anti join` did. This does not
broaden source representations, Bool aggregate emission or another project
schema's capabilities. See [Boolean existence](language.md#boolean-existence-with-any)
for the source and scope rules.

<a id="mysql-times-of-fewer-places"></a>MySQL rounds the other side of a comparison to the type of a
column to look it up in an index, and then drops the test of an equality: with a key on `at DATETIME`,
`at = TIMESTAMP'2024-01-01 00:00:00.500000'` gives the row of `00:00:01`. PostgreSQL does not, so its
SQL is the same for every number of places. The MySQL SQL of a project computes with a `TIMESTAMP`
column, and with a `DATETIME` of fewer than 6 places, as with a `DATETIME(6)`, and so are its results.
The tables of the program hand such a `DATETIME` on as it is, so that an index serves an `order by`, a
`group by`, a `distinct`, a `count_distinct`, a `min` or a `max` of it, and these tests in a `where`, an
`on`, a `having` or an `any`:

| Test | SQL |
|---|---|
| `at >= x`, `at < x`, `at in (x, y)` | the column as it is: MySQL rounds the bounds for the index and tests the rows again |
| `at == x`, x a constant or a parameter | `at IN (x, NULL)`; `at = x` where x is written and the column can hold it |
| `x <= at <= y` | `at >= x AND at <= y`; `at BETWEEN x AND y` where the column can hold both |
| `at == ts`, two columns | `at = ts AND CAST(at AS DATETIME(6)) = ts`; `at = ts` where both keep the same places |
| `at is None`, `at is not None` | the column as it is: nothing is rounded |
| `at != x`; `at == x` in a `not`, in a conditional or as a value | the column as it is where it can hold x, a written time or a column of no more places; else under the cast, and no index serves it |
| `same_value(at, x)`, `at in r` over the column of a relation `r` | under the cast; no index serves it |

Under one of these tests with a constant that the column cannot hold, a `min` or `max` of the column
without `group by` reads the rows, since MySQL would take the row of the rounded constant. A
`TIMESTAMP` column stands as it is only in `is None` and `is not None` and beside times that the query
writes and it can hold, such as `seen >= "2024-01-01 00:00:00"`; every other use of it reads all rows.

<a id="mysql-integers"></a>An `Int` field reads every integer type of MySQL and `YEAR`, and computes as over
a PostgreSQL `bigint`. MySQL itself does not: over an unsigned `qty`, `qty - 6` fails where the result is
below 0 (error 1690), `BIGINT UNSIGNED` beside `BIGINT` makes a set of `DECIMAL(20, 0)`, and
beside a `YEAR` the number 24 is the year 2024. So a value of a `TINYINT`, a `MEDIUMINT`, an unsigned or
`ZEROFILL` integer or a `YEAR` is `CAST(qty AS SIGNED)` where the query computes with it, in a set operation
and in a later query too. The column stands as it is where MySQL compares the same values, so that an
index serves it:

| Use | SQL |
|---|---|
| an output, a key of `group by`, `distinct`, `order by` or a window, `count(x)`, `x is None` | the column |
| `==`, `!=`, `<`, `<=`, `>`, `>=`, `in` or a range beside other `Int` values, in a `where`, an `on`, a `having` or an `any`; `x in relation` | the column; a `YEAR` only beside another `YEAR` and beside numbers from 1901 to 2155 that the SQL holds, not a bound one; a `BIGINT UNSIGNED` not in an `in` of several options with a column among them, which MySQL compares by their bits |
| `min(x)`, `max(x)` | the cast around it: `CAST(MAX(qty) AS SIGNED)` |
| anything else, such as `x - 6`, `x > 1.5` or the order key of a `range` frame | under the cast |

A value of a `BIGINT UNSIGNED` column is `-(-id)`, which is a `BIGINT` as well, and fails for a value above
9223372036854775807, where `CAST` would give a negative number: `execute()` reports `int_overflow` where a
statement computes with such a value, and `result_value_out_of_range` where it returns the column. A statement
that uses such values only in the ways of the first two rows takes them as they are. Those of the other
two compute with them: `having max(id) > 5` and `id > 1.5` too, and so do `same_value`, a `count_distinct` of several
values and a set operation. A value that a `where` removes fails no statement, but
[in the cases listed there](language.md#filtered-values).

The contract tells the compiler the type of a column, so a single file does not know it. There
`qty - 6` over an unsigned column ends with MySQL's error 1690 below 0, never with a wrong number, but
`made == 24` finds the year 2024, and `made >= 1` leaves out 1999, as 1 is the year 2001 there. Read such
tables in a project, or write `made + 0 == 24` and `made + 0 >= 1`.

<a id="numeric-without-digits"></a>A PostgreSQL column can be a `numeric` without precision and scale, or
one whose digits no `Decimal` has, such as `numeric(100, 2)` or `numeric(5, -2)`. Declare the field with the
digits that its values have, such as `amount: Decimal(20, 4)`; the contract then states
`{"kind": "pg_numeric", "precision": null, "scale": null}`. The digits are a promise that the SQL checks,
and the check never rounds a value to fit. A value that a query shows or computes with has at most 4 decimal places and 16
digits before the point, or the statement fails with `PIE-R3003` `decimal_overflow`, and
`failure.relation` and `failure.field` name the column. A NaN and an infinity fail so too. A test, a key and a count
read the stored value and check nothing, so an index serves them:

| Use | SQL |
|---|---|
| `==`, `!=`, `<`, `<=`, `>`, `>=`, `in` or a range beside `Int` and `Decimal` values, in a `where`, an `on`, a `having` or an `any`; `x in relation`; `x is None` | the column; a NaN is above every number, as PostgreSQL has it |
| a key of `group by`, `order by` or a window, `count(x)`, `count_distinct(x)` | the column |
| `sum(x)`, `avg(x)`, `min(x)`, `max(x)` in groups | the check around the total or the least or greatest value. The sum of 1.00005 and 1.99995 passes as 3.0000. An average also has to fit its result type |
| an output, a set operation, an operand of arithmetic, `round`, `coalesce`, a conditional, `same_value` or a comparison with a `Float`, the argument of a window and of any other aggregate | the check around the column |

An operation checks its operand and not only its result: 1.00005 * 2 has four places, but the value is not one
that the field has. In a condition the check follows the rules for
[filtered values](language.md#filtered-values-on-postgresql). PostgreSQL can check an output
before a `limit` leaves the row out. `save_recoverable` refuses a query that returns such a column
(`refinement_sql_not_admitted`); `save` takes it.

### Queries for what a project refuses

The hint of a blocker names the way past a refused JOIN or form. This section
writes these ways out. Each keeps the rows of the query as it was written, with
their duplicates, and emits on PostgreSQL and on MySQL unless it says
otherwise. In a query with header parameters the helper queries are `let`
blocks, since no table or other query reads its parameters, and
[what no `let` block holds](#what-no-let-block-holds) goes before them.

#### What no `let` block holds

No `let` block holds `any(...)`, an asof JOIN, an Unnest or a `let` with
`capture` lines, and a query with `any(...)` or an asof JOIN has no `let` block.
An earlier query takes these, with the JOINs before them, and selects what they
give, such as `found = exists seen`. The query with the header parameters, or a
`let` block of it, reads that query. What reads a parameter, or a column of a
JOIN or a block that reads one, becomes a JOIN in a block, as `best` here:

```pietto PIE-S2345 PIE-S2351 PIE-S2349 PIE-S2346 PIE-S2345 PIE-S2346 PIE-S2345
shape Order:
    id: Int
    customer_id: Int | None
    placed: Timestamp
    order_key = unique(id)

shape Customer:
    id: Int
    level: Int | None
    customer_key = unique(id)

shape Visit:
    customer_id: Int
    score: Int

source orders: Order = postgres.table("shop.orders")

source customers: Customer = postgres.table("shop.customers")

source visits: Visit = postgres.table("shop.visits")

table seen_orders:
    let seen:
        capture orders
        from visits
        where customer_id == orders.customer_id
        select score
    from orders
    select id, customer_id, placed, found = exists seen

# The rows of `from orders` with `full join c on orders.customer_id == c.id and
# c.level > low` and `where exists seen or c.level > 3`.
query seen_by_level(low: Int):
    let keyed:
        from customers
        select id, level, k = id if level > low else None
    from seen_orders
    let c = keyed
    full join c on seen_orders.customer_id == c.k
    where seen_orders.found or c.level > 3
    select placed = seen_orders.placed, level = c.level

# The rows of `from orders` with `left join b on True`, where `b` is `best`, and
# `where coalesce(b.score, 0) > 3`:
#     let best:
#         capture orders
#         from visits
#         where customer_id == orders.customer_id and score < high
#         select score
#         order by score desc
#         limit 1
query best_visits(high: Int):
    let ranked:
        from orders
        let v = visits
        left join v on v.customer_id == orders.customer_id and v.score < high
        select placed = orders.placed, score = v.score
        qualify row_number() window(partition by orders.id order by v.score desc) == 1
    from ranked
    where coalesce(score, 0) > 3
    select placed
```

- On MySQL, each side of a FULL JOIN better selects a column that is never `None`,
  such as `id` here: without one MySQL stores all its rows first.
- An INNER or LEFT JOIN on a parameter that stands before them can follow them.
  After a RIGHT or FULL JOIN on one they become JOINs too.
- A `let` with `capture` lines has only `from`, `where`, `select`, `order by`
  and `limit`. The JOIN that reads it becomes the same JOIN of the input of its
  `from` with its `where` in the `on`, as `v` here, and `scalar best.score`
  becomes a LEFT JOIN.
- `limit n` becomes a `qualify` with `<= n`. Its `partition by` has the unique
  keys of the rows before the JOIN, and rows without one are numbered first, as
  below. Where the `on` of the JOIN that reads such a `let` has a test, the block
  has an INNER JOIN and selects those keys, and a JOIN on them and on the test
  reads the block.
- `exists seen` and `x in seen` in a `where` become
  [the JOIN of a filter](#a-filter-that-reads-a-header-parameter), as `any(...)`
  does. For `in` its `on` has `v.score == x` too, and for `not in`
  `(v.score == x or v.score is None or x is None)`. In another place the LEFT
  JOIN keeps one row for each key, and `v.customer_id is not None` is the value,
  which is `False` where `in` gives `None`.
- An asof JOIN becomes a JOIN on its tests, with
  `qualify row_number() window(partition by orders.id order by p.since desc) == 1`.
- An Unnest whose `on` reads a parameter becomes a CROSS JOIN in an earlier
  query. A JOIN on the unique key of the parent and on that test reads its rows.
- No `let` block holds a nested field either. It stays in the query that reads
  the block, as does a `let` that `collect` reads, and a LEFT JOIN on its unique
  key brings the input of either back there.

#### A FULL JOIN as a union all

A FULL JOIN gives the rows of the LEFT JOIN on its condition and the rows of the
joined side that have no match. These queries pair the unique keys of the two
sides and then join each side back.

```pietto
shape Order:
    id: Int
    customer_id: Int | None
    placed: Timestamp
    order_key = unique(id)

shape Customer:
    id: Int
    joined: Timestamp
    customer_key = unique(id)

source orders: Order = postgres.table("shop.orders")

source customers: Customer = postgres.table("shop.customers")

table matched:
    from orders
    let c = customers
    left join c on orders.customer_id == c.id and orders.placed >= c.joined
    select order_id = orders.id, customer_id = c.id

table unmatched:
    from customers
    let o = orders
    left join o on o.customer_id == customers.id and o.placed >= customers.joined
    where o.id is None
    select order_id = o.id, customer_id = customers.id

table pairs:
    union all matched, unmatched

# The rows of `from orders` with `full join c on orders.customer_id == c.id
# and orders.placed >= c.joined`.
query orders_and_customers:
    from pairs
    let o = orders
    let c = customers
    left join o on pairs.order_id == o.id
    left join c on pairs.customer_id == c.id
    select placed = o.placed, joined = c.joined
```

- To avoid joining the sides back, select the columns themselves in `matched`
  and `unmatched`. A `union all` takes `Date` and `UUID` columns too.
- `where o.id is None` needs a column that is never `None` in a match. A side
  without one takes a constant, such as `one = 1`, from an earlier query.
- A side that is joined back needs a unique key. If it has none, an earlier
  query numbers its rows with `row_number()` ordered by all its columns.
- An aggregate over the columns of one side can stand in the last query itself, where
  that side has a unique key: `count(o.id)` counts each order once. One that Pietto
  refuses there reads the joined rows from one more query, as both parts of a
  second FULL JOIN do. That query selects the two keys and a constant, and no row
  needs a number.
- Where the condition pairs a row with several others, a `sum` or `count(x)` of its
  fields in that query is refused, as over any JOIN: count the side by `count_distinct`
  of its key, or [group by the key first](language.md#through-a-table).
- A scalar call, list, chain, conditional or cast in the condition stands in the
  `on` of both LEFT JOINs.
- A test over one side needs no `union all`: with `k = id if region == 3 else
  None` in a query over that side, `full join` matches `k`.
- No PostgreSQL or MySQL query of a project compares two types, other than a
  Decimal with an Int or a Float, a Date with a Timestamp, or either of the
  last two with a Text literal that writes its value in full. A header
  parameter of the field's type can stand for a literal in `k`.
  Otherwise emit from a single file. It takes a FULL JOIN on Int fields of its two
  sides, such as `k`, and no `union all`. For a test over both sides, a query
  pairs their unique keys first, as `pairs` does here:

```pietto
shape Order:
    id: Int
    amount: Decimal(10, 2)
    order_key = unique(id)

shape Customer:
    id: Int
    credit: Decimal(12, 4)
    customer_key = unique(id)

source orders: Order = postgres.table("shop.orders")

source customers: Customer = postgres.table("shop.customers")

table pairs:
    from orders
    let c = customers
    inner join c on orders.amount > c.credit
    select order_id = orders.id, customer_id = c.id

# In a single file, the rows of `from orders` with
# `full join c on orders.amount > c.credit`.
query orders_over_credit:
    from orders
    let p = pairs
    let c = customers
    left join p on p.order_id == orders.id
    full join c on p.customer_id == c.id
    select amount = orders.amount, credit = c.credit
```

#### A filter that reads a header parameter

After the last JOIN `any(...)` reads a header parameter like any other value. It
cannot stand there where a RIGHT or FULL JOIN follows the filter, no earlier query
has the parameter, and a query with a `let` block takes no `any(...)`. There the
filter becomes a JOIN in a `let` block, and so does a filter that reads a column of
a JOIN on a parameter. These two show the form before a LEFT JOIN:

```pietto PIE-S2346 PIE-S2345 PIE-S2346 PIE-S2345
shape Order:
    id: Int
    customer_id: Int | None
    placed: Timestamp
    order_key = unique(id)

shape Customer:
    id: Int
    joined: Timestamp
    customer_key = unique(id)

shape Visit:
    customer_id: Int
    score: Int

source orders: Order = postgres.table("shop.orders")

source customers: Customer = postgres.table("shop.customers")

source visits: Visit = postgres.table("shop.visits")

# The rows of `from orders` with
# `where any(v.customer_id == orders.customer_id and v.score > low for v in visits)`
# before `left join c on orders.customer_id == c.id`.
query visited_orders(low: Int):
    let kept:
        from orders
        let v = visits
        inner join v on v.customer_id == orders.customer_id and v.score > low
        select distinct id = orders.id, customer_id = orders.customer_id, placed = orders.placed
    from kept
    let c = customers
    left join c on kept.customer_id == c.id
    select placed = kept.placed, joined = c.joined

# The same with `not any(...)`.
query unvisited_orders(low: Int):
    let kept:
        from orders
        let v = visits
        left join v on v.customer_id == orders.customer_id and v.score > low
        where v.customer_id is None
        select customer_id = orders.customer_id, placed = orders.placed
    from kept
    let c = customers
    left join c on kept.customer_id == c.id
    select placed = kept.placed, joined = c.joined
```

- The block holds the JOINs before the filter as well, and selects each column
  that the query reads.
- `distinct` keeps one row for each unique key, so the block selects that key.
  Rows without one are numbered first, as above.
- For `not any(...)` the test for `None` needs a column that is never `None` in
  a match, as above.

#### A form beside a JOIN

A project statement with a JOIN admits a scalar call, `same_value` included, an in-list, a chained
comparison, a conditional or a cast wherever it has a condition, but for
the `on` of
a FULL JOIN, which takes only `==` and `same_value` between fields.

## Installing a release

Use the [version-pinned installation commands](../README.md#install) in
a virtual environment. The four native wheels include the engines even
for compiler-only use. A platform without a matching wheel may otherwise
resolve to 0.2.3. Check the [platform matrix](spec/support-matrix-v1.md#interpreters-and-platforms).

For an optional extra, put its name in brackets
before the version pin, for example `pietto[arrow]==0.2.10`.
Since `0.2.0` the extras
include the five `interop-*` extras of [Python interoperability](interop.md#installing),
each installed beside `arrow`, as in `pip install "pietto[arrow,interop-pandas]==0.2.10"`,
and `execute-duckdb` for the [DuckDB Arrow route](execution.md#duckdb-arrow-route),
which includes the Arrow pin.
The compiler and CLI are verified with CPython 3.13 and 3.14 on Linux
x86-64. Windows x86-64 support covers the CLI (`check`, `emit-sql`, `fmt`,
`explain` and `lsp`) and `pietto.compiler` on CPython 3.13 only. CI also
tests the Windows wheel on 3.14, which remains unverified. No execution route,
saved result, job or extra is qualified on Windows. The `sqlite_file` route refuses there (PIE-R2002); the PostgreSQL
routes refuse an attempt before it connects, after the refused environment
variables and the pins, since Windows has no null device to name in libpq's
file options (`postgres_rows` PIE-R3999 `null_device_missing`,
`postgres_adbc` PIE-R2003); the workspace and saved-result names need
`fcntl`, which Windows CPython lacks, and `create_reference_sink` refuses
(PIE-R1009); `mysql_rows` and `duckdb_arrow` are not refused.
Other platforms and Python versions are not covered by this evidence
([platforms and qualification](capabilities.md#platforms-and-qualification)).

For the version you are installing, download `SHA256SUMS` from its
[GitHub release](https://github.com/MianliWang/pietto/releases). It lists
the four wheels attached to that release. Keep the original wheel
filename and run `sha256sum --ignore-missing -c SHA256SUMS` in the
download directory. Check that your wheel is listed as `OK`. GitHub's
automatic source archives are outside the checksum list. Pietto publishes
no sdist.

Offline or behind a restricted network, the core package installs from its
one wheel, since it needs no other distribution: check the wheel as above
and install it with, for example,
`pip install --no-index pietto-0.2.10-cp313-abi3-manylinux_2_28_x86_64.whl`.
An extra also needs its pinned
packages: download them with the wheel on a machine that reaches PyPI, for
the target's platform and interpreter, and install from that directory on
the target:

```bash
pip download "pietto[arrow]==0.2.10" --only-binary=:all: --python-version 3.13 \
    --implementation cp --platform manylinux_2_28_x86_64 \
    --platform manylinux_2_17_x86_64 -d wheelhouse
pip install --no-index --find-links wheelhouse "pietto[arrow]==0.2.10"
```

The `--platform` options name the target's platform tags: on Linux x86-64
the two above, whose second some of the extras' packages need, and the same
two with `aarch64` on Linux aarch64; on Windows `win_amd64`; on macOS the
target's own version, such as `macosx_14_0_arm64`, since the pinned
PyArrow's macOS wheel needs macOS 12.0 or later. Keep the version pinned,
so that a target without a compatible wheel fails instead of getting `0.2.3`.
There is no sdist, so pip never builds Pietto from source; a build from a
checkout of the release tag
([install from a checkout](development.md#install-from-a-checkout)) is not a
supported install path, and offline it needs the Rust crates fetched in
advance.

[Upgrading](upgrading.md) lists what changes from `0.2.2` to `0.2.10`, each
item with the release that made it.
Version `0.2.10` rejects bundles and saved jobs produced by `0.2.9` or earlier
by code identity. Pietto preserves those bytes, so retained
state needs its matching old environment (see
[execution](execution.md#known-limitations)). The Pietto extension for VS Code
shows diagnostics through `pietto lsp`. The extension's own version `0.2.1`
(repository `MianliWang/pietto-vscode-extension`, commit `7fafa7c4`) was
published to the Visual Studio Marketplace on 2026-11-07; the downloaded VSIX
was checked byte-for-byte against the accepted local artifact that day. The
extension's `0.4.0` VSIX was uploaded to the Marketplace on 2026-11-13, and on
2026-11-15 the owner reported that the Marketplace review had approved it,
without giving the time of the approval; [status](status.md) records the
extension's repository state. Neither is a
claim about the latest Marketplace version.
[Another editor](editor-lsp.md#another-editor) can run the server too.
The historical extension `0.1.0` accepted only the `0.1.2` wheel
or its baseline fingerprint and refuses `0.1.10`.

`0.1.11` changed compiled version marks once, from
`(7, 1, 7, 1)` to `(8, 1, 8, 1)`, and `0.1.12`, `0.2.0`, `0.2.1`, `0.2.2`,
`0.2.3`, `0.2.4`, `0.2.5`, `0.2.6`, `0.2.7`, `0.2.8`, `0.2.9` and `0.2.10`
keep them. Keep the matching environment for retained bundles and saved jobs,
such as `pietto==0.2.9` for `0.2.9` or `pietto==0.2.8` for `0.2.8`.
The new environment refuses incompatible records with a typed failure
and does not migrate or rewrite them. Recompile from original
source, contracts and parameters to create new records in that environment.
Reading saved results is a separate operation under their own format,
code-identity and trust contract; recompiling does not convert result bytes.
Running again is a separate database execution against its then-current
state, not an effect of recompilation.

## Optional Arrow dependency

From `0.2.4` the core distribution depends on no other distribution: its
native extension holds the parser that `0.2.3` ran on
`antlr4-python3-runtime==4.13.2`.
The public selector `pietto[arrow]` adds exactly `pyarrow==27.0.0` (the
published `0.1.10` adds `26.0.0`); it changes
available dependencies, not the public Python API or CLI. Phase67 result
modules remain private under `pietto._project`; Phase69 exposes the three
execution routes and saved-result APIs under `pietto.execution`, whose
[guide](execution.md) states which of its names stay alpha. The package's `requires-python`
is `>=3.13` from `0.2.4` (SW-28; `0.2.3`: `>=3.12`). Its versioned GitHub pre-release and PyPI listing determine
distribution availability.
The extra matrix is CPython 3.13 on Linux x86-64: the published `0.1.10`
was verified with PyArrow 26.0.0, and the CI Arrow compatibility jobs check
PyArrow 27.0.0 for Pietto 0.2.9 and 0.2.10.
See [how to install an extra from a checkout](development.md#install-from-a-checkout).
This is not a broader platform/version support promise.

For the [five execution routes](execution.md#install), `execute-duckdb`
and `arrow` select the same PyArrow dependency. SQLite uses `arrow`.
The three server routes introduced in Phase68 S18 use the following extras.
`execute-postgres` (`psycopg[binary]==3.3.9` through `0.2.3`, and Arrow alone
since the PostgreSQL client is built into the wheel; the published `0.1.10`
selects `3.3.5`, and `0.1.11` to `0.2.2` select `3.3.8`), `execute-mysql`
(`mysql-connector-python==26.10.0` through `0.2.3`, and Arrow alone since the MySQL client is built into
the wheel; the published `0.1.5` selects `26.7.0`) and `execute-postgres-adbc`
(`adbc-driver-postgresql==1.13.0`, and through `0.2.3` `adbc-driver-manager==1.13.0`, which the wheel now
builds in; the published `0.1.5` selects `1.12.0`); see the
[execution install](execution.md#install). Installation never chooses
a route, grants execution or qualifies storage. The
[S18 contract](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-68/slice-18.md) records the verified domain.

The [Phase67 audit and handoff](https://github.com/MianliWang/pietto/blob/8e7c43f1852b2c26318b3217268a1f7416f44965/docs/phases/phase-67/completion-audit.md) identifies
the existing private bindings, ownership and finite-completion prerequisites.
Phase68 execution authority and higher-level adapters remain separately owned.
