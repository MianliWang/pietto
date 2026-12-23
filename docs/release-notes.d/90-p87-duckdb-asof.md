### DuckDB asof JOINs use DuckDB's ASOF and run in stages

A DuckDB backward asof JOIN was a `LEFT JOIN` or `INNER JOIN` whose `ON`
also tested `NOT EXISTS` for a later matching row. DuckDB paired each
earlier row with every joined row of its keys first, and under the route's
1 GiB session the statement ran out of memory (PIE-R3003) even for 100
earlier rows against 1,000,000 joined rows. It is now DuckDB's `ASOF` JOIN
over the distinct keys and times of the joined rows that some earlier row
can choose, then a JOIN back to every joined row of the chosen keys and
time ([SQL](../spec/duckdb-arrow-route-v1.md#sql)). The rule stays the
same: each tied latest row is kept, and a `None` key or time matches
nothing. At 100 × 1,000,000, 26,244 × 20,666, 980,000 × 20,666 and
1,000,000 × 1,000,000 rows the statement now takes 0.02, 0.03, 0.4 and
0.6 s at one thread within 1 GiB.

An asof JOIN is also admitted in a JOIN stage, over the rows of an earlier
table or query ([Multiple stages](../spec/duckdb-arrow-route-v1.md#multiple-stages)),
where it was PIE-B1003 `duckdb_relation_shape_not_admitted`: the first
delivery of each event and the latest rate of its currency are now one
statement.

The SQL of every DuckDB asof JOIN changes. Rows, diagnostic codes and the
node count of rule 16 do not. Emit the SQL of such a statement again.
