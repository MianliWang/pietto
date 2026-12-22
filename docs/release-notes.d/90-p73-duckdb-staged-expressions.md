### DuckDB stages take the expressions of one stage

A DuckDB statement with more than one block, such as a JOIN stage, a read of
another query or a relation `let`, refused in its blocks much of what a
single-stage query admits. Each block now takes `in` and `not in` lists,
inclusive chains, `like`, nested scalar calls such as
`coalesce(substr(note, 1, 2), "")`, `Float(n)` and `Text(n)` of an `Int`
and a conditional with a `None` branch. A `Text` literal beside a `Date` or `Timestamp` value and a
number literal beside a `Decimal` value take that type, as they do in one
stage:

```pietto
query recent:
    from orders
    where o_comment not like "%special%requests%"
    select o_orderkey, o_orderdate, o_totalprice

query result:
    from recent
    where:
        "1995-01-01" <= o_orderdate < "1996-01-01"
        o_totalprice > 1000
    select o_orderkey
```

`Decimal` and `Float` `+`, `-` and `*` work in every block, with the
one-stage checks: a Decimal result keeps the precision and scale its
operands prove within 38 digits, and a `Float` result outside binary64 or a
product of non-zero values that rounds to 0 fails the statement. `sum` and
`avg` take a `Float` expression, and with one source read and no JOIN `sum`
takes a `Decimal` expression that it computes itself, such as
`sum(l_extendedprice * l_discount)`. A number literal inside the `Decimal`
argument of a `sum`, `min` or `max`, as in
`sum(l_extendedprice * (1 - l_discount))`, is refused at check with
`PIE-S2315`. A `Decimal` that a `let` or an earlier block computes is still no
`sum` input: `sum(net)` after `let net = l_extendedprice * l_discount` is
refused at the call, and `sum(p)` after `let p = l_extendedprice` reads the
field. A single query with a `let`
value or a `Float` division is now built in stages too, so it can group by a
key that a `let` names.

A `Float` `/` of two `Float` values now emits on DuckDB. It fails with
`PIE-R3003` where PostgreSQL's float8 division fails: the new detail
`DUCKDB_FLOAT_DIVISION_BY_ZERO` for a zero divisor, `DUCKDB_FLOAT_OVERFLOW`
for a quotient outside binary64 and `DUCKDB_FLOAT_UNDERFLOW` for a non-zero
dividend whose quotient rounds to 0.

A refused node of a staged statement that one stage refuses too is now
reported once, at its own site, under the rule of the clause that holds it.
The one-stage rules no longer blame the JOIN, the `from` or a `group by` key
around it. A statement that the stage path does not take keeps the one-stage
blockers, such as one with a header parameter, one over a source with a
`UUID`, `Bytes` or `Json` field or a single query that joins without a window;
[Multiple stages](../spec/duckdb-arrow-route-v1.md#multiple-stages) and
[Compile refusals](../spec/duckdb-arrow-route-v1.md#compile-refusals) give the
conditions. The suggestion of `duckdb_grouping_not_admitted` now says how to
group by a computed value.

A `Decimal` `sum` or `avg` over JOIN rows or of a value computed in an earlier
block, `avg` of a `Decimal`, a mixed `Int` and `Float` operation and the
as-of JOIN form stay refused. Statements that emitted before keep their SQL:
stages that need one of the new forms take a single query only when one stage
refuses it, so a single query that one stage writes, ordered by a selected
name or with a nested projection as well, keeps its one-stage SQL.
