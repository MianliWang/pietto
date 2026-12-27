### A test of the earlier rows runs before the asof JOIN

An asof JOIN finds its latest rows with a window over the earlier relation, or on DuckDB with an
ASOF JOIN over a bound. A `where` test that reads only that relation removed its rows after
the window, except in a single file for PostgreSQL or MySQL. It now runs before the window on every
target, in projects and in single files.
So does such a test of a later query, which no target moved before:

```pietto
table priced:
    from purchases
    asof left join rates on rates.currency == purchases.currency and rates.rate_time <= purchases.event_time
    select event_id, event_time, user_id, usd_cents = amount_cents * usd_per_unit

query of_two_users:
    from priced
    where user_id in (17, 40)
    select event_id, usd_cents
```

Between the two there can be tables and queries that join, test and select, and further asof
JOINs, of which each takes a query of its own; nothing else in the statement may read them. Seconds
for 1,000,000 events beside 19,000 rates, of which such a query keeps 4,200:

| | PostgreSQL 18.7 | MySQL 8.4.13 | SQLite | DuckDB |
| --- | --- | --- | --- | --- |
| Before, one asof JOIN | 2.1 | 4.2 | 1.4 | 0.031 |
| Now | 0.08 | 0.6 | 0.3 | 0.031 |
| Before, a chain of two | 4.4 | 10.9 | 7.5 | 0.34 |
| Now | 0.09 | 0.9 | 0.4 | 0.04 |

Only a test that cannot fail moves, since it can run for a row that the JOIN would have
dropped: comparisons, ranges, `in` lists, tests for `None`, some functions of texts, and their
`and`, `or` and `not`, over values that cannot fail either. A test with arithmetic or a conversion
stays behind the JOIN, and with it all others of the statement, since the server could then run that
one first. So does one behind a `limit`, a `distinct`, a `group by` or a window, and where no test
is an `==` or an `in`, a range on DuckDB and one of a column that the JOIN does not compare on
SQLite. DuckDB, which reads a source fast enough, moves no test of the rows of one, and
none with an `any(...)`.
A test that most rows pass costs time there: on SQLite an `==` that all of them pass took up to 2.3
times as long as before, on MySQL a range 1.4 times.
In a project for PostgreSQL or MySQL none moves where the bound values of the statement would then stand
in another order.
[Backward asof JOIN](../language.md#backward-asof-join) has the whole rule. In a single
file for MySQL an `any(...)` over a source now moves too: 5.8 seconds became 0.14.

### An `or` over a JOIN finds its rows by the tests that its branches share

MySQL and SQLite, and DuckDB in an `on`, found no row by the key of a JOIN that stands only inside
the branches of an `or`:

```pietto
query discounted:
    from lines
    inner join parts on (parts.id == lines.part_id and parts.brand == "A" and lines.quantity < 11) or (parts.id == lines.part_id and parts.brand == "B" and lines.quantity < 20)
    select total = sum(lines.price)
```

The SQL now has the test that all branches hold word for word, here `parts.id == lines.part_id`,
beside the `or` as well: on MySQL and SQLite in a `where` and an `on`, on DuckDB in an `on`.
Without an index such a query took 4.4 seconds on MySQL and takes 0.4. SQLite also gets the tests that
the branches make of each input alone: 2.2 seconds became 0.013 over 1,200,000 lines.
PostgreSQL finds these by itself, and its SQL does not change.
[An `or` over a JOIN](../language.md#an-or-over-a-join) has the rule.

No result changes. The SQL of these queries does: emit it again. In the
[document of a project](../spec/project-cli-json-v2.md) the tests of a PostgreSQL or MySQL statement
stand in a CTE `"f0"`, `"f1"` and so on, whose `subject` is an `expression`.
