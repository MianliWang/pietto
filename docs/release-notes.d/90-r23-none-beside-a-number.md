### `None` beside another value leaves that value as it is

In SQL for PostgreSQL and MySQL, some forms of `None` changed the value beside them.

`abs(None)` was written `ABS(NULL)`, which both databases compute in binary64. In
`coalesce(abs(None), price)` and `price if paid else abs(None)` the `Decimal` price then
became a binary64 too, which keeps 15 digits, and MySQL could show a zero as `-0.0` and
give it a group of its own. The SQL is now `ABS(CAST(NULL AS DECIMAL))`, and
`abs(CAST(NULL AS numeric))` on PostgreSQL, in projects and single files.

MySQL gives `nullif(None, x)` the type of its first value, and a bare `NULL` has none. It
computed `coalesce(abs(nullif(None, 1)), id)` in binary64, so that the id 9007199254740993
became 9007199254740992, and `mysql_rows` refused `nullif(None, x)` as a result column
(`result_metadata_mismatch`). The `None` now has a cast to the type of `x`, and in a single file also
as the first argument of `lower`, `upper`, `trim`, `replace`, `substr` and `lpad`.

In a single file for MySQL, a table or query can select a column that is always `None`. Where
MySQL stores that relation, as one with a `limit`, it gave the column a type of its own, for
`k = None if paid else None` a text. A query that read `coalesce(k, id)` then got the ids as
texts, `coalesce(k, id) == 9007199254740993` also found the id 9007199254740992, and
`coalesce(k, at) == "2024-01-01 10:00:00"` did not find that `Timestamp`. For `k = None`,
`coalesce(k, at)` lost the fraction of a second, and `add_months(coalesce(k, at), 1)` the time
of day. A value that reads such a column beside another one now reads `NULL` itself, and has
the type of the other one, as has what is computed from it, also in a later query:
`add_months(coalesce(k, at), 1)` is a `Timestamp`, `coalesce(k, n) / 2` of an `Int` drops the
fraction, as `n / 2` does, and `coalesce(k, price) / 3` of a `Decimal` has the 12 decimal places
of `price / 3`. MySQL SQL now
takes `Decimal(coalesce(k, n), 12, 2)`, `Float(coalesce(k, n))` and `Text(coalesce(k, n))`, and
refuses (`PIE-B1000`) what it also refuses without `k`: a `Decimal(value, precision, scale)` that
would round, a product of more than 30 decimal places, and a `Float` remainder. The same holds
for `-None` and `None + None`, which MySQL computes in binary64. A column that is `abs(None)` is a
`Decimal` of unknown digits instead, and arithmetic beside it keeps MySQL's own decimal places.

| SQL of | Before | Now |
| --- | --- | --- |
| `abs(None)` on PostgreSQL | `abs(NULL)` | `abs(CAST(NULL AS numeric))`, in a project `pg_catalog.numeric` |
| `abs(None)` on MySQL | `ABS(NULL)` | `ABS(CAST(NULL AS DECIMAL))` |
| `nullif(None, 1)` on MySQL | `NULLIF(NULL, 1)` | `NULLIF(CAST(NULL AS SIGNED), 1)`; `DECIMAL`, `DOUBLE` or `CHAR` for a `Decimal`, a `Float`, and a `Text` or an enum |
| `concat(None, None)` in a single file for MySQL | `CONCAT(NULL, NULL)` | the first `NULL` is a `CAST(NULL AS CHAR CHARACTER SET utf8mb4)` with its `COLLATE` |
| `emit-sql FILE --dialect mysql`, `coalesce(k, id)` of a column `k` that is always `None` | `` COALESCE(`k`, `id`) `` | `` COALESCE(NULL, `id`) `` |
| the same, `lo <= n <= k` | `` `n` BETWEEN lo AND `k` ``, which compares in binary64 | `` (`n` >= lo) AND NULL `` |
