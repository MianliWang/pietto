//! Mirror of `pietto._project.project_execution_mysql` (`src/pietto/_project/project_execution_mysql.py`, 783 lines; Pietto 191f0eed).
//!
//! Private native MySQL execution over verified ordinary/guarded/refined requests. The parts the
//! control thread touches live in `MySQLShared`: Python's `_gate` is the mutex over the control
//! connection (held across a cancel's KILL QUERY and the finish's epoch check), the small state it
//! guards is a second mutex always taken after it, and `_cancel` is an atomic. Everything else
//! belongs to the thread that iterates the owner. Python's identity re-checks of owned
//! attributes (`_connection is _owned_connection`, `guards is _owned_guards`, ...) hold by
//! construction: each is one private field here.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use pietto_drivers::Value as Native;
use pietto_drivers::mysql::conn::{Connection, Cursor, Row};
use pietto_drivers::mysql::conversion::Field;
use pietto_emit::_project::project_premise_proof::{RelationFacts, RelationPremises};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_project_base::_project::project_verification_scope::boundary;
use pietto_results::_project::project_arrow_interop::ManagedBatch;
use pietto_results::_project::project_arrow_result::Value;
use pietto_results::_project::project_result_output::Column;
use pietto_sql::sql::server_limits::statement_select;

use crate::_project::project_check_execution::CheckOwner;
use crate::_project::project_execution::{
    CompiledExecution, CompiledOwner, ExecutionError, ExecutionFailure, ExecutionOutcome,
    ExecutionRequest, MySQLAccess, SECOND_RUN, assured_sources, execution_arguments, request_state,
    verify_compiled_owner, verify_execution_limits, verify_execution_request, verify_mode,
};
use crate::_project::project_execution_binding_verification::State;
use crate::_project::project_execution_mysql_context::{
    EPOCH_SQL, MySQLGuardContext, MySQLSourceAdmission, MySQLSourceQualification,
    PacketRequirement, admit_sources, admit_view_reads, data_read, native_context, native_epoch,
    of_view, qualify_sources, scans_once, verify_mysql_text_packet_capacity,
};
use crate::_project::project_execution_mysql_control::MySQLControl;
use crate::_project::project_execution_mysql_native::{
    Channel, Control, MySQLError, NativeStatement, Transport, connect, exec, failure, native_meta,
    read_control, text, transport_state,
};
use crate::_project::project_execution_postgres::{
    CancelSignal, catalog_value, result_value, uuid4_hex,
};
use crate::_project::project_execution_reader::{
    ExecutionPayloads, NativeMeta, decode_native_rows,
};
use crate::_project::project_execution_source::{
    AdmissionOwner, ConnectionIdentity, LiveConnection, RetainedSourceRequirement, SourceAdmissions,
};
use crate::_project::project_guard_context::{GuardContextFace, GuardOwner};
use crate::_project::project_guard_runtime::{
    GuardRequest, GuardRun, GuardedExecutionRequest, verify_guarded_execution,
};
use crate::_project::project_guard_verification::verify_native_guard;
use crate::_project::project_mysql_view_source_verification::{Key, SourceObject, ViewTraits};
use crate::_project::project_premise_verification::{
    FailedPremise, PremiseOwner, mysql_bound, mysql_facts, verify_premises,
};
use crate::_project::project_refinement_enumeration::{
    Enumeration, PageRequest, RefinedExecutionRequest, RefinementState, refinement_state,
    value_size, verify_refined_execution,
};
use crate::py::{ArtifactFields, PostgresAccessOrMySQLAccess as Access};

/// How long an attempt waits for its server after a deadline or a cancel, its own end included.
pub(crate) const ANSWER: Duration = Duration::from_secs(2);

/// The attempt state Python guards with `_gate` (or another thread reads).
#[derive(Debug)]
pub struct Gate {
    pub terminal: Option<&'static str>,
    pub closed: bool,
    pub finalizing: bool,
    pub discarded: bool,
    pub source: &'static str,
    pub transaction: &'static str,
    /// `_active`: the statement whose operation is running.
    pub active: Option<u64>,
    pub cancel_sent: bool,
    pub cancel_observed: bool,
    pub deadline_expired: bool,
    pub cleanup_errors: Vec<ExecutionFailure>,
    pub control_events: Vec<(&'static str, Vec<Native>)>,
    pub internal_bytes: i64,
    /// `_controls`: cursors whose close failed, closed again by the finish.
    pub(crate) controls: Vec<(Channel, Cursor)>,
    /// The sockets of the data and the control connection, for `give_up`, until the attempt ends.
    pub(crate) data_socket: Option<TcpStream>,
    pub(crate) control_socket: Option<TcpStream>,
    /// `_owned_connection is not None`.
    pub(crate) data_registered: bool,
    pub(crate) epoch: Option<Vec<Native>>,
    pub(crate) session_id: Option<i64>,
    /// Both connections' transports are recorded (`_transport`, `_control_transport`).
    pub(crate) transports: bool,
}

/// The owner's half the control thread holds.
pub struct MySQLShared {
    /// Python's `_gate`, over the control connection it serializes.
    gate: Mutex<Option<Connection>>,
    state: Mutex<Gate>,
    cancel: AtomicBool,
    /// When the deadline or a cancel took the terminal.
    cancelled: OnceLock<Instant>,
    /// The controller's `(wake, stop, interrupted)` events.
    flags: Mutex<(bool, bool, bool)>,
    pub(crate) signal: Condvar,
    pub(crate) started: OnceLock<Instant>,
    pub(crate) seconds: f64,
    pub(crate) user: String,
}
impl std::fmt::Debug for MySQLShared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MySQLShared")
            .field("state", &self.state)
            .field("cancel", &self.cancel)
            .finish_non_exhaustive()
    }
}
impl MySQLShared {
    fn new(seconds: f64, user: String) -> Self {
        Self {
            gate: Mutex::new(None),
            state: Mutex::new(Gate {
                terminal: None,
                closed: false,
                finalizing: false,
                discarded: false,
                source: "NOT_STARTED",
                transaction: "NOT_STARTED",
                active: None,
                cancel_sent: false,
                cancel_observed: false,
                deadline_expired: false,
                cleanup_errors: Vec::new(),
                control_events: Vec::new(),
                internal_bytes: 0,
                controls: Vec::new(),
                data_socket: None,
                control_socket: None,
                data_registered: false,
                epoch: None,
                session_id: None,
                transports: false,
            }),
            cancel: AtomicBool::new(false),
            cancelled: OnceLock::new(),
            flags: Mutex::new((false, false, false)),
            signal: Condvar::new(),
            started: OnceLock::new(),
            seconds,
            user,
        }
    }

    /// The gate and the control connection.
    pub fn gate(&self) -> MutexGuard<'_, Option<Connection>> {
        self.gate.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The state under its lock.
    pub fn state(&self) -> MutexGuard<'_, Gate> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn flags(&self) -> MutexGuard<'_, (bool, bool, bool)> {
        self.flags.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `_cancel.is_set()`.
    pub fn is_set(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// When the deadline or a cancel took the terminal, if one did.
    pub(crate) fn cancelled(&self) -> Option<Instant> {
        self.cancelled.get().copied()
    }

    /// Whatever still waits for the server [`ANSWER`] after the deadline or the cancel of `since`
    /// loses both connections and fails: a statement, the cancel's own or one of the attempt's end.
    /// One that came `late` ends only the attempt's end.
    pub(crate) fn give_up(&self, since: Instant, late: bool) {
        loop {
            let s = self.state();
            if s.closed {
                return;
            }
            if since.elapsed() >= ANSWER {
                let sockets = [&s.data_socket, &s.control_socket];
                for socket in sockets
                    .into_iter()
                    .flatten()
                    .filter(|_| !late || s.finalizing)
                {
                    let _ = socket.shutdown(Shutdown::Both);
                }
                return;
            }
            drop(s);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// `control_events.append((name, *values))`.
    pub fn event(&self, name: &'static str, values: Vec<Native>) {
        self.state().control_events.push((name, values));
    }

    /// `_cleanup_errors.append(failure)`.
    pub fn cleanup_error(&self, failure: ExecutionFailure) {
        self.state().cleanup_errors.push(failure);
    }

    /// `_controller.wake.set()`.
    fn wake(&self) {
        self.flags().0 = true;
        self.signal.notify_all();
    }

    /// py: line 190
    pub fn _claim_terminal(&self, terminal: &'static str) -> bool {
        let mut s = self.state();
        if s.terminal.is_some() || s.closed || s.finalizing {
            return false;
        }
        s.terminal = Some(terminal);
        true
    }

    /// py: line 604
    pub fn cancel(&self, deadline: bool) -> CancelSignal {
        let signal = {
            let mut s = self.state();
            if s.terminal.is_some() || s.closed || s.finalizing {
                drop(s);
                // One that came first has the control thread bound the rest of the attempt.
                if !self.is_set() {
                    self.give_up(Instant::now(), true);
                }
                return CancelSignal {
                    requested: false,
                    sent: false,
                    observed: false,
                    late: true,
                };
            }
            s.terminal = Some(if deadline { "DEADLINE" } else { "CANCELLED" });
            s.deadline_expired = deadline;
            let _ = self.cancelled.set(Instant::now());
            self.cancel.store(true, Ordering::SeqCst);
            CancelSignal {
                requested: true,
                sent: s.cancel_sent,
                observed: s.cancel_observed,
                late: false,
            }
        };
        self.wake();
        signal
    }
}

/// The source of `MySQLExecution::id`.
static OWNERS: AtomicU64 = AtomicU64::new(1);

/// py: `_project/project_execution_mysql.py:58`
pub struct MySQLExecution {
    pub guarded_request: Option<Arc<GuardedExecutionRequest>>,
    pub refined_request: Option<Arc<RefinedExecutionRequest>>,
    _refined_state: Option<RefinementState>,
    pub request: Arc<ExecutionRequest>,
    pub(crate) _captured: State,
    pub attempt: String,
    id: u64,
    _access: Arc<MySQLAccess>,
    pub(crate) _connection: RefCell<Option<Connection>>,
    _identity: Option<ConnectionIdentity>,
    pub(crate) shared: Arc<MySQLShared>,
    _transport: Option<Transport>,
    _control_transport: Option<Transport>,
    _statements: RefCell<Vec<NativeStatement>>,
    /// `_statement`: the current statement's id.
    _statement: Option<u64>,
    _controller: Option<MySQLControl>,
    _started: Option<Instant>,
    _submitted: bool,
    _delivery: &'static str,
    _cleanup: &'static str,
    _primary: Option<ExecutionFailure>,
    failed_premise: Option<FailedPremise>,
    pub guard_events: Vec<(&'static str, Vec<Native>)>,
    pub session_id: Option<i64>,
    pub context: Option<Vec<Native>>,
    pub(crate) _mysql_packet_capacity: Cell<Option<i64>>,
    pub(crate) _mysql_text_packet_requirements: RefCell<Option<Vec<PacketRequirement>>>,
    pub(crate) _epoch: Option<Vec<Native>>,
    _initial_epoch: Option<Vec<Native>>,
    pub environment: Option<Vec<PyValue>>,
    pub(crate) _qualification: Option<Arc<MySQLSourceQualification>>,
    pub(crate) _sources: Arc<Vec<Arc<SourceObject>>>,
    /// What the statement must know of each source view and the views below.
    pub(crate) _views: Arc<HashMap<Key, ViewTraits>>,
    pub(crate) _source_schema: Vec<Vec<NativeMeta>>,
    pub source_admissions: Option<Arc<SourceAdmissions>>,
    pub enumeration: Option<Arc<Enumeration>>,
    pub guards: Option<Arc<GuardRun>>,
    pub(crate) _guard_context: Option<Arc<MySQLGuardContext>>,
    pub(crate) _guard_transaction: Option<Arc<crate::py::Object>>,
    _guard_bytes: AtomicI64,
    _payloads: Option<ExecutionPayloads>,
    _public_metadata: Option<Vec<NativeMeta>>,
    pub actual_metadata: Option<Vec<Field>>,
    pub last_page: Option<Arc<PageRequest>>,
    /// A premise scan ended at its own bound before the deadline (PIE-R3002).
    pub premise_scan_bound: bool,
    /// The attempt runs a second time ([`SECOND_RUN`]).
    _second_run: bool,
}
impl PartialEq for MySQLExecution {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for MySQLExecution {}
impl std::hash::Hash for MySQLExecution {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

fn result_row(row: Row) -> Vec<Value> {
    row.into_iter().map(result_value).collect()
}

impl MySQLExecution {
    /// py: line 59
    /// Python's `type(base) is not ExecutionRequest` refusal is the parameter's type here.
    ///
    /// # Errors
    /// `verify_execution_limits`' (compiled), `verify_guarded_execution`'s,
    /// `verify_refined_execution`'s, `verify_execution_request`'s, `EXECUTION_TARGET`,
    /// `refinement_state`'s.
    pub fn new(request: CompiledExecution) -> Result<Self, MySQLError> {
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
        if let Some(refined) = &refined_request
            && !compiled
        {
            verify_refined_execution(refined, guarded_request.as_ref())?;
        }
        if guarded_request.is_none() && !compiled {
            verify_execution_request(&base)?;
        }
        let (Access::MySQLAccess(access), Some(_)) = (&base.access, &base.output) else {
            return Err(exec("EXECUTION_TARGET"));
        };
        let access = access.clone();
        let _captured = request_state(&base);
        let _refined_state = match &refined_request {
            Some(refined) => Some(refinement_state(&refined.refinement)?),
            None => None,
        };
        let shared = Arc::new(MySQLShared::new(base.limits.seconds, access.user.clone()));
        Ok(Self {
            guarded_request,
            refined_request,
            _refined_state,
            request: base,
            _captured,
            attempt: uuid4_hex(),
            id: OWNERS.fetch_add(1, Ordering::Relaxed),
            _access: access,
            _connection: RefCell::new(None),
            _identity: None,
            shared,
            _transport: None,
            _control_transport: None,
            _statements: RefCell::new(Vec::new()),
            _statement: None,
            _controller: None,
            _started: None,
            _submitted: false,
            _delivery: "NOT_STARTED",
            _cleanup: "NOT_STARTED",
            _primary: None,
            failed_premise: None,
            guard_events: Vec::new(),
            session_id: None,
            context: None,
            _mysql_packet_capacity: Cell::new(None),
            _mysql_text_packet_requirements: RefCell::new(None),
            _epoch: None,
            _initial_epoch: None,
            environment: None,
            _qualification: None,
            _sources: Arc::new(Vec::new()),
            _views: Arc::default(),
            _source_schema: Vec::new(),
            source_admissions: None,
            enumeration: None,
            guards: None,
            _guard_context: None,
            _guard_transaction: None,
            _guard_bytes: AtomicI64::new(0),
            _payloads: None,
            _public_metadata: None,
            actual_metadata: None,
            last_page: None,
            premise_scan_bound: false,
            _second_run: false,
        })
    }

    /// The owner's identity (Python's `is` of the owner object).
    #[must_use]
    pub fn id(&self) -> u64 {
        self.id
    }

    /// `request.access`.
    #[must_use]
    pub fn access(&self) -> &MySQLAccess {
        &self._access
    }

    /// The data connection's identity once registered.
    #[must_use]
    pub fn identity(&self) -> Option<ConnectionIdentity> {
        self._identity.clone()
    }

    /// The control lane's handle: `cancel()` from another thread.
    #[must_use]
    pub fn control(&self) -> Arc<MySQLShared> {
        self.shared.clone()
    }

    /// `_qualification`.
    #[must_use]
    pub fn qualification(&self) -> Option<&Arc<MySQLSourceQualification>> {
        self._qualification.as_ref()
    }

    /// `_payloads`.
    #[must_use]
    pub fn payloads(&self) -> Option<&ExecutionPayloads> {
        self._payloads.as_ref()
    }

    /// `control_events`.
    #[must_use]
    pub fn control_events(&self) -> Vec<(&'static str, Vec<Native>)> {
        self.shared.state().control_events.clone()
    }

    /// `_closed`.
    #[must_use]
    pub fn closed(&self) -> bool {
        self.shared.state().closed
    }

    /// `_transaction`.
    #[must_use]
    pub fn transaction(&self) -> &'static str {
        self.shared.state().transaction
    }

    /// `deadline_expired`.
    #[must_use]
    pub fn deadline_expired(&self) -> bool {
        self.shared.state().deadline_expired
    }

    /// `_terminal`.
    #[must_use]
    pub fn terminal(&self) -> Option<&'static str> {
        self.shared.state().terminal
    }

    pub(crate) fn event(&self, name: &'static str, values: Vec<Native>) {
        self.shared.event(name, values);
    }

    pub(crate) fn cleanup_error(&self, failure: ExecutionFailure) {
        self.shared.cleanup_error(failure);
    }

    pub(crate) fn keep_cursor(&self, channel: Channel, cursor: Cursor) {
        self.shared.state().controls.push((channel, cursor));
    }

    pub(crate) fn set_source(&self, source: &'static str) {
        self.shared.state().source = source;
    }

    fn set_transaction(&self, transaction: &'static str) {
        self.shared.state().transaction = transaction;
    }

    /// One call on the data connection (`MYSQL_UNREAD_CONTEXT` without one).
    pub(crate) fn data<R>(&self, f: impl FnOnce(&mut Connection) -> R) -> Result<R, MySQLError> {
        let mut connection = self._connection.borrow_mut();
        match connection.as_mut() {
            Some(connection) => Ok(f(connection)),
            None => Err(exec("MYSQL_UNREAD_CONTEXT")),
        }
    }

    fn data_unread(&self) -> bool {
        (self._connection.borrow().as_ref()).is_some_and(Connection::unread_result)
    }

    /// Whether the data connection is closed, as a read past its wait leaves it.
    fn data_closed(&self) -> bool {
        (self._connection.borrow().as_ref()).is_some_and(|c| !c.is_open())
    }

    /// The current statement.
    fn with_statement<R>(
        &self,
        f: impl FnOnce(&mut NativeStatement) -> R,
    ) -> Result<R, MySQLError> {
        let mut statements = self._statements.borrow_mut();
        let current = (self._statement).and_then(|id| statements.iter_mut().find(|s| s.id == id));
        match current {
            Some(statement) => Ok(f(statement)),
            None => Err(exec("MYSQL_STATEMENT_OWNER")),
        }
    }

    /// py: line 172
    ///
    /// # Errors
    /// `TimeoutError` `EXECUTION_DEADLINE` (the deadline observed, cancel set, terminal claimed).
    pub fn _remaining(&self) -> Result<f64, Raised> {
        let seconds = self.request.limits.seconds;
        let Some(started) = self._started else {
            return Ok(seconds);
        };
        let elapsed = started.elapsed();
        // Test seam (feature `forge-hooks`): Python's `owner._started = time.monotonic() - 2`, the
        // time a test moved this attempt's start back.
        #[cfg(feature = "forge-hooks")]
        let elapsed = elapsed
            + pietto_emit::_project::forge_hooks::hook::<fn() -> Duration>(
                "MySQLExecution._started",
            )
            .map_or(Duration::ZERO, |moved| moved());
        let remaining = seconds - elapsed.as_secs_f64();
        if remaining <= 0.0 {
            // Preserve the observed deadline even if completion already won the terminal race
            // and is now finalizing. The terminal fact itself is still first-winner only.
            self.shared.state().deadline_expired = true;
            let _ = self.shared.cancelled.set(Instant::now());
            self.shared.cancel.store(true, Ordering::SeqCst);
            self._claim_terminal("DEADLINE");
            if self._controller.is_some() {
                self.shared.wake();
            }
            return Err(Raised::new("TimeoutError", "EXECUTION_DEADLINE"));
        }
        Ok(remaining)
    }

    /// py: line 190
    pub fn _claim_terminal(&self, terminal: &'static str) -> bool {
        self.shared._claim_terminal(terminal)
    }

    /// py: line 197
    ///
    /// # Errors
    /// `_remaining`'s.
    pub fn _timeout(&self) -> Result<u64, Raised> {
        Ok(self._remaining()?.ceil().clamp(1.0, 10.0) as u64)
    }

    /// py: line 200
    ///
    /// # Errors
    /// `EXECUTION_CANCELED`, `_remaining`'s.
    pub fn _checkpoint(&self) -> Result<(), Raised> {
        if self.shared.is_set() {
            return Err(crate::_project::project_execution::ExecutionError::new(
                "EXECUTION_CANCELED",
            )
            .into());
        }
        self._remaining()?;
        Ok(())
    }

    /// py: line 205
    ///
    /// # Errors
    /// `value_size`'s carrier errors, `EXECUTION_RESOURCE_LIMIT`.
    pub fn _charge_internal(&self, rows: &[Row]) -> Result<(), MySQLError> {
        let limit = self.request.limits.max_bytes;
        let mut charge = 0i64;
        for row in rows {
            for v in row {
                // No per-value ceiling: a value longer than the whole budget, such as a long
                // view definition, is this budget's `EXECUTION_RESOURCE_LIMIT` (PIE-R3004)
                // below, not R2's `REFINEMENT_RESOURCE_LIMIT`.
                charge += value_size(&result_value(v.clone()))? + 8;
            }
        }
        let mut s = self.shared.state();
        s.internal_bytes += charge;
        if s.internal_bytes + self._guard_bytes.load(Ordering::SeqCst) > limit {
            return Err(exec("EXECUTION_RESOURCE_LIMIT"));
        }
        Ok(())
    }

    /// py: line 214
    ///
    /// # Errors
    /// `_checkpoint`'s, `MYSQL_OPERATION_LIFETIME`.
    pub fn _begin_operation(&self, statement: u64) -> Result<(), MySQLError> {
        self._checkpoint()?;
        let mut s = self.shared.state();
        if s.active.is_some() || s.closed || s.discarded {
            drop(s);
            return Err(self._ended("MYSQL_OPERATION_LIFETIME").into());
        }
        s.active = Some(statement);
        Ok(())
    }

    /// py: line 221
    ///
    /// # Errors
    /// `MYSQL_OPERATION_IDENTITY`.
    pub fn _end_operation(&self, statement: u64) -> Result<(), MySQLError> {
        let mut s = self.shared.state();
        if s.active != Some(statement) {
            return Err(exec("MYSQL_OPERATION_IDENTITY"));
        }
        s.active = None;
        Ok(())
    }

    /// The refusal of a session that is no longer the attempt's: `_checkpoint`'s when the deadline
    /// or a cancel passed, for the controller sets the flag before it ends the session, else `label`.
    pub fn _ended(&self, label: &str) -> Raised {
        match self._checkpoint() {
            Err(ended) => ended,
            Ok(()) => crate::_project::project_execution::ExecutionError::new(label).into(),
        }
    }

    /// py: line 227
    ///
    /// # Errors
    /// `_checkpoint`'s, `MYSQL_TRANSACTION_LIFETIME`, the qualification's.
    pub fn _verify_lifetime(&self) -> Result<(), Raised> {
        {
            let connection = self._connection.borrow();
            let mut s = self.shared.state();
            let transport = connection.as_ref().map(transport_state);
            if s.transaction == "OPEN"
                && let Some(c) = connection.as_ref()
                && (!c.in_transaction() || self._transport != transport)
            {
                s.transaction = "UNKNOWN";
                s.discarded = true;
            }
            let live = connection.as_ref().is_some_and(|c| {
                c.in_transaction() && c.connection_id().map(i64::from) == self.session_id
            });
            if s.closed
                || s.discarded
                || s.transaction != "OPEN"
                || !live
                || self._transport != transport
                || self._control_transport.is_none()
            {
                drop(s);
                return Err(self._ended("MYSQL_TRANSACTION_LIFETIME"));
            }
        }
        if let Some(qualification) = &self._qualification {
            qualification.verify(self)?;
        }
        Ok(())
    }

    /// py: line 254
    ///
    /// # Errors
    /// `_verify_lifetime`'s, `native_epoch`'s, `MYSQL_TRANSACTION_CHANGED`,
    /// `MYSQL_CONTEXT_CHANGED`, the packet capacity's, `_checkpoint`'s.
    pub fn _refresh(&self) -> Result<(), MySQLError> {
        self._verify_lifetime()?;
        {
            let mut gate = self.shared.gate();
            let epoch = match gate.as_mut() {
                Some(control) => native_epoch(self, control, Channel::Control),
                None => self.data(|c| native_epoch(self, c, Channel::Data))?,
            };
            let discard = || {
                let mut s = self.shared.state();
                s.transaction = "UNKNOWN";
                s.discarded = true;
            };
            let epoch = epoch.inspect_err(|_| discard())?;
            if Some(&epoch) != self._epoch.as_ref() {
                discard();
                return Err(exec("MYSQL_TRANSACTION_CHANGED"));
            }
        }
        if !self.data_unread() && Some(native_context(self)?) != self.context {
            return Err(exec("MYSQL_CONTEXT_CHANGED"));
        }
        verify_mysql_text_packet_capacity(self)?;
        self._checkpoint()?;
        Ok(())
    }

    /// py: line 272
    ///
    /// # Errors
    /// `verify_compiled_owner`'s, the request checks', `REFINEMENT_REQUEST_CHANGED`,
    /// `_refresh`'s, the guards', `_checkpoint`'s.
    pub fn _verify(&self) -> Result<(), MySQLError> {
        verify_compiled_owner(self)?;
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
        if self.transaction() == "OPEN" {
            self._refresh()?;
        }
        if let Some(guards) = &self.guards {
            guards.verify(self)?;
        }
        self._checkpoint()?;
        Ok(())
    }

    /// py: line 305
    ///
    /// # Errors
    /// `EXECUTION_REUSE`, then the admission's (the attempt is finished first).
    pub fn open(&mut self) -> Result<(), MySQLError> {
        boundary(|| {
            if self._started.is_some() || self.closed() {
                return Err(exec("EXECUTION_REUSE"));
            }
            let started = Instant::now();
            self._started = Some(started);
            let _ = self.shared.started.set(started);
            match self._open().or_else(|error| self._run_again(error)) {
                Ok(()) => Ok(()),
                Err(error) => {
                    self._failed(&error, "admission");
                    Err(error)
                }
            }
        })
    }

    fn _open(&mut self) -> Result<(), MySQLError> {
        self._verify()?;
        let mut controller = MySQLControl::new(self.shared.clone(), &self.attempt);
        controller.start()?;
        self._controller = Some(controller);
        // Register the unconnected handle, including failed handshakes.
        *self._connection.borrow_mut() = Some(Connection::new());
        self._identity = Some(ConnectionIdentity::fresh());
        self.shared.state().data_registered = true;
        self.data(|c| connect(self, c, false))??;
        let (session, socket) = self.data(|c| (c.connection_id(), c.shutdown_handle()))?;
        self.session_id = session.map(i64::from);
        {
            let mut s = self.shared.state();
            s.data_socket = socket;
            s.session_id = self.session_id;
        }
        let id = self
            .session_id
            .map_or(Native::None, |id| Native::Int(id.into()));
        self.event("data_session", vec![id]);
        let mut control = Connection::new();
        connect(self, &mut control, true)?;
        self._transport = Some(self.data(|c| transport_state(c))?);
        self._control_transport = Some(transport_state(&control));
        self.shared.state().control_socket = control.shutdown_handle();
        *self.shared.gate() = Some(control);
        self.shared.state().transports = true;
        data_read(self, "SET SESSION time_zone='+00:00'", &[])?;
        self._begin()
    }

    /// Start the transaction in the owned session and check in its snapshot all that the statement
    /// relies on.
    fn _begin(&mut self) -> Result<(), MySQLError> {
        let stable = self.request.isolation == "stable";
        let strength = if stable {
            "REPEATABLE READ"
        } else {
            "SERIALIZABLE"
        };
        data_read(
            self,
            &("SET SESSION TRANSACTION ISOLATION LEVEL ".to_owned() + strength),
            &[],
        )?;
        self.set_transaction("UNKNOWN");
        let start = "START TRANSACTION ".to_owned()
            + if stable {
                "WITH CONSISTENT SNAPSHOT, "
            } else {
                ""
            }
            + "READ ONLY";
        data_read(self, &start, &[])?;
        self.set_transaction("OPEN");
        let context = native_context(self)?;
        self.context = Some(context.clone());
        verify_mysql_text_packet_capacity(self)?;
        let epoch = self.data(|c| native_epoch(self, c, Channel::Data))??;
        self._epoch = Some(epoch.clone());
        self._initial_epoch = Some(epoch.clone());
        self.shared.state().epoch = Some(epoch.clone());
        self.environment = Some(vec![
            catalog_value(&context[0]),
            PyValue::Str(strength.to_lowercase().as_str().into()),
            PyValue::Bool(true),
            PyValue::Str("utf8mb4".into()),
            catalog_value(&context[13]),
            catalog_value(&context[2]),
        ]);
        let (sources, schema) = qualify_sources(self)?;
        self._sources = sources;
        self._source_schema = schema;
        if let Some(refined) = self.refined_request.clone() {
            self.source_admissions = Some(admit_sources(self, &refined.refinement.sources)?);
        } else if let Some(requirement) = self.request.source_requirement.clone() {
            if self.request.artifact.fields().sources().len() != 1 {
                return Err(exec("SOURCE_VECTOR"));
            }
            self.source_admissions = Some(admit_sources(self, &[requirement])?);
        }
        if let Some(guarded) = self.guarded_request.clone() {
            let transaction = Arc::new(crate::py::Object);
            self._guard_transaction = Some(transaction.clone());
            let (Some(identity), Some(session_id), Some(environment)) =
                (self.identity(), self.session_id, self.environment.clone())
            else {
                return Err(exec("GUARD_CONTEXT_LIFETIME"));
            };
            let context = Arc::new(MySQLGuardContext {
                program: guarded.program.clone(),
                owner: self.id,
                connection: identity,
                transaction,
                native_transaction: epoch,
                session_id,
                role: self._access.account.clone(),
                environment,
                sources: self._sources.clone(),
                route: "mysql_rows".to_owned(),
            });
            self._guard_context = Some(context.clone());
            let face: Arc<dyn GuardContextFace> = context.clone();
            let guards = GuardRun::new(GuardRequest::Guarded(guarded), face, self)?;
            self.guards = Some(Arc::new(guards));
            if context.separate_allowed() {
                self._fulfill_guards()?;
            }
        }
        if let Some(refined) = self.refined_request.clone() {
            let Some(admissions) = self.source_admissions.clone() else {
                return Err(exec("REFINEMENT_ENUMERATION"));
            };
            let enumeration = Enumeration::new(
                refined.refinement.clone(),
                admissions,
                self.request.limits.clone(),
                self.guards.clone(),
                None,
                Some(self),
                Some(LiveConnection::Owner(self)),
            )?;
            self.enumeration = Some(Arc::new(enumeration));
        }
        self._verify()?;
        self._verify_premises()?;
        self._delivery = "OPEN";
        Ok(())
    }

    /// Begin the attempt once more after `first`, where that is the server's lack of memory for a
    /// temporary table of its own and no row was handed out: in the same session, whose temporary
    /// tables go to disk from then on, and in a new snapshot, with every check. The session ends
    /// with the attempt, so nothing puts the setting back.
    ///
    /// A refined request keeps to one run, since what it stores names its snapshot.
    ///
    /// # Errors
    /// `first`, where the attempt runs no second time; else what fails as it begins.
    fn _run_again(&mut self, first: MySQLError) -> Result<(), MySQLError> {
        // server fault: second-read-without-memory
        let once_more = first.lost_temporary_table()
            && self.request.limits.second_run
            && !self._second_run
            && self.refined_request.is_none()
            && self._payloads.as_ref().is_none_or(|p| p.batches == 0);
        if !once_more || self._end_first_run().is_err() {
            return Err(first);
        }
        self._second_run = true;
        self._begin()
    }

    /// Roll the first run back and forget what it read.
    fn _end_first_run(&mut self) -> Result<(), MySQLError> {
        self._checkpoint()?;
        if self._statement.is_some() {
            self.close_statement()?;
        }
        let shared = self.shared.clone();
        let ended = self._end_transaction(shared.gate().as_mut(), false)?;
        self.set_transaction(ended);
        if let Some(guards) = self.guards.take() {
            guards.close();
        }
        (self._epoch, self._initial_epoch) = (None, None);
        self._qualification = None;
        self.source_admissions = None;
        self._guard_context = None;
        self._payloads = None;
        self._submitted = false;
        self._delivery = "NOT_STARTED";
        shared.state().internal_bytes = 0;
        self._guard_bytes.store(0, Ordering::SeqCst);
        data_read(self, "SET SESSION big_tables=ON", &[])?;
        Ok(())
    }

    /// The premise that ended the attempt as it opened, with physical names only.
    #[must_use]
    pub fn failed_premise(&self) -> Option<&FailedPremise> {
        self.failed_premise.as_ref()
    }

    /// The statement's premises as the deployment premise's `verify` says ([`verify_premises`]).
    fn _verify_premises(&mut self) -> Result<(), MySQLError> {
        let request = self.request.clone();
        verify_premises(self, &request, verify_mode(&request))
    }

    /// py: line 393
    ///
    /// # Errors
    /// `MYSQL_STATEMENT_OWNER`, `REFINEMENT_PAGE_IDENTITY`, the page's, `GUARD_SUBMISSION_MISSING`,
    /// `verify_native_guard`'s, `GUARD_SUBMISSION_KIND`, `MYSQL_STATEMENT_PURPOSE`,
    /// `MYSQL_SUBMISSION_CORRESPONDENCE`, `_checkpoint`'s.
    pub fn _verify_submission(&self, statement: &NativeStatement) -> Result<(), MySQLError> {
        if self._statement != Some(statement.id) {
            return Err(exec("MYSQL_STATEMENT_OWNER"));
        }
        let (sql, arguments) = if statement.purpose == "page" {
            let (Some(enumeration), Some(page)) = (&self.enumeration, &self.last_page) else {
                return Err(exec("REFINEMENT_PAGE_IDENTITY"));
            };
            let owner = self.guards.is_some().then_some(self as &dyn GuardOwner);
            enumeration._verify_page(page, owner, Some(LiveConnection::Owner(self)))?;
            (page.native.sql.clone(), page.native.arguments.clone())
        } else if let Some(guards) = &self.guards {
            let Some(native) = guards.native() else {
                return Err(exec("GUARD_SUBMISSION_MISSING"));
            };
            verify_native_guard(&native)?;
            let expected = if native.statement.kind == "guard" {
                "guard"
            } else {
                "query"
            };
            if statement.purpose != expected {
                return Err(exec("GUARD_SUBMISSION_KIND"));
            }
            (native.sql.clone(), native.arguments.clone())
        } else {
            if statement.purpose != "query" {
                return Err(exec("MYSQL_STATEMENT_PURPOSE"));
            }
            (
                self.request.artifact.fields().rendered().sql.clone(),
                execution_arguments(&self.request)?,
            )
        };
        if statement.sql != sql || !statement.same_arguments(&arguments)? {
            return Err(exec("MYSQL_SUBMISSION_CORRESPONDENCE"));
        }
        self._checkpoint()?;
        Ok(())
    }

    /// py: line 426
    ///
    /// # Errors
    /// `_verify`'s, the statement's.
    pub fn _submit(
        &mut self,
        sql: Vec<u8>,
        arguments: Vec<PyValue>,
        purpose: &'static str,
    ) -> Result<Vec<Field>, MySQLError> {
        self._verify()?;
        let statement = NativeStatement::new(sql, arguments, purpose);
        self._statement = Some(statement.id);
        self._statements.borrow_mut().push(statement);
        self.set_source("EXECUTING");
        let metadata = self.with_statement(|s| s.execute(self))??;
        self.actual_metadata = Some(metadata.clone());
        self._submitted = true;
        self.set_source("READING");
        Ok(metadata)
    }

    /// py: line 436
    ///
    /// # Errors
    /// The statement's fetch, the charge, `MYSQL_ROWSET_ARITY`.
    pub fn _complete_rows(&self, maximum: i64) -> Result<Vec<Row>, MySQLError> {
        let mut rows = Vec::new();
        while !self.with_statement(|s| s.terminal.is_some())? {
            let size = (self.request.limits.batch_rows).min(maximum + 1 - rows.len() as i64);
            let batch =
                self.with_statement(|s| s.fetch(self, usize::try_from(size).unwrap_or(0)))??;
            rows.extend(batch.iter().cloned());
            self._charge_internal(&batch)?;
            if rows.len() as i64 > maximum {
                return Err(exec("MYSQL_ROWSET_ARITY"));
            }
        }
        Ok(rows)
    }

    /// Close the current statement (no discard) and forget it.
    fn close_statement(&mut self) -> Result<(), MySQLError> {
        self.with_statement(|s| {
            let mut connection = self._connection.borrow_mut();
            s.close(connection.as_mut(), false)
        })??;
        self._statement = None;
        Ok(())
    }

    /// py: line 448
    ///
    /// # Errors
    /// The guards', `_submit`'s, `_complete_rows`', `_refresh`'s, the statement close's.
    pub fn _fulfill_guards(&mut self) -> Result<(), MySQLError> {
        let Some(guards) = self.guards.clone() else {
            return Err(exec("GUARD_SUBMISSION_MISSING"));
        };
        if guards.states().iter().all(|s| *s == "STATIC") {
            guards.require_fulfilled(self, None)?;
            return Ok(());
        }
        let native = guards.prepare_submission(self)?;
        let metadata = self._submit(native.sql.clone(), native.arguments.clone(), "guard")?;
        let rows = self._complete_rows(1)?;
        self._refresh()?;
        let rows: Vec<Vec<Value>> = rows.into_iter().map(result_row).collect();
        guards.accept_guard_result(self, &native_meta(&metadata), &rows, "NORMAL")?;
        self.close_statement()?;
        self._submitted = false;
        Ok(())
    }

    /// py: line 461
    ///
    /// # Errors
    /// `open`'s.
    pub fn __enter__(&mut self) -> Result<(), MySQLError> {
        self.open()
    }

    /// py: line 468
    /// The next owned, checked batch; `Ok(None)` is `StopIteration`.
    ///
    /// # Errors
    /// `open`'s, then the query's (the attempt is finished first).
    pub fn __next__(&mut self) -> Result<Option<ManagedBatch>, MySQLError> {
        boundary(|| {
            if self.closed() {
                return Ok(None);
            }
            if self._started.is_none() {
                self.open()?;
            }
            let mut batch = None;
            let next = self._next(&mut batch).or_else(|error| {
                self._run_again(error)?;
                self._next(&mut batch)
            });
            match next {
                Ok(next) => Ok(next),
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

    fn output(
        &self,
    ) -> Result<Arc<pietto_results::_project::project_result_output::GeneralOutput>, MySQLError>
    {
        self.request
            .output
            .clone()
            .ok_or_else(|| exec("EXECUTION_TARGET"))
    }

    /// Gives each of `columns` in `metadata` that is a column of a source view its contracted type
    /// ([`of_view`]).
    fn contracted<'a>(
        &self,
        metadata: &mut [NativeMeta],
        columns: impl Iterator<Item = (usize, &'a Column)>,
    ) {
        let views = assured_sources(&self.request).iter().filter(|source| {
            let key = (source.namespace.clone(), source.name.clone());
            self._views.contains_key(&key)
        });
        let fields: Vec<_> = views.flat_map(|view| &view.fields).collect();
        for (at, column) in columns {
            let Column::Output(column) = column else {
                continue;
            };
            let field = (column.source_field.as_ref())
                .filter(|field| fields.iter().any(|known| Arc::ptr_eq(known, field)));
            if let (Some(field), Some(meta)) = (field, metadata.get_mut(at)) {
                of_view(field, meta);
            }
        }
    }

    fn _next(
        &mut self,
        batch: &mut Option<ManagedBatch>,
    ) -> Result<Option<ManagedBatch>, MySQLError> {
        self._verify()?;
        if self.enumeration.is_some() {
            return self._next_page();
        }
        let output = self.output()?;
        let guards = self.guards.clone();
        if self._statement.is_none() {
            let native = match &guards {
                Some(guards) => Some(guards.prepare_submission(self)?),
                None => None,
            };
            let (sql, arguments) = match &native {
                Some(native) => (native.sql.clone(), native.arguments.clone()),
                None => (
                    self.request.artifact.fields().rendered().sql.clone(),
                    execution_arguments(&self.request)?,
                ),
            };
            let metadata = self._submit(sql, arguments, "query")?;
            let mut public = native_meta(&metadata);
            if let Some(guards) = &guards {
                let Some(native) = &native else {
                    return Err(exec("GUARD_SUBMISSION_MISSING"));
                };
                let mut header = None;
                if native.statement.kind == "combined" {
                    let rows = self.with_statement(|s| s.fetch(self, 1))??;
                    if rows.len() != 1 {
                        return Err(exec("GUARD_STATUS_ARITY"));
                    }
                    header = rows.into_iter().next().map(result_row);
                }
                public = guards.accept_header(self, &public, header.as_deref())?;
            }
            self.contracted(&mut public, output.columns.iter().enumerate());
            let (producer, _) = decode_native_rows(&output, "mysql_rows", Some(&public), &[])?;
            self._public_metadata = Some(public);
            self._payloads = Some(ExecutionPayloads::new(
                &self.request,
                Some(&[]),
                Some(producer),
            )?);
        }
        let size = usize::try_from(self.request.limits.batch_rows).unwrap_or(0);
        while !self.with_statement(|s| s.terminal.is_some())? {
            let rows = self.with_statement(|s| s.fetch(self, size))??;
            self._charge_internal(&rows)?;
            let mut rows: Vec<Vec<Value>> = rows.into_iter().map(result_row).collect();
            if let Some(guards) = &guards {
                rows = guards.public_rows(self, rows)?;
            }
            if !rows.is_empty() {
                let (_, decoded) = decode_native_rows(
                    &output,
                    "mysql_rows",
                    self._public_metadata.as_deref(),
                    &rows,
                )?;
                let decoded: Vec<Value> = decoded.into_iter().map(Value::Tuple).collect();
                let Some(payloads) = self._payloads.as_mut() else {
                    return Err(exec("EXECUTION_METADATA"));
                };
                *batch = Some(payloads.accept(&decoded)?);
                self._verify()?;
                self._check_total()?;
                // EOF says that every row was delivered, so a refused last batch has none.
                if self.with_statement(|s| s.terminal.is_some())? {
                    self.set_source("EOF");
                }
                return Ok(batch.take());
            }
            self._checkpoint()?;
        }
        self._refresh()?;
        self.complete()
    }

    /// The end of a delivery: terminal COMPLETE, source EOF, COMMIT; `EXECUTION_FINALIZATION`
    /// when anything failed on the way, but `EXECUTION_RESOURCE_LIMIT` when the epoch read
    /// before COMMIT crossed `max_bytes`, as any read past it does.
    fn complete(&mut self) -> Result<Option<ManagedBatch>, MySQLError> {
        if !self._claim_terminal("COMPLETE") {
            return Err(exec("EXECUTION_CANCELED"));
        }
        self.set_source("EOF");
        self._delivery = "COMPLETE";
        self._finish(true);
        if let Some(limit) = self._primary.as_ref().and_then(ExecutionFailure::detail) {
            return Err(exec(limit));
        }
        if self._primary.is_some() || !self.shared.state().cleanup_errors.is_empty() {
            return Err(exec("EXECUTION_FINALIZATION"));
        }
        Ok(None)
    }

    /// py: line 544
    ///
    /// # Errors
    /// `EXECUTION_RESOURCE_LIMIT`.
    pub fn _check_total(&self) -> Result<(), MySQLError> {
        let public = self._payloads.as_ref().map_or(0, |p| p.bytes);
        let internal = self.shared.state().internal_bytes;
        if public + self._guard_bytes.load(Ordering::SeqCst) + internal
            > self.request.limits.max_bytes
        {
            return Err(exec("EXECUTION_RESOURCE_LIMIT"));
        }
        Ok(())
    }

    /// py: line 551
    ///
    /// # Errors
    /// The enumeration's, `_submit`'s, `_complete_rows`', `_refresh`'s, the payloads', `_verify`'s,
    /// `_check_total`'s, the statement close's, `EXECUTION_CANCELED`, `EXECUTION_FINALIZATION`.
    pub fn _next_page(&mut self) -> Result<Option<ManagedBatch>, MySQLError> {
        let mut batch = None;
        let result = self._pages(&mut batch);
        if result.is_err()
            && let Some(mut batch) = batch
        {
            batch.close();
        }
        result
    }

    fn _pages(
        &mut self,
        batch: &mut Option<ManagedBatch>,
    ) -> Result<Option<ManagedBatch>, MySQLError> {
        let Some(enumeration) = self.enumeration.clone() else {
            return Err(exec("REFINEMENT_ENUMERATION"));
        };
        let guarded = self.guards.is_some();
        while !enumeration.progress().2 {
            let page = {
                let owner = guarded.then_some(self as &dyn GuardOwner);
                enumeration.request_page(owner, Some(LiveConnection::Owner(self)))?
            };
            self.last_page = Some(page.clone());
            let metadata = self._submit(
                page.native.sql.clone(),
                page.native.arguments.clone(),
                "page",
            )?;
            let rows = self._complete_rows(page.size)?;
            self._refresh()?;
            let rows: Vec<Vec<Value>> = rows.into_iter().map(result_row).collect();
            let mut metadata = native_meta(&metadata);
            let columns = enumeration.query.erasure.iter();
            self.contracted(
                &mut metadata,
                columns.map(|(at, column)| (*at as usize, column)),
            );
            let checked = {
                let owner = guarded.then_some(self as &dyn GuardOwner);
                enumeration.check_page(
                    &page,
                    &metadata,
                    &rows,
                    "NORMAL",
                    owner,
                    Some(LiveConnection::Owner(self)),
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
            self._verify()?;
            self._check_total()?;
            self.close_statement()?;
            let started = self._started.unwrap_or_else(Instant::now);
            let deadline = started
                + Duration::try_from_secs_f64(self.request.limits.seconds.max(0.0))
                    .unwrap_or(Duration::ZERO);
            {
                let owner = guarded.then_some(self as &dyn GuardOwner);
                enumeration.commit_page(
                    &checked,
                    Some(&self.shared.cancel),
                    Some(deadline),
                    owner,
                    Some(LiveConnection::Owner(self)),
                )?;
            }
            if batch.is_some() {
                self._checkpoint()?;
                return Ok(batch.take());
            }
        }
        self.complete()
    }

    /// py: line 593
    pub fn _failed(&mut self, error: &MySQLError, phase: &str) {
        // A socket timeout can reach the owner before the deadline thread wakes up.
        if !error.socket_timeout() || self._checkpoint().is_ok() {
            self._claim_terminal("FAILED");
        }
        if self._primary.is_none() {
            self._primary = Some(failure(error, phase));
        }
        {
            let mut s = self.shared.state();
            if s.cancel_sent && error.errno() == Some(1317) {
                s.cancel_observed = true;
            }
            if s.source != "EOF" {
                s.source = "INCOMPLETE";
            }
        }
        self._delivery = "FAILED";
        self._finish(false);
    }

    /// py: line 604
    pub fn cancel(&self, deadline: bool) -> CancelSignal {
        self.shared.cancel(deadline)
    }

    /// py: line 626
    #[must_use]
    pub fn control_joined(&self) -> bool {
        self._controller.as_ref().is_none_or(MySQLControl::joined)
    }

    /// A receiver that disconnects when the control thread ends, once: the shell's Python thread
    /// holds the owner until then, as the control `Thread` did.
    pub fn take_timer(&mut self) -> Option<std::sync::mpsc::Receiver<()>> {
        self._controller.as_mut()?.ended.take()
    }

    /// py: line 629
    pub fn _finish(&mut self, commit: bool) {
        {
            let mut s = self.shared.state();
            if s.closed || s.finalizing {
                return;
            }
            s.finalizing = true;
        }
        // The control thread bounds the end too, but its own statements come first.
        if self.shared.is_set()
            && let Some(controller) = self._controller.as_mut()
            && let Err(error) = controller.interrupted()
        {
            self.shared
                .cleanup_error(failure(&error.into(), "control_join"));
        }
        let shared = self.shared.clone();
        let mut gate = shared.gate();
        if let Some(guards) = &self.guards {
            guards.close();
        }
        if !commit && let Some(enumeration) = &self.enumeration {
            enumeration.fail();
        }
        let has_connection = self._connection.borrow().is_some();
        let mut discard = {
            let s = shared.state();
            s.discarded || s.active.is_some()
        } || self.data_unread()
            || self.data_closed();
        {
            let mut connection = self._connection.borrow_mut();
            for statement in self._statements.borrow_mut().iter_mut() {
                if let Err(error) = statement.close(connection.as_mut(), discard) {
                    shared.cleanup_error(failure(&error, "statement_close"));
                    discard = true;
                }
            }
        }
        if has_connection && self.transaction() == "OPEN" {
            if discard {
                self.set_transaction("UNKNOWN");
            } else {
                let ended = self._end_transaction(gate.as_mut(), commit);
                match ended {
                    Ok(transaction) => self.set_transaction(transaction),
                    Err(error) => {
                        self.set_transaction("UNKNOWN");
                        if self._primary.is_none() {
                            self._primary = Some(failure(&error, "transaction"));
                        } else {
                            shared.cleanup_error(failure(&error, "transaction"));
                        }
                    }
                }
            }
        }
        if commit
            && self.transaction() == "COMMIT_ACK"
            && let Err(error) = self._checkpoint()
        {
            // A real ACK stays an ACK; late completion is separately refused after the
            // potentially blocking COMMIT call.
            if self._primary.is_none() {
                self._primary = Some(failure(&error.into(), "completion"));
            }
            self._delivery = "FAILED";
        }
        let pending = std::mem::take(&mut shared.state().controls);
        for (channel, mut cursor) in pending {
            let closed = match channel {
                Channel::Data => self.data(|c| cursor.close(c).map_err(MySQLError::from)),
                Channel::Control => match gate.as_mut() {
                    Some(c) => Ok(cursor.close(c).map_err(MySQLError::from)),
                    None => Err(exec("MYSQL_UNREAD_CONTEXT")),
                },
            };
            if let Err(error) = closed.and_then(|r| r) {
                shared.cleanup_error(failure(&error, "control_close"));
            }
        }
        // Owned connections in reverse registration order: control, then data.
        if let Some(control) = gate.as_mut() {
            control.shutdown();
        }
        if let Some(connection) = self._connection.borrow_mut().as_mut() {
            connection.shutdown();
        }
        drop(gate);
        {
            let mut s = shared.state();
            s.closed = true;
            s.finalizing = false;
            (s.data_socket, s.control_socket) = (None, None);
        }
        if let Some(controller) = self._controller.as_mut() {
            controller.join();
        }
        self._cleanup = if shared.state().cleanup_errors.is_empty() {
            "LOCAL_CLOSED_REMOTE_UNOBSERVED"
        } else {
            "FAILED"
        };
    }

    /// The finish's transaction end on the admitted transaction (Python's `try` body): its
    /// COMMIT_ACK or ROLLBACK_ACK.
    fn _end_transaction(
        &self,
        control: Option<&mut Connection>,
        commit: bool,
    ) -> Result<&'static str, MySQLError> {
        // Check the originally admitted transaction even after a prior failure; cleanup must
        // not act on its replacement.
        let data_same =
            self.data(|c| c.in_transaction() && Some(transport_state(c)) == self._transport)?;
        let Some(control) = control.filter(|c| {
            data_same
                && self._initial_epoch.is_some()
                && self._epoch == self._initial_epoch
                && Some(transport_state(c)) == self._control_transport
        }) else {
            return Err(exec("MYSQL_TRANSACTION_CHANGED"));
        };
        let id = self
            .session_id
            .map_or(Native::None, |id| Native::Int(id.into()));
        let (_, observed) = read_control(
            self,
            control,
            Channel::Control,
            EPOCH_SQL,
            &[id, text(&self._access.user)],
            Control::Cleanup,
        )?;
        if observed.len() != 1 || Some(&observed[0]) != self._initial_epoch.as_ref() {
            return Err(exec("MYSQL_TRANSACTION_CHANGED"));
        }
        // Cancellation and commit publication share the same gate.
        if commit {
            self._checkpoint()?;
        }
        let sql = if commit { "COMMIT" } else { "ROLLBACK" };
        self.data(|c| read_control(self, c, Channel::Data, sql, &[], Control::Cleanup))??;
        Ok(if commit { "COMMIT_ACK" } else { "ROLLBACK_ACK" })
    }

    /// py: line 732
    pub fn close(&mut self) {
        if self.closed() {
            return;
        }
        let won = self._claim_terminal("STOPPED_EARLY");
        if !won && self.terminal() != Some("STOPPED_EARLY") {
            self._finish(false);
            return;
        }
        {
            let mut s = self.shared.state();
            if s.source != "EOF" {
                s.source = "EARLY_CLOSE";
            }
        }
        if !["FAILED", "COMPLETE"].contains(&self._delivery) {
            self._delivery = "INCOMPLETE";
        }
        self._finish(false);
    }

    /// py: line 744
    pub fn __exit__(&mut self, error: Option<&MySQLError>) {
        if let Some(error) = error
            && self._primary.is_none()
        {
            self._primary = Some(failure(error, "consumer"));
            self._delivery = "FAILED";
        }
        self.close();
    }

    /// py: line 752
    #[must_use]
    pub fn assurance(&self) -> Vec<(&'static str, Option<String>)> {
        let q = &self._qualification;
        let s = |v: &str| Some(v.to_owned());
        vec![
            (
                "structural_sources",
                s(if q.is_some() {
                    "CHECKED"
                } else {
                    "NOT_QUALIFIED"
                }),
            ),
            (
                "native_context",
                s(if self._epoch.is_some() {
                    "CAPTURED"
                } else {
                    "NOT_OBSERVED"
                }),
            ),
            (
                "definition_stability",
                q.as_ref().map(|q| q.definition_stability.clone()),
            ),
            ("native_lifetime_protection", s("NOT_DEMONSTRATED")),
            ("premise_compliance", s("NOT_INDEPENDENTLY_VERIFIED")),
            ("attempt", s(&self.attempt)),
            (
                "source_use_end",
                s(
                    if ["COMMIT_ACK", "ROLLBACK_ACK"].contains(&self.transaction()) {
                        "TRANSACTION_ACK"
                    } else {
                        "REMOTE_QUIESCENCE_UNCONFIRMED"
                    },
                ),
            ),
        ]
    }

    /// py: line 767
    #[must_use]
    pub fn outcome(&self) -> ExecutionOutcome {
        let p = self._payloads.as_ref();
        let s = self.shared.state();
        ExecutionOutcome {
            attempt: self.attempt.clone(),
            source: s.source.to_owned(),
            transaction: s.transaction.to_owned(),
            delivery: self._delivery.to_owned(),
            cleanup: self._cleanup.to_owned(),
            rows: p.map_or(0, |p| p.rows),
            batches: p.map_or(0, |p| p.batches),
            bytes: p.map_or(0, |p| p.bytes),
            primary: self._primary.clone(),
            cleanup_failures: s.cleanup_errors.clone(),
            cancel_requested: self.shared.is_set(),
            cancel_sent: s.cancel_sent,
            cancel_observed: s.cancel_observed,
            notes: self._second_run.then_some(SECOND_RUN).into_iter().collect(),
        }
    }
}

impl GuardOwner for MySQLExecution {
    fn _remaining(&self) -> Result<f64, Raised> {
        MySQLExecution::_remaining(self)
    }
    fn cancelled(&self) -> bool {
        self.shared.is_set()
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

impl AdmissionOwner for MySQLExecution {
    fn connection_identity(&self) -> Option<ConnectionIdentity> {
        self.identity()
    }
    fn verify_admission(
        &self,
        admission: &(dyn std::any::Any + Send + Sync),
        requirement: &Arc<RetainedSourceRequirement>,
    ) -> Result<(), Raised> {
        match admission.downcast_ref::<MySQLSourceAdmission>() {
            Some(admission) => admission.verify(self, requirement),
            None => Err(Raised::new(
                "SourceAdmissionError",
                "SOURCE_VECTOR_CONNECTION",
            )),
        }
    }
}

impl CompiledOwner for MySQLExecution {
    fn owner_route(&self) -> &'static str {
        "mysql_rows"
    }
    fn request(&self) -> Arc<ExecutionRequest> {
        self.request.clone()
    }
    fn captured(&self) -> State {
        self._captured.clone()
    }
    fn outcome(&self) -> ExecutionOutcome {
        MySQLExecution::outcome(self)
    }
    fn qualified(&self) -> bool {
        self._qualification.is_some()
    }
    fn context_open(&self) -> bool {
        self.context.is_some()
    }
    fn guard_states(&self) -> Option<Vec<String>> {
        (self.guards.as_ref()).map(|g| g.states().into_iter().map(str::to_owned).collect())
    }
    fn closed(&self) -> bool {
        MySQLExecution::closed(self)
    }
    fn transaction(&self) -> String {
        MySQLExecution::transaction(self).to_owned()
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

impl PremiseOwner for MySQLExecution {
    type Error = MySQLError;
    const FAMILY: &'static str = "mysql";
    fn facts(&mut self, premises: &RelationPremises) -> Result<RelationFacts, MySQLError> {
        mysql_facts(self, premises)
    }
    /// Error 3024 is the statement's own bound, or the wait of [`Control::Scan`]: before the
    /// deadline it sets `premise_scan_bound`, after it `_remaining` records the deadline.
    fn scan(
        &mut self,
        write: &dyn Fn(f64) -> Result<String, Raised>,
    ) -> Result<Vec<Vec<Native>>, MySQLError> {
        let sql = write(self._remaining()?)?;
        let read = |c: &mut Connection| {
            read_control(self, c, Channel::Data, &sql, &[], Control::Scan).map(|(_, rows)| rows)
        };
        let read = self.data(read).and_then(|read| read);
        read.inspect_err(|error| self.again(error))
    }
    fn scans_once(&mut self, premises: &RelationPremises) -> Result<(), MySQLError> {
        scans_once(self, &(premises.namespace.clone(), premises.name.clone()))
    }
    fn again(&mut self, error: &MySQLError) {
        self.premise_scan_bound = error.errno() == Some(3024) && self._remaining().is_ok();
    }
    fn fail(&mut self, premise: FailedPremise) {
        // A failed count of a found duplicate is no failure of the attempt.
        self.premise_scan_bound = false;
        self.failed_premise = Some(premise);
    }
}

impl CheckOwner for MySQLExecution {
    /// A failed SELECT ends no transaction here, so there is nothing to mark.
    fn begin_checks(&mut self) -> Result<(), MySQLError> {
        Ok(())
    }
    /// The SELECT of a rule's statement has the hint of `MYSQL_PINS`, which takes the bound of
    /// [`PremiseOwner::scan`] too: a SELECT reads one hint comment.
    fn check_rows(&mut self, sql: &str, _most: usize) -> Result<Vec<Vec<Native>>, MySQLError> {
        const HINT: &str = "SELECT /*+ ";
        admit_view_reads(self, sql)?;
        self.scan(&|remaining| {
            let (ctes, rest) = statement_select(sql.as_bytes())
                .and_then(|select| sql.split_at_checked(select))
                .and_then(|(ctes, body)| Some((ctes, body.strip_prefix(HINT)?)))
                .ok_or_else(|| Raised::from(ExecutionError::new("EXECUTION_ARTIFACT")))?;
            Ok(format!("{ctes}{HINT}{} {rest}", mysql_bound(remaining)))
        })
    }
    fn resume(&mut self) -> Result<(), MySQLError> {
        self.premise_scan_bound = false;
        self._refresh()
    }
    fn end_checks(&mut self, ran: Result<(), MySQLError>) -> Result<(), MySQLError> {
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
