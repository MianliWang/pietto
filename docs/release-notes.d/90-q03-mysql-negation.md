### Fail on overflow after a double negation on MySQL

MySQL computes `-x` as a `DECIMAL` where it knows `x` as a constant below zero,
such as in `-(-2)`, in `-(1 - 3)`, or in `-z` where another query, or a MySQL
view, writes `z = -2`. A `DECIMAL` does not stop at 64 bits, so
`amount * -(-2)` gave a number beyond `Int`, and a `where` over it kept rows,
where PostgreSQL fails with SQLSTATE 22003. `mysql_rows` refused such a result
with `PIE-R3005`, even when each value fitted.

Pietto now writes these negations for MySQL as a subtraction, which stays a
`BIGINT` and fails with error 1690 (SQLSTATE 22003) on overflow:

```sql
CAST(0 AS SIGNED) - (-2)
```

In a project this is the form of each `Int` negation except of a literal, so
**the MySQL SQL of `-amount` changes too**, to
``(CAST(0 AS SIGNED) - `s0`.`amount`)``, with the same rows. An `order by -x`
key changes in the same way. A single file changes only where the value comes
from no source column; `-amount` keeps its SQL there, also for an `UNSIGNED`
column. In a single file, the negation of a constant that a MySQL view itself
holds is still a `DECIMAL`. `Float` and `Decimal` negations and the other
databases are unchanged.
