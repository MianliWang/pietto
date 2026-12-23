### Compute with aggregates in one MySQL project query

A MySQL project now emits constants, functions of the group's key and
arithmetic around aggregates in one query, as PostgreSQL does:

```pietto
query spread_by_status:
    from orders
    group by status
    select:
        status
        level = 1
        spread = max(qty) - min(qty)
        missing = count() - count(qty)
        largest = coalesce(max(qty), 0)
```

Before, each such value was `PIE-B1003`
`aggregate_composition_not_admitted_on_target`, which no command reports any
more. A value over aggregates gives what the same value gave in a second query
over the aggregates' output. Each function keeps what its page says about the
target, such as the letters that `lower` maps, a regular expression or a date
past the year 9999.

The aggregates keep their own rules: `coalesce(sum(qty), 0)` of an `Int`
column is still refused, with `PIE-B1004`
`sum_range_proof_missing`. Where such a rule alone refuses a
statement, `emit-sql` now reports that rule's detail.

`save_recoverable` and `recover` refuse these queries on MySQL with
`PIE-R1004` `recovery_form_not_admitted` before they reach the workspace or the
connection.

`compile_query` for MySQL now also accepts `Decimal` arithmetic, such as
`price + price`, in a query over the `Decimal` group key of another query, which
`emit-sql` already emitted.
