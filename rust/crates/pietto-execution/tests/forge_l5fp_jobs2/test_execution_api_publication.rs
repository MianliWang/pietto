//! `tests/test_execution_api_publication.py` (base `c32efdd`): publication checks its request
//! before the workspace opens.

use std::sync::Arc;

use pietto_execution::execution::_errors::RequestRejected;
use pietto_execution::execution::_publication::{PublicationReply, publish_saved_generation};
use pietto_execution::py::Value;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;

use super::jobs::_project::project_job_collection as collection;
use super::jobs::_project::project_job_publication as publication;
use super::jobs::_project::project_job_replay as replay;
use super::jobs::_project::project_job_store as store;
use super::jobs::_project::project_job_workspace::Workspace;
use super::{forge, int, not_opened, op, reaches_workspace, reference, refusal, s, supported};

/// The test's `_closing(workspace, job)`: the one OUTCOME attempt.
fn closing(workspace: &Workspace, job: &str) -> String {
    let attempts = store::job_record(workspace, job)
        .expect("job_record")
        .attempts;
    assert!(attempts.len() == 1 && attempts[0].terminal.as_deref() == Some("OUTCOME"));
    attempts[0].identity.clone()
}

/// A compiled-schema value as the caller passes it (`compatibility[-1]`).
fn compiled(value: &CompiledValue) -> Value {
    match value {
        CompiledValue::Int(n) => int(*n),
        CompiledValue::Str(text) => s(text),
        other => panic!("{other:?}"),
    }
}

/// `saved.user_values` as a tuple.
fn values(saved: &forge::SavedResultCase) -> Value {
    let value = |value: &PyValue| match value {
        PyValue::Int(n) => Value::Int(n.clone()),
        other => panic!("{other:?}"),
    };
    Value::Tuple(saved.user_values.iter().map(value).collect())
}

/// The test's `_publish(saved, operation=operation, **overrides)`.
fn publish(
    saved: &forge::SavedResultCase,
    operation: Option<&Value>,
    overrides: &[(&str, Value)],
) -> Result<Arc<PublicationReply>, RequestRejected> {
    let (pin, producer, compatibility) = &saved.trust;
    let given = |name: &str, default: Value| {
        (overrides.iter())
            .find(|(k, _)| *k == name)
            .map_or(default, |(_, v)| v.clone())
    };
    publish_saved_generation(
        &reference(&saved.workspace),
        &s(&saved.job),
        &s(&saved.generation),
        &s(saved.snapshot.checkpoint.as_deref().expect("checkpoint")),
        &s(&closing(&saved.workspace, &saved.job)),
        &given("purpose", s("public-local-publication")),
        &s("postgres_rows"),
        &s("stable"),
        &values(saved),
        &given("expected_pin", s(pin)),
        &s(producer),
        &compiled(compatibility.last().expect("a code identity")),
        &int(600),
        &operation.cloned().unwrap_or_else(op),
        &Value::None,
        forge::supported(),
    )
}

/// `publication.publication(saved.workspace, saved.job, saved.generation)`.
fn published(saved: &forge::SavedResultCase) -> Option<publication::Publication> {
    publication::publication(&saved.workspace, &saved.job, &saved.generation).expect("publication")
}

/// tests/test_execution_api_publication.py::test_publication_checks_the_parameters_type_before_workspace_open
#[test]
fn test_publication_checks_the_parameters_type_before_workspace_open() {
    let zeros = |kind: &str| s(&format!("{kind}-{}", "0".repeat(32)));
    let publish = |parameters: &Value| {
        publish_saved_generation(
            &not_opened('0'),
            &zeros("job"),
            &zeros("gen"),
            &zeros("ckp"),
            &zeros("att"),
            &s("public-local-publication"),
            &s("postgres_rows"),
            &s("stable"),
            &Value::Tuple(vec![]),
            &s(&"0".repeat(64)),
            &s(&"0".repeat(64)),
            &s(&"0".repeat(64)),
            &int(600),
            &op(),
            parameters,
            supported(),
        )
    };
    reaches_workspace(publish(&Value::None));
    let pairs = Value::Other {
        type_name: "list".to_owned(),
        repr: "[('low', 5)]".to_owned(),
    };
    assert_eq!(
        refusal(publish(&pairs)),
        (
            "PIE-R1002".to_owned(),
            "parameters_type_mismatch".to_owned()
        )
    );
}

/// tests/test_execution_api_publication.py::test_publication_preserves_real_members_and_source_free_saved_read
#[test]
fn test_publication_preserves_real_members_and_source_free_saved_read() {
    let Some(saved) = forge::completed_saved_result("publication-preserves") else {
        return;
    };
    let reply = publish(&saved, None, &[]).expect("publish");
    let checkpoint = saved.snapshot.checkpoint.clone().expect("checkpoint");
    assert_eq!(
        (
            reply.terminal.as_str(),
            reply.checkpoint.as_deref(),
            reply.extent,
            reply.operation.is_some()
        ),
        ("PUBLISHED", Some(checkpoint.as_str()), Some(3), true)
    );
    let found = published(&saved).expect("a publication");
    assert_eq!(
        (
            &found.checkpoint,
            &found.closing,
            found.extent,
            found.members
        ),
        (&checkpoint, &closing(&saved.workspace, &saved.job), 3, 2)
    );
    let (pin, producer, compatibility) = &saved.trust;
    let acceptance = replay::accept_saved_read(
        &saved.workspace,
        &saved.job,
        &saved.generation,
        &found.checkpoint,
        &replay::new_consumer(),
        "complete_capture",
        found.extent,
        &"publication-source-free-read".into(),
        "postgres_rows",
        &saved.user_values,
        pin,
        producer,
        compatibility,
        600,
        2,
        None,
        forge::supported(),
    )
    .expect("accept_saved_read");
    let publisher = store::claim_publisher(&saved.workspace, &saved.job, &forge::op())
        .expect("claim_publisher");
    replay::register_consumer(&publisher, &acceptance, &forge::op(), None)
        .expect("register_consumer");
    let session = replay::open_replay(&publisher, &acceptance, &forge::op()).expect("open_replay");
    let mut rows = Vec::new();
    loop {
        let item = match session.next(2, &forge::op()).expect("next") {
            super::jobs::py::DeliveryOrSavedScopeEnd::SavedScopeEnd(_) => break,
            super::jobs::py::DeliveryOrSavedScopeEnd::Delivery(item) => item,
        };
        {
            use arrow_array::Array;
            let batch = item.batch.lock().expect("batch");
            let batch = batch._batch.as_ref().expect("an open batch");
            let column = |i: usize| {
                (batch.column(i).as_any())
                    .downcast_ref::<arrow_array::Int64Array>()
                    .expect("int8")
                    .clone()
            };
            let (a, b) = (column(0), column(1));
            rows.extend(
                (0..batch.num_rows()).map(|r| (a.value(r), (!b.is_null(r)).then(|| b.value(r)))),
            );
        }
        session
            .acknowledge(&item, &forge::op())
            .expect("acknowledge");
    }
    assert_eq!(rows, saved.expected_rows);
    session.close();
    publisher.close().expect("publisher.close");
    saved.workspace.close().expect("workspace.close");
}

/// tests/test_execution_api_publication.py::test_publication_replay_reports_partial_without_claiming_again
///
/// Python forbids `store.claim_publisher` on the replay; by ruling Q2 (a) the publisher epoch
/// the replay leaves is the first publication's.
#[test]
fn test_publication_replay_reports_partial_without_claiming_again() {
    let Some(saved) = forge::completed_saved_result("publication-replay") else {
        return;
    };
    let epoch = || {
        store::job_record(&saved.workspace, &saved.job)
            .expect("job_record")
            .publisher_epoch
    };
    let operation = op();
    let first = publish(&saved, Some(&operation), &[]).expect("publish");
    assert_eq!(first.terminal, "PUBLISHED");
    let claimed = epoch();
    let replayed = publish(&saved, Some(&operation), &[]).expect("replayed");
    assert_eq!(replayed.terminal, "REPLY_LOST_OR_PARTIAL");
    assert_eq!(epoch(), claimed, "replayed publication claimed a publisher");
    assert_eq!(replayed.operation, first.operation);
    let conflict = publish(
        &saved,
        Some(&operation),
        &[("purpose", s("different-publication"))],
    );
    assert_eq!(refusal(conflict).0, "PIE-R1010");
    saved.workspace.close().expect("workspace.close");
}

/// tests/test_execution_api_publication.py::test_publication_refuses_bad_trust_and_missing_member_before_publication
#[test]
fn test_publication_refuses_bad_trust_and_missing_member_before_publication() {
    let Some(saved) = forge::completed_saved_result("publication-bad-trust") else {
        return;
    };
    let bad_trust = publish(&saved, None, &[("expected_pin", s(&"0".repeat(64)))]);
    assert_eq!(refusal(bad_trust).0, "PIE-R1009");
    assert!(published(&saved).is_none());
    let member = &saved.snapshot.members[0];
    std::fs::remove_file(
        std::path::Path::new(&saved.workspace.root)
            .join("chunks")
            .join(&member.file),
    )
    .expect("unlink");
    assert_eq!(refusal(publish(&saved, None, &[])).0, "PIE-R1009");
    assert!(published(&saved).is_none());
    saved.workspace.close().expect("workspace.close");
}

/// tests/test_execution_api_publication.py::test_publication_refuses_a_retired_unpublished_generation
#[test]
fn test_publication_refuses_a_retired_unpublished_generation() {
    let Some(saved) = forge::completed_saved_result("publication-retired") else {
        return;
    };
    let publisher = store::claim_publisher(&saved.workspace, &saved.job, &forge::op())
        .expect("claim_publisher");
    collection::retire_generation(&publisher, &saved.generation, &forge::op())
        .expect("retire_generation");
    publisher.close().expect("publisher.close");
    assert_eq!(refusal(publish(&saved, None, &[])).0, "PIE-R1009");
    assert!(published(&saved).is_none());
    saved.workspace.close().expect("workspace.close");
}
