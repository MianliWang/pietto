//! Mirror of `pietto._project.project_execution_mysql_native` (`src/pietto/_project/project_execution_mysql_native.py`, 376 lines; Pietto 191f0eed).
//!
//! The pinned pure connection is pietto-drivers' `mysql::conn::Connection`. A `NativeStatement`
//! is plain data its owner drives (`execute(owner)`, `fetch(owner, count)`, `close(...)`); the
//! identities Python re-checks (`self.owner`, `self.connection is owner._owned_connection`,
//! `_root`) hold by construction: a statement lives only in its owner's statement list.

use pietto_drivers::Value as Native;
use pietto_drivers::mysql::conn::{BinaryResult, ConnectParams, Connection, Prepared, Row, Status};
use pietto_drivers::mysql::conversion::Field;
use pietto_drivers::mysql::errors::MyError;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;

use crate::_project::project_execution::{
    ExecutionError, ExecutionFailure, pinned, results_raised,
};
use crate::_project::project_execution_interrupt::connecting;
use crate::_project::project_execution_mysql::MySQLExecution;
use crate::_project::project_execution_reader::{MySQLColumnMeta, NativeMeta};
use crate::_project::project_execution_source::SourceAdmissionError;
use crate::_project::project_mysql_view_source::ViewSourceError;
use crate::_project::project_refinement_enumeration::atom;

/// py: `_project/project_execution_mysql_native.py:22`
/// The pinned closure of `pietto[execute-mysql]`, which is PyArrow alone: the connector is
/// compiled in, so no mysql-connector-python distribution is checked, found or imported
/// (ALPHA-COMPAT 5, lane l5depsdrop).
///
/// # Errors
/// [`pinned`]'s (EXECUTION_DEPENDENCY_MISSING, ARROW_DEPENDENCY_VERSION).
pub fn drivers() -> Result<(), Raised> {
    pinned()
}

/// py: `_project/project_execution_mysql_native.py:27`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MySQLFailure {
    pub phase: String,
    pub kind: String,
    pub sqlstate: Option<String>,
    pub vendor_code: Option<i64>,
    /// As `ExecutionFailureBase`'s.
    pub detail: Option<&'static str>,
}

/// What a MySQL attempt raises: Pietto's own exception (class and code), or the driver's
/// unchanged (its class, `errno` and `sqlstate`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MySQLError {
    Raised(Raised),
    Driver(MyError),
}
impl From<Raised> for MySQLError {
    fn from(raised: Raised) -> Self {
        Self::Raised(raised)
    }
}
impl From<MyError> for MySQLError {
    fn from(error: MyError) -> Self {
        // Pietto's own `_switch_auth_strategy` guard raises inside the driver.
        if error.class == "ExecutionError" {
            return ExecutionError::new(&error.message).into();
        }
        Self::Driver(error)
    }
}
impl From<ExecutionError> for MySQLError {
    fn from(error: ExecutionError) -> Self {
        Self::Raised(error.into())
    }
}
impl From<SourceAdmissionError> for MySQLError {
    fn from(error: SourceAdmissionError) -> Self {
        Self::Raised(Raised::new("SourceAdmissionError", &error.0))
    }
}
impl From<ViewSourceError> for MySQLError {
    fn from(error: ViewSourceError) -> Self {
        Self::Raised(Raised::new("ViewSourceError", &error.0))
    }
}
impl From<crate::py::ValueError> for MySQLError {
    fn from(error: crate::py::ValueError) -> Self {
        Self::Raised(Raised::value_error(&error.0))
    }
}
impl From<pietto_results::_project::project_result_contract::Raise> for MySQLError {
    fn from(error: pietto_results::_project::project_result_contract::Raise) -> Self {
        Self::Raised(results_raised(error))
    }
}
impl MySQLError {
    /// `getattr(error, "errno", None)` when it is an int.
    #[must_use]
    pub fn errno(&self) -> Option<i32> {
        match self {
            Self::Raised(_) => None,
            Self::Driver(error) => error.errno,
        }
    }

    /// A socket timeout can share errno 3024 with the server's statement timeout.
    pub(super) fn socket_timeout(&self) -> bool {
        matches!(self, Self::Driver(error)
            if matches!(error.class, "ReadTimeoutError" | "WriteTimeoutError" | "ConnectionTimeoutError"))
    }

    /// Whether the server had no memory left for a temporary table of its own, which a statement
    /// reads more than once.
    #[must_use]
    pub fn lost_temporary_table(&self) -> bool {
        matches!(self, Self::Driver(error)
            if error.errno == Some(1146) && own_temporary_table(&error.message))
    }
}

/// Whether the text of MySQL's error 1146 names a temporary table of the server, by its file, as
/// `Table './tmp/#sql1_d_1fc3'`: a table that a query reads has its database, `Table 'app.orders'`.
#[must_use]
pub fn own_temporary_table(text: &str) -> bool {
    ["/#sql", "\\#sql"].iter().any(|file| text.contains(file))
}

pub(crate) fn exec(code: &str) -> MySQLError {
    ExecutionError::new(code).into()
}

/// py: `_project/project_execution_mysql_native.py:31`
#[must_use]
pub fn failure(error: &MySQLError, phase: &str) -> ExecutionFailure {
    let (kind, sqlstate, code) = match error {
        MySQLError::Raised(raised) => (raised.class.to_owned(), None, None),
        MySQLError::Driver(error) => (
            error.class.to_owned(),
            error.sqlstate.clone(),
            error.errno.map(i64::from),
        ),
    };
    let limit = "EXECUTION_RESOURCE_LIMIT";
    ExecutionFailure::MySQLFailure(std::sync::Arc::new(MySQLFailure {
        phase: phase.to_owned(),
        kind,
        sqlstate,
        vendor_code: code,
        detail: (*error == exec(limit)).then_some(limit),
    }))
}

/// The transport identity `transport_state` compares.
pub type Transport = (Option<u32>, bool);

/// py: `_project/project_execution_mysql_native.py:41`
/// shortcut: Python compares the socket, TLS socket and protocol objects by identity; Pietto
/// never reconnects an owned connection, and one that a timeout closed answers no command, so the
/// session id and TLS state stand for them. Upgrade if an owner ever reconnects.
#[must_use]
pub fn transport_state(connection: &Connection) -> Transport {
    (connection.connection_id(), connection.ssl_active())
}

/// A Python argument as the driver binds it (`PyValue::Other` binds as an opaque object, which
/// the driver refuses as Connector/Python does).
#[must_use]
pub fn native_argument(value: &PyValue) -> Native {
    use pietto_project_core::ports::DecimalValue as D;
    use pyvalue::datetime::{Date, Datetime};
    use pyvalue::decimal::DecimalValue as N;
    let date = |d: &pietto_project_core::ports::Date| Date {
        year: d.year,
        month: d.month,
        day: d.day,
    };
    match value {
        PyValue::None => Native::None,
        PyValue::Bool(b) => Native::Bool(*b),
        PyValue::Int(n) => Native::Int(n.clone()),
        PyValue::Float(x) => Native::Float(*x),
        PyValue::Str(s) => Native::Str(s.clone()),
        PyValue::Decimal(D::Finite(d)) => Native::Decimal(N::Finite(d.clone())),
        PyValue::Decimal(D::Infinite { negative }) => Native::Decimal(N::Infinite {
            negative: *negative,
        }),
        PyValue::Decimal(D::NaN {
            negative,
            signaling,
            payload,
        }) => Native::Decimal(N::NaN {
            negative: *negative,
            signaling: *signaling,
            payload: payload.clone(),
        }),
        PyValue::Date(d) => Native::Date(date(d)),
        PyValue::Datetime(t) => Native::Datetime(
            Datetime {
                date: date(&t.date),
                hour: t.hour,
                minute: t.minute,
                second: t.second,
                microsecond: t.microsecond,
                utcoffset: t.utcoffset.map(|seconds| seconds * 1_000_000),
            },
            None,
        ),
        PyValue::Uuid(u) => Native::Uuid(*u),
        PyValue::Other => Native::Unported {
            oid: 0,
            text: Vec::new(),
        },
    }
}

/// The driver's column 9-tuples as the reader sees them.
#[must_use]
pub fn native_meta(fields: &[Field]) -> Vec<NativeMeta> {
    (fields.iter())
        .map(|f| {
            NativeMeta::MySQL(MySQLColumnMeta {
                name: f.name.clone(),
                type_code: i64::from(f.type_code),
                null_ok: Some(i64::from(f.null_ok)),
                flags: i64::from(f.flags),
                charset: i64::from(f.charset),
                column_length: f.column_length,
                decimals: f.decimals,
            })
        })
        .collect()
}

/// Which owned connection a control read uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Data,
    Control,
}

pub(crate) fn text(value: &str) -> Native {
    Native::Str(pyvalue::PyStr::from(value))
}

/// py: `_project/project_execution_mysql_native.py:51`
/// Connect one owned connection; the caller registers it first (Python appends the unconnected
/// handle to `owner._connections`).
///
/// # Errors
/// `EXECUTION_AMBIENT_CONNECTION_PROFILE`, the owner's checkpoint, the driver's (including
/// `MYSQL_AUTHENTICATION_PROFILE`), `MYSQL_CONNECTION_PROFILE`.
pub fn connect(
    owner: &MySQLExecution,
    connection: &mut Connection,
    control: bool,
) -> Result<(), MySQLError> {
    if std::env::var_os("SSLKEYLOGFILE").is_some() {
        return Err(exec("EXECUTION_AMBIENT_CONNECTION_PROFILE"));
    }
    drivers()?;
    let side = if control { "control" } else { "data" };
    owner.event("connection_registered", vec![text(side)]);
    owner._checkpoint()?;
    let a = owner.access().clone();
    let timeout = owner._remaining()?.ceil().clamp(1.0, 10.0) as u64;
    let mut own = std::mem::replace(connection, Connection::new());
    let (own, connected) = connecting(
        || owner.shared.is_set(),
        move || {
            let connected = own.connect(&ConnectParams {
                host: &a.host,
                port: u16::try_from(a.port).unwrap_or(0),
                database: &a.database,
                user: &a.user,
                password: &a.password,
                connection_timeout: timeout,
                read_timeout: 10,
                write_timeout: 2,
                ssl_ca: &a.ca_file,
                verify_identity: a.verify_identity,
            });
            (own, connected)
        },
    )?;
    *connection = own;
    connected?;
    owner._checkpoint()?;
    let version = connection.tls_version();
    if !connection.ssl_active()
        || !matches!(version, Some("TLSv1.2" | "TLSv1.3"))
        || connection.auth_strategy() != Some("caching_sha2_password")
    {
        return Err(exec("MYSQL_CONNECTION_PROFILE"));
    }
    owner.event(
        "connection_profile",
        vec![
            text(side),
            text(version.unwrap_or_default()),
            text("caching_sha2_password"),
        ],
    );
    Ok(())
}

/// What a statement of [`read_control`] is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Read,
    /// A scan of the data, which the server ends after at most 10 s ([`mysql_bound`]): its dates
    /// that no calendar has come as text.
    Scan,
    /// An EXPLAIN, which gives notes.
    Explain,
    /// The end of the transaction, whatever ended the attempt.
    Cleanup,
}

impl Control {
    /// The seconds that the client waits for a packet: past the server's bound of a scan, whose
    /// error 3024 leaves the connection usable, as a wait that ends does not.
    fn wait(self) -> u64 {
        match self {
            Self::Read | Self::Explain | Self::Cleanup => 10,
            Self::Scan => 15,
        }
    }
}

/// py: `_project/project_execution_mysql_native.py:133`
/// Only internal session/context/admission SQL; no callback or public SQL API. `max_rows` counts
/// rows of the result, so only `max_bytes` bounds these. The caller passes
/// the connection it holds (`channel` names it: the control connection is held under the gate).
///
/// # Errors
/// `MYSQL_UNREAD_CONTEXT`, the owner's checkpoint and charge, `EXECUTION_RESOURCE_LIMIT`,
/// `MYSQL_CONTROL_WARNING` or, of a scan, whose data can cause it, `MYSQL_SCAN_WARNING`, the
/// driver's; a failed cursor close when nothing else failed.
pub fn read_control(
    owner: &MySQLExecution,
    connection: &mut Connection,
    channel: Channel,
    sql: &str,
    arguments: &[Native],
    control: Control,
) -> Result<(Vec<Field>, Vec<Row>), MySQLError> {
    if connection.unread_result() {
        return Err(exec("MYSQL_UNREAD_CONTEXT"));
    }
    let cleanup = control == Control::Cleanup;
    if !cleanup {
        owner._checkpoint()?;
    }
    let mut cursor = connection.cursor(Some(control.wait()), Some(2))?;
    connection.lost_dates = control == Control::Scan;
    let batch = usize::try_from(owner.request.limits.batch_rows).unwrap_or(0);
    let result = (|| {
        cursor.execute(connection, sql, arguments)?;
        let metadata = (cursor.description())
            .map(<[Field]>::to_vec)
            .unwrap_or_default();
        let mut rows = Vec::new();
        if !metadata.is_empty() {
            loop {
                let fetched = cursor.fetchmany(connection, batch)?;
                if fetched.is_empty() {
                    break;
                }
                rows.extend(fetched.iter().cloned());
                // `max_bytes` bounds these rows; `max_rows` counts only what is delivered.
                owner._charge_internal(&fetched)?;
                if !cleanup {
                    owner._checkpoint()?;
                }
            }
        }
        let count = cursor.warning_count();
        if count != 0 && control == Control::Scan {
            return Err(exec("MYSQL_SCAN_WARNING"));
        }
        if count != 0 {
            if control != Control::Explain
                || !sql.starts_with("EXPLAIN SELECT ")
                || !arguments.is_empty()
            {
                return Err(exec("MYSQL_CONTROL_WARNING"));
            }
            cursor.execute(connection, "SHOW WARNINGS", &[])?;
            let diagnostics = cursor.fetchmany(connection, usize::from(count) + 1)?;
            owner._charge_internal(&diagnostics)?;
            let note = |row: &Row| {
                matches!(row.first(), Some(Native::Str(s)) if *s == "Note")
                    && matches!(row.get(1), Some(Native::Int(n)) if *n == 1003.into())
            };
            if diagnostics.len() != usize::from(count) || !diagnostics.iter().all(note) {
                return Err(exec("MYSQL_CONTROL_WARNING"));
            }
            if cursor.fetchone(connection)?.is_some() {
                return Err(exec("MYSQL_CONTROL_WARNING"));
            }
            let notes = (diagnostics.iter())
                .map(|row| Native::List(row[..2].to_vec()))
                .collect();
            owner.event("explain_notes", vec![Native::List(notes)]);
        }
        Ok((metadata, rows))
    })();
    match cursor.close(connection) {
        Ok(_) => result,
        Err(error) => {
            let error = MySQLError::from(error);
            owner.cleanup_error(failure(&error, "control_close"));
            // A cursor that did not close stays owned; the owner's finish closes it again.
            owner.keep_cursor(channel, cursor);
            result.and(Err(error))
        }
    }
}

/// The source of `NativeStatement::id`.
static STATEMENTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// py: `_project/project_execution_mysql_native.py:193`
/// Owned prepare -> execute -> binary EOF -> close-send, never reusable.
#[derive(Debug)]
pub struct NativeStatement {
    /// The statement's identity (Python's `is`).
    pub id: u64,
    pub sql: Vec<u8>,
    pub arguments: Vec<PyValue>,
    pub purpose: &'static str,
    pub prepared: Option<Prepared>,
    pub statement_id: Option<u32>,
    pub _prepared_state: Option<Prepared>,
    pub metadata: Vec<Field>,
    pub metadata_eof: Option<Status>,
    pub terminal: Option<Status>,
    pub close_send: &'static str,
    pub closed: bool,
    pub executed: bool,
}
impl PartialEq for NativeStatement {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for NativeStatement {}
impl std::hash::Hash for NativeStatement {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl NativeStatement {
    /// py: line 196
    /// Python's type refusals (`MYSQL_STATEMENT_OWNER`) are the parameters' types here; the
    /// owner appends the statement to its own list.
    #[must_use]
    pub fn new(sql: Vec<u8>, arguments: Vec<PyValue>, purpose: &'static str) -> Self {
        Self {
            id: STATEMENTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            sql,
            arguments,
            purpose,
            prepared: None,
            statement_id: None,
            _prepared_state: None,
            metadata: Vec::new(),
            metadata_eof: None,
            terminal: None,
            close_send: "NOT_STARTED",
            closed: false,
            executed: false,
        }
    }

    /// py: line 219
    ///
    /// # Errors
    /// `MYSQL_STATEMENT_IDENTITY`, the owner's lifetime, `MYSQL_PREPARED_IDENTITY`, the owner's
    /// checkpoint.
    pub fn verify(&self, owner: &MySQLExecution) -> Result<(), MySQLError> {
        if self.closed {
            return Err(exec("MYSQL_STATEMENT_IDENTITY"));
        }
        owner._verify_lifetime()?;
        if self._prepared_state.is_some() && self._prepared_state != self.prepared {
            return Err(exec("MYSQL_PREPARED_IDENTITY"));
        }
        owner._checkpoint()?;
        Ok(())
    }

    /// py: line 251
    ///
    /// # Errors
    /// `MYSQL_SCAN_WARNING` for a warning, which a view's own SQL can cause, `MYSQL_PROTOCOL_STATUS`.
    pub fn _packet(&self, packet: &Status, transaction: bool) -> Result<(), MySQLError> {
        let flag = packet.status_flag();
        if packet.warning_count() != 0 {
            return Err(exec("MYSQL_SCAN_WARNING"));
        }
        if flag & 8 != 0 || transaction && flag & (1 | 8192) != (1 | 8192) {
            return Err(exec("MYSQL_PROTOCOL_STATUS"));
        }
        Ok(())
    }

    /// py: line 262
    ///
    /// # Errors
    /// `verify`'s, `MYSQL_STATEMENT_REUSE`, the owner's submission check and operation gate,
    /// `MYSQL_PREPARED_METADATA`, `MYSQL_RESULT_KIND`, `MYSQL_PROTOCOL_STATUS`, the driver's.
    pub fn execute(&mut self, owner: &MySQLExecution) -> Result<Vec<Field>, MySQLError> {
        self.verify(owner)?;
        if self.prepared.is_some() || self.executed || owner.data(|c| c.unread_result())? {
            return Err(exec("MYSQL_STATEMENT_REUSE"));
        }
        owner._verify_submission(self)?;
        owner._begin_operation(self.id)?;
        let result = self._execute(owner);
        // Python's `finally`: an identity failure here replaces the body's.
        owner._end_operation(self.id)?;
        result?;
        Ok(self.metadata.clone())
    }

    fn _execute(&mut self, owner: &MySQLExecution) -> Result<(), MySQLError> {
        let timeout = owner._timeout()?;
        let prepared = owner.data(|c| c.cmd_stmt_prepare(&self.sql, Some(timeout), Some(2)))??;
        if prepared.statement_id > 0 {
            self.statement_id = Some(prepared.statement_id);
        }
        self.prepared = Some(prepared.clone());
        if prepared.statement_id == 0
            || prepared.warning_count != 0
            || usize::from(prepared.num_params) != self.arguments.len()
            || prepared.parameters.len() != self.arguments.len()
            || usize::from(prepared.num_columns) != prepared.columns.len()
        {
            return Err(exec("MYSQL_PREPARED_METADATA"));
        }
        self._prepared_state = Some(prepared.clone());
        self.verify(owner)?;
        owner._verify_submission(self)?;
        let data: Vec<Native> = self.arguments.iter().map(native_argument).collect();
        let timeout = owner._timeout()?;
        let result = owner.data(|c| {
            c.cmd_stmt_execute(
                prepared.statement_id,
                &data,
                prepared.parameters.len(),
                0,
                Some(timeout),
                Some(2),
            )
        })??;
        let BinaryResult::Rows(count, columns, eof) = result else {
            return Err(exec("MYSQL_RESULT_KIND"));
        };
        if count != columns.len() as u64 {
            return Err(exec("MYSQL_RESULT_KIND"));
        }
        self.metadata = columns;
        self.metadata_eof = Some(eof.clone());
        self.executed = true;
        // Pinned low-level API requires this public-property bookkeeping. Only get_rows
        // reading the actual EOF may clear it.
        owner.data(|c| c.set_unread_result(true))?;
        self._packet(&eof, true)?;
        owner._checkpoint()?;
        Ok(())
    }

    /// py: line 322
    ///
    /// # Errors
    /// `verify`'s, `MYSQL_ROWSET_LIFETIME`, the operation gate, `MYSQL_BATCH_ARITY`,
    /// `MYSQL_PROTOCOL_STATUS`, `MYSQL_ROWSET_TERMINAL`, the driver's.
    pub fn fetch(&mut self, owner: &MySQLExecution, count: usize) -> Result<Vec<Row>, MySQLError> {
        self.verify(owner)?;
        if !self.executed || self.terminal.is_some() || !owner.data(|c| c.unread_result())? {
            return Err(exec("MYSQL_ROWSET_LIFETIME"));
        }
        owner._begin_operation(self.id)?;
        let result = self._fetch(owner, count);
        owner._end_operation(self.id)?;
        result
    }

    fn _fetch(&mut self, owner: &MySQLExecution, count: usize) -> Result<Vec<Row>, MySQLError> {
        let (mut rows, mut terminal) = (Vec::new(), None);
        let timeout = owner._timeout()?;
        // One packet per call: the pinned read_binary_result appends the previous row again
        // when an ERR packet follows one, and only a call that has read no row raises the ERR.
        while rows.len() < count && terminal.is_none() {
            let (batch, eof) =
                owner.data(|c| c.get_rows(Some(1), true, &self.metadata, Some(timeout)))??;
            rows.extend(batch);
            terminal = eof;
        }
        if rows.len() > count {
            return Err(exec("MYSQL_BATCH_ARITY"));
        }
        if let Some(terminal) = terminal {
            self._packet(&terminal, true)?;
            if owner.data(|c| c.unread_result())? {
                return Err(exec("MYSQL_ROWSET_TERMINAL"));
            }
            self.terminal = Some(terminal);
        }
        owner._checkpoint()?;
        Ok(rows)
    }

    /// py: line 358
    ///
    /// # Errors
    /// `MYSQL_PREPARED_IDENTITY`, the driver's close-send error.
    pub fn close(
        &mut self,
        connection: Option<&mut Connection>,
        discard: bool,
    ) -> Result<(), MySQLError> {
        if self.closed {
            return Ok(());
        }
        match (self.statement_id, connection) {
            (None, _) => self.close_send = "NO_RETURNED_STATEMENT",
            (Some(_), None) => self.close_send = "NOT_SENT_CONNECTION_DISCARDED",
            (Some(_), Some(c)) if discard || c.unread_result() => {
                self.close_send = "NOT_SENT_CONNECTION_DISCARDED";
            }
            (Some(id), Some(c)) => {
                if self._prepared_state.is_some() && self._prepared_state != self.prepared {
                    return Err(exec("MYSQL_PREPARED_IDENTITY"));
                }
                self.close_send = "STARTED";
                c.cmd_stmt_close(id, Some(2), Some(2))?;
                self.close_send = "COMPLETE_NO_ACK";
            }
        }
        self.closed = true;
        Ok(())
    }

    /// `tuple(atom(v) for v in self.arguments) == tuple(atom(v) for v in arguments)`.
    ///
    /// # Errors
    /// `atom`'s.
    pub fn same_arguments(&self, arguments: &[PyValue]) -> Result<bool, MySQLError> {
        let atoms = |values: &[PyValue]| {
            (values.iter())
                .map(atom)
                .collect::<Result<Vec<_>, crate::py::ValueError>>()
        };
        Ok(atoms(&self.arguments)? == atoms(arguments)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::_project::project_premise_verification::mysql_bound;

    fn eof(status_flag: u16, warning_count: u16) -> Status {
        Status::Eof {
            warning_count,
            status_flag,
        }
    }

    #[test]
    fn packets_need_a_read_only_transaction_without_warnings_or_more_results() {
        let s = NativeStatement::new(b"SELECT 1".to_vec(), Vec::new(), "query");
        assert!(s._packet(&eof(1 | 8192, 0), true).is_ok());
        assert!(s._packet(&eof(1, 0), false).is_ok());
        for (flag, warnings, label) in [
            (1, 0, "MYSQL_PROTOCOL_STATUS"),
            (8192, 0, "MYSQL_PROTOCOL_STATUS"),
            (1 | 8192 | 8, 0, "MYSQL_PROTOCOL_STATUS"),
            (1 | 8192, 1, "MYSQL_SCAN_WARNING"),
        ] {
            assert_eq!(s._packet(&eof(flag, warnings), true), Err(exec(label)));
        }
    }

    #[test]
    fn a_client_waits_for_a_scan_past_the_bound_of_its_server() {
        let hint = mysql_bound(f64::MAX);
        assert_eq!(hint, "MAX_EXECUTION_TIME(10000)");
        assert!(Control::Scan.wait() > 10);
    }

    #[test]
    fn failures_keep_the_driver_errno_as_the_vendor_code() {
        let driver = MySQLError::from(MyError::from_server(1317, Some("70100"), "interrupted"));
        assert_eq!(driver.errno(), Some(1317));
        let ExecutionFailure::MySQLFailure(f) = failure(&driver, "query") else {
            panic!("a MySQL failure")
        };
        assert_eq!(
            (f.phase.as_str(), f.sqlstate.as_deref(), f.vendor_code),
            ("query", Some("70100"), Some(1317))
        );
        // Pietto's own guard raised inside the driver is Pietto's ExecutionError.
        let guard = MyError::client("ExecutionError", None, "MYSQL_AUTHENTICATION_PROFILE");
        assert_eq!(
            MySQLError::from(guard),
            exec("MYSQL_AUTHENTICATION_PROFILE")
        );
    }
}
