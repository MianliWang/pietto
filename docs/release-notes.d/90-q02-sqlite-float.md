### `Float` arithmetic, `sum` and `avg` in SQLite projects

SQLite project SQL now has `+`, `-`, `*` and `/` of two `Float` values, a
parameter among them, in `select` and `where`, and `sum` and `avg` of a `Float`
field or of `+`, `-` and `*` of `Float` fields and literals. As a window, both
take a field and the whole partition or a frame from `unbounded preceding` to
`current row`:

```pietto
shape Order:
    id: Int
    region: Text
    price: Float
    rate: Float

source orders: Order = sqlite.table("orders")

query totals(tax: Float):
    from orders
    where price * rate > tax
    group by region
    select:
        region
        paid = sum(price * rate)
        mean = avg(price)
    having paid > 0.0
```

SQLite itself returns an infinity past the finite range, zero for an underflow
and NULL for a zero divisor. The SQL checks each result, and the statement
fails there, as it does on PostgreSQL
([checked `Float` results](../spec/sqlite-project-v1.md#checked-float-results)).
`1.0 / x if x != 0.0 else None` never fails with a zero divisor, and neither
does `x != 0.0 and 1.0 / x > 0.5` or `0.5 <= x <= 1.0 / x` as a value. The
parts of a `where` have no fixed order:
`where ok and 1.0 / x > 0.5` can fail on a row that `ok` drops once an index
holds `x`. Put the guard inside the part, as in
`where (1.0 / x > 0.5 if ok else False)`.

On the `sqlite_file` route such a failure is `PIE-R3003` with the detail
`float_overflow`, `float_underflow` or `float_division_by_zero`, the words of
the other routes. Anywhere else SQLite reports
`bad JSON path: 'Pietto Float overflow'`,
`'Pietto Float underflow'` or `'Pietto Float division by zero'`.

SQLite adds with compensated summation, so a sum or an average can differ from
PostgreSQL's in its last bits, or more where values cancel. PostgreSQL also
fails an `avg` where the sum of the squared distances from the mean leaves the
finite range, and SQLite gives the average.

The checks repeat an operand, and each repeat of a parameter, each byte and
each level counts toward the limits of the emission contract. A chain of more
than 80 to 90 additions, or of more than 50 to 60 multiplications, is BLOCKED
with PIE-B1007. `parameters[].reads` of the project JSON lists each repeat.

Still refused: an operation of an `Int` and a `Float` (in `select` and `where`
write `Float(n)`; an aggregate argument takes no conversion, so
`sum(price * qty)` needs a `Float` `qty`), a `Float` `%`, a `Float` `sum` or
`avg` over a moving frame, `stddev`, `variance`, and the `median` and
`quantile` of a `Float`. The suggestions of
`expression_not_admitted`, `aggregate_not_admitted` and
`window_not_admitted` name the new forms.

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql --project`, SQLite, a `Float` `+`, `-`, `*` or `/` | BLOCKED PIE-B1003 `expression_not_admitted` | VERIFIED, checked |
| `emit-sql --project`, SQLite, `sum` or `avg` of a `Float` | BLOCKED PIE-B1003 `aggregate_not_admitted` | VERIFIED, checked |
| The same as a window over a growing frame | BLOCKED PIE-B1003 `window_not_admitted` | VERIFIED, checked |
| Project JSON `ranges` of SQLite SQL | no role `guard` | role `guard` on the text of a check, as in DuckDB SQL |
| `failure.detail` of `sqlite_file` for a `Float` result that is not finite | no such statement | `float_overflow`, `float_underflow` or `float_division_by_zero` |
