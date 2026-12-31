# Query capability report v1

Use `pietto capabilities` to ask whether a project checks and whether Pietto
can emit SQL for **one query** under a particular emission contract. A project
can pass checking while a MySQL FULL JOIN on an inequality prevents emission. The
report keeps these answers separate.

To try a supported query from a [checkout](../../examples/README.md#get-the-files), run

```bash
pietto capabilities --project examples/projects/mysql --module main.pietto \
    --kind query --name balances --dialect mysql --emission-contract contract.json
```

The [running balance](../../examples/projects/mysql/main.pietto) checks and
gives `sql_emission.status` of `VERIFIED`. Both `execution` and
`result_reading` still report `unknown`. Use
[`emit-sql --project`](project-cli-json-v2.md#emit-sql-result) with the same
selection for the SQL.

## Invocation

```text
pietto capabilities --project ROOT --module MODULE --kind query --name NAME \
    --dialect {postgres,mysql,duckdb,sqlite,snowflake,bigquery,trino,redshift} --emission-contract FILE \
    [--set NAME=VALUE] [--format json]
```

`--set` changes a [constant](../language.md#constants-in-projects) for the
report, as it does for `emit-sql`; a refused one is a `usage` error.

The project must use explicit modules (`schema_version = 2`). Specify a
nonempty root and give the module and contract paths relative to it.
The module path and query name must be nonempty UTF-8 strings without
NUL. Use a normalized module path with `/` separators, no drive prefix and
no empty, `.` or `..` component. The query name cannot contain `/`, `\` or
`:`.

Give each required option exactly once. JSON is the only output format
and the default. Missing required options, repeated or abbreviated
options, unsupported choices, positional arguments and
other options such as `--all` or `--output` are usage errors. They give exit 2,
usage information on stderr and empty stdout.

Version 0.2.8 added DuckDB and SQLite. The 0.2.7 command
accepts PostgreSQL and MySQL. A legacy-flat project (schema 1)
or package root (schema 4) reaches project loading and gives a JSON report
with `INPUT_REJECTED`, `check.ok` set to `null` and `config_schema` in
`cli_errors`.

For a valid invocation the command writes one UTF-8 JSON object followed by
a newline to stdout and leaves stderr empty. It uses the same project inputs,
selector and emission contract as
[`emit-sql --project`](project-cli-json-v2.md#emit-sql-result), with literal
policy `preserve` and rewrite rules `off`. It connects to no database.

| `sql_emission.status` | Exit | Meaning |
| --- | --- | --- |
| `VERIFIED` | 0 | The selected query can be emitted under this contract. |
| `BLOCKED` | 1 | Project diagnostics or SQL emission blockers prevent emission. |
| `INPUT_REJECTED` | 2 | An input was rejected, for example an unreadable contract or a selector matching no query. |

## Reading the report

Suppose `demo/main.pietto` defines a query named `result` with
`    full join r on rows.id < r.id` on line 7. Each `id` is an `Int` and
`demo/contract.json` maps the source for MySQL.

```bash
pietto capabilities --project demo --module main.pietto --kind query \
    --name result --dialect mysql --emission-contract contract.json
```

The project checks, but MySQL emission needs a direct equality here.
Changing `<` to `==` allows emission for these keys.
The command exits 1. All fields in the report below are required; one more,
`sql_emission.grouping_sets`, is described after it. The
object is indented here for readability.

```json
{
  "format": "pietto.capabilities.v1",
  "selection": {
    "module": "main.pietto",
    "kind": "query",
    "name": "result",
    "dialect": "mysql"
  },
  "check": {"ok": true},
  "sql_emission": {
    "status": "BLOCKED",
    "limitation": "unsupported",
    "blockers": [
      {
        "code": "PIE-B1003",
        "detail": "full_join_not_admitted",
        "location": {
          "path": "main.pietto",
          "line": 7,
          "column": 17,
          "end_line": 7,
          "end_column": 34
        },
        "related_locations": []
      }
    ]
  },
  "execution": {"limitation": "unknown"},
  "result_reading": {"limitation": "unknown"},
  "diagnostics": [],
  "cli_errors": []
}
```

`selection` identifies the requested module, kind, name and dialect, even
when selection fails. `check.ok` records the project check within this
invocation. It is `true` after a successful check, `false` on a syntax or
semantic failure, and `null` when the command has no check result. A missing
contract or a project root that the system cannot open can leave it
`null`. A missing query after checking succeeded leaves it `true`. These
cases give `INPUT_REJECTED`.

`sql_emission.limitation` is `null` for `VERIFIED`. It is `unsupported` if any
blocker pairs `PIE-B1003` with `full_join_not_admitted`.
Every other refusal gives `unknown`, including the same code with
`target_release_mismatch` or `measure_plan_not_admitted`. On MySQL the
latter can mean that several parts of a measure plan would need a second
read of an [input that permits only one](../language.md#mysql-relations-that-a-statement-reads-twice).
A missing source mapping also gives `unknown`. For a VERIFIED query,
read the [measure plan](project-cli-json-v2.md#measures) in `emit-sql` output.

Each array preserves order and repeated occurrences, including when several
blockers contribute to one verdict. Empty arrays are present.

- `sql_emission.blockers` retains each emission blocker's `code`,
  `subject.detail` as `detail`, `location` and `related` as `related_locations`.
  Locations keep their original paths and spans. An absent location remains
  `null`.
- `sql_emission.grouping_sets` stands only with `VERIFIED` and only for a query with subtotals. It is the
  member [`grouping_sets`](project-cli-json-v2.md#grouping-sets) of the document.
- `diagnostics` retains each emission diagnostic's `code`, `severity` and
  `location`. For example, a WHERE test that drops unmatched LEFT JOIN rows
  can give [PIE-S2383](diagnostics.md#semantic-diagnostics) alongside
  `check.ok: true`, `VERIFIED` and exit 0.
- `cli_errors` retains each [CLI error](project-cli-json-v2.md#cli-error-object)'s
  `kind`.

## Limits

For the [offline warehouse targets](warehouse-sql-v1.md) added in
0.2.10, execution and result reading both report
`unsupported`. They report `unknown` for the other targets. The command neither
executes SQL nor reads results. It has no platform qualification input.
Consult the [support matrix](support-matrix-v1.md) separately. Use
`emit-sql` for the SQL, parameter descriptions, full messages and suggestions.
Run the command again when the project, contract, selection or compiler
changes. This report adds no fields to existing check, emission, semantic
metadata or editor documents.
