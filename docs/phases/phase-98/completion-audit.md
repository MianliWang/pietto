# Local review acceptance

The [adapter](route.md) uses the compiler's existing CLI in process.
[Fixed-project tests](../../../tools/pietto-review/tests/fixed_project.rs)
compare both operations with direct CLI responses across source edits,
missing inputs, a second module with an identical query name and recovery.
They compare exit codes and complete detailed documents. The summary is
checked separately for withheld data. The adapter also checks diagnostics,
unknown fields, truncation and oversized results without spawning a server.

[Transport tests](../../../tools/pietto-review/tests/mcp.rs) start real
stdio processes for initialization, notification behavior, request IDs,
malformed messages, rejected arguments and launch-only disclosure.
The default output omits file names. Use the CLI locally to resolve a
position if multiple files could contain it.

## Handoff

The [review skill](../phase-99/completion-audit.md) remains usable with
just the CLI. No MCP client installation, model evaluation, network
transport, automatic action or database execution is included. A future
client must preserve the caller's fixed selection and disclosure choice.
