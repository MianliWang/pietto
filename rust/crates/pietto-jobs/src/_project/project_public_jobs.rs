//! Mirror of `pietto._project.project_public_jobs` (`src/pietto/_project/project_public_jobs.py`, 352 lines; Pietto 191f0eed).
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

use std::sync::{Arc, Mutex, PoisonError};

use indexmap::IndexMap;
use pietto_exec::_project::project_execution_template::{ExecutionBinding, ExecutionTemplate};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pyvalue::json::Value as Json;
use pyvalue::{PyError, PyErrorKind};

use crate::_project::project_job_runtime::{
    _open_runtime, Classify, MIB, NativeSource, Opener, Policy, Runtime, SinkTarget, Trust, Unit,
    UnitState,
};
use crate::_project::project_job_store::{
    self as store, CONTROL_OPERATIONS, OperationResult, limit_of,
};
use crate::_project::project_job_workspace::{
    CONTROL_RESERVE, JobError, JobResult, Number, Workspace, open_workspace, read,
};
use pietto_exec::_project::project_execution::{ExecutionLimits, Verify};
use pietto_exec::_project::project_public_r2_proposal::{LiveR2Preparation, R2SourceInput};
use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;
use pietto_project_base::_project::project_compiled_schema as schema;

/// py: `_project/project_public_jobs.py:14`
pub const _DATA_OPERATIONS: i64 = 65536 - CONTROL_OPERATIONS;

/// py: `_project/project_public_jobs.py:17`
/// One bounded single-unit coordinator policy derived from fresh facts.
pub fn policy_for(budget: i64, operations: i64) -> Policy {
    Policy {
        connections: 1,
        workers: 1,
        queue: 1,
        durable: (64 * MIB).min((budget - CONTROL_RESERVE).div_euclid(2)),
        operations,
        ..Policy::default()
    }
}

/// py: `_project/project_public_jobs.py:29`
/// Fresh v7 budget and data-operation allowance for one public unit. `workspace_ref` is
/// `execution._workspace.WorkspaceRef` (above this crate): its `root` and `identity`.
pub fn runtime_capacity(root: &str, identity: &str) -> JobResult<(i64, i64)> {
    _runtime_capacity(root, identity, open_workspace)
}

/// `runtime_capacity` over `opener` (the runtime's opener seam).
pub fn _runtime_capacity(root: &str, identity: &str, opener: Opener) -> JobResult<(i64, i64)> {
    let verified = opener(root, identity, Number::Float(5.0))?;
    let budget = verified.budget;
    let counted = read(&verified, |c| {
        Ok(c.query_row("SELECT count(*) FROM operation", [], |r| r.get::<_, i64>(0))?)
    });
    // `finally: verified.close()`: its failure replaces the count's outcome.
    let operations = verified.close().and(counted)?;
    let (data, limit) = (_DATA_OPERATIONS, limit_of("operation"));
    // Test seam: Python's tests patch `_DATA_OPERATIONS` and `store.LIMITS["operation"]`.
    #[cfg(feature = "forge-seam")]
    let (data, limit) = (crate::_project::forge_seam::OPERATIONS.with(std::cell::Cell::get))
        .unwrap_or((data, limit));
    let available = (data - operations).min(limit - CONTROL_OPERATIONS - operations);
    if available <= 0 {
        return Err(JobError::store("STORE_LIMIT"));
    }
    Ok((budget, available))
}

/// py: `_project/project_public_jobs.py:53`
/// Persist the caller's first operation, then the remaining immutable setup. Of two calls that
/// register a job for one operation, the later one gets the job, the observation that says so
/// and no generation.
pub fn register_generation(
    workspace_ref: &Arc<Workspace>,
    template: &ExecutionTemplate,
    binding: &Arc<ExecutionBinding>,
    route: &str,
    isolation: &str,
    operation: &str,
    job: Option<&str>,
) -> JobResult<(OperationResult, String, String)> {
    let (registered, job) = match job {
        None => {
            let registered = store::register_job(workspace_ref, template, operation)?;
            let job = registered.job.clone();
            // The job is the other call's, which may be about to claim it.
            if registered.observation != "COMMITTED_THIS_CALL" {
                return Ok((registered, job, String::new()));
            }
            (Some(registered), job)
        }
        Some(job) => (None, job.to_owned()),
    };
    let publisher = store::claim_publisher(workspace_ref, &job, &store::new_operation())?;
    let identity = |result: &OperationResult, name: &str| -> JobResult<String> {
        match result.get(name)? {
            Json::Str(text) => Ok(text.as_str().expect("an identity").to_owned()),
            other => unreachable!("{name} is a str, not {other:?}"),
        }
    };
    let result = (|| {
        let record = store::register_binding(
            &publisher,
            binding,
            &if registered.is_none() {
                operation.to_owned()
            } else {
                store::new_operation()
            },
        )?;
        let generation = store::register_generation(
            &publisher,
            &identity(&record, "binding")?,
            binding,
            route,
            isolation,
            &store::new_operation(),
        )?;
        Ok((record, identity(&generation, "generation")?))
    })();
    let (record, generation) = publisher.close().and(result)?;
    Ok((registered.unwrap_or(record), job, generation))
}

/// py: `_project/project_public_jobs.py:84`
/// The private retained runtime of one public operation awaiting relief.
#[derive(Debug)]
pub struct PendingClose {
    pub runtime: Mutex<Option<Arc<Runtime>>>,
    pub handle: String,
}
pyvalue::identity_eq!(PendingClose);
impl PendingClose {
    /// py: line 89
    pub fn new(opened: Arc<Runtime>, handle: &str) -> Self {
        Self {
            runtime: Mutex::new(Some(opened)),
            handle: handle.to_owned(),
        }
    }
    /// py: line 92
    /// One cleanup retry, bounded as the runtime's own close: a slow host is no refusal.
    pub fn close(&self) -> JobResult<Option<UnitState>> {
        self._close(60.0)
    }
    /// `close`, waiting up to `seconds` for the retried unit; one that waits again is refused
    /// at once.
    pub(crate) fn _close(&self, seconds: f64) -> JobResult<Option<UnitState>> {
        #[cfg(all(unix, feature = "forge-seam"))]
        crate::_project::forge_seam::pending_close()?;
        let slot = || self.runtime.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(opened) = slot().clone() else {
            return Ok(None);
        };
        let state = opened.relieve(&self.handle, seconds)?;
        if state.terminal.is_none() {
            return Err(JobError::store("RUNTIME_CLOSE_UNJOINED"));
        }
        let report = opened.close(60.0);
        if !report.unjoined.is_empty() {
            return Err(JobError::store("RUNTIME_CLOSE_UNJOINED"));
        }
        *slot() = None;
        Ok(Some(state))
    }
}

/// `max(1, math.ceil(seconds))`.
pub fn _ceil_seconds(seconds: f64) -> JobResult<i64> {
    let error = |kind, message: &str| {
        JobError::Py(PyError {
            kind,
            message: message.to_owned(),
        })
    };
    if seconds.is_nan() {
        return Err(error(
            PyErrorKind::ValueError,
            "cannot convert float NaN to integer",
        ));
    }
    if seconds.is_infinite() {
        return Err(error(
            PyErrorKind::OverflowError,
            "cannot convert float infinity to integer",
        ));
    }
    // A huge float saturates; `submit` refuses it as it refuses Python's huge int.
    Ok((seconds.ceil() as i64).max(1))
}

/// The body the four public units share: fresh capacity and policy, one private runtime,
/// reconcile, submit `unit`, then wait for its terminal or for `waiting`, which keeps the
/// runtime open in a `PendingClose`; otherwise the runtime closes in a `finally`.
pub fn _unit_run(
    root: &str,
    identity: &str,
    waiting: &str,
    unit: impl FnOnce(&Policy) -> JobResult<Unit>,
    opener: Opener,
) -> JobResult<(UnitState, Option<PendingClose>)> {
    let (budget, operations) = _runtime_capacity(root, identity, opener)?;
    let policy = policy_for(budget, operations);
    let opened = _open_runtime(root, identity, &policy, Number::Float(5.0), opener)?;
    let result = (|| {
        while !opened.reconcile()?.is_empty() {}
        let alone = Unit {
            alone: true,
            ..unit(&policy)?
        };
        let handle = opened.submit(Arc::new(alone))?;
        loop {
            let state = opened.wait(&handle, 1.0)?;
            if state.terminal.is_some() {
                return Ok((state, None));
            }
            if state.activity.as_deref() == Some(waiting) {
                let pending = PendingClose::new(Arc::clone(&opened), &handle);
                return Ok((state, Some(pending)));
            }
        }
    })();
    if matches!(result, Ok((_, Some(_)))) {
        return result;
    }
    let report = opened.close(60.0);
    if !report.unjoined.is_empty() {
        return Err(JobError::store("RUNTIME_CLOSE_UNJOINED"));
    }
    result
}

/// A unit's `NativeSource` (no refinement; a recovery's clock comes from its acceptance).
fn source(
    route: &str,
    access: Access,
    schemas: Vec<String>,
    verify: Verify,
    limits: ExecutionLimits,
    isolation: &str,
    live_r2: Option<Arc<LiveR2Preparation>>,
    supported: Vec<schema::Value>,
) -> Option<Arc<NativeSource>> {
    Some(Arc::new(NativeSource {
        route: route.to_owned(),
        access,
        schemas,
        verify,
        limits,
        isolation: isolation.to_owned(),
        refinement: None,
        live_r2,
        witness: None,
        clock: None,
        supported,
    }))
}

/// py: `_project/project_public_jobs.py:107`
/// Run the one private CAPTURE unit to its recorded terminal state. `workspace_ref` is its
/// `root` and `identity` (as in `runtime_capacity`).
pub fn capture(
    root: &str,
    identity: &str,
    job: &str,
    generation: &str,
    template: Option<Arc<ExecutionTemplate>>,
    route: &str,
    access: Access,
    schemas: Vec<String>,
    verify: Verify,
    limits: ExecutionLimits,
    isolation: &str,
    values: Vec<PyValue>,
    parameters: Option<IndexMap<String, PyValue>>,
    supported: Vec<schema::Value>,
    operation: Option<String>,
    classify: Option<Classify>,
) -> JobResult<(UnitState, Option<PendingClose>)> {
    _unit_run(
        root,
        identity,
        "WAITING_FOR_CLEANUP",
        |policy| {
            Ok(Unit {
                seconds: _ceil_seconds(limits.seconds)?,
                values,
                parameters,
                source: source(
                    route, access, schemas, verify, limits, isolation, None, supported,
                ),
                durable: policy.durable,
                operations: policy.operations,
                operation,
                classify,
                template,
                ..Unit::new("CAPTURE", root, identity, job, generation, None)
            })
        },
        open_workspace,
    )
}

/// py: `_project/project_public_jobs.py:162`
/// First R2 capture: the runtime calls begin_extraction before any page.
pub fn capture_recoverable(
    root: &str,
    identity: &str,
    job: &str,
    generation: &str,
    template: Option<Arc<ExecutionTemplate>>,
    route: &str,
    access: Access,
    schemas: Vec<String>,
    verify: Verify,
    limits: ExecutionLimits,
    isolation: &str,
    values: Vec<PyValue>,
    parameters: Option<IndexMap<String, PyValue>>,
    source_requirements: Option<Vec<R2SourceInput>>,
    live_r2: Option<Arc<LiveR2Preparation>>,
    supported: Vec<schema::Value>,
    operation: Option<String>,
    classify: Option<Classify>,
) -> JobResult<(UnitState, Option<PendingClose>)> {
    _unit_run(
        root,
        identity,
        "WAITING_FOR_CLEANUP",
        |policy| {
            Ok(Unit {
                seconds: _ceil_seconds(limits.seconds)?,
                values,
                parameters,
                source: source(
                    route, access, schemas, verify, limits, isolation, live_r2, supported,
                ),
                durable: policy.durable,
                operations: policy.operations,
                extraction: true,
                source_requirements,
                operation,
                classify,
                template,
                ..Unit::new("CAPTURE", root, identity, job, generation, None)
            })
        },
        open_workspace,
    )
}

/// py: `_project/project_public_jobs.py:223`
/// One fresh R2 attempt; runtime compares saved occurrences before commit.
pub fn recover_recoverable(
    root: &str,
    identity: &str,
    job: &str,
    generation: &str,
    checkpoint: Option<String>,
    template: Option<Arc<ExecutionTemplate>>,
    route: &str,
    access: Access,
    schemas: Vec<String>,
    verify: Verify,
    limits: ExecutionLimits,
    isolation: &str,
    values: Vec<PyValue>,
    parameters: Option<IndexMap<String, PyValue>>,
    trust: Option<Trust>,
    purpose: &str,
    seconds: i64,
    source_requirements: Option<Vec<R2SourceInput>>,
    live_r2: Option<Arc<LiveR2Preparation>>,
    operation: Option<String>,
    supported: Vec<schema::Value>,
    classify: Option<Classify>,
) -> JobResult<(UnitState, Option<PendingClose>)> {
    _unit_run(
        root,
        identity,
        "WAITING_FOR_CLEANUP",
        |policy| {
            Ok(Unit {
                seconds,
                values,
                parameters,
                source: source(
                    route, access, schemas, verify, limits, isolation, live_r2, supported,
                ),
                durable: policy.durable,
                operations: policy.operations,
                checkpoint,
                purpose: purpose.to_owned(),
                operation,
                classify,
                source_requirements,
                template,
                ..Unit::new("RECOVER", root, identity, job, generation, trust)
            })
        },
        open_workspace,
    )
}

/// py: `_project/project_public_jobs.py:291`
/// Run one live relay through the same bounded private coordinator.
pub fn relay(
    root: &str,
    identity: &str,
    job: &str,
    generation: &str,
    template: Option<Arc<ExecutionTemplate>>,
    route: &str,
    access: Access,
    schemas: Vec<String>,
    verify: Verify,
    limits: ExecutionLimits,
    isolation: &str,
    values: Vec<PyValue>,
    parameters: Option<IndexMap<String, PyValue>>,
    trust: Option<Trust>,
    sink: Option<Arc<SinkTarget>>,
    purpose: &str,
    rows: i64,
    batch_rows: i64,
    supported: Vec<schema::Value>,
    operation: Option<String>,
    classify: Option<Classify>,
) -> JobResult<(UnitState, Option<PendingClose>)> {
    _unit_run(
        root,
        identity,
        "WAITING_FOR_DOWNSTREAM",
        |policy| {
            Ok(Unit {
                seconds: _ceil_seconds(limits.seconds)?,
                values,
                parameters,
                source: source(
                    route, access, schemas, verify, limits, isolation, None, supported,
                ),
                durable: policy.durable,
                operations: policy.operations,
                sink,
                rows,
                purpose: purpose.to_owned(),
                batch_rows,
                operation,
                classify,
                template,
                ..Unit::new("RELAY", root, identity, job, generation, trust)
            })
        },
        open_workspace,
    )
}
