### Model output types and contribution scope in MCP

The standalone Linux `pietto-mcp` tool adds `columns` to a successful
`describe` of the selected model fields. Each entry gives the public
label, logical type, decimal parameters where applicable and nullability.
`compile_request` adds `scope` to each entry of `measures.outputs`.
Keep repeated entries for the same output. A contribution can belong
to the current group or a global total. Its scope is `unknown` when
the compiler identifies no single branch. SQL stays hidden by default.
The [model example](../../tools/pietto-review/MCP.md#read-the-selected-types-and-contributions)
shows why quantities can add across groups even when order amounts overlap.
