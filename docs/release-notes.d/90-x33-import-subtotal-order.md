### Sorting imported subtotals keeps the group key in `HAVING`

`pietto import convert` and `pietto import dbt` now give hidden sort columns
names that leave input fields available to `HAVING`. For example, with
`GROUP BY ROLLUP(order_key) HAVING order_key > 0 ORDER BY GROUPING(order_key)`,
the filter reads the group key. It previously could read the grouping flag
and keep the grand total even when every input key was zero.
