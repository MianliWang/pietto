### Subtotals and totals in `group by`: the spelling

`group by` reads three forms, alone, side by side or beside plain names:

```pietto
query revenue:
    from sales
    group by year, rollup(region, nation)
    select year, region, nation, total = sum(amount)
```

- `rollup(a, b)`, `cube(a, b)` and `grouping sets((a, b), (a), ())` take the names that a plain
  `group by` takes. `pietto fmt` writes no blank before their `(` and gives a set of one key
  its parentheses.
- `rollup`, `cube`, `grouping` and `sets` are not reserved: a field, `let`, output, relation, constant
  or `def` of such a name works as before. `rollup` and `cube`, and `grouping` with `sets` after it, have
  their meaning only where an item of `group by` starts and a `(` follows. They are lower case:
  `ROLLUP(a)`, a form inside a form or a set of names inside `rollup` or `cube`, such as
  `rollup(a, (b, c))`, is PIE-P1000 with the spelling to write.
- `grouping(key)` and `grouping_id(key, ...)` are built-in functions; a `def` of the same name
  replaces them.
- A `schema_version = 1` project refuses the forms and both functions as PIE-S2319.
  `group by rollup(a)` was PIE-P1000 before, and `grouping(a)` was PIE-S2103. The wrong
  number of keys is PIE-S2104.
- `vocabulary.json` lists the tokens `ROLLUP`, `CUBE`, `GROUPING` and `SETS`, the rules
  `groupingSets` and `groupingSet`, and the two functions.

[Aggregates and grouping](../language.md#aggregates-and-grouping) has the rules.
