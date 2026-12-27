### SQLite: `select distinct` with an `order by` keeps the row with `None`

**Emit such SQL again.** On SQLite the SQL of Pietto `0.2.8` and of earlier releases could lose rows,
without an error, for a program like this one:

```pietto
shape Order:
    id: Int
    shop: Int | None

source orders: Order = sqlite.table("orders")

query shops:
    from orders
    select distinct shop
    order by shop
```

It lost the row with `None`, and with `order by shop desc nulls first` it gave that row alone. Of two
or more fields it could lose every row with a `None` in one of them, and a `limit`, a count or a JOIN over
such a query then worked with too few rows. Projects and single files wrote this SQL, and `execute()`
on `sqlite_file` ran it.

It took all of these:

- a `select distinct` with an `order by`, or, in a project, one without it that reads a table or query with an
  `order by` and no `limit`;
- a key that can be `None`, last in ascending order, as Pietto has it by default, or first in descending
  order;
- an index of the table that begins with this key, or has it behind fields that the `where` or a
  JOIN fixes;
- figures of `ANALYZE` or `PRAGMA optimize` in the file, by which each value has 12 rows or more.

A `group by`, a `count_distinct`, a window and an order that puts `None` where SQLite's own does were
right. The fault is SQLite's: 3.46.1, 3.53.1 and 3.53.2 have it. They jump from one value of the index to
the next, and end the read where the values end and the NULLs begin.

**The text of these statements changes.** A `+`, which changes no value, now stands before the key, and
SQLite sorts the values that it finds:

```sql
SELECT DISTINCT `s0`.`shop` AS `shop` FROM `main`.`orders` AS `s0` ORDER BY +`s0`.`shop` ASC NULLS LAST
```

With a `limit` of up to 1,000 rows, or of a parameter, it stands before the output, so that SQLite still
takes the first rows from the index and stops.
