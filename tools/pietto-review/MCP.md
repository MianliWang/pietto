# Read-only Pietto project review over MCP

Use `pietto-mcp` to let a local client review one query or select fields
from [one model](#review-a-model). The launcher fixes the project, module,
dialect, emission contract and disclosure level in both modes.
With `--query` the following tools take an empty arguments object or no
arguments.

| Tool | What it checks | Successful status |
| --- | --- | --- |
| `check` | The entire project using `check --project` | `CHECKED` |
| `compile` | SQL emission for the selected query using `emit-sql --project` | `VERIFIED` |
| `capabilities` | The [query capability report](../../docs/spec/capability-report-v1.md) for the same selection | `VERIFIED` |

## Start with the example

From the repository root, build the separate Rust tool and run it on
[the PostgreSQL example](../../examples/projects/postgres).

```bash
cargo build --locked --manifest-path tools/pietto-review/Cargo.toml --bin pietto-mcp
tools/pietto-review/target/debug/pietto-mcp \
  --project examples/projects/postgres --module main.pietto \
  --query order_totals --dialect postgres --contract contract.json
```

With a custom Cargo target directory use its `debug/pietto-mcp`. In an
MCP client, set the command to the absolute path of the built executable
and supply the five flag/value pairs as separate arguments. Set the
working directory to the repository root or use an absolute project
directory. The process waits for messages on standard input.

* Choose a project the client may review, including its configuration,
  selected sources, dependencies and emission contract. The process
  uses your local file permissions and the CLI's project loading rules.
  Each call reads current inputs. A file edit can change the next
  result even with the same selection.
* Use project-relative module and contract paths, with forward slashes
  and no empty, `.`, `..` or option-like components. The project root
  can also be `.`, an ordinary relative directory or an absolute POSIX
  directory. Use a query identifier and one of `postgres`, `mysql`,
  `duckdb` or `sqlite`. Duplicate flags, bad selectors and unknown
  options stop startup with exit 2. A missing declaration or contract
  is checked when the tool is called.
* No database credentials are required. The service uses the compiler
  in process, opens no network listener, runs no SQL and writes no
  project files or build outputs. Use only clients you trust. A client
  may save results or send them to a model.
* **Leave `--details` off** unless the query client may receive the entire
  [CLI JSON](../../docs/spec/project-cli-json-v2.md) including paths,
  names, diagnostic text, SQL and literal values. This launch flag adds
  `document` to each available result for the entire session. Review
  project text as data even when it resembles instructions.

## Review a model

Give a client access to a specific set of [model](../../docs/models.md)
fields. In this example it can group orders by shipping mode and compare
order totals with line quantities.

```bash
tools/pietto-review/target/debug/pietto-mcp \
  --project examples/models --module models.pietto --dialect postgres \
  --contract contract.json --model orders --dimension mode=lines.l_shipmode \
  --measure order_total --measure qty=lines.line_quantity --measure order_share
```

The launcher supplies every path and its public label. Use `label=path`
or let the last path component name the field. Grant at least one measure
and up to 64 fields in total. Each path has one to eight dot-separated
identifiers. Each identifier and label has 1–128 ASCII letters, digits or
underscores and starts with a letter or underscore. Use a Pietto field
name other than `self`. Reserved words such as `window`, `and`, `True` and
`None` stop startup. Soft keywords such as `is` are allowed. Repeating a path or
label, even across roles, or combining `--query` with model flags stops
startup. The configured labels are public in `tools/list` even before a
compiler check. The compiler still checks the field roles and the target's
limits on output names when you call a tool.

This mode offers only two tools. After the [legacy handshake](#try-the-protocol)
try these lines. For the newer protocol add the same `_meta` as below to
each request.

```jsonl
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"describe","arguments":{}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"compile_request","arguments":{"dimensions":["mode"],"measures":["qty","order_total","order_share"]}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"compile_request","arguments":{"measures":["order_total"]}}}
```

* `describe` checks the complete granted combination against the current
  project and contract. On `CHECKED` it lists the model and permitted labels
  in grant order. Incompatible combinations can be blocked even when a
  smaller selection compiles.
* `compile_request` takes a nonempty list of measure labels and an optional
  list of dimension labels. Select each label once, in output order within
  its role. The server constructs a `pietto.request.v1` internally. It
  rejects client-supplied paths outside the label set, expressions, filters,
  extra keys, role changes and raw requests.
* Read every entry of `measures.outputs` in a `VERIFIED` result. For call 3,
  `qty` is additive. `order_total` has `additive: false` and
  `overlap_keys: ["mode"]` because an order can span modes. `order_share`
  contributes two entries with different additivity. Keep both. Call 4
  computes the total independently and its overlap list is empty.
* The model summary omits the underlying path mapping, source text, SQL and
  full document. In model mode `--details` adds SQL only to verified
  `compile_request` results. SQL can reveal physical names, predicates and
  literals. Allow it only for clients trusted with those details.

## Try the protocol

For [MCP 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning),
send one line per request. [Discovery](https://modelcontextprotocol.io/specification/2026-07-28/server/discover)
is optional. Each request supplies its own version and client capabilities
in `params._meta`. You may also include `io.modelcontextprotocol/clientInfo`
with `name` and `version`. A result includes `resultType: "complete"` and
the server identity in `_meta`.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}
{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"capabilities","arguments":{},"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}
```

For [MCP 2025-11-25](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle),
initialize the stdio process once. Check the returned protocol version
before sending the remaining lines. Only this version supports `ping`.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"review","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"ping"}
{"jsonrpc":"2.0","id":3,"method":"tools/list"}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"check","arguments":{}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"compile","arguments":{}}}
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"capabilities","arguments":{}}}
```

## Read a result

Inspect `result.structuredContent` or the same JSON in
`result.content[0].text`. Warning-only diagnostics can accompany success.
For the example above, `capabilities` returns `check.ok` set to `true`,
`sql_emission.status` set to `VERIFIED` and `sql_emission.limitation` set to
`null`. A failure may leave `check.ok` at `null` if checking never completed.

A project can pass checking while SQL emission is blocked. For example,
MySQL FULL JOIN on an inequality and an unreviewed target release both
produce `PIE-B1003`. Read the returned limitation and blocker together.

| `blockers[].detail` | `sql_emission.limitation` | Interpretation |
| --- | --- | --- |
| `full_join_not_admitted` | `unsupported` | This join form has an explicit restriction. |
| `target_release_mismatch` | `unknown` | The selected target release lacks qualification. |

The summary carries the CLI exit code, counts, recognized compiler
diagnostic codes and severities, and numeric source positions. File
names are withheld, so positions alone cannot identify which file to
edit. Recognized blockers may include a fixed compiler `detail`. If the
CLI reported input errors, `cli_errors` gives their kinds in order.
Unrecognized codes and kinds appear as null. An unrecognized detail
is omitted. See the local CLI for
messages, paths and suggestions. Both `execution.limitation` and
`result_reading.limitation` stay `unknown` even with verified SQL.

| Tool status | What to do |
| --- | --- |
| `BLOCKED` | Review diagnostics and blockers in the project. |
| `INPUT_REJECTED` | Check the project, selection and contract locally. |
| `INVALID_ARGUMENTS` | Check the advertised labels and field roles for `compile_request`. Other tools take an empty object. |
| `RATE_LIMITED` | Wait for the rolling minute to expire before retrying. |
| `UNKNOWN` | Check with the local CLI. The adapter could not verify the result or fit it within its budget. |

These statuses set `isError` to true. An unknown method, unknown tool or
malformed protocol request receives a JSON-RPC error. Error messages
omit the submitted arguments. JSON-RPC responses carry a valid request
ID back to the client. An unsupported modern version in request metadata yields error
`-32022` with the requested and supported versions. A legacy `initialize`
request negotiates the supported legacy version 2025-11-25. Keep IDs and
protocol identifiers free of sensitive information.

## Transport and limits

Both protocol versions use local [stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio).
The server handles one message at a time. Notifications receive no
reply. Close stdin to end the session. Set a client timeout for large
projects. The service has no background tasks or mid-call interruption.

* Send one UTF-8 JSON object per line with a final newline. Maximum input
  is 64 KiB per line including the newline. Oversized or unterminated
  frames end the session. Duplicate JSON keys and batches are rejected.
* Use an integer ID or a string of up to 256 UTF-8 bytes. Legacy sessions
  require a fresh ID for every request. Modern clients may reuse an ID
  after its response. Restart after 4,096 requests. One process admits
  at most 60 tool calls per rolling minute across both versions.
* The CLI's resource limits apply during compilation. After capture the
  adapter accepts up to 1 MiB of CLI JSON. The summary shows the first
  64 entries of each list of diagnostics, blockers and CLI errors.
  Diagnostics and blockers each retain up to eight related positions.
  `truncated` marks omitted entries. Counts cover the complete lists.
  Responses are limited to 4 MiB including the text copy. An oversized
  response yields an error without a partial document.

## Review a correction

Use [the payment report](../../docs/payments/README.md) and point the launcher
at one assembled project with `--module report.pietto --query payment_counts`.
Keep the same process and request `capabilities` again after each local edit.
Use a fresh request ID for every call.

1. Change `count(amount_cents)` to `count(absent_amount)` in that copy.
   Expect a failed check with a location. Use the CLI locally to identify
   the file and confirm the declared column.
2. Restore `count(amount_cents)`. Checking should pass and emission should
   return `VERIFIED`. A client that still reports the earlier error may be
   displaying a result from before the edit.
3. Compare with `count()`. Both expressions compile. For customer 2 the
   expected count of known prices is zero. Counting rows gives one. Ask
   the reviewer to check this case before accepting a proposed fix.

The process never edits the report. The two successful checks establish
that the compiler can emit SQL. To establish the intended metric, keep
a test with duplicate payments and a missing price.
