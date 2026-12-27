### A project joins a table that groups, ranks, orders and limits

A query with a JOIN can now read such a table in a project, as in a single file:

```pietto
table best_customers:
    from orders
    group by customer_id
    select:
        customer_id
        total = sum(amount)
        place = rank() window(order by total desc, customer_id)
    order by total desc, customer_id
    limit 10

query best_orders:
    from orders
    inner join best_customers on best_customers.customer_id == orders.customer_id
    select orders.id, best_customers.place, best_customers.total
```

A project refused the query with the bare PIE-S2333
`Project relation semantic completion is unavailable` where the table grouped
its rows and had a window, or where it had an `order by` or a `limit` beside
`group by` or a window. The JOIN of a table with a `qualify` was accepted before.

### A project orders `string_agg` by a computed `let`

`string_agg(name, ",", order by rank, id)` after `let rank = abs(score - 5)` is
accepted in a project on PostgreSQL, DuckDB and SQLite, as in a single file. It was
PIE-S2333, and beside a JOIN `emit-sql` or `compile_query` refused it.

### More errors of a project say what is wrong

| Program | Before | Now |
| --- | --- | --- |
| An output without a name, such as `select id + 1` | the bare PIE-S2333 | PIE-S2304 at the output, as beside a JOIN |
| A grouped query that selects a `let` that is no key, also with a JOIN | the bare PIE-S2333 | PIE-S2329, or PIE-S2102 where it has another name there, as in a single file |
| An error inside an expression, such as `w = nope + 1`, beside a selected `any(...)` | the bare PIE-S2333 | the error, such as PIE-S2102 |
| A grouped query, or one with an aggregate, that selects an `any(...)` | the bare PIE-S2333 | PIE-S2319 or PIE-S2312, as in a single file, and the other errors beside it |
| A grouped query that selects an unknown field, over a table with a computed output, a group, a window or a JOIN | the bare PIE-S2333 | PIE-S2102 at the field |
| `order by` of an aggregate without `group by` | the bare PIE-S2333 | the same code at the `order by`, which it says to remove |
| A named window that no call reads, also beside other windows, whose base is missing, is a cycle, stands twice or states a part again | accepted by `check`, refused by `emit-sql` (PIE-B1003) | PIE-S2110 to PIE-S2113, as in a single file |
| `qualify` reads a `let` with an `any(...)` or a header parameter, or, beside a JOIN, a name of a field and of an output | PIE-S2332 | the same code, which names a way; none where both the `any(...)` and the windows or the `where` read a header parameter |

In every other command than `check` such a program was refused before too.

### Lineage of a `def` that is named `unnest`

A call of your own `def unnest` in a `let` is an ordinary call. `explain --lineage`
ended with exit `2` and called it a defect in Pietto. An output that hands on a
value of an `unnest` element has no value in lineage now; it said `literal`.
