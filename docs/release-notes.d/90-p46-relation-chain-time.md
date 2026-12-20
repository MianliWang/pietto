### Emit a large single file in time proportional to its SQL

A single file writes each table and query as its own statement with the
relations it reads, so a chain of relations gives SQL quadratic in its
length. The time grew with the cube: two checks of a statement built their
list of names again for every relation in it. A file of many queries that
each hold an `any(...)` paid the cube as well, because the reads of the
whole file were numbered again for each one.

A chain of 1,000 tables took 9 seconds for PostgreSQL and now takes less
than 2. A file of 600 queries with one `any(...)` each took more than 20
seconds and now takes about one.

The SQL, the diagnostics and the relation that passes the 64 MiB limit are
the same.
