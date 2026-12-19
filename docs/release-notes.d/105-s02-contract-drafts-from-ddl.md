### Draft contracts from schema dumps with keys and options

`pietto-import draft ddl` read only a `CREATE TABLE` of plain columns. A
key, a default or `ENGINE=InnoDB` refused the whole table. On three
held-out repositories it returned a draft for 74 of 415 tables.

The draft now keeps the declared columns and lists every other part under
`relation.unread`: table and column constraints, defaults, storage options,
`PARTITION BY` and `IF NOT EXISTS`. A primary key or a PostgreSQL `SERIAL`
type sets `nullable: false` on PostgreSQL and MySQL. It leaves
`nullable: null` on SQLite. MySQL `VARCHAR(n)`, `DOUBLE` and integer
display widths get a storage suggestion.

The same 415 tables now return 179 drafts, with a storage suggestion for
1,021 of 1,904 listed columns. The other 236 tables are partitions and
inheritance children without columns of their own, and two statements
that the SQL parser refuses. A type without a storage kind keeps
`suggestion: null`. Generated and identity columns, `AS SELECT`, `LIKE`,
`INHERITS` and `PARTITION OF` stay refused. See the
[draft guide](../../tools/pietto-review/DRAFT.md#ddl-parts-the-draft-reads-past).
