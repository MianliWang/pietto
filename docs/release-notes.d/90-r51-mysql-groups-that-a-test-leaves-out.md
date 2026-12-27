### A MySQL file does not fail for a group that a test leaves out

A relation of groups can hold a value that fails for some groups, such as `a / b` for a
zero `b`. In a MySQL single file, a test in the relation that reads the groups did not
protect it, since MySQL computes the groups whole before it tests one: the statement ended
with error 1690 where PostgreSQL returned the rows. This one did in `0.2.8`:

```pietto
shape Order:
    id: Int
    amount: Int
    quantity: Int
    order_key = unique(id)

source orders: Order = mysql.table("orders")

table rates:
    from orders
    group by amount, quantity
    select amount, quantity, most = max(quantity), rate = amount / quantity

query result:
    from rates
    where most != 0
    select amount, rate
```

The SQL of `rates` now tests its groups as `result` does, by `HAVING MAX(quantity) <> 0`.
The same holds

- for a test in the `on` of a JOIN, in an `any`, or in a `having` on the keys of later
  groups, and for one in a still later query, where the queries between pass the column on;
- for a `having` that computes or tests an aggregate that is no output, such as
  `having max(quantity) != 0`;
- for `having quantity != 0 and rate >= 5`, where the second test computes the value, and
  for `having sum(quantity) != 0 and rate >= 5`, also where the first test computes too,
  as `max(quantity) - min(quantity) != 0` does;
- for a relation with windows, by a test of its partition keys;
- for a test of the group keys that can fail itself, such as `100 / quantity > 5` over groups
  with `having quantity != 0`, which MySQL computes before the `having`;
- for a group that a `limit` in the same relation leaves out, whose value reads the keys,
  unless the relation has a window too.

MySQL could also fail by itself for a group that was out already. It adds the tests of the
reader to the `having` of the groups, and there a None does not end the tests:
`where most > 1 and 100 / priced > 10` over groups with `having orders > 0` ended with error
1690 for a group with None in `most` and 0 in `priced`, also in `0.2.8`. The relation of the
groups now has all these tests itself, in one `HAVING IF(..., TRUE, FALSE)` that is never None,
and so has one with a `having` and a `qualify` that tests the partition keys.

A Decimal `/` or `%` that a later `where` tests is now computed only for the rows that the
filter of its relation keeps, as the other divisions are, and as in a project.

**The SQL changes** only for a statement in which a relation that MySQL stores can fail and
its reader has such a test, or its own `limit` cuts such groups, where a relation of groups
with a `having` has a reader or a `qualify` with a test that can fail, and where a tested Decimal quotient
has a filter below. See [which tests count](../language.md#mysql-tests-of-a-reader).

**Check divisors before a window.** In a single file MySQL can now report
error 1690 where `0.2.8` returned rows. For example, a window partitions by
`amount / quantity`, its query also selects `amount % quantity`, and a
later query keeps quotients above 1. MySQL can evaluate the copied test
before a JOIN or `any` excludes rows with zero quantity. If those rows
should be absent, write `where quantity != 0` in the query that computes
the window, before its `select`. See [filtered values](../language.md#filtered-values).
