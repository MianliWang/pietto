### A text that lists a joined row more than once is an error in a project too

A project accepted a `string_agg` whose conditional takes its text from a row that a JOIN repeats:

```pietto
query notes_by_region:
    from lines
    inner join orders on orders.id == lines.order_id
    group by orders.region
    select:
        region = orders.region
        notes = string_agg(orders.note if lines.qty > 1 else None, ", ", order by lines.id)
```

It listed the note of an order once for each of its lines with a `qty` above 1. That is
PIE-S2333 now, as it was PIE-S2381 in a file and as `sum`, `avg` and `count` of such a conditional
already were in both. The message names the JOIN and has a text for each of the two lists that you can
mean: each order once, or its note once for each line, by a first query that groups by the key of the
line and selects `line_value`. In a file too the message of a `string_agg` had told to multiply the
value by its number of lines.

- In files and in projects, a value that is chosen within a longer one is judged too:
  `lower(orders.note if lines.qty > 1 else "-")`, `coalesce(orders.note, lines.flag)` and
  `nullif(orders.note, lines.flag)` in a `string_agg` over JOIN rows are refused.
  `nullif(a, b)` is a value of the row of `a`, whatever `b` is, also in a window and in a column of a
  table that is added later.
- Accepted as before: a text of the row that is there once, as
  `string_agg(lines.flag if orders.paid else None, ",", order by lines.id)` or
  `concat(orders.note, lines.flag)`, a text of constants, and every `min`, `max` and `count_distinct`.
- Accepted now: a value that takes the place of a None is read in the rows where that is None, so
  `sum(lines.price if lines.price is not None else orders.fee)` after a `full join` passes where `price` is
  never None in a line.
- Refused now in both modes: a conditional of a `string_agg` that shows one stored row by two of its
  values, as `orders.note if lines.line_no == 1 else (orders.note if lines.line_no == 2 else None)`. It
  listed the note of an order with both lines twice. Accepted as before where no order has both, as
  with `lines.line_no is None` for the second test behind a `left join lines`.
- Accepted now, in a file as in a project: a total beside a table whose key only an outer JOIN leaves
  None. After `full join b on b.id == a.id` in a table, `a.id` names one row of it where it has a
  value, and behind a LEFT JOIN the key of a grouped table names one group, the one without a value
  too.
- A window that a JOIN repeats rows for, as `sum(nullif(orders.fee, lines.qty)) window(...)`, has a
  text of three queries that compiles, where no `sum` over a group takes the form of its value.
- Accepted now in a project too, over the rows of a JOIN: a value that an `any(...)` decides without a
  field of these rows, as `sum(1 if any(line.qty > 5 for line in lines) else 0)`.
- A project names a `first` or `last` over JOIN rows within a longer output, as in
  `coalesce(first(orders.note, order by orders.id), "-")`, with PIE-S2334 alone, as a file does.
- PIE-S2315 of a `count` says what `count` takes (a field, fields and constants joined by `+`, `-`,
  `*`, `%`, `and` and `or`, `lower(...)`, `trim(...)` or `len(...)` of these, or a conditional) and names a way
  for the argument, also as the JSON `suggestion`. It said that `count` takes a field alone.

[Conditionals over JOIN rows](../language.md#conditionals-over-join-rows) has the rule.
