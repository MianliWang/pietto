### Distinguish closing a result from completing delivery

The [execution guide](../execution.md) explains why an early stop on
SQLite can leave delivery incomplete after the read transaction has
committed. The [report review examples](../references/legacy-query-review.md)
show where recursive rows, snapshot timing and view access change a
result. These examples add no database operations to the compiler.
