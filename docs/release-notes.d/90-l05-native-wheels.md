### Native wheels for four platforms, and no sdist

`0.2.4` publishes four wheels, each a `cp313-abi3` wheel that installs on
CPython 3.13 or later ([CPython 3.13 or later](#cpython-313-or-later)), and
no sdist (PL.143 (7)):

| Platform | Wheel tag | Support |
| --- | --- | --- |
| Linux x86-64, glibc 2.28 or later | `manylinux_2_28_x86_64` | as `0.2.3` claimed it |
| Windows x86-64 | `win_amd64` | as `0.2.3` claimed it: compile-only |
| Linux aarch64, glibc 2.28 or later | `manylinux_2_28_aarch64` | installs; not verified |
| macOS arm64, macOS 11.0 or later | `macosx_11_0_arm64` | installs; not verified |

The [support matrix](../spec/support-matrix-v1.md#interpreters-and-platforms)
keeps every claim that `0.2.3` made on CPython 3.13 and 3.14 and adds no
qualified cell; the package
classifiers still name Linux and Windows only. There is no wheel for
free-threaded CPython such as `3.14t`, for another Python implementation,
for Linux with musl or with glibc before 2.28, for macOS x86-64, for
Windows arm64 or for another architecture. With no sdist, an installer
there does not build Pietto from source: it finds `0.2.3`'s pure wheel or
installs nothing: pip 26.1.1 and uv 0.11.19 both resolve to that wheel
there, measured offline, but on free-threaded CPython, where only pip was
measured. CPython 3.15 installs the abi3 wheel, and nothing is
verified there.

Each wheel builds in Pietto's native code, its own SQLite 3.53.1 and its
DuckDB engine with the extensions that the `duckdb==2.0.1` package of
`0.2.3` loads, `core_functions`, `icu`, `json` and `parquet`. The
execution extras pin only what their route loads: PyArrow, and for
`execute-postgres-adbc` also `adbc-driver-postgresql`, whose driver
library that route loads. The native build imports none of `psycopg`,
`mysql-connector-python`, `duckdb` or `adbc-driver-manager`, and no route
checks them ([PostgreSQL without psycopg](#postgresql-without-psycopg)).

SQLite's qualification now follows the wheel, not the interpreter.
`sqlite_file` and the job store check the SQLite that the wheel carries,
the measured build of SQLite 3.53.1 compiled by the release recipe, and no
longer the SQLite that CPython's `sqlite3` links. On Linux x86-64 an
interpreter whose own SQLite did not qualify, such as one that links the
system's SQLite, now passes the check. On every other platform
`sqlite_file` still refuses with `PIE-R2002` `SQLITE_BUILD`, and the job
store stays unavailable: on Linux aarch64 `create_workspace` refuses with
`PIE-R1009` `WORKSPACE_PROFILE_SQLITE`, a known difference, on macOS with
`WORKSPACE_PROFILE_PLATFORM`, and on Windows reading a workspace or
saved-result name from `pietto.execution` raises `ModuleNotFoundError` for
`fcntl`, both as in `0.2.3`. Saved results, relay, jobs, R2 and
`sqlite_file` stay alpha, qualified on CPython 3.13.13.

Each wheel carries in its `.dist-info/licenses/` the license texts of the
code that it builds in, which `THIRD_PARTY_NOTICES.md` lists under Native
wheels: the Rust crates and the Rust standard library, DuckDB and the code
that it bundles, and the C++ runtime of the wheel's platform. The ANTLR
texts leave the wheel with the generated parser that `0.2.3` shipped.
