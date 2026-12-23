### Scalar forms wherever a JOIN query has a condition

PostgreSQL and MySQL projects now emit a scalar call, a literal list, a
comparison chain, a conditional and a cast in a JOIN's `on`, in the `where`,
`let` and `qualify` of the query with the JOIN, and in the `qualify` and the
group tests of a query that reads its rows. A SELECT item took them already.
Each place refused them with PIE-B1003 `join_shape_not_admitted_in_slice7`,
while a single file emitted the same query.

```pietto
query late_orders:
    from customers
    left join orders on orders.customer_id == customers.id and lower(orders.status) == "late"
    where coalesce(orders.total, 0) >= 0
    select customer = customers.name, total = orders.total
```

The filter in an `on` stays there, so this LEFT JOIN returns every customer.
The operand rules of each target are unchanged
([Emission rules](../project-package.md#emission-rules)). The `on` of a FULL JOIN
still takes only equalities between fields of the two sides: `Int` or `Float` on
PostgreSQL, and on MySQL the types that
[its section](../language.md#mysql-project-full-join) lists. A window beside a JOIN
is still partitioned and ordered only by fields, not by a computed `let`.

`same_value` in an `on` stays refused outside the null-safe JOIN statements of
[Expressions](../language.md#expressions), and so does one in a
`where any(...)` or `not any(...)` before a JOIN. Where the target takes `==` of
the two operands, the refusal now writes the same test out: `(a is None and b is
None or a is not None and b is not None and a == b)`. For two numeric types, and
for `Float` on MySQL, it names a single file instead.

MySQL R2 `save_recoverable` and `recover` refuse a query with one of these forms,
and one that groups over a set or a graph walk
([below](#grouping-over-values-sets-series-and-graph-walks)), with PIE-R1004
`recovery_form_not_admitted`, as for every form that MySQL projects opened since
`0.1.11`.

`compile_query` takes a grouped query with a JOIN whose `let` reads an `any(...)`
or a header parameter. It refused one that `emit-sql` had verified, with PIE-R1004
`COMPILED_AGGREGATE_DEPENDENCY`.

### PostgreSQL FULL JOINs over two integer widths and over dates

A PostgreSQL project FULL JOIN matches two `Int` fields of different widths, such
as an `int4` and an `int8` (before, PIE-B1003
`full_join_equality_outside_reviewed_int_domain`), and a query with one may read a
`Date`, `Timestamp` or `UUID` field of its inputs (before, PIE-B1003
`scalar_meaning_requires_field_projection`), as on MySQL. A CROSS JOIN beside a
read `Timestamp` or `UUID`, and a FULL JOIN whose key is such a field on PostgreSQL, stay refused.

### Grouping over VALUES, sets, series and graph walks

A project query groups or aggregates directly over a `values` relation, a set
operation, a table function or a [recursive `let`](../language.md#recursive-relation-lets).
`check` refused all of them with PIE-S2333 and asked for another relation in
between.

```pietto
query stock:
    let counted:
        values(item: Text, amount: Int):
            "bolt", 4
            "bolt", 7
            "nut", 2
    from counted
    group by item
    select item, rows = count(), most = max(amount)
```

DuckDB and SQLite projects emit it too, within their own rules for groups. A
query that groups the rows of a JOIN with a `values` relation, a table function or
a walk keeps PIE-S2333; join in one query and group in the next.

### `first` and `last` need a proven order over every project input

A project now checks the order of `first(x, order by ...)` and `last(...)` over a
`values` relation, a set operation, a table function, a graph walk, and a table or
query that reads one of these or a JOIN, and it checks a call inside a larger
SELECT item, such as `coalesce(first(x, order by day), 0)`. An order that may tie
is PIE-S2104, as in a single file. Before, a project emitted such a query, and the
database picked one of the tied rows.
