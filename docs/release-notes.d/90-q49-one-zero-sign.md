### A `Float` that stands for equal rows shows one zero

`-0.0` and `0.0` are equal, so GROUP BY, DISTINCT and the set operations put
them in one row, and `min` and `max` take either. PostgreSQL, MySQL and SQLite
showed the zero of the row that they met first, which changed with the plan.
Such a zero is now `0.0` on these targets, as it is on DuckDB, also where every
row of the group holds `-0.0`:

- a GROUP BY key and a `select distinct` value,
- a row of `union distinct`, `intersect` and `except`,
- `min` and `max`, of a group and of a window.

A project writes the value as `<value> + 0e0` and a single file as
`<value> + 0`, which leaves every other value as it was. A single file does not
know the type of its column, and with the integer zero a `DECIMAL`, `numeric` or
`BIGINT` column that it declares as `Float` stays exact. **Emit your SQL again:**
the text of these statements changes in both modes. The rows and their number stay
the same, and so do GROUP BY, HAVING and ORDER BY, with two exceptions in
PostgreSQL's SQL: a `select distinct` is ordered by the sum too, as PostgreSQL
takes no other key there, and a single file orders its groups by
`"orders"."price"` in place of `"price"`, which would now name the sum.

A calculation on a key reads the same zero, so `-price` of the group of zeros
is `-0.0` on every target. A value of one row keeps its sign: a plain
projection, LIMIT, `union all`, and `first`, `last`, `lag`, `lead`,
`first_value`, `last_value` and `nth_value` of a field
([one zero](../language.md#one-zero)).

| Surface | Before | Now |
| --- | --- | --- |
| `emit-sql --project`, a shown `Float` group key | `"price"`, on MySQL `ANY_VALUE(price)` | `"price" + 0e0`, `ANY_VALUE(price) + 0e0` |
| The same, `select distinct price` on PostgreSQL and SQLite | `SELECT DISTINCT "price"` | `SELECT DISTINCT "price" + 0e0` |
| The same, `min(price)` of a `Float` | `MIN("price")` | `MIN("price") + 0e0` |
| `emit-sql FILE`, each of these | the same as in a project | `+ 0` in place of `+ 0e0` |
| `emit-sql FILE --dialect mysql`, a `Float` in GROUP BY, `partition by` or `count_distinct`, and beside a number over a stored relation | `price + 0e0`, `(price + 0.0) = 0.5` | `price + 0`, `(price + 0) = 0.5e0` |
| Project JSON, the `ranges` of these values | no token for it | the `syntax` role `one_zero` |

A key over Ints and numbers with a dot alone, such as `n * 0.5`, is a `Decimal`,
which has one zero, and stays as it was.

GROUP BY, `min` and `max` cost what they did, an index included. An index on
`price` no longer serves a `select distinct price` in the order of `price`, nor
a condition of another query on the shown key: over 1,000,000 rows of
PostgreSQL 18.6 these took 376 ms in place of 0.1 ms and 52 ms in place of
0.2 ms. In a PostgreSQL project it no longer serves a `having` on the key (30 ms
in place of 0.1 ms) nor the first ten groups in the order of the key (427 ms in
place of 0.2 ms) either; in a single file it does. A `where` on the key reads the
index in both.

A PostgreSQL column that is `real` rather than `double precision`, or a MySQL
column that is `FLOAT` rather than `DOUBLE`, comes out of a single file in double
precision: a `0.1` that such a column holds is now `0.10000000149011612`.
