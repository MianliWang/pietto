### Save the rows that `execute` returns with `save_recoverable`

`save_recoverable` and `recover` do not send the query's own SQL. They read the
rows in pages, with statements of their own, and on MySQL those did not have every
rule that keeps the rows of the emitted SQL right. A save could hold fewer rows
than `execute` returns, or other ones, and end `COMPLETED`. Three kinds of query met
this on MySQL 8.4.12:

- One that tests a relation with a `left join` or `right join` and another JOIN
  in `any(...)` or `not any(...)`, at default settings where the tables have no
  index on the compared columns:

  ```pietto
  table scored:
      from t
      let top = u
      left join top on t.b == top.a
      inner join u on t.id == u.id
      select id = t.id, top_id = top.id

  query q:
      from t
      where any(s.id == t.a and s.top_id == t.b for s in scored)
      select id = t.id
  ```

- One whose page reads a relation that MySQL stores more than once, such as a
  `select distinct` or a grouped relation behind an outer JOIN. Its pages lost
  rows with `big_tables` on, failed with error 1112 at default settings, or lost
  their connection.
- An `intersect all` or `except all`: a save held other rows than `execute`
  returns, or ended `FAILED`, most often where the compared columns have no index
  or an input has a JOIN.

**If you saved the result of such a query from MySQL, save it again.** `execute`,
`save` and PostgreSQL returned the right rows.

A page now keeps these rules. It computes a relation whose JOINs MySQL would run
again for each row, or for each round of the recursion that pairs equal rows,
once, behind `LIMIT 9223372036854775807`, defines a relation that MySQL stores
once for each read, and compares with 1 a test that reads no field of the tested
row. The pages of every other query keep their SQL. On tables of 200,000 rows a
page of 10,000 rows took 1.4 times as long with a second definition of a grouped
relation. With a relation behind the LIMIT it took 4.2 to 4.6 seconds, where a
page took 0.2 to 0.6 before and `execute` takes 1 to 2: each page computes that
relation again, so save a large result of such a query with the largest
`batch_rows`, 4096, or with `save`.

On MySQL, `save_recoverable` and `recover` now refuse an `intersect all` or
`except all` of four or more inputs, and some with three or with another such set
inside, mostly where the inputs are JOINs. `0.2.7` took them. Their page would hold
too many relations: PIE-R1004 `refinement_resource_limit_exceeded`, before a
workspace or a connection. With three inputs of 40 rows a page took up to 18
seconds, where most took 2 to 4 before, and with two inputs, one of them a JOIN
with some hundred equal rows, 19 to 31 seconds, where it took less than one; a
statement has 10, and past them the attempt ends `FAILED`. `execute` and `save`
accept all of these queries.

`save_recoverable` and `recover` also compare the first page with the emitted SQL
before they open a workspace or a connection: how each value of the query is
written, and every other part of the emitted SQL. If a later version
gives the emitted SQL a rule that the pages do not have, they refuse the query
with PIE-R1004 `refinement_sql_not_admitted`, and `execute` and `save` accept it.
The CAST that a computed `Decimal` has since this release is a rule that they have:
a query with Decimal arithmetic can be saved recoverably, as before.

On PostgreSQL, `save_recoverable` of a `union all` with three or more parts now
works. Its first page failed, because PostgreSQL gives the first two parts their
types before it reads the third.
