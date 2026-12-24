### Keep each group of a MySQL query where an index serves it

On MySQL 8.4.12 and 8.4.13.1, at default settings, a query with `group by`,
`select distinct` or `count_distinct` could lose groups without an error, or give a
`min` or `max` that is too small or too large, when the table has an index that
begins with the group's columns:

```pietto
query best_low_bid:
    from bids
    where coalesce(price <= 5, False)
    group by:
        item
    select:
        item
        best = max(price)
```

With an index on `(item, price)`, this left out each item that also has a price
over 5. With one on `(item, kind)`, `select distinct item` left out items under
`where kind in (1, 2) and (kind == 1 or item == 7)`. MySQL reads one key of each
group there, or one for each value of the list, and tests the conditions on the last
one alone. `save_recoverable` and `recover` write SQL of their own for each page of a
result, which had the fault too.

A `min` or `max` with `group by`, a `select distinct` and a `count_distinct` are
affected where the query, or a relation below it that MySQL merges into it, has a
condition other than these:

- a comparison of one column with constants, by itself or beside others under `and`;
- an `or` of such comparisons of the same column, with constants that its type holds
  exactly and without `is None` or `same_value`;
- a list or such an `or` as the one condition of its column: `kind in (1, 2)`, but
  not beside `kind != 2`, and for a `min` or `max` not beside a condition on the
  column that it reads, such as `price >= 39`, unless `kind` is in the `group by`.

So `coalesce(price <= 5, False)`, `price <= 5 or item == 7`, `price == cost`,
`kind % 2 == 1` and a `Bool` column that a relation computes from a comparison count,
whichever column they read. A long chain such as `x != 1 and x != 2` and so on
counts too: 500 of them lost groups with one such index, and 64 with 60 indexes. A
long `in` or `not in` list did not. So does a list with a text that is longer than the
column. A single file does not know the column, so there each `or` or list counts that
has a text of more than one character, or a number such as `25.1`, which a `FLOAT`
column rounds. A query with another
aggregate, such as `count()` or `sum`, a `min` or `max` without `group by`, and a
query over a join were right.

MySQL SQL of both modes, and that of those pages, now writes `COALESCE(x)` for the
argument of such a `min`, `max` or `count_distinct`. That is `x`, but MySQL finds no
key of an index for it and reads the rows. Such a `select distinct` is now a GROUP BY
of its columns that counts the rows of each group.

**Emit again** the MySQL SQL of such queries, and **save again** each result that
`save_recoverable` or `recover` saved from MySQL for one: it can lack groups. All
other SQL has the same bytes and keeps its fast read of the index, and so has the SQL
of the other targets, which were right.

| Surface | Before | Now |
| --- | --- | --- |
| `pietto emit-sql FILE --dialect mysql`, the query above | `MAX(price)` | `MAX(COALESCE(price))` |
| The same, over an `INT`, `SMALLINT` or `TINYINT` column | the result has that type | `BIGINT` |
| The same, over a `FLOAT` column | `FLOAT` | `DOUBLE` |
| `emit-sql --project`, MySQL | `MAX(price)` | `MAX(COALESCE(price))`, of the same type as before |
| Both modes, `count_distinct(item)` with such a condition | `COUNT(DISTINCT item)` | `COUNT(DISTINCT COALESCE(item))` |
| Both modes, `select distinct item` with such a condition | `SELECT DISTINCT item ...` | `SELECT item ... GROUP BY item HAVING COUNT(*) > 0`, of the same type |
| Project JSON, the `ranges` of such an argument | none of these roles | the `syntax` roles `aggregate_argument_coalesce_open` and `aggregate_argument_coalesce_close` |
| Project JSON, the `ranges` of such a DISTINCT | the role `distinct` | the roles of a DISTINCT with a `Float`, from `distinct_group_by` on, and the `syntax` role `distinct_having` |

The rows cost a scan. With 1,000,000 rows in 10 groups such a query now takes 0.2 to
0.3 s in place of less than 1 ms; with 100,000 groups it takes about as long as
before. The page below shows how to write it so that it keeps the fast read: group
by the column with the list too, then take the `max` of the parts.

A session that sets `range_optimizer_max_mem_size` lower than its default of 8 MiB
can still lose groups. Details:
[MySQL's groups over an index](../language.md#mysqls-groups-over-an-index).
