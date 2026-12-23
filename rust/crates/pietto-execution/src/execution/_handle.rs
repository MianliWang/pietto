//! Mirror of `pietto.execution._handle` (`src/pietto/execution/_handle.py`, 647 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use arrow_array::RecordBatch;
use arrow_data::ArrayData;
use arrow_schema::SchemaRef;

use crate::execution::_duckdb::DuckDBAttempt;
use crate::execution::_errors::{
    AttemptFailed, ExecutionError, Failure, HandleMisuse, Raised, RequestRejected, attempt_failure,
    batch_failure, failure, numeric_word, record_failure, request_failure, schema_failure,
};
use crate::execution::_query::Template;
use crate::execution::_sqlite::SQLiteAttempt;
use crate::py::{Instance, Value};
use pietto_exec::_project::project_duckdb_result::DuckDBBatch;
use pietto_exec::_project::project_execution::{
    ExecutionFailure, ExecutionOutcome, remote_source_use_end,
};
use pietto_exec::_project::project_execution_mysql::MySQLExecution;
use pietto_exec::_project::project_execution_mysql_native::MySQLError;
use pietto_exec::_project::project_execution_postgres::{OwnerError, PostgresExecution};
use pietto_exec::_project::project_execution_postgres_adbc::PostgresADBCExecution;
use pietto_exec::_project::project_key_verification::RelationKey;
use pietto_exec::_project::project_public_execution::{
    AttemptOwner, attempt_facts, driver_error, prepare_attempt, prepare_mysql_attempt,
    prepare_postgres_adbc_attempt, result_schema,
};
use pietto_plan::_project::project_sql_plan::Raised as PlanRaised;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pietto_results::_project::project_arrow_interop::{
    _check_binding, _request, Captured, ManagedBatch, Requested,
};
use pietto_results::_project::project_result_contract::fail;

/// py: `execution/_handle.py:46`
pub const ROUTES: &[&str] = &[
    "postgres_rows",
    "postgres_adbc",
    "mysql_rows",
    "duckdb_arrow",
    "sqlite_file",
];

/// py: `execution/_handle.py:49`: the in-process routes (one caller input, no deployment premise,
/// their own request checks and attempt); `execute` matches each route's input type.
pub const _LOCAL: &[&str] = &["duckdb_arrow", "sqlite_file"];

/// py: `execution/_handle.py:56`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Outcome {
    pub attempt: String,
    pub route: String,
    pub end: String,
    pub source: String,
    pub transaction: String,
    pub delivery: String,
    pub cleanup: String,
    pub remote_source_use_end: String,
    pub rows: i64,
    pub batches: i64,
    pub bytes: i64,
    pub deadline_expired: bool,
    pub cancel_requested: bool,
    pub cancel_sent: bool,
    pub cancel_observed: bool,
    pub primary: Option<crate::execution::_errors::Failure>,
    pub cleanup_failures: Vec<crate::execution::_errors::Failure>,
    pub premise_compliance: String,
    pub native_definition_lifetime_exclusion: String,
}

/// py: `execution/_handle.py:93`
#[derive(Debug, Clone)]
pub struct UnclosedHandleWarning {
    pub code: String,
    pub outcome: std::sync::Arc<Outcome>,
    /// `str(warning)`.
    pub text: String,
}
impl UnclosedHandleWarning {
    /// py: line 102
    pub fn new(outcome: &std::sync::Arc<Outcome>) -> Self {
        let notice = failure("PIE-R5002", None, None, None, None);
        let text = notice.__str__().unwrap_or_default() + " (attempt=" + &outcome.attempt + ")";
        Self {
            code: notice.code,
            outcome: outcome.clone(),
            text,
        }
    }
}

/// py: `execution/_handle.py:109`. `outcome` is the owner's layered states
/// `(source, transaction, delivery, cleanup)`.
pub fn _end(
    closed: bool,
    _deadline: bool,
    terminal: Option<&str>,
    primary: Option<&Failure>,
    outcome: (&str, &str, &str, &str),
    dropped: bool,
) -> &'static str {
    let (source, transaction, delivery, cleanup) = outcome;
    if dropped {
        return "DROPPED";
    }
    if !closed {
        if cleanup == "FAILED_REMOTE_UNOBSERVED" {
            return "FAILED_REMOTE_UNOBSERVED";
        }
        // Delivery opens only when the attempt opened successfully.
        return if delivery == "NOT_STARTED" {
            "NOT_STARTED"
        } else {
            "OPEN"
        };
    }
    match terminal {
        Some("CANCELLED") => return "CANCELLED",
        Some("DEADLINE") => return "DEADLINE",
        _ => {}
    }
    if primary.is_none() && source == "EOF" && delivery == "COMPLETE" && transaction == "COMMIT_ACK"
    {
        return "COMPLETE";
    }
    if primary.is_some() {
        return "FAILED";
    }
    if transaction == "NOT_STARTED" {
        return "NOT_STARTED";
    }
    // `mysql_rows` sees the source's end with its last batch: a close before delivery's end keeps EOF.
    if source == "EARLY_CLOSE" || delivery == "INCOMPLETE" || terminal == Some("STOPPED_EARLY") {
        return "STOPPED_EARLY";
    }
    "FAILED"
}

/// py: `execution/_handle.py:137`. `record` is the owner's primary failure record
/// `(phase, sqlstate when it is a str, kind)` and `limit` its word for a read past `max_rows` or
/// `max_bytes`, which is PIE-R3004 in any phase.
pub fn _primary(
    record: Option<(Option<&str>, Option<&str>, Option<&str>)>,
    limit: Option<&str>,
    recorded: Option<&Failure>,
) -> Option<Failure> {
    let (phase, sqlstate, kind) = record?;
    if let Some(recorded) = recorded {
        return Some(recorded.clone());
    }
    if limit.is_some() {
        return Some(failure("PIE-R3004", limit, phase, sqlstate, kind));
    }
    let code = match phase {
        Some("consumer") => "PIE-R3007",
        Some("transaction") => "PIE-R3006",
        _ => "PIE-R3999",
    };
    Some(record_failure(phase, sqlstate, kind, code))
}

/// `composition.attempt_facts(owner)`: the owner's closed flag, deadline, established session,
/// layered outcome and terminal winner, read without I/O.
#[derive(Debug, Clone)]
pub struct AttemptFacts {
    pub closed: bool,
    pub deadline: bool,
    pub connected: bool,
    pub outcome: ExecutionOutcome,
    pub terminal: Option<&'static str>,
}

/// A checked batch an owner's `__next__` returns (`ResultBatch._managed`).
#[derive(Clone)]
pub enum Managed {
    DuckDB(Arc<DuckDBBatch>),
    /// A `ManagedBatch` (a remote route's rows, a saved replay's delivery, a verified export's
    /// slice), shared as Python shares the object: a copy of its ResultBatch holds the same one.
    Stored(Arc<Stored>),
}

/// A `ManagedBatch` without a lease: its RecordBatch, the window it exports (offsets, buffers and
/// bitmaps as PyArrow's copy holds them), the binding it captured (a requested schema must equal
/// its schema) and its closed flag.
pub struct Stored {
    pub batch: RecordBatch,
    pub window: Vec<ArrayData>,
    pub captured: Captured,
    pub closed: AtomicBool,
}
impl Stored {
    /// `ManagedBatch._check` (no lease).
    ///
    /// # Errors
    /// `ResultError("INTEROP_CLOSED")` once closed; the binding check's refusal.
    pub fn _check(&self) -> Result<(), Box<Raised>> {
        if self.closed.load(Ordering::SeqCst) {
            return Ok(fail("INTEROP_CLOSED")?);
        }
        Ok(_check_binding(&self.captured)?)
    }
}

impl std::fmt::Debug for Managed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DuckDB(batch) => f.debug_tuple("DuckDB").field(batch).finish(),
            Self::Stored(stored) => {
                (f.debug_tuple("Stored").field(&stored.batch)).finish_non_exhaustive()
            }
        }
    }
}
impl Managed {
    /// A new `ManagedBatch`'s batch and binding, open.
    #[must_use]
    pub fn stored(batch: RecordBatch, window: Vec<ArrayData>, captured: Captured) -> Self {
        let closed = AtomicBool::new(false);
        Self::Stored(Arc::new(Stored {
            batch,
            window,
            captured,
            closed,
        }))
    }
    /// `managed.__arrow_c_schema__()` of a stored batch: its binding schema. A DuckDB batch's
    /// answer is its PyArrow RecordBatch's (the shell asks it); here, the batch's schema.
    ///
    /// # Errors
    /// As [`Stored::_check`].
    pub fn __arrow_c_schema__(&self) -> Result<SchemaRef, Box<Raised>> {
        match self {
            Self::DuckDB(batch) => Ok(batch.batch().schema()),
            Self::Stored(stored) => {
                stored._check()?;
                Ok(stored.captured.schema.clone())
            }
        }
    }
    /// The checks `managed.__arrow_c_array__(requested_schema)` makes before it exports a stored
    /// batch as it is (`_check`, `_request`); a DuckDB batch leaves a request to PyArrow's
    /// `RecordBatch.__arrow_c_array__` (the shell's).
    ///
    /// # Errors
    /// As [`Stored::_check`]; `ResultError("INTEROP_REQUEST")` for a requested schema that is
    /// not the binding's.
    pub fn _request(&self, requested: Requested) -> Result<(), Box<Raised>> {
        match self {
            Self::DuckDB(_) => Ok(()),
            Self::Stored(stored) => {
                stored._check()?;
                Ok(_request(requested, &stored.captured)?)
            }
        }
    }
    /// `composition.batch_rows(managed)`.
    #[must_use]
    pub fn batch_rows(&self) -> i64 {
        i64::try_from(self.batch().num_rows()).unwrap_or(i64::MAX)
    }
    /// The batch the shell exports through the Arrow PyCapsule interface (`__arrow_c_schema__`,
    /// `__arrow_c_array__(requested_schema)`).
    #[must_use]
    pub fn batch(&self) -> &RecordBatch {
        match self {
            Self::DuckDB(batch) => batch.batch(),
            Self::Stored(stored) => &stored.batch,
        }
    }
    /// The columns a stored batch exports in place of the RecordBatch's.
    #[must_use]
    pub fn window(&self) -> Option<&[ArrayData]> {
        match self {
            Self::DuckDB(_) => None,
            Self::Stored(stored) => Some(&stored.window),
        }
    }
    /// `managed.close()`.
    pub fn close(&self) {
        match self {
            Self::DuckDB(batch) => batch.close(),
            Self::Stored(stored) => stored.closed.store(true, Ordering::SeqCst),
        }
    }
}

/// The thread an opened attempt's Python owner started (the deadline `threading.Timer`, MySQL's
/// control `Thread`). It held the owner until it ended, so a dropped handle kept its session until
/// then and interpreter exit waited for it: the shell starts a Python thread so named that holds
/// the handle until `ended` disconnects.
#[derive(Debug)]
pub struct OwnerThread {
    /// The name set on the thread: given to `Thread(name=...)` when `named` (MySQL's control
    /// thread), else set on a `threading.Timer()` that threading's counter first named `Thread-N`;
    /// `None` keeps that name (DuckDB's timer).
    pub name: Option<String>,
    pub named: bool,
    /// `timer.daemon = True` (DuckDB's); the others inherit the opening thread's flag.
    pub daemon: bool,
    /// Disconnects when the owner's own thread ends.
    pub ended: mpsc::Receiver<()>,
}

/// The methods of [`Owner`], apart from its auto traits: `EmissionArtifactMethods` says why.
pub trait OwnerMethods {
    /// `owner.attempt`.
    fn attempt(&self) -> String;
    /// `composition.attempt_facts(owner)`.
    fn attempt_facts(&self) -> AttemptFacts;
    /// Phase87: the attempt failed in a declared-key scan that its own statement bound ended
    /// before the deadline (`mysql_rows`' `MAX_EXECUTION_TIME`), which is PIE-R3002.
    fn statement_bound(&self) -> bool {
        false
    }
    /// The verified key whose duplicate ended the scan, if any.
    fn duplicate_key(&self) -> Option<RelationKey> {
        None
    }
    /// The detail word of a server's numeric error ([`numeric_word`]).
    fn numeric_word(&self, _error: &Raised) -> Option<&'static str> {
        None
    }
    /// `owner.open()`.
    ///
    /// # Errors
    /// What failed, after the owner recorded it.
    fn open(&self) -> Result<(), Box<Raised>>;
    /// `owner.__next__()`: a batch, or `None` where Python raises `StopIteration`.
    ///
    /// # Errors
    /// What failed, after the owner recorded it.
    fn __next__(&self) -> Result<Option<Managed>, Box<Raised>>;
    /// `owner.close()`.
    fn close(&self);
    /// `owner.cancel()`.
    fn cancel(&self);
    /// `owner.__exit__(kind, error, traceback)` with `type(error).__name__`.
    fn __exit__(&self, error: Option<&str>);
    /// `owner.schema()` on the local routes, `composition.result_schema(owner)` on the others.
    ///
    /// # Errors
    /// What the schema's owner raised.
    fn schema(&self) -> Result<SchemaRef, Box<Raised>>;
    /// The opened attempt's [`OwnerThread`], taken once; `None` before it starts and on SQLite.
    fn take_thread(&self) -> Option<OwnerThread> {
        None
    }
}
/// The private owner surface a ResultHandle reads: one attempt on one route.
pub trait Owner: OwnerMethods + Send + Sync + std::fmt::Debug {}

impl Owner for SQLiteAttempt {}
impl OwnerMethods for SQLiteAttempt {
    fn attempt(&self) -> String {
        self.attempt.clone()
    }
    fn attempt_facts(&self) -> AttemptFacts {
        let (closed, deadline, connected, terminal) = {
            let s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            (
                s.closed,
                s.deadline_expired,
                s.session_id.is_some(),
                s.terminal,
            )
        };
        AttemptFacts {
            closed,
            deadline,
            connected,
            outcome: self.outcome(),
            terminal,
        }
    }
    fn open(&self) -> Result<(), Box<Raised>> {
        SQLiteAttempt::open(self)
    }
    fn __next__(&self) -> Result<Option<Managed>, Box<Raised>> {
        Ok(SQLiteAttempt::__next__(self)?.map(Managed::DuckDB))
    }
    fn close(&self) {
        SQLiteAttempt::close(self);
    }
    fn cancel(&self) {
        SQLiteAttempt::cancel(self, false);
    }
    fn __exit__(&self, error: Option<&str>) {
        SQLiteAttempt::__exit__(self, error);
    }
    fn schema(&self) -> Result<SchemaRef, Box<Raised>> {
        SQLiteAttempt::schema(self)
    }
}

impl Owner for DuckDBAttempt {}
impl OwnerMethods for DuckDBAttempt {
    fn attempt(&self) -> String {
        self.attempt.clone()
    }
    fn attempt_facts(&self) -> AttemptFacts {
        let (closed, deadline, connected, terminal) = {
            let s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            (
                s.closed,
                s.deadline_expired,
                s.session_id.is_some(),
                s.terminal,
            )
        };
        AttemptFacts {
            closed,
            deadline,
            connected,
            outcome: self.outcome(),
            terminal,
        }
    }
    fn open(&self) -> Result<(), Box<Raised>> {
        DuckDBAttempt::open(self)
    }
    fn __next__(&self) -> Result<Option<Managed>, Box<Raised>> {
        Ok(DuckDBAttempt::__next__(self)?.map(Managed::DuckDB))
    }
    fn close(&self) {
        DuckDBAttempt::close(self);
    }
    fn cancel(&self) {
        DuckDBAttempt::cancel(self, false);
    }
    fn __exit__(&self, error: Option<&str>) {
        DuckDBAttempt::__exit__(self, error);
    }
    fn schema(&self) -> Result<SchemaRef, Box<Raised>> {
        DuckDBAttempt::schema(self)
    }
    fn take_thread(&self) -> Option<OwnerThread> {
        let ended = (self.state.lock().unwrap_or_else(PoisonError::into_inner))
            .timer_end
            .take()?;
        Some(OwnerThread {
            name: None,
            named: false,
            daemon: true,
            ended,
        })
    }
}

/// What the handle calls on a remote route's prepared owner: the PostgreSQL rows, ADBC and MySQL
/// owners take the same steps and differ in what they raise.
trait RouteAttempt: AttemptOwner + Send + 'static {
    /// `owner.cancel()` through the control the owner shares with its controller thread, callable
    /// while another thread's step holds the owner.
    fn canceller(&self) -> Box<dyn Fn() + Send + Sync>;
    fn open(&mut self) -> Result<(), Box<Raised>>;
    /// `owner.__next__()`'s checked batch, or `None` where Python raises `StopIteration`.
    fn next(&mut self) -> Result<Option<Managed>, Box<Raised>>;
    fn close(&mut self);
    /// `owner.__exit__` with the consumer's exception (the owner records its class name).
    fn exit(&mut self, error: Option<PlanRaised>);
    /// The owner's thread, once (see [`OwnerThread`]).
    fn take_timer(&mut self) -> Option<OwnerThread>;
    fn duplicate_key(&self) -> Option<&RelationKey>;
    /// [`OwnerMethods::statement_bound`].
    fn statement_bound(&self) -> bool {
        false
    }
    /// Whether a source of the statement computes an Int that can fail as its own operations do.
    fn sources_compute(&self) -> bool {
        false
    }
}

/// A class name for the owner's `&'static` failure kind: each distinct name is leaked once.
pub fn interned(name: &str) -> &'static str {
    static NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = names.iter().find(|known| **known == name) {
        return found;
    }
    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    names.push(leaked);
    leaked
}

/// A driver's error as the handle reads it: its class's module and name, SQLSTATE and text.
fn driver_raised(module: &str, class: &str, sqlstate: Option<String>, text: &str) -> Box<Raised> {
    let mut raised = Raised::new((module, class), text);
    raised.sqlstate = sqlstate;
    Box::new(raised)
}

/// What a PostgreSQL owner raised: a driver error is `psycopg.errors`' for a server's error, else
/// `psycopg`'s (`adbc_driver_manager`'s on the ADBC route).
fn owner_raised(error: OwnerError, adbc: bool) -> Box<Raised> {
    match error {
        OwnerError::Raised(error) => Box::new(Raised::from(&error)),
        OwnerError::Driver(error) => {
            let module = match (adbc, &error.sqlstate) {
                (true, _) => "adbc_driver_manager",
                (false, Some(_)) => "psycopg.errors",
                (false, None) => "psycopg",
            };
            driver_raised(module, error.class, error.sqlstate, &error.message)
        }
    }
}

/// What a MySQL owner raised: a driver error is `mysql.connector.errors`' unless the driver let a
/// builtin or `struct.error` through; its text is mysql.connector's `str(error)`.
fn mysql_raised(error: MySQLError) -> Box<Raised> {
    match error {
        MySQLError::Raised(error) => Box::new(Raised::from(&error)),
        MySQLError::Driver(error) => {
            let module = match error.class {
                "error" => "struct",
                "IndexError" | "UnicodeDecodeError" | "ValueError" => "builtins",
                _ => "mysql.connector.errors",
            };
            let text = match (error.errno.filter(|errno| *errno != -1), &error.sqlstate) {
                (Some(errno), Some(state)) if !state.is_empty() => {
                    format!("{errno} ({state}): {}", error.message)
                }
                (Some(errno), _) => format!("{errno}: {}", error.message),
                (None, _) => error.message,
            };
            driver_raised(module, error.class, error.sqlstate, &text)
        }
    }
}

/// A new `ManagedBatch` as the handle holds it.
pub fn managed(batch: ManagedBatch) -> Managed {
    let rows = batch._batch.expect("a new managed batch holds its batch");
    Managed::stored(rows, batch._window, batch._captured)
}

impl RouteAttempt for PostgresExecution {
    fn duplicate_key(&self) -> Option<&RelationKey> {
        PostgresExecution::duplicate_key(self)
    }
    fn sources_compute(&self) -> bool {
        (self.qualification()).is_none_or(|qualification| qualification.computes_int())
    }
    fn canceller(&self) -> Box<dyn Fn() + Send + Sync> {
        let control = self.control();
        Box::new(move || {
            control.cancel(false);
        })
    }
    fn open(&mut self) -> Result<(), Box<Raised>> {
        PostgresExecution::open(self).map_err(|error| owner_raised(error, false))
    }
    fn next(&mut self) -> Result<Option<Managed>, Box<Raised>> {
        let batch = self
            .__next__()
            .map_err(|error| owner_raised(error, false))?;
        Ok(batch.map(managed))
    }
    fn close(&mut self) {
        PostgresExecution::close(self);
    }
    fn exit(&mut self, error: Option<PlanRaised>) {
        self.__exit__(error.map(OwnerError::Raised).as_ref());
    }
    fn take_timer(&mut self) -> Option<OwnerThread> {
        let (name, ended) = PostgresExecution::take_timer(self)?;
        Some(OwnerThread {
            name: Some(name),
            named: false,
            daemon: false,
            ended,
        })
    }
}

impl RouteAttempt for PostgresADBCExecution {
    fn duplicate_key(&self) -> Option<&RelationKey> {
        PostgresADBCExecution::duplicate_key(self)
    }
    fn sources_compute(&self) -> bool {
        (self.qualification()).is_none_or(|qualification| qualification.computes_int())
    }
    fn canceller(&self) -> Box<dyn Fn() + Send + Sync> {
        let control = self.control();
        Box::new(move || {
            control.cancel(false);
        })
    }
    fn open(&mut self) -> Result<(), Box<Raised>> {
        PostgresADBCExecution::open(self).map_err(|error| owner_raised(error, true))
    }
    fn next(&mut self) -> Result<Option<Managed>, Box<Raised>> {
        let batch = self.__next__().map_err(|error| owner_raised(error, true))?;
        Ok(batch.map(managed))
    }
    fn close(&mut self) {
        PostgresADBCExecution::close(self);
    }
    fn exit(&mut self, error: Option<PlanRaised>) {
        self.__exit__(error.map(OwnerError::Raised).as_ref());
    }
    fn take_timer(&mut self) -> Option<OwnerThread> {
        let (name, ended) = PostgresADBCExecution::take_timer(self)?;
        Some(OwnerThread {
            name: Some(name),
            named: false,
            daemon: false,
            ended,
        })
    }
}

impl RouteAttempt for MySQLExecution {
    fn duplicate_key(&self) -> Option<&RelationKey> {
        MySQLExecution::duplicate_key(self)
    }
    fn canceller(&self) -> Box<dyn Fn() + Send + Sync> {
        let control = self.control();
        Box::new(move || {
            control.cancel(false);
        })
    }
    fn open(&mut self) -> Result<(), Box<Raised>> {
        MySQLExecution::open(self).map_err(mysql_raised)
    }
    fn next(&mut self) -> Result<Option<Managed>, Box<Raised>> {
        Ok(self.__next__().map_err(mysql_raised)?.map(managed))
    }
    fn close(&mut self) {
        MySQLExecution::close(self);
    }
    fn exit(&mut self, error: Option<PlanRaised>) {
        self.__exit__(error.map(MySQLError::Raised).as_ref());
    }
    fn take_timer(&mut self) -> Option<OwnerThread> {
        let (name, ended) = MySQLExecution::take_timer(self)?;
        Some(OwnerThread {
            name: Some(name),
            named: true,
            daemon: false,
            ended,
        })
    }
    fn statement_bound(&self) -> bool {
        self.key_scan_bound
    }
}

/// A remote route's prepared owner (`composition.prepare_attempt`,
/// `prepare_postgres_adbc_attempt`, `prepare_mysql_attempt`) behind the handle's shared calls:
/// its steps take turns on a mutex; `cancel` goes through the control it shares with a
/// controller thread.
struct RouteOwner<E> {
    attempt: String,
    cancel: Box<dyn Fn() + Send + Sync>,
    owner: Mutex<E>,
}
impl<E> std::fmt::Debug for RouteOwner<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RouteOwner")
            .field("attempt", &self.attempt)
            .finish_non_exhaustive()
    }
}
impl<E: RouteAttempt> RouteOwner<E> {
    fn shared(owner: E) -> Arc<dyn Owner> {
        Arc::new(Self {
            attempt: owner.outcome().attempt,
            cancel: owner.canceller(),
            owner: Mutex::new(owner),
        })
    }
    fn owner(&self) -> std::sync::MutexGuard<'_, E> {
        self.owner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
impl<E: RouteAttempt> Owner for RouteOwner<E> {}
impl<E: RouteAttempt> OwnerMethods for RouteOwner<E> {
    fn attempt(&self) -> String {
        self.attempt.clone()
    }
    fn attempt_facts(&self) -> AttemptFacts {
        let (closed, deadline, connected, outcome, terminal) = attempt_facts(&*self.owner());
        AttemptFacts {
            closed,
            deadline,
            connected,
            outcome,
            terminal,
        }
    }
    fn open(&self) -> Result<(), Box<Raised>> {
        self.owner().open()
    }
    fn __next__(&self) -> Result<Option<Managed>, Box<Raised>> {
        self.owner().next()
    }
    fn close(&self) {
        self.owner().close();
    }
    fn cancel(&self) {
        (self.cancel)();
    }
    fn __exit__(&self, error: Option<&str>) {
        let error = error.map(|name| PlanRaised::new(interned(name), ""));
        self.owner().exit(error);
    }
    fn schema(&self) -> Result<SchemaRef, Box<Raised>> {
        let request = self.owner().request();
        result_schema(&request).map_err(|error| Box::new(Raised::from(&error)))
    }
    fn take_thread(&self) -> Option<OwnerThread> {
        self.owner().take_timer()
    }
    fn duplicate_key(&self) -> Option<RelationKey> {
        self.owner().duplicate_key().cloned()
    }
    fn statement_bound(&self) -> bool {
        self.owner().statement_bound()
    }
    fn numeric_word(&self, error: &Raised) -> Option<&'static str> {
        let owner = self.owner();
        let request = owner.request();
        let evidence = request.artifact.fields().evidence();
        numeric_word(error, &evidence, owner.sources_compute())
    }
}

/// An owner's failure record as `_primary` reads it: `(phase, sqlstate, kind)`.
fn record(failure: &ExecutionFailure) -> (Option<&str>, Option<&str>, Option<&str>) {
    match failure {
        ExecutionFailure::ExecutionFailureBase(f) => {
            (Some(&f.phase), f.sqlstate.as_deref(), Some(&f.kind))
        }
        ExecutionFailure::MySQLFailure(f) => (Some(&f.phase), f.sqlstate.as_deref(), Some(&f.kind)),
    }
}

/// py: `execution/_handle.py:148`
#[must_use]
pub fn _outcome(
    owner: &dyn Owner,
    route: &str,
    recorded: Option<&Failure>,
    dropped: bool,
) -> Outcome {
    let facts = owner.attempt_facts();
    let o = &facts.outcome;
    let limit = o.primary.as_ref().and_then(ExecutionFailure::detail);
    let primary = _primary(o.primary.as_ref().map(record), limit, recorded);
    // A check that found the deadline passed before the timer fired ended the attempt at that
    // same deadline.
    let deadline = facts.deadline || primary.as_ref().is_some_and(|p| p.code == "PIE-R3001");
    let states = (&*o.source, &*o.transaction, &*o.delivery, &*o.cleanup);
    Outcome {
        attempt: o.attempt.clone(),
        route: route.to_owned(),
        end: _end(
            facts.closed,
            deadline,
            facts.terminal,
            primary.as_ref(),
            states,
            dropped,
        )
        .to_owned(),
        source: o.source.clone(),
        transaction: o.transaction.clone(),
        delivery: o.delivery.clone(),
        cleanup: o.cleanup.clone(),
        remote_source_use_end: remote_source_use_end(&o.transaction).to_owned(),
        rows: o.rows,
        batches: o.batches,
        bytes: o.bytes,
        deadline_expired: deadline,
        cancel_requested: o.cancel_requested,
        cancel_sent: o.cancel_sent,
        cancel_observed: o.cancel_observed,
        primary,
        cleanup_failures: (o.cleanup_failures.iter())
            .map(|r| {
                let (phase, sqlstate, kind) = record(r);
                record_failure(phase, sqlstate, kind, "PIE-R5001")
            })
            .collect(),
        premise_compliance: "NOT_INDEPENDENTLY_VERIFIED".to_owned(),
        native_definition_lifetime_exclusion: "NOT_DEMONSTRATED".to_owned(),
    }
}

/// py: `execution/_handle.py:175`: the warning a garbage-collection callback raises (no I/O and
/// no lock but the owner's own, only a snapshot); the shell passes it to `warnings.warn`.
#[must_use]
pub fn _dropped(owner: &dyn Owner, route: &str) -> UnclosedHandleWarning {
    UnclosedHandleWarning::new(&Arc::new(_outcome(owner, route, None, true)))
}

fn misuse(failure: Failure, attempt: Option<String>) -> HandleMisuse {
    HandleMisuse {
        failure: failure.raised(),
        attempt,
        outcome: None,
    }
}

/// py: `execution/_handle.py:180`: one checked batch of result rows, owned by the caller.
#[derive(Debug)]
pub struct ResultBatch {
    pub _managed: Managed,
    pub _rows: i64,
    pub _closed: AtomicBool,
}
impl PartialEq for ResultBatch {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ResultBatch {}
impl std::hash::Hash for ResultBatch {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ResultBatch {
    /// py: line 195: the public constructor refuses (`TypeError` with this text).
    ///
    /// # Errors
    /// Always.
    pub fn __init__() -> Result<std::convert::Infallible, String> {
        Err("ResultBatch objects are returned by a ResultHandle".to_owned())
    }
    /// py: line 198
    #[must_use]
    pub fn num_rows(&self) -> i64 {
        self._rows
    }
    /// py: line 202
    #[must_use]
    pub fn closed(&self) -> bool {
        self._closed.load(Ordering::SeqCst)
    }
    /// py: line 205: the managed batch to export. The shell runs the export and turns its
    /// exception into `HandleMisuse(batch_failure(caught))` ([`ResultBatch::_refused`]).
    ///
    /// # Errors
    /// PIE-R4002 `PUBLIC_BATCH_CLOSED` once closed.
    pub fn _export(&self) -> Result<&Managed, HandleMisuse> {
        if self.closed() {
            return Err(misuse(
                failure("PIE-R4002", Some("PUBLIC_BATCH_CLOSED"), None, None, None),
                None,
            ));
        }
        Ok(&self._managed)
    }
    /// py: line 210: the refusal of an export that raised.
    #[must_use]
    pub fn _refused(error: &Raised) -> HandleMisuse {
        misuse(batch_failure(error), None)
    }
    /// py: line 214: the schema the shell exports with `__arrow_c_schema__`.
    ///
    /// # Errors
    /// As [`ResultBatch::_export`].
    pub fn __arrow_c_schema__(&self) -> Result<SchemaRef, HandleMisuse> {
        Ok(self._export()?.batch().schema())
    }
    /// py: line 217: the batch the shell exports with `__arrow_c_array__(requested_schema)`.
    ///
    /// # Errors
    /// As [`ResultBatch::_export`].
    pub fn __arrow_c_array__(&self) -> Result<RecordBatch, HandleMisuse> {
        Ok(self._export()?.batch().clone())
    }
    /// py: line 220
    pub fn close(&self) {
        if !self._closed.swap(true, Ordering::SeqCst) {
            self._managed.close();
        }
    }
    /// py: line 225
    #[must_use]
    pub fn __enter__(&self) -> &Self {
        self
    }
    /// py: line 228
    pub fn __exit__(&self) -> bool {
        self.close();
        false
    }
    /// py: line 232
    #[must_use]
    pub fn __repr__(&self) -> String {
        let state = if self.closed() { ", closed=True" } else { "" };
        format!("ResultBatch(num_rows={}{state})", self._rows)
    }
}

/// py: `execution/_handle.py:237`
#[must_use]
pub fn _batch(managed: Managed) -> Arc<ResultBatch> {
    Arc::new(ResultBatch {
        _rows: managed.batch_rows(),
        _managed: managed,
        _closed: AtomicBool::new(false),
    })
}

/// py: `execution/_handle.py:245`: one attempt of one compiled query on one route; `execute()`
/// creates it unopened. Use it from one thread; `cancel()` is the sole operation a controller
/// thread may call while another thread consumes the handle.
#[derive(Debug)]
pub struct ResultHandle {
    pub _owner: Arc<dyn Owner>,
    pub _route: String,
    /// `self._finalizer is not None`: armed while an opening attempt holds what a drop would
    /// strand. The shell's finalizer (on the handle's drop, and at interpreter exit) warns with
    /// [`_dropped`] while it is armed.
    pub _finalizer: Mutex<bool>,
    pub _recorded: Mutex<Option<Failure>>,
}
impl PartialEq for ResultHandle {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ResultHandle {}
impl std::hash::Hash for ResultHandle {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
impl ResultHandle {
    /// py: line 262: the public constructor refuses (`TypeError` with this text).
    ///
    /// # Errors
    /// Always.
    pub fn __init__() -> Result<std::convert::Infallible, String> {
        Err("ResultHandle objects are created by execute()".to_owned())
    }
    /// py: line 265 (`TypeError` with this text; no instance state is read).
    ///
    /// # Errors
    /// Always.
    pub fn __reduce_ex__(_protocol: &crate::py::Value) -> Result<std::convert::Infallible, String> {
        Err("ResultHandle cannot be pickled or copied".to_owned())
    }
    /// py: line 269
    #[must_use]
    pub fn attempt(&self) -> String {
        self._owner.attempt()
    }
    /// py: line 273
    #[must_use]
    pub fn route(&self) -> String {
        self._route.clone()
    }
    /// py: line 277
    #[must_use]
    pub fn closed(&self) -> bool {
        self._owner.attempt_facts().closed
    }
    /// py: line 281
    #[must_use]
    pub fn outcome(&self) -> Arc<Outcome> {
        let recorded = lock(&self._recorded).clone();
        Arc::new(_outcome(
            &*self._owner,
            &self._route,
            recorded.as_ref(),
            false,
        ))
    }
    /// py: line 284: the Arrow schema of this attempt's batches, without I/O; the shell exports
    /// it with `__arrow_c_schema__`.
    ///
    /// # Errors
    /// PIE-R4004 for what the schema's owner raised.
    pub fn __arrow_c_schema__(&self) -> Result<SchemaRef, HandleMisuse> {
        (self._owner.schema())
            .map_err(|caught| misuse(schema_failure(&caught), Some(self.attempt())))
    }
    /// py: line 298: only an opening attempt holds a connection that a drop would strand.
    pub fn _arm(&self) {
        let mut armed = lock(&self._finalizer);
        if !*armed && !self.closed() {
            *armed = true;
        }
    }
    /// py: line 303
    pub fn _settle(&self) {
        let mut armed = lock(&self._finalizer);
        if *armed && self.closed() {
            *armed = false;
        }
    }
    /// py: line 308
    #[must_use]
    pub fn _cleanup_retry_pending(&self) -> bool {
        !self.closed() && self.outcome().end == "FAILED_REMOTE_UNOBSERVED"
    }
    /// py: line 311: `step`'s value, or `None` where it raised `StopIteration`.
    /// shortcut: a Rust owner raises only `Exception`s; Python's `BaseException` branch (PIE-R3008
    /// for a `KeyboardInterrupt` inside a step) is the shell's once it checks signals in a step.
    ///
    /// # Errors
    /// `HandleMisuse` for a PIE-R4 refusal, else `AttemptFailed` with the outcome.
    pub fn _run<T>(
        &self,
        step: impl FnOnce() -> Result<Option<T>, Box<Raised>>,
    ) -> Result<Option<T>, ExecutionError> {
        let caught = match step() {
            Ok(None) => {
                self._settle();
                return Ok(None);
            }
            Ok(Some(value)) => return Ok(Some(value)),
            Err(caught) => caught,
        };
        let facts = self._owner.attempt_facts();
        let primary = facts.outcome.primary.as_ref().map(record);
        let mut refusal = if facts.terminal == Some("CANCELLED") {
            failure("PIE-R3009", None, None, None, None)
        } else {
            attempt_failure(
                &caught,
                primary.and_then(|(phase, _, _)| phase),
                facts.deadline,
                facts.connected,
                driver_error(&caught.module),
                self._owner.statement_bound(),
            )
        };
        if refusal.code == "PIE-R3003" && refusal.detail.is_none() {
            refusal.detail = self._owner.numeric_word(&caught).map(str::to_owned);
        }
        if refusal.code == "PIE-R2007" && refusal.detail.as_deref() == Some("source_key_duplicate")
        {
            refusal.duplicate_key = self._owner.duplicate_key().map(Arc::new);
        }
        if refusal.code == "PIE-R3006"
            && let Some((phase, sqlstate, kind)) = primary
        {
            // The owner raises one wrapper when its end-of-result commit or cleanup failed; the
            // failure it recorded keeps the phase, SQLSTATE and exception class, exactly as
            // close() reports it.
            refusal = record_failure(phase, sqlstate, kind, "PIE-R3006");
        }
        let attempt = Some(self._owner.attempt());
        if refusal.code.starts_with("PIE-R4") {
            return Err(ExecutionError::HandleMisuse(Arc::new(misuse(
                refusal, attempt,
            ))));
        }
        lock(&self._recorded).get_or_insert_with(|| refusal.clone());
        self._settle();
        Err(ExecutionError::AttemptFailed(Arc::new(AttemptFailed {
            failure: refusal.raised(),
            attempt,
            outcome: Some(self.outcome()),
        })))
    }
    fn pending(&self) -> Result<(), ExecutionError> {
        if self._cleanup_retry_pending() {
            let refusal = failure("PIE-R4001", None, None, None, None);
            let attempt = Some(self._owner.attempt());
            return Err(ExecutionError::HandleMisuse(Arc::new(misuse(
                refusal, attempt,
            ))));
        }
        Ok(())
    }
    /// py: line 354
    ///
    /// # Errors
    /// As [`ResultHandle::_run`], or PIE-R4001 while a cleanup retry is pending.
    pub fn __enter__(&self) -> Result<&Self, ExecutionError> {
        self.pending()?;
        self._arm();
        self._run(|| self._owner.open().map(Some))?;
        Ok(self)
    }
    /// py: line 361
    #[must_use]
    pub fn __iter__(&self) -> &Self {
        self
    }
    /// py: line 364: the next batch, or `None` where Python raises `StopIteration`.
    ///
    /// # Errors
    /// As [`ResultHandle::__enter__`].
    pub fn __next__(&self) -> Result<Option<Arc<ResultBatch>>, ExecutionError> {
        self.pending()?;
        self._arm();
        Ok(self._run(|| self._owner.__next__())?.map(_batch))
    }
    /// py: line 370: close the attempt; idempotent. Before the end this stops early.
    pub fn close(&self) {
        self._owner.close();
        self._settle();
    }
    /// py: line 375: request cancellation; the sole cross-thread handle operation.
    pub fn cancel(&self) {
        self._owner.cancel();
    }
    /// py: line 383. `error` is the with block's exception: `type(error).__name__` and whether it
    /// is an `Exception`. After the attempt ended, it passes through and changes nothing.
    pub fn __exit__(&self, error: Option<(&str, bool)>) -> bool {
        let facts = self._owner.attempt_facts();
        if !facts.closed {
            if let Some((name, exception)) = error {
                let mut recorded = lock(&self._recorded);
                if recorded.is_none() && facts.outcome.primary.is_none() {
                    let code = if exception { "PIE-R3007" } else { "PIE-R3008" };
                    *recorded = Some(failure(code, None, Some("consumer"), None, Some(name)));
                }
            }
            self._owner.__exit__(error.map(|(name, _)| name));
        }
        self._settle();
        false
    }
    /// py: line 400. The route, the attempt id (hex) and the end are ASCII words, which `repr`
    /// quotes with `'`.
    #[must_use]
    pub fn __repr__(&self) -> String {
        format!(
            "ResultHandle(route='{}', attempt='{}', end='{}')",
            self._route,
            self.attempt(),
            self.outcome().end
        )
    }
}

/// py: `execution/_handle.py:407`
pub fn _refuse(code: &str, detail: &str) -> RequestRejected {
    RequestRejected::new(failure(code, Some(detail), None, None, None))
}

/// py: `execution/_handle.py:411`
#[must_use]
pub fn _handle(owner: Arc<dyn Owner>, route: &str) -> Arc<ResultHandle> {
    Arc::new(ResultHandle {
        _owner: owner,
        _route: route.to_owned(),
        _finalizer: Mutex::new(false),
        _recorded: Mutex::new(None),
    })
}

/// py: `execution/_handle.py:420`. The shell passes the Python defaults
/// (`limits=ExecutionLimits()`, `isolation="stable"`, `values=None`, `parameters=None`) and the
/// composition root's `supported_compatibility()`.
pub fn execute(
    query: &Value,
    route: &Value,
    access: &Value,
    premise: &Value,
    limits: &Value,
    isolation: &Value,
    values: &Value,
    parameters: &Value,
    supported: &[CompiledValue],
) -> Result<Arc<ResultHandle>, RequestRejected> {
    let query = match query {
        Value::None => return Err(_refuse("PIE-R1001", "PUBLIC_QUERY_REQUIRED")),
        Value::Object(Instance::CompiledQuery(query)) => query,
        _ => return Err(_refuse("PIE-R1002", "PUBLIC_QUERY_TYPE")),
    };
    let route = match route {
        Value::None => return Err(_refuse("PIE-R1001", "PUBLIC_ROUTE_REQUIRED")),
        Value::Str(route) => route.as_str().unwrap_or_default(),
        _ => return Err(_refuse("PIE-R1002", "PUBLIC_ROUTE_TYPE")),
    };
    let dialect = match route {
        "postgres_rows" | "postgres_adbc" => "postgres",
        "mysql_rows" => "mysql",
        "duckdb_arrow" => "duckdb",
        "sqlite_file" => "sqlite",
        _ => return Err(_refuse("PIE-R1003", "PUBLIC_ROUTE_UNAVAILABLE")),
    };
    if query._dialect != dialect {
        return Err(_refuse("PIE-R1003", "EXECUTION_TARGET"));
    }
    if *access == Value::None {
        return Err(_refuse("PIE-R1001", "PUBLIC_ACCESS_REQUIRED"));
    }
    let local = _LOCAL.contains(&route);
    if local {
        // D79.03 and PL.47: the route's input, and no deployment premise; a tuple of inputs on
        // duckdb_arrow (D79.19).
        let fits = match (route, access) {
            ("sqlite_file", Value::Object(Instance::SQLiteFileInput(_))) => true,
            ("duckdb_arrow", Value::Object(Instance::DuckDBArrowInput(_))) => true,
            ("duckdb_arrow", Value::Tuple(items)) => items
                .iter()
                .all(|item| matches!(item, Value::Object(Instance::DuckDBArrowInput(_)))),
            _ => false,
        };
        if !fits {
            return Err(_refuse("PIE-R1002", "PUBLIC_ACCESS_TYPE"));
        }
        if *premise != Value::None {
            return Err(_refuse("PIE-R1002", "PUBLIC_PREMISE_TYPE"));
        }
    } else {
        let postgres = route.starts_with("postgres_");
        let access_fits = match access {
            Value::Object(Instance::PostgresAccess(_)) => postgres,
            Value::Object(Instance::MySQLAccess(_)) => !postgres,
            _ => false,
        };
        if !access_fits {
            return Err(_refuse("PIE-R1002", "PUBLIC_ACCESS_TYPE"));
        }
        let premise_fits = match premise {
            Value::None => return Err(_refuse("PIE-R1001", "PUBLIC_PREMISE_REQUIRED")),
            Value::Object(Instance::PostgresDeploymentPremise(_)) => postgres,
            Value::Object(Instance::MySQLDeploymentPremise(_)) => !postgres,
            _ => false,
        };
        if !premise_fits {
            return Err(_refuse("PIE-R1002", "PUBLIC_PREMISE_TYPE"));
        }
    }
    match limits {
        Value::None => return Err(_refuse("PIE-R1001", "PUBLIC_LIMITS_REQUIRED")),
        Value::Object(Instance::ExecutionLimits(_)) => {}
        _ => return Err(_refuse("PIE-R1002", "PUBLIC_LIMITS_TYPE")),
    }
    if *isolation == Value::None {
        return Err(_refuse("PIE-R1001", "PUBLIC_ISOLATION_REQUIRED"));
    }
    if !matches!(values, Value::None | Value::Tuple(_)) {
        return Err(_refuse("PIE-R1002", "PUBLIC_VALUES_TYPE"));
    }
    let parameters_fit = match parameters {
        Value::None => true,
        Value::Dict(pairs) => pairs.iter().all(|(key, _)| matches!(key, Value::Str(_))),
        _ => false,
    };
    if !parameters_fit {
        return Err(_refuse("PIE-R1002", "PUBLIC_PARAMETERS_TYPE"));
    }
    if local {
        let Value::Object(Instance::ExecutionLimits(limits)) = limits else {
            unreachable!("checked above")
        };
        let parameters = match parameters {
            Value::Dict(pairs) => Some(pairs.as_slice()),
            _ => None,
        };
        let owner: Arc<dyn Owner> = match access {
            Value::Object(Instance::SQLiteFileInput(input)) => {
                let attempt = crate::execution::_sqlite::prepare(
                    &query._template,
                    input,
                    limits,
                    isolation,
                    values,
                    parameters,
                    supported,
                )
                .map_err(|refusal| RequestRejected::new(*refusal))?;
                Arc::new(attempt)
            }
            _ => {
                let inputs: Vec<_> = match access {
                    Value::Tuple(items) => items.iter().collect(),
                    one => vec![one],
                };
                let inputs: Vec<_> = (inputs.into_iter())
                    .filter_map(|item| match item {
                        Value::Object(Instance::DuckDBArrowInput(input)) => Some(input.clone()),
                        _ => None, // checked above: every item is one
                    })
                    .collect();
                Arc::new(
                    crate::execution::_duckdb::prepare(
                        &query._template,
                        &inputs,
                        limits,
                        isolation,
                        values,
                        parameters,
                        supported,
                    )
                    .map_err(|refusal| RequestRejected::new(*refusal))?,
                )
            }
        };
        return Ok(_handle(owner, route));
    }
    if _socket_host(access) {
        return Err(_refuse("PIE-R1002", "EXECUTION_ACCESS_PROFILE"));
    }
    // py 574-617: the private limits and access, then the route's attempt.
    let (Value::Object(Instance::ExecutionLimits(limits)), Template::Live(template)) =
        (limits, &query._template)
    else {
        unreachable!("limits checked above; a remote route's query holds a live template")
    };
    let (private_limits, overflow) = limits.private();
    let named = match parameters {
        Value::Dict(pairs) => Some(
            (pairs.iter())
                .map(|(k, v)| (crate::execution::_access::private_text(k), v.py_value()))
                .collect::<indexmap::IndexMap<_, _>>(),
        ),
        _ => None,
    };
    let values = match values {
        Value::Tuple(items) => Some(items.iter().map(Value::py_value).collect()),
        _ => None,
    };
    // Python hands `request_premise.schemas` on unchanged (D39-1): the owner's scope check
    // refuses a non-tuple, and a `verify_keys` that is not exactly a `bool`.
    let (schemas, verify_keys) = match premise {
        Value::Object(Instance::PostgresDeploymentPremise(premise)) => premise.private(),
        Value::Object(Instance::MySQLDeploymentPremise(premise)) => premise.private(),
        _ => unreachable!("checked above"),
    };
    let shared_limits = Arc::new(private_limits.clone());
    let isolation = isolation.text().unwrap_or_default();
    let refused = |error| crate::execution::_access::_overflowed(error, &private_limits, overflow);
    let driver = |class, message: &str| PlanRaised::new(class, message);
    let prepared = match (route, access) {
        ("postgres_rows" | "postgres_adbc", Value::Object(Instance::PostgresAccess(public))) => {
            let access = Arc::new(public.private());
            let owner = if route == "postgres_rows" {
                prepare_attempt(
                    template,
                    access,
                    route,
                    schemas,
                    verify_keys,
                    shared_limits,
                    isolation,
                    values,
                    named.as_ref(),
                    supported,
                )
                .map(RouteOwner::shared)
            } else {
                prepare_postgres_adbc_attempt(
                    template,
                    access,
                    schemas,
                    verify_keys,
                    shared_limits,
                    isolation,
                    values,
                    named.as_ref(),
                    supported,
                )
                .map(RouteOwner::shared)
            };
            owner.map_err(|error| match error {
                OwnerError::Raised(error) => refused(error),
                OwnerError::Driver(error) => driver(error.class, &error.message),
            })
        }
        (_, Value::Object(Instance::MySQLAccess(public))) => prepare_mysql_attempt(
            template,
            Arc::new(public.private()),
            schemas,
            verify_keys,
            shared_limits,
            isolation,
            values,
            named.as_ref(),
            supported,
        )
        .map(RouteOwner::shared)
        .map_err(|error| match error {
            MySQLError::Raised(error) => refused(error),
            MySQLError::Driver(error) => driver(error.class, &error.message),
        }),
        _ => unreachable!("checked above"),
    };
    match prepared {
        Ok(owner) => Ok(_handle(owner, route)),
        Err(error) => Err(RequestRejected::new(request_failure(
            &Raised::from(&error),
            true,
        ))),
    }
}

/// A `MySQLAccess` whose `str` host is outside the public access profile:
/// `host.startswith(("/", "@")) or "," in host`.
pub(crate) fn _socket_host(access: &Value) -> bool {
    let Value::Object(Instance::MySQLAccess(mysql)) = access else {
        return false;
    };
    let Value::Str(host) = &mysql.host else {
        return false;
    };
    host.code_points()
        .next()
        .is_some_and(|c| c == u32::from('/') || c == u32::from('@'))
        || host.code_points().any(|c| c == u32::from(','))
}
