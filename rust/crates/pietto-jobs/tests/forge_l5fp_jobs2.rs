//! L5 forge ports of lane l5fp-jobs2 that need no private runtime field (the others live in the
//! in-crate `_project::forge_tests`). One submodule per Python test file; each test's first
//! doc line names its Python original. The group's builders are `forge` (`tests/forge/`), this
//! lane's own helpers `common`.
#![cfg(target_os = "linux")] // the forge ports need a store (`tests/main.rs`)

use pietto_jobs as jobs;

use crate::forge;

#[path = "forge_l5fp_jobs2/common.rs"]
mod common;
#[path = "forge_l5fp_jobs2/test_jobs_chunks.rs"]
mod test_jobs_chunks;
#[path = "forge_l5fp_jobs2/test_jobs_store.rs"]
mod test_jobs_store;
#[path = "forge_l5fp_jobs2/test_jobs_workspace.rs"]
mod test_jobs_workspace;
