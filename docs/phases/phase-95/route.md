# Review writes and schema changes

Keep DML and DDL separate from query execution. The
[SQL review command](../../../tools/pietto-review/EFFECTS.md) accepts an
explicit parser profile and a script. Retain statement order, locations,
target names, ordered alterations and nested effects, including writes
inside CTEs. A query-shaped outer statement cannot establish read-only
behavior. Review transactions, locks, grants, triggers and dynamic calls
before proposing a migration.

Keep unknown statements visible. If parsing fails, report the issue
without returning a partial statement list. Never send the input or a
rewritten script to a database. A review cannot establish server acceptance,
the number of affected rows, rollback behavior or privileges.
