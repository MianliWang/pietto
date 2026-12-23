# Review a legacy SQL query with Pietto

Start with a read-only inventory. Then choose one query and a matching
source contract. The experimental `pietto-import` binary creates a new Pietto
project for review on the same target and leaves the old repository in place.
Keep running the existing pipeline until you have independently checked the
result, permissions and downstream consumers.

The binary runs locally on Linux. It does not connect to a database, execute
SQL, render templates, run dbt or install anything in the source repository.
Build it from the Pietto checkout with Cargo. The first build may download
locked dependencies. Add `--offline` to Cargo once they are cached.

## Try one report

From the root of this checkout, use the same shell for the following
commands. The example uses a private temporary directory and the
[example contract](../../examples/projects/postgres/contract.json).

```sh
pietto_import() {
    cargo run --quiet --locked --manifest-path tools/pietto-review/Cargo.toml \
        --bin pietto-import -- "$@"
}

work=$(mktemp -d)
mkdir "$work/legacy" "$work/reviews"
cat > "$work/legacy/report.sql" <<'SQL'
SELECT l.order_id, COUNT(*) AS n
FROM app.lines AS l
WHERE l.qty >= 2
GROUP BY l.order_id
SQL

pietto_import scan "$work/legacy" postgres
pietto_import postgres "$work/legacy/report.sql" warehouse \
    examples/projects/postgres/contract.json order_counts "$work/reviews/first"
```

The arguments after `postgres` are the SQL file, database name, contract,
Pietto query name and new output directory. Here the filter applies before
grouping. The report counts qualifying lines per order, including duplicates.
The query in `main.pietto` reads as follows.

```pietto
query order_counts:
    from lines
    where qty >= 2
    group by order_id
    select:
        order_id
        n = count()
```

For an example that stops at review, change the input to
`SELECT * FROM app.lines` and request a different output directory.
The scan can return `parsed_unbound`, but conversion rejects the wildcard
with `sql_unsupported`. List the intended columns explicitly after checking
their names and order. Keep unsupported queries in the existing project.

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
pietto_import postgres "$work/legacy/matches.sql" warehouse \
    examples/projects/postgres/contract.json matching_lines "$work/reviews/matches"
```

The CTE becomes a local `let larger:` in `main.pietto`. The filter
`qty >= 2` stays inside that block. An order with just one line of one
unit produces a row with NULL `matching_qty`. Moving the filter to
`WHERE b.qty >= 2` after the join would lose that row. An order with
two qualifying two-unit lines produces four rows, including self-matches.

When the SQL mentions more than one physical input occurrence,
`review.json` lists them in `source.occurrences`. The example reads
`app.lines` twice. Each reference to a physical source appears where
written, first in CTE declaration order and then in the outer query.
Trace each reference through `outline.blocks` in `review.json` and compare
it with the local bindings in `main.pietto`. In this example the first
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

Use the same shell and [example projects](../../examples/projects).
These targets accept direct columns and aliases from one input with
an optional filter.

```sh
echo 'SELECT e.seq, e.delta_cents AS amount FROM app.entries AS e' > "$work/legacy/deltas.sql"
pietto_import mysql "$work/legacy/deltas.sql" app \
    examples/projects/mysql/contract.json deltas "$work/reviews/mysql"

echo 'SELECT wait_minutes AS minutes FROM visits WHERE wait_minutes >= -3 OR wait_minutes IS NULL' > "$work/legacy/waits.sql"
pietto_import duckdb "$work/legacy/waits.sql" arrow \
    examples/projects/duckdb/contract.json waits "$work/reviews/duckdb"

echo 'SELECT id, occurred_at FROM main.events' > "$work/legacy/times.sql"
pietto_import sqlite "$work/legacy/times.sql" main \
    examples/projects/sqlite/contract.json times "$work/reviews/sqlite"
```

DuckDB uses the Arrow registration key `visits`. The generated SQL
expects the compiler's Arrow input layout. Check both registrations
against the same data when comparing the two queries.

## Read an inventory

`scan PATH [DIALECT]` accepts a SQL file or directory. Choose `postgres`,
`mysql`, `duckdb` or `sqlite` for the whole scan. Omit the dialect to
find files needing a choice. For mixed repositories, scan each relevant
subdirectory with its own dialect. No contract is needed.

- `parsed_unbound` means sqlparser 0.64.0 recognized one top-level query.
  It says nothing about server acceptance, read-only behavior, binding or
  equivalence. A query can contain a modifying CTE.
- `sql_multiple` counts queries in a script. Empty files, templates,
  conditional comments, unsupported statements and parse failures get their
  own statuses. Inspect every entry even when the command succeeds.
- The scan includes regular `.sql` files and reports excluded directories.
  It skips `.git` and, for a dbt root, top-level `target`, `dbt_packages`
  and `logs`. Matching models appear in `models` with their source paths
  and dependencies. One model and its compiled file describe the same work.

Commands return JSON on stdout. A command failure writes a JSON error to
stderr and exits with code 2. Preserve the original files to investigate
reported gaps.

## Review a dbt model

Supply an existing dbt project with trusted artifacts from one build. The
pilot expects dbt-core 1.12.8, a v12 manifest and the PostgreSQL adapter.
The trial used dbt-postgres 1.11.0. Confirm that adapter version separately.
For a project named `trial` with `models/report.sql`, provide the source
file, `target/manifest.json` and
`target/compiled/trial/models/report.sql`.

```sh
pietto_import scan "$dbt_root" postgres
pietto_import dbt-postgres "$dbt_root" model.trial.report warehouse \
    examples/projects/postgres/contract.json order_counts "$work/reviews/dbt"
```

Set `dbt_root` to your project path and use its exact model ID and contract.
The example expects a project-owned SQL view whose query uses
`FROM {{ source('shop', 'lines') }} AS l`. That source must resolve to
`"warehouse"."app"."lines"` in the compiled SQL. The model must use
one literal source call, one table occurrence and a one-source contract.
The rest of the SQL must match exactly.

You can use up to eight local, nonrecursive CTEs in a single chain.
For example, this model filters lines, then counts them per order.

```sql
WITH input_lines AS (
    SELECT order_id, qty FROM {{ source('shop', 'lines') }}
), kept AS (
    SELECT order_id FROM input_lines WHERE qty > 1
)
SELECT order_id, COUNT(*) AS n FROM kept GROUP BY order_id
```

Each block must read one input. Use every CTE and follow the PostgreSQL
rules [below](#check-the-limits). The dbt command rejects joins, including
two aliases of the same CTE, additional source calls, `ref()` dependencies
and CTEs injected by dbt.

`snapshot_matches_files` records agreement between the manifest, the model
and the compiled file. The model comparison normalizes line endings and
outer whitespace. The compiled file comparison is exact. If either file
has changed, obtain a consistent build from the project owner and scan
again. A matching snapshot alone cannot establish freshness. Conversion
also checks dependency edges, quoting, physical identity and expansion.
Conflicting objects, hooks, custom source macros, incremental models and
unsupported graph shapes block conversion. dbt retains responsibility for
materialization, scheduling, tests and grants.

## Check the limits

Use an [emission contract](../../docs/project-package.md#writing-a-contract-for-an-existing-database)
for the selected target. The argument immediately after the SQL file
identifies the database or namespace. No server is contacted to check it.

| Command | Contract release | Argument | Physical input in SQL |
| --- | --- | --- | --- |
| `postgres` | 18.6 | Database name | `schema.table` or `database.schema.table` with matching database |
| `mysql` | 8.4.12 | Database name | `database.table` |
| `duckdb` | 2.0.1 | `arrow` | Bare registration name |
| `sqlite` | 3.53.1 | `main` | `main.table` |

In the contract, give each physical input one source selector
with module `main.pietto`. Use
`arrow_registration` for DuckDB and `relation_rows` elsewhere. Supply
field order, physical names, storage, nullability and premises. Unused
sources and ambiguous bindings fail. Mappings include selected integer,
boolean, text, float, date, timestamp, UUID and byte storages, plus
JSON outside SQLite. Unmapped storage blocks the whole contract, even on
an unselected field.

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

Direct projections and NULL tests preserve the declared type. A PostgreSQL
`numeric` column with no declared precision or scale lacks the required
evidence. SQLite has no fixed-point mapping. See [numeric types](../../docs/numeric-types.md).

Use one SELECT with unique output labels. Identifiers must fit 63 ASCII
characters, starting with a letter or underscore and continuing with
letters, digits or underscores. Some keywords are reserved. Wildcards
in the projection, arithmetic, DISTINCT, HAVING, windows, set operations
and limits are outside the conversion scope.

For **all four targets**, a `WHERE` clause may test a column with
`IS NULL` or `IS NOT NULL`, or compare an integer column with a signed
decimal integer on either side. Use `=`, `<>`, `!=`, `<`, `<=`, `>` or `>=`.
Combine predicates with `AND`, `OR` and parentheses. For example,
`(x >= -3 OR x IS NULL) AND x <> 0` drops a NULL row because the final
comparison is unknown. Removing the parentheses keeps it. Comparisons
with a NULL literal, implicit text conversions, fractions and out-of-range
integers are refused.

Keep signed integers in the inclusive range `-9223372036854775808` to
`9223372036854775807`. With the compiler in this checkout, a filter such as
`id >= -9223372036854775808` preserves the lower bound in generated SQL on
all four targets. The project compiler in the published 0.2.7 wheel
still refuses this form on PostgreSQL and
MySQL. Recheck a candidate with the compiler that will consume it.

For **MySQL, DuckDB and SQLite**, start with direct columns from one
input. Match physical names and qualifiers exactly. Use backticks for
quoted MySQL identifiers and double quotes for DuckDB and SQLite. Labels
must remain distinct ignoring ASCII case. Omit CTEs. DuckDB and
MySQL have additional forms below. Only DuckDB accepts a trailing
comment and selected ordering. The one comment that MySQL accepts is the
[hint](../../docs/language.md#mysqls-optimizer-switches) of a query that
Pietto wrote. Prefer ordinary spaces, tabs or line breaks. A Unicode line
separator can become part of a DuckDB label.
SQLite rejects a vertical tab at the start of a whitespace sequence.

If the source has a column named like a keyword, confirm the intent
on the original engine before attempting a rename.

| Target | Expression in the original SELECT | Meaning |
| --- | --- | --- |
| MySQL | `UTC_DATE` | Current date, even with a column of that name. Conversion refuses it. |
| MySQL | `e.UTC_DATE` | Column on input `e`. Keep the dot next to the column. |
| MySQL | `seq ISNULL` | Column `seq` with label `ISNULL`. |
| DuckDB | `wait_minutes ISNULL` | Boolean test. Use `AS isnull` only for a rename. |
| SQLite | `id ISNULL` | Integer test result. A rename needs quotes, as in `id AS "isnull"`. |

The direct targets accept only the column reads and renames in this
table. For qualified MySQL names, quote each keyword with backticks
when writing the original query. Whitespace around a dot can change
whether the server accepts an unquoted keyword.

DuckDB 2.0.1 also accepts an unquoted `region` column in these projections
and filters. Match the contract spelling, including the case. This exception
does not authorize `region` as an unquoted relation name or alias.

### DuckDB counts

For example, use the [visits contract](../../examples/projects/duckdb/contract.json)
and an Arrow registration named `visits`.

```sql
SELECT wait_minutes AS minutes, COUNT(*) AS n
FROM visits
GROUP BY 1
ORDER BY 2 DESC NULLS LAST
```

Group by direct integer columns or their one-based projection positions.
Use a label for every count. `COUNT(*)` and `COUNT(1)` include rows whose
key is NULL. `COUNT(wait_minutes)` excludes NULL values. For the last
line, use positions of counts with explicit `ASC` or `DESC` and explicit
`NULLS FIRST` or `NULLS LAST`. A count cannot be NULL. The importer
avoids relying on the original session's default ordering.

For `INNER JOIN` or `LEFT JOIN`, qualify each column and join integer
columns with equality, as in the MySQL example below. Use up to nine
occurrences. The importer can replace `COUNT(column)` with `count()`
when the field cannot be NULL after joining. Check both unmatched rows
and repeated matches when comparing the original and generated SQL.
A bare `SUM` of an Arrow int64 column remains outside this path. See
[DuckDB sums](#duckdb-sums).

A generator may leave a separate final line starting with `-- ` followed
by ordinary printable ASCII. Keep a single such comment. Embedded carriage
returns, additional comment markers and templates are refused. Compare
`original.sql` to inspect the exact text.

### DuckDB sums

DuckDB returns `HUGEINT` for `SUM` of a `BIGINT` column and keeps a total
beyond signed 64 bits. Pietto's `sum` of an `Int` returns an `Int` and fails
the statement there. The importer refuses the bare form on an int64 column,
including inside a `CASE` or `COALESCE` wrapper. Choose one of two rewrites
and compare results on totals near the 64-bit limits.

| Original | Contract storage | Result | Total beyond signed 64 bits |
| --- | --- | --- | --- |
| `CAST(SUM(amount) AS BIGINT) AS total` | `arrow_int64` | nullable `Int` | The statement fails with `PIE-R3003`, also for the groups that fit. Batches of a large result can arrive before the failure. Treat them as incomplete. |
| `SUM(amount) AS total` | `arrow_decimal128`, precision 19, scale 0 | nullable `Decimal(38, 0)` | The exact total. |

For the second row, cast the Arrow column to `decimal128(19, 0)` before
registering it and declare the field as `Decimal(19, 0)`. DuckDB then sums
it as `DECIMAL(38, 0)`. Arrow shows a `HUGEINT` total as the same
`decimal128(38, 0)`. Use one source without joins. A decimal sum over
joined rows fails with `candidate_check`.

Over a decimal column the importer also accepts the guard that PRQL
writes, `CASE WHEN MAX(amount) IS NULL THEN NULL ELSE COALESCE(SUM(amount), 0) END`.
Both references must resolve to the same column. It becomes `sum(amount)`
with the same type.

Both forms return NULL for a group without a non-NULL value. Give each
sum a label. A sum can be NULL, so it cannot be an `ORDER BY` position on
this path. The importer refuses `TRY_CAST`, `::BIGINT`, other target types
and `SUM(DISTINCT ...)`.

### MySQL joins and totals

For a MySQL join, use up to nine input occurrences, including repeated
reads of a table. Qualify every column. Use distinct bindings and join a
new input to an earlier one with `INNER JOIN` or `LEFT JOIN` on integer
equality. Keep right-side filters in their original place. A `WHERE`
on the right can remove unmatched rows.

```sql
SELECT e.delta_cents, COUNT(*) AS n
FROM app.entries AS e
GROUP BY e.delta_cents
```

Use integer columns as grouping keys. Give every aggregate a label.
Keep the opening parenthesis next to the function name. `COUNT(1)` and
`COUNT(*)` include every row. `COUNT(price)` skips NULL prices. The
compiler can still reject an aggregate over a join when it cannot prove
the required grain. Do not substitute a row count for a count of matches.

For a single total such as `SELECT SUM(price) AS total FROM app.entries`,
supply a contract with the amount and a non-null integer key. The amount
must have precision at most 43. MySQL widens it by 22 digits and keeps the
scale, so `Decimal(12, 2)` yields a nullable `Decimal(34, 2)`. Empty input
and all-NULL input both return NULL. Omit filters, grouping, other outputs
and joins.

Append `--assume-unique entries.seq` to the `mysql` command only after
checking uniqueness independently. Use the **logical** project source
and field names. This adds `imported_key = unique(seq)` to the shape.
Inspect `source.assumed_unique` in `review.json` for the physical database,
table and column. The importer records `verification` as `not_checked`.
It neither reads rows nor infers uniqueness from nullability, key
dependencies or a familiar column name. Missing or inapplicable key
assumptions fail with `sql_unique`. See [approval](ACTIONS.md) for the
two-step workflow.

### PostgreSQL reports

For **plain PostgreSQL**, supply one to nine sources. Unquoted SQL
names fold to lowercase. Double quotes preserve case.

Keep the distinction between a label and a predicate. PostgreSQL reads
`SELECT qty ISNULL` as a boolean expression and `SELECT qty AS isnull`
as the original quantity with a label. The importer refuses the first
form. For a row filter, write `WHERE qty IS NULL`. Keep separators
between numbers and keywords, as in `qty = 2 AND order_id = 1`.

- Use `JOIN`, `INNER JOIN` or `LEFT [OUTER] JOIN`. Qualify columns in a
  joined block and use distinct aliases for self-joins. Each `ON` term
  must equate an integer column of the new input with one from an earlier
  input. Combine terms with `AND`.
- Keep `WHERE` tests in their original block. The wider filter syntax
  does not extend the equality rules for `ON`.
- An integer comparison may use `CAST(3 AS pg_catalog.int8)` or
  `CAST(3 AS BIGINT)` in place of a supported integer literal.
- Group by direct columns or their one-based SELECT positions. `GROUP BY 1`
  fails when the first expression is an aggregate. Zero, fractions and
  positions outside the output fail in both grouping and ordering.
- `COUNT(1)` and `COUNT(*)` count rows. `COUNT(column)` skips NULL.
  Integer `MIN` and `MAX` and `SUM` on `pg_int2` or `pg_int4` are supported.
  A non-null field from the first input or an inner join contributes
  one per row, including repeated matches. This permits `count()` on
  those fields. The compiler can still reject counting a right-hand
  column after a left join.
- A labeled `CASE WHEN MAX(qty) IS NULL THEN NULL ELSE COALESCE(SUM(qty), 0) END`
  can become `sum(qty)` on a signed two- or four-byte integer. Both references
  must resolve to the same column. The result stays NULL on an empty input
  or an all-NULL group.
- PostgreSQL returns numeric for `SUM(bigint)`. The tool refuses this bare
  form. It can translate `CAST(SUM(CAST(qty AS BIGINT)) AS BIGINT) AS total`
  over a signed integer column. Both casts matter. The result is a nullable
  signed 64-bit integer and an out-of-range sum can fail. Use `BIGINT` or
  `pg_catalog.int8` in the casts and name the output.
- Order the outer result by output labels, qualified projected columns
  or SELECT positions. Use native NULL placement, last for ascending
  and first for descending. An aggregate can use either placement.
  For `ORDER BY total DESC NULLS LAST`, a nullable total sorts by
  `total is None` ascending first, then by `total` descending. This
  adds an inner relation named `imported_rows` and local flags such
  as `imported_missing_1`, without adding result columns. Conflicting
  names fail. A `COUNT` result cannot be NULL and needs no such flag.
- Up to eight nonrecursive CTEs can refer to earlier blocks. Use every
  block. A list such as `WITH r(item, amount) AS (SELECT order_id, qty
  FROM app.lines)` replaces the inner labels in order. Supply one distinct
  name per column or omit the list. Check `cte_columns` in the review
  outline against `original.sql`. Omit nested `WITH`, materialization
  directives and ordering inside a CTE.

### PostgreSQL parameters

For plain PostgreSQL without a CTE, confirm the original binding types
with the caller before importing an integer comparison with a parameter.
For example, a report with `WHERE qty >= $1 AND order_id = $2` and two
known PostgreSQL bigint arguments can use the following command.

```sh
cat > "$work/legacy/typed.sql" <<'SQL'
SELECT order_id, qty FROM app.lines WHERE qty >= $1 AND order_id = $2
SQL
pietto_import postgres "$work/legacy/typed.sql" warehouse \
    examples/projects/postgres/contract.json report "$work/reviews/typed" \
    --parameter-types int8,int8
```

List one `int8` per position, starting at `$1`, up to 256. The example declares
`arg1` and `arg2` as `Int | None`. The importer verifies each generated
server position and physical type. Repeated references to a position
share the same value. Unknown or unused types, gaps and positions that
would be renumbered fail. Check `source.parameter_types` in `review.json`.
No value is supplied or saved. Leave off the option for unparameterized SQL.

Each candidate must also pass normal Pietto project checks and SQL
emission for its target. A failed check or emission leaves no candidate.

Use UTF-8 files and ordinary paths without parent traversal, symlinks or
hard-linked inputs. Keep each SQL file within 64 KiB and 256 non-whitespace
tokens. The parser limits nesting and accepts at most eight JOIN tokens
across the whole query. The manifest limit is
16 MiB and the contract limit is 1 MiB. Large scans have additional
directory, file count and byte limits.

## Compare two contracts

Use `compare-contracts BEFORE AFTER [KEYS]` before converting a report.
It reads two `pietto.emission-contract.v1` snapshots and prints one JSON
report. It needs neither a database nor a destination directory. With
the shell function from [Try one report](#try-one-report), run this
control first.

```sh
base=examples/projects/postgres/contract.json
pietto_import compare-contracts "$base" "$base"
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
  Exit 2 indicates a refusal. The report never reads a live schema,
  establishes full contract validity, proves equivalence or updates files.
  Recheck each candidate with the compiler and the intended target.

## Review changes before switching

The `outline` in each new report describes the source query as normalized
by the parser. Read `original.sql` for exact spelling and comments.
`blocks` lists CTE definitions in declaration order, followed by the
outer query with `cte: null`. Each block lists every input in order,
including repeated aliases, the join kind and `on` condition, then
`where`, `group_by`, `select` and `order_by`. A CTE input's `cte`
identifies its definition. For PostgreSQL and DuckDB, sort keys record direction,
NULL placement and whether each was explicit. Row count remains unknown.
Use the outline to compare intent with the generated SQL. It provides
no proof of equivalence or business meaning.

Choose a private, existing output parent outside the legacy repository.
Reserve names beginning with `.pietto-` for staging.
Keep it idle during generation. The tool refuses an existing destination.
The candidate contains `pietto.toml`, `main.pietto`, `contract.json`,
`original.sql`, `generated.sql` and `review.json`. For dbt, `original.sql`
holds the compiled query and `model.sql` preserves the original template.
Comments remain in the saved input. SQL, model text, identifiers, paths,
contracts and reports may contain sensitive information. Restrict access
and review them before sharing.

```sh
pietto_import changes "$work/reviews/first"
```

To review this exact candidate with [MCP](MCP.md), start the adapter
from the checkout root with the same directory and query name.

```sh
cargo run --quiet --locked --manifest-path tools/pietto-review/Cargo.toml \
    --bin pietto-mcp -- --project "$work/reviews/first" --module main.pietto \
    --query order_counts --dialect postgres --contract contract.json
```

The adapter checks the current Pietto project. It does not compare
`original.sql` or `review.json`. Verify the selected project and query
before using the default summary, which deliberately omits their names.

`changed_or_unreadable` compares those local files with hashes in the local
report. It does not authenticate the report, revisit upstream files or
detect extra files. Keep a trusted copy. For a new snapshot, generate into
a fresh directory and compare it with your reviewed project so manual edits
survive.

`check: passed` and `emission: VERIFIED` mean the generated project passed
the compiler checks under the supplied contract. Execution, readback,
policy and equivalence remain unknown. Compare column names, order, types,
NULLs, duplicates and row counts using the same authorized role, session
settings and data snapshot in a separate controlled environment. Verify
consumers, refresh behavior and rollback before changing ownership.
