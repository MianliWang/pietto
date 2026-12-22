### SQLite projects: existence tests, relationship calls, civil keys and staged JOINs

A SQLite project now emits these forms, which it refused before:

- `any(...)` and `not any(...)` over a `sqlite.table` source, in `where` or
  in the `select` of a relation without grouping, also nested, over
  JOINs and in a relation that reads one source through tables and queries
  that only rename and filter, as
  `EXISTS (SELECT 1 FROM ... AS sN WHERE ...)` and
  `NOT EXISTS (...)`. A test of the inner row alone, such as
  `l.l_commitdate < l.l_receiptdate`, filters the rows it reads. TPC-H's
  queries 4, 16 and 21 compile in their own spelling. SQLite runs a
  correlated `NOT EXISTS` over a table without an index on its key as a scan
  of that table for each outer row.
- A relationship call in a JOIN's `on`, as the comparisons of its body.
- `Date` and `Timestamp` fields as `group by` keys, window partition and
  order keys, JOIN keys and order keys of `first` and `last`, and as the
  argument of `min`, `max`, `count`, `first` and `last`. They compare by
  their fixed-width text with `COLLATE BINARY`, `MIN(x COLLATE BINARY)`
  included.
- A `Text` literal beside a `Date` or `Timestamp` in a comparison, a chain
  or an `in` list, when it spells one value of that type as a top-level
  constant does. The SQL writes the value in the stored width, so
  `ts >= "2024-01-31 08:30:00"` compares with
  `'2024-01-31 08:30:00.000000'`.
- A query that reads a JOIN query which only filters and selects fields,
  the remedy PIE-S2334 suggests for a group generator over JOIN rows: one
  SELECT over the JOIN, its `where` and the reader's in one conjunction.

Every statement that SQLite projects emitted before keeps its bytes.

The suggestions of `sqlite_relation_shape_not_admitted`,
`sqlite_join_not_admitted`, `sqlite_window_not_admitted`,
`sqlite_expression_not_admitted`, `sqlite_aggregate_not_admitted` and
`sqlite_group_key_not_admitted` now name the forms that cause them, such as
a `Float` window `sum`, a Text literal that spells no date, an `any(...)` in
a `let` or in a `where` before a JOIN, or `count_distinct` of a `Date`.
`sqlite_source_count_not_admitted` points at the first `any(...)` in the text
that reads a source that neither the FROM nor an admitted `any(...)` reads,
where there is one, instead of at a source's declaration.

Still refused: an `any(...)` over a table, query or literal relation, an
`any(...)` in a `let`, in a `where` before a later JOIN or in a table or
query that the selected relation reads, a read of a query that groups,
deduplicates, orders, limits or computes a column,
a JOIN to a computed relation, a `select distinct` that shows a `Date` or
`Timestamp`, and `Float` `sum`, `avg` and arithmetic.

The `sqlite_file` route checks each table that an `any(...)` reads as a
source of the statement. Without a JOIN it checks only the FROM table's
keys for a sum bound or a `first` or `last` order.
