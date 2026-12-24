### DuckDB results under a memory limit fail with a Pietto error

Where the process may not take more memory, such as under `ulimit -v`, the
`duckdb_arrow` route ended in a Rust `PanicException`, which `except Exception`
does not catch. A result that finds no memory for its copy of an input is now
refused with PIE-R1999 `capture_copy_failed`, and a result no longer fails or
waits without end because Python cannot start another thread.
