### Updated data frame extras

The `interop-pandas` extra now requires pandas 3.1.2. The `interop-polars`
extra requires Polars 2.2.0, which installs polars-runtime-32 2.2.0.
When upgrading Pietto, include the extras you use so the installer
updates their exact versions. The locked Matplotlib test environment
also moves to fonttools 4.69.1.

The database conformance tests use Psycopg 3.3.10 with libpq 18.7 against
PostgreSQL 18.6. The `postgres_rows` route still uses its built-in client.
