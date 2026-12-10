### The compiler in the native build

A native install now compiles in Rust: `check`, `explain`, `fmt` and
`migrate` of single files; `emit-sql` of single files for PostgreSQL,
MySQL and SQLite; `check` and `fmt` of projects, their relation column
view and their Explain; `emit-sql` of projects, `compile_sql` and
`compile_all_sql` for PostgreSQL and MySQL; and `pietto lsp`. Each gives
the bytes that the pure build gives, its diagnostics, SQL and JSON
included.
