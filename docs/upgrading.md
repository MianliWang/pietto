# Upgrading to 0.2.10

Start with the [0.2.10 checklist](#moving-from-029-to-0210). If you are
skipping releases, also read the checklists for each version you skipped,
including [0.2.9](#moving-from-028-to-029), [0.2.8](#moving-from-027-to-028)
and [0.2.7](#moving-from-026-to-027). From `0.2.2` through `0.2.5`, also
review the items below marked with versions newer than yours.
Alpha releases can break compatibility.
Check the [support matrix](spec/support-matrix-v1.md) for your platform,
target and execution route.

Use `pietto --version` in the shell. To identify the package installed for
a specific Python interpreter, use its package metadata. Pietto 0.2.10
has no `pietto.__version__` attribute.

```sh
python -c "from importlib.metadata import version; print(version('pietto'))"
```

The [release notes](release-notes.md) and
[archive](release-notes-archive.md) give the full history.

## Moving from 0.2.9 to 0.2.10

Keep the original environment for [bundles and saved jobs](#bundles-saved-jobs-and-processes).
Test the new version in a fresh environment. Pin `pietto==0.2.10` with the
[extras](execution.md#install) you use.
Restart clients, check `pietto --version` and compile again from source.
Restart notebooks and services too. A process that loaded another PyArrow or
ADBC driver before the upgrade is refused with `PIE-R2002`.

### Act on the security repairs

Each fault has an advisory on GitHub:
[the catalog query](https://github.com/MianliWang/pietto/security/advisories/GHSA-5m3f-pc4c-c5cg),
[damaged Arrow tables](https://github.com/MianliWang/pietto/security/advisories/GHSA-jc24-4prm-92fj)
and [servers without a login](https://github.com/MianliWang/pietto/security/advisories/GHSA-gr78-fmpv-qmf4).
They say who is affected and how to protect an older version.

- **Print the catalog query for a contract again before you run it.** The text
  that `pietto contract snapshot-query` printed in 0.2.8 and 0.2.9 could run
  [the code of another role](release-notes.md#a-catalog-query-that-ran-the-code-of-another-role)
  with your rights. Delete saved copies and run the new one with an
  [ordinary account](spec/contract-snapshot-v1.md#the-catalog-query). Write
  the collation checks of `emit-sql --kind check` and dbt packages with
  `--data-tests` again too.
- **If a `duckdb_arrow` query now stops with `PIE-R1002`
  `source_value_out_of_range`**, call `table.validate(full=True)` on its table.
  0.2.9 read past the buffers of a [damaged table](spec/duckdb-arrow-route-v1.md#capture).
  Write the stream or the file again, or build a column anew if you changed the
  bitmap of its NULLs in place.
- **If `postgres_rows` now stops with `PIE-R2004` where 0.2.9 connected**, what
  answers at `host` and `port` opened the session without any
  [login](execution.md#postgresql-rows), or sent a message of more than 30,000
  bytes before it. No PostgreSQL server does that, also not one set to `trust`,
  which 0.2.9 refused too. Find out what listens there.

### Find the queries that could give wrong rows

0.2.9 could give wrong rows for the queries below without an error. If you
have one, compile it again and check the results that you saved with 0.2.9.
[The release notes](release-notes.md#upgrading-from-029) give the details and
say how to find such a query.

#### PostgreSQL

- **`references` checks of a project where one of the compared columns is a
  `char(n)` and the other a `varchar`.** [Such a check](language.md#data-rules)
  could be `PASSED` although a row had no parent. PostgreSQL compares the two types
  without the spaces at their ends, so a padded text in the `varchar` counted
  as a match of `ab` in the `char(n)`. Run [`check()`](execution.md#data-checks)
  again, and emit the SQL of `emit-sql --kind check` and the tests of
  `export-dbt --data-tests` again. The same holds for a `varchar` that the
  contract states as `pg_text`, if you run with `verify="trust"`.
- **Project queries that use `lower` or `upper` after a `union all` with a
  column that is only `None`.** Where the column's collation is not `C`, 0.2.9
  converted the letters by `C`. So `lower(name)` left `Émile` as it was, and
  `group by lower(name)` could split one group in two.
- **Project queries with a text range whose middle is a parameter or a
  literal**, such as `low <= p <= "m"`. Where the contract declares the fields
  with `C`, `POSIX`, `ucs_basic` or `pg_c_utf8`, 0.2.9 compared `p` and `"m"` by
  the default collation of the database.
- **Single files with `rollup`, `cube` or `grouping sets` over a computed
  `Float` or `Decimal` key, or over two `Float` keys.** A total could show the
  value of such a key in place of `None`: where the key is a constant, and where
  a table is joined with itself by its unique key and both sides give a key. The
  SQL of each such file changes.
- **Single files that join a query with a `group by`, a `select distinct` or a
  partitioned window by a `Text` or a `Timestamp`, also in an `any(...)`.** Where
  the two compared columns have different types in the database, such as a
  `varchar` and a `char(10)` or a `citext` and a `text`, the default SQL could
  lose rows, count them twice or count a part of a group. The new SQL
  [reads all groups](language.md#a-test-stays-with-its-column), so time such
  queries on large tables. A query whose SQL is the same in both releases did
  not have the fault.
- **Models that you exported to Cube.** Export them again. A measure of your own
  in Cube over a `Float` dimension, such as `{price} * {quantity}`, could give
  wrong totals. A Cube filter on a plain `count()` could let groups through that
  did not pass.

#### MySQL

- **Queries that take a `min`, a `max`, groups, distinct rows or a
  `count_distinct` beside a test such as `status == "open"`**, in projects and in
  single files. In a project the test can also be `status == wanted` with a header
  parameter, or a list such as `status in ("open", "paid")`. Where an index serves
  the query and the column has another collation than `utf8mb4_0900_bin`, such as
  MySQL's default one, 0.2.9 could count a row with `Open` or lose a group. The new
  SQL [reads the rows](language.md#mysqls-groups-over-an-index), so time such
  queries on large tables.
- **Queries with an asof JOIN and a condition on its first table**, such as
  `orders.status == "open"` or
  `orders.channel in (1, 2) and orders.day > "2024-06-01"`, in projects and in
  single files. Where an index serves the query, 0.2.9 could miss the partner of a
  row. A query whose SQL is the same in both releases did not have the fault.
- **Queries that compare one `Text` with two written texts which differ only in
  case, in accents or in spaces at the end**, as in
  `(amount < 5 and status == "Open" or vip) and status == "OPEN"`, in projects
  and in single files. Where the column has another collation than
  `utf8mb4_0900_bin`, MySQL
  [compared the two texts](language.md#mysql-two-constants-of-a-column), and
  0.2.9 could give rows that the condition leaves out.
- **Queries with a `rollup`, a `cube` or `grouping sets`.** In a single file the
  groups by one column that is read twice, directly and through a `table`, could
  be wrong. So could the subtotals by a value that a table behind a `left join`
  computes and the query writes again, and those by two keys that are one test in
  two forms, such as `qty < 2` and `not (qty >= 2)`. A key that a `table` fills
  with a number, such as `level = 0` or `tax = 0.0`, could give a wrong
  `any(...)`, `all(...)` or `grouping(...)` of another key in a total, and `None`
  for the `min` or `max` of a `Float` or the `avg` of a `Decimal`. A `Text` key
  that a `table` behind a `left join` computes could end the MySQL server, where
  it is made of written texts or the query reads one row of that table. In
  projects too, a key that tests `x is None` and that no output shows could end
  the MySQL server beside a JOIN or an `any(...)`, also one in a view, where the
  database declares `x` `NOT NULL`. In a single file so could a computed
  `Decimal` key with such a test, as `1.5 if x is None else 0.0`, also where an
  output shows it.
  Beside a `grouping(...)` of a key with such a test, MySQL could also leave out
  a comparison of the key with another table, as in
  `any(r.rate == priced.rate for r in refunds)`, so that the totals were wrong
  without an error.
- **Single files that sort by a test which they also show for a joined row, where
  the two are written in two forms**, as `order by not (users.age >= 18)` beside
  a `minor` that a `table` computes as `age < 18`. MySQL could sort by the joined
  row.
- **Project queries that join a `let` with `capture` lines.** Beside one with a
  `limit`, the `min` or `max` of another table could be that of a row that the
  JOIN leaves out. A `left join` that compares a field of the `let` with
  [a value of the captured row](language.md#mysql-captured-values) could lose
  every match after the first row without one. A query whose SQL is the same in
  both releases had neither fault.
- **Project queries that read only the keys of a table with groups, or only
  count its rows, and those with a `select distinct` that shows an `enum`.**
  Where a test such as `status == "open"` filters the rows, an index serves the
  groups and the column has another collation than `utf8mb4_0900_bin`, 0.2.9
  could [miss groups](language.md#mysqls-groups-over-an-index). A `count()` of
  the groups was then too small, and a JOIN or an `any(...)` over them missed
  rows.
- **Single files that `left join` a table with a test for `None` beside an
  `any(...)`**, as in
  `urgent = due is None or any(h.id == 1 for h in holidays)`, or a table with a
  written text such as `kind = "invoice"` that an `any(...)` compares. For a row
  without a match the column could have its value in place of `None`.
- **Queries with a `count_distinct` of a value that is the same in each row**,
  such as `any_big = any(o.amount > 5 for o in orders)`, that ran with
  `big_tables` on. `mysql_rows` turns it on for a
  [second run](execution.md#mysql-second-run). The answer was
  [the number of the rows](language.md#mysql-count-of-one-value).
- **Single files that join a query with a `group by`, a `select distinct` or a
  partitioned window by an `Int`, also in an `any(...)`.** Where one of the two
  compared columns is a `YEAR` and the other is not, the default SQL could
  [lose rows](language.md#a-test-stays-with-its-column). A query whose SQL is the
  same in both releases did not have the fault.
- **Single files that put `lower` or `upper` around a `nullif` of a text that
  the same function has changed**, as in `lower(nullif(lower(name), other))`. For
  a column with an older collation, such as `utf8mb4_general_ci`, the text could
  be cut after a letter such as `Ⱥ`.
- **Single files with an asof JOIN, an `any(...)` in the `where` and a window in
  the `qualify` alone.** 0.2.9 computed the window before the JOIN, so a row
  could be missing.
- **Single files with a `min` or `max` window that has an `exclude`.** MySQL has
  no such frame. Where the frame begins or ends at the current row, 0.2.9 could
  leave the `exclude` out and count the rows that it names. 0.2.10 refuses the
  query with `PIE-B1000`.
- **Queries with a `min` or `max` over a frame such as
  `rows between 0 preceding and 2 preceding`**, which holds no row. Where the
  first `order by` key was the value itself, 0.2.9 could give that value in place
  of `None`.
- **`mysql_rows` queries of an account that has `SELECT` on some columns of a
  table only.** Where an index has a
  [generated column that rounds](execution.md#mysql-generated-columns), MySQL
  could miss rows. The SQL is unchanged. 0.2.10 refuses such a query with
  `source_generated_column_not_admitted`.
- **`mysql_rows` queries over a table with an index on a `CAST` or a `COLLATE` of a
  computed value**, such as `KEY ((DATE(COALESCE(shipped, ordered))))`, or on a
  generated column with such an expression. MySQL read the index for
  `coalesce(shipped, ordered)` too, so a filter, a group or an order by it could be
  wrong. The SQL is unchanged. 0.2.10 refuses each query that names both columns,
  also one by the day itself, with `source_generated_column_not_admitted`:
  [index the value itself, or compute the day in a view](execution.md#mysql-generated-columns).

#### SQLite

- **Project queries with a LEFT or FULL JOIN that has an `or` or a list in its
  `on` or in the `where` of a table that it reads.** 0.2.9 could take a `None` in
  a list, or in a table behind `in`, for a value that equals nothing, so
  `orders.id not in (orders.low, orders.high)` was `True` in place of `None`. A
  comparison of two columns could be `True` or `False` in the same way. Where the
  `on` has an `or` of `==` tests of one column beside such a list, it could match
  a `None` with a `None`, in single files too.
- **Project queries with an `or` of `==` tests of one `Text` field**, as in
  `"ada" == name or "bob" == name`. Where the column and its index have the
  collation `NOCASE` or `RTRIM`, 0.2.9 could match `Ada` with `ada`.
- **Queries that compare a column with a constant and read it in a call or a
  calculation too**, as `lower(late.note) == lower(orders.note)` beside
  `late.note == "Late"`, in projects and in single files. Where an index holds that
  call, such as one on `LOWER(note)`, 0.2.9 could lose rows or give too many. The
  new SQL uses no partial index whose `WHERE` is the test with the constant: add an
  index on the column itself.
- **Project queries and data rules that compare a `Float` with a `Decimal`
  constant that has decimal places**, such as `least: Decimal = 7.30` or
  `Decimal("7.30", 3, 2)`. 0.2.9 compared with another number, here 0.073. The
  plain number, as in `ratio < 7.30`, was right.
- **Queries with a RIGHT or FULL JOIN behind a JOIN with an `or`**, in projects
  and in single files. Where the `where`, the `having`, the `qualify` or an
  `any(...)` asks for rows without a partner, as with `payments.id is None`,
  0.2.9 could also give rows that have one. If you converted an SQL report of
  this form, convert it again.
- **Queries that join a `union all` and have an INNER or asof JOIN before a
  RIGHT or FULL JOIN**, in projects and in single files. The JOINs can also
  stand in a table that the query joins. SQLite 3.51.3 to 3.53.4 could lose rows
  there that the RIGHT or FULL JOIN keeps without a match.
- **Queries that join a filtered table before a RIGHT or FULL JOIN, where that
  table reads one with an outer JOIN**, in projects and in single files. Where
  the query also tests an input between the two, SQLite 3.44 to 3.54.1 could
  give rows that the table leaves out, or `None` for a value that the table
  computes.
- **Queries with several tests in `having` beside a column or an output named
  `true`**, in any letter case, in projects and in single files. 0.2.9 could
  compare these tests with that column in place of the truth value, and then
  showed other groups.
- **Project queries that compare a `sum` of a `Decimal` with a negative number of
  more than 20 digits.** 0.2.9 could compare with a positive number.
- **Single files whose query ends in a page by a unique column behind joins**,
  such as `order by sales.id, totals.last` with `limit 10`. 0.2.9 could write only
  the first sort column there. If a table holds a value twice that its shape
  declares `unique`, the page could show other rows. Count such rows with
  `pietto emit-sql FILE --dialect sqlite --kind check`.
- **Queries that calculate beside an `any(...)`.** In projects these are calls
  such as `months_between(add_months(ends, 1), starts if any(...) else None)`,
  and moved or subtracted times. In projects and single files they are
  calculations with a column of an earlier table, such as
  `paid - (late if any(...) else due)`. Where the calculation failed, as for a
  time past 9999-12-31 or a division by 0, 0.2.9 could give `None` in place of
  the failure.

#### DuckDB

- **Queries with an `instant` of a moved constant or parameter**, such as
  `instant(until + days(1), "Europe/Paris")`. Where that time cannot be computed,
  as past 9999-12-31 or with a `Duration` divided by 0, 0.2.9 could give another
  time in place of the failure, and a filter could drop or keep every row. 0.2.10
  fails there.
- **Queries that read typed `values` and no table, with a header parameter and a
  window such as `count() window(partition by a)`.** 0.2.9 could give no rows or
  wrong counts.
- **Queries with a calculation that can fail before a filter that can fail**, as
  `v = 20 / q` before `where 100 / n > 5`. For a row whose filter fails, 0.2.9
  could take `v` for `None`. It then gave the other rows where it has to fail, or
  too small a sum. Where another test reads `v`, the query can now also fail
  although 0.2.9 gave its rows: the calculation and the filter both fail for a
  row that [only a JOIN leaves out](language.md#filtered-values-on-duckdb). Write
  a conditional in the calculation there, such as `v = 20 / q if q != 0 else None`.
- **Queries that sort by a `substr` with a header parameter**, such as
  `order by substr(note, start, 1)`. 0.2.9 could take a `start` of 0 or -1, or a
  length below 0, and sort by other characters. 0.2.10 refuses such a value with
  `PIE-R1006`.

#### Every database

- **Queries with a `rollup`, a `cube` or `grouping sets` that compute from one
  key what another key is too**, as `year(add_months(start, 1))` with
  `let start = date_trunc("month", day)` and
  `let next = add_months(date_trunc("month", day), 1)`. In projects and in
  single files, 0.2.9 read `next` there. The value was `None` in each subtotal
  over `next` although `start` has a value, and a `having` on it dropped these
  rows.
- **Checks that group by two keys with one last name**, such as
  `group by chief.pay, pay`. In `ensure` 0.2.9 read `pay` as the key that stood
  first, so a check could pass for the wrong column. Run
  [`check()`](execution.md#data-checks) or the SQL of `emit-sql --kind check`
  again. 0.2.10 reads the field `pay`. Where both keys stand behind a dot, as
  after `group by o.total, orders.total`, it refuses the name with `PIE-S2335`:
  write the whole key.
- **Checks whose `any(...)` names its row as a path or an input of the check**,
  such as `any(customer.zone == zone and customer.open for customer in customers)`
  after `select zone = customer.zone`, or the same with `customers` as the row
  after `from customers` and `select id, zone`. 0.2.9 took `zone` from the tested
  customer, so a check could pass for rows that violate it. Run
  [`check()`](execution.md#data-checks) or the SQL of `emit-sql --kind check` again.
- **Checks with a `group by` whose `ensure` names a `let` that is no key.** After
  `group by customer.zone` 0.2.9 read `zone` as the key, not as the `let`. Beside
  another key it read `zone` in an `any(...)` as a field of the tested relation.
  0.2.10 refuses the name with `PIE-S2808`: write `customer.zone` for the key.
- **Queries and requests over models that `round` an average and read a measure
  of another relation.** 0.2.9 could round such a value twice, so its last digit
  could change when you added a measure. In `select` and in windows 0.2.10
  [rounds the exact value once](language.md#measures-of-several-relations-in-one-query).
  The type of the column can have other digits, and a test of it in `having` or
  `qualify` can keep other groups. MySQL refuses the query (`PIE-B1004`, in a
  single file `PIE-B1000`) where the exact value needs more digits than it has,
  as in `round(lines.mean * order_total, 2)` of `Decimal(15, 2)` fields. Write
  `round(round(lines.mean, 6) * order_total, 2)` there. SQLite refuses the
  product of the average and another quotient, as in
  `round(lines.mean * (order_total / 12), 2)` (`PIE-B1002`). Round one of the two
  first.
- **Queries over tables that you drafted, and reports that you converted with
  `--from`, where the PostgreSQL or DuckDB schema dump has a carriage return behind
  a `--` comment.** 0.2.9 could leave out the column behind it, and make a key of
  two columns one of the first column alone. A `sum` after a JOIN could then count
  a row several times. Draft the table or convert the report
  [again](release-notes.md#wrong-results-on-every-database).

### Move SQLite to 3.53.2 and compare its SQL

- SQLite projects now require `"target": {"family": "sqlite", "release": "3.53.2"}`.
  If you run the SQL yourself, update that SQLite library first. The SQL of a single
  file now [assumes 3.53.1 or later](language.md#sqlite-single-files) too. The
  [`sqlite_file` route](execution.md#sqlite-file-route) uses the wheel's own
  library. Update `target.release` in each contract and emit the SQL again.
  A contract naming `3.53.1` now gives `PIE-B1003` `target_release_mismatch`,
  and `pietto import convert` stops with `emission_contract_read`. `pietto contract check`
  and `pietto contract draft` end with exit 2 and `emission_contract_schema`, and the
  editor drafts no contract entry until you change the release. Rows can come in
  another order than before: write an `order by` where it matters.
- Compare the new SQL of SQLite projects with the text that you saved or
  reviewed. An `or` over texts or times now reads its table through
  [a subquery](spec/sqlite-project-v1.md#indexes-of-an-or-over-texts-and-times), and a
  constant beside a join can carry
  [the collation](spec/sqlite-project-v1.md#a-constant-beside-a-joined-text-or-time).
  A constant has
  [another form](spec/sqlite-project-v1.md#a-constant-beside-a-call-over-its-column),
  also in the SQL of a single file, if a condition has its field, or one that an
  `==` ties to it, in a call or a calculation.
  On a page with a `limit` a sort key that is never `None` can lose its
  `NULLS FIRST` or `NULLS LAST`, and keys after a unique one
  [can go](spec/sqlite-project-v1.md#sql).
  The rows are the same while the tables keep their declared keys and hold no
  NULL in a field without `| None`, but for the repairs above. `sqlite_file` checks
  what the query relies on. If you run the SQL yourself, check it first with
  [`--kind check --name`](language.md#the-rules-that-a-query-relies-on).
  A column that the file keeps as text loses its declared type in the subquery,
  so a client that converts by it gets the text.
  In the `on` of a LEFT JOIN such an `or` can also need the collation that the file
  declares for the compared column of the right table, unless it is
  [written as a list](spec/sqlite-project-v1.md#indexes-of-an-or-over-texts-and-times).
  A connection without it fails with `no such collation sequence`.
- The SQL of a `references` check over two sources on SQLite, in a project
  or a single file, now has `IN (SELECT ...)` or a `LEFT JOIN` in place of
  `NOT EXISTS`. The violating rows are the same for values of the fields'
  types. If you saved or reviewed that SQL, emit it again. If the check
  compares several fields, declare the parent's `unique` key among them in
  its shape. Without it an index of one of them, such as the primary key, no
  longer [serves the check](language.md#the-sql-of-data-rules), and beside a
  parent of a million rows each check takes seconds.
- Refresh the statistics with `ANALYZE`, then time the SQLite project queries
  in which an `or` over texts or times stands in the `on` of a LEFT JOIN or
  after one, in a table that a LEFT JOIN reads, beside a RIGHT, FULL or asof
  JOIN or in an `any(...)`. Also time those with a list, a range, a `like` or a
  `same_value` of a text or time beside a `cross join`, or with a constant of
  one in a table that the query reads. SQLite 3.53.2 can read whole tables
  there. The SQLite page lists forms of
  [such an `or`](spec/sqlite-project-v1.md#an-or-that-still-reads-the-whole-table)
  and of [such a constant](spec/sqlite-project-v1.md#a-constant-beside-a-joined-text-or-time),
  with forms that keep the indexes. A calculation before such a filter can now
  fail on a row that an index kept from it.
  [Guard it](spec/sqlite-project-v1.md#a-constant-beside-a-joined-text-or-time).
- Run `ANALYZE` too, and then time each SQLite query, in a project or a single
  file, that finds the rows of another table by a calculation over a field with a
  constant, as `customers.tier == 3 and orders.tier == customers.tier + 1`. SQLite
  now computes `customers.tier + 1` for each row of `customers`, where it could
  compute it once. If the query is still slow, write the value itself:
  `orders.tier == 4`.
  Also time each query that joins a table with groups, a window or a set
  operation by a field that has a constant and also stands in a call or a
  calculation, as the totals of a day beside
  `orders.due <= orders.day + days(30)`: SQLite can now compute that table for
  all days. Test both joined fields with the constant.

### Review the SQL and its inputs

- Compare rows and plans for grouped PostgreSQL and MySQL queries, single
  PostgreSQL files that partition a window by a `Text`, MySQL membership tests, short
  [ASOF pages](language.md#backward-asof-join), SQLite lookups and
  [conditions of DuckDB projects](release-notes.md#conditions-with-a-computed-test-in-duckdb-projects).
  The release notes say which PostgreSQL and MySQL queries
  [can read a whole table now](release-notes.md#what-to-change).
  Check declared keys against your data. SQL text, byte ranges
  and proof records can change. If you supply [MySQL statistics](spec/index-advice-v1.md),
  compare the plan with and without the snapshot.
- Where a query of a DuckDB project keeps the rows without a partner, as with
  `refunds.order_id is None`, and tests that partner in another place too, time it
  on large tables. The new SQL
  [can take longer](release-notes.md#queries-that-failed-and-run-now) where the key
  of the JOIN repeats on both sides.
- Where a [membership test](language.md#mysql-tests-stored-together) of a MySQL
  project reads a column with an index, declare the index in the shape, as in
  `by_customer = index(customer_id)`. The SQL can then keep the lookup in place of
  a set of all values.
- Where a single MySQL file filters the rows of a `union all` by an `enum`, time
  the query on large tables. The filter can now
  [read whole tables](language.md#types-of-set-columns) where 0.2.9 used an index
  of the column. Written in each operand it keeps the index.
- For PostgreSQL and MySQL projects using `bind-safe`, match your values
  to the new [`query.slots`](execution.md#values). The compiler now keeps
  the depths and filters it generates for recursive walks in SQL. You can
  still bind eligible literals in the surrounding query.
- In the contract of a PostgreSQL project, name the reader of each source
  over a table with [row security](execution.md#row-security). 0.2.9 could
  run a query whose second source over the same table had no `row_security`
  premise. 0.2.10 refuses it with `PIE-R2007`
  `source_row_security_not_admitted`.
- If `check` now gives `PIE-S2705` for an import that 0.2.9 accepted, the
  module does not export that relation. Export it there, or read it over
  the model's path.
- If `check` now gives `PIE-S2102` for a name in a `max(a, b)` or `min(a, b)`
  of a data rule, an output of its `select` has that name too. 0.2.9 read the
  group key. Write the key with its input, as `rows.a`, or rename the output.
  The same error stands where `ensure` reads an output such as `g = max(g, k)`.
  0.2.9 read the output there, so give it another name: `rows.g` is the field.
- A check with `max(a, b)` or `min(a, b)` and no `select` now shows each column of
  its input. If `emit-sql --kind check` refuses it with `PIE-B1000`, or its SQL ends
  with the error of a column that the check does not read, add a `select` of the
  columns that you want to see.

### Convert imported reports again

- Convert each imported report again. For
  [some forms](release-notes.md#upgrading-from-029) the query of 0.2.9 could
  return other rows than the report, such as `FROM t FULL JOIN u` on MySQL, a
  decimal total beside a finer number on DuckDB and an `ORDER BY name` behind a
  `UNION` on SQLite. 0.2.10 refuses these three and says what to write.
- On MySQL write `NULLIF(EXTRACT(YEAR FROM x), n)` for `NULLIF(YEAR(x), n)`, also
  where a CTE gives the year. 0.2.10 refuses the second form, since the server
  makes a text of it.
- When [importing grouped reports](import.md#choose-which-rows-survive-a-tie),
  choose which rows to keep when a limit splits a tie. If the review
  flags `quotient_places`, [compare exact results](import.md#compare-two-results)
  for averages and division.
- Check the [range assumptions](import.md#compare-the-numbers) in the new
  `review.json` on real data. On SQLite, taking the negative of the minimum
  signed 64-bit integer, or dividing it by `-1`, can turn the source value
  into a floating-point number. There, an integer beside a decimal number
  in a `CASE`, `coalesce` or `nullif`, or compared with a decimal total, a
  quotient or an average, can be [too large](import.md#duckdb-and-sqlite)
  for Pietto's SQL.
- When [supplying keys](import.md#give-the-keys-of-the-tables) with `--from`,
  take the schema and contract from the same version of each table. Where a
  table with a key does not fit the contract, `pietto import convert` now
  stops with `emission_contract_read` and exit 2, and names the source and the
  field. 0.2.9 converted the report. Draft the [contract](spec/contract-snapshot-v1.md)
  again, or leave out `--from` if the report needs no key.

### Check clients that read compiler output

- In files, `explain` can now describe [joins](spec/semantic-metadata-artifact-v1.md#joined-relations),
  local tables and recursive walks. It used to return `PIE-I1000` for a join and
  `PIE-S2345` for a local table or a walk. Check readers of `metadata.locals`
  and `metadata.walks`. For invalid source, `PIE-P1000` messages and locations
  can change.
- Model requests can include [`measures.rollups`](spec/project-cli-json-v2.md#adding-groups-in-a-model-request).
  Recompute totals when groups overlap. Keep the original grain of a
  [fixed report](models.md#export-one-report-at-its-original-grain) in dbt or Cube.
  A key and a measure sharing a name can make a fixed member ambiguous.
  Rename a [reserved dbt prefix](spec/dbt-export-v1.md#refusals) before exporting.
- Compile a model query again before you add up its groups by `additive` or
  `overlap_keys` of its [measure plan](spec/project-cli-json-v2.md#measures).
  0.2.9 could say `additive: true` for groups that share rows, where a key reads
  a table of one row or a path whose condition gives the whole key a constant, or
  calls a relationship with the row of a JOIN.
  0.2.10 names the key.
- Compare the catalog and your Cube and dbt exports with the old ones if a
  source declares several keys, or one key with its fields in another order
  than the shape. A source declaring `unique(qty, order_id)` followed by
  `unique(order_id)` now keeps both in a project. The first key whose
  fields are never `None` is the grain in `pietto describe`, the primary
  key of a cube and the first columns of a fixed report. Declare first the
  key that you want there. The order of the keys does not change the SQL of
  queries and model requests. A table of `values(...)` now has the `kind`
  `table` in the catalog of a project, where 0.2.9 wrote `valuesrelation`.
- If you read `measures.branches[].grain_key` of a project, expect the
  `name` of a declared key where it was null, and its `fields` in the order
  of the declaration. It is the key by which the SQL counts. The catalog can
  give another one as the grain.
- If you store `explain --lineage` documents, create them again. Relations
  that compare or unnest values have more `rows` and can have more
  `premises`, and each `join` row of an output has `join_kind`,
  `relationship` and `row_preservation`. A hop over a path of an imported
  model is `import` or `package` in place of `upstream`. If a script reads the
  lines of `explain --lineage --uses` or of `pietto package update`, expect
  `PATH:line:column` where a place is in the module of an imported model.
- If a program reads the `max_characters` of the `columns` of a project's
  `emit-sql`, expect three times the former number for `lower` and `upper` of a
  PostgreSQL column with a collation of ICU, `pg_unicode_fast` or `default`:
  [their letters can become longer](language.md#expressions).
- If one `emit-sql --all` or `compile_all_sql` call covers hundreds of grouped
  queries, run it before you switch. A rule changes more of them now, so the
  batch can [take longer and pass its limit of 64 MiB](release-notes.md#postgresql-groups-selected-by-a-short-list-of-keys).
  0.2.10 then refuses it with `batch_output_limit`. Compile one module or one
  kind at a time, or use `--rewrite-rules off`.
- For the separate [Linux MCP server](../tools/pietto-review/MCP.md#try-the-protocol),
  handle `-32602` for missing modern request metadata and `-32600` for a
  legacy tool call before initialization completes. Both used to give `-32002`.
  If a script reads the reports or codes of the other review tools, check
  [their corrections](release-notes.md#corrections-to-the-standalone-review-tools).

### Check programs that run queries, saves and commands

- If your program acts on the code of a failed PostgreSQL query, treat
  `PIE-R3005` as bad data. A stored `infinity`, BC date or year after 9999 now
  has this code and names the column. It had `PIE-R3003`, the code of a server
  error. `postgres_adbc` now refuses a premise without `pg_catalog` with
  `PIE-R1002` before it connects.
- If a program calls `close()` on the `cleanup` of a relay, check what it does
  next. A `close()` that returns does not say that the rows were delivered, in
  0.2.9 as well. [Ask the workspace](execution.md#why-a-saved-or-relayed-run-failed).
  A relay whose sink can take no more rows now ends at once as `FAILED`, and its
  reply then has no `cleanup`.
- If a program compares the codes or details of saved, recovered or relayed
  runs, read [what changed there](release-notes.md#saved-recovered-and-relayed-runs).
  With `PIE-R1009`, a result with more bytes than one call can store now has
  `saved_size_limit_exceeded`, a full disk always has
  `local_disk_limit_exceeded`, a relay whose sink is moved, deleted,
  replaced or closed during the run has `internal_sink_object`, and a run whose
  workspace loses its `store.sqlite` mostly has `internal_workspace_object`. On a full disk
  `create_reference_sink` now raises `PIE-R1009` too, where 0.2.9 mostly raised
  `PIE-R1002` (`sink_settings_mismatch`).
- If a script runs `pietto contract draft --write` or `pietto import convert` under
  `flock contract.json`, [lock another file](spec/contract-snapshot-v1.md#draft).
  Neither now replaces a contract that another program has locked.
- If a script runs `pietto fetch` on a `schema_version = 3` project, expect
  exit 2 with `config_schema`. 0.2.9 exited with 0 and placed nothing.
  [Convert the project](project-package.md#laying-out-a-package-root-project)
  to 4. `fetch` and `pietto package update` also refuse a package with a
  file [deeper than 64 names](project-package.md#fetching-dependencies)
  from the project directory. Declare it at a shorter path, or place it by
  hand.
- If you took over a new version of a package after reading the changes that
  `pietto package update` listed in 0.2.9, run the update again on the project
  as it was before. The list could leave out
  [tables that a member of a model leads to](release-notes.md#upgrading-from-029),
  and a project that checks could be `not compared`.
- If a tool of yours admits packages by their license field, expect
  `MIT AND LGPL-3.0-only AND GPL-2.0-only WITH Universal-FOSS-exception-1.0` in
  place of `MIT`. It names
  [two database clients](release-notes.md#origins-and-license-texts-in-the-wheels)
  that the wheels have held since 0.2.4.

## Moving from 0.2.8 to 0.2.9

Keep the original environment for saved work. In a fresh one, install
`pietto==0.2.9` with the [extras](execution.md#install) you use. For example,
`python -m pip install "pietto[execute-duckdb]==0.2.9"` selects PyArrow
27.0.0. Keeping 26.0.1 with the new execution routes gives `PIE-R2002`.
Restart clients and recompile every query from source.

### Check which answers change

Run `pietto check` first. Then use the [migration command](language.md#keeping-an-older-meaning)
on files or projects that pass. Use a fresh output path for the last command.

```sh
pietto migrate --since 0.2.8 --list totals.pietto
pietto migrate --since 0.2.8 --list --project shop
pietto migrate --since 0.2.8 totals.pietto > totals.new
```

The last command prints a copy that guards affected sums. Review the diff.
Change project modules by hand and check each pinned package separately.
The list covers only sums and certain MySQL enum and UUID expressions.
Even with an empty list, check the following cases against expected rows.

| In 0.2.9 | What to review |
| --- | --- |
| [A sum with no values](language.md#a-sum-over-no-rows) is zero | For no rows or only `None`, use `sum(x) if count(x) > 0 else None` to keep the old answer. Guard a divisor that can now be zero. A missing row on the right of a left join can still give `None`. |
| [Decimal literals](language.md#number-literals) are exact | Check output types, rounding and ratios. Write `Float(0.5)` when the value must be binary, including in SQLite files that lack decimal storage. |
| [`None` sorts last](language.md#the-place-of-none-in-an-order) in both directions | Check pages, windows and ordered aggregates. Use `nulls first` where missing values should come first. If [ties can change a result](language.md#rows-that-tie-in-an-order), add a key that resolves them. |
| Text comparisons use bytes | Check case, accents and trailing spaces. Review the [column collation](project-package.md#text-collation) in PostgreSQL and MySQL contracts and the indexes used by [MySQL lookups](language.md#mysql-text-lookups). |
| MySQL files compare UUIDs by value and order enums by declaration | Review listed expressions by hand. Also inspect enum sort keys stored as `VARCHAR`. Migration can miss a bare column. |

### Check execution and saved work

- Replace `verify_keys` on the PostgreSQL and MySQL deployment premises.
  The default `verify="catalog"` checks the contract and may refuse a
  missing column, a changed type or an unproved key with `PIE-R2007`.
  Review [premise verification](execution.md#premise-verification) before
  choosing `"data"` or `"trust"`.
- Re-emit SQL before comparing plans. [Rule set v2](language.md#rewrite-rules)
  is the default on PostgreSQL and MySQL. Use `--rewrite-rules off` to
  compare forms. Recheck declared keys before running generated SQL
  yourself, especially on SQLite pages that rely on uniqueness.
- Review the [DuckDB Arrow resource limits](spec/duckdb-arrow-route-v1.md#resources)
  if several queries share a host. The defaults allow 1 GiB of captured
  columns, 2 GiB of engine memory and up to four threads.
- Keep `pietto==0.2.8` to work with its [bundles and jobs](#bundles-saved-jobs-and-processes).
  New workspaces use format v8. A v7 workspace still opens in 0.2.9,
  but older clients refuse v8. Check the new `failure` field on save and
  relay replies and review any matching on diagnostic text.

## Moving from 0.2.7 to 0.2.8

Compile every query again, also one whose rows looked right: most changes
below repair MySQL answers that were wrong without an error.

### Servers, contracts and what 0.2.7 stored

Pietto 0.2.8 accepts PostgreSQL `18.7` and MySQL `8.4.13` (image `8.4.13.1`),
not `18.6` and `8.4.12`. Take [these steps](release-notes.md#accept-postgresql-187-and-mysql-8413-in-place-of-186-and-8412)
in order:

1. Finish with 0.2.7 the jobs that wait for `recover`; it refuses the new
   servers. Keep that environment to read what it saved.
2. Update the servers, also one that only runs SQL from an earlier Pietto.
   The old ones lose rows by themselves.
3. Write `"release": "18.7"` or `"8.4.13"` in each emission contract. An old
   one is BLOCKED with PIE-B1003 `target_release_mismatch`. Give a PostgreSQL
   `varchar` or `char(n)` column [its own storage](release-notes.md#name-varchar-charn-and-mysql-text-columns-in-an-emission-contract),
   `pg_varchar` or `pg_char`: declared `pg_text`, a `char(n)` column is refused at
   run time (PIE-R2007), and on `postgres_adbc` a `varchar` one too (PIE-R3005).
4. Compile each query, and export each bundle, again. `load_bundle` refuses a
   0.2.7 bundle with PIE-R1005, and calls on its saved jobs, other than
   `inspect_job`, give PIE-R1009 `job_code_mismatch`. A bundle now
   [holds the source](release-notes.md#a-query-bundle-carries-what-the-compiler-read-and-a-load-compiles-it)
   of every module that the query's module imports: check who may read it.
5. On `mysql_rows`, a save of 0.2.7 that ended `FAILED` can still
   [read as complete](release-notes.md#a-save-on-mysql-whose-last-batch-is-refused-is-no-longer-a-complete-capture).
   Use it only if the save ended `COMPLETED`. Save again also a completed
   result of a MySQL query that the tables below name, and what
   [`save_recoverable` or `recover`](release-notes.md#save-the-rows-that-execute-returns-with-save_recoverable)
   saved from MySQL for an `intersect all`, an `except all`, an `any` over a table with
   an outer JOIN, or a grouped or `distinct` table behind one: their rows can be wrong.

6. Unset `OPENSSL_ia32cap` and `OPENSSL_armcap`: with either one set, even to an empty
   value, `import pietto` fails. The first TLS message of a connection is
   [1.2 KB larger](release-notes.md#tls-through-aws-lc-with-a-post-quantum-key-exchange),
   which an old firewall or proxy can refuse.

### Results that change

Each line was run with both versions on one MySQL 8.4.13 server. In this
table PostgreSQL's rows change only where the line says so.

| Program (fields as declared in the notes) | Rows with 0.2.7 | Rows with 0.2.8 |
| --- | --- | --- |
| `Decimal(12, 0)` 25000000000 `==` `Decimal(12, 2)` 9999999999.99 in a [JOIN of a file](release-notes.md#a-computed-decimal-has-one-type-on-every-database) | the pair matches | no row |
| `coalesce(day, due) == "2024-02-01"` and the same with `"2024-02-01 00:00:00"` in [a file](release-notes.md#compare-a-date-or-a-timestamp-with-texts-on-mysql-without-lost-rows) | no row | ids 1, 2 |
| `where people.mentor == tickets.person` after [a `full join`](release-notes.md#keep-the-condition-of-an-outer-join-on-mysql-when-a-reader-compares-its-columns) | 3 rows | 1 row |
| A `left join` to a table that itself has [a `left join` and an `inner join`](release-notes.md#return-the-right-rows-on-mysql-from-a-relation-with-an-outer-join-and-another-join) | person 2 twice | each person once |
| `where k.found is None` after a `left join` to [a table with `found = 1`](release-notes.md#keep-computed-columns-none-where-an-outer-join-finds-no-row-on-mysql) | no row | id 2 |
| `region not in r`, `r` a [`union distinct`](release-notes.md#keep-none-and-filters-in-mysql-membership-tests) that holds None | id 2 | no row |
| `min(level) window(order by level rows unbounded preceding)` over [None, 5, 7](release-notes.md#find-min-and-max-of-a-mysql-window-ordered-by-the-same-value) | None, None, None | None, 5, 5 |
| `sum(level)` over [`rows between 1 preceding and 1 preceding`](release-notes.md#give-an-empty-frame-on-mysql-over-a-relation-of-one-constant-row) of one row by its key | 30 | None |
| `max(id)`, `count()` with `where discount == 0.0`, [an index and -0.0](release-notes.md#find-both-zeros-of-a-float-where-mysql-reads-an-index-in-order) | None, 0 | 39, 39 |
| `right join t on r.b2 == 1 and r.b5 == 2 and r.id > t.id` with [indexes on `b2` and `b5`](release-notes.md#keep-mysql-from-losing-rows-of-a-join-between-two-indexes) | 543 rows | 62,641 rows |
| `max(price)` by `item`, `where coalesce(price <= 5, False)`, with [an index on `(item, price)`](release-notes.md#keep-each-group-of-a-mysql-query-where-an-index-serves-it) | 4 groups | 10 groups |
| `row_number` over tied rows in [a table that a query reads twice](release-notes.md#read-a-relation-more-than-once-on-mysql-without-losing-rows) | a row has two numbers | one number |
| `nullif(-1.5, ratio) is None` in [a file](release-notes.md#read-nullif-of-a-computed-constant-in-mysql-single-files) | ids 1, 2 | id 2 |
| `contains("ab", name)` for `"A"` and `"b"` in [a file](release-notes.md#search-and-replace-text-alike-on-mysql-and-sqlite) | both | `"b"` |
| `lower("ȺBC")` | `ⱥ` | [`ⱥbc`](release-notes.md#mysql-lower-and-upper-return-the-whole-text) |
| `group by k, region`, `order by k, region`, `limit 1` with [constant `k`](release-notes.md#order-by-a-constant-group-key), also PostgreSQL | region `b` | region `a` |
| `round(1.25, 4)` | `1.25` | [`1.2500`](release-notes.md#a-computed-decimal-has-one-type-on-every-database) |

These statements now fail, on MySQL where nothing else is said, instead of giving a value:

| Program | 0.2.7 | 0.2.8 |
| --- | --- | --- |
| [`amount / quantity`](release-notes.md#an-int-division-fails-on-a-zero-divisor-on-mysql-too), and with [`Float`](release-notes.md#a-float-division-fails-on-a-zero-divisor-on-mysql-too), by 0 | None | error 1690; write `amount / nullif(quantity, 0)` |
| [`sum(level)`](release-notes.md#float-totals-on-mysql-one-zero-and-averages-without-a-sum-of-squares) of 1.7e308 twice | 0.0 | error 1690 |
| [`add_months(due, 1)`](release-notes.md#add_months-fails-where-its-result-is-no-pietto-date) for 9999-12-15 | None; PostgreSQL gave 10000-01-15 | an error on both |
| A computed `Decimal`, and in a file a `sum`, that [needs more than 38 digits](release-notes.md#a-computed-decimal-has-one-type-on-every-database), as a `sum` of `Decimal(38, 2)` past 10^36, or on PostgreSQL 10000000000 `*` 10000000000 of two `Decimal(38, 10)`: **on PostgreSQL too**, there also in projects | the right value | numeric overflow on PostgreSQL, error 1690 on MySQL; `round` an operand first |
| [`lpad(code, width, "0")`](release-notes.md#mysql-lpad-takes-any-text-and-width) of more than 16,777,216 characters | None | an error |
| `amount * -(-2)` [past `Int`](release-notes.md#fail-on-overflow-after-a-double-negation-on-mysql) | the row | error 1690 |

To leave such rows out, [filter them](release-notes.md#a-where-keeps-a-mysql-row-from-failing-the-statement)
in the table that divides or before it: `where quantity != 0` is enough, also where a
later query tests the quotient. On MySQL a filter that reads another relation (`any`, `in`),
a parameter or another table's column [is not](language.md#filtered-values): write the
`nullif` there. MySQL can also compute, and fail for, a column that no later query reads. A `Decimal` `/` by 0 still gives None on MySQL, and fails on
PostgreSQL. DuckDB has the same date limit.

On PostgreSQL `Float` [totals](release-notes.md#float-totals-on-mysql-one-zero-and-averages-without-a-sum-of-squares) change in a
single file over a column of another type: a `sum` over `real` is added in
double precision (1.0000000149011612 for ten times 0.1, was 1.0000001), and one
over `bigint` shows `4294967298.0`. A `sum` of only -0.0 is 0.0, and an `avg` that
rounds to zero fails.

More MySQL answers change with [two compared types](release-notes.md#compare-two-types-on-mysql-without-wrong-rows),
[`intersect` and `except`](release-notes.md#return-the-right-rows-of-intersect-and-except-on-mysql),
[`any` in an outer JOIN](release-notes.md#keep-the-rows-of-an-outer-join-with-an-existence-test-on-mysql),
[a top-k `let` or an asof JOIN](release-notes.md#return-the-right-rows-on-mysql-from-a-join-beside-a-joined-top-k-let-or-an-asof-join),
[`limit` after such a JOIN](release-notes.md#return-every-row-of-order-by-and-limit-after-a-mysql-join-that-drops-rows),
[parameters of a relation read twice](release-notes.md#bind-each-value-of-a-relation-read-more-than-once-on-mysql-where-it-belongs),
[other relations of a file](release-notes.md#read-the-other-relations-of-a-file-correctly-on-mysql),
[`Float` keys](release-notes.md#mysql-groups-deduplicates-and-partitions-by-a-float-with-one-zero),
[`Float` equality](release-notes.md#compare-two-float-columns-anywhere-on-mysql) and
[products near zero](release-notes.md#float-arithmetic-at-every-position-on-mysql),
[`Float` columns of exact numbers](release-notes.md#read-every-computed-float-column-as-the-type-that-mysql-gives-it),
[`Decimal` totals past 65 digits](release-notes.md#refuse-mysql-sums-and-averages-of-decimal-values-that-mysql-clamps),
[a `let` with an `in` in its `select`](release-notes.md#read-the-first-rows-for-each-outer-row-on-mysql), also on PostgreSQL,
and [`replace` by a longer text](release-notes.md#projects-take-more-date-text-rounding-and-window-distribution-forms).
On DuckDB [one `range` frame](release-notes.md#count-every-row-of-a-duckdb-range-frame-that-ends-before-the-current-row) does.

### Programs refused now

| Program | Write instead |
| --- | --- |
| [`coalesce(sum(orders.amount), 0)`](release-notes.md#refuse-an-aggregate-inside-a-composition-that-a-join-may-repeat) in a file whose JOIN may repeat orders (it gave 40 for 30): PIE-S2381 | Aggregate in a table of its own, then join it. |
| MySQL file: a [`sum`, or an `avg` with `group by`, over more than 46 digits](release-notes.md#refuse-mysql-sums-and-averages-of-decimal-values-that-mysql-clamps), as of a `Decimal(60, 0)` field: PIE-B1000 | Declare no more digits than the values have, such as `Decimal(38, 0)`. |
| MySQL project: an [`intersect` or `except` read twice](release-notes.md#read-a-relation-more-than-once-on-mysql-without-losing-rows) by a query, whose rows hold no `Float`: by two JOINs, as an input of a `full join`, or as an operand of an `Int` `/` or `%`: PIE-B1003 `relation_read_limit_exceeded` | Read it once in `table w:` with `from common` and `select distinct id, key`, and read `w`. |
| MySQL, [`save_recoverable` and `recover`](release-notes.md#save-the-rows-that-execute-returns-with-save_recoverable): an `intersect all` or `except all` of four or more inputs (some with three), and a query that reads a relation with a `limit`, a `row_number` or a similar window, or a parameter [twice](release-notes.md#read-a-relation-more-than-once-on-mysql-without-losing-rows): PIE-R1004 | `save`. |
| PostgreSQL: `same_value` in a JOIN `on` over a [`Text` field whose column is `uuid` or an enum](release-notes.md#a-join-on-same_value-everywhere-that--stands) in a file: the server fails | Declare the field with its column's type, or cast the column in a view. |
| A `def` named [`second`, `microsecond`, `quarter`, `weekday`, `day_of_year`, `iso_year`, `iso_week` or `months_between`](release-notes.md#check-calendar-parts-months_between-and-more-date_trunc-units): PIE-S2398 | Another name; these are built-in functions now. |
| `Decimal` [`*` with more than 38 decimal places](release-notes.md#a-computed-decimal-has-one-type-on-every-database), as `amount * price * rate` of two `Decimal(38, 18)` and a `Decimal(20, 10)`: PIE-S2116. On MySQL also a product of two wide ones, as of two `Decimal(38, 10)` or two totals: PIE-B1000 | `round(amount * price, 15) * rate`; on MySQL declare no more digits than the values have, such as `Decimal(24, 10)`. |
| MySQL project, bind-safe: [`%` of a conditional that can be None](release-notes.md#an-int-division-fails-on-a-zero-divisor-on-mysql-too), as `(a if a > 5 else None) % 2`: PIE-B1003 `binary_operator_not_admitted` | `let p = (a if a > 5 else None)`, then `p % 2`. |
| PostgreSQL: [`exclude ties`](release-notes.md#refuse-the-exclude-ties-frames-that-postgresql-misreads) with `first_value`, `last_value` or `nth_value` over a `rows` frame that leaves out the current row | `exclude group`, which keeps the same rows there. |
| Project, a query with a JOIN and `group by`: a window that reads [a name that an output and an input field share](release-notes.md#a-project-refuses-an-ambiguous-name-in-a-window-over-joined-groups), as `rank() window(order by cat)` with `cat = max(a.price)`; an `order by` of several keys that names such an output: PIE-S2102 or PIE-S2335 | Give the output a name of its own. |
| Project: [`first` or `last`](release-notes.md#first-and-last-need-a-proven-order-over-every-project-input) over a table that has a JOIN, or that reads `values`, a set, a table function or a graph walk, with any `order by`: PIE-S2104 | In a table: `n = row_number() window(partition by k order by id)`; read it with `where n == 1`. |
| SQL [larger than the server can plan](release-notes.md#refuse-sql-that-grows-past-what-the-server-can-plan), [64 nested SELECTs or a long chain of divisions on MySQL](release-notes.md#refuse-sql-past-the-limits-of-a-mysql-statement), [64 MiB from one file](release-notes.md#limit-the-sql-that-one-file-emits), or [a million expressions](release-notes.md#test-the-limits-of-a-statement-before-its-text-is-written) from `def`, `max` and `min` calls | Fewer chained `let` bindings and tables. |
| Change blocks: [`pg_` names](release-notes.md#refuse-change-statements-that-reach-postgresqls-own-tables) and [hidden characters](release-notes.md#refuse-hidden-characters-in-change-text) | `app.pg_notes`; visible text. |

### SQL text, words and speed

- **MySQL SQL.** Every query starts with [`SET_VAR(optimizer_switch=...)`](release-notes.md#pin-the-optimizer-switches-that-a-mysql-querys-rows-depend-on):
  keep the comment, also in a statement that reads a view made from this SQL. Exact results are converted
  to their [`Decimal` type](release-notes.md#a-computed-decimal-has-one-type-on-every-database), on PostgreSQL too.
- **PostgreSQL and DuckDB SQL.** [`Float` averages](release-notes.md#float-totals-on-mysql-one-zero-and-averages-without-a-sum-of-squares),
  [text ranges](release-notes.md#emit-a-text-range-that-postgresql-accepts) and
  [DuckDB stages](release-notes.md#duckdb-stages-are-fenced-only-where-a-computation-is-shared) have new text. SQLite SQL
  of accepted programs is the same. `emit-change` writes a
  [collation or a `CHECK`](release-notes.md#create-change-tables-whose-text-and-bool-columns-hold-piettos-values) for text and `Bool` columns.
- **Detail words.** Scripts that compare `subject.detail` of
  [project SQL](release-notes.md#one-scheme-for-the-detail-words-of-project-sql-emission) or `failure.detail` of
  [execution](release-notes.md#run-time-detail-words-follow-one-scheme) need the new words, and
  [messages](release-notes.md#messages-name-the-rule-and-the-way-past-it) changed. Most codes stay; some of `load_bundle` and of a refused `Decimal`, `lpad` or window value do not.
- **Slower on MySQL.** Most queries take as long as before. These can take longer, over rows by the hundred thousand unless the line says more:

  | Query | Time against 0.2.7 |
  | --- | --- |
  | Reads a stored relation [twice or more](release-notes.md#read-a-relation-more-than-once-on-mysql-without-losing-rows) | 1 to 3 times; where the reads could pick different tied rows, 0.9 s for 0.5 ms: end the `order by` with a unique key |
  | A JOIN or `any` on [more than equalities](release-notes.md#keep-mysql-from-losing-rows-of-a-join-between-two-indexes) | 1 to 1.55 times, up to 40 without an index on both columns together |
  | `min`, `max`, `distinct` or `count_distinct` by group, under a condition [other than plain comparisons](release-notes.md#keep-each-group-of-a-mysql-query-where-an-index-serves-it) | 0.2 to 0.3 s for 1 ms over 1,000,000 rows in 10 groups |
  | Tests a quotient of columns of [both tables of a JOIN](release-notes.md#a-where-keeps-a-mysql-row-from-failing-the-statement) | 2.3 to 6.3 times |
  | A JOIN beside [a top-k `let` or an asof JOIN](release-notes.md#return-the-right-rows-on-mysql-from-a-join-beside-a-joined-top-k-let-or-an-asof-join) | 0.8 to 2.6 times; the first rows of an asof JOIN from an index 0.5 s for 8 ms |
  | [`intersect` and `except`](release-notes.md#keep-mysqls-intersect-and-except-from-failing-by-chance) past `tmp_table_size` | 1.4 to 5.3 times; a [`where` on one](release-notes.md#return-the-right-rows-of-intersect-and-except-on-mysql) 0.5 to 1.8 s for 1 ms |
  | Tests an indexed `Float`: [`x == 0.0`, or `x == wanted` of a header parameter](release-notes.md#find-both-zeros-of-a-float-where-mysql-reads-an-index-in-order), [`x in r`, or an `any` that compares two](release-notes.md#compare-two-float-columns-anywhere-on-mysql); groups by one | about 0.1 s for 1 ms where many rows hold the value or the table is large; the groups 2.2 times |
  | Divides each row [by a field](release-notes.md#an-int-division-fails-on-a-zero-divisor-on-mysql-too) or [a `Float`](release-notes.md#a-float-division-fails-on-a-zero-divisor-on-mysql-too); [`add_months`](release-notes.md#add_months-fails-where-its-result-is-no-pietto-date) | up to 2.3 times; `add_months` 6 times, 2 s for 0.4 s over 1,000,000 rows |
  | A window over a [frame after the current row](release-notes.md#give-an-empty-frame-on-mysql-over-a-relation-of-one-constant-row) | 1.3 to 2.3 times |
  | [`max(x)` or `min(x)` over a `rows` frame of a window ordered by `x`](release-notes.md#find-min-and-max-of-a-mysql-window-ordered-by-the-same-value) | 13 times for a frame of 100 rows; from the current row to the end 5.8 s for 11 ms over 10,000 rows, growing with their square: write `order by x desc rows unbounded preceding` |
  | A `full join` whose [`where` compares columns of both tables](release-notes.md#keep-the-condition-of-an-outer-join-on-mysql-when-a-reader-compares-its-columns) | 3.4 s for 25 ms where the `on` matches many rows; write `inner join`, which gives the same rows |
  | Project: tests a value such as [`price * (100 - coalesce(off, 0))`](release-notes.md#a-condition-on-a-sum-still-makes-an-inner-join-of-a-mysql-left-join) of the table that a `left join` adds | 10 times and more; write `inner join` there, which gives the same rows |
  | Project: [`add_months`](release-notes.md#a-condition-on-a-sum-still-makes-an-inner-join-of-a-mysql-left-join) of a value that a LEFT or RIGHT JOIN adds from a relation with a filter and no field that is never None | 1.6 s for 0.05 s over 2,000 and 20,000 rows: select the key of that relation as well |
  | [`lower` and `upper`](release-notes.md#mysql-lower-and-upper-return-the-whole-text) | up to 5 times; an index on `(LOWER(email))` is not used |
  | [`save_recoverable`](release-notes.md#save-the-rows-that-execute-returns-with-save_recoverable) of an `intersect all` or `except all` | 19 to 31 s for less than 1 s with some hundred equal rows, past the 10 s limit: use `save` |

- **Other times.** The PostgreSQL routes run a [very large statement without JIT](release-notes.md#run-large-postgresql-statements-without-jit):
  one that failed after 200 s takes 3, and one over 40,000,000 rows 12.2 s for 5.0. Loading a bundle takes
  [as long as a compile](release-notes.md#a-query-bundle-carries-what-the-compiler-read-and-a-load-compiles-it).
- **Accepted now.** More [Decimal arithmetic](release-notes.md#a-computed-decimal-has-one-type-on-every-database),
  [constants](release-notes.md#top-level-constants-in-projects), [parameters](release-notes.md#header-parameters-stand-wherever-a-literal-can),
  [`varchar` and `char` columns](release-notes.md#name-varchar-charn-and-mysql-text-columns-in-an-emission-contract),
  [forms beside JOINs](release-notes.md#scalar-forms-wherever-a-join-query-has-a-condition) and
  [SQLite forms](release-notes.md#joins-arithmetic-and-sums-in-sqlite-single-files). New commands:
  [`explain --lineage`](release-notes.md#column-lineage) and [`contract`](release-notes.md#draft-and-check-emission-contracts-offline);
  new block: [`check`](release-notes.md#declare-data-rules-with-check-blocks); new extra: [`analytics`](release-notes.md#install-the-python-analysis-libraries-together).

## Moving from 0.2.6 to 0.2.7

- Keep the original environment for old bundles and saved jobs. In a new
  environment, install `pietto==0.2.7` with the [extras](interop.md#installing)
  you use. Check the pandas and Polars pins, restart the editor server and
  recompile from source.
- Check each project and emit its SQL for each target. Review
  [integer arithmetic and Decimal result widths](numeric-types.md),
  especially near overflow and for all-NULL groups. Update snapshots
  for independent sort-key errors, [left join warnings](../examples/README.md#which-customers-should-stay)
  and suggestions to use a grouped alias.
- If a package changes, verify its source and update the
  [dependency pins](project-package.md#laying-out-a-package-root-project)
  up to the root. Pietto projects have no separate dependency lock file.
- Verify declared unique keys before relying on them. The PostgreSQL
  and MySQL execution routes offer `verify_keys=True` for qualifying
  joins with aggregates. The default remains off.
- Keep `change` out of read-only workflows. Inspect one block at a time
  with `emit-change`. The [migration tools](../tools/pietto-review/README.md)
  have their own build and require fresh approval for revised proposals.

## Install and platforms

- **CPython 3.13 or later (`0.2.4`).** `0.2.4` dropped CPython 3.12, on
  which an installer may silently keep or pick `0.2.3`. Pin the version, as
  in `python -m pip install "pietto==0.2.10"`, so that an install on an interpreter or
  platform without a `0.2.10` wheel fails instead
  ([installing a release](project-package.md#installing-a-release)).
- **Four native wheels and no sdist (`0.2.4`).** The wheels are for Linux
  x86-64 and aarch64 with glibc 2.28 or later, macOS arm64 11.0 or later
  and Windows x86-64. Free-threaded CPython, other Python implementations,
  musl, glibc before 2.28, macOS before 11.0, macOS x86-64 and Windows
  arm64 may get `0.2.3` or nothing. PyPI provides no source distribution
  for these native releases
  ([native wheels](release-notes.md#native-wheels-for-four-platforms-and-no-sdist)).
- **What is verified (`0.2.3`, `0.2.4`).** The compiler and CLI are
  qualified with CPython 3.13 and 3.14 on Linux x86-64; `0.2.4` dropped
  the CPython 3.12 cells. Linux aarch64 and macOS arm64 install and are not
  verified. Windows x86-64 is compile-only with CPython 3.13, as since
  `0.2.3`. [Both PostgreSQL routes](release-notes.md#the-postgresql-routes-refuse-on-windows-before-connecting)
  refuse on Windows before connecting. See the [platform table](spec/support-matrix-v1.md#interpreters-and-platforms)
  for all routes.
- **Extras (`0.2.4`).** The extras keep their names. Each `execute-*`
  extra pins PyArrow, and `execute-postgres-adbc` also
  `adbc-driver-postgresql`, since the wheel carries the PostgreSQL, MySQL
  and DuckDB clients and the ADBC driver manager; this replaces `0.2.3`'s
  pins of `psycopg[binary]`, `mysql-connector-python`, `duckdb` and
  `adbc-driver-manager`. As before, `arrow` pins PyArrow and each
  `interop-*` extra only its own library, so install an `interop-*` extra
  beside `arrow` ([Python interoperability](interop.md#installing)). Install
  each extra you use again with the new version, for example
  `python -m pip install "pietto[execute-postgres]==0.2.10"`. `antlr4-python3-runtime`,
  `psycopg`, `psycopg-binary`, `mysql-connector-python` and `duckdb` stay
  installed after an in-place upgrade. Check other packages before
  removing them.

## Python code

- **Removed names (`0.2.4`).** `parse_source(...).ast`, `pietto.semantic`,
  `pietto.ir`, `pietto.sql.emit_postgres_sql`, `pietto.generated` and
  `pietto.indentation` are gone and raise `ModuleNotFoundError`,
  `ImportError` or `AttributeError`; `0.2.3`'s documentation had marked
  them deprecated. Compile with `pietto emit-sql FILE --dialect postgres`
  or, for a project, `pietto.compiler.compile_sql(...)`, and read
  `pietto.parser_api.parse_source(source).diagnostics` for diagnostics alone
  ([the removed names](release-notes.md#the-python-implementation-is-retired)).
- **The VS Code extension's sync script (`0.2.4`).** Its tool contract
  holds only in `0.2.3`
  ([the sync script](editor-lsp.md#the-sync-scripts-tool-contract-023-only));
  the wheel carries the alpha
  [vocabulary file](editor-lsp.md#the-vocabulary-file-alpha) instead.
- **Result classes (`0.2.4`).** `ResultBatch`, `ResultHandle`, `SavedRead`
  and `VerifiedExport` are classes of the extension module, with the same
  names, signatures and data; a `VerifiedExport` behaves differently as a
  Python object
  ([known differences](release-notes.md#known-differences-from-023)).

## Bundles, saved jobs and processes

- **Never migrated (every release).** `load_bundle` refuses a bundle made
  by an earlier release with PIE-R1005, and every call but `inspect_job`
  refuses such a saved job with PIE-R1009 `job_code_mismatch`. Restart every
  process that imported Pietto once the new release is installed.
  Recompiling, reading saved results and running again stay apart:
  recompile from source to make new records, read retained bundles and
  saved jobs in an exact environment of the release that made them, and
  run again as a new database execution
  ([installing a release](project-package.md#installing-a-release),
  [bundles and saved jobs](spec/compatibility-policy-v1.md#bundles-and-saved-jobs)).
- **Job locks (`0.2.5`).** In `0.2.4`, opening a SQLite file in another
  thread could make a just-released lock appear busy. A new claim now
  waits for that check to finish. Keep handling PIE-R1009 for a lock
  another caller still holds ([job lock repair](release-notes.md#a-job-lock-that-the-process-released-is-free)).

## Source, SQL and projects

- **`pietto fmt` (`0.2.3`).** `fmt` normalizes the spaces inside a line, so
  where `pietto fmt --check` runs, run `pietto fmt --write`, or
  `pietto fmt --write --project ROOT`, once; the program does not change.
- **Joined aggregates (`0.2.3`).** Check and emit again: an aggregate over
  a JOIN that could count a row twice is refused, with PIE-S2333 in a
  project and PIE-S2381 in a single file
  ([grouped queries](release-notes.md#a-grouped-query-is-keyed-by-its-group-by-items)),
  and so is an aggregate over the `Float` side of an `on` that compares a
  `Float` with an `Int` or `Decimal` key
  ([the `Float` key repair](release-notes.md#a-float--an-int-or-decimal-key-no-longer-matches-the-key)).
- **MySQL SQL (`0.2.3`).** Compare the MySQL SQL you keep: single-file
  `Timestamp` values are `DATETIME(6)`, `nullif` of `Timestamp` values,
  and of `Date` values in single files, keeps its type, single-file `year`
  is a signed `BIGINT`, and a project `count` of a `Float` operation
  computes its argument. Under a tight `resource_limits.sql_bytes`, such a
  project query that verified before can be BLOCKED
  ([against 0.2.2](release-notes.md#breaking-changes-and-repairs-against-022)).
- **Premises of the server routes (`0.2.9`).** Replace `verify_keys` on
  `PostgresDeploymentPremise` and `MySQLDeploymentPremise`: `verify_keys=False`
  is `verify="trust"`, and `verify_keys=True` is `verify="data"`, which also
  checks the fields that are never `None`. The new default, `verify="catalog"`,
  refuses an attempt whose query relies on a NOT NULL or a unique key that the
  database's catalog does not prove ([Premise
  verification](execution.md#premise-verification)).
- **Workspaces (`0.2.9`).** `create_workspace` now creates a workspace of
  format v8, which keeps [why a run
  failed](execution.md#why-a-saved-or-relayed-run-failed). An earlier Pietto
  refuses it with `PIE-R1009`, so let each environment use workspaces of its
  own. A v7 workspace still opens.
- **Exact numbers (`0.2.9`).** A number with a dot is an exact `Decimal`:
  `0.5` was a `Float`. A result of such numbers, `Int` and `Decimal` values
  reaches Python as `decimal.Decimal`. Beside a `Float` its value is the same as
  before. So is that of a quotient such as `5.0 / 9`, except in a MySQL file, which
  cut it to about nine decimal places and now reads the nearest binary value; a
  `Float` compared with such a quotient there can change sides. Where a query needs the
  binary value itself, write `Float(0.5)`: in a SQLite single file, which has no
  `Decimal`, and for a saved result whose column must stay a `Float` ([Number
  literals](language.md#number-literals)).
- **The place of `None` in an order (`0.2.9`).** `None` sorts last in both
  directions on every target. Review each ascending `order by` for MySQL and each
  descending one for the other targets whose key may be `None`, in relations,
  windows and `string_agg`, above all beside a `limit` or a `row_number()`; write
  `nulls first` after the key to keep the old rows
  ([The place of `None` in an order](language.md#the-place-of-none-in-an-order)).
- **Rows that tie in an order (`0.2.9`).** A `limit`, a `row_number`,
  `ntile`, `lag`, `lead`, `first_value`, `last_value` or `nth_value` window, an
  aggregate over a `rows` frame, a `string_agg` and a `collect` are refused where
  the rows that tie in their order could change the result, with PIE-S2389,
  PIE-S2104 or PIE-S2804. Check each project; each message names the fields that
  end the order. The rows of a query that you change this way are among those that
  it could return before
  ([Rows that tie in an order](language.md#rows-that-tie-in-an-order)).
- **DuckDB contracts (`0.2.3`).** A DuckDB emission contract names release
  `2.0.1`; one that names `2.0.0` is BLOCKED with PIE-B1003
  `target_release_mismatch`.
- **`min` and `max` of a `let` in a `schema_version = 1` project
  (`0.2.3`).** They are typed as aggregates, as in a single file, so a
  projection without an aggregate beside one, as `z = amount` beside
  `m = max(w)`, is PIE-S2312.
- **`explain --project` (`0.2.5`).** It writes
  `pietto.project-relation-columns.v1` for every project
  ([project relation columns](spec/project-relation-columns-v1.md)).
  `pietto.project-explain.v1`, the evaluation of `[capability_environment]`,
  whose structure alone is still checked, and the pg_trgm and pgvector
  catalogs are gone; to pin a package, use
  [`pietto package pack`](project-package.md#laying-out-a-package-root-project).
- **Package-root projects (`0.2.5`).** `check --project` checks a
  `schema_version = 4` root with its whole package tree, which `0.2.4`'s
  `explain --project` parsed without checking, so run it once. A root may
  leave out its own `[package] sha256`; one that keeps it needs a new pin
  after `fmt --project --write` changes a module, and every
  `[[dependencies]]` pin stays mandatory
  ([an optional root package pin](release-notes.md#an-optional-root-package-pin)).
- **Window count literals in a project (`0.2.6`).** A project refuses an
  `ntile` count, a `lag` or `lead` offset or an `nth_value` position
  written as an `Int` literal above 9223372036854775807 with PIE-S2104, as
  a single file does, and the error blocks every table and query of the
  project; write the literal within the signed 64-bit range
  ([window count literals](release-notes.md#window-count-literals-beyond-signed-64-bits-in-a-project)).

## Execution

- **Native clients (`0.2.4`).** The [implementation notes](release-notes.md#the-python-implementation-is-retired)
  restate three contracts. Pietto supplies CLI usage text for supported
  Python versions, checks server certificates with its own TLS clients
  and uses the wheel's SQLite for files, the job store and reference sinks.
  The restatement itself requires no changes. Check the repairs below.
- **`mysql_rows` certificates (`0.2.4`).** `mysql_rows` trusts only the
  caller's `ca_file`, no longer the system's CA store as well, and refuses
  a server certificate that names the host only in its common name or that is
  its own CA, as `openssl req -x509` makes it by default
  ([`mysql_rows`](release-notes.md#mysql_rows-trusts-only-the-callers-ca-file)).
  `postgres_rows` with a `ca_file` refuses such certificates too, and
  `postgres_adbc` accepts them.
- **SQLite (`0.2.4`).** `sqlite_file` and the job store run and check the
  wheel's own SQLite, so on Linux x86-64 the interpreter's SQLite no longer
  matters, and a SQLite file that the calling process itself holds open is
  refused.

## Scripts that compare outputs

- **Expected outputs (`0.2.3` to `0.2.6`).** Update the expected
  diagnostics, JSON and SQL of scripts that compare them exactly. `0.2.3`
  gave some refused programs other codes, details or locations, MySQL
  reader refusals PIE-R2007 or PIE-R3004, and LF line ends on Windows CLI
  stdout; after a syntax error, `0.2.4` can report other diagnostics with
  the same codes; `0.2.5` rewords several refusals
  ([against 0.2.4](release-notes.md#breaking-changes-and-repairs-against-024));
  and `0.2.6` rewords the import hints of PIE-S2103 and PIE-S2705 and the
  error of an `--all` selection that matches no owner
  ([against 0.2.5](release-notes.md#breaking-changes-and-repairs-against-025)).
  A release's notes list the differences known when it is made, and a
  later release's notes list one found afterwards. `0.2.6`'s notes add
  three ([the PostgreSQL routes on Windows](release-notes.md#the-postgresql-routes-refuse-on-windows-before-connecting),
  [the `pietto lsp` traceback](release-notes.md#pietto-lsp-writes-no-traceback-after-an-internal-error),
  [documentation corrections](release-notes.md#documentation-corrections)):
  since `0.2.4`, `postgres_adbc` on Windows refuses with PIE-R2003
  where `0.2.3` gave PIE-R3999, and `pietto lsp` writes no traceback after
  an internal error; and `0.2.5` dropped more refusals of
  `explain --project` with the evaluation of `[capability_environment]`
  than its notes name.
- **Known differences (`0.2.3`, `0.2.4`).** Beyond the items above,
  `0.2.4` lists the inputs and behaviours that differ from `0.2.3`, among
  them nesting limits, the ADBC driver's `RECORD` check, a DuckDB error
  after the first chunk, which comes before any batch, and when
  `pietto lsp` answers
  ([known differences from 0.2.3](release-notes.md#known-differences-from-023)),
  and `0.2.3` states three nesting bounds
  ([upgrading from 0.2.2](release-notes.md#upgrading-from-022)).

## Staying on an older release

`pip install "pietto==0.2.9"`, `"pietto==0.2.8"`, `"pietto==0.2.7"`, `"pietto==0.2.6"`, `"pietto==0.2.5"`, `"pietto==0.2.4"`, `"pietto==0.2.3"` or
`"pietto==0.2.2"`, with an extra as in
`pip install "pietto[execute-postgres]==0.2.5"`, keeps that release's
behaviour. `0.2.3` is the last release for CPython 3.12.

See the checklists for [0.2.9](#moving-from-028-to-029) and
[0.2.8](#moving-from-027-to-028), `0.2.7`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-026)
and [upgrading steps](release-notes.md#upgrading-from-026), `0.2.6`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-025)
and [upgrading steps](release-notes.md#upgrading-from-025), `0.2.5`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-024)
and [upgrading steps](release-notes.md#upgrading-from-024), `0.2.4`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-023)
and [upgrading steps](release-notes.md#upgrading-from-023), and `0.2.3`'s
[breaking changes](release-notes.md#breaking-changes-and-repairs-against-022)
and [upgrading steps](release-notes.md#upgrading-from-022).
