### dbt models from a PostgreSQL project (alpha)

`pietto export-dbt --project ROOT --emission-contract FILE --prefix NAME
--output DIR [--module LOGICAL_MODULE] [--kind {table,query}] [--name NAME]`
writes the selected tables and queries of a PostgreSQL project as a new dbt
package ([dbt export](../spec/dbt-export-v1.md)): one model
`<prefix>_<name>` per statement whose SQL is the statement's VERIFIED `sql`
after one `-- depends_on: {{ source(...) }}` line per relation it reads,
`models/_pietto_models.yml` with an enforced column contract and
`config.meta.pietto`, `models/_pietto_sources.yml` with the relations the
models read, and `dbt_project.yml` with
`require-dbt-version: [">=1.12.0", "<2.0.0"]`, written last. A statement
that ends in ORDER BY or LIMIT keeps it; its keys go into
`config.meta.pietto.order_by` and the model's description. The run writes
nothing on any refusal: a statement that is not VERIFIED, and every refusal
that `emit-sql --project --all` makes, print as there; the export's own
refusals print `pietto export-dbt: error: dbt_statement: ...` (exit 1) or
`dbt_input` (exit 2), among them query header parameters, an order key
outside the output, `collect` and `uuid` columns, names that are not
lowercase snake case or longer than 51 bytes, model names that dbt would
build over a relation of the contract, and characters that YAML or Jinja
would read; a tree over 64 MiB is `batch_output_limit`. It writes on Linux
and Windows and refuses on macOS with `batch_output_platform`. It is
witnessed with dbt Core `1.12.8` and dbt-postgres `1.11.0` on Linux x86-64:
a package that it writes parses offline and builds against PostgreSQL 18.6
as views and as tables, in dbt's default mode and under `--warn-error`,
each model holding the rows of its VERIFIED SQL
([support matrix](../spec/support-matrix-v1.md#features-by-target)); no
other dbt minor or materialization is verified. It exports
no data tests, no `ref()` and no other dialect, and has no JSON output or
Python API. If several sources map to a physical table that a model reads,
the exporter checks the column names from all its contract mappings in
contract order, even if the model uses only one alias. An exact repeat
names one column. A case-folding collision or a forbidden column name
refuses the export with `dbt_input` (exit 2) before writing any files.
The command, the tree and its texts are alpha. `pietto --help`
and the main parser's usage and invalid-choice messages now list
`export-dbt`.
