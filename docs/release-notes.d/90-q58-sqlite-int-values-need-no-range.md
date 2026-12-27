### `Int` arithmetic and sums on SQLite need no declared range

A SQLite project now takes `Int` arithmetic, window sums and `sum` over any
`Int`. Before, the emission contract had to declare an `int_range` that kept
every result inside signed 64 bits, or the query was BLOCKED. `/` and `%` of
`Int` values work without a range too, in projects and in single files:

```pietto
shape Order:
    id: Int
    amount: Int
    quantity: Int
    refund: Int

source orders: Order = sqlite.table("orders")

query totals(fee: Int):
    from orders
    select:
        id
        net = amount - refund + fee
        rest = amount % quantity
        running = sum(refund) window(order by id)
```

A result is exact, or the statement fails, as on PostgreSQL. SQLite itself turns
an `Int` result outside signed 64 bits into a `REAL`, gives NULL for a zero
divisor, and fails a sum on a partial sum although the total fits. So the SQL
tests [each result](../spec/sqlite-project-v1.md#checked-int-results) and adds the
high and the low 32 bits of a [`sum`](../spec/sqlite-project-v1.md#aggregate-inputs-and-integer-sums)
apart. `/` truncates toward zero and `%` has the sign of the dividend, as on the
other targets. To get `None` for a zero divisor, write
`amount % quantity if quantity != 0 else None`.

A declared `int_range` still pays in a project: where it proves that nothing can fail, the SQL
is the bare operation or `SUM(x)`, with the bytes that it had. Over 500,000 rows
in memory a running window sum with a proof took about half the time of one
without.

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql --project --dialect sqlite`, `Int` arithmetic whose range is not proved | BLOCKED PIE-B1004 `int_arithmetic_range_proof_missing` | VERIFIED, checked |
| The same, `Int` arithmetic that reads a parameter | BLOCKED PIE-B1003 `expression_not_admitted` | VERIFIED, checked |
| The same, `sum` of an `Int` whose partial sums are not proved | BLOCKED PIE-B1004 `sum_range_proof_missing` | VERIFIED, exact in any order of the rows |
| The same, a window `sum` of an `Int` over a moving frame | BLOCKED PIE-B1003 `window_sum_frame_not_admitted` without a bound on a `rows` frame | VERIFIED, exact |
| `emit-sql FILE --dialect sqlite`, `/` and `%` of two `Int` values | PIE-B1000 | emitted, checked |
| [Data rules](../language.md#the-sql-of-data-rules) on SQLite with a computed `Int` that no range bounds, or with a `sum` of one | refused | SQL |
| `sqlite_file`, a zero divisor of an `Int` `/` or `%` | could not arise | PIE-R3003 `int_division_by_zero` |
| `sqlite_file`, an `Int` operation outside signed 64 bits | only `abs` and `sum` could fail | PIE-R3003 `int_overflow` |
| Detail word `int_arithmetic_range_proof_missing` | SQLite projects | gone |
| Suggestions of `expression_not_admitted` and `window_sum_frame_not_admitted` on SQLite | named range-proved arithmetic and SQLite's sliding sums | name what is still refused |

A window `sum` of a `Float` over a moving frame stays refused, and so do the
[other exclusions](../spec/sqlite-project-v1.md#admission) of SQLite projects.
