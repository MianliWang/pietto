### Run large PostgreSQL statements without JIT

PostgreSQL compiles a costly statement with JIT by default, and while it does,
neither the 10 second limit of a statement nor the deadline of the call can end
it. A statement of about 41,000 expression nodes over 10,000 rows took 200
seconds and 2.1 GB, and then failed.

`postgres_rows` and `postgres_adbc` now turn JIT off for a statement of more
than 1,350 nodes, for its transaction only. That statement runs in 3 seconds, and
a timeout or `cancel()` ends it at once. The [count](../execution.md#jit-of-postgresql)
covers all expressions and what PostgreSQL compiles for each JOIN, subquery,
window, key of a `group by` and column of a `select distinct`: a query with 60
windows, which held a call with `seconds=2.0` for 14 seconds, passes it. The
check of a declared key and every smaller statement keep the setting of the
server and the account, and Pietto never turns JIT on.

Some statements below the limit still compile for long: one over a table of many
partitions for more than 10 seconds, as PostgreSQL compiles its expressions for
each partition, and [others](../execution.md#jit-of-postgresql) for 2 to 7
seconds, such as a `union distinct` of 300 Decimal columns. Turn JIT off for the
account that sends such a statement: `ALTER ROLE reader SET jit = off`.

A large statement over many rows can take longer without JIT: eight sums of
conditionals with 1,544 nodes took 12.2 instead of 5.0 seconds over 40,000,000
rows. Split such a query where it reaches the 10 second limit.

No SQL text changes. If you run the SQL of `emit-sql` yourself,
[the language page](../language.md#statements-too-large-for-the-server) says when
to run `SET jit = off` first.
