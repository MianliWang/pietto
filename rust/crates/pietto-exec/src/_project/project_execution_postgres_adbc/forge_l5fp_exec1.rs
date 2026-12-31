//! L5 forge port of lane l5fp-exec1 that sets the ADBC owner's private deadline timer
//! (`tests/test_execution_api_postgres_adbc.py`, base tree `c32efdd`), compiled only under
//! `cargo test` (L5-FORGE-INDEX §3). The public handle's half (end, primary, PIE-R4001) is in
//! pietto-execution's `tests/forge_l5fp_exec1/test_execution_api_postgres_adbc.rs`.

use std::path::PathBuf;
use std::sync::{Arc, mpsc};

use pietto_drivers::postgres::errors::PgError;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;

use super::{PostgresADBCExecution, Timer};
use crate::_project::project_execution::{
    CompiledExecution, ExecutionFailure, ExecutionFailureBase, ExecutionLimits,
    PostgresADBCDeploymentPremise, PostgresAccess, Verify, prepare_execution,
};
use crate::_project::project_execution_postgres::OwnerError;
use crate::py::{
    EmissionArtifactOrCompiledEmissionArtifact as Artifact, PostgresAccessOrMySQLAccess as Access,
};

/// The corpus bag (`G_scan_row_domains/view_rows`), Python's `python_query`.
fn bag() -> Artifact {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus/project/G_scan_row_domains/view_rows/postgres");
    let Ok(context) = _prepare_emission_context(&dir, &"contract.json".into()) else {
        panic!("no emission context")
    };
    let owner = (context.owners.iter())
        .find(|o| o.identity.declared_name == "result")
        .expect("a result owner");
    let Outcome::EmissionOutcome(outcome) = _emit_owner(
        &context,
        owner,
        "postgres",
        ProjectSQLLiteralPolicy::PreserveLiterals,
        false,
    ) else {
        panic!("not an emission outcome")
    };
    Artifact::EmissionArtifact(outcome.artifact.clone().expect("verified"))
}

/// tests/test_execution_api_postgres_adbc.py::test_adbc_cleanup_timeout_is_publicly_terminal_until_explicit_retry
///
/// The owner half: an unopened ADBC owner (`execute(query, route="postgres_adbc", access=ACCESS,
/// premise=PREMISE)`) given a deadline timer that outlives `_finish`'s 12 s join, an open
/// transaction and a primary failure. The first close retires delivery without closing:
/// cleanup `FAILED_REMOTE_UNOBSERVED` (the handle's end), transaction UNKNOWN, the primary kept,
/// `EXECUTION_RETIRED` at the checkpoint; once the timer ends, the explicit retry closes and
/// keeps both. Python's `_owned_connection`/`_owned_database` close order needs the driver's
/// handles (`PIETTO_ADBC_LIBRARY`); `_finish` closes the connection, then the database.
#[test]
fn test_adbc_cleanup_timeout_is_publicly_terminal_until_explicit_retry() {
    let mut owner = unopened();
    // `is_alive=lambda: live[0]`: the thread ends only when `release` is dropped.
    let (release, held) = mpsc::channel::<()>();
    let (stop, _) = mpsc::channel::<()>();
    owner._timer = Some(Timer {
        stop: Some(stop),
        handle: std::thread::spawn(move || {
            let _ = held.recv();
        }),
        ended: None,
    });
    owner.set_transaction("OPEN");
    let original = ExecutionFailure::ExecutionFailureBase(Arc::new(ExecutionFailureBase {
        phase: "original_failure".to_owned(),
        kind: "ValueError".to_owned(),
        sqlstate: None,
        detail: None,
    }));
    owner._primary = Some(original.clone());

    owner.close();
    assert!(!owner.closed() && owner.control.lock().retired);
    let outcome = owner.outcome();
    assert_eq!(outcome.cleanup, "FAILED_REMOTE_UNOBSERVED");
    assert_eq!(outcome.transaction, "UNKNOWN");
    assert_eq!(outcome.primary, Some(original.clone()));
    assert!(!owner.control_joined());
    match owner._checkpoint() {
        Err(OwnerError::Raised(r)) => assert_eq!(
            (r.class, r.message.as_str()),
            ("ExecutionError", "EXECUTION_RETIRED")
        ),
        other => panic!("{:?}", other.is_ok()),
    }

    drop(release);
    let waited = std::time::Instant::now();
    while !owner.control_joined() && waited.elapsed() < std::time::Duration::from_secs(5) {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    owner.close();
    assert!(owner.closed());
    let outcome = owner.outcome();
    assert_eq!(outcome.transaction, "UNKNOWN");
    assert_eq!(outcome.primary, Some(original));
}

/// A cancel that still waits in the driver holds the end of the attempt back as the timer does,
/// whose thread has ended here: no statement of that end meets it.
#[test]
fn a_cancel_that_waits_holds_the_end_of_the_attempt_back() {
    let mut owner = unopened();
    let (stop, _) = mpsc::channel::<()>();
    owner._timer = Some(Timer {
        stop: Some(stop),
        handle: std::thread::spawn(|| ()),
        ended: None,
    });
    owner.control.lock().sending = true;
    owner.close();
    assert!(!owner.closed());
    assert_eq!(owner.outcome().cleanup, "FAILED_REMOTE_UNOBSERVED");
    owner.control.lock().sending = false;
    owner.close();
    assert!(owner.closed());
}

/// The owner of `execute(query, route="postgres_adbc", access=ACCESS, premise=PREMISE)`, unopened.
fn unopened() -> PostgresADBCExecution {
    let access = Arc::new(PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port: 9,
        database: "db".to_owned(),
        user: "reader".to_owned(),
        password: "not-a-live-secret".to_owned(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    });
    let artifact = bag();
    let premise = Arc::new(PostgresADBCDeploymentPremise {
        access: access.clone(),
        sources: artifact.fields().sources().to_vec(),
        schemas: vec!["public".to_owned(), "pg_catalog".to_owned()],
        route: "postgres_adbc".to_owned(),
        basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
        verify: Verify::Trust,
    });
    let request = prepare_execution(
        &artifact,
        Access::PostgresAccess(access),
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        None,
        None,
        None,
        "postgres_adbc",
        Some(premise),
        None,
    )
    .expect("a request");
    PostgresADBCExecution::new(CompiledExecution::Plain(request)).expect("owner")
}

/// As on `postgres_rows`: a server's 57014 is the deadline's when the attempt's time is up.
#[test]
fn a_statement_that_the_time_left_ended_ended_at_the_deadline() {
    use crate::_project::project_public_execution::AttemptOwner;
    for (past, expected) in [
        (true, (true, Some("DEADLINE"))),
        (false, (false, Some("FAILED"))),
    ] {
        let mut owner = unopened();
        let taken = owner.request.limits.seconds + if past { 1.0 } else { -5.0 };
        owner._started =
            std::time::Instant::now().checked_sub(std::time::Duration::from_secs_f64(taken));
        assert!(owner._started.is_some());
        let error = OwnerError::Driver(PgError {
            class: "OperationalError",
            sqlstate: Some("57014".to_owned()),
            message: "canceling statement due to statement timeout".to_owned(),
        });
        owner._failed(&error, "query");
        let (deadline, _, terminal) = owner.attempt_state();
        assert_eq!((deadline, terminal), expected);
    }
}
