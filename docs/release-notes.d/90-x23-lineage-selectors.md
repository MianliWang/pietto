### Selecting a source field for column lineage

`pietto explain --lineage --uses` and `pietto.compiler.lineage(path, uses=...)`
now reject malformed selectors such as `raw.` and `raw.id.more` even when
`raw` has no shape. A field named `select` still works as `raw.select`.

If two modules declare `orders` and only one declares its `amount` field,
`--uses orders.amount` now lists both modules. Choose the source with
`--module` (or the `module` argument in Python) before Pietto checks the field.
