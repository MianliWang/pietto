### MySQL finds the rows of a filtered relation by its declared key

A relation whose only JOIN is its `not any(...)` or `not in` filter ended in a LIMIT
where a test inside another test reads it, as `kept` does in

```pietto
shape Item:
    id: Int
    a: Int
    b: Int
    item_key = unique(id)

source t: Item = mysql.table("t")

source u: Item = mysql.table("u")

source x: Item = mysql.table("x")

source y: Item = mysql.table("y")

table kept:
    from y
    where not any(x.id == y.id for x in x)
    select id, a, b

query result:
    from t
    where not any(z.a == t.b and any(k.id == z.b for k in kept) for z in u)
    select id
```

MySQL then computed the whole relation for the first row that asks. The LIMIT is gone where
that test and the filter compare every field of a declared `unique` with `==`: a unique
constraint has an index, and MySQL finds the few rows by it. Of 328 measurements over tables
with primary keys 60 took less than half of the time and 5 more than twice as long. Every other
such relation keeps its LIMIT. So does one that the statement reads once more for each row of a
table without such a key, as by `and any(k.a == t.a for k in kept)`, and one whose `unique` holds a `Text` or `Float` field or one
that the SQL casts, since no index serves these, and one where the relation that a test reads
has a JOIN or is one that MySQL stores, as a grouped one, one with a test among its outputs or one
that ends in the LIMIT itself. A declared `unique` that the table does not have as a constraint
makes such a statement slow, and so can a test that stands inside two others, one of them a
`not any(...)`: an index on the field of the test in the middle helps, and `select distinct` in
the relation can
([when](../language.md#mysql-relations-with-an-outer-join-and-another-join)). The rows are the same. Emit such SQL again, from a single file and
from a project.

### PostgreSQL runs wide set operations and many aggregates without JIT

The [count](../execution.md#jit-of-postgresql) by which `postgres_rows` and `postgres_adbc`
turn JIT off for a statement now takes each column of a `union distinct`, an `intersect` or an
`except` as 13 nodes, and each aggregate as 4 more. A union of 100 `Decimal` columns compiled
for 2.4 seconds, one of 300 for 7, and 250 sums for 2.1, which no timeout ends. All three run
without JIT now.
