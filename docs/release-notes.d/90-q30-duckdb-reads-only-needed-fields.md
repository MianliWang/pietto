### `duckdb_arrow` captures only the fields that a query reads

`execute(route="duckdb_arrow")` copied and checked every field that a
source's shape declares, for each input. A query over one or two columns of a
wide table paid for all of them, and every TPC-H query over `lineitem` at
scale 1 was refused with PIE-R1002, for its 6,001,215 rows and for the bytes
of columns that the query never uses. The route now captures the fields that
the query [reads](../spec/duckdb-arrow-route-v1.md#capture): those that can
change its values, which rows it returns or their order.

- An input can have any number of rows. The limit of 1,048,576 is gone. The
  limit on the bytes counts only the captured columns.
- A field that the query does not read is neither checked nor copied. Its
  column can be missing, have another type or hold a NULL that the shape
  excludes, where the request failed with PIE-R1002 before. A field that the
  query reads is checked as before.
- A query that reads no field of an input, such as `select n = count()`, copies
  none and counts its rows, however many there are.
- A query that only an unused column names, such as `m = scalar top.a` in a
  table whose `m` nobody selects, is not read either, and neither are the
  fields that it filters or sorts by.
- The check of the declared `unique(...)` keys that a joined or ordered
  aggregate relies on now runs in the attempt's DuckDB session, before the
  query, within the session's memory limit, deadline and cancellation. It
  takes a key whose values may need more than half of that memory in parts, so
  its memory does not grow with the rows. **A duplicate is now `AttemptFailed` with PIE-R2007
  `source_key_duplicate` when the result is opened, and no longer
  `RequestRejected` with PIE-R1002 from
  `execute()`.** `failure.relation` is `("arrow",
  <the input's name>)` and `failure.key_fields` names the key's columns.

The SQL of a staged DuckDB statement selects less where nothing reads a
stage's columns: `TRUE AS "row"` in place of the stage's first column, only
the sort key beside the read columns under a computed `order by`, and no CTE
for a query that nothing reads. Emit the SQL of such a statement again. Its
rows do not change.
