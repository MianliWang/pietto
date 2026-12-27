### Columns of `union`, `intersect` and `except` take the type that fits every operand

In a project a column of a set operation has the type that a conditional over the
operands' values would have, as in a file. So the subtotals of two groups can be
one query, with `None` where a subtotal has no key:

```pietto
query report:
    let by_nation:
        from sales
        group by region, nation
        select region, nation, revenue = sum(amount)
    let by_region:
        from sales
        group by region
        select region, nation = None, revenue = sum(amount)
    union all by_nation, by_region
```

- **`Decimal`**: columns of other sizes meet in the most decimal places and the most
  digits before the point, and an `Int` beside a `Decimal` is a `Decimal`. The SQL
  converts the operands that need it, so every value shows the same places. A column of
  `values` and a header parameter have the digits that they declare, also in a
  `select distinct`, which refused them. Where 38
  digits cannot hold every value, one that does not fit is an error of the database and is
  never rounded or cut.
- **`None`**: a column that is only `None` in an operand takes the type of the others,
  over rows, over groups and over a JOIN. Write the relation with such an output as a `let` of
  the query, as above: a table or a query like that has no SQL of its own, which `check` says
  with the warning PIE-S2385. It is BLOCKED in `emit-sql --all`, and then `--all --output`,
  `export-dbt` and `export-cube` write nothing.
- **Another reader** of such a `None`, such as an expression, a group or a JOIN, is an error
  at the read that names the column and the way past it, where it was PIE-S2333
  ``Project relation semantic completion is unavailable`` at the relation.
- **Widths**: `Int` columns of two widths give the wider one. On MySQL a `VARCHAR(20)` stands
  beside a `VARCHAR(25)` or a `TEXT`, and `intersect` and `except` take a `Text` of any
  length.

Before, PIE-S2343, PIE-S2333, PIE-B1002 or PIE-B1003 refused these programs. See
[the types of set columns](../language.md#types-of-set-columns).

**Compatibility.** The SQL of no project that compiled before changes. `check` accepts a `None` output
over JOIN rows with the warning PIE-S2385, where it was the error PIE-S2333. PIE-S2343 has other
words. `explain --project` no longer fails where an output is `None`: it lists the column with
the type kind `unknown`. The detail word `set_text_width_limit_exceeded` no longer exists.
