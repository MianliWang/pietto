### PostgreSQL without psycopg

`pietto[execute-postgres]` now installs `pyarrow==26.0.1` alone: the
`postgres_rows` route connects with the PostgreSQL client built into the
wheel, so the extra no longer installs `psycopg[binary]`, and the route
neither checks nor imports psycopg, psycopg-binary or a `psycopg_c`
module. An environment without psycopg runs the route, and an installed
psycopg of another version, a shadowing copy, `PSYCOPG_IMPL` and a
findable `psycopg_c` change nothing: `0.2.3` refused them with
`PIE-R2001` `EXECUTION_DEPENDENCY_MISSING`, `PIE-R2002`
`EXECUTION_DRIVER_VERSION` or `PIE-R2002` `POSTGRES_DRIVER_LIBRARY`. An
absent PyArrow is still `PIE-R2001` and another release `PIE-R2002`,
before any connection, and a job of the route is refused for them when it
is submitted. `THIRD_PARTY_NOTICES.md` no longer lists psycopg or
psycopg-binary.
