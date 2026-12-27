### asof JOINs over chosen rows, tested relations and daily prices keep their speed

The window that [finds the latest rows of an asof JOIN](../language.md#backward-asof-join)
read more than it needs in four cases, which now have another SQL. No row of any result
changes.

PostgreSQL has no statistics for the columns of a `UNION ALL`, and so expected one row behind
two `==` tests of the fields of a relation with an asof JOIN. Two such relations joined by
their id took more than 20 s for 20,000 rows of each, and take 0.2 s; 200,000 rows take 2 s.
The rows of the window now come from a `FULL JOIN` whose condition no two rows pass, in projects
and in single files. That JOIN takes more time in two cases. PostgreSQL does not run it in
parallel, so a query that takes a second or more can take up to 1.8 times as long: 200,000
orders beside 730,000 prices took 1.5 s, and take 2.3 s. And PostgreSQL compiles an `any(...)`
that is selected over such a relation, or stands beside an `or`, with JIT: 0.4 to 0.6 s in place
of 0.1 s for 20,000 rows. Where PostgreSQL cannot know how many rows a `where`
keeps, as with comparisons of computed values, the page names three ways to write the query that
take 0.1 to 0.2 s in place of 26 to 32 s.

In a MySQL project the later JOINs of a chain read every joined row where the relation that the
chain starts from has a `limit` or a grouping, where a step computes a key or the time, or where
it takes them from the joined source. MySQL now stores the step before in one temporary table and
reads it twice, as in a single file: two asof JOINs from one row, against 1,000,000 joined rows
with an index, took 3.7 s and take at most 0.01 s. A chain of eight such JOINs over all of 20,000
rows takes 3.5 s in place of 1.3 s.

In an `asof inner join` MySQL can start from the joined source, and then found the rows of the
window by their time alone, in a project with a `Text` key and in a single file with any. Where
the times are days, many rows share one: 200,000 orders beside 200,000 prices of 100 days took
more than 150 s, and take 2.1 to 2.6 s. MySQL now finds them by the key too.

A MySQL project no longer keeps the `NOT EXISTS` test for an earlier relation with a `Json` column
or more than three `Bytes` ones, whose time grew with the pairs of rows. MySQL sorts the rows of
the window by their position there, and also where long `varchar` columns could make them larger
than its sort buffer, which ended with error 1038.

The SQL of every asof JOIN on PostgreSQL and of a single file on MySQL changes, and on MySQL
that of the projects above.
The [`ranges`](../spec/project-cli-json-v2.md) of a project have the new roles `asof_either`,
`asof_union_close` and `asof_wide`.
