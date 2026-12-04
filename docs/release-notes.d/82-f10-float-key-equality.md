### A `Float` `==` an `Int` or `Decimal` key no longer matches the key

This is a correctness repair: as the
[compatibility policy](../spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs)
asks, the release notes list it at the top (PL.134 (1)).

An `on` equality now matches a unique key only where its comparison keeps
the key side's distinctions: its two fields have the same type, one is an
`Int` and the other a `Decimal`, which PostgreSQL and MySQL compare
exactly, or one is a `Date` and the other a `Timestamp`, where a date
compares as its midnight. They compare a `Float` with an `Int` or a
`Decimal` in binary64, where from 2**53 on one `Float` equals two keys:
`9007199254740992.0` equals both `9007199254740992` and
`9007199254740993`. `0.2.2` read such an equality as a match of the key, so
a single file checked and emitted an aggregate over the `Float` side that
could read a row twice. With customers 2**53 and 2**53 + 1 in region `r`
and one order of `customer_ref` 2**53 and `amount` 10, the SQL that `0.2.2`
emits for `total_by_region` below returns `r | 2 | 20` on PostgreSQL 18.6,
where the answer is `r | 1 | 10`; the SQL it emits for the same program
over `mysql.table` sources returns the same on MySQL 8.4.12 over a
`customers` table with no index on `id`, and `r 1 10` where MySQL looks
`id` up in a PRIMARY KEY. An `Any` field may hold such a `Float`, so it
matches no key either, also against another `Any` field. Now each aggregate
is PIE-S2381, the refusal of an aggregate whose JOIN matches no key, and
`emit-sql` writes no SQL:

```pietto
shape Customer:
    id: Int
    region: Text
    customer_key = unique(id)

shape Order:
    id: Int
    customer_ref: Float
    amount: Int
    order_key = unique(id)

source customers: Customer = postgres.table("customers")

source orders: Order = postgres.table("orders")

query total_by_region:
    from orders
    inner join customers on orders.customer_ref == customers.id
    group by customers.region
    select:
        region = customers.region
        n = count(orders.id)
        total = sum(orders.amount)
```

- Breaking: a program whose aggregate was proved only by an `on` equality
  of a `Float` and an `Int` or `Decimal` key, either way round, or with an
  `Any` field on either side, also in the body of a relationship
  that the `on` or WHERE calls, and also where a LEFT JOIN's `on` matches
  the key of an earlier input, is refused. In a single file it is
  PIE-S2381 at `check` and `emit-sql`; it checked before and emitted SQL
  for PostgreSQL and MySQL, while the `emit-sql` of a `sqlite.table` file
  was PIE-B1000, as SQLite single-file SQL has no JOIN. In a project it is
  PIE-S2333 at `check --project`, which checked before;
  `explain --project`, whose relation column document was `ok` with exit
  0, fails with exit 1; and the `emit-sql --project` document, BLOCKED
  with exit 1 before and after, carries the PIE-S2333 diagnostic and no
  blocker in place of its blockers (PIE-B1003
  `comparison_type_pair_not_admitted` on PostgreSQL and MySQL). In a
  project this covers each key that a JOIN matches, a source's, a grouped
  or filtered query's, the key of a query that keeps at most one row, such
  as one ending in `limit 1`, and an earlier input's key that a LEFT JOIN's
  `on` matches.
- Unchanged: an equality of two fields of one type but `Any` (an alias as
  the type it names), of an `Int` and a `Decimal`, or of a
  `Date` and a `Timestamp` matches the key as before, and the SQL of every
  program that still checks is the same. No project SQL changes: project
  emission of a comparison of two types was BLOCKED before, and for a
  program that still checks it stays PIE-B1003
  `comparison_type_pair_not_admitted`. No example, golden fixture,
  documentation example or test program outside this repair's own
  regression rows changes outcome.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2381 | single-file `check` or `emit-sql` of an aggregate over a JOIN whose `on` matches a unique key only by a `Float` `==` an `Int` or `Decimal` key, or one with an `Any` field on either side, as `total_by_region` above | none: the query checks and emits for PostgreSQL and MySQL | ``An aggregate may read rows repeated by JOIN customers; match a unique key of customers in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first; two-level route: ...`` |
| PIE-S2333 | `check --project` of the same aggregate, of one over a JOIN onto a query that keeps at most one row matched only so, or of one over a LEFT JOIN whose `on` matches an earlier input's key only so | none: the query checks | ``Project relation semantic completion is unavailable: total_by_region (an aggregate may read rows repeated by JOIN customers; match a unique key of customers in `on`, ...)`` |
| PIE-S2333 | `explain --project` of such a project | none: `ok`, exit 0 | the same diagnostic, `ok` false, exit 1 |
| PIE-S2333 | `emit-sql --project` of such a query | BLOCKED with PIE-B1003 blockers and no diagnostic, exit 1 | BLOCKED with the same diagnostic and no blocker, exit 1 |

No PIE code or detail is added.
