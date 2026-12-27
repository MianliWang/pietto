### Find the rows of an `in` over a relation with a JOIN on MySQL

A MySQL project could return rows that a `not in` leaves out, or lose rows of an `in` that
stands under an `or` or in a `select`, without an error and with the default settings of
MySQL 8.4.12 and 8.4.13, where the relation that it reads joins two tables on a column that a
computed value of another equality reads:

```pietto
table ready:
    from rooms
    inner join lockers on lockers.room == rooms.id and lockers.code == rooms.id * 100
    select room = rooms.id

query result:
    from people
    where people.room not in ready
    select id = people.id
```

MySQL looked `lockers` up by `lockers.room * 100`, a value of the row that it was looking for.
A `same_value(a, b)` beside `a == b` in one `on` did the same. The equality now names the
column first that the value reads, `rooms.id = lockers.room`, and keeps both indexes available. Where no order is right for all such values, each equality of these columns stands
twice, `(COALESCE(a) = b AND a = COALESCE(b))`, and a `same_value` beside the equality of its
operands is written as that equality.

The paired comparisons also cover a wide JOIN that MySQL can merge in part.
An equality in just one branch of an `or` no longer changes a `same_value`
that must also match two missing values outside that branch.

A separate problem affects **single files and projects**. With an indexed
lookup in both branches of an `or`, MySQL could use the wrong key for the
second branch and omit or add rows. Pietto now keeps an equality from just
one branch out of the other branch's lookup. This also covers an equality
on the key itself.

Regenerate MySQL SQL and rerun saved queries that use either form. The
other targets keep their SQL. See [relations of an `in` or a `not in`](../language.md#mysql-relations-of-an-in-or-a-not-in)
and [shared index lookups](../language.md#mysql-index-lookups-shared-by-branches-of-an-or).
