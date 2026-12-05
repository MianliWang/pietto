//! Mirror of `pietto._project.project_public_verified_export` (`src/pietto/_project/project_public_verified_export.py`, 49 lines; Pietto 191f0eed).
//!
//! Private composition for D69.10's read-only verified saved export. POSIX-only, as the job
//! modules it composes (on Windows CPython the call raises `ModuleNotFoundError` for `fcntl`).
#![allow(clippy::too_many_arguments)] // Python signature kept (RS-6)

#[cfg(unix)]
use std::sync::Arc;

#[cfg(unix)]
use crate::_project::project_job_capture::{SnapshotReader, checkpoint_snapshot};
#[cfg(unix)]
use crate::_project::project_job_replay::{self as replay, SavedReadAcceptance};
#[cfg(unix)]
use crate::_project::project_job_workspace::{JobResult, Workspace};

/// py: `_project/project_public_verified_export.py:6`
/// A fresh saved-read acceptance (a new consumer identity, never registered) and a reader over
/// its checkpoint. `supported` is `supported_compatibility()` (as for `accept_saved_read`).
#[cfg(unix)]
pub fn open_verified_export(
    workspace: &Workspace,
    job: &str,
    generation: &str,
    checkpoint: &str,
    scope: &str,
    extent: i64,
    purpose: &pyvalue::PyStr,
    route: &str,
    values: &[pietto_plan::_project::project_sql_emission_parameters::PyValue],
    expected_pin: &str,
    accepted_producer: &str,
    accepted_compatibility: &[pietto_project_base::_project::project_compiled_schema::Value],
    seconds: i64,
    batch_rows: i64,
    parameters: Option<
        &indexmap::IndexMap<
            String,
            pietto_plan::_project::project_sql_emission_parameters::PyValue,
        >,
    >,
    supported: &[pietto_project_base::_project::project_compiled_schema::Value],
) -> JobResult<(Arc<SavedReadAcceptance>, SnapshotReader)> {
    let acceptance = replay::accept_saved_read(
        workspace,
        job,
        generation,
        checkpoint,
        &replay::new_consumer(),
        scope,
        extent,
        purpose,
        route,
        values,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        seconds,
        batch_rows,
        parameters,
        supported,
    )?;
    let snapshot = checkpoint_snapshot(workspace, job, generation, Some(checkpoint))?;
    let reader = SnapshotReader::new(workspace, &snapshot, &acceptance._stored_output)?;
    Ok((acceptance, reader))
}
