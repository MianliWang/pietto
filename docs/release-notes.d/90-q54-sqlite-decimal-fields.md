### `Decimal` fields in SQLite projects

A SQLite project now takes `Decimal(p, s)` fields of at most 18 digits. SQLite
has no exact decimal type, so the emission contract says how the file keeps the
values, as a new storage kind of the column:

| Storage kind | How the file keeps 12.30 of a `Decimal(12, 2)` |
| --- | --- |
| `sqlite_decimal_integer` | the integer 1230 |
| `sqlite_decimal_text` | the text `12.30`, always with two decimal places |
| `sqlite_decimal_real` | the binary64 nearest to 12.3, for at most 15 digits |

```pietto
shape Line:
    id: Int
    region: Text
    price: Decimal(12, 2)
    rate: Decimal(5, 4)

source lines: Line = sqlite.table("lines")

query totals:
    from lines
    where price >= 9.99
    group by region
    select:
        region
        total = sum(price * rate)
        top = max(price)
    order by total desc
```

`+`, `-`, `*`, a sign, `abs`, `sign`, comparisons, `in`, conditionals, `min`,
`max`, `sum`, windows, JOINs and grouping of these fields are exact, or the
statement fails. The SQL computes on the value times 10^s as a 64-bit integer
and never in binary floating point. A `sum` that is a result is exact far past
64 bits, also beside a window or a `qualify` and through a later query that shows
it, and so is one that an `order by` sorts by or a `having` compares with another
output or with a number without a sign. A total that more arithmetic, any other
`having`, a `qualify`, a window key or a test or key of a later query reads fails
with `decimal_overflow` past 9,223,372,036,854,775,807 of these units, and so does an
`order by` key after grouping beside a window, or beside a `qualify` that is more than
one comparison of a selected window.

A result column is the exact decimal text, and `sqlite_file` returns
`decimal.Decimal` values in an Arrow `decimal128` column. Before the statement
runs, the route tests every stored value of the columns that it reads, and the
SQL of `emit-sql --project --dialect sqlite --kind check` makes the same test:
a text in another form, or a `REAL` that is nearest to no value with that many
places, is a violation and not a rounded number. See [`Decimal` values](../spec/sqlite-project-v1.md#decimal-values).

A `Decimal` header parameter and a `Decimal` in a SQLite single file stay refused.

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql --project --dialect sqlite`, a `Decimal(p, s)` field with `p` at most 18 | BLOCKED PIE-B1003 `field_type_not_admitted` | VERIFIED |
| The same, a field of more digits or a bare `Decimal` that the query reads | BLOCKED PIE-B1003 `field_type_not_admitted` | the same |
| The same, a computed `Decimal` with more than 18 decimal places, or a `Decimal(x, p, s)` that drops places of `x` | could not arise | BLOCKED PIE-B1002 `decimal_scale_limit_exceeded`; for the last one PIE-S2104 where `check` knows the digits of `x` |
| The emission contract of a SQLite project | storage kinds of `Int`, `Float`, `Bool`, text, calendar and UUID columns | also the three above, each with a `decimal` domain |
| `sqlite_file`, a stored value that the contract's storage or domain does not allow | could not arise for a `Decimal` | PIE-R2007 `source_value_out_of_range` |
| `sqlite_file`, a computed `Decimal` past 64-bit units | could not arise | PIE-R3003 `decimal_overflow` |
