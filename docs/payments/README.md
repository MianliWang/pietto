# Run the same report definition against four contracts

A customer paid 50 cents twice and has one payment with an unknown amount.
How many payments did they make? How many have a known price?

[The report](report.pietto) uses `count()` for the first question and
`count(amount_cents)` for the second. [The shape](types.pietto) allows a
missing amount. Keep both files unchanged. Choose one module that exports
`source payments` and its matching contract.

| Target | Binding | Physical input | Contract |
| --- | --- | --- | --- |
| PostgreSQL | [postgres](postgres/binding.pietto) | `app.payments` with signed `bigint` columns | [18.7](postgres/contract.json) |
| MySQL | [mysql](mysql/binding.pietto) | `app.payments` with signed `bigint` columns | [8.4.13](mysql/contract.json) |
| DuckDB | [duckdb](duckdb/binding.pietto) | Arrow input named `payments` with signed 64-bit columns | [2.0.1](duckdb/contract.json) |
| SQLite | [sqlite](sqlite/binding.pietto) | `main.payments` with integer storage | [3.53.2](sqlite/contract.json) |

From the [repository root](../../examples/README.md#get-the-files), assemble
four separate projects in a new directory. These commands check assumptions and
emit SQL offline. Compare the statements between the lines `sql:` and `end sql`.
Check the actual input before using the
[read-only execution routes](../execution.md).

```bash
(
    set -eu
    work=$(mktemp -d)
    echo "$work"
    for target in postgres mysql duckdb sqlite; do
        project="$work/$target"
        mkdir "$project"
        cp docs/payments/pietto.toml docs/payments/types.pietto docs/payments/report.pietto "$project/"
        cp "docs/payments/$target/binding.pietto" "docs/payments/$target/contract.json" "$project/"
        pietto check --project "$project"
        pietto emit-sql --project "$project" --module report.pietto \
            --kind query --name payment_counts --dialect "$target" \
            --emission-contract contract.json --format text
    done
)
```

For input pairs `(customer_id, amount_cents)` of `(1, 50)`, `(1, 50)`,
`(1, NULL)`, `(2, NULL)` and `(3, -25)`, expect these three rows in any order.

| customer_id | payments_seen | priced |
| ---: | ---: | ---: |
| 1 | 3 | 2 |
| 2 | 1 | 0 |
| 3 | 1 | 1 |

When several reports use the same two counts, give them names in a
[model](../models.md) of `payments`. Each report can then select
`payments_seen` and `priced` directly. If a second relation can match a
payment several times, the model needs a key that distinguishes payments
to count each one once. This example has no such key. Group the second
relation by `customer_id` first so it has at most one row per customer.

Duplicate payments count twice. The refund has a known amount. A customer
without any payments has no group. [Start from customers and left join
payments](../../examples/README.md#which-customers-should-stay) to keep that
customer, counting a non-null payment identifier to exclude the empty match.

The module path `binding.pietto` is part of the selector. Changing just
`--dialect` leaves the old source and contract in place and must fail.
An amount sum needs a separate review of precision, nulls and overflow
for each target. See [numeric types](../numeric-types.md).
