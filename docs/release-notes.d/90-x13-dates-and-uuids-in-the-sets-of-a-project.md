### Set operations of a project over dates, times and UUIDs

A `union`, `intersect` or `except` of a PostgreSQL or MySQL project takes every type whose values compare, as a
single file does:

```pietto
query days:
    union distinct ordered, returned
```

- **`Date` and `UUID`** columns stand in all six forms, and **`Timestamp` and `Instant`** in `intersect` and
  `except` too. `0.2.8` refused them with PIE-B1003 `set_row_types_not_admitted`, although the page said that a
  project takes them.
- In a single MySQL file, all six set operations keep a `YEAR` beside a `TINYINT`.
  MySQL could turn 2155 into 127, making two different rows equal. Fields
  entering an [`Int` set column](../language.md#types-of-set-columns) now have
  `+ 0` in the SQL. A driver can return a zero-place `Decimal`, and a later
  addition can give an exact result beyond the signed range where it used to fail.
- [Two rows are the same](../language.md#equal-rows-of-a-set) when each pair of values is, as in `same_value`: a
  time compares to the microsecond, so `10:00:00` of a `DATETIME` is the same as that of a `DATETIME(6)`, and an
  `Instant` compares as a point in time, also a MySQL `TIMESTAMP` beside a `DATETIME` in a session at `+00:00`.
  The project result contract gives both time types six decimal places.
- On `mysql_rows`, reading a zero date now fails even when the column allows NULL. Previously
  `execute()` returned `None` for both, so two different rows of a set could look the same.
- **`Bytes` and `Json`** columns stand in `union all`, which compares no rows. In the other five `check` names the
  way now: ``Set operand 1, field 2: `body` is Json, a type that only `union all` takes: the other set operations
  compare rows``. PostgreSQL joins no `json` column with a `jsonb` one: read one of them from a view.
- `save()` now keeps `Bytes` columns and a relay carries both `Bytes` and `Json`, including from a `union all`.
  Previously even a plain read of such a column could fail during capture or delivery.
- **DuckDB projects** take a `UUID` in all six and `Bytes` and `Json` in `union all`. They refused them with
  PIE-B1003 `query_shape_not_admitted`.
- On MySQL a `Bool` field stands beside a computed `Bool`, such as `qty > 5`, and a `VARBINARY` beside a longer one or a
  `BLOB`. Both were PIE-B1002 `set_column_storage_mismatch`.
- PIE-S2343 for two enums that have one name says which modules they are from: `` `status` is Status of
  orders.pietto in operand 1, and `status` is Status of returns.pietto in operand 2``.

A MySQL project that checks a `BIGINT UNSIGNED` in several operands now
guards the check only where the operand has a filter. Previously one
filtered operand could give the others an empty `CASE WHEN` or `IF` condition
and MySQL refused the SQL with error 1064. Previously valid SQL is unchanged.
