### The native build

Pietto's wheel now holds the extension module `pietto._native`, which
the Rust workspace under `rust/` builds, beside the Python package that
calls it. A checkout declares it as a second build entry,
`[tool.maturin]` in `pyproject.toml` beside the pure build, and
`maturin build --release --locked` builds it, with maturin 1.16.0
installed by hash from `ci/maturin-requirements.txt`, the Rust toolchain
that `rust-toolchain.toml` pins and a C/C++ compiler.

The installed wheel alone decides which implementation runs: no
environment variable selects one, and an install whose recorded
extension cannot be imported fails instead of running Python code in its
place.

A native install identifies its code by its build: its compiled bundles
and saved jobs carry the digest that its build recorded while every
installed code file keeps the bytes that its wheel's `RECORD` lists, and
a new identity after an installed file changes, as a pure install does.
Native and pure installs refuse each other's bundles and jobs, as two
releases do: `load_bundle` refuses such a bundle with PIE-R1005, and
every call given such a saved job but `inspect_job` refuses it with
PIE-R1009 `JOB_COMPATIBILITY`.

Every change of Pietto is built and tested natively in CI: the Rust
crates' tests run on Linux x86-64 and aarch64, macOS arm64 and Windows
x86-64, the native wheel is built and smoked on each of them, and each
day and on each release commit the whole test suite and the package
checks run on the Linux x86-64 native wheel.
