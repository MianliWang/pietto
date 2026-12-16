### Compare recursive rows and paths

The standalone Linux command [`pietto-import replay-graph`](../../tools/pietto-review/GRAPH.md)
shows how a finite graph changes under vertex deduplication, deduplication
by vertex and depth, or one row per walk. It lists the contributing
anchors and edges and distinguishes reaching a depth limit from leaving
more rows to discover. The last two modes require an explicit depth
bound. Exceeding the row or derivation limit rejects the entire report.
