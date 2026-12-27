### Comparing columns across schema files

`pietto contract draft`, `pietto import convert` and `pietto import dbt`
now report `draft_input_mismatch` when MySQL snapshots or schema dumps
disagree about whether a column is `INVISIBLE`. Previously, the order of
`--from` files could change which columns a draft read from `SELECT *` or
matched in a `NATURAL JOIN`. A dbt catalog leaves visibility to the files
that state it.

SQLite inputs must also agree on the field a new shape would declare.
For example, `DATE` and `BOOLEAN` now conflict, as do `BLOB` and a column
without a declared type. `BOOL` and `BOOLEAN` still agree.
