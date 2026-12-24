### Refuse the text after a stray `END` in the review tools

`pietto-import` read a SQL file only up to an `END` that stands behind a
complete statement, without saying so: `scan` listed
`SELECT a FROM t END; DROP TABLE t` as one query, and `review-plan` compared
only that query. `scan` now gives such a file the status `sql_syntax`, and
`review-plan` refuses it with `sql_syntax`.
