### Declared checks and shape rules in a dbt package

`pietto export-dbt --data-tests` also writes the project's `check` blocks and the
other [data rules](../language.md#data-rules) of its source tables: a shape's
`check(...)` items, the `ensure`s of its types and the domains that the emission
contract narrows. So a missing parent row or a value out of range stops
`dbt build` before the models that read the table.

```pietto
check lines_have_customers:
    from lines
    ensure any(LineCustomer(lines, c) for c in customers)
```

Each rule becomes a file in `tests/` with the statement of `emit-sql --kind check`. The
checks are those that `emit-sql --all` takes with the same `--module`, `--kind` and
`--name`, and a table that only a check reads joins the package's sources.

New refusal, `dbt_statement` with exit `1`: a rule for which PostgreSQL has no
SQL. The option is alpha
([dbt export](../spec/dbt-export-v1.md#source-data-tests)).
