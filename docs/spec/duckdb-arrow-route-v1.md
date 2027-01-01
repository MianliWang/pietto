# Pietto DuckDB Arrow Route v1

## Status

Pietto 0.2.10 emits DuckDB query SQL for schema 2 and 4 projects. A
single-file query cannot target DuckDB. [Change reports](cli-json-v1.md#emit-change)
can target DuckDB from a file or a project. Pietto never applies a change.

The alpha [`duckdb_arrow` route](#execute-api) runs one compiled project
query in memory. Install `pietto[execute-duckdb]==0.2.10`. The wheel
includes DuckDB 2.0.1 and the extra installs `pyarrow==27.0.0`.
A separate Python `duckdb` package has no role in execution.

| Question | Scope |
| --- | --- |
| What can I read? | [Typed VALUES and Arrow tables](#admission). Supply one input per distinct key, or `access=()` for no physical inputs. The route copies only the columns that the query [reads](#capture). |
| What can I express? | For joins, filters and grouping see [Admission](#admission). For windows, ordered aggregates, local relations and set operations see [Multiple stages](#multiple-stages). [Arithmetic](#arithmetic) gives the overflow checks. |
| What are the limits? | [Capture](#capture) accepts up to 1 GiB of the columns that the query reads, over all inputs, and any number of rows. DuckDB runs within 2 GiB, on four threads. The caller raises each with [`resources`](#resources). [Session and attempt](#session-and-attempt) covers result delivery. These limits do not bound process memory. |
| Where is execution qualified? | Linux x86-64 with glibc 2.28 or later, CPython 3.13.13, the bundled engine and the pinned PyArrow. See [Qualification](#qualification). Other combinations, including CPython 3.14, remain unverified. |
| What is checked at run time? | PyArrow identity before capture, then the engine version and source ID and the session settings when the attempt opens. There is no check that restricts requests to the qualified operating system. |

From the freeze release `0.2.3`, the emission side changes only as the
[compatibility policy](compatibility-policy-v1.md) allows: the `duckdb` dialect
value, the `duckdb.arrow` source, the contract target, the admitted forms, the
compile refusals with their details and order, and the SQL. The `duckdb_arrow`
route stays alpha, with `DuckDBArrowInput` and `DuckDBArrowResources`: a
`0.2.x` release may change its route limits, such as the capture limits and
`memory_limit`, its `detail` words and session settings, accept a newer
qualified release in place of today's, and add optional request inputs;
its route name, its existing request fields and their types, the error
classes and `PIE-R` codes of its refusals, `ResultBatch` and the result
contract stay ([execution](../execution.md)).

### Qualification

The [support matrix](support-matrix-v1.md#receipts) records the DuckDB
v10 run on the native wheel on 9 December 2026. The receipt covers
its own cases and identifies two differences from the Python implementation.
It predates the additions in 0.2.7 through 0.2.10. See the [SQL tests](../../tests/test_sql_duckdb_emission.py)
and [execution tests](../../tests/test_execution_api_duckdb_arrow.py) for
current examples. The Arrow readiness checks on 3.13 and 3.14 cover a
subset of queries. Passing them does not qualify a new platform.

The [first release of this route](../phases/phase-79/completion-audit.md)
and the [grouping](../phases/phase-79/b2-completion-audit.md) and
[second-tier](../phases/phase-79/t2-completion-audit.md) audits record
the original scope and tests. The Python route in 0.2.2 used DuckDB
2.0.0. Version 0.2.3 moved to 2.0.1 (D79.32). From 0.2.4 the route
uses the [engine in the extension](#duckdb-201-pin-facts-d7932).
The Python 3.12 checks in [Pin facts](#pin-facts) predate the native
wheels. See the [decision record](../decisions.md) for the original
limits, including D79.04, D79.17–30, PL.47 and PL.50. The original
integer rules required static bounds. The [current rules](#arithmetic)
also admit calculations with runtime overflow checks.

## Admission

| Admission | Exact limit |
| --- | --- |
| Project and source | An explicit-module project (`schema_version = 2`), or from `0.2.5` for emission and execution a package-root project (`schema_version = 4`, [Compiling a package-root project](../project-package.md#compiling-a-package-root-project)), whose statement reads a nonempty typed VALUES relation or one or more physical sources, each physical source declared `source x: Shape = duckdb.arrow("key")`. The key is one non-empty string literal, used exactly: no normalization, trimming or case folding. Two sources may have one key, and one source may be read twice through a row-input alias; each is still a read of its own. |
| JOINs | The first source read, then each further source read joined to the rows so far in the order written. An `inner join`, `left join`, `right join` or `full join` has an `on` that is any test that a `where` in [multiple stages](#multiple-stages) takes, over fields of the joined source read and of the earlier ones: a comparison of two fields, with a literal, a parameter or a computed value, `<` as well as `==`, a scalar call, a `Bool` field or an `any(...)`, combined with `and`, `or` and `not`. One stage writes an `on` that is one `==` or `same_value`, or an `and` of several, each between a field of the joined read and a field of an earlier one, both of one type, or two exact numbers (`Decimal` fields of any precision and scale, or a `Decimal` and an `Int` one) where one type of at most 38 digits holds both; any other `on` has a stage for each JOIN. A `Float` key matches `-0.0` with `0.0`, and a NULL key matches nothing (*derived*) but by `same_value`, which matches two NULLs. A row-input alias (`let c = customers`, then `inner join c on ...`) is a read of its source like any other, so one source read twice, such as a self-join of `customers` through that alias, is two reads, each with fields and a registered name of its own, over one input, as two sources with one key are (D79.29). `cross join` takes no `on`. The two [backward asof JOINs](../language.md#backward-asof-join) additionally compare two `Date`, two `Timestamp` or two `Instant` fields, including where the equality key list is empty, and in a JOIN stage of [multiple stages](#multiple-stages) too, there with keys of a type other than `Bytes`. The equality keys of an asof JOIN have one type, which is not `UUID`, `Decimal` ones the same precision and scale. A `where any(...)` or `where not any(...)` can stand before, between and after the JOINs, and filters the rows so far. An `Int` beside a `Float` is compared as `Float(x)`, as a `Decimal` is. The language's fan-out laws still apply: a `sum` or a `count(field)` over JOIN rows needs the language's fan-out proof, such as `on` keys that match a declared unique key of the joined source, or a non-null declared unique key of the joined source that the `group by` holds whole, while `count()`, `min` and `max` need none (PIE-S2333, [Aggregates](../language.md#aggregates-and-grouping)). The number of sources has no limit of its own beyond `columns`, `nodes` and the capture limits (D79.17, D79.28, D79.29). |
| Relational shape | The source reads and their JOINs, then at most one `where`, at most one `group by`, the final projection with optional `distinct`, at most one `having`, at most one `order by` and at most one `limit`. One stage writes the `where` and the `having` that the next row states, and [stages](#multiple-stages) any other one. For windows, `qualify`, a relation `let`, a derived source or a set operation, see [Multiple stages](#multiple-stages). A table function or a JOIN outside the admitted conditions remains unsupported. |
| Predicates | In one stage, a `where` reads fields of the read sources and a `having` reads the query's selected outputs. Each is built from comparisons `a <op> b`, where `<op>` is `==`, `!=`, `<`, `<=`, `>` or `>=`, one side is a direct read (of a source field in `where`, of a selected output in `having`), the other is a direct read, a literal or a parameter read, and both have one type, `Int`, `Text`, `Bool` or `Float`, or in a `where` also `Date` or `Timestamp`, or both are `Decimal` or `Int` values of which one is a `Decimal` (the next row gives the literals they take), or one is a `Decimal` or an `Int` and the other a `Float`, and the first is compared as `Float(x)`; in a `where` also from `x is None` and `x is not None` of such a read; and from `and` and `or` of these, and in a `where` also `not`. A `having` with a NULL test, a `not` or a sign, such as `n > -1`, has a stage. A `where` also takes a Boolean field, a supported Boolean scalar, an inclusive chain `lo <= x <= hi` and `x in (...)` or `x not in (...)`. Here `x` is a direct read. Each non-NULL bound or option follows the same matching rule as a comparison. Decimal operands must fit a common exact width of at most 38 digits; others have a stage, which compares them as [pairs](#comparison-pairs). A `having` also compares a `Decimal` output with a `Decimal`, an `Int`, a literal or a parameter in this way. Any other predicate, such as `year(day) == 2024`, `amount % 2 == 0`, `lower(note) == "x"`, a `Date` beside a `Timestamp`, an order of two UUIDs or a `having` comparison of a `Date` output, has a stage, whether or not another query reads this one. |
| Literals | `Int`, `Float`, `Text` and `Bool` literals. A read of a [constant](../language.md#constants-in-projects) is the literal of its declared type, a `Date` or `Timestamp` one also beside a field of its type, as the `Text` literals below are. The language reads a sign before a number as a unary operator, so in a `where`, and as an operand of selected arithmetic (such as `price * -2.0`), a unary `-` whose operand is a number literal is admitted as one signed literal, that literal's negation, such as `-5`, or `-0.0`, a negative zero (*derived*). A sign applied to a direct read is also admitted in a projection under the [arithmetic rules](#arithmetic). Other forms such as `+5` or `- -5`, and every sign in a `having`, are written in [stages](#multiple-stages). A `Text` literal that holds NUL is refused (rule 8b). A `Date` or `Timestamp` read compares with a `Text` literal that spells one value of its type as a [top-level constant](../language.md#top-level-constants) does: `"YYYY-MM-DD"` from 1000-01-01 to 9999-12-31, or `"YYYY-MM-DD HH:MM:SS"` with up to six fractional digits from 1000-01-01 00:00:00 to 9999-12-31 23:59:59.499999; a day that does not exist is PIE-S2105, and any other text, such as `"2024-2-29"`, a date for a `Timestamp` or a `T` separator, is refused (rule 8) (*derived*). A number literal beside a `Float` is the nearest `Float`, with or without a decimal point ([Number literals](../language.md#number-literals)). A `Decimal(p, s)` read compares with a number literal, signed or not, as the exact decimal number that it writes, trailing zeros included (D76.02 E8), whose own precision `q` and scale `t`, its digits and its fractional digits, fit with `p` and `s` in 38 digits, `max(p − s, q − t) + max(s, t) <= 38`; another has a stage and is compared as a [pair](#comparison-pairs), and one of more than 38 digits of its own is refused (rule 8). A literal of an inlined `def` or `relationship` body keeps its digits (*derived*). |
| Projection | Without `group by` or an aggregate: direct reads of source fields. With either: direct reads of `group by` keys and the aggregates `count()`, `count(f)`, `count_distinct` of one or more direct fields, `sum(f)` of an `Int`, `Float` or `Decimal` field `f`, `avg` of an `Int` or `Float`, `stddev`, `pstdev`, `variance` and `pvariance` of a `Float`, and `min(f)` and `max(f)` of an `Int`, `Float`, `Date`, `Timestamp`, `Instant` or `Decimal` field `f`, each over a direct read of a source field. Also arithmetic ([below](#arithmetic)): `a + b`, `a - b`, `a * b`, `-a` and `+a` over `Int`, `Float` or exact Decimal operands, and integer `/` and `%`, each operand a direct read of a source field (of a `group by` key, when the statement groups or aggregates), a literal, a signed literal as the literals row states (`price * -2.0`) or a parameter. One stage writes them where one operand at least is a read, and [stages](#multiple-stages) a constant such as `True`, `-1.5` or `1 + 2`. The [scalar expressions](#scalar-expressions) below are also admitted. Other computed values and aggregates stay refused; for `avg` of a `Decimal` and computed inputs to aggregates and windows see [Multiple stages](#multiple-stages). |
| Models and totals | [Stages](#multiple-stages) compute measures over each relation's rows and [totals](../language.md#totals-and-shares) over the same filtered input. Each part must meet the route's rules. |
| Grouping | Each `group by` key is a direct read of a source field, optional or required. `Bytes` and `Json` are excluded. NULL keys form one group, and a `Float` key puts `-0.0` and `0.0` in one group (see [Float values](../language.md#float-values)). The number of keys has no limit of its own beyond `columns` and `nodes`. [`rollup(...)`, `cube(...)` and `grouping sets(...)`](../language.md#subtotals-and-totals) take the same keys, in a stage of their own ([multiple stages](#multiple-stages)). |
| Order and limit | With `distinct`, every order key must be among the selected values. Each `order by` key is ascending or descending. `Bytes` and `Json` are excluded. In a query without `group by` or an aggregate, order by a source field, a SELECT output or an expression that would be admitted as a SELECT item, over one source read or JOINs and with or without parameters; one that reads another relation is a key only by the name of its output. In a grouped query it is a selected output (PIE-S2321): a `group by` key, an aggregate or a value computed from them, such as `order by r` after `r = price * 2.0`. With an aggregate and no `group by` the language refuses any `order by` (PIE-S2333). The `limit` is the non-negative `Int` that the language takes, from 0 to 2^63−1, a literal (PIE-S2307) or a parameter, whose value each binding checks. When either form can keep some rows and drop others, it needs an [order whose ties cannot change the result](../language.md#rows-that-tie-in-an-order) unless all rows agree on every selected value. For example, `select marker = 31` with `limit n` needs no order and keeps two copies of 31 for `n = 2` on three input rows. |
| Parameter | Any number of declared parameters, each optional or required `Int`, `Text`, `Bool`, `Float`, `Date`, `Timestamp`, `UUID` or `Decimal(p, s)` with `p` at most 38, each read at least once in the statement, with one stage or several, and also as a LIMIT, a window frame offset or a window argument; one parameter may be read several times. In a `where` or a `having`, a `Decimal` parameter compares with a `Decimal` of any precision and scale and with an `Int`, as the predicates row states. Values bind through the existing exact binding (`execute(parameters=...)`, PIE-R1006). |
| Columns | Source and result fields are `Int`, `Text`, `Bool`, finite `Float`, `Date`, `Timestamp`, `Instant`, `UUID`, `Bytes`, `Json` or `Decimal(p, s)` with `p` at most 38, and a result field also a computed [`Duration`](#durations) and a [collected list](#collected-lists) of rows of these types but `Instant`, `Duration`, `Bytes` and `Json`; a `Decimal` has its precision and scale written in the field's type or the alias it uses, each with its compiled nullability, in source order. A plain `Decimal`, a `Decimal` with `p` above 38 and every other type are refused (rule 10). A `left join` makes the joined read nullable, a `right join` makes all earlier reads nullable and a `full join` does both. An arithmetic value is nullable when an operand is an optional parameter, a field declared optional or a field that a JOIN makes nullable; it takes no proof from an `inner join`'s `on`, which can make a direct read of the same field non-null (*derived*). |
| Literal policy | `preserve` only. |
| Entry points | `pietto check --project`; `pietto emit-sql --project ... --dialect duckdb`, with or without `--all`; `compile_sql`, `compile_all_sql` and `compile_query` with `dialect="duckdb"`; `execute(route="duckdb_arrow")`, from `0.2.5` for a query of a package-root project too; `export_bundle` and `load_bundle`, but not for a query of a package root. |

`Bytes` and `Json` have a smaller surface than other source fields.
Read either field directly or test it with `is None` or `is not None`.
Two `Bytes` fields also admit `==` and `!=`, including equality JOIN
keys. A `Json` field has no implicit comparison. Neither type is an
ordering, grouping, DISTINCT, aggregate or parameter type on this route.
So no proof uses a declared unique key that contains `Json`, and no
attempt checks one.

A `UUID` field or query parameter is a result, and every condition takes it as
on PostgreSQL: a NULL test, each comparison with another UUID, a chain, an `in`
list, `same_value`, `coalesce`, `nullif` and a conditional. UUIDs order by their
bytes. Either side of a comparison can be NULL
and the comparison then returns NULL. For example, `where chosen is None
or uid == chosen` accepts every row when the caller binds `chosen` to
`None`, including rows whose `uid` is NULL. With a UUID bound, it accepts
only matching rows. `in` and `not in` can also look a UUID up in a relation. A `Text` literal beside a UUID is the [UUID that it
spells](../language.md#uuid-literals), written as its 16 bytes. A UUID is an `order by`, `group by`, DISTINCT
and window key too, a column of every set operation, and `count` and `count_distinct` take it. This route admits no UUID as the value of
another aggregate or of a window, and no conversion to or from `Bytes` or `Text`.

A `where` comparison can also read a checked calculation on either side, such
as `where amount + 1 > 3` or `where amount + id > 3`.
The intermediate uses `HUGEINT` and converts back to `BIGINT` before
the comparison. Overflow fails the statement. An `order by` key that names a
SELECT output or repeats a SELECT item reads its output position. Any other
computed key writes the expression as a SELECT item would, with the registered
name before each field, since DuckDB reads a bare name in an `ORDER BY` as an
output first.

Without `order by` a result is a bag: row order is not part of it, and B1's
qualification compares multisets of
rows. With `order by` the rows come in key order, rows that tie on every key
have no promised order, and `-0.0` and `0.0` tie. A `limit` keeps the first rows
of that order, which [must lead to single
rows](../language.md#rows-that-tie-in-an-order).
`select distinct` merges equal result rows, treating two NULLs as equal
and both signs of floating zero as equal. A `Float` zero that stands for
equal rows, as a group key, a distinct value, a row of a set operation other
than `union all`, a `min` or a `max`, is always `0.0` ([one zero](#sql)).
`count_distinct(x, y)` ignores rows where
either argument is NULL before counting unique pairs. The same rule applies
to one field or a longer tuple, including a tuple across sources.
Both `count` and `count_distinct` give a non-null `Int`, 0 over no rows.
`sum` ignores NULLs and returns [zero of its result type](../language.md#a-sum-over-no-rows)
over no rows or only NULL values. Its result is non-null, an `Int` for an
`Int` input, a `Float` for a `Float` and a [`Decimal`](#decimal-sums) for a
`Decimal`. `min` and `max` keep their argument's type and return NULL when
there are no values. An ordinary `group by` over no rows gives no rows,
and an aggregate without `group by` gives one row.

An `Int` sum outside signed 64 bits fails the statement with PIE-R3003 (`phase`
`query`) and never returns a wrong value. Whether the statement fails when
the out-of-range group is removed by a `having` on another output depends on
DuckDB's plan: it may fail, or return the other rows correctly (*derived*; the
second was observed, see [B2 pin facts](#b2-pin-facts-t00)), and so may a
statement whose out-of-range group lies beyond the `limit` (failing was
observed), as the language leaves such failures to the plan
([Aggregates](../language.md#aggregates-and-grouping)).

### Decimal sums

`sum` of a `Decimal(p, s)` value is a non-null `Decimal(P, s)`, where `P` is
`p + 19`, but at most 38. For example, if a table selects
`v = Decimal(amount, 14, 2)` from a `Decimal(33, 2)` field, `sum(v)` has type
`Decimal(33, 2)`. The conversion still fails for a value outside the 14 digits.
The value is a field or computed, over a whole
relation, groups, JOIN rows, windows and earlier blocks. The
sum is exact in every order of the rows and with any number of threads, or the
statement fails with PIE-R3003 `decimal_overflow` (`phase` `query`). The `avg` of
a `Decimal` ([Arithmetic](#arithmetic)) takes the same values and divides the
same sum.

DuckDB adds in 128 bits, about `1.7e38` units of the last decimal place. The
statement uses DuckDB's own `sum` where no running total can pass that:

- where the largest value times the most rows fits. The rows are those of
  source tables of 16 GiB, the highest input limit, and of JOINs that a declared
  key keeps from repeating them. So a value of at most 19 digits always uses
  it, and one of at most 29 digits over one source;
- where every value has the same sign, as a running total then lies between 0
  and the sum. In a window that holds only for the frames of the next paragraph.

Any other sum adds the values above zero and those below zero apart and joins
the two totals:

```sql
(sum(CASE WHEN x < CAST(0 AS DECIMAL(38,2)) THEN CAST(0 AS DECIMAL(38,2)) ELSE x END)
 + sum(CASE WHEN x > CAST(0 AS DECIMAL(38,2)) THEN CAST(0 AS DECIMAL(38,2)) ELSE x END))
```

Neither total moves back towards zero, so the statement fails in every order of
the rows or in none. It fails where the values of one sign alone have a sum of
more than 38 digits, **although the total of both signs would have fewer**. A
window uses this form where it has no frame, and where its frame begins with
the partition and does not end before the current row, or ends with the
partition and does not begin after it, without an `exclude`.

DuckDB computes any other frame from totals of rows that the frame may not
contain, and such a total can pass 38 digits where no frame does. There the
statement adds the high and the low half of each value, and it fails only where
the total of a frame has more than 38 digits.

In measurements over 10 thousand to 60 million rows, the two totals by sign took
about 1.3 times as long as `sum` alone, at most 1.9 times, and the two halves in
a window 2.1 to 2.7 times. A pivot with a conditional sum for each column, as
`sum(revenue if y == 1997 else None)`, pays that for each: one of seven columns
took 1.5 seconds, and 0.9 with bounds. To keep the plain `sum` of a wide field, give its
`domain` in the contract the bounds that its values have, such as a price that
is never negative:

```json
{"kind": "decimal", "precision": 38, "scale": 2, "min": "0"}
```

`min` and `max` are decimal text with at most the field's decimal places, such as
`"0"`, `"-12.5"` or `"999.99"`. The capture checks each value against them and refuses
the input with PIE-R1002 `source_value_out_of_range`. They choose only the form
of the SQL, not a type, and the published contract does not carry them.

### Multiple stages

Window functions compute a value for each row. A later `qualify` removes
rows **after** the window has seen the entire partition. For example, given
unique order IDs, this query calculates the two-row sums before retaining
the three newest orders. The final order determines how to read the result.

```pietto
table recent:
    from orders
    select:
        id
        position = row_number() window(order by id desc)
        rolling = sum(amount) window(order by id rows between 1 preceding and current row)
    qualify:
        position <= 3
    order by id desc
```

A query that reads one source goes the same path wherever one stage cannot
write one of its clauses, so a condition that a query takes when another query
reads it is taken by the query alone:

```pietto
query even_years:
    from orders
    where year(placed) % 2 == 0 and lower(note) != "test"
    select:
        id
        placed
```

Use this path with Arrow or typed VALUES inputs, preserved literals, header
parameters and fields of the types above. Each stage reads
the columns of its own inputs by position. A stage that later stages read
two or more times is a shared computation, written `AS MATERIALIZED`. A
JOIN stage that reads such a stage is written `AS MATERIALIZED` too, so
that DuckDB keeps the written join order there. So is a stage that computes
`row_number()`, since DuckDB otherwise joins the rows that a later `where`
keeps to a second read of the table. And so is a stage that a `where` reads by a
value that would hold more than 100 columns: DuckDB writes a condition over the
stages below it with each value in full, so that ten queries that each read the value
of the one before three times, such as `0 if x < 0 else 9 if x > 9 else x`, would make
59,049 reads of it. That holds for a `where` or `having` on a group key too, which DuckDB
tests before it groups, and for a condition over a set operation, which it tests in each operand.
What a JOIN compares counts as part of a condition where the statement has a `where`, a
`having` or a `qualify`, or a JOIN that tests more than a field of the one side against one of
the other: from `items.id == t.v` and `items.id == 7` DuckDB makes a test of `t.v`. So does
what an `any(...)`, an `in` or the `where` of a [collected list](#collected-lists) compares
in `select`, as DuckDB joins that relation. So is a stage that an aggregate above a JOIN
reads by such values, with those that another JOIN on the way compares, since DuckDB computes
a part of the aggregate for the inputs of the JOIN: nine queries over 12 joined rows that
each read a value three times took 3 to 4 seconds inlined, 5 times as long as eight, and take
0.01 stored. What a collected list holds or is sorted by counts so too, above an `any(...)`.
The VALUES stages of a statement that reads no table are written `AS MATERIALIZED` too, where it has a
parameter and a window of `count`, `sum`, `avg`, `min` or `max` over whole partitions, as
`count() window(partition by k)`. DuckDB `2.0.1` joins the rows of such a window with their groups, and
in its copy of an inlined input the parameter has no value: rows would be missing or counted apart.
So is the stage with the edges of a [table walk](../language.md#recursive-relation-lets), since DuckDB
reads the edges again in each round, and a stage `"n<n>"`, which selects `*` from a JOIN stage and
tests its rows for `None` ([*Rows without a partner*](#sql)).
DuckDB inlines every other stage. The groups of several grouping sets stand in a stage of
their own, as DuckDB's clause: `GROUP BY ROLLUP ("c1", "c2")`, `CUBE (...)` or `GROUPING SETS (...)`,
with `GROUPING(...)` for the flags.
A `where` stands in the stage of the first `let` that can
fail and that it does not read: a guard with `error()`, `Int` arithmetic that can leave
the `BIGINT` range, or any `Decimal` quotient. As a stage after it, DuckDB would compute the
`let` first for every row where the condition calculates, such as `m + 1 < 50`. A `let` that is written later and that
the condition reads is computed before it, in a stage `"w<n>"` that selects `*` and its
value, which the stages up to its own carry on where a later one reads it. Before a `let` or a `select` with a
value that can fail, a stage `"h<n>"` selects `*` and tests the conditions of later stages that DuckDB would
test after the value, in its `where` or as a column `"held<n>"`
([which ones](../language.md#filtered-values-on-duckdb)); a relation that such a condition reads has its stages
before that. A `let` that is a [collected list](#collected-lists) keeps its place, and so does a
condition that reads a later one. Each other stage selects only the columns that a later
stage or its own `order by` reads, in their order, or one constant column, `TRUE AS "row"`,
when nothing reads one. The first step of a
[bounded table walk](../language.md#recursive-relation-lets) also selects
every component of its destination, even at limit zero, and the seeds of an
unbounded one have a `NULL` for each edge key.
A stage with `select distinct`, a set operation other than `union all` and
a VALUES source keep all their columns. An `order by` key that
names an output which its own `select` computes, such as `k = len(note)` or
`k = count() + 1`, is that column's position, and the stage keeps the column. A
repeated reference gets its own binding. The same
source, width, node and SQL size limits still apply. An expression in a stage nests at most 64
levels. Each further test of an `and` or an `or` is one more, so a `where` of 64 tests or more
can be refused with `PIE-B1003`. A backward asof JOIN
can join the rows of an earlier table or query, such as the first delivery
of each event (a `qualify` of `row_number`) to its exchange rate, in one
statement; over a relation `let NAME:` block it stays refused, as in every
project (PIE-S2336, [Backward asof JOIN](../language.md#backward-asof-join)).
Its JOIN stage reads its earlier input twice, so an earlier stage
that it joins is a shared computation, written `AS MATERIALIZED` with the
JOIN stage.

- Every block of a staged statement, a JOIN stage, a read of another query,
  a relation or scalar `let`, a window or a `qualify`, takes the expressions
  that one stage takes, nested: `in` and `not in` lists, inclusive chains,
  `like` and `not like`, `coalesce`, `nullif` and the other
  [scalar expressions](#scalar-expressions), casts of an `Int`, and a
  conditional with a `None` branch, which takes the other branch's type.
  `Float(x)` of a `Decimal` and `Decimal(x, p, s)` are casts of DuckDB's own,
  the second only where `p` is at most 38 and the scale of `x` at most `s`. So does
  a `where`, an `on`, a `having`, a `qualify`, the filter of an aggregate and
  the predicate of an `any(...)`. A
  `Text` literal beside a `Date` or `Timestamp` value and a number literal
  beside a `Decimal` value take that type as the [literals](#admission) row
  states.
  `Decimal` and `Float` `+`, `-` and `*`, and `Float` `/`, carry the checks of
  [Arithmetic](#arithmetic) from stage to stage, and a Decimal result has the
  type of [Decimal results](../language.md#decimal-results). A statement whose only extra block is a scalar
  `let`, or that holds a `Float` `/`, is built in stages too, and so is one
  whose `where` has a `matches` or a `like` with a field as its pattern after
  another test: one stage writes no [`CASE` around it](#sql). A JOIN with a test for `None`
  is built in stages where [*Rows without a partner*](#sql) says so. Stages that
  need one of these forms take a single query only when one stage refuses
  it, so a single query that one stage writes keeps its SQL, ordered by a
  selected name or with a nested projection as well.
- Integer, `Float` and `Decimal` expressions such as `amount + id` or
  `price * quantity` can feed `sum`, `avg`, `count`, `min` or `max`, and integer
  ones computed window keys. So can a `let` name or a column of an earlier block
  that holds one, over the rows of a JOIN too. Each `Int`
  operation must fit signed 64 bits. An overflowing input fails even when the
  final sum would fit. See [Arithmetic](#arithmetic) for the runtime checks.
- `sum`, `avg`, `count`, `count_distinct`, `min` and `max` also take a
  [conditional](../language.md#conditionals-inside-aggregates), such as
  `sum(amount if paid else 0)`, over the rows of a JOIN too.
- An output over groups computes over its keys and aggregates, as
  `sum(amount) / count()`, `count() > 1` and `sum(amount) if count() > 1 else None`
  do. A constant may stand beside them.
- `median(amount)` and `quantile(amount, q)` accept a direct `Int`, `Float` or
  `Decimal` field, or a `Float(...)`. Both skip NULLs, and are NULL with no
  other input. A median of an `Int` takes the two central values in ascending
  and descending order; with an odd count both are the middle value. That of a
  `Decimal` or a `Float` takes them with
  `quantile_disc(x, [0.5, 0.5000000000000000001])`: the second fraction gives the
  value after the first where the count is even. Another fraction finds one of
  its two values with `quantile_disc` and the other as the nearest value below
  or above that one, and all fractions of one field stand in one list, so DuckDB
  keeps its values once. Where the quantiles of one field read more than 4 fractions, of
  which a median reads two, they take both values from one sorted list,
  `list(x ORDER BY x ASC NULLS LAST)`. A `Decimal` stays exact: the
  position `q * (count(x) - 1)` and the interpolation are Decimals, `q` has at
  most 19 decimal places, and for a fraction other than 0.0 and 1.0 the digits of the
  field and the decimal places of `q` are together at most 37 (PIE-B1004
  `decimal_digits_limit_exceeded` at the fraction). An `Int` is
  converted to binary64 and interpolated as `lo + (hi - lo) * f`, a `Float` as
  `lo * (1 - f) + hi * f`, kept between the two.
- In a window query, order by an input field, a SELECT output, the selected
  window result included, or an expression over input fields.
- Ranking and navigation include `row_number`, `rank`, `dense_rank`,
  `percent_rank`, `cume_dist`, `ntile`, `lag`, `lead`, `first_value`,
  `last_value` and `nth_value`. For `count`, `sum`, `avg`, `min` and
  `max`, keep the input type and range requirements of each function.
  An integer sum must fit signed 64 bits. A Decimal sum follows
  [Decimal sums](#decimal-sums). An integer average converts inputs to DOUBLE.
  Floating sums and averages must be finite.
- Window order puts NULLs last in both directions, or first for a key with
  `nulls first`. A tie on the ordering keys leaves the order within that tie open.
  Use a unique tie breaker when the identity of a row matters. ROWS and
  GROUPS allow nonnegative literal distances. RANGE also accepts a literal
  distance on one `Int` key, which may be NULL, when the threshold fits signed 64 bits
  for its whole declared range. The direction determines whether PRECEDING
  subtracts or adds that distance. The supported frames preserve the resolved
  exclusion.
  `ignore nulls` and `from last` remain unavailable.
- A nonempty typed VALUES relation can supply the result directly, be
  grouped, feed a later block, or accompany a physical Arrow input. The admitted literal
  types are `Int`, `Bool`, `Float` and
  `Text`, including typed NULLs. With no physical source, pass `access=()`.
  Use literal preservation.
- Named tables, local relations and uncorrelated subqueries can feed later
  blocks. `exists` tests presence. Single-column membership keeps SQL's
  three-valued result, including UNKNOWN when there is no match but the
  subquery contains NULL. A scalar subquery returns NULL for no rows and
  fails for multiple rows. A matching `any` test retains an outer row once.
- [Measures of several relations](../language.md#measures-of-several-relations-in-one-query), as a total of orders
  beside a total of their lines, have stages of their own: each part gives one row for each group, and
  LEFT JOINs on the group keys put the parts together, by `IS NOT DISTINCT FROM` for a key that may be NULL.
  For [subtotals](../language.md#subtotals-and-totals) each part computes its own groups and the JOIN
  also matches the grouping set. Without GROUP BY each part has one row, and CROSS JOINs put them together. No repeated row changes a
  measure. Where only a `unique` key of its relation tells its rows apart, its part first groups by that key,
  which can be a `UUID` and no `Bytes`.
- UNION, INTERSECT and EXCEPT support ALL and DISTINCT. A column has
  [the type of a conditional over the operands](../language.md#types-of-set-columns);
  a Decimal or an Int of other places is cast, and a value that does not fit fails.
  A `UUID` column stands in each of them, and `Bytes` and `Json` in UNION ALL, which
  [compares no rows](../language.md#equal-rows-of-a-set).
  The SQL preserves the grouping of the set expressions.
- A count and a `sum` return zero over an empty selection.
  `any` and `all` over a group test whether each predicate is true.
  Over an empty group their results are false and true, respectively.
  Ordered `first` and `last` can select a NULL. Ordered `string_agg`
  skips NULL values. The route checks the [declared key](#declared-keys) that
  makes the order of `first` or `last` total before the statement.

### Scalar expressions

A result item may apply one operation to direct source fields, or to direct
group keys after grouping. A query parameter can also be selected directly,
as in `select echo = minimum`. A literal or parameter may appear alongside
a read when the language permits it. A parameter of optional type still
requires a binding and accepts `None`. An operation needs at least one read,
except for `now()`, for `Float` and `Text` of a number, such as `Float(n)` of a
`let n = 9`, and for `coalesce` and `nullif` of `Int` numbers. A call around an
aggregate takes [stages](#multiple-stages).
The one nested clock form is `date_of(now())`. A conditional,
`coalesce`, `nullif`, `max(a, b)` and `min(a, b)` may mix `Decimal` values of
any precision and scale and `Int` values. The SQL converts each value that has
another type to the [type of the result](../language.md#decimal-results),
because DuckDB's own common type loses decimal places past 38 digits. The second
value of a `nullif` is only compared: where it may have more digits than that
type, the SQL reads it by a `TRY_CAST`, and a wider value equals no first one.
Other mixed numeric operands are refused before DuckDB can choose a common type.

- The [calendar calls](#calendar-calls) read a `Date` or a `Timestamp`. They compose
  in stages, as in `year(day) * 100 + month(day)`,
  `date_of(date_trunc("month", stamp))` and `len(trim(note))`, and so do the
  calls below.
- `now()` returns a UTC timestamp in microseconds. The Arrow route issues
  one statement in its own transaction. All clock reads in that statement
  agree. `date_of(now())` takes the UTC date. A WHERE comparison may
  place either expression on either side of a field of its type, as in
  `day <= date_of(now()) and now() > at`.
- `like` and `not like` are case-sensitive. DuckDB receives `ESCAPE '!'`
  unless the pattern is a literal without `!`: then the clause changes no
  match, and without it DuckDB searches for a prefix, a suffix or a substring
  several times as fast. The pattern `"A!_%"` matches a capital A and a literal
  underscore followed by any suffix. A NULL input gives NULL.
- `round(x)` rounds halves away from zero on `Float` and `Decimal(p, s)`
  fields. A Decimal also accepts a static `digits` from −30 through 30.
  A Decimal result has the type of
  [Decimal results](../language.md#decimal-results), with zero digits by
  default, and more digits than the input's scale add zeros. Negative digits
  need a digit for the carry, so a `Decimal(38, 0)` input is refused there.
- `len` counts Unicode code points. `lower` and `upper` use the pinned
  engine's case mapping. `trim` strips ordinary spaces. `substr` takes a
  positive start and nonnegative count as signed 32-bit literals or `Int`
  parameters. `lpad` with a direct field, a signed 32-bit width and one fill
  character, each a literal or a parameter, never shortens the field. Each
  binding of such a parameter is checked. `replace` and `concat`
  propagate NULL, including a null argument between
  two strings. `contains`, `starts_with` and `ends_with` use literal text.
- `matches(text, pattern)` searches with DuckDB's `regexp_matches` in
  predicates and projections. Its RE2 syntax and character classes apply.
  For example, `\d` matches ASCII digits but misses an Arabic-Indic digit.
  An invalid pattern can fail execution. A NULL operand yields NULL.
- Same-type comparisons, `coalesce`, `nullif`, `same_value`, `is None`,
  `is not None` and a
  conditional with a direct Boolean test preserve the language's NULL
  rules. Only a true test takes the first branch. `same_value` takes the two
  values that `==` takes, [pairs](#comparison-pairs) of exact numbers included, and
  returns true for two NULLs and false for just one.
  A `Date` beside a `Timestamp`, in a comparison, a chain or `same_value`, counts
  as the first instant of its day: the SQL casts it to `TIMESTAMP`.
  A `Text` literal in an inclusive chain `lower <= value <= upper` of the two takes
  the type of the first of them, `value` before its bounds:
  `"2024-02-29" <= day <= at` is admitted. So is a literal there that spells a
  `Timestamp`, as in `"2024-02-29 12:00:00" <= day <= at`. Every other chain compares
  two values at a time, so `day < "2024-02-29" < at` is refused.
  DuckDB gives a `nullif` the type of its first value, so a `None` there is
  written `CAST(NULL AS BIGINT)`, with the type of the second.
- `Text` and `Float` convert an `Int`. `sign` reads an `Int` or Decimal.
  `abs` reads a `Float`, Decimal or `Int`. The absolute value of −2^63
  fails at execution. Two-argument numeric `min` and `max` use the resolved
  conditionals in stages. A NULL operand gives NULL, and
  equal values keep the first operand.
- A Boolean call with direct operands can also serve as a `where` test,
  including under `and`, `or` and `not`. For example,
  `where starts_with(note, "%")` matches a leading percent character.

### Collected lists

A [collected let](../language.md#nested-relations-collect-and-unnest) is one
column, a list of structs. This query gives each customer the open orders:

```pietto
query customers_with_orders:
    let open_orders:
        capture customers
        from orders
        where orders.customer_id == customers.id
        select id, amount
        order by id
    from customers
    select:
        name
        orders = collect open_orders
```

- The list is a correlated subquery of the SELECT, `(SELECT coalesce(list({'id':
  ..., 'amount': ...} ORDER BY ...), []) FROM (<the let's rows>) AS "x")`, and
  the let's own block stands inside it, with its `where`, `order by` and
  `limit`. A let without `capture` is a stage like any other relation.
- Compare a field of the let's rows with a captured field by `==` in the `where`,
  as above. DuckDB then turns the subquery into one hash join, whatever the number
  of parents. Where these are the rows of a query and not of a table, the SQL also tests
  that the captured field `IS NOT NULL`, as the equality implies: without the test DuckDB
  `2.0.1` builds the list of every group of the let's table, also for a few parents. With only `<` or `>` between the two it sorts both sides and visits
  each pair that it keeps, and with only an `or` it compares every row with every
  parent, so the time grows with their product.
- A captured let that shows a captured `Float`, or that has a `limit` and shows a
  `Float`, carries the sign of each zero in a column beside it
  ([the sign of a zero](#sql)).
- DuckDB copies the lists of up to 2,048 rows on each thread where it joins and
  returns them, and its `memory_limit` does not count these copies. So the route
  first adds up the bytes of the lists of each stage that collects or joins any
  (8 for an `Int`, 16 and its UTF-8 bytes for a `Text`), over the largest 2,048 rows
  for each thread, and starts no statement whose lists take more than a quarter of
  [`memory_bytes`](#resources): `PIE-R3003` `memory_limit_exceeded`. A stage's rows
  count before a later query filters them, and where a captured let has a `limit`,
  each row as if it had the longest `Text` that the let finds. Raise `memory_bytes`,
  collect fewer rows or fields, or read long lists flat.
- One row with its lists must fit in `batch_bytes`, which is at most 8 MiB. Where a
  batch of several rows is too large (`PIE-R3004` `batch_limit_exceeded`), lower
  `batch_rows` or raise `batch_bytes`; read a list that is longer flat, one row for
  each child.
- `len(c.xs)` is `len`, `sum(o.f for o in c.xs)` a `list_sum` whose conversion to
  `BIGINT` fails past signed 64 bits with `PIE-R3003`, and `any(...)` a
  `list_bool_or`. A missing list, after a LEFT JOIN, gives None.
- `unnest(c.xs)` is DuckDB's `unnest` in a SELECT list, below the JOIN's stage. A
  statement reads no `LATERAL`: DuckDB may join the rows of a lateral read back
  by the equality of the lists, and would then give one list's rows to an equal
  one, whose zeros can have other signs.
- The structs hold the fields that the statement reads, or the first one when it
  only counts the rows. A result or a key reads every field.
- The result column is `list<item: struct<...> not null>` with the types and the
  nullability of the let's fields, as on
  [`postgres_rows`](../execution.md#bounded-collect-and-unnest), and its
  `representation` in the document is `arrow_list_of_structs_v1`. Every value of
  a child is checked as a flat value of its type is. `max_rows` and `batch_rows`
  count top-level rows; `max_bytes` and `batch_bytes` count the child values and
  the offsets too.
- [`postgres_rows`](../execution.md#bounded-collect-and-unnest) bounds a list by the bytes
  that arrive and by a number of elements; here the bytes of the Arrow batch are the bound.

### Calendar calls

Every calendar call of the [language](../language.md#expressions) is admitted
where `year(day)` is, where `d` is a `Date`, `t` a `Timestamp` and `x` either.
A `where` (`where year(day) == 2024`) and an `on` take such a call too, in
[stages](#multiple-stages):

| Call | SQL |
| --- | --- |
| `year(x)`, `month(x)`, `day(x)`, `quarter(x)`, `hour(t)`, `minute(t)`, `second(t)` | the function of that name |
| `day_of_year(x)`, `iso_year(x)`, `iso_week(x)` | `dayofyear(x)`, `isoyear(x)`, `weekofyear(x)` |
| `weekday(x)` | `isodow(x) - 1` |
| `microsecond(t)` | `microsecond(t) % 1000000`, as DuckDB's own counts the seconds too |
| `date_trunc("quarter", t)` | `date_trunc('quarter', t)`, cast to `DATE` for a `Date`; a week behind a check |
| `add_months(t, n)` | `t + to_months(n)`, cast to `DATE` for a `Date`, behind a check |
| `months_between(a, b)` | `datediff('month', a, b)`, less one where `a` moved by it is after `b` |

`add_months(x, n)` moves the day to the end of a shorter month and keeps the
time of day. DuckDB's own dates go on past both ends of Pietto's, and `n` can
be more than the 32 bits of its month count, so the SQL tests the result first.
Outside 1000-01-01 to 9999-12-31, or for a `Timestamp` to 9999-12-31
23:59:59.499999, `error()` fails the statement:

```sql
t + to_months(CAST(CASE
    WHEN year(t) * 12 + month(t) + CAST(n AS HUGEINT) NOT BETWEEN 12001 AND 120000
        OR t + to_months(CAST(n % 108000 AS INTEGER)) > TIMESTAMP '9999-12-31 23:59:59.499999'
    THEN error('Pietto Timestamp out of range: the result is outside 1000-01-01 to 9999-12-31 23:59:59.499999; filter the rows first')
    ELSE n % 108000 END AS INTEGER))
```

on one line, with the detail `timestamp_out_of_range`. A `Date` fails with
`date_out_of_range`, and so does a `date_trunc` to a `week` that starts before
1000-01-01, the week of the first five days of that year. Where an operand holds a
test itself, the SQL reads it again without that test, and the outer test reads
`xor(.., 0)`, such as `xor(year(t) * 12 + month(t) + CAST(n AS HUGEINT), 0)`. That
changes no value: DuckDB takes a test away where its statistics of the value decide it,
as for `1 if hours(n) > hours(5) else 2`, with the test of `hours(n)` inside, and it has no
statistics of an `xor`. A comparison that both branches of a conditional answer alike is decided
so too: no `hours(n)` fails in `(1 if hours(n) > hours(5) else 2) < 5`. DuckDB computes a call for
every row that a query sorts, so also for [one beyond its `limit`](../language.md#dates-out-of-range).

DuckDB computes up to 2,048 rows at a time. Where all of them take the branch `None` of a
conditional, or a `nullif` or a header parameter is `None` for all, it does not run the operands
that the SQL writes after that one, nor their tests. So `(starts if paid else None) - add_months(ends, n)`
is `None` for an unpaid row whose `add_months` leaves the range, and fails as soon as one of
those rows is paid. The same holds for `Int` and other arithmetic, comparisons and calls such as `concat`.

### Durations

A [`Duration`](../language.md#durations-instants-and-time-zones) is a `BIGINT` of
microseconds in the SQL and Arrow `duration[us]` in the result. It stands in every
clause, in [stages](#multiple-stages): as a key of `group by`, `distinct`, `order by`,
`partition by`, a JOIN and a set form, in a comparison, a conditional, `in` and
`any(...)`, in `sum`, `avg`, `min`, `max`, `count` and `count_distinct`, and in the windows
`sum`, `avg`, `min`, `max`, `count`, `lag`, `lead`, `first_value`, `last_value` and `nth_value`.

| Expression | SQL |
| --- | --- |
| `b - a` of two `Timestamp` values, or of two `Date` values | `epoch_us(b) - epoch_us(a)`, or `(b - a) * 86400000000` |
| `minutes(n)` and the other units | `n * 60000000` |
| `c + d`, `c - d`, `-d`, `abs(d)`, `d * n` | the same on `BIGINT`; `d * n` with a test is a `HUGEINT` product, cast back |
| `ts + d`, `d + ts`, `ts - d` | `make_timestamp(epoch_us(ts) + d)` |
| `day + days(n)`, `day - weeks(n)` | `day + CAST(d // 86400000000 AS INTEGER)` |
| `date_bin(minutes(15), ts)` | `time_bucket(to_microseconds(900000000), ts, CAST('2000-01-03 00:00:00.000000' AS TIMESTAMP))` |
| `total_seconds(d)` | a `DECIMAL(18,6)`: `d` as a `DECIMAL(18,0)`, times `0.000001` |
| `sum(d)` | `CAST(sum(d) AS BIGINT)`, with 0 microseconds for an empty sum |
| `d / n` | `h // 2 + h % 2`, where `h`, the halves, is `(CAST(d AS BIGINT) * CAST(2 AS BIGINT)) // CAST(n AS BIGINT)` |
| `avg(d)` | the same of `sum(d)` over `count(d)` in `HUGEINT`, cast to a `BIGINT` |

Where the operands can take the result out of its range, a test stands before the
value, as in `hours(n)` of any `Int`:

```sql
CASE WHEN n NOT BETWEEN -277777777 AND 277777777
    THEN error('Pietto Duration overflow: the result is outside -999999999999.999999 to 999999999999.999999 seconds; filter the rows first')
    ELSE n % 277777778 * 3600000000 END
```

on one line, with the detail `duration_overflow`. The `%` changes no value there: it
keeps DuckDB from multiplying `3600000000` with another number of the query first, a
product that can overflow. A moved `Timestamp` and a bucket that starts before
1000-01-01 fail with `timestamp_out_of_range`, a moved `Date` with `date_out_of_range`;
a `where` keeps a row from the test [as before an
`add_months`](../language.md#dates-out-of-range). `b - a`, `hours(1)` and what else
cannot leave its range have no test. A test around another reads `xor(.., 0)`, as
[above](#calendar-calls). A field of a source cannot be a `Duration`: declare
an `Int` and read it as `microseconds(n)`.

`d / n` and `avg(d)` round [once](../language.md#duration-quotients), by the quotient that a
`Decimal` [division](#arithmetic) writes. Where the divisor is no literal other than 0 and no `nullif(n, 0)`,
the quotient reads it as `nullif(n, 0)`, and where that gives no value,
`CASE WHEN d IS NOT NULL AND n = 0 THEN error('Pietto Duration division by zero: ...') END`
fails the statement with `duration_division_by_zero`.

## Instants

An [`Instant`](../language.md#instant-sql) is a `TIMESTAMP WITH TIME ZONE` (`TIMESTAMPTZ`), from
an Arrow column of the type `timestamp[us, tz=UTC]`. The SQL counts in microseconds, so that
the time zone of the session has no part in it:

| Pietto | SQL |
| --- | --- |
| `j - i` | `(epoch_us(j) - epoch_us(i))` |
| `i + w`, `i - w`, `w + i` | `make_timestamptz(epoch_us(i) + w)`, behind a check that fails with `instant_out_of_range` |
| `local(i, "UTC")` | `make_timestamp(epoch_us(i))` |
| `instant(ts, "UTC")`, `instant("2024-01-31 00:00:00", "UTC")` | `make_timestamptz(epoch_us(ts))` |

An `Instant` stands where a `Timestamp` stands. A result has the type `timestamp[us, tz=UTC]`:
the route sets [`TimeZone`](#session-and-attempt) for its own session.

`local(i, "Europe/Paris")` is `timezone('Europe/Paris', i)`, behind a check that fails with
`timestamp_out_of_range`. `instant(ts, "Europe/Paris")` holds only such conversions: it takes the offsets
of one day before and one day after `ts` and picks the one at which the zone shows `ts`, by
[the policy](../language.md#time-zone-sql). It fails with `instant_out_of_range`, and with the policy
`"raise"` also with `local_time_missing` or `local_time_duplicate`. DuckDB computes a `ts` that reads no
column before the query runs, such as `until + days(1)` of a header parameter. It would then compare the
result alone and leave out the check of `ts`, so the SQL is `CASE WHEN ts IS NULL THEN NULL ELSE ... END`
where such a `ts` can fail. The rules of the zones are those of
the DuckDB in the wheel; its forms were compared with Python's `zoneinfo` for each change of offset
of the 598 names from 1800 to 2100.

## Arithmetic

Tier 2 opens `Int` and `Float` arithmetic in the final projection. It
gives the values of [Float values](../language.md#float-values) and of
`Int`'s exact arithmetic, or fails the statement; it never returns an
infinity, a wrapped integer or a zero where binary64 underflowed.

- For `Int` arithmetic, compilation tracks the result range. A field uses
  its `int_range`, checked on capture. A literal is its value and an `Int`
  parameter may hold any signed 64-bit value. Interval arithmetic can
  give a wider range than the set of actual results. For example, `id - id`
  over `[-5, 5]` has domain `[-10, 10]`. If the proof exceeds signed 64 bits,
  the domain is the full signed range and a result outside it fails with
  `PIE-R3003` in the query phase. Direct `BIGINT` operations check for
  overflow. In staged expressions each unproved addition, subtraction,
  multiplication, division, negation or absolute value widens to `HUGEINT` and
  converts back to `BIGINT` before the next step. This preserves the
  overflow check even if an aggregate could otherwise move a calculation
  outside its input.
- A `Float` `+`, `-` or `*` fails with `PIE-R3003` and the detail
  `float_overflow` where its result is outside binary64 (DuckDB
  `2.0.0` and `2.0.1` return an infinity, as observed), and a `*` fails with
  the detail `float_underflow` where two non-zero operands give 0, which
  DuckDB returns where PostgreSQL fails with SQLSTATE 22003. Either
  failure's text is that of any `PIE-R3003` with its detail. Its hint,
  which this page and the [diagnostics](diagnostics.md) page give and the
  text does not carry (D79.18), is the words of its check's `error()`
  message in the [SQL](#sql): `the result is outside binary64` for
  `float_overflow`, and `a product of two non-zero Float values
  rounded to 0; use Int or scale the values` for `float_underflow`.
  A zero operand, a NULL, and a subnormal product are not failures. Every raw cell of this check, run on
  `2.0.0` against the PostgreSQL law, matched it; had one differed, `*`
  would have stayed refused (D79.18).
- A `Float` `/`, which the statement's stages write,
  is the quotient PostgreSQL's float8 `/` gives, and fails where it fails:
  with the detail `float_division_by_zero` for a zero divisor, `-0.0`
  included, beside a non-NULL dividend (PostgreSQL's SQLSTATE 22012),
  `float_overflow` for a quotient outside binary64 and
  `float_underflow` for a non-zero dividend whose quotient rounds to 0
  (22003). DuckDB returns an infinity, NaN or 0 there. Their hints are the
  words of the checks' `error()` messages: `a divisor was 0; test it first, as
  in y / z if z != 0.0 else None` for the first and `a quotient of a non-zero
  Float value rounded to 0; use Int or scale the values` for the last. A NULL
  operand gives NULL.
- An `Int` operand beside a `Float` one, in `+`, `-`, `*` and `/`, is
  `CAST(x AS DOUBLE)`, [as `Float(x)` is](../language.md#int-beside-float).
- A `Float` sign keeps the sign of a zero: `-(0.0)` is `-0.0`. A result is
  NULL when an operand is. Whether a statement fails for a row that a
  `where` removes, or that lies beyond the `limit`, or for a value that no
  result row needs, such as one in a stage that the next stage only counts,
  depends on DuckDB's plan, as for `sum` (failing beyond a `limit` was
  observed).

For a Boolean result, `and` skips its right side when its left side is False, and
`or` skips it when its left side is True. A None on the left still needs the right
side, but for the tests of a [condition](#sql), where it leaves the row out. A chain
skips its upper bound when the lower test is False. The SQL uses
`CASE` where evaluating both sides could fail, as in `n != 0 and 100 / n > 5`.
The options of an `in` have no such order. DuckDB can compute the quotient of
`id in (1, 100 / n)` for an `id` of 1 too, but where the `in` is alone in a `where` or
the SQL tests the options before it first. It does so for an `in` or a `not in` behind an `and` or an
`or`, as in `CASE WHEN (id IN (1)) THEN TRUE ELSE (id IN (1, 100 // n)) END`, unless the statement
would pass a limit by it. Elsewhere write `id == 1 or id == 100 / n` if the quotient can fail.
Converting an `Int` or `Decimal` to `Float` needs no guard of its own.
For example, `lo <= f <= Float(n)` uses the same `BETWEEN` as `lo <= f <= n`
for a `Float` field `f` and `Int` fields `lo` and `n`. An upper bound of
`Float(100 / n)` still needs a guard for the division.

Integer division uses `//` and truncates toward zero. DuckDB's own `//` and
`%` fail a zero divisor, unless the dividend is NULL, which gives NULL; the
route gives that failure the detail `int_division_by_zero`. In a session of your
own, DuckDB `2.0.1` still accepts `SET error_on_division_by_zero = false`, which
`duckdb_settings()` does not list; both operators then give NULL for a zero
divisor. The route opens a connection of its own, leaves the default, `true`, and
locks the configuration. The quotient's
range comes from the dividend's ends over each divisor's end and over −1 and 1
where the divisor may be them, in wider arithmetic. Negating −2^63 or
dividing it by −1 fails at execution. The remainder takes the dividend's
sign and its absolute value is less than the divisor's.

Decimal signs, `+`, `-` and `*` have the types of
[Decimal results](../language.md#decimal-results), of at most 38 digits.
DuckDB gives such an operation the same type, so the statement writes it as it
is, as in `(price - discount)`. An `Int` literal is first cast to its digits. A
product is different where each value has at most 18 digits and their product may
have more, as with two values of `Decimal(12, 2)`: DuckDB computes it in 64
bits, which stop at 18 digits. The statement casts the first value to 19 digits,
as in `CAST(price AS DECIMAL(19,2)) * discount`, and the product to its type,
but not in the argument of a `sum` or an `avg` or in an operation of 38 digits,
which take any type.
In stages each operation's type is the next one's operand: with
`Decimal(15, 2)` fields, `1 - discount` is `Decimal(16, 2)`,
`price * (1 - discount)` `Decimal(31, 4)` and
`price * (1 - discount) * (1 + tax)` `Decimal(38, 6)`. The last could need 47
digits, so it is checked: DuckDB fails for a value of more than
38, with `PIE-R3003` and the detail `decimal_overflow`, and never rounds or
wraps one. A checked `+` or `-` and a `%` also fail where one operand alone has
more than 38 digits at the scale of the result, although the result would have
fewer. The first value of a `nullif` that does not fit the type of the result can
fail the statement even in a row where an enclosing `coalesce` takes an earlier
value, because DuckDB may compute it for every row; a conditional, as in
`fee if fee is not None else nullif(cost, rate)`, does not. An operation with more
than 38 decimal places is refused at compile time (PIE-B1002
`decimal_scale_limit_exceeded`).

DuckDB's own `/`, `%` and `avg` of a `Decimal` compute in `DOUBLE` or give NULL
for a zero divisor, so the SQL computes `/`, `avg` and a `round` with a
[mode](../language.md#rounding-modes) in whole numbers of the last decimal
place. It takes the operands as `HUGEINT`, divides with `//`, rounds once by the
rest and converts the result to its
[type](../language.md#decimal-division). An `avg` reads `sum(x)` and `count(x)`
of the same rows. A product past the 128 bits of a `HUGEINT` on the way fails the
statement with `PIE-R3003` `decimal_overflow`. Where a power of ten that the SQL
multiplies by is past them by itself, so that hardly a row
passes but one with a dividend of 0, the operation is refused at compile time with PIE-B1004
`decimal_digits_limit_exceeded`: `a / b` with `a: Decimal(12, 2)` and
`b: Decimal(38, 20)` is, and `a / round(b, 4)` and `round(a / b, 6)` are not. A
zero divisor calls `error(...)`
and fails it with `decimal_division_by_zero`; a NULL dividend over a zero
divisor stays NULL. A divisor `nullif(b, 0)` is written as `b` after a test of its own,
`CASE WHEN b <> 0 THEN ... ELSE NULL END`, since DuckDB reads `b` twice in that call.

### Floating aggregates

`avg` of an `Int` first converts each input to `DOUBLE`. Averaging the two
signed 64-bit endpoints therefore yields 0.0. `sum` and `avg` of a `Float`
use native binary64 accumulation. `variance` and `stddev` use the sample
forms `var_samp` and `stddev_samp`. `pvariance` and `pstdev` use `var_pop`
and `stddev_pop`. These four take only `Float` fields. Converting integers
first can lose the difference between `2^53` and `2^53 + 1`.

All these calls ignore NULLs. Over no values `sum` returns 0.0 and the
others return NULL. With one value, the sample forms return NULL and
the population forms 0.0. The
last bits of the result depend on the order in which the rows are added, so
a statement that computes an `avg` of an `Int` or a `Float`, or a `Float` `sum`,
variance or standard deviation, runs on [one thread](#resources) unless the caller
asks for more.
Each occurrence,
including a restatement in `HAVING` or `ORDER BY`, uses
`CASE WHEN NOT isfinite(a) THEN error(...) ELSE a END` over the aggregate
`a`. DuckDB can return either infinity or NaN for finite inputs. Both
fail with PIE-R3003 and detail `float_overflow`. A NULL result
passes through the guard.

Not in B1: single-file mode (`pietto check FILE` and `pietto emit-sql FILE
--dialect duckdb` keep today's output byte for byte); nested
fields, and `Decimal` fields beyond the columns row; `--literal-policy bind-safe`;
arbitrary SQL, file, database or connection URIs, caller settings, catalog
access, extension loading, SQL functions and UDFs; saved
results, relay, jobs and R2; installation automation; sqlglot; and any change
to PostgreSQL or MySQL SQL bytes, contracts or diagnostics. No claim of parity
across databases is made.

## Source connector

`duckdb.arrow("key")` is a built-in source connector of explicit-module
projects only. It reads no catalog, file or environment, and `pietto fmt`
keeps its spelling byte for byte.

```pietto PIE-S2306
shape Order:
    id: Int
    amount: Int
    note: Text | None

source orders: Order = duckdb.arrow("orders")
```

The fence names `PIE-S2306` because the block is a project-only form: checked
as a single file, it reports `Unknown source connector: duckdb.arrow`.

- A `duckdb.arrow` call without exactly one argument, with a non-`Text`
  argument such as `1`, or with a `Text` argument that is not a non-empty
  string literal, such as `""` or `concat("a", "b")`, is `PIE-S2306`
  `Invalid source connector arguments for duckdb.arrow`, on the call, by the
  rule `mysql.table` follows today. As for `mysql.table`, an argument whose
  type is unknown reports only its own diagnostic: `PIE-S2102` for an unknown
  name, and none in a project for `None` or an unquoted dotted name such as
  `a.b`. Such a source is not a static source, so no emission admits it.
- In a single file and in a legacy-flat (`schema_version = 1`) project,
  `duckdb.arrow` stays unknown: `PIE-S2306` `Unknown source connector:
  duckdb.arrow`, unchanged.
- The key, the contract's `relation.name` and `DuckDBArrowInput.name` are one
  identity (D79.03, D76.06): compilation requires the first two to be equal
  and execution requires the third to equal them, by exact string equality.

## Emission contract values

A DuckDB contract is a `pietto.emission-contract.v1` document with these
values. Everything else keeps the rules of
[project emission](../project-package.md#emission-contract-values).

| Member | DuckDB value |
| --- | --- |
| `target` | `{"family": "duckdb", "release": "2.0.1"}` (D79.05, D79.32). The family must equal `--dialect`, or the command fails with `emission_contract_schema`; another release, `2.0.0` included, is BLOCKED with `PIE-B1003` `target_release_mismatch`. |
| `sources[].relation` | *Derived:* `{"namespace": "arrow", "name": KEY}`. Another namespace is BLOCKED with `PIE-B1001` `source_identifier_unrepresentable`; a name other than the connector's key with `PIE-B1001` `contract_relation_mismatch`. |
| `sources[].scan` | `"arrow_registration"` (D79.05). It is the only DuckDB value, and it is refused on the other families: either mismatch fails with `emission_contract_schema` at `sources/N/scan`. |
| `sources[].fields[].column` | The name of the field of the caller's Arrow table that the source field reads, matched exactly at execution. Every shape field is described once, in shape order, as on the other targets (`contract_fields_mismatch`). |
| `MAX_PARAMETERS` | *Derived:* 65,535, the D70.07 placeholder ceiling, in place of the DuckDB-specific value that D79.05 expected. DuckDB `2.0.0` and `2.0.1` showed no ceiling of their own at or below 262,144: each prepared and bound 262,144 positional parameters in one statement. |

Each source field's `representation` (*derived*):

| Logical type | `storage` | `domain` |
| --- | --- | --- |
| `Int` | `arrow_int64` | `int_range`, with string `min` and `max` inside signed 64 bits |
| `Bool` | `arrow_bool` | `bool01` |
| `Bytes` | `arrow_binary` | `bytes` |
| `UUID` | `arrow_uuid_fixed_size_binary_16` | `uuid` with `encoding` equal to `standard_bytes` |
| `Json` | `arrow_json_utf8` | `json` |
| `Text` | `arrow_string` | `text`, with `max_characters`, `encoding` `UTF8`, `collation` `C` and `padding` `NO PAD` |
| `Float` | `arrow_float64` | `finite_float`, with `format` `binary64` |
| `Date` | `arrow_date32` | `date` |
| `Timestamp` | `arrow_timestamp_us` | `timestamp` |
| `Instant` | `arrow_timestamp_us_utc` | `instant` |
| `Decimal(p, s)`, `p` at most 38 | `arrow_decimal128`, with `precision` `p` and `scale` `s` | `decimal`, with `precision` `p` and `scale` `s`, and `min`, `max` or both where the values have [bounds](#decimal-sums) |

A computed `Duration` column of the result has the storage `arrow_int64` and the
`domain` `duration` with `unit` `microsecond`; no source field can.

`nullable` is `false` for a non-null field and `true` for an optional one. A
`nullable` that does not fit the field is BLOCKED with `PIE-B1002`
`contract_nullability_mismatch`, and a storage or domain that does not fit its logical
type with `PIE-B1002` `contract_storage_mismatch`, the details the
other targets use. A `Text` group or order key is compared by its bytes,
which is what `C` names: DuckDB `2.0.1` uses byte order by default
(`'B' < 'a'`, `'é' > 'z'`) and also accepts it as `COLLATE c`.

Premises (*derived*):

| Key | Scope | DuckDB value | Needed |
| --- | --- | --- | --- |
| `row_domain_matches` | source | `true` | always, but for a [data rule](../language.md#data-rules-of-a-project) that tests it; otherwise `PIE-B1001`. Execution checks the declared domains of the columns that the query reads (see [capture](#capture)). |
| `read_only_object` | source | `true` | always; otherwise `PIE-B1001`. The capture is Pietto's own copy. |
| `client_encoding` | statement | `"UTF8"` | always |
| `operator_environment` | statement | `"builtin_only"` | when the statement has a `where`, a `having` or a computation in its final projection |
| `parameter_protocol` | statement | `"duckdb_prepared"` | when the statement reads a parameter |
| `resource_limits` | statement | as today | optional |

A needed premise that is missing is BLOCKED with `PIE-B1004`, and one with
another value with `PIE-B1005`, as today. The field premises (`value_domain`,
`encoding`, `collation`, `padding`, `comparison_prefix_bytes`) stay optional
and must agree with the field's domain. `identifier_case`, `row_security`,
`session_sql_mode` and `session_time_zone` are BLOCKED on a DuckDB contract
with `PIE-B1003` `premise_not_admitted`, once, at the first such
declaration (see [compile refusals](#compile-refusals)): B1 SQL names only
Pietto-owned identifiers and reads no session mode or time zone, and DuckDB has no row
security.

The DuckDB limits are Pietto's. `sql_bytes` 8 MiB, `artifact_bytes` 16 MiB,
`nodes` 32,768 and `parameters` 65,535 are as on the other targets; `columns`
is 4,096 (*derived*), the MySQL value, which D79.05 does not give: a
4,096-column projection ran on the pin (see [pin facts](#pin-facts)).
`resource_limits` may only lower them.

## SQL

S03 owns the exact bytes and their goldens; any form it writes satisfies
these rules (AD78.03: the adapter has its own SQL AST, renderer and artifact
verifier, and consumes `ProjectSQLPlan`).

- One `SELECT` or `SELECT DISTINCT` statement with optional `INNER`,
  `LEFT`, `RIGHT`, `FULL` and `CROSS` JOINs, `WHERE`, `GROUP BY`, `HAVING`,
  `ORDER BY` and `LIMIT`. The renderer uses a fixed set of builtins and
  SQL operators. A backward asof JOIN uses DuckDB's `ASOF` JOIN and two
  subqueries, as the JOINs item below states.
  [Multiple stages](#multiple-stages) can introduce subqueries and
  CTEs, including a typed VALUES source; a shared one is written
  `AS MATERIALIZED`.
- A physical input reads only `temp.main."pietto_arrow_<i>"`, the name under which the
  route registers a capture. Two rules give the number `<i>`, from 0:
  - A statement that writes its JOINs in one stage, so in one `SELECT` without a `WITH`,
    counts its source reads in FROM and JOIN order. Two reads of one source are two
    registered names.
  - Any other statement, such as one in [multiple stages](#multiple-stages), counts each
    source that it reads once, so a self-join reads one name twice. Sources come in the
    order of their declarations in a module. A module comes after those from which it
    imports a source, table, query, model, shape, type or enum. An import of only
    constants, `def`s or relationships does not count. Of the modules that can come next,
    the first by path does.

  Two names over one input, as of two sources with one key, share its columns, which are
  copied once. If you register the inputs yourself, use these numbers: another order can
  give wrong rows without an error. DuckDB resolves names case-insensitively and lets a
  registered name shadow a system view such as `pg_tables` (observed on
  `2.0.0` and `2.0.1`), so the SQL never contains the caller's key or column
  names.
- Source fields are numbered from 0 across the registered names, in the order
  of these and in shape order within each, and field `k` is the capture
  column `"c<k>"` of its registered name, so no two of these share a
  column name. DuckDB renames Arrow columns that differ only in case (`A`
  becomes `A_1`) and `"A"` then reads `a`, so the capture renames every
  selected column. A field that the statement does not read keeps its number
  and has no column in the capture.
- **JOINs.** After `FROM temp.main."pietto_arrow_0"`, each JOIN is
  ` INNER JOIN temp.main."pietto_arrow_<i>" ON <a> = <b>` or the same with
  `LEFT JOIN`, `RIGHT JOIN` or `FULL JOIN`; `same_value` writes
  ` IS NOT DISTINCT FROM ` instead of ` = `. Each side keeps its written
  position. ` AND ` joins the equalities. `CROSS JOIN` omits `ON`.
  A backward asof JOIN is ` ASOF INNER JOIN (...) AS "m" ON ...` or
  ` ASOF LEFT JOIN`, then ` INNER JOIN` or ` LEFT JOIN` of the same
  capture again. `"m"` holds the distinct keys and time of the joined rows
  that some earlier row can choose: a row whose time is at most `"lb"."hi"`,
  the latest time of the earlier rows with its keys. `"lb"` reads the
  earlier rows again, the `FROM` relation and the JOINs before this one
  written once more, and skips those with a NULL key or time and those that a
  test of the `where` over these rows alone removes. The ASOF `ON`
  compares each earlier field with its column of `"m"` and the times with
  `>=` or `<=`, and the JOIN back compares each joined field with its column
  of `"m"` with `=`, each test in written order, each side in its written
  position. DuckDB's ASOF picks one row of `"m"`, which stands for every
  joined row of those keys and time, so all tied rows stay on input that
  nothing checked ([the attempt](#declared-keys) refuses such input), and a NULL key or time matches nothing, as `"m"` holds none. A
  following `where` applies only to those latest rows and any outer NULLs.
  A JOIN stage writes the same form over its inputs `"l"` and `"r"`, which
  `"lb"` and `"m"` read again as `"e"` and `"x"`. Where the earlier rows are not those of a
  source itself, and tests of this query or a later one read only them, and one of these is an `==` or an
  `in` ([Backward asof JOIN](../language.md#backward-asof-join)), a stage `"b<n>"` before
  it holds the rows that pass them, and `"l"` and `"e"` read that. A test with an `any(...)` is not
  among them: the tests stand after the JOIN as well, and DuckDB looked for the rows of the `any`
  twice, for 160 ms in place of 50. Where a window
  stands below the earlier rows, it reads `(SELECT * FROM <relation> OFFSET 0) AS "r"`:
  DuckDB finds the first rows of each key by an aggregate, but computes the whole
  window where it takes another test down beside the one of the row number. The `on` of
  another JOIN stage has the tests that every branch of an `or` in
  it holds word for word before it too: DuckDB finds rows by these in a `where`, but not in an `on`.
  A statement that holds [a test that can fail](../language.md#a-test-that-can-fail) has neither,
  and nor has one whose document would pass a limit with them.
- **Conditions.** A test that can fail and that follows another one in an `on`, a `where`, a
  `having`, a `qualify`, an `any(...)`, an `all(...)` or the `if` of a `sum(...)` stands in a `CASE`,
  so that it runs for no row that the earlier tests leave out. DuckDB finds no row by a test inside a
  `CASE`: with an equality there it compares every pair of rows. So each test that cannot fail and
  reads no other relation stands before the `CASE` too. `customers.id == orders.amount and
  customers.id * 2 > 5` is `("r"."c5" = "l"."c1") AND CASE WHEN ("r"."c5" = "l"."c1") THEN
  (<customers.id * 2> > CAST(5 AS BIGINT)) END`, one hash join. Where no test can fail, as with
  `substr(customers.name, 1, 1) == "a"` in place of the product, there is no `CASE`. A statement
  that would pass a limit with these tests twice has each of them once, in the `CASE`.

  Over the rows of one table DuckDB has none to find. A `where` that has no JOIN, group or window below
  it and reads no other relation holds its tests in the `CASE` alone. There a call that cannot fail,
  such as `month` or `matches`, stands in it too after another test, so that DuckDB runs it only for the
  rows that the tests before it keep. The same holds for the tests of a list or a group. In a query with
  a JOIN such a call comes first and runs for each row. Write a costly one in a query that the JOIN reads:
  `where quantity * 2 > 17 and matches(note, "...")` over 3,000,000 rows took 0.4 seconds there and 1.7
  beside the JOIN.

  An equality that can fail itself, such as `customers.id + 1 == orders.amount`, stands before the
  `CASE` too where it is the first test of an `on`, an `any(...)` or the `where` of a `let` with
  `capture`, since no test keeps a row from it. After another test, or in a `where` after a
  `cross join`, DuckDB finds no row by it and compares every pair, unless there is a further equality.
  Write it first, in the `on`.

  A later test that reads a relation itself, such as `10 / n in ids`, has no such guard: DuckDB
  computes the quotient before it would ask a `CASE`, and can do so for a row that an earlier test
  leaves out. Write `(10 / n if n != 0 else None) in ids` there.

  Two tests that each look up a relation, as in `id in a and id in b`, can stand in a `CASE` although
  neither can fail. A third test that only reads fields of the row takes it away.
- Each result field is written `"c<k>" AS "<label>"`, or its aggregate or
  computation followed by `AS "<label>"`, the label quoted, in result order.
- Scalar SQL uses `length` for `len`, `trim(x, ' ')` for `trim`,
  `||` for `concat`, `IS NOT DISTINCT FROM` for `same_value` and `CASE WHEN`
  for the conditional. Casts preserve `BIGINT` for `sign`, `DATE` for
  `date_of` and date truncation of dates, and the requested `DOUBLE` or
  `VARCHAR` for integer conversions. `lpad` uses the greater of the
  original length and requested width, cast to `INTEGER`.
- **Arithmetic.** A direct binary `Int` operation is `<a> <op> <b>` over
  `BIGINT` inputs. A staged calculation that needs a runtime check uses
  `CAST(CAST(<a> AS HUGEINT) <op> <b> AS BIGINT)`. A `Float` `-a` is
  `-<a>` and `+a` is `<a>`. A `Float` `+` or `-` is `CASE WHEN isinf(<a> <op>
  <b>) THEN error('<overflow>') ELSE (<a> <op> <b>) END`, and a `*` is `CASE
  WHEN isinf(<a> * <b>) THEN error('<overflow>') WHEN (<a> * <b>) = 0 AND <a>
  <> 0 AND <b> <> 0 THEN error('<underflow>') ELSE (<a> * <b>) END`, where
  `<overflow>` is `Pietto Float overflow: the result is outside binary64` and
  `<underflow>` is `Pietto Float underflow: a product of two non-zero Float
  values rounded to 0; use Int or scale the values`, so a caller who runs
  the SQL directly reads them too. A staged `Float` operation writes `(<a>
  <op> <b>)` where these forms write `<a> <op> <b>`, and a `/` is `CASE WHEN
  <b> = 0 AND <a> IS NOT NULL THEN error('Pietto Float division by zero: a
  divisor was 0; test it first, as in y / z if z != 0.0 else None')
  WHEN isinf((<a> / <b>)) THEN error('<overflow>') WHEN (<a> / <b>) = 0 AND
  <a> <> 0 THEN error('Pietto Float underflow: a quotient of a non-zero Float
  value rounded to 0; use Int or scale the values') ELSE (<a> / <b>) END`. By
  `nullif(b, 0)` its first test is `WHEN <b> = 0 THEN NULL`, over `b` itself. A
  staged `Decimal` sign is `-(<a>)`, and a staged `Float` or `Decimal`
  `abs` is `abs(<a>)`. Each operand is written again where the
  check repeats it, a parameter's placeholder included, and each such
  placeholder is one entry of `parameter_uses`. The route reads DuckDB's
  `InvalidInputException` whose only argument is `Invalid Input
  Error: ` followed by exactly one of these texts as its detail word, and
  never shows the message.
- **One zero.** `-0.0` and `0.0` are equal, and which of the equal rows
  DuckDB shows changes with its threads. So a `Float` that stands for equal
  rows is written `<value> + 0e0`, which gives `0.0` for either zero and every
  other value unchanged: a group key and a distinct value in the select list,
  the `min` and `max` aggregates and windows, and each operand of a set
  operation other than `UNION ALL`. A calculation on a group key reads
  `("c<k>" + 0e0)`, so `-price` is `-0.0` for a zero key. `GROUP BY`, `HAVING`
  and `ORDER BY` name the value without it, since they cannot tell the zeros
  apart. A value that is one row's own keeps that row's bits: a plain
  projection, `UNION ALL`, the rows that a `LIMIT` keeps, and the `lag`,
  `lead`, `first_value`, `last_value`, `nth_value`, `first` and `last` of a
  field. `first_value(price)` over `order by price` can therefore show either
  zero where both tie, as any [tie](#resources) can.
- **The sign of a zero.** DuckDB `2.0.1` loses it in two plans. A filter that keeps
  the first rows by a `row_number()`, and the `limit` of a captured let, can become
  an `arg_min` over structs, which returns `0.0` for a `-0.0`; and the rows of a
  captured let are joined back by the captured values, of which `0.0` and `-0.0` are
  one. There a column beside the `Float` says where it is `-0.0`, `"c5" = 0 AND
  signbit("c5") AS "z5"`, and the value is read as `CASE WHEN "z5" THEN -0e0 ELSE
  "c5" END`. A third loss stays. Where one SELECT adds both zeros to the same value,
  DuckDB takes `-0.0` and `0.0` for one constant and computes the first sum alone. So
  `c = x + -0.0, d = x + 0.0` gives `d` the `-0.0` of `c` for an `x` of `-0.0`. And a
  distinct `x`, to which the SQL adds `0e0`, can show `-0.0` beside an `x + p` with a
  `p` of `-0.0`.
- In a single-stage query the select list and `WHERE` write a source field as
  `"c<k>"`. `GROUP BY`, `HAVING` and `ORDER BY` qualify it with the read's
  registered name, `"pietto_arrow_<i>"."c<k>"`. They never name a select
  label or an unqualified column. `HAVING` restates the expression of each
  selected output it reads, and so does an `ORDER BY` key that reads a selected
  field or aggregate. A key that reads any other output is the output's
  one-based position.
  On `2.0.1` a bare name in `HAVING` or `ORDER BY` finds a select label
  before a column, and quoted names compare without case, so a label such as
  `c0` or `C0` could shadow a capture column. A qualified name always
  finds the column. The language refuses a repeated output name
  (PIE-S2305). Labels that differ only in case stay distinct Arrow fields.
  In [multiple stages](#multiple-stages), a final `ORDER BY` names
  a selected result by its one-based position, or writes the key's
  expression with each input qualified by the stage's relation alias. A
  direct VALUES result reads each temporary field by its ordinal name and
  applies the authored labels in the outer select list.
- `count_distinct(f)` is `count(DISTINCT f)`. For two or more fields
  use `count(DISTINCT row(a, b)) FILTER (WHERE a IS NOT NULL AND b IS NOT NULL)`,
  extending the guard to every argument, in one stage and in several. Each field keeps its origin in the
  projection. `HAVING` and `ORDER BY` restate the qualified calculation.
- `count()` is `count(*)`. `count(f)` is `count("c<k>")`. A [Decimal sum](#decimal-sums)
  uses `sum("c<k>")` where its running total fits, including when restated
  with a qualified field in `ORDER BY`. An `Int` sum uses `CAST(sum("c<k>") AS BIGINT)`.
  Where the sum can have no value to add, `coalesce` supplies a zero of
  the result type, including the precision and scale of a Decimal.
  `min(f)` and `max(f)` are `min("c<k>")` and
  `max("c<k>")`, and of a `Float` `min("c<k>") + 0e0`. DuckDB sums a `BIGINT` exactly as a `HUGEINT`, and the cast
  fails the statement when the sum leaves signed 64 bits, so no `HUGEINT`
  reaches a result. This checked cast is the target evidence of the `Int` sum.
- **Window frames.** Each window is written inline. A function that takes a
  frame is given the whole frame, `<unit> BETWEEN <start> AND <end>`, and
  its exclusion unless that is `EXCLUDE NO OTHERS`. One frame takes another
  form. `2.0.1` computes the end of a RANGE frame from `UNBOUNDED
  PRECEDING` to `<n> PRECEDING` from memory that it never wrote, so such a
  frame could miss rows, depending on the memory allocator. The SQL orders
  this window the opposite way with the frame `RANGE BETWEEN <n> FOLLOWING
  AND UNBOUNDED FOLLOWING`, which holds the same rows, and writes
  `last_value` for `first_value` and `first_value` for `last_value`.
  `nth_value` counts from the first row, so it keeps the order and starts at
  `18446744073709551615 PRECEDING`: no two signed 64-bit keys are farther
  apart. DuckDB searches for that start again at each row, so `nth_value`
  takes longer over a large partition.
- **Text order.** No `COLLATE` clause is written. `Text` compares, groups
  and orders by its UTF-8 bytes, which is code point order, under `2.0.1`'s
  default collation, the empty string, which the lock keeps and the session
  reads back ([session](#session-and-attempt)). This is the
  contract's collation `C` (*derived*).
- **Literals** (*derived*). A signed literal ([admission](#admission)) is
  written as one literal with its sign, never as an operator. An `Int`
  literal is `CAST(<n> AS BIGINT)`, `<n>` its decimal digits with any minus
  sign inside the cast, so `CAST(-9223372036854775808 AS BIGINT)` holds the
  least value; `::` is never written. A literal that stands for a `Float` is
  `CAST('<r>' AS DOUBLE)`, `<r>` the shortest decimal that reads back as the
  same finite binary64 value, with its sign, so `-0.0` stays a negative zero
  (DuckDB types a bare `1.5` or `-0.0` as `DECIMAL(2,1)`, which loses the
  sign of zero). A `Text` literal is `'...'` with each `'` doubled; a
  backslash is an ordinary character there, and the execution cells compare
  quotes, a backslash, multibyte text and both `Int` extremes written as
  literals with their oracle. A `Bool` literal is `TRUE` or `FALSE`. A
  `Date` or `Timestamp` literal is `CAST('<v>' AS DATE)` or
  `CAST('<v>' AS TIMESTAMP)`, `<v>` its value's civil text, a `Timestamp`
  with six fractional digits (`'2024-01-01 10:00:00.500000'`). A `Decimal`
  literal, and any number literal beside a `Decimal`, is
  `CAST('<d>' AS DECIMAL(q,t))`, `<d>` its exact
  decimal value in plain digits with its sign, without `_` and without a
  leading zero other than the `0` of a value below 1, every fractional digit
  as written, and `q` and `t` their own precision and scale, so `0.120` is
  `DECIMAL(3,3)` and `007` is `CAST('7' AS DECIMAL(1,0))`. DuckDB compares two
  `DECIMAL`s in `DECIMAL(max(p − s, q − t) + max(s, t), max(s, t))`, which
  one stage keeps within 38 digits; beyond them a cast of a
  stored value can fail (see [tier 2 pin facts](#tier-2-pin-facts-u00)).
  <a id="comparison-pairs"></a>Two values, or the values of a list or a chain,
  that need more digits together, as a `sum` in `DECIMAL(31,2)` and an `avg` in
  `DECIMAL(38,12)` do, are each written as `CASE WHEN (x) IS NOT NULL THEN
  row(CAST(trunc(x) AS DECIMAL(38,0)), CAST((x) - trunc(x) AS DECIMAL(38,s))) END`,
  with `s` the most decimal places. DuckDB compares such pairs by their first
  part and then by their second, which is the exact order of the values, so no
  value fails the statement; a JOIN key is compared so too.
- **Predicates.** A comparison keeps its sides where the source writes
  them, with `=`, `<>`, `<`, `<=`, `>` or `>=`. `x is None` is `IS NULL`
  (*Rows without a partner* below names an exception),
  `x is not None` `IS NOT NULL`, and `and`, `or` and `not` are `AND`, `OR`
  and `NOT`, with parentheses around every operand that is not a single
  comparison or test. Inclusive ranges use `BETWEEN`, but for a
  chain that [compares each pair by itself](../language.md#chains-with-a-float),
  which is a test for each bound. Lists use `IN`
  or `NOT IN`, preserving SQL three-valued logic. Empty lists render
  `FALSE` and `TRUE` respectively, even when the field is NULL. An `==` of a column with a
  conditional value that reads the column again, as in `qty == min(max(qty, 1), 9)`, is
  `coalesce((<column> = <value>), NULL)`, which has the same value. Where another condition
  has a constant for the column, DuckDB `2.0.1` writes the two sides of the plain form into
  each other, and can then plan the statement
  [without end](../execution.md#when-a-deadline-or-a-cancel-ends-an-attempt). A `!=` of this kind
  has the same form inside a `not` or beside a `False`, where DuckDB takes it for an `==`.
- **Parameters** (*derived*). Each parameter that the statement reads has
  one placeholder `$n`, numbered from 1 in the order of its first read in
  the SQL text, and every read is `CAST($n AS T)`, with `T` `BIGINT`,
  `DOUBLE`, `VARCHAR`, `BOOLEAN`, `DATE`, `TIMESTAMP`, `BLOB` or
  `DECIMAL(p,s)` for `Int`, `Float`, `Text`, `Bool`, `Date`, `Timestamp`,
  `UUID` and `Decimal(p, s)`.
  DuckDB types a bound Python value by its value, and a cast alone would
  take `1.5` as the `BIGINT` 2, so the exact binding's type check (PIE-R1006)
  stays before any value reaches DuckDB.
- Every order key ends with its direction and the place of NULL: `NULLS LAST`,
  or `NULLS FIRST` for a key with `nulls first`
  ([one rule on every target](../language.md#the-place-of-none-in-an-order)).
  DuckDB's own default also puts NULL last in both directions, but it follows
  the session setting `default_null_order`, which Pietto does not set.
- The limit is `LIMIT <n>`, `<n>` its decimal digits or the read of its parameter,
  `CAST($1 AS BIGINT)`. An AST whose limit is not an `int` from 0 to 2^63−1 breaks
  this rule. A binding outside that interval is refused before a statement runs,
  since DuckDB takes a bound NULL as no limit and a bound `2.5` as 2. DuckDB takes no
  parameter there in a query that reads an outer row, so the limit of a captured let
  is then a test of the row's number, `QUALIFY row_number() OVER (ORDER BY ...) <=
  CAST($1 AS BIGINT)`.
- **Rows without a partner.** DuckDB 2.0.1 takes a JOIN that keeps such rows for one
  without any row where it knows that one side is empty: by the statistics of a
  column of its own tables, as for `k == 9` over values from 0 to 5, by the bounds of a
  remainder, as for `k % 7 == 7`, which it knows of Arrow input too, or because a table that
  the statement reads twice holds no row. It then drops the limit above the JOIN,
  finds an `any(...)` over it false, and takes a sum for 0, so that a condition
  on the sum fails, its overflow passes unseen and an `ORDER BY` beside it
  shows another number. It also expects no more groups of several
  [grouping sets](../language.md#subtotals-and-totals) than the input has rows, and left out a
  `LIMIT 4` above the 7 groups of 2 rows. So where a statement has a `left`, `right`, `full` or
  `asof left` JOIN, groups by several sets, or
  reads a relation by `any`, `exists`, `in`, `scalar` or `collect`, each `LIMIT` in it is `LIMIT <n> OFFSET 0`,
  an `EXISTS` that reads no outer row ends with `LIMIT 1 OFFSET 0`, and a sum of
  `Int`, `Decimal` or `Duration` values `x` adds up `CASE WHEN x IS NOT NULL THEN x END`.
  DuckDB knows no bounds for these, and they take the time of the plain
  forms, which every other statement keeps. A captured let whose SQL reads a field of the
  outer row keeps its plain `LIMIT <n>` too: DuckDB numbers the rows for each outer row, so
  it drops no limit there, and with an offset it would sort them all to find the first ones.
  The two reads of `x` count once among the
  columns of [multiple stages](#multiple-stages).

  A query can ask for these rows by the field of the JOIN, as with `where refunds.order_id is None`
  after `left join refunds on refunds.order_id == orders.id`. DuckDB then makes an anti JOIN, which
  has no field of `refunds`. Where a test of a further JOIN still reads one, DuckDB 2.0.1 ends in an
  internal error. That is a test of `refunds` beside a third relation, such as
  `refunds.amount > 5 or lines.amount > 1` in an `on` or in the `where`, but no comparison of the two,
  such as `lines.amount > refunds.amount`. In the `on` of a later LEFT, RIGHT or FULL JOIN it is any
  test that reads `refunds`, but a comparison of its field with a field of the relation that this
  JOIN adds.

  A test in a [`CASE`](#sql) reads the fields of the tests before it too. In
  `where refunds.order_id is None and lines.amount * 2 > 5` the second test so reads `refunds` as well,
  and in the `on` of `lines` a test `refunds.amount * 2 > 5` reads the key of that JOIN. Where DuckDB
  can simplify such a test until it cannot fail, as `x * 1` or `x * 0`, the statement would end in the
  same error, or lose or add rows without one.

  DuckDB makes such a test itself where it reads rows twice: it joins by `OR` what each read asks of
  them. A query that is read twice stands in a stored stage, so there only a test that reads `refunds`
  through this query matters. DuckDB reads the rows around an `any(...)` or a
  [collected list](#collected-lists) twice as well. So in a statement of two or more JOINs a test for
  None in the `where` has a stage of its own below them, which DuckDB computes once:
  `"n1" AS MATERIALIZED (SELECT * FROM "j1" AS "r" WHERE ("j25" IS NULL))`.

  In some statements of two or more JOINs `x is None` is `(NOT (x IS NOT NULL))`. A `same_value` with a
  constant, a parameter, or a value that a constant or a parameter alone can make None, as `n + p` and
  `n if p > 1 else None`, is then `coalesce((<a> IS NOT DISTINCT FROM <b>), NULL)`:

  - one with a test of a further JOIN as above;
  - one that reads a query twice, where a test of a reader asks for a field of `refunds`;
  - one with an `any(...)` or a list, where another test than one for None in the `where` of the query
    with the JOIN asks for a field of `refunds`, such as a test in an `on` or one of a `let` name;
  - one in which an `any(...)` or a list itself reads a field of `refunds`, also beside a single JOIN,
    or which has an `unnest`.

  DuckDB then keeps the outer JOIN. That takes far longer where a key repeats on both sides, since it
  joins every pair of equal keys before it drops them. Any other statement has its anti JOIN, and so
  has `where not any(r.order_id == orders.id for r in refunds)` in place of the LEFT JOIN. Only stages
  write the two other forms. A statement that stages refuse, as for 64 tests or more in its `where`,
  stays one `SELECT` with `IS NULL` and can still end in that error. The tests for None of
  `a == b or (a is None and b is None)` stay `IS NULL` too, as DuckDB takes all three for one
  equality and finds rows by it, but not where `a` or `b` is such a value.
- The artifact's `target` is the contract target. A SQL AST or a document
  that breaks any rule above is BLOCKED with `PIE-B1008` (rules 30 and 32 of
  [compile refusals](#compile-refusals)).

The VERIFIED document is the `pietto.sql-emission.v1` envelope, or `v2` when
the statement declares parameters, with these DuckDB values: `fixed_values` is
empty; `parameter_uses` has one entry for each placeholder that the SQL
writes, in SQL order, so a parameter operand of a checked `Float` `+` or `-`
has two and of a `*` four, each with the `server_index` of its parameter's
placeholder and the `physical_type` `duckdb_bigint`, `duckdb_double`,
`duckdb_varchar`, `duckdb_boolean`, `duckdb_date`, `duckdb_timestamp`, `duckdb_blob` or
`duckdb_decimal` (*derived*); each parameter's `reads` names, once for each
of its entries in `parameter_uses`, the predicate or computed
operand that reads it; and `binding_obligations` has one
`structural_count_interval` for each count that a parameter gives. In a statement with derived
relations, range subjects retain the declaration that each read
references. A forwarded field retains its source and ordinal. A
stage with no single source field, such as `count()`, has no such field.
A direct VALUES column names its `values_column` as the projection and
has no physical source, field or source port. Its `input_port` refers
to the selected plan at position 0.
For a direct read each column's
`correspondence` names the source field it reads, as its source's selector
and the field's ordinal in that source (a `count()` over JOIN rows names
none), so the two reads of one source name one selector, ordinal and
`source_port` for a field and their columns differ in `input_port`
(*derived*). Outer joins extend result nullability as specified under
[admission](#admission). `requirements` lists the
plan's original demands with their target evidence under the rule
`duckdb_b1` and no generated requirement; and `ranges` cover the statement
byte for byte, in order, the range of each read's registered name with its
source as `subject`, one for both reads of one source (*derived*). A group
key's column also names its `group_key`. An
aggregate's column names its `aggregate` and `function`, with `field` and
`source_port` null in `count()` and multi-field `count_distinct`, and has its result's type, nullability and
representation (*derived*): `count` and `count_distinct` an `arrow_int64` `int_range` from 0 to
2^63−1, an `Int` sum one over all of signed 64 bits, a [floating aggregate](#floating-aggregates)
an `arrow_float64` with `finite_float` (non-null for `sum`, nullable for the others), a Decimal sum
`arrow_decimal128` with the `decimal` domain, both of the precision of
[Decimal sums](#decimal-sums) and the input's scale, and `min` and `max` their
field's storage and domain. A `Decimal` column's `logical_type` has the
`parameters` `precision` and `scale`, as on the other targets. An
arithmetic column's `correspondence` names its `computed` expression, with
`field` and `source_port` null and the selected plan as its `input_port`;
the column is nullable when an operand is, and has
the representation `arrow_int64` with the proved or full signed `int_range`
for an `Int`, `arrow_decimal128` with its type for a Decimal,
or `arrow_float64` with `finite_float` for a `Float`
([arithmetic](#arithmetic)). A scalar column has the same `computed`
correspondence and the storage for its result type. Integer scalar results
use the full signed 64-bit range when no tighter range is proved. Decimal results have the precision and scale of their type. Scalar
text results have the upper bound of 2^31−1 characters implied by the
signed byte offsets of Arrow `string`. NULL tests and `same_value` are
non-null, `nullif` is nullable, and `coalesce` is nullable only when all
operands can be NULL.

## Execute API

From the [repository root](../../examples/README.md#get-the-files), run the [wait time example](../../examples/projects/duckdb/main.pietto)
with the [matching contract](../../examples/projects/duckdb/contract.json).
The result is one row with `measured = 3` and `median_minutes = 8.0`.
Both calculations ignore the missing wait time.

```python
import pyarrow as pa
from pietto.execution import DuckDBArrowInput, compile_query, execute

query = compile_query(
    "examples/projects/duckdb",
    module="main.pietto",
    kind="query",
    name="wait_summary",
    dialect="duckdb",
    emission_contract="contract.json",
)
visits = pa.table({"wait_minutes": pa.array([6, None, 12, 8], type=pa.int64())})
with execute(
    query, route="duckdb_arrow", access=DuckDBArrowInput("visits", visits), premise=None
) as result:
    for batch in result:
        print(pa.record_batch(batch).to_pylist())
```

A query over typed VALUES with no physical inputs takes the empty tuple
`access=()`. A query that reads several keys takes a tuple of inputs, one for each key,
in any order (D79.19):
`access=(DuckDBArrowInput("orders", orders), DuckDBArrowInput("customers",
customers))`.

`DuckDBArrowInput(name, table)` is a frozen value with two fields: `name`, the
key, and `table`, a `pyarrow.Table`. Constructing it checks nothing, imports
nothing and does no I/O; `execute()` checks it. Its `repr()` shows the name
and the table's type name only, never the table's contents. Pickling or
copying it raises `TypeError` (`DuckDBArrowInput holds a caller-owned table;
it cannot be pickled or copied`).

On `route="duckdb_arrow"`, `access` is a
`DuckDBArrowInput` or a tuple of them, `premise` is `None` (the route takes no deployment
premise, which changes the `PIE-R1001` rule text), `isolation` is `"stable"`
(the owned capture snapshot) and `limits` is an `ExecutionLimits` whose
meaning is unchanged, except that a batch is charged the `nbytes` of the
delivered batch, validity bitmaps included (step 4 of
[the session](#session-and-attempt)). There is no premise type for this
route and no `execute_local`. `resources` is this route's own.

### Resources

`execute(..., resources=DuckDBArrowResources(input_bytes=None,
memory_bytes=None, threads=None))` sets what one attempt may use. Each field
left `None`, and each without `resources`, keeps its default. A value above a
ceiling is refused before the capture, never lowered to it.

| Field | Default | From | To | What it bounds |
| --- | --- | --- | --- | --- |
| `input_bytes` | 1 GiB | 1 | 16 GiB | the [captured columns](#capture), before they are copied |
| `memory_bytes` | 2 GiB | 1 GiB | 32 GiB | DuckDB's `memory_limit`, in whole GiB, and four times the [lists](#collected-lists) held at one time |
| `threads` | 4, or 1 (below) | 1 | 16 | DuckDB's `threads` |

`outcome.resources` holds the three values that the attempt runs under, also
when the caller gave none; on the other routes it is `None`, and `resources`
is refused there.

- **One thread for rounded sums.** The default is one thread for a statement
  that computes an `avg` of an `Int` or a `Float`, or a `Float` `sum`, variance or
  standard deviation, as an aggregate or a window: four threads add the rows in
  another order in each run, and the last bits of the result differ. A caller who
  sets `threads` above 1 accepts that. An `avg` of a `Decimal` or a `Duration` is
  exact and runs on four.
- **With more than one thread, whatever no order decides changes from run to
  run.** Rows without `order by` come in another order, and so do rows that tie
  on every sort key. The rows that a `limit` keeps and the values of a window do
  not change, as [an order whose ties could change
  them](../language.md#rows-that-tie-in-an-order) is refused, as long as the
  data keep the declared keys. Which batch holds a row
  also varies. End the order with a unique field, or pass `threads=1`: two
  runs over the same input then give the same rows in the same order.
- **Memory.** `memory_limit` counts what DuckDB's buffer manager holds: sorts,
  hash tables, windows. It does not count the capture, which is up to
  `input_bytes` more (for a `Text`, `Json` or `Bytes` column with more than 2
  GiB of values also 4 bytes a row), the part of the result that waits for its
  delivery, which [long values](#results-with-long-values) make large, or every string that a
  function builds while it runs: it counts some of them, so such a statement can end at
  the limit and can also pass it. It does not count the copies of
  [collected lists](#collected-lists) either, so the route counts them itself before
  the statement and holds them to `memory_bytes` too. A statement that needs more ends
  with `PIE-R3003` `memory_limit_exceeded`, and nothing is written to disk. The
  values bound one attempt: attempts that run at the same time each have their
  own.

Parameter values bind by the existing exact binding (`PIE-R1006`): a `Date`
is a `datetime.date`, not a `datetime`, from year 1000; a `Timestamp` a
`datetime` without `tzinfo` in the civil interval; a `Decimal(p, s)` a finite
`decimal.Decimal` that `p` and `s` hold without rounding. A `Decimal` value
reaches DuckDB as its canonical text, without exponent or trailing zeros,
which `CAST($n AS DECIMAL(p,s))` reads exactly; DuckDB `2.0.1` types a
bound `decimal.Decimal` of more than 38 digits, trailing zeros included, as
a `DOUBLE` (*derived*). A `UUID` parameter must be a `uuid.UUID` and binds
as its 16 bytes in network order. A `bytes` value or a UUID string fails the
parameter check.

These checks run in `execute()`, in this order, and the first failure is
raised as `RequestRejected`: nothing has connected (see
[the error classes](../execution.md#errors)). Its code is a PIE-R1xxx code,
except that check 12 refuses with `PIE-R2001` or `PIE-R2002` (below).
Checks 1–11 do not load PyArrow. Check 12 verifies PyArrow before
capture, including on a query with no physical inputs. No check imports
DuckDB. Omitting `limits`, `resources` or `isolation` uses the defaults in the
[execution API](../execution.md).

| # | Check | Refusal |
| ---: | --- | --- |
| 1 | `query` is given and is a `CompiledQuery` | `PIE-R1001` `query_missing`; `PIE-R1002` `query_type_mismatch` |
| 2 | `route` is given, is a `str`, is a route, and fits `query.dialect` (`duckdb_arrow` takes exactly the `duckdb` dialect) | `PIE-R1001` `route_missing`; `PIE-R1002` `route_type_mismatch`; `PIE-R1003` `route_not_admitted`, or `route_dialect_mismatch` for a query of another dialect |
| 3 | `access` is given and is a `DuckDBArrowInput` or a `tuple` of them (exactly these types) | `PIE-R1001` `access_missing`; `PIE-R1002` `access_type_mismatch` |
| 4 | `premise` is `None` | `PIE-R1002` `premise_type_mismatch` |
| 5 | `limits` is given and is an `ExecutionLimits`; `resources` is `None` or a `DuckDBArrowResources`, on this route only; `isolation` is given | `PIE-R1001` `limits_missing`; `PIE-R1002` `limits_type_mismatch`, `resources_not_admitted`, `resources_mismatch`; `PIE-R1001` `isolation_missing` |
| 6 | `values` is `None` or a tuple; `parameters` is `None` or a dict with `str` keys | `PIE-R1002` `values_type_mismatch`, `parameters_type_mismatch` |
| 7 | The query binds afresh to `values` and `parameters`; the installed code is the compiled code | `PIE-R1006` and `PIE-R1004`, as today; `PIE-R1005` |
| 8 | Each input's `name` is a non-empty `str`; `type(table)` is exactly the `Table` class of an already loaded `pyarrow.lib` (a table cannot exist otherwise, so nothing is imported) | `PIE-R1002` `access_not_admitted` |
| 9 | The inputs' names are distinct and are exactly the contract's `relation.name` values of the sources read; an input is matched by its name only, never by its position. A missing name is refused first, then a repeated or extra one | `PIE-R1002` `source_relation_missing`; `source_schema_mismatch` |
| 10 | `isolation` is exactly `"stable"` | `PIE-R1002` `isolation_not_admitted` |
| 11 | The values of `limits`, then those of [`resources`](#resources) | `PIE-R1002` `limits_not_admitted`, `resources_out_of_range` |
| 12 | PyArrow is the installed `pyarrow` `27.0.0` distribution's own files, and the process loaded no other version before | `PIE-R2001` `pyarrow_missing`; `PIE-R2002` `pyarrow_version_mismatch` |
| 13 | The capture admits the tables (next section) | `PIE-R1002` `capture_limit_exceeded`, `source_column_missing`, `source_schema_mismatch`, `source_column_type_mismatch`, `source_null_found`, `source_value_out_of_range` |

Check 12 runs in `execute()` before copying the input. Even `access=()`
needs PyArrow for the result batches. A missing distribution gives
`PIE-R2001` `pyarrow_missing`. A wrong version, mismatched
files or load failure gives `PIE-R2002` `pyarrow_version_mismatch`.
These are [request errors](../execution.md#errors). After a successful
capture, `execute()` returns an unopened `ResultHandle`. The engine
check runs when [the attempt opens](#session-and-attempt).

## Capture

The capture is admitted or refused before any session, with this
policy (D79.04, whose limits and measure PL.47 revises). Checks run
in this order, and the first failure is raised. No detail carries a value, a
name or a count; the failure's
[fields](../execution.md#errors) `relation`, `field`, `count`, `found_type` and
`expected_type` name the place, the count of nulls and the types, never a value.

The capture holds and checks only the fields that the query **reads**.
These include fields that affect result values, which rows appear, how
often each appears and in what order. A field in a filter, a JOIN test, a group key, a DISTINCT
or a sort key is read even when no output shows it. A
[table walk](../language.md#recursive-relation-lets) also reads every field
in its `anchor` and `step`, even when the query only counts the seeds at
limit zero. A field that a table selects and that nothing after it uses
is not read, and neither is a declared field that the query never names. When only such an
unused field names a query (`m = scalar top.a`, `m = id in top`), what that
query filters, groups or sorts by is not read either, and the SQL leaves the
query out. No check looks at a field that is not read: its column can be
missing, have another type or hold values that its declaration excludes.

An input that several source reads read, of sources with one key or of one
source read twice, is one input: its columns and their bytes count
once, and it is copied once (D79.19, D79.29).

1. **Selected columns.** For each source read, its read fields and the fields
   of the [declared keys](#declared-keys) that the attempt checks. The number
   of rows has no limit of its own (until `0.2.8` at most 1,048,576 for each
   input).
2. **Schema**, per registered name in the order that [SQL](#sql) states and per selected
   field in shape order, against its key's table: its `column` names exactly
   one field of the table, by exact string equality, so a name that no field
   or two fields of the table carry is refused; and that field's type is
   exactly `int64`, `string`, `binary`, `fixed_size_binary[16]`, `bool`, `float64`, `date32`, `timestamp[us]`
   without a time zone, `timestamp[us, tz=UTC]` for an `Instant` or `decimal128(p, s)` with the field's own `p` and
   `s`, as its storage says, so `dictionary`, `large_string`, `string_view`,
   `date64`, another timestamp unit or time zone, `decimal256` or another
   precision or scale, extension, `null` and every other type are refused.
   A column that is not there is `source_column_missing`, one that two fields
   carry `source_schema_mismatch`, and one of another type
   `source_column_type_mismatch`, whose failure also gives the type found and
   the type expected. A field of the
   table that no selected field names is not examined, whatever its name (a
   duplicate included) or type (*derived*): it counts toward no byte limit
   and is not copied.
3. **Bytes.** The selected columns measure at most [`input_bytes`](#resources), 1 GiB
   (1,073,741,824 bytes) unless the caller sets it, together over all
   inputs, a column that two source reads name counted once, as the sum of each
   selected column's `pyarrow` `nbytes` before any copy; otherwise
   `capture_limit_exceeded`. `nbytes` counts the referenced ranges of
   each chunk, validity bitmaps included, and counts a buffer that two chunks
   share once for each: it is a logical admission measure with no physical
   or peak-memory guarantee. A chunk without rows and a column that is not valid
   (step 4) count nothing here. The number of chunks is not limited, and the capture's time and memory
   grow with it.
4. **Values**, per source read and selected field in that order: the column is
   valid, that is, it has the table's number of rows, and each chunk with rows
   passes PyArrow's `validate()`, so its buffers hold the rows and the offsets
   that it states, and states no other number of nulls than its bitmap has; a
   non-null field has `null_count == 0`; an `Int` lies inside the declared
   `int_range`; a `Float` has no NaN, +Inf or -Inf; a `Text` value is valid
   UTF-8 under full validation and has at most the declared `max_characters`
   code points; a `Date` lies from 1000-01-01 to 9999-12-31 and a
   `Timestamp`, and in UTC an `Instant`, from 1000-01-01 00:00:00 to
   9999-12-31 23:59:59.499999; a
   `Decimal(p, s)` has at most `p` digits, which the full validation checks.
   `UUID` uses Arrow `fixed_size_binary[16]` (`pyarrow.binary(16)`), in
   network order. Variable-width binary and an Arrow UUID extension
   column both fail the input check. DuckDB receives a `BLOB` for each
   non-null UUID.
   `Bytes` uses Arrow `binary` with arbitrary octets. `Json` uses Arrow
   `string`. Every non-null entry must be one complete JSON value.
   The route preserves the original UTF-8 text, including whitespace,
   repeated keys and number spelling. The JSON text `null` is distinct
   from an Arrow null. A null in a field declared without `| None` is
   `source_null_found`, where `failure.relation` is `("arrow", <the input's
   name>)`, `failure.field` the column and `failure.count` its number of nulls;
   a column that is not valid and any other value outside these rules are
   `source_value_out_of_range`, with the same `relation` and `field`. A table that
   states a negative number of rows, and of which no column is read, is refused in
   the same way, without a `field`. PyArrow keeps a field's
   declared nullability only as metadata, so the null count is what is
   checked. PyArrow reads an IPC stream without `validate()`, and the Arrow C data
   interface, through which the route reads a chunk, gives no size of a buffer:
   only this check keeps a damaged table from showing other memory of the process
   as rows. `table.validate(full=True)` tells what is wrong with one. A NUL is
   admitted anywhere in a `Text` value, counts as one code
   point, and reaches DuckDB and the caller unchanged (the owner's choice of
   2026-11-11; see the NUL row of [pin facts](#pin-facts)).
5. **Copy.** Each selected column is copied once, and each source read's
   capture is a new table of its selected columns only, in shape order,
   named by their field numbers (`"c<k>"`, see [SQL](#sql)), whose buffers are disjoint from the caller's and hold
   no unselected rows or columns; two reads of one key share the
   copied columns. Changing the caller's
   buffers afterwards (a NumPy array that a column wraps without a copy, for
   example) does not change it; nothing may change them while `execute()` runs,
   which checks them and then copies them. A later `execute()` reads what they hold
   then. PyArrow counts the nulls of a column only once, though: if you change
   their number in its bitmap, build the column anew, or step 4 refuses it. The
   route checks that its copy's buffers are
   disjoint from the caller's; a copy that shares one breaks an internal
   invariant, not a rule about the input, so `execute()` refuses it with the
   unclassified `PIE-R1999` `capture_copy_failed`, which is not one of
   the input refusals above, as it does where there is no memory for the
   copy. The Rust reader builds a fresh array from
   the selected chunks with Arrow's `MutableArrayData`. A `Text`, `Json` or
   `Bytes` column of more than 2 GiB of values is copied with 64-bit offsets,
   since Arrow's 32-bit ones cannot address it. A source read without a
   selected field, as in `select n = count()`, still needs its rows: its
   capture is the input's row count and holds no value, so it takes no
   memory for any number of rows. DuckDB sees one Boolean column, all NULL,
   that the route makes a vector at a time as its rows are read.

Because the bytes are measured over the selected columns, the schema check
comes before the byte limit: a table whose selected columns exceed the limit
and whose schema also fails reports the schema. B1 admitted at
most 65,536 rows and 16 MiB of the whole table's `Table.nbytes`, both
checked before the schema. Until `0.2.8` the capture checked and copied
every declared field, read or not, and admitted 256 MiB of them.

`-0.0` is admitted under the `Float` value contract, where `-0.0 == 0.0`; on
`2.0.0` and `2.0.1` DuckDB delivered its sign bit unchanged (*derived*,
inform), but in the two plans for which the SQL [carries it](#sql). Each
`execute()` captures afresh, and the caller keeps the table.

[`check()`](../execution.md#data-checks) captures the sources of all its rules in
the same way and with the same `resources`, each column that any rule reads. A NULL
and a value outside the declared domain are what its rules count, so the capture
admits both. With `samples` above 0 these are also the columns that a sampled row
shows. The columns, their Arrow types and the validity of each value for its
type are checked as above, and a `Json` text must be JSON. A rule that is a query
relies on its sources as any query does. Before its statement the attempt looks in the
columns that it reads for a NULL where the shape admits none and for a value outside
its domain, such as NaN, and checks its [declared keys](#declared-keys). Each makes
the rule `UNPROVEN` with `PIE-R2007`: `source_null_found`,
`source_value_out_of_range` or `source_key_duplicate`. A column or key that two rules
read is checked once.

### Declared keys

The attempt checks each `unique(...)` key on which the statement
[relies](../language.md#the-rules-that-a-query-relies-on), and no other: a key
that keeps a JOIN from repeating the rows of an aggregate, also a JOIN of a table
or query [that the aggregate reads](../language.md#each-stored-row-once), the keys by which
[a measure](../language.md#measures-of-several-relations-in-one-query) reaches one row over a path or
finds its own rows again, also where the measure is a `count()`, the (key, time) key
of the joined source of an asof JOIN, and a key that keeps an order from having
[ties](../language.md#rows-that-tie-in-an-order), as of a `limit`, a window, `first`
or a collected list, with or without a JOIN. For each such key, no
two rows may have equal values in every field of the key under Pietto's `==`,
where a `Float` `-0.0` equals `0.0` and `Text` compares by code point, and
a row with a NULL in a field of the key is left out (NULLS_DISTINCT,
[shapes](../language.md)).

The attempt checks them after the capture is registered and before the
compiled statement, in the same DuckDB session, so within its `memory_limit`,
the attempt's deadline and its cancellation. For a key of the columns `"c5"`
and `"c7"` the check is

```sql
SELECT count(*) FROM (
  SELECT 1 FROM temp.main."pietto_arrow_1"
  WHERE "c5" IS NOT NULL AND "c7" IS NOT NULL
  GROUP BY "c5", "c7" HAVING count(*) > 1
) AS "d"
```

A key whose values may take more than half of `memory_bytes` is checked in `n` parts
that each take less, by one such statement each, with
`AND hash("c5", "c7") % n = <part>` in its `WHERE`: equal keys have one hash, so a
part holds every row of its keys. The values count with their bytes in the input
and, for each row that can have one, 16 bytes a column and 32 more; a key of `k`
`Bool` fields alone has at most 2^k values, however many the rows. What a check
keeps in memory therefore does not grow with the rows. Its time does, and counts
toward the deadline: on 2026-12-24 on a Linux x86-64 node an attempt over 30,000,000
distinct `Int` keys took 1.5 s on the default four threads and 5.6 s on one, and one
over 120,000,000 took 7.5 s and 28 s. The default `limits.seconds` is 20, so give a
larger input, or one on one thread, a longer one. Keys of 1 GiB passed with a
`memory_bytes` of 1 GiB too.

A sum of the counts other than 0 ends the attempt with `PIE-R2007`
`source_key_duplicate`, as a key's scan does on the other routes:
`failure.relation` is `("arrow", <the input's name>)`, `failure.key_fields` the
key's column names in the key's order and `failure.count` how many key values
more than one row has, never a key value. The statement has not
started, so `outcome.transaction` is `NOT_STARTED`. A check that needs more
memory fails as a statement does, with `PIE-R3003` and the phase `source`.
Two source reads whose keys name the same columns of one input share a check.
No check carries over to another execution. (Until `0.2.8` `execute()` checked the keys in a hash set
outside `memory_limit` and refused a duplicate as `PIE-R1002`
`source_key_duplicate`, and it checked every declared key of a statement that
aggregates JOIN rows or has an ordered aggregate, and none of any other.)

## Session and attempt

The session opens when the handle is first entered. Each attempt has its own
`:memory:` DuckDB database and connection; nothing is pooled, cached or
reused. Every failure from here on is an `AttemptFailed` (AD79.01).

1. **Driver identity.** The engine is built into the wheel: no `duckdb`
   distribution or module is checked or imported (`0.2.3` required the
   installed `duckdb` `2.0.1` to own the files of the imported `duckdb` and
   `_duckdb` modules, otherwise `PIE-R2001` or
   `PIE-R2002`). The engine's `pragma_version()`
   row reports version `v2.0.1` and source id `8d78114e90`; otherwise
   `PIE-R2002` `driver_profile_mismatch` (accepted by the owner).
2. **Settings.** On a fresh connection the route sets `memory_limit` and
   `threads` from the attempt's [resources](#resources), then each other value
   below in table order, all with `SET`, then reads every row of both read-back
   lists from `duckdb_settings()` before the first statement. A `SET` that
   fails or a read-back that differs is `PIE-R2006` `session_setting_mismatch`
   (accepted by the owner), and the route runs nothing.
3. **Statement.** The route registers each capture as
   `pietto_arrow_<i>`, in the order that [SQL](#sql) states, checks the
   [declared keys](#declared-keys) that the statement relies on, counts the
   bytes of its [lists](#collected-lists) if it reads any, runs
   the compiled statement once, with each placeholder's value bound in
   placeholder order, and reads its result as Arrow record batches of at
   most `limits.batch_rows` rows through the relation API (`sql(...,
   params=...).to_arrow_reader(batch_rows)`) (D79.20: every result is read
   in batches); a batch can end early where one of DuckDB's result chunks
   ends, and step 4 skips a batch with no rows (*derived*, observed on
   `2.0.0`). Opening the reader runs the statement until DuckDB's result
   buffer of 10 MiB is full or the statement ends: a sort or a grouping
   consumes its input then, within `memory_limit`, and a JOIN builds
   its hash table. What fills the buffer after that is computed as the batches
   are read, so an error, a cancellation or the deadline can also arrive during
   a read (*derived*, observed on `2.0.0` and `2.0.1`). Every
   call goes to the connection that step 2 set up, never to a `cursor()`,
   which is a connection of its own (see [pin facts](#pin-facts)). It never
   uses `to_arrow_table()`, which reads the whole result before any limit
   applies, `execute(...).to_arrow_table()`, which warns about an extra copy
   on `2.0.1`, or the deprecated `fetch_arrow_table()`.
4. **Result.** Each step of the iteration reads the reader's next batch,
   checks it and delivers it; a batch with no rows is skipped. A batch has
   the compiled result's labels and order, types `int64`, `string`, `binary`, `bool`,
   `double`, `date32`, `timestamp[us]`, `timestamp[us, tz=UTC]`, `duration[us]` and `decimal128(p, s)`, or `list<item:
   struct<...> not null>` for a [collected list](#collected-lists), and at
   most `batch_rows` rows. Each non-null `UUID` must arrive from DuckDB as a
   16-byte `BLOB`. The route delivers it as Arrow `uuid` in network order.
   Each non-null `Json` result must again be valid JSON text. The reader marks every field
   nullable, so the route restores the compiled nullability and refuses a
   NULL in a non-null field before it binds a `ResultBatch`; otherwise
   `PIE-R3005`. Batches follow `ExecutionLimits` as on the other routes
   (`PIE-R3004`): a batch that would take the delivered rows or bytes past
   `max_rows` or `max_bytes`, or that measures more than `batch_bytes`, is
   refused whole, the reader is closed, and the batches delivered before it
   stay delivered. The route keeps no delivered batch. A batch is charged
   its own `nbytes` after UUID conversion. Each UUID takes 16 bytes,
   including NULL slots, plus the validity bitmap when present. Other
   columns retain DuckDB's validity bitmap even without NULLs, so a batch
   can measure one more byte for every eight rows of each such column than
   the same rows cut from the whole result before the second tier, and
   `outcome.bytes` grows by as much; a `max_bytes` or `batch_bytes`
   boundary is reached that much earlier (*derived*, observed on `2.0.0`
   and `2.0.1`).
5. **End.** Whatever ends the attempt (success, early close, cancellation,
   deadline, result failure or setup failure), the route closes the reader
   if one is open, which first interrupts a statement that still runs, so the
   close does not wait for the other threads' work, since an open reader can still read after its connection
   closes, then unregisters each capture that it registered, in order, then
   closes the connection if one was opened. A failure while the session is
   set up or a capture is registered therefore unregisters only the
   captures registered before it, then closes the connection, and an attempt
   that ends before it connects (a missing or mismatched driver, or a
   cancellation before the session opens) does neither. A failed close is
   `PIE-R3006`, with the failed step as its `PIE-R5001` entry.

| Setting | Value set | Read back |
| --- | --- | --- |
| `allow_community_extensions` | `false` | `false` |
| `allow_extension_repositories` | `'forbidden'` (*derived*) | `forbidden` |
| `allow_persistent_secrets` | `false` (*derived*) | `false` |
| `allow_unsigned_extensions` | `false` | `false` |
| `arrow_large_buffer_size` | `false` (*derived*) | `false` |
| `arrow_lossless_conversion` | `false` (*derived*) | `false` |
| `arrow_output_list_view` | `false` (*derived*) | `false` |
| `arrow_output_version` | `'1.0'` (*derived*) | `1.0` |
| `autoinstall_known_extensions` | `false` | `false` |
| `autoload_known_extensions` | `false` | `false` |
| `enable_progress_bar` | `false` (*derived*) | `false` |
| `enable_progress_bar_print` | `false` (*derived*) | `false` |
| `max_temp_directory_size` | `'0B'` | `0 bytes` |
| `memory_limit` | `'<n>GiB'` from `memory_bytes`, `'2GiB'` by default | `<n>.0 GiB` |
| `temp_directory` | `''` | the empty string |
| `TimeZone` | `'UTC'`: DuckDB labels an `Instant` result with it, and its default is the zone of the computer | `UTC` |
| `threads` | the attempt's `threads`, 4 or 1 by default | the same number |
| `enable_external_access` | `false`, after every row above | `false` |
| `lock_configuration` | `true`, last | `true` |

The Python driver in 0.2.3 also set `python_enable_replacements` and
`python_scan_all_frames` to `false`. The native engine lacks both options.
The [session implementation](../../rust/crates/pietto-execution/src/execution/_duckdb.rs)
omits both from SET and read-back. See [pin facts](#duckdb-201-pin-facts-d7932).

The rows marked *derived* go beyond the D79.06 items. The values of
`memory_limit` and `threads` are the attempt's [resources](#resources); until
`0.2.8` they were fixed at `1GiB` (PL.47) and `1`.

`enable_external_access = false` must come after `temp_directory`: on
`2.0.0` and `2.0.1`, `SET temp_directory` after it fails with `Modifying the
temp_directory has been disabled by configuration`. In the Python driver experiments, a connect-time
configuration of only these two values succeeded and read both back, but one
of all 17 values that `connect(config=...)` accepts one by one failed with
that same message, with `lock_configuration` in it and without; and
`connect(config=...)` refuses `enable_progress_bar` and
`enable_progress_bar_print` (`Could not set option ... as a global option`).
So the route uses `SET` only, `memory_limit` and `threads` first and the others
in table order: that order succeeded on the pin and read every row of both
lists back as stated.

These are read back too and must equal their `2.0.1` values, which no
setting above may change: `allowed_configs`, `allowed_directories`,
`allowed_paths` and `extension_directories` `[]`; `custom_extension_repository`,
`autoinstall_extension_repository`, `log_query_path`, `profiling_output` and
`disabled_filesystems` the empty string; `enable_profiling` NULL;
`enable_logging` `0`; `logging_sink` `memory`, the setting that `2.0.0`
named `logging_storage` with the same value (D79.32); `access_mode`
`automatic`; `default_collation` the empty string, which the route does not set
and under which `Text` compares in code point order (see [SQL](#sql); PL.47
adds this read-back to D79.06). `worker_threads` and `max_memory` are the
aliases of `threads` and `memory_limit`, which the table changes from the
host's values, and are read back as those values above.

A `:memory:` database cannot be opened read-only on `2.0.1` (`Cannot launch
in-memory database in read-only mode!`). The session is read-only because the
route runs only the compiled `SELECT`.

DuckDB runs the statement on the attempt's `threads` and scans the capture with
all of them. The scan copies no text or bytes: DuckDB reads them in the
capture, as its own Arrow scan does. A statement that needs more than
`memory_limit` fails with `PIE-R3003` `memory_limit_exceeded`
(`OutOfMemoryException` on `2.0.1`), and nothing spills. The reader holds
DuckDB's result buffer and one batch outside `memory_limit`, so besides the
caller's tables and the batches that the caller keeps, one `execute()` holds at
its peak the copies of columns that measure at most `input_bytes` together,
each with a validity bitmap of one bit a row when any of its chunks has a NULL
and, for a `Text`, `Json` or `Bytes` column with more than 2 GiB of values, 4
bytes a row for its longer offsets, at most `memory_bytes` that DuckDB counts,
10 MiB of its result and one batch in flight, of at most `batch_bytes` once it
is delivered (*derived*). A result with long `Text`, `Json` or `Bytes` values
[takes more](#results-with-long-values). A statement with [collected lists](#collected-lists) also
holds the copies of its lists there, at most `memory_bytes` again. A result that would cross `max_rows` or `max_bytes`
stops at the batch that crosses it, however large the whole result, a JOIN that
repeats rows included.

Measured on 2026-12-22 on Linux x86-64 with CPython 3.13.13. At the default
`resources`, 37 of 37 queries over TPC-H and shop data at scale 1 completed.
Their `ExecutionLimits` were raised to 2,097,152 rows, 512 MiB and 600 seconds:
one query returns 1,500,000 rows, which the default `max_rows` refuses, in under a
second (measured again on 2026-12-30); the other 36 return at most 99,996 rows, each
query in under 4 seconds. The largest capture was 423.4 MiB and the largest
process, with the caller's tables, peaked at 1.89 GiB. At the ceilings, a
capture of 17,179,869,184 bytes (2,147,483,648 rows) completed with a peak of
16.6 GiB, one of 256 MiB more was refused in 0.07 s, a `Text` column of 4.3 GiB
completed, and a `count_distinct` over 1,073,741,824 values, which needs more
than 16 GiB, completed with `memory_bytes` of 32 GiB on 16 threads.

Preregistration v7's cell C28
measured the peaks of the fixed limits until `0.2.8`, 256 MiB, 1 GiB and one
thread, on 2026-11-18 with CPython 3.13.13 and 3.12.13, each
in its own process: a full sort of 1,048,576 rows, delivered in 4,096
batches under the default limits, peaked at most 206,504 KiB above the
process once `execute()` had returned, within the bound of 1 GiB, one batch of `batch_bytes` and 128 MiB
of margin (1,180,672 KiB); and the capture with the declared key check of
1,048,576 rows peaked at most 446,444 KiB above the process before
`execute()`, within the selected bytes, twice the key's bytes, 8 bytes a
row and the same margin. That capture measurement used the earlier
PyArrow key sort; the key check now runs in DuckDB, within `memory_limit`.

Until the second tier, the route read the whole result with
`to_arrow_table()` before cutting its batches, outside `memory_limit` and
before any check of `ExecutionLimits.max_bytes`. Measured by T05 on
2026-11-16 under that reading, through `execute()` on one Linux x86-64 host
with CPython 3.13.13, each case in its own process under `/usr/bin/time -v`,
at 1,048,576 rows whose selected columns, two `Int` and one 235-byte `Text`,
measured 267,386,880 bytes: the whole process peaked at 1,276,808 KiB (about
1.22 GiB) for a grouping on 1,048,576 distinct `Text` keys, 1,259,896 KiB
for a full sort on that `Text` and 709,764 KiB for `count`, `sum` and `min`
over the table, against 383,992 KiB for the interpreter, Pietto, PyArrow
and the caller's table before DuckDB is imported, so about 0.85 GiB beyond
them; each attempt took at most 0.53 s from its first entry to its last
batch. Selecting the `Text` field eight times under the default limits
peaked at 2,684,640 KiB (about 2.56 GiB), about 2.2 GiB beyond its own base
case, and only then failed with `PIE-R3004`; reading in batches stops such
a result at its first batch beyond the limit instead.

### Results with long values

DuckDB makes a result in chunks of 2,048 rows, whatever `batch_rows` is, and a chunk
holds the values of all columns. With long `Text`, `Json` or `Bytes` values it is larger
than the 10 MiB of the result buffer, and several chunks are in memory at one time,
outside `memory_limit`. On 2026-12-30 on a Linux x86-64 node, an attempt held at its
peak, beside the copies of its input:

| Long values in a row | A chunk | One thread | Four threads |
| --- | --- | --- | --- |
| one of 100 KB | 195 MiB | 0.9 GiB | 1.4 GiB |
| four of 100 KB | 781 MiB | 3.3 GiB | 4.0 GiB |
| one of 1 MB | 1.9 GiB | 7.9 GiB | 9.8 GiB |
| four of 1 MB | 7.6 GiB | 23 GiB | 31 GiB |

Plan for five chunks on one thread and seven on more: 16 threads took about as much as
four. Values that the query computes, as with `concat`, took up to 50 percent more.
Shorter values take more chunks but less memory: one of 8 KB in a row took up to 0.4 GiB,
on 16 threads.

A chunk, or a batch of `batch_rows` rows, that holds 2 GiB or more in one such column
ends the attempt with `PIE-R3003` without a detail, also where each row fits in
`batch_bytes`. 2,048 texts of 1 MiB do so. Read such values with a query of fewer rows.

## Failures

DuckDB errors produce `AttemptFailed` and `Failure` (AD79.01).
`phase` names the step. The [native driver](../../rust/crates/pietto-drivers/src/duckdb/mod.rs)
maps engine errors to the class names in `cause`, such as
`OutOfRangeException`, `ConversionException` or `OutOfMemoryException`.
`sqlstate` is `None` and no vendor code is kept. An error has its class
wherever it arises: as the statement starts or while a batch is read. (Until
`0.2.8` an error during a read was `OSError`. Which of the two an error got
depended on DuckDB's plan, and on four threads it changes from run to run.)
No DuckDB message enters any Pietto text.
The lead stated AD79.01 to the owner as inform on 2026-11-11.

| Event | Failure |
| --- | --- |
| A DuckDB error while a key check or the statement runs or its result is read, an integer overflow and [2 GiB of long values](#results-with-long-values) at one time included | `PIE-R3003` |
| A key check or the statement needs more than `memory_bytes` (`OutOfMemoryException`), or the [lists](#collected-lists) that it holds at one time more than a quarter of it | `PIE-R3003` with the detail `memory_limit_exceeded` |
| A `Decimal` value that is wider than its type ([arithmetic](#arithmetic)) | `PIE-R3003` with the detail `decimal_overflow` |
| A `Decimal` `/` or `%` by zero ([arithmetic](#arithmetic)) | `PIE-R3003` with the detail `decimal_division_by_zero` |
| A checked `Float` operation's error ([arithmetic](#arithmetic)) | `PIE-R3003` with the detail `float_overflow`, `float_underflow` or `float_division_by_zero` |
| An `add_months` or a week outside 1000-01-01 to 9999-12-31 ([calendar calls](#calendar-calls)) | `PIE-R3003` with the detail `date_out_of_range`, or for a `Timestamp` `timestamp_out_of_range` |
| A `Duration` past 999999999999.999999 seconds, or a time that one moves out of its range ([durations](#durations)) | `PIE-R3003` with the detail `duration_overflow`, `timestamp_out_of_range`, `date_out_of_range` or, for an [`Instant`](#instants), `instant_out_of_range` |
| A `Duration` divided by 0 ([durations](#durations)) | `PIE-R3003` with the detail `duration_division_by_zero` |
| An `Instant` out of its range, and with `"raise"` a local time that a zone skips or shows twice ([instants](#instants)) | `PIE-R3003` with the detail `instant_out_of_range`, `local_time_missing` or `local_time_duplicate` |
| The caller cancels the attempt; the route interrupts the connection (`InterruptException`) | `PIE-R3009` |
| An `Int` `/` or `%` by zero, by the start of DuckDB's own message ([arithmetic](#arithmetic)) | `PIE-R3003` with the detail `int_division_by_zero` |
| `limits.seconds` expires; the route interrupts the connection | `PIE-R3001` |
| A DuckDB error while the session is set up or the capture registered | `PIE-R2006` `session_setting_mismatch` (accepted by the owner) |
| A [declared key](#declared-keys) that the statement relies on repeats | `PIE-R2007` `source_key_duplicate` |
| Returned types, labels, nullability or values do not match the compiled result | `PIE-R3005` `result_value_mismatch`; for a value `failure.field` is the column's label |

`phase` is `driver` for step 1 (a build without the engine is `PIE-R2001`
`dependency_missing`), `session` for the
engine profile, step 2 and the registration, `source` for the key checks,
`query` for the statement and each batch read, `result` for the check of step 4, `delivery` for the charge of a
batch to the limits, `finalization` for the end after the last batch, and
`consumer` for an exception of the caller's own code. A failed cleanup
step's `PIE-R5001` entry names `reader`, `unregister` or `close`.

The attempt's `outcome` takes the existing values. The statement starts when
the handle is first entered, and each step of the iteration reads its next
batch. `transaction` is `NOT_STARTED` until the statement starts, `UNKNOWN`
while its reader is open, and `COMMIT_ACK` once the reader has reported its
end, because the statement ran in its own auto-commit transaction, which
ended then. The reader reports its end at the step of the iteration after
the last batch. A statement that fails, a refused batch (`PIE-R3003`,
`PIE-R3004`, `PIE-R3005`), an early close, an exception of the caller's
code and a cancellation or the deadline before the reader's end leave
`UNKNOWN`, a close or cancellation right after the last batch included,
and the batches delivered before stay delivered. A failure can arrive
before any batch, even when the failing row comes late in the input. The
number of batches that arrive first is not part of the contract. Treat
rows from a failed attempt as incomplete. A cancellation or the
deadline interrupts the open statement, whether DuckDB is computing it or
waiting for the next read, and `cancel_observed` records an interrupt that
DuckDB raised. DuckDB looks for none while it finishes
[one large group](../execution.md#when-a-deadline-or-a-cancel-ends-an-attempt).
Since DuckDB drops an interrupt that reaches the connection
before its statement runs, the route sends it again every 50 ms while the
reader is open, so also while the caller holds the handle between two
batches, until the next step of the iteration, a close or the reader's end
(*derived*). When the route
observes the deadline or a cancellation only after the reader's end, the
last batch delivered, the attempt still ends with `PIE-R3001` (`phase`
`query`) or `PIE-R3009` (no `phase`, as for any cancellation) rather than
`COMPLETE`, and `transaction` stays `COMMIT_ACK` (the owner's choice for the
whole-result reading, restated for batches). `cleanup` is
`LOCAL_CLOSED_REMOTE_UNOBSERVED` once step 5 has run and none of its steps
failed, since there is no server whose end could be observed, and `FAILED`
when one did. The owner accepted these values, the causes that are now the
details `result_value_mismatch` and `capture_copy_failed` and these phase names
on 2026-11-11, and chose `COMMIT_ACK` for the late observation the same day;
it then accepted the causes that are now the details `driver_profile_mismatch`
and `session_setting_mismatch`.

## Other entry points

- `export_bundle` writes a DuckDB query as a
  [query bundle](../execution.md#query-bundles), and the query that
  `load_bundle` gives runs on the route as the compiled one: the same SQL, the
  same checks of the caller's tables and the same default number of threads. The
  export compares all of these. Neither call reads a table, opens DuckDB or needs PyArrow. The
  caller passes the tables, `resources` and `limits` to `execute()` again; no
  bundle holds them.
- `save`, `save_recoverable`, `recover`, `relay_live` and the job store keep
  their route sets: `duckdb_arrow` is not one of them, and a DuckDB query is
  refused there with `PIE-R1003` before any workspace is opened:
  `route_not_admitted` for the route `duckdb_arrow`, and
  `route_dialect_mismatch` for one of their routes.
- `pietto explain --project` and every inspection stay non-executing, and no
  DuckDB catalog is inspected.

## Compile refusals

A DuckDB emission reports only the blockers of the table below, and no other
`PIE-B10xx` detail (*derived*). A contract that breaks its schema is still
`INPUT_REJECTED` with `emission_contract_schema` and has no blockers.

- Rules 1–29, with rule 3a after rule 3, rules 7a and 7b after rule 7
  and rules 8a and 8b after rule 8, are checked together. The document lists one blocker for each rule
  that fails, in rule order, and none for a rule that holds.
- A rule that fails at several sites reports the first one only: source and
  stage sites in source order (path, line, column), source fields in shape
  order, and premises in contract order (`environment`, then each source's
  `premises`, in `sources` order).
- A rule whose subject is absent holds: rule 7a needs an aggregate, 7b a
  `group by`, 8a an `order by`, 8b a `Text` literal,
  rule 8 a `where` or a `having`, rule 13 those or a computation, rule 14 a
  parameter read, and rules 21–29 a
  contract entry for the read source. Rule 8 reports the first failing
  site, the `where` before the `having`; rule 8b the first literal in
  source order; rule 9 the declaration of the first parameter, in header
  order, that is optional, of another type or read nowhere, else the
  statement.
- When the plan is unavailable, rule 5 reports at the plan's first blocker,
  and rules 6–29, 7a, 7b, 8a and 8b included, are not checked.
- A statement whose [stages](#multiple-stages) the builder reaches and
  refuses, and that one stage refuses too, reports one blocker for the
  refused node, at that node's own site: the innermost expression that is
  not admitted, or else the aggregate call, the `group by` key, the
  `order by` key, the window call or the JOIN clause. Its rule is that of
  the clause that holds it: 7 for a result field, a `let` value or a
  window's other values, 7a for an aggregate's argument or call, 7b for a
  key, 8 for a `where`, `having` or `qualify`, 8a for an `order by` key,
  8b for a `Text` literal that holds NUL, 5 for a window's own form and a
  JOIN, and 16 when the stages exceed `nodes`. Rules 5, 7 and 8 then
  report nothing else for the statement's stages; rules 9–29 are still
  checked. A single query without a window, a `let` or a computed value keeps
  the one-stage blockers where the first of them has that rule: they can name a
  second clause that is refused. Otherwise the first would name a clause that
  the stages take, such as a JOIN beside a refused result field.
- When the plan is available but rule 5 fails at a stage beyond the shape,
  such as a derived source or a set operation, rules 6–29 are still checked
  on the plan. A field read through that stage is not a direct read of a
  source field, so rules 7, 7b and 8a may fail at it too; rule 5 names the
  cause. A field read through a JOIN, admitted or refused, is a direct read of its source's field, so a statement whose only
  refused stage is a JOIN reports rule 5 alone, beside the rules that fail
  for other reasons, such as rule 18 for an unfulfilled single-match
  obligation.
- Under `bind-safe` a literal is a parameter, which rules 5, 7 and 8 refuse
  too. So these can stand beside rule 3 for a statement that `preserve` admits.
- Rule 16 counts the nodes of the SQL AST that the adapter will build, from
  the plan and before anything is built, as the existing emitter counts them
  before it builds a query, so it is one of rules 1–29. A built AST with
  another count does not correspond to the plan (rule 30).
- Only when rules 1–29 all hold is the SQL built, verified, rendered and put
  in its document; then the first of rules 30–34 that fails is the only
  blocker.

"Existing" names the suggestion text that the other targets give the same
detail today. A suggestion "by the premise rule" is the existing text for
that premise detail with the DuckDB value of the premise table in it.

| # | Code | Detail | Fails when | Site | Suggestion |
| ---: | --- | --- | --- | --- | --- |
| 1 | `PIE-B1005` | `declared_scope_conflict` | Two declarations of one premise key in one scope have different values | The later declaration | Existing |
| 2 | `PIE-B1003` | `target_release_mismatch` | `target.release` is not `"2.0.1"` | None, as today | `the reviewed duckdb release is "2.0.1"` |
| 3 | `PIE-B1003` | `literal_policy_not_admitted` | The literal policy is not `preserve` | The statement | `DuckDB emission takes --literal-policy preserve only` |
| 3a | `PIE-B1003` | `rewrite_rules_not_admitted` | `--rewrite-rules` ([rewrite rules](../language.md#rewrite-rules)) is `v1` | The statement | `DuckDB emission does not take --rewrite-rules v1; leave the option out, as its rules are reviewed for PostgreSQL 18.7` |
| 4 | `PIE-B1003` | `premise_not_admitted` | An `identifier_case`, `row_security`, `session_sql_mode` or `session_time_zone` premise is declared | The declaration | `remove this premise; the DuckDB route does not use it` |
| 5 | `PIE-B1003` | `query_shape_not_admitted` | The plan is unavailable at another clause, or the statement has a stage beyond those of the relational shape above, a JOIN that the JOINs row does not admit included | The first such stage, an admitted JOIN excepted: a refused `where` of `any(...)` before or between the JOINs at its test, any other `any(...)` at the `any(...)` itself | `DuckDB emission admits duckdb.arrow source reads joined by cross joins or by inner, left, right or full joins with any where test in on, such as inner join customers on orders.customer_id == customers.id, then where, group by, having, select, order by and limit; asof joins take a backward time test and optional equality keys, of matching Decimal precision and scale. Write a read of a relation let that takes fields of the outer row as any(...), and try simple projections in each block of a window, set operation or derived relation` |
| 5 | `PIE-B1003` | `order_by_evidence_missing` | The plan is unavailable, and its first blocker is an `order by` key without a known type, such as `None is None` | The key, or the `order by` | `without GROUP BY, a key must be an input field, an expression, a let name or a SELECT output, with every part of a known type that orders` |
| 6 | `PIE-B1003` | `source_count_not_admitted` | The statement reads no physical source and has no admitted VALUES plan | The statement | `read one or more duckdb.arrow sources; the DuckDB route runs one query over the Arrow tables passed to execute()` |
| 7 | `PIE-B1003` | `select_expression_not_admitted` | A result field is neither a direct read of a source field (of a `group by` key, when the statement groups or aggregates), an aggregate call nor an admitted computation as the projection row above states | The result field; in stages the refused node | `select source fields directly, or group by keys and aggregates of fields, such as select: customer, total = sum(amount), or add, subtract or multiply Int and Float values, one at least a field or key, such as net = price - discount; for a scalar projection use a supported call such as year(day) or len(note); write a value that is no column, literal or arithmetic between an exact number and a Float as two comparisons, such as low <= abs(n) and abs(n) <= rate` |
| 7a | `PIE-B1003` | `aggregate_not_admitted` | An aggregate is outside [Multiple stages](#multiple-stages) and is not `count()`, `count(f)`, `count_distinct` of one or more direct fields, `sum(f)` of an `Int`, `Float` or `Decimal` field, `avg` of a `Decimal` value, a [floating aggregate](#floating-aggregates), or `min(f)` or `max(f)` of an `Int`, `Float`, `Date`, `Timestamp`, `Instant` or `Decimal` field, over a direct read of a source field | The aggregate call | `use count(), count(field), count_distinct of fields, sum or avg of an Int, Float, Decimal or Duration field, Float variance, pvariance, stddev or pstdev, or min or max of an Int, Float, Decimal, Date, Timestamp, Instant or Duration field. For conditional totals use sum(o.amount for o in group if o.paid). For ordered values use first, last or string_agg with order by` |
| 7b | `PIE-B1003` | `group_key_not_admitted` | A `group by` key is not a direct read of a source field, nor in [stages](#multiple-stages) a value of a key type that an earlier block or `let` computes | The key | `group by source fields, such as group by customer; to group by a computed value, name it with let or select it in an earlier query and group by that name; DuckDB project SQL groups by no Bytes or Json value` |
| 8 | `PIE-B1003` | `filter_predicate_not_admitted` | The `where` or the `having` is not built as the predicates row above states | The `where`, or the `having` | `compare fields or selected outputs with literals or query parameters of the same type, or numbers of any two types, and join the tests with and, or and not, such as where amount >= min_amount and note is not None; write a value that is no column, literal or arithmetic between an exact number and a Float as two comparisons` |
| 8a | `PIE-B1003` | `order_key_not_admitted` | An `order by` key is outside the forms allowed under [Admission](#admission) | The key | `order by a source field, a SELECT output or an expression that select admits; DuckDB project SQL orders by no Bytes or Json value` |
| 8b | `PIE-B1003` | `text_literal_nul_not_admitted` | A `Text` literal that the statement reads holds NUL | The literal | `remove NUL from the Text literal; DuckDB emission writes no NUL into SQL text` |
| 8c | `PIE-B1002` | `decimal_scale_limit_exceeded` | The exact result of a `Decimal` `+`, `-` or `*` has more than 38 decimal places | The result field; in stages the refused node | Existing |
| 7–8a | `PIE-B1004` | `decimal_digits_limit_exceeded` | A `Decimal` quotient, `round` with a mode, `median` or `quantile` takes by its types alone [more digits than DuckDB computes in](#arithmetic). Its rule is that of its clause | The operation, or the fraction of the `quantile` | `DuckDB computes a quotient, an average and a round with a mode in whole numbers of at most 38 digits, and here the decimal places alone take more. Round an operand first, such as a / round(b, 4), or keep fewer places, such as round(a / b, 6)`; for a `median` or a `quantile` a text with its own limit |
| 9 | `PIE-B1003` | `parameter_not_admitted` | A declared parameter is not `Int`, `Text`, `Bool`, `Float`, `Date`, `Timestamp`, `UUID` or `Decimal(p, s)` with `p` at most 38, or the SQL would hold no read of it: nothing reads it, or each read stands in a part that another rule refuses, which that rule reports beside this one | The parameter declaration, or the statement | `declare Int, Text, Bool, Float, Date, Timestamp, UUID or Decimal(p, s) parameters, p at most 38, and read each one where this target takes a literal of its type` |
| 10 | `PIE-B1003` | `field_type_not_admitted` | A field of a read source is not established as `Int`, `Text`, `Bool`, `Float`, `Date`, `Timestamp`, `Instant`, `UUID`, `Bytes`, `Json` or `Decimal(p, s)` with `p` at most 38, optional or not | The source field | `DuckDB emission reads Int, Text, Bool, Float, Date, Timestamp, Instant, UUID, Bytes and Json fields and Decimal(p, s) fields with p at most 38` |
| 10 | `PIE-B1003` | `enum_storage_not_admitted` | A field of a read source is an `enum` | The source field | `A DuckDB project has no storage for an enum: declare the field as Text and test its labels with a check.` |
| 11 | `PIE-B1005` | `target_profile_conflict` | As on the other targets | As today | Existing |
| 12 | `PIE-B1006` | `requirement_profile_conflict` | As on the other targets | As today | Existing |
| 13 | `PIE-B1004`; `PIE-B1005` | `operator_environment_premise_missing`; `operator_environment_premise_mismatch` | The statement-scope premise is missing; it has another value than `"builtin_only"` | The statement | By the premise rule |
| 14 | `PIE-B1004`; `PIE-B1005` | `parameter_protocol_premise_missing`; `parameter_protocol_premise_mismatch` | The statement-scope premise is missing; it has another value than `"duckdb_prepared"` | The statement | By the premise rule |
| 15 | `PIE-B1007` | `parameter_occurrence_limit_exceeded` | The placeholders that the SQL writes, one for each entry of `parameter_uses` and so with the repeats of the `Float` checks, exceed the `parameters` limit | The statement | Existing |
| 16 | `PIE-B1007` | `generated_structure_limit_exceeded` | A read source or the result has more columns than the `columns` limit, or the SQL AST that the adapter will build has more nodes than `nodes`, counted from the plan | The statement | Existing |
| 17 | `PIE-B1006` | `requirement_conflict` | As on the other targets | As today | Existing |
| 18 | `PIE-B1006` | `requirement_enforcement_missing` | As on the other targets | As today | Existing |
| 19 | `PIE-B1001` | `source_family_mismatch` | A read source is not a `duckdb.arrow` source | The source | Existing |
| 20 | `PIE-B1001` | `source_mapping_missing` | A read source has no contract entry | The source | Existing |
| 21 | `PIE-B1001` | `contract_fields_mismatch` | The entry does not describe every shape field once, in shape order; `related` lists each field that is not at its place there, beginning with the first one left out or out of order | The source | Existing |
| 22 | `PIE-B1001` | `source_identifier_unrepresentable` | `relation.namespace` is not `"arrow"` | The source | `use the relation namespace "arrow"; the DuckDB route reads registered Arrow tables` |
| 23 | `PIE-B1001` | `contract_relation_mismatch` | `relation.name` is not the connector's key | The source | `make the contract relation name equal the duckdb.arrow key` |
| 24 | `PIE-B1001` | `row_domain_premise_missing` | The premise is missing or not `true` | The source | Existing |
| 25 | `PIE-B1001` | `read_only_premise_missing` | The premise is missing or not `true` | The source | Existing |
| 26 | `PIE-B1004`; `PIE-B1005` | `client_encoding_premise_missing`; `client_encoding_premise_mismatch` | The premise is missing; it has another value than `"UTF8"` | The source | By the premise rule |
| 27 | `PIE-B1002` | `contract_nullability_mismatch` | A field's `nullable` does not fit the field | The source field | The text of every target: what to set in the contract, and that `pietto contract draft --replace NAME` writes the entry again |
| 28 | `PIE-B1002` | `contract_storage_mismatch` | A field's `storage` or `domain` is not its logical type's row of the representation table | The source field | The same, with the DuckDB column of the [contract values](../project-package.md#emission-contract-values) |
| 29 | `PIE-B1005` | `field_domain_premise_mismatch` | A field premise disagrees with the field's `domain` | The source field | Existing |
| 30 | `PIE-B1008` | `internal_plan_ast_correspondence` | The SQL AST breaks a rule of [SQL](#sql) or does not correspond to the plan | None | Existing |
| 31 | `PIE-B1007` | `sql_byte_limit_exceeded` | The rendered SQL exceeds `sql_bytes`. When its literals alone exceed it, the SQL is not rendered, and this is the only blocker, whatever rules 1–29 say. The literals of outputs that the SQL drops because nothing reads them do not count. A statement whose shape the rules refuse has no SQL; there every `Text` literal of the plan counts | None | Existing |
| 32 | `PIE-B1008` | `internal_artifact_correspondence` | The artifact verifier refuses the document | None | Existing |
| 33 | `PIE-B1007` | `artifact_byte_limit_exceeded` | The public document exceeds `artifact_bytes` | None | Existing |
| 34 | `PIE-B1008` | `internal_lineage_mismatch` | The plan and the statement's [column lineage](lineage-v1.md#check-in-project-emission) name different source fields for one output | The statement | Existing |

The suggestions are those the owner agreed to for B2 (PL.47, PL.50): those of
rules 5 and 7, the only DuckDB texts that said "yet", drop it, and those of
rules 5 and 7–10 name the forms B2 opens. Tier 2 rewrites those of rules 7,
7a, 9 and 10 to name the types and the arithmetic it opens, which the owner
approved as previewed (PL.47, D79.26); and it
rewrites those of rules 5, 6 and 22 for several sources and their JOINs,
which the owner approved as previewed (PL.47, D79.29). Rule
16 counts the nodes of every form: the statement and its relation, a value
and a label per column, one `DISTINCT` node when present, each aggregate's
argument reads and each operand of a computation, a read per group key, one node per logical
operator, comparison, range, list, scalar call, null test, read, literal and placeholder of the `where`
and the `having`, a key and its value per `order by` key, the limit, and per
JOIN the JOIN, its relation and the nodes of its `on` as a predicate.
A backward asof JOIN includes the generated `and not any` and its
predicate in that count.

PostgreSQL and MySQL emission of a `duckdb.arrow` source is BLOCKED with
`PIE-B1001` `source_family_mismatch` where those emitters place that detail
today, among their other blockers in their existing order; DuckDB emission of
a `postgres.table` or `mysql.table` source is rule 19.

`compile_query` raises `CompileRejected` with the BLOCKED document, and
`compile_sql` returns it, byte for byte what the command prints. A verified
document's bytes come only from the adapter; a live query is built only from
a VERIFIED document, and a forged one is refused (`PIE-B1008` at emission,
`PIE-R1004` when it would become an execution).

## Pin facts

The DuckDB facts this page relies on were first observed offline on CPython
3.13.13 in the authorized probe environment, against `duckdb` `2.0.0` and
`pyarrow` `26.0.1`, on 2026-11-10, and observed again on `2.0.1`
([below](#duckdb-201-pin-facts-d7932)). The raw outputs are owner-held working
records outside Git. CPython 3.12 comes from the packaging lane and natural CI.

- **Identity.** The cached `duckdb-2.0.0-cp312-abi3-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl`
  with sha256 `ab51ec57d329d6f3df37c0287b55d71c3fc07bb54b61d1afed09104f953b1431`
  is the archive whose `RECORD` equals the installed one apart from the
  installer's `INSTALLER` and `REQUESTED` lines; all 68 hashed `RECORD`
  entries match the installed files. Every loaded `duckdb` and `_duckdb`
  module file is owned by exactly `duckdb` `2.0.0`. `import duckdb` loads no
  PyArrow, NumPy or pandas. The engine reports `v2.0.0`, source id
  `d54cbbe3df` and platform `linux_amd64`, with `core_functions`, `icu`,
  `json` and `parquet` statically linked.
- **Lock.** Set in the table's order, every value succeeded and every row of
  both read-back lists read back as stated. After the lock, 200 statements
  were tried: on each of the 20 settings, `SET`, `SET GLOBAL`, `SET SESSION`,
  `SET LOCAL`, `RESET`, `RESET GLOBAL`, `RESET SESSION`, `RESET LOCAL` and
  `PRAGMA name = value` with another value, and `SET` through a `cursor()`.
  All 200 failed: 160 with `Cannot change configuration option ""<name>"" -
  the configuration has been locked`, naming the setting, and the 20
  `SET LOCAL` and 20 `RESET LOCAL` with `SET LOCAL is not implemented.` and
  `RESET LOCAL is not implemented.`. All 170 rows of `duckdb_settings()` read
  back unchanged.
- **Cursors.** A `cursor()` of the locked connection read back
  `python_enable_replacements` and `enable_progress_bar_print` as `true`,
  their defaults, while the connection read `false`; this is why the route
  never runs anything through a cursor.
- **No extension, file or network effect.** `INSTALL httpfs`,
  `FORCE INSTALL httpfs` and `INSTALL spatial FROM community` failed with
  `Cannot access directory "…/.duckdb/extensions/v2.0.0/linux_amd64" - file
  system operations are disabled by configuration` (the directory under the
  empty `HOME`), and `LOAD httpfs` and a `LOAD` of a file path with
  `Loading external extensions is disabled through configuration`. The
  functions of absent extensions (`st_point`, `read_xlsx`, `sqlite_scan`,
  `iceberg_scan`, `delta_scan`) failed with a catalog error naming their
  extension; the 1,161 names of `duckdb_functions()` were the same before and
  after these attempts and include none of them. `duckdb_extensions()` fails
  with the same directory refusal as `INSTALL`, so the loaded extensions
  cannot be read back. Reading, globbing, copying, attaching or exporting a
  file or an `https://` URL failed with `Cannot access file` (or
  `directory`) `"…" - file system operations are disabled by configuration`,
  through SQL and the Python relation API alike. The cells ran in a network
  namespace with no interface but `lo`, in empty `HOME`, `TMPDIR` and working
  directories, which stayed empty, so these are observed refusals, not a
  proof that no attempt exists.
- **No caller-frame scan.** A local Arrow table in the calling frame is not
  found (`Table with name probe_tbl does not exist!`); `register`,
  `unregister` and `from_arrow` still work after the lock.
- **No spill.** A sort larger than a 48 MiB limit failed with
  `OutOfMemoryException` (`no temporary directory is specified`) and wrote no
  file, while the same sort under the defaults spilled into `.tmp` in the
  working directory.
- **Lazy reads.** A registered table that wraps a NumPy array is read when the
  statement runs, so a change after `register` is visible; the capture copy
  is what keeps the snapshot.
- **Invalid UTF-8 read.** A registered table whose `string` column holds
  invalid UTF-8 was read on a default and on a hardened session, with the
  same results. Through `execute(...).fetchall()` the fetch failed (`Invalid
  unicode (byte sequence mismatch) detected in value construction`), and
  `register()` on the same connection then raised `ResourceInUseException`
  (`connection has an unfinished result from execute()`). Through
  `sql(...).to_arrow_table()` nothing failed: DuckDB returned both rows as
  `string` with the invalid bytes unchanged, the result passed `validate()`
  and failed `validate(full=True)`, only PyArrow's later `to_pylist()` raised
  `UnicodeDecodeError`, and `register()` then worked. On the cells' unfiltered
  projection (`select s from bad`), read through `register`, `sql(...)` and
  `to_arrow_table()`, DuckDB checked no UTF-8; the route's filtered,
  parameterized read was not observed. Step 4 of the [capture](#capture),
  with its full validation, is the route's only UTF-8 check by design. The two paths did not
  fail alike, so this is no reason for step 3 of the session to use the
  relation API. Its reasons are that `execute(...).to_arrow_table()` warns,
  and that an unfinished result could not reach another attempt anyway,
  because each attempt has its own connection.
- **Copy measure.** `Table.nbytes` counts only a slice's referenced range
  (620 bytes for 10 rows of a 100,000-row table whose buffers hold 6,200,004);
  `pa.concat_arrays` of a column's chunks gave buffers disjoint from the
  caller's, with only the 4-byte final string offset beyond `nbytes`, while
  `combine_chunks` of one chunk shared the caller's buffers and
  `Array.copy_to` copied the whole parent buffer. S04 chooses the copy and
  verifies it.
- **Values.** Invalid UTF-8 passes `Array.validate()` but fails
  `validate(full=True)`; `-0.0` keeps its sign bit through projection, filter
  and `to_arrow_table()`.
- **NUL.** On 2026-11-11, before the route admitted NUL, in the same
  environment: `Text` values with a NUL at the start, in the middle or at the
  end, values of only NUL (1, 3 and 40 of them), values of at most and of
  more than 12 bytes, multibyte text, `""` and NULL went through the route's
  own settings, copy and statement bytes (the projection and the filtered
  `<>` form), `to_arrow_table()`, the result binding and the batches, in one
  chunk and as 6,000 rows in three and four chunks, and came back with every
  byte and code point; `strlen` and `length` counted them all. Written into
  DuckDB storage (`CREATE TABLE ... AS` from the registration, and `INSERT`
  with a bound `str`), they read back unchanged; `=` and `<>` against a bound
  `str` parameter, with and without `CAST(... AS VARCHAR)`, `DISTINCT`,
  `GROUP BY` and an equality join all agreed with a Python oracle, so `'a'`,
  `'a\0'` and `'a\0b'` stayed distinct. B1 compared no `Text` (it projected
  it only), so these comparisons described the engine, not a route form.
  B2 compares `Text` reads with `Text` literals and parameters; a bound
  parameter may hold NUL, and only a literal that holds NUL is refused
  (rule 8b).
- **SQL form.** The form of [SQL](#sql), registered as `pietto_arrow_0`
  under the settings above, agreed with a Python oracle written before the run
  for each of the six operators and the parameters -2^63, -1, 0, 7 and
  2^63-1 over a table with a NULL key; an input-row permutation gave the same
  bag, the relation API emitted no warning, and a 4,096-column projection
  ran.

### DuckDB 2.0.1 pin facts (D79.32)

D79.02's install probe for `2.0.1` ran offline on 2026-11-25 on CPython
3.13.13 and 3.12.13, against `duckdb` `2.0.1` and `pyarrow` `26.0.1` from the
lock, each probe in its own process with empty `HOME`, `TMPDIR` and working
directories, the extension and file cells in a network namespace with no
interface but `lo`; the same probe ran on `2.0.0` beside it. It is not
qualification evidence; preregistration v8's run is (every unit accepted on its
first attempt on 2026-11-27), and for the native engine of `0.2.4`
preregistration v10's (its one unit accepted on its first attempt on
2026-12-09). Its raw outputs are owner-held working records
outside Git.

- **Identity.** The installed `duckdb` `2.0.1` (`cp312-abi3`,
  manylinux_2_27/2_28 x86-64, sha256
  `39ffeb136abed770a496e5592a464f18a07b1543e7ddb1ff6453215e179f1647` in the
  lock and the `arrow-ready` allowlist) has 68 hashed `RECORD` entries, all
  matching the installed files, and owns the loaded `duckdb` and `_duckdb`
  module files. `import duckdb` loads no PyArrow, NumPy or pandas. The engine
  reports `v2.0.1`, source id `8d78114e90` and platform `linux_amd64`, with
  the same four extensions statically linked. The metadata still has no
  `License` field, and its MIT classifier is unchanged.
- **Settings.** `duckdb_settings()` has 167 rows, where `2.0.0` had 170.
  `2.0.1` drops `delim_join_as_cte`, `error_on_division_by_zero`,
  `experimental_metadata_reuse`, `force_column_metadata_reuse`,
  `legacy_disable_null_type`, `logging_storage`,
  `regex_match_operator_semantics` and `table_function_identifier_conversion`,
  none of which the route sets; it adds `logging_sink`, with the value
  `memory` that `logging_storage` had, `http_retry_quota_throttled`,
  `http_retry_throttled_wait_ms`, `parquet_can_have_nan` and
  `parquet_use_page_index`; and the default of `allow_extension_repositories`
  becomes `hosts`, where it was `undecided`, which the route sets to
  `forbidden` and reads back. The route therefore reads back `logging_sink`
  where it read `logging_storage`; with the old name every attempt failed
  with `PIE-R2006` `session_setting_mismatch`, since a read-back row that the
  engine lacks is refused.
- **Lock.** Set in the table's order, every value succeeded and all 36 rows
  of both read-back lists read back as stated. The 200 statements after the
  lock all failed as on `2.0.0`, 160 naming the locked setting and 40 with
  `SET LOCAL is not implemented.` or `RESET LOCAL is not implemented.`, and
  all 167 rows read back unchanged. A `cursor()` again reads
  `python_enable_replacements` and `enable_progress_bar_print` as `true`.
- **No extension, file or network effect.** Every `INSTALL`, `LOAD`,
  absent-extension function, file, glob, `COPY`, `ATTACH`, `EXPORT` and
  `https://` cell failed with the `2.0.0` message, the directory now
  `…/.duckdb/extensions/v2.0.1/linux_amd64`, and the three directories stayed
  empty. `duckdb_functions()` has 1,166 names, the same before and after:
  `2.0.1` adds `add_grammar_extension`, `remove_grammar_extension`,
  `duckdb_live_query_metrics`, `parquet_page_index` and
  `map_type_id_to_pg_oid`, and turns the macro `fmod` into a function. Under
  the route's settings `add_grammar_extension` and `remove_grammar_extension`
  fail because the configuration is locked, and `parquet_page_index` of a path
  fails as any file access does.
- **No caller-frame scan, no spill, `MAX_PARAMETERS`, values.** A caller's
  local table is not found; a sort beyond a 48 MiB limit fails with
  `OutOfMemoryException` and writes no file, while under the defaults it
  spills into `.tmp`; 262,144 positional parameters prepare and bind;
  `Table.nbytes` gives the same measures; and every statement that this page
  marks as observed on `2.0.0` and `2.0.1` gave the same result on both.
- **The native engine, from `0.2.4`.** The native build compiles DuckDB
  v2.0.1 (source id `8d78114e90`) into the wheel with the same four
  extensions, `core_functions`, `icu`, `json` and `parquet`, and the same
  144 collations as the `duckdb` package. Its `duckdb_functions()` on the
  route's connection has 1,164 names: it lacks the package's own
  `pandas_scan`, `python_arrow_scan` and `python_map_function` and adds the
  route's `pietto_capture`. Its `duckdb_settings()` has 164 rows: it lacks
  the package's `pandas_analyze_sample`, `python_enable_replacements` and
  `python_scan_all_frames`. Its other rows read as the package's, but for
  those that follow the environment, `async_threads` and
  `http_client_pool_capacity` the cores and `secret_directory` `HOME`, and
  `duckdb_api`, which reads `rust` where the package reads `python/3.13`.
  Preregistration v10's Rust probe, `pietto-execution`'s session witness,
  asserts the extensions, the collations and both counts.

### B2 pin facts (T00)

T00 was an offline probe that PL.47 allowed before Gate 0, for writing
specifications only; **it is not qualification evidence**, and B2's
qualification observes every cell again. It ran on 2026-11-15 on CPython
3.13.13 with `duckdb` `2.0.0` (`v2.0.0`, source id `d54cbbe3df`) and
`pyarrow` `26.0.1`, each process alone, with no network and empty home,
temporary and working directories, under B1's settings with a
`memory_limit` of 1 GiB. Its raw outputs are owner-held working records
outside Git.

- **Sums.** `sum` of a `BIGINT` is a `HUGEINT`, which reaches Arrow as
  `decimal128(38, 0)`. `CAST(sum(x) AS BIGINT)` was exact at 2^63−1 and
  −2^63 and after the running sum left that range and came back; a final
  sum outside it failed with `ConversionException` and no rows, and so did
  a grouped statement when one group did. On Arrow scans the plan kept
  `sum` at 3,000 and 1,048,576 rows. A `having` on another output that
  removed the out-of-range group gave the other rows correctly; the same
  group beyond an `ORDER BY ... LIMIT 1` still failed the statement.
- **Floats.** A `DOUBLE` `sum` or `avg` that overflows gives ±infinity, also
  with `ieee_floating_point_ops` false; the checked spelling above failed
  exactly on overflow. With `threads` 1 a `sum` of 1,048,576 values equalled
  Python's left fold in input order. `GROUP BY` and `DISTINCT` put `-0.0`
  and `0.0` in one class, showing the sign seen first, `min` and `max` too,
  and the two tie in `ORDER BY`. The SQL writes `+ 0e0` after such a value
  now, so that it is always `0.0` ([One zero](#sql)).
- **NULL.** `default_null_order` reads `NULLS_LAST`: NULL sorts last in
  both directions by default, and explicit `NULLS FIRST` and `NULLS LAST`
  hold for `Int`, `Text`, `Float` and `Bool`. NULL keys form one group.
  `false` sorts before `true`.
- **Collation.** `default_collation` reads the empty string, can be set
  before the lock, and after it every `SET`, `RESET`, `SET SESSION`,
  `SET GLOBAL` and `PRAGMA` change failed and left it unchanged. Under it,
  4,009 strings with NUL, multibyte text and long common prefixes ordered,
  grouped, compared and gave `min` and `max` in code point order, as with
  `COLLATE c`.
- **Names.** Quoted names compare without case. In `HAVING` and `ORDER BY`
  a bare name finds a select label first; in `WHERE` and `GROUP BY` a
  column. Qualified names and expressions find the column everywhere.
  Duplicate labels, equal or differing in case, are accepted.
- **Literals.** `1.5` and `-0.0` are `DECIMAL(2,1)`, and `-0.0` loses its
  sign; `CAST('<r>' AS DOUBLE)` kept 1,200 binary64 values, both zeros,
  subnormals and extremes included, bit for bit. Integers are typed by value
  (`INTEGER`, `BIGINT`, `HUGEINT`); `-9223372036854775808::BIGINT` fails,
  and `CAST(-9223372036854775808 AS BIGINT)` holds the value. A NUL inside a
  quoted literal is kept; outside one it is a `ParserException`.
- **Limit.** `LIMIT NULL` and a bound `None` mean no limit, and a bound
  `2.5` means 2; `LIMIT 9223372036854775808` fails. The rows chosen among ties at the
  boundary stayed the same for one input order and changed with another.
- **Parameters.** Bound values are typed by value; `CAST($n AS T)` kept
  every sample value of the four types, and also took values of another
  type. Placeholders must be numbered without gaps.
- **Capacity.** At 1,048,576 rows with 267,386,880 bytes of selected
  columns, ten query shapes ran under the 1 GiB limit in at most 0.34 s
  each; the largest whole-process peak, a full sort on a 235-byte `Text`,
  was about 1.40 GiB with the caller's table and the copy. Under B1's
  256 MiB that sort and a grouping on 1,048,576 `Text` keys failed with
  `OutOfMemoryException`. The copy's `nbytes` equals the selected columns'.

### Tier 2 pin facts (U00)

U00 was tier 2's offline probe, under the rules of T00 above and B2's
settings; **it is not qualification evidence**. It ran on 2026-11-17. Its
raw outputs are owner-held working records outside Git.

- **Types.** `date32`, `timestamp[us]` and `decimal128(p, s)` columns, `p`
  up to 38, registered as `DATE`, `TIMESTAMP` and `DECIMAL(p,s)` and came
  back from `to_arrow_table()` with the same Arrow types and values, both
  ends of each interval included; `min` and `max` kept the type, `count`
  gave `int64`, and `DESC NULLS FIRST` put NULL first. `timestamp[ns]`,
  `[ms]` and `[s]` registered as `TIMESTAMP_NS`, `TIMESTAMP_MS` and
  `TIMESTAMP_S`, a zoned `timestamp[us]` as `TIMESTAMP WITH TIME ZONE` and
  `date64` as `DATE`, and `decimal256` failed to register.
- **Temporal literals.** `CAST('2024-02-30' AS DATE)` failed with
  `ConversionException`, `'2024-01-01 24:00:00'` read as the next day and a
  seventh fractional digit was rounded away, so the adapter checks the civil
  spelling itself; a bare `'1970-01-01'` beside a `DATE` compared as a date.
- **Decimal literals.** Beside a `DECIMAL(p,s)` column, a literal cast to its
  own precision and scale compared exactly in every one of 17 cells that
  ran; a bare literal answered 3 of 21 cells wrongly, and a bound value cast
  to the column's type 7 of 22, by rounding. Four cells whose two types needed more
  than 38 digits together, such as a `DECIMAL(38,0)` column beside a literal
  of scale 1, failed with `ConversionException`, and so did one whose text
  had an exponent, which the grammar does not write.
- **JOIN keys.** An equality JOIN on `DOUBLE` keys matched `-0.0` with
  `0.0`, on a small table and on 50,000 rows.
- **Parameters.** A bound `datetime.date` is a `DATE`, a `datetime` without
  `tzinfo` a `TIMESTAMP` and one with it a `TIMESTAMP WITH TIME ZONE`; a
  `decimal.Decimal` is a `DECIMAL` of its own digits up to 38 and a `DOUBLE`
  beyond.

## Usability

| Spelling | Canonical form | Works with | Errors | Discoverability |
| --- | --- | --- | --- | --- |
| `source orders: Order = duckdb.arrow("orders")` in an explicit-module module | As written; `pietto fmt` keeps it byte for byte | `check --project`; `emit-sql --project --dialect duckdb`; `compile_sql`, `compile_all_sql`, `compile_query`; `execute(route="duckdb_arrow", access=DuckDBArrowInput(name="orders", table=t), premise=None)`, or with a tuple of inputs, one for each key that the query reads | Not one non-empty string literal: `PIE-S2306` `Invalid source connector arguments for duckdb.arrow`, except that an argument of unknown type reports only its own diagnostic, as for `mysql.table` (see [source connector](#source-connector)). A single file or legacy-flat project: `PIE-S2306` `Unknown source connector: duckdb.arrow`. Another dialect: `PIE-B1001` `source_family_mismatch`. An unsupported shape: `PIE-B1003` with a detail and suggestion above. An input that does not match: `PIE-R1002` `source_schema_mismatch`; too large: `capture_limit_exceeded` | The source connectors of the language guide, this page, the capability page's DuckDB subsection and the release notes |
| The existing `where`, `group by`, `having`, `order by` and `limit` clauses, aggregates, literals and parameters, and `+`, `-`, `*` and signs in the final projection, in a query or table over a `duckdb.arrow` source | As written; B2 adds no spelling, and `pietto fmt` is unchanged | `check --project`; `emit-sql --project --dialect duckdb`; `compile_sql`, `compile_all_sql`, `compile_query`; `execute(route="duckdb_arrow", access=DuckDBArrowInput(name="orders", table=t), premise=None, parameters={...})`, or with a tuple of inputs, one for each key that the query reads | A shape that B2 does not admit: `PIE-B1003` with a detail and suggestion of [compile refusals](#compile-refusals). An input beyond the limits: `PIE-R1002` `capture_limit_exceeded`. A sum outside signed 64 bits or a statement beyond `memory_limit`: `PIE-R3003`. A `Float` result outside binary64, or a product of non-zero `Float` values that underflows to 0: `PIE-R3003` `float_overflow` or `float_underflow` ([arithmetic](#arithmetic)). A bound value of another type: `PIE-R1006` | This page, the capability page's DuckDB subsection and the release notes |

## Shared-page hunks

These are historical edits from Phase79. The Python paths and original
limits here refer to the implementation at the time. See [Status](#status)
for current entry points and [Qualification](#qualification) for evidence.

S08 applied these to the shared pages at integration, one page at a time.

- `docs/spec/diagnostics.md`: the `PIE-R1001` row adds `premise=None` on
  `duckdb_arrow`; the `PIE-S2306` row names `duckdb.arrow`; the `PIE-B1001`,
  `PIE-B1003`, `PIE-R1002`, `PIE-R1004`, `PIE-R2002` and `PIE-R2006` rows
  name the new details above. The `PIE-R2001` and `PIE-R2002` rows already
  cover the selected route's PyArrow, so check 12 (see
  [execute API](#execute-api)) changes neither.
- `docs/execution.md`: a "DuckDB Arrow" route section (install, the input, the
  settings, the capture, the failures) and the support-matrix row. The three
  passages named under [execute API](#execute-api) state the `duckdb_arrow`
  order: the `execute()` entry and the attempt-open order of the errors
  section put PyArrow in `execute()` and the driver when the attempt opens,
  and the request-check paragraph adds the `duckdb_arrow`/`duckdb` pair,
  check 9 after `access`, and checks 12 and 13 after `limits` (*derived*).
  The class sentence (`RequestRejected` (PIE-R1xxx) means nothing connected)
  admits `PIE-R2001` and `PIE-R2002` from `execute()` on `duckdb_arrow`, and
  the `PIE-R2003` that `mysql_rows` and `postgres_adbc` already raise there.
- `docs/project-package.md`: `--dialect {postgres,mysql,duckdb}` and the
  DuckDB columns of the contract value and premise tables.
- `docs/language.md`: `duckdb.arrow` among the source connectors.
- `docs/capabilities.md`: its own "DuckDB local path" subsection.
- `docs/spec/project-cli-json-v2.md`: `duckdb` as a `dialect` value.

S04 gives the `execute()` docstring ("The driver and environment are checked
when the attempt opens") the same `duckdb_arrow` clause, and revises the
`RequestRejected` and `AttemptFailed` docstrings in
`src/pietto/execution/_errors.py` to match the revised class sentence.

B2's closeout T08 applied B2's hunks, one page at a time:

- `docs/spec/diagnostics.md`: the `PIE-B1003` row names the details of
  rules 7a, 7b, 8a and 8b in rule order; the `PIE-R1002` row the capture
  limits of [capture](#capture), their measure and their check order; the
  `PIE-R2006` row the `default_collation` read-back; and the `PIE-R3003` row
  a `sum` outside signed 64 bits and a statement beyond `memory_limit` on
  `duckdb_arrow`.
- `docs/execution.md`: the query, capture, session and failure items of its
  DuckDB Arrow route section and the native evidence of its support-matrix row.
- `docs/project-package.md`: the DuckDB part of the `operator_environment`
  row, which a DuckDB statement then needed only with a `where` or a
  `having`.
- `docs/capabilities.md` and `README.md`: the forms of the DuckDB local path,
  each capability row run once through `check --project` and
  `emit-sql --project --dialect duckdb` on T08's tree.
- `docs/roadmap.md`: the Third dialect paragraph and the DuckDB Arrow
  route's row of the Phase82 freeze ledger; `docs/status.md`: the sentence
  on B2. `docs/language.md` needs none: its `duckdb.arrow` paragraph defers
  to this page.

The second tier's types applied these with their code:

- `docs/project-package.md`: the DuckDB storages of `Decimal(p, s)`,
  `Timestamp` and `Date` in the table of emission contract values.
- `docs/language.md`: a paragraph under query header parameters on the
  DuckDB casts of `Decimal`, `Date` and `Timestamp` parameters and the
  literals beside such fields.
- `docs/execution.md`: the query item of its DuckDB Arrow route section.
- `docs/capabilities.md`: the type rows of the DuckDB local path, each run
  once through `check --project` and `emit-sql --project --dialect duckdb`
  on that tree, and its summary and support items.
- `README.md`: the DuckDB local path's summary.

The second tier's arithmetic applied these with its code:

- `docs/spec/diagnostics.md`: the `PIE-R3003` row names the two `Float`
  details and the underflow's hint on `duckdb_arrow`.
- `docs/execution.md`: the query and failure items of its DuckDB Arrow
  route section, and what its support-matrix row leaves unqualified.
- `docs/interop.md`: the sentence on what DuckDB SQL computes, which names
  the arithmetic.
- `docs/project-package.md`: the DuckDB part of the `operator_environment`
  row, which a DuckDB statement now needs with a `where`, a `having` or
  arithmetic in its final projection.
- `docs/capabilities.md`: the arithmetic rows of the DuckDB local path, each
  run once through `emit-sql --project --dialect duckdb` on that tree, and
  its summary, execution and support items.
- `README.md`: the DuckDB local path's summary.

The second tier's batch reading applied these with its code:

- `docs/execution.md`: the session item of its DuckDB Arrow route section
  and what its support-matrix row leaves unqualified.
- `docs/capabilities.md`: the execution and support items of the DuckDB
  local path.

The second tier's several inputs and JOINs applied these with their code:

- `docs/spec/diagnostics.md`: the `duckdb_arrow` part of the `PIE-R1002`
  row, the tuple of inputs, the names, the declared key check and the bytes
  over all inputs.
- `docs/execution.md`: the route's line in the overview, its support-matrix
  row, the request-check paragraph's input names, and the introduction,
  query, input and capture items of its DuckDB Arrow route section.
- `docs/capabilities.md`: the JOIN rows of the DuckDB local path, each run
  once through `check --project` and `emit-sql --project --dialect duckdb`
  on that tree, and its summary, execution and support items.
- `README.md`: the DuckDB local path's summary.

The second tier's closeout U08 applied these:

- `docs/spec/diagnostics.md`: the `PIE-R1002` row counts a column once for
  one source read twice, as for two sources with one key.
- `docs/execution.md`, `docs/capabilities.md` and `README.md`: the second
  tier's native evidence; on the capability page also its measured peak and
  the count of the `arrow-ready` cell's queries.
- `docs/roadmap.md`: the DuckDB Arrow route's row of the Phase82 freeze
  ledger; `docs/status.md`: the sentence on the second tier.

A repair after the second tier's publication applied this, which its types
had left out:

- `docs/spec/project-cli-json-v2.md`: the DuckDB `tag`s `Decimal`, `Date`
  and `Timestamp` of `parameters`, their `physical_type`s and casts, and
  DuckDB's `server_index` and repeated `Float` operands in
  `parameter_uses`.

## Open items

This table records the decisions at the time of Phase79.

| Item | Owner | Latest point |
| --- | --- | --- |
| The D79.01 refusal mapping, the D79.04 `-0.0` admission and this page's *derived* rows, stated as inform: the `arrow` namespace; the storage and domain spellings; the premises and `premise_not_admitted`; the domain check at capture, and examining only the table fields that source fields name; Pietto-owned identifiers; admitting `--all` and `compile_all_sql`; `MAX_PARAMETERS` 65,535 in place of the DuckDB value that D79.05 expected; `columns` 4,096, the MySQL value; the settings beyond D79.06 (`allow_extension_repositories`, `allow_persistent_secrets`, the two progress-bar settings and the four `arrow_*` settings) and the fixed `threads` 1 and `memory_limit` 256 MiB; the closed order of compile refusals with its reused details, including the codes outside D79.01's list (`PIE-B1002`, `PIE-B1004` to `PIE-B1008`, and `PIE-R2001`, `PIE-R2002` with the existing driver details) | The lead | Before this page binds. Closed: stated to the owner on 2026-11-11, before S01 bound and S04 sealed; they stand with this page's derived items (D79.12; the B1 audit's [route deferrals](../phases/phase-79/completion-audit.md#route-deferrals-due-at-b1)) |
| Whether `duckdb.arrow` changes the built-in catalog (D76.12) | The lead, at S02 | Before the B1 batch push. Closed before that push: it does not, since no input of the extension's language sync changes, so B1 needs no extension sync (D79.16) |
| The release-note fragment `79-s01-duckdb-arrow-route.md` describes B1 as the batch delivers it. Each later slice checks and edits its own lines there and adds no second B1 fragment: S03 the emission and blocker lines, S04 the execute, capture and session lines, S05 the install and pin line, S07 the qualified platforms after S06. The batch audit compares the fragment with this page | Each slice; the batch audit | Before each slice seals; the B1 batch audit. Closed: the batch audit of 2026-11-14 compared the fragment with this page and found one low, the sentence on PostgreSQL and MySQL output, which the first documentation commit after the push scoped to this route |
| B2's *derived* rows, stated as inform: the `Float` group key, `avg(Int)` and `sum` and `avg` of a `Float` left refused, the `Text` literal with NUL refused, predicates limited to comparisons of a read with a literal or a parameter (no comparison of two reads or of an `Int` with a `Float`, and no bare `Bool` test), a unary `-` on a number literal admitted as a signed literal since the project has no constants, the read-back of `default_collation` in place of `COLLATE`, qualified names, the literal and parameter spellings, the new `physical_type` values, the check order of the capture, no limit on the number of group keys, and T02's document columns of group keys and aggregates ([SQL](#sql)) | The lead | Before T02 seals. Missed: T02 sealed first. The lead's status report to the owner of 2026-11-16 named the item overdue and listed part of it, and by the lead's record the lead stated the list to the owner at about 08:30Z that day, before B2's batch Gate 2 (the [B2 audit](../phases/phase-79/b2-completion-audit.md#route-items-due-at-b2)). Settled: recorded by D79.31 in the [decision record](../decisions.md), before the `0.2.2` release commit |
| B2's release-note fragment `79-t02-duckdb-grouping.md`, which T02 writes, since T01 changes nothing a program can observe. T03, T04, T05 and T08 check and edit their own lines there, and B2 adds no second fragment. B2's batch audit compares the fragment with this page | Each slice; B2's batch audit | Before each slice seals; B2's batch audit. T08 compared the fragment with this page, found no rule that differs, and added the links to the capability page and the execution guide and the qualified platforms |
| Moving each row of the B2 section, which T01 wrote at the end of this page, into the sections above as its code lands | T02–T05; T08 checks | Before each slice seals; T08. Closed: T02–T05 moved their rows, and T08 moved the usability row, the T00 facts and these items and removed the section |
| Tier 2's *derived* rows of its types, stated as inform: the storage spellings `arrow_date32`, `arrow_timestamp_us` and `arrow_decimal128` with its `precision` and `scale`; the civil spellings that `Date` and `Timestamp` literals must have; a literal beside a `Decimal` cast to its own precision and scale, within 38 digits beside the field; a `Decimal` parameter sent as its canonical text; the `physical_type` values `duckdb_date`, `duckdb_timestamp` and `duckdb_decimal`; a `having` that compares tier 1 types only; and the rewritten suggestions of rules 7a, 9 and 10 | The lead; the owner for the suggestions (PL.47) | When the owner has seen the suggestions, before they bind. Closed: the owner approved the suggestions as previewed on 2026-11-17, and the lead stated the *derived* rows in that preview (D79.26) |
| The second tier's arithmetic: the check of a `Float` `+`, `-` or `*` that overflows, which fails with `float_overflow` where DuckDB returns an infinity, and the place of the underflow's hint, which the [diagnostics](diagnostics.md) page and this page give while the failure's text stays that of any `PIE-R3003`; the range proof for `Int` arithmetic, where DuckDB was observed to fail on overflow, and refusing an `Int` sign and a constant; and the texts of rules 7, 7c and 9 and of the two checks | The owner (the overflow, the hint and the texts, PL.47); the lead (the range proof and the refusals, stated to the owner) | Before the second tier's texts bind and before its first push. Closed: the owner chose the overflow check and the hint's place (D79.18), and the lead the range proof and the refusal design (D79.25), on 2026-11-17; the owner then approved the texts as previewed, the hints in the words of the SQL's `error()` messages (D79.26) |
| The second tier's new and rewritten texts that a program or person sees: the suggestions of rules 5, 6 and 22; a refused JOIN reported by rule 5 alone, where rules 6, 7, 7a, 7b or 8 joined it before, while a parameter read in its `on` and a `Text` literal there that holds NUL are still reported by rules 9 and 8b; the *derived* refusal of one source read twice, which D79.19 names as a shared input beside two sources of one key; the declared key check of the capture under `source_key_duplicate`; the batch reading, which restates D79.10 and D79.14: the `OSError` cause, the `reader` cleanup step, the `transaction` of an attempt that ends before the reader's end, `UNKNOWN` where the first tier left `COMMIT_ACK`, the batches delivered before a statement fails at a later one, and a batch's charge with its validity bitmaps, which moves the `max_bytes` and `batch_bytes` boundaries; and, stated as inform, the *derived* rows of a `Float` JOIN key that matches `-0.0` with `0.0` and a NULL key that matches nothing, of an arithmetic value's nullability from its operands' declarations and `left join`s only, of a signed literal as an operand of arithmetic, and of the interrupt sent again while the reader is open | The lead; the owner sees them before they bind (PL.47) | Before they bind: D79.27 and D79.28 record them as the lead's, pending the owner's view, and the one source read twice is the owner's to settle. Closed: the owner passed them as previewed on 2026-11-17, so D79.27 and D79.28 bind, and chose to admit one source read twice (D79.29) |
| The second tier's Gate 1 answers that this page cites (Q1 B with T1, Q2 A, Q3 A and Q7 (b)) and the restatement of D79.10 and D79.14 for batches are not yet in the [decision record](../decisions.md) or the [Phase79 route](../phases/phase-79/route.md): the lead records them, and the route gains its second-tier section | The lead | Before the second tier seals. Closed: D79.17–D79.24 record the answers, D79.27 and D79.28 how this page lands them and the restatement, and the route has its second-tier section |
| The `duckdb_arrow` part of the `PIE-R1002` row of [diagnostics](diagnostics.md): a tuple of inputs, a repeated, missing or extra name and a broken declared key under `source_key_duplicate`, and the bytes counted over all inputs | The second tier's one writer of that page | Before the second tier's push. Closed: the batch's records synchronised the row |
