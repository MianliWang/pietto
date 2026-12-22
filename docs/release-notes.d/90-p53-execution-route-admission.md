### Run valid queries that the execution routes refused

`emit-sql` verified these queries and the database runs them, but
`pietto.execution` refused them:

| Query | Refusal |
| --- | --- |
| `bind-safe` with a literal below `not`, such as `where not (id > 3)` | `PIE-R1004` |
| PostgreSQL: `string_agg` in the result | `PIE-R3005` or `PIE-R4004` |
| MySQL: `Text` that MySQL returns as `TEXT` wherever it materializes a step, such as DISTINCT, GROUP BY, a set, a window, a join or a lateral read, as it can above 512 characters or with a parameter or slot | `PIE-R3005` |
| MySQL: `Bytes` stored as `VARBINARY(n)` over 512 bytes, which MySQL returns as `BLOB` as a window value, in a FULL JOIN or in a later `scalar` read | `PIE-R3005` |
| MySQL: `coalesce` of two fields, `max`, `min` or a conditional over `Bool` or `SMALLINT` fields; `nullif` over `Bool`, `SMALLINT` or `INT` wherever MySQL materializes a step, such as DISTINCT, GROUP BY, a derived table with LIMIT or a lateral read | `PIE-R3005` |
| MySQL: a `scalar` read of `BLOB` or `JSON`; a `UUID` window value under DISTINCT or as a later join or `in` key | `PIE-R3005` |

They now return the server's rows, also from a bundle or a saved result. Their
SQL is unchanged, and any other type, flag or length is still refused.

In a project, `emit-sql` no longer raises `PanicException` for a set or a `lag`
default over `Text` without a declared width, such as `string_agg` or a
parameter.

MySQL passes a `Text` value that holds NUL whole, as it always did; the
[page](../execution.md#values) said that it was refused.
