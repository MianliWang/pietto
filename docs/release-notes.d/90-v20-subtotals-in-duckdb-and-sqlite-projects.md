### Subtotals and totals in DuckDB and SQLite projects

`rollup`, `cube`, `grouping sets`, `grouping` and `grouping_id` work in projects on DuckDB and SQLite too. The entries on
the spelling, on single files and on projects describe one feature, which now has one meaning on all four targets:
[Subtotals and totals](../language.md#subtotals-and-totals) has its rules.

- DuckDB runs its own `GROUP BY ROLLUP`, `CUBE` or `GROUPING SETS`. SQLite has no such clause and gets one `SELECT` for
  each set, joined by `UNION ALL`, over rows that a `where` or a JOIN computes once
  ([Subtotals](../spec/sqlite-project-v1.md#subtotals)).
- The row of the grand total is there on every target when the input is empty.
- The SQL keeps clear of a fault of DuckDB 2.0.1, which leaves out a `limit` above the subtotals of a few rows.
- In a SQLite project `first` and `last` can stand beside the `having` of a query with subtotals.
- `cube` of 8 keys beside several aggregates can pass the size limit of a SQLite statement (PIE-B1007
  `artifact_byte_limit_exceeded`): list the sets that you need.

A test on a key or a flag can guard a calculation over the aggregates, including in a window key.
For example, `100 / sum(n) if not grouping(region) else 0` skips the division on the grand total.
A Decimal average in `round(avg(amount) * 0.015, 2)` keeps its exact value through the
multiplication inside such a branch.
In DuckDB projects a Boolean result or a `coalesce` can now use `CASE` to skip a calculation.
With or without grouping,
`n != 0 and 100 / n > 5` gives False at zero where DuckDB could fail the statement before.
