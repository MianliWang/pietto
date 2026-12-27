### An `Int` beside a `Float` in every project

A project now emits SQL for an `Int` and a `Float` in `+`, `-`, `*` and `/`, in a
comparison, in a chain and in `same_value`, on PostgreSQL, MySQL, DuckDB and SQLite:

```pietto
shape Line:
    id: Int
    qty: Int
    boxes: Int
    price: Float
    budget: Float | None
    line_key = unique(id)

source lines: Line = postgres.table("app.lines")

query costs:
    from lines
    where qty * price > boxes and 1 <= qty <= budget
    select id, cost = qty * price, share = Float(qty) / boxes
```

Until now `check` accepted each of these forms and `emit-sql --project` refused them:

| Target | Before |
| --- | --- |
| PostgreSQL, MySQL | BLOCKED PIE-B1003 `arithmetic_operand_not_admitted`, `comparison_types_not_admitted` or `between_types_not_admitted` |
| DuckDB | BLOCKED PIE-B1003 `select_expression_not_admitted`, `filter_predicate_not_admitted` or the word of the clause |
| SQLite | BLOCKED PIE-B1003 `expression_not_admitted`, but for arithmetic in an output computed over aggregates |

`qty * price` means `Float(qty) * price`, and the SQL writes that conversion:
`CAST("s0"."qty" AS pg_catalog.float8) * "s0"."price"`. An `Int` past 2 to the power
of 53 becomes the nearest `Float`, as it does in a single file. SQLite compares an
integer with a REAL exactly, so its SQL converts the `Int` of a comparison too, and the
four targets give the same rows.

A SQLite single file also takes the comparisons, which it refused with PIE-B1000
(`SQLite single-file SQL compares only values of one type`).

A chain compares each neighbouring pair by itself, in single files and projects:
`boxes <= qty <= budget` means `boxes <= qty and qty <= budget`, and `boxes <= qty` is an
exact comparison of two `Int` values. The SQL is one BETWEEN over `Float` values only where
that gives the same rows, as in `1 <= qty <= budget`; otherwise it is a test for each
bound, for `Decimal` values too. A PostgreSQL single file keeps its BETWEEN, which does the
same. A project refuses a chain of two tests around a header parameter, a read of another
relation or another such chain, on DuckDB around a function call too, and on SQLite
around everything but an `Int` column or literal and with a `Decimal` bound: write the two
comparisons with `and` there.

In a DuckDB project, `boxes <= price <= Float(qty)` and `boxes <= price <= qty`
give the same `BETWEEN`. A bound such as `Float(100 / qty)` still uses `CASE`
to skip the division when the first comparison is false.

A PostgreSQL project takes an `Int` field beside a `Float` field in the `on` of a FULL
JOIN. On MySQL that `on` still needs two fields of one type (PIE-B1003
`full_join_not_admitted`), and a header parameter still cannot be an operand of a
`Float` `*` or `/` (`float_operand_parameter_not_admitted`).

In a project the warning `PIE-S2106` names `Float(x) / y`, as in a single file. The
suggestions of `comparison_types_not_admitted`, `between_types_not_admitted`,
`expression_not_admitted`, `select_expression_not_admitted` and
`filter_predicate_not_admitted` name the new forms.
