### SQLite accepts more text, aggregate and join expressions

Single files and projects support native `lower` and `upper`, which
change ASCII letters only. For example, `lower("ÉCOLE")` gives `"École"`.
They also accept literal suffix tests, filtered counts, group `any`
and `all`, and ordered `string_agg`. Projects gain case-sensitive
literal patterns, bounded padding and more JOIN conditions.

A SQLite project may sum mixed signs when the compiler proves that
every partial sum fits. A bound can follow from a filter, a group or
partition key, or a declared unique key with a sufficiently small
domain. The file route checks supporting keys. A duplicate fails with
`PIE-R2007` and `SQLITE_SOURCE_UNIQUE` before the query runs. See
[SQLite project SQL](spec/sqlite-project-v1.md).

Conformance row RG-R-31 covers nested ASCII functions and the remaining
Date field refusal.
