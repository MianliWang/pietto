### Compare two types on MySQL without wrong rows

In a single file, a comparison of two types could silently give wrong rows on
MySQL 8.4, at default settings. MySQL rounded the value of one side to the type
of the other to look it up in an index, and then did not test it again: a row
with an `Int` 2 matched a `Decimal` 1.5, and one of `2024-02-01` matched a
`Timestamp` of `2024-01-31 23:59:59.5`. MySQL makes such an index itself for a
grouped, limited or otherwise stored table of a query, so tables without an
index were affected too.

SQL that an earlier version emitted for MySQL from a single file could do so
where it compares, in a WHERE, a JOIN `on`, a relationship, an `any(...)`, a
SELECT item or anywhere else:

| Operands | Tests | What could happen |
|---|---|---|
| `Int` and `Decimal`, two `Decimal` fields of different `p` and `s`, `Date` and `Timestamp`, or two `Timestamp` columns that keep different digits of a second | `==`, `in` with one option, a chain with one value as both bounds, and `not` of a `!=` or of a `not in` with one option | rows that do not match; a row that is missing under `not any(...)`, or joined to a wrong partner by an outer JOIN |
| two numbers as above, in a JOIN or an `any(...)` | also `same_value` | the same, where one number has more digits than the other side's type: `25000000000` matched `9999999999.99` |
| `Int`, `Decimal` or a `Float` that a table computes from them, such as `amount = cents * 0.01`, and a `Float` field | every test | rows that do not match and missing rows, for whole numbers beyond 9007199254740992 and for a number of more than 15 digits |
| a `Float` that a table computes from `Int` and `Decimal` values, and an `Int` | as in the first row | the same as there |
| an `Any` field and any of these types, or another `Any` field | as for the types that the two columns store | the same as for those types |

Emit the SQL of such a query again and run it in place of the old one, and
check results that you took from the old one. Dropping an index does not
repair the old SQL. PostgreSQL, SQLite and DuckDB SQL was right, and so was the
SQL of projects, which refused a comparison of two types on MySQL. This release
opens some of them there, in forms that lose no test.

The new SQL carries a second test that MySQL cannot drop, such as
``a = b AND a <= b AND a >= b`` for two numbers,
``a = b AND CAST(a AS DATETIME(6)) = b`` for a `Date` beside a `Timestamp` and
``a = b AND COALESCE(a = b)`` for an `Any`, with ``(a = b) + 0`` in place of the
COALESCE beside a LEFT, RIGHT or FULL JOIN. It still uses the index. A number
beside a `Float` is now written `CAST(a AS DOUBLE)`, so MySQL no longer uses an
index of `a` there; one of the `Float` column still helps. Any other comparison
of two types keeps its SQL, but for the literals below, and so does one that MySQL never
answers from an index, such as the condition of `1 if a == b else 0`, unless a `Float` is in it. A
`nullif` is such a comparison too: `nullif(cents * 0.01, ratio)` with a `Float` field
`ratio` now reads its first value as a DOUBLE and gives one, as in PostgreSQL. A number
literal below 0.0001 or from 10000000000000000.0 on beside an `Int`, a `Decimal` or an
`Any` is now written in digits: MySQL reads `1e-07` as a DOUBLE and `0.0000001` as a
DECIMAL. A second test makes a statement longer: one that was close to the limit of
100,000 expression nodes can now be refused with PIE-B1000.

Two cases need a change on your side. Declare a field `Float`, not `Any`, where
its column stores a DOUBLE and you compare it with an `Int` or a `Decimal`; the
SQL cannot protect it otherwise. And run SQL that compares two `TIMESTAMP`
columns in a session with `time_zone = '+00:00'`: MySQL compares them as local
times, so the hour that a zone repeats at the end of daylight saving time gives
rows that depend on the index. Details:
[comparisons of two types on MySQL](../language.md#mysql-comparisons-of-two-types).
