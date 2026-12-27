### Long chains of tables compile

PostgreSQL and MySQL write the computed columns of a table, query or project
`let` into each read of them, so a chain of tables that each read such a column
twice doubles at each step. 0.2.8 refuses such a chain past 100,000 expression nodes,
with PIE-B1000 in a single file and PIE-B1007 in a project, and writes every shorter
one, though PostgreSQL 18.6 took four minutes and 1.7 GB to compile one of 32,767
nodes. Now `emit-sql` [keeps one of the tables
apart](../language.md#relations-that-pietto-has-the-server-store) before a SELECT
passes 600 nodes, in single files and in projects. PostgreSQL merges no query that
has a WITH of its own, so the table starts with one that nothing reads. MySQL
stores the table, for which its SQL ends in a LIMIT of every row. So the server
runs a chain of 20 tables such as these two, which would merge into 2,097,151
nodes:

```pietto
shape Row:
    id: Int
    v: Int | None

source rows: Row = postgres.table("rows")

table t1:
    from rows
    select id, v = coalesce(v, v)

table t2:
    from t1
    select id, v = coalesce(v, v)
```

PostgreSQL compiles a SELECT of 640 nodes with JIT in at most 0.91 seconds and 142
MB. Statements below the bound keep their SQL. The rows are the same, with these
differences in how the server gets them:

- on PostgreSQL a filter of a later step still goes below the table. Only where it
  tests a column that repeats is the table stored, with `AS MATERIALIZED`;
- where each row of another relation picks rows of the chain by an equality, or by a
  list or a range with both bounds from that row, and tests such a column, as in
  `any(r.a == u.id and r.v > u.n for r in chain)` as an output, the chain stays merged
  up to 5,000 nodes, since PostgreSQL would scan a stored one for each of those rows.
  Without such a test the table that is read is stored, so that the server computes the
  chain once, and so it is where the chain computes the column that the test reads, also
  by an aggregate or the cast of a `char(n)`, or has a `limit`, a window or a table that
  the statement reads twice below it. An equality with a constant counts as such a test,
  but in a project not one with a `Text` literal or parameter alone. One that makes a text of
  a literal and a value of the row, such as `r.k == coalesce(u.k, "x")`, does not count there
  where a source has a `Text` column of another collation than `C`. On MySQL the table that
  is read is stored for every test, but not where an `any` or `in` joins it to another
  table by a column that no step computes, nor where it runs an `any` for each row and an
  equality picks its rows;
- on PostgreSQL an `order by` with a `limit` and the condition of a JOIN stay above the
  table, so the server computes the whole chain for them: 1 to 2 seconds over
  1,000,000 rows. `where any(...)` is such a JOIN. Where only a range or a list picks its
  rows, PostgreSQL compares all pairs of rows, 14 seconds and more for 10,000 and
  100,000: make the `any` an output of a step and filter by it in the next. Write a
  limit or a filter in the first step where you can;
- on MySQL a filter of a later step does not go below a stored table: with
  `where id < 10` after such a chain MySQL took up to 5 seconds over 1,000,000
  rows, so write it in the first step. A project copies [safe tests of the next
  `where`](../language.md#stored-tests) into the first step that computes a value that can
  fail. For a whole test moved there, PostgreSQL SQL omits the later copy. If expanding a Boolean `let`
  would grow a test past 200 nodes, put the guard in a table before the calculation.
  A table with more than 256 outputs is not
  stored, since MySQL refuses rows of more than 8,126 bytes on disk;
- the server computes every column of a stored table for each of its rows, so a
  division by zero or an overflow fails the statement also for a row that a later
  `where` without such a copy removes, and in a single file also in a column that no later step
  reads. The `where` of the query itself holds in both, but in a project for a test that
  can fail itself, reads another relation or holds a parameter.

| Surface | Before | Now |
| --- | --- | --- |
| A chain past 600 merged nodes | merged by the server, and refused past 100,000 | a table is kept apart, on MySQL stored |
| The same past 100,000 nodes, a MySQL single file where each table has a quotient of a `Decimal` without digits, a Text of literals alone or a `None` | PIE-B1000 | PIE-B1000 still |
| `save_recoverable` and `recover` of a MySQL project query past 100,000 merged nodes | PIE-B1007, as for every use of the query | PIE-R1004 `recovery_paired_form_not_admitted` |
