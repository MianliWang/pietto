### Header parameters stand wherever a literal can

A query header parameter now stands wherever a literal of its type can: in
LIMIT, `same_value`, function and aggregate arguments, window frame offsets,
window keys, `in` lists and grouped SELECT items.

```pietto
query latest(n: Int, back: Int, status: Text | None):
    from orders
    where same_value(note, status)
    select:
        id
        moving = sum(amount) window(order by id rows back preceding)
    order by:
        id desc
    limit n
```

- `check` refused each of those positions with PIE-S2355. That code is left for
  a GROUP BY key that names the parameter and an ORDER BY key that reads no
  field. Any other position gives the diagnostic that its literal gives.
- A count, that is LIMIT, a frame offset or an index of `substr`, takes a
  parameter declared `Int`, not `Int | None` (PIE-S2358). A binding outside the
  count's interval is refused before any statement runs. The emission document
  lists that check in `binding_obligations`
  ([kinds and subjects](../spec/project-cli-json-v2.md)).
- On MySQL, `Decimal`, `Date`, `Timestamp` and `UUID` parameters stand wherever
  a literal of theirs does. They stood in two positions, and `UUID` in none.
- On MySQL, each form of a `sum` of an `Int` takes a header parameter where it
  takes a literal: in WHERE, HAVING, LIMIT and a JOIN's `on`, and in the test
  and the argument of the `sum` itself, as in `sum(qty * factor)`. The guard of
  the sum writes its operands three times, so such a read has three `?`.
- On MySQL, the WHERE of a query with a `Float` operation such as `x * 2.0`
  takes a header parameter where it takes a literal.
- A query can order by the name of an output that a parameter computes, as in
  `select id, fee = amount + step` with `order by fee, id`.
- A `Date` parameter stands in an `in` list on PostgreSQL, MySQL and DuckDB.
- On MySQL, a column of a set operation whose width a parameter gives is
  refused with PIE-B1003 `set_column_parameter_width_not_admitted`. The detail
  was `set_column_storage_mismatch` with PIE-B1002.
- R2 on MySQL refuses a query with a parameter in a type or position that
  `0.1.11` refused (`recovery_form_not_admitted`).
- An argument that a call writes several times can read a let with `capture`
  lines whose body holds a parameter or a bind-safe literal, as in
  `starts_with(note, scalar latest.note)`. Both were refused with the internal
  code PIE-B1008.
- On MySQL, a query whose one item is the `sum` of a `Decimal` field can declare
  a header parameter that it does not read.
- Nested calls that write an argument several times, such as `round` in
  `round` on PostgreSQL, are counted before the SQL is written. Too many are
  refused with PIE-B1007; they took memory and time without a bound.
- SQLite refuses `date_of(None)`, `hour(None)` and `minute(None)` with
  PIE-B1003 `expression_not_admitted`; the compiler panicked. DuckDB
  reads `concat(note, None)` as a `Text` NULL; the read of the result failed.

A few positions still need the written literal; each names its reason:
[Where a parameter cannot stand](../language.md#where-a-parameter-cannot-stand).
