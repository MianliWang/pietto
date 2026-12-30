### Inspect joins and local tables in one file

`pietto explain FILE` now describes [written JOINs](../spec/semantic-metadata-artifact-v1.md#joined-relations),
including a WHERE existence test before a later JOIN. In JSON, `inputs`
lists the row bindings in order. Each field read identifies its input,
so the two sides of a self-join stay distinct. The `joins` entries show
the condition's field reads, source locations, which inputs can gain
NULLs and the time field of an ASOF match. This replaces PIE-I1000 for
these queries (RG-TOOLS-4).

Closed SELECT lets now appear in `metadata.locals`, each with the name
of its containing table or query. They can share a block with recursive
lets, which still appear in `metadata.walks`. The new fields appear only
where needed. Use `explain --lineage` to trace a column through those
tables to its sources.

Plain file `explain` still refuses explicit VALUES and set operations.
Implicit model JOINs and grouping sets still give PIE-I1000.
