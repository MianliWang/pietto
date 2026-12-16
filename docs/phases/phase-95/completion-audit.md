# Script review results

The [offline report](route.md) covers four SQL dialect profiles.
[Binary tests](../../../tools/pietto-review/tests/effects.rs) check
positions, quoted names, DML with and without filters, nested effects,
multiple DDL operations, rename and conflict forms, COPY, MERGE,
trigger bodies and transaction control. INSERT column order and VALUES
widths survive without exposing literal rows. The report flags differing
widths even when the parser accepts the statement.

An unfinished statement, a COPY STDIN payload or a parser limit cannot
leave a partial list for a downstream reviewer. The original input stays
intact. No command applies a database change. The installed compiler
also checks [change blocks](../../language.md#change-blocks) in ordinary
files. We compared query emission with and without a change. In the
project report only the input size and digest changed. Invalid statements
failed as a group. Selecting a change as an executable query failed.

A test harness applied the seven emitted statements to disposable
PostgreSQL 18.6, MySQL 8.4.12, DuckDB 2.0.1 and SQLite 3.53.1 instances.
It created a table, added and renamed a nullable column, inserted a row,
updated a Boolean and text with an apostrophe, deleted a second row with
a NULL and dropped the table. The harness checked intermediate results.
The compiler had no connection. These observations cannot establish
object identity or row counts in another environment.

## Handoff

Check [effective access](../phase-96/route.md) independently. A change
runner would need decisions on target identity, privilege separation,
transaction scope, ambiguous outcomes and recovery. Preserve the existing
owner of each migration.
