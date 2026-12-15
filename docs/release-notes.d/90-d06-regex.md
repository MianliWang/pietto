### PostgreSQL and MySQL support native regular expression searches

`matches(text, pattern)` now works in PostgreSQL and MySQL projects and
in MySQL single files. It uses PostgreSQL's `~` operator or MySQL's
`REGEXP_LIKE` with case-sensitive matching. A NULL input gives NULL.
Both operands may be project Text parameters. The selected engine
interprets the pattern at execution time. Pattern syntax and errors can
differ between engines.
