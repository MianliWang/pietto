# Recompile a project with optional reuse

Use `pietto-cache` when repeatedly inspecting the same explicit-module
project. It runs locally on Linux. The installed CLI, Python API, MCP
adapter and migration tool neither create nor consult this cache.

## Try a session

From the checkout root, build a release binary. Run the same batch twice.

```sh
cargo build --locked --release --manifest-path tools/pietto-review/Cargo.toml --bin pietto-cache
tool=tools/pietto-review/target/release/pietto-cache
printf 'compile\ncompile\n' | "$tool" --session \
  --project examples/projects/postgres --dialect postgres \
  --emission-contract contract.json
```

If Cargo uses a custom target directory, set `tool` to its
`release/pietto-cache`. A session accepts one `compile` per line (LF
or CRLF). Each request returns the JSON document of
`pietto emit-sql --project … --all --format json` on stdout and, by default,
a one-word reuse status on stderr. Read both streams as you go. Check the
document's batch and item statuses on every response. EOF ends a session
successfully even if a query failed. An invalid request, or a stream that
cannot be written, ends it with exit 2. Without `--session`, the process
returns the batch exit code.

Select `postgres`, `mysql`, `duckdb` or `sqlite`. Add any exact filters
`--module main.pietto`, `--kind query` (or `table`, `check`) and `--name order_totals`.
The optional `--literal-policy` and `--rewrite-rules` use the compiler's
existing values. The defaults are `preserve` and `v2`. The tool accepts
only UTF-8 arguments, one value per flag. It has no output-directory mode
and no `--set`: a top-level constant keeps the value in its source.

## Reuse across processes

Add `--cache-dir` only for a dedicated private directory on a trusted
local filesystem, outside the project. For example, from the same shell, run the following commands.

```sh
store=$(mktemp -d)
for pass in 1 2
do
  "$tool" --cache-dir "$store" --project examples/projects/postgres \
    --dialect postgres --emission-contract contract.json
done
```

| Status | Meaning |
| --- | --- |
| `cold` | A new document was compiled with no disk store selected. |
| `miss` | No matching entry. A successful compile refreshes the slot. |
| `memory` | The session returned its last matching successful document. |
| `disk` | The matching document passed the local record checks. |
| `bypass` | Reuse was unavailable, or the tool could not save the result. Consult the document for the compiler outcome. |

**The store contains readable SQL and may contain literals and project
details.** Keep the directory private to its owner. Anyone with access
to the owner's files may read or replace both the secret and the entry.
Never use a checkout, shared storage, downloaded cache, secret store or
any directory with other contents. Choose a new directory for a different
trust domain. Stop clients before discarding that dedicated directory.
No other process needs it to compile.

The directory must be new or empty at initialization and accessible only
by its owner. One private format record (`key.v1`) and one result
(`batch.v1`, at most 64 MiB of JSON plus a 32-byte tag) survive a normal
write. There can also be one reserved `pending.v1` during replacement or
after interruption. Writers use a nonblocking directory lock and atomic
rename. A busy, unavailable or damaged store never makes compilation
depend on a successful cache read. A bad result is recomputed. A broken
key or unexpected file type may require choosing a fresh directory.

## Explain a hit or miss

Add `--explain-cache` to either mode to get more detail on the same stderr
line. It leaves the batch JSON, exit codes and cache identity unchanged.

```sh
printf 'compile\ncompile\n' | "$tool" --session --explain-cache \
  --project examples/projects/postgres --dialect postgres \
  --emission-contract contract.json > /dev/null
```

```text
cold inputs=1 change=first reason=no_store
memory inputs=1 change=none reason=last_success
```

`inputs` counts all selected, trusted source files. Even with `--module`,
`--kind` or `--name`, the compiler checks the full project. A module two
imports away can change the SQL. Even an unrelated selected file changes
the source list or digests in the batch document when you add or edit it.

`change` compares with the last eligible success **in this process**.
`first` means there is no such success yet, even on a disk hit. `none`
means the full identity matched. Otherwise the first difference wins,
in the following order.

| Change | What changed |
| --- | --- |
| `root` | The pinned project root. |
| `sources` | The ordered selection, paths or contents of the source files. |
| `physical` | A protected input path or file identity, as when an editor replaces a file with identical bytes. |
| `contract` | The contract bytes, with the preceding parts unchanged. |

With no complete eligible identity, `inputs` and `change` are `unknown`.
Failed requests keep the last successful comparison point.

| Reason | Meaning |
| --- | --- |
| `last_success`, `verified_entry` | The session or the authenticated disk entry supplied the batch. |
| `no_store` | No disk directory was requested. |
| `no_matching_entry` | No reusable entry was obtained. The successful batch was saved. |
| `store_unavailable` | The store could not save this success, for example because it was busy. |
| `preparation_failed`, `batch_failed` | Project preparation or batch emission failed. See stdout for the compiler diagnostics. |
| `package`, `incomplete_identity` | A package project or incomplete input evidence ruled out document reuse. |

The explanation never reads a previous process's inputs from the disk
record. Missing, stale and damaged entries can all give the same miss.
No path, SQL text or digest appears in the status line.

## What is reused

With `--session`, the compiler reopens the project and contract and checks
the current selection and package dependencies on every request. It can
reuse unchanged syntax, project analysis and verified plans [in memory](../../docs/spec/python-compile-api-v1.md#incremental-parsing).
An edit invalidates the analysis and plans. Each module still counts against
the project's parsing limits.

The status on stderr describes the **batch document** only. In particular,
`cold` and `miss` can reuse compiler work. Package projects and incomplete
input identities go through ordinary emission. Only a complete successful
batch can supply a previous document. The disk store receives no individual
error, syntax, plan, IR or database result.

The key covers the invocation, pinned root, ordered source identities and
contents, protected physical inputs and contract bytes. Configuration is
bound through the validated selection and physical identities. A harmless
change that preserves all effective inputs may hit. The disk tag also
binds the running executable and format to the exact JSON, using
HMAC-SHA256 and a local random key. Rebuilding the executable can cause a
miss. Loading and authenticating a small report can cost more than emitting
it. See the [measurements](../../docs/phases/phase-91/completion-audit.md).
