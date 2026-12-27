### A total that adds a row more than once is an error through a table too

**What you have to do.** Run `pietto check` (`pietto check --project` for a project) on your
programs. A program that joined orders to their lines in a table or an earlier
query and then added the order's amount over that table was accepted, and the
total held each order once for each of its lines. That is PIE-S2381 in a file and
PIE-S2333 in a project now, as it already was in one query. So is
`sum(orders.amount) window(partition by ...)` over JOIN rows, also in the query that has the
JOIN, and a `sum` over the total that a window shows on each row.

The message names the JOIN, the table and a text for each of the two totals that you
can mean. Take the one that you mean:

```pietto
table facts_by_order:
    from facts
    group by region, order_id, amount
    select region, order_id, amount, lines = count()

query once_for_each_order:
    from facts_by_order
    group by region
    select region, total = sum(amount)

table facts_by_line:
    from facts
    group by region, order_id, line_no
    select region, order_id, line_no, line_value = sum(amount)

query once_for_each_line:
    from facts_by_line
    group by region
    select region, total = sum(line_value)
```

The second gives the number that the program gave before, as for the price of the goods
that were sold. Without a key of the lines, `sum(amount * lines)` over the first
table gives it too. The editor offers both texts as quick fixes.

- Refused: `sum`, `avg`, `count(x)`, `string_agg`, `median`, `quantile`, the standard deviations
  and the variances, and the windows `sum`, `avg` and `count(x)`. `count()`,
  `sum(1 for row in group if row.high == 1)`, `min`, `max`, `count_distinct`, `any` and `all` pass.
- A total can be right for a reason that Pietto cannot prove, such as a rate table with one
  rate for each currency and no declared key. Declare the key (`rates_key = unique(currency)`), join
  the latest row with `asof`, or take `max` of the value in a group that has one. Declare a key only if
  the rows have it: the message names the condition.
- After a LEFT or FULL JOIN, a column that shows constants by a test of the line, such as
  `open = 1 if lines.qty > 0 else 0`, is None or 0 for an order without lines, and `sum(open)` passes. With
  another number there, as in `2 if lines.qty > 0 else 1`, `sum(open)` is refused, and so are `avg(open)`,
  `count(open)` and `sum(open) window(...)` with the 0: write `else None` for these three.
  The same rule for `sum` covers several levels of tests, as in
  `2 if lines.qty > 10 else 1 if lines.qty > 0 else 0`. The tests may also read
  different fields of the same line.
- Even without a JOIN, if a column chooses among constants or None and a later
  `sum` adds it, keep the 0 in a branch or fallback when calling `execute(values=...)`
  on a `bind-safe` query. This includes a choice named by a `let`,
  `sum(row.open for row in group if row.active)` and a field that a WHERE fixes to None
  beside the 0. Another number there gives PIE-R1004 `slot_value_out_of_range`.
  Version `0.2.8` bound it. A 0 selected on its own (`open = 0`) can still change.
- A constant used instead of a column that is always None does not identify a row.
  Even if both come through a table, multiplying a payment by that constant still
  counts the payment twice when a JOIN repeats it. `check` now reports that repetition.
  This includes `qty if qty is None else None` and `nullif(qty, qty)`. If only one
  branch of a `union all` has no quantity, a product without a fallback still
  contributes nothing from that branch.
- More totals over one query's own JOINs are accepted: where an `on` fills a key with a computed
  value, as `prev.month == monthly.month - 12`, `rates.month == date_trunc("month", orders.placed)` or
  `c.region == coalesce(a.region, b.region)` after a `full join` by that key. An order by `id + 1`, with an
  `Int` key `id`, leaves no tie: in the `order by` of a query, a window or a `string_agg`, written so or
  by the name of a `let` or a column. By `id + p` with a parameter `p: Int | None`, which 0.2.8 took as it
  was, it needs a test that no `None` passes in the `where`, such as `p is not None`.
- A project accepted a few totals beside a `full join` of queries of one row that added a row
  twice in the group of None. They are refused too.
- In a project, a JOIN with a table that selects a window and not the key of its rows could pass for a JOIN
  with a key, and a total beside it was wrong: `from orders`, `inner join ranked on
  ranked.customer_id == orders.id`, `sum(orders.fee)`, where `ranked` selects `customer_id` and a `rank()`. It is PIE-S2333 now.
- The refusal of one query names the second reading as well: PIE-S2381 and PIE-S2333 end in one more
  sentence.

[Through a table](../language.md#through-a-table) has the rule and both texts.
