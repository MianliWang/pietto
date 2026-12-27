### `nullif` of a computed number beside a Decimal field on MySQL

In a single file, `nullif(-2, price) is None` was true for every row on MySQL, and `is not None` for
none, where `price` is a `Decimal` field: MySQL 8.4 takes a first value that it computes once, such as `-2`
or `len("ab")`, for NULL there. Projects were right, and so was a single file beside an `Int` or a
`Float` field.

| | SQL of `where nullif(-2, price) is None` | Rows |
| --- | --- | --- |
| Before | ``WHERE NULLIF((-2), `price`) IS NULL`` | every row |
| After | ``WHERE (COALESCE(NULLIF((-2), `price`)) + 0.0) IS NULL`` | those with a price of -2 |

Other places of such a `nullif` have the `COALESCE` too, which is the same value. The `+ 0.0`
behind it makes a `DECIMAL` of an `Int` ([why](90-r41-mysql-filters-beside-joins.md#mysql-computes-no-decimal-as-an-integer)).
