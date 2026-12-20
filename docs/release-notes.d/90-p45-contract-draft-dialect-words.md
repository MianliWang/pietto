### Refuse a column word that the named dialect lacks in a contract draft

`pietto-import draft ddl` kept nothing of some column words when the file
was drafted under a dialect that lacks them: `AUTO_INCREMENT` as `postgres`
or `sqlite`, `AUTOINCREMENT`, `ASC` or `DESC` as `postgres` or `mysql`, a
bare `IDENTITY` or `GENERATED` as any of the three, and a bare `ON UPDATE`,
`AS` or `SRID` where the dialect has no such clause. The draft looked
complete, but `relation.unread` did not list the word. PostgreSQL 18.6 and
MySQL 8.4.12 reject every such statement, and SQLite 3.53.1 rejects it or
takes the word into the type name.

The draft now returns `draft_ddl` for these statements, and for
`CREATE OR ALTER TABLE` and `CREATE ALGORITHM = ... TABLE`, whose extra words
were dropped in the same way. Text after an `END` that follows the table was
not read; it is now `sql_syntax`, also in the inventory. A dialect's own
use of a word, such as MySQL `AUTO_INCREMENT`, SQLite `AUTOINCREMENT` and
`ON UPDATE` in a foreign key, and a name, string or comment that spells
one, are read as before. Name the dialect that wrote the file. See the
[draft guide](../../tools/pietto-review/DRAFT.md#accepted-snapshots).
