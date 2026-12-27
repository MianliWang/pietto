### Keep MySQL from taking the second of two `not any` for true

**Emit such SQL again.** MySQL 8.4.12 and 8.4.13 can return wrong rows, without an error and at
their default settings, where a query or an `any(...)` holds two tests, `any`, `not any`, `in` or
`not in`, and one of them is an `any` or `not any` that reads a row around the query, or has a condition
on the query's own row alone. One such test beside a comparison with a literal, as in `z.k == 1`,
is enough. An example:

```text
where any(
    z.k == a.k
    and not any(x.n > a.n for x in u)
    and not any(y.k != a.id for y in r)
    for z in r
)
```

Once the first `not any` holds, MySQL can take the second for true whatever its rows are, and a
second `any` for false.

MySQL can also take a comparison of a test within an `any(...)` as met, for example the second one here:

```text
where any(not any(x.k == a.id and coalesce(x.n, a.k) == x.k for x in u) for z in r)
```

It loses many forms of such comparisons, also one with a field that a relation fills with a literal, as
`flag` in a query with `flag = 1`.

Releases `0.2.7` and `0.2.8` write such statements, from projects and from single
files, in a `where` and as a selected value. A statement that MySQL could answer
this way now turns that method off, for itself alone. So does every statement with a test within another
test, unless each condition of these tests compares fields of the sources with each other or with literals:

```sql
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on,materialization=off') */ ...
```

**The text of these statements changes**, and their rows are now those that the other targets
return. A result that an earlier release saved from such a query
can hold wrong rows although its save says `COMPLETED`: save it again.

**Some of these statements become much slower**, those that also hold a `not in` over a relation where the
value or the relation's column can be None, or an `in` over a relation under an `or` or as a selected value, and
those with an `any` over a query that itself holds a test.
MySQL now reads the relation for each row there: 5 to 11 s in place of 0.02 to 0.04 s with 5,000 rows on each
side. An index on the relation's column gives the time back, but not to a `not in` over a column with many
Nones: with 5,000 of them among 100,000 rows two such statements took over 40 s in place of 0.3 and 0.5 s.
`select distinct` in the relation gives it back there too, and so does
`a.n is not None and not any(i.n == a.n for i in ids)` in a `where`
([what MySQL does, what it costs and the ways out](../language.md#mysql-tests-stored-together)).

In a single file an `any` that reads a JOIN to groups by two keys can keep the
group lookup separate from an inner `any` on one of those keys. Without indexes
MySQL 8.4.13 answered [the speed gate's synthetic T20 query](../../tools/speed-gate/README.md)
at scale 0.1 in 0.17 s where the plan with the switch alone ran past 40 s.
The index on the inner table can still serve the comparison when present.

**A division behind an `any(...)` fails more often than in `0.2.8`.** A filter that reads another relation was never
enough to keep MySQL from dividing for a row that it removes ([which filters are](../language.md#filtered-values)).
Without the stored rows MySQL now does so in statements like this one too, and fails with error 1690:

```text
table rates:
    from u
    where any(o.id == u.id and u.b != 0 for o in t)
    select id, v = a / b

query unmatched:
    from t
    where not any(r.v == t.a for r in rates)
    select id
```

Write the test into the value, `v = a / b if b != 0 else None`: it then gives the same rows as before.

**A second switch, for another fault.** Where a query has an `any` or `in` beside a `not any` or `not in`, and one of them
reads two tables or more, MySQL 8.4.12 and 8.4.13 can return a row twice or lose it, also at their default settings:

```text
where any(x.k == a.k for x in u) and not any(y.k == a.k and any(w.n == y.n for w in u) for y in r)
```

The same can happen to two `any` or `in` beside a JOIN, and in an `any(...)` whose own tests read two tables. The SQL of such a
statement now has `duplicateweedout=off` in its hint
([which statements](../language.md#mysql-duplicates-of-a-test)). This fix leaves the SQL unchanged where the statement needs
neither switch and Pietto stores no extra step.

Most of these statements take as long as before. **But some take 0.5 to 4.1 s in place of less than a millisecond**: those with an
`any` that picks few rows by an index and also compares with the row around it by `<`, `>`, `!=` or a calculation, as
`any(l.order_id == orders.id and l.part == 17 and l.quantity > orders.minimum for l in lines)` does. Put that `any`
into a query of its own with `select distinct` or a `limit`, and the other test into a query that reads it. The
statement then takes 0.0005 s again.

**Pietto shortens planning for chains of `any` or `in` tests with the second switch.** MySQL tries the orders of all tables that
it joins, those of the tests too, and with `where any(b.v == t1.id for b in t1)` in each query over the one before,
five of them took it more than 10 s, over 12 rows. In a statement with the second switch Pietto now has it store a step where a query would join more than ten
tables and storing earlier steps brings it within that bound. Eight such queries take 0.1 s. Without the switch, MySQL
can still spend more than 10 s planning a chain of nested tests. See [where to put a `limit` that keeps every row](../language.md#mysql-chains-of-tests).
A filter in a later query is applied after such a step is stored, so write it in the first one. One query alone that has more than ten tables
with its JOINs and tests and would have the second switch has `semijoin=off` in its place, and MySQL answers each test by itself.
Without an index on the compared columns that took 4 s in place of 0.03 s over 2,000 and 3,000 rows, and where one test picks
39 of 100,000 rows by an index 0.2 s in place of 0.002 s: put that test into a query of its own that this one reads.

Put the same hint into a statement that reads a view made from such SQL, because MySQL drops the
hint from the view's own body.
