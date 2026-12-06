### The compiler in the native build

A native install now compiles in Rust: `check`, `explain`, `fmt` and
`migrate` of single files; `emit-sql` of single files for PostgreSQL,
MySQL and SQLite; `check` and `fmt` of projects, their relation column
view and their Explain; `emit-sql` of projects, `compile_sql` and
`compile_all_sql` for PostgreSQL and MySQL; and `pietto lsp`. Each gives
the bytes that the pure build gives, its diagnostics, SQL and JSON
included. Python's `argparse` still reads the command line, but for
`emit-sql --project` and `pietto.compiler`, whose arguments the native
build parses with its own port of `argparse`; and in a native install
project emission for SQLite and DuckDB, compiled bundles, execution and
`pietto.interop` still run the Python implementation.

CI compares the two implementations: on every change of Pietto the
native wheels of Linux x86-64 and aarch64, macOS arm64 and Windows
x86-64 each run part of the conformance corpus in `tests/conformance/`
through both on their own platform, Windows without its LSP cells, and
each day and on each release commit the parity harness runs the same
part in the whole test suite on the Linux x86-64 native wheel.
