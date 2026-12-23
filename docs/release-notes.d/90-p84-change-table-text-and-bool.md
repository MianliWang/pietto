### Create change tables whose text and Bool columns hold Pietto's values

A [change block](../language.md#change-blocks) compares text with the
database's own `=`, on a column that the block created or added. That column
took the database's collation, so on MySQL's default `utf8mb4_0900_ai_ci`
the same `where label == "Review"` updated "review", "REVIEW" and "Réview"
too: 4 rows where PostgreSQL, DuckDB and SQLite updated 1. DuckDB updated 3
in a session whose `default_collation` was `nocase`. Another writer
could store `2` in a `Bool` column on MySQL and SQLite, and `'x'` in an `Int`
column on SQLite, and the `sqlite_file` route refused to read the table,
which was not `STRICT` (`PIE-R2007`, `source_object_mismatch`).

`emit-change` now writes `create table` and `add column` so that text compares
by code point, as Pietto's `==` does, and a `Bool` holds only 0 and 1:

| Target | Column or table | Before | Now |
| --- | --- | --- | --- |
| PostgreSQL | `Text` | `"label" TEXT` | `"label" TEXT COLLATE "C"` |
| DuckDB | `Text` | `"label" TEXT` | `"label" TEXT COLLATE "C"` |
| MySQL | `Text` | `` `label` TEXT `` | `` `label` TEXT CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin `` |
| MySQL | `Bool` of `tickets` | `` `closed` BOOLEAN NOT NULL `` | `` `closed` BOOLEAN NOT NULL CONSTRAINT `tickets_chk_305451189` CHECK (`closed` IN (0, 1)) `` |
| SQLite | `Bool` | `` `closed` INTEGER NOT NULL `` | `` `closed` INTEGER NOT NULL CHECK (`closed` IN (0, 1)) `` |
| SQLite | `create table` | `CREATE TABLE ... (...)` | `CREATE TABLE ... (...) STRICT` |
| MySQL | `rename column` of a `Bool` column that the block declared | `ALTER TABLE t RENAME COLUMN ...` | `ALTER TABLE t DROP CHECK ..., RENAME COLUMN ..., ADD CONSTRAINT ... CHECK (...)` |

MySQL refuses to rename a column that a CHECK reads (error 3959), so Pietto
names the CHECK `<table>_chk_<n>`, the form of MySQL's own names. It holds the
table's name without its namespace, and `n` is 100000000 plus the first 7
hexadecimal digits of the SHA-256 of the column's name, or the next number
that no other column of the table holds at that point of the block. When
`RENAME TABLE` or `ALTER TABLE` renames the table, MySQL puts the new table name
into the CHECK's name and keeps the number, so the same block can create a table
again after a rename archived it. What applied without the CHECK and now fails
on MySQL:

- A table with such a CHECK cannot be renamed to a name of more than 50
  characters, with which the CHECK's name would pass 64 (error 1059 or 3507).
- `CREATE TABLE new LIKE` such a table, whose copy MySQL gives the CHECKs
  `new_chk_1`, `new_chk_2` and so on, fails for a new name of more than 58
  characters, 57 with ten or more `Bool` columns (error 3507).
- A foreign key on the `Bool` column cannot have `ON UPDATE CASCADE`, `ON
  UPDATE SET NULL` or `ON DELETE SET NULL` (error 3823).
- In a table whose own name has more than 50 characters, the CHECK's name is
  instead the column's first 47 characters, `_` and the first 16 hexadecimal
  digits of the SHA-256 of the table's name without its namespace, a dot and
  the column's name. It stays when the table is renamed, so creating the table
  again in the same schema fails (error 3822) until that CHECK is dropped. The
  same error stops a block that adds a `Bool` column whose number an earlier
  block gave to another column of the table, as happens to one pair of names
  in 268,435,456.
- A rename of the `Bool` column by hand, or by a later block than the one that
  created it, fails until its CHECK is dropped (error 3959).

On MySQL the CHECK has a cost: adding a `Bool` column, and renaming a `Bool`
column that the block declared, now copy the table and block writes to it
until they finish (`ALGORITHM=COPY`, `LOCK=SHARED`), where adding a `Bool`
column was instant. On MySQL 8.4.12, with a million short rows, adding such a
column took 11 to 14 seconds and renaming it 4 seconds, where each had taken
under a tenth of a second.

On DuckDB a join of a `Text` column that a block created with a column that
declares another collation, such as `NOCASE`, is now a binder error. Name one
collation: `ON tickets.email COLLATE NOCASE = customers.email`.

`STRICT` needs SQLite 3.37.0 or later. The other statements and the JSON
report keep their bytes. A table that earlier SQL created keeps its columns,
since Pietto never changes a database.
