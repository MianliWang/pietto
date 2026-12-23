//! Test seam (feature `forge-seam`; L5-FORGE-INDEX Q2(b), as pietto-exec's `fault-seam`): the
//! controlled source of `_pietto_jobs_public_cases._controlled_postgres_source`, which keeps
//! the runtime's real compiled `PostgresExecution` and replaces only its native service read
//! (`open`, `__next__`) with fixed rows. No release build enables the feature.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use pietto_exec::_project::project_execution::{CompiledOwner, ExecutionOutcome, ExecutionRequest};
use pietto_exec::_project::project_execution_binding_verification::State;
use pietto_exec::_project::project_execution_postgres::{OwnerError, PostgresExecution};
use pietto_exec::_project::project_execution_reader::{ExecutionPayloads, bind_stored_output};
use pietto_exec::_project::project_execution_source::SourceAdmissions;
use pietto_exec::_project::project_execution_template::ExecutionTemplate;
use pietto_exec::_project::project_guard_runtime::GuardedExecutionRequest;
use pietto_exec::_project::project_refinement_enumeration::{Enumeration, RefinedExecutionRequest};
use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;
use pietto_project_base::_project::project_compiled_schema::QueryBundle;
use pietto_results::_project::project_arrow_interop::ManagedBatch;
use pietto_results::_project::project_arrow_result::{ArrowResultBinding, Value};

use crate::_project::project_job_capture::CaptureOwner;
use crate::_project::project_job_workspace::{JobError, JobResult};

/// Set: `storage_profile` accepts this build's bundled SQLite whose options differ from the
/// qualified build's only in `COMPILER=` (a dev or Teach toolchain); the filesystem checks stay.
pub static DEV_COMPILER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

thread_local! {
    /// `SnapshotReader.read`'s indexes in this thread (Python's tests wrap the method).
    pub static READS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    /// `(_DATA_OPERATIONS, store.LIMITS["operation"])` as Python's tests patch them, for
    /// `runtime_capacity` in this thread.
    pub static OPERATIONS: std::cell::Cell<Option<(i64, i64)>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    /// `_pietto_execution_recovery_probe.synthetic()` in this thread, with the test's frame
    /// builder (`synthetic_frame(rows, contract=bytes.fromhex(session.contract))`): the probe's
    /// labelled steps SYNTHETIC_OPEN_OWNER (`_fresh` returns no statement time, `describe` this
    /// module's `SYNTHETIC_DESCRIPTION`), ARROW_FREE_MEMBER_CHECK (`_verify_saved` is
    /// `arrow_free_members`), the synthetic `CaptureSession._encode` frame and
    /// ARROW_FREE_PAGE_STEP (`ContinuationSession._compare` is skipped).
    pub static SYNTHETIC: std::cell::Cell<Option<Frame>> = const { std::cell::Cell::new(None) };
}

/// The template of a job whose bytes are the recorded text of a compiled description, or None for
/// a query bundle. The oracle's workspaces hold such jobs, and so do the tests of a refined
/// template, because no query bundle holds a refinement. Each test binary sets its own reader.
pub static RECORDED_JOB: OnceLock<JobReader> = OnceLock::new();

/// Reads the template of a job from the bytes that the store holds.
pub type JobReader = fn(&QueryBundle) -> Option<Arc<ExecutionTemplate>>;

pub(crate) fn recorded_job(bundle: &QueryBundle) -> Option<Arc<ExecutionTemplate>> {
    RECORDED_JOB.get().and_then(|job| job(bundle))
}

/// A synthetic frame builder: `(rows, session.contract)` -> frame bytes.
pub type Frame = fn(i64, &str) -> Vec<u8>;

/// `probe.SYNTHETIC`: the synthetic open owner's source description.
pub const SYNTHETIC_DESCRIPTION: &str = "[\"SYNTHETIC_OPEN_OWNER\"]";

/// Whether this thread runs the probe's synthetic steps.
pub fn synthetic() -> bool {
    SYNTHETIC.get().is_some()
}

/// `probe.arrow_free_members`: bounded bytes, digest and exact descriptor of every member.
pub fn arrow_free_members(
    workspace: &crate::_project::project_job_workspace::Workspace,
    snapshot: &crate::_project::project_job_capture::CheckpointSnapshot,
) -> JobResult<()> {
    use crate::_project::project_job_chunks as k;
    use std::os::fd::AsFd;
    let directory = workspace.directory(crate::_project::project_job_workspace::CHUNKS)?;
    for member in &snapshot.members {
        let data = k::read_chunk_file(
            directory.as_fd(),
            &member.file,
            member.bytes,
            &member.digest,
        )?;
        let (text, descriptor, _frame) = k::decode_chunk(&data)?;
        if text != member.descriptor
            || !k::field(&descriptor, "attempt").is_some_and(|a| k::equals_str(a, &member.attempt))
        {
            return Err(JobError::store("CHUNK_DESCRIPTOR"));
        }
    }
    Ok(())
}

/// The batches a controlled source yields, by its access's database name: a runtime owner
/// whose PostgreSQL access names one is controlled; every other owner is the route's own.
pub static CONTROLLED: RwLock<Vec<(String, Vec<Vec<Value>>)>> = RwLock::new(Vec::new());

/// Control `database`'s source: each of `batches` is one fetch of row tuples.
pub fn control(database: &str, batches: Vec<Vec<Value>>) {
    let mut held = CONTROLLED.write().unwrap_or_else(PoisonError::into_inner);
    held.retain(|(name, _)| name != database);
    held.push((database.to_owned(), batches));
}

/// Database names whose controlled source blocks after its last batch, like `probe.Gate`'s
/// native fetch that never returns (the forge child holding it is killed, never cancelled).
pub static GATED: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// The gate's `entered` event: a gated source reached its block.
pub static GATE_ENTERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Control `database`'s source with `batches`, then block at a gate.
pub fn gate(database: &str, batches: Vec<Vec<Value>>) {
    control(database, batches);
    (GATED.write().unwrap_or_else(PoisonError::into_inner)).push(database.to_owned());
}

/// Database names whose runtime owner must never be built, with the calls that reached
/// `_owner` for one (Python's tests patch `_owner` to raise "a refused public journey opened a
/// source").
pub static FORBIDDEN: RwLock<Vec<(String, usize)>> = RwLock::new(Vec::new());

/// Forbid `_owner` for `database`'s access (its count starts at 0).
pub fn forbid(database: &str) {
    let mut held = FORBIDDEN.write().unwrap_or_else(PoisonError::into_inner);
    held.retain(|(name, _)| name != database);
    held.push((database.to_owned(), 0));
}

/// How many times `_owner` was reached for `database` since `forbid`.
pub fn forbidden_calls(database: &str) -> usize {
    (FORBIDDEN.read().unwrap_or_else(PoisonError::into_inner))
        .iter()
        .find(|(name, _)| name == database)
        .map_or(0, |(_, calls)| *calls)
}

/// The runtime's `_owner` entry hook: a forbidden access counts the call and raises
/// ("a refused public journey opened a source").
pub fn forbidden(access: &Access) -> JobResult<()> {
    let database = match access {
        Access::PostgresAccess(access) => &access.database,
        Access::MySQLAccess(access) => &access.database,
    };
    let mut held = FORBIDDEN.write().unwrap_or_else(PoisonError::into_inner);
    match held.iter_mut().find(|(name, _)| name == database) {
        Some((_, calls)) => {
            *calls += 1;
            // Python raises AssertionError; any raise ends the unit the same way here.
            Err(JobError::store("FORGE_OWNER_FORBIDDEN"))
        }
        None => Ok(()),
    }
}

/// The runtime's `_owner` hook: `owner` itself unless its access names a controlled database.
pub fn controlled(owner: PostgresExecution) -> Rc<RefCell<dyn CaptureOwner>> {
    let batches = match &owner.request.access {
        Access::PostgresAccess(access) => (CONTROLLED.read())
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(name, _)| *name == access.database)
            .map(|(_, batches)| batches.iter().cloned().collect()),
        Access::MySQLAccess(_) => None,
    };
    let Some(rows) = batches else {
        return Rc::new(RefCell::new(owner));
    };
    let gated = match &owner.request.access {
        Access::PostgresAccess(access) => {
            (GATED.read().unwrap_or_else(PoisonError::into_inner)).contains(&access.database)
        }
        Access::MySQLAccess(_) => false,
    };
    Rc::new(RefCell::new(Controlled {
        owner,
        rows,
        gated,
        payloads: None,
        started: false,
        closed: false,
        source: "NOT_STARTED",
        transaction: "NOT_STARTED",
        delivery: "NOT_STARTED",
        cleanup: "NOT_STARTED",
    }))
}

/// The patched owner: the real one's request and identity, the fixture's rows.
pub struct Controlled {
    pub owner: PostgresExecution,
    rows: VecDeque<Vec<Value>>,
    gated: bool,
    payloads: Option<ExecutionPayloads>,
    started: bool,
    closed: bool,
    source: &'static str,
    transaction: &'static str,
    delivery: &'static str,
    cleanup: &'static str,
}

impl CompiledOwner for Controlled {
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
        let payloads = self.payloads.as_ref();
        ExecutionOutcome {
            source: self.source.to_owned(),
            transaction: self.transaction.to_owned(),
            delivery: self.delivery.to_owned(),
            cleanup: self.cleanup.to_owned(),
            rows: payloads.map_or(0, |p| p.rows),
            batches: payloads.map_or(0, |p| p.batches),
            bytes: payloads.map_or(0, |p| p.bytes),
            ..real
        }
    }
    /// `_qualification = "QUALIFIED"` at `open`.
    fn qualified(&self) -> bool {
        self.started
    }
    /// `context = ("CONTROLLED",)` at `open`.
    fn context_open(&self) -> bool {
        self.started
    }
    fn guard_states(&self) -> Option<Vec<String>> {
        None
    }
    fn closed(&self) -> bool {
        self.closed
    }
    fn transaction(&self) -> String {
        self.transaction.to_owned()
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

impl CaptureOwner for Controlled {
    fn payloads(&self) -> Option<(i64, i64, Arc<ArrowResultBinding>)> {
        (self.payloads.as_ref()).map(|p| (p.rows, p.batches, Arc::clone(&p.binding)))
    }
    /// The patched `__next__`: one fixed fetch, checked as the route checks a native one;
    /// after the last, the attempt's EOF and acknowledged COMMIT.
    fn next_batch(&mut self) -> JobResult<Option<ManagedBatch>> {
        if self.closed {
            return Ok(None);
        }
        if !self.started {
            self.open()?;
        }
        let Some(rows) = self.rows.pop_front() else {
            if self.gated {
                // shortcut: no cancel wakes this gate; only a killed forge child reaches it.
                GATE_ENTERED.store(true, std::sync::atomic::Ordering::SeqCst);
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(60));
                }
            }
            (self.source, self.transaction) = ("EOF", "COMMIT_ACK");
            (self.delivery, self.cleanup) = ("COMPLETE", "CLOSED");
            self.closed = true;
            return Ok(None);
        };
        let payloads = self.payloads.as_mut().expect("opened");
        Ok(Some(payloads.accept(&rows).map_err(OwnerError::from)?))
    }
    fn enumeration(&self) -> Option<Arc<Enumeration>> {
        None
    }
    /// The patched `open`: the stored output's producer, a reading source and an open
    /// transaction, with no connection.
    fn open(&mut self) -> JobResult<()> {
        if self.closed || self.started {
            return Err(JobError::store("PUBLIC_SAVED_SOURCE_REUSE"));
        }
        let request = &self.owner.request;
        let output =
            (request.output.as_ref()).ok_or_else(|| JobError::store("PUBLIC_SAVED_OUTPUT"))?;
        let producer = bind_stored_output(output, &request.route).map_err(OwnerError::from)?;
        let payloads =
            ExecutionPayloads::new(request, None, Some(producer)).map_err(OwnerError::from)?;
        self.payloads = Some(payloads);
        self.started = true;
        (self.source, self.transaction, self.delivery) = ("READING", "OPEN", "OPEN");
        Ok(())
    }
    /// The real `close` of an owner the patched `__next__` closed is a no-op.
    fn close(&mut self) {
        if !self.closed {
            self.closed = true;
            self.cleanup = "CLOSED";
        }
    }
}

thread_local! {
    /// `PendingClose.close`'s calls in this thread, and the error its next call raises before
    /// it touches its runtime (Python's tests hand a close handle a pending whose `close`
    /// counts its calls and raises once).
    pub static PENDING_CLOSE: RefCell<(usize, Option<JobError>)> = const { RefCell::new((0, None)) };
}

/// `PendingClose.close`'s entry hook: count the call and raise the armed error once.
pub fn pending_close() -> JobResult<()> {
    PENDING_CLOSE.with_borrow_mut(|(calls, armed)| {
        *calls += 1;
        armed.take().map_or(Ok(()), Err)
    })
}
