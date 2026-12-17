### Measure the bundled DuckDB engine

The developer experiment in `tools/distribution/` measures wheel
size, offline installation, SQL generation and query replay with and without
the bundled engine. The experimental Linux wheel saves about 23 MB but
cannot execute DuckDB queries even with the extra installed. The four
public wheels still bundle DuckDB on the same platforms.
