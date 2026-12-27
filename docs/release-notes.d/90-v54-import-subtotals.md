### `pietto import` converts subtotals and totals (alpha)

`pietto import convert` and `pietto import dbt` read `GROUP BY ROLLUP`, `CUBE` and `GROUPING SETS` on PostgreSQL and
DuckDB and `WITH ROLLUP` on MySQL, with `GROUPING(...)` in the outputs, `HAVING` and `ORDER BY`, as
[`rollup`, `cube`, `grouping sets` and `grouping_id`](../import.md#subtotals-and-totals).

- A total over a key that can be NULL needs its flag: `COALESCE(nation, 'All')` is refused with `PIE-S2390`, and
  the hint shows the `CASE WHEN GROUPING(nation) = 1 ...` that converts.
- MySQL returns no row for an input without rows, where the other databases return the total. The converted
  query keeps to MySQL with `having count() > 0`.
- The new `rollup_values` premise in `review.json` marks places where MySQL 8.4.13 can give
  different rows. A rollup inside a derived table or CTE can lose its totals, and an order
  or partition expression over a key can put a total in the wrong place.
- Repeat an expression key exactly. Where the server can confuse two expressions after
  simplifying them, the importer suggests giving them separate columns in a CTE.
- With subtotals, `ORDER BY` can use an expression that no output shows, such as
  `ORDER BY SUM(amount) DESC`, unless the query uses `DISTINCT`. PostgreSQL and DuckDB
  also accept `FILTER (WHERE ...)` on aggregates in these reports.
