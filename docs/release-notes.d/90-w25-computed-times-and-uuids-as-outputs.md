### Return computed times and UUIDs

`execute()`, `save()` and `relay_live()` return a `Timestamp` or a `UUID` that the query
computes from others, on PostgreSQL and MySQL:

```pietto
query payments(since: Timestamp):
    from orders
    select:
        id
        at = coalesce(paid_at, created_at)
        due = paid_at if paid else created_at + days(30)
        latest = max(created_at, since)
```

- They refused each of these with PIE-R1004 `parameter_output_not_admitted`, or
  `field_meaning_missing` in a collected `let`, although `emit-sql` wrote the SQL. The same
  holds for `nullif`, for `first` and `last` on PostgreSQL, for a `union all` of `Timestamp`
  columns, and for a `Timestamp` or `UUID` header parameter that a query selects.
- The word stays for a `Timestamp` whose times are all constants of the file: a constant
  that the query selects, and one that a field moves or chooses, such as `start + days(id)`
  or `start if paid else other`. A constant beside a time of a field, `now()` or a
  parameter, as in `coalesce(paid_at, start)`, is no longer refused.
- No SQL changes.
