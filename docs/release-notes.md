# Pietto release notes

The notes of each release from the freeze release `0.2.3` start below,
the newest first. The notes of `0.1.2` to `0.2.2`, published before the
Phase82 freeze, are in the [archive](release-notes-archive.md), unchanged,
with every heading and anchor. [Upgrading](upgrading.md) lists the changes
since `0.2.2` in one place, each with the release that made it.

[0.2.8](#reliable-mysql-answers-and-wider-sql-coverage--028) ·
[0.2.7](#reviewing-changes-and-migrating-reports--027) ·
[0.2.6](#the-external-review-public-alpha-release-notes--026) ·
[0.2.5](#the-package-compilation-public-alpha-release-notes--025) ·
[0.2.4](#the-native-switch-public-alpha-release-notes--024) ·
[0.2.3](#the-02x-freeze-public-alpha-release-notes--023)

## Reliable MySQL answers and wider SQL coverage — 0.2.8

**In short.** Compile every MySQL query again: many answers that MySQL gave
wrong without an error are right now. Start with the
[upgrade checklist](upgrading.md#moving-from-027-to-028).

- **Right rows on MySQL.** JOINs, groups, `None`, windows, sets, `Float` zeros,
  text, dates and results from `save_recoverable` no longer lose, repeat or
  invent rows in the cases that the notes list. An `Int` or `Float` division by
  zero, and a `Float` total or a date out of range, is an error, unless a `where`
  leaves the row out.
- **One `Decimal` type.** `price * (1 - discount) * (1 + tax)` has the same
  type and digits on PostgreSQL, MySQL and DuckDB.
- **More programs compile.** Projects take top-level constants, parameters
  wherever a literal stands, and more conditions beside JOINs. SQLite takes
  `Float` arithmetic in projects, and JOINs and sums in single files.
- **Existing databases.** Contracts name `varchar`, `char(n)` and MySQL `TEXT`
  columns, and `pietto contract` drafts and checks a contract from a schema
  dump, dbt, Arrow or Parquet.
- **See and check.** `pietto explain --lineage` shows the source columns of
  each output, and `check` blocks declare rules that the data must meet.
- **Faster DuckDB, steadier PostgreSQL.** On DuckDB asof JOINs over 1,000,000
  rows run in under a second within 1 GiB, and stages that are read once are no
  longer stored whole. A very large PostgreSQL statement no longer spends
  minutes in JIT before it starts.
- **What it asks of you.** Update to PostgreSQL 18.7 and MySQL 8.4.13.1 and
  change the release in your contracts. Export bundles again, and run saved
  jobs again. Some programs are refused where no right MySQL SQL is known, a
  `Decimal` result past 38 digits is an error on PostgreSQL too, and some MySQL
  queries take twice as long, a few much longer.

### Check full-range DuckDB integers without a second scan

After checking the Arrow type, array validity and nullability, the DuckDB
reader can establish the full signed 64-bit range from the type itself.
Each source that declares a narrower range still checks its values, even
when several sources use the same input column. Input copying and key
verification are unchanged.

### Reduce temporary allocations during project checks

Project checking and editor diagnostics now build field sequences only
for module inspection records that need a distinct subtree comparison.
The checks still distinguish paths through different intermediate fields
and reject repeated paths. Canonical inspection bytes and the order of
diagnostics are unchanged.

### Use the full signed Int range in project filters

PostgreSQL and MySQL projects can now emit and execute predicates such
as `where id >= -9223372036854775808`. SQL casts the signed value
directly even under `bind-safe`. It takes no slot. Use a named `Int`
parameter to vary the threshold. Ordinary `Int` slots can still bind
the minimum in both source and compiled queries.
The offline importer can recompile
PostgreSQL reports using this lower bound. Positive 2⁶³ and values below
the minimum remain out of range.

MySQL `save_recoverable` and `recover` still refuse newly supported
forms with `PIE-R1004` `recovery_form_not_admitted` before workspace or
database access, unless an earlier check already refused the query.

### Check intermediate Int overflow in single files

Single-file `check` and `emit-sql` now reject `-(-9223372036854775808)` with
PIE-S2364. An extra outer minus cannot undo that intermediate overflow.
Previously, some databases could return a wider decimal value or hide the
overflow. The check also follows constants, `--set` overrides, scalar `let`
bindings and inlined `def` calls. The minimum itself and
`+(-9223372036854775808)` remain valid.

### Check ADBC handle types at compile time

Rust now derives which PostgreSQL ADBC handles can move between threads
from their fields and the pinned driver bindings. This removes five manual
`unsafe` implementations. Connection ownership, cancellation and the driver
interface are unchanged. The crate graph check also flags module-wide
exceptions to the unsafe code lint in the three FFI crates.

### Type-check calls to the native extension

The Python wheel declares the native extension's call signatures, result
types and platform-specific exports. Type checkers can now flag misspelled
names and incorrect arguments at the boundary between Python and Rust.
Public Python calls and their results are unchanged.

### Check explicit panic paths in the review tools

Clippy now rejects explicit `panic!`, `unwrap` and `expect` in production
code for the review library and its three commands. The SQL importer
appends candidate text directly and writes each input name while binding
it. Generated Pietto text and the review digest format are unchanged.

### Check the local validation record before publication

The release operator supplies `--gate2-run` alongside `--gate2-wheel`.
The offline preflight checks the commit, tree, installed wheel, test
counts and final result. A successful check writes a local `gate2.json`
for review. The published wheels and checksums are unchanged.

### Keep parser failures local to the affected input

The syntax tree builder now reports a missing required child at the owning
rule and stops before returning a partial tree. The change builder also
rejects an incomplete declaration before returning any statements. Source migration requires manual review when it cannot establish
the bounds of an edit. The parser uses the matched token directly when
reporting retired spellings. Clippy checks these production modules for
new explicit panics and unchecked unwraps.

### Read names directly from typed nodes

The semantic checker now reads names and join filters directly from their
syntax tree variants when checking `any(...)` and generators. This removes
repeated type checks and unchecked conversions without changing the order
or visibility of names.

### Decode IPC headers with checked reads

The result reader checks each fixed-width field as it reads the IPC header,
including when it verifies an open stream. Truncated frames retain the
existing `ipc_frame_mismatch` refusal on open. The frame format is unchanged.

### Verify the PostgreSQL server in the examples

The row, bundle and consumer examples now accept a trusted CA file after
`require`. The guide explains when Pietto checks the host name and certificate
chain. The connection defaults are unchanged.

### Check module type resolution before using declarations

The project checker now reports an internal resolution error if a type alias
loses its symbol or declaration during analysis. It also checks the module
records used to resolve source shapes. Source diagnostics for unknown types,
ambiguous declarations and alias cycles keep their order and locations.

### Reject incomplete SQL nodes before returning an artifact

The PostgreSQL and MySQL renderer now reports missing operands, incomplete
reads and inconsistent column counts through its existing error path.
The SQL byte limit still has its own refusal. For MySQL `first` and `last`,
the renderer and byte verifier each derive their own ranking layout once per
stage. Guarded `NOT IN` resolves its input column once while retaining all
three reads and their separate source ranges.

### Compare a module with its project

The capability guide shows the exit codes and SQL outcomes for the
four example projects, including the effect of `--literal-policy bind-safe`.
It also shows how a MySQL self-join can pass checking while its predicate
blocks SQL generation. The support matrix records the literal-policy
refusal for both SQLite and DuckDB.

### Keep typed literals and check expression operands

The Rust parser preserves the typed values of integer and floating-point
literals through AST construction. The rule stack now reports unbalanced
exits through the parser's error path. MySQL expression rendering checks
operand shapes before use. Join analysis builds the final result directly
after resolving its inputs. These changes preserve SQL and diagnostics for
supported queries.

### Review dependency inventories offline

The source checkout can generate and recheck CycloneDX 1.6 inventories for
both Rust workspaces, the Python lock and each native wheel target. The
target graphs are projections. Supplied wheel hashes are recorded separately
and do not verify native features.
Use `scripts/supply_chain.py --compare BEFORE AFTER` to review dependency,
version and digest changes separately for each lock and target. See
`docs/supply-chain.md` for the scope of each graph. The release file set
stays unchanged.

### Rehearse the release handoff offline

An optional verifier checks an SSH-signed annotated tag against the commit,
the digest of the validation record and four wheel hashes, then checks the
packaged files against the commit. The [review guide](../tools/publishing/README.md)
includes an inactive Trusted Publishing workflow. The existing distribution
channels and release procedure remain unchanged.

### Measure the bundled DuckDB engine

The developer experiment in `tools/distribution/` measures wheel
size, offline installation, SQL generation and query replay with and without
the bundled engine. The experimental Linux wheel saves about 23 MB but
cannot execute DuckDB queries even with the extra installed. The four
public wheels still bundle DuckDB on the same platforms.

### Read the documentation offline

The source checkout includes a separate static documentation builder.
Open the generated index in a browser to browse the guides, follow local
links and search by heading, keyword or diagnostic code. Historical records
can be included in search. The builder adds no dependency to the Pietto wheel.

The development guide keeps the current CI and job storage checks together.
The [validation history](development-history.md) preserves the older
experiments and their original evidence.
The [status page](status.md) summarizes the current release and recent
work. Earlier milestones and release records are in the separate
[publication history](status-history.md).

### Check the installed compiler against its guides before committing

Run `make precommit` to replay CLI fixes and binding checks and to exercise
the documentation against a fresh development wheel. The guide checks
include project files copied from the DuckDB walkthrough. The installed
wheel also runs scalar SQL, grouping and result replay tests. Release notes and
local link checks now share the rules for fenced code blocks.

The query feedback template asks for expected rows, the target, and the
stage at which the result diverged. Use invented data in public reports.

### Validate both arguments to `string_agg` after a JOIN

Project checks now retain the delimiter and each internal ordering key when
a scalar expression wraps `string_agg`. Queries such as
`lower(string_agg(orders.status, c.name, order by orders.id))` no longer
interrupt analysis. A non-Text value or delimiter, including a bare `None`,
gets PIE-S2104. Unknown fields in the delimiter and keys keep their own
locations. The value alone still determines which JOIN inputs contribute
to the aggregate's fan-out check.

### Preserve the delimiter and ordering of joined string aggregates

PostgreSQL, SQLite and multi-stage DuckDB projects can now emit `string_agg`
over supported JOINs. The SQL plan keeps the value, delimiter and each
ordering expression separate, including repeated keys and their directions.
SQLite and DuckDB still require a literal separator. MySQL and single-stage
DuckDB JOINs retain `PIE-B1003` and now report the target's aggregate
restriction when the plan has all its expression types.

### Check attribution before deriving module facts

The project builder now propagates errors from the module graph, diagnostic
and resolution checks. It rejects incomplete or substituted evidence without
unwinding from those checks. Successful projects retain the same reference
order, owners and source locations.

### Reject inconsistent project evidence without unwinding

Project SQL generation now uses the same resource-limit reader for all
four targets. A positive limit above the built-in maximum keeps that
maximum, including values larger than a signed 64-bit integer. Such a
limit could previously interrupt PostgreSQL or MySQL compilation.
Invalid stored evidence fails validation. Module attribution also returns
errors for inconsistent origins and dependencies.

### Review the same query on any of the four targets

The project `capabilities` command now accepts DuckDB and SQLite as well
as PostgreSQL and MySQL. It reports checking and SQL generation separately.
Execution and readback stay unknown without evidence.

The separate Linux MCP tool supports protocol versions 2025-11-25 and
2026-07-28. It adds a capability report and structured diagnostic details
for the fixed selection. Source text, paths, SQL and literal values stay
hidden by default.

### Review more SQL and dbt reports offline

The separate Linux importer preserves fixed-point columns for PostgreSQL,
MySQL and DuckDB. It can follow a chain of local PostgreSQL CTEs in one
compiled dbt model and convert selected MySQL integer joins and grouped
counts. A single whole-table MySQL decimal sum requires an explicit
`--assume-unique` key. Review the logical and physical column in the
proposal. The tool records the assumption without checking the data.

### Install the Python analysis libraries together

`pietto[analytics]` selects PyArrow, pandas, Polars, NumPy, SciPy and
Matplotlib at the same versions as `arrow` and the five `interop-*` extras.
The individual extras and the base installation are unchanged. Add
`execute-postgres-adbc` separately for the PostgreSQL ADBC driver.

### Check row keys and joined aggregates before using their evidence

Project analysis and compiled-plan replay now return validation errors for
inconsistent row keys, JOIN bindings and aggregate dependencies. Cyclic
expressions and missing operand records stop the affected check. Repeated
reads keep their order and individual paths, and projections without
aggregates keep JOIN paths deferred.

### Review a payment report on four targets

The payment example keeps the same query and shape across PostgreSQL,
MySQL, DuckDB and SQLite. Switch the binding and contract together.
The example shows why counting rows and counting known amounts can give
different answers. The MCP exercise follows edits to the report and
shows which mistakes still require a business decision.

### Review more PostgreSQL and DuckDB reports

The offline importer recognizes additional integer aggregates in PostgreSQL
and a bounded set of DuckDB joins, grouped counts and ordinal clauses.
For a PostgreSQL report that compares a column with a positional parameter,
supply the original binding types with `--parameter-types`. Only proven
`int8` bindings qualify. Review the recompiled SQL and parameter order before
using a candidate.

### Sort by a checked integer calculation

Simple one-source project queries can sort by one checked integer
operation on a selected field or by the name of that selected calculation.
DuckDB also accepts these calculations in a single integer comparison.
SQLite still needs a signed 64-bit range proof for each operation.
PostgreSQL and MySQL bundles retain the calculation and direction.
A literal used only for ordering adds no bind slot. Recoverable saves
and recovery reject these computed order coordinates before workspace access.

### Check exported models and group calendar data

For PostgreSQL projects, `export-dbt --model-checks` records dependencies
between selected models and asks dbt to test required columns and eligible
single integer group keys. It preserves the verified SQL. Use
`export-cube --time-dimensions` to map dates and timestamps to Cube time
dimensions. Both switches are optional. Existing invocations keep their
output and the user still operates the destination tools.

### Check Python types and query replay before committing

`make precommit` now runs the full validation commands for Python package
and test typing. It also exercises compiled query replay on the development
wheel, including integer sort keys and the recovery boundary. It checks
the conformance register, the CI sample and synthetic target receipts before
the full corpus run.

### Import DuckDB sums with an explicit result width

DuckDB returns `HUGEINT` for `SUM` of a `BIGINT` column, so the offline
importer still refuses that bare form on an Arrow int64 column. It now
accepts two forms whose result Pietto reproduces exactly.

| Original | Contract storage | Pietto result |
| --- | --- | --- |
| `CAST(SUM(amount) AS BIGINT) AS total` | `arrow_int64` | nullable `Int`. A total beyond signed 64 bits fails the statement. |
| `SUM(amount) AS total` | `arrow_decimal128` | nullable `Decimal(38, s)` for one source without joins. |

Over a decimal column the importer also accepts the labeled guard
`CASE WHEN MAX(amount) IS NULL THEN NULL ELSE COALESCE(SUM(amount), 0) END`
as the same sum. A sum is not accepted as an `ORDER BY` position.
`TRY_CAST`, `::BIGINT`, other target types and `SUM(DISTINCT ...)` stay
refused. The [import guide](../tools/pietto-review/IMPORT.md#duckdb-sums)
shows how to keep a total beyond signed 64 bits with a `Decimal(19, 0)`
field.

### State when a DuckDB failure can arrive

The [DuckDB route](spec/duckdb-arrow-route-v1.md#execute-api) now states
that a statement can fail before any batch arrives, even when the failing
row comes late in the input. The number of batches delivered first is not
part of the contract. Behavior is unchanged.

### Refuse a computed order key beside an `any(...)` output

A PostgreSQL or MySQL project query that selected `any(...)` and ordered
by a computed key ended `emit-sql`, `compile_sql` and `compile_query` with
an internal error. The query passed `check`.

```pietto
query report:
    from payments
    select id, amount, flagged = any(r.id == payments.id for r in refunds)
    order by -amount, id
```

These entries now return `PIE-B1003` with the detail
`order_expression_not_admitted`, as for other computed keys
that have no matching output. A key bound with `let`, such as
`let newest = -amount` followed by `order by newest, id`, emits as before.
Ordering by a plain field is unchanged.

### Keep the let expansion limit for very large expansions

In a single file, a relation whose `let` bindings each read the previous
binding twice doubles its inlined size at every step. Past 2**63 expression
nodes, after 62 such bindings, the count wrapped below the limit. `check`
then accepted the file or did not finish, and `emit-sql` ran out of memory.
A `def` argument that read such a binding could report `PIE-S2395` in place
of the limit.

Such a relation now reports `PIE-S2328`, as every other expansion over
100000 expression nodes does. Projects were not affected.

### Read long configuration keys within bounded memory, stack and time

Some inputs in `pietto.toml` or in a package's `pietto-package.toml` ended
the process, or kept it busy, instead of returning an error.

- One dotted key of many parts made the configuration parser copy every
  prefix of the key. A key of 16,000 parts, 32 KB of text, exhausted 3 GiB,
  also when `pietto fetch` read the manifest of a correctly pinned stream.
- Dotted keys under a table header of many parts made it copy the header
  for each key. A header of 8,000 parts with 8,000 dotted keys below it,
  110 KB of text, exhausted 3 GiB.
- A table header of 800,000 parts, 1.6 MB of text, overflowed the stack.
- Each line below a table header of many parts walked the header again. A
  manifest of 1 MB kept `pietto fetch` busy for more than 20 minutes.

The parser now keeps one record for each dotted key, of the key's own
parts, releases its nesting records without recursion and reads the lines
below a header in time proportional to their text: that manifest takes
about two seconds. Accepted configurations and the errors of refused ones
are unchanged.

### Limit the SQL that one file emits

Single-file `emit-sql` now stops when the SQL of all artifacts together
passes 64 MiB, the limit that a project batch already has. Relations that
each read the one before write SQL quadratic in their number: an 84 KB file
of 2,000 chained queries wrote 103 MB in 68 seconds.

| Entry | Before | Now |
| --- | --- | --- |
| `pietto emit-sql FILE --dialect D`, text or JSON, with or without `--output` | every artifact, whatever its size | `PIE-B1000` at the relation that passes the limit, no artifact, no file written, exit 1 |

The writing stops at the value that passes the limit, so many files that repeat
a value with long SQL are refused before that SQL fills the memory. That holds
for the keys of a GROUP BY, for the UNION ALL of a MySQL FULL JOIN, which writes
the JOINs before it once more, and for the copies of a relation with an `asof`
JOIN that a MySQL statement reads more than once. All reads of a `Text` constant share one text until the
SQL is written; each read kept a copy before.

A file under the limit emits the same SQL as before. Split a larger file,
or compile it as a project and select its queries.

### Refuse hidden characters in change text

The SQL that `emit-change` writes is read by a reviewer before anyone runs
it. Text in a [change block](language.md#change-blocks) could hold a
character that is not shown, or one that reorders the text around it, such
as U+202E. The reviewer then saw other text than the statement holds.

`check` and `emit-change` now refuse such text with `PIE-P1000` and name
the first character found.

```text
Use change text without invisible or direction-changing characters (found U+202E).
```

The refused characters are the code points that Unicode 16.0 lists as
ignorable by default, the line and paragraph separators and the
interlinear annotation marks. The first group holds the soft hyphen, the
bidirectional marks, embeddings, overrides and isolates, the zero-width
characters, the fillers, the variation selectors and the tag characters.
Change text therefore cannot hold an emoji that needs U+FE0F, U+200D or
tag characters, or text that needs U+200C or U+200D, such as Persian.
Characters that only look like a space, such as the no-break space
(U+00A0) and the Braille blank (U+2800), are still accepted. The
[language page](language.md#change-blocks) lists the code points.
Text literals in queries are unchanged.

### Order and find the modules of a large project in less time

Project commands place modules dependencies first. For each module they
placed, they looked through all modules again, which is cubic in the
number of modules, and they searched all modules and all imports again for
each import and export. `check --project` on 2,000 modules of one shape
each took 13 seconds and 3,000 took more than 40. `explain`, `emit-sql`,
`emit-change`, `capabilities`, `export-dbt` and `export-cube` paid the
same.

The order is unchanged and is now found with a heap, and modules,
declarations and imports are found by name. The same projects take about a
second, and 1,000 modules that import shapes, sources, tables and functions
from each other take 3 seconds in place of more than 10. Diagnostics keep
their order.

### Emit a large single file in time proportional to its SQL

A single file writes each table and query as its own statement with the
relations it reads, so a chain of relations gives SQL quadratic in its
length. The time grew with the cube: two checks of a statement built their
list of names again for every relation in it. A file of many queries that
each hold an `any(...)` paid the cube as well, because the reads of the
whole file were numbered again for each one.

A chain of 1,000 tables took 9 seconds for PostgreSQL and now takes less
than 2. A file of 600 queries with one `any(...)` each took more than 20
seconds and now takes about one.

The SQL, the diagnostics and the relation that passes the 64 MiB limit are
the same.

### Emit a text range that PostgreSQL accepts

In a PostgreSQL project, an inclusive range whose lower bound is a `Text`
literal or a `Text` parameter, such as `"a" <= name <= "m"`, passed `check`
and emitted `VERIFIED` SQL that the server refused as a syntax error
(SQLSTATE 42601, `syntax error at or near "COLLATE"`). PostgreSQL takes the
collation of a lower bound only in parentheses.

| Entry | Before | Now |
| --- | --- | --- |
| A `Text` range with a literal or parameter lower bound in PostgreSQL project SQL, both literal policies | `x BETWEEN CAST(... AS pg_catalog.text) COLLATE "C" AND ...` | `x BETWEEN (CAST(... AS pg_catalog.text) COLLATE "C") AND ...` |

Every other statement keeps its SQL: ranges of other types, a `Text` range
from a field or a call, a half-open chain such as `"a" <= name < "m"`,
single files and the other targets. A bundle or saved job of such a query
from an earlier build does not load under this one, as for any new build;
compile the query again.

### Read the other relations of a file correctly on MySQL

In a single file, a table or query that reads another relation of the file
defines it as a common table expression. MySQL 8.4 merges such a CTE into its
reader when it has no grouping, DISTINCT, LIMIT, windows or output with an
`any` that reads, or stands beside, a column of its row that is not a constant,
as no column of the derived table of a FULL JOIN is, and then misreads some of
its columns; it keeps the other CTEs and may misread one that a statement reads
more than once. `emit-sql --dialect
mysql` wrote SQL for these statements that MySQL refused or answered with other
rows than PostgreSQL:

| Shape | MySQL before |
| --- | --- |
| `having` on a computed column of the other relation that the query selects under another label, only inside an output or beside an aggregate, and `having` on one of two keys of one column name, also of tables | error 1054, `Unknown column ... in 'having clause'`, or the wrong groups without an error |
| An output with the name of a GROUP BY, ORDER BY or window key, a name that differs from it only in case, or a key of a table that the other relation reads under the same alias | the wrong groups, order or rows, or errors 1052 and 1055 |
| A constant, such as `seen = True` or `-1`, of a relation that an outer JOIN may leave without a row, compared by equality with a column, also by an `in` with one option, or read by an `any` | wrong rows without an error |
| A column of such a relation that has a value where its fields are `None`, such as `coalesce(v, 0)`, in a condition that MySQL would push into a grouped or windowed relation, a QUALIFY or a FULL JOIN | wrong rows without an error |
| Either kind in a computed GROUP BY or ORDER BY key or one of two keys that MySQL takes for one, by a `min` or `max` window, or, for a `Date` or `Timestamp`, in a comparison or another expression, but for `is None` and an aggregate or window function other than `min` and `max`; and either kind of a relation whose outputs with an `any` read no column of its row but constants, which MySQL merges too | wrong rows or a wrong order without an error |
| A computed `Float` constant of the other relation, such as `-1.5`, as the first value of a `nullif` that a test for `None` reads | wrong rows without an error |
| Groups, top rows or a range of a relation with grouping, a limit or windows that the statement reads more than once and compares by equality, also beside the key of a table that MySQL joins by its unique key, and `count_distinct` beside a window | the wrong groups or rows, error 1112, or a count of 0 |

```pietto
table loud:
    from users
    select id, name = upper(email)

query shouting:
    from loud
    group by name
    select who = name, n = count()
    having who == "A@B.C"
```

The SQL now reads such a `having` key as `MIN(key)`, for a `Text` key
`MIN(ANY_VALUE(key))`, which is the key, as every row of a group has the same
one: here ``HAVING MIN(ANY_VALUE(`name`)) = 'A@B.C'``. A key that an output
would hide is written with its relation's name, and a table of the query that
the other relation also reads becomes `__pietto_input`. A relation whose column
MySQL would compute for a row that an outer JOIN left out ends with `LIMIT
18446744073709551615`, which keeps every row and stops the merge, wherever a
reader reads that column in another way than the few that MySQL was seen to
read right, and so does the derived table of a QUALIFY or FULL JOIN into which
MySQL would push a condition on such a column. A grouping, order or range key
of a relation that MySQL hashes, and a GROUP BY beside `count_distinct` and a
window, get `COALESCE(key, key)`, which is the key but no index column. The
page lists each form and where it applies:
[Relations of a file on MySQL](language.md#relations-of-a-file-on-mysql).

Some statements that MySQL already read right take these forms too, such as a
key written with its relation's name that MySQL would have found anyway, a
LIMIT for a row that no data leaves out, a computed key over such a column
beside no other key of its expression, a constant compared with a column by
`!=`, and two keys of one expression over two rows of one relation. A relation
keeps its SQL where a condition of it, or of a reader that MySQL merges it into,
removes the rows that the outer JOIN leaves out, but not for a read in the
relation itself or a test that MySQL would push into a grouped relation, and
where its column is `None` for such a row anyway, such as `lower(email)` or
`Text(age)`. MySQL computes a relation that ends with that LIMIT in full before
the query reads it, without the indexes of its tables, and can no longer skip
that work for a condition that it would prove false through the merge: filter a
large relation itself where the query needs few of its rows. Projects and the
other dialects are unchanged.

### Return the right rows of INTERSECT and EXCEPT on MySQL

In a MySQL project, `VERIFIED` SQL gave wrong rows for `intersect` and
`except` relations. Read more than once, or once by a JOIN, `in`, `not in`,
`exists` or `any`, they showed removed rows or failed with error 1030. A
column non-null in one operand only compared `None` as `0` or `""`. An `all`
set over 256 KiB lost copies of rows: 4,088 rows in place of 8,000.

Such a CTE now copies the set, ending with `LIMIT 18446744073709551615`,
operands read such a column as `IF(TRUE, x, NULL)`, and an `all` set numbers
equal rows with `ROW_NUMBER()` and compares them with `DISTINCT`, sorting each
operand. `save_recoverable` gets the first two repairs. A `where` on such a
relation now runs after the whole set (0.5 s in place of under 1 ms on 300,000
rows), and a chain of more than about 30 is refused with PIE-B1007. The copy does
not protect a second read in one statement, which is refused unless the rows hold a
`Float` ([what to write](language.md#mysql-relations-that-a-statement-reads-twice)).
Other targets keep their SQL.

### Keep the rows of an outer JOIN with an existence test on MySQL

On MySQL, `any(...)` in the `on` of a LEFT or RIGHT JOIN could give wrong rows
without an error, in single files and projects:

```pietto
query large_orders:
    from customers
    let o = orders
    left join o on o.customer_id == customers.id and any(p.order_id == o.id and p.amount > 100 for p in payments)
    select customer = customers.id, order_id = o.id
```

MySQL 8.4 makes a semijoin of the test, which loses `p.amount > 100` or repeats
a row for each match where an outer JOIN NULL-extends the rows. The same
happened to `any(...)`, `exists name` and `value in name` in a `where` or an
`on` before a RIGHT or FULL JOIN, and in a relation that an outer JOIN reads
and MySQL merges into it.
A `not any(...)` there lost rows when its test compared one column with a
column of each side of the JOIN, as `p.order_id == o.id and p.order_id ==
customers.id` does: MySQL applied their equality to the JOIN.

MySQL SQL now writes `<> 0` after these tests, and MySQL evaluates them once for
each row whose values they read: index the columns that a large subquery
compares. Tests under `or`, other places and the other targets keep their SQL,
and so do the tests of such a relation that ends with
`LIMIT 18446744073709551615`.

### Find `min` and `max` of a MySQL window ordered by the same value

On MySQL 8.4, `min(x)` or `max(x)` over a `rows` frame of a window whose first
`order by` key is `x` could be NULL although the frame held values. MySQL takes
such an extreme from one edge of the frame, and a NULL stood there, or no row:

```pietto
query lowest:
    from readings
    select:
        id
        least = min(level) window(order by level rows unbounded preceding)
```

The same happened under a second name from another table or query, and for
equal expressions.

MySQL SQL, single-file and project, now writes `MIN(COALESCE(x))` and
`MAX(COALESCE(x))` over every `rows` frame of a window with an `order by`, its
own or inherited. Value and type stay the same. Without MySQL's shortcut, a
large partition ordered by `x` takes as long as one ordered by another key.
Other frames, the default one included, other functions and the other dialects
keep their SQL.

### Refuse the EXCLUDE TIES frames that PostgreSQL misreads

PostgreSQL 18.6 and 18.7 read `first_value`, `last_value` and `nth_value` with
`exclude ties` as if the current row were in the frame. Over a `rows` frame
that leaves it out, such as `rows between 1 following and unbounded following
exclude ties`, a query passed `check`, emitted SQL and returned NULL or the
value of a wrong row, or failed with SQLSTATE XX000.

PostgreSQL SQL is now refused for the frames where that can happen: PIE-B1000
in a single file, and PIE-B1003 in a project with a detail such as
`window_first_value_exclude_ties_not_admitted`. Write
`exclude group` instead, which keeps the same rows over such a frame. The
[language page](language.md#windows) lists the frames.

Other frames and exclusions, aggregates over the same frame, and DuckDB keep
their SQL. `check` still accepts the query.

### Run valid queries that the execution routes refused

`emit-sql` verified these queries and the database runs them, but
`pietto.execution` refused them:

| Query | Refusal |
| --- | --- |
| `bind-safe` with a literal below `not`, such as `where not (id > 3)` | `PIE-R1004` |
| PostgreSQL: `string_agg` in the result | `PIE-R3005` or `PIE-R4004` |
| MySQL: `Text` that MySQL returns as `TEXT` wherever it materializes a step, such as DISTINCT, GROUP BY, a set, a window, a join or a lateral read, as it can above 512 characters or with a parameter or slot | `PIE-R3005` |
| MySQL: `Bytes` stored as `VARBINARY(n)` over 512 bytes, which MySQL returns as `BLOB` as a window value, in a FULL JOIN or in a later `scalar` read | `PIE-R3005` |
| MySQL: `coalesce` of two fields, `max`, `min` or a conditional over `Bool` or `SMALLINT` fields; `nullif` over `Bool`, `SMALLINT` or `INT` wherever MySQL materializes a step, such as DISTINCT, GROUP BY, a derived table with LIMIT or a lateral read | `PIE-R3005` |
| MySQL: a `scalar` read of `BLOB` or `JSON`; a `UUID` window value under DISTINCT or as a later join or `in` key | `PIE-R3005` |

They now return the server's rows, also from a bundle or a saved result. Their
SQL is unchanged, and any other type, flag or length is still refused.

In a project, `emit-sql` no longer raises `PanicException` for a set or a `lag`
default over `Text` without a declared width, such as `string_agg` or a
parameter.

MySQL passes a `Text` value that holds NUL whole, as it always did; the
[page](execution.md#values) said that it was refused.

### Search and replace text alike on MySQL and SQLite

In a single file, MySQL compared `contains("ab", name)`, a literal text
first, under the connection's collation: one that ignores case found `"A"` in
it over a case-sensitive column. The SQL now follows the column, as every other
comparison does, and fails like them for a literal that its character set
cannot hold.

On SQLite `replace(name, "", alias)` kept the text where `alias` is None. It is
now None, as elsewhere. A project refuses an `alias` that holds another such
`replace` (PIE-B1003).

A window beside only composed aggregates or group tests, such as
`sum(amount) / count()` or `any(... for o in group)`, could fail a file's
`emit-sql` with PIE-I1000 and a project with PIE-S2333 or no diagnostic. It now
works as beside `count()`, and beside a quotient of a Decimal aggregate, which
has no SQL, only that query is refused (PIE-B1000). Such an `any` over a local
relation of a file, which gave PIE-S2345, works too. `check` now refuses such a
quotient beside a plain field without `group by` (PIE-S2312), as it does the
aggregate itself.

`check --project` no longer ends in an internal error for a JOIN over a relation
that computes with two aggregates, such as `max(n) - min(n)`.

Some calls write an operand more than once, so nested ones, such as `lpad` or
a MySQL `starts_with`, could fill the memory while a file's SQL was written.
One expression now stops at the 64 MiB that a whole file can have (PIE-B1000).

Every other statement keeps its SQL.

### Report an import cycle in place of a crash

A project with an import cycle could end `check --project` and the other
project commands with a Python traceback
(`ValueError: Imported nominal target must precede its importer`). It
happened when a module of the cycle re-exports a declaration of a module
outside it, and a third module imports that declaration through another
facade.

These commands now report the cycle, `PIE-S2703`, as for every other
import cycle. Projects without a cycle keep their output.

### Refuse SQL that grows past what the server can plan

PostgreSQL and MySQL write the computed columns of a `let`, table or query
into each read of them, so a value that each step of a chain reads twice
doubles at each step. PostgreSQL also copies the value that `a <= v <= b`
tests, and that of `v in (a, b)` where `a` or `b` reads a column, MySQL the
first argument of `nullif`. 20 lets of `1 if 0 <= v <= 10 else 2` ended a
PostgreSQL 18.6 server with 1 GB of memory.

`emit-sql` now counts these copies, a filter once for each operand of a set
operation that it goes into, and a filter on the nullable side `t` of an
outer join below the join. The count leaves only some forms above the join;
on PostgreSQL `t.v is None` under nothing but `and` and `or`,
`coalesce(t.v, x)` with a later argument other than `None`, `a if c else b`
where each condition is one test or comparison of columns of `t` and
unsigned number or text literals, and `or` with `t.v is None`. Past 100,000
expression nodes in one expression or SELECT it refuses the relation:
PIE-B1000 in a single file, PIE-B1007
`merged_expression_limit_exceeded` in a project.

A statement below the limit can still take PostgreSQL minutes and gigabytes to compile
with JIT, which is on by default. The PostgreSQL routes turn it off for such a statement; the
[language page](language.md#statements-too-large-for-the-server) says when to do so
yourself.

Other SQL and the `let` limit of `check` (PIE-S2328) are unchanged.

### Refuse SQL past the limits of a MySQL statement

MySQL 8.4 takes at most 64 SELECTs inside one another (error 1473) and 127
windows in one SELECT (error 4086). Project SQL has a SELECT for every `let`
and `where`, so 64 `let` bindings gave SQL that MySQL refused, as did 64
chained tables in both modes. A single file also emitted 128 windows, which a
project already blocked.

MySQL writes a relation again for each read of it as well, so each table of a
chain that FULL JOINs the one before multiplies the SELECTs of the statement.

`emit-sql` now refuses such a relation. A single file reports PIE-B1000. A
project reports PIE-B1007 with
`select_nesting_limit_exceeded`, or with
`relation_copy_limit_exceeded` past 30,000 SELECTs with
their copies, a JOIN counting as ten.

SQL inside the limits is unchanged, and PostgreSQL has none of them.

### Compute over a computed group key on MySQL

A single file can group by a computed `let` and compute further over it:

```pietto
query steps:
    from orders
    let step = amount / 10
    group by step
    select start = step * 10, n = count()
    having start > 0
    order by start
```

`emit-sql --dialect mysql` wrote SQL for this that MySQL 8.4 refused, with
error 1055 for the output and 1054 for the `having`, because MySQL knows a
computed key only as a whole output. It refused a key with `any(...)` there
too.

The SQL now reads the key with `MIN` in these places. Every row of a group has
the same key, so this is the key, with its type. Other whole outputs, and keys
that read only other keys, keep their SQL, but in a `having` that MySQL would
misread otherwise. Projects and the other dialects are unchanged.

### Order by a constant group key

In a single file, a group key can be a constant, such as `let k = 2` with
`group by k, region`. After `select a = k, n = count(), region`, an
`order by a` wrote `ORDER BY 2`, which PostgreSQL and MySQL read as the second
column: the rows came in the order of `n`, and a `limit` kept the wrong ones,
without an error. The statement failed when the number named no column and, on
PostgreSQL, for a negative number, a text, a `Float` or a `Bool`.

`order by` now writes the constant as `group by` does, `COALESCE(2, 2)`, which
sorts nothing. So does `x in ()`, a bare `FALSE`, in either clause, which
PostgreSQL refused. Where a server read the constant right, the SQL changes too
and gives the same rows. A constant output that is no group key stays
PIE-S2380.

### Emit a `let` whose whole value is one `any(...)`

In a project, `check --project` accepted a row `let` such as
`let paid = any(Pays(p, orders) for p in payments)`, but a table or query
without a JOIN did not emit it. With this relationship call, PostgreSQL and
MySQL answered `Invalid current planning roots.`, and DuckDB and SQLite ended
in an internal error that `except Exception` does not catch. With the test
written out, the answer was `PIE-B1003`, on PostgreSQL and MySQL with the
detail `expression_evidence_missing`.

Both spellings now emit the same SQL on PostgreSQL, MySQL and DuckDB, as in
[Boolean existence](language.md#boolean-existence-with-any). SQLite refuses
them with `PIE-B1003`, as any other `any(...)` of a project. Other statements
keep their SQL. `select distinct` with an `order by` of such a `let` had the
same failure, where only the relationship call was affected, and emits too.

A `let` with `capture` lines that tests a captured field of a shape, such as
`people.home is None`, no longer refuses every table and query of the project
with `Project planning roots are unavailable.`; only its own query is refused,
with that query's blockers.

### Check a computed window key in a module with a relationship

`check --project` ended in an internal error when a module that declares or
imports a `relationship` had a window over a computed key, such as
`row_number() window(order by id + 1)`, in a query with `qualify` and no JOIN.
Every table and query of the project was then refused with
`Project planning roots are unavailable.` The window key keeps its place
beside the relationship now, in `select` and in `qualify`.

### Unnest a collection that another relation hands on

`check --project` ended in an internal error (`Unnest nested fields require one
exact Collect authority`) when a query unnested a collected field that its
relation only selects from another one, such as `rows = parent.nested`. It
checks now, and PostgreSQL emits it where the relation that hands the collection
on has a CROSS, INNER or LEFT JOIN, groups by the field or is a
`select distinct`. A relation that selects it without these is still BLOCKED
with PIE-B1003 `expression_evidence_missing`.

`emit-sql` also emits the Unnest of a relation with two collections behind
another JOIN, which was PIE-B1008 `internal_plan_ast_correspondence`, and
`compile_query` takes an Unnest in a `table`, which `emit-sql` had verified.

### Check a long chain of type aliases in little time and memory

A project command follows each type alias to its base. For a chain such as
`type Cents = Amount` and `type Amount = Int` it recorded, for every alias,
each alias after it, and wrote all of this into a private report that no
command reads. A chain of twice the length took four times as much.

The types of a chain now share these records, and the report is written only
when it is read. `check --project` on one chain:

| Aliases | Before | Now |
| --- | --- | --- |
| 100 | 0.2 s, 57 MiB | 0.1 s, 45 MiB |
| 300 | 0.7 s, 146 MiB | 0.2 s, 48 MiB |
| 1,400 | 14 s, 2.1 GiB | 1 s, 76 MiB |

The other project commands and the editor do the same work less often, and
every answer stays as it was; with many fields of such types, `emit-sql`
gains less than `check`. A single file still refuses a chain of more than 988
aliases, each naming one declared after it, with `PIE-S2006`; a project of
`schema_version = 2` or `4` does not.

### Refuse change statements that reach PostgreSQL's own tables

PostgreSQL searches its own `pg_catalog` before the schemas of the search
path. A [change block](language.md#change-blocks) that created a table
`pg_settings` without a namespace went on to change the system view of that
name: `alter table pg_settings rename column name to title` renamed a column
of the view when a superuser ran it, and `update pg_settings` changed the
settings of any role's session, while the new table stayed as it was.

`emit-change --dialect postgres` now refuses a table name that starts with
`pg_` and has no namespace, with the new error kind `reserved_name` and exit
code 2. It also refuses names that PostgreSQL does not use today, such as
`pg_notes`. Write the namespace, as in `app.pg_notes`, or use another name.
The other databases keep their SQL.

A change block accepted `true` and `false` for `True` and `False`, though the
check for retired spellings names them. `check`, `fmt` and `emit-change` now
refuse them with `PIE-P1000`, as in a query.

The [language page](language.md#change-blocks) lists the column and table
names that a database refuses itself, the size of a MySQL `Text` column and
the columns that a table can have.

### Keep computed columns None where an outer JOIN finds no row on MySQL

In a MySQL project, a computed value could stay set in a row that an outer
JOIN fills with NULL, so conditions on it returned wrong rows. This query
returned no row:

```pietto
table known:
    from customers
    select id, found = 1

query strangers:
    from orders
    let k = known
    left join k on k.id == orders.customer
    where k.found is None
    select id = orders.id
```

The JOIN now writes such a column as ``IF(`m1`.`c0` IS NULL, NULL, `m1`.`c1`)``,
or ends the relation in `LIMIT 18446744073709551615`: a constant, a `coalesce`, an
`is None`, a `same_value`, a conditional with one of them as a result and a value
that reads another relation, and each computed value of a FULL JOIN. Behind a LEFT or
RIGHT JOIN, a value that is None wherever the fields that it reads are, such as
`price - cost`, keeps its SQL, and so MySQL still plans the JOIN as an inner one under
a condition such as `where k.margin > 5`;
[the language page](language.md#mysql-project-values-behind-an-outer-join) lists
both kinds. A LATERAL let with that LIMIT is computed again for each outer row.
`mysql_rows` refuses `MEMORY` temporary tables and computed source view columns.

A value longer than the whole `max_bytes` now fails the attempt with
PIE-R3004 like any read past the limit, with a PIE-R5001 cleanup failure where
the cleanup's own read is then refused. Such values include a long text
in a `NOT NULL` column on `mysql_rows`, a catalog value on `postgres_rows`, a key-scan value, which is
new with `verify_keys`, and a guard statement's argument, such as a long text
parameter. Earlier releases gave the unclassified PIE-R3999 for a catalog value, for a
guard statement's argument, for a session-context value on `mysql_rows`
(measured at budgets of 1 to 32 bytes) and for that text, where it also rolled
the attempt back. The read just before COMMIT, the epoch read of `mysql_rows`
and the context read of `postgres_rows` and `postgres_adbc`, now also fails the
attempt with PIE-R3004 when it crosses `max_bytes`, after the delivered batches
and without COMMIT. The same read before the ROLLBACK of an early `close()`
raises nothing, sends no ROLLBACK, and is `outcome.primary` PIE-R3004
(before: PIE-R3006 for both).

On `mysql_rows` `max_rows` no longer counts the rows of catalog reads, so
`max_rows=1` takes a query with `limit 1`, which was refused with PIE-R3004.
A handle closed after the one batch that held every row now has the `end`
`STOPPED_EARLY`, as on the PostgreSQL routes, where it was `FAILED` without
a `primary`.

Other targets keep their SQL. MySQL statements without such a value behind an
outer JOIN keep theirs apart from the
[optimizer hint](language.md#mysqls-optimizer-switches) that every MySQL
query now has.

### Count every row of a DuckDB RANGE frame that ends before the current row

DuckDB 2.0.1 computes the end of a `range between unbounded preceding and n
preceding` frame from memory that it never wrote. In a DuckDB project such a
window, as in `sum(sold) window(order by month range between unbounded
preceding and 1 preceding)`, could leave rows of its frame out, and its value
depended on the memory allocator: under jemalloc our test query was wrong in
each of 10 runs, under glibc we saw no wrong answer.

DuckDB SQL now writes this window in the opposite order, from `n FOLLOWING`
to `UNBOUNDED FOLLOWING`, with `first_value` and `last_value` exchanged.
`nth_value` keeps its order and starts at `18446744073709551615 PRECEDING`,
which is slower over a large partition.

Other frames, functions and targets keep their SQL, and rows that tie on the
key keep no promised order. Emit the SQL of such a window again.

### Return every row of `order by` and `limit` after a MySQL JOIN that drops rows

On MySQL a query could return too few rows, or none, without an error when
`order by` and `limit` followed such a JOIN:

```pietto
query largest_orders:
    from orders
    let price = prices
    asof inner join price on orders.product_id == price.product_id and orders.ordered_at >= price.valid_from
    select order_id = orders.id, price_cents = price.amount_cents
    order by orders.quantity desc
    limit 10
```

MySQL 8.4 took ten orders before the JOIN dropped those without a price. In a
project the same happened after a `cross join` or `inner join` of a let with
`capture` lines and a `limit`, and of one that selects a value such as
`customer_id in known_ids`, there also after a `left join` with a `where`.

MySQL SQL now tests a column of each such `inner` or `cross` JOIN, with or
without a later `limit`: `NULLIF(x, x) IS NULL`, true for every row. The second
kind of let also ends in `LIMIT 18446744073709551615`, which keeps every row,
under a `left join` too. Other JOINs and the other targets keep their SQL.

### Read `nullif` of a computed constant in MySQL single files

In a single file, `nullif(-1.5, ratio) is None` was true for every row on MySQL,
and `is not None` for none; `same_value(x, nullif(-1.5, ratio))` could keep
wrong rows. MySQL 8.4 computes a constant such as `-1.5`, `1.0 + 0.5` or
`len("ab")` once, and in a condition the `IS NULL` of a `NULLIF` that compares
it with a number of another MySQL type, such as a `DOUBLE` column or a `SUM`,
took it for NULL.

MySQL SQL now writes ``COALESCE(NULLIF((-1.5), `ratio`))`` where the first value
of a `nullif` is a number computed from constants. A `nullif` whose first value
is a literal such as `1.5`, a field of a source or a value of another type keeps
its SQL, as do projects and the other targets, which were right.

MySQL merges an earlier table without groups, a limit or windows into the query
that reads it and finds the constant again. So with `k = -1.5` in such a table,
`nullif(k, ratio)` is written ``COALESCE(NULLIF(`k`, `ratio`))`` too, and with
`k = -1.5` or `k = 1.5` also `nullif(k + 1.0, ratio)`. This holds through
several tables and in an `any`, such as
`any(nullif(r.k, r.ratio) is None for r in rates)`.

MySQL also computes an `any` once that reads no column of the query around it, or
only such constants. The first value of
`nullif(k if any(r.id == 3 for r in rates) else 2.5, ratio)` is therefore a constant
too, and is written in the same form.

### Keep None and filters in MySQL membership tests

On MySQL, `VERIFIED` SQL could silently give wrong rows, also at default
settings:

- Over a `union distinct` relation holding a `None`, or one reading it,
  `x in r`, `x not in r`, an `any(...)` testing `is None` and a JOIN on
  `r.k == x or r.k is None` (also in `save_recoverable`) missed the None:
  MySQL looked it up in the set's key.
- An `any(...)` or `exists name` reading no field of the row it tests, also
  before a later JOIN or over a capturing let that reads none of its fields,
  made MySQL drop the filter of an `in` or `any(...)` beside it: 100 rows in
  place of 51.

Such a relation is now `SELECT DISTINCT` over a `UNION ALL`, up to twice as
slow where a JOIN or `in` reads a large set, and such a test is compared with
0, which MySQL evaluates once, in single files too. Other targets keep their
SQL.

### Bind each value of a relation read more than once on MySQL where it belongs

In a MySQL project, `VERIFIED` SQL could return wrong rows, with any data and
no error, when a relation with several bound values (header parameters, or
literals under `bind-safe`) was read more than once, also through a relation
that reads it. MySQL parses each later read of such a CTE again. In a
condition that it pushes into a relation behind it (`distinct`, `group by`, a
set, a window), it finds each `?` of that copy by its byte offset from the
CTE's `(`, so it could bind an earlier value in its place.

The compiler now writes the fewest spaces before such a `?` that move it past
the offset of every earlier value, in `emit-sql`, `compile_query`, bundles,
`execute` and the statements of `save_recoverable` and `recover`. A moved `?`
has one more `syntax` range, of role `value_space`. Every other MySQL statement
keeps its bytes apart from the
[optimizer hint](language.md#mysqls-optimizer-switches) that every MySQL
query now has, and PostgreSQL, DuckDB and SQLite statements never change.

### Emit nested `add_months` for PostgreSQL in linear time

In a single file for PostgreSQL each `add_months` wrote the SQL of its date
twice and kept one copy, so each nested call or `let` of it doubled the time
that `emit-sql` took: 22 of them took 1.6 s. It now writes the date once, and
40 take a few milliseconds. MySQL files and projects did not write the date
twice.

### SQLite projects: existence tests, relationship calls, civil keys and staged JOINs

A SQLite project now emits these forms, which it refused before:

- `any(...)` and `not any(...)` over a `sqlite.table` source, in `where` or
  in the `select` of a relation without grouping, also nested, over
  JOINs and in a relation that reads one source through tables and queries
  that only rename and filter, as
  `EXISTS (SELECT 1 FROM ... AS sN WHERE ...)` and
  `NOT EXISTS (...)`. A test of the inner row alone, such as
  `l.l_commitdate < l.l_receiptdate`, filters the rows it reads. TPC-H's
  queries 4, 16 and 21 compile in their own spelling. SQLite runs a
  correlated `NOT EXISTS` over a table without an index on its key as a scan
  of that table for each outer row.
- A relationship call in a JOIN's `on`, as the comparisons of its body.
- `Date` and `Timestamp` fields as `group by` keys, window partition and
  order keys, JOIN keys and order keys of `first` and `last`, and as the
  argument of `min`, `max`, `count`, `first` and `last`. They compare by
  their fixed-width text with `COLLATE BINARY`, `MIN(x COLLATE BINARY)`
  included.
- A `Text` literal beside a `Date` or `Timestamp` in a comparison, a chain
  or an `in` list, when it spells one value of that type as a top-level
  constant does. The SQL writes the value in the stored width, so
  `ts >= "2024-01-31 08:30:00"` compares with
  `'2024-01-31 08:30:00.000000'`.
- A query that reads a JOIN query which only filters and selects fields,
  the remedy PIE-S2334 suggests for a group generator over JOIN rows: one
  SELECT over the JOIN, its `where` and the reader's in one conjunction.

Every statement that SQLite projects emitted before keeps its bytes.

The suggestions of `query_shape_not_admitted`,
`join_condition_not_admitted`, `window_not_admitted`,
`expression_not_admitted`, `aggregate_not_admitted` and
`group_key_not_admitted` now name the forms that cause them, such as
a moving `Float` window `sum`, a Text literal that spells no date, an `any(...)` in
a `let` or in a `where` before a JOIN, or `count_distinct` of a `Date`.
`source_count_not_admitted` points at the first `any(...)` in the text
that reads a source that neither the FROM nor an admitted `any(...)` reads,
where there is one, instead of at a source's declaration.

Still refused: an `any(...)` over a table, query or literal relation, an
`any(...)` in a `let`, in a `where` before a later JOIN or in a table or
query that the selected relation reads, a read of a query that groups,
deduplicates, orders, limits or computes a column,
a JOIN to a computed relation and a `select distinct` that shows a `Date` or
`Timestamp`.

The `sqlite_file` route checks each table that an `any(...)` reads as a
source of the statement. Without a JOIN it checks only the FROM table's
keys for a sum bound or a `first` or `last` order.

### DuckDB stages take the expressions of one stage

A DuckDB statement with more than one block, such as a JOIN stage, a read of
another query or a relation `let`, refused in its blocks much of what a
single-stage query admits. Each block now takes `in` and `not in` lists,
inclusive chains, `like`, nested scalar calls such as
`coalesce(substr(note, 1, 2), "")`, `Float(n)` and `Text(n)` of an `Int`
and a conditional with a `None` branch. A `Text` literal beside a `Date` or `Timestamp` value and a
number literal beside a `Decimal` value take that type, as they do in one
stage:

```pietto
query recent:
    from orders
    where o_comment not like "%special%requests%"
    select o_orderkey, o_orderdate, o_totalprice

query result:
    from recent
    where:
        "1995-01-01" <= o_orderdate < "1996-01-01"
        o_totalprice > 1000
    select o_orderkey
```

`Decimal` and `Float` `+`, `-` and `*` work in every block, with the
one-stage checks: a Decimal result keeps the precision and scale its
operands prove within 38 digits, and a `Float` result outside binary64 or a
product of non-zero values that rounds to 0 fails the statement. `sum` and
`avg` take a `Float` expression, and with one source read and no JOIN `sum`
takes a `Decimal` expression that it computes itself, such as
`sum(l_extendedprice * l_discount)`. A number literal inside the `Decimal`
argument of a `sum`, `min` or `max`, as in
`sum(l_extendedprice * (1 - l_discount))`, is refused at check with
`PIE-S2315`. A `Decimal` that a `let` or an earlier block computes is still no
`sum` input: `sum(net)` after `let net = l_extendedprice * l_discount` is
refused at the call, and `sum(p)` after `let p = l_extendedprice` reads the
field. A single query with a `let`
value or a `Float` division is now built in stages too, so it can group by a
key that a `let` names.

A `Float` `/` of two `Float` values now emits on DuckDB. It fails with
`PIE-R3003` where PostgreSQL's float8 division fails: the new detail
`float_division_by_zero` for a zero divisor, `float_overflow` for a quotient
outside binary64 and `float_underflow` for a non-zero dividend whose quotient
rounds to 0.

A refused node of a staged statement that one stage refuses too is now
reported once, at its own site, under the rule of the clause that holds it.
The one-stage rules no longer blame the JOIN, the `from` or a `group by` key
around it. A statement that the stage path does not take keeps the one-stage
blockers, such as one over a source with a `UUID`, `Bytes` or `Json` field or
a single query that joins without a window;
[Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) and
[Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) give the
conditions. The suggestion of `group_key_not_admitted` now says how to
group by a computed value.

A `Decimal` `sum` or `avg` over JOIN rows or of a value computed in an earlier
block, `avg` of a `Decimal` and a mixed `Int` and `Float` operation stay refused.
Stages that need one of the new forms take a single query only when one stage
refuses it, so a single query that one stage writes, ordered by a selected
name or with a nested projection as well, stays in one stage.

### Update the Rust crates of the native wheels

The native wheels now build with arrow-rs 60.2.0 instead of 60.1.0, all
thirteen of its crates at once, and with postgres-protocol 0.6.13, sha2
0.11.3 and regex 1.13.2; in the Windows wheel, pietto-winfs moves to
windows-sys 0.101.0 (rustix and errno keep 0.61.2). postgres-protocol 0.6.13 uses base64 0.23, so the wheels no longer
contain base64 0.22.1. `LICENSES/Rust-crates.txt` lists the new versions.
The Rust tests and the review tools in `tools/pietto-review` move to
serde_json 1.0.157, and the review tools also to sha2 0.11.3 and getrandom
0.4.4.

SQL output, diagnostics, result values and Arrow IPC bytes are unchanged.

### TLS through AWS-LC with a post-quantum key exchange

The TLS clients of `postgres_rows`, `mysql_rows` and `pietto fetch` now run
rustls on AWS-LC (`aws-lc-rs` 1.19.0 with `aws-lc-sys` 0.47.0) instead of
*ring* 0.17.14. They offer the hybrid post-quantum key exchange
X25519MLKEM768 first, with X25519, P-256 and P-384 after it, which protects
a recorded connection against decryption by a future quantum computer when
the server selects it. A PostgreSQL 18 server selects it only when its
OpenSSL is 3.5 or later and its `ssl_groups` lists it, for example
`ssl_groups = 'X25519MLKEM768:X25519:prime256v1'`; the default,
`'X25519:prime256v1'`, keeps X25519. No MySQL server has been measured with
it.

Certificate signatures with ECDSA P-521, ECDSA with SHA-512 or ML-DSA, and
handshake signatures with ECDSA P-521 or ML-DSA, now verify where these
clients refused them. The channel binding of `postgres_rows` still needs a
server certificate signed with RSA or ECDSA, so one signed with ML-DSA fails
with `PIE-R2004`, as one signed with Ed25519 or Ed448 does. TLS 1.3 and 1.2,
the cipher suites, the trusted roots, certificate and host-name verification,
`sslmode="require"` without a CA, channel binding and the error messages are
unchanged. `postgres_adbc` keeps the TLS of the installed driver's libpq.

The new key share makes the first message of each handshake about 1.2 KB
larger, so over a network it usually takes two TCP segments: a firewall or
proxy that cannot read a ClientHello split that way now fails the
connection.

New refusal: importing `pietto`, and so every `pietto` command, fails with
`ImportError` before the extension loads while `OPENSSL_ia32cap` or
`OPENSSL_armcap` is set, even to an empty value, on every platform; unset
both. AWS-LC reads `OPENSSL_ia32cap` on x86-64 and `OPENSSL_armcap` on ARM64
when the extension loads, as an override of the CPU capabilities it detects,
and stops the process with `abort()` for a capability that the CPU lacks or
for an empty value; any other value changes which of its code runs
([Effects](execution.md#effects)). Until this release Pietto imported
with them set.

The native wheels compile AWS-LC from the locked `aws-lc-sys` crate and no
longer contain *ring*; `LICENSES/Rust-crates.txt` lists the new crates.

### Messages name the rule and the way past it

Diagnostics and blockers that named the place but not the fix now say what
the rule is and how to write the query instead. A way that a message names
keeps the rows the query wrote; a query that breaks a second rule gets that
rule's message next. Where no way exists today, the message or the page that it
names says so. Codes, severities, order and SQL are unchanged, but for the
blockers of a JOIN and the INNER JOIN below; the message, the JSON `suggestion`
(now set for most of them) and, for some blockers, the location change.

- PIE-S2315 states the rule of `sum` and `avg`: a field, or fields joined by
  `+`, `-` and `*`, with a number literal only in an `Int` or `Float` result,
  and names the ways past it that the argument, a `let` name read as its
  value, can take: for such algebra, fields alone, such as `sum(p - p * d)`
  for `sum(p * (1 - d))`, a `def` over the fields, or a staging query; for a
  conditional whose `else` is `None`, the staged column `v = x if test else
  None`; for another argument with a type, the staging query alone. An
  argument without a type gets the cause that PIE-S2105 gives outside an
  aggregate, such as a `/` that reads a `Decimal`, a `Decimal` beside a
  `Float` or the two types of a conditional's branches (`sum(x if flag else
  0)` of a `Float` `x`), and the message says that no sum or average of it exists yet.
- PIE-S2314 names an alias with the type it stands for
  (`got Money (Decimal(15, 2))`, in single files and projects) and, for a
  `Float` or `Decimal` generator sum, the staged column
  `x if test else None`.
- PIE-S2105 names both types of a comparison, a conditional's branches and a
  `Decimal` beside a `Float` (beside a `Float` literal, the way past the
  missing Decimal literal; beside any other `Float`, that no form mixes them);
  arithmetic on a `Date` or `Timestamp` names the functions that read its
  parts, `add_months` and `months_between`, and says that no interval exists;
  `Float(x)` of a `Decimal` says that no conversion from `Decimal` exists,
  and a `Float(x)` or `Text(x)` refusal no longer suggests the form it
  refuses.
- PIE-S2103 and PIE-S2102 suggest the one function or visible field a
  misspelled name is close to (``Unknown field: c.c_mktsegmnt; did you mean
  `c.c_mktsegment`?``), in single files and projects; the functions are the
  builtins, the aggregates, the window functions and the `def`s that the
  call's file declares or imports, and a name that is one of them gets no
  guess. Neither does a name, in any letter case, of the SQL functions that
  Pietto lacks and that are near a Pietto name of another meaning, a closed
  list of each name of the four engines' catalogues that would otherwise get
  a guess of another meaning, and `dow`, `doy` and `eomonth`, which are in
  none of them (`bin`, `date_eq`, `date_ge`, `date_gt`,
  `date_in`, `date_le`, `date_lt`, `date_mi`, `date_ne`, `date_out`, `dow`,
  `doy`, `eomonth`, `in`, `int2le`, `int4le`, `int8le`, `ln`, `log`,
  `loread`, `ltrim`, `mad`, `map`, `pow`, `power`, `rand`, `row`, `rpad`,
  `rtrim`, `sem`, `to_number`, `wavg`); `cast`, `mid` and `btrim` name the
  Pietto spelling. PIE-S2103 also explains `epoch`, `date_diff` and the
  other time functions Pietto lacks, `SECOND(ts)` (write `second` in
  lowercase), and `Int(x)`. A window over a grouped query that partitions by a computed `let`
  that is one of its GROUP BY keys says to stage the key in an earlier query.
- PIE-S2318 says to group the field or, where `max` takes its type, to
  aggregate it, PIE-S2308 in a WHERE names
  `having`, PIE-S2319 and PIE-S2312 name a later query without `group by`,
  PIE-S2330 for `let year = year(day)` says that the name hides the function,
  PIE-S2343 names each operand's type with its Decimal precision and scale, and
  PIE-S2369 and PIE-S2803 name the relation to read or the one layer to collect.
- PIE-S2321 is no longer reported for an ORDER BY of an output whose aggregate
  PIE-S2315 refuses.
- PIE-S2333 names a `/` that reads a `Decimal` and a `None` output, which a
  project leaves without a type, over the rows of a JOIN too, and for the
  quotient the single file and, where it reads an aggregate, the earlier query
  that selects the aggregates. Its
  fan-out cause names only the JOINs that can repeat the rows the aggregate
  reads (an INNER or LEFT JOIN matched on a unique key of its own input no
  longer appears) and ends with the two-level route of PIE-S2381. A project's
  PIE-S2381 names the JOINs by the same rule.
- PIE-B1003 `comparison_types_not_admitted` says that a `Date` or `Timestamp`
  compares with a `Text` literal that writes its value in full, and that a header
  parameter of the field's type stands in for any other literal beside a `Date` or
  `Decimal` field. It names the single file for the rest.
- Each refusal of a FULL JOIN `on` says which `==` and `same_value` tests of fields
  the target takes, and names a key that is `None` where a test over one side fails and,
  for any other condition, a `union all`. For two types that no project
  compares, it names a header parameter in place of a literal, and the single file.
- An INNER JOIN whose `on` tests a column that an earlier query computes by a
  comparison, `and`, `or`, `matches(...)` or arithmetic, or by a conditional with
  such a branch, now emits in a project. It was PIE-B1002
  `join_output_nullability_drift`. So does one whose `on` tests such a column that a
  `let` with `capture` lines reads.
- PIE-S2336 for an asof JOIN in a project query with a `let NAME:` block, or
  over the rows of a table function, names the way: do the asof JOIN in one
  table or query first and read it with `from`. It said that projects have no
  asof JOIN.
- PIE-B1003 `field_meaning_not_admitted` is located at the
  CROSS JOIN, or the `where any(...)` or `not any(...)` filter before a JOIN,
  that it refuses, says that the statement reads a `Timestamp` or `UUID` column
  through a JOIN, and names a way that the project emits: for `cross join x`,
  `inner join x on True`; for the filter, the `where` after the last JOIN, or an earlier query before a RIGHT or
  FULL JOIN, or a JOIN in a `let` block where it reads a header parameter.
- A new section of the project page writes these ways out: "Queries for what a project refuses".
- PIE-S2102 for an ORDER BY key that names a SELECT output which a project cannot
  order by yet names the way that emits on PostgreSQL, MySQL and, in a query
  without a header parameter, DuckDB: compute the value in an earlier query and
  order by its column. The hint of PIE-B1003
  `order_by_evidence_missing` names a `let`, or that earlier query for a value
  that reads a relation by `scalar`, `exists` or `in`. Both sent the reader first
  to restate the selected expression, which is refused unless the SELECT also
  lists each field that it reads.
- PIE-B1004 `decimal_aggregate_range_proof_missing` and
  `sum_range_proof_missing` say which form a project emits, such as
  `sum(qty * 1)` and a conditional sum in three queries on MySQL, where the test
  may read a header parameter and the summed value may not. A message that names
  a single file says when that is no way: where the source uses a form that a
  single file refuses, such as an imported name, a header parameter or a set
  operation.
- PIE-R2002 `engine_build_mismatch` says that the wheel's own SQLite is not the
  measured build, not that a driver or PyArrow is wrong.

The pages add the rule of `sum` and `avg` arguments, the MySQL
`div_precision_increment` of a Decimal `avg` or division (`mysql_rows` leaves
the server's value), the NULL-last order on MySQL, and PostgreSQL project SQL's `$n` order. The style guide no longer says
that MySQL emits no conditional sum and that a MySQL project emits no
conditional count and no `any` or `all` over a group.

### Column lineage

`pietto explain --lineage` reports the column lineage of every table and
query, in single files and in projects, JOINs included: for each output, the
source fields its value reads with how it reads them (`identity`, `rename`,
`computed`, `aggregate`, `window`, `conditional`, `literal`), its window
keys and the order of what it aggregates or collects; for each relation, the
reads that decide its rows (`join` with the relationship it calls, `filter`,
`group`, `having`, `qualify`, `distinct`, `order`, `limit_order`, `exists`,
`in`, `set_branch`); and the hops from a read to its source field: the lets
and relation lets it passes and the upstream table or query, imported module
or package it enters, with their coordinates and the output of that relation
it reads, whose own entry goes on with the path, so every hop is reachable.
Every authored read of a relation is listed once, in source order; a read
whose origin is no source field is an `unknown` target with a reason. The
lineage comes from `check` and reads the text as written, a project module
as a single file: it needs no dialect, no emission contract and no database,
and a query that a target refuses has it too. Its size grows with the
program, not with the number of paths through it.

- `--format json` prints the new document `pietto.lineage.v1`;
  `--format openlineage` prints the OpenLineage 1-2-0 column lineage facet
  of each relation; text is the default.
- `--project ROOT` reads a `schema_version = 2` project or a
  `schema_version = 4` package root, as `explain --project` does, and
  `--module M` chooses one module, a dependency's included.
- `--uses SOURCE.FIELD` lists every output and row role of the file, or of
  the whole project tree with its dependency packages, that reads one source
  field; a source that two modules declare is refused with both modules named.
- `pietto.compiler.lineage(path=None, *, project=None, module=None,
  uses=None)` returns the bytes of the JSON form.

The format, its text and OpenLineage forms and `pietto.compiler.lineage` are
alpha ([column lineage](spec/lineage-v1.md)). `explain` without
`--lineage`, the Semantic Metadata Artifact v1 and the relation columns view
are unchanged, but for one sentence: single-file `explain` of a relation with
a JOIN (PIE-I1000) now says `use explain --lineage to see their column
lineage or emit-sql to see their SQL`, and `explain --help` and its usage
errors list the new options.

### Draft and check emission contracts offline

A contract for an existing database had to be written by hand, and a stale
one surfaced only when the SQL ran, as a PostgreSQL error that named no
column. The new `pietto contract` commands draft and check contracts
without Pietto connecting to anything:

```sh
pietto contract snapshot-query --dialect postgres --schema app > snapshot.sql
PGCLIENTENCODING=UTF8 psql -X -At -v ON_ERROR_STOP=1 -f snapshot.sql > catalog.json
pietto contract draft --project . --dialect postgres --from catalog.json \
    --emission-contract contract.json --write
pietto contract check --project . --emission-contract contract.json --against catalog.json
```

- `snapshot-query` prints one read-only catalog query for PostgreSQL 18.7,
  MySQL 8.4.13, DuckDB 2.0.1 or SQLite 3.53.1. Your own client runs it (its
  `--help` gives each client's line, which asks for UTF-8); its one JSON
  value is a `pietto.catalog-snapshot.v1` snapshot of the relations,
  ordered columns with exact types, collations, validated NOT NULL, keys,
  foreign keys and server settings.
- `draft` writes a complete contract entry for each project source whose
  connector names a snapshot relation, keeps the entries of an existing
  contract unless `--replace` names them, and with `--module PATH` declares
  a shape, source, keys and relationships for every other relation. What
  the snapshot cannot show it drafts in its safe form, the storage's full
  range or the type's longest text, and lists every such member, each
  promise and each column it cannot describe in the `review` list of its
  `pietto.contract-draft.v1` document. It drafts a column only as the routes
  read it: PostgreSQL `timestamp(6)`, not `timestamp`; on SQLite only a
  `STRICT` table without a generated column or an index with a `WHERE` clause
  or an expression key, named exactly. On the TPC-H schema of each target
  the draft verifies the same queries as the hand-written contract, with the
  same SQL, and differs from it only in reviewed ranges and lengths.
- `check` reports, field by field, a relation or column the database no
  longer has (with the relation's unmapped columns, never a guessed
  rename), a type the storage does not describe, a NOT NULL, key or
  collation the catalog does not prove, and a shape field the contract
  leaves out, as a `pietto.contract-check.v1` document or text lines; the
  line of a missing column ends with the unmapped ones. It exits 1 with
  findings.

The commands and their documents are [kept alpha](spec/compatibility-policy-v1.md#alpha-surfaces);
see [offline contracts](spec/contract-snapshot-v1.md). Types without a
storage kind yet, such as PostgreSQL `real` and `timestamptz` and MySQL
`float` and `timestamp`, are listed for review and left out of the draft.

**Compatibility.** The main parser's usage, help and invalid-choice texts
list the new `contract` command; exit codes are unchanged. Project
JSON v2 error objects of the new commands add the kinds
`snapshot_format_mismatch`, `snapshot_dialect_mismatch`,
`snapshot_limit_exceeded`, `draft_input_mismatch` and
`draft_relation_conflict`.

### Declare data rules with `check` blocks

A module can now declare a data rule as a top-level `check NAME:` block: the
clauses of a query body, `from`, JOINs, `let`, `where`, `group by`, `select` and
`having`, ending with `ensure CONDITION`. Each row of the body, or each group
where the body groups, must make the condition true; false or None is a
violation, so a field that may be None needs `x is None or`.

```pietto
check lines_have_orders:
    from lineitem
    ensure any(LineOrder(lineitem, o) for o in orders)

check one_row_per_order:
    from orders
    group by o_orderkey
    ensure count() == 1
```

`pietto check`, `pietto check --project`, `pietto fmt` and the editor server read
checks: a check's errors are reported where they stand, and its symbol has the
detail `check NAME`. Every other command that checks a file or project
(`emit-sql`, `explain`, `capabilities`, `export-dbt`, `emit-change`, the compile
APIs) refuses one with an invalid check as `check` does. The new PIE-S2808
refuses a check whose condition is not `Bool`, whose condition over groups
reads outside them, whose condition after a window holds `any(...)`, `now()`,
an `exists`, `scalar` or `in` relation read or a nested relation field, or
whose `select` holds a `collect` output or a nested relation field, and every
check of a file or project whose checks could not be analysed, such as one
with a condition deeper than a query's WHERE may be. A condition's read of a
`select` output that an input field also names is the ORDER BY ambiguity
PIE-S2102. PIE-S2001 refuses a check named
like another check or a table or query of its module, or of any module of a
schema-1 project (``Duplicate symbol name in check namespace: NAME``). A check
body refuses `order by`, `limit`, `qualify`, set operations, `values`, relation
lets (PIE-P1000 where they stand) and `select distinct` (PIE-P1000 at
`distinct`). No declaration reads a check, and no check changes the SQL or the
result of a query; no command emits or runs a check in this release.

Upgrading: a top-level line that starts `check NAME:` was a syntax error and is
now a check block; `check` stays a name everywhere else, such as a field or a
shape's `check(...)` item. Recovery from a syntax error now resumes at a `check`
where a declaration may start, as at any other declaration keyword, so such a
file can report a later error that earlier releases did not reach, such as a missing
`select:` clause.

A `schema_version = 1` project is now held to the single-file limits: 450 nested
levels in an expression, and chains such as 492 tables that each read one defined
after it. Its files are analyzed as one, and past a limit `check --project`,
`emit-change --project` and the editor skipped that analysis without a word, so
`where amount` over a Float passed beside a WHERE of 450 terms. They now report
`PIE-S2006` over the file that nests deepest. To check such a project, put
parentheses around the halves of a long expression, `(a and b) and (c and d)`,
which work in every clause, and define each table or type alias before the one
that reads it.

### DuckDB stages are fenced only where a computation is shared

A DuckDB statement with more than one block wrote every stage as
`WITH "x" AS MATERIALIZED (...)`. DuckDB then stored each fenced JOIN stage
whole and joined the stages in their written order: in TPC-H query 8 at
scale 1, six JOIN stages each stored all 6,001,215 `lineitem` rows before the
`where` removed most of them, and the statement held 2.6 GiB of buffers
(21 MiB without the fences). A stage is now `AS MATERIALIZED` only when
later stages read it two or more times, when it computes `row_number()`, since
DuckDB otherwise joins the kept rows to a second read of the table, when it
is a JOIN stage that reads a stage of the first kind, which keeps its written
join order, or when a `where` reads a value of it that would hold more than 100
columns with the stages below it written out; DuckDB inlines the others. Each stage also selects only the
columns that a later stage reads,
or its first column when none is read. A stage with `select distinct`, a set
operation other than `union all` and a VALUES source keep all their columns,
as does a stage with an `order by` key that names an output which its own
`select` computes: with `group by` any output but a field, a single aggregate
or a window, such as `k = len(note)` or `k = count() + 1`, else `k = -amount`,
`k = amount + 1` or `k = amount` of an `Int` field.

The SQL of staged DuckDB statements changes, and its node count and size
fall. Rows and diagnostics do not change, but for three cases. The limits on
nodes, SQL bytes and artifact bytes apply to the statement as written, so a
staged statement that was just over one of them can now emit. A staged
statement that ran out of the route's 1 GiB of memory (PIE-R3003
`OutOfMemoryException`) or of its `seconds` (PIE-R3001) can now return its
rows, since DuckDB no longer stores each JOIN stage whole. And a
statement that failed with PIE-R3003 only on a check of a value that no
result row needs can now return its rows: for example a value of a stage
that the next stage only counts, or of a row that a later `where` or
`limit` removes. Such failures depend on DuckDB's plan
([Arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic)). In our 37
comparison programs 239 of 262 fences go, and at TPC-H scale 1, under the
route's session settings, no staged statement needs more than 1 GiB of
memory: three needed 2 GiB or more before. Emit the SQL of such a
statement again.

### Create change tables whose text and Bool columns hold Pietto's values

A [change block](language.md#change-blocks) compares text with the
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

### Refuse MySQL sums and averages of `Decimal` values that MySQL clamps

MySQL keeps a `DECIMAL` that it stores in at most 65 digits and clamps a
larger one without an error: the running total of a grouped `SUM` or
`AVG`, a window `SUM`, a `SUM` that a CTE, a derived table or a UNION ALL
holds, and an `AVG`, which has 4 more decimal places than its values. On
MySQL 8.4.12 a grouped `sum` of a `Decimal(60, 0)` field gave a wrong total,
as did a sum of a column that another table computes from one, such as
`coalesce(b, a)`, and a window average of a `Decimal(62, 2)`. A MySQL single
file now refuses with PIE-B1000 a `sum` whose argument has more than 46
digits, with or without `group by` and over a window, and a grouped `avg`
of one, since fewer than 2^63 values of at most 46 digits always sum within
65. It refuses an `avg` without `group by` and a window `avg` of one with
more than 61 digits, since only those keep the average within 65 digits,
and a statement that reads a relation with such a sum or average. The
argument has the digits that a `Decimal(p, s)` field declares, also through
a type alias, 19 for an `Int`, a count and an `Int` `/`, those that MySQL
gives `+`, `-`, `*`, `coalesce`, a conditional, `abs`, `nullif`, `round`,
`lag`, `lead`, `first_value`, `last_value` and `nth_value`, those of the
narrower side for `%`, and for a column of another relation those of the
expression that writes it. A computed `Decimal` counts no more than the digits
of its type, at most 38 unless a wider field gives more, since its SQL fails
for a value past it, unless the value itself reads a `sum` of `Int` values:
`sum(price * (1 - discount) * (1 + tax))` over `Decimal(15, 2)` fields is emitted. A sum or average of a value of any other
kind is refused too. A bare `Decimal` declares no digits and adds none, so a sum or
average of a value that reads one, such as `coalesce(plain, a)`, keeps its
SQL unless the rest of the value already passes these limits, as it does
for a `Decimal(60, 0)` field `a`; MySQL can still clamp the SQL it keeps
where the digits or the decimal places of the bare field's column make the
value pass them. The limits hold for MySQL's default
`div_precision_increment` of 4: a session with a larger one can still get a
clamped average, and the [language
page](language.md#aggregates-and-grouping) says which setting is safe.
These refusals come after every other refusal of a relation and say that no
MySQL form exists yet.

For `Decimal` sums and averages PostgreSQL, SQLite and project SQL are
unchanged.

### Check calendar parts, `months_between` and more `date_trunc` units

`check`, in single files and projects, and the editor admit the calendar
calls of a `Date` or a `Timestamp`, with Python's meanings:

- `quarter(x)`, `weekday(x)` (Monday 0 to Sunday 6), `day_of_year(x)`,
  `iso_year(x)` and `iso_week(x)` of a `Date` or a `Timestamp`, and
  `second(t)` (whole seconds) and `microsecond(t)` (the fraction alone) of a
  `Timestamp`, each an `Int`;
- `months_between(a, b)` of two `Date` or two `Timestamp` values, the largest
  whole `n` with `add_months(a, n) <= b`, an `Int`;
- `add_months(t, n)` of a `Timestamp`, which keeps the time of day;
- `date_trunc` to a `"quarter"`, a `"week"` (the ISO week, from its Monday)
  or, for a `Timestamp`, a `"second"`.

No target emits them yet. Single-file `emit-sql` refuses each with
PIE-B1000, and project `emit-sql` blocks it with PIE-B1003, whose detail as a
SELECT item is `call_signature_not_admitted` or
`date_trunc_unit_not_admitted` on PostgreSQL and MySQL,
`select_expression_not_admitted` on DuckDB and `expression_not_admitted`
on SQLite; in WHERE, ORDER BY or a window it is the detail of that position.

A wrong argument is PIE-S2104, which names the position and both types, and
a `Date` beside a `Timestamp` in `months_between` names `date_of(ts)`. An
aggregate over such a call reports it too: `count(year(None + n))` of an `Int`
`n` was PIE-S2315, which says nothing of the argument's type. A SQL
or pandas spelling of a part is PIE-S2103 with a hint, also the JSON
`suggestion`, that names the Pietto part: `dayofweek`, `day_of_week`, `dow`
and `isodow` name `weekday(x)`, `weekofyear` and `week` name `iso_week(x)`,
and `dayofyear` and `doy` name `day_of_year(x)`. The editor completes the
eight new names, and the vocabulary file `pietto/vocabulary.json` lists them.

Compatibility:

- A `def` named `second`, `microsecond`, `quarter`, `weekday`,
  `day_of_year`, `iso_year`, `iso_week` or `months_between` is now PIE-S2398,
  with a suggestion to rename it; a call of that name now means the built-in.
- `add_months` of a `Timestamp`, `date_trunc` with the `"quarter"`, `"week"`
  and `"second"` units and calls of the new names passed no `check` before
  (PIE-S2104, PIE-S2103); they pass now, and emission refuses them.
- PIE-S2104 for `add_months` no longer says `add_months takes a Date`; its
  first argument is `expected Date or Timestamp`. The `date_trunc` hint lists
  the new units, and the rename suggestion for a `def add_months` reads `the
  month arithmetic on Date and Timestamp`.

### DuckDB asof JOINs use DuckDB's ASOF and run in stages

A DuckDB backward asof JOIN was a `LEFT JOIN` or `INNER JOIN` whose `ON`
also tested `NOT EXISTS` for a later matching row. DuckDB paired each
earlier row with every joined row of its keys first, and under the route's
1 GiB session the statement ran out of memory (PIE-R3003) even for 100
earlier rows against 1,000,000 joined rows. It is now DuckDB's `ASOF` JOIN
over the distinct keys and times of the joined rows that some earlier row
can choose, then a JOIN back to every joined row of the chosen keys and
time ([SQL](spec/duckdb-arrow-route-v1.md#sql)). The rule stays the
same: each tied latest row is kept, and a `None` key or time matches
nothing. At 100 × 1,000,000, 26,244 × 20,666, 980,000 × 20,666 and
1,000,000 × 1,000,000 rows the statement now takes 0.02, 0.03, 0.4 and
0.6 s at one thread within 1 GiB.

An asof JOIN is also admitted in a JOIN stage, over the rows of an earlier
table or query ([Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages)),
where it was PIE-B1003 `query_shape_not_admitted`: the first
delivery of each event and the latest rate of its currency are now one
statement.

The SQL of every DuckDB asof JOIN changes. Rows, diagnostic codes and the
node count of rule 16 do not. Emit the SQL of such a statement again.

### Divide the SQL emission writer, its verifier and its replay by SQL form

The writer of a project's PostgreSQL and MySQL statements, the check that re-derives them and the test
suite's independent reader of the public emission document are each divided into modules by SQL form
around a shared core: scalar values, aggregates, windows, stage bodies, results, Collect and Unnest, set
operations, VALUES, joins and MySQL relation forms. Each module keeps the code it took over, with the
visibility and imports that the move needs; in the reader, the decoder function becomes a class whose
methods are its former nested functions. No statement, verdict, diagnostic or document changes.

### One scheme for the detail words of project SQL emission

The word beside the code of a blocker of project `emit-sql`, `compile_sql`,
`compile_all_sql`, `compile_query` and `pietto capabilities`, `subject.detail`
in the JSON, now names the object and what is wrong with it:
`<subject>_<problem>`, with one closed list of problems. The words no longer
name a target, a review or a development phase: a MySQL FULL JOIN that Pietto
cannot write is `full_join_not_admitted`, and a contract for another server
release `target_release_mismatch`. The
[detail words table](spec/diagnostics.md#detail-words) gives the meaning,
the place and the way past each word.

The codes, reasons, order, locations, exit codes, JSON members and
the SQL are unchanged, but for the refusals of "A refused form is named by its
clause" below and for a literal as the value of a window, which was PIE-B1001 and is
PIE-B1003. **A script that compares a detail word must use the new
one; the old words have no alias.** `pietto capabilities` still gives
`unsupported` only for a FULL JOIN that MySQL has no rule for. The details of
execution errors (`PIE-R`) have new words too, in a table of their own.

- A word that starts with `internal_` names a check of Pietto's own records
  that failed. Beside another blocker it is most often a consequence of that
  one, such as a wrong entry of the contract: repair that one and emit again.
  One that stands alone is a defect of Pietto to report. The suggestion of
  each such blocker now says so. The words of these checks keep their text
  behind the prefix, such as `internal_plan_ast_correspondence`, but for a
  final `not_realized`, now `missing`, and `internal_row_lowering_unavailable`,
  before `row_realization_unavailable`.
- Some old words named one cause, so they are one word now.
- PostgreSQL and MySQL project SQL still refuses a `count()` window without a
  partition or order key. Its word is now `window_key_missing`, with a
  suggestion that names the way past it. The same holds for a literal as the
  value of `lag`, `lead`, `first_value`, `last_value` or `nth_value`, whose
  word is now `window_value_not_admitted`.
- An enum name such as `order` or `group` was the word of a plan that Pietto
  could not complete; it is now `order_by_evidence_missing`,
  `group_by_evidence_missing` and so on.
- `check --project` ended with a traceback for an `order by` key that names a
  group key holding a collected list, such as `order by xs` after
  `group by xs`, and accepted `order by y` after `select y = xs`, which no
  target emits. Both now report PIE-S2805 at the key.

The other notes of this release give the word of an earlier refusal as it is now,
unless a table of former words has it on the left.

| Word before | Word now |
| --- | --- |
| `abs_result_outside_physical_range` | `abs_result_out_of_range` |
| `active_output_unavailable` | `output_evidence_missing` |
| `aggregate_argument_not_a_direct_established_field` | `aggregate_argument_not_admitted` |
| `aggregate_argument_signature_not_admitted` | `aggregate_signature_not_admitted` |
| `aggregate_function_not_promised_in_slice8` | `aggregate_function_not_admitted` |
| `aggregate_requires_its_authored_argument` | `aggregate_argument_missing` |
| `aggregate_result_logical_type_evidence_missing` | `aggregate_result_type_missing` |
| `any_predicate_requires_bool` | `any_predicate_type_mismatch` |
| `arithmetic_outside_physical_range` | `arithmetic_result_out_of_range` |
| `arithmetic_requires_signed_int_operands` | `arithmetic_operand_not_admitted` |
| `avg_argument_outside_reviewed_int_domain` | `avg_argument_type_not_admitted` |
| `avg_int_range_evidence_missing` | `avg_range_proof_missing` |
| `between_type_pair_not_admitted` | `between_types_not_admitted` |
| `call_authority_unavailable` | `call_evidence_missing` |
| `cast_realization_not_admitted` | `cast_not_admitted` |
| `client_encoding_declaration_mismatch` | `client_encoding_premise_mismatch` |
| `client_encoding_declaration_missing` | `client_encoding_premise_missing` |
| `client_encoding_mismatch` | `client_encoding_premise_mismatch` |
| `collect_not_admitted_on_target` | `collect_not_admitted` |
| `column_identifier_unrepresentable_or_colliding` | `column_identifier_unrepresentable` |
| `comparison_type_pair_not_admitted` | `comparison_types_not_admitted` |
| `complete_ordered_source_schema_required` | `contract_fields_mismatch` |
| `conditional_count_not_admitted_on_target` | `conditional_count_not_admitted` |
| `conditional_realization_not_admitted` | `conditional_not_admitted` |
| `conditional_test_reads_no_field` | `conditional_test_field_missing` |
| `count_argument_outside_reviewed_int_domain` | `count_argument_type_not_admitted` |
| `count_distinct_argument_outside_reviewed_int_domain` | `count_distinct_argument_type_not_admitted` |
| `count_distinct_tuple_not_admitted_on_target` | `count_distinct_tuple_not_admitted` |
| `date_trunc_unit_not_a_static_supported_text` | `date_trunc_unit_not_admitted` |
| `decimal_direct_source_operands_required` | `decimal_operand_not_admitted` |
| `decimal_source_carrier_missing` | `decimal_field_storage_missing` |
| `distinct` | `distinct_evidence_missing` |
| `distinct_field_comparison_domain_unsupported` | `distinct_field_not_admitted` |
| `distinct_field_equivalence_unsupported` | `distinct_field_equality_not_admitted` |
| `distinct_field_temporal_physical_representation_mismatch` | `distinct_field_storage_mismatch` |
| `distinct_field_uuid_physical_representation_mismatch` | `distinct_field_storage_mismatch` |
| `duckdb_aggregate_not_admitted` | `aggregate_not_admitted` |
| `duckdb_arrow_key_mismatch` | `contract_relation_mismatch` |
| `duckdb_field_type_not_admitted` | `field_type_not_admitted` |
| `duckdb_filter_not_admitted` | `filter_predicate_not_admitted` |
| `duckdb_grouping_not_admitted` | `group_key_not_admitted` |
| `duckdb_order_not_admitted` | `order_key_not_admitted` |
| `duckdb_parameter_not_admitted` | `parameter_not_admitted` |
| `duckdb_projection_not_admitted` | `select_expression_not_admitted` |
| `duckdb_relation_shape_not_admitted` | `query_shape_not_admitted` |
| `duckdb_source_count_not_admitted` | `source_count_not_admitted` |
| `duckdb_text_literal_nul_not_admitted` | `text_literal_nul_not_admitted` |
| `expression_evidence_unavailable` | `expression_evidence_missing` |
| `expression_logical_type_evidence_missing` | `expression_type_missing` |
| `filtered_count_argument_outside_reviewed_int_domain` | `filtered_count_argument_type_not_admitted` |
| `filtered_sum_argument_outside_reviewed_int_domain` | `filtered_sum_argument_type_not_admitted` |
| `first_last_not_admitted_on_target` | `first_last_not_admitted` |
| `first_last_order_key_outside_reviewed_order_domain` | `first_last_order_key_not_admitted` |
| `float_aggregate_finite_result_proof_missing` | `float_aggregate_range_proof_missing` |
| `float_carrier_missing` | `float_field_storage_missing` |
| `float_division_not_realized` | `float_division_not_admitted` |
| `float_literal_operands_required` | `float_operand_not_admitted` |
| `float_remainder_exact_binary64_not_realized` | `float_remainder_not_admitted` |
| `float_result_not_finite` | `float_result_out_of_range` |
| `full_join_condition_not_an_equality` | `full_join_condition_not_admitted` |
| `full_join_condition_not_an_equality_tree` | `full_join_condition_not_admitted` |
| `full_join_condition_uses_or` | `full_join_condition_not_admitted` |
| `full_join_equality_operand_not_a_direct_field` | `full_join_operand_not_admitted` |
| `full_join_equality_outside_reviewed_int_domain` | `full_join_operand_type_not_admitted` |
| `full_join_equality_within_one_input` | `full_join_equality_not_admitted` |
| `full_join_requires_cross_input_equality` | `full_join_equality_missing` |
| `generated_structure_limit` | `generated_structure_limit_exceeded` |
| `group` | `group_by_evidence_missing` |
| `group_key_int_range_evidence_missing` | `group_key_range_proof_missing` |
| `group_key_logical_type_evidence_missing` | `group_key_type_missing` |
| `group_key_outside_bool_domain` | `group_key_out_of_range` |
| `group_key_temporal_physical_representation_mismatch` | `group_key_storage_mismatch` |
| `group_key_text_comparison_domain_missing` | `group_key_collation_missing` |
| `group_key_type_outside_reviewed_comparison_domain` | `group_key_type_not_admitted` |
| `group_key_uuid_physical_representation_mismatch` | `group_key_storage_mismatch` |
| `group_test_argument_outside_reviewed_bool_domain` | `group_test_argument_type_not_admitted` |
| `group_test_not_admitted_on_target` | `group_test_not_admitted` |
| `group_test_reads_no_field` | `group_test_field_missing` |
| `hidden_strict_fd_order_approved_non_support` | `hidden_order_key_not_admitted` |
| `identifier_case_declaration_mismatch` | `identifier_case_premise_mismatch` |
| `identifier_case_declaration_missing` | `identifier_case_premise_missing` |
| `identifier_case_mismatch` | `identifier_case_premise_mismatch` |
| `inconsistent_declared_scope` | `declared_scope_conflict` |
| `ir_stage` | `stage_evidence_missing` |
| `join` | `join_evidence_missing` |
| `join_input_field_representation_missing` | `join_input_storage_missing` |
| `join_input_source_field_not_bound` | `contract_field_missing` |
| `join_port_logical_type_evidence_missing` | `join_field_type_missing` |
| `join_shape_not_admitted_in_slice7` | the word of the clause that holds the refused form, such as `join_on_expression_not_admitted`; else `join_shape_not_admitted` |
| `like_text_domain_not_admitted` | `like_collation_not_admitted` |
| `limit` | `limit_evidence_missing` |
| `limit_static_evidence_missing` | `limit_static_value_missing` |
| `list_operation_not_admitted_on_target` | `list_operation_not_admitted` |
| `literal_leaf_representation` | `literal_unrepresentable` |
| `literal_policy_not_admitted_on_target` | `literal_policy_not_admitted` |
| `literal_type_or_sign_context_not_supported` | `literal_context_not_admitted` |
| `logical_operand_outside_bool_domain` | `logical_operand_out_of_range` |
| `logical_operands_require_bool` | `logical_operand_type_mismatch` |
| `logical_temporal_or_uuid_meaning_missing` | `field_meaning_missing` |
| `logical_type_evidence_missing` | `logical_type_missing` |
| `lpad_width_outside_physical_range` | `lpad_width_out_of_range` |
| `match_binary_operator_not_admitted` | none: such an operator is admitted, and a refused form beside it has its own word |
| `match_comparison_operator_not_admitted` | none, as the row above |
| `match_condition_evidence_missing` | `join_on_evidence_missing` |
| `match_condition_not_in_row_domain` | `join_on_expression_not_admitted` |
| `match_reference_logical_type_missing` | `join_on_field_type_missing` |
| `max_argument_outside_reviewed_int_domain` | `max_argument_type_not_admitted` |
| `median_argument_outside_reviewed_int_domain` | `median_argument_type_not_admitted` |
| `membership_realization_not_admitted` | `membership_not_admitted` |
| `membership_type_pair_not_admitted` | `membership_types_not_admitted` |
| `membership_typed_null_context_missing` | `membership_null_type_missing` |
| `min_argument_outside_reviewed_int_domain` | `min_argument_type_not_admitted` |
| `mysql_bool_window_result_representation_not_supported_in_phase66` | `window_bool_result_not_admitted` |
| `mysql_correlated_order_or_limit_read_not_admitted` | none: MySQL emits such a read |
| `mysql_full_join_approved_non_support` | `full_join_not_admitted` |
| `mysql_window_count_exceeds_target_resource_limit` | `window_count_limit_exceeded` |
| `mysql_window_integer_result_origin_not_supported_in_phase66` | `window_int_argument_not_admitted` |
| `negative_original_target_evidence` | `requirement_conflict` |
| `non_field_projection_or_later_shape` | `query_shape_not_admitted` |
| `nullability_mismatch` | `contract_nullability_mismatch` |
| `offset_range_requires_a_non_null_order_key` | `range_frame_nullable_key_not_admitted` |
| `offset_range_requires_a_signed_int_order_key` | `range_frame_key_type_not_admitted` |
| `offset_range_requires_exactly_one_order_key` | `range_frame_key_count_mismatch` |
| `operator_environment_declaration_mismatch` | `operator_environment_premise_mismatch` |
| `operator_environment_declaration_missing` | `operator_environment_premise_missing` |
| `operator_environment_mismatch` | `operator_environment_premise_mismatch` |
| `operator_not_implemented_in_slice6` | the word of the clause that holds the refused form, such as `join_on_expression_not_admitted`; else `query_clause_not_admitted` |
| `order` | `order_by_evidence_missing` |
| `order_carrier_not_recognized` | `order_key_storage_not_admitted` |
| `order_comparison_domain_unsupported` | `order_key_not_admitted` |
| `order_direction_evidence_missing` | `order_direction_missing` |
| `order_expression_requires_established_port` | `order_expression_not_admitted` |
| `original_enforcement_not_fulfilled` | `requirement_enforcement_missing` |
| `original_profile_composition_unresolved` | `requirement_profile_conflict` |
| `parameter_occurrence_limit` | `parameter_occurrence_limit_exceeded` |
| `parameter_protocol_declaration_mismatch` | `parameter_protocol_premise_mismatch` |
| `parameter_protocol_declaration_missing` | `parameter_protocol_premise_missing` |
| `parameter_protocol_mismatch` | `parameter_protocol_premise_mismatch` |
| `physical_storage_or_domain_mismatch` | `contract_storage_mismatch` |
| `postgres_window_structural_argument_out_of_int32_range` | `window_argument_out_of_range` |
| `predicate_retention_effects_changed` | `predicate_retention_conflict` |
| `premise_not_admitted_on_target` | `premise_not_admitted` |
| `pstdev_argument_outside_reviewed_int_domain` | `pstdev_argument_type_not_admitted` |
| `pstdev_int_not_admitted_on_target` | `pstdev_int_not_admitted` |
| `public_artifact_byte_limit` | `artifact_byte_limit_exceeded` |
| `pvariance_argument_outside_reviewed_int_domain` | `pvariance_argument_type_not_admitted` |
| `pvariance_int_not_admitted_on_target` | `pvariance_int_not_admitted` |
| `qualify` | `qualify_evidence_missing` |
| `quantile_argument_outside_reviewed_int_domain` | `quantile_argument_type_not_admitted` |
| `quantile_not_admitted_on_target` | `quantile_not_admitted` |
| `query_parameter_type_not_admitted_on_target` | `parameter_type_not_admitted` |
| `read_only_object_declaration_required` | `read_only_premise_missing` |
| `relation_membership_width_not_one` | `membership_relation_width_mismatch` |
| `representation_not_in_initial_domain` | `field_storage_not_admitted` |
| `rewrite_rules_not_admitted_on_target` | `rewrite_rules_not_admitted` |
| `round_scale_not_a_static_supported_int` | `round_digits_not_admitted` |
| `row_domain_matches_declaration_required` | `row_domain_premise_missing` |
| `row_expression_not_admitted_in_slice6` | the word of the clause, such as `where_predicate_not_admitted` |
| `satisfying` | `group_test_evidence_missing` |
| `scalar_call_signature_not_admitted` | `call_signature_not_admitted` |
| `scalar_expression_not_in_literal_sign_domain` | `sign_operand_not_admitted` |
| `scalar_meaning_requires_field_projection` | `field_meaning_not_admitted` |
| `scalar_projection_requires_later_slice` | the word of the clause that holds the refused form, such as `join_on_expression_not_admitted` |
| `semantic_result_unsuccessful` | `semantic_check_failed` |
| `set_body_shape_not_admitted` | `set_operand_not_admitted` |
| `set_column_decimal_parameter_mismatch` | `set_column_decimal_parameters_mismatch` |
| `set_column_physical_representation_mismatch` | `set_column_storage_mismatch` |
| `set_column_text_domain_mismatch` | `set_column_collation_mismatch` |
| `set_operand_field_representation_missing` | `set_operand_storage_missing` |
| `set_operation` | `set_operation_evidence_missing` |
| `set_row_equivalence_domain_unsupported` | `set_row_types_not_admitted` |
| `sql_byte_limit` | `sql_byte_limit_exceeded` |
| `sqlite_aggregate_not_admitted` | `aggregate_not_admitted` |
| `sqlite_expression_not_admitted` | `expression_not_admitted` |
| `sqlite_field_type_not_admitted` | `field_type_not_admitted` |
| `sqlite_group_key_not_admitted` | `group_key_not_admitted` |
| `sqlite_join_not_admitted` | `join_condition_not_admitted` |
| `sqlite_limit_not_admitted` | `limit_not_admitted` |
| `sqlite_order_not_admitted` | `order_key_not_admitted` |
| `sqlite_parameter_not_admitted` | `parameter_not_admitted` |
| `sqlite_projection_not_admitted` | `select_expression_not_admitted` |
| `sqlite_relation_shape_not_admitted` | `query_shape_not_admitted` |
| `sqlite_source_count_not_admitted` | `source_count_not_admitted` |
| `sqlite_table_name_mismatch` | `contract_relation_mismatch` |
| `sqlite_window_not_admitted` | `window_not_admitted` |
| `sqlite_window_sum_frame_not_admitted` | `window_sum_frame_not_admitted` |
| `static_source_unavailable` | `source_evidence_missing` |
| `stddev_argument_outside_reviewed_int_domain` | `stddev_argument_type_not_admitted` |
| `stddev_int_not_admitted_on_target` | `stddev_int_not_admitted` |
| `string_agg_argument_requires_postgres_text` | `string_agg_argument_not_admitted` |
| `substring_index_outside_physical_range` | `substring_index_out_of_range` |
| `sum_argument_outside_reviewed_int_domain` | `sum_argument_type_not_admitted` |
| `sum_avg_result_realization_rule_not_reviewed_in_phase66` | `aggregate_result_not_admitted` |
| `sum_int_aggregate_range_proof_missing` | `sum_range_proof_missing` |
| `table_function_not_admitted_on_target` | `table_function_not_admitted` |
| `target_evidence_scope_conflict` | `target_profile_conflict` |
| `target_release_not_reviewed` | `target_release_mismatch` |
| `text_comparison_domain_conflict` | `text_collation_conflict` |
| `text_length_outside_physical_range` | `text_length_out_of_range` |
| `typed_null_sign_not_admitted` | `null_sign_not_admitted` |
| `unary_not_requires_bool_operand` | `not_operand_type_mismatch` |
| `unary_result_outside_physical_range` | `unary_result_out_of_range` |
| `unary_result_representation` | `unary_result_unrepresentable` |
| `unary_sign_requires_int_operand` | `sign_operand_type_mismatch` |
| `unnest_child_leaf_not_admitted` | `unnest_child_type_not_admitted` |
| `unnest_not_admitted_on_target` | `unnest_not_admitted` |
| `validated_decimal_parameters_missing` | `decimal_parameters_missing` |
| `values_cell_representation` | `values_cell_unrepresentable` |
| `variance_argument_outside_reviewed_int_domain` | `variance_argument_type_not_admitted` |
| `variance_int_not_admitted_on_target` | `variance_int_not_admitted` |
| `window` | `window_evidence_missing` |
| `window_aggregate_approved_non_support_on_mysql` | `window_aggregate_not_admitted` |
| `window_argument_role_not_realized_yet` | `window_argument_not_admitted` |
| `window_argument_signature_not_admitted` | `window_signature_not_admitted` |
| `window_bucket_static_evidence_missing` | `window_bucket_static_value_missing` |
| `window_count_parameter_evidence_missing` | `window_count_parameter_missing` |
| `window_default_integer_out_of_signed64_range` | `window_default_out_of_range` |
| `window_default_literal_kind_not_realized_yet` | `window_default_not_admitted` |
| `window_default_static_evidence_missing` | `window_default_static_value_missing` |
| `window_frame_bound_evidence_missing` | `window_frame_bound_missing` |
| `window_frame_exclusion_approved_non_support_on_mysql` | `window_frame_exclusion_not_admitted` |
| `window_frame_exclusion_approved_non_support_on_postgres` | `window_frame_exclusion_not_admitted` |
| `window_frame_groups_approved_non_support_on_mysql` | `window_frame_groups_not_admitted` |
| `window_frame_groups_approved_non_support_on_postgres` | `window_frame_groups_not_admitted` |
| `window_frame_offset_evidence_missing` | `window_frame_offset_missing` |
| `window_frame_offset_out_of_signed64_range` | `window_frame_offset_out_of_range` |
| `window_frame_range_approved_non_support_on_mysql` | `window_frame_range_not_admitted` |
| `window_frame_range_approved_non_support_on_postgres` | `window_frame_range_not_admitted` |
| `window_frame_rows_approved_non_support_on_mysql` | `window_frame_rows_not_admitted` |
| `window_frame_rows_approved_non_support_on_postgres` | `window_frame_rows_not_admitted` |
| `window_frame_unit_not_promised_in_phase66` | `window_frame_unit_not_admitted` |
| `window_from_last_approved_non_support_in_phase66` | `window_from_last_not_admitted` |
| `window_function_not_promised_in_phase66` | `window_function_not_admitted` |
| `window_ignore_nulls_approved_non_support_in_phase66` | `window_ignore_nulls_not_admitted` |
| `window_offset_static_evidence_missing` | `window_offset_static_value_missing` |
| `window_order_comparison_domain_unsupported` | `window_order_key_not_admitted` |
| `window_order_direction_evidence_missing` | `window_order_direction_missing` |
| `window_parameter_value_kind_not_realized_yet` | `window_parameter_not_admitted` |
| `window_partition_comparison_domain_unsupported` | `window_partition_key_not_admitted` |
| `window_policy_evidence_missing` | `window_policy_missing` |
| `window_position_static_evidence_missing` | `window_position_static_value_missing` |
| `window_range_arithmetic_evidence_missing` | `window_range_arithmetic_proof_missing` |
| `window_range_boundary_out_of_signed64_range` | `window_range_boundary_out_of_range` |
| `window_range_key_domain_out_of_storage_range` | `window_range_key_out_of_range` |
| `window_result_anchor_missing` | `window_key_missing` |
| `window_result_logical_type_evidence_missing` | `window_result_type_missing` |
| `window_value_argument_evidence_missing` | `window_value_argument_type_missing` |
| `window_value_domain_out_of_storage_range` | `window_value_out_of_range` |
| `window_value_outside_pre_window_input` | `window_value_not_admitted` |
| `zero_column_stage_not_admitted_on_target` | `stage_columns_missing` |
| `zero_physical_source_not_admitted_on_target` | `physical_source_missing` |

### Refuse an aggregate inside a composition that a JOIN may repeat

A single file checked the fan-out rule only for a SELECT item that is an
aggregate itself. An aggregate that a scalar composition wraps, such as
`coalesce(sum(x), 0)`, `sum(x) % 3` or `sum(x) * 100 / count()`, escaped it,
and the SQL summed every row the JOIN repeated. Over two `ord` rows with
`cid` 10 and 20, where two `cust` rows match the first, this query returned
40 on PostgreSQL 18.6 and MySQL 8.4.12, where each `ord` row read once
gives 30:

```pietto
query q:
    from ord
    left join cust on ord.id == cust.rid
    select:
        a0 = coalesce(sum(ord.cid), 0)
```

Each aggregate inside a composition now passes or fails the rule as it would
alone, and a failure is PIE-S2381 at that aggregate with the message of the
plain aggregate, such as `sum(ord.cid)` alone. `count()`, `min`, `max` and
`count_distinct` stay exempt there. This is a correctness repair: a program
that `emit-sql` wrote before may now fail `check`, also where the rule's
proof falls short and the result was right, as for the plain aggregate. In a
generated corpus of 40,952 single-file relations, 20 right programs are newly
refused. Projects refuse them too, with PIE-S2333, and in a single file their
plain aggregates were already refused.

A program that `check` already refused may now also report PIE-S2381 at such
an aggregate, beside the other errors of its relation, as the plain aggregate
does: for example beside the PIE-S2312 of a mixed projection, as a project
reports it there, or the PIE-S2310 of a composition that reads a field
outside the GROUP BY.

The rule no longer checks `first` and `last`, which a single file refuses
over any JOIN rows: alone or inside a composition, such a call is PIE-S2334
`first over JOIN rows is not available yet` or, with an error inside it,
that error alone (`first("x", order by k)` was PIE-S2315 and PIE-S2381).
Before, a plain `first` or `last` over JOIN rows that may repeat its rows
reported PIE-S2381, whose remedy of matching a key in `on` could not admit
it. The hint of that PIE-S2334 now names a route that works in files and
projects: number the rows with `rn = row_number() window(partition by ...
order by ...)`, in an order that ends in fields that are unique in each
group, and keep those with `rn == 1` in another query. It named a
second query that groups the joined rows, which PIE-S2104 then refused, since
no `unique(...)` key proves the order over a query.

Projects already refused an aggregate inside a composition that a JOIN may
repeat, with PIE-S2333. They now give no fan-out remedy for a `first` or
`last` that is itself a select item either: PIE-S2334 stands without the
PIE-S2333 beside it, and a mixed projection reports PIE-S2312 without a
PIE-S2381 at such a call.

### A refused form is named by its clause, at its place

Where a PostgreSQL or MySQL project statement with a JOIN refuses a form of
expression, `emit-sql`, `compile_sql`, `compile_all_sql` and `compile_query`
give one PIE-B1003 blocker, at the first such form of the source, and its detail
word names the clause: `join_on_expression_not_admitted` for the `on` of a JOIN
and for a `where any(...)` before one. No current query is refused with it.

The whole `on` was reported before, as `match_condition_not_in_row_domain`,
beside blockers of the SELECT items and of the JOIN that only followed from it.

- An admitted form of the `on`, such as `lhs.key + 1 > 2`, was reported beside a
  refused form. It is not reported now, so the words of a refused operator in an
  `on`, `match_binary_operator_not_admitted` and
  `match_comparison_operator_not_admitted`, have no successor of their own.
- `join_where_predicate_not_admitted`, `where_predicate_not_admitted`,
  `joined_let_expression_not_admitted`, `let_expression_not_admitted` and
  `qualify_predicate_not_admitted` name a refused form in those clauses, and
  `group_test_not_admitted` also names one in a `having`. No current query is
  refused at these places: they take the forms, but for a `having`, where `check`
  refuses every form but a chain with a strict comparison, such as `1 < n < 3`
  (PIE-S2327).
- `aggregate_function_not_admitted` and `aggregate_result_not_admitted`, such as
  for `string_agg` on MySQL, are located at the aggregate call, no longer at the
  whole SELECT item.
- `join_shape_not_admitted`, `query_clause_not_admitted`,
  `set_operand_not_admitted` and `query_shape_not_admitted` had no location on
  PostgreSQL and MySQL. They are located at the JOIN, at the clause and at the
  declaration. They now say only that no single form is the cause.

This changes no SQL. The subject's
`reference` of such a blocker is the refused expression, no longer the JOIN.

### A save on MySQL whose last batch is refused is no longer a complete capture

When the last batch of a result failed its checks on `mysql_rows`, for example on a NULL in a field declared
without `| None`, `save()` ended `FAILED`, but the workspace had recorded the end of the source. `inspect_job`
then showed no hole and an `observed_end` equal to the frontier, and `open_saved_read` and `verified_export` with
the scope `complete_capture` returned the batches before it as the whole result, with the rows of the refused batch
missing. The route now records the end of the source once the last batch passed its checks, as the PostgreSQL routes
do, and both calls refuse such a generation. `execute()` returned the same rows and the same error before and now;
its `outcome.source` is `INCOMPLETE` and no longer `EOF` for such a failure. A generation that an earlier release saved
keeps its record: check that the save ended `COMPLETED`.

### Run-time detail words follow one scheme

Every `failure.detail` of the execution API, saved results, relay, jobs and R2 is now a word of the
[Detail words](spec/diagnostics.md#detail-words) table, `<subject>_<problem>` in lowercase, or
`internal_<label>` for a check that has no word of its own, most of them checks of Pietto's own records. A
detail with parameters keeps them after the word, each after a colon: `slot_value_mismatch:3:Int`. The table
gives each word's codes, its meaning, where the value or setting is that it names, and the way past it.

- Codes, reasons, categories, JSON shapes and SQL are unchanged. A program that matches `failure.detail` must
  match the new word; the former words have no alias. Where one former word named two causes, the code or the
  cause now chooses the word.
- The DuckDB Arrow route no longer gives one word to a source of the wrong columns or types, a NULL in a
  `NOT NULL` column, a value outside its domain and a repeated key: each has its own. The SQLite file route
  gives a NULL in such a column its own word as well.
- A query of another database than the route's is `route_dialect_mismatch`, and a server of another version
  `server_version_mismatch` on each server route.
- An attempt that Pietto ends at its deadline is `deadline_limit_exceeded`, on `mysql_rows` also when the reader
  asks for the next batch after it. A statement that the driver or the server ends there has no detail
  (`None`; on `sqlite_file` `engine_call_failed` with SQLite's number), and a failure past the deadline keeps
  the word of its own cause, such as `finalization_failed`.
- `load_bundle` names what is wrong with the bytes of a bundle by the `bundle_*` words
  that the note on query bundles in this release lists.
- `postgres_adbc` now returns a number of more than 256 characters that the column's declaration admits, such as
  `1.00` written with 300 zeros, as `postgres_rows` does. `0.2.7` refused each one with `EXECUTION_CARRIER`.
- Any other former word that the table below does not list is now `internal_` and that word in lowercase, without the
  first of these beginnings that it has: `PUBLIC_`, `POSTGRES_ADBC_`, `POSTGRES_`, `MYSQL_`, `DUCKDB_ARROW_`,
  `DUCKDB_`, `SQLITE_`, `EXECUTION_`. In the rest, `R2` is written `recovery`, `REALIZATION` `lowering` and
  `UNSUPPORTED` `not_admitted`. So `JOB_UNKNOWN` is `internal_job_unknown`, `MYSQL_VIEW_SYNTAX`
  `internal_view_syntax` and `PUBLIC_R2_LIVE_QUERY` `internal_recovery_live_query`.

| `detail` before | `detail` now |
| --- | --- |
| `ACCEPTANCE_BOUND` | `seconds_out_of_range`; `batch_rows_out_of_range` for `batch_rows` |
| `ACCEPTANCE_PURPOSE` | `purpose_not_admitted` |
| `ARROW_DEPENDENCY_MISSING` | `pyarrow_missing` |
| `ARROW_DEPENDENCY_VERSION` | `pyarrow_version_mismatch` |
| `BINDING_INVALID` | `slot_value_out_of_range` |
| `BINDING_PARAMETER:<ordinal>:<tag>` | `parameter_value_mismatch:<ordinal>:<tag>` |
| `BINDING_PARAMETERS` | `parameter_names_mismatch` |
| `BINDING_SLOTS` | `slot_count_mismatch` |
| `BINDING_VALUE:<ordinal>:<tag>` | `slot_value_mismatch:<ordinal>:<tag>` |
| `BINDING_VECTOR` | `saved_binding_mismatch`; `saved_binding_limit_exceeded` for values of more than 4 MiB |
| `COLLECTION_ENTRY` | `relay_collection_not_admitted` |
| `COLLECTION_LEAF` | `collection_child_not_admitted` |
| `COLLECTION_ROUTE` | `collection_route_not_admitted` |
| `COMPILED_CODE_ORIGIN` | `code_origin_unproven` |
| `COMPILED_COMPATIBILITY` | `code_identity_mismatch`; from `load_bundle` `bundle_compatibility_mismatch` or `bundle_producer_mismatch` |
| `COMPILED_CONTENT_PIN` | `bundle_pin_mismatch` |
| `COMPILED_EXECUTION_ROUTE` | `query_route_mismatch` |
| `COMPILED_FRESH_PROFILE_REQUIRED` | `fresh_profile_missing` |
| `DUCKDB_ARROW_CAPTURE_COPY` | `capture_copy_failed` |
| `DUCKDB_ARROW_CAPTURE_LIMIT` | `capture_limit_exceeded` |
| `DUCKDB_ARROW_SCHEMA` | `source_schema_mismatch`; `source_null_found` for a NULL, `source_value_out_of_range` for a value outside its domain, `source_key_duplicate` for a repeated key |
| `DUCKDB_BUNDLE_ENTRY` | `bundle_dialect_not_admitted` |
| `DUCKDB_DRIVER_PROFILE` | `driver_profile_mismatch` |
| `DUCKDB_FLOAT_OVERFLOW` | `float_overflow` |
| `DUCKDB_FLOAT_UNDERFLOW` | `float_underflow` |
| `DUCKDB_RESULT_CHECK` | `result_value_mismatch` |
| `DUCKDB_SESSION_CONTEXT` | `session_setting_mismatch` |
| `EXECUTION_ACCESS` | `access_not_admitted` |
| `EXECUTION_ACCESS_PROFILE` | `access_profile_not_admitted` |
| `EXECUTION_AMBIENT_CONNECTION_PROFILE` | `ambient_connection_profile_conflict` |
| `EXECUTION_ARTIFACT` | `query_artifact_mismatch` |
| `EXECUTION_CANCELED` | `deadline_limit_exceeded` with `PIE-R3001`, else `internal_canceled` |
| `EXECUTION_CARRIER` | `internal_carrier`; `result_value_out_of_range` for NaN, an infinity or a number of more than 256 characters that the column's declaration does not admit, in a numeric column on `postgres_adbc` |
| `EXECUTION_CONNECTION` | `session_connection_mismatch` |
| `EXECUTION_CONTEXT` | `session_context_mismatch` |
| `EXECUTION_DEADLINE` | `deadline_limit_exceeded` |
| `EXECUTION_DEPENDENCY_MISSING` | `dependency_missing` |
| `EXECUTION_FINALIZATION` | `finalization_failed` |
| `EXECUTION_ISOLATION` | `isolation_not_admitted` |
| `EXECUTION_LIMITS` | `limits_not_admitted` |
| `EXECUTION_METADATA` | `result_metadata_mismatch` |
| `EXECUTION_NULL_DEVICE` | `null_device_missing` |
| `EXECUTION_REQUEST` | `request_not_admitted` |
| `EXECUTION_RESOURCE_LIMIT` | `resource_limit_exceeded`; `batch_limit_exceeded` for `batch_bytes` on `duckdb_arrow` and `sqlite_file`, `collection_limit_exceeded` for the child rows of a collection |
| `EXECUTION_REUSE` | `handle_reuse_not_admitted` |
| `EXECUTION_TARGET_VERSION` | `server_version_mismatch` |
| `GUARD_RESOURCE_LIMIT` | `guard_resource_limit_exceeded` |
| `INTEROP_CLOSED` | `closed_batch_not_admitted` |
| `IPC_FRAME` | `ipc_frame_mismatch` |
| `JOB_COMPATIBILITY` | `job_code_mismatch` |
| `LIMIT` | `result_width_limit_exceeded` with `PIE-R1004`, else `batch_limit_exceeded` |
| `MEANING_OUTPUT` | `parameter_output_not_admitted` |
| `MEANING_UNAVAILABLE` | `field_meaning_missing` |
| `MYSQL_AUTHENTICATION_PROFILE` | `account_authentication_not_admitted` |
| `MYSQL_DEPLOYMENT_PREMISE_REQUIRED` | `premise_missing` |
| `MYSQL_DEPLOYMENT_PREMISE_SCOPE` | `premise_scope_mismatch` |
| `MYSQL_NATIVE_CONTEXT` | `session_context_mismatch`; `server_version_mismatch` for the server's version, `session_account_mismatch` for `account` and `roles` |
| `MYSQL_SOURCE_ENGINE` | `source_engine_not_admitted` |
| `MYSQL_SOURCE_METADATA_REQUIRED` | `source_catalog_missing` |
| `MYSQL_SOURCE_READ_TIME_GENERATED` | `source_generated_column_not_admitted` |
| `MYSQL_SOURCE_TEMPORAL_UUID_QUALIFICATION` | `source_temporal_storage_mismatch` |
| `MYSQL_SOURCE_UNIQUE` | `source_key_duplicate` |
| `MYSQL_TABLE_FUNCTION_ROUTE` | `table_function_not_admitted` |
| `MYSQL_TRANSACTION_LIFETIME` | `deadline_limit_exceeded` when the deadline ended the session, else `internal_transaction_lifetime` |
| `MYSQL_VIEW_DEFINITION_SIZE` | `view_definition_limit_exceeded` |
| `MYSQL_VIEW_DEPENDENCY_CYCLE` | `view_cycle_found` |
| `MYSQL_VIEW_EDGE_LIMIT` | `view_edge_limit_exceeded` |
| `MYSQL_VIEW_LEXICAL_CONTEXT` | `view_lexical_context_mismatch`; `session_context_mismatch` for a server with `sql_quote_show_create` off |
| `MYSQL_VIEW_NESTING` | `view_nesting_limit_exceeded` |
| `MYSQL_VIEW_OBJECT_LIMIT` | `view_object_limit_exceeded` |
| `MYSQL_VIEW_RESOURCE_LIMIT` | `view_resource_limit_exceeded` |
| `MYSQL_VIEW_SECURITY_LIMIT` | `view_security_limit_exceeded` |
| `MYSQL_VIEW_TOKEN_LIMIT` | `view_token_limit_exceeded` |
| `MYSQL_VIEW_UNQUALIFIED_CALL` | `view_call_not_admitted` |
| `MYSQL_ZERO_SOURCE_ROUTE` | `physical_source_missing` |
| `NULL` | `result_null_found` |
| `PACKAGE_ROOT_ENTRY` | `package_root_query_not_admitted` |
| `POSTGRES_ADBC_CONNECTION_IDENTITY` | `session_connection_mismatch` |
| `POSTGRES_ADBC_DEPLOYMENT_PREMISE_REQUIRED` | `premise_missing` |
| `POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE` | `premise_scope_mismatch` |
| `POSTGRES_ADBC_DRIVER_LIBRARY` | `driver_library_mismatch` |
| `POSTGRES_ADBC_DRIVER_PROFILE` | `driver_profile_mismatch` |
| `POSTGRES_ADBC_INITIAL_TRANSACTION` | `transaction_status_mismatch` |
| `POSTGRES_ADBC_NATIVE_CONTEXT` | `session_context_mismatch`; `server_version_mismatch` for the server's version |
| `POSTGRES_ADBC_TRANSACTION_CHANGED` | `transaction_mismatch` |
| `POSTGRES_ADBC_TRANSACTION_STATUS` | `transaction_status_mismatch` |
| `POSTGRES_ADBC_TRANSACTION_UNESTABLISHED` | `transaction_missing` |
| `POSTGRES_DEPLOYMENT_PREMISE_REQUIRED` | `premise_missing` |
| `POSTGRES_DEPLOYMENT_PREMISE_SCOPE` | `premise_scope_mismatch` |
| `POSTGRES_SOURCE_CALLABLE_NOT_QUALIFIED` | `view_call_not_admitted` |
| `POSTGRES_SOURCE_CATALOG_REQUIRED` | `source_catalog_missing` |
| `POSTGRES_SOURCE_COLLATION_NOT_QUALIFIED` | `source_collation_not_admitted` |
| `POSTGRES_SOURCE_CONTEXT_REQUIRED` | `source_context_missing` |
| `POSTGRES_SOURCE_CYCLE_OR_DEPTH` | `view_cycle_found` |
| `POSTGRES_SOURCE_ENCODING` | `source_encoding_mismatch` |
| `POSTGRES_SOURCE_NATIVE_CONTEXT` | `session_context_mismatch` |
| `POSTGRES_SOURCE_NODE_NOT_QUALIFIED` | `view_expression_not_admitted` |
| `POSTGRES_SOURCE_NOT_QUALIFIED` | `source_relation_not_admitted` |
| `POSTGRES_SOURCE_PREMISE_REQUIRED` | `source_premise_missing` |
| `POSTGRES_SOURCE_PROFILE_REQUIRED` | `source_profile_missing` |
| `POSTGRES_SOURCE_RESOURCE_LIMIT` | `source_resource_limit_exceeded`; `collection_limit_exceeded` for a bound of a collection |
| `POSTGRES_SOURCE_RLS_NOT_QUALIFIED` | `source_row_security_not_admitted` |
| `POSTGRES_SOURCE_TEMPORAL_UUID_QUALIFICATION` | `source_temporal_storage_mismatch` |
| `POSTGRES_SOURCE_TYPE_IO_NOT_QUALIFIED` | `source_type_io_not_admitted` |
| `POSTGRES_SOURCE_TYPE_NOT_QUALIFIED` | `source_type_not_admitted` |
| `POSTGRES_SOURCE_UNIQUE` | `source_key_duplicate` |
| `POSTGRES_TRANSACTION_CHANGED` | `transaction_mismatch` |
| `POSTGRES_TRANSACTION_NOT_ESTABLISHED` | `transaction_missing` |
| `POSTGRES_TRANSACTION_STATUS` | `transaction_status_mismatch` |
| `PREMISE_VERIFY_KEYS` | `premise_verify_not_admitted` |
| `PUBLIC_ACCESS_REQUIRED` | `access_missing` |
| `PUBLIC_ACCESS_TYPE` | `access_type_mismatch` |
| `PUBLIC_BATCH_CLOSED` | `closed_batch_not_admitted` |
| `PUBLIC_BUNDLE_CODE_IDENTITY` | `accepted_compatibility_mismatch` |
| `PUBLIC_BUNDLE_SIZE` | `bundle_size_out_of_range` |
| `PUBLIC_CHECKPOINT` | `checkpoint_type_mismatch` |
| `PUBLIC_CHECKPOINT_REQUIRED` | `checkpoint_missing` |
| `PUBLIC_CLOSING_REQUIRED` | `closing_missing` |
| `PUBLIC_COMPATIBILITY` | `compatibility_type_mismatch` |
| `PUBLIC_COMPILE_ARGUMENT` | `compile_argument_missing` with `PIE-R1001`, else `compile_argument_mismatch` |
| `PUBLIC_CONSUMER` | `consumer_type_mismatch` |
| `PUBLIC_GENERATION` | `generation_type_mismatch` |
| `PUBLIC_GENERATION_REQUIRED` | `generation_missing` |
| `PUBLIC_GENERATION_TYPE` | `generation_type_mismatch` |
| `PUBLIC_ISOLATION_REQUIRED` | `isolation_missing` |
| `PUBLIC_JOB` | `job_type_mismatch` |
| `PUBLIC_JOB_REQUIRED` | `job_missing` |
| `PUBLIC_JOB_TYPE` | `job_type_mismatch` |
| `PUBLIC_LIMITS_REQUIRED` | `limits_missing` |
| `PUBLIC_LIMITS_TYPE` | `limits_type_mismatch` |
| `PUBLIC_OPERATION` | `operation_type_mismatch` |
| `PUBLIC_OPERATION_DISTINCT` | `operation_duplicate` |
| `PUBLIC_OPERATION_IDENTITY` | `operation_identity_mismatch` |
| `PUBLIC_OPERATION_REQUIRED` | `operation_missing` |
| `PUBLIC_OPERATION_TYPE` | `operation_type_mismatch` |
| `PUBLIC_PARAMETERS_TYPE` | `parameters_type_mismatch` |
| `PUBLIC_PAYLOAD_REQUIRED` | `payload_missing` |
| `PUBLIC_PAYLOAD_TYPE` | `payload_type_mismatch` |
| `PUBLIC_PREMISE_REQUIRED` | `premise_missing` |
| `PUBLIC_PREMISE_TYPE` | `premise_type_mismatch` |
| `PUBLIC_PUBLICATION_ARGUMENT` | `publication_argument_mismatch` |
| `PUBLIC_PURPOSE_REQUIRED` | `purpose_missing` |
| `PUBLIC_QUERY_REQUIRED` | `query_missing` |
| `PUBLIC_QUERY_TYPE` | `query_type_mismatch` |
| `PUBLIC_R2_COLLECTION` | `recovery_collection_not_admitted` |
| `PUBLIC_R2_COMPUTED_GROUP_KEY` | `recovery_group_key_not_admitted` |
| `PUBLIC_R2_PAIRED_FORM` | `recovery_paired_form_not_admitted` |
| `PUBLIC_R2_SOURCE_CLOSURE` | `recovery_source_closure_mismatch` |
| `PUBLIC_R2_SOURCE_ORDER` | `recovery_source_order_mismatch` |
| `PUBLIC_R2_STATEMENT_SNAPSHOT` | `recovery_statement_time_not_admitted` |
| `PUBLIC_R2_TABLE_FUNCTION_COORDINATE_BASIS` | `recovery_table_function_not_admitted` |
| `PUBLIC_R2_TRUST` | `recovery_trust_mismatch` |
| `PUBLIC_R2_UNQUALIFIED_FORM` | `recovery_form_not_admitted`; `recovery_order_key_not_admitted` for a value computed only to order by it |
| `PUBLIC_R2_VALUES_COORDINATE_BASIS` | `recovery_values_not_admitted` |
| `PUBLIC_REGISTER_OPERATION` | `register_operation_mismatch` |
| `PUBLIC_ROUTE_REQUIRED` | `route_missing` |
| `PUBLIC_ROUTE_TYPE` | `route_type_mismatch` |
| `PUBLIC_ROUTE_UNAVAILABLE` | `route_not_admitted`; `route_dialect_mismatch` for a query of another database than the route's |
| `PUBLIC_SAVED_BATCH` | `saved_batch_mismatch` |
| `PUBLIC_SECONDS_REQUIRED` | `seconds_missing` |
| `PUBLIC_TRUST_INPUT_REQUIRED` | `trust_input_missing` |
| `PUBLIC_TRUST_INPUT_TYPE` | `trust_input_type_mismatch` |
| `PUBLIC_VALUES_REQUIRED` | `values_missing` |
| `PUBLIC_VALUES_TYPE` | `values_type_mismatch` |
| `PUBLIC_WORKSPACE_BUDGET` | `workspace_budget_missing` with `PIE-R1001`, else `workspace_budget_mismatch` |
| `PUBLIC_WORKSPACE_IDENTITY` | `workspace_identity_missing` with `PIE-R1001`, else `workspace_identity_mismatch` |
| `PUBLIC_WORKSPACE_REFERENCE` | `workspace_reference_mismatch` |
| `PUBLIC_WORKSPACE_ROOT` | `workspace_root_missing` with `PIE-R1001`, else `workspace_root_mismatch` |
| `REFERENCE_SINK_BUDGET` | `sink_budget_missing` with `PIE-R1001`, else `sink_budget_mismatch` |
| `REFERENCE_SINK_BUSY` | `busy_seconds_type_mismatch` |
| `REFERENCE_SINK_EPOCH` | `sink_epoch_missing` with `PIE-R1001`, else `sink_epoch_mismatch` |
| `REFERENCE_SINK_IDENTITY` | `sink_identity_missing` with `PIE-R1001`, else `sink_identity_mismatch` |
| `REFERENCE_SINK_NAMESPACE` | `sink_namespace_missing` with `PIE-R1001`, else `sink_namespace_mismatch` |
| `REFERENCE_SINK_RETENTION` | `sink_retention_missing` with `PIE-R1001`, else `sink_retention_mismatch` |
| `REFERENCE_SINK_ROOT` | `sink_root_missing` with `PIE-R1001`, else `sink_root_mismatch` |
| `REFINEMENT_COMPARISON_DOMAIN` | `refinement_comparison_not_admitted` |
| `REFINEMENT_EXPRESSION_BLOCK_READ` | `refinement_relation_read_not_admitted` |
| `REFINEMENT_LATERAL_JOIN` | `refinement_lateral_join_not_admitted` |
| `REFINEMENT_NATIVE_SQL` | `refinement_sql_not_admitted` |
| `REFINEMENT_RESOURCE_LIMIT` | `refinement_resource_limit_exceeded` |
| `SINK_BUDGET` | `sink_budget_limit_exceeded` |
| `SINK_CONTRACT` | `sink_contract_mismatch` |
| `SINK_IDENTITY` | `sink_identity_mismatch` |
| `SINK_IN_PROCESS` | `sink_open_conflict` |
| `SINK_SETTINGS` | `sink_settings_mismatch` |
| `SQLITE_BUILD` | `engine_build_mismatch` |
| `SQLITE_BUNDLE_ENTRY` | `bundle_dialect_not_admitted` |
| `SQLITE_ERRORCODE_<n>` | `engine_call_failed:<n>` |
| `SQLITE_FILE_ENCODING` | `file_encoding_mismatch` |
| `SQLITE_FILE_IN_PROCESS` | `file_open_conflict` |
| `SQLITE_FILE_LIMIT` | `file_size_limit_exceeded` |
| `SQLITE_FILE_TYPE` | `file_type_mismatch` |
| `SQLITE_INTEGER_OVERFLOW` | `int_overflow` |
| `SQLITE_RESULT_CHECK` | `result_value_mismatch` |
| `SQLITE_SESSION_CONTEXT` | `session_setting_mismatch` |
| `SQLITE_SOURCE_COLUMNS` | `source_columns_mismatch` |
| `SQLITE_SOURCE_INTEGRITY` | `source_integrity_failed` |
| `SQLITE_SOURCE_LIMIT` | `source_row_limit_exceeded` |
| `SQLITE_SOURCE_OBJECT` | `source_object_mismatch` |
| `SQLITE_SOURCE_UNIQUE` | `source_key_duplicate` |
| `SQLITE_SOURCE_VALUES` | `source_value_out_of_range`; `source_null_found` for a NULL |
| `VALUE_DOMAIN` | `result_value_out_of_range` |
| `WORKSPACE_BUSY_BOUND` | `busy_seconds_out_of_range` |
| `WORKSPACE_IN_PROCESS` | `workspace_open_conflict` |
| `WORKSPACE_PROFILE_PLATFORM` | `workspace_platform_mismatch` |
| `WORKSPACE_PROFILE_SQLITE` | `workspace_engine_mismatch` |

### Compile a project from its sources in memory

The compiler can now build a `schema_version = 2` project from module texts
in memory, with no directory, configuration or file. A test compiles both
ways every multi-module fixture that emits: a statement and its facts
depend only on the query's own module, the modules its imports reach, the
parts of the emission contract it reads, the target and the literal policy.
When a project emits a statement, another module, a comment or the layout
does not change that statement, though each can still decide whether the
project emits it. `export_bundle` and `load_bundle` compile a bundle's modules
with it; no other command or Python function does, and no output changes.

### A `Decimal` compares with a `def`'s number on DuckDB

On the DuckDB target, a `Decimal` field compares with a number written with
a dot in the body of a `def` or a `relationship`. Emission refused it before
with PIE-B1003, `filter_predicate_not_admitted` in a `where` or
`select_expression_not_admitted` in the condition of a selected value:

```pietto
def cheap(cost: Decimal) -> Bool:
    return cost < 0.50

table low:
    from orders
    where cheap(cost)
    select:
        id
```

The SQL holds the digits as written, `CAST('0.50' AS DECIMAL(2,2))`, as it
does for the same comparison written in the `where`. Such a number is still a
`Float`, and SQL that Pietto emitted before does not change.

### Pin the optimizer switches that a MySQL query's rows depend on

MySQL 8.4.12 gives wrong rows, with no error, for some of Pietto's SQL when the
session or the server has turned one of two optimizer switches off. With
`derived_merge=off` a statement that reads a relation twice lost rows (56,431
instead of 76,286 on one large set); with `firstmatch=off` a `NOT EXISTS`
condition kept wrong ones.

Every MySQL query now sets both, MySQL's defaults, for itself alone:

```sql
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ ...
```

That covers `emit-sql` in projects and single files, `compile_sql`,
`compile_all_sql`, `compile_query`, bundles, and the statements, guards and key
checks of `mysql_rows`; a key check keeps its `MAX_EXECUTION_TIME` in the same
hint. **The text of every MySQL query changes**, its rows at a default session
do not. Where another entry of this release says that a MySQL statement keeps
its SQL or its bytes, it means apart from this hint. A bundle or saved
job of a MySQL query from an earlier build does not load under this one, as for
any new build; compile the query again. The hint needs no privilege and changes
no plan at a default session: 1,063 measured statements took 1.00 to 1.03 times
as long in the median and 1.84 times at most. In some statements the hint also turns
off a switch that does change the plan: `hash_set_operations` in one with an
INTERSECT or EXCEPT ([what it costs](language.md#mysql-set-memory)), and
`index_merge_intersection` in one that MySQL may plan again for each row
([which these are](language.md#mysql-index-intersections)).

MySQL discards the hint, without a warning, from the body of a view that it
stores. Where a session turns one of the two switches off, write the same hint
in the statement that reads a view made from Pietto's SQL.

The offline [review tools](../tools/pietto-review/README.md) accept the hint
that Pietto writes into a MySQL query, byte for byte, and still refuse any other.

In project JSON the hint is one more `syntax` range, of role `statement_hint`,
right after the statement's own `SELECT`. Details:
[MySQL's optimizer switches](language.md#mysqls-optimizer-switches).

### Column lineage: physical columns, and a check of every project statement

`pietto explain --lineage --project ROOT --emission-contract FILE` names the
physical column of each source field, `{namespace, relation, column}`, as
the emission contract maps it. The contract may be of any target; the command
reads and binds it as emission does, with the same errors, and emits nothing; of
a contract whose `target` cannot be read it reports the errors of `format` and
`target` alone.

- Every leaf of `pietto.lineage.v1`, `uses` included, has the new member
  `physical`: the column, or `null` without a contract or for a field that
  the contract leaves out.
- The text form writes `source.field [namespace.relation.column]`, and the
  OpenLineage form names the input field by its physical column, in the
  namespace of the contract's target family.
- `pietto.compiler.lineage` takes the same file as `emission_contract=None`.
- A premise `row_domain_matches` or `read_only_object` scoped to an expression
  that the statement does not have now also reports, in emission too, that its
  key takes no such scope, as the keys of a statement did.

Project emission now compares each statement's plan with its column lineage
after every other check: the source fields that the plan's own record gives
for each output must be those that the lineage names. A difference is a defect
in Pietto and is BLOCKED with `PIE-B1008` `internal_lineage_mismatch`, on
PostgreSQL, MySQL, DuckDB and SQLite alike. No statement of the conformance
corpus or of the emission tests is refused by it
([column lineage](spec/lineage-v1.md#check-in-project-emission)).

A window over the groups of a JOIN that reads a name which is both an output and a
field of the inputs is an error of `check --project` now, as the entry on MySQL's
`Float` keys says. Give the output another name:

```pietto
query ranked:
    from customers
    left join orders on orders.customer_id == customers.id
    group by customers.id
    select:
        customer = customers.id
        orders_made = count(orders.id)
        place = rank() window(order by orders_made desc)
```

### Draft contracts from schema dumps, dbt, Arrow and Parquet files

`pietto contract draft --from`, new in this release, reads a catalog snapshot,
which someone with access to the database has to take. It also reads files that
state a part of one, each recognized by its content:

- a schema dump of `--dialect`: `pg_dump --schema-only`,
  `mysqldump --no-data --databases`, DuckDB's `EXPORT DATABASE`, SQLite's
  `.schema`, or DDL written by hand in the same words;
- `manifest.json` and `catalog.json` of dbt Core 1.12.8, named together,
  whose `not_null`, `unique` and `relationships` tests become promises;
- for `duckdb`, an Arrow IPC file or stream, or a Parquet file. No PyArrow
  and no extra is needed.

```sh
pg_dump --schema-only shop > schema.sql
pietto contract draft --project . --dialect postgres --from schema.sql \
    --queries reports.sql --emission-contract contract.json --module tables.pietto --write
```

The new `--queries FILE` option limits the new module to the tables and
columns that your SELECT statements read and proposes a relationship for
each join on a key. What an input leaves open is in the review: the columns
of a view, a collation that the database decides, the statements of a dump
that are not read (`ddl_statement_not_admitted`), each dbt test and each
join. A dump of the TPC-H schema drafts the same contract as the snapshot of
its database on all four targets.
See [offline contracts](spec/contract-snapshot-v1.md#other-inputs).

**Compatibility.** These are alpha surfaces. The error kind
`draft_input_not_admitted` refuses a `--from` file that is neither JSON nor a
schema dump. The first line of a drafted module and the notes of a relation
that no input has say "input", since the file may be no snapshot.
A new module's review has one item for the columns of one type that a shape
leaves out, with the columns in `related`. A key whose name is a keyword or
a field of the shape is named after its columns, and columns whose types
Pietto does not compare get no relationship: such a module did not check
before. A module over the parser's limits is refused.
A DuckDB or SQLite constraint that spells a column in another letter case
than the table keeps its key and its relationship.
The wheel links two more crates, `sqlparser` 0.64.0 and `log` 0.4.35.

### A `Float` division fails on a zero divisor on MySQL too

`y / z` of `Float` values now fails its statement on MySQL where PostgreSQL's
fails: for a zero divisor, for which MySQL alone gives NULL, and for a quotient
of a non-zero value that rounds to zero, which MySQL alone gives as `0.0`.
MySQL SQL, in a project and in a single file, writes the quotient under a guard
whose first test raises error 1690 for the rounded quotient and whose second does
for the zero divisor ([`Float` division](language.md#float-division)).
To get `None` instead, test the divisor:

```pietto
shape Sample:
    y: Float
    z: Float

source samples: Sample = mysql.table("samples")

query ratios:
    from samples
    select ratio = y / z if z != 0.0 else None
```

A single-file `Float` `/` that MySQL computes as a DECIMAL, such as
`amount * 1.0 / quantity`, keeps its digits. `Decimal` division is unchanged.
MySQL reads the guard's operands several times and merges relations, so single-file
SQL of a chain of relations that each divide the last one's column is
[too large](language.md#statements-too-large-for-the-server) after seven, or after
four where each step divides twice or rounds, and refused with PIE-B1000.

MySQL projects now emit a `Float` `/` of two finite `DOUBLE` values wherever a
value may stand; they were BLOCKED with PIE-B1003 `float_division_not_admitted`.
An operand that reads a header parameter, a bind-safe `?` or another relation other
than by `scalar r.field` stays refused, since the guard writes each operand again,
as the entry on `Float` arithmetic states. So does one whose
`scalar` reads an `intersect` or `except` without a `Float` through a relation that MySQL
merges, and one that is a `percent_rank` or `cume_dist` result.

A `Float` operation that fails at run time is still `PIE-R3003`, and its
`detail` now names what failed on `postgres_rows`, `postgres_adbc`,
`mysql_rows` and `duckdb_arrow`: `float_division_by_zero`, `float_overflow` or
`float_underflow`. The servers' routes give no word where the statement holds
another operation that can raise the same error, such as an `Int` division on
PostgreSQL, and PostgreSQL gives an overflow and an underflow of a `*` or `/`
one SQLSTATE, so neither has a word there
([errors](execution.md#errors)). On `duckdb_arrow` these words
replace `DUCKDB_FLOAT_OVERFLOW` and `DUCKDB_FLOAT_UNDERFLOW`, and the check's
own message for a zero divisor now shows the test above.

| Surface | Before | Now |
| --- | --- | --- |
| `pietto emit-sql FILE --dialect mysql`, a `Float` `/` | `a / b`, NULL for a zero divisor | a guarded quotient, error 1690 |
| `emit-sql --project`, MySQL, a `Float` `/` | BLOCKED PIE-B1003 | VERIFIED, the guarded quotient |
| `failure.detail` of `duckdb_arrow` | `DUCKDB_FLOAT_OVERFLOW`, `DUCKDB_FLOAT_UNDERFLOW` | `float_overflow`, `float_underflow` |
| `failure.detail` of the PostgreSQL and MySQL routes for a `Float` failure | `None` | a word, where only one failure is possible |
| Project JSON, the R05 evidence of a `Float` `*` | `overflow` | `overflow`, `underflow` |
| Project JSON, the R05 evidence of a PostgreSQL `Float` `/` and `%` | none for `%`, `overflow` for `/` | `division_by_zero` for `%`; `overflow`, `underflow`, `division_by_zero` for `/` |

### Name `varchar`, `char(n)` and MySQL `TEXT` columns in an emission contract

A `Text` field's column had two storages: `pg_text` on PostgreSQL and
`my_varchar` on MySQL. A contract could not name any other text column, and the
standard TPC-H tables have 29 such columns out of 61 on PostgreSQL and 16 on
MySQL. Project `emit-sql`, `pietto.execution`, saved bundles and
`export-cube` now take four more:

| `storage` | Column |
| --- | --- |
| `{"kind": "pg_varchar", "length": n}` | PostgreSQL `varchar(n)`, or `varchar` with `"length": null` |
| `{"kind": "pg_char", "length": n}` | PostgreSQL `char(n)` |
| `{"kind": "my_char", "length": n}` | MySQL `CHAR(n)` |
| `{"kind": "my_text", "length": n}` | MySQL `TINYTEXT` (255), `TEXT` (65535), `MEDIUMTEXT` (16777215) or `LONGTEXT` (4294967295) |

`max_characters` is at most the `length`, and the encoding, collation and
padding are the target's, as for the storages before. A result column over any
of them reports the storage of the target's text values: `pg_text`,
`my_varchar` or `my_utf8mb4_text`. The
[storage table](project-package.md#text-storages) has the details.
`pietto contract draft` and `check` read these columns too.

The value of a `char(n)` column is its text without the trailing spaces, on
both targets:

- PostgreSQL ignores those spaces in `c = 'ab '` and keeps them in a result, so
  the SQL reads the column as `CAST(c AS pg_catalog.text)` everywhere. `where
  c_mktsegment == "BUILDING"` finds the rows that the same SQL by hand finds,
  and the result is `BUILDING` without padding. An index on the column does
  not serve such a read; one on `(c::text)` does. A `varchar` column is read as
  it is and keeps the use of its index. The cast hides the column's type, so
  both routes look it up in the catalog and refuse a `pg_char` field over
  another type with `PIE-R2007` (`source_column_type_mismatch`).
- MySQL gives a `CHAR` value without the spaces. In an index on such a column
  it also looks up `ab ` as `ab`, and `ab c` too in an index on the first three
  characters. Then a range up to one of them loses the rows that hold `ab` and a
  tab, and `SELECT MIN(id) ... WHERE c = 'ab '` gives the `id` of an `ab` row,
  where no row matches (both measured on MySQL 8.4.12). Where a source of the
  statement has a `CHAR` field, Pietto therefore writes `<`, `<=`, `>` and `>=`
  over a cast of each `Text` column, a `VARCHAR` one included, unless the other
  side is a literal whose characters all sort after the space (U+0020), and the
  argument of a filtered `min` or `max` without `group by` inside a `COALESCE`.
  These use no index range; a shape without the `CHAR` column keeps it.

The six new `ranges` roles are the `syntax` roles `char_text_open` and
`char_text_close`, `char_range_open` and `char_range_close`, and
`aggregate_argument_coalesce_open` and `aggregate_argument_coalesce_close`. No
statement over the earlier storages changes.

Compatibility:

- The message of `emission_contract_schema` for an unknown storage kind ends
  with the four new names.
- `postgres_adbc` now checks the type of each `Text` result column as
  `postgres_rows` always did. A `varchar` column declared `pg_text` used to run
  there and is refused with `PIE-R3005` (`result_metadata_mismatch`); name its own
  storage.
- A PostgreSQL `char(n)` column declared `pg_text` is refused on both routes
  with `PIE-R2007` (`source_column_type_mismatch`), also where the query only
  filters on it: `c like "%b"` compared the padded value there and lost rows.
  Declare it `pg_char`.
- The suggestion of a project's `PIE-B1002`
  `contract_storage_mismatch` now says what the contract's field
  takes, with the lengths of the target's `Text` storages. It said that a change
  of the contract does not help.

### `add_months` fails where its result is no Pietto date

`add_months(d, n)` now fails its statement where the result is before
1000-01-01 or after 9999-12-31. `add_months(d, 1)` of 9999-12-15 gave
10000-01-15 on PostgreSQL and in DuckDB, which is no Pietto `Date`, and NULL in
MySQL's own SQL, so that a filter such as `where add_months(due, 1) > limit_on`
kept the row on one database and dropped it on the other. `execute()` reports it
on `postgres_rows`, `postgres_adbc`, `mysql_rows` and `duckdb_arrow` as
`PIE-R3003` with the new `detail` `date_out_of_range`
([errors](execution.md#errors)).

Keep such rows from the call. Where `add_months` stands in `select`, a `where` of
the same relation or an earlier one does that, also where a later `where` or `on`
reads the shifted column. Where the call stands in a `where` itself, put the test
around the comparison, since a second condition is not always tested first: an
`any` or `in` in the same `where` comes last on every target. A row beyond a
`limit` can reach the call too, and does on
DuckDB where the query sorts: put `order by` and `limit` in an earlier table than
the shift. Over a DuckDB source, read `invoices` below through a table: both queries
are refused where they read such a source themselves and have no `let`
(PIE-B1003). The language page
says [which forms hold](language.md#dates-out-of-range).

```pietto
shape Invoice:
    id: Int
    due: Date
    limit_on: Date

source invoices: Invoice = postgres.table("invoices")

query late:
    from invoices
    where (add_months(due, 1) < limit_on) if year(due) < 9999 else False
    select id

query reminders:
    from invoices
    where year(due) < 9999
    select id, again = add_months(due, 1)
```

The SQL holds the check, in a single file, in a project and in either parameter
policy. Every result inside the range is the same as before, NULL for a NULL
argument included. PostgreSQL and MySQL write a table's columns into each read of
them, so the check reads its date once: a chain of tables or `let`s that each
shift the date before grows by one check a step, in its SQL and in its time. On
1,000,000 rows PostgreSQL takes about as long as before and MySQL two to six times as
long. Each call adds 0.6 to 2 microseconds a row on MySQL: 40 tables that each
shift the date before take 4 to 7 s for 100,000 rows there, where they took 0.5 s.

On both a call counts as about 30 expression nodes toward the
[limit of 100,000](language.md#statements-too-large-for-the-server), where it
counted as 2. Only a value that each step's SQL reads more than once comes near it.
With each `let` reading the one before, `let next = add_months(last, 1) if n > 0
else last` is refused from the 12th on, not from the 14th, and `let next =
month(add_months(due, last))` from the 6th on on MySQL, whose check reads the months
five times, and from the 8th on on PostgreSQL, whose check reads them three times;
28 compiled before. In a single file a chain of 191 `let`s that each shift the
date before now exceeds MySQL's thread stack (error 1436), and one of 400 tables
PostgreSQL's `max_stack_depth`.

`add_months` of a `Timestamp` still checks and emits no SQL.

| Surface | Before | Now |
| --- | --- | --- |
| `add_months` past 9999-12-31, PostgreSQL and DuckDB | a later date | the statement fails, `date_out_of_range` |
| `add_months` past 9999-12-31, MySQL | NULL in SQL that you run yourself; on `mysql_rows` `PIE-R3999` with the `detail` `MYSQL_PROTOCOL_STATUS` | the statement fails with error 1690, `date_out_of_range` |
| `add_months` in a `select` with `order by` and `limit`, where only a row beyond the limit leaves the range | the rows | the statement fails on DuckDB, and can on PostgreSQL and MySQL |
| `add_months` before 1000-01-01, every target | an earlier date, and on MySQL as above before the year 0 | the statement fails, `date_out_of_range` |
| An `n` that is no 32-bit number, PostgreSQL and DuckDB | an unnamed conversion error, `failure.detail` `None` | `date_out_of_range` |
| `emit-sql` text of an `add_months`, PostgreSQL, MySQL and DuckDB | the sum alone | the sum with its check |

### `Float` arithmetic, `sum` and `avg` in SQLite projects

SQLite project SQL now has `+`, `-`, `*` and `/` of two `Float` values, a
parameter among them, in `select` and `where`, and `sum` and `avg` of a `Float`
field or of `+`, `-` and `*` of `Float` fields and literals. As a window, both
take a field and the whole partition or a frame from `unbounded preceding` to
`current row`:

```pietto
shape Order:
    id: Int
    region: Text
    price: Float
    rate: Float

source orders: Order = sqlite.table("orders")

query totals(tax: Float):
    from orders
    where price * rate > tax
    group by region
    select:
        region
        paid = sum(price * rate)
        mean = avg(price)
    having paid > 0.0
```

SQLite itself returns an infinity past the finite range, zero for an underflow
and NULL for a zero divisor. The SQL checks each result, and the statement
fails there, as it does on PostgreSQL
([checked `Float` results](spec/sqlite-project-v1.md#checked-float-results)).
`1.0 / x if x != 0.0 else None` never fails with a zero divisor, and neither
does `x != 0.0 and 1.0 / x > 0.5` or `0.5 <= x <= 1.0 / x` as a value. The
parts of a `where` have no fixed order:
`where ok and 1.0 / x > 0.5` can fail on a row that `ok` drops once an index
holds `x`. Put the guard inside the part, as in
`where (1.0 / x > 0.5 if ok else False)`.

On the `sqlite_file` route such a failure is `PIE-R3003` with the detail
`float_overflow`, `float_underflow` or `float_division_by_zero`, the words of
the other routes. Anywhere else SQLite reports
`bad JSON path: 'Pietto Float overflow'`,
`'Pietto Float underflow'` or `'Pietto Float division by zero'`.

SQLite adds with compensated summation, so a sum or an average can differ from
PostgreSQL's in its last bits, or more where values cancel. PostgreSQL also
fails an `avg` where the sum of the squared distances from the mean leaves the
finite range, and SQLite gives the average.

The checks repeat an operand, and each repeat of a parameter, each byte and
each level counts toward the limits of the emission contract. A chain of more
than 80 to 90 additions, or of more than 50 to 60 multiplications, is BLOCKED
with PIE-B1007. `parameters[].reads` of the project JSON lists each repeat.

Still refused: an operation of an `Int` and a `Float` (in `select` and `where`
write `Float(n)`; an aggregate argument takes no conversion, so
`sum(price * qty)` needs a `Float` `qty`), a `Float` `%`, a `Float` `sum` or
`avg` over a moving frame, `stddev`, `variance`, and the `median` and
`quantile` of a `Float`. The suggestions of
`expression_not_admitted`, `aggregate_not_admitted` and
`window_not_admitted` name the new forms.

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql --project`, SQLite, a `Float` `+`, `-`, `*` or `/` | BLOCKED PIE-B1003 `expression_not_admitted` | VERIFIED, checked |
| `emit-sql --project`, SQLite, `sum` or `avg` of a `Float` | BLOCKED PIE-B1003 `aggregate_not_admitted` | VERIFIED, checked |
| The same as a window over a growing frame | BLOCKED PIE-B1003 `window_not_admitted` | VERIFIED, checked |
| Project JSON `ranges` of SQLite SQL | no role `guard` | role `guard` on the text of a check, as in DuckDB SQL |
| `failure.detail` of `sqlite_file` for a `Float` result that is not finite | no such statement | `float_overflow`, `float_underflow` or `float_division_by_zero` |

### Fail on overflow after a double negation on MySQL

MySQL computes `-x` as a `DECIMAL` where it knows `x` as a constant below zero,
such as in `-(-2)`, in `-(1 - 3)`, or in `-z` where another query, or a MySQL
view, writes `z = -2`. A `DECIMAL` does not stop at 64 bits, so
`amount * -(-2)` gave a number beyond `Int`, and a `where` over it kept rows,
where PostgreSQL fails with SQLSTATE 22003. `mysql_rows` refused such a result
with `PIE-R3005`, even when each value fitted.

Pietto now writes these negations for MySQL as a subtraction, which stays a
`BIGINT` and fails with error 1690 (SQLSTATE 22003) on overflow:

```sql
CAST(0 AS SIGNED) - (-2)
```

In a project this is the form of each `Int` negation except of a literal, so
**the MySQL SQL of `-amount` changes too**, to
``(CAST(0 AS SIGNED) - `s0`.`amount`)``, with the same rows. An `order by -x`
key changes in the same way. A single file changes only where the value comes
from no source column; `-amount` keeps its SQL there, also for an `UNSIGNED`
column. In a single file, the negation of a constant that a MySQL view itself
holds is still a `DECIMAL`. `Float` and `Decimal` negations and the other
databases are unchanged.

### Return the right rows on MySQL from a relation with an outer JOIN and another JOIN

MySQL 8.4.12 and 8.4.13 can repeat or lose rows, without an error, of a relation
whose SQL holds an outer JOIN, or a `not any` or `not in` filter, beside another
JOIN when an outer JOIN, a test or a `let` reads that relation. Here one of two
people, of a team other than 3, came twice:

```pietto
table scored:
    from teams
    let top = teams
    left join top on teams.id == 3
    inner join scores on teams.id == scores.id
    select id = teams.id, top_id = top.id

query result:
    from people
    let s = scored
    left join s on s.id == people.team
    select id = people.id, top_id = s.top_id
```

MySQL ran the JOINs of `scored` again for each person and kept a row of the run
before. In projects and single files such a relation now ends in
`LIMIT 18446744073709551615`, so MySQL computes it once. In a single file the
inputs before a `right join` or `full join` of the same relation can have this
shape too; they now come from a derived table `__pietto_chain`. The condition of
a test can have it as well, as in `any(... and not any(...) and any(...))`: its
`not any` is now written `NOT (EXISTS (...) <> 0)`, of which MySQL makes no
antijoin. Other targets, and MySQL statements without the shape, keep their SQL.

In a single file with a relation named `__pietto_full`, the derived table of a
FULL JOIN now takes the next free name, `__pietto_full2`.

A statement can still read such a relation [more than once](language.md#mysql-relations-that-a-statement-reads-twice). Details:
[MySQL relations with an outer JOIN and another JOIN](language.md#mysql-relations-with-an-outer-join-and-another-join).

### Projects emit four more window forms that single files had

| Window | Before | Now |
| --- | --- | --- |
| `count(x)` of a `Text` or `Bool` field, PostgreSQL and MySQL projects | BLOCKED PIE-B1003 `count_argument_type_not_admitted` | `COUNT(x) OVER (...)`, the number of values that are not None |
| A `groups` frame without an offset, MySQL projects | BLOCKED PIE-B1003 `window_frame_groups_not_admitted` | the `RANGE` frame of the same bounds, which holds the same rows |
| `lag`, `lead`, `first_value`, `last_value` and `nth_value` of a `Bool`, MySQL projects | BLOCKED PIE-B1002 `window_bool_result_not_admitted` | emitted, with the storage `my_signed_bool` |
| The same of an `Int` that another table or query computes, MySQL projects | BLOCKED PIE-B1002 `window_int_argument_not_admitted` | emitted, with the storage `my_signed_int` |

```pietto
query order_history:
    from orders
    select:
        id
        notes_so_far = count(note) window(order by id)
        paid_before = lag(paid) window(partition by customer_id order by id)
        same_day = sum(quantity) window(order by day groups current row)
    order by id
```

MySQL still refuses a `groups` frame with an offset such as `1 preceding`,
under the same detail with a new hint, and every `exclude` but `no others`. A
`groups` frame with such an `exclude` now names the exclusion,
`window_frame_exclusion_not_admitted`. On MySQL,
`save_recoverable` and `recover` refuse the new forms, as every form that
opened after `0.1.11`. Details: [Windows](language.md#windows).

### `Date` and `Timestamp` beside text literals in PostgreSQL and MySQL projects

`emit-sql --project` and `compile_query` now emit the comparisons of a `Date` or
a `Timestamp` that single files already emitted. Before, they were refused with
PIE-B1003.

- A `Text` literal beside a `Date` or a `Timestamp` is
  [read as the value it spells](language.md#date-and-timestamp-literals), in
  `==`, `!=`, `<`, `<=`, `>`, `>=`, an inclusive chain, an `in` or `not in` list
  and `same_value`, in every clause that admits the test. For
  `shipped >= "2024-03-01"` the SQL casts the literal to `pg_catalog.date` on
  PostgreSQL and to `DATE` on MySQL.
- `in` and `not in` take a `Date` value, over a list (`shipped in (due, paid)`)
  and over the one column of a relation (`shipped in holidays`).
- The literal writes its value in full: `"2024-03-01"`, or
  `"2024-03-01 12:30:00"` with up to six fractional digits. Any other text stays
  refused, as do a date alone beside a `Timestamp` and a `let` name bound to a
  literal, each with the code it had. The JSON `suggestion` of the three refusals
  `comparison_types_not_admitted`, `between_types_not_admitted` and
  `membership_types_not_admitted` now says how to write the literal, and for
  a literal tested against a relation (`"2024-03-01" in days`) names the
  `where any(...)` that emits.
- A `Date` compares with a `Timestamp` as the midnight that begins it.
- MySQL SQL of a project writes a `Date` beside a `Timestamp` as
  `CAST(... AS DATETIME(6))`: from an index on the `Date`, also one that MySQL
  makes itself on a stored table of a query, it would round a `Timestamp` from
  23:59:59.5 on to the next day and drop the test. Such a test uses no index on
  the `Date` column. Single files, whose SQL had this fault, now write a second
  test: see
  [comparisons of two types on MySQL](language.md#mysql-comparisons-of-two-types).
- Under the bind-safe literal policy the slot of such a literal stays `Text`. A
  bound value that does not spell a date or a timestamp is refused with PIE-R1004
  `slot_value_out_of_range` before the statement runs.
- Recovery on MySQL refuses these queries, as it refuses every form that `0.1.11`
  refused.

### A query bundle carries what the compiler read, and a load compiles it

`export_bundle` wrote the compiled query, and `load_bundle` checked it. Under a
pin computed from changed bytes, a load could so accept a query that the
accepted project does not contain, such as `where qty > 30` for `where qty >
3`. A bundle now has the format `pietto.compiled-execution.v3` and holds the
inputs of the compile: the text of the query's module and of every module it
imports, in canonical form and without comments, the emission contract as far as
the query reads it, the query's name, the dialect and the literal policy.
`load_bundle` computes the producer from these bytes, compares it with
`accepted_producer`, and only then compiles them. A changed bundle has another
producer and is refused, whether its source compiles or not. One query has one
bundle: bytes that say the same in another layout, or hold a module that the
query's module does not import, are refused under any records.

What this changes for you:

- **A bundle is source.** It shows the definitions of all modules that the
  query's module imports, also those the query does not read. Give it only to
  those who may read these modules.
- **Bundles are smaller.** Those of the documentation's example are about 2 KB.
- **A load takes about as long as a compile**, and an export up to about twice
  as long, because it writes each module in canonical form, loads its own bytes
  and compares the SQL, the slots with their values and the parameters with the
  query's own. Keep a loaded query to run it more than once.
- **Fewer changes give a new bundle.** Comments, formatting and modules outside
  the imports of the query's module no longer change its bytes, pin or producer.
- **Export again.** Bundles and saved jobs of an earlier release are not read.
  They were refused before too, because the installed code changed.

The refusals of `load_bundle` have new `detail` words, and two of them another
`code`. A changed query under a pin computed from its bytes is always
`PIE-R1008` now; some changes were `PIE-R1004` or `PIE-R1999` before. The pin is
compared before the bytes are read, so bytes with a closing bracket that has no
opening one, or with brackets more than 32 deep, are `PIE-R1007` under a pin that
does not name them, where they were `PIE-R1008`. A saved job whose stored bundle
fails such a check keeps `PIE-R1009`, now with the same word:

| `code` | New `detail` | Old `detail` |
| --- | --- | --- |
| `PIE-R1005` | `accepted_compatibility_mismatch` | `PUBLIC_BUNDLE_CODE_IDENTITY` |
| `PIE-R1002` | `bundle_size_out_of_range` | `PUBLIC_BUNDLE_SIZE` |
| `PIE-R1007` | `bundle_pin_mismatch` | `COMPILED_CONTENT_PIN` |
| `PIE-R1008` | `bundle_format_mismatch` | the `COMPILED_*` words for bytes that are not a bundle, such as `COMPILED_JSON` |
| `PIE-R1008` | `bundle_compatibility_mismatch` | `COMPILED_COMPATIBILITY` |
| `PIE-R1008` | `bundle_producer_mismatch` | `COMPILED_COMPATIBILITY`, and the other `COMPILED_*` words for a changed query |
| `PIE-R1008` | `bundle_inputs_failed` | none |

The message of `PIE-R1008` names these reasons. It also names the reason of
`recover`, which refuses with this code a pin, producer or compatibility that is
not the one of the query's bundle.

`export_bundle` and the calls that save a job refuse with `PIE-R1004`
`bundle_inputs_unrepresentable` a query with a module of more than 1 MiB in
canonical form, inputs of more than 32 MiB, or an emission document that is over
its limit (16 MiB, or the contract's `artifact_bytes`) in canonical form only.
`PIE-R1004` `internal_bundle_mismatch` says that the bytes do not give the same query
again: this is a defect in Pietto, please report it. `PUBLIC_BUNDLE_UNSUPPORTED`
is gone, because no bundle can hold a guard program or a refinement.

A query whose SQL or emission document is over its byte limit, or whose SQL has
more nodes or columns than the contract's `resource_limits` allow,
is refused with `PIE-B1007` when it is compiled, too. For some MySQL queries,
such as a sum of `Float` fields, and for a JOIN on `same_value` on PostgreSQL as
well, the refusal named a form that Pietto does not emit, such as `PIE-B1003`
`join_on_expression_not_admitted`.

### Compute with aggregates in one MySQL project query

A MySQL project now emits constants, functions of the group's key and
arithmetic around aggregates in one query, as PostgreSQL does:

```pietto
query spread_by_status:
    from orders
    group by status
    select:
        status
        level = 1
        spread = max(qty) - min(qty)
        missing = count() - count(qty)
        largest = coalesce(max(qty), 0)
```

Before, each such value was `PIE-B1003`
`aggregate_composition_not_admitted_on_target`, which no command reports any
more. A value over aggregates gives what the same value gave in a second query
over the aggregates' output. Each function keeps what its page says about the
target, such as the letters that `lower` maps, a regular expression or a date
past the year 9999.

The aggregates keep their own rules: `coalesce(sum(qty), 0)` of an `Int`
column is still refused, with `PIE-B1004`
`sum_range_proof_missing`. Where such a rule alone refuses a
statement, `emit-sql` now reports that rule's detail.

`save_recoverable` and `recover` refuse these queries on MySQL with
`PIE-R1004` `recovery_form_not_admitted` before they reach the workspace or the
connection.

`compile_query` for MySQL now also accepts `Decimal` arithmetic, such as
`price + price`, in a query over the `Decimal` group key of another query, which
`emit-sql` already emitted.

### JOINs, arithmetic and sums in SQLite single files

`pietto emit-sql FILE --dialect sqlite` now writes INNER, LEFT, RIGHT, FULL
and CROSS JOINs of `sqlite.table` sources, `Int` and `Float` arithmetic,
`sum`, filtered sums and the `avg` of a `Float`:

```pietto
shape Item:
    order_id: Int
    qty: Int
    price: Float

shape Order:
    id: Int
    region: Text
    order_key = unique(id)

source items: Item = sqlite.table("items")

source orders: Order = sqlite.table("orders")

query sales:
    from items
    let o = orders
    inner join o on o.id == items.order_id
    group by o.region
    select:
        region = o.region
        units = sum(items.qty)
        revenue = sum(items.qty * items.price)
```

A result that its type cannot hold fails the statement, as on PostgreSQL.
SQLite itself turns an `Int` result outside signed 64 bits into a `REAL`, and
its own `sum` of integers fails on a partial sum although the total fits. The
SQL tests each `+`, `-`, `*` and unary `-` of `Int` values, and adds the high
and the low 32 bits of a `sum` apart. So the result is exact, or the statement
ends with SQLite's `integer overflow`. A `Float` result past the finite range,
a product or quotient that rounds to zero and a division by zero end it with
`bad JSON path: 'Pietto Float overflow'`, `'Pietto Float underflow'` or
`'Pietto Float division by zero'`, as in
[project SQL](spec/sqlite-project-v1.md#checked-float-results).

`x if test else y`, `and`, `or` and the lower bound of a range keep a check
from a row that does not need it. The parts of a `where` or an `on` have no
fixed order, so put a guard inside the part:
`where (1.0 / x > 0.5 if x != 0.0 else False)`.

Still refused with PIE-B1000: `/` of two `Int` values (write `Float(a) / b`),
`%`, arithmetic over an aggregate, windows, asof JOINs, a relation `any(...)`,
a table or query that reads another, more than 64 joined tables, and an
expression past SQLite's 1,000 levels, which a chain of about 320 checked
operations reaches, or past what its parser holds, which about 350 nested tests
reach. A FULL JOIN takes only equalities of `Int` fields, as on
the other targets ([SQLite single files](language.md#sqlite-single-files)).

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql FILE --dialect sqlite`, a JOIN | PIE-B1000 `... has no JOIN yet` | emitted; each input is named by its binding |
| The same, `+`, `-` and `*` of two `Int` values; unary `-` and `abs` of an `Int` | PIE-B1000 | emitted, checked |
| The same, `+`, `-`, `*` and `/` with a `Float` | PIE-B1000 `... has no arithmetic yet` | emitted, checked |
| The same, `sum` and a filtered `sum`; `avg` of a `Float` | PIE-B1000 | emitted, checked |
| The reason of an operation that stays refused | `... has no arithmetic yet` | names its operands, such as `... has no Int / Int yet` |
| Every statement emitted before | as it was | unchanged |

### A computed `Decimal` has one type on every database

The type of `amount + 1`, `price * (1 - discount)`, `round(amount, 1)` or
`coalesce(amount, 0)` now follows from the declared types alone, and is the same
in a single file and a project and on PostgreSQL, MySQL and DuckDB
([Decimal results](language.md#decimal-results)). An `Int` value counts as 19
digits and an `Int` literal as the digits that it writes, so `amount + 1` over a
`Decimal(12, 2)` is a `Decimal(13, 2)`. It was `Decimal(13, 2)` in a PostgreSQL
project, `Decimal(23, 2)` in a MySQL one and `Decimal(22, 2)` in a DuckDB one. A
number that the operation reads by a name, such as `k` after `let k = 1` or a
constant, counts as 19 digits, so no value that `--set` gives changes a type.

A result has at most 38 digits, or as many as a wider field that it reads.
Where an operation may need more, the statement now checks the value and fails
with PIE-R3003 `decimal_overflow` only if it does need them, so TPC-H's
`price * (1 - discount) * (1 + tax)` runs on all three:

```pietto
shape Item:
    id: Int
    price: Decimal(15, 2)
    discount: Decimal(15, 2)
    tax: Decimal(15, 2)
    paid: Bool

source items: Item = postgres.table("items")

query charges:
    from items
    where price > 0 and discount in (0, 1)
    select:
        id
        charge = price * (1 - discount) * (1 + tax)
        received = price if paid else 0
```

SQL converts each selected result to its type, also in single files, so every
client reads the same digits. MySQL's `CAST` would clamp a value that is too wide
without an error, so MySQL SQL converts one that may be with `JSON_VALUE(... ERROR
ON ERROR)`, which reads it once and fails with error 1690. In a single file that
includes a value that reads a `sum` of `Int` values, such as `price * ks` with
`ks = sum(j)`, since MySQL computes that sum as a `DECIMAL` that can pass 64 bits.
A view's `Int` column can be a `DECIMAL` too, so there `price * (qty * days)` over source
columns gets a `CAST` with all the digits that it can have. A source column whose own
value passes signed 64 bits, such as a view's `SUM` or a `BIGINT UNSIGNED`, is no `Int`,
and beside it MySQL still cuts the `Decimal` with only a warning. MySQL
computes the outputs of a relation with a `qualify` before it knows which rows stay, so
a value past its type fails the statement also in a row that the `qualify` leaves out.
Compute it in a relation that reads the kept rows.

MySQL SQL no longer finds two unlike numbers equal. In a JOIN, `in` over a query
or `any(...)` without an index, MySQL 8.4 compares a `Decimal(12, 0)` with a
`Decimal(12, 2)` in a type that does not hold every value of the first, and only
warns, so `25000000000` matched a stored `9999999999.99`; and an index of an
`Int` rounds `1.5` to `2`. In a project, whose `mysql_rows` route fails for the
warning, an equality of two exact numbers of different digits now reads the side
with fewer decimal places in the type that holds both,
``CAST(`o`.`whole` AS DECIMAL(14, 2)) = `p`.`money` ``. In a single file it has
the two bounds beside it, `a = b AND a <= b AND a >= b`, but in the condition of a
conditional or in an argument, which MySQL computes as it is written.

Projects now emit forms that they refused:

- on MySQL, `+`, `-`, `*` and signs over computed `Decimal` values, such as
  `price * (1 - discount)`, also with an `Int` parameter, where they took fields
  and literals alone;
- on DuckDB, `Decimal` arithmetic whose worst case passes 38 digits, and
  comparisons in `where` and `having` and JOIN keys of `Decimal` values of
  different digits and with `Int` values (the equality keys of an ASOF JOIN still
  need equal digits);
- on PostgreSQL and MySQL, comparisons, inclusive chains and `in` lists of
  `Decimal` values of different digits, with `Int` values and with `Int`
  literals, and on PostgreSQL a `Decimal` parameter in all of these;
- on every target, a conditional, `coalesce`, `nullif`, `max(a, b)` and
  `min(a, b)` that mix `Decimal` and `Int` values, such as
  `price if paid else 0`. `check` refused a `Decimal` beside an `Int` there with
  PIE-S2105 or PIE-S2104, in single files too.

New refusals name what a database would lose without an error:

| Refusal | Where | Reason |
| --- | --- | --- |
| PIE-S2116 | `check` of a single file | the exact result has more than 38 decimal places: round an operand first, `round(a * b, 15) * c`, which is also the JSON `suggestion` |
| PIE-B1002 `decimal_scale_limit_exceeded` | projects | the same, and on MySQL more than its 30 decimal places. DuckDB projects gave PIE-B1003 `select_expression_not_admitted` |
| PIE-B1004 `decimal_digits_limit_exceeded` | MySQL projects | a `+`, `-` or `*` whose digits fill more than MySQL's nine groups of nine, past which it drops decimal places, which a MySQL single file refuses with PIE-B1000; or an equality with a `Decimal` of 65 digits that has the most decimal places, such as a `Decimal(65, 30)` beside a `Decimal(38, 0)` |

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql FILE`, a selected `amount * 2` | `"amount" * 2` | `CAST("amount" * 2 AS pg_catalog.numeric(13, 2))`, on MySQL `AS DECIMAL(13, 2)` |
| `emit-sql FILE`, `sum(amount)` of a `Decimal(12, 2)` | `SUM("amount")` | `CAST(SUM("amount") AS pg_catalog.numeric(31, 2))` |
| `emit-sql FILE`, a MySQL `sum` whose 19 more digits pass 38 | `SUM(x)` | `JSON_VALUE(CAST(SUM(x) AS JSON), '$' RETURNING DECIMAL(38, 2) ERROR ON ERROR)`, error 1690 past its type |
| Project JSON, precision of a computed `Decimal` column on MySQL and DuckDB | by the target, up to 65 on MySQL | the one type, narrower for a literal and never above 38 for narrower fields |
| Project JSON, the R05 evidence of an operation that may pass its type | BLOCKED | `{"overflow": "target_checked_decimal_overflow"}` |
| Project JSON, the ranges of a converted value | roles `decimal_arithmetic_open`, `decimal_arithmetic_close` | `decimal_cast_open`, `decimal_cast_close`, and on MySQL `decimal_guard_open` and `decimal_guard_close`, and `cast_open` and `cast_close` for a side of an equality |
| `round(x, n)` with more places than `x` has | the digits of `x` | `n` decimal places, with zeros |
| PIE-S2343 of a computed `Decimal` operand | `a Decimal without a known precision and scale` | `a computed Decimal, whose digits a set operation does not read` |
| `failure.detail` of a value past its type | `None` | `decimal_overflow` where nothing else in the statement can fail so |

PIE-B1005 `decimal_comparison_parameter_conflict`, PIE-B1002
`decimal_result_outside_physical_range` and PIE-B1002
`round_result_outside_physical_range` no longer occur, so they have no new detail
word.

### Projects take more Date, text, rounding and window-distribution forms

Projects emit seven forms that they refused before. Each gives the rows of the
same program on PostgreSQL ([Expressions](language.md#expressions)):

```pietto
shape Order:
    id: Int
    code: Text
    ordered: Date
    shipped: Date | None
    price: Float | None
    cost: Float

source orders: Order = mysql.table("orders")

query labels:
    from orders
    select:
        label = concat("n-", Text(id))
        safe = replace(code, "&", "and")
        latest = max(ordered, coalesce(shipped, ordered))
        moved = nullif(shipped, ordered)
        amount = round(coalesce(price, cost))
```

`replace` takes a column as its search or its replacement. MySQL projects cast a
`replace` whose replacement can be longer than one character to the longest
text it can give. MySQL types the bare call too short, and a `GROUP BY`,
`DISTINCT`, set operation or window over it cut the text without an error: of
`replace(code, "a", "xy")` over a `VARCHAR(8)` of eight `a` it kept 8 of 16
characters. This changes the SQL and the result of such a `replace` with
literals, which projects emitted before. A single file has no column lengths
and still writes the bare call.

A PostgreSQL project pads to a width of any `Int` column, `lpad(code, width,
"0")`. A result of more than 268,435,454 characters, the most that PostgreSQL
gives in a UTF8 database, fails the statement as `PIE-R3003`. Where the width
can leave the signed 32-bit range, as a `bigint` column can, the failure has the
new `detail` `lpad_result_limit_exceeded` on `postgres_rows` and
`postgres_adbc` ([errors](execution.md#errors)); for another width it is
PostgreSQL's own error, without a `detail`.

Some projects ended `emit-sql` and `compile_query` with a panic of the compiler
instead of SQL or a diagnostic, in 0.2.7 too. They now have an answer:

- On PostgreSQL, `replace` calls inside each other whose longest possible text
  has more characters than a 128-bit number can count, such as twelve over texts
  of 1,000 characters each, and a set operation, or a `lag` or `lead` with a
  default, over a text past a 64-bit number of them. They are emitted;
  PostgreSQL itself fails a text of more than 1 GB. `execute()` refused the
  rows of any such text as `PIE-R3005` `PRODUCER_OBSERVATION` and now returns
  them.
- A default of `lag` or `lead` past 128 bits. It is BLOCKED PIE-B1002
  `window_default_out_of_range`, as one past 64 bits was.

| Surface | Before | Now |
| --- | --- | --- |
| `Text(n)` of an `Int`, MySQL project | BLOCKED `cast_not_admitted` | emitted |
| `a if c else b`, `max(a, b)`, `min(a, b)` of `Date` values, MySQL project | BLOCKED `conditional_not_admitted` | emitted |
| `coalesce`, `nullif` of `Date` values, both project targets | BLOCKED `call_signature_not_admitted` | emitted |
| `replace` with a column as search or replacement, MySQL project | BLOCKED `call_signature_not_admitted` above 16,383 characters | emitted up to 16,777,216 characters, then BLOCKED PIE-B1002 `text_replace_result_out_of_range` |
| `concat` above 16,383 characters, MySQL project | BLOCKED `call_signature_not_admitted` | emitted up to 16,777,216 characters |
| `intersect` and `except` over a text that can pass 16,383 characters, MySQL project | the text itself was refused | BLOCKED PIE-B1003 `set_text_width_limit_exceeded`; `union` is emitted |
| any set operation over such a text beside one that MySQL stores as a `VARCHAR`, a `VARCHAR` or `CHAR` column or a computed text of at most 16,383 characters, MySQL project | the text itself was refused | BLOCKED PIE-B1002 `set_column_storage_mismatch` |
| `replace` by a longer text in a stored table, MySQL project | the text was cut | the whole text |
| `round` of a computed `Float`, MySQL project | BLOCKED `call_signature_not_admitted` | emitted, but not over a read of another relation, or three computed `round` calls inside each other |
| `lpad` to a `bigint` width, PostgreSQL project | BLOCKED `lpad_width_out_of_range` | emitted; a width with no 32-bit value stays BLOCKED |
| `+`, `-`, `*`, `/`, `%` and a sign over a `percent_rank` or `cume_dist` result of another relation, PostgreSQL project | BLOCKED `float_operand_not_admitted`, `float_division_not_admitted` or `float_remainder_not_admitted`, the sign `unary_sign_requires_int_operand` (now `sign_operand_type_mismatch`) | emitted |

### Scalar forms wherever a JOIN query has a condition

PostgreSQL and MySQL projects now emit a scalar call, a literal list, a
comparison chain, a conditional and a cast in a JOIN's `on`, in the `where`,
`let` and `qualify` of the query with the JOIN, and in the `qualify` and the
group tests of a query that reads its rows. A SELECT item took them already.
Each place refused them with PIE-B1003 `join_shape_not_admitted_in_slice7`,
while a single file emitted the same query.

```pietto
query late_orders:
    from customers
    left join orders on orders.customer_id == customers.id and lower(orders.status) == "late"
    where coalesce(orders.total, 0) >= 0
    select customer = customers.name, total = orders.total
```

A `qualify` beside a JOIN also reads a `let` that computes its value, is a constant,
holds an `any(...)` or reads a header parameter. A project refused it with PIE-S2332
`Unknown QUALIFY reference`.

The filter in an `on` stays there, so this LEFT JOIN returns every customer.
The operand rules of each target are unchanged
([Emission rules](project-package.md#emission-rules)). The `on` of a FULL JOIN
still takes only equalities between fields of the two sides: `Int` or `Float` on
PostgreSQL, and on MySQL the types that
[its section](language.md#mysql-project-full-join) lists. A window beside a JOIN
is still partitioned and ordered only by fields, not by a computed `let`.

MySQL R2 `save_recoverable` and `recover` refuse a query with one of these forms,
and one that groups over a set or a graph walk
([below](#grouping-over-values-sets-series-and-graph-walks)), with PIE-R1004
`recovery_form_not_admitted`, as for every form that MySQL projects opened since
`0.1.11`.

`compile_query` takes a grouped query with a JOIN whose `let` reads an `any(...)`
or a header parameter. It refused one that `emit-sql` had verified, with PIE-R1004
`COMPILED_AGGREGATE_DEPENDENCY`.

### PostgreSQL FULL JOINs over two integer widths and over dates

A PostgreSQL project FULL JOIN matches two `Int` fields of different widths, such
as an `int4` and an `int8` (before, PIE-B1003
`full_join_equality_outside_reviewed_int_domain`), and a query with one may read a
`Date`, `Timestamp` or `UUID` field of its inputs (before, PIE-B1003
`scalar_meaning_requires_field_projection`), as on MySQL. A CROSS JOIN beside a
read `Timestamp` or `UUID`, and a FULL JOIN whose key is such a field on PostgreSQL, stay refused.

### Grouping over VALUES, sets, series and graph walks

A project query groups or aggregates directly over a `values` relation, a set
operation, a table function or a [recursive `let`](language.md#recursive-relation-lets).
`check` refused all of them with PIE-S2333 and asked for another relation in
between.

```pietto
query stock:
    let counted:
        values(item: Text, amount: Int):
            "bolt", 4
            "bolt", 7
            "nut", 2
    from counted
    group by item
    select item, rows = count(), most = max(amount)
```

DuckDB and SQLite projects emit it too, within their own rules for groups. A
query that groups the rows of a JOIN with a `values` relation, a table function or
a walk keeps PIE-S2333; join in one query and group in the next.

### `first` and `last` need a proven order over every project input

A project now checks the order of `first(x, order by ...)` and `last(...)` over a
`values` relation, a set operation, a table function, a graph walk, and a table or
query that reads one of these or a JOIN, and it checks a call inside a larger
SELECT item, such as `coalesce(first(x, order by day), 0)`. An order that may tie
is PIE-S2104, as in a single file. Before, a project emitted such a query, and the
database picked one of the tied rows.

The `order by` inside `first`, `last` and `string_agg` takes the name of a `let`
that names a field in a project too, which refused it with PIE-S2333.

### Read a relation more than once on MySQL without losing rows

MySQL keeps a grouped, DISTINCT, limited or windowed relation, a set, `values` or a
relation with an `any` in an output in one temporary table for the whole statement.
When a statement read such a relation twice and that table left memory, as it does
past `tmp_table_size`, 16 MiB by default, MySQL 8.4.12 lost rows of the second read
without an error, or failed with error 1146. Here a FULL JOIN reads `newest` twice:

```pietto
table newest:
    from orders
    select id, customer
    order by placed desc
    limit 100

query result:
    from customers
    let n = newest
    full join n on n.customer == customers.id
    select customer = customers.id, order_id = n.id
```

Each read of such a relation now stands in a SELECT of all its rows, in projects and
in single files, and MySQL computes the relation once for all of them:

```sql
... JOIN (SELECT * FROM `p4` LIMIT 18446744073709551615) AS `m3` ON ...
```

Generated programs with two to nine such reads gave the rows of PostgreSQL on MySQL
8.4.12 and 8.4.13. MySQL copies the
stored rows for each read: a query with two reads takes as long as with 0.2.7, up to
about three times as long where each keeps a few of 50,000 rows (423 ms for 244 ms), and one that
reads a window over 150,000 rows four times took 2.1 s, for 0.7 s with 0.2.7.
Leave the LIMIT, MySQL's largest, in place when you run the SQL yourself: without it
MySQL can still lose the rows.

Error 1146 stays possible, as with 0.2.7: a statement that reads a stored relation more
than once fails with it when the server has no memory left for temporary tables, because
other sessions hold its `temptable_max_ram`. No row is wrong then. On `mysql_rows` the
failure now has the `detail` `temporary_table_memory_limit_exceeded` beside PIE-R3003.
Run the statement again, raise `temptable_max_ram`, or send `SET SESSION big_tables = ON`
before SQL that you run yourself, which takes 2.4 to 2.9 times the time.

This also corrects wrong rows of another kind. In a project MySQL merged into each read
a relation that has a `sum` window beside a `row_number` or a similar one, that joins a
`let` with a `limit`, or whose `where` reads one with `capture` lines, and picked for each read among tied rows: two reads of
one relation gave one key two row numbers. Where a statement reads such a relation more
than once, its SQL now ends in `LIMIT 18446744073709551615`, and all reads share one
choice. MySQL then computes the relation for all its rows: a query for a few rows of 50,000
took 0.9 s, for 0.5 ms with 0.2.7. End the `order by` of the `let` or the window with the
fields of a `unique(...)` key of its source, such as `order by placed desc, id desc`: then
no rows tie, and the SQL and its time stay as they were.

**A second read of an `intersect` or `except` whose rows hold no `Float` is now
refused** in a project, with PIE-B1003 `relation_read_limit_exceeded`: MySQL lost rows
of it even in memory, and no form of the SQL kept them. A FULL JOIN reads each of its
inputs twice, and an `Int` `/` or `%` and a `Float` `*` or `/` each of its operands at
least twice. Read the set in one relation
that MySQL stores, such as `table w:` with `from common` and `select distinct id, key`,
and read `w` in its place, or emit the statement for PostgreSQL. Over an `intersect all`
or `except all`, select `id`, `key` and `n = row_number() window(order by id)` in `w`,
as `distinct` would merge equal rows.

`save_recoverable` and `recover` refuse on MySQL, with PIE-R1004
`recovery_form_not_admitted`, a query that reads more than once a stored relation with a
`limit`, a window that picks among tied rows or a parameter in its SQL. In project JSON the two parts
around the name are additive `syntax` ranges of the roles `shared_open` and
`shared_close`. Other statements keep their SQL. Details:
[MySQL relations that a statement reads twice](language.md#mysql-relations-that-a-statement-reads-twice).

### Read the first rows for each outer row on MySQL

A `scalar`, `in` or `not in` read can now take a `let` with `capture` lines that ends
in `order by`, `limit` or both in a MySQL project too. PostgreSQL already emitted it;
MySQL refused the query with PIE-B1003 `mysql_correlated_order_or_limit_read_not_admitted`.

```pietto
query result:
    let newest:
        capture customers
        from orders
        where orders.customer_id == customers.id
        select id
        order by:
            placed desc
            id desc
        limit 1
    from customers
    select id, newest_order = scalar newest.id
```

The SQL has the form that PostgreSQL has: the `order by` and the `limit` stand in a
derived table inside the read, once for each outer row. In a preregistered test of
301,470 cells under 30 MySQL settings, no cell of MySQL 8.4.12 had other rows than
PostgreSQL 18.6; 2,128 cells ended in a timeout or in an error of MySQL's own.

- End the `order by` with a field that is unique among the rows. Among tied rows each
  database picks its own. Ascending keys put None first on MySQL and last on PostgreSQL,
  so a key that may be None can keep other rows.
- A `scalar` read of more than one row stays the database's own error (PIE-R3003).
  Under the query's own `order by` and `limit` MySQL reads it for every row and
  PostgreSQL only for the rows that it keeps, so MySQL can report the error where
  PostgreSQL returns rows.
- In a `where`, MySQL SQL writes `(value IN (...)) <> 0`. Without the
  comparison MySQL 8.4.12 lost rows and added others where the statement also joined
  or tested a table larger than the join buffer (256 KiB by default).
- `save_recoverable` and `recover` still refuse a query with such a read.

`compile_query`, `load_bundle` and execution also take such a read now, and a JOIN of
such a `let`, when the statement reads another relation with an `order by` or `limit`
of its own. On both databases they refused the SQL that `emit-sql` had verified, with
PIE-R1004 `COMPILED_ALIASES`.

MySQL project SQL now also writes `EXISTS (...) <> 0` and `(value IN (...)) <> 0` for a
test of a `let` that reads a captured field and selects a value with a relation read
in it, such as `select known = id in ids`. The bare test had the same fault.

On both databases `emit-sql` could print SQL that read the wrong column, as VERIFIED,
where the `select` of a `let` read a captured field and both the query that declares
the `let` and another relation of the statement had a JOIN: the `let`'s own derived
table could have the alias of the row that the field names. That derived table now is
`b<n>` in place of `t<n>` where the two would meet; other SQL text is as before.
`compile_query` had refused such SQL with PIE-R1004 `COMPILED_ALIASES`, also where no
captured field stood in the `select` and the SQL was right, and now takes it. If you
kept SQL that `emit-sql` printed for such a query, print it again.

### MySQL `lower` and `upper` return the whole text

MySQL's `LOWER` and `UPPER` write each changed letter over the text that they
read. Under the server's default `utf8mb4_0900_ai_ci`, the other `utf8mb4_0900`
collations and the two `unicode_520` ones, a letter whose pair is longer in
UTF-8 ends the text there, without a warning. On MySQL 8.4.12 `LOWER('ȺBC')` is
`ⱥ`, and `UPPER('ɑ')` is empty. `Ⱥ` and `Ⱦ` do that to `LOWER`, and 17 letters
to `UPPER` (8 of them under `unicode_520`):
`ȿ`, `ɀ`, `ɐ`, `ɑ`, `ɒ`, `ɜ`, `ɡ`, `ɥ`, `ɦ`, `ɪ`, `ɫ`, `ɬ`, `ɱ`, `ɽ`, `ʇ`, `ʝ`
and `ʞ`. Pietto wrote the bare functions, so a result, a key or a condition
with `lower` or `upper` could read a shortened text.

MySQL SQL now returns the whole text, with the pair that MySQL's own function
gives for every letter. A project replaces those letters by their pairs before
the call, and for `upper` of a column only where the function returned fewer
characters than it read. A single file, whose columns may have any character
set and collation, makes that test for both functions and then asks the
server's function again, with room for the longer letters. The bare function
stays where the value cannot hold such a letter: a literal without one, an
`Int` written as `Text`, and a text from the same function, in a single file
only where no other text that may bring its own collation is joined to it.
PostgreSQL, DuckDB and SQLite SQL do not change.

MySQL's functions also write over the text that another part of the query
reads: once MySQL had merged a relation into its reader, `upper(y) == y` over a
computed column such as `y = concat(name, "x")` was true for every row, and
`where upper(y) != y` returned none. Both functions now read a copy.

What changes for a program that uses `lower` or `upper` on MySQL:

- its SQL text is longer, and the server does more work: over a million texts of
  19 characters, a sum of the results' lengths took about 0.7 s where it took
  0.4 s, a sort 1.4 s where it took 1.0 s, and a join 2.3 s where it took 1.2 s.
  The sum over texts of 125 characters took up to 2.8 s where it took 1.0 s, and
  over 19 characters with such a letter in every text up to 3.2 s;
- in a single file, `upper` is a `LONGTEXT`, and MySQL counts distinct ones more
  slowly: counting the distinct values of a relation's column that is
  `upper(email)` took 5.7 s where it took 1.1 s;
- a functional index on `(LOWER(email))` no longer serves
  `lower(email) == "a@b.c"`: create it on the expression that Pietto writes, which
  is another one in a statement with a LEFT, RIGHT or FULL JOIN. In
  a single file MySQL refuses such an index for `upper`;
- in a single file, `upper` of a text that holds such a letter and is longer
  than an eighth of `max_allowed_packet` (8,388,608 characters by default) fails
  with error 1411, and `lower` does where its result is longer than the packet.
  The message says `Pietto: upper() of a text too long for max_allowed_packet`;
- a chain of relations that each apply such a function to the column of the one
  before is refused earlier, as the SQL holds the column several times: in a
  single file the sixth relation with `v = lower(v)` or `v = upper(v)` and the
  third with `v = lower(upper(v))` (PIE-B1000), and in a project the seventh
  with `v = upper(v)` (PIE-B1007). Apply the function once.

MySQL still makes an inner JOIN of an outer one for a condition such as
`where upper(c.name) == "A"` after `left join c`. As before, it does not for one
that is `None` without the row only through `lpad`, `coalesce`, `nullif`,
`same_value`, `round` of a Float or `a if c else b`, or through an `or` whose
operands read two tables that the relation joins. In a single file with such a
condition and a window function, an `any` that reads a constant column of the
relation behind the JOIN, such as `seen = 1`, could be false for every row. The
SQL now ends that relation with `LIMIT 18446744073709551615`, also where the
condition reads such a function through a column of the relation.

See [Language](language.md).

### Aggregate over FULL and RIGHT JOINs in single files

A single file now proves that an aggregate over an outer JOIN reads each row
once by the same rule as a project. These aggregates were PIE-S2381 there and
now check and emit SQL. Inside a composition such as `coalesce(sum(x), 0)` they
were emitted before without this proof, and have it now:

- of the many side of a FULL JOIN:

  ```pietto
  query revenue_by_region:
      from orders
      full join customers on orders.customer_id == customers.id
      group by customers.region
      select:
          region = customers.region
          revenue = coalesce(sum(orders.amount), 0)
  ```

- of an expression over the many side of a LEFT or RIGHT JOIN, such as
  `sum(orders.amount * 2)` or `sum(-orders.amount)`;
- of the own side of a RIGHT JOIN, such as `sum(orders.amount)` after
  `from customers right join orders on orders.customer_id == customers.id`;
- where WHERE or a later JOIN drops the rows that the outer JOIN keeps
  without a match.

Projects accept two more forms, and single files with them:

- a JOIN whose `on` ties its input to two earlier ones, each through a key,
  as `sum(items.qty)` after `from items`, `cross join customers` and
  `inner join orders on items.order_id == orders.id and orders.customer_id == customers.id`;
  only single files accepted it before;
- the own side of a FULL JOIN, where the `on` of a later INNER or RIGHT JOIN
  equates a key of it with a key of its own input, as `sum(orders.amount)`
  after `from customers`,
  `full join orders on orders.customer_id == customers.id` and
  `inner join items on items.id == orders.id`.

An aggregate of the side that a JOIN repeats, or over an `on` that matches no
unique key, stays refused in both modes. The modes still differ where the
proof comes from something only one of them reads:

- only a single file takes as proof that an asof JOIN matches at most one row,
  or a relationship call in WHERE. It also accepts some aggregates of a query
  that gives one row after an outer JOIN, such as a LEFT JOIN whose input
  WHERE keeps None, as `where orders.id is None` does;
- only a project knows what a query it reads gives: a unique key that the
  query passes on from its own input, or one row.

A refusal names the JOINs and the remedies that this proof still misses, so
the text of PIE-S2381 can differ from before, and so can that of PIE-S2333
after a JOIN whose `on` relates two earlier inputs, after such a FULL JOIN, or
after a LEFT JOIN whose input WHERE keeps None. A single file does not name that
LEFT JOIN where it joins a source; a project can name it where its `on` reads no
earlier input, or where an aggregate or a GROUP BY key reads its None or a later
input whose `on` matches its unique key, directly or through other inputs. A refused
single-file aggregate over the own side of a FULL JOIN, for example, now names
the remedy that a project names,
`read no row that JOIN customers keeps without a match`. The SQL of programs
that Pietto accepted before does not change.

### Top-level constants in projects

A module of a `schema_version = 2` project may now declare top-level constants,
with the meaning that they have in a single file; it was PIE-S2392 before.
Modules export and import them with the kind `constant`:

```pietto PIE-S2708
export constant cutoff

cutoff: Date = "2024-01-31"
```

```pietto PIE-S2708 PIE-S2102
from "limits.pietto" import constant cutoff

shape Order:
    id: Int
    placed: Date

source orders: Order = postgres.table("app.orders")

query recent:
    from orders
    where placed >= cutoff
    select:
        id
    order by id
```

- `--set NAME=VALUE` changes a constant for one run of `check`, `emit-sql`,
  `explain`, `capabilities`, `export-dbt` and `export-cube` with `--project`.
  `compile_sql`, `compile_all_sql` and `compile_query` take the same values as
  `constants={"cutoff": "2024-02-29"}`.
- An SQL emission document and a query bundle name each value that was set, as
  `constants` on its module. Without a set value both are what they were.
- Every target writes a `Date` or `Timestamp` constant as a typed literal, such
  as `CAST('2024-01-31' AS DATE)` for MySQL.
- `execute()` refuses a query that selects a `Timestamp` constant, or a value
  computed from such constants alone, as an output (PIE-R1004, detail
  `parameter_output_not_admitted`), as it refuses a PostgreSQL `Timestamp` parameter there. A
  `Date` constant there, and either type anywhere else in a query, runs.
- `check` gives a single file with constants the same answer as a project of
  that one module. Project SQL still refuses the operations that it refuses for
  a field or parameter of the type, such as `quarter`. SQLite projects emit
  constants; SQLite single files still refuse them.
- A constant may not have the name of a column that an import brings into its
  module (PIE-S2391).
- `constant` stays a free name everywhere but before the name of an import or
  export item. The PIE-P1000 that lists the kinds expected there lists it.
- A `schema_version = 1` project keeps PIE-S2392, whose text now names
  `schema_version = 2` as the way to have constants.

See [Constants in projects](language.md#constants-in-projects).

### Date constants in a single file's `having`

A `Date` or `Timestamp` constant in `having`, such as `having latest >= cutoff`
over `latest = max(placed)`, passed `check` and then failed in `emit-sql` with
PIE-B1000. PostgreSQL and MySQL single files now emit it. Between a `Date` and a
`Timestamp` there, the date is the midnight that begins it.

### A long Text literal that is read often

`check` kept a copy of a `Text` constant's text for each read, and of a literal
in a `def` body for each call: a file of 486 KB took 15.6 GB. All reads now
share one text. Project SQL for PostgreSQL, MySQL and DuckDB measures the `Text`
literals of a statement before it builds it: when they alone pass the
`sql_bytes` limit, or as bound values the `artifact_bytes` limit, the statement
has the one blocker PIE-B1007 `sql_byte_limit_exceeded` or
`artifact_byte_limit_exceeded`, where it could list others before. The measure
holds the literal arguments of window functions, such as the default of a `lag`
or `lead`. It leaves out the literals of outputs that DuckDB's SQL drops because
nothing reads them.

### Header parameters stand wherever a literal can

A query header parameter now stands wherever a literal of its type can: in
LIMIT, `same_value`, function and aggregate arguments, window frame offsets,
window keys, `in` lists and grouped SELECT items.

```pietto
query latest(n: Int, back: Int, status: Text | None):
    from orders
    where same_value(note, status)
    select:
        id
        moving = sum(amount) window(order by id rows back preceding)
    order by:
        id desc
    limit n
```

- `check` refused each of those positions with PIE-S2355. That code is left for
  a GROUP BY key that names the parameter and an ORDER BY key that reads no
  field. Any other position gives the diagnostic that its literal gives.
- A count, that is LIMIT, a frame offset or an index of `substr`, takes a
  parameter declared `Int`, not `Int | None` (PIE-S2358). A binding outside the
  count's interval is refused before any statement runs. The emission document
  lists that check in `binding_obligations`
  ([kinds and subjects](spec/project-cli-json-v2.md)).
- On MySQL, `Decimal`, `Date`, `Timestamp` and `UUID` parameters stand wherever
  a literal of theirs does. They stood in two positions, and `UUID` in none.
- On MySQL, each form of a `sum` of an `Int` takes a header parameter where it
  takes a literal: in WHERE, HAVING, LIMIT and a JOIN's `on`, and in the test
  and the argument of the `sum` itself, as in `sum(qty * factor)`. The guard of
  the sum writes its operands three times, so such a read has three `?`.
- On MySQL, the WHERE of a query with a `Float` operation such as `x * 2.0`
  takes a header parameter where it takes a literal.
- A query can order by the name of an output that a parameter computes, as in
  `select id, fee = amount + step` with `order by fee, id`.
- A `Date` parameter stands in an `in` list on PostgreSQL, MySQL and DuckDB.
- On MySQL, a column of a set operation whose width a parameter gives is
  refused with PIE-B1003 `set_column_parameter_width_not_admitted`. The detail
  was `set_column_storage_mismatch` with PIE-B1002.
- R2 on MySQL refuses a query with a parameter in a type or position that
  `0.1.11` refused (`recovery_form_not_admitted`).
- An argument that a call writes several times can read a let with `capture`
  lines whose body holds a parameter or a bind-safe literal, as in
  `starts_with(note, scalar latest.note)`. Both were refused with the internal
  code PIE-B1008.
- On MySQL, a query whose one item is the `sum` of a `Decimal` field can declare
  a header parameter that it does not read.
- Nested calls that write an argument several times, such as `round` in
  `round` on PostgreSQL, are counted before the SQL is written. Too many are
  refused with PIE-B1007; they took memory and time without a bound.
- SQLite refuses `date_of(None)`, `hour(None)` and `minute(None)` with
  PIE-B1003 `expression_not_admitted`; the compiler panicked. DuckDB
  reads `concat(note, None)` as a `Text` NULL; the read of the result failed.

A few positions still need the written literal; each names its reason:
[Where a parameter cannot stand](language.md#where-a-parameter-cannot-stand).

### MySQL groups, deduplicates and partitions by a `Float` with one zero

MySQL 8.4.12 can keep `-0.0` and `0.0` apart in an internal temporary table:
beside a `VARCHAR(1000)` or wider key, and in a session that sets
`internal_tmp_mem_storage_engine` to `MEMORY`. A GROUP BY or DISTINCT over a
`Float` could then give two rows for one value.

MySQL SQL of both modes now writes such a key `x` as `x + 0e0`, which turns
`-0.0` into `0.0` and keeps every other value, and shows it as `ANY_VALUE(x)`,
the value of some row of the group. The key of a window partition is written
the same way, so that it does not depend on MySQL's temporary tables. A DISTINCT
with a `Float` column is the GROUP BY of its columns. ORDER BY keys get no
`+ 0e0`; a statement that groups by `x` orders by `ANY_VALUE(x)`. No other
target changes. Details: [MySQL's `Float` keys](language.md#mysql-float-keys).

MySQL projects therefore emit every GROUP BY, `select distinct` and window
`partition by` and `order by` over a `Float` that PostgreSQL projects emit, a
`percent_rank` or `cume_dist` result and a `sum` or `avg` of a `Float`
included, but for a key that comes from a
`stddev`, `variance`, `pvariance` or `pstdev` result:

```pietto
query prices_by_region:
    from orders
    group by region, price
    select region, price, n = count()
```

The databases sum the squares of a deviation in their own ways, so such a key
could join two rows on one of them only. It is refused at the key, also where
the `Float` only tests the result, as `1.0 if v > 0.5 else 0.0` does, or is a
window result whose `partition by` or `order by` reads it. A `union distinct`,
`intersect` or `except` with such a column stays refused too. A
`select distinct` of that one column emits as before.

A `let` value of [`Float` arithmetic](language.md#mysql-float-arithmetic-cell)
as a key (`let k = price * 2.0`, `group by k`) now stands beside any other keys,
where one or two needed one of three fixed key lists.

A single-file `select distinct` takes a `Float` column on MySQL too.

**The text of a MySQL query with such a key changes, and its rows can:** the
rows of `-0.0` and `0.0` that MySQL kept apart are one row now. MySQL can no
longer read the groups from an index on the column. In a measurement of
200,000 rows, a GROUP BY of an indexed `Float` took 54 ms in place of 24 ms,
and one without an index 64 ms in place of 63 ms.

In a single file, where two different `Float` keys of window partitions are the
same constant or computed alike behind outer JOINs, MySQL would take one key
for the other. A relation of such a key now ends with
`LIMIT 18446744073709551615`, as for two such GROUP BY keys
([Relations of a file on MySQL](language.md#relations-of-a-file-on-mysql)).
One key that several windows share needs no such line.

**This also repairs wrong rows in a single file on MySQL, for keys of every
type.** A later `where` may test a window key that is computed from a column
which an outer JOIN leaves without a row, such as `coalesce(score, 0)`. MySQL
could return other rows for it if the source wrote the key twice, for example
as two `let` values of one expression. The SQL now ends the relation below with
`LIMIT 18446744073709551615`, as it already did for a key written once.

The line now also ends these relations of a single file, for which MySQL could
return other rows:

- one with such a computed window or GROUP BY key, where the test of the key
  stands within an `any` or a `not any`, as in
  `where any(r.n == 1 for r in ranked)`;
- one behind an outer JOIN with a column that is a computed constant, such as
  `low = -1` or `low = 3 + 4`, where the relation of the JOIN computes a column
  from it, such as `coalesce(m.low, 0)`, and a condition of its reader tests that
  column;
- one behind an outer JOIN with a column that has a value for the row which the
  JOIN leaves out, such as a constant, where an `any` over the relation of the
  JOIN reads that column in a way that MySQL misreads.

MySQL computes such a relation as a whole, also in some queries of these shapes
that it answered right before.

### A project refuses an ambiguous name in a window over joined groups

In a project query with a JOIN and GROUP BY, a window may read a name that
is both an output and a field of the inputs, such as
`rank() window(order by cat)` with `cat = max(a.price)`, or with `cat = a.cat`
where both inputs have a `cat`. `check --project` accepted it and took the
output without a word; `emit-sql` then wrote SQL that reads the output. The
check now refuses the
name at the read, as it does in a single file and in a project query without a
JOIN: PIE-S2335 where several inputs have the field
(`Ambiguous field: cat; write a.cat or b.cat`), PIE-S2102 where one input has
it and the output has another value. A window still reads by its name an output
that is the one input's own field. In the other cases give the output a name
that no input field has, and read that in the window. The other errors of such a
window, such as an unknown field, are reported beside PIE-S2335, as in a single
file.

### An aggregate window over groups reads a key by its qualified name

`max(o.amount) window(order by n)` in a query from `o` that groups by `amount`
and selects `amount` and `n = count()` reads the key. A single file took it.
In a project `check` ended with a traceback; it now answers as for
`max(amount)`.

The qualified name of an output that is no key, such as `max(o.n)`, is now
PIE-S2102 (`Unknown field: o.n`) in both modes. In a single file `check`
accepted it and `emit-sql` ended with a traceback; in a project `check` ended
with one.

| Surface | Before | Now |
| --- | --- | --- |
| `pietto emit-sql FILE --dialect mysql`, GROUP BY or `partition by` a `Float` | `GROUP BY x`, `PARTITION BY x` | `GROUP BY x + 0e0`, `PARTITION BY x + 0e0`, the key shown as `ANY_VALUE(x)` |
| The same, `count_distinct(a, b)` with a `Float` | `COUNT(DISTINCT a, b)` | `COUNT(DISTINCT a + 0e0, b)` |
| The same, `select distinct` with a `Float` | PIE-S2334 | SQL with a GROUP BY |
| `emit-sql --project`, MySQL, a `Float` GROUP BY key outside a few one-source forms | BLOCKED PIE-B1003 `group_key_type_not_admitted` | VERIFIED |
| The same, `select distinct` of a `Float` beside other columns | BLOCKED PIE-B1003 `distinct_field_not_admitted` | VERIFIED |
| The same, a `Float` window key | BLOCKED PIE-B1002 `window_partition_key_not_admitted`, `window_order_key_not_admitted` | VERIFIED |
| The same, a GROUP BY, multi-column `select distinct` or window key that comes from a `stddev`, `variance`, `pvariance` or `pstdev` result | BLOCKED with the details of the three rows above | BLOCKED PIE-B1003 `variance_key_not_admitted` |
| `check --project`, a window over joined groups that reads a name of an output and of an input field with another value | accepted | PIE-S2102 or PIE-S2335 |
| `check --project`, an aggregate window over groups without a JOIN that reads a key as `o.amount` | traceback | accepted |
| `check` in both modes, such a window that reads `n = count()` as `o.n` | accepted in a single file, a traceback in a project | PIE-S2102 |
| Project JSON, the `ranges` of a MySQL `Float` key | none of these roles | the `syntax` roles `float_key_open`, `float_key_close`, `float_key_zero`, `distinct_group_by`, `distinct_separator` and `distinct_qualifier`, and the `identifier` roles `distinct_scope` and `distinct_column` |

`save_recoverable` and `recover` refuse the new forms, as every form that
opened after `0.1.11`. On MySQL a project still refuses a `Float` in
`count_distinct(a, b)` and a relation `order by` of a `percent_rank` or
`cume_dist` result.

### Set operations over Float rows in MySQL projects

A MySQL project now emits `union distinct`, `intersect` and `except`, with
`distinct` or `all`, over rows that hold a `Float`, a `percent_rank` or
`cume_dist` result included, but not one that comes from a `stddev`,
`variance`, `pvariance` or `pstdev` result (PIE-B1003
`variance_key_not_admitted`). PostgreSQL emitted them before; MySQL refused
them (PIE-B1003 `set_row_types_not_admitted`).

```pietto
query gone:
    except distinct:
        from last_week
        from this_week
```

`-0.0` and `0.0` are one value in these sets, as in every comparison. MySQL's
own set operators keep the two apart, so the SQL groups the rows of a UNION ALL
by `x + 0e0`, with a tag for the operand that each row comes from
([MySQL Float sets](language.md#mysql-float-sets)). A `Float` column shows
the value of some member of its group, as on PostgreSQL.

The JSON document of such a statement has new token roles in `ranges`:
`set_zero`, `set_tag_open`, `set_tag_label`, `set_number_label`,
`set_member_open`, `set_member_close`, `set_group_open`, `set_group_scope`,
`set_group_qualifier`, `set_group_column`, `set_having_open` and
`set_having_close`
([project JSON](spec/project-cli-json-v2.md)). The suggestion of
`set_row_types_not_admitted` no longer limits a `Float` set.

Sets without a `Float`, UNION ALL and every other target keep their SQL.

Such a query compiles, exports and runs as any other. MySQL R2 `save_recoverable`
and `recover` refuse it with PIE-R1004 (`detail` `recovery_form_not_admitted`, or
`refinement_comparison_not_admitted` for a `distinct` form), as for the other forms that
MySQL opened.

### Compare two `Float` columns anywhere on MySQL

A MySQL project compared two `Float` columns in a few statements only. It now
emits `==`, `!=`, `same_value`, `in` and `not in` of `Float` values wherever a
PostgreSQL project does: in SELECT items, WHERE and `any(...)`, over a let with
`capture` lines, and in a JOIN `on`, a FULL JOIN among them.

```pietto
query price_changes:
    from orders
    let old = archive
    inner join old on old.id == orders.id
    where orders.price != old.price
    select orders.id, orders.price, before = old.price
```

MySQL 8.4 compares `-0.0` and `0.0` as equal, but finds a `Float` in a
temporary table in `MEMORY` by its bits. A row could then stay unmatched, and a
semijoin could return one twice, without an error. Where MySQL may look a value
up in such a table, both modes now compare `x + 0e0` with `y + 0e0`, which are
`0.0` for both zeros: in `any(...)` and `in` over a relation, and over the rows
of a relation that MySQL stores, such as a grouped one. There `x == 0.0`,
`0.0 <= x <= 0.0` and `x <= 0.0 <= x` lost rows as well, and so did a test of the
row outside an `any(...)`: `any(o.id == a.id and a.x == 0.0 for o in b)` in a
project, and with `Float(0)` in a single file, there also beside an `Int` or a
`Decimal` of that row. They now compare such sums too, also of the constant,
which can be `-0.0`.
Other comparisons over the rows of source tables keep the columns, but for
[those with a zero beside an order](language.md#a-float-equality-that-mysql-answers-from-an-index).
Details:
[Float values](language.md#mysql-float-equality).

**The text of a MySQL query with such a comparison changes, and its rows can:**
the rows that MySQL missed or gave twice are right now. MySQL uses no index for
`x + 0e0`: on MySQL 8.4.12 an `any(o.x == a.x for o in b)` over an indexed
`Float` of 100,000 rows takes 87 ms for 1,000 rows of `a`, 11 ms before. Beside an
indexed `Int` key it takes 113 ms for 20,000 rows, 87 ms before, and a JOIN with a
grouped relation about as long as before. Write a test of the row outside before
the `any`, as in `a.x == 0.0 and any(o.id == a.id for o in b)`: there it keeps its
column and an index on it.

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql --project`, MySQL, `==`, `!=` or `same_value` of two `Float` fields outside a few statements | BLOCKED PIE-B1003 `comparison_types_not_admitted` | VERIFIED |
| The same, `x in (y, 0.5)`, and `x in r` in a WHERE over a let with `capture` lines | BLOCKED PIE-B1003 `membership_types_not_admitted` | VERIFIED |
| The same, FULL JOIN on a `Float` `==` or `same_value` | BLOCKED PIE-B1003 `full_join_not_admitted` | VERIFIED |
| The same, `x in r` and `x not in r` of a `Float` | `x IN (SELECT e.c ...)` | `x + 0e0 IN (SELECT e.c + 0e0 ...)` |
| `pietto emit-sql FILE --dialect mysql`, two `Float` columns in `any(...)` or over a stored relation | `x = y` | `(x + 0.0) = (y + 0.0)` |
| The same, a `Float` and an `Int` or `Decimal` column | `x = n` | `(x + 0.0) = CAST(n AS DOUBLE)` |
| The same, a `Float` and an `Any` column, which can hold a `-0.0` too | `x = c` | `(x + 0.0) = CAST((c + 0.0) AS DOUBLE)` |
| A project, a `Float` of a stored relation, or of the row outside an `any(...)` or a let, beside a literal or a parameter, or in a range that reads one | `x = CAST(0.0e0 AS DOUBLE)`, `x BETWEEN a AND b` | `x + 0e0 = CAST(0.0e0 AS DOUBLE) + 0e0`, `x + 0e0 BETWEEN a + 0e0 AND b + 0e0` |
| A single file, a `Float` of a stored relation beside a literal, or in a range | `x = 0.0`, `x BETWEEN 0.5 AND 1.5` | `(x + 0.0) = 0.0`, `(x + 0.0) BETWEEN 0.5 AND 1.5` |
| The same, or of the row outside an `any(...)`, beside a constant such as `Float(0)` | `x = CAST(0 AS DOUBLE)` | `(x + 0.0) = (CAST(0 AS DOUBLE) + 0.0)` |
| The same, an `Int` or a `Decimal` of the row outside an `any(...)` beside such a constant | `n = CAST(0 AS DOUBLE)` | `CAST(n AS DOUBLE) = (CAST(0 AS DOUBLE) + 0.0)` |
| Project JSON, the `ranges` of such a comparison | none of this role | the `syntax` role `float_comparison_zero` |

`save_recoverable` and `recover` refuse the forms that `0.1.11` refused, as
every form that opened after it.

### `Float` totals on MySQL, one zero, and averages without a sum of squares

A MySQL project now emits `sum` and `avg` of a `Float`, over the whole relation,
grouped, over JOIN rows without fan-out, in later stages and over a window. They
were BLOCKED with PIE-B1004 `float_aggregate_finite_result_proof_missing`. A
single MySQL file writes the same SQL and keeps a `Float` total over a window.

```pietto
query totals:
    from readings
    group by station
    select:
        station
        total = sum(level)
        mean = avg(level)
```

MySQL 8.4 raises no error where a DOUBLE sum leaves binary64. The client gets
`0.0`, and a window or a temporary table keeps the largest DOUBLE. `0.2.7`
returned those wrong totals from single files. MySQL SQL now adds the halves too:

```sql
CASE WHEN ABS(SUM(`level`)) < 1e300 THEN SUM(`level`) + 0e0 ELSE SUM(`level` * 0.5e0) * 2e0 END
```

An overflowed total fails the statement with error 1690 (SQLSTATE 22003), and
`failure.detail` is `float_overflow`. A total in range keeps its value.

**The SQL of every `Float` `sum` and `avg` changes on PostgreSQL and MySQL**, and
a bundle or saved job of such a query needs a new compile, as for any new build:

| Surface | `0.2.7` | Now |
| --- | --- | --- |
| PostgreSQL project, `sum(x)` | `SUM(x)` | `SUM(x) + 0.0` |
| PostgreSQL project, `avg(x)` | `AVG(x)` | `(SUM(x) + 0.0) / COUNT(x)` |
| PostgreSQL single file, `sum(x)` | `SUM(x)` | `SUM(x + 0.0)` |
| PostgreSQL single file, `avg(x)` | `AVG(x)` | `SUM(x + 0.0) / COUNT(x)` |
| MySQL single file, `sum(x)` | `SUM(x)` | the guarded sum above |
| MySQL single file, `avg(x)` | `AVG(x)` | the guarded sum `/ COUNT(x)` |
| MySQL project, `sum(x)` and `avg(x)` | BLOCKED PIE-B1004 | VERIFIED, as a single file |
| MySQL, a window `sum` or `avg` of a `Float` or `avg` of an `Int` | the session's `windowing_use_high_precision` | the statement sets it `ON` |
| Project JSON, the R13 evidence of a PostgreSQL `avg` | `overflow` | `overflow`, `underflow` |

Totals and averages keep their values, but for these:

- A `sum` of only `-0.0` is `0.0`, as on DuckDB and SQLite. PostgreSQL gave `-0.0`,
  and so did MySQL where it grouped in a temporary table.
- A PostgreSQL `avg` no longer fails where the sum of squares overflows, about
  |x| > 1e154. It now fails where the mean of a sum that is not zero rounds to
  zero; MySQL gives `0.0` or `-0.0` there.
- Over a PostgreSQL `real` column, which only a single file can read, a `sum` is
  now added in double precision. `SUM(x)` added in `real`: it gave 16777216 for
  40 million rows of `1.0`, and it failed past 3.4e38.
- Over a MySQL `DECIMAL` or `BIGINT` column that a single file declares `Float`,
  the values are still added exactly, but the total is then rounded to a DOUBLE,
  where it was a DECIMAL. `avg` divides that DOUBLE: the average of `0.01`, `0.01`
  and `0.02` is `0.013333333333333334`, and was `0.013333`. A grouped total past
  MySQL's 65 digits still becomes the largest number of 65 digits without an error,
  which only `DECIMAL` values of more than 46 digits can reach: a column that wide, or
  a computed value, such as a product of two narrower columns.
- Over a PostgreSQL integer column that a single file declares `Float`, a `sum` is
  now a `numeric`, `4294967298.0` where it was the `bigint` `4294967298`, and an
  `avg` of large `bigint` values can show one more decimal place.

MySQL also computes a grouped total that the query does not read, so an overflow
in one fails a statement there that PostgreSQL answers.

Near 1e308 a partial sum can still leave binary64 where the total or the mean is
finite. It depends on the order in which the database adds the rows, so one
database can fail where another gives the value
([Float totals](language.md#float-totals)).

In project JSON the forms add the `syntax` roles `total_zero`, `mean_open`,
`mean_close`, `mean_divide`, `total_guard_open`, `total_guard_small`,
`total_guard_else`, `total_guard_half` and `total_guard_close`.

### An `Int` division fails on a zero divisor on MySQL too

`a / b` and `a % b` of `Int` values now mean the same on PostgreSQL, MySQL and
DuckDB: `/` truncates toward zero, and a zero divisor fails the statement unless
the dividend is `None`, which gives `None`. MySQL alone gave NULL for the zero
divisor, with a warning, and failed the smallest `Int` divided by 1. MySQL SQL,
in a project and in a single file, now writes the operation under a guard
([`Int` division](language.md#int-division)). To get `None` for a zero
divisor on every target, test it:

```pietto PIE-S2106
shape Order:
    amount: Int
    quantity: Int

source orders: Order = mysql.table("orders")

query rates:
    from orders
    select whole = amount / quantity if quantity != 0 else None
```

A divisor that is a literal other than 0 and, for `/`, 1 keeps the SQL it had:
`amount / 2` stays `` `amount` DIV 2 ``.

To leave such rows out, filter them: a `where quantity != 0` in the relation that
divides is enough, also where a later relation tests the quotient
([which filters are](language.md#filtered-values)).

MySQL projects now emit an `Int` `/` wherever a value may stand, but for the
operands below. They were
BLOCKED with PIE-B1003 `binary_operator_not_admitted` outside one cell of a
literal over a field or a field over a literal. `%` takes a header parameter and
`None` too. That detail now refuses, for `%` as for `/`, an operand in which a
bind-safe `?` can hide a NULL, such as `(a if a > 5 else None) % 2`, and one that
reads a `let` with `capture` lines in a statement with a `?`; and a `/` with a
`?` whose dividend can be `None` and whose divisor computes, such as
`a / (b - n)` with a parameter `n`: name the operand first, in a `let` or, for a
JOIN `on` or a `qualify`, in an earlier query or a `let` block.

The guard writes an operand twice. An operand that reads an `intersect` or `except`
whose rows hold no `Float` is therefore
refused with PIE-B1003 `relation_read_limit_exceeded`, also for `%`, which
took it: MySQL loses rows of a second read of such a set. A `let` cannot hold a
`scalar` read or an `in` of a relation, so select the read in a relation of
its own, without a parameter, and divide by the output.

Each guard over the result of another multiplies what MySQL computes. A project
whose relations or `let` steps chain more than thirteen `%`, each over the last
one's result, is now BLOCKED with PIE-B1007 (eight for `/`), and a single file
with more than twelve or thirteen relations that each divide the last one's
column is refused with PIE-B1000.

DuckDB projects now divide by a field, a parameter or any other `Int`; they were
BLOCKED with `select_expression_not_admitted` unless the divisor was proved
nonzero.

An `Int` division by zero at run time is still `PIE-R3003`, and its `detail` is
now `int_division_by_zero` on `postgres_rows`, `postgres_adbc`, `mysql_rows` and
`duckdb_arrow`, where nothing else in the statement can raise the same error
([errors](execution.md#errors)). SQLite is unchanged.

| Surface | Before | Now |
| --- | --- | --- |
| `pietto emit-sql FILE --dialect mysql`, `a / b` and `a % b` | `a DIV b` and `a % b`, NULL for a zero divisor; `DIV 1` of the smallest `Int` fails with error 1690 | under a guard, error 1690 for a zero divisor; the smallest `Int` by 1 is itself |
| `emit-sql --project`, MySQL, `a % b` and `100 / b` | VERIFIED, NULL for a zero divisor | VERIFIED, error 1690 for a zero divisor |
| `emit-sql --project`, MySQL, any other `Int` `/`, and `%` by a header parameter or `None` | BLOCKED PIE-B1003 | VERIFIED |
| `emit-sql --project`, MySQL, `(a if a > 5 else None) % 2` with `--literal-policy bind-safe` | VERIFIED, NULL for a zero divisor | BLOCKED PIE-B1003 |
| `emit-sql --project`, MySQL, `a % scalar r.m` of a `let` with `capture` lines, in a query with a parameter or a bind-safe `?` | VERIFIED, NULL for a zero divisor | BLOCKED PIE-B1003 `binary_operator_not_admitted` |
| `emit-sql --project`, MySQL, `a % (n if b in both else b)` over an `intersect` `both` | VERIFIED, NULL for a zero divisor | BLOCKED PIE-B1003 `relation_read_limit_exceeded` |
| `emit-sql --project`, DuckDB, `a / b` and `a % b` | BLOCKED PIE-B1003 | VERIFIED |
| A bundle of a MySQL `100 / b` whose divisor or dividend is bound to a value that the old cell excluded | PIE-R1004 `slot_value_out_of_range` | runs |
| `failure.detail` for an `Int` division by zero | `None` | `int_division_by_zero`, where only that failure is possible |

### MySQL `lpad` takes any text and width

A MySQL project now pads a calculated text, to a
width from an `INT` field, a width past 256, one `lpad` inside another. Each
was refused with PIE-B1003.

```pietto
shape Account:
    code: Text
    width: Int

source accounts: Account = mysql.table("accounts")

query labels:
    from accounts
    select:
        label = lpad(lower(code), 12, "0")
        padded = lpad(code, width, " ")
```

You no longer write a `let` for the calculated text. MySQL computes it once.
A `BIGINT` width, which a PostgreSQL project takes, is still refused, now with
PIE-B1002 `lpad_width_out_of_range` in place of PIE-B1003. So is a width that no
value of its header parameter brings into the range, such as `width + w`.

MySQL's own `LPAD` returns NULL when the result is larger than the server
accepts, from 16,777,217 characters at the default setting. That turned a bad
width into a missing value. Both modes now fail instead, and `mysql_rows`
reports PIE-R3003 with `lpad_result_limit_exceeded`. The SQL of a single file
changes for this where the width is not a number of at most 256, and is longer:
eight such calls inside one another are now refused with PIE-B1000, past the
limit of 100,000 expression nodes. Other `lpad` SQL is the same as before.

A MySQL project also takes longer texts elsewhere. `trim`, `substr`, `coalesce`,
`nullif`, `max`, `min` and a conditional accept one that may pass 16,383 characters, such as a
wide `lpad` or a long literal. `lower`, `upper`, `replace` and `concat` take one
of up to 16,777,216 characters, also where a header parameter stands beside it. An
`intersect` or `except` refuses it with PIE-B1003 `set_text_width_limit_exceeded`.

A row of 16 MiB or more on `mysql_rows` is refused with PIE-R3004, as every row above
`batch_bytes` is. `0.2.7` reported PIE-R3003 with a `ValueError`.

### `Float` arithmetic at every position on MySQL

A MySQL project now emits `Float` `+`, `-`, `*` and signs wherever a PostgreSQL
project does: over two fields, nested, in a `let`, such as one that an ORDER BY
key names, a WHERE, a JOIN's `on`, a function or aggregate argument or a `def`, over any
relation and beside any other form
([language](language.md#mysql-float-arithmetic-cell)). They were BLOCKED with
PIE-B1003 `float_operand_not_admitted` or `sign_operand_type_mismatch`
outside a list of statements.

```pietto
shape Line:
    id: Int
    price: Float
    rate: Float

source lines: Line = mysql.table("lines")

query totals:
    from lines
    let net = price * rate
    where net - price > 0.0
    select id, net, tax = -(net * 0.13) + 1.0
    order by net desc, id
```

Both targets fail a statement whose needed value leaves binary64, and a product
of two non-zero values that rounds to zero, which MySQL alone gives as `0.0`. For
that MySQL SQL writes `x * y` under a guard whose first test raises error 1690.
**A single file now does the same**: `x * y` of `Float` values gave `0.0` there on
MySQL where PostgreSQL failed. A product with a factor written as a number of 1
or more, such as `price * 1.1`, cannot round to zero and keeps its SQL there.

A product or quotient inside another has its guard once, so n of them nested have n
guards. The guard of a `Float` `/` tests for the rounded quotient before the zero
divisor for the same reason. The products that a project emitted before, such as
`(x * 2.0) * 3.0`, have shorter SQL and the same values: their inner guard stood in
each copy.

**A chain of tables that multiply is now too large for MySQL sooner.** MySQL reads
the operands of a guard three or four times, and puts a table's columns into each
read of them. Where each table multiplies the value of the one before, read once, by
another value or by a number below 1, a chain of eight emits with one product a table,
of five with two products and of four with three; a project `let` counts as a table. A
single file emitted at least 24 of each. There a step such as `v * 1.5` has no guard
and no such limit, while in a project it counts as the others. A chain of
`round(v * w)` emits up to four tables in a single file, where it did up to six. A
longer one is [refused](language.md#statements-too-large-for-the-server), and the
message names the guard. Write such a chain as one expression, which takes some 50
operations in a project and 180 in a single file.

What stays refused on MySQL:

- a `*` or `/` whose operand reads a header parameter or a bind-safe `?`, now
  PIE-B1003 `float_operand_parameter_not_admitted`, since the guard reads an operand
  several times. Name the parameter in a `let` first: `let r = p`, then
  `price * r`. A JOIN's `on`, a `qualify` and a relation `let` with `capture` lines
  read no such `let`: select the parameter there as a column of a relation `let`. A
  `def` holds none: give it an argument for a bind-safe literal. Beside an aggregate,
  as in `sum(price) * 0.5`, select the aggregate under a name in a relation `let` and
  multiply that name by `r`;
- a `*` or `/` whose operand reads another relation by `in`, `any`, `exists` or a
  `scalar` that reads the row outside it, now PIE-B1003
  `float_operand_relation_not_admitted`. Select the read as a column of a table first, or of
  a relation `let`, which holds no `any` and no read of a relation with `capture` lines;
- arithmetic and a sign over a `percent_rank` or `cume_dist` result of another
  relation, PIE-B1003 `float_operand_not_admitted`, `float_division_not_admitted` or
  `sign_operand_type_mismatch`, which PostgreSQL projects take;
- R2 (`save_recoverable`, `recover`) of any of these forms, PIE-R1004
  `recovery_form_not_admitted`.

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql --project`, MySQL, `Float` `+`, `-`, `*` and signs | BLOCKED PIE-B1003 outside a list of statements | VERIFIED |
| `emit-sql --project`, MySQL, a nested `Float` `*` that was emitted, such as `(x * 2.0) * 3.0` | the inner guard in each copy of the operand | the inner guard in the first copy only, the same values |
| `emit-sql --project`, MySQL, a `Float` `*` or `/` whose operand the guard cannot repeat | PIE-B1003 `float_operand_not_admitted` or `float_division_not_admitted` | PIE-B1003 `float_operand_parameter_not_admitted` or `float_operand_relation_not_admitted` |
| `pietto emit-sql FILE --dialect mysql`, a `Float` `*` of two values, or of one and a number below 1 | `x * y`, `0.0` for a product that rounds to zero | the guarded product, error 1690 |
| the same, a chain of tables that each multiply the value of the one before by another value or by a number below 1 | at least 24 tables | eight, five or four tables for one, two or three products a table, then PIE-B1000 |
| the same, a chain of tables of `round(v * w)` | six tables | four tables, then PIE-B1000 |

### A JOIN on `same_value` everywhere that `==` stands

A JOIN `on` takes `same_value`, which matches two NULLs, wherever it takes `==`:
over fields, literals and computed values, under `and`, `or` and `not`, in
INNER, LEFT, RIGHT and FULL JOINs, in single files and in projects, on
PostgreSQL, MySQL, DuckDB and SQLite.

```pietto
query matched:
    from old_rows
    let new = new_rows
    full join new on same_value(old_rows.region, new.region) and old_rows.day == new.day
    select:
        old_id = old_rows.id
        new_id = new.id
```

Here `region` and `day` are `Int`. A FULL JOIN takes `same_value` between fields of the
types that it takes for `==`: `Int` alone in a single file, `Int` or `Float` in a
PostgreSQL project.

Before, a PostgreSQL or MySQL project took it in a few fixed statements and
refused the others with PIE-B1003 `join_on_expression_not_admitted`, and a
single file refused it in a FULL JOIN with PIE-B1000 (PIE-S2385 in `check`). A
DuckDB project refused it in every `on` (`query_shape_not_admitted`), and a
SQLite project refused it for `Date` and `Timestamp`
(`join_condition_not_admitted`). SQLite also takes it between two `Bytes`
fields, and in a project between two `UUID`, `Date` or `Timestamp` fields,
outside an `on`.

A `same_value` on a unique key does not show that a row matches at most one row,
as `==` does: an aggregate after the JOIN that needs this is still refused
(PIE-S2381, in a project PIE-S2333).

**The PostgreSQL SQL of these JOINs changes.** PostgreSQL cannot hash or merge a
JOIN on `IS NOT DISTINCT FROM`. A `same_value` between the two inputs, alone or
under `and`, is now written
`((a IS NULL) = (b IS NULL) AND COALESCE(a, 0) = COALESCE(b, 0))`, with a
constant of the type in place of `0`. The rows are the same. A `same_value`
under `or` or `not`, or beside a literal, keeps its SQL. In a single
file, a `Text` field over a PostgreSQL column of another type, such as an enum
or `uuid`, now fails on the server in such an `on`.

A MySQL FULL JOIN without an `==` finds the unmatched rows of its right input by a
generated value beside the left input, because a matched row can have only NULL
keys there. MySQL keeps `<=>`.

**MySQL no longer keeps a pair of NULLs that an `==` rejects.** MySQL 8.4 drops
`a = b` where it looks `b` up in an index by `a <=> b`, so a statement with both
`same_value(t.a, r.a)` and `t.a == r.a`, in a JOIN, a `where` or an `any(...)`,
could return rows whose two values are NULL, or with batched key access a NULL
beside a 0. Where a statement compares two fields by `==`, `!=` or `in`, and one
of them can be NULL, each `same_value` of two fields of the same type is now
written `(COALESCE(a) <=> b AND a <=> COALESCE(b))`. Such statements that were
accepted before change their MySQL SQL, and their rows where MySQL was wrong.

An asof JOIN keeps its fixed `on` (PIE-S2336). MySQL R2 `save_recoverable` and
`recover` refuse a query with `same_value` in an `on` with PIE-R1004
`recovery_form_not_admitted`.

### Refuse the text after a stray `END` in the review tools

`pietto-import` read a SQL file only up to an `END` that stands behind a
complete statement, without saying so: `scan` listed
`SELECT a FROM t END; DROP TABLE t` as one query, and `review-plan` compared
only that query. `scan` now gives such a file the status `sql_syntax`, and
`review-plan` refuses it with `sql_syntax`.

### Test the limits of a statement before its text is written

A short file could make the compiler use gigabytes of memory, or abort,
before it reached the refusal that a limit promises. On SQLite some accepted
statements failed at `Connection.execute`. Each limit is now tested before
the text or the copy that passes it is made, and its message names it.

| Case | Before | Now |
| --- | --- | --- |
| 500 columns that each read a checked chain of 320 operations, SQLite | abort above 4 GiB | `PIE-B1000` with 196 MiB |
| 100 columns of 12 nested `lpad`, PostgreSQL | abort above 4 GiB | `PIE-B1000` with 177 MiB |
| a `def` with 200 long numbers called 1,500 times, `emit-sql` | 2.8 GB | the same SQL with 441 MiB |
| a `def` with 200 long texts called 1,500 times in a project, `emit-sql` | 4.4 GB and no answer in 4 minutes | `PIE-B1007` `generated_structure_limit_exceeded` in 11 seconds with 254 MiB |
| a `def` with a text of 900 KB called 3,000 times in a PostgreSQL or MySQL project, `emit-sql` | 5 to 8 GB | `PIE-B1007` with 240 to 277 MiB |
| the same in a DuckDB project | abort above 4 GiB | `PIE-B1007` with 244 MiB |
| a table of a DuckDB project with 1,500 such calls, of which the query reads one | 1.5 GB | the same SQL with 232 MiB |
| a `def` of 511 nodes called 6,000 times (131 KB), `check` and `emit-sql` | abort above 4 GiB | `PIE-S2399` with 962 MiB |
| a comparison chain in a conditional in another one, 18 levels (443 bytes) | 7 GB | `PIE-P1000` with 380 MiB |
| 40 files of a project that each nest 13 such levels (20 KB), `check` and `emit-sql` | 1.8 GB, and abort above 4 GiB | `PIE-P1000` with 267 to 289 MiB |
| a `check` block whose condition reads an output of 900 values 20,000 times (63 KB) | abort above 7 GB | `PIE-S2399` with 97 MiB |
| SQLite, ranges, guards or key tests past what its parser holds open | SQL that SQLite refuses with `Recursion limit` | `PIE-B1000`, which names the 2,500 places |
| SQLite, a long `where` with JOIN conditions or key tests in a `having` | SQL that SQLite refuses with `Expression tree is too large` | `PIE-B1000`, in a project `PIE-B1007` `generated_structure_limit_exceeded` |
| `export-queries` past the 16 MiB document limit, with a null-safe JOIN, `Float` arithmetic or a `Float` group key on MySQL | a defect in Pietto | `PIE-B1007` `artifact_byte_limit_exceeded` |
| `export-queries` of a query whose module holds many short comments | refused, as the formatted text passes 1 MiB | exported |
| `lag(1)` and the other value windows over a literal, PostgreSQL and MySQL projects | `PIE-B1001` `window_value_outside_pre_window_input` | `PIE-B1003` `window_value_not_admitted` |
| `mysql_rows` with `max_rows=1` and a result of one row | `PIE-R3004` | the row |
| `mysql_rows` closed after the one batch that held every row | `FAILED` without a primary error | `STOPPED_EARLY` |

`window_value_not_admitted` is a new detail word: give the window a field, or
select the literal under a name in an earlier table or query and read that
column. A `None` needs a type there, as `v = nullif(3, 3)` has for `lag(v, 1, 3)`.

A SQLite project statement whose `where` nests 981 to 1,000 levels together
with the JOIN conditions and key tests that SQLite adds to it ran before and
is refused now, as the count keeps 20 levels free for the nodes that SQLite
adds. A project statement whose plan holds more than 131,072 expressions is
refused before its contract is read, four times the 32,768 nodes that a
target allows.

Two limits are new. The expansions of one file or project add at most
1,000,000 expression nodes to it: those of `def`, `max(a, b)` and `min(a, b)`
calls and of the outputs that the conditions of `check` blocks read. Between
one and two million, some files compiled before with 1.2 to 3.9 GB of memory
and are refused now (`PIE-S2399`). A chain such as
`0 < (1 if 0 < n < 9 else 2) < 9` writes its inner operand twice; the chains inside
the copy of another chain write at most 200,000 expressions again in one file or
project; 14 levels in one value, or 13 levels in
each of three values, stay inside. Past it the file, and each later one of the
project that nests chains, is refused (`PIE-P1000`). A chain that holds no other
chain does not count. A `let` that holds a repeated call once, or an earlier
table for an inner chain or for the outputs that a condition reads,
keeps a program inside. Every other statement inside the limits keeps its SQL.

### Compare two types on MySQL without wrong rows

In a single file, a comparison of two types could silently give wrong rows on
MySQL 8.4, at default settings. MySQL rounded the value of one side to the type
of the other to look it up in an index, and then did not test it again: a row
with an `Int` 2 matched a `Decimal` 1.5, and one of `2024-02-01` matched a
`Timestamp` of `2024-01-31 23:59:59.5`. MySQL makes such an index itself for a
grouped, limited or otherwise stored table of a query, so tables without an
index were affected too.

SQL that an earlier version emitted for MySQL from a single file could do so
where it compares, in a WHERE, a JOIN `on`, a relationship, an `any(...)`, a
SELECT item or anywhere else:

| Operands | Tests | What could happen |
|---|---|---|
| `Int` and `Decimal`, two `Decimal` fields of different `p` and `s`, `Date` and `Timestamp`, or two `Timestamp` columns that keep different digits of a second | `==`, `in` with one option, a chain with one value as both bounds, and `not` of a `!=` or of a `not in` with one option | rows that do not match; a row that is missing under `not any(...)`, or joined to a wrong partner by an outer JOIN |
| two numbers as above, in a JOIN or an `any(...)` | also `same_value` | the same, where one number has more digits than the other side's type: `25000000000` matched `9999999999.99` |
| `Int`, `Decimal` or a `Float` that a table computes from them, such as `amount = cents * 0.01`, and a `Float` field | every test | rows that do not match and missing rows, for whole numbers beyond 9007199254740992 and for a number of more than 15 digits |
| a `Float` that a table computes from `Int` and `Decimal` values, and an `Int` | as in the first row | the same as there |
| an `Any` field and any of these types, or another `Any` field | as for the types that the two columns store | the same as for those types |

Emit the SQL of such a query again and run it in place of the old one, and
check results that you took from the old one. Dropping an index does not
repair the old SQL. PostgreSQL, SQLite and DuckDB SQL was right, and so was the
SQL of projects, which refused a comparison of two types on MySQL. This release
opens some of them there, in forms that lose no test.

The new SQL carries a second test that MySQL cannot drop, such as
``a = b AND a <= b AND a >= b`` for two numbers,
``a = b AND CAST(a AS DATETIME(6)) = b`` for a `Date` beside a `Timestamp` and
``a = b AND COALESCE(a = b)`` for an `Any`, with ``(a = b) + 0`` in place of the
COALESCE beside a LEFT, RIGHT or FULL JOIN. It still uses the index. A number
beside a `Float` is now written `CAST(a AS DOUBLE)`, so MySQL no longer uses an
index of `a` there; one of the `Float` column still helps. Any other comparison
of two types keeps its SQL, but for the literals below, and so does one that MySQL never
answers from an index, such as the condition of `1 if a == b else 0`, unless a `Float` is in it. A
`nullif` is such a comparison too: `nullif(cents * 0.01, ratio)` with a `Float` field
`ratio` now reads its first value as a DOUBLE and gives one, as in PostgreSQL. A number
literal below 0.0001 or from 10000000000000000.0 on beside an `Int`, a `Decimal` or an
`Any` is now written in digits: MySQL reads `1e-07` as a DOUBLE and `0.0000001` as a
DECIMAL. A second test makes a statement longer: one that was close to the limit of
100,000 expression nodes can now be refused with PIE-B1000.

Two cases need a change on your side. Declare a field `Float`, not `Any`, where
its column stores a DOUBLE and you compare it with an `Int` or a `Decimal`; the
SQL cannot protect it otherwise. And run SQL that compares two `TIMESTAMP`
columns in a session with `time_zone = '+00:00'`: MySQL compares them as local
times, so the hour that a zone repeats at the end of daylight saving time gives
rows that depend on the index. Details:
[comparisons of two types on MySQL](language.md#mysql-comparisons-of-two-types).

### Dates through every JOIN, and window defaults over computed columns

A project query may read a `Date` through a CROSS JOIN, a PostgreSQL FULL JOIN
and a `where any(...)` or `not any(...)` filter before a JOIN, whatever other
fields its sources have:

```pietto
query later_days:
    from visits
    let c = customers
    cross join c
    where c.joined_on > visits.day
    select visit = visits.id, customer = c.id
```

This was refused (PIE-B1003 `field_meaning_not_admitted`) as soon as one of
the shapes had a `Timestamp` or `UUID` field, even one that nothing read, and
compiled without such a field. The refusal now follows from what the query
reads: only a `Timestamp` or `UUID` that it reads through a JOIN is refused
beside a CROSS JOIN or such a filter, as before. A `let` with `capture` lines
counts the fields that it names, no longer every field of the captured input. The
hint no longer names `Date` or captured inputs.

`lag` and `lead` take a default, and offset 0, over a computed column of an
earlier table, as in `lag(v, 1, 0)` where `v = amount + 1`, in single files and
projects on PostgreSQL and MySQL and in DuckDB projects. The check refused them
with PIE-S2104 `value type must be concrete`, although only whether the column
can be null was unknown, not its type. The result's nullability is unknown too,
and `explain` and the columns of `emit-sql` say so, as they do for `v`; the
columns of `emit-sql` for a DuckDB project say true or false for both. Every
later query reads the result like any computed column.

A project query that selects a collected list in a relation `let` whose body has
a JOIN ended the compiler with a panic. It is PIE-S2805 at the field, with the
way: select the list in the table or query itself. A `group by` of such a list in
a relation `let` ended in a panic too, and is PIE-S2805 at the key.

A project query ended the compiler with a panic where the argument of an aggregate
window broke a rule of its own expression, as `max(amount == None)` beside a JOIN
does. It reports what a single file reports, here PIE-S2315.

The SQL of queries that compiled before is unchanged.

### Return the right rows on MySQL from a JOIN beside a joined top-k `let` or an asof JOIN

MySQL 8.4.12 could return wrong rows, without an error, for SQL that earlier
versions wrote as VERIFIED: values of another row, and rows repeated or lost.
Three conditions met:

- the query joins a `let` with `capture` lines and a `limit`, or one without a
  limit that selects a value of a field and another relation, such as
  `known = customer_id in known_ids`; or it is a single file with an `asof` JOIN;
- another `inner join` or `cross join`, or an `any`, `exists` or `in` that a
  condition requires, stands beside it: in the same query, in a table that it
  reads or in a query that reads it. A `left join` or `right join` counts too
  where a later condition drops its rows without a partner;
- MySQL runs that other JOIN without an index, and the columns that it holds in
  memory outgrow `join_buffer_size`, 256 KiB by default.

MySQL adds bytes of its own to each row in memory. At the default settings the rows
were right with 5,500 rows in each table and wrong with 6,000 where the query read
two integer columns of each, about 100 KB of values; with wider rows or a smaller
`join_buffer_size` it can begin sooner. Here each order gets the two lowest
offers for the kind of its part. With 40,000 orders and 40,000 parts MySQL
returned 76,538 rows instead of 53,270:

```pietto
query order_offers:
    let lowest:
        capture parts
        from offers
        where offers.kind == parts.kind
        select price
        order by price
        limit 2
    from orders
    inner join parts on parts.id == orders.part_id
    let l = lowest
    left join l on True
    select id = orders.id, price = l.price
```

If you keep SQL from an earlier version, or a view made from it, emit it again. A
result saved from such a query may be wrong too. PostgreSQL was right.

Look at the last SELECT of each view that you make from MySQL SQL. Where it joins a
`LATERAL (...)` that ends in a `LIMIT`, the view must end in `HAVING TRUE`, or after
an `ORDER BY` in `LIMIT 18446744073709551615`, before another query JOINs it or
reads it in `any`, `exists` or `in`: MySQL merges it into that query, and Pietto
cannot tell a view from a table. An `asof` JOIN is such a table, and so is a `let`
that Pietto itself ends in `LIMIT 18446744073709551615`, as it now does where a
`left join` reads one that selects a captured field or a computed value and neither a
field of its own table that is never `None` nor one that the `on` compares.

In projects and single files MySQL SQL now keeps the two apart: the relation with
the other JOIN ends in `HAVING TRUE`, or in `LIMIT 18446744073709551615` where it
has an `order by` or a later condition drops rows of an outer JOIN in it, and in a
single file it can be a derived table `__pietto_chain`. MySQL stores its rows first: with 100,000 rows in
each table, queries took 0.8 to 2.6 times as long, and the first ten rows of an asof
JOIN that an index had served 0.5 seconds instead of 8 milliseconds. Without an index
a `left join` whose rows without a partner a later condition drops can take far
longer where the joined table holds an `any` or a JOIN, more than 60 seconds instead
of 9 in one case: write `inner join` there, which returns the same rows. Other MySQL
statements, and those for other targets, keep their SQL.

The project emission JSON has one additive `ranges` role for it, the `syntax`
role `kept_apart`.

In a single file each `__pietto_chain` also counts toward the 64 nested SELECTs that MySQL
takes, so PIE-B1000 now refuses a chain of more than about 30 such relations, each
read through the next. Details:
[MySQL JOINs beside a LATERAL table](language.md#mysql-joins-beside-a-lateral-table).

### A `where` keeps a MySQL row from failing the statement

MySQL computes a value that can fail, such as `amount / quantity`, only for the
rows that the `where` of its relation keeps, also where a later relation tests
the value:

```pietto PIE-S2106
shape Order:
    id: Int
    amount: Int
    quantity: Int

source orders: Order = mysql.table("orders")

query rates:
    from orders
    where quantity != 0
    select id, rate = amount / quantity

query high:
    from rates
    where rate > 5
    select id, rate
```

MySQL merges `rates` into `high` and tests `rate > 5` first. With the errors that
this release adds for a zero divisor, a `Float` product or quotient that rounds to
zero, a date outside the calendar, a `Decimal` past its type and a text past the
server's packet, a statement would fail for a row that `rates` filters out, where
`0.2.7` returned the other rows. The SQL therefore computes such a value in `CASE
WHEN <the filter> THEN <the value> END`, in a project and in a single file. A filter
protects a value where the value reads every table that the filter tests. This covers
the `where` of the value's relation and of those before it, a test of one table in the
`on` of an INNER JOIN, and one of the table whose row the JOIN can leave out in the
`on` of a LEFT or RIGHT JOIN, also where groups, a window, a `distinct`, a set
operation, an outer JOIN or a `let` with a `capture` stands between the filter and the
test. A `having` in a single file keeps a group from failing the statement too: there
each output with such an error reads the group keys by `MIN`, and MySQL computes it
after the `having`.

In a statement with a LEFT, RIGHT or FULL JOIN the errors of an `Int` `/` or `%` and of
a `Float` `/` or `*`, and a `lower` or `upper`, have another form,
`IF(<failure>, <error>, 1) * (amount DIV quantity)`: through a CASE, MySQL would not see
that a later condition makes an inner JOIN of the outer one, and such a statement took up
to 1,500 times as long. A row that the filter removes has a value that is computed with
zeros there: it neither fails nor makes MySQL warn, and `mysql_rows` would refuse a
result with a warning. With these forms the median of about 1,650 statements that were
timed, with and without indexes, takes as long as before, and none of these more than
about twice as long by these forms. A value that MySQL computes for each joined row, such
as `t.amount / r.quantity` of both tables of a JOIN, an INNER one too, takes longer where
a later relation tests it: over two million joined rows it took 2.3 to 6.3 times as long
as in `0.2.7`. In a single file the factor gives a `sum` or the `Text` of such `Int`
quotients, and a `Float` quotient that MySQL computes as a DECIMAL, a column type with
more digits; their values are the same.

A filter that tests a table which the value does not read, or reads another relation
(`any`, `in`), a parameter or `now()`, that stands in the `on` of a FULL JOIN, or that
tests a captured column in a `let` with a `capture`, is not enough: whether the
statement fails then depends on MySQL's plan. The same holds for a value that is
computed after a LEFT JOIN of such a `let`, and for a test in the same `where` as the
value, `where quantity != 0 and amount / quantity > 5`, if a JOIN compares `quantity` with
a column of another table. An `Int` or `Float` `+` or `-`, an `Int` `*`
and a result past the largest `Float` fail by MySQL's own error, as before, and no filter
in an earlier relation is enough for them. Write the conditional there,
`amount / quantity if quantity != 0 else None`. The language page lists [which
filters are enough](language.md#filtered-values), and what PostgreSQL and
DuckDB, whose SQL is unchanged, do.

Other statements keep their SQL: those without such a value behind a filter, and those
where no condition and no `having` reads one. A statement with the CASE is longer, and a
CTE that it reads can have more columns: `kept`, one for each set of tables that its
filters test, and beside an outer JOIN `bare1`, `bare2`, ..., a value computed with zeros.
Where the condition stands above groups or a window, `kept` is also their last key, with
the same value in every row. The filters count for the size limits: a chain of relations
that each filter their rows and divide the last one's column is refused up to three
relations sooner, and up to six where each filter divides that column too (PIE-B1000, or
PIE-B1007 in a project), and so are many tested values through long filters. A filter that
is costly to test, such as `matches`, is tested once more for each such value.

| Surface | Before | Now |
| --- | --- | --- |
| MySQL SQL of an `Int` `/` or `%`, a `Float` `/` or `*`, an `add_months`, an `lpad` or a checked `Decimal`, behind a filter, that a later condition reads | the value | `CASE WHEN <filter> THEN <value> END`, or beside an outer JOIN `IF(<filter>, <value>, <value computed with zeros>)`; a CTE that it reads can have more columns, `kept` and `bare1` or `__pietto_kept` and `__pietto_bare` |
| MySQL, a single file, `group by a, b`, `v = a / b` and `having b != 0` | the groups | the groups; the SQL of `v`, as of each output with such an error beside a `having`, reads `MIN(a)` and `MIN(b)` |
| MySQL SQL of `lower` and `upper` in a statement with an outer JOIN | `LOWER(name)` | `IF(CHAR_LENGTH(LOWER(name)) < CHAR_LENGTH(name), ..., LOWER(...))`; `CASE WHEN` for the `IF` in any other statement |
| Project JSON, `ranges` of such a MySQL statement | the roles of the value | also `kept_open`, `kept_and`, `kept_then`, `kept_else`, `kept_close`, `kept_item`, `kept_alias`, `kept_scope`, `kept_qualifier`, `kept_column`, `kept_key`, `kept_all`, `kept_true`, `kept_missing`, `kept_missing_column`, `division_guard_minus` and `division_guard_differs` |

### Keep MySQL's INTERSECT and EXCEPT from failing by chance

At its default settings, a MySQL 8.4 statement with an INTERSECT or EXCEPT
can fail with error 1037 or lose its connection, by chance, once the set is
larger than 256 KiB and its texts have very different lengths: 48 of 6,114
statements did. Earlier releases of Pietto write such statements for `intersect`
and `except` relations.

Each MySQL statement with one, `distinct` or `all`, now tells the server to use
its older method, for that statement alone:

```sql
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on,hash_set_operations=off') */ ...
```

None of 6,120 statements failed that way. **The text of these statements changes**,
their rows do not. That covers the project output of `emit-sql`, `compile_query`,
bundles, the statements and guards of `mysql_rows`, and those that
`save_recoverable` and `recover` send. A statement without an INTERSECT or EXCEPT,
as one whose set holds a `Float`, keeps its text.

It takes about as long as before while MySQL's table for the set fits in
`tmp_table_size`, 16 MiB by default. Past that, narrow rows with few duplicates,
or with any number of them in an `ALL`, took 1.4 to 5.3 times as long (2.9 s in
place of 0.5 s for 400,000 rows of one `Int` on each side), and rows with a text
of 1,000 characters less time. A `tmp_table_size` that holds the table avoids
the cost
([the numbers](language.md#mysql-set-memory)).

Put the same hint into a statement that reads a view made from such SQL, because
MySQL drops the hint from the view's own body.

### Keep the condition of an outer JOIN on MySQL when a reader compares its columns

MySQL 8.4.12 could return rows that an outer JOIN does not hold, without an error,
where a later condition compares a column of the side whose row may be missing with a
column from outside that side by equality, and MySQL stores the rows between the two,
as it does for a FULL JOIN, `union`, `group by`, `select distinct`, windows, and an
`intersect` or `except` with a Float column. This query asks for the tickets of each
team's lead, once for each member whom the lead mentors, and MySQL returned the
tickets of every mentor:

```pietto
query result:
    from teams
    inner join people on teams.id == people.team
    full join tickets on teams.lead == tickets.person
    where people.mentor == tickets.person
    select team = teams.id, ticket = tickets.id
```

Released versions wrote such SQL too, in projects and single files, and default
settings of MySQL suffice for the wrong rows. Such an equality is now written
`mentor = COALESCE(person)`, in a single file with the column twice, which MySQL
moves into the relation as before without losing the JOIN's condition. In project
JSON the additive `ranges` roles `equality_coalesce`, `equality_coalesce_open` and
`equality_coalesce_close` name it. The statements of `save_recoverable` and `recover`
on `mysql_rows` have the same form where they need it.

**Emit such statements for MySQL again**: those with a LEFT, RIGHT or FULL JOIN whose
rows a later WHERE, ON, HAVING, QUALIFY or `any(...)` compares across the two sides
by `==` or `in`, or by `!=` or `not in` under a `not`. In a query over a FULL JOIN
that includes its own WHERE. SQL that you do not emit again keeps the defect, and an
index does not always prevent it. **Save such results again** if `save_recoverable`
or `recover` wrote them: over text columns of 250 or more characters, or of about
126 where the JOIN compares two of them, these could be wrong also where `execute`
was right. Other targets, and other MySQL statements, keep their SQL.

Pietto cannot tell a MySQL view from a table and does not write the form for two
columns of one source. Over a view that holds such a JOIN, such as one made from
Pietto's SQL, write it in the query: `mentor == coalesce(person, person)`.

Details: [MySQL equalities over the rows of an outer JOIN](language.md#mysql-equalities-over-the-rows-of-an-outer-join).

### Find both zeros of a `Float` where MySQL reads an index in order

On MySQL 8.4.12 a test of an indexed `Float` for zero could miss rows, without an
error, when the row holds `-0.0` and the test asks for `0.0`, or the other way
round. It did so where the statement also has an `order by`, a `min` or a `max`:

```pietto
query newest_free:
    from orders
    where discount == 0.0
    select:
        newest = max(id)
        orders = count()
```

With `-0.0` in every such row this gave a NULL and 0. MySQL looks a zero up in the
index by its bits there. It did the same for `x in (0.0,)`, `not (x != 0.0)`,
`same_value(x, 0.0)`, `x == 0.0 and y == x`, a header parameter that is zero, a range
such as `0.0 <= x <= 0.0` whose two bounds are one zero to MySQL, and a JOIN, an
`any(...)` or an `x in r` whose other side is one row. `save_recoverable` and `recover`
write SQL of their own for each page of a result, which had the fault too: the query
above was saved as a NULL and 0.

MySQL SQL of both modes, and that of those pages, now writes such a test as a range,
which compares the values and still uses the index, but for one of an ENUM or a SET and
for a test with an `any(...)` in an `any(...)`.

**Emit again** the MySQL SQL of each statement that has an `order by`, a `min` or a
`max` and

- tests a `Float` for equality with a zero, a header parameter, another column, a
  computed value or, in a project, a relation;
- holds a `Float` between two bounds, none of them a header parameter or a literal other
  than zero, such as `0.0 <= x <= y`;
- under `bind-safe`, tests a `Float` for equality with any literal that is a `?` there,
  for a run may bind a zero;
- in a single file, tests a column of a source without a shape for `0`, for a text that
  reads as zero, such as `"0"`, or for a number or such a text that another relation
  computes, or holds one between two such values.

All other SQL, that of tests such as `x == 5.0` among it, has the same bytes, and so has
the SQL of the other targets, which were right.

**Save again** each result that `save_recoverable` or `recover` saved from MySQL for such
a query: it can lack rows, or hold a wrong `min` or `max`.

| Surface | Before | Now |
| --- | --- | --- |
| `pietto emit-sql FILE --dialect mysql`, `x == 0.0` | `x = 0.0` | `(x >= 0.0) AND (x <= 0.0)` |
| The same, `o.x == t.x` | `o.x = t.x` | `((o.x >= t.x) AND (o.x <= t.x)) AND ((o.x + 0.0) = (t.x + 0.0))` |
| `emit-sql --project`, MySQL, `x == 0.0` | `(x = CAST(0.0e0 AS DOUBLE))` | `(x >= CAST(0.0e0 AS DOUBLE) AND x <= CAST(0.0e0 AS DOUBLE))` |
| The same, `x == wanted` of a header parameter, or a literal that `bind-safe` makes a `?` | `(x = CAST(? AS DOUBLE))` | `(x IN (CAST(? AS DOUBLE), NULL))` |
| A file whose source has no shape, `x == zero`, where a relation below computes `zero = 0.0` or `zero = "0"` | `x = zero` | `(x >= zero) AND (x <= zero)` |
| Both, `0.0 <= x <= y` | `x BETWEEN 0.0 AND y` | `(x >= 0.0) AND (x <= y)` |
| A project, `x <= wanted <= y` | `(CAST(? AS DOUBLE) BETWEEN x AND y)` | `(CAST(? AS DOUBLE) BETWEEN x AND y + 0e0)` |
| Both, `same_value(x, nullif(0.0, 0.0))` | `x <=> NULLIF(0.0, 0.0)` | `(x + 0.0) <=> (NULLIF(0.0, 0.0) + 0.0)`, in a project with `0e0` |
| Both, `coalesce(x, 1.5) == 0.0` | `COALESCE(x, 1.5) = 0.0` | `(COALESCE(x, 1.5) + 0.0) = (0.0 + 0.0)`, in a project with `0e0` |
| Project JSON, the `ranges` of such a test | none of these roles | the `syntax` roles `float_comparison_bound`, `float_comparison_null` and `float_comparison_zero` |

MySQL now reads each row that holds the value, where the old plan read one key. So the
time grows with their number. On MySQL 8.4.12 over 500,000 indexed rows, `x == 0.0` with

| Rows that hold a zero | 400 | 50,000 | 400,000 |
| --- | --- | --- | --- |
| `max(id)`, before with a wrong NULL | 0.34 ms, 0.15 before | 18 ms, 0.13 before | 145 ms, 0.13 before |
| the latest five rows | 0.35 ms, 0.41 before | 20 ms, 20 before | 160 ms, 149 before |
| the same, for a header parameter | 0.36 ms, 0.43 before | 0.2 ms, 19 before | 0.2 ms, 150 before |

A header parameter, and under `bind-safe` a literal that is a `?`, pays this for each
value, not only for a zero: one text serves all values, and the old plan was right for
those that are no zero. Where no row holds `5.0`, `x == wanted` with that value takes 0.2 ms
before and now. Else:

| Rows that hold `5.0` | 400 | 50,000 | 400,000 |
| --- | --- | --- | --- |
| `max(id)`, index `(x)` | 0.3 ms, 0.1 before | 14 ms, 0.1 before | 110 ms, 0.1 before |
| the latest five by `created`, index `(x, created)` | 0.3 ms, 0.2 before | 18 ms, 1.5 before | 146 ms, 1.5 before |

So an index `(x, created)` no longer gives the latest rows of one `x` without a sort. A
literal such as `x == 5.0` that is no `?` keeps its SQL and its time.

A JOIN of 20,000 rows on an indexed `Float` takes 249 to 272 ms, 89 to 108 before;
without an index 314 to 331, 233 to 251 before. An `any(...)` that compares two `Float`
columns, and an `x in r` of a project, compare
[sums](language.md#mysql-float-equality) in every statement. An `x in r` beside an order
uses no index of `x` now: 17 ms for the latest five rows and 96 for the MAX, 0.3 to 0.4
before. A range of a header parameter, `lo <= wanted <= hi`, uses no index of `hi` now:
where that index found the few rows of 500,000, the latest five take 166 ms, 1.1 before.
One that starts with `lo` serves as before.

In a single file, a column of a source without a shape can be an ENUM or a SET, from whose
index MySQL reads no range. A test of one for `"0"` reads the whole table now: where 400 of
500,000 rows match it takes 160 ms on an ENUM and 220 on a SET, 2 before, and the latest
five rows 2 to 3 ms, 0.3 before. Give the source a shape that declares the column as
`Text`, and the test keeps `=` and its time. A test of a column of no stated type that
holds an `any(...)` within another `any(...)` is `COALESCE(a = b)`, which uses no index:
155 ms for 400 of 500,000 rows and 2.4 for the latest five, 2 and 0.5 before.

A test over a source table of `ENGINE=MEMORY` with an index on the `Float` can still
miss a zero. Details:
[Float values](language.md#a-float-equality-that-mysql-answers-from-an-index).

### Keep MySQL from losing rows of a JOIN between two indexes

**Emit such SQL again.** MySQL 8.4.12 and 8.4.13 can return wrong rows, without an
error and at their default settings, for a statement that reads a second relation under conditions
that are more than equalities, when that relation has an index on two of the
columns. For each row of the other relation MySQL then takes the rows that two
indexes have in common, and most often finds none. The statement returns too few or
too many rows. Earlier releases write such statements, from projects and from single
files. One gave 357 rows instead of 12,642.

A MySQL statement that MySQL could answer this way now turns that method off, for
itself alone:

```sql
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on,index_merge_intersection=off') */ ...
```

**The text of these statements changes**, and their rows are now those that the
other targets return. Emit again every saved MySQL statement that reads a second
relation, by a JOIN (`asof` too), `any`, `exists`, `in` or a captured relation,
unless its conditions, those of `where` included, are only `==` joined by `and`.
Examples:

- `on r.a == t.a or r.b == t.b`
- `on r.a in (t.a, t.b) and r.b == 1`
- `on r.a == 1 and r.k like "k1" and r.id > t.id`
- `where any(not (r.p or r.a is not None) and r.id > t.id for r in u)`

Not every one of them changes:
[the page](language.md#mysql-index-intersections) lists what Pietto looks for. The
others keep their text, and so do `change` statements. The change covers `emit-sql`,
`compile_query`, bundles, and the statements that `mysql_rows`, `save_recoverable` and
`recover` send. A result that an earlier release saved from such a query can lack
rows, or hold rows that do not belong to it, although its save says `COMPLETED`: save
it again.

**Some of these statements take longer**, also some whose answer was right. Over
200,000 rows most took 1.0 to 1.55 times as long as before. Where few rows meet both
tests and many meet each, as with `r.a == 1 and r.k == "k1" and r.id > t.id`, one
took up to 40 times as long: 2 s in place of 0.06 s. An index on both columns
together gives the time back
([what MySQL does and what it costs](language.md#mysql-index-intersections)).

Put the same hint into a statement that reads a view made from such SQL, because
MySQL drops the hint from the view's own body.

### Accept PostgreSQL 18.7 and MySQL 8.4.13 in place of 18.6 and 8.4.12

Pietto now accepts PostgreSQL `18.7` and MySQL `8.4.13`, and no longer `18.6`
and `8.4.12`. Coming from 0.2.7, take three steps in this order, for each of the
two that you use:

1. Update the server to PostgreSQL 18.7 or MySQL 8.4.13.1, which calls itself
   `8.4.13`. Pietto 0.2.7 refuses the new server, so first finish with 0.2.7 what
   still has to run there, such as a job that waits for `recover`.
2. Change the word in each emission contract. For PostgreSQL:

   ```json
   "target": {"family": "postgres", "release": "18.7"}
   ```

   For MySQL:

   ```json
   "target": {"family": "mysql", "release": "8.4.13"}
   ```

3. Compile each query again.

A query compiled with a contract that still names the old release is BLOCKED with
`PIE-B1003` `target_release_mismatch` and a hint that names the new one, such as
`the reviewed postgres release is "18.7"`. The new commands `pietto contract
draft` and `pietto contract check` refuse to read that contract, with
`emission_contract_schema` and exit code 2. `postgres_rows`, `postgres_adbc` and
`mysql_rows` refuse a server of the old release with `server_version_mismatch`
before a statement of the query runs. The move changes no SQL text and no JSON
key, only the release that the documents name.

Update a server that only runs SQL from an earlier Pietto as well. PostgreSQL
18.6 can return wrong rows for three outer JOINs with a constant test and for a
JOIN of a table with itself on a unique key, and 18.7 does not. MySQL 8.4.12 can
lose rows where a statement reads a grouped, DISTINCT, limited or windowed
relation twice, and 8.4.13 does not. Most other wrong rows on MySQL that
entries of this release name come from both, so compile that SQL again too.

What 0.2.7 stored stays bound to 0.2.7, as with every new version:
`load_bundle` refuses its bundles with `PIE-R1005`, and `recover`,
`open_saved_read` and every other call on a saved job except `inspect_job`
refuse it with `PIE-R1009` `job_code_mismatch`. The bytes are kept. An
environment with 0.2.7 still reads a stored result, which needs no server, but
it cannot run a bundle or a job on the new servers: compile the query again
instead.

The images behind the tests are in the
[support matrix](spec/support-matrix-v1.md#targets-and-accepted-releases), and
the rule for such a move is in the
[compatibility policy](spec/compatibility-policy-v1.md#target-releases-and-pins).

### Compare a `Date` or a `Timestamp` with texts on MySQL without lost rows

In a single file, a query for MySQL 8.4 could silently lose rows, or return
others than PostgreSQL does, where it compares a `Date` or a `Timestamp` with a
text:

| Query | What happened |
|---|---|
| two texts that spell one time in two ways: `coalesce(day, due) == "2024-02-01" and coalesce(day, due) == "2024-02-01 00:00:00"`, also with an equality between them, as in `day == "2024-02-01" and day == coalesce(at, seen) and coalesce(at, seen) == "2024-02-01 00:00:00"` | no row: MySQL compared the two texts |
| a text with a time beside a `Date`: `day == "2024-02-01 12:00:00"` | the time counted, where PostgreSQL reads the date alone |
| a text with an offset: `at == "2024-02-01 12:00:00+02:00"` | MySQL moved the time, where PostgreSQL drops the offset |

The new SQL writes such a text in the type beside it, as `DATE '2024-02-01'` or
`TIMESTAMP '2024-02-01 12:00:00.000000'`, with the value that PostgreSQL reads.
A query keeps its SQL where all its texts beside times are written in full and
alike, such as only `"2024-01-01"` and `"2024-02-01"`: those were right. Emit the
SQL of any other such query again, and check results that you took from the old
one. The same indexes serve the new SQL.

`"24:00:00"`, a second 60 and an offset such as `+02`, which MySQL refused with
error 1525, now work as in PostgreSQL. A text that is no full date or time, such
as `"Feb 1, 2024"` or `"2024-02-01 12:00:00 UTC"`, is written as before, and so
is one beside an `Any` field or a field of a source without a shape: declare the
field `Date` or `Timestamp`. The SQL of projects and of the other targets is
unchanged. Details:
[texts beside a `Date` or a `Timestamp`](language.md#mysql-texts-beside-times).

### Update serde in the Rust tests and the review tools

The Rust tests and the review tools in `tools/pietto-review` now build with
serde 1.0.230 in place of 1.0.229, which crates.io has withdrawn. The native
wheels do not contain serde.

### Run large PostgreSQL statements without JIT

PostgreSQL compiles a costly statement with JIT by default, and while it does,
neither the 10 second limit of a statement nor the deadline of the call can end
it. A statement of about 41,000 expression nodes over 10,000 rows took 200
seconds and 2.1 GB, and then failed.

`postgres_rows` and `postgres_adbc` now turn JIT off for a statement of more
than 1,350 nodes, for its transaction only. That statement runs in 3 seconds, and
a timeout or `cancel()` ends it at once. The [count](execution.md#jit-of-postgresql)
covers all expressions and what PostgreSQL compiles for each JOIN, subquery,
window, key of a `group by` and column of a `select distinct`: a query with 60
windows, which held a call with `seconds=2.0` for 14 seconds, passes it. The
check of a declared key and every smaller statement keep the setting of the
server and the account, and Pietto never turns JIT on.

Some statements below the limit still compile for long: one over a table of many
partitions for more than 10 seconds, as PostgreSQL compiles its expressions for
each partition, and [others](execution.md#jit-of-postgresql) for 2 to 7
seconds, such as a `union distinct` of 300 Decimal columns. Turn JIT off for the
account that sends such a statement: `ALTER ROLE reader SET jit = off`.

A large statement over many rows can take longer without JIT: eight sums of
conditionals with 1,544 nodes took 12.2 instead of 5.0 seconds over 40,000,000
rows. Split such a query where it reaches the 10 second limit.

No SQL text changes. If you run the SQL of `emit-sql` yourself,
[the language page](language.md#statements-too-large-for-the-server) says when
to run `SET jit = off` first.

### Keep MySQL's connection over an `in` list within an `any` of a grouped query

A single-file query that groups by an `any`, or whose `min` or `max` reads one
through a `let`, can hold an `in` list over a column of its own row:

```pietto
query q:
    from orders
    let late = any(
        orders.region in (1, 2) and visit.day > orders.day for visit in visits
    )
    group by late
    select late, n = count()

query worst:
    from orders
    let late = 1 if any(
        orders.region in (1, 2) and visit.day > orders.day for visit in visits
    ) else 0
    group by kind
    select kind, worst = max(late)
```

With an index on `visits.day`, MySQL 8.4.12 and 8.4.13.1 can lose its connection
over the SQL that earlier releases of Pietto write for the second query, at
default settings and with a few rows. At default settings MySQL refuses their
SQL for the first query with error 1055; without `ONLY_FULL_GROUP_BY` in its
`sql_mode`, or for some such keys beside the primary key, it can lose the
connection there too. MySQL SQL now writes the column so that MySQL reads it as a
value:

```sql
EXISTS (SELECT 1 FROM `visits` AS ... WHERE (COALESCE(`orders`.`region`, `orders`.`region`) IN (1, 2)) AND ...)
```

**The text of these statements changes**, their rows do not: the test is the
same one, and MySQL finds no row by it in either form. If you keep the SQL of
such a query, with the `any` in a key or in a `min` or `max`, emit it again: the
old text can still lose the connection.

The change covers `in` and `not in` with two or more options, wherever they
stand in the `any`, and MySQL SQL of single files alone. A list of one option, a
list over a column of the relation that the `any` reads, a list over a `Float`
column whose SQL already adds `0.0` to it, an `any` in a `where` or an `on`,
every `any` of a query without `group by`, and the SQL of projects, which
compute the key or the value in a relation of its own, keep their text.
([the form](language.md#relations-of-a-file-on-mysql))

### Save the rows that `execute` returns with `save_recoverable`

`save_recoverable` and `recover` do not send the query's own SQL. They read the
rows in pages, with statements of their own, and on MySQL those did not have every
rule that keeps the rows of the emitted SQL right. A save could hold fewer rows
than `execute` returns, or other ones, and end `COMPLETED`. Three kinds of query met
this on MySQL 8.4.12:

- One that tests a relation with a `left join` or `right join` and another JOIN
  in `any(...)` or `not any(...)`, at default settings where the tables have no
  index on the compared columns:

  ```pietto
  table scored:
      from t
      let top = u
      left join top on t.b == top.a
      inner join u on t.id == u.id
      select id = t.id, top_id = top.id

  query q:
      from t
      where any(s.id == t.a and s.top_id == t.b for s in scored)
      select id = t.id
  ```

- One whose page reads a relation that MySQL stores more than once, such as a
  `select distinct` or a grouped relation behind an outer JOIN. Its pages lost
  rows with `big_tables` on, failed with error 1112 at default settings, or lost
  their connection.
- An `intersect all` or `except all`: a save held other rows than `execute`
  returns, or ended `FAILED`, most often where the compared columns have no index
  or an input has a JOIN.

**If you saved the result of such a query from MySQL, save it again.** `execute`,
`save` and PostgreSQL returned the right rows.

A page now keeps these rules. It computes a relation whose JOINs MySQL would run
again for each row, or for each round of the recursion that pairs equal rows,
once, behind `LIMIT 9223372036854775807`, defines a relation that MySQL stores
once for each read, and compares with 0 a test that reads no field of the tested
row. The pages of every other query keep their SQL. On tables of 200,000 rows a
page of 10,000 rows took 1.4 times as long with a second definition of a grouped
relation. With a relation behind the LIMIT it took 4.2 to 4.6 seconds, where a
page took 0.2 to 0.6 before and `execute` takes 1 to 2: each page computes that
relation again, so save a large result of such a query with the largest
`batch_rows`, 4096, or with `save`.

On MySQL, `save_recoverable` and `recover` now refuse an `intersect all` or
`except all` of four or more inputs, and some with three or with another such set
inside, mostly where the inputs are JOINs. `0.2.7` took them. Their page would hold
too many relations: PIE-R1004 `refinement_resource_limit_exceeded`, before a
workspace or a connection. With three inputs of 40 rows a page took up to 18
seconds, where most took 2 to 4 before, and with two inputs, one of them a JOIN
with some hundred equal rows, 19 to 31 seconds, where it took less than one; a
statement has 10, and past them the attempt ends `FAILED`. `execute` and `save`
accept all of these queries.

`save_recoverable` and `recover` also compare the first page with the emitted SQL
before they open a workspace or a connection: how each value of the query is
written, and every other part of the emitted SQL. If a later version
gives the emitted SQL a rule that the pages do not have, they refuse the query
with PIE-R1004 `refinement_sql_not_admitted`, and `execute` and `save` accept it.
The CAST that a computed `Decimal` has since this release is a rule that they have:
a query with Decimal arithmetic can be saved recoverably, as before.

On PostgreSQL, `save_recoverable` of a `union all` with three or more parts now
works. Its first page failed, because PostgreSQL gives the first two parts their
types before it reads the third.

### Wait for a slow cleanup when a close handle is closed

`SaveCloseHandle.close()` and `RelayCloseHandle.close()` waited one second for
the retried cleanup, so a loaded machine refused them with PIE-R1009
`RUNTIME_CLOSE_UNJOINED` while the cleanup was still at work. They now wait up
to 60 seconds. A cleanup that fails again, or a relay that its sink blocks
again, is refused at once instead of after that second. The handle stays open
after a refusal, as before, and `close()` may be called again.

### Read every computed `Float` column as the type that MySQL gives it

A `Float` that a table of a single file computes from `Int` and `Decimal` values is a
`DECIMAL` for MySQL, and one computed from a `Float` field is a `DOUBLE`. The MySQL SQL
of this release depends on it: a number beside a `DOUBLE` is cast in a
[comparison](language.md#mysql-comparisons-of-two-types), and a
[`Float` key](language.md#mysql-float-keys) that is a `DOUBLE` is written `x + 0e0`.
Both now also hold for columns that MySQL makes a `DOUBLE` although every number
in them is a `DECIMAL`. With `half = age * 0.5` these are

- a `sum`, `avg`, `stddev`, `pstdev`, `variance` or `pvariance`, such as
  `pvariance(half)`;
- arithmetic on `None`, such as `half + None`, and a `coalesce` or conditional with it;
- a number computed with a literal below 0.0001 or from 10000000000000000.0 on, such
  as `age * 0.00001`, and a `lag` or `lead` whose default is one, such as
  `lag(half, 1, 0.00001)`.

A `min` or `max` of `half` and `nullif(0.5, ratio)` stay a `DECIMAL`. Before, a
comparison of such a column with an `Int` beyond 9007199254740992 could lose or add
rows, and as a key it could show `-0.0` and `0.0` as two values.

An `any(...)` also casts such a `DECIMAL` where an `==` or `!=` computes it in place, or
an `in` or `not in` of one value: `any(r.cents * 0.01 == u.price for r in t)` is written
with `CAST((r.cents * 0.01) AS DOUBLE)`. MySQL stores the rows of `t` by that value and,
beyond 9007199254740992, could miss one that the `DOUBLE` of `u` equals. A `!=` needs it
because MySQL reads `not (a != b)` as `a = b`.

Projects, whose `Float` columns are all `DOUBLE`, and the other targets keep their SQL.

### Give an empty frame on MySQL over a relation of one constant row

On MySQL 8.4 a window whose frame leaves out the current row gave that row's own
value where the relation was one row that MySQL reads as a constant:

```pietto
query before:
    from readings
    where id == 3
    select:
        id
        earlier = sum(level) window(order by id rows between 1 preceding and 1 preceding)
```

With `id` the primary key, `earlier` was the row's own `level`; it must be None,
as on PostgreSQL. The same happened for `avg`, `min`, `max`, `first_value`,
`last_value` and `nth_value`, and a count was 1 instead of 0, for each `rows` or
`range` frame that ends before the current row or starts after it. One row by a
key that equals a constant, by an earlier `limit 1`, by an aggregate without
`group by` or by a JOIN on keys was enough.

MySQL SQL, single-file and project, now asks first whether a row lies on that
side: `CASE WHEN ROW_NUMBER() OVER w > 1 THEN SUM(level) OVER w END`, and
`LEAD(1) OVER w = 1` for a frame after the current row, with one window `w` for
both calls. A count has `ELSE 0`. Where a header parameter gives the offset, 0
holds the current row, and the SQL binds the parameter twice. Over a million
rows the test adds about a twentieth to a frame before the current row; one after
it takes 1.3 to 1.4 times as long over many partitions and 1.6 to 2.3 times over
one. Frames that hold the current row, other functions and the other databases
keep their SQL.

In project emission JSON such a window has the new `syntax` roles
`frame_row_open`, `frame_row_or`, `frame_row_call`, `frame_row_then` and
`frame_row_close`.

### Keep each group of a MySQL query where an index serves it

On MySQL 8.4.12 and 8.4.13.1, at default settings, a query with `group by`,
`select distinct` or `count_distinct` could lose groups without an error, or give a
`min` or `max` that is too small or too large, when the table has an index that
begins with the group's columns:

```pietto
query best_low_bid:
    from bids
    where coalesce(price <= 5, False)
    group by:
        item
    select:
        item
        best = max(price)
```

With an index on `(item, price)`, this left out each item that also has a price
over 5. With one on `(item, kind)`, `select distinct item` left out items under
`where kind in (1, 2) and (kind == 1 or item == 7)`. MySQL reads one key of each
group there, or one for each value of the list, and tests the conditions on the last
one alone. `save_recoverable` and `recover` write SQL of their own for each page of a
result, which had the fault too.

A `min` or `max` with `group by`, a `select distinct` and a `count_distinct` are
affected where the query, or a relation below it that MySQL merges into it, has a
condition other than these:

- a comparison of one column with constants, by itself or beside others under `and`;
- an `or` of such comparisons of the same column, with constants that its type holds
  exactly and without `is None` or `same_value`;
- a list or such an `or` as the one condition of its column: `kind in (1, 2)`, but
  not beside `kind != 2`, and for a `min` or `max` not beside a condition on the
  column that it reads, such as `price >= 39`, unless `kind` is in the `group by`.

So `coalesce(price <= 5, False)`, `price <= 5 or item == 7`, `price == cost`,
`kind % 2 == 1` and a `Bool` column that a relation computes from a comparison count,
whichever column they read. A long chain such as `x != 1 and x != 2` and so on
counts too: 500 of them lost groups with one such index, and 64 with 60 indexes. A
long `in` or `not in` list did not. A list with a text that is longer than the column
counts as well, and so does a range `low <= x <= high` whose `low` the column does not
hold. A single file does not know the column, so there each `or` or list counts that
has a number such as `25.1`, which a `FLOAT` column rounds, a time with a fraction of a
second, or any text but the empty one and one of a single ASCII character other than a
space or a point. So does each range there whose `low` is a negative number or, for a
`Timestamp`, a time before 1971 or from 2038 on. A query with another
aggregate, such as `count()` or `sum`, a `min` or `max` without `group by`, and a
query over a join were right.

MySQL SQL of both modes, and that of those pages, now writes `COALESCE(x)` for the
argument of such a `min`, `max` or `count_distinct`. That is `x`, but MySQL finds no
key of an index for it and reads the rows. Such a `select distinct` is now a GROUP BY
of its columns that counts the rows of each group.

**Emit again** the MySQL SQL of such queries, and **save again** each result that
`save_recoverable` or `recover` saved from MySQL for one: it can lack groups. All
other SQL has the same bytes and keeps its fast read of the index, and so has the SQL
of the other targets, which were right.

| Surface | Before | Now |
| --- | --- | --- |
| `pietto emit-sql FILE --dialect mysql`, the query above | `MAX(price)` | `MAX(COALESCE(price))` |
| The same, over an `INT`, `SMALLINT` or `TINYINT` column | the result has that type | `BIGINT` |
| The same, over a `FLOAT` column | `FLOAT` | `DOUBLE` |
| `emit-sql --project`, MySQL | `MAX(price)` | `MAX(COALESCE(price))`, of the same type as before |
| Both modes, `count_distinct(item)` with such a condition | `COUNT(DISTINCT item)` | `COUNT(DISTINCT COALESCE(item))` |
| Both modes, `select distinct item` with such a condition | `SELECT DISTINCT item ...` | `SELECT item ... GROUP BY item HAVING COUNT(*) > 0`, of the same type |
| Project JSON, the `ranges` of such an argument | none of these roles | the `syntax` roles `aggregate_argument_coalesce_open` and `aggregate_argument_coalesce_close` |
| Project JSON, the `ranges` of such a DISTINCT | the role `distinct` | the roles of a DISTINCT with a `Float`, from `distinct_group_by` on, and the `syntax` role `distinct_having` |

The rows cost a scan. With 1,000,000 rows in 10 groups such a query now takes 0.2 to
0.3 s in place of less than 1 ms; with 100,000 groups it takes about as long as
before. The page below shows how to write it so that it keeps the fast read: group
by the column with the list too, then take the `max` of the parts.

A session that sets `range_optimizer_max_mem_size` lower than its default of 8 MiB
can still lose groups. Details:
[MySQL's groups over an index](language.md#mysqls-groups-over-an-index).

### DuckDB results under a memory limit fail with a Pietto error

Where the process may not take more memory, such as under `ulimit -v`, the
`duckdb_arrow` route ended in a Rust `PanicException`, which `except Exception`
does not catch. A result that finds no memory for its copy of an input is now
refused with PIE-R1999 `capture_copy_failed`, and a result no longer fails or
waits without end because Python cannot start another thread.

### A condition on a sum still makes an inner JOIN of a MySQL LEFT JOIN

A MySQL project writes a computed column of the side of an outer JOIN that can
have no row as ``IF(`m1`.`c0` IS NULL, NULL, `m1`.`c1`)`` where the column could
otherwise keep a value there
([Keep computed columns None](language.md#mysql-project-values-behind-an-outer-join)).
Behind a LEFT or RIGHT JOIN, a column that is None wherever the fields that it reads
are is a plain column again, as in `0.2.7`, since MySQL computes None for it there:

```pietto
query margins:
    from items
    select order_id, margin = price - cost

query all_orders:
    from orders
    left join margins on margins.order_id == orders.id
    select orders.id, margin = margins.margin

query good:
    from all_orders
    where margin > 5
    select id, margin
```

MySQL then sees that `margin > 5` drops the orders without an item, plans an
inner JOIN and can start from the smaller table. A condition on a column with the
`IF`, such as `coalesce(price, 0)`, keeps the outer JOIN and can take much
longer; the language page lists both kinds. The same holds for a joined relation with a
filter and no column that is never None, where a value above the JOIN can fail, such as
`1000 / coalesce(k.fee, 0)` or `add_months(k.paid, 1)`: MySQL stores its rows first, with
each value of them, also one that nothing reads, so that the statement does not fail for
a row that the filter removes. With such an `add_months` a statement over 2,000 and
20,000 rows took 1.6 s in place of 0.05 s. Select its key as well to avoid that.

### Compare two source contracts offline

The standalone Linux tool accepts `pietto-import compare-contracts BEFORE
AFTER [KEYS]`. It reports source and field changes and flags affected
keys in a supplied baseline list. Without that list, key evidence stays
unknown. An ambiguous snapshot or an unknown key member is refused.
The tool reads no live schema and makes no changes to either input.
Build it from a checkout separately from the Python package.

### Import positional grouping and typed integer sums

The Linux review tool can translate complete column lists on PostgreSQL
CTEs, `COUNT(1)`, selected signed integer casts, and valid SELECT positions
in grouping and ordering. A group position must identify a direct column.
Bare PostgreSQL `SUM(bigint)` still has a different result type. On DuckDB
the tool also accepts an unquoted `region` column in direct projections
and filters. A candidate still needs independent review. The installed
Pietto CLI and the wheel dependencies are unchanged.

### Known limitations of 0.2.8

MySQL can still give wrong rows, without an error, in these cases. 0.2.7 does the
same in each but the last, which it refused:

- **A negative bound with more decimal places than its column**, in a single file:
  `amount > -0.001` over a `Decimal(12, 2)` leaves out `0.00`. Write the bound with
  the column's places, here `amount >= 0`.
- **An `Any` field with an index in a JOIN or an `any`**, where its column holds dates beside an
  `Int`, or texts beside a `Decimal`. Declare the field with the type of its column.
- **A `left join` that compares one column with two columns of the earlier rows**,
  as `u.qty == c.tier and u.qty == c.id`, before a `right join`. Write the second
  test as `u.qty == coalesce(c.id, c.id)`.
- **A `Date` or `Timestamp` that `coalesce`, `max`, `min` or a conditional computes** from
  fields that are never None, behind a `left join` or `right join` in a single file:
  `where r.last <= "2021-01-01"` keeps the rows without a partner. Write
  `r.last is not None and r.last <= ...`, or use a project.
- **`first_value` beside `last_value` over one `let w = window(...)`** whose frame starts
  at the current row and ends two or more rows later, as `rows between current row and
  unbounded following`: `first_value` gives the last row of the frame. Write the
  `window(...)` out in one of the two calls.
- **`count_distinct` of a constant that an `any` makes None in every row**, as
  `k = 1 if any(...) else None`, gives 1, not 0; `count(k)` is right.
- **Two texts of a single file that differ only in case or accents**, as in
  `x = coalesce(b, "a")` and `y = coalesce(b, "A")` before `group by x, y`, or in
  `"A" <= a <= "a"` where `a` has an index, over a connection whose collation ignores case
  ([what to set with 0.2.8](https://github.com/MianliWang/pietto/blob/v0.2.8/docs/language.md#mysql-texts-of-one-statement)).
- **`replace` by a longer text** in a single file, below a `group by` or a window:
  MySQL cuts the text. [Use a project](language.md#expressions).
- **A total past 65 digits** in a single file, of a bare `Decimal` field, or of a
  `Float` field whose column holds decimals. Declare the
  [digits](numeric-types.md) of the column.
- **SQL that you run yourself.** A MySQL view drops the hint that Pietto's SQL starts
  with: put it into the statement that reads the view
  ([why, and which comparisons need more](language.md#mysqls-optimizer-switches)). Without it an
  `intersect` or `except` can fail with error 1037 or lose its connection. Keep
  `range_optimizer_max_mem_size`, `optimizer_search_depth`, `subquery_to_derived` and
  the engine of temporary tables at MySQL's defaults.
- **`nullif` of an `Int` and a `Decimal`** over `UNSIGNED` columns in a single file:
  `nullif(qty, price) * days` past signed 64 bits comes out 2^64 too small. Write
  `nullif(coalesce(qty, price), price) * days`.

Other limits:

- MySQL fails with error 1690 for a row that a `where` leaves out where that filter
  reads another relation, a parameter or another table
  ([which filters are enough](language.md#filtered-values)), and for the numbers that
  only `+`, `-` or an `Int` `*` take out of range. For a zero divisor 0.2.7 gave None
  and the statement went on.
- A MySQL statement that reads a stored relation twice can fail with
  [error 1146](language.md#mysql-relations-that-a-statement-reads-twice) while other
  sessions use up `temptable_max_ram`. Run it again.
- `save_recoverable` on MySQL can end `FAILED`, without a reason, where `execute` returns
  the rows: of a query with an `in` list, a conditional or `nullif`; of an `intersect all`
  or `except all` with some hundred rows, past the 10 second limit; and where a `Decimal`
  product passes its type in a row that a `where` leaves out. Use `save`.
- A `Decimal` divided by 0 with `/` gives None on MySQL, where PostgreSQL fails.
- An average of a `Decimal` has the places that each database gives it.
- 0.2.8 refuses [some programs](upgrading.md#programs-refused-now) that 0.2.7 took.

The [support matrix](spec/support-matrix-v1.md) names what is qualified, and
the [roadmap](roadmap.md) lists open work.

## Reviewing changes and migrating reports — 0.2.7

**Public alpha.** Pietto 0.2.7 adds checked changes, finite recursive
queries and more project SQL across the four targets. It ships as four
native wheels for CPython 3.13 and later. Check the
[support matrix](spec/support-matrix-v1.md) for the combinations with
receipts. Publication requires the matching files on the versioned GitHub
pre-release and on PyPI.

Jump to [upgrade steps](#upgrading-from-026), [exports](#export-postgresql-projects-to-cube),
[package fetching](#pietto-fetch-over-https), [SQLite](#sqlite-adds-joins-value-windows-and-expressions),
[DuckDB](#duckdb-arrow-supports-more-predicates-expressions-aggregates-and-joins),
[MySQL](#mysql-project-arithmetic-uses-native-decimal-widths),
[PostgreSQL](#compute-postgresql-integer-expressions-in-64-bits),
[capabilities](#check-whether-one-project-query-can-emit-sql),
[recursion](#express-graph-traversal-in-a-relation),
[changes](#review-changes-alongside-a-query),
[migration tools](#review-legacy-sql-and-dbt-reports-offline) or
[known limitations](#known-limitations-of-027).

### Breaking changes and repairs against 0.2.6

- Recompile from source after upgrading. Bundles and saved jobs belong
  to the installed code that produced them. Keep a matching environment
  with `pietto==0.2.6` for old state. There is no in-place conversion.
- Review generated SQL, diagnostic snapshots and result schemas.
  PostgreSQL can widen an integer before arithmetic. MySQL uses its
  native decimal result widths. Project checking can now warn about a
  filter dropping unmatched left rows or locate a missing sort key
  alongside an independent projection error.
- Verify package sources and update the [chain of dependency pins](project-package.md)
  when changing the graph. Pietto has no separate lock file. Check declared keys before relying on them.
  On PostgreSQL and MySQL, `verify_keys` defaults to false.
- Read the target-specific sections below before moving a query. A shared
  spelling can use different storage, precision, overflow and regular
  expression rules. The [compatibility policy](spec/compatibility-policy-v1.md)
  describes changes before the first stable release.

### Highlights

- Review DML and DDL next to the queries that use their shapes.
  `pietto check` checks a file, and `pietto emit-change` emits the SQL
  for one named change. No command applies that change to a database.
- Express a finite graph walk with an anchor, a step and an explicit
  choice between distinct results and bounded repeated walks.
- Explore project capabilities and use the new [examples](../examples/README.md)
  to compare generated SQL and emission contracts. PostgreSQL project
  rewrites require an explicit selection.
- Fetch pinned dependencies and export supported PostgreSQL projects to
  dbt or Cube. Separate [development tools](../tools/pietto-review/README.md)
  help review an existing warehouse, compare readers and inspect SQL
  migration candidates. Build these from the source tree.

### Upgrading from 0.2.6

Install `pietto==0.2.7` in a fresh environment with the extras your route
uses. Restart the editor server. Check the project, inspect emitted SQL
and compare results on representative inputs before running a replacement.
For changes to existing workflows see [Upgrading](upgrading.md).

### Export PostgreSQL projects to Cube

The alpha command `pietto export-cube --project ROOT --emission-contract FILE`
writes a YAML model to standard output. It maps sources to physical tables,
keeps VERIFIED SQL for tables and queries, and exposes fields as dimensions.
Map every source field in declaration order, even with `--kind source`.
A refusal leaves standard output empty. See [Cube export](spec/cube-export-v1.md)
for selectors, reserved names, text literal restrictions and an example
that adds a measure in a separate file.

### Package manifests are checked in linear time

Every command that loads a package, `check --project` and `pietto fetch`
among them, now checks the `[[assets]]`, `[[dependencies]]`,
`[[capability_requirements.entries]]` and `[[extension_signature_selectors]]`
entries of a package manifest, and the capability profile, fact, target and
overlay entries of a project's `pietto.toml`, in time that grows with their
number, where `0.2.5` took time that grew with its square: a manifest near
its 1 MiB limit, with about 18,000 assets, took seconds each time it was
read. The diagnostics do not change.

### A dependency's `source` and the package stream

A `[[dependencies]]` entry of a package manifest, in schemas 1 to 3, may now
name a `source`: an https location such as `https://pkgs.example/streams`,
under which the dependency's stream is the file named by its pin. Every
command that reads the package tree checks its spelling, and only
`pietto fetch --sources` reads the location. Two entries of one manifest that differ only in their `source` now
conflict, and the conflict names each `source` after the entry's resolved
path (`resolved='deps/geo' source='https://pkgs.example/streams'`).
[Projects and packages](project-package.md#laying-out-a-package-root-project)
gives the grammar and a standard-library script, `package_pack.py`, that
writes a package's stream: the one file whose SHA-256 is the package's pin.
A manifest without `source` reads exactly as before. `0.2.6` and earlier
refuse a manifest whose entry has a `source`, even in a package placed by
hand.

| Case | Before | After |
| --- | --- | --- |
| an entry with a valid `source` | `config_schema`: `Package manifest dependencies[N] contains unsupported key: source.` | accepted; only `pietto fetch --sources` reads the location |
| an entry with an invalid `source` | the same `config_schema` | `config_schema`: `Package manifest dependencies[N].source is not a valid https location: <reason>.`, or `... .source must be a string when present.` for a value that is not a string |
| two entries that differ only in `source` | the same `config_schema` | `project_path`: `Dependency conflict (non-identical dependency occurrences converge on one authority): ...`, naming each `source` |

### `pietto fetch` places pinned dependency packages

A new command, `pietto fetch --project ROOT --from DIR`, places each
dependency package of a `schema_version = 4` project whose directory is
missing, from the package's stream in a local directory: the file that
`package_pack.py` writes, named by the package's pin. `--from` may be given
more than once and is tried in order. Each stream must match its pin and
pass every rule that loading the package checks before anything is written;
fetch only creates, never overwrites, and on any refusal removes what the run
created. After the project loads as `check --project` loads it, fetch prints
`placed NS/NAME@VER at <mount> from <location>` or
`present NS/NAME@VER at <mount>` for each package. It writes text only, is
refused on Windows, and is kept alpha with the stream format and the
manifest's `source` key
([Fetching dependencies](project-package.md#fetching-dependencies)).

| Case | Before | After |
| --- | --- | --- |
| `pietto fetch ...` | usage error: `pietto: error: argument command: invalid choice: 'fetch' (choose from check, emit-sql, explain, migrate, fmt, lsp)`, exit 2 | the run described above; a refusal prints `pietto fetch: error: <kind>: <text>` (`fetch_location`, `fetch_content` or `fetch_destination`) or the loader's errors as `check --project` prints them, exit 2 |
| `pietto fetch --sources ...` without `--ca-file` | the same usage error | usage error: `pietto fetch: error: --sources needs --ca-file`, exit 2 |
| `pietto fetch` on Windows | the same usage error | `fetch_destination`: `pietto fetch is unavailable on Windows; place each package directory by hand.`, exit 2 |
| `pietto --help`, and the usage line of every error of the main parser | `{check,emit-sql,explain,migrate,fmt,lsp}` | `{check,emit-sql,explain,migrate,fmt,lsp,fetch,export-dbt,export-cube,capabilities,emit-change}`; `--help` also lists `fetch` with its help line |

### `pietto fetch` over HTTPS

`pietto fetch` now also takes https locations, `--from
https://pkgs.example/streams --ca-file ca.crt`, and with `--sources` fetches
a dependency that is in no `--from` location from the `source` of the entry
that declares it. Each GET is `GET <location>/<pin>`, one per connection and
one at a time, over TLS 1.3 or 1.2 verified against the CA file alone, with
no proxy, credential, cookie, compression, retry or redirect; only a 200 with
one `Content-Length` of at most 64 MiB is taken, a 404 or 410 moves on to the
next location, and the stream must still match its pin before any of it is
decoded. A GET has 60 seconds and the run 10 minutes, counted only while
fetch waits on the network. A `source` may name only a DNS name on port 443;
the CA file is the boundary for what it may reach
([Fetching dependencies](project-package.md#fetching-dependencies)).
GitHub release assets answer with a redirect, which fetch does not follow:
download them with `gh release download` or `curl -L` and pass the directory
with `--from DIR`.

| Case | Before | After |
| --- | --- | --- |
| `pietto fetch --from https://... --ca-file FILE` | usage error: `pietto: error: argument command: invalid choice: 'fetch' (choose from check, emit-sql, explain, migrate, fmt, lsp)`, exit 2 | the GETs described above; without `--ca-file`, `fetch_location`: `Location <LOCATION> is an https location; pass --ca-file.`, exit 2 |
| `pietto fetch --sources --ca-file FILE ...` | the same usage error | each dependency in no `--from` location comes from its declarer's `source` |
| a transport failure of `pietto fetch` | the same usage error | `fetch_transport`: the host is not resolved or connected, TLS fails (`certificate` or `handshake`), another HTTP status (3xx included), a malformed response (with its stage), the time limit, or an unusable CA file; exit 2, and nothing of the run is left |

### dbt models from a PostgreSQL project (alpha)

`pietto export-dbt --project ROOT --emission-contract FILE --prefix NAME
--output DIR [--module LOGICAL_MODULE] [--kind {table,query}] [--name NAME]`
writes the selected tables and queries of a PostgreSQL project as a new dbt
package ([dbt export](spec/dbt-export-v1.md)): one model
`<prefix>_<name>` per statement whose SQL is the statement's VERIFIED `sql`
after one `-- depends_on: {{ source(...) }}` line per relation it reads,
`models/_pietto_models.yml` with an enforced column contract and
`config.meta.pietto`, `models/_pietto_sources.yml` with the relations the
models read, and `dbt_project.yml` with
`require-dbt-version: [">=1.12.0", "<2.0.0"]`, written last. A statement
that ends in ORDER BY or LIMIT keeps it; its keys go into
`config.meta.pietto.order_by` and the model's description. The run writes
nothing on any refusal: a statement that is not VERIFIED, and every refusal
that `emit-sql --project --all` makes, print as there; the export's own
refusals print `pietto export-dbt: error: dbt_statement: ...` (exit 1) or
`dbt_input` (exit 2), among them query header parameters, an order key
outside the output, `collect` and `uuid` columns, names that are not
lowercase snake case or longer than 51 bytes, model names that dbt would
build over a relation of the contract, and characters that YAML or Jinja
would read; a tree over 64 MiB is `batch_output_limit`. It writes on Linux
and Windows and refuses on macOS with `batch_output_platform`. It is
witnessed with dbt Core `1.12.8` and dbt-postgres `1.11.0` on Linux x86-64:
a package that it writes parses offline and builds against PostgreSQL 18.6
as views and as tables, in dbt's default mode and under `--warn-error`,
each model holding the rows of its VERIFIED SQL
([support matrix](spec/support-matrix-v1.md#features-by-target)); no
other dbt minor or materialization is verified. It exports
no data tests, no `ref()` and no other dialect, and has no JSON output or
Python API. If several sources map to a physical table that a model reads,
the exporter checks the column names from all its contract mappings in
contract order, even if the model uses only one alias. An exact repeat
names one column. A case-folding collision or a forbidden column name
refuses the export with `dbt_input` (exit 2) before writing any files.
The command, the tree and its texts are alpha. `pietto --help`
and the main parser's usage and invalid-choice messages now list
`export-dbt`.

### Packages share a dependency that they declare alike

Two packages of a `schema_version = 4` package tree may now declare one
dependency: when their `[[dependencies]]` entries name the same namespace,
name, version and `sha256` and their paths resolve to the same
project-relative path, such as `deps/model` in the root's manifest and
`../model` in `deps/queries/pietto-package.toml`, the dependency is one
package, verified and checked once, and each of them imports it with its own
`package:` target. `check`, `emit-sql`, `explain` and `fmt` with
`--project`, `pietto lsp`, `pietto.compiler.compile_sql` and `compile_all_sql`,
and `pietto.execution.compile_query` read such a tree. `0.2.6` and earlier
refuse it as `project_path`
`Dependency diamond: ... the no-winner policy rejects deduplication.`, a text
that no command gives any more.

Entries that differ still refuse the tree, as
[Projects and packages](project-package.md#what-is-checked) lists: another
version or `sha256`, two directories for one namespace and name, one
directory at two project paths, or a package's second entry for the
dependency that differs from its first in path or `source`. Pietto selects no
version: two versions of one package in a tree stay refused. A conflict now
names every entry that reached the package, in the order the graph is
walked, then the conflicting one, where it named only the first and the
conflicting one; a stale pin in one of two entries is refused naming its
declarer, as its own `project_resource` when its entry is reached first and
as a conflict otherwise.

| Case | Before | After |
| --- | --- | --- |
| two packages declare one dependency alike | `project_path`: `Dependency diamond: ...` | accepted: one package with an edge from each |
| a conflict after a package accepted two entries | names the first entry and the conflicting one | names all three |

In the conformance corpus, the five cells of
`harvest-project/120f92471068713e` (`check --project` JSON and text,
`fmt --project --check`, and `explain --project` JSON and text), a tree whose
root module does not parse and whose packages share a dependency, now report
the root module's PIE-P1000 diagnostics (exit 1) instead of the diamond
refusal (exit 2); they stay registered differences from `0.2.3` (RG-PC-1,
RG-PC2-1, RG-PC2-3).

### Fetching a shared dependency

`pietto fetch` places a shared dependency once and checks every declaration
against the installed bytes. For a directory declared by the root it uses
the root's pin and, after all `--from` locations, only the root's `source`
with `--sources`. A conflicting coordinate or pin fails as `project_path`.

For a dependency declared only by other packages, the first declaration
reached supplies the source hint. Every root dependency leading to that
directory must allow its placement. A violation gives `fetch_destination`
and fetch cleans up its new entries. The
[shared model example](project-package.md#sharing-the-model-between-two-packages)
shows how to keep the pins aligned.

On Linux a missing parent declared by the root can also follow a nested
dependency using the [creation check](project-package.md#fetching-dependencies).
Fetch leaves pre-existing package directories untouched.

### `to_scipy_coo`: sparse arrays beyond 4,096

`pietto.interop.to_scipy_coo(batch, row, column, value, shape)` turns one
open `ResultBatch` into a canonical `scipy.sparse.coo_array` whose shape may
reach 2147483647 (`2**31 - 1`) in each dimension, where `to_scipy_csr` stops
at 4096: coordinates such as user and item ids. It admits what
`to_scipy_csr` admits, three distinct non-nullable fields, `Int` row and
column coordinates and an `Int` or `Float` value, and refuses everything
else in the same order, with the same messages but for its own name and
shape bound. Each record is one entry, in row-major order, with int32
coordinates and the value field's dtype; a repeated coordinate is refused
before SciPy is imported, never summed. The arrays share no memory with the
batch, and `has_canonical_format` is set only after Pietto has checked the
order of the built coordinates. A coordinate that two batches repeat is
summed by SciPy when you add their arrays; grouping the query by both
coordinate fields prevents it
([SciPy](interop.md#scipy)).
The function needs the `interop-scipy` extra, whose pin is unchanged, and it
is frozen from this release with the rest of `pietto.interop`; the other six
functions are unchanged.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `pietto.interop` | `__all__` and the module's docstring | six functions | seven: `to_scipy_coo` added; a difference from `0.2.3` (RG-P86-1) |
| `pietto.interop.to_scipy_coo` | a batch of admitted fields | `AttributeError` | a canonical `coo_array` |

### Declared-key checks on the PostgreSQL routes

`PostgresDeploymentPremise` takes `verify_keys`, keyword-only and `False` by
default. With `verify_keys=True`, an `execute()` attempt on `postgres_rows` or
`postgres_adbc` of a statement that joins sources and aggregates, an
aggregate window over JOIN rows included, checks every declared
`unique(...)` key of each source relation that it reads, under Pietto's `==`,
as the last step of opening: one `GROUP BY ... HAVING (count(*) > 1) LIMIT 1`
statement per key in the attempt's own READ ONLY transaction, before any
statement or batch. Two rows equal under a key fail the attempt with
`PIE-R2007` and `detail` `POSTGRES_SOURCE_UNIQUE`; the error carries no
value ([Declared-key verification](execution.md#declared-key-verification)).

On a duplicate, `failure.relation` gives the physical namespace and
relation as a pair and `failure.key_fields` gives the column names in
scan order. Both optional fields default to `None` and stay out of `repr`.

With the field off nothing changes: no statement is added, and the
premise's `repr()` is as before. A `verify_keys` that is not exactly a `bool`
is `PIE-R1002`, with the premise's `POSTGRES_DEPLOYMENT_PREMISE_SCOPE` or
`POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE` detail, before any connection, and
`save`, `save_recoverable`, `recover` and `relay_live` refuse a premise with
`verify_keys=True` with `PIE-R1002` `PREMISE_VERIFY_KEYS` before they open a
workspace, sink or connection. `0.2.6` and earlier have no such field there:
passing it raises `TypeError`.

**Upgrading Python snapshots.** Rebuild any application cache that used
Python pickle to store `Failure` objects from earlier versions. Such
objects may load without the two new fields and then raise
`AttributeError` during comparison or hashing. Pietto's saved results
and compiled bundles do not use these snapshots.

### Declared-key checks on `mysql_rows`

`MySQLDeploymentPremise` takes `verify_keys`, keyword-only and `False` by
default, as `PostgresDeploymentPremise` does. With `verify_keys=True`, an
`execute()` attempt on `mysql_rows` of a statement that joins sources and
aggregates checks every declared `unique(...)` key of each source relation
that it reads, under Pietto's `==`, as the last step of opening: one
statement per key in the attempt's own READ ONLY transaction, before any
statement or batch, with `COLLATE utf8mb4_0900_bin` on `Text` fields and a
`CASE` that groups a `Float` `-0.0` with `0.0`. Two rows equal under a key
fail the attempt with `PIE-R2007` and `detail` `MYSQL_SOURCE_UNIQUE`; the
error carries no value
([Declared-key verification](execution.md#declared-key-verification)).

Each check carries `MAX_EXECUTION_TIME` of the attempt's time left, at most
10 seconds, so the server ends it itself; a check that this limit ends is
`PIE-R3002`, or `PIE-R3001` once the attempt's deadline has passed. Under
`serializable`, InnoDB holds a shared lock on every row that a check reads
until the attempt's transaction ends; `stable` takes none.

On a duplicate, `failure.relation` gives the physical namespace and
relation as a pair and `failure.key_fields` gives the column names in
scan order. Both optional fields default to `None` and stay out of `repr`.

With the field off nothing changes: no statement is added, and the
premise's `repr()` is as before. A `verify_keys` that is not exactly a `bool`
is `PIE-R1002` with the premise's `MYSQL_DEPLOYMENT_PREMISE_SCOPE` detail
before any connection, and `save`, `save_recoverable`, `recover` and
`relay_live` refuse a MySQL premise with `verify_keys=True` with `PIE-R1002`
`PREMISE_VERIFY_KEYS` before they open a workspace, sink or connection.
`0.2.6` and earlier have no such field there: passing it raises `TypeError`.

### A WHERE test that drops unmatched rows in a project

An EXPLICIT_MODULES project now gets the single-file warning `PIE-S2383`
for one ordinary `left join` when a WHERE test such as `o.amount > 100`
rejects its unmatched rows. Project checking, compilation diagnostics and
the editor identify the first such test once per relation. A condition
in `on` can keep customers without a qualifying order. An `inner join`
makes the intent to keep only matches explicit. The warning itself changes
no SQL or exit codes. Its bytes count toward the document
and batch limits. A document near its limit may exceed it and trigger
the usual fallback or refusal. Conformance row `RG-R-12` covers the
text and JSON diagnostics of project `check` and `explain`.

### The `--rewrite-rules` option (alpha)

`emit-sql --project`, in both forms, takes `--rewrite-rules {off,v1}`, and
`compile_sql` and `compile_all_sql` take the keyword `rewrite_rules`, `"off"`
or `"v1"` ([rewrite rules](language.md#rewrite-rules)). `off`, the
default, keeps every byte of the default compile. A rule set asks for the
compiler's rewrites on PostgreSQL 18.6 project emission only. A PostgreSQL
emission with `v1` and no site of a `v1` rule gives the default compile's
JSON document, and its VERIFIED text output gains only the line
`rewrite_rules: v1` after its `literal_policy:` line. No JSON document gains
a member. The option, its keyword and values and its text line are alpha.

With a value other than `off`, a MySQL, DuckDB or SQLite emission is BLOCKED
with PIE-B1003 `rewrite_rules_not_admitted_on_target` at the statement,
beside its other blockers: on DuckDB and SQLite as rule 3a of their rule
tables, after `literal_policy_not_admitted_on_target`, and on MySQL after the
contract's `inconsistent_declared_scope` blockers and
`target_release_not_reviewed` and before every other blocker of the default's
document, alone for a statement that the default verifies. Its suggestion is,
on MySQL, `MySQL emission takes --rewrite-rules off only; rewrite rules are
reviewed for PostgreSQL 18.6`, and the same with `DuckDB` or `SQLite`. A value
outside `off` and `v1` is a `usage` error (exit 2), which `compile_sql` and
`compile_all_sql` return as its document; a single file, `check` and
`explain` report the option as an unrecognized argument, and
`compile_query`, `execute()`, bundles, jobs and relay take no such argument.

The help and usage texts that list the option change: `emit-sql --help`, the
project `--help` of both forms and the usage text of a text-format usage
error, fifteen corpus cells registered under PL.150 (2) (`RG-P88A-01` to
`RG-P88A-15`), and the signatures of `compile_sql` and `compile_all_sql`.

### Rule set `v1`: `not in` as guarded NOT EXISTS reads (alpha)

With `--rewrite-rules v1` (or `rewrite_rules="v1"`), a PostgreSQL 18.6
project emission writes each `x not in r` that rule R1 proves as three
NOT EXISTS reads of the same relation, `(NOT EXISTS (SELECT 1 FROM <block>
AS e<n> WHERE e<n>.<column> = x) AND NOT EXISTS (SELECT 1 FROM <block> AS
e<n> WHERE e<n>.<column> IS NULL) AND (x IS NOT NULL OR NOT EXISTS (SELECT 1
FROM <block> AS e<n>)))`, in place of `(x NOT IN (SELECT ...))`. WHERE keeps
the same rows ([rewrite rules](language.md#rewrite-rules), R1's law). Both
rules first check evaluation safety across the entire statement.
A remainder in an upstream projection, a row let or another WHERE test
can otherwise introduce a division by zero. When the check cannot prove
safety, the statement keeps its original SQL. R1 then proves a test that
is the WHERE's condition or one of its `and` conjuncts,
whose `x` is a field read or a literal written inline (no placeholder), and
whose `r` is a source or a chain of single-input projections with only row
lets and filters. All their expressions must be field reads or inline literals
because the NULL guard can run before the outer scan. Every other test
keeps the default compile's form. A rewritten
statement's JSON document differs from the default's only in its `sql` and
`ranges`, whose new roles are `not_in_match_open`, `not_in_match_equal`,
`not_in_null_open`, `not_in_null_close`, `not_in_empty_open`, `not_in_close`,
`not_in_from`, `not_in_where` and `not_in_sentinel`; a statement that the
default compile does not verify, or whose rewritten SQL would pass a
contract limit, keeps its default document. `off`, the default, changes no
byte.

### Rewrite rule R3: a DISTINCT over distinct input (alpha)

Rule set `v1` of `--rewrite-rules` (and `rewrite_rules="v1"` of `compile_sql`
and `compile_all_sql`) gains its rule R3
([rewrite rules](language.md#rewrite-rules)). On PostgreSQL 18.6
project emission, after the statement passes the evaluation safety check,
a `select distinct` whose input already carries a key over
the fields it compares, unique in every database state with NULLs equal, is
written as a plain `SELECT`: the keys of a GROUP BY, the row of a
`select distinct` below, the empty key of a `limit 0` or `limit 1` input, and
their images through the operators that keep them. A key that rests on an
authored `unique(...)`, one whose origin the compiler cannot trace, one that
the selection drops and the DISTINCT's own key never serve; such a DISTINCT
keeps its form, as does one over a GLOBAL aggregate, whose row carries no key
yet, and one over a GROUP BY whose input's declared key survives the grouping.
A fallible projection such as `1 % v` also keeps the original statement.
Removing DISTINCT could otherwise let LIMIT skip the division by zero.
The rewritten statement's JSON document differs from the default compile's
only in its `sql` and that SQL's `ranges`; a statement that the default
compile blocks keeps the default's document. With `off`, the default, nothing
changes.

### Deduplicate direct columns and compare Boolean values

Single files can use `select distinct` on direct columns of one typed
PostgreSQL, MySQL or SQLite source, including nullable columns and
aliases. Only visible keys can order the rows. All three admit `Bool`,
`Int` and `Text`. PostgreSQL and SQLite also admit `Float`, and PostgreSQL
and MySQL also admit `Date`, `Timestamp`, `Decimal` and `UUID`. MySQL
still reports PIE-S2334 for a `Float` column in this form.

SQLite single files can count distinct finite floats and filter with
inclusive ranges and `in` or `not in` lists of the same type. A NULL in
the list leaves a non-match unknown.

PostgreSQL and MySQL projects accept all six Boolean comparisons,
including `where paid == True`. Use `same_value(a, b)` to match two NULLs.

### MySQL projects can combine counts, group tests and window aggregates

MySQL project SQL now checks the operands of a conditional count,
`any` or `all` over a group, and multi-column `count_distinct` independently
of the surrounding query's exact layout. For example, a query can select
`sum(1 for r in group if r.flag)` beside `count_distinct(text, flag)`.
Only true predicates contribute to the count. On empty input the count
is zero, `any` is false and `all` is true. A distinct tuple can read
signed `Int`, `Bool` and binary-collated, non-padding `Text` fields.
A NULL in any position excludes that row from the distinct count.

Windows can count rows or a direct `Int`, `Date`, `Timestamp` or `UUID`
field, and take `min` or `max` of `Int`, `Date` or `Timestamp` fields.
An empty frame returns zero for counts and NULL for extrema. Pietto
casts window extrema of `SMALLINT` and `INT` to `SIGNED` so the result
has the same 64-bit representation through a derived table.
Several calls can use the same named frame with literal offsets. Pietto
keeps each use and its place in the literal policy during compiled replay.

When MySQL rejects a conditional count, group test, distinct tuple or
window aggregate, the suggestion points to the supported operands or
functions. A tuple containing a Decimal field still needs PostgreSQL.

### MySQL projects can truncate dates, shift months and reuse the statement clock

`date_trunc("month", d)` keeps a `Date`. Truncating a `Timestamp` also
supports hours and minutes and returns `DATETIME(6)`. Calls can nest.
`add_months(d, n)` uses MySQL's end-of-month rule, so January 31 moves
to February 29 in a leap year. `now()` and `date_of(now())` use the same
UTC statement time in SELECT expressions and WHERE predicates.

`lag` and `lead` accept static text defaults on a `VARCHAR` using
`utf8mb4_0900_bin` with NO PAD. The column's length and the literal's
UTF-8 byte length must each be at most 512. A larger result can change
the wire type when the query reads it from a derived table.

### SQLite adds joins, value windows and expressions

Use `select distinct` on direct Int, Text, Bool and Float fields of one
SQLite source or of supported joins. Repeated NULLs in a column compare
alike for DISTINCT. Projects compare Text byte for byte even on columns
declared with `NOCASE`. Single files assume `BINARY` collation.
`count_distinct` now accepts a finite Float field and ignores NULLs.

An inclusive range such as `1 <= amount <= 10`, and `in` and `not in`
lists, accept operands of one type. A NULL option keeps SQL's three-valued
logic. For example, `amount not in (1, None)` passes no rows.

Both SQLite entry points now emit conditional expressions, `coalesce`,
`nullif`, `same_value`, `concat`, `trim`, `contains` and `starts_with`.
Projects can also use `len`, `substr` and `replace` on text columns.
Single files need a literal text input for `len` and `substr`, and a
literal search string for `replace`, since SQLite can store embedded NUL.

Use `sign`, `Float` and `Text` on an Int, unary `+` on either numeric type
and unary `-` or `abs` on a Float. Signed integer literals include the
64-bit minimum. Project `count`, `min` and `max` also accept Int arithmetic
when every intermediate value stays in range. Windows can count Text
and Bool fields or average an Int field over a cumulative frame or a
whole partition.

SQLite projects can also use RIGHT, FULL and CROSS joins. Match two
Int, Text, Bool or Float fields of the same type using `==` or `same_value`.
Only `same_value` matches two NULL keys. CROSS pairs every row with
every row of the new input and takes no `on` clause.

Projects can use `lag`, `lead`, `first_value`, `last_value` and `nth_value`
with a direct field from one source. Projects also support `percent_rank`,
`cume_dist` and `ntile`.
Window offsets, positions, bucket counts and defaults must be literals.

The PIE-B1003 suggestions for unsupported query shapes, expressions and
aggregates describe the [SQLite project limits](spec/sqlite-project-v1.md#admission).

SQLite single files and projects can read `Bytes` from `BLOB` columns.
Test for NULL or compare two such columns with `==` and `!=`. The project
contract uses `sqlite_blob` storage and the `bytes` domain. The file route
returns Arrow binary data, preserving embedded zero bytes and empty values.

### DuckDB Arrow supports more predicates, expressions, aggregates and joins

- DuckDB Arrow projects can use `select distinct`, `count_distinct` of one
  or more direct fields, same-type field comparisons, Boolean tests,
  inclusive ranges and value lists. A multi-field count skips a row when
  any argument is NULL. A distinct result can order by selected fields.
- DuckDB also emits one level of [scalar expressions](spec/duckdb-arrow-route-v1.md#scalar-expressions)
  over fields or group keys, including date and time extraction, text
  operations, NULL handling, conditionals and integer conversions. Boolean
  calls can filter source rows. Refusal hints for relations, projections,
  aggregates and field types reflect these additions.
- DuckDB now proves integer signs, division and remainder from input ranges
  and widens exact Decimal operands before addition, subtraction or
  multiplication. Decimal results must fit 38 digits. `avg(Int)` casts
  inputs to `DOUBLE`. Float sums, averages, variance and standard deviation
  reject non-finite results with `DUCKDB_FLOAT_OVERFLOW`.
- DuckDB supports `right`, `full` and `cross` JOINs, plus both backward
  `asof` forms. The latest-row test keeps all latest ties when the
  declared key is unchecked. Outer joins preserve unmatched rows.
- `Bytes` and `Json` can be read directly and tested for NULL. Binary
  equality compares octets. JSON keeps its validated text, so `null`
  remains distinct from SQL NULL. `matches` uses DuckDB's regular
  expression syntax and character classes.

### MySQL project arithmetic uses native Decimal widths

Projects can combine signed integer fields, integer literals and typed
integer parameters with direct Decimal fields using `+`, `-` or `*`.
Decimal signs preserve the input precision and scale. Addition and
subtraction can also combine Decimal fields of different scales.

For `cash: Decimal(9, 2)`, `cash * 2` now reports `Decimal(29, 2)` in the
result schema, up from `Decimal(28, 2)`. The SQL stays the same. MySQL
assigns 20 digits to an integer cast to `SIGNED` and 19 to a `BIGINT`
column. A literal or parameter therefore gives `Decimal(23, 2)` for
`cash + n` and `Decimal(29, 2)` for `cash * n`. A `BIGINT` column gives
`Decimal(22, 2)` and `Decimal(28, 2)`. A result requiring more than
65 digits or 30 fractional digits is blocked with PIE-B1002.

### Comparisons and expressions beside a JOIN

PostgreSQL and MySQL projects allow one `None` bound on an inclusive
comparison chain. The result is false if the other bound fails and NULL
otherwise. Both targets recognize `Timestamp(6)` source fields with the
existing microsecond contract.

In MySQL projects a JOIN can read a filtered query whose predicate uses
a conditional. Aggregates over a JOIN can use calls such as
`count(lower(r.label))`. Changing a comment or adding an unrelated definition
leaves their SQL unchanged. The checks on a joined WHERE or ON still apply.

MySQL single files combining ASOF and FULL JOIN now tolerate whole-line
comments, blank lines, CRLF and repeated spaces in the query. Both the
source form and emitted SQL still have to match a qualified example.

### Compose MySQL text expressions

Use `concat(code, "雪", code)` with a bounded text column. MySQL projects
cast the result to the sum of the character bounds in the shared text
profile. A NULL argument makes the result NULL. Pietto checks the width
against the server packet limit before execution.

You can also use `lpad(code, 6, "0")` inside a filter or a query with
joins, ordering or a limit. A longer code passes through unchanged. Use
a row `let` to name a calculated input before padding it. The width must
be proven between 0 and 256.

### Project sources can return binary fields and JSON documents

Read `Bytes` on PostgreSQL, MySQL, DuckDB and SQLite. Test for SQL NULL
or compare byte fields for equality and inequality, including empty values
and embedded zero bytes. PostgreSQL, MySQL and DuckDB also support direct
`Json` reads and SQL null tests. The result carries the database's JSON
text. JSON `null` remains a present value.

Invalid storage declarations now list the new storage choices. The SQLite
single-file diagnostic for unsupported types identifies the field or
expression and its type. Error codes and source locations stay the same.

See the [project storage contracts](project-package.md) for the
corresponding representations.

### MySQL project rounding preserves ties and Decimal result widths

`round(price, 1)` rounds a Decimal halfway between two tenths away
from zero. Both literal policies return the same precision and scale,
including when a carry adds a whole digit. For example, rounding
`9999999.99` of type `Decimal(9, 2)` to tenths gives `10000000.0`.

`round(ratio)` rounds a Float field or literal to the nearest whole
number. A literal can have one leading sign. For example, `round(-2.5)`
gives `-3.0`. The generated formula reads the operand several times,
so a nested Float call stays blocked with PIE-B1003.

### MySQL projects accept typed UUID parameters

`where identifier == wanted` compares the binary UUID field with
`UUID_TO_BIN(?, 0)` when `wanted` is a UUID parameter. The field remains
unchanged, and each read binds the corresponding canonical UUID in SQL
order. A direct SELECT item can return a parameter as an Arrow UUID,
including a nullable parameter. The driver checks its parameter origin,
binary metadata and sixteen-byte width.

### PostgreSQL and MySQL support native regular expression searches

`matches(text, pattern)` now works in PostgreSQL and MySQL projects and
in MySQL single files. It uses PostgreSQL's `~` operator or MySQL's
`REGEXP_LIKE` with case-sensitive matching. A NULL input gives NULL.
Both operands may be project Text parameters. The selected engine
interprets the pattern at execution time. Pattern syntax and errors can
differ between engines.

### DuckDB projects can combine analytical queries

Use ranking, navigation and aggregate windows, derived tables, local
relations and set operations over Arrow inputs. Ordered frames retain
their bounds. UNION, INTERSECT and EXCEPT retain the requested ALL or
DISTINCT semantics. A nonempty typed VALUES relation can accompany an
Arrow source. Scalar subqueries return NULL for no rows and fail on a
second row. The [route specification](spec/duckdb-arrow-route-v1.md#admission)
lists the supported combinations, aggregates, types and remaining limits.

DuckDB also supports case-sensitive `like` and `not like`, UTC statement
time, calendar month shifts and rounding with ties away from zero. The
hints on refused relation and JOIN shapes now name the relevant limits.

### SQLite accepts more text, aggregate and join expressions

Single files and projects support native `lower` and `upper`, which
change ASCII letters only. For example, `lower("ÉCOLE")` gives `"École"`.
They also accept literal suffix tests, filtered counts, group `any`
and `all`, and ordered `string_agg`. Projects gain case-sensitive
literal patterns, bounded padding and more JOIN conditions.

A SQLite project may sum mixed signs when the compiler proves that
every partial sum fits. A bound can follow from a filter, a group or
partition key, or a declared unique key with a sufficiently small
domain. The file route checks supporting keys. A duplicate fails with
`PIE-R2007` and `SQLITE_SOURCE_UNIQUE` before the query runs. See
[SQLite project SQL](spec/sqlite-project-v1.md).

Conformance row RG-R-31 covers nested ASCII functions and the remaining
Date field refusal.

### MySQL projects keep unmatched rows and check integer frame sums

A [FULL JOIN](language.md#mysql-project-full-join) on supported field
equalities keeps duplicates and unmatched rows from both sides.
Integer window `sum` checks the signed 64-bit limits and `avg` converts
each input to DOUBLE. Both return NULL for an empty frame. Direct
finite DOUBLE fields support `stddev`, `variance`, `pvariance` and
`pstdev`. Overflow can fail the statement. Conformance rows RG-R-27
and RG-R-28 record the newly verified forms.

### MySQL projects can run typed VALUES without a physical table

SQL generation, query export and execution accept a verified VALUES
statement with no physical input. Deployment, session, parameter and
result checks still apply. Recovery still refuses VALUES with
`PIE-R1004`. Conformance rows RG-R-29 and RG-R-33 cover the table-free form
and the compile request. RG-R-30 records the remaining Float equality
refusals after the source blocker is removed.

### Decimal parameter declarations use the source type limits

`Decimal(p, s)` parameters accept up to 65 total digits with scale
from zero through the precision. Invalid declarations retain `PIE-S2353`
with the revised bound. SQL generation checks the selected target even
when a parameter goes unread. PostgreSQL project fields, parameters and
results may use all 65 fractional digits. DuckDB supports up to 38 total
digits. Result verification also rejects wider DuckDB decimal128 metadata,
even at scale zero. MySQL still limits scale to 30 and reports an unsupported
parameter at emission with `PIE-B1003`. An execution binding must fit
exactly. See [numeric types](numeric-types.md#choosing-a-precision-and-scale).

Conformance row RG-R-32 records the `PIE-S2353` message change for
invalid declarations in project checks and explanations.

### More integer calculations and window results

MySQL and DuckDB can emit more project arithmetic on signed 64-bit values.
Some previously blocked expressions now fail at execution if an actual
operand causes overflow. Aggregate inputs must preserve intermediate checks.
Very deep MySQL integer expressions that previously stopped at the range
check (`PIE-B1002`) can now reach the existing recursion limit (`PIE-S2006`).
DuckDB also accepts integer medians and the 0.5 quantile.
PostgreSQL and MySQL support more numeric inputs to window aggregates.

MySQL projects now support single-column DISTINCT and `count_distinct`
on a finite DOUBLE. Both treat `-0.0` and `0.0` as one value. A composite
DISTINCT key containing a Float remains unsupported.

MySQL recoverable execution keeps its existing eligibility rules.
Repeated column references such as `n + n` remain valid. When loading
a MySQL bundle, Pietto rejects a single read record reused in place of
two independent operands.

### Local queries with typed rows and calendar fields

A project can run a verified table-free VALUES query on DuckDB with
`access=()` or on SQLite with a checked file. SQLite projects also gain
[date and timestamp fields](spec/sqlite-project-v1.md#civil-dates-and-timestamps),
additional bounded integer calculations, window frames and ordered aggregates.
Use canonical text storage for the new calendar fields.

Both engines can read UUIDs, bind UUID parameters, compare UUIDs with
`==` or `!=` and test for NULL. Use 16 bytes in network order in Arrow
`fixed_size_binary[16]` inputs or SQLite BLOBs. Results use Arrow UUID.

### Run a query for each target

The [quick start](../README.md#quick-start) counts orders while keeping
customers without orders. The [examples](../examples/README.md) include
complete projects with contracts for order totals, running balances, wait
times and calendar fields. The guide identifies the commands that also
work with 0.2.6. Run them from the repository root.

### A file checks JOIN repetition from the aggregated value

In a single file, an internal `order by` key or a `string_agg` delimiter
could hide a JOIN that repeated the aggregated value. The compiler now
follows the value alone through `let` bindings when applying the
[fan-out rule](language.md#aggregates-and-grouping), as a project
already does. This can reject a previously accepted file with `PIE-S2381`.
The diagnostic still suggests how to aggregate in two steps.

| Aggregate | Over | `0.2.6` and earlier | Now | Project (unchanged) |
| --- | --- | --- | --- | --- |
| `string_agg(prod.name, ", ", order by lines.id)`, grouped by `lines.order_id` | `lines` joined to `prod` by its key | accepted | `PIE-S2381`: rows repeated by `JOIN prod`; match a unique key of `lines` in `on` | `PIE-S2333`, the same cause |
| `string_agg(prod.name, lines.sku, order by prod.id)`, grouped by `lines.order_id` | `lines` joined to `prod` by its key | accepted | `PIE-S2381` | `PIE-S2333` |
| `string_agg(orders.code, ", ", order by li.product_id)`, grouped by `orders.customer_id` | `orders` joined to its lines `li` | accepted, each code once per line (`A, A, B`) | `PIE-S2381`: rows repeated by `JOIN li`; match a unique key of `li` in `on` | `PIE-S2333`, the same cause |
| `string_agg("x", ",", order by orders.id)`, a value that reads no input | `orders` joined to `customers` by its key | accepted | `PIE-S2381` as for `sum(1)`: rows that a JOIN repeats; match a unique key of `orders` in `on` | `PIE-S2315` |
| `first(prod.name, order by lines.id)`, `last` alike, grouped by `lines.order_id` | `lines` joined to `prod` by its key | `PIE-S2334` | `PIE-S2381` alone, as `first(prod.name, order by prod.id)` already was | `PIE-S2333` and `PIE-S2334` |
| `first("x", order by lines.id)`, also `last` | `lines` joined to `prod` by its key | `PIE-S2315` | `PIE-S2315` and `PIE-S2381` | `PIE-S2315` |

Both modes continue to reject `first` and `last` over JOIN rows.

### Check whether one project query can emit SQL

The new [`pietto capabilities` command](spec/capability-report-v1.md)
reports project checking and SQL emission separately for a query in a
schema-version-2 project. Pass the same module, query name, dialect
(`postgres` or `mysql`) and emission contract as for `emit-sql`. The JSON
report identifies an unsupported MySQL FULL JOIN and preserves the locations
of all blockers. Execution and result reading remain unknown. The main
help and command-choice errors now list `capabilities`.

### Updated data frame extras

The `interop-pandas` extra now requires pandas 3.1.2. The `interop-polars`
extra requires Polars 2.2.0, which installs polars-runtime-32 2.2.0.
When upgrading Pietto, include the extras you use so the installer
updates their exact versions. The locked Matplotlib test environment
also moves to fonttools 4.69.1.

The database conformance tests use Psycopg 3.3.10 with libpq 18.7 against
PostgreSQL 18.6. The `postgres_rows` route still uses its built-in client.

### Composing row predicates

A `relationship` can now call a visible `relationship` with its own
shape-typed row parameters. Single files, explicit modules and package
projects accept these calls, including same-module forward references.
Imported predicates retain their defining scope. Row bindings and JOIN
proofs follow the expanded expression in its original clause.

PIE-S2604 reports invalid row arguments, shape mismatches, cycles and
excessive expansion. Existing scalar calls, diagnostic codes and command
output formats are unchanged.

### Percentiles accept a renamed field

A chain of row-level `let` bindings may give a field a shorter name for
`median` and `quantile`. For example, after `let w = orders.amount`,
`median(w)` reads the same column as `median(orders.amount)`. The direct
field's type and target requirements still apply. A computed value still
requires an upstream projection. The fraction in `quantile(w, 0.9)` must
still be a literal in the call.

### Grouped relationship parameters

You can now write `relationship same(a, b: Order): a.id == b.id`. The
roles bind in the same order as in `same(a: Order, b: Order)`. Both
forms keep their spelling through `fmt` and editor formatting.

Each group requires a shape. Duplicate parameters still give PIE-S2604.
Extra copies of shared shape names above 1,048,576 UTF-8 bytes per source
give PIE-P1000. See [relationship predicates](language.md#named-inputs-and-reusable-relationship-predicates).

### Hints for repeated aggregates

When HAVING or ORDER BY repeats a selected aggregate in a simple grouped
query, Pietto suggests its alias if exactly one matches. For example,
after `select revenue = sum(amount)`, the hint suggests writing
`having revenue > 0`. The editor, the CLI and its JSON `suggestion` field
share the hint. Diagnostic codes and source ranges stay the same.

### Compute a numeric row value inside min or max

You can write `min(amount + tax)` and `max(score * weight)` directly in a
grouped or ungrouped projection over one input of known shape. They follow
the numeric argument rules of `sum` and `avg`. The SQL target still checks
the expression's range. JOIN and window argument rules stay the same.

### Computed window keys

Over an ungrouped input without JOINs, write a row expression directly in a
window's `partition by` or `order by`, as in
`row_number() window(order by score + 1 desc, id)`. Scalar `def` calls,
named windows and windows in QUALIFY follow the same rules as explicit
row `let` keys. Existing restrictions on window arguments, frame bounds,
query parameters and target SQL still apply.

A deeply nested arithmetic key can now reach the normal row-expression
limits. A key that previously stopped at `PIE-S2103` may instead reach
`PIE-S2006` during SQL generation or `PIE-R1004` when preparing a
compiled query for execution.

### Either field can come first in an asof JOIN

In a single file or a project, you can write
`asof left join price on price.product_id == orders.product_id and price.valid_from <= orders.ordered_at`.
The key and time tests can each be swapped independently. An `asof inner join`
allows the same forms. The time test still comes last and includes an exact
match. A repeated key in either order still gives PIE-S2336.

### PostgreSQL DISTINCT in a single file

A table or query over one typed `postgres.table` source can now select
distinct `Int` columns, including nullable columns. For example,
`select distinct customer = orders.customer_id` returns one row for
each customer and at most one NULL. ORDER BY can name the selected
columns or their aliases, then LIMIT applies to the distinct rows.
A hidden ORDER key now gives PIE-S2340 at the key. Other single-file
DISTINCT forms and schema version 1 projects keep PIE-S2334.

### Typed VALUES and local relations in a PostgreSQL file

Single-file `check` and PostgreSQL `emit-sql` now accept fixed rows with
typed columns. For example, `values(id: Int, label: Text | None)` declares
an empty relation. Add a colon and indented rows for a nonempty one.
Duplicate rows keep their multiplicity. A typed `Float` cell preserves
the sign of `-0.0`. Invalid rows now receive specific VALUES diagnostics,
such as PIE-S2364 for `None` in an `Int` column.

A `let name:` block can name an intermediate relation inside one table or
query. Repeated reads share one CTE and the block produces no separate
statement. A cycle gives PIE-S2302 and an unused block gives PIE-S2359.
Keep `any(...)` filters in declarations without local relation blocks.
See [single-file relations](language.md#typed-values-and-local-relations-in-a-single-file)
for the limits. Files with non-PostgreSQL sources, single-file `explain`,
MySQL and SQLite emission and schema-version-1 projects keep PIE-S2345
and PIE-S2347. Captures, set operations and query header parameters still
require a project.

### Independent ORDER BY errors in project queries

In a simple query with a known input and unique output names,
`select id, y = nosuch + 1` followed by `order by k` now reports
PIE-S2102 at both `nosuch` and `k` when both fields are missing.
Writing `order by y` reports only the original error at `nosuch`.
This extra check covers bare keys in explicit modules and leaves
computed keys, joins, filters, bindings, grouping and windows alone.

### Project emission builds its source lookups and reads every module once per call

Each time project emission built or verified an owner's source map, seven times per owner, it
indexed the whole project's attribution (declarations, imports, facades, references and their
provenance) and read every module's syntax tree again, so in
`pietto emit-sql --project ROOT --all` (and the Python compile API's `compile_all_sql`) the
indexing and the reading grew with the square of the project. Both now happen once per call:
the attribution lookups are built with the project's attribution facts, every module is read
once, and the call's owners share them. The owner's decision PL.161 (9) allows this reuse of
the modules' reading inside one call only, so it ends with the call and is never kept across
calls. On Linux x86-64 with pietto-cli-core's standalone `pietto` binary,
`emit-sql --project ROOT --all` over 240 queries in eight modules takes 1.2 s instead of 3.1 s
in 0.2.6 and 7.3 s in 0.2.5, and over 480 queries in sixteen modules 3.4 s instead of 11.3 s
and 41 s; the installed command adds about 35 ms per command. A batch still grows faster than
linearly with the project: each owner's plan and source maps still read records of the whole
project. Every output is byte-identical.

### Reuse successful plan checks within one compile_query call

`compile_query` now shares one verification scope across SQL emission,
live template preparation and serialization. Only a successful check of the
same objects can be reused. A changed input or a new call requires a fresh
check. Execution attempts still have their own verification boundaries.

### Project checks share the inputs to layered JOINs

When a query joins two earlier queries with common inputs, project checking
and editor analysis can now keep each JOIN once. A plain projection no
longer builds a separate list of row-grain factors for every path through
those inputs. Each JOIN still distinguishes its left and right uses,
including their NULL extensions. A consumer that needs individual paths,
such as a grouped aggregate or IR verification, still reads the full
ordered list. Its size can grow exponentially with the number of layers.

### Project checks defer functional dependencies on keyed JOINs

A projection over a chain of keyed JOINs can now share the inputs to each
step's functional dependencies within one analysis. When a proof needs
those dependencies, Pietto maps them to that step's own fields in the
original order. Reading a later step no longer builds an index at each
earlier step. Compiled replay still verifies the complete facts and
indexes, and requests for all proofs still incur their full cost.

JOINs and their proofs no longer keep each other alive after a check or
editor analysis finishes. This applies even when no index was requested.

### Release shared inputs when a project check ends

Project checks and editor analyses now release intermediate inputs when
the last JOIN using them goes away. This prevents repeated checks of
queries with shared inputs from retaining earlier JOINs and their proofs.
The compiler still checks that each consumer uses the original input and
its exact properties.

### Update the development tools

The development lock updates pytest-xdist from 3.8.0 to 3.9.0 and
Ruff from 0.17.6 to 0.17.7. Runtime requirements and the selection
and scheduling of tests are unchanged.

### Build the package fetch tests on macOS

The Unix tests for `pietto fetch` now use `mkfifo` to create named pipes.
This fixes a macOS test build failure and keeps both checks. Fetch refuses
a named pipe as a package stream and skips it when the package is already
present. The command's behavior is unchanged.

A focused macOS workflow builds these tests and runs the two named-pipe
cases when their build inputs change.

### Check Ruff in the development lock

The installation tests check that the development group includes Ruff
and the lock records its version. A Ruff update no longer requires a
matching edit to the tests. The checks of runtime and extra versions
are unchanged.

### Keep project work counters in test builds

The compiler no longer counts copied syntax nodes, hashed ledger tuples
or plan entries read during ordinary project analysis. The Rust tests
still measure how this work grows with the number of queries.

### Try the examples with their emission contracts

The [bike-share tutorial](worked-example.md) now includes the PostgreSQL
contract for each of its two projects. The [join examples](../examples/README.md#which-customers-should-stay)
show how to spot a repeated measure and a filter that removes customers
with no orders. The project example uses the same inputs to check a query,
inspect its [capability report](spec/capability-report-v1.md) and emit SQL.

The installation examples pin the requested version so an incompatible
platform cannot silently install an older wheel.

### Choose numeric fields and check aggregate results

The [numeric guide](numeric-types.md) compares signed integers and
fixed-point amounts on PostgreSQL, MySQL and DuckDB over Arrow. It shows
when a sum overflows and how averaging two integers can lose precision.
The accepted types and SQL are unchanged.

### Read MySQL UUID results from value windows

The MySQL rows route can now read a UUID returned by `lag`, `lead`,
`first_value`, `last_value` or `nth_value`, including through a later
projection. MySQL can describe these results as variable-length binary
data. Such a result used to fail with `PIE-R3005`. Pietto checks the
value's origin, the reported width and the actual bytes. A source still
requires `BINARY(16)`.

### Check a repeated DuckDB input key once per execution

When several JOIN inputs declare the same key over the same copied Arrow
columns in the same order, the DuckDB route reuses the first successful
check. Each source still has to satisfy its own contract. A later call
checks its own inputs from scratch.

The [DuckDB Arrow guide](spec/duckdb-arrow-route-v1.md) now describes
the Rust hash set used to check keys before connecting. Its memory is
outside DuckDB's limit. Earlier measurements used a PyArrow sort.

### Compute PostgreSQL integer expressions in 64 bits

Single-file PostgreSQL SQL now widens potentially narrow `Int` operands
before `+`, `-`, `*`, `/`, `%`, unary `-` and `abs`. For example, adding
1 to an `integer` column holding 2147483647 now yields 2147483648.
These expressions can return `bigint` where PostgreSQL used to report
`smallint` or `integer`, even for an empty result. Direct reads,
`min(x)`, `max(x)`, `lag(x)`, `first(x, order by id)` and
`last(x, order by id)` keep their original widths. Integer division
still truncates toward zero. A zero divisor or a result outside signed
64 bits can still raise a PostgreSQL error.

### Join and sum exact decimals on DuckDB

DuckDB now accepts direct Decimal fields as equality keys in inner and left
joins when both sides have the same precision and scale. NULL keys never
match. Duplicate keys keep every matching pair.

With one source read and no joins, `sum(amount)` on a `Decimal(p, s)` field
returns a nullable `Decimal(38, s)`. An empty input or an all-NULL group
gives NULL. DuckDB can report overflow during accumulation even if the
final sum would fit. The route reports PIE-R3003 in the query phase.

The PIE-B1003 suggestions for unsupported joins and aggregates describe
these limits. See the [DuckDB Arrow route](spec/duckdb-arrow-route-v1.md#admission).

### MySQL projects can sum a Decimal field exactly

For a [whole-source sum](language.md#aggregates-and-grouping), a project
can select `total = sum(amount)` alone when the source declares a unique
key on one non-null `Int` and `amount` is `Decimal(p, s)` with `p <= 43`
and `s <= min(p, 30)`. The key bounds every partial sum. It is trusted,
including when the source is a view.

MySQL emits native `SUM`. For example, `Decimal(12, 2)` yields a nullable
`Decimal(34, 2)`. The result is NULL for empty or all-NULL input.
`mysql_rows` checks the result's precision and scale before delivery.
Wider inputs, missing key evidence and other MySQL Decimal sum forms
keep `PIE-B1004`.

### Reuse expression analysis and prepare only the requested test inputs

The expression tests now read types and diagnostics from the same analysis.
The row execution tests prepare only the examples under test when checking
the result judge. Full database runs still prepare every case, and the
judge still reports missing cases independently of the supplied results.

### Exercise aggregate argument errors in the semantic crate

Rust tests check the aggregate argument matrix directly. The installed
CLI tests also verify the diagnostic code and source range for a missing
argument, an unsupported argument type and an unknown field.

### Share execution error definitions

The Python execution helpers use the Rust definitions of the existing
`PIE-R` codes, categories and explanations. The public exceptions and
their text stay the same.

### Reduce repeated PyArrow metadata work

Within one dependency check, Pietto can reuse the parsing of identical
`RECORD` text. It still reads the installation records and checks the
version and file ownership of each module separately.

### Check join rewrites with stale estimates

The [join-order](phases/phase-88/route.md#testing-overlap-and-stale-inputs)
and [filter propagation](phases/phase-89/route.md#propagating-a-key-filter)
experiments found substantial gains on some indexed chains and slowdowns
when the assumed indexes were missing. The optimizer options and emitted
join order stay unchanged.

### Lower memory use when publishing project SQL

`pietto emit-sql --project --all --output` writes each artifact directly
from the batch it has already built. PostgreSQL and MySQL emission also
avoids duplicating the entire contract when building each JSON document.
The manifest, artifacts and checks before publication stay the same.

### Parse a project emission contract once per call

PostgreSQL and MySQL project emission can reuse a successful JSON parse
of the same opened contract across a batch. Each table and query still
checks the contract and its own source bindings. The ordinary compile
API rereads the files on every call.

### Inspect repeated SQL batches locally

The optional Linux developer tool `pietto-cache` rechecks an explicit-module
project on each request and can reuse the last successful batch JSON in
a session or private local directory. The CLI and Python APIs keep their
fresh-call behavior. The tool is built separately from the wheel.

### Compare recursive rows and paths

The standalone Linux command [`pietto-import replay-graph`](../tools/pietto-review/GRAPH.md)
shows how a finite graph changes under vertex deduplication, deduplication
by vertex and depth, or one row per walk. It lists the contributing
anchors and edges and distinguishes reaching a depth limit from leaving
more rows to discover. The last two modes require an explicit depth
bound. Exceeding the row or derivation limit rejects the entire report.

### Express graph traversal in a relation

A [recursive let](language.md#recursive-relation-lets) distinguishes
reachable vertices from repeated visits. Use a literal graph for
distinct reachability or bounded walks. Explicit-module PostgreSQL, MySQL
and DuckDB projects can also follow integer source columns for a stated
number of steps. No depth is inferred for a table.

### Check duplicate and NULL handling in project rewrites

The [rewrite review](phases/phase-93/route.md) adds reproducible checks
for removing redundant DISTINCT and filtering with NOT IN. Regression
tests cover reordered composite keys and repeated fields. PostgreSQL
project rewrites remain opt-in with the same SQL and diagnostics.

### Review a proposed evaluation across providers

The separate [plan review](../tools/pietto-review/PLAN.md) compares
declared snapshots, ordered column contracts and transfer permissions for
each occurrence in a selected SQL report. Missing evidence or a changed
epoch holds the plan. The tool opens no provider connection.

### Inspect a legacy SQL migration before translating its queries

[Review effects](../tools/pietto-review/EFFECTS.md) in script order.
The offline tool records DML and DDL, nested statements, locks and
transaction boundaries. It preserves unknown effects and discards a
partial list on parse failure. The tool never executes the script.

### Review changes alongside a query

A [change block](language.md#change-blocks) can create, alter or drop
a table and insert, update or delete rows. Share plain shapes in the
same file. The new [`emit-change`](spec/cli-json-v1.md#emit-change)
command returns one checked block as ordered SQL and review information
for an explicit target. Top-level help and usage list the command.
Existing query commands never execute a change.

### Compare the original and proposed reader

[Review plans](../tools/pietto-review/PLAN.md) also check per-reader
evidence for roles, view authority, policies, filters, column masks and
grants. A matching report leaves authorization with the provider.

### Hold migration plans with ambiguous column references

Regenerate offline `review-plan` observations for queries using unqualified
SQLite `TRUE` or `FALSE`, MySQL `UTC_DATE`, `UTC_TIME`, `UTC_TIMESTAMP`
or double quotes, or ambiguous whitespace on any target.
These forms can hide a column read or be mistaken for one. The tool now
reports `unresolved_query` and keeps the plan on hold.

### Distinguish closing a result from completing delivery

The [execution guide](execution.md) explains why an early stop on
SQLite can leave delivery incomplete after the read transaction has
committed. The [report review examples](references/legacy-query-review.md)
show where recursive rows, snapshot timing and view access change a
result. These examples add no database operations to the compiler.

### Check late arrivals and retractions

The standalone Linux command [`pietto-import replay-events`](../tools/pietto-review/STREAM.md)
reviews a finite JSON trace. It shows which arrivals changed the count
for each key and which windows settled under the supplied watermarks.
Windows still open at the end of the file remain pending. Conflicting
IDs, unknown retraction targets and decreasing watermarks reject the trace.

### Check a local project from an MCP client

Build `pietto-mcp` separately on Linux to check a fixed project and compile
one selected query over stdio. The default summary omits SQL and source
text. The launcher can explicitly allow detailed compiler documents.
The client cannot choose other inputs or execute SQL.

### Review a query using the installed CLI

The optional [Pietto review skill](../skills/pietto-review/SKILL.md)
walks through checking and compiling a selected file or project. It covers
missing rows after a left join, blocked SQL generation and the limits of
compiler evidence. The skill is available in the source tree. The wheel
and command interface are unchanged.

### Approve one reviewed SQL conversion

The separate [proposal workflow](../tools/pietto-review/ACTIONS.md)
previews a plain SQL conversion for any of the four supported profiles.
A trusted operator can confirm the exact proposal locally, write a new
review directory and verify its contents after an interruption. Existing
projects, the MCP adapter and the installed CLI stay unchanged.

### Review legacy SQL and dbt reports offline

The standalone Linux tool `pietto-import` inventories SQL and dbt projects.
For a small PostgreSQL SELECT with an explicit source contract it can
create a separate Pietto candidate, check it and generate SQL. The original
report stays in place. Database comparison and cutover remain manual.

### Review SQL candidates on four targets

The experimental Linux tool `pietto-import` can now convert selected
PostgreSQL joins, filters, aggregates, ordering and nonrecursive CTEs.
It also accepts direct single-input projections on MySQL, DuckDB and
SQLite. Each conversion requires a matching contract and a new review
directory. A filtered CTE on the right of a left join keeps its filter
inside the CTE. The dbt path still requires one PostgreSQL source
without joins or `WITH`. Compare results independently before switching
an existing report.

### Keep SQL null tests and labels distinct during import

The experimental `pietto-import` tool refuses postfix null tests that
could turn into column renames on PostgreSQL, DuckDB and SQLite.
It also distinguishes MySQL clock expressions such as `UTC_DATE` from
qualified column reads. Conversion checks keyword placement, PostgreSQL
numeric token boundaries and ambiguous whitespace. Offline inventory
still classifies syntax without certifying conversion.

### Review SQL filters and CTE usage before migration

The separate Rust tool `pietto-import` accepts signed integer comparisons,
column NULL tests and combinations of `AND` and `OR` on its four targets.
Project emission can still refuse a literal or a combination of clauses.
Each candidate's `review.json` now includes the source blocks, joins,
filters, grouping, projections and sort choices. Generate and review a
fresh proposal before applying it. This outline cannot certify equivalence.

### Known limitations of 0.2.7

Single files and projects have different coverage. Target checks can
refuse a checked query. Finite recursive lets do not support general
table traversal. Review a change separately with the database owner
for permissions, transactions and recovery.

The SQL import trial covers a subset of SELECT queries. Recompilation
checks a candidate against a Pietto contract. Confirm meaning against
the original version, session, data and readers. No generated plan
certifies equivalence, grants access, transfers data between providers
or runs a continuous service. See the [roadmap](roadmap.md) for open
work.

## The external review public alpha release notes — 0.2.6

**Status:** These notes cover `0.2.6`, the release of the repairs that an
external review of `0.2.5` asked for: corrected platform and contract
pages, an upgrading page and fuller user guides, import hints that name the
remedy (PL.159), a clearer error for an `--all` selection that matches no
owner, parse recovery that stays linear on two more error shapes, and
faster project preparation and batch emission; with them CI topology 8
(PL.160), which no program observes, and project mode's refusal of window
count literals beyond signed 64 bits (PL.158 (2)). It is released under the
owner's pre-authorization of every `0.2.x` that carries Phase84, Phases 87
to 89 or an out-of-phase batch already landed, under `0.2.5`'s conditions
(PL.161 (8), P87-4). It is still a public alpha: the package keeps the
`Development Status :: 2 - Pre-Alpha` classifier, and its GitHub release is
a pre-release. Until the first stable release no release owes
compatibility with an earlier one
([compatibility policy](spec/compatibility-policy-v1.md#before-the-first-stable-release)):
`0.2.3` stays the regression oracle, and each difference from `0.2.5` is
listed below. Publication requires the four accepted wheels on GitHub and
PyPI, `SHA256SUMS` on GitHub and the annotated `v0.2.6` tag; there is no
sdist. `0.2.6` keeps `0.2.5`'s platforms: it requires CPython 3.13 or
later, the compiler and CLI are qualified on CPython 3.13 and 3.14 for
Linux x86-64 and are compile-only on Windows x86-64 with CPython 3.13,
Linux aarch64 and macOS arm64 install and are not verified, and the
[support matrix](spec/support-matrix-v1.md) states every cell.

### Breaking changes and repairs against 0.2.5

These changes against `0.2.5` can change what a program, a script or an
environment that worked with `0.2.5` gets; no release before the first
stable one owes compatibility (PL.150 (2)). To keep the behaviour of
`0.2.5`, pin that exact version, for example `pip install "pietto==0.2.5"`,
or `pip install "pietto[execute-postgres]==0.2.5"` with an extra.

- **Window count literals beyond signed 64 bits in a project (a new
  refusal).** A project refuses an `ntile` bucket count, a `lag` or `lead`
  offset or an `nth_value` position written as an `Int` literal above
  9223372036854775807 with PIE-S2104 at the call, as a single file does,
  and the error blocks every table and query of the project; `0.2.5`'s
  `check --project` passed such a literal, its PostgreSQL SQL was blocked
  with PIE-B1002 and its MySQL SQL wrote a literal that MySQL rejects. See
  [Window count literals beyond signed 64 bits in a project](#window-count-literals-beyond-signed-64-bits-in-a-project).
- **Import hints.** The message and the JSON `suggestion` of PIE-S2103 for
  a call of a def or relationship that the calling module cannot import no
  longer say `declare it in this module`, and a relation or type import of
  a def or relationship is PIE-S2705 `Imported declaration has another
  kind`, where `0.2.5` said `Unknown imported declaration`; every program
  checks as before, with the same codes, locations and order. See
  [Import hints name the remedy, never a second declaration](#import-hints-name-the-remedy-never-a-second-declaration).
- **The `--all` selector error.** `emit-sql --project --all` and
  `compile_all_sql` whose selectors match no owner say
  `No project owner matches the supplied selectors.`, no longer
  `No public project owner ...`, and name the dependency package when
  `--module` names one of its modules; the status, exit code and error kind
  stay, and `compile_all_sql`'s docstring changes. See
  [`--all` selectors that match no owner](#--all-selectors-that-match-no-owner).
- **The documented refusals on Windows, and two differences from
  `0.2.3`.** What `0.2.5` does with the PostgreSQL routes on Windows
  does not change, but its pages said otherwise: both routes refuse an
  attempt there before connecting, which the
  [support matrix](spec/support-matrix-v1.md#interpreters-and-platforms)
  now marks unsupported where it said not verified, and the PIE-R2003 row
  of [diagnostics](spec/diagnostics.md) now also covers `postgres_adbc`'s
  connection profile that the route cannot isolate. Two differences from
  `0.2.3` since `0.2.4`, which `0.2.4`'s notes did not list, are listed
  now: `postgres_adbc` on Windows refuses with PIE-R2003 where `0.2.3` gave
  PIE-R3999, and `pietto lsp` writes no traceback after an internal error.
  See [The PostgreSQL routes refuse on Windows before connecting](#the-postgresql-routes-refuse-on-windows-before-connecting),
  [`pietto lsp` writes no traceback after an internal error](#pietto-lsp-writes-no-traceback-after-an-internal-error)
  and [Documentation corrections](#documentation-corrections), which also
  lists the refusals of `explain --project` that `0.2.5` retired beyond the
  three its notes name.
- **Compiled bundles and saved jobs** made under `0.2.5` or earlier are
  refused, as with every release: `load_bundle` refuses such a bundle with
  PIE-R1005, and every call given such a saved job but `inspect_job`
  refuses it with PIE-R1009 `JOB_COMPATIBILITY`. Recompile from source, or
  keep an exact `pietto==0.2.5` environment for them.
- **Repairs of growth.** Parse recovery from a bad token after each item of
  a comma list, or from a run of declarations that each end early, takes
  time that grows with the input's length, where `0.2.5` took time that
  grew with its square
  ([parse recovery](#parse-recovery-no-longer-slows-quadratically-on-comma-lists-and-declarations));
  project preparation no longer copies the syntax tree per relation or
  searches the plan per node
  ([project preparation](#project-preparation-no-longer-copies-the-syntax-tree-or-searches-the-plan-per-node)),
  and a project emission checks the project's query-block analysis once
  per call
  ([project emission](#project-emission-checks-the-projects-query-block-analysis-once-per-call)).
  Every diagnostic and every output stay byte for byte.

### Highlights

- **Faster projects.** On Linux x86-64 with pietto-cli-core's
  standalone `pietto` binary (the installed command adds about 35 ms
  per command),
  `check --project` of one module with 960 small queries takes 0.29 s
  instead of 2.6 s in `0.2.5`, and
  `emit-sql --project ROOT --all` over 240 queries in eight modules 3.2 s
  instead of 7.2 s, with byte-identical outputs. See
  [project preparation](#project-preparation-no-longer-copies-the-syntax-tree-or-searches-the-plan-per-node)
  and [project emission](#project-emission-checks-the-projects-query-block-analysis-once-per-call).
- **Import hints that name the remedy.** A call that cannot bind an
  imported def or relationship says why and what to write: move the
  declaration to a module that both import, write the right kind in the
  import, or import it under another name. See
  [Import hints name the remedy, never a second declaration](#import-hints-name-the-remedy-never-a-second-declaration).
- **One upgrading page.** [Upgrading](upgrading.md) lists the changes since
  `0.2.2` in one place, each with the release that made it, and the
  [project and package guide](project-package.md) covers offline and
  restricted installs, one `compile_all_sql` call per batch, the importable
  kinds and which emission contract members are the user's promises.
- **Linear parse recovery.** Many repeated syntax errors in comma lists
  and declarations no longer slow `check` and `pietto lsp`. See
  [parse recovery](#parse-recovery-no-longer-slows-quadratically-on-comma-lists-and-declarations).

### Upgrading from 0.2.5

- **Projects with a window count literal above 9223372036854775807.**
  Write the count within the signed 64-bit range; `0.2.5` blocked such a
  query's PostgreSQL SQL, and MySQL rejects the MySQL SQL it wrote.
- **Scripts that compare diagnostics.** Update the expected messages and
  `suggestion` of PIE-S2103 and PIE-S2705 for imports of defs and
  relationships, and the `--all` selector error.
- **Platforms, interpreters and extras.** Unchanged from `0.2.5`.
- **Bundles and saved jobs.** Export again from the projects with `0.2.6`;
  restart every process that imported Pietto.

### Window count literals beyond signed 64 bits in a project

A project now refuses an `ntile` bucket count, a `lag` or `lead` offset or
an `nth_value` position written as an `Int` literal above
9223372036854775807, such as `ntile(9223372036854775808)`, as a single file
does: `PIE-S2104` at the call, ``Invalid arguments for function ntile:
integer literal must not exceed 9223372036854775807``, in a selected, named,
QUALIFY or joined window and in projects of either schema version. `check`,
`explain` and `emit-sql` of the project and the compile API report it, and,
as any semantic error does, it blocks every table and query of the project,
not only the one that holds the window. `0.2.5` accepted such a literal in a
project: `check --project` passed, PostgreSQL SQL was blocked with
`PIE-B1002`, and MySQL SQL wrote a literal that MySQL rejects when the query
runs.

### The PostgreSQL routes refuse on Windows before connecting

Windows has no null device to name in libpq's file options, so both
PostgreSQL routes refuse an attempt there before it connects, after the
refused environment variables and the pins: `postgres_rows` with
`AttemptFailed` PIE-R3999 `EXECUTION_NULL_DEVICE`, as `0.2.3` did, and
`postgres_adbc` with PIE-R2003 `EXECUTION_AMBIENT_CONNECTION_PROFILE`, where
`0.2.3` gave PIE-R3999 with the cause `FileNotFoundError`, a difference from
`0.2.3` since `0.2.4` that its notes did not list. The pages that said these
routes are not refused on Windows now state the refusals, the
[support matrix](spec/support-matrix-v1.md#interpreters-and-platforms) marks
both routes unsupported there, where it said not verified, and the PIE-R2003
row of [diagnostics](spec/diagnostics.md) also covers a connection profile
that the route cannot isolate. `mysql_rows` and `duckdb_arrow` are still not
refused there, and nothing is claimed for them.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R2003 | `postgres_adbc` on Windows, with no refused variable and the pinned driver | `0.2.3`: PIE-R3999, cause `FileNotFoundError`; `0.2.4` and `0.2.5`: PIE-R2003, documented as not refused | PIE-R2003, documented |
| PIE-R3999 | `postgres_rows` on Windows, with no refused variable and pinned PyArrow | `EXECUTION_NULL_DEVICE`, documented as not refused | `EXECUTION_NULL_DEVICE`, documented |

### `pietto lsp` writes no traceback after an internal error

From `0.2.4`, after an error inside Pietto, the native server writes only
`pietto lsp: internal error; continuing` to standard error, where `0.2.3`
also wrote the Python traceback; the session, its replies and its
diagnostics are unchanged.
[LSP diagnostics v1](spec/lsp-diagnostics-v1.md#transport-and-lifecycle)
now says so.

### Documentation corrections

- PIE-S2701 suggests no target for a dependency of a dependency, the
  importing package's own `package:` spelling, a project-relative path in a
  package module or a `..` target that leaves the package: it suggests only
  paths that the importing module can write, in another spelling of the
  target. `0.2.5`'s notes said that such a target got such suggestions.
- `0.2.5` retired more refusals with the evaluation of
  `[capability_environment]` than the three that its notes name.
  `explain --project`, the only command that read a `schema_version = 4`
  root through `0.2.4`, also refused with `config_schema` a profile
  availability blocker, such as an ambiguous profile reference; a target
  whose base profile is unresolved, is not a `base` profile or names
  another database family or release; a target overlay listed twice,
  unresolved, not an `overlay` profile, naming another family or release,
  or repeating another overlay's extension identity; a blocked profile
  composition, such as a cycle or a base chain with no root; and a target
  selected twice. Every command now checks only the table's structure, and
  restoring any of these refusals stays with the phase that restores the
  evaluation ([roadmap](roadmap.md#package-compilation-pc)).
- An error in any selected module of a project, one that no other module
  imports included, blocks the emission of every table and query, unchanged;
  [project SQL emission](project-package.md#project-sql-emission) now states
  this and the `[sources].exclude` way around it.

### Project preparation no longer copies the syntax tree or searches the plan per node

Preparing a project (`pietto check --project`, `pietto emit-sql --project` and the Python
compile API) no longer copies the whole syntax tree for each relation whose select list or
`where` clause it types, nor for each expression it types alone: a copy now shares the tree
until it adds a node. It also searched the whole project plan for each plan node's row output,
operator and input when it derived relational properties, and the validation of each module's
canonical inspection document rebuilt the set of a scope's recorded names for each record and
each deferred reference it checked; both now build what they look up once. On Linux x86-64
with pietto-cli-core's standalone `pietto` binary, `check --project` of one module with 960
small queries takes 0.29 s instead of 2.6 s in 0.2.5, and of one module with 480 queries, 160
of them grouped, 0.19 s instead of 1.7 s; the installed command adds about 35 ms per command.
Every output is byte-identical.

### Import hints name the remedy, never a second declaration

A call of a def or relationship that the calling module cannot import got
the hint of `0.1.9`, `...which a module cannot import: declare it in this
module`, although modules import defs and relationships since `0.1.10`;
a second declaration is another declaration, not the imported one.
PIE-S2103 now says why the call does not bind and what to write, and
PIE-S2705 names the kind of a def or relationship imported under a
relation or type kind. Only messages and the JSON `suggestion` change:
every program checks as before, with the same codes, locations and order
([PIE-S2103, PIE-S2705](spec/diagnostics.md)). A def gets the same texts
with `def`.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2705 | `from "a.pietto" import source OrderCustomer`, where `a.pietto` exports `relationship OrderCustomer` (any relation or type kind) | `Unknown imported declaration: source OrderCustomer from "a.pietto"` | `Imported declaration has another kind: source OrderCustomer from "a.pietto" is a relationship; write relationship OrderCustomer` |
| PIE-S2103 | a call of `OrderCustomer` after that import | `...of a.pietto, which a module cannot import: declare it in this module` | `...exported by a.pietto, but this module imports it as a source: write relationship OrderCustomer` |
| PIE-S2103 | a call whose only declaring module imports the calling one | `...of a.pietto, which a module cannot import: declare it in this module` | `...of a.pietto, which imports this module: move it to a module that both import` |
| PIE-S2103 | a call whose only declaring module has a path that is not valid UTF-8 | `...which a module cannot import: declare it in this module` | `...whose path no Pietto string spells: move it to a module that both import` |
| PIE-S2103 | a call of a name that the calling module declares, such as `shape OrderCustomer`, or imports otherwise | `...of a.pietto, which a module cannot import: declare it in this module` | `...exported by a.pietto, a name this module already declares or imports: import it with from "a.pietto" import relationship OrderCustomer as <name>, then call <name>(...)` |

### `--all` selectors that match no owner

`emit-sql --project --all`, and `compile_all_sql`, whose selectors match
no owner said `No public project owner matches the supplied selectors.`,
although a batch emits every module-level table and query, exported or
not. It now says `No project owner matches the supplied selectors.`, and
when `--module` names a module of a dependency package, it says what a
single owner's selection says: `deps/model/model.pietto is a module of
dependency package example/model@1.0.0; emit-sql --project emits only the
root package's tables and queries.` Both stay `INPUT_REJECTED` (exit 2)
with the error kind `emission_selector`. `compile_all_sql`'s docstring
now says `every module-level table and query, exported or not` too.

### Parse recovery no longer slows quadratically on comma lists and declarations

Every command that parses Pietto source, `check` and `pietto lsp` among
them, now recovers from two more shapes of syntax error in time that
grows with their length, where `0.2.5` took time that grew with its
square: a bad token after each item of a comma list, such as `a b, `
repeated in an `order by`, `group by` or `partition by` line, a select
or `let` line, an `in (...)` list, the arguments of a call or a type,
the parameters of a relationship, an import or export list, an enum
line, the fields of a `unique` or `index` declaration or a one-line set
operation; and a run of declarations that each end early, such as many
`source` lines that each end after their `=`. This lifts the known
limitation of `0.2.5` on such repeated errors. The diagnostics do not
change.

### Project emission checks the project's query-block analysis once per call

Emitting project SQL re-derived the whole project's combined query-block topology and
reachability to check them before each plan, inspection and emission step of each owner, so in
`pietto emit-sql --project ROOT --all` (and the Python compile API's `compile_all_sql`) that
check grew faster than the square of the project. The check now runs once for these exact
objects inside one call, as the other call-scoped verifications do: once for one owner's
emission, and once for a whole batch, whose owners each keep their own verification scope
otherwise. On Linux x86-64 with pietto-cli-core's standalone `pietto` binary,
`emit-sql --project ROOT --all` over 240 queries in eight modules takes 3.2 s instead of 7.2 s
in 0.2.5; the installed command adds about 35 ms per command. A batch still grows faster than
linearly with the project: each owner's source maps still read every module. Every output is
byte-identical.

### Known limitations of 0.2.6

- A batch's SQL emission, `emit-sql --project ROOT --all` and
  `compile_all_sql`, still grows faster than linearly with the project:
  each owner's source maps still read every module.
- A single file counts a table that a `string_agg`'s internal `order by`
  reads among the aggregate's inputs, so it accepts a fan-out that a
  project refuses with PIE-S2333, such as
  `string_agg(prod.name, ", ", order by lines.id)` over `lines` joined to
  `prod` by `prod`'s key. The documented rule counts only the value's
  inputs, and PL.161 (9) (EXT-2) has a later release refuse such a
  fan-out in a single file too, with PIE-S2381.
- No fan-out proof uses a GROUP BY key that fixes only part of a declared
  composite unique key: such an aggregate is refused, with PIE-S2381 in a
  single file and PIE-S2333 in a project, although each row is read at
  most once in a group
  ([joined aggregates](language.md#aggregates-and-grouping)).
- A package-root project's queries compile and run on the direct routes
  only: `export_bundle`, saved results and jobs, relay and R2 refuse them
  with PIE-R1004 `PACKAGE_ROOT_ENTRY` (`export_bundle` of a DuckDB or
  SQLite query keeps its route's detail). Only the root package's tables
  and queries are emitted; no command computes a pin (a stale root pin's
  error states the digest found) or shows the package graph; a diamond
  in the package graph is refused, and remote packages, version ranges
  and lockfiles are absent; `schema_version = 3` stays refused
  everywhere ([what stays refused](project-package.md#what-stays-refused)).
- Some refusals name too few readers, as in `0.2.5`: `fmt --project` on a
  `schema_version = 3` root, `emit-sql --project` on schema 1 and the
  shared schema 3 refusal
  ([known limitations of 0.2.5](#known-limitations-of-025)).
- The capability-portability report of `[capability_environment]` is gone
  until a later phase restores it.
- The check that refuses a SQLite file held by the calling process reads
  `/proc/self/fd`; where it cannot, or when the file is opened after
  Pietto's open, it is not seen: do not open these files with another
  SQLite library in a process that runs Pietto calls on them
  ([SQLite file route](execution.md#sqlite-file-route)).
- A job lock that the process released stays held while a child process
  that another thread started during the call that held it is alive and
  has not replaced its image: briefly for a subprocess, but until it exits
  for a forked worker such as `multiprocessing`'s fork start method on
  Linux; until then every claim of that lock is refused as busy
  (PIE-R1009).
- Linux aarch64 and macOS arm64 are not verified; Windows stays
  compile-only, and both PostgreSQL routes refuse there.
- CPython 3.15 installs and nothing is verified there.
- The [known limitations of 0.2.5](#known-limitations-of-025) that the
  subsections above do not change still hold, but for its parse recovery
  item, which
  [parse recovery](#parse-recovery-no-longer-slows-quadratically-on-comma-lists-and-declarations)
  lifts, and with them those of `0.2.4` and `0.2.3` that it carries
  forward.

## The package compilation public alpha release notes — 0.2.5

**Status:** These notes cover `0.2.5`, the release of package compilation:
the work package PC, which compiles a package-root project
(`schema_version = 4`) with its whole package tree, PC2, which completes
such projects for formatting, relation columns, the editor and execution,
the repairs of the fixes batch, and the Windows wheel's deterministic C++
names (PL.156 (2), (3)). It is still a public alpha: the package keeps the
`Development Status :: 2 - Pre-Alpha` classifier, and its GitHub release is
a pre-release. Until the first stable release no release owes
compatibility with an earlier one
([compatibility policy](spec/compatibility-policy-v1.md#before-the-first-stable-release)):
`0.2.3` stays the regression oracle, and each difference from `0.2.4` is
listed below. Publication requires the four accepted wheels on GitHub and
PyPI, `SHA256SUMS` on GitHub and the annotated `v0.2.5` tag; there is no
sdist. `0.2.5` keeps `0.2.4`'s platforms: it requires CPython 3.13 or
later, the compiler and CLI are qualified on CPython 3.13 and 3.14 for
Linux x86-64 and are compile-only on Windows x86-64 with CPython 3.13,
Linux aarch64 and macOS arm64 install and are not verified, and the
[support matrix](spec/support-matrix-v1.md) states every cell.

### Breaking changes and repairs against 0.2.4

These changes against `0.2.4` can change what a program, a script or an
environment that worked with `0.2.4` gets; no release before the first
stable one owes compatibility (PL.150 (2)). The correctness repair among
them comes first, as the compatibility policy lists such
[repairs](spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs).
To keep the behaviour of `0.2.4`, pin that exact version, for example
`pip install "pietto==0.2.4"`, or
`pip install "pietto[execute-postgres]==0.2.4"` with an extra.

- **A job lock that the process released is free (correctness repair).**
  In `0.2.4` a saved-result or job call that claimed a job lock right after
  its own process had released it could be refused as busy with PIE-R1009
  while another thread of the process opened a SQLite file; it now claims
  the lock, as `0.2.3` did. See
  [A job lock that the process released is free](#a-job-lock-that-the-process-released-is-free).
- **The package explain document retires.** `explain --project` writes
  `pietto.project-relation-columns.v1` for every project, and no command
  writes the Project Explain Artifact v1 (`pietto.project-explain.v1`) any
  more: a `schema_version = 4` root lists its root package's relation
  columns instead of its package graph, content digests and
  capability-portability report, and `schema_version = 1`,
  `schema_version = 3` and a configuration that does not load fail in the
  relation-column document. No command shows the package graph or a
  package's digest any more, but for a stale root pin's error, or evaluates
  `[capability_environment]` beyond its configuration format, and the
  refusals that only that evaluation made go with it (a duplicated
  capability profile reference, `not_evidenced`,
  `extension_catalog_target_mismatch`). See
  [Relation columns for every project; the package explain document retires](#relation-columns-for-every-project-the-package-explain-document-retires).
- **The pg_trgm and pgvector catalogs are gone.** The built-in extension
  catalogs, which only that evaluation read, leave the wheels, and with
  them `LICENSES/pgvector-0.8.6.txt` and the third-party notices' two
  catalog rows. See
  [Relation columns for every project; the package explain document retires](#relation-columns-for-every-project-the-package-explain-document-retires).
- **The root package's pin is optional.** A package-root project whose
  `pietto.toml` leaves out `[package] sha256`, which `0.2.4` refused with
  `config_schema`, is read under every trusted-read rule but compared with
  no pin (PC2.08); a root pin that is present is checked as before, and
  every `[[dependencies]]` pin stays mandatory. See
  [An optional root package pin](#an-optional-root-package-pin).
- **Reworded refusals.** The `config_schema` refusal of
  `schema_version = 3` by `check --project`, `emit-sql --project` and
  `pietto lsp` names `check --project`, `emit-sql --project` and
  `explain --project` as readers of schema 4; `fmt --project`'s
  refusal of it says to format each module with `pietto fmt FILE`; a stale
  root pin's `project_resource` error states the digest found; a
  `schema_version = 3` root without a root pin gets the command's own
  refusal of schema 3; and `compile_query` refuses a schema 4 root's
  emission with the command's document, no longer `config_schema`. See
  [`fmt --project` on `schema_version = 3` roots](#fmt---project-on-schema_version--3-roots),
  [`check --project` on package-root projects](#check---project-on-package-root-projects)
  and [SQL from package-root projects](#sql-from-package-root-projects).
- **Compiled bundles and saved jobs** made under `0.2.4` or earlier are
  refused, as with every release: `load_bundle` refuses such a bundle with
  PIE-R1005, and every call given such a saved job but `inspect_job`
  refuses it with PIE-R1009 `JOB_COMPATIBILITY`. Recompile from source, or
  keep an exact `pietto==0.2.4` environment for them.
- **Repairs.** A project aggregate whose argument applies a scalar
  function to a predicate that reads an unknown relation reports that
  relation's PIE-S2301
  ([an aggregate over a predicate of an unknown relation](#an-aggregate-over-a-predicate-of-an-unknown-relation)),
  and a project `count_distinct` of several fields over JOIN rows, one of
  them a shape, is refused at its first refused argument as a single file
  refuses it
  ([`count_distinct` over JOIN rows](#count_distinct-of-several-fields-over-join-rows-one-of-them-a-shape)),
  where `0.2.4`'s `check --project` stopped with an internal error and its
  other entry points refused the project as unavailable; and parse
  recovery no longer slows quadratically on three error shapes
  ([parse recovery](#parse-recovery-no-longer-slows-quadratically-on-three-error-shapes)).

### Highlights

- **Package compilation.** `check --project`, `emit-sql --project` with
  or without `--all`, `compile_sql` and `compile_all_sql` compile a
  package-root project with its whole package tree, each module named by
  its project-relative path; only the root package's tables and queries
  are emitted. See
  [`check --project` on package-root projects](#check---project-on-package-root-projects)
  and [SQL from package-root projects](#sql-from-package-root-projects).
- **Imports across packages.** A package module imports every kind, `def`
  and `relationship` items among them, from a direct dependency with a
  `package:` target. See [Imports across packages](#imports-across-packages)
  and
  [Package modules accept `def` and `relationship` items](#package-modules-accept-def-and-relationship-items).
- **Package-root completion.** `fmt --project` (the root package's
  modules), the relation columns of `explain --project`, the alpha
  `pietto lsp`, `collect` and `unnest` in package modules, and
  `compile_query` with `execute()` on the direct routes read a package-root
  project as `check --project` reads it. See
  [Package-root projects: formatting, relation columns, the editor and execution](#package-root-projects-formatting-relation-columns-the-editor-and-execution).
- **Reproducible Windows wheel.** Two builds of one commit on two Windows
  runner images that ship the same compiler give the same wheel. See
  [The Windows wheel's C++ names no longer depend on the runner image](#the-windows-wheels-c-names-no-longer-depend-on-the-runner-image).

### Upgrading from 0.2.4

- **Readers of `pietto.project-explain.v1`.** Read
  `pietto.project-relation-columns.v1`
  ([project relation columns](spec/project-relation-columns-v1.md)); to pin
  a package, compute its digest with the
  [digest script](project-package.md#laying-out-a-package-root-project).
- **Package-root projects.** `0.2.4`'s `explain --project` parsed a schema
  4 root's modules without checking them; run `pietto check --project` on
  it, which now checks the whole package tree. A root may leave out its own
  pin; one that keeps it needs a new pin after `fmt --project --write`
  changes a module.
- **Platforms, interpreters and extras.** Unchanged from `0.2.4`.
- **Bundles and saved jobs.** Export again from the projects with `0.2.5`;
  restart every process that imported Pietto.

### An aggregate over a predicate of an unknown relation

An aggregate whose argument applies a scalar function to a predicate that
reads an unknown relation, such as
`count(lower(any(None for candidate in others)))` where `others` is not a
relation, is now reported as that relation's `PIE-S2301` by `check`,
`explain` and `emit-sql` of the project and by the compile API, as the
same predicate without the scalar function is. `0.2.4` stopped there:
`check --project` with an internal error, while `explain --project`,
`emit-sql --project` and the compile API refused the project as
unavailable.

### A job lock that the process released is free

This is a correctness repair: as the
[compatibility policy](spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs)
asks, the release notes list it at the top.

In `0.2.4` a saved-result or job call that claims one of a job's locks
right after the same process released it, such as a `save` to the
workspace that an earlier `save` has just returned from, could be refused
as busy when another thread of the process opened a SQLite file at that
moment: the check that refuses a SQLite file that another descriptor of
the process holds open
([one SQLite per file](execution.md#sqlite-file-route)) kept the
released lock's file open for a few microseconds. A claim now waits for
such a check in flight, so the lock is free, as in `0.2.3`. A lock that
is still held is refused as before.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R1009 | a claim of a job lock that the calling process has just released, while another of its threads opens a SQLite file | at times `PUBLISHER_BUSY`, `RUNTIME_BUSY` or `LEASE_BUSY` | claims the lock |

### `count_distinct` of several fields over JOIN rows, one of them a shape

`count_distinct(a, b, ...)` over JOIN rows in a project, where an argument
reads a field whose type is a shape, such as
`count_distinct(orders.status, customers.id)` where `status` is an `Order`,
is now refused at its first refused argument as a single file refuses it:
`PIE-S2314` for the shape, `PIE-S2104` for a field written twice,
`PIE-S2315` for an expression argument, or the error of a later argument
that names no field. `check`, `explain` and `emit-sql` of the project and
the compile API report it. `0.2.4` stopped there: `check --project` with an
internal error, while `explain --project`, `emit-sql --project` and the
compile API refused the project as unavailable.

### Parse recovery no longer slows quadratically on three error shapes

Every command that parses Pietto source, `check` and `pietto lsp` among
them, now recovers from three shapes of syntax error in time that grows
with their length, where `0.2.4` took time that grew with its square, or
faster: a long run of the operands of a `union all:` block, such as
`from` repeated there, or of the lines of a `check`, `where`, `having:`
or `qualify:` body, written without their line breaks; and one bad line
repeated in a query, set operation, relationship or window body. This
lifts the known limitation of `0.2.4` on `from` repeated inside a
`union all:` block. Other errors repeated many times can still take
longer than in `0.2.3`, such as many `source` lines that each end after
their `=`. The diagnostics do not change.

### The Windows wheel's C++ names no longer depend on the runner image

The release build of the Windows x86-64 wheel now compiles its C++ with
MSVC's `-experimental:deterministic`. Without it the compiler hashed a
value of the runner image into the names it gives anonymous namespaces
and the lambdas inside them, so two builds of one commit on two Windows
images could link DuckDB's C++ in another order and differ, and the
release workflow's check that each platform's two wheels are equal byte
for byte failed for Windows. The flag changes only those internal names,
not the code: `pietto` behaves as before.

### Package modules accept `def` and `relationship` items

A module of a PACKAGE_ROOT package may now import and export `def` and
`relationship` items. `pietto explain --project` no longer refuses each such
item with PIE-S2707 (`Unsupported module item: ...`), and every command that
reads a package-root project resolves and checks them. Every project that
does not write such an item is unchanged in this respect. PIE-S2707 keeps its
EXPLICIT_MODULES meanings and is not reused.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2707 | `explain --project` on a package module that imports or exports a `def` or `relationship` item | ERROR at each item | accepted |

### `fmt --project` on `schema_version = 3` roots

`pietto fmt --project` still refuses a `schema_version = 3` package-root
project with `config_schema` and writes nothing, but its hint now says to
format each package module with `pietto fmt FILE`. It no longer suggests a
`schema_version = 2` `pietto.toml` in the package directory, which for a root
package at `.` would replace the project's own configuration.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `fmt --project` | `schema_version = 3` root | `config_schema`: `fmt --project needs schema_version = 2 (explicit modules); this project uses schema_version N. Select the package's modules with a schema_version = 2 pietto.toml in the package directory.` | `config_schema`: `fmt --project needs schema_version = 2 (explicit modules); this project uses schema_version N. Format each package module with pietto fmt FILE.` |

### `check --project` on package-root projects

`pietto check --project` now checks a package-root project
(`schema_version = 4`) with its whole package tree: every module of every
package is parsed once, from the bytes the package step verified, and checked
as an explicit module under its project-relative path (the package directory,
`/`, its asset path), which names it in `inputs`, in every diagnostic and in
text output. Any error in any module fails the check. A package tree that
cannot be loaded is reported as `cli_errors` only, with `inputs: []` and exit
2, with the messages that `explain --project` gave the same failure in
`0.2.4`: a stale pin as `project_resource` (a stale root pin's message now
also states the digest found) and a module over the size limit or not valid
UTF-8 as `source_read`, its kinds too, and a dependency cycle, conflict or
diamond as `project_path`, which it reported under a code of its own. Three
refusals it never reached are `project_path` too: two packages' modules at one
path, one physical file listed by two packages, and a dependency path that
resolves to no valid project path. `pietto check DIR` and
`pietto emit-sql DIR` on such a directory now hint at `--project`.
`schema_version = 3` stays refused; the shared refusal now names
`check --project`, `emit-sql --project` and `explain --project`. Every other
project checks exactly as before.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `check --project` | `schema_version = 4` root | exit 2, `config_schema` | checked with its package tree; exit 0, 1 or 2 |
| `check DIR`, `emit-sql DIR` | `DIR/pietto.toml` with `schema_version = 4` | no hint | `hint: for a project use pietto ... --project DIR` |
| `check --project`, `emit-sql --project`, `pietto lsp` | `schema_version = 3` root | `config_schema`: `check --project reads schema_version 1 or 2 projects and emit-sql --project schema_version 2 ones; this schema_version N package-root project is read by explain --project...` | `config_schema`: `check --project reads schema_version 1, 2 or 4 projects and emit-sql --project schema_version 2 or 4 ones; this schema_version N package-root project is read by check --project, emit-sql --project and explain --project...` |

### Imports across packages

In a package-root project (`schema_version = 4`), a module imports from a
package that its own package declares in `[[dependencies]]` with a `package:`
target: the dependency's namespace and name, and the path of the module in
that package, each separated by `/`. Every kind crosses (`type`, `enum`,
`shape`, `source`, `table`, `query`, `def` and `relationship`), and an
importer sees every export of every module of a direct dependency, re-exports
included. Inside a package a target stays the path of a module of that
package, relative to the package directory; it is never read as a
project-relative path. `check --project`, `emit-sql --project`,
`explain --project` and `pietto lsp` resolve these targets. A `package:`
target in a `schema_version = 2` project or a single file reads as it did.

```pietto
from "package:example/model/shop.pietto" import def large, relationship PlacedBy
```

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2701 | a `package:` target naming a module of a direct dependency | not reachable (schema 4 refused) | resolved |
| PIE-S2701 | a dependency of a dependency, the importer's own package, or a project-relative path in a package module | not reachable (schema 4 refused) | ERROR at the target, suggesting only targets the module can write |
| PIE-S2701 | a `package:` target that two direct dependencies spell (a namespace or name containing `/`) | not reachable (schema 4 refused) | ERROR naming every candidate; none chosen |

### SQL from package-root projects

`pietto emit-sql --project`, its `--all` form and `pietto.compiler`'s
`compile_sql` and `compile_all_sql` now compile a package-root project
(`schema_version = 4`) with its whole package tree, as `check --project`
checks it. Each module is named by its project-relative path. Only the root
package's tables and queries are emitted; `--module` naming a module of a
dependency package is refused as `emission_selector`, and a contract's
`sources[].module` may name a dependency's module. `--output` is also refused
as `output_path` for any package manifest. `pietto.execution.compile_query`
keeps `CompileRejected` with the command's document when such an emission is
refused.
Every `schema_version = 2` project emits exactly as before.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `emit-sql --project`, `compile_sql`, `compile_all_sql` | `schema_version = 4` root | INPUT_REJECTED, `config_schema` | compiled; the root package's tables and queries |
| `emit-sql --project`, `compile_sql` | `--module` names a dependency package's module | — | INPUT_REJECTED, `emission_selector` |
| `compile_query` | refused emission of a `schema_version = 4` root | `CompileRejected`, `config_schema` | `CompileRejected` with the command's document |

### Package-root projects: formatting, relation columns, the editor and execution

`pietto fmt --project`, `pietto explain --project`, the alpha `pietto lsp`
and `pietto.execution.compile_query` now read a package-root project
(`schema_version = 4`) as `check --project` reads it, with its whole package
tree, and a package module may use `collect` and `unnest`. Bundles, saved
results and jobs, relay and R2 still refuse such a project's queries, and
`schema_version = 3` stays refused everywhere. Every `schema_version = 1` and
`2` project behaves as before, except the output of `explain --project` on a
schema 1 project and on a configuration that does not load (below).

`fmt --project` covers the root package's own modules, in module order, read
from the bytes the package step verified, and `--check` and `--write` exit as
on `schema_version = 2`. A dependency package's module, every manifest and
`pietto.toml` are never written and nothing is re-pinned, so after `--write`
a root that keeps its own `[package] sha256` needs a new pin or can leave it
out. A stale pin anywhere, or a root module over the size limit, refuses the
whole run with the errors `check --project` reports.

`pietto lsp` checks a package root as its package tree: diagnostics, hover,
definitions, symbols and links for the root package's and every dependency's
modules at their project-relative paths, following `package:` imports, with
partial analysis of at most five passes. An unsaved buffer stands in only for
a root package module; a dependency module is always read from the bytes its
pin verified, and a pin that no longer matches is reported at its package's
`pietto-package.toml` with the error `check --project` reports. The server
never writes a pin, and a `schema_version = 3` root keeps its `config_schema`
refusal.

`collect` reads and Unnest lets in a package module, root or dependency,
check and emit as in an explicit-module project: PostgreSQL emits them, and
MySQL, DuckDB and SQLite report them BLOCKED with PIE-B1003, as in a
`schema_version = 2` project, and `explain --project` no longer reports them
as PIE-S2801.

`pietto.execution.compile_query` returns a CompiledQuery for a query of a
package-root project, which `execute()` runs on `postgres_rows`,
`postgres_adbc`, `mysql_rows`, `duckdb_arrow` and `sqlite_file`.
`export_bundle`, `save`, `save_recoverable`, `recover` and `relay_live` still
refuse it with PIE-R1004 `PACKAGE_ROOT_ENTRY`, before any effect (a DuckDB or
SQLite query's `export_bundle` keeps its route's detail): a compiled record
holds no package identity yet.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `fmt --project` | `schema_version = 4` root | `config_schema`: `fmt --project needs schema_version = 2 (explicit modules); this project uses schema_version 4. Select the package's modules with a schema_version = 2 pietto.toml in the package directory.` | the root package's modules formatted; exit 0, 1 or 2 |
| `pietto lsp` | `schema_version = 4` root | `config_schema` at `pietto.toml` | checked as its package tree |
| `check --project`, `emit-sql --project`, `compile_sql`, `compile_all_sql` | `collect` or an Unnest let in a package module | not reachable (schema 4 refused) | checked; emitted on PostgreSQL, BLOCKED PIE-B1003 elsewhere |
| `explain --project` | `collect` or an Unnest let in a package module | ERROR PIE-S2801 | checked as `check --project` checks it |
| `compile_query` | VERIFIED emission of a `schema_version = 4` root | `CompileRejected`, `config_schema` | a CompiledQuery that `execute()` runs |
| `export_bundle`, `save`, `save_recoverable`, `recover`, `relay_live` | a query of a `schema_version = 4` root | not reachable (`compile_query` refused) | `RequestRejected`, PIE-R1004 `PACKAGE_ROOT_ENTRY`, before any effect (a DuckDB or SQLite query's `export_bundle` keeps its route's detail) |

### An optional root package pin

A package-root project's `pietto.toml` may now leave out `[package] sha256`:
the root package is then read under every trusted-read rule but not compared
with a pin, so formatting or editing its modules no longer needs a re-pin. A
root pin that is present is checked as before, and its mismatch error now
states the digest found. Every `[[dependencies]]` pin stays mandatory and
checked, and its mismatch error states no digest.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| every command that reads a package root | `[package]` without `sha256` | `config_schema` at `pietto.toml` | accepted; the root package is not compared with a pin |
| every command that reads a package root | `schema_version = 3` root whose `[package]` has no `sha256` | `config_schema`: `Project [package].sha256 must be a non-empty string.` | `config_schema`: the command's own refusal of `schema_version = 3` |
| every command that reads a package root | a stale root pin | `project_resource`: `Package content digest does not match the declared root sha256.` | `project_resource`: `Package content digest does not match the declared root sha256 (found <64 hex>).` |

### Relation columns for every project; the package explain document retires

`explain --project` writes `pietto.project-relation-columns.v1` for every
project: a `schema_version = 4` package root lists the tables and queries of
its root package's modules, each `module` a project-relative path, leaving a
dependency package's tables and queries out as `emit-sql --project --all`
does; a configuration that does not load, or `schema_version = 3`, fails with
exit 2 and the CLI errors `check --project` reports, and
`schema_version = 1` fails with exit 2 and a `config_schema` error of its
own, with no source diagnostics. No command writes the Project Explain
Artifact v1 (`pietto.project-explain.v1`) any more, so a reader no longer
branches on `format`.

With that document three surfaces go:

- No command shows a package root's package graph any more.
- No command displays a package's content digest any more, except a stale
  root pin's error; pin a dependency with the digest script in the project
  and package guide.
- No command evaluates `[capability_environment]` beyond its configuration
  format any more: the capability-portability report is gone until a later
  phase restores it, and with it the refusals only that evaluation made (a
  duplicated capability profile reference, `not_evidenced`,
  `extension_catalog_target_mismatch`). Such a root now lists its relation
  columns.

The built-in pg_trgm and pgvector extension catalogs, which only that
evaluation read, are gone too, so a native wheel no longer carries
`LICENSES/pgvector-0.8.6.txt` or the notices' two catalog rows; the
PostgreSQL license text stays for the PostgreSQL interface data.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `explain --project` | `schema_version = 4` root | `pietto.project-explain.v1`: package graph, digests, capability portability; modules parsed, not checked | `pietto.project-relation-columns.v1`: the root package's relations, from the full check; exit 0, 1 or 2 |
| `explain --project` | `schema_version = 1` project | `pietto.project-explain.v1` failure, `config_schema`: `Project Explain runtime requires project schema version 2 or 4. ...` | `pietto.project-relation-columns.v1` failure, `config_schema`: `explain --project reads a schema version 2 explicit-module project or a schema version 4 package-root project. ...`, no diagnostics |
| `explain --project` | `schema_version = 3` root, or a configuration that does not load | `pietto.project-explain.v1` failure | `pietto.project-relation-columns.v1` failure with the CLI errors `check --project` reports |

### Known limitations of 0.2.5

- A package-root project's queries compile and run on the direct routes
  only: `export_bundle`, saved results and jobs, relay and R2 refuse them
  with PIE-R1004 `PACKAGE_ROOT_ENTRY` (`export_bundle` of a DuckDB or
  SQLite query keeps its route's detail), since a compiled record holds no
  package identity yet. Only the root package's tables and queries are
  emitted; no command computes a pin (a stale root pin's error states the
  digest found) or shows the package graph; a
  diamond in the package graph is refused, and remote packages, version
  ranges and lockfiles are absent; `schema_version = 3` stays refused
  everywhere ([what stays refused](project-package.md#what-stays-refused)).
- Some refusals name too few readers: `fmt --project` on
  a `schema_version = 3` root says it needs `schema_version = 2` and
  points to `pietto fmt FILE`, where converting the root to 4 also works;
  `emit-sql --project` on schema 1 says it needs schema 2; and the shared
  schema 3 refusal does not list `fmt --project` and `pietto lsp` among
  the commands that read a schema 4 root.
- The capability-portability report of `[capability_environment]` is gone
  until a later phase restores it.
- Parse recovery can still take longer than in `0.2.3` on other errors
  repeated many times, such as many `source` lines that each end after
  their `=`; the diagnostics are the same.
- The check that refuses a SQLite file held by the calling process reads
  `/proc/self/fd`; where it cannot, or when the file is opened after
  Pietto's open, it is not seen: do not open these files with another
  SQLite library in a process that runs Pietto calls on them
  ([SQLite file route](execution.md#sqlite-file-route)).
- A job lock that the process released stays held while a child process
  that another thread started during the call that held it is alive and
  has not replaced its image: briefly for a subprocess, but until it exits
  for a forked worker such as `multiprocessing`'s fork start method on
  Linux; until then every claim of that lock is refused as busy
  (PIE-R1009).
- Linux aarch64 and macOS arm64 are not verified; Windows stays
  compile-only.
- CPython 3.15 installs and nothing is verified there.
- The [known limitations of 0.2.4](#known-limitations-of-024) that the
  subsections above do not change still hold, and with them those of
  `0.2.3` that it carries forward.

## The native switch public alpha release notes — 0.2.4

**Status:** These notes cover `0.2.4`, the switch of Pietto to its native
build. It is still a public alpha: the package keeps the
`Development Status :: 2 - Pre-Alpha` classifier, and its GitHub release is
a pre-release (PL.153 (1)). Until the first stable release no release owes
compatibility with an earlier one
([compatibility policy](spec/compatibility-policy-v1.md#before-the-first-stable-release)):
`0.2.3` is the regression oracle, and each difference from it is listed
below in one line. Publication requires the four accepted wheels on GitHub
and PyPI, `SHA256SUMS` on GitHub and the annotated `v0.2.4` tag; there is
no sdist. `0.2.4` requires CPython 3.13 or later. The compiler and CLI are
qualified on CPython 3.13 and 3.14 for Linux x86-64 and are compile-only on
Windows x86-64 with CPython 3.13; Linux aarch64 and macOS arm64 install and
are not verified, and the [support matrix](spec/support-matrix-v1.md)
states every cell.

### Breaking changes and repairs against 0.2.3

These changes against `0.2.3` can change what a program, a script or an
environment that worked with `0.2.3` gets. The correctness and fail-open
repairs among them are listed here, as the compatibility policy lists such
[repairs](spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs).
To keep the behaviour of `0.2.3`, pin that exact version, for example
`pip install "pietto==0.2.3"`, or
`pip install "pietto[execute-postgres]==0.2.3"` with an extra.

- **The Python implementation is retired.** `parse_source(...).ast`,
  `pietto.semantic`, `pietto.ir`, `pietto.sql.emit_postgres_sql`,
  `pietto.generated` and `pietto.indentation` are gone, and with them the
  tool contract that `0.2.3` kept for the VS Code extension's sync script;
  `antlr4-python3-runtime` leaves the install. See
  [The Python implementation is retired](#the-python-implementation-is-retired).
- **CPython 3.13 or later.** On CPython 3.12 an installer keeps `0.2.3`.
  See [CPython 3.13 or later](#cpython-313-or-later).
- **Only four native wheels, and no sdist.** CPython 3.13 or later on Linux
  x86-64 or aarch64 with glibc 2.28 or later, macOS arm64 11.0 or later and
  Windows x86-64. Free-threaded CPython, another Python implementation,
  musl, macOS x86-64 and Windows arm64 get no `0.2.4`; an installer there
  finds `0.2.3` or nothing. See
  [Native wheels for four platforms, and no sdist](#native-wheels-for-four-platforms-and-no-sdist).
- **Known differences from `0.2.3`.** A few inputs that `0.2.3` accepted
  are refused: a server certificate that names the host only in its common
  name; a bundle exported before an installed file's `RECORD` row was
  edited, and a package that holds a directory that cannot be listed; a
  SQLite file that the calling process itself holds open; an ADBC driver
  library whose bytes are not those that its `RECORD` lists; the job store
  on Linux aarch64. A `VerifiedExport` behaves differently as a Python
  object, a DuckDB error after the first chunk comes before any batch, on
  CPython 3.14 a few values follow CPython 3.13.13's tables, after a
  syntax error the parser can report other diagnostics with the same
  codes, `pietto lsp` can answer at other times when its input comes
  faster than it reads or breaks off, `pietto.compiler` words its answer
  to a project path that holds NUL differently, and some nesting limits
  differ
  ([Nesting limits in the native build](#nesting-limits-in-the-native-build)).
  See [Known differences from 0.2.3](#known-differences-from-023).
- **The extras pin no Python driver.** `execute-postgres`, `execute-mysql`
  and `execute-duckdb` install PyArrow alone, and `execute-postgres-adbc`
  PyArrow and `adbc-driver-postgresql`; `psycopg`,
  `mysql-connector-python`, `duckdb` and `adbc-driver-manager` are no longer
  pinned or checked, and only `adbc-driver-manager` still comes in, as the
  driver package's own dependency. See
  [PostgreSQL without psycopg](#postgresql-without-psycopg),
  [MySQL without mysql-connector-python](#mysql-without-mysql-connector-python),
  [DuckDB without the duckdb package](#duckdb-without-the-duckdb-package) and
  [ADBC without adbc-driver-manager](#adbc-without-adbc-driver-manager).
- **SQLite's qualification follows the wheel.** `sqlite_file` and the job
  store run and check the wheel's own SQLite, so on Linux x86-64 the
  interpreter's SQLite no longer matters. See
  [Native wheels for four platforms, and no sdist](#native-wheels-for-four-platforms-and-no-sdist).
- **Three contract sentences restated.** The command line's usage text,
  the certificate checks of `postgres_rows` and `mysql_rows`, and the
  SQLite that `sqlite_file`, the job store and reference sinks run are
  stated without CPython's `argparse`, libpq's, OpenSSL's or `sqlite3`'s
  wording; what they promise is unchanged. See
  [The Python implementation is retired](#the-python-implementation-is-retired).
- **Compiled bundles and saved jobs** made under `0.2.3` or earlier are
  refused, as with every release: `load_bundle` refuses such a bundle with
  PIE-R1005, and every call given such a saved job but `inspect_job`
  refuses it with PIE-R1009 `JOB_COMPATIBILITY`. Recompile from source, or
  keep an exact `pietto==0.2.3` environment for them.
- **Repairs.** An installed code file that cannot be read refuses the
  code identity with PIE-R1005 `COMPILED_CODE_ORIGIN` instead of failing
  with PIE-R1999
  ([an unreadable installed code file](#an-unreadable-installed-code-file-refuses-the-code-identity));
  `mysql_rows` trusts only the caller's `ca_file`, no longer the system's
  CA store as well, a fail-open repair
  ([`mysql_rows` and its CA file](#mysql_rows-trusts-only-the-callers-ca-file));
  a project that reads a member of a relation cycle in a WHERE reports the
  cycle's PIE-S2302 where `0.2.3` stopped with an internal error
  ([a read of a relation cycle member](#a-read-of-a-relation-cycle-member));
  and `pietto --help` no longer calls `pietto lsp` alpha
  ([the help text](#pietto---help-no-longer-calls-pietto-lsp-alpha)).

### Highlights

- **One implementation, the same bytes.** The compiler, the CLI,
  `pietto lsp`, execution and `pietto.interop`'s checks run natively, and
  give `0.2.3`'s stdout, stderr, exit codes, JSON, SQL and files byte for
  byte on the reference interpreter, on every one of the conformance
  corpus's 75,382 cells but for the breaking changes and repairs above,
  the version that `pietto --version` and `pietto lsp` print, and a
  compiled bundle's identity records, which name the build.
- **Four platforms.** Native wheels for Linux x86-64 and aarch64, macOS
  arm64 and Windows x86-64; Linux aarch64 and macOS arm64 install and are
  not verified, as with `0.2.3`.
- **No runtime dependency.** The core package needs no other distribution.
- **The editor vocabulary.** The wheel carries `pietto/vocabulary.json` for
  the VS Code extension ([the vocabulary file](#the-vocabulary-file),
  alpha).

### Upgrading from 0.2.3

- **Python names.** Replace `pietto.sql.emit_postgres_sql(build_ir(...))`
  with `pietto emit-sql FILE --dialect postgres` or, for a project,
  `pietto.compiler.compile_sql(...)`; use `parse_source(source).diagnostics`
  for diagnostics only.
- **Environments off the four wheels.** Upgrading there keeps `0.2.3`; pin
  it explicitly to make that visible.
- **Extras.** Unchanged names; each pins only what its route loads (above).
- **`antlr4-python3-runtime`, `psycopg`, `psycopg-binary`,
  `mysql-connector-python` and `duckdb`** stay installed after an upgrade
  until removed; nothing of Pietto uses them (`adbc-driver-manager` stays
  as `adbc-driver-postgresql`'s own dependency).
- **Bundles and saved jobs.** Export again from the projects with `0.2.4`;
  restart every process that imported Pietto.

### The native build

Pietto's wheel holds the extension module `pietto._native`, which the
Rust workspace under `rust/` builds, beside the Python package that calls
it. A checkout builds it with `maturin build --release --locked`, with
maturin 1.16.0 installed by hash from `ci/maturin-requirements.txt`, the
Rust toolchain that `rust-toolchain.toml` pins and a C/C++ compiler; an
install whose extension cannot be imported fails at import.

An install identifies its code by its build: its compiled bundles and
saved jobs carry the digest that its build recorded while every installed
code file keeps the bytes that its wheel's `RECORD` lists, and a new
identity after an installed file changes.

Every change of Pietto is built and tested natively in CI: the Rust
crates' tests run on Linux x86-64 and aarch64, macOS arm64 and Windows
x86-64, the native wheel is built and smoked on each of them, and the
whole test suite and the package checks run on the Linux x86-64 native
wheel.

### The compiler in the native build

Pietto now compiles in Rust: `check`, `explain`, `fmt` and
`migrate` of single files; `emit-sql` of single files for PostgreSQL,
MySQL and SQLite; `check` and `fmt` of projects, their relation column
view and their Explain; `emit-sql` of projects, `compile_sql` and
`compile_all_sql` for PostgreSQL and MySQL; and `pietto lsp`. Each gives
the bytes that `0.2.3` gives, its diagnostics, SQL and JSON
included, but for the [known differences](#known-differences-from-023).

### `pietto --help` no longer calls `pietto lsp` alpha

`pietto --help` now describes the `lsp` command as "serve editor
diagnostics over the Language Server Protocol", without the "(alpha)"
that `0.2.3` printed: from the freeze release `0.2.3` its protocol is
frozen, and only the editor features that
[editor support](editor-lsp.md) names stay alpha. Only the help text
changes, as [the CLI](spec/compatibility-policy-v1.md#the-cli) allows
in a `0.2.x` release; the command, its options and its output are
unchanged.

### An unreadable installed code file refuses the code identity

This is a correctness repair: as the
[compatibility policy](spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs)
asks, the release notes list it at the top (PL.144 (3)).

An install whose package holds a code file that cannot be read, such
as a directory named like a module (`*.py`), now refuses the installed
code's identity, as a symlinked code file already refused it: every call that reads the identity, such as
`compile_query`, `load_bundle` and `execute`, refuses with the detail
`COMPILED_CODE_ORIGIN`. Before, it failed on the `OSError` of the read,
which the execution API reported as the unclassified PIE-R1999. An install
whose code files can all be read keeps its identity.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R1005 | `compile_query` or `load_bundle` on an install whose package holds a `*.py` entry that cannot be read | PIE-R1999 | PIE-R1005 `COMPILED_CODE_ORIGIN` |

### `mysql_rows` trusts only the caller's CA file

This is a fail-open repair: as the
[compatibility policy](spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs)
asks, the release notes list it at the top (PL.100 (iii), PL.147).

`MySQLAccess.ca_file` is the one trust anchor that `mysql_rows` promises.
In `0.2.3` the pinned `mysql-connector-python` also trusted the
system's default CAs (OpenSSL's default store, which `SSL_CERT_FILE` and
`SSL_CERT_DIR` can name), so it sent the handshake response, with the
account's credentials, to a server whose certificate chained only to one of
them. The connection's TLS context now trusts only `ca_file`. The TLS
versions, the certificate and host name checks and the refusal of a
`ca_file` that cannot be read are unchanged but for the
[known differences](#known-differences-from-023).

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R2004 | `mysql_rows` against a server whose certificate chains to a system CA and not to `ca_file` | connects | PIE-R2004 `CONNECTION_FAILED` in the TLS handshake |

### Execution and interop in the native build

Pietto now also runs its runtime in Rust:
`compile_query`, `export_bundle` and `load_bundle`; `execute` on every
route, with its handles and batches; the workspace, job and sink calls,
`save` and `relay_live`, publication and R2, `open_saved_read` and
`verified_export`; the six functions of `pietto.interop`; and project
`emit-sql`, `compile_sql` and `compile_all_sql` for SQLite and DuckDB.
Each gives the bytes that `0.2.3` gives, its refusals included,
but for the [known differences](#known-differences-from-023). `ResultBatch`, `ResultHandle`,
`SavedRead` and `VerifiedExport` are the native module's classes, which
carry the documented surface of `0.2.3`'s: their docs,
signatures and dataclass fields, subclassing and the interpreter's own
`TypeError` for a call that does not bind.

The drivers are compiled into the native module, their versions pinned
in its code identity, while each route still needs its extra and refuses
a missing one as `0.2.3` did: `postgres_rows` and `mysql_rows`
use the native module's own clients, with TLS through `rustls` trusting
only the caller's CA; `sqlite_file`, the job store and the sink use the
native build's own SQLite 3.53.1; `duckdb_arrow` runs DuckDB `2.0.1`
with `icu`, `json` and `parquet` beside its core functions, as the
`duckdb` package does, so its extensions and collations are
`0.2.3`'s; and `postgres_adbc` loads the installed
`adbc-driver-postgresql` library through ADBC's C interface. Pietto
never opens a job store, sink or SQLite file through two SQLite
copies on Pietto's own paths.

### The command line in the native build

Pietto now reads the command line in Rust: every `pietto`
command and `pietto.compiler` parse their arguments with Pietto's
own port of `argparse`, which gives the values that the running
interpreter's `argparse` gives and writes its usage, help and error
texts at the terminal's width. On a CPython release outside those whose
`argparse` it was read from, 3.13.12 to 3.13.18 and 3.14.0 to 3.14.10,
those texts may differ from that release's own.

### Nesting limits in the native build

The native build bounds how deeply an expression may nest with limits of
its own, so that deep nesting is refused rather than overflowing the
stack. They follow the limits that Python's recursion set in `0.2.3` on
CPython 3.13.13, where `pietto.execution.compile_query` also moves them
with the caller's Python frames and `sys.getrecursionlimit()`, and the
native build refuses as `0.2.3` does, but earlier in these cases:

- a joined query's `on` that chains a comparison and Boolean fields with
  `and`, as `on rows.id == r.id and rows.flag and rows.flag`: one level
  earlier;
- in a project with `schema_version = 1`, a `let` value chained with `+`
  that only `select` reads, in `pietto lsp`: one level earlier;
- `compile_query` after `sys.setrecursionlimit` raises the limit past
  1000 plus the caller's frames: the limits that 1000 sets;
- a nest that a closing token ends, such as parentheses, `abs(abs(…))`,
  `coalesce(…, 1)`, `id + (id + (…))` or `id in (id in (…))`: 6 to 20
  levels earlier than a `0.2.3` process that parses it for the first
  time, and earlier still than one that has parsed such nests before;
- a chain of unary operators before `any(…)` or before an aggregate's
  arguments after `order by`, in some positions, such as a type argument
  or a select item, as `- - … any(id for c in rows)`: one level
  earlier.

### The vocabulary file

The wheel now carries `pietto/vocabulary.json`, which
`importlib.resources.files("pietto").joinpath("vocabulary.json")` reads:
the token and rule names of the generated lexer and parser and the
built-in function, type, aggregate and window function names. The Pietto
extension for VS Code reads it in place of `pietto.generated` and the
semantic modules, which `0.2.4` retires. It is alpha and for the editor
extension only: its name, location and format may change in any release,
as [editor support](editor-lsp.md#the-vocabulary-file-alpha)
states.

### ADBC without adbc-driver-manager

`pietto[execute-postgres-adbc]` no longer pins `adbc-driver-manager`: the
`postgres_adbc` route loads the driver library of the pinned
`adbc-driver-postgresql==1.13.0` with the ADBC driver manager built into the
wheel, finds the driver package without importing it, and neither checks
nor imports `adbc_driver_manager`. The driver package still installs its
own `adbc-driver-manager` dependency, of whatever version it accepts, where
`0.2.3` refused any version but `1.13.0` with `PIE-R2002`
`POSTGRES_ADBC_DRIVER_PROFILE`. A shadowing `adbc_driver_postgresql` package
is still refused with that code, now before it is imported, and the driver
library must still be the file that the pinned distribution's `RECORD`
lists.

### A read of a relation cycle member

When a table or query reads a member of a relation cycle, such as a
relation `let` that reads itself, with an `in` or `scalar` read in its
WHERE, `check`, `explain` and `emit-sql` of the project now report the
cycle's PIE-S2302, and a `scalar` read's PIE-S2348 as for a read of any
failing relation. `0.2.3` stopped there with an internal ValueError
(`explain` and `emit-sql` refused the project).

### DuckDB without the duckdb package

`pietto[execute-duckdb]` now installs `pyarrow==26.0.1` alone: the
`duckdb_arrow` route runs the DuckDB `2.0.1` engine built into the wheel,
so the extra no longer installs `duckdb` and the route neither checks nor
imports a `duckdb` or `_duckdb` module. An environment without the package
runs the route, and an installed one of another release, `2.0.0` from
`0.2.2` included, or a shadowing copy changes nothing: `0.2.3` refused them
with `PIE-R2001` `EXECUTION_DEPENDENCY_MISSING` or `PIE-R2002`
`EXECUTION_DRIVER_VERSION`. The engine must still report `v2.0.1` and its
source id (`PIE-R2002` `DUCKDB_DRIVER_PROFILE`). `THIRD_PARTY_NOTICES.md` no
longer lists the `duckdb` package; the engine's own notices stay under
"Native wheels".

### Known differences from 0.2.3

Until the first stable release no release owes compatibility with an
earlier one
([compatibility policy](spec/compatibility-policy-v1.md#before-the-first-stable-release)):
`0.2.3` is the regression oracle, and `0.2.4` differs from it only where
its own answer is also correct. Each difference is one line here; those
that a conformance corpus cell or a reproducer test shows are also rows of
`tests/conformance/register.toml`, named in parentheses.

- `postgres_rows` and `mysql_rows` with a `ca_file` refuse in the TLS
  handshake, with `PIE-R2004` `CONNECTION_FAILED`, a server certificate
  that names the host only in its common name, which libpq or OpenSSL
  accepted, and any other certificate that Pietto's TLS client refuses
  (RG-SW-23, RG-SW-23-MYSQL).
- `postgres_rows` neither checks nor imports psycopg, so `PSYCOPG_IMPL`, a
  findable `psycopg_c` or another psycopg no longer refuses
  ([PostgreSQL without psycopg](#postgresql-without-psycopg); RG-D-L3N2-2).
- `postgres_adbc` refuses a driver library whose bytes differ from what
  `adbc-driver-postgresql`'s `RECORD` lists, with the detail
  `POSTGRES_ADBC_DRIVER_PROFILE`, where `0.2.3` loaded it (RD-R-W9-42).
- A `sqlite_file` input, a workspace's `store.sqlite` or a reference sink's
  `sink.sqlite` that another descriptor of the calling process holds open
  is refused before it is opened, with `PIE-R2004` `SQLITE_FILE_IN_PROCESS`,
  `PIE-R1009` `WORKSPACE_IN_PROCESS` or `SINK_IN_PROCESS`, since two copies
  of SQLite in one process can corrupt it
  ([one SQLite per file](execution.md#sqlite-file-route)) (RD-R-W9-35).
- `duckdb_arrow` fails at the first read, with no batch, when DuckDB raises
  an error after the result's first chunk, where `0.2.3` first delivered
  the batches that DuckDB had buffered; both fail with `PIE-R3003`
  (RD-R-W9-51).
- `duckdb_arrow` neither checks nor imports duckdb or `_duckdb`, so a
  shadowing `_duckdb` module first on `sys.path` or another duckdb
  release no longer stops a query, which runs the engine built into the
  wheel ([DuckDB without the duckdb package](#duckdb-without-the-duckdb-package);
  RD-PL150-5).
- On Linux aarch64 `create_workspace` refuses the wheel's SQLite build with
  `PIE-R1009` `WORKSPACE_PROFILE_SQLITE`, where `0.2.3` accepted a
  qualified ext4 mount (RG-SW-15).
- An installed code file whose `RECORD` row was edited while the file is
  unchanged gives the code a new identity, so `load_bundle` refuses a bundle
  exported before with `PIE-R1005` `PUBLIC_BUNDLE_CODE_IDENTITY`; a
  directory under the package that cannot be listed makes `compile_query`
  and `load_bundle` refuse with `PIE-R1005` (RG-SW-13).
- A `VerifiedExport` has the default `repr`, `dataclasses.replace`,
  `asdict` and `astuple` raise `AttributeError` on it, and calling the
  class raises `TypeError`; its fields and the rows it delivers are the
  same (RG-SW-14).
- On CPython 3.14 and later Pietto answers as `0.2.3` does on CPython
  3.13.13 where `0.2.3` followed the interpreter: a `Timestamp` constant or
  `--set` value at `24:00:00` is refused, and module import names and R2's
  `purpose` are read with Unicode 15.1's tables.
- After a syntax error the parser can report other diagnostics than
  `0.2.3`, and both refuse the source with the same diagnostic codes:
  the first diagnostic can name an earlier token or another expectation,
  as `Unexpected 'f0'.` where `0.2.3` reported
  `Unexpected 'f0'; expected 'in'.`; in a deep nest that also holds a
  syntax error, either one can report
  `Parser recursion limit exceeded while processing source.` where the
  other reports the syntax error; and the follow-on diagnostics can be
  fewer or other ones.
- Nesting depth stays bounded, and a too-deep expression or project module
  is refused with the same diagnostics, but some thresholds differ from
  `0.2.3`'s ([nesting limits](#nesting-limits-in-the-native-build)).
- `compile_sql` and `compile_all_sql` of `pietto.compiler`, given a
  project path that holds a NUL character, return `INPUT_REJECTED` with
  the `project_root` error "Project root does not exist or is not
  accessible." where `0.2.3` said "Project root could not be pinned."
- `pietto lsp` still analyses only when its input falls idle, but it
  reads faster than `0.2.3`: when a client writes faster than the server
  reads, it can publish diagnostics earlier and answer deferred requests
  in another order, and when the input breaks or ends, requests still
  waiting for an idle point can go unanswered where `0.2.3` answered
  them, or the other way round. Every answer that both give and the
  diagnostics of each document version are the same.
- Compiled bundles and saved jobs that an earlier release made are refused,
  as between any two releases: `load_bundle` with `PIE-R1005`, and every
  call given such a saved job but `inspect_job` with `PIE-R1009`
  `JOB_COMPATIBILITY`.

### MySQL without mysql-connector-python

`pietto[execute-mysql]` now installs `pyarrow==26.0.1` alone: the
`mysql_rows` route connects with the MySQL client built into the wheel, so
the extra no longer installs `mysql-connector-python` and the route neither
checks nor imports it. An environment without it runs the route, and an
installed one of another version or a shadowing `mysql` package changes
nothing: `0.2.3` refused them with `PIE-R2001`
`EXECUTION_DEPENDENCY_MISSING` or `PIE-R2002` `EXECUTION_DRIVER_VERSION`.
The route checks PyArrow instead: an absent one is `PIE-R2001` and another
release `PIE-R2002`, before any connection, and a job of the route is
refused for them when it is submitted. `THIRD_PARTY_NOTICES.md` no longer
lists `mysql-connector-python`.

### Native wheels for four platforms, and no sdist

`0.2.4` publishes four wheels, each a `cp313-abi3` wheel that installs on
CPython 3.13 or later ([CPython 3.13 or later](#cpython-313-or-later)), and
no sdist (PL.143 (7)):

| Platform | Wheel tag | Support |
| --- | --- | --- |
| Linux x86-64, glibc 2.28 or later | `manylinux_2_28_x86_64` | as `0.2.3` claimed it |
| Windows x86-64 | `win_amd64` | as `0.2.3` claimed it: compile-only |
| Linux aarch64, glibc 2.28 or later | `manylinux_2_28_aarch64` | installs; not verified |
| macOS arm64, macOS 11.0 or later | `macosx_11_0_arm64` | installs; not verified |

The [support matrix](spec/support-matrix-v1.md#interpreters-and-platforms)
keeps every claim that `0.2.3` made on CPython 3.13 and 3.14 and adds no
qualified cell; the package
classifiers still name Linux and Windows only. There is no wheel for
free-threaded CPython such as `3.14t`, for another Python implementation,
for Linux with musl or with glibc before 2.28, for macOS x86-64, for
Windows arm64 or for another architecture. With no sdist, an installer
there does not build Pietto from source: it finds `0.2.3`'s pure wheel or
installs nothing: pip 26.1.1 and uv 0.11.19 both resolve to that wheel
there, measured offline, but on free-threaded CPython, where only pip was
measured. CPython 3.15 installs the abi3 wheel, and nothing is
verified there.

Each wheel builds in Pietto's native code, its own SQLite 3.53.1 and its
DuckDB engine with the extensions that the `duckdb==2.0.1` package of
`0.2.3` loads, `core_functions`, `icu`, `json` and `parquet`. The
execution extras pin only what their route loads: PyArrow, and for
`execute-postgres-adbc` also `adbc-driver-postgresql`, whose driver
library that route loads. The native build imports none of `psycopg`,
`mysql-connector-python`, `duckdb` or `adbc-driver-manager`, and no route
checks them ([PostgreSQL without psycopg](#postgresql-without-psycopg)).

SQLite's qualification now follows the wheel, not the interpreter.
`sqlite_file` and the job store check the SQLite that the wheel carries,
the measured build of SQLite 3.53.1 compiled by the release recipe, and no
longer the SQLite that CPython's `sqlite3` links. On Linux x86-64 an
interpreter whose own SQLite did not qualify, such as one that links the
system's SQLite, now passes the check. On every other platform
`sqlite_file` still refuses with `PIE-R2002` `SQLITE_BUILD`, and the job
store stays unavailable: on Linux aarch64 `create_workspace` refuses with
`PIE-R1009` `WORKSPACE_PROFILE_SQLITE`, a known difference, on macOS with
`WORKSPACE_PROFILE_PLATFORM`, and on Windows reading a workspace or
saved-result name from `pietto.execution` raises `ModuleNotFoundError` for
`fcntl`, both as in `0.2.3`. Saved results, relay, jobs, R2 and
`sqlite_file` stay alpha, qualified on CPython 3.13.13.

Each wheel carries in its `.dist-info/licenses/` the license texts of the
code that it builds in, which `THIRD_PARTY_NOTICES.md` lists under Native
wheels: the Rust crates and the Rust standard library, DuckDB and the code
that it bundles, and the C++ runtime of the wheel's platform. The ANTLR
texts leave the wheel with the generated parser that `0.2.3` shipped.

### PostgreSQL without psycopg

`pietto[execute-postgres]` now installs `pyarrow==26.0.1` alone: the
`postgres_rows` route connects with the PostgreSQL client built into the
wheel, so the extra no longer installs `psycopg[binary]`, and the route
neither checks nor imports psycopg, psycopg-binary or a `psycopg_c`
module. An environment without psycopg runs the route, and an installed
psycopg of another version, a shadowing copy, `PSYCOPG_IMPL` and a
findable `psycopg_c` change nothing: `0.2.3` refused them with
`PIE-R2001` `EXECUTION_DEPENDENCY_MISSING`, `PIE-R2002`
`EXECUTION_DRIVER_VERSION` or `PIE-R2002` `POSTGRES_DRIVER_LIBRARY`. An
absent PyArrow is still `PIE-R2001` and another release `PIE-R2002`,
before any connection, and a job of the route is refused for them when it
is submitted. `THIRD_PARTY_NOTICES.md` no longer lists psycopg or
psycopg-binary.

### CPython 3.13 or later

`0.2.4` requires CPython 3.13 or later; Python 3.12 users stay on `0.2.3`.
Its wheels are `cp313-abi3` wheels that declare `Requires-Python: >=3.13`
(PL.149 (2)), so pip and uv on CPython 3.12 resolve `pietto` to
`0.2.3`'s pure wheel, which keeps working there, and refuse a `0.2.4` wheel
named on the command line for its Python requirement. On CPython 3.12 a
daemon thread still inside a call into the native extension when the
interpreter exits can end the process with `SIGABRT` (CPython gh-87135,
fixed from 3.13), which the extension cannot prevent.

### The Python implementation is retired

`0.2.4` switches Pietto to its native build. Every install now runs the
compiler, the CLI, `pietto lsp`, execution and the checks of
`pietto.interop` in the extension module `pietto._native`, and the Python
implementation that `0.2.3` shipped has left the package. `0.2.3` is the
regression oracle, not a contract
([before the first stable release](spec/compatibility-policy-v1.md#before-the-first-stable-release)):
for every program, project, request and file, `0.2.4` gives the bytes that
`0.2.3` gives on CPython 3.13.13 on Linux x86-64, its stdout and stderr,
exit codes, JSON, SQL, diagnostic texts and written files, but for the
[breaking changes and repairs](#breaking-changes-and-repairs-against-023)
and the [known differences from 0.2.3](#known-differences-from-023), the
version that `pietto --version` and `pietto lsp`'s `serverInfo` print, and
a compiled bundle's identity records (`QueryBundle`'s `pin`, `producer`
and `compatibility`), which name the build. The
conformance corpus in `tests/conformance/` checks this against `0.2.3`'s
stored outcomes (on every change of Pietto, CI compares a fixed subset
of 399 of its 75,382 cells on CPython 3.13.13 on Linux x86-64: 366 of
the CLI's commands and `pietto.compiler`, 3 bundle exports, 8 of
`pietto lsp` and 22 execution sessions; Linux aarch64 then runs the
same 399 cells against that run's Linux x86-64 outcomes, and macOS arm64
the same 399 and Windows x86-64 the 369 that are neither `pietto lsp`
cells nor execution sessions against `0.2.3` on the same runner, macOS's
execution sessions against the Linux x86-64 outcomes; aarch64 and macOS
refuse the two `sqlite_file` sessions by design with PIE-R2002
`SQLITE_BUILD`, as the comparison expects).

The switch retires the Python names that only the Python implementation
gave a meaning (PL.109 (7)); `0.2.3`'s documentation marked them
deprecated:

- the `.ast` of the result of `pietto.parser_api.parse_source(source)` and
  the AST objects behind it; `parse_source(source).diagnostics` stays;
- `pietto.semantic`, `pietto.ir` and their exports, among them `analyze`,
  `build_ir` and `ScriptIR`, and `pietto.sql.emit_postgres_sql`, which
  took that IR: compile with `pietto emit-sql` or
  [`pietto.compiler`](spec/python-compile-api-v1.md) instead;
  `pietto.sql`'s `SqlArtifact`, `SqlArtifactKind` and `SqlResult` stay;
- `pietto.generated` and `pietto.indentation`, and with them the tool
  contract that `0.2.3` kept for the VS Code extension's sync script. The package
  carries the [vocabulary file](editor-lsp.md#the-vocabulary-file-alpha)
  `pietto/vocabulary.json` for the extension instead, an alpha surface
  whose name and format may change in any release;
- every other module of the Python implementation, none of them public:
  341 files and 371,767 lines are deleted from `src/pietto`, the
  generated parser moves to `tools/parser_oracle/` for development only,
  and 23 small Python modules stay, which call the extension.

The [compatibility policy](spec/compatibility-policy-v1.md#python-surface-and-module-boundary)
lists the Python names that stay public. `antlr4-python3-runtime` leaves
the install: the core package depends on no other distribution.

`pietto.execution`'s `ResultBatch`, `ResultHandle`, `SavedRead` and
`VerifiedExport` are now classes of the extension module. They keep their
names, documentation, signatures and data; how a `VerifiedExport` object
behaves as a Python object differs, as the known differences state.

Three contract sentences written in the Python implementation's terms are
restated without changing what they promise:

- the command line's usage messages are the text of the running
  interpreter's `argparse` as Pietto has read it, for CPython 3.13.12 to
  3.13.18 and 3.14.0 to 3.14.10; a later micro version
  prints the text of the newest one read in its minor version, and CPython
  3.15 or later that of 3.14.10
  ([Python compile API](spec/python-compile-api-v1.md#equality-law));
- `postgres_rows` checks a server's certificate with Pietto's own TLS
  client, no longer with libpq, and `mysql_rows` no longer with OpenSSL
  ([TLS](spec/support-matrix-v1.md#tls));
- `sqlite_file`, the job store and reference sinks run the SQLite that the
  wheel carries, no longer the standard library's `sqlite3`
  ([SQLite file route](execution.md#sqlite-file-route)).

`0.2.4` also requires CPython 3.13 or later: on CPython 3.12 an installer
keeps `0.2.3` ([CPython 3.13 or later](#cpython-313-or-later)).

The releases after `0.2.4` stay `0.2.x` until the work of Phases 84 to 89
has shipped. They follow the compatibility policy's rules on repairs and
how they are listed, although no release before the first stable one owes
compatibility, and the breaking items planned after the switch, such as
Nullability v2, wait for `0.3.0`
([the releases after `0.2.4`](spec/compatibility-policy-v1.md#the-releases-after-024)).

### Known limitations of 0.2.4

- The check that refuses a SQLite file held by the calling process reads
  `/proc/self/fd`; where it cannot, or when the file is opened after
  Pietto's open, it is not seen: do not open these files with another
  SQLite library in a process that runs Pietto calls on them
  ([SQLite file route](execution.md#sqlite-file-route)).
- The parser can take much longer than `0.2.3` to refuse a source with a
  long run of tokens that it must skip, such as `from` repeated inside a
  `union all:` block: the diagnostic is the same, but the time grows with
  the square of the run's length, about 39 s against `0.2.3`'s 2.4 s at
  20,000 repetitions. A fix is planned.
- Linux aarch64 and macOS arm64 are not verified; Windows stays
  compile-only.
- CPython 3.15 installs and nothing is verified there.
- The [known limitations of 0.2.3](#known-limitations-of-023) that the
  subsections above do not change still hold, MySQL beyond the cadence,
  MySQL enum values and the key-choice bounds among them.

## The 0.2.x freeze public alpha release notes — 0.2.3

**Status:** These notes cover `0.2.3`, the freeze release of the `0.2.x`
line. It is still a public alpha: the package keeps the
`Development Status :: 2 - Pre-Alpha` classifier. Its package code is
that of the `0.2.x` freeze but for its version. From `0.2.3` a later
`0.2.x` release changes only what the
[compatibility policy](spec/compatibility-policy-v1.md) allows, and the
[support matrix](spec/support-matrix-v1.md) states what is supported and
on which receipt. Publication requires the accepted wheel and sdist on
GitHub and PyPI and the annotated `v0.2.3` tag. The compiler and CLI are
qualified on CPython 3.12, 3.13 and 3.14 for Linux x86-64, and they are
compile-only on Windows x86-64 with CPython 3.12 and 3.13; macOS, Linux
aarch64 and other platforms are not verified.

### Breaking changes and repairs against 0.2.2

These changes against `0.2.2` can change what a program, a script or an
environment that worked with `0.2.2` gets. The correctness and fail-open
repairs among them are listed here, as the compatibility policy lists such
[repairs](spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs),
and each change of public SQL among them was authorized as an item of its
own. To keep the behaviour of `0.2.2`, pin that exact version, for example
`pip install "pietto==0.2.2"`, or
`pip install "pietto[execute-postgres]==0.2.2"` with an extra, or
`pietto==0.2.2` in a requirements file. Recompiling, reading saved results
and running again stay separate, as the upgrading steps below describe.

- **Compiled bundles and saved jobs** made under `0.2.2` or earlier are
  refused under `0.2.3`, as with every release: `load_bundle` refuses such
  a bundle with PIE-R1005, and every call given such a saved job but
  `inspect_job` refuses it with PIE-R1009 `JOB_COMPATIBILITY`. That
  refusal, not a misreading, is what the contract promises, provided every
  process that imported Pietto restarts after the installed code changes.
  Pietto neither migrates nor rewrites them: keep an exact `pietto==0.2.2`
  environment for retained `0.2.2` bundles and saved jobs, or recompile
  from source. See
  [The Python API contracts leave alpha](#the-python-api-contracts-leave-alpha).
- **Joined aggregates that could count a row twice are refused.** In an
  EXPLICIT_MODULES project `0.2.2` keyed the rows of a grouped query by
  its first outputs, as many as its GROUP BY items. A query that selects
  one GROUP BY key under two names beside another key, as
  `select: k = key, j = key, grp` under `group by: key, grp`, was so keyed
  by `k` and `j`, although it has a row per `key` and `grp`. An aggregate
  over a JOIN whose `on` matches both names, as `count(l.id)` after
  `inner join l on l.key == m.k and l.key == m.j` over a reader `m` of
  that query, checked, and `emit-sql --project` wrote VERIFIED SQL that
  counts each `l` row once for each `grp` of its key. Such an aggregate is
  now refused with PIE-S2333, as a single file refuses it with PIE-S2381.
  A grouped query is now keyed by its GROUP BY items; many forms whose rows
  do not repeat keep checking through the keys that the subsections after
  it add, and the SQL of every query that emitted before and still checks
  is unchanged. A bind-safe query that `0.2.2` accepted so, and that now
  checks only because a WHERE `Float(x) == c` fixes a key, refuses at
  `execute(values=...)` a value of `c` from 2**53 in magnitude with
  PIE-R1004 `BINDING_INVALID` before any connection, where `0.2.2` bound
  it on PostgreSQL. See
  [A grouped query is keyed by its GROUP BY items](#a-grouped-query-is-keyed-by-its-group-by-items),
  whose example this is, and
  [the WHERE forms that fix a key](#a-where-that-fixes-a-key-by-a-text-literal-a-float-cast-or-not-x--c-and-a-readers-own-where-leave-a-projects-key).
- **A `Float` `==` an `Int` or `Decimal` key no longer matches the key**,
  a correctness repair. From 2**53 on one `Float` equals two such keys, so
  an aggregate over the `Float` side of such an `on` could read a row
  twice: with customers 2**53 and 2**53 + 1 and one order whose
  `customer_ref` is 2**53, the SQL that `0.2.2` emits counts that order
  twice on PostgreSQL 18.6. Such an aggregate, and one with
  an `Any` field on either side, is now PIE-S2381 at `check` and
  `emit-sql` of a single file, which wrote SQL for PostgreSQL and MySQL
  before, and PIE-S2333 at `check --project`; `explain --project` of such
  a project now fails with exit code 1. See
  [the `Float` key repair](#a-float--an-int-or-decimal-key-no-longer-matches-the-key).
- **MySQL source refusals of Pietto's reader.** On `mysql_rows`, a source
  that Pietto's own reader refuses as the attempt opens, with the cause
  `ViewSourceError`, now raises `AttemptFailed` with PIE-R2007
  (`SOURCE_QUALIFICATION`) and the reader's word as the detail, or with
  PIE-R3004 (`RESOURCE_LIMIT`) for one of six fixed bounds, where `0.2.2`
  reported PIE-R3003 with no detail; the bounds on the number of tables
  and views and on the size of their `SHOW CREATE` text are PIE-R3004
  where they were PIE-R3999. See
  [MySQL source refusals](#mysql-source-refusals-of-piettos-reader-are-pie-r2007-or-pie-r3004).
- **DuckDB 2.0.1.** The `execute-duckdb` extra installs `duckdb==2.0.1`,
  and `execute(route="duckdb_arrow")` refuses an environment that keeps
  DuckDB `2.0.0` with PIE-R2002 before any statement; reinstall with the
  extra, for example `pip install -U "pietto[execute-duckdb]"`. A DuckDB
  emission contract that names release `2.0.0` is BLOCKED with PIE-B1003
  `target_release_not_reviewed` by `emit-sql --project --dialect duckdb`,
  `compile_sql` and `compile_query`: write `2.0.1` in the contract. The
  DuckDB SQL is unchanged. See [DuckDB 2.0.1](#duckdb-arrow-route--duckdb-201).
- **Single-file MySQL `Timestamp` values are `DATETIME(6)`.** Each
  `date_trunc` of a `Timestamp` is cast to `DATETIME(6)`, and a read of a
  `Timestamp` constant or `--set` value whose fractional seconds are zero
  is written with six fractional digits, as
  `TIMESTAMP '2024-01-31 08:30:00.000000'`. The column of such a value,
  or of a value computed from it such as its `min` or `max`, is a
  `DATETIME(6)` where it was a `DATETIME`, and MySQL prints it with six
  fractional digits; the values are the same. See
  [`date_trunc`](#single-file-mysql-date_trunc-of-a-timestamp-is-datetime6)
  and [constants](#single-file-mysql-timestamp-constants-are-datetime6).
- **MySQL `nullif` of `Timestamp` values**, a correctness repair, is
  written `CAST(CAST(NULLIF(a, b) AS CHAR) AS DATETIME(6))` in single
  files and projects. Its column was a `VARCHAR(26)`, and `hour`,
  `minute`, `date_of`, `year`, `month`, `day` and `date_trunc` of it, and
  its comparison with a field, read it rounded to the second, so they
  could be wrong for a value with fractional seconds; the execution reader
  refused such a column of a project query. Under a declared
  `resource_limits.sql_bytes` at least the length of a MySQL project
  query's `0.2.2` SQL and below that of its new SQL, such a query that
  `0.2.2` verified is BLOCKED with PIE-B1007 `sql_byte_limit`. See
  [`Timestamp` `nullif`](#mysql-nullif-of-timestamp-values-keeps-its-type-and-value).
- **Single-file MySQL `nullif` of `Date` values**, a correctness repair,
  is written `CAST(CAST(NULLIF(a, b) AS CHAR) AS DATE)`. Its column was a
  `VARCHAR(10)`, and its `year`, its `date_trunc` by year or month, its
  `add_months` and its comparison with a field were wrong for a date of
  the years 1 to 99, and the `date_trunc`s and `add_months` were NULL for
  the years 100 to 999. See
  [`Date` `nullif`](#single-file-mysql-nullif-of-date-values-keeps-its-type).
- **Single-file MySQL `year`** is written `CAST(YEAR(x) AS SIGNED)`, as
  MySQL project SQL writes it. Its column is a signed `BIGINT` where it
  was MySQL's `YEAR` or an unsigned integer, so a CREATE TABLE AS keeps a
  year outside 1901 to 2155 and `year(day) - 3000` returns its negative
  value where MySQL failed. See
  [`year`](#single-file-mysql-year-is-a-signed-integer).
- **MySQL project `count` of a `Float` operation** in E4B's cells is
  written with its argument under `CASE WHEN TRUE THEN e END`, so the
  `COUNT((-x))` of a nullable `Float` field is
  `COUNT(CASE WHEN TRUE THEN (-x) END)`, with the same count. MySQL could
  count a row without computing an argument that leaves binary64, where
  PostgreSQL fails the statement; now it fails it too. Project JSON v2
  gives such an argument the `syntax` roles `aggregate_evaluate_open` and
  `aggregate_evaluate_close`. Under a declared `resource_limits.sql_bytes`
  at least the length of its `0.2.2` SQL and below that of its new SQL,
  such a `count(-x)` that `0.2.2` verified is BLOCKED with PIE-B1003
  `unary_sign_requires_int_operand`. See
  [MySQL `count`s](#mysql-project-count-of-a-float-operation-computes-its-argument).
- **`min` and `max` of a `let` in a `schema_version = 1` project**, a
  fail-open repair. Its check now types such a call in a relation without
  GROUP BY as an aggregate, as a single file does: a projection without an
  aggregate beside it, as `z = amount` beside `m = max(w)`, which passed
  in `0.2.2`, is PIE-S2312, and an expression over it reports its errors
  and warnings, as `max(w) + "a"` (PIE-S2105). See
  [`min` and `max` of a `let`](#min-and-max-of-a-let-name-in-single-files).
- **CLI stdout on Windows.** The line ends that the CLI writes to stdout
  are LF on Windows, in text and JSON format alike, where they were CRLF.
  stderr keeps CRLF there, and `fmt` and `migrate` keep the source's line
  endings; `--output` files and stdout on other platforms are unchanged.
  See [Windows support](#windows-support-for-the-cli-and-piettocompiler).
- **`pietto fmt --check`** may report a file that `0.2.2` accepted as
  formatted, such as one with `def f(x:Int)`, `a+b` or `Text(max = 255)`,
  since `fmt` now normalizes the spaces inside a line. Run
  `pietto fmt --write`, or `pietto fmt --write --project ROOT`, once after
  upgrading; the program does not change. See
  [`fmt`](#fmt-normalizes-the-spaces-inside-a-line).
- **Diagnostics of programs that stay refused.** Some programs that are
  refused in both releases get other codes, details, locations or a
  different number of diagnostics, and scripts that compare them must
  follow. `check --project` reports `min` or `max` of a `let` of a type
  they refuse with PIE-S2314 at the call instead of PIE-S2333; `round` of
  an aggregate that is refused, or of a name that is no field, no longer
  adds PIE-S2104; and a project JOIN relation whose `let:` or WHERE is
  refused also reports the errors of its later clauses
  ([refused programs](#diagnostics-of-refused-programs-say-what-stops-them),
  [`round`](#round-of-a-name-that-is-no-field-reports-that-names-error-alone),
  [JOIN relations](#a-project-join-relation-is-checked-past-a-refused-where-or-let)).
  At the start of a file, a line that only looks like a header line gets
  a PIE-P1000 that names its first word, and a file whose first line
  starts no declaration may get more or fewer syntax errors after it
  ([the header rule](#the-header-rule-leaves-the-grammar)). Refused `let`
  names in aggregate arguments and under GROUP BY report other codes
  ([aggregate arguments](#let-names-inside-aggregate-arguments),
  [grouped `let`s](#a-let-that-renames-a-grouped-field-can-be-selected)),
  and SQLite project refusals have new details and suggestions
  ([JOINs](#joins-in-sqlite-projects-alpha),
  [arithmetic](#sqlite-project-mode--range-proved-int-arithmetic-alpha),
  [windows](#windows-in-sqlite-projects-alpha)). No PIE code is added or
  retired.

### Highlights

`0.2.3` is the freeze release: the public contracts that `0.2.2` left in
alpha are frozen within `0.2.x`, and the pages below state what a later
`0.2.x` release may change. The subsections below give each change from
`0.2.2` and its limits; the notes of `0.1.2` to `0.2.2` are in the
[archive](release-notes-archive.md).

- **The freeze.** The [compatibility policy](spec/compatibility-policy-v1.md)
  states what a later `0.2.x` release may change and what stays, and the
  [support matrix](spec/support-matrix-v1.md) states each platform,
  interpreter, target and surface with the receipt it rests on.
  `pietto.compiler`, the project relation-column document, the compile,
  bundle, execute and error names of `pietto.execution` with its PIE-R
  codes, `pietto.interop` with the Arrow result format, the protocol of
  `pietto lsp` and the SQLite and DuckDB emission leave alpha, and the
  diagnostic codes freeze with their locked orders. The `duckdb_arrow` and
  `sqlite_file` routes, the saved-result, relay, job and R2 names and the
  editor features of `pietto lsp` stay alpha, each under the change clause
  of its page. See
  [the Python API contracts](#the-python-api-contracts-leave-alpha),
  [diagnostics and `pietto lsp`](#what-freezes-in-diagnostics-and-pietto-lsp),
  [`pietto.interop`](#piettointerop-and-the-result-format-are-frozen) and
  [the compatibility policy](#the-compatibility-policy).
- **CPython 3.14.** The compiler and CLI are verified with CPython 3.14 on
  Linux x86-64, beside 3.12 and 3.13, and the package declares the 3.14
  classifier; there its extras, the SQLite build, `save` and R2 are stated
  only as measured. On 3.14 the help, usage and usage errors of `pietto`
  stay plain text when the environment or a terminal asks argparse for
  colour, and `compile_sql` and `compile_all_sql` return their documents
  when stdout is closed. See [CPython 3.14](#cpython-314).
- **Windows, compile-only.** The CLI and `pietto.compiler` are supported on
  Windows x86-64 with CPython 3.12 and 3.13; no execution route, saved
  result, job or extra is claimed there.
  `emit-sql --project ROOT --all --output DIR` writes its directory there
  with CPython 3.12.4 or later. See
  [Windows support](#windows-support-for-the-cli-and-piettocompiler).
- **SQLite's second tier.** SQLite projects emit INNER and LEFT JOINs of
  `sqlite.table` sources, which the `sqlite_file` route (alpha) runs,
  range-proved `Int` arithmetic and windows over one source read without
  `group by`, each qualified on the measured SQLite 3.53.1 build under
  CPython 3.13.13 and 3.12.13 on Linux x86-64. See
  [JOINs](#joins-in-sqlite-projects-alpha),
  [the route](#joins-on-the-sqlite_file-route-alpha),
  [arithmetic](#sqlite-project-mode--range-proved-int-arithmetic-alpha) and
  [windows](#windows-in-sqlite-projects-alpha).
- **JOIN facts.** In an EXPLICIT_MODULES project, `check` and a compiled
  bundle's replay derive the keys of the queries that a JOIN reads by one
  law: a grouped query is keyed by its GROUP BY items, a `let` that renames
  a key keeps it, a relation of at most one row is keyed by no column, a
  GROUP BY key that WHERE or HAVING fixes leaves the key, and an `on`
  matches the keys of every query a JOIN reads. Aggregates over such JOINs
  that `0.2.2` refused now check, and `compile_query` compiles queries
  whose replay `0.2.2` refused. See
  [compiled JOIN facts](#compiled-bundles-rebuild-join-facts-as-check-derives-them)
  and the subsections from
  [grouped query keys](#a-grouped-query-is-keyed-by-its-group-by-items) to
  [a repeated GROUP BY key](#a-having-over-a-repeated-group-by-key-emits-sql).
- **`let` names.** An aggregate reads a `let` name inside its argument as
  the name's value, a single file accepts `min` and `max` of a `let` name,
  and a grouped relation can select a `let` that renames a field it groups
  by. See [aggregate arguments](#let-names-inside-aggregate-arguments),
  [`min` and `max`](#min-and-max-of-a-let-name-in-single-files) and
  [grouped `let`s](#a-let-that-renames-a-grouped-field-can-be-selected).
- **MySQL `count`s of E4B's operations.** MySQL projects emit a `count` of
  each `Float` operation of E4B's cells, beside GROUP BY keys that are
  fields and under a WHERE of one comparison, which `0.2.2` refused. See
  [MySQL `count`s](#mysql-project-count-of-a-float-operation-computes-its-argument).
- **Repairs.** `save`, `save_recoverable`, `recover` and `relay_live`
  return where a failed coordinator made them wait forever
  ([job coordinator](#a-failed-job-coordinator-ends-its-attempt-instead-of-waiting-forever));
  `check --project` no longer ends with a traceback for a `string_agg`
  over JOIN rows of a value that reads no field
  ([`string_agg`](#string_agg-over-join-rows-of-a-value-that-reads-no-field))
  or for an aggregate over a JOIN onto a query that reads a grouped query
  ([grouped readers](#aggregates-over-a-join-onto-a-query-that-reads-a-grouped-query));
  and project emission writes an INNER JOIN whose `on` null tests prove
  its fields non-null
  ([null tests](#an-inner-joins-on-null-tests-narrow-in-projects-as-in-a-single-file))
  and a `having` over a repeated GROUP BY key
  ([`having`](#a-having-over-a-repeated-group-by-key-emits-sql)), which
  `0.2.2` refused.
- **Editor.** `pietto lsp` continues after an internal error and reports
  the overlap of project roots nested through a symbolic link. See
  [internal errors](#editor-sessions-that-outlive-any-internal-error) and
  [linked roots](#editor-project-roots-nested-through-a-symbolic-link).
- **Faster `import pietto.execution`.** See
  [the import](#faster-import-piettoexecution).

### Upgrading from 0.2.2

- **Source.** `0.2.3` retires no spelling, and the retired header words
  `pietto`, `mode`, `dialect`, `encoding`, `loose`, `checked` and `strict`
  are now ordinary names. A program that a breaking change above refuses
  must change as its subsection says, and where `pietto fmt --check` runs,
  run `pietto fmt --write` once.
- **Nesting bounds.** Three bounds now hold on every interpreter, where
  the interpreter decided the depth before: an emission contract nested
  deeper than 128 levels is refused with the nesting reason, also when it
  is not valid JSON; a saved-job row nested deeper than 32 levels, which
  only a damaged or edited `store.sqlite` holds, is refused as a row that
  is not JSON is; and `pietto lsp` answers a message body nested deeper
  than 1000 levels with `-32700`. See
  [contracts and saved-job rows](#emission-contracts-and-saved-job-rows-nested-too-deeply),
  [other saved-job rows](#other-saved-job-rows-nested-too-deeply) and
  [editor messages](#editor-messages-nested-more-than-1000-deep).
- **SQL text changes.** The MySQL changes above are the changes of SQL
  that `0.2.2` emitted that these notes list; elsewhere a subsection adds
  SQL only for statements that `0.2.2` refused. None of the golden files
  changes. In project JSON v2 the MySQL `count`s above gain the `syntax`
  roles `aggregate_evaluate_open` and `aggregate_evaluate_close`
  ([project JSON v2](spec/project-cli-json-v2.md)).
- **Programs refused before.** The subsections list the forms that now
  check or emit: aggregates over JOINs whose keys the JOIN facts prove,
  `let` names in aggregate arguments, `min` and `max` of a `let` name and
  grouped `let` selections, SQLite JOINs, arithmetic and windows, MySQL
  `count`s of E4B's operations, an INNER JOIN's `on` null tests in
  projects and a `having` over a repeated GROUP BY key.
- **Execution.** The `execute-postgres` extra installs
  `psycopg[binary]==3.3.9`, and `postgres_rows` refuses an environment
  that keeps `3.3.8` with PIE-R2002 before connecting; `interop-numpy`
  installs `numpy==2.5.5`, and `to_numpy` with `2.5.4` is expected to run
  but is no longer qualified; `execute-duckdb` installs `duckdb==2.0.1`,
  as above. Upgrading `pietto` alone leaves an extra's packages in place,
  so reinstall with each extra, for example
  `pip install -U "pietto[execute-postgres]"`. The `sqlite_file` route
  runs SQLite JOINs and windows, and a statement that joins sources and
  aggregates first checks each declared `unique(...)` key of each source
  (PIE-R2007 `SQLITE_SOURCE_UNIQUE`). The DuckDB session reads back the
  setting `logging_sink`, which DuckDB `2.0.0` named `logging_storage`.
  See [Psycopg and NumPy](#dependency-maintenance-psycopg-339-and-numpy-255).
- **Dependencies.** The package's classifiers add CPython 3.14 and name
  `Operating System :: POSIX :: Linux` and
  `Operating System :: Microsoft :: Windows` in place of
  `Operating System :: OS Independent`; `requires-python` stays `>=3.12`,
  and the core install's requirements are unchanged. The development lock
  updates `packaging` from 26.3 to 26.4 and `ruff` from 0.17.5 to 0.17.6.
- **Compiled bundles and saved jobs.** See the breaking changes above:
  recompile from source, and restart each process that imported Pietto
  once `0.2.3` is installed. Reading saved results follows their own
  format, code-identity and trust contract, and running again is a new
  database execution; recompiling does neither.
- Tools that compare exact diagnostics or JSON should update their
  expected diagnostics of the refused programs above, the SQLite details
  and suggestions, the MySQL SQL above and its new `syntax` roles. From
  `0.2.3`, diagnostic codes, severities, locations and the locked orders
  stay within `0.2.x`, while the texts of diagnostics may change.
- From `0.2.3`, a later `0.2.x` release changes only what the
  [compatibility policy](spec/compatibility-policy-v1.md) allows; the
  surfaces it names [alpha](spec/compatibility-policy-v1.md#alpha-surfaces)
  change under the clauses of their pages.

### MySQL source refusals of Pietto's reader are `PIE-R2007` or `PIE-R3004`

On the `mysql_rows` route, when Pietto's own MySQL source reader refuses
a source as the attempt opens, entering the handle that `execute()` returns
now raises `AttemptFailed` with the refusal's word as the detail:
`PIE-R3004` (`RESOURCE_LIMIT`) with one of the six words of the reader's
fixed bounds below, as PostgreSQL's and SQLite's source limits are, and
`PIE-R2007` (`SOURCE_QUALIFICATION`) for every other refusal with the
cause `ViewSourceError`. Among the latter are:

- a source view, or a view that such a view reads, that MySQL records under
  another `character_set_client` or `collation_connection` than `utf8mb4`
  and `utf8mb4_0900_bin` (`MYSQL_VIEW_LEXICAL_CONTEXT`), or whose text lies
  outside the profile the reader admits (another `MYSQL_VIEW_` word, such as
  `MYSQL_VIEW_UNQUALIFIED_CALL` for a call of a function other than
  `current_user()`);
- a base table among the sources, or read by such a view, with a `VIRTUAL`
  generated column (`MYSQL_SOURCE_READ_TIME_GENERATED`);
- parentheses or expressions in a view's text nested deeper than the reader
  parses, such as more than 48 nested parentheses
  (`MYSQL_VIEW_NESTING`, which also names an unbalanced parenthesis).

The fixed bounds are more than 128 tables and views among the sources and
the objects that their views read (`MYSQL_VIEW_OBJECT_LIMIT`), more than
262,144 bytes of their `SHOW CREATE` text (`MYSQL_VIEW_DEFINITION_SIZE`), a
view text of more than 32,768 tokens (`MYSQL_VIEW_TOKEN_LIMIT`), more than
1,024 relation references in one view or in all of them
(`MYSQL_VIEW_EDGE_LIMIT`), a view's syntax tree beyond the reader's depth or
size bound (`MYSQL_VIEW_RESOURCE_LIMIT`), and invocation paths through the
views beyond its depth or count bound (`MYSQL_VIEW_SECURITY_LIMIT`). Two
other bounds of depth take the code of another refusal that their word also
names: nesting deeper than the reader parses is `PIE-R2007` with
`MYSQL_VIEW_NESTING`, as above, and a table or view that the reader
reaches more than 48 levels below a source is `PIE-R3999` with
`MYSQL_VIEW_DEPENDENCY_CYCLE`, the word of a cycle among views. The reader
reads each view once, on the first path that reaches it, so a table or view
that only a later path puts that deep, under a view already read on a
shorter path, is bounded only by `MYSQL_VIEW_SECURITY_LIMIT`, `PIE-R3004`.

- Breaking: `0.2.2` reported each refusal with the cause `ViewSourceError`
  as `PIE-R3003` (`SERVER_ERROR`, the server or the open connection
  reported an error) with no detail, although the server reported none; it
  is now `PIE-R2007` with its word, or `PIE-R3004` with one of the six
  words of a fixed bound.
- Breaking: `0.2.2` reported the bounds on the number of tables and views
  and on the size of their `SHOW CREATE` text, which the attempt checks as
  it reads the definitions, with the cause `ExecutionError`, as `PIE-R3999`
  (`ATTEMPT_UNCLASSIFIED`) with the words `MYSQL_VIEW_OBJECT_LIMIT` and
  `MYSQL_VIEW_DEFINITION_SIZE`; they are now `PIE-R3004` with the same
  words.
- Unchanged: the attempt fails at the same point, with the phase
  `admission` and the same cause; only the code, its category and the
  detail change. When the attempt's deadline has passed, `PIE-R3001` still
  wins, now with the reader's word as its detail. A source refused with
  another cause or word keeps its code, such as a MyISAM table, `PIE-R3999`
  with the detail `MYSQL_SOURCE_ENGINE`, or a table or view that the
  reader reaches more than 48 levels below a source, `PIE-R3999` with
  `MYSQL_VIEW_DEPENDENCY_CYCLE`. `save` and `save_recoverable` still end
  such an attempt with `terminal` `FAILED` and no public code.

Compatibility: these outputs of `execute()` on `mysql_rows` change:

| Code or output | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R2007 `SOURCE_QUALIFICATION` | a refusal of the reader with the cause `ViewSourceError` and a word other than the six of the fixed bounds, such as `MYSQL_VIEW_LEXICAL_CONTEXT`, `MYSQL_VIEW_UNQUALIFIED_CALL`, `MYSQL_SOURCE_READ_TIME_GENERATED` or `MYSQL_VIEW_NESTING` for nesting deeper than the reader parses | `PIE-R3003`, no detail | `PIE-R2007` with the word |
| PIE-R3004 `RESOURCE_LIMIT` | a view beyond a fixed bound of the reader, with the cause `ViewSourceError` (`MYSQL_VIEW_TOKEN_LIMIT`, `MYSQL_VIEW_EDGE_LIMIT`, `MYSQL_VIEW_RESOURCE_LIMIT`, `MYSQL_VIEW_SECURITY_LIMIT`) | `PIE-R3003`, no detail | `PIE-R3004` with the word |
| PIE-R3004 `RESOURCE_LIMIT` | more than 128 tables and views, or more than 262,144 bytes of their `SHOW CREATE` text, with the cause `ExecutionError` (`MYSQL_VIEW_OBJECT_LIMIT`, `MYSQL_VIEW_DEFINITION_SIZE`) | `PIE-R3999` with the word | `PIE-R3004` with the word |
| PIE-R3001 `DEADLINE` | such a refusal with the cause `ViewSourceError` after the attempt's deadline has passed | no detail | the word as the detail |

No diagnostic code is added and no JSON shape changes.

[MySQL rows](execution.md#mysql-rows) now states the requirements that
the reader checks and its fixed bounds. A view among a query's sources, or
read by one, must be created or replaced after
`SET NAMES utf8mb4 COLLATE utf8mb4_0900_bin`, since MySQL keeps the
creating session's values with the view; the `mysql` client started with
`--default-character-set=utf8mb4` creates views under
`utf8mb4_0900_ai_ci`, also on a server started with
`--collation-server=utf8mb4_0900_bin`. A table among a query's sources, or
read by such a view, must not have a `VIRTUAL` generated column; a `STORED`
one is admitted.

### Native SQLite, storage and R2 cells in natural CI

Natural CI gains one Linux job, `Qualified 3.13`, which needs no other job
and which no job needs. It runs on the CPython 3.13.13 that uv installs,
which links the measured SQLite `3.53.1` build, in one locked environment
with the `arrow` extra. There it runs every test file that applies the
storage class or the SQLite class with both classes declared `qualified`,
so a drifted interpreter, SQLite build or filesystem fails the job instead
of taking the refusal, and it admits only the skips it lists. Its temporary
roots are on an ext4 filesystem of its own, a sparse image loop-mounted
read-write, because the hosted runner mounts its root filesystem
`nobarrier`, which the job store's storage profile refuses. It then runs
the `param_r2` shape of the joint acceptance on `postgres_rows` and
`postgres_adbc` against the pinned PostgreSQL 18.6 image. This is CI
evidence only: no capability, platform or support claim changes
([CI workload governance](architecture/ci-workload-governance-v1.md)).

### JOINs on the `sqlite_file` route (alpha)

The `sqlite_file` route now runs a SQLite project statement that joins
`sqlite.table` sources, over one caller's file. See
[SQLite project mode](spec/sqlite-project-v1.md#attempt).

- Each source table that the statement reads passes every check that one
  source passes, in the attempt's one read transaction: its object,
  columns, indexes and integrity, its row limit and the domain of each
  value. The authorizer allows the reads of each source's contract
  columns.
- A statement that joins sources and aggregates first checks each
  declared `unique(...)` key of each source, as the verified plan keeps it,
  with one bounded scan that compares as Pietto's `==` does: `Text` by its
  bytes, also on a `COLLATE NOCASE` column, and `-0.0` equal to `0.0`. A
  duplicate key fails the attempt with PIE-R2007 `SQLITE_SOURCE_UNIQUE`
  before the statement runs, since it would make the JOIN repeat rows that
  the aggregate then counts again. A JOIN that does not aggregate is not
  scanned.
- Such a statement reads its result only up to the first batch that crosses
  `max_rows`, `max_bytes` or `batch_bytes`, which delivery then refuses
  with PIE-R3004, so a JOIN's fan-out cannot fill memory beyond the limits
  and one batch. An error that only a later row would raise may then not be
  seen. Each row read passes the result check as it is read, so a
  PIE-R3005 `SQLITE_RESULT_CHECK` of such a statement has the phase
  `query`, not `result`. A statement over one source runs as before.

Compatibility: the route runs a statement over one source as before, and
`0.2.2` refused every statement that joins sources.

Known limitations:

- The route over a JOIN is qualified by native cells on the measured
  SQLite library, under CPython 3.13.13 and 3.12.13 on Linux x86-64; it
  writes no SQL of its own, so no PostgreSQL replay reaches it.
- A statement that joins sources and aggregates checks every declared
  `unique(...)` key of each source, so a file that breaks a key the
  statement does not use is refused too.

### JOINs in SQLite projects (alpha)

`pietto emit-sql --project ... --dialect sqlite`, `compile_sql`,
`compile_all_sql` and `compile_query(dialect="sqlite")` now write INNER and
LEFT JOINs of `sqlite.table` sources. See
[SQLite project mode](spec/sqlite-project-v1.md#admission).

- `inner join x on ...` and `left join x on ...` of a source bound by
  `let x = source`, a self-join included, one after another. An `on` is
  one or more equalities joined with `and`, each of a field of the joined
  source and a field of an earlier input, the two of one type, `Int`,
  `Text` or `Bool`.
- After the JOINs, `where`, `select`, `group by`, `having`, `order by` and
  `limit` read the fields of every input as they read one source's; an
  aggregate over rows that a JOIN may repeat stays refused by `check`
  (PIE-S2333), as on every target.
- Each input has its own alias, `s0`, `s1`, ... in input order, and each
  `Text` equality writes `COLLATE BINARY`, so a `COLLATE NOCASE` key column
  still matches by its bytes. A LEFT JOIN's right fields are nullable in
  the result, and each column that reads a field names the `join_port` of
  its input.

New refusal: `sqlite_join_not_admitted` (PIE-B1003) for a RIGHT, FULL,
CROSS or asof JOIN, a JOIN to a table, query or relation `let`, a
relationship match, or any other `on`.

Compatibility: PostgreSQL, MySQL and DuckDB SQL bytes, contracts and
diagnostics are unchanged, and so are a statement's bytes over one source.
Against `0.2.2`, which refused every JOIN of `sqlite.table` sources, these
outputs change:

- A statement with an INNER or LEFT JOIN of sources, which `0.2.2` refused
  with `sqlite_relation_shape_not_admitted` and with the other rules that
  its clauses broke, such as `sqlite_source_count_not_admitted`, is now
  emitted, or reports only the rules it breaks, such as
  `sqlite_join_not_admitted` at the JOIN.
- A RIGHT, FULL or CROSS JOIN of two sources, which `0.2.2` refused with
  `sqlite_relation_shape_not_admitted` and `sqlite_source_count_not_admitted`,
  now reports `sqlite_join_not_admitted` alone, at the JOIN.
- A JOIN to a table or query still reports
  `sqlite_relation_shape_not_admitted`, now at that JOIN rather than at an
  earlier JOIN of sources, and also `sqlite_join_not_admitted` there. Such
  a statement no longer reports `sqlite_source_count_not_admitted` or the
  rules 9, 9b and 10 to 13 that read fields, such as
  `sqlite_expression_not_admitted` and `sqlite_order_not_admitted`.
- The suggestions of `sqlite_relation_shape_not_admitted` and
  `sqlite_source_count_not_admitted` change for every statement they refuse,
  and scripts that match their text must follow. They now read `SQLite
  emission admits one source read, or INNER and LEFT JOINs of sources, with
  where, group by, having, order by, limit and select, and windows over one
  source read without group by; qualify, distinct, set operations, relation
  lets and reads of another table or query are not available on SQLite` and
  `read one sqlite.table source, or join sqlite.table sources`.

Known limitations:

- These forms are qualified on the measured SQLite library of the first
  tier, release `3.53.1` with its source id and compile options, under
  CPython 3.13.13 and 3.12.13 on Linux x86-64, by native cells and a
  PostgreSQL replay of their bytes; no other build or platform is
  qualified.
- An INNER or LEFT JOIN on a `Bool` key has native cells only, since
  PostgreSQL project emission refuses every `Bool` comparison.
- A `Float` key and a window over joined rows are not available on SQLite.

### SQLite project mode — range-proved `Int` arithmetic (alpha)

SQLite project mode now admits `Int` arithmetic whose range the contract
proves. `+`, `-`, `*`, unary `-` and `abs(x)` over `Int` fields and literals
may appear in `select` and `where`, and all but `abs` also as the argument
of `avg` and `sum` (`check` refuses `abs` there with PIE-S2315), when the
contract's `int_range` bounds keep every result inside signed 64 bits.
SQLite turns an `Int` result outside them into a `REAL` without an error,
so the proof covers every intermediate result and an aggregate's argument
row by row. The bounds are computed operation by operation, each field read
on its own, so `x - x` over the full range is refused although it is 0. See
[SQLite project mode](spec/sqlite-project-v1.md#compile-refusals).

- A unary `-` before an `Int` literal is written as one signed literal, so
  `-9223372036854775808` is SQLite's `INTEGER` minimum; `abs` is `ABS(x)`,
  and `avg` and `sum` of arithmetic are `AVG(CAST(... AS REAL))` and
  `SUM(...)`.
- A `sum` of arithmetic needs bounds on one side of zero, as a `sum` of a
  field does (PIE-B1004 `sum_int_aggregate_range_proof_missing`).
- New refusal: arithmetic whose bounds leave signed 64 bits, such as `x + 1`
  over the full `int_range` or `abs(x)` over one that holds the minimum, is
  BLOCKED with PIE-B1004 `int_arithmetic_range_proof_missing`. Arithmetic on
  parameters or aggregates, `Float` arithmetic, `/`, `%`, unary `+` and an
  `Int` literal outside signed 64 bits stay PIE-B1003
  `sqlite_expression_not_admitted`, and `count` of arithmetic stays
  `sqlite_aggregate_not_admitted`.

Compatibility: PostgreSQL, MySQL and DuckDB SQL bytes, contracts and
diagnostics are unchanged, and so is the SQL of every SQLite statement that
emitted before. Only SQLite programs that were refused change:

| Code or output | Case | Before | After |
| --- | --- | --- | --- |
| PIE-B1003 | `Int` `+`, `-`, `*`, unary `-` or `abs` over `Int` fields and literals in `select` or `where`, or all but `abs` as the argument of `avg` or `sum` | `sqlite_expression_not_admitted`, and `sqlite_aggregate_not_admitted` for the `avg` or `sum` | neither: the statement emits unless a row below or another rule refuses it |
| PIE-B1004 | such arithmetic whose bounds leave signed 64 bits at some result | the PIE-B1003 details above | `int_arithmetic_range_proof_missing` at the first such operation |
| PIE-B1004 | a `sum` of such arithmetic whose bounds, every result inside signed 64 bits, hold values of both signs | the PIE-B1003 details above | `sum_int_aggregate_range_proof_missing` |
| PIE-B1003 | `count` of such arithmetic | `sqlite_expression_not_admitted` and `sqlite_aggregate_not_admitted` | `sqlite_aggregate_not_admitted`, after `int_arithmetic_range_proof_missing` where the bounds leave signed 64 bits |
| suggestion (JSON) and `hint:` (text) | `sqlite_expression_not_admitted` | `use fields, literals, parameters, comparisons of two values of one type, and, or, not and is None; arithmetic, signs, in, ranges, conditionals, casts and function calls are not available on SQLite` | `use fields, literals, parameters, comparisons of two values of one type, and, or, not, is None, and Int +, -, *, unary - and abs of fields and Int literals; Float arithmetic, /, %, arithmetic on parameters or aggregates, in, ranges, conditionals, casts and other function calls are not available on SQLite` |
| suggestion (JSON) and `hint:` (text) | `sqlite_aggregate_not_admitted` | `use count, count_distinct of an Int, Text or Bool field, min or max of an Int or Float field, or avg or sum of an Int field, each over one field of the source` | `use count, count_distinct of an Int, Text or Bool field, min or max of an Int or Float field, or avg or sum of an Int field or of Int arithmetic, each over the fields of the source` |

Known limitations:

- These forms are qualified on the measured SQLite library of the first
  tier, release `3.53.1` with its source id and compile options, under
  CPython 3.13.13 and 3.12.13 on Linux x86-64, by native cells and a
  PostgreSQL replay of their bytes; no other build or platform is
  qualified.
- The `Int` minimum written as one signed literal has native cells only,
  since PostgreSQL project emission does not write it.
- `check` refuses arithmetic in `having` (PIE-S2327) and as the argument of
  `min` or `max` (PIE-S2315) on every target.

### Windows in SQLite projects (alpha)

`pietto emit-sql --project ... --dialect sqlite`, `compile_sql`,
`compile_all_sql` and `compile_query(dialect="sqlite")` now write windows
over one `sqlite.table` source read without `group by` or an aggregate,
and the `sqlite_file` route runs them. See
[SQLite project mode](spec/sqlite-project-v1.md#admission).

- `row_number`, `rank` and `dense_rank`; `count()`; and `count`, `min` and
  `max` of an `Int` or `Float` field, keyed by fields of the source, in a
  `rows`, `range` or `groups` frame. `count()` with no partition or order
  key takes only the default frame, where it counts every row, since
  another frame counts rows in the order SQLite scans them.
- `sum` of an `Int` field whose contract `int_range` lies on one side of
  zero, in a frame from `unbounded preceding` to `current row` or
  `unbounded following`, the omitted frame included. It fails with
  SQLite's `integer overflow` exactly where PostgreSQL's exact sum raises
  SQLSTATE 22003, except that under a `limit` without an `order by` a
  partial sum that no delivered row needs may overflow with no error.
- Each window is written inline as `OVER (...)`, with `COLLATE BINARY` at
  each `Text` key, a NULLS clause at each order key and the frame the plan
  resolves written out; `exclude no others`, which excludes nothing, is
  left out.

New refusals, each BLOCKED with PIE-B1003: `sqlite_window_not_admitted` for
any other window, a named window, a window over grouped rows, a `range`
offset, `count()` with no key in another frame, or an `exclude` other than
`exclude no others`, which SQLite computes again for every row; and
`sqlite_window_sum_frame_not_admitted` for a window `sum` in another frame,
which SQLite can fail where every frame's sum fits. A window `sum` over a
mixed-sign `int_range` is PIE-B1004 `sum_int_aggregate_range_proof_missing`.

Compatibility: PostgreSQL, MySQL and DuckDB SQL bytes, contracts and
diagnostics are unchanged. Against `0.2.2`, which refused every window over
a `sqlite.table` source, these outputs change:

- A statement with windows that `0.2.2` refused as a whole with
  `sqlite_relation_shape_not_admitted` is now emitted, or reports only the
  rules it breaks, such as `sqlite_window_not_admitted` or
  `sqlite_window_sum_frame_not_admitted` at the window, or
  `sum_int_aggregate_range_proof_missing` at a window `sum`. A window over
  grouped rows still reports `sqlite_relation_shape_not_admitted`, now
  beside `sqlite_window_not_admitted` at the window.
- The suggestion of `sqlite_relation_shape_not_admitted` changes for every
  statement it refuses, a JOIN or `distinct` included, and scripts that
  match its text must follow. It now reads `SQLite emission admits one
  source read, or INNER and LEFT JOINs of sources, with where, group by,
  having, order by, limit and select, and windows over one source read
  without group by; qualify, distinct, set operations, relation lets and
  reads of another table or query are not available on SQLite`.
- The `sqlite_file` route's authorizer also allows the functions
  `row_number`, `rank` and `dense_rank`.

Known limitations:

- These forms are qualified on the measured SQLite library of the first
  tier, release `3.53.1` with its source id and compile options, under
  CPython 3.13.13 and 3.12.13 on Linux x86-64, by native cells and a
  PostgreSQL replay of their bytes; no other build or platform is
  qualified.
- A window `count`, `min` or `max` of a `Float` and `count()` over a window
  with no partition or order key have native cells only, since PostgreSQL
  project emission does not write them.
- `qualify`, `lag`, `lead`, `ntile`, `first_value`, `last_value`,
  `nth_value`, `percent_rank`, `cume_dist`, a window `avg` and windows over
  joined rows are not available on SQLite.

### DuckDB Arrow route — DuckDB 2.0.1

- The `execute-duckdb` extra now installs `duckdb==2.0.1` instead of
  `2.0.0`, with `pyarrow==26.0.1` as before. The core install is unchanged
  and still needs no Arrow.
- `execute(route="duckdb_arrow")` accepts only `duckdb` `2.0.1`. An
  environment that keeps `duckdb` `2.0.0` is refused when the attempt opens,
  before any statement: with `PIE-R2002` (`EXECUTION_DRIVER_VERSION`) for the
  installed distribution, or with `PIE-R2002` (`DUCKDB_DRIVER_PROFILE`) for
  an engine that does not report `v2.0.1` with source id `8d78114e90`.
  Upgrading `pietto` alone leaves the extra's packages in place, so
  reinstall with the extra, for example
  `pip install -U "pietto[execute-duckdb]"`.
- The DuckDB emission contract's target becomes
  `{"family": "duckdb", "release": "2.0.1"}`. A contract that still names
  `2.0.0` is BLOCKED with `PIE-B1003` (`target_release_not_reviewed`) by
  `emit-sql --project --dialect duckdb`, `compile_sql` and `compile_query`,
  and the suggestion now reads `the reviewed duckdb release is "2.0.1"`;
  write `2.0.1` in the contract. This is a compatibility change of the
  emission contract, as D79.05 states for a pin upgrade. PostgreSQL, MySQL
  and SQLite contracts are unchanged.
- DuckDB `2.0.1` names the logging setting `logging_sink` where `2.0.0`
  named it `logging_storage`, with the same value `memory`, so the session
  reads back `logging_sink`; every other setting that the route sets and
  reads back has the value it had. SQL output, result values and limits are
  unchanged. See
  [Session and attempt](spec/duckdb-arrow-route-v1.md#session-and-attempt).
- The route is qualified with `duckdb` `2.0.1` and `pyarrow` `26.0.1` on
  CPython 3.12 and 3.13, Linux x86-64 with glibc 2.28 or later
  (every unit accepted on its first attempt on 2026-11-27).

### `string_agg` over JOIN rows of a value that reads no field

In an EXPLICIT_MODULES project, `check --project` no longer ends with a
traceback (`ValueError: Aggregate argument requires exact namespace
typing.`, exit code 1) when the value of a `string_agg` over JOIN rows reads
no field of the JOIN's inputs, such as `string_agg(lower(None), ",", order by
orders.id)`, `string_agg("x", ",", order by orders.id)` or `string_agg(v,
",", order by orders.id)` after `let v = upper("x")`. It reports PIE-S2315
(`Aggregate function string_agg requires a direct field argument; expression
arguments are not supported yet`) at the call, as it reports
`count(lower(None))` and `sum(1)` over JOIN rows, and `emit-sql --project`
reports that diagnostic (`BLOCKED`) where it was `INPUT_REJECTED` with
`Project planning roots are unavailable.`

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2315 | a project's `string_agg` over JOIN rows whose value reads no field | `ValueError` from `check --project` | PIE-S2315 at the call |

A `string_agg` value that reads a field, such as `lower(c.name)`, a value
that reads no field without a JOIN, a single file and `min` or `max` of a
`let` name that reads no field are unchanged. No PIE code or detail is
added.

### Aggregates over a JOIN onto a query that reads a grouped query

In an EXPLICIT_MODULES project, `check --project` no longer ends with a
traceback (`ValueError: Contextual factors require the exact active
universe.`, exit code 1) for an aggregate over a JOIN of any kind onto a
query that reads a query grouped by a `unique(...)` key, such as
`count(r.n)` in `result` below. It accepts `count(r.n)`, `count()` and
`max(r.n)` there, as over the same JOIN onto `per_id` itself, and
`count(lhs.id)` stays PIE-S2333: only a JOIN onto a grouped query itself
matches its GROUP BY keys for an aggregate's fan-out. `emit-sql --project`
writes the accepted ones, and `compile_query` compiles them, on PostgreSQL
and on MySQL, except a FULL JOIN on MySQL, which stays PIE-B1003
`mysql_full_join_approved_non_support`.

```pietto
shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query per_id:
    from rhs
    group by:
        id
    select:
        id
        n = count()

query over_id:
    from per_id
    select:
        id
        n

query result:
    from lhs
    let r = over_id
    inner join r on r.id == lhs.key
    group by lhs.id
    select:
        k = lhs.id
        m = count(r.n)
```

`check` already accepted such a query in a project where another query joins
`per_id` itself, but `compile_query` refused it there.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R1999 | `compile_query` of such a query beside a JOIN onto `per_id` | `REQUEST_UNCLASSIFIED` (cause `ValueError`) | compiled |

No PIE code or detail is added, and every other query checks, emits and
compiles as before.

### A grouped query is keyed by its GROUP BY items

In an EXPLICIT_MODULES project, the rows of a grouped query are now keyed
by its GROUP BY items. `0.2.2` keyed them by the first outputs of the
select list, as many as there are GROUP BY items, whatever those outputs
select. Where a query selects one GROUP BY key under two names before, or
without, another GROUP BY key, such as `k` and `j` in `p` below, those two
names were its key though `p` has a row per `key` and `grp`. So an
aggregate over a JOIN whose `on` matches both names, such as
`count(l.id)` in `result`, checked, and `emit-sql --project` wrote VERIFIED
SQL that counts each `lhs` row once for each `grp` of its key. It is now
refused, as a single file refuses it (PIE-S2381), whether or not another
query of the project joins `p`:

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    group by:
        key
        grp
    select:
        k = key
        j = key
        grp
        v = count()

query m:
    from p
    select:
        k
        j
        grp
        v

query result:
    from m
    let l = lhs
    inner join l on l.key == m.k and l.key == m.j
    group by m.k
    select:
        k = m.k
        c = count(l.id)
```

The same holds for a computed or constant key selected twice
(`let k = 1`, `group by k, grp`, `select k, j = k, grp`), for P11's `let`
spelling (`let k = key`, new in this release), and for every reader of `p`
that keeps its rows: a `where`, a `def` call, a window, QUALIFY, `order by`
and `limit`, `select distinct` of every output, INTERSECT, EXCEPT, a
`where any(...)`, a `let` and two such readers in a row. `count_distinct`,
`min` and `max`, which repeated rows cannot change, stay accepted.

A query keeps the keys its rows do have:

- Every output that selects one GROUP BY key is one value of the key,
  however it is spelled: the field, `x = id`, a `let` that renames the
  field, or the `let` of a computed key. An `on` that matches either of two
  outputs that select one key matches it, so `on g.x == lhs.key` over
  `select id, x = id` and `on g.k == lhs.key` over `let k = id`,
  `group by k`, `select k` let an aggregate after the JOIN check, where
  `check --project` and `0.2.2` refused it (P11's `let` key is new). A
  single file still asks for every name (PIE-S2381).
- GROUP BY items that hold a key of the grouped query's own input, such as
  `id` of `group by id, grp` over a source keyed by `id`, key the groups
  too, so `select k = id, j = id, grp` read through a query and matched on
  `k` and `j` checks. A nullable unique key, such as `unique(key)` of a
  `key: Int | None`, keys the groups whose key is not NULL, which alone
  `==` matches, so `p` above over such a source still checks, and so does
  `result` reading `p` directly, which was refused.
- A `select distinct` query's whole row is a key of its rows, so a reader
  `select distinct: k, j` of `p` above, matched on `k` and `j` with FROM,
  checks, and so does an aggregate over a JOIN onto such a reader grouped
  by its whole row, such as `group by r.k` (`k` and `j` select one key) or
  `group by r.k, r.grp` over `select distinct: k, grp`.
- An INTERSECT or EXCEPT ALL whose left input has no strict key is its own
  row domain, as a source's rows are, where its rows had no grain at all.
  An aggregate over a JOIN onto it, or one that reads it with FROM, gets
  the ordinary fan-out proof: `count_distinct`, `min` and `max` check, and
  so does any aggregate of its rows that the JOIN cannot repeat, such as
  `count(r.id)` or `count()` after `inner join r on r.key == lhs.id`, or
  `sum(x.amt)` over `from x` after `inner join l on l.id == x.key`, where
  `lhs` is keyed by `id`; another aggregate's refusal now names the JOIN
  that repeats its rows.
- A key's outputs are a set, in any order. A query that lists the outputs
  of the key of the query it reads in another order, such as
  `select g, k` over `group by key, grp`, `select k = key, g = grp`, keeps
  that key, so an aggregate over a JOIN grouped by one of its outputs
  checks, or reports PIE-S2333, as the same program with the outputs in
  the key's order does. `check --project` and `emit-sql --project` ended
  such a program with a traceback, from `0.2.2` on, and a
  `select distinct` reader so ordered lost its key.

These keys and row domains enter every fan-out proof that reads an input's
keys, and an `on` matches them wherever a JOIN reads the query (see "An
`on` matches the keys of every query a JOIN reads").

`emit-sql --project` writes each such query as the same JOIN without the
aggregate emits, and keeps that JOIN's blocker where it has one: on MySQL a
`sum` of an `Int` field keeps PIE-B1004
`sum_int_aggregate_range_proof_missing`, and a computed key keeps PIE-B1002
after an INNER JOIN and on MySQL. The SQL of every query that emitted
before and still checks is unchanged.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate that repeated rows change, over a JOIN whose `on` matches the two names of one GROUP BY key of a query read as above, its other GROUP BY key selected | none: the query checked, and `emit-sql --project` was VERIFIED | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l; match a unique key of m in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)`` |
| PIE-S2333 | the same, the other GROUP BY key not selected | none, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l)`` |
| PIE-S2333 | P11's `let k = key`, `group by k, grp`, `select k, j = k, grp`, read and joined as above | ``Project relation semantic completion is unavailable: p`` in `0.2.2` | the first row's PIE-S2333 at `result` |
| PIE-S2333 | an aggregate over a JOIN whose `on` matches one output of a GROUP BY key selected twice, a `let` that renames the field or a computed key, as in the first item above | ``Project relation semantic completion is unavailable: q (an aggregate may read rows repeated by JOIN g; ...)`` | none: the query checks |
| PIE-S2333, traceback | a query over `group by id, grp` that selects `id` and is matched on it, and a direct JOIN onto a grouped query matched on a nullable unique key of its input, as in the second item | PIE-S2333, or for a plain reader `ValueError: Contextual factors require the exact active universe.` and exit code 1 | none |
| PIE-S2333 | a `select distinct` reader matched on its whole row with FROM, or grouped by its whole row after a JOIN onto it, as in the third item | PIE-S2333 | none |
| PIE-S2333 | an aggregate over a JOIN onto a keyless INTERSECT or EXCEPT ALL, or one that reads it with FROM | ``Project relation semantic completion is unavailable: result``, no reason | none for `count_distinct`, `min`, `max` and an aggregate of rows the JOIN cannot repeat; for another, PIE-S2333 that names the repeating JOIN, as ``... (an aggregate may read rows repeated by JOIN r)``, with the remedy clause where one applies |
| traceback | an aggregate over a JOIN grouped by an output of a query that lists a key's outputs in another order, as in the last item | `ValueError: Group protection requires complete exact key evidence.` and exit code 1, or PIE-S2333 for a `select distinct` reader | as with the outputs in the key's order: none, or PIE-S2333 |
| PIE-S2102 | a query whose aggregate these keys now prove and that has another error, such as `row_number() window(order by lhs.id)` after `group by lhs.id` | PIE-S2333 at the relation | that error, as ``Unknown field: lhs.id``, at its field |
| PIE-S2333 | other refused aggregates over a JOIN onto a grouped query or a query that reads one | the clause with or without ``; use `any(...)` for an input that only filters rows, or aggregate in a separate query first`` | that clause added or dropped where the input's key changed |

No PIE code or detail is added.

### A query's `let` that renames a field keeps the field's key

In an EXPLICIT_MODULES project, a query that selects a `let` that renames
a field of its FROM input, such as `id = z` after `let z = id` in `m`
below, now keeps the key and the value of that field for every fan-out
proof that reads the query's keys. So an aggregate over a JOIN onto `m`
grouped by `m`'s key, such as `count(lhs.id)` in `result` grouped by
`r.id`, checks, and so does one over a JOIN that reads `m` with FROM and
whose `on` matches its key; `emit-sql --project` writes them on PostgreSQL
and MySQL, where `check --project` and `0.2.2` refused them:

```pietto
shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    group by:
        id
    select:
        id
        n = count()

query m:
    from p
    let z = id
    select:
        id = z
        n

query result:
    from lhs
    let r = m
    inner join r on r.id == lhs.key
    group by r.id
    select:
        k = r.id
        c = count(lhs.id)
```

The compiled replay already rebuilt that key, so it now matches the facts
`check` derives.

An `on` matches that key where a JOIN reads `m` too (see "An `on` matches
the keys of every query a JOIN reads"), so `result` grouped by `lhs.grp`
instead of `r.id` checks, as over `select id`.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN onto such a query grouped by its key, or over a JOIN that reads it with FROM and whose `on` matches its key, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN r)`` | none: the query checks |
| PIE-S2333 | an aggregate over a JOIN onto such a query whose `on` matches its key, such as `result` grouped by `lhs.grp` | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN r)`` | none: the query checks |

No PIE code or detail is added, and no SQL changes.

### A relation of at most one row is keyed by no column

In an EXPLICIT_MODULES project, a relation whose `limit` is 0 or 1 keeps at
most one row, and an EXCEPT of a query by itself, such as
`except all p, p`, keeps none. Such a relation now has the key of at most
one row, which holds no column, beside the keys it keeps, and an `on`
equality that reads the relation matches it: an INNER or LEFT JOIN that
reads such a relation, or that it reads with FROM, repeats no row of the
other input. So `result` below, an aggregate over a JOIN onto a
reader of `p` keyed by `k` and `j` alone, checks, as `0.2.2` accepted it
through the first two outputs of `p` and an earlier step of this release
refused it (see "A grouped query is keyed by its GROUP BY items"); its LEFT
JOIN form, which `0.2.2` refused, checks too:

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    group by:
        key
        grp
    select:
        k = key
        j = key
        grp
        v = count()
    order by:
        k
        grp
    limit 1

query m:
    from p
    select:
        k
        j
        grp
        v

query result:
    from m
    let l = lhs
    inner join l on l.key == m.k and l.key == m.j
    group by m.k
    select:
        k = m.k
        c = count(l.id)
```

`m` written as `except all p, p` over the same `p` without its `order by`
and `limit`, whose rows are none, checks as well. The two reads of `p` are
one CTE, which PostgreSQL computes once and MySQL computes once or merges
into each read; `p` reads no capturing let with a `limit`, which a merged
read runs again and which may pick other tied rows, so both reads give the
same rows. A `limit` of 2 or more keeps the keys of its input only.

The key holds no more than that. A JOIN that NULL-extends such a relation,
a LEFT JOIN onto it or a FULL JOIN of it, keeps its other keys only: the
rows it NULL-extends repeat, and a FULL JOIN of two such relations keeps two
rows where neither matches. An `on` that reads no field of the relation
matches the key of no input. A capturing let's `limit`, as in a LATERAL
let that ends in `limit 1`, keeps at most one row for each outer row only,
which is no key of the let's rows, and an EXCEPT of a query by itself that
reads such a let, itself or through the relations and blocks it reads,
keeps its other keys only. An INTERSECT ALL of a query by itself keeps its
rows. Aggregates that would count rows twice there stay PIE-S2333.

`emit-sql --project` writes such queries as the same JOIN without the
aggregate emits; the SQL of every query that emitted before is unchanged.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN whose `on` has an equality, onto or with FROM over a relation with a `limit` of 0 or 1, or an EXCEPT of a query by itself, as `result` above or `inner join r on r.key == lhs.key` onto `let r = p` with `p` a `limit 1` query | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l; use `any(...)` for an input that only filters rows, or aggregate in a separate query first)``, or with the JOIN's own name | none: the query checks |
| PIE-S2333 | an aggregate that stays refused over a JOIN onto or with FROM over such a relation, as `sum(r.grp)` beside `count(lhs.id)` over `inner join r on r.key == lhs.key`, or `count(lhs.id)` over `cross join r` | ``... (an aggregate may read rows repeated by JOIN r; match unique keys of lhs and r in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)``, or ``... (an aggregate may read rows repeated by JOIN r)`` | the remedy names only the inputs whose key the `on` leaves unmatched: ``... (an aggregate may read rows repeated by JOIN r; match a unique key of lhs in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)`` where an `on` equality with the other input reads the relation, and ``match a unique key of r`` or ``match unique keys of lhs and r`` where none does, as under `cross join r`, `on True` or `on r.grp == 1` |

No PIE code or detail is added.

### A GROUP BY key that WHERE or HAVING fixes leaves a grouped query's key

In an EXPLICIT_MODULES project, a grouped query without a JOIN now reads
three facts about its GROUP BY keys:

- A top-level `and` conjunct of its WHERE or HAVING that is `x == c` of an
  `Int` GROUP BY key `x` and an `Int` literal `c`, a negative one such as
  `-1` included, or `x is None`, fixes
  `x`: its groups hold one value of `x`, so `x` leaves the key. A conjunct
  `x == y` of two `Int` GROUP BY keys makes them one value: their outputs
  are one value class, as the outputs of one key are. A HAVING name reads
  the output it names, a WHERE name the key that it, or a `let` alias of
  it, names; nothing else of WHERE or HAVING is read, not `or`,
  `!=` or another comparison, nor `not` but of `!=` (see "A WHERE that
  fixes a key by a `Text` literal, a `Float` cast or `not (x != c)`, and a
  reader's own WHERE, leave a project's key"), and a key that `on` matches
  is still matched only by an `on` equality.
- A GROUP BY key that is a closed `Int` form of another GROUP BY key's
  field, `x + c`, `c + x`, `x - c`, `c - x`, `x * c` or `c * x` with `c` an
  `Int` literal, not 0 for `*`, or `-x`, nested and through `let` names, is
  determined by that key and determines it: the groups are keyed by
  either, by each choice of one key of every such set while the choices
  number at most 16, and with more only by the first GROUP BY key of each
  set; the same bound holds for the images of an input key below, which
  past it also key the groups by the GROUP BY keys that name the key's
  fields themselves. A grouping keeps these other choices only while those
  of its groups and of its input's keys number at most 64 in all, and a
  JOIN pairs them only while its pairs of keys number at most 64, so that
  they never multiply over nested groupings or a chain of JOINs.
- A computed GROUP BY key that no such conjunct makes equal to another,
  that is no closed `Int` form of a field, and whose value reads only
  literals and `Int` fields of the query's input that are GROUP BY keys
  themselves, such as `let g = key % 3`, `coalesce(key, 0)` or
  `key * key` with `group by key, g`, is fixed by those keys: it leaves
  the key, as a key that WHERE fixes does. One that reads a header
  parameter stays in the key.
- Such a form of a field that holds a key of the grouped query's input
  keys the groups as that field does, as `let k = id + 1` with `group by k`
  over a source keyed by `id`.

On `Int` each form is one to one, and gives NULL only for NULL: an overflow
fails the statement on PostgreSQL and MySQL, and SQLite writes no such
arithmetic without a range proof. So the forms below, which `0.2.2`
accepted through the first two outputs of `p` and an earlier step of this
release refused (see "A grouped query is keyed by its GROUP BY items"),
check again: `p` with `where grp == 1`, as below, or `where grp == 2 and key
is not None`, `where grp == key`, `having grp == 1`, `where amt is None`
with `group by key, amt`, `let g = key + 1`, `key % 3`, `coalesce(key, 0)`
or `key * key` with `group by key, g`, and `let k = id + 1`, `id + 0`,
`id * 2` or `id * -1` with `group by k, grp`,
`select k, j = k, grp`:

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    where grp == 1
    group by:
        key
        grp
    select:
        k = key
        j = key
        grp
        v = count()

query m:
    from p
    select:
        k
        j
        grp
        v

query result:
    from m
    let l = lhs
    inner join l on l.key == m.k and l.key == m.j
    group by m.k
    select:
        k = m.k
        c = count(l.id)
```

These facts also check programs that `0.2.2` refused: the same `result` as
a LEFT JOIN, `result` reading `p` itself with FROM, and an `on` that
matches one output alone, such as `g = grp` beside `k = key` under
`where grp == key`, or `g` under `let g = key * 3` with `group by key, g`.
A computed key keeps PIE-B1002 after an INNER JOIN and on MySQL, as
before; the SQL of every query that emitted before is unchanged.

Under the bind-safe literal policy the `c` of such an `x * c` or `c * x`
is a slot, and `execute(values=...)` derives the key's facts again from
the bound values: bound to 0, the key is no longer one to one. Where the
executed query checks only because that key proves that its aggregate
reads no row a JOIN repeats, as `result` does over `let k = id * 2` with
`group by k, grp`, the bound SQL would count rows twice, so binding 0 is
PIE-R1004 `BINDING_INVALID` before any connection, as the MySQL `/` cell
refuses a divisor below 2. Such a query did not check before. Every other
binding binds as before: 0 where no such proof reads the key, as in a
reader without an aggregate or the grouped query executed itself, and
every value other than 0. A key such
as `id % 3` of a field that is no GROUP BY key, a filter
`grp == 1 or grp == 2`, `grp != 1` or `grp is not None`, and an equality
with a field that is no GROUP BY key, such as `where grp == id`, fix
nothing: such a program that counts a row twice stays PIE-S2333.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN whose `on` matches a grouped query's key once a GROUP BY key fixed by WHERE or HAVING, equal to another, computed from one by a closed `Int` form or computed from `Int` keys alone leaves it, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l; use `any(...)` for an input that only filters rows, or aggregate in a separate query first)`` | none: the query checks |
| PIE-R1004 | `execute(values=...)` of a bind-safe query, accepted only through the key of a GROUP BY `x * c` or `c * x` of a field as above, that binds 0 to that `c` | none: the query did not check (PIE-S2333) | `BINDING_INVALID`, before any connection |

No PIE code or detail is added.

### An `on` matches the keys of every query a JOIN reads

In an EXPLICIT_MODULES project, an `on` equality now matches the keys of
every query a JOIN reads, as `check` derives them. Before, it matched only
the keys of a query that carries them from its FROM input through
`select`, `where`, `order by` and `limit`; the keys of a query with a `let`,
a window, QUALIFY, `select distinct`, an `any(...)` filter or relationship
call in WHERE, a JOIN, a set operation, a FROM over a query block, or of a
grouped query or a query that reads one, reached no `on`, and only an
aggregate's fan-out proof read a grouped query's GROUP BY keys. So an
aggregate over a JOIN whose `on` matches such a key now checks, such as
`result` below, where `m` renames its key with a `let`, and which checks
with `select id` in `m`:

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query m:
    from rhs
    let z = id
    select:
        id = z

query result:
    from lhs
    let r = m
    inner join r on r.id == lhs.key
    group by lhs.grp
    select:
        g = lhs.grp
        c = count(lhs.id)
```

So do `m` as `select distinct: id`, a window beside `id`, a JOIN of `rhs`
onto another source that keeps `rhs.id`, and a grouped query read through
a reader with such a `let`, each matched on its key, and the forms of "A
relation of at most one row is keyed by no column" and "A GROUP BY key that
WHERE or HAVING fixes leaves a grouped query's key" joined from the other
side. A computed `let`, such as `id = z` after `let z = id + 1`, and a
UNION keep no key, so such a JOIN stays refused, and a single file keeps its
rules (PIE-S2381).

Such a JOIN's own facts follow: each row of its left input matches at most
one row of such a query, as of a source keyed by the matched field. A
refused aggregate's PIE-S2333 now also asks to match the key of such a
query where matching it would prove the aggregate and the query keeps a
key among its outputs, as
``... (an aggregate may read rows repeated by JOIN orders; match a unique
key of paid_rows in `on`, use `any(...)` for an input that only filters
rows, or aggregate in a separate query first)``. A capturing let's keys
are read too: where an `on` matches them, a refusal no longer names that
JOIN among the JOINs that repeat rows, and its remedy may ask to match a
unique key of the let or of another input, as ``... (an aggregate may read
rows repeated by JOIN o; match a unique key of o in `on`, use `any(...)`
...)`` where it named `JOIN x and JOIN o` before. A query that keeps no
key among its outputs, as a window query that does not select its
source's key, is not named. The compiled replay derives the same facts
from a bundle's records by the same law. `emit-sql --project` writes each such query as the
same JOIN without the aggregate emits; the SQL of every query that emitted
before is unchanged.

The compiled replay now orders the keys and FDs of a JOIN's input as the
JOIN does. So `pietto.execution.compile_query` of a query whose JOIN reads
a query that lists its value classes out of the order of its input, or a
key's classes out of the order of its outputs, compiles to the SQL that
`emit-sql` writes: a projection such as
`select: i = id, y = grp, x = key` over a keyed source or
`select: a = lhs.id, b = x.id, k = lhs.key` after
`inner join x on x.id == lhs.id`, a grouped query that selects its GROUP
BY keys out of their order, as `select: amt, grp` after
`group by: grp, amt`, read by a JOIN whose `on` matches it to a key of
the other input, a grouped query with `where key is None`, and a LATERAL
let's reader among them. `0.2.2` and this release so far refused it with
PIE-R1004 QUERY_NOT_EXECUTABLE (detail
`COMPILED_PROPERTY_KEY_FD_DERIVATION`).

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN whose `on` matches a key of a query with a `let`, a window, QUALIFY, `select distinct`, an `any(...)` filter, a JOIN, a set operation or a FROM over a query block, or of a grouped query or a reader of one, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN r; use `any(...)` for an input that only filters rows, or aggregate in a separate query first)`` | none: the query checks |
| PIE-S2333 | a refused aggregate over a JOIN onto such a query, or with FROM over one, that keeps a key among its outputs whose match would prove it | the clause ``; use `any(...)` for an input that only filters rows, or aggregate in a separate query first``, or no clause, as ``... (an aggregate may read rows repeated by JOIN r)`` | ``; match a unique key of <query> in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first`` |
| PIE-S2333 | a refused aggregate over a JOIN onto such a query, now that its key is read, where matching a unique key of the other input, or keys of both inputs, would prove it, as `sum(r.n)` beside `count(lhs.id)` over `from lhs` with `let r` a reader of a grouped query | the clause ``; use `any(...)` for an input that only filters rows, or aggregate in a separate query first`` | ``; match a unique key of lhs in `on`, use `any(...)` ...``, or ``; match unique keys of lhs and r in `on`, use `any(...)` ...`` |
| PIE-S2333 | a refused aggregate over a JOIN onto a capturing let whose key the `on` matches, and a later JOIN that repeats rows | ``... repeated by JOIN x and JOIN o; use `any(...)` ...``, or ``... repeated by JOIN o; use `any(...)` ...`` | ``... repeated by JOIN o; match a unique key of o in `on`, use `any(...)` ...``, or with `x` in place of `o`, or naming the rows that JOIN x keeps without a match where it is a LEFT JOIN |
| PIE-R1004 | `compile_query` of a query whose JOIN reads a query that lists its value classes out of the order of its input, or a key's classes out of the order of its outputs, as above | QUERY_NOT_EXECUTABLE (detail `COMPILED_PROPERTY_KEY_FD_DERIVATION`) | none: it compiles to the SQL `emit-sql` writes |

No PIE code or detail is added.

### Compiled bundles rebuild JOIN facts as `check` derives them

The replay of a compiled bundle now derives each JOIN's keys, grain and
fan-out facts by the rule that `check` uses: live semantic analysis is the
only authority for them ([decision record](decisions.md), PL.61). An
`on` that matches a key of a JOIN input, such as the GROUP BY keys of a
grouped query, proves in the replay that a row matches at most one row only
where `check` proves it, and a JOIN onto a grouped query's GROUP BY keys
proves an aggregate's fan-out in the replay as it does in `check`.

`compile_query` now compiles a query that joins a query grouped by keys
that cover a declared `unique(...)` key and then aggregates, such as
`result` below, on PostgreSQL and on MySQL, and `export_bundle` and
`load_bundle` accept its bundle; `0.2.2` refused it:

```pietto
shape Row:
    id: Int
    key: Int | None
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query per_id:
    from rhs
    group by:
        id
    select:
        id
        n = count()

query result:
    from lhs
    let g = per_id
    inner join g on g.id == lhs.key
    group by lhs.id
    select:
        k = lhs.id
        n = count(lhs.id)
        m = count(g.n)
```

Changed diagnostics (queries `0.2.2` refused; no other outcome changes):

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R1999 | `compile_query` of a query described above | `REQUEST_UNCLASSIFIED` | compiled |

No PIE code or detail name is added. What `check` reports and what
`emit-sql` writes, its SQL bytes included, are unchanged, and each query
whose bundle loaded and replayed still compiles, and its new bundle loads
and replays the same SQL.

### Dependency maintenance: Psycopg 3.3.9 and NumPy 2.5.5

- `execute-postgres` now installs `psycopg[binary]==3.3.9` instead of
  `3.3.8`, and `interop-numpy` installs `numpy==2.5.5` instead of `2.5.4`.
  The core install and every other extra are unchanged.
- Only the new Psycopg pin is accepted: `postgres_rows` refuses an
  environment that keeps `psycopg 3.3.8` with `PIE-R2002` before
  connecting. Upgrading `pietto` alone leaves an extra's packages in place,
  so reinstall with the extra, for example
  `pip install -U "pietto[execute-postgres]"`. Pietto checks no NumPy
  version: `to_numpy` with `2.5.4` is expected to run but is no longer
  qualified, and `pip install -U "pietto[arrow,interop-numpy]"` moves to
  `2.5.5`.
- SQL output, result values and saved-result formats are unchanged. The
  `postgres_rows` and `postgres_adbc` routes passed fresh local runs with
  `3.3.9` against PostgreSQL 18.6, and the NumPy interop cells passed with
  `2.5.5`.

### Diagnostics of refused programs say what stops them

Five diagnostics of programs that stay refused now name their cause. No
code or detail is added or removed, and no JSON shape changes.

- `check --project` reports `min` or `max` of a `let` whose known type they
  refuse, such as `max(l)` after `let l = label` (`Text`), a `Bool`, `UUID`
  or enum `let`, or a computed one such as `lower(label)`, as a single file
  does: PIE-S2314 at the call, in place of the bare PIE-S2333 at the
  relation. A project still accepts `max(l)` after `let l = qty`, with
  and without GROUP BY.
- `round` of an aggregate that its position or its own check refuses
  reports that refusal alone, in single files and projects, without the
  bare PIE-S2104 `Invalid arguments for function round` at the call, for
  example `round(avg(x), 2) if True else 0` (PIE-S2310), `round(avg(x), 2)`
  in `where` (PIE-S2308), `round(avg(avg(x)), 2)` (PIE-S2311),
  `round(avg(label), 2)` of a `Text` field (PIE-S2314),
  `round(avg(None), 2)` (PIE-S2315) and `round(quantile(x, 2.0), 2)` (the
  PIE-S2104 of `quantile` itself). With two arguments, as
  `round(avg(label), "x")`, the digits are checked once the aggregate is
  fixed.
- A null-safe JOIN `on` statement of the emitted forms whose emission
  contract has no `operator_environment` or `identifier_case`, or another
  value, reports each such premise after the shape refusals it reported
  before.
- A statement refused while its stages are built, on PostgreSQL or MySQL,
  that reads the source `rows` and whose one inline capturing `let` reads
  the source `other`, or whose two read `other` and `third`, no longer
  reports the `identifier_case` premise, which it does not need once
  emitted as one unit. One whose `let` reads the query `up`, alone or
  beside one over `other`, keeps it, as that query is a named stage.
- On MySQL, the suggestion of PIE-B1004
  `sum_int_aggregate_range_proof_missing` ends with a sentence that names
  the [summary of the MySQL project `sum(Int)` forms](language.md#mysql-project-sumint-forms).

Changed diagnostics (programs refused before):

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | `check --project`, `min` or `max` of a `let` whose known type they refuse | the bare PIE-S2333 at the relation | PIE-S2314 at the call, as in a single file |
| PIE-S2104 | `round` of an aggregate that its position or its own check refuses, such as by PIE-S2308, PIE-S2310, PIE-S2311, PIE-S2314, PIE-S2315 or the aggregate's own PIE-S2104 | `Invalid arguments for function round` at the call beside that refusal | that refusal alone |
| PIE-B1004, PIE-B1005 | `emit-sql --project`, a null-safe JOIN `on` statement of the emitted forms, PostgreSQL or MySQL, whose contract has no `operator_environment` or `identifier_case`, or another value | PIE-B1003 `scalar_projection_requires_later_slice` for each SELECT item, `match_condition_not_in_row_domain` and `join_shape_not_admitted_in_slice7` | after those PIE-B1003, `operator_environment_declaration_missing` (PIE-B1004) or `operator_environment_declaration_mismatch` (PIE-B1005), then `identifier_case_declaration_missing` (PIE-B1004) or `identifier_case_declaration_mismatch` (PIE-B1005) |
| PIE-B1004, PIE-B1005 | `emit-sql --project`, PostgreSQL or MySQL, a statement refused while its stages are built (such as PIE-B1002 `arithmetic_outside_physical_range` on PostgreSQL or PIE-B1003 `float_division_not_realized` on MySQL) that reads a source and whose one or two `let` values capture the selected input and read sources | its refusal, then `identifier_case_declaration_missing` (PIE-B1004) or `identifier_case_declaration_mismatch` (PIE-B1005) | its refusal alone |
| PIE-B1004 | `emit-sql --project --dialect mysql`, `sum_int_aggregate_range_proof_missing` | the suggestion ``Keep this expression in check/plan, or select a direct field with a reviewed carrier: the compiler lacks the required proof. Do not invent a range, meaning or bound in the contract.`` | the same, followed by ``On MySQL, the project sum(Int) forms that emit are listed in docs/language.md#mysql-project-sumint-forms.`` |

### CPython 3.14

The compiler and CLI are now verified with CPython 3.14 on Linux x86-64,
beside 3.12 and 3.13. On 3.14, as on each of them, CI runs a compiler
job, a package job, seven runtime partitions, a completion job and three
Windows shards: 43 jobs in all with the three target jobs and the
`Qualified 3.13` job, which stay on 3.13. The package
declares the `Programming Language :: Python :: 3.14` classifier, and
`requires-python` stays `>=3.12`.

- On CPython 3.14 the extras, the SQLite build, `save` and R2 are stated
  only as measured, not claimed: uv's CPython 3.14.5 links the qualified
  SQLite 3.53.1 build, while a CPython 3.14 that links another SQLite, as
  Ubuntu's does, is refused by `save`, the saved-result calls, R2 and the
  `sqlite_file` route, as on any other build
  ([platforms and qualification](capabilities.md#platforms-and-qualification)).

### Windows support for the CLI and `pietto.compiler`

On Windows x86-64 the CLI (`check`, `emit-sql`, `fmt`, `explain` and `lsp`)
and `pietto.compiler` are now supported with CPython 3.12 and 3.13. CI runs
their tests there and smoke-tests the installed wheel without any extra on
CPython 3.12.10 and 3.13.15, and also on 3.14.10, where they are tested but
not claimed. Execution is not claimed on Windows: no
route, saved result, job or extra is qualified there. The `sqlite_file`
route refuses there (PIE-R2002), the workspace and saved-result names need
`fcntl`, which Windows CPython lacks, and the other routes are not refused,
so nothing that worked there is newly refused. The package's classifiers now
name `Operating System :: POSIX :: Linux` and
`Operating System :: Microsoft :: Windows` in place of
`Operating System :: OS Independent`; macOS is not claimed. See
[platforms and qualification](capabilities.md#platforms-and-qualification).

`emit-sql --project ROOT --all --output DIR` now writes its directory on
Windows with CPython 3.12.4 or later, where it returned
`batch_output_platform` before. It writes by path: it creates DIR and
`DIR/artifacts` with access for only their owner, SYSTEM and Administrators,
holds both open without delete sharing while it writes, refuses either one
when it is a reparse point such as a junction, checks both against their
paths before each step, creates each file exclusively under a temporary
`.pietto-*.tmp` name, checks it again and renames it into place without
replacing an existing name, checks the installed name, and writes
`manifest.json` last. DIR's ancestors, and DIR until the command holds it,
are resolved by path, so someone who can delete entries in DIR's parent can
move the output elsewhere, though no existing file is replaced; the owner's
other processes and Administrators can still change files in DIR, and so
can every local user on a volume that keeps no access lists, such as FAT32
or exFAT. Its
failures use the existing `output_path` and `output_write` kinds. See
[project CLI JSON v2](spec/project-cli-json-v2.md).

On Windows, the line ends that the CLI itself writes to stdout are now LF,
in text and JSON format alike, as `--output` files already did; the output
that the CLI wrote there through its text stream ended its lines with CRLF
before. `fmt` and `migrate` still keep the source's line endings, and stderr
keeps the platform's newline, CRLF on Windows. See
[CLI JSON v1](spec/cli-json-v1.md).

Compatibility: on Windows, a reader that expected CRLF on stdout now gets
LF; the bytes of every `--output` file, batch artifact and manifest are
unchanged, and so is stdout outside Windows. On other platforms, macOS among
them, `--output DIR` still returns `batch_output_platform`, as does Windows
with an earlier CPython; its message now reads `Safe batch directory output
requires Windows with CPython 3.12.4 or later or a supported Linux
filesystem; use stdout instead.`

### `let` names inside aggregate arguments

An aggregate reads a `let` name inside its expression argument as the
name's value, as it already read a `let` name that is its whole argument
(PL.48 (1)). In a single file and in an EXPLICIT_MODULES project, `s` below
is accepted, as `sum(qty * 2 + 1)` is, and the single file's SQL on
PostgreSQL and on MySQL is that of `sum(qty * 2 + 1)`:

```pietto
query totals:
    from orders
    let d = qty * 2
    select:
        s = sum(d + 1)
```

A single file inlines the value. An EXPLICIT_MODULES project reads the `let`
column of its row stage, also over JOIN rows, and its compiled bundle replays
and loads as the emitted query does. A `schema_version = 1` project reads
such a name as its value in a relation without GROUP BY.

- Over a source with a shape, a single file reported PIE-S2102
  `Unknown field` for `sum(d + 1)`, `avg(d + 1)` and `count(d + 1)` after
  `let d = qty * 2` and for `count_distinct(lower(l))` after
  `let l = label`, which it now accepts, and for
  `first(d + 1, order by id)` after `let d = qty`, `count_distinct(len(l))`
  after `let l = status` and, after `let d = qty % 2`, `sum(d + 1)`, which
  are now PIE-S2315, as their values written in place are. `min(d + 1)`,
  `max(abs(d))` and `median(d * 2.0)` keep PIE-S2315 there.
- Over a source without a shape, where `sum(d + 1)`, `min(d + 1)` and
  `median(d * 2.0)` after `let d = x` reported PIE-S2102, the name is read
  as its value too: `sum(d + 1)` is accepted, and `min(d + 1)` and
  `median(d * 2.0)` are PIE-S2315, as their values written in place are.
  `min(d)`, `max(d)`, `median(d)`, `quantile(d, 0.5)` and `stddev(d)` still
  report PIE-S2102 there.
- An EXPLICIT_MODULES project without JOIN inputs reported the bare
  PIE-S2333 for `sum(d + 1)` after `let d = qty * 2`, which it now accepts,
  and for `min(d + 1)` after `let d = qty`, which is now PIE-S2315, as
  `min(qty + 1)` is. With the JOIN input
  `inner join c on c.id == orders.id`, which matches the unique key of
  `customers`, it reported PIE-S2315 for `sum(d + 1)`, `avg(d + 1)` and
  `count(d + 1)` after `let d = orders.qty * 2` and for
  `count_distinct(lower(l))` and
  `string_agg(lower(l), ",", order by orders.id)` after
  `let l = orders.label`, which it now accepts, as their values written in
  place. Read from `customers` with `inner join o on o.qty == customers.id`,
  which may repeat the rows of `customers`, `sum(d + 1)` after
  `let d = customers.id` reported PIE-S2315 and now reports PIE-S2333 at
  the relation, as `sum(customers.id + 1)` does.
- A SQLite or DuckDB EXPLICIT_MODULES project, which admits no relation
  `let` stage, reported the bare PIE-S2333 for `n = count(d + 1)` after
  `let d = id`, and PIE-S2315 for it after `let d = orders.id` over
  `inner join c on c.id == orders.id`. It now passes
  `pietto check --project` for both, as for `count(id + 1)` and
  `count(orders.id + 1)`, and its emission is BLOCKED with PIE-B1003
  `sqlite_relation_shape_not_admitted` or
  `duckdb_relation_shape_not_admitted` at the `let`.
- A MySQL project keeps such a `let` as a column of its row stage: with
  `x` a nullable `Float` field, `count(-t)` after `let t = x`, which
  reported the bare PIE-S2333, passes `pietto check --project` and is
  BLOCKED with PIE-B1003 `unary_sign_requires_int_operand`, as
  `let t = -x` with `count(t)` is, while `count(-x)` emits.
- A `let` name passed to a `def` inside the argument must fit its parameter
  as the value written in place must: for `sum(nn(d) + 1)`, where `d` may be
  None and `nn` takes an `Int`, an EXPLICIT_MODULES project without JOIN
  inputs reports the bare PIE-S2333, and one with JOIN inputs or a single
  file PIE-S2395; a single file's says `got null` for a `let` bound to
  `None`.
- `string_agg(lower(d), ",", order by id)` after `let d = None` keeps the
  bare PIE-S2333 in an EXPLICIT_MODULES project, with and without JOIN
  inputs, where a single file accepts it; without JOIN inputs such a
  project accepts `string_agg(lower(None), ",", order by id)`.

In `0.2.2`, `load_bundle` refused with `PIE-R1004`
(`COMPILED_AGGREGATE_ARGUMENT`) a bundle whose aggregate argument, or
`string_agg` delimiter, is an operation that reads a `let:` name with a
computed value. The compiled replay and its independent verifier now read
such a name as its value and judge the value written in place by the same
argument law: the bundle that `compile_query` exports for `s` above loads
and renders its SQL, while one edited to read `let d = qty % 2`, or renamed
to `min(d + 1)`, is still refused, as `compile_query` refuses those sources
(`PIE-S2315`). A computed `let:` value read in a generator, as an
`order by` key or in a window's value, and a query parameter read through a
`let:` name inside an argument (`PIE-S2355`), are refused as before.

Changed diagnostics (bundles that `0.2.2` refused):

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R1004 | `load_bundle` of a bundle whose aggregate argument is an operation that reads a computed `let:` value the aggregate admits written in place, such as `sum(d + 1)` with `let d = qty * 2` | `COMPILED_AGGREGATE_ARGUMENT` | loads |

### `min` and `max` of a `let` name in single files

A single file now accepts a `let` name of an `Int`, `Float`, `Decimal`,
`Date` or `Timestamp` value as the whole argument of `min` or `max`, as an
EXPLICIT_MODULES project already did (PL.48 (3)), and inlines the value, so
`hi` below is PostgreSQL's `MAX(("qty" * 2))` and `earliest` is
`MIN("order_date")`:

```pietto
query extremes:
    from orders
    let doubled = qty * 2
    let placed = order_date
    select:
        hi = max(doubled)
        earliest = min(placed)
```

- A single file that reported PIE-S2315 for such a call, with or without
  GROUP BY, now accepts it, also for a computed value such as `qty * 2`,
  `qty % 2`, `abs(qty)` or `order_date if paid else None` and for a literal
  such as `let w = 3`, although `max(qty * 2)` and `max(3)` written in place
  stay PIE-S2315. On MySQL `max(w)` after `let w = qty * 2` is
  ``MAX((`qty` * 2))``; PostgreSQL casts a value it may type as `integer`
  to `bigint` (`MAX(CAST(3 AS bigint))` after `let w = 3`). SQLite writes a
  `let` that renames a field as that field (``MAX(`orders`.`qty`)``) and
  refuses a computed or literal value at `emit-sql` (PIE-B1000), which
  `check` now passes, and it refuses `max(w)` after `let w = day` at
  `emit-sql`, as it refuses `max(day)`.
- A `schema_version = 1` project check now types such a call in a relation
  without GROUP BY as an aggregate, as a single file does: an expression
  over it there reports its errors and warnings (`max(w) + "a"` is
  PIE-S2105), a projection without an aggregate beside it is PIE-S2312
  (`z = amount` beside `m = max(w)`, which passed before), and a relation
  that reads its output `m` reports its errors and warnings too (`m + "a"`
  is PIE-S2105), while `lag(m) window(order by m)` there passes instead of
  PIE-S2103, as in an EXPLICIT_MODULES check.
- A `let` name bound to `None` keeps PIE-S2315 in a single file, and one of a
  `Text` or `Bool` value PIE-S2314. `max(w + 1)` after `let w = qty`,
  `median(w)` after `let w = price` and `max(w) window(order by id)` after
  `let w = qty` keep PIE-S2315, PIE-S2315 and PIE-S2104 in a single file,
  and an EXPLICIT_MODULES project checks `max(w)` after `let w = qty * 2`
  as before.

### A `let` that renames a grouped field can be selected

A relation with `group by` can now select a `let` that renames a field it
groups by, whether `group by` writes the field (`group by status`) or the
`let` name (`group by state`): by its name (`state`), as another output's
whole value (`label = state`), and `order by` and `having` read that
output, except a project's `order by` of the name itself with JOIN inputs
(below). It selects that field's key, as selecting the field does. The
query below checks and emits in a single file on PostgreSQL and MySQL, and
an explicit-module project and a LEGACY_FLAT project check accept it. Over
the published `BIGINT` contract, `pietto emit-sql --project`, `compile_sql`
and `compile_query` accept `k` after `let k = key` and `group by k` on both
targets. A project keeps such a `let` as a column of its row stage, so on
MySQL the guarded `sum` of an `Int` field (PIE-B1004
`sum_int_aggregate_range_proof_missing`), the `count` of the sign of a
nullable `Float` field (PIE-B1003 `unary_sign_requires_int_operand`) and a
`Float` group key (PIE-B1003
`group_key_type_outside_reviewed_comparison_domain`) keep their blockers
beside it, where the field-spelled query emits.
A single file emits for the query below the SQL of `state = status` under
`group by status`, on PostgreSQL and MySQL, and a SQLite single file emits
`a` after `let a = amount` and `group by a` as `a = amount` under
`group by amount`. SQLite and DuckDB explicit-module projects now pass
`pietto check --project` for `a` after `let a = amount` and
`group by amount`, and refuse it at emission with PIE-B1003
`sqlite_relation_shape_not_admitted` or `duckdb_relation_shape_not_admitted`
at the `let`, where `a = amount` emits.

```pietto
shape Order:
    id: Int
    status: Text

source orders: Order = postgres.table("orders")

query by_status:
    from orders
    let state = status
    group by state
    select:
        state
        n = count()
    order by state
```

Compatibility: these outputs change, each for a program that was refused
before:

| Code or output | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2329 | a single file selects such a `let` by its name, as `state` above | ``Let binding conflicts with projection output name: state; a query with GROUP BY cannot select a `let` name here yet: write status in place of state`` | none: the query checks and emits |
| PIE-S2102 | a single file projects it, as `label = state`, or a LEGACY_FLAT check does when `group by` writes the field | ``Unknown field: state; a query with GROUP BY cannot select a `let` name here yet: write status in place of state`` | none |
| PIE-S2321 | `order by state` beside such a refused selection | `Unsupported grouped ORDER BY item; expected a supported select output name` | none |
| PIE-S2333 | an explicit-module project relation without JOIN inputs that selects or projects such a `let` | `Project relation semantic completion is unavailable: <relation>` at `check --project`, and `emit-sql --project` BLOCKED with it | none: VERIFIED on PostgreSQL, and on MySQL but beside the three MySQL cells above, which keep their blockers; `n = sum(nope)` reports PIE-S2102, as in a single file |
| PIE-S2333 | the same relation in a SQLite or DuckDB explicit-module project | as above | `check --project` passes, and the artifact is BLOCKED with PIE-B1003 `sqlite_relation_shape_not_admitted` or `duckdb_relation_shape_not_admitted` |
| PIE-S2102 | without JOIN inputs, a grouped window beside such a selection orders by the `let`, as `r = row_number() window(order by state)` | `Unknown field: state` at the window, in such a project in place of the PIE-S2333 above and in a single file beside the PIE-S2102 of a projection such as `label = state` | none beside `state`, `label2 = state` or `status = state`; beside `label = state` alone, over a field `label`, a single file and such a project still report `Unknown field: state` at the window |
| PIE-S2326 | `having` reads such an output, as `having label == "open"`, or, without JOIN inputs, the field selected under `group by state`, as `having status == "open"` | `Having output is not a group-key or direct aggregate projection: <output>` in a single file; for `having status == "open"` also in such a project, where `having label == "open"` reported the bare PIE-S2333 above; with JOIN inputs, in a single file | none |
| PIE-S2329, PIE-S2102 | a single file over a source without a shape selects such a `let` by its name or projects it | `Let binding conflicts with projection output name: state` without a hint, or the second row's PIE-S2102 with its hint | none: `check` reports only PIE-S2303 and `emit-sql` refuses it with PIE-B1000, as with the field |
| PIE-S2317 | `group by state, status` with `state` selected | the PIE-S2329 above in a single file, PIE-S2333 in a project | `Duplicate GROUP BY key: status`, as for `group by status, status` |
| other errors | a single file's other SELECT items beside such a `let` and an aggregate, such as `status` (PIE-S2318) or `next = lower(state)` (PIE-S2319) | reported beside the PIE-S2329 | none: they read the key |
| PIE-S2329, PIE-S2102 | a single file's query without aggregates that computes an output from such a `let`, as `next = lower(state)` beside `state` or `status`, and a LEGACY_FLAT check of it when `group by` writes the field; also a single file's item without an alias that reads such a `let` beside an aggregate or is one, as `lower(state)` beside `n = count()`, or `sum(m)` after `let m = qty` and `group by m` | PIE-S2319 beside the PIE-S2329 above for `state`, beside `Unknown field: state` for `status` and in the LEGACY_FLAT check; for the item without an alias, its PIE-S2319 or PIE-S2313 beside `Unknown field: state` or `Unknown field: m` | PIE-S2319 alone, with the output's own errors, as for `next = lower(status)`; for the item without an alias, its PIE-S2319 or PIE-S2313 alone |

The hint ``a query with GROUP BY cannot select a `let` name here yet: write
<field> in place of <name>`` no longer appears; scripts that match it must
follow. These stay refused, with their codes and texts:

- a `let` that is no GROUP BY key, as `let state = status` beside
  `group by id`: in a single file PIE-S2329 for `state` and PIE-S2102 for
  `label = state`, each with the hint `state is not a GROUP BY key`, and in an
  explicit-module project PIE-S2333;
- with JOIN inputs, an explicit-module project's `order by` of such a
  `let` that it selects by its name, as `state` then `order by state`:
  PIE-S2321 at `pietto check --project`, as before, with the text
  `Unsupported grouped ORDER BY item; expected a supported select output
  name`; `label = state` then `order by label` is accepted, and a single
  file accepts both;
- a `let` that names a computed `let`, as `let state = trimmed` beside
  `let trimmed = lower(status)` and `group by state`, with its two-query
  hint.

### Editor sessions that outlive any internal error

The alpha `pietto lsp` server no longer stops when an error inside Pietto
occurs outside the analysis of a document or a project root: while it
stores or publishes an analysis's result, answers a request or handles a
notification. As for an error in the analysis itself, it writes
`pietto lsp: internal error; continuing` and the traceback to standard
error, and the session goes on. A request that the error stopped receives
JSON-RPC `-32603` `Internal error`, and a notification that it stopped is
handled no further. When an error stops an analysis, or the storing or
publishing of its result, the document or root clears every diagnostic set
it had published and keeps no editor facts, so the diagnostics of an older
text no longer stay on the new one; the next change analyses it again.
Closed standard output still ends the session with exit code 1, and an
interrupt is not caught. A standard error that cannot be written changes
none of this.

Before (measured at `6fa66291` on Linux with CPython 3.13.13, in a
`pietto lsp` process whose analysis, publishing and completion were made
to raise `RuntimeError` for marked texts): after version 1 of a document
published its diagnostics, an error in the analysis of version 2 left them
on version 2's text, and an error while publishing version 3's result ended
the server with exit code 1 and the traceback, so later messages got no
reply. After: version 2's set is cleared, the completion request whose
answer fails receives `-32603`, the later versions publish their
diagnostics, and `shutdown` and `exit` end the session with exit code 0.
The CLI commands, CLI JSON and PIE codes are unchanged. The surface is
alpha until the Phase82 freeze.

### Editor project roots nested through a symbolic link

The alpha `pietto lsp` server now reports the overlap of a project root
nested in another root through a symbolic link. Two roots select one file
when its path under one root, with that root replaced by its real path, is
the real-path form of a path that the other root selects, so each root's
spelling of that file receives only `This file belongs to two project
roots: <root 1> and <root 2>. Keep one of them in projectRoots.`, as for
roots nested as written. Either root may be the link. The file's own links
are still never resolved.

Before (measured at `6fa66291` on Linux with CPython 3.13.13): with
`"projectRoots": ["/work/port", "/work/link"]`, where `/work/port` selects
`**/*.pietto` and `/work/link` is a symbolic link to the project
`/work/port/sub`, the server published the ordinary diagnostics of
`sub/inner.pietto`, an unresolved import, at both
`file:///work/port/sub/inner.pietto` and `file:///work/link/inner.pietto`,
without the overlap diagnostic. After: both URIs show only the overlap
diagnostic.

This removes the known limitation of `0.2.2` and earlier for such roots. A
document that the editor opens under a spelling that no root selects as
written is still checked alone, as before: under a third spelling, under
the real paths of both roots but under neither as written, or under the
outer root's spelling of a file that only the inner root selects. A root
reached through a link checks its own spelling's open buffer while the
other root reads the file from disk. Roots as written, the other
conflict diagnostics, the CLI commands, CLI JSON and PIE codes are
unchanged. The surface is alpha until the Phase82 freeze.

### A keyless `count()` window's project refusal is documented

The language reference and the capability page now say that project
PostgreSQL SQL refuses a `count()` window with no partition or order key,
and with no frame, a ROWS frame or a RANGE frame without an offset, with
PIE-B1004 `window_result_anchor_missing`, as it has since `0.1.10`, while
a single file emits it, unframed as `COUNT(*) OVER ()`. With no order key
a RANGE offset is refused first, with PIE-B1003
`offset_range_requires_exactly_one_order_key`, and a GROUPS frame is
PIE-S2104 at `check`. Project MySQL refuses each such window with
PIE-B1003, as every aggregate window outside its eleven paired forms.
Nothing a program checks or emits changes.

### Faster `import pietto.execution`

`import pietto.execution` now loads only its seven access, input, premise
and limit classes: `PostgresAccess`, `MySQLAccess`, `DuckDBArrowInput`,
`SQLiteFileInput`, `PostgresDeploymentPremise`, `MySQLDeploymentPremise` and
`ExecutionLimits`. Every other name, from `compile_query` and `execute` to
`R2SourceInput` and the error and result classes, imports its owner, and
with it the project compiler and `hashlib`, when it is first read, as the
saved-result names already did.
`__all__`, the names and the objects they read as are unchanged. See the
[effects of execution](execution.md#effects).

### Editor messages nested more than 1000 deep

The alpha `pietto lsp` server now reads a message body only when its arrays
and objects nest at most 1000 deep, counted outside strings before the body
is decoded. A deeper body receives JSON-RPC `-32700` `Parse error` with a
null id, as invalid JSON does, and the session goes on. Until now the
Python interpreter decided: its `json` refused a body only past its own
recursion limit, so the depth that became a parse error differed between
interpreters and platforms.

Before (measured at `588d9093` on Linux with uv's CPython 3.12.13, 3.13.13
and 3.14.5, by the answer of a `pietto lsp` process to one framed body of
nested arrays, of nested objects or of both): a body was a parse error
from 9998 levels on 3.12.13, from 9999 on 3.13.13 and from 40124 on
3.14.5, while natural CI's CPython 3.14.10 on Linux read a body of
100,000 levels and answered `-32600`. After: on each of the three a body
of 1000 levels is read and one of 1001 levels is a parse error; the bound,
not the interpreter, decides. A body that any of the three refused is
still refused. The CLI commands, CLI JSON and PIE codes are unchanged. The
surface is alpha until the Phase82 freeze.

### Emission contracts and saved-job rows nested too deeply

`emit-sql --project` and the Python compile API now read an emission
contract only when its arrays and objects nest at most 128 levels deep,
counted outside strings before the JSON is decoded, for every dialect.
Deeper bytes are refused as `emission_contract_schema` with `Emission
contract nests deeper than 128 levels.`, the reason that a valid contract
nested that deep already received, also when they are not valid JSON, even
where their first fault comes before the deep part; bytes that start with
a byte-order mark or are not UTF-8 keep those reasons. Until now such
invalid bytes got the `json` module's reason, such as `Invalid JSON
emission input: Expecting value (line 1, column 130).`, up to the
interpreter's own recursion limit, so the same bytes got different reasons
on different interpreters. Before (measured at `90333319` on Linux with
uv's CPython 3.12.13, 3.13.13 and 3.14.5, for `[` repeated d times then
`x`, through the PostgreSQL, DuckDB and SQLite readers alike): the nesting
reason from d = 9997 on 3.12.13, from 9998 on 3.13.13 and from about
40,100 on 3.14.5, whose limit follows the stack. After: from d = 129 on
each of the three. A contract nested at most 128 levels reads as before;
the exit code, the error kind, the CLI JSON shape and the PIE codes are
unchanged.

Six kinds of saved-result workspace row are now read under a bound of 32
levels, which no Pietto store exceeds, so only a damaged or edited
`store.sqlite` holds a deeper one: an operation's request and result, an
attempt's outcome as a job record or checkpoint snapshot reads it, a job's
compatibility record, a binding vector and an extraction specification.
Such a row nested deeper than 32 levels is now refused before it is
decoded, exactly as a row that is not JSON is: `operation_result` and
`inspect_job` raise `PIE-R1009` with cause `JSONDecodeError`, and the other
readers of these rows refuse it as they refuse one that is not JSON. Until
now the interpreter decided: `operation_result` returned a result row 9998
levels deep on 3.13.13 and 3.14.5 but refused it on 3.12.13 with cause
`RecursionError` (measured as above). On all three, `inspect_job` read a
compatibility row 400 levels deep and refused one of 600 levels with cause
`RecursionError`. After: such rows are refused from 33 levels on each of
the three, and a row at most 32 levels deep reads as before.

### Other saved-job rows nested too deeply

The bound of 32 levels that "Emission contracts and saved-job rows nested
too deeply" puts on six kinds of saved-result workspace row now also holds
for every other row that is decoded: no saved-job row is now decoded deeper
than 32 levels. The rows newly bounded are a closing attempt's outcome as a
publication reads it, the failure and the cleanup that its closing
observation recorded, a retention's scope, the files that a decided
collection pinned, and a delivery stream's row layout with the coordinate
scheme that it records, which the reference sink checks with each effect's
row. No Pietto store holds one of them deeper than 32 levels either, so
only a damaged or edited `store.sqlite` does. Such a row nested deeper than
32 levels is now refused before it is decoded, exactly as a row that is not
JSON is: `publish_saved_generation` raises `PIE-R1009` with cause
`JSONDecodeError`; the reference sink's check refuses the effect as
`SINK_EFFECT` when its layout or row nests that deep, as when either is not
JSON, and lets `JSONDecodeError` out when the coordinate scheme in the
layout does, as when that scheme is not JSON; and the other readers of
these rows refuse it as they refuse one that is not JSON. Until now the
interpreter and the caller's stack decided (measured as above, by each
reader over a damaged store): each of these readers read such a row up to
json's limit, just under 10,000 levels on 3.12.13 and 3.13.13 and about
40,000 on 3.14.5, where it also moved between identical runs, and failed on
a deeper one with `RecursionError`, which the sink's check reports as
`SINK_EFFECT` for a layout or row but lets out for the scheme. So a
publication refused a closing failure 10,000 levels deep as
`PUBLICATION_PRIMARY` on 3.14.5 but with cause `RecursionError` on the
other two, and the reference sink's check accepted an effect whose layout
nested 10,000 levels on 3.14.5 but refused it on the other two. After: such
rows are refused from 33 levels on each of the three, and a row at most 32
levels deep reads as before. The reference sink loads the store's reader
only when it checks an effect, so `create_reference_sink` and
`ReferenceSinkDescriptor` still import without the POSIX `fcntl` module,
which Windows CPython lacks, as
[the execution guide](execution.md#known-limitations) says. No PIE code
or public shape changes.

### Single-file MySQL `date_trunc` of a `Timestamp` is `DATETIME(6)`

Single-file MySQL SQL now casts each `date_trunc` of a `Timestamp` to
`DATETIME(6)`, the MySQL type of a `Timestamp` field, so
`date_trunc("month", at)` is

``CAST(TIMESTAMP(DATE_SUB(DATE(`at`), INTERVAL (DAYOFMONTH(`at`) - 1) DAY)) AS DATETIME(6))``

and `max(t)` after `let t = date_trunc("month", at)` is the `MAX` of that.
Before, the value was `TIMESTAMP(...)` alone, a `DATETIME` without
fractional seconds digits, so its column, or the column of its `min` or
`max`, was a `DATETIME` where a `Timestamp` field's column is a
`DATETIME(6)`; the values were the same. A native MySQL 8.4.12 run of each
unit as a row value and as a `min` and a `max`, a grouped `max` of the
`month`, a `Timestamp | None` at the `hour` and a `day` around a `minute`
returns the same rows as before, now in `DATETIME(6)` columns.

- Breaking: each single-file MySQL statement with a `date_trunc` of a
  `Timestamp` has new SQL, and the column of that value, or of a value
  computed from it such as its `min` or `max`, a `coalesce` or a
  conditional, is a `DATETIME(6)`, which MySQL prints with six fractional
  digits (`2025-01-01 00:00:00.000000`) where the `DATETIME` printed none
  (`2025-01-01 00:00:00`). The owner authorized this change of the public
  SQL as an item of its own.
- Unchanged: a `date_trunc` of a `Date`, PostgreSQL SQL, and MySQL project
  emission, which still refuses a `date_trunc` (PIE-B1003
  `scalar_call_signature_not_admitted`).

Compatibility: these outputs of single-file `emit-sql --dialect mysql`
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | `date_trunc(unit, x)` of a `Timestamp` `x`, for each unit | `TIMESTAMP(...)` | `CAST(TIMESTAMP(...) AS DATETIME(6))` |
| MySQL column type | such a value, or a value computed from it such as its `min` or `max`, a `coalesce` or a conditional | `DATETIME` | `DATETIME(6)` |

No diagnostic code is added and no JSON shape changes.

### A failed job coordinator ends its attempt instead of waiting forever

`save`, `save_recoverable`, `recover` and `relay_live` run their attempt
through the workspace's private coordinator, whose control lane admits the
attempt and stops it at its deadline (`limits.seconds`, or the `seconds` of
`recover`). When that lane failed, nothing admitted or stopped the attempt
and the call waited forever, past its deadline. Now a failed control lane
ends each attempt that it has not started with the terminal `REFUSED`,
stops one that runs as closing the coordinator does (`STOPPED`), and refuses
any later attempt of that coordinator, so the call returns: with that
terminal in its reply, or, when the lane failed before the call submitted
its attempt, with `PIE-R1009` and the detail `RUNTIME_CLOSED`. A `REFUSED`
attempt that the lane was admitting has the settlement `UNKNOWN`, since its
admission may be recorded; a later coordinator settles it.

One way the lane could fail was its first open of the workspace.
Each SQLite connection to `store.sqlite` keeps the files `store.sqlite-wal`
and `store.sqlite-shm`, and SQLite removes them when the last connection
closes. An open of the workspace lists its files and then checks each one,
so when another connection's last close removed a `-wal` or `-shm` file
between the two, the open refused with `WORKSPACE_OBJECT`. Opening a
workspace, and opening a reference sink with its `sink.sqlite-wal` and
`sink.sqlite-shm`, now passes over such a file that is gone, or being
removed, when it is checked. Every other file, and a `-wal` or `-shm` file
that is there, is checked as before.

- Fixed: a public call on a workspace (or on a reference sink) that another
  thread or process closed at the same moment could fail with `PIE-R1009`
  and the detail `WORKSPACE_OBJECT` (or `SINK_OBJECT`); it now proceeds.
- Fixed: `save`, `save_recoverable`, `recover` and `relay_live` could hang
  when the coordinator's control lane failed, for this or any other reason;
  they now return as above.
- Unchanged: no diagnostic code, terminal name or JSON shape is added; an
  attempt that the coordinator admits and runs ends as before.

### An INNER JOIN's `on` null tests narrow in projects as in a single file

`emit-sql --project` and `compile_query` now narrow every field that an
INNER JOIN's `on` proves non-null, as a single file does: besides a
comparison's field operand, a nullable `Bool` field that is a top-level
`and` operand of the `on` (`and r.flag`) and the field of `field is not
None` as such an operand (`and r.note is not None`), also in the body of a
relationship the `on` calls and, on PostgreSQL, in the `on` of an INNER
JOIN over `unnest(...)`. Each such field is a non-null column of the result
unless an earlier outer JOIN NULL-extended it or a later RIGHT or FULL JOIN
NULL-extends it, and the emitted `ON` keeps the test that proves it.
`0.2.2` checked these programs but BLOCKED them at emission with PIE-B1002
`join_output_nullability_drift` on PostgreSQL and MySQL, the known
limitation that `0.1.3` lists for the `Bool` field; they now emit, as
`result` below does with `f` and `x` non-null:

```pietto
shape Row:
    id: Int
    flag: Bool | None
    note: Text | None

source rows: Row = postgres.table("rows")

query result:
    from rows
    let r = rows
    inner join r on rows.id == r.id and r.flag and r.note is not None
    select:
        a = rows.id
        f = r.flag
        x = r.note
```

The SQL of every program that emitted before is unchanged. The same test in
WHERE still narrows nothing, nor does `is None`, a test inside `or` or `not`,
or a test of a computed value such as `lower(r.note) is not None`. SQLite and
DuckDB projects keep refusing an `on` that is not equalities of fields.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-B1002 | `emit-sql --project` or `compile_query` of an INNER JOIN whose `on`, or the body of a relationship it calls, has a nullable `Bool` field, or `field is not None`, as a top-level `and` operand (an INNER JOIN over `unnest(...)` too, on PostgreSQL) | `join_output_nullability_drift` | none: the query emits |

No PIE code or detail is added.

### A project JOIN relation is checked past a refused `where` or `let:`

In an explicit-module project, a relation with JOIN inputs whose `let:`
clause or WHERE is refused now reports the errors of its later clauses as a
single file does, beside that refusal. Before, it stopped there: it
reported the refusal alone, with the errors of its SELECT items at most, so
it missed PIE-S2312 and PIE-S2381 of a mixed aggregate projection (the 20
cases the PIE-S2312 row listed), the errors of its aggregates, windows,
QUALIFY and ORDER BY keys, and the PIE-S2335 of an ambiguous read after a
refused `let:`. The relation stays refused: nothing that `check --project`
accepted changes, and `emit-sql --project` emits no SQL for it.

- Beside `let z = o.nosuch` or `where o.nosuch > 1`,
  `select: k = items.id, n = sum(items.price)` now also reports PIE-S2312;
  beside `let z = nosuch` or `where nosuch > 1` also PIE-S2381. As in a
  single file, PIE-S2381 is not reported when the refused clause reads a
  name that several inputs have or a dotted name of no field, and a refused
  WHERE's `o.id is None` still keeps only the unmatched rows of LEFT JOIN
  `o`.
- A read of a binding that the `let:` clause refuses for its value reports
  nothing in a SELECT item, WHERE, QUALIFY, an `any(...)` predicate or the
  argument of an aggregate or aggregate window, is PIE-S2102 as a grouped
  output, a GROUP BY key or a window key whose value is a name, and
  PIE-S2103 as a window key whose value is computed, as in a single file.
  As an ORDER BY key beside an aggregate it is its written value, as in a
  single file: an input field (PIE-S2380) when that value reads one, such
  as `o.nosuch`, and none when it reads no field, such as `nosuch`. A
  binding that PIE-S2329 refuses by name is reported nowhere, and as such
  a key reads the field it shadows. One without an error of its own that
  the clause does not admit, such as `k = None`, is read as its written
  value where a project reads a `let` value, as in a single file: as a
  grouped output or GROUP BY key it is PIE-S2102 with the hint of a
  computed value, as an ORDER BY key beside an aggregate a constant key
  (PIE-S2380), and as an aggregate's argument PIE-S2315.
- In any grouped JOIN relation, a computed output that GROUP BY refuses
  (PIE-S2319) now also reports its own errors, as a single file does: for
  example `x = abs(o.nosuch, 1)` reports PIE-S2104, PIE-S2319 and
  PIE-S2102.

Compatibility: only the project diagnostics of programs that already
report an error change: those of `check --project`, `emit-sql --project`,
`explain --project`, `compile_sql`, `compile_query`'s `CompileRejected` and
the project diagnostics that `pietto lsp` publishes:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| Diagnostics | JOIN relation whose `let:` or WHERE is refused | the refusal, and the errors of its SELECT items without aggregates or windows | the refusal and the errors of every later clause: those a single file reports, and a project's own refusals of a later clause (below) |
| Diagnostics | grouped JOIN computed output | PIE-S2319 | its own errors and PIE-S2319, in single-file order |

No diagnostic code is added and no JSON shape changes.

Known limitations: the differences from a single file that do not follow a
refused clause stay after one too: those the 0.1.8 notes list (the order
of some diagnostics, PIE-S2333 for an aggregate's fan-out without
PIE-S2312, ORDER BY keys and PIE-S2321 after a SELECT error, PIE-S2304's
severity, PIE-S2332 in QUALIFY) and others, such as the ORDER BY of a
SELECT output, a grouped output that reads a `let` name (PIE-S2333 in a
project), an aggregate window whose argument is a `let` name of no field,
the PIE-S2381 of an aggregate whose argument has an error of its own, such
as `count(None)`, and an asof JOIN that a project does not lower
(PIE-S2336), which stops the relation before its later clauses, a refused
`let:` clause or WHERE included. Where a project reads no `let` value, a
read of a binding without an error of its own that a refused `let:` clause
does not admit, such as `k = None`, reports nothing, where a single file
types it as written: in QUALIFY, except beside an aggregate without GROUP
BY, as an aggregate window's argument and in an `any(...)` predicate
(`k > 1` is PIE-S2105 and `sum(k) window(...)` PIE-S2315 in a single
file). An ORDER BY key beside an aggregate that names a binding that
PIE-S2329 refuses, where several inputs have that field, reports its
PIE-S2335 alone, as without the binding, where a single file also reports
PIE-S2380. As a refused clause no longer stops the relation, a project's
own refusal of a later clause is now reported beside it where a single
file reports the refusal alone: an ORDER BY key that names a SELECT output
beside JOIN inputs (PIE-S2102 `...; a project relation with JOIN inputs
cannot order by a SELECT output yet ...`), and PIE-S2331 for a QUALIFY
without a window beside an aggregate, which a single file accepts. A
project still types an `any(...)` whose predicate has an error as unknown,
where a single file types it Bool, also through a refused binding, so the
type errors of the expressions that read it are missing; and where a
single file reads a refused `z = nosuch` inside an `any(...)` predicate,
it reports `nosuch` once more as an ANY field, at the binding, which a
project does not.

### Single-file MySQL `Timestamp` constants are `DATETIME(6)`

Incompatible change of the public MySQL SQL: single-file MySQL SQL now
writes every read of a `Timestamp` constant or `--set` value with six
fractional digits, also when they are zero, so after
`stamp0: Timestamp = "2024-01-31 08:30:00"` a read of `stamp0` is
`TIMESTAMP '2024-01-31 08:30:00.000000'` where it was
`TIMESTAMP '2024-01-31 08:30:00'`. MySQL types such a literal by its
fractional digits, so the old spelling was a `DATETIME` without fractional
seconds digits where a `Timestamp` field's column is a `DATETIME(6)`: the
column of such a read, or of a value computed only from such reads, such as
its `min` or `max` (`max(t)` after `let t = stamp0`), a conditional or a
two-argument `min` or `max` of them, was a `DATETIME`. It is now a
`DATETIME(6)`, which MySQL prints with six fractional digits
(`2024-01-31 08:30:00.000000`); the values are the same. The `date_trunc`
repair of this release made the same change for `date_trunc`, and the
`nullif` repair below makes it for a `nullif` of such reads.

- Breaking: each single-file MySQL statement that reads a `Timestamp`
  constant or `--set` value whose fractional seconds are zero (also when
  written `.000000`) has new SQL, wherever the constant is read: SELECT
  items, `let` values, WHERE, a GROUP BY or ORDER BY key computed from it,
  comparisons and function arguments. A column whose `Timestamp` value
  is computed only from such reads is a `DATETIME(6)` where it was a
  `DATETIME`. The owner authorized this change of the public SQL as an
  item of its own.
- Unchanged: a value with nonzero fractional seconds, which was already
  written with six digits, PostgreSQL SQL, and MySQL project emission,
  which refuses constants (PIE-S2392).

A native MySQL 8.4.12 run of such a read as a row value, as a `min` and a
`max`, as a grouped `max`, in a WHERE comparison and equality, in a GROUP BY
key and an ORDER BY key, in `coalesce`, a two-argument `max`, a
conditional, `date_trunc`, `hour` and `date_of`, and of a `--set` value,
and a review run of a conditional and a two-argument `min` of two such
reads, return the same rows as before, each `Timestamp` column now a
`DATETIME(6)`.

Compatibility: these outputs of single-file `emit-sql --dialect mysql`
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | a read of a `Timestamp` constant or `--set` value whose fractional seconds are zero | `TIMESTAMP '2024-01-31 08:30:00'` | `TIMESTAMP '2024-01-31 08:30:00.000000'` |
| MySQL column type | a column whose `Timestamp` value is computed only from such reads, such as the read, its `min` or `max`, a conditional or a two-argument `min` or `max` of them | `DATETIME` | `DATETIME(6)` |

No diagnostic code is added and no JSON shape changes.

### MySQL `nullif` of `Timestamp` values keeps its type and value

Incompatible change of the public MySQL SQL: single-file MySQL SQL now
writes a `nullif` of `Timestamp` values as
``CAST(CAST(NULLIF(`a`, `b`) AS CHAR) AS DATETIME(6))``, where it wrote
``NULLIF(`a`, `b`)``, and MySQL project SQL writes it the same way. MySQL
types a `NULLIF` of two `DATETIME` values as a `VARCHAR`, so the column of
such a `nullif`, or of its `min`, `max` or `coalesce`, was a
`VARCHAR(26)`, where `nullif(T, T)` is a `T`. Where MySQL needs a
temporal value from it, as in `hour`, `minute`, `date_of`, `year`,
`month`, `day` or `date_trunc` of the `nullif` or in its comparison with
a field, it read it as a number rounded to the second, so such results
could be wrong for a value with fractional seconds: with a different
`maybe`, `hour(nullif(at, maybe))` was 11 and `minute(nullif(at, maybe))`
0 for an `at` of `2024-12-31 10:59:59.999999`;
`date_of(nullif(at, maybe))` was `2025-01-01`, and `year`, `month` and
`day` of it 2025, 1 and 1, for an
`at` of `2024-12-31 23:59:59.999999`, and each was the next day's for any
`at` from 23:59:59.5 on; and `nullif(at, maybe) == at` was false for an
`at` of `2024-03-01 10:00:00.123456`. A MySQL project's `hour`, `minute`,
`date_of`, `year`, `month` and `day` of such a `nullif` and its comparison
with a field were wrong the same way, and the execution reader refused the
column of a query returning such a `nullif` (`EXECUTION_METADATA`): its
compiled column is a `DATETIME(6)` and a `VARCHAR` arrived, or a `NULL`
column for `nullif(None, x)`. The text of the `NULLIF` is exact, so its
cast back keeps the value and gives the declared type; a `CAST` of the
`NULLIF` itself would round it as the functions did.

- Breaking: each MySQL statement with a `nullif` of `Timestamp` values
  has new SQL, and its column, or the column of a value computed from it
  such as its `min`, `max` or `coalesce`, is a `DATETIME(6)` where it was
  a `VARCHAR(26)`. The owner authorized this change of the public MySQL
  SQL as an item of its own.
- Fixed: `hour`, `minute`, `date_of`, `year`, `month`, `day` and
  `date_trunc` of a `Timestamp` `nullif`, and its comparison with a field,
  read its exact value, single-file and in a MySQL project; the column of a
  MySQL project query that returns such a `nullif` now arrives as a
  `DATETIME`, the metadata the execution reader accepts.
- Unchanged: PostgreSQL SQL; a MySQL project's refusal of a `nullif` of
  `Date` values (PIE-B1003 `scalar_call_signature_not_admitted`), whose
  single-file SQL the `Date` `nullif` repair of this release changes; a
  MySQL `nullif` of any other type, which MySQL already returns with the
  protocol type of its first argument.

A native MySQL 8.4.12 run of single-file SQL of a `Timestamp` `nullif` as
a row value, with a constant first, in `hour`, `minute`, `date_of`, `year`,
`month`, `day` and `date_trunc`, compared with a constant and with a field,
under WHERE, as a `min` and `max`, as a GROUP BY and an ORDER BY key, in
`coalesce` and nested, and of MySQL project SQL of a `Timestamp`
`nullif` as a row value, in `hour`, `minute`, `date_of`, `year`, `month`
and `day`, compared with a field, in `coalesce`, nested and with `None`
first, over values with fractional seconds at the end of a minute, an
hour, a day and a year, returns the values of the Pietto `nullif` in each
case, each such column a `DATETIME(6)`.

Compatibility: these outputs change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | single-file MySQL `nullif(a, b)` of `Timestamp` values | ``NULLIF(`a`, `b`)`` | ``CAST(CAST(NULLIF(`a`, `b`) AS CHAR) AS DATETIME(6))`` |
| SQL | MySQL project `nullif(a, b)` of `Timestamp` values | ``NULLIF(`s0`.`a`, `s0`.`b`)`` | ``CAST(CAST(NULLIF(`s0`.`a`, `s0`.`b`) AS CHAR) AS DATETIME(6))`` |
| MySQL column type | such a `nullif`, or a value computed from it such as its `min`, `max` or `coalesce` | `VARCHAR(26)` | `DATETIME(6)` |
| Values | `hour`, `minute`, `date_of`, `year`, `month`, `day` or `date_trunc` of a `Timestamp` `nullif`, or its comparison with a field, for a value with fractional seconds | computed from the value rounded to the second | computed from the value |
| Execution reader | the column of a MySQL project query that returns a `Timestamp` `nullif` | a `VARCHAR`, or `NULL` for `nullif(None, x)`, refused (`EXECUTION_METADATA`) | a `DATETIME`, accepted |
| Status | a MySQL project query with such a `nullif`, under a declared `resource_limits.sql_bytes` at least the length of its `0.2.2` SQL and below that of its new SQL | VERIFIED | BLOCKED PIE-B1007 `sql_byte_limit` |

No diagnostic code is added and no JSON shape changes.

### MySQL project `count` of a `Float` operation computes its argument

- Breaking: MySQL project SQL now writes the argument of each `count`
  of a `Float` operation in [E4B's cells](language.md#mysql-float-wider-cells)
  as `CASE WHEN TRUE THEN e END`, so the `count(-x)` of a nullable `Float`
  field that `0.2.2` emitted as ``COUNT((-`s0`.`x`))`` is now
  ``COUNT(CASE WHEN TRUE THEN (-`s0`.`x`) END)``. Its count is the same.
  The owner authorized this change of the public SQL as an item of its own
  (Phase82 M1-4, 2026-12-03).
- MySQL may count a row without computing an argument that it types
  non-nullable, as over the `DOUBLE NOT NULL` column of a `Float` field or
  one that a `Float | None` declaration describes, which the contract
  allows, where PostgreSQL computes the argument and fails the statement
  with SQLSTATE 22003 if it leaves binary64. MySQL types the `CASE`
  nullable and so computes the argument on every row it counts, whatever
  the column's nullability, and fails the same statements with error 1690
  (SQLSTATE 22003).
- MySQL project emission therefore opens the `count`s that `0.2.2`
  refused for that reason (PL.82) and their neighbours (owner, 2026-12-03):
  a `count` of any operation of E4B's cells, that is a `+`, `-` or `*` of a
  `DOUBLE` field and a `Float` literal or of two such fields, the `-` of
  such a field, or one level of nesting of these (`(x * 2.0) + 1.0`,
  `-(x * 2.0)`, `x * (w + 1.0)`), whether its value is nullable or not,
  ungrouped or beside GROUP BY keys that are fields (`n = count(x * 2.0)`,
  `n = count(-y)`, `group by g`, `n = count(x * w)`), alone or beside
  other such `count`s (`n = count(x * 2.0)`, `m = count(w + 1.0)`), and
  such a `count` under a WHERE that is one comparison, or its `not`, of a
  `Float` literal with an operation of a field and a literal or the `-` of
  a field (`where x * 2.0 > 1.0`, `n = count(x - w)`). Each `*` keeps E4's
  underflow guard inside the `CASE`, and the WHERE filters in its own CTE
  below the count. These programs were BLOCKED with PIE-B1003
  `float_literal_operands_required` (`unary_sign_requires_int_operand` at
  a sign) and now emit; PostgreSQL emitted them before and its SQL is
  unchanged. Under `bind_safe_literals` a literal inside the `count` stays
  inline, as on PostgreSQL, since an aggregate argument is a specialized
  position, so such a `count` with no WHERE emits the same SQL under both
  policies; a WHERE literal becomes a bind-safe `?`, which no E4B cell
  holds, so a `count` under a WHERE stays refused there.
- A native run of 49 such statements, 31 of them the neighbours, on
  PostgreSQL 18.6 and MySQL 8.4.12 over E4B's chain C table, created once
  with its nullable-declared `DOUBLE` columns `NOT NULL` and once nullable
  and holding NULLs, its non-null ones `NOT NULL` in both, on 16 seeds of
  finite, overflowing and underflowing arguments, inner and outer
  operations, and overflows on rows a WHERE keeps or drops, gave each
  database's result equal to a float8 oracle in all 784 cells, both
  failing with 22003 in the same 191; the same MySQL SQL without the
  `CASE` returned a count in 140 cells where PostgreSQL failed.
- Kept refused, with the blockers they have without this note: a `count`
  under any other WHERE, such as one over two fields (`where x + w > 0.0`)
  or a field (`where id > 1`), beside an aggregate other than such a
  `count` (`count()`, `max(y)`) or a `let`,
  ordered, under HAVING, of a `let` name, a `count_distinct` and a
  composition. R2 `save_recoverable` and `recover` refuse the new forms
  with PIE-R1004 (`detail` `PUBLIC_R2_UNQUALIFIED_FORM`), as every E4B
  form.

Compatibility: these outputs of `emit-sql --project` with a MySQL target
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | `count(-x)` of a nullable `Float` field in E4B's cell | `COUNT((-x))` | `COUNT(CASE WHEN TRUE THEN (-x) END)` |
| Status | a `count` above of a `+`, `-` or `*`, of a nesting or of a non-null value, or under such a WHERE | BLOCKED PIE-B1003 `float_literal_operands_required` (`unary_sign_requires_int_operand` at a sign) | VERIFIED, its argument under the `CASE` |
| Status | the `count(-x)` above, under a declared `resource_limits.sql_bytes` at least the length of its `0.2.2` SQL and below that of its new SQL | VERIFIED | BLOCKED PIE-B1003 `unary_sign_requires_int_operand`, one for each such `count` |
| JSON | the emission's `syntax` roles around such an argument | none | `aggregate_evaluate_open` (`CASE WHEN TRUE THEN `) and `aggregate_evaluate_close` (` END`) ([project JSON v2](spec/project-cli-json-v2.md)) |

No diagnostic code is added and no other JSON shape changes.

### A WHERE that fixes a key by a `Text` literal, a `Float` cast or `not (x != c)`, and a reader's own WHERE, leave a project's key

In an EXPLICIT_MODULES project, a query without a JOIN reads four more
forms of WHERE that fix a value:

- A grouped query also leaves out of its key a GROUP BY key that a
  top-level `and` conjunct of WHERE or HAVING fixes as `x == c` of a
  `Text` key `x` and a `Text` literal, such as `where name == "a"`: every
  target compares it by its bytes (`COLLATE "C"`, `utf8mb4_0900_bin`,
  `COLLATE BINARY`, and the DuckDB route's empty default collation, which
  its session reads back), so the rows it keeps hold one string, which
  any collation groups once.
- WHERE fixes an `Int` key `x` as `Float(x) == c` with `c` an `Int` or
  `Float` literal below 2**53 in magnitude, such as
  `where Float(grp) == 1.0`: each `Int` up to 2**53 is its own double and
  any larger one casts to 2**53 or beyond, so one `Int` at most casts to
  `c`.
- Each of these and `x == c` of an `Int` key may also be written
  `not (x != c)`, as `where not (grp != 1)`: both keep the same rows, for
  both are NULL where `x` is.
- A query without a JOIN, grouped or not, reads its own WHERE the same
  way: a field of its input that such a conjunct, or `x is None`, fixes
  leaves each key of the input that holds it, which keeps the rest of
  that key as a key. A unique key that may hold NULL, whose NULL rows may
  repeat, leaves out only a field fixed to a value, never one that
  `x is None` fixes, and a WHERE that leaves every field out of a key, as
  `where id == 2` over a source keyed by `id`, keeps at most one row,
  keyed by no column.

So these programs, which `0.2.2` accepted through the first two outputs
of `p` and an earlier step of this release refused (see "A grouped query
is keyed by its GROUP BY items"), check again: `m` below, also with
`where 1 == grp`, `where grp == -1`, `where k > 0 and grp == 2`,
`where not (grp != 1)`, `where Float(grp) == 2.0`, `let g = grp` with
`where g == 1`, `where name == "b"` over `p` grouped by `key` and
`name`, or `where amt is None` over `p` grouped by `key` and `amt`; and
`p` with `where name == "a"` or `where not (name != "a")` with
`group by key, name`, with `where Float(grp) == 1.0`, `-1.0`, `-0.0`,
`1.5` or `where Float(amt) == 5.0`, with `where not (grp != 1)`, or with
`having name == "a"`:

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source lhs: Row = postgres.table("lhs")

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    group by:
        key
        grp
    select:
        k = key
        j = key
        grp
        v = count()

query m:
    from p
    where grp == 1
    select:
        k
        j
        grp
        v

query result:
    from m
    let l = lhs
    inner join l on l.key == m.k and l.key == m.j
    group by m.k
    select:
        k = m.k
        c = count(l.id)
```

These forms also check the programs that `0.2.2` refused: the same
`result` as a LEFT JOIN, `result` reading `p` itself with FROM where `p`
fixes the key, a query over `lhs` that JOINs `m` or `p` on both names of
its key, and a JOIN onto a query whose own WHERE fixes every column of
its input's key, such as `from rhs where id == 2`, grouped or not, which
keeps at most one row. On MySQL a `Float` cast in the input of an
aggregate over a JOIN stays PIE-B1003, as before; the SQL of every query
that emitted before is unchanged. `Float(x) == c` from 2**53 on (two
`Int` values cast to 9007199254740992.0), `Float(x) >= c`,
`not (x == c)`, `not` of `and` or `or`, `x != c`, `x > c`,
`x == c or y == d`, `x is not None` and `f == c` of a `Float` key `f`,
as `0.0 == -0.0`, fix nothing: such a program that counts a
row twice stays PIE-S2333. HAVING still reads no cast and no `not`
(PIE-S2327).

The bound of `Float(x) == c` reads the value of `c`. Under the bind-safe
literal policy `c` is a slot, and `execute(values=...)` derives the fix
again from the bound value: from 2**53 in magnitude on, `x` is not fixed.
Where the executed query checks only because that fix proves that its
aggregate reads no row a JOIN repeats, as `result` above does with `m`'s
`where Float(grp) == 2.0`, binding such a value, as
`9007199254740992.0`, is PIE-R1004 `BINDING_INVALID` before any
connection (see [Execution](execution.md#values)). This refuses a
binding that `0.2.2` accepted: on PostgreSQL `0.2.2` compiled the
programs it accepted through the first two outputs of `p`, as `result`
above, and bound such a value, under which their count could read a row
twice; it refused the other programs. Every other binding binds as
before: such a value where no such proof reads the fix, as in a query
without an aggregate or the grouped query executed itself, and every
value below 2**53 in magnitude.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2333 | an aggregate over a JOIN whose `on` matches a key that one of these forms leaves, as above | ``Project relation semantic completion is unavailable: result (an aggregate may read rows repeated by JOIN l; match a unique key of m in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first)``; `0.2.2` checked the programs it accepted, as above | none: the query checks |
| PIE-S2333 | a refused aggregate over a JOIN onto a query that one of these forms now keys, as a reader of `from rhs where id == 2`, where matching a unique key of the other input would still prove it | ``; match unique keys of lhs and r in `on`, use `any(...)` ...`` | ``; match a unique key of lhs in `on`, use `any(...)` ...`` |
| PIE-R1004 | `execute(values=...)` of a bind-safe query, accepted only through a key that `Float(x) == c` leaves as above, that binds `c` to 2**53 or more in magnitude | in a program `0.2.2` accepted, as `result` above, the value bound on PostgreSQL, and the count could read a row twice; in the others none: the query did not check (PIE-S2333) | `BINDING_INVALID`, before any connection |

No PIE code or detail is added.

### A `having` over a repeated GROUP BY key emits SQL

In an EXPLICIT_MODULES project, a grouped query whose `having` reads an
output that selects a GROUP BY key that another output selects too, such
as `k` or `j` in `p` below, now emits SQL on PostgreSQL, MySQL, SQLite
and DuckDB, and so does each query that reads it, unless a blocker of
the target refuses the query, as it does without the repeated key (the
table below). The `having` reads that key's one result whichever name
it uses, as a single file does (`HAVING "grp" = "key"`):

```pietto
shape Row:
    id: Int
    key: Int | None
    grp: Int
    row_key = unique(id)

source rhs: Row = postgres.table("rhs")

query p:
    from rhs
    group by:
        key
        grp
    select:
        k = key
        j = key
        grp
        n = count()
    having grp == k
```

In `0.2.2` and earlier releases, on each target of their project mode
(SQLite's came in `0.2.2`), `check --project` passed such a project,
while `emit-sql --project` refused the query and each query that reads
it, and `compile_query` raised `CompileRejected` with the same
document. Other queries of the project were not affected. A query
that reads such a `p` over a JOIN and checks only through "A GROUP BY
key that WHERE or HAVING fixes leaves a grouped query's key", such as
`count(lhs.id)` over `inner join r on r.j == lhs.key` with
`where grp == 1` and `having k == 2` in `p`, was PIE-S2333 in `0.2.2`;
it now checks and emits SQL too. Executions of the new SQL on
PostgreSQL 18.6 and MySQL 8.4.12, in DuckDB and in SQLite return the
rows of the query's meaning.

| Output | Case | Before | After |
| --- | --- | --- | --- |
| `emit-sql --project`, `compile_query` on PostgreSQL, MySQL and SQLite | a grouped query whose `having` reads an output of a GROUP BY key that another output selects too, such as `having grp == k`, `having j == 1` or `having n > j` above, and each query that reads it | `INPUT_REJECTED` with `emission_selector` `Project planning roots are unavailable.` | `VERIFIED`, or the target's own blockers, such as MySQL's PIE-B1004 for a `sum` and SQLite's PIE-B1003 `sqlite_relation_shape_not_admitted` for a query that reads another query |
| `emit-sql --project`, `compile_query` on DuckDB | the same queries | the same | `VERIFIED` for a `having` that DuckDB admits, such as `having j == 1`; otherwise the target's own blockers, as without the repeated key, such as PIE-B1003 `duckdb_filter_not_admitted` for the comparison of two outputs in `having grp == k` and `duckdb_relation_shape_not_admitted` for a query that reads another query |

No PIE code or detail is added, `check` does not change, and SQL that
was emitted before does not change.

### Single-file MySQL `nullif` of `Date` values keeps its type

Incompatible change of the public MySQL SQL: single-file MySQL SQL now
writes a `nullif` of `Date` values as
``CAST(CAST(NULLIF(`a`, `b`) AS CHAR) AS DATE)``, where it wrote
``NULLIF(`a`, `b`)``, as it writes one of `Timestamp` values cast back to
a `DATETIME(6)`. MySQL types a `NULLIF` of two `DATE` values as a
`VARCHAR`, so the column of such a `nullif`, or of a value computed from
it such as its `max`, its `coalesce` or a GROUP BY or ORDER BY key of it,
was a `VARCHAR(10)`, and that of `nullif(None, d)` had MySQL's `NULL`
type, where `nullif(T, T)` is a `T`. In `year`, a comparison with a
field, `date_trunc("year", ...)`, `date_trunc("month", ...)` and
`add_months` of such a `nullif` MySQL read it as a number. It read a date
of the years 1 to 99, such as `0024-06-06`, as the number 240606 with a
two-digit year, so without a warning `year` gave 2024, the `date_trunc`s
and `add_months` gave dates of the year 2024, and `nullif(a, b) == a` was
false. It read a date of the years 100 to 999, such as `0999-12-31`, as
no date, so the `date_trunc`s and `add_months` were NULL, with warning
1292, and a CREATE TABLE AS of them failed. Its other values, such as its
`month`, its `day` and its comparison with a constant, were the same. The
text of the `NULLIF` is exact, so its cast back keeps the value and gives
the declared type.

- Breaking: each single-file MySQL statement with a `nullif` of `Date`
  values has new SQL, and its column, or the column of a value computed
  from it such as its `max` or `coalesce`, is a `DATE` where it was a
  `VARCHAR(10)`. The owner authorized this change of the public MySQL
  SQL as an item of its own.
- Fixed: `year`, `date_trunc`, `add_months` and a comparison with a field
  of a `Date` `nullif` read its exact value, also for a date of the years
  1 to 999.
- Unchanged: PostgreSQL SQL, and a MySQL project's refusal of a `nullif`
  of `Date` values (PIE-B1003 `scalar_call_signature_not_admitted`).

A native MySQL 8.4.12 run of single-file SQL of a `Date` `nullif` as a
row value, with a constant first and with `None` first, in `year`,
`month`, `day`, `date_trunc` by year, by month and by day and
`add_months`, compared with a constant and with a field, under WHERE, as
a `max`, as a GROUP BY and an ORDER BY key and in `coalesce`, over dates
from `0001-01-01` to `9999-12-31`, returns the values of the Pietto
`nullif` in each case, each such `Date` column a `DATE`; before, `year`,
the `date_trunc`s by year and by month, `add_months` and the comparisons
with a field were wrong for the dates of the years 1 to 99, and the
`date_trunc`s and `add_months` were NULL for those of the years 100 to
999.

Compatibility: these outputs of single-file `emit-sql --dialect mysql`
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | `nullif(a, b)` of `Date` values | ``NULLIF(`a`, `b`)`` | ``CAST(CAST(NULLIF(`a`, `b`) AS CHAR) AS DATE)`` |
| MySQL column type | such a `nullif`, or a value computed from it such as its `max` or `coalesce` | `VARCHAR(10)`, or `NULL` for `nullif(None, d)` | `DATE` |
| Values | `year`, `date_trunc` by year or month, `add_months` or a comparison with a field, of a `Date` `nullif` of a date of the years 1 to 99 | those of the date read with a two-digit year, such as 2024 for `year` of `0024-06-06` and false for `nullif(a, b) == a` | those of the date |
| Values | `date_trunc` by year or month, or `add_months`, of a `Date` `nullif` of a date of the years 100 to 999 | NULL, with warning 1292 | those of the date |

No diagnostic code is added and no JSON shape changes.

### Single-file MySQL `year` is a signed integer

Incompatible change of the public MySQL SQL: single-file MySQL SQL now
writes `year(x)` as ``CAST(YEAR(`x`) AS SIGNED)``, where it wrote
``YEAR(`x`)``, the spelling MySQL project SQL already has. MySQL types
`YEAR(x)` as its `YEAR` type, an unsigned year from 1901 to 2155, where
`year` gives an `Int`: the column of `year(x)`, or of its `max` or `min`,
a conditional of it or a GROUP BY or ORDER BY key of it, was such a
`YEAR` column, or an unsigned integer, and a CREATE TABLE AS of it failed
(error 1264) for a year outside 1901 to 2155, such as 1000 or 9999.
Arithmetic on it was unsigned, so `year(day) + 1` was an `INT UNSIGNED`
column and `year(day) - 3000` failed (error 1690, `BIGINT UNSIGNED value
is out of range`) where Pietto's value is negative. Each such column is
now a signed `BIGINT`, the type of an `Int` field, and
`year(day) - 3000` returns its value; the other values are the same.

- Breaking: each single-file MySQL statement that calls `year` has new
  SQL, and the column of `year(x)`, or of a value computed from it such
  as its `max`, `min`, a conditional of it, its `coalesce` or
  `year(x) + 1`, is a `BIGINT` where it was a `YEAR` or an unsigned
  integer, or, for its `coalesce` with an `Int`, a signed integer that a
  CREATE TABLE AS made an `INT`. The owner authorized this change of the
  public MySQL SQL as an item of its own.
- Fixed: a CREATE TABLE AS of a `year` outside 1901 to 2155 keeps the
  year, and arithmetic on `year` that gives a negative value, such as
  `year(day) - 3000`, returns it where MySQL refused it.
- Unchanged: PostgreSQL SQL; MySQL project SQL, which already writes
  `CAST(YEAR(x) AS SIGNED)`; and single-file MySQL `month`, `day`,
  `hour`, `minute` and `sign`, which MySQL returns as signed integers.

A native MySQL 8.4.12 run of single-file SQL of `year` of a `Timestamp`
and a `Date` field, of nullable fields, of a constant and a `--set`
value, of a `Timestamp` and a `Date` `nullif`, in `+ 1` and `- 3000`,
under WHERE, as a GROUP BY and an ORDER BY key, as a `max` and a `min`,
in `coalesce` and in a conditional, over years from 999 to 9999, returns
the values of the Pietto `year` in each case, each such column a signed
`BIGINT` that a CREATE TABLE AS keeps; before, 11 of these 14 statements
had a `YEAR` or unsigned column, 7 of them failed in a CREATE TABLE AS
(error 1264), and `year(day) - 3000` failed (error 1690).

Compatibility: these outputs of single-file `emit-sql --dialect mysql`
change:

| Output | Case | Before | After |
| --- | --- | --- | --- |
| SQL | `year(x)` | ``YEAR(`x`)`` | ``CAST(YEAR(`x`) AS SIGNED)`` |
| MySQL column type | `year(x)`, or a value computed from it such as its `max`, `min`, a conditional of it, its `coalesce` or `year(x) + 1` | `YEAR`, or an unsigned integer; for its `coalesce` with an `Int`, a signed integer that a CREATE TABLE AS makes an `INT` | `BIGINT` |
| CREATE TABLE AS | such a column holding a year outside 1901 to 2155 | error 1264 | the year |
| Values | arithmetic on `year(x)` that gives a negative value, such as `year(day) - 3000` | error 1690 | the value |

No diagnostic code is added and no JSON shape changes.

### A `Float` `==` an `Int` or `Decimal` key no longer matches the key

This is a correctness repair: as the
[compatibility policy](spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs)
asks, the release notes list it at the top (PL.134 (1)).

An `on` equality now matches a unique key only where its comparison keeps
the key side's distinctions: its two fields have the same type, one is an
`Int` and the other a `Decimal`, which PostgreSQL and MySQL compare
exactly, or one is a `Date` and the other a `Timestamp`, where a date
compares as its midnight. They compare a `Float` with an `Int` or a
`Decimal` in binary64, where from 2**53 on one `Float` equals two keys:
`9007199254740992.0` equals both `9007199254740992` and
`9007199254740993`. `0.2.2` read such an equality as a match of the key, so
a single file checked and emitted an aggregate over the `Float` side that
could read a row twice. With customers 2**53 and 2**53 + 1 in region `r`
and one order of `customer_ref` 2**53 and `amount` 10, the SQL that `0.2.2`
emits for `total_by_region` below returns `r | 2 | 20` on PostgreSQL 18.6,
where the answer is `r | 1 | 10`; the SQL it emits for the same program
over `mysql.table` sources returns the same on MySQL 8.4.12 over a
`customers` table with no index on `id`, and `r 1 10` where MySQL looks
`id` up in a PRIMARY KEY. An `Any` field may hold such a `Float`, so it
matches no key either, also against another `Any` field. Now each aggregate
is PIE-S2381, the refusal of an aggregate whose JOIN matches no key, and
`emit-sql` writes no SQL:

```pietto
shape Customer:
    id: Int
    region: Text
    customer_key = unique(id)

shape Order:
    id: Int
    customer_ref: Float
    amount: Int
    order_key = unique(id)

source customers: Customer = postgres.table("customers")

source orders: Order = postgres.table("orders")

query total_by_region:
    from orders
    inner join customers on orders.customer_ref == customers.id
    group by customers.region
    select:
        region = customers.region
        n = count(orders.id)
        total = sum(orders.amount)
```

- Breaking: a program whose aggregate was proved only by an `on` equality
  of a `Float` and an `Int` or `Decimal` key, either way round, or with an
  `Any` field on either side, also in the body of a relationship
  that the `on` or WHERE calls, and also where a LEFT JOIN's `on` matches
  the key of an earlier input, is refused. In a single file it is
  PIE-S2381 at `check` and `emit-sql`; it checked before and emitted SQL
  for PostgreSQL and MySQL, while the `emit-sql` of a `sqlite.table` file
  was PIE-B1000, as SQLite single-file SQL has no JOIN. In a project it is
  PIE-S2333 at `check --project`, which checked before;
  `explain --project`, whose relation column document was `ok` with exit
  0, fails with exit 1; and the `emit-sql --project` document, BLOCKED
  with exit 1 before and after, carries the PIE-S2333 diagnostic and no
  blocker in place of its blockers (PIE-B1003
  `comparison_type_pair_not_admitted` on PostgreSQL and MySQL). In a
  project this covers each key that a JOIN matches, a source's, a grouped
  or filtered query's, the key of a query that keeps at most one row, such
  as one ending in `limit 1`, and an earlier input's key that a LEFT JOIN's
  `on` matches.
- Unchanged: an equality of two fields of one type but `Any` (an alias as
  the type it names), of an `Int` and a `Decimal`, or of a
  `Date` and a `Timestamp` matches the key as before, and the SQL of every
  program that still checks is the same. No project SQL changes: project
  emission of a comparison of two types was BLOCKED before, and for a
  program that still checks it stays PIE-B1003
  `comparison_type_pair_not_admitted`. No example, golden fixture,
  documentation example or test program outside this repair's own
  regression rows changes outcome.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2381 | single-file `check` or `emit-sql` of an aggregate over a JOIN whose `on` matches a unique key only by a `Float` `==` an `Int` or `Decimal` key, or one with an `Any` field on either side, as `total_by_region` above | none: the query checks and emits for PostgreSQL and MySQL | ``An aggregate may read rows repeated by JOIN customers; match a unique key of customers in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first; two-level route: ...`` |
| PIE-S2333 | `check --project` of the same aggregate, of one over a JOIN onto a query that keeps at most one row matched only so, or of one over a LEFT JOIN whose `on` matches an earlier input's key only so | none: the query checks | ``Project relation semantic completion is unavailable: total_by_region (an aggregate may read rows repeated by JOIN customers; match a unique key of customers in `on`, ...)`` |
| PIE-S2333 | `explain --project` of such a project | none: `ok`, exit 0 | the same diagnostic, `ok` false, exit 1 |
| PIE-S2333 | `emit-sql --project` of such a query | BLOCKED with PIE-B1003 blockers and no diagnostic, exit 1 | BLOCKED with the same diagnostic and no blocker, exit 1 |

No PIE code or detail is added.

### The Python API contracts leave alpha

From `0.2.3`, three contracts that were alpha are frozen within `0.2.x`
and change only as the compatibility policy allows:

- [`pietto.compiler`](spec/python-compile-api-v1.md#status): its names
  `SqlEmission`, `compile_sql` and `compile_all_sql`, their signatures,
  `SqlEmission`'s fields `status` and `document`, its documents, equal to
  the project CLI JSON v2 emission documents, and its two exceptions,
  `TypeError` and `UnicodeEncodeError`. An executable batch,
  `compile_queries(...)`, is not part of it and may come later as a
  compatible addition.
- [`pietto.project-relation-columns.v1`](spec/project-relation-columns-v1.md),
  with nothing narrowed: its fields, the type kinds `type_alias` and
  `unknown` and the `module` field of an `enum` or `shape` type. A new
  member comes only in a parallel new version that a caller chooses.
- In [`pietto.execution`](execution.md): `compile_query`, `execute`,
  `load_bundle`, `export_bundle`, `CompiledQuery`, `QueryBundle`,
  `ResultBatch`, `ResultHandle`, `Outcome`, `Failure`, `ExecutionError`,
  `CompileRejected`, `RequestRejected`, `AttemptFailed`, `HandleMisuse`,
  `UnclosedHandleWarning`, `PostgresAccess`, `MySQLAccess`,
  `PostgresDeploymentPremise`, `MySQLDeploymentPremise` and
  `ExecutionLimits`, with the error classes and `PIE-R` codes; the
  [`detail` words](execution.md#errors) may still change. The width
  refusal, `PIE-R1004` `LIMIT`, covers only the PostgreSQL and MySQL routes.

The rest of `pietto.execution` stays alpha, each group under the change
clause that [Execution](execution.md) states. `DuckDBArrowInput` and
`SQLiteFileInput` stay alpha with the `duckdb_arrow` and `sqlite_file`
routes: a `0.2.x` release may change their route limits, `detail` words
and session settings, add a qualified release or build, and add optional
request inputs, while the route names, existing request fields and types,
error classes, `PIE-R` codes, `ResultBatch` and the result contract stay.
Their emission is frozen as the other targets' is: the `duckdb` and
`sqlite` dialect values, the `duckdb.arrow` and `sqlite.table` sources,
the contract targets, the admitted forms, the compile refusals with their
details and order, and the SQL
([DuckDB Arrow route](spec/duckdb-arrow-route-v1.md#status),
[SQLite project mode](spec/sqlite-project-v1.md#status)).
The saved-result, relay, job and R2 names stay alpha: a `0.2.x` release may
change the workspace and record format versions, limits, `detail` words and
the defaults of `budget_bytes`, `busy_seconds` and `sink_busy_seconds`,
while the existing names, the signatures apart from those defaults, error
classes, `PIE-R` codes, the meaning of R2 records and R2's statement time
stay: one UTC time per generation, read once by `save_recoverable` before
the first page and bound by every page of that attempt and of each later
`recover`.

A [bundle](execution.md#query-bundles) from other code is still refused
with `PIE-R1005`, and a saved job from other code with `PIE-R1009`
(today with the `detail` `JOB_COMPATIBILITY`) by every call but
`inspect_job`; that refusal, rather than a misreading, is what the contract
promises, provided every process that imported Pietto restarts after the
installed code changes. How the code identity is computed is now stated as
an implementation detail. There is no
migration, and no promise that a version's bundle or job loads on every
supported installation of it.

`pietto.semantic`, `pietto.ir`, `pietto.parser_api` and the modules
`pietto.semantic.model`, `pietto.ir.model` and `pietto.sql.model` are now
documented as internal. Within `0.2.x` these stay: `analyze` and `build_ir`
with the `script`, `model`, `ir` and `diagnostics` of their results, which
build the input of `pietto.sql.emit_postgres_sql` as
`build_ir(analyzed.script, analyzed.model)`; `parse_source` with its result's
`ast` and `diagnostics`; and `SqlArtifact`, `SqlArtifactKind` and
`SqlResult` through `pietto.sql`. No name, `__all__` or behaviour changes.

### The compatibility policy

The [compatibility policy](spec/compatibility-policy-v1.md) is a new
public contract, which holds from `0.2.3`, the freeze release. It states
what a later `0.2.x` release may change and what stays:

- An input may gain optional keys; an output gains a member only in a
  parallel schema version that a caller chooses.
- Diagnostic codes, severities, locations and the locked orders stay, and
  a code is never reused; the texts of diagnostics may change.
- The CLI's subcommands, options, option values, defaults, positional
  arguments, mutual exclusions, exit codes and `pietto X.Y.Z` form of
  `--version` stay; its help descriptions may change. A documented
  abbreviation such as `--fo` or `--proj`, and every abbreviation unique
  in `0.2.3`, keeps selecting its option: a new option never makes one
  ambiguous.
- The same source, target, option values and inputs give the same SQL
  bytes, except for a correctness or fail-open repair, listed at the top of
  its release notes and authorized item by item where it changes public
  SQL, and a security repair, also listed at the top of its release notes,
  where an embargo may delay the listing until disclosure. The default
  compile keeps the authored forms and orders that the page and the
  language reference state, such as `not in` never an ANTI JOIN, a
  correlated read never decorrelated, a condition never moved to WHERE
  and the authored JOIN order.
- The page names the public Python names and module boundary, the classes
  of the schema identifiers, the binding of bundles and saved jobs to the
  installed code, the accepted target releases, which are only added to,
  how an extra's pin may move, the alpha surfaces, the breaking releases,
  and the Rust stage's parity reference, which binds that stage only and
  promises no compatibility across versions before `1.0`.

No output changes.

### The header rule leaves the grammar

The grammar no longer has the retired header lines or their seven words.
`pietto`, `mode`, `dialect`, `encoding`, `loose`, `checked` and `strict`
are ordinary names now, so a type, enum or enum member, shape, source,
query, constant or `def` may take one of them, and so may a reference to
a type or relation, as in `type mode = Int`, `mode: Int = 1` or
`from mode`, which the grammar refused before. Fields, `let` names and
`def` parameters already could.

A header line at the start of a file is still refused with PIE-P1000 in
every command, check mode, project and dependency package, with the same
message and suggestion as before, and `pietto migrate` still deletes each
header line that has no effect and refuses `mode loose` or `mode strict`
with PIE-P1011, writing the same bytes.

A line that only looks like a header line is still PIE-P1000, and at the
start of a file its message now names its first word, as any other line's
that starts no declaration: `mode fast`, `mode` alone, `pietto x`,
`pietto 1 2`, `dialect mode`, `encoding strict`, `dialect None`,
`dialect null` and `encoding True` each get ``Unexpected 'mode'; expected
a declaration, end of file or end of line.`` with its own first word,
instead of an error at the value; `dialect = 1` also gets ``A top-level
constant names its type: `name: Type = literal`.``; and `Mode`, `Dialect`
and `PIETTO` no longer get ``Keywords are lowercase: write `mode`.`` Header
lines out of order, repeated, indented or after a declaration keep their
messages.

Without the header rule at its start, the grammar recovers differently
from a syntax error before the first declaration. Where the first line
that is not blank or a comment starts no declaration, a later line or
declaration with an error may now get its own PIE-P1000 where the rest of
the file was skipped before: three lines `foo` get three errors where they
got two, and a blank line, `foo`, a valid `shape` and then `baz` get two
where they got one. In a file without lines that look like header lines,
every error reported before is still reported. Those lines take part like
any other line: `mode fast` then `pietto x` gets one error where it got
two, as `foo bar` then `qux x` always did, and `mode` then
`dialect postgres` gets two where it got one, the second ``Unexpected
'dialect'``.

`pietto lsp` completion now offers these words from the open buffer as
identifiers, like any other name. `pietto.ast_nodes.Header` and the
`header` field of `Script`, internal names, are gone.

### `fmt` normalizes the spaces inside a line

`pietto fmt` now writes no space before `,`, `)` and `:`, after `(`,
around `.` and the `=` of a named type argument, or after a unary `+` or
`-` or the `@` of an annotation; one space after `,` and `:` before
another token on the line other than `)`; one space on each side of
`==`, `!=`, `<=`, `>=`, `<`, `>`, any other `=`, `->`, `|`, `*`, `/`,
`%` and a binary `+` or `-`; and one space for any other gap that holds
spaces or tabs.

A named type argument is written as a keyword argument is in Python:
`Decimal(9, scale=2)` stays as it is, and `Text(max = 255)` becomes
`Text(max=255)`. The gap between two `-` signs, or between a unary sign
and the sign after it, becomes one space if it holds spaces or tabs and
stays empty if it holds none, so `a - -b`, `+ +x` and `- +x` stay as
they are and never become `a --b`, `++x` or `-+x`, and `a--b`, which
becomes `a --b`, keeps its PIE-P1009 warning.

A blank line written under the comment lines that open a file, such as a
license, now stays, one at most, instead of that comment joining the
first declaration.

The formatting edit of `pietto lsp` (alpha) changes the same way, since it
gives the bytes that `pietto fmt` prints.

- Breaking: `pietto fmt --check` and `pietto fmt --check --project` may
  report a file that the last release accepted as formatted, such as one with
  `def f(x:Int)`, `a+b` or `Text(max = 255)`. Run `pietto fmt --write` (or
  `pietto fmt --write --project ROOT`) once after upgrading.
- Unchanged: the program stays the same, so `check` reports the same
  diagnostics apart from their positions and `emit-sql` writes the same
  SQL.

### What freezes in diagnostics and `pietto lsp`

From this release, each diagnostic code, its severity in each check mode
and context and the rule that places its location are frozen, and so are
the orders of several diagnostics that the [diagnostics
reference](spec/diagnostics.md#order-of-diagnostics) lists; it also names
the orders that are not promised, such as that of different relations'
errors in a project check. Message and hint texts and suggestions may change
in any `0.2.x` release, and a code is never reused for another meaning, so
the retired PIE-S2316 and PIE-S2322 are not reused either. The PIE-R codes
of `pietto.execution` freeze with its error classes: `RequestRejected`,
which also carries the PIE-R2xxx refusals of the checks that `execute()`
runs itself, `AttemptFailed` and `HandleMisuse`; the PIE-R1004 refusal of a
result wider than one batch (`LIMIT`) stays on the PostgreSQL and MySQL
routes only.

The protocol of `pietto lsp` is frozen: the command, the JSON-RPC framing,
the lifecycle, initialization and project roots, full-document
synchronization, UTF-16 positions, documents and their freshness, how
compiler diagnostics are published, and its resource and trust boundaries
([stability](spec/lsp-diagnostics-v1.md#stability)). Its editor features
stay alpha: hover, go-to-definition, document and workspace symbols, links
on import paths, completion and formatting of the open buffer, with partial
project analysis and the five editor-only messages. A `0.2.x` release may
change the capabilities that `initialize` advertises for them, what
completion offers, the text of a hover, the details of a symbol, which
diagnostics partial analysis publishes and the text of an editor-only
message; formatting always gives what `pietto fmt` prints.

`pietto.cli.main(argv: Sequence[str] | None = None) -> int`, which runs the
`pietto` command and which the VS Code extension calls to start the server,
is a documented entry point. The extension's language sync script gets a
tool contract that holds only within `0.2.x`: it names the lexer, parser,
indentation and `parse_source` names and the files that the script reads,
and `0.3.0` retires it
([editor support](editor-lsp.md#the-pietto-extension-for-vs-code)).

- This change is to documentation only: it changes no output, diagnostic
  or message of `pietto lsp`, and no code is added or removed.

### `round` of a name that is no field reports that name's error alone

`round` of a value whose type is unknown because it reads a name that is
no field, directly or in an aggregate, or because it is a `let` name whose
binding has an error of its own, outside an aggregate's argument, now
reports that error alone, in single files, projects of schema version 1
and 2 and `pietto lsp`, without the bare PIE-S2104 `Invalid arguments for
function round` at the call. For example, `select cut = round(nosuch, 2)`
over a row without `nosuch` reported PIE-S2104 `Invalid arguments for
function round` at `round`, then PIE-S2102 `Unknown field: nosuch` at
`nosuch`; it now reports the PIE-S2102 alone.

- Unchanged: a value of unknown type without an error of its own, such as
  a field of a source without a shape, `None` or a `let` bound to `None`,
  keeps `Invalid arguments for function round`, which is the only refusal
  there. So does a value with another error of its own, such as
  `round(lower(1), 2)`; a `let` with an error in an aggregate's argument,
  such as `sum(round(bad, 2))`, also with a `window`; and, in a schema
  version 2 project, an aggregate of a `let` with an error, such as
  `round(sum(bad), 2)`, or a `scalar` read of no column, such as
  `round(scalar t.nosuch, 2)`. No program that checked before is refused
  now, and the other diagnostics keep their text and order.

Changed diagnostics (programs refused before):

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2104 | `round(nosuch, 2)`, `round(nosuch)`, `round(nosuch + 1, 2)` or `round(values.nosuch, 2)`, also in `where` | the bare PIE-S2104 at the call beside PIE-S2102 | PIE-S2102 alone |
| PIE-S2104 | `round(sum(nosuch), 2)` or `round(avg(nosuch))`, with or without GROUP BY | the bare PIE-S2104 at the call beside PIE-S2102 | PIE-S2102 alone |
| PIE-S2104 | `round(bad, 2)` after `let bad = nosuch + 1`, outside an aggregate's argument | the bare PIE-S2104 at the call beside the `let`'s error | the `let`'s error alone |

No diagnostic code is added and no JSON shape changes.

### `pietto.interop` and the result format are frozen

From `0.2.3` the contract of `pietto.interop` is frozen within `0.2.x`: its
six functions and what each returns, what each admits, the order of its
errors and its five `interop-*` extras with their pins
([Python interoperability](interop.md)). A pin moves only after the cells
that it covers are requalified, with the move in the release notes' upgrade
section, and a function added later may raise a `ValueError` for a value
after the order that the six keep. The guide and the module are no longer
marked alpha. The Arrow result format of `pietto.execution` is frozen the
same way, a collected field's `list<item: struct<...> not null>` included
([Results](execution.md#results)).

These stay unsupported, each now stated where its form is documented, with
the code or detail that refuses it:

- a field nested beyond one level, in each `pietto.interop` function that
  reads it (a `ValueError` whose fix is `leave it out of the query`); no
  Pietto query makes one, since collecting a collected field is PIE-S2803;
- a collection on MySQL (PIE-B1003 `collect_not_admitted_on_target` and
  `unnest_not_admitted_on_target`), on DuckDB and SQLite (PIE-B1003
  `duckdb_relation_shape_not_admitted` with `duckdb_projection_not_admitted`,
  and `sqlite_relation_shape_not_admitted`), on `postgres_adbc` (PIE-R1003
  `COLLECTION_ROUTE`), in R2's `save_recoverable` and `recover` (PIE-R1004
  `PUBLIC_R2_COLLECTION`) and in `relay_live` (PIE-R1004 `COLLECTION_ENTRY`)
  ([Bounded Collect and Unnest](execution.md#bounded-collect-and-unnest));
- ROLLUP, CUBE and GROUPING SETS (PIE-P1000), a fan-out that Pietto would
  repair itself (PIE-S2381 in a single file, PIE-S2333 with its cause in a
  project) and a public aggregate state (an aggregate in another is
  PIE-S2311) ([Aggregates and grouping](language.md#aggregates-and-grouping));
- project `matches(...)`, `Decimal` division and `avg`, and `round` of a
  `Float` with digits, on each target with its code
  ([emission rules](project-package.md#emission-rules)).

The [`Float` law](language.md#float-values) now states its PostgreSQL
side as the `Int` law does: whether and when PostgreSQL fails a statement
over an out-of-range value that the plan may leave uncomputed depends on the
plan, and no wrong value is returned. The language reference also states
that Nullability v1 and the exact numeric rules freeze with `0.2.3`.

The project guide no longer says that `check --project` accepts every
`Decimal` division: a SELECT item that reads a `Decimal` quotient fails it
with the bare PIE-S2333.

No behavior, SQL, diagnostic or JSON output changes.

### The support matrix

A new page, the [support matrix](spec/support-matrix-v1.md), states for
each platform, interpreter, target and surface whether Pietto supports it:
qualified, compile-only, alpha, not verified or unsupported, with the
receipt that each claim rests on and the release that carries it. It lists
the accepted target releases, PostgreSQL 18.6, MySQL 8.4.12, DuckDB 2.0.1
and the SQLite 3.53.1 build, the pins and receipts of each execution route,
the TLS profiles of the PostgreSQL and MySQL routes, and each refused
form with its code or detail and the page that documents it. It is the
authority for support claims; the [capability page](capabilities.md)
stays a hand-kept snapshot, of which the `check`, refused and BLOCKED cells
that the matrix relies on hold as they stand at `0.2.3`. The page changes no
behaviour, code, detail or output.

### The notes before the freeze are archived

The notes of the releases `0.1.2` to `0.2.2` moved, unchanged and with
every heading and anchor, into the
[archive of the release notes](release-notes-archive.md); these notes
start with this release, and the documentation's links to an anchor of an
earlier release's notes point to the archive. No behaviour, code,
diagnostic or output changes.

### Known limitations of 0.2.3

- **MySQL beyond the cadence.** MySQL support trails PostgreSQL. A MySQL
  project `sum` of an `Int` outside the forms of the MySQL catch-up's
  families, and MySQL project `Float` arithmetic and signs outside E4's
  and E4B's cells, have no target: they are BLOCKED with the codes that
  the [support matrix](spec/support-matrix-v1.md#refusals) lists. A MySQL
  project `count` of an E4B operation stays refused under a WHERE other
  than one comparison, or its `not`, of a `Float` literal with an
  operation of a field and a literal or the `-` of a field; beside an
  aggregate other than such a `count`, or beside a `let`; ordered, under
  HAVING, of a `let` name, as a `count_distinct` or in a composition; and
  with a WHERE under `bind_safe_literals`. R2 `save_recoverable` and
  `recover` refuse every E4B form with PIE-R1004.
- **MySQL enum values.** On MySQL a key computed from enum values, such as
  `nullif(status, old_status)`, `coalesce(old_status, status)` or a
  conditional of them, sorts by label text, also in a window's
  `order by`, where an enum field sorts by its declaration order as on
  PostgreSQL; and a comparison of enum values with `<`, `<=`, `>` or `>=`
  compares label text on MySQL, where PostgreSQL compares declaration
  order. Both are to be designed after the freeze
  ([sources and relations](language.md#sources-and-relations)).
- **Key choices.** A grouped query keeps its other choices of keys while
  they number at most 16, a grouping keeps them while those of its groups
  and its input's keys number at most 64, and a JOIN pairs the keys of its
  inputs while the pairs number at most 64. Past these bounds a project
  keeps fewer keys, so an aggregate over a JOIN whose rows do not repeat
  may still be refused with PIE-S2333. See
  [fixed keys](#a-group-by-key-that-where-or-having-fixes-leaves-a-grouped-querys-key).
- **Platforms.** Execution routes, saved results, jobs and extras are
  claimed on Linux x86-64 only, each on the interpreters and builds that
  the [support matrix](spec/support-matrix-v1.md) names; Windows is
  compile-only, and macOS and Linux aarch64 are not verified.
- The [known limitations of 0.2.2](release-notes-archive.md#known-limitations-of-022)
  that the subsections above do not change still hold, MySQL's refused
  forms, the project diagnostic order and the scope of the
  [DuckDB local path](capabilities.md#duckdb-local-path) among them.
