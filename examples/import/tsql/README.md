# Review a SQL Server report for PostgreSQL

A warehouse bills each order line with a quantity of two or more. Two lines
can look identical and both must count. This offline exercise shows how to
catch a missing line before replacing the report.

Use Pietto 0.2.10 from the [repository root](../../README.md#get-the-files) in
one Linux shell. The temporary directory needs a
[file system that `convert` can write to](../../../docs/import.md#try-one-report), such as ext4 or tmpfs.
The SQL and CSV files are synthetic. No step connects to a database.
The import commands are alpha. No SQL Server has run an original report in
Pietto's tests, so the comparison of saved rows below is part of each migration.

## Inventory the script

```sh
work=$(mktemp -d)
mkdir "$work/sql"
contract=examples/projects/postgres/contract.json
cat > "$work/sql/bulk.sql" <<'SQL'
SELECT [order_id], [qty], [unit_cents]
FROM [app].[lines]
WHERE [qty] >= 2
SQL

cat > "$work/sql/largest.sql" <<'SQL'
SELECT TOP (1) WITH TIES [order_id], [qty], [unit_cents]
FROM [app].[lines]
ORDER BY [qty] DESC
SQL

{
    printf 'SET NOCOUNT ON\nGO\n'
    cat "$work/sql/bulk.sql"
    printf 'GO\n'
    cat "$work/sql/largest.sql"
} > "$work/sql/legacy.sql"

pietto import scan "$work/sql" --dialect tsql --format json
```

Look at the three batches in `legacy.sql`. The first changes a session
setting. The other two are reports. Review each report with its session
requirements before extracting it. A scan alone cannot establish that a
report will convert.

## Convert one report

The [target contract](../../projects/postgres/contract.json) describes
`app.lines` in PostgreSQL. Its three columns have the same names and order
as the report, so the contract also types the CSV files below.

```sh
pietto import convert "$work/sql/bulk.sql" --dialect tsql --target postgres \
    --database warehouse --emission-contract "$contract" \
    --name bulk_lines --output "$work/candidate"
cmp "$work/sql/bulk.sql" "$work/candidate/original.sql"
cat "$work/candidate/main.pietto"
```

Check that `qty >= 2` survived and that the query keeps duplicates. Compare
`original.sql`, `normalized.sql` and `generated.sql` in the candidate directory.
Read `review.json` for the [changes and assumptions](../../../docs/import.md#changes-and-assumptions-of-a-t-sql-conversion).
`VERIFIED` applies to target SQL emission. Equivalence still needs review.

Keep `largest.sql` for manual review. When two lines tie for the largest
quantity, both must appear. A plain `LIMIT 1` would drop one. Expect a
refusal with exit code 1 and no output directory.

```sh
status=0
pietto import convert "$work/sql/largest.sql" --dialect tsql --target postgres \
    --database warehouse --emission-contract "$contract" \
    --name largest_lines --output "$work/largest" || status=$?
test "$status" -eq 1
test ! -e "$work/largest"
```

## Compare saved rows

Suppose an export step removed duplicate rows. These hand-written files
model the original report and that faulty export. Use `--samples` only
when it is appropriate to display row values.

```sh
cat > "$work/original.csv" <<'CSV'
order_id,qty,unit_cents
7101,2,1250
7101,2,1250
7102,3,500
CSV

cat > "$work/missing.csv" <<'CSV'
order_id,qty,unit_cents
7101,2,1250
7102,3,500
CSV

status=0
pietto import compare-results "$work/original.csv" "$work/missing.csv" \
    --emission-contract "$contract" --source lines --samples 1 || status=$?
test "$status" -eq 1
```

Expect exit code 1 and one missing copy of the line for order 7101.
Multiplying `qty` by `unit_cents` and adding the lines gives 6,500 cents
in the original and 4,000 in the faulty export. After fixing the export
step, compare a fresh file. This example also changes the row order.

```sh
cat > "$work/corrected.csv" <<'CSV'
order_id,qty,unit_cents
7102,3,500
7101,2,1250
7101,2,1250
CSV

pietto import compare-results "$work/original.csv" "$work/corrected.csv" \
    --emission-contract "$contract" --source lines
```

Expect `equal: 3 rows`. The [comparison](../../../docs/import.md#compare-two-results)
counts duplicates and ignores order. Before switching reports, compare
authorized exports from the same data snapshot, check any ordering
requirements separately and keep the old report available for rollback.
