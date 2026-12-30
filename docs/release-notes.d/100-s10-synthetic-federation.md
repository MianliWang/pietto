### Test a join on two synthetic SQLite snapshots

The standalone Linux `pietto-import run-federation` command can evaluate
one inner or left integer equijoin on two local synthetic images. It
requires a rechecked plan, consistent snapshot and permission evidence,
and separate approval of the plan and both images by SHA-256. The
[example](../../tools/pietto-review/FEDERATION.md#run-a-synthetic-join)
shows duplicate matches, null keys and the output column origins.
The tool reads copies in memory and runs no submitted SQL. It makes
no network connection or distributed isolation claim.
