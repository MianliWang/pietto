### Projects take a condition at every place on each target

A project of PostgreSQL takes the same tests in `where`, in the `on` of a JOIN,
in `having` and `qualify`, in an aggregate's filter, inside `any(...)` and in a
`let` that one of these reads. DuckDB and SQLite projects refused many of them
at one place or another, and DuckDB took some only once a second query read the
first:

```pietto
query first_orders:
    from orders
    where year(placed) == 1995 and id % 2 == 0 and lower(note) != "test"
    select id, placed

query open_items:
    from orders
    let i = items
    left join i on i.order_id == orders.id and i.kind == "open"
    select id = orders.id, item = i.id
```

Both queries now emit on all four targets. DuckDB answered the first with
PIE-B1003 `filter_predicate_not_admitted`, and DuckDB and SQLite the second with
`query_shape_not_admitted` or `join_condition_not_admitted`, although PIE-S2383
tells the author to move such a test into the `on`.

DuckDB projects now take:

- in a single query, each test that they take when another query reads it, a
  header parameter included. A query over a source with a `UUID`, `Bytes` or
  `Json` field goes that way too;
- in an `on`, any test of the two inputs: `<`, a literal, a parameter, a
  computed value, `any(...)`, `Decimal` fields of two scales, `UUID` fields, and
  `inner join r on True`;
- `any(...)` and `not any(...)` with `!=`, `like` and each other test of a
  `where`, also in an `on` and in a `where` before or between JOINs;
- after a JOIN, a `group by` of a `let`, and a `having` over a `Decimal`,
  `Date` or `Timestamp` output;
- a constant as an output or an `order by` key, as in
  `select region, label = "all", total = sum(amount)`, also after a JOIN, and a
  parameter as an output beside such a clause.

SQLite projects now take:

- a `where`, `on`, `group by`, aggregate, window or `qualify` over a `let` that
  computes a value, and a `let` that holds an `any(...)`;
- any test of a `where` in an `on` and in a `qualify`, and any admitted
  `order by` key after a `qualify`;
- windows over groups;
- `any(...)` in an `on` and in a `where` before a later JOIN;
- the calls of a row in the argument of an aggregate, as in `count(lower(note))`.
  An `on` that holds an equality and a test that SQL checks, such as
  `o.k == r.k and r.weight * 2.0 > 9.0`, finds its rows by an index.

Both now take, at each of these places, a `UUID` in `<`, `<=`, `>` and `>=`,
chains, `in` lists, `same_value`, `coalesce`, `nullif` and conditionals, and a
`Date` beside a `Timestamp`, where the `Date` is the midnight that begins it.
DuckDB takes `same_value` of two `Bytes` and of `Decimal` values with any number
of decimal places too, a `nullif` that begins with `None`, and a list or a chain
of two literals beside one `Date`, as in `"2024-03-01" in ("2024-02-29", day)`.

MySQL projects now take a `Decimal(p, s)`, `Date`, `Timestamp` or `UUID` header
parameter wherever PostgreSQL does. Before, one JOIN, `let`, `group by`,
`order by` or `limit` in the query was enough for PIE-B1003
`parameter_type_not_admitted`. A `Decimal` of more than 30 decimal places keeps
that word, with a suggestion that names a type that MySQL has. On PostgreSQL and
MySQL `months_between`, `add_months` of a `Timestamp` and `date_trunc("week", x)`
take a header parameter as an argument too.

Where a condition of a MySQL project keeps a row for an equality of an exact
number and a parameter of another type, such as `n == p` of an `Int` field and a
`Decimal` parameter, the SQL is
``(`n` IN (CAST(? AS DECIMAL(9, 2)), NULL))``, which compares the two values as
they are and still reads the index.

A clause that reads what an earlier one computes stands in a `WITH` relation of
its own on SQLite, and a statement of DuckDB that one stage cannot write in
[stages](../spec/duckdb-arrow-route-v1.md#multiple-stages). On SQLite, in single
files too, a relation is `AS MATERIALIZED` where its reader would repeat its
tests under `and` and `or` more than 40 times, as a chain of queries
`ok = ok and big or ok and small` does: SQLite 3.53 needed more than 3 GB to
prepare seven such steps. **Every other statement that emitted before keeps its
SQL.**

Still refused, with a suggestion that names another way: a read of a `let`
relation with `capture` lines on DuckDB and SQLite, but for a `collect` on DuckDB,
which `any(...)` replaces;
on SQLite `matches(...)`, a `like` whose pattern is not a literal and `round` of
a `Float`; and on both a `UUID` as a key of `group by`, `order by`, `distinct` or
a window and as the argument of an aggregate. The first blocker of a refused
DuckDB query now names the clause that no form of its SQL takes.
