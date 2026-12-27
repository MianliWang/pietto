### SQLite projects take `union`, `intersect` and `except`

A SQLite project combines relations with each of the three operations, `all` or
`distinct`:

```pietto
query paid_twice:
    intersect all invoices_paid, receipts
```

The operands can be sources, `values`, tables, queries and other sets, up to 500 in one
operation, and every clause that reads a relation reads the result. 0.2.8 refused all of
them with PIE-B1003 `query_shape_not_admitted`. The columns take
[the type that fits every operand](../language.md#types-of-set-columns), so an `Int` or a
`None` can stand beside a `Decimal`. See
[set operations](../spec/sqlite-project-v1.md#set-operations).

- `Text` compares by its bytes, whatever collation the column declares, `0.0` and `-0.0`
  are one value, and a `UUID` compares by its 16 bytes. `union all` also takes `Bytes`.
- SQLite has no `INTERSECT ALL` and no `EXCEPT ALL`. The SQL numbers the copies of each row
  and compares the numbers too.
- A [recursive `let` over the columns of sources](../language.md#recursive-relation-lets) and a
  [data rule](../language.md#the-sql-of-data-rules) whose query reads a set work on SQLite now
  as well, and [`pietto import`](../import.md) converts a set operation of a SQLite report. It
  takes several in one statement from left to right, as SQLite does.

**Compatibility.** The SQL of no project that compiled before changes. In the JSON document a
result column that reads a set names its `set_column` in `correspondence`, as a column of
`values` names its `values_column`.
