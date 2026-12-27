### Exact numbers are bound values, and a value never changes the SQL

Under `--literal-policy bind-safe` an exact number such as `0.05` stayed in the
SQL text. It is now a slot, so one statement serves every rate and threshold:

```pietto
query fees:
    from orders
    where price > 1.50
    select:
        id
        fee = price * 0.0001
```

```python
execute(query, route="postgres_rows", access=dsn, values=(Decimal("99.95"), Decimal("0.0002")))
```

PostgreSQL gets `CAST($1 AS pg_catalog.numeric)` and
`CAST($2 AS pg_catalog.numeric(4,4))`, MySQL `CAST(? AS DECIMAL(65,30))` and
`CAST(? AS DECIMAL(4,4))`. A slot whose digits are part of a value keeps the type
that the query gave it, so the types of the columns stay the same, and a value
that needs more digits is refused before Pietto connects: PIE-R1004
`slot_value_out_of_range` says `slot 1 holds Decimal(4, 4); the value needs 5
decimal places`. A slot that is only compared takes up to 35 digits before the
decimal point and 30 after it. `values` takes a `decimal.Decimal` or an `int` for
such a slot ([values](../execution.md#values)).

Every binding of a query now sends the same SQL text. For that a number whose
digits decide a type, or that SQL has to write more than once, stays in the text:
an `Int` beside a `Decimal` in arithmetic, such as the `1` of `1 - discount`, and
each number inside a `Decimal` `/`, `%` or `Decimal(...)`. The `1` was a slot, and
another value wrote another statement. `round` digits and modes stay in the text
as before.

A literal that the query reads more than once is no slot either: one in an argument
of `max` or `min` or of a `def` that names its parameter twice, or in the middle of a
chain such as `low < 5 < high`. Such an `Int`, `Float` or `Text` was one slot or more,
and another value for it changed one read and not the other. A literal in the body of a
`def`, and a [top-level constant](../language.md#constants-in-projects), has a slot for
each read; but where one read has the number in the text, as `max(units, rate)` or
`id < rate + 10` has, each read has, and `where id > rate` beside it has no slot.

Two kinds of slots are gone though every read had their value:

- a number of a constant `let` that an operator, a call or a value of an `if` reads, as
  in `let k = 3` with `where id > k`. It was one slot. Pietto computes with its number
  now, so `values=(5,)` for that query is refused with `slot_count_mismatch`;
- the literals of a number that Pietto computes itself, such as the `2` and the `1` of
  `id > 2 + 1`, which were two slots.

A program that gave a value for one of these needs a
[parameter](../execution.md#parameters), as does each query that varies such a number.

| Surface | Before | Now |
| --- | --- | --- |
| `fixed_values` under `bind-safe` | no entry for an exact number, one for an `Int` beside a `Decimal` in arithmetic | an entry with the tag `Decimal` and its `parameters`; none for that `Int` |
| `fixed_values` of a literal that the query reads more than once, or that Pietto computes with | an entry, or one for each read | none |
| `execute(values=)` | one value for each such `Int` | one value for each exact number that is a slot |
| `Failure` in Python | eight keyword-only fields | a ninth, `explanation`: what the text says of a refused value |
