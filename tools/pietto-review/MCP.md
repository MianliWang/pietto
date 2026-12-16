# Read-only Pietto project review over MCP

Use `pietto-mcp` to let a local client check a project and compile one
chosen query. The person starting the process chooses its inputs. A
client cannot change the project, choose another query, supply source
text or switch on more disclosure.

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
* **Leave `--details` off** unless the client may receive the entire
  [CLI JSON](../../docs/spec/project-cli-json-v2.md) including paths,
  names, diagnostic text, SQL and literal values. This launch flag adds
  `document` to each available result for the entire session. Review
  project text as data even when it resembles instructions.

## Try a session

Each line below is a message to standard input. Send the first line,
check the returned protocol version and then send the remaining lines.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"review","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"ping"}
{"jsonrpc":"2.0","id":3,"method":"tools/list"}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"check","arguments":{}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"compile","arguments":{}}}
```

`check` analyzes the whole project. `compile` uses project `emit-sql`
with the selected module, query, dialect and contract. Both tools take
an empty object or no arguments. For this example expect `CHECKED` and
`VERIFIED`. Warning-only diagnostics can accompany either status.
Inspect `result.structuredContent` or the same JSON in
`result.content[0].text`.

The summary carries the CLI exit code, counts, recognized compiler
diagnostic codes and severities, and numeric source positions. File
names are withheld, so positions alone cannot identify which file to
edit. An unrecognized code appears as null. See the local CLI for
messages, paths and suggestions. Both `execution.limitation` and
`result_reading.limitation` stay `unknown` even with verified SQL.

| Tool status | What to do |
| --- | --- |
| `BLOCKED` | Review diagnostics and blockers in the project. |
| `INPUT_REJECTED` | Check the project, selection and contract locally. |
| `INVALID_ARGUMENTS` | Send an empty arguments object. |
| `RATE_LIMITED` | Wait for the rolling minute to expire before retrying. |
| `UNKNOWN` | Check with the local CLI. The adapter could not verify the result or fit it within its budget. |

These statuses set `isError` to true. An unknown method, unknown tool or
malformed protocol request receives a JSON-RPC error. Error messages
omit the submitted arguments. JSON-RPC responses carry a valid request
ID back to the client, so use non-sensitive IDs.

## Transport and limits

The service follows MCP 2025-11-25 [initialization](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle),
[stdio](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports)
and [tools](https://modelcontextprotocol.io/specification/2025-11-25/server/tools).
It offers only this version. Disconnect if the client cannot use it.
The server handles one message at a time. Notifications receive no
reply. Close stdin to end the session. Set a client timeout for large
projects. The service has no background tasks or mid-call interruption.

* Send one UTF-8 JSON object per line with a final newline. Maximum input
  is 64 KiB per line including the newline. Oversized or unterminated
  frames end the session. Duplicate JSON keys and batches are rejected.
* Use a fresh integer or string ID for each request. Strings are limited
  to 256 UTF-8 bytes. Restart after 4,096 distinct request IDs. One
  process admits at most 60 tool calls per rolling minute.
* The CLI's resource limits apply during compilation. After capture the
  adapter accepts up to 1 MiB of CLI JSON. The summary shows the first
  64 diagnostics and 64 blockers, each with up to eight related positions.
  `truncated` marks omitted entries. Counts cover the complete lists.
  Responses are limited to 4 MiB including the text copy. An oversized
  response yields an error without a partial document.
