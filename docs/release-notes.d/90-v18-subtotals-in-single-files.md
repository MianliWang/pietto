### Subtotals and totals in single files

A single file for PostgreSQL, MySQL or SQLite compiles `rollup(...)`, `cube(...)` and
`grouping sets(...)` in `group by`, with the same rows on each:

```pietto
shape Sale:
    region: Text
    nation: Text | None
    amount: Int

source sales: Sale = mysql.table("sales")

query revenue_by_nation:
    from sales
    group by rollup(region, nation)
    select:
        region
        nation
        all_nations = grouping(nation)
        revenue = sum(amount)
    order by region, all_nations, nation
```

- Each aggregate reads the rows of its own group, and the set `()` has its row also without
  input, which MySQL's `WITH ROLLUP` leaves out. A `sum` in such a query, also in a window over
  its groups, is 0 where it adds no value, not None.
- `grouping(k)` is True where a row totals `k`, and `grouping_id(a, b)` numbers the levels.
  `having`, `qualify`, windows, `order by` and `limit` read the rows of all sets.
- What cannot tell a total from the group of None is reported: PIE-S2390 for a test or a
  `coalesce` of such a key, or of a value computed from it, without its flag, there and in
  later queries, and the warning PIE-S2393 for a selected key without one.
- A `sum` that adds up rows of several sets again is PIE-S2381, which names the sets and the
  `where` that keeps one. A set that comes twice is PIE-S2317, more than 256 sets are PIE-S2394,
  and a flag that is outside its query's groups or names no key is PIE-S2117.
- `pietto explain` without `--lineage` refuses a file with subtotals (PIE-I1000), and `emit-sql`
  one whose source has no shape.
- PIE-S2389 at a window over groups names the group key that its order lacks, under a plain
  `group by` too, where it named the unique keys of the sources.

No program that compiled before changes. [Subtotals and totals](../language.md#subtotals-and-totals)
has the rules.
