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
intact. No command applies a database change. The installed compiler and
read-only execution routes have unchanged input grammars.

## Handoff

Check [effective access](../phase-96/route.md) independently. A change
runner would need decisions on target identity, privilege separation,
transaction scope, ambiguous outcomes and recovery. Preserve the existing
owner of each migration.
