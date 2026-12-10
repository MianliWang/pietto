//! L5 forge ports that reach private runtime fields (`CaptureSession::_observed`, `_staged`,
//! `_pid`, ...): compiled only under `cargo test`. The builders are the integration tests'
//! (`tests/forge/`), included here by path; the crate is `jobs` to both.
//!
//! One submodule per Python test file; each test's first doc line names its Python original.

use std::sync::Arc;

use crate as jobs;
use jobs::_project::project_job_capture::{CaptureSession, StagedChunk};
use jobs::_project::project_job_workspace::JobResult;

#[path = "../../tests/forge/mod.rs"]
mod forge;

pub(super) mod children;
mod l5fp_jobs2;
mod test_jobs_capture;
mod test_jobs_capture_histories;
mod test_jobs_publication_histories;
mod test_jobs_recovery_histories;
mod test_jobs_runtime_histories;

/// `probe.stage_frame(session, rows, size=size, terminal=terminal)`: ARROW_FREE_STORAGE_STEP,
/// what a checked batch of `rows` would materialize; positions advance exactly as the checked
/// producer step assigns them (storage-mechanics tests only; real captures go through `stage`).
fn stage_frame(
    session: &CaptureSession,
    rows: i64,
    size: usize,
    terminal: Option<&str>,
) -> JobResult<Arc<StagedChunk>> {
    let workspace = session.publisher.r#use()?;
    let (start, batches) = (session._observed.get(), i64::from(rows != 0));
    session._observed.set(start + rows);
    session._batches.set(session._batches.get() + batches);
    let frame = forge::synthetic_frame(rows, size, &forge::unhex(&session.contract));
    session._materialize(workspace, &frame, start, rows, batches, None, terminal)
}

/// `stage_frame(session, rows)` with the default size, staged successfully.
fn staged(session: &CaptureSession, rows: i64) -> Arc<StagedChunk> {
    stage_frame(session, rows, 64, None).expect("stage_frame")
}
