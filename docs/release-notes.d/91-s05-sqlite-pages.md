### SQLite pages ordered by a unique column

When a row looks up a single group, a small page can sort by the first
table's non-null integer key alone. For example, if sales
have `unique(id)` and each sale joins to its customer's group, the SQL for
`order by sales.id, totals.last` with `limit 7` can sort by `sales.id` alone.
The direction and the placement of NULL stay as written. Where the joins
already keep sales first, SQLite can stop early in index order. Other plans
can still look up a few matching sales from the groups.

In a [single file](../language.md), running the SQL requires the declared
keys to hold. Duplicates can change the page. A [SQLite project](../spec/sqlite-project-v1.md)
shortens the order only for keys the file route already checks. A nullable
first column or a lookup with several matches keeps the full order.
