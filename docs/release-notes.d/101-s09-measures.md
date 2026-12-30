### Check whether groups can be added

Model requests and the standalone MCP tool now report
[`measures.rollups`](../spec/project-cli-json-v2.md#adding-groups-in-a-model-request)
for selected measures. The plan identifies disjoint exact sums and counts.
It explains when to recompute an output, including `Float` sums, and marks
the numerator and denominator of a ratio. Components can have different
overlap keys even when they belong to one read. MCP reports their common
scope across branches and keeps private paths and SQL hidden by default.
