### `Float` arithmetic at every position on MySQL

A MySQL project now emits `Float` `+`, `-`, `*` and signs wherever a PostgreSQL
project does: over two fields, nested, in a `let`, such as one that an ORDER BY
key names, a WHERE, a JOIN's `on`, a function or aggregate argument or a `def`, over any
relation and beside any other form
([language](../language.md#mysql-float-arithmetic-cell)). They were BLOCKED with
PIE-B1003 `float_operand_not_admitted` or `sign_operand_type_mismatch`
outside a list of statements.

```pietto
shape Line:
    id: Int
    price: Float
    rate: Float

source lines: Line = mysql.table("lines")

query totals:
    from lines
    let net = price * rate
    where net - price > 0.0
    select id, net, tax = -(net * 0.13) + 1.0
    order by net desc, id
```

Both targets fail a statement whose needed value leaves binary64, and a product
of two non-zero values that rounds to zero, which MySQL alone gives as `0.0`. For
that MySQL SQL writes `x * y` under a guard whose first test raises error 1690.
**A single file now does the same**: `x * y` of `Float` values gave `0.0` there on
MySQL where PostgreSQL failed. A product with a factor written as a number of 1
or more, such as `price * 1.1`, cannot round to zero and keeps its SQL there.

A product or quotient inside another has its guard once, so n of them nested have n
guards. The guard of a `Float` `/` tests for the rounded quotient before the zero
divisor for the same reason. The products that a project emitted before, such as
`(x * 2.0) * 3.0`, have shorter SQL and the same values: their inner guard stood in
each copy.

**A chain of tables that multiply is now too large for MySQL sooner.** MySQL reads
the operands of a guard three or four times, and puts a table's columns into each
read of them. Where each table multiplies the value of the one before, read once, by
another value or by a number below 1, a chain of eight emits with one product a table,
of five with two products and of four with three; a project `let` counts as a table. A
single file emitted at least 24 of each. There a step such as `v * 1.5` has no guard
and no such limit, while in a project it counts as the others. A chain of
`round(v * w)` emits up to four tables in a single file, where it did up to six. A
longer one is [refused](../language.md#statements-too-large-for-the-server), and the
message names the guard. Write such a chain as one expression, which takes some 50
operations in a project and 180 in a single file.

What stays refused on MySQL:

- a `*` or `/` whose operand reads a header parameter or a bind-safe `?`, now
  PIE-B1003 `float_operand_parameter_not_admitted`, since the guard reads an operand
  several times. Name the parameter in a `let` first: `let r = p`, then
  `price * r`. A JOIN's `on`, a `qualify` and a relation `let` with `capture` lines
  read no such `let`: select the parameter there as a column of a relation `let`. A
  `def` holds none: give it an argument for a bind-safe literal. Beside an aggregate,
  as in `sum(price) * 0.5`, select the aggregate under a name in a relation `let` and
  multiply that name by `r`;
- a `*` or `/` whose operand reads another relation by `in`, `any`, `exists` or a
  `scalar` that reads the row outside it, now PIE-B1003
  `float_operand_relation_not_admitted`, and one with a `scalar` of a relation that
  MySQL stores, such as a grouped or limited one, PIE-B1003
  `relation_read_limit_exceeded`. Select the read as a column of a table first, or of
  a relation `let`, which holds no `any` and no read of a relation with `capture` lines;
- arithmetic and a sign over a `percent_rank` or `cume_dist` result of another
  relation, PIE-B1003 `float_operand_not_admitted`, `float_division_not_admitted` or
  `sign_operand_type_mismatch`, which PostgreSQL projects take;
- R2 (`save_recoverable`, `recover`) of any of these forms, PIE-R1004
  `recovery_form_not_admitted`.

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql --project`, MySQL, `Float` `+`, `-`, `*` and signs | BLOCKED PIE-B1003 outside a list of statements | VERIFIED |
| `emit-sql --project`, MySQL, a nested `Float` `*` that was emitted, such as `(x * 2.0) * 3.0` | the inner guard in each copy of the operand | the inner guard in the first copy only, the same values |
| `emit-sql --project`, MySQL, a `Float` `*` or `/` whose operand the guard cannot repeat | PIE-B1003 `float_operand_not_admitted` or `float_division_not_admitted` | PIE-B1003 `float_operand_parameter_not_admitted` or `float_operand_relation_not_admitted` |
| `pietto emit-sql FILE --dialect mysql`, a `Float` `*` of two values, or of one and a number below 1 | `x * y`, `0.0` for a product that rounds to zero | the guarded product, error 1690 |
| the same, a chain of tables that each multiply the value of the one before by another value or by a number below 1 | at least 24 tables | eight, five or four tables for one, two or three products a table, then PIE-B1000 |
| the same, a chain of tables of `round(v * w)` | six tables | four tables, then PIE-B1000 |
