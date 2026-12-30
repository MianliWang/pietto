### Trace query fields from a local MCP client

With `--query` and `--details`, [pietto-mcp](../../tools/pietto-review/MCP.md#trace-query-fields)
can now trace one output or the whole selected query to logical source
fields. The `lineage` tool reports value dependencies, row conditions and
window ordering separately. It checks source without reading an emission
contract or executing SQL. Model grants and default disclosure stay unchanged.
