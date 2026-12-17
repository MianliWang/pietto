### Measure the bundled DuckDB engine

The developer experiment in `tools/distribution/` measures wheel
size, offline installation, SQL generation and query replay with and without
the bundled engine. The experimental Linux wheel saves about 23 MB but
cannot execute DuckDB queries even with the extra installed. The public
wheels, supported platforms and extras stay unchanged.
