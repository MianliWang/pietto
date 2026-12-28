### Four offline SQL targets

Use `--dialect snowflake`, `bigquery`, `trino` or `redshift` for a
read-only table or query, in a single file or an explicit-module project.
Project compilation in the CLI and Python requires a matching `offline`
contract. A verified result uses `pietto.warehouse-sql.v1`. The
[example and limits](../spec/warehouse-sql-v1.md) cover joins, grouping,
ordering, checked integer totals, date and decimal comparisons, membership,
conditionals, literal graph walks and direct model measures. The read-only
MCP server accepts these targets for query and authorized model compilation.
Execution, result reading, data-rule SQL and changes remain unavailable on
these targets.

File and project usage messages list the new targets. File errors after
argument parsing now also show the existing `--rewrite-rules` option.
