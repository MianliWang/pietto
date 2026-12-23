### Projects take more Date, text, rounding and window-distribution forms

Projects emit seven forms that they refused before. Each gives the rows of the
same program on PostgreSQL ([Expressions](../language.md#expressions)):

```pietto
shape Order:
    id: Int
    code: Text
    ordered: Date
    shipped: Date | None
    price: Float | None
    cost: Float

source orders: Order = mysql.table("orders")

query labels:
    from orders
    select:
        label = concat("n-", Text(id))
        safe = replace(code, "&", "and")
        latest = max(ordered, coalesce(shipped, ordered))
        moved = nullif(shipped, ordered)
        amount = round(coalesce(price, cost))
```

`replace` takes a column as its search or its replacement. MySQL projects cast a
`replace` whose replacement can be longer than one character to the longest
text it can give. MySQL types the bare call too short, and a `GROUP BY`,
`DISTINCT`, set operation or window over it cut the text without an error: of
`replace(code, "a", "éé")` over a `VARCHAR(8)` of eight `a` it kept 8 of 16
characters. This changes the SQL and the result of such a `replace` with
literals, which projects emitted before. A single file has no column lengths
and still writes the bare call.

A PostgreSQL project pads to a width of any `Int` column, `lpad(code, width,
"0")`. A result of more than 268,435,454 characters, the most that PostgreSQL
gives in a UTF8 database, fails the statement as `PIE-R3003`. Where the width
can leave the signed 32-bit range, as a `bigint` column can, the failure has the
new `detail` `lpad_result_limit_exceeded` on `postgres_rows` and
`postgres_adbc` ([errors](../execution.md#errors)); for another width it is
PostgreSQL's own error, without a `detail`.

Some projects ended `emit-sql` and `compile_query` with a panic of the compiler
instead of SQL or a diagnostic, in 0.2.6 too. They now have an answer:

- On PostgreSQL, `replace` calls inside each other whose longest possible text
  has more characters than a 128-bit number can count, such as twelve over texts
  of 1,000 characters each, and a set operation, or a `lag` or `lead` with a
  default, over a text past a 64-bit number of them. They are emitted;
  PostgreSQL itself fails a text of more than 1 GB. `execute()` refused the
  rows of any such text as `PIE-R3005` `PRODUCER_OBSERVATION` and now returns
  them.
- A default of `lag` or `lead` past 128 bits. It is BLOCKED PIE-B1002
  `window_default_out_of_range`, as one past 64 bits was.

| Surface | Before | Now |
| --- | --- | --- |
| `Text(n)` of an `Int`, MySQL project | BLOCKED `cast_not_admitted` | emitted |
| `a if c else b`, `max(a, b)`, `min(a, b)` of `Date` values, MySQL project | BLOCKED `conditional_not_admitted` | emitted |
| `coalesce`, `nullif` of `Date` values, both project targets | BLOCKED `call_signature_not_admitted` | emitted |
| `replace` with a column as search or replacement, MySQL project | BLOCKED `call_signature_not_admitted` above 16,383 characters | emitted up to 16,777,216 characters, then BLOCKED PIE-B1002 `text_replace_result_out_of_range` |
| `concat` above 16,383 characters, MySQL project | BLOCKED `call_signature_not_admitted` | emitted up to 16,777,216 characters |
| `intersect` and `except` over a text that can pass 16,383 characters, MySQL project | the text itself was refused | BLOCKED PIE-B1003 `set_text_width_limit_exceeded`; `union` is emitted |
| any set operation over such a text beside one that MySQL stores as a `VARCHAR`, a `VARCHAR` or `CHAR` column or a computed text of at most 16,383 characters, MySQL project | the text itself was refused | BLOCKED PIE-B1002 `set_column_storage_mismatch` |
| `replace` by a longer text in a stored table, MySQL project | the text was cut | the whole text |
| `round` of a computed `Float`, MySQL project | BLOCKED `call_signature_not_admitted` | emitted, but not over a read of another relation, or two quotients or computed `round` calls inside each other |
| `lpad` to a `bigint` width, PostgreSQL project | BLOCKED `lpad_width_out_of_range` | emitted; a width with no 32-bit value stays BLOCKED |
| `+`, `-`, `*`, `/`, `%` and a sign over a `percent_rank` or `cume_dist` result of another relation, PostgreSQL project | BLOCKED `float_operand_not_admitted`, `float_division_not_admitted` or `float_remainder_not_admitted`, the sign `unary_sign_requires_int_operand` (now `sign_operand_type_mismatch`) | emitted |
