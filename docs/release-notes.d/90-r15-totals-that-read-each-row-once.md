### Totals over JOINs with tables, fixed values and earlier queries

`check` refuses an aggregate over a JOIN that may read one stored row several
times. Its proof looked only at the JOINs of the query itself, and in a single file
only at the declared keys of sources. It now follows the values into the tables and
queries that the query reads, in both modes by the same rule, and knows more of
their rows:

- a table or query hands on each key whose fields it selects, also under another
  name, and a JOIN keeps the keys of its inputs where it repeats none of their rows;
- aggregates without `group by`, `limit 1` and `values` of one row give one row;
- a column of `values` whose literals all differ is a key, numbers up to 15 digits;
- rows of `values`, `unnest`, a table function or a walk are rows of their own without
  a declared key: a project refused every aggregate over a JOIN with them;
- `where place == 1`, in the reader or in `qualify`, of
  `place = row_number() window(partition by customer_id order by placed)` leaves one
  row for each `customer_id`;
- a part of a key can be named by a constant, in `where` or in the `on` of the JOIN, or
  by `group by`, and the rest by `on`;
- `k = id if test else None` is a key where it has a value, and a key of one operand of
  `union all` stays one where the other operands have None there.

```pietto
query first_lines:
    from orders
    left join lines on lines.order_id == orders.id and lines.line_no == 1
    select orders_total = sum(orders.amount), lines_total = sum(lines.price)
```

This was PIE-S2381 in a file and PIE-S2333 in a project, though
`line_key = unique(order_id, line_no)` allows one first line for an order.
[Each stored row once](../language.md#each-stored-row-once) has the whole rule. No SQL changes.

**Declared keys behind a table are checked.** Where a total reads a table that joins
orders to their customers, it counts each order once because the customer's key is
unique. Pietto used that key without a word. It is now a rule that the query relies
on, with the role `fan_out`: `explain --lineage`, the editor and
`emit-sql --kind check --name` list it, `pietto export-dbt --data-tests` writes its test,
and on the routes that check their input `execute()` ends with PIE-R2007
`source_key_duplicate` where the data has the key twice, instead of returning a wrong
total. So a run over such data that gave an answer before can stop now. A total that
the table does repeat is an error of `check`, as the next section says.

**A constant beside a value.** With `flag = 1 if kind == "AIR" else 0` in a table of lines,
`sum(orders.amount * lined.flag)` adds the amount of an order for each line with the flag, so it
is refused, as is a product with `part = qty if kind == "AIR" else 0`: which number stands there does
not count. Write None for a line that adds nothing: `sum(products.price * lined.part)` with
`part = qty if kind == "AIR" else None` passes, as each line is there once, also in `abs(lined.part)`.

**Outer JOINs.** A `max` or `min` of a dimension behind a JOIN to its facts reads each of its rows
once by the key of either side: after `from orders full join lines on lines.order_id == orders.id`,
with `group by lines.order_id`, or by `coalesce(orders.id, lines.order_id)`, no two groups show the
`fee = max(orders.fee)` of one order, so `sum(fee)` over that table passes.

The records of a compiled query and of a bundle name these keys, so their bytes and
their pin change where a query has such a total. Compile and export such a bundle again.
