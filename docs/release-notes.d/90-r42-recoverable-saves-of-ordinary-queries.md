### Recoverable saves take ordinary queries

`save_recoverable` and `recover` read the rows of a query in pages, and Pietto checks
the SQL of each page before it sends it. That check knew few of the forms that a query
can hold. On MySQL a save of any of these ended `FAILED` at its first page, and on
PostgreSQL it was refused with PIE-R1004 `refinement_sql_not_admitted`:

```pietto
query q:
    from t
    where a in (1, 2) and not (b is None)
    select id, v = (a if a > b else nullif(b, 1))
```

The check now reads every value as the query's own SQL writes it, so a page can hold each
form that `execute` takes: lists, ranges and chained comparisons, `not`, conditionals,
`coalesce`, `nullif`, `same_value`, also in a JOIN `on`, casts and function calls,
arithmetic, an ordered `first` or `last`, `first_value`, `last_value` and `nth_value` over a
frame that leaves out the current row, `now()` inside another value on PostgreSQL, and
a header parameter as a `limit`, an argument of a window function or the offset of a
frame. A page that would
write a value otherwise than the query's SQL is still refused before a workspace or a
connection.

What stays refused has its reason, before a workspace or a connection: on MySQL a form
that `0.1.11` did not take (`recovery_form_not_admitted`), such as most arithmetic on
`Int` and `Float` columns or a set operation on `Decimal` columns of two types, but for a
`union all` of numbers with a point, and on
both servers a `Date`, `Timestamp`, `Float` or `UUID` by which a query orders, groups,
removes duplicates or combines sets (`refinement_comparison_not_admitted`), an aggregate
over a window (`refinement_sql_not_admitted`), and a query whose page would grow too
large, such as one with a frame between two offsets over three sort keys
(`refinement_resource_limit_exceeded`). `save` takes all of these.

### Recoverable saves of `intersect all` and `except all` no longer slow down with the rows

The pages of these two paired the equal rows of their inputs one after the other, which
took longer with the cube of their number. A window now numbers them, as in the SQL
that `execute` runs, in one sort for all inputs.

| Rows of each input, MySQL 8.4.13 | 0.2.8: one page | now |
|---|---|---|
| 400 | 0.9 to 3.4 s | 0.05 s |
| 2,000 | more than 20 s | 0.08 s |
| 10,000 | more than 20 s | 0.07 to 0.18 s |

`execute` takes 0.06 to 0.14 s for the 10,000 rows. On PostgreSQL 18.7 a page over 400 rows
took 1.2 to 1.6 s and takes 0.004 s, over 10,000 rows 0.07 s. A statement has 10 seconds, so
the save of a few thousand rows ended `FAILED`.

On MySQL `0.2.8` refused four and more inputs, and some with three, with PIE-R1004
`refinement_resource_limit_exceeded`. They can be saved again.

### The end of a `mysql_rows` or `postgres_rows` attempt has one time limit

- A deadline or a `cancel()` ends an attempt of `mysql_rows` 2 seconds later at the latest,
  one of `postgres_rows` 1.5 seconds later, whatever it still waits for: a statement, the
  cancel itself or the end of the attempt. Each answer had that time of its own, so a
  server that answers slowly could hold the call for 7 seconds on MySQL and for more than
  3 on PostgreSQL. A `ROLLBACK` that is not answered by then leaves `transaction`
  `UNKNOWN`.
- Without a deadline or a cancel, the statements that end an attempt of `mysql_rows` have the 10 seconds
  that every read has. After 2 seconds a slow answer to one of them made a result of
  which all rows had arrived end `FAILED`, with PIE-R3006.
- A handle that your program keeps after its attempt ended holds no socket. One of
  `postgres_rows` and of `mysql_rows` held one, so a program that kept many ran out of
  file descriptors.
