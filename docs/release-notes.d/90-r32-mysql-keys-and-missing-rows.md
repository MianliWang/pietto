### Keep MySQL from sorting by the wrong column, from keeping rows without a partner and from a `min` or `max` of another row

**Emit such SQL again.** Three kinds of MySQL statements could return wrong rows, without an
error and at MySQL's default settings, and two failed for a row that a filter removes.
Earlier releases write them.

**A key that MySQL took for an output.** MySQL looks a column of `ORDER BY`, `GROUP BY` or a
window up among the outputs of the SELECT first, also a column with the name of its table.
It finds an output that comes from a table which the statement, or a view, calls by the
same alias. Such a statement sorted or grouped by the output:

- a project whose output has a name like `c3`, in any case, with an `order by` of another
  column; with a `limit` it returned other rows;
- a project with an `order by` or with two `group by` keys over a view whose own SQL calls a
  table `t0`, `t1` or the like, where a key and an output share such a name;
- a single file that reads a view whose own SQL calls a table by the view's name, as in
  `CREATE VIEW orders AS SELECT ... FROM old.orders`, with `select id, amount = net` and
  `order by orders.amount`.

That SELECT now reads its relation under an alias of its own, with a number and a digest of the
names below it:

```sql
... ORDER BY `t1`.`c3` DESC LIMIT 3
... ORDER BY `__pietto_input1_073c9b67`.`c3` DESC LIMIT 3
```

The digest tells the alias from the one in a view that is made of SQL which Pietto wrote for
another query. Earlier releases have the alias `__pietto_input` in some single files, with no
digest: emit both statements again. Pietto cannot tell a view from a table, so the SQL over a
table changes too where such names meet. [The page](../language.md#names-that-a-mysql-project-keeps-apart) has the rule.

**A value that MySQL took for one that is never NULL.** In a single file, a relation that a
LEFT or RIGHT JOIN reads could keep a row without a partner in `not (r.v > "2021-01-01")`,
`r.v <= ...` or an `any` of them, or lose it in `r.v is None`, where the columns are
`NOT NULL` in MySQL and `v` is

- a `Date` or `Timestamp` that a conditional, `coalesce`, or a `min` or `max` of two values
  chooses, such as `(shipped if state > 1 else ordered)`;
- `x is None` or `not (x is not None)`, or a value made of such tests alone, such as
  `(1 if x is None else 2)`.

The SQL of such an output is now `CASE WHEN TRUE THEN ... ELSE NULL END` or `(x <=> NULL)`,
which has the same value. Without its row MySQL also finds a comparison such as `state <> 9` or
`day <= '2030-01-01'` true, and with it `paid AND sent`, so
`(cutoff if paid and sent else shipped)` with a constant `cutoff` had the constant there. Such a
value stands in `CASE WHEN id = id THEN ... ELSE NULL END`, with a column among the outputs that
is never None, or its relation ends in `LIMIT 18446744073709551615` if it has no such column. So
does a `coalesce` with a constant `Date` or `Timestamp`, whose relation always ended in that
LIMIT, for which MySQL stores all its rows. The other statements took as long as before. A
project's SQL was right.

**A row that an earlier test of the same condition removes.** MySQL failed such a statement
for a row that no result has (error 1690, `int_division_by_zero` and the like):

```pietto
query q:
    from orders
    inner join customers on customers.id == orders.customer_id
    where orders.customer_id != 0 and orders.amount / orders.quantity > 5
    select id = orders.id
```

The JOIN makes the two columns equal, so MySQL tests `customers.id <> 0` in place of the first
test, and then reads `orders` by the quotient alone. The same happened where the value itself
reads the compared column, as `100 / orders.customer_id` behind a test of another column.
Where the statement compares a column that the test or the value reads with one of another
table, by a JOIN, an `in`, a `==` or a `not (a != b)`, also in a relation that reads this one or
through another column of the same table, the value now has
the `CASE WHEN <the test> THEN <the value> END` that a filter of an earlier relation gives it
([which filters are enough](../language.md#filtered-values)).

MySQL also made the later test first over a relation of groups or windows, and dropped the
earlier one for a constant behind both. Both statements failed in `0.2.8` too, in a project
and in a single file:

```pietto
query ranked:
    from orders
    select id, amount, quantity, same = count() window(partition by quantity)

query q:
    from ranked
    where amount > 3 and 100 / quantity > 5
    select id, same

query r:
    from orders
    let rate = amount / quantity
    where rate != 0 and 100 / rate > 5 and rate == 1
    select id
```

MySQL pushes a test of the key `quantity` below the window and leaves `amount > 3` above it; in `r`
it puts the 1 into `rate != 0`, finds it true and drops it, as it does for `same_value(rate, 1)`
and for `rate == quantity` beside `quantity == 1`. The value has the `CASE` for the
tests in front of it there, also in a `qualify`
([the page](../language.md#mysql-tests-out-of-order)). MySQL makes the test of `100 / quantity`
in `q` after the window now, as it does with `amount > 3`: put a test that protects nothing
behind the quotient to have the rows removed earlier. Any other condition keeps its SQL.

**A column behind a unary plus.** MySQL reads `+amount` as `amount`, so the wrong order and the
failed row above also came with `order by +orders.amount` or `customers.id == +orders.customer_id`,
which Pietto took for computed values. Such statements have the same repairs now.

**A window whose key is written otherwise than the output.** A single file failed the same way
for a row that a filter below a window or below groups removes, where the reader tests the key:

```pietto
query sold:
    from orders
    inner join regions on regions.id == orders.region
    where orders.region == orders.bill_region and orders.region < 50
    select id = orders.id, amount = orders.amount, quantity = orders.quantity

query ranked:
    from sold
    select:
        id
        rate = amount / quantity
        same = count() window(partition by amount / quantity)

query q:
    from ranked
    where rate > 1
    select id, same
```

MySQL knows that `rate` is the key, tests it on the orders themselves and computed it for an order
of region 99 with the quantity 0. Pietto knew it only where the output and the key were one column
or one `let`, and not where the quotient stands there again, the key or the output is `+rate`,
a relation below gives one column two names, or a test in the value is written in other words,
such as `not (amount <= 1)` for `amount > 1` or `region in (1)` for `region == 1`. `rate` now has
the `CASE` of that filter in each of these. A project's SQL was right.

Where another value of the relation with the window or the groups can fail, the relation
[takes a copy](../language.md#mysql-tests-of-a-reader) of the tests of such a key too, as it does
for a key that is the output itself: with `rest = amount % quantity` beside `rate` above, it has
the test `rate > 1` in its `WHERE`. The copies keep the order of the reader, so in
`where region < 50 and rate > 1` the first test protects the second one, and a test that computes
a failing key now comes after all that cannot fail: `where rate > 1 and region < 50` over groups
by `rate` and `region` ended with error 1690 in `0.2.8` for a region above 50 with a zero quantity.

The `partition by` of a single file has the value with that `CASE` too, as its `GROUP BY` has.
MySQL knows a key by its SQL: beside a plain key it did not see that the output `due` below is
the key, and tested the reader's condition after the window, over all its rows:

```pietto
query weekly:
    from orders
    let due = add_months(day, months)
    where shipped != 0
    select:
        id
        due
        total = sum(amount) window(partition by customer, due)

query late:
    from weekly
    where due >= "2024-10-07"
    select id, due, total
```

Over 1,000,000 orders such statements took 8.8 to 9.8 s in `0.2.8` and take 1.3 to 1.8 s now; with
the `Int` quotient `id / months` as the key it was 5.5 to 5.9 s and is 0.8 to 0.9 s. A `Decimal`
quotient under the `CASE` has no second `CAST` around it any more, and the key of another computed
`Decimal`, such as `amount % quantity` or `amount / quantity + 1`, has the `CAST` of its output, so
that MySQL finds them among the keys as well. MySQL finds no `Float` and no `Text` there, whose
keys have a text of their own.

**An `lpad` of a computed text in a MySQL project** repeats the text in place, as a single file
does. It computed the text in a subquery, `(SELECT ... FROM (SELECT LOWER(name) AS text) AS pad)`;
MySQL stores a relation with a subquery in an output, and then computed the other outputs, a
quotient among them, for the rows that a filter of a later relation removes. An `lpad` of
another `lpad`, of a read of another relation or a parameter, or of a text or width with more
than eight parts keeps the subquery.

**A `min` or `max` of a row that fails the condition.** Without `group by`, MySQL looks a
`min` or `max` up in an index and tests no condition on the row that it finds. It looks a
constant up as the column holds it. With an index on `n`, an `Int` field, a project's
`max(n)` with `where n <= scalar r.v` was 5 where `r.v` was 4.5, as with a parameter of type
`Decimal(10, 2)` that held 4.5, and a single file's with `where 0 <= n <= 4.5` was `None`. A
single file was wrong too

- with a fraction of a second beside a `DATETIME` column, so that `min(starts)` with
  `where starts > now()` could miss the next start or give one that is past;
- with a number such as 4.1 beside a `FLOAT` column: `max(f)` with `where f < 4.1` left out
  the rows that hold 4.1;
- with a text that ends with a space beside a `CHAR` column;
- where such a constant comes through a column: one that a joined relation computes, as `at`
  of a `table clock` with `select at = now()`, or one that a condition makes equal to a
  constant, as in `where q == 1 and n <= q + 3.5`.

Such a `min` or `max` now reads `COALESCE(n)`, which makes MySQL read the rows of the range:
1,000,000 rows take 0.2 s in place of 0.1 ms. `n <= 4` or `n < 5`, `f < 4.5`, and
`at <= date_trunc("second", now())` keep the lookup. A single file does not know a `DOUBLE`
column from a `FLOAT` one, so `x < 4.1` loses it for both; a project keeps it.
[The page](../language.md#mysqls-min-and-max-without-group-by) has the rule.

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql`, MySQL, `min` or `max` without `group by` beside such a condition | `MAX(n)` | `MAX(COALESCE(n))` |
| `emit-sql --project`, MySQL, a SELECT whose key has the name of another output | alias `t<n>` or `s<n>` | `__pietto_input<n>_<digest>` |
| `emit-sql FILE --dialect mysql`, the same over a source or for a computed key | the relation's name, or `__pietto_input` | `__pietto_input<n>_<digest>` |
| `emit-sql FILE --dialect mysql`, such a value read behind an outer JOIN | the plain value; `x IS NULL` | `CASE WHEN TRUE THEN value ELSE NULL END`, `CASE WHEN id = id THEN value ELSE NULL END`; `(x <=> NULL)` |
| `emit-sql`, MySQL, a value with an error of Pietto's behind such a test in one condition | the value | `CASE WHEN <test> THEN <value> END`, beside an outer JOIN `IF(<test>, <value>, <value computed with zeros>)` |
| `emit-sql FILE --dialect mysql`, a value with an error of Pietto's that is the key of a window or of groups under another name, written again or behind a unary plus | the value | `CASE WHEN <the filter below> THEN <value> END` |
| the same, a key of a window, no `Float` or `Text` | the value | the `CASE` of the output |
| the same, a key of a window that is a computed `Decimal` with a `CAST` around its output | the value | the value in that `CAST` |
| `emit-sql`, MySQL, a value with an error of Pietto's behind another test, on the key of an earlier relation of groups or windows, before an equality of a computed value, or in a `qualify` | the value | `CASE WHEN <the tests in front> THEN <value> END`, beside an outer JOIN `IF(...)` as above |
| the same, the relation with the window or the groups where a later relation tests that key and another value of it can fail | no such test | the test in its `WHERE` |
| `emit-sql --project`, MySQL, `lpad` of a short computed text or width | the derived table `pad` | the text and the width in place |

`compile_query`, bundles and the statements that `mysql_rows`, `save_recoverable` and
`recover` send change alike. No row, type or name of a column changes where the old
statement was right.
