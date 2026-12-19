### Refuse a computed order key beside an `any(...)` output

A PostgreSQL or MySQL project query that selected `any(...)` and ordered
by a computed key ended `emit-sql`, `compile_sql` and `compile_query` with
an internal error. The query passed `check`.

```pietto
query report:
    from payments
    select id, amount, flagged = any(r.id == payments.id for r in refunds)
    order by -amount, id
```

These entries now return `PIE-B1003` with the detail
`order_expression_requires_established_port`, as for other computed keys
that have no matching output. A key bound with `let`, such as
`let newest = -amount` followed by `order by newest, id`, emits as before.
Ordering by a plain field is unchanged.
