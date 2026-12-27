### PostgreSQL numeric columns left out of an import

`pietto import convert` and `pietto import dbt` now suggest a fresh catalog
snapshot or omitting the column when its PostgreSQL numeric type conflicts
with other facts in the snapshot or its `typmod` is invalid. For a valid
unconstrained column, `PIE-M1003` suggests declaring a `Decimal(p, s)` field
even when the snapshot spells the type `DECIMAL` or `"pg_catalog"."numeric"`.
