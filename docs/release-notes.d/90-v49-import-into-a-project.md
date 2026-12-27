### Import a report into a project (alpha)

`pietto import convert report.sql --project ROOT --module reports/late.pietto`
[writes the query as a new module](../import.md#add-a-report-to-a-project) of a project that you have, instead of a new project.

- The module imports the sources that the project's contract maps to the tables of the SQL. Where
  the equalities of a JOIN are the whole body of one exported relationship, it calls the
  relationship, as in `inner join lineitem on LineOrder(lineitem, orders)`.
- The keys of your shapes apply: a total that a JOIN would add twice is `PIE-S2333` at its
  place in the SQL.
- `--from` with a catalog snapshot, a schema dump or, on DuckDB, an Arrow or Parquet file drafts a
  shape, a source and a contract entry for each table that the project does not have, as
  `pietto contract draft` does. The shape has every column that Pietto has a type for, so that the next
  report on the table converts too. On PostgreSQL the tables of one report can have about 1,600 columns
  together; for a wider one [declare a narrow source](../import.md#check-the-limits).
- With `--from` the collation of each text column is compared with the file, and one that the file
  does not state, also because it lacks the column or the table, is a premise of every report, not only
  of the one that drafted the table.
- Nothing that exists is overwritten but the contract, which only gains entries. When a step fails, the
  project stays as it was, without new directories, and with `--draft` a refused statement is written beside the
  review and not into the project.
- `review.json` has the new member `project`, and the JSON of a finished `convert` has `module` and
  `written`. Two sources of one table are the new detail word `sql_table_conflict`
  (`PIE-M1003`), also in a new project, where 0.2.8's review tools said that no source is
  the table.
