//! The S-D database drivers behind Pietto's execution routes.
//!
//! Pietto's Python routes talk to engines through pinned third-party drivers
//! (psycopg 3.3.9 with libpq 18.6, mysql-connector-python 26.10.0, the
//! CPython `sqlite3` module, duckdb 2.0.1). This crate gives the Rust port the
//! same observable surface: the same messages on the wire, the same Python
//! values out of a row, the same exception class names and SQLSTATEs. It has
//! no Python module of its own (blueprint 2.7, `pietto-drivers`), one cargo
//! feature per route.
//!
//! | feature | route | Python driver |
//! |---|---|---|
//! | `postgres` | `postgres_rows` | `psycopg` 3.3.9 (`psycopg-binary`, libpq 18.6), `RawCursor`, autocommit |
//! | `mysql` | `mysql_rows` | `mysql-connector-python` 26.10.0, the pure `MySQLConnection` |
//! | `postgres_adbc` | `postgres_adbc` | adbc-driver-postgresql 1.13.0 with adbc-driver-manager 1.13.0 and pyarrow 26.0.1 (Arrow-free columns) |
//! | `sqlite` | `sqlite_file` | CPython 3.13 `sqlite3` (SQLite 3.53.1, rusqlite's bundled build) |
//! | `duckdb` | `duckdb_arrow` | the duckdb 2.0.1 Python package (the bundled engine; off by default) |
// Sockets (Phase84's no-network guard, rust/clippy.toml): this runtime crate opens them.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#![forbid(unsafe_code)]

#[cfg(feature = "duckdb")]
pub mod duckdb;
#[cfg(any(feature = "mysql", feature = "postgres"))]
mod handshake;
pub mod in_process;
#[cfg(feature = "mysql")]
pub mod mysql;
#[cfg(feature = "postgres")]
pub mod postgres;
#[cfg(feature = "postgres_adbc")]
pub mod postgres_adbc;
#[cfg(feature = "sqlite")]
pub mod sqlite;
pub mod value;

pub use value::Value;
