//! L5 forge ports of lane l5fp-qbir1 (L5-FORGE-INDEX §4) that `pietto.execution` owns: the R2
//! entry points over a forged unopenable workspace and the live preparation's refusals.
//!
//! One submodule per Python test file; each test's first doc line names its Python original.
#![cfg(unix)]
#![allow(clippy::result_large_err, clippy::arc_with_non_send_sync)]

#[path = "forge_l5fp_qbir1/common.rs"]
mod common;
#[path = "forge_l5fp_qbir1/test_project_r2_proposal.rs"]
mod test_project_r2_proposal;
