# Local review over MCP

Expose project checking and single-query SQL generation to one local
client. The owner chose fixed, user-selected inputs and read-only access.
A user launching [the adapter](../../../tools/pietto-review/MCP.md) names
the project, module, query, target and contract and chooses the disclosure
level. The model can request only `check` or `compile`. Each call uses the
ordinary Rust CLI in the same process with fresh project acquisition.

Use a single stdio session. Require initialization, bound every frame and
response and distinguish protocol, tool and compiler failures. Keep
diagnostic positions in the compiler's coordinate system. Report the limits
of a truncated summary. Neither successful checking nor SQL emission
establishes that execution or result reading will succeed.

Compare against direct CLI documents and test live edits, malformed frames,
unsupported targets and attempts to supply new arguments. Reuse the
[review skill](../phase-99/route.md) for human review of intent. No remote
service, file changes, database access, shell or installation is required.
