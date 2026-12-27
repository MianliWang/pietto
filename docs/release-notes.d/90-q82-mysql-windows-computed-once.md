### MySQL computes an equal window once

MySQL computes every `OVER (...)` of a SELECT by itself, also two of one text,
where the other databases compute such a window once. Pietto now defines a
window that two or more calls read once in the `WINDOW` clause, and the calls
read its name:

```pietto
shape Reading:
    id: Int
    station: Text
    level: Int
    id_key = unique(id)

source readings: Reading = mysql.table("readings")

query running:
    from readings
    select:
        id
        before = lag(level) window(partition by station order by id)
        after = lead(level) window(partition by station order by id)
```

```sql
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    `id` AS `id`,
    LAG(`level`) OVER `__pietto_window` AS `before`,
    LEAD(`level`) OVER `__pietto_window` AS `after`
FROM `readings`
WINDOW
    `__pietto_window` AS (PARTITION BY `station` COLLATE utf8mb4_0900_bin ORDER BY `id` ASC);
```

A window that a `let` names stays apart from an equal one that has another name
or that a call writes out, so use one name for all such calls.

This holds for single files and projects, for `qualify` and for the ordered
`first` and `last` of a project's groups. Over 100,000 rows, statements with four
such calls ran 1.8 to 3.3 times as fast as before, and most with two calls 1.2 to
1.8 times. The rows are the same. A window that one call reads keeps its SQL, and
so does every statement for another database.

### `first_value` beside `last_value` over a named window is right on MySQL

Over a ROWS frame that starts at the current row, such as `rows between current
row and unbounded following`, MySQL 8.4.12 gives the last row of the frame as
its first one where `first_value` and `last_value` read one named window. A
query that wrote such a window as `let w = window(...)` and used it for both got
wrong rows without an error. `first_value` now has a window of its own there.

**Compatibility.** The SQL of these MySQL statements changes; emit it again. A
single file is newly refused with PIE-B1000 where the added windows take a SELECT
past the 127 that MySQL accepts, as 64 such named windows do that `first_value`
and `last_value` both read. Its SQL gave wrong rows before.

### MySQL projects count windows, not calls

A MySQL project that called window functions more than 127 times in one SELECT
was refused with PIE-B1005 `window_count_limit_exceeded`, also where all the
calls read one named window. The limit now counts the windows that the SQL
defines, as in a single file. The refusal names the statement as its subject, not
the query block, and its `suggestion` now says how to get below the limit.

The pages of `save_recoverable` and `recover` still write out the window of each
call. Both refuse a MySQL query with more than 127 such calls in one SELECT with
PIE-R1004 `refinement_resource_limit_exceeded` before they open the workspace.
They now refuse so each query whose page would be too large for its server, such
as a MySQL chain of some 30 queries that each filter the one before: its page
failed with a server error until now.

### Compiled queries that read a named frame twice

`compile_query` refused a PostgreSQL or MySQL query with PIE-R1004 where two calls
read a named window with a short frame, such as `window(order by id rows 3
preceding)`, or two named windows that take their frame from the same `let`,
although `emit-sql` wrote its SQL. It now compiles them.
