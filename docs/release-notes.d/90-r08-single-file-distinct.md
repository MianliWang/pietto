### PostgreSQL DISTINCT in a single file

A table or query over one typed `postgres.table` source can now select
distinct `Int` columns, including nullable columns. For example,
`select distinct customer = orders.customer_id` returns one row for
each customer and at most one NULL. ORDER BY can name the selected
columns or their aliases, then LIMIT applies to the distinct rows.
A hidden ORDER key now gives PIE-S2340 at the key. Other single-file
DISTINCT forms and schema version 1 projects keep PIE-S2334.
