# Controlled local publication results

[Tests](../../../tools/pietto-review/tests/actions.rs) exercise preview,
apply and verification for PostgreSQL, MySQL, DuckDB and SQLite. They
compare manual and approved output, check changed inputs and targets,
reject occupied destinations and inspect post-publication changes.
A foreign digest or target cannot authorize another proposal.

On interruption, the local command distinguishes a retained staging
directory from a published candidate. A separate experiment interrupted
the process and simulated a lost apply response. A staged result stays
unpublished. The [recovery procedure](../../../tools/pietto-review/ACTIONS.md#recover-after-an-interruption)
can recognize the seven approved files even if upstream inputs later
move. This verifies the output only. No automatic retry follows.

## Handoff

Keep [migration](../phase-105/route.md) and consumer cutover distinct.
Do not give the agent or MCP server shell write authority. Approving a
local candidate supplies no permission to run SQL, edit a project,
provision access, deploy or update an existing destination.
