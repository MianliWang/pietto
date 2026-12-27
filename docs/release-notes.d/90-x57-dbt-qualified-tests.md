### dbt tests on models that select `t.*`

When a model passes on every row of one table, [`pietto import dbt`](../import.md#convert-a-dbt-project)
now carries its `not_null` and `unique` tests back to that table through
`t.*` just as through `*`. This also covers an invisible MySQL column
named alongside `t.*`. A model that reads the result can use the key
to order rows before a `LIMIT`.
