//! Ported from `tests/test_cli_project_emit_sql.py::test_invalid_runtime_outcome_cannot_publish_a_success_file`
//! (L5, cluster l5tcli): a VERIFIED-labelled outcome that carries no artifact never serializes
//! as a success document; it becomes the PIE-B1008 integrity blocker, as the 0.2.3 oracle does.
#![allow(clippy::arc_with_non_send_sync)] // the serializer takes `&Arc<EmissionOutcome>`; the test is single-threaded
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::{
    EmissionOutcome, serialize_project_sql_emission,
};

#[test]
fn a_verified_outcome_without_its_artifact_is_an_integrity_blocker() {
    let outcome = Arc::new(EmissionOutcome::failure(
        "VERIFIED",
        vec![],
        vec![],
        vec![],
        None,
    ));
    let data = serialize_project_sql_emission(&outcome).expect("a document");
    let text = String::from_utf8(data).expect("UTF-8");
    assert!(text.ends_with('\n'), "{text}");
    assert!(text.contains(r#""status":"BLOCKED""#), "{text}");
    assert!(text.contains(r#""artifact":null"#), "{text}");
    assert!(text.contains(r#""code":"PIE-B1008""#), "{text}");
    assert!(text.contains(r#""reason":"ARTIFACT_INTEGRITY""#), "{text}");
}
