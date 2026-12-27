//! Mirror of `pietto._project.project_execution_postgres` (`src/pietto/_project/project_execution_postgres.py`, 1240 lines; Pietto 191f0eed).
//!
//! One private PostgreSQL attempt over pietto-drivers' psycopg-shaped client. The parts another
//! thread touches (Python's `_lock` and what it guards, the cancel event, the connection's cancel
//! handle) live in `PostgresControl`, shared with the deadline timer and the control lane
//! (`PostgresExecution::control`); everything else belongs to the thread that iterates the owner.
//! Python's identity re-checks of owned attributes (`_connection is _owned_connection`, `_cursor
//! is _owned_cursor`, `guards is _owned_guards`, `enumeration is _owned_enumeration`, ...) hold by
//! construction: each is one private field here.

use std::cell::{Ref, RefCell, RefMut};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pietto_drivers::Value as Native;
use pietto_drivers::postgres::adapt::Param;
use pietto_drivers::postgres::conn::{
    CancelHandle, Column, ConnectParams, Connection, Cursor, RESULT_SIZE, SslMode,
    TransactionStatus,
};
use pietto_drivers::postgres::errors::PgError;
use pietto_emit::_project::project_premise_proof::{RelationFacts, RelationPremises};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_verification_scope::boundary;
use pietto_results::_project::project_arrow_interop::ManagedBatch;
use pietto_results::_project::project_arrow_result::Value;
use pietto_results::_project::project_result_output::source_read_columns;
use pietto_sql::sql::server_limits::outgrows_jit;
use pyvalue::PyStr;

use crate::_project::project_check_execution::{CheckOwner, ROLLBACK_TO_SAVEPOINT, SAVEPOINT};
use crate::_project::project_execution::{
    CompiledExecution, CompiledOwner, ExecutionError, ExecutionFailure, ExecutionFailureBase,
    ExecutionOutcome, ExecutionRequest, RowSecurity, execution_arguments, pinned, refuse_ambient,
    request_state, results_raised, verify_compiled_owner, verify_execution_limits,
    verify_execution_request, verify_mode,
};
use crate::_project::project_execution_binding_verification::State;
use crate::_project::project_execution_interrupt::{connecting, watch};
use crate::_project::project_execution_nested::{read_batch, reads_collection, returns_collection};
use crate::_project::project_execution_postgres_adbc_native::{CONTEXT_SQL, JIT_OFF_SQL, SETTINGS};
use crate::_project::project_execution_reader::{ExecutionPayloads, NativeMeta, PgColumnMeta};
use crate::_project::project_execution_source::{
    AdmissionRaise, ConnectionIdentity, RetainedSourceRequirement, SourceAdmission,
    SourceAdmissions, admit_postgres_source, admit_postgres_sources,
};
use crate::_project::project_guard_context::{
    GuardContext, GuardOwner, admit_postgres_guard_context, refresh_postgres_guard_context,
};
use crate::_project::project_guard_runtime::{
    GuardRequest, GuardRun, GuardedExecutionRequest, verify_guarded_execution,
};
use crate::_project::project_postgres_source_assurance::{
    SQL, SourceQualification, hold_qualified, lock_sources, qualify_sources, reads_once, scans_once,
};
use crate::_project::project_premise_verification::{
    FailedPremise, PremiseOwner, postgres_facts, verify_premises,
};
use crate::_project::project_refinement_enumeration::{
    _size, Enumeration, PageRequest, RefinedExecutionRequest, RefinementState, attempt_clock,
    refinement_state, value_size, verify_refined_execution,
};
use crate::py::{ArtifactFields, PostgresAccessOrMySQLAccess as Access};

/// What an attempt raises: Pietto's own exception (class and code), or the driver's unchanged
/// (its class and SQLSTATE; its message is read only for the cancel observation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnerError {
    Raised(Raised),
    Driver(PgError),
}
impl From<Raised> for OwnerError {
    fn from(raised: Raised) -> Self {
        Self::Raised(raised)
    }
}
impl From<PgError> for OwnerError {
    fn from(error: PgError) -> Self {
        Self::Driver(error)
    }
}
impl From<ExecutionError> for OwnerError {
    fn from(error: ExecutionError) -> Self {
        Self::Raised(error.into())
    }
}
impl From<AdmissionRaise> for OwnerError {
    fn from(error: AdmissionRaise) -> Self {
        match error {
            AdmissionRaise::Raised(raised) => Self::Raised(raised),
            AdmissionRaise::Driver(error) => Self::Driver(error),
        }
    }
}
impl From<pietto_results::_project::project_result_contract::Raise> for OwnerError {
    fn from(error: pietto_results::_project::project_result_contract::Raise) -> Self {
        Self::Raised(results_raised(error))
    }
}
impl From<crate::py::ValueError> for OwnerError {
    fn from(error: crate::py::ValueError) -> Self {
        Self::Raised(Raised::value_error(&error.0))
    }
}
impl OwnerError {
    /// `getattr(error, "sqlstate", None)`.
    #[must_use]
    pub fn sqlstate(&self) -> Option<&str> {
        match self {
            Self::Raised(_) => None,
            Self::Driver(error) => error.sqlstate.as_deref(),
        }
    }
}

fn exec(code: &str) -> OwnerError {
    ExecutionError::new(code).into()
}

/// `bytes.decode("utf-8")` of a statement.
fn utf8(sql: &[u8]) -> Result<String, OwnerError> {
    String::from_utf8(sql.to_vec())
        .map_err(|_| Raised::new("UnicodeDecodeError", "'utf-8' codec can't decode bytes").into())
}

/// py: `_project/project_execution_postgres.py:63`
/// The pinned closure of `pietto[execute-postgres]`, which is PyArrow alone: the client is
/// compiled in, so no psycopg distribution is checked, found or imported, and `PSYCOPG_IMPL` or
/// a findable `psycopg_c` selects nothing (PL.149; ALPHA-COMPAT 5, lane l5pgdeps).
///
/// # Errors
/// [`pinned`]'s (EXECUTION_DEPENDENCY_MISSING, ARROW_DEPENDENCY_VERSION).
pub fn drivers() -> Result<(), Raised> {
    pinned()
}

/// py: `_project/project_execution_postgres.py:98`
/// Whether one of psycopg's own exception classes raised `error`.
#[must_use]
pub fn driver_error(error: &OwnerError) -> bool {
    matches!(error, OwnerError::Driver(_))
}

/// `math.ceil(x)` of a finite float.
fn ceil(x: f64) -> i64 {
    x.ceil() as i64
}

/// py: `_project/project_execution_postgres.py:104`
///
/// # Errors
/// `EXECUTION_AMBIENT_CONNECTION_PROFILE`, `drivers()`'s, `EXECUTION_NULL_DEVICE`,
/// `EXECUTION_TARGET` for an access of another engine, `connecting`'s, the driver's connection
/// error.
pub fn _connect(
    request: &ExecutionRequest,
    cancelled: impl Fn() -> bool,
) -> Result<Connection, OwnerError> {
    refuse_ambient(&["PG"])?;
    // The Arrow owner loads before the connection: without PyArrow the attempt is refused here,
    // never after the server ran its statement.
    drivers()?;
    // As on the ADBC route, a child of the null character device names no CA, CRL, client
    // certificate or key, so the client never falls back to the ~/.postgresql defaults.
    if !null_device() {
        return Err(exec("EXECUTION_NULL_DEVICE"));
    }
    let Access::PostgresAccess(a) = &request.access else {
        return Err(exec("EXECUTION_TARGET"));
    };
    let seconds = request.limits.seconds;
    let mut options = format!(
        "-c statement_timeout={} -c client_encoding=UTF8 -c search_path=pg_catalog -c extra_float_digits=1",
        ceil(seconds * 1000.0).clamp(1, STATEMENT_LIMIT)
    );
    if request.route == "postgres_rows" {
        // `CONTEXT_SQL` sets the style of dates, and keeps the server's order of day and month.
        options.push_str(" -c timezone=UTC -c standard_conforming_strings=on");
    } else {
        options.push_str(" -c DateStyle=ISO,MDY");
    }
    let sslmode = match (a.ca_file.is_some(), a.sslmode.as_str()) {
        (true, _) => SslMode::VerifyFull,
        (false, "require") => SslMode::Require,
        (false, "disable") => SslMode::Disable,
        // verify_execution_request admits only these two.
        _ => return Err(exec("EXECUTION_TARGET")),
    };
    let params = ConnectParams {
        host: a.host.clone(),
        port: u16::try_from(a.port).map_err(|_| exec("EXECUTION_TARGET"))?,
        dbname: a.database.clone(),
        user: a.user.clone(),
        password: a.password.clone(),
        sslmode,
        ca_file: a.ca_file.clone(),
        channel_binding_required: a.sslmode == "require",
        require_scram: true,
        connect_timeout: ceil(seconds).clamp(2, 10) as u32,
        options,
        application_name: "pietto_private_execution".to_owned(),
    };
    Ok(connecting(cancelled, move || {
        Connection::connect(&params)
    })??)
}

/// `stat.S_ISCHR(Path("/dev/null").stat().st_mode)` (0 when the stat fails).
pub(crate) fn null_device() -> bool {
    // Test seam (feature `forge-hooks`): `monkeypatch.setattr(pg, "Path", Device)`: the stat of
    // the path (`Ok(is a character device)`, or the stat's error).
    #[cfg(feature = "forge-hooks")]
    if let Some(stat) = pietto_emit::_project::forge_hooks::hook::<fn(&str) -> std::io::Result<bool>>(
        "project_execution_postgres.Path.stat",
    ) {
        return stat("/dev/null").unwrap_or(false);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        std::fs::metadata("/dev/null").is_ok_and(|m| m.file_type().is_char_device())
    }
    #[cfg(not(unix))]
    {
        false
    }
}

/// py: `_project/project_execution_postgres.py:156`
/// Structured failure identity; credentials, SQL and values never enter text.
#[must_use]
pub fn failure(error: &OwnerError, phase: &str) -> ExecutionFailure {
    let (kind, sqlstate) = match error {
        OwnerError::Raised(raised) => (raised.class.to_owned(), None),
        OwnerError::Driver(error) => (error.class.to_owned(), error.sqlstate.clone()),
    };
    let limit = "EXECUTION_RESOURCE_LIMIT";
    ExecutionFailure::ExecutionFailureBase(Arc::new(ExecutionFailureBase {
        phase: phase.to_owned(),
        kind,
        sqlstate,
        detail: (*error == exec(limit)).then_some(limit),
    }))
}

/// A carrier value as the parameter psycopg adapts.
///
/// # Errors
/// psycopg's `ProgrammingError` for a value it cannot adapt.
pub fn param(value: &PyValue) -> Result<Param, PgError> {
    use pietto_project_core::ports::DecimalValue as D;
    use pyvalue::datetime::{Date, Datetime};
    use pyvalue::decimal::DecimalValue as N;
    let date = |d: &pietto_project_core::ports::Date| Date {
        year: d.year,
        month: d.month,
        day: d.day,
    };
    Ok(match value {
        PyValue::None => Param::None,
        PyValue::Bool(b) => Param::Bool(*b),
        PyValue::Int(n) => Param::Int(n.clone()),
        PyValue::Float(x) => Param::Float(*x),
        PyValue::Str(s) => Param::Str(s.clone()),
        PyValue::Decimal(D::Finite(d)) => Param::Decimal(N::Finite(d.clone())),
        PyValue::Decimal(D::Infinite { negative }) => Param::Decimal(N::Infinite {
            negative: *negative,
        }),
        PyValue::Decimal(D::NaN {
            negative,
            signaling,
            payload,
        }) => Param::Decimal(N::NaN {
            negative: *negative,
            signaling: *signaling,
            payload: payload.clone(),
        }),
        PyValue::Date(d) => Param::Date(date(d)),
        PyValue::Datetime(t) => Param::Datetime(Datetime {
            date: date(&t.date),
            hour: t.hour,
            minute: t.minute,
            second: t.second,
            microsecond: t.microsecond,
            utcoffset: t.utcoffset.map(|seconds| seconds * 1_000_000),
        }),
        PyValue::Uuid(u) => Param::Uuid(*u),
        PyValue::Other => {
            return Err(PgError::client(
                "ProgrammingError",
                "cannot adapt type: no dumper registered",
            ));
        }
    })
}

/// The parameters of one `cursor.execute(sql, arguments)`.
///
/// # Errors
/// `param`'s.
pub fn params(arguments: &[PyValue]) -> Result<Vec<Param>, PgError> {
    arguments.iter().map(param).collect()
}

/// A driver cell as the results layer's value (the Python object psycopg returns).
#[must_use]
pub fn result_value(value: Native) -> Value {
    use pietto_project_core::ports::{Date, Datetime, DecimalValue as D};
    use pyvalue::decimal::DecimalValue as N;
    let date = |d: pyvalue::datetime::Date| Date {
        year: d.year,
        month: d.month,
        day: d.day,
    };
    match value {
        Native::None => Value::None,
        Native::Bool(b) => Value::Bool(b),
        Native::Int(n) => Value::Int(n),
        Native::Float(x) => Value::Float(x),
        Native::Str(s) => Value::Str(s),
        Native::Bytes(b) => Value::Bytes(b),
        Native::Decimal(N::Finite(d)) => Value::Decimal(D::Finite(d)),
        Native::Decimal(N::Infinite { negative }) => Value::Decimal(D::Infinite { negative }),
        Native::Decimal(N::NaN {
            negative,
            signaling,
            payload,
        }) => Value::Decimal(D::NaN {
            negative,
            signaling,
            payload,
        }),
        Native::Date(d) => Value::Date(date(d)),
        // shortcut: fold is 0; a ZoneInfo session zone (route "" over a non-UTC server) can give
        // fold 1 for an ambiguous local time. Upgrade when such a corpus cell exists.
        Native::Datetime(t, _) => Value::Datetime {
            value: Datetime {
                date: date(t.date),
                hour: t.hour,
                minute: t.minute,
                second: t.second,
                microsecond: t.microsecond,
                utcoffset: t.utcoffset.map(|micros| micros / 1_000_000),
            },
            fold: 0,
        },
        Native::Uuid(u) => Value::Uuid(u),
        Native::List(items) => Value::List(items.into_iter().map(result_value).collect()),
        // A timedelta, set or not-yet-ported loader's object has no results carrier.
        _ => Value::Other,
    }
}

/// A Python int as an `i64` (None past its range).
pub(crate) fn int(n: &pyvalue::PyInt) -> Option<i64> {
    n.decimal_unlimited().parse().ok()
}

/// A fetched row as the results layer's values.
fn result_row(row: Vec<Native>) -> Vec<Value> {
    row.into_iter().map(result_value).collect()
}

/// A catalog cell (bool, int, str or None by `_profile_read`'s check) as a carrier value.
pub(crate) fn catalog_value(value: &Native) -> PyValue {
    match value {
        Native::None => PyValue::None,
        Native::Bool(b) => PyValue::Bool(*b),
        Native::Int(n) => PyValue::Int(n.clone()),
        Native::Str(s) => PyValue::Str(s.clone()),
        _ => PyValue::Other,
    }
}

/// The bytes a catalog or key-scan cell charges under the whole `max_bytes`, the only bound of
/// these reads off `postgres_rows`: a text longer than that budget is its
/// `EXECUTION_RESOURCE_LIMIT` (PIE-R3004), not R2's `REFINEMENT_RESOURCE_LIMIT`.
///
/// # Errors
/// `EXECUTION_RESOURCE_LIMIT`, `_size`'s other errors.
fn catalog_size(value: &Native, limit: i64) -> Result<i64, OwnerError> {
    match _size(&catalog_value(value), limit) {
        Err(error) if error.0 == "REFINEMENT_RESOURCE_LIMIT" => {
            Err(exec("EXECUTION_RESOURCE_LIMIT"))
        }
        size => Ok(size?),
    }
}

/// `(c.name, c.type_code, c.null_ok)` of a description as the route's native metadata.
fn native_meta(description: &[Column]) -> Vec<NativeMeta> {
    description
        .iter()
        .map(|c| {
            NativeMeta::Postgres(PgColumnMeta {
                name: c.name.clone(),
                type_code: i64::from(c.type_code),
                null_ok: c.null_ok(),
                precision: c.precision.map(i64::from),
                scale: c.scale.map(i64::from),
                display_size: c.display_size.map(i64::from),
                internal_size: c.internal_size.map(i64::from),
            })
        })
        .collect()
}

pub(crate) use pyvalue::uuid::uuid4_hex;

/// py: `_project/project_execution_postgres.py:164`
/// An actual owned Psycopg control result, distinct from ADBC evidence.
#[derive(Debug)]
pub struct PostgresCatalogReply {
    /// The owner that read it (`PostgresExecution::id`; Python's `owner`).
    pub owner: u64,
    /// The connection it was read on.
    pub connection: Option<ConnectionIdentity>,
    pub sql: Vec<u8>,
    pub arguments: Vec<PyValue>,
    /// `(index, name, type oid)` per result column, as the cursor describes it.
    pub metadata: Vec<(i64, String, i64)>,
    pub rows: Vec<Vec<PyValue>>,
    pub status: Vec<u8>,
    pub terminal: String,
}
impl PartialEq for PostgresCatalogReply {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for PostgresCatalogReply {}
impl std::hash::Hash for PostgresCatalogReply {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// One profile read: `(index, name, type oid)` per column, the rows, the owned reply.
pub type ProfileRead = (
    Vec<(i64, String, i64)>,
    Vec<Vec<Native>>,
    Arc<PostgresCatalogReply>,
);

/// One `control_events`/`guard_events` value: a name, an id, or the guard states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fact {
    Int(i64),
    Str(String),
    States(Vec<&'static str>),
}

/// `cancel()`'s reply: `{"requested", "sent", "observed", "late"}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CancelSignal {
    pub requested: bool,
    pub sent: bool,
    pub observed: bool,
    pub late: bool,
}

/// The longest that the server lets a statement run, in milliseconds.
const STATEMENT_LIMIT: i64 = 10_000;

/// Lets the server look once a second whether its client is still there, until the transaction
/// ends. A server on Windows cannot, and refuses any value but 0.
const CLIENT_CHECK_SQL: &str = "SELECT pg_catalog.set_config('client_connection_check_interval',CASE pg_catalog.current_setting('dynamic_shared_memory_type') WHEN 'windows' THEN '0' ELSE '1s' END,true)";

/// How long an attempt waits for its server after a deadline or a cancel, its own end included.
const ANSWER: Duration = Duration::from_millis(1500);

/// The attempt state Python guards with `_lock` or another thread reads.
#[derive(Debug)]
pub struct Control {
    pub terminal: Option<&'static str>,
    pub closed: bool,
    pub finalizing: bool,
    pub source: &'static str,
    pub transaction: &'static str,
    pub cancel_sent: bool,
    pub cancel_observed: bool,
    pub deadline_expired: bool,
    /// The moment of a deadline or a cancel that came while the attempt waited for the server.
    cancelled: Option<Instant>,
    pub cleanup_errors: Vec<ExecutionFailure>,
    /// `_owned_connection`'s cancel handle, set once the connection is registered.
    connection: Option<Arc<CancelHandle>>,
}

/// The control lane's face of an attempt: the deadline timer and a caller's `cancel()`.
#[derive(Debug)]
pub struct PostgresControl {
    state: Mutex<Control>,
    cancel: AtomicBool,
}
impl Control {
    /// The connection, while a call of the attempt waits for its server: an attempt that waits for
    /// its caller has nothing to cancel and keeps its session.
    fn answering(&self) -> Option<Arc<CancelHandle>> {
        (self.connection.clone()).filter(|connection| connection.waiting())
    }
}
impl PostgresControl {
    fn new() -> Self {
        Self {
            state: Mutex::new(Control {
                terminal: None,
                closed: false,
                finalizing: false,
                source: "NOT_STARTED",
                transaction: "NOT_STARTED",
                cancel_sent: false,
                cancel_observed: false,
                deadline_expired: false,
                cancelled: None,
                cleanup_errors: Vec::new(),
                connection: None,
            }),
            cancel: AtomicBool::new(false),
        }
    }

    /// The state under the lock.
    pub fn lock(&self) -> MutexGuard<'_, Control> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `_cancel.is_set()`.
    pub fn is_set(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// The cancel event (`_cancel`), as the enumeration's `commit_page` reads it.
    pub fn event(&self) -> &AtomicBool {
        &self.cancel
    }

    /// py: line 308
    pub fn _claim_terminal(&self, terminal: &'static str) -> bool {
        let mut s = self.lock();
        if s.terminal.is_some() || s.closed || s.finalizing {
            return false;
        }
        s.terminal = Some(terminal);
        true
    }

    /// py: line 1082
    ///
    /// It keeps the lock while it waits for the server's answer, so that no cancel reaches a
    /// statement of the attempt's own end ([`PostgresExecution::_finish`] takes the lock first).
    pub fn cancel(&self, deadline: bool) -> CancelSignal {
        let mut s = self.lock();
        if s.terminal.is_some() || s.closed || s.finalizing {
            drop(s);
            self.give_up_the_end();
            return CancelSignal {
                requested: false,
                sent: false,
                observed: false,
                late: true,
            };
        }
        s.terminal = Some(if deadline { "DEADLINE" } else { "CANCELLED" });
        s.deadline_expired = deadline;
        self.cancel.store(true, Ordering::SeqCst);
        let Some(connection) = s.answering() else {
            return CancelSignal {
                requested: true,
                sent: false,
                observed: false,
                late: s.closed,
            };
        };
        s.cancelled = Some(Instant::now());
        match connection.cancel_safe(ANSWER) {
            Ok(()) => {
                s.cancel_sent = true;
                CancelSignal {
                    requested: true,
                    sent: true,
                    observed: s.cancel_observed,
                    late: false,
                }
            }
            Err(error) => {
                (s.cleanup_errors).push(failure(&OwnerError::Driver(error), "cancel"));
                CancelSignal {
                    requested: true,
                    sent: false,
                    observed: false,
                    late: false,
                }
            }
        }
    }

    /// After a deadline or a cancel that came once the attempt had its terminal, its own end takes
    /// no longer than [`ANSWER`]: past it the connection goes, and a statement that waits fails.
    fn give_up_the_end(&self) {
        // One that came before the end bounds it as well (`PostgresExecution::_finish`).
        if self.is_set() {
            return;
        }
        let since = Instant::now();
        loop {
            let s = self.lock();
            if s.closed {
                return;
            }
            if since.elapsed() >= ANSWER {
                if let Some(connection) = s.connection.as_ref().filter(|_| s.finalizing) {
                    connection.give_up();
                }
                return;
            }
            drop(s);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The cancel of the moment `since` once more, while the attempt still waits for the server;
    /// one that answers no cancel loses the connection instead.
    fn cancel_again(&self, since: Instant) {
        let mut s = self.lock();
        if s.closed || s.finalizing {
            return;
        }
        if let Some(connection) = s.answering() {
            s.cancelled.get_or_insert(since);
            // Read under the lock, which the caller's own cancel can hold until now.
            let left = ANSWER.saturating_sub(since.elapsed());
            if left.is_zero() {
                connection.give_up();
            } else if connection.cancel_safe(left).is_ok() {
                s.cancel_sent = true;
            }
        }
    }
}

/// The deadline timer (`threading.Timer(seconds, self._deadline)`).
#[derive(Debug)]
struct Timer {
    name: String,
    stop: Option<mpsc::Sender<()>>,
    handle: JoinHandle<()>,
    /// Disconnects when the thread ends (see [`PostgresExecution::take_timer`]).
    ended: Option<mpsc::Receiver<()>>,
}

/// The source of `PostgresExecution::id`.
static OWNERS: AtomicU64 = AtomicU64::new(1);

/// The `forge-hooks` replacement of `Cursor.fetchmany` in `_read` (`(owner, size)`; `None` reads).
#[cfg(feature = "forge-hooks")]
pub type FetchFault = fn(&PostgresExecution, usize) -> Option<PgError>;

/// The `forge-hooks` spies of `_next` (Python's `ExecutionPayloads` replacement):
/// `ExecutionPayloads.accept` runs on the owner right after a batch is accepted.
#[cfg(feature = "forge-hooks")]
pub type AcceptSpy = fn(&mut PostgresExecution);
/// `ManagedBatch.close` sees a refused batch right after `_next` closed it.
#[cfg(feature = "forge-hooks")]
pub type CloseSpy = fn(&ManagedBatch);

/// py: `_project/project_execution_postgres.py:177`
pub struct PostgresExecution {
    pub guarded_request: Option<Arc<GuardedExecutionRequest>>,
    pub refined_request: Option<Arc<RefinedExecutionRequest>>,
    _refined_state: Option<RefinementState>,
    pub request: Arc<ExecutionRequest>,
    _captured: State,
    pub attempt: String,
    id: u64,
    pub(crate) _connection: RefCell<Option<Connection>>,
    _cursor: Option<Cursor>,
    _payloads: Option<ExecutionPayloads>,
    _started: Option<Instant>,
    _submitted: bool,
    control: Arc<PostgresControl>,
    _delivery: &'static str,
    _cleanup: &'static str,
    _primary: Option<ExecutionFailure>,
    failed_premise: Option<FailedPremise>,
    _timer: Option<Timer>,
    pub control_events: Vec<(&'static str, Fact)>,
    pub session_id: Option<i64>,
    /// `(current_user, isolation, read_only, client_encoding, search_path)` of the open
    /// transaction.
    pub context: Option<Vec<String>>,
    pub source_admission: Option<Arc<SourceAdmission>>,
    pub native_buffered_rows: Option<i64>,
    pub actual_metadata: Option<Vec<(String, i64, Option<bool>)>>,
    pub actual_metadata_details: Option<Vec<Column>>,
    pub source_admissions: Option<Arc<SourceAdmissions>>,
    pub enumeration: Option<Arc<Enumeration>>,
    pub last_page: Option<Arc<PageRequest>>,
    pub guards: Option<Arc<GuardRun>>,
    pub(crate) _guard_context: Option<Arc<GuardContext>>,
    pub(crate) _guard_transaction: Option<Arc<crate::py::Object>>,
    pub guard_events: Vec<(&'static str, Fact)>,
    pub(crate) _guard_bytes: AtomicI64,
    pub(crate) _qualification: Option<Arc<SourceQualification>>,
    pub(crate) _profile_context: Option<Vec<Native>>,
    pub(crate) _initial_profile_context: Option<Vec<Native>>,
    pub(crate) _context_native: Option<Arc<PostgresCatalogReply>>,
    pub(crate) _catalog_replies: Vec<Arc<PostgresCatalogReply>>,
    _catalog_bytes: i64,
    pub requirements: Vec<Arc<RetainedSourceRequirement>>,
}
impl PartialEq for PostgresExecution {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for PostgresExecution {}
impl std::hash::Hash for PostgresExecution {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

impl PostgresExecution {
    /// py: line 178
    /// Python's `type(base) is not ExecutionRequest` refusal is the parameter's type here.
    ///
    /// # Errors
    /// `verify_execution_limits`' (compiled), `verify_guarded_execution`'s,
    /// `verify_refined_execution`'s, `refinement_state`'s, `verify_execution_request`'s,
    /// `EXECUTION_TARGET`.
    pub fn new(request: CompiledExecution) -> Result<Self, OwnerError> {
        let (base, guarded_request, mut refined_request) = match request {
            CompiledExecution::Plain(r) => (r, None, None),
            CompiledExecution::Guarded(g) => (g.execution.clone(), Some(g), None),
            CompiledExecution::Refined(r) => (r.execution.clone(), None, Some(r)),
        };
        let compiled = matches!(base.artifact.fields(), ArtifactFields::Compiled(_));
        if compiled {
            verify_execution_limits(&base.limits)?;
        }
        if let Some(guarded) = &guarded_request {
            if !compiled {
                verify_guarded_execution(&GuardRequest::Guarded(guarded.clone()))?;
            }
            if let Some(refinement) = &guarded.program.refinement {
                refined_request = Some(Arc::new(RefinedExecutionRequest {
                    execution: guarded.execution.clone(),
                    refinement: refinement.clone(),
                    live_r2: guarded.live_r2.clone(),
                    clock: None,
                    proven: Default::default(),
                }));
            }
        }
        let _refined_state = match &refined_request {
            Some(refined) => {
                if !compiled {
                    verify_refined_execution(refined, guarded_request.as_ref())?;
                }
                Some(refinement_state(&refined.refinement)?)
            }
            None => None,
        };
        if guarded_request.is_none() && !compiled {
            verify_execution_request(&base)?;
        }
        if !matches!(base.access, Access::PostgresAccess(_))
            || !matches!(base.route.as_str(), "" | "postgres_rows")
        {
            return Err(exec("EXECUTION_TARGET"));
        }
        let requirements = match &refined_request {
            Some(refined) => refined.refinement.sources.clone(),
            None => base.source_requirement.iter().cloned().collect(),
        };
        Ok(Self {
            _captured: request_state(&base),
            guarded_request,
            refined_request,
            _refined_state,
            request: base,
            attempt: uuid4_hex(),
            id: OWNERS.fetch_add(1, Ordering::Relaxed),
            _connection: RefCell::new(None),
            _cursor: None,
            _payloads: None,
            _started: None,
            _submitted: false,
            control: Arc::new(PostgresControl::new()),
            _delivery: "NOT_STARTED",
            _cleanup: "NOT_STARTED",
            _primary: None,
            failed_premise: None,
            _timer: None,
            control_events: Vec::new(),
            session_id: None,
            context: None,
            source_admission: None,
            native_buffered_rows: None,
            actual_metadata: None,
            actual_metadata_details: None,
            source_admissions: None,
            enumeration: None,
            last_page: None,
            guards: None,
            _guard_context: None,
            _guard_transaction: None,
            guard_events: Vec::new(),
            _guard_bytes: AtomicI64::new(0),
            _qualification: None,
            _profile_context: None,
            _initial_profile_context: None,
            _context_native: None,
            _catalog_replies: Vec::new(),
            _catalog_bytes: 0,
            requirements,
        })
    }

    /// The owner's identity (Python's `is` of the owner object).
    #[must_use]
    pub fn id(&self) -> u64 {
        self.id
    }

    /// `_qualification`: the source qualification of a postgres_rows attempt.
    #[must_use]
    pub fn qualification(&self) -> Option<&Arc<SourceQualification>> {
        self._qualification.as_ref()
    }

    /// `_payloads`: the bound result stream's counters and binding (None before it is bound).
    #[must_use]
    pub fn payloads(&self) -> Option<&ExecutionPayloads> {
        self._payloads.as_ref()
    }

    /// The control lane's handle: `cancel()` from another thread.
    #[must_use]
    pub fn control(&self) -> Arc<PostgresControl> {
        self.control.clone()
    }

    /// `owner._connection` (None before `open` and after `close`).
    pub(crate) fn connection(&self) -> Ref<'_, Option<Connection>> {
        self._connection.borrow()
    }

    /// The open connection, or `EXECUTION_CONNECTION`.
    pub(crate) fn connection_mut(&self) -> Result<RefMut<'_, Connection>, OwnerError> {
        RefMut::filter_map(self._connection.borrow_mut(), Option::as_mut)
            .map_err(|_| exec("EXECUTION_CONNECTION"))
    }

    /// `_closed`.
    #[must_use]
    pub fn closed(&self) -> bool {
        self.control.lock().closed
    }

    /// `_transaction`.
    #[must_use]
    pub fn transaction(&self) -> &'static str {
        self.control.lock().transaction
    }

    fn set_source(&self, source: &'static str) {
        self.control.lock().source = source;
    }

    fn set_transaction(&self, transaction: &'static str) {
        self.control.lock().transaction = transaction;
    }

    /// `_cleanup_errors.append(failure)`.
    pub(crate) fn cleanup_error(&self, failure: ExecutionFailure) {
        self.control.lock().cleanup_errors.push(failure);
    }

    /// One control statement on the owned connection, its rows fetched when asked (`with
    /// connection.cursor() as control: control.execute(...)`).
    pub(crate) fn control_statement(
        &self,
        sql: &str,
        arguments: Option<&[Param]>,
        fetch: bool,
    ) -> Result<Vec<Vec<Native>>, OwnerError> {
        let mut connection = self.connection_mut()?;
        let mut control = Cursor::new();
        control.execute(&mut connection, sql, arguments, None)?;
        Ok(if fetch {
            control.fetchall()?
        } else {
            Vec::new()
        })
    }

    /// py: line 292
    ///
    /// # Errors
    /// `EXECUTION_CANCELED`, `_remaining`'s.
    pub fn _checkpoint(&self) -> Result<(), OwnerError> {
        if self.control.is_set() {
            return Err(exec("EXECUTION_CANCELED"));
        }
        self._remaining()?;
        Ok(())
    }

    /// Python's repeated `self._remaining(); if self._cancel.is_set(): raise
    /// ExecutionError("EXECUTION_CANCELED")`.
    pub(crate) fn _remaining_then_cancel(&self) -> Result<f64, OwnerError> {
        let remaining = self._remaining()?;
        if self.control.is_set() {
            return Err(exec("EXECUTION_CANCELED"));
        }
        Ok(remaining)
    }

    /// py: line 297
    /// The R2 attempt's statement time, at most one control read.
    ///
    /// # Errors
    /// `attempt_clock`'s, `_checkpoint`'s, the driver's.
    pub fn _statement_clock(&self) -> Result<Option<String>, OwnerError> {
        let Some(refined) = &self.refined_request else {
            return Err(exec("REFINEMENT_ENUMERATION"));
        };
        attempt_clock(refined, |sql| {
            self._checkpoint()?;
            let rows = self.control_statement(sql, None, true)?;
            Ok::<_, OwnerError>(rows.into_iter().map(result_row).collect())
        })
    }

    /// py: line 308
    pub fn _claim_terminal(&self, terminal: &'static str) -> bool {
        self.control._claim_terminal(terminal)
    }

    /// py: line 315
    ///
    /// # Errors
    /// `POSTGRES_CONNECTION_IDENTITY`, `POSTGRES_TRANSACTION_STATUS`.
    pub fn _check_connection(&self) -> Result<(), OwnerError> {
        let connection = self.connection();
        let Some(connection) = connection.as_ref().filter(|_| !self.closed()) else {
            return Err(exec("POSTGRES_CONNECTION_IDENTITY"));
        };
        if connection.closed()
            || Some(i64::from(connection.backend_pid())) != self.session_id
            || connection.transaction_status() != TransactionStatus::InTrans
            || self.transaction() != "OPEN"
        {
            return Err(exec("POSTGRES_TRANSACTION_STATUS"));
        }
        Ok(())
    }

    /// py: line 333
    /// One fixed catalog read of the profile, at most 1,024 rows of bool, int8, int4 or text.
    ///
    /// # Errors
    /// `POSTGRES_SOURCE_CATALOG_ARGUMENT`, `_checkpoint`'s, `_check_connection`'s,
    /// `POSTGRES_SOURCE_CATALOG_SCHEMA`, `POSTGRES_SOURCE_RESOURCE_LIMIT`,
    /// `POSTGRES_SOURCE_CATALOG_TYPE`, `POSTGRES_SOURCE_CATALOG_TERMINAL`, `_size`'s,
    /// `EXECUTION_RESOURCE_LIMIT`, the driver's.
    pub fn _profile_read(
        &mut self,
        sql: &str,
        arguments: &[PyValue],
        finalizing: bool,
    ) -> Result<ProfileRead, OwnerError> {
        if !(sql == CONTEXT_SQL || SQL.iter().any(|(_, known)| *known == sql))
            || (arguments.iter()).any(|v| !matches!(v, PyValue::Int(_) | PyValue::Str(_)))
        {
            return Err(exec("POSTGRES_SOURCE_CATALOG_ARGUMENT"));
        }
        if !finalizing {
            self._checkpoint()?;
        }
        self._check_connection()?;
        self.control_events.push((
            "catalog_cursor_registered",
            Fact::Int(self._catalog_replies.len() as i64),
        ));
        // The cursor is closed whatever happens; closing one cannot fail here.
        let mut cursor = Cursor::new();
        let read = (|| {
            let arguments = params(arguments)?;
            cursor.execute(&mut *self.connection_mut()?, sql, Some(&arguments), None)?;
            let Some(description) = cursor.description() else {
                return Err(exec("POSTGRES_SOURCE_CATALOG_SCHEMA"));
            };
            let metadata: Vec<(i64, String, i64)> = (description.iter().enumerate())
                .map(|(i, c)| (i as i64, c.name.clone(), i64::from(c.type_code)))
                .collect();
            let rows = cursor.fetchmany(1025)?;
            if rows.len() > 1024 || cursor.fetchone()?.is_some() {
                return Err(exec("POSTGRES_SOURCE_RESOURCE_LIMIT"));
            }
            if rows.iter().any(|row| row.len() != metadata.len()) {
                return Err(exec("POSTGRES_SOURCE_CATALOG_SCHEMA"));
            }
            for row in &rows {
                for (value, (_, _, oid)) in row.iter().zip(&metadata) {
                    let typed = match oid {
                        16 => matches!(value, Native::Bool(_)),
                        20 | 23 => matches!(value, Native::Int(_)),
                        25 => matches!(value, Native::Str(_)),
                        _ => return Err(exec("POSTGRES_SOURCE_CATALOG_TYPE")),
                    };
                    if !typed && !matches!(value, Native::None) {
                        return Err(exec("POSTGRES_SOURCE_CATALOG_TYPE"));
                    }
                }
            }
            let Some(result) = cursor.pgresult().filter(|r| r.status == 2) else {
                return Err(exec("POSTGRES_SOURCE_CATALOG_TERMINAL"));
            };
            let status = result.command_status.clone().unwrap_or_default();
            Ok((metadata, rows, status))
        })();
        cursor.close();
        let (metadata, rows, status) = read?;
        let limit = self.request.limits.max_bytes;
        let mut amount = 0;
        for row in &rows {
            for value in row {
                amount += catalog_size(value, limit)? + 8;
            }
        }
        self._catalog_bytes += amount;
        self._check_profile_bytes(0)?;
        self._check_connection()?;
        if !finalizing {
            self._checkpoint()?;
        }
        let reply = Arc::new(PostgresCatalogReply {
            owner: self.id,
            connection: self.connection().as_ref().map(ConnectionIdentity::of),
            sql: sql.as_bytes().to_vec(),
            arguments: arguments.to_vec(),
            metadata: metadata.clone(),
            rows: (rows.iter())
                .map(|row| row.iter().map(catalog_value).collect())
                .collect(),
            status,
            terminal: "NORMAL".to_owned(),
        });
        self._catalog_replies.push(reply.clone());
        Ok((metadata, rows, reply))
    }

    /// py: line 414
    ///
    /// # Errors
    /// `EXECUTION_RESOURCE_LIMIT`.
    pub fn _check_profile_bytes(&self, pending_page_bytes: i64) -> Result<(), OwnerError> {
        if self.request.route != "postgres_rows" {
            return Ok(());
        }
        let public = self._payloads.as_ref().map_or(0, |p| p.bytes);
        let refined = self.enumeration.as_ref().map_or(0, |e| e.bytes()) + pending_page_bytes;
        // The new metadata cost joins both existing measures; public Arrow and refined raw-row
        // measurements are not interchangeable.
        if self._catalog_bytes + self._guard_bytes.load(Ordering::SeqCst) + public.max(refined)
            > self.request.limits.max_bytes
        {
            return Err(exec("EXECUTION_RESOURCE_LIMIT"));
        }
        Ok(())
    }

    /// py: line 429
    ///
    /// # Errors
    /// `_profile_read`'s.
    pub fn _catalog_read(
        &mut self,
        sql: &str,
        arguments: &[PyValue],
    ) -> Result<ProfileRead, OwnerError> {
        self._profile_read(sql, arguments, false)
    }

    /// py: line 478
    ///
    /// # Errors
    /// `_profile_read`'s, `POSTGRES_SOURCE_NATIVE_CONTEXT`, `POSTGRES_TRANSACTION_CHANGED`,
    /// `POSTGRES_TRANSACTION_NOT_ESTABLISHED`.
    pub fn _refresh_profile(&mut self, finalizing: bool) -> Result<Vec<Native>, OwnerError> {
        let (_, rows, reply) = self._profile_read(CONTEXT_SQL, &[], finalizing)?;
        if rows.len() != 1 || rows[0].len() != 19 {
            return Err(exec("POSTGRES_SOURCE_NATIVE_CONTEXT"));
        }
        let context = rows.into_iter().next().unwrap_or_default();
        let access = self.access();
        let text =
            |value: &Native, expected: &str| matches!(value, Native::Str(s) if *s == expected);
        let strength = if self.request.isolation == "stable" {
            "repeatable read"
        } else {
            "serializable"
        };
        let digits = |value: &Native| matches!(value, Native::Str(s) if s.as_str().is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())));
        if !matches!(&context[0], Native::Int(n) if int(n) == Some(pietto_emit::release::POSTGRES_VERSION_NUM))
            || !text(&context[1], &access.database)
            || !text(&context[2], &access.user)
            || !text(&context[3], &access.user)
            || !matches!((&context[6], self.session_id), (Native::Int(n), Some(id)) if int(n) == Some(id))
            || !digits(&context[7])
            || !text(&context[8], strength)
            || !(context[9..16].iter().zip(SETTINGS)).all(|(v, e)| e.iter().any(|e| text(v, e)))
        {
            return Err(exec("POSTGRES_SOURCE_NATIVE_CONTEXT"));
        }
        if (self._initial_profile_context.as_ref()).is_some_and(|initial| *initial != context) {
            return Err(exec("POSTGRES_TRANSACTION_CHANGED"));
        }
        if self._initial_profile_context.is_none() {
            if finalizing {
                return Err(exec("POSTGRES_TRANSACTION_NOT_ESTABLISHED"));
            }
            self._initial_profile_context = Some(context.clone());
        }
        self._profile_context = Some(context.clone());
        self._context_native = Some(reply);
        Ok(context)
    }

    /// The request's PostgreSQL access (`new` refused any other).
    pub(crate) fn access(&self) -> &crate::_project::project_execution::PostgresAccess {
        match &self.request.access {
            Access::PostgresAccess(a) => a,
            Access::MySQLAccess(_) => unreachable!("new() refused a MySQL access"),
        }
    }

    /// py: line 512
    ///
    /// # Errors
    /// `verify_compiled_owner`'s, `verify_execution_request`'s, `GUARD_RESOURCE_IDENTITY`,
    /// `verify_guarded_execution`'s, the guards' `verify`, `EXECUTION_REQUEST_CHANGED`, the
    /// admission's `verify`, `verify_refined_execution`'s, `REFINEMENT_REQUEST_CHANGED`, the
    /// admissions' `verify`, `refresh_postgres_guard_context`'s, the profile's and the
    /// qualification's checks.
    pub fn _verify(&mut self) -> Result<(), OwnerError> {
        verify_compiled_owner(self)?;
        match &self.guarded_request {
            None => verify_execution_request(&self.request)?,
            Some(guarded) => {
                if !Arc::ptr_eq(&guarded.execution, &self.request) {
                    return Err(exec("GUARD_RESOURCE_IDENTITY"));
                }
                verify_guarded_execution(&GuardRequest::Guarded(guarded.clone()))?;
                if let Some(guards) = &self.guards {
                    guards.verify(self)?;
                }
            }
        }
        if request_state(&self.request) != self._captured {
            return Err(exec("EXECUTION_REQUEST_CHANGED"));
        }
        if let (Some(admission), Some(requirement)) =
            (&self.source_admission, &self.request.source_requirement)
        {
            match self.connection().as_ref() {
                Some(connection) => admission.verify(connection, requirement)?,
                None => return Err(exec("EXECUTION_RESOURCE_IDENTITY")),
            }
        }
        if let Some(refined) = &self.refined_request {
            verify_refined_execution(refined, self.guarded_request.as_ref())?;
            if !Arc::ptr_eq(&refined.execution, &self.request)
                || Some(refinement_state(&refined.refinement)?) != self._refined_state
            {
                return Err(exec("REFINEMENT_REQUEST_CHANGED"));
            }
            if let Some(admissions) = &self.source_admissions {
                let read = source_read_columns(&refined.refinement.output)?;
                admissions.verify(
                    self.connection().as_ref(),
                    &refined.refinement.sources,
                    &read,
                )?;
            }
        }
        if self.guards.is_some() {
            refresh_postgres_guard_context(self)?;
        }
        // While the server sends the rows of the statement, nothing else can run in its session.
        if self.request.route == "postgres_rows"
            && self.transaction() == "OPEN"
            && !self.rows_open()
        {
            self._refresh_profile(false)?;
            let Some(qualification) = self._qualification.clone() else {
                return Err(exec("POSTGRES_SOURCE_QUALIFICATION_IDENTITY"));
            };
            qualification.verify(self)?;
        }
        Ok(())
    }

    /// py: line 590
    ///
    /// # Errors
    /// `TimeoutError` `EXECUTION_DEADLINE` (the terminal claimed as DEADLINE).
    pub fn _remaining(&self) -> Result<f64, Raised> {
        let seconds = self.request.limits.seconds;
        let Some(started) = self._started else {
            return Ok(seconds);
        };
        let remaining = seconds - started.elapsed().as_secs_f64();
        if remaining <= 0.0 {
            self._claim_terminal("DEADLINE");
            return Err(Raised::new("TimeoutError", "EXECUTION_DEADLINE"));
        }
        Ok(remaining)
    }

    /// The terminal of a failed step. The server's statement limit is the time left at most, so its
    /// 57014 can come before the timer's cancel: the deadline ended that statement.
    fn _claim_failed(&self, error: &OwnerError) {
        if error.sqlstate() != Some("57014") || self._remaining().is_ok() {
            self._claim_terminal("FAILED");
        } else {
            let mut control = self.control.lock();
            control.deadline_expired |= control.terminal == Some("DEADLINE");
        }
    }

    /// `set_config('statement_timeout', ...)` of the time left, in milliseconds (1..`most`).
    fn set_statement_timeout(&self, remaining: f64, most: i64) -> Result<(), OwnerError> {
        let ms = ceil(remaining * 1000.0).clamp(1, most).to_string();
        self.control_statement(
            "SELECT pg_catalog.set_config('statement_timeout',$1,true)",
            Some(&[Param::Str(PyStr::from(ms.as_str()))]),
            false,
        )?;
        Ok(())
    }

    /// Turns the server's JIT off until the transaction ends; it is read back before the statement
    /// is submitted, never assumed.
    fn turn_jit_off(&self) -> Result<(), OwnerError> {
        let rows = self.control_statement(JIT_OFF_SQL, None, true)?;
        if rows != [vec![Native::Str(PyStr::from("off"))]] {
            return Err(exec("EXECUTION_CONTEXT"));
        }
        Ok(())
    }

    /// One prepared statement on a fresh owned cursor (`self._cursor`).
    ///
    /// The rows of a result with collections stay with the server until they are read
    /// ([`read_batch`]); any other result is held whole.
    fn submit(&mut self, sql: &[u8], arguments: &[PyValue]) -> Result<(), OwnerError> {
        let sql = utf8(sql)?;
        let arguments = params(arguments)?;
        // The field itself, so the cursor field can be borrowed beside it.
        let mut connection = RefMut::filter_map(self._connection.borrow_mut(), Option::as_mut)
            .map_err(|_| exec("EXECUTION_CONNECTION"))?;
        let cursor = self._cursor.get_or_insert_with(Cursor::new);
        if returns_collection(&self.request) {
            cursor.execute_rows(&mut connection, &sql, Some(&arguments), Some(true))?;
        } else {
            cursor.execute(&mut connection, &sql, Some(&arguments), Some(true))?;
        }
        Ok(())
    }

    /// Whether the statement still sends its rows, so that the session runs nothing else.
    fn rows_open(&self) -> bool {
        (self.connection().as_ref()).is_some_and(Connection::rows_open)
    }

    /// [`read_batch`] of the open statement.
    fn read_rows(&mut self) -> Result<Option<ManagedBatch>, OwnerError> {
        let mut connection = RefMut::filter_map(self._connection.borrow_mut(), Option::as_mut)
            .map_err(|_| exec("EXECUTION_CONNECTION"))?;
        let cursor = self._cursor.as_ref();
        let cursor = cursor.ok_or_else(|| exec("EXECUTION_CONNECTION"))?;
        let payloads = self._payloads.as_mut();
        let payloads = payloads.ok_or_else(|| exec("EXECUTION_METADATA"))?;
        read_batch(payloads, cursor, &mut connection)
    }

    /// The owned cursor's description, recorded as `actual_metadata(_details)`, and its
    /// buffered row count.
    fn describe(&mut self) -> Vec<Column> {
        let cursor = self._cursor.as_ref();
        self.native_buffered_rows = cursor
            .and_then(Cursor::pgresult)
            .map(|r| r.ntuples() as i64);
        let description = cursor.and_then(Cursor::description).unwrap_or_default();
        self.actual_metadata = Some(
            (description.iter())
                .map(|c| (c.name.clone(), i64::from(c.type_code), c.null_ok()))
                .collect(),
        );
        self.actual_metadata_details = Some(description.clone());
        description
    }

    /// The owned cursor (`EXECUTION_CONNECTION` when none is open).
    fn cursor(&mut self) -> Result<&mut Cursor, OwnerError> {
        self._cursor
            .as_mut()
            .ok_or_else(|| exec("EXECUTION_CONNECTION"))
    }

    /// py: line 600
    ///
    /// # Errors
    /// `EXECUTION_REUSE`, `_verify`'s, `EXECUTION_PRE_CANCELED`, `_connect`'s,
    /// `EXECUTION_TARGET_VERSION`, `EXECUTION_CONTEXT`, the admissions', the guard context's,
    /// `Enumeration::new`'s, the driver's; the attempt is finished (rolled back) first.
    pub fn open(&mut self) -> Result<(), OwnerError> {
        boundary(|| {
            if self.connection().is_some() || self.closed() {
                return Err(exec("EXECUTION_REUSE"));
            }
            if self.request.route.is_empty() {
                self._verify()?;
            }
            self._started = Some(Instant::now());
            match self._open() {
                Ok(()) => Ok(()),
                Err(error) => {
                    self._claim_failed(&error);
                    if self._primary.is_none() {
                        self._primary = Some(failure(&error, "admission"));
                    }
                    self.control.lock().cancel_observed = self.cancel_observed(&error);
                    self.set_source("FAILED");
                    self._delivery = "FAILED";
                    self._finish(false);
                    Err(error)
                }
            }
        })
    }

    /// `_cancel_observed`: the server's own cancel reply to this attempt's request.
    fn cancel_observed(&self, error: &OwnerError) -> bool {
        error.sqlstate() == Some("57014")
            && self.control.is_set()
            && matches!(error, OwnerError::Driver(e) if e.message.contains("due to user request"))
    }

    fn _open(&mut self) -> Result<(), OwnerError> {
        if self.control.is_set() {
            return Err(exec("EXECUTION_PRE_CANCELED"));
        }
        let name = "pietto-deadline-".to_owned() + &self.attempt;
        let (stop, wait) = mpsc::channel::<()>();
        let (end, ended) = mpsc::channel::<()>();
        let control = self.control.clone();
        let seconds = self.request.limits.seconds;
        let handle = std::thread::Builder::new()
            .name(name.clone())
            .spawn(move || {
                let _end = end;
                watch(
                    &wait,
                    seconds,
                    || control.is_set(),
                    || {
                        control.cancel(true);
                    },
                    |since| control.cancel_again(since),
                );
            })
            .map_err(|_| Raised::new("RuntimeError", "can't start new thread"))?;
        self.control_events
            .push(("thread_registered", Fact::Str(name.clone())));
        self._timer = Some(Timer {
            name,
            stop: Some(stop),
            handle,
            ended: Some(ended),
        });
        if self.request.route == "postgres_rows" {
            self._verify()?;
            self._checkpoint()?;
        }
        self.control_events
            .push(("connection_open_intent", Fact::Str(self.attempt.clone())));
        let connection = _connect(&self.request, || self.control.is_set())?;
        let pid = i64::from(connection.backend_pid());
        let server_version = server_version(&connection);
        {
            let mut control = self.control.lock();
            control.connection = Some(connection.cancel_handle());
            *self._connection.borrow_mut() = Some(connection);
            self.session_id = Some(pid);
            self.control_events
                .push(("connection_registered", Fact::Int(pid)));
        }
        let release = match self.request.artifact.fields() {
            ArtifactFields::Project(a) => a.request.release.clone(),
            ArtifactFields::Compiled(a) => a.request.release.clone(),
        };
        if server_version != Some(release_version(&release)?) {
            return Err(exec("EXECUTION_TARGET_VERSION"));
        }
        let strength = if self.request.isolation == "stable" {
            "REPEATABLE READ"
        } else {
            "SERIALIZABLE"
        };
        self.set_transaction("UNKNOWN");
        let begin = "BEGIN ISOLATION LEVEL ".to_owned() + strength + " READ ONLY";
        self.control_statement(&begin, None, false)?;
        self.set_transaction("OPEN");
        let locked = self.request.route != "postgres_rows" || lock_sources(self, &begin)?;
        let row = {
            let mut connection = self.connection_mut()?;
            let mut control = Cursor::new();
            control.execute(
                &mut connection,
                "SELECT current_user,current_setting('transaction_isolation'),current_setting('transaction_read_only'),current_setting('client_encoding'),current_setting('search_path'),pg_backend_pid()",
                None,
                None,
            )?;
            control.fetchone()?
        };
        // Python's `row[:5]` of a None row is a TypeError.
        let Some(row) = row else {
            return Err(Raised::new("TypeError", "'NoneType' object is not subscriptable").into());
        };
        let lowered = strength.to_lowercase();
        let user = self.access().user.clone();
        let expected = [user.as_str(), lowered.as_str(), "on", "UTF8", "pg_catalog"];
        let texts: Vec<Option<String>> = (row.iter().take(5))
            .map(|v| match v {
                Native::Str(s) => s.as_str().map(str::to_owned),
                _ => None,
            })
            .collect();
        if texts.len() != 5 || !(texts.iter().zip(expected)).all(|(t, e)| t.as_deref() == Some(e)) {
            return Err(exec("EXECUTION_CONTEXT"));
        }
        self.context = Some(texts.into_iter().map(Option::unwrap_or_default).collect());
        // Python's `row[5]`: a missing column is an IndexError.
        self.session_id = match row.get(5) {
            Some(Native::Int(n)) => int(n),
            Some(_) => None,
            None => return Err(Raised::new("IndexError", "tuple index out of range").into()),
        };
        if self.request.route == "postgres_rows" {
            self._refresh_profile(false)?;
            let qualification = qualify_sources(self)?;
            if !locked || qualification.reads_past_locks() {
                hold_qualified(self, &qualification)?;
            }
            self._refresh_profile(false)?;
            if reads_collection(&self.request) {
                let encoding = "SELECT current_setting('server_encoding')";
                let rows = self.control_statement(encoding, None, true)?;
                if rows != [vec![Native::Str(PyStr::from("UTF8"))]] {
                    return Err(exec("POSTGRES_SOURCE_ENCODING"));
                }
            }
        }
        let role = user;
        let session_id = self.session_id.unwrap_or_default();
        if let Some(requirement) = self.request.source_requirement.clone() {
            let admission = admit_postgres_source(
                &mut *self.connection_mut()?,
                &requirement,
                &role,
                session_id,
            )?;
            self.source_admission = Some(admission);
        }
        if let Some(refined) = self.refined_request.clone() {
            let read = source_read_columns(&refined.refinement.output)?;
            let admissions = admit_postgres_sources(
                &mut *self.connection_mut()?,
                &refined.refinement.sources,
                &read,
                &role,
                session_id,
            )?;
            self.source_admissions = Some(admissions);
        }
        if let Some(guarded) = self.guarded_request.clone() {
            let context = admit_postgres_guard_context(self, &guarded.program)?;
            let separate = context.program.refinement.is_some();
            let guards = GuardRun::new(GuardRequest::Guarded(guarded), context, self)?;
            self.guards = Some(Arc::new(guards));
            if separate {
                self._fulfill_separate_guards()?;
            }
        }
        if let Some(refined) = self.refined_request.clone() {
            let clock = self._statement_clock()?;
            let Some(admissions) = self.source_admissions.clone() else {
                return Err(exec("REFINEMENT_ENUMERATION"));
            };
            let enumeration = {
                let connection = self.connection();
                Enumeration::new(
                    refined.refinement.clone(),
                    admissions,
                    self.request.limits.clone(),
                    self.guards.clone(),
                    clock,
                    Some(self),
                    connection.as_ref().map(Into::into),
                )?
            };
            self.enumeration = Some(Arc::new(enumeration));
        }
        self._remaining()?;
        self._verify_premises()?;
        self._delivery = "OPEN";
        Ok(())
    }

    /// The premise that ended the attempt as it opened, with physical names only.
    #[must_use]
    pub fn failed_premise(&self) -> Option<&FailedPremise> {
        self.failed_premise.as_ref()
    }

    /// The statement's premises as the deployment premise's `verify` says ([`verify_premises`]).
    fn _verify_premises(&mut self) -> Result<(), OwnerError> {
        let request = self.request.clone();
        verify_premises(self, &request, verify_mode(&request))
    }

    /// py: line 719
    ///
    /// # Errors
    /// `open`'s.
    pub fn __enter__(&mut self) -> Result<(), OwnerError> {
        self.open()
    }

    /// py: line 726
    /// The next owned, checked batch; `Ok(None)` is `StopIteration`.
    ///
    /// # Errors
    /// `open`'s, `_verify`'s, the guards', `EXECUTION_CANCELED`, `_remaining`'s,
    /// `EXECUTION_CONNECTION`, `GUARD_SUBMISSION_MISSING`, `EXECUTION_FINALIZATION`,
    /// `EXECUTION_METADATA`, the payloads', `GUARD_RESOURCE_LIMIT`, the driver's; the attempt is
    /// finished first.
    pub fn __next__(&mut self) -> Result<Option<ManagedBatch>, OwnerError> {
        boundary(|| {
            if self.closed() {
                return Ok(None);
            }
            if self.connection().is_none() {
                self.open()?;
            }
            if self.refined_request.is_some() {
                return self._next_refined_page();
            }
            let mut phase = if self._submitted { "read" } else { "execute" };
            match self._next(&mut phase) {
                Ok(batch) => Ok(batch),
                Err(error) => {
                    self.fail(&error, phase, &["check"]);
                    Err(error)
                }
            }
        })
    }

    /// The failure path of a page: terminal FAILED, the primary failure, the cancel
    /// observation, source INCOMPLETE (in a `checked` phase) or FAILED, delivery FAILED, finish.
    fn fail(&mut self, error: &OwnerError, phase: &str, checked: &[&str]) {
        self._claim_failed(error);
        if self._primary.is_none() {
            self._primary = Some(failure(error, phase));
        }
        let observed = self.cancel_observed(error);
        {
            let mut control = self.control.lock();
            control.cancel_observed = observed;
            if control.source != "EOF" {
                control.source = if checked.contains(&phase) {
                    "INCOMPLETE"
                } else {
                    "FAILED"
                };
            }
        }
        self._delivery = "FAILED";
        self._finish(false);
    }

    /// The end of a delivery: terminal COMPLETE, source EOF, COMMIT; `EXECUTION_FINALIZATION`
    /// when anything failed on the way, but `EXECUTION_RESOURCE_LIMIT` when the context read
    /// before COMMIT crossed `max_bytes`, as any read past it does.
    fn complete(&mut self, phase: &mut &'static str) -> Result<Option<ManagedBatch>, OwnerError> {
        if !self._claim_terminal("COMPLETE") {
            return Err(exec("EXECUTION_CANCELED"));
        }
        self.set_source("EOF");
        self._delivery = "COMPLETE";
        self._finish(true);
        if let Some(limit) = self._primary.as_ref().and_then(ExecutionFailure::detail) {
            return Err(exec(limit));
        }
        if self._primary.is_some() || !self.control.lock().cleanup_errors.is_empty() {
            *phase = "finalization";
            return Err(exec("EXECUTION_FINALIZATION"));
        }
        Ok(None)
    }

    fn _next(&mut self, phase: &mut &'static str) -> Result<Option<ManagedBatch>, OwnerError> {
        self._verify()?;
        // Binding checks can take time: the control checkpoint follows them, before the
        // immutable accepted tuple is submitted.
        let guards = self.guards.clone();
        let mut guarded_native = None;
        let arguments = match &guards {
            Some(guards) if !self._submitted => {
                let native = guards.prepare_submission(self)?;
                let arguments = native.arguments.clone();
                guarded_native = Some(native);
                arguments
            }
            _ if !self._submitted => execution_arguments(&self.request)?,
            _ => Vec::new(),
        };
        if self.control.is_set() {
            return Err(exec("EXECUTION_CANCELED"));
        }
        let remaining = self._remaining()?;
        if self.connection().is_none() {
            return Err(exec("EXECUTION_CONNECTION"));
        }
        if !self._submitted {
            if returns_collection(&self.request) {
                // The server sends the rows while the caller reads them, so the statement has all
                // of the time left, and must not go on for a client that is gone.
                self.set_statement_timeout(remaining, i32::MAX.into())?;
                self.control_statement(CLIENT_CHECK_SQL, None, false)?;
            } else {
                self.set_statement_timeout(remaining, STATEMENT_LIMIT)?;
            }
            let sql = match &guarded_native {
                Some(native) => native.sql.clone(),
                None => self.request.artifact.fields().rendered().sql.clone(),
            };
            if self.request.route == "postgres_rows" && outgrows_jit(&sql) {
                self.turn_jit_off()?;
            }
            self._cursor = Some(Cursor::new());
            self.set_source("EXECUTING");
            self._remaining_then_cancel()?;
            self.submit(&sql, &arguments)?;
            self._submitted = true;
            self.set_source("READING");
            let mut metadata = native_meta(&self.describe());
            if let Some(guards) = &guards {
                let Some(native) = guards.native() else {
                    return Err(Raised::value_error("GUARD_SUBMISSION_MISSING").into());
                };
                *phase = "guard";
                self._remaining_then_cancel()?;
                let header = if native.statement.kind == "combined" {
                    self.cursor()?.fetchone()?.map(result_row)
                } else {
                    None
                };
                refresh_postgres_guard_context(self)?;
                metadata = guards.accept_header(self, &metadata, header.as_deref())?;
                self.guard_events
                    .push(("status_consumed", Fact::States(guards.states())));
            }
            self._payloads = Some(ExecutionPayloads::new(
                &self.request,
                Some(&metadata),
                None,
            )?);
        }
        self._remaining_then_cancel()?;
        *phase = "read";
        if returns_collection(&self.request) {
            let open = self.rows_open();
            let read = self.read_rows();
            if !matches!(read, Err(OwnerError::Driver(_))) {
                *phase = "check";
            }
            let Some(batch) = read? else {
                self._remaining_then_cancel()?;
                if open {
                    // The session could not be read while the rows were.
                    self._verify()?;
                }
                return self.complete(phase);
            };
            return self.checked(batch).map(Some);
        }
        let mut rows = self._read()?;
        if let Some(guards) = &guards {
            rows = guards.public_rows(self, rows)?;
        }
        self._remaining_then_cancel()?;
        if rows.is_empty() {
            return self.complete(phase);
        }
        *phase = "check";
        let Some(payloads) = self._payloads.as_mut() else {
            return Err(exec("EXECUTION_METADATA"));
        };
        let rows: Vec<Value> = rows.into_iter().map(Value::Tuple).collect();
        let batch = payloads.accept(&rows)?;
        self.checked(batch).map(Some)
    }

    /// A batch that the payloads took, within the attempt's other limits; it is closed past them.
    fn checked(&mut self, mut batch: ManagedBatch) -> Result<ManagedBatch, OwnerError> {
        #[cfg(feature = "forge-hooks")]
        if let Some(spy) =
            pietto_emit::_project::forge_hooks::hook::<AcceptSpy>("ExecutionPayloads.accept")
        {
            spy(self);
        }
        let checked = (|| {
            self._check_profile_bytes(0)?;
            let public = self._payloads.as_ref().map_or(0, |p| p.bytes);
            if public + self._guard_bytes.load(Ordering::SeqCst) > self.request.limits.max_bytes {
                return Err(exec("GUARD_RESOURCE_LIMIT"));
            }
            if self.guards.is_some() {
                refresh_postgres_guard_context(self)?;
            }
            self._remaining_then_cancel()?;
            Ok(())
        })();
        if let Err(error) = checked {
            batch.close();
            #[cfg(feature = "forge-hooks")]
            if let Some(spy) =
                pietto_emit::_project::forge_hooks::hook::<CloseSpy>("ManagedBatch.close")
            {
                spy(&batch);
            }
            return Err(error);
        }
        Ok(batch)
    }

    /// py: line 875
    /// One fetch of a result without collections.
    ///
    /// # Errors
    /// The driver's.
    pub fn _read(&mut self) -> Result<Vec<Vec<Value>>, OwnerError> {
        let size = usize::try_from(self.request.limits.batch_rows).unwrap_or(0);
        // Test seam (feature `forge-hooks`): Python's `monkeypatch.setattr(Cursor, "fetchmany",
        // fail)`; the replacement answers its error, or `None` for the real fetch.
        #[cfg(feature = "forge-hooks")]
        let fault = pietto_emit::_project::forge_hooks::hook::<FetchFault>("Cursor.fetchmany")
            .and_then(|fault| fault(self, size));
        #[cfg(not(feature = "forge-hooks"))]
        let fault: Option<PgError> = None;
        let fetched = match fault {
            Some(error) => Err(error),
            None => self.cursor()?.fetchmany(size),
        };
        Ok(fetched?.into_iter().map(result_row).collect())
    }

    /// py: line 890
    ///
    /// # Errors
    /// `GUARD_SEPARATE_CONTEXT`, the guards', `EXECUTION_CANCELED`, `_remaining`'s,
    /// `GUARD_NATIVE_TERMINAL`, `refresh_postgres_guard_context`'s, the driver's.
    pub fn _fulfill_separate_guards(&mut self) -> Result<(), OwnerError> {
        let Some(guards) = (self.guards.clone()).filter(|g| g.context.separate_allowed()) else {
            return Err(exec("GUARD_SEPARATE_CONTEXT"));
        };
        if guards.states().iter().all(|s| *s == "STATIC") {
            guards.require_fulfilled(self, None)?;
            return Ok(());
        }
        let native = guards.prepare_submission(self)?;
        if self.request.route == "postgres_rows" && outgrows_jit(&native.sql) {
            self.turn_jit_off()?;
        }
        self._remaining_then_cancel()?;
        self._cursor = Some(Cursor::new());
        self.guard_events
            .push(("guard_statement_open", Fact::Str(self.attempt.clone())));
        let run = (|| {
            self._remaining_then_cancel()?;
            self.submit(&native.sql, &native.arguments)?;
            let cursor = self.cursor()?;
            let metadata = native_meta(&cursor.description().unwrap_or_default());
            let rows: Vec<Vec<Value>> = cursor.fetchmany(2)?.into_iter().map(result_row).collect();
            if rows.len() != 1 || cursor.fetchone()?.is_some() {
                return Err(exec("GUARD_NATIVE_TERMINAL"));
            }
            refresh_postgres_guard_context(self)?;
            guards.accept_guard_result(self, &metadata, &rows, "NORMAL")?;
            self.guard_events
                .push(("guard_terminal", Fact::States(guards.states())));
            if let Some(mut cursor) = self._cursor.take() {
                cursor.close();
            }
            Ok(())
        })();
        if let Err(error) = run {
            self._claim_failed(&error);
            if self._primary.is_none() {
                self._primary = Some(failure(&error, "guard"));
            }
            return Err(error);
        }
        self._remaining_then_cancel()?;
        Ok(())
    }

    /// py: line 927
    ///
    /// # Errors
    /// `_verify`'s, `EXECUTION_CANCELED`, `REFINEMENT_ENUMERATION`, the enumeration's,
    /// `EXECUTION_CONTEXT`, `REFINEMENT_PAGE_NATIVE_COVERAGE`, the payloads',
    /// `GUARD_RESOURCE_LIMIT`, `EXECUTION_RESOURCE_LIMIT`, `EXECUTION_DEADLINE`,
    /// `EXECUTION_FINALIZATION`, the driver's; the attempt is finished first.
    pub fn _next_refined_page(&mut self) -> Result<Option<ManagedBatch>, OwnerError> {
        let mut phase = "execute";
        let mut batch = None;
        match self._refined_page(&mut phase, &mut batch) {
            Ok(page) => Ok(page),
            Err(error) => {
                if let Some(enumeration) = &self.enumeration {
                    enumeration.fail();
                }
                if let Some(mut batch) = batch {
                    batch.close();
                }
                self.fail(&error, phase, &["check", "statement_close"]);
                Err(error)
            }
        }
    }

    fn _refined_page(
        &mut self,
        phase: &mut &'static str,
        batch: &mut Option<ManagedBatch>,
    ) -> Result<Option<ManagedBatch>, OwnerError> {
        self._verify()?;
        if self.control.is_set() {
            return Err(exec("EXECUTION_CANCELED"));
        }
        self._remaining()?;
        let Some(enumeration) = self.enumeration.clone() else {
            return Err(exec("REFINEMENT_ENUMERATION"));
        };
        let guarded = self.guards.is_some();
        loop {
            if enumeration.progress().2 {
                return self.complete(phase);
            }
            let page = {
                let connection = self.connection();
                let owner = guarded.then_some(self as &dyn GuardOwner);
                enumeration.request_page(owner, connection.as_ref().map(Into::into))?
            };
            self.last_page = Some(page.clone());
            // All reconstruction and verification precede this checkpoint and the native
            // submission.
            let remaining = self._remaining_then_cancel()?;
            self.set_statement_timeout(remaining, STATEMENT_LIMIT)?;
            if self.request.route == "postgres_rows" {
                self.turn_jit_off()?;
            }
            self._cursor = Some(Cursor::new());
            self.set_source("EXECUTING");
            self._remaining_then_cancel()?;
            self.submit(&page.native.sql, &page.native.arguments)?;
            self._submitted = true;
            self.set_source("READING");
            let description = self.describe();
            *phase = "read";
            let rows: Vec<Vec<Value>> = self
                .cursor()?
                .fetchall()?
                .into_iter()
                .map(result_row)
                .collect();
            if self.native_buffered_rows != Some(rows.len() as i64) {
                return Err(exec("REFINEMENT_PAGE_NATIVE_COVERAGE"));
            }
            self._remaining_then_cancel()?;
            *phase = "check";
            let checked = {
                let connection = self.connection();
                let owner = guarded.then_some(self as &dyn GuardOwner);
                enumeration.check_page(
                    &page,
                    &native_meta(&description),
                    &rows,
                    "NORMAL",
                    owner,
                    connection.as_ref().map(Into::into),
                )?
            };
            if self._payloads.is_none() {
                self._payloads = Some(ExecutionPayloads::new(
                    &self.request,
                    Some(&[]),
                    Some(checked.producer.clone()),
                )?);
            }
            if !checked.rows.is_empty() {
                let rows: Vec<Value> = checked.rows.iter().cloned().map(Value::Tuple).collect();
                let Some(payloads) = self._payloads.as_mut() else {
                    return Err(exec("EXECUTION_METADATA"));
                };
                *batch = Some(payloads.accept(&rows)?);
            }
            self._remaining_then_cancel()?;
            if guarded {
                refresh_postgres_guard_context(self)?;
                if self._guard_bytes.load(Ordering::SeqCst)
                    + checked.raw_bytes
                    + enumeration.bytes()
                    > self.request.limits.max_bytes
                {
                    return Err(exec("GUARD_RESOURCE_LIMIT"));
                }
            }
            self._check_profile_bytes(checked.raw_bytes)?;
            *phase = "statement_close";
            if let Some(mut cursor) = self._cursor.take() {
                cursor.close();
            }
            self._remaining_then_cancel()?;
            let Some(started) = self._started else {
                return Err(exec("EXECUTION_DEADLINE"));
            };
            let deadline = started
                + Duration::try_from_secs_f64(self.request.limits.seconds.max(0.0))
                    .unwrap_or(Duration::ZERO);
            {
                let connection = self.connection();
                let owner = guarded.then_some(self as &dyn GuardOwner);
                enumeration.commit_page(
                    &checked,
                    Some(self.control.event()),
                    Some(deadline),
                    owner,
                    connection.as_ref().map(Into::into),
                )?;
            }
            if let Some(batch) = batch.take() {
                return Ok(Some(batch));
            }
            // An empty normally terminated page proves completion through the same
            // enumeration law; it is not an empty Arrow batch.
        }
    }

    /// py: line 1075
    pub fn _deadline(&self) -> CancelSignal {
        self.cancel(true)
    }

    /// py: line 1079
    #[must_use]
    pub fn control_joined(&self) -> bool {
        (self._timer.as_ref()).is_none_or(|t| t.handle.is_finished())
    }

    /// py: line 1082
    pub fn cancel(&self, deadline: bool) -> CancelSignal {
        self.control.cancel(deadline)
    }

    /// py: line 1124
    /// Release everything in order: guards, enumeration, statement, transaction (COMMIT after
    /// a complete delivery, else ROLLBACK), connection, deadline timer.
    pub fn _finish(&mut self, commit: bool) {
        {
            let mut control = self.control.lock();
            if control.closed || control.finalizing {
                return;
            }
            control.finalizing = true;
        }
        if let Some(guards) = &self.guards {
            guards.close();
        }
        if !commit && let Some(enumeration) = &self.enumeration {
            enumeration.fail();
        }
        if let Some(mut cursor) = self._cursor.take() {
            cursor.close();
        }
        if self.connection().is_some() {
            // Rows that nobody reads any more: their statement ends first, and a cancel of it has
            // aborted the transaction, whose context then answers no read.
            let stopped = (self._connection.borrow_mut().as_mut())
                .is_some_and(|connection| connection.stop_rows(ANSWER));
            if self.transaction() == "OPEN" {
                // A deadline or a cancel that comes from here on ends the wait itself.
                if self.control.is_set()
                    && let Some(connection) = self._connection.borrow_mut().as_mut()
                {
                    // An attempt that waited for its caller has kept its session until now.
                    let since = self.control.lock().cancelled;
                    connection.answer_by(since.unwrap_or_else(Instant::now) + ANSWER);
                }
                let ended = (|| {
                    if self.request.route == "postgres_rows" && !stopped {
                        if self._initial_profile_context.is_none() {
                            return Err(exec("POSTGRES_TRANSACTION_NOT_ESTABLISHED"));
                        }
                        self._refresh_profile(true)?;
                    }
                    let end = if commit { "COMMIT" } else { "ROLLBACK" };
                    self.control_statement(end, None, false)?;
                    Ok(())
                })();
                match ended {
                    Ok(()) => {
                        self.set_transaction(if commit { "COMMIT_ACK" } else { "ROLLBACK_ACK" });
                    }
                    Err(error) => {
                        self.set_transaction("UNKNOWN");
                        if self._primary.is_none() {
                            self._primary = Some(failure(&error, "transaction"));
                        } else {
                            self.cleanup_error(failure(&error, "transaction"));
                        }
                    }
                }
            }
            // `connection.close()` cannot fail here (Terminate is best effort).
            if let Some(mut connection) = self._connection.borrow_mut().take() {
                connection.close();
            }
        }
        {
            let mut control = self.control.lock();
            control.closed = true;
            control.finalizing = false;
            control.connection = None;
        }
        if let Some(timer) = self._timer.as_mut() {
            timer.stop.take();
            let waited = Instant::now();
            while !timer.handle.is_finished() && waited.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(1));
            }
            if !timer.handle.is_finished() {
                self.cleanup_error(ExecutionFailure::ExecutionFailureBase(Arc::new(
                    ExecutionFailureBase {
                        phase: "control_join".to_owned(),
                        kind: "TimeoutError".to_owned(),
                        sqlstate: None,
                        detail: None,
                    },
                )));
            }
        }
        self._cleanup = if self.control.lock().cleanup_errors.is_empty() {
            "CLOSED"
        } else {
            "FAILED"
        };
    }

    /// py: line 1204
    pub fn close(&mut self) {
        if self.closed() {
            return;
        }
        let won = self._claim_terminal("STOPPED_EARLY");
        if !won && self.control.lock().terminal != Some("STOPPED_EARLY") {
            self._finish(false);
            return;
        }
        {
            let mut control = self.control.lock();
            if control.source != "EOF" {
                control.source = "EARLY_CLOSE";
                if self._delivery != "FAILED" {
                    self._delivery = "INCOMPLETE";
                }
            }
        }
        self._finish(false);
    }

    /// py: line 1216
    /// `error` is the consumer's exception, if any.
    pub fn __exit__(&mut self, error: Option<&OwnerError>) {
        if let Some(error) = error
            && self._primary.is_none()
        {
            self._primary = Some(failure(error, "consumer"));
            self._delivery = "FAILED";
        }
        self.close();
    }

    /// py: line 1224
    #[must_use]
    pub fn outcome(&self) -> ExecutionOutcome {
        let control = self.control.lock();
        let payloads = self._payloads.as_ref();
        ExecutionOutcome {
            attempt: self.attempt.clone(),
            source: control.source.to_owned(),
            transaction: control.transaction.to_owned(),
            delivery: self._delivery.to_owned(),
            cleanup: self._cleanup.to_owned(),
            rows: payloads.map_or(0, |p| p.rows),
            batches: payloads.map_or(0, |p| p.batches),
            bytes: payloads.map_or(0, |p| p.bytes),
            primary: self._primary.clone(),
            cleanup_failures: control.cleanup_errors.clone(),
            cancel_requested: self.control.is_set(),
            cancel_sent: control.cancel_sent,
            cancel_observed: control.cancel_observed,
            notes: Vec::new(),
        }
    }

    /// The deadline timer's thread name (`_timer.name`).
    #[must_use]
    pub fn timer_name(&self) -> Option<&str> {
        self._timer.as_ref().map(|t| t.name.as_str())
    }

    /// A receiver that disconnects when the deadline timer's thread ends, once: the shell's
    /// Python thread holds the owner until then, as `threading.Timer` did.
    pub fn take_timer(&mut self) -> Option<mpsc::Receiver<()>> {
        self._timer.as_mut()?.ended.take()
    }
}

/// `connection.info.server_version`: libpq's integer of `server_version` (`180007` for 18.7).
fn server_version(connection: &Connection) -> Option<i64> {
    let text = connection.parameter_status("server_version")?;
    let mut parts = (text.split(|c: char| !c.is_ascii_digit())).filter(|p| !p.is_empty());
    let major: i64 = parts.next()?.parse().ok()?;
    let minor: i64 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    // shortcut: libpq's pre-10 form (major*10000+minor*100+revision) is not needed: every
    // supported release is 10 or later.
    Some(major * 10000 + minor)
}

/// `family * 10000 + minor` of the artifact's `release` ("18.7").
fn release_version(release: &str) -> Result<i64, OwnerError> {
    // Python's `map(int, release.split("."))` unpacked into two names.
    let parts: Vec<&str> = release.split('.').collect();
    let [family, minor] = parts.as_slice() else {
        return Err(Raised::new("ValueError", "too many values to unpack (expected 2)").into());
    };
    let number = |p: &str| {
        p.trim().parse::<i64>().map_err(|_| {
            OwnerError::from(Raised::new(
                "ValueError",
                "invalid literal for int() with base 10",
            ))
        })
    };
    Ok(number(family)? * 10000 + number(minor)?)
}

impl GuardOwner for PostgresExecution {
    fn _remaining(&self) -> Result<f64, Raised> {
        PostgresExecution::_remaining(self)
    }
    fn cancelled(&self) -> bool {
        self.control.is_set()
    }
    fn max_bytes(&self) -> i64 {
        self.request.limits.max_bytes
    }
    fn guard_bytes(&self) -> &AtomicI64 {
        &self._guard_bytes
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl CompiledOwner for PostgresExecution {
    fn owner_route(&self) -> &'static str {
        "postgres_rows"
    }
    fn request(&self) -> Arc<ExecutionRequest> {
        self.request.clone()
    }
    fn captured(&self) -> State {
        self._captured.clone()
    }
    fn outcome(&self) -> ExecutionOutcome {
        PostgresExecution::outcome(self)
    }
    fn qualified(&self) -> bool {
        self._qualification.is_some()
    }
    fn row_security(&self) -> Vec<RowSecurity> {
        (self._qualification.as_ref()).map_or_else(Vec::new, |q| q.row_security.clone())
    }
    fn context_open(&self) -> bool {
        self.context.is_some()
    }
    fn guard_states(&self) -> Option<Vec<String>> {
        (self.guards.as_ref()).map(|g| g.states().into_iter().map(str::to_owned).collect())
    }
    fn closed(&self) -> bool {
        PostgresExecution::closed(self)
    }
    fn transaction(&self) -> String {
        PostgresExecution::transaction(self).to_owned()
    }
    fn guarded_request(&self) -> Option<Arc<GuardedExecutionRequest>> {
        self.guarded_request.clone()
    }
    fn refined_request(&self) -> Option<Arc<RefinedExecutionRequest>> {
        self.refined_request.clone()
    }
    fn source_admissions(&self) -> Option<Arc<SourceAdmissions>> {
        self.source_admissions.clone()
    }
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

// L5 forge ports that reach the owner's private state (L5-FORGE-INDEX §3), and the integration
// tests' builders they share, each declared once: one copy of `forge::project`'s directory counter,
// so parallel tests of two forge modules never reuse (and remove) each other's project directory.
#[cfg(test)]
#[path = "../../tests/forge/mod.rs"]
mod forge;
#[cfg(test)]
mod forge_l5fp_exec2;
// Each of its tests drives the route to the scripted server, and the route needs the null
// character device: Windows refuses it
// (`forge_l5fp_exec2::test_windows_refuses_the_route_at_the_null_device`).
#[cfg(all(test, unix))]
mod forge_l5fp_exec3;
#[cfg(test)]
mod forge_l5fp_qbir1;
#[cfg(test)]
mod forge_tests;
#[cfg(test)]
#[path = "../../tests/scripted/mod.rs"]
mod scripted;

impl PremiseOwner for PostgresExecution {
    type Error = OwnerError;
    const FAMILY: &'static str = "postgres";
    fn facts(&mut self, premises: &RelationPremises) -> Result<RelationFacts, OwnerError> {
        postgres_facts(self, premises)
    }
    fn scan(
        &mut self,
        write: &dyn Fn(f64) -> Result<String, Raised>,
    ) -> Result<Vec<Vec<Native>>, OwnerError> {
        self.data_rows(write, Cursor::fetchall)
    }
    fn scans_once(&mut self, premises: &RelationPremises) -> Result<(), OwnerError> {
        scans_once(self, &(premises.namespace.clone(), premises.name.clone()))
    }
    fn fail(&mut self, premise: FailedPremise) {
        self.failed_premise = Some(premise);
    }
    fn lacks_zone(&self, error: &OwnerError) -> bool {
        // invalid_parameter_value
        error.sqlstate() == Some("22023")
    }
}

impl PostgresExecution {
    /// The rows of one data statement, [`PremiseOwner::scan`], as `fetch` reads them.
    fn data_rows(
        &mut self,
        write: &dyn Fn(f64) -> Result<String, Raised>,
        fetch: fn(&mut Cursor) -> Result<Vec<Vec<Native>>, PgError>,
    ) -> Result<Vec<Vec<Native>>, OwnerError> {
        let remaining = self._remaining()?;
        let sql = write(remaining)?;
        self._checkpoint()?;
        self._check_connection()?;
        // The server ends a scan at the deadline too.
        self.set_statement_timeout(remaining, STATEMENT_LIMIT)?;
        // The driver holds the result before its values are charged below: no text is longer than
        // twice its value's charge.
        let left = self.request.limits.max_bytes - self._catalog_bytes;
        let most = usize::try_from(left.saturating_mul(2)).unwrap_or(0);
        let rows = {
            let mut connection = self.connection_mut()?;
            let mut control = Cursor::new();
            (control.execute_within(&mut connection, &sql, most)).map_err(|error| {
                if error.class == RESULT_SIZE {
                    exec("EXECUTION_RESOURCE_LIMIT")
                } else {
                    error.into()
                }
            })?;
            fetch(&mut control)?
        };
        for value in rows.iter().flatten() {
            self._catalog_bytes += value_size(&result_value(value.clone()))? + 8;
        }
        self._check_profile_bytes(0)?;
        Ok(rows)
    }
}

impl CheckOwner for PostgresExecution {
    fn begin_checks(&mut self) -> Result<(), OwnerError> {
        self._checkpoint()?;
        self.control_statement(SAVEPOINT, None, false)?;
        Ok(())
    }
    fn check_rows(&mut self, sql: &str, most: usize) -> Result<Vec<Vec<Native>>, OwnerError> {
        reads_once(self, sql.as_bytes())?;
        let rows = self.data_rows(&|_| Ok(sql.to_owned()), Cursor::fetchall_stored)?;
        if rows.len() > most {
            return Err(exec("EXECUTION_METADATA"));
        }
        Ok(rows)
    }
    fn resume(&mut self) -> Result<(), OwnerError> {
        self._checkpoint()?;
        self.control_statement(ROLLBACK_TO_SAVEPOINT, None, false)?;
        self._check_connection()
    }
    fn end_checks(&mut self, ran: Result<(), OwnerError>) -> Result<(), OwnerError> {
        boundary(|| {
            let mut phase = "query";
            let ended = ran.and_then(|()| {
                self._checkpoint()?;
                self.complete(&mut phase)
            });
            match ended {
                Ok(_) => Ok(()),
                Err(error) => {
                    self.fail(&error, phase, &[]);
                    Err(error)
                }
            }
        })
    }
}
