### Create change tables whose text and Bool columns hold Pietto's values

A [change block](../language.md#change-blocks) compares text with the
database's own `=`, on a column that the block created or added. That column
took the database's collation, so on MySQL's default `utf8mb4_0900_ai_ci`
the same `where label == "Review"` updated "review", "REVIEW" and "Réview"
too: 4 rows where PostgreSQL, DuckDB and SQLite updated 1. Another writer
could store `2` in a `Bool` column on MySQL and SQLite, and `'x'` in an `Int`
column on SQLite, and the `sqlite_file` route refused to read the table,
which was not `STRICT` (`PIE-R2007`, `SQLITE_SOURCE_OBJECT`).

`emit-change` now writes `create table` and `add column` so that text compares
by code point, as Pietto's `==` does, and a `Bool` holds only 0 and 1:

| Target | Column or table | Before | Now |
| --- | --- | --- | --- |
| PostgreSQL | `Text` | `"label" TEXT` | `"label" TEXT COLLATE "C"` |
| MySQL | `Text` | `` `label` TEXT `` | `` `label` TEXT CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin `` |
| MySQL | `Bool` of `tickets` | `` `closed` BOOLEAN NOT NULL `` | `` `closed` BOOLEAN NOT NULL CONSTRAINT `tickets_chk_closed` CHECK (`closed` IN (0, 1)) `` |
| SQLite | `Bool` | `` `closed` INTEGER NOT NULL `` | `` `closed` INTEGER NOT NULL CHECK (`closed` IN (0, 1)) `` |
| SQLite | `create table` | `CREATE TABLE ... (...)` | `CREATE TABLE ... (...) STRICT` |
| MySQL | `rename column` of a `Bool` column that the block declared | `ALTER TABLE t RENAME COLUMN ...` | `ALTER TABLE t DROP CHECK ..., RENAME COLUMN ..., ADD CONSTRAINT ... CHECK (...)` |

MySQL refuses to rename a column that a CHECK reads (error 3959), so Pietto
names the CHECK `<table>_chk_<column>`, with the table's name without its
namespace. MySQL renames a CHECK whose name starts with `<table>_chk_`, the
form of its own names, with the table, so the same block can create a table
again after `RENAME TABLE` archived it. A table rename now fails on MySQL
(error 1059) where it would make such a name pass 64 characters; for
`<table>_chk_<column>`, that is where the new table name and the column's
name have more than 59 characters together, so a table with a 44-character
`Bool` column can be renamed to `customers_2025` but no longer to
`customers_backup_2025`. Where `<table>_chk_<column>` would pass 64
characters, or the column's name starts with `chk_` or holds `_chk_`, the
name is the column's first 47 characters, `_` and the first 16 hexadecimal
digits of the SHA-256 of the table's name without its namespace, a dot and
the column's name, and it stays when the table is renamed unless it, too,
starts with `<table>_chk_`. A later block that renames a `Bool` column that an
earlier block created fails on MySQL until its CHECK is dropped.

On MySQL the CHECK has a cost: adding a `Bool` column, and renaming a `Bool`
column that the block declared, now copy the table and block writes to it
until they finish (`ALGORITHM=COPY`, `LOCK=SHARED`), where adding a `Bool`
column was instant. On MySQL 8.4.12, with a million short rows, adding such a
column took 11 to 14 seconds and renaming it 4 seconds, where each had taken
under a tenth of a second.

`STRICT` needs SQLite 3.37.0 or later. DuckDB's SQL, the other statements and
the JSON report keep their bytes. A table that earlier SQL created keeps its
columns, since Pietto never changes a database.
