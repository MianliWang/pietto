### Dependency maintenance: Psycopg 3.3.9 and NumPy 2.5.5

- `execute-postgres` now installs `psycopg[binary]==3.3.9` instead of
  `3.3.8`, and `interop-numpy` installs `numpy==2.5.5` instead of `2.5.4`.
  The core install and every other extra are unchanged.
- Only the new Psycopg pin is accepted: `postgres_rows` refuses an
  environment that keeps `psycopg 3.3.8` with `PIE-R2002` before
  connecting. Upgrading `pietto` alone leaves an extra's packages in place,
  so reinstall with the extra, for example
  `pip install -U "pietto[execute-postgres]"`. Pietto checks no NumPy
  version: `to_numpy` with `2.5.4` is expected to run but is no longer
  qualified, and `pip install -U "pietto[arrow,interop-numpy]"` moves to
  `2.5.5`.
- SQL output, result values and saved-result formats are unchanged. The
  `postgres_rows` and `postgres_adbc` routes passed fresh local runs with
  `3.3.9` against PostgreSQL 18.6, and the NumPy interop cells passed with
  `2.5.5`.
