//! Mirror of `pietto._project.project_job_runtime` (`src/pietto/_project/project_job_runtime.py`, 1758 lines; Pietto 191f0eed).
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

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::os::fd::{AsFd, OwnedFd};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use indexmap::IndexMap;
use pietto_exec::_project::project_execution_template::{
    ExecutionBinding, ExecutionTemplate, bind_values, named_values,
};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_project_base::_project::project_compiled_schema as schema;
use pyvalue::json::Value as Json;
use pyvalue::{PyError, PyErrorKind, PyStr};
use rusqlite::{Connection, OptionalExtension};
use rustix::fs::{FileType, FlockOperation, Mode, OFlags};

use crate::_project::project_job_capture::{
    CaptureOwner, CaptureSession, begin_capture, stored_binding,
};
use crate::_project::project_job_collection::{CollectionReport, collect};
use crate::_project::project_job_extraction::{
    ContinuationSession, accept_recovery, begin_continuation, begin_extraction,
};
use crate::_project::project_job_publication as p;
use crate::_project::project_job_replay::{self as r, Delivery};
use crate::_project::project_job_sink::open_sink;
use crate::_project::project_job_store::{
    _json, AttemptHandle, CONTROL_OPERATIONS, Publisher, cancel_job, charge, claim_publisher,
    interrupt_attempt, job_record, limit_of, new_operation, object, open_attempt, record_attempt,
    record_not_executed,
};
use crate::_project::project_job_workspace::{
    CONTROL_RESERVE, JobError, JobResult, JobStoreError, Number, Workspace, identity_of,
    new_identity, open_workspace, read, stat_at, supports, valid_identity, write,
};
use crate::py::DeliveryOrSavedScopeEnd;
use pietto_exec::_project::project_execution::{ExecutionLimits, Verify};
use pietto_exec::_project::project_execution_mysql::MySQLShared;
use pietto_exec::_project::project_execution_postgres::{CancelSignal, PostgresControl};
use pietto_exec::_project::project_execution_postgres_adbc::AdbcControl;
use pietto_exec::_project::project_public_execution::AttemptOwner;
use pietto_exec::_project::project_public_r2_proposal::{
    LiveR2Preparation, R2SourceInput, prepare_refinement_for_binding,
};
use pietto_exec::_project::project_refinement::{LiveR2Witness, RefinedQuery};
use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;

/// py: `_project/project_job_runtime.py:61`
pub const MODES: &[&str] = &["CAPTURE", "RELAY", "RECOVER", "REPLAY", "PUBLISH"];

/// py: `_project/project_job_runtime.py:62`
pub const LOCK: &str = "runtime.lock";

/// py: `_project/project_job_runtime.py:63`
pub const MIB: i64 = 1024 * 1024;

/// py: `_project/project_job_runtime.py:64`
pub const MAX_UNIT_SECONDS: i64 = 86400;

/// py: `_project/project_job_runtime.py:65`
pub const MAX_EVENTS: i64 = 64;

/// py: `_project/project_job_runtime.py:68`
pub const PARK_SECONDS: f64 = 0.05;

/// py: `_project/project_job_runtime.py:71`
pub use crate::_project::project_job_chunks::MAX_FILE_BYTES as FRAME;

// py: `_project/project_job_runtime.py:72-73`: `_ADMITTED` and `_OWNERS` are the private
// `Admission._admitted` flag and `RuntimeOwner`'s private constructor.

/// py: `_project/project_job_runtime.py:77`
/// The aggregate envelope of one runtime incarnation (frozen, recorded).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Policy {
    pub connections: i64,
    pub workers: i64,
    pub queue: i64,
    pub memory: i64,
    pub durable: i64,
    pub operations: i64,
    pub overtakes: i64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            connections: 3,
            workers: 3,
            queue: 8,
            memory: 512 * MIB,
            durable: 64 * MIB,
            operations: 65536,
            overtakes: 4,
        }
    }
}

/// py: `_project/project_job_runtime.py:90`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Vector {
    pub connections: i64,
    pub workers: i64,
    pub memory: i64,
    pub durable: i64,
    pub operations: i64,
}

/// py: `_project/project_job_runtime.py:100`
pub const _FIELDS: &[&str] = &["connections", "workers", "memory", "durable", "operations"];

/// py: `_project/project_job_runtime.py:103`
pub fn _total(vectors: &[Vector]) -> Vector {
    vectors.iter().fold(
        Vector {
            connections: 0,
            workers: 0,
            memory: 0,
            durable: 0,
            operations: 0,
        },
        |t, v| Vector {
            connections: t.connections + v.connections,
            workers: t.workers + v.workers,
            memory: t.memory + v.memory,
            durable: t.durable + v.durable,
            operations: t.operations + v.operations,
        },
    )
}

/// py: `_project/project_job_runtime.py:107`
/// The first exceeded aggregate bound (the limiting resource), if any. (Sums saturate: a
/// caller's huge `durable` is refused as Python's unbounded sum is.)
pub fn _fits(used: &Vector, add: &Vector, policy: &Policy) -> Option<&'static str> {
    [
        (
            "connections",
            used.connections,
            add.connections,
            policy.connections,
        ),
        ("workers", used.workers, add.workers, policy.workers),
        ("memory", used.memory, add.memory, policy.memory),
        ("durable", used.durable, add.durable, policy.durable),
        (
            "operations",
            used.operations,
            add.operations,
            policy.operations,
        ),
    ]
    .into_iter()
    .find_map(|(name, used, add, bound)| (used.saturating_add(add) > bound).then_some(name))
}

/// py: `_project/project_job_runtime.py:115` (the `int` type checks are the Rust types).
pub fn _policy_text(policy: &Policy, workspace: &Workspace) -> JobResult<String> {
    if !((1..=8).contains(&policy.connections)
        && (1..=8).contains(&policy.workers)
        && (0..=64).contains(&policy.queue)
        && (64 * MIB..=4096 * MIB).contains(&policy.memory)
        && (0..=workspace.budget - CONTROL_RESERVE).contains(&policy.durable)
        && (0..=limit_of("operation") - CONTROL_OPERATIONS).contains(&policy.operations)
        && (0..=16).contains(&policy.overtakes))
    {
        return Err(JobError::store("RUNTIME_POLICY"));
    }
    let int = |i: i64| Json::Int(pyvalue::PyInt::from(i));
    let text = _json(&object(vec![
        ("connections", int(policy.connections)),
        ("workers", int(policy.workers)),
        ("queue", int(policy.queue)),
        ("memory", int(policy.memory)),
        ("durable", int(policy.durable)),
        ("operations", int(policy.operations)),
        ("overtakes", int(policy.overtakes)),
    ]))?;
    Ok(text.as_str().expect("ASCII").to_owned())
}

/// py: `_project/project_job_runtime.py:133`
/// Process-local proof that this process holds a workspace's runtime lock as one exact
/// incarnation; never copied, serialized or passed to a process. Only `claim_runtime` makes
/// one (the private fields), which is what Python's `_OWNERS` registry checks.
#[derive(Debug)]
pub struct RuntimeOwner {
    pub root: String,
    pub workspace: String,
    pub epoch: i64,
    pub instance: String,
    pub policy: Policy,
    /// Shared by the runtime's control and worker threads.
    _fd: Mutex<Option<OwnedFd>>,
    _pid: rustix::process::Pid,
}
impl PartialEq for RuntimeOwner {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for RuntimeOwner {}
impl std::hash::Hash for RuntimeOwner {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl RuntimeOwner {
    /// py: line 153
    pub fn __repr__(&self) -> String {
        format!("RuntimeOwner(epoch={})", self.epoch)
    }
    /// py: line 156
    pub fn __reduce_ex__(&self) -> JobResult<()> {
        Err(JobError::store("RUNTIME_OWNER_COPY"))
    }
    /// py: line 159
    pub fn release(&self) {
        if self._pid == rustix::process::getpid() {
            drop(
                self._fd
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .take(),
            );
        }
    }
}

/// py: `_project/project_job_runtime.py:165`
pub fn owning<'a>(
    owner: &'a Arc<RuntimeOwner>,
    workspace: &Workspace,
) -> JobResult<&'a Arc<RuntimeOwner>> {
    if owner._pid != rustix::process::getpid()
        || owner
            ._fd
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_none()
        || owner.workspace != workspace.identity
    {
        return Err(JobError::store("RUNTIME_OWNER"));
    }
    Ok(owner)
}

/// py: `_project/project_job_runtime.py:177`
/// The current incarnation is still the latest one (in the caller's txn).
pub fn fence(c: &Connection, owner: &RuntimeOwner) -> JobResult<()> {
    let latest = c
        .query_row(
            "SELECT epoch, instance FROM runtime_owner ORDER BY epoch DESC LIMIT 1",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    if latest.as_ref().map(|(e, i)| (*e, i.as_str()))
        != Some((owner.epoch, owner.instance.as_str()))
    {
        return Err(JobError::store("RUNTIME_STALE"));
    }
    Ok(())
}

/// py: `_project/project_job_runtime.py:185`
/// Nonblocking same-host ownership, then a durable higher epoch; no steal.
pub fn claim_runtime(workspace: &Arc<Workspace>, policy: &Policy) -> JobResult<Arc<RuntimeOwner>> {
    if !supports(workspace, "bounded-job-runtime") {
        return Err(JobError::store("WORKSPACE_RUNTIME_FORMAT"));
    }
    let text = _policy_text(policy, workspace)?;
    let locks = workspace.locks_fd()?;
    let fd = rustix::fs::openat(
        &*locks,
        LOCK,
        OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    )?;
    let state = rustix::fs::fstat(&fd)?;
    if FileType::from_raw_mode(state.st_mode) != FileType::RegularFile
        || state.st_uid != rustix::process::geteuid().as_raw()
        || state.st_mode & 0o077 != 0
        || state.st_nlink != 1
    {
        return Err(JobError::store("RUNTIME_LOCK_OBJECT"));
    }
    match rustix::fs::flock(&fd, FlockOperation::NonBlockingLockExclusive) {
        Err(rustix::io::Errno::WOULDBLOCK) => return Err(JobError::store("RUNTIME_BUSY")),
        other => other?,
    }
    let current = stat_at(locks.as_fd(), LOCK)?;
    drop(locks);
    if identity_of(&current) != identity_of(&state) {
        return Err(JobError::store("RUNTIME_LOCK_OBJECT"));
    }
    let instance = new_identity("run");
    let epoch = write(workspace, |c| {
        let epoch = c.query_row(
            "SELECT coalesce(max(epoch), 0) FROM runtime_owner",
            [],
            |r| r.get::<_, i64>(0),
        )? + 1;
        c.execute(
            "INSERT INTO runtime_owner(epoch, instance, policy) VALUES (?, ?, ?)",
            rusqlite::params![epoch, instance, text],
        )?;
        Ok(epoch)
    })?;
    Ok(Arc::new(RuntimeOwner {
        root: workspace.root.clone(),
        workspace: workspace.identity.clone(),
        epoch,
        instance,
        policy: policy.clone(),
        _fd: Mutex::new(Some(fd)),
        _pid: rustix::process::getpid(),
    }))
}

/// py: `_project/project_job_runtime.py:238`
/// A process-local admitted unit allowance of one runtime incarnation; the only authority a v7
/// capture has to claim chunk files. Never copied. Only this module makes one (the private
/// field), and `_admitted` is its membership in Python's `_ADMITTED` registry: set when the
/// runtime makes it, cleared when the runtime settles it.
#[derive(Debug)]
pub struct Admission {
    pub identity: String,
    pub workspace: String,
    pub job: String,
    pub runtime: i64,
    pub mode: String,
    pub durable: i64,
    pub _pid: rustix::process::Pid,
    _admitted: AtomicBool,
}
impl PartialEq for Admission {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for Admission {}
impl std::hash::Hash for Admission {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl Admission {
    /// A new admission of this process, added to `_ADMITTED`.
    fn new(
        identity: &str,
        workspace: &str,
        job: &str,
        runtime: i64,
        mode: &str,
        durable: i64,
    ) -> Arc<Self> {
        Arc::new(Self {
            identity: identity.to_owned(),
            workspace: workspace.to_owned(),
            job: job.to_owned(),
            runtime,
            mode: mode.to_owned(),
            durable,
            _pid: rustix::process::getpid(),
            _admitted: AtomicBool::new(true),
        })
    }
    /// py: line 250
    pub fn __reduce_ex__(&self) -> JobResult<()> {
        Err(JobError::store("RUNTIME_ADMISSION_COPY"))
    }
}

/// py: `_project/project_job_runtime.py:254`
/// A live admission of this process, workspace and job (else refusal).
pub fn admitted<'a>(
    admission: &'a Arc<Admission>,
    workspace: &Workspace,
    job: &str,
) -> JobResult<&'a Arc<Admission>> {
    if !admission._admitted.load(Ordering::SeqCst)
        || admission._pid != rustix::process::getpid()
        || (admission.workspace.as_str(), admission.job.as_str())
            != (workspace.identity.as_str(), job)
    {
        return Err(JobError::store("RUNTIME_ADMISSION_REQUIRED"));
    }
    Ok(admission)
}

/// py: `_project/project_job_runtime.py:266`
/// Durable all-or-none reservation against committed accounting and every outstanding
/// reservation, under the writer lock.
pub fn _insert_admission(
    c: &Connection,
    workspace: &Workspace,
    owner: &RuntimeOwner,
    identity: &str,
    job: &str,
    mode: &str,
    vector: &Vector,
) -> JobResult<()> {
    #[cfg(test)]
    if let Some(error) = crate::_project::project_job_workspace::fault::at(
        "_insert_admission",
        &workspace.root,
        None,
    ) {
        return Err(error);
    }
    fence(c, owner)?;
    if c.query_row("SELECT 1 FROM job WHERE identity = ?", [job], |_| Ok(()))
        .optional()?
        .is_none()
    {
        return Err(JobError::store("JOB_UNKNOWN"));
    }
    let count = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0));
    if count("SELECT count(*) FROM admission")? >= limit_of("admission") {
        return Err(JobError::store("STORE_LIMIT"));
    }
    charge(c, workspace, vector.durable, false)?;
    let reserved = count(
        "SELECT coalesce(sum(a.operations), 0) FROM admission a WHERE NOT EXISTS (SELECT 1 FROM admission_settlement s WHERE s.admission = a.identity)",
    )?;
    if count("SELECT count(*) FROM operation")? + reserved + vector.operations + CONTROL_OPERATIONS
        > limit_of("operation")
    {
        return Err(JobError::store("STORE_LIMIT"));
    }
    let int = |i: i64| Json::Int(pyvalue::PyInt::from(i));
    let text = _json(&object(vec![
        ("connections", int(vector.connections)),
        ("workers", int(vector.workers)),
        ("memory", int(vector.memory)),
        ("durable", int(vector.durable)),
        ("operations", int(vector.operations)),
    ]))?;
    c.execute(
        "INSERT INTO admission(identity, job, runtime, mode, vector, durable, operations) VALUES (?, ?, ?, ?, ?, ?, ?)",
        rusqlite::params![
            identity,
            job,
            owner.epoch,
            mode,
            text.as_str().expect("ASCII"),
            vector.durable,
            vector.operations
        ],
    )?;
    Ok(())
}

/// py: `_project/project_job_runtime.py:303`
/// The durable admission and its settlement as recorded (query result).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AdmissionFact {
    pub identity: String,
    pub job: String,
    pub runtime: i64,
    pub mode: String,
    pub vector: String,
    pub durable: i64,
    pub operations: i64,
    pub claimed: i64,
    pub settlement: Option<(i64, String, i64)>,
}

/// py: `_project/project_job_runtime.py:317`
/// None only when the admission is known absent (never on IO failure).
pub fn admission_fact(workspace: &Workspace, identity: &str) -> JobResult<Option<AdmissionFact>> {
    if !valid_identity(identity, "adm") {
        return Err(JobError::store("RUNTIME_ADMISSION_UNKNOWN"));
    }
    let (row, settled) = read(workspace, |c| {
        let row = c
            .query_row(
                "SELECT identity, job, runtime, mode, vector, durable, operations, (SELECT coalesce(sum(bytes), 0) FROM chunk_claim k WHERE k.admission = a.identity) FROM admission a WHERE identity = ?",
                [identity],
                |r| {
                    Ok(AdmissionFact {
                        identity: r.get(0)?,
                        job: r.get(1)?,
                        runtime: r.get(2)?,
                        mode: r.get(3)?,
                        vector: r.get(4)?,
                        durable: r.get(5)?,
                        operations: r.get(6)?,
                        claimed: r.get(7)?,
                        settlement: None,
                    })
                },
            )
            .optional()?;
        let settled = c
            .query_row(
                "SELECT runtime, kind, claimed FROM admission_settlement WHERE admission = ?",
                [identity],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        Ok((row, settled))
    })?;
    Ok(row.map(|fact| AdmissionFact {
        settlement: settled,
        ..fact
    }))
}

/// py: `_project/project_job_runtime.py:343`
/// Exactly once per admission: RELEASED by its own incarnation, RECONCILED by a later one. A
/// repeat returns the original.
pub fn settle(
    workspace: &Workspace,
    owner: &Arc<RuntimeOwner>,
    identity: &str,
) -> JobResult<AdmissionFact> {
    let owner = owning(owner, workspace)?;
    if !valid_identity(identity, "adm") {
        return Err(JobError::store("RUNTIME_ADMISSION_UNKNOWN"));
    }
    write(workspace, |c| {
        fence(c, owner)?;
        let row = c
            .query_row(
                "SELECT runtime, (SELECT coalesce(sum(bytes), 0) FROM chunk_claim k WHERE k.admission = a.identity) FROM admission a WHERE identity = ?",
                [identity],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()?;
        let Some((runtime, claimed)) = row else {
            return Err(JobError::store("RUNTIME_ADMISSION_UNKNOWN"));
        };
        if c.query_row(
            "SELECT 1 FROM admission_settlement WHERE admission = ?",
            [identity],
            |_| Ok(()),
        )
        .optional()?
        .is_some()
        {
            return Ok(());
        }
        let kind = if runtime == owner.epoch {
            "RELEASED"
        } else {
            "RECONCILED"
        };
        c.execute(
            "INSERT INTO admission_settlement(admission, runtime, kind, claimed) VALUES (?, ?, ?, ?)",
            rusqlite::params![identity, owner.epoch, kind, claimed],
        )?;
        Ok(())
    })?;
    Ok(admission_fact(workspace, identity)?.expect("settled admissions stay"))
}

/// py: `_project/project_job_runtime.py:376`
/// Settle (RECONCILED) every open admission of an EARLIER incarnation; nothing is restarted.
/// (The `int` type check of `limit` is the Rust type.)
pub fn reconcile(
    workspace: &Workspace,
    owner: &Arc<RuntimeOwner>,
    limit: i64,
) -> JobResult<Vec<(String, i64)>> {
    let owner = owning(owner, workspace)?;
    if !(1..=4096).contains(&limit) {
        return Err(JobError::store("RUNTIME_BOUND"));
    }
    write(workspace, |c| {
        fence(c, owner)?;
        let rows = c
            .prepare(
                "SELECT a.identity, (SELECT coalesce(sum(bytes), 0) FROM chunk_claim k WHERE k.admission = a.identity) FROM admission a WHERE a.runtime < ? AND NOT EXISTS (SELECT 1 FROM admission_settlement s WHERE s.admission = a.identity) ORDER BY a.identity LIMIT ?",
            )?
            .query_map([owner.epoch, limit], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut insert = c.prepare(
            "INSERT INTO admission_settlement(admission, runtime, kind, claimed) VALUES (?, ?, 'RECONCILED', ?)",
        )?;
        for (identity, claimed) in &rows {
            insert.execute(rusqlite::params![identity, owner.epoch, claimed])?;
        }
        Ok(rows)
    })
}

/// The control lane's face of a route's native owner (`record.owner`): its `cancel()` reaches
/// the attempt from another thread; the worker thread keeps the owner itself.
#[derive(Clone)]
pub enum NativeOwner {
    Postgres(Arc<PostgresControl>),
    PostgresAdbc(Arc<AdbcControl>),
    MySQL(Arc<MySQLShared>),
}
impl NativeOwner {
    /// `owner.cancel()` (not a deadline).
    pub fn cancel(&self) -> CancelSignal {
        match self {
            Self::Postgres(control) => control.cancel(false),
            Self::PostgresAdbc(control) => control.cancel(false),
            Self::MySQL(control) => control.cancel(false),
        }
    }
}
impl std::fmt::Debug for NativeOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Postgres(_) => "PostgresExecution",
            Self::PostgresAdbc(_) => "PostgresADBCExecution",
            Self::MySQL(_) => "MySQLExecution",
        })
    }
}

/// py: `_project/project_job_runtime.py:408`
/// Explicit in-process host inputs of one native attempt; never stored or pickled. `clock` is no
/// host input: a recovery takes it from the accepted extraction specification.
///
/// Python's one `live_r2` field holds a caller's preparation (the authority
/// `prepare_refinement_for_binding` reads) until `replace` puts the prepared witness there;
/// Rust keeps the two as `live_r2` and `witness`.
#[derive(Clone)]
pub struct NativeSource {
    pub route: String,
    pub access: Access,
    pub schemas: Vec<String>,
    /// The deployment premise's `verify`.
    pub verify: Verify,
    pub limits: ExecutionLimits,
    pub isolation: String,
    pub refinement: Option<Arc<RefinedQuery>>,
    pub live_r2: Option<Arc<LiveR2Preparation>>,
    pub witness: Option<Arc<LiveR2Witness>>,
    pub clock: Option<String>,
    /// The composition root's `supported_compatibility()`, which Python's
    /// `prepare_compiled_execution` reads itself.
    pub supported: Vec<schema::Value>,
}
impl std::fmt::Debug for NativeSource {
    /// The dataclass repr: `access`, `refinement` and `live_r2` are `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeSource")
            .field("route", &self.route)
            .field("schemas", &self.schemas)
            .field("verify", &self.verify)
            .field("limits", &self.limits)
            .field("isolation", &self.isolation)
            .field("clock", &self.clock)
            .finish()
    }
}
impl PartialEq for NativeSource {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for NativeSource {}
impl std::hash::Hash for NativeSource {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl NativeSource {
    /// py: line 423
    pub fn __reduce_ex__(&self) -> JobResult<()> {
        Err(JobError::store("RUNTIME_SOURCE_COPY"))
    }
}

/// py: `_project/project_job_runtime.py:428`
#[derive(Debug)]
pub struct SinkTarget {
    pub root: String,
    pub identity: String,
    pub namespace: String,
    pub epoch: i64,
    pub retention: String,
    pub busy_seconds: f64,
    pub budget_bytes: Option<i64>,
}
impl PartialEq for SinkTarget {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for SinkTarget {}
impl std::hash::Hash for SinkTarget {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// The caller's fresh `trust` triple (pin, producer, compatibility), with the
/// `supported_compatibility()` that `load_job` compares it against (Python reads that at the call).
#[derive(Debug, Clone)]
pub struct Trust {
    pub pin: String,
    pub producer: String,
    pub compatibility: Vec<schema::Value>,
    pub supported: Vec<schema::Value>,
}

/// `pin, producer, compatibility = unit.trust`: `None` is Python's `trust=()`.
fn _trust(unit: &Unit) -> JobResult<&Trust> {
    unit.trust.as_ref().ok_or_else(|| {
        JobError::Py(PyError {
            kind: PyErrorKind::ValueError,
            message: "not enough values to unpack (expected 3, got 0)".to_owned(),
        })
    })
}

/// How a run ended other than well, for the words of its reply.
pub struct Ended<'a> {
    /// What the run raised, in its steps or in closing.
    pub error: Option<&'a JobError>,
    /// The attempt's own native owner.
    pub owner: Option<&'a dyn AttemptOwner>,
    /// The runtime stopped the unit at its deadline.
    pub deadline: bool,
    pub cancelled: bool,
}

/// The failure of a run as the caller's reply gives it, in JSON (`Failure` is above this crate).
pub type Classify = fn(&Ended<'_>) -> Option<String>;

/// py: `_project/project_job_runtime.py:441`
/// One typed unit request. `trust` is the caller's fresh (pin, producer, compatibility);
/// `values` and `parameters` the caller's typed statement of the binding.
pub struct Unit {
    pub mode: String,
    pub root: String,
    pub workspace: String,
    pub job: String,
    pub generation: String,
    pub trust: Option<Trust>,
    pub seconds: i64,
    pub values: Vec<PyValue>,
    pub parameters: Option<IndexMap<String, PyValue>>,
    pub source: Option<Arc<NativeSource>>,
    pub durable: i64,
    pub operations: i64,
    pub extraction: bool,
    pub interrupt: bool,
    pub sink: Option<Arc<SinkTarget>>,
    pub rows: i64,
    pub checkpoint: Option<String>,
    pub closing: Option<String>,
    pub consumer: Option<String>,
    pub register: bool,
    pub scope: String,
    pub extent: i64,
    pub purpose: String,
    pub batch_rows: i64,
    /// The only unit of its runtime: no other can give it room, so it does not wait for any.
    pub alone: bool,
    /// The caller's own operation that this unit runs for.
    pub operation: Option<String>,
    pub classify: Option<Classify>,
    pub source_requirements: Option<Vec<R2SourceInput>>,
    /// A live in-process template (the live entry); `None` loads the stored bundle with the
    /// fresh `trust` inputs. Either way the stored binding must match.
    pub template: Option<Arc<ExecutionTemplate>>,
}
impl std::fmt::Debug for Unit {
    /// The dataclass repr: `root`, `trust`, `values`, `parameters`, `source`, `sink`,
    /// `source_requirements` and `template` are `repr=False`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Unit")
            .field("mode", &self.mode)
            .field("workspace", &self.workspace)
            .field("job", &self.job)
            .field("generation", &self.generation)
            .field("seconds", &self.seconds)
            .field("durable", &self.durable)
            .field("operations", &self.operations)
            .field("extraction", &self.extraction)
            .field("interrupt", &self.interrupt)
            .field("rows", &self.rows)
            .field("checkpoint", &self.checkpoint)
            .field("closing", &self.closing)
            .field("consumer", &self.consumer)
            .field("register", &self.register)
            .field("scope", &self.scope)
            .field("extent", &self.extent)
            .field("purpose", &self.purpose)
            .field("batch_rows", &self.batch_rows)
            .field("operation", &self.operation)
            .finish_non_exhaustive()
    }
}
impl PartialEq for Unit {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for Unit {}
impl std::hash::Hash for Unit {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl Unit {
    /// The dataclass with its defaults for every field after `trust`.
    pub fn new(
        mode: &str,
        root: &str,
        workspace: &str,
        job: &str,
        generation: &str,
        trust: Option<Trust>,
    ) -> Self {
        Self {
            mode: mode.to_owned(),
            root: root.to_owned(),
            workspace: workspace.to_owned(),
            job: job.to_owned(),
            generation: generation.to_owned(),
            trust,
            seconds: 3600,
            values: Vec::new(),
            parameters: None,
            source: None,
            durable: 0,
            operations: 4096,
            extraction: false,
            interrupt: false,
            alone: false,
            sink: None,
            rows: 4096,
            checkpoint: None,
            closing: None,
            consumer: None,
            register: true,
            scope: "complete_capture".to_owned(),
            extent: 0,
            purpose: "s17-runtime".to_owned(),
            batch_rows: 4096,
            operation: None,
            classify: None,
            source_requirements: None,
            template: None,
        }
    }
    /// py: line 476
    pub fn __reduce_ex__(&self) -> JobResult<()> {
        Err(JobError::store("RUNTIME_UNIT_COPY"))
    }
}

/// The modes whose unit runs a native owner over a `NativeSource`.
fn native(mode: &str) -> bool {
    matches!(mode, "CAPTURE" | "RELAY" | "RECOVER")
}

/// py: `_project/project_job_runtime.py:480`
/// The unit's bounded resource vector (a conservative reservation). (The `int` type checks are
/// the Rust types; Python's unbounded products saturate, which `_fits` refuses alike.)
pub fn vector(unit: &Unit) -> JobResult<Vector> {
    let bound = || JobError::store("RUNTIME_UNIT_BOUND");
    if !MODES.contains(&unit.mode.as_str()) {
        return Err(JobError::store("RUNTIME_UNIT"));
    }
    if !(1..=65536).contains(&unit.operations) {
        return Err(bound());
    }
    if native(&unit.mode) {
        let Some(source) = &unit.source else {
            return Err(JobError::store("RUNTIME_UNIT"));
        };
        let batch = source.limits.batch_bytes;
        if batch <= 0 || unit.durable < 0 {
            return Err(bound());
        }
        let held = if unit.mode == "CAPTURE" { 2 } else { 3 };
        return Ok(Vector {
            connections: 1,
            workers: 1,
            memory: batch.saturating_mul(2).saturating_add(held * FRAME),
            durable: unit.durable,
            operations: unit.operations,
        });
    }
    if unit.durable != 0 {
        return Err(bound());
    }
    let frames = if unit.mode == "REPLAY" { 3 } else { 2 };
    Ok(Vector {
        connections: 0,
        workers: 1,
        memory: frames * FRAME,
        durable: 0,
        operations: unit.operations,
    })
}

/// py: `_project/project_job_runtime.py:505`
/// A bounded read-only observation; never authority, never a durable fact by itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UnitState {
    pub handle: String,
    pub mode: String,
    pub job: String,
    pub generation: String,
    pub state: String,
    pub activity: Option<String>,
    pub limiting: Option<String>,
    pub terminal: Option<String>,
    pub failure: Option<String>,
    /// `failure` in the words of the reply, as `Unit.classify` gives it.
    pub reason: Option<String>,
    pub cancel: (bool, Option<CancelSignal>),
    pub durable_cancel: String,
    pub settlement: String,
    pub counters: Vec<(String, i64)>,
    pub events: Vec<(i64, String)>,
}

/// py: `_project/project_job_runtime.py:525`
/// Internal: a requested cancel/stop observed at a worker checkpoint.
#[derive(Debug, Clone)]
pub struct _Stop {}

/// What a worker step raises: the internal `_Stop`, or an exception that propagates.
#[derive(Debug)]
pub enum Raised {
    Stop(_Stop),
    Error(JobError),
}
impl From<JobError> for Raised {
    fn from(error: JobError) -> Self {
        Self::Error(error)
    }
}

/// py: `_project/project_job_runtime.py:529`
/// Coordinator bookkeeping of one unit; it lives in the runtime's mutex-guarded state, so every
/// field is guarded by the mutex.
#[derive(Debug)]
pub struct _Record {
    pub unit: Arc<Unit>,
    pub handle: String,
    pub vector: Vector,
    pub state: String,
    pub activity: Option<String>,
    pub limiting: Option<String>,
    pub terminal: Option<String>,
    pub failure: Option<String>,
    pub reason: Option<String>,
    pub cancel_requested: bool,
    pub stop: bool,
    pub signal: Option<CancelSignal>,
    pub durable_cancel: String,
    pub settlement: String,
    pub owner: Option<Arc<NativeOwner>>,
    pub overtaken: i64,
    pub deadline: f64,
    pub thread: Option<Arc<JoinHandle<()>>>,
    /// Holds its vector in `Runtime._used`.
    pub reserved: bool,
    pub resume: i64,
    /// The `resume` count at which the unit last stopped to wait for relief.
    pub parked: i64,
    pub outbox: Option<Arc<Delivery>>,
    pub acks: VecDeque<Arc<Delivery>>,
    pub counters: BTreeMap<String, i64>,
    pub events: VecDeque<(i64, String)>,
}
impl PartialEq for _Record {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _Record {}
impl std::hash::Hash for _Record {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl _Record {
    /// py: line 558
    pub fn new(unit: Arc<Unit>, handle: &str, vector: Vector, deadline: f64) -> Self {
        Self {
            unit,
            handle: handle.to_owned(),
            vector,
            state: "QUEUED".to_owned(),
            activity: None,
            limiting: None,
            terminal: None,
            failure: None,
            reason: None,
            cancel_requested: false,
            stop: false,
            signal: None,
            durable_cancel: "NOT_REQUESTED".to_owned(),
            settlement: "NONE".to_owned(),
            owner: None,
            overtaken: 0,
            deadline,
            thread: None,
            reserved: false,
            resume: 0,
            parked: 0,
            outbox: None,
            acks: VecDeque::new(),
            counters: BTreeMap::new(),
            events: VecDeque::new(),
        }
    }
}

/// How the runtime opens each of its own workspace handles: `open_workspace`, or (differential
/// tests) an opener past the storage-profile check the Rust-linked SQLite fails (progress item 1).
pub type Opener = fn(&str, &str, Number) -> JobResult<Workspace>;

/// Python's `open_workspace` default `busy_seconds`.
const BUSY: Number = Number::Float(5.0);

const ZERO: Vector = Vector {
    connections: 0,
    workers: 0,
    memory: 0,
    durable: 0,
    operations: 0,
};

/// `time.monotonic_ns()` (CLOCK_MONOTONIC).
fn monotonic_ns() -> i64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    now.tv_sec * 1_000_000_000 + now.tv_nsec
}

/// `time.monotonic()`: the same clock in seconds.
fn monotonic() -> f64 {
    monotonic_ns() as f64 / 1e9
}

/// `thread.join(max(0.0, deadline - time.monotonic()))`: polls until the thread ends or the
/// deadline passes.
fn _join(thread: &JoinHandle<()>, deadline: f64) {
    while !thread.is_finished() {
        let remaining = deadline - monotonic();
        // `max(0.0, nan)` is 0.0: a NaN deadline joins with no wait.
        if remaining.is_nan() || remaining <= 0.0 {
            return;
        }
        std::thread::sleep(Duration::from_secs_f64(remaining.min(0.001)));
    }
}

/// `used - vector`, field by field.
fn _minus(used: &Vector, vector: &Vector) -> Vector {
    Vector {
        connections: used.connections - vector.connections,
        workers: used.workers - vector.workers,
        memory: used.memory - vector.memory,
        durable: used.durable - vector.durable,
        operations: used.operations - vector.operations,
    }
}

/// `type(error).__name__` and `str(error)` of an exception the runtime records as text.
/// shortcut: an `OSError` is named `OSError` with `[Errno N] text` (Python names the subclass and
/// may add a file name) and a `sqlite3.Error` gets rusqlite's text; upgrade if such a unit
/// failure must match the oracle byte for byte.
fn exception(error: &JobError) -> (String, String) {
    match error {
        JobError::Store(error) => ("JobStoreError".to_owned(), error.0.clone()),
        JobError::Compiled(error) => ("CompiledError".to_owned(), error.to_string()),
        JobError::Raised(error) | JobError::Driver { error, .. } => {
            (error.class.to_owned(), error.message.clone())
        }
        JobError::Py(error) => match (error.kind, error.message.split_once(": ")) {
            (PyErrorKind::KitUnsupported, Some((name, text))) => (name.to_owned(), text.to_owned()),
            _ => (error.kind.name().to_owned(), error.message.clone()),
        },
        JobError::Os(error) => {
            let text = error.to_string();
            let errno = error.raw_os_error().unwrap_or(0);
            let text = text
                .strip_suffix(&format!(" (os error {errno})"))
                .unwrap_or(&text);
            ("OSError".to_owned(), format!("[Errno {errno}] {text}"))
        }
        JobError::Sqlite(error) => ("Error".to_owned(), error.to_string()),
    }
}

/// `text[:limit]` (code points).
fn truncated(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

/// The durable cancellation outcome of a refused `cancel_job`.
fn _refused(error: &JobStoreError) -> String {
    if error.0 == "STORE_COMMIT_UNKNOWN" {
        "UNKNOWN".to_owned()
    } else {
        format!("REFUSED:{}", error.0)
    }
}

/// `KeyError: '<key>'` (pyvalue has no KeyError class; progress/jobs.md item 5).
fn key_error(key: &str) -> JobError {
    JobError::Py(PyError {
        kind: PyErrorKind::KitUnsupported,
        message: format!(
            "KeyError: {}",
            pyvalue::repr::repr_str(&pyvalue::PyStr::from(key))
        ),
    })
}

/// py: `_project/project_job_runtime.py:581`
/// Open the one coordinating incarnation of a v7 workspace in this process.
pub fn open_runtime(
    root: &str,
    expected_identity: &str,
    policy: &Policy,
    busy_seconds: Number,
) -> JobResult<Arc<Runtime>> {
    _open_runtime(
        root,
        expected_identity,
        policy,
        busy_seconds,
        open_workspace,
    )
}

/// `open_runtime` over `opener`.
pub fn _open_runtime(
    root: &str,
    expected_identity: &str,
    policy: &Policy,
    busy_seconds: Number,
    opener: Opener,
) -> JobResult<Arc<Runtime>> {
    let workspace = Arc::new(opener(root, expected_identity, BUSY)?);
    let owner = claim_runtime(&workspace, policy);
    // `finally: workspace.close()`: its failure replaces the claim's outcome.
    let owner = workspace.close().and(owner)?;
    Runtime::new(root, expected_identity, owner.clone(), busy_seconds, opener)
        .inspect_err(|_| owner.release())
}

/// `Runtime.cancel`'s reply: `{"requested": ..., "late": True}` for a unit that already ended,
/// else `{"requested": True, "late": False, "signal": <the owner's cancel reply or None>}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CancelReply {
    Late { requested: bool },
    Accepted { signal: Option<CancelSignal> },
}

/// `Runtime.close`'s report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloseReport {
    pub unjoined: Vec<String>,
    pub units: IndexMap<String, UnitState>,
    pub control_failure: Option<String>,
}

/// The fields Python's `Runtime._mutex` guards.
#[derive(Debug)]
struct _State {
    _queue: VecDeque<String>,
    _records: IndexMap<String, _Record>,
    _used: Vector,
    _closing: bool,
    _capacity: bool,
    _control_failure: Option<String>,
}
impl _State {
    /// py: line 873 (`Runtime._record`, on the guarded state).
    fn _record(&mut self, handle: &str) -> JobResult<&mut _Record> {
        self._records
            .get_mut(handle)
            .ok_or_else(|| JobError::store("RUNTIME_UNIT_UNKNOWN"))
    }
    /// A record the runtime itself holds the handle of.
    fn at(&mut self, handle: &str) -> &mut _Record {
        self._records.get_mut(handle).expect("a recorded handle")
    }
}

/// The worker's `context`: its own handles, the attempt it opened and the closers to run.
pub struct Context {
    pub closers: Vec<Box<dyn FnOnce() -> JobResult<()>>>,
    pub unit: Arc<Unit>,
    pub workspace: Option<Arc<Workspace>>,
    pub publisher: Option<Arc<Publisher>>,
    pub attempt: Option<Arc<AttemptHandle>>,
    /// The attempt's own native owner, this worker thread's (`record.owner` is its control).
    pub owner: Option<Rc<RefCell<dyn CaptureOwner>>>,
    pub session: Option<Session>,
}

/// `context["session"]`: a capture session or a continuation (the closure ends either).
pub enum Session {
    Capture(Rc<CaptureSession>),
    Continuation(Rc<ContinuationSession>),
}

/// A worker step's closure step (`context["closers"]` and `_closure`).
pub type Step = Box<dyn FnOnce() -> JobResult<()>>;

/// py: `_project/project_job_runtime.py:601`
/// One caller-created coordinator. Every public method is thread-safe; the mutex is a leaf held
/// only for bookkeeping (never across IO or native calls).
#[derive(Debug)]
pub struct Runtime {
    pub root: String,
    pub identity: String,
    pub owner: Arc<RuntimeOwner>,
    pub policy: Policy,
    pub _busy: Number,
    _opener: Opener,
    _mutex: Mutex<_State>,
    _cond: Condvar,
    _pid: rustix::process::Pid,
    _control: OnceLock<JoinHandle<()>>,
}
impl PartialEq for Runtime {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for Runtime {}
impl std::hash::Hash for Runtime {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl Runtime {
    /// py: line 605
    pub fn new(
        root: &str,
        identity: &str,
        owner: Arc<RuntimeOwner>,
        busy_seconds: Number,
        opener: Opener,
    ) -> JobResult<Arc<Self>> {
        let runtime = Arc::new(Self {
            root: root.to_owned(),
            identity: identity.to_owned(),
            policy: owner.policy.clone(),
            owner,
            _busy: busy_seconds,
            _opener: opener,
            _mutex: Mutex::new(_State {
                _queue: VecDeque::new(),
                _records: IndexMap::new(),
                _used: ZERO,
                _closing: false,
                _capacity: true,
                _control_failure: None,
            }),
            _cond: Condvar::new(),
            _pid: rustix::process::getpid(),
            _control: OnceLock::new(),
        });
        let control = Arc::clone(&runtime);
        let thread = _start(
            "pietto-runtime-control".to_owned(),
            &runtime.root,
            move || {
                control._control_loop();
            },
        )?;
        let _ = runtime._control.set(thread);
        Ok(runtime)
    }

    /// py: line 623
    pub fn __repr__(&self) -> String {
        format!("Runtime(epoch={})", self.owner.epoch)
    }

    /// py: line 626
    pub fn __reduce_ex__(&self) -> JobResult<()> {
        Err(JobError::store("RUNTIME_COPY"))
    }

    fn _lock(&self) -> MutexGuard<'_, _State> {
        self._mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `self._cond.wait(seconds)`.
    fn _wait<'a>(&self, state: MutexGuard<'a, _State>, seconds: f64) -> MutexGuard<'a, _State> {
        self._cond
            .wait_timeout(state, Duration::from_secs_f64(seconds))
            .unwrap_or_else(PoisonError::into_inner)
            .0
    }

    /// `open_workspace(self.root, expected_identity=self.identity, busy_seconds=busy)`.
    fn _open(&self, busy: Number) -> JobResult<Arc<Workspace>> {
        Ok(Arc::new((self._opener)(&self.root, &self.identity, busy)?))
    }

    /// A fresh handle for `body`, closed in a `finally` (whose failure replaces the outcome).
    fn _scoped<T>(&self, body: impl FnOnce(&Arc<Workspace>) -> JobResult<T>) -> JobResult<T> {
        let workspace = self._open(BUSY)?;
        let result = body(&workspace);
        workspace.close().and(result)
    }

    /// py: line 631
    /// Queue one unit; refused at once when its vector can never fit, its selected route's
    /// pinned drivers are not installed or the finite queue is full. Returns the admission
    /// identity (the query handle).
    pub fn submit(&self, unit: Arc<Unit>) -> JobResult<String> {
        if rustix::process::getpid() != self._pid {
            return Err(JobError::store("RUNTIME_FOREIGN_PROCESS"));
        }
        if (unit.root.as_str(), unit.workspace.as_str())
            != (self.root.as_str(), self.identity.as_str())
        {
            return Err(JobError::store("RUNTIME_UNIT"));
        }
        if !valid_identity(&unit.job, "job") || !valid_identity(&unit.generation, "gen") {
            return Err(JobError::store("RUNTIME_UNIT"));
        }
        if !(1..=MAX_UNIT_SECONDS).contains(&unit.seconds) {
            return Err(JobError::store("RUNTIME_UNIT_BOUND"));
        }
        let wanted = vector(&unit)?;
        if _fits(&ZERO, &wanted, &self.policy).is_some() {
            return Err(JobError::store("RUNTIME_UNIT_BOUND"));
        }
        if native(&unit.mode) {
            // vector() refused any other source for these modes.
            _drivers(&unit.source.as_ref().expect("a native source").route)?;
        }
        let handle = new_identity("adm");
        let deadline = monotonic() + unit.seconds as f64;
        let record = _Record::new(unit, &handle, wanted, deadline);
        let mut state = self._lock();
        if state._closing {
            return Err(JobError::store("RUNTIME_CLOSED"));
        }
        if state._queue.len() as i64 >= self.policy.queue {
            return Err(JobError::store("RUNTIME_QUEUE_FULL"));
        }
        state._records.insert(handle.clone(), record);
        state._queue.push_back(handle.clone());
        state._capacity = true;
        Self::_event(state.at(&handle), "QUEUED");
        self._cond.notify_all();
        Ok(handle)
    }

    /// py: line 670
    pub fn query(&self, handle: &str) -> JobResult<UnitState> {
        let mut state = self._lock();
        Ok(Self::_state(state._record(handle)?))
    }

    /// py: line 674
    /// Wait (bounded) for the unit's terminal; returns the current state.
    pub fn wait(&self, handle: &str, timeout: f64) -> JobResult<UnitState> {
        self._until(handle, timeout, |record| record.terminal.is_some())
    }

    /// py: line 686
    /// Wait (bounded) until the unit reports `activity` or ends.
    pub fn wait_activity(
        &self,
        handle: &str,
        activity: &str,
        timeout: f64,
    ) -> JobResult<UnitState> {
        self._until(handle, timeout, |record| {
            record.activity.as_deref() == Some(activity) || record.terminal.is_some()
        })
    }

    /// The bounded wait of `wait` and `wait_activity`.
    fn _until(
        &self,
        handle: &str,
        timeout: f64,
        done: impl Fn(&_Record) -> bool,
    ) -> JobResult<UnitState> {
        let deadline = monotonic() + timeout;
        let mut state = self._lock();
        state._record(handle)?;
        while !done(state.at(handle)) {
            let remaining = deadline - monotonic();
            if remaining <= 0.0 {
                break;
            }
            state = self._wait(state, remaining.min(1.0));
        }
        Ok(Self::_state(state.at(handle)))
    }

    /// py: line 698
    /// Control lane: O(1) acceptance (coalesced per unit), the owner's native cancel at once,
    /// the worker records the durable job cancellation.
    pub fn cancel(&self, handle: &str) -> JobResult<CancelReply> {
        let owner = {
            let mut state = self._lock();
            let record = state._record(handle)?;
            if record.terminal.is_some() {
                return Ok(CancelReply::Late {
                    requested: record.cancel_requested,
                });
            }
            let first = !record.cancel_requested;
            record.cancel_requested = true;
            Self::_event(record, "CANCEL_REQUESTED");
            let owner = if first { record.owner.clone() } else { None };
            self._cond.notify_all();
            owner
        };
        let mut signal = None;
        if let Some(owner) = owner {
            signal = Some(owner.cancel());
            let mut state = self._lock();
            let record = state.at(handle);
            record.signal = signal;
            Self::_event(record, "CANCEL_SIGNALLED");
        }
        Ok(CancelReply::Accepted { signal })
    }

    /// py: line 718
    /// Downstream relief for a RELAY unit waiting on its sink.
    pub fn resume(&self, handle: &str) -> JobResult<()> {
        let mut state = self._lock();
        state._record(handle)?.resume += 1;
        self._cond.notify_all();
        Ok(())
    }

    /// `resume`, then wait (bounded) until the unit ends or, that relief used, waits again.
    pub fn relieve(&self, handle: &str, timeout: f64) -> JobResult<UnitState> {
        self.resume(handle)?;
        let relief = self._lock()._record(handle)?.resume;
        self._until(handle, timeout, |record| {
            record.terminal.is_some() || record.parked >= relief
        })
    }

    /// py: line 724
    /// The REPLAY unit's one pending Delivery (not an acknowledgement).
    pub fn take(&self, handle: &str, timeout: f64) -> JobResult<Option<Arc<Delivery>>> {
        let deadline = monotonic() + timeout;
        let mut state = self._lock();
        state._record(handle)?;
        loop {
            let record = state.at(handle);
            if record.outbox.is_some() || record.terminal.is_some() {
                return Ok(record.outbox.clone());
            }
            let remaining = deadline - monotonic();
            if remaining <= 0.0 {
                return Ok(None);
            }
            state = self._wait(state, remaining.min(1.0));
        }
    }

    /// py: line 736
    /// The consumer's explicit acknowledgement request of that exact delivery; the worker
    /// performs the original S13 acknowledge.
    pub fn ack(&self, handle: &str, delivery: &Arc<Delivery>) -> JobResult<()> {
        let mut state = self._lock();
        let record = state._record(handle)?;
        if !record
            .outbox
            .as_ref()
            .is_some_and(|outbox| Arc::ptr_eq(outbox, delivery))
        {
            return Err(JobError::store("DELIVERY_FOREIGN"));
        }
        // deque(maxlen=1).append: the newest replaces any earlier one.
        record.acks.clear();
        record.acks.push_back(Arc::clone(delivery));
        self._cond.notify_all();
        Ok(())
    }

    /// py: line 746
    /// Admit a unit the caller runs itself (same accounting; no worker).
    pub fn grant(&self, job: &str, unit: Arc<Unit>) -> JobResult<Arc<Admission>> {
        let wanted = vector(&unit)?;
        {
            let mut state = self._lock();
            let limiting = _fits(&state._used, &wanted, &self.policy);
            if state._closing {
                return Err(JobError::store("RUNTIME_CLOSED"));
            }
            if let Some(limiting) = limiting {
                return Err(JobError::store(&format!("RUNTIME_CAPACITY:{limiting}")));
            }
            state._used = _total(&[state._used.clone(), wanted.clone()]);
        }
        let identity = new_identity("adm");
        let inserted = self._scoped(|workspace| {
            write(workspace, |c| {
                _insert_admission(
                    c,
                    workspace,
                    &self.owner,
                    &identity,
                    job,
                    &unit.mode,
                    &wanted,
                )
            })
        });
        if let Err(error) = inserted {
            let mut state = self._lock();
            state._used = _minus(&state._used, &wanted);
            return Err(error);
        }
        let admission = Admission::new(
            &identity,
            &self.identity,
            job,
            self.owner.epoch,
            &unit.mode,
            wanted.durable,
        );
        let mut record = _Record::new(unit, &identity, wanted, f64::INFINITY);
        record.state = "GRANTED".to_owned();
        record.reserved = true;
        self._lock()._records.insert(identity, record);
        Ok(admission)
    }

    /// py: line 790
    /// Settle a granted admission (once) and return its in-memory capacity.
    pub fn release(&self, admission: &Arc<Admission>) -> JobResult<AdmissionFact> {
        let fact = self._scoped(|workspace| settle(workspace, &self.owner, &admission.identity))?;
        admission._admitted.store(false, Ordering::SeqCst);
        let mut state = self._lock();
        if !state._records.contains_key(&admission.identity) {
            return Err(key_error(&admission.identity));
        }
        self._release(&mut state, &admission.identity)?;
        let record = state.at(&admission.identity);
        record.state = "TERMINAL".to_owned();
        record.terminal = Some("RELEASED".to_owned());
        record.settlement = "RELEASED".to_owned();
        Ok(fact)
    }

    /// py: line 808
    pub fn reconcile(&self) -> JobResult<Vec<(String, i64)>> {
        let rows = self._scoped(|workspace| reconcile(workspace, &self.owner, 256))?;
        let mut state = self._lock();
        state._capacity = true;
        self._cond.notify_all();
        Ok(rows)
    }

    /// py: line 819
    /// One bounded collection pass in the calling thread (its own handle); it yields when
    /// control requests are pending. (`**quanta` are `collect`'s three bounds.)
    pub fn collect(
        &self,
        max_members: i64,
        max_bytes: i64,
        max_generations: i64,
    ) -> JobResult<CollectionReport> {
        let pending = || self._pending();
        let report = self._scoped(|workspace| {
            collect(
                workspace,
                &self.owner,
                max_members,
                max_bytes,
                max_generations,
                Some(&pending),
            )
        })?;
        let mut state = self._lock();
        state._capacity = true;
        self._cond.notify_all();
        Ok(report)
    }

    /// py: line 834
    /// Finite shutdown: no new admissions, queued units stopped, running units stopped through
    /// their own owners (not a durable job cancel), owned threads joined. An unjoined worker
    /// keeps the runtime lock.
    pub fn close(&self, timeout: f64) -> CloseReport {
        let owners = {
            let mut state = self._lock();
            state._closing = true;
            while let Some(handle) = state._queue.pop_front() {
                // A queued unit holds no reservation: nothing to return, nothing to refuse.
                let _ = self._finish(&mut state, &handle, "STOPPED_CLOSE", None);
            }
            let mut owners = Vec::new();
            for record in state._records.values_mut() {
                if record.terminal.is_none() && record.state != "GRANTED" {
                    record.stop = true;
                    owners.extend(record.owner.clone());
                }
            }
            self._cond.notify_all();
            owners
        };
        for owner in owners {
            owner.cancel();
        }
        let deadline = monotonic() + timeout;
        // The control thread exits only once every unit is terminal; workers it started
        // meanwhile are then in the list read below.
        let control = self._control.get().expect("started in new");
        _join(control, deadline);
        let threads: Vec<Arc<JoinHandle<()>>> = self
            ._lock()
            ._records
            .values()
            .filter_map(|record| record.thread.clone())
            .collect();
        for thread in &threads {
            _join(thread, deadline);
        }
        let unjoined: Vec<String> = threads
            .iter()
            .map(|thread| &**thread)
            .chain([control])
            .filter(|thread| !thread.is_finished())
            .map(|thread| thread.thread().name().unwrap_or_default().to_owned())
            .collect();
        if unjoined.is_empty() {
            self.owner.release();
        }
        let state = self._lock();
        CloseReport {
            unjoined,
            units: state
                ._records
                .iter()
                .map(|(handle, record)| (handle.clone(), Self::_state(record)))
                .collect(),
            control_failure: state._control_failure.clone(),
        }
    }

    /// py: line 879
    pub fn _event(record: &mut _Record, kind: &str) {
        if record.events.len() == MAX_EVENTS as usize {
            record.events.pop_front();
        }
        record.events.push_back((monotonic_ns(), kind.to_owned()));
    }

    /// py: line 882
    pub fn _count(&self, handle: &str, name: &str, value: i64, peak: bool) {
        let mut state = self._lock();
        let counter = state
            .at(handle)
            .counters
            .entry(name.to_owned())
            .or_insert(0);
        *counter = if peak {
            (*counter).max(value)
        } else {
            *counter + value
        };
    }

    /// py: line 887
    pub fn _state(record: &_Record) -> UnitState {
        let unit = &record.unit;
        UnitState {
            handle: record.handle.clone(),
            mode: unit.mode.clone(),
            job: unit.job.clone(),
            generation: unit.generation.clone(),
            state: record.state.clone(),
            activity: record.activity.clone(),
            limiting: record.limiting.clone(),
            terminal: record.terminal.clone(),
            failure: record.failure.clone(),
            reason: record.reason.clone(),
            cancel: (record.cancel_requested, record.signal),
            durable_cancel: record.durable_cancel.clone(),
            settlement: record.settlement.clone(),
            counters: record
                .counters
                .iter()
                .map(|(name, value)| (name.clone(), *value))
                .collect(),
            events: record.events.iter().cloned().collect(),
        }
    }

    /// py: line 906
    /// A control request not yet observed by its worker (GC yields to it).
    pub fn _pending(&self) -> bool {
        self._lock()._records.values().any(|record| {
            record.cancel_requested
                && record.terminal.is_none()
                && record.durable_cancel == "NOT_REQUESTED"
        })
    }

    /// `runtime._used`: the in-memory reservations held now.
    pub fn _used(&self) -> Vector {
        self._lock()._used.clone()
    }

    /// py: line 916
    /// Return a held reservation exactly once (caller holds the mutex).
    fn _release(&self, state: &mut _State, handle: &str) -> JobResult<()> {
        let record = state.at(handle);
        if record.reserved {
            record.reserved = false;
            let vector = record.vector.clone();
            state._used = _minus(&state._used, &vector);
            let used = &state._used;
            if [
                used.connections,
                used.workers,
                used.memory,
                used.durable,
                used.operations,
            ]
            .iter()
            .any(|value| *value < 0)
            {
                return Err(JobError::store("RUNTIME_ACCOUNTING"));
            }
            state._capacity = true;
        }
        Ok(())
    }

    /// Give the unit's reply its reason, the first that is found (caller holds the mutex). A wait
    /// for a sink has one too, which [`Self::_goes_on`] takes back.
    fn _explain(record: &mut _Record, error: Option<&JobError>, owner: Option<&dyn AttemptOwner>) {
        if record.reason.is_none() {
            record.reason = record.unit.classify.and_then(|classify| {
                classify(&Ended {
                    error,
                    owner,
                    deadline: record.stop && monotonic() >= record.deadline,
                    cancelled: record.cancel_requested,
                })
            });
        }
    }

    /// The unit's wait is over (caller holds the mutex).
    fn _goes_on(record: &mut _Record) {
        if !record.stop && !record.cancel_requested {
            record.reason = None;
        }
    }

    /// `_explain` for a worker's unit; `attempt` records the reason with its terminal.
    fn _explain_attempt(
        &self,
        handle: &str,
        error: Option<&JobError>,
        owner: Option<&Rc<RefCell<dyn CaptureOwner>>>,
        attempt: Option<&AttemptHandle>,
    ) {
        let owner = owner.map(|owner| owner.borrow());
        let mut state = self._lock();
        let record = state.at(handle);
        Self::_explain(
            record,
            error,
            owner.as_ref().and_then(|owner| owner.attempt_owner()),
        );
        if let Some(attempt) = attempt {
            attempt._reason().failure = record.reason.clone();
        }
    }

    /// py: line 927
    /// Every submitted unit's one end (caller holds the mutex): the terminal first, then the
    /// return of the reservation it still holds.
    fn _finish(
        &self,
        state: &mut _State,
        handle: &str,
        terminal: &str,
        failure: Option<String>,
    ) -> JobResult<()> {
        let record = state.at(handle);
        record.state = "TERMINAL".to_owned();
        record.activity = None;
        record.terminal = Some(terminal.to_owned());
        record.failure = failure;
        Self::_event(record, &format!("TERMINAL:{terminal}"));
        self._cond.notify_all();
        self._release(state, handle)
    }

    /// py: line 934
    /// FIFO, work-conserving, with bounded overtaking: a later unit that fits may pass the
    /// oldest blocked unit at most `policy.overtakes` times; then nothing passes it until it
    /// fits (caller holds the mutex).
    fn _choose(&self, state: &mut _State) -> Vec<String> {
        let mut chosen = Vec::new();
        let mut blocked: Option<String> = None;
        for handle in state._queue.clone() {
            let limiting = _fits(&state._used, &state._records[&handle].vector, &self.policy);
            let passable = blocked
                .as_ref()
                .is_none_or(|b| state._records[b].overtaken < self.policy.overtakes);
            if limiting.is_none() && passable {
                let position = state._queue.iter().position(|h| *h == handle);
                state._queue.remove(position.expect("queued"));
                let vector = state.at(&handle).vector.clone();
                state._used = _total(&[state._used.clone(), vector]);
                let record = state.at(&handle);
                record.reserved = true;
                record.state = "ADMITTING".to_owned();
                record.limiting = None;
                if let Some(b) = &blocked {
                    let b = state.at(b);
                    b.overtaken += 1;
                    Self::_event(b, "OVERTAKEN");
                }
                chosen.push(handle);
            } else {
                let record = state.at(&handle);
                record.state = "WAITING_FOR_ADMISSION".to_owned();
                record.limiting = Some(limiting.unwrap_or("OVERTAKING_BOUND").to_owned());
                blocked.get_or_insert(handle);
            }
        }
        chosen
    }

    /// py: line 959
    pub fn _control_loop(self: &Arc<Self>) {
        let mut workspace: Option<Arc<Workspace>> = None;
        if let Err(error) = self._control_steps(&mut workspace) {
            let (name, text) = exception(&error);
            let failure = format!("{name}:{text}");
            let owners = {
                let mut state = self._lock();
                state._control_failure = Some(failure.clone());
                // Only this lane admits units and enforces their deadlines:
                // none may stay open after it, and no new one may arrive.
                state._closing = true;
                let mut owners = Vec::new();
                let handles: Vec<String> = state._records.keys().cloned().collect();
                for handle in handles {
                    let record = state.at(&handle);
                    if record.terminal.is_some() || record.state == "GRANTED" {
                        continue;
                    }
                    Self::_explain(record, Some(&error), None);
                    if record.thread.as_ref().is_some_and(|t| !t.is_finished()) {
                        record.stop = true;
                        owners.extend(record.owner.clone());
                        continue;
                    }
                    let reserved = record.reserved;
                    if let Some(position) = state._queue.iter().position(|h| *h == handle) {
                        state._queue.remove(position);
                    } else if reserved {
                        // Reserved by _choose; its admission may be durable.
                        state.at(&handle).settlement = "UNKNOWN".to_owned();
                    }
                    let failure = Some(format!("CONTROL:{failure}"));
                    if self
                        ._finish(&mut state, &handle, "REFUSED", failure)
                        .is_err()
                    {
                        // Python's RUNTIME_ACCOUNTING escapes the handler here: no further
                        // notify, no owner cancel, the thread ends.
                        drop(state);
                        if let Some(workspace) = workspace {
                            let _ = workspace.close();
                        }
                        return;
                    }
                }
                self._cond.notify_all();
                owners
            };
            for owner in owners {
                owner.cancel();
            }
        }
        if let Some(workspace) = workspace {
            let _ = workspace.close();
        }
    }

    /// The `try` body of `_control_loop`.
    fn _control_steps(self: &Arc<Self>, workspace: &mut Option<Arc<Workspace>>) -> JobResult<()> {
        *workspace = Some(self._open(BUSY)?);
        loop {
            let (queued, signals, chosen) = {
                let mut state = self._lock();
                if state._closing
                    && state
                        ._records
                        .values()
                        .all(|r| r.terminal.is_some() || r.state == "GRANTED")
                {
                    return Ok(());
                }
                state = self._wait(state, PARK_SECONDS);
                let now = monotonic();
                let mut queued = Vec::new();
                for handle in state._queue.clone() {
                    let record = state.at(&handle);
                    if record.cancel_requested || now >= record.deadline {
                        state._queue.retain(|h| *h != handle);
                        queued.push(handle);
                        state._capacity = true;
                    }
                }
                let mut signals = Vec::new();
                for record in state._records.values_mut() {
                    if record.terminal.is_none()
                        && record.thread.is_some()
                        && now >= record.deadline
                        && !record.stop
                    {
                        record.stop = true;
                        Self::_event(record, "DEADLINE");
                        signals.extend(record.owner.clone());
                        self._cond.notify_all();
                    }
                }
                let mut chosen = Vec::new();
                if state._capacity && !state._closing {
                    state._capacity = false;
                    chosen = self._choose(&mut state);
                }
                (queued, signals, chosen)
            };
            for owner in signals {
                owner.cancel();
            }
            for handle in queued {
                self._cancel_queued(workspace, &handle)?;
            }
            for handle in chosen {
                self._admit(workspace, &handle)?;
            }
        }
    }

    /// py: line 1011
    /// A retired control handle is replaced; never reused after uncertainty.
    pub fn _fresh<'w>(
        &self,
        workspace: &'w mut Option<Arc<Workspace>>,
    ) -> JobResult<&'w Arc<Workspace>> {
        if workspace.as_ref().is_some_and(|w| !w._retired()) {
            return Ok(workspace.as_ref().expect("checked"));
        }
        if let Some(stale) = workspace.take() {
            let _ = stale.close();
        }
        Ok(workspace.insert(self._open(BUSY)?))
    }

    /// py: line 1022
    /// A never-admitted unit: no worker exists; with a cancel request the control lane records
    /// the durable job cancellation itself (control operations only), else the unit simply
    /// stops (deadline).
    pub fn _cancel_queued(
        &self,
        workspace: &mut Option<Arc<Workspace>>,
        handle: &str,
    ) -> JobResult<()> {
        let (requested, job) = {
            let mut state = self._lock();
            let record = state.at(handle);
            (record.cancel_requested, record.unit.job.clone())
        };
        let mut outcome = "NOT_REQUESTED".to_owned();
        if requested {
            let workspace = self._fresh(workspace)?;
            let cancelled = claim_publisher(workspace, &job, &new_operation()).and_then(|p| {
                let cancelled = cancel_job(&p, &new_operation());
                p.close().and(cancelled)
            });
            outcome = match cancelled {
                Ok(_) => "COMMITTED".to_owned(),
                Err(JobError::Store(error)) => _refused(&error),
                Err(other) => return Err(other),
            };
        }
        let mut state = self._lock();
        let record = state.at(handle);
        record.durable_cancel = outcome;
        let terminal = if record.cancel_requested {
            "CANCELLED_QUEUED"
        } else {
            record.stop = true;
            "STOPPED_DEADLINE"
        };
        Self::_explain(record, None, None);
        self._finish(&mut state, handle, terminal, None)
    }

    /// py: line 1055
    /// Durable admission of an in-memory reservation (control thread).
    pub fn _admit(
        self: &Arc<Self>,
        workspace: &mut Option<Arc<Workspace>>,
        handle: &str,
    ) -> JobResult<()> {
        #[cfg(test)]
        if let Some(error) =
            crate::_project::project_job_workspace::fault::at("_admit", &self.root, None)
        {
            return Err(error);
        }
        let (unit, wanted) = {
            let mut state = self._lock();
            let record = state.at(handle);
            (Arc::clone(&record.unit), record.vector.clone())
        };
        let inserted = self._fresh(workspace).and_then(|w| {
            write(w, |c| {
                _insert_admission(c, w, &self.owner, handle, &unit.job, &unit.mode, &wanted)
            })
        });
        match inserted {
            Ok(()) => {}
            Err(JobError::Store(error)) if error.0 == "STORE_COMMIT_UNKNOWN" => {
                {
                    let mut state = self._lock();
                    let record = state.at(handle);
                    record.state = "ADMISSION_UNKNOWN".to_owned();
                    Self::_event(record, "ADMISSION_UNKNOWN");
                }
                // No work after an uncertain admission: a fresh query decides.
                let w = self._fresh(workspace)?;
                if admission_fact(w, handle)?.is_none() {
                    let mut state = self._lock();
                    let absent = Some("ADMISSION_ABSENT".to_owned());
                    let error = JobError::store("ADMISSION_ABSENT");
                    Self::_explain(state.at(handle), Some(&error), None);
                    return self._finish(&mut state, handle, "REFUSED", absent);
                }
            }
            Err(JobError::Store(error)) => {
                let code = error.0;
                let mut state = self._lock();
                self._release(&mut state, handle)?;
                let full = code == "WORKSPACE_BUDGET" || code == "STORE_LIMIT";
                if full && !unit.alone && !state._closing {
                    // Storage is legitimately occupied: wait, keep order.
                    let record = state.at(handle);
                    record.state = "WAITING_FOR_ADMISSION".to_owned();
                    record.limiting = Some(code);
                    state._queue.push_front(handle.to_owned());
                    state._capacity = false;
                } else {
                    let error = JobError::store(&code);
                    Self::_explain(state.at(handle), Some(&error), None);
                    self._finish(&mut state, handle, "REFUSED", Some(code))?;
                }
                return Ok(());
            }
            Err(other) => return Err(other),
        }
        let closing = self._lock()._closing;
        if closing {
            // Admitted while the runtime closes: no worker starts; the durable allowance is
            // settled at once (nothing was claimed).
            let w = workspace.as_ref().expect("opened by _fresh");
            let fact = settle(w, &self.owner, handle)?;
            let mut state = self._lock();
            state.at(handle).settlement = fact
                .settlement
                .map_or_else(|| "UNKNOWN".to_owned(), |settled| settled.1);
            return self._finish(&mut state, handle, "STOPPED_CLOSE", None);
        }
        let admission = Admission::new(
            handle,
            &self.identity,
            &unit.job,
            self.owner.epoch,
            &unit.mode,
            wanted.durable,
        );
        let mut state = self._lock();
        let record = state.at(handle);
        record.state = "RUNNING".to_owned();
        record.settlement = "OPEN".to_owned();
        Self::_event(record, "ADMITTED");
        let worker = Arc::clone(self);
        let target = handle.to_owned();
        let name = format!(
            "pietto-runtime-{}-{}",
            unit.mode.to_lowercase(),
            &handle[4..12]
        );
        let thread = _start(name, &self.root, move || {
            // An exception out of the worker's `finally` ends the thread (Python's
            // excepthook prints it; nothing is printed here).
            let _raised = worker._work(&target, admission);
            #[cfg(test)]
            if let Err(error) = &_raised {
                let raised = (worker.root.clone(), exception(error).1);
                (RAISED.lock().unwrap_or_else(PoisonError::into_inner)).push(raised);
            }
        })?;
        // Only a started worker is joined on close.
        state.at(handle).thread = Some(Arc::new(thread));
        Ok(())
    }

    /// py: line 1136
    pub fn _activity(&self, handle: &str, activity: &str) {
        let mut state = self._lock();
        let record = state.at(handle);
        record.activity = Some(activity.to_owned());
        Self::_event(record, activity);
        self._cond.notify_all();
    }

    /// The `resume` count that the unit waits to see passed.
    fn _parking(&self, handle: &str) -> i64 {
        let mut state = self._lock();
        let record = state.at(handle);
        record.parked = record.resume;
        record.parked
    }

    /// py: line 1142
    pub fn _check(&self, handle: &str) -> Result<(), Raised> {
        let mut state = self._lock();
        let record = state.at(handle);
        if record.cancel_requested || record.stop {
            return Err(Raised::Stop(_Stop {}));
        }
        Ok(())
    }

    /// py: line 1147
    /// Wait for `ready()` (evaluated under the mutex), a cancel or a stop.
    pub fn _park(&self, handle: &str, ready: impl Fn(&_Record) -> bool) -> Result<(), Raised> {
        let mut state = self._lock();
        while !ready(state.at(handle)) {
            let record = state.at(handle);
            if record.cancel_requested || record.stop {
                return Err(Raised::Stop(_Stop {}));
            }
            state = self._wait(state, PARK_SECONDS);
        }
        Ok(())
    }

    /// py: line 1155
    /// Publish the native owner to the control lane; a cancel that arrived before it existed
    /// is delivered now (no lost signal).
    pub fn _bind_owner(&self, handle: &str, owner: Arc<NativeOwner>) {
        let late = {
            let mut state = self._lock();
            let record = state.at(handle);
            record.owner = Some(Arc::clone(&owner));
            record.cancel_requested || record.stop
        };
        if late {
            let signal = owner.cancel();
            let mut state = self._lock();
            let record = state.at(handle);
            record.signal = Some(signal);
            Self::_event(record, "CANCEL_SIGNALLED");
        }
    }

    /// py: line 1167
    pub fn _work(self: &Arc<Self>, handle: &str, admission: Arc<Admission>) -> JobResult<()> {
        let unit = Arc::clone(&self._lock().at(handle).unit);
        let mut context = Context {
            closers: Vec::new(),
            unit,
            workspace: None,
            publisher: None,
            attempt: None,
            owner: None,
            session: None,
        };
        let mut terminal = "COMPLETED";
        let mut failure: Option<String> = None;
        let ran = self._run(handle, &admission, &mut context);
        if let Err(raised) = &ran {
            let error = match raised {
                Raised::Stop(_) => None,
                Raised::Error(error) => Some(error),
            };
            let (owner, attempt) = (context.owner.as_ref(), context.attempt.as_deref());
            self._explain_attempt(handle, error, owner, attempt);
        }
        match ran {
            // A control lane that failed meanwhile did not end this run.
            Ok(()) => self._lock().at(handle).reason = None,
            Err(Raised::Stop(_)) => {
                terminal = if self._lock().at(handle).cancel_requested {
                    "CANCELLED"
                } else {
                    "STOPPED"
                };
            }
            Err(Raised::Error(error)) => {
                // A native call woken by the control lane ends as that control's terminal;
                // the owner's own failure category is kept beside it.
                let (name, text) = exception(&error);
                failure = Some(format!("{name}:{}", truncated(&text, 200)));
                let mut state = self._lock();
                let record = state.at(handle);
                terminal = if record.cancel_requested {
                    "CANCELLED"
                } else if record.stop {
                    "STOPPED"
                } else {
                    "FAILED"
                };
            }
        }
        // finally: the durable cancellation first (forbid new work), by this thread, which
        // owns the publisher and its SQLite connection; a failed step never skips the next
        // one, and the unit ends below whatever a step raised.
        let mut steps = std::mem::take(&mut context.closers);
        steps.reverse();
        steps.extend(self._closure(handle, &context));
        if self._lock().at(handle).cancel_requested {
            let (runtime, target) = (Arc::clone(self), handle.to_owned());
            let publisher = context.publisher.clone();
            steps.insert(
                0,
                Box::new(move || runtime._durable_cancel(&target, publisher.as_ref())),
            );
        }
        for step in steps {
            if let Err(error) = step() {
                let attempt = context.attempt.as_deref();
                self._explain_attempt(handle, Some(&error), None, attempt);
                let (name, text) = exception(&error);
                Self::_event(self._lock().at(handle), &format!("CLOSURE_FAILED:{name}"));
                if failure.is_none() {
                    failure = Some(format!("CLOSURE:{name}:{}", truncated(&text, 100)));
                }
            }
        }
        let mut workspace = context.workspace.take();
        let mut settlement = Some("UNKNOWN".to_owned());
        if workspace.is_some() {
            let settled = (|| {
                if workspace.as_ref().is_some_and(|w| w._retired()) {
                    workspace.as_ref().expect("some").close()?;
                    workspace = Some(self._open(BUSY)?);
                }
                settle(
                    workspace.as_ref().expect("some"),
                    &self.owner,
                    &admission.identity,
                )
            })();
            settlement = match settled {
                Ok(fact) => fact.settlement.map(|settled| settled.1),
                Err(_) => Some("UNKNOWN".to_owned()),
            };
        }
        admission._admitted.store(false, Ordering::SeqCst);
        if let Some(publisher) = &context.publisher {
            let _ = publisher.close();
        }
        if let Some(workspace) = &workspace {
            let _ = workspace.close();
        }
        let mut state = self._lock();
        let record = state.at(handle);
        record.settlement = settlement.unwrap_or_else(|| "UNKNOWN".to_owned());
        record.owner = None;
        record.outbox = None;
        self._finish(&mut state, handle, terminal, failure)
    }

    /// The `try` body of `_work`: the worker's own handle and publisher, then the mode.
    fn _run(
        self: &Arc<Self>,
        handle: &str,
        admission: &Arc<Admission>,
        context: &mut Context,
    ) -> Result<(), Raised> {
        let workspace = self._open(self._busy)?;
        context.workspace = Some(Arc::clone(&workspace));
        let publisher = claim_publisher(&workspace, &context.unit.job, &new_operation())?;
        context.publisher = Some(Arc::clone(&publisher));
        if context.unit.interrupt {
            self._interrupt(&workspace, &publisher)?;
        }
        let mode = context.unit.mode.to_lowercase();
        match mode.as_str() {
            "capture" => self._capture(handle, admission, context),
            "relay" => self._relay(handle, admission, context),
            "recover" => self._recover(handle, admission, context),
            "replay" => self._replay(handle, admission, context),
            "publish" => self._publish(handle, admission, context),
            // vector() admits only the five modes; Python's getattr would raise this.
            _ => Err(Raised::Error(JobError::Py(PyError {
                kind: PyErrorKind::KitUnsupported,
                message: format!("AttributeError: 'Runtime' object has no attribute '_{mode}'"),
            }))),
        }
    }

    /// py: line 1237
    /// The Publisher/SQLite owner records the durable job cancellation.
    pub fn _durable_cancel(
        &self,
        handle: &str,
        publisher: Option<&Arc<Publisher>>,
    ) -> JobResult<()> {
        let mut raised = None;
        let outcome = match publisher {
            None => "UNAVAILABLE:NO_PUBLISHER".to_owned(),
            Some(publisher) => match cancel_job(publisher, &new_operation()) {
                Ok(_) => "COMMITTED".to_owned(),
                Err(JobError::Store(error)) => _refused(&error),
                // Any other error is recorded UNKNOWN, then re-raised to the closure.
                Err(other) => {
                    raised = Some(other);
                    "UNKNOWN".to_owned()
                }
            },
        };
        let mut state = self._lock();
        let record = state.at(handle);
        Self::_event(record, &format!("DURABLE_CANCEL:{outcome}"));
        record.durable_cancel = outcome;
        raised.map_or(Ok(()), Err)
    }

    /// py: line 1257
    /// The original closure of an opened attempt after a normal end, failure, cancel or stop:
    /// owner closed, capture/continuation end, and the attempt's own terminal.
    pub fn _closure(self: &Arc<Self>, handle: &str, context: &Context) -> Vec<Step> {
        let Some(attempt) = context.attempt.clone() else {
            return Vec::new();
        };
        let publisher = Arc::clone(context.publisher.as_ref().expect("the worker's publisher"));
        let mut steps: Vec<Step> = Vec::new();
        if let Some(owner) = context.owner.clone() {
            let (runtime, handle) = (Arc::clone(self), handle.to_owned());
            let attempt = Arc::clone(&attempt);
            steps.push(Box::new(move || {
                owner.borrow_mut().close();
                while !owner.borrow().closed() {
                    runtime._explain_attempt(&handle, None, Some(&owner), Some(&attempt));
                    let seen = runtime._parking(&handle);
                    runtime._activity(&handle, "WAITING_FOR_CLEANUP");
                    runtime
                        ._park(&handle, |record| record.resume != seen)
                        .map_err(stopped)?;
                    owner.borrow_mut().close();
                }
                Ok(())
            }));
        }
        match &context.session {
            Some(Session::Capture(session)) => {
                let session = Rc::clone(session);
                steps.push(Box::new(move || session.end(&new_operation()).map(drop)));
            }
            Some(Session::Continuation(session)) => {
                let session = Rc::clone(session);
                steps.push(Box::new(move || session.end(&new_operation()).map(drop)));
            }
            None => {}
        }
        match context.owner.clone() {
            None => steps.push(Box::new(move || {
                record_not_executed(&publisher, &attempt, &new_operation()).map(drop)
            })),
            Some(owner) => steps.push(Box::new(move || {
                let held = owner.borrow();
                record_attempt(&publisher, &attempt, &*held, &new_operation()).map(drop)
            })),
        }
        steps
    }

    /// py: line 1300
    /// S11 publisher replacement: an earlier epoch's open attempts become INTERRUPTED with every
    /// remote layer UNKNOWN (never a success).
    pub fn _interrupt(&self, workspace: &Workspace, publisher: &Publisher) -> JobResult<()> {
        for item in job_record(workspace, &publisher.job)?.attempts {
            if item.terminal.is_none() && item.publisher_epoch < publisher.epoch {
                interrupt_attempt(publisher, &item.identity, &new_operation())?;
            }
        }
        Ok(())
    }

    /// py: line 1309
    pub fn _binding(
        &self,
        workspace: &Workspace,
        unit: &Unit,
    ) -> JobResult<(Arc<ExecutionTemplate>, Arc<ExecutionBinding>, String)> {
        if let Some(template) = &unit.template {
            // `tuple(zip(template.slots, unit.values, strict=True))`
            let (slots, values) = (template.slots.len(), unit.values.len());
            if slots != values {
                let side = if values < slots { "shorter" } else { "longer" };
                return Err(JobError::Py(PyError {
                    kind: PyErrorKind::ValueError,
                    message: format!("zip() argument 2 is {side} than argument 1"),
                }));
            }
            let supplied: Vec<_> = (template.slots.iter().cloned())
                .zip(unit.values.iter().cloned())
                .collect();
            let named = named_values(template, unit.parameters.as_ref())?;
            let binding = bind_values(template, &supplied, Some(&named))?;
            let route = read(workspace, |c| {
                Ok(c.query_row(
                    "SELECT route FROM generation WHERE identity = ? AND job = ?",
                    [&unit.generation, &unit.job],
                    |row| row.get::<_, String>(0),
                )
                .optional()?)
            })?;
            let Some(route) = route else {
                return Err(JobError::store("GENERATION_UNKNOWN"));
            };
            return Ok((Arc::clone(template), binding, route));
        }
        let trust = _trust(unit)?;
        stored_binding(
            workspace,
            &unit.job,
            &unit.generation,
            &trust.pin,
            &trust.producer,
            &trust.compatibility,
            &trust.supported,
        )
    }

    /// py: line 1369
    /// Open the attempt's own native owner in this worker thread (`source` None: the unit's).
    pub fn _native(
        &self,
        handle: &str,
        context: &mut Context,
        binding: &Arc<ExecutionBinding>,
        route: &str,
        source: Option<&NativeSource>,
    ) -> JobResult<Rc<RefCell<dyn CaptureOwner>>> {
        let unit = Arc::clone(&context.unit);
        // vector() admitted these modes only with a source.
        let source = source.unwrap_or_else(|| unit.source.as_deref().expect("a native source"));
        if source.route != route {
            return Err(JobError::store("RUNTIME_ROUTE"));
        }
        let (owner, control) = _owner(binding, source)?;
        context.owner = Some(Rc::clone(&owner));
        self._bind_owner(handle, Arc::new(control));
        self._activity(handle, "WAITING_FOR_NATIVE");
        owner.borrow_mut().open()?;
        Ok(owner)
    }

    /// py: line 1356
    pub fn _attempt(
        &self,
        context: &mut Context,
        binding: &Arc<ExecutionBinding>,
    ) -> JobResult<Arc<AttemptHandle>> {
        let publisher = context.publisher.as_ref().expect("the worker's publisher");
        #[allow(clippy::arc_with_non_send_sync)] // this worker thread's own attempt
        let attempt = Arc::new(open_attempt(
            publisher,
            &context.unit.generation,
            binding,
            &new_operation(),
        )?);
        // A recovery's operation is recorded only as its continuation begins.
        if context.unit.mode != "RECOVER" {
            attempt._reason().operation = context.unit.operation.clone();
        }
        context.attempt = Some(Arc::clone(&attempt));
        Ok(attempt)
    }

    /// py: line 1390
    pub fn _capture_session(
        &self,
        admission: &Arc<Admission>,
        context: &mut Context,
        owner: &Rc<RefCell<dyn CaptureOwner>>,
        attempt: &Arc<AttemptHandle>,
    ) -> JobResult<Rc<CaptureSession>> {
        let publisher = context.publisher.as_ref().expect("the worker's publisher");
        let session = if context.unit.extraction {
            begin_extraction(publisher, attempt, owner, &new_operation())?
        } else {
            begin_capture(publisher, attempt, owner, &new_operation())?
        };
        *session.admission.borrow_mut() = Some(Arc::clone(admission));
        let session = Rc::new(session);
        context.session = Some(Session::Capture(Rc::clone(&session)));
        Ok(session)
    }

    /// py: line 1401
    pub fn _capture(
        &self,
        handle: &str,
        admission: &Arc<Admission>,
        context: &mut Context,
    ) -> Result<(), Raised> {
        let unit = Arc::clone(&context.unit);
        let workspace = Arc::clone(context.workspace.as_ref().expect("the worker's workspace"));
        let (_template, binding, route) = self._binding(&workspace, &unit)?;
        let attempt = self._attempt(context, &binding)?;
        let mut source = unit.source.as_deref().expect("a native source").clone();
        if unit.extraction
            && let Some(requirements) = &unit.source_requirements
        {
            let prepared = prepare_refinement_for_binding(
                &binding,
                requirements,
                source.live_r2.as_ref(),
                false,
            )
            .map_err(JobError::from)?;
            // `replace(source, refinement=prepared.refinement, live_r2=prepared.witness)`
            source.refinement = Some(Arc::clone(&prepared.refinement));
            source.live_r2 = None;
            source.witness = prepared.witness.clone();
        }
        let owner = self._native(handle, context, &binding, &route, Some(&source))?;
        let session = self._capture_session(admission, context, &owner, &attempt)?;
        loop {
            self._check(handle)?;
            self._activity(handle, "WAITING_FOR_NATIVE");
            let Some(staged) = session.stage()? else {
                return Ok(());
            };
            self._activity(handle, "STEPPING");
            session.publish(&staged, &new_operation())?;
            self._count(handle, "chunks", 1, false);
            self._count(handle, "rows", staged.stop - staged.start, false);
            self._count(
                handle,
                "staged_peak",
                session.staged().len() as i64 + 1,
                true,
            );
        }
    }

    /// py: line 1433
    pub fn _relay(
        &self,
        handle: &str,
        admission: &Arc<Admission>,
        context: &mut Context,
    ) -> Result<(), Raised> {
        use crate::_project::project_job_delivery as d;
        let unit = Arc::clone(&context.unit);
        let workspace = Arc::clone(context.workspace.as_ref().expect("the worker's workspace"));
        let publisher = Arc::clone(context.publisher.as_ref().expect("the worker's publisher"));
        let (_template, binding, route) = self._binding(&workspace, &unit)?;
        let Some(target) = unit.sink.clone() else {
            return Err(JobError::store("RUNTIME_UNIT").into());
        };
        #[allow(clippy::arc_with_non_send_sync)] // this worker thread's own sink handle
        let sink = Arc::new(open_sink(
            &target.root,
            &target.identity,
            Number::Float(target.busy_seconds),
        )?);
        let closing = Arc::clone(&sink);
        context.closers.push(Box::new(move || closing.close()));
        if target
            .budget_bytes
            .is_some_and(|budget| sink.budget != budget)
        {
            return Err(JobError::store("SINK_DESTINATION").into());
        }
        let purpose = PyStr::from(unit.purpose.as_str());
        let accepted = d::accept_sink(
            &sink,
            &target.identity,
            &target.namespace,
            target.epoch,
            &target.retention,
            &purpose,
            unit.seconds,
        )?;
        let trust = _trust(&unit)?;
        let window = d::Window {
            purpose: &purpose,
            route: &route,
            values: &unit.values,
            expected_pin: &trust.pin,
            accepted_producer: &trust.producer,
            accepted_compatibility: &trust.compatibility,
            seconds: unit.seconds,
            batch_rows: unit.batch_rows,
            parameters: unit.parameters.as_ref(),
            supported: &trust.supported,
        };
        // The stream names the generation's capture: it exists only after begin.
        let attempt = self._attempt(context, &binding)?;
        let owner = self._native(handle, context, &binding, &route, None)?;
        let capture = self._capture_session(admission, context, &owner, &attempt)?;
        let found = d::find_stream(
            &workspace,
            &unit.job,
            &unit.generation,
            &target.identity,
            &target.namespace,
            target.epoch,
        )?;
        let stream = match found {
            Some(stream) => stream,
            None => {
                let accepted_window = d::accept_window(
                    &workspace,
                    &unit.job,
                    &unit.generation,
                    None,
                    window.purpose,
                    window.route,
                    window.values,
                    window.expected_pin,
                    window.accepted_producer,
                    window.accepted_compatibility,
                    window.seconds,
                    window.batch_rows,
                    window.parameters,
                    window.supported,
                )?;
                let registered =
                    d::register_stream(&publisher, &accepted_window, &accepted, &new_operation())?;
                // `.get("stream")`: anything but an identity is open_stream's refusal.
                match registered.get("stream")? {
                    Json::Str(stream) => stream.as_str().unwrap_or_default().to_owned(),
                    _ => String::new(),
                }
            }
        };
        let session = d::open_stream(&publisher, &stream, &accepted, None, &new_operation())?;
        let closing = Arc::clone(&session);
        context.closers.push(Box::new(move || {
            closing.close();
            Ok(())
        }));
        // Once the seconds are over, the rows that the sink took find their acceptance expired: the
        // wait for the row that it refused is the reason.
        let waited = |_: &JobError| {
            if let Some(refusal) = session.pending().and_then(|pending| pending.refusal()) {
                let mut state = self._lock();
                let record = state.at(handle);
                if monotonic() >= record.deadline {
                    Self::_explain(record, Some(&refusal), None);
                }
            }
        };
        loop {
            self._check(handle)?;
            self._activity(handle, "STEPPING");
            let step = d::relay(&session, &capture, unit.rows, &window).inspect_err(&waited)?;
            self._count(handle, &format!("relay_{}", step.to_lowercase()), 1, false);
            self._count(handle, "delivered_position", session.position(), true);
            self._count(handle, "observed_peak", capture.observed(), true);
            if step == "SOURCE_TERMINAL" {
                return Ok(());
            }
            // Each refusal is explained before a stop is noticed, which can come while the sink
            // makes the step wait.
            while let Some(pending) = session.pending() {
                let refusal = match pending.refusal() {
                    // No wait gives a sink room: it keeps every row.
                    Some(full) if full.category() == Some("SINK_BUDGET") => return Err(full.into()),
                    refusal => refusal,
                };
                {
                    let mut state = self._lock();
                    let record = state.at(handle);
                    Self::_explain(record, refusal.as_ref(), None);
                    // The control lane can be a little late: no wait begins after the deadline.
                    if monotonic() >= record.deadline {
                        return Err(Raised::Stop(_Stop {}));
                    }
                }
                let seen = self._parking(handle);
                self._activity(handle, "WAITING_FOR_DOWNSTREAM");
                self._count(handle, "downstream_waits", 1, false);
                self._park(handle, |record| record.resume != seen)?;
                Self::_goes_on(self._lock().at(handle));
                self._activity(handle, "STEPPING");
                session.reconcile(&pending)?;
                if pending.confirmable() {
                    session
                        .confirm(&pending, &new_operation())
                        .inspect_err(&waited)?;
                }
            }
        }
    }

    /// py: line 1492
    pub fn _recover(
        &self,
        handle: &str,
        admission: &Arc<Admission>,
        context: &mut Context,
    ) -> Result<(), Raised> {
        let unit = Arc::clone(&context.unit);
        let workspace = Arc::clone(context.workspace.as_ref().expect("the worker's workspace"));
        let publisher = Arc::clone(context.publisher.as_ref().expect("the worker's publisher"));
        let trust = _trust(&unit)?;
        let source = unit.source.as_deref().expect("a native source");
        let acceptance = accept_recovery(
            &workspace,
            &unit.job,
            &unit.generation,
            unit.checkpoint.as_deref(),
            &PyStr::from(unit.purpose.as_str()),
            &unit.values,
            &trust.pin,
            &trust.producer,
            &trust.compatibility,
            unit.seconds,
            unit.source_requirements.as_deref(),
            source.live_r2.clone(),
            unit.parameters.as_ref(),
            &trust.supported,
        )?;
        let attempt = self._attempt(context, &acceptance.binding)?;
        // `replace(unit.source, refinement=..., live_r2=acceptance._live_r2, clock=...)`
        let mut source = source.clone();
        source.refinement = Some(Arc::clone(&acceptance._refinement));
        source.live_r2 = None;
        source.witness = acceptance._live_r2.clone();
        source.clock = acceptance.clock.clone();
        let owner = self._native(
            handle,
            context,
            &acceptance.binding,
            &acceptance.route,
            Some(&source),
        )?;
        let session = Rc::new(begin_continuation(
            &publisher,
            &acceptance,
            &attempt,
            &owner,
            unit.operation.as_deref(),
        )?);
        attempt._reason().operation = unit.operation.clone();
        *session.admission.borrow_mut() = Some(Arc::clone(admission));
        context.session = Some(Session::Continuation(Rc::clone(&session)));
        let closing = Rc::clone(&session);
        context.closers.push(Box::new(move || {
            closing.close();
            Ok(())
        }));
        let barrier = || -> Result<(), Raised> {
            if session.ready() && !session.reconciled() {
                session.reconcile(&new_operation())?;
                Self::_event(self._lock().at(handle), "RECONCILED");
                for item in session.staged() {
                    session.publish(&item, &new_operation())?;
                    self._count(handle, "chunks", 1, false);
                }
            }
            Ok(())
        };
        loop {
            self._check(handle)?;
            barrier()?;
            self._activity(handle, "WAITING_FOR_NATIVE");
            let Some(items) = session.stage()? else {
                break;
            };
            self._activity(handle, "STEPPING");
            self._count(handle, "pages", 1, false);
            if session.reconciled() {
                for item in &items {
                    session.publish(item, &new_operation())?;
                    self._count(handle, "chunks", 1, false);
                }
            }
        }
        barrier()
    }

    /// py: line 1558
    pub fn _replay(
        &self,
        handle: &str,
        _admission: &Arc<Admission>,
        context: &mut Context,
    ) -> Result<(), Raised> {
        let unit = Arc::clone(&context.unit);
        let workspace = Arc::clone(context.workspace.as_ref().expect("the worker's workspace"));
        let publisher = Arc::clone(context.publisher.as_ref().expect("the worker's publisher"));
        let trust = _trust(&unit)?;
        let (_template, _binding, route) = self._binding(&workspace, &unit)?;
        // `unit.consumer or r.new_consumer()`
        let consumer = match unit.consumer.as_deref() {
            Some(consumer) if !consumer.is_empty() => consumer.to_owned(),
            _ => r::new_consumer(),
        };
        let acceptance = r::accept_saved_read(
            &workspace,
            &unit.job,
            &unit.generation,
            unit.checkpoint.as_deref().unwrap_or(""),
            &consumer,
            &unit.scope,
            unit.extent,
            &PyStr::from(unit.purpose.as_str()),
            &route,
            &unit.values,
            &trust.pin,
            &trust.producer,
            &trust.compatibility,
            unit.seconds,
            unit.batch_rows,
            unit.parameters.as_ref(),
            &trust.supported,
        )?;
        if unit.register {
            r::register_consumer(&publisher, &acceptance, &new_operation(), None)?;
        }
        (self._lock().at(handle).counters)
            .insert("consumer_registered".to_owned(), i64::from(unit.register));
        let replay = Rc::new(r::open_replay(&publisher, &acceptance, &new_operation())?);
        let closing = Rc::clone(&replay);
        context.closers.push(Box::new(move || {
            closing.close();
            Ok(())
        }));
        loop {
            self._check(handle)?;
            self._activity(handle, "STEPPING");
            let item = match replay.next(unit.rows, &new_operation())? {
                DeliveryOrSavedScopeEnd::SavedScopeEnd(_) => {
                    self._count(handle, "saved_scope_end", 1, false);
                    return Ok(());
                }
                DeliveryOrSavedScopeEnd::Delivery(item) => item,
            };
            // The batch may keep whole parent buffers alive: the measured held bytes must stay
            // within this unit's memory reservation.
            self._count(handle, "held_bytes_peak", item.held_bytes, true);
            if item.held_bytes > self._lock().at(handle).vector.memory {
                (item.batch.lock().unwrap_or_else(PoisonError::into_inner)).close();
                return Err(JobError::store("RUNTIME_MEMORY").into());
            }
            {
                let mut state = self._lock();
                state.at(handle).outbox = Some(Arc::clone(&item));
                self._cond.notify_all();
            }
            self._count(handle, "issued", 1, false);
            self._activity(handle, "WAITING_FOR_DOWNSTREAM");
            self._park(handle, |record| !record.acks.is_empty())?;
            let acked = {
                let mut state = self._lock();
                let record = state.at(handle);
                let acked = record.acks.pop_front().expect("parked until one is queued");
                record.outbox = None;
                acked
            };
            if !Arc::ptr_eq(&acked, &item) {
                return Err(JobError::store("DELIVERY_FOREIGN").into());
            }
            self._activity(handle, "STEPPING");
            replay.acknowledge(&item, &new_operation())?;
            self._count(handle, "acknowledged", item.stop - item.start, false);
        }
    }

    /// py: line 1618
    pub fn _publish(
        &self,
        handle: &str,
        _admission: &Arc<Admission>,
        context: &mut Context,
    ) -> Result<(), Raised> {
        let unit = Arc::clone(&context.unit);
        let workspace = Arc::clone(context.workspace.as_ref().expect("the worker's workspace"));
        let publisher = Arc::clone(context.publisher.as_ref().expect("the worker's publisher"));
        let trust = _trust(&unit)?;
        let (_template, _binding, route) = self._binding(&workspace, &unit)?;
        let isolation = read(&workspace, |c| {
            Ok(c.query_row(
                "SELECT isolation FROM generation WHERE identity = ?",
                [&unit.generation],
                |row| row.get::<_, String>(0),
            )
            .optional()?)
        })?;
        // `.fetchone()[0]` (the binding above has already found this generation).
        let Some(isolation) = isolation else {
            return Err(JobError::Py(PyError {
                kind: PyErrorKind::TypeError,
                message: "'NoneType' object is not subscriptable".to_owned(),
            })
            .into());
        };
        let acceptance = p::accept_publication(
            &workspace,
            &unit.job,
            &unit.generation,
            unit.checkpoint.as_deref().unwrap_or(""),
            unit.closing.as_deref().unwrap_or(""),
            &PyStr::from(unit.purpose.as_str()),
            &route,
            &isolation,
            &unit.values,
            &trust.pin,
            &trust.producer,
            &trust.compatibility,
            unit.seconds,
            unit.parameters.as_ref(),
            &trust.supported,
        )?;
        self._activity(handle, "STEPPING");
        let prepared = p::prepare_publication(&publisher, &acceptance, &new_operation())?;
        self._count(handle, "prepared", 1, false);
        if let Err(stop) = self._check(handle) {
            // Known nonpublication: only this preparation's protection goes.
            p::_release(&publisher, &prepared.retention)?;
            return Err(stop);
        }
        p::publish_generation(&publisher, &prepared, &new_operation())?;
        self._count(handle, "published", 1, false);
        Ok(())
    }
}

/// py: `_project/project_job_runtime.py:1663`
/// Load the selected route's own pinned drivers; another route's installed drivers are never a
/// substitute.
pub fn _drivers(route: &str) -> JobResult<()> {
    use pietto_exec::_project::project_execution_mysql_native as mysql;
    use pietto_exec::_project::project_execution_postgres as postgres;
    use pietto_exec::_project::project_execution_postgres_adbc_native as adbc;
    match route {
        "postgres_rows" => postgres::drivers().map_err(JobError::Raised),
        "postgres_adbc" => adbc::drivers().map(drop).map_err(JobError::Raised),
        "mysql_rows" => mysql::drivers().map_err(JobError::Raised),
        _ => Err(JobError::store("RUNTIME_ROUTE")),
    }
}

/// A `_Stop` that escapes a closure step: Python's `type(error).__name__` is `_Stop` and its
/// text is empty.
fn stopped(_stop: Raised) -> JobError {
    JobError::Py(PyError {
        kind: PyErrorKind::KitUnsupported,
        message: "_Stop: ".to_owned(),
    })
}

/// A worker's stack, `pietto_cli_core::cli::COMMAND_STACK_BYTES`: loading a job compiles its query.
pub const WORKER_STACK_BYTES: usize = 512 << 20;

/// `threading.Thread(target=..., name=...).start()`: a thread that cannot start raises CPython's
/// `RuntimeError("can't start new thread")`.
fn _start(
    name: String,
    _root: &str,
    target: impl FnOnce() + Send + 'static,
) -> JobResult<JoinHandle<()>> {
    let builder = std::thread::Builder::new()
        .name(name)
        .stack_size(WORKER_STACK_BYTES);
    // Test seam (ruling Q2(b)): Python's runtime tests make `Thread.start` fail.
    #[cfg(test)]
    let started = match crate::_project::project_job_workspace::fault::at("spawn", _root, None) {
        Some(_) => Err(std::io::Error::from_raw_os_error(
            rustix::io::Errno::AGAIN.raw_os_error(),
        )),
        None => builder.spawn(target),
    };
    #[cfg(not(test))]
    let started = builder.spawn(target);
    started.map_err(|_| {
        JobError::Raised(pietto_plan::_project::project_sql_plan::Raised::new(
            "RuntimeError",
            "can't start new thread",
        ))
    })
}

/// Test-only (L5 ruling Q2(b): Python's tests collect `threading.excepthook`): the root and
/// `str(error)` of each error that ended a worker thread.
#[cfg(test)]
pub(crate) static RAISED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Test-only (L5 ruling Q2(b): Python's test sets `opened._used` under `opened._cond`).
#[cfg(all(test, target_os = "linux"))]
impl Runtime {
    pub(crate) fn forge_used(&self, used: Vector) {
        self._lock()._used = used;
    }
    pub(crate) fn forge_worker_finished(&self, handle: &str) -> Option<bool> {
        let mut state = self._lock();
        state
            .at(handle)
            .thread
            .as_ref()
            .map(|thread| thread.is_finished())
    }
}

/// Test-only seam (L5 ruling Q2(b): `tests/test_jobs_runtime.py` patches `rt._owner` with
/// SIMULATED_NATIVE_IO owners): set, `_owner` hands its compiled PostgreSQL owner to the hook.
#[cfg(test)]
pub(crate) static OWNER: OnceLock<
    fn(
        pietto_exec::_project::project_execution_postgres::PostgresExecution,
    ) -> Rc<RefCell<dyn CaptureOwner>>,
> = OnceLock::new();

/// Test seam (feature `forge-seam`, L5 ruling Q2(b): `tests/test_execution_api_save.py` patches
/// `PostgresADBCExecution.open`, `__next__` and `close`): set, `_owner` hands its compiled ADBC
/// owner to the hook. No release build enables the feature.
#[cfg(feature = "forge-seam")]
pub static ADBC_OWNER: OnceLock<
    fn(
        pietto_exec::_project::project_execution_postgres_adbc::PostgresADBCExecution,
    ) -> Rc<RefCell<dyn CaptureOwner>>,
> = OnceLock::new();

/// Test seam (feature `forge-seam`, L5 ruling Q2(b): `tests/test_execution_recovery.py` wraps
/// `_owner` to record each built owner's clocks and raise): set, `_owner` returns the hook's
/// error for an owner it built. No release build enables the feature.
#[cfg(feature = "forge-seam")]
pub static BUILT_OWNER: OnceLock<fn(&NativeSource, &dyn CaptureOwner) -> JobResult<()>> =
    OnceLock::new();

/// py: `_project/project_job_runtime.py:1705`
/// The route's own native owner over the original compiled request, and its control lane
/// face; the managed premise is built over this binding's own sources.
pub fn _owner(
    binding: &Arc<ExecutionBinding>,
    source: &NativeSource,
) -> JobResult<(Rc<RefCell<dyn CaptureOwner>>, NativeOwner)> {
    use pietto_exec::_project::project_execution::{
        self as ex, CompiledExecution, prepare_compiled_execution, prepare_execution,
    };
    use pietto_exec::_project::project_execution_mysql::MySQLExecution;
    use pietto_exec::_project::project_execution_postgres::PostgresExecution;
    use pietto_exec::_project::project_execution_postgres_adbc::PostgresADBCExecution;
    use pietto_exec::_project::project_guard_program::prepare_program;
    use pietto_exec::_project::project_guard_runtime::{
        GuardRequest, GuardedExecutionRequest, verify_guarded_execution,
    };
    use pietto_exec::_project::project_refinement_enumeration::{
        RefinedExecutionRequest, verify_refined_execution,
    };

    // Test seam: Python's tests forbid `_owner` for a request that must be refused first.
    #[cfg(feature = "forge-seam")]
    crate::_project::forge_seam::forbidden(&source.access)?;
    let sources = binding.artifact.fields().sources().to_vec();
    let schemas = source.schemas.clone();
    let basis = "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned();
    // shortcut: another family's access gets no premise here (Python builds one over it); the
    // request's own route check refuses that pair first (COMPILED_FRESH_PROFILE_REQUIRED).
    let (mut postgres, mut adbc, mut mysql) = (None, None, None);
    match (source.route.as_str(), &source.access) {
        ("mysql_rows", Access::MySQLAccess(access)) => {
            mysql = Some(Arc::new(ex::MySQLDeploymentPremise {
                access: Arc::clone(access),
                sources,
                schemas,
                basis,
                verify: source.verify,
            }));
        }
        ("postgres_adbc", Access::PostgresAccess(access)) => {
            adbc = Some(Arc::new(ex::PostgresADBCDeploymentPremise {
                access: Arc::clone(access),
                sources,
                schemas,
                route: source.route.clone(),
                basis,
                verify: source.verify,
            }));
        }
        ("mysql_rows" | "postgres_adbc", _) | (_, Access::MySQLAccess(_)) => {}
        (_, Access::PostgresAccess(access)) => {
            postgres = Some(Arc::new(ex::PostgresDeploymentPremise {
                access: Arc::clone(access),
                sources,
                schemas,
                route: source.route.clone(),
                profile: "finite_pg_v1".to_owned(),
                basis,
                verify: source.verify,
            }));
        }
    }
    let limits = Arc::new(source.limits.clone());
    let request = match &source.refinement {
        None => prepare_compiled_execution(
            binding,
            source.access.clone(),
            &source.route,
            limits,
            &source.isolation,
            postgres,
            adbc,
            mysql,
            false,
            &source.supported,
        )?,
        Some(refinement) => {
            let execution = prepare_execution(
                &binding.artifact,
                source.access.clone(),
                limits,
                &source.isolation,
                None,
                Some(Arc::clone(binding)),
                Some(Arc::clone(&refinement.output)),
                mysql,
                &source.route,
                adbc,
                postgres,
            )?;
            match &binding.guarded {
                None => {
                    let request = RefinedExecutionRequest {
                        execution,
                        refinement: Arc::clone(refinement),
                        live_r2: source.witness.clone(),
                        clock: source.clock.clone(),
                        proven: Default::default(),
                    };
                    verify_refined_execution(&request, None)?;
                    CompiledExecution::Refined(Arc::new(request))
                }
                Some(guarded) => {
                    let request = Arc::new(GuardedExecutionRequest {
                        execution,
                        program: prepare_program(
                            guarded,
                            Some(Arc::clone(binding)),
                            Some(Arc::clone(refinement)),
                        )?,
                        allow_guard_sql: false,
                        live_r2: source.witness.clone(),
                        proven: Default::default(),
                    });
                    verify_guarded_execution(&GuardRequest::Guarded(Arc::clone(&request)))?;
                    CompiledExecution::Guarded(request)
                }
            }
        }
    };
    let built = match source.route.as_str() {
        "postgres_adbc" => {
            let owner = PostgresADBCExecution::new(request)?;
            let control = NativeOwner::PostgresAdbc(owner.control());
            #[cfg(feature = "forge-seam")]
            let owner = match ADBC_OWNER.get() {
                Some(hook) => hook(owner),
                None => Rc::new(RefCell::new(owner)),
            };
            #[cfg(not(feature = "forge-seam"))]
            let owner = Rc::new(RefCell::new(owner)) as Rc<RefCell<dyn CaptureOwner>>;
            (owner, control)
        }
        "mysql_rows" => {
            let owner = MySQLExecution::new(request)?;
            let control = NativeOwner::MySQL(owner.control());
            (
                Rc::new(RefCell::new(owner)) as Rc<RefCell<dyn CaptureOwner>>,
                control,
            )
        }
        _ => {
            let owner = PostgresExecution::new(request)?;
            let control = NativeOwner::Postgres(owner.control());
            #[cfg(test)]
            if let Some(hook) = OWNER.get() {
                return Ok((hook(owner), control));
            }
            // Test seam: Python's tests patch `_owner`'s PostgreSQL service read.
            #[cfg(feature = "forge-seam")]
            let owner = crate::_project::forge_seam::controlled(owner);
            #[cfg(not(feature = "forge-seam"))]
            let owner = Rc::new(RefCell::new(owner)) as Rc<RefCell<dyn CaptureOwner>>;
            (owner, control)
        }
    };
    #[cfg(feature = "forge-seam")]
    if let Some(hook) = BUILT_OWNER.get() {
        hook(source, &*built.0.borrow())?;
    }
    Ok(built)
}
