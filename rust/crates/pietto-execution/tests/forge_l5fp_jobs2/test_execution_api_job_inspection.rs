//! `tests/test_execution_api_job_inspection.py` (base `c32efdd`): inspection checks its
//! arguments before the workspace opens.

use pietto_execution::execution::_inspection::inspect_job;
use pietto_execution::py::Value;

use super::{forge, int, not_opened, op, reaches_workspace, reference, refusal, s};

/// tests/test_execution_api_job_inspection.py::test_inspection_refuses_invalid_public_arguments_before_opening
#[test]
fn test_inspection_refuses_invalid_public_arguments_before_opening() {
    let workspace = not_opened('0');
    reaches_workspace(inspect_job(
        &workspace,
        &s(&format!("job-{}", "0".repeat(32))),
    ));
    for (job, expected) in [
        (Value::None, ("PIE-R1001", "job_missing")),
        (int(1), ("PIE-R1002", "job_type_mismatch")),
    ] {
        assert_eq!(
            refusal(inspect_job(&workspace, &job)),
            (expected.0.to_owned(), expected.1.to_owned())
        );
    }
}

/// tests/test_execution_api_job_inspection.py::test_inspection_refuses_wrong_workspace_identity_and_keeps_consumer_trust_fresh
///
/// Python's `_saved` is a public save over the controlled source; the group fixture
/// `completed_saved_result` is the same saved capture through the real runtime.
#[test]
fn test_inspection_refuses_wrong_workspace_identity_and_keeps_consumer_trust_fresh() {
    use pietto_execution::execution::_saved_read::{new_consumer_identity, open_saved_read};
    let Some(saved) = forge::completed_saved_result("inspection-identity") else {
        return;
    };
    let wrong = {
        use pietto_execution::execution::_workspace::WorkspaceRef;
        use pietto_execution::py::Instance;
        Value::Object(Instance::WorkspaceRef(std::sync::Arc::new(WorkspaceRef {
            root: saved.workspace.root.clone(),
            identity: format!("ws-{}", "0".repeat(32)),
        })))
    };
    assert_eq!(refusal(inspect_job(&wrong, &s(&saved.job))).0, "PIE-R1009");
    let workspace = reference(&saved.workspace);
    let observed = inspect_job(&workspace, &s(&saved.job)).expect("inspect_job");
    let generation = &observed.generations[0];
    let checkpoint = generation.checkpoint.as_deref().expect("a checkpoint");
    let (_pin, producer, compatibility) = &saved.trust;
    let accepted = match compatibility.last().expect("a code identity") {
        pietto_project_base::_project::project_compiled_schema::Value::Str(text) => s(text),
        other => panic!("{other:?}"),
    };
    let trust = open_saved_read(
        &workspace,
        &s(&observed.job),
        &s(&generation.identity),
        &s(checkpoint),
        &s(&new_consumer_identity()),
        &op(),
        &op(),
        &s(&"0".repeat(64)),
        &s(producer),
        &accepted,
        &Value::Tuple(vec![int(1)]),
        &s("complete_capture"),
        &int(generation.frontier),
        &s("inspection-wrong-trust"),
        &s(&generation.route),
        &int(2),
        &int(60),
        &Value::None,
        forge::supported(),
    );
    assert_eq!(refusal(trust).0, "PIE-R1009");
    saved.workspace.close().expect("workspace.close");
}

/// tests/test_execution_api_job_inspection.py::test_public_save_then_inspect_recovers_lost_reply_and_never_controls_source
///
/// Python's `_saved` is a public save whose owner reads the controlled source; here the
/// example's `active_items` (no values, as Python's call) over the `forge-seam` controlled source
/// (two fetches: 2 rows, 1 row). Python forbids `store.write`, `store.claim_publisher` and
/// `runtime._owner` while inspecting; by ruling Q2 (a) the forge seam's forbidden `_owner` is
/// never reached and the job's revision, publisher epoch and runtime owners stay as saved.
/// `FrozenInstanceError` is the type's: observations are shared immutably (`Arc`).
#[test]
fn test_public_save_then_inspect_recovers_lost_reply_and_never_controls_source() {
    use pietto_execution::execution::_access::{PostgresAccess, PostgresDeploymentPremise};
    use pietto_execution::execution::_saved::save;
    use pietto_execution::execution::_workspace::{create_workspace, operation_result};
    use pietto_execution::py::Instance;
    use pietto_results::_project::project_arrow_result::Value as Row;
    use std::sync::Arc;
    let directory = forge::scratch("inspection-public-save");
    if !forge::qualified(&directory) {
        return;
    }
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let database = format!("l5fp_jobs2_inspection_{}", std::process::id());
    let row = |id: i64, label: &str| Row::Tuple(vec![Row::Int(id.into()), Row::Str(label.into())]);
    super::jobs::_project::forge_seam::control(
        &database,
        vec![vec![row(2, "b"), row(3, "c")], vec![row(4, "d")]],
    );
    let root = directory.join("workspace");
    let created = create_workspace(
        &s(root.to_str().expect("UTF-8")),
        &int(super::jobs::_project::project_job_workspace::MIN_BUDGET),
    )
    .expect("create_workspace");
    let workspace = Value::Object(Instance::WorkspaceRef(Arc::clone(&created)));
    let query = super::example_with("table", "active_items", "", str::to_owned);
    let access = Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
        host: s("127.0.0.1"),
        port: int(9),
        database: s(&database),
        user: s("u"),
        password: s("pw"),
        sslmode: s("disable"),
        ca_file: Value::None,
    })));
    let premise = Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
        PostgresDeploymentPremise {
            schemas: Value::Tuple(vec![s("fixture"), s("pg_catalog")]),
            verify: pietto_execution::py::Value::Str("trust".into()),
        },
    )));
    let operation = op();
    let reply = save(
        &workspace,
        &query,
        &operation,
        &s("postgres_rows"),
        &access,
        &premise,
        &super::limits(),
        &s("stable"),
        &Value::None,
        &Value::None,
        &Value::None,
        super::supported(),
    )
    .expect("save");
    assert_eq!(
        (
            reply.terminal.as_str(),
            reply.settlement.as_deref(),
            reply.cleanup.is_none()
        ),
        ("COMPLETED", Some("RELEASED"), true)
    );
    let (job, saved_generation) = (
        reply.job.clone().expect("job"),
        reply.generation.clone().expect("generation"),
    );
    let private = forge::open_workspace(&created.root, &created.identity).expect("open_workspace");
    let control = || {
        let record = super::jobs::_project::project_job_store::job_record(&private, &job)
            .expect("job_record");
        let owners: i64 = super::jobs::_project::project_job_workspace::read(&private, |c| {
            Ok(c.query_row("SELECT count(*) FROM runtime_owner", [], |r| r.get(0))?)
        })
        .expect("runtime_owner");
        (record.revision, record.publisher_epoch, owners)
    };
    let before = control();
    super::jobs::_project::forge_seam::forbid(&database);
    let recorded = operation_result(&workspace, &operation)
        .expect("operation_result")
        .expect("a recorded reply");
    assert_eq!(recorded.job, job);
    let observed = inspect_job(&workspace, &s(&recorded.job)).expect("inspect_job");
    let generation = &observed.generations[0];
    assert_eq!(
        (observed.job.as_str(), observed.generations.len()),
        (job.as_str(), 1)
    );
    assert_eq!(
        (
            generation.identity.as_str(),
            generation.route.as_str(),
            generation.isolation.as_str(),
            generation.frontier,
            &generation.committed[..],
            &generation.holes[..],
            generation.observed_end
        ),
        (
            saved_generation.as_str(),
            "postgres_rows",
            "stable",
            3,
            &[(0, 2), (2, 3)][..],
            &[][..],
            Some(3)
        )
    );
    assert!(generation.checkpoint.is_some() && generation.closings.len() == 1);
    assert_eq!(
        super::jobs::_project::forge_seam::forbidden_calls(&database),
        0,
        "inspection opened a source"
    );
    assert_eq!(control(), before, "inspection changed saved-job state");
    private.close().expect("close");
}

/// tests/test_execution_api_job_inspection.py::test_inspection_refuses_a_job_revision_change_instead_of_merging_reads
///
/// Python wraps `capture.checkpoint_snapshot` to cancel the job from another handle before the
/// first read; here the `forge-seam` one-shot hook `SNAPSHOT_HOOKS` does the same (ruling
/// Q2 (b)). `_unstarted`'s workspace is the group's unstarted saved generation. Rust errors
/// carry no exception chain (`__cause__`/`__context__`).
#[test]
fn test_inspection_refuses_a_job_revision_change_instead_of_merging_reads() {
    use super::jobs::_project::project_job_capture::SNAPSHOT_HOOKS;
    use super::jobs::_project::project_job_store as store;
    let Some(stored) = super::unstarted("inspection-revision") else {
        return;
    };
    let workspace = reference(&stored.workspace);
    let (root, identity, job) = (
        stored.workspace.root.clone(),
        stored.workspace.identity.clone(),
        stored.job.clone(),
    );
    stored.workspace.close().expect("close");
    let changed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = std::sync::Arc::clone(&changed);
    let (writer_root, writer_identity, writer_job) = (root.clone(), identity.clone(), job.clone());
    SNAPSHOT_HOOKS.lock().expect("hooks").push((
        root.clone(),
        Box::new(move |_job| {
            seen.store(true, std::sync::atomic::Ordering::SeqCst);
            let writer = forge::open_workspace(&writer_root, &writer_identity).expect("open");
            let publisher =
                store::claim_publisher(&writer, &writer_job, &forge::op()).expect("claim");
            store::cancel_job(&publisher, &forge::op()).expect("cancel_job");
            publisher.close().expect("publisher.close");
            writer.close().expect("writer.close");
        }),
    ));
    assert_eq!(
        refusal(inspect_job(&workspace, &s(&job))),
        ("PIE-R1009".to_owned(), "internal_job_revision".to_owned())
    );
    assert!(changed.load(std::sync::atomic::Ordering::SeqCst));
}
