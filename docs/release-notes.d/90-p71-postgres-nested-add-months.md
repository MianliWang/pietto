### Emit nested `add_months` for PostgreSQL in linear time

In a single file for PostgreSQL each `add_months` wrote the SQL of its date
twice and kept one copy, so each nested call or `let` of it doubled the time
that `emit-sql` took: 22 of them took 1.6 s. It now writes the date once, and
40 take a few milliseconds.

The SQL is the same. MySQL files and projects did not write the date twice.
