### Lists of joined rows and computed values

A `collect` reads the rows of any query. Before, a list over a JOIN, a `union all`, typed
VALUES or a table function was PIE-S2803, "the columns of items are not known before
completion".

```pietto
query named_lines:
    from lines
    inner join products on products.id == lines.product_id
    select:
        id = lines.id
        order_id = lines.order_id
        name = products.name
        amount = lines.price * lines.qty

query orders_with_lines:
    let items:
        capture orders
        from named_lines
        where named_lines.order_id == orders.id
        select id, name, amount
        order by id
    from orders
    select id, items = collect items
    order by id
```

An order with two lines gives `(1, [{"id": 10, "name": "Pen", "amount": 3.00}, {"id": 11,
"name": "Ink", "amount": 7.50}])`. PostgreSQL and DuckDB projects write lists, as before.

- **The same for other reads of a relation.** `scalar r.c` and a field that a `capture` line
  reads take a column of such a relation too, also one that it computes, on every target that
  admits the read. Before, they were PIE-S2348 and PIE-S2369.
- `check` tests `value in r` over such a relation: a value of another type and a relation of two
  columns are PIE-S2105. Before, only `emit-sql` refused them, with PIE-B1003.
- A list ends in the first rows by a computed `Float` on DuckDB: `amount = weight * 2.0` beside
  `limit 3` in the `let` failed there with `PIE-R3003`.
- PIE-S2370, for a `let` with `capture` lines that holds a JOIN, a GROUP BY or a window itself,
  says to write them as a query of its own.
- A read of a relation that has an error reports nothing of its own. Before, PIE-S2348,
  PIE-S2369 or PIE-S2803 could stand beside that error.
