# Import existing SQL

`pietto import` reads SQL that you already have. It lists the SQL files of a
directory, converts one report or a built dbt project into a new Pietto project on the
same target, or one report into a new module of a project that you have. It also converts
[a SQL Server report](#convert-a-sql-server-report) to one of Pietto's four targets and compares
two emission contracts or the rows of two result files. It connects to nothing, runs no SQL and
changes no file that it reads, but for
[new entries in the contract of your project](#add-a-report-to-a-project). Keep the existing pipeline
running until you have independently checked the result, permissions and downstream
consumers.

`pietto import` is new in `0.2.9`, and its T-SQL input in `0.2.10`. All of it is alpha: its commands,
options, JSON and `review.json` can change in any release. The release notes say so when they do.

| Command | What it does | Exit code |
| --- | --- | --- |
| `pietto import scan PATH` | [Lists SQL files](#read-an-inventory) and says where each one stops parsing | 0, also when a file does not parse |
| `pietto import convert FILE.sql` | [Converts one SELECT statement](#try-one-report) into a new project, or [into a module](#add-a-report-to-a-project) of one | 0 converted and VERIFIED, 1 refused, also with [`--draft`](#write-a-draft) |
| `pietto import dbt PROJECT` | [Converts a dbt project](#convert-a-dbt-project) into a new project | 0 every model converted, 1 some or all refused |
| `pietto import compare-contracts BEFORE AFTER [KEYS]` | [Compares two contracts](#compare-two-contracts) | 0, also when they differ |
| `pietto import compare-results A B` | [Compares the rows of two result files](#compare-two-results) | 0 equal, 1 different |

Each command exits with 2 for an input error, such as a file that it cannot read or
a [fault of the contract](#read-a-refusal).
`scan`, `convert`, `dbt` and `compare-results` print text, or with `--format json` one
`pietto.import.v1` document. The reviews of scripts, plans and approvals stay in the
separate [review tools](../tools/pietto-review/README.md).

## Try one report

From the [root of a checkout](../examples/README.md#get-the-files), use the
same shell for the following commands. The example uses a private temporary directory and the
[example contract](../examples/projects/postgres/contract.json).

```sh
work=$(mktemp -d)
mkdir "$work/legacy" "$work/reviews"
cat > "$work/legacy/report.sql" <<'SQL'
SELECT l.order_id, COUNT(*) AS n
FROM app.lines AS l
WHERE l.qty >= 2
GROUP BY l.order_id
SQL

pietto import scan "$work/legacy" --dialect postgres
pietto import convert "$work/legacy/report.sql" --dialect postgres --database warehouse \
    --emission-contract examples/projects/postgres/contract.json \
    --name order_counts --output "$work/reviews/first"
```

`--database` is the name that the SQL may write before the schema, `--name` the
name of the Pietto query, and `--output` a directory that does not exist or is
empty. Here the filter applies before grouping. The report counts qualifying lines
per order, including duplicates. The new `main.pietto` holds one shape and one
source for each table of the contract, and the query.

```pietto
shape ImportedRow1:
    order_id: Int
    qty: Int
    unit_cents: Int

source lines: ImportedRow1 = postgres.table("app.lines")

query order_counts:
    from lines
    where qty >= 2
    group by order_id
    select:
        order_id
        n = count()
```

The project directory holds `pietto.toml`, `main.pietto`, `contract.json`,
`original.sql`, `generated.sql` and [`review.json`](#review-the-new-project).
It is written whole or not at all, on Windows and on a Linux file system that has
unnamed files (`O_TMPFILE`), such as ext4, XFS, Btrfs and tmpfs. On another one,
such as NFS or a Windows drive in WSL, and on macOS `convert` refuses to write it,
with `batch_output_platform`; `scan` and the two comparisons work there.
Only you can open the new directory (mode 0700 on Linux). An empty directory at
`--output` is replaced by it, so its mode and owner do not stay, and it cannot be
the working directory. When the project cannot be written, the empty directory is
there as before. Where others can write to the directory above it, as in `/tmp`, an
empty directory with mode 0700 stays instead, and the next run takes it. A run that is
killed can leave files without `pietto.toml`, which is written last. Remove them first.

## Read a refusal

`convert` refuses a statement as a whole: it never drops a construct and never
guesses. This report has a pattern for a number, which the importer has no rule for.

```sql
SELECT order_id
FROM app.lines
WHERE qty >= 2 AND qty LIKE 'a%'
```

The command writes nothing, exits with 1 and prints the place, the reason and a
way on.

```text
report.sql:3:20 PIE-M1002 error: the importer has no rule for this LIKE on postgres
hint: write the query without it, or convert the rest and write this part in Pietto
```

With `--format json` each entry of `diagnostics` has `path`, `line`, `column`,
`end_line`, `end_column`, `construct`, `detail`, `message` and `suggestion`.
Lines and columns count from 1, a column counts characters, and the end is the
place after the last one. For a struct `{'a': 1}` or a map `MAP {1: 2}` of DuckDB the
place starts at the beginning of the statement.
[Import diagnostics](spec/diagnostics.md#import-diagnostics) lists the `PIE-M` codes and
their detail words.

When the converted query is refused by the compiler, the code is the compiler's,
such as `PIE-S2333` for a count that a join could repeat, at the part of the SQL
that the refused line comes from. `detail` is null where that diagnostic has no
detail word.

A fault of the contract has no place in the SQL. It is an input error with exit
code 2 on the contract's path, also when the compiler finds it, and the message
names the source and the field, or the premise.

```text
pietto import convert: error: emission_contract_read: The compiler refuses the contract: source lines, field unit_cents: PIE-B1002 contract_storage_mismatch. Give this field in the emission contract the storage of its column [...] (path: contract.json)
```

The list has every part of the statement that has no rule, in the order of the text; what
stands within such a part is not read. The compiler sees the query only when each part has a
rule. Repair the SQL, [write a draft](#write-a-draft),
or keep an unsupported query in the existing project.

## JSON output

Each command but `compare-contracts` prints one document with `--format json`. `format` is
`pietto.import.v1`, `command` the subcommand, and `ok` is false when the command
refuses. `errors` lists input errors as `{"kind", "message", "path"}`, and
`diagnostics` lists [refusals](#read-a-refusal) as `{"code", "severity",
"message", "path", "line", "column", "end_line", "end_column", "construct",
"detail", "suggestion"}`.

- A finished `scan` adds `path`, `dialect` and `files`, in the order of their
  paths. Each entry has `path` below the scanned directory, `status`, `queries` for
  a text that parses and `sha256` for a file that was read; what does not apply is
  null. For T-SQL it also has [`batches`](#convert-a-sql-server-report). Its
  `diagnostics` name files in the same way.
- A finished `convert` adds `query`, `output`, `module`, `written`, `check` (`passed`),
  `emission` (`VERIFIED`), `review` (`pending`) and `equivalence` (`unknown`). `module` is the
  new module of `--project`, else null, and `written` lists the files of that project that the command
  wrote: the module, and the contract when it gained entries.
- A `dbt` that wrote a project adds `output`, `converted` (the dbt ids of the models),
  `tests_left` (the names of the tests that became nothing), `review` (`pending`) and
  `equivalence` (`unknown`). `ok` is false, and `diagnostics` holds the refusals, where a
  model was not converted.
- A finished `compare-results` has `ok` true only for equal results. It adds `a`
  and `b`, each `{"path", "rows", "only"}` with the number of rows that only this
  file has, `columns` as `{"a", "b", "type"}` with the two names, `rounded` as
  `{"column", "decimal_places"}` for each `--decimal-places`, and `samples` as
  `{"only_in", "count", "values"}`. A value is a text or null, after the rounding.
- A refused `convert --draft` adds `draft`, the directory that it wrote, or null.

`compare-contracts` always prints its own JSON document and takes no `--format`.

## Check which rows survive a join

For plain PostgreSQL, try a second report with the same contract. Each
line with at least one unit should appear once per matching line of two
or more units in its order. Keep the original line if nothing matches.

```sh
cat > "$work/legacy/matches.sql" <<'SQL'
WITH larger AS (
    SELECT order_id, qty FROM app.lines WHERE qty >= 2
)
SELECT a.order_id, b.qty AS matching_qty
FROM app.lines AS a
LEFT JOIN larger AS b ON a.order_id = b.order_id
WHERE a.qty >= 1
ORDER BY order_id ASC NULLS LAST
SQL
pietto import convert "$work/legacy/matches.sql" --dialect postgres --database warehouse \
    --emission-contract examples/projects/postgres/contract.json \
    --name matching_lines --output "$work/reviews/matches"
```

The CTE becomes a local `let larger:` in `main.pietto`. The filter
`qty >= 2` stays inside that block. An order with just one line of one
unit produces a row with NULL `matching_qty`. Moving the filter to
`WHERE b.qty >= 2` after the join would lose that row. An order with
two qualifying two-unit lines produces four rows, including self-matches.

`review.json` lists the tables that the statement reads in `source.tables`.
Trace each read of one through `outline.blocks` in `review.json` and compare
it with the local bindings in `main.pietto`. The example reads `app.lines`
twice. In this example the first
block defines `larger` and filters by quantity. The outer block has two
inputs, a physical source and a reference to `larger`, joined on order ID.

For a quick check, take three lines with `(order_id, qty)` equal to
`(1, 2)`, `(1, 3)` and `(2, 1)`. Project just `a.order_id` to see how
identical columns can hide different results.

| Join with `larger` on order ID | Rows for order 1 | Rows for order 2 |
| --- | ---: | ---: |
| One inner join | 4 | 0 |
| One left join | 4 | 1 |
| Two left joins, each matching `a` independently | 8 | 1 |

In the last case each of the first two lines matches two rows twice.
The CTE still has only one definition. Count each use of it when
checking multiplicity. Keep the original sort direction and NULL
placement when a reader depends on which rows appear first.

## Try other targets

Use the same shell and [example projects](../examples/projects).

```sh
echo 'SELECT e.seq, e.delta_cents AS amount FROM app.entries AS e' > "$work/legacy/deltas.sql"
pietto import convert "$work/legacy/deltas.sql" --dialect mysql --database app \
    --emission-contract examples/projects/mysql/contract.json \
    --name deltas --output "$work/reviews/mysql"

echo 'SELECT wait_minutes AS minutes FROM visits WHERE wait_minutes >= -3 OR wait_minutes IS NULL' > "$work/legacy/waits.sql"
pietto import convert "$work/legacy/waits.sql" --dialect duckdb \
    --emission-contract examples/projects/duckdb/contract.json \
    --name waits --output "$work/reviews/duckdb"

echo 'SELECT id, occurred_at FROM main.events' > "$work/legacy/times.sql"
pietto import convert "$work/legacy/times.sql" --dialect sqlite \
    --emission-contract examples/projects/sqlite/contract.json \
    --name times --output "$work/reviews/sqlite"
```

DuckDB uses the Arrow registration key `visits`. The generated SQL
expects the compiler's [Arrow input layout](spec/duckdb-arrow-route-v1.md#sql),
which numbers the tables and their columns. Check both registrations
against the same data when comparing the two queries.

## Convert a SQL Server report

Use `--dialect tsql` with `import scan` and `import convert` to read T-SQL offline.
Pietto has no SQL Server target or connection. The rules follow Microsoft's
documentation. No SQL Server has run an original report in Pietto's tests, so
[compare saved results](#compare-two-results) before you replace one.

From the root of a checkout, try a report that keeps every qualifying line,
including duplicates.

```sh
tsql=$(mktemp -d)
cat > "$tsql/bulk.sql" <<'SQL'
SELECT [order_id], [qty], [unit_cents]
FROM [app].[lines]
WHERE [qty] >= 2
SQL
pietto import scan "$tsql" --dialect tsql --format json
pietto import convert "$tsql/bulk.sql" --dialect tsql --target postgres \
    --database warehouse --emission-contract examples/projects/postgres/contract.json \
    --name bulk_lines --output "$tsql/candidate"
cmp "$tsql/bulk.sql" "$tsql/candidate/original.sql"
```

**Read the batches.** Write `GO` on a line of its own, optionally followed by a
`--` comment. With a `/* */` comment on that line the batch is `sql_unsupported`, and
the one below it is not listed apart. A `GO` inside a comment, string, quoted name or
bracketed name leaves the batch intact. The [inventory](#read-an-inventory) lists `batches` in source order
for each readable file. Each batch has `ordinal`, `start_line` and
`end_line` counting from 1, `status`, `queries` and `construct`. Here the one batch
spans lines 1 to 3 and is `parsed_unbound`. Statements need no semicolon between
them, but a `WITH` needs one before it, as in SQL Server. If a batch fails, the
file's `queries` is null. Check each batch even when `scan` exits 0. A batch that is
empty or holds only comments is `sql_empty` with 0 queries. It fails a file only
when every batch is empty. A text in `$$` or `x'...'`, which T-SQL does not have, or a
name that is `#` alone could hide a `GO`, so the whole file is `sql_syntax`. A scan allows up to 128 batches
per file and 20,000 in all. A single leading UTF-8 BOM counts toward the byte limit
and is included in `original.sql` and the SHA-256 digest. The first column follows it.

**Choose the target.** `convert --dialect tsql` requires `--target`. Other dialects
refuse that option. Supply the [target contract](#check-the-limits) and match physical
table and column names exactly, including case. Use `schema.table` for `postgres`,
`database.table` for `mysql` and a bare name for `duckdb` or `sqlite`. Give the target
`--database` for PostgreSQL and MySQL. Pietto never drops `dbo` or guesses a mapping.
Keep identifiers within 63 ASCII letters, digits and underscores, starting with a
letter or underscore. Use brackets for keywords. The importer also asks for them
around some words that SQL Server takes bare, such as `level`, `language` and
`owner`. Names in double quotes are refused, since `QUOTED_IDENTIFIER OFF` makes
them strings. Give computed outputs aliases.
Table aliases and output labels must each be distinct ignoring ASCII case. Write
an alias in the same letters wherever you use it.
If a table contains both `Key` and `KEY`, a reference to either fails with
`PIE-M1003` and `sql_column_conflict`. Check the source collation and give the
columns distinct names before converting.

**Extract one read-only SELECT.** Review its session requirements first. One final
`GO` is allowed. Extra batches, also empty ones, extra statements, `GO 2`, sqlcmd
directives, templates, variables, procedures, dynamic SQL, writes including
`SELECT INTO`, and hints for a query, a join or a table are refused.
Conversion writes a new project only. Leave out `--project`, `--module`, `--draft`
and `--parameter-types`.

- List columns explicitly, and write a label behind its expression, as in `qty AS total`
  and not `total = qty`. The importer reads plain tables, inner and outer joins
  with `ON`, `WHERE`, `GROUP BY` and `HAVING`. Use integers for comparisons,
  `BETWEEN`, `IN` lists, grouping, `DISTINCT` and sorting. Integer literals run from
  `-2147483647` to `2147483647`. Other columns can pass through, be tested for NULL
  or, unless they are binary or JSON, be counted without `DISTINCT`.
- Use `COUNT`, `COUNT_BIG` (which becomes `COUNT`), and integer `SUM`, `MIN` and
  `MAX`. In SQL Server `COUNT` returns a 32-bit `int`, and so does `SUM` of an `int`,
  `smallint` or `tinyint`. Outside 32 bits, as above 2147483647, the original fails and
  the target returns the number. A searched `CASE WHEN` with integer results can be an
  output or an aggregate argument. Arithmetic, text comparisons, subqueries, CTEs,
  set operations and windows have no rule here. The [target's rules](#see-what-converts)
  still apply.
- `TOP (n)` becomes `LIMIT n`. Use a positive integer literal and an `ORDER BY`.
  If the target compiler cannot establish [which rows survive a tie](#choose-which-rows-survive-a-tie),
  expect `PIE-S2389`. `PERCENT` and `WITH TIES` are refused. NULLs come first in
  ascending order and last in descending order. Do not repeat a sort key, even by
  its label or position. With `DISTINCT`, sort by outputs only.
- For [keys](#give-the-keys-of-the-tables), use `--from` with a target catalog
  snapshot or schema dump. For a T-SQL migration, a table supplying a key
  must establish every mapped column's storage, enum labels and required
  `NOT NULL`. For example, an integer key does not justify translating
  `WHERE qty >= 1` as an integer comparison if the dump declares `qty` as
  text. On DuckDB a [narrower integer](#give-the-keys-of-the-tables) fits. Check
  tables that supply no key and the SQL Server schema separately.

**Review both steps.** A refusal writes nothing. A source diagnostic points at one part
of the input that has no rule. Others can remain, also before it. After normalization,
target SQL diagnostics name `normalized.sql` and quote the part of it that they mean,
since the file is not written. A successful conversion adds `source_dialect`,
`target_dialect` and `intermediate` (`normalized.sql`) to the [JSON output](#json-output)
and writes seven files together under the [usual output rules](#try-one-report).

1. Compare the unchanged `original.sql` with `normalized.sql`. In `review.json`
   (`pietto.import.tsql.v1`), `changes` gives each [change](#changes-and-assumptions-of-a-t-sql-conversion)
   with its rule and its place in the original. `assumptions` names what the
   conversion takes for granted. `normalized.sql` is an intermediate for review and
   may not run as it is. It can contain `FULL OUTER JOIN` for MySQL, which that server
   refuses, and SQLite calls `ORDER BY qty` ambiguous where two joined tables have a `qty`.
2. Follow `target_review.certificates` and their [premises](#compare-the-numbers)
   from `normalized.sql` to `main.pietto`. Inspect `contract.json`, `pietto.toml`
   and the SQL for the target release in `generated.sql`. Only target emission is
   `VERIFIED`. Review is pending. Execution, policy and equivalence remain unknown.

With separate authorization, [compare saved results](#compare-two-results) from
the same data snapshot. Compare unrounded values first. Columns pair by position
and duplicate rows count. Check labels, types and row order separately.
[`compare-contracts`](#compare-two-contracts) checks only for differences between
two emission contracts. The [offline example](../examples/import/tsql/README.md)
shows a script with three batches, a refused `TOP (1) WITH TIES` and a missing duplicate.

### Changes and assumptions of a T-SQL conversion

Each entry of `changes` in `review.json` has a `rule`:

| `rule` | What to check |
| --- | --- |
| `identifier_quote` | The name has the target's quotes and the same letters. Check that it is the table or column that the report means. |
| `int_literal` | The number is a 32-bit `int` in SQL Server and a 64-bit integer on the target. Check readers that rely on the type of an output. The place of a negative number is that of its digits. |
| `aggregate_range` | `COUNT`, and `SUM` of an `int`, `smallint` or `tinyint`, fail in SQL Server outside 32 bits, as above 2147483647. The target returns the number. Check whether a reader needs the failure or a 32-bit column. |
| `count_big` | `COUNT_BIG` becomes `COUNT`. Both count in 64 bits. |
| `null_placement` | NULL comes first in ascending and last in descending order, as in SQL Server. The text says so where the target's default differs. Check the first and last rows. |
| `top_limit` | `TOP (n)` becomes `LIMIT n` behind the `ORDER BY`. Check [rows that tie](#choose-which-rows-survive-a-tie) at the cutoff. |

`assumptions` lists what no command has checked, each as `unverified`:

| Assumption | What to check |
| --- | --- |
| `source_server_version` | The SQL Server version and the compatibility level of the database that runs the original. |
| `source_bindings` | Each name in the original is the table or column that the contract describes. In SQL Server a name can also be a view or a synonym, and one without a schema depends on the user. |
| `source_types` | The columns have the types of the contract. SQL Server compares a text column with an integer in its own way. It shows a `char(n)` with spaces up to `n` characters, and MySQL shows a `CHAR` without them. |
| `source_keys` | Each key from `--from` holds in the original table too. |
| `collation` | The source tells the same names and texts apart as the target. Under a collation that ignores case, `Key` and `KEY` are one name. |
| `session_settings` | The settings of the session that runs the original, such as `ROWCOUNT`, `ANSI_WARNINGS` and the isolation level. |
| `numeric_precision` | The precision and scale of the decimal, money and float columns that the report shows. |
| `overflow_behavior` | Whether an overflow stops the original, as it does by default, or gives NULL under `ANSI_WARNINGS OFF` and `ARITHABORT OFF`. |

## Read an inventory

`pietto import scan PATH [--dialect DIALECT]` accepts a directory or one `.sql`
file. Choose `postgres`, `mysql`, `duckdb`, `sqlite` or [`tsql`](#convert-a-sql-server-report)
for the whole scan. Omit the dialect to find files that need a choice.
For mixed repositories, scan each relevant subdirectory with its own dialect.
No contract is needed, and no SQL text is printed.

| Status | The file |
| --- | --- |
| `parsed_unbound` | holds one top-level query for sqlparser 0.64.0. That says nothing about server acceptance, read-only behavior, binding or equivalence. A query can contain a modifying CTE. |
| `sql_multiple` | is a script; `queries` counts its queries |
| `sql_not_query` | holds a statement that is no query |
| `sql_unsupported` | uses a T-SQL feature that the scan reads no further: `GO 2`, a sqlcmd directive, a variable, or a hint for a query or a join. `construct` of the batch names it. The scan never expands repetitions. |
| `sql_empty`, `sql_syntax`, `sql_limit` | is empty, does not parse, or passes a [limit](#check-the-limits) |
| `sql_template`, `sql_conditional_comment` | holds template text, or a comment that a server reads as SQL, such as one that DuckDB ends at a carriage return |
| `dialect_required` | needs `--dialect` |
| `unreadable` | cannot be read, is no UTF-8 text or is larger than 64 KiB |
| `not_regular` | is a link or another special file; it is not followed |
| `excluded` | is a directory that the scan leaves out: `.git`, and in the root of a dbt project `target`, `dbt_packages` and `logs` |

With `--dialect`, a file that does not parse also has a
[diagnostic](#read-a-refusal) at the place where it stops. For an error inside a subquery or a `CASE`,
or behind a `NOT`, that place can be an earlier one. `sql_syntax` can also be SQL
that the server takes and the parser does not know. In T-SQL that is a procedure call
without `EXEC`, `GROUPING SETS`, `WITH ROLLUP`, `!<`, `NEXT VALUE FOR`,
`FOR SYSTEM_TIME ALL`, `OPENROWSET(BULK ...)` or a name such as `srv.db..t`. SQL Server's
tools can save a file as UTF-16 or in a Windows code page, which is `unreadable`: convert it
first, as with `iconv -f UTF-16 -t UTF-8 old.sql > new.sql`. Inspect every
entry even when the command succeeds. A scan reads at most 20,000 directory entries, 32
levels of directories and 32 MiB of SQL.

### A column that the contract leaves out

A contract, or a shape of your project, can leave out columns of its table. The server still reads them:
in `EXISTS (SELECT 1 FROM app.lines AS l WHERE status = 'late')` the name `status` is the column of
`app.lines` if there is one, and else that of the query around it. In `GROUP BY status` a
column of a table goes before the output with that label. The importer does not guess.
Such a name is `sql_column_missing` unless one of these holds:

- the contract has a field for the column;
- the name says its table, as `o.status` does, or the key of a `GROUP BY` is written as the position of the output;
- `--from` names a [catalog snapshot or a schema dump](#give-the-keys-of-the-tables), which lists the table's columns.

On MySQL a `GROUP BY status` over a JOIN groups by an output `status` where two of the tables have such a
column, and by a constant or a computed output before the column itself. So where an output of that name is not
the column itself, the importer takes the name only in two cases: the files of `--from` list the columns of each
table and no second one has it, or an output is the bare `status`, which MySQL refuses where two tables have it.

For a PostgreSQL [`numeric` without digits](project-package.md#numeric-without-digits),
`PIE-M1003` can suggest declaring the field as `Decimal(p, s)` in the project and drafting
the source's contract entry again. If the snapshot gives conflicting types or an invalid
`typmod`, replace it with a fresh snapshot or leave the column out. This also applies to
a dbt model that reads the column from a table.

On DuckDB `o.status` can be a part of a value too: where no table `o` of a `SELECT` has the column, it is the
part `status` of a column `o` of the type `STRUCT`, `MAP`, `UNION`, `JSON` or `VARIANT` before it is a column
of a table `o` of the query around it. The importer refuses such a name where the contract describes the column
as `JSON`, or where the contract leaves it out and a file of `--from` lists it as `JSON` or with a type that Pietto does
not have. Give the outer table an alias that is no column's name. Where the report means the part, read a view that
gives it as a column: the importer reads no part of a value. It does not know of a column that the contract leaves
out without `--from`, nor of a `JSON` column that the contract describes as a text: check that none has the name of
an outer table or its alias.

A name that no table of an `EXISTS` has as a column can still mean something there, and not the column of the
query around it. DuckDB and SQLite read a label of the `EXISTS` in its `WHERE`: `n` is 1 in
`EXISTS (SELECT 1 AS n FROM lines AS l WHERE n = 1)`. DuckDB also takes the name of a table for its whole row, as
`n` in `EXISTS (SELECT 1 FROM lines AS n WHERE n IS NULL)`, and there a `GROUP BY n` groups by the row before it
looks for an output `n`. The importer refuses such a name. Write the table of the column before it, as in `o.n`, or
give the position of the output to the `GROUP BY`.

## Check the limits

Use an [emission contract](project-package.md#writing-a-contract-for-an-existing-database)
for the selected target. `--database` names the database or namespace that the SQL
writes before a table. No server is contacted to check it. For T-SQL read the row of
`--target`.

| `--dialect` | Contract release | `--database` | Physical input in SQL |
| --- | --- | --- | --- |
| `postgres` | 18.7 | Database name | `schema.table` or `database.schema.table` with matching database |
| `mysql` | 8.4.13 | Database name | `database.table` |
| `duckdb` | 2.0.1 | `arrow`, the default | Bare registration name |
| `sqlite` | 3.53.2 | `main`, the default | `table` or `main.table`; a temporary table of that name would hide the table |

In the contract, give each physical input one source selector
with module `main.pietto`. Use
`arrow_registration` for DuckDB and `relation_rows` elsewhere. Supply
field order, physical names, storage, nullability and premises. A contract has at
most 256 sources. It can hold tables that the statement does not read: the project
declares each of them. Ambiguous bindings fail. Every storage that
[a contract can have](project-package.md#emission-contract-values) has a type in the
converted module, so the entries that `pietto contract draft` writes can stay as
they are.

For a fixed-point amount, supply matching integer `precision` and `scale`
in both `storage` and `domain`. Use `domain.kind` of `decimal`. A column
with precision 12, scale 2 and `nullable: true` becomes
`Decimal(12, 2) | None`. Precision starts at 1. Scale starts at 0 and
cannot exceed the precision.

| Target | Storage kind | Maximum precision | Maximum scale |
| --- | --- | ---: | ---: |
| PostgreSQL | `pg_numeric` | 65 | 65 |
| MySQL | `my_decimal` | 65 | 30 |
| DuckDB | `arrow_decimal128` | 38 | 38 |
| SQLite | `sqlite_decimal_text`, `sqlite_decimal_integer` | 18 | 18 |
| SQLite | `sqlite_decimal_real` | 15 | 15 |

A PostgreSQL `numeric` [without digits](project-package.md#numeric-without-digits)
has `null` for both in its storage, and its field takes the digits of the `domain`. For SQLite the storage has only its `kind`, and the domain holds the
precision, at most 18, and the scale. See [numeric types](numeric-types.md).

Some columns have no place among the outputs, since Pietto shows another value than the original
SQL does:

| Column | The original shows | Pietto shows |
| --- | --- | --- |
| PostgreSQL `char(n)` (`pg_char`) | the value with spaces up to `n` characters | the value without them |
| SQLite fixed-point as an integer (`sqlite_decimal_integer`) | the stored number, such as `1230` | exact text, such as `12.30` |
| SQLite time as an integer (`sqlite_instant_integer_us`) | the stored number, such as `1706743800000000` | the time |

Convert the report without such an output, and add the column in Pietto if its
readers take the other value. A `char(n)` column can still be compared, joined, grouped and counted. A time that
SQLite keeps as an integer can be counted and tested for NULL, and be a key of a group or an order. A fixed-point
column that SQLite keeps as an integer or as text (`sqlite_decimal_text`) can be counted and tested for NULL, and one
that is kept as text can be an output. Anything else is refused with `sql_type_unrepresentable`: SQLite
compares and adds the stored text or number, Pietto the amount. A column kept as a real number
(`sqlite_decimal_real`) holds the amount itself and [converts everywhere](#duckdb-and-sqlite).

An [`enum`](project-package.md#enum-storages) column converts as an output, a group, a `DISTINCT` and a sort key, and
`IS NULL` tests it; a comparison of one with a text has no rule. On MySQL an `ENUM` in a computed value, such as
`COALESCE(a, b)` or a `CASE`, and in a `UNION` is refused with `sql_construct_not_admitted`: MySQL makes a text of it there and
sorts it by its letters, and Pietto sorts by the declaration. It makes such a text of a key of `WITH ROLLUP` too, which
converts as an output and a group and not as a sort key. A new project declares an `enum` for each ordered list of labels.
It chooses the first free `ImportedEnum1`, `ImportedEnum2`, … names after reserving the names of the
query and every source in the contract, and names the shapes `ImportedRow1`, `ImportedRow2`, … in the same way. A key
is `imported_key`, `imported_key_2`, … without the names of the shape's fields.

On PostgreSQL a comparison with `<` or `BETWEEN` or an `ORDER BY` of a text column needs a
contract with the collation `C`, `POSIX`, `ucs_basic` or `pg_c_utf8`. Another collation, such as
`en_US.utf8`, sorts as a language does, and Pietto sorts [by code points](language.md#text-collation).
A text that no column gives, such as the label of `CASE WHEN a < 10 THEN '<10' ELSE '10+' END`,
sorts by the collation of the database, which no contract states: sort by the number behind it, or name
a catalog snapshot with `--from`, which states whether the database sorts by code points.
On MySQL such a text also compares by the connection's collation, which a [premise](#compare-the-numbers) names. On PostgreSQL
`lower` and `upper` change its letters by the database's collation and in Pietto's SQL only the letters `a` to `z`, so
`upper` of a constant `'été'` differs. A premise names that too.

Identifiers must fit 63 ASCII
characters, starting with a letter or underscore and continuing with
letters, digits or underscores. In a [project](#add-a-report-to-a-project) a quoted name of a table
or column that a source already reads can be any text. Labels must remain distinct ignoring ASCII case.
Unquoted names follow the server: PostgreSQL folds them to lowercase, and a word that the
server reserves needs quotes, double ones or, on MySQL, backticks. The backticks and brackets that SQLite takes too
have no rule. MySQL, DuckDB and SQLite do not tell the cases of a column or a label apart, and DuckDB and SQLite do not for a table either, so `P_SIZE`
finds the field `p_size` there. On DuckDB and SQLite the importer refuses more keywords than the
engine does as the alias of a table without `AS`: write `AS`, or quote the word.

Use UTF-8 files. A byte order mark at the start of an SQL file is no part of its first line: it stays in `original.sql`
and in the digest, and the columns are counted after it. The last part of a path must not be a link. Keep
each SQL file within 64 KiB and 2,048 tokens. The importer accepts at most 32 open
brackets, whatever stands between them, and 32 JOINs across the whole query, where each comma of a
`FROM` counts as one. A text without
brackets can be nested too deep for the parser too, such as 200 signs before a number. `CASE x WHEN`
writes `x` once for each `WHEN`; all further copies in a statement may have 64 KiB together. A statement within these limits can still be too deep for the compiler, such as 500 tests
in one `AND`, and is refused with `PIE-S2006`. Up to 16 CTEs or derived tables can each read the one before. A `UNION`
takes up to 17 queries, and one less for each of three things: an `ORDER BY`, a derived table in its queries, and a
query around it. More is refused with `PIE-S2360`. Combine a longer `UNION` in steps, each in a CTE of its own. The contract
limit is 1 MiB, also after a [report in a project](#add-a-report-to-a-project) has added its tables. An added
entry describes its whole table, so one contract holds about 5,000 columns. Where it is full, name a file that
does not exist yet with `--emission-contract`: it gets an entry for each table that the report reads and that
`--from` describes. The sources that one report joins can have about 1,600 columns together on PostgreSQL,
2,200 on MySQL and 4,000 on DuckDB and SQLite, whether the SQL reads the columns or not, and fewer where it joins many.
Twenty tables can have about 1,000 on PostgreSQL and MySQL and 3,400 on the other two, and 33 tables about 600 and
2,200. More is refused with `PIE-B1007`. For wider tables declare a source yourself, with a shape
of only the columns that you need; the entry then has only those.

The module holds no comment of the SQL. The importer refuses one that the server could end at another place
than its parser: outside PostgreSQL a comment within a comment, and a carriage return within
a `--` comment. It reads no optimizer hint but the [hint](language.md#mysqls-optimizer-switches)
of a MySQL query that Pietto wrote.

## See what converts

Each part of the SQL converts by one rule, on the target that `--dialect` names, or
`--target` for [T-SQL](#convert-a-sql-server-report).
A part without a rule is a [refusal](#read-a-refusal), and so is a converted query that the
target's compiler refuses. The rules are those of a session with the server's default settings: a
MySQL `sql_mode` such as `ANSI_QUOTES` gives a statement another meaning, which the text does not show.

| SQL | Pietto | Notes |
| --- | --- | --- |
| A column, a label, a literal | the field, `label = value` | An output without a label gets the name that PostgreSQL gives it: a call its function's, a cast that of the column or call below it, a `CASE` that of its `ELSE`, a scalar subquery that of its output. One without such a name, or with that of another output, is `column_N`, and so is one with the name of a field where the `ORDER BY` reads that name or the output, as `ORDER BY 2` does, or the `HAVING` reads the name outside its totals; on the other databases so is each but a call. A column has its name in the letters that the server shows: `SELECT REGION` gives `region` on DuckDB and SQLite if the table spells it so. `ORDER BY` reads the name that the server gives, also through a `*`, and never `column_N` or another label that only the module has. One that is always NULL has no rule. `SELECT *` and `t.*` become the columns of a CTE, a derived table or, in a [dbt project](#convert-a-dbt-project), of a table or model; over a table of `--emission-contract` they have no rule, since the contract may leave a column out. |
| `=` `<>` `<` `<=` `>` `>=`, `AND`, `OR`, `NOT`, `IS NULL` | `==` `!=` and so on, `and`, `or`, `not`, `is None` | Both sides have one kind. A `UUID`, an instant (`timestamptz`, a `TIMESTAMP` of MySQL), a `Bytes` or a `Json` column has no rule in a comparison, a `BETWEEN`, an `IN` list or a JOIN condition. A text beside a date is a whole day such as `'1996-02-29'`. A test within a test needs parentheses, as in `(a = b) IS NULL`: databases bind `a = b IN (c)` in different ways. |
| `BETWEEN`, `IN (...)`, `LIKE` with `ESCAPE` | `low <= x <= high`, `in (...)`, `like` | A pattern gets Pietto's escape character `!`. `ILIKE` has no rule. On SQLite `x LIKE 'Ab%'` becomes `lower(x) like "ab%"`. |
| `FROM a, b WHERE a.x = b.y` | `inner join b on a.x == b.y` | The equalities of the `WHERE` that join a table move to its `on`, also one that each branch of an `OR` repeats. A table without one is a `cross join`. |
| `JOIN`, `LEFT`, `RIGHT`, `FULL` with `ON`, `CROSS JOIN` | the same | `USING`, `NATURAL` and `LATERAL` have no rule. On PostgreSQL the `ON` of a FULL JOIN holds only equalities of two integer or two binary64 columns. MySQL has no FULL JOIN: `FROM t FULL JOIN u` names `t` there `FULL` and joins inner, and the importer refuses it. One of a T-SQL report converts for MySQL when its `ON` holds only equalities of columns. |
| `GROUP BY`, `HAVING`, `DISTINCT` | `group by`, `having`, `select distinct` | A key can be a column, an expression, a position or a label; an expression gets a name in a `let`. Groups that show every key and no total become `select distinct`. An output over groups is any expression of keys and totals. |
| `+` `-` `*` `/`, `CASE`, `coalesce`, `nullif`, `abs`, `round` | the same, `a if test else b` | `/` of two integers is an integer on PostgreSQL and SQLite; a `sum` or an `EXTRACT` on PostgreSQL is a `numeric`, whose quotient by an integer has no rule, and neither has `/` of two integers on MySQL. On DuckDB `a / b` becomes `Float(a) / Float(b)`. `round` of a decimal number converts on PostgreSQL, MySQL and DuckDB, there not of an average or a quotient, which DuckDB rounds in binary64. On MySQL `nullif` of a day, a time or a `YEAR(x)` has no rule, since the server makes a text of it. For the year write `EXTRACT(YEAR FROM x)`, also in the CTE or the derived table that gives it. A decimal number beside a binary64 one becomes `Float(x)`, as the engines read it. On MySQL a quotient times further decimal numbers, such as four with 15 digits or two with 20, can end in `PIE-B1004`: the `round` that gives it [MySQL's places](#compare-the-numbers) has too many digits. Round the quotient itself, as in `round(a / b, 6) * c`. |
| `GROUP BY ROLLUP (a, b)`, `CUBE`, `GROUPING SETS`, on MySQL `GROUP BY a, b WITH ROLLUP`; `GROUPING(a)` | `rollup(a, b)`, `cube(...)`, `grouping sets(...)`; `grouping_id(a)` | On PostgreSQL, MySQL and DuckDB. See [Subtotals and totals](#subtotals-and-totals). |
| `count`, `count(DISTINCT x)`, `sum`, `avg`, `min`, `max` | the same, `count_distinct(x)` | SQL's `SUM` of nothing is NULL and [Pietto's is 0](language.md#a-sum-over-no-rows). So `COALESCE(SUM(x), 0)` becomes `sum(x)`, and a `SUM(x)` that can have nothing to add `sum(x) if count(x) > 0 else None`: without a `GROUP BY`, with a grand total over a possibly empty input, over a window whose frame can leave out its own row, or over a value that can be NULL. A total over a JOIN needs a [key](#give-the-keys-of-the-tables). `min` and `max` of a text, a `Bool` or a `UUID` have no rule. The `x` of `count(DISTINCT x)` is a column. On MySQL a column that a derived table computes with a quotient does not count as one: write `count(x)` over a `SELECT DISTINCT x`. |
| `DATE '1994-01-01' + INTERVAL '3' MONTH` | the day, `"1994-04-01"` | Years, months and days beside a constant date. An `INTERVAL` beside a column has no rule. SQLite writes `date('1994-01-01', '+3 months')`. |
| `EXTRACT(YEAR FROM d)`, also `MONTH` and `DAY` | `year(d)` | MySQL and DuckDB also write `YEAR(d)`, and SQLite `CAST(strftime('%Y', d) AS INTEGER)`. |
| `SUBSTRING(x FROM 1 FOR 2)` | `substr(x, 1, 2)` | With a constant start and length. |
| `EXISTS`, `NOT EXISTS` over one table, derived table or CTE | `any(... for row in table)` | The query in it has a `WHERE`, and no `JOIN`, group, `DISTINCT`, `LIMIT` or set operation of its own; the derived table can have them. No scalar subquery stands in that `WHERE`: read it as a column of the derived table. On MySQL a label in the projection can [rename an outer column](#keys-that-mysql-reads-as-outputs) passed through a merged query. Write `SELECT 1`. |
| `x IN (SELECT ...)`, `NOT IN`, a scalar subquery of one total | a block, `in`, `scalar` | The subquery reads nothing of the query around it. |
| A derived table, a CTE | a block | Every CTE is read. `RECURSIVE` and `MATERIALIZED` have no rule. A block is a `let` of the query. In a statement with an `EXISTS` it is a `table` above the query, since `any(...)` stands in no query with such a `let`; a block that reads a [parameter](#postgresql-parameters) cannot be one, and the `EXISTS` is refused. |
| `ORDER BY`, `LIMIT`, `FETCH FIRST n ROWS ONLY` | `order by`, `limit` | `nulls first` stands where the server puts NULL first. A column whose label is also a field of a table stands there itself, as in `order by a.order_id`. Any other output needs a label of its own, and a window in `ORDER BY` has to be an output. With `GROUP BY` and no `DISTINCT`, an aggregate expression that no output shows, as in `ORDER BY sum(x)`, becomes an output of a block below the query. With subtotals that also works for an expression over the keys. A `LIMIT` needs an order that ends in a [key](#give-the-keys-of-the-tables). `OFFSET` has no rule. |
| `row_number`, `rank`, `dense_rank`, a total, `OVER (...)` with frames | `window(...)` | Named windows, `lag` and `lead` have no rule, and on PostgreSQL and MySQL neither has an `avg` over a window but of a `Float`. MySQL can read a key as [an output](#keys-that-mysql-reads-as-outputs). |
| `UNION`, `INTERSECT`, `EXCEPT`, with `ALL` | `union distinct a, b` | The columns have the same kinds and decimal places. Several in one statement are taken as the database takes them: `INTERSECT` first, on SQLite each from left to right. An `ORDER BY name` behind them can need an `AS name` [on SQLite](#duckdb-and-sqlite). |
| `lower`, `upper`, `trim` | the same | `trim` takes away spaces alone, and has no rule on DuckDB. |
| An `UNSIGNED` or `YEAR` column of MySQL | the field | An output, `IS NULL`, `x IN (SELECT ...)`, `count`, `min`, `max`, a set and a key of `GROUP BY`, `DISTINCT` or `ORDER BY` take one. `=` and the other comparisons, `BETWEEN`, an `IN` list, a JOIN on it, a call, a `CAST` and arithmetic have no rule, since MySQL computes with it [in its own way](project-package.md#mysql-integers): write this part in Pietto. |
| `CAST(x AS BIGINT)` of an integer | `x` | Also `pg_catalog.int8`, `SIGNED` on MySQL, and `INTEGER` or `INT` on SQLite. |
| `CAST(x AS DATE)`, `CAST('2024-03-01' AS DATE)` | `date_of(x)`, or `x` of a date | Not on SQLite. |
| `CAST(x AS text)` of a text | `x` | On PostgreSQL and DuckDB, also `varchar` without a length. |
| `CAST(x AS numeric(12, 2))` | `Decimal(x, 12, 2)` | On PostgreSQL and DuckDB. A cast that leaves decimal places out is refused: write `CAST(ROUND(x, 2) AS numeric(12, 2))`. |

Of ten TPC-H reports, written as each target spells a table and a day, seven convert without another
edit on PostgreSQL, MySQL and DuckDB, when the [keys](#give-the-keys-of-the-tables) of the tables are given:
1, 4, 6, 12, 13, 14 and 19. On SQLite two of the seven need one more edit each. In report 6 write `0.05` and `0.07`
for `0.06 - 0.01` and `0.06 + 0.01`, which [SQLite rounds](#duckdb-and-sqlite). In report 13 write the
labels inside the derived table, since SQLite has no column list after an alias.

### Choose which rows survive a tie

Reports 3, 10 and 18 end in a `LIMIT` over an order with ties. The server may keep different rows
on each run. When `import convert` or `import dbt` reports `PIE-S2389`, check whether the report
needs a fixed number of rows or everyone tied at the cutoff. For a fixed number, a business rule
can finish the order. For example, these choices prefer the smallest order or customer number
among ties and convert on all four targets with the table keys supplied.

| Report | Original order | One possible order after review |
|---|---|---|
| 3 | `ORDER BY revenue DESC, o_orderdate` | `ORDER BY revenue DESC, o_orderdate, l_orderkey ASC` |
| 10 | `ORDER BY revenue DESC` | `ORDER BY revenue DESC, c_custkey ASC` |
| 18 | `ORDER BY o_totalprice DESC, o_orderdate` | `ORDER BY o_totalprice DESC, o_orderdate, o_orderkey ASC` |

For an ordinary `GROUP BY` with at most eight keys, each shown once, the suggestion can also
give the remaining group keys by their positions in the SQL `SELECT` list. In report 3,
`, 1 ASC, 4 ASC` adds the order number and shipping priority. Review both the priority of
the keys and each direction. The importer leaves the SQL unchanged. Edit the original query and
convert again. For dbt, edit the model and rebuild its artifacts first.

Compare the results of the revised SQL with the generated SQL. The [import tests](../tests/test_project_sql_import.py)
run both on SQLite and DuckDB using synthetic data, including 120 tied orders and empty tables.
The DuckDB tests expose the same tables as temporary views with the Arrow column layout.
Run `python -m pytest tests/test_project_sql_import.py -k original_and_converted_report_rows`
with a test wheel and the `engine-oracle` development dependency group installed.

### Keys that MySQL reads as outputs

MySQL looks for a key of a window, of `GROUP BY` and of `ORDER BY` among the outputs first, and it
compares names there. A column of a derived table, a CTE or a view that the server merges into the query
has the last label that any query gave it. A column list such as `AS x (v, w)` gives none:

```sql
SELECT id, rank() OVER (ORDER BY v) AS r, u AS v FROM (SELECT id, b AS v, a AS u FROM app.t1) x;
SELECT id, rank() OVER (ORDER BY a + 1) AS r, n FROM (SELECT id, b AS a, a + 1 AS n FROM app.t1) x;
SELECT id, rank() OVER (ORDER BY v + 1) AS r, u AS v, u + 1 AS n FROM (SELECT id, b AS v, a AS u FROM app.t1) x;
```

The first ranks by the output `u` and not by the column `v`. The second ranks by `n`, which is the table's
`a + 1`, and not by `x.a + 1`; the third by `u + 1`, since `u` is `v` now. PostgreSQL, DuckDB and SQLite rank by the
columns of `x`, and so does Pietto. The importer refuses such a key with `sql_construct_not_admitted`,
unless it sees that both readings have the same value. Write the table before the column, as in
`ORDER BY x.v`, under an alias that no other table of the statement has. A query with groups, `DISTINCT`, a
`LIMIT`, a set operation or a window function is not merged, and its columns keep their names.

Where several outputs have the text of the key, MySQL takes the first: beside `u AS v` the key `v + 1` is itself if
`x.v + 1 AS k` stands before `u + 1 AS n`, and the importer refuses the other order. MySQL compares parsed
expressions: `a IN (1)`, `NOT a <> 1` and `a = 1` are one text, `a * (a + 1)` and `a * a + 1` are two. It does not
compare whether a `CASE` has a value, so `CASE a > 2 WHEN a = 1 THEN b > 1 END` and
`CASE WHEN a = 1 THEN b > 1 ELSE a > 2 END` are one to it: two keys of these forms, or such a key and an output, are
refused.

A label in an `EXISTS` can rename an outer column too. In the first example above, adding
`WHERE EXISTS (SELECT x.u AS v FROM app.t2 k WHERE k.id = x.id)` gives `x.u` the name `v`
even without the outer `u AS v`. The importer refuses this label when the derived table or CTE
that MySQL merges passes the column through directly. A computed output such as `a + 1 AS u`
and a query kept separate by `DISTINCT` both keep their own names. A subquery in the projection,
as in `SELECT (SELECT x.u AS v)`, can have the same effect. Where the importer cannot rule out
such a label it refuses the projection. Write `SELECT 1` in the `EXISTS`.

Two outputs that show one constant column, as `p AS a, p AS b` over `SELECT 'web' AS p`, can both get the label `b`
from MySQL 8.4.13: in a `DISTINCT`, and over a JOIN with an `ORDER BY` or a window function. The generated SQL can have
this fault also where the original does not, as for `'web' AS a, 'web' AS b` with a `GROUP BY 1`. The premise
[`output_label`](#compare-the-numbers) names such a label. Show the constant once, or read the columns by position.

MySQL names an output without a label by its text, and a constant by the text in its quotes without the spaces that
begin it. So `SELECT 'region', region FROM app.sales ORDER BY region` sorts by the constant and not by the column. It
sorts by another output with the label `region` only if that output computes a value and stands before the constant. A
`HAVING` reads the constant too, as in `GROUP BY UPPER(region) HAVING UPPER(region) > 'F'`, unless `region` itself is a
key. Where a derived table or a CTE that MySQL merges computes `region`, this key does not help, unless an output
`region` shows it before the constant. The importer refuses an `ORDER BY` or a `HAVING` that reads the constant. Give
the constant a label, or write `ORDER BY sales.region`.

A query around a derived table or a CTE reads the constant by this name too, and so does the importer. In
`SELECT q.* FROM (SELECT 'region', id AS k FROM app.sales) AS q JOIN app.sales AS s ON s.id = q.k ORDER BY region` the
key is the constant. Where another table of that query has a column `region`, the importer takes the bare name only in
an `ORDER BY` that names an output. MySQL also takes it in a `GROUP BY`, a `HAVING` or a window that names an output.
Write `s.region` there.

A relation of the contract can be a view. Where a label would change a key if the relation were
a view, the certificate requires [`base_table`](#compare-the-numbers) for that relation. This
includes a column inside an expression that a merged query computes, when another output renames
the column. The same premise applies to a label on a contract column in an `EXISTS`, and to a key in a `HAVING` beside
a constant of its name.

MySQL compares constant texts using the connection's collation. With the default collation,
`CASE WHEN s LIKE 'A%' THEN 1 ELSE 0 END` and `CASE WHEN s LIKE 'a%' THEN 1 ELSE 0 END`
can be one key to MySQL. A `GROUP BY 1, 2` over them can lose groups. The same comparison
can affect two keys, a key and an output, two outputs of a `DISTINCT`, or a condition and a
value set by an equality. A Boolean condition, even under `NOT`, can stand on its own.
An `IN` with one item compares both sides just as `=` does.

In `WHERE s = 'a' AND (s = 'A' OR id = 3)`, MySQL can use the first equality in place of the
second, even when the column itself distinguishes the texts. Such pairs of equalities on the
same column and the pairs above require [`text_collation`](#compare-the-numbers) for the
connection when the texts differ. MySQL can also propagate a constant through a join equality,
an `IN` subquery or a filter pushed into a derived table. A set operation compares the branches
separately. Each branch can still meet a condition from outside it, including a filter on a CTE.

A merged expression can double in size at every step. Beyond 64 columns and constants
the importer keeps a summary and can require the premise or refuse conflicting forms of `CASE`
when it cannot establish that the values are distinct.

### Subtotals and totals

This report of a table whose `region` is `NOT NULL` and whose `nation` can be NULL has a subtotal for each region and
one total:

```sql
SELECT CASE WHEN GROUPING(region) = 1 THEN 'All regions' ELSE region END AS area,
       nation, SUM(amount) AS revenue
FROM app.sales
GROUP BY ROLLUP (region, nation)
ORDER BY GROUPING(region), region, GROUPING(nation), nation
```

It becomes

```pietto
shape ImportedRow1:
    id: Int
    region: Text
    nation: Text | None
    amount: Int

source sales: ImportedRow1 = postgres.table("app.sales")

query revenue:
    let groups:
        from sales
        group by rollup(region, nation)
        select:
            area = "All regions" if grouping_id(region) == 1 else region
            nation
            revenue = sum(amount) if count(amount) > 0 else None
            order_key = grouping_id(region)
            order_key_2 = region
            order_key_3 = grouping_id(nation)
    from groups
    select:
        area
        nation
        revenue
    order by order_key, order_key_2, order_key_3, nation
```

- `ROLLUP`, `CUBE` and `GROUPING SETS` keep their form, also beside plain keys, and their keys can be
  columns, expressions, positions and labels as in a plain `GROUP BY`. Of a step with several keys,
  as in `ROLLUP ((a, b), c)`, the sets are written out: `grouping sets((a, b, c), (a, b), ())`. A
  `ROLLUP` or `CUBE` inside `GROUPING SETS` has no rule, and neither has a constant key. MySQL
  has `WITH ROLLUP` alone.
- `GROUPING(a, b)` is `grouping_id(a, b)`, the same number, in the outputs, `HAVING` and `ORDER BY`.
- Repeat an expression key as a whole. In `ROLLUP(a + 1, a)`, the subtotal has a value for
  `a + 1` even though it has none for `a`. Parentheses are fine, and so is a table qualifier on the
  same column outside the `GROUP BY`. A server can simplify `a + (2 - 1)` to the first key, so
  computing it from the second would give a different answer. The importer refuses a different expression with
  the same operation on a common column when it cannot distinguish the two. This also applies
  between keys, to different spellings of a substring, and to Boolean tests, casts or a
  `CASE` with a constant condition that the server can simplify. Give each expression a
  column of its own in a CTE in that case.
- Write a key alike in each set that has it. DuckDB takes `region` and `s.region` in
  `GROUPING SETS ((region), (s.region, nation))` for two keys, each NULL where the other one groups,
  and so it does with a column beside its label or its position. PostgreSQL groups by outputs: by the one
  that a label or a position names, or else by the first one that shows the key. So
  `GROUPING SETS ((a), (b, nation))` has two keys for `SELECT region AS a, region AS b, COUNT(*) AS n`, and
  `GROUPING SETS ((a), (region, nation))` one. The importer refuses the second of two keys, and also where
  an earlier output casts the column, since PostgreSQL can leave out the cast. Other letters, quotes and
  parentheses change nothing.
- PostgreSQL and DuckDB can filter an aggregate in a subtotal query. For example,
  `count(*) FILTER (WHERE amount > 0)` becomes `count(1 if amount > 0 else None)`.
  The same condition on a sum applies to both the value and the count guarding an empty sum.
  Without subtotals `FILTER` has no rule: write `COUNT(CASE WHEN amount > 0 THEN 1 END)`.
- `COALESCE(nation, 'All')` gives the total over `nation` and the group whose `nation` is NULL one name,
  and is refused with [`PIE-S2390`](spec/diagnostics.md). Write
  `CASE WHEN GROUPING(nation) = 1 THEN 'All' ELSE COALESCE(nation, 'none') END`. A key that the
  contract says is `NOT NULL` is NULL in a total alone, so `COALESCE(region, 'All')` converts. The same
  holds for `nation IS NOT NULL` in a `HAVING` or in the `WHERE` of a query above.
- A set that comes twice, as `(a)` in `GROUP BY a, ROLLUP (a, b)`, returns its rows twice in SQL and is
  `PIE-S2317`; more than 256 sets are `PIE-S2394`. On PostgreSQL and DuckDB a query of subtotals
  that reads no total such as `COUNT(*)` is `PIE-S2320`.
- A query above that adds the rows of several sets again is `PIE-S2333`: keep one set, as in
  `WHERE g = 0` where `g` is `GROUPING(region, nation)`.
- MySQL returns no row at all for an input without rows, where PostgreSQL, DuckDB and Pietto return the
  total. The converted query keeps to MySQL with `having count() > 0`; take the line away if
  you want the total there.
- In the `HAVING` of a `WITH ROLLUP`, use column keys. MySQL can read both an expression key
  and the columns in it, which can be missing in different rows. The importer refuses a reference
  to that expression key. Compute it in a CTE and group by its column, or filter in a query above.
- PostgreSQL can compute with the value of a key in a total over that key, where the converted query
  has NULL. For the key `COALESCE(5, x)`, which is one constant, `COALESCE(5, x) + 1` is 6 there.
  PostgreSQL 18 does it too where a JOIN of a table with itself makes two keys one column, as for
  `b.x + 1` with `ROLLUP (a.x, b.x)` over `t AS a JOIN t AS b ON b.id = a.id`. It happens in outputs and
  in the `HAVING`. This is a fault of PostgreSQL, and no premise names it.
- MySQL 8.4.13 can return different rows from the converted query. The premise
  [`rollup_values`](#compare-the-numbers) marks each place to check in `review.json`.
  - An output such as `price + COUNT(*)` over a join or beside a window function can use another
    row's key.
  - `DISTINCT` beside a window function can drop rows.
  - A count of a key in a window, such as `COUNT(k) OVER (PARTITION BY k)`, can be NULL in a total,
    where the converted query has 0.
  - Sorting by a key that is constant in the input, such as `'web'` from a CTE, can put totals
    in the wrong place.
  - A calculation on a key in an `ORDER BY`, including one inside a window function, can
    sort a total as if a `NOT NULL` column were still present. For example, ordering by
    `id <> 0` can change the first row selected by `LIMIT 1`. The importer marks calculations
    over keys even when the input column may be NULL. The same problem in a window's
    `PARTITION BY` can put a total in the wrong partition and change a count or rank.
  - A derived table or CTE can lose its totals when MySQL expects one input row, for example
    because a primary key equals a constant. The importer marks a nested `WITH ROLLUP` even
    when it cannot tell how many rows the server expects.
- No premise marks a window over the subtotals of one row that the `WHERE` finds by its key. For
  `SELECT id, RANK() OVER (ORDER BY id) AS place FROM app.sales WHERE id = 1 GROUP BY id WITH ROLLUP`
  MySQL 8.4.13 takes `id` for 1 in the total too, so both rows have the place 1. The converted query gives
  the total the place 1 and the other row 2. `COUNT(*) OVER (PARTITION BY id)` is 1 and 2 there, and 1 in both
  rows of the converted query.

### DuckDB and SQLite

DuckDB divides every two numbers in binary floating point, integers and decimal numbers too. The
module says so: `price / qty` becomes `Float(price) / Float(qty)` and gives the same digits, and a
constant stands as it is, as in `Float(qty) / 2`. `a // b` of two integers becomes `a / b`.

SQLite has no type for a day or an amount, so its reports have forms of their own:

| SQLite | Pietto | Notes |
| --- | --- | --- |
| `date('1996-01-31', '+1 month')` | `"1996-03-02"` | The day that SQLite computes: it does not stop at the end of a shorter month, as the servers do. A modifier is a whole number of days, months or years. `date('now')` and `date(column)` have no rule. |
| `strftime('%Y', d)`, `'%m'`, `'%d'` | `Text(year(d))`, `substr(Text(month(d) + 100), 2, 2)` | A text, as in SQLite. |
| `x LIKE 'Ab%'` | `lower(x) like "ab%"` | Both take the 26 letters `a` to `z` and their capitals for one. |
| `active = 1`, `active <> 0` | `active == True` | On a column whose field is a `Bool`. |
| `at >= '2024-03-01'`, `at < '2024-03-01 12:30:00'` | the time, `"2024-03-01 00:00:00"` | SQLite compares the texts, and a stored time has six decimal places. Any other comparison needs the time in full, as in `at = '2024-03-01 12:30:00.000000'`. |
| `sum(price * (1 - discount))` | the same | For amounts that the file keeps as real numbers. SQLite rounds each step to binary64, and Pietto computes exactly. |

Five forms are refused because the rows would differ, not only the last digits:

- A constant that SQLite rounds to another number, in a comparison with a decimal number.
  `discount <= 0.06 + 0.01` leaves out the rows at 0.07 there, since the sum is 0.06999999999999999.
  Write `0.07`, and look whether the old report meant those rows. The same holds for `0.21 / 3`, and
  where `abs`, `coalesce`, `nullif`, `CASE`, `min`, `max` or a column of a CTE only passes the constant
  on. `1.0 / 3` has no last digit: write as many places as you mean, up to 15 digits. Where a `CASE`
  chooses between constants, write the result into each branch, as `CASE WHEN tax > 0 THEN 0.05 ELSE 0.1 END`
  and not `CASE WHEN tax > 0 THEN 1 ELSE 2 END * 0.05`. Beside a binary64 column a constant can have 17 digits.
- A quotient that is an integer one in some rows. `CASE WHEN tax > 0 THEN tax ELSE 1 END / 2` is
  `1 / 2`, which is 0, where the `ELSE` holds. Write `1.0`. A 0 in its place changes nothing.
- A table with the name of a CTE, in the query of that CTE or of one that stands before it in the `WITH`. SQLite reads
  the CTE there. In `WITH a AS (SELECT id FROM orders), orders AS (SELECT id FROM archive) SELECT id FROM a` the rows
  are those of `archive`, where DuckDB and the servers read the table. Write `main.orders` for the table, or give the
  CTE another name. A CTE that reads itself, or another one before its definition, has no rule.
- An `ORDER BY name` behind a `UNION` or another set operation, where SQLite can find the name in another
  output. It looks in each of the queries in turn, for the label behind an `AS` and then for a column that one
  table alone has there. In `SELECT o.id, l.qty FROM orders o JOIN lines l ON l.id = o.id UNION ALL SELECT qty, id
  FROM returns ORDER BY id` two tables of the first query have an `id`, and so SQLite sorts by the second
  output. Write `o.id AS id` in the first query, or sort by the position.
- `true` or `false` where a table of the query has a column of this name, or an output has it as its label in any
  letters. SQLite can read either in place of the constant. Write `1 = 1` or `1 = 0` for it. Without `--from` the
  importer does not know of such a column that the contract leaves out.

For integer `-x` and `x / y`, check the [`number_range` premise](#compare-the-numbers)
when `x` can be `-9223372036854775808` and, for division, `y` can be `-1`. Negating
that integer either way gives SQLite a `REAL`. The result exceeds signed 64 bits
and Pietto's SQL fails. The literal `-9223372036854775808` itself fits.

An integer beside a decimal number in the values of a `CASE`, `coalesce` or `nullif`
becomes a `Decimal`. SQLite keeps the integer as it is. Pietto's SQL counts it in units
of the last decimal place and fails beyond signed 64 bits, with two places beyond about
92 quadrillion (9.2e16). Beside a quotient or an average it fails beyond 4 * 10^18.
The same limits hold for an integer that is compared with a decimal total, a quotient or
an average, or in one `IN` or `BETWEEN` with a decimal number and a constant beyond the limit.
The premise is `number_range` there too.

SQLite 3.53 can sort groups the wrong way where it reads them from a `UNION` or another sorted query. In
`SELECT m, COUNT(*) FROM (SELECT a AS m FROM t UNION SELECT b FROM u) AS x GROUP BY m ORDER BY m DESC`
they come in ascending order, and a `LIMIT` keeps other groups. The converted query sorts them as the SQL
says. This is a fault of SQLite, and no premise names it.

DuckDB 2.0.1 can return more rows than a `LIMIT` allows where a `HAVING` compares `GROUPING(x)` with an aggregate, as in
`SELECT s FROM t GROUP BY ROLLUP (a, s) HAVING GROUPING(a) <> min(p) ORDER BY s LIMIT 10` over a table of nine rows. The
converted query keeps the `LIMIT`. This is a fault of DuckDB, and no premise names it.

## Give the keys of the tables

A total over a JOIN is right only when the JOIN repeats no row of what it adds, and an
emission contract states no keys. Without them the compiler refuses the total with
`PIE-S2333`. A `LIMIT` needs a key too, also over one table: `ORDER BY order_id LIMIT 3` keeps the
same rows on each run only when no two rows share an `order_id`, and `PIE-S2389` refuses it
without that key. Give the database's own schema with `--from`:

```sh
cat > "$work/schema.sql" <<'SQL'
CREATE TABLE app.lines (
    order_id bigint NOT NULL,
    qty bigint NOT NULL,
    unit_cents bigint NOT NULL,
    PRIMARY KEY (order_id, unit_cents)
);
SQL
pietto import convert "$work/legacy/report.sql" --dialect postgres --database warehouse \
    --emission-contract examples/projects/postgres/contract.json --from "$work/schema.sql" \
    --name order_counts --output "$work/reviews/keys"
grep unique "$work/reviews/keys/main.pietto"
```

`--from` takes a [catalog snapshot or a schema dump](spec/contract-snapshot-v1.md#other-inputs) of the
database, and can be repeated. A primary key or a unique constraint
over fields of the contract becomes `unique(...)` in the shape, because the database enforces
it. A partial key, one over an expression and one that is not valid are left out, and so are
tables that the contract does not have. DuckDB and SQLite find a table whose name the file writes
in other letters, as in `CREATE TABLE Lines`. A file that does not read is an input error, and so is
an artifact of dbt: its `unique` test is a promise that no database enforces.

For a new project, use a snapshot from the same table version as the contract.
When a table supplies a complete key, the snapshot must include every mapped
column, establish the contract's `NOT NULL` constraints and match the storage
and enum labels of the key columns. [T-SQL migration](#convert-a-sql-server-report)
requires the storage and enum labels of all mapped columns on that table.
On MySQL the file must state the character set of such a text column, as
`mysqldump` does. A mismatch gives `emission_contract_read`.
If a field for part of a key is absent, the remaining fields prove no key.
Check other column types and the data separately.

On DuckDB the contract describes the Arrow column that you register, and the file
describes the table in the database. These pairs differ and still match, because the
registered column holds every value: a signed integer column of at most 64 bits
with `arrow_int64`, and a `UUID` column with `arrow_string` or
`arrow_uuid_fixed_size_binary_16`. For a key of a type that no contract storage
has, such as `HUGEINT`, write the type that you register into the file.

DuckDB compares a `UUID` by its value. With `arrow_string` Pietto's SQL compares its
text, and a constant in capitals finds no row. In the report, write each UUID as DuckDB
prints it, in lower case with hyphens. The premise
[`text_collation`](#compare-the-numbers) marks each read of such a column.

`source.tables` in `review.json` lists the keys of each table. On DuckDB a key has the
`verification` `checked_by_execute`: the query reads registered Arrow data, on which no
database enforces it, and [`execute()`](execution.md) checks each key that the statement relies on.
Check it yourself when you run `generated.sql` in another way. `source.key_notes` lists what the
files leave open: `pg_dump -t` writes no table that inherits from the one it names, and a key does
not cover the rows of such a table.
The file also lists the columns of each table, which tells
[a column that the contract leaves out](#a-column-that-the-contract-leaves-out) from one of another table,
and where it states another collation than the contract, that one is the [premise](#compare-the-numbers).

Without the schema, [write a draft](#write-a-draft) and add the key by hand. Check it first: a
total over a JOIN with a wrong key adds rows twice.

## Write a draft

With `--draft` a refused statement still gives a project, in which each refused part has a gap.
The command exits with 1 and prints the same refusals.

```text
query report:
    from orders
    where:
        # pietto import: unconverted 3:7 operator
        ...
        o_custkey > 3
    select:
        o_custkey
```

The comment has the line, the column and the construct of the SQL. `...` is no Pietto, so a
draft passes no check until you have written each gap. Where the compiler refuses the
converted query, the comment stands above the refused line with the code. Where a total or a `LIMIT`
needs a key that the `--from` files do not speak of, its shape has a comment with the line to write:

```text
shape ImportedRow2:
    # pietto import: if the database holds this key, take the # from the next line
    # imported_key = unique(p_partkey)
```

`review.json` of a draft has `"status": "draft"`, the refusals in `diagnostics`, and in `keys`
each key that the comments name, as `not_checked`. A text that does not parse gives no draft, and neither
does a DuckDB text with a carriage return within a `--` comment: save it with LF or CRLF line ends.

## Add a report to a project

With `--project ROOT --module PATH` the report becomes a new module of a project that you have. It
imports the project's sources and calls its relationships instead of declaring tables again.
This project has two tables and one relationship, and `pietto contract draft` writes its contract:

```sh
mkdir -p "$work/shop/model"
cat > "$work/shop.sql" <<'SQL'
CREATE TABLE app.orders (order_id bigint PRIMARY KEY, customer text NOT NULL);
CREATE TABLE app.products (product_id bigint PRIMARY KEY, name text NOT NULL);
CREATE TABLE app.order_lines (
    order_id bigint NOT NULL REFERENCES app.orders,
    line_no bigint NOT NULL,
    product_id bigint NOT NULL REFERENCES app.products,
    qty bigint NOT NULL,
    PRIMARY KEY (order_id, line_no)
);
SQL
cat > "$work/shop/pietto.toml" <<'TOML'
schema_version = 2

[sources]
include = ["**/*.pietto"]
TOML
cat > "$work/shop/model/orders.pietto" <<'PIETTO'
export source orders, source lines, relationship LineOrder

shape Order:
    order_id: Int
    customer: Text
    order_key = unique(order_id)

shape Line:
    order_id: Int
    line_no: Int
    product_id: Int
    qty: Int
    line_key = unique(order_id, line_no)

source orders: Order = postgres.table("app.orders")

source lines: Line = postgres.table("app.order_lines")

relationship LineOrder(line: Line, order: Order): line.order_id == order.order_id
PIETTO
pietto contract draft --project "$work/shop" --dialect postgres --from "$work/shop.sql" \
    --emission-contract contract.json --write > "$work/draft.json"

cat > "$work/legacy/units.sql" <<'SQL'
SELECT o.customer, SUM(l.qty) AS units
FROM app.orders AS o
JOIN app.order_lines AS l ON l.order_id = o.order_id
GROUP BY o.customer
SQL
pietto import convert "$work/legacy/units.sql" --dialect postgres --database warehouse \
    --project "$work/shop" --module reports/units.pietto \
    --emission-contract contract.json --name units --output "$work/reviews/units"
```

The project gains `reports/units.pietto`:

```text
from "model/orders.pietto" import source orders, source lines
from "model/orders.pietto" import relationship LineOrder

query units:
    let o = orders
    let l = lines
    from o
    inner join l on LineOrder(l, o)
    group by o.customer
    select:
        customer = o.customer
        units = sum(l.qty)
```

`--module` and `--emission-contract` are relative to the project's root. The module must be a new file
that the `[sources]` of `pietto.toml` select, and the project must check before the command
starts. A project that is a package root takes no new module this way. `--output` gets
`original.sql`, `generated.sql` and `review.json`. The command prints each file that it wrote, and
`emit-sql` on the project then gives the text of `generated.sql`.

- **Tables.** A table of the SQL is the source whose entry in the contract has its schema and name,
  whatever the source is called. The source must be exported, which the export of its model alone
  does not do. No such source is `sql_table_missing`, and two are `sql_table_conflict`: the importer
  chooses none. On MySQL a report reads the tables of one database, the one that `--database` names.
- **Columns.** A column that the shape leaves out is `sql_column_missing`. Add a field for it to the shape,
  and write the source's entry again:
  `pietto contract draft --project ROOT --dialect postgres --emission-contract contract.json --replace lines --from shop.sql --write`.
  No field can have a name such as `Order Date`: add the field under the
  [name that a draft gives it](spec/contract-snapshot-v1.md#names-of-a-new-module), `order_date`, which the
  command finds where [no other column](spec/contract-snapshot-v1.md#the-column-of-a-field) would get it. For another name write the column's name into the source's
  [entry](project-package.md#writing-a-contract-for-an-existing-database) by hand, as `"name": "placed", "column": "Order Date"`.
  `--replace` keeps an unambiguous mapping to a column of the same table.
  [Conflicting mappings](spec/contract-snapshot-v1.md#the-column-of-a-field) need review.
- **Relationships.** Where the equalities of an `ON`, or those of a comma list, between a new table and one
  other table are the whole body of one exported relationship, the call stands in their
  place, and further tests stay beside it. A relationship that has the name of a built-in function is
  imported under another one, as in `import relationship first as first_2`. A relationship whose body has another test, one
  that the module cannot import and one of more than two rows are not used. Two relationships with
  the same body leave the equality as it is, and `review.json` names both. The generated
  SQL compares the same columns either way.
- **Keys.** The keys are those of the shapes. A total that a JOIN would add twice is `PIE-S2333` at its place in
  the SQL.
- **Names.** An import whose name the module already has, for its query or an alias, gets another one:
  `import source orders as orders_2`.

For a table that no source of the project reads, name a file that describes it with `--from`. The
inputs are a catalog snapshot, a schema dump and, on DuckDB, an Arrow or Parquet file.

```sh
cat > "$work/legacy/names.sql" <<'SQL'
SELECT l.order_id, p.name
FROM app.order_lines AS l
JOIN app.products AS p ON p.product_id = l.product_id
SQL
pietto import convert "$work/legacy/names.sql" --dialect postgres --database warehouse \
    --project "$work/shop" --module reports/names.pietto --from "$work/shop.sql" \
    --emission-contract contract.json --name names --output "$work/reviews/names"
```

The new module then declares a shape with the keys and the columns of the table, also those that the
statement does not read, so that the next report finds them. It leaves out a column whose type
Pietto does not have, and gives a column such as `Order Date` [another name](spec/contract-snapshot-v1.md#names-of-a-new-module). The module gets a source too, as `pietto contract draft --module` writes it, and the
contract an entry for each table that the statement reads and that had none. The entries that were there
stay as they are. A relationship is drafted between two new tables only. `project.drafted` in `review.json` lists
[what the catalog does not prove](spec/contract-snapshot-v1.md#other-inputs).

A draft writes the collation of the bytes into an entry also where the file does not state the column's
own. With `--from` the importer compares each text column with the file, in entries that were there too, and
names the collation as a [premise](#compare-the-numbers). A file without the column or its table, such as a dump of
the new table alone, confirms nothing: the premise is `(not stated)`, and on PostgreSQL a report that sorts
by the column is refused. Repeat `--from` with a file that describes the other tables too. Without `--from` the importer trusts the
contract, so check a drafted entry with `pietto contract check` against a catalog snapshot first.

Nothing that exists is overwritten but the contract, and that only while it still holds the bytes that the
command read and no other program holds a lock on it. When a step fails, the module and the new entries are taken
back. A run that is killed can leave them
without a whole `--output`, where `review.json` is written last. Remove the module and the entries then, and run the
command again. With
[`--draft`](#write-a-draft) a refused statement leaves the project alone: `--output` gets the module
as `units.pietto.draft`, a name that no project selects.

`project` in `review.json` lists the module, and the `sources` and `relationships` that it reads, each by module and
name, `ambiguous` with the place of each equality that more than one relationship has, and `drafted`. It
is null for a new project.

## Compare the numbers

`review.json` lists in `certificates` how each part of the SQL became a part of the module:
the rule, the construct, and the place in both texts. Before anything is written, a second
reader parses the SQL and the module again and checks each certificate. A statement that fails there
is refused with `PIE-M1009`; please report it.

`premises` of a certificate names what the equality of the two parts rests on.
The text summary of `import convert` and `import dbt` calls out `quotient_places` when a
converted expression depends on rounding. In JSON, check the certificates in `review.json`,
under each model for dbt. Conversion leaves `equivalence` at `unknown`.

| `key` | The rows are the same when |
| --- | --- |
| `text_collation` | the collation that `about` names, a column's or for a text made of constants the connection's or on PostgreSQL the database's, tells no two texts of the data apart in another way than their characters. Under a collation that ignores case, as MySQL's default does, `status = 'open'` finds `OPEN` in the original and not in the converted query, and the texts sort in another order. The connection's also distinguishes constant texts in [keys and conditions that MySQL can take for one another](#keys-that-mysql-reads-as-outputs). `lower` and `upper` change the letters that the collation knows. `about` ends in `(not stated)` where no input says the collation. That is so for each text column of DuckDB and SQLite, whose contract names how Pietto's SQL compares and not how the table does, unless a schema dump that `--from` reads declares the column with a `COLLATE`, such as `NOCASE`; and for a source of a project or of a dbt project, where the file of `--from` does not say it. It ends in `UUID` for a column that the file declares as one, which DuckDB [compares by its value](#give-the-keys-of-the-tables). |
| `quotient_places` | the decimal places of an average or a quotient do not matter. PostgreSQL chooses them by the value, MySQL gives four more than the dividend has, and DuckDB and SQLite give a binary64 number. For a decimal average or quotient without an enclosing `round`, Pietto uses the greatest operand scale or 12 decimal places, whichever is larger. On MySQL `about` names the default of `div_precision_increment`, which sets them. MySQL computes on with more digits, and rounds an average, a quotient or a value computed from one to the places of its type where the module has a `round`: in the outputs of the statement and of a CTE or a derived table with groups, a window function, `DISTINCT`, a `LIMIT`, a set operation, or an output that has a subquery and a column of its row, such as `x IN (SELECT ..)` or `x / (SELECT sum(x) ..)`; in a key of `GROUP BY`, `PARTITION BY` or `ORDER BY`; in `count(DISTINCT x)`; and in what a window function reads or gives or an expression has beside one, but for a part that reads no column, such as `(SELECT avg(x) ..)`. Elsewhere its plan can decide which digits count: for a total, or an expression of keys, that a query with a `GROUP BY` computes on with, an equality of a `JOIN` or of `x IN (SELECT ..)`, and a filter over one of those blocks, which it can move into the block. |
| `binary64_arithmetic` | the last digits do not matter, nor what they decide: a row at the edge of a filter, a pair of a JOIN on such a number, or two rows that are one in a group or a `DISTINCT`. `x.price + 0.1 = y.price` misses the pair 0.20 and 0.30 there, since 0.2 + 0.1 is 0.30000000000000004. SQLite computed this in binary floating point, and Pietto computes it exactly. An amount that passes signed 64 bits, counted in units of its last decimal place, fails in Pietto's SQL, where SQLite gives a rounded one. |
| `zero_divisor` | no divisor is zero: MySQL and SQLite give NULL and DuckDB's `/` an infinity or NaN, and Pietto's SQL fails, as DuckDB's `//` does. |
| `like_case` | `PRAGMA case_sensitive_like` is off, as it is unless a connection sets it. |
| `year_digits` | every year has four digits: SQLite writes the year 999 as `0999`. |
| `total_range` | the total fits the range that `about` names; beyond it Pietto's SQL fails. For a total or an average of a `Float` on DuckDB and SQLite the range is that of the finite numbers of binary64, beyond which the engine gives an infinity. |
| `number_range` | the result of `+`, `-`, `*` or `/`, a negative or an absolute value, a value that a `CASE`, `coalesce` or `nullif` gives, or on SQLite a number in a comparison, such as one with a decimal total or an average, fits the range that `about` names. Beyond it Pietto's SQL fails, where a server goes on in a wider type, DuckDB and SQLite give an infinity for a `Float`, and SQLite gives a `REAL` or [keeps the integer](#duckdb-and-sqlite). A product or a quotient of `Float` numbers that is too small for binary64, such as the square of `1e-200`, fails too, where MySQL, DuckDB and SQLite give 0. For a set operation of `YEAR(x)` on MySQL the range is the years 1901 to 2155: the server gives 0 for another year, and Pietto's SQL the year. |
| `integer_range` | each integer that is compared with a `REAL` column of SQLite, or stands with one in the values of a `CASE`, `coalesce` or `nullif`, lies in the range that `about` names. SQLite keeps and compares the exact integer, Pietto's SQL a binary64 number. |
| `session_time_zone` | the session that runs the original has the `time_zone` that `about` names. MySQL shows, sorts and groups a `TIMESTAMP` column in the time zone of the session, by default that of the server, and Pietto's SQL in UTC. |
| `float_order` | the order in which binary64 numbers are added does not matter. |
| `null_order` | the session keeps DuckDB's default place of NULL. |
| `rollup_values` | MySQL returned the right rows for the original. For `WITH ROLLUP` on MySQL 8.4.13, check the case named by `about` in [Subtotals and totals](#subtotals-and-totals). |
| `output_label` | nobody reads the output by the label that the server chose. On MySQL it also names the label that an output can lose to a later one which [shows the same constant](#keys-that-mysql-reads-as-outputs). |
| `base_table` | the relation that `about` names is a table, and no view: beside an output `u AS v` MySQL [reads the key `v`](#keys-that-mysql-reads-as-outputs) as `u` where both are columns of a view, and Pietto's query as the column `v`. Beside a constant `'v'` without a label a `HAVING` reads the constant where a view computes the key `v`. |

### PostgreSQL parameters

For PostgreSQL, confirm the original binding types
with the caller before importing an integer comparison with a parameter.
For example, a report with `WHERE qty >= $1 AND order_id = $2` and two
known PostgreSQL bigint arguments can use the following command.

```sh
cat > "$work/legacy/typed.sql" <<'SQL'
SELECT order_id, qty FROM app.lines WHERE qty >= $1 AND order_id = $2
SQL
pietto import convert "$work/legacy/typed.sql" --dialect postgres --database warehouse \
    --emission-contract examples/projects/postgres/contract.json \
    --name typed --output "$work/reviews/typed" --parameter-types int8,int8
```

List one `int8` per position, starting at `$1`, up to 64. The example declares
`arg1` and `arg2` as `Int | None`. The importer verifies each generated
server position and physical type. Repeated references to a position
share the same value. Unknown or unused types, gaps and positions that
would be renumbered fail. Check `source.parameter_types` in `review.json`.
No value is supplied or saved. Leave off the option for unparameterized SQL.

Each candidate must also pass normal Pietto project checks and SQL
emission for its target. A failed check or emission leaves no project but a
[draft](#write-a-draft) that you asked for.

### DuckDB sums

DuckDB returns `HUGEINT` for `SUM` of a `BIGINT` column and keeps a total
beyond signed 64 bits. Pietto's `sum` of an `Int` returns an `Int` and fails
the statement there, as `CAST(SUM(amount) AS BIGINT)` does. A plain `SUM(amount)` converts with
the premise `total_range`. For larger totals, cast the Arrow column to
`decimal128(19, 0)` before registering it and declare the field as `Decimal(19, 0)`.

DuckDB's own total of a decimal column has 38 digits. Pietto's has 19 more than
the column, at most 38, so a consumer that reads the exact type can see
`DECIMAL(31, 2)` in place of `DECIMAL(38, 2)`. The values are the same.

Beside a value with more decimal places DuckDB's total leaves no digits for them. In
`COALESCE(SUM(amount), 0.125)` with an `amount` of two places DuckDB rounds `0.125` to `0.13`. The same holds for any
number whose type has too many digits before the point, such as `ROUND(x, 2)` of a `DECIMAL(38, 9)` or `x * 2` of a
`DECIMAL(28, 4)`. The importer refuses such a `CASE`, `COALESCE` or `IN (SELECT ...)`. Cast the longest number first,
as in `CAST(SUM(amount) AS DECIMAL(18, 2))`.

The guard that PRQL writes, `CASE WHEN MAX(amount) IS NULL THEN NULL ELSE
COALESCE(SUM(amount), 0) END`, converts like SQL's `SUM(amount)` when both
aggregates read the same column. The guard requires plain calls. An ordering
inside `MAX` or an ODBC function escape around a call prevents this conversion.

### Names that are also functions

If a source has a column named like a keyword, confirm the intent
on the original engine before attempting a rename.

| Target | Expression in the original SELECT | Meaning |
| --- | --- | --- |
| MySQL | `UTC_DATE` | Current date, even with a column of that name. Conversion refuses it. |
| MySQL | `e.UTC_DATE` | Column on input `e`. Keep the dot next to the column. |
| MySQL | `seq ISNULL` | Column `seq` with label `ISNULL`. |
| PostgreSQL, DuckDB | `wait_minutes ISNULL` | Boolean test, which has no rule. Use `AS isnull` only for a rename. |
| SQLite | `id ISNULL` | Integer test result. A rename needs quotes, as in `id AS "isnull"`. |

Whitespace around a dot can change whether MySQL accepts an unquoted keyword. Keep the opening
parenthesis next to a function name there.

## Convert a dbt project

`pietto import dbt` reads the two artifacts that dbt Core 1.12.8 writes, and no template: the SQL of
a model is what dbt compiled. It does not run dbt and connects to nothing. Build the
project and write its artifacts first.

```text
dbt build
dbt docs generate
pietto import dbt . --dialect postgres --output ../shop-pietto
```

`target/manifest.json` and `target/catalog.json` must be of one project and of the adapter that
`--dialect` names, `postgres`, `mysql` or `duckdb`, each of at most 16 MiB. `dbt build` leaves the
catalog as it was, so run `dbt docs generate` last and for the same target: a catalog that lists a relation
under another name than the manifest is refused with `draft_input_mismatch`. The new project keeps the graph:

| dbt | Pietto |
| --- | --- |
| a model of the kind `view`, `table`, `ephemeral` or `materialized_view` | a query in `models/FOLDER/NAME.pietto`, in the folder that it has in dbt; a model of a package stands in `models/PACKAGE/FOLDER/` |
| `ref('orders')` | `from "models/orders.pietto" import query orders` |
| a group of sources | a module `sources/GROUP.pietto` with a shape and a source for each table, [drafted from the catalog](spec/contract-snapshot-v1.md#other-inputs) |
| `source('raw', 'orders')` | `from "sources/raw.pietto" import source orders` |
| a seed, and a model that is not converted | a source in `sources/dbt_tables.pietto`, which reads the table that dbt builds; a second table of one name, in another schema, stands in `sources/dbt_tables_2.pietto` |
| the tests `not_null` and `unique` of a source or a seed | a field that is not `None`, and `unique(...)` |
| the same two on a model that passes on every row of one table | the same, in the shape of that table |
| `not_null`, `unique`, `relationships`, `accepted_values` elsewhere | a [`check`](language.md#data-rules) in the module of the model or source |

`contract.json` describes the tables, `original/` has the compiled SQL of each model and
`generated/` the SQL that Pietto writes for it. Each model converts by [the rules](#see-what-converts)
of `convert`, and its SQL is `VERIFIED` before anything is written.

A query reads the data of now. A model that dbt stores as a table holds the rows of its last run, so
the two differ until dbt runs again. `review.json` gives the kind of each model in
`materialized`, and in `hooks` how many hooks dbt runs beside it.

**What is not converted.** These models are named with `PIE-M1005`:

- an incremental model or a snapshot, which keeps the rows of earlier runs: no query over what it reads
  gives them;
- a model that is not written in SQL, or whose kind the project builds by a materialization of its own;
- a model with a hook that may change its rows, such as a `delete from {{ this }}`. A hook that begins
  with `grant`, `revoke`, `analyze`, `vacuum`, `comment` or `create index`, or an `alter table` whose one action adds
  a key or a constraint or sets the owner, changes none. A hook that calls a macro is not read, so its model stays
  with dbt, and so does one with an `alter table` in which another value than `this`, `ref()` or `source()` stands
  for more than the table or the new owner, as in `add primary key (id) {{ var('more') }}`: it may add an action.
  What a `var()` or an `env_var()` holds in the place of a name, or in another hook, is taken for a name;
- a model that is named, by `ref()` or by its table, in a hook that may change rows: a hook of another model, or one
  of `on-run-start` and `on-run-end`. A hook that changes a table without naming it, such as a macro that looks for
  tables or a `delete` through a view, is not followed;
- a table with an enforced dbt contract whose columns may not keep the values of its SQL: dbt creates it with
  the contract's types and then inserts, so `numeric(12,1)` rounds `10.05`. The message names the column.

A model with a part that has no rule is refused at its place in the compiled SQL.
The command exits with 1 and writes the other models. What reads such a model reads
its table: keep dbt building it. `tables` in `review.json` lists each one with its readers. An
ephemeral model has no table, so those that read it are left to dbt with it.

```text
shop/models/orders_seen.sql:1:1 PIE-M1005 error: the importer does not convert model.shop.orders_seen: an incremental model keeps the rows of earlier runs, which no query over what it reads gives
hint: leave it to dbt, whose table the converted models read, or write it as a Pietto query
```

**Keys and types come from tests.** dbt's catalog states no key, no `NOT NULL` and no collation. A
`unique` or `not_null` test proved its rule for the rows of its last run, and Pietto's SQL relies
on it from then on. Run the rules of the new project on the database before you use it, and again when
the data changes: `pietto emit-sql --project DIR --all --kind check --dialect postgres --emission-contract contract.json`
writes them, those of the shapes included. Name a [catalog snapshot or a schema dump](spec/contract-snapshot-v1.md#other-inputs) with
`--from`, and what the database enforces takes the place of the catalog's entry.

**Texts and their order.** On PostgreSQL a model that sorts a text is refused
where no input says that the database sorts by code points, because it may sort by a language. `min` and `max` of a
text have no rule, whatever the input says. A catalog snapshot
says it of each column and of the database, whose collation a text of literals has, such as
`CASE WHEN amount > 5 THEN 'big' ELSE 'small' END`. A schema dump says it only of a column that it writes with
`COLLATE "C"`. `text_collation` in `review.json` names each other read of a column whose collation is not stated,
at the model that reads it from its table; it holds for the models over that one too. On MySQL a project needs `--from`: dbt's catalog names no
character set, and without one a text column has no type in Pietto.

**Columns that are left out.** A shape leaves out a column whose type or name Pietto does not have, such as
`Order Date`. A model that reads such a column, or reads the table with `SELECT *`, is refused, and the message names the
column and says whether its type or its name is why. A cast in the database gives a column another type, and a view
gives it another name. A table whose name is no Pietto name, such as `2024_sales`, has no source, and on DuckDB neither have two
tables of one name in two schemas, because Arrow registers a table without its schema.

**Tests that become nothing** are listed in `tests` of `review.json` with the reason: a test with a
`where`, a `limit`, a threshold or the severity `warn`, one of another package or of your own SQL,
one for which the project or a package replaces a macro of dbt, such as `default__test_unique` or `get_where_subquery`, whose name the reason gives, one of a column or a table that the project does not declare, and an accepted value that dbt would write as something else, such as one with a quote. On MySQL a
test compares texts by the column's collation and a check by code points, so `Open` can
pass the one and break the other.

Not read are analyses, exposures, metrics, semantic models, saved queries, unit tests, grants, and the
constraints of a dbt contract. An
emission contract has at most 1 MiB, about 3,700 columns, and the command refuses a project whose
tables have more. The time grows with the models and still more with their tests, whose checks the compiler
writes too. In layers where each model reads two others, 60 models with 90 tests took half a minute on one core of a
server, 150 models with 225 tests two minutes, and 300 with 450 five. The command prints nothing before
it ends.

## Compare two contracts

Use `pietto import compare-contracts BEFORE AFTER [KEYS]` before converting a report.
It reads two `pietto.emission-contract.v1` snapshots, also of two targets, and prints one JSON
report. It needs neither a database nor a destination directory. Run this
control first.

```sh
base=examples/projects/postgres/contract.json
pietto import compare-contracts "$base" "$base"
```

Expect `changed: false` and `key_evidence: "unknown"`. Substitute a newer
snapshot for the second argument to inspect drift. If you know which keys
the original report relies on, pass a third file such as this one.

```json
[
  {
    "selector": {"module": "main.pietto", "kind": "source", "name": "lines"},
    "fields": ["order_id", "qty"]
  }
]
```

This example describes a dependency to review. It makes no uniqueness
claim. A change in `qty` nullability affects that pair. A change only to
a different field leaves the pair out of `affected_keys`. A target or
environment change affects all supplied keys. A changed relation, scan
or premise affects the keys of that source.

Read `pietto.contract-comparison.v1` as a structural comparison.

- `sources` lists changed, removed and added selectors. Source position
  changes are visible. Exact logical names identify fields. A rename
  appears as removal and addition. Changed fields include before and
  after positions, physical column names, storage details and nullability.
  `representation_changes` names changed members without listing domain bounds.
- Provide ordered, nonempty keys referring to the first snapshot only.
  An explicit empty list records supplied evidence with no keys.
  Duplicate selectors, ambiguous columns, incorrect field ordinals or
  unknown key references fail the comparison. Physical column names
  match exactly for PostgreSQL and DuckDB Arrow registrations. For MySQL
  and SQLite, names that differ only by ASCII case collide.
  List fields in ordinal order starting at zero. Use strings for range
  bounds. A JSON number that needs floating-point decoding is refused
  to avoid hiding changes through rounding.
- Exit 0 means the comparison succeeded, including when `changed` is true.
  Exit 2 indicates a refusal; the message says what is wrong and in which of the
  files. The report never reads a live schema,
  establishes full contract validity, proves equivalence or updates files.
  Recheck each candidate with the compiler and the intended target.

## Compare two results

A conversion that is VERIFIED still has to give the rows of the original. Run both
statements with your own tools on the same data, write each result to a file, and
compare the files. Pietto runs neither statement.

```sh
pietto import compare-results original.csv converted.parquet \
    --emission-contract result.json --source report --samples 5
```

```text
different: 1 of 3 rows only in A, 1 of 3 rows only in B
only in A: order_id=1, total=1.5
only in B: order_id=1, total=1.51
```

The order of the rows does not count, and how often a row appears does. Without
`--samples K` the command prints counts and column names and no value; with it, at
most K different rows, 1000 at the most.

- **Files.** Each file is an Arrow IPC file or stream without compression, a Parquet
  file, or a `.csv` file. The last part of a path must not be a link. An Arrow or CSV
  file may have 512 MiB, and the rows held at one time 1 GiB.
- **Columns** pair by position, since a database names a column without a label in its
  own way. A different name is printed and changes nothing. Another number of
  columns, or two types that do not compare, is an input error.
- **Values** compare as Pietto compares them. None matches None. `Int` and `Decimal`
  compare by value, so `1.5` equals `1.50`. `-0.0` equals `0.0`. Texts are equal when
  they have the same characters, and a `UUID` is its lower-case text. A `Float`
  compares only with a `Float`: cast one of the two in its statement. An `Instant` is
  an Arrow or Parquet timestamp with any time zone. It compares as one point in time,
  and only with an `Instant`. A `Duration` is
  an Arrow `duration` of any unit and compares only with a `Duration`. Parquet and CSV
  files have no such type: select its seconds for them, with `extract(epoch from x)` in
  the original and `total_seconds(x)` in Pietto.
- **A value that Pietto does not have** is refused: a `Float` that is NaN or an
  infinity, a day outside the years 1 to 9999, a time finer than a microsecond. So is
  a column of another type, such as a list.
- **A Parquet file** is read by DuckDB. A column that DuckDB would read as another value
  than the file's is refused: a decimal of more than 38 digits, a timestamp stored as
  INT96, and a number or day whose type the file states only as a `LogicalType`, without
  the older `ConvertedType`. Cast it, store the timestamps as TIMESTAMP, or write Arrow.
  So is a duration that PyArrow wrote as an integer without its unit, and an extension type
  other than `arrow.uuid`. A file written with `store_schema=False` does not say that a
  column was one of these, and the column compares as an integer. Pietto cannot
  see what the writer has already changed: DuckDB writes a `HUGEINT`, which the sum
  of an integer column is, as a DOUBLE with about 16 digits. Cast the sum to
  `DECIMAL(38, 0)`, or write Arrow or CSV.
- **A CSV file** has no types. `--source` names a source of an
  [emission contract](project-package.md) whose `column` names are those of the header.
  The first row has to be that header. A value without characters is None, and `""` is
  the empty text. Dates are written `2026-01-02`, timestamps `2026-01-02 03:04:05` with up
  to six decimals, a `Bool` as `true`, `t` or `1`. An `Instant` needs its offset from UTC,
  as in `2026-01-02 03:04:05+00`, which PostgreSQL and DuckDB write. MySQL writes none:
  select its time in UTC there, with `local(at, "UTC")` in Pietto, and give the column the
  domain `timestamp`. A `Bytes` column needs Arrow or Parquet.
  A `Json` column is compared in no format: cast it to a text in the statement, and give
  it the domain `text` in the contract. `\copy (...) to 'result.csv' csv header` of `psql`,
  DuckDB's `COPY` and Python's `csv` module with `QUOTE_NOTNULL` write such files. MySQL's
  `INTO OUTFILE` does not: it writes `\N` for NULL, which is a text here.

With `--format json` the `kind` of an input error is `result_columns` for columns that do
not compare, `result_value` for a value that Pietto does not have or that is not of its
column's type, `emission_contract_read` for the contract and `file_read` for a file. The
message names the column and the row, never the value; a column of a CSV file that the
source does not have is named by its place.

An average or a quotient can differ in its last places. Compare the unrounded results first.
In report 1, for example, PostgreSQL gives `102.9833333333333333` for the average price of
240 lines worth `24716.00` in all. The converted `avg_price` is a `Decimal(25, 12)` and
gives `102.983333333333`. The exact comparison fails. If the report needs all the original
digits, keep that calculation in SQL. Check filters, joins, grouping and ordering too.
Rounding a result column cannot recover rows lost to an earlier rounding difference.

Only if the report allows a particular scale, use `--decimal-places NAME=N` once for
each such column. It rounds the `Int` or
`Decimal` column `NAME` of A, and the column in its place in B, to `N` decimal places
before the rows are compared, a tie away from zero.

```sh
pietto import compare-results original.csv converted.csv \
    --emission-contract result.json --source report --decimal-places avg_price=12
```

```text
equal after rounding: 4 rows
column 8: avg_price rounded to 12 decimal places in A and in B
```

Take for `N` the places that the file with fewer of them has, as here. A value that its
database has already rounded is rounded a second time, so two results of one exact value
can still differ by one in the last place. That is rare with this `N`; with one place
less it happens to about one value in twenty.

Equal results on one set of data prove nothing about other data.

## Review the new project

When present, `outline` in `review.json` describes the source query as normalized
by the parser. It can be `null` even for a verified conversion. Read `original.sql`
for exact spelling and comments.
`blocks` lists CTE definitions in declaration order, followed by the
outer query with `cte: null`. Each block lists every input in order,
including repeated aliases, the join kind and `on` condition, then
`where`, `group_by`, `select` and `order_by`. A CTE input's `cte`
identifies its definition. For PostgreSQL and DuckDB, sort keys record direction,
NULL placement and whether each was explicit. Row count remains unknown.
Use the outline to compare intent with the generated SQL. It provides
no proof of equivalence or business meaning.

Choose a private, existing directory for `--output`. The command refuses a
destination that holds anything, so manual edits survive: generate a new
conversion into a fresh directory and compare it with your reviewed project.
Comments remain in `original.sql`. SQL, identifiers, paths, contracts and reports
may contain sensitive information. Restrict access and review them before sharing.

`review.json` holds SHA-256 digests of the files as they were written. For a converted report the
[review tools](../tools/pietto-review/IMPORT.md#review-changes-before-switching)
compare a directory with them, and can start a local MCP server on the project. They do not read
the `review.json` of a [T-SQL conversion](#convert-a-sql-server-report), a
[dbt project](#convert-a-dbt-project) or a [draft](#write-a-draft) (`review_format`). Compare
its digests yourself, as with `sha256sum`.

`check: passed` and `emission: VERIFIED` mean the generated project passed
the compiler checks under the supplied contract. Execution, readback,
policy and equivalence remain unknown. Compare column names, order, types,
NULLs, duplicates and row counts using the same authorized role, session
settings and data snapshot in a separate controlled environment. Verify
consumers, refresh behavior and rollback before changing ownership.
