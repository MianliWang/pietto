### Join only the rows that an aggregate counts

A report with a line for each user, also for those who bought nothing, takes the
purchases by a `left join` and tests them in its aggregates:

```pietto
query purchases:
    from users
    left join events on events.user_id == users.user_id
    let bought = amount if kind == "buy" and time >= since else None
    group by users.user_id
    select users.user_id, orders = count(bought), spent = sum(bought)
```

The server joined every event with its user first, and the aggregates dropped most of
them. On PostgreSQL and MySQL the tests that all aggregates over the joined rows share now
stand in the `on` of that JOIN too, in single files, in projects and in what `compile_query()`
compiles. No program has to change, and the rows are the same.

Times in ms with `--rewrite-rules off` and without it (1,000,000 events of 10,000 users):

| Program | PostgreSQL | MySQL |
| --- | --- | --- |
| the buyers of each monthly cohort in the four months after | 5,649 to 454 | 21,149 to 16,961 |
| a funnel of three steps for each country | 1,396 to 549 | 15,497 to 14,398 |
| the visits of one campaign, by five tests that say the same | 438 to 118 | 3,973 to 3,365 |

- The tests stand in the `on` as `True if ... else False`, through which no server sees. From tests in plain
  sight PostgreSQL chose a plan 58 times slower where five of them said the same thing, and one 27 times
  slower for the rows of today, which its statistics did not have yet. MySQL chose one more than 300 times
  slower where the tested column had an index and the JOIN's key none. So an index of the tested column does not
  help either; a test that you write in the `on` yourself can use it.
- The statement keeps its authored form where another aggregate counts the joined rows, as `count()`
  does, where one, or a query over the groups, adds up Floats or takes the mean of an `Int`, whose last digits depend
  on the order of the rows, where something else reads them, where a test holds for a missing row, as `is None` does, and where
  something in the statement can fail: a quotient or the product of an `Int` in a test, a key or a column of any relation
  that it reads, or a test with `not any(...)`. The server may then compute it for other rows. What the result itself
  shows may fail, if it has no `limit`. On PostgreSQL a page keeps its form too, the first groups in
  the order of their key: the server reads the joined rows of these groups alone.
- A row that no aggregate counts can have a value that fails, such as a division by zero in a later test.
  Such a statement could fail; now it can give its rows.
- `--rewrite-rules off` writes the statement as authored.

[The language page](../language.md#common-test-in-the-join) has the rule, its premises and why
the rows stay the same.
