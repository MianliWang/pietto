### Large queries compile and start faster

A query with many JOINs, grouped relations, windows or steps took a time that grew
with the third or fourth power of their number, before the database saw it. Pietto
checked the same plan again for every question about it, and followed facts about
JOINs that nothing read. It now checks each plan once.

| Query over a table of 1,000,000 rows, `postgres_rows` | 0.2.7 | now |
|---|---|---|
| 10 joined grouped relations: compile + execute | 0.9 + 2.1 s | 0.1 + 0.7 s |
| 20 | 6.6 + 15.2 s | 0.4 + 1.3 s |
| 30 | 27.4 + 50.3 s | 0.9 + 2.1 s |
| 40 | not measured | 1.6 + 2.8 s |

Of the 2.1 s at 30, PostgreSQL works for 2.0 s. `postgres_adbc` and `mysql_rows` gain as
much. DuckDB and SQLite files gain most of it in `compile_query`, since their execution
was fast before. No SQL changed. `compile_query` over 40 windows that a second relation sums took 2.4 s
and takes 0.3 s; programs of ordinary size compile in about half the time that they
took before this change.

Aggregates over JOINs gain the most. Twenty joined tables with one `max` or `sum` of each
took 30 s to compile and take 0.3 s; with thirty the compiler ran for more than five
minutes and now needs 1.6 s. FULL and RIGHT JOINs, a WHERE over all the tables and a
query that Pietto refuses gain in the same way, and so do `check`, `explain` and
`emit-sql` of a project. `check` of a single file with 2,000 aggregates of a `let` name
took 2.7 s and takes 0.1 s.

- **A deadline and `cancel()` hold in every phase.** They now also end an attempt that
  connects, reads the catalogs, waits for a lock or checks a premise, within about two
  seconds. With 40 grouped relations a deadline of 200 s used to end after 269 s,
  and a cancel took 57 s.
- **SQLite files:** `cancel()` ends the wait for a lock that your writer holds. It used
  to take effect only at the deadline.
- **A server or network that stops answering** no longer holds `postgres_rows`: 1.5
  seconds after the deadline or `cancel()` it closes its connection and the call
  returns, also where the attempt waits for the answer to its `COMMIT` or `ROLLBACK`.
  `mysql_rows` does the same after about 2 seconds. PostgreSQL answers to no cancel
  either while it compiles a statement with JIT. `postgres_adbc` has no way to do this
  and waits for the server.
