### `pietto describe` lists the models of a file or project

`pietto describe FILE` and `pietto describe --project ROOT` print each
[model](../language.md#models-paths-and-measures) with its relation's keys and fields,
the key that proves how many rows each path reaches, and the type and grain of each measure:

```text
measure order_total: Decimal(34, 2) = sum(o_totalprice); grain orders by order_key(o_orderkey)
```

- `--module` and `--model` select, and `--format json` writes the
  [catalog document](../spec/semantic-catalog-v1.md) `pietto.catalog.v1`. The command runs the check
  and reads no database. It is alpha.
- **A `sum` in a model is 0 where no row gives it a value**, as in a query, so its type has
  no `None`: `check` takes it where a `def` needs an `Int`. Write
  `sum(x) if count(x) > 0 else None` where the difference counts.
- `pietto --help` and the message for an unknown command name `describe`.
- The editor shows the arguments of a type as they are written, `Timestamp(tz="UTC")` where it had
  `Timestamp(tz = ...)`, and the digits of a Decimal column of a set operation.
