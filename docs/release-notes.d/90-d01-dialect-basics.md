### Deduplicate direct columns and compare Boolean values

Single files can use `select distinct` on direct columns of one typed
PostgreSQL, MySQL or SQLite source, including nullable columns and
aliases. Only visible keys can order the rows. All three admit `Bool`,
`Int` and `Text`. PostgreSQL and SQLite also admit `Float`, and PostgreSQL
and MySQL also admit `Date`, `Timestamp`, `Decimal` and `UUID`. MySQL
still reports PIE-S2334 for a `Float` column in this form.

SQLite single files can count distinct finite floats and filter with
inclusive ranges and `in` or `not in` lists of the same type. A NULL in
the list leaves a non-match unknown.

PostgreSQL and MySQL projects accept all six Boolean comparisons,
including `where paid == True`. Use `same_value(a, b)` to match two NULLs.
