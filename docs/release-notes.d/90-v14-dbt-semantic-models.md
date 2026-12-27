### Export Pietto models to dbt

For a PostgreSQL project with `model` blocks, `pietto export-dbt` now writes
[semantic models and metrics](../spec/dbt-export-v1.md#semantic-models) for
MetricFlow and a day spine covering the data. The summary counts semantic
models, metrics and omitted members. Each omission has a reason under
`config.meta.pietto.omitted`. These include averages, quotients, measures
without a time dimension and paths that MetricFlow cannot tell apart.

A project with only sources and their models can now export. A source's
model follows `--module` and `--name` when there is no `--kind`. The package
reserves `<prefix>__time_spine` and `<prefix>__<model>` for generated SQL.
Name collisions, including those with physical tables, can refuse the
export. If your dbt project has a day spine already, disable the package's
spine. Projects without models keep the same output.

A path with one field equality can supply a foreign entity in either
direction of the equality, including when an unambiguous field has no
qualifier. With `--model-checks`, a generated model of computed columns
declares its selected direct upstream models with `ref()`, including
tables and queries imported under aliases. The SQL body stays unchanged.
