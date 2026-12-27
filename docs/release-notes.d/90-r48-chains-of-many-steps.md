### Long chains of queries

**MySQL: a chain that reads each step twice.** Where each table of a chain reads the one
before twice, by a JOIN with itself, an `any(...)` or `not any(...)` over it, or a `union`
with a query over it, MySQL 8.4.13 parses the first ones again for each read, at most 1,024
times in one statement. `emit-sql` reported longer chains as `VERIFIED`, and MySQL refused them
with error 4169, which `execute()` reported as PIE-R3003 without a reason. Pietto now counts
these reads and refuses such a statement: a project with PIE-B1007
`relation_copy_limit_exceeded`, a single file with PIE-B1000 for that relation. A chain can
have nine such steps in a single file and seven or eight in a project, or four of a FULL JOIN with
itself. The SQL of a data rule (`--kind check`) over such a chain is refused too. No other
statement is refused: of 24 kinds of chains, each that is refused now failed on the server.
Read each step once, or store a step in a database table: MySQL parses a relation again
also where it stores it.

Even when the number of reads exceeds 64 bits, `emit-sql` reports the same limits.
Previously, builds with overflow checks could stop with a panic while counting JOINs.

**MySQL: a chain that is too deep is refused at once.** A project of 60 queries that each have a
`group by` and a `having` nests more SELECTs than the 64 that MySQL takes. `emit-sql` took 15
seconds and 1.6 GB to say so, as it wrote the SQL first. It now counts the queries before it
writes them, and takes 0.6 seconds. A chain that MySQL takes emits faster too: 60 queries that
each add rows by a `union all` took 8 seconds and take 1.3.

**DuckDB: an aggregate over a JOIN and a long chain.** In a project, each further query that
reads a value two or three times made a `sum`, `group by` or other aggregate at the end of the
chain 2 to 5 times as slow, where the chain begins with a JOIN: nine queries over 12 rows took
3 to 4 seconds. DuckDB computes a part of the aggregate below the chain, with
each value written out in full. The SQL now has DuckDB store the last of these queries where
that would read more than 100 columns, and the same statement takes 0.01 seconds.

**DuckDB: a condition over a `union` and a long chain.** A `where` over a `union`, `except`
or `intersect` took 4 times as long for each further query of such a chain, where the chain
was not the last operand: nine queries over 12 rows took 1.7 seconds and now take 0.01. A JOIN
or an `any(...)` that compares the last value of such a chain, which this release admits, is
as fast with a condition beside it, such as `items.id == t.v` with `items.id == 7`.
