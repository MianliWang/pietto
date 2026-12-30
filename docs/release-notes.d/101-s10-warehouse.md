### Window filters and dated lookups in warehouse SQL

BigQuery, Snowflake, Trino and Redshift now compile
[named windows, navigation and moving aggregates](../spec/warehouse-sql-v1.md#navigation-aggregates-and-window-filters).
Use `qualify` to select each group's first rows before sorting and paging.
For [a keyed ASOF join](../spec/warehouse-sql-v1.md#backward-asof-joins)
on dates, an exact start date belongs to the new interval. A left join
retains orders without a price. Projects can read [typed query parameters](../spec/warehouse-sql-v1.md#query-parameters)
with one placeholder and byte range per SQL occurrence. Both file and project compilation run
offline. The checks cover SQL generation and local results only.
