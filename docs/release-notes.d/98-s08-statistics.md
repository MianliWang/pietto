### MySQL text lookup costs from offline counts

For a named project query or table, an explicit `--statistics` snapshot
or `compile_sql(statistics=...)` can select the native lookup for a small
left table, repeated probes or a selective integer range. The decision
now accounts for the cost of filtered probes and a tighter bound on
the number of matching pairs under the native collation. It keeps the
baseline if the selected left rows outnumber distinct non-null right
keys or if the whole left table has more than twice as many rows as
those keys. These checks reduce the risk of MySQL scanning the right
index first when the left filter has no index. Both the binary
equality and the original filter remain.

The v1 snapshot fields and the formula for the reported pair bound
are unchanged. The new cutoffs can change the selected SQL, source
ranges and advice reason. Without a snapshot, ordinary SQL and advice
stay unchanged. The existing statement and document limits still apply.
A newly eligible candidate can increase the size of a requested report.
If even the baseline with that report exceeds `artifact_bytes`, emission
returns `PIE-B1007`.
