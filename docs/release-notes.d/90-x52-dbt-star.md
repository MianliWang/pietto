### MySQL stars in dbt models respect invisible columns

[`pietto import dbt`](../import.md#convert-a-dbt-project) now expands `SELECT *`
and `t.*` in table order, skipping columns that a MySQL snapshot or schema
dump marks `INVISIBLE`. A model can still name those columns explicitly.
The importer still refuses a star when a column has no field in the shape.
