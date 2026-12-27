### JOIN ten and more grouped tables on MySQL

MySQL tries every order of the grouped tables that a JOIN reads. It took more than 10 seconds to plan a
JOIN of 10, however few rows they had, and `mysql_rows` then failed with `read_wait_limit_exceeded`; the
same query written by hand takes as long. A statement that joins 9 or more relations with a `group by`,
`distinct`, window, `limit` or set operation, and at least one relation more, now has MySQL try fewer
orders:

| Grouped tables in one JOIN | Planning in 0.2.8 | Now |
| --- | --- | --- |
| 10 | more than 15 s | 2.1 s |
| 12 | more than 8 s | 0.5 s |
| 14 | not measured | 1.6 s |
| 20 | not measured | 2.0 s |

The setting is `SET_VAR(optimizer_search_depth=7)` in the hint of the statement, with a smaller number down to 4
for a larger JOIN. It holds for the statement alone and needs no privilege. Two switches go off with it.
Without `semijoin=off` a test in a source view can repeat rows. Without `block_nested_loop=off`
a hash JOIN in that test can keep a match from the preceding row.

The statement loses hash JOINs and MySQL can miss the fastest order, so a query can take longer
or hit its time limit.
Keep the session's default depth. When running emitted SQL yourself, check source views with
tests independently, even at that depth. [The language page](../language.md#mysql-search-depth)
explains the risk and how to split a large JOIN.

A statement whose hint turns `duplicateweedout` off ([for the duplicates of a
test](../language.md#mysql-duplicates-of-a-test)) now also sets the variable to its default, 62: in a session with
a smaller one MySQL could still return a row twice.

A statement with an `any`, an `in` over a query, an `exists` or a LATERAL table keeps the depth, since
MySQL has given wrong rows with a smaller one there. Such a statement still takes long to plan, and so do 8 grouped
tables beside 2 or more other inputs. For both, [the language page](../language.md#mysql-planning-time) names
ways out.
