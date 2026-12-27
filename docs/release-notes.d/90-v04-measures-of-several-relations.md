### Measures of several relations in one query

On every target a query over a model may read measures of several relations at once, and group by a
field of the many side:

```pietto
query by_nation:
    from orders
    group by customer.nation.n_name
    select:
        customer.nation.n_name
        order_count
        order_total
        lines.line_quantity
    order by n_name
```

- Each order counts once in its nation, however many lines it has, and each line once. This took a
  query for each relation and a JOIN of the two. A nation without lines keeps its row, with a total of 0.
- Grouped by `lines.l_shipmode`, `order_total` counts an order once under each of its ship modes. This needs a `unique` key of
  the orders whose fields are never None; without one the read is PIE-S2907.
  Declare a suggested key only if it holds for every source that uses the shape. A table or earlier query needs
  a key of its result. Adding a source key to `select distinct` can change the total. When reading a derived
  measure from its own model avoids the repetition, the message uses that model's name in your module.
  A JOIN can stay if Pietto can prove at most one match per measured row after `where`. With a nullable
  composite key, repeating a filter on the right table in the `on` of a RIGHT JOIN can prove this while
  keeping unmatched rows. An extra `is not None` filter can drop those rows and change `count()`.
- `having`, windows, `qualify`, `order by` and `limit` read the joined groups, and an aggregate that the query
  writes itself, as `sum(o_totalprice)` or `first(o_totalprice, order by o_orderkey)`, stands beside the measures of
  the many side. A computed key such as `upper(a)` can stand in `having` even when `a` is a constant.
- The keys that the plan relies on are among the statement's premises, which the routes and `emit-sql --kind check` check.
- `any(...)` and `all(...)` over the rows of a group are measures that stand beside JOINs and paths too, on every target.
- The member [`measures`](../spec/project-cli-json-v2.md#measures) of the JSON of `emit-sql` shows the parts: `plan` is
  `"merged"`, and `branches` has one entry for each.
- On PostgreSQL a JOIN on `same_value` of two `Duration` values, and in a single file of two `Json` values, is written as
  an equality, as for the other types: the server can hash it, where it compared each pair of rows before.

[Measures of several relations in one query](../language.md#measures-of-several-relations-in-one-query) has the
rules and the measured times.
