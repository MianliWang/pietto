### Export one model request to dbt or Cube

`pietto export-dbt` and `pietto export-cube` accept `--request FILE` or
`--request -` for a fixed-grain PostgreSQL report. The exports preserve
the verified SQL, output types and request-level measure branches,
including overlap keys and global totals. dbt gets one SQL model with
its source dependencies. Cube gets one cube of dimensions, with exact
decimals and big integers presented as text. The default semantic
exports keep their existing mappings and omissions. Try the
[orders and line reports](../models.md#export-one-report-at-its-original-grain).
