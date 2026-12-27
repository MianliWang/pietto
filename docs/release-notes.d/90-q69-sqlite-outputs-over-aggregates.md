### SQLite projects compute an output over its aggregates

A grouped query of a SQLite project can now select a value computed over its
aggregates, its `group by` keys and literals, order the groups by it and test
it in `having`:

```pietto
shape Order:
    id: Int
    region: Text
    amount: Int
    price: Float

source orders: Order = sqlite.table("orders")

query regions:
    from orders
    group by region
    select:
        region
        mean = sum(price) / count(price)
        spread = max(amount) - min(amount)
        paid = coalesce(sum(price), 0.0)
        label = concat(region, "!")
    having mean > 1.0
    order by mean desc, region
    limit 10
```

Before, SQLite took a key, a whole aggregate or a literal there, and the way
was a second query over the rows that the first one returned. A SQLite single
file takes such outputs too. The arithmetic and the calls are those that a row
can use on SQLite, with the same checks: a `Float` overflow, underflow or
division by zero fails the query, also inside an aggregate's argument.

An `Int` beside a `Float` is converted to binary64 in such an output, so
`sum(price) / count(price)` and `sum(price) / 2` need no `Float(...)`.

`Int` arithmetic is checked, as in a row, where the ranges of its operands do
not prove it: `sum(amount) / count()` fails for a zero divisor.

A SQLite project still refuses there:

| Expression | Refusal | Write |
| --- | --- | --- |
| `coalesce(count_distinct(id, region), 0)`, of several fields | PIE-B1003 `aggregate_not_admitted` | `count_distinct(id, region)` as the only output of a query without `group by` |
| `round(avg(price))`, `matches(...)` and each other call that a row of a SQLite project cannot use | PIE-B1003 `expression_not_admitted` | the value without the call |

`round(avg(price), 2)` of a `Float` fails `check` on every target with
PIE-S2104, as `round` of a `Float` takes no digits.

The suggestions of `aggregate_not_admitted`, `select_expression_not_admitted`
and `order_key_not_admitted` name the new forms.

A SQLite project's query with `qualify` can now `order by` a selected `Date`
or `Timestamp` field. Version 0.2.8 refused it as a defect of the compiler,
PIE-B1008 `internal_plan_ast_correspondence`.
