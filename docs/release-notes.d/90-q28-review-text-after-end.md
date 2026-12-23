### Refuse the text after a stray `END` in the review tools

`pietto-import` read a SQL file only up to an `END` that stands behind a
complete statement, without saying so: `scan` listed
`SELECT 1 END; DROP TABLE t` as one query, and `review-plan` compared only
that query. Both now refuse such a file with `sql_syntax`.
