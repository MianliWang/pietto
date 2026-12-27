### Models: paths, dimensions and measures declared once

A `model` block names the paths, dimensions and measures of one source, table or query. Models are alpha: what a
`model` block holds, what its members mean and the SQL of the queries that read them [can change in any
release](../spec/compatibility-policy-v1.md#alpha-surfaces), as `pietto describe` and `--request` can, and the release
notes say so when they do.

```pietto
model orders:
    customer = customer on OrderCustomer(orders, customer)
    order_month = date_trunc("month", o_orderdate)
    order_count = count()
    order_total = sum(o_totalprice)
    avg_order = order_total / order_count
```

- `check` proves whether a path reaches one row or many from the declared keys, types each
  member, and refuses what has no meaning: PIE-S2901 to PIE-S2904, PIE-S2906 and PIE-S2908.
- Modules export and import a model with the kind `model`, which brings its relation too. A
  constant of the importing module cannot have the name of one of its members (PIE-S2391).
- `model` was no word before: a top-level `model NAME:` line was PIE-P1000. Fields, sources,
  constants and outputs named `model` keep their meaning, and so does a field or function named
  `by` in a call.
- The PIE-P1000 that lists the kinds of an import or export item ends with
  `'constant' or 'model'`.
- `vocabulary.json` lists `measureFunctions`.

[Models, paths and measures](../language.md#models-paths-and-measures) has the rules.
