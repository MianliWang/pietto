### Column lineage names the rules that a query relies on

`pietto explain --lineage` now says for each table and query which declared rules
of the data it relies on and what for, in a file and in a project, without a
target or a contract. In `pietto.lineage.v1` a relation has a new member,
[`premises`](../spec/lineage-v1.md#premises), and the text form a last line:

```text
  premises: orders.customer_id.not_null (read); customers.customer_key (fan_out); has_buyer (row_preservation)
```

- A premise is a field that the relation reads as never None, a `unique(...)`
  key that `check` needed to admit it, or a declared check. An aggregate over a
  JOIN names the keys without which it would be refused as `PIE-S2333`. Each
  rule has the name that `emit-sql --kind check --name` takes, and its module
  and package.
- `join` rows have a new member, `row_preservation`. Where declared checks of the
  form `from S`, `ensure any(R(S, p) for p in P)` say that an `inner join` on
  `R(S, P)` [keeps every row of its input `S`](../spec/lineage-v1.md#rows-that-an-inner-join-keeps),
  it names that `input` and the `checks`; else it is `null`. The text form writes
  `join inner R (keeps INPUT by CHECK, ...)`. No SQL changes and none relies on a
  check.
- `pietto lsp` shows the premises as the hover of the first line of a table or
  query, which had none.
- `export-dbt --lineage` writes them as the model's
  `config.meta.pietto.premises`, and `export-cube --lineage` as the cube's
  `meta.pietto.premises`. A statement whose premise names a module with a path
  that the exporter cannot write is refused, as for a field that it reads.
  Without `--lineage` both exports are unchanged.

Column lineage, the hover and the exports are alpha, as their pages say. A
program that compares whole lineage documents or lines sees the new members and
the new line.
