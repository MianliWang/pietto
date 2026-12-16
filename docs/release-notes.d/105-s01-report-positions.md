### Import positional grouping and typed integer sums

The Linux review tool can translate complete column lists on PostgreSQL
CTEs, `COUNT(1)`, selected signed integer casts, and valid SELECT positions
in grouping and ordering. A group position must identify a direct column.
Bare PostgreSQL `SUM(bigint)` still has a different result type. On DuckDB
the tool also accepts an unquoted `region` column in direct projections
and filters. A candidate still needs independent review. The installed
Pietto CLI and the wheel dependencies are unchanged.
