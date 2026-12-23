### Refuse an aggregate inside a composition that a JOIN may repeat

A single file checked the fan-out rule only for a SELECT item that is an
aggregate itself. An aggregate that a scalar composition wraps, such as
`coalesce(sum(x), 0)`, `sum(x) % 3` or `sum(x) * 100 / count()`, escaped it,
and the SQL summed every row the JOIN repeated. Over two `ord` rows with
`cid` 10 and 20, where two `cust` rows match the first, this query returned
40 on PostgreSQL 18.6 and MySQL 8.4.12, where each `ord` row read once
gives 30:

```pietto
query q:
    from ord
    left join cust on ord.id == cust.rid
    select:
        a0 = coalesce(sum(ord.cid), 0)
```

Each aggregate inside a composition now passes or fails the rule as it would
alone, and a failure is PIE-S2381 at that aggregate with the message of the
plain aggregate, such as `sum(ord.cid)` alone. `count()`, `min`, `max` and
`count_distinct` stay exempt there. This is a correctness repair: a program
that `emit-sql` wrote before may now fail `check`, also where the rule's
proof falls short and the result was right, as for the plain aggregate. In a
generated corpus of 40,952 single-file relations, 20 right programs are newly
refused. Projects refuse them too, with PIE-S2333, and in a single file their
plain aggregates were already refused.

A program that `check` already refused may now also report PIE-S2381 at such
an aggregate, beside the other errors of its relation, as the plain aggregate
does: for example beside the PIE-S2312 of a mixed projection, as a project
reports it there, or the PIE-S2310 of a composition that reads a field
outside the GROUP BY.

The rule no longer checks `first` and `last`, which a single file refuses
over any JOIN rows: alone or inside a composition, such a call is PIE-S2334
`first over JOIN rows is not available yet` or, with an error inside it,
that error alone (`first("x", order by k)` was PIE-S2315 and PIE-S2381).
Before, a plain `first` or `last` over JOIN rows that may repeat its rows
reported PIE-S2381, whose remedy of matching a key in `on` could not admit
it. The hint of that PIE-S2334 now names a route that works in files and
projects: number the rows with `rn = row_number() window(partition by ...
order by ...)`, in an order that ends in fields that are unique in each
group, and keep those with `rn == 1` in another query. It named a
second query that groups the joined rows, which PIE-S2104 then refused, since
no `unique(...)` key proves the order over a query.

Projects already refused an aggregate inside a composition that a JOIN may
repeat, with PIE-S2333. They now give no fan-out remedy for a `first` or
`last` that is itself a select item either: PIE-S2334 stands without the
PIE-S2333 beside it, and a mixed projection reports PIE-S2312 without a
PIE-S2381 at such a call.
