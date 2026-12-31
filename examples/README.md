# Pietto by example

Run these commands from the [repository root](#get-the-files) with the
[0.2.10 wheel](../README.md#install) or a [matching local build](../docs/development.md#install-from-a-checkout).
No database is needed. Start with [one file](#single-files), try
[two join mistakes](#which-customers-should-stay), or choose a project
for [PostgreSQL](#postgresql), [MySQL](#mysql), [DuckDB](#duckdb) or [SQLite](#sqlite).
Compare [one payment report on all four targets](../docs/payments/README.md)
to see which files change when the data moves.
For reusable measures, [try three model requests in 15 minutes](../docs/models.md#try-models-in-15-minutes).

**Using Pietto 0.2.6?** Try the [quick start](../README.md#quick-start),
[active email addresses](queries/active_user_emails.pietto) or the
`check` and `emit-sql` commands for [PostgreSQL order totals](#postgresql).
Use 0.2.10 for the other commands.

**Using Pietto 0.2.9?** That release takes contracts for SQLite 3.53.1, so
the [SQLite example](#sqlite) here gives `PIE-B1003`. Run the
[examples of 0.2.9](https://github.com/MianliWang/pietto/tree/v0.2.9/examples)
instead.

## Get the files

The wheel holds neither the examples nor the guides. Take them from the tag of
the release that you installed:

```bash
git clone --depth 1 --branch v0.2.10 https://github.com/MianliWang/pietto.git
cd pietto
```

## SQL Server reports

[Convert a T-SQL report](import/tsql/README.md) offline into a PostgreSQL
project, and find a missing duplicate row in two result files. The import
commands are alpha.

## Offline warehouse SQL

[Compile a BigQuery report](../docs/spec/warehouse-sql-v1.md#try-it)
from [sales.pietto](projects/bigquery/sales.pietto) and its
[contract](projects/bigquery/contract.json). The same guide covers
Snowflake, Trino and Redshift.

## Single files

For a table-backed query, open [active email addresses](queries/active_user_emails.pietto).
The query removes deleted users before selecting the original and normalized
addresses. The optional email can still be NULL.

```bash
pietto check examples/queries/active_user_emails.pietto
pietto emit-sql examples/queries/active_user_emails.pietto --dialect postgres
```

Try [paid customers](queries/paid_customers.pietto).
The local `payments` relation uses `let` and `values` to define four rows
without a database table. The filter keeps two positive payments for the
same customer. The single result row has `customer_id = 1` and `paid = 750` cents.

```bash
pietto emit-sql examples/queries/paid_customers.pietto --dialect postgres
```

[Reachable vertices](queries/reachable.pietto) follows two paths to vertex
4 and an edge back to 1. `recursive union distinct` returns each vertex
once. Expect 1, 2, 3 and 4 when the SQL runs. In a project, the
[table example](../docs/language.md#recursive-relation-lets) reads
the seeds and edges from two sources instead.

```bash
pietto emit-sql examples/queries/reachable.pietto --dialect postgres
pietto emit-sql examples/queries/reachable.pietto --dialect mysql
pietto emit-sql examples/queries/reachable.pietto --dialect sqlite
```

[Review changes](queries/review_changes.pietto) shares a shape between
the `open_tickets` query and a `change` block. Compare the outputs.
`emit-sql` prints the read query. `emit-change` shows the CREATE, INSERT
and UPDATE in order. Pietto applies none of them. Check the schema before
using the SQL. The query names `public.tickets`, while the change uses
`tickets` and leaves name resolution to the database.

```bash
pietto emit-sql examples/queries/review_changes.pietto --dialect postgres
pietto emit-change examples/queries/review_changes.pietto --name prepare_tickets --dialect postgres
```

For individual language features, see [types](basic/types.pietto),
[checking a decimal amount](shapes/order.pietto), [unique keys](shapes/user_uniques.pietto)
and [reusing grouped results](queries/aggregate_composition.pietto).

To see how a missing declaration affects checking, try
[source declarations](sources/users.pietto). The users table has a known
ID column. The staging table has no shape. The command below warns with
`PIE-S2303` and exits 0. Add `--check-mode strict` to make it an error
with exit 1.

```bash
pietto check examples/sources/users.pietto
```

## Which customers should stay?

<details>
<summary>See the PostgreSQL output of the README quick start</summary>

```sql
-- customer_totals
SELECT
    "customers"."id" AS "customer_id",
    COUNT("orders"."id") AS "order_count",
    COALESCE(CAST(SUM(CAST("orders"."amount" AS pg_catalog.int8)) AS pg_catalog.int8), 0) AS "total_amount"
FROM "shop"."customers" AS "customers"
LEFT JOIN "shop"."orders" AS "orders" ON "orders"."customer_id" = "customers"."id"
GROUP BY
    "customers"."id";
```

</details>

Try these edits to the [quick start](../README.md#quick-start), starting
from the original query each time. For positive orders only, the placement
of the condition determines who appears in the report.

| Business question | Edit | Customer with no positive order |
| --- | --- | --- |
| Show every customer | Add `and orders.amount > 0` to the join condition | Count 0 and total 0 |
| List customers with positive orders | Use `inner join` and add `where orders.amount > 0` | Omitted |
| Why did a customer disappear? | Keep `left join` and add the same `where` | Omitted, with warning `PIE-S2383` |

A second trap is counting a customer attribute once per order. Add
`credit: Int` to `Customer` and replace `sum(orders.amount)` with
`sum(customers.credit)`. Two orders would turn 500 cents of credit into
1,000. `pietto check` rejects this query with error `PIE-S2381`.
For a [monthly report](../docs/worked-example.md#the-layers-top-to-bottom)
that avoids this error, see how `ride_repairs` counts repairs per ride
before `member_month` adds the fees.

## PostgreSQL

[Order totals](projects/postgres/main.pietto) multiplies quantity by price
**before** grouping. Two units at 150 cents and one at 200 cents in the same
order give 500 cents. Its [contract](projects/postgres/contract.json) maps
the inputs to PostgreSQL `bigint` columns. Check that a real table satisfies
the contract before using the SQL.

```bash
pietto check --project examples/projects/postgres
pietto emit-sql --project examples/projects/postgres --module main.pietto \
    --kind query --name order_totals --dialect postgres --emission-contract contract.json
```

Project `emit-sql` prints JSON by default. Look for `"status":"VERIFIED"`
and the statement in `sql`. Append `--format text` to read the SQL alongside
the column details.

You can also [check the query's capabilities](../docs/spec/capability-report-v1.md).
Look for `check.ok` set to `true` and `sql_emission.status` set to `VERIFIED`.
The command reports `unknown` for execution and result reading. It does
not run the query or record results from earlier tests.

```bash
pietto capabilities --project examples/projects/postgres --module main.pietto \
    --kind query --name order_totals --dialect postgres --emission-contract contract.json
```

## Orders and their lines

[Count each order once](../docs/models.md) while summing the quantities of
all its lines. The project includes a [model](models/models.pietto), five
[queries](models/main.pietto) and a [JSON request](models/request.json).
Start with the totals by nation on PostgreSQL, then use the
[other bindings](../docs/models.md#run-the-five-reports) to run the same
reports on MySQL, DuckDB and SQLite.

```bash
pietto describe --project examples/models --model orders
pietto emit-sql --project examples/models --module main.pietto \
    --kind query --name m03 --dialect postgres --emission-contract contract.json
```

## MySQL

Review [candidate index keys](../docs/spec/index-advice-v1.md)
for [the first ten events and a filtered text join](index-advice/main.pietto).
The example uses a synthetic statistics snapshot. No database is needed.

```bash
pietto emit-sql --project examples/index-advice --module main.pietto \
    --kind query --name first_events --dialect mysql --emission-contract contract.json --index-advice
```

[Running balances](projects/mysql/main.pietto) orders entries by their
unique sequence number and includes the current entry in the window.
Changes of 500, −125 and 50 cents produce balances of 500, 375 and 425.
The query keeps one row per entry.

```bash
pietto emit-sql --project examples/projects/mysql --module main.pietto \
    --kind query --name balances --dialect mysql --emission-contract contract.json
```

## DuckDB

[Wait times](projects/duckdb/main.pietto) takes a table named `visits`
with a nullable Arrow `int64` column. For 2, NULL, 3, 8 and 12 minutes,
the sample count is 4 and the median is 5.5. Use project mode for
`duckdb.arrow`. The [Arrow execution route](../docs/spec/duckdb-arrow-route-v1.md)
creates the temporary input named in the emitted SQL.

```bash
pietto emit-sql --project examples/projects/duckdb --module main.pietto \
    --kind query --name wait_summary --dialect duckdb --emission-contract contract.json
```

## SQLite

[Event times](projects/sqlite/main.pietto) extracts the day and hour from
a timestamp without a time zone. An event at `2024-02-29 23:59:59.999999`
belongs to February 29, hour 23. The [contract](projects/sqlite/contract.json)
requires exactly six fractional digits. The [file reader](../docs/spec/sqlite-project-v1.md)
validates the stored values before running the query.

```bash
pietto emit-sql --project examples/projects/sqlite --module main.pietto \
    --kind query --name event_calendar --dialect sqlite --emission-contract contract.json
```

### A warehouse query without a connection

[Regional sales](projects/bigquery/sales.pietto) filters out missing amounts,
groups the remaining rows by region and shows the top four by peak amount.
The [offline contract](projects/bigquery/contract.json) maps the logical
columns to BigQuery. This [compilation](../docs/spec/warehouse-sql-v1.md)
reads no data or credentials.

```bash
pietto emit-sql --project examples/projects/bigquery --module sales.pietto \
    --kind query --name grouped --dialect bigquery --emission-contract contract.json
```
