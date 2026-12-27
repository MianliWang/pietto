### PostgreSQL SQL converts a value only where that changes something

Three conversions that changed no answer are gone from PostgreSQL SQL. Each cost time, and
the last one kept the server from using an index.

- **A computed `Decimal` that no result shows has no `CAST`.** PostgreSQL computes a `+`,
  `-`, `*`, `/`, `round`, `sum` or conditional of `Decimal` values exactly, so the `CAST`
  of one that fits its type only names the type. The SQL has it at the results of the
  statement and where a value may need more than 38 digits, whose failure it is. In
  `revenue = l_extendedprice * (1 - l_discount)`, read by `sum(revenue)` in a later query,
  it ran for each row:

  ```sql
  "l_extendedprice" * (1 - "l_discount") AS "revenue"
  ```

  See [Decimal results](../language.md#decimal-conversions).
- **`year`, `month`, `day`, `hour`, `minute`, `quarter`, `weekday`, `day_of_year`,
  `iso_year` and `iso_week` are written with `date_part`**,
  `CAST(date_part('year', x) AS bigint)`, which computes a whole field exactly and in about
  half the time of `EXTRACT`. `second` and `microsecond` keep `EXTRACT`.
- **A `Text` literal or parameter beside a column of a project has no `COLLATE "C"`** in a
  `==`, `!=`, `in` or `not in`, and in a range where the contract declares `C`, `POSIX`,
  `ucs_basic` or `pg_c_utf8` for the column. PostgreSQL uses an index only for a comparison
  under the index's own collation, so `where status == "paid"` read the whole table where
  the column had the collation of its database. A single file never had that `COLLATE`.

On PostgreSQL 18.7, a revenue report by nation and year over 2,400,000 TPC-H order lines
takes 3.6 s in place of 4.7, and `==` on an indexed column of 1,000,000 rows 0.2 ms in place
of 86.

**The rows, the names and the types of a result do not change**, but for one failure: the
year of `infinity`, which is no Pietto `Date` or `Timestamp`, fails with SQLSTATE 22003 in
place of 0A000. In project JSON an operation without its `CAST` has no
`decimal` range. A single file trusts the types that it declares:

- over a column that holds more decimal places than its `Decimal(p, s)` says, a later `sum`
  adds the products as they are and rounds once;
- the column of a `Decimal` field must be `numeric`, as [PostgreSQL computes with the
  column's own type](../language.md#decimal-conversions). With `r = a + b` in one query,
  `avg(r)` in the next can now fail with 22003 over `integer` columns. Over
  `double precision` ones `round(r, 1)` can fail with 42883, and `r * r` can lose digits
  without a failure. Declare such fields `Int` and `Float`.

The SQL of MySQL, DuckDB and SQLite is the same as before.
