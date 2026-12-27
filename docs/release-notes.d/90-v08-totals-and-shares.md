### Totals and shares

`total(m)` is an aggregate or a measure over every row that `where` keeps, and `total(m, by k)` the same over the rows with the
group's value of `k`, so a share stands in one query:

```pietto
query shares:
    from orders
    group by customer.c_mktsegment, o_orderpriority
    select:
        customer.c_mktsegment
        o_orderpriority
        order_total
        of_all = order_total / total(order_total)
        of_the_segment = order_total / total(order_total, by customer.c_mktsegment)
    having order_count >= 0.01 * total(order_count)
```

- This took a query for the groups, one for each total and a JOIN, or a window over the groups, which is wrong for a mean, for a
  count of different values and where one row stands in several groups. A total is computed from the rows.
- `having`, windows, `qualify` and `limit` do not change a total.
- `m` is a measure of a model or an aggregate that the query writes, as `total(sum(price))`; a query without a model has totals too.
- A model can define a share, `order_share = order_total / total(order_total)`. `check` accepted such a measure, and now queries
  read it. A share imported with its model keeps the original meaning of `total`.
  The model check refuses a total of a share even if no query reads it.
- Projects can emit totals on PostgreSQL, MySQL, DuckDB and SQLite. Single
  files can emit them on PostgreSQL, MySQL and SQLite where the target
  supports the argument types. DuckDB requires a project.
- A module may still declare a `def` or relationship named `total`.
  Passing `by` keys to a `def` named `total` gives PIE-S2908.
- In the JSON of `emit-sql`, the member [`measures`](../spec/project-cli-json-v2.md#measures) lists the totals in `totals`, which was
  an empty array, and their branches have `total_by`. For an aggregate written
  inside a share, `emit-sql` and `explain --lineage` report the declared member
  name on each branch that reads it.

[Totals and shares](../language.md#totals-and-shares) has the rules.
