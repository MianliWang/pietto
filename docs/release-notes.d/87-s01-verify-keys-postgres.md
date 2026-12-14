### Declared-key checks on the PostgreSQL routes

`PostgresDeploymentPremise` takes `verify_keys`, keyword-only and `False` by
default. With `verify_keys=True`, an `execute()` attempt on `postgres_rows` or
`postgres_adbc` of a statement that joins sources and aggregates, an
aggregate window over JOIN rows included, checks every declared
`unique(...)` key of each source relation that it reads, under Pietto's `==`,
as the last step of opening: one `GROUP BY ... HAVING (count(*) > 1) LIMIT 1`
statement per key in the attempt's own READ ONLY transaction, before any
statement or batch. Two rows equal under a key fail the attempt with
`PIE-R2007` and `detail` `POSTGRES_SOURCE_UNIQUE`; the error carries no
value ([Declared-key verification](../execution.md#declared-key-verification)).

On a duplicate, `failure.relation` gives the physical namespace and
relation as a pair and `failure.key_fields` gives the column names in
scan order. Both optional fields default to `None` and stay out of `repr`.

With the field off nothing changes: no statement is added, and the
premise's `repr()` is as before. A `verify_keys` that is not exactly a `bool`
is `PIE-R1002`, with the premise's `POSTGRES_DEPLOYMENT_PREMISE_SCOPE` or
`POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE` detail, before any connection, and
`save`, `save_recoverable`, `recover` and `relay_live` refuse a premise with
`verify_keys=True` with `PIE-R1002` `PREMISE_VERIFY_KEYS` before they open a
workspace, sink or connection. `0.2.6` and earlier have no such field there:
passing it raises `TypeError`.

**Upgrading Python snapshots.** Rebuild any application cache that used
Python pickle to store `Failure` objects from earlier versions. Such
objects may load without the two new fields and then raise
`AttributeError` during comparison or hashing. Pietto's saved results
and compiled bundles do not use these snapshots.
