//! Package `_project` in `pietto-jobs`.
//!
//! The modules that import `fcntl` (directly or through another) are POSIX-only: on Windows
//! CPython importing them raises `ModuleNotFoundError: No module named 'fcntl'`.

#[cfg(unix)]
pub mod project_job_capture;
#[cfg(unix)]
pub mod project_job_chunks;
#[cfg(unix)]
pub mod project_job_collection;
#[cfg(unix)]
pub mod project_job_delivery;
#[cfg(unix)]
pub mod project_job_extraction;
#[cfg(unix)]
pub mod project_job_publication;
#[cfg(unix)]
pub mod project_job_replay;
#[cfg(unix)]
pub mod project_job_runtime;
pub mod project_job_sink;
#[cfg(unix)]
pub mod project_job_store;
pub mod project_job_workspace;
#[cfg(unix)]
pub mod project_public_jobs;
pub mod project_public_verified_export;
