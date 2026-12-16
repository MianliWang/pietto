### Review SQL candidates on four targets

The experimental Linux tool `pietto-import` can now convert selected
PostgreSQL joins, filters, aggregates, ordering and nonrecursive CTEs.
It also accepts direct single-input projections on MySQL, DuckDB and
SQLite. Each conversion requires a matching contract and a new review
directory. A filtered CTE on the right of a left join keeps its filter
inside the CTE. The dbt path still requires one PostgreSQL source
without joins or `WITH`. Compare results independently before switching
an existing report.
