### The limits of a database server have detail words

A statement that a limit of the PostgreSQL or MySQL server ends is `PIE-R3003`, and `failure.detail` was
`None`, so a program could not tell a full sort buffer from a wrong name in the SQL. The detail is now a word
that names the limit, and the [detail words](../spec/diagnostics.md#detail-words) say which setting raises it,
or which part of the query to make smaller:

| `failure.detail` | MySQL error | PostgreSQL SQLSTATE |
| --- | --- | --- |
| `server_memory_limit_exceeded` | 1037 | 53200 |
| `connection_memory_limit_exceeded` | 4082 | |
| `global_connection_memory_limit_exceeded` | 4081 | |
| `sort_memory_limit_exceeded` | 1038 | |
| `temporary_space_limit_exceeded` | 1114 | 53400 |
| `disk_space_limit_exceeded` | | 53100 |
| `join_size_limit_exceeded` | 1104 | |
| `lock_wait_limit_exceeded` | 1205 | 55P03 |
| `statement_time_limit_exceeded` | 3024 | |
| `transaction_time_limit_exceeded` | | 25P04 |
| `transaction_idle_limit_exceeded` | | 25P03 |
| `packet_size_limit_exceeded` | 1153 | |
| `prepared_statement_limit_exceeded` | 1461 | |
| `account_limit_exceeded` | 1226 | |
| `stack_depth_limit_exceeded` | 1436 | 54001 |
| `matches_time_limit_exceeded` | 3699 | |
| `matches_stack_limit_exceeded` | 3698 | |

- The words reach `execute`, saved results, relay, jobs, R2 and the commands that print a failure, for the
  statement itself and for a check that runs before it. Codes, reasons, categories, JSON shapes and SQL are
  unchanged: PostgreSQL's statement timeout stays `PIE-R3002`. A program that took `None` for one of these
  failures now reads the word.
- One more word names a limit of Pietto itself: `mysql_rows` waits at most 10 seconds for each read, and past
  that the detail is `read_wait_limit_exceeded`. At MySQL's default settings a statement that sends no row for
  that long, or waits that long for a lock, has this word: a setting of the server helps only
  [below those 10 seconds](../execution.md#server-limits). The failure now comes at those 10 seconds. It came up
  to 10 seconds later, also past the `seconds` of the attempt, because Pietto waited for the busy session once
  more before it closed the connection.
- The word comes from the error number, never from the server's text. An error that does not say which limit it
  met keeps `None`: PostgreSQL's 54000, and MySQL's error 3, which a full disk under `tmpdir` gives as any
  other file error does. No message holds the server's text or a value of a row.
