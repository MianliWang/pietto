<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/MianliWang/pietto/fdd93dec6cb4ed1db44b774f0ac4c1ce40d1daaf/docs/assets/brand/pietto-horizontal-transparent-on-dark.svg">
  <img alt="Pietto" src="https://raw.githubusercontent.com/MianliWang/pietto/fdd93dec6cb4ed1db44b774f0ac4c1ce40d1daaf/docs/assets/brand/pietto-horizontal-transparent.svg" width="320">
</picture>

# Pietto

[![CI](https://github.com/MianliWang/pietto/actions/workflows/ci.yml/badge.svg)](https://github.com/MianliWang/pietto/actions/workflows/ci.yml)
![Python 3.13 and 3.14](https://img.shields.io/badge/Python-3.13%20%7C%203.14-3776AB?logo=python&logoColor=white)
![Package version 0.2.6](https://img.shields.io/badge/package-0.2.6-6f42c1)

Readable, typed SQL authoring with deterministic compilation and fail-closed
guardrails for hand-written or AI-generated Pietto programs.

Pietto is a small, typed language for writing SQL queries. It reads like
Python: blocks use `:` and indentation, and `None`, `True` and `False` mean
what they mean in Python. `pietto check` reports unknown fields, type errors
and aggregates that a JOIN could count twice before any database sees the
query, and `pietto emit-sql` writes plain PostgreSQL or MySQL SQL that you run
with the tools you already use. An unsupported or unproven query shape is an
error, never guessed SQL. Pietto checks the program, not the intent or the
data in your database: review the emitted SQL and validate its results for
your deployment.

The compiler has no runtime evaluation, database connection, transaction
management, scheduler, or arbitrary I/O language features. The compiler and
the `pietto` command never connect to a database; database access is
available only from the explicit Python API described below.

## Status

**Version 0.2.6, public alpha.** Before the first stable
release, upgrades can include breaking changes. The
[release notes](https://github.com/MianliWang/pietto/blob/main/docs/release-notes.md)
list those changes first. Upgrading does not migrate compiled bundles
or saved jobs. After publication, see `docs/status.md` on `main` for the
validation and publication record.
[Upgrading](https://github.com/MianliWang/pietto/blob/main/docs/upgrading.md)
lists the changes since `0.2.2` in one place, each with the release that
made it.
`0.2.4` dropped CPython 3.12 and removed the names that only the Python
implementation gave a meaning, `parse_source(...).ast`, `pietto.semantic`,
`pietto.ir`, `pietto.sql.emit_postgres_sql`, `pietto.generated` and
`pietto.indentation`, which now raise `ModuleNotFoundError`, `ImportError` or
`AttributeError`
([the removed names](https://github.com/MianliWang/pietto/blob/main/docs/release-notes.md#the-python-implementation-is-retired)).
The compiler uses `0.2.3` as the regression reference. The
[compatibility policy](https://github.com/MianliWang/pietto/blob/main/docs/spec/compatibility-policy-v1.md#before-the-first-stable-release)
describes the checks on changes, and the
[support matrix](https://github.com/MianliWang/pietto/blob/main/docs/spec/support-matrix-v1.md)
states what each platform, target and route supports; a bundle or saved job made
by other code is still refused and never migrated, a bundle with
`PIE-R1005` and a saved job with `PIE-R1009` by every call but
`inspect_job`, provided every process that imported Pietto restarts after
the installed code changes, as the policy's
[bundles and saved jobs](https://github.com/MianliWang/pietto/blob/main/docs/spec/compatibility-policy-v1.md#bundles-and-saved-jobs)
states.

## Install

Use standard CPython 3.13 or later on Linux x86-64 or aarch64 with glibc
2.28 or later, macOS arm64 11.0 or later, or Windows x86-64. Each native
wheel includes Pietto’s Rust implementation behind PyO3, DuckDB, SQLite and the
PostgreSQL and MySQL clients. Allow about 36–44 MB for the download.
An unpacked Linux x86-64 installation of `0.2.6` takes about 110 MiB
before extras.

**Pin the version.** On Python 3.12, free-threaded CPython, other Python
implementations or a platform without a matching wheel (including musl
Linux, macOS x86-64 and Windows arm64), an unpinned install may silently
select `0.2.3` or fail. A pin makes a missing wheel explicit. Install from
[PyPI](https://pypi.org/project/pietto/) into a virtual environment (where
`python` is not found, the interpreter is usually called `python3`):

```bash
python -m venv .venv
source .venv/bin/activate
pip install "pietto==0.2.6"
pietto --version
```

On Windows, activate the environment with `.venv\Scripts\activate`. With
[uv](https://docs.astral.sh/uv/), `uv pip install "pietto==0.2.6"` installs into the
active virtual environment, and `uv tool install --python 3.13 "pietto==0.2.6"` installs
the `pietto` command in an environment of its own.
The compiler and CLI are verified with CPython 3.13 and 3.14 on Linux
x86-64. Windows x86-64 support covers the CLI (`check`, `emit-sql`, `fmt`,
`explain` and `lsp`) and `pietto.compiler` on CPython 3.13 only. CI also
tests the Windows wheel on 3.14, which remains unverified. No execution route,
saved result, job or extra is qualified on Windows. The `sqlite_file` route refuses there (PIE-R2002); the PostgreSQL
routes refuse an attempt before it connects, after the refused environment
variables and the pins, since Windows has no null device to name in libpq's
file options (`postgres_rows` PIE-R3999 `EXECUTION_NULL_DEVICE`,
`postgres_adbc` PIE-R2003); the workspace and saved-result names need
`fcntl`, which Windows CPython lacks, and `create_reference_sink` refuses
(PIE-R1009); `mysql_rows` and `duckdb_arrow` are not refused.
The version's
[GitHub release](https://github.com/MianliWang/pietto/releases) attaches the
four wheels with `SHA256SUMS`; there is no sdist
([checking them](https://github.com/MianliWang/pietto/blob/main/docs/project-package.md#installing-a-release)).

The compiler and CLI need only the core package. The optional extras serve the
Python APIs, and several combine in one install, for example typed Arrow
results with pandas and NumPy output:

```bash
pip install "pietto[arrow,interop-pandas,interop-numpy]==0.2.6"
```

| Extra | For |
| --- | --- |
| `pietto[arrow]` | typed Arrow results, and saved results without a database driver |
| `pietto[execute-postgres]` | the `postgres_rows` route |
| `pietto[execute-mysql]` | the `mysql_rows` route |
| `pietto[execute-postgres-adbc]` | the `postgres_adbc` route |
| `pietto[execute-duckdb]` | the `duckdb_arrow` route |
| `pietto[arrow,interop-pandas]` | `pietto.interop.to_pandas` |
| `pietto[arrow,interop-polars]` | `pietto.interop.to_polars` |
| `pietto[arrow,interop-numpy]` | `pietto.interop.to_numpy` |
| `pietto[arrow,interop-scipy]` | `pietto.interop.to_scipy_csr` and, from `0.2.7`, `to_scipy_coo` |
| `pietto[arrow,interop-matplotlib]` | `pietto.interop.plot_line` and `plot_scatter` |

Each extra pins exact versions
([execution install](https://github.com/MianliWang/pietto/blob/main/docs/execution.md#install)),
and every execution extra includes the Arrow pin. An `interop-*` extra pins
only its target library and installs no PyArrow, so install it beside
`arrow`, as the table shows
([Python interoperability](https://github.com/MianliWang/pietto/blob/main/docs/interop.md#installing)).
Installing an extra never selects a route, grants execution, opens a source or
qualifies storage.

## Quick start

Save this as `shop.pietto`:

```pietto
shape Customer:
    id: Int
    name: Text
    email: Text | None
    customer_key = unique(id)

shape Order:
    id: Int
    customer_id: Int
    amount: Int

source customers: Customer = postgres.table("shop.customers")

source orders: Order = postgres.table("shop.orders")

relationship PlacedBy(order: Order, customer: Customer):
    order.customer_id == customer.id

# Every customer, with the number and total amount of their orders.
query customer_totals:
    from customers
    let order = orders
    left join order on PlacedBy(order, customers)
    group by customers.id, customers.name
    select:
        customer_id = customers.id
        name = customers.name
        order_count = count(order.id)
        total_amount = sum(order.amount)

# Customers we can email who have not ordered yet.
query customers_to_invite:
    from customers
    where:
        email is not None
        not any(PlacedBy(order, customers) for order in orders)
    select:
        id
        name
        email
```

- A `shape` lists the fields of a row. `Text | None` may be None (SQL `NULL`);
  a bare type such as `Int` never is. `customer_key = unique(id)` declares that
  no two customers share an `id`.
- A `source` gives a shape to a database table: `"shop.customers"` is the
  table `customers` in the schema `shop`. A `relationship` is a reusable row
  predicate.
- `customer_totals` keeps every customer, including one without orders (a
  LEFT JOIN). Grouping by the customer's declared unique key lets `check`
  prove that the aggregates do not read rows the JOIN may repeat; an
  aggregate it cannot prove is refused with `PIE-S2381`.
- `customers_to_invite` keeps the customers that have an email address and no
  order. The lines of a `where:` block are joined with `and`.

Check the file, then write its PostgreSQL SQL:

```bash
pietto check shop.pietto
pietto emit-sql shop.pietto --dialect postgres
```

`check` prints `OK: shop.pietto`, and `emit-sql` prints:

```sql
-- customer_totals
SELECT
    "customers"."id" AS "customer_id",
    "customers"."name" AS "name",
    COUNT("order"."id") AS "order_count",
    CAST(SUM(CAST("order"."amount" AS pg_catalog.int8)) AS pg_catalog.int8) AS "total_amount"
FROM "shop"."customers" AS "customers"
LEFT JOIN "shop"."orders" AS "order" ON "order"."customer_id" = "customers"."id"
GROUP BY
    "customers"."id",
    "customers"."name";

-- customers_to_invite
SELECT
    "id" AS "id",
    "name" AS "name",
    "email" AS "email"
FROM "shop"."customers" AS "customers"
WHERE ("email" IS NOT NULL) AND (NOT EXISTS (SELECT 1 FROM "shop"."orders" AS "_pietto_value_1" WHERE "_pietto_value_1"."customer_id" = "customers"."id"));
```

With `mysql.table` sources, `emit-sql --dialect mysql` writes MySQL SQL.
`check` does not generate SQL, so only `emit-sql --dialect X` shows that a
file emits for X: a relation that X cannot emit is refused with `PIE-B1000`,
and the other statements are kept. `check`, `explain` and `emit-sql` take
`--format json`, and for one file `--check-mode loose`, `checked` (the
default) or `strict`; `pietto --help` lists every command.

## Review the rows before running SQL

In `customer_totals`, one customer can have several orders. If that
customer has a credit limit of 100 and two orders, summing the credit
limit across the joined rows would give 200. Add `credit: Int` to
`Customer` and replace `sum(order.amount)` with `sum(customers.credit)`.
Pietto refuses the repeated amount with `PIE-S2381`. Decide which rows
each measure should count [before aggregating](https://github.com/MianliWang/pietto/blob/main/docs/style.md).

To count only positive orders, decide what should happen to a customer
with no qualifying order.

| Intent | Change to the original query | Result |
| --- | --- | --- |
| Keep every customer | Append `and order.amount > 0` to the LEFT JOIN condition | Zero matching orders gives a count of zero and a NULL sum |
| Keep only customers with qualifying orders | Use `inner join` and add `where order.amount > 0` | The customer disappears |
| Review an ambiguous edit | Leave `left join` and add the same WHERE | `PIE-S2383` warns that the filter drops unmatched rows |

## What works now

[Capabilities by mode and target](https://github.com/MianliWang/pietto/blob/main/docs/capabilities.md)
shows, for each feature family, what `check` and `emit-sql` do in a single
file and in a project, on PostgreSQL and on MySQL; the
[language reference](https://github.com/MianliWang/pietto/blob/main/docs/language.md)
gives every rule and limit.

**Single files** (`check FILE`, `emit-sql FILE`, `fmt`, `explain FILE`):

- Shapes, sources, tables and queries with `where`, `let` values, `select`,
  `order by` and `limit`; `group by`, `having` and aggregates; ranking,
  navigation and aggregate windows; `qualify`; and scalar `def` functions,
  which expand at compile time.
- INNER, LEFT, RIGHT, FULL and CROSS JOINs, `asof left join` and
  `asof inner join`, `any(...)` and `not any(...)` filters, and reusable
  `relationship` predicates, within the
  [single-file JOIN limits](https://github.com/MianliWang/pietto/blob/main/docs/language.md#single-file-joins).
  An aggregate over JOIN rows must be one that `check` proves free of JOIN
  fan-out.
- On `main` after `0.2.6`, PostgreSQL single files can use
  [typed VALUES and local relations](https://github.com/MianliWang/pietto/blob/main/docs/language.md#typed-values-and-local-relations-in-a-single-file)
  and select distinct `Int` columns from one typed source.
- `pietto fmt` formats a file. `pietto explain FILE` prints semantic
  metadata for files within its scope, which excludes JOINs, typed
  VALUES and local relation blocks.
- SQLite: `emit-sql FILE --dialect sqlite` writes SQLite SQL for a
  flat subset of one-table files, as text or CLI JSON v1, qualified on one
  measured SQLite build, and `emit-sql --project ... --dialect sqlite`
  writes the same forms, with query parameters, for a project table or query
  that reads one `sqlite.table` source or joins such sources, which the
  read-only `sqlite_file` execution route, alpha, runs over a caller's file on
  Linux x86-64 with the measured build
  ([SQLite single files](https://github.com/MianliWang/pietto/blob/main/docs/capabilities.md#sqlite-single-files),
  [SQLite file route](https://github.com/MianliWang/pietto/blob/main/docs/execution.md#sqlite-file-route)).
  `0.2.0` and `0.2.1` carry only the single-file SQL; `0.2.2` adds
  project mode and the `sqlite_file` route over one source; `0.2.3` adds
  JOINs of sources, range-proved `Int` arithmetic and windows.

**Projects**, a directory with a `pietto.toml` of `schema_version = 2`
(from `0.2.5` also 4):

- Modules that `import` and `export` declarations, `def` functions and
  relationships included; `check --project` and `fmt --project` cover every
  module.
- Broader `select distinct` support, `union all` and the other set
  operations, relation blocks with `capture`, relation reads (`x in name`,
  `exists name`, `scalar name.f`), query header parameters, `generate_series`,
  and nested results with `collect` and `unnest`.
- `emit-sql --project` compiles one table or query, or all of them with
  `--all`, against an emission contract (see Project SQL emission below).
  `--all --output DIR` writes files on supported Linux filesystems and, from
  `0.2.3`, on Windows; elsewhere, macOS
  included, use batch stdout, a single `--output FILE` or
  `pietto.compiler.compile_all_sql(...)`.
- `explain --project` lists the output columns of every table and query.
- From `0.2.5`, a package-root project (`schema_version = 4`): the
  commands above, `pietto lsp` and `compile_query` check its root package
  and the pinned local packages it depends on as one set of modules, and
  emit, list and format only the root package's own; a module imports from a
  direct dependency with a `package:` target
  ([compiling a package-root project](https://github.com/MianliWang/pietto/blob/main/docs/project-package.md#compiling-a-package-root-project)).
- On `main` after `0.2.6`,
  [`pietto capabilities`](https://github.com/MianliWang/pietto/blob/main/docs/spec/capability-report-v1.md)
  reports whether a schema-version-2 project checks and whether a selected
  query emits SQL under a PostgreSQL or MySQL emission contract.

**PostgreSQL first, MySQL behind.** New forms reach PostgreSQL first; until a
form reaches MySQL, it fails closed with a deterministic diagnostic.

- Single files emit these forms for both dialects, with the exceptions that
  the capabilities page lists, such as `first`, `last` and `string_agg`,
  which only PostgreSQL emits.
- Project SQL on PostgreSQL emits every feature family of the capabilities
  page, some within limits that the page states. A few forms that
  `check --project` accepts, such as `matches(...)` and `Decimal` division,
  are BLOCKED on both dialects.
- Project SQL on MySQL emits the common core: filters, grouping with `count`,
  `min`, `max` and `avg`, ranking and navigation windows, `qualify`, INNER,
  LEFT, RIGHT, CROSS and `asof` JOINs, DISTINCT, set operations, relation
  blocks, and query parameters of type `Bool`, `Int`, `Float` and `Text`.
  Other forms are BLOCKED with a typed reason, among them FULL JOIN, typed
  `values(...)`, `generate_series` and nested results; `sum` of an `Int`,
  `Float` arithmetic on a field, aggregate windows and several other forms
  emit only in the shapes that the capabilities page lists.

**Editors and Python.** From the freeze release `0.2.3` these interfaces
change only as the
[compatibility policy](https://github.com/MianliWang/pietto/blob/main/docs/spec/compatibility-policy-v1.md)
allows, except the editor features, the DuckDB and SQLite routes and saved
results, relay, jobs and R2, which stay alpha, each under its own clause.

- `pietto lsp` gives editors diagnostics, hover, go-to-definition, document
  and workspace symbols, links on import paths, formatting of the open buffer
  and completion of keywords, builtin names and the names a file writes; the
  Pietto extension for VS Code uses it
  ([editor support](https://github.com/MianliWang/pietto/blob/main/docs/editor-lsp.md)).
- `pietto.compiler.compile_sql(...)` and `compile_all_sql(...)` return the
  `emit-sql --project ... --format json` document as bytes, without a
  subprocess
  ([Python compile API](https://github.com/MianliWang/pietto/blob/main/docs/spec/python-compile-api-v1.md)).
- `pietto.execution` runs a compiled project query through the
  `postgres_rows` or `postgres_adbc` route (PostgreSQL 18.6) or the
  `mysql_rows` route (MySQL 8.4.12), with explicit access and a deployment
  premise, and returns typed Arrow batches with the attempt's factual terminal
  state. It never accepts SQL text. It also offers local saved-result
  workflows (alpha); for these routes its qualified native profile is CPython
  3.13.13 on Linux x86-64
  ([execution](https://github.com/MianliWang/pietto/blob/main/docs/execution.md)).
- A local analysis path on DuckDB (alpha): `execute(route="duckdb_arrow")`
  is a read-only executor of one query over Arrow tables that the
  program supplies, run in process on DuckDB `2.0.1` with the
  `execute-duckdb` extra (the published `0.2.2` selects `duckdb==2.0.0`).
  It runs one query of an explicit-module project
  that reads `duckdb.arrow("key")` sources of `Int`, `Text`, `Bool`,
  finite `Float`, `Date`, `Timestamp` and `Decimal(p, s)` fields with `p`
  at most 38, joined by `inner` and `left` JOINs on equalities of fields:
  a direct projection, or `group by` with
  `count`, `sum`, `min` and `max` and a `having`, filtered by comparisons
  with literals and query parameters joined by `and` and `or`, a `where`
  also with `not`, with `order by` and `limit`, and with `Int` and `Float`
  arithmetic in the final projection. Other JOINs, other computed values
  and other aggregates are BLOCKED, and an input table of more than
  1,048,576 rows, or inputs whose columns named by the sources' fields
  measure more than 256 MiB together (read by the query or not), are
  refused. It is qualified
  only with CPython 3.13 on Linux x86-64 with glibc 2.28 or later
  ([DuckDB local path](https://github.com/MianliWang/pietto/blob/main/docs/capabilities.md#duckdb-local-path)).
  `0.2.0` and `0.2.1` carry only the projection with one `Int` parameter
  comparison, over at most 65,536 rows and 16 MiB; the rest is Phase79's
  second slice, its first tier and its second tier, which `0.2.2` adds
  ([roadmap](https://github.com/MianliWang/pietto/blob/main/docs/roadmap.md#third-dialect)).
- `pietto.interop` turns one open `ResultBatch` into a pandas or
  Polars DataFrame, a NumPy array, a SciPy CSR or, from `0.2.7`, COO array or
  a Matplotlib line or scatter on the caller's Axes, keeping values exactly in
  the types and null forms that the guide maps; every other field is refused
  ([Python interoperability](https://github.com/MianliWang/pietto/blob/main/docs/interop.md)).

## Project SQL emission

`emit-sql --project` compiles a `table` or `query` of an explicit-module
project into the versioned `pietto.sql-emission.v1` JSON artifact
(`pietto.sql-emission.v2` for a VERIFIED query with header parameters, see
[project CLI JSON v2](https://github.com/MianliWang/pietto/blob/main/docs/spec/project-cli-json-v2.md#emit-sql-result))
for one selected dialect. The physical relation and column names, storage types and
value premises come from an emission contract that you write for your
database; the compiler never connects to it.

```text
demo-emit/
├── pietto.toml
├── main.pietto
└── contract.json
```

`pietto.toml`:

```toml
schema_version = 2

[sources]
include = ["*.pietto"]
```

`main.pietto`:

```pietto
shape Item:
    id: Int
    label: Text

source items: Item = postgres.table("fixture.items")

table active_items:
    from items
    select:
        id
        label
```

`contract.json` maps the logical source `items` to the physical relation
`fixture.items` and each field to its column and representation:

```json
{
  "format": "pietto.emission-contract.v1",
  "target": {"family": "postgres", "release": "18.6"},
  "sources": [{
    "selector": {"module": "main.pietto", "kind": "source", "name": "items"},
    "relation": {"namespace": "fixture", "name": "items"},
    "scan": "relation_rows",
    "fields": [
      {"ordinal": 0, "name": "id", "column": "item_id",
       "representation": {"storage": {"kind": "pg_int8"}, "nullable": false,
                          "domain": {"kind": "int_range", "min": "0", "max": "100"}}},
      {"ordinal": 1, "name": "label", "column": "item_label",
       "representation": {"storage": {"kind": "pg_text"}, "nullable": false,
                          "domain": {"kind": "text", "max_characters": 64,
                                     "encoding": "UTF8", "collation": "C",
                                     "padding": "NO PAD"}}}
    ],
    "premises": [
      {"key": "row_domain_matches", "scope": "source", "value": true},
      {"key": "read_only_object", "scope": "source", "value": true}
    ]
  }],
  "environment": [
    {"key": "client_encoding", "scope": "statement", "value": "UTF8"},
    {"key": "operator_environment", "scope": "statement", "value": "builtin_only"}
  ]
}
```

`pietto check --project demo-emit` checks the project. Emit the artifact as
JSON on stdout (the contract path is relative to the project root):

```bash
pietto emit-sql --project demo-emit --module main.pietto --kind table \
    --name active_items --dialect postgres --emission-contract contract.json
```

Show the readable presentation on stdout and atomically write the same JSON
artifact to a file:

```bash
pietto emit-sql --project demo-emit --module main.pietto --kind table \
    --name active_items --dialect postgres --emission-contract contract.json \
    --format text --output active_items.sql-emission.json
```

Exit codes are `0` for a VERIFIED artifact, `1` for BLOCKED and `2` for
INPUT_REJECTED; a failure carries no candidate SQL. On PostgreSQL, SQL that
needs named stages (a `WITH` clause), for example for `where`, `group by`, a
JOIN or a set operation, also needs the statement premise
`{"key": "identifier_case", "scope": "statement", "value": "quoted_exact"}`
in `environment`.
[Project SQL emission](https://github.com/MianliWang/pietto/blob/main/docs/project-package.md#project-sql-emission)
lists every premise with its PostgreSQL and MySQL values and the forms that
project emission refuses, gives a MySQL contract and describes `--all`, and
the
[worked example](https://github.com/MianliWang/pietto/blob/main/docs/worked-example.md)
builds a larger project step by step.

## Check a query before generating SQL

On `main` after `0.2.6`, try the preceding project with
`query active_items:` in place of `table active_items:` in `main.pietto`.
Leave the source, selection and contract unchanged. The capability report
takes a query, while SQL emission accepts both kinds.

```bash
pietto check --project demo-emit
pietto capabilities --project demo-emit --module main.pietto --kind query --name active_items --dialect postgres --emission-contract contract.json
pietto emit-sql --project demo-emit --module main.pietto --kind query --name active_items --dialect postgres --emission-contract contract.json
```

Look for `check.ok` equal to `true` and `sql_emission.status` equal to
`VERIFIED`. The [report](https://github.com/MianliWang/pietto/blob/main/docs/spec/capability-report-v1.md)
leaves execution and result reading as `unknown`. Review the SQL and
confirm the contract against your deployment. In CI, check the exit
status of each command and keep the report beside the SQL for review.

## Roadmap

The [roadmap](https://github.com/MianliWang/pietto/blob/main/docs/roadmap.md)
assigns future work to phases, and each phase sets its own scope when it
starts; none of it is a promise or a date.

| Release | Planned |
| --- | --- |
| `0.2.7` | SciPy sparse COO output: `pietto.interop.to_scipy_coo` (Phase86) |
| later `0.2.x` | Other work from Phases 84 to 89 includes packages fetched by pin from a folder or over HTTPS, export to dbt and Cube, exact sharing of dependencies, run-time checks of declared keys and the compile-time optimizer's first rewrites. A dbt to Pietto migration tool is planned after the export |

The editor extension ships on its own schedule. Showing the CLI's query
capability report in the editor remains future work.

## Documentation

- [Language reference](https://github.com/MianliWang/pietto/blob/main/docs/language.md)
- [Style](https://github.com/MianliWang/pietto/blob/main/docs/style.md)
- [A worked example](https://github.com/MianliWang/pietto/blob/main/docs/worked-example.md)
- [Capabilities by mode and target](https://github.com/MianliWang/pietto/blob/main/docs/capabilities.md)
- [Project and package](https://github.com/MianliWang/pietto/blob/main/docs/project-package.md)
- [Execution](https://github.com/MianliWang/pietto/blob/main/docs/execution.md)
- [Python interoperability](https://github.com/MianliWang/pietto/blob/main/docs/interop.md)
- [Editor support](https://github.com/MianliWang/pietto/blob/main/docs/editor-lsp.md)
- [Release notes](https://github.com/MianliWang/pietto/blob/main/docs/release-notes.md)
- [Upgrading](https://github.com/MianliWang/pietto/blob/main/docs/upgrading.md)
- [Roadmap](https://github.com/MianliWang/pietto/blob/main/docs/roadmap.md)
- [Development](https://github.com/MianliWang/pietto/blob/main/docs/development.md)

Current public contracts, beside the language,
project and package, execution, interoperability and editor guides above:
[compatibility policy](https://github.com/MianliWang/pietto/blob/main/docs/spec/compatibility-policy-v1.md),
[support matrix](https://github.com/MianliWang/pietto/blob/main/docs/spec/support-matrix-v1.md),
[CLI JSON v1](https://github.com/MianliWang/pietto/blob/main/docs/spec/cli-json-v1.md),
[diagnostics](https://github.com/MianliWang/pietto/blob/main/docs/spec/diagnostics.md),
[project JSON v2](https://github.com/MianliWang/pietto/blob/main/docs/spec/project-cli-json-v2.md),
[query capability report v1](https://github.com/MianliWang/pietto/blob/main/docs/spec/capability-report-v1.md),
[semantic metadata artifact v1](https://github.com/MianliWang/pietto/blob/main/docs/spec/semantic-metadata-artifact-v1.md),
[configuration](https://github.com/MianliWang/pietto/blob/main/docs/spec/pietto-config-v1.md),
[golden fixtures](https://github.com/MianliWang/pietto/blob/main/docs/spec/golden-fixture-policy-v1.md),
[relation column view](https://github.com/MianliWang/pietto/blob/main/docs/spec/project-relation-columns-v1.md),
[Python compile API](https://github.com/MianliWang/pietto/blob/main/docs/spec/python-compile-api-v1.md),
[DuckDB Arrow route](https://github.com/MianliWang/pietto/blob/main/docs/spec/duckdb-arrow-route-v1.md),
[SQLite project mode](https://github.com/MianliWang/pietto/blob/main/docs/spec/sqlite-project-v1.md),
[LSP diagnostics v1](https://github.com/MianliWang/pietto/blob/main/docs/spec/lsp-diagnostics-v1.md)
and [LSP editor facts v1](https://github.com/MianliWang/pietto/blob/main/docs/spec/lsp-editor-facts-v1.md);
the compatibility policy lists the
[surfaces that stay alpha](https://github.com/MianliWang/pietto/blob/main/docs/spec/compatibility-policy-v1.md#alpha-surfaces).

## Install from a checkout

To work on Pietto itself, use the repository's locked `uv` environment and
prefix the commands above with `uv run`; `scripts/validate.py` runs the full
local validation:

```bash
uv sync --locked
uv run pietto --help
uv run python scripts/validate.py
```

To try an extra, build the native wheel (this needs the Rust toolchain that
`rust-toolchain.toml` pins and a C/C++ compiler) and install it with the
extra into a separate environment:

```bash
uv build --wheel
uv venv /tmp/pietto-arrow
uv pip install --python /tmp/pietto-arrow/bin/python "$(ls ./dist/pietto-*-cp313-abi3-*.whl)[arrow]"
```

## License

Pietto is released under the
[MIT License](https://github.com/MianliWang/pietto/blob/main/LICENSE).
Third-party material in the wheels and the source archive is listed
in [THIRD_PARTY_NOTICES.md](https://github.com/MianliWang/pietto/blob/main/THIRD_PARTY_NOTICES.md),
with the original license texts in
[LICENSES/](https://github.com/MianliWang/pietto/tree/main/LICENSES).
The Pietto logo artwork in `docs/assets/brand/` is © Mianli Wang, all rights
reserved, and is not covered by the MIT License that applies to the code.
