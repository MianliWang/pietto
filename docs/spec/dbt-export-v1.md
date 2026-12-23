# Pietto dbt Export v1

## Status

Alpha. `pietto export-dbt` turns a PostgreSQL project's
VERIFIED tables and queries and its emission contract into a new dbt
package: one dbt model per selected statement, whose SQL is the statement's
VERIFIED PostgreSQL SQL byte for byte, with its source lineage and an
enforced column contract. Pietto writes files only. dbt, its profile, the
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

## Command

```text
pietto export-dbt --project ROOT --emission-contract FILE --prefix NAME --output DIR
                  [--set NAME=VALUE] [--model-checks]
                  [--module LOGICAL_MODULE] [--kind {table,query}] [--name NAME]
```

- It runs the steps of `pietto emit-sql --project ROOT --all` with
  `--dialect postgres` and `--literal-policy preserve` fixed: the `--output`
  checks, the project load, the contract read (a contract whose target is
  not `postgres` fails as `emission_contract_schema`), the selectors, an
  exact AND filter over the module-level tables and queries (with
  `schema_version = 4`, the root package's), and each owner's emission in
  authority order, the project compiled once. It builds no batch JSON and
  takes no `--format`, `--dialect` or `--literal-policy`. `--set` changes a
  [constant](../language.md#constants-in-projects) as it does for
  `emit-sql --project`; the models hold the value in their SQL, and no other
  file of the package names it.
- `--prefix` is required. It names the dbt project and prefixes every model
  and every source ([names](#names)).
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
  (`1 model`, `1 source table` in the singular), and stderr nothing. On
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

## Output tree

```text
DIR/models/<model>.sql            one per model
DIR/models/_pietto_models.yml
DIR/models/_pietto_sources.yml
DIR/dbt_project.yml               written last: the completion point
```

DIR must be a new path. The command creates DIR and `DIR/models`
exclusively, owner-only, with the writer and the rules of batch
`--output DIR`, and writes `dbt_project.yml` last. A DIR without
`dbt_project.yml` is incomplete; dbt does not load it.

**Bytes.** The sources, contract, `--set` values, selectors, prefix and `--model-checks`
setting determine the tree. It uses UTF-8 without a byte order mark, LF line ends,
two-space block YAML (but for the flow sequence of the dbt bound and an
empty `order_by: []` or `sources: []`), a fixed key order, and no
timestamp, path, digest or Pietto version. Every YAML string is
double-quoted with only `\"` and `\\` escaped; characters that YAML or
dbt's Jinja would read otherwise are refused, never escaped (R11). Two runs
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
WITH "p0" ("c0", "c1") AS (SELECT "s0"."id" AS "c0", "s0"."name" AS "c1" FROM "sales"."orders" AS "s0") SELECT "t0"."c0" AS "id", "t0"."c1" AS "name" FROM "p0" AS "t0"
```

dbt evaluates Jinja inside SQL comments when it parses a model, so it
records the source edges, while the statement it runs after rendering the
comments is the VERIFIED one.

**`models/_pietto_models.yml`**, one entry per model in authority order:

```yaml
models:
  - name: "shop_recent_orders"
    description: "Rows of the Pietto-verified SQL. Order by placed_at desc, then order_id asc to read them in its order; rows equal on every key have no promised order, and which tied rows the LIMIT keeps is PostgreSQL's choice."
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
              nulls: "first"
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
models' `depends_on` lines (`sources: []` when no model reads one):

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

A source table lists no columns and no tests.

## Mapping

| Pietto fact | dbt construct |
| --- | --- |
| A selected `table` or `query` whose PostgreSQL emission is VERIFIED | model `<prefix>_<name>`; `config.meta.pietto` holds its `module`, `kind` and `name` |
| Its `sql` | the model SQL, verbatim, after its `depends_on` lines |
| The relations its plan reads, which equal the physical relations its SQL names | the `depends_on` lines, one per distinct relation |
| Its output columns, by ordinal | `columns[].name` (the label), `quote: true` |
| Each output column's storage | `columns[].data_type` (below); `config.contract.enforced: true` |
| Its final ORDER BY keys | `config.meta.pietto.order_by` and the `description` sentence |
| The contract `relation.namespace` of a relation that some model reads | source `<prefix>_<namespace>`, `schema: "<namespace>"`, every `quoting` key `true` |
| The contract `relation.name` of such a relation | the source table's `name` and `identifier` |
| Several Pietto sources on one physical relation | one source table |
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
| `pg_numeric(p, s)` | `numeric(p,s)` |
| `pg_timestamp` (fractional seconds 6) | `timestamp without time zone` |
| `pg_date` | `date` |
| `pg_uuid` | refused (R4): dbt-postgres has no type code for `uuid`, so every contracted build of such a model fails under `--warn-error` |
| `pg_column_arrays_v1` (a `collect` carrier) | refused (R3) |

A column that reads a `varchar` or `char(n)` column of a source has the storage
`pg_text` ([`Text` storages](../project-package.md#text-storages)). A `view`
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
  `nulls` is `last` for `asc` and `first` for `desc`, PostgreSQL's default,
  which the SQL keeps by writing no NULLS clause.
- The `description` says that the rows are those of the Pietto-verified SQL,
  how to read them in its order, that rows equal on every key have no
  promised order, and, for a LIMIT, that which tied rows the LIMIT keeps is
  PostgreSQL's choice:
  `Rows of the Pietto-verified SQL. Order by <label> <direction>, then ...
  to read them in its order[, comparing text keys in the C collation]; rows
  equal on every key have no promised order[, and which tied rows the LIMIT
  keeps is PostgreSQL's choice].` The collation clause appears when a key is
  a `pg_text` column: PostgreSQL orders the SQL's text by the contract's
  `C` collation, while a `table` model's text columns take the database's
  default collation, so a reader of a table writes `COLLATE "C"`.
- A LIMIT without ORDER BY exports with `order_by: []` and the description
  `Rows of the Pietto-verified SQL. Which rows the LIMIT keeps is
  PostgreSQL's choice at each build.`, as at each direct run.
- A key that is identified with no output column, such as `order by name`
  beside `select id`, or with several, such as `order by id` beside
  `select a = id, b = id`, refuses the statement (R2): a dbt reader could
  not order by it, and none of several is chosen.
- With `select id`, a key such as `order by -id` also triggers R2 because
  the output omits the computed value. Use `select opposite = -id` and
  `order by opposite` to expose the sort key under its own name.

## Names

- **Prefix.** `--prefix` names the dbt project and prefixes every model and
  source, so the package does not clash with the user's own names, which
  Pietto cannot see.
- **Models** are named `<prefix>_<name>` and must match
  `^[a-z][a-z0-9]*(_[a-z0-9]+)*$` and be at most 51 bytes: lowercase, no
  `__`, never quoted downstream. Another name is refused, never folded or
  renamed (R7a, R12). Users copy these names into `ref()`.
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
presentation, and a VERIFIED one its refusals in rule order. The rules
below judge the models that VERIFIED statements would become; the tree
limit and the writer come last. A refusal tied to a statement is
`dbt_statement`, exit `1`, naming it as `<kind> <name> in <module>`; one
tied to `--prefix` or the emission contract is `dbt_input`, exit `2`. When
both classes occur the exit is `2`.

| # | Rule | Kind | Exit | Text |
| --- | --- | --- | ---: | --- |
| R1 | The statement reads query header parameters, which dbt cannot bind | `dbt_statement` | 1 | `<kind> <name> in <module> reads query header parameters, which a dbt model cannot bind.` |
| R2 | A final ORDER BY key identified with no output column, or with several | `dbt_statement` | 1 | `<kind> <name> in <module> orders by a key that is not exactly one of its output columns, which a dbt model cannot name.` |
| R3 | A `collect` column, whose `pg_column_arrays_v1` carrier spans several SQL columns that only Pietto reassembles | `dbt_statement` | 1 | `<kind> <name> in <module> has collect column <label>, whose carrier only Pietto reassembles.` |
| R4 | A column storage that no spelling above qualifies (`pg_uuid`) | `dbt_statement` | 1 | `<kind> <name> in <module> has column <label> of storage <storage>, which export-dbt does not qualify.` |
| R5 | `{{`, `{%` or `{#` in the SQL. PostgreSQL Text constants are octal `E'...'` strings and labels are ASCII identifiers, so an opener reaches the SQL only through a physical name, which R8b and R11b refuse too | `dbt_statement` | 1 | `<kind> <name> in <module> has a Jinja opener in its SQL.` |
| R6 | The relations named in the SQL differ from those the plan reads (an internal fault) | `dbt_statement` | 1 | `<kind> <name> in <module>: the relations its SQL names differ from the sources its plan reads.` |
| R7a | The model name `<prefix>_<name>` fails `^[a-z][a-z0-9]*(_[a-z0-9]+)*$` | `dbt_statement` | 1 | `<kind> <name> in <module> becomes model <model>, which is not a lowercase snake-case name.` |
| R7b | `--prefix`, or the source name `<prefix>_<namespace>` of a read namespace, fails it | `dbt_input` | 2 | `prefix <value> is not a lowercase snake-case name.` / `source name <value> is not a lowercase snake-case name.` |
| R8a | A label is not an ASCII identifier, or equals another label of its statement under ASCII case folding | `dbt_statement` | 1 | `<kind> <name> in <module> has label <label>, which is not an ASCII identifier.` / `<kind> <name> in <module> has labels <label> and <other>, equal under case folding.` |
| R8b | A physical name of a read relation (its namespace, its name, or a column the contract names for it) is not an ASCII identifier (`[A-Za-z_][A-Za-z0-9_]*`), or equals another of its scope under ASCII case folding | `dbt_input` | 2 | `<what> <value> is not an ASCII identifier.` / `<what> <value> equals <other> under case folding.` |
| R9 | Two or more VERIFIED statements give one model name | `dbt_statement` | 1 | `<kind> <name> in <module>, ... all become model <model>.` |
| R10 | A model name, `<model>__dbt_tmp` or `<model>__dbt_backup` equals, under ASCII case folding, a relation name that the contract describes, in any namespace, read or not | `dbt_statement` | 1 | `<kind> <name> in <module> becomes model <model>, which dbt would build over relation <namespace>.<relation> of the emission contract.` |
| R11a | A YAML string from a declaration (module path, name, label) holds a refused character: a C0 or C1 control (U+0085 included), DEL, U+2028, U+2029, U+FEFF, U+FFFE, U+FFFF or a lone surrogate, or a Jinja opener | `dbt_statement` | 1 | `<kind> <name> in <module>: <what> <value> contains <class>, which export-dbt does not write.` |
| R11b | The same, in `--prefix` or a physical name of a read relation | `dbt_input` | 2 | `<what> <value> contains <class>, which export-dbt does not write.` |
| R12 | A model name longer than 51 bytes (PostgreSQL's 63 less dbt's longest suffix, `__dbt_backup`) | `dbt_statement` | 1 | `<kind> <name> in <module> becomes model <model>, which is longer than 51 bytes.` |
| R13 | The tree exceeds 64 MiB, measured on every file's bytes before DIR is created | `batch_output_limit` | 2 | `The dbt package exceeds the 64 MiB output limit; narrow the exact selectors.` |

`<what>` is `prefix`, `namespace`, `relation` or `column` (a relation shown
as `<namespace>.<relation>`, a column as `<namespace>.<relation>.<column>`)
for `dbt_input`, and `module path`, `name` or `label` for R11a; `<class>` is
`U+XXXX` for a character, or the opener itself. A statement's refusals come
in table order, R8a's labels by ordinal, R9 at the bucket's first member
and R10 once per relation in contract order.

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
  The rule excludes sets and unnest. If two aliases directly project
  the same key, both get the test under their own names. A composite
  key says nothing about either column alone.

Run `dbt build` after reviewing the generated files and your profile.
Empty models can pass these tests. A passing test on the result of a
join cannot prove source key uniqueness, a relationship, the input domain,
or the read assumptions in the contract. The existing qualification
receipt covers the default export.

## Not exported

- No source column tests, `relationships` or `accepted_values` tests.
- No materialization, index, constraint, grant or profile configuration.
- No substitution of a materialized dbt model into a query body.
- No docs blocks, exposures, semantic models or metrics.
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
  collation, while the SQL compares text in the contract's `C` collation:
  values and equality stay the same under a deterministic collation, but
  ordering and `<`, `>`, `min` and `max` over such a column follow the
  default collation unless the reader writes `COLLATE "C"`.
- **Run modes.** `--empty` and `--sample` limit only relations that
  `ref()` and `source()` render. These models name their physical relations
  in their SQL, so such a run scans the full sources and `table` writes full
  tables.
- **Name shadowing.** dbt resolves a package model's `source()` in the root
  project first. A source of the user's own project named
  `<prefix>_<namespace>` with a table of the same name takes over that
  `depends_on` edge, while the SQL still reads the contract's relation.
  Setting the root project's `require_ref_searches_node_package_before_root`
  flag makes dbt search the package first, for `source()` as for `ref()`.
- **Overrides.** A dbt `overrides:` of an exported source makes lineage
  follow the override, while the SQL keeps reading the contract's relation.
- **Properties.** The generated YAML is the one properties entry that dbt
  allows per model; users add their own checks as singular tests.
- **Rows without an order.** A LIMIT without ORDER BY, and a LIMIT over
  rows that tie on every key, keep rows that PostgreSQL chooses at each
  build.
- **Physical names.** R8b judges every column the contract names for a read
  relation, read by the statement or not.
- **Text constants** reach the SQL as octal `E'\NNN'` escapes, so an
  author's `{{` in a Text literal is written as `E'\173\173'` and dbt never
  renders it.
