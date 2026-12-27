### Project groups behind an `any(...)` test take every aggregate

A `having` that computes, and a window inside a larger value, need a query of their own
([windows over computed values](../language.md#windows-over-computed-values)). In a project they
now also stand behind an `any(...)` or `not any(...)` in `where` with each aggregate that the
groups take without the test, as in a single file:

```pietto
query q:
    from orders
    where any(p.order_id == orders.id for p in payments)
    group by customer
    select:
        customer
        large = sum(1 for o in group if o.amount > 100)
        most = max(amount)
    having most in (100, 200)
```

That holds for `sum`, `any` and `all` of a generator over `group`, for `first` and `last`,
whose order is proved by the unique keys of the source, for `min` and `max` of a computed
value and for `string_agg` of a constant, also without `group by`, where all rows are one
group, and over a table that collects a relation which the groups do not read. The other tests
of the `where` keep their warnings, such as PIE-S2107 of `n not in (1, None)`. Pietto 0.2.8
refused this `having` with every aggregate (`Unsupported having expression form`).
