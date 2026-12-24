### Compare two `Float` columns anywhere on MySQL

A MySQL project compared two `Float` columns in a few statements only. It now
emits `==`, `!=`, `same_value`, `in` and `not in` of `Float` values wherever a
PostgreSQL project does: in SELECT items, WHERE and `any(...)`, over a let with
`capture` lines, and in a JOIN `on`, a FULL JOIN among them.

```pietto
query price_changes:
    from orders
    let old = archive
    inner join old on old.id == orders.id
    where orders.price != old.price
    select orders.id, orders.price, before = old.price
```

MySQL 8.4 compares `-0.0` and `0.0` as equal, but finds a `Float` in a
temporary table in `MEMORY` by its bits. A row could then stay unmatched, and a
semijoin could return one twice, without an error. Where MySQL may look a value
up in such a table, both modes now compare `x + 0e0` with `y + 0e0`, which are
`0.0` for both zeros: in `any(...)` and `in` over a relation, and over the rows
of a relation that MySQL stores, such as a grouped one. There `x == 0.0`,
`0.0 <= x <= 0.0` and `x <= 0.0 <= x` lost rows as well, and so did a test of the
row outside an `any(...)`: `any(o.id == a.id and a.x == 0.0 for o in b)` in a
project, and with `Float(0)` in a single file, there also beside an `Int` or a
`Decimal` of that row. They now compare such sums too, also of the constant,
which can be `-0.0`.
Other comparisons over the rows of source tables keep the columns, but for
[those with a zero beside an order](../language.md#a-float-equality-that-mysql-answers-from-an-index).
Details:
[Float values](../language.md#mysql-float-equality).

**The text of a MySQL query with such a comparison changes, and its rows can:**
the rows that MySQL missed or gave twice are right now. MySQL uses no index for
`x + 0e0`: on MySQL 8.4.12 an `any(o.x == a.x for o in b)` over an indexed
`Float` of 100,000 rows takes 87 ms for 1,000 rows of `a`, 11 ms before. Beside an
indexed `Int` key it takes 113 ms for 20,000 rows, 87 ms before, and a JOIN with a
grouped relation about as long as before. Write a test of the row outside before
the `any`, as in `a.x == 0.0 and any(o.id == a.id for o in b)`: there it keeps its
column and an index on it.

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql --project`, MySQL, `==`, `!=` or `same_value` of two `Float` fields outside a few statements | BLOCKED PIE-B1003 `comparison_types_not_admitted` | VERIFIED |
| The same, `x in (y, 0.5)`, and `x in r` in a WHERE over a let with `capture` lines | BLOCKED PIE-B1003 `membership_types_not_admitted` | VERIFIED |
| The same, FULL JOIN on a `Float` `==` or `same_value` | BLOCKED PIE-B1003 `full_join_not_admitted` | VERIFIED |
| The same, `x in r` and `x not in r` of a `Float` | `x IN (SELECT e.c ...)` | `x + 0e0 IN (SELECT e.c + 0e0 ...)` |
| `pietto emit-sql FILE --dialect mysql`, two `Float` columns in `any(...)` or over a stored relation | `x = y` | `(x + 0.0) = (y + 0.0)` |
| The same, a `Float` and an `Int` or `Decimal` column | `x = n` | `(x + 0.0) = CAST(n AS DOUBLE)` |
| The same, a `Float` and an `Any` column, which can hold a `-0.0` too | `x = c` | `(x + 0.0) = CAST((c + 0.0) AS DOUBLE)` |
| A project, a `Float` of a stored relation, or of the row outside an `any(...)` or a let, beside a literal or a parameter, or in a range that reads one | `x = CAST(0.0e0 AS DOUBLE)`, `x BETWEEN a AND b` | `x + 0e0 = CAST(0.0e0 AS DOUBLE) + 0e0`, `x + 0e0 BETWEEN a + 0e0 AND b + 0e0` |
| A single file, a `Float` of a stored relation beside a literal, or in a range | `x = 0.0`, `x BETWEEN 0.5 AND 1.5` | `(x + 0.0) = 0.0`, `(x + 0.0) BETWEEN 0.5 AND 1.5` |
| The same, or of the row outside an `any(...)`, beside a constant such as `Float(0)` | `x = CAST(0 AS DOUBLE)` | `(x + 0.0) = (CAST(0 AS DOUBLE) + 0.0)` |
| The same, an `Int` or a `Decimal` of the row outside an `any(...)` beside such a constant | `n = CAST(0 AS DOUBLE)` | `CAST(n AS DOUBLE) = (CAST(0 AS DOUBLE) + 0.0)` |
| Project JSON, the `ranges` of such a comparison | none of this role | the `syntax` role `float_comparison_zero` |

`save_recoverable` and `recover` refuse the forms that `0.1.11` refused, as
every form that opened after it.
