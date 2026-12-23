### A `Decimal` compares with a `def`'s number on DuckDB

On the DuckDB target, a `Decimal` field compares with a number written with
a dot in the body of a `def` or a `relationship`. Emission refused it before
with PIE-B1003, `filter_predicate_not_admitted` in a `where` or
`select_expression_not_admitted` in the condition of a selected value:

```pietto
def cheap(cost: Decimal) -> Bool:
    return cost < 0.50

table low:
    from orders
    where cheap(cost)
    select:
        id
```

The SQL holds the digits as written, `CAST('0.50' AS DECIMAL(2,2))`, as it
does for the same comparison written in the `where`. Such a number is still a
`Float`, and SQL that Pietto emitted before does not change.
