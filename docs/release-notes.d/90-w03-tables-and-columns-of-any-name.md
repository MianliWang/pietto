### Tables and columns of any name

- `pietto contract draft --module` drafts a table `"User"` and a column `"Unit Price"`.
  Before, one such name refused the whole module with `draft_relation_conflict`. The
  module has a Pietto name for each, `source user` and the field `unit_price`, the
  contract has the exact name, and the SQL reads that:

  ```text
  shape User:
      id: Int
      unit_price: Decimal(10, 2)

  source user: User = postgres.table("app.User")
  ```

- The review lists each such name with the new detail `source_name_mapped`. A name
  that is a Pietto name stays, two tables of one name in two schemas become `orders`
  and `orders_2`, and a table `date` has the shape `DateRow`:
  [the rules](../spec/contract-snapshot-v1.md#names-of-a-new-module).
- `--replace NAME`, the editor's quick fix and the report of `pietto package update`
  keep the column that the entry gives each field, whether you or a draft chose it.
  Before, they looked for a column of the field's name, and lost or moved the others.
  A field whose column is gone is left out, also when another column has the field's
  name by now. This also holds if the old relation name or namespace is
  missing or invalid for the target. If the connector changes to another table,
  the draft looks up a field by name when its old column is missing there.
- A MySQL database, table or column name cannot end in ASCII whitespace
  (U+0009 through U+000D or U+0020). A tab inside the name or a final
  non-breaking space is valid. Previously only a final ordinary space was
  caught. A tab at the end of an old table or database name could let
  `--replace` or an editor switch a field to another column. Single-file
  `check` and project SQL emission now reject these endings too.
- A field that you add to a shape under such a name, as `order_date` for `Order Date`,
  finds its column where no other column would get that name:
  [the column of a field](../spec/contract-snapshot-v1.md#the-column-of-a-field).
- When two fields name one column with the same spelling, the draft looks up
  each by its own name, even if one has since left the shape. A missing or
  invalid field name cannot displace a mapping. A field for which the contract
  names two columns is left out. The review identifies which field takes
  priority before type checking and counts omitted names in long lists. Before, two
  fields whose names differ only in letter case got one column on MySQL, DuckDB and
  SQLite, and no command read that contract.
- Two foreign keys that join the same columns are one relationship in the module. A
  SQLite key may name its parent in other letters, or without the columns.
- `pietto import` with `--project` and `--from` declares such a table too, with each
  column that has a type of Pietto.
- `draft_relation_conflict` is left for a connector that names two tables, and for two
  DuckDB tables of one name. A MySQL table with `.`, `/` or `\` in its name and a
  SQLite table with a `.` in its name have no source; the review says so
  (`source_identifier_unrepresentable`). SQL for valid identifiers is unchanged.
