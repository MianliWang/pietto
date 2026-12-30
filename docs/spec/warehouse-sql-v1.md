# Offline SQL for Snowflake, BigQuery, Trino and Redshift

**Source checkout, after 0.2.9.** These four targets compile read-only
tables and queries. The compiler reads local files and explicit inputs.
It never opens a warehouse connection, tests a credential, transfers rows
or submits the result. No service version has been qualified. The
[execution routes](support-matrix-v1.md#execution-routes) are unchanged.

## Try it

Use a [local build](../development.md#install-from-a-checkout) from this
checkout. In the [example](../../examples/projects/bigquery/sales.pietto)
the query `grouped` counts sales with known amounts and finds each
region's largest amount and total. Run from the repository root.

```bash
pietto emit-sql examples/projects/bigquery/sales.pietto --dialect bigquery
pietto emit-sql --project examples/projects/bigquery --module sales.pietto \
    --kind query --name grouped --dialect bigquery --emission-contract contract.json \
    --format text
```

The first command gives both statements. The second binds the selected
query to a [physical contract](../../examples/projects/bigquery/contract.json).
To inspect column types and inputs, use `--format json` or Python.

```python
import json
from pietto.compiler import compile_sql

result = compile_sql(
    "examples/projects/bigquery", module="sales.pietto", kind="query",
    name="grouped", dialect="bigquery", emission_contract="contract.json",
)
doc = json.loads(result.document)
if result.status == "VERIFIED":
    print(doc["sql"])
else:
    print(doc["cli_errors"], doc["blockers"], doc["diagnostics"])
```

Use `pietto capabilities` with the same selector and contract to check
one query without disclosing its SQL. Execution and result reading are
`unsupported`. A successful report covers compilation only.

## Choose the target

Use the same name for `--dialect`, the connector's prefix and a project
contract's `target.family`. The last four columns list project storage kinds.

| Dialect | Source expression | `Int` | `Text` | `Bool` | `Date` |
| --- | --- | --- | --- | --- | --- |
| `snowflake` | `snowflake.table("analytics.shop.sales")` | `NUMBER(19,0)` | `VARCHAR` | `BOOLEAN` | `DATE` |
| `bigquery` | `bigquery.table("example-project.shop.sales")` | `INT64` | `STRING` | `BOOL` | `DATE` |
| `trino` | `trino.table("analytics.shop.sales")` | `BIGINT` | `VARCHAR` | `BOOLEAN` | `DATE` |
| `redshift` | `redshift.table("analytics.shop.sales")` | `BIGINT` | `VARCHAR` | `BOOLEAN` | `DATE` |

For `Decimal(p, s)`, use 1–18 digits and 0–9 places, with `s <= p`.
Use domain `decimal` and put the exact precision and scale in
`storage.kind`. For `Decimal(12, 3)`, the spelling is `NUMBER(12,3)` on
Snowflake, `NUMERIC(12,3)` on BigQuery and `DECIMAL(12,3)` on Trino and
Redshift. Output `logical_type.parameters` includes `precision` and `scale`.
A bare Decimal has no such evidence. The range fits even the narrower
[Redshift numeric storage](https://docs.aws.amazon.com/redshift/latest/dg/r_Numeric_types201.html)
and the scale of [BigQuery NUMERIC](https://docs.cloud.google.com/bigquery/docs/reference/standard-sql/data-types).

The argument is a nonempty string literal with one to three components.
A file reads table and field names as written. In a schema 2 project
the contract supplies `relation.namespace` (one or two components) and
`relation.name` (one). A bare name must match the last component.
A qualified name must match the full path.

Use ASCII names of 1–127 bytes, starting with a letter or underscore and
continuing with letters, digits or underscores. BigQuery also admits interior
dashes in the project part of a three-part path. Use a valid project ID
and dataset for the service. Pietto emits
[GoogleSQL paths](https://docs.cloud.google.com/bigquery/docs/reference/standard-sql/lexical)
in backticks. Other targets double-quote each part.
[Snowflake](https://docs.snowflake.com/en/sql-reference/identifiers-syntax)
uses the exact quoted spelling. For an object created by an unquoted
statement this often means an uppercase physical name. Use ordinary
case-sensitive quoted name resolution. Column names must be distinct
after ASCII case folding on [Trino](https://trino.io/docs/current/language/reserved.html)
and BigQuery. Use lowercase names throughout on
[Redshift](https://docs.aws.amazon.com/redshift/latest/dg/r_names.html).

### Project binding

Start with the example's `pietto.emission-contract.v1`. Set
`target.release` to `"offline"`, `environment` and each source's `premises`
to empty lists and `scan` to `"relation_rows"`. Map each field exactly
once by its zero-based `ordinal` and logical `name`, with the physical
spelling in `column`. Use the storage kind above and one of the domain
kinds `int64`, `utf8`, `boolean` and `date` respectively. Match `nullable`
to the declared type. The compiler checks the binding of every entry, even
if the statement reads only some of them. A supplied contract is also
checked for [physical lineage](lineage-v1.md).

The physical table must provide the declared types, domains, nullability
and keys. Keep integers and counts in signed 64-bit range, dates in the
Pietto date range and text in valid UTF-8 without padding or implicit
normalization. A wider physical number such as `NUMBER(19,0)` still
needs the `int64` domain. The compiler cannot verify stored values
or service settings offline.

## Expressions and queries

- Use direct columns, aliases, comparisons, `and`, `or`, `not` and tests
  for `None`. Filter rows with `where` and groups with `having`.
  A conditional such as `1 if active else 0` needs a Boolean test and
  two results of the same type. Use signed 64-bit integers, exact
  decimals within the limits above, Booleans and short text literals.
- Use `coalesce(amount, 0)` with an integer column and an integer
  constant. It fills NULLs, including those introduced by an outer
  join. The project reports a non-null result even when an equivalent
  conditional has a conservatively nullable type.
- For integer `+`, `-` and `*`, every intermediate result must fit
  signed 64 bits. The compiler checks ranges from integer constants
  and conditional branches, treating a column as the full integer
  domain. `(7 if active else -2) * 100` is admitted. `id + 1` and
  `(id + 1) - 1` are refused because the first addition can overflow.
  Multiplying a nullable integer by zero still gives NULL on a NULL row.
- Compare a `Date` column to an ISO date such as `sold <= "2024-02-29"`.
  The SQL specifies the [Snowflake date format](https://docs.snowflake.com/en/sql-reference/functions/to_date)
  or uses a [typed DATE literal](https://trino.io/docs/current/language/types.html#date).
  For a price, write `price > Decimal("1.23")`. The comparison is exact.
- A range such as `1 <= id <= 10` needs a direct column in the middle.
  Use `in` or `not in` with a direct column and 1–128 non-NULL literals,
  for example `region not in ("A", "a ", "é")`. A NULL input gives
  UNKNOWN in either case. For [Redshift](https://docs.aws.amazon.com/redshift/latest/dg/r_in_condition.html)
  the text and Boolean cases use equality comparisons joined by `OR`.
- Use inner, cross, left, right or full joins. An outer join needs a
  direct equality between the two inputs, alone or under `and`.
  A self-join keeps separate bindings for the two uses of the table.
  For the last eligible match by date, use a [backward ASOF join](#backward-asof-joins).
- Group by columns. Use `count()`, `count(field)`, single-argument
  `count_distinct`, `min` and `max` of integers, specified decimals or dates,
  and [integer totals](#integer-totals) over columns or conditional weights.
  An explicit-module project also admits `select distinct`. With text,
  use an ungrouped projection of columns for this operation.
- Sort by fields or projected names. SQL spells out the position of
  NULLs. Sort on enough keys to resolve ties when taking a page.
  Use a constant `limit` of at most 2,147,483,647.
- Use [windows](#ranking-windows) to rank rows, inspect neighbors and
  calculate moving totals. Filter window results with `qualify`.
- A reader of an earlier relation uses a CTE. A statement has at most
  64 steps, 32 joins and 1,024 projections per step, and at most 1,000,000
  bytes of SQL. Expression and project limits can cause an earlier refusal.
- A [model request](request-v1.md) can use a direct measure such as
  `count()` with these operations. Its `measures` metadata keeps the
  group keys and each output's additivity and overlap keys.

Pietto compares, groups and orders text by its UTF-8 bytes. Grouping
also keeps the original column available for projection. The target
conversions are [Snowflake TO_BINARY](https://docs.snowflake.com/en/sql-reference/functions/to_binary),
[GoogleSQL CAST AS BYTES](https://docs.cloud.google.com/bigquery/docs/reference/standard-sql/conversion_functions),
[Trino to_utf8](https://trino.io/docs/current/functions/string.html)
and [Redshift TO_VARBYTE](https://docs.aws.amazon.com/redshift/latest/dg/r_TO_VARBYTE.html).
Text literals containing punctuation, backslashes or non-ASCII characters
use hex encoding of their UTF-8 bytes. NUL and literals over 16 KiB are refused.

## Backward ASOF joins

Use one `asof left join` or `asof inner join` to a stored table with one
to 32 direct equality keys and a pair of `Date` fields. Each key
must have the same type on both sides. Declare the
[required unique key](../language.md#backward-asof-join) on the right.
For example, give `prices` the key `unique(product_id, valid_from)` and write

```pietto
query order_prices:
    from orders
    let price = prices
    asof left join price on orders.product_id == price.product_id and orders.ordered_at >= price.valid_from
    select order_id = orders.id, price_cents = price.amount_cents
```

For each key the SQL finds the distinct non-NULL start dates and uses
`LEAD` to find the next start, if any. The order date must fall on or
after the start and strictly before the next one. A second read joins
the selected date and keys back to the prices. It preserves the
multiplicity of both inputs, including ties if the stored data breaks
the declared key. A NULL key or date never matches. A left join keeps
orders with no applicable price. An inner join discards them.

## Literal graphs

A [literal walk](../language.md#recursive-relation-lets) has the same
meaning as its checked integer rows. Try
`pietto emit-sql examples/queries/reachable.pietto --dialect trino`.
The diamond and cycle in that graph produce `1, 2, 3, 4`, each once.
For a schema 2 project without stored tables, give the contract an empty
`sources` list.

In files and projects the compiler expands `recursive union distinct`
or `recursive union all limit N` before emitting SQL. Use one to four
integer components, each optionally nullable. With `as distances`,
DISTINCT gives shortest distances over the whole literal graph. ALL
reports only the vertices reached within the bound. With `all limit N
as paths` for N up to twelve, shorter paths have NULLs in unused columns.
The same targets can use typed `values` over `Int` and `Int | None`.
Each input holds
up to 1,000 rows within the statement size limit. The SQL casts every
cell, including NULL, and retains repeated paths with `UNION ALL`
([Snowflake](https://docs.snowflake.com/en/sql-reference/operators-query),
[BigQuery](https://docs.cloud.google.com/bigquery/docs/reference/standard-sql/query-syntax#set_operators),
[Trino](https://trino.io/docs/current/sql/select.html#set-operations),
[Redshift](https://docs.aws.amazon.com/redshift/latest/dg/r_UNION.html)).
The four offline targets refuse table-backed recursion and literal
walks with a Text component.

## Integer totals

Use `total = sum(amount)` over a direct `Int` column or
`paid = sum(1 if active else 0)` with a Boolean column and two
integer constants. The latter keeps groups in which no row is active.
An empty input or all-NULL input gives zero. As for `count()`, require at most
9,223,372,036,854,775,807 rows per group, including any fan-out. Under
that premise even the sum of absolute values fits in 38 decimal digits.
The compiler widens before summing, so cancellation cannot overflow an
intermediate signed integer. It checks the final signed 64-bit range.
A total outside that range can fail a statement even for a group later
dropped by `having` or `limit`.

- [BigQuery SUM](https://docs.cloud.google.com/bigquery/docs/reference/standard-sql/aggregate_functions#sum)
  uses `BIGNUMERIC` before the cast to `INT64`.
- [Trino SUM](https://trino.io/docs/current/functions/aggregate.html)
  and [Redshift SUM](https://docs.aws.amazon.com/redshift/latest/dg/r_SUM.html)
  use `DECIMAL(38,0)` before the cast to `BIGINT`.
- [Snowflake integer aliases](https://docs.snowflake.com/en/sql-reference/data-types-numeric)
  can hold more than 64 bits. The SQL uses `NUMBER(38,0)`, divides
  by one for an in-range total and [by zero](https://docs.snowflake.com/en/sql-reference/functions/div0)
  for an out-of-range total, then returns `NUMBER(19,0)`.

## Ranking windows

Select `row_number()`, `rank()`, `dense_rank()` or `ntile(n)` with an inline
`window(...)` or a named window. Order by one or more columns and optionally partition
by columns. The [usual tie rules](../language.md#rows-that-tie-in-an-order)
apply. For example, with a unique `id`, use
`seq = row_number() window(partition by region order by amount desc, id)`.
To give equal amounts the same rank, leave `id` out and use
`place = dense_rank() window(partition by region order by amount desc)`.
Text keys use the same UTF-8 bytes as the final sort. The window order
does not order the result. Add `order by` to the query when needed.

Keep partition sizes within signed 64-bit range.
[Redshift RANK](https://docs.aws.amazon.com/redshift/latest/dg/r_WF_RANK.html)
returns a signed 32-bit integer. For this function on Redshift, the
compiler requires proof of at most 2,147,483,647 input rows. Use literal
rows, an earlier relation with a constant `limit`, or a single total.
Another join can multiply the input and discards the bound. A `limit`
on the ranking query itself applies too late. This narrower bound does
not apply to `row_number()` or `dense_rank()`.

## Navigation, aggregates and window filters

Use `lag(field)` and `lead(field)` to visit the previous or next row.
The optional second argument is an offset from zero to 2,147,483,647.
The optional third argument is `None` or an integer, Boolean or text
literal of the field's type. This default applies only when the row is
absent. A NULL value in an existing row stays NULL.
[Redshift LAG](https://docs.aws.amazon.com/redshift/latest/dg/r_WF_LAG.html)
has two arguments, so the SQL checks for a missing row with a second
window over a non-NULL constant.

Use `first_value(field)`, `last_value(field)` or `nth_value(field, n)`
for a value inside a frame. These calls need an order. Navigation keeps
NULLs and counts positions from the start. Positions and `ntile` counts
are integers from one to 2,147,483,647.
[Snowflake NTH_VALUE](https://docs.snowflake.com/en/sql-reference/functions/nth_value)
has a maximum position of 1,000.

For aggregate windows use `count()`, `count(field)`, `sum` of an integer
field, or `min` and `max` of an integer, specified decimal or date field.
The [integer total](#integer-totals) rules apply to each frame, including
the zero result for an empty or all-NULL frame.

```pietto
query neighbors:
    from sales
    let w = window(partition by active order by id)
    let around = window(partition by active order by id rows between 1 preceding and 1 following)
    select:
        id
        seq = row_number() window w
        prior = lag(amount, 1, 0) window w
        total = sum(amount) window around
    qualify seq <= 3
    order by id
```

Here `id` must resolve ties in each partition. The total for row three
includes row four when it exists. The compiler applies `qualify` after
the windows and before `distinct`, the final sort and the limit. A
window used only in the predicate stays out of the result columns.
The SQL uses an outer `WHERE` for all four targets.

- Use `rows` with an order and constant offsets from zero to
  2,147,483,647. A whole-partition frame also works without an order
  for aggregates. Frame exclusions other than `no others` are refused.
- Without an explicit frame, aggregate and frame navigation windows
  include rows from the start through the current row and its peers.
  With no order every row is a peer. Offset-free `groups` and `range`
  have the same peer boundaries. Whole partitions use `ROWS` when ordered.
- For a partial peer frame, [BigQuery](https://docs.cloud.google.com/bigquery/docs/reference/standard-sql/window-function-calls)
  needs one numeric order key.
  [Snowflake](https://docs.snowflake.com/en/sql-reference/functions-window-syntax)
  and [Trino](https://trino.io/docs/current/functions/window.html) use
  explicit `RANGE`. For [Redshift](https://docs.aws.amazon.com/redshift/latest/dg/c_Window_functions.html),
  choose an explicit `rows` frame or the whole partition.

## Query parameters

In an explicit-module project, declare typed inputs in the
[query header](../language.md#query-header-parameters-in-explicit-module-projects).
Use `Int`, `Bool`, `Text` or `Date`, optionally nullable. Every declaration
needs a supported type, including unused parameters. For example,

```pietto
query recent(low: Int, enabled: Bool):
    from sales
    where id >= low and active == enabled
    select id, cutoff = low
    order by id
```

Read these parameters in projections and comparisons. Use constants
for limits, frame offsets and navigation arguments. An SQL placeholder
represents one emitted read. Read `parameter_uses` in SQL order, even
when the same parameter appears several times. In the example the
declaration ordinals are `0, 0, 1` and the server indices are `1, 2, 3`.

- [BigQuery](https://docs.cloud.google.com/bigquery/docs/parameterized-queries),
  [Snowflake](https://docs.snowflake.com/en/sql-reference/bind-variables)
  and [Trino](https://trino.io/docs/current/sql/prepare.html) use
  positional `?` placeholders. [Redshift](https://docs.aws.amazon.com/redshift/latest/dg/r_PREPARE.html)
  uses `$1`, `$2`, and so on. All four use explicit casts.
- The consumer supplies a typed value in the declared domain for each
  use, including a typed NULL when allowed. The physical types are the
  [storage types](#choose-the-target) above, with an explicit
  [Redshift text width](https://docs.aws.amazon.com/redshift/latest/dg/r_Character_types.html)
  of `VARCHAR(65535)`. Keep Redshift values within 65,535 UTF-8 bytes.
  Pietto never submits or binds these values.
- The shared limit is [10,000 placeholders](https://docs.cloud.google.com/bigquery/quotas)
  per statement. The artifact and SQL size limits also apply.

## Limits and artifacts

Use `--literal-policy preserve` with the default `--rewrite-rules v2` or
`off`. SQL and the echoed inputs can contain sensitive values. Keep them
within the same access boundary as the project. Unsupported forms include
automatic binding of literals, arithmetic with unproved ranges, sums of other computed or
decimal values, `ignore nulls`, `from last`, frame offsets with
`groups` or `range`, unkeyed ASOF, source-backed recursion and authored
set operations. The compiler refuses these shapes
without emitting a statement for the refused owner. Data-rule SQL and
`emit-change` are unavailable for these targets.

The [single-file envelope](cli-json-v1.md#emit-sql-result) is unchanged.
A successful project result has `format: "pietto.warehouse-sql.v1"`,
`status: "VERIFIED"`, the offline `target`, `request` (owner, trusted
sources, contract and literal policy), `sql`, ordered `columns` (`ordinal`,
`label`, `logical_type`, `nullable`), `requirements: [{"kind":"offline_only"}]` and
`diagnostics`. Each `parameter_uses` item gives the zero-based `use`,
`owner` with kind `parameter` and zero-based declaration `parameter`,
one-based `server_index`, `physical_type` and the placeholder's UTF-8
byte `range` with inclusive `start` and exclusive `end`. With no reads
this array is empty. `fixed_values` and `ranges` remain empty.
Existing model metadata and the request owner and source records
are preserved where applicable. Failures use the project's
[ordinary failure envelope](project-cli-json-v2.md#emit-sql-result).
A batch contains the corresponding single-owner documents. Select
`--kind query` or `--kind table` when a project also contains data checks.

## Evidence

[Public tests](../../tests/test_sql_warehouse.py) exercise both input
modes, CLI and Python, requests, refusals and physical mappings.
The portable numeric subset also runs unchanged against local SQLite,
including NULLs, duplicate matches, joins and aggregate results.
From the repository root with the checkout's wheel installed, run
`python -I scripts/verify_warehouse_sql.py` to compare both compilation
paths and check conditional totals, arithmetic, integer defaults,
rankings, navigation, moving aggregates, window filters and paging
against a Python calculation. Use `--dialect redshift` for one
target. The script requires an offline result for each statement in
source order. It runs the emitted SQL unchanged in memory, using only
synthetic data. The default covers zero to four rows, and `--max-rows 6`
also exercises the five-row limit before ranking. It cannot check
server parsing or vendor overflow behavior.

An offline cross-check parsed each dialect with SQLGlot 30.41.0 and
ran adapted statements locally on DuckDB 2.0.1. It compared results
with independent Python calculations for 1,536 query cases and 3,400
predicate cases. Both entry points also produced identical statements
for 496 literal graph cases, checked against independent graph walks.
The adaptations bind local tables and implement the
corresponding byte conversions and fixed-precision types.
A separate offline check parsed the five verification queries and
both ASOF joins in each dialect. With local table quoting, DuckDB
matched an independent calculation for 2,609 orders and 2,622 prices
across 256 synthetic groups, including missing dates and shared starts.
These checks do not establish service compatibility or performance.
