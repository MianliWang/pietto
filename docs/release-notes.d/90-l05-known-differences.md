### Known differences from 0.2.3

Until the first stable release no release owes compatibility with an
earlier one
([compatibility policy](../spec/compatibility-policy-v1.md#before-the-first-stable-release)):
`0.2.3` is the regression oracle, and `0.2.4` differs from it only where
its own answer is also correct. Each difference is one line here; those
that a conformance corpus cell or a reproducer test shows are also rows of
`tests/conformance/register.toml`, named in parentheses.

- `postgres_rows` and `mysql_rows` with a `ca_file` refuse in the TLS
  handshake, with `PIE-R2004` `CONNECTION_FAILED`, a server certificate
  that names the host only in its common name, which libpq or OpenSSL
  accepted, and any other certificate that Pietto's TLS client refuses
  (RG-SW-23, RG-SW-23-MYSQL).
- `postgres_rows` neither checks nor imports psycopg, so `PSYCOPG_IMPL`, a
  findable `psycopg_c` or another psycopg no longer refuses
  ([PostgreSQL without psycopg](#postgresql-without-psycopg); RG-D-L3N2-2).
- `postgres_adbc` refuses a driver library whose bytes differ from what
  `adbc-driver-postgresql`'s `RECORD` lists, with the detail
  `POSTGRES_ADBC_DRIVER_PROFILE`, where `0.2.3` loaded it (RD-R-W9-42).
- A `sqlite_file` input, a workspace's `store.sqlite` or a reference sink's
  `sink.sqlite` that another descriptor of the calling process holds open
  is refused before it is opened, with `PIE-R2004` `SQLITE_FILE_IN_PROCESS`,
  `PIE-R1009` `WORKSPACE_IN_PROCESS` or `SINK_IN_PROCESS`, since two copies
  of SQLite in one process can corrupt it
  ([one SQLite per file](../execution.md#sqlite-file-route)) (RD-R-W9-35).
- `duckdb_arrow` fails at the first read, with no batch, when DuckDB raises
  an error after the result's first chunk, where `0.2.3` first delivered
  the batches that DuckDB had buffered; both fail with `PIE-R3003`
  (RD-R-W9-51).
- On Linux aarch64 `create_workspace` refuses the wheel's SQLite build with
  `PIE-R1009` `WORKSPACE_PROFILE_SQLITE`, where `0.2.3` accepted a
  qualified ext4 mount.
- An installed code file whose `RECORD` row was edited while the file is
  unchanged gives the code a new identity, so `load_bundle` refuses a bundle
  exported before with `PIE-R1005` `PUBLIC_BUNDLE_CODE_IDENTITY`; a
  directory under the package that cannot be listed makes `compile_query`
  and `load_bundle` refuse with `PIE-R1005` (RG-SW-13).
- A `VerifiedExport` has the default `repr`, `dataclasses.replace`,
  `asdict` and `astuple` raise `AttributeError` on it, and calling the
  class raises `TypeError`; its fields and the rows it delivers are the
  same (RG-SW-14).
- On CPython 3.14 and later Pietto answers as `0.2.3` does on CPython
  3.13.13 where `0.2.3` followed the interpreter: a `Timestamp` constant or
  `--set` value at `24:00:00` is refused, and module import names and R2's
  `purpose` are read with Unicode 15.1's tables.
- After some syntax errors the parser reports fewer follow-on diagnostics
  than `0.2.3`; both refuse the source, and the first diagnostic is the
  same.
- Nesting depth stays bounded, and a too-deep expression or project module
  is refused with the same diagnostics, but some thresholds differ from
  `0.2.3`'s ([nesting limits](#nesting-limits-in-the-native-build)).
- Compiled bundles and saved jobs that an earlier release made are refused,
  as between any two releases: `load_bundle` with `PIE-R1005`, and every
  call given such a saved job but `inspect_job` with `PIE-R1009`
  `JOB_COMPATIBILITY`.
