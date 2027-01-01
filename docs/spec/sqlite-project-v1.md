# Pietto SQLite Project Mode v1

## Status

Pietto 0.2.10 emits SQL for SQLite 3.53.2 from a schema 2 or 4 project.
See [admission](#admission) for project queries, [single files](#single-files)
for the smaller single-file language and [change reports](cli-json-v1.md#emit-change)
for SQL that Pietto never runs.

The alpha [`sqlite_file` route](#execution) executes compiled project
queries on one existing file. Install `pietto[arrow]==0.2.10`. Even a
query that reads only [literal rows](#literal-relations-and-projected-inputs)
needs a checked file. The route limits the file and its WAL to 128 MiB
together. Review the [file checks and side effects](#attempt) before use.

| Question | Scope in 0.2.10 |
| --- | --- |
| Which engine does the contract name? | SQLite `3.53.2`. Any other release, including `3.53.1`, gives `PIE-B1003` `target_release_mismatch` at emission. |
| Which builds does Pietto check? | The [support matrix](support-matrix-v1.md#targets-and-accepted-releases) gives the source ID and compile options for the SQL tests and the wheel. |
| What does execution require? | Linux x86-64, the wheel's exact SQLite build and `pyarrow==27.0.0`. See [execution routes](support-matrix-v1.md#execution-routes) for qualification on CPython 3.13.13. |
| What does the route check? | `execute()` checks the Linux x86-64 target and the linked SQLite release, source ID and all compile options. A mismatch gives `RequestRejected` with `PIE-R2002` `engine_build_mismatch` before opening the requested file. It does not select the interpreter's `sqlite3`. |

The [qualification record](#qualification) gives the limits of the native
tests and saved PostgreSQL comparisons. A successful SQL emission does
not check a database file, establish the execution platform or qualify
another SQLite build. An older SQLite can give other rows. For example,
3.46.1 loses rows of an `inner join` on `same_value` that stands
after a `right join`, where the compared column has an index.
Observations about earlier SQLite releases below explain why Pietto
emits particular SQL forms. Each observation applies to the release named.

From the freeze release `0.2.3`, the emission side changes only as the
[compatibility policy](compatibility-policy-v1.md) allows: the `sqlite`
dialect value, the `sqlite.table` source, the contract target, the admitted
forms, those that open on native cells alone included, the compile
refusals with their details and order, and the SQL. The `sqlite_file`
route stays alpha, with `SQLiteFileInput`: a `0.2.x` release may change its
route limits, its `detail` words and session settings, accept a newer
qualified build in place of today's, and add optional request inputs;
its route name, its existing request fields and their types, the error
classes and `PIE-R` codes of its refusals, `ResultBatch` and the result
contract stay ([execution](../execution.md)).

### Background

The [decision record](../decisions.md) and [Phase78 route](../phases/phase-78/route.md#b2-route)
describe the original value rules, target identity, adapter and execution
checks (PL.47, AD78.03, D78.02–04, D78.08, D78.10 and D78.11). The
[second tier](../phases/phase-78/route.md#b2-second-tier) added integer
range checks, windows and joins (D78.14–17). Later releases added the
forms below. The [release notes](../release-notes.md) record when they
became available. The [open items](#open-items) table records the
decisions behind the original specifications.

## Admission

| Admission | Exact limit |
| --- | --- |
| Project and source | An explicit-module project (`schema_version = 2`), or from `0.2.5` for emission and execution a package-root project (`schema_version = 4`, [Compiling a package-root project](../project-package.md#compiling-a-package-root-project)), whose inputs are declared `source x: Shape = sqlite.table("name")` or typed `values` relations. |
| Relational shape | A single input or the JOINs below can use `let`, `where`, `group by`, `select`, `having`, windows, `qualify`, `distinct`, `order by` and `limit`, each with or without any other that [`check`](../language.md) allows beside it. A row `let` can name a value for any later clause, and windows stand over rows and groups. `select distinct` compares outputs of every kind, computed values, aggregates and windows among them, of the types `Int`, `Decimal`, `Text`, `Bool`, `Float`, `Date`, `Timestamp`, `Instant`, `Duration` and `UUID`. The input can be another table or query of these forms ([queries over tables and queries](#queries-over-tables-and-queries)). `where`, `on`, `select` and `let` can test [`any(...)`](#existence-tests) over any of these inputs, and `where` and `select` can [read one whole](#reads-of-a-whole-relation). `qualify` takes [any test that `where` takes](#filtering-by-a-window). A clause that reads what an earlier one computes, as a `where` over a `let`, reads a [relation of its own](#clauses-that-read-a-computed-value). `union`, `intersect` and `except` combine such inputs ([set operations](#set-operations)). No table function or `let` with `capture` lines. |
| JOINs | `inner`, `left`, `right` and `full join x on ...` read a source, a typed `values` relation, a table or a query, also one bound by `let x = name`, as in a self-join. The `on` is any test that `where` takes, over the fields of `x` and of the earlier inputs: a comparison of fields, with a literal, a parameter or a computed value, a function, a `Bool` field, `any(...)`, combined with `and`, `or` and `not`. A relationship call is checked as its body, which the SQL writes. A `cross join x` has no `on` clause. Subsequent expressions can read fields of any input. Aggregates sensitive to repeated rows can fail `check` with `PIE-S2333`. See the [fan-out rules](../language.md#aggregates-and-grouping). One backward [`asof left join` or `asof inner join`](../language.md#backward-asof-join) can stand among them, with a source as `x` and `Int`, `Text`, `Bool`, `Date`, `Timestamp` or `Instant` keys. No relationship match without a call. |
| Columns | The source fields that the query reads are `Int`, `Decimal(p, s)` of at most 18 digits, `Text`, `Bool`, `Float`, `Bytes`, `Date`, `Timestamp`, `Instant` or `UUID`, each with its compiled nullability. A shape can also declare a field of another type, such as `Json`, that the query does not read ([its contract value](#emission-contract-values)). Results follow the projection. |
| Binary fields | A `Bytes` field only supports direct projection, `union all`, NULL tests and `==`, `!=` or `same_value` with another `Bytes` field. No parameter, grouping, ordering, DISTINCT, aggregate, asof JOIN key or window use. |
| UUIDs | A `UUID` value supports projection, NULL tests, every comparison with another UUID, inclusive chains, `in` lists and `same_value`, `coalesce`, `nullif` and conditionals, wherever those stand, the condition of an aggregate included, and every [set operation](#set-operations). It orders by its bytes, as on PostgreSQL. A `Text` literal beside one is the [UUID that it spells](../language.md#uuid-literals), written `X'...'`. It is a `group by`, `order by`, DISTINCT and window key, orders the rows of `first` and `last`, and `count` and `count_distinct` take it. No other aggregated value, asof JOIN key or window value. |
| Expressions | In `select`, `where` and `having`, and in `on`, `let` and `qualify` as in `where`: a field of the source, a literal, a query parameter, a comparison (`==`, `!=`, `<`, `<=`, `>`, `>=`) of two values of one type, of a `Date` and a `Timestamp` or of an `Int` and a `Float`, which stands as [`CAST(n AS REAL)`](../language.md#int-beside-float), inclusive chains (`lo <= x <= hi`) of one type or [of `Int` and `Float` values](../language.md#chains-with-a-float), nonempty `in` or `not in` lists of one type, where a `Text` literal beside a `Date` or `Timestamp` is the [civil value it spells](#civil-dates-and-timestamps), `and`, `or`, `not`, `is None` and `is not None`; in `having` and in the `select` of an aggregated relation also an admitted aggregate, and there `select` [computes over aggregates](#outputs-computed-over-aggregates). In `select`, `where` and `having` also `Int` arithmetic with `+`, `-`, `*`, `/`, `%`, unary `-` and `abs(x)`, whose operands are `Int` fields, literals, parameters, calls and such arithmetic. Where the bounds of a result do not prove it, the SQL [checks it](#checked-int-results). `check` refuses arithmetic over `group by` keys in the `select` of an aggregated relation that selects no aggregate (PIE-S2320). Unary `+` accepts either numeric type, and unary `-` and `abs` accept `Float`. The calls `sign`, `Text` and `Float` take an `Int`. In `select`, `where` and `having`, `+`, `-`, `*` and `/` also take a `Float` and another `Float` or an `Int`, a parameter or a call among them, and their SQL [checks the result](#checked-float-results). SQLite itself converts the `Int` to binary64 there, and a [number literal](../language.md#number-literals) beside a `Float` is a `Float`. `Decimal` values take `+`, `-`, `*`, `/` and `%` with one another and with `Int` values, a sign, `abs`, `sign`, `round` with its six [modes](../language.md#rounding-modes), `Decimal(...)` and `Float(...)`, and compare with one another, with `Int` values and, as the nearest binary64, with `Float` values ([`Decimal` values](#decimal-values)); a number with a dot beside no `Float` is one. No `Float` `%`. In `select` and `where` also [`any(...)`](#existence-tests), [`exists r`, `value in r` and `scalar r.c`](#reads-of-a-whole-relation). A `None` literal can stand for one bound, some but not all list options or a typed branch or argument. |
| Conditional and scalar expressions | In `select` or `where`, a conditional, `coalesce`, `nullif` or `same_value` over a single type, `Date`, `Timestamp`, `Instant` and `UUID` included; `same_value` takes the two values that `==` takes, two `Bytes` fields among them. Text operations are `lower`, `upper`, `trim`, `len`, `substr`, `replace`, `concat`, `contains`, `starts_with`, `ends_with`, bounded `lpad` and literal `like` or `not like`. The compiler keeps the [language rules](../language.md#expressions) for arguments, including literal indices of `substr`. For calendar operations see [calendar calls](#calendar-calls). For `+`, `-`, `*` and `/` of times and durations and the calls that make them see [durations](#durations). Other scalar calls are limited to the numeric forms above. |
| Aggregates | `count()` and `count(x)`; `count_distinct(x)` of one `Int`, `Decimal`, `Text`, `Bool`, `Float`, `Date`, `Timestamp`, `Instant`, `Duration` or `UUID` field; `min(x)` and `max(x)` of an `Int`, `Decimal`, `Float`, `Date`, `Timestamp`, `Instant` or `Duration` field; `sum(x)` and `avg(x)` of a `Duration` field or of the [arithmetic that gives one](#durations); `sum(x)`, `avg(x)`, `median(x)` and `quantile(x, q)` of a `Decimal` field or of a `Decimal` that the [language](../language.md#aggregates-and-grouping) lets them compute, such as `+`, `-` and `*` of `Decimal` and `Int` fields and number literals; `avg(x)` and `sum(x)` of an `Int` field or of `Int` arithmetic, where a `sum` without the [proof described below](#aggregate-inputs-and-integer-sums) adds the high and the low halves of its values; and `avg(x)` and `sum(x)` of a `Float` field or of `+`, `-` and `*` of `Float` fields, parameters and literals, whose SQL [checks the result](#checked-float-results). `count`, `min` and `max` also accept `Int` row arithmetic and such `Float` row arithmetic. These aggregates also take a [conditional](../language.md#conditionals-inside-aggregates), such as `sum(qty if paid else 0)` or `count_distinct(day if paid else None)`. See below for multi-field `count_distinct`, `median`, `quantile`, `first`, `last`, filtered counts and integer sums, group `any` and `all` and ordered `string_agg`. `check` refuses `abs` in an aggregate argument (PIE-S2315). |
| Windows | A window stands in a result field or in `qualify`, over rows, the JOINs above or groups. A window's argument fields, partition keys and order keys are `Int`, `Decimal`, `Text`, `Bool`, `Float`, `Date`, `Timestamp`, `Instant` or `Duration` fields. Partition keys, order keys and the argument of `count(x)` can also be `UUID` fields. No window returns a `UUID`. The ranking and distribution functions are `row_number()`, `rank()`, `dense_rank()`, `percent_rank()`, `cume_dist()` and `ntile(n)`. The value functions are `lag(x)`, `lead(x)`, `first_value(x)`, `last_value(x)` and `nth_value(x, n)` over a direct field. For `lag` and `lead` an optional offset may be followed by a literal default, with at most the decimal places of `x`. The offset is a nonnegative Int literal, the bucket count and position positive Int literals. The aggregate forms are `count()`, which with no partition or order key takes only the default frame, `range` from `unbounded preceding` to `current row`, where every row is a peer, since another frame counts rows in the order SQLite scans them (D78.16); `count(x)` of any supported field, `min(x)` and `max(x)` of an `Int`, `Decimal`, `Float`, `Date`, `Timestamp`, `Instant` or `Duration` field, `sum(x)` of an `Int`, `Decimal` or `Duration` field, `avg(x)` of a `Decimal` or `Duration` field, and `avg(x)` of an `Int` or `Float` field and `sum(x)` of a `Float` field in a frame that starts at `unbounded preceding` and ends at `current row` or `unbounded following`, the omitted frame included. Inline and named windows admit field keys, `Int`, `Decimal` and [`Duration`](#durations) arithmetic and [calendar calls](#calendar-calls) as partition and order keys, [checked](#checked-int-results) where their bounds are not proved. A frame is `rows`, `range` or `groups`, with no `exclude` other than `exclude no others`, which excludes nothing and is left out, and, in `range`, no offset. A selected window can supply an `order by` key. A window can also [read a computed value or stand inside a larger expression](../language.md#windows-over-computed-values), of the types above. |
| Models and totals | [Measures of several relations](#measures-of-several-relations) and [totals](../language.md#totals-and-shares) use separate relations within one statement. The same restrictions on types and storage apply in each. |
| Grouping and order | A `group by` key is a direct `Int`, `Decimal`, `Text`, `Bool`, `Float`, `Date`, `Timestamp`, `Instant`, `Duration` or `UUID` field, or a `let` that computes a value of such a type. In an aggregated relation a result field is a `group by` key, an admitted aggregate, a literal or a [value computed over them](#outputs-computed-over-aggregates), a query parameter among them, and an `order by` key is a selected result field; elsewhere an `order by` key is an input field, a SELECT output by its name or an expression that `select` admits, of any type but `Bytes`; one that reads another relation is a key only by the name of its output. With DISTINCT it is a selected result field. A `limit` is an `Int` literal or parameter from 0 to 9223372036854775807. When either form can keep some rows and drop others, it needs an [order whose ties cannot change the result](../language.md#rows-that-tie-in-an-order) unless all rows agree on every selected value. For example, `select marker = 31` with `limit n` needs no order and keeps two copies of 31 for `n = 2` on three input rows. `rollup(...)`, `cube(...)` and `grouping sets(...)` take the keys of a plain `group by` ([subtotals](#subtotals)). |
| Parameters | Query headers admit required or optional `Int`, `Text`, `Bool`, `Float`, `Date`, `Timestamp` and `UUID` parameters. Read them in `select`, `where`, `on`, `let`, `qualify` or `having`. An `Int` can also give a `limit`, a window frame offset or a window count. See [UUID byte order](#uuid-byte-order) for binding. |
| Literal policy | `preserve` only. |
| Entry points | `pietto check --project`; `pietto emit-sql --project ... --dialect sqlite`, with or without `--all`; `compile_sql` and `compile_all_sql` with `dialect="sqlite"`; `compile_query` with `dialect="sqlite"`, and `execute` on the `sqlite_file` route ([execution](#execution)), from `0.2.5` for a query of a package-root project too; `export_bundle` and `load_bundle`, but not for a query of a package root. |

For example, this query returns one row per selected pair, including a pair
with a missing note. It excludes rows with a missing amount. The source
`orders` has a nullable `Int` amount, a `Bool` flag `ok` and a nullable
`Text` note.

```pietto
query labels:
    from orders
    where 0 <= amount <= 100
    select distinct ok, note
    order by ok, note
```

DISTINCT compares all visible fields after filtering, grouping and windows.
Repeated NULLs in the same position compare alike for this purpose, and so do
`0.0` and `-0.0`. `count_distinct(x)`
ignores NULL. A missing bound or list option follows
[the language's three-valued comparisons](../language.md#expressions).
For example, `id not in (1, None)` is never true, and a `None` option
produces the warning PIE-S2107.

`having` tests keys and aggregates, by output name or as a call, literals and
parameters, and [values computed from them](../language.md#conditions-on-groups). `check`
refuses a field that is no key (`PIE-S2325`), a comparison of an output with `None` (`PIE-S2327`)
and a `having` without `group by` (`PIE-S2323`).

[Compile refusals](#compile-refusals) include these limits.

- A query reads no Json or nested field, and no field of an `enum` (`enum_storage_not_admitted`):
  declare it as `Text` and test its labels with a `check`. Use bare table
  names. Attached databases and schema-qualified names are unsupported.
- Queries exclude a relationship match without a call (PIE-S2335) and single-match
  obligations.
- `Float` arithmetic has no `%`. `stddev`,
  `variance`, regular expressions
  and dynamic `like` patterns are also excluded.
- A `Decimal` is no query parameter and no key of an asof JOIN.
- Windows exclude moving averages of an `Int` or a `Float` and moving `Float`
  sums.
- Use `--literal-policy preserve`. The [route](#request) excludes
  saved results, relay, jobs and R2 recovery.

### Filtering by a window

SQLite has no `QUALIFY`, so a WHERE around the SELECT that evaluates the
windows tests their results. For one comparison of a selected integer window
result with an integer literal or parameter, as `qualify pos <= cap`, that
SELECT is a derived table with the labels of the result, and the outer WHERE
reads the window by its internal column position. Any other `qualify`, as
`qualify pos <= cap and note is not None`, one that writes its window itself
or one before an `order by` of a field that the query does not select, reads
the windows from a [relation of its own](#clauses-that-read-a-computed-value).
`order by` and `limit` apply after the test in both.

### Clauses that read a computed value

One SELECT evaluates its clauses in a fixed order, and none of them can read a
value that a later one computes or an earlier one names. Where a clause reads
such a value, the compiler writes the clauses before it as a
[relation](#queries-over-tables-and-queries), and the clause reads the column:

- a clause that reads a row `let`, as `where rate > 2.0` after
  `let rate = price / hours`. For a value that [only branches of conditionals
  read](../language.md#conditional-reads), the earlier SELECT can test which
  rows need it before computing it. A `let` that only names a field needs none, nor
  does one of `Int` or `Decimal` arithmetic that is a window key, which the key
  repeats;
- a window over groups, whose relation groups and applies `having`. An output
  over aggregates, such as `sum(price) / count(price)`, and an `order by` that
  reads it stand beside the window;
- a `qualify` other than [the comparison above](#filtering-by-a-window);
- an output that computes with a `first` or a `last`, or an `order by` that
  reads one: their relation groups and ranks the rows;
- a window beside an [`any(...)`](#existence-tests) that tests a query or
  a table. SQLite finds the rows of such a relation by an index
  that it builds while it reads the rows of a SELECT. It builds none for what
  it computes after a window, and would read the whole relation for each row;
- a `group by` after a `where` or a JOIN, also after those of a query between, where
  an aggregate reads such an `any(...)` from a relation below, as
  `sum(1 for r in group if r.known)`. SQLite builds no index for what an aggregate
  computes by group either;
- a `group by` with [several grouping sets](#subtotals) after a `where` or a JOIN, but
  beside a `first` or a `last`.

For example,

```pietto
query result:
    from orders
    let half = amount / 2
    where half > 10
    select:
        id
        half
```

is

```sql
WITH `q0` AS (SELECT `s0`.`id` AS `c0`, `s0`.`amount` / 2 AS `c1` FROM `main`.`orders` AS `s0`) SELECT `s0`.`c0` AS `id`, `s0`.`c1` AS `half` FROM `q0` AS `s0` WHERE `s0`.`c1` > 10
```

Such a value runs its [checks](#checked-int-results) for the rows that the
clauses before it keep.

### Literal relations and projected inputs

A typed `values` body admits signed 64-bit integers, finite binary64
floats, booleans, text without NUL and NULL in optional columns. Each
occurrence uses a derived `(VALUES ...)` relation with positional SQLite
column names. The projection restores the declared names. Duplicate rows
and the sign of a floating zero survive. A query may group these rows by
their columns, as those of a table. With no physical input the
contract has an empty `sources` list. It still establishes UTF-8 and
built-in operators, plus the prepared protocol for parameters.
`sqlite_file` still opens and validates the file and checks the results.

Intermediate projections on a single path may keep or rename direct
fields. Their filters become separate conjuncts in producer order.
An intermediate relation that does anything else, or that more than one
relation reads, is a [relation of the statement](#queries-over-tables-and-queries).
A definition that a JOIN, an [`any(...)`](#existence-tests) or a
[read of a whole relation](#reads-of-a-whole-relation) reads is such a
relation too, even one that only renames and filters. A source that only those
last two read is no step of the path.

The path may start at a JOIN of `sqlite.table` sources whose query only
filters rows and selects their fields, possibly renamed: a staged JOIN, the
remedy that `check` suggests for a test of a group over JOIN rows
(PIE-S2334). The selected relation then reads the JOIN's inputs, and its
`where` follows the JOIN's in one conjunction. For example, a query that
joins `lineitem` with `orders`, keeps late lines and selects
`prio = o.o_orderpriority`, read by a query that groups it with
`sum(1 for r in group if r.prio == "1-URGENT")`, gives one SELECT with the
JOIN, both filters and `COUNT(CASE WHEN ... THEN 1 END)`.

### Queries over tables and queries

A table or query can read any other one of these forms: one that groups,
deduplicates, orders, limits, filters by a window, computes a column, joins,
tests `any(...)` or reads a whole relation. Each one that does not fold into its reader as above is
written once, as a common table expression before the relations that read it.
For example,

```pietto
query result:
    from totals
    where n > 1
    select:
        note
        n

query totals:
    from orders
    group by note
    select:
        note
        n = count()
        low = min(amount)
```

is

```sql
WITH `q0` AS (SELECT `s0`.`note` AS `c0`, COUNT(*) AS `c1` FROM `main`.`orders` AS `s0` GROUP BY `s0`.`note` COLLATE BINARY) SELECT `s0`.`c0` AS `note`, `s0`.`c1` AS `n` FROM `q0` AS `s0` WHERE `s0`.`c1` > 1
```

Where the definitions stand in the file changes nothing. A relation leaves out
the fields that nothing reads, such as `low`, unless its DISTINCT compares
them, or its `qualify` or `order by` reads them. Rule 5c does not refuse a field
that it leaves out, and the statement relies on no key for such a `sum`.

What the compiler knows of a field carries over: its type and nullability,
BINARY comparison of text, a `Bool` as 0 or 1, and the range of each `Int`. A
field keeps its contract's `int_range` and `Int` arithmetic the bounds of its
result, or signed 64 bits where the SQL [checks it](#checked-int-results). A `min`, `max`, `first`, `last` or value window keeps those of its
argument. A `count` or a rank goes up to the number of rows, and a `sum` to
that many times its argument's bounds. The rows are at most 2^48 for each
table, since a SQLite database file holds no more bytes. They are at most the
`limit` where there is one, and one for an aggregate without `group by`. A
[proof by a unique key](#aggregate-inputs-and-integer-sums) holds over a
relation that reads the source without a JOIN, as it has no more rows than the
source.

A JOIN reads a relation as it reads a source, with the same conditions and the
same proofs that a JOIN repeats no row, and so does `any(...)`. A definition
that several inputs or tests read is written once and computed once.

SQLite takes no test of one table out of an `or`. Where each branch tests a joined
table, as `(p.brand == "A" and l.qty < 5) or (p.brand == "B" and l.qty < 9)` does,
it finds the joined rows first and tests them after. Say outside the `or` what all
of its branches say of that table, here `p.brand in ("A", "B")`: the rows stay the
same, and one measured query took 0.1 seconds in place of 2.4. The same holds in
single files.

SQLite may write a relation into its reader and test the reader's `where`
before the relation's own conditions. The compiler writes `AS MATERIALIZED`
where that could change what the statement returns or how long it takes:

- where more than one input or test reads the relation;
- where an `any(...)` finds the rows of the relation by a field, as in
  `any(o.cust == customers.id for o in large)`, since SQLite then builds an
  index over what it computed. So it is for an INNER or LEFT JOIN where an `==`
  of its `on` reads a field that the relation computes, such as `id + 1` or a
  `Decimal` that the file keeps as text or `REAL`, which no index of a table
  holds. The index of the relation covers every such `==`, and one of the table
  over a plain field beside it is not used. So such a JOIN reads the whole table
  of the relation once, also for one row of the other input: with `k = cust` and
  `d = date_of(at)` in `t`, `inner join t on t.k == orders.id and t.d ==
  orders.day` computes every row of `t` under `where orders.id == 5`. Where the
  plain field finds few rows, keep it alone in the `on` of an INNER JOIN and
  write `t.d == orders.day` in `where`: SQLite then uses an index of the table
  over `cust`. For a RIGHT or FULL JOIN SQLite builds no index, and reads the
  whole relation for each row, as it does with a source, unless a later test
  makes it [an INNER one](#sql);
- where another `any(...)` with a condition reads a relation that groups,
  joins, sorts, uses windows, limits or tests other relations, which SQLite
  would compute again for each row. Over a relation that only filters or
  computes, such as `any(o.at > customers.since for o in large)`, SQLite reads
  the table for each row, and an index on the compared column makes that fast;
- where a JOIN reads a relation that itself joins relations that group, or others
  of which SQLite [expects few rows](#sql), or that finds the rows of its `from`
  input by a field which this computes. SQLite would otherwise write its JOINs
  between those of the reader, and pair the rows of the relations of both. It
  then computes the whole relation, also for a reader that asks for one row. So it
  is with a relation that joins one with `distinct`, a window or a `limit`, where
  the reader also joins an input of few expected rows;
- where an INNER JOIN finds the rows of a relation only by fields that a LEFT
  JOIN in it adds, by `same_value(...)`, or by `==` where the LEFT JOIN itself
  reads the fields of another one. SQLite reads the right side of a LEFT JOIN
  after the left one, and would pair all rows of the relation's `from` input
  with those of the reader. A field of a `cross join` in the relation counts as
  one of these. So does one of an INNER JOIN whose `on` compares the inputs
  before it only in expressions, as `s.id == orders.id + 1`, one of an INNER
  JOIN that the [SQL](#sql) writes as CROSS JOIN, and one of an input after a LEFT
  JOIN where the SQL writes the JOIN of the relation itself so. SQLite then
  computes the whole relation once, also for a reader that asks for one row.
  Where that is too
  much, compare a field of the `from` input in `on`, or use `inner join` with an
  `==` on a field in the relation if the reader needs no other rows. An `==`
  needs none of this where the LEFT JOIN reads the `from` input, since SQLite
  then takes it for an INNER JOIN;
- where the check of a [`Float`](#checked-float-results) or an
  [`Int`](#checked-int-results) result in the reader's `where` or in the `on` of
  one of its JOINs could run on a row that the relation leaves out. A checked
  value that only an output reads needs none of this;
- where the relation holds an asof JOIN and its reader has a JOIN. SQLite keeps
  the order of an asof JOIN's inputs, and would pair each row of the reader's
  other input with each earlier row before it finds the joined ones;
- where a check in the reader's `where` or `on`, as above, reads an `intersect` or an
  `except`, or a `union` of such relations, since SQLite tests a `where` in each operand;
- where a reader of a `union all` would have more nodes than the limit below, times the
  operands: SQLite writes the reader into each of them;
- where a JOIN reads a `union all` with an operand that itself joins relations, and one of the
  two joins an input of few expected rows, or finds the rows of an operand by a field that a
  LEFT JOIN in it adds: SQLite writes the reader into each operand. So it is where the JOIN of a
  `union all` must be a [CROSS JOIN](#sql), which SQLite 3.53.1 forgets in the first operand.
  Where only the reader joins such an input, and for the CROSS JOIN, a `union all` with a
  [checked](#checked-int-results) value stays as it is, since its check would run for every row;
- where an INNER JOIN finds the rows of a `union all` only by an `==` of two calculations, as
  `t.v == orders.id * 2` over `v = id + 1`, since no index of a table holds either side. So it is
  beside an `==` of a plain field too, of which many rows can hold one value, but not of a non-null
  field that its shape declares `unique`: with `t.id == orders.id and t.v == orders.id * 2` SQLite
  finds the one row of `orders` by its `id`. A `union all` with a checked value is so only in the
  `select` that the statement returns, where this `==` is the whole `on` and no `where` or other
  JOIN stands beside it. Its check then runs for every row, also where the other relation has
  none. Elsewhere it stays as it is, and SQLite can read every pair of rows;
- where a query joins a `union all`, or a relation that takes its rows from one, and has an INNER
  JOIN with an `on`, or an asof JOIN, before a RIGHT or FULL JOIN, itself or in anything that it
  joins. SQLite 3.53.2 copies such a query for each operand, and every copy but the last loses rows
  that the RIGHT or FULL JOIN keeps without a match. After `from sales inner join cust on cust.id
  == sales.cust full join prod on prod.id == sales.prod`, a product without a sale would so come
  once from `inner join both on both.id == prod.id`, though each of the two operands of `both` has
  it. SQLite 3.54.1 does not have this fault. A [checked](#checked-int-results) value of the
  `union all` then runs its check for every row, also for one that the query leaves out: leave it
  out in the operands. Where only a relation over the `union all` has such a value, the SQL computes
  just the `union all` first, so that this check runs only for the rows that the query needs. The
  `union all` stays as it is where the query groups or has `distinct`, since SQLite makes no copy
  there. So it does in a `left join` of the `select` that the statement returns, if no other JOIN
  follows and the `where` tests only the inputs before it. SQLite can still copy such SQL inside a
  view or query of your own that tests a column of the `union all`: write this test in Pietto. A
  view of the file that is a `UNION ALL` itself, or has such JOINs, can lose rows in the same way.
  So can a query that joins literal rows with a view that is a `UNION ALL`, and has a window or an
  `order by` over a field of the view. Pietto does not see that. Write the view as a table or query
  of the project;
- where aggregates or a `distinct` over all rows of the relation read a computed
  value of it so often that SQLite would spend most of its time computing the
  value again, as `sum(v)` beside `sum(v * tax)` for
  `v = price * (1.0 - discount)`: the check of a `Float` result reads its
  operand several times. The relation then joins at most six tables, since
  SQLite can take a much slower order for more where it computes the relation
  by itself. The reader has no `where` or JOIN, no `having`
  that tests a group key alone, and no `limit` without an aggregate in its
  `order by`, since an index could serve those. It also reads each checked
  value of the relation for every row. A relation computed once runs its
  checks for every row, so SQLite computes a value that the reader guards, as
  in `sum(v if units > 0 else None)` for `v = cost / units`, only where the
  guard holds;
- where an aggregate reads an `any(...)` of the relation that finds its rows by an
  `==` with a field of the row, for which SQLite would build no index. The reader
  has no `where` or JOIN, since those have
  [a relation of their own](#clauses-that-read-a-computed-value) then. Where the
  reader guards a checked value of the relation, or could leave out a row with
  one by a `limit` or a `having`, the test keeps its place and has no index: SQLite
  reads the whole query of the `any(...)` for each row. Compute the guarded value
  in the reader to keep the index. SQLite computes such a relation for the rows of
  every group, also beside a `having` that tests a group key alone, and uses no index
  of the table for that test. Write it as a `where`, which gives the same rows and
  reads only those of its groups;
- where the statement that results would have more than 32,768 nodes, 500
  levels or 64 tables, as when each query of a long chain reads a value of the
  one before it twice, or filters by one that all before it compute. The count
  takes each operation over a checked value for one that repeats it. Where the
  reader can leave out a row, and with it a check of the relation, the limit is
  262,144 nodes. Past a limit the check runs for that row too, and can fail;
- where its filters join the tests of a computed `Bool`, such as
  `v = ok and big or not ok and small`, more than 40 times again, as a chain of
  such values does: SQLite combines each two equal tests of the sides of an `OR`
  and would take minutes and gigabytes before it runs. This is such a limit too.

A relation that does no more than filter another one or compute with its fields can
join one row more, `INNER JOIN (SELECT 1)`. So it is where the other relation has an
outer JOIN, itself or in a relation that it reads, and where a query reads the first
one before a RIGHT or FULL JOIN. SQLite 3.53.2 can otherwise lose the filter, and give
`None` for what the relation computes. This needs another table, query or view between the
relation and the next RIGHT or FULL JOIN, and a test that needs a row of it. An example is
`from big inner join paid on paid.sale == big.id full join banks on banks.id ==
paid.bank` with `where paid.id is not None`. The test can also stand in a later query. A
RIGHT or FULL JOIN below counts only for the relation in `from`, and a LEFT JOIN below
only for a filter that reads its right side. SQLite has this fault from 3.44 to 3.54.1,
but 3.48 to 3.50 fail with `ON clause references tables to its right` in place of losing
the filter. 3.55.0 does not have it.

The one row changes no result, and SQLite still finds the rows of the relation by an
index of a table where it could before. Where it cannot, it computes the whole relation
by itself. A [check](#checked-int-results) of the relation would then run for every row.
So where the relation has one and the relation below it has none, the SQL writes
`AS MATERIALIZED` at the one below instead. SQLite then computes that whole one, also for
a query that asks for one row. Where both have a check, that of the first one can run for
a row that the query leaves out. The SQL also writes `AS MATERIALIZED`, at the relation
itself, where all SELECTs of the statement together have 64 inputs or more, since SQLite
joins at most 64 tables. `sqlite_file` reads a [view](#views) of the file as a table.
Where another program runs the SQL, a view that is such a relation, or holds such a JOIN,
can meet the same fault. Pietto does not see that. Write the view as a table or query of
the project.

### Measures of several relations

A query over a model that reads [measures of several relations](../language.md#measures-of-several-relations-in-one-query)
computes them in relations of the statement, each with one row for each group, and joins these on the
GROUP BY keys, or by CROSS JOIN where there are none. With [subtotals](#subtotals) each part
groups its own rows for each set. The JOIN also compares the grouping flags to distinguish a subtotal
from a group with a NULL key. Over the orders by the name of the customer's nation, with `order_count` and `lines.line_count`,
the statement ends with

```sql
SELECT `s0`.`c0` AS `n_name`, `s0`.`c1` AS `order_count`, COALESCE(`s1`.`c1`, 0) AS `line_count`
FROM `q0` AS `s0` LEFT JOIN `q1` AS `s1` ON `s0`.`c0` COLLATE BINARY IS NOT DISTINCT FROM `s1`.`c0`
```

- A key that is never None is compared with `=`. SQLite builds an index over each relation for its JOIN: 60,000
  rows and 210,000 behind them, in 8,500 groups, took 0.2 to 0.9 seconds for a key of any type and storage.
- The `sum` of a `Decimal` is exact far past 64 bits in a query without keys, and in the first of the relations of one
  with keys. Where a group may have no row for it, the SQL writes `COALESCE(..., 0)` over the relation's column, and
  the total is [one 64-bit integer](#decimal-values), which fails past it with `decimal_overflow`.
- Where the rows of a measure repeat inside a group, the plan groups by a `unique` key of its relation. A key with a
  `UUID` or `Bytes` field is taken only where there is no other, and one with a `Bytes` field is then refused with
  `group_key_not_admitted`.
- Each of the relations reads the tables of the query's FROM and JOINs again, and all of them count among the
  64 inputs of a statement (rule 20).

### Set operations

`union`, `intersect` and `except`, each with `all` or `distinct`, combine 2 to 500
[sources, `values` relations, tables, queries and other sets](../language.md#set-operations).
A table, a query or a `let` can be one, and every clause that reads a relation reads
it: `from`, a JOIN, `any(...)`, `in`, a group and another set. The language page has
the rules for the rows and for [the types of the columns](../language.md#types-of-set-columns).
For example,

```pietto
query unpaid:
    except all notes, paid

query notes:
    from orders
    select note, amount

query paid:
    from orders
    where ok
    select note, amount
```

is

```sql
WITH `q0` AS (SELECT `s0`.`note` AS `c0`, `s0`.`amount` AS `c1` FROM `main`.`orders` AS `s0`), `q1` AS (SELECT `s0`.`note` AS `c0`, `s0`.`amount` AS `c1` FROM `main`.`orders` AS `s0` WHERE `s0`.`ok`) SELECT `s0`.`c0` AS `note`, `s0`.`c1` AS `amount` FROM (SELECT `s1`.`c0` COLLATE BINARY AS `c0`, `s1`.`c1` AS `c1`, ROW_NUMBER() OVER (PARTITION BY `s1`.`c0` COLLATE BINARY, `s1`.`c1`) AS `copy` FROM `q0` AS `s1` EXCEPT SELECT `s2`.`c0` COLLATE BINARY AS `c0`, `s2`.`c1` AS `c1`, ROW_NUMBER() OVER (PARTITION BY `s2`.`c0` COLLATE BINARY, `s2`.`c1`) AS `copy` FROM `q1` AS `s2`) AS `s0`
```

- The operands stand in one compound SELECT in the `FROM` of the SELECT that names the
  columns. SQLite folds it from the left, as Pietto does. The words are `UNION ALL`,
  `UNION`, `INTERSECT` and `EXCEPT`. A set as an operand is a relation of its own.
- A set that compares rows, as all but `union all` do, writes `COLLATE BINARY` after each
  `Text`, `Date`, `Timestamp` and `Instant` column of every operand, and `+ 0e0` after each `Float`
  one. SQLite would otherwise compare text by the collation of the first operand's column,
  and `COLLATE NOCASE` would merge `a` with `A`. `union all` returns the values as they are
  stored, `-0.0` included.
- SQLite has no `INTERSECT ALL` and no `EXCEPT ALL`. Each operand numbers the copies of a
  row, `ROW_NUMBER() OVER (PARTITION BY` every column`)`, and SQLite compares the numbered
  rows. `except all a, b, c` numbers the rows of `b` and `c` together. The numbers cost a
  sort of each operand.
- `union all` takes every type that a query reads. The other five take every one but
  `Bytes`, which `check` refuses (PIE-S2344).
- `Decimal` operands meet in the column's decimal places: the SQL multiplies the scaled
  integers of the others. Where an operand is an `Int`, a total or a quotient, or the places
  need more than 18 digits, the column holds each value as [two parts](#decimal-quotients-and-averages).
  A whole part past 4 * 10^18, as an `Int` can have, fails the statement with
  `Pietto Decimal overflow` (PIE-R3003). A JOIN or an `any(...)` compares such a column with a
  `Decimal` of another relation in the same two parts. SQLite finds the rows of the set by an
  index that it builds, but not those of the other relation. So these read every pair of rows:
  a `left join` from the set, a JOIN that compares the column with an `Int` or with a `Decimal` of
  other places and, over a set in which an `Int` stands, one with a `where`, with another test in
  its `on` or in a query that another one reads.
- A column that is only `None` in an operand is `NULL` there.
- A `union all` leaves out the columns that nothing reads. The other five compare them.
- SQLite computes a set of few rows again for each row of another input that it reads first. So
  a set that a JOIN reads is `AS MATERIALIZED` where each operand has literal rows, one total or a
  `limit` of up to 1,000, and an `intersect` where one operand has.
- SQLite expects as many rows of an `except` as of its last SELECT, and one that it takes for
  small it reads in full for each row of a JOIN. So an `except` that a JOIN or an `any(...)`
  reads, also through other relations, has one more SELECT, `EXCEPT SELECT NULL FROM
  main.orders WHERE 0`, with a `NULL` for each column. It reads the tables of the first operand,
  returns no row and takes nothing away. Several tables stand below each other, as in
  `FROM (SELECT 1 FROM main.orders UNION ALL SELECT 1 FROM main.refunds) WHERE 0`, up to 500 by
  their names. An `except` of 500 operands has none, since SQLite takes no more.

### Existence tests

`any(predicate for x in s)`, where `s` is a `sqlite.table` source, a literal
relation, a table or a query, is
`EXISTS (SELECT 1 FROM ... AS sN WHERE predicate)`, and `not any(...)` is
`NOT EXISTS (...)`. The predicate can read `x`, the statement's inputs,
literals and an `any(...)` nested in it, with the expressions of this table;
a test of `x` alone, such as `x.l_commitdate < x.l_receiptdate`, filters the
rows that the test reads. A test can stand in `where`, `on` and `let` and, as
a non-null `Bool`, in the `select` of a relation without grouping, also over JOINs
and over [other tables and queries](#queries-over-tables-and-queries). `check`
refuses one in `having` and `qualify` (PIE-S2334).
Like any comparison, a row whose predicate is unknown does not count, so
`any(r.k == t.n for r in u)` is false where `t.n` is NULL. A `where any(...)` before a later
JOIN reads only the inputs before it, so the SQL tests it in the `WHERE` after
the JOINs, which keeps the same rows. A `right` or a `full join` adds rows that
it does not test, so there a `WITH` relation holds the tested rows and the JOIN
reads it.

### Reads of a whole relation

`exists r`, `value in r`, `value not in r` and `scalar r.c` read a source, a
literal relation, a table, a query or a `let` relation without naming a row of
it ([their meaning](../language.md#typed-values-and-local-relations-in-a-single-file)).
They stand in `where` and in the `select` of a relation without grouping; `check`
refuses them in `on`, `let`, `having` and `qualify` (PIE-S2348 to PIE-S2350).
SQLite runs each of them once for the statement, not for each row.

- `exists r` is `EXISTS (SELECT 1 FROM ... AS sN)`, a non-null `Bool`.
- `value in r` is `value IN (SELECT sN.c FROM ... AS sN)` and `not in` is
  `NOT IN`, both with SQL's rule for NULL: over rows that hold a NULL, a value
  that equals none of them gives NULL. `r` has one column, of the type of
  `value`: `Int`, `Decimal`, `Text`, `Bool`, `Float`, `Date`, `Timestamp`, `Instant`,
  `Duration` or `UUID`; an `Int` and a `Decimal` also compare. `Text` compares by its
  bytes. A bare `None` value stays refused.
- `scalar r.c` is `(SELECT sN.c FROM ... AS sN)`, and NULL where `r` has no row. Alone in a list it
  has a `+`, as in `id IN (+(SELECT ...))`: SQLite would otherwise read the rows of the subquery, and
  take one without a row for an empty list.
  An `Int` keeps the bounds that [the relation gives it](#queries-over-tables-and-queries),
  so `(scalar total.n) + 1` is admitted over a `count`. SQLite takes the first of
  several rows without an error, where the other targets fail. The compiler
  therefore requires a proof that `r` has at most one: an aggregate without
  `group by`, a `limit` of 0 or 1 or a VALUES relation of one row, or a relation
  that only filters or computes over one of those. Any other `scalar` is
  `expression_not_admitted` at the read.

### UUID byte order

Store each UUID as its 16 bytes in network order. The UUID
`00112233-4455-6677-8899-aabbccddeeff` uses the SQLite BLOB
`X'00112233445566778899AABBCCDDEEFF'`. Supply a Python `uuid.UUID` as a
parameter. The binder uses its `.bytes` and results use Arrow `uuid`.
The reader accepts all 128-bit patterns. It can check the byte length but
cannot detect a producer's byte swap. For example, writing `.bytes_le`
for that UUID stores `33221100-5544-7766-8899-aabbccddeeff`.

### Civil dates and timestamps

Use `YYYY-MM-DD` for a date and `YYYY-MM-DD HH:MM:SS.ffffff` for a timestamp.
The separator is a single ASCII space. Years run from 1000 through 9999.
Use a valid Gregorian date and a 24-hour clock with seconds 00 through 59.
Six decimal places are required even at midnight. The final supported
timestamp is `9999-12-31 23:59:59.499999`, as for query parameters on the
other targets. No time zone is implied.
Bind a Python `datetime.date` for a date and a timezone-free
`datetime.datetime` for a timestamp. The binder produces the same text
as the stored values. A string supplied as either parameter fails binding.

Read a field or parameter, test for NULL, compare like types or the two with
each other, order by a field, group by one, use one as a window's partition or order key, a JOIN
key or an order key of `first` and `last`, take its `min`, `max`,
`count`, `count_distinct`, `first` or `last`, or its value in another row by
`lag`, `lead`, `first_value`, `last_value` or `nth_value`, choose between two
by a conditional, `coalesce` or `nullif`, and select either type under
`distinct`. Fixed widths and explicit `COLLATE BINARY`
preserve chronological ordering, `MIN(x COLLATE BINARY)` and
`MAX(x COLLATE BINARY)` included. A `Text` literal beside a `Date` or
`Timestamp`, in a comparison, a chain or an `in` list, must spell one value
of that type as a [top-level constant](../language.md#top-level-constants)
does, and the SQL writes that value in the stored values' width:
`"2024-01-31 08:30:00"` is `'2024-01-31 08:30:00.000000'` and
`"2024-02-29 23:59:59.5"` is `'2024-02-29 23:59:59.500000'`. Another `Text`,
such as `"2024-3-01"` or `"2024-02-29T00:00:00"`, is
`expression_not_admitted`, and a day that does not exist is PIE-S2105.
A `Date` beside a `Timestamp` counts as the first instant of its day, as on
PostgreSQL: the SQL compares `d || ' 00:00:00.000000'`. An index on `d` does
not serve that test, and one on the `Timestamp` does. A literal that spells a
`Date` counts as that instant too in an inclusive chain `lower <= value <= upper`
whose first `Date` or `Timestamp`, `value` before its bounds, is a `Date`:
`"2024-02-29" <= d <= ts`. A literal that spells a `Timestamp` is admitted in each
inclusive chain of the two, as in `"2024-02-29 12:00:00" <= d <= ts`. Every other
chain compares two values at a time, so `d < "2024-02-29" < ts` is refused.
An invalid value anywhere in a checked source fails the scan, even if a
filter would remove its row. See the [example](../../examples/README.md#sqlite).

### Calendar calls

Every calendar call of the [language](../language.md#expressions) is admitted
in `select` and `where`, nested ones too, where `d` is a `Date`, `t` a
`Timestamp` and `x` either:

| Call | SQL |
| --- | --- |
| `year(x)`, `month(x)`, `day(x)`, `hour(t)`, `minute(t)`, `second(t)`, `microsecond(t)` | `CAST(SUBSTR(x, 1, 4) AS INTEGER)` and alike, from the characters of the part |
| `date_of(t)` | `SUBSTR(t, 1, 10)` |
| `quarter(x)` | `(CAST(SUBSTR(x, 6, 2) AS INTEGER) + 2) / 3` |
| `weekday(x)` | `CAST(STRFTIME('%u', SUBSTR(x, 1, 10)) AS INTEGER) - 1` |
| `day_of_year(x)`, `iso_year(x)`, `iso_week(x)` | the same with `%j`, `%G` and `%V`, without the `- 1` |
| `date_trunc("month", d)` | `SUBSTR(d, 1, 7) \|\| '-01'`, and alike for the units from `"year"` to `"second"` |
| `date_trunc("week", d)` | `DATE(SUBSTR(d, 1, 10), '-6 days', 'weekday 1')`, the Monday, behind a check |
| `add_months(d, n)` | `DATE(d, n \|\| ' months', 'floor')`, behind a check |
| `add_months(t, n)` | the same of `SUBSTR(t, 1, 10)`, then `\|\| SUBSTR(t, 11)`, the time of day |
| `months_between(a, b)` | the difference of the two calendar months, less one where `a`, moved to the month of `b`, is after `b` |

SQLite's own calendar functions round a time to the nearest millisecond, which
takes `2024-02-29 23:59:59.999999` to the next day, so the SQL gives them the
date alone. The modifier `'floor'` takes a day past the end of a month to the
month's last day.

SQLite's dates go on before 1000-01-01 and it gives NULL after 9999-12-31, so
the SQL of an `add_months` and of a week tests the result first and fails the
statement outside the range of the stored values:

```sql
DATE(d, CASE
    WHEN CAST(SUBSTR(d, 1, 4) AS INTEGER) * 12 + CAST(SUBSTR(d, 6, 2) AS INTEGER) + n
        NOT BETWEEN 12001 AND 120000
    THEN json_extract('{}', 'Pietto Date out of range: the result is outside 1000-01-01 to 9999-12-31; filter the rows first')
    ELSE n END || ' months', 'floor')
```

on one line. SQLite reports `bad JSON path` with that text, and `sqlite_file` the
detail `date_out_of_range`, or for a `Timestamp` `timestamp_out_of_range`. Only
the first five days of the year 1000 have a week that starts too early.

A part and `months_between` have a known range, such as 1 to 4 for `quarter`,
so [`Int` arithmetic](#admission) may read them: `year(d) * 100 + month(d)`.
`add_months`, `months_between` and a `date_trunc` to a quarter or a week read an
argument more than once, the second time without the argument's own checks. So
the SQL of nested calls grows with a power of their depth: past five nested
`date_trunc("quarter", add_months(t, n))` it is over the byte limit,
`artifact_byte_limit_exceeded`.
A call can be an `order by` key, such as `order by quarter(d), id`.

SQLite writes a [relation](#queries-over-tables-and-queries) into its reader and so
computes a value of the relation again at each place where the SQL reads it. A
call that writes an operand several times therefore names its operands in a
SELECT without a table where one of these reads such a value. Here a table gives
`c1` as `add_months(d, 1)` and the next one computes `add_months(c1, n)`:

```sql
(SELECT DATE(o0, CASE WHEN CAST(SUBSTR(o0, 1, 4) AS INTEGER) * 12 + ... END || ' months', 'floor')
    FROM (SELECT `s0`.`c1` AS o0, `s0`.`c2` AS o1)) COLLATE BINARY
```

So in a chain of tables that each move the time of the one before, each table more
takes as long as the last, not several times as long, and only for the rows that the
reader asks for. This holds for a step that reads that time once. One that reads it
twice, as `ts + days(day(ts))`, computes it twice, so each such table doubles the
time until SQLite [computes a relation once](#queries-over-tables-and-queries).

The `COLLATE BINARY` changes no value. SQLite 3.53.1 skips an operand that holds a
subquery beside a NULL, and runs it after the right operand of an `or`, but it does not
see one behind a COLLATE. So the checks in the call run as those of any other.

A later read of a time runs no check, and past 9999 it is NULL. Where SQLite would skip the first
read beside that NULL, `months_between`, `add_months`, a difference and `w + ts` name their operands
in the same way, without the `COLLATE`. So the check of `add_months(ts, n)` runs in
`months_between(add_months(ts, n), ts if any(...) else tn)`, whose other operand holds a subquery.
Where SQLite would skip a check beside a `None`, `months_between` and `add_months` do so too, and the
other operations have the test that [checked `Int` results](#checked-int-results) describe.
A comparison such as `==` or `<` and `concat` keep their form, as in a single file: beside a `None`
they leave out an operand that holds a subquery, with its checks. Where `m` is `None`,
`(5 / n if any(...) else 1) < m` is `None`, also for an `n` of 0.

SQLite tests the parts that `and` joins at the top of a `where` or an `on` in the order
of the SQL, but each that holds a subquery of the row after all others. It copies those of a
reader into a relation that groups its rows, returns each once or has a window, and into the
operands of a [set operation](#set-operations), the last one first. Where one part gives a column
of such a relation, or of one `AS MATERIALIZED`, a constant, as `n == 5` does, it writes the 5
into the comparisons of the other parts, and `n < 100` leaves out no row any more. So behind a
part with such a SELECT, with that of a [`Decimal`
quotient](#decimal-quotients-and-averages) or with a column of such a relation, a check stands in
a SELECT of its own too, and does not run for a row that the part before it leaves out. In
`where c1 < "2025-01-01" and n + 1 < 100` over the table above the second part is

```sql
(SELECT CASE TYPEOF(`s0`.`c2` + 1) WHEN 'real' THEN ... END) COLLATE BINARY < 100
```

Behind a `not any(...)`, or an `any(...)` read through a column, a check waits in the same way. An
`any(...)` that is itself a part does not hold it back: SQLite can make a JOIN of it and run the
check first. Write `(n + 1 < 100 if any(...) else False)`, or name the `any(...)` in a `let`.

The other operand of a comparison or a range stays as it is, so an index still serves an
`on` such as `r.id == t.n + 1`. SQLite computes `t.n + 1` before it looks up a row of `r`. So the
check waits for the parts before it that read `t` alone, but it also runs for a row of `t` that
an `r.k == t.k` before it leaves out, and in a `left join r` for one that a `t.n < 100` before it
in the `on` leaves out. Only behind a part of the kinds named above, not behind one over plain
columns of tables, it waits for these too

- where a set operation in `from` that is not `AS MATERIALIZED` computes `r.id` with a check, and
- in a `same_value(r.id, t.n + 1)`.

SQLite then cannot look up a row of `r` by this part, and reads every pair of rows where no other
part finds them, as `r.k == t.k` does. Elsewhere put the guard inside the operand:
`r.id == (t.n + 1 if t.n < 100 else None)`. A part that does not read `t`, as `r.k < 9` or the
`on` of another JOIN, holds no check back: also where it leaves out every row of `r`, the check
can run.

In `any(...)` and `not any(...)`, SQLite can wait until it finds a row of `r` to test even
a guard over `t` alone if the guard holds a SELECT. For example, in
`any(round(t.price / 3, 2) > 0.5 and same_value(r.id, t.n * 2) for r in rates)` with a
`Decimal` price, the whole `same_value` waits for the quotient. The same holds for
`r.id == t.n * 2` and for a guard on a checked column that the SQL puts in a SELECT.
A plain `t.n < 100` leaves the index on `r.id` available.

A nested `any(...)` or `not any(...)` can guard either comparison too. In
`any(any(w.k == t.k and w.ok for w in flags) and r.k == t.k and r.id == t.n * 2 for r in rates)`,
SQLite can find `r` by an index on `k`. The inner `EXISTS` is tested against zero so it
runs before the multiplication even if SQLite uses the index. If the test fails,
SQLite skips the multiplication. If it passes and the comparison runs, an overflow
still fails the statement.

A read of a whole relation counts as such a part where the SQL of that relation holds a
subquery of its rows. The parts of a table that SQLite writes into its reader stand before those
of the reader.

Where SQLite finds the rows of an `or` by several indexes, it writes the other parts of the
`where` and of the `on`s into each branch, but computes a subquery in them once, from the
index of the first branch, and would lose rows. It leaves out a part in which it sees the
subquery, but it sees none that comes in with a column of a relation or stands behind a
COLLATE. So beside such an `or`, a part that holds one stands in a form that SQLite does not
copy, or shows it the subquery. Over a table `t` whose `c1` is such a SELECT, an `any(...)`
or a `Decimal` quotient:

| Part | SQL |
| --- | --- |
| `c1 < u or m == 2` | `CASE WHEN (c1 < u) <> 0 THEN 1 ELSE m = 2 END` |
| a `Bool` column of the table | `+f` |
| `x.u > t.c1`, with a value of another input, also in an `any(...)` | `x.u > (SELECT t.c1)` |

The last still finds the rows of `x` by an index. SQLite does not compute `c1` there beside a
NULL in `x.u`, so a check in it does not fail for that pair alone.

The other `or` can stand in the same `where`, in an `on`, a `having` or an `any(...)`, in a
relation that SQLite writes into this one, or in a reader. SQLite moves a test of a reader also
into a relation that is `distinct` or a set operation, and into one with windows where it reads
only their partition keys. Beside another `or`, SQLite tests the `CASE` on each row
that the other parts leave. The `CASE` itself cannot drive an index search.

SQLite computes each branch of such an `or` by itself where indexes find the rows of all, and
runs the right operand first where only the left one reads a relation. So a check that comes in
with a column, as `c1` or a product that a table computes, stands behind the branches before it.
For `id == 9 or (n == 5 and x > c1)` the SQL is

```sql
`s0`.`id` = 9 OR (`s0`.`n` = 5 AND CASE WHEN `s0`.`id` = 9 THEN 1 ELSE `s0`.`x` > `s0`.`c1` END)
```

The whole `or` is one `CASE` where such a check is all that a branch holds and a branch before it
reads a relation, as in `n in keep or x > c1`. So is one that reads a relation and has more than
eight branches, where a test in the branch of the check itself does not guard it.
Any other `or` of more than eight branches stays plain. Where indexes find the rows of all of them,
SQLite can then run a check also for a row that an earlier branch takes, and the statement fails if
this check does.

### Indexes of an `or` over texts and times

Project SQL compares `Text`, `Date`, `Timestamp` and `Instant` values by their bytes, whatever
collation the file gives a column, and names the collation `BINARY` for that. SQLite 3.53.2 looks
for no index in an `or` in which it sees a `COLLATE`, neither for several values of one column nor
for each branch. SQLite 3.53.1 did. So where an `or` compares texts or times of an input, the SQL
reads this input through a subquery. The subquery lists the columns that the SELECT reads and
gives the collation to each one that is kept as text. The comparisons in the `or` then name none:

```pietto
query urgent:
    from orders
    where note == "late" or amount == 500
    select id
```

is

```sql
SELECT `s0`.`id` AS `id` FROM (SELECT `s0`.`id`, `s0`.`amount`, `s0`.`note` COLLATE BINARY AS `note` FROM `main`.`orders` AS `s0`) AS `s0` WHERE (`s0`.`note` = 'late') OR (`s0`.`amount` = 500)
```

SQLite merges the subquery into the query and finds the rows by an index on `note` and one on
`amount`. The rows are those of a `COLLATE BINARY` at each comparison. An input that an `==` of
two texts or times ties to one with a subquery gets one too. Other comparisons in the SELECT name
no collation either where each column in them comes from such a subquery, unless a part with a
[check](#checked-int-results) stands there before a test of one column with a constant.
`EXPLAIN QUERY PLAN` names the input by its alias as before, as in `SEARCH s0 USING INDEX`.

A computed value, as `lower(note)`, has no collation of its own, so SQLite compares it by its
bytes without a subquery. An `or` that compares only such values, as
`lower(note) == "late" or lower(code) == "x"`, needs none, and an index on such a call serves it.
In `lower(note) in names` the SQL names the collation after the column of `names`.

The SQL has this form for an `or` that is a part of a `where`, an `on`, a `having` or the test of
an `any(...)`, or a `Bool` output that is a whole part of the `where` or an `on` of a reader, if

- one input has in each branch a test by which an index can find its rows: `==`, `<`, `<=`, `>`,
  `>=`, a range, `in`, `is None`, `like` or `same_value` of a field, beside values that read no
  field of the same input, or a range of a constant between two fields. With a branch that has
  only a `!=`, a `not in`, two stored fields of one input or, beside a field in another branch, a
  computed value, no index of a column served the `or` on SQLite 3.53.1 either;
- no calculation with a [check](#checked-int-results) stands behind the first of these tests, as in
  `note == "late" and amount + 1 > 2 or note == "lost"`, and none in a later branch. Its SQL is a
  `CASE`, by which SQLite finds no rows. Name the value before the `where`: `let next = amount + 1`,
  then `note == "late" and next > 2 or note == "lost"`;
- a subquery can stand around the input of each text or time field that it compares;
- it compares no `Text(n)` of a field, except behind a text field as in `note == Text(n)`, and no
  call over a computed time that the SQL puts in [a subquery with a collation](#calendar-calls), as
  `c1 - at` where another table computes `c1`;
- it has at most eight branches where one holds a [check](#checked-int-results).

A subquery can stand around the `from` input, the right input of a JOIN and the input of an
`any(...)`, but not

- around the right input of a LEFT JOIN, if its `on` reads a text or time of that input or the
  SELECT has a `distinct` or a `count_distinct` of several fields;
- around a source that an `any(...)` reads, if the `any(...)` is a part of a `where` or of the test
  of another one, and another part of its own test is an `==` or a `same_value` of a field of the
  source with a value of the row around it;
- around the input of an `any(...)`, for an `or` in another one nested in it;
- around an input with a column named `true` or `false`, which SQLite names otherwise there;
- in a SELECT with a RIGHT, FULL or asof JOIN, or in one that SQLite writes into the right side
  of a LEFT or FULL JOIN or into the left side of a RIGHT or FULL JOIN.

In the `on` of a LEFT JOIN an `or` that only compares one text or time of the right input by `==`
with fields of earlier inputs is written as a list, as in
``ON `s1`.`note` COLLATE BINARY IN (`s0`.`note`, `s0`.`code`)``. So an index of several columns
serves it beside a test of another one. It stays an `or` where one of its values comes with a
[check](#checked-int-results) from another table, since SQLite computes all values of a list.

In any other `or` of this form there the earlier input brings the collation, and the SQL writes its
field first, as in ``ON (`s0`.`note` = `s1`.`note`) OR (`s1`.`id` = `s0`.`amount`)``. It turns
`visits.day < orders.day` into `` `s0`.`day` > `s1`.`day` ``, and a range into two such
comparisons. So the `or` compares each text or time of the right input there with a field of an
earlier input, and by no list. Where it, or an `or` in parentheses in it, begins with two `==` of
texts or times, the second has an `AND 1`, as in
``ON (`s0`.`note` = `s1`.`note`) OR (`s0`.`code` = `s1`.`code` AND 1)``. Without it SQLite makes a
list of an `or` of `==` over one column, and compares that by the collation of the column. Two
columns of a view, or of a table of the project, can be one column of the file. With the `AND`
indexes still serve each branch. A `like` compares bytes and needs no collation.
SQLite looks up the collation that the file gives the compared column of the right
input, so such a query fails with `no such collation sequence` where the connection lacks it. An
outer JOIN that [counts as INNER](#sql), and whose right input has a subquery or is a relation
with one, is written as `INNER JOIN`.

A column that is kept as text loses its declared type in the subquery. So a client that converts
values by it, as Python's `detect_types=sqlite3.PARSE_DECLTYPES` does, gets the text. An index on an
expression over such a column, as `lower(note)`, and a partial index with a condition on it serve no
other test of the query and no `order by`. For a test, name the value first: `let low = lower(note)`,
then `low == "late" and (...)`. For an order, name it in a table that the query reads.

Beside such an `or`, a test in an `any(...)` that reads only the row around it, as
`orders.id == 5`, finds that row by no index. Write it beside the `any(...)`.

A `limit` does not protect a row that the query drops, even with a unique order. A scan in `id`
order can stop after the first match for `order by id limit 1`. A search by the index of each
branch finds every match and sorts them, and a time that a later match shifts out of range fails
the statement. Guard the shift on the row itself.

Where this form passes a [limit on bytes](#compile-refusals), the SQL keeps the collation at each
comparison, and is refused with `PIE-B1007` only where that text passes the limit too. SQLite
chooses the plan, so no form guarantees that it uses an index. Without the statistics of `ANALYZE`
it can prefer the indexes of an `or` to a better index or order, as 3.53.1 did.

#### An `or` that still reads the whole table

Any other `or` keeps `COLLATE BINARY` at its comparisons, and SQLite 3.53.2 finds no rows by it. A
filter then reads the whole table. A JOIN or an `any(...)` reads its input again for each row,
which on large tables can pass the deadline of `sqlite_file`. These forms used an index on SQLite
3.53.1:

| The `or` | Write |
| --- | --- |
| in the `on` of a LEFT JOIN, compares a text or time of the right input with a constant or a computed value | this value as a column of a table `small` in `from`: `low = lower(note)`, then `visits.note == small.low or visits.id == small.amount` |
| in the `on` of a LEFT JOIN, compares a text or time of the right input by a list | an `==` for each value: `visits.note == orders.note or visits.note == orders.code or visits.id == orders.amount` |
| reads a text or time of the right input of an earlier LEFT JOIN, whose `on` reads one too or which stands beside a `distinct` | a table with that LEFT JOIN, and the next JOIN over this table; for an `any(...)`, one for each branch; in a `where` that keeps no row without a match, an INNER JOIN in place of the LEFT JOIN |
| stands in a table that a LEFT JOIN reads as its right input, by another test than `==` | for several values of one column a list, `note in ("late", "lost")`; else `select distinct` in that table, with a field that is unique there |
| stands beside a RIGHT, FULL or asof JOIN | a table with the filter or the JOIN that holds the `or`, and the other JOIN over this table |
| stands in an `any(...)` where one of its inputs can have no subquery | one `any(...)` for each branch: `any(v.note == orders.note for v in visits) or any(v.id == orders.amount for v in visits)` |
| stands in an `any(...)` beside an `==` with a constant, `(v.note == orders.note or v.code == orders.code) and v.kind == "a1"`, over a table with no index on these columns | an index on them, or a table of the rows with that constant, `where kind == "a1"` with `select distinct note, code`, and the `any(...)` over this table |
| compares `Text(n)` of a field with a constant, or a call over a computed time in a subquery of its own | a name for the value or for the test, in a `let` or in a table that the query reads: `let gap = c1 - at`, then `id == 9 and gap > hours(1) or amount == 500` |
| compares a field with another of the same input that is one value for all rows, as `h = scalar r.c` in a table | the value itself: `day >= scalar r.c` |
| has more than eight branches, one with a check | `amount in (100, 200, 300) and far > at`, where each branch has the same check |

An `or` over fields of other types names no collation, and a [single file](#single-files) names none
at a column. Both keep their indexes.

### A constant beside a joined text or time

By `visits.day == "2000-03-05"` SQLite can find the rows of each input that an `==` ties to
`visits.day`. SQLite 3.53.2 carries the constant over only where it sees no `COLLATE` at the
column. So in a query with a JOIN or an `any(...)`, where another test reads the column too, the
collation stands behind the constant, but not beside
[a call over the column](#a-constant-beside-a-call-over-its-column). An `==` with another input then
has this column on its right:
on the left SQLite counts the constant twice, and can take the index of the column before one that
finds fewer rows. Where a constant fixes both columns, the one of the later input stands there, and
in an `any(...)` the one of its own input. The constant can also be a parameter or another value that
reads no row:

```pietto
query visited:
    from orders
    cross join visits
    where visits.day == orders.day and visits.day == "2000-03-05"
    select order_id = orders.id, visit_id = visits.id
```

is

```sql
SELECT `s0`.`id` AS `order_id`, `s1`.`id` AS `visit_id` FROM `main`.`orders` AS `s0` CROSS JOIN `main`.`visits` AS `s1` WHERE ((`s0`.`day` COLLATE BINARY = `s1`.`day`) AND ((+`s0`.`day`) COLLATE BINARY = `s1`.`day`)) AND (`s1`.`day` = '2000-03-05' COLLATE BINARY)
```

SQLite finds the rows of both tables by their indexes on `day`. This holds in a `where`, in the test
of an `any(...)` and in the `on` of an INNER JOIN. SQLite 3.53.1 also carried over these, and 3.53.2
does not:

- a list, a range, a `like` or a `same_value`, as `visits.day in ("2000-03-05",)`;
- a constant behind a part with a [check](#checked-int-results), or in a query in which a check
  reads a text or a time. SQLite writes the constant into that check too, and would run it before
  any row;
- a constant that is the only test of its column in a table that the query reads;
- a constant beside [a call over its column](#a-constant-beside-a-call-over-its-column);
- a constant over a second `==`, as from `a.day` to `c.day` in
  `b.day == a.day and b.day == c.day and a.day == "2000-03-05"`;
- an `==` that follows from two others, also without a constant, as `a.day == c.day` from
  `b.day == a.day and b.day == c.day`.

A `cross join` keeps its order, so SQLite then reads whole each input that the constant does not
reach, and every pair of rows where these are two. Write
`inner join visits on visits.day == orders.day`: SQLite can start from the input that has the
constant. In an `any(...)`, or to keep the `cross join`, test each of the tied fields with the
constant. For three inputs that two `==` tie, write `inner join`s in the order of these, or the
third `==`.

Behind a part with a check the collation stays at the column, so SQLite cannot use the constant to
skip the check, and runs it for each row of the first input. In
`visits.day == orders.day and orders.amount * 7 > 5 and visits.day == "2000-03-05"` an order of
another day whose product overflows fails the statement. On SQLite 3.53.1 an index on `orders.day`
kept that order from the check. Guard the calculation itself, as in
`(orders.amount * 7 > 5 if orders.day == "2000-03-05" else False)`. Where the constant stands in a
`having`, or in a query that reads the table with the check, SQLite can still skip the check for the
rows that the constant leaves out.

### A constant beside a call over its column

SQLite writes the constant of `late.note == "Late"` into the other tests that read `late.note`. It can
then compute `lower(late.note)` before it has found a row of `late`. With an index on that call, as
`CREATE INDEX low ON orders (LOWER(note))`, SQLite 3.40 to 3.54.1 reads the value from the index all
the same. The value is then NULL or that of an earlier row, and the query loses rows or gives too
many, without an error. SQLite 3.55.0 does not have this fault.

The contract does not say which indexes a table has. So if a condition computes with a column, the
collation stands at that column in each test with a constant, also for a number or a `Bool`:

```pietto
query answered:
    from orders
    let late = orders
    inner join late on lower(late.note) == lower(orders.note)
    where late.note == "Late"
    select id = orders.id, late_id = late.id
```

is

```sql
SELECT `s0`.`id` AS `id`, `s1`.`id` AS `late_id` FROM `main`.`orders` AS `s0` INNER JOIN `main`.`orders` AS `s1` ON (LOWER(`s1`.`note`)) COLLATE BINARY = (LOWER(`s0`.`note`)) WHERE `s1`.`note` COLLATE BINARY = 'Late'
```

The `COLLATE BINARY` changes no value, and SQLite still finds the rows of `late` by an index on `note`.
But it carries a constant beside a `COLLATE` nowhere. `amount == 5` is
`` `s1`.`amount` COLLATE BINARY = 5 `` there. SQLite then uses no partial index for this test, as
`CREATE INDEX fives ON orders (id) WHERE amount = 5`.

That condition can be any `where`, `qualify`, `on` or `any(...)` of the statement, also in a table or
query that it reads. These count:

- a call, a calculation or a `like`, also in a field that a table computes, as `low = lower(note)`;
- a field that the SQL converts, as an `Int` beside a `Float`, and each one in the `on` of an outer JOIN
  with a list, where the SQL [can have a `COALESCE`](#sql);
- a test whose result another one reads, as in `(late.amount > 2) == orders.ok`, and each field in an `or`,
  a `not` or a range that also holds one of these or an `any(...)`;
- each field in the tests of a SELECT with a RIGHT or FULL JOIN behind a JOIN whose `on` has an `or`, and in
  those of its reader, where the SQL can have a [`+` before a test](#sql).

A null test and an `and` with `False` can be constants too, as in `late.ok == (orders.id is None)`: SQLite
knows the result where the column of `orders.id` is `NOT NULL`.

A call over `stops.day` counts for `late.day` too, if an `==` ties the two. But SQLite computes a table
with groups or a `limit`, and one that is [computed once](#queries-over-tables-and-queries), by itself. So
its tests and those of its readers do not count for each other, nor does a `having` for the `where`: SQLite
carries no constant from one to the other. The `+` that the SQL puts before a [joined date or time](#sql)
counts for that field alone, and not for a field of such a table. Every other constant keeps its form, also
beside a call that only a `select` has.

SQLite then carries the constant to no [joined text or time](#a-constant-beside-a-joined-text-or-time)
either. After a `cross join`, which keeps its order, it reads each row of the first input. And it can
compute a joined table with groups, a window or a set operation, as the totals of each day, for all days in
place of the one of the constant. Test each of the joined fields with the constant: that avoids both.

SQLite then also computes the call for each row that the constant finds, where it could compute it once
before. So it cannot start from the rows of the other input that have this value. An example is
`inner join orders on orders.customer_id == customers.id` with
`where customers.tier == 3 and orders.tier == customers.tier + 1`. Without the statistics of `ANALYZE`
SQLite can take an index on `orders.tier` and pair each customer of tier 3 with each order of tier 4.
With 20,000 rows in each table and seven tiers this took a second in place of two milliseconds. Run
`ANALYZE`, or write the value of the call yourself, here `orders.tier == 4`.

The contract does not say what a view of your database holds either. A view that computes such a
call, or that keeps the rows with such a constant, can meet the fault in a query that reads it. Write
it as a table or query of the project.

### Durations

A [`Duration`](../language.md#durations-instants-and-time-zones) is an INTEGER of
microseconds. `UNIXEPOCH` reads whole seconds of a stored time, and the six
digits after the point follow. In this table `us(t)` stands for
`UNIXEPOCH(SUBSTR(t, 1, 19)) * 1000000 + CAST(SUBSTR(t, 21, 6) AS INTEGER)`.

| Pietto | SQL |
| --- | --- |
| `b - a` of two `Timestamp` values | `us(b) - us(a)` |
| `b - a` of two `Date` values | `(UNIXEPOCH(b) - UNIXEPOCH(a)) * 1000000` |
| `minutes(30)`, and alike for the other units | `30 * 60000000`, behind a check where the count is not bounded |
| `w + v`, `w - v`, `w * n` | the same, behind a check where the bounds do not prove the result |
| `-w`, `abs(w)` | `-w`, `ABS(w)` |
| `w / n`, `avg(w)` | the [quotient or average](#decimal-quotients-and-averages) of whole numbers, rounded once to a microsecond |
| `total_seconds(w)` | `+w`: the microseconds are the units of a [`Decimal(18, 6)`](#decimal-values), and a result column holds its text, such as `1.500000` |
| `ts + w`, `ts - w`, `w + ts` | `DATETIME((u + 1000000000000000000) / 1000000 - 1000000000000, 'unixepoch') \|\| '.' \|\| SUBSTR(u + 1000000000000000000, -6)`, where `u` is `us(ts) + w`, behind a check |
| `d + days(n)`, `d - days(n)`, `days(n) + d` | `DATE(UNIXEPOCH(d) + days(n) / 1000000, 'unixepoch')`, behind a check |
| `date_bin(minutes(15), ts)` | `DATETIME((UNIXEPOCH(SUBSTR(ts, 1, 19)) + 30610224000) / 900 * 900 - 30610224000, 'unixepoch') \|\| '.000000'` |

`date_bin` counts from a bucket that starts at or before 1000-01-01, so that the
integer division rounds down. Where a bucket starts before that day, as a week
does, a check fails for the times in it. A width or an origin with parts of a
second is counted in microseconds.

A `Duration` stands where an `Int` stands as a key, in a comparison, `in`,
`coalesce`, `count`, `min`, `max`, `sum`, `avg` and the value functions of a window. A
result past 999999999999999999 microseconds fails the statement, a `sum` also
where only its total does:

```sql
CASE WHEN n * 3600000000 NOT BETWEEN -999999999999999999 AND 999999999999999999
    THEN json_extract('{}', 'Pietto Duration overflow: the result is outside -999999999999.999999 to 999999999999.999999 seconds; filter the rows first')
    ELSE n * 3600000000 END
```

A divisor of 0 fails with `Pietto Duration division by zero: ...` where the `Duration`
is not `None`. `avg` adds the high and the low halves of its values, so that its sum
cannot leave 64 bits, and takes every frame.

`sqlite_file` names the failures `duration_overflow`, `duration_division_by_zero`,
`timestamp_out_of_range` and `date_out_of_range`, and returns a `Duration` as Arrow `duration[us]`. Moved
times read their operands several times, as nested [calendar calls](#calendar-calls)
do, and name one that another table computes in the same way. A move,
a difference and a bucket counted in microseconds take the microseconds of a
moved time instead of its text.

SQLite projects do not write an
operation with a literal `None` yet (PIE-B1003 `expression_not_admitted`).
[Single files](../language.md#sqlite-single-files) write this SQL too, also with a
literal `None`, as `n + None`, but not `total_seconds(w)`, since they have no `Decimal`;
they refuse it, `avg(w)` and an `Instant` with PIE-B1000. They write `w / n` as
`w / n + w % n * 2 / n`, whose last term is the unit that the rounding adds, behind a test of
a zero divisor. Each quotient of a quotient in one query so doubles the SQL and its time:
divide once by the product, `w / (a * b)`, or in a table for each step.

### Instants

An [`Instant`](../language.md#instant-sql) is the text of a timestamp in UTC, in the format of
[a `Timestamp`](#civil-dates-and-timestamps). `j - i` and `i + w` are the forms above, and a
moved one outside 1000-01-01 to 9999-12-31 23:59:59.499999 fails with `instant_out_of_range`.
`local(i, "UTC")` is `i` and `instant(ts, "UTC")` is `ts`; `instant("2024-01-31 00:00:00", "UTC")`
is the text `'2024-01-31 00:00:00.000000'`. SQLite has no time zones, so another zone is
PIE-B1003 `time_zone_not_admitted`.

A file may keep an `Instant` as an INTEGER instead, the microseconds since 1970-01-01 00:00:00
UTC. Each read of such a column `u` is its text:

```sql
(DATETIME((u + 1000000000000000000) / 1000000 - 1000000000000, 'unixepoch')
    || '.' || SUBSTR(u + 1000000000000000000, -6))
```

No index over the column serves a comparison with that text, but one serves the equality of
two such columns, which are compared as they are stored. A `check` that a relationship finds a
row of another table (`any(...)`) converts the value of the checked table to the storage of the
other one, where the two storages differ, so that an index over the other column serves it.
`sqlite_file` returns either as Arrow `timestamp[us, tz=UTC]`.

### Text patterns and padding

On SQLite, `lower` and `upper` convert ASCII letters only, preserve NULL
and leave every other character unchanged. For example, comparing
`lower(name)` with `"école"` does not match `"ÉCOLE"`. Single files use
the same conversion. No Unicode extension is loaded.

A literal `like` pattern is case-sensitive. The compiler consumes the
`!` escape, translates `%` and `_` to GLOB wildcards and quotes GLOB's
own metacharacters. It refuses a translated pattern over 50,000 UTF-8
bytes or a literal U+FFFD, U+FFFE or U+FFFF in the pattern. SQLite
cannot distinguish all three while matching. Project inputs exclude NUL.
`ends_with` accepts text operands and propagates NULL. For `lpad`, use a
direct text column or literal, a literal width from 0 to 256 and a single
literal fill character. Padding never shortens a longer string.

### Aggregate inputs and integer sums

A group predicate counts as a match only if it is true. An empty selection
gives zero for a count and [for a `sum`](../language.md#a-sum-over-no-rows). For an empty group,
`any` is false and `all` is true. An ordered `string_agg` takes a direct
Text field, a literal separator without NUL (the empty string is allowed)
and one or more order keys, each a field or a `let` value. The call keeps the written directions
and ties. Add a unique final key for a reproducible order. It skips NULL
values and returns NULL if none remain.

A multi-field `count_distinct` must be the sole result of a global
aggregate without ordering. A derived SELECT excludes any tuple with
a missing field, then applies DISTINCT to the individual values with
BINARY comparison. The outer COUNT returns zero for no rows.

For a direct integer field `x`, `median(x)` and `quantile(x, q)` use
`PERCENTILE_CONT(CAST(x AS REAL), q)`. The fraction is a Float literal
in [0, 1], with 0.5 for a median. NULLs drop out before interpolation.
An empty sample gives NULL. Of a `Float` they are
`(PERCENTILE_CONT(x * 0.5, q) * 2.0) + 0e0`: SQLite adds a part of the difference of two
values to the first of them, and the difference of two halves never passes
binary64. A value below about 2.2e-308 can lose its last digit in its half.

For `first` and `last`, use a direct field of a physical source and
an order whose fields together with the grouping fields cover a unique key
of fields declared without `None`. A `where note is not None` satisfies
`check` for a `note: Text | None`, but not this rule. The value cannot be `Bytes`
or `UUID`, nor a field of the order `Bytes`. The file reader checks the
key before running the query. A derived table, which lists only the columns
that the clauses around it name, ranks rows per group with `ROW_NUMBER`. A column
named `true` or `false` in any case ends in `_` there, since SQLite would name it by its place.
`last` reverses every key direction. Only rank one contributes to
`MAX(CASE WHEN ... THEN x END)`, so a NULL there stays NULL.
No `where`, `group by` or other aggregate in the query
reads a `let` that computes a value, as `sum(v)` for `let v = amount + 1` does.
A `having`, an `order by`, a window and an expression such as
`coalesce(first(price, order by id), 0.0)` can read a `first` or a `last`. For the
last three a [relation](#clauses-that-read-a-computed-value) of its own ranks the rows.

SQLite's `SUM` of integers fails as soon as a partial sum leaves signed 64
bits, even when the total fits, so the order of the rows can decide it. The SQL
writes `SUM(x)` where a proof excludes that, for a filtered or a window sum too:

- The input range lies on one side of zero. Then only a total outside signed
  64 bits fails. A direct field also has one sign per group or partition when it
  is itself a key, or a required filter comparison with zero proves that sign.
  A comparison in one arm of an `or` alone gives no such proof. The frame of
  a window sum starts at `unbounded preceding` and ends at `current row` or
  `unbounded following`.
- For a finite `rows` frame, both bounds on the input times the frame width
  plus one extra row fit a signed 64-bit integer. The extra row covers
  accumulation before eviction.
- A single source without JOINs, read directly or through other queries, can
  bound all partial sums. Multiply the sizes of the non-null Int and Bool
  domains in a declared unique key. For example, a unique integer ID between 1
  and 10 limits the input to ten rows. With amounts from −100 through 100 every
  partial sum is between −1000 and 1000 in any scan order. Then the
  statement relies on one such key, and the file route checks it: the first in
  declaration order whose bound suffices, among the keys that hold no other
  declared key. A nullable key gives no such bound.
- The `limit` of a query that this one reads bounds the rows in the same way;
  where it suffices, the reader checks no key. So do the at most 2^48 rows of a
  SQLite table, for a range inside −32768 to 32767.
- A plain `group by` on one table emits at most one row per key tuple.
  For `Int` and `Bool` keys the product of their domain sizes bounds the
  number of rows a direct reader can sum. Each nullable key adds one choice to
  its own domain. For example, grouping by a nullable `Bool` can produce
  three groups even with no declared unique key.

Every other sum adds the high and the low 32 bits of the values apart, and
joins the two where the total fits:

```sql
CASE WHEN SUM(x >> 32) + (SUM(x & 4294967295) >> 32) BETWEEN -2147483648 AND 2147483647
THEN (((SUM(x >> 32) + (SUM(x & 4294967295) >> 32)) << 32) | (SUM(x & 4294967295) & 4294967295))
WHEN SUM(x >> 32) IS NOT NULL THEN ABS(-9223372036854775807 - 1) END
```

This inner expression and the direct SQLite `SUM` both give NULL with no
values to add. Where that can happen, Pietto wraps the expression in
`COALESCE(..., 0)` so that [the sum is zero](../language.md#a-sum-over-no-rows).
A total outside signed 64 bits still fails with SQLite's `integer overflow`.
The split calculation holds for up to 2^31 - 1 rows in a group or frame. Past that the statement may fail, but never gives a
wrong total. SQLite computes each of the two sums of a group once. In a window it
runs each call of the text by itself, over one sort. Over 500,000 rows in memory a
grouped sum took about as long as `SUM(x)` and a running window sum about twice as
long, so an `int_range` that gives a proof is worth declaring for a large window.
Execution limits supply no evidence for SQL that may run separately.

### Outputs computed over aggregates

In a relation with a `group by` or an aggregate, a result field can compute
over the aggregates of [admission](#admission), the `group by` keys and
literals. The `select` needs at least one aggregate: without one, `check`
refuses `lower(region)` or a literal beside the keys (PIE-S2320). An output
uses the arithmetic, the calls, the tests and the conditionals that rows use:

```pietto
query regions:
    from orders
    group by region
    select:
        region
        mean = sum(price) / count(price) if count(price) > 0 else None
        spread = max(amount) - min(amount)
        paid = sum(price)
        size = "large" if count() > 100 else "small"
    order by mean desc, region
    limit 10
```

- `+`, `-`, `*` and `/` take two `Float` values or a `Float` and an `Int`,
  as in a row: `sum(price) / 2` is a `Float`. Each result has the [checks](#checked-float-results)
  of `Float` arithmetic, so `sum(price) / count(note)` fails the query for a
  group without a `note`.
- `Int` arithmetic is [checked](#checked-int-results) where its bounds do not
  prove it. A key and a `min` or `max` have the `int_range` of what they read,
  and a count and a sum the bounds that the number of rows gives. So
  `count() + 1` and `sum(amount) / 100` need no check, and
  `sum(amount) / count()` checks its divisor.
- `order by` orders by the position of such a field, and `having` reads it by
  its name. `HAVING` writes the expression itself.

These stay refused in such an expression: `count_distinct` of several fields
(rule 10), which shapes the whole statement and stands as a result field of its
own; every call that a row cannot use on SQLite, `round` among them (rule 9);
and `lpad` of a key. On every target `check`
refuses `round(avg(x), 2)` of a `Float`, whose `round` takes no digits
(PIE-S2104).

### Subtotals

SQLite has no grouping sets. For [`rollup`, `cube` and `grouping sets`](../language.md#subtotals-and-totals)
the compiler writes a relation of the groups with one SELECT for each set, joined by `UNION ALL`:

```pietto
query regions:
    from orders
    group by rollup(region)
    select:
        region
        all_regions = grouping(region)
        lines = count()
```

is

```sql
WITH `q0` AS (SELECT `s0`.`region` AS `c0`, 0 AS `c1`, COUNT(*) AS `c2` FROM `main`.`orders` AS `s0` GROUP BY `s0`.`region` COLLATE BINARY UNION ALL SELECT NULL AS `c0`, 1 AS `c1`, COUNT(*) AS `c2` FROM `main`.`orders` AS `s0`) SELECT `s0`.`c0` AS `region`, `s0`.`c1` AS `all_regions`, `s0`.`c2` AS `lines` FROM `q0` AS `s0`
```

- A key that a set totals is `NULL` in its SELECT, and `grouping(k)` and `grouping_id(...)` are
  numbers there. The SELECT of the set `()` has no `GROUP BY` and returns its one row for an
  empty table too.
- After a `where` or a JOIN every SELECT reads one relation of the rows, which SQLite computes once.
  So it does with a table or query that the groups read, but where that has a
  [checked](#checked-int-results) value that an aggregate reads for some rows only: computed once,
  the check would run for each row.
- `having`, windows, `distinct`, `order by` and `limit` read the relation of all groups.
- `first` and `last` need an order that is total in the groups of each set, and stand here beside
  a `having` too. Each set ranks the rows of the table for itself.
- The keys and aggregates are those of a plain `group by`. `count_distinct` of several fields stays
  refused beside a key (rule 10).
- The text grows with the number of sets. `cube` of 8 keys has 256 of them and fits with one
  aggregate or a few short ones. With five, a `sum` and an `avg` of a `Decimal` among them, it is
  BLOCKED with `PIE-B1007` `artifact_byte_limit_exceeded`: list the sets that you need.

### Checked `Float` results

A `Float` operation, `sum` or `avg` that has no finite result fails the
query, as it does on PostgreSQL. SQLite itself returns an infinity past the
finite range, zero for a product or quotient that underflows and NULL for a
zero divisor. So the SQL tests each result before it uses it:

```sql
CASE WHEN (`s0`.`price` + ?1) BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308
THEN `s0`.`price` + ?1
ELSE json_extract('{}', CASE WHEN (`s0`.`price` + ?1) IS NOT NULL
THEN 'Pietto Float overflow' END) END
```

A NULL operand gives a NULL path, and `json_extract` returns NULL for it. A
failed result gives a path that is not valid, and SQLite ends the statement
with `bad JSON path: 'Pietto Float overflow'`.

| Message | On the `sqlite_file` route | Raised by |
| --- | --- | --- |
| `Pietto Float overflow` | `float_overflow` | `+`, `-`, `*`, `/`, `sum` or `avg` past ±1.7976931348623157e308 |
| `Pietto Float underflow` | `float_underflow` | `*` or `/` of non-zero values whose result rounds to zero |
| `Pietto Float division by zero` | `float_division_by_zero` | `/` of a value that is not NULL by zero |

If an operand holds a check itself, as an operation or an aggregate does,
`(l IS NULL) + (r IS NULL)` stands before the test. It runs the checks of `l`
and `r` once each, and the text after it repeats both operands without their
checks.

A check runs only where SQLite runs its operation:

- `x if test else y` runs the branch that it takes. `and` and `or` do not
  run a right operand when the left one decides the result, and a range
  `lo <= v <= hi` does not run `hi` when `v` is below `lo`. So
  `1.0 / x if x != 0.0 else 0.0` never fails with a zero divisor, and neither
  does `x != 0.0 and 1.0 / x > 0.5` or `0.5 <= x <= 1.0 / x` as a value or in
  a test. For its value SQLite runs both operands of an `AND` or `OR` and both
  bounds of a `BETWEEN`. Where `r` or `hi` holds an operation, or reads a column that
  another table or query computes with one, the SQL is
  therefore `CASE WHEN l = 0 THEN 0 ELSE l AND r END`,
  `CASE WHEN l <> 0 THEN 1 ELSE l OR r END` or
  `CASE v BETWEEN lo AND NULL WHEN 0 THEN 0 ELSE v BETWEEN lo AND hi END`, with
  `l`, `v` and `lo` plain in the repeat. A range to NULL is 0 below `lo` and
  NULL elsewhere. In a chain, as `a or b or c`, one `CASE` tests each operand before a check:
  `CASE WHEN a <> 0 THEN 1 WHEN b <> 0 THEN 1 ELSE a OR b OR c END`.
  When a check comes in with a column of `l`, repeating that guard at every level of
  nested `and` and `or` can double the SQL at each step. SQLite tests a pair in order
  and stops at the first match. So the SQL can use `0 NOT IN (l, r)` for `and` and
  `1 IN (l, r)` for `or`, with the same result for NULL too.
  In a `where`, in the test of a conditional and in a `Bool` output used only as a whole
  part of its one reader's `where`, SQLite usually skips the right side by itself. A
  subquery on the left, even one read through a column, can make SQLite run the check
  first. The guard stays in that case.
- The parts that `and` joins at the top of a `where` or an `on`, or of the test
  of an `any(...)` over a source, have no fixed order. Where no index decides
  otherwise, SQLite tests those of one input in the order of the program, also [behind a
  computed time](#calendar-calls), but one with an `any(...)` after the others, except
  for the [guarded comparisons inside an `any(...)`](#calendar-calls) above. To keep a
  later check behind a `not any(...)`, or an `any(...)` read through a column, the SQL can
  give the check its own subquery. Behind an `any(...)` that is itself a part it
  [can run first](#calendar-calls). An
  `any(...)` stands before the others where a grouped query has a `having` that takes a
  relation of its own, as one over a key that `select` leaves out. So an
  index serves an
  equality of an `on` that also holds a check, as
  `a.id == b.id and 1.0 / b.x > 0.5`. A range there is two parts,
  one for each bound. With an index SQLite can test `1.0 / x > 0.5` before `ok`
  in `where ok and 1.0 / x > 0.5`, and then a row fails that `ok` would drop.
  SQLite writes the constant of `y == 2` into the other parts that read `y`, and
  `y != 0` would then leave out no row before `100 / y > 3`. So behind a part with a check
  such an `==`, or an `in` with one value, is `y IS 2` where another part reads `y`. An
  index finds its rows too. Beside a parameter it is `+y = ?N`, for which none does.
  A part that reads no column, as `1.0 / p > 0.5`, or none that varies, as
  `y / p > 0.5` beside `y == 0.0`, can fail before any row is read. The `on` of
  an INNER JOIN is one of these parts, and so is that of an outer JOIN that
  [counts as INNER](#sql), also where the JOIN stands in a query
  that folds into this one: `where 1.0 / x > 0.5` can fail for a row that the
  JOIN drops. After `from orders right join customers on customers.id ==
  orders.cust` that is an order without a customer, where another test leaves
  out the customers without an order. Only a test inside the part guards it:
  `where (1.0 / x > 0.5 if ok else False)`.
- A value in `select` fails only for a row that `where` keeps, and one in
  `having` only for a group of such rows. SQLite moves a part of a `HAVING`
  that reads group keys alone to the `WHERE`, where it can run first. Where
  such a part holds a check, the SQL is therefore
  `HAVING CASE WHEN COUNT(*) THEN ... END`, which it leaves in place. The tests of
  a `having` run in their order, and one that is None ends them as a False
  does: where one behind the first holds a check, the SQL is
  `HAVING CASE WHEN NOT COALESCE(t1, 0) THEN 0 ... ELSE tn END`. The `WHERE` of a
  query [over the groups](../language.md#conditions-on-groups) has the same
  form where the groups have none of its tests and something can fail. A test
  that holds a subquery, as some `Decimal` operations do, starts a second such
  `CASE`, joined by `AND`, with those behind it that can fail or read a
  parameter. Before the first `CASE` of a `HAVING` or of such a `WHERE` stands
  each test of group keys alone that itself has no check, parameter or subquery.
  SQLite can move it to the rows. An equality with a constant there, including
  a single-value `in`, uses equal bounds (`fee BETWEEN 2 AND 2`) so SQLite
  cannot replace the key with that constant in the `CASE`. A check in a key
  computed below the groups does not count as a check in the test. If another
  test reads that key, SQLite can compute it before the test that would leave
  the row out. Filter the rows in the `where` before computing such a key.
  A `sum` or `avg` is checked when its value is read, so SQLite returns the other groups
  where `having` drops the one that overflows by another test. PostgreSQL
  fails there.
- SQLite 3.53.1 does not run an operand that holds `any(...)` or a
  [read of a whole relation](#reads-of-a-whole-relation) if the other
  operand of a comparison is NULL, or if the right operand of an `and` or `or`
  decides the result. The result is then that NULL or that decision, even
  where a check in the operand would fail. PostgreSQL and SQLite 3.46.1 fail
  there. The operands of `+`, `-`, `*`, `/` and `%` always run, but for a
  `scalar r.c`: beside a NULL, a failure inside `r` does not show. Both sides of
  a comparison with a [`Decimal` quotient or
  average](#decimal-quotients-and-averages) run too, and so do those with a
  [calendar call](#calendar-calls) or a moved time, but for a comparison with a column
  of [another input](#calendar-calls).

The repeats make the SQL longer. `price + p` writes `p` three times, `price * p`
and `price / p` six times and `p / price` seven times, always as the same `?N`.
Beside an operand that is an operation itself, `p` stands once more. `l` of an
`and` or `or`, and `v` and `lo` of a range, stand twice where the SQL has the
`CASE` above. The [limits](#compile-refusals) on placeholders, bytes and depth
count the statement as written. A chain of more than 80 to 90 additions, or of
more than 50 to 60 multiplications or divisions, passes the limit of the public
document (rule 39).

`sum` and `avg` add in the order in which SQLite reads the rows, with its
compensated summation. A partial sum past the finite range fails even if later
rows would bring it back, and the order of the rows can decide it, as on
PostgreSQL.

### Checked `Int` results

An `Int` operation whose exact result leaves signed 64 bits, or that divides by
zero, fails the query, as it does on PostgreSQL. SQLite itself returns a `REAL`
for the first, and NULL for a zero divisor. So the SQL tests a result that the
`int_range`s of its operands do not prove:

```sql
CASE TYPEOF(`s0`.`a` / `s0`.`b`) WHEN 'real' THEN ABS(-9223372036854775807 - 1)
WHEN 'null' THEN json_extract('{}', CASE WHEN `s0`.`b` = 0 AND `s0`.`a` IS NOT NULL
THEN 'Pietto Int division by zero' END) ELSE `s0`.`a` / `s0`.`b` END
```

| Failure | Message | On the `sqlite_file` route |
| --- | --- | --- |
| `+`, `-`, `*`, unary `-`, `abs`, or the minimum divided by −1 leaves signed 64 bits | `integer overflow`, which `ABS` of the minimum raises | `int_overflow` |
| `/` or `%` of a value that is not NULL by zero | `bad JSON path: 'Pietto Int division by zero'` | `int_division_by_zero` |

Only `/` has both tests, `%` has the second one and the other operations the
first one. `abs(x)` is `ABS(x)`, which fails by itself. An operation that its
operands' ranges prove has no test: `amount / 2`, `amount + 1` below the
maximum, or `amount % k` where the `int_range` of `k` leaves out zero.
For `amount` from 1 to 3, `amount % 4` equals `amount`, so `7 / (amount % 4)`
needs no guard. With `amount % 3` the divisor can be zero and the guard stays.

A nested operand runs its own test in the first read of the result, and the rest
repeats it without the test. Where an operand holds both a test and an
`any(...)` or a [read of a whole relation](#reads-of-a-whole-relation), the test
`(l IS NULL) + (r IS NULL)` of [`Float` results](#checked-float-results) stands
first, before an operation without a test too. The test in such an operand can also
come in with a column that another table or query computes. Then
`(l IS NULL) + (r IS NULL)` stands first where the other operand can be `None`.
A check runs only where SQLite
runs its operation, by the rules there: `100 / n if n != 0 else 0` never fails, and a part of a `where` such as
`100 / n > 5` beside `n != 0` can. A part that reads no column can fail
before any row is read.

### `Decimal` values

SQLite has no exact decimal type. A contract says how the file keeps a
`Decimal(p, s)` field, and the SQL computes on its units, the value times
10^s as a signed 64-bit integer, never in binary floating point:

| Storage | A `Decimal(12, 2)` value 12.30 | Its units in the SQL |
| --- | --- | --- |
| `sqlite_decimal_integer` | the integer `1230` | `` `s0`.`price` `` |
| `sqlite_decimal_text` | the text `12.30`, with exactly `s` decimal places, and no plus sign, no other leading zero and no negative zero | ``CAST(REPLACE(`s0`.`price`, '.', '') AS INTEGER)`` |
| `sqlite_decimal_real` | the binary64 `12.3`, nearest to the value | ``CAST(ROUND(`s0`.`price` * 100.0) AS INTEGER)`` |

Before the statement runs, the [route](#attempt) tests every row of each column
that it reads, and fails with `PIE-R2007` `source_value_out_of_range` for a text
in another form, a `REAL` that is nearest to no value with `s` places and a
value outside the digits or the declared bounds. A caller that runs the SQL
itself can run the same test with [`emit-sql --kind check`](../language.md#data-rules-of-a-project).

```pietto
shape Line:
    id: Int
    region: Text
    price: Decimal(12, 2)
    rate: Decimal(5, 4)

source orders: Line = sqlite.table("orders")

query totals:
    from orders
    where price >= 9.99
    group by region
    select:
        region
        total = sum(price * rate)
        top = max(price)
    order by total desc
```

- `+`, `-`, `*`, a sign, `abs` and `sign` are exact, and a result has the
  [digits](../language.md#decimal-results) that it has on every target.
  Where the digits or the bounds of the operands do not prove that the units
  fit signed 64 bits, the SQL tests the result, as for an
  [`Int`](#checked-int-results). A result of more fails the statement with
  `bad JSON path: 'Pietto Decimal overflow'`, on the route `PIE-R3003`
  `decimal_overflow`. `Decimal(x, p, s)` fails in the same way for a value of
  more than `p` digits.
- A quotient of two number literals is a constant with
  [12 decimal places](../language.md#decimal-division), or more where a literal
  has more. The SQL holds it, as any number literal, at the fewest places that
  it needs: `price * (7.25 / 100)` is `` `s0`.`price` * 725``, and the result
  column writes the zeros that its type has. A constant that needs 12 places,
  such as `30.0 / 365`, stands [in two integers](#decimal-quotients-and-averages).
- A comparison, chain, membership test or JOIN match brings both sides to the
  most decimal places of the two and compares integers. A literal, or a
  [top-level constant](../language.md#top-level-constants), with more places
  than the value stands as the units that compare alike: `qty < 1.5` of a
  `Decimal(6, 0)` is `qty < 2`, and `qty == 1.5` is false, and NULL where `qty`
  is NULL. Two literals compare by their own values.
  A `Decimal("7.2199999991")` counts as a value with the places that it
  writes. It stands as a literal does only where signed 64 bits do not hold
  its own units. Beside a `Float` such a constant with decimal places, a
  top-level one too, can be refused with `expression_not_admitted`: write the
  plain number there.
  Where the units of both sides can leave 64 bits at the common places, the SQL
  tests them and fails with `decimal_overflow`.
- `sum` adds the quotients and the remainders of the units by 10^9 apart,
  and the result column joins them. So a total that is only a result is exact
  far past 64 bits, also beside a window or a `qualify` and through a query
  that shows it, as a column or as `scalar r.total`, and only more than 10^9
  rows in one group or frame can fail the statement. An `order by` of an output,
  and a `having` that only compares outputs with each other and with numbers
  without a sign, compare the high and the low 32 bits of such a total. A native
  `SUM` stands where the declared bounds or a finite `rows` frame prove that it
  fits.
- A total that anything else reads is one 64-bit integer again: in
  `sum(price) * 2` or `coalesce`, in any other `having`, such as `total > -1`,
  one with a constant, `in` or `not`, in a `qualify`, as the key of a window over
  the groups, as an `order by` key after grouping beside a window or beside a
  `qualify` that reads a [relation of its own](#filtering-by-a-window), and where
  a query over this one tests, joins, groups, orders or computes by it, or leaves
  it out of what a `select distinct` returned. It fails with `decimal_overflow` past
  9223372036854775807 units, and never gives a wrong number. With two decimal
  places that is about 92,233,720,368,547,758. As the
  divisor of a quotient, as in `sum(price) / sum(cost)`, it fails past
  9,223,372,036,854,775 units, with two decimal places 92,233,720,368,547.75.
- A result column is the canonical text of the value, with the storage
  `sqlite_decimal_text` and a `decimal` domain of the result's digits without
  bounds, whatever the storage of the field. `execute()` returns
  `decimal.Decimal` values in an Arrow `decimal128` column.
- A computed value holds at most 18 decimal places (rule 9a). So a quotient or
  an average, which has 12, takes no other one as a factor. Round the first
  factor: `round(a / b, 4) * c`.

### `Decimal` quotients and averages

One 64-bit integer of the twelfth decimal place would hold no quotient above
9,223,372. So the SQL holds a quotient, an average and what is computed from
one in two integers with the sign of the value, its whole part and its decimal
places. Inside a statement both stand in one text of a fixed width, the whole
part plus 5 * 10^18 and then the places plus 5 * 10^s, as
`'50000000000000000035333333333333'` for `10.00 / 3`. Such texts compare and
sort as their values do, so comparisons, keys, `in`, `min`, `max`, `distinct`,
`lag` and JOINs read them as they are.

- `a / b` divides step by step, the rest times 10^3 or 10^6 at a time, and
  rounds once, at the places of its [type](../language.md#decimal-division).
  A `round` around one quotient or average, also with `+`, `-`, `*` or a sign
  between them, computes the whole fraction first and rounds that once.
- `avg` adds the quotients and the remainders of the units by 10^9 apart, as
  `sum` does, and divides the exact total by the count. A window average is
  exact in every frame.
- Beside a window over the groups, a `qualify` or an `order by` that reads a
  `first` or a `last`, the groups are a relation of their own. An average that a
  `round` around it reads there has its totals and its count behind its text, as
  in `'50000000000000000005383333333333[0,115,3]'`. So the `round` takes the whole
  fraction there too, and every other reader the text alone.
- A `SELECT` without a table that held a window function would see one row. So
  where a result is a window average, or shows a window over quotients or
  averages, the SELECT with the windows is a derived table, as
  [beside a `qualify`](#filtering-by-a-window), and the one around it computes or
  shows the values and has the `order by` and the `limit`.
- `median` and `quantile` read the sorted values of a group at the two places
  around the position and add the parts of each in integers. The result is
  exact and has the decimal places of the value and of the fraction, together
  at most 18, and the fraction at most 9. The sorted values are one text of
  20 bytes for each value and more for each quotient, and SQLite holds no text above 10^9 bytes.
- A `round` to at most 6 places and `%` give one 64-bit integer again.
- `Float(x)` is the binary64 nearest to the value, ties to even.

| Failure | Message | On the `sqlite_file` route |
| --- | --- | --- |
| `/` or `%` of a value that is not NULL by zero | `bad JSON path: 'Pietto Decimal division by zero'` | `decimal_division_by_zero` |
| A value past the limits below | `bad JSON path: 'Pietto Decimal overflow'` | `decimal_overflow` |

No limit gives a wrong number. Each one fails the statement:

- a whole part above 4,000,000,000,000,000,000;
- a divisor past 9,223,372,036,854,775 units, 15 digits with its decimal places.
  A field of 16 to 18 digits divides in shorter steps, up to
  922,337,203,685,477,580 units;
- a divisor from about 18,000,000,000,000 on where it or its dividend is
  itself a quotient or an average;
- the numerator of a `round` around a quotient with other operands, which is one
  64-bit integer. A constant quotient of many digits
  [meets this limit soon](#a-round-beside-a-constant-quotient);
- in a `round` around an average of quotients or averages, their total times the
  digits of the factors, as 1825 for `18.25`, which is one 64-bit integer; those
  digits above 9,223,372,036; and where it also adds a value, the count of the
  quotients, with a zero for each decimal place of the factors, above that number;
- an operand of `%` that is a quotient or an average, there one 64-bit integer
  of its last decimal place;
- in a group or frame of an average, more than 4,600,000,000 values.

A chain of more than 16 divisions, where each one divides a quotient, or of more
than about 40 other operations over a quotient, passes the
[depth limit](#compile-refusals) and does not compile. A column of an earlier
query starts a new chain.

Each of these texts is a `SELECT` without a table around the operands, which
SQLite runs for each row:

```sql
(SELECT CASE WHEN TYPEOF(v) = 'integer' THEN v ELSE json_extract('{}',
CASE WHEN e AND NOT z THEN 'Pietto Decimal division by zero' WHEN v IS NOT NULL
THEN 'Pietto Decimal overflow' END) END FROM (SELECT w * 100 + p + r * 2 / d AS v,
e, z FROM (SELECT q AS w, r * 100 / d AS p, r * 100 % d AS r, d, e, z FROM
(SELECT n / d AS q, n % d AS r, d, d = 0 AS e, n IS NULL AS z FROM (SELECT
`s0`.`price` AS n, `s0`.`cost` AS d) LIMIT 1 OFFSET 0) LIMIT 1 OFFSET 0)
LIMIT 1 OFFSET 0) LIMIT 1 OFFSET 0)
```

That is `round(price / cost, 2)`. The `OFFSET` keeps SQLite from writing each
`SELECT` into the one around it, which would compute a value once for each of
its reads. An aggregate there that reads no column, such as `COUNT(*)`, has a
`FILTER` that names one, since SQLite otherwise counts the one row of the inner
`SELECT`.

#### A `round` beside a constant quotient

A `round` divides once by the exact fraction of a constant quotient `K`, so the digits
of that fraction count in the numerator. With a `Decimal(12, 2)` field `price`, both
`round(price * K, 2)` and `round(sum(price) * K, 2)` end like this:

| `K` | Passes | `decimal_overflow` |
| --- | --- | --- |
| `1.0` divided 10 times by 1.05 | 999.99 | 9,999.99 |
| `1.0` divided 10 times by 1.04 | 99.99 | 999.99 |
| `1.0` divided 15 times by 1.1 | 9.99 | 99.99 |
| `3.141592653589793 / 180` | 9.99 | 99.99 |
| `180 / 3.141592653589793`, `1 / 1.609344` | every amount | none |

For the `sum` the amounts are the total of the group: ten of 99.99 end like one of 999.90.
So there `180 / 3.141592653589793` overflows too, for 100,000 rows of 9,999,999,999.99.

Beside an average or another quotient, as in `round(avg(price) * K, 2)`, the first four
and `1 / 1.609344` do not compile (PIE-B1002 `decimal_scale_limit_exceeded`), and
`180 / 3.141592653589793` overflows at 9.99.

Round the constant itself: `round(price * round(K, 12), 2)` takes every amount of this
field, also as the `sum` of a group. Beside an average or a quotient write `round(K, 6)`.
There the total of the group counts as well: with `180 / 3.141592653589793`, 20,000 rows of
99,999.99 pass, and as many of 999,999.99 overflow. The rounded constant is off by at most
half of its last place, and the product by that much times the amount: with 12 places by at
most 0.005 for 9,999,999,999.99, and with 6 places by at most 0.005 for 10,000.

Beside a second constant quotient the numerator holds the digits of both, so that
`round(price * (180 / 3.141592653589793) + price * (1.0 / 3), 2)` overflows at 1.00. Round
the other one, not `180 / 3.141592653589793`: with `price * round(1.0 / 3, 12)` the sum
takes every amount of this field. In a product, round that of both constants, as in
`price * round(180 / 3.141592653589793 * (1.0 / 1.2), 12)`. A tie can then round the other
way: 12.03 / 1.2 is 10.025, and 12.03 times 0.833333333333 is less.

## Single files

The same direct-field DISTINCT, inclusive chains, membership lists and
single-field `count_distinct` apply to single-file SQLite queries.
They keep the single-file BINARY premise. A query reads the
[tables, queries and relation lets](../language.md#sqlite-tables-queries-and-relation-lets)
of its file by the [rules above](#queries-over-tables-and-queries) for what is
computed once, and typed `values` rows as [above](#literal-relations-and-projected-inputs).
[Civil dates and timestamps](#civil-dates-and-timestamps) and
[calendar calls](#calendar-calls) work there too, a `Date` or `Timestamp` also
in `select distinct`, `coalesce`, `nullif`, `same_value` and conditionals. No
reader checks the stored text: the
[premises](../language.md#sqlite-single-files) state it.
Single files also admit filtered counts, group tests and ordered `string_agg`.
They compare the full byte strings in `ends_with`.
[Text patterns and padding](#text-patterns-and-padding), `len`, `substr`, `replace`
and [`any(...)`](#existence-tests) have the forms of project SQL.
JOINs, arithmetic, `sum`, the `avg` of a `Float`, windows and `qualify` follow the
[SQLite single-file rules](../language.md#sqlite-single-files). A file has no
`int_range`: a field can hold any `Int`. So its SQL checks each `Int` operation
that literals, calendar parts and `len` do not keep inside signed 64 bits, and splits
each `Int` `sum` as project SQL does [without a proof](#checked-int-results). Its `Float` results carry
the [checks](#checked-float-results) of project SQL.
They exclude `median`, `quantile`, `first`, `last` and a `count_distinct` of several
fields. The single-file database premises exclude a NUL character in a column.

S10 also opened three forms in `pietto emit-sql FILE --dialect sqlite`, by the
[SQLite single-file rules](../language.md#sqlite-single-files), which S10
edited: `having`, with the expressions of the table above over `group by` keys
and aggregates; `count_distinct` of an `Int`, `Text` or `Bool` field, written
`COUNT(DISTINCT x)`; and `avg` of an `Int` field, written
`AVG(CAST(x AS REAL))`. A single-file `HAVING` writes each key and aggregate
itself, and single-file SQL writes every `Bool` literal as `1` or `0`, both
as project SQL does. B1 wrote `TRUE` and `FALSE`, which SQLite reads as a
column of that name, in any letter case, when the table has one, and in
`WHERE` as an output so named, so a B1 statement could return wrong rows
where the table has a column so named or, in `where`, beside an output so
named. By the owner's ruling (PL.54) this changes published
single-file bytes and the reviewed single-file golden; a statement without a
`Bool` literal keeps its bytes. Single-file SQL keeps B1's premises, the
`BINARY` collation among them, and writes no `COLLATE` at a column.

A relation refused before with the reason `... no having yet`,
`... no aggregate count_distinct yet` or `... no aggregate avg yet` now
emits, or takes the reason of the first form still refused in the backend's
order, such as the field's type for `count_distinct` of a `Decimal` field.
Every other single-file reason stays as it is.

## Source connector

`sqlite.table("name")` becomes a built-in source connector of
explicit-module projects too. It reads no catalog, file or environment, and
`pietto fmt` keeps its spelling byte for byte.

- A project `sqlite.table` call without exactly one argument, with a
  non-`Text` argument such as `1`, or with a `Text` argument that is not a
  non-empty string literal, such as `""` or `concat("a", "b")`, is
  `PIE-S2306` `Invalid source connector arguments for sqlite.table`, on the
  call, by the rule `mysql.table` and `duckdb.arrow` follow today; an
  argument whose type is unknown reports only its own diagnostic, as for
  them. Such a source is not a static source, so no emission admits it.
  This argument rule applies in explicit-module projects only.
- A project's `check` takes the table's physical name from the emission
  contract, as for `postgres.table` and `mysql.table`, so it does not run the
  single-file check of the string's form. A name with a dot, which a single
  file refuses at `check`, is refused by project emission instead (rule 26),
  so the same source never names different tables in the two modes.
- In a single file nothing changes. In a legacy-flat (`schema_version = 1`)
  project `sqlite.table` stays unknown: `PIE-S2306` `Unknown source
  connector: sqlite.table`, unchanged.
- The connector's string and the contract's `relation.name` are one
  identity: emission requires them to be equal, by exact string equality
  (rule 27), and S11's execution reads that one table.

## Emission contract values

A SQLite contract is a `pietto.emission-contract.v1` document with these
values. Everything else keeps the rules of
[project emission](../project-package.md#emission-contract-values).

| Member | SQLite value |
| --- | --- |
| `target` | `{"family": "sqlite", "release": "3.53.2"}`. The family must equal `--dialect`, or the command fails with `emission_contract_schema`. Another release is BLOCKED with `PIE-B1003` `target_release_mismatch`. The contract names a release. Execution also checks the source ID and compile options (D78.03). |
| `sources[].relation` | *Derived:* `{"namespace": "main", "name": NAME}`, where `NAME` is the `sqlite.table` string. Another namespace, or a name that holds a dot or NUL or starts with `sqlite_` in any ASCII case, is BLOCKED with `PIE-B1001` `source_identifier_unrepresentable` (SQLite reserves `sqlite_` names, so no user table has one); a name other than the connector's string with `PIE-B1001` `contract_relation_mismatch`. |
| `sources[].scan` | *Derived:* `"relation_rows"`, as on PostgreSQL and MySQL. Another value fails with `emission_contract_schema` at `sources/N/scan`. |
| `sources[].fields[].column` | The column of the table that the source field reads. A `column` equal to an earlier one of the same source fails with `emission_contract_schema`, as on DuckDB. SQLite matches names without ASCII case, so a `column` equal to an earlier one only under ASCII case folding (`A` to `Z` against `a` to `z`; other letters stay distinct, as in SQLite), or one that holds NUL, is BLOCKED with `PIE-B1001` `column_identifier_unrepresentable`. Every shape field is described once, in shape order, as on the other targets (`contract_fields_mismatch`). |

Each source field's `representation` (*derived*):

| Logical type | `storage` | Column it names | `domain` |
| --- | --- | --- | --- |
| `Int` | `sqlite_integer` | a column of `INTEGER` or `NUMERIC` affinity | `int_range`, with string `min` and `max` inside signed 64 bits |
| `Bool` | `sqlite_bool01` | a column of `INTEGER` or `NUMERIC` affinity that holds 0, 1 or NULL | `bool01` |
| `Text` | `sqlite_text` | a column of `TEXT` affinity | `text`, with `max_characters`, `encoding` `UTF-8`, `collation` `BINARY` and `padding` `NO PAD` |
| `Float` | `sqlite_real` | a column of `REAL` affinity | `finite_float`, with `format` `binary64` |
| `Decimal(p, s)`, `p` at most 18 | `sqlite_decimal_integer` | a column of `INTEGER` affinity that holds the value times 10^s | `decimal`, with the numbers `precision` p and `scale` s, and optional string bounds `min` and `max` |
| | `sqlite_decimal_text` | a column of `TEXT` affinity that holds the [decimal text](#decimal-values) | the same |
| `Decimal(p, s)`, `p` at most 15 | `sqlite_decimal_real` | a column of `REAL` affinity that holds the binary64 nearest to the value | the same |
| `Date` | `sqlite_date_text` | a column of `TEXT` or `NUMERIC` affinity that holds the [canonical text](#civil-dates-and-timestamps) | `{"kind":"date"}` |
| `Timestamp` | `sqlite_timestamp_text_us` | a column of `TEXT` or `NUMERIC` affinity that holds the canonical text | `{"kind":"timestamp"}` |
| `Instant` | `sqlite_instant_text_us` | a column of `TEXT` or `NUMERIC` affinity that holds the canonical text of a timestamp in UTC | `{"kind":"instant"}` |
| | `sqlite_instant_integer_us` | a column of `INTEGER` or `NUMERIC` affinity that holds the microseconds since 1970-01-01 00:00:00 UTC | the same |
| `Bytes` | `sqlite_blob` | a column of `BLOB` affinity | `{"kind":"bytes"}` |
| `UUID` | `sqlite_uuid_blob` | a column of `BLOB` affinity holding 16 bytes per non-NULL value | `{"kind":"uuid","encoding":"standard_bytes"}` |

The table can be `STRICT` or not. The declared type gives the affinity by
[SQLite's own rule](https://www.sqlite.org/datatype3.html), the first of these that
fits, without regard to case:

| The declared type | Affinity | Fields |
| --- | --- | --- |
| holds `INT`, as `BIGINT` or `TINYINT(1)` do | `INTEGER` | `Int`, `Bool`, `Instant` and `Decimal` as an integer |
| holds `CHAR`, `CLOB` or `TEXT`, as `VARCHAR(10)` does | `TEXT` | `Text`, `Date`, `Timestamp`, `Instant` and `Decimal` as text |
| holds `BLOB`, or there is none | `BLOB` | `Bytes`, `UUID` |
| holds `REAL`, `FLOA` or `DOUB`, as `DOUBLE` does | `REAL` | `Float`, `Decimal` as a real number |
| any other, such as `DATETIME`, `DATE`, `BOOLEAN` or `DECIMAL(10,2)` | `NUMERIC` | `Date`, `Timestamp`, `Instant`, `Bool`, `Int` |

A `NUMERIC` column keeps no `Decimal`: SQLite stores the text `10.10` there as the
REAL 10.1. It keeps no `Text` either, since SQLite would read the literal `'10'`
beside it as a number. A column declared `ANY` has no storage kind. The
length in `VARCHAR(10)` binds nothing in SQLite, so `max_characters` alone states
one. [Execution](#execution) checks each value that the statement can read, as a
table that is not `STRICT` keeps any value in any column.

The relation can also be a [view](../execution.md#sqlite-views). A column of it that
only names a column of a table has that column's declared type. For a computed column,
such as `n + 1` or `count(*)`, SQLite states no type, or `BLOB` where the parts of a `UNION`
differ. SQLite converts nothing beside such a value, so an entry can give the column any storage of the first
table, and the values must be of it. SQLite can report `NUM`, as for `CAST(n AS REAL)`
in both arms of a `UNION` or a cast to `NUMERIC`. SQLite reads a text beside such a column as a
number. An entry can give it each storage but those of `Text`, `Bytes`, `UUID` and a `Decimal` as text.
A table column declared `NUM` looks the same through a view. Read directly from the table,
it follows the ordinary numeric affinity rule. `pietto contract draft` takes the storage of the
field's type; for a `Decimal`, which can have three, it writes no entry and says so.

An entry describes every field of the shape, also one of another type, which no
query can read. Give such a field the storage of its column and the `domain` of
its type: a `Decimal(20, 2)` over a `REAL` column is
`{"storage": {"kind": "sqlite_real"}, "nullable": false, "domain": {"kind": "decimal", "precision": 20, "scale": 2}}`.
Only the `nullable` of an unread field of such a type is compared with the
shape, by `emit-sql` and by `pietto contract check`.
`pietto contract draft` leaves the field out and names it in its review, so
write it by hand, or leave the field out of the shape.

The storage objects have only their `kind`. `nullable` is `false` for a
non-null field and `true` for an optional one. A `nullable` that does not fit
the field is BLOCKED with `PIE-B1002` `contract_nullability_mismatch`, and a storage
or domain that does not fit its logical type with `PIE-B1002`
`contract_storage_mismatch`, the details the other targets use. The
`Text` collation `BINARY` names the comparison that the SQL writes
explicitly (see [SQL](#sql)), not the column's declared collation, which
SQLite does not report and the SQL overrides. Binary data stays in BLOB storage. Equality compares every byte.
Empty bytes and SQL NULL are different values.

The `int_range` of an `Int` field is the range evidence of the project
`avg(Int)` rule of the [language guide](../language.md#aggregates-and-grouping),
so `avg_range_proof_missing` does not arise on SQLite in this tier,
and it is the evidence by which `sum` and arithmetic need no
[check](#checked-int-results).

Premises (*derived*):

| Key | Scope | SQLite value | Needed |
| --- | --- | --- | --- |
| `row_domain_matches` | source | `true` | always, but for a [data rule](../language.md#data-rules-of-a-project) that tests it; otherwise `PIE-B1001`. Execution checks it ([execution](#execution)). |
| `read_only_object` | source | `true` | always; otherwise `PIE-B1001` |
| `client_encoding` | statement | `"UTF-8"`: the database encoding, as `PRAGMA encoding` names it | always |
| `operator_environment` | statement | `"builtin_only"` | when the SQL computes more than the selected columns: a JOIN, a `where`, `group by`, aggregate, window, `having`, `order by`, `limit`, or a literal, parameter, comparison, conditional, scalar call or arithmetic in `select` |
| `parameter_protocol` | statement | `"sqlite_prepared"` | when the statement reads a parameter |
| `resource_limits` | statement | as today | optional |

A needed premise that is missing is BLOCKED with `PIE-B1004`, and one with
another value with `PIE-B1005`, as today. The field premises (`value_domain`,
`encoding`, `collation`, `padding`, `comparison_prefix_bytes`) stay optional
and must agree with the field's domain. `identifier_case`, `row_security`,
`session_sql_mode` and `session_time_zone` are BLOCKED on a SQLite contract
with `PIE-B1003` `premise_not_admitted`, once, at the first such
declaration: SQLite matches every identifier, quoted or not, without ASCII
case and no setting changes that, and the SQL (see [SQL](#sql)) reads no
session mode or time zone, and SQLite has no row security.

Pietto sets limits within those of the required SQLite build.
`sql_bytes` 8 MiB, `artifact_bytes` 16 MiB and `nodes` 32,768 are as on the
other targets. `columns` is 2,000 and `parameters` 32,766 (*derived*), the
build's `MAX_COLUMN` and `MAX_VARIABLE_NUMBER`. The columns of a derived table
count too, among them three or five for each window average and those of its
`order by` keys. An expression of the SQL AST
nests at most 500 levels deep (*derived*), half the build's
`MAX_EXPR_DEPTH=1000`, a margin for the nodes that SQLite adds, such as
`COLLATE`. SQLite adds the condition of each JOIN, and each part of a HAVING
without an aggregate, to the WHERE. That one condition nests at most 980
levels (*derived*). SQLite also writes a SELECT with windows as one SELECT for
the outputs around one for the keys of each window, and at a window it counts
the deepest expressions of all SELECTs around it together. It computes a window that
the `order by` of the same SELECT reads a second time, and counts it twice. So the levels of
queries with windows over each other add up, to at most 980 (*derived*). The
compiler estimates that sum. A few long chains pass here, and SQLite still ends them
with `Expression tree is too large`. Others are refused a little
before SQLite would refuse them, also those of simple queries: a chain of
`rank()` alone passes with more than 240 queries, one that reads the `lag(...)`
of the query before in each passes up to 196, and one with a `where` and a `qualify`
by the same key in each up to 29. SQLite counts the levels of an `any(...)` on top of
those of the expression that holds it, so 29 of them pass one inside another where each
compares one field. A
statement past either is BLOCKED with `PIE-B1007`
`generated_structure_limit_exceeded`. A statement joins at most 64 inputs, the
build's limit of tables in one join. An asof JOIN counts as two, and as three where
another JOIN follows it, and its joined source counts one
column more for each test of its `on`. A statement reads one table at most 65,534
times, a limit that SQLite does not name: it reads the tables of a relation again for each
read of the relation, also of a `MATERIALIZED` one, so a chain of tables that each
read the one before twice passes the limit at the 16th step. Such a statement is BLOCKED
as one past the levels. `resource_limits` may only lower the first
five.

## SQL

S08, S10, S14 and S15 own the exact bytes and their goldens, and S13a the
JOIN bytes, pinned in the emission tests; any form they write satisfies
these rules (AD78.03: the adapter has its own SQL AST, renderer and artifact
verifier, and consumes `ProjectSQLPlan`).

- One `SELECT` statement with no subquery other than those of `any(...)` and
  of the reads of a whole relation, the SELECTs without a table of a
  [`Decimal` computation](#decimal-quotients-and-averages), of a
  [calendar call over a computed value](#calendar-calls) and of a
  [check or a value that waits for another part](#calendar-calls), the SELECT around an
  [input that an `or` compares](#indexes-of-an-or-over-texts-and-times), and the derived
  SELECTs below, and no second statement, its
  clauses in the order `SELECT` (optionally `SELECT DISTINCT`), `FROM`, `WHERE`, `GROUP BY`, `HAVING`,
  `ORDER BY`, `LIMIT`, on one line, separated by single spaces, with no final
  semicolon. An operand that is itself a comparison, range, membership test, arithmetic other than
  `abs`, `and`, `or`, `not` or null test is in parentheses.
- Before it, `WITH` and the statement's
  [relations](#queries-over-tables-and-queries), if any: each one
  `` `qN` AS (SELECT ...) ``, or `` `qN` AS MATERIALIZED (SELECT ...) ``, in
  the order in which they build on each other, N counting from 0, its SELECT
  written by the rules below with aliases of its own and the columns `` `c0` ``,
  `` `c1` ``, ... in place of labels. One of which only the number of rows is
  read has a column of `1`, or of `COUNT(*)` for an aggregate without groups.
  An aggregate without groups of which only constants are read ends with that
  `COUNT(*)` too, which keeps its one row, and so do groups with the set `()`. A relation of
  [several grouping sets](#subtotals) is one such SELECT for each set, joined by `UNION ALL`.
- Every identifier is quoted in backticks, a backtick inside doubled, but for
  the one-letter names inside a `Decimal` computation and the names `o0`, `o1`, ...
  of the operands that stand in a SELECT of their own: SQLite
  reads a double-quoted name that names no column as text, a backticked one
  never.
- The first `FROM` item is `` `main`.`<table>` AS `s0` ``, or
  `` `qN` AS `s0` `` for a relation of the statement, or `` (SELECT ...) AS `s0` `` for a
  [set operation](#set-operations), whose operands `s1`, `s2`, ... stand in it. Each JOIN, in
  input order but for [one case](#order-in-a-relation), adds `` <kind> JOIN `main`.`<table>` AS `sN` ``, or the same
  with a relation or a `(VALUES ...)`, with N counting the inputs from 0 so
  each input of a self-join has its own alias. A table whose texts or times an
  [`or` compares](#indexes-of-an-or-over-texts-and-times) is
  `` (SELECT `sN`.`<column>`, `sN`.`<column>` COLLATE BINARY AS `<column>`, ... FROM `main`.`<table>` AS `sN`) AS `sN` ``
  with the columns that the SELECT reads, and a relation the same over `` `qN` ``.
  A relation that joins [one row more](#queries-over-tables-and-queries) has
  `` INNER JOIN (SELECT 1) `` behind its one input.
  For INNER, LEFT, RIGHT and FULL, `ON` introduces the test, written as in
  `WHERE`. `cross join` has no
  predicate. Every column is written `` `sN`.`<column>` `` with its input's
  alias. A qualified name never reads an output alias or a `WITH` name, so
  a label or a table named like a column cannot change what the SQL reads.
  SQLite accepts one alias given twice and refuses only a column read
  through it, as ambiguous, so the aliases differ because this rule makes
  them differ, not because SQLite checks.
- SQLite can start an INNER JOIN from either side, but it expects few rows of
  some inputs, however many they have: of a relation that groups, of one whose
  rows a test picks by the value of a window, as `where pos == 1` does over
  `pos = row_number() window(...)`, and of one that reads such a relation. The
  test is in `where`, `qualify` or `on`, and is `==`, `same_value(...)` or `in`
  with one value, beside a value that reads no input, or a `Bool` field or `let`
  that is such a test, as in `where newest` over `newest = pos == 1`. It counts
  in the relation, in its reader and in each query between them that SQLite
  writes into its reader, also below `select distinct` and in the operands of a
  [set operation](#set-operations). So does a field of a
  relation with a window, `distinct` or a `limit` that equals `True` or `False`.
  SQLite would start from such an input and pair its rows with those of
  another table, before it reads the one that ties them. So it can start from one
  of these inputs alone: from the `from` input, or else from the first whose `on`
  finds each input before it that SQLite can move, by an `==` between a field of
  that input and a value of this one alone. That does not hold for an input before
  it whose field there is computed. Each further one
  is `CROSS JOIN ... ON`, which SQLite leaves behind the inputs before it. So is
  every later INNER JOIN with an `==` that does not find its rows by the values of
  that one input alone, as `prod.id == sales.prod` after `from sales inner join
  totals on totals.cust == sales.cust`. An INNER JOIN whose `on` compares both
  computed and plain fields is a CROSS JOIN too, as SQLite could find the rows by
  an index of a table over the plain ones alone. So is one where an `==` of its
  `on` reads the input that SQLite can start from, or the last input behind a
  CROSS JOIN that the `on` compares, and another `==` does not: by the second
  alone SQLite could find the rows before it reads that input.
- The inputs of a relation that SQLite writes into its reader stand there in the
  place of the relation, and these rules hold for them too. So after `from latest
  inner join sold on sold.id == latest.id`, where `sold` joins `sales` and
  `prod`, the JOIN of `prod` in `sold` is a CROSS JOIN: `latest` finds the rows
  of `sales` alone.
- <a id="order-in-a-relation"></a>A SELECT that reads an input of few expected rows,
  itself or in such a relation, writes each of these relations that a JOIN of it
  reads from the input on by which that JOIN finds it: SQLite would pair the
  inputs before that with the few rows. So `inner join wide on wide.cust ==
  latest.cust` after `from latest`, where `wide` joins `sales`, `prod` and `cust`
  in this order with `cust = cust.id`, writes in `wide`
  ``FROM `main`.`cust` AS `s2` CROSS JOIN `main`.`sales` AS `s0` ON `s2`.`id` =
  `s0`.`cust` CROSS JOIN `main`.`prod` AS `s1` ON `s1`.`id` = `s0`.`prod` ``. The
  aliases stay. Next comes each time the first input in the source that an `==`
  ties to those before it, or else one that another test does, and a LEFT JOIN when
  they hold what its `on` reads. The parts that `and` joins in the `on` of an INNER
  JOIN each stand with the last input that they read. A `cross join` keeps its
  place with all that follows it. Where a part of an `on` then has no INNER JOIN to
  stand with, as `prod.cat is None` after a LEFT JOIN of `prod`, the relation is
  `AS MATERIALIZED`, and so it is where the reader finds it by that `prod` itself
  and keeps the rows without one, as `same_value(sold.cat, latest.cat)` does. But
  one with a [checked](#checked-int-results) value is not, since its check would
  then run for every row.
- A `cross join` starts this anew,
  and after it these JOINs stay INNER where their `on` compares a field of an
  input before the `cross join`: SQLite 3.53.1 keeps such a JOIN behind these
  inputs, but can read the other input of the `cross join` after it. The rows are
  the same. SQLite starts neither from an input behind a CROSS JOIN nor from one
  after it, so a test or a `limit` that keeps few rows of such an input, as
  `prod.cat == 3` here, does not spare the rows before it. Where that matters,
  make it the `from` input.
- SQLite 3.53.1 can also pair the inputs for the sake of a sort. Where one key is
  a unique field of a table and another reads another input or a relation, as
  `exists r` does, it sorts less
  for a product of the inputs, which keeps the order of that field, than for rows
  that it finds by an index of its own. The product so looks cheap beside an input
  of few expected rows. A SELECT with JOINs that reads such an input, and has such
  keys, therefore writes a `+` before each `GROUP BY` key and each output of
  a `SELECT DISTINCT` that is a field of a table, and before the first key of its
  `ORDER BY`, and of the `PARTITION BY` or else the `ORDER BY` of a window, where
  this is one: ``ORDER BY +`s0`.`id` ASC NULLS LAST, 2 ASC NULLS LAST``. The `+`
  changes no value. It keeps SQLite from the order of an index on the field,
  which would not be the whole order either. In a relation such an output of a
  `SELECT DISTINCT` has a `CAST` to its type in its place. Neither stands in a
  relation on a field that the `where` of a reader tests, which an index can then
  find. Nor does one stand beside an `ORDER BY` or a `DISTINCT` with a `LIMIT` of up
  to 1,000 rows or of a parameter where SQLite can stop early in the order of the key
  without a product. It can where each `where` of the SELECT, and of a relation
  written into it, reads the input of the first key alone, as `sales.id > 1000` does
  before `ORDER BY sales.id, totals.n`, and where the key is not a `unique` field or
  can be `None`, or a row of its table can have several rows of another table, as
  after `inner join refunds on refunds.cust == sales.cust`. An index on `refunds.cust`
  serves such a query. SQLite can still take the product there, mostly after `ANALYZE`,
  and then reads all of the few rows again for each row of the join until it has the
  rows of the `LIMIT`, or for every row where fewer pass. After JOINs that each find
  one row by a `unique` field, as `prod.id == sales.prod` does, SQLite keeps the order
  of `sales.id` for the product alone, which has no end where the rows that pass have
  no partner among the few rows. So the `+` stands there, and the query reads and
  sorts all rows of the join, except for a page whose first key suffices as below.
  Give a large `limit` as a number, not as a parameter. Beside a `where` that
  reads another input, as `totals.n >= 1` does, such a query reads and sorts all
  rows of the join, however small its `limit`: the fewer rows pass such a test,
  the more rows would SQLite pair with all of the few rows before it stops.
- On a final page with a constant `limit` of at most 1,000 rows, the SQL can
  omit later sort columns when the first column is a non-null `Int` key of the
  first table. For example, a sale looks up a group by `sales.cust == totals.cust`
  where `totals` groups by `cust` alone. With `unique(id)` on sales, the
  order `sales.id desc, totals.last` needs only `sales.id desc`. This applies
  to a single table or to plain inner integer lookups of a group, optionally
  preceded by lookups of tables by single non-null keys. Each omitted column
  must still be read directly by an output. A hidden sort column retains its
  access check. The statement must already rely on each
  table key so the file route checks it before execution. For example, if
  the two ordered columns are the only outputs, the full order can prove
  agreement without any key, and both columns stay in the SQL. The plan
  retains all the authored keys in both cases. When the groups can drive
  a lookup of a few matching rows, the first column keeps its `+` even
  when it is the only column left in the order. If you run the SQL yourself,
  first count the rows that break these keys with
  [`--kind check --name`](../language.md#the-rules-that-a-query-relies-on). Over a
  table that holds such a key twice, the page can show other rows.
- SQLite sorts the rows of each operand of a [set operation](#set-operations) that compares
  them, so there every column of an operand whose relation has such JOINs counts as a key.
  It writes a reader without groups and `distinct` into each operand of a `union all`, so
  the rules above hold for the reader's keys with the inputs of the operands too.
- SQLite 3.53.1 returns groups in the order of a sorted relation that they are
  read from, itself or through other queries with JOINs of any kind, also where
  the query sorts its groups by the same keys the other way or with `None` in the
  other place; with a `limit` it so returns other groups. The SQL writes a `+`
  before the first such key, which makes SQLite sort the groups: after
  `order by id limit 5` in the relation, `group by id` with `order by id desc` is
  ``GROUP BY `s0`.`c0` ORDER BY +`s0`.`c0` DESC NULLS LAST``. SQLite still reads
  the rows in the order of the relation. No `+` stands where both sort the same
  way, nor where the relation has neither a `limit` nor groups, is not computed
  once and is read for `count`, `min` and `max` alone: SQLite drops its `ORDER BY`
  there, and an index of the table can give the groups in the order of the query.
  A [set operation](#set-operations) other than `union all` counts as sorted by each
  of its columns, ascending and with `None` first, as SQLite sorts the rows that it
  compares. So `group by id` with `order by id desc` has the `+` over it too.
- A `select distinct` whose `order by` puts `None` last in ascending or first in
  descending order, where no index has it, writes a `+` before each such key that can be
  `None`, as in ``SELECT DISTINCT `s0`.`shop` AS `shop` ... ORDER BY +`s0`.`shop` ASC NULLS LAST``.
  SQLite finds the values by an index and sorts them. With a `limit` of up to 1,000 rows
  or of a parameter the `+` stands before the output, in a relation a `CAST`, and SQLite
  takes the first rows from the index:
  ``SELECT DISTINCT +`s0`.`shop` AS `shop` ... ORDER BY `s0`.`shop` ASC NULLS LAST LIMIT 10``.
  A `select distinct` without an `order by` gives the `+` to the `order by` of the
  relation that it reads. Pietto cannot write one into a view of the file: end no view
  with `ORDER BY x ASC NULLS LAST` or `ORDER BY x DESC NULLS FIRST` that a
  `select distinct` without an `order by` reads. SQLite can lose the rows with NULL there.
- An outer JOIN counts as INNER here where the `where`, or the `on` of a later
  JOIN that is or counts as INNER, leaves out every row that it fills with NULL,
  as `where totals.n > 0` does after a LEFT JOIN of `totals`. So it does where such
  a test in the one reader of a relation without groups, windows and a `limit`
  leaves out these rows, as `where newest` does over `let newest = ranked.pos == 1`
  after a LEFT JOIN of `ranked`. SQLite takes it
  for an INNER JOIN too, but a RIGHT or FULL one only by a test in the `where` of
  its own SELECT, so the SQL writes these two as `INNER JOIN`. Where such an outer JOIN must stand
  behind the inputs before it, it is `CROSS JOIN ... ON`. The tests that count are
  a comparison of a field of
  the input or of arithmetic over it, such a value `in` a list, and a `Bool`
  field, each also under `not`, and `is not None`. In an `or`, and in an `and`
  under `not`, both sides must be such tests of the input.
- SQLite 3.53.1 and 3.53.2 can match `None` with `None` in a `left join` or `full join` whose rows
  an index gives by an `==` and then by a list, as for
  `stock.item == orders.item and stock.shop in (1, 2)`. A list in the `where` of a relation that
  SQLite writes into the JOIN counts too, and so does an `or` of `==` over one column, but not one
  with an [`AND 1`](#indexes-of-an-or-over-texts-and-times). A value
  that can be `None` stands there as ``COALESCE(`s0`.`item`, '')``, for an empty text equals
  no number, `UUID` or `Bytes`, and that of a `Text`, a `Date` or a time with the empty blob
  `x''`, which equals no text. With two lists a `None` in one is written so too. Such a
  `left join` that counts as INNER is written as `INNER JOIN`.
- In a SELECT with a `right join` or `full join` behind a JOIN whose `on` has an `or`, SQLite 3.39
  to 3.53.4 copies tests of the `where` into each side of that `or` where indexes serve both. The
  rows that a copy leaves out there never reach the later JOIN, which then gives their partners as
  rows without one. So the SQL writes a `+` before each test that can hold for `None` and that
  SQLite can run with the inputs before the last such JOIN alone, as in
  ``+(`s0`.`shop` IS NULL)``. Such a test is an `is None`, a `same_value(...)`, an `or`, or one over
  a call or a conditional, as `coalesce(x, 7) == 7`. It stands in the `where`, in the `having`, in
  the `qualify` or in an `any(...)`, of which SQLite makes a JOIN. An `or` has the `+` if one of its sides reads no
  other input, as in `orders.shop is None or late.shop == 2`, since SQLite can leave out the other
  side: it knows that `late.id is None` is false where the file declares `id` as `NOT NULL`. SQLite
  also writes a constant for a field that another test equates with one, as `late.shop == 1` does,
  and for one that a table computes from constants alone. Such a field does not count as one of
  another input. The same holds for a relation with such a SELECT and the tests of its reader, also
  those in an `on`. A relation that SQLite writes into such a SELECT counts as part of it, also with
  an `or` in its own `where`. Pietto does not see the `or` of a view of the file. Beside such a view
  write the test as `not (x is not None)`.
- Each `any(...)` reads its input in
  `` EXISTS (SELECT 1 FROM `main`.`<table>` AS `sN` WHERE <predicate>) ``,
  or the same with a relation, a `(VALUES ...)` or the SELECT around an input as above,
  numbered after the FROM and JOIN inputs in the plan's order of these
  reads, also when it reads the statement's own table; only its predicate,
  and a subquery nested in it, reads `sN`. `not any(...)` writes
  `NOT EXISTS (...)`.
- A relation writes a field that it computes, such as a count or `id + 1`, as
  `CAST(... AS INTEGER)`, `CAST(... AS REAL)` or `CAST(... AS TEXT)`, after the
  type of the field, where SQLite can find rows by it: it is a key of an asof
  JOIN, or the `on` of a JOIN, a `where` or an `any(...)` over the relation
  compares it by `=` or `IS NOT DISTINCT FROM` with a value that reads another
  input, so not with a constant. SQLite gives a computed field no
  type affinity, and uses no index of it for a column that has one. The field
  has a value of that type or NULL already, so the CAST changes neither it nor
  the test. A relation that only passes the field on writes no CAST, and the
  units of a `Decimal` that the file keeps as text or `REAL` have one
  [already](#decimal-values).
  In a [set operation](#set-operations) the relation that computes the field for an operand
  writes it, and the operand where it calculates the value itself or reads it from literal
  rows, whose columns have no type affinity either.
- Where the `on` of a JOIN, a `where` or an `any(...)` compares two inputs by `=` or
  `IS NOT DISTINCT FROM` of a `Date`, a `Timestamp` or an `Instant` that the file keeps as
  text, a `+` stands before the column of the input that SQLite reads first, as in
  `` LEFT JOIN `q0` AS `s1` ON `s1`.`c1` COLLATE BINARY = (+`s0`.`day`) ``. A column declared
  `DATE` or `DATETIME` has `NUMERIC` affinity, and beside one SQLite uses no index of a text:
  it would read the whole second input for each row of the first. The contract does not say how
  the column is declared, so the `+` stands over a `TEXT` column too. It changes no value,
  and a field with the CAST above has none.
  The `on` of a `LEFT`, `RIGHT` or `FULL JOIN` has the test with the `+` alone. Everywhere
  else the test stands there twice, without the `+` and with it, as in
  `` WHERE (`s1`.`day` COLLATE BINARY = `s0`.`day`) AND (`s1`.`day` COLLATE BINARY = (+`s0`.`day`)) ``:
  where a [constant](#a-constant-beside-a-joined-text-or-time) reaches `s0` from an `==` of `s1`,
  SQLite finds the rows of `s0` by the index of
  its own column, which it does not use behind a `+`. SQLite can begin an `INNER JOIN` with
  either input, so its `on` has both tests beside a field with that CAST.
  An `INNER JOIN` of two columns of tables has one test. If one of them is a `DATE` and the
  other a `TEXT`, SQLite finds rows by the `DATE` alone. In the SQL of a `references` rule of a
  [data check](../execution.md#data-checks) the child's column has the `+`.
  In an outer join, `same_value(a.day, b.day) and a.day == b.day` tests
  the same two date columns twice. With these two tests side by side, in
  either order, the SQL can put a `+` on both columns of `IS NOT DISTINCT FROM`.
  SQLite then looks up rows by `=`, skipping all pairs of NULLs. Both tests
  keep their order and the same rule applies to times stored as text.
- `exists r` writes the same without a `WHERE`. `value in r` writes
  `` <value> [NOT ]IN (SELECT `sN`.`<column>` FROM `main`.`<table>` AS `sN`) ``,
  with the `COLLATE BINARY` of a comparison after a text or a time and `+` before a `Float` column,
  and `scalar r.c` the SELECT in parentheses alone, but for
  [one alone in a list](#reads-of-a-whole-relation). They take their numbers in
  the same order. Without the `+`, SQLite 3.46.1 and 3.53.1 give a whole
  `avg` or `min` that they tested so back as an INTEGER.
- An `or` in a `where` or an `on` over more than one input has further tests beside it,
  which it implies: each test of two inputs that all of its branches hold word for word,
  and for each input that every branch tests alone the `or` of these tests. SQLite builds no
  index for a test inside such an `or`, and uses those of the tables only where each branch has
  one: of 1,200,000 order lines beside 40,000 parts, the
  few that one of three groups of tests keeps took 2.2 seconds without these and take
  13 ms with them. The `or` stays as it is in a statement that holds
  [a test that can fail](../language.md#a-test-that-can-fail), which here is one with a
  [check](#checked-int-results), and in one that would pass 400 of SQLite's 1,000 levels.
- An asof JOIN, `asof left join` and `asof inner join` alike, writes one
  `` CROSS JOIN (SELECT ... FROM (...) AS `w` ... LIMIT -1) AS `sN` ON ... ``.
  The derived table holds each joined row that an earlier row chooses, with the
  fields that the statement reads and with the keys `k0`, `k1`, ... and the time
  `t` of that earlier row, and `ON` compares the earlier row with these by `IS`.
  Where the joined source has a field named like one of them, all of them end in
  as many `_` as make them differ. A column named `true` or `false` in any case ends
  in `_` too, since SQLite would name it by its place in a derived table.
  - `` `w` `` gives each earlier key and time the latest joined time `best` at or
    before it:
    `` MAX(`u`.`rt`) OVER (PARTITION BY <keys> ORDER BY `u`.`t`, `u`.`side` ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) ``
    over `` `u` ``, a `UNION ALL` of the distinct keys and times of the earlier
    rows (`side` 1) and the joined rows of those keys up to `` `lb`.`hi` ``, the
    key's latest earlier time (`side` 0, so that a joined row at the same time
    counts).
  - `` `w` `` joins the same joined rows again, as the derived table
    `` (SELECT ... LIMIT -1) AS `sN` ``, where they equal its keys and `best`, so
    each tied latest row is kept, by `LEFT JOIN` for `asof left join` and by
    `CROSS JOIN ... ON` for `asof inner join`. None of them has a NULL key or time,
    so an earlier NULL matches nothing.

  The earlier rows are the `FROM` input and the JOINs before the
  asof JOIN, written again with their aliases; a relation of the statement among
  them is `AS MATERIALIZED`. In a statement without
  [a test that can fail](../language.md#a-test-that-can-fail) each test of the `where` that
  reads only these inputs stands after them again, so that `` `u` `` and `` `lb` `` hold no row that it
  removes; none does where a RIGHT or FULL JOIN follows. Where none of them is an `==`, an `in` or an
  `any(...)`, only those stand there whose columns the asof JOIN or a JOIN before it compares:
  SQLite reads these columns from an index that has them, and for another one it would fetch each row
  of the table, which over a test that most of 500,000 rows pass took 1.6 times as long as the
  JOIN without the test. The columns that a LEFT JOIN compares count only where the asof JOIN, or a
  JOIN before it whose columns count, reads the table of that LEFT JOIN: SQLite leaves out any other
  from the `SELECT DISTINCT` in `` `u` ``, and a test of its columns took up to 1.3 times as long.
  In the window each column of a test with a
  range, such as `>` or `BETWEEN`, has a `+` before it: SQLite takes a range for few rows and
  looks each up by an index, which over a test that most of 1,000,000 rows pass took
  1.8 times as long as to read them all. A test of a later query that reads
  only fields of these inputs stands in the `where` of the relation with the asof JOIN where it reads
  only columns that count, or where another test of the same `where` that goes there is an `==`, an
  `in` or an `any(...)`
  ([Backward asof JOIN](../language.md#backward-asof-join)). A document that would pass a limit
  has neither, but each test in its place alone. Each comparison, order,
  partition, group and `MAX` of a `Text`, `Date`, `Timestamp` or `Instant` value in the form
  writes `COLLATE BINARY`.

  Before the derived table stands `CROSS JOIN (SELECT 1 FROM (VALUES (1), (1), (1), (1),
  (1), (1), (1), (1)) LIMIT 1 + 0)`, one row where SQLite expects eight. It searches the
  derived table by an index that it builds, and it builds none where it expects one earlier
  row: of a value that few rows of an index share, or of a table that held one row when
  `ANALYZE` last ran. It then read the whole derived table for each earlier row.

  Where another JOIN follows, `CROSS JOIN (SELECT 1)`, a single row, stands between
  the two. Without it SQLite could read the table of the later JOIN before the derived
  table, and pair each earlier row with every row of it that a test in its `on` or in the
  `where` finds by an index.

  The form keeps SQLite 3.53.1 from pairing the rows of both inputs by their keys
  alone, which takes time in proportion to the product of both. Two states can still
  lead it there: the joined table had exactly one row when `ANALYZE` last ran, until
  `ANALYZE` runs again, or there are several keys and an index holds only some of them,
  until a unique index holds all keys and the time. `LIMIT -1` limits nothing and keeps each of the two
  derived tables apart. SQLite so searches the joined rows after `` `w` `` by an
  index over the keys and the time that it builds itself, and not by one of the
  source over a key alone, and no `where` of the reader enters the form. SQLite does
  not reorder a `CROSS JOIN`, while it turns a `LEFT JOIN` into an inner one, and
  reorders that, where a `where` tests a joined field.
- Each result field is written `` <expression> AS `<label>` ``, in result
  order. A DISTINCT projection of a `Text`, `Date`, `Timestamp` or `Instant` value writes
  `COLLATE BINARY` before `AS` so that `"A"` and `"a"` remain different even if the column
  uses `NOCASE`.
- Inclusive chains use `x BETWEEN lo AND hi`, but for one of `Int` and `Float`
  values that [compares each pair by itself](../language.md#chains-with-a-float),
  which is `(x >= lo) AND ((CAST(x AS REAL)) <= hi)`. One that is a value or a part of a
  larger test, and whose `hi` holds a `Float` operation, uses the `CASE` of
  [checked `Float` results](#checked-float-results). Membership uses `x IN (...)` or
  `x NOT IN (...)`, preserving the order and repetitions of the options.
  The `COLLATE BINARY` of a comparison follows a text or a time `x`. A missing bound or option
  is `NULL`. Parameters are numbered by their first SQL use, including when
  the middle operand of a chain is a parameter.
- A conditional writes `CASE WHEN condition THEN x ELSE y END`, with
  parameter numbers assigned in that order. A missing condition takes
  the ELSE branch. `COALESCE` chooses the first non-NULL argument.
  `NULLIF` returns NULL for equal operands. `same_value` writes
  `IS NOT DISTINCT FROM`, which also matches two NULLs and yields a
  non-null Bool. When its operands are text, the first argument of
  `NULLIF` or `same_value` carries the `COLLATE BINARY` of a comparison.
- `concat` writes the operands in order joined by `||`. A single NULL
  makes the result NULL. Above four operands, each half is parenthesized
  recursively to limit SQL expression depth. A call accepts up to 500 operands,
  and `coalesce` up to 1,000 arguments. `trim` removes U+0020 spaces,
  `len` writes `LENGTH`, and `substr` and `replace` write `SUBSTR` and
  `REPLACE`. SQLite returns the text for an empty search and reads no
  replacement, so a `replace` whose replacement `r` may be NULL and whose
  search may be empty ends with `|| SUBSTR(r, 1, 0)`, which is NULL with `r`.
  Such an `r` cannot hold another one (rule 9). `contains` and `starts_with`
  use `INSTR`, comparing its result with zero (`> 0`) and one (`= 1`)
  respectively. The search
  takes percent signs and underscores literally. The SQLite route
  checks for NUL before these functions read any source values.
- Each `Text`, `Date`, `Timestamp` and `Instant` comparison writes `COLLATE BINARY`
  after its left operand, or [behind a constant](#a-constant-beside-a-joined-text-or-time) on
  the right of an `==`. It writes none in an
  [`or` that keeps its indexes](#indexes-of-an-or-over-texts-and-times), nor elsewhere in that SELECT
  where a column with the collation from the SELECT around its input stands on the left or beside a
  constant. But where a part with a [check](#checked-int-results) stands before an `==` with a
  constant, only the `or` has none. An `Int`, `Float`, `Bool` or `Decimal` field has it only beside
  [some constants](#a-constant-beside-a-call-over-its-column).
  Each such `GROUP BY` key, `ORDER BY` key,
  window partition or order key, `count_distinct` argument and `min` or
  `max` argument, also of a window, has it after itself, as in
  `` COUNT(DISTINCT `s0`.`name` COLLATE BINARY) ``, so a `COLLATE NOCASE`
  column still compares by its bytes (PL.47). `min` and
  `max` of a `Text`, which `check` refuses on every target, never reach the
  SQL.
- Outside a grouped query a final key can be an expression that would be
  admitted as a SELECT item, such as `order by amount * quantity` or
  `order by lower(note)`. The key writes the expression, with the
  [check](#checked-int-results) of an `Int` calculation. A key that names or repeats a computed
  output, as in `select id, fee = amount + 1` followed by `order by fee`,
  orders by its output position. So does the name of a plain field output after
  a JOIN or `qualify`, and a literal or a [value computed over
  aggregates](#outputs-computed-over-aggregates) in a relation with a
  `group by` or an aggregate.
- Each order key has a direction and normally an explicit place for NULL,
  `NULLS LAST` or `NULLS FIRST` ([one rule on every target](../language.md#the-place-of-none-in-an-order)).
  On a final `order by` with `limit`, a key proved non-null can omit that
  suffix. The proof can come from a field declaration, a required filter
  or inner join test, or the value itself, such as `coalesce(note, "")`.
  It follows fields through projections and stops where an outer join can
  supply NULL. A later test can prove the field non-null again. The SQL
  keeps explicit placement for windows, groups, `distinct` and expressions
  whose checks a different scan could skip, even in an earlier relation.
- A window is written inline in its result field. The compiler writes
  the uppercase function name and the arguments in order, including
  an explicit count or default. It writes `COUNT(*)` for `count()` and
  `AVG(CAST(x AS REAL))` for `avg(x)` of an `Int`, then `OVER (`, its `PARTITION BY` keys,
  its `ORDER BY` keys and its frame, each when present and separated by
  single spaces, and `)`. The frame is the one the plan resolves, written
  out as `<ROWS|RANGE|GROUPS> BETWEEN <start> AND <end>` with
  `UNBOUNDED PRECEDING`, `<n> PRECEDING`, `CURRENT ROW`, `<n> FOLLOWING` or
  `UNBOUNDED FOLLOWING`: an omitted frame of an aggregate window is
  `RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW`, which is the whole
  partition without `ORDER BY`. Ranking, distribution, `lag` and `lead`
  functions have no frame. A `sum` or `avg` of a `Float` writes this call
  twice and a `COUNT(x)` over the same window inside its
  [check](#checked-float-results), and a `sum` of an `Int` without a proof its
  [two halves](#aggregate-inputs-and-integer-sums). Each of these calls writes the
  same keys, a computed one with its [check](#checked-int-results), so that
  SQLite sorts once. A
  statement with a window has no `GROUP BY`, `HAVING` or aggregate.
- `count()` is `COUNT(*)`, `count(x)` is `COUNT(x)`, `count_distinct(x)` is
  `COUNT(DISTINCT x)`, `min` and `max` are `MIN(x)` and `MAX(x)`, of a `Float`
  with `+ 0e0` after it ([one zero](../language.md#one-zero)), `avg(x)` is
  `AVG(CAST(x AS REAL))`, by the language's rule that an `Int` is cast to the
  target's binary64 before it is averaged, and `sum(x)` is `SUM(x)` or its
  [two halves](#aggregate-inputs-and-integer-sums). A `sum`
  or `avg` of a `Float` is `SUM(x)` or `AVG(x)` in its
  [check](#checked-float-results), with `COUNT(x)`. The argument
  of `count`, `min`, `max`, `avg` or `sum` may be arithmetic, as in `` SUM(`s0`.`a` * `s0`.`b`) ``.
- `sign(n)` uses the required build's `SIGN(n)`. Explicit `Int` conversions
  use `CAST(n AS REAL)` or `CAST(n AS TEXT)`. Unary `+` retains the operand,
  including a negative zero. On `Float`, negation uses `-1.0 * x` and
  `abs(x)` uses `ABS(x) + 0.0` so that `-(0.0)` is negative zero and
  `abs(-0.0)` is positive zero. Two maximal finite `Float` values yielded
  infinity for both native `sum` and `avg`, so those aggregates and `+`, `-`,
  `*` and `/` on `Float` are written inside
  [checks](#checked-float-results).
- On `Int`, division truncates toward zero and remainder follows the
  dividend's sign. A zero divisor and the minimum divided by −1
  [fail](#checked-int-results), while the remainder of that division is zero.
  The operators `+`, `-`, `*`, `/` and `%` are written between their operands, `abs(x)` as
  `ABS(x)`, and a unary `-` right before its operand, so a unary `-` before
  an `Int` literal is one signed literal: `-9223372036854775808` is the
  `INTEGER` minimum, while `0 - 9223372036854775808` reads as a `REAL`, so
  9223372036854775808 is refused anywhere but there (rule 9). A unary `-`
  before another one is written `-(-x)`, never `--`, which starts a comment.
- `HAVING` follows `GROUP BY` and holds only a `group by` key's column, an
  aggregate, a value computed over them, a literal, a parameter, comparisons,
  `AND` and `OR`; an output read by its name is written as its key, aggregate
  or expression, never as the name, which SQLite would read there as the output or as a
  column of that name. The whole test stands in `CASE WHEN COUNT(*) THEN ... END`
  where SQLite would else move a checked part of it below the grouping.
- A `Bool` literal is written `1` or `0`: SQLite reads `TRUE` and `FALSE` as
  a column or result alias of that name when one exists, and the table may
  have columns that the contract does not name. Other literals are written
  as single files write them: an unsigned `Int`, an unsigned finite `Float`
  and a single-quoted `Text` with each quote doubled; a `Text` literal beside
  a `Date` or `Timestamp` is the value it spells, in the stored width
  (`'2024-02-29'`, `'2024-02-29 12:00:00.500000'`). A `Text` literal that
  holds NUL is refused (rule 9). No literal is a `GROUP BY` or `ORDER BY`
  key, where SQLite reads a number as a result position: a constant output
  orders by its position, and a constant key of a JOIN, such as `order by 0.5,
  t.id`, is written `0 + 5`. Both sort nothing. So is a key that SQLite's
  parser makes such a number, the NULL test of a literal or an `and` with `False`:
  `order by a.b and False` is ``0 + (`s0`.`b` AND 0)``.
- Each parameter has one number, from 1 in the order of its first read in the
  clauses (`SELECT`, then `WHERE`, then `HAVING`, then `ORDER BY`, whose keys can
  stand as columns of a derived table), and each read is written `?N` with it.
- The artifact's `target` is the contract target. A SQL AST or a document
  that breaks any rule above is BLOCKED with `PIE-B1008` (rules 36 and 38 of
  [compile refusals](#compile-refusals)).

The VERIFIED document is the `pietto.sql-emission.v1` envelope, or `v2` when
the selected query declares header parameters, as
[project CLI JSON v2](project-cli-json-v2.md#emit-sql-result) states, with
these SQLite values: `fixed_values` is empty; `binding_obligations` has one
`structural_count_interval` for each count that a parameter gives;
`parameter_uses` has one entry per rendered read, in occurrence order, each
with its parameter's `server_index` N above and the `physical_type` of its
type's storage kind (`sqlite_integer`, `sqlite_bool01`, `sqlite_text`,
`sqlite_real`, `sqlite_date_text`, `sqlite_timestamp_text_us` or
`sqlite_uuid_blob`), so a parameter read twice has two entries with one N;
`requirements` lists the plan's original demands with their target evidence
under the rule `sqlite_b2` and, as v2 requires, the generated
`query_parameter` requirement (rule `R04`) of each rendered read; and
`ranges` cover the statement byte for byte, in order, each with the plan
object it renders as its `subject`.

Each column has its export's logical type and nullability, a nullability
that `check` leaves unknown, as a comparison's, being nullable. A column that
reads a source field, selected directly or as a `group by` key, has that
field's contract `representation`; a `count` has the storage `sqlite_integer`
and the `int_range` 0 to 9223372036854775807. A `min` or `max` of a field
keeps that field's storage and domain. A `count_distinct` is a `count`.
Aggregate windows have the same domains as their grouped equivalents.
The result of `row_number`, `rank`, `dense_rank` or `ntile` has the
`int_range` 1 to 9223372036854775807. A value window keeps its field's
domain unless a non-NULL default can supply another value. A `Decimal`
column of any of these is the [text of its value](#decimal-values). Any other
value, including `percent_rank`, `cume_dist`, arithmetic, an `avg` or
a `sum`, has its type's storage kind
and the widest domain of its type (an `int_range` of signed 64 bits,
`bool01`, `finite_float`, or `text` with `max_characters` null), except that
an `Int` literal's range is its value and a `Text` literal's
`max_characters` is its length. Each column's `correspondence` names its
`export`, its `projection` (an aggregate projection in an aggregated
relation) and its `sql_symbol`, its position. A column that reads a source
field also names `source`, `field` and `source_port`, with the `input_port`
it reads outside aggregation or the `group_key` it is. After a JOIN, every
such column, a `group_key` one too, names the `join_port` of the input that
it reads, which tells a self-join's inputs apart, and no `input_port`, and
its `representation`'s `nullable` is its export's. Missing rows supply NULL
on the right of a LEFT JOIN, the left of a RIGHT JOIN and either side of
a FULL JOIN, including fields declared non-null. A column of a set operation
names its `set_column`, and has its type's storage kind and widest domain. An aggregate column
names its `aggregate`; a window column names its `window`; and any other
column names its select `expression`.

## Differences from PostgreSQL and MySQL

The facts are observations of S05, at Gate 0 on SQLite 3.53.1 under
CPython 3.13.13 and 3.12.13 with identical results, unless a row says
*inferred* or names another source. Each row states what this tier does
about it.

| Difference | Fact on the measured build | Handling |
| --- | --- | --- |
| Type affinity | A table that is not `STRICT` converts a value by the affinity of its column where the value keeps its meaning, and else stores it as it is: `'abc'`, 7.5 and a BLOB stay what they are in an `INT` column, `'abc'` passes `n > 100` there and counts as 0 in a `sum`. The canonical `Date` and `Timestamp` texts look like no number, so a `NUMERIC` column keeps and compares them as a `TEXT` one does | [The affinity decides which fields a column can have](#emission-contract-values). Execution checks the declaration and the type and domain of each stored value before the statement runs. |
| `Int` overflow outside `sum` | `9223372036854775807 + 1` gives a `REAL`; `abs(-9223372036854775808)` fails with `integer overflow`. S14's native cells saw a `+`, a binary or unary `-` and a `*` whose result leaves signed 64 bits give the `REAL` of the binary64 operation, without an error, `abs` of the minimum fail with `integer overflow`, and a `sum` of such a value give a `REAL` too, while each result at the bounds is the exact `INTEGER` | `Int` arithmetic without a [check](#checked-int-results) only with a range proof: each field read contributes its contract `int_range`, each read on its own, and each literal its value, each operation's bounds follow from its operands', and the bounds of the result, an aggregate's argument row by row included, must lie inside signed 64 bits. `check` bounds a single file's literals to signed 64 bits (`PIE-S2364`); in a project, rule 9 refuses 9223372036854775808 anywhere but right after a unary `-`. The `sqlite_file` route holds each value to its `int_range` before the statement runs ([execution](#execution)) |
| `sum` overflow | `sum()` fails with `integer overflow` (`SQLITE_ERROR`, code 1) as soon as a partial sum leaves signed 64 bits, even when the result is inside them, so the scan order decides: `[MAX, 1, -1]` fails and the reverse gives `MAX`, and an index on the column changes the plan and so the result. Over values of one sign it failed exactly when the result left signed 64 bits, in all 5,334 random cases; over mixed signs 470 of 2,666 failed with the result inside; no wrong value was returned | `SUM(x)` stands only with a [proof for every partial sum](#aggregate-inputs-and-integer-sums), and otherwise the two halves of the values are summed apart. A `limit` can leave an overflowing group unevaluated. |
| Window `sum` | A window `sum` fails with `integer overflow` too when a partial sum leaves signed 64 bits. S15's native control: over `-606`, `0`, `-9223372036854775806`, a frame from `1 FOLLOWING` to `3 FOLLOWING` failed although every frame's sum fits | `SUM(x)` stands over a growing frame from `UNBOUNDED PRECEDING` to `CURRENT ROW` or `UNBOUNDED FOLLOWING` with a proof, and over a moving `ROWS` frame with a [bound on its width plus one row](#aggregate-inputs-and-integer-sums), even for inputs of one sign. Every other `Int` frame sums the two halves. Rule 5c refuses a moving `sum` of a `Float`. |
| Window `EXCLUDE` | SQLite computes a frame with `EXCLUDE` row by row. S15 measured, through Python's `sqlite3` under CPython 3.13.13 with a warm cache, over a 92 MiB table of 1,048,576 rows: `COUNT(*)` over `ROWS BETWEEN 1000 PRECEDING AND CURRENT ROW EXCLUDE CURRENT ROW` took 13.7 s, `GROUPS BETWEEN 2 PRECEDING AND CURRENT ROW EXCLUDE GROUP` or a whole partition with `EXCLUDE CURRENT ROW` passed 30 s in each round, and five windows, one with `EXCLUDE GROUP`, took 76.6 s and 78.5 s in one statement on the route. Each admitted frame it timed took under 5 s, except three that passed 30 s in a round whose host load rose to 1842 and took 2.6–4.0 s when timed again at load 216 to 33; the same five windows without `EXCLUDE` took 6.6 s and 7.0 s on the route | No `exclude` other than `exclude no others`, which excludes nothing and is left out (rule 5b), since the route's default deadline, `limits.seconds`, is 20 s |
| Collation | A column may be `COLLATE NOCASE`; `PRAGMA table_xinfo` does not report a column's collation. With `COLLATE BINARY` written, comparisons, `ORDER BY`, `GROUP BY`, `HAVING`, `count(distinct ...)`, `min` and `max` compare bytes, on either side of a comparison, and so do a window's `PARTITION BY` and `ORDER BY` (S15's `nocase` cell). In a JOIN's `ON` without `COLLATE`, the left operand's column decides, so a `COLLATE NOCASE` column matches `'A'` with `'a'`; with `COLLATE BINARY` the native JOIN cells compare bytes on `COLLATE NOCASE` key columns with indexes of the other collation | Project SQL writes `COLLATE BINARY` (see [SQL](#sql)), in an `ON` too; single files keep the `BINARY` premise |
| Encoding | A database may be `UTF-16le`, and `PRAGMA encoding` reports it | Emission assumes UTF-8 (`client_encoding` `"UTF-8"`); execution checks `PRAGMA encoding` |
| Identifier case | Every identifier, quoted or not, matches without ASCII case: `"a"` and `"A"` are one column, tables `IC` and `ic` one table | Columns that collide under ASCII case folding are refused (rule 31); the relation name must equal the connector's string exactly (rule 27); the SQL names only the relations `q0`, `q1`, ..., their columns `c0`, `c1`, ..., the aliases `s0`, `s1`, ... and qualified columns; `identifier_case` is not admitted |
| JOIN keys and outer rows | A NULL matches another NULL only under `IS NOT DISTINCT FROM`. Outer joins supply NULLs for missing rows. A CROSS JOIN repeats each row for every row on the other side. | The native project cells check repeated keys, NULL keys, BINARY matches on NOCASE columns, Float keys and a Cartesian product. |
| NULL order | Ascending order puts NULL first by default. Explicit `NULLS FIRST` and `NULLS LAST` hold in all four combinations. | Explicit placement, including in windows, except for proven non-null keys on [eligible pages](#sql) |
| `row_number`, and a `ROWS` frame, among peers | Which of two peers in a window's order gets the lower number, and which of them a `ROWS` frame takes, is not determined, as on PostgreSQL (*inferred*) | Written as the language states it; the native cells give `row_number` an order without peers, and each `ROWS` frame an order by a unique key or the whole partition |
| `-0.0` | A `REAL` column stores `-0.0` as `0.0`, of a `STRICT` table or another. A bound `-0.0` keeps its sign as a value, also through `abs`, and loses it when cast to text; `GROUP BY` puts both zeros in one group and keeps the first; `count(distinct ...)` counts them once | No stored value is a negative zero, but a computed one can be. A projected `Float` parameter returns `-0.0` as Pietto's value does; `count_distinct` counts the two zero encodings once, and a group key, a DISTINCT value and a `min` or `max` are written `<value> + 0e0`, which is `0.0` for either ([one zero](../language.md#one-zero)). The `ABS(x) + 0.0` lowering produces positive zero for either input sign |
| `Bool` | An `INTEGER` column stores 2 and -1, and one declared `BOOLEAN` too | Emission assumes 0 and 1 (`bool01`, `row_domain_matches`); execution checks each value |
| NaN and infinities | A bound NaN becomes NULL; a `REAL` column stores ±Infinity | Execution refuses a NaN or infinite `Float` parameter before it binds and checks each stored value; emission assumes finite values (`finite_float`) |
| NUL in `Text` | A `TEXT` value may hold NUL, and `length` counts only up to it; invalid UTF-8 is stored too, and no SQL form detects it | A project assumes NUL-free UTF-8 when emitting `LENGTH`, `SUBSTR` or `REPLACE`. Execution verifies this for every stored text field and parameter. Rule 9 refuses NUL in a literal |
| `Float` results that are not finite | `+`, `-`, `*`, `/`, `SUM` and `AVG` return ±Infinity past the finite range, `*` and `/` return zero for an underflow, `x / 0.0` is NULL and a NaN is NULL, all without an error. This tier's checked SQL gave no wrong result in 90,000 results of random expressions and 3,000 random tables of sums, on this build and on 3.46.1 | The SQL [checks each result](#checked-float-results) and fails where PostgreSQL's float8 operators and `sum` fail |
| `avg` rounding | `AVG(CAST(x AS REAL))` equalled compensated summation (`math.fsum`) divided by the count in 400 of 400 random cases, whatever the scan order, and plain left-to-right summation in 221; under cancellation it differs by more than the last bit (`[1, 2^53, -2^53]` gives 1/3 where plain summation gives 0). PostgreSQL's plain summation is *inferred*, not measured | The lead's ruling, stated to the owner as inform under PL.47: within the existing rules, which leave the summation of a binary64 average to the target, so the result may differ from PostgreSQL and MySQL in the last bits, or more under cancellation, and this page and the language guide say so. The native cells compare with `fsum` divided by the count, never with plain summation; R1 passes its `avg` entries only on data whose sum does not depend on the order and records a cancelling case as an observed difference. A claim of bitwise equality with PostgreSQL, or SQL that imitates plain summation, would need the owner |
| `HAVING` and bare columns | `HAVING` runs without `GROUP BY` and may read an output alias or a column that is not grouped, and a `SELECT` of an aggregated query may read a column that is not grouped (PostgreSQL refusing these is *inferred*) | The SQL writes only aggregates, qualified `group by` keys, literals and parameters there, and the projection rule refuses other fields (rule 11) |
| Quoted names | A double-quoted name that names no column reads as text (a B1 Q0 cell; see the route's [B2 handoff](../phases/phase-78/route.md#b2-handoff)) | Backtick quoting |
| `LIKE` | `LIKE` folds ASCII case; the build has no ICU | Project `like` and `not like` use `GLOB` for [case-sensitive literal patterns](#text-patterns-and-padding). Dynamic patterns are refused. |

## Compile refusals

A SQLite emission reports only the blockers of the table below, and no other
`PIE-B10xx` detail (*derived*). A contract that breaks its schema is still
`INPUT_REJECTED` with `emission_contract_schema` and has no blockers.
Emission first runs `check --project`, then the one existing verification of
the project SQL plan, then reads the contract, then checks these rules:

- Rules 1–34, with rule 3a after rule 3 and rules 5a, 5b and 5c after rule 5,
  are checked together. The document lists one blocker for each rule that
  fails, in rule order, and none for a rule that holds.
- A rule that fails at several sites reports the first one only: source,
  stage and expression sites in source order (path, line, column), source
  fields in shape order, and premises in contract order (`environment`, then
  each source's `premises`, in `sources` order). Where it fails in several
  SELECTs of the statement, it reports the one that the others build on, so a
  query stands before its reader, wherever the two are in the file.
- A rule whose subject is absent holds: rule 5a needs a JOIN, rules 5b and
  5c a window, rules 12–14 their clause, rule 18 a parameter read, and rules
  25–34 a contract entry for the read source.
- When the plan is unavailable, rule 5 reports at the plan's first blocker,
  and rules 5a, 5b, 5c and 6–34 are not checked.
- Rule 5 also fails on a plan that carries single-match obligations, which
  only a private single-match request adds; `check --project` adds none, so
  no source statement reaches that failure and no cell covers it
  (*derived*).
- Rule 20 counts the nodes and the expression depth of the SQL AST that the
  adapter will build, from the plan and before anything is built. A built AST
  with another count does not correspond to the plan (rule 36).
- Only when rules 1–34, 3a, 5a, 5b and 5c all hold is the SQL built, verified,
  rendered and put in its document; then the first of rules 36–40 that
  fails is the only blocker.

"Existing" names the suggestion text that the other targets give the same
detail today, with no family. A suggestion "by the premise rule" is the
existing text for that premise detail with the SQLite value of the premise
table in it.

| # | Code | Detail | Fails when | Site | Suggestion |
| ---: | --- | --- | --- | --- | --- |
| 1 | `PIE-B1005` | `declared_scope_conflict` | Two declarations of one premise key in one scope have different values | The later declaration | Existing |
| 2 | `PIE-B1003` | `target_release_mismatch` | `target.release` is not `"3.53.2"` | None, as today | `the reviewed sqlite release is "3.53.2"` |
| 3 | `PIE-B1003` | `literal_policy_not_admitted` | The literal policy is not `preserve` | The statement | `SQLite emission takes --literal-policy preserve only` |
| 3a | `PIE-B1003` | `rewrite_rules_not_admitted` | `--rewrite-rules` ([rewrite rules](../language.md#rewrite-rules)) is `v1` | The statement | `SQLite emission does not take --rewrite-rules v1; leave the option out, as its rules are reviewed for PostgreSQL 18.7` |
| 4 | `PIE-B1003` | `premise_not_admitted` | An `identifier_case`, `row_security`, `session_sql_mode` or `session_time_zone` premise is declared | The declaration | `remove this premise; SQLite project SQL does not use it` |
| 5 | `PIE-B1003` | `query_shape_not_admitted` | The plan is unavailable at another clause or uses a relation shape outside [admission](#admission) | The first such stage other than a JOIN of source reads | `read or join sqlite.table sources, VALUES relations, tables and queries. Test the rows of a let with capture lines with any(...) instead, such as any(i.k == a.k and i.n > 1 for i in items). For a collected list join the rows and read them flat. Under distinct, select Int, Decimal, Text, Bool, Float, Date, Timestamp, Instant, Duration or UUID values` |
| 5 | `PIE-B1003` | `order_by_evidence_missing` | The plan is unavailable, and its first blocker is an `order by` key without a known type, such as `None is None` | The key, or the `order by` | `without GROUP BY, a key must be an input field, an expression, a let name or a SELECT output, with every part of a known type that orders` |
| 5a | `PIE-B1003` | `join_condition_not_admitted` | A JOIN is outside the source and match forms of [admission](#admission); an `on` that calls a relationship is checked as the body the plan expands | The JOIN clause | `use cross join without on, or test the inputs that are joined so far in on. An asof join compares fields of one type (Int, Text, Bool, Date, Timestamp or Instant)` |
| 5b | `PIE-B1003` | `window_not_admitted` | A window or one of its arguments, keys or modifiers is outside [admission](#admission), apart from the frame check of rule 5c | The window | `use a window without RANGE offsets or exclusions, with sum of an Int, Decimal, Float or Duration field, min and max of an Int, Decimal, Float, Date, Timestamp, Instant or Duration field, avg of a Decimal or Duration field, avg of an Int or Float field without a frame or over the frame from unbounded preceding to current row or unbounded following, and other value functions of an Int, Decimal, Text, Bool, Float, Date, Timestamp, Instant or Duration field. Use literals for offsets, positions, bucket counts and defaults, and a default of lag or lead with no more decimal places than the argument` |
| 5c | `PIE-B1003` | `window_sum_frame_not_admitted` | A window sum of a `Float` has neither a cumulative nor a whole-partition frame | The window | `write a window sum of a Float over the frame from unbounded preceding to current row or unbounded following, or omit the frame: SQLite keeps the rounding of the rows that leave a sliding frame` |
| 6 | `PIE-B1003` | `source_count_not_admitted` | The statement reads no physical or literal input, or an `any(...)` or another [read of a whole relation](#reads-of-a-whole-relation) stands where it is not admitted | The first such read in the text, or the statement | `read a sqlite.table source or a VALUES relation, directly or through other queries` |
| 7 | `PIE-B1003` | `field_type_not_admitted` | A source field that the statement reads has no logical type in the representation table, or is a `Decimal` of more than 18 digits or without digits | The source field | `read only Int, Decimal(p, s) with p at most 18, Text, Bool, Float, Bytes, Date, Timestamp, Instant or UUID fields. A source may declare a field of another type that nothing reads` |
| 7 | `PIE-B1003` | `enum_storage_not_admitted` | A source field that the statement reads is an `enum` | The source field | `A SQLite project has no storage for an enum: declare the field as Text and test its labels with a check.` |
| 8 | `PIE-B1003` | `parameter_not_admitted` | A header parameter's type falls outside the parameters of [admission](#admission) | The parameter declaration | `declare Int, Text, Bool, Float, Date, Timestamp or UUID parameters, with or without None` |
| 9 | `PIE-B1003` | `expression_not_admitted` | An expression in `select`, `where` or `having`, or arithmetic in an aggregate's argument, is outside the expressions of [admission](#admission), or is a `Text` literal that holds NUL, or an `Int` literal of 9223372036854775808 anywhere but right after a unary `-`, or a number literal in arithmetic whose digits, with the decimal places of the value beside it, do not fit signed 64 bits, or a `Decimal` constant with decimal places [beside a `Float`](#decimal-values) whose digits do not | The expression | `use comparisons of two values of one type or of two numbers, two of them for an Int or a Decimal between one and a Float, logical and NULL tests, supported scalar calls, +, -, *, / and % of two Int values or of a Decimal and a Decimal or Int value, or +, -, * and / of a Float with a Float or an Int. Add and subtract times and Durations, and multiply or divide a Duration by an Int, without a literal None. Float(x) converts a Decimal. In an aggregate argument use +, - and * of fields and number literals. Compare a Date or Timestamp with the other of the two or with a Text literal that spells one value (YYYY-MM-DD, YYYY-MM-DD HH:MM:SS[.ffffff]), a UUID with one that spells it, and Bytes fields with == or !=. Instead of matches(...) or a like with another pattern use like with a literal pattern, contains, starts_with or ends_with. For round(x) of a Float test the bounds of x. A query that in reads has one column. One that scalar reads has at most one row: aggregate it without group by or give it an order by a unique key and limit 1. Write a number literal in arithmetic with at most 18 digits, the decimal places of the value beside it included` |
| 9a | `PIE-B1002` | `decimal_scale_limit_exceeded` | A [computed `Decimal`](#decimal-values), or a literal or a constant that no comparison reads or that is the middle of a chain such as `lo <= 0.5 <= hi`, or a `Decimal` constant beside a `Float`, has more than 18 decimal places, or `Decimal(x, p, s)` has fewer places than `x`, where `check`, which gives that PIE-S2104, does not know the digits of `x` | The expression | `declare the fields or write the numbers with fewer decimal places: SQLite project SQL computes with at most 18 in a Decimal, and a quotient or an average without round has 12 or more. Round one before it is multiplied by another, as in round(a / b, 4) * c. Decimal(x, p, s) drops no decimal place of x, so give it an s that keeps them all` |
| 9b | `PIE-B1003` | `time_zone_not_admitted` | `local` or `instant` names another time zone than `"UTC"` | The call | `convert with "UTC", or emit for another target: SQLite has no time zones` |
| 10 | `PIE-B1003` | `aggregate_not_admitted` | An aggregate is outside the aggregates of [admission](#admission), or is a `count_distinct` of several fields inside an expression | The aggregate | `use count or count_distinct of a value that is not Bytes, min or max of a number, Date, Timestamp, Instant or Duration, avg or sum of an Int, Decimal, Float or Duration, median or quantile of an Int field, a Decimal or a Float, or a group test, filtered count or filtered Int sum. Select first and last of one sqlite.table source in a query where no where, group by or other aggregate reads a computed let. Their value has a type other than Bytes or UUID, and their order and the group by keys cover a unique key of fields declared without None. Select count_distinct of several fields as the only output of a query without group by` |
| 11 | `PIE-B1003` | `select_expression_not_admitted` | In an aggregated relation, a result field reads something other than `group by` keys, aggregates and literals | The result field | `in a relation with group by or an aggregate, select group by keys, aggregates, literals and expressions over them` |
| 12 | `PIE-B1003` | `group_key_not_admitted` | A `group by` key falls outside [admission](#admission) | The key | `group by direct Int, Decimal, Text, Bool, Float, Date, Timestamp, Instant, Duration or UUID fields of the relations that this one reads, or by a let that computes a value of such a type` |
| 13 | `PIE-B1003` | `order_key_not_admitted` | An ordering key is outside the grouping and order row of [admission](#admission) | The key | `order by a field, a SELECT output or a calculation of a type other than Bytes. After grouping, use selected outputs` |
| 14 | `PIE-B1003` | `limit_not_admitted` | The `limit` is neither an `Int` parameter nor an `Int` literal from 0 to 9223372036854775807 | The `limit` | `write limit as an Int literal` |
| 15 | `PIE-B1005` | `target_profile_conflict` | As on the other targets | As today | Existing |
| 16 | `PIE-B1006` | `requirement_profile_conflict` | As on the other targets | As today | Existing |
| 17 | `PIE-B1004`; `PIE-B1005` | `operator_environment_premise_missing`; `operator_environment_premise_mismatch` | The statement-scope premise is needed and missing; it has another value than `"builtin_only"` | The statement | By the premise rule |
| 18 | `PIE-B1004`; `PIE-B1005` | `parameter_protocol_premise_missing`; `parameter_protocol_premise_mismatch` | The statement-scope premise is missing; it has another value than `"sqlite_prepared"` | The statement | By the premise rule |
| 19 | `PIE-B1007` | `parameter_occurrence_limit_exceeded` | The placeholders exceed the `parameters` limit. Each repeat in a [check of a `Float` result](#checked-float-results) counts | The statement | Existing |
| 20 | `PIE-B1007` | `generated_structure_limit_exceeded` | A read source or the result has more columns than the `columns` limit, with one more for each test of an asof JOIN that reads the source, the statement joins more than 64 inputs, a set operation has more than 500 operands, an asof JOIN before another JOIN being two of them, or the SQL AST that the adapter will build has more nodes than `nodes` or an expression deeper than 500 levels, or a WHERE deeper than 980 levels with the JOIN conditions and the HAVING parts that SQLite adds to it, or windows over each other whose SELECTs add up to more than 980 levels, counted from the plan, or the statement reads one table more than 65,534 times, counting each read of a relation that reads it. A relation of the statement counts as one node more, and its reader stands one level below it. A `Float` operation counts as three levels, a [calendar call](#calendar-calls) as two to twelve, and an `and` or `or` with one in its right operand, or a range with one in its upper bound, as two | The statement | Existing |
| 21 | `PIE-B1006` | `requirement_conflict` | As on the other targets | As today | Existing |
| 22 | `PIE-B1006` | `requirement_enforcement_missing` | As on the other targets | As today | Existing |
| 23 | `PIE-B1001` | `source_family_mismatch` | A read source is not a `sqlite.table` source | The source | Existing |
| 24 | `PIE-B1001` | `source_mapping_missing` | A read source has no contract entry | The source | Existing |
| 25 | `PIE-B1001` | `contract_fields_mismatch` | The entry does not describe every shape field once, in shape order; `related` lists each field that is not at its place there, beginning with the first one left out or out of order | The source | Existing |
| 26 | `PIE-B1001` | `source_identifier_unrepresentable` | `relation.namespace` is not `"main"`, or `relation.name` holds a dot or NUL or starts with `sqlite_` in any ASCII case | The source | `use the relation namespace "main" and a bare table name with no dot or NUL that does not start with sqlite_` |
| 27 | `PIE-B1001` | `contract_relation_mismatch` | `relation.name` is not the connector's string | The source | `make the contract relation name equal the sqlite.table name` |
| 28 | `PIE-B1001` | `row_domain_premise_missing` | The premise is missing or not `true` | The source | Existing |
| 29 | `PIE-B1001` | `read_only_premise_missing` | The premise is missing or not `true` | The source | Existing |
| 30 | `PIE-B1004`; `PIE-B1005` | `client_encoding_premise_missing`; `client_encoding_premise_mismatch` | The premise is missing; it has another value than `"UTF-8"` | The source | By the premise rule |
| 31 | `PIE-B1001` | `column_identifier_unrepresentable` | A field's `column` holds NUL, or equals an earlier `column` of the source under ASCII case folding | The source field | `map each field to its own column; SQLite matches column names without ASCII case, so "A" and "a" are one column` |
| 32 | `PIE-B1002` | `contract_nullability_mismatch` | A field's `nullable` does not fit the field | The source field | The text of every target: what to set in the contract, and that `pietto contract draft --replace NAME` writes the entry again |
| 33 | `PIE-B1002` | `contract_storage_mismatch` | A field's `storage` or `domain` is not its logical type's row of the representation table | The source field | The same, with the SQLite column of the [contract values](../project-package.md#emission-contract-values) |
| 34 | `PIE-B1005` | `field_domain_premise_mismatch` | A field premise disagrees with the field's `domain` | The source field | Existing |
| 36 | `PIE-B1008` | `internal_plan_ast_correspondence` | The SQL AST breaks a rule of [SQL](#sql) or does not correspond to the plan | None | Existing |
| 37 | `PIE-B1007` | `sql_byte_limit_exceeded` | The rendered SQL exceeds `sql_bytes` | None | Existing |
| 38 | `PIE-B1008` | `internal_artifact_correspondence` | The artifact verifier refuses the document | None | Existing |
| 39 | `PIE-B1007` | `artifact_byte_limit_exceeded` | The public document exceeds `artifact_bytes`. A statement whose `ranges` would pass it at 200 bytes a record is refused before the document is built | None | Existing |
| 40 | `PIE-B1008` | `internal_lineage_mismatch` | The plan and the statement's [column lineage](lineage-v1.md#check-in-project-emission) name different source fields for one output | The statement | Existing |

PostgreSQL and MySQL emission of a `sqlite.table` source is BLOCKED with
`PIE-B1001` `source_family_mismatch` where those emitters place that detail
today, beside `PIE-B1006` `requirement_conflict`, among their
other blockers in their existing order, as for a `duckdb.arrow` source;
DuckDB emission of a `sqlite.table` source is its rule 19, and SQLite
emission of a `postgres.table`, `mysql.table` or `duckdb.arrow` source is
rule 23 above.

`compile_sql` and `compile_all_sql` return the document, byte for byte what
the command prints. A verified document's bytes come only from the adapter.

## Other entry points

- `compile_query(dialect="sqlite")` compiles a query of this page, and
  [execution](#execution) states where it runs and which entry points refuse
  it.
- `pietto explain --project` and every inspection stay non-executing and
  dialect-neutral, and no SQLite catalog is inspected.
- `pietto lsp` reports what `check` reports, so a project `sqlite.table`
  stops being `PIE-S2306` there too.

## Execution

Use the [calendar project](../../examples/projects/sqlite/main.pietto)
from the [repository root](../../examples/README.md#get-the-files) with an existing database matching
[its contract](../../examples/projects/sqlite/contract.json). The example
expects an `events` table with a non-null INTEGER `id` and a non-null
TEXT `occurred_at` in the [canonical timestamp format](#civil-dates-and-timestamps).
For example, `2026-12-15 13:02:03.123456` gives date `2026-12-15` and hour `13`.

```python
import pyarrow as pa
from pietto.execution import SQLiteFileInput, compile_query, execute

query = compile_query(
    "examples/projects/sqlite",
    module="main.pietto",
    kind="query",
    name="event_calendar",
    dialect="sqlite",
    emission_contract="contract.json",
)
with execute(
    query, route="sqlite_file", access=SQLiteFileInput("events.sqlite"), premise=None
) as result:
    for batch in result:
        print(pa.record_batch(batch).to_pylist())
```

Pietto opens the file read-only. SQLite can still create or update
sidecars and temporary files as described under [Attempt](#attempt).
The checks below cover the file and values the query reads. They cannot
guarantee SQLite's memory safety on a malformed file. See the
[external reference record](../phases/phase-78/route.md#b2-external-reference-untrusted-sqlite-files)
and the [execution platform limits](#status).

### Request

`SQLiteFileInput(path)` holds a `str` or `os.PathLike`; constructing it
checks and reads nothing, and it refuses pickle and copy.
`compile_query(dialect="sqlite")` compiles each form of
[admission](#admission) with `literal_policy="preserve"`; `bind-safe` is the
adapter's rule 3 refusal (`CompileRejected`). The `CompiledQuery` has no
value slots and lists the header parameters. `export_bundle` writes it as a
[query bundle](../execution.md#query-bundles), and the query that
`load_bundle` gives runs on the route as the compiled one, with the same SQL
and the same checks of the file; the export compares them, and opens no file.
`save`, `save_recoverable`,
`recover`, `relay_live` and the job store do not take the route or the
dialect (`PIE-R1003`: `route_not_admitted` for the route `sqlite_file`,
`route_dialect_mismatch` for a SQLite query on one of their routes).

`execute()` opens no file. After its shared checks (the route `sqlite_file`
for a `sqlite` query, else `PIE-R1003`; a `SQLiteFileInput`; `premise`
None, else `PIE-R1002` `premise_type_mismatch`), it checks in this order:

1. The reader verifies the artifact afresh (`PIE-R1004`) and then checks
   the binding (`PIE-R1006`). Supply no `values` (`slot_count_mismatch`) and
   exactly the declared parameter names (`parameter_names_mismatch`), including
   optional parameters. Each needs its exact type or `None` when nullable,
   and a `Text` value must exclude NUL (`parameter_value_mismatch:<i>:<tag>`).
   The installed code must match the code that compiled the query
   (`PIE-R1005`).
2. The path is a non-empty `str` without NUL after `os.fspath`
   (`PIE-R1002` `access_not_admitted`); a relative path is joined to the
   working directory of this call (one that no longer exists is
   `access_not_admitted` too). The path is not normalized, so a `..` after a
   symbolic link steps out of the link's target, as the operating system
   reads it.
3. `isolation` is `"stable"`, the attempt's one read transaction
   (`PIE-R1002` `isolation_not_admitted`), and the limits are valid
   (`PIE-R1002` `limits_not_admitted`).
4. Defence 9: the platform is Linux x86-64 and the SQLite library in the wheel
   reports the expected release, source ID and compile options in a
   `:memory:` database (`PIE-R2002` `engine_build_mismatch`, raised as
   `RequestRejected`).

[`check()`](../execution.md#data-checks) takes the same input, platform and limits.

### Attempt

Entering the handle, or the first `next()`, runs these steps within
`limits.seconds` of its start. Each refusal is `AttemptFailed`:

1. PyArrow matches the `arrow` extra, `pyarrow==27.0.0` in both `0.2.9`
   and `0.2.10`, and `pyarrow==26.0.1` in `0.2.8` (`PIE-R2001`
   `dependency_missing`, `PIE-R2002` `pyarrow_version_mismatch`).
2. Defences 1 and 6 and the file limit: the path, as the operating system
   reads it, is an existing regular file of more than one byte and the same file
   that it resolves to through symbolic links, and each of the
   `-wal`, `-journal` and `-shm` files beside it that exists is a regular
   file too, the `-shm` file with no other link (`PIE-R2004`
   `file_type_mismatch`; `/dev/null` would open as an empty database, SQLite
   deletes the `-wal` file beside one of no byte or of one byte, which it takes
   for empty too, it opens each of the three
   files itself, where a FIFO would block it beyond the deadline, and it
   truncates an `-shm` file in place); the file and its `-wal` file hold at
   most 128 MiB together (`PIE-R3004` `file_size_limit_exceeded`, whose text
   names the limit, not the file: a path never enters the text; a `-wal` file
   can be far larger than its database). PL.47 set 256 MiB unless the checks
   and the query could not finish within 20 seconds there; S12 measured,
   with a cold cache under both interpreters, the check of a 253 MiB file
   whose 13 indexes were keyed at random run past that deadline, and
   10.9 s at 117 MiB, so the cap is 128 MiB and the deadline stays. No
   size bounds the time of the file's own expressions, which step 4
   refuses before the integrity check would run them.
3. Defences 1 to 3 and 7: one connection opens
   `Path.resolve().as_uri() + "?mode=ro"`, which percent-encodes `?`, `#`,
   `%`, `=` and `&` in the name, so a name cannot add URI parameters, never
   with `immutable=1` (which ignores locks and reads old rows); `mode=ro`
   creates no missing file. Defensive mode is on, trusted schema off,
   extension loading off, `cell_size_check` on, `mmap_size` 0 and
   `query_only` on, each read back (`PIE-R2006` `session_setting_mismatch`).
   The progress handler is installed, then the busy timeout is set to 0.1 s,
   so that the attempt can look at the deadline and at `cancel()` while it waits
   for a lock, then the authorizer; `BEGIN`
   and `PRAGMA schema_version`, the first read, open the read transaction
   that every later step shares, so the checks and the statement see one
   snapshot of schema and data.
4. Defences 4 and 5 and the value check of Q6b (i), in that transaction:
   `PRAGMA encoding` is `UTF-8` (`PIE-R2007` `file_encoding_mismatch`);
   `PRAGMA table_list` lists exactly one object of that name, in `main`,
   named exactly as the contract's `relation.name` (`PIE-R2007`
   `source_relation_missing` where the file has no object of that name), of type
   `table`, or of type `view` under [the rules below](#views)
   (`PIE-R2007` `source_object_mismatch`: a virtual or shadow
   table, or another letter case); `PRAGMA index_list` and `PRAGMA index_xinfo` show no index of the
   table with a `WHERE` clause or a key that is an expression (`PIE-R2007`
   `source_object_mismatch`); `PRAGMA table_xinfo` shows no generated column,
   stored or virtual, in the table and declares each column that the
   statement reads, or that a key of the next paragraphs holds, with
   exactly its name and a type of an
   [affinity that its field can have](#emission-contract-values)
   (`PIE-R2007` `source_columns_mismatch` for a generated column,
   `source_column_missing`, and `source_column_type_mismatch` with the type
   that the file declares and one that the field can have). The integrity check would compute
   each index expression, partial-index `WHERE` clause and virtual
   generated column of the table for every row, without the authorizer and
   within single steps that the progress handler does not split: S12's
   review saw a 12 KiB file's index expression of `hex`, `zeroblob` and
   `replace` run 94.5 s under the 20 s deadline. A stored generated column,
   which the check does not compute, is refused with them so that the rule
   stays simple and fails closed. Then `PRAGMA
   integrity_check` of the table and its indexes reports `ok` before any of
   its rows is read (`PIE-R2007` `source_integrity_failed`; it finds an
   index that disagrees with its table, which `quick_check` misses and
   which makes a query return wrong rows, and a `STRICT` type or `NOT NULL`
   violation that a tampered file holds; it runs no `CHECK` constraint,
   an expression of the file on which the route never relies: SQLite leaves
   them out on this read-only connection, and `ignore_check_constraints`
   on a [copy in memory](#views)); the
   table holds at most 1,048,576
   rows (`PIE-R3004` `source_row_limit_exceeded`); and every row holds the
   domain of each of these columns (`PIE-R2007` `source_null_found` for a NULL
   in a field declared without `| None`, else `source_value_out_of_range`). Every
   failure about a table has it in `failure.relation`, one about a column has
   the column in `failure.field`, and one about its values has the number of
   rows that hold such a NULL or value in `failure.count`. Where a value has
   another type than its field reads, as `'abc'` in an `INT` column,
   `failure.found_type` is that type as SQLite's `typeof` names it, the first by
   name where there are several, and `failure.expected_type` the field's. A
   `PRIMARY KEY` other than `INTEGER PRIMARY KEY` can hold NULL in a table that is
   neither `STRICT` nor `WITHOUT ROWID`; the count includes those rows. The values of no other
   column are checked or read, and the authorizer refuses a read of one. The PRAGMA statements
   above name the other columns and the indexes of the table too, with each type and default
   value: where one of these texts is no UTF-8, the attempt ends with `PIE-R3003` without a
   detail. The same holds for a literal or a comment in the definition of a [view](#views) that
   it reads, while the name of a table or a column there gives `engine_call_failed:23`. One scan
   checks the storage class by `typeof`, NULL only in a nullable field, an
   `Int` within its `int_range`, a `Bool` of 0 or 1, a finite `Float`
   and exactly 16 bytes for every non-NULL `UUID`,
   and the reader checks the canonical date and timestamp spellings above.
   It decodes each `Text` value from its bytes, since no SQL form
   finds invalid UTF-8, and must be UTF-8 without NUL and of at most
   `max_characters` characters. A broken view, or an expression index or
   generated column of another table, elsewhere in the file leaves these
   checks working. For a source that is a view, all but the object check and
   the check of the columns' types look at [its rows in memory](#views).
5. The compiled statement runs once with the parameters at `?1`, `?2`, ...;
   its whole result is read, `COMMIT` ends the transaction and the
   connection closes, so no lock is held while batches are delivered.
6. Each value is checked against its result column before PyArrow sees it:
   an `int` in signed 64 bits, an `int` 0 or 1 for a `Bool`, a `str`,
   binary data for `Bytes` (Arrow `binary`, without UTF-8 decoding),
   16 bytes for a `UUID` (Arrow `uuid`), a
   finite `float`, a canonical date or timestamp (Arrow `date32` or
   timezone-free `timestamp[us]`), or None in a nullable column (`PIE-R3005`
   `result_value_mismatch`, with the column's label in `failure.field`); batches follow the `ExecutionLimits`
   (`PIE-R3004`).

A statement that joins sources (S13b, under the owner's answers Q3 B and
Q3c (b)) runs step 4 for each source it reads, in the order it first reads
them, a self-join's source once, all in the one read transaction: the
object, index, column and integrity checks, the row limit and the value
check of each source table, after one encoding check of the file.

Then, with or without a JOIN, each `unique(...)` key on which the statement
[relies](../language.md#the-rules-that-a-query-relies-on) is checked before
it runs, with one bounded scan of at most 1,048,576 rows each,
`` SELECT COUNT(*) FROM (SELECT 1 FROM `main`.`<table>` WHERE
(`<column>` IS NOT NULL) AND ... GROUP BY `<column>`, ... HAVING
(COUNT(*) > 1)) ``. Its fields
compare as Pietto's `==` does: a `Text` key column is followed by
`COLLATE BINARY`, without which a `COLLATE NOCASE` column would count
`'A'` and `'a'` as one key, and a `Float` key's `-0.0` and `0.0` are one
value, as a `REAL` column stores both as `0.0`. An authored key's
NULLs are distinct, so two rows whose key holds a NULL never break it. A
count other than 0 fails
the attempt with `PIE-R2007` `source_key_duplicate` before the statement
runs, and no batch is delivered: `failure.relation` is `("main", <table>)`,
`failure.key_fields` the key's columns in the key's order and
`failure.count` how many key values more than one row has. The keys are the
one that keeps a JOIN, also of a table or query [that the aggregate
reads](../language.md#each-stored-row-once), from repeating its rows, the first that
bounds an [integer sum](#aggregate-inputs-and-integer-sums), and each one that
keeps an order from having [ties](../language.md#rows-that-tie-in-an-order), of a
`limit`, a window, `first`, `last` or `string_agg`. A key that no proof of the
statement uses is not checked. A
table that an [`any(...)`](#existence-tests) or a
[read of a whole relation](#reads-of-a-whole-relation) reads is checked as each
source the statement reads is, in the order it first reads them. The keys are
those of the whole statement, with the queries that it reads: `scalar g.s` over
`s = sum(amount)` relies on the key that bounds that sum. The check includes
rows that a later `where` would discard.

A statement that joins sources, has a [set operation](#set-operations), gives
[subtotals](#subtotals) or [walks a table](../language.md#vertices-from-tables) can return more
rows than its sources hold. It reads its result in batches as delivery cuts and measures
them, `batch_rows` rows at a time with the bytes that delivery counts, and
stops after the first batch that crosses `max_rows`, `max_bytes` or
`batch_bytes`; each row read passes the result check of step 6 as it is
read, inside the read transaction, so a value that fails it is `PIE-R3005`
in the phase `query`, where any other statement reports it in the
phase `result`. Delivery then runs to the limit and the crossing batch
fails with `PIE-R3004`. An error that only a row past the stop would raise
(`PIE-R3003`, `PIE-R3005`) may not be seen, depending on how much SQLite
computes before it returns a row: Python's driver steps one row past the
last it returns, so a `GROUP BY` read row by row computes one more group,
and a statement ordered by an aggregate computes every group before its
first row (the native cells). Any other statement reads and checks
its whole result when the attempt opens.

#### Views

The user's page on views is [SQLite views](../execution.md#sqlite-views). A source of type
`view` takes these steps before step 4, all in the read transaction of the file:

1. `PRAGMA function_list` gives SQLite's functions. `EXPLAIN SELECT * FROM` the view compiles it,
   and runs none of it. The authorizer writes down each table and function that SQLite names,
   those of the views below it included.
2. Each function must be built in and flagged deterministic (`0x800`), or be an aggregate or a
   window function, which SQLite does not flag (`PIE-R2007` `view_call_not_admitted`).
   Where the view calls a date function, the texts of the views in `sqlite_schema` must have no
   `'now'`, `'localtime'` or `'utc'`, also in double quotes, and no such call without a time.
   The texts `'subsec'` and `'subsecond'` are allowed as modifiers or a `strftime` format.
   As a time value they ask for the current time.
3. Each name that `PRAGMA table_list` gives as a view was compiled with it. Each other one passes
   the object, index, column, integrity and row checks of step 4, unless it is a source
   itself. A name that the file does not have, as `json_each`, and one that begins with `sqlite_` are
   `view_expression_not_admitted`.
4. The columns that the statement reads must be there, with a type that
   [the field can have](#emission-contract-values).
5. SQLite's backup API copies the file, as the transaction sees it, into a `:memory:` database.
   Where two source views reach a view that may choose rows, the attempt stores all its columns
   first, starting with the deepest such view. A source counts as reaching itself. Each step reads
   the previous snapshot and writes the next. The authorizer allows the names of step 1 and the
   private tables that hold these rows. The copy gives the shared columns their comparison
   affinities and collations after insertion, keeping the values unchanged.
6. One `SELECT` per source view reads the columns of the statement from that snapshot.
   In the final copy a table with untyped columns takes the source view's name. Here REAL -0.0
   becomes 0.0. Each source gives at most 1,048,576 rows (`source_row_limit_exceeded`).
   All copies use the original page count plus at most 128 MiB per copy. SQLite also
   [limits each value](../execution.md#sqlite-views) during the read, with
   `PIE-R3004` `view_resource_limit_exceeded` for either bound.
7. Each previous connection closes as the next one takes over. The final copy gets the settings of step 3 of the attempt but
   `mmap_size`, which memory does not have, and `ignore_check_constraints` in its place, the same limits and the authorizer of any other statement,
   under which the view is a table. Steps 4 to 6 of the attempt run there. SQLite runs no `CHECK`
   of the file in a copy, but it still reads each one, of any table, when it opens the copy. Where
   one calls a function of your program under the name of a SQLite function that takes another
   number of arguments, or that is an aggregate or a window function, the attempt ends with
   `PIE-R3003` `engine_call_failed:11`, though the file is sound.

The one read is needed for a right answer. SQLite chooses the rows for each reader. With an index on `lots(ok, n)`
whose two smallest `n` stand in the rows 3 and 4, SQLite 3.53.1 gives
the rows 1 and 2 of `create view v as select id, n, cents from lots limit 2` to a
check that tests `n` in its `WHERE`, and the rows 3 and 4 to `select id, n from v`: the check
says nothing of the rows that the statement reads.

S13b timed, through Python's `sqlite3` under CPython 3.13.13 with a warm
cache at a host load near 10, a file of 121.5 MiB with two `STRICT` tables
of 1,048,576 rows each and an index on each: an INNER JOIN on a declared
key, grouped, with `count` and `sum`, its two sources checked and its key
scanned, opened in 5.9 to 7.0 s in three rounds. A key scan alone took
0.04 s over an indexed key and 0.34 to 0.48 s over a key of one or two
unindexed fields.

The authorizer answers allow or `SQLITE_DENY`, never `SQLITE_IGNORE`, which
would read a column as NULL. It allows reads, in `main`, of the columns of
each source that the statement reads or that a checked key holds; reads of no column of a source (`count(*)`, `rowid`, or
a JOIN input that the statement reads only by its rowid alias, an `INTEGER
PRIMARY KEY`), whose database is `main` or, unqualified, None; reads of no
column of one of the statement's own
[relations](#queries-over-tables-and-queries), without a database; `SELECT`;
the functions `count`, `min`, `max`, `avg`, `sum`, `percentile_cont`, `row_number`, `rank`,
`dense_rank`, `percent_rank`, `cume_dist`, `ntile`, `lag`, `lead`,
`first_value`, `last_value`, `nth_value`, `typeof`, `abs`, `round`, `coalesce`, `nullif`, `trim`, `lower`, `upper`, `length`, `substr`,
`replace`, `instr`, `glob`, `string_agg`, `sign`, `date`,
`datetime`, `strftime`, `unixepoch` and `json_extract`, each under the lower-case name SQLite
reports to the authorizer; the PRAGMA statements of steps 3 and 4, with no
argument, a source's name or, for `index_xinfo`, the name of an index that
`index_list` listed for a source, until the statement runs;
and the transaction's `BEGIN`, `COMMIT` and `ROLLBACK`.

A [table walk](../language.md#recursive-relation-lets) reads every field
named in its `anchor` and `step`. Even at limit zero, selecting only
`depth` still requires access to each component of the edge destination.

The authorizer allows the compiler's recursive step only for a verified
statement that uses [`recursive union distinct` over source columns](../language.md#recursive-relation-lets)
or a walk over them with `as distances`.
It makes this decision separately for the query in step 5 and for each
violation count and optional sample in [`check()`](../execution.md#data-checks).
Where the `anchor`, or both ends of the `step`, are only the rowid alias of a source,
SQLite reports that source under the name of the recursion too, as a read of no
column in `main`. The authorizer allows that report for a source of the statement,
and no read of a column there: the statement reads each field under the rules above.
Another relation of the statement can count the rows of the recursion, as the SQL
of `as distances` does. SQLite reports that as a read of no column of the recursion,
without a database, and the authorizer allows it.
Permission ends with that statement and grants no additional access to
source tables, columns or views. Everything else is
denied, `ATTACH`, writes and any access through a view or trigger included,
where the name that SQLite gives of one is not that of such a relation, which
the statement reads in its place. While the attempt reads [a view](#views), the
authorizer allows other calls: the ones that this section names.

The additional scalar names come from the same fixed SQLite builtins
that the verified SQL renderer uses. `json_extract` only
[fails a `Float` result](#checked-float-results). Conditions, concatenation and
null-safe comparisons add no function names. A user-defined function,
an extension and a call through a view or trigger stay outside this
permission. The SQLite file route keeps its own connection.

The progress handler stops a running statement once the deadline passes or
`cancel()` was called; `cancel()` also calls `interrupt()` while the
connection is open, and the steps in Python check between batches of 4,096
rows. The end is `DEADLINE` (`PIE-R3001`) or `CANCELLED` (`PIE-R3009`).
SQLite looks for both only between the instructions of a statement. So one call over
long texts, such as `contains(a, b)` of two fields, runs to its end first, and
the compilation of [a view](../execution.md#sqlite-views) can run on for minutes.
The attempt waits for a lock that the caller's writer holds in steps of
0.1 s, SQLite's busy timeout, since SQLite's wait does not see an
interrupt; between two steps it looks at the deadline (`PIE-R3001`
`engine_call_failed:5`) and at `cancel()` (`PIE-R3009`). A failure inside the transaction closes a
cursor that still holds rows, which would keep an interrupt alive, and sends
`ROLLBACK` before the connection closes. An error that SQLite raises is
`PIE-R2004` before the first read and `PIE-R3003` after it, and is named by
its extended result code, `engine_call_failed:<n>`, never by
`sqlite_errorname`, which calls a `STRICT` type error (code 3091)
`unknown`; where the code is not enough, by its message: a `sum` or an `Int`
operation past signed 64 bits is `int_overflow` (code 1, `integer overflow`),
an `Int` divided by zero is `int_division_by_zero`
([the messages](#checked-int-results)), a `Decimal` that its check refuses is
[`decimal_overflow`](#decimal-values), and a `Float` result that its check
refuses is `float_overflow`, `float_underflow` or `float_division_by_zero`
([the messages](#checked-float-results)).
The message is never shown.

The outcome's `transaction` is `COMMIT_ACK` once the result is read and
`ROLLBACK_ACK` after a failure inside the transaction, and `cleanup` is
`CLOSED`. Since the whole result, or one read in batches up to its stop,
is read when the attempt opens, an early `close()` ends `STOPPED_EARLY`
with `COMMIT_ACK`.

Effects. `execute()` uses the wheel's own SQLite (`0.2.3` imported `sqlite3` for it).
A [view](#views) can require two in-memory copies at once while the attempt stores its rows.
An opening attempt reads the file and its `-wal` file and holds SQLite's
read lock until it closes the connection, at the latest at its deadline: in
WAL mode the caller's writers go on and the attempt keeps its snapshot; in
rollback-journal mode they fail with `database is locked` meanwhile. On a
WAL file SQLite writes the `-shm` file, its shared index, on every read: it
creates the `-wal` and `-shm` files when they are missing and leaves them,
and when no other connection has the file open it truncates and rebuilds
an existing `-shm` file (step 2 refuses one with another link, which would
be rewritten too). When a sort, a grouping, a `count_distinct` or an index that SQLite
makes for a JOIN, an `in` or a `references` [check](../execution.md#data-checks) outgrows
its memory, SQLite writes temporary files to the first
directory it can write of these: a temporary directory set for the whole process, where one
is, `SQLITE_TMPDIR`, `TMPDIR`, `/var/tmp`, `/usr/tmp`, `/tmp` and the
working directory; each is deleted as it is opened (S12 saw them under
`/var/tmp`). Where it can write to none, the attempt ends with `PIE-R3003`
`engine_call_failed:6410`. Pietto creates and writes no other file and starts no
thread.

Known limits. The types and sizes of the file and of the files beside it
are checked before it opens, so a file replaced or added between the check
and the open is not detected (a FIFO put there would block the attempt
beyond its deadline); the checks inside the transaction still read what was
opened. In a directory that cannot be written, a WAL file whose `-wal` and
`-shm` files are missing cannot be read (`PIE-R2004`
`engine_call_failed:1544`). Where a statement reads its result in batches, `max_rows` and
`max_bytes` bound the read too, plus one batch, so a large limit still lets the rows of a
JOIN's fan-out or of many operands stand in memory. For any other statement they bound
delivery, not the result read when the attempt opens. That has at most as many rows as the
source in its `from`, but it can take many times the bytes of the file where outputs repeat or
lengthen a text: 40 copies of a text of 10,000 characters in each of 10,000 rows took 7.6 GiB
of memory from a file of 97 MiB before delivery refused them. The unique keys are checked only as the plan keeps them.

For [`check()`](../execution.md#data-checks) steps 1 to 3 are the same, and step 4
checks the object, its indexes and columns, the integrity and the row limit of each
source of the rules before the first rule. The values are what the rules count, so
they do not end the attempt. Before each statement the attempt decodes the `Text`,
`Date`, `Timestamp` and `Instant` values of its sources, and for a rule that is a query it also
runs the scan of the values and the checks of the keys above; a refusal makes that rule
`UNPROVEN`. The statements then run in turn in the one read transaction, which
`COMMIT` ends. A sampled `Date`, `Timestamp`, `Instant` or `UUID` that is not in the forms above
comes as SQLite stores it. For these attempts alone the authorizer also admits the
function `char`, which the fixed statement of a `domain` rule calls.

## Qualification

On 2026-12-31 the integration host ran the [SQLite 3.53.2 cases](support-matrix-v1.md#receipts)
on Linux x86-64 under CPython 3.13.13. Both the shared library for SQL tests and
the development wheel built by the release recipe passed the full identity checks.
The result applies to those tests and that environment.

The [support matrix](support-matrix-v1.md#receipts) records the original
SQLite 3.53.1 cases and the native-wheel requalification separately.
Those results apply only to 3.53.1. The original Python implementation
ran SQLite tests on CPython 3.13.13 and 3.12.13. The wheels from 0.2.4
on require CPython 3.13 or later. The earlier 3.12 evidence applies to
the original implementation only.

Two kinds of tests run under the [qualified 3.13 job](../../.github/workflows/ci.yml)
on Linux x86-64, CPython 3.13.13, with the Arrow extra.

- [Native SQL tests](../../tests/test_sql_sqlite_native.py) run emitted
  SQL through Python's `sqlite3` on `:memory:` or test-owned files. The
  [fixture](../../tests/_pietto_sql_sqlite.py) checks the independently
  built SQLite shared library against the same release, source ID and
  compile options required of the wheel.
- [Execution tests](../../tests/test_execution_api_sqlite_file.py) check
  result values, types and failure modes on test-owned files through the
  installed Pietto wheel. Its [build identity](../../rust/crates/pietto-sql/src/sql/sqlite.rs)
  and [platform check](../../rust/crates/pietto-execution/src/execution/_sqlite.rs)
  are separate from the interpreter fixture. See
  [SQLite target validation](../development.md#sqlite-target-validation).

A skipped check provides no evidence. A saved PostgreSQL comparison
covers only its recorded SQL, parameters, rows and results. The first
campaign, R1, covered eligible project cases of the first tier under
D78.08, D78.10 and D78.11. The `avg` comparisons used inputs whose sum
did not depend on order. Cancellation in one other input was recorded
as a difference. See [replay scope](../phases/phase-78/route.md#b2-qualification-and-replay).

The second tier added two campaigns under the same conditions
(D78.14). R2 covers the new bytes of S14 and S15 that PostgreSQL
project emission also writes, and R3 those of S13 and of S13 with S14. A
window `count`, `min` or `max` of a `Float`, `count()` with no partition
or order key, which takes only the empty window's frame, and the `Int`
minimum written as one signed literal had no PostgreSQL project SQL at
the time. Their qualification rests on native tests alone (D78.15, D78.16).
The same applies to INNER and LEFT JOINs on a `Bool` key (D78.17).
A `row_number` entry compares only
results that do not depend on the order of peers. R2 ran once, on the
first batch's head before its rebase, and ended `PASS` with 13 entries and
no divergence (`tests/fixtures/sqlite/postgres_replay_r2.json`). R3 ran
once, on the second batch's head before its rebase, and ended `PASS` with
13 entries and no divergence
(`tests/fixtures/sqlite/postgres_replay_r3.json`). Neither ran on a
rebased tree: each saved result carries to a later tree only while its
[binding tests](../../tests/test_sql_sqlite_native.py) pass there, and a tree on
which one fails has no PostgreSQL reference for that entry until a new
campaign, which needs the owner. Beside the JOINs on a
`Bool` key, R3 does not verify `COLLATE NOCASE` key columns, which run
natively with their base cell's oracle; the route over a JOIN, which
writes no SQL byte of its own and has native cells only; a JOIN with query
arguments, which no cell binds; or arithmetic past the bounds over joined
rows, which emission refused then.

R1 and R3 recorded refusals for PostgreSQL Bool comparisons. The binding
tests now verify those statements compile and that the result labels
match. Only the original SQL bytes with their recorded arguments and
results have a saved PostgreSQL run in those files. The new SQLite forms
use independent native cells, including Unicode text, nullable branches,
repeated projections and a negative zero passed as a parameter.

## Usability

| Spelling | Canonical form | Works with | Errors | Discoverability |
| --- | --- | --- | --- | --- |
| `source orders: Order = sqlite.table("orders")` in an explicit-module module | As written; `pietto fmt` keeps it byte for byte | `check --project`; `emit-sql --project --dialect sqlite`; `compile_sql`, `compile_all_sql` | Not one non-empty string literal: `PIE-S2306` `Invalid source connector arguments for sqlite.table`. A legacy-flat project: `PIE-S2306` `Unknown source connector: sqlite.table`. Another dialect: `PIE-B1001` `source_family_mismatch`. An unsupported form: `PIE-B1003` with a detail and suggestion above | The source connectors of the language guide, this page, the capability page's SQLite section and the release notes |

## Shared-page hunks

These are historical edits from Phase78. Use [Status](#status) and
[Admission](#admission) for current limits.

The slice that lands a behavior applies its hunks to the shared pages at
integration, one page at a time, in the route's single-writer order.

- S07: `docs/language.md` and `docs/capabilities.md`, the sentences that a
  project's check refuses `sqlite.table` with `PIE-S2306`, which become that
  a project's check accepts it and that PostgreSQL, MySQL and DuckDB emission
  refuse it; the release-note fragment records the `check --project` change.
- S08: `docs/project-package.md`, `--dialect {postgres,mysql,duckdb,sqlite}`
  and the SQLite columns of the contract value and premise tables;
  `docs/spec/project-cli-json-v2.md`, `sqlite` as a `dialect` value;
  `docs/language.md`, `sqlite.table` among the project source connectors and
  a SQLite project section in place of S07's sentence;
  `docs/capabilities.md`, the project row of its SQLite section; `README.md`,
  project mode in its SQLite entry;
  `docs/spec/diagnostics.md`, the `PIE-S2306`, `PIE-B1001` and `PIE-B1003`
  rows naming the details above, at a time the lead schedules apart from
  Phase81's diagnostic review (P03, PL.58); and the CLI usage strings.
- S10: `docs/language.md`, the single-file aggregates, `having`, the `avg`
  rounding and the `Bool` literal written `1` or `0`;
  `docs/capabilities.md`, the SQLite table;
  `docs/spec/diagnostics.md`, the `PIE-B1004` row naming SQLite's
  `sum_range_proof_missing`.
- S11: `docs/execution.md` (the route's section, the support matrix row and
  the request checks), `README.md` (its SQLite entry), the sentences of
  `docs/language.md` and `docs/capabilities.md` that said Pietto runs no
  SQLite statement, and `docs/spec/diagnostics.md`, the `PIE-R1001`,
  `PIE-R1002`, `PIE-R1004`, `PIE-R1006`, `PIE-R2002`, `PIE-R2004`,
  `PIE-R2006`, `PIE-R2007`, `PIE-R3003` and `PIE-R3004` rows naming the
  route's details,
  at a time the lead schedules apart from Phase81's diagnostic review (P03,
  PL.58).
- S14: `docs/language.md`, range-proved `Int` arithmetic in its SQLite
  project section; `docs/capabilities.md`, the project bullet of its SQLite
  section; and `docs/spec/diagnostics.md`, the `PIE-B1004` row naming
  `int_arithmetic_range_proof_missing`, at a time the lead schedules apart
  from Phase81's diagnostic review (P03, PL.58).
- S15: `docs/language.md` and `docs/capabilities.md`, the windows of a
  SQLite project; `docs/spec/diagnostics.md`, the `PIE-B1003` row naming
  `window_not_admitted` and `window_sum_frame_not_admitted`
  and the `PIE-B1004` row naming a window `sum`, at a time the lead
  schedules apart from P03.

## Open items

This table records the decisions at the time of Phase78.

| Item | Owner | Latest point |
| --- | --- | --- |
| The second tier's *derived* rows, stated as inform as each slice lands them: the new details, rule letters and suggestions of [compile refusals](#compile-refusals); the SQL rules it adds, such as the aliases `s0` to `sN` in input order, `COLLATE BINARY` at each `ON` equality and the signed writing of a negative `Int` literal; the detail of a duplicate declared key; and how the bounded read of a statement that joins sources measures its batches | The lead | Each batch's rows before that batch's push, with a decision row |
| S15's *derived* rows, stated as inform: the two window details, their suggestions and the rule letters 5b and 5c; the inline `OVER` with its frame written out; `COLLATE BINARY` at each `Text` window partition or order key; the ranking result domain; the three ranking functions of the authorizer; the refusal of a `range` offset, as single-file PostgreSQL and MySQL emission refuse it, since RANGE offsets keep unresolved type and arithmetic requirements ([windows](../language.md#windows)) and project PostgreSQL emission admits one only over a single `Int` order key with a range proof for each threshold, checks SQLite would need with its own cells; the refusal of an `exclude` other than `exclude no others` by the measured time; and the default frame alone for `count()` with no partition or order key, by its scan order (D78.16) | The lead | Before the first batch's push, with a decision row |
| This page's *derived* rows, stated as inform: the `main` namespace, the `sqlite_` and dot refusals and `contract_relation_mismatch`; the `relation_rows` scan; the storage kinds and domain spellings (`UTF-8`, `BINARY`); the premise values and `premise_not_admitted`; the limits `columns` 2,000, `parameters` 32,766 and the depth 500; the SQL rules (`s0`, backticks, `?N`); the closed order of compile refusals with its new details and suggestions; the two new single-file reasons | The lead | Settled: not stated by S08's seal ([Phase78 audit](../phases/phase-78/completion-audit.md#not-verified)); stated to the owner as inform on 2026-11-17 at about 08:20Z, before the `0.2.2` release commit, and recorded by D78.13 in the [decision record](../decisions.md) |
