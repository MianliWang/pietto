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
| Export PostgreSQL models | [dbt package](#exporting-a-dbt-package) · [Cube YAML](#exporting-a-cube-model) |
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

The only resource limits are per file: a selected source may hold at most
1 MiB (1,048,576 bytes) of UTF-8, or it is `PIE-P1006`, and at most 200,000
tokens, or it is `PIE-P1007`. Pietto does not limit the number of selected
files, their total size, or the size of `pietto.toml`, so the time and memory
a project command uses grow with the project. Failures remain ordered project
diagnostics rather than partial success.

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
| `2` explicit modules | `[sources]` | yes | yes | yes: [relation columns](#listing-relation-columns) | yes |
| `3` package root | `[package]` | no | no | no; convert it to `4` | no |
| `4` package root | `[package]`, `[capability_environment]` | yes: [every package](#compiling-a-package-root-project) | yes: the root package's tables and queries | yes: the root package's [relation columns](#listing-relation-columns) | yes: the root package's modules |

A command given another version fails with `config_schema`; `explain
--project` writes that failure in the relation columns document.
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
EXPLICIT_MODULES check, which has no PIE-S2106.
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
packages; `--uses SOURCE.FIELD` lists every output and row role of the whole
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
file without `--project`.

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
sha256 = "<the digest that package_digest.py prints>"

[capability_environment]
```

`sha256` is optional. Without it the root package is read under every
trusted-read rule (containment, read-only regular files, no aliases, one
read, the verified snapshot) but compared with no pin, so editing or
formatting its modules needs no new pin. With it, it pins the exact bytes of
the manifest and every asset, framed as described in
[Package activation](#package-activation-manifest-normalization-and-root-validation),
and every command that reads the tree checks it. A dependency's pin
(`[[dependencies]]`, below) is always required. No Pietto command computes a
pin. This standard-library script prints it for one package directory:

```python
# package_digest.py: python package_digest.py shop/pkg
import hashlib
import sys
import tomllib
from pathlib import Path

package = Path(sys.argv[1])
manifest = (package / "pietto-package.toml").read_bytes()
records = [("pietto-package.toml", manifest)]
for asset in tomllib.loads(manifest.decode("utf-8"))["assets"]:
    records.append((asset["path"], (package / asset["path"]).read_bytes()))
digest = hashlib.sha256(b"pietto-package-content-v1\0")
for path, content in records:
    name = path.encode("utf-8")
    digest.update(len(name).to_bytes(8, "big") + name)
    digest.update(len(content).to_bytes(8, "big") + content)
print(digest.hexdigest())
```

Run it again after every edit of the manifest or a module of a pinned
package: a stale root pin is `project_resource` ("Package content digest does
not match the declared root sha256 (found <64 hex>).", with the digest the
files have now), and a stale dependency pin states no digest, so that a pin is
never copied from the error into another package's manifest unseen.

The pin is also the SHA-256 of the package's stream: one file that carries
the package, whose bytes are exactly what `package_digest.py` hashes (the tag,
then the manifest's record, then each asset's record in the manifest's order).
This script writes the stream of one package directory, and `sha256sum` of the
file prints the pin that `package_digest.py` prints:

```python
# package_pack.py: python package_pack.py shop/pkg > shop.stream
import sys
import tomllib
from pathlib import Path

package = Path(sys.argv[1])
manifest = (package / "pietto-package.toml").read_bytes()
records = [("pietto-package.toml", manifest)]
for asset in tomllib.loads(manifest.decode("utf-8"))["assets"]:
    records.append((asset["path"], (package / asset["path"]).read_bytes()))
stream = sys.stdout.buffer
stream.write(b"pietto-package-content-v1\0")
for path, content in records:
    name = path.encode("utf-8")
    stream.write(len(name).to_bytes(8, "big") + name)
    stream.write(len(content).to_bytes(8, "big") + content)
```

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
sha256 = "<what python package_digest.py shop/deps/model prints>"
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
sha256 = "<what python package_digest.py shop prints>"

[capability_environment]
```

The [digest script](#laying-out-a-package-root-project) prints each pin. A
dependency's pin is part of the manifest that declares it, so pin from the
leaves up: the model package first, then the root, whose digest covers the new
pin. An edit of a module or a manifest needs a new pin for its package and for
every package above it, the root only while it keeps its own pin; no Pietto
command computes or rewrites a pin. A stale pin fails the load, either on
verification or as a [conflict](#what-is-checked) with another declaration.

### Imports across packages

Inside a package, an import target is the path of a module of that package
relative to its directory, as its manifest lists it, so
`deps/model/shop.pietto` imports its shapes `from "types.pietto"`. A module
imports from a direct dependency with a `package:` target: `package:`, the
dependency's namespace and name, and the path of the module in that package,
each separated by `/`:

```pietto PIE-S2708
from "package:example/model/shop.pietto" import (
    source customers,
    source orders,
    relationship PlacedBy,
)
```

- Packages can share `type`, `enum`, `shape`, `source`, `table`, `query`,
  `def` and `relationship`. A `change` stays local to its file.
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
  not report (below). A stale pin is `project_resource`, and a stale root pin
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
  `--write` a root that keeps its own `sha256` needs a new pin or can leave it
  out. A failure of the package step refuses the whole run with the errors
  `check --project` reports, and a root module over the size limit is
  `source_read`.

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
  or connection (`export_bundle` of a DuckDB or SQLite query gives
  `bundle_dialect_not_admitted` first): a compiled record holds no package identity yet. A
  refused emission fails as for an explicit-module project, a BLOCKED query
  with `CompileRejected` and the command's document.

### What stays refused

- `schema_version = 3` (`config_schema`; convert it to `4`);
- emitting a dependency's tables and queries;
- bundles, saved results and jobs, relay and R2 (`PIE-R1004`
  `package_root_query_not_admitted`);
- a command that computes pins, version selection (two versions of one
  package or a version no entry names), version ranges and lockfiles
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

After editing the model, update both model pins, then the queries pin in
the root and finally the optional root pin. Leaving the old model pin in
`queries` fails the check and the error names `example/queries`.

### Usability

| Spelling | Canonical form | Works with | Errors | Discoverability |
| --- | --- | --- | --- | --- |
| `from "package:example/model/shop.pietto" import def large, relationship PlacedBy` in a module of a package-root project | As written; `pietto fmt` keeps the string byte for byte | `check --project`, `emit-sql --project`, `explain --project`, `compile_sql`, `compile_all_sql`, `compile_query` and `pietto lsp` on `schema_version = 4` | A target that names no module of a direct dependency, or that two dependencies spell: PIE-S2701; an export that is missing or of another kind: PIE-S2705; a name bound twice: PIE-S2706 | This section, [Modules](#modules), the PIE-S2701 row of the [diagnostics](spec/diagnostics.md#semantic-diagnostics) and the release notes |

## Fetching dependencies

**Choose download locations before enabling `--sources`.** In 0.2.7 this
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
`package_pack.py` writes), found in a local directory or at an https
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

If the root declares both a directory and a package beneath it, list the
parent first for portability. Linux can also place the child first when
the parent directory is missing. This needs inotify and `/proc/self/fd`
to verify the creation of the parent. Only a directory created by this
run and still containing its own unchanged child directories qualifies.
The parent's assets must be separate from those directories. An existing
parent is always verified as present, even when empty. Other platforms
without this creation check cannot fill a parent after placing a child.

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
creating it), prints the refusal on stderr and exits 2. Ctrl-C before the
lines print works the same way: the run removes what it created and the
interrupt is not caught. Entries that another writer moves during a run stay
where they went, and fetch names them, if at all, by the paths it created
them at.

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
certificate is sent. Fetch then takes only an HTTP/1.1 or 1.0 200 with
exactly one `Content-Length` of at most 64 MiB, no `Transfer-Encoding` and no
`Content-Encoding` but `identity`, in a head of at most 64 KiB and 100 fields,
at most 4 interim responses included, and reads exactly that many body
bytes. No redirect is followed: a 3xx stops the run as any other status
does. A GitHub release asset answers with a redirect, so download it first
with `gh release download` or `curl -L` into a directory, named by its pin,
and pass that directory with `--from DIR`.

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
| `fetch_destination` | `Path <path> of NS/NAME@VER has a name that fetch does not create: <reason>.` (`a leading dot`, `a colon`, `a control or bidirectional character`, `a Windows device name`, `a trailing dot or space`, `a short-name form`, `a Windows reserved character`) |
| `fetch_destination` | `Path <path> changed while fetch wrote it.` |
| `fetch_destination` | `Path <path> could not be created.` |
| `fetch_destination` | `pietto fetch is unavailable on Windows; place each package directory by hand.` |
| `fetch_destination` | `Fetch could not remove <path>, which it created; remove it by hand.` |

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
digits, or hold one of `<`, `>`, `"`, `|`, `?` and `*`. Within one package,
no module may lie beneath the name of another file, the manifest included,
and no two paths may differ only by case, as Unicode case mapping folds it.
Fetch checks names before writing each package.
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
Use the [package_pack.py script](#laying-out-a-package-root-project)
above to pack the child first, then the parent. Check each digest against
the pin in the declaring manifest before sharing either stream.

```bash
mkdir streams
for path in deps/model/deps/geo deps/model
do
    python package_pack.py "original/$path" > package.stream
    pin=$(sha256sum package.stream | cut -d ' ' -f 1)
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
diagnostics; emission, compiled builds and package code refuse buffer text by
type.

## Modules

Each selected explicit-module input has a stable logical module identity and a
source-ordered local catalog. Imports, aliases, exports, and re-exports retain
exact declaration kind, owner, target, occurrence, and source order.

Module source uses Python-style lists with an explicit kind on every item.
For example, a module may import and re-export all eight admitted kinds,
`def` and `relationship` among them since `0.1.10`:

```pietto PIE-S2708 PIE-S2708
from "models.pietto" import (
    type UserId,
    enum Status,
    shape User,
    source users,
    table active_users,
    query report as ImportedReport,
    def is_active,
    relationship SameUser,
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
`shape`, `source`, `table`, `query`, `def` and `relationship` in an
EXPLICIT_MODULES project, and across packages in a package-root project;
`constraint` and `derive` declarations are not importable or exportable.
Through `0.2.4` a package module refused each `def` or `relationship` item
(PIE-S2707).
A relationship call uses the exact declared shapes and actual row occurrences,
including identities reached through imported shape/source aliases. A table or
query row binds by its output columns, as in a single file, also one imported
from another module; in a project, a table or query whose output row is known
only after completion, such as a query with a JOIN read by `any(...)`, is not
yet taken (`Unavailable row argument for relationship R parameter p`), while
the same condition written out is. It does not
create a public link object, infer a FROM input or grant a foreign-key promise.

Put the declarations that several modules share, their shapes, sources,
`def`s and relationships among them, in a module that those modules import,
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
ranges, solver, remote or registry access, installation beyond
[`pietto fetch`](#fetching-dependencies)'s placement of pinned packages,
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

`pietto emit-sql --project ROOT --module LOGICAL_MODULE --kind {table,query} --name NAME
--dialect {postgres,mysql,duckdb,sqlite} --emission-contract FILE` compiles exactly one declaration of an
explicit-module project (schema 2) or the [root package](#compiling-a-package-root-project)
of a schema 4 project into the `pietto.sql-emission.v1` artifact
(`pietto.sql-emission.v2` for a VERIFIED query with header parameters, see
[project CLI JSON v2](spec/project-cli-json-v2.md#emit-sql-result)).
`--module` is the module's project-relative path with `/` separators, such as
`models/queries.pietto`; when nothing matches, the error lists the project's
modules, or the declarations of that kind in the module.
The emission contract is a normalized project-relative JSON file read once through the
same pinned-root trust rules as project sources; legacy-flat projects and
`schema_version = 3` package roots are rejected as `config_schema`. See the
[PostgreSQL example](../examples/README.md#postgresql)
and the [Slice13 contract](spec/phase66-slice13-project-emit-sql-cli-explicit-contract-atomic-output-v1.md).

Use [`emit-change`](spec/cli-json-v1.md#emit-change) for a file-local
change. `emit-sql --all` selects tables and queries only. A
[recursive relation let](language.md#recursive-relation-lets) belongs to
its enclosing relation and has no independent selector.

The project is checked as a whole before any owner is emitted, so one
module's error stops every owner: a parse or semantic error in any selected
module, one that no other module imports included, makes every table and
query BLOCKED with every diagnostic of the project in order, and `--all` then
returns that failure document with no items
([project CLI JSON v2](spec/project-cli-json-v2.md#emit-sql-result)). A
VERIFIED document carries every diagnostic of the project too, its warnings.
`explain --project`, `compile_sql`, `compile_all_sql` and `compile_query`
follow the same rule, and `fmt --project` refuses the whole run for a module
that does not parse. A target's refusal is per owner instead: a PIE-B
blocker blocks its owner and every owner whose SQL reads the refused
relation, and the others stay VERIFIED; only `--all --output DIR`, which
writes nothing unless every item is VERIFIED, needs them all. To emit while a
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
and queries in project authority order. A contract's `sources[].module` names
any module by its project-relative path, a dependency's too. `--output` that
names any package's manifest, the root's included, is refused as `output_path`,
as one that names the configuration, a source or the contract is.

`--output FILE` writes the JSON artifact in either `--format`: with
`--format text`, the readable presentation goes to stdout and the file still
holds the JSON document. Only a VERIFIED artifact is written.

`--all` selects all module-level tables and queries, exported or not, never
a relation `let`, or the exact AND
filter supplied by any of `--module`, `--kind`, and `--name`, in project
authority order. With `--format json`, stdout is `pietto.sql-emission.batch.v1`;
`--format text` concatenates the existing per-item text/error presentations.
Every JSON item embeds
the byte-identical single-owner v1/v2 document. Its `--output DIR` creates a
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

JOIN SELECT supports the already reviewed scalar calls, casts,
conditional and membership expressions, and comparison chains. In PostgreSQL and MySQL projects, an
independent body in the same statement keeps its ordinary scalar rules.
For example, a JOIN can read a query whose WHERE calls a function that
inlines to a conditional. A query that reads JOIN results may also apply a
scalar call to those results. Each operation must have a supported argument
and result representation on the selected target.
Other JOIN expression sites (a joined `let`, WHERE or ON, and the
QUALIFY of any definition of the statement) and JOIN kinds retain their
existing limits. Timestamp UNION ALL/DISTINCT uses the existing exact
civil-microsecond carrier; Timestamp INTERSECT/EXCEPT and other unreviewed
set carriers remain refused. A finite `Float` column takes part in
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
prints for the same arguments, and `emission.status` is its `status`.
`compile_all_sql(...)` is `--all`, with optional `module`, `kind` and `name`
selectors. Only a wrong Python argument type raises `TypeError`; rejected
values, absent selectors, BLOCKED and the batch limit are returned documents.

Each call prepares the whole project before it emits: it reads and checks
every selected module, whichever owner it then emits. So several
`compile_sql(...)` calls prepare the project once each, while one
`compile_all_sql(...)` call prepares it once for every owner that its
selectors match and returns each owner's single-owner document as an item.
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
refusals.

Use [`--model-checks`](spec/dbt-export-v1.md#model-checks) to include
dependencies between selected models and dbt tests for required fields
and eligible grouping keys. The SQL body still reads its original inputs.
Pietto writes files only. Running dbt is a separate operation. The
[tested combination](spec/dbt-export-v1.md#status) is dbt Core 1.12
with dbt-postgres 1.11.0 on Linux x86-64.

### Exporting a Cube model

`pietto export-cube --project ROOT --emission-contract FILE` writes one
YAML document to standard output. This alpha command maps PostgreSQL
sources to physical relations and verified tables and queries to SQL.
It exposes dimensions. Add measures separately in Cube.
Date and timestamp dimensions default to strings. Pass `--time-dimensions`
for calendar grouping and check the database and Cube time zones together.

Even with `--kind source`, map every declared field once in declaration
order. An incomplete, empty or reordered list gives `cube_input`, exit 2
and no YAML. Cube reserves `constructor` for cube names and `sql` and
`sql_table` for dimension names. See [Cube export](spec/cube-export-v1.md)
for selectors, SQL literal limits and an example.

### Emission contract values

The contract `target` is `{"family": "postgres", "release": "18.6"}`,
`{"family": "mysql", "release": "8.4.12"}`,
`{"family": "duckdb", "release": "2.0.1"}` or
`{"family": "sqlite", "release": "3.53.1"}`. Its family must equal `--dialect`,
or the command fails with `emission_contract_schema`; another release is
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
| `Int` | `pg_int2`, `pg_int4`, `pg_int8` | `my_smallint`, `my_int`, `my_bigint` | `arrow_int64` | `sqlite_integer` | `int_range`, with string `min` and `max` inside the storage range |
| `Bool` | `pg_bool` | `my_bool01` | `arrow_bool` | `sqlite_bool01` | `bool01` |
| `Text` | `pg_text`, `pg_varchar`, `pg_char` | `my_varchar`, `my_char`, `my_text` ([`length`](#text-storages)) | `arrow_string` | `sqlite_text` | `text`, with `max_characters`, `encoding` `UTF8` (MySQL `utf8mb4`, SQLite `UTF-8`), `collation` `C` (MySQL `utf8mb4_0900_bin`, SQLite `BINARY`) and `padding` `NO PAD` |
| `Decimal(p, s)` | `pg_numeric` | `my_decimal` | `arrow_decimal128`, `p` at most 38 | none | `decimal`; the storage and domain `precision` and `scale` are `p` and `s` |
| `Float` | `pg_float8` | `my_double` | `arrow_float64` | `sqlite_real` | `finite_float`, with `format` `binary64` |
| `Timestamp` | `pg_timestamp` | `my_datetime` | `arrow_timestamp_us` | `sqlite_timestamp_text_us` | `timestamp`, with `fractional_seconds` 6 on the PostgreSQL and MySQL storage |
| `Date` | `pg_date` | `my_date` | `arrow_date32` | `sqlite_date_text` | `date` |
| `UUID` | `pg_uuid` | `my_uuid_bytes` | `arrow_uuid_fixed_size_binary_16` | `sqlite_uuid_blob` | `uuid`, with `encoding` `standard_bytes` |
| `Bytes` | `pg_bytea` | `my_blob`, or `my_varbinary` with a `length` of 1 to 65535 bytes | `arrow_binary` | `sqlite_blob` | `bytes` |
| `Json` | `pg_json`, `pg_jsonb` | `my_json` | `arrow_json_utf8` | none | `json` |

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
column itself does not serve such a read; one on `(column::text)` does. The
cast hides the type of the column, so before the statement both PostgreSQL
routes look it up in the catalog: a `pg_char` field over a column that is not a
`char(n)`, and a `char(n)` column under another storage, are refused with
`PIE-R2007` (`source_column_type_mismatch`).

MySQL gives a `CHAR` value without the spaces, and its SQL reads the column as
it is, with two exceptions. In an index on the column `ab ` stands as `ab`, and
so does `ab c` in an index on the first three characters. MySQL answers two
shapes wrongly out of such an index:

- `<`, `<=`, `>` and `>=` are written over
  `CAST(column AS CHAR CHARACTER SET utf8mb4)`, unless the other side is a
  literal in the SQL that holds no space and no control character.
- A filtered `min` or `max` without `group by` is written over
  `COALESCE(argument)`.

MySQL can look up one column by another that a set or an equality ties to it.
So where a source of the statement has a `my_char` field, even one that the
query does not use, the two hold for every `Text` column, a `VARCHAR` one
included, and for every such `min` and `max`. That comparison finds no range in
an index, and that `min` or `max` reads each row that passes the filter. A shape
without the `CHAR` column avoids both.

Every other rule for `Text` is the same for each of these columns: what a page
says of a `VARCHAR` column holds for a `CHAR` one too. MySQL project emission
refuses a `my_text` column in more places:

- `count_distinct` of several columns, and `count_distinct` beside an `Int`
  `sum` with `group by`;
- the key of an `Int` `sum`;
- `first` and `last`, as the value or in their `order by`;
- `lag` and `lead` with a default;
- the `on` of a FULL JOIN;
- a set operation beside a `VARCHAR` or `CHAR` column or a function's result
  of at most 16383 characters.

A `max_characters` above 16383 is more than a MySQL `VARCHAR` holds. MySQL
project emission then also refuses the column in `intersect` and `except`, and
it refuses a `concat`, `replace`, `lower` or `upper` whose result can pass
16777216 characters ([Expressions](language.md#expressions)). Declare the length that the data has, not the bytes that the
column holds: `{"kind": "my_text", "length": 65535}` with a `max_characters` of
2000 takes them all.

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

`finite_float` excludes NaN and ±Infinity: `row_domain_matches` declares
that every stored Float is finite. A row that holds one violates that premise
and its results are undefined.

Premises declare facts about the database that the compiler cannot see. A
source premise goes in that source's `premises` with `"scope": "source"`; a
statement premise goes in `environment` with `"scope": "statement"`:

| Key | Scope | PostgreSQL value | MySQL value | DuckDB value | SQLite value | Needed |
|---|---|---|---|---|---|---|
| `row_domain_matches` | source | `true` | `true` | `true` | `true` | on every source the statement reads; otherwise `PIE-B1001` |
| `read_only_object` | source | `true` | `true` | `true` | `true` | on every source the statement reads; otherwise `PIE-B1001` |
| `client_encoding` | statement | `"UTF8"` | `"utf8mb4"` | `"UTF8"` | `"UTF-8"` | whenever the statement reads a source |
| `operator_environment` | statement | `"builtin_only"` | `"builtin_only"` | `"builtin_only"` | `"builtin_only"` | when the SQL computes more than the selected columns, for example a value, a filter, an ordering or a limit; on DuckDB only when the statement has a `where`, a `having` or arithmetic in its final projection |
| `identifier_case` | statement | `"quoted_exact"` | `"lower_case_table_names=0"` | none: BLOCKED with `PIE-B1003` `premise_not_admitted` | none: BLOCKED as on DuckDB | when the SQL needs named stages (a `WITH` clause), for example for `where`, `group by`, `order by`, `limit`, a window, a JOIN, a relation `let`, a set operation, or a read of another table |
| `parameter_protocol` | statement | `"postgres_extended"` | `"mysql_prepared"` | `"duckdb_prepared"` | `"sqlite_prepared"` | when the artifact has a placeholder: a literal under `--literal-policy bind-safe`, or a read of a header parameter |

A needed statement premise that is missing is BLOCKED with `PIE-B1004`, and
one with another value with `PIE-B1005`. A plain projection of source columns
needs only the source premises and `client_encoding`. The statement premise
`resource_limits` (an object that lowers `sql_bytes`, `artifact_bytes`,
`nodes`, `parameters` or `columns`), `session_sql_mode` and
`session_time_zone` are optional; a DuckDB or SQLite contract that declares
`session_sql_mode` or `session_time_zone` is BLOCKED like one that declares
`identifier_case`. The field premises `value_domain`,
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
  "target": {"family": "mysql", "release": "8.4.12"},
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

The draft's `review` list names every member it could not take from the
catalog; [offline contracts](spec/contract-snapshot-v1.md) give the rules.
`pietto contract check --project . --emission-contract contract.json
--against catalog.json` later reports where the database has drifted from
the contract, such as a renamed column. A contract may also be written by
hand. Its members come from three places:

- **The project and the target.** Each entry's `selector` and `scan`, the
  fields' `ordinal`s and `name`s in shape order, each `nullable`, which
  follows the field, each `domain` kind, a `Decimal(p, s)` field's
  `precision` and `scale`, and a `Text` domain's `encoding`, `collation`
  and `padding`, which are the target's values in the table above. The
  premise values are those of the premise table.
- **The database's catalog.** The `relation`'s namespace and name and each
  field's `column`; on PostgreSQL and MySQL the contract is the only
  authority for these names, so a source may read a table other than the
  one its connector string names, while a SQLite or DuckDB relation repeats
  its connector's name. Also an `Int` column's width, which picks its
  `storage` and bounds its `int_range`, and a `Text` column's type and
  length ([`Text` storages](#text-storages)).
- **Your promises, which no catalog states.** Every premise is a fact about the
  database that the compiler cannot see: `row_domain_matches` promises
  that every stored row fits its fields as declared, with no NULL behind a
  non-null field, only finite `Float` values and no `Int` outside its
  `int_range`, and `client_encoding`, `operator_environment`,
  `identifier_case` and `parameter_protocol` promise the session that runs
  the SQL. An `int_range` or `max_characters` narrower than the column
  allows is a promise too; on SQLite a narrowed `int_range` is the evidence
  that admits `sum` and arithmetic
  ([SQLite project mode](spec/sqlite-project-v1.md#emission-contract-values)).

Each target makes the `Text` `collation` hold in its own way. SQLite
project SQL writes `COLLATE BINARY` at each `Text` comparison, key and
`count_distinct` argument, so a column's declared collation does not matter
there, and DuckDB SQL writes no `COLLATE` and compares bytes under the
default collation that the `duckdb_arrow` route's session reads back.
PostgreSQL and MySQL SQL write `COLLATE "C"` or `COLLATE utf8mb4_0900_bin`
only after a `Text` value that the SQL itself writes, such as a literal or a
parameter, so a comparison with one follows the contract; a comparison of
two columns, a JOIN's `on` included, an `order by`, `group by` or window key
and a `count_distinct` argument follow the columns' declared collation.
Declare each `Text` column `COLLATE "C"` on PostgreSQL, as the
[execution example](execution.md#example) does, and
`COLLATE utf8mb4_0900_bin` on MySQL. `postgres_rows` and `postgres_adbc`
refuse a column of a source relation whose collation is not pg_catalog's
`default`, `C` or `POSIX` with `PIE-R2007`, and R2's guarded and refined
execution one whose collation is not `C`; a `default` column orders by the
database's default collation. `mysql_rows` checks no table column's
collation, only the `collation_connection` that a view keeps
([MySQL rows](execution.md#mysql-rows)), so under MySQL 8.4's default
`utf8mb4_0900_ai_ci` `'a'` and `'A'` are one group.

The emitter names what a contract lacks. A source that the statement reads
and the contract does not describe is BLOCKED with `PIE-B1001`
`source_mapping_missing`, an entry that leaves out a shape field with
`contract_fields_mismatch`, whose related locations are the
fields left out, and a missing premise with a suggestion that gives the
JSON to add, such as
`add {"key":"row_domain_matches","scope":"source","value":true} to the source's "premises"`.

### Emission rules

The next rules cover PostgreSQL and MySQL projects. For the other targets
see [DuckDB admission](spec/duckdb-arrow-route-v1.md#admission) and
[SQLite admission](spec/sqlite-project-v1.md#admission).

Timestamp requires PostgreSQL `timestamp(6) without time zone` or MySQL
`DATETIME(6)` and the fixed civil law. UUID requires PostgreSQL `uuid` or MySQL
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
`year`/`month`/`day`, and a source Date field is an equality JOIN key
(INNER, LEFT, RIGHT). Both targets also admit a Date column derived by
`date_of(ts)` in a table or query that the JOIN reads. Use `add_months`
for calendar offsets. Date has no literal, parsing, general arithmetic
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
`uuid.UUID`). `min`/`max` of a UUID stay refused
(`PIE-S2314`), and a Timestamp never compares with a Date.
[MySQL project FULL JOINs](language.md#mysql-project-full-join) accept
direct equality keys of type Date, Timestamp and UUID.
A PostgreSQL FULL JOIN or either target's CROSS JOIN carries a Timestamp or UUID field,
unchanged and never output, in a statement that reads no Timestamp, Date or
UUID field. A statement with such a JOIN (on PostgreSQL not the CROSS JOIN of
an `unnest` let), or with a `where any(...)` or `not any(...)` filter before a
JOIN (a SEMI or ANTI JOIN), that reads a Timestamp, Date or UUID field of any
input through any of its JOINs, while a source it reads, directly or through a
query it reads, has a Timestamp or UUID field, is BLOCKED (`PIE-B1003`
`field_meaning_not_admitted`, at the first such JOIN or filter),
and its hint names the way that keeps the rows:

- `cross join x` is written `inner join x on True`. Under `--literal-policy
  bind-safe` that literal needs `parameter_protocol` in the contract.
- The filter goes to the `where` after the last JOIN. Where a RIGHT or FULL
  JOIN follows, whose unmatched rows it never tested, it goes with the JOINs
  before it to an earlier query, which this one reads with `from`.
- [A filter that reads a header parameter](#a-filter-that-reads-a-header-parameter)
  becomes a JOIN in a `let` block.
- [A PostgreSQL FULL JOIN](#a-full-join-as-a-union-all) becomes a `union all`.

Q1 conditionals retain SQL `CASE` order for parameter occurrences (condition,
true branch, false branch); a bind-safe artifact therefore requires its exact
`fixed_values` and `parameter_uses`, rather than SQL text alone. A computed
relation ORDER item must reuse a visible established selected expression, with
its authored direction and target NULL/collation behavior; hidden-input reuse
is rejected. Q2 accepts only independently proved numeric realizations:
signed-range Int arithmetic and direct `avg(Int)` with an input range and a
target Float carrier, and, on PostgreSQL, the `Int` results its checked
`bigint` operations bound. MySQL uses
[checked arithmetic and guarded sums](language.md#aggregates-and-grouping).
PostgreSQL emits
`sum(Int)` of a direct `Int` input as
`CAST(SUM(CAST(x AS pg_catalog.int8)) AS pg_catalog.int8)`: the sum
accumulates exactly, and its result is a nullable `Int` with storage
`pg_int8` over the whole signed 64-bit range. An `Int` sign, `+`, `-`, `*` or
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
emission is BLOCKED with `PIE-B1002`. The sum of a signed expression such
as `sum(id + 1)` carries its own overflow guard. MySQL's unguarded
`CAST(DECIMAL AS SIGNED)` would clamp an out-of-range sum. A direct
`sum(Int)` without a [supported guard](language.md#mysql-project-sumint-forms)
remains BLOCKED with `PIE-B1004`.
PostgreSQL and MySQL admit exact Decimal/Int addition and subtraction and addition
or subtraction of Decimals with different scales. Let `s = max(s1, s2)`;
the result has precision `max(p1 - s1, p2 - s2) + 1 + s`. A physical Int
read contributes 5, 10 or 19 integer digits for `pg_int2`, `pg_int4` or
`pg_int8`, or for `my_smallint`, `my_int` or `my_bigint`. PostgreSQL can
use the narrower proof for a retained exact Int literal. MySQL renders Int
literals and parameters as `CAST(... AS SIGNED)`, which contributes 20 digits.
Every retained Int range must fit its signed physical storage. These
results stay within precision 65. MySQL also limits scale to 30.
PostgreSQL admits Decimal parameters in these mixed Decimal/Int and
different-scale Decimal pairs. Same-scale Decimal parameter pairs remain
refused. MySQL allows an Int parameter in arithmetic with a Decimal field,
but a Decimal parameter must meet the narrower
[MySQL parameter rules](language.md#query-header-parameters-in-explicit-module-projects).

For multiplication of `Decimal(p, s)` by `Int` in either order, the result
carrier is `Decimal(p + n, s)`, admitted only while `p + n <= 65`.
PostgreSQL reserves 19 digits for every signed Int. MySQL uses the same
digit count as for addition, so `Decimal(46, 30)` can multiply a `BIGINT`
field but multiplying by an Int parameter exceeds 65 digits (PIE-B1002).
Unary `+` and `-` keep `(p, s)` and
operand nullability. PostgreSQL also admits a Decimal parameter multiplied
by an Int. Neither target admits a Decimal parameter multiplied by another
Decimal.
Arithmetic uses its static digit proof, not SUM's overflow evidence.
Existing Decimal/Decimal multiplication retains its SQL. Project Decimal
division and project Decimal average remain refused. On MySQL a binary
operation needs direct field or eligible parameter operands, or an Int
literal. These rules apply independently of the surrounding SELECT items.

PostgreSQL project `sum(Decimal(p, s))` emits only for a direct qualified
Decimal field with `p + 19 <= 65`. It is
`CAST(SUM(x) AS pg_catalog.numeric(p + 19, s))`: PostgreSQL returns the exact
carrier or raises SQLSTATE 22003 when the sum is too wide. Its R13 evidence is
`{"overflow": "target_checked_decimal_overflow"}`. This cast does not claim a
source-row count.

MySQL project `sum(Decimal(p, s))` uses the native nullable
`Decimal(p + 22, s)` result when `p <= 43`, `s <= 30` and the
[whole-source form](language.md#aggregates-and-grouping) holds. Its
single-field, non-null `Int` unique key bounds the number of source rows
by 2^64. Every partial sum therefore needs at most `p + 20` digits at
scale `s`. The source must satisfy the declared key. This proof needs
no overflow cast or R13 checked-overflow evidence. The MySQL reader
checks both precision and scale.

`avg(Decimal)` and Decimal sums outside these rules fail with `PIE-B1004`
(`decimal_aggregate_range_proof_missing`).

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
select `total = coalesce(sum(qty), 0)` without a second query. Every aggregate
still needs its own argument, carrier and JOIN fan-out proof; a Decimal
operation keeps its established carrier and operation-specific proof.
The checked Decimal SUM cast above does not prove a product's digit bound.
Grouped outputs without aggregate leaves are admitted only beside a real
SELECT aggregate and only over group keys and literals. HAVING and ORDER BY
may reuse admitted selected outputs; they gain no new expression syntax.

MySQL project emission refuses each authored outer composition in source
order with PIE-B1003 `aggregate_composition_not_admitted`.
The existing two-query route remains available within its target's existing
rules. Project Decimal `avg`, nested aggregates and new SELECT parameter
positions are not admitted; parameter reads there remain PIE-S2355. A legal
WHERE parameter stays legal beside composition, but an emission observation
containing parameter reads remains `OUTSIDE_SCHEMA` for portable export.
When one authored literal has a specialized use across SELECT and HAVING,
all reads derived from that identity preserve its value. Equal literal text
at a different source occurrence does not share that restriction; this is
not a blanket refusal of bind-safe slots.

These proofs belong to project SQL emission, not to `check --project`: the
check accepts, for example, `avg` over a `Decimal` field, or `sum` over an
`Int`, `Float` or `Decimal` field on MySQL, and `emit-sql --project` then
reports the table or query BLOCKED with `PIE-B1004`. Single-file
`emit-sql` keeps its own target-native aggregate rules.

PostgreSQL project SQL emits a `Float` `+`, `-` or `*` whose operands are not
both `Float` literals, such as `price * 2.0`, `price + cost` or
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
two `Float` literals is still folded and checked when the SQL is emitted: a
result outside binary64, or a product of two non-zero literals that rounds to
zero, is `PIE-B1002` `float_result_out_of_range`, and a typed `None` operand keeps
`PIE-B1003` `float_operand_not_admitted`. The same arithmetic is
admitted inside an aggregate argument (`sum(price * 2.0)`) and a `let`, so a
computed `Float` `let` may be a GROUP BY key.

PostgreSQL project SQL also takes a `Float` as a window `partition by` or
`order by` key, as a `string_agg` order key and in a FULL JOIN equality
(alone or in its AND tree beside `Int` equalities), and takes a window
`percent_rank` or `cume_dist` result read from another relation as a
`group by` key, a `select distinct:` column, a relation `order by` key, a
window key and a column of every set form. Each compares by Float equality
(`-0.0 == 0.0`) and orders by real value, as the
[Float values](language.md#float-values) contract states: `-0.0` and `0.0`
are one partition and peers of a window order, a FULL JOIN matches them, and
a merged row shows some member's value. PostgreSQL's float8 `=` and btree
order compare them equal and its float8 hash hashes both as one value, so
this holds whatever plan PostgreSQL picks. A `percent_rank` or `cume_dist`
result is a finite value in [0, 1] and never `-0.0`, so another relation
that reads it computes with it as with a `Float` field: `+`, `-`, `*`, `/`,
`%` and a sign, with the same evidence. An offset `RANGE` frame
still needs a non-null `Int` order key, and `count_distinct`, `min` and `max`
of a distribution result stay BLOCKED.

Project SQL emits `sum` and `avg` of a finite `Float` (`pg_float8`,
`my_double`) as [Float totals](language.md#float-totals), uncast, with a nullable
`Float` result of the same storage and domain and the R13 evidence
`{"overflow": "target_checked_binary64_overflow"}`, to which PostgreSQL's `avg`
adds `{"underflow": "target_checked_binary64_underflow"}`: a total outside
binary64 fails the statement (SQLSTATE 22003, error 1690 on MySQL).
PostgreSQL project SQL emits `count` and
`count_distinct` of a `Text`, `Bool`, `Float` or `Decimal` argument and `min`
and `max` of a `Float` or `Decimal` argument as `COUNT(x)`,
`COUNT(DISTINCT x)`, `MIN(x)` and `MAX(x)`, when the argument's carrier
satisfies the GROUP BY key law (so `-0.0` and `0.0` are one distinct value,
and an extreme of equal values may be either member); `min` and `max` keep the
argument's carrier and become nullable. An aggregate whose argument is a row
expression (`sum(qty * 2)`, `count(lower(label))`) is lowered by the same rules
as a `let` in the ordinary case. For example, `sum(qty * 2)` has the same
admission as `let t = qty * 2` with `sum(t)`. An argument that reads a `let`
name inside it, such as `sum(t + 1)`, reads that `let`'s column of the row
stage, as `sum(t)` does (PL.48 (1)). On MySQL,
[E4B's count cell](language.md#mysql-float-wider-cells) emits `count(-x)`,
`count(x * 2.0)` or `count(x * w)` over `Float` fields when written directly.
`let t = -x` with
`count(t)` keeps `sign_operand_type_mismatch`, and so does `let t = x`
with `count(-t)`, whose `let` the project keeps as a column of its row
stage. Over JOIN rows both PostgreSQL and MySQL emit an
aggregate argument that holds a scalar call such as `lower`, `trim` or `len`
(`count(lower(r.label))`), while a joined `let t = lower(r.label)` with
`count(t)` stays BLOCKED with `joined_let_expression_not_admitted` at the
call: a joined `let` admits such a call only directly in a SELECT item. MySQL
emits the same `count`, `count_distinct`, `min` and `max` forms, with a
non-null `my_bigint` count and the argument's own nullable carrier for an
extreme, and row expression arguments such as `count(lower(label))`
and `sum(qty * 2)`. MySQL supports `count_distinct` on a
[single finite DOUBLE](language.md#float-values). A wider distinct key
can separate `-0.0` from `0.0`. A direct `sum` of an `Int`
stays BLOCKED (`sum_range_proof_missing`) outside the
`0.1.12` (Phase77 S02) cell of a direct nullable `BIGINT` field, as `0.2.2`
(MC G1) widens it to a `BIGINT` or `INT` field, nullable or not, or a value
`let` that reads one (MC G2: also beside any `count_distinct` of a `BIGINT`,
`INT` or `VARCHAR` field and any `max` or `avg` of a `BIGINT` or `INT` field,
each one direct field read, and grouped by any `BIGINT`, `INT` or `VARCHAR`
keys, nullable or not; MC G3: also with HAVING, ORDER BY, LIMIT and DISTINCT
as the language page states them; MC G4: also through relation aliases,
unread windows, qualified reads, imported sources and one plain or
aggregating upstream as it states them; MC G5: also with header parameters
and bind-safe literals as it states them; MC G6: also over INNER, LEFT and
RIGHT JOINs of sources whose `on` links an `Int` field of each side as it
states them; MC G8: also at every level of a chain of levels as it states
them), and outside the S03 JOIN and two-level forms and the MC s03n
two- and three-level forms that the
[language page](language.md#mysql-project-sumint-forms) states.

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
Composition such as `coalesce(stddev(x), 0.0)` still has to pass the
separate aggregate composition check.

PostgreSQL project SQL emits `median` and `quantile` of one direct `Int` field,
whose carrier is `int2`, `int4` or `int8`, as
`PERCENTILE_CONT(0.5) WITHIN GROUP (ORDER BY CAST(x AS pg_catalog.float8))`,
the fraction of a `quantile` an anchored Float literal such as
`CAST('0.9' AS pg_catalog.float8)` in place of `0.5` (a literal under either
literal policy, as an aggregate argument is). It is VERIFIED with no
`int_range` requirement and no R13 evidence: the float8 image of any signed
64-bit value is finite, and so is an interpolation between two of them. Its
result is a nullable `Float` (`pg_float8`, `finite_float`). A `Float` argument
is BLOCKED with `PIE-B1004` (`float_aggregate_range_proof_missing`):
PostgreSQL interpolates between two finite values more than the largest
float8 apart to an infinity without an error. MySQL project SQL keeps both
BLOCKED with `PIE-B1003` (`quantile_not_admitted`). Live and loaded
templates carry them unchanged (the compiled description holds a
`quantile` fraction as its second, literal argument).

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
`Bool` representation. It refuses a conditional sum with
`PIE-B1004` (`sum_range_proof_missing`), outside the `0.1.12`
(Phase77 S03) conditional sum forms, the conditional sums of the S02 cell
as `0.2.2` (MC G7) widens it, and the MC s03n conditional forms with one
clause or source organization that the [language page](language.md)
states, where it is a non-null `my_signed_int` from S02's guarded `SUM`
under `COALESCE(..., 0)` with the same R13 evidence. Live and loaded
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
`Int` and `Bool` fields and text fields of `VARCHAR` and `CHAR` columns. Text uses `utf8mb4_0900_bin` with
NO PAD. A tuple containing a NULL is skipped. Windows support `count()`
with a partition or order key and `count` over `Int`, `Float`, `Decimal`,
`Text`, `Bool`, `Date`, `Timestamp` and `UUID` fields. Window `min` and `max`
support `Int`, `Float`, `Decimal`, `Date` and `Timestamp` fields. A narrow
integer extremum is cast to `SIGNED`. [Windows](language.md#windows) states
their results.

PostgreSQL projects also emit signed-`Int` `/` and `%`, same-type `Float`
`/` and exact binary64 `%`, and a static `Text` literal default of `lag` or
`lead`, when their physical realization and required evidence close. A zero
divisor raises the PostgreSQL error 22012; Float arithmetic can also fail
with checked 22003. MySQL projects emit `Float` `/` of two finite `my_double`
values under a guard that raises error 1690 where PostgreSQL fails
([Float division](language.md#float-division)). MySQL projects accept a static `Text` default for
`lag` and `lead` over a `VARCHAR` or `CHAR` column with `utf8mb4_0900_bin` and NO PAD.
The result width is the greater of the input's VARCHAR length and the
literal's UTF-8 byte length. Both must be at most 512. The logical value
bound uses the character count of the literal. Wider results can appear
as BLOB through a derived table and stay blocked with PIE-B1003.

MySQL projects also support `Int %` over two `BIGINT` fields and `Float %` over two `DOUBLE` fields
in the `0.1.12` (Phase77 S15) cell that the [language page](language.md)
states, where a zero divisor returns NULL, and `Int /` of an `Int` literal
over a field or of a field over a literal of 2 or more in the `0.1.12`
(Phase77 R08) cell that it states, as `(l DIV r)`; a field's storage,
declared `int_range` or `value_domain` premise proves nothing there.
Nonliteral Text defaults remain refused.

`check --project` also accepts the following forms, which
`emit-sql --project` reports BLOCKED on both dialects whatever the contract
declares:

- a comparison of a `Float` with an `Int` (`price > 1`; write `price > 1.0`)
  or of a `Decimal` value with a literal (`amount > 1.5`);
- `Decimal` division outside a SELECT item (below);
- a nonliteral `Text` default of `lag` or `lead` (a header parameter or field);
- `Int` arithmetic whose result is not proved to fit a signed 64-bit integer,
  on PostgreSQL only where its range lies wholly outside signed 64 bits.
  The proof uses the storage type, not the declared `int_range`. On
  PostgreSQL an operation on `pg_int2`/`pg_int4` operands whose result may
  leave that type is computed in `bigint` (`CAST(x AS pg_catalog.int8)` on its
  first operand), so `id + id`, `id * id`, `-id` and `abs(id)` over `pg_int4`
  are admitted, as they are over `my_int`, and `qty + 1` over `pg_int8` is
  admitted with the checked `bigint` rule above, while `qty + 1` over
  `my_bigint` is BLOCKED with `PIE-B1002`.

Projects search with the [native regular expressions](language.md#expressions)
of PostgreSQL, MySQL and DuckDB. PostgreSQL and MySQL require two
`Text` operands with compatible text domains. SQLite blocks `matches`
with PIE-B1003 `expression_not_admitted`.

Projects keep these numeric restrictions on all targets.

- `round(value, digits)` of a `Float`, such as `round(level, 2)` or
  `round(avg(level), 2)`, fails `check` with `PIE-S2104` (`Invalid arguments
  for function round: ...`), in a single file too.
- A SELECT item that reads a `Decimal` quotient, such as `half = amount / 2`
  or `ok = amount / 2 > 1`, fails `check --project` with the bare
  `PIE-S2333`, as the quotient has no type. One elsewhere passes
  `check --project` and is BLOCKED, such as one in a `where` test,
  `where amount / 2 > 1`, with `PIE-B1003`: `expression_evidence_missing`
  on PostgreSQL and MySQL and `query_shape_not_admitted` on DuckDB.
- A grouped or whole-relation `avg` of a `Decimal` passes `check --project`
  and is BLOCKED: `PIE-B1004` `decimal_aggregate_range_proof_missing` on
  PostgreSQL and MySQL, `PIE-B1003` `aggregate_not_admitted` on
  DuckDB. In a window it is `PIE-B1004`
  `decimal_aggregate_range_proof_missing` on PostgreSQL. A MySQL Decimal
  `avg` window keeps `PIE-B1003`
  `window_aggregate_not_admitted`. DuckDB also refuses
  a Decimal `avg` window.
- SQLite has no `Decimal` field: its contracts have no `Decimal` storage,
  and a source with a `Decimal` field is BLOCKED with `PIE-B1003`
  `field_type_not_admitted` unless an earlier refusal of the
  [order](spec/sqlite-project-v1.md#compile-refusals) comes first.

In a single file PostgreSQL emits `matches(...)` as `~` and MySQL as
`REGEXP_LIKE`. Both emit `Decimal` division and `avg` as `/` and `AVG`.
SQLite refuses `matches(...)`, `/` of two `Int` values, `%` and a `Decimal`
field with `PIE-B1000`. DuckDB has no single file.

On MySQL `emit-sql --project` also reports BLOCKED the `Float` forms that
PostgreSQL emits (above): arithmetic and a sign on a `Float`
field (`price * 2.0`, `-price`) outside the
[E4 cell](language.md#mysql-float-arithmetic-cell) and
[E4B's cells](language.md#mysql-float-wider-cells), a `Float` window
`partition by` or `order by` key, and `group by`, `order by` and
`select distinct:` over a window `percent_rank` or `cume_dist` result. MySQL has no project `string_agg`.
A [project FULL JOIN](language.md#mysql-project-full-join) needs comparable
direct keys and excludes Float equality. MySQL also reports
BLOCKED `group by` over a `Float` outside the one-source forms that
[Float values](language.md#float-values) lists (since `0.1.12`),
a composite `select distinct:` key containing a `Float`, and a Float `==` or `!=` whose two operands both read rows (a JOIN
`on`, a WHERE comparison across inputs, a correlated
`any`/`exists`/scalar/capture predicate, or two fields of one row, such as
`price == cost` or `not (price != cost)`) outside the same-row, JOIN and
`not any(...)` forms that [Float values](language.md#float-values) lists,
and a Float `in`
or `not in`
literal list whose value and one of its options both read rows, such as
`price in (cost, 0.0)`, as each option stands for an `==` with the value,
and a Float `in` or `not in` read of a let with `capture` lines in a WHERE,
such as `where price in m`, as MySQL may flatten it into a semijoin
(since `0.1.12`; `0.1.11` emitted it);
PostgreSQL emits them. A comparison with a literal or a header parameter
(`price == 0.0`, `price == p`), a literal list whose value reads no row or
whose options read none (`0.0 in (price, cost)`, `price in (0.0, -0.0)`)
and every ordering inequality (`price < cost`) emit on both
dialects. On MySQL 8.4.12, DISTINCT, GROUP BY and UNION DISTINCT kept
`-0.0` and `0.0` apart beside a `VARCHAR(1000)` or wider key, INTERSECT and
EXCEPT compared them as different values, and a semijoin forced to
materialize over such a key returned outer rows twice. Narrow keys and every
JOIN tried matched `-0.0` with `0.0`, but Pietto does not choose MySQL's
plan, and MySQL's parser turns `NOT (x <> y)` into `x = y`. So a Float
[set](language.md#mysql-float-sets) is emitted as groups by `x + 0e0`, one key
for both zeros. A relation `order by` over a `Float` is emitted on both dialects: MySQL's sort key writes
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

### Queries for what a project refuses

The hint of a blocker names the way past a refused JOIN or form. This section
writes these ways out. Each keeps the rows of the query as it was written, with
their duplicates, and emits on PostgreSQL and on MySQL unless it says
otherwise. In a query with header parameters the helper queries are `let`
blocks, since no table or other query reads its parameters, and
[what no `let` block holds](#what-no-let-block-holds) goes before them. On MySQL
a `sum(qty)` of an `Int` that then reads an earlier query is written
[`sum(qty * 1)`](language.md#mysql-project-sumint-forms).

#### What no `let` block holds

No `let` block holds `any(...)`, an asof JOIN, an Unnest or a `let` with
`capture` lines, and a query with `any(...)` or an asof JOIN has no `let` block.
An earlier query takes these, with the JOINs before them, and selects what they
give, such as `found = exists seen`. The query with the header parameters, or a
`let` block of it, reads that query. What reads a parameter, or a column of a
JOIN or a block that reads one, becomes a JOIN in a block:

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
    select customer_id, placed, found = exists seen

# The rows of `from orders` with `left join c on orders.customer_id == c.id and
# c.level > low` and `where exists seen and coalesce(c.level, low) > 3`.
query seen_by_level(low: Int):
    let joined_rows:
        from seen_orders
        let c = customers
        left join c on seen_orders.customer_id == c.id and c.level > low
        select placed = seen_orders.placed, found = seen_orders.found, level = c.level
    from joined_rows
    where found and coalesce(level, low) > 3
    select placed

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

- An INNER or LEFT JOIN on a parameter that stands before them can follow them,
  as `c` does here. After a RIGHT or FULL JOIN on one they become JOINs too.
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
  the block, as does a `let` that `collect` reads, and
  [a LEFT JOIN](#a-form-beside-a-join) brings the input of either back there.

#### A FULL JOIN as a union all

A FULL JOIN gives the rows of the LEFT JOIN on its condition and the rows of the
joined side that have no match. A `union all` takes no Date or UUID column, so
these queries pair the unique keys of the two sides and then join each side
back:

```pietto PIE-S2334 PIE-S2334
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
    left join c on orders.customer_id == c.id
    select order_id = orders.id, customer_id = c.id

table unmatched:
    from customers
    let o = orders
    left join o on o.customer_id == customers.id
    where o.id is None
    select order_id = o.id, customer_id = customers.id

table pairs:
    union all matched, unmatched

# The rows of `from orders` with `full join c on orders.customer_id == c.id`.
query orders_and_customers:
    from pairs
    let o = orders
    let c = customers
    left join o on pairs.order_id == o.id
    left join c on pairs.customer_id == c.id
    select placed = o.placed, joined = c.joined
```

- Where the statement reads no Date or UUID column, `matched` and `unmatched`
  can select the columns themselves, and nothing is joined back.
- `where o.id is None` needs a column that is never `None` in a match. A side
  without one takes a constant, such as `one = 1`, from an earlier query.
- A side that is joined back needs a unique key that is no Date or UUID. For
  another side, an earlier query numbers the rows, with `row_number()` ordered
  by all its columns, on MySQL by those other than Float. MySQL reads such a
  query only once, so there such a side cannot be joined back.
- An aggregate reads the joined rows from one more query. So do both parts of a
  second FULL JOIN. That query selects the two keys and a constant, and no row
  needs a number.
- A scalar call, list, chain, conditional or cast in the condition goes into the
  LEFT JOINs [as below](#a-form-beside-a-join).
- A test over one side needs no `union all`: with `k = id if region == 3 else
  None` in a query over that side, `full join` matches `k`. On PostgreSQL that
  FULL JOIN is refused in turn where the statement reads a Date, Timestamp or
  UUID column through a JOIN. On MySQL, where a header parameter puts `k` in a
  `let` block and JOINs make the rows of that block, the FULL JOIN reads one more
  block, which only selects the columns of the first.
- No query of a project compares two types, Decimals of two precisions or
  scales, such as `amount > 1.5`, or, on MySQL, two Float fields. On PostgreSQL a
  header parameter of the field's type can stand for that literal in `k`.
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

After the last JOIN `any(...)` reads no header parameter, no earlier query has
the parameter, and a query with a `let` block takes no `any(...)`. The filter
becomes a JOIN in a `let` block, and so does a filter that reads a column of a
JOIN on a parameter:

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
  Rows without one are numbered first, as above, but not on MySQL before a FULL
  JOIN, which reads each side twice.
- MySQL takes no Float column beside another column in `distinct`. There
  `qualify row_number() window(partition by id order by id) == 1` stands in its
  place.
- For `not any(...)` the test for `None` needs a column that is never `None` in
  a match, as above.

#### A form beside a JOIN

A project statement with a JOIN admits a scalar call, an in-list, a chained
comparison, a conditional or a cast directly in a SELECT item. In another place:

- Outside a FULL JOIN `on`, comparisons in parentheses can replace three forms
  where they stand. `a <= b <= c` is `(a <= b and b <= c)`. `x in (1, 2)` is
  `(x == 1 or x == 2)`, and `x not in (1, 2)` is `(x != 1 and x != 2)`.
  `same_value(a, b)` is `(a is None and b is None or a is not None and b is not
  None and a == b)`. The ways below serve the other forms, a list with a `None`
  item or with 100 items or more, and a form that reads a relation, such as
  `scalar one.h`, which the comparisons would read twice.
- In a JOIN `on` or a filter before a JOIN, the form becomes a column of a query
  that is read in place of its input. For a form over the rows of earlier JOINs
  that query makes those JOINs, and this one reads it with `from`.
- A form over both sides of a LEFT JOIN becomes a column of their INNER JOIN on
  the rest of the condition, such as `hits` below, with the unique key of the
  left side. On MySQL that side needs one, since a query that numbers its rows is
  read only once there. For a RIGHT JOIN exchange the sides. For an INNER JOIN,
  test the column in the `where` of a query that reads the joined rows. A filter
  becomes a JOIN with the distinct keys of the rows of `hits` whose column is
  true.
- For a form in a `where` or a row `let`, an earlier query selects the joined
  rows and the columns that the form reads. The query that reads it has the form
  and every later clause. For `qualify` the earlier query selects the window
  too, and the form stands in the `where` of the later one.
- An aggregate takes a scalar call. Another form there becomes a column of an
  earlier query.
- What a `let` with `capture` lines gives becomes a column of the earlier query
  too, such as `found = exists seen`, since no such `let` captures the rows of a
  JOIN. In a query with header parameters see
  [what no `let` block holds](#what-no-let-block-holds).
- A query selects a nested field of an earlier one only beside a JOIN, and
  `collect` reads a `let` that captures an input of the query itself. Beside
  either, the form becomes a column of the joined rows, such as
  `ok = lower(c.name) == "ann"`, with the unique key of that input. The query
  that reads them has `where ok` and a LEFT JOIN that brings the input back on
  the key. A form over a window is a column of one query more.
- Some types pass in no query of a project: Decimals of two precisions or scales
  in one form, and Dates in a list with a `None` item. A single file emits them,
  unless the source uses a form that it refuses, such as an imported name, a
  header parameter or a set operation.

```pietto
shape Order:
    id: Int
    customer_id: Int | None
    qty: Int
    bonus: Int | None
    placed: Timestamp
    order_key = unique(id)

shape Customer:
    id: Int
    name: Text
    vip: Bool
    customer_key = unique(id)

source orders: Order = postgres.table("shop.orders")

source customers: Customer = postgres.table("shop.customers")

table hits:
    from orders
    let c = customers
    inner join c on orders.customer_id == c.id
    select order_id = orders.id, name = c.name, ok = (orders.qty if c.vip else orders.bonus) == 3

# The rows of `from orders` with `left join c on orders.customer_id == c.id
# and (orders.qty if c.vip else orders.bonus) == 3`.
query orders_with_hits:
    from orders
    let h = hits
    left join h on h.order_id == orders.id and h.ok
    select placed = orders.placed, name = h.name
```

## Installing a release

Use the [version-pinned installation commands](../README.md#install) in
a virtual environment. The [four 0.2.7 wheels](releases/0.2.7.md#artifact-verification)
range from 36.7 to 44.1 MB (35 to 42 MiB). On Linux x86-64 the unpacked
installation occupies about 111 MiB, including the native engine even
for compiler-only use. A platform without a matching wheel may otherwise
resolve to 0.2.3. Check the [platform matrix](spec/support-matrix-v1.md#interpreters-and-platforms).

For an optional extra, put its name in brackets
before the version pin, for example `pietto[arrow]==0.2.7`.
Since `0.2.0` the extras
include the five `interop-*` extras of [Python interoperability](interop.md#installing),
each installed beside `arrow`, as in `pip install "pietto[arrow,interop-pandas]==0.2.7"`,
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
`pip install --no-index pietto-0.2.7-cp313-abi3-manylinux_2_28_x86_64.whl`.
An extra also needs its pinned
packages: download them with the wheel on a machine that reaches PyPI, for
the target's platform and interpreter, and install from that directory on
the target:

```bash
pip download "pietto[arrow]==0.2.7" --only-binary=:all: --python-version 3.13 \
    --implementation cp --platform manylinux_2_28_x86_64 \
    --platform manylinux_2_17_x86_64 -d wheelhouse
pip install --no-index --find-links wheelhouse "pietto[arrow]==0.2.7"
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

[Upgrading](upgrading.md) lists what changes from `0.2.2` to `0.2.7`, each
item with the release that made it.
Version `0.2.7` rejects bundles and saved jobs produced by `0.2.6` or earlier
by code identity; Pietto neither migrates nor rewrites those bytes, so retained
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
A generic LSP client is also available as
[editor diagnostics](editor-lsp.md#vs-code-with-a-generic-lsp-client)
describes. The historical extension `0.1.0` accepted only the `0.1.2` wheel
or its baseline fingerprint and refuses `0.1.10`.

`0.1.11` changed compiled version marks once, from
`(7, 1, 7, 1)` to `(8, 1, 8, 1)`, and `0.1.12`, `0.2.0`, `0.2.1`, `0.2.2`,
`0.2.3`, `0.2.4`, `0.2.5`, `0.2.6` and `0.2.7` keep them. Keep an exact `pietto==0.2.6`
environment for retained `0.2.6` bundles and saved jobs. The new environment refuses incompatible
records with a typed
failure and does not migrate or rewrite them. Recompile from original
source, contracts and parameters to create new records in that environment.
Reading saved results is a separate operation under their own format,
code-identity and trust contract; recompiling does not convert result bytes.
Running again is a separate database execution against its then-current
state, not an effect of recompilation.

## Optional Arrow dependency

From `0.2.4` the core distribution depends on no other distribution: its
native extension holds the parser that `0.2.3` ran on
`antlr4-python3-runtime==4.13.2`.
The public selector `pietto[arrow]` adds exactly `pyarrow==26.0.1` (the
published `0.1.10` adds `26.0.0`); it changes
available dependencies, not the public Python API or CLI. Phase67 result
modules remain private under `pietto._project`; Phase69 exposes the three
execution routes and saved-result APIs under `pietto.execution`, whose
[guide](execution.md) states which of its names stay alpha. The package's `requires-python`
is `>=3.13` from `0.2.4` (SW-28; `0.2.3`: `>=3.12`). Its versioned GitHub pre-release and PyPI listing determine
distribution availability.
The extra matrix is CPython 3.13 on Linux x86-64: the published `0.1.10`
was verified with PyArrow 26.0.0, and the CI Arrow compatibility jobs check
this checkout's PyArrow 26.0.1.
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
