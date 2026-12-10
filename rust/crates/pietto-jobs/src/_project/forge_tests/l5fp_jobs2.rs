//! Lane l5fp-jobs2's in-crate forge ports: the rows that need the crate's test-only seams
//! (`COMMIT_FAULT`) or private fields. The lane's helpers are its integration binary's
//! (`tests/forge_l5fp_jobs2/common.rs`), included by path; the crate is `jobs` to both.

use super::forge;
use crate as jobs;

#[path = "../../../tests/forge_l5fp_jobs2/common.rs"]
mod common;
#[path = "l5fp_jobs2/test_execution_api_publication.rs"]
mod test_execution_api_publication;
#[path = "l5fp_jobs2/test_execution_recovery.rs"]
mod test_execution_recovery;
#[path = "l5fp_jobs2/test_jobs_chunks.rs"]
mod test_jobs_chunks;
#[path = "l5fp_jobs2/test_jobs_runtime.rs"]
mod test_jobs_runtime;
#[path = "l5fp_jobs2/test_jobs_saved_replay.rs"]
mod test_jobs_saved_replay;
#[path = "l5fp_jobs2/test_jobs_store.rs"]
mod test_jobs_store;
#[path = "l5fp_jobs2/test_jobs_store_histories.rs"]
pub(super) mod test_jobs_store_histories;
