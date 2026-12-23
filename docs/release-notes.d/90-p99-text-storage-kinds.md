### Name `varchar`, `char(n)` and MySQL `TEXT` columns in an emission contract

A `Text` field's column had two storages: `pg_text` on PostgreSQL and
`my_varchar` on MySQL. A contract could not name any other text column, and the
standard TPC-H tables have 29 such columns out of 61 on PostgreSQL and 16 on
MySQL. Project `emit-sql`, `pietto.execution`, saved bundles and
`export-cube` now take four more:

| `storage` | Column |
| --- | --- |
| `{"kind": "pg_varchar", "length": n}` | PostgreSQL `varchar(n)`, or `varchar` with `"length": null` |
| `{"kind": "pg_char", "length": n}` | PostgreSQL `char(n)` |
| `{"kind": "my_char", "length": n}` | MySQL `CHAR(n)` |
| `{"kind": "my_text", "length": n}` | MySQL `TINYTEXT` (255), `TEXT` (65535), `MEDIUMTEXT` (16777215) or `LONGTEXT` (4294967295) |

`max_characters` is at most the `length`, and the encoding, collation and
padding are the target's, as for the storages before. A result column over any
of them reports the storage of the target's text values: `pg_text`,
`my_varchar` or `my_utf8mb4_text`. The
[storage table](../project-package.md#text-storages) has the details.
`pietto contract draft` and `check` read these columns too.

The value of a `char(n)` column is its text without the trailing spaces, on
both targets:

- PostgreSQL ignores those spaces in `c = 'ab '` and keeps them in a result, so
  the SQL reads the column as `CAST(c AS pg_catalog.text)` everywhere. `where
  c_mktsegment == "BUILDING"` finds the rows that the same SQL by hand finds,
  and the result is `BUILDING` without padding. An index on the column does
  not serve such a read; one on `(c::text)` does. A `varchar` column is read as
  it is and keeps the use of its index. The cast hides the column's type, so
  both routes look it up in the catalog and refuse a `pg_char` field over
  another type with `PIE-R2007` (`source_column_type_mismatch`).
- MySQL gives a `CHAR` value without the spaces. In an index on such a column
  it also looks up `ab ` as `ab`, and `ab c` too in an index on the first three
  characters. Then a range up to one of them loses the rows that hold `ab` and a
  tab, and `SELECT MIN(id) ... WHERE c = 'ab '` gives the `id` of an `ab` row,
  where no row matches (both measured on MySQL 8.4.12). Where a source of the
  statement has a `CHAR` field, Pietto therefore writes `<`, `<=`, `>` and `>=`
  over a cast of each `Text` column, a `VARCHAR` one included, unless the other
  side is a literal whose characters all sort after the space (U+0020), and the
  argument of a filtered `min` or `max` without `group by` inside a `COALESCE`.
  These use no index range; a shape without the `CHAR` column keeps it.

The six new `ranges` roles are the `syntax` roles `char_text_open` and
`char_text_close`, `char_range_open` and `char_range_close`, and
`aggregate_argument_coalesce_open` and `aggregate_argument_coalesce_close`. No
statement over the earlier storages changes.

Compatibility:

- The message of `emission_contract_schema` for an unknown storage kind ends
  with the four new names.
- `postgres_adbc` now checks the type of each `Text` result column as
  `postgres_rows` always did. A `varchar` column declared `pg_text` used to run
  there and is refused with `PIE-R3005` (`result_metadata_mismatch`); name its own
  storage.
- A PostgreSQL `char(n)` column declared `pg_text` is refused on both routes
  with `PIE-R2007` (`source_column_type_mismatch`), also where the query only
  filters on it: `c like "%b"` compared the padded value there and lost rows.
  Declare it `pg_char`.
- The suggestion of a project's `PIE-B1002`
  `contract_storage_mismatch` now says what the contract's field
  takes, with the lengths of the target's `Text` storages. It said that a change
  of the contract does not help.
