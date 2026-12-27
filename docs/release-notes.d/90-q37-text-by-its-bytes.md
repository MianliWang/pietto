### Text is compared, sorted and grouped by its bytes under any column collation

- The `collation` of a `Text` field in a PostgreSQL or MySQL
  [emission contract](../project-package.md#text-collation) is now the column's own,
  such as `en_US.utf8` or MySQL 8.4's default `utf8mb4_0900_ai_ci`. Before, only
  `C` and `utf8mb4_0900_bin` were accepted. Where it is no binary collation,
  project SQL writes `COLLATE "C"` or `COLLATE utf8mb4_0900_bin` after the field
  in an `order by`, `<`, `between`, `like` and `matches`, in a `group by`, `distinct`,
  `partition by` and `count_distinct`, and in a set operation that compares rows.
  PostgreSQL SQL also writes it after a field that `x if test else y`, `coalesce`
  or `nullif` can give beside a literal or a parameter, as
  `(CASE WHEN test THEN x COLLATE "C" ELSE ... END)`.
- MySQL project SQL writes that `COLLATE` in an equality of such a field too,
  in a JOIN's `on` and in `x in r` as well. A JOIN of columns with MySQL's
  default collation, declared so, no longer matches `'a'` with `'A'`.
- MySQL SQL of a single file, which has no contract, writes it at every `Text`
  comparison, order and key. A `Text` GROUP BY key is shown as `ANY_VALUE(x)`.
  An equality of two table columns can use [extra tests](../language.md#mysql-text-lookups)
  to find rows by an index of either collation. For example, with `~` for the `COLLATE`,
  `a.t~ = b.t~ AND a.t = UNHEX(HEX(b.t)) AND b.t = UNHEX(HEX(a.t))`.
  Computed fields of mixed collation keep the byte comparison through derived tables.
  A range lookup can use an index under `utf8mb4_0900_bin` while the original
  comparison checks its endpoints. An index under `utf8mb4_bin` ignores
  trailing spaces and can leave the query scanning every pair.
  Only the columns supplying text to `lower` or `upper` need to keep their collation for those calls.
  `contains(value, part)` is `INSTR(value COLLATE utf8mb4_0900_bin, part) > 0`.
  The labels of an `enum` field are compared and grouped the same way.
  PostgreSQL SQL of a single file does not change.
- `lower` and `upper` in a PostgreSQL project follow the column's declared
  collation, also after a `group by`, `distinct`, `union`, `nullif` or `coalesce`:
  `(lower(x COLLATE pg_catalog."en_US.utf8") COLLATE "C")`. A text that can come
  from columns with two collations is PIE-B1005 `text_case_collation_conflict`:
  write `coalesce(lower(a), lower(b))` for `lower(coalesce(a, b))`. A MySQL
  project maps letters under `utf8mb4_0900_bin`, whatever the column has.
- With `verify="catalog"` (the default) or `verify="data"`, `postgres_rows`,
  `postgres_adbc` and `mysql_rows` check the catalog as each attempt opens.
  They check the collation of each `Text` column that the query compares, sorts
  or groups, or gives to `lower`, `upper` or `matches`. A mismatch gives `PIE-R2007`
  `source_collation_mismatch`, with the relation and the field. With
  `verify="trust"` the routes rely on the declared collation. A
  PostgreSQL `default` column has the collation of its database, so one in an
  `en_US.utf8` database is refused under the declaration `C`, which gave rows in
  the order of the locale before. Any deterministic collation of `pg_catalog` is
  admitted; `source_collation_not_admitted` stays for the collations of other
  schemas.
- `pietto contract draft` writes the column's own collation, by the name that the
  routes prove: for a PostgreSQL `default` the one of the database's locale, or
  `default` where `pg_catalog` has none. For that a PostgreSQL catalog
  snapshot has the new member `collation_names`, so take it again with
  `pietto contract snapshot-query --dialect postgres`.
- A MySQL collation is declared as the catalog spells it: `UTF8MB4_0900_AI_CI` is
  PIE-B1002 `contract_storage_mismatch`, and a contract whose collation has a
  control character is no contract.
- `pietto emit-sql --kind check --name QUERY` ends with one check of the new kind
  `collation` for each such field, with the new roles `compare`, `order` and
  `group`, and `export-dbt --data-tests` writes it as a file in `tests/`.
- The `ranges` of project JSON have the new `syntax` roles `collate_binary`,
  `text_key_open` and `text_key_close`.

#### Changing your code

- On MySQL columns with another collation than `utf8mb4_0900_bin` an equality of a project,
  such as a JOIN's, can no longer use the column's index: in one measurement a
  JOIN that keeps few rows took 7.34 ms in place of 0.231 ms. In a single file an
  `any(...)` in a `where` can also read the whole table. Declare such a column
  `COLLATE utf8mb4_0900_bin` in the database where that matters.
- In a MySQL single file, joining long texts or matching many pairs on repeated keys
  can take more than twice as long as in 0.2.8, even in a hash join. A project with
  the actual column collations in its contract avoids the extra equality tests.
  [Check the plan](../language.md#mysql-text-lookups) for joins to several small tables.
  MySQL can form their product first. Index their join columns. If a literal filters
  only one side of a join, write the filter for both sides.
- An `any(...)` of a MySQL single file with `or` inside, over a `table` with a
  `where` of its own, can read that table for each row on `utf8mb4_0900_bin` columns too.
  Write one `any(...)` for each side of the `or`, or use a project with a contract.
- In a MySQL single file an `order by` or `group by` of a `Text` column sorts
  the rows, also where the column is `utf8mb4_0900_bin`. A project whose contract
  declares that collation still reads them from the index.
- MySQL refuses the `COLLATE` (error 1253) for a column of another character set
  than `utf8mb4`, and in a session with another one. A single file that orders,
  groups, partitions or joins by a `latin1` or `utf8mb3` column, takes or counts
  its distinct values or compares it with another column needs that column
  converted. A test beside a literal, such as `code == "b"`, still runs.
- `source_collation_mismatch` on a contract that worked before means that the
  contract declares `C` or `utf8mb4_0900_bin` for a column with another
  collation. Write the column's own, or draft the entry again with
  `pietto contract draft --replace SOURCE`.
