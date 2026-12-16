# Human approval of one proposed conversion

Use the [local approval commands](../../../tools/pietto-review/ACTIONS.md)
for one selected plain SQL report. An assistant can suggest a proposal.
The operator reviews the complete proposed files and separately chooses
whether to apply them. Keep the trusted digest outside the candidate.
Recompile under the same target and require the same inputs, compiler,
output bytes and destination before creating a new review directory.

Keep the source project, database, dbt graph and consumers unchanged.
The read-only MCP adapter and review skill never apply proposals. The
command assumes a trusted local operator and private idle filesystem.
A digest identifies a proposal. It cannot identify who approved it.
