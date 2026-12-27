### Use Pietto models in Cube

For PostgreSQL projects, `pietto export-cube` now writes keys, joins,
dimensions and measures from your models. Query `orders_view` to start
at `orders`, even when you group by a field of its lines. A missing
line has `NULL` for every dimension, including calculated ones. When
a model uses an import alias, the view takes that alias. Check
`meta.pietto.omitted` for each path, member or view Cube cannot
represent and the reason. A reserved relation name can prevent a join
or view even with an import alias. If two paths lead to the same relation,
give the second role its own table. The export lists both paths through
any shared steps. If the ambiguous path entries exceed 64 MiB, the
command returns `batch_output_limit` and writes no YAML.

See [Cube export](../spec/cube-export-v1.md#models) for how a view names
members and how a filter affects measures.
