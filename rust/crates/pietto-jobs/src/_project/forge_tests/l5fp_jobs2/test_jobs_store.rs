//! `tests/test_jobs_store.py` (base `c32efdd`) rows that need the crate's test-only commit
//! fault; the others are in `tests/forge_l5fp_jobs2/test_jobs_store.rs`.

use super::common::built;
use super::forge::{self, raises_store, verify_store};
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace as w;

/// tests/test_jobs_store.py::test_injected_ambiguous_commit_has_zero_or_one_queryable_effect
///
/// Python replaces `project_job_workspace.commit`; Rust has no seam, so the test-only
/// `COMMIT_FAULT` (ruling Q2(b)) fails each commit of this thread as a lost reply.
#[test]
fn test_injected_ambiguous_commit_has_zero_or_one_queryable_effect() {
    let template = &built("1").template;
    for injection in ["before_commit", "after_commit"] {
        let root = forge::scratch("store-ambiguous").join("workspace");
        let ws = forge::create_workspace(&root, w::DEFAULT_BUDGET, w::FORMAT_V2).unwrap();
        let operation = forge::op();
        w::COMMIT_FAULT.set(Some(injection == "after_commit"));
        let registered = s::register_job(&ws, template, &operation);
        w::COMMIT_FAULT.set(None);
        raises_store(registered, "STORE_COMMIT_UNKNOWN");
        raises_store(
            s::query_operation(&ws, &operation, None, None),
            "WORKSPACE_RETIRED",
        );
        ws.close().unwrap();
        let fresh = forge::open_workspace(&ws.root, &ws.identity).unwrap();
        let queried = s::query_operation(&fresh, &operation, None, None).unwrap();
        let jobs: i64 = w::read(&fresh, |c| {
            Ok(c.query_row("SELECT count(*) FROM job", [], |r| r.get(0))?)
        })
        .unwrap();
        if injection == "before_commit" {
            assert!(queried.is_none() && jobs == 0);
        } else {
            assert_eq!(queried.expect("queried").observation, "QUERIED");
            assert_eq!(jobs, 1);
        }
        verify_store(&fresh).unwrap();
        fresh.close().unwrap();
    }
}
