### A quotient of measures is None where it divides by 0

A measure of a [model](../language.md#models-paths-and-measures) that divides by an aggregate or by another measure, with `/`
or `%`, is None where that is 0. So one group without rows, whose `order_total / order_count` is 0 / 0, does not end a
report:

```pietto
model orders:
    order_count = count()
    order_total = sum(o_totalprice)
    avg_order = order_total / order_count
    percent = avg_order / 100
```

- The type is `T | None`, as `pietto describe` shows it, and the None goes on as any other: `coalesce(avg_order, 0)` is 0, and `having
  avg_order > 100` leaves the group out.
- The SQL divides by `NULLIF(b, 0)`, on PostgreSQL, MySQL, DuckDB and SQLite, in files and projects; on DuckDB the quotient of
  a `Decimal` or a `Float` tests `b` itself. After a comparison that rules 0 out, as in `a / b if b > 0 else None`, it
  divides by `b`.
- A division for each row, in an aggregate or a dimension, and one that the query itself writes over measures still fail
  the statement at 0. Write `a / b if b != 0 else None` there.

[Quotients of measures](../language.md#quotients-of-measures) has the rule.
