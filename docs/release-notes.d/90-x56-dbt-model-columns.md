### MySQL columns of dbt models missing from the catalog

[`pietto import dbt`](../import.md#convert-a-dbt-project) now checks a MySQL
model's outputs against the columns in a snapshot or schema dump supplied
with `--from` even when `catalog.json` omits the model. If the model selects
`customer_id` by name and its table marks that column `INVISIBLE`, a later
`SELECT *` from the table omits it. Readers can still name `customer_id`
explicitly. Ephemeral models expose all their query outputs.
