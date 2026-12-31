//! `tests/test_jobs_runtime.py` (base `c32efdd`): the S17 bounded multi-job runtime (ownership,
//! admission, backpressure and control) through the real coordinator, control thread, worker
//! threads, durable admissions and settlements, publishers, claims, leases and closures, with
//! the independent store verifier.
//!
//! Python's labelled replacements: its SIMULATED_NATIVE_IO owner (a real compiled
//! never-connected owner whose blocking fetch is a Gate woken only by release or by that
//! owner's own `cancel()`) is `Planned` behind the test-only seam `rt::OWNER` (ruling Q2(b):
//! Python patches `rt._owner` and `CaptureSession.stage`). Its plan items are real checked
//! Arrow batches through the real `stage` (Python stages ARROW_FREE_STORAGE_STEP frames and
//! installs the S13/S15 Arrow-free replay and payload steps): positions, claims and
//! acknowledgements are the same; byte sizes are the real chunks'. One plan per generation, as
//! Python's `PLANS`, reached through the unit source's database name.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use pietto_exec::_project::project_execution as ex;
use pietto_exec::_project::project_execution::{
    CompiledOwner, ExecutionFailure, ExecutionFailureBase, ExecutionOutcome, ExecutionRequest,
};
use pietto_exec::_project::project_execution_binding_verification::State;
use pietto_exec::_project::project_execution_postgres::{OwnerError, PostgresExecution};
use pietto_exec::_project::project_execution_reader::{ExecutionPayloads, bind_stored_output};
use pietto_exec::_project::project_execution_source::SourceAdmissions;
use pietto_exec::_project::project_execution_template::ExecutionTemplate;
use pietto_exec::_project::project_guard_runtime::GuardedExecutionRequest;
use pietto_exec::_project::project_refinement_enumeration::{Enumeration, RefinedExecutionRequest};
use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_results::_project::project_arrow_interop::ManagedBatch;
use pietto_results::_project::project_arrow_result::{ArrowResultBinding, Value as Row};
use pyvalue::json::Value as Json;

use super::forge::{self, verify_store};
use crate::_project::project_job_capture::{self as c, CaptureOwner};
use crate::_project::project_job_collection as col;
use crate::_project::project_job_delivery as d;
use crate::_project::project_job_replay as r;
use crate::_project::project_job_runtime as rt;
use crate::_project::project_job_sink as k;
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace::{self as w, JobError, JobResult};

const TIMEOUT: f64 = 60.0;
const ZERO: rt::Vector = rt::Vector {
    connections: 0,
    workers: 0,
    memory: 0,
    durable: 0,
    operations: 0,
};

// --- the simulated native owner (`probe.Gate`, `probe.Plan`, `arrow_free_stage`) -----------

/// `probe.Gate`: a blocking fetch, released explicitly or woken by the owner's own cancel.
#[derive(Default)]
pub(super) struct Gate {
    entered: AtomicBool,
    released: AtomicBool,
}
impl Gate {
    pub(super) fn entered(&self) -> bool {
        wait_for(|| self.entered.load(Ordering::SeqCst), TIMEOUT)
    }
    pub(super) fn release(&self) {
        self.released.store(true, Ordering::SeqCst);
    }
}

#[derive(Clone)]
pub(super) enum Item {
    /// A checked batch of this many rows.
    Rows(usize),
    Gate(Arc<Gate>),
    /// A lost read (the owner's own failure terminal).
    Fail,
}

/// `probe.Plan`: what one capture's simulated owner delivers.
pub(super) struct Plan {
    items: Mutex<VecDeque<Item>>,
    pulled: AtomicUsize,
    /// What each `close()` of the owner does, in order (then: closed).
    cleanup: Mutex<VecDeque<Cleanup>>,
    /// The owner's `close()` calls.
    pub(super) closes: AtomicUsize,
}

/// One owner `close()`: Python's fake `close` that fails, or one that waits for a release.
pub(super) enum Cleanup {
    /// The cleanup fails: the owner stays open (the runtime waits for an explicit resume).
    Fail,
    /// The cleanup blocks until the gate is released, then closes.
    Block(Arc<Gate>),
}

/// `plan`'s owner closes as `steps` say, one step per `close()`.
pub(super) fn cleanup(plan: &Plan, steps: Vec<Cleanup>) {
    *plan.cleanup.lock().unwrap_or_else(PoisonError::into_inner) = steps.into();
}

/// `probe.PLANS`, by the database name of the unit's source.
static PLANS: Mutex<Vec<(String, Arc<Plan>)>> = Mutex::new(Vec::new());

/// The database name of `generation`'s units.
pub(super) fn database(generation: &str) -> String {
    format!("forge_{}", generation.replace('-', "_"))
}

/// `probe.PLANS[generation] = probe.Plan(*items)`.
pub(super) fn plan(generation: &str, items: Vec<Item>) -> Arc<Plan> {
    install();
    let plan = Arc::new(Plan {
        items: Mutex::new(items.into()),
        pulled: AtomicUsize::new(0),
        cleanup: Mutex::new(VecDeque::new()),
        closes: AtomicUsize::new(0),
    });
    let name = database(generation);
    let mut plans = PLANS.lock().unwrap_or_else(PoisonError::into_inner);
    plans.retain(|(held, _)| *held != name);
    plans.push((name, Arc::clone(&plan)));
    plan
}

pub(super) fn rows(n: usize) -> Item {
    Item::Rows(n)
}

fn gate() -> (Arc<Gate>, Item) {
    let gate = Arc::new(Gate::default());
    (Arc::clone(&gate), Item::Gate(gate))
}

/// `probe.arrow_free(monkeypatch)`: the `_owner` seam, once per test binary. A source whose
/// database has no plan keeps the route's own owner (and the forge seam's controlled source).
fn install() {
    let _ = rt::OWNER.set(|owner| {
        let name = match &owner.request.access {
            Access::PostgresAccess(access) => access.database.clone(),
            Access::MySQLAccess(_) => String::new(),
        };
        let planned = (PLANS.lock().unwrap_or_else(PoisonError::into_inner))
            .iter()
            .find(|(held, _)| *held == name)
            .map(|(_, plan)| Arc::clone(plan));
        match planned {
            Some(plan) => std::rc::Rc::new(std::cell::RefCell::new(Planned {
                owner,
                plan,
                payloads: None,
                started: false,
                shut: false,
                unclosed: false,
                closing: None,
            })),
            None => crate::_project::forge_seam::controlled(owner),
        }
    });
}

/// `probe.close_owner`'s fields (SYNTHETIC_CLOSED_OWNER).
struct Close {
    source: &'static str,
    transaction: &'static str,
    delivery: &'static str,
    primary: Option<(&'static str, &'static str)>,
    cancel: (bool, bool, bool),
}
const EOF: Close = Close {
    source: "EOF",
    transaction: "COMMIT_ACK",
    delivery: "COMPLETE",
    primary: None,
    cancel: (false, false, false),
};

/// SIMULATED_NATIVE_IO: a real compiled, never-connected `PostgresExecution` (open builds the
/// stored output's producer, no connection) whose fetch follows its generation's plan.
struct Planned {
    owner: PostgresExecution,
    plan: Arc<Plan>,
    payloads: Option<ExecutionPayloads>,
    started: bool,
    shut: bool,
    /// A failed cleanup left the owner open.
    unclosed: bool,
    closing: Option<Close>,
}

impl Planned {
    fn states(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        let cleanup = if self.shut { "CLOSED" } else { "NOT_STARTED" };
        match (&self.closing, self.started) {
            (Some(c), _) => (c.source, c.transaction, c.delivery, "CLOSED"),
            (None, true) => ("READING", "OPEN", "OPEN", cleanup),
            (None, false) => ("NOT_STARTED", "NOT_STARTED", "NOT_STARTED", cleanup),
        }
    }
    /// `_cancelled(session, sent)`: the owner's terminal after an observed native cancellation.
    fn cancelled(&mut self) -> JobError {
        self.closing = Some(Close {
            source: "FAILED",
            transaction: "ROLLBACK_ACK",
            delivery: "FAILED",
            primary: Some(("read", "QueryCanceled")),
            cancel: (true, false, true),
        });
        JobError::store("SIMULATED_NATIVE_CANCELED")
    }
}

fn failure((phase, kind): (&str, &str)) -> ExecutionFailure {
    ExecutionFailure::ExecutionFailureBase(Arc::new(ExecutionFailureBase {
        phase: phase.to_owned(),
        kind: kind.to_owned(),
        sqlstate: None,
        detail: None,
    }))
}

impl CompiledOwner for Planned {
    fn owner_route(&self) -> &'static str {
        "postgres_rows"
    }
    fn request(&self) -> Arc<ExecutionRequest> {
        self.owner.request.clone()
    }
    fn captured(&self) -> State {
        CompiledOwner::captured(&self.owner)
    }
    fn outcome(&self) -> ExecutionOutcome {
        let real = self.owner.outcome();
        let (source, transaction, delivery, cleanup) = self.states();
        let (rows, batches, bytes) = self
            .payloads
            .as_ref()
            .map_or((0, 0, 0), |p| (p.rows, p.batches, p.bytes));
        let mut outcome = ExecutionOutcome {
            source: source.to_owned(),
            transaction: transaction.to_owned(),
            delivery: delivery.to_owned(),
            cleanup: cleanup.to_owned(),
            rows,
            batches,
            bytes,
            ..real
        };
        if let Some(close) = &self.closing {
            outcome.primary = close.primary.map(failure);
            (
                outcome.cancel_requested,
                outcome.cancel_sent,
                outcome.cancel_observed,
            ) = close.cancel;
        }
        outcome
    }
    fn qualified(&self) -> bool {
        self.started
    }
    fn context_open(&self) -> bool {
        self.started
    }
    fn guard_states(&self) -> Option<Vec<String>> {
        None
    }
    fn closed(&self) -> bool {
        !self.unclosed && (self.shut || self.closing.is_some())
    }
    fn transaction(&self) -> String {
        self.states().1.to_owned()
    }
    fn guarded_request(&self) -> Option<Arc<GuardedExecutionRequest>> {
        self.owner.guarded_request.clone()
    }
    fn refined_request(&self) -> Option<Arc<RefinedExecutionRequest>> {
        self.owner.refined_request.clone()
    }
    fn source_admissions(&self) -> Option<Arc<SourceAdmissions>> {
        self.owner.source_admissions.clone()
    }
}

impl CaptureOwner for Planned {
    fn payloads(&self) -> Option<(i64, i64, Arc<ArrowResultBinding>)> {
        (self.payloads.as_ref()).map(|p| (p.rows, p.batches, Arc::clone(&p.binding)))
    }
    /// `arrow_free_stage`'s fetch: a Gate blocks until released or the owner's own cancel
    /// event is set; "FAIL" is a lost read; a count is one checked batch of that many rows.
    fn next_batch(&mut self) -> JobResult<Option<ManagedBatch>> {
        if self.closed() {
            return Ok(None);
        }
        let control = self.owner.control();
        loop {
            if control.is_set() {
                return Err(self.cancelled());
            }
            let item = (self
                .plan
                .items
                .lock()
                .unwrap_or_else(PoisonError::into_inner))
            .front()
            .cloned();
            let Some(item) = item else {
                self.closing = Some(EOF);
                return Ok(None);
            };
            if let Item::Gate(gate) = &item {
                gate.entered.store(true, Ordering::SeqCst);
                while !gate.released.load(Ordering::SeqCst) {
                    if control.is_set() {
                        return Err(self.cancelled());
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                (self
                    .plan
                    .items
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner))
                .pop_front();
                continue;
            }
            (self
                .plan
                .items
                .lock()
                .unwrap_or_else(PoisonError::into_inner))
            .pop_front();
            self.plan.pulled.fetch_add(1, Ordering::SeqCst);
            let Item::Rows(n) = item else {
                self.closing = Some(Close {
                    source: "FAILED",
                    transaction: "ROLLBACK_ACK",
                    delivery: "FAILED",
                    primary: Some(("read", "SimulatedReadError")),
                    cancel: (false, false, false),
                });
                return Err(JobError::store("SIMULATED_NATIVE_FAILURE"));
            };
            let row = || Row::Tuple(vec![Row::Int(2.into()), Row::Int(3.into())]);
            let payloads = self.payloads.as_mut().expect("opened");
            let batch = payloads.accept(&vec![row(); n]).map_err(OwnerError::from)?;
            return Ok(Some(batch));
        }
    }
    fn enumeration(&self) -> Option<Arc<Enumeration>> {
        None
    }
    /// The patched `open`: the stored output's producer, no connection.
    fn open(&mut self) -> JobResult<()> {
        if self.closed() || self.started {
            return Err(JobError::store("FORGE_SOURCE_REUSE"));
        }
        let request = &self.owner.request;
        let output = (request.output.as_ref()).ok_or_else(|| JobError::store("FORGE_OUTPUT"))?;
        let producer = bind_stored_output(output, &request.route).map_err(OwnerError::from)?;
        let payloads =
            ExecutionPayloads::new(request, None, Some(producer)).map_err(OwnerError::from)?;
        self.payloads = Some(payloads);
        self.started = true;
        Ok(())
    }
    fn close(&mut self) {
        self.plan.closes.fetch_add(1, Ordering::SeqCst);
        let step = (self.plan.cleanup.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        match step {
            Some(Cleanup::Fail) => {
                self.unclosed = true;
                return;
            }
            Some(Cleanup::Block(gate)) => {
                gate.entered.store(true, Ordering::SeqCst);
                while !gate.released.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            None => {}
        }
        self.unclosed = false;
        self.shut = true;
    }
}

// --- the fixture and probe helpers -----------------------------------------------------------

/// The `setup` fixture's namespace; its runtimes are closed and its workspace closed on drop.
pub(super) struct X {
    pub(super) store: forge::Store,
    root: PathBuf,
    runtimes: Mutex<Vec<Arc<rt::Runtime>>>,
}
impl Drop for X {
    fn drop(&mut self) {
        for runtime in self
            .runtimes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
        {
            runtime.close(30.0);
        }
        let _ = self.store.workspace.close();
        w::fault::clear(&self.store.workspace.root);
    }
}

/// `setup`: a v8 store over the small bundle template (its publisher closed), or None where
/// the host's storage is not qualified.
pub(super) fn setup(tag: &str) -> Option<X> {
    setup_with(tag, w::DEFAULT_BUDGET)
}

fn setup_with(tag: &str, budget: i64) -> Option<X> {
    setup_over(tag, budget, &forge::small().template, w::FORMAT_V8)
}

fn setup_over(
    tag: &str,
    budget: i64,
    template: &Arc<ExecutionTemplate>,
    format: &str,
) -> Option<X> {
    let root = forge::scratch(tag);
    if !forge::qualified(&root) {
        return None;
    }
    // Python's fixture skips without the pinned extras; here they are the shell's answer.
    let _ = ex::PIN_CHECK.set(|_, _, _| Ok(()));
    let workspace =
        forge::create_workspace(&root.join("workspace"), budget, format).expect("create");
    let job = forge::text(
        &s::register_job(&workspace, template, &forge::op()).expect("job"),
        "job",
    );
    let publisher = s::claim_publisher(&workspace, &job, &forge::op()).expect("publisher");
    let binding = forge::bind(template, &[PyValue::Int(1.into())]);
    let result = s::register_binding(&publisher, &binding, &forge::op()).expect("binding");
    let record = forge::text(&result, "binding");
    let generation = forge::generation(&publisher, &record, &binding);
    publisher.close().expect("close");
    let store = forge::Store {
        workspace,
        job,
        publisher,
        binding,
        record,
        generation,
    };
    Some(X {
        store,
        root,
        runtimes: Mutex::new(Vec::new()),
    })
}

/// `probe.open_runtime(x, **policy)`.
fn open_runtime(x: &X, policy: rt::Policy) -> JobResult<Arc<rt::Runtime>> {
    let workspace = &x.store.workspace;
    rt::open_runtime(
        &workspace.root,
        &workspace.identity,
        &policy,
        w::Number::Float(5.0),
    )
}

/// `runtime(x, **policy)`: opened and closed by the fixture.
pub(super) fn runtime(x: &X, policy: rt::Policy) -> Arc<rt::Runtime> {
    let opened = open_runtime(x, policy).expect("open_runtime");
    (x.runtimes.lock().unwrap_or_else(PoisonError::into_inner)).push(Arc::clone(&opened));
    opened
}

pub(super) fn policy() -> rt::Policy {
    rt::Policy::default()
}

/// `job(x)`: another job (its publisher closed) with one generation.
fn job(x: &X) -> (String, String) {
    let (workspace, template) = (&x.store.workspace, &forge::small().template);
    let other = forge::text(
        &s::register_job(workspace, template, &forge::op()).expect("job"),
        "job",
    );
    let publisher = s::claim_publisher(workspace, &other, &forge::op()).expect("publisher");
    let binding = forge::bind(template, &[PyValue::Int(1.into())]);
    let result = s::register_binding(&publisher, &binding, &forge::op()).expect("binding");
    let generation = forge::generation(&publisher, &forge::text(&result, "binding"), &binding);
    publisher.close().expect("close");
    (other, generation)
}

/// `probe.source()` over `generation`'s planned database.
fn source(generation: &str, batch_rows: i64) -> Arc<rt::NativeSource> {
    Arc::new(rt::NativeSource {
        route: "postgres_rows".to_owned(),
        access: Access::PostgresAccess(Arc::new(ex::PostgresAccess {
            host: "127.0.0.1".to_owned(),
            port: 9,
            database: database(generation),
            user: "pietto_query".to_owned(),
            password: "pw".to_owned(),
            sslmode: "disable".to_owned(),
            ca_file: None,
        })),
        verify: pietto_exec::_project::project_execution::Verify::Trust,
        schemas: vec!["public".to_owned(), "pg_catalog".to_owned()],
        limits: ex::ExecutionLimits {
            batch_rows,
            seconds: 600.0,
            ..ex::ExecutionLimits::default()
        },
        isolation: "stable".to_owned(),
        refinement: None,
        live_r2: None,
        witness: None,
        clock: None,
        supported: forge::supported().clone(),
    })
}

fn trust(pin: &str) -> rt::Trust {
    let built = &forge::small().built;
    rt::Trust {
        pin: pin.to_owned(),
        producer: built.producer.clone(),
        compatibility: built.compatibility.clone(),
        supported: forge::supported().clone(),
    }
}

/// `probe.unit(x, mode, generation, job)` (the fixture's own job and generation for None).
fn unit_of(x: &X, mode: &str, at: Option<(&str, &str)>) -> rt::Unit {
    let (generation, job) = at.unwrap_or((&x.store.generation, &x.store.job));
    let workspace = &x.store.workspace;
    let pin = forge::small().built.pin.clone();
    let base = rt::Unit {
        values: vec![PyValue::Int(1.into())],
        seconds: 600,
        ..rt::Unit::new(
            mode,
            &workspace.root,
            &workspace.identity,
            job,
            generation,
            Some(trust(&pin)),
        )
    };
    if matches!(mode, "CAPTURE" | "RELAY" | "RECOVER") {
        return rt::Unit {
            source: Some(source(generation, 2)),
            durable: 4 * 1024 * 1024,
            operations: 4096,
            ..base
        };
    }
    base
}

pub(super) fn unit(x: &X, mode: &str) -> Arc<rt::Unit> {
    Arc::new(unit_of(x, mode, None))
}

fn unit_at(x: &X, mode: &str, generation: &str, job: &str) -> Arc<rt::Unit> {
    Arc::new(unit_of(x, mode, Some((generation, job))))
}

pub(super) fn wait_for(mut predicate: impl FnMut() -> bool, seconds: f64) -> bool {
    let deadline = Instant::now() + Duration::from_secs_f64(seconds);
    while Instant::now() < deadline {
        if predicate() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

/// `time.monotonic_ns()`, the clock of the runtime's events.
fn monotonic_ns() -> i64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    now.tv_sec * 1_000_000_000 + now.tv_nsec
}

fn events(state: &rt::UnitState, kind: &str) -> Vec<i64> {
    (state.events.iter())
        .filter(|(_, k)| k == kind)
        .map(|(t, _)| *t)
        .collect()
}

fn kinds(state: &rt::UnitState) -> Vec<&str> {
    state.events.iter().map(|(_, k)| k.as_str()).collect()
}

fn counter(state: &rt::UnitState, name: &str) -> i64 {
    (state.counters.iter())
        .find(|(n, _)| n == name)
        .map(|(_, v)| *v)
        .unwrap_or_else(|| panic!("KeyError: {name:?} in {:?}", state.counters))
}

fn index(order: &[&str], kind: &str) -> usize {
    (order.iter().position(|k| *k == kind)).unwrap_or_else(|| panic!("{kind} not in {order:?}"))
}

/// `terminal(runtime, handle)`.
#[track_caller]
fn terminal(opened: &rt::Runtime, handle: &str) -> rt::UnitState {
    let state = opened.wait(handle, TIMEOUT).expect("wait");
    assert!(state.terminal.is_some(), "{state:?}");
    state
}

fn terminal_of(state: &rt::UnitState) -> &str {
    state.terminal.as_deref().unwrap_or("")
}

/// `probe.rows(workspace, "SELECT count(*) ...")`.
fn count(workspace: &w::Workspace, sql: &str, args: &[&str]) -> i64 {
    super::common::scalar(workspace, sql, args)
}

fn record(x: &X, job: &str) -> s::JobRecord {
    s::job_record(&x.store.workspace, job).expect("job_record")
}

/// `probe.outcome(record.attempts[0])[name]`.
fn outcome(record: &s::JobRecord, name: &str) -> Json {
    let outcome = record.attempts[0].outcome.as_ref().expect("an outcome");
    (outcome.iter())
        .find(|(key, _)| key.as_str() == Some(name))
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| panic!("KeyError: {name}"))
}

fn verified(x: &X) -> std::collections::BTreeMap<&'static str, i64> {
    verify_store(&x.store.workspace).expect("verify_store")
}

#[track_caller]
pub(super) fn raises<T: std::fmt::Debug>(result: JobResult<T>, pattern: &str) {
    forge::raises_store(result, pattern);
}

// --- ownership -------------------------------------------------------------------------------

/// tests/test_jobs_runtime.py::test_one_coordinating_incarnation_per_workspace
#[test]
fn test_one_coordinating_incarnation_per_workspace() {
    let Some(x) = setup("rt-one") else {
        return;
    };
    let first = runtime(&x, policy());
    raises(open_runtime(&x, policy()), "RUNTIME_BUSY");
    assert_eq!(first.close(60.0).unjoined, Vec::<String>::new());
    let second = runtime(&x, policy());
    assert_eq!((first.owner.epoch, second.owner.epoch), (1, 2));
    let rows: Vec<(i64, String)> = w::read(&x.store.workspace, |c| {
        let mut statement = c.prepare("SELECT epoch, instance, policy FROM runtime_owner")?;
        let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
    .expect("rows");
    assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), [1, 2]);
    assert_ne!(rows[0].1, rows[1].1);
    raises(second.owner.__reduce_ex__(), "RUNTIME_OWNER_COPY");
}

/// tests/test_jobs_runtime.py::test_policy_and_unit_bounds_refuse_explicitly
#[test]
fn test_policy_and_unit_bounds_refuse_explicitly() {
    let Some(x) = setup("rt-bounds") else {
        return;
    };
    for bad in [
        rt::Policy {
            workers: 0,
            ..policy()
        },
        rt::Policy {
            connections: 9,
            ..policy()
        },
        rt::Policy {
            memory: 1,
            ..policy()
        },
        rt::Policy {
            queue: 65,
            ..policy()
        },
    ] {
        raises(open_runtime(&x, bad), "RUNTIME_POLICY");
    }
    let opened = runtime(
        &x,
        rt::Policy {
            queue: 1,
            connections: 1,
            workers: 1,
            ..policy()
        },
    );
    let huge = rt::Unit {
        durable: 1 << 40,
        ..unit_of(&x, "CAPTURE", None)
    };
    raises(opened.submit(Arc::new(huge)), "RUNTIME_UNIT_BOUND");
    let replay = rt::Unit {
        durable: 1,
        ..unit_of(&x, "REPLAY", None)
    };
    raises(opened.submit(Arc::new(replay)), "RUNTIME_UNIT_BOUND");
    let (held, item) = gate();
    plan(&x.store.generation, vec![item]);
    let first = opened.submit(unit(&x, "CAPTURE")).expect("submit");
    assert!(held.entered());
    let (other, generation) = job(&x);
    plan(&generation, vec![rows(1)]);
    opened
        .submit(unit_at(&x, "CAPTURE", &generation, &other))
        .expect("submit");
    raises(
        opened.submit(unit_at(&x, "CAPTURE", &generation, &other)),
        "RUNTIME_QUEUE_FULL",
    );
    held.release();
    assert_eq!(
        terminal(&opened, &first).terminal.as_deref(),
        Some("COMPLETED")
    );
}

/// Q17: a worker loads its job by compiling the job's query, so it has the stack that a command
/// compiles a query on.
#[test]
fn a_worker_loads_a_job_of_a_deep_query() {
    let run = || {
        let deep = "where id > 1".to_owned() + &" and other is None".repeat(200);
        let built = forge::compiled_template(&forge::SMALL_SOURCE.replace("where id > 1", &deep));
        let Some(x) = setup_over("rt-deep", w::DEFAULT_BUDGET, &built.template, w::FORMAT_V8)
        else {
            return;
        };
        plan(&x.store.generation, vec![rows(1)]);
        let unit = rt::Unit {
            trust: Some(rt::Trust {
                pin: built.built.pin.clone(),
                producer: built.built.producer.clone(),
                ..trust("")
            }),
            ..unit_of(&x, "CAPTURE", None)
        };
        let opened = runtime(&x, policy());
        let handle = opened.submit(Arc::new(unit)).expect("submit");
        assert_eq!(terminal_of(&terminal(&opened, &handle)), "COMPLETED");
    };
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(rt::WORKER_STACK_BYTES);
        let thread = thread.spawn_scoped(scope, run).expect("a thread");
        assert!(thread.join().is_ok());
    });
    assert_eq!(
        rt::WORKER_STACK_BYTES,
        pietto_cli_core::cli::COMMAND_STACK_BYTES
    );
}

/// A limit of the address space counts a whole stack. A save has three at once: the command's,
/// the control thread's and its worker's. Each thread that starts has a heap, and one that would
/// not is refused.
#[cfg(target_os = "linux")]
#[test]
fn threads_that_start_in_a_limited_address_space_have_a_heap() {
    use rustix::process::{Resource, Rlimit, setrlimit};
    use std::sync::RwLock;
    const CASE: &str = "PIETTO_TEST_ADDRESS_SPACE";
    let Ok(case) = std::env::var(CASE) else {
        // The limit holds for a whole process, so each case has its own.
        let (_, module) = module_path!().split_once("::").expect("a module");
        for case in ["400 0", "560 1", "1700 3"] {
            let done = std::process::Command::new(std::env::current_exe().expect("test binary"))
                .env(CASE, case)
                .args(["--exact", "--nocapture"])
                .arg(format!(
                    "{module}::threads_that_start_in_a_limited_address_space_have_a_heap"
                ))
                .output()
                .expect("a child process");
            let said = String::from_utf8_lossy(&done.stdout);
            assert!(said.contains("1 passed"), "{case}: {done:?}");
        }
        return;
    };
    let numbers = case.split(' ').map(|number| number.parse().expect("MiB"));
    let [room, expected] = numbers.collect::<Vec<u64>>()[..] else {
        panic!("{case}");
    };
    let status = std::fs::read_to_string("/proc/self/status").expect("status");
    let (_, size) = status.split_once("VmSize:").expect("VmSize");
    let size: u64 = (size.split_whitespace().next()).map_or(0, |kib| kib.parse().expect("KiB"));
    let limit = Some((size << 10) + (room << 20));
    let limit = Rlimit {
        current: limit,
        maximum: limit,
    };
    setrlimit(Resource::As, limit).expect("a limit");
    let all = Arc::new(RwLock::new(()));
    let held = all.write().expect("the lock");
    let start = |_| {
        let all = Arc::clone(&all);
        rt::_start("worker".to_owned(), "", move || {
            std::hint::black_box((0..40_000_u32).map(Box::new).collect::<Vec<_>>());
            drop(all.read());
        })
        .ok()
    };
    let started: Vec<_> = (0..3).filter_map(start).collect();
    assert_eq!(started.len() as u64, expected);
    drop(held);
    for worker in started {
        worker.join().expect("the worker ends");
    }
}

// --- overlap, isolation, same-job conflict ---------------------------------------------------

/// tests/test_jobs_runtime.py::test_distinct_jobs_overlap_and_same_job_conflicts
#[test]
fn test_distinct_jobs_overlap_and_same_job_conflicts() {
    let Some(x) = setup("rt-overlap") else {
        return;
    };
    let opened = runtime(
        &x,
        rt::Policy {
            workers: 3,
            connections: 3,
            ..policy()
        },
    );
    let (other, generation) = job(&x);
    let ((g0, i0), (g1, i1)) = (gate(), gate());
    plan(&x.store.generation, vec![rows(2), i0, rows(2), rows(2)]);
    plan(&generation, vec![rows(1), i1, rows(1)]);
    let a = opened.submit(unit(&x, "CAPTURE")).expect("submit");
    let b = opened
        .submit(unit_at(&x, "CAPTURE", &generation, &other))
        .expect("submit");
    assert!(g0.entered() && g1.entered());
    // Both jobs hold real progress at once: each published its first chunk.
    assert!(!opened.query(&a).expect("a").counters.is_empty());
    assert!(!opened.query(&b).expect("b").counters.is_empty());
    // A second unit of job A meets the real per-job publisher lock.
    let conflict = opened.submit(unit(&x, "CAPTURE")).expect("submit");
    let state = terminal(&opened, &conflict);
    assert_eq!(terminal_of(&state), "FAILED");
    assert!(
        state
            .failure
            .as_deref()
            .unwrap_or("")
            .contains("PUBLISHER_BUSY"),
        "{state:?}"
    );
    assert_eq!(state.settlement, "RELEASED");
    g0.release();
    g1.release();
    let (first, second) = (terminal(&opened, &a), terminal(&opened, &b));
    assert_eq!(
        (terminal_of(&first), terminal_of(&second)),
        ("COMPLETED", "COMPLETED")
    );
    assert_eq!((counter(&first, "rows"), counter(&second, "rows")), (6, 2));
    // Overlap: B's first chunk landed before A finished and vice versa.
    let (a_done, b_done) = (
        events(&first, "TERMINAL:COMPLETED")[0],
        events(&second, "TERMINAL:COMPLETED")[0],
    );
    let (a_step, b_step) = (
        events(&first, "STEPPING")[0],
        events(&second, "STEPPING")[0],
    );
    assert!(a_step < b_done && b_step < a_done);
    let counts = verified(&x);
    assert_eq!((counts["admissions"], counts["settlements"]), (3, 3));
    assert_eq!(counts["claims"], 5);
}

/// tests/test_jobs_runtime.py::test_failed_startup_is_isolated_and_settled
#[test]
fn test_failed_startup_is_isolated_and_settled() {
    let Some(x) = setup("rt-startup") else {
        return;
    };
    let opened = runtime(&x, policy());
    let (other, generation) = job(&x);
    plan(&generation, vec![rows(1), rows(1)]);
    let bad = rt::Unit {
        trust: Some(trust(&"0".repeat(64))),
        ..unit_of(&x, "CAPTURE", None)
    };
    let failed = opened.submit(Arc::new(bad)).expect("submit");
    let good = opened
        .submit(unit_at(&x, "CAPTURE", &generation, &other))
        .expect("submit");
    let state = terminal(&opened, &failed);
    assert_eq!(terminal_of(&state), "FAILED");
    assert!(
        state
            .failure
            .as_deref()
            .unwrap_or("")
            .contains("JOB_TRUST_INPUT"),
        "{state:?}"
    );
    assert_eq!(state.settlement, "RELEASED");
    assert_eq!(terminal_of(&terminal(&opened, &good)), "COMPLETED");
    let held = record(&x, &x.store.job);
    assert!(held.attempts.is_empty() && held.state == "ACTIVE");
    verified(&x);
}

// --- admission races, rollback, settlement and ambiguity -------------------------------------

/// `race(x, opened, unit_of)`: two threads take the last unit of one resource at once.
fn race(
    x: &X,
    opened: &Arc<rt::Runtime>,
    unit_for: impl Fn(&str) -> rt::Unit,
) -> (Vec<Arc<rt::Admission>>, Vec<String>) {
    let (other, _generation) = job(x);
    let barrier = std::sync::Barrier::new(2);
    let results: Vec<JobResult<Arc<rt::Admission>>> = std::thread::scope(|scope| {
        let takers: Vec<_> = [x.store.job.clone(), other]
            .into_iter()
            .map(|job| {
                let wanted = Arc::new(unit_for(&job));
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    opened.grant(&job, wanted)
                })
            })
            .collect();
        takers
            .into_iter()
            .map(|t| t.join().expect("taker"))
            .collect()
    });
    let (mut won, mut lost) = (Vec::new(), Vec::new());
    for result in results {
        match result {
            Ok(admission) => won.push(admission),
            Err(JobError::Store(error)) => lost.push(error.0),
            Err(other) => panic!("{other:?}"),
        }
    }
    for admission in &won {
        opened.release(admission).expect("release");
    }
    (won, lost)
}

/// tests/test_jobs_runtime.py::test_last_connection_race_has_one_winner
#[test]
fn test_last_connection_race_has_one_winner() {
    let Some(x) = setup("rt-race-conn") else {
        return;
    };
    let opened = runtime(
        &x,
        rt::Policy {
            connections: 1,
            ..policy()
        },
    );
    let at = |j: &str| unit_of(&x, "CAPTURE", Some((&x.store.generation, j)));
    let (won, lost) = race(&x, &opened, at);
    assert_eq!(won.len(), 1);
    assert_eq!(lost, ["RUNTIME_CAPACITY:connections"]);
}

/// tests/test_jobs_runtime.py::test_last_durable_credit_race_is_atomic_in_sqlite
#[test]
fn test_last_durable_credit_race_is_atomic_in_sqlite() {
    let Some(x) = setup("rt-race-durable") else {
        return;
    };
    // In-memory bounds admit both; only the durable check can refuse one: two reservations
    // that each fit a stale observation never both commit.
    let budget = x.store.workspace.budget;
    let opened = runtime(
        &x,
        rt::Policy {
            connections: 2,
            durable: budget - w::CONTROL_RESERVE,
            ..policy()
        },
    );
    let metadata = w::metadata_bytes(&x.store.workspace).expect("metadata_bytes");
    let spare = budget - metadata - w::CONTROL_RESERVE - 65536;
    let half = spare / 2 + 1;
    let at = |j: &str| rt::Unit {
        durable: half,
        ..unit_of(&x, "CAPTURE", Some((&x.store.generation, j)))
    };
    let (won, lost) = race(&x, &opened, at);
    assert_eq!(won.len(), 1);
    assert_eq!(lost, ["WORKSPACE_BUDGET"]);
    assert_eq!(opened._used(), ZERO);
}

/// tests/test_jobs_runtime.py::test_partial_failure_rolls_back_the_whole_vector
#[test]
fn test_partial_failure_rolls_back_the_whole_vector() {
    let Some(x) = setup("rt-rollback") else {
        return;
    };
    let opened = runtime(
        &x,
        rt::Policy {
            connections: 1,
            ..policy()
        },
    );
    let unknown = format!("job-{}", "0".repeat(32));
    raises(opened.grant(&unknown, unit(&x, "CAPTURE")), "JOB_UNKNOWN");
    assert_eq!(opened._used(), ZERO);
    let granted = opened
        .grant(&x.store.job, unit(&x, "CAPTURE"))
        .expect("grant");
    let first = opened.release(&granted).expect("release");
    let again = rt::settle(&x.store.workspace, &opened.owner, &granted.identity).expect("settle");
    assert_eq!(first, again);
    assert_eq!(
        first.settlement,
        Some((opened.owner.epoch, "RELEASED".to_owned(), 0))
    );
    let settled = count(
        &x.store.workspace,
        "SELECT count(*) FROM admission_settlement",
        &[],
    );
    assert_eq!(settled, 1);
    assert_eq!(opened._used(), ZERO);
}

// --- backpressure ----------------------------------------------------------------------------

/// `s15.sink(x.root / "sink")`, closed.
fn sink(x: &X) -> k::Sink {
    sink_of(x, w::DEFAULT_BUDGET)
}

fn sink_of(x: &X, budget: i64) -> k::Sink {
    let root = x.root.join("sink");
    let handle = k::create_sink(
        root.to_str().expect("UTF-8"),
        "s15.reference",
        1,
        86400,
        budget,
        w::Number::Float(5.0),
    )
    .expect("create_sink");
    handle.close().expect("close");
    handle
}

/// `sink_target(handle)`.
fn sink_target(handle: &k::Sink) -> Arc<rt::SinkTarget> {
    Arc::new(rt::SinkTarget {
        root: handle.root.clone(),
        identity: handle.identity.clone(),
        namespace: handle.namespace.clone(),
        epoch: handle.epoch,
        retention: handle.retention.clone(),
        busy_seconds: 0.2,
        budget_bytes: None,
    })
}

/// A connection of this process's SQLite copy, admitted as such (R-W9-39), and its claim,
/// which outlives it (fields drop in order).
struct SinkLock {
    connection: rusqlite::Connection,
    _held: pietto_drivers::in_process::Held,
}

/// `sqlite3.connect(root + "/sink.sqlite", isolation_level=None, timeout=5)` holding
/// `BEGIN IMMEDIATE`: the sink is busy.
fn lock_sink(handle: &k::Sink) -> SinkLock {
    let lock = beside(handle);
    (lock.connection.execute_batch("BEGIN IMMEDIATE")).expect("BEGIN IMMEDIATE");
    lock
}

/// A second connection to the sink's database.
fn beside(handle: &k::Sink) -> SinkLock {
    let path = format!("{}/sink.sqlite", handle.root);
    let held = pietto_drivers::in_process::admit(std::path::Path::new(&path)).expect("admit");
    let connection = rusqlite::Connection::open(&path).expect("open");
    connection
        .busy_timeout(Duration::from_secs(5))
        .expect("timeout");
    SinkLock {
        connection,
        _held: held,
    }
}

fn relay_unit(x: &X, handle: &k::Sink) -> Arc<rt::Unit> {
    Arc::new(rt::Unit {
        sink: Some(sink_target(handle)),
        rows: 2,
        ..unit_of(x, "RELAY", None)
    })
}

/// tests/test_jobs_runtime.py::test_relay_stops_at_a_fixed_high_water_while_others_progress
#[test]
fn test_relay_stops_at_a_fixed_high_water_while_others_progress() {
    let Some(x) = setup("rt-high-water") else {
        return;
    };
    let opened = runtime(
        &x,
        rt::Policy {
            workers: 3,
            connections: 3,
            ..policy()
        },
    );
    let handle = sink(&x);
    let planned = plan(
        &x.store.generation,
        vec![rows(2), rows(2), rows(2), rows(2)],
    );
    // The sink is busy: every submit waits, then UNKNOWN.
    let lock = lock_sink(&handle);
    let relay = opened.submit(relay_unit(&x, &handle)).expect("submit");
    let state = opened
        .wait_activity(&relay, "WAITING_FOR_DOWNSTREAM", TIMEOUT)
        .expect("wait");
    assert_eq!(
        state.activity.as_deref(),
        Some("WAITING_FOR_DOWNSTREAM"),
        "{state:?}"
    );
    let pulled = planned.pulled.load(Ordering::SeqCst);
    // Another job progresses to completion while the relay is stalled.
    let (other, generation) = job(&x);
    plan(&generation, vec![rows(1), rows(1), rows(1)]);
    let progress = opened
        .submit(unit_at(&x, "CAPTURE", &generation, &other))
        .expect("submit");
    assert_eq!(terminal_of(&terminal(&opened, &progress)), "COMPLETED");
    std::thread::sleep(Duration::from_millis(500));
    let still = opened.query(&relay).expect("query");
    assert_eq!(still.activity.as_deref(), Some("WAITING_FOR_DOWNSTREAM"));
    assert_eq!((planned.pulled.load(Ordering::SeqCst), pulled), (1, 1));
    assert_eq!(
        (
            counter(&still, "observed_peak"),
            counter(&state, "observed_peak")
        ),
        (2, 2)
    );
    let generation_sql = "SELECT count(*) FROM chunk_claim WHERE generation = ?";
    assert_eq!(
        count(&x.store.workspace, generation_sql, &[&x.store.generation]),
        1
    );
    // No acknowledgement and no local sink confirmation was invented.
    assert_eq!(
        count(
            &x.store.workspace,
            "SELECT count(*) FROM sink_observation",
            &[]
        ),
        0
    );
    assert_eq!(
        count(
            &x.store.workspace,
            "SELECT count(*) FROM acknowledgement",
            &[]
        ),
        0
    );
    lock.connection.execute_batch("ROLLBACK").expect("ROLLBACK");
    drop(lock);
    opened.resume(&relay).expect("resume");
    let done = terminal(&opened, &relay);
    assert_eq!(terminal_of(&done), "COMPLETED", "{done:?}");
    let positions: Vec<i64> = w::read(&x.store.workspace, |c| {
        let mut statement = c.prepare("SELECT position FROM sink_observation ORDER BY position")?;
        let rows = statement.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
    .expect("positions");
    assert_eq!(positions, (0..8).collect::<Vec<_>>());
    let reopened =
        k::open_sink(&handle.root, &handle.identity, w::Number::Float(5.0)).expect("open");
    let effects: Vec<i64> = {
        let connection = reopened.r#use().expect("use");
        let mut statement = connection
            .prepare("SELECT position FROM effect ORDER BY workspace, generation, position")
            .expect("prepare");
        let rows = statement.query_map([], |r| r.get(0)).expect("query");
        rows.collect::<Result<Vec<_>, _>>().expect("rows")
    };
    assert_eq!(effects, (0..8).collect::<Vec<_>>());
    reopened.close().expect("close");
    verified(&x);
}

/// tests/test_jobs_runtime.py::test_replay_waits_for_an_explicit_ack_only
#[test]
fn test_replay_waits_for_an_explicit_ack_only() {
    let Some(x) = setup("rt-replay-ack") else {
        return;
    };
    let opened = runtime(&x, policy());
    plan(&x.store.generation, vec![rows(2), rows(1)]);
    let captured = opened.submit(unit(&x, "CAPTURE")).expect("submit");
    assert_eq!(terminal_of(&terminal(&opened, &captured)), "COMPLETED");
    let snapshot =
        c::checkpoint_snapshot(&x.store.workspace, &x.store.job, &x.store.generation, None)
            .expect("checkpoint_snapshot");
    let replay = opened
        .submit(Arc::new(rt::Unit {
            checkpoint: snapshot.checkpoint.clone(),
            extent: snapshot.frontier,
            rows: 2,
            batch_rows: 2,
            ..unit_of(&x, "REPLAY", None)
        }))
        .expect("submit");
    let first = opened
        .take(&replay, TIMEOUT)
        .expect("take")
        .expect("a delivery");
    assert_eq!((first.start, first.stop), (0, 2));
    let waiting = opened
        .wait_activity(&replay, "WAITING_FOR_DOWNSTREAM", TIMEOUT)
        .expect("wait");
    assert!(waiting.activity.is_some());
    // Taking again is not an acknowledgement; nothing durable moved.
    let again = opened
        .take(&replay, 0.1)
        .expect("take")
        .expect("the same delivery");
    assert!(Arc::ptr_eq(&again, &first));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        count(
            &x.store.workspace,
            "SELECT count(*) FROM acknowledgement",
            &[]
        ),
        0
    );
    assert_eq!(
        count(&x.store.workspace, "SELECT count(*) FROM issuance", &[]),
        1
    );
    // `opened.ack(replay, object())`: any delivery but the one handed out is foreign; a Rust
    // caller can only pass a Delivery, so the foreign one is another replay's.
    let foreign = {
        let other = runtime_free_delivery(&x, &snapshot);
        other.expect("another delivery")
    };
    raises(opened.ack(&replay, &foreign), "DELIVERY_FOREIGN");
    opened.ack(&replay, &first).expect("ack");
    let mut second = None;
    for _ in 0..100 {
        let next = opened.take(&replay, TIMEOUT).expect("take");
        if let Some(next) = next
            && !Arc::ptr_eq(&next, &first)
        {
            second = Some(next);
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let second = second.expect("a second delivery");
    assert_eq!((second.start, second.stop), (2, 3));
    assert_eq!(second.occurrences(), [(x.store.generation.clone(), 2)]);
    opened.ack(&replay, &second).expect("ack");
    let done = terminal(&opened, &replay);
    assert_eq!(terminal_of(&done), "COMPLETED");
    assert_eq!(counter(&done, "acknowledged"), 3);
    let acknowledged: Vec<(i64, i64)> = w::read(&x.store.workspace, |c| {
        let mut statement = c.prepare("SELECT start, stop FROM acknowledgement ORDER BY start")?;
        let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    })
    .expect("acknowledgements");
    assert_eq!(acknowledged, [(0, 2), (2, 3)]);
    verified(&x);
}

/// A delivery of another job's replay in a second runtime-free workspace (the `object()` that
/// `ack` must refuse as foreign).
fn runtime_free_delivery(
    x: &X,
    _snapshot: &c::CheckpointSnapshot,
) -> Option<Arc<crate::_project::project_job_replay::Delivery>> {
    let other = setup("rt-replay-foreign")?;
    let opened = runtime(&other, policy());
    plan(&other.store.generation, vec![rows(1)]);
    let captured = opened.submit(unit(&other, "CAPTURE")).expect("submit");
    assert_eq!(terminal_of(&terminal(&opened, &captured)), "COMPLETED");
    let snapshot = c::checkpoint_snapshot(
        &other.store.workspace,
        &other.store.job,
        &other.store.generation,
        None,
    )
    .expect("checkpoint_snapshot");
    let replay = opened
        .submit(Arc::new(rt::Unit {
            checkpoint: snapshot.checkpoint.clone(),
            extent: snapshot.frontier,
            ..unit_of(&other, "REPLAY", None)
        }))
        .expect("submit");
    let delivery = opened.take(&replay, TIMEOUT).expect("take");
    let _ = x;
    delivery
}

// --- control under saturation ----------------------------------------------------------------

/// tests/test_jobs_runtime.py::test_cancel_admitted_blocked_and_waiting_units_under_saturation
#[test]
fn test_cancel_admitted_blocked_and_waiting_units_under_saturation() {
    let Some(x) = setup("rt-saturation") else {
        return;
    };
    let opened = runtime(
        &x,
        rt::Policy {
            workers: 1,
            connections: 1,
            ..policy()
        },
    );
    let (held, item) = gate();
    plan(&x.store.generation, vec![rows(2), item, rows(2)]);
    let blocked = opened.submit(unit(&x, "CAPTURE")).expect("submit");
    assert!(held.entered());
    let (other, generation) = job(&x);
    plan(&generation, vec![rows(1)]);
    let waiting = opened
        .submit(unit_at(&x, "CAPTURE", &generation, &other))
        .expect("submit");
    assert_eq!(
        opened
            .wait_activity(&waiting, "never", 0.3)
            .expect("wait")
            .state,
        "WAITING_FOR_ADMISSION"
    );
    let limiting = opened.query(&waiting).expect("query").limiting;
    assert!(
        matches!(limiting.as_deref(), Some("workers" | "connections")),
        "{limiting:?}"
    );
    let started = monotonic_ns();
    let receipt = opened.cancel(&blocked).expect("cancel");
    let rt::CancelReply::Accepted {
        signal: Some(signal),
    } = receipt
    else {
        panic!("{receipt:?}")
    };
    assert!(signal.requested);
    assert!(!signal.sent, "never connected: nothing to send");
    let last = terminal(&opened, &blocked);
    assert_eq!(
        (terminal_of(&last), last.durable_cancel.as_str()),
        ("CANCELLED", "COMMITTED")
    );
    let order = kinds(&last);
    assert!(index(&order, "CANCEL_REQUESTED") < index(&order, "CANCEL_SIGNALLED"));
    assert!(index(&order, "CANCEL_SIGNALLED") < index(&order, "DURABLE_CANCEL:COMMITTED"));
    assert!(events(&last, "CANCEL_REQUESTED")[0] >= started);
    let held_record = record(&x, &x.store.job);
    assert_eq!(held_record.state, "CANCELLED");
    let cancel = Json::Array(vec![Json::Bool(true), Json::Bool(false), Json::Bool(true)]);
    assert_eq!(outcome(&held_record, "cancel"), cancel);
    assert_eq!(outcome(&held_record, "source"), forge::str_json("FAILED"));
    // The waiting unit is admitted after the cancelled one ends; cancel it while still queued
    // in a second saturated round.
    assert_eq!(terminal_of(&terminal(&opened, &waiting)), "COMPLETED");
    let (third, third_item) = gate();
    let (third_job, third_generation) = job(&x);
    plan(&third_generation, vec![third_item]);
    let holder = opened
        .submit(unit_at(&x, "CAPTURE", &third_generation, &third_job))
        .expect("submit");
    assert!(third.entered());
    let (fourth, fourth_generation) = job(&x);
    let queued = opened
        .submit(unit_at(&x, "CAPTURE", &fourth_generation, &fourth))
        .expect("submit");
    opened.cancel(&queued).expect("cancel");
    let last = terminal(&opened, &queued);
    assert_eq!(
        (terminal_of(&last), last.durable_cancel.as_str()),
        ("CANCELLED_QUEUED", "COMMITTED")
    );
    let fourth_record = record(&x, &fourth);
    assert_eq!(fourth_record.state, "CANCELLED");
    assert!(fourth_record.attempts.is_empty());
    third.release();
    assert_eq!(terminal_of(&terminal(&opened, &holder)), "COMPLETED");
    verified(&x);
}

/// tests/test_jobs_runtime.py::test_cancel_while_waiting_downstream_keeps_unresolved_obligations
#[test]
fn test_cancel_while_waiting_downstream_keeps_unresolved_obligations() {
    let Some(x) = setup("rt-cancel-downstream") else {
        return;
    };
    let opened = runtime(&x, policy());
    let handle = sink(&x);
    plan(&x.store.generation, vec![rows(2), rows(2)]);
    let lock = lock_sink(&handle);
    let relay = opened.submit(relay_unit(&x, &handle)).expect("submit");
    let waiting = opened
        .wait_activity(&relay, "WAITING_FOR_DOWNSTREAM", TIMEOUT)
        .expect("wait");
    assert!(waiting.activity.is_some(), "{waiting:?}");
    opened.cancel(&relay).expect("cancel");
    let last = terminal(&opened, &relay);
    lock.connection.execute_batch("ROLLBACK").expect("ROLLBACK");
    drop(lock);
    assert_eq!(
        (terminal_of(&last), last.durable_cancel.as_str()),
        ("CANCELLED", "COMMITTED")
    );
    assert_eq!(record(&x, &x.store.job).state, "CANCELLED");
    let stream: String =
        super::common::scalar(&x.store.workspace, "SELECT identity FROM stream", &[]);
    let state = d::stream_state(&x.store.workspace, &stream).expect("stream_state");
    assert_eq!(state.unresolved, [(0, 2)]);
    verified(&x);
}

/// tests/test_jobs_runtime.py::test_deadline_stops_without_a_durable_cancel
#[test]
fn test_deadline_stops_without_a_durable_cancel() {
    let Some(x) = setup("rt-deadline") else {
        return;
    };
    let opened = runtime(&x, policy());
    let (_held, item) = gate();
    plan(&x.store.generation, vec![rows(1), item]);
    let handle = opened
        .submit(Arc::new(rt::Unit {
            seconds: 1,
            ..unit_of(&x, "CAPTURE", None)
        }))
        .expect("submit");
    let last = terminal(&opened, &handle);
    assert_eq!(
        (terminal_of(&last), last.durable_cancel.as_str()),
        ("STOPPED", "NOT_REQUESTED")
    );
    assert!(kinds(&last).contains(&"DEADLINE"));
    let held = record(&x, &x.store.job);
    assert_eq!(held.state, "ACTIVE");
    assert_eq!(held.attempts[0].terminal.as_deref(), Some("OUTCOME"));
}

// --- fairness, close and replacement ---------------------------------------------------------

/// tests/test_jobs_runtime.py::test_bounded_overtaking_is_reproducible
#[test]
fn test_bounded_overtaking_is_reproducible() {
    let Some(x) = setup("rt-overtaking") else {
        return;
    };
    let opened = runtime(
        &x,
        rt::Policy {
            connections: 1,
            workers: 8,
            overtakes: 2,
            queue: 8,
            ..policy()
        },
    );
    let (held, item) = gate();
    plan(&x.store.generation, vec![item]);
    let holder = opened.submit(unit(&x, "CAPTURE")).expect("submit");
    assert!(held.entered());
    let (head_job, head_generation) = job(&x);
    plan(&head_generation, vec![rows(1)]);
    let head = opened
        .submit(unit_at(&x, "CAPTURE", &head_generation, &head_job))
        .expect("submit");
    let mut later = Vec::new();
    for _ in 0..4 {
        let (other, generation) = job(&x);
        let publish = rt::Unit {
            checkpoint: Some(format!("ckp-{}", "0".repeat(32))),
            closing: Some(format!("att-{}", "0".repeat(32))),
            ..unit_of(&x, "PUBLISH", Some((&generation, &other)))
        };
        later.push(opened.submit(Arc::new(publish)).expect("submit"));
    }
    std::thread::sleep(Duration::from_millis(500));
    let states: Vec<_> = later
        .iter()
        .map(|h| opened.query(h).expect("query"))
        .collect();
    let waiting: Vec<_> = states
        .iter()
        .filter(|s| s.state == "WAITING_FOR_ADMISSION")
        .collect();
    assert_eq!((states.len() - waiting.len(), waiting.len()), (2, 2));
    for state in &waiting {
        assert_eq!(state.limiting.as_deref(), Some("OVERTAKING_BOUND"));
    }
    assert_eq!(
        opened.query(&head).expect("query").limiting.as_deref(),
        Some("connections")
    );
    held.release();
    assert_eq!(terminal_of(&terminal(&opened, &holder)), "COMPLETED");
    assert_eq!(terminal_of(&terminal(&opened, &head)), "COMPLETED");
    for handle in &later {
        // No such checkpoint.
        assert_eq!(terminal_of(&terminal(&opened, handle)), "FAILED");
    }
}

/// tests/test_jobs_runtime.py::test_close_is_finite_and_a_replacement_reconciles
#[test]
fn test_close_is_finite_and_a_replacement_reconciles() {
    let Some(x) = setup("rt-close") else {
        return;
    };
    let opened = runtime(&x, policy());
    let (held, item) = gate();
    plan(&x.store.generation, vec![rows(1), item]);
    let running = opened.submit(unit(&x, "CAPTURE")).expect("submit");
    assert!(held.entered());
    let granted = opened
        .grant(&x.store.job, unit(&x, "PUBLISH"))
        .expect("grant");
    let report = opened.close(30.0);
    assert!(report.unjoined.is_empty());
    assert_eq!(report.units[&running].terminal.as_deref(), Some("STOPPED"));
    let held_record = record(&x, &x.store.job);
    assert_eq!(held_record.state, "ACTIVE");
    assert_eq!(held_record.attempts[0].terminal.as_deref(), Some("OUTCOME"));
    let replacement = runtime(&x, policy());
    assert_eq!(replacement.owner.epoch, 2);
    let reconciled = replacement.reconcile().expect("reconcile");
    assert_eq!(
        reconciled.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(),
        [granted.identity.as_str()]
    );
    let fact = rt::admission_fact(&x.store.workspace, &granted.identity)
        .expect("fact")
        .expect("a fact");
    assert_eq!(fact.settlement, Some((2, "RECONCILED".to_owned(), 0)));
    let connection = x.store.workspace.r#use().expect("use");
    raises(rt::fence(&connection, &opened.owner), "RUNTIME_STALE");
    drop(connection);
    verified(&x);
}

// --- storage pressure, failures and cancel races ---------------------------------------------

/// tests/test_jobs_runtime.py::test_storage_pressure_waits_and_explicit_collection_frees_capacity
///
/// Python's four (1 row, 512 KiB) ARROW_FREE frames are four real chunks of `MAX_ROWS` rows
/// here (a real chunk holds at most 4096 rows, about 66 KB, and the real stage and publish
/// charge their own metadata): the first unit reserves 1 MiB of them, and the second one wants
/// the room the claims hold back plus an eighth of them.
#[test]
fn test_storage_pressure_waits_and_explicit_collection_frees_capacity() {
    let budget = 8 * 1024 * 1024;
    let Some(x) = setup_with("rt-pressure", budget) else {
        return;
    };
    let workspace = &x.store.workspace;
    let opened = runtime(
        &x,
        rt::Policy {
            durable: budget - w::CONTROL_RESERVE,
            ..policy()
        },
    );
    let full = crate::_project::project_job_chunks::MAX_ROWS;
    plan(&x.store.generation, vec![rows(full as usize); 4]);
    let first = opened
        .submit(Arc::new(rt::Unit {
            source: Some(source(&x.store.generation, full)),
            durable: 1024 * 1024,
            ..unit_of(&x, "CAPTURE", None)
        }))
        .expect("submit");
    assert_eq!(terminal_of(&terminal(&opened, &first)), "COMPLETED");
    let charged = |name: &str| {
        let report = col::charged(workspace).expect("charged");
        report
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| *v)
            .expect("charged item")
    };
    let claimed = charged("claimed");
    assert!(claimed > 4 * full * 16, "{claimed}");
    let (other, second_generation) = job(&x);
    plan(&second_generation, vec![rows(1)]);
    let room = budget - w::CONTROL_RESERVE - w::metadata_bytes(workspace).expect("metadata");
    let wanted = room - claimed + claimed / 8;
    let waiting = opened
        .submit(Arc::new(rt::Unit {
            durable: wanted,
            ..unit_of(&x, "CAPTURE", Some((&second_generation, &other)))
        }))
        .expect("submit");
    let state = opened.wait_activity(&waiting, "never", 1.0).expect("wait");
    assert_eq!(
        (state.state.as_str(), state.limiting.as_deref()),
        ("WAITING_FOR_ADMISSION", Some("WORKSPACE_BUDGET"))
    );
    // Pressure never deletes or retires anything by itself.
    assert_eq!(charged("removed"), 0);
    let holder = s::claim_publisher(workspace, &x.store.job, &forge::op()).expect("publisher");
    col::retire_generation(&holder, &x.store.generation, &forge::op()).expect("retire");
    holder.close().expect("close");
    let report = opened
        .collect(col::MAX_MEMBERS, col::MAX_BYTES, col::MAX_GENERATIONS)
        .expect("collect");
    assert!(!report.decided.is_empty());
    assert_eq!(charged("removed"), claimed);
    assert_eq!(terminal_of(&terminal(&opened, &waiting)), "COMPLETED");
    verified(&x);
}

/// tests/test_jobs_runtime.py::test_a_failing_worker_does_not_disturb_another
#[test]
fn test_a_failing_worker_does_not_disturb_another() {
    let Some(x) = setup("rt-failing-worker") else {
        return;
    };
    let opened = runtime(&x, policy());
    let (other, generation) = job(&x);
    let (held, item) = gate();
    plan(&x.store.generation, vec![rows(1), Item::Fail]);
    plan(&generation, vec![rows(1), item, rows(1)]);
    let good = opened
        .submit(unit_at(&x, "CAPTURE", &generation, &other))
        .expect("submit");
    assert!(held.entered());
    let bad = opened.submit(unit(&x, "CAPTURE")).expect("submit");
    let state = terminal(&opened, &bad);
    assert_eq!(terminal_of(&state), "FAILED");
    assert!(
        state
            .failure
            .as_deref()
            .unwrap_or("")
            .contains("SIMULATED_NATIVE_FAILURE"),
        "{state:?}"
    );
    assert!(opened.query(&good).expect("query").terminal.is_none());
    held.release();
    assert_eq!(terminal_of(&terminal(&opened, &good)), "COMPLETED");
    let failed = record(&x, &x.store.job);
    assert_eq!(outcome(&failed, "source"), forge::str_json("FAILED"));
    assert_eq!(
        outcome(&failed, "transaction"),
        forge::str_json("ROLLBACK_ACK")
    );
    assert_eq!(record(&x, &other).state, "ACTIVE");
    verified(&x);
}

/// tests/test_jobs_runtime.py::test_cancel_racing_admission_returns_every_credit
#[test]
fn test_cancel_racing_admission_returns_every_credit() {
    let Some(x) = setup("rt-cancel-race") else {
        return;
    };
    let opened = runtime(
        &x,
        rt::Policy {
            workers: 2,
            connections: 2,
            queue: 8,
            ..policy()
        },
    );
    let mut handles = Vec::new();
    for _ in 0..6 {
        let (other, generation) = job(&x);
        plan(&generation, vec![rows(1)]);
        let handle = opened
            .submit(unit_at(&x, "CAPTURE", &generation, &other))
            .expect("submit");
        opened.cancel(&handle).expect("cancel");
        handles.push((handle, other));
    }
    for (handle, other) in &handles {
        let state = terminal(&opened, handle);
        assert!(
            matches!(terminal_of(&state), "CANCELLED_QUEUED" | "CANCELLED"),
            "{state:?}"
        );
        assert_eq!(state.durable_cancel, "COMMITTED");
        assert_eq!(record(&x, other).state, "CANCELLED");
    }
    assert_eq!(opened._used(), ZERO);
    let open = count(
        &x.store.workspace,
        "SELECT count(*) FROM admission a WHERE NOT EXISTS \
         (SELECT 1 FROM admission_settlement s WHERE s.admission = a.identity)",
        &[],
    );
    assert_eq!(open, 0);
    verified(&x);
}

// --- control-lane and worker faults (Python's monkeypatches: the `w::fault` hooks) -----------

/// A hook of `point` for this fixture's workspace.
fn hook(
    x: &X,
    point: &'static str,
    hook: impl Fn(Option<&rusqlite::Connection>) -> Option<JobError> + Send + Sync + 'static,
) {
    w::fault::install(point, &x.store.workspace.root, hook);
}

fn raised(class: &'static str, message: &str) -> JobError {
    JobError::Raised(pietto_plan::_project::project_sql_plan::Raised::new(
        class, message,
    ))
}

/// tests/test_jobs_runtime.py::test_admission_commit_ambiguity_is_queried_before_work
#[test]
fn test_admission_commit_ambiguity_is_queried_before_work() {
    for committed in [true, false] {
        let Some(x) = setup(&format!("rt-ambiguity-{committed}")) else {
            return;
        };
        plan(&x.store.generation, vec![rows(1)]);
        let armed = AtomicBool::new(true);
        hook(&x, "commit", move |connection| {
            let connection = connection.expect("commit's connection");
            let admissions: i64 =
                (connection.query_row("SELECT count(*) FROM admission", [], |r| r.get(0)))
                    .expect("count");
            let control = std::thread::current().name() == Some("pietto-runtime-control");
            if !(admissions > 0 && control && armed.swap(false, Ordering::SeqCst)) {
                return None;
            }
            if committed {
                connection.execute_batch("COMMIT").expect("the real commit");
            }
            Some(JobError::Sqlite(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_IOERR),
                Some("disk I/O error".to_owned()),
            )))
        });
        let opened = runtime(&x, policy());
        let handle = opened.submit(unit(&x, "CAPTURE")).expect("submit");
        let last = terminal(&opened, &handle);
        assert!(kinds(&last).contains(&"ADMISSION_UNKNOWN"), "{last:?}");
        if committed {
            assert_eq!(
                (terminal_of(&last), last.settlement.as_str()),
                ("COMPLETED", "RELEASED")
            );
        } else {
            assert_eq!(
                (terminal_of(&last), last.failure.as_deref()),
                ("REFUSED", Some("ADMISSION_ABSENT"))
            );
            assert_eq!(
                count(&x.store.workspace, "SELECT count(*) FROM admission", &[]),
                0
            );
            assert!(record(&x, &x.store.job).attempts.is_empty());
        }
        assert_eq!(opened._used(), ZERO);
    }
}

/// tests/test_jobs_runtime.py::test_operation_headroom_is_kept_for_control
#[test]
fn test_operation_headroom_is_kept_for_control() {
    let Some(x) = setup("rt-headroom") else {
        return;
    };
    let workspace = &x.store.workspace;
    let publisher = s::claim_publisher(workspace, &x.store.job, &forge::op()).expect("publisher");
    let rows = count(workspace, "SELECT count(*) FROM operation", &[]);
    s::OPERATION_LIMITS.set(Some((rows + 3, 2)));
    let register = || {
        s::register_generation(
            &publisher,
            &x.store.record,
            &x.store.binding,
            "postgres_rows",
            "stable",
            &forge::op(),
        )
    };
    // The patch is this test thread's own (a panic ends the thread with it).
    register().expect("register_generation");
    raises(register(), "STORE_LIMIT");
    // Control still has its reserved rows.
    s::cancel_job(&publisher, &forge::op()).expect("cancel_job");
    col::retire_generation(&publisher, &x.store.generation, &forge::op()).expect("retire");
    s::OPERATION_LIMITS.set(None);
    publisher.close().expect("close");
}

/// tests/test_jobs_runtime.py::test_a_failed_control_lane_ends_every_open_unit
#[test]
fn test_a_failed_control_lane_ends_every_open_unit() {
    let Some(x) = setup("rt-control-failed") else {
        return;
    };
    let opened = runtime(&x, policy());
    let (held, item) = gate();
    plan(&x.store.generation, vec![rows(1), item]);
    let running = opened.submit(unit(&x, "CAPTURE")).expect("submit");
    assert!(held.entered());
    let entered = Arc::new(AtomicBool::new(false));
    let queued = Arc::new(AtomicBool::new(false));
    let (seen, release) = (Arc::clone(&entered), Arc::clone(&queued));
    // `refused`: the lane takes the unit, then admits it once the next one is queued; its
    // worker cannot start (`Unstartable`).
    hook(&x, "_admit", move |_| {
        seen.store(true, Ordering::SeqCst);
        assert!(wait_for(|| release.load(Ordering::SeqCst), TIMEOUT));
        None
    });
    hook(&x, "spawn", |_| {
        Some(raised("RuntimeError", "can't start new thread"))
    });
    let (first, first_generation) = job(&x);
    let admitting = opened
        .submit(unit_at(&x, "CAPTURE", &first_generation, &first))
        .expect("submit");
    assert!(wait_for(|| entered.load(Ordering::SeqCst), TIMEOUT));
    let (second, second_generation) = job(&x);
    let waiting = opened
        .submit(unit_at(&x, "CAPTURE", &second_generation, &second))
        .expect("submit");
    assert_eq!(opened.query(&waiting).expect("query").state, "QUEUED");
    queued.store(true, Ordering::SeqCst);
    // Reserved (admitting), queued and running units all end; none waits on the dead lane
    // for its deadline.
    let failure = "RuntimeError:can't start new thread";
    for (handle, settlement) in [(&admitting, "UNKNOWN"), (&waiting, "NONE")] {
        let state = terminal(&opened, handle);
        let control = format!("CONTROL:{failure}");
        assert_eq!(
            (
                terminal_of(&state),
                state.failure.as_deref(),
                state.settlement.as_str()
            ),
            ("REFUSED", Some(control.as_str()), settlement)
        );
    }
    assert_eq!(terminal_of(&terminal(&opened, &running)), "STOPPED");
    assert_eq!(opened._used(), ZERO);
    raises(
        opened.submit(unit_at(&x, "CAPTURE", &second_generation, &second)),
        "RUNTIME_CLOSED",
    );
    raises(opened.grant(&second, unit(&x, "PUBLISH")), "RUNTIME_CLOSED");
    let report = opened.close(30.0);
    assert!(report.unjoined.is_empty());
    assert_eq!(report.control_failure.as_deref(), Some(failure));
    verified(&x);
}

/// tests/test_jobs_runtime.py::test_a_control_lane_failing_on_a_queued_cancel_returns_no_credit
#[test]
fn test_a_control_lane_failing_on_a_queued_cancel_returns_no_credit() {
    let Some(x) = setup("rt-control-cancel") else {
        return;
    };
    let opened = runtime(
        &x,
        rt::Policy {
            workers: 1,
            connections: 1,
            ..policy()
        },
    );
    let (held, item) = gate();
    plan(&x.store.generation, vec![rows(1), item]);
    let running = opened.submit(unit(&x, "CAPTURE")).expect("submit");
    assert!(held.entered());
    let (other, generation) = job(&x);
    let waiting = opened
        .submit(unit_at(&x, "CAPTURE", &generation, &other))
        .expect("submit");
    // The lane takes the cancelled, never reserved unit out of the queue, then fails
    // recording its durable cancel.
    hook(&x, "claim_publisher", |_| {
        Some(JobError::Os(std::io::Error::from_raw_os_error(24)))
    });
    opened.cancel(&waiting).expect("cancel");
    let state = terminal(&opened, &waiting);
    assert_eq!(
        (
            terminal_of(&state),
            state.failure.as_deref(),
            state.settlement.as_str()
        ),
        (
            "REFUSED",
            Some("CONTROL:OSError:[Errno 24] Too many open files"),
            "NONE"
        )
    );
    assert_eq!(terminal_of(&terminal(&opened, &running)), "STOPPED");
    assert_eq!(opened._used(), ZERO);
    verified(&x);
}

/// tests/test_jobs_runtime.py::test_a_unit_requeued_for_storage_returns_its_credit_once_admitted
#[test]
fn test_a_unit_requeued_for_storage_returns_its_credit_once_admitted() {
    let Some(x) = setup("rt-requeued") else {
        return;
    };
    let opened = runtime(
        &x,
        rt::Policy {
            workers: 1,
            connections: 1,
            ..policy()
        },
    );
    let full = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&full);
    hook(&x, "_insert_admission", move |_| {
        (seen.fetch_add(1, Ordering::SeqCst) == 0).then(|| JobError::store("STORE_LIMIT"))
    });
    plan(&x.store.generation, vec![rows(1)]);
    let first = opened.submit(unit(&x, "CAPTURE")).expect("submit");
    let limited =
        || opened.query(&first).expect("query").limiting.as_deref() == Some("STORE_LIMIT");
    assert!(wait_for(limited, TIMEOUT));
    // Signals capacity: the waiting unit is admitted again.
    opened.reconcile().expect("reconcile");
    assert_eq!(terminal_of(&terminal(&opened, &first)), "COMPLETED");
    // `full == [first]`: the one refused insert was the first unit's (the second one's
    // insert went through).
    assert_eq!(full.load(Ordering::SeqCst), 2);
    assert_eq!(opened._used(), ZERO);
    // The one worker is free for the next unit.
    let (other, generation) = job(&x);
    plan(&generation, vec![rows(1)]);
    let second = opened
        .submit(unit_at(&x, "CAPTURE", &generation, &other))
        .expect("submit");
    assert_eq!(terminal_of(&terminal(&opened, &second)), "COMPLETED");
    verified(&x);
}

/// tests/test_jobs_runtime.py::test_a_worker_whose_durable_cancel_raises_still_ends_its_unit
#[test]
fn test_a_worker_whose_durable_cancel_raises_still_ends_its_unit() {
    let Some(x) = setup("rt-cancel-raises") else {
        return;
    };
    let opened = runtime(&x, policy());
    let (held, item) = gate();
    plan(&x.store.generation, vec![rows(1), item]);
    let handle = opened.submit(unit(&x, "CAPTURE")).expect("submit");
    assert!(held.entered());
    hook(&x, "cancel_job", |_| {
        Some(raised("RuntimeError", "injected"))
    });
    opened.cancel(&handle).expect("cancel");
    let state = terminal(&opened, &handle);
    assert_eq!(
        (
            terminal_of(&state),
            state.durable_cancel.as_str(),
            state.settlement.as_str()
        ),
        ("CANCELLED", "UNKNOWN", "RELEASED")
    );
    let order = kinds(&state);
    // The rest of the closure still ran after the failed durable cancel.
    assert!(index(&order, "DURABLE_CANCEL:UNKNOWN") < index(&order, "CLOSURE_FAILED:RuntimeError"));
    assert_eq!(opened._used(), ZERO);
    let held_record = record(&x, &x.store.job);
    assert_eq!(held_record.state, "ACTIVE");
    assert_eq!(held_record.attempts[0].terminal.as_deref(), Some("OUTCOME"));
    verified(&x);
}

/// tests/test_jobs_runtime.py::test_a_unit_ends_whatever_its_worker_raises_at_its_end
///
/// Case `ledger` only: Python's `closure` case patches `Runtime._closure` to raise, which the
/// Rust `_closure` cannot (it returns `Vec<Step>`, no `Result`): type-enforced.
#[test]
fn test_a_unit_ends_whatever_its_worker_raises_at_its_end() {
    let Some(x) = setup("rt-worker-raises") else {
        return;
    };
    let opened = runtime(&x, policy());
    let (held, item) = gate();
    plan(&x.store.generation, vec![rows(1), item]);
    let handle = opened.submit(unit(&x, "CAPTURE")).expect("submit");
    assert!(held.entered());
    // The unit's credit lost.
    opened.forge_used(ZERO);
    held.release();
    let state = terminal(&opened, &handle);
    assert_eq!(
        (
            terminal_of(&state),
            state.failure.as_deref(),
            state.settlement.as_str()
        ),
        ("COMPLETED", None, "RELEASED")
    );
    let finished = || opened.forge_worker_finished(&handle) == Some(true);
    assert!(wait_for(finished, TIMEOUT), "the worker thread ends");
    let root = &x.store.workspace.root;
    let excepthook: Vec<String> = (rt::RAISED.lock().unwrap_or_else(PoisonError::into_inner))
        .iter()
        .filter(|(held, _)| held == root)
        .map(|(_, text)| text.clone())
        .collect();
    assert_eq!(excepthook, ["RUNTIME_ACCOUNTING"]);
}

// --- why a run failed ------------------------------------------------------------------------

/// What a `Unit.classify` is given, in words.
pub(super) fn told(ended: &rt::Ended<'_>) -> Option<String> {
    let error = (ended.error).map_or_else(|| "no error".to_owned(), ToString::to_string);
    let owner = ended.owner.is_some();
    Some(format!(
        "{error} owner={owner} deadline={} cancelled={}",
        ended.deadline, ended.cancelled
    ))
}

/// A capture for an operation of the caller's, which the workspace holds, and that operation.
fn asked(x: &X) -> (String, rt::Unit) {
    let operation = forge::op();
    s::register_job(&x.store.workspace, &forge::small().template, &operation).expect("job");
    let unit = rt::Unit {
        operation: Some(operation.clone()),
        classify: Some(told),
        ..unit_of(x, "CAPTURE", None)
    };
    (operation, unit)
}

/// What a later process reads of `operation`'s run.
fn later(x: &X, operation: &str) -> Option<String> {
    let workspace = &x.store.workspace;
    let opened = forge::open_workspace(&workspace.root, &workspace.identity).expect("open");
    let read = s::recorded_failure(&opened, operation).expect("recorded_failure");
    opened.close().expect("close");
    read
}

/// The reason of a failed run is its reply's, and is recorded with the end of its attempt for the
/// caller's operation. A v7 workspace has no place for it.
#[test]
fn a_failed_runs_reason_is_recorded_for_its_operation() {
    let failed =
        "JobStoreError: SIMULATED_NATIVE_FAILURE owner=false deadline=false cancelled=false";
    for (tag, format, recorded) in [
        ("rt-reason-v8", w::FORMAT_V8, Some(failed)),
        ("rt-reason-v7", w::FORMAT_V7, None),
    ] {
        let template = &forge::small().template;
        let Some(x) = setup_over(tag, w::DEFAULT_BUDGET, template, format) else {
            return;
        };
        let opened = runtime(&x, policy());
        let run = |unit| terminal(&opened, &opened.submit(Arc::new(unit)).expect("submit"));
        plan(&x.store.generation, vec![rows(1), Item::Fail]);
        let (operation, unit) = asked(&x);
        let state = run(unit);
        assert_eq!(terminal_of(&state), "FAILED");
        assert_eq!(state.reason.as_deref(), Some(failed));
        assert_eq!(later(&x, &operation).as_deref(), recorded, "{format}");
        let held = record(&x, &x.store.job);
        assert_eq!(held.attempts[0].terminal.as_deref(), Some("OUTCOME"));
        // An operation whose run has not failed has none, nor has a run before its attempt.
        assert_eq!(later(&x, &forge::op()), None);
        let (other, generation) = job(&x);
        plan(&generation, vec![rows(1)]);
        let (operation, unit) = asked(&x);
        let state = run(rt::Unit {
            job: other,
            generation,
            ..unit
        });
        assert_eq!(terminal_of(&state), "COMPLETED");
        assert_eq!((state.reason, later(&x, &operation)), (None, None));
        let (operation, unit) = asked(&x);
        let state = run(rt::Unit {
            trust: Some(trust(&"0".repeat(64))),
            ..unit
        });
        assert_eq!(terminal_of(&state), "FAILED");
        let reason = state.reason.unwrap_or_default();
        assert!(
            reason.starts_with("JobStoreError: JOB_TRUST_INPUT"),
            "{reason}"
        );
        assert_eq!(later(&x, &operation), None);
        verified(&x);
    }
}

/// A run that the runtime stopped says at what: its deadline or a cancel.
#[test]
fn a_stopped_runs_reason_names_the_deadline_or_the_cancel() {
    for cancel in [false, true] {
        let Some(x) = setup(&format!("rt-reason-stopped-{cancel}")) else {
            return;
        };
        let opened = runtime(&x, policy());
        let (held, item) = gate();
        plan(&x.store.generation, vec![rows(1), item]);
        let (operation, unit) = asked(&x);
        let seconds = if cancel { 600 } else { 10 };
        let handle = (opened.submit(Arc::new(rt::Unit { seconds, ..unit }))).expect("submit");
        assert!(held.entered());
        if cancel {
            opened.cancel(&handle).expect("cancel");
        }
        let state = terminal(&opened, &handle);
        let (word, why) = if cancel {
            ("CANCELLED", "deadline=false cancelled=true")
        } else {
            ("STOPPED", "deadline=true cancelled=false")
        };
        assert_eq!(terminal_of(&state), word);
        let reason = state.reason.unwrap_or_default();
        assert!(reason.ends_with(why), "{reason}");
        assert_eq!(later(&x, &operation), Some(reason));
        verified(&x);
    }
}

/// A run whose rows were all read, but whose end the store could not record, says so.
#[test]
fn a_completed_run_whose_end_is_not_recorded_has_a_reason() {
    let Some(x) = setup("rt-reason-closure") else {
        return;
    };
    let opened = runtime(&x, policy());
    plan(&x.store.generation, vec![rows(1)]);
    let (operation, unit) = asked(&x);
    hook(&x, "commit", |connection| {
        let ended = connection.is_some_and(|c| {
            c.query_row("SELECT count(*) FROM attempt_terminal", [], |r| r.get(0)) == Ok(1)
        });
        ended.then(|| JobError::Sqlite(rusqlite::Error::QueryReturnedNoRows))
    });
    let state = terminal(&opened, &opened.submit(Arc::new(unit)).expect("submit"));
    assert_eq!(terminal_of(&state), "COMPLETED");
    let reason = state.reason.unwrap_or_default();
    assert!(reason.contains("owner=false deadline=false"), "{reason}");
    assert_eq!(later(&x, &operation), None);
}

/// A run whose cleanup is not finished has its reason while it waits, as its reply is given then.
#[test]
fn a_run_that_waits_for_its_cleanup_has_a_reason() {
    let Some(x) = setup("rt-reason-cleanup") else {
        return;
    };
    let opened = runtime(&x, policy());
    cleanup(
        &plan(&x.store.generation, vec![rows(1)]),
        vec![Cleanup::Fail],
    );
    let (operation, unit) = asked(&x);
    let handle = opened.submit(Arc::new(unit)).expect("submit");
    let waits = || {
        let state = opened.wait(&handle, 0.0).expect("wait");
        state.activity.as_deref() == Some("WAITING_FOR_CLEANUP")
    };
    assert!(wait_for(waits, TIMEOUT));
    let waiting = opened.query(&handle).expect("query");
    let reason = "no error owner=false deadline=false cancelled=false";
    assert_eq!(
        (waiting.terminal, waiting.reason.as_deref()),
        (None, Some(reason))
    );
    opened.resume(&handle).expect("resume");
    let state = terminal(&opened, &handle);
    assert_eq!(
        (terminal_of(&state), state.reason.as_deref()),
        ("COMPLETED", Some(reason))
    );
    assert_eq!(later(&x, &operation).as_deref(), Some(reason));
}

/// A run that has to end while its owner cannot close, as where a cancel still waits for a server that
/// does not answer, records that nobody saw the end of its attempt: the job takes another run.
#[test]
fn a_run_that_ends_before_its_owner_closes_frees_the_job() {
    let Some(x) = setup("rt-unclosed") else {
        return;
    };
    let opened = runtime(&x, policy());
    let (held, item) = gate();
    let planned = plan(&x.store.generation, vec![rows(1), item]);
    cleanup(&planned, vec![Cleanup::Fail]);
    let (operation, unit) = asked(&x);
    let handle = (opened.submit(Arc::new(rt::Unit { seconds: 5, ..unit }))).expect("submit");
    assert!(held.entered());
    let state = terminal(&opened, &handle);
    assert_eq!(terminal_of(&state), "STOPPED");
    assert!(state.reason.is_some());
    assert_eq!(later(&x, &operation), state.reason);
    let ended = record(&x, &x.store.job);
    assert_eq!(ended.attempts[0].terminal.as_deref(), Some("INTERRUPTED"));
    assert_eq!(outcome(&ended, "transaction"), forge::str_json("UNKNOWN"));

    let publisher =
        s::claim_publisher(&x.store.workspace, &x.store.job, &forge::op()).expect("publisher");
    let next = forge::generation(&publisher, &x.store.record, &x.store.binding);
    publisher.close().expect("close");
    plan(&next, vec![rows(1)]);
    let unit = unit_at(&x, "CAPTURE", &next, &x.store.job);
    let state = terminal(&opened, &opened.submit(unit).expect("submit"));
    assert_eq!(terminal_of(&state), "COMPLETED", "{state:?}");
    let ends = record(&x, &x.store.job).attempts;
    assert_eq!(ends[1].terminal.as_deref(), Some("OUTCOME"));
    verified(&x);
}

/// The only unit of its runtime waits for no room, which nothing can give it: it is refused at
/// once, with that as its reason.
#[test]
fn a_lone_run_without_room_is_refused_at_once() {
    for full in ["WORKSPACE_BUDGET", "STORE_LIMIT"] {
        let Some(x) = setup(&format!("rt-reason-{full}")) else {
            return;
        };
        let opened = runtime(&x, policy());
        hook(&x, "_insert_admission", move |_| {
            Some(JobError::store(full))
        });
        let (_, unit) = asked(&x);
        let unit = rt::Unit {
            alone: true,
            seconds: 2 * TIMEOUT as i64,
            ..unit
        };
        let state = terminal(&opened, &opened.submit(Arc::new(unit)).expect("submit"));
        assert_eq!(terminal_of(&state), "REFUSED");
        let reason = format!("JobStoreError: {full} owner=false deadline=false cancelled=false");
        assert_eq!(state.reason, Some(reason));
    }
}

/// A relay that its sink refuses in the middle of a batch has the refusal as its reason while it
/// waits and, when it ends there, in its record. When the sink takes the row it goes on, and a
/// later failure has a reason of its own.
#[test]
fn a_relay_that_its_sink_refuses_says_so_until_it_goes_on() {
    let full = "JobStoreError: SINK_SPACE owner=false deadline=false cancelled=false";
    for room in [true, false] {
        let Some(x) = setup(&format!("rt-reason-sink-{room}")) else {
            return;
        };
        let opened = runtime(&x, policy());
        let handle = sink(&x);
        // The disk is full after three rows, until there is room: for the row's own write, after which
        // SQLite has ended the transaction, or before it.
        let freed = Arc::new(AtomicBool::new(false));
        let (seen, rows_in) = (Arc::clone(&freed), AtomicUsize::new(0));
        w::fault::install("_sink_admit", &handle.root, move |_| {
            let full = rows_in.fetch_add(1, Ordering::SeqCst) >= 3 && !seen.load(Ordering::SeqCst);
            k::fault::FULL.set(full && room);
            (full && !room).then(|| JobError::store("SINK_SPACE"))
        });
        plan(&x.store.generation, vec![rows(64), Item::Fail]);
        let (operation, unit) = asked(&x);
        let relay = opened
            .submit(Arc::new(rt::Unit {
                mode: "RELAY".to_owned(),
                sink: Some(sink_target(&handle)),
                source: Some(source(&x.store.generation, 64)),
                rows: 64,
                seconds: if room { 600 } else { 20 },
                ..unit
            }))
            .expect("submit");
        let waits = |state: &rt::UnitState| {
            assert_eq!(
                (state.terminal.as_deref(), state.reason.as_deref()),
                (None, Some(full)),
                "{state:?}"
            );
        };
        waits(&(opened.wait_activity(&relay, "WAITING_FOR_DOWNSTREAM", TIMEOUT)).expect("wait"));
        let seen = |sql| count(&x.store.workspace, sql, &[]);
        assert_eq!(seen("SELECT count(*) FROM sink_observation"), 3);
        // Another try finds the sink as it was.
        waits(&opened.relieve(&relay, TIMEOUT).expect("relieve"));
        if room {
            freed.store(true, Ordering::SeqCst);
            opened.resume(&relay).expect("resume");
        }
        let state = terminal(&opened, &relay);
        let (word, reason) = if room {
            let failed = full.replace("SINK_SPACE", "SIMULATED_NATIVE_FAILURE");
            ("FAILED", failed)
        } else {
            ("STOPPED", full.to_owned())
        };
        assert_eq!(
            (terminal_of(&state), state.reason.as_ref()),
            (word, Some(&reason)),
            "{state:?}"
        );
        assert_eq!(later(&x, &operation), Some(reason));
        let rows = if room { 64 } else { 3 };
        assert_eq!(seen("SELECT count(*) FROM sink_observation"), rows);
        verified(&x);
    }
}

/// A relay whose deadline comes while the busy sink makes it wait ends with the refusal, and does
/// not say that it waits once more: in its own step and in the one that a resume starts, also when
/// the rows that the sink took before cannot be confirmed any more.
#[test]
fn a_relay_that_ends_at_a_busy_sink_says_so() {
    let expired = Some("JobStoreError:ACCEPTANCE_EXPIRED");
    // The try that is refused at once, before a resume; the one that waits; how often it says so.
    'ends: for (refused, last, failure, waits) in [
        (None, 3, expired, 0),
        (Some(3), 7, expired, 1),
        (Some(0), 1, None, 1),
    ] {
        // Seconds that end before the last try, on a slow host, show nothing.
        for seconds in [4, 12, 40] {
            let Some(x) = setup(&format!("rt-reason-sink-busy-{last}-{seconds}")) else {
                return;
            };
            let opened = runtime(&x, policy());
            let handle = sink(&x);
            let tries = Arc::new(AtomicUsize::new(0));
            let seen = Arc::clone(&tries);
            w::fault::install("_sink_admit", &handle.root, move |_| {
                let row = seen.fetch_add(1, Ordering::SeqCst);
                if row == last {
                    std::thread::sleep(Duration::from_millis(seconds * 1000 + 500));
                }
                (row == last || Some(row) == refused).then(|| JobError::store("SINK_BUSY"))
            });
            plan(&x.store.generation, vec![rows(64)]);
            let (operation, unit) = asked(&x);
            let relay = opened
                .submit(Arc::new(rt::Unit {
                    mode: "RELAY".to_owned(),
                    sink: Some(sink_target(&handle)),
                    source: Some(source(&x.store.generation, 64)),
                    rows: 64,
                    seconds: seconds as i64,
                    ..unit
                }))
                .expect("submit");
            if refused.is_some() {
                (opened.wait_activity(&relay, "WAITING_FOR_DOWNSTREAM", TIMEOUT)).expect("wait");
                opened.resume(&relay).expect("resume");
            }
            let state = terminal(&opened, &relay);
            if tries.load(Ordering::SeqCst) <= last {
                continue;
            }
            assert_eq!(
                (terminal_of(&state), state.failure.as_deref()),
                ("STOPPED", failure),
                "{state:?}"
            );
            let reason = state.reason.as_deref().expect("a reason");
            assert!(reason.starts_with("JobStoreError: SINK_BUSY "), "{state:?}");
            assert_eq!(events(&state, "WAITING_FOR_DOWNSTREAM").len(), waits);
            assert_eq!(later(&x, &operation).as_deref(), Some(reason));
            verified(&x);
            continue 'ends;
        }
        panic!("the seconds ended before try {last}");
    }
}

/// The file `database` of `root` is deleted, or a copy of it takes its name.
fn lose(root: &str, database: &str, how: &str) {
    let (path, copy) = (format!("{root}/{database}"), format!("{root}.copy"));
    if how == "replaced" {
        std::fs::copy(&path, &copy).expect("copy");
        return std::fs::rename(copy, path).expect("rename");
    }
    std::fs::remove_file(path).expect("remove");
}

/// SQLite goes on writing into a file that has lost its name. A run whose workspace loses its
/// database so ends at its next step and does not say that it completed.
#[test]
fn a_run_whose_store_is_deleted_or_replaced_fails() {
    for (mode, how) in [
        ("CAPTURE", "deleted"),
        ("CAPTURE", "replaced"),
        ("RELAY", "deleted"),
        ("RELAY", "replaced"),
    ] {
        let Some(x) = setup(&format!("rt-store-{mode}-{how}")) else {
            return;
        };
        let opened = runtime(&x, policy());
        let store = x.store.workspace.root.clone();
        let running = if mode == "RELAY" {
            let (handle, tried) = (sink(&x), AtomicUsize::new(0));
            w::fault::install("_sink_admit", &handle.root, move |_| {
                if tried.fetch_add(1, Ordering::SeqCst) == 3 {
                    lose(&store, w::DATABASE, how);
                }
                None
            });
            opened.submit(relayed(&x, &handle, 600).1).expect("submit")
        } else {
            let (held, item) = gate();
            plan(&x.store.generation, vec![rows(1), item, rows(1)]);
            let running = opened.submit(unit(&x, "CAPTURE")).expect("submit");
            assert!(held.entered());
            lose(&store, w::DATABASE, how);
            held.release();
            running
        };
        let state = terminal(&opened, &running);
        assert_eq!(
            (terminal_of(&state), state.failure.as_deref()),
            ("FAILED", Some("JobStoreError:WORKSPACE_OBJECT")),
            "{state:?}"
        );
    }
}

/// The unit of a relay of 64 rows into `handle`, and the operation of the caller's that it is for.
fn relayed(x: &X, handle: &k::Sink, seconds: i64) -> (String, Arc<rt::Unit>) {
    plan(&x.store.generation, vec![rows(64)]);
    let (operation, unit) = asked(x);
    let unit = rt::Unit {
        mode: "RELAY".to_owned(),
        sink: Some(sink_target(handle)),
        source: Some(source(&x.store.generation, 64)),
        rows: 64,
        seconds,
        ..unit
    };
    (operation, Arc::new(unit))
}

/// Where no wait lets the sink take a row the relay ends at once, with that as its reason: after a
/// commit whose answer was lost, also behind a row that a full disk refused, at a key that holds
/// another row, where the database of the sink is deleted or replaced or its directory is gone, and
/// after the end of the sink's retention. The last two can also come while the relay waits.
#[test]
fn a_relay_that_no_wait_helps_ends_with_the_cause() {
    for (case, word, confirmed) in [
        ("commit", "SINK_COMMIT_UNKNOWN", 3),
        ("behind", "SINK_SPACE", 3),
        ("key", "SINK_CONFLICT", 63),
        ("deleted", "SINK_OBJECT", 0),
        ("replaced", "SINK_OBJECT", 0),
        ("gone", "SINK_OBJECT", 0),
        ("gone-in-a-wait", "SINK_OBJECT", 0),
        ("retention", "SINK_RETENTION_EXPIRED", 0),
        ("wait", "RETENTION_EXPIRED", 0),
    ] {
        let Some(x) = setup(&format!("rt-reason-last-{case}")) else {
            return;
        };
        let opened = runtime(&x, policy());
        let handle = sink(&x);
        if case == "key" {
            (beside(&handle).connection)
                .execute(
                    "INSERT INTO effect VALUES (?, ?, 3, '', '', '', 'other', 1, 0)",
                    [&x.store.workspace.identity, &x.store.generation],
                )
                .expect("another row");
        }
        // The relay's own thread, whose clock and commits these are, asks for room for each row.
        let (ends, tried) = (handle.retained_until as f64, AtomicUsize::new(0));
        let root = handle.root.clone();
        w::fault::install("_sink_admit", &handle.root, move |_| {
            match (case, tried.fetch_add(1, Ordering::SeqCst)) {
                ("behind", 3) => k::fault::FULL.set(true),
                ("commit", 3) | ("behind", 4) => {
                    k::fault::FULL.set(false);
                    k::fault::COMMIT_LOST.set(true);
                }
                ("deleted" | "replaced", 3) => lose(&root, k::DATABASE, case),
                ("gone", 3) | ("gone-in-a-wait", 0) => {
                    std::fs::rename(&root, format!("{root}.away")).expect("rename");
                }
                ("retention" | "wait", 0) => r::WALL.set(Some(ends)),
                _ => return None,
            }
            case.ends_with("wait").then(|| JobError::store("SINK_BUSY"))
        });
        // As long as the sink's retention: nothing else ends the relay.
        let (operation, unit) = relayed(&x, &handle, 86400);
        let relay = opened.submit(unit).expect("submit");
        if case.ends_with("wait") {
            (opened.wait_activity(&relay, "WAITING_FOR_DOWNSTREAM", TIMEOUT)).expect("wait");
            opened.resume(&relay).expect("resume");
        }
        let state = terminal(&opened, &relay);
        let reason = format!("JobStoreError: {word} owner=false deadline=false cancelled=false");
        assert_eq!(
            (terminal_of(&state), state.reason.as_ref()),
            ("FAILED", Some(&reason)),
            "{state:?}"
        );
        assert_eq!(later(&x, &operation), Some(reason));
        let seen = "SELECT count(*) FROM sink_observation";
        assert_eq!(count(&x.store.workspace, seen, &[]), confirmed, "{case}");
        verified(&x);
    }
}

/// A relay whose seconds are over by the wall clock alone, as after a sleep of the host, ends with
/// the refusal of the row that the sink refused: it does not wait for a try that could send nothing.
/// The rows that the sink took in that step cannot be confirmed any more.
#[test]
fn a_refused_row_keeps_its_refusal_when_the_seconds_end() {
    // The try at which the clock moves: the first row, the same row after a resume, a later row.
    for (last, resumed, word, failure) in [
        (0, false, "STOPPED", None),
        (1, true, "STOPPED", None),
        (3, false, "FAILED", Some("JobStoreError:ACCEPTANCE_EXPIRED")),
    ] {
        let Some(x) = setup(&format!("rt-reason-late-{last}")) else {
            return;
        };
        let opened = runtime(&x, policy());
        let (handle, tried) = (sink(&x), AtomicUsize::new(0));
        w::fault::install("_sink_admit", &handle.root, move |_| {
            let row = tried.fetch_add(1, Ordering::SeqCst);
            if row == last {
                r::WALL.set(Some(r::_wall() + 600.0));
            }
            (row == last || resumed).then(|| JobError::store("SINK_BUSY"))
        });
        let (operation, unit) = relayed(&x, &handle, 600);
        let relay = opened.submit(unit).expect("submit");
        if resumed {
            (opened.wait_activity(&relay, "WAITING_FOR_DOWNSTREAM", TIMEOUT)).expect("wait");
            opened.resume(&relay).expect("resume");
        }
        let state = terminal(&opened, &relay);
        let busy = "JobStoreError: SINK_BUSY owner=false deadline=false cancelled=false";
        assert_eq!(
            (terminal_of(&state), state.failure.as_deref()),
            (word, failure),
            "{state:?}"
        );
        assert_eq!(state.reason.as_deref(), Some(busy), "{state:?}");
        assert_eq!(later(&x, &operation).as_deref(), Some(busy));
        verified(&x);
    }
}

/// A sink without room keeps what it has: the relay ends with that, and waits for nothing.
#[test]
fn a_relay_into_a_sink_without_room_ends_with_that() {
    const RESERVE: i64 = w::MIN_BUDGET - w::CONTROL_RESERVE;
    let Some(x) = setup("rt-reason-sink-full") else {
        return;
    };
    let opened = runtime(&x, policy());
    let handle = sink_of(&x, w::MIN_BUDGET);
    let other = beside(&handle);
    // Room for some of the 64 rows: each commit takes several pages.
    (other.connection)
        .execute(
            "INSERT INTO effect VALUES ('filler', '', 0, '', ?, '', 'filler', 1, 0)",
            ["x".repeat(usize::try_from(RESERVE - 256 * 1024).expect("size"))],
        )
        .expect("filler");
    (other.connection)
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .expect("checkpoint");
    let (operation, unit) = relayed(&x, &handle, 600);
    let state = terminal(&opened, &opened.submit(unit).expect("submit"));
    let full = "JobStoreError: SINK_BUDGET owner=false deadline=false cancelled=false";
    assert_eq!(
        (terminal_of(&state), state.reason.as_deref()),
        ("FAILED", Some(full)),
        "{state:?}"
    );
    assert_eq!(later(&x, &operation).as_deref(), Some(full));
    let confirmed = count(
        &x.store.workspace,
        "SELECT count(*) FROM sink_observation",
        &[],
    );
    assert!((1..64).contains(&confirmed), "{confirmed}");
    verified(&x);
}
