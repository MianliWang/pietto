### MySQL `lpad` takes any text and width

A MySQL project now pads a calculated text, to a
width from an `INT` field, a width past 256, one `lpad` inside another. Each
was refused with PIE-B1003.

```pietto
shape Account:
    code: Text
    width: Int

source accounts: Account = mysql.table("accounts")

query labels:
    from accounts
    select:
        label = lpad(lower(code), 12, "0")
        padded = lpad(code, width, " ")
```

You no longer write a `let` for the calculated text. MySQL computes it once.
A `BIGINT` width, which a PostgreSQL project takes, is still refused, now with
PIE-B1002 `lpad_width_out_of_range` in place of PIE-B1003. So is a width that no
value of its header parameter brings into the range, such as `width + w`.

MySQL's own `LPAD` returns NULL when the result is larger than the server
accepts, from 16,777,217 characters at the default setting. That turned a bad
width into a missing value. Both modes now fail instead, and `mysql_rows`
reports PIE-R3003 with `lpad_result_limit_exceeded`. The SQL of a single file
changes for this where the width is not a number of at most 256, and is longer:
eight such calls inside one another are now refused with PIE-B1000, past the
limit of 100,000 expression nodes. Other `lpad` SQL is the same as before.

A MySQL project also takes longer texts elsewhere. `trim`, `substr`, `coalesce`,
`nullif`, `max`, `min` and a conditional accept one that may pass 16,383 characters, such as a
wide `lpad` or a long literal. `lower`, `upper`, `replace` and `concat` take one
of up to 16,777,216 characters, also where a header parameter stands beside it. An
`intersect` or `except` refuses it with PIE-B1003 `set_text_width_limit_exceeded`.

A row of 16 MiB or more on `mysql_rows` is refused with PIE-R3004, as every row above
`batch_bytes` is. `0.2.7` reported PIE-R3003 with a `ValueError`.
