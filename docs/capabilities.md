# Capabilities by mode and target

This guide describes the **Pietto 0.2.10 candidate**. For Pietto 0.2.9,
use the [guide at that release](https://github.com/MianliWang/pietto/blob/v0.2.9/docs/capabilities.md).
For the builds, interpreters and execution routes covered by tests, use the
[support matrix](spec/support-matrix-v1.md). The [language reference](language.md)
and each target's contract give the full rules. These tables describe
examples. Combining two supported forms can require additional evidence.

The four targets in the main tables are PostgreSQL, MySQL, SQLite and
DuckDB. [Offline warehouse SQL](#offline-warehouse-sql) has separate rules
for Snowflake, BigQuery, Trino and Redshift.

## Choose an entry point

| Task | Command | Scope |
| --- | --- | --- |
| Check Pietto source | `check FILE` or `check --project ROOT` | Checks the file or project before target SQL generation. |
| Move a source to this release | [`migrate --since RELEASE`](language.md#keeping-an-older-meaning) | Rewrites affected sums in one file and flags MySQL enum orderings and UUID comparisons for review. `--list` lists affected expressions in files or a project. |
| Inspect a checked file | [`explain FILE --format json`](spec/semantic-metadata-artifact-v1.md) | Inspect written JOINs, local tables and recursive walks. Use [`explain --lineage`](spec/lineage-v1.md) to trace columns to their sources. |
| Generate query SQL for one file | `emit-sql FILE --dialect DIALECT` | [PostgreSQL and MySQL](#postgresql-and-mysql), [SQLite](#sqlite-single-files) or an [offline warehouse](#offline-warehouse-sql). DuckDB requires a project. |
| Generate data rule SQL for one file | [`emit-sql FILE --dialect DIALECT --kind check`](language.md#the-sql-of-data-rules) | PostgreSQL, MySQL or SQLite. Counts and selects the rows that violate each rule. `--name QUERY` selects [those that a query relies on](language.md#the-rules-that-a-query-relies-on). |
| Generate data rule SQL for a project | [`emit-sql --project ROOT --all --kind check`](language.md#data-rules-of-a-project) | All four targets with a matching emission contract. Tests each field against the contract's domain too. With `--name QUERY`, those that a query relies on. |
| Run a project's data rules | [`compile_checks` and `check`](execution.md#data-checks) | All five routes of [Execution](execution.md). Counts the violations of each rule in one read-only attempt and, with `samples`, returns some of the violating rows. |
| Generate project SQL | [`emit-sql --project ROOT`](project-package.md#project-sql-emission) | Supply a matching contract. The [Python compile API](spec/python-compile-api-v1.md) gives the same documents. Warehouse emission requires explicit modules. |
| Compile repeatedly | [`emit-sql --project ROOT --format json --session`](spec/project-cli-json-v2.md#project-emission-sessions) or [`ProjectSession`](spec/python-compile-api-v1.md#incremental-parsing) | Reopen the inputs on each call and [reuse syntax, analysis and verified plans](#compile-again-after-an-edit) in memory. |
| Generate project SQL without a query | [`emit-sql --project ROOT --request FILE`](spec/request-v1.md) | A JSON document selects dimensions and measures of one model. The [measure plan](#can-i-add-the-groups) explains which outputs can be added. Warehouse targets admit a subset. |
| Check one query against a contract | [`capabilities --project ROOT`](spec/capability-report-v1.md) | All eight dialects in explicit-module projects (`schema_version = 2`). |
| Review a change | [`emit-change`](spec/cli-json-v1.md#emit-change) | One named change in one file, or in a module of a project with `schema_version = 1` or `2`. All four dialects, including DuckDB for a single file. |
| List models | [`describe`](spec/semantic-catalog-v1.md) | The models of one file or project, with their proofs, types and grains. No dialect. |
| Run a project query | [`compile_query` and `execute`](execution.md) | PostgreSQL or MySQL connections, [DuckDB over Arrow](#duckdb-local-path), or [SQLite over a checked file](#sqlite-projects). |

Each physical source specifies its database family. For the four targets
in the main tables, a single file rejects a different family's source at
emission with PIE-B1000. A `duckdb.arrow`
source in a single file fails checking with PIE-S2306. Project emission
reports PIE-B1001 `source_family_mismatch` for a source of another
family. A contract for the wrong dialect gives `emission_contract_schema`.
For signed BIGINT, NUMERIC, precision, scale and overflow, see
[choosing numeric types](numeric-types.md).

On all four targets, a calculation that only the branches of a conditional
read can skip rows that take another branch. See [conditional reads](language.md#conditional-reads)
for row `let` values, queries read by `from` and the limits on repeating a test.

### Compile again after an edit

A session reparses edited modules and rechecks the current contract and
package pins. For a named schema 2 query or table, a change to a private
projection in the same module or an import can leave the selected plan
valid. For example, changing the threshold of an integer filter can
qualify when all readers of that table are unselected direct projections
in the same module. Selecting a reader later picks up the new filter.
A path to the selected query or an export requires a full check.

Within the [session limits](spec/python-compile-api-v1.md#incremental-parsing),
the session can keep two alternating model requests and reuse their
analyses. All selections share a budget of up to eight verified plans.
CLI arguments stay fixed, so edit the file named by `--request` between
calls. Each response uses the current source locations. The session
stores neither emitted SQL nor query results.

### Can I add the groups?

Use [`measures.rollups`](spec/project-cli-json-v2.md#adding-groups-in-a-model-request)
for a selected model measure. A `sum` decision requires an exact sum or
count and disjoint inputs. Include every group exactly once. A page or
`having` filter can omit groups. For `recompute`, request the measure at
the desired grain. An expression written in the request itself has no
such decision.

For example, [grouping orders by shipping mode](models.md#can-i-add-the-groups)
can put the same order in two groups while each line belongs to one.
Each component identifies its contribution, its role in a ratio, its
scope and its overlap keys. A contribution with `additive: true` alone
cannot justify adding ratios, global totals or `Float` sums.

### Compare the same file in two modes

The first two commands below take each [example project's](../examples/README.md)
query module as a standalone file.
Use `--format json` to see the error codes and pass the listed
`--dialect` to each `emit-sql` command.
The project columns use the example's query and contract, first with
preserved literals, then with `--literal-policy bind-safe`. Each cell
starts with the exit code. These results apply to the named queries.

| Query | Dialect | `check FILE` | `emit-sql FILE` | `emit-sql --project` | Project with `bind-safe` |
| --- | --- | --- | --- | --- | --- |
| `order_totals` | `postgres` | 0 OK | 0 OK | 0 VERIFIED | 0 VERIFIED |
| `m03` | `postgres` | 1 PIE-S2708 + PIE-S2301 + … | 1 PIE-S2708 + PIE-S2301 + … | 0 VERIFIED | 0 VERIFIED |
| `balances` | `mysql` | 0 OK | 0 OK | 0 VERIFIED | 0 VERIFIED |
| `first_events` | `mysql` | 0 OK | 0 OK | 0 VERIFIED | 0 VERIFIED |
| `wait_summary` | `duckdb` | 1 PIE-S2306 | 2 `unsupported_dialect` | 0 VERIFIED | 1 PIE-B1003 |
| `event_calendar` | `sqlite` | 0 OK | 0 OK | 0 VERIFIED | 1 PIE-B1003 |
| `grouped` | `bigquery` | 0 OK | 0 OK | 0 VERIFIED | 1 PIE-B1003 |

For `first_events` the project commands include [`--index-advice`](spec/index-advice-v1.md).
The [order reports](models.md) import their models. Outside the project,
`PIE-S2708` says that the import needs project mode, then `PIE-S2301`
reports the missing relation. The ellipsis stands for further diagnostics
from checking the module without its imports.

DuckDB requires project mode for query SQL. DuckDB, SQLite and BigQuery
refuse `bind-safe` with `literal_policy_not_admitted`.
Use [declared query parameters](execution.md#parameters) for values
that change between runs. The PostgreSQL and MySQL examples have no
replaceable literals, so even with `bind-safe` their slot lists are empty.

### Check a query against its target

From the [repository root](../examples/README.md#get-the-files), try the [MySQL example](../examples/projects/mysql/main.pietto).

```bash
pietto capabilities --project examples/projects/mysql --module main.pietto \
  --kind query --name balances --dialect mysql --emission-contract contract.json
```

The [JSON report](spec/capability-report-v1.md) gives `check.ok` and
`sql_emission.status` separately. The running balance checks and emits
VERIFIED SQL. To try a self-join, copy the example project and append this
query to its `main.pietto`. Point `--project` to the copy and use
`--name pairs`.

```text
query pairs:
    from entries
    let r = entries
    full join r on entries.seq == r.seq
    select:
        first_seq = entries.seq
        second_seq = r.seq
```

The equality join also emits VERIFIED SQL. Replace `==` with `<` and
`check.ok` stays true, but MySQL emission is BLOCKED with PIE-B1003
`full_join_not_admitted` (exit 1). The command uses preserved
literals and no rewrites. Execution and result reading remain `unknown`
even for a VERIFIED result. The report does not connect to the database.

### Inspect JOINs and local relations

In a single file, [`explain`](spec/semantic-metadata-artifact-v1.md#joined-relations)
lists the inputs of a written JOIN in order. Each field read identifies
its input, so the two sides of the `pairs` self-join above stay distinct.
For `pairs`, input 0 is `entries`, input 1 is `r` and the FULL JOIN's
`null_extends` is `[0, 1]`. Both output fields are nullable. The JOIN
records also show the condition's field reads and the time field of an
ASOF match. A `where any(...)` or `where not any(...)` before a later
JOIN appears at its own step.

Closed SELECT relation lets and recursive lets can appear together.
Find local tables by owner and name in
[`metadata.locals`](spec/semantic-metadata-artifact-v1.md#local-relations)
and walks in [`metadata.walks`](language.md#checking-and-inspecting-a-walk).
Plain file `explain` still refuses explicit VALUES and set operations.
Implicit model JOINs, `total(...)` and grouping sets still give PIE-I1000.

### Changes and recursive relations

- A [change block](language.md#change-blocks) can create, alter or drop a
  table and insert, update or delete rows. Use `emit-change FILE --name NAME
  --dialect DIALECT` or replace FILE with `--project ROOT --module PATH`.
  The [report](spec/cli-json-v1.md#emit-change) includes literal values,
  external table names and review warnings. A successful report still has
  `catalog: not_read`, `binding: unknown` on each statement and
  `execution: not_run`. Check the actual schema and the rows a predicate
  can affect before using the SQL. No Pietto command applies a change.
  A checked file containing only changes has no query SQL to emit.
  `emit-sql` can exit 0 with empty text or an empty JSON `artifacts` list.
- A [check block](language.md#data-rules) declares a data rule in a single
  file or a project module. `check` and `check --project` check it in both
  modes, for every target, and every other command that checks the file or
  project refuses an invalid one as `check` does. `emit-sql FILE --kind check`
  writes the [SQL](language.md#the-sql-of-data-rules) that counts and selects
  the violations of each check of a single file, and of each not-null, key,
  type, enum and shape rule that its sources imply, for PostgreSQL, MySQL and
  SQLite. `emit-sql --project ROOT --kind check` does so for a
  [project](language.md#data-rules-of-a-project) on DuckDB too, and tests each
  field against its emission contract's domain. The target's project SQL
  limits apply to rules that require query compilation. Use the Python
  [data checks](execution.md#data-checks) to run them. A file containing
  only checks has no query SQL to emit.

For a [literal graph](../examples/queries/reachable.pietto) or a
[walk over tables](language.md#vertices-from-tables), use a PostgreSQL,
MySQL or SQLite file or an explicit-module project on any of the four
targets. Vertices have one to four `Int` or `Text` components, each
optionally nullable. Text must match exactly. A NULL prevents an edge
match. Table walks read direct fields from one seed source and one edge
source, which can be the same table.

| [Recursive form](language.md#paths-and-distances) | Result | Literal graph | Tables |
| --- | --- | --- | --- |
| `recursive union distinct` | Each reachable vertex once | No limit clause | No limit clause |
| `recursive union distinct as distances` | Minimum distance from any seed to every reachable vertex | No limit clause | No limit clause |
| `recursive union all limit N` | All visits including repeats, with depth | 0–256 | 0–12 |
| `recursive union all limit N as paths` | Each visit with the sequence of vertices | 0–12 | 0–12 |
| `recursive union all limit N as distances` | Minimum depth per vertex reached within N edges | 0–256 | 0–12 |

The compiler expands at most 1,000 rows per literal graph. For shortest
distances over tables, the SQL counts the reached vertices in the same
statement to bound the search. Where a cycle is reachable, [the time can
grow with the square of that number](language.md#walk-costs). Database
resource limits still apply, including MySQL's `cte_max_recursion_depth`.
With [`bind-safe`](execution.md#values), PostgreSQL and MySQL projects keep
generated walk depths and filters in the SQL. Check the current slots before
supplying replacement values.

### Packages, rewrites and exports

| Task | Boundary |
| --- | --- |
| [Fetch pinned dependencies](project-package.md#fetching-dependencies) | `pietto fetch` places absent dependencies of a schema 4 package-root project from local streams or HTTPS. Only `--sources` consults manifest locations. HTTPS needs `--ca-file`. Review locations before use. Each dependency has a pin in its manifest. |
| [Pack and re-pin packages](project-package.md#re-pinning-edited-packages) | `pietto package pack` writes the stream of one package directory and prints its pin. `pietto package repin` writes the new pins of the edited packages that you name into every manifest above them and keeps them only if the project checks. [`pietto package update`](project-package.md#updating-a-dependency) replaces one dependency by another version from its stream, on Linux and macOS, places the packages that this version newly declares, and reports what that changes: exports, contract entries and the readers of each changed field. |
| [Restrict groups and windows](language.md#computes-only-what-the-result-needs) | In PostgreSQL and MySQL files and projects, the default rules can restrict groups or partitions to keys a reader needs. MySQL requires a declared index or unique key on the grouped column for this restriction by a joined table. A left join can use a filter shared by all aggregates over the joined rows. A `Float` sum or a potentially failing expression can prevent these changes. In a single file a test [stays with its own column](language.md#a-test-stays-with-its-column) where two equal columns can have different types in the database. A PostgreSQL file restricts no groups or windows by the `Text` or `Timestamp` key of another table, and no window with a `Text` key by the window's own rows. Compare with `--rewrite-rules off`. |
| [Filter PostgreSQL groups by integer keys](language.md#computes-only-what-the-result-needs) | In files and projects with one inner equality join, rule K can copy a list of 2–8 literal integers from a filter on the partner's unique join key into a table before grouping. A filter on 1–2 values of another unique integer field can restrict the groups by matching join keys, even if those repeat. The original join and filter remain. |
| [Review indexes and MySQL statistics](spec/index-advice-v1.md#where-the-options-apply) | `--index-advice` adds JSON advice for one named PostgreSQL or MySQL project query or table. Only MySQL accepts inline `--statistics` with preserved literals and rewrite rules v2. Estimates can choose among verified plans. They cannot establish a key or authorize execution. |
| [One read of a relation beside its own total](language.md#one-read-of-a-relation-beside-its-own-total) | Single files and projects on MySQL, by default: a relation that is joined with its own total, or with its own row one key before, is read once, by a window. A statement that adds up Floats over its rows stays as authored. `--rewrite-rules off` writes the statement as authored. |
| [Use rewrite rules v1](language.md#rewrite-rules) | Only PostgreSQL projects accept `--rewrite-rules v1`. This option covers guarded NOT EXISTS reads and removal of redundant DISTINCT after proof. |
| [Export Cube YAML](spec/cube-export-v1.md) | `export-cube` writes PostgreSQL cubes to stdout. [Models](spec/cube-export-v1.md#models) add keys, joins, dimensions, measures and views named after the models. A view needs a resolvable starting cube. The export lists each ambiguous path and explains every omission. If the ambiguous path entries exceed 64 MiB, the command writes no YAML. Map every source field in declaration order, even with `--kind source`. Use `--time-dimensions` for calendar grouping and `--lineage` to record the source fields each public dimension or measure reads and the declared rules its query relies on. |
| [Export dbt models](spec/dbt-export-v1.md) | `export-dbt` writes selected VERIFIED PostgreSQL tables and queries to a new package directory. For a model it adds [MetricFlow semantic models, metrics and a day spine](spec/dbt-export-v1.md#semantic-models) and lists omissions with their reasons. Add `--model-checks` for dependencies and column tests, `--data-tests` for tests of the source tables by their [data rules](language.md#data-rules) and the declared checks, and `--lineage` to record the source fields each column reads and the declared rules each model relies on. Run dbt separately. |
| [Export a fixed report](models.md#export-one-report-at-its-original-grain) | Pass `--request FILE` or [`--module MODULE --name MODEL --fixed-member MEMBER`](spec/request-v1.md#generate-a-report-for-one-member) to `export-dbt` or `export-cube` for PostgreSQL. Choose a measure, declared dimension, named strict key or path. A dimension report keeps the model key beside each value, even when the value is NULL. Metadata preserves the grain, column types and measure plan. dbt writes one SQL model. Cube exposes outputs as dimensions. Request the report again to change its grain. |
| [Export a fixed SQLite report to Cube](spec/cube-export-v1.md#sqlite-reports) | Use `export-cube --dialect sqlite` with either fixed report selector. Cube displays integers, decimal text, dates and text as string dimensions, with lexical sorting. Final ordering, limits, `--time-dimensions` and reserved template characters are refused. Ordinary Cube exports and all dbt exports require PostgreSQL. |
| [Draft and check contracts offline](spec/contract-snapshot-v1.md) | `pietto contract snapshot-query` prints a read-only catalog query that you run with your own client; `pietto contract draft` drafts an emission contract from its result, or from a schema dump, dbt artifacts or an Arrow or Parquet file, listing each promise for review, and `pietto contract check` reports drift. Pietto never connects. |
| [Import existing SQL](import.md) | `pietto import scan` lists SQL files. `import convert` converts one [supported SELECT](import.md#see-what-converts) to a project on the same target, or a [T-SQL report](import.md#convert-a-sql-server-report) to a new project on the target that `--target` names. Use `--from` for keys, `--project` for a [new module](import.md#add-a-report-to-a-project) or `--draft` to mark gaps. [`import dbt`](import.md#convert-a-dbt-project) reads built artifacts and converts models, references and tests. |
| [Review imported reports](import.md#choose-which-rows-survive-a-tie) | Both converters can sort an ordinary grouped report without DISTINCT by an aggregate outside its SELECT list. Where ties can affect a LIMIT, PIE-S2389 can suggest column positions. The author chooses the order. Use `import compare-contracts` for contracts and [`import compare-results`](import.md#compare-two-results) for saved rows. Comparison is exact by default. Check `quotient_places` for possible rounding differences. Neither command runs the query. |
| [Review legacy SQL](../tools/pietto-review/README.md) | Separately built Linux tools review scripts, plans and approvals, and include a local MCP server. |

### Reading the tables

- **yes** means that the example checks and emits SQL. A project with
  the required contract produces a VERIFIED artifact.
- **check CODE** means checking failed before emission.
- **refused CODE** means the single file checks but emission fails.
- **BLOCKED CODE** gives a project emission blocker after checking succeeds.

## PostgreSQL and MySQL

The project columns describe explicit-module projects. For the root
package and dependency boundaries see [package roots](#package-roots).
Target-specific spelling and result differences are listed in
[feature support by target](language.md#feature-support-by-target).

The [execution routes](execution.md) read views as well as tables. On PostgreSQL they read
materialized views, and [views](execution.md#postgresql-views) whose functions, operators and types are
PostgreSQL's own and answer from the rows alone; a view that may choose its rows, as with `limit` or a
window, is read once in a statement, in `from` or a JOIN. A table with
[row security](execution.md#row-security) is read as the role that the contract names. `mysql_rows` reads
[views](execution.md#mysql-views) with JOINs, groups, `WITH`, windows and MySQL's own functions by the same rule,
but not a computed column of one on the side of an outer JOIN that may have no row.

### Expressions and types

| Feature | Single file, PostgreSQL | Single file, MySQL | Project, PostgreSQL | Project, MySQL | Stated in |
| --- | --- | --- | --- | --- | --- |
| `where`, `let` values, `select`, `order by`, `limit` | yes | yes | yes | yes. Signed `Int` arithmetic, unary minus and `abs` may fail with SQLSTATE 22003 on overflow. An entirely out-of-range expression stays BLOCKED PIE-B1002 | [0.1.7](release-notes-archive.md#nested-results-and-project-emission-public-alpha-release-notes--017), [0.1.12](release-notes-archive.md#mysql-project-checked-int-arithmetic-and-sumint) |
| `None` last in every `order by`; `nulls first` after a key | yes | yes | yes | yes | [The place of `None`](language.md#the-place-of-none-in-an-order) |
| `matches(text, pattern)` | yes, `~` | yes, `REGEXP_LIKE` | yes, `~` | yes, `REGEXP_LIKE` | [Expressions](language.md#expressions) |
| Read a `Bytes` field, test for NULL, compare two byte fields with `==` or `!=` | yes | yes | yes, `pg_bytea` | yes, `my_blob` ([`mysql_rows`](execution.md#mysql-sources) reads a `BLOB` column alone) or bounded `my_varbinary` | [Storage](project-package.md#emission-contract-values) |
| Read a `Json` field or test for SQL NULL | yes | yes | yes, `pg_json` or `pg_jsonb` | yes, `my_json` | [Storage](project-package.md#emission-contract-values) |
| Read MySQL's `TINYINT`, `MEDIUMINT`, `YEAR` and unsigned integers as an `Int` | no such types | yes, with MySQL's own arithmetic: over an unsigned column `qty - 6` fails below 0, and beside a `YEAR` column `made` a number from 1 to 99 is a year, 24 for 2024, so write `made + 0 == 24` | no such types | yes, `my_tinyint`, `my_uint`, `my_year` and so on; the arithmetic is that of an `Int` | [Integers](project-package.md#mysql-integers) |
| Read a `Decimal(p, s)` field of a PostgreSQL `numeric` that states no digits, or others than a `Decimal` has | yes, unchecked | - | yes, `pg_numeric` with `null` digits; a value with others fails PIE-R3003 `decimal_overflow` | - | [Storage](project-package.md#numeric-without-digits) |
| Read a field of an `enum`; compare, group and sort by the order of its declaration | yes | yes | yes, `pg_enum` | yes, `my_enum` with labels distinct under the column's collation | [Order](language.md#enum-order), [storage](project-package.md#enum-storages) |
| `Float` arithmetic and sign (`price * 2.0`, `price + cost`, `-price`) | yes | yes | yes | yes, but a `*` with an operand that reads a header parameter or a bind-safe `?` BLOCKED PIE-B1003 `float_operand_parameter_not_admitted`, one that reads another relation other than by `scalar r.field` BLOCKED PIE-B1003 `float_operand_relation_not_admitted`, and one with a `scalar` of a relation over an `intersect` or `except` without a `Float` BLOCKED PIE-B1003 `relation_read_limit_exceeded` | [Float arithmetic](language.md#mysql-float-arithmetic-cell) |
| `+`, `-`, `*` of two `Float` literals (`Float(1.5) * Float(2.0)`) | yes | yes | yes; a result outside binary64, or a product of two non-zero literals that rounds to zero, BLOCKED PIE-B1002 `float_result_out_of_range` | as PostgreSQL | [Float values](language.md#float-values), [0.2.2](release-notes-archive.md#a-float-literal-product-that-rounds-to-zero-is-refused) |

An `order by` key of a project is a field, a `let` name, the name of a SELECT
output or an expression, such as `order by total desc, lower(note), id`. Every
target admits an expression that it admits as a SELECT item, but no target
orders by a `Bytes` or `Json` value. An expression that reads another relation, such as `any(...)` or
`amount in big`, is a key only by the name of its output. See
[Sources and relations](language.md#sources-and-relations).

### Aggregates and arithmetic

| Feature | Single file, PostgreSQL | Single file, MySQL | Project, PostgreSQL | Project, MySQL | Stated in |
| --- | --- | --- | --- | --- | --- |
| `group by`, `having`, `count`, `min`, `max`, `avg` | yes | yes, but an `avg` of a `Decimal` of more than 46 digits refused PIE-B1000, as MySQL may clamp its sum | yes | yes | [Aggregates](language.md#aggregates-and-grouping) |
| Subtotals: `rollup`, `cube` and `grouping sets` in `group by`, with `grouping` and `grouping_id` | yes | yes | yes | yes | [Subtotals](language.md#subtotals-and-totals) |
| Scalar calls or arithmetic over direct aggregates (`coalesce(max(qty), 0)` with nullable `Int` qty) | yes | yes | yes, with existing carrier proofs | yes, where MySQL admits each aggregate and scalar by itself | [0.1.11](release-notes-archive.md#scalars-around-aggregate-results) |
| A computed `let` GROUP BY key selected by the same binding beside `count()` | yes | yes | yes | yes | [0.1.11](release-notes-archive.md#computed-let-keys-in-single-file-grouping) |
| A `let` that renames a GROUP BY field, selected beside an aggregate (`let state = status`, `group by status`, `select state, n = count()`) | yes | yes | yes | yes | [Aggregates](language.md#aggregates-and-grouping) |
| [`sum` over no rows, or over values that are all None](language.md#a-sum-over-no-rows): 0, never None | yes | yes | yes | yes | [Aggregates](language.md#a-sum-over-no-rows) |
| `sum` of a `Decimal(p, s)` value, a field or computed | yes | yes when `p <= 46`, else refused PIE-B1000, as MySQL may clamp the total | yes, exact or a failure, as a `Decimal` of `p + 19` digits, at most 38 or `p` | as PostgreSQL when `p <= 46`, else BLOCKED PIE-B1004 `decimal_sum_limit_exceeded` | [Summing money](numeric-types.md#summing-money) |
| A number written with a dot (`0.0001`): an exact `Decimal` of its digits, a `Float` beside a `Float`; arithmetic of number literals is computed exactly at check time (`0.1 + 0.2 == 0.3` is true) | yes | yes | yes | yes, with at most 30 decimal places | [Number literals](language.md#number-literals) |
| `Decimal(x)`, `Decimal(x, p, s)`, `Decimal("0.0001")` | yes, but `Decimal(x, p, s)` of a plain `Decimal` field refused PIE-B1000, as nothing states its digits | as PostgreSQL | yes; an `s` below the scale of `x` refused PIE-S2104, as in single files | as PostgreSQL | [Decimal results](language.md#decimal-results) |
| `Float(x)` of a `Decimal`, and a comparison of a `Decimal` with a `Float` (`price > ratio`), made as `Float(price) > ratio` | yes | yes | yes | yes where the same comparison of two `Float` values is admitted | [Number literals](language.md#number-literals) |
| `+`, `-`, `*`, `/`, `same_value` and a comparison of an `Int` and a `Float` (`qty * ratio`, `qty > ratio`), made as `Float(qty) * ratio` | yes | yes | yes | yes, where the same form of two `Float` values is admitted | [An `Int` beside a `Float`](language.md#int-beside-float) |
| `Decimal` arithmetic and signs with `Decimal` and `Int` values, also computed ones (`price * (1 - discount)`, `-money`) | yes, each result of one type of at most 38 digits, checked at run time | yes, but more than 30 decimal places or an operation past nine groups of nine digits refused PIE-B1000 | yes, as a single file | yes, as a single file. BLOCKED PIE-B1002 `decimal_scale_limit_exceeded` and PIE-B1004 `decimal_digits_limit_exceeded` at MySQL's two limits | [Decimal results](language.md#decimal-results) |
| A conditional, `coalesce`, `nullif`, `max(a, b)` or `min(a, b)` of `Decimal` and `Int` values (`money if paid else 0`) and their comparisons and `in` lists | yes | yes | yes | yes | [Decimal results](language.md#decimal-results) |
| `Float % Float` | refused PIE-B1000 | refused PIE-B1000 | yes | BLOCKED PIE-B1003 `float_remainder_not_admitted`, except over two `DOUBLE` fields as a whole SELECT item in the cell that [language](language.md) states | [0.1.11](release-notes-archive.md#project-expression-emission), [0.1.12](release-notes-archive.md#mysql-project-int--and-float-) |
| `Float /` (`ratio / 2.0`) | yes | yes | yes | yes for finite `DOUBLE` operands. An operand that reads a header parameter, a bind-safe `?` or another relation other than by `scalar r.field`, or that reads by a `scalar` a relation over an `intersect` or `except` without a `Float`, is BLOCKED PIE-B1003 with the words of a `*`. Both targets fail on a zero divisor | [`Float` division](language.md#float-division) |
| `Int / Int`, `Int % Int` | yes | yes | yes | yes for signed values with established physical bounds. A `?` that can hide a NULL in an operand or a failure of a divisor is BLOCKED PIE-B1003 `binary_operator_not_admitted`, and an operand that reads an `intersect` or `except` without a `Float` `relation_read_limit_exceeded`. In both modes both targets fail on a zero divisor under a non-NULL dividend | [`Int` division](language.md#int-division) |
| `sum` of an `Int` | yes, checked 64-bit result | yes, native DECIMAL. [Integer products and totals](language.md#mysql-file-int-totals) are checked before storage or sorting. | yes, checked 64-bit result | yes, checked 64-bit result, also of a row expression such as `sum(qty * 2)`, whose operations are checked. | [MySQL integer sums](language.md#mysql-project-sumint-forms), [aggregates](language.md#aggregates-and-grouping) |
| `sum(1 for o in group if t)` | yes | yes | yes | yes for a `Bool` predicate that reads a field | [0.1.10](release-notes-archive.md#aggregates-cross-module-reuse-and-editor-tools-public-alpha-release-notes--0110), [projects](release-notes-archive.md#conditional-count-and-sum-in-projects), [0.1.12](release-notes-archive.md#conditional-counts-and-tests-of-a-group-in-three-mysql-project-forms) |
| `sum(o.f for o in group if t)` | yes | refused PIE-B1000 | yes | yes, checked 64-bit result. | [MySQL conditional sums](language.md#mysql-project-sumint-forms) |
| `sum`, `avg`, `count`, `min`, `max`, `count_distinct` of a conditional (`sum(total if t else 0)`) | yes | yes | yes | yes, of the values that the aggregate and the conditional take | [Conditionals inside aggregates](language.md#conditionals-inside-aggregates) |
| `stddev`, `variance`, `pvariance`, `pstdev` of a `Float` | yes | yes | yes | yes for direct finite DOUBLE fields, including filtered and grouped queries | [Aggregates](language.md#aggregates-and-grouping) |
| `variance`, `pvariance`, `pstdev` of an `Int` | yes | refused PIE-B1000 | yes | BLOCKED PIE-B1003 `variance_int_not_admitted` (`pvariance_`, `pstdev_` alike) | [0.1.10](release-notes-archive.md#variance-pvariance-and-pstdev-aggregates) |
| `stddev` of an `Int` | yes | refused PIE-B1000 | yes | BLOCKED PIE-B1003 `stddev_int_not_admitted` | [0.1.11](release-notes-archive.md#known-limitations-of-0111) |
| `sum`, `avg` of a `Float`, also over a window | yes | yes | yes | yes; an argument with `Float` arithmetic where that arithmetic is admitted | [Float totals](language.md#float-totals): a total outside binary64 fails the statement |
| `count_distinct` of a `Float` | yes | yes | yes | yes for one finite DOUBLE field | [0.1.11](release-notes-archive.md#known-limitations-of-0111), [0.1.12](release-notes-archive.md#float-group-by-keys-in-mysql-projects) |
| `count_distinct(a, b, ...)` | yes | yes | yes | yes for direct signed `Int`, `Bool` and `Text` fields, the last of `VARCHAR` or `CHAR` columns | [0.1.10](release-notes-archive.md#distinct-count-of-several-columns-count_distincta-b-), [0.1.12](release-notes-archive.md#distinct-counts-of-several-columns-in-eleven-mysql-project-forms) |
| `any(t for o in group)`, `all(t for o in group)` | yes | yes | yes | yes for a `Bool` predicate that reads a field | [0.1.10](release-notes-archive.md#the-test-of-a-group-any-and-all-over-group), [0.1.12](release-notes-archive.md#conditional-counts-and-tests-of-a-group-in-three-mysql-project-forms) |
| `any(t for o in group)`, `all(t for o in group)`, `first(...)` or `last(...)` in a block with a JOIN | check PIE-S2334. For `any` and `all`, group a table or query that has the JOIN. For `first` and `last`, number the rows there with `row_number()` and keep the first of each group | as PostgreSQL | as PostgreSQL | as PostgreSQL | [Aggregates](language.md#aggregates-and-grouping) |
| `first(x, order by k, id)`, `last(...)` | yes | refused PIE-B1000 | yes | yes for a nullable `Int` (BIGINT), `Float` (DOUBLE), `Text` (VARCHAR(32) or VARCHAR(64)) or `Decimal` (DECIMAL(65,30)) value in the forms that [Aggregates](language.md#aggregates-and-grouping) lists; otherwise BLOCKED PIE-B1003 `first_last_not_admitted` | [0.1.10](release-notes-archive.md#first-and-last-aggregates-arg_max-and-arg_min), [0.1.12](release-notes-archive.md#mysql-project-first-and-last) |
| `string_agg(name, ",", order by name)` | yes | refused PIE-B1000 | yes | BLOCKED PIE-B1003 `aggregate_function_not_admitted` | [Aggregates](language.md#aggregates-and-grouping), [0.1.10](release-notes-archive.md#mysql-catch-up-in-projects) |
| `min`, `max` of a `Timestamp`, `Instant` or `Date` | yes | yes | yes | yes | [0.1.10](release-notes-archive.md#mysql-catch-up-in-projects) |

#### Ordered strings after a JOIN

In a project, `names = string_agg(o.name, ",", order by o.id)` needs a
Text value, a Text separator and an ordering key. A non-Text separator
or a bare `None` gives PIE-S2104. An unknown separator and an unknown
key each have their own location. SQL generation depends on the target.

| Project target | What the compiler can emit for an otherwise supported JOIN |
| --- | --- |
| PostgreSQL | Literal or Text expression as separator. Repeated ordering keys retain their directions. |
| MySQL | PIE-B1003. Pietto does not substitute a length-limited concatenation. |
| [SQLite](spec/sqlite-project-v1.md#admission) | A direct Text field, literal separator and supported direct ordering fields. |
| [DuckDB](spec/duckdb-arrow-route-v1.md#multiple-stages) | A literal separator, also over a JOIN. |

Wrapping the aggregate in a scalar call has separate target checks. For
example, PostgreSQL can emit the aggregate but refuse `lower` around it
with PIE-B1004 if the compiler cannot establish a text result bound.

### Windows, joins and scalar calls

| Feature | Single file, PostgreSQL | Single file, MySQL | Project, PostgreSQL | Project, MySQL | Stated in |
| --- | --- | --- | --- | --- | --- |
| Ranking and navigation windows (`row_number`, `lag`) | yes | yes | yes | yes, including a `Bool` value, an `Int` that another relation computes, and a `Text` default for `lag` or `lead`: a literal when both the `VARCHAR` or `CHAR` length and the default's UTF-8 byte count are at most 512, or a header parameter of up to 16383 characters | [Windows](language.md#windows), [emission rules](project-package.md#emission-rules) |
| A `limit`, a ranking or navigation window, an aggregate over a `rows` frame or a `string_agg` whose [order has ties](language.md#rows-that-tie-in-an-order) that could change the result | refused PIE-S2389, `string_agg` PIE-S2104 | as PostgreSQL | as in a single file, including a `limit` given by a query parameter. Emission checks ties again for independent `bind-safe` slots. A `collect` in such an order gives PIE-S2804 | as PostgreSQL | [Rows that tie in an order](language.md#rows-that-tie-in-an-order) |
| A `Float` window key (`partition by price`, `order by price`) | yes | yes | yes | yes; BLOCKED PIE-B1003 `variance_key_not_admitted` for one that comes from a `stddev`, `variance`, `pvariance` or `pstdev` result | [Float values](language.md#mysql-float-keys) |
| `string_agg(..., order by` a `Float` `)` | yes | refused PIE-B1000 | yes | BLOCKED PIE-B1003 `aggregate_function_not_admitted` | [0.1.11](release-notes-archive.md#float-arithmetic-and-float-keys-in-postgresql-projects) |
| A `Float` key of `group by` (`group by: price`) | yes | yes | yes | yes; BLOCKED PIE-B1003 `variance_key_not_admitted` for one that comes from a `stddev`, `variance`, `pvariance` or `pstdev` result | [Float values](language.md#mysql-float-keys) |
| `group by` a `percent_rank` or `cume_dist` result of another table | yes | yes | yes | yes | [Float values](language.md#mysql-float-keys) |
| A window [over a computed value or inside an expression](language.md#windows-over-computed-values) (`lag(x * 2)`, `x - lag(x)`), also over groups | yes | yes, but over one ungrouped input a computed `Text` key refused PIE-B1000 | yes | yes | [Windows over computed values](language.md#windows-over-computed-values) |
| A `range` frame with an offset | yes, over one `Int` key | yes, over one `Int` key that is never None | yes, over one `Int` key whose type keeps the edges in 64 bits, such as an `integer` column or `year(day)`. With an offset of 1 or more a `bigint` column is BLOCKED PIE-B1002 `window_range_boundary_out_of_range`, whatever `int_range` its contract states | as PostgreSQL, and the key is never None | [Windows](language.md#windows) |
| Arithmetic and calls in `having` (`having total > 2 * max(x)`) | yes | yes | yes | yes | [Conditions on groups](language.md#conditions-on-groups) |
| Aggregate windows (`sum`, `count`, `avg`, `min`, `max`) | yes | yes, but `sum` or `avg` of a `Decimal` of more than 46 digits refused PIE-B1000 | Counts, numeric extrema, and integer, float and Decimal sums and averages. A `count()` without a partition or order key stays BLOCKED PIE-B1004 `window_key_missing`. | A `Text`, `Bool` or `UUID` value can be counted. Integer sums check the signed 64-bit result. Integer averages convert inputs to DOUBLE. `Float` sums and averages are emitted, and so are those of a `Decimal` of at most 46 digits. | [Windows](language.md#windows), [numeric types](numeric-types.md) |
| A `groups` frame | yes | yes without an offset, as the `RANGE` frame of its bounds; refused PIE-B1000 with one | yes | yes without an offset, as the `RANGE` frame of its bounds; BLOCKED PIE-B1003 `window_frame_groups_not_admitted` with one | [Windows](language.md#windows) |
| `first_value`, `last_value`, `nth_value` with `exclude ties` over a `rows` frame without the current row | refused PIE-B1000 where PostgreSQL can misread it | refused PIE-B1000, as every `exclude` but `no others` | BLOCKED PIE-B1003 where PostgreSQL can misread it, such as `window_first_value_exclude_ties_not_admitted` | BLOCKED PIE-B1003 `window_frame_exclusion_not_admitted` | [Windows](language.md#windows) |
| `qualify` | yes | yes | yes | yes | [0.1.6](release-notes-archive.md#corrections-and-mysql-parity-public-alpha-release-notes--016) |
| INNER, LEFT, RIGHT and CROSS JOIN | yes | yes | yes | yes | [0.1.5](release-notes-archive.md#modern-syntax-public-alpha-release-notes--015), [0.1.6](release-notes-archive.md#corrections-and-mysql-parity-public-alpha-release-notes--016) |
| FULL JOIN on `Int` keys, of two widths too | yes | yes, as a derived table | yes | yes for direct cross-input equalities combined with `and`; two reads of an `intersect` or `except` without a `Float`, which a FULL JOIN over one is, BLOCKED PIE-B1003 `relation_read_limit_exceeded` | [MySQL project FULL JOIN](language.md#mysql-project-full-join), [read twice](language.md#mysql-relations-that-a-statement-reads-twice) |
| FULL JOIN on a `Float` equality | refused PIE-B1000 | refused PIE-B1000 | yes | yes | [0.1.11](release-notes-archive.md#float-arithmetic-and-float-keys-in-postgresql-projects), [MySQL project FULL JOIN](language.md#mysql-project-full-join) |
| FULL JOIN on an equality of another type, such as `Text`, `Date`, `Decimal` or `UUID` | refused PIE-B1000 | refused PIE-B1000 | BLOCKED PIE-B1003 `full_join_operand_type_not_admitted`, but yes for a `Duration` | yes for the [types that the page lists](language.md#mysql-project-full-join) | [A `union all` in its place](project-package.md#a-full-join-as-a-union-all) |
| `==`, `!=` or `same_value` of two `Float` fields (`r = f1 == f2`, `inner join i on i.v == o.v`) | yes | yes | yes | yes | [Float values](language.md#mysql-float-equality), [0.2.1](release-notes-archive.md#mysql-float-in-a-null-safe-project-join-on) |
| `same_value` in a JOIN `on` | where `==` is, FULL JOIN included; not in an asof JOIN | as PostgreSQL | as in a single file | as PostgreSQL | [Expressions](language.md#expressions), [MySQL FULL JOIN](language.md#mysql-project-full-join) |
| `where any(...)`, `where not any(...)` | yes | yes | yes | yes | [0.1.5](release-notes-archive.md#modern-syntax-public-alpha-release-notes--015) |
| Aggregates over JOIN rows without fan-out, also of a table or an earlier query that has the JOIN | yes | yes | yes | yes within the limits of the aggregate | [Aggregates](language.md#aggregates-and-grouping) |
| An aggregate, or an aggregate `window`, that adds a stored row once for each match of a JOIN, there or behind a table | refused PIE-S2381 | refused PIE-S2381 | refused PIE-S2381 in files, PIE-S2333 in projects | refused PIE-S2333 | [Through a table](language.md#through-a-table) |
| A conditional (also a `def` that inlines to one), `in`, chained comparison, cast or scalar call in a query with a JOIN (its `on`, WHERE, `let`, `qualify` or a SELECT item), in a query a JOIN reads, or in a query that reads JOIN rows, a group's test (`sum(1 for x in group if x.p in (1, 2))`) included | yes | yes | yes, but none in the `on` of a FULL JOIN except `same_value` (the row above) | as PostgreSQL, subject to the MySQL operand and result rules | [0.1.11](release-notes-archive.md#scalar-forms-beside-a-join-in-postgresql-projects), [0.1.12](release-notes-archive.md#conditionals-beside-a-join-and-calls-in-aggregate-arguments-in-four-mysql-project-forms) |
| A scalar call in an aggregate argument over JOIN rows (`count(lower(r.label))`) | yes | yes | yes | yes, with the same target checks as an argument over a single source | [0.1.11](release-notes-archive.md#scalar-forms-beside-a-join-in-postgresql-projects), [0.1.12](release-notes-archive.md#conditionals-beside-a-join-and-calls-in-aggregate-arguments-in-four-mysql-project-forms) |
| A conditional, `max(a, b)`, `min(a, b)`, `coalesce` or `nullif` of `Date` values | yes | yes | yes | yes | [Expressions](language.md#expressions) |
| A `Date` or `Timestamp` beside a `Text` literal (`born >= "2024-03-01"`, a chain, `in`, `same_value`), or beside the other of the two; a `Date` in an `in` list or a relation read | yes | yes | yes, where the literal writes its value in full; otherwise BLOCKED PIE-B1003 `comparison_types_not_admitted`, `between_types_not_admitted` or `membership_types_not_admitted` | as PostgreSQL | [Expressions](language.md#date-and-timestamp-literals) |
| A `UUID` beside a `Text` literal (`id == "0b7a4f0e-8c7e-4c1a-9f0e-2f1f5f8f7c11"`, an order, a chain, `in`, `same_value`) | yes | yes | yes, but `"..." in relation` and a `let` name of the literal BLOCKED PIE-B1003 | as PostgreSQL | [Expressions](language.md#uuid-literals) |
| `lpad(s, width, fill)` | yes | yes; a result past the server's packet fails | yes; with a width that can leave 32 bits, a result above 268,435,454 characters fails with PIE-R3003 `lpad_result_limit_exceeded` | as a PostgreSQL project with a width proven in 32 bits; a result past the server's packet fails with PIE-R3003 `lpad_result_limit_exceeded` | [Expressions](language.md#expressions) |
| `now()`, `date_of(now())` | yes | yes | yes | yes in SELECT and WHERE, subject to the same checks on the surrounding expressions | [Expressions](language.md#expressions) |
| `add_months`, `date_trunc` | yes | yes | yes | yes for a `Date` with an integer month offset, or a static truncation unit with a `Date` or `Timestamp`. A shifted date outside 1000-01-01 to 9999-12-31 fails with PIE-R3003 `date_out_of_range`, in every column | [Expressions](language.md#expressions) |
| `quarter`, `weekday`, `day_of_year`, `iso_year`, `iso_week`, `second`, `microsecond`, `months_between`, `add_months` of a `Timestamp`, `date_trunc` to a `quarter`, `week` or `second` | yes | yes | yes. An `add_months` or a week outside 1000-01-01 to 9999-12-31 23:59:59.499999 fails with PIE-R3003 `timestamp_out_of_range`, or for a `Date` `date_out_of_range` | as PostgreSQL | [Expressions](language.md#expressions) |
| A `Duration`: `b - a`, `ts + minutes(30)`, `d + days(n)`, `date_bin(width, ts)`, `(b - a) / n`, `total_seconds(b - a)`, `sum(b - a)`, `avg(b - a)`, and one as a key, in a comparison or in a window | yes, as a `bigint` of microseconds | as PostgreSQL | yes. A `Duration` past 999999999999.999999 seconds fails with PIE-R3003 `duration_overflow`, a moved time outside 1000-01-01 to 9999-12-31 with `timestamp_out_of_range` or `date_out_of_range`, a zero divisor with `duration_division_by_zero` | as a PostgreSQL project | [Durations, instants and time zones](language.md#duration-sql) |
| An `Instant`: `j - i`, `i + hours(2)`, `local(i, "UTC")`, `instant(ts, "UTC")`, and one as a key, in a comparison, in an aggregate or in a window | yes, as a `timestamptz` | yes, as a `DATETIME(6)` that holds UTC | yes, from a `timestamptz` of any precision. A moved one outside 1000-01-01 to 9999-12-31 in UTC fails with PIE-R3003 `instant_out_of_range` | yes, from a `DATETIME` that holds UTC or a `TIMESTAMP`, whose contract needs the premise `session_time_zone` | [Instants](language.md#instant-sql) |
| A time zone other than `"UTC"`: `local(i, zone)`, `instant(ts, zone)`, `instant(ts, zone, "raise")` | yes, by the server's rules | yes, from 1970 to 2037; another time fails with PIE-R3003 `time_zone_out_of_range` | yes. A zone that the server lacks is PIE-R2006 `time_zone_missing` | as a single file; the server needs its time zone tables | [Time zones](language.md#time-zone-sql) |
| `concat` | yes | yes | common bounded text profile | common profile, total width at most 16,777,216 | [Expressions](language.md#expressions) |
| `round(money, 1)` on a Decimal or `round(ratio)` on a Float | yes | yes | yes | yes for Decimal with optional static digits from -30 through 30, and for a Float field, literal or computed value rounded to an integer | [Expressions](language.md#expressions) |
| `Text(x)` of an `Int` | yes | yes | yes | yes | [Expressions](language.md#expressions) |
| `replace(s, a, b)`, each a column or a literal | yes | yes | common bounded text profile | common profile, `s` times `b` at most 16,777,216 characters, else BLOCKED PIE-B1002 `text_replace_result_out_of_range` | [Expressions](language.md#expressions) |
| `Float` `+`, `-`, `*`, `/`, `%` and a sign over a `percent_rank` or `cume_dist` result of another table | yes, but `%` refused PIE-B1000 | as PostgreSQL | yes | BLOCKED PIE-B1003 | [Projects](project-package.md#emission-rules) |
| `asof left join`, `asof inner join` | yes | yes; in a relation with a FULL JOIN refused PIE-B1000, but yes in the seven qualified files of [Backward asof JOIN](language.md#backward-asof-join) | yes | yes | [0.1.9](release-notes-archive.md#equality-nullability-and-asof-join-public-alpha-release-notes--019), [0.1.10](release-notes-archive.md#asof-join-on-mysql), [0.1.12](release-notes-archive.md#an-asof-join-beside-a-full-join-in-seven-mysql-single-files) |

For a short [backward inner ASOF page](language.md#backward-asof-join),
PostgreSQL and MySQL files and MySQL projects can identify matching
orders before finding their latest prices. An eligible MySQL query in a
project uses an unfiltered projection of `Int`, `Date` and `Timestamp` fields
of two sources, integer equality keys, a unique order on non-null integer
fields of the earlier input and a limit of 1–1,000. A matching
[ASOF statistics snapshot](spec/index-advice-v1.md#choosing-the-asof-window)
can select the full window for a small earlier input and many prices
without a suitable index. The final limit still counts result rows.

### Relations, parameters and modules

| Feature | Single file, PostgreSQL | Single file, MySQL | Project, PostgreSQL | Project, MySQL | Stated in |
| --- | --- | --- | --- | --- | --- |
| `def` functions | yes | yes | yes | yes | [Inline functions](language.md#inline-functions-def) |
| A relationship parameter that takes the rows of a table or query | yes | yes | yes | yes | [0.1.10](release-notes-archive.md#relationships-take-table-and-query-rows) |
| `from` another table or query of the file or project | yes | yes | yes | yes | [Single files and projects](language.md#single-files-and-projects) |
| A chain of tables that each read a computed column of the one before more than once | yes: past 600 merged nodes the SQL keeps a relation apart, and stores it (`AS MATERIALIZED`) only below a filter on such a column | yes, with a LIMIT of every row, but where a chain has only relations that MySQL would store with another value, more than 100,000 nodes are refused PIE-B1000 | as a single file; also for a chain of `let`s | as PostgreSQL, with a LIMIT of every row | [Relations that Pietto has the server store](language.md#relations-that-pietto-has-the-server-store) |
| `select distinct` | yes for direct `Int`, `Bool`, `Text`, `Float`, `Date`, `Timestamp`, `Instant`, `Decimal` or `UUID` fields of one typed source, visible ORDER keys only | as PostgreSQL | yes | yes, but BLOCKED PIE-B1003 `variance_key_not_admitted` for a column that comes from a `stddev`, `variance`, `pvariance` or `pstdev` result beside another column | [Single files and projects](language.md#single-files-and-projects) |
| `union all` and the other set operations over columns of [every type whose values compare](language.md#equal-rows-of-a-set); `union all` also over `Bytes` and `Json` | yes, also `Decimal` columns of other places and a column that is `None` in one operand; an `enum` in `union all` alone | as PostgreSQL, but no column over a `Decimal` without digits, and at most 128 operands in one `intersect` | yes, an `enum` too, but no `json` column beside a `jsonb` one | yes, an `enum` too, except a set other than `union all` with a `Float` column that comes from a `stddev`, `variance`, `pvariance` or `pstdev` result, BLOCKED PIE-B1003 `variance_key_not_admitted` | [Single files and projects](language.md#single-files-and-projects) |
| Relation blocks (`let name:`) | yes for a closed FROM, set operation or VALUES body | as PostgreSQL | yes | yes | [Relation blocks](language.md#typed-values-and-local-relations-in-a-single-file) |
| Query header parameters of type `Bool`, `Int`, `Float` or `Text` (`query q(cutoff: Int):`) | check PIE-S2346 | check PIE-S2346 | yes | yes | [0.1.3](release-notes-archive.md#phase70-public-alpha-release-notes--013) |
| Query header parameters of type `Decimal(p, s)`, `Date`, `Timestamp` or `UUID` (`query q(start: Timestamp):`) | check PIE-S2346 | check PIE-S2346 | yes | yes, with a `Decimal` scale of at most 30; a larger one is BLOCKED PIE-B1003 `parameter_type_not_admitted` | [Query header parameters](language.md#query-header-parameters-in-explicit-module-projects) |
| Top-level constants (`cutoff: Date = "2024-01-31"`) and `--set` | yes | yes | yes, also exported and imported | as PostgreSQL | [Top-level constants](language.md#top-level-constants) |
| [`model` blocks](models.md) with paths, dimensions and measures of a relation | yes | yes; a SQLite file within its [forms](language.md#sqlite-single-files), which have no `Decimal` sum | yes, also exported and imported, on every target | as PostgreSQL | [Models, paths and measures](language.md#models-paths-and-measures) |
| Members of models in queries: fields over paths, dimensions, and measures whose rows nothing else in the query repeats | yes, except that a block with relation lets refuses a test of a path with PIE-S2334 | as above | yes, on every target | yes | [Reading members in queries](language.md#reading-members-in-queries) |
| Measures of several relations in one query, as `order_total` beside `lines.line_quantity`, or grouped by a field of the many side, including subtotals | yes | yes, also in a SQLite file | yes, also on DuckDB and SQLite | yes, but over an `intersect` or `except` without a `Float` BLOCKED PIE-B1003 `measure_plan_not_admitted` | [Measures of several relations in one query](language.md#measures-of-several-relations-in-one-query) |
| `total(m)` and `total(m, by k)`: an aggregate or a measure over all rows, or over those of the group's `k`, beside the groups, also as a share in a model. Each grouping set must keep `k` | yes, including computed group keys | yes, also in a SQLite file. MySQL counts each distinct set of total keys toward its [61 tables per SELECT](language.md#statements-too-large-for-the-server). No totals beside `select distinct` | yes, also on DuckDB and SQLite | yes, but not over the sets of the row above, which it reads once more | [Totals and shares](language.md#totals-and-shares) |
| Typed `values(...)` | yes, including zero rows | as PostgreSQL | yes | yes, including a verified statement with only VALUES inputs | [Typed VALUES](language.md#typed-values-and-local-relations-in-a-single-file) |
| `generate_series` | check PIE-S2352 | check PIE-S2352 | yes | BLOCKED PIE-B1003 `table_function_not_admitted` | [0.1.3](release-notes-archive.md#phase70-public-alpha-release-notes--013) |
| Relation reads `x in name`, `exists name`, `scalar name.f` | check PIE-S2350, PIE-S2349, PIE-S2348 | as PostgreSQL | yes | yes | [0.1.3](release-notes-archive.md#phase70-public-alpha-release-notes--013) |
| A `Float` literal list whose value and an option both read rows (`ratio not in (ratio)`) | yes | yes | yes | yes | [Float values](language.md#mysql-float-equality) |
| Nested results (`collect`, `unnest`) | check PIE-S2801 | check PIE-S2801 | yes, and on [DuckDB](#duckdb-local-path) | BLOCKED PIE-B1003 `collect_not_admitted`, and so is a relation that unnests it | [0.1.7](release-notes-archive.md#nested-results-and-project-emission-public-alpha-release-notes--017) |
| Lists of one row (`len(c.xs)`, `sum(o.f for o in c.xs)`, `any(t for o in c.xs)`) | check PIE-S2345 and PIE-S2351 at the relation `let` and its `capture` that build the rows, PIE-S2801 at the `collect` the list comes from, and PIE-S2334 at each `sum` or `any` over it | as PostgreSQL | yes | BLOCKED PIE-B1003 `collect_not_admitted` | [0.1.10](release-notes-archive.md#lists-of-one-row-len-sum-and-any-postgresql-projects) |
| Module `import` and `export` | each statement PIE-S2708 WARNING; a read of an imported source or relation PIE-S2301 | as PostgreSQL | yes | yes | [0.1.6](release-notes-archive.md#corrections-and-mysql-parity-public-alpha-release-notes--016) |
| `import def` and `import relationship` | each statement PIE-S2708 WARNING; a call of an imported def PIE-S2103, a read of an imported source PIE-S2301 | as PostgreSQL | yes | yes | [0.1.10](release-notes-archive.md#importing-a-def-or-relationship-from-another-module) |
| `--rewrite-rules v1` (`rewrite_rules="v1"`) | no such value: an invalid choice | as PostgreSQL | alpha: rule set `v1` writes each `not in` that its R1 proves as guarded NOT EXISTS reads and each DISTINCT over input that its R3 proves already distinct as a plain SELECT, and keeps every other form of `--rewrite-rules off`; the text output gains `rewrite_rules: v1` | BLOCKED PIE-B1003 `rewrite_rules_not_admitted`, as on DuckDB and SQLite | [Rewrite rules](language.md#rewrite-rules) |

### Package roots

A [schema 4 project](project-package.md#compiling-a-package-root-project)
checks every package and selects statements from the root. Use `explain`
for its relation columns and `fmt` for its modules. Root queries can use
`compile_query` and `execute`. Bundles, saved results, jobs, relay and R2
refuse the package-root entry with PIE-R1004 `package_root_query_not_admitted`.
`capabilities --project` and `emit-change --project` refuse a package root with
`config_schema`. Review a change there with
[`emit-change FILE`](language.md#change-blocks).
Queries of all four targets have [bundles](execution.md#query-bundles). Saved
results, jobs, relay and R2 take PostgreSQL and MySQL queries only.

A [legacy schema 1 project](project-package.md#schema-compatibility)
refuses JOIN and `any(...)` with PIE-S2334. Project SQL emission for
the four targets needs schema 2 or 4.

## SQLite single files

Use `pietto emit-sql FILE --dialect sqlite` for
[SQLite SQL](language.md#sqlite-single-files) as text or CLI JSON v1.
Checking a single file takes no dialect. The source connector still
determines which forms can pass checking.

| Feature | Single file, SQLite | Stated in |
| --- | --- | --- |
| A `sqlite.table("name")` source that names one bare table | yes | [SQLite single files](language.md#sqlite-single-files) |
| `from` or a JOIN of another table or query of the file, a closed relation block and typed `values(...)` | yes, each as a CTE | [Tables, queries and relation lets](language.md#sqlite-tables-queries-and-relation-lets), [Relation blocks](language.md#typed-values-and-local-relations-in-a-single-file) |
| A `sqlite.table` string with a dot, or an empty string | check PIE-S2306 at the string | [SQLite single files](language.md#sqlite-single-files) |
| `where`, `select`, `order by`, `limit` over `Int`, `Text`, `Bool`, `Float`, `Date` and `Timestamp` fields, with fields, unsigned literals, `==`, `!=`, `<`, `<=`, `>` and `>=` between two values of one type or an `Int` and a `Float`, `and`, `or`, `not`, `is None` and `is not None` | yes; a `Bool` literal is `1` or `0`, and every order key ends with `NULLS LAST` or `NULLS FIRST` | [SQLite single files](language.md#sqlite-single-files) |
| Direct `Bytes` reads, NULL tests and `==` or `!=` on two `Bytes` fields | yes, using `BLOB` columns | [SQLite single files](language.md#sqlite-single-files) |
| `select distinct` on direct fields, inclusive ranges and `in` or `not in` lists of one type | yes, also for nullable fields | [SQLite single files](language.md#sqlite-single-files) |
| `group by` fields, `count`, `count_distinct` of an `Int`, `Text`, `Bool`, `Float`, `Date` or `Timestamp` field, `min` and `max` of an `Int`, `Float`, `Date` or `Timestamp` field or of a `let` that renames one, and `avg` of an `Int` field | yes; that `avg` is `AVG(CAST(x AS REAL))`, whose last bits, or more when values cancel, may differ from PostgreSQL's and MySQL's; `max(w)` after `let w = qty` writes ``MAX(`orders`.`qty`)``, which is not in `0.2.2` | [SQLite single files](language.md#sqlite-single-files) |
| Subtotals (`rollup`, `cube`, `grouping sets`), with `grouping` and `grouping_id` | yes, one SELECT for each set | [Subtotals](language.md#subtotals-and-totals) |
| `having` over selected `group by` keys and aggregates | yes; HAVING writes each key and aggregate, never an output name | [SQLite single files](language.md#sqlite-single-files) |
| A `let` that renames a `group by` field, selected beside `count()` | yes; the SQL of the query with the field in its place; a SQLite project computes it in a stage of its own | [Aggregates](language.md#aggregates-and-grouping) |
| `min`, `max` of a `Text` or `Bool` field | check PIE-S2314 | [Aggregates](language.md#aggregates-and-grouping) |
| `sum` of an `Int` or `Float`, `avg` of a `Float`, a filtered `sum`, and `+`, `-` and `*` in the argument of an aggregate | yes; the `sum` of an `Int` is exact, or `integer overflow` where the total leaves signed 64 bits, and a `Float` one fails past the finite range | [SQLite single files](language.md#sqlite-single-files) |
| `sign(n)`, `Text(n)` and `Float(n)` over `Int`, unary `+` and `-`, `abs` | yes | [SQLite single files](language.md#sqlite-single-files) |
| `+`, `-`, `*`, `/` and `%` of two `Int` values; `+`, `-`, `*` and `/` where at least one of the two is a `Float` | yes; a result outside signed 64 bits, a `Float` overflow or underflow and a division by zero fail the statement, as on PostgreSQL | [SQLite single files](language.md#sqlite-single-files) |
| An output that computes over aggregates and `group by` keys, such as `sum(a) * 2`, a test or a conditional included; a constant beside an aggregate | yes | [SQLite single files](language.md#sqlite-single-files) |
| `%` of a `Float` | refused PIE-B1000 | [SQLite single files](language.md#sqlite-single-files) |
| An `Int` literal above 9223372036854775807 | check PIE-S2364 | [Expressions](language.md#expressions) |
| Conditionals, `coalesce`, `nullif`, `same_value` | yes for one value type | [SQLite single files](language.md#sqlite-single-files) |
| `concat`, `trim`, `contains`, `starts_with`, `ends_with`, `replace`, `len`, `substr`, `lpad` with a literal width from 0 to 256 and a literal fill character | yes; the columns hold no NUL character | [SQLite single files](language.md#sqlite-single-files) |
| `like` and `not like` with a literal pattern | yes, as `GLOB` | [Text patterns](spec/sqlite-project-v1.md#text-patterns-and-padding) |
| `any(...)` and `not any(...)` over a source, table or query | yes, also in `select` and in a `let` | [SQLite single files](language.md#sqlite-single-files) |
| `lower` and `upper` | yes, ASCII letters only | [SQLite single files](language.md#sqlite-single-files) |
| The calendar calls of a `Date` or a `Timestamp`: `year` to `microsecond`, `quarter`, `weekday`, `day_of_year`, `iso_year`, `iso_week`, `date_of`, `date_trunc`, `add_months` and `months_between` | yes, over `TEXT` columns that hold `YYYY-MM-DD` and `YYYY-MM-DD HH:MM:SS.ffffff`; an `add_months` or a week outside 1000-01-01 to 9999-12-31 fails the statement | [SQLite single files](language.md#sqlite-single-files), [calendar calls](spec/sqlite-project-v1.md#calendar-calls) |
| Durations: `b - a` of two times, `ts + hours(2)`, `d + days(7)`, `date_bin(minutes(15), ts)`, `+`, `-` and `*` of durations, `d / n`, and `sum`, `min`, `max`, the counts, keys, comparisons and windows of one | yes, as a project's: whole microseconds in an `INTEGER`; a result outside its range and a zero divisor fail the statement, and `total_seconds` and `avg` are refused PIE-B1000: `sum(d) / count(d) if count(d) > 0 else None` gives the average when the sum fits in a `Duration` | [SQLite single files](language.md#sqlite-single-files), [durations](spec/sqlite-project-v1.md#durations) |
| Group `any` and `all`, filtered count and ordered `string_agg` | yes, but `any` and `all` of a group in a block with a JOIN check PIE-S2334 | [SQLite single files](language.md#sqlite-single-files) |
| An output that is only `None`, such as `n = None` | yes, as `NULL`: SQLite types no column | [SQLite single files](language.md#sqlite-single-files) |
| Measures of a [model](language.md#models-paths-and-measures), also of several relations in one query with subtotals | yes, over the fields and aggregates of the rows above | [Measures of several relations in one query](language.md#measures-of-several-relations-in-one-query) |
| `union`, `intersect` and `except`, with `all` or `distinct` | yes, of up to 500 operands | [Set operations in a single file](language.md#set-operations-in-a-single-file) |
| Other function calls, and a standalone `None` literal elsewhere | refused PIE-B1000 | [SQLite single files](language.md#sqlite-single-files) |
| `== None`, `!= None` | check PIE-S2105 | [Expressions](language.md#expressions) |
| INNER, LEFT, RIGHT, FULL and CROSS JOINs of up to 64 sources, tables and queries | yes; an `on` holds the expressions of a `where`, and that of a FULL JOIN only equalities of `Int` fields | [SQLite single files](language.md#sqlite-single-files) |
| One backward `asof left join` or `asof inner join` among them | yes, with keys of type `Int`, `Text`, `Bool`, `Date`, `Timestamp` or `Bytes`; it counts as two of the 64 where another JOIN follows it | [Backward asof JOIN](language.md#backward-asof-join) |
| Aggregates outside the rows above | refused PIE-B1000 | [SQLite single files](language.md#sqlite-single-files) |
| `qualify` by selected windows and windows that are not selected | yes, as the `where` of a derived table | [QUALIFY](language.md#qualify) |
| The ranking and value windows, and `count`, `min`, `max`, `sum` and `avg` over a window, also beside `group by`, with `rows` and `groups` frames | yes, but the `sum` of a `Float` and every `avg` only over a frame from `unbounded preceding` to `current row` or `unbounded following`, the omitted frame included; a total past the range fails the statement | [SQLite single files](language.md#sqlite-single-files) |
| A `range` frame with an offset, `exclude`, `ignore nulls` and `from last` | refused PIE-B1000 | [SQLite single files](language.md#sqlite-single-files) |
| A read of a `Decimal` or `UUID` field | refused PIE-B1000 | [SQLite single files](language.md#sqlite-single-files) |
| Every table and query of a file that declares a top-level constant | refused PIE-B1000 | [SQLite single files](language.md#sqlite-single-files) |

A [first-row lookup](language.md#sqlite-tables-queries-and-relation-lets)
on the right of a join can use `MIN` or `MAX` for an ascending or
descending order. The numbered input needs one reader, a non-null
integer partition key and a unique non-null integer order key. Both
inputs must start from the same declared table. The reader or an
intervening projection must keep only row number 1. The SQL still
reads the ordering column. A left join can also skip
computing unused groups when a single integer equality guarantees one
result per left row. Column access checks remain in place. A check that
could fail prevents these changes. A declared key chooses the form and
changes no row, also where a table breaks it.

## SQLite projects

A [SQLite project](spec/sqlite-project-v1.md#admission) can emit more forms
than a single file. Use `emit-sql --project ROOT --dialect sqlite` with
a contract for SQLite 3.53.2. The [calendar example](../examples/projects/sqlite/main.pietto)
reads a canonical timestamp. The [refusal table](spec/sqlite-project-v1.md#compile-refusals)
lists blocker codes and their locations.

| Feature | Project rule |
| --- | --- |
| Inputs | Use `sqlite.table`, [typed VALUES](spec/sqlite-project-v1.md#literal-relations-and-projected-inputs) or another [table or query](spec/sqlite-project-v1.md#queries-over-tables-and-queries), which may group, deduplicate, order, limit, use windows, join or compute. Their order in the file does not matter. A statement with only literal inputs has an empty contract source list. A JOIN and an `any(...)` read them as well. |
| [Sorting a page](spec/sqlite-project-v1.md#sql) | For a final `order by` with `limit`, SQL can omit NULL placement for a proven non-null key. An outer join can invalidate the proof. Windows, groups and DISTINCT keep explicit placement. |
| Existence tests | [`any(...)` and `not any(...)`](spec/sqlite-project-v1.md#existence-tests) over a source, typed VALUES, a table or a query, in `where`, `on`, `let` or the `select` of a relation without grouping, also over JOINs and nested, write `EXISTS` and `NOT EXISTS`. `check` refuses them in `having` and `qualify` (PIE-S2334). |
| Relation reads | [`exists r`, `value in r`, `value not in r` and `scalar r.c`](spec/sqlite-project-v1.md#reads-of-a-whole-relation) over a source, typed VALUES, a table, a query or a `let` relation, in `where` or the `select` of a relation without grouping. `check` refuses them elsewhere (PIE-S2348 to PIE-S2350). `in` reads one column of the value's type, `Int`, `Decimal`, `Text`, `Bool`, `Float`, `Date`, `Timestamp`, `Instant`, `Duration` or `UUID`. `scalar` over a relation that can have more than one row gives PIE-B1003 `expression_not_admitted`. |
| Set operations | [`union`, `intersect` and `except`](spec/sqlite-project-v1.md#set-operations), each with `all` or `distinct`, over 2 to 500 sources, typed VALUES, tables, queries and other sets. Text compares by its bytes, whatever collation the column has. All six take a `UUID`; `Bytes` stands in `union all` alone. |
| JOINs | INNER, LEFT, RIGHT, FULL and CROSS. An `on` takes each test that a `where` takes, `any(...)`, `same_value` and a relationship call, whose body the SQL writes, included. CROSS has no condition. One backward asof JOIN (`asof inner join` or `asof left join`) is admitted, with no UUID, Decimal or Bytes key; its [SQL](spec/sqlite-project-v1.md#sql) is a window over the keys and times. |
| Columns and parameters | Read `Int`, `Decimal(p, s)` of at most 18 digits, `Text`, `Bool`, `Float`, `Bytes`, `Date`, `Timestamp`, `Instant` and `UUID`. All except Bytes, Decimal and Instant have parameter forms. A shape may declare a Json or wider Decimal field; a query that reads one gives PIE-B1003 `field_type_not_admitted`. |
| Calendar and UUID | Use [civil dates and timestamps](spec/sqlite-project-v1.md#civil-dates-and-timestamps) with six fractional digits on timestamps, without a time zone. Compare them with each other, with parameters or with a `Text` literal that spells one value, which the SQL writes in full width; group, order, partition and join by them, order `first` and `last` by them, take their `min`, `max`, `count`, `count_distinct`, `first` and `last`, read one of another row by `lag`, `lead` and alike, and choose one by a conditional, `coalesce` or `nullif`. The [calendar calls](spec/sqlite-project-v1.md#calendar-calls) work in SELECT, WHERE and ORDER BY, and `Int` arithmetic reads their parts. An `add_months` or a week outside 1000-01-01 to 9999-12-31 fails with PIE-R3003 `date_out_of_range`, or for a `Timestamp` `timestamp_out_of_range`. [UUIDs](spec/sqlite-project-v1.md#uuid-byte-order) are 16-byte network-order BLOBs. Read and bind them, and use them in every condition: comparisons, chains, `in` lists, `same_value`, `coalesce`, `nullif` and conditionals. A UUID is a `group by`, `order by`, DISTINCT and window key, and `count` and `count_distinct` take it; no other aggregate and no window returns one. |
| Durations | `b - a` is a [`Duration`](spec/sqlite-project-v1.md#durations), an INTEGER of microseconds. `ts + hours(2)`, `d + days(7)` and `date_bin(minutes(15), ts)` move and group times. A `Duration` is a key, compares, divides by an `Int`, and `sum`, `avg`, `min`, `max`, the counts and the windows take it. A result outside its range fails with PIE-R3003 `duration_overflow`, `timestamp_out_of_range` or `date_out_of_range`, and a zero divisor with `duration_division_by_zero`. `total_seconds(b - a)` is its seconds, a `Decimal(18, 6)`. |
| Instants | An [`Instant`](spec/sqlite-project-v1.md#instants) is the text of a timestamp in UTC, or an INTEGER of microseconds since 1970 that each read turns into that text. `j - i`, `i + hours(2)`, `local(i, "UTC")` and `instant(ts, "UTC")` work, and an `Instant` stands where a `Timestamp` does. A moved one outside its range fails with PIE-R3003 `instant_out_of_range`. Another time zone gives PIE-B1003 `time_zone_not_admitted`. |
| Constants | Top-level constants, `--set`, and constants exported and imported, wherever the literal or a parameter of the type is admitted ([Constants in projects](language.md#constants-in-projects)). |
| Text and binary | Project text excludes NUL. Equality uses BINARY collation. Text columns can feed `len`, `substr` and `replace`. Patterns and bounded padding follow the [text rules](spec/sqlite-project-v1.md#text-patterns-and-padding). Case conversion is ASCII only. Bytes admit direct reads, NULL tests and field equality or inequality. |
| Integer arithmetic | `+`, `-`, `*`, `/`, `%`, unary `-` and `abs` over fields, literals, parameters and calls, also in a key such as `order by amount * quantity` or `window(order by amount * quantity)`. A result outside signed 64 bits and a zero divisor fail the statement, as on PostgreSQL. The SQL [checks each result](spec/sqlite-project-v1.md#checked-int-results) that the contract's ranges do not prove. |
| Decimals | A file keeps a [`Decimal`](spec/sqlite-project-v1.md#decimal-values) as a scaled integer, a decimal text or a REAL, and the reader checks each value. `+`, `-`, `*`, `/`, `%`, `round` with its six modes, a sign, `abs`, `sign`, `Decimal(...)`, `coalesce`, `nullif`, conditionals, comparisons, JOIN matches, `sum`, `avg`, `median`, `quantile`, `min`, `max`, counts, keys and windows are exact. `Float(...)` gives the nearest binary64, as which a `Decimal` also compares with a `Float`. Results are `decimal.Decimal`. A `sum` that is only a result is exact past 64 bits; a computed value past them, or a [quotient or average](spec/sqlite-project-v1.md#decimal-quotients-and-averages) above 4 * 10^18, fails with PIE-R3003 `decimal_overflow`, and a zero divisor with `decimal_division_by_zero`. More than 18 decimal places, as in the product of two quotients, give PIE-B1002 `decimal_scale_limit_exceeded`. |
| Grouping | `select distinct` compares fields, computed values, aggregates and windows. Its values and the `group by` keys are Int, Decimal, Text, Bool, Float, Date, Timestamp or Instant. Supported forms include compound distinct counts, filtered counts, ordered aggregates and integer percentiles. An integer sum is [exact](spec/sqlite-project-v1.md#aggregate-inputs-and-integer-sums) in any order of the rows, or fails where the total leaves signed 64 bits. The `sum` and `avg` of a `Float` are [checked](spec/sqlite-project-v1.md#checked-float-results) when they run. Another output can [compute over keys, aggregates and literals](spec/sqlite-project-v1.md#outputs-computed-over-aggregates), as in `sum(price) / count(price)`, and order the groups. A compound distinct count stands alone. |
| Subtotals | [`rollup`, `cube` and `grouping sets`](spec/sqlite-project-v1.md#subtotals), with `grouping` and `grouping_id`, over the keys and the aggregates that a plain `group by` takes; one SELECT for each set |
| Models | Read the [members of models](language.md#reading-members-in-queries), and [measures of several relations in one query](spec/sqlite-project-v1.md#measures-of-several-relations), each over its own rows. |
| Windows | Use one source or a supported JOIN, with inline or named windows. Arguments, partition keys and order keys can be Date, Timestamp or Instant fields. Supported forms include ranking, navigation and aggregate windows. The `sum` of an `Int` and the `sum` and `avg` of a `Decimal` take each of these frames, and the `sum` and `avg` of a `Float` one from `unbounded preceding` to `current row` or `unbounded following`. A [`qualify`](spec/sqlite-project-v1.md#filtering-by-a-window) takes each test that a `where` takes, over the outputs and the fields. |
| Float arithmetic | `+`, `-`, `*` and `/` of a `Float` and another `Float` or an `Int`, parameters included, in `select` and `where`. An aggregate argument takes `+`, `-` and `*` of fields, number literals and `Float(...)` of an `Int` or a `Decimal`, without a parameter. The SQL [checks each result](spec/sqlite-project-v1.md#checked-float-results): a value past the finite range, an underflow or a zero divisor fails the statement, as on PostgreSQL. A `Float` `%` gives PIE-B1003 `expression_not_admitted`. |

The alpha [`sqlite_file` route](execution.md#sqlite-file-route) opens a
checked file read-only even for a query with only VALUES. Physical inputs
must be tables, `STRICT` or not, or [views](execution.md#sqlite-views) whose functions are
SQLite's own. The route checks the fields that the query reads,
the type of each value among them, before filtering, and the `unique(...)` keys on which it relies: for an
aggregate over JOIN rows, a sum bound, or an order that may have no ties.
It checks no other field or key. Only a project
query can use this route. The [build identity](spec/support-matrix-v1.md#targets-and-accepted-releases)
must match for the SQL tests' separate library and the wheel's SQLite.

## DuckDB local path

Use an explicit-module or package-root project, a DuckDB 2.0.1 contract
and `emit-sql --project ROOT --dialect duckdb`. The
[wait-time example](../examples/projects/duckdb/main.pietto) reads an
Arrow table. The SQL names temporary tables such as
`temp.main."pietto_arrow_0"` that the [DuckDB Arrow route](spec/duckdb-arrow-route-v1.md)
builds from caller inputs. A single file rejects `duckdb.arrow` with
PIE-S2306 and cannot use `emit-sql --dialect duckdb`.

For [multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages),
preserve literals. Each stage must meet the
type, shape and size limits. A source read twice has two relational
identities, even when the same Arrow table supplies both reads.

| Feature | Project, DuckDB | Stated in |
| --- | --- | --- |
| A direct projection of `Int`, `Text`, `Bool` and `Float` fields | yes | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| Top-level constants, `--set`, and constants exported and imported | yes, wherever the literal or a parameter of the type is admitted | [Constants in projects](language.md#constants-in-projects) |
| `where` comparisons of a field with a literal or a query parameter of the same type, `Int`, `Text`, `Bool` or `Float`, joined by `and`, `or` and `not`, and `is None` tests on fields | yes, including optional parameters | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| `select distinct` on admitted result columns | yes, with order keys restricted to selected values | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| A comparison of same-type fields (`amount > id`), a bare `Bool` field (`where ok`), an inclusive range (`1 <= id <= ceiling`), `in` or `not in` with a list | yes, including empty lists and SQL NULL semantics | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| A `Text` literal that holds NUL | BLOCKED PIE-B1003 `text_literal_nul_not_admitted` | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| A direct parameter projection (`x = k`) | yes for required and optional parameters of an admitted type | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| A parameter of type `Decimal(39, 2)` | BLOCKED PIE-B1003 `parameter_not_admitted`. A filter or projection that uses it also reports its own blocker. | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| `group by` source fields with `count()`, `count(field)`, `sum` of an `Int` field and `min` and `max` of an `Int` or `Float` field, or these aggregates without `group by` | yes | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| Subtotals (`rollup`, `cube`, `grouping sets`), with `grouping` and `grouping_id` | yes, DuckDB's own clause in a [stage](spec/duckdb-arrow-route-v1.md#multiple-stages) | [Subtotals](language.md#subtotals-and-totals) |
| A `having` that compares selected outputs with literals and parameters, joined by `and` and `or` | yes | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| `count_distinct` of one or more direct fields, with or without grouping | yes, ignoring every row where any argument is NULL | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| Measures of [models](language.md#models-paths-and-measures), several of different relations in one query included | yes, in stages; a measure whose aggregate DuckDB refuses keeps that refusal | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| `avg` of a direct `Int` or `Float`, `sum` of a `Float`, and `variance`, `pvariance`, `stddev` or `pstdev` of a `Float` | yes, with a finite result check. `avg(Int)` converts each input to DOUBLE | [Floating aggregates](spec/duckdb-arrow-route-v1.md#floating-aggregates) |
| `avg` of each `Decimal` value that `sum` takes, also over a window, and `/`, `%` and a rounding mode of `Decimal` values | yes, [exact](language.md#decimal-division) | [Arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic) |
| Integer variance and standard deviation | BLOCKED PIE-B1003 `aggregate_not_admitted` | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| `order by` source fields, SELECT outputs and expressions, or in a grouped query selected keys and aggregates, ascending or descending, `None` last or `nulls first`, and a static `limit` | yes | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| Reads, grouping, ordering, `count`, `min`, `max` and `where` comparisons on `Date`, `Timestamp`, `Instant` and `Decimal(p, s)` fields with `p` at most 38 | yes. Compare a field with a valid date or timestamp string, a number literal for a Decimal, or a required or optional parameter of the same type, but an `Instant` with `instant("2024-01-31 00:00:00", "UTC")`. A Decimal also compares with an `Int` and with Decimal values of other digits. | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| A `Date` literal that is not written in full (`day == "2024-2-29"`), a date text beside a `Timestamp` (`at == "2024-02-29"`), a timestamp text beside a `Date`, or a number of more than 38 digits | BLOCKED PIE-B1003 `filter_predicate_not_admitted` | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| `sum` of a `Decimal(p, s)` value, a field or computed, over groups, JOIN rows, windows and earlier blocks | yes, exact or PIE-R3003 `decimal_overflow`, as a `Decimal` of `p + 19` digits, at most 38 | [Decimal sums](spec/duckdb-arrow-route-v1.md#decimal-sums) |
| A test of a computed value in a `where`, `on`, `having`, `qualify`, aggregate filter or `any(...)`, such as `amount + id > 3`, `year(day) == 2024`, `lower(note) == "f"` or `note like "a%"` | yes, written in stages where one stage cannot | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| Projected `+`, `-`, `*` or signs with `Int` or `Float` operands | yes for supported operands. Integer overflow, a non-finite Float result, or a nonzero product rounded to zero can fail with PIE-R3003. | [Arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic) |
| A `Float` `/` of a `Float` and another `Float` or an `Int` | yes, written in stages. A zero divisor fails with PIE-R3003 `float_division_by_zero`, a quotient outside binary64 with `float_overflow` and a non-zero dividend whose quotient rounds to 0 with `float_underflow`, where PostgreSQL fails | [Arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic) |
| `amount + 1` over the full signed range, `amount + k` with an Int parameter, or staged `amount + id + 1` | yes. If a static proof exceeds signed 64 bits the result uses the full signed domain. Execution checks intermediate overflow. | [Arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic) |
| Integer division and remainder (`amount / quantity`, `amount % 2`) | yes. Division truncates toward zero. A zero divisor under a non-NULL dividend fails with PIE-R3003 `int_division_by_zero`, and so does dividing the minimum signed integer by −1, without a detail. | [Arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic) |
| Decimal signs and exact addition, subtraction or multiplication of a Decimal with another Decimal, an `Int` or a number with a dot (`price * 0.0001`, `amount + 1.5`) | yes, each result of one type of at most 38 digits. A wider value fails with PIE-R3003 `decimal_overflow` | [Arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic) |
| Adding an `Int` and a `Float`, as in `id + Float(1.5)` | yes. DuckDB casts the integer to `DOUBLE` before adding. | [Arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic) |
| Several `duckdb.arrow` sources joined by `inner`, `left`, `right` or `full join`, whose `on` takes each test that a `where` takes, such as `r.kind == "open"` or `orders.amount < customers.id`. A source can be read twice through a row-input alias (`let c = customers`, then `inner join c on c.id == customers.id`). Supply one `DuckDBArrowInput` per input key | yes | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| A scalar operation over direct fields or group keys, including `year(day)`, `date_trunc("minute", at)`, `len(note)`, `coalesce(note, "")`, `same_value(a, b)`, `a if flag else b`, integer conversions and `sign` | yes for the listed signatures. Boolean calls can also filter source rows | [Scalar expressions](spec/duckdb-arrow-route-v1.md#scalar-expressions) |
| `cross join` and backward `asof inner join` or `asof left join` | yes, the asof JOINs also over an earlier table or query in [stages](spec/duckdb-arrow-route-v1.md#multiple-stages). DuckDB's `ASOF` picks the latest keys and time, and a JOIN back keeps all latest ties when the declared unique key is unchecked | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| Direct `Bytes` and `Json` fields and NULL tests | yes. `Bytes` also admits `==` and `!=`. `Json` preserves the validated UTF-8 text. Reading an object member or expanding an array into rows is unsupported. | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| `matches(text, pattern)` | yes, with DuckDB's native `regexp_matches` | [Scalar expressions](spec/duckdb-arrow-route-v1.md#scalar-expressions) |
| `like` and `not like` | yes, case-sensitive with `!` as the escape | [Scalar expressions](spec/duckdb-arrow-route-v1.md#scalar-expressions) |
| Statement time and rounding | UTC `now()`, `date_of(now())`, integer rounding of a Float and rounding of a Decimal | [Scalar expressions](spec/duckdb-arrow-route-v1.md#scalar-expressions) |
| `quarter`, `weekday`, `day_of_year`, `iso_year`, `iso_week`, `second`, `microsecond`, `months_between`, `add_months` and `date_trunc` with every unit | yes where `year(day)` is. An `add_months` or a week outside 1000-01-01 to 9999-12-31 fails with PIE-R3003 `date_out_of_range`, or for a `Timestamp` `timestamp_out_of_range` | [Calendar calls](spec/duckdb-arrow-route-v1.md#calendar-calls) |
| A `Duration`: `b - a`, `ts + minutes(30)`, `d + days(n)`, `date_bin(width, ts)`, `(b - a) / n`, `total_seconds(b - a)`, `sum(b - a)`, `avg(b - a)`, and one as a key, in a comparison or in a window | yes. A `Duration` past 999999999999.999999 seconds fails with PIE-R3003 `duration_overflow`, a moved time outside 1000-01-01 to 9999-12-31 with `timestamp_out_of_range` or `date_out_of_range`, a zero divisor with `duration_division_by_zero` | [Durations](spec/duckdb-arrow-route-v1.md#durations) |
| An `Instant`: `j - i`, `i + hours(2)`, `local(i, "UTC")`, `instant(ts, "UTC")`, and one as a key, in a comparison, in an aggregate or in a window | yes, from Arrow `timestamp[us, tz=UTC]`. A moved one outside its range fails with PIE-R3003 `instant_out_of_range` | [Instants](spec/duckdb-arrow-route-v1.md#instants) |
| A time zone other than `"UTC"`: `local(i, zone)`, `instant(ts, zone)`, `instant(ts, zone, "raise")` | yes, by the rules of the DuckDB in the wheel | [Instants](spec/duckdb-arrow-route-v1.md#instants) |
| Ranking, navigation and aggregate windows with `qualify` | yes on the supported inputs, keys and frames | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| Derived tables, local relations, uncorrelated subqueries and set operations | yes for supported stages. UNION, INTERSECT and EXCEPT keep ALL or DISTINCT, and take a `UUID`; `Bytes` and `Json` stand in UNION ALL alone. | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| Nested results (`collect`, `unnest`) and lists of one row (`len(c.xs)`, `sum(o.f for o in c.xs)`, `any(t for o in c.xs)`) | yes, with the meaning and the Arrow types of PostgreSQL. A nested key of a `group by` or a `select distinct` too | [Nested relations](language.md#nested-relations-collect-and-unnest), [Collected lists](spec/duckdb-arrow-route-v1.md#collected-lists) |
| Nonempty typed VALUES | yes with or without a physical Arrow input. Use `access=()` for a verified statement with no physical input. | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| Integer, `Float` and `Decimal` row arithmetic inside `sum`, `avg`, `count`, `min` or `max`, and integer arithmetic in a window key | yes in supported stages. Each intermediate operation must fit and is checked. | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| In a block of a staged statement (a JOIN stage, a read of another query, a `let`): `in` and `not in` lists, inclusive chains, `like`, nested scalar calls such as `coalesce(substr(note, 1, 2), "")`, a conditional with a `None` branch, `Date`, `Timestamp` and `Decimal` literals, and `Decimal` and `Float` `+`, `-` and `*` | yes, with the one-stage types, literal rules and checks | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| A refused node of a staged statement that one stage refuses too | BLOCKED with one blocker at the node itself, whose rule is that of the clause that holds it | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| `median(amount)` or `quantile(amount, 0.9)` | yes on a direct `Int`, `Float` or `Decimal` field, or on `Float(...)`. That of a `Decimal` is exact; that of an `Int` or a `Float` is a `Float`. | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| Filtered counts and integer sums, group `any` and `all`, ordered `first`, `last` and `string_agg` | yes on the supported inputs, but in a block with a JOIN `first`, `last` and the `any` and `all` of a group check PIE-S2334 | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| A `let` that renames a `group by` field, selected beside `count()`, or a key a `let` computes (`let y = year(day)`, then `group by y`) | yes, written in stages, also after a JOIN | [Multiple stages](spec/duckdb-arrow-route-v1.md#multiple-stages) |
| A `UUID` field or parameter in a condition or a row projection | yes: NULL tests, comparisons, chains, `in` lists, `same_value`, `coalesce`, `nullif` and conditionals. It is a `group by`, `order by`, DISTINCT and window key, and `count` and `count_distinct` take it. Another aggregate or a window value of one is BLOCKED PIE-B1003 | [Admission](spec/duckdb-arrow-route-v1.md#admission) |
| A source field of type plain `Decimal` or `Decimal(p, s)` with `p` above 38 | BLOCKED PIE-B1003 `field_type_not_admitted`, beside the contract's own blocker for that field | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| `--literal-policy bind-safe` | BLOCKED PIE-B1003 `literal_policy_not_admitted` | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| A `postgres.table` or `mysql.table` source under `--dialect duckdb` | BLOCKED PIE-B1001 `source_family_mismatch`, beside PIE-B1006 `requirement_conflict` | [Compile refusals](spec/duckdb-arrow-route-v1.md#compile-refusals) |
| `duckdb.arrow("")` or another argument that is not one non-empty string literal | check PIE-S2306 | [Sources and relations](language.md#sources-and-relations) |

Use the alpha [`duckdb_arrow` route](execution.md#duckdb-arrow-route) with
one `DuckDBArrowInput` per input key. UUIDs use Arrow `pa.binary(16)`
in network byte order or a `uuid.UUID` parameter. Results use `pa.uuid()`.
The route copies only the columns that the query reads, up to 1 GiB
across all inputs, and any number of rows. `resources=DuckDBArrowResources(...)`
raises that limit, DuckDB's memory limit of 2 GiB and its four threads
([resources](spec/duckdb-arrow-route-v1.md#resources)). Before the statement it checks
the `unique(...)` keys on which the query relies, with or without a JOIN,
and no other key (PIE-R2007 `source_key_duplicate`). An overflowing signed integer
sum fails with PIE-R3003. Output limits apply by batch and can stop a
read with PIE-R3004. Saved results, relay, jobs and R2 exclude this route.

## Offline warehouse SQL

[Snowflake, BigQuery, Trino and Redshift](spec/warehouse-sql-v1.md) accept
a read-only subset in files and schema 2 projects. Use a project contract
with `target.release` set to `"offline"` and preserve literals. A VERIFIED
project document covers SQL generation only. `capabilities` reports
`unsupported` for execution and result reading. No service version has
been qualified.

| Feature | Boundary |
| --- | --- |
| [Queries and models](spec/warehouse-sql-v1.md#expressions-and-queries) | Use joins, groups, direct model measures such as `count()`, bounded integer arithmetic and [integer sums](spec/warehouse-sql-v1.md#integer-totals). Text sorts by UTF-8 bytes. Use a constant limit and resolve ties that could change the page. On Redshift a full join takes only equalities between its two inputs. |
| [Backward ASOF](spec/warehouse-sql-v1.md#backward-asof-joins) | One inner or left match to a table, with 1–32 direct equality keys, two `Date` fields and the required unique key. A NULL key or date cannot match. A left join retains unmatched rows. Put any other join in a separate table or query. |
| [Windows and filters](spec/warehouse-sql-v1.md#navigation-aggregates-and-window-filters) | Named or inline windows support ranking, navigation and moving aggregates. Use an ordered `rows` frame for a moving total across all four dialects. On Snowflake its offsets add up to at most 999. Only one window of a query may depend on the order of tied rows. `qualify` filters before DISTINCT, sorting and limiting. [Redshift rank](spec/warehouse-sql-v1.md#ranking-windows) needs a proven input row bound. |
| [Query parameters](spec/warehouse-sql-v1.md#query-parameters) | Projects accept `Int`, `Bool`, `Text` and `Date`, optionally nullable, in projections and comparisons. Follow `parameter_uses` in SQL order, once per emitted occurrence. Use constants for limits and window offsets. |
| [Literal graphs](spec/warehouse-sql-v1.md#literal-graphs) | Use the literal bounds [above](#changes-and-recursive-relations) with one to four nullable integer components. Text components and table walks are refused. |

These targets have no data-rule SQL or `emit-change`. See the
[limits](spec/warehouse-sql-v1.md#limits-and-artifacts) for other
refusals, including automatic literal binding and authored set operations.

## Platforms and qualification

The [support matrix](spec/support-matrix-v1.md) sets the supported
combinations. A native wheel for a platform establishes installability.
Check the relevant evidence before choosing an execution route.

| Question | Where to check |
| --- | --- |
| Which wheel can I install? | [Interpreters and platforms](spec/support-matrix-v1.md#interpreters-and-platforms). Use GIL-enabled CPython 3.13 or later. Linux x86-64 compiler and CLI coverage includes 3.13 and 3.14. Windows x86-64 is compile-only on 3.13. macOS arm64 and Linux aarch64 remain unverified. |
| Which engine can I target? | [Database releases and build identities](spec/support-matrix-v1.md#targets-and-accepted-releases). Project contracts name an exact target. |
| Can I execute or save results? | [Execution routes](spec/support-matrix-v1.md#execution-routes) and [features by target](spec/support-matrix-v1.md#features-by-target). Execution evidence is for Linux x86-64 on CPython 3.13.13. Saved results, jobs and recovery have additional restrictions. |
| How are never-`None` fields and keys verified? | [Premise verification](execution.md#premise-verification). PostgreSQL and MySQL prove what the query relies on from the catalog, or with `verify="data"` from the data. DuckDB and SQLite have route-specific checks. |
| Can I use an extra or the editor? | [Interop pins](interop.md#installing), [editor support](editor-lsp.md) and [platform-specific restrictions](spec/support-matrix-v1.md#interpreters-and-platforms). The Python compile API has a [separate contract](spec/python-compile-api-v1.md). |
