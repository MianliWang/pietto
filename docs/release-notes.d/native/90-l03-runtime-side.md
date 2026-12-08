### Execution and interop in the native build

A native install now also runs Pietto's runtime in Rust:
`compile_query`, `export_bundle` and `load_bundle`; `execute` on every
route, with its handles and batches; the workspace, job and sink calls,
`save` and `relay_live`, publication and R2, `open_saved_read` and
`verified_export`; the six functions of `pietto.interop`; and project
`emit-sql`, `compile_sql` and `compile_all_sql` for SQLite and DuckDB.
Each gives the bytes that the pure build gives, its refusals included,
but for the differences below. `ResultBatch`, `ResultHandle`,
`SavedRead` and `VerifiedExport` are the native module's classes, which
carry the documented surface of the pure build's: their docs,
signatures and dataclass fields, subclassing and the interpreter's own
`TypeError` for a call that does not bind.

The drivers are compiled into the native module, their versions pinned
in its code identity, while each route still needs its extra and refuses
a missing one as the pure build does: `postgres_rows` and `mysql_rows`
use the native module's own clients, with TLS through `rustls` trusting
only the caller's CA; `sqlite_file`, the job store and the sink use the
native build's own SQLite 3.53.1; `duckdb_arrow` runs DuckDB `2.0.1`
with `icu`, `json` and `parquet` beside its core functions, as the
`duckdb` package does, so its extensions and collations are the pure
build's; and `postgres_adbc` loads the installed
`adbc-driver-postgresql` library through ADBC's C interface. A native
install never opens a job store, sink or SQLite file through two SQLite
copies on Pietto's own paths.

These differences from `0.2.3` are registered in
`tests/conformance/register.toml`, each with its reproducer; each but
RG-D-L3N2-2 is a refusal or an earlier failure of the native build, or
a native object's surface; RG-D-L3N2-2 connects where `0.2.3` refuses,
and imports no psycopg module, so no copy runs; none reaches another server:

| Row | Case | `0.2.3` | Native build |
| --- | --- | --- | --- |
| RG-SW-13, case 1 | an installed code file's `RECORD` row edited while the file is unchanged | keeps its code identity and loads a bundle exported before | another code identity; `load_bundle` refuses that bundle with PIE-R1005 `PUBLIC_BUNDLE_CODE_IDENTITY` |
| RG-SW-13, case 2 | a directory under the package that cannot be listed | skips it, keeping its identity while modules there import | `compile_query` and `load_bundle` refuse with PIE-R1005 `COMPILED_CODE_ORIGIN` |
| RG-SW-14 | a `VerifiedExport` object: `repr`, `dataclasses.fields`, `replace`, `asdict` and `astuple`, and `VerifiedExport(a, b, c)` | a frozen dataclass over private fields | the default `repr`; the same field names, while `replace`, `asdict` and `astuple` raise `AttributeError`; construction raises `TypeError`; the rows delivered are the same |
| RG-SW-23 | `postgres_rows` with a `ca_file`, against a certificate that names the host only in its common name | connects | refused in the TLS handshake with PIE-R2004 `CONNECTION_FAILED`; so is any certificate that webpki refuses and libpq with OpenSSL accepts |
| RG-SW-23-MYSQL | `mysql_rows` with a `ca_file`, against a certificate that names a host name only in its common name | sends its handshake response | refused in the TLS handshake with PIE-R2004 `CONNECTION_FAILED`; so is any certificate that webpki refuses and OpenSSL accepts |
| RG-D-L3N2-2 | `postgres_rows` while psycopg would select an implementation other than `psycopg-binary`'s: `PSYCOPG_IMPL` names another, a `psycopg_c` module can be found, or an earlier import selected one | refuses before connecting with PIE-R2002 `POSTGRES_DRIVER_LIBRARY` | checks the pinned psycopg and psycopg-binary distributions from their installed metadata, imports none of psycopg, psycopg_binary and `psycopg_c`, and connects with its own client; a missing or other version, or a shadowing psycopg or psycopg_binary copy, is refused on both, with PIE-R2001 `EXECUTION_DEPENDENCY_MISSING` or PIE-R2002 `EXECUTION_DRIVER_VERSION`, the copy unimported |
| RD-R-W9-35 | a SQLite file, `store.sqlite` or `sink.sqlite` that another descriptor of the process holds open, on Linux | opens it, and waits on a lock that its own `sqlite3` connection holds (`sqlite_file`: PIE-R3001 at the deadline) | refuses before it opens the file: PIE-R2004 `SQLITE_FILE_IN_PROCESS`, PIE-R1009 `WORKSPACE_IN_PROCESS` or `SINK_IN_PROCESS` |
| RD-R-W9-42 | `postgres_adbc` when the installed driver library is not the file that its `RECORD` lists with its current bytes | loads it anyway | refuses before loading it, as for another installed version (`POSTGRES_ADBC_DRIVER_PROFILE`) |
| RD-R-W9-51 | `duckdb_arrow` with an error that DuckDB raises after the result's first chunk | delivers the batches that DuckDB had buffered, then fails | fails at the first read, with no batch; both with PIE-R3003 `DUCKDB_FLOAT_OVERFLOW` |

CI compares the two implementations on the execution sessions too: on
every change of Pietto the native wheels of Linux x86-64 and aarch64 and
macOS arm64 each run part of the conformance corpus's execution cells
through both on their own platform.
