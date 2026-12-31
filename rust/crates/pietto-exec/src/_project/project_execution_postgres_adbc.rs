//! Mirror of `pietto._project.project_execution_postgres_adbc` (`src/pietto/_project/project_execution_postgres_adbc.py`, 834 lines; Pietto 191f0eed).
//!
//! Private PostgreSQL ADBC execution with checked source and exclusive handles. As
//! `PostgresExecution`, the parts another thread touches (Python's `_gate` and what it guards,
//! the cancel event, the active statement's cancel handle, the control events the cancel appends)
//! live in `AdbcControl`, shared with the deadline timer; everything else belongs to the thread
//! that iterates the owner. Python's identity re-checks of owned attributes (`_connection is
//! _owned_connection`, `guards is _owned_guards`, ...) hold by construction: one private field each.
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

use std::cell::{Cell, RefCell, RefMut};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pietto_drivers::Value as Native;
use pietto_drivers::postgres_adbc::CancelHandle;
use pietto_drivers::postgres_adbc::{Connection, Database};
use pietto_emit::_project::project_premise_proof::{RelationFacts, RelationPremises};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_verification_scope::boundary;
use pietto_results::_project::project_arrow_interop::ManagedBatch;
use pietto_results::_project::project_arrow_result::Value;
use pietto_results::_project::project_result_output::source_read_columns;
use pietto_sql::sql::server_limits::outgrows_jit;
use pyvalue::PyStr;

pub use crate::_project::project_execution_postgres::{CancelSignal, Fact};

use crate::_project::project_check_execution::{CheckOwner, ROLLBACK_TO_SAVEPOINT, SAVEPOINT};
use crate::_project::project_execution::{
    CompiledExecution, CompiledOwner, ExecutionError, ExecutionFailure, ExecutionFailureBase,
    ExecutionOutcome, ExecutionRequest, RowSecurity, execution_arguments, request_state,
    results_raised, verify_compiled_owner, verify_execution_request, verify_mode,
};
use crate::_project::project_execution_binding_verification::{State, use_tag};
use crate::_project::project_execution_interrupt::watch;
use crate::_project::project_execution_postgres::{OwnerError, result_value, uuid4_hex};
use crate::_project::project_execution_postgres_adbc_context::{
    ADBCGuardContext, GuardSources, admit_sources, check_context, context_row, guard_context,
    native_context,
};
use crate::_project::project_execution_postgres_adbc_native::{
    CONTEXT_SQL, JIT_OFF_SQL, NativeReply, NativeStatement, connect, failure, read_control,
    read_stored,
};
use crate::_project::project_execution_reader::{
    AdbcColumnMeta, ExecutionPayloads, NativeMeta, decode_native_rows,
};
use crate::_project::project_execution_source::{
    AdmissionOwner, ConnectionIdentity, LiveConnection, RetainedSourceRequirement, SourceAdmissions,
};
use crate::_project::project_guard_context::GuardOwner;
use crate::_project::project_guard_runtime::{
    GuardRequest, GuardRun, GuardedExecutionRequest, verify_guarded_execution,
};
use crate::_project::project_postgres_source_assurance::{
    SourceQualification, hold_qualified, lock_sources, qualify_sources, reads_once, scans_once,
};
use crate::_project::project_premise_verification::{
    FailedPremise, PremiseOwner, postgres_facts, verify_premises,
};
use crate::_project::project_refinement_enumeration::{
    Enumeration, PageRequest, RefinedExecutionRequest, RefinementState, atom, attempt_clock,
    refinement_state, value_size, verify_refined_execution,
};
use crate::_project::project_refinement_rendering::UseOwnerValue;
use crate::py::PostgresAccessOrMySQLAccess as Access;

fn exec(code: &str) -> OwnerError {
    ExecutionError::new(code).into()
}

/// The attempt state Python guards with `_gate` or another thread reads.
#[derive(Debug)]
pub struct AdbcState {
    pub terminal: Option<&'static str>,
    pub closed: bool,
    pub finalizing: bool,
    pub retired: bool,
    pub source: &'static str,
    pub transaction: &'static str,
    pub cancel_sent: bool,
    pub cancel_observed: bool,
    pub deadline_expired: bool,
    pub cleanup_errors: Vec<ExecutionFailure>,
    pub control_events: Vec<(&'static str, Fact)>,
    /// `_active`: the purpose of the statement whose native handle exists while it executes,
    /// with the connection's cancel handle (`statement.native.cancel()`).
    active: Option<(&'static str, Arc<CancelHandle>)>,
    /// The owned connection's cancel handle, once it is registered.
    connection: Option<Arc<CancelHandle>>,
    /// A cancel waits in the driver ([`AdbcControl::send`]).
    sending: bool,
}

/// How long a cancel is waited for. The driver's own waits for the server without a limit.
const ANSWER: Duration = Duration::from_secs(2);

/// The control lane's face of an ADBC attempt: the deadline timer and a caller's `cancel()`.
#[derive(Debug)]
pub struct AdbcControl {
    state: Mutex<AdbcState>,
    cancel: AtomicBool,
}
impl AdbcControl {
    fn new() -> Self {
        Self {
            state: Mutex::new(AdbcState {
                terminal: None,
                closed: false,
                finalizing: false,
                retired: false,
                source: "NOT_STARTED",
                transaction: "NOT_STARTED",
                cancel_sent: false,
                cancel_observed: false,
                deadline_expired: false,
                cleanup_errors: Vec::new(),
                control_events: Vec::new(),
                active: None,
                connection: None,
                sending: false,
            }),
            cancel: AtomicBool::new(false),
        }
    }

    /// The state under the gate.
    pub fn lock(&self) -> MutexGuard<'_, AdbcState> {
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

    /// py: line 174
    pub fn _claim_terminal(&self, terminal: &'static str) -> bool {
        let mut s = self.lock();
        if s.terminal.is_some() || s.closed || s.finalizing {
            return false;
        }
        s.terminal = Some(terminal);
        true
    }

    /// py: line 636
    pub fn cancel(self: &Arc<Self>, deadline: bool) -> CancelSignal {
        let mut s = self.lock();
        if s.terminal.is_some() || s.closed || s.finalizing {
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
        let Some((purpose, handle)) = s.active.clone() else {
            return CancelSignal {
                requested: true,
                sent: false,
                observed: s.cancel_observed,
                late: s.closed,
            };
        };
        let observed = s.cancel_observed;
        self.send(s, handle, Some(purpose));
        CancelSignal {
            requested: true,
            sent: self.lock().cancel_sent,
            observed,
            late: false,
        }
    }

    /// The driver's cancel, which waits until the server answers it or its own connection ends:
    /// on a thread of its own, so that neither the caller nor the gate waits with it. Pinned adbc.h
    /// explicitly permits it beside the attempt's statement. [`PostgresADBCExecution::_finish`]
    /// sends and closes nothing before it has returned, so it reaches no statement of the
    /// attempt's own end. `purpose` is None for a repeated one, whose result nobody records.
    fn send(
        self: &Arc<Self>,
        mut s: MutexGuard<'_, AdbcState>,
        handle: Arc<CancelHandle>,
        purpose: Option<&'static str>,
    ) {
        s.sending = true;
        drop(s);
        let (control, (returned, wait)) = (Arc::clone(self), mpsc::channel::<()>());
        let sent = std::thread::Builder::new()
            .name("pietto-adbc-cancel".to_owned())
            .spawn(move || {
                let sent = handle.cancel();
                let sent = sent.map_err(super::project_execution_postgres_adbc_native::adbc_error);
                control.sent(sent, purpose);
                // Past ANSWER nobody waits for it, and the thread that repeats a cancel may have
                // ended: the server can have got nothing.
                if returned.send(()).is_err() {
                    control.cancel_again();
                }
            });
        match sent {
            Ok(_) => drop(wait.recv_timeout(ANSWER)),
            Err(_) => {
                let error = Raised::new("RuntimeError", "can't start new thread");
                self.sent(Err(error.into()), purpose);
            }
        }
    }

    /// The driver's cancel has returned.
    fn sent(&self, sent: Result<(), OwnerError>, purpose: Option<&'static str>) {
        let mut s = self.lock();
        s.sending = false;
        let Some(purpose) = purpose else { return };
        match sent {
            Ok(()) => {
                s.cancel_sent = true;
                (s.control_events).push(("native_cancel_returned", Fact::Str(purpose.to_owned())));
            }
            Err(error) => s.cleanup_errors.push(failure(&error, "cancel")),
        }
    }

    /// The cancel once more, while the attempt still waits for a statement: never after its end has
    /// begun, which can give up waiting for a cancel and be tried again.
    fn cancel_again(self: &Arc<Self>) {
        let s = self.lock();
        let waits = !s.retired && !s.sending;
        if let Some((_, handle)) = s.active.clone().filter(|_| waits) {
            self.send(s, handle, None);
        }
    }
}

/// The deadline timer (`threading.Timer(seconds, self._deadline)`).
#[derive(Debug)]
struct Timer {
    stop: Option<mpsc::Sender<()>>,
    handle: JoinHandle<()>,
    /// Disconnects when the thread ends (see [`PostgresADBCExecution::take_timer`]).
    ended: Option<mpsc::Receiver<()>>,
}

/// The source of `PostgresADBCExecution::id`.
static OWNERS: AtomicU64 = AtomicU64::new(1);

/// py: `_project/project_execution_postgres_adbc.py:61`
pub struct PostgresADBCExecution {
    pub guarded_request: Option<Arc<GuardedExecutionRequest>>,
    pub refined_request: Option<Arc<RefinedExecutionRequest>>,
    _refined_state: Option<RefinementState>,
    pub request: Arc<ExecutionRequest>,
    _captured: State,
    pub requirements: Vec<Arc<RetainedSourceRequirement>>,
    pub attempt: String,
    id: u64,
    pub(crate) _database: Option<Database>,
    _connection: RefCell<Option<Connection>>,
    /// The owned connection's Python identity.
    identity: Option<ConnectionIdentity>,
    /// Python's `_manager is not None`: the connection was registered.
    _manager: bool,
    pub(crate) _statement: Option<NativeStatement>,
    _started: Option<Instant>,
    _submitted: bool,
    pub(crate) _unsafe_protocol: Cell<bool>,
    /// Python's `_copy_checkpoint`: the submission whose COPY just completed.
    _copy_checkpoint: bool,
    /// `(before, after)` transaction status around the first refresh after a COPY.
    pub _copy_status: Option<(&'static str, &'static str)>,
    _delivery: &'static str,
    _cleanup: &'static str,
    _primary: Option<ExecutionFailure>,
    failed_premise: Option<FailedPremise>,
    control: Arc<AdbcControl>,
    _timer: Option<Timer>,
    pub context: Option<Vec<Native>>,
    pub(crate) _initial_context: Option<Vec<Native>>,
    pub(crate) _context_native: Option<Arc<NativeReply>>,
    pub session_id: Option<i64>,
    pub environment: Option<Vec<PyValue>>,
    pub(crate) _qualification: Option<Arc<SourceQualification>>,
    pub source_admissions: Option<Arc<SourceAdmissions>>,
    pub(crate) _guard_context: Option<Arc<ADBCGuardContext>>,
    pub(crate) _guard_transaction: Option<Arc<crate::py::Object>>,
    pub(crate) _guard_sources: Option<GuardSources>,
    pub guards: Option<Arc<GuardRun>>,
    pub enumeration: Option<Arc<Enumeration>>,
    pub last_page: Option<Arc<PageRequest>>,
    _payloads: Option<ExecutionPayloads>,
    _public_metadata: Option<Vec<NativeMeta>>,
    pub actual_metadata: Option<Vec<AdbcColumnMeta>>,
    _internal_bytes: Cell<i64>,
    pub(crate) _guard_bytes: AtomicI64,
}
pyvalue::identity_eq!(PostgresADBCExecution);

/// `tuple(map(atom, a)) == tuple(map(atom, b))` (an unconvertible value raises).
fn atoms_equal(a: &[PyValue], b: &[PyValue]) -> Result<bool, OwnerError> {
    if a.len() != b.len() {
        return Ok(false);
    }
    for (x, y) in a.iter().zip(b) {
        if atom(x)? != atom(y)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A fetched row as the results layer's values.
fn result_row(row: &[Native]) -> Vec<Value> {
    row.iter().cloned().map(result_value).collect()
}

/// The route's native description of a statement's schema.
fn native_meta(schema: &[AdbcColumnMeta]) -> Vec<NativeMeta> {
    schema.iter().cloned().map(NativeMeta::Adbc).collect()
}

impl PostgresADBCExecution {
    /// py: line 62
    /// Python's `type(request)` refusal is the parameter's type here.
    ///
    /// # Errors
    /// `refinement_state`'s, `EXECUTION_TARGET`.
    pub fn new(request: CompiledExecution) -> Result<Self, OwnerError> {
        let (base, guarded_request, mut refined_request) = match request {
            CompiledExecution::Plain(r) => (r, None, None),
            CompiledExecution::Guarded(g) => (g.execution.clone(), Some(g), None),
            CompiledExecution::Refined(r) => (r.execution.clone(), None, Some(r)),
        };
        if let Some(guarded) = &guarded_request
            && let Some(refinement) = &guarded.program.refinement
        {
            refined_request = Some(Arc::new(RefinedExecutionRequest {
                execution: guarded.execution.clone(),
                refinement: refinement.clone(),
                live_r2: guarded.live_r2.clone(),
                clock: None,
                proven: Default::default(),
            }));
        }
        if !matches!(base.access, Access::PostgresAccess(_))
            || base.route != "postgres_adbc"
            || base.output.is_none()
        {
            return Err(exec("EXECUTION_TARGET"));
        }
        let _refined_state = match &refined_request {
            Some(refined) => Some(refinement_state(&refined.refinement)?),
            None => None,
        };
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
            requirements,
            attempt: uuid4_hex(),
            id: OWNERS.fetch_add(1, Ordering::Relaxed),
            _database: None,
            _connection: RefCell::new(None),
            identity: None,
            _manager: false,
            _statement: None,
            _started: None,
            _submitted: false,
            _unsafe_protocol: Cell::new(false),
            _copy_checkpoint: false,
            _copy_status: None,
            _delivery: "NOT_STARTED",
            _cleanup: "NOT_STARTED",
            _primary: None,
            failed_premise: None,
            control: Arc::new(AdbcControl::new()),
            _timer: None,
            context: None,
            _initial_context: None,
            _context_native: None,
            session_id: None,
            environment: None,
            _qualification: None,
            source_admissions: None,
            _guard_context: None,
            _guard_transaction: None,
            _guard_sources: None,
            guards: None,
            enumeration: None,
            last_page: None,
            _payloads: None,
            _public_metadata: None,
            actual_metadata: None,
            _internal_bytes: Cell::new(0),
            _guard_bytes: AtomicI64::new(0),
        })
    }

    /// The owner's identity (Python's `is` of the owner object).
    #[must_use]
    pub fn id(&self) -> u64 {
        self.id
    }

    /// `_qualification`.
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
    pub fn control(&self) -> Arc<AdbcControl> {
        self.control.clone()
    }

    /// `control_events`.
    #[must_use]
    pub fn control_events(&self) -> Vec<(&'static str, Fact)> {
        self.control.lock().control_events.clone()
    }

    /// `control_events.append(...)`.
    pub(crate) fn event(&self, name: &'static str, fact: Fact) {
        self.control.lock().control_events.push((name, fact));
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

    fn set_transaction(&self, transaction: &'static str) {
        self.control.lock().transaction = transaction;
    }

    fn set_source(&self, source: &'static str) {
        self.control.lock().source = source;
    }

    /// `owner._finalizing = value`, returning the old value.
    pub(crate) fn set_finalizing(&self, value: bool) -> bool {
        std::mem::replace(&mut self.control.lock().finalizing, value)
    }

    /// `with o._gate: o._active = statement` for the statement now holding a native handle.
    pub(crate) fn activate(&self, purpose: &'static str) {
        let mut s = self.control.lock();
        s.active = s.connection.clone().map(|handle| (purpose, handle));
    }

    /// `with o._gate: if o._active is statement: o._active = None` (one statement is active at
    /// a time).
    pub(crate) fn deactivate(&self) {
        self.control.lock().active = None;
    }

    /// `_cleanup_errors.append(failure)`.
    fn cleanup_error(&self, failure: ExecutionFailure) {
        self.control.lock().cleanup_errors.push(failure);
    }

    /// Registers the owned connection (`owner._connection = owner._owned_connection = ...`).
    pub(crate) fn register_connection(&mut self, connection: Connection) {
        let handle = connection.cancel_handle();
        self.identity = Some(ConnectionIdentity::fresh());
        self.control.lock().connection = Some(handle);
        *self._connection.borrow_mut() = Some(connection);
        self._manager = true;
    }

    /// The owned connection's identity (None before it is registered).
    #[must_use]
    pub fn identity(&self) -> Option<&ConnectionIdentity> {
        self.identity.as_ref()
    }

    /// `connection.get_option("adbc.postgresql.transaction_status")` (None without one).
    pub(crate) fn transaction_status(&self) -> Option<&'static str> {
        // shortcut: Python raises the driver's error if the option read fails; the driver reads
        // PQtransactionStatus, which cannot fail, so this reads as "unknown" instead.
        (self._connection.borrow_mut().as_mut())
            .map(|c| c.transaction_status().unwrap_or("unknown"))
    }

    /// The open connection, or `POSTGRES_ADBC_CONNECTION_IDENTITY`.
    pub(crate) fn connection_mut(&self) -> Result<RefMut<'_, Connection>, OwnerError> {
        RefMut::filter_map(self._connection.borrow_mut(), Option::as_mut)
            .map_err(|_| exec("POSTGRES_ADBC_CONNECTION_IDENTITY"))
    }

    /// py: line 163
    ///
    /// # Errors
    /// `EXECUTION_DEADLINE` (the terminal claimed as DEADLINE).
    pub fn _remaining(&self) -> Result<f64, Raised> {
        let seconds = self.request.limits.seconds;
        let Some(started) = self._started else {
            return Ok(seconds);
        };
        let value = seconds - started.elapsed().as_secs_f64();
        if value <= 0.0 {
            if self._claim_terminal("DEADLINE") {
                self.control.lock().deadline_expired = true;
            }
            return Err(ExecutionError::new("EXECUTION_DEADLINE").into());
        }
        Ok(value)
    }

    /// py: line 174
    pub fn _claim_terminal(&self, terminal: &'static str) -> bool {
        self.control._claim_terminal(terminal)
    }

    /// py: line 181
    ///
    /// # Errors
    /// `EXECUTION_RETIRED`, `EXECUTION_CANCELED`, `_remaining`'s.
    pub fn _checkpoint(&self) -> Result<(), OwnerError> {
        let (finalizing, retired) = {
            let s = self.control.lock();
            (s.finalizing, s.retired)
        };
        if finalizing {
            return Ok(());
        }
        if retired {
            return Err(exec("EXECUTION_RETIRED"));
        }
        if self.control.is_set() {
            return Err(exec("EXECUTION_CANCELED"));
        }
        self._remaining()?;
        Ok(())
    }

    /// py: line 190
    /// `completed_copy`: the submission whose COPY just completed is the one checked.
    ///
    /// # Errors
    /// `POSTGRES_ADBC_CONNECTION_IDENTITY`, `POSTGRES_ADBC_TRANSACTION_STATUS`.
    pub fn _check_connection(&self, completed_copy: bool) -> Result<&'static str, OwnerError> {
        let (Some(status), Some(_)) = (self.transaction_status(), &self._database) else {
            return Err(exec("POSTGRES_ADBC_CONNECTION_IDENTITY"));
        };
        if self.closed() {
            return Err(exec("POSTGRES_ADBC_CONNECTION_IDENTITY"));
        }
        let allowed_active = completed_copy
            && self._statement.as_ref().is_some_and(|s| {
                s.copy && s.terminal == Some("NORMAL") && !s.reader && s.reader_close == "RETURNED"
            })
            && self.control.lock().active.is_none();
        if status != "intrans" && !(status == "active" && allowed_active) {
            return Err(exec("POSTGRES_ADBC_TRANSACTION_STATUS"));
        }
        Ok(status)
    }

    /// py: line 218
    ///
    /// # Errors
    /// `value_size`'s carrier errors, `EXECUTION_RESOURCE_LIMIT`, `_checkpoint`'s.
    pub fn _charge_internal(&self, rows: &[Vec<Native>], buffers: i64) -> Result<(), OwnerError> {
        let limit = self.request.limits.max_bytes;
        let mut amount = 0;
        for row in rows {
            for v in row {
                // No per-value ceiling: a value longer than the whole budget is this budget's
                // `EXECUTION_RESOURCE_LIMIT` (PIE-R3004) below, not R2's `REFINEMENT_RESOURCE_LIMIT`.
                amount += value_size(&result_value(v.clone()))? + 8;
            }
        }
        let internal = self._internal_bytes.get() + amount.max(buffers);
        self._internal_bytes.set(internal);
        if internal + self._guard_bytes.load(Ordering::SeqCst) > limit {
            return Err(exec("EXECUTION_RESOURCE_LIMIT"));
        }
        self._checkpoint()
    }

    /// py: line 228
    ///
    /// # Errors
    /// `POSTGRES_SOURCE_CATALOG_ARGUMENT`, `read_control`'s.
    pub fn _catalog_read(
        &self,
        sql: &str,
        arguments: &[PyValue],
    ) -> Result<(Vec<AdbcColumnMeta>, Vec<Vec<Native>>, Arc<NativeReply>), OwnerError> {
        let tags: Vec<&str> = (arguments.iter())
            .map(|v| {
                if matches!(v, PyValue::Int(_)) {
                    "Int"
                } else {
                    "Text"
                }
            })
            .collect();
        // Arguments originate solely in the fixed catalog protocol (OID/names).
        if (arguments.iter()).any(|v| !matches!(v, PyValue::Int(_) | PyValue::Str(_))) {
            return Err(exec("POSTGRES_SOURCE_CATALOG_ARGUMENT"));
        }
        read_control(self, sql, arguments, &tags, 1024, false)
    }

    /// py: line 235
    ///
    /// # Errors
    /// `_checkpoint`'s, `_check_connection`'s, `POSTGRES_ADBC_ACTIVE_READER`,
    /// `native_context`'s, `POSTGRES_ADBC_TRANSACTION_CHANGED`.
    pub fn _refresh(&mut self) -> Result<(), OwnerError> {
        self._checkpoint()?;
        let pending = std::mem::take(&mut self._copy_checkpoint);
        let before = self._check_connection(pending)?;
        if self.control.lock().active.is_some() {
            return Err(exec("POSTGRES_ADBC_ACTIVE_READER"));
        }
        // PG's COPY reader has already checked CommandComplete, and the pinned driver drains
        // the remaining results when that stream ends. This fixed non-COPY context command
        // rereads the context; it never runs with a live Arrow stream or on an error/partial
        // terminal.
        let (current, reply) = native_context(self)?;
        if Some(&current) != self.context.as_ref() {
            return Err(exec("POSTGRES_ADBC_TRANSACTION_CHANGED"));
        }
        let after = self._check_connection(false)?;
        if pending {
            self._copy_status = Some((before, after));
        }
        self._context_native = Some(reply);
        self._checkpoint()
    }

    /// py: line 255
    ///
    /// # Errors
    /// `verify_compiled_owner`'s, `EXECUTION_REQUEST_CHANGED`, the request verifications',
    /// `REFINEMENT_REQUEST_CHANGED`, `_checkpoint`'s, `_refresh`'s, the qualification's, the
    /// admissions', the guards'.
    pub fn _verify(&mut self) -> Result<(), OwnerError> {
        verify_compiled_owner(self)?;
        if request_state(&self.request) != self._captured {
            return Err(exec("EXECUTION_REQUEST_CHANGED"));
        }
        match &self.guarded_request {
            None => verify_execution_request(&self.request)?,
            Some(guarded) => verify_guarded_execution(&GuardRequest::Guarded(guarded.clone()))?,
        }
        if let Some(refined) = &self.refined_request {
            verify_refined_execution(refined, self.guarded_request.as_ref())?;
            if Some(refinement_state(&refined.refinement)?) != self._refined_state {
                return Err(exec("REFINEMENT_REQUEST_CHANGED"));
            }
        }
        self._checkpoint()?;
        if self.transaction() == "OPEN" {
            self._refresh()?;
            let Some(qualification) = self._qualification.clone() else {
                return Err(Raised::new(
                    "AttributeError",
                    "'NoneType' object has no attribute 'verify'",
                )
                .into());
            };
            qualification.verify(self)?;
        }
        if let Some(admissions) = &self.source_admissions {
            let reads = source_read_columns(self.request.output.as_ref().expect("checked"))
                .map_err(results_raised)?;
            let read: Vec<Vec<String>> = (self.requirements.iter())
                .map(|r| reads[r.source.position as usize].clone())
                .collect();
            admissions.verify_live(self.admission_connection(), &self.requirements, &read)?;
        }
        if let Some(guards) = &self.guards {
            guards.verify(self)?;
        }
        self._checkpoint()
    }

    /// The connection an admission vector or enumeration verifies against: this owner's own
    /// (Python passes `owner._connection`; an ADBC admission verifies against its owner).
    pub(crate) fn admission_connection(&self) -> Option<LiveConnection<'_>> {
        Some(LiveConnection::Owner(self))
    }

    /// py: line 303
    ///
    /// # Errors
    /// `EXECUTION_REUSE`, then (the attempt finished first) `_verify`'s, the timer's,
    /// `connect`'s, the control reads', `native_context`'s, the qualification's, the
    /// admissions', the guards', the enumeration's.
    pub fn open(&mut self) -> Result<(), OwnerError> {
        boundary(|| {
            if self._started.is_some() || self.closed() {
                return Err(exec("EXECUTION_REUSE"));
            }
            self._started = Some(Instant::now());
            let opened = self._open();
            #[cfg(feature = "fault-seam")]
            let opened = opened.and_then(|()| seam::point("opened", "", self));
            match opened {
                Ok(()) => Ok(()),
                Err(error) => {
                    self._failed(&error, "admission");
                    Err(error)
                }
            }
        })
    }

    fn _open(&mut self) -> Result<(), OwnerError> {
        self._verify()?;
        let name = "pietto-adbc-deadline-".to_owned() + &self.attempt;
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
                    |_| control.cancel_again(),
                );
            })
            .map_err(|_| Raised::new("RuntimeError", "can't start new thread"))?;
        self._timer = Some(Timer {
            stop: Some(stop),
            handle,
            ended: Some(ended),
        });
        self.event("thread_registered", Fact::Str(name));
        connect(self)?;
        let strength = if self.request.isolation == "stable" {
            "REPEATABLE READ"
        } else {
            "SERIALIZABLE"
        };
        self.set_transaction("UNKNOWN");
        let begin = format!("BEGIN ISOLATION LEVEL {strength} READ ONLY");
        read_control(self, &begin, &[], &[], 0, false)?;
        self.set_transaction("OPEN");
        let locked = lock_sources(self, &begin)?;
        let (context, native) = context_row(self)?;
        self._context_native = Some(native);
        // Before its check: the end of a refused attempt rolls back the transaction that it names.
        self._initial_context = Some(context.clone());
        check_context(self, &context)?;
        self.session_id = match &context[6] {
            Native::Int(n) => crate::_project::project_execution_postgres::int(n),
            _ => None,
        };
        self.environment = Some(vec![
            PyValue::Str(PyStr::from(release(&self.request).as_str())),
            crate::_project::project_execution_postgres_adbc_native::py_value(&context[8]),
            PyValue::Bool(true),
            PyValue::Str(PyStr::from("UTF8")),
        ]);
        self.context = Some(context);
        let qualification = qualify_sources(self)?;
        if !locked || qualification.reads_past_locks() {
            hold_qualified(self, &qualification)?;
        }
        if !self.requirements.is_empty() {
            let requirements = self.requirements.clone();
            self.source_admissions = Some(admit_sources(self, &requirements)?);
        }
        if let Some(guarded) = self.guarded_request.clone() {
            let context = guard_context(self)?;
            let separate = context.program.refinement.is_some();
            let face: Arc<dyn crate::_project::project_guard_context::GuardContextFace> = context;
            let run = GuardRun::new(GuardRequest::Guarded(guarded), face, self)?;
            self.guards = Some(Arc::new(run));
            if separate {
                self._fulfill_guards()?;
            }
        }
        if let Some(refined) = self.refined_request.clone() {
            let Some(admissions) = self.source_admissions.clone() else {
                return Err(exec("REFINEMENT_ENUMERATION"));
            };
            let clock = self._statement_clock()?;
            let owner = self.guards.is_some().then_some(self as &dyn GuardOwner);
            let enumeration = Enumeration::new(
                refined.refinement.clone(),
                admissions,
                self.request.limits.clone(),
                self.guards.clone(),
                clock,
                owner,
                self.admission_connection(),
            )?;
            self.enumeration = Some(Arc::new(enumeration));
        }
        self._verify()?;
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

    /// py: line 363
    /// The R2 attempt's statement time, at most one control read.
    ///
    /// # Errors
    /// `attempt_clock`'s, `read_control`'s.
    pub fn _statement_clock(&self) -> Result<Option<String>, OwnerError> {
        let Some(refined) = &self.refined_request else {
            return Err(exec("REFINEMENT_ENUMERATION"));
        };
        attempt_clock(refined, |sql| {
            let (_, rows, _) = read_control(self, sql, &[], &[], 1, false)?;
            Ok::<_, OwnerError>(rows.iter().map(|r| result_row(r)).collect())
        })
    }

    /// py: line 369
    /// The statement, its arguments and their tags the submission of `purpose` must send.
    ///
    /// # Errors
    /// `REFINEMENT_REQUEST_CHANGED`, `POSTGRES_ADBC_PARAMETER_TYPES`, `execution_arguments`',
    /// `KeyError` for an occurrence without a tag, `AttributeError` for a missing page or guard
    /// statement.
    pub fn _parameters(
        &self,
        purpose: &str,
    ) -> Result<(Vec<u8>, Vec<PyValue>, Vec<String>), OwnerError> {
        let attribute = |name: &str| {
            OwnerError::from(Raised::new(
                "AttributeError",
                &format!("'NoneType' object has no attribute '{name}'"),
            ))
        };
        let mut kinds: Vec<(i64, String)> = Vec::new();
        let (sql, arguments) = if purpose == "page" {
            let Some(refined) = &self.refined_request else {
                return Err(exec("REFINEMENT_REQUEST_CHANGED"));
            };
            let page = self.last_page.as_ref().ok_or_else(|| attribute("native"))?;
            let native = &page.native;
            let unit = (refined.refinement.units.last())
                .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
            let coordinates: Vec<_> = (unit.order_coordinates.iter())
                .chain(&unit.coordinates)
                .collect();
            for r#use in &native.uses {
                let tag = match r#use.domain.as_str() {
                    "original" => {
                        use_tag(r#use.original.as_ref().ok_or_else(|| attribute("slot"))?)
                            .to_owned()
                    }
                    "page" => {
                        let owner = match r#use.owner {
                            UseOwnerValue::Index(i) => Some(i),
                            _ => None,
                        };
                        match owner {
                            _ if page.frontier.is_none() => "Int".to_owned(),
                            Some(i) if i == coordinates.len() as i64 => "Int".to_owned(),
                            Some(i) => (coordinates.get(i as usize))
                                .ok_or_else(|| {
                                    Raised::new("IndexError", "list index out of range")
                                })?
                                .tag
                                .clone(),
                            None => {
                                return Err(Raised::new(
                                    "TypeError",
                                    "list indices must be integers or slices",
                                )
                                .into());
                            }
                        }
                    }
                    // Canonical Timestamp text that the page's CAST reads.
                    "clock" => "Timestamp".to_owned(),
                    _ => return Err(exec("POSTGRES_ADBC_PARAMETER_TYPES")),
                };
                kinds.push((r#use.index, tag));
            }
            (native.sql.clone(), native.arguments.clone())
        } else if let Some(guards) = &self.guards {
            let native = guards.native().ok_or_else(|| attribute("uses"))?;
            for r#use in &native.uses {
                let tag = match r#use.domain.as_str() {
                    "original" => {
                        use_tag(r#use.original.as_ref().ok_or_else(|| attribute("slot"))?)
                            .to_owned()
                    }
                    "guard" => "Int".to_owned(),
                    _ => return Err(exec("POSTGRES_ADBC_PARAMETER_TYPES")),
                };
                kinds.push((r#use.index, tag));
            }
            (native.sql.clone(), native.arguments.clone())
        } else {
            let fields = self.request.artifact.fields();
            let arguments = execution_arguments(&self.request)?;
            // A bind-safe slot or a header parameter owns each occurrence.
            for u in fields.parameter_uses() {
                kinds.push((u.server_index, use_tag(u).to_owned()));
            }
            (fields.rendered().sql.clone(), arguments)
        };
        // Python's dict: a later occurrence of an index wins.
        let tag = |i: i64| {
            (kinds.iter().rev())
                .find(|(k, _)| *k == i)
                .map(|(_, t)| t.clone())
                .ok_or_else(|| OwnerError::from(Raised::new("KeyError", &i.to_string())))
        };
        let tags = (1..=arguments.len() as i64)
            .map(tag)
            .collect::<Result<_, _>>()?;
        Ok((sql, arguments, tags))
    }

    /// py: line 420
    /// `current`: the statement is the owner's `_statement`.
    ///
    /// # Errors
    /// `POSTGRES_ADBC_STATEMENT_OWNER`, the page's or guard statement's verification,
    /// `_parameters`', `POSTGRES_ADBC_SUBMISSION_CORRESPONDENCE`, `_checkpoint`'s.
    pub fn _verify_submission(
        &self,
        statement: &NativeStatement,
        current: bool,
    ) -> Result<(), OwnerError> {
        if !current {
            return Err(exec("POSTGRES_ADBC_STATEMENT_OWNER"));
        }
        if statement.purpose == "page" {
            let (Some(enumeration), Some(page)) = (&self.enumeration, &self.last_page) else {
                return Err(Raised::new(
                    "AttributeError",
                    "'NoneType' object has no attribute '_verify_page'",
                )
                .into());
            };
            let owner = self.guards.is_some().then_some(self as &dyn GuardOwner);
            enumeration._verify_page(page, owner, self.admission_connection())?;
        } else if let Some(guards) = &self.guards {
            let native = guards.native().ok_or_else(|| {
                Raised::new(
                    "AttributeError",
                    "'NoneType' object has no attribute 'statement'",
                )
            })?;
            crate::_project::project_guard_verification::verify_native_guard(&native)?;
        }
        let (sql, arguments, tags) = self._parameters(statement.purpose)?;
        if statement.sql != sql
            || !atoms_equal(&statement.arguments, &arguments)?
            || statement.tags != tags
        {
            return Err(exec("POSTGRES_ADBC_SUBMISSION_CORRESPONDENCE"));
        }
        self._checkpoint()
    }

    /// py: line 438
    ///
    /// # Errors
    /// `_verify`'s, `_remaining`'s, the control reads', `POSTGRES_ADBC_NATIVE_CONTEXT`,
    /// `_parameters`', the statement's, `_refresh`'s.
    pub fn _submit(
        &mut self,
        purpose: &'static str,
        maximum: i64,
    ) -> Result<Vec<AdbcColumnMeta>, OwnerError> {
        self._verify()?;
        let ms = (self._remaining()? * 1000.0).ceil().clamp(1.0, 10000.0) as i64;
        read_control(
            self,
            "SELECT pg_catalog.set_config('statement_timeout',$1,true)",
            &[PyValue::Str(PyStr::from(ms.to_string().as_str()))],
            &["Text"],
            1,
            false,
        )?;
        let (sql, arguments, tags) = self._parameters(purpose)?;
        if purpose == "page" || outgrows_jit(&sql) {
            // The setting lasts until the transaction ends; it is read back before the statement
            // is submitted, never assumed.
            let (_, rows, _) = read_control(self, JIT_OFF_SQL, &[], &[], 1, false)?;
            if rows != [vec![Native::Str(PyStr::from("off"))]] {
                return Err(exec("POSTGRES_ADBC_NATIVE_CONTEXT"));
            }
        }
        let mut statement = NativeStatement::new(&sql, arguments, tags, purpose, true);
        self.set_source("EXECUTING");
        let metadata = statement.execute(self, maximum, true);
        self._statement = Some(statement);
        let metadata = metadata?;
        self._copy_checkpoint = true;
        self.set_source("READING");
        self._submitted = true;
        self.actual_metadata = Some(metadata.clone());
        self._refresh()?;
        Ok(metadata)
    }

    /// The owner's submission statement (`POSTGRES_ADBC_STATEMENT_OWNER` without one).
    fn statement(&mut self) -> Result<&mut NativeStatement, OwnerError> {
        self._statement
            .as_mut()
            .ok_or_else(|| exec("POSTGRES_ADBC_STATEMENT_OWNER"))
    }

    /// `statement.fetch(count)` on the submission, each value as `Batch::stored_row` gives it:
    /// the check of the result names the column of a date that Python's type does not hold.
    fn fetch(&mut self, count: usize) -> Result<Vec<Vec<Native>>, OwnerError> {
        let mut statement = self
            ._statement
            .take()
            .ok_or_else(|| exec("POSTGRES_ADBC_STATEMENT_OWNER"))?;
        let rows = statement.fetch_stored(self, count);
        self._statement = Some(statement);
        rows
    }

    /// `self._statement.close(); self._statement = None`.
    fn close_statement(&mut self) {
        if let Some(mut statement) = self._statement.take() {
            statement.close(self);
        }
    }

    /// py: line 464
    ///
    /// # Errors
    /// The guards', `_submit`'s, `GUARD_NATIVE_TERMINAL`, `_charge_internal`'s.
    pub fn _fulfill_guards(&mut self) -> Result<(), OwnerError> {
        let Some(guards) = self.guards.clone() else {
            return Err(Raised::new(
                "AttributeError",
                "'NoneType' object has no attribute 'states'",
            )
            .into());
        };
        if guards.states().iter().all(|s| *s == "STATIC") {
            guards.require_fulfilled(self, None)?;
            return Ok(());
        }
        guards.prepare_submission(self)?;
        let metadata = self._submit("guard", 1)?;
        let rows = self.fetch(2)?;
        let (exhausted, bytes) = {
            let statement = self.statement()?;
            (statement.exhausted(), statement.bytes)
        };
        if !exhausted {
            return Err(exec("GUARD_NATIVE_TERMINAL"));
        }
        self._charge_internal(&rows, bytes)?;
        let rows: Vec<Vec<Value>> = rows.iter().map(|r| result_row(r)).collect();
        guards.accept_guard_result(self, &native_meta(&metadata), &rows, "NORMAL")?;
        self.close_statement();
        self._submitted = false;
        Ok(())
    }

    /// py: line 479
    pub fn __enter__(&mut self) -> Result<(), OwnerError> {
        self.open()
    }

    /// py: line 486
    /// The next owned, checked batch; `Ok(None)` is `StopIteration`.
    ///
    /// # Errors
    /// `EXECUTION_RETIRED`, `open`'s, then (the attempt finished first) `_verify`'s, the
    /// page's, `_submit`'s, the guards', `GUARD_SUBMISSION_MISSING`, `GUARD_STATUS_ARITY`,
    /// `decode_native_rows`', the payloads', `_check_total`'s,
    /// `POSTGRES_ADBC_READER_TERMINAL`, `EXECUTION_CANCELED`, `EXECUTION_FINALIZATION`.
    pub fn __next__(&mut self) -> Result<Option<ManagedBatch>, OwnerError> {
        boundary(|| {
            if self.closed() {
                return Ok(None);
            }
            if self.control.lock().retired {
                return Err(exec("EXECUTION_RETIRED"));
            }
            if self._started.is_none() {
                self.open()?;
            }
            let mut batch = None;
            match self._next(&mut batch) {
                Ok(result) => Ok(result),
                Err(error) => {
                    if let Some(mut batch) = batch {
                        batch.close();
                    }
                    self._failed(&error, "query");
                    Err(error)
                }
            }
        })
    }

    fn _next(
        &mut self,
        batch: &mut Option<ManagedBatch>,
    ) -> Result<Option<ManagedBatch>, OwnerError> {
        // The call that returned the batch before ended with this check, and sent nothing since.
        if self._statement.is_none() {
            self._verify()?;
        } else {
            self._checkpoint()?;
        }
        if self.enumeration.is_some() {
            return self._next_page();
        }
        let output = self.request.output.clone().expect("checked");
        if self._statement.is_none() {
            let guards = self.guards.clone();
            let native = match &guards {
                Some(guards) => Some(guards.prepare_submission(self)?),
                None => None,
            };
            let combined = native
                .as_ref()
                .is_some_and(|n| n.statement.kind == "combined");
            let maximum = self.request.limits.max_rows + i64::from(combined);
            let mut metadata = native_meta(&self._submit("query", maximum)?);
            if let Some(guards) = &guards {
                if native.is_none() {
                    return Err(exec("GUARD_SUBMISSION_MISSING"));
                }
                let mut header = None;
                if combined {
                    let row = self.fetch(1)?;
                    let [row] = &row[..] else {
                        return Err(exec("GUARD_STATUS_ARITY"));
                    };
                    header = Some(result_row(row));
                }
                metadata = guards.accept_header(self, &metadata, header.as_deref())?;
            }
            let (producer, _) = decode_native_rows(&output, "postgres_adbc", Some(&metadata), &[])?;
            self._public_metadata = Some(metadata);
            self._payloads = Some(ExecutionPayloads::new(
                &self.request,
                Some(&[]),
                Some(producer),
            )?);
        }
        let size = usize::try_from(self.request.limits.batch_rows).unwrap_or(0);
        let rows = self.fetch(size)?;
        let mut rows: Vec<Vec<Value>> = rows.iter().map(|r| result_row(r)).collect();
        if let Some(guards) = self.guards.clone() {
            rows = guards.public_rows(self, rows)?;
        }
        if !rows.is_empty() {
            let (_, decoded) = decode_native_rows(
                &output,
                "postgres_adbc",
                self._public_metadata.as_deref(),
                &rows,
            )?;
            let decoded: Vec<Value> = decoded.into_iter().map(Value::Tuple).collect();
            let Some(payloads) = self._payloads.as_mut() else {
                return Err(exec("EXECUTION_METADATA"));
            };
            *batch = Some(payloads.accept(&decoded)?);
            self._verify()?;
            self._check_total(0, false)?;
            return Ok(batch.take());
        }
        if !self.statement()?.exhausted() {
            return Err(exec("POSTGRES_ADBC_READER_TERMINAL"));
        }
        self.complete()
    }

    /// The end of a delivery: terminal COMPLETE, source EOF, COMMIT; `EXECUTION_FINALIZATION`
    /// when anything failed on the way, but `EXECUTION_RESOURCE_LIMIT` when the context read
    /// before COMMIT crossed `max_bytes`, as any read past it does.
    fn complete(&mut self) -> Result<Option<ManagedBatch>, OwnerError> {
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
            return Err(exec("EXECUTION_FINALIZATION"));
        }
        Ok(None)
    }

    /// py: line 557
    /// `statement`: the bytes are the owner's `_statement`'s own (Python's `current is
    /// statement`), so they are not counted twice.
    ///
    /// # Errors
    /// `EXECUTION_RESOURCE_LIMIT`, `_checkpoint`'s.
    pub fn _check_total(&self, raw_bytes: i64, statement: bool) -> Result<(), OwnerError> {
        let current = match &self._statement {
            Some(s) if !statement => s.bytes,
            _ => 0,
        };
        let total = self._payloads.as_ref().map_or(0, |p| p.bytes)
            + self._internal_bytes.get()
            + self._guard_bytes.load(Ordering::SeqCst)
            + raw_bytes
            + current;
        if total > self.request.limits.max_bytes {
            return Err(exec("EXECUTION_RESOURCE_LIMIT"));
        }
        self._checkpoint()
    }

    /// py: line 567
    ///
    /// # Errors
    /// The enumeration's, `_submit`'s, `REFINEMENT_PAGE_NATIVE_COVERAGE`, `_charge_internal`'s,
    /// the payloads', `_verify`'s, `_check_total`'s, `EXECUTION_CANCELED`,
    /// `EXECUTION_FINALIZATION`; the terminal is claimed FAILED first.
    pub fn _next_page(&mut self) -> Result<Option<ManagedBatch>, OwnerError> {
        let mut batch = None;
        let result = self._page(&mut batch);
        if let Err(error) = &result {
            if let Some(mut batch) = batch {
                batch.close();
            }
            self._claim_failed(error);
        }
        result
    }

    fn _page(
        &mut self,
        batch: &mut Option<ManagedBatch>,
    ) -> Result<Option<ManagedBatch>, OwnerError> {
        let Some(enumeration) = self.enumeration.clone() else {
            return Err(exec("REFINEMENT_ENUMERATION"));
        };
        while !enumeration.progress().2 {
            let page = {
                let owner = self.guards.is_some().then_some(self as &dyn GuardOwner);
                enumeration.request_page(owner, self.admission_connection())?
            };
            self.last_page = Some(page.clone());
            let metadata = native_meta(&self._submit("page", page.size)?);
            let rows = self.fetch(usize::try_from(page.size + 1).unwrap_or(0))?;
            let (exhausted, bytes) = {
                let statement = self.statement()?;
                (statement.exhausted(), statement.bytes)
            };
            if !exhausted {
                return Err(exec("REFINEMENT_PAGE_NATIVE_COVERAGE"));
            }
            self._charge_internal(&rows, bytes)?;
            let rows: Vec<Vec<Value>> = rows.iter().map(|r| result_row(r)).collect();
            let checked = {
                let owner = self.guards.is_some().then_some(self as &dyn GuardOwner);
                enumeration.check_page(
                    &page,
                    &metadata,
                    &rows,
                    "NORMAL",
                    owner,
                    self.admission_connection(),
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
                let payloads = self._payloads.as_mut().expect("bound");
                *batch = Some(payloads.accept(&rows)?);
            }
            self._verify()?;
            self._check_total(0, false)?;
            self.close_statement();
            let deadline = self._started.expect("started")
                + Duration::from_secs_f64(self.request.limits.seconds.max(0.0));
            {
                let owner = self.guards.is_some().then_some(self as &dyn GuardOwner);
                enumeration.commit_page(
                    &checked,
                    Some(self.control.event()),
                    Some(deadline),
                    owner,
                    self.admission_connection(),
                )?;
            }
            if batch.is_some() {
                return Ok(batch.take());
            }
        }
        self.complete()
    }

    /// The terminal of a failed step. The server's statement limit is the time left at most, so its
    /// 57014 can come before the timer's cancel: the deadline ended that statement.
    fn _claim_failed(&self, error: &OwnerError) {
        if error.sqlstate() != Some("57014") || self._remaining().is_ok() {
            self._claim_terminal("FAILED");
        }
    }

    /// py: line 611
    pub fn _failed(&mut self, error: &OwnerError, phase: &str) {
        self._claim_failed(error);
        let text = match error {
            OwnerError::Raised(raised) => raised.message.clone(),
            OwnerError::Driver(error) => error.message.clone(),
        };
        let observed = self.control.is_set()
            && (text.contains("canceling statement due to user request")
                || (self._manager && error.sqlstate() == Some("57014")));
        {
            let mut s = self.control.lock();
            if (self._unsafe_protocol.get()
                || [
                    "POSTGRES_ADBC_TRANSACTION_CHANGED",
                    "POSTGRES_ADBC_TRANSACTION_STATUS",
                    "POSTGRES_ADBC_CONNECTION_IDENTITY",
                ]
                .contains(&text.as_str()))
                && s.transaction == "OPEN"
            {
                s.transaction = "UNKNOWN";
            }
            s.cancel_observed = observed;
            if s.source != "EOF" {
                s.source = "FAILED";
            }
        }
        if self._primary.is_none() {
            self._primary = Some(failure(error, phase));
        }
        self._delivery = "FAILED";
        if let Some(enumeration) = &self.enumeration {
            enumeration.fail();
        }
        self._finish(false);
    }

    /// py: line 633
    pub fn _deadline(&self) -> CancelSignal {
        self.cancel(true)
    }

    /// py: line 636
    pub fn cancel(&self, deadline: bool) -> CancelSignal {
        self.control.cancel(deadline)
    }

    /// py: line 673
    #[must_use]
    pub fn control_joined(&self) -> bool {
        (self._timer.as_ref()).is_none_or(|t| t.handle.is_finished())
    }

    /// py: line 676
    /// Release everything in order: the deadline timer and a cancel under way, guards,
    /// enumeration, statements, the transaction (COMMIT after a complete delivery, else ROLLBACK,
    /// after the context is read back unchanged), connection, database.
    pub fn _finish(&mut self, commit: bool) {
        {
            let mut s = self.control.lock();
            if s.closed || s.finalizing {
                return;
            }
            s.retired = true;
            s.finalizing = true;
        }
        self._finish_inner(commit);
        self.control.lock().finalizing = false;
    }

    fn _finish_inner(&mut self, commit: bool) {
        if let Some(timer) = self._timer.as_mut() {
            timer.stop.take();
            let waited = Instant::now();
            let joined = || timer.handle.is_finished() && !self.control.lock().sending;
            while !joined() && waited.elapsed() < Duration::from_secs(12) {
                std::thread::sleep(Duration::from_millis(1));
            }
            if !joined() {
                let mut s = self.control.lock();
                s.cleanup_errors
                    .push(ExecutionFailure::ExecutionFailureBase(Arc::new(
                        ExecutionFailureBase {
                            phase: "control_join".to_owned(),
                            kind: "TimeoutError".to_owned(),
                            sqlstate: None,
                            detail: None,
                        },
                    )));
                s.transaction = "UNKNOWN";
                drop(s);
                self._cleanup = "FAILED_REMOTE_UNOBSERVED";
                return;
            }
        }
        if let Some(guards) = &self.guards {
            guards.close();
        }
        if !commit && let Some(enumeration) = &self.enumeration {
            enumeration.fail();
        }
        if let Some(mut statement) = self._statement.take() {
            statement.close(self);
            #[cfg(feature = "fault-seam")]
            if let Err(error) = seam::point("statement_close", statement.purpose, self) {
                self.cleanup_error(failure(&error, "statement_close"));
            }
            // Python keeps the closed statement as `_statement`.
            self._statement = Some(statement);
        }
        if self._connection.borrow().is_some() {
            if self.transaction() == "OPEN" {
                let ended = (|| {
                    // Cleanup must identify the original native transaction even when
                    // verification/cancel failed before _refresh.
                    let Some(initial) = &self._initial_context else {
                        return Err(exec("POSTGRES_ADBC_TRANSACTION_UNESTABLISHED"));
                    };
                    self._check_connection(false)?;
                    let (_, contexts, _) = read_control(self, CONTEXT_SQL, &[], &[], 1, true)?;
                    // As they were read: a session that is refused can send types that the driver
                    // does not know.
                    if !matches!(&contexts[..], [row] if row == initial) {
                        return Err(exec("POSTGRES_ADBC_TRANSACTION_CHANGED"));
                    }
                    self._check_connection(false)?;
                    let end = if commit { "COMMIT" } else { "ROLLBACK" };
                    read_control(self, end, &[], &[], 0, true)?;
                    #[cfg(feature = "fault-seam")]
                    seam::point("control", end, self)?;
                    Ok(())
                })();
                match ended {
                    Ok(()) => {
                        self.set_transaction(if commit { "COMMIT_ACK" } else { "ROLLBACK_ACK" })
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
            if let Some(connection) = self._connection.borrow_mut().take() {
                connection.close();
            }
        }
        // `database.close()` holds no server resource here.
        self._database.take();
        self.control.lock().closed = true;
        self._cleanup = if self.control.lock().cleanup_errors.is_empty() {
            "LOCAL_CLOSED_REMOTE_UNOBSERVED"
        } else {
            "FAILED_REMOTE_UNOBSERVED"
        };
    }

    /// py: line 793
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
            let mut s = self.control.lock();
            if s.source != "EOF" {
                s.source = "EARLY_CLOSE";
            }
        }
        if self._delivery != "FAILED" {
            self._delivery = "INCOMPLETE";
        }
        self._finish(false);
    }

    /// py: line 805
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

    /// py: line 813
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

    /// A receiver that disconnects when the deadline timer's thread ends, once: the shell's
    /// Python thread holds the owner until then, as `threading.Timer` did.
    pub fn take_timer(&mut self) -> Option<mpsc::Receiver<()>> {
        self._timer.as_mut()?.ended.take()
    }
}

/// Test seam (feature `fault-seam`, lead ruling R-W9-59 (2)): S09's fault injections, which
/// patched the Python driver. The hook sees each point the owner passes: `("opened", "")` once
/// `open` succeeded, `("control", "COMMIT" | "ROLLBACK")` once the transaction's end returned and
/// `("statement_close", purpose)` once `_finish` closed the submission; an `Err` it returns is
/// raised there, as the patched Python call raised it (a failing close is a cleanup failure).
#[cfg(feature = "fault-seam")]
pub mod seam {
    use super::{OwnerError, PostgresADBCExecution};
    use std::cell::RefCell;

    /// `hook(point, detail, owner)`.
    pub type Hook = Box<dyn FnMut(&str, &str, &PostgresADBCExecution) -> Result<(), OwnerError>>;

    thread_local! {
        /// The hook of the attempts this thread runs.
        pub static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    /// Runs the hook, if any; the owner calls it makes meanwhile (the hook's own control reads)
    /// pass no point, as S09's injections went past the patched names.
    pub(crate) fn point(
        name: &str,
        detail: &str,
        owner: &PostgresADBCExecution,
    ) -> Result<(), OwnerError> {
        let Some(mut hook) = HOOK.with(|slot| slot.borrow_mut().take()) else {
            return Ok(());
        };
        let result = hook(name, detail, owner);
        HOOK.with(|slot| {
            slot.borrow_mut().get_or_insert(hook);
        });
        result
    }
}

/// The artifact's `release` ("18.7").
pub(crate) fn release(request: &ExecutionRequest) -> String {
    use crate::py::ArtifactFields;
    match request.artifact.fields() {
        ArtifactFields::Project(a) => a.request.release.clone(),
        ArtifactFields::Compiled(a) => a.request.release.clone(),
    }
}

impl GuardOwner for PostgresADBCExecution {
    fn _remaining(&self) -> Result<f64, Raised> {
        PostgresADBCExecution::_remaining(self)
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

impl AdmissionOwner for PostgresADBCExecution {
    fn connection_identity(&self) -> Option<ConnectionIdentity> {
        self.identity.clone()
    }
    fn verify_admission(
        &self,
        admission: &(dyn std::any::Any + Send + Sync),
        requirement: &Arc<RetainedSourceRequirement>,
    ) -> Result<(), Raised> {
        match admission.downcast_ref::<crate::_project::project_execution_postgres_adbc_context::ADBCSourceAdmission>() {
            Some(admission) => admission.verify(self, requirement).map_err(|error| match error {
                OwnerError::Raised(raised) => raised,
                OwnerError::Driver(error) => Raised::new(error.class, &error.message),
            }),
            None => Err(Raised::new("SourceAdmissionError", "SOURCE_VECTOR_CONNECTION")),
        }
    }
}

impl CompiledOwner for PostgresADBCExecution {
    fn owner_route(&self) -> &'static str {
        "postgres_adbc"
    }
    fn request(&self) -> Arc<ExecutionRequest> {
        self.request.clone()
    }
    fn captured(&self) -> State {
        self._captured.clone()
    }
    fn outcome(&self) -> ExecutionOutcome {
        PostgresADBCExecution::outcome(self)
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
        PostgresADBCExecution::closed(self)
    }
    fn transaction(&self) -> String {
        PostgresADBCExecution::transaction(self).to_owned()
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

#[cfg(test)]
mod forge_l5fp_exec1;

impl PremiseOwner for PostgresADBCExecution {
    type Error = OwnerError;
    const FAMILY: &'static str = "postgres";
    fn facts(&mut self, premises: &RelationPremises) -> Result<RelationFacts, OwnerError> {
        postgres_facts(self, premises)
    }
    fn scan(
        &mut self,
        write: &dyn Fn(f64) -> Result<String, Raised>,
    ) -> Result<Vec<Vec<Native>>, OwnerError> {
        let sql = write(self._remaining()?)?;
        self._checkpoint()?;
        self._check_connection(false)?;
        let (_, rows, _) = read_control(self, &sql, &[], &[], 1, false)?;
        Ok(rows)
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

impl CheckOwner for PostgresADBCExecution {
    fn begin_checks(&mut self) -> Result<(), OwnerError> {
        read_control(self, SAVEPOINT, &[], &[], 1, false)?;
        Ok(())
    }
    fn check_rows(&mut self, sql: &str, most: usize) -> Result<Vec<Vec<Native>>, OwnerError> {
        reads_once(self, sql.as_bytes())?;
        self._checkpoint()?;
        self._check_connection(false)?;
        let rows = read_stored(self, sql, i64::try_from(most).unwrap_or(i64::MAX - 1))?;
        self._copy_checkpoint = true;
        self._refresh()?;
        Ok(rows)
    }
    fn resume(&mut self) -> Result<(), OwnerError> {
        self._checkpoint()?;
        // The failed statement marked the protocol; an answer to this one clears it.
        read_control(self, ROLLBACK_TO_SAVEPOINT, &[], &[], 1, false)?;
        self._check_connection(false)?;
        self._unsafe_protocol.set(false);
        Ok(())
    }
    fn end_checks(&mut self, ran: Result<(), OwnerError>) -> Result<(), OwnerError> {
        boundary(|| {
            let ended = ran.and_then(|()| {
                self._checkpoint()?;
                self.complete()
            });
            match ended {
                Ok(_) => Ok(()),
                Err(error) => {
                    self._failed(&error, "query");
                    Err(error)
                }
            }
        })
    }
}
