//! `tests/test_execution_recovery.py` (base `c32efdd`): a recoverable unit whose owner cleanup
//! fails keeps its runtime in a `PendingClose`, which retries once on an explicit close.
//!
//! Python replaces `open_runtime` with a fake runtime whose `wait` reports
//! `WAITING_FOR_CLEANUP` until resumed. Here the runtime is real and the owner is
//! `test_jobs_runtime`'s planned owner (`rt::OWNER`, ruling Q2 (b)) whose first `close()`
//! fails, as an owner whose remote cleanup is unobserved: the runtime itself parks the unit in
//! `WAITING_FOR_CLEANUP` until a resume retries the close. Python's counts of `resume` and
//! `close` calls are the owner's `close()` calls (one per resume) and the `PendingClose`'s
//! runtime slot (cleared only by a runtime close).

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;

use super::forge;
use super::test_jobs_runtime::{
    Cleanup, Gate, Item, Plan, X, cleanup, database, plan, policy, raises, rows, runtime, setup,
    told, unit, wait_for,
};
use crate::_project::project_job_capture as c;
use crate::_project::project_job_extraction as x;
use crate::_project::project_job_runtime as rt;
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace as w;
use crate::_project::project_public_jobs as pj;
use pietto_exec::_project::project_execution as ex;

/// The planned access of `generation`'s units (`probe.source()`'s).
fn access(generation: &str) -> Access {
    Access::PostgresAccess(Arc::new(ex::PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port: 9,
        database: database(generation),
        user: "pietto_query".to_owned(),
        password: "pw".to_owned(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    }))
}

/// `s12.synthetic_frame(rows, contract=bytes.fromhex(contract))`.
fn frame(rows: i64, contract: &str) -> Vec<u8> {
    forge::synthetic_frame(rows, 64, &forge::unhex(contract))
}

/// `ExecutionLimits(seconds=60)`.
fn limits() -> ex::ExecutionLimits {
    ex::ExecutionLimits {
        seconds: 60.0,
        ..ex::ExecutionLimits::default()
    }
}

/// The pending close's state, its runtime slot and the owner's close calls, after both
/// `pending.close()` calls.
fn closes_twice(pending: &pj::PendingClose, closes: &std::sync::atomic::AtomicUsize) {
    let first = pending.close().expect("pending.close");
    assert!(first.is_some_and(|state| state.terminal.is_some()));
    assert!(pending.close().expect("pending.close again").is_none());
    // One resume (the owner's one retried close) and one runtime close (the slot is clear).
    assert_eq!(closes.load(Ordering::SeqCst), 2);
    assert!(pending.runtime.lock().expect("slot").is_none());
}

/// A refined job, its values and its store: the first attempt began an extraction and its
/// process ended (`probe.takeover`), so its generation has no checkpoint.
fn begun_extraction(tag: &str) -> (forge::Built, Vec<PyValue>, forge::Store) {
    let root = forge::scratch(tag);
    let (built, values) = forge::refined_template();
    let stored = forge::store(
        &root.join("workspace"),
        &built.template,
        &values,
        w::FORMAT_V8,
    );
    let attempt = s::open_attempt(
        &stored.publisher,
        &stored.generation,
        &stored.binding,
        &forge::op(),
    )
    .expect("open_attempt");
    let owner = forge::as_owner(&forge::pg_owner(&stored.binding, 2));
    // `probe.synthetic()` in this thread only: the never-opened owner begins the extraction.
    crate::_project::forge_seam::SYNTHETIC.set(Some(frame));
    let session: Result<c::CaptureSession, _> =
        x::begin_extraction(&stored.publisher, &Arc::new(attempt), &owner, &forge::op());
    crate::_project::forge_seam::SYNTHETIC.set(None);
    drop(session.expect("begin_extraction"));
    stored.publisher.close().expect("publisher.close");
    // `probe.takeover`: the first attempt's process ended; a new holder interrupts it.
    let publisher =
        s::claim_publisher(&stored.workspace, &stored.job, &forge::op()).expect("claim");
    for item in (s::job_record(&stored.workspace, &stored.job).expect("job_record")).attempts {
        if item.terminal.is_none() {
            s::interrupt_attempt(&publisher, &item.identity, &forge::op()).expect("interrupt");
        }
    }
    publisher.close().expect("publisher.close");
    (built, values, stored)
}

/// tests/test_execution_recovery.py::test_recoverable_pending_close_reuses_the_s08_single_retry
///
/// Both parametrized functions: `capture_recoverable` over the fixture's small template (the
/// owner is built, then its extraction start refuses: the owner still closes) and
/// `recover_recoverable` over a refined job whose first attempt began an extraction before its
/// process ended (`probe.takeover`).
#[test]
fn test_recoverable_pending_close_reuses_the_s08_single_retry() {
    let Some(fixture) = setup("recovery-pending-capture") else {
        return;
    };
    let store = &fixture.store;
    let planned = plan(&store.generation, vec![rows(1)]);
    cleanup(&planned, vec![Cleanup::Fail]);
    let (state, pending) = pj::capture_recoverable(
        &store.workspace.root,
        &store.workspace.identity,
        &store.job,
        &store.generation,
        Some(Arc::clone(&forge::small().template)),
        "postgres_rows",
        access(&store.generation),
        vec!["public".to_owned(), "pg_catalog".to_owned()],
        pietto_exec::_project::project_execution::Verify::Trust,
        limits(),
        "stable",
        vec![PyValue::Int(1.into())],
        None,
        None,
        None,
        forge::supported().clone(),
        None,
        None,
    )
    .expect("capture_recoverable");
    assert_eq!(state.activity.as_deref(), Some("WAITING_FOR_CLEANUP"));
    closes_twice(&pending.expect("a pending close"), &planned.closes);

    // recover_recoverable: a refined job with a begun extraction and no checkpoint.
    let (built, values, stored) = begun_extraction("recovery-pending-recover");
    let planned = plan(&stored.generation, vec![rows(1)]);
    cleanup(&planned, vec![Cleanup::Fail]);
    let trust = rt::Trust {
        pin: built.built.pin.clone(),
        producer: built.built.producer.clone(),
        compatibility: built.built.compatibility.clone(),
        supported: forge::supported().clone(),
    };
    let (state, pending) = pj::recover_recoverable(
        &stored.workspace.root,
        &stored.workspace.identity,
        &stored.job,
        &stored.generation,
        None,
        Some(Arc::clone(&built.template)),
        "postgres_rows",
        access(&stored.generation),
        vec!["public".to_owned(), "pg_catalog".to_owned()],
        pietto_exec::_project::project_execution::Verify::Trust,
        limits(),
        "stable",
        values,
        None,
        Some(trust),
        "recovery",
        60,
        None,
        None,
        Some(forge::op()),
        forge::supported().clone(),
        None,
    )
    .expect("recover_recoverable");
    assert_eq!(state.activity.as_deref(), Some("WAITING_FOR_CLEANUP"));
    closes_twice(&pending.expect("a pending close"), &planned.closes);
    stored.workspace.close().expect("close");
}

/// The pending close of a capture whose owner closes as `steps` say, the first one failing.
fn waiting(fixture: &X, steps: Vec<Cleanup>) -> (Arc<Plan>, pj::PendingClose) {
    let planned = plan(&fixture.store.generation, vec![rows(1)]);
    cleanup(&planned, steps);
    let opened = runtime(fixture, policy());
    let handle = opened.submit(unit(fixture, "CAPTURE")).expect("submit");
    assert!(wait_for(
        || {
            (opened.wait(&handle, 0.0).expect("wait").activity.as_deref())
                == Some("WAITING_FOR_CLEANUP")
        },
        60.0
    ));
    let pending = pj::PendingClose::new(opened, &handle);
    (planned, pending)
}

/// tests/test_execution_recovery.py::test_pending_close_refuses_an_unresolved_single_retry
///
/// The retried close blocks past the pending close's bound (one second here):
/// RUNTIME_CLOSE_UNJOINED after one resume, and the runtime stays open (no runtime close).
/// Released, the same pending close then completes.
#[test]
fn test_pending_close_refuses_an_unresolved_single_retry() {
    let Some(fixture) = setup("recovery-pending-unresolved") else {
        return;
    };
    let gate = Arc::new(Gate::default());
    let (planned, pending) = waiting(
        &fixture,
        vec![Cleanup::Fail, Cleanup::Block(Arc::clone(&gate))],
    );
    raises(pending._close(1.0), "RUNTIME_CLOSE_UNJOINED");
    assert!(gate.entered());
    assert_eq!(planned.closes.load(Ordering::SeqCst), 2, "one resume");
    assert!(
        pending.runtime.lock().expect("slot").is_some(),
        "no runtime close"
    );
    gate.release();
    let state = pending.close().expect("the released retry");
    assert!(state.is_some_and(|state| state.terminal.is_some()));
}

/// A retried close that takes longer than a second, as on a loaded host, is waited for.
#[test]
fn test_pending_close_waits_for_a_slow_retry() {
    let Some(fixture) = setup("recovery-pending-slow") else {
        return;
    };
    let gate = Arc::new(Gate::default());
    let (planned, pending) = waiting(
        &fixture,
        vec![Cleanup::Fail, Cleanup::Block(Arc::clone(&gate))],
    );
    std::thread::scope(|scope| {
        scope.spawn(|| {
            assert!(gate.entered());
            std::thread::sleep(Duration::from_millis(1500));
            gate.release();
        });
        closes_twice(&pending, &planned.closes);
    });
}

/// A retried close that fails again is refused without waiting out the bound; the runtime
/// stays open for the next explicit close.
#[test]
fn test_pending_close_refuses_a_failed_retry_at_once() {
    let Some(fixture) = setup("recovery-pending-failed") else {
        return;
    };
    let (planned, pending) = waiting(&fixture, vec![Cleanup::Fail, Cleanup::Fail]);
    let started = Instant::now();
    raises(pending._close(600.0), "RUNTIME_CLOSE_UNJOINED");
    assert!(started.elapsed() < Duration::from_secs(300));
    assert_eq!(planned.closes.load(Ordering::SeqCst), 2, "one resume");
    let state = pending.close().expect("the second retry");
    assert!(state.is_some_and(|state| state.terminal.is_some()));
    assert_eq!(planned.closes.load(Ordering::SeqCst), 3);
}

/// A recovery that fails before its continuation begins ends its attempt all the same: the
/// workspace holds no operation of the caller's then, so its reason is recorded without one.
/// Once the continuation has begun, the reason is recorded for that operation.
#[test]
fn a_failed_recoverys_reason_is_recorded_for_the_operation_that_began() {
    if !forge::qualified(&forge::scratch("recovery-reason")) {
        return;
    }
    let _ = ex::PIN_CHECK.set(|_, _, _| Ok(()));
    for began in [false, true] {
        let (built, values, stored) = begun_extraction(&format!("recovery-reason-{began}"));
        plan(&stored.generation, vec![Item::Fail]);
        if began {
            // Without the synthetic steps in its thread, a planned owner begins no continuation.
            w::fault::install("commit", &stored.workspace.root, |_| {
                crate::_project::forge_seam::SYNTHETIC.set(Some(frame));
                None
            });
        }
        let operation = forge::op();
        let (state, pending) = pj::recover_recoverable(
            &stored.workspace.root,
            &stored.workspace.identity,
            &stored.job,
            &stored.generation,
            None,
            Some(Arc::clone(&built.template)),
            "postgres_rows",
            access(&stored.generation),
            vec!["public".to_owned(), "pg_catalog".to_owned()],
            pietto_exec::_project::project_execution::Verify::Trust,
            limits(),
            "stable",
            values,
            None,
            Some(rt::Trust {
                pin: built.built.pin.clone(),
                producer: built.built.producer.clone(),
                compatibility: built.built.compatibility.clone(),
                supported: forge::supported().clone(),
            }),
            "recovery",
            60,
            None,
            None,
            Some(operation.clone()),
            forge::supported().clone(),
            Some(told),
        )
        .expect("recover_recoverable");
        assert!(pending.is_none());
        assert_eq!(state.terminal.as_deref(), Some("FAILED"), "{state:?}");
        let reason = state.reason.expect("a reason");
        let word = if began {
            "SIMULATED_NATIVE_FAILURE"
        } else {
            "EXTRACTION_OWNER_STATE"
        };
        assert!(reason.contains(word), "{reason}");
        let rows: Vec<(Option<String>, String)> = w::read(&stored.workspace, |c| {
            let mut statement = c.prepare("SELECT operation, failure FROM attempt_failure")?;
            let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .expect("attempt_failure");
        assert_eq!(rows, [(began.then(|| operation.clone()), reason.clone())]);
        assert_eq!(
            s::recorded_failure(&stored.workspace, &operation).expect("recorded_failure"),
            began.then_some(reason)
        );
        w::fault::clear(&stored.workspace.root);
        stored.workspace.close().expect("close");
    }
}
