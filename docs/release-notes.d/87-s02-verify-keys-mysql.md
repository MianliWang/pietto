### Declared-key checks on `mysql_rows`

`MySQLDeploymentPremise` takes `verify_keys`, keyword-only and `False` by
default, as `PostgresDeploymentPremise` does. With `verify_keys=True`, an
`execute()` attempt on `mysql_rows` of a statement that joins sources and
aggregates checks every declared `unique(...)` key of each source relation
that it reads, under Pietto's `==`, as the last step of opening: one
statement per key in the attempt's own READ ONLY transaction, before any
statement or batch, with `COLLATE utf8mb4_0900_bin` on `Text` fields and a
`CASE` that groups a `Float` `-0.0` with `0.0`. Two rows equal under a key
fail the attempt with `PIE-R2007` and `detail` `MYSQL_SOURCE_UNIQUE`; the
error carries no value
([Declared-key verification](../execution.md#declared-key-verification)).

Each check carries `MAX_EXECUTION_TIME` of the attempt's time left, at most
10 seconds, so the server ends it itself; a check that this limit ends is
`PIE-R3002`, or `PIE-R3001` once the attempt's deadline has passed. Under
`serializable`, InnoDB holds a shared lock on every row that a check reads
until the attempt's transaction ends; `stable` takes none.

On a duplicate, `failure.relation` gives the physical namespace and
relation as a pair and `failure.key_fields` gives the column names in
scan order. Both optional fields default to `None` and stay out of `repr`.

With the field off nothing changes: no statement is added, and the
premise's `repr()` is as before. A `verify_keys` that is not exactly a `bool`
is `PIE-R1002` with the premise's `MYSQL_DEPLOYMENT_PREMISE_SCOPE` detail
before any connection, and `save`, `save_recoverable`, `recover` and
`relay_live` refuse a MySQL premise with `verify_keys=True` with `PIE-R1002`
`PREMISE_VERIFY_KEYS` before they open a workspace, sink or connection.
`0.2.6` and earlier have no such field there: passing it raises `TypeError`.
