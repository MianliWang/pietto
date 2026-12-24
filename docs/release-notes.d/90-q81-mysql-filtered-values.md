### A `where` keeps a MySQL row from failing the statement

MySQL computes a value that can fail, such as `amount / quantity`, only for the
rows that the `where` of its relation keeps, also where a later relation tests
the value:

```pietto PIE-S2106
shape Order:
    id: Int
    amount: Int
    quantity: Int

source orders: Order = mysql.table("orders")

query rates:
    from orders
    where quantity != 0
    select id, rate = amount / quantity

query high:
    from rates
    where rate > 5
    select id, rate
```

MySQL merges `rates` into `high` and tests `rate > 5` first. With the errors that
this release adds for a zero divisor, a `Float` product or quotient that rounds to
zero, a date outside the calendar, a `Decimal` past its type and a text past the
server's packet, a statement would fail for a row that `rates` filters out, where
`0.2.7` returned the other rows. The SQL therefore computes such a value in `CASE
WHEN <the filter> THEN <the value> END`, in a project and in a single file. A filter
protects a value where the value reads every table that the filter tests. This covers
the `where` of the value's relation and of those before it, a test of one table in the
`on` of an INNER JOIN, and one of the table whose row the JOIN can leave out in the
`on` of a LEFT or RIGHT JOIN, also where groups, a window, a `distinct`, a set
operation, an outer JOIN or a `let` with a `capture` stands between the filter and the
test. A `having` in a single file keeps a group from failing the statement too: there
each output with such an error reads the group keys by `MIN`, and MySQL computes it
after the `having`.

In a statement with a LEFT, RIGHT or FULL JOIN the errors of an `Int` `/` or `%` and of
a `Float` `/` or `*`, and a `lower` or `upper`, have another form,
`IF(<failure>, <error>, 1) * (amount DIV quantity)`: through a CASE, MySQL would not see
that a later condition makes an inner JOIN of the outer one, and such a statement took up
to 1,500 times as long. A row that the filter removes has a value that is computed with
zeros there: it neither fails nor makes MySQL warn, and `mysql_rows` would refuse a
result with a warning. With these forms the median of about 1,650 statements that were
timed, with and without indexes, takes as long as before, and none of these more than
about twice as long by these forms. A value that MySQL computes for each joined row, such
as `t.amount / r.quantity` of both tables of a JOIN, an INNER one too, takes longer where
a later relation tests it: over two million joined rows it took 2.3 to 6.3 times as long
as in `0.2.7`. In a single file the factor gives a `sum` or the `Text` of such `Int`
quotients, and a `Float` quotient that MySQL computes as a DECIMAL, a column type with
more digits; their values are the same.

A filter that tests a table which the value does not read, or reads another relation
(`any`, `in`), a parameter or `now()`, that stands in the `on` of a FULL JOIN, or that
tests a captured column in a `let` with a `capture`, is not enough: whether the
statement fails then depends on MySQL's plan. The same holds for a value that is
computed after a LEFT JOIN of such a `let`, and for a test in the same `where` as the
value, `where quantity != 0 and amount / quantity > 5`, if a JOIN compares `quantity` with
a column of another table. An `Int` or `Float` `+` or `-`, an `Int` `*`
and a result past the largest `Float` fail by MySQL's own error, as before, and no filter
in an earlier relation is enough for them. Write the conditional there,
`amount / quantity if quantity != 0 else None`. The language page lists [which
filters are enough](../language.md#filtered-values), and what PostgreSQL and
DuckDB, whose SQL is unchanged, do.

Other statements keep their SQL: those without such a value behind a filter, and those
where no condition and no `having` reads one. A statement with the CASE is longer, and a
CTE that it reads can have more columns: `kept`, one for each set of tables that its
filters test, and beside an outer JOIN `bare1`, `bare2`, ..., a value computed with zeros.
Where the condition stands above groups or a window, `kept` is also their last key, with
the same value in every row. The filters count for the size limits: a chain of relations
that each filter their rows and divide the last one's column is refused up to three
relations sooner, and up to six where each filter divides that column too (PIE-B1000, or
PIE-B1007 in a project), and so are many tested values through long filters. A filter that
is costly to test, such as `matches`, is tested once more for each such value.

| Surface | Before | Now |
| --- | --- | --- |
| MySQL SQL of an `Int` `/` or `%`, a `Float` `/` or `*`, an `add_months`, an `lpad` or a checked `Decimal`, behind a filter, that a later condition reads | the value | `CASE WHEN <filter> THEN <value> END`, or beside an outer JOIN `IF(<filter>, <value>, <value computed with zeros>)`; a CTE that it reads can have more columns, `kept` and `bare1` or `__pietto_kept` and `__pietto_bare` |
| MySQL, a single file, `group by a, b`, `v = a / b` and `having b != 0` | the groups | the groups; the SQL of `v`, as of each output with such an error beside a `having`, reads `MIN(a)` and `MIN(b)` |
| MySQL SQL of `lower` and `upper` in a statement with an outer JOIN | `LOWER(name)` | `IF(CHAR_LENGTH(LOWER(name)) < CHAR_LENGTH(name), ..., LOWER(...))`; `CASE WHEN` for the `IF` in any other statement |
| Project JSON, `ranges` of such a MySQL statement | the roles of the value | also `kept_open`, `kept_and`, `kept_then`, `kept_else`, `kept_close`, `kept_item`, `kept_alias`, `kept_scope`, `kept_qualifier`, `kept_column`, `kept_key`, `kept_all`, `kept_true`, `kept_missing`, `kept_missing_column`, `division_guard_minus` and `division_guard_differs` |
