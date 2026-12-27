### A database session that ends early has a detail word

A session can end while a program reads its rows: MySQL ends it when the program pauses longer than
`net_write_timeout` or `wait_timeout`, an administrator ends it, the server restarts, or the connection breaks.
Pietto reported this as `PIE-R3003` without a word, and on `mysql_rows` mostly as `PIE-R3999`, an error of Pietto
itself. It is now `PIE-R3003` with the `failure.detail` `session_missing` on `postgres_rows` and `mysql_rows`. On
`postgres_adbc` it has the word only where the server reports the end before the first rows: the driver says no
more after them, nor of a connection that breaks. A program that runs a query again after such an end can test this
word.

A MySQL server that stopped in the middle of the TLS handshake held an attempt for twice its wait, up to 20
seconds and past `seconds`. One that stopped later, in the middle of its answer to the account, held it as long
within `seconds`, on `postgres_rows` too. The whole connection now ends within the 10 seconds, or the `seconds`, of
one wait. Where the 10 seconds end the second connection of an attempt on `mysql_rows`, the detail is
`read_wait_limit_exceeded`.

### `recover` names the argument that it refuses

`recover` of a generation without a saved page answered `PIE-R1009` with the text that the workspace is absent or
invalid. The workspace is sound: `save` made that generation, or its `save_recoverable` failed before the first
page, as at the connection. The detail is now `saved_page_missing`, and the text says to call `save_recoverable`
again.

A `checkpoint` that is not the latest one of the generation had the same text and the detail
`internal_continuation_predecessor`. The detail is now `checkpoint_mismatch`, and the text says which checkpoint to pass. For
a `job` or `generation` that the workspace does not hold the text says that too.
