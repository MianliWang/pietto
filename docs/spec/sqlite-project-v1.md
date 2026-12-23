# Pietto SQLite Project Mode v1

## Status

Pietto 0.2.7 emits SQL for SQLite 3.53.1 from a schema 2 or 4 project.
See [admission](#admission) for project queries, [single files](#single-files)
for the smaller single-file language and [change reports](cli-json-v1.md#emit-change)
for SQL that Pietto never runs.

The alpha [`sqlite_file` route](#execution) executes compiled project
queries on one existing file. Install `pietto[arrow]==0.2.7`. Even a
query that reads only [literal rows](#literal-relations-and-projected-inputs)
needs a checked file. The route limits the file and its WAL to 128 MiB
together. Review the [file checks and side effects](#attempt) before use.

| Question | Scope in 0.2.7 |
| --- | --- |
| Which engine does the contract name? | SQLite `3.53.1`. A different release gives `PIE-B1003` `target_release_mismatch` at emission. |
| Which builds were measured? | The [support matrix](support-matrix-v1.md#targets-and-accepted-releases) gives the source ID and distinguishes the interpreter's SQLite for SQL tests from the wheel's SQLite for execution. Both have 46 compile options. Their `COMPILER` entries differ. |
| Where is execution qualified? | Linux x86-64, CPython 3.13.13, the wheel's exact SQLite build and `pyarrow==26.0.1`. Other interpreters have no execution qualification. |
| What does the route check? | `execute()` checks the Linux x86-64 target and the linked SQLite release, source ID and all compile options. A mismatch gives `RequestRejected` with `PIE-R2002` `engine_build_mismatch` before opening the requested file. It does not select the interpreter's `sqlite3`. |

The [qualification record](#qualification) gives the limits of the native
tests and saved PostgreSQL comparisons. A successful SQL emission does
not check a database file, establish the execution platform or qualify
a later SQLite build.

From the freeze release `0.2.3`, the emission side changes only as the
[compatibility policy](compatibility-policy-v1.md) allows: the `sqlite`
dialect value, the `sqlite.table` source, the contract target, the admitted
forms, those that open on native cells alone included, the compile
refusals with their details and order, and the SQL. The `sqlite_file`
route stays alpha, with `SQLiteFileInput`: a `0.2.x` release may change its
route limits, its `detail` words and session settings, add a qualified
build to SQLite's set of accepted releases, and add optional request
inputs; its route name, its existing request fields and their types, the
error classes and `PIE-R` codes of its refusals, `ResultBatch` and the
result contract stay ([execution](../execution.md)).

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
| Relational shape | A single input or the JOINs below can use `where`, `group by`, `having`, `order by`, `limit` and a final projection. Ungrouped rows without an aggregate can also use windows. An ungrouped, unaggregated query without windows can use `select distinct` on direct `Int`, `Text`, `Bool` or `Float` fields of its inputs. A single path of intermediate tables or local relations can rename direct fields and filter rows, also from a JOIN of the forms below (a [staged JOIN](#literal-relations-and-projected-inputs)). `where` and `select` can test [`any(...)`](#existence-tests) over a `sqlite.table` source. A selected integer window can be filtered as described below. No grouped window, set operation or table function. |
| JOINs | `inner`, `left`, `right` and `full join x on ...` read a source bound by `let x = source`, including a self-join. Each match compares a field of `x` to one from an earlier input of the same type (`Int`, `Text`, `Bool`, `Float`, `Date` or `Timestamp`). Use `==`, `!=`, `<`, `<=`, `>`, `>=` or `same_value(a, b)`. Combine tests with `and` or `or`. A relationship call is checked as the comparisons of its body, which the SQL writes. A `cross join x` has no `on` clause. Subsequent expressions can read fields of any input. Aggregates sensitive to repeated rows can fail `check` with `PIE-S2333`. See the [fan-out rules](../language.md#aggregates-and-grouping). A typed `values` relation can appear on either side. No asof JOIN, JOIN to a computed relation, relationship match without a call or other `on`. |
| Columns | Source fields are `Int`, `Text`, `Bool`, `Float`, `Bytes`, `Date`, `Timestamp` or `UUID`, each with its compiled nullability. Results follow the projection. |
| Binary fields | A `Bytes` field only supports direct projection, NULL tests and `==`, `!=` or `same_value` with another `Bytes` field. No parameter, grouping, ordering, DISTINCT, aggregate, JOIN match or window use. |
| UUIDs | A `UUID` field or parameter supports projection, NULL tests and `==`, `!=` or `same_value` with another UUID in `select` or `where`. No grouping, ordering, DISTINCT, aggregate, JOIN match or window use. |
| Expressions | In `select`, `where` and `having`: a field of the source, a literal, a query parameter, a comparison (`==`, `!=`, `<`, `<=`, `>`, `>=`) of two values of one type, inclusive chains (`lo <= x <= hi`) and nonempty `in` or `not in` lists of one type, where a `Text` literal beside a `Date` or `Timestamp` is the [civil value it spells](#civil-dates-and-timestamps), `and`, `or`, `not`, `is None` and `is not None`; in `having` and in the `select` of an aggregated relation also an admitted aggregate. In `select` and `where` also `Int` arithmetic with `+`, `-`, `*`, `/`, `%`, unary `-` and `abs(x)`, whose operands are `Int` fields of the source, `Int` literals and such arithmetic, when the bounds of every result lie inside signed 64 bits (rule 9b). `check` refuses arithmetic in `having` (PIE-S2327) and arithmetic over `group by` keys in the `select` of an aggregated relation that selects no aggregate (PIE-S2319); beside an aggregate, rule 11 refuses such arithmetic, and for `Int` rule 9 too. Arithmetic that reads an aggregate passes `check`, and rules 10 and 11 refuse it, for `Int` beside rule 9. Unary `+` accepts either numeric type, and unary `-` and `abs` accept `Float`. The calls `sign`, `Text` and `Float` take an `Int`. An `Int` divisor must exclude zero. In `select` and `where`, `+`, `-`, `*` and `/` also take two `Float` values, a parameter or a call among them, and their SQL [checks the result](#checked-float-results). `Float(n)` converts an `Int` for them. No binary arithmetic on `Int` parameters or on aggregates, and no `Float` `%`. In `select` and `where` also [`any(...)`](#existence-tests) over a `sqlite.table` source. A `None` literal can stand for one bound, some but not all list options or a typed branch or argument. |
| Conditional and scalar expressions | In an ungrouped `select` or `where`, a conditional, `coalesce`, `nullif` or `same_value` over a single type; `same_value` also compares two `Date`, `Timestamp`, `UUID` or `Bytes` fields. Text operations are `lower`, `upper`, `trim`, `len`, `substr`, `replace`, `concat`, `contains`, `starts_with`, `ends_with`, bounded `lpad` and literal `like` or `not like`. The compiler keeps the [language rules](../language.md#expressions) for arguments, including literal indices of `substr`. For calendar operations see [civil dates and timestamps](#civil-dates-and-timestamps). Other scalar calls are limited to the numeric forms above. |
| Aggregates | `count()` and `count(x)`; `count_distinct(x)` of one `Int`, `Text`, `Bool` or `Float` field; `min(x)` and `max(x)` of an `Int`, `Float`, `Date` or `Timestamp` field; `avg(x)` of an `Int` field or of admitted `Int` arithmetic (S14); `sum(x)` of the same with the proof described below (rule 35); and `avg(x)` and `sum(x)` of a `Float` field or of `+`, `-` and `*` of `Float` fields and `Float` literals, whose SQL [checks the result](#checked-float-results). `count`, `min` and `max` also accept range-proved `Int` row arithmetic and such `Float` row arithmetic. See below for multi-field `count_distinct`, `median`, `quantile`, `first`, `last`, filtered counts and integer sums, group `any` and `all` and ordered `string_agg`. `check` refuses `abs` in an aggregate argument (PIE-S2315). |
| Windows | Each window occupies one result field, over one source or the JOINs above. A window's argument fields must be `Int`, `Text`, `Bool` or `Float`; its partition and order keys can also be `Date` or `Timestamp` fields. The ranking and distribution functions are `row_number()`, `rank()`, `dense_rank()`, `percent_rank()`, `cume_dist()` and `ntile(n)`. The value functions are `lag(x)`, `lead(x)`, `first_value(x)`, `last_value(x)` and `nth_value(x, n)` over a direct field. For `lag` and `lead` an optional offset may be followed by a literal default. The offset is a nonnegative Int literal, the bucket count and position positive Int literals. The aggregate forms are `count()`, which with no partition or order key takes only the default frame, `range` from `unbounded preceding` to `current row`, where every row is a peer, since another frame counts rows in the order SQLite scans them (D78.16); `count(x)` of any supported field, `min(x)` and `max(x)` of a numeric field, and `avg(x)` of an `Int` or `Float` field, `sum(x)` of a `Float` field or `sum(x)` of an `Int` field with a proof under rule 35, in a frame that starts at `unbounded preceding` and ends at `current row` or `unbounded following`, the omitted frame included. A finite `rows` frame can also sum bounded integers under the proof below. Inline and named windows admit field keys and range-proved integer arithmetic as partition and order keys. A frame is `rows`, `range` or `groups`, with no `exclude` other than `exclude no others`, which excludes nothing and is left out, and, in `range`, no offset. A selected window can supply an `order by` key. Computed value arguments remain outside the tier. |
| Grouping and order | A `group by` key is a direct `Int`, `Text`, `Bool`, `Float`, `Date` or `Timestamp` field. In an aggregated relation a result field is a `group by` key, an admitted aggregate, a literal or a query parameter, and an `order by` key is a selected `group by` key or aggregate; elsewhere an `order by` key is an input field other than `Bytes` or `UUID`, a selected window result or a simple `Int` key as described below. With DISTINCT the field must appear in the selected row. A `limit` is an `Int` literal or parameter from 0 to 9223372036854775807. |
| Parameters | Query headers admit required or optional `Int`, `Text`, `Bool`, `Float`, `Date`, `Timestamp` and `UUID` parameters. Read them in `select`, `where` or an `any(...)`; an `on` takes none, as it takes no literal, so test the value in `where`. A `having` can also read any of these except `UUID`. An `Int` can bound a `qualify` comparison and give a `limit`, a window frame offset or a window count. See [UUID byte order](#uuid-byte-order) for binding. |
| Literal policy | `preserve` only. |
| Entry points | `pietto check --project`; `pietto emit-sql --project ... --dialect sqlite`, with or without `--all`; `compile_sql` and `compile_all_sql` with `dialect="sqlite"`; `compile_query` with `dialect="sqlite"`, and `execute` on the `sqlite_file` route ([execution](#execution)), from `0.2.5` for a query of a package-root project too, whose `export_bundle` refuses it with `bundle_dialect_not_admitted` as every SQLite query. |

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

DISTINCT compares all visible fields after filtering. Repeated NULLs in
the same position compare alike for this purpose. `count_distinct(x)`
ignores NULL. A missing bound or list option follows
[the language's three-valued comparisons](../language.md#expressions).
For example, `id not in (1, None)` is never true. In a single file a `None`
option still produces the warning PIE-S2107.

`having` reads selected keys and aggregates by output name. It also
admits literals and parameters. `check` refuses a direct field read
(`PIE-S2325`), a direct aggregate call (`PIE-S2308`), `not` or a NULL
test (`PIE-S2327`), and a `having` without `group by` (`PIE-S2323`).

[Compile refusals](#compile-refusals) include these limits.

- Inputs exclude Decimal, Json, enums and nested fields. Use bare table
  names. Attached databases and schema-qualified names are unsupported.
- Queries exclude `any(...)` over a table, query or literal relation, an
  `any(...)` in a `let`, in a `where` before a later JOIN or in a table or
  query that the selected relation reads, joins to computed relations, reads
  of a query that groups, deduplicates, orders, limits or windows,
  relationship matches and single-match obligations.
- `Int` arithmetic cannot read a parameter and requires range proofs.
  `Float` arithmetic takes two `Float` values and has no `%`. `stddev`,
  `variance`, the `median` and `quantile` of a `Float`, regular expressions
  and dynamic `like` patterns are also excluded.
- Windows exclude compound `qualify` predicates, grouped windows, moving
  averages, moving `Float` sums and moving `Int` sums without a finite frame
  proof.
- Use `--literal-policy preserve`. The [route](#request) excludes query
  bundles, saved results, relay, jobs and R2 recovery.

### Filtering a selected window

Use one comparison of a selected integer window result with an integer
literal or parameter. For example, `qualify pos <= cap` keeps the first
`cap` rows of each partition if `pos` is a row number. SQLite first
applies `where` and evaluates the windows in a derived SELECT. An outer
WHERE reads the result by its internal column position. The outer SELECT
restores the authored labels. It applies ORDER BY and LIMIT after the
comparison. Each ordering key must identify one selected window or one
unambiguous direct output field.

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
A DISTINCT, ordering, limit, grouping or window on an intermediate
relation prevents this simplification. A source that only an
[`any(...)`](#existence-tests) of the selected relation reads is no step
of the path.

The path may start at a JOIN of `sqlite.table` sources whose query only
filters rows and selects their fields, possibly renamed: a staged JOIN, the
remedy that `check` suggests for a group generator over JOIN rows
(PIE-S2334). The selected relation then reads the JOIN's inputs, and its
`where` follows the JOIN's in one conjunction. For example, a query that
joins `lineitem` with `orders`, keeps late lines and selects
`prio = o.o_orderpriority`, read by a query that groups it with
`sum(1 for r in group if r.prio == "1-URGENT")`, gives one SELECT with the
JOIN, both filters and `COUNT(CASE WHEN ... THEN 1 END)`. A staged query that
groups, deduplicates, orders, limits or computes a column stays refused
(`query_shape_not_admitted`).

### Existence tests

`any(predicate for x in s)`, where `s` is a `sqlite.table` source, is
`EXISTS (SELECT 1 FROM ... AS sN WHERE predicate)`, and `not any(...)` is
`NOT EXISTS (...)`. The predicate can read `x`, the statement's inputs,
literals and an `any(...)` nested in it, with the expressions of this table;
a test of `x` alone, such as `x.l_commitdate < x.l_receiptdate`, filters the
rows that the test reads. A test can stand in `where` and, as a non-null
`Bool`, in the `select` of a relation without grouping, also over JOINs
and over a [path](#literal-relations-and-projected-inputs) of tables and
queries that only rename and filter.
Like any comparison, a row whose predicate is unknown does not count, so
`any(r.k == t.n for r in u)` is false where `t.n` is NULL. An `any(...)` over a table,
query or literal relation stays refused
(`query_shape_not_admitted`, with `source_count_not_admitted`
at that `any(...)` when that table or query reads a source that the FROM does
not read). So does an `any(...)` in a `let`, or in a table or
query that the selected relation reads (`query_shape_not_admitted`,
and `expression_not_admitted` at the `any(...)`), and a
`where any(...)` before a later JOIN (`join_condition_not_admitted`); test it
in a `where` after the JOINs.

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

Read a field or parameter, test for NULL, compare like types, order by a
field, group by one, use one as a window's partition or order key, a JOIN
key or an order key of `first` and `last`, and take its `min`, `max`,
`count`, `first` or `last`. Fixed widths and explicit `COLLATE BINARY`
preserve chronological ordering, `MIN(x COLLATE BINARY)` and
`MAX(x COLLATE BINARY)` included. A `Text` literal beside a `Date` or
`Timestamp`, in a comparison, a chain or an `in` list, must spell one value
of that type as a [top-level constant](../language.md#top-level-constants)
does, and the SQL writes that value in the stored values' width:
`"2024-01-31 08:30:00"` is `'2024-01-31 08:30:00.000000'` and
`"2024-02-29 23:59:59.5"` is `'2024-02-29 23:59:59.500000'`. Another `Text`,
such as `"2024-13-01"` or `"2024-02-29T00:00:00"`, is
`expression_not_admitted`. A `select distinct` that shows either
type is `query_shape_not_admitted`. Extract `year`, `month` and `day` from
either type, or `date_of`, `hour` and `minute` from a timestamp; the other calendar calls
of the [language](../language.md#expressions), `add_months`, `date_trunc` and
`months_between` among them, are `expression_not_admitted`, and an `order by` key of one is
`order_key_not_admitted`. The SQL reads fixed character positions
with `SUBSTR` and casts numeric parts to integers. This preserves the day of
`2024-02-29 23:59:59.999999` without rounding to the nearest millisecond.
An invalid value anywhere in a checked source fails the scan, even if a
filter would remove its row. See the [example](../../examples/README.md#sqlite).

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
gives zero for a filtered count or filtered integer sum. For an empty group,
`any` is false and `all` is true. An ordered `string_agg` takes a direct
Text field, a literal separator without NUL (the empty string is allowed)
and one or more direct order keys. The call keeps the written directions
and ties. Add a unique final key for a reproducible order. It skips NULL
values and returns NULL if none remain.

A multi-field `count_distinct` must be the sole result of a global
aggregate without ordering. A derived SELECT excludes any tuple with
a missing field, then applies DISTINCT to the individual values with
BINARY comparison. The outer COUNT returns zero for no rows.

For a direct integer field `x`, `median(x)` and `quantile(x, q)` use
`PERCENTILE_CONT(CAST(x AS REAL), q)`. The fraction is a Float literal
in [0, 1], with 0.5 for a median. NULLs drop out before interpolation.
An empty sample gives NULL.

For `first` and `last`, use a direct field of a physical source and
an order whose fields together with the grouping fields cover a declared
non-null unique key. The file reader checks each such key before running
the query. A derived table ranks rows per group with `ROW_NUMBER`.
`last` reverses every key direction. Only rank one contributes to
`MAX(CASE WHEN ... THEN x END)`, so a NULL there stays NULL.
These calls require a selected result, no HAVING and no ordering by
aggregate results.

Rule 35 applies to each sum, including a filtered integer sum or an
admitted window sum. An input range on one side of zero suffices.
A direct field also has one sign per group or partition when it is itself
a key, or a required filter comparison with zero proves that sign.
A comparison in one arm of an `or` alone gives no such proof.

For moving `sum` over a finite `rows` frame, both bounds on the input
times the frame width plus one extra row must fit a signed 64-bit
integer. The extra row covers accumulation before eviction. Peer counts
in `range` or `groups` give no such bound.

A single source without JOINs can instead bound all partial sums. Multiply
the sizes of the non-null Int and Bool domains in a declared unique key.
For example, a unique integer ID between 1 and 10 limits the input to
ten rows. With amounts from −100 through 100 every partial sum is between
−1000 and 1000 in any scan order. When admission depends on this proof,
the file route checks each key that supplies a sufficient bound in
declaration order before executing the statement. This proof imposes
no check on unrelated keys.
A nullable key gives no such bound. Execution limits supply no evidence
for SQL that may run separately.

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

If an operand is an operation itself, `(l IS NULL) + (r IS NULL)` stands
before the test. It runs the checks of `l` and `r` once each, and the text
after it repeats both operands without their checks.

A check runs only where SQLite runs its operation:

- `x if test else y` runs the branch that it takes. `and` and `or` do not
  run a right operand when the left one decides the result, and a range
  `lo <= v <= hi` does not run `hi` when `v` is below `lo`. So
  `1.0 / x if x != 0.0 else 0.0` never fails with a zero divisor, and neither
  does `x != 0.0 and 1.0 / x > 0.5` or `0.5 <= x <= 1.0 / x` as a value or in
  a test. For its value SQLite runs both operands of an `AND` or `OR` and both
  bounds of a `BETWEEN`. Where `r` or `hi` holds an operation, the SQL is
  therefore `CASE WHEN l = 0 THEN 0 ELSE l AND r END`,
  `CASE WHEN l <> 0 THEN 1 ELSE l OR r END` or
  `CASE v BETWEEN lo AND NULL WHEN 0 THEN 0 ELSE v BETWEEN lo AND hi END`, with
  `l`, `v` and `lo` plain in the repeat. A range to NULL is 0 below `lo` and
  NULL elsewhere.
- The parts that `and` joins at the top of a `where`, or of the test of an
  `any(...)` over a source, have no fixed order. A range there is two parts,
  one for each bound. With an index SQLite can test `1.0 / x > 0.5` before `ok`
  in `where ok and 1.0 / x > 0.5`, and then a row fails that `ok` would drop.
  A part that reads no column, as `1.0 / p > 0.5`, or none that varies, as
  `y / p > 0.5` beside `y == 0.0`, can fail before any row is read. Only a test
  inside the part guards it: `where (1.0 / x > 0.5 if ok else False)`.
- A value in `select` fails only for a row that `where` keeps. A `sum` or
  `avg` is checked when its value is read, so SQLite returns the other groups
  where `having` drops the one that overflows by another test. PostgreSQL
  fails there.
- SQLite 3.53.1 does not run an operand that holds `any(...)` if the other
  operand of a comparison is NULL, or if the right operand of an `and` or `or`
  decides the result. The result is then that NULL or that decision, even
  where a check in the operand would fail. PostgreSQL and SQLite 3.46.1 fail
  there. The operands of `+`, `-`, `*` and `/` always run.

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

## Single files

The same direct-field DISTINCT, inclusive chains, membership lists and
single-field `count_distinct` apply to single-file SQLite queries over
one typed SQLite source. They keep the single-file BINARY premise.
Single files also admit filtered counts, group tests and ordered `string_agg`.
They use a literal suffix for `ends_with` and compare the full byte strings.
JOINs, arithmetic, `sum` and the `avg` of a `Float` follow the
[SQLite single-file rules](../language.md#sqlite-single-files). A file has no
`int_range`, so its SQL checks each `Int` operation and the `Int` `sum` at
run time, where project SQL needs a range proof. Its `Float` results carry
the [checks](#checked-float-results) of project SQL.
They exclude `lpad`, `like` and `not like` on text columns and require
literal text inputs for `len` and `substr` and a literal search term for
`replace`. The single-file database premises allow embedded NUL in a
column, which changes the results of those three functions.
See [SQLite single files](../language.md#sqlite-single-files).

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
`BINARY` collation among them, and writes no `COLLATE`.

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
| `target` | `{"family": "sqlite", "release": "3.53.1"}`. The family must equal `--dialect`, or the command fails with `emission_contract_schema`; another release is BLOCKED with `PIE-B1003` `target_release_mismatch`. The release names the reviewed library; it is not the qualified build, which its source id and compile options identify with it (D78.03), and a contract cannot name a build. |
| `sources[].relation` | *Derived:* `{"namespace": "main", "name": NAME}`, where `NAME` is the `sqlite.table` string. Another namespace, or a name that holds a dot or NUL or starts with `sqlite_` in any ASCII case, is BLOCKED with `PIE-B1001` `source_identifier_unrepresentable` (SQLite reserves `sqlite_` names, so no `STRICT` user table has one); a name other than the connector's string with `PIE-B1001` `contract_relation_mismatch`. |
| `sources[].scan` | *Derived:* `"relation_rows"`, as on PostgreSQL and MySQL. Another value fails with `emission_contract_schema` at `sources/N/scan`. |
| `sources[].fields[].column` | The column of the table that the source field reads. A `column` equal to an earlier one of the same source fails with `emission_contract_schema`, as on DuckDB. SQLite matches names without ASCII case, so a `column` equal to an earlier one only under ASCII case folding (`A` to `Z` against `a` to `z`; other letters stay distinct, as in SQLite), or one that holds NUL, is BLOCKED with `PIE-B1001` `column_identifier_unrepresentable`. Every shape field is described once, in shape order, as on the other targets (`contract_fields_mismatch`). |

Each source field's `representation` (*derived*):

| Logical type | `storage` | Column it names | `domain` |
| --- | --- | --- | --- |
| `Int` | `sqlite_integer` | a `STRICT` table column declared `INTEGER` or `INT` | `int_range`, with string `min` and `max` inside signed 64 bits |
| `Bool` | `sqlite_bool01` | a `STRICT` table column declared `INTEGER` or `INT` that holds 0, 1 or NULL | `bool01` |
| `Text` | `sqlite_text` | a `STRICT` table column declared `TEXT` | `text`, with `max_characters`, `encoding` `UTF-8`, `collation` `BINARY` and `padding` `NO PAD` |
| `Float` | `sqlite_real` | a `STRICT` table column declared `REAL` | `finite_float`, with `format` `binary64` |
| `Date` | `sqlite_date_text` | a `STRICT` table column declared `TEXT` | `{"kind":"date"}` |
| `Timestamp` | `sqlite_timestamp_text_us` | a `STRICT` table column declared `TEXT` | `{"kind":"timestamp"}` |
| `Bytes` | `sqlite_blob` | a `STRICT` table column declared `BLOB` | `{"kind":"bytes"}` |
| `UUID` | `sqlite_uuid_blob` | a `STRICT` table column declared `BLOB` holding 16 bytes per non-NULL value | `{"kind":"uuid","encoding":"standard_bytes"}` |

The storage objects have only their `kind`. `nullable` is `false` for a
non-null field and `true` for an optional one. A `nullable` that does not fit
the field is BLOCKED with `PIE-B1002` `contract_nullability_mismatch`, and a storage
or domain that does not fit its logical type with `PIE-B1002`
`contract_storage_mismatch`, the details the other targets use. The
`Text` collation `BINARY` names the comparison that the SQL writes
explicitly (see [SQL](#sql)), not the column's declared collation, which
SQLite does not report and the SQL overrides. An `ANY` column has no storage
kind. Binary data stays in BLOB storage. Equality compares every byte.
Empty bytes and SQL NULL are different values.

The `int_range` of an `Int` field is the range evidence of the project
`avg(Int)` rule of the [language guide](../language.md#aggregates-and-grouping),
so `avg_range_proof_missing` does not arise on SQLite in this tier,
and it is the evidence that admits `sum` (rule 35) and arithmetic (rule 9b).

Premises (*derived*):

| Key | Scope | SQLite value | Needed |
| --- | --- | --- | --- |
| `row_domain_matches` | source | `true` | always; otherwise `PIE-B1001`. Execution checks it ([execution](#execution)). |
| `read_only_object` | source | `true` | always; otherwise `PIE-B1001` |
| `client_encoding` | statement | `"UTF-8"`: the database encoding, as `PRAGMA encoding` names it | always |
| `operator_environment` | statement | `"builtin_only"` | when the SQL computes more than the selected columns: a JOIN, a `where`, `group by`, aggregate, window, `having`, `order by`, `limit`, or a literal, parameter, comparison, conditional, scalar call or arithmetic in `select` |
| `parameter_protocol` | statement | `"sqlite_prepared"` | when the statement reads a parameter |
| `resource_limits` | statement | as today | optional |

A needed premise that is missing is BLOCKED with `PIE-B1004`, and one with
another value with `PIE-B1005`, as today. The field premises (`value_domain`,
`encoding`, `collation`, `padding`, `comparison_prefix_bytes`) stay optional
and must agree with the field's domain. `identifier_case`,
`session_sql_mode` and `session_time_zone` are BLOCKED on a SQLite contract
with `PIE-B1003` `premise_not_admitted`, once, at the first such
declaration: SQLite matches every identifier, quoted or not, without ASCII
case and no setting changes that, the SQL names no stage of its own beyond
the aliases `s0`, `s1`, ... (see [SQL](#sql)), and it reads no session mode
or time zone.

The SQLite limits are Pietto's, inside the measured build's compile options.
`sql_bytes` 8 MiB, `artifact_bytes` 16 MiB and `nodes` 32,768 are as on the
other targets. `columns` is 2,000 and `parameters` 32,766 (*derived*), the
build's `MAX_COLUMN` and `MAX_VARIABLE_NUMBER`. An expression of the SQL AST
nests at most 500 levels deep (*derived*), half the build's
`MAX_EXPR_DEPTH=1000`, a margin for the nodes that SQLite adds, such as
`COLLATE`. SQLite adds the condition of each JOIN, and each part of a HAVING
without an aggregate, to the WHERE. That one condition nests at most 980
levels (*derived*), and a statement past it is BLOCKED with `PIE-B1007`
`generated_structure_limit_exceeded`. A statement joins at most 64 inputs, the
build's limit of tables in one join. `resource_limits` may only lower the first
five.

## SQL

S08, S10, S14 and S15 own the exact bytes and their goldens, and S13a the
JOIN bytes, pinned in the emission tests; any form they write satisfies
these rules (AD78.03: the adapter has its own SQL AST, renderer and artifact
verifier, and consumes `ProjectSQLPlan`).

- One `SELECT` statement with no `WITH`, subquery other than an `EXISTS` of
  an `any(...)` and the derived SELECTs below, or second statement, its
  clauses in the order `SELECT` (optionally `SELECT DISTINCT`), `FROM`, `WHERE`, `GROUP BY`, `HAVING`,
  `ORDER BY`, `LIMIT`, on one line, separated by single spaces, with no final
  semicolon. An operand that is itself a comparison, range, membership test, arithmetic other than
  `abs`, `and`, `or`, `not` or null test is in parentheses.
- Every identifier is quoted in backticks, a backtick inside doubled: SQLite
  reads a double-quoted name that names no column as text, a backticked one
  never.
- The first `FROM` item is `` `main`.`<table>` AS `s0` ``. Each JOIN, in
  input order, adds `` <kind> JOIN `main`.`<table>` AS `sN` ``, with N counting
  the inputs from 0 so each input of a self-join has its own alias.
  For INNER, LEFT, RIGHT and FULL, `ON` introduces `=` or
  `IS NOT DISTINCT FROM` predicates joined with `AND`. CROSS has no
  predicate. Every column is written `` `sN`.`<column>` `` with its input's
  alias. A qualified name never reads an output alias or a `WITH` name, so
  a label or a table named like a column cannot change what the SQL reads.
  SQLite accepts one alias given twice and refuses only a column read
  through it, as ambiguous, so the aliases differ because this rule makes
  them differ, not because SQLite checks.
- Each `any(...)` reads its source in
  `` EXISTS (SELECT 1 FROM `main`.`<table>` AS `sN` WHERE <predicate>) ``,
  numbered after the FROM and JOIN inputs in the plan's order of these
  reads, also when it reads the statement's own table; only its predicate,
  and an `EXISTS` nested in it, reads `sN`. `not any(...)` writes
  `NOT EXISTS (...)`.
- Each result field is written `` <expression> AS `<label>` ``, in result
  order. A DISTINCT projection of a `Text` field writes `COLLATE BINARY`
  before `AS` so that `"A"` and `"a"` remain different even if the column
  uses `NOCASE`.
- Inclusive chains use `x BETWEEN lo AND hi`. One that is a value or a part of a
  larger test, and whose `hi` holds a `Float` operation, uses the `CASE` of
  [checked `Float` results](#checked-float-results). Membership uses `x IN (...)` or
  `x NOT IN (...)`, preserving the order and repetitions of the options.
  For a `Text` test, `COLLATE BINARY` follows `x`. A missing bound or option
  is `NULL`. Parameters are numbered by their first SQL use, including when
  the middle operand of a chain is a parameter.
- A conditional writes `CASE WHEN condition THEN x ELSE y END`, with
  parameter numbers assigned in that order. A missing condition takes
  the ELSE branch. `COALESCE` chooses the first non-NULL argument.
  `NULLIF` returns NULL for equal operands. `same_value` writes
  `IS NOT DISTINCT FROM`, which also matches two NULLs and yields a
  non-null Bool. When its operands are text, the first argument of
  `NULLIF` or `same_value` carries `COLLATE BINARY`.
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
- Each `Text`, `Date` and `Timestamp` comparison writes `COLLATE BINARY`
  after its left operand, and each such `GROUP BY` key, `ORDER BY` key,
  window partition or order key, `count_distinct` argument and `min` or
  `max` argument after itself, as in
  `` COUNT(DISTINCT `s0`.`name` COLLATE BINARY) ``, so a `COLLATE NOCASE`
  column still compares by its bytes (PL.47). `min` and
  `max` of a `Text`, which `check` refuses on every target, never reach the
  SQL.
- In a simple one-source query without grouping, windows, DISTINCT or a
  scalar `let`, a final key can negate a selected `Int` field or apply
  `+`, `-` or `*` with a nonnegative `Int` literal on the right.
  Rule 9b must prove the result in range. A unique alias for such a
  selected calculation, as in `select id, fee = amount + 1` followed
  by `order by fee`, orders by its output position.
- Each ascending key ends with `ASC NULLS LAST` and each descending one with
  `DESC NULLS FIRST`, a window's order keys included, the NULL place that
  the PostgreSQL emitter keeps (D78.02).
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
  [check](#checked-float-results). A
  statement with a window has no `GROUP BY`, `HAVING` or aggregate.
- `count()` is `COUNT(*)`, `count(x)` is `COUNT(x)`, `count_distinct(x)` is
  `COUNT(DISTINCT x)`, `min` and `max` are `MIN(x)` and `MAX(x)`, `avg(x)` is
  `AVG(CAST(x AS REAL))`, by the language's rule that an `Int` is cast to the
  target's binary64 before it is averaged, and `sum(x)` is `SUM(x)`. A `sum`
  or `avg` of a `Float` is `SUM(x)` or `AVG(x)` in its
  [check](#checked-float-results), with `COUNT(x)`. The argument
  of `count`, `min`, `max`, `avg` or `sum` may be arithmetic, as in `` SUM(`s0`.`a` * `s0`.`b`) ``.
- `sign(n)` uses the qualified build's `SIGN(n)`. Explicit `Int` conversions
  use `CAST(n AS REAL)` or `CAST(n AS TEXT)`. Unary `+` retains the operand,
  including a negative zero. On `Float`, negation uses `-1.0 * x` and
  `abs(x)` uses `ABS(x) + 0.0` so that `-(0.0)` is negative zero and
  `abs(-0.0)` is positive zero. Two maximal finite `Float` values yielded
  infinity for both native `sum` and `avg`, so those aggregates and `+`, `-`,
  `*` and `/` on `Float` are written inside
  [checks](#checked-float-results).
- On `Int`, division truncates toward zero and remainder follows the
  dividend's sign. The divisor range must exclude zero. Division of
  the minimum integer by −1 fails rule 9b, while its remainder is zero.
  The operators `+`, `-`, `*`, `/` and `%` are written between their operands, `abs(x)` as
  `ABS(x)`, and a unary `-` right before its operand, so a unary `-` before
  an `Int` literal is one signed literal: `-9223372036854775808` is the
  `INTEGER` minimum, while `0 - 9223372036854775808` reads as a `REAL`, so
  9223372036854775808 is refused anywhere but there (rule 9). A unary `-`
  before another one is written `-(-x)`, never `--`, which starts a comment.
- `HAVING` follows `GROUP BY` and holds only a `group by` key's column, an
  aggregate, a literal, a parameter, comparisons, `AND` and `OR`; a key or
  aggregate read by its output name is written as that key or aggregate,
  never as the name, which SQLite would read there as the output or as a
  column of that name.
- A `Bool` literal is written `1` or `0`: SQLite reads `TRUE` and `FALSE` as
  a column or result alias of that name when one exists, and the table may
  have columns that the contract does not name. Other literals are written
  as single files write them: an unsigned `Int`, an unsigned finite `Float`
  and a single-quoted `Text` with each quote doubled; a `Text` literal beside
  a `Date` or `Timestamp` is the value it spells, in the stored width
  (`'2024-02-29'`, `'2024-02-29 12:00:00.500000'`). A `Text` literal that
  holds NUL is refused (rule 9). No literal is a `GROUP BY` or `ORDER BY`
  key, where SQLite reads a number as a result position.
- Each parameter has one number, from 1 in the order of its first read in the
  SQL (`SELECT`, then `WHERE`, then `HAVING`), and each read is written `?N`
  with it.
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
domain unless a non-NULL default can supply another value. Any other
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
a FULL JOIN, including fields declared non-null. An aggregate column
names its `aggregate`; a window column names its `window`; and any other
column names its select `expression`.

## Differences from PostgreSQL and MySQL

The facts are observations of S05, at Gate 0 on the measured build under
CPython 3.13.13 and 3.12.13 with identical results, unless a row says
*inferred* or names another source. Each row states what this tier does
about it.

| Difference | Fact on the measured build | Handling |
| --- | --- | --- |
| Type affinity | A table that is not `STRICT` converts values by column affinity (*inferred* from SQLite's documentation; S05 measured `STRICT` tables only); a `STRICT` `ANY` column takes any value | The contract requires a `STRICT` column of the declared type. `BLOB` stores `Bytes` or a 16-byte `UUID`. `TEXT` stores `Text` or canonical civil dates and timestamps. `ANY` has no representation. Execution checks the declaration and each stored value. |
| `Int` overflow outside `sum` | `9223372036854775807 + 1` gives a `REAL`; `abs(-9223372036854775808)` fails with `integer overflow`. S14's native cells saw a `+`, a binary or unary `-` and a `*` whose result leaves signed 64 bits give the `REAL` of the binary64 operation, without an error, `abs` of the minimum fail with `integer overflow`, and a `sum` of such a value give a `REAL` too, while each result at the bounds is the exact `INTEGER` | `Int` arithmetic only with a range proof (rule 9b): each field read contributes its contract `int_range`, each read on its own, and each literal its value, each operation's bounds follow from its operands', and the bounds of every result, an aggregate's argument row by row included, must lie inside signed 64 bits, so `abs` of bounds that hold the minimum is refused too. `check` bounds a single file's literals to signed 64 bits (`PIE-S2364`); in a project, rule 9 refuses 9223372036854775808 anywhere but right after a unary `-`. The `sqlite_file` route holds each value to its `int_range` before the statement runs ([execution](#execution)) |
| `sum` overflow | `sum()` fails with `integer overflow` (`SQLITE_ERROR`, code 1) as soon as a partial sum leaves signed 64 bits, even when the result is inside them, so the scan order decides: `[MAX, 1, -1]` fails and the reverse gives `MAX`, and an index on the column changes the plan and so the result. Over values of one sign it failed exactly when the result left signed 64 bits, in all 5,334 random cases; over mixed signs 470 of 2,666 failed with the result inside; no wrong value was returned | Rule 35 requires a [proof for every partial sum](#aggregate-inputs-and-integer-sums). A group with inputs of one sign overflows only when its final sum does. A bounded group may admit both signs. Without proof the project reports `PIE-B1004` `sum_range_proof_missing`. A single file adds the high and the low 32 bits apart, so it fails only for a sum outside signed 64 bits ([SQLite single files](../language.md#sqlite-single-files)). A `limit` can leave an overflowing group unevaluated. |
| Window `sum` | A window `sum` fails with `integer overflow` too when a partial sum leaves signed 64 bits. S15's native control: over `-606`, `0`, `-9223372036854775806`, a frame from `1 FOLLOWING` to `3 FOLLOWING` failed although every frame's sum fits | Rule 5c admits a growing frame from `UNBOUNDED PRECEDING` to `CURRENT ROW` or `UNBOUNDED FOLLOWING`, subject to rule 35. A moving `ROWS` frame needs a [bound on its width plus one row](#aggregate-inputs-and-integer-sums), even for inputs of one sign. `RANGE` and `GROUPS` give no such bound on peer counts. |
| Window `EXCLUDE` | SQLite computes a frame with `EXCLUDE` row by row. S15 measured, through Python's `sqlite3` under CPython 3.13.13 with a warm cache, over a 92 MiB table of 1,048,576 rows: `COUNT(*)` over `ROWS BETWEEN 1000 PRECEDING AND CURRENT ROW EXCLUDE CURRENT ROW` took 13.7 s, `GROUPS BETWEEN 2 PRECEDING AND CURRENT ROW EXCLUDE GROUP` or a whole partition with `EXCLUDE CURRENT ROW` passed 30 s in each round, and five windows, one with `EXCLUDE GROUP`, took 76.6 s and 78.5 s in one statement on the route. Each admitted frame it timed took under 5 s, except three that passed 30 s in a round whose host load rose to 1842 and took 2.6–4.0 s when timed again at load 216 to 33; the same five windows without `EXCLUDE` took 6.6 s and 7.0 s on the route | No `exclude` other than `exclude no others`, which excludes nothing and is left out (rule 5b), since the route's default deadline, `limits.seconds`, is 20 s |
| Collation | A column may be `COLLATE NOCASE`; `PRAGMA table_xinfo` does not report a column's collation. With `COLLATE BINARY` written, comparisons, `ORDER BY`, `GROUP BY`, `HAVING`, `count(distinct ...)`, `min` and `max` compare bytes, on either side of a comparison, and so do a window's `PARTITION BY` and `ORDER BY` (S15's `nocase` cell). In a JOIN's `ON` without `COLLATE`, the left operand's column decides, so a `COLLATE NOCASE` column matches `'A'` with `'a'`; with `COLLATE BINARY` the native JOIN cells compare bytes on `COLLATE NOCASE` key columns with indexes of the other collation | Project SQL writes `COLLATE BINARY` (see [SQL](#sql)), in an `ON` too; single files keep the `BINARY` premise |
| Encoding | A database may be `UTF-16le`, and `PRAGMA encoding` reports it | Emission assumes UTF-8 (`client_encoding` `"UTF-8"`); execution checks `PRAGMA encoding` |
| Identifier case | Every identifier, quoted or not, matches without ASCII case: `"a"` and `"A"` are one column, tables `IC` and `ic` one table | Columns that collide under ASCII case folding are refused (rule 31); the relation name must equal the connector's string exactly (rule 27); the SQL names only the aliases `s0`, `s1`, ... and qualified columns; `identifier_case` is not admitted |
| JOIN keys and outer rows | A NULL matches another NULL only under `IS NOT DISTINCT FROM`. Outer joins supply NULLs for missing rows. A CROSS JOIN repeats each row for every row on the other side. | The native project cells check repeated keys, NULL keys, BINARY matches on NOCASE columns, Float keys and a Cartesian product. |
| NULL order | Ascending order puts NULL first by default; explicit `NULLS FIRST` and `NULLS LAST` hold in all four combinations | Explicit NULLS clauses, as D78.02 decided for single files (lead, stated to the owner in PL.47), in a window's `ORDER BY` too |
| `row_number`, and a `ROWS` frame, among peers | Which of two peers in a window's order gets the lower number, and which of them a `ROWS` frame takes, is not determined, as on PostgreSQL (*inferred*) | Written as the language states it; the native cells give `row_number` an order without peers, and each `ROWS` frame an order by a unique key or the whole partition |
| `-0.0` | A `STRICT` `REAL` column stores `-0.0` as `0.0`. A bound `-0.0` keeps its sign as a value, also through `abs`, and loses it when cast to text; `GROUP BY` puts both zeros in one group and keeps the first; `count(distinct ...)` counts them once | No stored value is a negative zero. A projected `Float` parameter returns `-0.0` as Pietto's value does; `count_distinct` counts the two zero encodings once and DISTINCT sees the zero sign that the column returns. The `ABS(x) + 0.0` lowering produces positive zero for either input sign |
| `Bool` | A `STRICT` `INTEGER` column stores 2 and -1 | Emission assumes 0 and 1 (`bool01`, `row_domain_matches`); execution checks each value |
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

- Rules 1–35, with rule 3a after rule 3, rules 5a, 5b and 5c after rule 5
  and rule 9b after rule 9, are checked together. The document lists one blocker for each rule that
  fails, in rule order, and none for a rule that holds.
- A rule that fails at several sites reports the first one only: source,
  stage and expression sites in source order (path, line, column), source
  fields in shape order, and premises in contract order (`environment`, then
  each source's `premises`, in `sources` order).
- A rule whose subject is absent holds: rule 5a needs a JOIN, rules 5b and
  5c a window, rules 12–14 their clause, rule 18 a parameter read, rules
  25–34 a contract entry for the read source, and rules 9b and 35 arithmetic
  or a `sum` argument whose bounds are known: every field it reads passes
  rule 33 and rule 9 admits its operands, for rule 35 rule 9b holds at each
  operation in it, and a window `sum` passes rule 5b.
- When the plan is unavailable, rule 5 reports at the plan's first blocker,
  and rules 5a, 5b, 5c, 6–35 and 9b are not checked.
- When a JOIN reads a table or query, which rule 5 refuses, rules 9, 9b,
  10–13 and 35, which read the inputs' fields, are not checked.
- Rule 5 also fails on a plan that carries single-match obligations, which
  only a private single-match request adds; `check --project` adds none, so
  no source statement reaches that failure and no cell covers it
  (*derived*).
- Rule 20 counts the nodes and the expression depth of the SQL AST that the
  adapter will build, from the plan and before anything is built. A built AST
  with another count does not correspond to the plan (rule 36).
- Only when rules 1–35, 3a, 5a, 5b, 5c and 9b all hold is the SQL built, verified,
  rendered and put in its document; then the first of rules 36–40 that
  fails is the only blocker.

"Existing" names the suggestion text that the other targets give the same
detail today, with no family. A suggestion "by the premise rule" is the
existing text for that premise detail with the SQLite value of the premise
table in it.

| # | Code | Detail | Fails when | Site | Suggestion |
| ---: | --- | --- | --- | --- | --- |
| 1 | `PIE-B1005` | `declared_scope_conflict` | Two declarations of one premise key in one scope have different values | The later declaration | Existing |
| 2 | `PIE-B1003` | `target_release_mismatch` | `target.release` is not `"3.53.1"` | None, as today | `the reviewed sqlite release is "3.53.1"` |
| 3 | `PIE-B1003` | `literal_policy_not_admitted` | The literal policy is not `preserve` | The statement | `SQLite emission takes --literal-policy preserve only` |
| 3a | `PIE-B1003` | `rewrite_rules_not_admitted` | `--rewrite-rules` ([rewrite rules](../language.md#rewrite-rules)) is not `off` | The statement | `SQLite emission takes --rewrite-rules off only; rewrite rules are reviewed for PostgreSQL 18.6` |
| 4 | `PIE-B1003` | `premise_not_admitted` | An `identifier_case`, `session_sql_mode` or `session_time_zone` premise is declared | The declaration | `remove this premise; SQLite project SQL does not use it` |
| 5 | `PIE-B1003` | `query_shape_not_admitted` | The plan is unavailable or uses a relation shape outside [admission](#admission) | The first such stage other than a JOIN of source reads | `read sqlite.table sources or VALUES relations, directly or through tables and queries that only rename and filter one of them or their JOIN; test any(...) over a sqlite.table source in the selected relation's where or select, not in a let or a where before a JOIN. Use direct Int, Text, Bool or Float fields for DISTINCT and ungrouped input for windows. In qualify, compare a selected Int window with an Int literal or parameter` |
| 5a | `PIE-B1003` | `join_condition_not_admitted` | A JOIN is outside the source and match forms of [admission](#admission); an `on` that calls a relationship is checked as the body the plan expands | The JOIN clause, or the statement for a JOIN without one or of a staged query | `use cross join without on, or compare fields of the same type (Int, Text, Bool, Float, Date or Timestamp) from the new source and an earlier input, directly or through a relationship. Test any(...) in the selected relation's where or select, not in a let or a where before a JOIN` |
| 5b | `PIE-B1003` | `window_not_admitted` | A window or one of its arguments, keys or modifiers is outside [admission](#admission), apart from the frame check of rule 5c | The window | `use a window over ungrouped rows without RANGE offsets or exclusions, with sum, min and max of an Int or Float field, avg of one without a frame or over the frame from unbounded preceding to current row or unbounded following, and other value functions of an Int, Text, Bool or Float field. Use literals for offsets, positions, bucket counts and defaults` |
| 5c | `PIE-B1003` | `window_sum_frame_not_admitted` | A window sum has neither a cumulative or whole-partition frame nor, for an `Int`, a finite ROWS proof | The window | `write a window sum over the frame from unbounded preceding to current row or unbounded following, or omit the frame: SQLite can fail a sliding sum whose every frame fits` |
| 6 | `PIE-B1003` | `source_count_not_admitted` | The statement reads no physical or literal input, or multiple physical sources without a JOIN, other than those that an admitted `any(...)` reads | The first `any(...)` in the text whose relation reads a source that neither the FROM nor an admitted `any(...)` reads, else the second source's declaration, or the statement | `read one sqlite.table source, or join sqlite.table sources` |
| 7 | `PIE-B1003` | `field_type_not_admitted` | A field of the read source has no logical type in the representation table | The source field | `use Int, Text, Bool, Float, Bytes, Date, Timestamp or UUID fields` |
| 8 | `PIE-B1003` | `parameter_not_admitted` | A header parameter's type falls outside the parameters of [admission](#admission) | The parameter declaration | `declare Int, Text, Bool, Float, Date, Timestamp or UUID parameters, with or without None` |
| 9 | `PIE-B1003` | `expression_not_admitted` | An expression in `select`, `where` or `having`, or arithmetic in an aggregate's argument, is outside the expressions of [admission](#admission), or is a `Text` literal that holds NUL, or an `Int` literal of 9223372036854775808 anywhere but right after a unary `-` | The expression | `use same-type comparisons, logical and NULL tests, supported scalar calls, range-proved Int arithmetic or +, -, * and / of two Float values. Float(n) converts an Int in select and where. In an aggregate argument use +, - and * of Float fields and Float literals. Compare a Date or Timestamp with a Text literal that spells one value (YYYY-MM-DD, YYYY-MM-DD HH:MM:SS[.ffffff]), and UUID or Bytes values with == or !=. Test any(...) in the selected relation's where or select, not in a let or a where before a JOIN` |
| 9b | `PIE-B1004` | `int_arithmetic_range_proof_missing` | An integer arithmetic result can leave signed 64 bits or a divisor can be zero. The check covers intermediate values, aggregate arguments and computed window keys | The first such operation | `declare int_range bounds that keep each operand and result inside signed 64 bits and exclude zero from divisors` |
| 10 | `PIE-B1003` | `aggregate_not_admitted` | An aggregate is outside the aggregates of [admission](#admission), or appears anywhere but as a whole result field, a `having` operand or an `order by` key | The aggregate | `use count, count_distinct of an Int, Text, Bool or Float field, min or max of a number, Date or Timestamp, avg or sum of an Int or Float, or a group test, filtered count or filtered Int sum` |
| 11 | `PIE-B1003` | `select_expression_not_admitted` | In an aggregated relation, a result field is not a `group by` key, an admitted aggregate or a literal | The result field | `in a relation with group by or an aggregate, select group by keys, aggregates and literals` |
| 12 | `PIE-B1003` | `group_key_not_admitted` | A `group by` key falls outside [admission](#admission) | The key | `group by direct Int, Text, Bool, Float, Date or Timestamp fields of the sqlite.table sources or VALUES relations that this statement reads, directly or through tables and queries that only rename and filter them, not by columns that another query groups or computes` |
| 13 | `PIE-B1003` | `order_key_not_admitted` | An ordering key is outside the grouping and order row of [admission](#admission) | The key | `order by an eligible field or selected window. After grouping, use selected keys or aggregates. After qualify, use visible outputs` |
| 14 | `PIE-B1003` | `limit_not_admitted` | The `limit` is not an `Int` literal from 0 to 9223372036854775807 | The `limit` | `write limit as an Int literal` |
| 15 | `PIE-B1005` | `target_profile_conflict` | As on the other targets | As today | Existing |
| 16 | `PIE-B1006` | `requirement_profile_conflict` | As on the other targets | As today | Existing |
| 17 | `PIE-B1004`; `PIE-B1005` | `operator_environment_premise_missing`; `operator_environment_premise_mismatch` | The statement-scope premise is needed and missing; it has another value than `"builtin_only"` | The statement | By the premise rule |
| 18 | `PIE-B1004`; `PIE-B1005` | `parameter_protocol_premise_missing`; `parameter_protocol_premise_mismatch` | The statement-scope premise is missing; it has another value than `"sqlite_prepared"` | The statement | By the premise rule |
| 19 | `PIE-B1007` | `parameter_occurrence_limit_exceeded` | The placeholders exceed the `parameters` limit. Each repeat in a [check of a `Float` result](#checked-float-results) counts | The statement | Existing |
| 20 | `PIE-B1007` | `generated_structure_limit_exceeded` | A read source or the result has more columns than the `columns` limit, the statement joins more than 64 inputs, or the SQL AST that the adapter will build has more nodes than `nodes` or an expression deeper than 500 levels, or a WHERE deeper than 980 levels with the JOIN conditions and the HAVING parts that SQLite adds to it, counted from the plan. A `Float` operation counts as three levels, and an `and` or `or` with one in its right operand, or a range with one in its upper bound, as two | The statement | Existing |
| 21 | `PIE-B1006` | `requirement_conflict` | As on the other targets | As today | Existing |
| 22 | `PIE-B1006` | `requirement_enforcement_missing` | As on the other targets | As today | Existing |
| 23 | `PIE-B1001` | `source_family_mismatch` | A read source is not a `sqlite.table` source | The source | Existing |
| 24 | `PIE-B1001` | `source_mapping_missing` | A read source has no contract entry | The source | Existing |
| 25 | `PIE-B1001` | `contract_fields_mismatch` | The entry does not describe every shape field once, in shape order; `related` lists the fields left out or out of order, as today | The source | Existing |
| 26 | `PIE-B1001` | `source_identifier_unrepresentable` | `relation.namespace` is not `"main"`, or `relation.name` holds a dot or NUL or starts with `sqlite_` in any ASCII case | The source | `use the relation namespace "main" and a bare table name with no dot or NUL that does not start with sqlite_` |
| 27 | `PIE-B1001` | `contract_relation_mismatch` | `relation.name` is not the connector's string | The source | `make the contract relation name equal the sqlite.table name` |
| 28 | `PIE-B1001` | `row_domain_premise_missing` | The premise is missing or not `true` | The source | Existing |
| 29 | `PIE-B1001` | `read_only_premise_missing` | The premise is missing or not `true` | The source | Existing |
| 30 | `PIE-B1004`; `PIE-B1005` | `client_encoding_premise_missing`; `client_encoding_premise_mismatch` | The premise is missing; it has another value than `"UTF-8"` | The source | By the premise rule |
| 31 | `PIE-B1001` | `column_identifier_unrepresentable` | A field's `column` holds NUL, or equals an earlier `column` of the source under ASCII case folding | The source field | `map each field to its own column; SQLite matches column names without ASCII case, so "A" and "a" are one column` |
| 32 | `PIE-B1002` | `contract_nullability_mismatch` | A field's `nullable` does not fit the field | The source field | `set nullable to false for a non-null field and true for an optional one` |
| 33 | `PIE-B1002` | `contract_storage_mismatch` | A field's `storage` or `domain` is not its logical type's row of the representation table | The source field | `use the SQLite storage and domain of the field's logical type` |
| 34 | `PIE-B1005` | `field_domain_premise_mismatch` | A field premise disagrees with the field's `domain` | The source field | Existing |
| 35 | `PIE-B1004` | `sum_range_proof_missing` | No [integer sum proof](#aggregate-inputs-and-integer-sums) applies to this grouped or window sum | The aggregate or window | `declare an int_range on one side of zero, or keep this sum in check/plan: SQLite can fail a sum over values of both signs whose result fits` |
| 36 | `PIE-B1008` | `internal_plan_ast_correspondence` | The SQL AST breaks a rule of [SQL](#sql) or does not correspond to the plan | None | Existing |
| 37 | `PIE-B1007` | `sql_byte_limit_exceeded` | The rendered SQL exceeds `sql_bytes` | None | Existing |
| 38 | `PIE-B1008` | `internal_artifact_correspondence` | The artifact verifier refuses the document | None | Existing |
| 39 | `PIE-B1007` | `artifact_byte_limit_exceeded` | The public document exceeds `artifact_bytes`. A statement whose `ranges` would pass it at 200 bytes a record is refused before the document is built | None | Existing |
| 40 | `PIE-B1008` | `internal_lineage_mismatch` | The plan and the statement's [column lineage](lineage-v1.md#check-in-project-emission) name different source fields for one output | The statement | `The column lineage and the plan of this statement name different source fields for one output, a defect in Pietto. Please report this code and detail with the statement; no edit of the contract or of the generated SQL repairs it.` |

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
from the repository root with an existing database matching
[its contract](../../examples/projects/sqlite/contract.json). The example
expects a STRICT `events` table with a non-null INTEGER `id` and a non-null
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
value slots and lists the header parameters. `export_bundle` refuses it
(`PIE-R1004` `bundle_dialect_not_admitted`), and `save`, `save_recoverable`,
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

### Attempt

Entering the handle, or the first `next()`, runs these steps within
`limits.seconds` of its start. Each refusal is `AttemptFailed`:

1. PyArrow is the `arrow` extra's pinned `pyarrow==26.0.1` (`PIE-R2001`
   `dependency_missing`, `PIE-R2002` `pyarrow_version_mismatch`).
2. Defences 1 and 6 and the file limit: the path, as the operating system
   reads it, is an existing regular file that is not empty and the same file
   that it resolves to through symbolic links, and each of the
   `-wal`, `-journal` and `-shm` files beside it that exists is a regular
   file too, the `-shm` file with no other link (`PIE-R2004`
   `file_type_mismatch`; `/dev/null` would open as an empty database, SQLite
   deletes the `-wal` file beside a 0-byte one, it opens each of the three
   files itself, where a FIFO would block it beyond the deadline, and it
   truncates an `-shm` file in place); the file and its `-wal` file hold at
   most 128 MiB together (`PIE-R3004` `file_size_limit_exceeded`; a `-wal` file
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
   The progress handler is installed, then the busy timeout is set to the
   time left (Python's default would wait 5 s), then the authorizer; `BEGIN`
   and `PRAGMA schema_version`, the first read, open the read transaction
   that every later step shares, so the checks and the statement see one
   snapshot of schema and data.
4. Defences 4 and 5 and the value check of Q6b (i), in that transaction:
   `PRAGMA encoding` is `UTF-8` (`PIE-R2007` `file_encoding_mismatch`);
   `PRAGMA table_list` lists exactly one object of that name, in `main`,
   named exactly as the contract's `relation.name`, of type `table` and
   `STRICT` (`PIE-R2007` `source_object_mismatch`: a missing table, a view, a
   virtual or shadow table, a table that is not `STRICT`, or another letter
   case); `PRAGMA index_list` and `PRAGMA index_xinfo` show no index of the
   table with a `WHERE` clause or a key that is an expression (`PIE-R2007`
   `source_object_mismatch`); `PRAGMA table_xinfo` shows no generated column,
   stored or virtual, in the table and declares each contract column with
   exactly its name, as `INT` or `INTEGER` for an `Int` or `Bool` field,
   `REAL` for a `Float`, `TEXT` for `Text`, `Date` or `Timestamp`, or
   `BLOB` for `Bytes` or `UUID`, never `ANY`
   (`PIE-R2007` `source_columns_mismatch`). The integrity check would compute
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
   violation that a tampered file holds; on this read-only connection it
   checks no `CHECK` constraint, which the route never relies on); the
   table holds at most 1,048,576
   rows (`PIE-R3004` `source_row_limit_exceeded`); and every row holds each
   contract field's domain (`PIE-R2007` `source_null_found` for a NULL in a field
   declared without `| None`, else `source_value_out_of_range`): one scan
   checks the storage class by `typeof`, NULL only in a nullable field, an
   `Int` within its `int_range`, a `Bool` of 0 or 1, a finite `Float`
   and exactly 16 bytes for every non-NULL `UUID`,
   and the reader checks the canonical date and timestamp spellings above.
   It decodes each `Text` value from its bytes, since no SQL form
   finds invalid UTF-8, and must be UTF-8 without NUL and of at most
   `max_characters` characters. A broken view, or an expression index or
   generated column of another table, elsewhere in the file leaves these
   checks working.
5. The compiled statement runs once with the parameters at `?1`, `?2`, ...;
   its whole result is read, `COMMIT` ends the transaction and the
   connection closes, so no lock is held while batches are delivered.
6. Each value is checked against its result column before PyArrow sees it:
   an `int` in signed 64 bits, an `int` 0 or 1 for a `Bool`, a `str`,
   binary data for `Bytes` (Arrow `binary`, without UTF-8 decoding),
   16 bytes for a `UUID` (Arrow `uuid`), a
   finite `float`, a canonical date or timestamp (Arrow `date32` or
   timezone-free `timestamp[us]`), or None in a nullable column (`PIE-R3005`
   `result_value_mismatch`); batches follow the `ExecutionLimits`
   (`PIE-R3004`).

A statement that joins sources (S13b, under the owner's answers Q3 B and
Q3c (b)) runs step 4 for each source it reads, in the order it first reads
them, a self-join's source once, all in the one read transaction: the
object, index, column and integrity checks, the row limit and the value
check of each source table, after one encoding check of the file. Then,
when the statement also aggregates (a `group by` or an aggregate, not an
aggregate window), each
unique key that the verified plan keeps for each source is checked before
the statement runs, with one bounded scan of at most 1,048,576 rows each,
`` SELECT 1 FROM `main`.`<table>` WHERE (`<column>` IS NOT NULL) AND ...
GROUP BY `<column>`, ... HAVING (COUNT(*) > 1) LIMIT 1 ``. Its fields
compare as Pietto's `==` does: a `Text` key column is followed by
`COLLATE BINARY`, without which a `COLLATE NOCASE` column would count
`'A'` and `'a'` as one key, and a `Float` key's `-0.0` and `0.0` are one
value, as a `STRICT` `REAL` column stores both as `0.0`. The `IS NOT NULL`
tests are left out of a key whose NULLs are not distinct, which no
`unique(...)` declares today, since an authored key's NULLs are distinct;
so two rows whose key holds a NULL never break it. A row found fails
the attempt with `PIE-R2007` `source_key_duplicate` before the statement
runs, and no batch is delivered. Every key is checked, not only one that a
JOIN's proof used: the plan's fan-out proof may rest on an `on` equality
or on a grouped key, and the route reads the keys, not the proof, from the
verified plan. A key that the plan keeps is the smallest of the
declarations that support it, so a declared key that holds one of them
holds when it does. A statement that joins sources without aggregating is
not scanned for keys. Without a JOIN the route checks the FROM table's
keys used in an [integer sum proof](#aggregate-inputs-and-integer-sums) or
to prove a unique order for `first` or `last`. A table that an
[`any(...)`](#existence-tests) reads is checked as each source the
statement reads is, in the order it first reads them, and gives no such
proof. A duplicate can therefore
fail a query even without a JOIN. The check includes rows that a later
`where` would discard.

Such a statement reads its result in batches as delivery cuts and measures
them, `batch_rows` rows at a time with the bytes that delivery counts, and
stops after the first batch that crosses `max_rows`, `max_bytes` or
`batch_bytes`; each row read passes the result check of step 6 as it is
read, inside the read transaction, so a value that fails it is `PIE-R3005`
in the phase `query`, where a statement over one source reports it in the
phase `result`. Delivery then runs to the limit and the crossing batch
fails with `PIE-R3004`. An error that only a row past the stop would raise
(`PIE-R3003`, `PIE-R3005`) may not be seen, depending on how much SQLite
computes before it returns a row: Python's driver steps one row past the
last it returns, so a `GROUP BY` read row by row computes one more group,
and a statement ordered by an aggregate computes every group before its
first row (the native cells). A statement over one source reads and checks
its whole result when the attempt opens, as before.

S13b timed, through Python's `sqlite3` under CPython 3.13.13 with a warm
cache at a host load near 10, a file of 121.5 MiB with two `STRICT` tables
of 1,048,576 rows each and an index on each: an INNER JOIN on a declared
key, grouped, with `count` and `sum`, its two sources checked and its key
scanned, opened in 5.9 to 7.0 s in three rounds. A key scan alone took
0.04 s over an indexed key and 0.34 to 0.48 s over a key of one or two
unindexed fields.

The authorizer answers allow or `SQLITE_DENY`, never `SQLITE_IGNORE`, which
would read a column as NULL. It allows reads of each source's contract
columns in `main`; reads of no column of a source (`count(*)`, `rowid`, or
a JOIN input that the statement reads only by its rowid alias, an `INTEGER
PRIMARY KEY`), whose database is `main` or, unqualified, None; `SELECT`;
the functions `count`, `min`, `max`, `avg`, `sum`, `row_number`, `rank`,
`dense_rank`, `percent_rank`, `cume_dist`, `ntile`, `lag`, `lead`,
`first_value`, `last_value`, `nth_value`, `typeof`, `abs`, `coalesce`, `nullif`, `trim`, `lower`, `upper`, `length`, `substr`,
`replace`, `instr`, `glob`, `string_agg`, `sign` and `json_extract`, each under the lower-case name SQLite
reports to the authorizer; the PRAGMA statements of steps 3 and 4, with no
argument, a source's name or, for `index_xinfo`, the name of an index that
`index_list` listed for a source, until the statement runs;
and the transaction's `BEGIN`, `COMMIT` and `ROLLBACK`. Everything else is
denied, `ATTACH`, writes and any access through a view or trigger included.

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
The busy timeout is the time left, so a lock that the caller's writer holds
until the deadline ends the attempt there too (`PIE-R3001`
`engine_call_failed:5`); while the attempt waits for that lock, `cancel()`
takes effect only at the deadline (`PIE-R3009`), since SQLite's busy
handler does not see an interrupt. A failure inside the transaction closes a
cursor that still holds rows, which would keep an interrupt alive, and sends
`ROLLBACK` before the connection closes. An error that SQLite raises is
`PIE-R2004` before the first read and `PIE-R3003` after it, and is named by
its extended result code, `engine_call_failed:<n>`, never by
`sqlite_errorname`, which calls a `STRICT` type error (code 3091)
`unknown`; where the code is not enough, by its message: a `sum` past
signed 64 bits is `int_overflow` (code 1, `integer overflow`), and
a `Float` result that its check refuses is `float_overflow`, `float_underflow`
or `float_division_by_zero` ([the messages](#checked-float-results)).
The message is never shown.

The outcome's `transaction` is `COMMIT_ACK` once the result is read and
`ROLLBACK_ACK` after a failure inside the transaction, and `cleanup` is
`CLOSED`. Since the whole result, or a joined statement's up to its stop,
is read when the attempt opens, an early `close()` ends `STOPPED_EARLY`
with `COMMIT_ACK`.

Effects. `execute()` opens one `:memory:` database of the wheel's own
SQLite (`0.2.3` imported `sqlite3` for it).
An opening attempt reads the file and its `-wal` file and holds SQLite's
read lock until it closes the connection, at the latest at its deadline: in
WAL mode the caller's writers go on and the attempt keeps its snapshot; in
rollback-journal mode they fail with `database is locked` meanwhile. On a
WAL file SQLite writes the `-shm` file, its shared index, on every read: it
creates the `-wal` and `-shm` files when they are missing and leaves them,
and when no other connection has the file open it truncates and rebuilds
an existing `-shm` file (step 2 refuses one with another link, which would
be rewritten too). When a sort, a grouping or `count_distinct` outgrows
its memory, SQLite writes temporary files to the first directory it can
write of these: a temporary directory set for the whole process, where one
is, `SQLITE_TMPDIR`, `TMPDIR`, `/var/tmp`, `/usr/tmp`, `/tmp` and the
working directory; each is deleted as it is opened (S12 saw them under
`/var/tmp`). Pietto creates and writes no other file and starts no
thread.

Known limits. The types and sizes of the file and of the files beside it
are checked before it opens, so a file replaced or added between the check
and the open is not detected (a FIFO put there would block the attempt
beyond its deadline); the checks inside the transaction still read what was
opened. In a directory that cannot be written, a WAL file whose `-wal` and
`-shm` files are missing cannot be read (`PIE-R2004`
`engine_call_failed:1544`). While the attempt waits for a lock that the
caller holds, `cancel()` takes effect only at the deadline. For a
statement over one source, `max_rows` and `max_bytes` bound delivery, not
the result read when the attempt opens, which the source's row limit
bounds. For a statement that joins sources they bound the read too, plus
one batch, so a large limit still lets a JOIN's fan-out hold many rows in
memory. The unique keys are checked only as the plan keeps them, and a
statement that joins sources without aggregating checks no key.

## Qualification

The [support matrix](support-matrix-v1.md#receipts) records the original
SQLite cases and the native-wheel requalification separately. The
original Python implementation ran SQLite tests on CPython 3.13.13 and
3.12.13. The published 0.2.7 wheels require CPython 3.13 or later. The
earlier 3.12 evidence applies to the original implementation only.

Two kinds of tests run under the [qualified 3.13 job](../../.github/workflows/ci.yml)
on Linux x86-64, CPython 3.13.13, with the Arrow extra.

- [Native SQL tests](../../tests/test_sql_sqlite_native.py) run emitted
  SQL through the interpreter's SQLite on `:memory:` or test-owned files.
  The [fixture](../../tests/_pietto_sql_sqlite.py) checks that build.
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
rows, which emission refuses.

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
| S15's *derived* rows, stated as inform: the two window details, their suggestions and the rule letters 5b and 5c; the inline `OVER` with its frame written out; `COLLATE BINARY` at each `Text` window partition or order key; the ranking result domain; the three ranking functions of the authorizer; the refusal of a `range` offset, as single-file PostgreSQL and MySQL emission refuse it, since RANGE offsets keep unresolved type and arithmetic requirements ([windows](../language.md#windows)) and project PostgreSQL emission admits one only over a single non-null `Int` order key with a range proof for each threshold, checks SQLite would need with its own cells; the refusal of an `exclude` other than `exclude no others` by the measured time; and the default frame alone for `count()` with no partition or order key, by its scan order (D78.16) | The lead | Before the first batch's push, with a decision row |
| This page's *derived* rows, stated as inform: the `main` namespace, the `sqlite_` and dot refusals and `contract_relation_mismatch`; the `relation_rows` scan; the storage kinds and domain spellings (`UTF-8`, `BINARY`); the premise values and `premise_not_admitted`; the limits `columns` 2,000, `parameters` 32,766 and the depth 500; the SQL rules (`s0`, backticks, `?N`); the closed order of compile refusals with its new details and suggestions; the two new single-file reasons | The lead | Settled: not stated by S08's seal ([Phase78 audit](../phases/phase-78/completion-audit.md#not-verified)); stated to the owner as inform on 2026-11-17 at about 08:20Z, before the `0.2.2` release commit, and recorded by D78.13 in the [decision record](../decisions.md) |
