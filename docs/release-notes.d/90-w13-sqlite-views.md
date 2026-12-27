### Read the views of a SQLite file

`sqlite_file` runs a query over a view as over a table. Before, it refused every view with
PIE-R2007 `source_object_mismatch`:

```sql
CREATE VIEW big_orders AS
SELECT o.id, c.name, sum(l.cents * l.qty) AS total
FROM orders o JOIN customers c ON c.id = o.customer_id JOIN lines l ON l.order_id = o.id
GROUP BY o.id, c.name;
```

```pietto
shape BigOrder:
    id: Int
    name: Text
    total: Int | None

source big_orders: BigOrder = sqlite.table("big_orders")
```

- A view can hold whatever SQLite takes: JOINs, groups, windows, `WITH`, `UNION`, `LIMIT`, and other
  views. The SQL of a query does not change.
- An attempt reads the view once, into memory. Its checks and the statement then see the same rows, also
  where SQLite chooses other rows of a `LIMIT` for each reader, and a query can read the view as often as
  it likes. Two source views over one view share its choice too. The stored rows can take 128 MiB.
  The limit on one value decreases as the number of calculations in a view grows.
- Each function that the view calls must be SQLite's own and give a value that follows from the rows.
  For `random()`, `date('now')`, `unixepoch('subsec')` or a function of your program the attempt ends with PIE-R2007
  `view_call_not_admitted`, and the new `failure.function` names it. `sqlite_schema` and table functions such as
  `json_each` are `view_expression_not_admitted`.
- A field of any type can read a column that the view computes, for which SQLite states no type, and
  its values are checked as those of a table. For `NUM`, as when both arms of a `UNION` cast to
  `REAL`, use a numeric, Boolean, date or time field.
- An error in a calculation of the view, such as an overflow, names the view in `failure.relation`.
- `pietto contract draft` and `contract check` take a view. Add fields for computed columns
  to a new shape yourself.

[SQLite views](../execution.md#sqlite-views) has the rules.
