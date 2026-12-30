### Bounded walks and graph explanations in a single file

PostgreSQL, MySQL and SQLite files can now read table columns in
[`recursive union all limit N`](../language.md#recursive-relation-lets)
for N from 0 through 12. The result keeps every visit and its `depth`.
At zero, the query returns only the seeds and still requires access to
the edge fields.

In an otherwise supported single file whose relation lets are all
recursive, `pietto explain` now describes the written walks. The
[metadata document](../spec/semantic-metadata-artifact-v1.md#recursive-walks) adds
`metadata.walks` for these files. Use `explain --lineage` to trace the
source fields.
