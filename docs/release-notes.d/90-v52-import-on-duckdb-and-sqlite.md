### `pietto import convert` on DuckDB and SQLite (alpha)

The rules that read [whole reports](../import.md#see-what-converts) hold on DuckDB and SQLite too,
with the [forms that only these two have](../import.md#duckdb-and-sqlite).

- DuckDB divides every two numbers in binary floating point, so `price / qty` becomes
  `Float(price) / Float(qty)` and shows the same digits. `a // b` of two integers becomes `a / b`,
  and `round` and a cast to a decimal type convert where DuckDB computes in decimal too.
- On SQLite the importer reads `date('1994-01-01', '+3 months')` with SQLite's own calendar,
  `strftime('%Y', d)`, a `LIKE` that takes `a` and `A` for one letter, `active = 1` on a `Bool`, and a
  table without `main.` before it.
- Amounts that a SQLite file keeps as real numbers convert everywhere. SQLite rounds each step
  and Pietto computes exactly; `review.json` names each such place as `binary64_arithmetic`. SQL
  that reads an amount kept as an integer or as text is refused with `sql_type_unrepresentable`,
  because it sees `1230` and not `12.30`.
- SQLite computes `0.06 + 0.01` as 0.06999999999999999, so a filter up to it leaves out the rows at
  0.07. `convert` refuses such a constant and says so, also as `0.21 / 3` or inside an `abs` or a
  `coalesce`, beside a `Float` column too. It also refuses a quotient that is an integer one in some
  rows, such as `CASE WHEN tax > 0 THEN tax ELSE 1 END / 2`.
- On every target a `Decimal` beside a `Float` converts, as `Float(x)`, and so does the quotient of two
  `Float` numbers. On MySQL, DuckDB and SQLite the importer no longer tells the cases of a
  column's name apart: `P_SIZE` finds the field `p_size`.
- A contract of DuckDB or SQLite does not show how the table compares its texts, so `review.json` has the premise
  `text_collation` for each text column that the SQL reads there. It names the `COLLATE NOCASE` that a schema
  dump of `--from` declares.
