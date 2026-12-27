### `Float` window sums and averages in SQLite single files

`pietto emit-sql FILE --dialect sqlite` now writes a window `sum` or `avg` of
a `Float`, over one `sqlite.table` source or a JOIN of such sources:

```pietto
shape Payment:
    id: Int
    account: Text
    amount: Float

source payments: Payment = sqlite.table("payments")

query balances:
    from payments
    select:
        id
        balance = sum(amount) window(partition by account order by id)
    order by balance desc, id
```

Named windows, computed keys over one source and `rows`, `range` and `groups`
frames work as on the other targets. Each key of the window's order states the place of
`None`: last, or first where the source says `nulls first`.

SQLite itself answers an infinity or NULL for a total past the finite range.
The SQL tests each total, so the statement ends with
`bad JSON path: 'Pietto Float overflow'`, as a grouped `sum` does.

A frame starts at `unbounded preceding` and ends at `current row` or
`unbounded following`. A moving frame, such as
`rows between 1 preceding and current row`, stays refused with PIE-B1000:
SQLite would take the rows that leave the frame back out of a running total,
which keeps the rounding of large values that have left. For the other window
functions, windows over grouped rows and `qualify` see
[tables, queries and windows in SQLite single files](90-r07-sqlite-single-file-queries-over-queries.md).

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql FILE --dialect sqlite`, a window `sum` or `avg` of a `Float` | PIE-B1000 `... has no window yet` | emitted, checked |
| The same, `order by` such a window output | PIE-B1000 | emitted, by the position of the output |
| `emit-sql FILE --dialect sqlite --kind check`, a check whose body selects such a window | PIE-B1000 | emitted, but for two outputs whose names differ only in case |
| The same, a check with `group by` and two outputs whose names differ only in case, such as `Total` and `total` | emitted, but its SQL read the first of the two for both, so a violated rule could hold | PIE-B1000 `SQLite reads the outputs Total and total of a derived table as one name; rename one of them` |

A statement with many long parts, such as 40 outputs over one named window with
a long computed key, could take gigabytes of memory on every target before
`emit-sql` refused its file at the 64 MiB output limit. The writing now stops at
the part that passes the limit, with a diagnostic that names the limit.
