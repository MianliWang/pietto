### Comparing foreign keys across files

When several `--from` files describe the same table, `pietto contract draft`
and `pietto import convert` now compare foreign keys using the same name
rules as a lookup. For example, `REFERENCES orders` and `REFERENCES ORDERS`
can name the same parent on SQLite and DuckDB. MySQL compares schema and
table names according to the snapshot's `lower_case_table_names`, even
when the snapshot follows both schema dumps.

If the inputs disagree about a relation, a column's collation or the
server, `draft_input_mismatch` now names the two files that supplied the
conflicting facts.
