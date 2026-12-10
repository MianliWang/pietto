//! Package `_project` in `pietto-jobs`.
//!
//! The modules that import `fcntl` (directly or through another) are POSIX-only: on Windows
//! CPython importing them raises `ModuleNotFoundError: No module named 'fcntl'`.

#[cfg(unix)]
pub mod project_job_capture;
// Test seam (feature `forge-seam`, L5 Q2(b)): a controlled source for the runtime's owner.
#[cfg(all(unix, feature = "forge-seam"))]
pub mod forge_seam;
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

// L5 forge ports that reach private runtime fields (L5-FORGE-INDEX §3). They need a store,
// which off Linux refuses the platform (PL.138 (8); `qualified_platforms` witnesses it).
#[cfg(all(test, target_os = "linux"))]
mod forge_tests;
// Lane l5fp-jobs1's forge ports (its own in-crate home; the kit stays l5fx-jobs's).
#[cfg(all(test, target_os = "linux"))]
mod forge_l5fp_jobs1;
