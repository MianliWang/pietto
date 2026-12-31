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

With `--query` and `--details`, a fourth tool can
[trace the fields of one output or the whole query](#trace-query-fields).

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
  directory. Its components follow the same rule. So leave out a trailing
  slash, and use no backslash or colon. Use an identifier and one of
  `postgres`, `mysql`, `duckdb`, `sqlite`, `snowflake`, `bigquery`, `trino` or `redshift`.
  The last four use [offline compilation](../../docs/spec/warehouse-sql-v1.md)
  with an offline contract in both modes. Unsupported operations, including
  comparisons on unsupported literal types, cannot produce SQL.
  Duplicate flags, bad selectors and unknown
  options stop startup with exit 2. A missing declaration or contract
  is checked when the tool is called.
* No database credentials are required. The service uses the compiler
  in process, opens no network listener, runs no SQL and writes no
  project files or build outputs. Use only clients you trust. A client
  may save results or send them to a model.
* **Leave `--details` off** unless the query client may receive the entire
  [CLI JSON](../../docs/spec/project-cli-json-v2.md) including paths,
  names, diagnostic text, SQL and literal values. This launch flag adds
  `document` to completed `check`, `compile` and `capabilities` results
  and enables `lineage`. Review project text as data even when it
  resembles instructions.

### Connect from Python

With the [official MCP Python SDK v2](https://pypi.org/project/mcp/)
in your client environment, run this example from the repository root.
The SDK launches the server over stdio, discovers its tools and validates
the successful result against the advertised schema. The server itself
requires no Python client package.

```python
import asyncio
from mcp import Client, StdioServerParameters


async def review():
    server = StdioServerParameters(
        command="tools/pietto-review/target/debug/pietto-mcp",
        args=[
            "--project", "examples/projects/postgres", "--module", "main.pietto",
            "--query", "order_totals", "--dialect", "postgres",
            "--contract", "contract.json",
        ],
    )
    async with Client(server, read_timeout_seconds=30) as client:
        catalog = await client.list_tools()
        print(client.protocol_version, [tool.name for tool in catalog.tools])
        result = await client.call_tool("capabilities", {})
        print(result.is_error, result.structured_content["status"])


asyncio.run(review())
```

The example should list `check`, `compile` and `capabilities` and finish
with `False VERIFIED`. Keep the client open to review further edits.

## Trace query fields

To find what contributes to `total_cents`, restart the PostgreSQL
example with `--details`. After the [legacy handshake](#try-the-protocol),
ask for all outputs in select order, then just the second output.

```jsonl
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"lineage"}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"lineage","arguments":{"output":1}}}
```

Read `result.structuredContent.lineage`. The second call keeps one
entry in `outputs` with its original zero-based `position` of 1. Its
`values` trace the `sum` to `lines.qty` and `lines.unit_cents`.
`lineage.rows` shows that `lines.order_id` controls grouping and ordering
for the whole query. An output's own `rows` describes dependencies such
as the sort key of its window. The position works even for an unnamed
output. Keep repeated reads in order.

The tool uses [logical column lineage](../../docs/spec/lineage-v1.md).
Each `leaf` identifies the package, module, source and field. A null
leaf can represent a literal, parameter or a call such as `count()`.
An empty `values` list can indicate an untraceable origin.
`direct_unknown_reads` lists the reasons for unresolved reads in the
selected query's own text. Upstream unknowns can still exist when
this list is empty.

Success means `CHECKED`. The tool reads no emission contract and makes
no claim about target support. Use `capabilities` for that. It never
returns the module document, intermediate query names, literal values,
physical bindings or SQL. The whole module's lineage must fit within
the 1 MiB capture limit, even when selecting one output. If the adapter
cannot identify exactly one matching query or validate its result,
it returns `UNKNOWN`. The tool is unavailable in model mode and with
the default disclosure level.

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

* `describe` checks a combination against the current project and contract.
  By default it checks all grants in launch order. To inspect a subset,
  pass `dimensions` or `measures` in the desired order. An omitted list
  keeps all grants for that role. For example, when the full combination
  is blocked, try `{"dimensions":[],"measures":["order_total"]}` to check
  just the total. A `CHECKED` result covers only the requested combination.
  With more than about a dozen fields the result can pass the
  [1 MiB limit](#transport-and-limits) and answer `UNKNOWN`. Check such a
  model in several calls.
  At least one measure is required. This tool accepts no filter or page
  options and never returns SQL, even with `--details`.
* `compile_request` takes a nonempty list of measure labels and an optional
  list of dimension labels. Select each label once, in output order within
  its role. The server translates [structured options](#filter-sort-and-page-a-model)
  to [`pietto.request.v1`](../../docs/spec/request-v1.md). It rejects paths,
  expressions, extra keys, role changes and raw requests from the client.
* The model summary omits the underlying path mapping, source text, SQL and
  full document. In model mode `--details` adds SQL only to verified
  `compile_request` results. SQL can reveal physical names, predicates and
  literals. Allow it only for clients trusted with those details.

### Read the selected types and contributions

A `CHECKED` result from `describe` keeps the `dimensions` and `measures`
lists. Its `columns` describe exactly those outputs, dimensions first,
then measures, in each list's order. Each column gives the public label,
the logical type of this selection and its nullability. For example,
call 2 includes these entries for the shipping mode and the share.

```json
[
  {"label":"mode","logical_type":{"kind":"builtin","name":"Text","parameters":null},"nullable":true},
  {"label":"order_share","logical_type":{"kind":"builtin","name":"Decimal","parameters":{"precision":38,"scale":12}},"nullable":true}
]
```

A missing line can make the mode null even when every stored line has a
mode. A zero total gives a null share. `nullable` can be `true`, `false`
or `"unknown"`. Only `true` allows a null cursor value. Decimal parameters
give the precision and scale. Other scalar types have `parameters: null`.
Use the [cursor rules](#filter-sort-and-page-a-model) to check which
types can continue a page.

In a `VERIFIED` result from `compile_request`, keep every entry of
`measures.outputs` in order, including repeated labels. Call 3 gives
the following contributions.

| `output` | `scope` | `additive` | `overlap_keys` |
| --- | --- | --- | --- |
| `qty` | `group` | `true` | `[]` |
| `order_total` | `group` | `false` | `["mode"]` |
| `order_share` | `group` | `false` | `["mode"]` |
| `order_share` | `global_total` | `true` | `[]` |

* `group` means the current group. With no dimensions all rows form one
  group, as in call 4. `global_total` means an explicit total over the
  rows left by `where`, before group filtering, sorting or paging.
* A read can span branches. When each component uses the group, the
  read has `scope: "group"` even across several branches. Treat a legacy
  `unknown` scope as unproven. Missing or contradictory component and
  branch records give `UNKNOWN` for the whole request.
* `overlap_keys` lists, in selection order, the dimensions across which a
  row can contribute to several groups. A nonempty list sets `additive`
  to `false`. In the [sample orders](../../docs/models.md#can-i-add-the-groups),
  two AIR lines count toward quantity. Their order amount counts once in
  AIR and again in RAIL. Summing group amounts gives 300, while the
  orders total 200. Request the overall amount separately, as in call 4.

Read [`measures.rollups`](../../docs/spec/project-cli-json-v2.md#adding-groups-in-a-model-request)
in selection order to decide whether to add each **whole output**.
Call 3 gives `sum` for `qty`, `recompute` for the overlapping order
amount and `recompute` for the ratio. Sum only across all groups
exactly once. Check for groups removed by filtering or pagination.
A `Float` sum can lose precision even across disjoint groups. When
`reason` is `precision`, ask for the measure again at the desired grain.

The ratio entry looks like this.

```json
{
  "output": "order_share",
  "rollup": "recompute",
  "reason": "ratio",
  "components": [
    {"contribution":2,"role":"numerator","aggregate":"sum","scope":"group","overlap_keys":["mode"]},
    {"contribution":3,"role":"denominator","aggregate":"sum","scope":"global_total","overlap_keys":[]}
  ]
}
```

Each `contribution` indexes `measures.outputs` from zero. Use `role` to
identify the side of a ratio. Two components may share that index.
For example, revenue per order can divide a sum over lines by a count
of orders. Grouping by mode then repeats orders across groups while
each line contributes in only one group. The two `overlap_keys` lists
show the difference without exposing member paths. Grouping by order
priority removes the overlap. Request the ratio again with no dimensions
to get its overall value.

### Filter, sort and page a model

Add `--dimension number=o_orderkey` to the model launch above. After the
legacy handshake, ask for one shipping method at a time. These examples
use the [sample orders](../../docs/models.md#check-the-numbers).

```jsonl
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"compile_request","arguments":{"dimensions":["mode"],"measures":["qty","order_share"],"where":[{"field":"number","op":"gt","value":0}],"having":[{"field":"qty","op":"ge","value":{"decimal":"1.00"}}],"order_by":[{"field":"mode"}],"limit":1}}}
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"compile_request","arguments":{"dimensions":["mode"],"measures":["qty","order_share"],"where":[{"field":"number","op":"gt","value":0}],"having":[{"field":"qty","op":"ge","value":{"decimal":"1.00"}}],"order_by":[{"field":"mode"}],"limit":1,"after":{"mode":"AIR"}}}}
```

The server compiles each page independently. It never sees rows or
issues a cursor. On these data the first query would give AIR with a
share of 0.5. The second would give RAIL with 0.75. The denominator
remains 200 on both pages. The filter on quantity and the page boundary
apply to groups **after** the total over orders.

| Option | Accepted input |
| --- | --- |
| `where` | Up to 32 row conditions on granted dimension labels, including unselected ones. The compiler can refuse a path to many rows (`PIE-S2906`). |
| `having` | Up to 32 group conditions on selected measures. A condition requires a selected dimension. |
| `order_by` | An array of objects with a selected `field`, optional `direction` (`asc` or `desc`) and optional `nulls` (`first` or `last`). Defaults are `asc` and `last`. Use each label at most once. |
| `limit` | Integer from 0 through 9223372036854775807. A limit that could cut tied rows is blocked with `PIE-S2389`. |
| `after` | Last row's values keyed by **every** sort label, with no other keys. Select at least one dimension, sort by all selected dimensions, use at most eight sort keys and give a positive limit. Additional sort keys can be selected measures. |

All conditions must hold. Give each a `field`, an `op` (`eq`, `ne`, `lt`,
`le`, `gt` or `ge`) and one literal `value`. Use `is_null` or `is_not_null`
without `value` to test for a missing value. A literal is a signed 64-bit
integer, a Boolean, text of up to 1024 Unicode characters without control
characters or line and paragraph separators, or an exact decimal such as
`{"decimal":"-12.50"}`. The decimal takes up to 65 digits, an optional
leading minus and an optional fraction. Use text for a date, for example
`"1995-01-05"`, and for a timestamp, for example `"1995-01-05 10:11:12"`,
with up to six more digits after a point and without `T` or a zone.
JSON floating-point numbers are refused. The compiler checks the
comparison against the field.

To continue, keep the same project, bindings, data snapshot, filters,
selection and order. Supply the last row's sort values without rounding.
Use JSON `null` for a missing value on a nullable key. Cursor keys must
have a supported exact scalar type (`Int`, `Decimal`, `Bool`, `Text`,
`Date`, `Timestamp` or `UUID`) and a comparison the compiler accepts.
Use stable values between pages. A change of data or a time-dependent
expression can move rows across the boundary. `offset` is not accepted.

For the CLI and Python, the second page above corresponds to this
ordinary request. The extra `having` condition keeps the later keys,
including a possible null after AIR in ascending order.

```json
{
  "format":"pietto.request.v1","module":"models.pietto","model":"orders",
  "dimensions":["mode = lines.l_shipmode"],"measures":["qty = lines.line_quantity","order_share"],
  "where":["orders.o_orderkey > 0"],
  "having":["qty >= Decimal(\"1.00\")","mode > \"AIR\" or mode is None"],
  "order_by":["mode asc nulls last"],"limit":1
}
```

Save it as `page.json` in the repository root. Compile with
`pietto emit-sql --project examples/models --request page.json --dialect postgres --emission-contract contract.json`
or call `pietto.compiler.compile_request("examples/models", request="page.json", dialect="postgres", emission_contract="contract.json")`.
Only MCP translates the structured conditions and `after` object.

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

For [MCP 2025-11-25](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle)
or [2025-06-18](https://modelcontextprotocol.io/specification/2025-06-18/basic/lifecycle),
initialize the stdio process once. Check the returned protocol version
before sending the remaining lines. Both handshake versions support `ping`.
To try the older version, change `protocolVersion` in the first line
to `2025-06-18`. The server returns that version unchanged. An unsupported
handshake version gets an offer of `2025-11-25`. Disconnect if your client
cannot use the offered version.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"review","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"ping"}
{"jsonrpc":"2.0","id":3,"method":"tools/list"}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"check","arguments":{}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"compile","arguments":{}}}
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"capabilities","arguments":{}}}
```

### Use the tool catalog

Read `instructions` from discovery or initialization for the launcher's
review mode and disclosure policy. Call `tools/list` without a cursor.
One page contains the whole catalog, in stable order. Listing tools
requires no project read. Refresh the catalog after restarting the process
because the launcher can change the grants or disclosure policy.
The 2026 revision's [cache fields](https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/caching)
on discovery and listing are `cacheScope: "private"` and `ttlMs: 0`.
Do not share the list across launch configurations.

Each [tool](https://modelcontextprotocol.io/specification/2026-07-28/server/tools)
has a display title, read-only annotations and two
[JSON Schema 2020-12](https://modelcontextprotocol.io/specification/2026-07-28/basic)
objects. Use `inputSchema` to build the arguments. Model labels are
case-sensitive. The schema describes structural requirements, including
which options must accompany a cursor. The compiler still has to check
types and whether the sort determines a page.

Validate `result.structuredContent` against that tool's `outputSchema`,
including when `isError` is true. All schema references are local to
the schema. By default the schemas exclude the query `document` and
model `sql` fields. With `--details` the corresponding schemas allow
those fields. The `describe` and `lineage` schemas always exclude both.

For example, calling `compile_request` with `{"measures":[]}` returns
this structured error. Use the advertised measure labels to correct
the list, then call the tool with a fresh ID.

```json
{
  "status": "INVALID_ARGUMENTS",
  "argument": "measures",
  "hint": "Use a nonempty list of distinct granted measure labels.",
  "execution": {"limitation": "unknown"},
  "result_reading": {"limitation": "unknown"}
}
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
edit. An empty `location` means that no project file holds the place. For
`target_release_mismatch` check the release that the contract names. In
model mode also check your arguments and the labels and paths granted at
launch. Both model tools check the entire project. For example, a query
elsewhere whose sort keys cannot determine which rows a limit keeps
can block even a one-measure request with `PIE-S2389`. Recognized
blockers may include a fixed compiler `detail`. If the
CLI reported input errors, `cli_errors` gives their kinds in order.
Unrecognized codes and kinds appear as null. An unrecognized detail
is omitted. See the local CLI for
messages, paths and suggestions. Both `execution.limitation` and
`result_reading.limitation` stay `unknown` even with verified SQL.

| Tool status | What to do |
| --- | --- |
| `BLOCKED` | Review diagnostics and blockers in the project. |
| `INPUT_REJECTED` | Check the project, selection and contract locally. |
| `INVALID_ARGUMENTS` | Use `argument` and `hint` to correct the request. An extra property points to `arguments` as a whole. For an invalid `output`, omit it to see all positions. |
| `RATE_LIMITED` | Wait at least `retry_after_seconds` before retrying. This is the earliest free slot, rounded up to whole seconds. |
| `UNKNOWN` | Check with the local CLI, or select fewer fields of a model. The adapter could not verify the result or fit it within its [budget](#transport-and-limits). |

These statuses set `isError` to true. An unknown method, unknown tool or
malformed protocol request receives a JSON-RPC error. Error messages
omit the submitted arguments. JSON-RPC responses carry a valid request
ID back to the client. Keep IDs and protocol identifiers free of sensitive
information.

* Without a handshake, omitting required request metadata returns
  `-32602`. An unsupported modern version returns `-32022` with the
  requested and supported versions. Use a handshake for a legacy version.
* After a handshake, send `notifications/initialized` before any legacy
  tool request. An early call or repeated initialization returns `-32600`.
  A modern request still needs its own metadata.
* An unknown method returns `-32601`. An unknown tool, an invalid cursor
  for `tools/list` or non-object `arguments` returns `-32602`.
  A recognized tool with an invalid argument object returns the tool
  error shown above.

## Transport and limits

All supported versions use local [stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio).
The server handles one message at a time. Notifications receive no
reply. Close stdin to end the session. Set a client timeout for large
projects. The service has no background tasks or mid-call interruption.

* Send one UTF-8 JSON object per line with a final newline. Maximum input
  is 64 KiB per line including the newline. Oversized or unterminated
  frames end the session. Duplicate JSON keys and batches are rejected.
* Use an integer ID or a string of up to 256 UTF-8 bytes. Legacy sessions
  require a fresh ID for every request. Modern clients may reuse an ID
  after its response. Restart after 4,096 replies, including rejections.
  Notifications receive no reply and do not consume this budget. One process admits
  at most 60 tool calls per rolling minute across both versions.
* The CLI's resource limits apply during compilation. Time and memory
  [grow with the project](../../docs/project-package.md#project-invocation-and-configuration).
  For a project that you do not control, start the server under a memory
  limit.
* After capture the adapter accepts up to 1 MiB of CLI JSON. A larger
  result gives `UNKNOWN`. Most of the JSON is source positions, which count
  although a summary leaves them out. On PostgreSQL the example model
  passes the limit at 12 or 13 fields in one call, and a query of plain
  columns between 160 and 240 of them. The summary shows the first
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
