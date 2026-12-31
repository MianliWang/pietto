//! The `sqlite3.Connection` and `sqlite3.Cursor` surface (CPython 3.13
//! `Modules/_sqlite`), over rusqlite's bundled SQLite 3.53.2.

use std::cell::RefCell;
use std::time::Duration;

use pyvalue::PyStr;
use rusqlite::backup::{Backup, StepResult};
use rusqlite::config::DbConfig;
use rusqlite::ffi;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization, TransactionOperation};
use rusqlite::limits::Limit;
use rusqlite::types::{Null, ToSqlOutput, ValueRef};
use rusqlite::{OpenFlags, Rows, Statement};

pub use rusqlite::InterruptHandle;

use super::tables::ERROR_NAMES;
use crate::Value;

/// CPython's `cached_statements` default.
const CACHED_STATEMENTS: usize = 128;

/// A `sqlite3` exception: `type(e).__name__`, `e.sqlite_errorcode`,
/// `e.sqlite_errorname` (`None` where the attribute is missing) and `str(e)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqliteError {
    pub class: &'static str,
    pub sqlite_errorcode: Option<i32>,
    pub sqlite_errorname: Option<&'static str>,
    pub message: String,
}

impl SqliteError {
    fn plain(class: &'static str, message: impl Into<String>) -> Self {
        SqliteError {
            class,
            sqlite_errorcode: None,
            sqlite_errorname: None,
            message: message.into(),
        }
    }

    fn closed() -> Self {
        Self::plain("ProgrammingError", "Cannot operate on a closed database.")
    }
}

/// `_pysqlite_seterror`: the class from the primary code, `sqlite_errorcode`
/// the extended code, `sqlite_errorname` its `error_codes[]` name ("unknown"
/// outside the table), the text `sqlite3_errmsg`.
fn seterror(error: rusqlite::Error) -> SqliteError {
    let (code, message) = match error {
        rusqlite::Error::SqliteFailure(e, message) => {
            (e.extended_code, message.unwrap_or_default())
        }
        rusqlite::Error::SqlInputError { error, msg, .. } => (error.extended_code, msg),
        // shortcut: a rusqlite-side check (no SQLite call) has no CPython twin; upgrade if one is reached.
        other => return SqliteError::plain("InterfaceError", other.to_string()),
    };
    let class = match code & 0xff {
        ffi::SQLITE_INTERNAL | ffi::SQLITE_NOTFOUND => "InternalError",
        // PyErr_NoMemory(): a bare MemoryError without the sqlite attributes.
        ffi::SQLITE_NOMEM => return SqliteError::plain("MemoryError", ""),
        ffi::SQLITE_ERROR
        | ffi::SQLITE_PERM
        | ffi::SQLITE_ABORT
        | ffi::SQLITE_BUSY
        | ffi::SQLITE_LOCKED
        | ffi::SQLITE_READONLY
        | ffi::SQLITE_INTERRUPT
        | ffi::SQLITE_IOERR
        | ffi::SQLITE_FULL
        | ffi::SQLITE_CANTOPEN
        | ffi::SQLITE_PROTOCOL
        | ffi::SQLITE_EMPTY
        | ffi::SQLITE_SCHEMA => "OperationalError",
        ffi::SQLITE_CORRUPT => "DatabaseError",
        ffi::SQLITE_TOOBIG => "DataError",
        ffi::SQLITE_CONSTRAINT | ffi::SQLITE_MISMATCH => "IntegrityError",
        ffi::SQLITE_MISUSE | ffi::SQLITE_RANGE => "InterfaceError",
        _ => "DatabaseError",
    };
    let name = ERROR_NAMES
        .binary_search_by_key(&code, |&(c, _)| c)
        .map_or("unknown", |i| ERROR_NAMES[i].1);
    SqliteError {
        class,
        sqlite_errorcode: Some(code),
        sqlite_errorname: Some(name),
        message,
    }
}

/// The `sqlite3.SQLITE_DBCONFIG_*` options Pietto sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Config {
    Defensive,
    TrustedSchema,
    EnableLoadExtension,
}

/// One authorizer call: `(action, arg1, arg2, db_name, trigger_or_view)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuthCall<'a> {
    pub action: i32,
    pub arg1: Option<&'a str>,
    pub arg2: Option<&'a str>,
    pub database: Option<&'a str>,
    pub inner: Option<&'a str>,
}

/// An authorizer: `true` answers `SQLITE_OK`, `false` `SQLITE_DENY`.
pub type Authorizer = Box<dyn FnMut(&AuthCall<'_>) -> bool + Send>;

/// The raw `(code, arg1, arg2)` SQLite passed, from rusqlite's decoded action
/// (`AuthAction::from_raw` drops only arguments SQLite always passes as NULL).
fn raw_action<'a>(action: &AuthAction<'a>) -> (i32, Option<&'a str>, Option<&'a str>) {
    use AuthAction as A;
    match *action {
        A::Unknown { code, arg1, arg2 } => (code, arg1, arg2),
        A::CreateIndex {
            index_name,
            table_name,
        } => (ffi::SQLITE_CREATE_INDEX, Some(index_name), Some(table_name)),
        A::CreateTable { table_name } => (ffi::SQLITE_CREATE_TABLE, Some(table_name), None),
        A::CreateTempIndex {
            index_name,
            table_name,
        } => (
            ffi::SQLITE_CREATE_TEMP_INDEX,
            Some(index_name),
            Some(table_name),
        ),
        A::CreateTempTable { table_name } => {
            (ffi::SQLITE_CREATE_TEMP_TABLE, Some(table_name), None)
        }
        A::CreateTempTrigger {
            trigger_name,
            table_name,
        } => (
            ffi::SQLITE_CREATE_TEMP_TRIGGER,
            Some(trigger_name),
            Some(table_name),
        ),
        A::CreateTempView { view_name } => (ffi::SQLITE_CREATE_TEMP_VIEW, Some(view_name), None),
        A::CreateTrigger {
            trigger_name,
            table_name,
        } => (
            ffi::SQLITE_CREATE_TRIGGER,
            Some(trigger_name),
            Some(table_name),
        ),
        A::CreateView { view_name } => (ffi::SQLITE_CREATE_VIEW, Some(view_name), None),
        A::Delete { table_name } => (ffi::SQLITE_DELETE, Some(table_name), None),
        A::DropIndex {
            index_name,
            table_name,
        } => (ffi::SQLITE_DROP_INDEX, Some(index_name), Some(table_name)),
        A::DropTable { table_name } => (ffi::SQLITE_DROP_TABLE, Some(table_name), None),
        A::DropTempIndex {
            index_name,
            table_name,
        } => (
            ffi::SQLITE_DROP_TEMP_INDEX,
            Some(index_name),
            Some(table_name),
        ),
        A::DropTempTable { table_name } => (ffi::SQLITE_DROP_TEMP_TABLE, Some(table_name), None),
        A::DropTempTrigger {
            trigger_name,
            table_name,
        } => (
            ffi::SQLITE_DROP_TEMP_TRIGGER,
            Some(trigger_name),
            Some(table_name),
        ),
        A::DropTempView { view_name } => (ffi::SQLITE_DROP_TEMP_VIEW, Some(view_name), None),
        A::DropTrigger {
            trigger_name,
            table_name,
        } => (
            ffi::SQLITE_DROP_TRIGGER,
            Some(trigger_name),
            Some(table_name),
        ),
        A::DropView { view_name } => (ffi::SQLITE_DROP_VIEW, Some(view_name), None),
        A::Insert { table_name } => (ffi::SQLITE_INSERT, Some(table_name), None),
        A::Pragma {
            pragma_name,
            pragma_value,
        } => (ffi::SQLITE_PRAGMA, Some(pragma_name), pragma_value),
        A::Read {
            table_name,
            column_name,
        } => (ffi::SQLITE_READ, Some(table_name), Some(column_name)),
        A::Select => (ffi::SQLITE_SELECT, None, None),
        A::Transaction { operation } => (
            ffi::SQLITE_TRANSACTION,
            Some(operation_text(operation)),
            None,
        ),
        A::Update {
            table_name,
            column_name,
        } => (ffi::SQLITE_UPDATE, Some(table_name), Some(column_name)),
        A::Attach { filename } => (ffi::SQLITE_ATTACH, Some(filename), None),
        A::Detach { database_name } => (ffi::SQLITE_DETACH, Some(database_name), None),
        A::AlterTable {
            database_name,
            table_name,
        } => (
            ffi::SQLITE_ALTER_TABLE,
            Some(database_name),
            Some(table_name),
        ),
        A::Reindex { index_name } => (ffi::SQLITE_REINDEX, Some(index_name), None),
        A::Analyze { table_name } => (ffi::SQLITE_ANALYZE, Some(table_name), None),
        A::CreateVtable {
            table_name,
            module_name,
        } => (
            ffi::SQLITE_CREATE_VTABLE,
            Some(table_name),
            Some(module_name),
        ),
        A::DropVtable {
            table_name,
            module_name,
        } => (ffi::SQLITE_DROP_VTABLE, Some(table_name), Some(module_name)),
        A::Function { function_name } => (ffi::SQLITE_FUNCTION, None, Some(function_name)),
        A::Savepoint {
            operation,
            savepoint_name,
        } => (
            ffi::SQLITE_SAVEPOINT,
            Some(operation_text(operation)),
            Some(savepoint_name),
        ),
        A::Recursive => (ffi::SQLITE_RECURSIVE, None, None),
        // rusqlite 0.40.0 (pinned) has no other variant.
        _ => (-1, None, None),
    }
}

/// SQLite passes "BEGIN", "COMMIT" or "ROLLBACK" (a transaction) and "BEGIN",
/// "RELEASE" or "ROLLBACK" (a savepoint); rusqlite has no `Commit`.
fn operation_text(operation: TransactionOperation) -> &'static str {
    match operation {
        TransactionOperation::Begin => "BEGIN",
        TransactionOperation::Release => "RELEASE",
        TransactionOperation::Rollback => "ROLLBACK",
        _ => "COMMIT",
    }
}

/// A `sqlite3.Connection`.
pub struct Connection {
    db: Option<rusqlite::Connection>,
    /// Released after `db` closes (fields drop in order).
    held: Option<crate::in_process::Held>,
}

impl Connection {
    /// `sqlite3.connect(database, uri=True, timeout=0, isolation_level=None,
    /// check_same_thread=True)`: `sqlite3_open_v2` with READWRITE, CREATE and
    /// URI, then a busy timeout of 0.
    pub fn connect(database: &str) -> Result<Self, SqliteError> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_URI;
        let db = rusqlite::Connection::open_with_flags(database, flags).map_err(|error| {
            let mut error = seterror(error);
            // rusqlite appends ": <path>" to SQLITE_CANTOPEN's text.
            let suffix = format!(": {database}");
            if let Some(text) = error.message.strip_suffix(&suffix) {
                error.message = text.to_owned();
            }
            error
        })?;
        db.busy_timeout(Duration::ZERO).map_err(seterror)?;
        Ok(Connection {
            db: Some(db),
            held: None,
        })
    }

    /// `sqlite3.connect(":memory:")` after `self.backup(...)` into it: the main database as this
    /// connection's transaction sees it.
    pub fn copy(&self) -> Result<Self, SqliteError> {
        let mut copy = Self::connect("file::memory:")?;
        if let Some(db) = &mut copy.db {
            let step = Backup::new(self.db()?, db).and_then(|backup| backup.step(-1));
            if step.map_err(seterror)? != StepResult::Done {
                return Err(SqliteError::plain("OperationalError", "backup is not done"));
            }
        }
        Ok(copy)
    }

    /// `setlimit(SQLITE_LIMIT_LENGTH, bytes)`: the longest text or BLOB of a statement.
    pub fn limit_length(&self, bytes: i32) -> Result<(), SqliteError> {
        (self.db()?.set_limit(Limit::SQLITE_LIMIT_LENGTH, bytes))
            .map(drop)
            .map_err(seterror)
    }

    /// Each row of `select`, with its values as they stand, also a text that is no UTF-8, given to
    /// `insert` on `into`, as long as `more` says so before the row. With `one_zero` the REAL -0.0
    /// becomes 0.0, as in a REAL column.
    pub fn rows_into(
        &self,
        select: &str,
        into: &Self,
        insert: &str,
        one_zero: bool,
        mut more: impl FnMut() -> bool,
    ) -> Result<(), SqliteError> {
        let mut read = self.db()?.prepare(select).map_err(seterror)?;
        let mut write = into.db()?.prepare(insert).map_err(seterror)?;
        let columns = read.column_count();
        let mut rows = read.raw_query();
        while let Some(row) = rows.next().map_err(seterror)? {
            if !more() {
                break;
            }
            for at in 0..columns {
                let value = match row.get_ref(at).map_err(seterror)? {
                    ValueRef::Real(real) if one_zero => ValueRef::Real(real + 0.0),
                    other => other,
                };
                (write.raw_bind_parameter(at + 1, ToSqlOutput::Borrowed(value)))
                    .map_err(seterror)?;
            }
            write.raw_execute().map_err(seterror)?;
        }
        Ok(())
    }

    fn db(&self) -> Result<&rusqlite::Connection, SqliteError> {
        self.db.as_ref().ok_or_else(SqliteError::closed)
    }

    /// `setconfig(op, enable)`.
    pub fn setconfig(&self, op: Config, enable: bool) -> Result<(), SqliteError> {
        let db = self.db()?;
        match op {
            Config::Defensive => db.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, enable),
            Config::TrustedSchema => {
                db.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, enable)
            }
            // shortcut: rusqlite has no ENABLE_LOAD_EXTENSION option; its build without `load_extension` never
            // turns it on, so disabling holds and enabling is refused. Upgrade if a caller enables it.
            Config::EnableLoadExtension if !enable => Ok(false),
            Config::EnableLoadExtension => {
                return Err(SqliteError::plain(
                    "NotSupportedError",
                    "loadable extensions are not ported",
                ));
            }
        }
        .map(drop)
        .map_err(seterror)
    }

    /// `getconfig(op)`.
    pub fn getconfig(&self, op: Config) -> Result<bool, SqliteError> {
        let db = self.db()?;
        match op {
            Config::Defensive => db.db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE),
            Config::TrustedSchema => db.db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA),
            Config::EnableLoadExtension => Ok(false),
        }
        .map_err(seterror)
    }

    /// `set_progress_handler(handler, n)`: a handler answering `true`
    /// interrupts the running statement; `None` removes it.
    pub fn set_progress_handler(
        &self,
        handler: Option<Box<dyn FnMut() -> bool + Send>>,
        n: i32,
    ) -> Result<(), SqliteError> {
        let db = self.db()?;
        match handler {
            Some(handler) => db.progress_handler(n, Some(handler)),
            None => db.progress_handler(0, None::<fn() -> bool>),
        }
        .map_err(seterror)
    }

    /// `set_authorizer(authorizer)`; `None` removes it.
    pub fn set_authorizer(&self, authorizer: Option<Authorizer>) -> Result<(), SqliteError> {
        let db = self.db()?;
        match authorizer {
            Some(mut authorizer) => db.authorizer(Some(move |context: AuthContext<'_>| {
                let (action, arg1, arg2) = raw_action(&context.action);
                let call = AuthCall {
                    action,
                    arg1,
                    arg2,
                    database: context.database_name,
                    inner: context.accessor,
                };
                if authorizer(&call) {
                    Authorization::Allow
                } else {
                    Authorization::Deny
                }
            })),
            None => db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>),
        }
        .map_err(seterror)
    }

    /// The handle behind `interrupt()`, usable from another thread; after
    /// `close()` it does nothing.
    pub fn interrupt_handle(&self) -> Result<InterruptHandle, SqliteError> {
        Ok(self.db()?.get_interrupt_handle())
    }

    /// `in_transaction`.
    pub fn in_transaction(&self) -> Result<bool, SqliteError> {
        Ok(!self.db()?.is_autocommit())
    }

    /// The statement cache and `execute`.
    pub fn session(&self) -> Result<Session<'_>, SqliteError> {
        Ok(Session {
            db: self.db()?,
            cache: RefCell::default(),
        })
    }

    /// `close()`; a second call does nothing. Every session is gone by now
    /// (it borrows the connection), so no statement is left unfinalized.
    pub fn close(&mut self) -> Result<(), SqliteError> {
        let closed = match self.db.take() {
            Some(db) => db.close().map_err(|(_, error)| seterror(error)),
            None => Ok(()),
        };
        self.held = None;
        closed
    }

    /// Keep this copy's claim on the database file (`in_process::admit`) until the close.
    pub fn hold(&mut self, held: crate::in_process::Held) {
        self.held = Some(held);
    }
}

/// CPython's `lstrip_sql`: the first byte that is neither whitespace nor in a
/// comment, if any.
fn lstrip_sql(sql: &[u8]) -> Option<usize> {
    let mut pos = 0;
    while pos < sql.len() {
        match sql[pos] {
            b' ' | b'\t' | b'\x0c' | b'\n' | b'\r' => pos += 1,
            b'-' if sql.get(pos + 1) == Some(&b'-') => {
                pos += sql[pos..].iter().position(|&c| c == b'\n')? + 1;
            }
            b'/' if sql.get(pos + 1) == Some(&b'*') => {
                pos += 2 + sql[pos + 2..].windows(2).position(|w| w == b"*/")? + 2;
            }
            _ => return Some(pos),
        }
    }
    None
}

/// Where SQLite's parser ends the first statement, and whether it has a
/// token: just past the first `;` after a token, outside a literal, quoted
/// name or comment (the whole text without one). Text of only whitespace,
/// comments and `;` prepares to no statement, which runs as a no-op.
/// shortcut: a `CREATE TRIGGER` body's `;` ends it early; Pietto never sends one.
fn first_statement(sql: &str) -> (usize, bool) {
    let b = sql.as_bytes();
    let (mut pos, mut token) = (0, false);
    while pos < b.len() {
        let close: &[u8] = match b[pos] {
            b';' if token => return (pos + 1, true),
            b';' | b' ' | b'\t' | b'\n' | b'\x0c' | b'\r' => {
                pos += 1;
                continue;
            }
            b'\'' => b"'",
            b'"' => b"\"",
            b'`' => b"`",
            b'[' => b"]",
            b'-' if b.get(pos + 1) == Some(&b'-') => b"\n",
            b'/' if b.get(pos + 1) == Some(&b'*') => {
                pos += 1;
                b"*/"
            }
            _ => {
                (pos, token) = (pos + 1, true);
                continue;
            }
        };
        token |= close.len() == 1 && close != b"\n";
        // A doubled quote inside a literal or name reopens it at once.
        match b[pos + 1..].windows(close.len()).position(|w| w == close) {
            Some(at) => pos += 1 + at + close.len(),
            None => return (b.len(), token),
        }
    }
    (b.len(), token)
}

/// The statement cache (most recently used last) over one connection.
pub struct Session<'c> {
    db: &'c rusqlite::Connection,
    /// `(text, statement, has a statement)`.
    cache: RefCell<Vec<(String, Statement<'c>, bool)>>,
}

impl<'c> Session<'c> {
    /// `connection.in_transaction`.
    #[must_use]
    pub fn in_transaction(&self) -> bool {
        !self.db.is_autocommit()
    }

    /// `connection.execute(sql, args)` with the cursor handed to `body` (as
    /// `with closing(...) as cursor`); the statement is reset after it.
    pub fn execute<R>(
        &self,
        sql: &str,
        args: &[Value],
        body: impl FnOnce(&mut Cursor<'_>) -> R,
    ) -> Result<R, SqliteError> {
        let (mut statement, some) = self.statement(sql)?;
        let result = run(&mut statement, some, args, body);
        let mut cache = self.cache.borrow_mut();
        // A nested execute of the same text prepared its own; keep one.
        if !cache.iter().any(|(key, ..)| key == sql) {
            cache.push((sql.to_owned(), statement, some));
            if cache.len() > CACHED_STATEMENTS {
                cache.remove(0);
            }
        }
        result
    }

    /// `connection.execute(sql, args).fetchall()`.
    pub fn fetchall(&self, sql: &str, args: &[Value]) -> Result<Vec<Vec<Value>>, SqliteError> {
        self.execute(sql, args, |cursor| cursor.fetchall())?
    }

    /// The cached statement for `sql`, or `pysqlite_statement_create`.
    fn statement(&self, sql: &str) -> Result<(Statement<'c>, bool), SqliteError> {
        let hit = self.cache.borrow().iter().position(|(key, ..)| key == sql);
        if let Some(at) = hit {
            let (_, statement, some) = self.cache.borrow_mut().remove(at);
            return Ok((statement, some));
        }
        let longest = self
            .db
            .limit(Limit::SQLITE_LIMIT_SQL_LENGTH)
            .map_err(seterror)?;
        if sql.len() > usize::try_from(longest).unwrap_or(0) {
            return Err(SqliteError::plain("DataError", "query string is too large"));
        }
        if sql.contains('\0') {
            return Err(SqliteError::plain(
                "ProgrammingError",
                "the query contains a null character",
            ));
        }
        // SQLite prepares the first statement only; CPython then reads the rest.
        let (end, some) = first_statement(sql);
        let statement = self.db.prepare(&sql[..end]).map_err(seterror)?;
        if lstrip_sql(&sql.as_bytes()[end..]).is_some() {
            return Err(SqliteError::plain(
                "ProgrammingError",
                "You can only execute one statement at a time.",
            ));
        }
        Ok((statement, some))
    }
}

/// `_pysqlite_query_execute` for one statement: bind, the first step, the
/// description; then `body`.
fn run<R>(
    statement: &mut Statement<'_>,
    some: bool,
    args: &[Value],
    body: impl FnOnce(&mut Cursor<'_>) -> R,
) -> Result<R, SqliteError> {
    let needed = statement.parameter_count();
    if args.len() != needed {
        return Err(SqliteError::plain(
            "ProgrammingError",
            format!(
                "Incorrect number of bindings supplied. The current statement uses {needed}, and there are {} supplied.",
                args.len()
            ),
        ));
    }
    for (i, arg) in args.iter().enumerate() {
        bind(statement, i + 1, arg)?;
    }
    let names: Result<Vec<String>, _> = (0..statement.column_count())
        .map(|i| statement.column_name(i).map(str::to_owned))
        .collect();
    let mut rows = statement.raw_query();
    let pending = if some {
        match rows.next() {
            Ok(row) => row.map(|row| fetch_one_row(row, names.as_deref().unwrap_or_default())),
            Err(error) => return Err(seterror(error)),
        }
    } else {
        None
    };
    let names = names.map_err(|e| SqliteError::plain("UnicodeDecodeError", e.to_string()))?;
    let description = (!names.is_empty()).then(|| names.clone());
    let mut cursor = Cursor {
        rows,
        names,
        description,
        pending,
    };
    Ok(body(&mut cursor))
}

/// `bind_param` for one sequence item (1-based `pos`).
fn bind(statement: &mut Statement<'_>, pos: usize, arg: &Value) -> Result<(), SqliteError> {
    let bound = match arg {
        Value::None => statement.raw_bind_parameter(pos, Null),
        Value::Bool(b) => statement.raw_bind_parameter(pos, i64::from(*b)),
        Value::Int(n) => match n.decimal_unlimited().parse::<i64>().ok() {
            Some(n) => statement.raw_bind_parameter(pos, n),
            None => {
                return Err(SqliteError::plain(
                    "OverflowError",
                    "Python int too large to convert to SQLite INTEGER",
                ));
            }
        },
        Value::Float(f) => statement.raw_bind_parameter(pos, f),
        Value::Str(s) => match s.as_str() {
            Some(s) => statement.raw_bind_parameter(pos, s),
            None => {
                return Err(SqliteError::plain(
                    "UnicodeEncodeError",
                    "surrogates not allowed",
                ));
            }
        },
        Value::Bytes(b) => statement.raw_bind_parameter(pos, &b[..]),
        // shortcut: CPython adapts date and datetime (deprecated default adapters) and refuses the rest by
        // type name; Pietto binds none of them. Upgrade when a caller does.
        other => {
            return Err(SqliteError::plain(
                "ProgrammingError",
                format!(
                    "Error binding parameter {pos}: type '{}' is not supported",
                    type_name(other)
                ),
            ));
        }
    };
    bound.map_err(seterror)
}

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Decimal(_) => "decimal.Decimal",
        Value::Date(_) => "datetime.date",
        Value::Datetime(..) => "datetime.datetime",
        Value::Uuid(_) => "UUID",
        Value::List(_) => "list",
        Value::Timedelta { .. } => "datetime.timedelta",
        Value::Set(_) => "set",
        _ => "object",
    }
}

/// `_pysqlite_fetch_one_row` with the default `text_factory` (`str`).
fn fetch_one_row(row: &rusqlite::Row<'_>, names: &[String]) -> Result<Vec<Value>, SqliteError> {
    let count = row.as_ref().column_count();
    let mut values = Vec::with_capacity(count);
    for i in 0..count {
        let value = row.get_ref(i).map_err(seterror)?;
        values.push(match value {
            ValueRef::Null => Value::None,
            ValueRef::Integer(n) => Value::Int(n.into()),
            ValueRef::Real(f) => Value::Float(f),
            ValueRef::Text(t) => match std::str::from_utf8(t) {
                Ok(s) => Value::Str(PyStr::from(s)),
                Err(_) => return Err(decode_error(names.get(i).map_or("", String::as_str), t)),
            },
            ValueRef::Blob(b) => Value::Bytes(b.to_vec()),
        });
    }
    Ok(values)
}

/// The OperationalError for a TEXT value that is not UTF-8: `%s` stops at a
/// NUL, `PyOS_snprintf(buf, 199, ...)` keeps 198 bytes, and each byte past
/// ASCII reads as U+FFFD (the column name's too, measured on the oracle).
fn decode_error(column: &str, text: &[u8]) -> SqliteError {
    let text = text.split(|&c| c == 0).next().unwrap_or_default();
    let mut buf = format!("Could not decode to UTF-8 column '{column}' with text '").into_bytes();
    buf.extend_from_slice(text);
    buf.push(b'\'');
    buf.truncate(198);
    let text: String = buf
        .iter()
        .map(|&c| {
            if c.is_ascii() {
                char::from(c)
            } else {
                '\u{fffd}'
            }
        })
        .collect();
    SqliteError::plain("OperationalError", text)
}

/// A `sqlite3.Cursor` on one executed statement; CPython's look-ahead step
/// is kept: the row a fetch returns was stepped to by the previous fetch (or
/// `execute`), and the fetch steps past it.
pub struct Cursor<'s> {
    rows: Rows<'s>,
    names: Vec<String>,
    description: Option<Vec<String>>,
    /// The row the statement stands on (`None`: done, reset or failed).
    pending: Option<Result<Vec<Value>, SqliteError>>,
}

impl Cursor<'_> {
    /// The names in `description` (each Python entry is `(name, None x 6)`);
    /// `None` for a statement without columns.
    #[must_use]
    pub fn description(&self) -> Option<&[String]> {
        self.description.as_deref()
    }

    /// `fetchone()`.
    pub fn fetchone(&mut self) -> Result<Option<Vec<Value>>, SqliteError> {
        let row = match self.pending.take() {
            None => return Ok(None),
            Some(Ok(row)) => row,
            // The statement stays on the row: the next fetch fails the same way.
            Some(Err(error)) => {
                self.pending = Some(Err(error.clone()));
                return Err(error);
            }
        };
        match self.rows.next() {
            Ok(next) => self.pending = next.map(|next| fetch_one_row(next, &self.names)),
            Err(error) => return Err(seterror(error)),
        }
        Ok(Some(row))
    }

    /// `fetchmany(size)`: up to `size` rows; an error drops the rows read so far.
    pub fn fetchmany(&mut self, size: usize) -> Result<Vec<Vec<Value>>, SqliteError> {
        let mut rows = Vec::new();
        while rows.len() < size {
            match self.fetchone()? {
                Some(row) => rows.push(row),
                None => break,
            }
        }
        Ok(rows)
    }

    /// `fetchall()`.
    pub fn fetchall(&mut self) -> Result<Vec<Vec<Value>>, SqliteError> {
        let mut rows = Vec::new();
        while let Some(row) = self.fetchone()? {
            rows.push(row);
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::{Connection, decode_error, first_statement, lstrip_sql};

    #[test]
    fn interrupt_from_another_thread() {
        let conn = Connection::connect("file::memory:").expect("open");
        let handle = conn.interrupt_handle().expect("handle");
        let session = conn.session().expect("session");
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            handle.interrupt();
        });
        let sql =
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT sum(x) FROM c";
        let error = session.fetchall(sql, &[]).expect_err("interrupted");
        canceller.join().expect("join");
        assert_eq!(
            (error.class, error.sqlite_errorcode, error.message.as_str()),
            ("OperationalError", Some(9), "interrupted")
        );
    }

    #[test]
    fn a_copy_keeps_the_snapshot_and_rows_keep_their_bytes() {
        let source = Connection::connect("file::memory:").expect("open");
        let session = source.session().expect("session");
        let run = |sql: &str| session.fetchall(sql, &[]).expect("statement");
        run("CREATE TABLE t (x)");
        run("INSERT INTO t VALUES (1), (1.0), (CAST(X'FF' AS TEXT)), (X'00'), (NULL)");
        run("CREATE VIEW v AS SELECT x FROM t");
        run("BEGIN");
        let copy = source.copy().expect("copy");
        run("INSERT INTO t VALUES (2)");
        let kept = copy.session().expect("session");
        assert_eq!(
            kept.fetchall("SELECT x FROM t LIMIT 2", &[])
                .expect("rows")
                .len(),
            2
        );
        kept.fetchall("CREATE TABLE r (x)", &[]).expect("table");
        let mut rows = 0;
        let insert = "INSERT INTO r VALUES (?)";
        copy.rows_into("SELECT x FROM v", &copy, insert, true, || {
            rows += 1;
            rows < 6
        })
        .expect("rows");
        assert_eq!(rows, 5);
        let same = "SELECT COUNT(*) FROM r JOIN t ON r.rowid = t.rowid
                    AND typeof(r.x) = typeof(t.x) AND r.x IS t.x";
        let counted = kept.fetchall(same, &[]).expect("count");
        assert_eq!(counted, [vec![crate::Value::Int(5.into())]]);
        copy.rows_into("SELECT x FROM v", &copy, insert, true, || false)
            .expect("no row");
        let counted = kept.fetchall("SELECT COUNT(*) FROM r", &[]).expect("count");
        assert_eq!(counted, [vec![crate::Value::Int(5.into())]]);
    }

    #[test]
    fn statement_ends() {
        for (sql, end) in [
            ("SELECT 1", 8),
            ("SELECT 1; SELECT 2", 9),
            ("SELECT ';'; x", 11),
            ("SELECT 'a''b;'; x", 15),
            ("SELECT \"a;\" FROM [b;] -- c;\n; x", 29),
            ("SELECT `a;`/* ; */;", 19),
            ("SELECT 'open;", 13),
            ("SELECT 1 -- open;", 17),
        ] {
            assert_eq!(first_statement(sql), (end, true), "{sql}");
        }
        for (sql, end, token) in [
            ("", 0, false),
            (" ;; -- x", 8, false),
            ("; SELECT 1; 2", 11, true),
            ("/**/;'';", 8, true),
        ] {
            assert_eq!(first_statement(sql), (end, token), "{sql}");
        }
    }

    #[test]
    fn lstrip() {
        assert_eq!(lstrip_sql(b" -- tail"), None);
        assert_eq!(lstrip_sql(b" /* a */ \n"), None);
        assert_eq!(lstrip_sql(b" /* a "), None);
        assert_eq!(lstrip_sql(b" -- a\n SELECT 2"), Some(7));
        assert_eq!(lstrip_sql(b" - 1"), Some(1));
    }

    #[test]
    fn decode_text() {
        let e = decode_error("bad", b"a\xffb\0c");
        assert_eq!(
            e.message,
            "Could not decode to UTF-8 column 'bad' with text 'a\u{fffd}b'"
        );
        let e = decode_error("\u{e9}", "a\u{e9}\u{65e5}\u{ff}".as_bytes());
        assert_eq!(
            e.message,
            "Could not decode to UTF-8 column '\u{fffd}\u{fffd}' with text 'a\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}'"
        );
        let long = decode_error("c", &[b'x'; 300]);
        assert_eq!(long.message.len(), 198);
    }
}
