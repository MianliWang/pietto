//! Mirror of `pietto.execution._inspection` (`src/pietto/execution/_inspection.py`, 117 lines; Pietto 191f0eed).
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

use crate::execution::_errors::{Raised, RequestRejected, failure, workspace_failure};
use crate::py::{Instance, Value};
use pietto_exec::_project::project_execution::RowSecurity;
use pietto_jobs::_project::project_job_capture as capture;
use pietto_jobs::_project::project_job_store as store;
use pietto_jobs::_project::project_job_workspace::{
    self as private_workspace, JobError, JobResult,
};

/// py: `execution/_inspection.py:17`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GenerationObservation {
    pub identity: String,
    pub route: String,
    pub isolation: String,
    pub checkpoint: Option<String>,
    pub frontier: i64,
    pub committed: Vec<(i64, i64)>,
    pub holes: Vec<(i64, i64)>,
    pub observed_end: Option<i64>,
    pub closings: Vec<String>,
    /// The notes of the outcomes that those attempts recorded, each once.
    pub notes: Vec<String>,
    /// The `row_security` of the same outcomes, each once.
    pub row_security: Vec<RowSecurity>,
}

/// py: `execution/_inspection.py:32`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JobObservation {
    pub job: String,
    pub revision: i64,
    pub generations: Vec<std::sync::Arc<crate::execution::_inspection::GenerationObservation>>,
}

/// py: `execution/_inspection.py:40`
pub fn _snapshot(
    workspace: &private_workspace::Workspace,
    job: &str,
    generation: &str,
) -> JobResult<Option<capture::CheckpointSnapshot>> {
    match capture::checkpoint_snapshot(workspace, job, generation, None) {
        Err(JobError::Store(caught)) if caught.0 == "CAPTURE_UNKNOWN" => Ok(None),
        other => other.map(Some),
    }
}

/// py: `execution/_inspection.py:49`
pub fn _observe(workspace: &private_workspace::Workspace, job: &str) -> JobResult<JobObservation> {
    let before = store::job_record(workspace, job)?;
    let mut generations = Vec::new();
    for generation in &before.generations {
        let closed = || {
            (before.attempts.iter()).filter(|attempt| {
                attempt.generation == generation.identity && attempt.terminal.is_some()
            })
        };
        let closings = closed().map(|attempt| attempt.identity.clone()).collect();
        let mut notes: Vec<String> = Vec::new();
        for note in closed().flat_map(store::AttemptRecord::notes) {
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
        let mut row_security: Vec<RowSecurity> = Vec::new();
        for row in closed().flat_map(store::AttemptRecord::row_security) {
            if !row_security.contains(&row) {
                row_security.push(row);
            }
        }
        let (checkpoint, frontier, committed, holes, observed_end) =
            match _snapshot(workspace, job, &generation.identity)? {
                None => (None, 0, vec![], vec![], None),
                Some(snapshot) => (
                    snapshot.checkpoint,
                    snapshot.frontier,
                    snapshot.committed,
                    snapshot.holes,
                    snapshot.observed_end,
                ),
            };
        generations.push(std::sync::Arc::new(GenerationObservation {
            identity: generation.identity.clone(),
            route: generation.route.clone(),
            isolation: generation.isolation.clone(),
            checkpoint,
            frontier,
            committed,
            holes,
            observed_end,
            closings,
            notes,
            row_security,
        }));
    }
    let after = store::job_record(workspace, job)?;
    if after.revision != before.revision {
        return Err(JobError::store("JOB_REVISION"));
    }
    Ok(JobObservation {
        job: job.to_owned(),
        revision: before.revision,
        generations,
    })
}

/// py: `execution/_inspection.py:90`
pub fn inspect_job(
    workspace: &Value,
    job: &Value,
) -> Result<std::sync::Arc<crate::execution::_inspection::JobObservation>, RequestRejected> {
    let refuse = |code, detail| RequestRejected::new(failure(code, Some(detail), None, None, None));
    let Value::Object(Instance::WorkspaceRef(workspace)) = workspace else {
        return Err(refuse("PIE-R1002", "PUBLIC_WORKSPACE_REFERENCE"));
    };
    match job {
        Value::None => return Err(refuse("PIE-R1001", "PUBLIC_JOB_REQUIRED")),
        Value::Str(_) => {}
        _ => return Err(refuse("PIE-R1002", "PUBLIC_JOB_TYPE")),
    }
    let observed = || -> Result<JobObservation, Box<Raised>> {
        let opened = private_workspace::open_workspace(
            &workspace.root,
            &workspace.identity,
            private_workspace::Number::Float(5.0),
        )?;
        // A `str` job with a lone surrogate is no valid identity either: JOB_UNKNOWN.
        let observation = _observe(&opened, job.text().unwrap_or_default());
        opened.close()?;
        Ok(observation?)
    };
    observed()
        .map(std::sync::Arc::new)
        .map_err(|error| RequestRejected::new(workspace_failure(&error)))
}
