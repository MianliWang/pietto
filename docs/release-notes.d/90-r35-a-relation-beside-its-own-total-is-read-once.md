### MySQL reads a relation once beside its own total or its own previous row

A share of a total, or the change since the last year, reads one relation twice. MySQL
stores such a relation, and a second read of it fails with error 1146 when the server has
no memory left for temporary tables. Now the statement reads it once, and a window
gives the total, or the earlier row, beside each row. No program has to change:

```pietto
query all_shops:
    from yearly
    select total = sum(revenue)

query report:
    from yearly
    cross join all_shops
    select yearly.shop, yearly.year, share = yearly.revenue / all_shops.total
```

The SQL of `report` holds `SUM(...) OVER ()` in place of a JOIN with a second read of `yearly`. The
same holds for a `left join` or `inner join` of a relation with its own row one key before, such
as `p.shop == yearly.shop and p.year == yearly.year - 1`, which `LAG` gives, and only where that year is
there. It works in single files and projects, and in what `compile_query()` compiles for `execute()`.
Saved results run the statement as authored, as before. `--rewrite-rules off` writes the authored statement.

- **Time.** Such a statement mostly takes as long as before, 0.9 to 1.1 times. Where the reader wants one
  shop, `where yearly.shop == "Oslo"`, MySQL computes the groups of that shop alone beside an earlier row: 1 ms
  in place of 1,046 over 600,000 rows. MySQL stores each group once
  more for a window, so a total beside nearly as many groups as the table has rows takes longer: 0.64 seconds for
  0.34 with 150,000 groups. Where a declared key says that groups are so many, the statement stays as it was.
  In a project an earlier row takes longer too where the groups have a long Text key, 1.2 times, or where many columns are
  compared: 1.5 times with 20 sums of 20,000 groups.
- **What stays as it was.** A relation with a value that can fail, such as `rate = revenue / parcels` in a query over the
  groups: a window computes it for each row, also for one that `where parcels != 0` of the reader drops. Compute
  the rate in the reader, and the relation is read once. And a statement that adds up Floats, or takes
  the mean of an `Int`, in that relation, below it or above it, as `avg(growth)` of the growth of each year: the last
  digits depend on the order in which MySQL adds the rows.
- **Errors.** We ran 300 such statements 250,000 times on a server whose memory for temporary tables was
  used up: as authored, 44 % of the runs failed with error 1146, and as they are now, none.
- **A window without an order in a project on MySQL** has the SQL `OVER ()` now, as in a single file. The frame that
  stood there, `RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW`, has the same rows, but MySQL computed the
  `max` or `min` of all rows for each row again: 600,000 rows took more than 40 seconds, and take 4.

[The language page](../language.md#one-read-of-a-relation-beside-its-own-total) has the rule, its
premises and why the rows stay the same.
