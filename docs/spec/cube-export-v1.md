# Pietto Cube export v1

## Status

The [alpha policy](compatibility-policy-v1.md#alpha-surfaces) applies to
this command, its selectors, mappings, YAML bytes and refusal rules. A
`0.2.x` release may change any of these and records each change in its
release notes. The [support matrix](support-matrix-v1.md#features-by-target)
gives the tested versions. Pietto never connects to Cube or a database
during export.

Pietto 0.2.10 adds `--request` and `--fixed-member` for fixed reports.

## Command

```text
pietto export-cube --project ROOT --emission-contract FILE
                   [--set NAME=VALUE] [--dialect {postgres,sqlite}]
                   [--time-dimensions] [--lineage]
                   [--request FILE | --module MODULE --name MODEL --fixed-member MEMBER
                    | [--module MODULE] [--kind {source,table,query}] [--name NAME]]
```

The default is `--dialect postgres`. Use `--dialect sqlite` only for
[fixed reports](#sqlite-reports). The PostgreSQL 18.7 contract is read as for
[project emission](project-cli-json-v2.md#project-invocation). For example,
to export only a query named `recent_orders`, run

```sh
pietto export-cube --project shop --emission-contract contract.json \
    --kind query --name recent_orders
```

`--set` changes a [constant](../language.md#constants-in-projects) as it does
for `emit-sql --project`: the value is in the SQL of the cubes that read it.

For an ordinary export, all supplied selectors must match exactly. Module paths are logical paths
in the root package. With no selectors, export includes root sources and
the root's tables and queries, including sources no statement reads. A
selected source needs a contract mapping with `relation_rows`. The mapping
must include every declared field exactly once, in declaration order, even
for `--kind source`. A missing mapping or an empty, partial or reordered
field list gives `cube_input` (exit 2) and no YAML. A shape with only
constraints has no columns to export. Selection does not add cubes from
dependencies. No match is a selector error.

Physical identifiers, field representations and nullability must satisfy
the same PostgreSQL requirements as a query reading the source. Source
export describes a table without reading it. Only statement emission
requires the `read_only_object` and `row_domain_matches` premises.

Success writes one complete YAML document to standard output and exits
with 0. The command has no JSON mode or output directory. A failure leaves
standard output empty. Check the exit code before replacing a working model.

## Fixed reports

To export a measure such as `order_share` by model key, use
[`--module MODULE --name MODEL --fixed-member MEMBER`](request-v1.md#generate-a-report-for-one-member).
The exporter also generates requests for declared dimensions, paths
and named strict keys.
Read `meta.pietto.request.fixed_request` for the exact document.

Pass [`--request FILE`](request-v1.md) in place of all three selectors for
one `<model>_report` cube. A dash reads standard input. Both selectors
use the VERIFIED request SQL with literals preserved and rewrites off.
PostgreSQL keeps the SQL bytes exactly. The same statement, member
name, alias and YAML checks apply.
The request selects no other cube or view. All outputs are dimensions,
including the computations made by Pietto. The export adds no measures,
joins or primary keys that a consumer could use to reaggregate the rows.
See the [worked examples](../models.md#export-one-report-at-its-original-grain).

Select the full grain with the values. Cube can group equal projections
into a single row if you omit a key. Its API returns 10,000 rows unless the
request sets a larger `limit`. To preserve exact values, report
dimensions backed by PostgreSQL `numeric` or `bigint` use
`CAST({CUBE}."column" AS pg_catalog.text)` with type `string`. Sort them
as text or convert them to a suitable decimal type in the consumer.
`--time-dimensions` keeps its usual effect. Request the original time
values when a coarser time bucket would merge keys. The original types
and branches are in [`meta.pietto.request`](request-v1.md#fixed-report-metadata).
`--lineage` includes the underlying source fields on each dimension.

### SQLite reports

Pass `--dialect sqlite` with `--fixed-member` or `--request` and a
[SQLite 3.53.2 contract](sqlite-project-v1.md). Use the same `main`
database and source representations when running the resulting Cube
query. The [order month example](../models.md#export-one-report-at-its-original-grain)
keeps one row per order.

Each dimension uses Cube type `string` and
`CAST({CUBE}."column" AS TEXT) COLLATE BINARY`. The export accepts
`Int` stored as `sqlite_integer`, `Decimal` as `sqlite_decimal_text`,
`Date` as `sqlite_date_text` and `Text` as `sqlite_text`. Integers keep
all their digits. Decimal and date values keep their emitted text, and
nulls stay null. Sorting is lexical. Use the original types in
`meta.pietto.request.columns` for conversions in the consumer.
The default planner of Cube 1.8.40 writes `ILIKE`, which SQLite does not
have, for `contains`, `startsWith` and `endsWith` filters. Use `equals`, or set
`CUBEJS_TESSERACT_SQL_PLANNER=false`.

SQLite normally quotes identifiers with backticks in Pietto SQL. Cube
reserves backticks, so the exporter uses SQLite brackets at verified
identifier boundaries. All other bytes stay in place. An identifier
containing a closing bracket or backtick is refused, as is a reserved
template character in a literal. For example, some Decimal overflow
checks contain `'{}'` and cannot be embedded.

Ordinary source, table, query and model exports and `--time-dimensions`
require PostgreSQL. An unsupported SQLite selector gives
`emission_selector`. A verified report with `ORDER BY`, `LIMIT`,
unsupported output types or unsafe template text gives `cube_statement`.

## Mapping

The UTF-8 document uses LF line endings. The `cubes` sequence follows
module and declaration order. A fixed report stores its `request` as
a JSON flow mapping with double-quoted strings. Other string values are
single-quoted, with each internal single quote doubled. A source can
produce this document.

```yaml
cubes:
  - name: 'orders'
    sql_table: '"sales"."orders"'
    meta:
      pietto:
        module: 'models/shop.pietto'
        kind: 'source'
        name: 'orders'
        order_by: []
    dimensions:
      - name: 'id'
        sql: '{CUBE}."order_id"'
        type: 'number'
```

Each cube keeps its declaration name. Sources use a schema-qualified
`sql_table` with quoted physical identifiers. Tables and queries use
`sql` with the exact VERIFIED PostgreSQL text under the preserve literal
policy and rewrites off. An optional `description` precedes `meta`. A
trailing order and limit remain inside the SQL. The description and
`meta.pietto.order_by` record the final sort keys as in
[dbt export](dbt-export-v1.md#ordered-statements). A Cube request can
choose its own outer ordering. A statement with
[subtotals](../language.md#subtotals-and-totals) says so in its description and in
`meta.pietto.grouping_sets`, as in [dbt export](dbt-export-v1.md#subtotals). A measure over that
cube can count an input row at several levels. Use a filter such as `not all_outlets` to keep one
level of a `rollup(outlets)`.

Source fields in ordinal order and statement output columns in result
order become dimensions. The dimension keeps the logical label and its
SQL refers to the quoted physical column through `{CUBE}`. A source's
`char(n)` column is read as `CAST({CUBE}."column" AS pg_catalog.text)`, its
[value](../project-package.md#text-storages) without the padding, and so is the label of an
[`enum`](../project-package.md#enum-storages), which Cube sorts by its letters.
A source dimension for a [`numeric` without digits](../project-package.md#numeric-without-digits)
reads the stored number. To check its digits, export a query that selects the field.

| PostgreSQL storage | Cube type |
| --- | --- |
| `pg_int2`, `pg_int4`, `pg_int8`, `pg_numeric`, `pg_float8` | `number` |
| `pg_bool` | `boolean` |
| `pg_text`, `pg_varchar`, `pg_char`, `pg_enum`, `pg_uuid`, `pg_date`, `pg_timestamp`, `pg_timestamptz` | `string` |

A `Duration` is its count of microseconds. PostgreSQL refuses the filters
`contains`, `startsWith` and `endsWith` on a date, timestamp or UUID dimension.
Use `equals`, or for dates and timestamps `--time-dimensions`.

By default, date and timestamp dimensions are strings. Use
`--time-dimensions` to export both as [Cube time dimensions](https://docs.cube.dev/reference/data-modeling/dimensions).
This applies to source columns and to verified table and query outputs.
A PostgreSQL timestamp without time zone has no inherent offset. Pietto
adds no conversion. Check the database session and Cube query time zones
together. With both set to UTC, `2024-02-29 23:59:59.999999` belongs to
February and midnight a microsecond later belongs to March. A different
zone can move a row across a bucket boundary. Cube chooses the client
representation. The existing qualification receipt covers the default
mapping.

Each Cube request runs the inlined SQL again. Export defines no
pre-aggregations. Joins already in VERIFIED SQL stay there.
[Models](#models) can add primary keys, joins and measures.

With `--lineage` each public dimension and measure also has a `meta`
that records which source fields it reads. A table or query records its
declared data rules in `meta.pietto.premises`. This list also includes
the rules used by the queries for the exported paths and members.

```yaml
      - name: 'spent'
        sql: '{CUBE}."spent"'
        type: 'number'
        meta:
          pietto:
            lineage:
              values:
                - module: 'models/shop.pietto'
                  source: 'orders'
                  field: 'amount'
                  transform: 'aggregate'
                  function: 'sum'
              rows: []
```

The entries of both lists are those of
[dbt export](dbt-export-v1.md#column-lineage). A dimension of a source reads its
own field as `identity`. A source cube has `premises` only when its model reads rely on them.

Keep custom measures in another file so regenerating the export leaves
them intact. For example, a derived cube can count the source rows.

```yaml
cubes:
  - name: 'order_metrics'
    extends: 'orders'
    measures:
      - name: 'total'
        type: 'count'
```

Teams building dbt models can also manage their Cube integration with
`cube_dbt` separately. Neither Cube nor dbt is a Pietto dependency.

## Models

For a [model](../language.md#models-paths-and-measures) of an exported
relation, use the model name with `_view` appended. If you import
`rows` as `basket` and declare `model basket`, request `basket_view`.
Its `join_path` still starts at the `rows` cube.
For example, to group orders by shipping mode, request the dimension
`orders_view.lines_l_shipmode` with `orders_view.order_total` and
`orders_view.lines_line_quantity`. The `lines` path reaches the
`lineitem` cube. An order with several lines of the same mode contributes
its price once to that mode and each of those lines contributes its quantity.

The view fixes the starting cube and each `join_path`. Members of the
starting cube keep their names. Others have the path names joined with
underscores before the member name. A request over the cubes directly
lets Cube choose a path. Filters on a path to many rows keep just the
matching rows for that cube's measures. In Pietto, a query that selects
orders with `any(...)` can still add **all** lines of the matching orders.

- The dimensions of the first key whose fields are never `None` get
  `primary_key: true` and `public: true`. A join target needs that key
  even without a model of its own. Use [data checks](../execution.md#data-checks)
  to test the declarations before relying on them in Cube.
- Each join uses the PostgreSQL condition of the path. It is `many_to_one`
  for a path to at most one row and `one_to_many` when only the reverse
  has that proof. A dimension may read a field along a path to one row
  with a scalar `SELECT` against the physical table. When a join finds
  no row, every dimension of that row is `NULL`, even a constant. When
  the row exists, a conditional dimension can still supply a value for
  a missing field. Raw and calculated `Float` dimensions in a model view
  show [one zero](../language.md#one-zero). Aggregate inputs keep their
  original values.
- Measures use the verified PostgreSQL expressions. Cube computes the
  aggregate parts as typed measures such as `count`, `sum`, `min`, `max`
  and `count_distinct`. Conditional counts and sums use `filters` when
  excluded rows contribute nothing. A value that affects the result stays
  in the expression. A key filter keeps an unmatched outer row out of an
  aggregate whose argument could count it. Cube can count distinct values
  after a join. With a strict key, an ordinary count counts each qualifying
  row by its complete key, even when two rows have the same value.
- A calculated measure uses `{CUBE.member}` for a local part, even when
  a cube or view has the same name as the part. Private parts have
  `public: false`. For example, a sum can have a private `order_total_sum`
  and a public `order_total` that gives 0 when no rows contribute. The
  PostgreSQL expression retains Decimal rounding and gives `NULL` for a
  quotient of measures with a zero denominator.

Read `meta.pietto.omitted` on the cube and view. Each entry gives a
`name` and `reason`. The rest of the export remains usable.

- A join needs two distinct selected cubes with strict keys and a proof
  in at least one direction. When several paths lead to the same cube,
  none of those paths is chosen. Give a second role its own table with
  one path. A view counts each path that visits no cube twice, including
  paths through a cycle. The list names each route even when several
  routes share the last steps.
- A join condition names its target as a bare Cube reference. JavaScript
  reserved words such as `this` and `default`, and Cube's `security_context`,
  `groups` and `user_attributes`, cannot name that target. The exporter
  leaves out the join and the calculations that need it. Local measures
  remain available.
- The first name in a view path must also resolve to the underlying cube.
  Cube uses `cube`, `view`, `view_group`, `context` and `memo` itself in this
  position. A model alias changes the view name only. If the start cannot
  be resolved, read the cube directly or rename the underlying relation.
- A step that would resolve to an exported member of the preceding cube
  or to its `sql` property is unavailable in a view or calculation. The
  direct join remains available on the cube. An omitted calculation does
  not hide a path. When calculations would hide each other's paths, the
  exporter omits the conflicting calculations.
- A member needs a supported name, type and SQL expression. Examples
  left out include the built-in `total(...)` and measures that depend on
  it, aggregates without a corresponding Cube measure, and a dimension
  that would run a project table or query for each row. A calculation across cubes needs a direct join to each
  referenced measure and separate parts without intermediate rounding.
  Read it in its own view.
- A view omits `constructor`, which Cube reserves in member references.
  A view needs a lowercase snake-case name distinct from every selected
  cube and other view. An alias that exceeds the PostgreSQL limit or
  collides with another path member is left out. A member at the root
  keeps its own name.
- Cube 1.6.79 misreads `f`, `fr` and `rf` as standalone strings. For these
  members, the view uses `includes: '*'` with `excludes` for private or
  omitted members. If an exclusion would also need one of those strings,
  the view lists the other members explicitly and omits the short names.
  When one of the three names is a model alias or a path prefix, the view
  or path that needs it is left out. An omission uses the qualified name,
  for example `orders.f`. Use Cube 1.8.40 if one of those strings occurs
  in the underlying cube metadata, such as a source name or a field name
  in column lineage.

## Refusals

Project loading, contract, selector and statement emission errors keep
their existing diagnostics. Export-specific refusals use `cube_input`
(exit 2) for source inputs and `cube_statement` (exit 1) for statements.
An input failure determines the exit code if both occur. Refusals name
the origin, in source and statement groups, then declaration and rule
order. No refusal chooses one winner among colliding declarations.

A project with many paths to the same cubes can need a long list of
omissions. If the ambiguous path entries together exceed 64 MiB, the
command returns `batch_output_limit` (exit 2) with empty standard output.
The count includes both YAML lines of each such entry on cubes and views,
with indentation, quoting and final newlines. Other entries and the rest
of the document do not count. Narrow the selectors or give each role a
separate relation to reduce the list.

- Header parameters cannot be bound by a static cube. A final sort key
  must identify exactly one output column. For example, `select id` with
  `order by -id` omits the computed sort key and fails this check.
  Use `select opposite = -id` and `order by opposite` to expose it.
  A `collect` result needs
  Pietto's reassembly. A storage must have a mapping in the PostgreSQL
  table above or in [SQLite reports](#sqlite-reports) for its own target.
- Input strings, including SQL and module paths, cannot contain braces,
  a backslash, a dollar sign, a backtick, C0 or C1 controls, DEL, lone
  surrogates, U+2028, U+2029, U+FEFF, U+FFFE or U+FFFF. A PostgreSQL Text literal of
  ASCII letters, digits, spaces and `_-.,/+()&#=` stands in the SQL
  [as it is](project-cli-json-v2.md#text-literals); any other is written with
  octal escapes and fails this check. With
  `--lineage` the rule also covers the paths of the other modules whose
  sources a member reads or whose rules are premises. For SQLite,
  this check follows [identifier quoting](#sqlite-reports).
  The fixed `{CUBE}` token in a dimension is supplied
  by the exporter.
- Cube and dimension names must match `^[a-z][a-z0-9]*(_[a-z0-9]+)*$`.
  Python hard keywords are reserved. Cube also reserves `constructor` as
  a cube name and `sql`, `sql_table` and `extends` as names of dimensions
  and measures. The generated `cube__dimension` alias must fit PostgreSQL's
  63-byte identifier limit. With `--time-dimensions`, keep the alias of a
  time dimension within 55 bytes: Cube appends the granularity, such as
  `_quarter`, and PostgreSQL cuts the longer name. Cube names a joined table
  `cube_key__target`. Where the names of two targets agree up to the 63rd byte
  of that, one request for both fails with `specified more than once`: shorten
  the relation names.
- A duplicate cube name reports the entire group. A group involving a
  source counts as an input error. Select a single declaration or change
  its name in the source.
