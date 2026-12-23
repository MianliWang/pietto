### An `Int` division fails on a zero divisor on MySQL too

`a / b` and `a % b` of `Int` values now mean the same on PostgreSQL, MySQL and
DuckDB: `/` truncates toward zero, and a zero divisor fails the statement unless
the dividend is `None`, which gives `None`. MySQL alone gave NULL for the zero
divisor, with a warning, and failed the smallest `Int` divided by 1. MySQL SQL,
in a project and in a single file, now writes the operation under a guard
([`Int` division](../language.md#int-division)). To get `None` for a zero
divisor on every target, test it:

```pietto PIE-S2106
shape Order:
    amount: Int
    quantity: Int

source orders: Order = mysql.table("orders")

query rates:
    from orders
    select whole = amount / quantity if quantity != 0 else None
```

A divisor that is a literal other than 0 and, for `/`, 1 keeps the SQL it had:
`amount / 2` stays `` `amount` DIV 2 ``.

A `where` is not such a test. MySQL merges relations and tests the conditions of
the last one first, so where one relation filters `quantity != 0` and gives
`rest = amount % quantity`, a statement that then tests `rest` in a `where`
fails for a quantity 0 at MySQL's default settings, and one that reads it in a
JOIN's `on`, `in`, `not in` or `any` under some plans. `%` returned the right
rows there before, and PostgreSQL still does. An `Int` `+`, `-` or `*` that
leaves the 64-bit range has always behaved so. Write
`amount % quantity if quantity != 0 else None`.

MySQL projects now emit an `Int` `/` wherever a value may stand, but for the
operands below. They were
BLOCKED with PIE-B1003 `binary_operator_not_admitted` outside one cell of a
literal over a field or a field over a literal. `%` takes a header parameter and
`None` too. That detail now refuses, for `%` as for `/`, an operand in which a
bind-safe `?` can hide a NULL, such as `(a if a > 5 else None) % 2`, and one that
reads a `let` with `capture` lines in a statement with a `?`; and a `/` with a
`?` whose dividend can be `None` and whose divisor computes, such as
`a / (b - n)` with a parameter `n`: name the operand first, in a `let` or, for a
JOIN `on` or a `qualify`, in an earlier query or a `let` block.

The guard writes an operand twice. An operand that reads a relation which picks
among tied rows, such as `scalar top.m` where `top` has a `limit`, is therefore
refused with PIE-B1003 `relation_read_limit_exceeded`, also for `%`, which
took it. So is one that makes a third read of another relation that MySQL stores,
such as a `select distinct` that a second output reads too or a `%` inside another
one reads, or a second read of one whose SQL holds a bind-safe `?`; behind an outer
JOIN the detail can be `outer_relation_read_limit_exceeded` or
`outer_join_chain_read_limit_exceeded`. A `let` cannot hold a `scalar` read or an
`in` of a relation, so for
each of these refusals that such a read causes, select the read in a relation of
its own, without a parameter, and divide by the output.

Each guard over the result of another multiplies what MySQL computes. A project
whose relations or `let` steps chain more than thirteen `%`, each over the last
one's result, is now BLOCKED with PIE-B1007 (eight for `/`), and a single file
with more than twelve or thirteen relations that each divide the last one's
column is refused with PIE-B1000.

DuckDB projects now divide by a field, a parameter or any other `Int`; they were
BLOCKED with `select_expression_not_admitted` unless the divisor was proved
nonzero.

An `Int` division by zero at run time is still `PIE-R3003`, and its `detail` is
now `int_division_by_zero` on `postgres_rows`, `postgres_adbc`, `mysql_rows` and
`duckdb_arrow`, where nothing else in the statement can raise the same error
([errors](../execution.md#errors)). SQLite is unchanged.

| Surface | Before | Now |
| --- | --- | --- |
| `pietto emit-sql FILE --dialect mysql`, `a / b` and `a % b` | `a DIV b` and `a % b`, NULL for a zero divisor; `DIV 1` of the smallest `Int` fails with error 1690 | under a guard, error 1690 for a zero divisor; the smallest `Int` by 1 is itself |
| `emit-sql --project`, MySQL, `a % b` and `100 / b` | VERIFIED, NULL for a zero divisor | VERIFIED, error 1690 for a zero divisor |
| `emit-sql --project`, MySQL, any other `Int` `/`, and `%` by a header parameter or `None` | BLOCKED PIE-B1003 | VERIFIED |
| `emit-sql --project`, MySQL, `(a if a > 5 else None) % 2` with `--literal-policy bind-safe` | VERIFIED, NULL for a zero divisor | BLOCKED PIE-B1003 |
| `emit-sql --project`, MySQL, `a % scalar r.m` of a `let` with `capture` lines, in a query with a parameter or a bind-safe `?` | VERIFIED, NULL for a zero divisor | BLOCKED PIE-B1003 `binary_operator_not_admitted` |
| `emit-sql --project`, MySQL, `a % scalar top.m` over a relation with a `limit` | VERIFIED, NULL for a zero divisor | BLOCKED PIE-B1003 `relation_read_limit_exceeded` |
| `emit-sql --project`, MySQL, `v = a % (n if b in tot else b)` beside `w = a in tot` over a `select distinct` | VERIFIED, NULL for a zero divisor | BLOCKED PIE-B1003 `relation_read_limit_exceeded` |
| MySQL, `where v > 0` over a relation with `where b != 0` and `v = a % b` | the rows, as on PostgreSQL | error 1690 where a row has `b` 0 |
| `emit-sql --project`, DuckDB, `a / b` and `a % b` | BLOCKED PIE-B1003 | VERIFIED |
| A bundle of a MySQL `100 / b` whose divisor or dividend is bound to a value that the old cell excluded | PIE-R1004 `slot_value_out_of_range` | runs |
| `failure.detail` for an `Int` division by zero | `None` | `int_division_by_zero`, where only that failure is possible |
