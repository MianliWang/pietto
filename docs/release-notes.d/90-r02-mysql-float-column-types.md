### Read every computed `Float` column as the type that MySQL gives it

A `Float` that a table of a single file computes from `Int` and `Decimal` values is a
`DECIMAL` for MySQL, and one computed from a `Float` field is a `DOUBLE`. The MySQL SQL
of this release depends on it: a number beside a `DOUBLE` is cast in a
[comparison](../language.md#mysql-comparisons-of-two-types), and a
[`Float` key](../language.md#mysql-float-keys) that is a `DOUBLE` is written `x + 0e0`.
Both now also hold for columns that MySQL makes a `DOUBLE` although every number
in them is a `DECIMAL`. With `half = age * 0.5` these are

- a `sum`, `avg`, `stddev`, `pstdev`, `variance` or `pvariance`, such as
  `pvariance(half)`;
- arithmetic on `None`, such as `half + None`, and a `coalesce` or conditional with it;
- a number computed with a literal below 0.0001 or from 10000000000000000.0 on, such
  as `age * 0.00001`, and a `lag` or `lead` whose default is one, such as
  `lag(half, 1, 0.00001)`.

A `min` or `max` of `half` and `nullif(0.5, ratio)` stay a `DECIMAL`. Before, a
comparison of such a column with an `Int` beyond 9007199254740992 could lose or add
rows, and as a key it could show `-0.0` and `0.0` as two values.

An `any(...)` also casts such a `DECIMAL` where an `==` or `!=` computes it in place, or
an `in` or `not in` of one value: `any(r.cents * 0.01 == u.price for r in t)` is written
with `CAST((r.cents * 0.01) AS DOUBLE)`. MySQL stores the rows of `t` by that value and,
beyond 9007199254740992, could miss one that the `DOUBLE` of `u` equals. A `!=` needs it
because MySQL reads `not (a != b)` as `a = b`.

Projects, whose `Float` columns are all `DOUBLE`, and the other targets keep their SQL.
