### Offline index advice and MySQL lookup estimates

For one project query or table, `emit-sql --index-advice` and
`compile_sql(index_advice=True)` can add a verified statement's candidate
index keys, conditions and counterexamples to the PostgreSQL or MySQL JSON
result. The compiler neither connects to a database nor creates indexes.

An explicit `--statistics` JSON string or `statistics=` argument can add
a native equality alongside an exact MySQL text comparison, including its
source ranges and any existing statement safeguards. This requires `v2`
and preserved literals. A mismatched or unhelpful snapshot keeps the SQL.
Invalid snapshots and incompatible options are rejected. Both options
are alpha. Omitting them preserves ordinary documents and SQL.
