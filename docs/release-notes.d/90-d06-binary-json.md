### Project sources can return binary fields and JSON documents

Read `Bytes` on PostgreSQL, MySQL, DuckDB and SQLite. Test for SQL NULL
or compare byte fields for equality and inequality, including empty values
and embedded zero bytes. PostgreSQL, MySQL and DuckDB also support direct
`Json` reads and SQL null tests. The result carries the database's JSON
text. JSON `null` remains a present value.

Invalid storage declarations now list the new storage choices. The SQLite
single-file diagnostic for unsupported types identifies the field or
expression and its type. Error codes and source locations stay the same.

See the [project storage contracts](../project-package.md) for the
corresponding representations.
