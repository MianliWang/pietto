//! `tests/test_execution_public_journey.py`: the S18 public journey's trust and preflight
//! refusals (`_pietto_execution_public_journey_check`) over the public execution API.

use std::sync::Arc;

use pietto_execution::execution::_access::{
    ExecutionLimits, PostgresAccess, PostgresDeploymentPremise,
};
use pietto_execution::execution::_errors::RequestRejected;
use pietto_execution::execution::_inspection::inspect_job;
use pietto_execution::execution::_publication::publish_saved_generation;
use pietto_execution::execution::_query::{compile_query, export_bundle, load_bundle};
use pietto_execution::execution::_saved::save;
use pietto_execution::execution::_saved_read::{new_consumer_identity, open_saved_read};
use pietto_execution::execution::_verified_export::verified_export;
use pietto_execution::execution::_workspace::{create_workspace, open_workspace};
use pietto_execution::py::{Instance, Value};
use pietto_jobs::_project::forge_seam;

use super::{case_reference, close, compiled, forge, int, op, s, supported, values};

/// `journey.Generation`: the explicit durable names later public calls need.
struct Generation {
    job: String,
    identity: String,
    checkpoint: String,
    extent: i64,
    closings: Vec<String>,
}

/// `journey.generation(execution, workspace, reply)` (`complete=True`).
fn generation(workspace: &Value, job: &str, identity: &str) -> Generation {
    let observed = inspect_job(workspace, &s(job)).expect("inspect_job");
    let matches: Vec<_> = (observed.generations.iter())
        .filter(|item| item.identity == identity)
        .collect();
    assert_eq!(matches.len(), 1, "UnavailableJourney: GENERATION_IDENTITY");
    let item = matches[0];
    assert!(
        item.frontier > 0 && item.holes.is_empty() && item.observed_end == Some(item.frontier),
        "UnavailableJourney: GENERATION_NOT_COMPLETE"
    );
    Generation {
        job: job.to_owned(),
        identity: item.identity.clone(),
        checkpoint: (item.checkpoint.clone()).expect("UnavailableJourney: GENERATION_NOT_COMPLETE"),
        extent: item.frontier,
        closings: item.closings.clone(),
    }
}

/// `journey._refused(call, detail)`: the call raises, with `detail` when one is named.
#[track_caller]
fn refused<T>(result: Result<T, RequestRejected>, detail: Option<&str>) {
    match result {
        Ok(_) => panic!("UnavailableJourney: {}", detail.unwrap_or("PUBLIC_REFUSAL")),
        Err(refused) => {
            if let Some(detail) = detail {
                assert_eq!(refused.failure.detail.as_deref(), Some(detail));
            }
        }
    }
}

/// tests/test_execution_public_journey.py::test_journey_trust_refusals_preserve_the_saved_public_revision
///
/// `python_route(monkeypatch)` picks Python's route (Rust has one); the fixture's controlled
/// source is the `forge-seam` one (`forge::completed_saved_result`).
#[test]
fn test_journey_trust_refusals_preserve_the_saved_public_revision() {
    let Some(case) = forge::completed_saved_result("journey-trust") else {
        eprintln!("qualified local storage is unavailable");
        return;
    };
    let reference = case_reference(&case);
    let captured = generation(&reference, &case.job, &case.generation);
    assert_eq!(captured.closings.len(), 1);
    let (pin, producer, compatibility) = &case.trust;
    let (pin, producer) = (s(pin), s(producer));
    let accepted = compiled(compatibility.last().expect("compatibility"));
    let (route, batch_rows, seconds, user) = (s("postgres_rows"), int(2), int(60), values(&case));
    let revision = || (inspect_job(&reference, &s(&case.job)).expect("inspect_job")).revision;
    let before = revision();
    // `journey._trust_refusals(execution, inputs, captured, captured.closings[0])`.
    let zeros = s(&"0".repeat(64));
    let (job, identity) = (s(&captured.job), s(&captured.identity));
    let checkpoint = s(&captured.checkpoint);
    let (scope, extent) = (s("complete_capture"), int(captured.extent));
    let purpose = s("s18-trust-refusal");
    refused(
        open_saved_read(
            &reference,
            &job,
            &identity,
            &checkpoint,
            &s(&new_consumer_identity()),
            &op(),
            &op(),
            &pin,
            &zeros,
            &accepted,
            &user,
            &scope,
            &extent,
            &purpose,
            &route,
            &batch_rows,
            &seconds,
            &Value::None,
            supported(),
        ),
        None,
    );
    refused(
        verified_export(
            &reference,
            &job,
            &identity,
            &checkpoint,
            &scope,
            &extent,
            &purpose,
            &route,
            &user,
            &pin,
            &producer,
            &zeros,
            &seconds,
            &batch_rows,
            &Value::None,
            supported(),
        ),
        None,
    );
    // `explicit_closing(captured, closing)`.
    let closing = &captured.closings[0];
    assert!(
        captured.closings.contains(closing),
        "UnavailableJourney: GENERATION_CLOSING"
    );
    refused(
        publish_saved_generation(
            &reference,
            &job,
            &identity,
            &checkpoint,
            &s(closing),
            &purpose,
            &route,
            &s("stable"),
            &user,
            &pin,
            &zeros,
            &accepted,
            &seconds,
            &op(),
            &Value::None,
            supported(),
        ),
        None,
    );
    assert_eq!(revision(), before);
    close(case);
}

/// tests/test_execution_public_journey.py::test_public_journey_refuses_route_bundle_identity_and_premise_before_source
///
/// Python patches `runtime._owner` to raise. Here the `forge-seam` hook forbids the access's
/// database and counts the calls that reach `_owner`: none for the four refusals, then one for
/// the same request with its own route and premise (the stage is observable; INDEX Q2).
#[test]
fn test_public_journey_refuses_route_bundle_identity_and_premise_before_source() {
    let directory = forge::scratch("journey-preflight");
    if !forge::qualified(&directory) {
        eprintln!("qualified local storage is unavailable");
        return;
    }
    // Python's run had every pinned extra installed: the shell's answer is "met".
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let root = directory.join("workspace");
    let created = create_workspace(&s(root.to_str().expect("UTF-8")), &int(8 * 1024 * 1024))
        .expect("create_workspace");
    let workspace = Value::Object(Instance::WorkspaceRef(Arc::clone(&created)));
    // `api.write_example(tmp_path / "project")`: the documented example's project files.
    let project = directory.join("project").join("demo-exec");
    std::fs::create_dir_all(&project).expect("mkdir");
    let example = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/postgres-project"
    );
    for name in ["pietto.toml", "main.pietto", "contract.json"] {
        std::fs::copy(format!("{example}/{name}"), project.join(name)).expect("copy");
    }
    // `journey.compile_inputs(...)`.
    let query = compile_query(
        &s(project.to_str().expect("UTF-8")),
        &s("main.pietto"),
        &s("table"),
        &s("active_items"),
        &s("postgres"),
        &s("contract.json"),
        &s("bind-safe"),
        supported(),
    )
    .unwrap_or_else(|_| panic!("the example compiles"));
    let query = Value::Object(Instance::CompiledQuery(query));
    // `type(inputs.accepted_compatibility) is str`: `QueryBundle.compatibility` is a `String`.
    let bundle = export_bundle(&query).expect("export_bundle");
    let access = Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
        host: s("127.0.0.1"),
        port: int(9),
        database: s("db"),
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
    let limits = Value::Object(Instance::ExecutionLimits(Arc::new(ExecutionLimits {
        batch_rows: int(2),
        seconds: int(60),
        ..ExecutionLimits::default()
    })));
    let user = Value::Tuple(vec![int(1)]);
    let saved = |route: &str, premise: &Value| {
        save(
            &workspace,
            &query,
            &op(),
            &s(route),
            &access,
            premise,
            &limits,
            &s("stable"),
            &user,
            &Value::None,
            &Value::None,
            supported(),
        )
    };
    forge_seam::forbid("db");
    // `journey.preflight_refusals(execution, inputs)`.
    refused(
        saved("mysql_rows", &premise),
        Some("route_dialect_mismatch"),
    );
    refused(
        load_bundle(
            &Value::Bytes(bundle.payload.clone()),
            &s(&"0".repeat(64)),
            &s(&bundle.producer),
            &s(&bundle.compatibility),
            supported(),
        ),
        Some("bundle_pin_mismatch"),
    );
    refused(
        open_workspace(&s(&created.root), &s(&format!("ws-{}", "0".repeat(32)))),
        Some("internal_workspace_identity"),
    );
    refused(
        saved("postgres_rows", &Value::None),
        Some("premise_missing"),
    );
    assert_eq!(forge_seam::forbidden_calls("db"), 0);
    let _ = saved("postgres_rows", &premise);
    assert_eq!(
        forge_seam::forbidden_calls("db"),
        1,
        "the stage is observable"
    );
}

/// Fixture self-check (not a port): `forge::verify_store` replays a v7 history with a runtime
/// capture, a saved read acknowledged to its end, a released consumer and a publication, and
/// counts every row it checked.
#[test]
fn forge_store_verifies_saved_reads_and_publication() {
    use pietto_execution::execution::_saved_read::release_saved_read;
    use pietto_execution::py::SavedBatchOrSavedReadEnd as Item;
    let Some(case) = forge::completed_saved_result("verify-v7") else {
        return;
    };
    let counts = forge::verify_store(&case.workspace).expect("verify_store");
    let pick = |counts: &std::collections::BTreeMap<&str, i64>, names: &[&str]| {
        names.iter().map(|n| counts[n]).collect::<Vec<_>>()
    };
    assert_eq!(
        pick(
            &counts,
            &[
                "captures",
                "chunks",
                "claims",
                "admissions",
                "consumers",
                "publications"
            ]
        ),
        [1, 2, 2, 1, 0, 0]
    );
    let reference = case_reference(&case);
    let captured = generation(&reference, &case.job, &case.generation);
    let (pin, producer, compatibility) = &case.trust;
    let (pin, producer) = (s(pin), s(producer));
    let accepted = compiled(compatibility.last().expect("compatibility"));
    let (job, identity) = (s(&captured.job), s(&captured.identity));
    let checkpoint = s(&captured.checkpoint);
    let (route, user, purpose) = (s("postgres_rows"), values(&case), s("verify"));
    let (scope, extent) = (s("complete_capture"), int(captured.extent));
    let consumer = s(&new_consumer_identity());
    let read = open_saved_read(
        &reference,
        &job,
        &identity,
        &checkpoint,
        &consumer,
        &op(),
        &op(),
        &pin,
        &producer,
        &accepted,
        &user,
        &scope,
        &extent,
        &purpose,
        &route,
        &int(2),
        &int(60),
        &Value::None,
        supported(),
    )
    .expect("open_saved_read");
    while let Item::SavedBatch(batch) = read.next(&int(2), &op()).expect("next") {
        read.ack(Some(&batch), &op()).expect("ack");
    }
    read.close().expect("close");
    release_saved_read(
        &reference,
        &job,
        &identity,
        &checkpoint,
        &consumer,
        &op(),
        &pin,
        &producer,
        &accepted,
        &user,
        &scope,
        &extent,
        &purpose,
        &route,
        &int(2),
        &int(60),
        &Value::None,
        supported(),
    )
    .expect("release_saved_read");
    publish_saved_generation(
        &reference,
        &job,
        &identity,
        &checkpoint,
        &s(&captured.closings[0]),
        &purpose,
        &route,
        &s("stable"),
        &user,
        &pin,
        &producer,
        &accepted,
        &int(60),
        &op(),
        &Value::None,
        supported(),
    )
    .expect("publish_saved_generation");
    let counts = forge::verify_store(&case.workspace).expect("verify_store");
    assert_eq!(
        pick(
            &counts,
            &[
                "consumers",
                "sessions",
                "issuances",
                "acknowledgements",
                "releases",
                "closing_observations",
                "publications",
            ]
        ),
        [1, 1, 2, 2, 1, 1, 1]
    );
    close(case);
}
