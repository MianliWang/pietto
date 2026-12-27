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

**A division before a window.** In a single file MySQL could test a window
partition such as `amount / quantity` before a JOIN or `any` in its input had
removed zero quantities. Where the input can be stored unchanged, the SQL
now keeps those rows out before the test. A leading `qualify` test of a
column common to all window partitions can also protect a division in
a partition key, even with MySQL's condition pushdown off.
A test of an integer partition
column through a minimum, maximum or correlated `any` can also keep a
division from failing on a discarded row. The check for expressions that
could fail early includes conditional branches and values passed through
other queries. A zero divisor that reaches the division still gives error
1690. See [which tests count](../language.md#mysql-tests-of-a-reader).

In projects a reader can now exclude a whole partition or group before
computing a value such as `amount / quantity`. Two names for the same
column count. With two windows, the test must exclude entire partitions
of both. A copied test of a key can keep a possible zero or overflow for
the original test to decide. A single file can also test a plain
`having` key before evaluating a second key. The reader stays in place.
The project document describes these copies with the additional
[`partition_guard` roles](../spec/project-cli-json-v2.md).

For a MySQL project, `-4611686018427387904 * 2` on a column can now give
the least signed integer. MySQL 8.4.13 raised 1690 for that valid product.
When the operands can reach this boundary, the SQL computes the exact
product and uses `DIV 1` to check its range. The `binary` range has the
new roles `int_product_open` and `int_product_close`. A result outside
the signed range still fails. There are no new refusals.
