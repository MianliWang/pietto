### Keep rows from a `let` with a `where` that calculates on DuckDB

```pietto
query totals:
    from lines
    let total = price * quantity
    where quantity + 1 < 50
    select:
        id
        total
```

In 0.2.8, DuckDB computed `total` before a `where` that calculates, such as
`quantity + 1 < 50`. A row that the `where` removes failed the statement with PIE-R3003
when its `total` was no 64-bit `Int`, and so did a row that fails a `Float` quotient or an
`add_months`. `emit-sql --project` now writes the condition into the stage of the first
`let` that can fail and that the condition does not read. This changes the SQL text of
such a query on DuckDB, and no result of one that did not fail.

With several `let` bindings, later stages apply only the conditions that
remain. For example, once the first stage tests `where same_value(quantity, 1)`,
the next stage can run even if the first dropped `quantity` from its output.
