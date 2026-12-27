### `pietto import convert` reads whole reports (alpha)

The review tools converted selected columns, simple filters and some totals.
[`pietto import convert`](../import.md#see-what-converts) also takes comma lists and every kind of JOIN,
computed columns, `CASE`, `LIKE`, `IN`, `BETWEEN`, dates with constant intervals, `EXISTS` and
`IN` with a subquery, derived tables and CTEs, `HAVING`, `DISTINCT`, `ORDER BY`,
`LIMIT`, windows and set operations.

Seven of ten TPC-H reports convert on PostgreSQL, MySQL and DuckDB with no edit but the spelling of
tables and days, and on SQLite two of the seven [need one more edit each](../import.md#see-what-converts).
The other three end in a `LIMIT` over an order with ties, which can
keep other rows on each run: with the keys of the tables `PIE-S2389` names the column that ends the
order.

- `--from FILE` reads the unique keys of the tables from a catalog snapshot or a schema dump. A total
  over a JOIN and a `LIMIT` need them, and an emission contract has none.
- A name that no field of the contract has can be a column of the table all the same, which the server reads before a
  column of the query around it and before a label in `GROUP BY`. Such a name is
  `sql_column_missing`, unless `--from` names a file that lists the table's columns.
- `--draft` writes a refused statement as a project with a comment and a gap at each part
  that has no rule, and with the line for a key where a total or a `LIMIT` needs one.
- A refusal names every part without a rule, not only the first.
- `review.json` has a certificate for each part of the SQL, with what the equality rests on:
  a collation that ignores case, a number that Pietto's types cannot hold, or PostgreSQL's own
  number of decimal places of an average, where Pietto gives 12. A second reader checks the certificates before anything is written;
  `PIE-M1009` reports a mismatch.
- `source.tables` replaces the members `namespace`, `relation`, `project_source` and `occurrences` of
  `source`. `outline` is null for a statement that the outline cannot describe, and `status` tells
  a candidate from a draft.
- A text made of constants, such as the label of a `CASE`, sorts by the collation of the database.
  On PostgreSQL a statement that sorts by one is refused, unless a catalog snapshot that
  `--from` names says that the database sorts by code points.
- A test within a test needs parentheses: databases read `a = b IN (c)` in different ways.
- A statement can have 2,048 tokens, 32 JOINs, with those of a comma list, and 32 open brackets, where the review tools stopped at
  256, 8 and 16, and a contract 256 sources, where they stopped at nine. A contract can
  hold tables that the statement does not read.
- Comments no longer stop a conversion on MySQL, DuckDB and SQLite, and on MySQL an unquoted name such as
  `month` or `status` is a name.
