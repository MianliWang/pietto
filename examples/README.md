# Pietto by example

Run these commands from the repository root with Pietto built from the same
checkout. [Install from a checkout](../docs/development.md#install-from-a-checkout)
explains how. No database is needed to compile a query.

**Using Pietto 0.2.6?** Try the [quick start](../README.md#quick-start),
[active email addresses](queries/active_user_emails.pietto) or the
`check` and `emit-sql` commands for [PostgreSQL order totals](#postgres).
The other commands need a build from this checkout.

## Single files

For a table-backed query, open [active email addresses](queries/active_user_emails.pietto).
The query removes deleted users before selecting the original and normalized
addresses. The optional email can still be NULL.

```bash
pietto check examples/queries/active_user_emails.pietto
pietto emit-sql examples/queries/active_user_emails.pietto --dialect postgres
```

With a checkout build, try [paid customers](queries/paid_customers.pietto).
The local `payments` relation uses `let` and `values` to define four rows
without a database table. The filter keeps two positive payments for the
same customer. The single result row has `customer_id = 1` and `paid = 750` cents.

```bash
pietto emit-sql examples/queries/paid_customers.pietto --dialect postgres
```

[Reachable vertices](queries/reachable.pietto) visits vertex 4 by two
paths and returns it once. [Review changes](queries/review_changes.pietto)
uses one shape in a change and in a separate query. The second command
shows the statements in order. Neither command connects to a database.

```bash
pietto emit-sql examples/queries/reachable.pietto --dialect postgres
pietto emit-change examples/queries/review_changes.pietto --name prepare_tickets --dialect postgres
```

For individual language features, see [types](basic/types.pietto),
[checking a decimal amount](shapes/order.pietto), [unique keys](shapes/user_uniques.pietto) and
[reusing grouped results](queries/aggregate_composition.pietto).
In [source declarations](sources/users.pietto), the users table has a
known ID column. The staging table has no declared shape and produces
warning `PIE-S2303`.

## Which customers should stay?

<details>
<summary>See the PostgreSQL output of the README quick start</summary>

```sql
-- customer_totals
SELECT
    "customers"."id" AS "customer_id",
    COUNT("orders"."id") AS "order_count",
    CAST(SUM(CAST("orders"."amount" AS pg_catalog.int8)) AS pg_catalog.int8) AS "total_amount"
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
| Show every customer | Add `and orders.amount > 0` to the join condition | Count 0 and total NULL |
| List customers with positive orders | Use `inner join` and add `where orders.amount > 0` | Omitted |
| Why did a customer disappear? | Keep `left join` and add the same `where` | Omitted, with warning `PIE-S2383` |

A second trap is counting a customer attribute once per order. Add
`credit: Int` to `Customer` and replace `sum(orders.amount)` with
`sum(customers.credit)`. A customer with two orders would contribute their
credit twice. `pietto check` rejects this query with error `PIE-S2381`.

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

With a checkout build, you can also [check the query's capabilities](../docs/spec/capability-report-v1.md).
Look for `check.ok` set to `true` and `sql_emission.status` set to `VERIFIED`.
Execution and result reading remain `unknown` until tested separately.

```bash
pietto capabilities --project examples/projects/postgres --module main.pietto \
    --kind query --name order_totals --dialect postgres --emission-contract contract.json
```

## MySQL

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
