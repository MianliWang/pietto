### Filter, sort and page authorized model requests

The standalone Linux `pietto-mcp` tool accepts structured `where`, `having`,
`order_by`, `limit` and `after` options on `compile_request`. Row filters
use granted dimensions and group filters use selected measures. To
continue from a row, include every group dimension in the sort order
and supply all sort values. The page boundary applies after totals.
Raw expressions and offsets are refused. SQL stays hidden by default.
The `describe` tool can check a subset of the granted labels without
returning SQL, even if the full combination is blocked.
The CLI and Python continue to accept ordinary `pietto.request.v1`
documents.
