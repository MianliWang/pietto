### Export one model member by key

`export-dbt` and `export-cube` accept
`--module MODULE --name MODEL --fixed-member MEMBER`. This produces a
verified PostgreSQL report of a measure at its model key, the fields
of a named strict key, or a path's matched and unmatched endpoints.
The metadata includes the generated request and its original measure
plan. The [examples](../models.md#export-one-report-at-its-original-grain)
cover composite keys, measures without time dimensions and shares of
a total. Ordinary exports keep their reusable members and omissions.
