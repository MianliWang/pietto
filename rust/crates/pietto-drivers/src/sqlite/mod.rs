//! `sqlite_file`: CPython 3.13's `sqlite3` API over bundled SQLite 3.53.2 as
//! `pietto.execution._sqlite` drives it: `connect(uri, uri=True, timeout=0,
//! isolation_level=None)`, `setconfig`/`getconfig`, the progress handler, the
//! authorizer, `execute` with its LRU statement cache of 128 (a cached
//! statement is not prepared again, so the authorizer does not see it again,
//! and its VM step counter, which paces the progress handler, carries on),
//! the cursor's look-ahead step, `fetchone`/`fetchmany`/`fetchall`,
//! `in_transaction`, `interrupt` and `close`, with `_pysqlite_seterror`'s
//! exception classes, `sqlite_errorcode`, `sqlite_errorname` and texts.
//!
//! A statement cache holds statements that borrow the connection, so it lives
//! in a [`Session`] borrowed from the [`Connection`]; dropping the session
//! finalizes them, as `close()` clears CPython's cache before it closes.

pub mod conn;
#[rustfmt::skip]
pub mod tables;

pub use conn::{AuthCall, Authorizer, Config, Connection, Cursor, Session, SqliteError};
