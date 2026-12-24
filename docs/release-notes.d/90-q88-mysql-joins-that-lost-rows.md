### Keep MySQL from losing rows of a JOIN between two indexes

**Emit such SQL again.** MySQL 8.4.12 and 8.4.13 can return wrong rows, without an
error and at their default settings, for a statement that reads a second relation under conditions
that are more than equalities, when that relation has an index on two of the
columns. For each row of the other relation MySQL then takes the rows that two
indexes have in common, and most often finds none. The statement returns too few or
too many rows. Earlier releases write such statements, from projects and from single
files. One gave 357 rows instead of 12,642.

A MySQL statement that MySQL could answer this way now turns that method off, for
itself alone:

```sql
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on,index_merge_intersection=off') */ ...
```

**The text of these statements changes**, and their rows are now those that the
other targets return. Emit again every saved MySQL statement that reads a second
relation, by a JOIN (`asof` too), `any`, `exists`, `in` or a captured relation,
unless its conditions, those of `where` included, are only `==` joined by `and`.
Examples:

- `on r.a == t.a or r.b == t.b`
- `on r.a in (t.a, t.b) and r.b == 1`
- `on r.a == 1 and r.k like "k1" and r.id > t.id`
- `where any(not (r.p or r.a is not None) and r.id > t.id for r in u)`

Not every one of them changes:
[the page](../language.md#mysql-index-intersections) lists what Pietto looks for. The
others keep their text, and so do `change` statements. The change covers `emit-sql`,
`compile_query`, bundles, and the statements that `mysql_rows`, `save_recoverable` and
`recover` send. A result that an earlier release saved from such a query can lack
rows, or hold rows that do not belong to it, although its save says `COMPLETED`: save
it again.

**Some of these statements take longer**, also some whose answer was right. Over
200,000 rows most took 1.0 to 1.55 times as long as before. Where few rows meet both
tests and many meet each, as with `r.a == 1 and r.k == "k1" and r.id > t.id`, one
took up to 40 times as long: 2 s in place of 0.06 s. An index on both columns
together gives the time back
([what MySQL does and what it costs](../language.md#mysql-index-intersections)).

Put the same hint into a statement that reads a view made from such SQL, because
MySQL drops the hint from the view's own body.
