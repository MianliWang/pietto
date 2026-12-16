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

## Handoff

The pilot has no permission to run arbitrary input SQL. These controlled
tests leave production data, server settings, policies, materialization
and downstream behavior unverified. No representative private legacy
repository or human migration timing was available. Evaluate a permitted
held-out project and its readers before expanding to another feature,
engine version or provider. Keep manual edits and the original pipeline
until a separate decision to switch.
