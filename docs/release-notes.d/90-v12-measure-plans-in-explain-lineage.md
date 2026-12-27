### `explain --lineage` shows how each measure is computed

`pietto explain --lineage`, of a file or a project, shows for each table and query that reads a measure of a
[model](../language.md#models-paths-and-measures) the member `measures` that `emit-sql` gives its SQL: the SELECTs
that compute the measures, whose rows each reads, and the keys of the paths it relies on.

- It needs no target, and it is there also where a target refuses the query.
- The text form has it as one more line, `measures:`, with the line of `emit-sql --project`. `pietto.compiler.lineage`
  returns it as well. A relation that reads no measure has no such member or line, so every other document stays as it was.

[Measures](../spec/lineage-v1.md#measures) says more.
