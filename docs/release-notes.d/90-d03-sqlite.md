### SQLite adds joins, value windows and expressions

Use `select distinct` on direct Int, Text, Bool and Float fields of one
SQLite source or of supported joins. Repeated NULLs in a column compare
alike for DISTINCT. Projects compare Text byte for byte even on columns
declared with `NOCASE`. Single files assume `BINARY` collation.
`count_distinct` now accepts a finite Float field and ignores NULLs.

An inclusive range such as `1 <= amount <= 10`, and `in` and `not in`
lists, accept operands of one type. A NULL option keeps SQL's three-valued
logic. For example, `amount not in (1, None)` passes no rows.

Both SQLite entry points now emit conditional expressions, `coalesce`,
`nullif`, `same_value`, `concat`, `trim`, `contains` and `starts_with`.
Projects can also use `len`, `substr` and `replace` on text columns.
Single files need a literal text input for `len` and `substr`, and a
literal search string for `replace`, since SQLite can store embedded NUL.

Use `sign`, `Float` and `Text` on an Int, unary `+` on either numeric type
and unary `-` or `abs` on a Float. Signed integer literals include the
64-bit minimum. Project `count`, `min` and `max` also accept Int arithmetic
when every intermediate value stays in range. Windows can count Text
and Bool fields or average an Int field over a cumulative frame or a
whole partition.

SQLite projects can also use RIGHT, FULL and CROSS joins. Match two
Int, Text, Bool or Float fields of the same type using `==` or `same_value`.
Only `same_value` matches two NULL keys. CROSS pairs every row with
every row of the new input and takes no `on` clause.

Projects can use `lag`, `lead`, `first_value`, `last_value` and `nth_value`
with a direct field from one source. Projects also support `percent_rank`,
`cume_dist` and `ntile`.
Window offsets, positions, bucket counts and defaults must be literals.

The PIE-B1003 suggestions for unsupported query shapes, expressions and
aggregates describe the [SQLite project limits](../spec/sqlite-project-v1.md#admission).

SQLite single files and projects can read `Bytes` from `BLOB` columns.
Test for NULL or compare two such columns with `==` and `!=`. The project
contract uses `sqlite_blob` storage and the `bytes` domain. The file route
returns Arrow binary data, preserving embedded zero bytes and empty values.
