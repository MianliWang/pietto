### `Date` and `Timestamp` beside text literals in PostgreSQL and MySQL projects

`emit-sql --project` and `compile_query` now emit the comparisons of a `Date` or
a `Timestamp` that single files already emitted. Before, they were refused with
PIE-B1003.

- A `Text` literal beside a `Date` or a `Timestamp` is
  [read as the value it spells](../language.md#date-and-timestamp-literals), in
  `==`, `!=`, `<`, `<=`, `>`, `>=`, an inclusive chain, an `in` or `not in` list
  and `same_value`, in every clause that admits the test. For
  `shipped >= "2024-03-01"` the SQL casts the literal to `pg_catalog.date` on
  PostgreSQL and to `DATE` on MySQL.
- `in` and `not in` take a `Date` value, over a list (`shipped in (due, paid)`)
  and over the one column of a relation (`shipped in holidays`).
- The literal writes its value in full: `"2024-03-01"`, or
  `"2024-03-01 12:30:00"` with up to six fractional digits. Any other text stays
  refused, as do a date alone beside a `Timestamp` and a `let` name bound to a
  literal, each with the code it had. The JSON `suggestion` of the three refusals
  `comparison_types_not_admitted`, `between_types_not_admitted` and
  `membership_types_not_admitted` now says how to write the literal, and for
  a literal tested against a relation (`"2024-03-01" in days`) names the
  `where any(...)` that emits.
- A `Date` compares with a `Timestamp` as the midnight that begins it.
- MySQL SQL of a project writes a `Date` beside a `Timestamp` as
  `CAST(... AS DATETIME(6))`: from an index on the `Date`, also one that MySQL
  makes itself on a stored table of a query, it would round a `Timestamp` from
  23:59:59.5 on to the next day and drop the test. Such a test uses no index on
  the `Date` column. Single files, whose SQL had this fault, now write a second
  test: see
  [comparisons of two types on MySQL](../language.md#mysql-comparisons-of-two-types).
- Under the bind-safe literal policy the slot of such a literal stays `Text`. A
  bound value that does not spell a date or a timestamp is refused with PIE-R1004
  `slot_value_out_of_range` before the statement runs.
- Recovery on MySQL refuses these queries, as it refuses every form that `0.1.11`
  refused.
