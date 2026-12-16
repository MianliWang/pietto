# Legacy report trial results

The [offline pilot](route.md) covers a compiled dbt-postgres view and
selected plain queries on four targets. The compiler and wheel have no new dependency.
The separate workspace pins sqlparser 0.64.0 with its standard library
feature. Recheck both recognized and refused cases on any parser update.

## Inventory

Two scans of each directed corpus produced identical inventories. Each
entry retained the digest of its original bytes. Native observations
come from previously executed synthetic examples on each target. The
last column counts syntax errors on the native engine that the scanner
still reported as `parsed_unbound`.

| Target | Inputs | Native success | Of those, recognized | Syntax errors recognized |
| --- | ---: | ---: | ---: | ---: |
| PostgreSQL | 80 | 63 | 62 | 2 |
| MySQL | 83 | 66 | 64 | 4 |
| DuckDB | 97 | 81 | 77 | 1 |
| SQLite | 94 | 75 | 72 | 1 |

These are directed examples including invalid SQL. They give no estimate
of migration success. Inventory also recognizes statements that fail at
binding or execution. It cannot justify automatic conversion, a language
version fallback or a database switch.

## Candidate review

A local dbt 1.12.8 build with dbt-postgres 1.11.0 supplied a v12 manifest,
a model with a single literal `source` call and its compiled file. The
paired SQL and dbt inputs produced identical Pietto, contract and generated
SQL. Input files remained unchanged across successes and refusals.
[Process tests](../../../tools/pietto-review/tests/import.rs) cover drift,
refusal cleanup, human edits and the same candidate through the review
adapter. Graph, token and conversion tests run with the tool.

On a disposable PostgreSQL 18.6 instance, we compared the two versions of
the [order count](../../../tools/pietto-review/IMPORT.md#try-one-report)
and seven other synthetic reports. These exercise direct projection,
renaming, filtering, integer boundaries, NULL tests, grouping and a
global count over no matches. We used two populated snapshots with duplicates
and signed limits, empty input, then nullable quantities for the five
reports whose contracts permit them. All 32 original/generated pairs
matched on ordered column labels and PostgreSQL type codes and the
multiset of rows. The count reports also matched independent expected
rows. Two identical qualifying lines for order 1 gave `(1, 2)`.
The server and its network were removed after the run.

## Expanded plain SQL comparisons

The owner separately approved wider PostgreSQL queries and direct
projections for three more targets. The dbt path still requires one
view, one literal `source` call and one table occurrence without `WITH`.
The following observations concern plain SQL.

On PostgreSQL 18.6, 30 queries across seven synthetic snapshots gave
210 matching pairs. The CLI reproduced the same 30 generated SQL files
byte for byte with contracts listing only referenced sources.
We compared output labels in order, PostgreSQL type
codes and row multiplicities. All 77 ordered comparisons also matched
on ordering keys and rows within ties. The cases include inner and left
joins, a self-join, three tables, multiple equality keys, filters joined
by `AND`, integer aggregates and sorting. Snapshots include empty inputs,
missing matches, NULLs, repeated rows and integer boundaries.

For example, `WHERE o.qty >= 3` following a left join removes unmatched
customers. `WHERE o.customer_id IS NULL` can keep them. The importer
retains those filters in place. The same test set also produced six
refusals. Two right-side column counts after a left join failed the
project check because the join could repeat rows (`PIE-S2333`).
The other four used an extra inequality in `ON`,
`DESC NULLS LAST`, a bigint sum or a wildcard projection.

A second comparison used the [example contracts](../../../examples/projects).
Each pair ran on empty data, one row, a populated input, the reversed
input and the input repeated twice. All matched on output labels,
driver-reported types and multisets of rows. SQLite's cursor supplies
no result type codes, so its type comparison gives no independent
evidence about storage.

| Target | Queries | Snapshots per query | Matching pairs |
| --- | ---: | ---: | ---: |
| PostgreSQL 18.6 | 10 | 5 | 50 |
| MySQL 8.4.12 | 5 | 5 | 25 |
| DuckDB 2.0.1 | 5 | 5 | 25 |
| SQLite 3.53.1 | 5 | 5 | 25 |

Each target exercised column selection, aliases, repeated columns,
reordering and quoting. DuckDB used the same Arrow data for the
original registration and the compiler's input layout. PostgreSQL
also exercised a left self-join and four CTE reports, including chained
definitions, a reused block and a filter over an aggregate. These
synthetic comparisons establish no success rate for existing projects.

## Checks against other reports

We compiled the installed dbt 1.12.8 starter project offline with
dbt-postgres 1.11.0. We filled in the project and profile names, keeping
both original models and their schema tests unchanged. Inventory linked
the second model to the first. The manifest also has uniqueness and
non-null tests on each model's ID. Both conversion attempts stopped
at `dbt_configuration` and wrote no project. The first model builds a
table with a NULL row, and the second reads that model through `ref`.
Converting a projection alone would leave the materialization, the
reader and all four tests unresolved. No model or test ran on a server.

We also split the named reports in the existing
[PostgreSQL](../../../tests/fixtures/golden/emit_sql_join_mvp.sql) and
[MySQL](../../../tests/fixtures/golden/emit_mysql_join_mvp.sql) fixtures,
supplying example contracts adapted to the referenced tables. All 30
statements parsed. Only two PostgreSQL reports and no MySQL reports
produced candidates, both before and after the spelling fixes. These
are teaching and compiler examples. They do not measure operator time
or production coverage.

## Keyword and whitespace comparisons

The old tool could turn a PostgreSQL postfix null test into a column
rename. On quantities 2 and 9 the original returned two false values.
The candidate returned 2 and 9. We used `pg_get_keywords()` on PostgreSQL
18.6 and checked unquoted names in different positions, including bare
labels and labels after `AS`. Of 3,054 directed inputs covering 494
keywords, separators and numeric boundaries, 1,521 produced candidates.
All matched the original labels, type codes and row multisets. Eleven
additional reports matched on three snapshots each, including requested
ordering. In a separate test of [repeated CTE references](../../../tools/pietto-review/IMPORT.md#check-which-rows-survive-a-join),
the inner, left and repeated left joins gave 4, 5 and 9 rows respectively
on both paths.

For MySQL 8.4.12 we compared conversion decisions with native observations
from 11,730 keyword, quoting and dot-placement cases. The revised tool
refused 1,488 invalid inputs and nine clock expressions previously
mistaken for columns. It retained the same generated SQL for all 5,525
previously accepted matches. Another 2,901 valid cases remain outside
the trial. The cases include repeated statements in different roles.

On DuckDB 2.0.1 and SQLite 3.53.1, we compared 84 spellings at four
positions per engine against a synthetic integer column. The revised
tool refused the 27 DuckDB and four SQLite cases that failed or changed
meaning. These included unquoted `ISNULL`. We also checked whitespace
separately. In DuckDB a Unicode line separator at the end of an alias
could silently disappear from the converted label. Inventory still
reported the same results on the original 354 parser examples.

## Filter and outline review

We compared 306 filtered reports against their generated SQL on six
synthetic inputs each. The inputs included empty, singleton, populated,
reversed, doubled and all-NULL measures. The 1,836 pairs matched on
column labels, driver type codes where available and row multiplicity.
The ordered PostgreSQL example also matched on order. The queries used
nullable integers, reversed comparisons, unary signs, signed boundaries,
NULL tests and nested combinations of `AND` and `OR`.

| Engine | Reports | Comparisons |
| --- | ---: | ---: |
| PostgreSQL 18.6 | 71 | 426 |
| MySQL 8.4.12 | 69 | 414 |
| DuckDB 2.0.1 | 83 | 498 |
| SQLite 3.53.1 | 83 | 498 |

PostgreSQL and MySQL still refuse the most negative signed 64-bit
literal during emission. The other engines included both operand
orders for it. [Proposal tests](../../../tools/pietto-review/tests/actions.rs)
check repeated CTE inputs, implicit and explicit sort options and the
binding of the source outline to the review digest.

## Generated reports

After 0.2.7, the same five synthetic reports were re-imported from
hand-written and generated SQL. They cover a filter, grouped counts,
filtered counts, a left join and a sum. A candidate had to pass project
checking and SQL emission. Counts include repeated SQL from different tools.

| Original SQL | Candidates before | Candidates after |
| --- | ---: | ---: |
| PostgreSQL, six variants per report | 15/30 | 25/30 |
| DuckDB, three variants per report | 1/15 | 2/15 |
| Distinct pairs of dialect and SQL text | 12/41 | 23/41 |

The PostgreSQL set comprised manual SQL, Pietto, PRQL, Malloy, Cube and
a SQLGlot round trip. DuckDB used manual SQL, PRQL and Malloy.
PostgreSQL accepted all five Pietto inputs after the expanded translation.
Some casts, joins and sums still failed. DuckDB conversion still stops at
one input with direct columns and selected filters.

Each accepted pair ran against five populations on its original engine,
including empty inputs, NULL, repeated rows, missing join partners and
integer boundaries. All 125 PostgreSQL 18.6 and 10 DuckDB 2.0.1 comparisons
agreed on output labels, driver type codes and row multiplicities. For
ordered reports the count sequence agreed, allowing ties. The tests cover
only these inputs and do not estimate success on an unseen repository.
See the [end-to-end cases](../../../tools/pietto-review/tests/import.rs)
for supported shapes and refusals.

## Handoff

The pilot has no permission to run arbitrary input SQL. These controlled
tests leave production data, server settings, policies, materialization
and downstream behavior unverified. No representative private legacy
repository or human migration timing was available. Evaluate a permitted
held-out project and its readers before expanding to another feature,
engine version or provider. Keep manual edits and the original pipeline
until a separate decision to switch.
