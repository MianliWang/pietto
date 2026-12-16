# Legacy report trial results

The [offline pilot](route.md) covers a compiled dbt-postgres view and
plain PostgreSQL queries. The compiler and wheel have no new dependency.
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

## Handoff

The pilot has no permission to run arbitrary input SQL. These controlled
tests leave production data, server settings, policies, materialization
and downstream behavior unverified. No representative private legacy
repository or human migration timing was available. Evaluate a permitted
held-out project and its readers before expanding to another feature,
engine version or provider. Keep manual edits and the original pipeline
until a separate decision to switch.
