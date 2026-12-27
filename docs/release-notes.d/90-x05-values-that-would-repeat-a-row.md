### Values with which a total would count a row twice are refused

`execute(values=...)` puts other numbers in the place of the literals of a `bind-safe` query. A total over a JOIN
can be right by those literals alone:

```pietto
query unsold:
    from orders
    left join lines on lines.order_id == orders.id
    where (lines.qty > 5 and lines.qty < 3) or lines.order_id is None
    select total = sum(orders.amount)
```

No line has a `qty` above 5 and below 3, so only the orders without a line are left, each once.

| `values=(0, 100)` | |
| --- | --- |
| Before | Ran, and added the amount of an order once for each of its lines |
| Now | `PIE-R1004`, `slot_value_out_of_range`, before the query runs |

`check` refuses the same query with these numbers written in it (PIE-S2333). See [Values](../execution.md#values).

### A query that leaves a collected list unread runs beside `qualify`, windows and `having`

`emit-sql` wrote the SQL of these queries over a relation with a `collect` output on PostgreSQL, but `compile_query`
refused them with `PIE-R1004` and `internal_compiled_collection_port` or `internal_compiled_collection_read`:

| Query over a relation with a list | Before | Now |
| --- | --- | --- |
| with a `qualify` or a window, and without the list in its `select` | refused | runs |
| `group by` the list, with a `having` | refused | runs |
