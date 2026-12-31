# Pietto Project CLI And JSON Schema Version 2 Design

## Status

This document defines the CLI and machine-readable result contract for explicit
Pietto project checking. `pietto check --project ROOT` loads the selected
`pietto.toml` without upward discovery and can emit JSON schema version 2.
Single-file CLI JSON version 1 remains a separate compatibility contract.

The `schema_version` inside `pietto.toml` selects the project model.
Projects with [configuration version 1, 2 or 4](../project-package.md#schema-compatibility)
all use the same [v2 check result](#check-result) for `check --project --format json`.
Other project commands identify their JSON by `format`.

| Need | Command and result |
| --- | --- |
| Inspect relation columns | [`explain --project`](project-relation-columns-v1.md) |
| Check whether one query can emit SQL | [`capabilities --project`](capability-report-v1.md) for explicit modules on every project target |
| Inspect paths, types and measure grains | [`describe --project`](semantic-catalog-v1.md) |
| Ask for measures without declaring a query | [`emit-sql --project --request`](request-v1.md) |
| Obtain SQL for tables and queries | [`emit-sql --project`](#emit-sql-result) or [`--all`](#project-invocation) |
| Review DML and DDL for one block | [`emit-change --project`](cli-json-v1.md#emit-change) |

The current source language is documented in [Language](../language.md).
Modern source spelling does not alter JSON v2 keys, field meanings or schema
selection: JSON keeps its own `null`, `true` and `false`, and the retired
`pietto NUMBER` source header line (PIE-P1000) never selected one. Schema
version 2 here names the project result contract, not a language-version
switch. The phase-labelled
compatibility baseline below remains a historical record of that contract.

## Goals

The project interface must:

- require an explicit project invocation;
- preserve every current single-file command;
- preserve the existing exit-code classes;
- provide one complete machine-readable project result;
- use stable project-relative paths;
- represent project inputs, cross-file diagnostics, and artifact source
  identity;
- prevent partial project SQL from being reported or written after compiler
  errors;
- keep handled JSON output separate from human-readable text.

## Single-file Compatibility Baseline

The currently supported forms remain:

```bash
pietto check file.pietto
pietto check file.pietto --format json
pietto check file.pietto --format=json
pietto emit-sql file.pietto --dialect postgres
pietto emit-sql file.pietto --dialect postgres --output out.sql
pietto emit-sql file.pietto --dialect postgres --format json
pietto emit-sql file.pietto --dialect postgres --format=json
pietto emit-sql file.pietto --dialect postgres --format json --output out.sql
```

Their compatibility rules are:

- the positional `path` identifies exactly one Pietto source file;
- a positional directory is not interpreted as a project;
- the CLI does not search parent directories for configuration;
- single-file JSON continues to use `schema_version: 1`;
- current text formatting, stream routing, exit codes, output writes, and
  compiler-stage boundaries remain unchanged.

Later changes to these single-file forms are documented in
[CLI JSON v1](cli-json-v1.md) for the CLI and in the
[diagnostic code specification](diagnostics.md) for diagnostic wording. The
CLI changes include argparse-style `--format` resolution (the last value
wins and any invalid value is an argparse error, abbreviations of `--format`
count, and `--` ends option parsing), argparse-style detection of
`--project` and its abbreviations for `check`, fixed English
reasons with errno codes for handled file errors, and `--output` rules that
refuse zero SQL artifacts, write LF line endings on every platform, report a
regular-file or uninspectable output parent as `output_write` after
compilation, and report an unreadable input as `file_read`. A closed or
unwritable stdout exits `2` without a traceback, the line ends that the CLI
itself writes to stdout are LF on every platform (`fmt` and `migrate` keep
the source's) while stderr keeps the platform's newline, and text
output writes C1, separator, and bidi controls as `\uNNNN` escapes; project
mode follows these rules too.
In both modes `--output` refuses as `output_write` an existing
regular output file the user may not write, outside Windows an existing output
that belongs to another user than a non-root caller or, where the user
namespace leaves some user id unmapped, whose owner is shown as the kernel's
overflow id, and an output whose state cannot be read for a reason other than
being absent; it creates a new output file with the mode
`open(output, "w")` gives (`0o666` less the umask, or what a default ACL of the
directory grants), and keeps a replaced regular file's read, write, and
execute permission bits only on Linux when both files have the same owner and
group, neither of which is shown as the overflow id where the namespace leaves
such ids unmapped, and are shown to carry no ACL, otherwise at most its owner
bits; a replacement never takes the replaced
file's own ACL, only the one its directory gives new files.

Phase 8 adds no command or option to this baseline.

## Project Invocation

To check a project, inspect columns or generate query SQL, use these forms.

```bash
pietto check --project ROOT
[--set NAME=VALUE]
pietto check --project ROOT --format json
[--set NAME=VALUE]
pietto explain --project ROOT
[--set NAME=VALUE]
pietto explain --project ROOT --format json
[--set NAME=VALUE]
pietto emit-sql --project ROOT --module LOGICAL_MODULE --kind {table,query,check} \
    --name NAME --dialect {postgres,mysql,duckdb,sqlite,snowflake,bigquery,trino,redshift} --emission-contract FILE \
    [--literal-policy {preserve,bind-safe}] [--rewrite-rules {off,v1,v2}] \
    [--index-advice] [--statistics JSON] \
    [--set NAME=VALUE] [--format {text,json}] [--output FILE]
pietto emit-sql --project ROOT --all --dialect {postgres,mysql,duckdb,sqlite,snowflake,bigquery,trino,redshift} \
    --emission-contract FILE [--module LOGICAL_MODULE] [--kind {table,query,check}] \
    [--name NAME] [--literal-policy {preserve,bind-safe}] [--rewrite-rules {off,v1,v2}] \
    [--set NAME=VALUE] [--format {text,json}] [--output DIR]
pietto emit-sql --project ROOT --request FILE|- --dialect {postgres,mysql,duckdb,sqlite,snowflake,bigquery,trino,redshift} \
    --emission-contract FILE [--literal-policy {preserve,bind-safe}] \
    [--rewrite-rules {off,v1,v2}] [--set NAME=VALUE] [--format {text,json}] [--output FILE]
```

The argument rules are:

- `--project ROOT` explicitly selects project mode;
- `--project ROOT` and the positional single-file `path` are mutually
  exclusive;
- omitting both is a usage error for `check` and `emit-sql`;
- `--set NAME=VALUE`, repeatable, changes one top-level constant of the
  project for the run ([Constants in projects](../language.md#constants-in-projects)).
  A value without `=` and a name given twice are errors of the arguments:
  argparse-style text on stderr for `check` and `explain`, and a `usage` CLI
  error in the selected format for project `emit-sql`. After the modules are
  read, a name that no module of the project declares (`--set NAME: no
  top-level constant NAME is declared`), a name that several declare (`--set
  NAME: constant NAME is declared by A and B; give each constant to set a name
  of its own`) and a value that is not a literal of the constant's type (`--set
  NAME: constant NAME has type TYPE; write FORM`) are a `usage` CLI error with
  `path` null, in either format, with exit `2` and no diagnostics;
- `--check-mode` is single-file only. Together with `--project ROOT` it is a
  usage error with exit `2`, reported the same way as a positional `path`
  together with `--project ROOT`: `check` and `explain` write argparse-style
  text to stderr even with `--format json`, and `emit-sql` reports an
  unrecognized argument;
- [`--index-advice` and `--statistics JSON`](index-advice-v1.md) are alpha
  options for one named table or query. Advice requires PostgreSQL or MySQL
  and JSON output. Statistics require MySQL with `v2` and `preserve`.
- `--rewrite-rules {off,v1,v2}`, default `v2`, is an option of `emit-sql`
  ([rewrite rules](../language.md#rewrite-rules)). `v2` changes the SQL text of
  a VERIFIED statement that computes more than its result needs, `off` turns
  these rules off and
  [no other form](../language.md#forms-that-hold-under-every-value),
  a VERIFIED result's text output with `v1` gains the line
  `rewrite_rules: v1` after its `literal_policy:` line, no JSON document
  gains a member, and a MySQL, DuckDB or SQLite emission with
  `v1` is BLOCKED with PIE-B1003 `rewrite_rules_not_admitted`. A single file
  takes `off` and `v2`;
- a directory supplied as positional `path` remains a single-file input error,
  not an implicit project request;
- project mode performs no parent-directory discovery;
- `ROOT` must contain the required `pietto.toml`;
- there is no configless project mode and no separate `--config` option;
- current `--format`, `--dialect`, and `--output` spellings retain their
  command-local meaning.

Project `emit-sql` is not a JSON v2 command. D66.13 superseded the earlier
unimplemented proposal of a postgres-only whole-project emit envelope with a
`project.default_dialect` fallback: `--dialect` and `--emission-contract` stay
explicit. [`--request`](request-v1.md#the-result) supplies a query in place
of the declaration selectors and identifies its owner by request path and
model. Without `--request` or `--all`, the command selects exactly one owner
and emits the `pietto.sql-emission.v1` artifact documented in the
[Slice13 contract](phase66-slice13-project-emit-sql-cli-explicit-contract-atomic-output-v1.md),
or the `pietto.sql-emission.v2` document of a VERIFIED query with header
parameters ([below](#emit-sql-result)), or with `--kind check` the
[`pietto.check-emission.v1`](cli-json-v1.md#check-emission-document) document
of a VERIFIED [data rule](../language.md#data-rules-of-a-project), whose name is
unique in its module, or of the
[rules that a table or query relies on](../language.md#the-rules-that-a-query-relies-on),
whose owner keeps its own kind. With `--all`, optional selectors form
an exact AND filter over the module-level table and query owners, exported
or not and never a relation `let`, in project
authority order, and then over the data rules, in module order and in each
module in [catalog order](../language.md#data-rules): with `--kind check` every
rule of the root package's modules, or those of the module that `--module`
names, a dependency's module included, and where `--name` is no rule of them, the
rules that each table or query of that name relies on; without `--kind` only the checks that the
root package's modules declare. JSON stdout emits `pietto.sql-emission.batch.v1`:
`{format, status, items, failure}`, where each item is `{owner, path, document}`,
an `owner` of the kind `check` for a data rule, and `document`
is the complete unmodified single-owner document. `failure` is null for
normal per-owner completion; a preparation or selector error, such as a parse
or semantic error in any selected module or a contract of another target, has no
items and
carries that complete single-owner failure document. An output error also has
no items and carries its single-owner failure document. The batch exit is
0 only when every item is VERIFIED, 1 when one or more is BLOCKED and none is
INPUT_REJECTED, and 2 for any INPUT_REJECTED. Its exit codes follow the same
classes as below. Text mode instead concatenates the existing per-item text
presentations onto their usual stdout or stderr streams; a global failure uses
the existing failure presentation. Directory artifacts and manifest remain JSON.

The full canonical batch JSON, including its UTF-8 envelope and final newline,
is measured against a 64 MiB limit even when text presentation is selected,
and when directory output is requested.
Exceeding it returns INPUT_REJECTED, exit 2, empty `items` and the
`batch_output_limit` CLI error; no output directory is created. Narrow the exact
selectors to reduce the batch. Existing per-item limits are unchanged. This is
an output-byte limit, not a process-memory limit.

In batch mode `--output DIR` writes on Windows
and on Linux filesystems that support pinned directory descriptors and atomic
no-replace installation. Other platforms, macOS among them, return
INPUT_REJECTED / exit 2 with
`batch_output_platform` before creating DIR; batch stdout remains available.
DIR must be a new, non-symlink path. The
command creates it exclusively only when every item is VERIFIED, writes each `artifacts/000000.json` item with
the same bytes as its single-owner serializer, and writes `manifest.json` last
with the canonical batch JSON document, identical to stdout when JSON format
is selected. Input and directory identities are checked before manifest
installation, which is the completion point. No item failure creates DIR.
Failure cleanup removes only still-owned paths; ambiguous replacements or an
interrupted process can leave a directory without `manifest.json`, which
consumers must treat as incomplete. Existing output paths are never replaced.
The command does not promise whole-directory atomic visibility or power-loss
durability; a subsequent stdout failure does not roll back a completed directory.

On Linux every directory is pinned by its descriptor. On Windows the command
writes by path. It creates each directory, DIR and `DIR/artifacts`, with a
protected access list that admits only its owner, SYSTEM and Administrators
(what `os.mkdir(path, 0o700)` sets there from CPython 3.12.4), not the access
that DIR's parent passes on. It holds both open without delete sharing, so
that neither can be renamed or removed while it writes; it refuses either one
when it is a reparse point, such as a junction, and checks both against their
paths before each step. It creates each file exclusively under a temporary
`.pietto-*.tmp` name beside its final name, checks that file's identity and
bytes again just before it renames it there, which fails rather than replace
an existing name, and checks the identity of the installed name after the
rename; an interrupted run can also leave such a file. On failure it removes a
file only while its identity is its own and a directory only through a handle
whose identity it has checked. DIR's ancestors are resolved by path, and so is
DIR between its creation and the moment the command holds it: someone who can
delete entries in DIR's parent can move the output elsewhere in that interval,
though no existing file is ever replaced. The access list does not keep out
the owner's other processes or Administrators; a file that they change fails
the command, except within the short interval between a check and the rename
or after the manifest is installed. On a volume that keeps no access lists,
such as FAT32 or exFAT, the directories get none, so every local user can
change files in DIR in the same way. Windows output
failures use the existing kinds: `output_path` for an existing or linked DIR
or a missing parent, and `output_write` for any failure while writing,
including a reparse point and a changed identity.

Project `explain` is not a JSON v2 command either. For every project it
writes the [relation columns document](project-relation-columns-v1.md)
(`pietto.project-relation-columns.v1`), whose diagnostic and CLI error
objects are the ones below: the relations of a `schema_version = 2` project
or of a `schema_version = 4` root package, and for a configuration that does
not load or schema versions 1 and 3 a failure with the errors that
`check --project` reports (schema version 1 with a `config_schema` error of
its own). Through `0.2.4` a schema 4 root and those failures got the retired
Project Explain Artifact v1 (`pietto.project-explain.v1`) instead.
`check --project` reads schema versions 1, 2 and 4, and
`emit-sql --project` reads schema versions 2 and 4; see
[Schema compatibility](../project-package.md#schema-compatibility) and
[Laying out a package-root project](../project-package.md#laying-out-a-package-root-project).
On a `schema_version = 4` package root (from `0.2.5`)
both commands compile the whole package tree as explicit modules, with no new
member: `inputs` lists every module of every package once, by its
project-relative path (the package directory, `/`, its asset path), in that
path's code-point order, and every diagnostic and related location uses that
path. When the package tree cannot be loaded, the check reports the
`cli_errors` of that step only, with `inputs: []`, no diagnostics and exit 2,
and `explain --project` reports the same errors: a stale pin is
`project_resource`, a module over the size limit or not valid UTF-8 is
`source_read`, and a dependency cycle or conflict is `project_path`.
Once the pin, graph, refusal and collision steps pass, the check lists every
module that is not valid UTF-8, across packages, in path order. Three more
refusals are `project_path` naming the occurrences: two packages' modules at one path, one physical file listed
by two packages, and a dependency path that resolves to no valid project
path. Each `path` is project-relative: a malformed `version` or `sha256` of
`[package]` lies at `pietto.toml`; an error in a `[[dependencies]]` entry
that the structure check of the declaring manifest reports
(`Package manifest ...`) lies at that `pietto-package.toml`, or, for a path
that breaks the path policy, at the declaring package's directory joined to
the path as written; a malformed version or sha256 (`Package dependency ...`),
a path that escapes the project root or resolves to no valid project path,
that last refusal included, and a missing dependency directory lie at the
declaring package's directory joined to the path as written (such as
`app/../geo`); a located dependency that does not match its entry or its pin
at that dependency's `pietto-package.toml`; a cycle or conflict at the
declaring package's `pietto-package.toml`; two modules at one path, or
one physical file, at the later module's path; and a module's bytes failure
at the module's path; see
[Compiling a package-root project](../project-package.md#compiling-a-package-root-project).

The source-only `migrate PATH` command is separate from project invocation
and from JSON v1/v2. It emits a complete migrated source or a refusal with no
partial source; it does not introduce a project mode, command tag, output
metadata field or JSON envelope into this contract.
The `fmt` command is likewise outside this contract, `fmt --project ROOT`
included: it has no `--format json` mode and writes text only.
So is `fetch --project ROOT`, which places a project's missing dependency
packages and writes text only
([Fetching dependencies](../project-package.md#fetching-dependencies)).
So are `package pack` and, with `--project ROOT`, `package repin` and
`package update`, whose `--format json` is a document of its own
([Re-pinning edited packages](../project-package.md#re-pinning-edited-packages),
[Updating a dependency](../project-package.md#updating-a-dependency)).
So is `export-dbt`, which writes a dbt package and one line of text and has
no JSON mode ([dbt export](dbt-export-v1.md)).
[Cube export](cube-export-v1.md) likewise writes only a YAML document to
standard output on success.
The `capabilities` command has its own
[query capability report v1](capability-report-v1.md) JSON contract.
`emit-change --project ROOT --module PATH --name NAME --dialect DIALECT`
checks a project of schema version 1 or 2, selects one file-local block and
writes a [change report](cli-json-v1.md#emit-change). No change appears in
`emit-sql --all`. Neither command applies a change to a database.

The [alpha surfaces](compatibility-policy-v1.md#alpha-surfaces) include
`fetch`, `package`, `export-dbt`, `export-cube`, `--rewrite-rules` and `--session`.

### Project emission sessions

In Pietto 0.2.10, use `--session` once with `emit-sql --project ROOT --format json` to
compile repeatedly in one process. Keep the selector, `--all` or
`--request FILE` and all other arguments fixed. Leave out `--output`
and `--request -`. For example, from the repository root run

```sh
printf 'compile\ncompile\n' | pietto emit-sql --project examples/projects/postgres \
    --all --dialect postgres --emission-contract contract.json --format json --session
```

Write exactly `compile` followed by LF or CRLF to standard input.
The process reads current inputs, including a request file if supplied,
and flushes one ordinary JSON document followed by LF before reading the
next line. Inspect the status in each document. A blocked or rejected
compilation leaves the session available for a correction. EOF between
requests ends the session with exit 0. A different or unterminated line
ends it with exit 2 and a diagnostic on standard error.

The session follows the [Python session's reuse rules](python-compile-api-v1.md#incremental-parsing).
It keeps no on-disk state. Run a new command to change arguments.
Without `--session` each invocation retains the usual exit codes below.

## Exit Codes

Project mode preserves the existing process exit-code classes:

| Exit | Meaning |
|---:|---|
| `0` | Successful command, including warning-only or info-only diagnostics |
| `1` | Parser, semantic, IR, or backend error diagnostics |
| `2` | Usage, configuration, root, path, source-read, dialect, output, or standard-output error |

Examples:

| Condition | Exit |
|---|---:|
| Valid project with no errors | `0` |
| Warning-only project diagnostics | `0` |
| Invalid or inaccessible project root | `2` |
| Missing, unreadable, malformed, or schema-invalid config | `2` |
| Invalid or escaping include/exclude pattern | `2` |
| Source file cannot be read or decoded | `2` |
| Parser error in a selected source | `1` |
| Cross-file duplicate symbol or cycle | `1` |
| IR or backend diagnostic error | `1` |
| Output path protection or write failure | `2` |
| Standard output closed or not writable | `2` |

The JSON Boolean `ok` remains separate from the process exit code.

## Text Output

Project text output separates diagnostics from artifacts.

- handled compiler and CLI diagnostics are human-readable records;
- project source diagnostics use normalized project-relative paths;
- configuration diagnostics and errors identify `pietto.toml`;
- root errors may use the invocation path because no project-relative root is
  available yet;
- canonical absolute paths are not exposed unless needed to explain a
  root-level filesystem failure;
- handled failures do not expose Python tracebacks;
- text escapes control characters in the paths and messages it prints, and
  C1, separator, and bidi controls become `\uNNNN`, as described in
  [CLI JSON v1](cli-json-v1.md#security-and-presentation);
- SQL artifacts remain raw generated data, not terminal-escaped diagnostic
  text;
- project SQL artifacts use deterministic project ordering.

For example, `pietto check --project .` on a successful one-file project
writes the following to stdout. Warnings go to stderr and keep exit 0.

```text
Project check OK: .
Files checked: 1
```

## JSON v1 Compatibility Boundary

JSON schema version 1 is exclusively the implemented single-file contract.
Its top-level `path` means one input file.

Project mode must not add or reinterpret v1 fields. The following would be
breaking v1 changes:

- changing `path` to mean a project root or directory;
- adding project root, configuration, or input-file collections;
- adding project-only CLI error kinds;
- adding related diagnostic locations;
- adding artifact source-file or module identity;
- changing artifact ordering to project traversal order;
- changing output metadata to project layout.

Project `check` therefore uses `schema_version: 2`. The single-file v1
contract remains in force.

## JSON v2 Stream Contract

Handled `check --project --format json` results and errors follow the
single-file stream rules.

- write exactly one complete JSON document to stdout;
- append exactly one trailing newline;
- write no human-readable prefix or suffix to stdout;
- leave stderr empty;
- use JSON escaping equivalent to Python's `json.dumps(..., ensure_ascii=True)`;
- preserve raw structured values rather than text presentation escaping;
- expose no Python traceback or internal exception object;
- follow the CLI JSON v1
  [stdout-failure rule](cli-json-v1.md#stream-and-encoding-contract) when
  stdout is closed or cannot be written, exiting `2`.

Argument parsing can fail before a project check runs. For example, combining
`--project` with a positional path gives exit 2, usage on stderr
and empty stdout even with `--format json`. A project loading error after
parsing gives exit 2 and a JSON document with `cli_errors`.

## Common JSON v2 Fields

`check --project`, the only JSON v2 command, uses:

- `schema_version`;
- `command`;
- `mode`;
- `ok`;
- `project`;
- `inputs`;
- `diagnostics`;
- `cli_errors`;
- `result` (see [Check Result](#check-result)).

All documented top-level keys are present in every result for that command.
Object member order and insignificant whitespace are not protocol guarantees.
Array ordering is significant where this document defines deterministic
producer order.

## Project Object

The `project` object has:

```json
{
  "root": ".",
  "config_path": "pietto.toml"
}
```

| Field | Type | Rules |
|---|---|---|
| `root` | string or null | `"."` after the explicit project root is established; `null` when root establishment fails |
| `config_path` | string or null | `"pietto.toml"` after the root is established; `null` when no config path can be attributed |

The logical root `"."` means paths in the result are relative to the selected
project root. It avoids leaking a canonical absolute path and keeps results
reproducible across machines.

For a root failure, `project.root` and the `project_root` CLI error's `path`
are both `null`: the message names the failure, and the invocation spelling,
which may be a host path, is not echoed.

## Check Result

For example, checking one valid module produces this document.

```json
{
  "schema_version": 2,
  "command": "check",
  "mode": "project",
  "ok": true,
  "project": {
    "root": ".",
    "config_path": "pietto.toml"
  },
  "inputs": [
    {
      "path": "models/users.pietto",
      "kind": "source",
      "status": "parsed"
    }
  ],
  "diagnostics": [],
  "cli_errors": [],
  "result": {
    "check": {
      "files_total": 1,
      "files_ok": 1,
      "files_with_errors": 0
    }
  }
}
```

`result.check` counts the selected inputs:

| Field | Type | Rules |
|---|---|---|
| `files_total` | integer | Number of `inputs` |
| `files_with_errors` | integer | Inputs whose `status` is `"error"` or whose path is the primary `location.path` of at least one `"error"` diagnostic, parse or semantic. Related locations and diagnostics without a path count no input. |
| `files_ok` | integer | `files_total - files_with_errors` |

A file can be `parsed` and still count in `files_with_errors`: a semantic
error located in it counts it. When no file set exists, all three are `0`.

`check` performs project parsing and semantic analysis only as a public
contract. For `EXPLICIT_MODULES`, the implementation may privately construct
the already-published Phase-61/62 Project IR and JOIN verification solely as
prerequisites for the completed semantic result. Those prerequisites are not a
public Project IR result and are never serialized or rendered. `check` does not
construct the later Phase-63 unary-tail Project IR and does not emit SQL.

The JSON contract remains diagnostics-only at this boundary. It exposes no
completion carrier, effective-output entry, owner/field identity, JOIN or
QUALIFY fact, Project IR plan/node/use/slot/coordinate/property, terminal
reason, or private diagnostic metadata.

## Emit-SQL Result

Pietto 0.2.10 adds [offline warehouse targets](warehouse-sql-v1.md).
Their verified documents have format `pietto.warehouse-sql.v1`. The
existing failure and batch envelopes apply. Use `query` or `table` for
a named selection and `preserve` for literals.

For PostgreSQL and MySQL, project `emit-sql` uses the closed
`pietto.sql-emission.v1` tagged union (`VERIFIED`, `INPUT_REJECTED`,
`BLOCKED`) introduced by the Phase66 route lock and delivered by the
[Slice13 contract](phase66-slice13-project-emit-sql-cli-explicit-contract-atomic-output-v1.md),
or the v2 document below; the `mode: "project"` JSON v2 envelope applies to
`check` only.

With [`--index-advice`](index-advice-v1.md) a verified emission gains
one top-level member `index_advice`. The ordinary document and failures
omit it. The optional MySQL lookup can add a `text_lookup_separator`
syntax range for the ` AND ` at the authored JOIN condition. Its operands
retain the original column references. Statistics alone add no JSON member.

For a [distinct table walk](../language.md#recursive-relation-lets),
and for one with `as distances` and a limit,
the PostgreSQL and MySQL documents identify the recursive CTE with
`recursive_with_bytes` (R23). The generated R22 set operation and
row-equivalence evidence use `kind: "recursive_union"`,
`quantifier: "distinct"` and two operands in seed, step order. The
ranges `walk_join`, `walk_input` and `walk_on` locate the recursive join.
Each component has its own `walk_scope`, `walk_vertex` and `walk_equal`
ranges for comparison with the previous vertex. A `walk_and` range joins
each adjacent pair of comparisons. Each edge source column keeps its
input reference. On PostgreSQL a `walk_collate` range holds the
` COLLATE "default"` of a text vertex, which gives way to the
collation of the edge source in a comparison.

With [`as distances`](../language.md#paths-and-distances) two
`walk_distance` ranges identify the preceding distance. The first
precedes `walk_increment` (` + 1`), and the second precedes `walk_bound`
(` < `) and the end of the steps in the join condition. With a limit
the seeds start at 0 and the end is the limit. With `distinct` a
recursive set operation without distances stands before this one. The
seeds then start at 1 less the number of its rows, which are the
reached vertices, and the end is 0. The query groups by the vertex
and takes the minimum distance, less the start.

DuckDB and SQLite use their own SQL documents. On all four targets a
distinct table walk exposes `vertex` for a scalar key or `vertex_1`
through `vertex_N` for a key of N components, plus `distance` when
requested. Bounded walks without `as distances` use ordinary joins and
`UNION ALL`. Their path columns have the corresponding component type
and can hold NULL after the end of a path.

The `diagnostics` of an emission document, of any of its formats, hold every
error, a warning inside a table or query only where the statement holds the SQL
of that relation, itself included, and a warning inside a data rule (a `check`
block, a `check` of a shape or a type's `ensure`) only where the document is
that rule's. Every other warning, such as one in a `def`, a derived field or
the configuration, stands in each document. So a document grows with its
statement and with those last warnings: a project with hundreds of them and
hundreds of statements can reach the `batch_output_limit` of `--all`, where
repairing the warnings, or a call for each statement, helps. With `--all` each
warning of the root package's tables and queries stands in the document of its
own relation at least; one inside a dependency's relation that no emitted
statement reads, or inside a rule whose document is not emitted, stands in
none, and `check --project` lists every diagnostic. A failure
that belongs to no statement, such as that of a selector, lists every one too.

[Detail words](diagnostics.md#detail-words) explains the words of a blocker's
`subject.detail`. A `BLOCKED` document lists each blocker once, at its first
position: a blocker equal to an earlier one in code, reason, subject, location
and related locations is not repeated. Each blocker additionally has a required
nonempty UTF-8 `suggestion` string, shared verbatim with its text `hint:`. The
owner approved this additive failure-document revision after 0.1.6: BLOCKED
bytes change and older strict readers must be upgraded. VERIFIED documents and
`cli_errors` gain no field. Existing v1/v2 format names, blocker codes,
subjects, locations, ordering and first-occurrence deduplication remain
unchanged. After `0.2.7`, a VERIFIED document of a run whose `--set` gave a
constant a value names it: the entry of the declaring module in
`request.sources` has a `constants` member, a list of `{"name", "value"}`
objects in name order, each value in one spelling (`1_000` is `1000`). No
other document has the member. A batch embeds the exact current single-owner document, including
these suggestions.

A generated requirement's `evidence` may end with
`{"overflow": "target_checked_signed64_narrowing"}`. It marks a PostgreSQL
`Int` result whose `int_range` the compiler did not prove statically: a
`sum(Int)` (kind `aggregate`, rule R13), written
`CAST(SUM(CAST(x AS pg_catalog.int8)) AS pg_catalog.int8)`, the same `sum`
over a window (kind `window_computation`, rule R14), written
`CAST(SUM(CAST(x AS pg_catalog.int8)) OVER (...) AS pg_catalog.int8)`, or a
sign, `+`,
`-`, `*` or `abs` over `bigint` operands (kind `arithmetic` or `scalar_call`,
rule R05) whose exact range leaves signed 64 bits, or a list `sum` over a
row's collected field (kind `list_operation`, rule R05, below). The column's
`int_range`
is then the part of that range inside signed 64 bits, and PostgreSQL's checked
`bigint` narrowing or operator refuses any other value with SQLSTATE 22003, so
the statement may fail while PostgreSQL plans or executes it and never returns
a wrong value; whether and when it fails depends on the execution plan. A consumer that requires a
statically proved range refuses a document with this evidence.

A PostgreSQL `Duration` column has the storage `{"kind": "pg_int8"}` and the domain
`{"kind": "duration", "unit": "microsecond"}`: from -999999999999999999 to
999999999999999999 microseconds. The marker also stands at each `Duration` that only the
[guard in the SQL](../language.md#duration-sql) holds to that range, with SQLSTATE 22P02
in place of 22003: a `sum(Duration)`, grouped or over a window, and a unit such as
`hours(n)`, a `+`, `-` or `*` (kind `scalar_call` or `arithmetic`, rule R05) whose exact
range leaves it. A MySQL one has the storage `{"kind": "my_signed_int"}` and the same
domain, and the marker at the same places, with
[error 1690](../language.md#duration-sql). A DuckDB
one has the storage `{"kind": "arrow_int64"}` and
the same domain, and [its own guards](duckdb-arrow-route-v1.md#durations). On SQLite the
storage is `{"kind": "sqlite_integer"}`, with the same domain. No marker stands at a
[quotient or an average](../language.md#duration-quotients) of one, whose range is proved; that a
zero divisor fails the statement, the SQL of the quotient says itself.

MySQL uses the same marker for checked signed arithmetic and guarded
integer sums. For example, with a full-range signed `BIGINT` field,
`sum(id + 1)` has separate overflow evidence for the addition and sum.
With an `INT` field the addition fits signed 64 bits, so only the sum
needs that evidence. An arithmetic range wholly outside signed 64 bits,
such as `9223372036854775807 + 1`, still blocks emission. See
[integer aggregates](../language.md#aggregates-and-grouping) for the
current rules.

The additive `ranges` roles for these PostgreSQL forms are
`expression_range` role `int8_widen`, and `syntax` roles `int8_widen_open`,
`int8_widen_close`, `aggregate_result_cast_open` and
`aggregate_result_cast_close`.

A MySQL sign, `+`, `-`, `*` or `abs` over `BIGINT` fields (kind `arithmetic` or
`scalar_call`, rule R05) whose exact range leaves signed 64 bits ends its
`evidence` with it, and each `sum` and conditional sum of an `Int` (kind
`aggregate`, rule R13) has the `evidence`
`[{"overflow": "target_checked_signed64_narrowing"}]`.
Their storage is `my_signed_int`, and an operation's `int_range` is the part
of its exact range inside signed 64 bits; MySQL's `BIGINT` operators raise
error 1690 (SQLSTATE 22003) outside it. The operation is usually written
uncast, as `(x + y)` or `ABS(x)`. MySQL 8.4.13 also reports 1690 for
`-4611686018427387904 * 2`, whose value is the least signed integer.
Where the operand ranges allow factors of opposite signs with magnitudes
`2^k` and `2^(63-k)` for 1 ≤ k ≤ 62, the SQL is
`(CAST(x AS DECIMAL(65, 0)) * y DIV 1)`. Both operands occur once.
An operand that depends on a parameter or slot uses the full signed range
for this choice so every binding keeps the same SQL template.
Its `binary` range uses `int_product_open` (`(CAST(`),
`arithmetic_operator` (` AS DECIMAL(65, 0)) * `) and
`int_product_close` (` DIV 1)`) with the product as subject.

The sum is a non-null
`Int` over the signed 64-bit range. MySQL writes `SUM(x) DIV 1` when a
value is guaranteed and `COALESCE(SUM(x) DIV 1, 0)` otherwise.
Dividing the `DECIMAL` gives a `BIGINT` or raises that error.
Inside any zero fallback, the `aggregate` range opens with
`aggregate_open` and closes with the additive `syntax` role
`aggregate_guard_close` (`) DIV 1`) in place of `aggregate_close`.

On MySQL, a grouped `min` or `max` of a `SMALLINT` or `INT` field is written
`CAST(MIN(x) AS SIGNED)` or `CAST(MAX(x) AS SIGNED)` whatever its
aggregation reads, a base table, a view or a stage (a WHERE, a `let`,
another query or a JOIN): MySQL returns such an extreme of a view's column,
or over a stage it merges, as `BIGINT`, keeps the column's type over a base
table or a stage it materializes, such as a query that ends in `limit`, and
emission cannot tell a view from a table, so the cast makes each `BIGINT`. Its
aggregate column has the `spelling` `MIN` or `MAX`, no `argument_cast` and
the `result_cast` `SIGNED`, and its additive `ranges` roles are the `syntax`
roles `aggregate_result_cast_open` (`CAST(`) and
`aggregate_result_cast_close` (` AS SIGNED)`) around `aggregate_open` and
`aggregate_close`. Its storage is `my_signed_int` with the field's own
`int_range`, and its R13 `aggregate` requirement carries no evidence, as
the cast only widens. Every other MySQL `min` or `max`, one of a `BIGINT`,
`DOUBLE`, `DECIMAL`, `DATE` or `DATETIME`, one of a `my_signed_int` such as
another query's cast extreme, and one over a window included, keeps its
argument's carrier and has no `result_cast`. A MySQL
`first` or `last`, spelled `MAX`, admits no `SMALLINT` or `INT` value and
has no `result_cast`.

A set column's `Int` operands have one width, and its storage is that
width's, except on MySQL: when they include a `my_signed_int` and are
otherwise `my_smallint`, `my_int` or `my_bigint` of one width, as MySQL types
such a column `BIGINT`, its storage is `my_signed_int`, in any operand order.
Its `int_range` merges the operands' ranges either way. A rank or `ntile`
result is a `my_bigint` written with the `result_cast` `SIGNED` (below), so
a set column of one beside a `my_signed_int`, such as a grouped `min` of an
`INT` field, is a `my_signed_int` that MySQL sends as a signed `BIGINT`.

For a direct MySQL `Float` argument the R13 `aggregate` requirement
uses `[{"overflow": "target_checked_binary64_overflow"}]` for
`stddev`, `variance`, `pvariance` and `pstdev`. Their respective
`spelling` values are `STDDEV_SAMP`, `VAR_SAMP`, `VAR_POP` and
`STDDEV_POP`. These native functions require no argument or result
cast and no square root wrapper. An overflowing accumulation can
fail during execution.

A generated R13 `aggregate` requirement's `evidence` may also be
`[{"overflow": "target_checked_binary64_overflow"}]` for a PostgreSQL
`stddev(Float)`, `variance(Float)`, `pvariance(Float)` or `pstdev(Float)`,
written `SQRT(CAST(VAR_SAMP(x) AS pg_catalog.float8))`,
`CAST(VAR_SAMP(x) AS pg_catalog.float8)`, `CAST(VAR_POP(x) AS
pg_catalog.float8)` or `SQRT(CAST(VAR_POP(x) AS pg_catalog.float8))`, whose
`finite_float` result is finite because PostgreSQL refuses an overflowing
accumulation with SQLSTATE 22003; the statement may fail while it executes and
never returns infinity or a wrong value. Evidence follows the function and its
argument's type, never a cast: `stddev(Int)`, `variance(Int)`,
`pvariance(Int)` and `pstdev(Int)` carry none, and only `sum(Int)` carries
`target_checked_signed64_narrowing`. A consumer that requires a statically
proved finite result refuses a document with this evidence. The additive
`ranges` roles for these forms are the `syntax` roles `aggregate_root_open`
(`SQRT(`) and `aggregate_root_close` (`)`) of a deviation, around the
`aggregate_result_cast_open`/`aggregate_result_cast_close` pair; the
aggregate `spelling` is `VAR_SAMP` for `stddev` and `variance` and `VAR_POP`
(additive) for `pvariance` and `pstdev`. The additive blocker details are
`variance_int_not_admitted`, `pvariance_int_not_admitted`
and `pstdev_int_not_admitted` (PIE-B1003),
`variance_argument_type_not_admitted`,
`pvariance_argument_type_not_admitted` and
`pstdev_argument_type_not_admitted` (PIE-B1003, unreachable after
check), and `internal_variance_result_logical_type_or_argument_drift`,
`internal_pvariance_result_logical_type_or_argument_drift` and
`internal_pstdev_result_logical_type_or_argument_drift` (PIE-B1002, internal).

On PostgreSQL and MySQL a computed ORDER BY key that no output shows is one
more column of the closed projection, after the visible ones. Its expression
has the ranges of a SELECT item, and the subject of its `alias` and `label`
ranges is a `result_port` instead of an `export`. The `order_item` reads that
column as it reads any other, and the R19 `value_port` names it. Under
bind-safe the literals of such a key stay in the text. The name of an
output, and an expression that repeats a SELECT item, read the output's own
column.

After `0.1.10`, a generated R05 `arithmetic` requirement's `evidence` may also
end with `{"overflow": "target_checked_binary64_overflow"}`. It marks a
PostgreSQL `Float` `+`, `-` or `*` whose operands are not both `Float`
literals, such as `price * 2.0` or `price + cost`, whose `finite_float` result
is finite because PostgreSQL's float8 operator refuses a result outside binary64
with SQLSTATE 22003, and also a non-zero product that rounds to zero; the
statement may fail while PostgreSQL plans or executes it and never returns an
infinity or a wrong value. A `*` among them also carries
`{"underflow": "target_checked_binary64_underflow"}`, for the non-zero product
that rounds to zero, and every `Float` `/`, two literals included, carries both
and then `{"division_by_zero": "target_checked_binary64_division"}`, for a
zero divisor (SQLSTATE 22012 on PostgreSQL); a PostgreSQL `Float` `%` carries
the last alone. A sign on a `Float` (`-price`, requirement kind
`arithmetic` with the operator `-`) and arithmetic of two `Float` literals
(`Float(1.5) * Float(2.0)`), which the compiler folds, carry none. MySQL's `+`, `-`, `*` and `/` carry the same
evidence as PostgreSQL's, and its `%` carries none. A consumer that
requires a statically proved
finite result refuses a document with this evidence. The emission
observation lists each token in that requirement's `evidence`.

A MySQL `Float` `+`, `-`, `*` or sign, which the
[language page](../language.md#mysql-float-arithmetic-cell) states, has the
storage `my_double` with the domain `finite_float` `binary64`. `+` and `-` are
written uncast, `(x + 2.0)` with each operand in its own spelling, and raise
error 1690 (SQLSTATE 22003) where a result leaves binary64. `*` is written `CASE
WHEN (x * y) = 0 AND x <> 0 AND y <> 0 THEN CAST(9223372036854775807 AS SIGNED) +
CAST(1 AS SIGNED) ELSE (x * y) END`, `x` and `y` the operands in their written
order, whose `BIGINT` branch raises 1690 where a product of two non-zero values
rounds to zero. Its additive `ranges` roles are the `syntax` roles
`product_guard_open` (`CASE WHEN (`), `product_guard_zero` (`) = 0 AND `),
`product_guard_and` (` <> 0 AND `), `product_guard_then` (` <> 0 THEN
CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) ELSE (`) and
`product_guard_close` (`) END`), which open and close its `binary` range in
place of `binary_open` and `binary_close`, with the operands read between
them in the order `x`, `y`, `x`, `y`, `x`, `y` and each `x * y` written with
the `arithmetic_operator` role (` * `). An operand that is itself a `*` or a `/`
has its own guard in the first two of those reads only; in the later ones it is
the bare operation, its `binary` range opened and closed by `binary_open` and
`binary_close`. A MySQL `count` of a `Float` operation writes its argument as
`CASE WHEN TRUE THEN e END`, which MySQL types nullable and so computes on every
row it counts whatever a column's nullability, between the `syntax` roles
`aggregate_evaluate_open` (`CASE WHEN TRUE THEN `) and `aggregate_evaluate_close`
(` END`) inside its `aggregate` range. No other role or field is added.

A MySQL `Float` `/` of two finite `my_double` operands, which the
[language page](../language.md#float-division) states, has the storage
`my_double`, the domain `finite_float` `binary64` and the evidence above. It
is written `CASE WHEN (x / y) = 0 AND x <> 0 THEN CAST(9223372036854775807 AS
SIGNED) + CAST(1 AS SIGNED) WHEN x IS NOT NULL AND y = 0 THEN
CAST(9223372036854775807 AS SIGNED) + CAST(4 AS SIGNED) ELSE (x / y) END`,
whose `BIGINT` sums raise error 1690: the first for a quotient that rounds to
zero and the second, whose addend 4 no other guard writes, for a zero divisor. Its additive `ranges` roles are the `syntax` roles `quotient_guard_open`
(`CASE WHEN (`), `quotient_guard_and` (`) = 0 AND `), `quotient_guard_underflow`
(` <> 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN `),
`quotient_guard_present` (` IS NOT NULL AND `), `quotient_guard_zero` (` = 0 THEN
CAST(9223372036854775807 AS SIGNED) + CAST(4 AS SIGNED) ELSE (`) and
`quotient_guard_close` (`) END`), which open and close its `binary` range, with
the operands read between them in the order `x`, `y`, `x`, `x`, `y`, `x`, `y`,
each `x / y` written with the `arithmetic_operator` role (` / `) and a guarded
operand as in a `*`.

A computed `Decimal` has the type of
[Decimal results](../language.md#decimal-results) as its storage and domain on
every target. Its SQL is converted to that type inside an additive `decimal`
range, whose subject is the operation: `CAST(` with the role `decimal_cast_open`
and ` AS pg_catalog.numeric(p, s))` or ` AS DECIMAL(p,s))` with
`decimal_cast_close`. Arithmetic that other Decimal arithmetic reads is covered
by the conversion of the outermost one, except where PostgreSQL has to check it
itself. PostgreSQL SQL has no conversion, and so no `decimal` range, around an operation
that fits its type and whose [type no result
shows](../language.md#decimal-conversions). Where the exact result of an operation may need more digits than its
type has, its requirement's `evidence` ends with
`{"overflow": "target_checked_decimal_overflow"}`. PostgreSQL's conversion then
fails with SQLSTATE 22003. MySQL's would clamp the value, so its SQL is
`JSON_VALUE(CAST(` (`decimal_guard_open`), the value once, and
` AS JSON), _utf8mb4'$' RETURNING DECIMAL(p,s) ERROR ON ERROR)` (`decimal_guard_close`),
which raises error 1690. DuckDB SQL has the conversions
that its [route page](duckdb-arrow-route-v1.md#arithmetic) states. These roles
replace `decimal_arithmetic_open` and `decimal_arithmetic_close`.

Where MySQL would not keep the values of an equality of exact numbers, or of an
inclusive chain, apart, each side with fewer decimal places has a `cast` range of
`CAST(` (`cast_open`) and ` AS DECIMAL(p,s))` (`cast_close`), the type that holds
all sides, or 65 digits. So has the other side where its digits before the
decimal point fill as many bytes as those of that type, 7 to 9 for example: with
the optimizer switch `batched_key_access` MySQL would give a longer value the
largest value of its index.

A `Decimal` `/`, a `%`, and a `round` that takes a quotient, an average or a mode
are one additive `decimal_recipe` range, whose subject is the operation. Its SQL
is that of the operands in their own ranges, between texts with the `syntax` role
`decimal_recipe_text`, such as `round(div((`, ` * 10000000000000), ` and
`) * 0.0000000000001, 12)` for a PostgreSQL quotient. An operand may stand more than
once. An operation that such a `round` computes with, as the `/` and the `*` of
`round(part / whole * 100, 1)`, has no range of its own: its requirement states
it. Where an operand can be zero, the requirement of the `/` or `%` that divides
by it has `{"overflow": "target_checked_decimal_division"}` as the last item of
its `evidence`, after a `target_checked_decimal_overflow`; the MySQL guard raises
error 1690 with the addend 2, which no other guard writes. The `avg` of a
`Decimal` has the storage of its type, and its `aggregate` range holds two calls,
`SUM` and `COUNT`, between texts of that role. Where a later block computes with
an average, the block of the aggregate has the pair of them as one more column,
`ARRAY[SUM(x), COUNT(x)]` for PostgreSQL and `JSON_ARRAY(SUM(x), COUNT(x))` for
MySQL, in the roles `aggregate_parts_open` (`ARRAY[` or `JSON_ARRAY(`, and `, `)
and `aggregate_parts_close` (`]` or `)`). The later block reads the two in the
texts of its `decimal_recipe_text`, as `c[1]` and `c[2]` or by MySQL's
`JSON_VALUE(c, _utf8mb4'$[0]' RETURNING DECIMAL(31,2) ERROR ON ERROR)`.

A `sum` of a `Decimal`, grouped (rule R13) or over a window (R14), has the
`result_cast` `pg_catalog.numeric(P, s)` or `DECIMAL(P,s)` of
[its type](../numeric-types.md#summing-money), and the evidence
`[{"overflow": "target_checked_decimal_overflow"}]` where its values have 20
digits or more. There MySQL writes it as
`JSON_VALUE(CAST(SUM(x) AS JSON), _utf8mb4'$' RETURNING DECIMAL(P,s) ERROR ON ERROR)`,
which raises error 1690 for a longer total: the roles `decimal_guard_open` and
`decimal_guard_close` stand around the call with the roles `aggregate_open` and
`aggregate_close`, or those of a window.

A MySQL `Int` `/` or `%`, which the
[language page](../language.md#int-division) states, has the storage
`my_bigint` and the full signed 64-bit `int_range`. Beside a divisor that is a
literal in the SQL, other than 0 and, for `/`, 1, it keeps the plain
`binary_open`, `arithmetic_operator` (` DIV ` or ` % `) and `binary_close`.
Else it is written `CASE WHEN y = 0 AND x IS NOT NULL THEN
CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED) WHEN y = 1 THEN x ELSE
(x DIV y) END`, without the test for 1 for `%`, whose sum raises error 1690
for a zero divisor; no other guard writes the addend 5. Its additive `ranges`
roles are the `syntax` roles `division_guard_open` (`CASE WHEN `),
`division_guard_zero` (` = 0 AND `), `division_guard_when` (` IS NOT NULL THEN
CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED) WHEN `),
`division_guard_one` (` = 1 THEN `), `division_guard_else` (` ELSE (`),
`division_guard_then` (` IS NOT NULL THEN CAST(9223372036854775807 AS SIGNED) +
CAST(5 AS SIGNED) ELSE (`, where no test for 1 follows) and
`division_guard_close` (`) END`). A `/` with an operand that holds a guard of
its own or reads another relation has no test for 1 and divides by
`CAST(y AS DECIMAL(19, 0))`, a `cast` range of the operation. The test for 0 holds `y` with its guards. In the test of
`x` and in the `y` of the operation the `/` and `%` of an operand stand without
their guards, each `/` with that divisor.
Where an operand reads a `?`, the value is `COALESCE((x % y), CASE WHEN a IS
NOT NULL AND b IS NOT NULL THEN CAST(9223372036854775807 AS SIGNED) + CAST(5 AS
SIGNED) END)`, `a` and `b` the parts of `x` and `y` without a `?` in their
written order, or `COALESCE((x % y), CAST(9223372036854775807 AS SIGNED) +
CAST(5 AS SIGNED))` without such a part, in the roles
`division_guard_coalesce` (`COALESCE((`), `division_guard_present` (`), CASE
WHEN `), `division_guard_and` (` IS NOT NULL AND `), `division_guard_raise`
(` IS NOT NULL THEN CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED)
END)`) and `division_guard_fail` (`), CAST(9223372036854775807 AS SIGNED) +
CAST(5 AS SIGNED))`). These open and close its `binary` range in place of
`binary_open` and `binary_close`.

In a statement with a LEFT, RIGHT or FULL JOIN these three have other spellings of
the same roles, since MySQL makes no inner JOIN of an outer one through a CASE.
The failure is an `IF` that is else 1, and multiplies the bare operation: a `*` is
`(IF((x * y) = 0 AND x <> 0 AND y <> 0, CAST(9223372036854775807 AS SIGNED) +
CAST(1 AS SIGNED), 1) * (x * y))`, a `Float` `/` has the test for a zero divisor in
a second `IF` in place of that 1, and an `Int` `/` or `%` is `(IF(y = 0 AND x IS NOT
NULL, CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED), 1) * (x DIV
CAST(y AS DECIMAL(19, 0))))`, without the test for 1. Where an operand reads a `?`,
the `COALESCE` stands in parentheses and `(a <> a)`, which is 0 or NULL, is
subtracted for each part `a`, in the roles `division_guard_minus` (` - (`) and
`division_guard_differs` (` <> ` and `)`), before `division_guard_close` (`)`). A
`lower` or `upper` that tests its text has `IF(t, e, f)` for `CASE WHEN t THEN e
ELSE f END`.

Where a condition of a MySQL statement reads a value for which Pietto's SQL can fail
and a filter of its relation removes rows, the value stands in `CASE WHEN t THEN e
END`, as the [language page](../language.md#filtered-values) states: `t` holds the
tests of the filter that read no table but those of `e`, and the reads `alias.kept` of
the CTEs that `e` reads, between ` AND `, or ` IS TRUE AND ` before a test that can
fail. In a statement with a LEFT, RIGHT or FULL JOIN the form is `IF(t, e, b)`, where
`b` is `e` computed with zeros, so that it neither fails nor makes MySQL warn, and has
NULL for a `?` and for the read of another relation. In `b`, an operation on two Int or
Float values is `(x * 0 + y * 0)`, the minus and the `abs` of an Int have ` * 0)` for
their closing parenthesis, `add_months(d, n)` is `DATE_ADD(d, INTERVAL n * 0 MONTH)`,
a `date_trunc` to a `week` is the same call without its check,
`lpad(s, n, c)` is `LEFT(s, n * 0)`, a Decimal `x` is `CAST(x * 0 AS DECIMAL(p,s))`, a `Duration` of
`x` is `CAST(x * 0 AS SIGNED)`, one of `x` and `y` `CAST(x * 0 + y * 0 AS SIGNED)`, and a time that a
`Duration` moves, or a `date_bin`, is moved by 0. A `BIGINT UNSIGNED` column that the SQL computes with,
`-(-x)`, is `CAST(x AS SIGNED)` in `b`; where a comparison, an equality of the `ON` or an operand of a set
reads it, the guard stands around the column alone. Such a CTE has more columns, the last ones of its column list and of its
SELECT: `kept`, `kept2`, ..., one for each set of tables that its tests read, whose
value is `t`, or `t IS TRUE` where `t` is one Bool that is no comparison (an operand
of a union that removes no row has `TRUE` there), and `bare1`, `bare2`, ..., which
has the column of that number as `b` has it, and `row`, whose value is `1`, where a JOIN that can
leave out a row of the CTE reads no column that always has a value. For a test of the
`ON`, this must hold even before an earlier INNER JOIN or filter removes a row. A CTE whose JOIN can
leave out the row that a test reads has ``(`m1`.`c0` IS NULL OR u)`` in `t`, where `u`
is `` `m1`.`kept` `` or a test in the `ON` of that JOIN, with one column that is NULL
only there, such as `` `m1`.`row` `` or a field of a table that the JOIN does not read, or more
between ` IS NULL AND `. The derived table of a `let` with a
`capture` has the guard and the columns as a CTE has, but no test of a captured
column in either. Where a LEFT JOIN reads it, a value in the `ON` of that JOIN can ask
its `kept`, and what is computed after that JOIN asks none of it.
In a statement with an outer JOIN or a union, or with an INTERSECT or EXCEPT of a `Float`, the
null test of a column that a CTE which MySQL stores gives its readers, and that MySQL can fail
to compute there or in a stored CTE below it, is `(x <=> NULL)` for
`x is None` and `(NOT (x <=> NULL))` for an `x is not None` under a `not`, in the roles that
` IS NULL` and ` IS NOT NULL` have ([why](../language.md#relations-of-a-file-on-mysql)). So is that of
a day or a time that a set gives, and one in a key of [grouping sets](../language.md#subtotals-and-totals)
that a `GROUPING` reads. A `Text` or an `enum` `x` stands there as `LENGTH(x)`.
In a CTE with groups or windows, a `kept` of the CTE that it reads is also a
last key of the `GROUP BY` and of each `PARTITION BY`.

A PostgreSQL statement has the same `CASE WHEN t THEN e END` and `kept` columns, also in one with an outer
JOIN, and no `IF`, `bare` column or test of a row left out: a `kept` of a row that a JOIN can leave out
has ` IS NOT FALSE` after it, in the role `kept_true`, or ` IS NOT FALSE AND ` in the role `kept_and`, and is
itself `t IS TRUE`. There `t` can test other tables than those of `e`. The `syntax` role `every_row`
(` OFFSET 0`) ends a CTE to keep a reader's test after a filter that reads another relation.
It can also end the inner JOIN that carries the value to that test or to a group or sort key,
a filter over groups whose computed values a subquery compares, or the grouping step
before a [calculation on filtered rows](../language.md#filtered-values-on-postgresql). The additive `ranges`
roles are the `syntax` roles `kept_open` (`CASE WHEN ` or `IF(`), `kept_and`,
`kept_then` (` THEN ` or `, `), `kept_else` (`, `, before `b`, and each `NULL` in `b`) and `kept_close`
(` END` or `)`) around a value, `kept_item` (`, `, or
`, ANY_VALUE(` in a union that groups its rows), `kept_alias` (` AS ` or
`) AS `), `kept_all` (`TRUE`) and `kept_row` (`1`) of the column, `kept_true` (` IS TRUE`),
`kept_missing` (`(`, ` IS NULL AND `, ` IS NULL OR ` and `)`) around the
columns of a row left out, `kept_key` (`, `) before that key, and `kept_qualifier`
(`.`), and the `identifier` roles `kept_scope`, `kept_column` and
`kept_missing_column` of a read. The tests have the roles that they have in the
filter, their quotients without guards. A statement without a value that Pietto's SQL
can fail for behind a filter has none of these roles.

On MySQL a [test of whole partitions or groups](../language.md#mysql-tests-of-a-reader)
can stand in a projection before a calculation and again in its original
filter. An early comparison that can itself fail keeps the exceptional
keys. Its additional `syntax` roles have the comparison as subject.
`partition_guard_open` starts `CASE WHEN `. An optional
`partition_guard_high` tests an offset key for overflow before a second
read of the key. `partition_guard_then` finishes the zero or range test
with ` THEN TRUE ELSE `. The comparison follows and
`partition_guard_close` ends the CASE with ` END`. These copies add no
binding positions.

A MySQL `lpad` whose width has no proven bound of at most 256 ends the
`evidence` of its `scalar_call` requirement with
`{"limit_exceeded": "target_checked_text_packet"}`: its
[SQL](../language.md#expressions) raises error 1690, by a `BIGINT` sum with the
addend 8, where MySQL's `LPAD` gives NULL for a text past
`max_allowed_packet`. A text or width of a MySQL `lpad` that needs the derived table
`` `pad` `` is written once, there, after the reads of its column; any other is
written at each use. All of
the form's own text has the roles `scalar_call_open`, `scalar_call_separator`
and `scalar_call_close`. A Text result of a MySQL project whose
`max_characters` is above 16,383 has the storage `my_utf8mb4_text`.

After `0.1.10`, a project `Float / Float` or `Float % Float` that is not
emitted is BLOCKED with the additive PIE-B1003 detail
`float_division_not_admitted` or `float_remainder_not_admitted`,
located as `binary_operator_not_admitted` is and with its suggestion: a MySQL
one (a `Float %` outside the `0.1.12` (Phase77 S15) cell that the
[language page](../language.md#float-division) states), a MySQL `Float /` with an
operand whose carrier is not the reviewed finite `my_double` carrier, such as a
`percent_rank` or `cume_dist` result read from another relation, whose window
distribution carrier MySQL admits for comparisons but not for arithmetic, and a
PostgreSQL one with an operand whose carrier is not the reviewed finite `pg_float8`
carrier, such as `None`. (PostgreSQL emits one over such a result, a finite value
from 0 to 1.) On either target, one with an operand
refused on its own reports that operand's refusal instead, as the operand
alone reports it, such as PIE-B1003 `float_operand_not_admitted` for MySQL
`(f * 2.0) / 2.0` over such a result `f`.
Both literal policies refuse it alike. In `0.1.10` such a `/` was BLOCKED with
`binary_operator_not_admitted`, and a `Float %` failed `check --project` with
PIE-S2105, which the BLOCKED `emit-sql --project` document carried as a
diagnostic without a blocker; `check --project` now accepts both forms.

A MySQL `Float` `*` or `/` whose guard cannot write an operand again is BLOCKED at
the location of `binary_operator_not_admitted` with one of two additive PIE-B1003
details: `float_operand_parameter_not_admitted` for an operand that reads a header
parameter or a bind-safe `?`, so `price * 2.0` is refused with `bind-safe` and emitted
with `preserve`, or `float_operand_relation_not_admitted` for one that reads another
relation other than by a `scalar r.field` that reads no row outside it. Each has a
suggestion of its own that names the
[ways to write it](../language.md#mysql-float-arithmetic-cell).

A PostgreSQL `median` or `quantile` aggregate column of an `Int` has the `spelling`
`PERCENTILE_CONT`, the `argument_cast` `pg_catalog.float8` and no
`result_cast`; it is written `PERCENTILE_CONT(<fraction>) WITHIN GROUP (ORDER
BY CAST(x AS pg_catalog.float8))`. The additive `ranges` roles for this form
are the `syntax` roles `aggregate_fraction` (`0.5`, a `median` only) and
`aggregate_within` (`) WITHIN GROUP (ORDER BY `), between `aggregate_open`
(`PERCENTILE_CONT(`) and `aggregate_argument_cast_open`; a `quantile` writes its
fraction as an ordinary anchored literal value where a `median` writes
`aggregate_fraction`. Its R13 `aggregate` requirement carries no evidence.

Every other `median` or `quantile` is SQL that Pietto writes itself, and the text
between its value and its fraction has the `syntax` role `aggregate_quantile`. On
PostgreSQL that of a `Decimal` or a `Float` has the `spelling` `ARRAY_AGG`. On MySQL
it has the `spelling` `SUM` for a `Decimal` and `MAX` for an `Int`, whose
`argument_cast` is `DOUBLE`, or a `Float`. A `Decimal` has the `result_cast` of its digits
between `aggregate_result_cast_open` and `aggregate_result_cast_close`; a `median`
writes `aggregate_fraction`, `0.5` in the type of its position. MySQL reads the rank
and the count of the values of its group from a derived table like that of
[`first` and `last`](../language.md#aggregates-and-grouping), as `rank_scope`,
`aggregate_rank_qualifier` and `rank_column`. The derived table also carries the columns
that the other aggregates read, and holds one `ROW_NUMBER` and one count for each value,
whose `syntax` roles are `aggregate_count_window` (`COUNT(*) OVER (`),
`aggregate_count_none` (` IS NULL`, after the value, where it may be None) and those of
the partition and the alias of a `ROW_NUMBER`.

Every order item of a relation, a window or an aggregate says in `nulls` where
its key puts None: `last`, or `first` where the source says `nulls first`. The
`order_null_posture` requirement says the same word. Where the target's own order
does otherwise and the key may be None
([The place of `None`](../language.md#the-place-of-none-in-an-order)), the additive
`ranges` roles are the `syntax` role `order_nulls` (` NULLS LAST` or
` NULLS FIRST`) after the direction on PostgreSQL, and on MySQL
`order_null_prefix` (` IS NULL, ` or ` IS NULL DESC, `) after a first writing of
the key, which is then written once more with its direction.

A PostgreSQL `first` or `last` aggregate column has the `spelling` `ARRAY_AGG`,
no `argument_cast` or `result_cast`, no `delimiter` and its internal order in
`order_by` with each authored direction; it is written
`(ARRAY_AGG(x ORDER BY k ASC, ...))[1]`, and a `last` writes every direction
flipped and None at the other end: `k` of a `last` is `k DESC NULLS FIRST`, which
PostgreSQL writes as `k DESC`, while `order_by` keeps the authored `asc` and
`last`. Its logical type and representation are the argument's, `nullable` true
where the argument may be None or the aggregation has no GROUP BY. The additive
`ranges` roles for this form are the `syntax` roles `aggregate_element_open` (`(`)
before `aggregate_open` (`ARRAY_AGG(`) and `aggregate_element_close` (`)[1]`) after
`aggregate_close`; each key direction of a `first` is `aggregate_order_direction`
and of a `last` `aggregate_order_reversed_direction`, whose text is the reverse of
the authored direction. Its R13 `aggregate` requirement carries no evidence.

A MySQL `first` or `last` aggregate column, emitted only in the forms that
[Aggregates](../language.md#aggregates-and-grouping) lists
([0.1.12](../release-notes-archive.md#mysql-project-first-and-last)), has the
`spelling` `MAX`, no `argument_cast` or `result_cast`, no `delimiter` and its
internal order in `order_by` with each authored direction. It is written
`MAX(CASE WHEN t.r1 = 1 THEN t.x END)` over a derived table `(SELECT t.x, ...,
ROW_NUMBER() OVER (PARTITION BY t.key ORDER BY t.k ASC, ...) AS r1, ... FROM
...) AS t`, which carries each column the aggregation reads once and numbers
the rows with one `ROW_NUMBER` for each order of a `first` or `last`, without
`PARTITION BY` when there is no GROUP BY; a `last` writes every direction
flipped and None at the other end. Its
logical type and representation are the argument's, and `nullable` is true.
Instead of `aggregate_element_open`, `aggregate_element_close`,
`aggregate_order` and `aggregate_order_separator`, its additive `ranges`
roles are, inside `aggregate_open` (`MAX(`) and `aggregate_close`, the
`syntax` roles `aggregate_rank_open` (`CASE WHEN `),
`aggregate_rank_qualifier` (`.`), `aggregate_rank_then` (` = 1 THEN `) and
`aggregate_rank_close` (` END`) with the `identifier` roles `rank_scope` and
`rank_column`; for the derived table the `syntax` roles `rank_open`
(`(SELECT `), `rank_separator` (`, `), `rank_carry_qualifier` (`.`) and
`rank_close` (`) AS `) with the `identifier` roles `rank_carry_scope`,
`rank_carry_column` and `rank_scope`; and for each `ROW_NUMBER` the `syntax`
roles `aggregate_rank_window` (`ROW_NUMBER() OVER (`),
`aggregate_rank_partition` (`PARTITION BY `),
`aggregate_rank_partition_qualifier` (`.`), `aggregate_rank_spec_separator`
(` `, after the partition), `aggregate_rank_order` (`ORDER BY `),
`aggregate_rank_separator` (`, `, between keys) and `aggregate_rank_alias`
(`) AS `) with the `identifier` roles `rank_partition_scope`,
`rank_partition_column` and `rank_label`. Each key direction is
`aggregate_order_direction` or `aggregate_order_reversed_direction`, as on
PostgreSQL. Its R13 `aggregate` requirement carries no evidence.

A PostgreSQL conditional count or sum of a group has the aggregate column
`function` `filtered_count` or `filtered_sum` and the `spelling` `COUNT` or
`SUM`. A conditional count keeps its Bool test in `argument` and has no
casts; a conditional sum keeps its `Int` field in `argument`, its Bool test in
`delimiter`, and the `argument_cast` and `result_cast` `pg_catalog.int8`.
They are written `COUNT(CASE WHEN <test> THEN 1 END)` and
`COALESCE(CAST(SUM(CASE WHEN <test> THEN CAST(<f> AS pg_catalog.int8) END)
AS pg_catalog.int8), 0)`. The additive `ranges` roles for these forms are
the `syntax` roles `aggregate_filter_open` (`CASE WHEN `),
`aggregate_filter_then` (` THEN `), `aggregate_filter_one` (`1`, a count
only) and `aggregate_filter_close` (` END`), inside `aggregate_open` and
`aggregate_close`, and for a sum `aggregate_zero_open` (`COALESCE(`) and
`aggregate_zero_close` (`, 0)`), which open and close its `aggregate` range
around the `aggregate_result_cast_open`/`aggregate_result_cast_close` pair.
Both results are a non-null `pg_int8`; only the sum's R13 `aggregate`
requirement carries `target_checked_signed64_narrowing`.

A `sum` that [can find nothing to add](../language.md#a-sum-over-no-rows) has the same two roles and is
non-null. On PostgreSQL they stand inside the pair of the result cast, around the `SUM` call, and around the
whole of a `Float` total, which they close with `, 0.0)`. On MySQL they stand around the whole of the SQL of the
sum and close with `, 0)`, or `, 0e0)` for a `Float`. Over a window the roles are `window_zero_open` and
`window_zero_close`, on MySQL also around the `CASE` of its frame.

A PostgreSQL test of a group has the aggregate column `function`
`group_any` or `group_all` and the `spelling` `COUNT`, its Bool test in
`argument`, no casts and no `delimiter`. It is written `(COUNT(CASE WHEN
<test> THEN 1 END) > 0)` or `(COUNT(CASE WHEN <test> THEN NULL ELSE 1 END)
= 0)`. Its additive `ranges` roles are the `syntax` roles
`aggregate_test_open` (`(`), which opens its `aggregate` range,
`aggregate_filter_else` (`NULL ELSE 1`, `all` only, after
`aggregate_filter_then`), and `aggregate_test_close` (` > 0)` for `any`,
` = 0)` for `all`), which closes it; inside them the conditional count's
roles `aggregate_open`, `aggregate_filter_open`, `aggregate_filter_then`,
`aggregate_filter_one` (`any` only), `aggregate_filter_close` and
`aggregate_close`. The result is a non-null `pg_bool` (`bool01`); its R13
`aggregate` requirement carries no evidence. A MySQL conditional count and
test of a group, emitted only in three paired forms
([0.1.12](../release-notes-archive.md#conditional-counts-and-tests-of-a-group-in-three-mysql-project-forms)), carry the
same function, spelling and roles; the count is a non-null `my_bigint` and
the test a non-null `my_signed_bool`.

A PostgreSQL `count_distinct(a, b, ...)` column, whose provenance `function`
is `count_distinct_tuple` (one argument stays `count_distinct`), is written
`COUNT(DISTINCT CASE WHEN a IS NOT NULL AND b IS NOT NULL THEN ROW(a, b) END)`,
each field read twice. The additive `ranges` roles for this form are the
`syntax` roles `aggregate_tuple_open` (`CASE WHEN `), `aggregate_tuple_and`
(` IS NOT NULL AND `, after each field but the last), `aggregate_tuple_then`
(` IS NOT NULL THEN ROW(`, after the last) and `aggregate_tuple_close`
(`) END`), between `aggregate_distinct` and `aggregate_close`, with the
existing `aggregate_separator` (`, `) between the fields inside `ROW(`. Its R13
`aggregate` requirement carries no evidence. A MySQL one, emitted only in
eleven paired forms
([0.1.12](../release-notes-archive.md#distinct-counts-of-several-columns-in-eleven-mysql-project-forms)), is
written `COUNT(DISTINCT a, b)` with the same `function`, each field read once,
`aggregate_separator` between the fields and none of the four tuple roles;
the count is a non-null `my_bigint`.

A `sum` or `avg` of a `Float`, grouped or over a window, is a
[Float total](../language.md#float-totals), whose R13 `aggregate` requirement
carries `{"overflow": "target_checked_binary64_overflow"}` and, for a PostgreSQL
`avg`, then `{"underflow": "target_checked_binary64_underflow"}`. The one of a
PostgreSQL `median` or `quantile` of a `Float` carries the latter alone. A total holds
several calls of `SUM` and one of `COUNT` with the usual function, argument and
window roles, and the additive `syntax` roles `total_zero` (` + 0.0`),
`mean_open` (`(`), `mean_close` (`)`) and `mean_divide` (` / `) on PostgreSQL,
and `total_guard_open` (`CASE WHEN ABS(`), `total_guard_small`
(`) < 1e300 THEN `), `total_guard_else` (` + 0e0 ELSE `), `total_guard_half`
(` * 0.5e0`), `total_guard_close` (` * 2e0 END`) and `mean_divide` on MySQL.

A MySQL window that a total or two or more window calls read stands once in the
statement's `WINDOW` clause, after the relation's own as `w0`, `w1`, ..., with
the roles of an authored one and the `window` subject of its first reader. Each
call [reads its name](../language.md#windows) with `window_reference`.

A MySQL window whose `ROWS` or `RANGE` frame leaves out the current row
([why](../language.md#windows)) reads one such window too. Its calls stand in a
`CASE` with the additive `syntax` roles `frame_row_open` (`CASE WHEN `),
`frame_row_call` (`ROW_NUMBER()` for a frame before the current row, `LEAD(1)`
for one after it), then the `OVER` clause, `frame_row_then` (` > 1 THEN ` or
` = 1 THEN `) and, after the calls, `frame_row_close` (` END`, or ` ELSE 0 END`
for a count). Where a header parameter gives the offset, its placeholder and
`frame_row_or` (` = 0 OR `) follow `frame_row_open`, so that parameter is bound
twice.

A PostgreSQL project aggregate over a window (`sum`, `count`, `avg`, `min`
or `max` with `OVER`) has `window_origin.function` `sum`, `count`, `avg`,
`min` or `max`. Its additive `ranges` roles are the `syntax` roles
`window_argument_cast_open` and `window_argument_cast_close` (the `int8`
argument cast of `sum`, the `float8` one of `avg`), `window_result_cast_open`
and `window_result_cast_close` (the `int8` result cast of `sum`) and
`window_row_count` (the `*` of `count()`, written `COUNT(*)`). MySQL accepts `count`, `min` and
`max` on their supported inputs. The `min` or `max` of a MySQL window with an order
key has [one of several forms](../language.md#mysql-min-and-max-of-a-window). In the
form with a COALESCE of the argument, which has no `argument_cast`, the `syntax` roles
`window_argument_coalesce_open` (`COALESCE(`) and `window_argument_coalesce_close` (`)`)
enclose it. The other forms can read the argument more than once and can have
several calls, each with its own `window_open` (also `FIRST_VALUE(` or `LAST_VALUE(`)
and OVER clause; the text between them has the `syntax` role `window_extreme_text`. A
call over the whole partition has an OVER clause without an order, and the WINDOW
clause leaves out an authored window that no call reads. Several calls of one window
can stand in an inner SELECT, whose last columns are then the keys of the partitions and
two calls for the place of a row. These have the roles `window_tie_item` (`, `), `window_tie_alias`
(` AS `) and `window_tie_column`. The outer SELECT reads each value through
a `FIRST_VALUE(` of its own, over a window that a second WINDOW clause defines. For signed integer inputs, `avg` casts
the argument to DOUBLE. A `sum` window computes the exact frame sum in
an inner SELECT. The outer SELECT checks both bounds before returning
a signed result. Its guard uses `frame_guard_open`, `frame_guard_high`,
`frame_guard_low` and `frame_guard_close` on that window. MySQL writes a
`GROUPS` frame without an offset as `RANGE`, so its `window_frame_unit` token
is `RANGE BETWEEN `.

A `Timestamp` or `Instant` result column that reads a source column gives the storage of the
target's values, with `fractional_seconds` 6: `pg_timestamp`, `pg_timestamptz` or
`my_datetime`. Around a read of a MySQL `TIMESTAMP` column, and of a `DATETIME` of fewer
decimal places, stand the `syntax` roles `timestamp_open` (`CAST(`) and `timestamp_close`
(` AS DATETIME(6))`), but where the SQL reads [the column as it
is](../project-package.md#mysql-times-of-fewer-places), so that an index serves it: in the tests
of that table, and, for such a `DATETIME`, as a key of an ORDER BY or a GROUP BY, as the argument of
a `count_distinct`, or of a `min` or a `max`, whose result they then stand around, and where a relation
hands the column on to the next. A DISTINCT of the last SELECT can have them in a SELECT around it,
which reads `__pietto_order`. A test that MySQL
could answer by a rounded time has more `syntax` roles, whose subject is that of the test: an
equality of two columns of different places stands twice, with `timestamp_comparison_again`
(` AND `) between, one with a constant or a parameter ends in `float_comparison_null`
(`, NULL)`), and `float_comparison_bound` (` AND `) stands between the two comparisons of a
range. A `min` or `max` of the column under such a test has `aggregate_argument_coalesce_open`
and `aggregate_argument_coalesce_close`, as over a `char(n)` column.

For a MySQL inclusive range with a potentially failing bound and a
repeatable middle, the two comparisons can appear in source order as
`((low <= x) AND (x <= high))`. The `syntax` roles are `between_open`
(`((`), `between_operator` (` <= ` at each comparison), `between_separator`
(`) AND (`) and `between_close` (`))`). Both occurrences of the middle
refer to the same expression. Neither contains a parameter marker or a
relation read.

A `Decimal` result column that reads a PostgreSQL
[`numeric` without digits](../project-package.md#numeric-without-digits) has the digits of its
field. The `syntax` role `open_decimal_text` marks the parts of the check around a value or
a total. Each repeated read keeps the roles and subjects of the original tokens. The error
marker in the SQL identifies the source and field by their positions in the contract.
Where a filter wraps the checked value in a set operand, the existing `set_type_open` and
`set_type_close` casts preserve the digits of the set column.

An `Int` result column that reads a MySQL `TINYINT`, `MEDIUMINT`, `YEAR` or unsigned column has the storage
`my_bigint`, that of its values, though the last SELECT hands on the column itself. Where the SQL
[computes with such a column](../project-package.md#mysql-integers), the `syntax` roles `signed_open` (`CAST(`) and
`signed_close` (` AS SIGNED)`) stand around the read, around a `BIGINT UNSIGNED` with the texts `-(-` and `)`.

A `Text` result column that reads a source column gives the storage of the
target's text values, whatever [the column's own](../project-package.md#text-storages)
is: `pg_text`, `my_varchar` or `my_utf8mb4_text`. Over a source with a `char(n)`
column the additive `ranges` roles are `syntax` roles. PostgreSQL writes
`char_text_open` (`CAST(`) and `char_text_close` (` AS pg_catalog.text)`) around
each read of the column. MySQL writes `char_range_open` (`CAST(`) and
`char_range_close` (` AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin`)
around each `Text` column in a `<`, `<=`, `>`, `>=` or BETWEEN whose other side is
not a literal whose characters all sort after the space (U+0020), and
`aggregate_argument_coalesce_open` (`COALESCE(`) and
`aggregate_argument_coalesce_close` (`)`) around the argument of a filtered
`min` or `max` without GROUP BY. For a `count_distinct` over a value that MySQL
[computes once](../language.md#aggregates-and-grouping), it writes
`aggregate_least_open` (`LEAST(`), for each such argument `aggregate_open`
(`COUNT(`), the argument and `aggregate_least_separator` (`), `), then the
COUNT(DISTINCT ..) and `aggregate_least_close` (`)`). Where each row has the same
arguments, `aggregate_least_close` is `1)` and stands in place of both.

MySQL writes the two roles of that `COALESCE`, over any source, around the argument of a
`min` or `max` and around the first one of a `count_distinct`, where the conditions
of the SELECT are such that an index can answer it wrong,
[with GROUP BY](../language.md#mysqls-groups-over-an-index) or
[without](../language.md#mysqls-min-and-max-without-group-by).

In the `ON` of a LEFT JOIN of a `let` with a `capture`, MySQL compares
[a captured value itself](../language.md#mysql-captured-values) in place of the column of the
`let` that repeats it. Its tokens have the roles and the subjects that the value has in the
`let`, and one that stands in both has a range for each place.

The MySQL project [FULL JOIN](../language.md#mysql-project-full-join)
has two arms with the same projections, input bindings and equalities.
`full_union` separates them. `full_orphan` introduces the second arm's
WHERE test. The key uses `full_key_scope`, `full_key_qualifier`,
`full_key_column` and `full_key_null`. Each repeated token has its own
range. The arms share the original logical inputs.

On MySQL the CTE of an INTERSECT or EXCEPT copies the set from a derived
table, as in ``p2 AS (SELECT u2.c0 AS c0 FROM ((...) EXCEPT DISTINCT
(...)) AS u2 LIMIT 18446744073709551615)``. Its additive `ranges` roles are the
`syntax` roles `set_derived_open` (` FROM (`), `set_derived_qualifier` (`.`),
`set_derived_close` (`) AS `) and `set_derived_limit` (the LIMIT) with the
`identifier` roles `set_derived_scope`, `set_derived_column` and
`set_derived_alias`. In every such INTERSECT and EXCEPT, a column that is not
proven non-null in each operand is read as `IF(TRUE, o0.c0, NULL)` in all of
them, with the `syntax` roles `set_nullable_open` (`IF(TRUE, `) and
`set_nullable_close` (`, NULL)`). The column's storage, nullability and domain
do not change. An INTERSECT ALL or EXCEPT ALL, also the final one, reads the
set from such a derived table, compares with INTERSECT DISTINCT or EXCEPT
DISTINCT, and ends each operand's SELECT list with the `syntax` role
`set_number_open` (``, ROW_NUMBER() OVER (PARTITION BY ``), one
`set_number_scope`, `set_number_qualifier` and `set_number_column` for each
column and `set_number_close` (`)`); in the final one the operands and the
derived table name the columns `c0`, `c1`, ..., and only its SELECT gives the
labels. An EXCEPT ALL of three or more operands numbers its other operands
together, as ``(o0) EXCEPT DISTINCT (SELECT u2.c0 AS c0, ROW_NUMBER() OVER
(PARTITION BY u2.c0) FROM ((o1) UNION ALL (o2)) AS u2)``, with the `syntax`
roles `set_union_open` (`(`), `set_union_operator` (` UNION ALL `) and
`set_union_close` (`)`). A MySQL UNION DISTINCT CTE without a `Float` column
is ``SELECT DISTINCT u2.c0 AS c0 FROM ((o0) UNION ALL
(o1)) AS u2``: the derived roles without `set_derived_limit`, and `distinct`
(`DISTINCT `).

A MySQL set other than UNION ALL with a `Float` column has none of these
operators, copies and nullable reads: it is [groups](../language.md#mysql-float-sets)
of a UNION ALL of its operands, a final one too, as in ``SELECT
ANY_VALUE(u2.c0) + 0e0 AS x, u2.c1 AS k FROM ((SELECT o0.c0 AS c0, o0.c1 AS c1,
1 AS s FROM p0 AS o0) UNION ALL (SELECT o1.c0 AS c0, o1.c1 AS c1, 2 AS s FROM p1 AS
o1)) AS u2 GROUP BY u2.c0 + 0e0, u2.c1 HAVING MIN(u2.s) = 1 AND MAX(u2.s) = 2``.
It has the derived roles without `set_derived_limit`, and these additive ones.
The `syntax` roles `set_member_open` (`ANY_VALUE(`) and `set_member_close`
(`)`) stand around a Float column of the outer SELECT, before its `one_zero`,
and `set_zero` (` + 0e0`) after a Float column in the GROUP BY and in each
PARTITION BY. Each
operand of an INTERSECT and EXCEPT ends with the `syntax` role `set_tag_open`
(`, 1 AS `) and the `identifier` role `set_tag_label` (`s`): the operands of an
INTERSECT have the tags 1, 2, ..., and those of an EXCEPT 1 and then 2. In an
EXCEPT ALL of three or more operands the SELECT that numbers the later operands
together has the one tag 2 (subject `set_body`), and they have none. In an
INTERSECT ALL or EXCEPT ALL the number has a name, the `syntax` role `alias`
(` AS `) and the `identifier` role `set_number_label` (`n`). The GROUP BY has the
`syntax` roles `set_group_open` (` GROUP BY `) and `set_group_qualifier` (`.`) and
the `identifier` roles `set_group_scope` and `set_group_column`, also for each
read of a tag, which stands between the `syntax` roles `set_having_open`
(` HAVING MIN(`, ` HAVING MAX(` or ` AND MAX(`) and `set_having_close` (`) = 1`,
`) = 2` or, for the operands between the first and the last of an INTERSECT,
` = 2) = 1`). The `kind` and `quantifier` of the set and its columns do not
change.

A MySQL CROSS or INNER JOIN of a let with `capture` lines and a `limit` ends in
` WHERE NULLIF(m.c, m.c) IS NULL` over the first column of the let, which every
row passes ([why](../language.md#relation-blocks-in-projects)). Its additive
`ranges` roles are the `syntax` roles `lateral_row_open` (` WHERE NULLIF(`),
`lateral_row_qualifier`, `lateral_row_separator` and `lateral_row_close`
(`) IS NULL`) and the `identifier` roles `lateral_row_scope` and
`lateral_row_column`. Such a let without `limit` that selects a value from a
field and another relation ends in the `syntax` role `every_row`
(` LIMIT 18446744073709551615`), and its JOIN in the same test.

Every MySQL statement sets two optimizer switches right after its own `SELECT`
([why](../language.md#mysqls-optimizer-switches)): the additive `syntax` role
`statement_hint` (`/*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */`
and a space), once per statement, with the subject and the origins of the
`SELECT` token right before it. In a statement with an INTERSECT or EXCEPT the
hint also turns `hash_set_operations` off, after those two. In one that MySQL may
[plan again for each row](../language.md#mysql-index-intersections) it turns
`index_merge_intersection` off, after these. In one that holds
[a test whose rows MySQL may store and misread](../language.md#mysql-tests-stored-together)
it turns `materialization` off, after these, and in one whose tests can
[keep or lose rows](../language.md#mysql-duplicates-of-a-test) it turns `duplicateweedout` off, after these,
and sets `optimizer_search_depth` to its default, or turns off `semijoin` in its
place where MySQL is to join none of its tests. In one that may
[look a None up in an index](../language.md#mysql-none-in-batches) it turns `batched_key_access` off, after
these. In one with a window that adds DOUBLE
values it also sets `windowing_use_high_precision`, and in one that
[joins nine or more relations that MySQL stores and one more](../language.md#mysql-search-depth)
`optimizer_search_depth` to a number from 4 to 7. That variable is the last. With a smaller
depth the last two switches are `semijoin=off,block_nested_loop=off`, in that order.

On MySQL a `?` in the body of a CTE that the statement reads more than once,
also through a CTE that reads it, can follow extra spaces, as in
`CAST(  ? AS SIGNED)`. MySQL 8.4 parses such a body again for each read but
the first, a read in such a copy included, and, in a condition that it pushes
into a derived table, binds a `?` of that copy by its byte offset from the
body's `(`: a value earlier in the statement at that offset, or at that offset
in another such copy, would take its place. The spaces move the `?` just past
each of those offsets. They are one `syntax` range of role `value_space` with
the subject of the `parameter` range right after it, and they follow from the
text alone, never from a value. They hold for this very text: a change that moves a
`?`, such as another schema or table name of another length, can make MySQL bind a wrong
value without an error. Compile the program with that name instead.

On a side that an outer JOIN fills with NULL, a MySQL project writes a value
that the joined relation computes as `IF(<column> IS NULL, NULL, <value>)`,
unless the JOIN is a LEFT or RIGHT one and the value is NULL there by itself, as a sum
of a NULL is ([which values are](../language.md#mysql-project-values-behind-an-outer-join)). The
additive `ranges` roles are the `syntax` roles `null_extension_open` (`IF(`),
`null_extension_qualifier`, `null_extension_then` (` IS NULL, NULL, `) and
`null_extension_close` (`)`) and the `identifier` roles `null_extension_scope`
and `null_extension_column`. A relation with such a value and no column to test ends in
the `syntax` role `every_row` (` LIMIT 18446744073709551615`). So does one with no such
column and a value that has a check, one of which a LEFT or RIGHT JOIN reads no column that is
never None where a [guard](../language.md#filtered-values) above asks for its filter, and one with
[an outer JOIN or a `not any` filter beside another JOIN](../language.md#mysql-relations-with-an-outer-join-and-another-join)
that MySQL would run once per row of its reader. A relation that MySQL must keep
[apart from a LATERAL table](../language.md#mysql-joins-beside-a-lateral-table), or
[without a column that kept it stored](../language.md#columns-that-nothing-reads),
ends in the additive `syntax` role `kept_apart` (` HAVING TRUE`), or in
`every_row` where it has an `order by` or holds an outer JOIN whose columns a
later condition reads.

A MySQL project that reads more than once a relation that MySQL stores in one
temporary table writes each read as a SELECT of all rows of the relation's CTE
([why](../language.md#mysql-relations-that-a-statement-reads-twice)): the additive
`syntax` roles `shared_open` (`(SELECT * FROM `) and `shared_close`
(` LIMIT 18446744073709551615)`) around the name of the CTE. A relation that MySQL
would merge and that picks among tied rows then ends in `every_row`; a `limit` or a window
whose order holds a whole `unique` key of its source has no ties. Where only
`kept_apart`, or an `every_row` in its place, keeps MySQL from merging a relation, up
to 61 reads of it are copies of the relation's SQL, unless it ends so without a column that
kept it stored, or that SQL holds a parameter, a
`limit` or a window that picks among tied rows: the additive `syntax` roles `copy_open` (`(`) and
`copy_close` (`)`) around tokens that repeat those of the relation's CTE, each with
its own range, and after the read's alias `copy_columns_open` (` (`), the CTE's
`terminal_column` tokens and `copy_columns_close` (`)`). The CTE stays in the
`WITH` list.

Where a MySQL project gives an `in` or a `not in`
[its own set of values](../language.md#mysql-tests-stored-together), the additive `syntax` roles
`member_set_open` (`(SELECT DISTINCT * FROM ` or `(SELECT * FROM `) and `member_set_close` (`)`
or ` GROUP BY 1 HAVING COUNT(*) > 0)`) stand around that read of the relation. Their subject is
that of the relation's CTE.

The tests of a `where` that an asof JOIN of a PostgreSQL or MySQL statement has before it
([Backward asof JOIN](../language.md#backward-asof-join)) stand in a CTE of their own,
`"f0"`, `"f1"` and so on, just before that JOIN, which reads it in place of its left input. The
`subject` of its `cte_name`, `cte_body_open` and `cte_body_close` is the first of these tests,
an `expression`; its labels are the names of the columns that it copies, with the JOIN's ports as
their subjects; and its `where` has the subject of the filter, whose own stage holds the other
tests of that filter or none. An `or` over a JOIN on MySQL can have the
[tests that its branches share](../language.md#an-or-over-a-join) beside it, under a
`binary_open` whose subject is an `and` of a branch.

A project's asof JOIN on PostgreSQL and MySQL finds its latest rows with a window
whose rows hold the earlier relation, and JOINs the joined source to them. MySQL
[keeps a latest-row test](../language.md#backward-asof-join) with the `join_*` roles
alone where the keys have two types, or where the statement would nest or join more than
MySQL takes.
On PostgreSQL the JOIN to the joined source is a ` LEFT JOIN ` for either kind, and the
`cte_body_open` of its CTE is ` AS MATERIALIZED (` where the statement has a JOIN or a
subquery after it. The additive `ranges` roles of the window are, in the order of the SQL:

- the `syntax` roles `asof_open` (`(`, after the `from` of the JOIN), `asof_select`,
  `asof_window` (`, MAX(` to the end of the frame), `asof_rows`, `asof_null` (the NULL
  time of the earlier rows and the NULL columns of the joined ones), `asof_side_value`,
  `asof_from`, `asof_union` (` UNION ALL SELECT `, on PostgreSQL ` FULL JOIN (SELECT `),
  `asof_bound_open`, `asof_bound` and `asof_group` (the latest earlier time of each key)
  with `asof_bound_close`, which a window of MySQL can leave out, `asof_rows_close`,
  `asof_close`, `asof_present` (` IS NOT NULL`) and `asof_where` (` WHERE `, after the
  JOIN, and on PostgreSQL before `asof_group` where the bound has tests of its keys, with the
  roles and the expressions that these have in the relation before), with `asof_qualifier`,
  `asof_separator`, `asof_alias`, `asof_on`, `asof_operator` and `asof_and` between
  their names;
- on PostgreSQL the `syntax` roles `asof_either` (`COALESCE(`, `, ` and `)` around a value
  that either side of the FULL JOIN has), in place of `asof_null`, and `asof_union_close`
  (`) AS `, before the condition of the FULL JOIN, which no two rows pass);
- on MySQL the `syntax` role `asof_wide` (`, CAST(NULL AS CHAR(100000)) AS ` and `, NULL`)
  of a column with which MySQL sorts the rows of the window by their position, where they
  can be larger than its sort buffer;
- on PostgreSQL then the `syntax` roles `asof_match_open` (` AND CASE WHEN `) and
  `asof_match_close` (` IS NULL THEN 0 ELSE 1 END <> 0`) around the time of the joined
  source, for `asof inner join`, and `asof_fence` (` OFFSET 0`) where the CTE is not stored;
- the `identifier` roles `asof_scope`, `asof_column` (a column of the earlier relation in
  the window), `asof_key`, `asof_time` and `asof_side`, and for further reads of the
  inputs `asof_namespace` and `asof_relation` of a source and `asof_reference` of a CTE.

For the [first matches of a MySQL inner asof JOIN](../language.md#backward-asof-join),
`asof_rows` opens a parenthesis around the first SELECT. Before `asof_union`, the
`syntax` role `asof_page_open` starts a JOIN to the earliest time per key, with
`asof_bound` for the minimum. The `syntax` roles `asof_keyed_open`
(` WHERE EXISTS (SELECT 1 FROM `) and `asof_keyed_close` enclose a further read of
the earlier relation, whose equalities follow `asof_where`: only the keys that it has
count. The `syntax` roles `asof_order` and `asof_direction`
refer to the final `order_item` of each key. The `syntax` role `asof_limit` and
`literal` role `asof_count` refer to the final `result_limit`. The `syntax` role
`asof_page_close` closes the first SELECT. The final order and limit keep their
own ranges.

The earlier relation has its `join_*` roles inside the window, and its items their
`join_column*` roles. In the items of the JOIN itself, a column of the earlier relation is
the `asof_column` of the window. The latest earlier times of a window of MySQL in a chain of
asof JOINs come from the first earlier relation of the chain, with the subjects that its
columns have in the first JOIN, or from the JOIN's own, whose CTE then ends in `every_row`
unless MySQL stores it anyway. A name that Pietto makes for the window has the JOIN as
its subject, and a column of an input has the subject that it has in the JOIN's
condition. The joined source keeps its `join_*` roles up to its ` ON `; there each key and
the time equal those of the window's row, and each ` = ` has its authored comparison as
the subject. The checked SQL AST keeps the whole latest-row condition, so `requirements`
lists what it did, the `any` included.

A MySQL equality that would make MySQL lose the condition of an outer JOIN
([over its rows](../language.md#mysql-equalities-over-the-rows-of-an-outer-join),
[in a JOIN inside another](../language.md#mysql-outer-joins-inside-another-outer-join) or
[beside another](../language.md#mysql-outer-joins-beside-another-outer-join)) writes
one of its two columns as `COALESCE(...)`, and a `not in` that would do so writes its value
so: `COALESCE(...) NOT IN (`. Both have the additive `ranges` roles
`expression_range` role `equality_coalesce` and `syntax` roles
`equality_coalesce_open` (`COALESCE(`) and `equality_coalesce_close` (`)`), all with
the comparison, the `in` or the `not in` as subject. In the [relation of an `in` or a
`not in`](../language.md#mysql-relations-of-an-in-or-a-not-in) an equality can have its two
operands in the other order, and one that stands twice has each token of its operands and its
operator twice, with a COALESCE of these roles around another column each time and the `syntax`
role `float_comparison_bound` (` AND `, or ` OR ` for a `<>`) between them. A `same_value` that is
written as an equality keeps its roles, with ` = ` as its `scalar_call_separator`. A column that has one value in all rows,
beside a `Decimal` that is no literal, is wrapped the same way under the
`expression_range` role `constant_coalesce` and the `syntax` roles
`constant_coalesce_open` and `constant_coalesce_close`: MySQL reads it as the
[number itself](../language.md#mysql-comparisons-of-two-types).

Where a MySQL statement [reads a whole table](../language.md#mysql-reads-of-a-whole-table),
a column hidden from an index stands in the additive `syntax` roles
`lookup_key_open` (`COALESCE(`) and `lookup_key_close` (`)`), with the subject
of the comparison. An equality hides both columns together except in a
nested `any` over two group keys. A correlated equality of two `Int`
columns can hide just its outer `join_port` column and keep its inner
`source_port` available to the index. An order comparison
between two dimensions of a star can hide just the left column. One key of a
`GROUP BY` can have these roles with the subject of that key. The
SELECT then shows the key between the `syntax` roles `hidden_key_open` (`ANY_VALUE(`)
and `hidden_key_close` (`)`).

For an inner JOIN with a repeated equality in a MySQL membership
relation, an implied `Int` equality can follow the original condition.
It uses `condition_separator`, `comparison_open`, `comparison_operator`
(` <=> `) and `comparison_close` with the condition as subject and
repeats the two existing column reads. No new column or literal is bound.

On MySQL a `row_number`, `rank`, `dense_rank` or `ntile` window is written
`CAST(ROW_NUMBER() OVER (...) AS SIGNED)` (`RANK`, `DENSE_RANK`,
`NTILE(n)`), as MySQL returns each as `BIGINT UNSIGNED`, which a binary `+`,
`-` or `*` over it would keep (MySQL computes unary `-` signed) and a set
beside a signed operand would make `DECIMAL`.
Its window column has no `argument_cast` and the `result_cast` `SIGNED`, and
its additive `ranges` roles are the `syntax` roles `window_result_cast_open`
(`CAST(`) and `window_result_cast_close` (` AS SIGNED)`) around
`window_open` and its OVER specification. Its storage stays `my_bigint`
with `int_range` 0 to 9223372036854775807. A PostgreSQL one has no
`result_cast`.

`Int` arithmetic with a `None` operand (D-12, kind `arithmetic`) writes that
NULL as `CAST(NULL AS pg_catalog.int8)` on PostgreSQL and
`CAST(NULL AS SIGNED)` on MySQL, with the additive `ranges` roles
`expression_range` role `null_cast` and `syntax` roles `null_cast_open` and
`null_cast_close`, all with the operation as subject. Its result is in that
carrier (`pg_int8`, `my_signed_int`) with `int_range` 0..0, which holds for
no row, as every row is NULL.

On MySQL a computed `Bool` GROUP BY key or SELECT DISTINCT column
(`a == b`, `same_value(a, b)`) arrives as a 4-byte `INT` (protocol LONG)
although its declared storage is `my_signed_bool`; its values stay 0, 1 or
NULL, and Pietto's reader accepts it. A MySQL `lag`, `lead`, `first_value`,
`last_value` or `nth_value` of a `Bool` has the storage `my_signed_bool`, and
one of an `Int` that another relation computes (`my_signed_int`) stays a
`my_signed_int`; MySQL sends either as an `INT` or a `BIGINT`.

`pietto.sql-emission.v1` stays frozen. Only a `VERIFIED` document whose
selected query declares header parameters is tagged
`"format": "pietto.sql-emission.v2"` (D70.02, D70.08); every other document,
including every `INPUT_REJECTED` and `BLOCKED` one, is v1 byte for byte, and a
v1 reader rejects v2 by its tag. v2 is v1 with these differences:

- `parameters`: one object per header parameter in header order,
  `{"parameter": j, "name", "tag", "nullable", "reads": [refs]}`; `reads`
  lists every rendered read in plan order: expression reads, then window
  argument reads (`{"kind": "window_argument", "position": i}`), then the
  frame offsets (`{"kind": "window_policy", "position": i}`) and the LIMITs
  (`{"kind": "result_limit", "position": i}`). `tag` is
  `Bool`, `Int`, `Float`, `Text`, `Date`, `Timestamp`, `UUID` or, except on
  SQLite, `Decimal`. See [query header parameters](../language.md#query-header-parameters-in-explicit-module-projects)
  for the positions of a read. The last four types have the
  following `parameter_uses[i].physical_type` values in accepted queries.

  | `tag` | PostgreSQL | MySQL | DuckDB | SQLite |
  | --- | --- | --- | --- | --- |
  | `Date` | `pg_date` | `my_date` | `duckdb_date` | `sqlite_date_text` |
  | `Timestamp` | `pg_timestamp` | `my_datetime` | `duckdb_timestamp` | `sqlite_timestamp_text_us` |
  | `UUID` | `pg_uuid` | `my_uuid_bytes` | `duckdb_blob` | `sqlite_uuid_blob` |
  | `Decimal` | `pg_numeric` | `my_decimal` | `duckdb_decimal` | unavailable |

  PostgreSQL casts `$n` to `pg_catalog.date`, `pg_catalog.timestamp`,
  `pg_catalog.uuid` or `pg_catalog.numeric(p,s)`. MySQL emits
  `CAST(? AS DATE)`, `CAST(? AS DATETIME(6))`, `UUID_TO_BIN(?, 0)` or
  `CAST(? AS DECIMAL(p,s))`. DuckDB casts `$n` to `DATE`, `TIMESTAMP`,
  `BLOB` or `DECIMAL(p,s)`. SQLite uses `?n` with
  [the required storage](sqlite-project-v1.md#emission-contract-values).
  Each Decimal cast uses the declared
  [precision and scale](../numeric-types.md). These typed reads add no
  binding obligation of their own.
- `parameter_uses[i]` names its owner instead of a slot:
  `{"use", "owner": {"kind": "slot", "slot": i} | {"kind": "parameter",
  "parameter": j}, "server_index", "physical_type", "range"}`. Reads and
  bind-safe slots share one occurrence order. PostgreSQL, DuckDB and
  SQLite give each owner one `server_index`. MySQL gives each occurrence
  its own `server_index`. A read has one entry for each time that the SQL
  writes it: a call can write an argument more than once (`starts_with(note,
  k)` and the text of `lpad` on PostgreSQL and MySQL), with each let with
  `capture` lines that the argument reads, and the guard of a
  MySQL [`sum(Int)`](../language.md#mysql-project-sumint-forms) writes its
  operands three times. DuckDB repeats a parameter operand of a checked `Float`
  `+` or `-` twice and of a `*` four times
  ([SQL](duckdb-arrow-route-v1.md#sql)). On DuckDB and SQLite each of these
  entries is also a read in `reads`; on PostgreSQL and MySQL `reads` names the
  read once. SQLite repeats a parameter
  in and before a [checked `Float`
  operation](sqlite-project-v1.md#checked-float-results), which gives the
  counts, in the same way.
- `binding_obligations`: `[{"obligation": k, "kind", "subject", "parameters"}]`
  in rendering order, one per operation or count whose check waits for a
  binding, however often the SQL writes it. `kind` is one of three.
  - `int_range_representable`: the range of an Int result, on PostgreSQL and
    MySQL.
  - `text_result_width`: the width of a Text result, on PostgreSQL and MySQL.
    There it also covers the start and count of `substr` and the width and
    fill of `lpad`, whose own intervals the same check applies.
  - `structural_count_interval`: a window count argument (an offset from 0, a
    bucket count or position from 1, up to 2147483647 on PostgreSQL and
    9223372036854775807 on the other targets), or a frame offset or LIMIT
    (from 0 to 9223372036854775807). DuckDB also has this kind for the start
    and count of `substr` and the width and fill of `lpad`, and SQLite for
    the start and count of `substr`.

  One check has no entry: a `Text` default of `lag` or `lead` on MySQL is
  refused at binding above 16383 characters.
  `subject` is an expression ref for an operation and, for a count,
  the ref of its read above. On DuckDB, where the SQL has no `WITH` and an
  output is a `substr` or an `lpad` of a field and nothing around it, an
  argument of this call has the ref of that output instead
  (`{"kind": "export", "position": 1}`). `parameters` lists every parameter the subject
  depends on, directly or through scalar `let` bindings, and, for an operation
  of a query with relation lets, every parameter that a let reads (a let column
  reaches its readers without its reads); a count names only the parameter it
  reads. It may name a parameter whose value cannot change the check, never
  omit one that can.
- A generated requirement of kind `query_parameter` (rule R04, evidence
  `[{"parameter": j}]`) describes each rendered read, once on PostgreSQL and
  MySQL however often the SQL writes it.
- A read inside an ORDER BY key that repeats a SELECT item, including a
  constant leaf under `select distinct`, only matches the key to that item. It
  is not rendered, so it has no `reads` entry, R04 requirement or
  `parameter_uses` entry. A read in any other key is rendered in the key's own
  column and has all three.
- A value whose range or width cannot be proven without a binding keeps its
  declared carrier: an Int domain spans the full signed 64-bit range and a
  Text domain has `"max_characters": null`; on MySQL a bare Text read keeps
  storage `my_utf8mb4_text` and a Text operation result is `my_varchar` with
  `"length": null`, or `my_utf8mb4_text` where its other operands alone pass
  16,383 characters. A range or width that does not depend on a binding is
  still proven statically: `cutoff * 0` has domain `[0, 0]`, and a conditional
  takes its range or width from its branches. A MySQL Text operation proven
  wider than 16,383 characters has storage `my_utf8mb4_text` and that width.
  A binding fixes the exact domain without changing the SQL.

`fixed_values` still lists bind-safe literal slots only. A slot of the tag
`Decimal` has one more key, `parameters` with its `precision` and `scale`: the
digits of a number that is part of a value, and 65 and 30 for one that a
comparison, a `between` or an `in` list reads. In `--format text` a
v2 document prints its tag in the banner and adds a `parameters (N):` block
before `parameter_uses (N):` and a `binding_obligations (N):` block after it,
one canonical JSON line per record.

A `VERIFIED` PostgreSQL document whose selected table or query has a Collect
read (`name = collect r`) keeps its v1 or v2 tag. Its additions describe only
the nested field, so a document without one is byte for byte unchanged:

- `columns[i]` of the nested field is
  `{"ordinal", "label", "logical_type": {"kind": "collection", "name": null,
  "parameters": null, "element": [{"ordinal": j, "label", "logical_type",
  "nullable"}]}, "nullable": false, "representation": {"carrier":
  "pg_column_arrays_v1", "columns": [{"role": "count", "sql_symbol": k},
  {"role": "field", "child": j, "storage", "sql_symbol": k + 1 + j}]},
  "correspondence": {"collect", "use", "producer", "children", "export",
  "sql_symbol"}}`, with `result_origin` added when the relation ends in
  ORDER BY or LIMIT. `element` lists the collected let's fields in order with
  the `logical_type` and `nullable` of a flat column. A `sql_symbol` in
  `representation.columns` is the 1-based position of that physical column in
  the statement's result; `correspondence.sql_symbol` stays the field's 1-based
  logical position. The count column has the field's label and each array the
  child's label. The count is 0 for no rows, and then every array is SQL NULL;
  otherwise each array has `count` elements in `r`'s ORDER BY order, with no
  order promised inside a tie.
- A DuckDB document has the same `logical_type`, and one statement column for the
  field: `representation` is `{"carrier": "arrow_list_of_structs_v1", "fields":
  [...]}`, whose entries are the `storage`, `domain` and `nullable` of each child in
  order, and
  `correspondence` has the keys of a flat DuckDB column and `collect`. No rule
  below applies to it.
- Every `correspondence.sql_symbol` of a PostgreSQL document with a nested field, a flat column's
  included, is that column's 1-based logical position. A nested field with F
  `element` entries spans 1 + F statement columns, so a flat column's
  statement column is its `correspondence.sql_symbol` plus the F of each
  nested field before it: in `select: id, a = collect ks, other`, with two
  fields in `ks`, `other` has `sql_symbol` 3 and is statement column 5, while
  statement column 3 is the array of `ks`'s first field. In a document without
  a nested field the two positions are equal, as before.
- `requirements`: a `collection` requirement (each Collect read's whole bag,
  element order and container) has rule `R27`. The generated kinds
  `collect_lateral` (subject the Collect read), `collect_count` (the nested
  export), `collect_array` (each child export) and `collect_ordinal` (`r`'s
  ORDER) also use `R27`. Each `collect_lateral.evidence` contains exactly one
  object with `use`, `producer`, `terminal`, and ordered `children` typed local
  references. `use` is the actual expression-block read; `producer` names its
  definition; `terminal` is the complete result unit actually read by SQL (the
  unit's `result_boundary` range subject); `children` are its complete ordered
  exports. The public reader binds that association to the parsed SQL terminal
  and checks the nested column's producer against it. Repeated occurrences must
  agree; source definitions cannot be used as collected producers. The other
  generated R27 kinds retain empty evidence. This additive evidence changes
  existing Collect JSON bytes while retaining v1/v2 tags; strict readers must
  upgrade. It does not authenticate externally altered documents or source
  files. The lateral's aggregate SELECT and a
  `select distinct` let's ordinal wrapper each add a `read_only_select_bytes`
  (`R23`).
- `ranges` add the roles `collect_lateral_open`, `collect_lateral_close`,
  `collect_on_true`, `collect_count`, `collect_array`, `collect_array_order`,
  `collect_scope`, `collect_reference`, `collect_carrier_column`,
  `ordinal_window`, `ordinal_column`, `distinct_wrapper_open` and
  `distinct_wrapper_close`.

For the admitted PostgreSQL Unnest shape, the final `columns` remain scalar.
One right `LATERAL ROWS FROM` zips one `pg_catalog.unnest` per child array in
child-field order; the left collection's count/array slot is withheld from the
JOIN's physical SELECT and CTE header. Logical JOIN positions and requirement
identities retain that slot. The two original Unnest `collection` demands use
`R27`; generic JOIN/output and LEFT null-extension requirements keep their
existing rules. The corresponding range roles are `unnest_rows_open`,
`unnest_function`, `unnest_scope`, `unnest_array`, `unnest_function_close`,
`unnest_rows_close`, `unnest_columns_open`, `unnest_column`, and
`unnest_columns_close`. They add no document field or format version.

A PostgreSQL list operation of one row over a field `c.xs` that a Collect
read outputs (`len(c.xs)`, `sum(o.f for o in c.xs)`, with or without
`if TEST`, `sum(1 for o in c.xs if TEST)` and `any(TEST for o in c.xs)`) is
a scalar column. `len` reads the list's count column; `sum` is written
`CASE WHEN <count> IS NULL THEN NULL ELSE COALESCE((SELECT
CAST(SUM(CAST(<value> AS pg_catalog.int8)) AS pg_catalog.int8) FROM ROWS FROM
(pg_catalog.unnest(<array>), ...) AS "l" (<columns>) [WHERE <test>]), 0) END`
and `any` `CASE WHEN <count> IS NULL THEN NULL ELSE EXISTS (SELECT 1 FROM ROWS
FROM (...) AS "l" (...) WHERE <test>) END`. Its column's
`correspondence.computed_origin.kind` is `list_operation`, whose `operands`
are the generator's body and test (none for `len`). Its generated requirement
has the kind and subject kind `list_operation` and rule `R05`; a list `sum`,
the count `sum(1 for o in c.xs if TEST)` included, carries
`[{"overflow": "target_checked_signed64_narrowing"}]`, since PostgreSQL's
checked `bigint` SUM refuses a total past signed 64 bits with SQLSTATE 22003,
and `len` and `any` carry none. An element read `o.f` in the body or test is
an `expression` requirement with rule `R01`, as any other column read. The
additive `ranges` roles are the
`expression_range` role `list_operation`, the `identifier` roles
`list_scope`, `list_count`, `list_array`, `list_rows_scope` and
`list_column`, and the `syntax` roles `list_open` (`CASE WHEN `),
`list_present` (` IS NULL THEN NULL ELSE `), `list_sum_open`
(`COALESCE((SELECT CAST(SUM(CAST(`), `list_sum_cast`
(` AS pg_catalog.int8)) AS pg_catalog.int8)`), `list_any_open`
(`EXISTS (SELECT 1`), `list_rows_open` (` FROM ROWS FROM (`),
`list_function` (`pg_catalog.unnest(`), `list_function_close` (`)`),
`list_alias` (`) AS `), `list_columns_open` (` (`), `list_columns_close`
(`)`), `list_where` (` WHERE `) and `list_close` (`), 0) END` after a `sum`,
`) END` after an `any`). A consumer that closes these sets refuses such a
document. No MySQL document has one: the Collect read is refused first
(PIE-B1003 `collect_not_admitted`).

In `--format text` the nested field is one record line of the `columns`
block, like any other column.

A v2 document is a template; it carries no parameter value. A binding (the
execution API's `parameters`, see [Execution](../execution.md#parameters))
gives every parameter one value, derives the query again and keeps the SQL
text byte for byte. It checks each `binding_obligations` entry by its `kind`;
a consumer refuses a `kind` it does not know instead of skipping it.

### CTE columns

Every column of a CTE has its name once, as the label in the CTE's SELECT: a set
operation takes the labels of its first SELECT. Only the CTE of rows of `values` and
that of a table function, whose columns have no label, have a column list after the
name: the `syntax` role `cte_columns_open` (` (`) and the `terminal_column` identifiers.
The body opens with `cte_body_open`: ` AS (`, or on PostgreSQL, for a relation that it
[keeps apart or stores](../language.md#relations-that-pietto-has-the-server-store),
` AS (WITH "__pietto_apart" AS (SELECT 1) ` or ` AS MATERIALIZED (`. After a list it has
the `)` of that list in front.

A SELECT reads its relation under the alias `s<n>`, `t<n>` or, in a `let` with a `capture`,
`b<n>`. On MySQL it is `__pietto_input<n>_<digest>` instead, with `<n>` counted from 1 in the
statement and eight hex digits of a SHA-256 of the tables below, where MySQL could take a
key of that SELECT for one of its outputs
([the rule](../language.md#names-that-a-mysql-project-keeps-apart)). The roles of the
tokens (`stage_scope`, `join_scope`, `relation_scope`, `result_scope` and those of the reads)
are the same.

### Columns that nothing reads

The PostgreSQL and MySQL SQL leaves out each column of a CTE that nothing reads, and each
CTE that only such columns read ([the rule](../language.md#columns-that-nothing-reads)).
The others keep their labels, so those of a CTE can have gaps: `"c0"`, `"c5"`. `columns`,
`binding_obligations` and the plan's facts do not change. `ranges`, and the entries of
`requirements` whose `denominator` is `generated`, tell only of what the SQL holds.

### Measures

On every target, a VERIFIED table or query has `measures` when it reads
a [model measure](../language.md#models-paths-and-measures) itself. A read
inside another table, query or relation `let` contributes no plan to its
reader. A `total` of a plain aggregate alone also gives no such member. The text output gives it as one line of canonical JSON
after the `ranges`. [`explain --lineage`](lineage-v1.md#measures) shows the same member for every table
and query, without a target.

| Member | Meaning |
| --- | --- |
| `plan` | `"direct"`: every measure is computed in the one SELECT of the query; `"merged"`: in [several](../language.md#measures-of-several-relations-in-one-query), which a SELECT over them joins on the GROUP BY keys and, for [subtotals](#grouping-sets), the grouping set, and always where the query has a [total](../language.md#totals-and-shares) |
| `group_keys` | the GROUP BY keys, each once, by the names that the query gives them. If two different keys end in the same field name, their written paths distinguish them here, in `total_by` and in `totals[].by` |
| `branches` | the SELECTs that compute measures, in the order in which they are joined; the first has a row for each group. `branch` is the number of each |
| `branches[].strategy` | whose rows its aggregates read: `"direct"`, those of the query; `"grain"`, those of the query that reach the measure's relation; `"distinct_keys"`, those of the measure's relation, once for each group and key; `"spine"`, none: it holds the groups alone, where no other branch has them all |
| `branches[].anchor` | the relation of these rows: `binding` the input of the query and `path` the names from there, and `relation` with `module`, `kind` and `name` |
| `branches[].grain_key` | the key by which `"distinct_keys"` names each row once: `fields`, and `name`, null where the proof uses no `unique(...)` with exactly these fields, as for the GROUP BY keys of a table; null for every other strategy |
| `branches[].reverse` | for `"grain"`, each path to many rows on the way to the relation: `from`, `path`, and `key`, the declared key by which a row there reaches one row back; else an empty array |
| `branches[].covers_groups` | whether it has a row for each group |
| `branches[].total_by` | only on the branches of a total, after those of the groups: the GROUP BY keys after its `by`, present in every set, in the order of `group_keys`; an empty array for `total(m)`. The strategy, the paths and the keys are those of `m` in a query with these keys |
| `branches[].joins` | each path that the branch reads: `from` the input and `path` the names from there, `cardinality` `"one"` or `"many"`, and `key` the declared key that says one, with `name` and `fields`; null where no declared key is needed or none says it |
| `outputs` | each read of a measure, in the order of the query: `output` the output that it is part of, null in `having`; `member` with `module`, `model` and `name`; `read` as the query writes it, the measure in `total(m)` and the share for the measures that it reads; `branch` the one that computes it, null where it takes values of several; `aggregate`, null for a measure that is not written as one aggregate, such as a sum of two or the name of another measure; `empty` the value of that aggregate over no rows, null for None and where `aggregate` is null; `additive`, and `overlap_keys`, the keys by which one row of a relation whose rows the measure adds up can be in several groups, so that the groups do not add up to the whole: among them each key that a grouping set of `rollup`, `cube` or `grouping sets` leaves out. The very key that the path of a measure compares is there too, as `customer_id` for `customer.customer_count` beside `group by customer_id`, although these groups add up |
| `totals` | one entry for each set of keys that a total has, in the order in which the query first reads one: `by` the keys, `join` `"cross"` where there are none, else `"keys"`, and `branches` the numbers of the branches that compute it; an empty array without a total |

If a measure defines `population = total(count())`, its `member.name` is
`population`. When an expression uses the same inline aggregate in a group
and in a total, both reads name that member and retain their own branch
numbers. A reference to a separately declared measure keeps that measure's name.

#### Adding groups in a model request

The `measures` plan of a [request](request-v1.md) also has `rollups`.
It lists the selected model measures in selection order, including
selections under an alias. A calculation written in the request itself,
such as `adjusted = order_count + 1`, has no entry. Never infer that a
missing entry permits summation.

Each entry has the selected label in `output`. Use `rollup` and
`reason` together to decide how to get an overall value.

| `rollup` | `reason` | What the compiler established |
| --- | --- | --- |
| `sum` | `disjoint` | One exact sum or count, possibly through a model alias. No input row can contribute to two groups. |
| `recompute` | `overlap` | A sum or count can read the same input row in multiple groups. |
| `recompute` | `precision` | The sum lacks an exact result type (`Int`, `Decimal` or `Duration`). Grouping can change a `Float` result. |
| `recompute` | `ratio` | The outer calculation divides two expressions. Compute it at the requested grain. |
| `recompute` | `global_total` | A single aggregate already covers the rows across groups. |
| `recompute` | `aggregate` | A different aggregate, such as an average or distinct count, has no sum rule here. |
| `recompute` | `expression` | The expression has no proven sum rule, even when its inputs do. |

Summation concerns the contribution of rows. It requires every group
exactly once under the same row filters. A page or a `having` filter may
omit groups. Preserve the result's scale and stay within its range.
To recompute, request the same measure with the desired dimensions,
using an empty dimension list for the whole report.

`components` lists aggregate uses in the expanded expression's order. Each
`contribution` is a zero-based index into `measures.outputs`. A single
read can supply several components. The `role` is `value` for the entire
aggregate, `numerator` or `denominator` for an input to the outer
quotient, and `input` for other calculations. Constants supply no
aggregate. `aggregate` is `sum`, `count` or `other`. `scope` is `group`
or `global_total`. Each component has its own `overlap_keys` in group
order, computed from the rows of that aggregate. The read keeps the
union of those keys. See [the orders example](../models.md#can-i-add-the-groups).

### Grouping sets

A VERIFIED document of a query whose own GROUP BY has several
[grouping sets](../language.md#subtotals-and-totals) has the member `grouping_sets`, on each
target; every other document has none, that of a query over such a query included. The text
output gives it as one line of canonical JSON after the `ranges` and `measures`.

| Member | Meaning |
| --- | --- |
| `keys` | the distinct GROUP BY keys, as the clause writes them first |
| `sets` | the sets that `rollup`, `cube` and `grouping sets` give together, each as the list of its keys; `[]` is the total of all rows |
| `outputs` | each output that is a key or a flag alone, in the order of the query: `output` its name, `function` null for a key, `"grouping"` or `"grouping_id"` for a flag, and `keys` the key, or the keys that the flag names |

An output that computes something of a key or a flag, such as a label, is not in `outputs`, and
neither is a flag that is the same in every row, as that of a key which every set has.

### Text literals

In PostgreSQL and MySQL project SQL a Text literal whose characters are all ASCII
letters, digits, spaces or one of `_-.,/+()&#=` stands between quotes as it is, a
date beside a `Date` too: `CAST('MAIL' AS pg_catalog.text) COLLATE "C"`, and in a comparison
that takes the [collation of a column](../language.md#text-collation)
`CAST('MAIL' AS pg_catalog.text)`. Every other
text is escaped as a whole, so that a quote, a backslash, a brace, a percent sign, a
colon, a question mark, a dollar sign, a semicolon, a backtick or a control character
of it reaches no driver, shell or template: the octal escapes of its UTF-8 bytes on
PostgreSQL (`E'\173\173'`) and their hexadecimal digits on MySQL (`X'7b7b'`).

On MySQL a text between quotes that holds a letter or ends in a space has the introducer
`_binary`: `CAST(_binary'MAIL' AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin`.
Without it MySQL, where it asks whether two expressions of the statement are one, would
compare `'MAIL'` with `'mail'` under the collation of the client's connection
([why](../language.md#mysql-texts-without-a-column)).

Where MySQL could compare
[two texts of a statement under the collation of a column](../language.md#mysql-two-constants-of-a-column),
the equality of that column has the operator ` IN (` or ` NOT IN (` and ends in the `syntax`
role `float_comparison_null` (`, NULL)`), and a range of one text is two comparisons with
`float_comparison_bound` (` AND `) between.

## Input File Object

Every selected project source has:

```json
{
  "path": "models/users.pietto",
  "kind": "source",
  "status": "parsed"
}
```

| Field | Type | Rules |
|---|---|---|
| `path` | string | Normalized project-relative source identity |
| `kind` | string | Always `"source"`: a selected `.pietto` source |
| `status` | string | `"parsed"` or `"error"` |

`parsed` means the file was read and its frontend parse completed without a
parser error. It may still participate in later semantic diagnostics.

`error` means the file could not be read/decoded or had parser error
diagnostics. Source-read failures are represented in `cli_errors`; parser
failures are represented in `diagnostics`.

The initial v2 design does not expose `loaded` or `skipped`. The project
frontend parses every readable selected file, and whole-project stage gates
avoid ambiguous skipped states.

Inputs are ordered by normalized project-relative path. If root,
configuration, or path selection fails before a file set exists, `inputs` is
empty.

## Diagnostic Object

JSON v2 preserves the v1 diagnostic fields and adds one required array:

```json
{
  "code": "PIE-S2705",
  "severity": "error",
  "message": "Imported declaration is private or not exported: shape Private from \"models/b.pietto\"",
  "location": {
    "path": "models/a.pietto",
    "line": 2,
    "column": 11,
    "end_line": 2,
    "end_column": 18
  },
  "suggestion": null,
  "related_locations": [
    {
      "message": null,
      "location": {
        "path": "models/b.pietto",
        "line": 1,
        "column": 1,
        "end_line": 2,
        "end_column": 12
      }
    }
  ]
}
```

The v1 fields retain their meanings:

- `code`;
- `severity`;
- `message`;
- `location`;
- `suggestion`.

`related_locations` is always present and may be empty. Each related-location
object has:

- `message`: string or null;
- `location`: a complete non-null location object.

An explicit-module (schema 2) check fills it for the module graph, import
binding and module resolution diagnostics that have another side, such as the
declarations an import binding collides with or the target of a re-export, in
their computed order and with a `null` message. A PIE-S2333 of an aggregate or a window that
reads a stored row more than once has each JOIN that repeats the rows, or the output of the
window whose value several rows show, also in another module. Other diagnostics, including
every legacy-flat (schema 1) diagnostic such as a cross-file PIE-S2001
duplicate, keep an empty array.

Project source and configuration paths are normalized project-relative paths.
Root-level failures without source coordinates remain CLI errors rather than
fabricated compiler diagnostics.

Diagnostics use the deterministic stage, file, producer, and related-location
ordering described under [Ordering](#ordering), which states how far it is
promised across releases. Modern parser rewrite
suggestions and relationship/ANY failures use this same object; actual source
locations refer to the accepted authored text. Query-local row aliases, local
ANY binders and shape-template identities do not add public fields or collapse
repeated diagnostics by spelling.

## CLI Error Object

JSON v2 retains the v1 object shape:

```json
{
  "kind": "config_schema",
  "message": "Unknown key: project.dialcet",
  "path": "pietto.toml"
}
```

The fields `kind`, `message`, and `path` are always present. `path` is a string
or `null`. CLI errors do not receive fabricated `PIE-*` codes.

The table covers project commands with the same error object. Contract,
selector and output errors concern SQL emission. `check --project` needs
no contract, selector, dialect or output path.

| Kind | Meaning |
|---|---|
| `usage` | Recognized project JSON command has invalid or missing arguments |
| `unsupported_dialect` | The original project design used this kind for an unsupported dialect. Project `emit-sql` reports an invalid `--dialect` as `usage`. Single-file `emit-sql` uses `unsupported_dialect`. |
| `project_root` | Explicit root is missing, invalid, inaccessible, or not a directory |
| `config_read` | `pietto.toml` cannot be read, or, for a `schema_version = 4` package root, the root's or a dependency's `pietto-package.toml` |
| `config_parse` | TOML syntax is invalid, the bytes of `pietto.toml` are not UTF-8, or it starts with a UTF-8 byte-order mark; for a `schema_version = 4` package root, the same for the root's or a dependency's `pietto-package.toml` |
| `config_schema` | Parsed configuration violates the strict schema, including, for a `schema_version = 4` package root, the root's or a dependency's `pietto-package.toml` |
| `project_path` | A configured or selected path violates project path policy, including, for a `schema_version = 4` package root, a dependency cycle or conflict of its package tree (at the declaring package's `pietto-package.toml`, with the message `explain --project` gives it), two package modules of two packages at one project-relative path or in one physical file (naming both, at the later one), and a dependency path that resolves to no valid project path (naming its occurrence, at the declaring package's directory joined to the path as written); in project `emit-sql` and project `explain` relation columns, also a selected source or source directory whose name is not valid UTF-8 where a path in the document would name it (its SQL request or a relation's `module`, a diagnostic or blocker located in that file, which the document then leaves out, or another input error about it, whose `path` is then null); a message that names it shows it escaped (`\udcff`) and is kept |
| `project_glob` | A pattern is invalid or source selection fails |
| `project_resource` | A project discovery, loading, or presentation budget is exceeded, including TOML in `pietto.toml` or a package manifest nested too deeply to load, and, for a `schema_version = 4` package root, a package directory, root or dependency, that is missing or inaccessible, and a package whose content no longer matches its pinned `sha256`; in project `explain` relation columns, also a column fact that is unavailable (`Project relation columns are unavailable.`) |
| `source_read` | A selected source cannot be read or decoded, including, for a `schema_version = 4` package root, a package module over the size limit or not valid UTF-8 (with the message `explain --project` gives it, at the module's project-relative path) |
| `output_path` | Project output path fails safety validation |
| `output_write` | Atomic project output write or replacement fails, or the output file is read-only or belongs to another user |
| `emission_contract_read` | Project `emit-sql`: the `--emission-contract` file cannot be read safely, because its path is not a normalized project-relative path, or it escapes the root, is a symbolic link, is not a regular file, is absent, exceeds 1 MiB, or changes while it is read; `path` is null for a path that is not valid UTF-8. `pietto import`: the contract does not read or does not fit [the target](../import.md#check-the-limits), or a `--from` table that supplies a key [does not fit the contract](../import.md#give-the-keys-of-the-tables) |
| `emission_contract_schema` | Project `emit-sql`: the contract is not valid UTF-8 JSON of the contract schema, or its target family differs from `--dialect`, which is looked at first: the message then names both targets and the commands that draft a contract for `--dialect`. `pietto import convert`: a key of the contract is missing or unexpected, or a value has the wrong form |
| `snapshot_format_mismatch` | `pietto contract draft` and `check`, and `pietto import convert`, only: a `--from` file that holds JSON, or an `--against` file, is not a [`pietto.catalog-snapshot.v1`](contract-snapshot-v1.md#the-snapshot) document, or a file cannot be opened or read |
| `snapshot_dialect_mismatch` | `pietto contract draft` and `check`, and `pietto import convert`, only: a snapshot of another target than `--dialect` (draft, import), than `--target` (import with `--dialect tsql`) or than the contract's `target` (check) |
| `snapshot_limit_exceeded` | `pietto contract draft` and `check`, and `pietto import convert`, only: a snapshot, or another file that `draft` reads as text, over 16 MiB |
| `draft_input_not_admitted` | `pietto contract draft` and `pietto import convert` only: a `--from` file is none of the [other inputs](contract-snapshot-v1.md#other-inputs) of `--dialect` or is over their limits, or a `--queries` file holds a statement that is not read, or the relations of the inputs do not fit in one new module |
| `draft_input_mismatch` | `pietto contract draft` and `pietto import` only: two inputs describe one relation, or the server, differently, or a dbt catalog lists a relation under another name than the manifest |
| `draft_relation_conflict` | When `pietto contract draft` or `pietto import convert` drafts sources, a connector still matches several relations after consulting its old entries, those entries identify conflicting tables for that connector, only namesakes of the table identified by a matching entry remain, or a new DuckDB module would give two tables the same Arrow key |
| `emission_selector` | Project `emit-sql` only: no declaration or more than one matches `--module`, `--kind` and `--name`, or, on a `schema_version = 4` package root, `--module` names a module of a dependency package without `--kind check`; a selector inside the contract has an empty `module` or `name` or a `kind` other than `source` (the path names that key), matches no source or several, or repeats another source description's; a source's field has an ordinal that is not a unique integer from 0 to its last field, or a name other than its shape field's at that ordinal; or a premise's `scope` names no expression site of its source |
| `catalog_selector` | [`describe`](semantic-catalog-v1.md#scope-and-exit-codes) found no model matching the selectors |
| `request_input` | Project `emit-sql --request` could not read the request or rejected the document. [Request errors](request-v1.md#the-result) have a line and column for a malformed item, but none for a missing member or unreadable file. |

The design retains `output_path` and `output_write` rather than introducing a
less precise `project_output` umbrella kind.

Some kinds, including `usage` and `output_write`, also occur in
[single-file JSON](cli-json-v1.md#cli-error-object). The project-specific
kinds do not extend that contract.

## Artifact Object

This section, [Output Metadata](#output-metadata) and
[Partial-Result Policy](#partial-result-policy) keep the first project CLI
design of Phase 8, which the shipped commands superseded: no command writes
an `artifacts` array or an `output` object in a JSON v2 document, and
`check --project`'s document has neither. Project `emit-sql`'s documents,
outputs and write failures are those of
[Project Invocation](#project-invocation) and
[Emit-SQL Result](#emit-sql-result).

Every project artifact uses:

```json
{
  "kind": "relation",
  "name": "active_users",
  "source_path": "queries/active_users.pietto",
  "source_definition": "active_users",
  "sql": "SELECT ..."
}
```

The object preserves current artifact fields:

- `kind`;
- `name`;
- `sql`.

It adds:

- `source_path`: normalized project-relative source identity;
- `source_definition`: source-level definition name that produced the
  artifact.

The first project model has no module identity, so there is no `module` field.
There is no redundant `ordinal`; array order is the normative artifact order.
Dialect identity remains the top-level `dialect`.

Artifacts follow normalized file order, file-internal definition order, and
backend artifact order.

## Output Metadata

This section records the superseded [Phase 8 proposal](#artifact-object).

The first project CLI design supports only one optional combined SQL output
file. Artifact-directory output is deferred.

Without `--output`:

```json
"output": null
```

With a requested output:

```json
{
  "path": "out.sql",
  "written": true
}
```

The fields retain their v1 types and general meaning.

Project output must:

- be explicitly requested;
- reject the config file, every source, and symbolic or hard-linked aliases;
- use deterministic combined artifact ordering;
- use an atomic same-directory replacement strategy;
- preserve an existing destination after compiler or write failure;
- write nothing when any project compiler error exists.

Directory artifact layout, naming, collisions, and atomic directory
replacement require a later design.

## Partial-Result Policy

This section describes the superseded [Phase 8 envelope](#artifact-object).
For current batch behavior see [Project Invocation](#project-invocation).

Project CLI results are whole-project results:

- parser, semantic, IR, or backend error diagnostics produce
  `ok: false`;
- compiler error results contain zero `artifacts`;
- compiler error results never write project SQL;
- when output was requested, compiler error results use
  `"written": false`;
- no partially generated SQL is represented as a successful project artifact.

If complete SQL generation succeeds but output-path validation or writing
fails, the JSON result may retain the complete ordered artifacts while
reporting `ok: false`, the relevant CLI error, and `"written": false`. Those
artifacts are complete compiler output, not a partial project compile.

Best-effort partial semantic analysis for editor use is part of the alpha
[`pietto lsp`](../editor-lsp.md) contract and does not weaken CLI project
behavior.

## `ok` Semantics

Project JSON v2 uses the established rule:

- `false` if any diagnostic has severity `"error"`;
- `false` if `cli_errors` is non-empty;
- `true` for empty, warning-only, or info-only diagnostics when
  `cli_errors` is empty.

`ok` does not encode the numeric process exit status.

## Ordering

The significant array order is:

- `inputs`: normalized project-relative path order;
- `diagnostics`: deterministic project stage/file/producer order; in an
  EXPLICIT_MODULES check, a diagnostic equal to an earlier one in code,
  severity, message, location and suggestion is reported once, at its first
  position. From `0.2.3` the order of an EXPLICIT_MODULES check's stages,
  and so of different relations' errors, the order of different files'
  diagnostics in its semantic analysis, and within one relation the order
  of its errors of different checks are promised only as far as the
  [order of diagnostics](diagnostics.md#order-of-diagnostics) states;
- `related_locations`: normalized path and source-position order;
- `cli_errors`: deterministic validation/processing order;
- `artifacts`: normalized file, source-definition, and backend order, in
  the superseded design of [Artifact Object](#artifact-object) only.

Object member order and insignificant JSON whitespace are not compatibility
guarantees.

## Security And Privacy

The project interface must guard against these risks.

- canonical absolute project-root leakage;
- configuration and source path confusion;
- root errors incorrectly attributed as source diagnostics;
- project paths escaping the selected root;
- partial SQL writes after project errors;
- source/output aliases through symbolic or hard links;
- overloading or silently changing JSON v1;
- unbounded inputs, diagnostics, artifacts, SQL, or JSON output;
- traceback or internal exception leakage;
- secrets entering JSON if configuration ever grows beyond the strict
  no-secret contract.

Logical `"."` roots, project-relative paths, strict error categories,
whole-project artifacts, atomic output, bounded result sizes, and standard JSON
serialization are required controls.

## Non-Goals

This section records the scope of the original design, before the commands
above shipped. Phase 8 Slice 5 excluded the following changes.

- project CLI implementation or `--project` option;
- CLI command, flag, exit-code, stream, or text-output change;
- JSON v2 serializer, model, or runtime output;
- JSON v1 field, type, meaning, or error-kind change;
- configuration loading or `pietto.toml` file;
- root discovery, path traversal, or glob expansion;
- project or multi-file compiler;
- module, import, or include syntax;
- parser, semantic, IR, or SQL backend behavior change;
- SQLGlot integration, MySQL support, or SQL feature expansion;
- SQL execution, database connection, connector execution, or schema
  introspection;
- runtime server, Web UI, watch mode, or LSP/editor behavior;
- `compile_to_ir()` or `compile_to_sql()`;
- test, fixture, dependency, grammar, generated parser, or lockfile change.

## Implementation Prerequisites

The original Phase 8 plan called for tests covering the following cases,
including its superseded artifact proposal.

- every existing single-file command and JSON v1 key set remaining unchanged;
- positional directories not activating project mode;
- explicit project invocation and positional input mutual exclusion;
- no implicit project-root discovery;
- required project configuration and dialect precedence;
- exit `2` for usage, config, root, path, source-read, and output errors;
- exit `1` for project parser, semantic, IR, and backend diagnostics;
- exactly one JSON v2 document, final newline, and empty stderr for handled
  results;
- logical project root and stable project-relative input paths;
- config/root/path/source-read CLI error kinds and attribution;
- input `parsed` and `error` statuses;
- cross-file related diagnostic locations and deterministic ordering;
- artifacts with source identity and deterministic ordering;
- zero artifacts and no output write after any project compiler error;
- complete artifacts retained after output-path or write failure;
- output alias protection and atomic old-file preservation;
- output, diagnostic, artifact, and JSON size budgets;
- manually reviewed JSON v2 golden fixtures after implementation;
- no SQL execution, database, connector, schema, network, or runtime behavior.

Project behavior remains explicit and compiler-only. Current path, resource,
and trust boundaries are summarized in [Projects and packages](../project-package.md).

## Related Documents

- [CLI JSON schema version 1](cli-json-v1.md)
- [Pietto project configuration v1](pietto-config-v1.md)
- [Current projects and packages](../project-package.md)
- [Project relation columns v1](project-relation-columns-v1.md)

### Additional project emission forms after 0.1.6

JOIN SELECT projections admit the existing row-expression rules for conditional
expressions, literal-list membership, reviewed casts and scalar calls, and
inclusive comparison chains. This adds no JOIN kinds, key domains, arbitrary
ON expressions, or new joined LET/WHERE forms. Their existing diagnostics and
result nullability rules remain in force.

On PostgreSQL, MySQL, DuckDB and SQLite, `Date`, `Timestamp`, `Instant` and
`UUID` columns take part in every set form. `union all` compares no rows and keeps
every copy. The other five compare [equal rows](../language.md#equal-rows-of-a-set):
of a row that two operands hold m and n times, `intersect all` keeps min(m, n)
copies and `except all` max(m - n, 0). An operand of another type,
such as a `Date` beside a `Timestamp`, is PIE-S2343.

A finite Float compares, groups, deduplicates, orders and joins by Float
equality (`-0.0 == 0.0`) on PostgreSQL, in every set form included; after
`0.1.10` it is also a window partition and order key, a `string_agg` order
key and a FULL JOIN equality there. On MySQL, comparisons, `in` and `not in`,
`nullif`, FULL JOIN equalities, relation
ORDER BY, every set form, GROUP BY, DISTINCT and window partition and order keys
emit ([Float values](../language.md#float-values)). A window
`percent_rank`/`cume_dist` result compares on both targets, is a DISTINCT,
GROUP BY and window key on both and stands in every set form; after `0.1.10`
PostgreSQL also takes it as an ORDER key, which MySQL keeps BLOCKED. A key,
or a UNION DISTINCT, INTERSECT or EXCEPT column, that
[comes from a deviation](../language.md#float-values) is BLOCKED on MySQL with
`PIE-B1003`. A zero that
stands for a class of equal rows is always `0.0`
([one zero](../language.md#one-zero)): on PostgreSQL and MySQL the additive
`syntax` role `one_zero` (` + 0e0`) ends a Float group key, a column of a DISTINCT,
a `min` or `max` of a group or a window inside its `aggregate` or `window` range,
and on PostgreSQL a column of each operand of a set other than UNION ALL and an
ORDER BY key of a DISTINCT. Its subject is that of the token before it. SQLite
SQL has the same bytes under `syntax` and `guard`, as DuckDB's.

Where the SQL names the binary collation of a `Text`
([when it does](../project-package.md#text-collation)), ` COLLATE "C"` or
` COLLATE utf8mb4_0900_bin` after the value is one additive `ranges` entry of the
`syntax` role `collate_binary`, whose subject is that of the value. A MySQL
statement that shows such a GROUP BY or DISTINCT key writes
`ANY_VALUE(x) COLLATE utf8mb4_0900_bin`, with the `syntax`
roles `text_key_open` (`ANY_VALUE(`) and `text_key_close` (`)`) before `collate_binary`.

A MySQL [Float key](../language.md#mysql-float-keys) is written `x + 0e0` in
GROUP BY and PARTITION BY, and `ANY_VALUE(x) + 0e0` where its statement shows it, the sum in the role `one_zero`; an ORDER BY key is
`ANY_VALUE(x)`. The additive `ranges` roles are the `syntax` roles
`float_key_zero` (` + 0e0`), `float_key_open` (`ANY_VALUE(`) and
`float_key_close` (`)`), whose subject is that of the column between or before
them. A MySQL DISTINCT with a Float has no `DISTINCT` token: after its FROM
stand the `syntax` role `distinct_group_by` (` GROUP BY `, with the subject that
the `DISTINCT` token has) and one column for each output, with the `syntax`
roles `distinct_separator` (`, `) and `distinct_qualifier` (`.`) and the
`identifier` roles `distinct_scope` and `distinct_column`.
A MySQL DISTINCT that
[an index can answer wrong](../language.md#mysqls-groups-over-an-index) has the same
roles, and after them the `syntax` role `distinct_having`
(` HAVING COUNT(*) > 0`, with the same subject). Groups that an index can answer wrong too, as
the MySQL statement computes no value of them, end in the `syntax` role `group_having`, with
this text and the subject of `group_by`.
The last SELECT of a MySQL statement that is a DISTINCT with an `order by`
[sorts its rows after it has them](../language.md#the-order-of-distinct-rows-on-mysql).
Without a `limit`, one whose outputs hold a key of its one source has the roles from
`distinct_group_by` on. Any other DISTINCT stands in a derived table: the statement's columns
are the `identifier` roles `sorted_scope` and `sorted_column` around the `syntax` role
`sorted_qualifier` (`.`), then `alias` and `label`; ` FROM (` is the `syntax` role
`sorted_open`; each column of the DISTINCT has its name in the `identifier` role `sorted_name`
in place of `label`; and after its last token, that of its `order by` or its `limit_value`, stand
the `syntax` role `sorted_close` (`) AS `), the `identifier` role `sorted_table` and the tokens
of the `order by` once more, whose keys have the `sorted_*` roles and whose items have an
`order_item` range of their own.
In a MySQL project, a plain DISTINCT whose only extra column is `row` uses the same
derived table. The outer SELECT adds `1` in the `kept_row` role before `sorted_open`.
Any ORDER BY and LIMIT stay inside the derived table.

Where MySQL may look one side of a Float `==`, `!=`, `same_value`, `in` or
`not in`, or a value of a range, up in a temporary table, each operand is written
`x + 0e0` ([where](../language.md#mysql-float-equality)). The additive `ranges`
role is the `syntax` role `float_comparison_zero` (` + 0e0`), whose subject is
that of the comparison; it stands after each operand, a constant and the bounds
of a range among them, and, in a relation read `x in r`, after `x` and after the
column of `r`.

Elsewhere, where a MySQL statement holds an ORDER BY, a `MIN` or a `MAX`, a test
that a Float equals a value which can be zero
[is written another way](../language.md#a-float-equality-that-mysql-answers-from-an-index):
as `(x >= v AND x <= v)`, as `(x IN (v, NULL))` where `v` is a parameter, as a
comparison of two sums `x + 0e0`, or a range as `(v BETWEEN x AND y + 0e0)`. Its
additive `ranges` roles, whose subject is that of the test, are the `syntax` roles
`float_comparison_bound` (` AND `, or ` OR ` between `<` and `>`),
`float_comparison_null` (`, NULL)`) and `float_comparison_zero` (` + 0e0`).
An operand that such a form writes twice has a range for each place.
