### MySQL reads a running `min` or `max` once

A running `min` or `max`, as `max(level) window(order by day)`, took a time that grew with the
square of the rows on MySQL, which reads the whole frame again for each row: over 10,000 rows
8 seconds. In

```pietto
shape Reading:
    id: Int
    station: Int
    day: Date
    level: Int | None
    reading_key = unique(id)

source readings: Reading = mysql.table("readings")

query extremes:
    from readings
    select:
        id
        highest = max(level) window(partition by station order by day)
        own = max(level) window(partition by station order by level)
```

the SQL now has a form that MySQL reads once:

```sql
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    `id` AS `id`,
    MAX(COALESCE(`level`)) OVER (PARTITION BY `station` ORDER BY `day` ASC, `level` DESC ROWS UNBOUNDED PRECEDING) AS `highest`,
    MAX(COALESCE(`level`)) OVER (PARTITION BY `station` ORDER BY `level` IS NULL, `level` ASC ROWS UNBOUNDED PRECEDING) AS `own`
FROM `readings`;
```

Rows that tie share one value in the default frame. They now stand by the value, the greatest first
for `max`, so each of them has it. Over one partition of 10,000 rows such a first column took 7
seconds in `0.2.8`, and more than 20 over 100,000, where it now takes 0.1. MySQL computes the second one
over 1,000,000 rows in 1.0 seconds, where it took 4.3.

Several such calls of one window share it in a derived table, and the SELECT around it takes the
values of the last of the rows that tie: a `min` and a `max` of each of five columns take 0.45
seconds over 100,000 rows, for 0.8 in `0.2.8` with 10 rows in a partition and 3.6 with 100.

The same holds for a frame from the current row to the end of the partition, and for the first
order key itself over most `rows` frames: `min(x) window(order by x rows 40 preceding)` is
`FIRST_VALUE(x)`. [The language page](../language.md#mysql-min-and-max-of-a-window) lists the
forms. Both modes have them.

- **Compatibility.** The rows are the same and the SQL of these MySQL statements changes: emit
  it again. A `min` or `max` of a value that is never `None` loses its `COALESCE` over most `rows`
  frames.
- **Ranges of project SQL.** The text between the calls of one value has the new `syntax` role
  `window_extreme_text`, and an added order key the roles of the others. What the derived table
  has beside the values has the roles `window_tie_item`, `window_tie_alias` and `window_tie_column`.
- **Many windows.** Where these forms would give a SELECT more than four windows and more than the query
  names, `min` and `max` keep the windows of the query, as in `0.2.8`: with three windows that each
  have a `max` and a `count`, for example.
- **What stays slow.** A long moving frame of a window with another key, such as
  `max(level) window(order by day rows 1000 preceding)`.
