### Compute PostgreSQL integer expressions in 64 bits

Single-file PostgreSQL SQL now widens potentially narrow `Int` operands
before `+`, `-`, `*`, `/`, `%`, unary `-` and `abs`. For example, adding
1 to an `integer` column holding 2147483647 now yields 2147483648.
These expressions can return `bigint` where PostgreSQL used to report
`smallint` or `integer`, even for an empty result. Direct reads,
`min(x)`, `max(x)`, `lag(x)`, `first(x, order by id)` and
`last(x, order by id)` keep their original widths. Integer division
still truncates toward zero. A zero divisor or a result outside signed
64 bits can still raise a PostgreSQL error.
