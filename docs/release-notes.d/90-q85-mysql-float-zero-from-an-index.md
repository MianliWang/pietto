### Find both zeros of a `Float` where MySQL reads an index in order

On MySQL 8.4.12 a test of an indexed `Float` for zero could miss rows, without an
error, when the row holds `-0.0` and the test asks for `0.0`, or the other way
round. It did so where the statement also has an `order by`, a `min` or a `max`:

```pietto
query newest_free:
    from orders
    where discount == 0.0
    select:
        newest = max(id)
        orders = count()
```

With `-0.0` in every such row this gave a NULL and 0. MySQL looks a zero up in the
index by its bits there. It did the same for `x in (0.0,)`, `not (x != 0.0)`,
`same_value(x, 0.0)`, `x == 0.0 and y == x`, a header parameter that is zero, a range
such as `0.0 <= x <= 0.0` whose two bounds are one zero to MySQL, and a JOIN, an
`any(...)` or an `x in r` whose other side is one row. `save_recoverable` and `recover`
write SQL of their own for each page of a result, which had the fault too: the query
above was saved as a NULL and 0.

MySQL SQL of both modes, and that of those pages, now writes such a test as a range,
which compares the values and still uses the index, but for one of an ENUM or a SET and
for a test with an `any(...)` in an `any(...)`.

**Emit again** the MySQL SQL of each statement that has an `order by`, a `min` or a
`max` and

- tests a `Float` for equality with a zero, a header parameter, another column, a
  computed value or, in a project, a relation;
- holds a `Float` between two bounds, none of them a header parameter or a literal other
  than zero, such as `0.0 <= x <= y`;
- under `bind-safe`, tests a `Float` for equality with any literal that is a `?` there,
  for a run may bind a zero;
- in a single file, tests a column of a source without a shape for `0`, for a text that
  reads as zero, such as `"0"`, or for a number or such a text that another relation
  computes, or holds one between two such values.

All other SQL, that of tests such as `x == 5.0` among it, has the same bytes, and so has
the SQL of the other targets, which were right.

**Save again** each result that `save_recoverable` or `recover` saved from MySQL for such
a query: it can lack rows, or hold a wrong `min` or `max`.

| Surface | Before | Now |
| --- | --- | --- |
| `pietto emit-sql FILE --dialect mysql`, `x == 0.0` | `x = 0.0` | `(x >= 0.0) AND (x <= 0.0)` |
| The same, `o.x == t.x` | `o.x = t.x` | `((o.x >= t.x) AND (o.x <= t.x)) AND ((o.x + 0.0) = (t.x + 0.0))` |
| `emit-sql --project`, MySQL, `x == 0.0` | `(x = CAST(0.0e0 AS DOUBLE))` | `(x >= CAST(0.0e0 AS DOUBLE) AND x <= CAST(0.0e0 AS DOUBLE))` |
| The same, `x == wanted` of a header parameter, or a literal that `bind-safe` makes a `?` | `(x = CAST(? AS DOUBLE))` | `(x IN (CAST(? AS DOUBLE), NULL))` |
| A file whose source has no shape, `x == zero`, where a relation below computes `zero = 0.0` or `zero = "0"` | `x = zero` | `(x >= zero) AND (x <= zero)` |
| Both, `0.0 <= x <= y` | `x BETWEEN 0.0 AND y` | `(x >= 0.0) AND (x <= y)` |
| A project, `x <= wanted <= y` | `(CAST(? AS DOUBLE) BETWEEN x AND y)` | `(CAST(? AS DOUBLE) BETWEEN x AND y + 0e0)` |
| Both, `same_value(x, nullif(0.0, 0.0))` | `x <=> NULLIF(0.0, 0.0)` | `(x + 0.0) <=> (NULLIF(0.0, 0.0) + 0.0)`, in a project with `0e0` |
| Both, `coalesce(x, 1.5) == 0.0` | `COALESCE(x, 1.5) = 0.0` | `(COALESCE(x, 1.5) + 0.0) = (0.0 + 0.0)`, in a project with `0e0` |
| Project JSON, the `ranges` of such a test | none of these roles | the `syntax` roles `float_comparison_bound`, `float_comparison_null` and `float_comparison_zero` |

MySQL now reads each row that holds the value, where the old plan read one key. So the
time grows with their number. On MySQL 8.4.12 over 500,000 indexed rows, `x == 0.0` with

| Rows that hold a zero | 400 | 50,000 | 400,000 |
| --- | --- | --- | --- |
| `max(id)`, before with a wrong NULL | 0.34 ms, 0.15 before | 18 ms, 0.13 before | 145 ms, 0.13 before |
| the latest five rows | 0.35 ms, 0.41 before | 20 ms, 20 before | 160 ms, 149 before |
| the same, for a header parameter | 0.36 ms, 0.43 before | 0.2 ms, 19 before | 0.2 ms, 150 before |

A header parameter, and under `bind-safe` a literal that is a `?`, pays this for each
value, not only for a zero: one text serves all values, and the old plan was right for
those that are no zero. Where no row holds `5.0`, `x == wanted` with that value takes 0.2 ms
before and now. Else:

| Rows that hold `5.0` | 400 | 50,000 | 400,000 |
| --- | --- | --- | --- |
| `max(id)`, index `(x)` | 0.3 ms, 0.1 before | 14 ms, 0.1 before | 110 ms, 0.1 before |
| the latest five by `created`, index `(x, created)` | 0.3 ms, 0.2 before | 18 ms, 1.5 before | 146 ms, 1.5 before |

So an index `(x, created)` no longer gives the latest rows of one `x` without a sort. A
literal such as `x == 5.0` that is no `?` keeps its SQL and its time.

A JOIN of 20,000 rows on an indexed `Float` takes 249 to 272 ms, 89 to 108 before;
without an index 314 to 331, 233 to 251 before. An `any(...)` that compares two `Float`
columns, and an `x in r` of a project, compare
[sums](../language.md#mysql-float-equality) in every statement. An `x in r` beside an order
uses no index of `x` now: 17 ms for the latest five rows and 96 for the MAX, 0.3 to 0.4
before. A range of a header parameter, `lo <= wanted <= hi`, uses no index of `hi` now:
where that index found the few rows of 500,000, the latest five take 166 ms, 1.1 before.
One that starts with `lo` serves as before.

In a single file, a column of a source without a shape can be an ENUM or a SET, from whose
index MySQL reads no range. A test of one for `"0"` reads the whole table now: where 400 of
500,000 rows match it takes 160 ms on an ENUM and 220 on a SET, 2 before, and the latest
five rows 2 to 3 ms, 0.3 before. Give the source a shape that declares the column as
`Text`, and the test keeps `=` and its time. A test of a column of no stated type that
holds an `any(...)` within another `any(...)` is `COALESCE(a = b)`, which uses no index:
155 ms for 400 of 500,000 rows and 2.4 for the latest five, 2 and 0.5 before.

A test over a source table of `ENGINE=MEMORY` with an index on the `Float` can still
miss a zero. Details:
[Float values](../language.md#a-float-equality-that-mysql-answers-from-an-index).
