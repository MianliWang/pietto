### Return the right rows of INTERSECT and EXCEPT on MySQL

In a MySQL project, `VERIFIED` SQL gave wrong rows for `intersect` and
`except` relations. Read more than once, or once by a JOIN, `in`, `not in`,
`exists` or `any`, they showed removed rows or failed with error 1030. A
column non-null in one operand only compared `None` as `0` or `""`. An `all`
set over 256 KiB lost copies of rows: 4,088 rows in place of 8,000.

Such a CTE now copies the set, ending with `LIMIT 18446744073709551615`,
operands read such a column as `IF(TRUE, x, NULL)`, and an `all` set numbers
equal rows with `ROW_NUMBER()` and compares them with `DISTINCT`, sorting each
operand. `save_recoverable` gets the first two repairs. A `where` on such a
relation now runs after the whole set (0.5 s in place of under 1 ms on 300,000
rows), and a chain of more than about 30 is refused with PIE-B1007. The copy does
not protect a second read in one statement, which is refused unless the rows hold a
`Float` ([what to write](../language.md#mysql-relations-that-a-statement-reads-twice)).
Other targets keep their SQL.
