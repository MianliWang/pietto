//! `tests/test_execution_api_publication.py` (base `c32efdd`) rows whose check
//! `project_job_publication` owns and that read a private field (the others are
//! `pietto-execution`'s `tests/forge_l5fp_jobs2/test_execution_api_publication.rs`).

use pietto_results::_project::project_result_binding::ProducerResultBinding;

use super::forge;
use crate::_project::project_job_publication as publication;
use crate::_project::project_job_store as s;

/// tests/test_execution_api_publication.py::test_publication_acceptance_defers_arrow_binding_until_member_verify
///
/// Python forbids `bind_arrow` while the acceptance is made; here the acceptance's stored
/// output holds the producer's `ProducerResultBinding` (its type: no `ArrowResultBinding`
/// exists before a member is verified), and the acceptance itself is the real one.
#[test]
fn test_publication_acceptance_defers_arrow_binding_until_member_verify() {
    let Some(saved) = forge::completed_saved_result("publication-deferral") else {
        return;
    };
    let attempts = s::job_record(&saved.workspace, &saved.job)
        .expect("job_record")
        .attempts;
    assert!(attempts.len() == 1 && attempts[0].terminal.as_deref() == Some("OUTCOME"));
    let (pin, producer, compatibility) = &saved.trust;
    let acceptance = publication::accept_publication(
        &saved.workspace,
        &saved.job,
        &saved.generation,
        saved.snapshot.checkpoint.as_deref().expect("checkpoint"),
        &attempts[0].identity,
        &"publication-arrow-deferral".into(),
        "postgres_rows",
        "stable",
        &saved.user_values,
        pin,
        producer,
        compatibility,
        600,
        None,
        forge::supported(),
    )
    .expect("accept_publication");
    let binding: &ProducerResultBinding = &acceptance._stored_output.binding;
    let _ = binding;
    saved.workspace.close().expect("workspace.close");
}
