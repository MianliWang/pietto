### DuckDB: limits, sums and `any(...)` over a JOIN that finds no partner

- The SQL of a DuckDB project gave wrong rows without an error where a `left join`,
  `right join` or `full join` found no partner for any row and DuckDB knew it beforehand:
  because the joined relation keeps no row by the statistics of its columns, as
  `where k == 9` over values from 0 to 5, or because the key in the `where` lies
  outside the other table. Then
  - a sum beside an `order by` showed another number, such as 48 for 30000,
  - `having n > 10` and any other condition on a sum dropped every group,
  - a sum past 64 bits wrapped without an error,
  - a `limit` could keep every row,
  - `any(...)` without a field of the outer row was false, and `not any(...)` true.

  Pietto 0.2.8 has this in SQL that runs over tables of DuckDB. A `not any(...)` or a
  `not in` could lead to it as well. The Arrow
  tables of [`execute()`](../spec/duckdb-arrow-route-v1.md) have no such statistics. There a
  query could be wrong that reads a relation over an empty table twice, or that joins a relation
  with a condition that no remainder can meet, such as `where number % 7 == 7`: in an `any(...)`,
  in a `limit`, and in a sum of values whose bounds the expression alone gives, such as
  `x = 1 if paid else 0` or `x = number % 2`. The cause is a fault of DuckDB 2.0.1.
  **Emit the SQL of such projects again, and run such queries of `execute()` again.**
- Pietto now writes these statements so that DuckDB cannot take the rows for none:
  `LIMIT 3 OFFSET 0`, `sum(CASE WHEN x IS NOT NULL THEN x END)` and
  `EXISTS (... LIMIT 1 OFFSET 0)`. The times are the same. A statement whose
  relations meet only in `inner` and `cross` JOINs and in set operations keeps its text
  ([the forms](../spec/duckdb-arrow-route-v1.md#sql)).
