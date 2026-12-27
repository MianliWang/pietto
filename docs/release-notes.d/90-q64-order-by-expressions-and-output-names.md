### Order a project by an expression or by an output's name

`emit-sql --project`, `compile_sql` and `compile_query` now take the
`order by` keys that a single file takes: the name of a SELECT output, and an
expression over input fields and `let` bindings.

```pietto
query dearest_first:
    from order_lines
    select:
        id
        total = price_cents * quantity
    order by:
        total desc
        -quantity
        id
    limit 20
```

Before, a project refused most such keys. `check` reported the name of an
output with PIE-S2102 (`this project relation cannot order by a SELECT output
yet`) where the query had JOIN inputs, `any(...)` or `qualify`. SQL emission
blocked an expression with `order_expression_not_admitted` or
`order_by_evidence_missing`.

- **What a key can be.** A whole key that is one name reads an input field, a
  `let` binding or a SELECT output. Any other key is an expression over input
  fields and `let` bindings. A target admits it as a key when it admits it as a
  SELECT item, with JOINs and header parameters too. But no target orders by a
  `Bytes` or `Json` value, and DuckDB and SQLite order by no `UUID` value. An
  expression that reads another relation, such as `any(...)` or
  `amount in big`, is a key only by the name of its output.
- **A key without a known type.** `check` does not type a key that no output
  shows, such as `None is None`. `emit-sql` blocks it with
  `order_by_evidence_missing` at the key or its `order by`, on DuckDB and
  SQLite too, which reported `query_shape_not_admitted`.
- **SQL.** The name of an output, and an expression that repeats a SELECT item,
  read that item's own column. PostgreSQL and MySQL compute any other key as a
  column of the inner projection that the result does not show. DuckDB and
  SQLite write it in the `ORDER BY`. SQL that computed the value of an output a
  second time no longer does, so its text and the digests over it change; the
  rows do not.
- **DISTINCT.** `select distinct` can order by the name of any output. A key
  that is not in the selected row stays refused, since a merged row has no
  single value for it.
- **QUALIFY.** In a project without `group by`, `qualify` can read an output
  that is a plain field or `let` name, such as `day` with `day = order_day`. A
  name that is an input field and also the output of another value is now
  PIE-S2332 `Ambiguous QUALIFY reference`; it read the input field before.
  Write another output name. The name of a computed output is still unknown
  there; bind the expression with `let`.
- **Parameters and literals.** A header parameter in a key that no output shows
  has its own placeholder. Literals of such a key stay in the text under
  bind-safe literals and add no slot.
- **Recovery.** A recoverable save refuses a query that sorts by a computed key
  no output shows (`recovery_form_not_admitted`). Select the value and, on
  PostgreSQL, sort by its name. On MySQL a recoverable save also refuses a key
  that names an output, such as `order by k` after `k = id`. There, sort by the
  input field itself.
- **`any(...)` outputs.** A PostgreSQL or MySQL query that selected `any(...)`
  and ordered by a computed key was refused with PIE-B1003
  `order_expression_not_admitted`. It emits now.
