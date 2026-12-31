# Pietto dbt Export v1

## Status

Alpha. `pietto export-dbt` turns a PostgreSQL project's
VERIFIED tables and queries and its emission contract into a new dbt
package: one dbt model per selected statement, whose SQL is the statement's
VERIFIED PostgreSQL SQL byte for byte, with its source lineage and an
enforced column contract. For [models](../language.md#models-paths-and-measures)
the package also holds [semantic models and metrics](#semantic-models) for
MetricFlow. Pietto writes files only. dbt, its profile, the
credentials and the materialization stay the user's; Pietto never runs dbt
or the SQL.

The [support matrix](support-matrix-v1.md#features-by-target) states what
is qualified: dbt Core `1.12` with dbt-postgres `1.11.0` on Linux x86-64,
by its [dbt 1.12 receipt](support-matrix-v1.md#receipts).

The command, its options, the tree's layout and bytes, the mapping, the
refusals with their kinds, texts and order, the summary line and the dbt
version bound stay alpha
([alpha surfaces](compatibility-policy-v1.md#alpha-surfaces)): a `0.2.x`
release may change any of them, open or add a refusal, widen the bound after
it requalifies a dbt minor, and add files to the tree, and its release notes
list each change. No release changes the model SQL, which stays the VERIFIED
`sql` of the PostgreSQL emission, and no release makes the command run dbt
or SQL.

The rules come from the owner's answer PL.161 to the export questions: dbt
first (EQ1 B), this surface (EQ2 A), ordered statements exported with their
order keys recorded (EQ3 B′) and, by default, no data tests (EQ4 A)
([decision record](../decisions.md)).

Pietto 0.2.10 adds `--request` and `--fixed-member` for fixed reports.

## Command

```text
pietto export-dbt --project ROOT --emission-contract FILE --prefix NAME --output DIR
                  [--set NAME=VALUE] [--model-checks] [--data-tests] [--lineage]
                  [--request FILE | --module MODULE --name MODEL --fixed-member MEMBER
                   | [--module LOGICAL_MODULE] [--kind {table,query}] [--name NAME]]
```

- For an ordinary export, it runs the steps of `pietto emit-sql --project ROOT --all` with
  `--dialect postgres` and `--literal-policy preserve` fixed: the `--output`
  checks, the project load, the contract read (a contract whose target is
  not `postgres` fails as `emission_contract_schema`), the selectors, an
  exact AND filter over the module-level tables and queries (with
  `schema_version = 4`, the root package's), and each owner's emission in
  authority order. The compiler uses the same opened inputs to analyse
  extra queries for a model's rows. It builds no batch JSON and
  takes no `--format`, `--dialect` or `--literal-policy`. `--set` changes a
  [constant](../language.md#constants-in-projects) as it does for
  `emit-sql --project`; the models and the [data tests](#source-data-tests)
  hold the value in their SQL, and no other file of the package names it.
- `--prefix` is required. It names the dbt project and prefixes every model
  and every source ([names](#names)).
- In an ordinary export, a model goes with its selected table or query. A model of a source goes
  into the package when there is no `--kind` and its own module and name
  match the selectors. This includes a project with only sources and models.
  Models declared in dependency packages stay out.
- **All or nothing.** Any refusal, a statement that is not VERIFIED
  included, writes nothing and creates no DIR, as batch `--output DIR` does
  ([project invocation](project-cli-json-v2.md#project-invocation)). To
  export a project that holds statements this page refuses, narrow the
  selection with `--module`, `--kind` and `--name`; each narrowed run is its
  own package with its own prefix.
- **Exit codes**, in the classes of
  [CLI JSON v1](cli-json-v1.md#exit-codes): `0` when the package was
  written; `1` when a selected statement is BLOCKED or a refusal is
  `dbt_statement`, and nothing below is exit `2`; `2` for a usage error, any
  INPUT_REJECTED outcome, a `dbt_input` refusal and the tree limit.
- **Output.** On success stdout holds one line,
  `Wrote dbt package <prefix> to <DIR>: <N> models, <M> source tables.`
  and stderr is empty. Where the package holds semantic models, the line adds
  `, <S> semantic models, <T> metrics, <K> omitted members` before the period.
  Each count uses the singular for one. The first count includes extra models
  for rows and excludes the time spine. On
  failure stdout is empty. What `emit-sql --project --all --format text`
  would print on stderr, it prints the same way: a statement that is not
  VERIFIED, and every refusal of the steps above, of the batch writer's
  output rules and of its write (`output_path`, `output_write`,
  `batch_output_platform`, `emission_contract_read`,
  `emission_contract_schema`, `emission_selector` and the project's
  diagnostics). Each refusal of this page is one line on stderr,
  `pietto export-dbt: error: <kind>: <text>`, with its slots escaped as the
  emission command escapes them.
- No JSON output and no Python API exist for this command.
- `export-dbt` sits outside project JSON v1 and v2
  ([project invocation](project-cli-json-v2.md#project-invocation)).

## Fixed reports

For a single measure, declared dimension, path or named strict key, use
[`--module MODULE --name MODEL --fixed-member MEMBER`](request-v1.md#generate-a-report-for-one-member).
This generates a request from the model's keys and writes the same
fixed report described below. Find the complete generated document in
`config.meta.pietto.request.fixed_request`. For a dimension such as
`order_month`, the model contains the key and its typed value. Orders
in the same month keep their separate keys. A nullable dimension still
permits nulls with `--model-checks`.

Use [`--request FILE`](request-v1.md) in place of all three selectors to
export exactly one ordinary SQL model, `<prefix>_<model>_report`. A dash
reads standard input. The same project and PostgreSQL contract checks,
name and template restrictions, type checks and directory publication
rules apply. The writer checks the identity of the opened request file
alongside the project inputs. Standard input has no file to recheck.

The body is the VERIFIED request SQL with literals preserved and rewrite
rules off. Dependencies are the source relations it reads, including
those inlined through upstream declarations. No other models are selected.
The package adds no upstream `ref()`, MetricFlow definitions or time spine.
`--model-checks` applies to the output columns, `--data-tests` selects
the rules of the sources read, and `--lineage` records field dependencies.
Explicit checks of other declarations stay out.

The [request metadata](request-v1.md#fixed-report-metadata) goes in
`config.meta.pietto`. Treat the rows as one report at the requested grain.
For example, `avg_order` and `order_share` in the
[orders report](../models.md#export-one-report-at-its-original-grain)
keep `numeric(38,12)`. A different grouping or filter belongs in a new
request. An outer filter leaves the compiled denominator unchanged.
The existing dbt receipts describe the projects they exercised. They
do not qualify a new report's materialization.

## Output tree

```text
DIR/models/<model>.sql            one per model
DIR/models/<prefix>__<model>.sql  extra rows where needed
DIR/models/<prefix>__time_spine.sql     with semantic models
DIR/models/semantic/<prefix>__semantic_models.yml
DIR/models/_pietto_models.yml
DIR/models/_pietto_sources.yml
DIR/tests/<prefix>__<rule>.sql    with --data-tests, one per data rule
DIR/dbt_project.yml               written last: the completion point
```

DIR must be a new path. The command creates DIR, `DIR/models` and, for a file
in each, `DIR/models/semantic` and `DIR/tests` exclusively, owner-only, with the writer and the rules of batch
`--output DIR`, and writes `dbt_project.yml` last. A DIR without
`dbt_project.yml` is incomplete; dbt does not load it.

**Bytes.** The sources, contract, `--set` values, selectors, request bytes,
prefix, `--model-checks`, `--data-tests` and `--lineage` determine the tree.
It uses UTF-8 without a byte order mark, LF line ends, two-space block
YAML and a fixed key order. The dbt version bound uses a flow sequence.
Empty `order_by`, `sources`, `values`, `omitted` and `rows` use `[]`.
A fixed report stores its `request` as a JSON flow mapping, including
the request digest. The tree contains no build timestamp, local project
root path or Pietto version. YAML strings are double-quoted with only
`\"` and `\\` escaped. Characters that YAML or
dbt's Jinja would read otherwise are refused, never escaped (R5, R11). Two runs
over the same inputs write the same bytes.

**`dbt_project.yml`** holds two keys and no `profile`:

```yaml
name: "<prefix>"
require-dbt-version: [">=1.12.0", "<2.0.0"]
```

The lower bound is the oldest dbt minor this line is witnessed on and the
upper bound the major, as dbt recommends; the witnessed minors are the
support-matrix claim, not the gate ([dbt versions](#dbt-versions)).

**A model file** holds, in order:

1. with [model checks](#model-checks), one dependency comment per direct
   upstream model included in this export,
2. one line `-- depends_on: {{ source('<prefix>_<namespace>', '<relation>') }}`
   for each distinct relation that the statement reads, in order of first
   appearance in its SQL;
3. the statement's VERIFIED `sql`, unchanged,
4. a final `\n`.

```sql
-- depends_on: {{ source('shop_sales', 'orders') }}
WITH "p0" AS (SELECT "s0"."id" AS "c0", "s0"."name" AS "c1" FROM "sales"."orders" AS "s0") SELECT "t0"."c0" AS "id", "t0"."c1" AS "name" FROM "p0" AS "t0"
```

dbt evaluates Jinja inside SQL comments when it parses a model, so it
records the source edges, while the statement it runs after rendering the
comments is the VERIFIED one.

**`models/_pietto_models.yml`**, one entry per model in authority order:

```yaml
models:
  - name: "shop_recent_orders"
    description: "Rows of the Pietto-verified SQL. Order by placed_at desc, then order_id asc to read them in its order; rows equal on every key have no promised order."
    config:
      contract:
        enforced: true
      meta:
        pietto:
          module: "models/shop.pietto"
          kind: "query"
          name: "recent_orders"
          order_by:
            - column: "placed_at"
              direction: "desc"
              nulls: "last"
            - column: "order_id"
              direction: "asc"
              nulls: "last"
    columns:
      - name: "order_id"
        quote: true
        data_type: "bigint"
      - name: "placed_at"
        quote: true
        data_type: "timestamp without time zone"
```

`description` appears only for a statement whose final result has an
ORDER BY or a LIMIT ([ordered statements](#ordered-statements)).
`order_by` appears on every model and is `[]` when the final result has no
ORDER BY.

**`models/_pietto_sources.yml`**, one source per namespace and one table per
relation that some model reads, in order of first appearance across the
models' `depends_on` lines, and then, with `--data-tests`, those that only its
checks read (`sources: []` when there is none):

```yaml
sources:
  - name: "shop_sales"
    schema: "sales"
    quoting:
      database: true
      schema: true
      identifier: true
    tables:
      - name: "orders"
        identifier: "orders"
```

## Mapping

| Pietto fact | dbt construct |
| --- | --- |
| A selected `table` or `query` whose PostgreSQL emission is VERIFIED | model `<prefix>_<name>`; `config.meta.pietto` holds its `module`, `kind` and `name` |
| Its `sql` | the model SQL, verbatim, after its `depends_on` lines |
| The relations that its statement reads, which equal the physical relations its SQL names | the `depends_on` lines, one per distinct relation |
| Its output columns, by ordinal | `columns[].name` (the label), `quote: true` |
| Each output column's storage | `columns[].data_type` (below); `config.contract.enforced: true` |
| With `--lineage`, what each output column reads | `columns[].config.meta.pietto.lineage` ([column lineage](#column-lineage)) |
| With `--lineage`, the declared rules of the data that it relies on | `config.meta.pietto.premises` ([column lineage](#column-lineage)) |
| Its final ORDER BY keys | `config.meta.pietto.order_by` and the `description` sentence |
| The [subtotals](../language.md#subtotals-and-totals) of its own GROUP BY | `config.meta.pietto.grouping_sets`: `keys`, `sets` and `flags` (`column`, `function`, `keys`), and a `description` sentence ([subtotals](#subtotals)) |
| The contract `relation.namespace` of a relation that some model reads | source `<prefix>_<namespace>`, `schema: "<namespace>"`, every `quoting` key `true` |
| The contract `relation.name` of such a relation | the source table's `name` and `identifier` |
| Several Pietto sources on one physical relation | one source table |
| With `--data-tests`, each data rule of the source tables, each declared check and each collation that some model's SQL relies on | a file in `tests/` ([source data tests](#source-data-tests)) |
| A relation of the contract that no model reads | nothing (R10 still checks its name) |

**Types.** Each spelling is one that dbt's contract check accepts in its
default mode and under `--warn-error`, and that keeps the type exactly
through the `table` materialization's INSERT (a probe on dbt `1.12.8` and
the [dbt 1.12 receipt](support-matrix-v1.md#receipts)).

| Storage | `data_type` |
| --- | --- |
| `pg_int2` | `smallint` |
| `pg_int4` | `integer` |
| `pg_int8` | `bigint` |
| `pg_bool` | `boolean` |
| `pg_text` | `text` |
| `pg_float8` | `double precision` |
| `pg_numeric(p, s)` | `numeric(p,s)`; of a column [without digits](../project-package.md#numeric-without-digits), those of its field |
| `pg_timestamp` | `timestamp without time zone` |
| `pg_timestamptz` | `timestamp with time zone` |
| `pg_date` | `date` |
| `pg_uuid` | refused (R4): dbt-postgres has no type code for `uuid`, so every contracted build of such a model fails under `--warn-error` |
| `pg_column_arrays_v1` (a `collect` carrier) | refused (R3) |

A column that reads a `varchar` or `char(n)` column of a source has the storage
`pg_text` ([`Text` storages](../project-package.md#text-storages)), and so has an `enum`: the model's column
holds the label, which a reader of the model sorts by its letters. A `view`
gives the first as `character varying`.

dbt-postgres's contract check compares type families, not types:
`smallint` and `integer` are one family, as are `text` and `varchar`,
`real` and `double precision`, and every `numeric(p,s)`. So dbt cannot tell
a wrong spelling inside a family; the guarantee is Pietto's storage.

## Ordered statements

A statement whose final result has an ORDER BY or a LIMIT is exported with
its SQL unchanged, so a build holds the rows that a direct run of that SQL
returns. dbt keeps no order: a `view` gives its rows in the order the
reading query asks for, and a `table` stores them unordered.

- `config.meta.pietto.order_by` lists the final ORDER BY keys in key order,
  each `{column, direction, nulls}`. `column` is the label of the output
  column that the key is identified with: the column whose value the key's
  own column holds, because both pass on one column of the projection's
  input unchanged or are one column. `direction` is `asc` or `desc`, and
  `nulls` is `last`, or `first` where the source says `nulls first`.
- The `description` says that the rows are those of the Pietto-verified SQL,
  how to read them in its order, and that rows equal on every key have no
  promised order:
  `Rows of the Pietto-verified SQL. Order by <label> <direction>[ nulls
  first| nulls last], then ... to read them in its order[, comparing text keys
  in the C collation]; rows equal on every key have no promised order.` The
  place of NULL appears where the SQL
  writes it, as PostgreSQL's own order would put NULL elsewhere. The collation
  clause appears when a key is
  a `pg_text` column: the SQL orders text in the `C` collation, also where the
  contract declares another one for the column, while a `table` model's text
  columns take the database's default collation, so a reader of a table writes
  `COLLATE "C"`.
- For a key that is an `enum`, neither the `description` nor `order_by` gives the
  order of the SQL, which sorts the labels as the type declares them. With
  `enum Status: queued, active, done` the SQL begins with `queued`, but sorted as
  the texts that the model's column holds, `active` comes first. Sort by the place
  of the label: `ORDER BY array_position(ARRAY['queued', 'active', 'done'], status)`.
- A LIMIT keeps the same rows at each build, as
  [no ties can change them](../language.md#rows-that-tie-in-an-order). One
  without ORDER BY keeps every row, none, or some of rows that are all alike, and
  exports with `order_by: []` and no
  description.
- A key that is identified with no output column, such as `order by name`
  beside `select id`, or with several, such as `order by id` beside
  `select a = id, b = id`, refuses the statement (R2): a dbt reader could
  not order by it, and none of several is chosen.
- With `select id`, a key such as `order by -id` also triggers R2 because
  the output omits the computed value. Use `select opposite = -id` and
  `order by opposite` to expose the sort key under its own name.

## Subtotals

When a statement's own [GROUP BY](../language.md#subtotals-and-totals) expands to several sets,
a sum across levels can count an input row more than once. The SQL stays as it is.

- The `description` ends with `At grouping time each input row contributes once to each of <n> grouping
  sets. HAVING, QUALIFY, DISTINCT and LIMIT can remove rows from the result.`
- `config.meta.pietto.grouping_sets` has the names of the keys, the keys of each set, and as `flags` the
  columns that tell the levels apart. It is the document's
  [`grouping_sets`](project-cli-json-v2.md#grouping-sets). A model without subtotals has neither.
- A key that some set lacks is nullable, so [model checks](#model-checks) give it no `not_null`.
  They give no `unique` for a key beside subtotals.

## Names

- **Prefix.** `--prefix` names the dbt project and prefixes every model and
  source, so the package does not clash with the user's own names, which
  Pietto cannot see. The [labels of metrics](#metric-labels) have no prefix and
  can clash. Choose a lowercase snake-case name. dbt Core 1.12
  reserves project names such as `source`, `ref` and `model`, and the built-in
  packages already use `dbt` and `dbt_postgres`. The restriction applies to
  the whole prefix (R7c). For example, `source_report` is allowed.
- **Models** are named `<prefix>_<name>` and must match
  `^[a-z][a-z0-9]*(_[a-z0-9]+)*$` and be at most 51 bytes: lowercase, no
  `__`, never quoted downstream. Another name is refused, never folded or
  renamed (R7a, R12). Users copy these names into `ref()`.
- **Generated models** reserve `__` immediately after the prefix. R7a
  checks the name with one underscore there. R9, R10 and R12 also protect
  the generated models, including the time spine and its temporary names.
- **Buckets.** VERIFIED statements that give one model name are refused
  together, each named in authority order (R9); none wins and none is
  renamed.
- **Sources** are physical relations: one source `<prefix>_<namespace>` per
  namespace read, one table per relation read, under its physical name,
  quoted. Only relations that some selected model reads are written.
- **Columns** keep their labels, quoted, since the VERIFIED SQL defines
  them.
- **Data-loss guard** (R10). dbt replaces a relation that has a model's name
  in its target schema, and its `table` and `view` materializations drop any
  `<model>__dbt_tmp` and `<model>__dbt_backup` there first. So a model whose
  name or temporary names equal a relation that the contract describes, in
  any namespace, read or not, is refused. Keep other tables out of the
  target schema.

## Refusals

Every refusal is reported, in this order: the prefix's refusals first; then,
if a step of `emit-sql --project --all` stops the run (the `--output`
checks, the project, the contract or the selectors), that step's failure and
nothing else; otherwise the contract's refusals, then each selected
statement in authority order: a statement that is not VERIFIED prints its
presentation, and a VERIFIED one its refusals in rule order; then, with
`--data-tests`, R15 for each rule, and R5, R16 and R17 for each test. A
relation that a selected check reads is a read relation, as those of the
models are. The rules below judge the models that VERIFIED statements would
become; the tree limit and the writer come last. A refusal tied to a statement is
`dbt_statement`, exit `1`, naming it as `<kind> <name> in <module>`; one
tied to `--prefix` or the emission contract is `dbt_input`, exit `2`. When
both classes occur the exit is `2`.

| # | Rule | Kind | Exit | Text |
| --- | --- | --- | ---: | --- |
| R1 | The statement reads query header parameters, which dbt cannot bind | `dbt_statement` | 1 | `<kind> <name> in <module> reads query header parameters, which a dbt model cannot bind.` |
| R2 | A final ORDER BY key identified with no output column, or with several | `dbt_statement` | 1 | `<kind> <name> in <module> orders by a key that is not exactly one of its output columns, which a dbt model cannot name.` |
| R3 | A `collect` column, whose `pg_column_arrays_v1` carrier spans several SQL columns that only Pietto reassembles | `dbt_statement` | 1 | `<kind> <name> in <module> has collect column <label>, whose carrier only Pietto reassembles.` |
| R4 | A column storage that no spelling above qualifies (`pg_uuid`) | `dbt_statement` | 1 | `<kind> <name> in <module> has column <label> of storage <storage>, which export-dbt does not qualify.` |
| R5 | `{{`, `{%` or `{#` in the SQL of a model or of a data test. A PostgreSQL Text constant with a brace is an octal `E'...'` string and labels are ASCII identifiers, so an opener reaches the SQL only through a name in the contract: a physical one, which R8b and R11b refuse too, that of the type of an `enum`, or that of a collation | `dbt_statement` | 1 | `<kind> <name> in <module> has a Jinja opener in its SQL.` |
| R6 | The relations named in the SQL differ from those that the statement reads (an internal fault). A source that [only left-out columns read](../language.md#columns-that-nothing-reads) is none of them, nor of the model's sources | `dbt_statement` | 1 | `<kind> <name> in <module>: the relations its SQL names differ from the sources its plan reads.` |
| R7a | The model name `<prefix>_<name>` fails `^[a-z][a-z0-9]*(_[a-z0-9]+)*$` | `dbt_statement` | 1 | `<kind> <name> in <module> becomes model <model>, which is not a lowercase snake-case name.` |
| R7b | `--prefix`, or the source name `<prefix>_<namespace>` of a read namespace, fails it | `dbt_input` | 2 | `prefix <value> is not a lowercase snake-case name.` / `source name <value> is not a lowercase snake-case name.` |
| R7c | A prefix that passes R7b is a reserved project name in dbt Core 1.12 or equals `dbt` or `dbt_postgres` | `dbt_input` | 2 | `prefix <value> is reserved by dbt.` |
| R8a | A label is not an ASCII identifier, or equals another label of its statement under ASCII case folding | `dbt_statement` | 1 | `<kind> <name> in <module> has label <label>, which is not an ASCII identifier.` / `<kind> <name> in <module> has labels <label> and <other>, equal under case folding.` |
| R8b | A physical name of a read relation (its namespace, its name, or a column the contract names for it) is not an ASCII identifier (`[A-Za-z_][A-Za-z0-9_]*`), or equals another of its scope under ASCII case folding | `dbt_input` | 2 | `<what> <value> is not an ASCII identifier.` / `<what> <value> equals <other> under case folding.` |
| R9 | Two or more VERIFIED statements give one model name | `dbt_statement` | 1 | `<kind> <name> in <module>, ... all become model <model>.` |
| R10 | A model name, `<model>__dbt_tmp` or `<model>__dbt_backup` equals, under ASCII case folding, a relation name that the contract describes, in any namespace, read or not | `dbt_statement` | 1 | `<kind> <name> in <module> becomes model <model>, which dbt would build over relation <namespace>.<relation> of the emission contract.` |
| R11a | A YAML string from a declaration (module path, name, label) holds a refused character: a C0 or C1 control (U+0085 included), DEL, U+2028, U+2029, U+FEFF, U+FFFE, U+FFFF or a lone surrogate, or a Jinja opener | `dbt_statement` | 1 | `<kind> <name> in <module>: <what> <value> contains <class>, which export-dbt does not write.` |
| R11b | The same, in `--prefix` or a physical name of a read relation | `dbt_input` | 2 | `<what> <value> contains <class>, which export-dbt does not write.` |
| R12 | A model name longer than 51 bytes (PostgreSQL's 63 less dbt's longest suffix, `__dbt_backup`) | `dbt_statement` | 1 | `<kind> <name> in <module> becomes model <model>, which is longer than 51 bytes.` |
| R13 | The tree exceeds 64 MiB, measured on every file's bytes before DIR is created | `batch_output_limit` | 2 | `The dbt package exceeds the 64 MiB output limit; narrow the exact selectors.` |
| R14 | With `--lineage`: another module's path in the statement's column lineage or premises holds a character or opener that R11a refuses (once per path); or the lineage cannot be given in full (an internal fault) | `dbt_statement` | 1 | `<kind> <name> in <module>: module path <value> contains <class>, which export-dbt does not write.` / `<kind> <name> in <module> has no complete column lineage, a defect in Pietto; please report it.` |
| R15 | With `--data-tests`: `emit-sql --kind check` refuses the rule. Its refusal follows as that command prints it; where it is an INPUT_REJECTED one, the exit is `2` | `dbt_statement` | 1 | `<kind> <rule> in <module> has no SQL, so it cannot become a data test:` |
| R16 | With `--data-tests`: two or more rules give test names that are equal under ASCII case folding. Rules with the same name in the same case and the same SQL are one test, not a refusal. Rename a check, a source or its item, or narrow the selection | `dbt_statement` | 1 | `<kind> <rule> in <module>, ... all become data test <test>.` |
| R17 | With `--data-tests`: the file name of a test is longer than 255 bytes | `dbt_statement` | 1 | `<kind> <rule> in <module> becomes data test <test>, whose file name is longer than 255 bytes.` |

`<what>` is `prefix`, `namespace`, `relation` or `column` (a relation shown
as `<namespace>.<relation>`, a column as `<namespace>.<relation>.<column>`)
for `dbt_input`, and `module path`, `name` or `label` for R11a; `<class>` is
`U+XXXX` for a character, or the opener itself. A statement's refusals come
in table order, R8a's labels by ordinal, R9 at the bucket's first member
and R10 once per relation in contract order.

The extra rows of a model are judged as `model <name> in <module>`.
After those statements the same guards check the time spine, named
`time spine` in R9, R10 and R12. Even a model reusing an exported query
is subject to R11a for its own module. A name that MetricFlow reserves or
cannot read gives `<owner> becomes semantic model <name>, which MetricFlow
cannot name.` A collision of semantic models that R9 did not already
report gives `<owners> all become semantic model <name>.` Both are
`dbt_statement`, exit 1.

## Model checks

Use `--model-checks` to carry a selection's dependencies and testable
output facts into the generated package. Default exports omit both. With
this option, a query that reads a selected table named `paid_orders`
under prefix `shop` gets this first line.

```sql
-- depends_on: {{ ref('shop_paid_orders') }}
```

The [dbt reference](https://docs.getdbt.com/reference/dbt-jinja-functions/ref)
directs dbt to build the selected upstream model first. Each direct
dependency appears once. Pietto visits relation inputs in compiler order,
then expression reads such as `exists`, `in` and `scalar`. It follows
a referenced local `let` at its first use. The search stops at each
module-level declaration, including one outside the selection.
Only selected models get references.

The same rule applies to [generated rows](#semantic-models). For example,
if `model paid_orders:` computes `twice = amount * 2`, the extra file
`shop__paid_orders.sql` starts with the line above. When the model uses
an import alias, the reference still names the selected table or query
in its declaring module.

For example, a query with `from orders` and `where exists paid_orders`
depends on the selected `paid_orders` table even if `orders` is a source.
Selecting the query alone adds no `ref()` and exports no extra model.
The SQL still reads the original source through its inlined plan. Changing
an upstream view independently therefore has no effect on the downstream
results.

The column properties include these [dbt data tests](https://docs.getdbt.com/docs/build/data-tests)
where applicable.

- `not_null` covers a column whose emitted representation is non-nullable.
  A nullable right-hand column of a left join remains nullable.
- `unique` covers a directly projected integer grouping key in a single
  aggregation owned by the selected statement. The key must stand alone.
  The statement, with the relations that it reads, holds no other aggregation,
  set operation or unnest. If two aliases directly project
  the same key, both get the test under their own names. A composite
  key says nothing about either column alone.

Run `dbt build` after reviewing the generated files and your profile.
Empty models can pass these tests. A passing test on the result of a
join cannot prove source key uniqueness, a relationship, the input domain,
or the read assumptions in the contract. The existing qualification
receipt covers the default export.

## Source data tests

With `--data-tests` the package tests the source tables by the
[data rules](../language.md#data-rules) of the project, each rule once:

- The rules that the declarations of a source imply, for each source that a
  model or one of the checks below reads: its fields without `| None`, its
  `unique(...)` keys, its shape's `check(...)` items, the `ensure`s of its types,
  the labels of its `enum`s and the domains that the contract narrows. Among them are
  [the facts that the models rely on](../language.md#the-rules-that-a-query-relies-on).
- The `check` blocks that `emit-sql --all` takes with the same selectors: those
  of the root package's modules or of `--module`, with `--name` only one of that
  name, and none with `--kind`. A table that only a check reads joins the source
  tables of the package. A selection of checks alone, with no table or query,
  gives no package.
- The [collation](../project-package.md#text-collation) that the contract declares
  of each `Text` field that a model compares, orders or groups.

Each rule becomes the file `tests/<prefix>__<rule>.sql`: one `depends_on` line and
the statement that [`emit-sql --kind check`](../language.md#the-sql-of-data-rules)
writes to select the violating rows. `<rule>` is the
[name of the rule](../language.md#data-rules): `<source>.<field>.not_null`,
`<source>.<key>`, the name of a check and so on. A collation is
`<source>.<field>.collation`. So `tests/shop__customers.id.not_null.sql` and
`tests/shop__lines.line_key.sql` hold:

```sql
-- depends_on: {{ source('shop_sales', 'customers') }}
SELECT "s"."CustomerID" AS "id", "s"."region" AS "region", "s"."note" AS "note" FROM "sales"."customers" AS "s" WHERE "s"."CustomerID" IS NULL
```

```sql
-- depends_on: {{ source('shop_sales', 'lines') }}
SELECT "s"."order_id" AS "order_id", "s"."LineNo" AS "line_no", COUNT(*) AS "rows" FROM "sales"."lines" AS "s" WHERE "s"."order_id" IS NOT NULL AND "s"."LineNo" IS NOT NULL GROUP BY "s"."order_id", "s"."LineNo" HAVING COUNT(*) > 1
```

The file of a rule such as `not_null` selects every field that the source
declares, so the dbt role needs `SELECT` on all of those columns, also on one that no
model reads. Without it the test fails, and dbt skips the models that read the source.
Grant it, or leave a field that nothing reads out of the shape and the contract.

A file names the physical table of the contract, as the SQL of the models does. The
package does not use dbt's own `not_null`, `unique` and `relationships` here: they
read the relation that your dbt project gives the source, and a source of your own
with the same name, or an `overrides:`, can make that another one than the models
read ([limits](#limits)). A tool that reads these three from dbt's manifest finds none
for the sources of the package. `pietto contract draft` is one: from the artifacts of
such a project it drafts fields with `| None` and no key.

`dbt build --select package:<prefix>` runs the tests of a source before the
models that read it, and skips those models when one fails, also a model that
does not rely on the failed rule. A check belongs to the table of its `from`.
Where that is a table or query of the project, it belongs to the table of that
one's own `from`, and so on; of a set operation it is the first operand's, and a
relation that reads no table is passed over for the next input. A model that
reads only another table of the check does not wait for it, and no model waits
for a check that reads no table, whose file has no `depends_on` line.
dbt gives a test that names two sources to the models that read both, so a file
names one source.

The number of failures that dbt reports is the count of
`emit-sql --kind check`: rows, or duplicated key values for a key.

- To build one model with the tests of its sources, select `+<model>`. dbt
  runs none of them for `--select <model>` alone.
- Each test is a singular test of dbt under the name of its file. `--select
  "<prefix>__*.not_null"` takes those of one kind.
- A rule for which PostgreSQL has no SQL is a refusal (R15), so no rule is left
  out silently. The checks of a dependency package's modules are not exported;
  the implied rules of its sources are.
- Two modules that declare one table alike, with the same source name, have one
  test for each rule that they share. Where one declares other fields, or the same
  ones in another order, the statements of a rule such as `not_null` differ, since
  they select every field:
  the package is refused (R16) until one source has another name.
- Each `not_null` file lists every field of its source, so the files grow with the
  square of the number of fields. One table of more than about 1,200 fields without
  `| None`, or fewer with long names, exceeds the 64 MiB of a package (R13): export
  it without `--data-tests`.
- With `--store-failures` dbt keeps the violating rows in a table named after the
  test, and gives an error for a test whose name is longer than PostgreSQL's 63
  bytes.
- For sources without a rule and a selection without a check the package has the
  bytes that it has without the option.

The qualification receipt covers the default export.

## Column lineage

With `--lineage` each model column records which source fields it reads, from
the text as the author wrote it, through lets, upstream tables and queries,
imports and packages ([column lineage](lineage-v1.md)), and each model records
the declared rules of the data that it [relies on](lineage-v1.md#premises). No
default byte changes: the option only adds a `config` to each column and
`premises` to the model's `config.meta.pietto`.

```yaml
      - name: "spent"
        quote: true
        data_type: "numeric(38,2)"
        config:
          meta:
            pietto:
              lineage:
                values:
                  - module: "models/shop.pietto"
                    source: "orders"
                    field: "amount"
                    transform: "aggregate"
                    function: "sum"
                rows: []
```

- `values` and `rows` are those of the column's
  [output object](lineage-v1.md#output-object), without hops and locations. A
  row has no details of its [role](lineage-v1.md#row-roles) either: no
  `join_kind`, `relationship`, `row_preservation` or `grouping_sets`. Entries
  that are then alike are one, at the first one's place.
- `module` is the project-relative path of the module that declares the
  source, a dependency package's included, and `source` and `field` are its
  declared names, not the physical ones.
- A value that reads no source field has only its `transform` and, for an
  aggregate or window call such as `count()`, its `function`. `function` is
  absent when there is none.
- A read whose origin lineage cannot name, such as an Unnest element or a
  field of a table function ([`unknown`](lineage-v1.md#reads)), adds no entry;
  a column that reads nothing else has `values: []`. `pietto explain
  --lineage` lists each such read with its reason.
- `rows` holds only what the column itself reads beside its value: its
  window's partition and order, the order of an ordered aggregate, and the
  rows behind a `scalar` read. The JOINs, WHERE and GROUP BY of the statement
  belong to no single column; `pietto explain --lineage` lists them.

```yaml
    config:
      contract:
        enforced: true
      meta:
        pietto:
          module: "models/shop.pietto"
          kind: "query"
          name: "spend_by_region"
          order_by: []
          premises:
            - kind: "unique"
              rule: "customers.customer_key"
              module: "models/shop.pietto"
              subject: "customers"
              fields: ["id"]
              proofs: ["fan_out"]
```

`premises` holds the relation's [premises](lineage-v1.md#premises) in their
order, without the package, or is `[]`. The rules concern the sources and the
relations that a check reads, not the model's own rows, so they are no tests of
the model: `emit-sql --kind check` writes the SQL that tests them, and
[`--data-tests`](#source-data-tests) has dbt test the fields and keys among them
that the exported SQL relies on, and the collations, which are facts of the contract
and so no premises here.

dbt keeps the entries in its manifest as `config.meta` of the column and of the
model. The qualification receipt covers the default export.

## Semantic models

For a [model](../language.md#models-paths-and-measures) of a PostgreSQL
project, read the entries in `models/semantic/<prefix>__semantic_models.yml`.
For example, for `model orders:` with a day and `order_total = sum(price)`,
in the built dbt project with prefix `shop`, run

```sh
mf query --metrics shop_orders_order_total --group-by metric_time__day
```

The semantic model uses `ref()` to read the exported table or query. A source,
or a model that computes a column, gets its own dbt model
`<prefix>__<model>`. Pietto compiles one row per row of the relation with
the same PostgreSQL emission and contract checks. The YAML names its
columns. For example, for `revenue = sum(price * (1 - discount))`, the
column `revenue` holds the value of `price * (1 - discount)` on each row.
For a conditional sum, the column is NULL on rows outside the condition.

| Pietto | MetricFlow |
| --- | --- |
| `model orders:` | Semantic model `<prefix>_orders` |
| First strict key of one field | Primary entity named after the semantic model. Without one, `primary_entity` gives the name for grouping dimensions. |
| A path to at most one row, with one `==` between a field and the primary key field of another exported model | Foreign entity named after the target semantic model |
| A `Date` or `Timestamp` field or dimension | Time dimension by day. The first in field then member order is the default `agg_time_dimension`. The SQL reads it as a timestamp without time zone. |
| Other fields and dimensions, except entity columns | Categorical dimension, including an `Instant` |
| One `sum`, `count`, `count_distinct`, `min` or `max` | Measure and simple metric `<prefix>_<model>_<measure>`. Sums and counts carry `fill_nulls_with: 0` even for empty input. |
| Addition, subtraction and multiplication of the model's metrics and integer or Decimal literals | Derived metric with the same convention for its name |

For example, in `model orders:`, the path `person = buyers on buyer_id == person.id`
gives the same foreign entity as `person = buyers on person.id == orders.buyer_id`
when only `orders` has `buyer_id` and `id` is the primary entity of the exported
`buyers` model. Either field can omit its qualifier if its name is unambiguous.

The generated `<prefix>__time_spine` uses `generate_series` from the earliest
to the latest day across all those time columns, including both ends. It has
no rows if they have no date. dbt Core 1.12.8 requires the spine even if
no model has a time dimension. If the consuming project already has a day
spine, disable the package's spine in the root `dbt_project.yml` to avoid
a duplicate spine warning under `--warn-error`.

```yaml
models:
  shop:
    shop__time_spine:
      +enabled: false
```

Each semantic model's `config.meta.pietto` records its `module`, `name` and
`omitted`. Each entry of that list names the `member` or key and gives a
`reason`. Fields come first, then members in declaration order.

- A model without a time dimension leaves out all measures. If the whole
  dbt project then has no metric, dbt parses the models but MetricFlow
  0.214.0 reports `No metrics present in the model.` in `mf validate-configs`.
  Add a model with a time dimension and an eligible measure. Averages and
  quotients can have different precision in MetricFlow. Other aggregates,
  expressions outside the table, totals and measures read through paths
  are also left out. For a difference of two aggregates, give each its own
  measure and subtract those two measures.
- Composite keys, joins to several rows, self joins and conditions other
  than the equality above cannot supply entities. If several paths lead to
  the same relation, all are left out. Give the second role its own table
  with one path. Metrics of different models count their own rows, including
  any orphans. Their groups can differ from those in a query over one root.
- MetricFlow names use lowercase snake case and at least two characters.
  Reserved names such as `year` and `metric_time`, names over 61 bytes,
  conflicting metric names and dimensions with conflicting kinds are left
  out. Check names against the rest of your dbt project too.
- <a id="metric-labels"></a>The label of a metric is `<model>.<measure>`, such as
  `orders.order_total`, without the prefix. dbt refuses the whole project where two
  metrics have one label, as in two packages that both have a `model orders:` with a
  measure `order_total`. Give the measure another name in one of them, or turn the
  metrics of one package off in the root `dbt_project.yml`, here those of the
  package `us`:

  ```yaml
  metrics:
    us:
      +enabled: false
  ```
- A generated column without PostgreSQL SQL or a qualified dbt storage is
  listed with its dependents. The relation must still have a VERIFIED
  representation. An unsupported statement selected for export still
  refuses the package.

The equality of values assumes the source keys, the [collation](#limits)
and inputs within Pietto's numeric ranges. MetricFlow uses its own result
format and determines which groups exist across models. Run `mf` from
`dbt-metricflow` separately.

## Not exported

- No test of a declared relationship, which does not promise a match: declare a
  [`check`](../language.md#data-rules) that does.
- No materialization, index, constraint, grant or profile configuration.
- No substitution of a materialized dbt model into a query body.
- No docs blocks or exposures.
- No other dialect: MySQL, SQLite and DuckDB projects are refused through
  the contract (`emission_contract_schema`).

## dbt versions

- The package requires dbt Core `>=1.12.0, <2.0.0`. dbt Core `1.12` is in
  active support until 2027-07-15; `1.13` is in beta. dbt v2, the 2.x
  series, is outside the bound.
- dbt checks `require-dbt-version` unless it runs with `--no-version-check`
  (`DBT_VERSION_CHECK=false`), which skips this package's bound too.
- **Receipt.** The [support matrix](support-matrix-v1.md#features-by-target)
  names the witnessed dbt Core minor, its dbt-postgres release and the
  receipt: the parsed manifest as written; `dbt build` as views and as
  tables, in the default mode and under `--warn-error`; each model's row bag
  equal to its VERIFIED SQL's; each column's catalog type equal to its
  `data_type`; negative controls failing where expected.
- **Requalification.** When a dbt Core minor reaches general availability,
  the receipt is repeated on it; a pass adds it to the support-matrix cell,
  and a failure goes to the owner and is repaired in the next `0.2.x`.

## Platforms

Linux and Windows, with batch `--output DIR`'s writer. On macOS the command
refuses with `batch_output_platform` before reading the project, and there
is no other path inside the product: export on Linux or Windows, for
example in CI, and commit the tree.

## Use

Include the tree as a local package of the user's dbt project:

```yaml
# packages.yml
packages:
  - local: path/to/DIR
```

then `dbt deps` and `dbt build --select package:<prefix>`. The package has
no `profile`; dbt uses the root project's.

## Limits

These hold and are documented, not refused.

- **Materializations.** Only `view` and `table` keep the VERIFIED rows with
  the contract checked. `incremental` reruns the whole VERIFIED statement at
  each run, with no `is_incremental()` filter, so `append` duplicates rows
  and `delete+insert` and `merge` keep rows that the sources no longer
  yield. `materialized_view` and `ephemeral` run without dbt's contract
  check: dbt documents that they do not support contracts but refuses
  neither. Snapshots of these models are outside the guarantee.
- **Collation.** A `table` model's text columns take the database's default
  collation, while the SQL compares text in the `C` collation:
  values and equality stay the same under a deterministic collation, but
  ordering and `<`, `>`, `min` and `max` over such a column follow the
  default collation unless the reader writes `COLLATE "C"`.
- **System columns.** A model with an output named `ctid`, `tableoid`, `xmin`,
  `xmax`, `cmin` or `cmax` builds as a `view` only. As a `table` it fails, since
  every table of PostgreSQL has these columns already. Give the output another
  name, as in `smallest = min(id)`.
- **Run modes.** `--empty` and `--sample` limit only relations that
  `ref()` and `source()` render. These models name their physical relations
  in their SQL, so such a run scans the full sources and `table` writes full
  tables. A file in `tests/` scans its full tables too, but under `--empty`
  the tests of `--model-checks` read no row and pass.
- **Name shadowing.** dbt resolves a package model's `source()` in the root
  project first. A source of the user's own project named
  `<prefix>_<namespace>` with a table of the same name takes over that
  `depends_on` edge, while the SQL still reads the contract's relation.
  The files of `--data-tests` read the contract's relation as well. A model of the
  user's own project with the name of a package model takes over its `ref()` in
  the same way, and the tests of `--model-checks` for that model then read the
  user's.
  Setting the root project's `require_ref_searches_node_package_before_root`
  flag makes dbt search the package first, for `source()` as for `ref()`, and
  these tests then read the package's model.
- **Overrides.** A dbt `overrides:` of an exported source makes lineage
  follow the override, while the SQL and the files of `--data-tests` keep reading
  the contract's relation.
- **Properties.** The generated YAML is the one properties entry that dbt
  allows per model; users add their own checks as singular tests.
- **Physical names.** R8b judges every column the contract names for a read
  relation, read by the statement or not.
- **Text constants** with a brace, a quote, a percent sign or any other character
  outside [the plain ones](project-cli-json-v2.md#text-literals) reach the SQL as
  octal `E'\NNN'` escapes, so an author's `{{` in a Text literal is written as
  `E'\173\173'` and dbt never renders it.
