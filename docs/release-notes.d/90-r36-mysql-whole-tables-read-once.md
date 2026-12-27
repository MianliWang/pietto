### Read a whole MySQL table once

MySQL looks rows up through an index wherever one fits, also when a query needs
every row of the table, and it reads the groups of a `group by` along an index. On a
large table that is the slow way. Pietto now writes such a key as `COALESCE(k)`,
which has the same value and which no index answers, so MySQL reads the table once.

| Query, MySQL 8.4.13.1, 600,000 order lines, 1,000,000 events | 0.2.8 | Now |
| --- | --- | --- |
| The suppliers with the largest revenue of a quarter (TPC-H Q15) | 1.75 s | 0.24 s |
| Counts and sums over the first delivery of each event | 3.9 s | 1.8 s |
| A funnel of three steps for each user, with a check | 12.6 s | 4.3 s |
| Customers by their number of orders (TPC-H Q13), with a check | 0.42 s | 0.20 s |

This holds for a `not any` that tests for an earlier or later row of the same
key without further conditions, and for a `group by` of one or two fields of a
table whose shape declares a `unique` key. A LEFT JOIN from parents to their
children takes one line more, a
[check](../language.md#data-rules) that every child has its parent.

```pietto
relationship EventUser(e: Event, u: User):
    e.user_id == u.user_id

check events_have_users:
    from events
    ensure any(EventUser(events, u) for u in users)
```

A project also writes a range beside an `==` of an INNER JOIN so, such as `e.id > events.id` in
`e.kind == events.kind and e.id > events.id`. Without an index for the `==` MySQL could find that
range anew for each row, by the index of `id`: over 8 seconds with 10,000 rows in each relation,
and now 0.02. A range with bounds on both sides stays plain, and so does one beside the few rows that the
program names, by known values or both bounds of a `unique` key, as in `events.id == 5`, or as a
list of `values`. A filter merged into the ON of an outer JOIN or an antijoin does not name rows
inside a relation that MySQL stores below it. This holds for an antijoin inside an `any` too.
A `not in` with a nullable operand and a subquery evaluated separately on the missing side
keep their filters. A WHERE that rules out missing rows also lets MySQL use that side's filter
inside the stored relation. Bounds and lists of a key count however many
rows they leave. With 1,000 values such a JOIN takes 1.2 seconds as in 0.2.8, where the hash
took 0.07. With a key of ten values and no
index on the field of the range such a JOIN can take up to 1.8 times as long as before. Where a
small table, a bound on one side, a `limit`, an `in` of a relation or a key that the shape does not
declare leaves few rows, the JOIN now reads the other table once: the later events of the kinds of
five marks take 30 ms for 0.5 with 100,000 events, and 0.3 seconds with 1,000,000. Naming the marks
by their key, as in `where marks.id in (1, 2, 3, 4, 5)`, keeps the index.

Between dimensions joined by their declared unique keys to the same fact, only
the left field of the range gets a `COALESCE`. A computed dimension key such as
`day.id + 1` leaves the range hidden on both sides.

This also helps two positive `any` tests over the same table. One compares
different values of a second field and bounds that field on the inner row.
The other compares it strictly both with the outer row and with a bound
from a list. For a nested `any` over a join to groups by two keys,
the SQL can instead put `COALESCE` on just the joined column of the
inner comparison. Both keys remain available for looking up the groups.
In a project's inner JOIN inside a membership test, a repeated equality
can also imply a test of two integer columns of one table. The SQL keeps
the original comparisons and writes the implied test with `<=>` or,
for a `same_value` across an earlier inner equality, two comparisons
with `COALESCE`.
These changes add no refusal and require no new declaration.

The rows are the same in both ways. A false declaration can cost time alone.
An extra test of the other row in a `not any` keeps the lookup even in a merged
input. A `where` that tests only a list of values does too. A positive `any` with
a bound that keeps most rows can take minutes by that index. An `index(...)`
in the shape keeps the key plain where that index holds all that the query reads.
[The page](../language.md#mysql-reads-of-a-whole-table) lists each case.

The SQL text of these queries changes on MySQL, in single files and projects; the
JSON of a project has the new roles `lookup_key_open`, `lookup_key_close`,
`hidden_key_open` and `hidden_key_close` in `ranges`.

### Find `min` and `max` of a MySQL `rows` frame at its edge again

Since 0.2.8 MySQL SQL writes `MIN(COALESCE(x))` over every `rows` frame of a window
with an `order by`, because MySQL takes the extreme of the key from the edge of the
frame, and a NULL may stand there. That made it read the whole frame for each row.
Where `x` is never None and the frame holds the current row, the edge is a row with a
value, so `MIN(x)` stands bare again. Two
such windows over 102,000 events passed one minute and now take one second.
