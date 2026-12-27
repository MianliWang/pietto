### PostgreSQL numeric columns in contract drafts

`pietto contract draft` now reads a negative scale such as `numeric(5,-2)`
the same way from a schema dump, a dbt catalog and a PostgreSQL snapshot.
Declare the field as `Decimal(p, s)` to supply the digits that the SQL
checks. A new shape still leaves the column out and the review tells you
how to declare it. Empty parentheses in `numeric()`, `decimal()` or `dec()`
now give `source_column_unrepresentable`. Use `numeric` for a column without
a declared precision.

If one input gives a column as `numeric` and another as `real` or `inet`,
the draft now reports `draft_input_mismatch` in either input order, even
when `--queries` reads only other columns.
