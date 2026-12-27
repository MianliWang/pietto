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
`pietto emit-sql --project … --all --format json` on stdout and a
one-word reuse status on stderr. Read both streams as you go. Check the
document's batch and item statuses on every response. EOF ends a session
successfully even if a query failed. An invalid request ends it with
exit 2. Without `--session`, the process returns the batch exit code.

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

## What is reused

With `--session`, edits invalidate the changed modules' parses. An unchanged
module of a schema-2 project can reuse its syntax after the current pinned
root, relative path and entire source text match. A hit still counts against
the project's parsing limits. Syntax stays in this process and never enters
the disk store. The status on stderr describes the **batch document** only.
In particular, `cold` and `miss` can reuse individual modules.

Each request reopens the project and contract through the compiler,
checks configuration and selection, and repeats semantic analysis and IR
construction. Package projects and incomplete input identities go through
ordinary emission. Only a complete successful batch can supply a previous document. No
individual error, plan, IR or database result is retained.

The key covers the invocation, pinned root, ordered source identities and
contents, protected physical inputs and contract bytes. Configuration is
bound through the validated selection and physical identities. A harmless
change that preserves all effective inputs may hit. The disk tag also
binds the running executable and format to the exact JSON, using
HMAC-SHA256 and a local random key. Rebuilding the executable can cause a
miss. Loading and authenticating a small report can cost more than emitting
it. See the [measurements](../../docs/phases/phase-91/completion-audit.md).
