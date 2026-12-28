### Project diagnostics in MCP summaries

The standalone Linux `pietto-mcp` tool now preserves the project
diagnostic codes for tied rows, grouping sets, double rounding, tests
of a sum for `None` and invalid checks. For example, a project error
that blocks a model request can now show `PIE-S2389` where its code was
`null`. The summary still withholds file names and message text.
