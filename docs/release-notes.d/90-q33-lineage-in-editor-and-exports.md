### Column lineage in the editor and in exports

`pietto lsp` shows the column lineage that `pietto explain --lineage` reports.

- Hover on the name of an output column of a table or query, its alias or the
  field it selects, ends with the source fields that its value reads, through
  lets, upstream tables and queries, imports and packages, as in
  `reads: orders.amount, models/rates.pietto/rates.factor`. An alias had no
  hover before; it now shows `output NAME` with that line. An output that
  reads no source field is as before.
- `textDocument/references`, which `initialize` now advertises, answers on a
  source field, at its shape field or at any read of it, with every place of
  the project where a value or a row role of a table or query reaches the
  field: the locations that `explain --lineage --uses SOURCE.FIELD` lists.
  `context.includeDeclaration` adds the shape field. In earlier releases the
  request was refused with `-32601`.

`pietto export-dbt` and `pietto export-cube` have a new option, `--lineage`.
It writes for each model column, as `config.meta.pietto.lineage`, and for each
Cube dimension, as `meta.pietto.lineage`, the source fields that its value
reads with their transforms, and the fields that its own window, ordered
aggregate or `scalar` read uses with their roles. Without the option it
changes neither export. With it, a statement that reads a
source of a module whose path the exporter cannot write is refused as
`dbt_statement` or `cube_statement`.

These additions are alpha, as their pages say:
[LSP editor facts](../spec/lsp-editor-facts-v1.md#column-lineage),
[dbt export](../spec/dbt-export-v1.md#column-lineage) and
[Cube export](../spec/cube-export-v1.md#mapping).
