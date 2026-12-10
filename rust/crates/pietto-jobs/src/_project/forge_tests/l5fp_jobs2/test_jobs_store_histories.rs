//! `tests/test_jobs_store_histories.py` (base `c32efdd`): real process histories of the S11
//! store (contention, SIGKILL around COMMIT, inherited locks). Children are this unit-test
//! binary run again (`forge_tests::children`); the cuts are the crate's test-only commit cut
//! points (K5 before, K6 after the real COMMIT; ruling Q2(b)).

use std::sync::Arc;

use pietto_exec::_project::project_execution_template::ExecutionTemplate;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;

use super::super::children::{self, Config};
use super::forge::{self, raises_store, verify_store};
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace as w;

/// `prepared(tmp_path, template, jobs)`: a new workspace with `jobs` registered jobs.
fn prepared(
    dir: &std::path::Path,
    template: &Arc<ExecutionTemplate>,
    jobs: usize,
) -> (Arc<w::Workspace>, Vec<String>) {
    let ws = forge::create_workspace(&dir.join("workspace"), w::DEFAULT_BUDGET, w::FORMAT)
        .expect("create_workspace");
    let identities = (0..jobs)
        .map(|_| {
            forge::text(
                &s::register_job(&ws, template, &forge::op()).unwrap(),
                "job",
            )
        })
        .collect();
    (ws, identities)
}

fn hold() -> ! {
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

/// `CLAIM_AND_HOLD`.
pub(crate) fn claim_and_hold(config: &Config) {
    let workspace = forge::open_workspace(&config["root"], &config["identity"]).expect("open");
    let publisher = s::claim_publisher(&workspace, &config["job"], &forge::op()).expect("claim");
    children::barrier(&format!("claimed {}", publisher.epoch));
    hold()
}

/// tests/test_jobs_store_histories.py::test_two_processes_contend_and_an_independent_job_progresses
#[test]
fn test_two_processes_contend_and_an_independent_job_progresses() {
    let dir = forge::scratch("store-contend");
    let template = forge::small().live();
    let (ws, jobs) = prepared(&dir, &template, 2);
    let (job, independent) = (&jobs[0], &jobs[1]);
    let holder = children::child(
        "store_claim_hold",
        &[("root", &ws.root), ("identity", &ws.identity), ("job", job)],
        &dir,
    );
    children::until(&holder, "claimed 1");
    let busy = forge::op();
    raises_store(s::claim_publisher(&ws, job, &busy), "PUBLISHER_BUSY");
    assert!(
        s::query_operation(&ws, &busy, None, None)
            .unwrap()
            .is_none()
    );
    let other = s::claim_publisher(&ws, independent, &forge::op()).unwrap();
    let binding = forge::bind(
        &template,
        &vec![PyValue::Int(5.into()); template.slots.len()],
    );
    assert_eq!(
        s::register_binding(&other, &binding, &forge::op())
            .unwrap()
            .observation,
        "COMMITTED_THIS_CALL"
    );
    other.close().unwrap();
    assert_eq!(children::kill(holder), Some(9));
    let again = s::claim_publisher(&ws, job, &forge::op()).unwrap();
    assert_eq!(again.epoch, 2);
    again.close().unwrap();
    // Two job registrations, the killed holder's claim, the independent claim and binding,
    // then the parent's explicit higher-epoch claim.
    assert_eq!(verify_store(&ws).unwrap()["operations"], 6);
    ws.close().unwrap();
}

/// `CUT`: the child's cancel or claim stops before or after the real COMMIT.
pub(crate) fn cut_child(config: &Config) {
    let workspace = forge::open_workspace(&config["root"], &config["identity"]).expect("open");
    let publisher = (config["kind"] == "cancel")
        .then(|| s::claim_publisher(&workspace, &config["job"], &forge::op()).expect("claim"));
    let point = if config["cut"] == "after" {
        "K6_committed_before_reply"
    } else {
        "K5_inserted_before_commit"
    };
    *w::cut::ARMED.lock().expect("cut") = Some(point.to_owned());
    match publisher {
        Some(publisher) => {
            s::cancel_job(&publisher, &config["operation"]).expect("cancel_job");
        }
        None => {
            s::claim_publisher(&workspace, &config["job"], &config["operation"]).expect("claim");
        }
    }
    children::barrier("response");
    hold()
}

/// tests/test_jobs_store_histories.py::test_kill_around_commit_has_zero_or_one_queryable_effect
#[test]
fn test_kill_around_commit_has_zero_or_one_queryable_effect() {
    let template = forge::small().live();
    for kind in ["cancel", "claim"] {
        for cut in ["before", "after"] {
            let dir = forge::scratch("store-cut");
            let (ws, jobs) = prepared(&dir, &template, 1);
            let job = &jobs[0];
            let operation = forge::op();
            let (root, identity) = (ws.root.clone(), ws.identity.clone());
            let worker = children::child(
                "store_cut",
                &[
                    ("root", &root),
                    ("identity", &identity),
                    ("job", job),
                    ("operation", &operation),
                    ("kind", kind),
                    ("cut", cut),
                ],
                &dir,
            );
            children::until(&worker, "cut");
            assert_eq!(children::kill(worker), Some(9));
            ws.close().unwrap();
            let fresh = forge::open_workspace(&root, &identity).unwrap();
            let queried = s::query_operation(&fresh, &operation, None, None).unwrap();
            let record = s::job_record(&fresh, job).unwrap();
            let state = (record.state.as_str(), record.publisher_epoch);
            if cut == "before" {
                assert!(queried.is_none(), "{kind} {cut}");
                assert_eq!(state, ("ACTIVE", i64::from(kind == "cancel")));
            } else {
                // Exactly one committed effect is observable by a fresh query; the killed
                // caller's own response stays UNOBSERVED.
                assert_eq!(queried.expect("queried").observation, "QUERIED");
                let count = (record.operations.iter())
                    .filter(|o| o.operation == operation)
                    .count();
                assert_eq!(count, 1);
                let expected = if kind == "cancel" {
                    "CANCELLED"
                } else {
                    "ACTIVE"
                };
                assert_eq!(state, (expected, 1));
            }
            verify_store(&fresh).unwrap();
            // The killed holder's lock was released by the kernel; the next owner explicitly
            // claims a higher epoch. Reissuing O under another publisher is another request.
            let publisher = s::claim_publisher(&fresh, job, &forge::op()).unwrap();
            assert_eq!(publisher.epoch, record.publisher_epoch + 1);
            if kind == "cancel" && cut == "after" {
                raises_store(s::cancel_job(&publisher, &operation), "OPERATION_CONFLICT");
            } else if kind == "cancel" {
                assert_eq!(
                    s::cancel_job(&publisher, &operation).unwrap().observation,
                    "COMMITTED_THIS_CALL"
                );
            }
            publisher.close().unwrap();
            verify_store(&fresh).unwrap();
            fresh.close().unwrap();
        }
    }
}

/// tests/test_jobs_store_histories.py::test_forked_handles_reject_and_inherited_lock_is_not_proven_released
///
/// Rust forbids `fork` here (`unsafe`), so the two halves are separate: the handles as the
/// forked child sees them (another pid: the test-only `Workspace::forge_pid`, the publisher's
/// public `_pid`), and a process that inherits the publisher's lock description (its stdin)
/// and keeps the job locked after the publisher closes its own descriptor.
#[test]
fn test_forked_handles_reject_and_inherited_lock_is_not_proven_released() {
    let dir = forge::scratch("store-fork");
    let template = forge::small().live();
    let (ws, jobs) = prepared(&dir, &template, 1);
    let job = &jobs[0];
    let other_pid = rustix::process::Pid::from_raw(i32::MAX).expect("a pid");
    let mut forked = forge::open_workspace(&ws.root, &ws.identity).unwrap();
    let publisher = s::claim_publisher(&forked, job, &forge::op()).unwrap();
    let copy = s::Publisher {
        workspace: Arc::clone(&publisher.workspace),
        job: publisher.job.clone(),
        epoch: publisher.epoch,
        instance: publisher.instance.clone(),
        revision: publisher
            .revision
            .load(std::sync::atomic::Ordering::Relaxed)
            .into(),
        _fd: std::sync::Mutex::new(None),
        _pid: other_pid,
        _closed: false.into(),
    };
    raises_store(copy.r#use().map(|_| ()), "PUBLISHER_FOREIGN_PROCESS");
    // A process that inherits the publisher's open file description (as its stdin).
    let inherited = (publisher._fd.lock().unwrap().as_ref())
        .expect("held")
        .try_clone()
        .unwrap();
    // `sh` prints once it runs (the spawn guard waits for that line), then becomes `sleep`.
    let (mut holder, _) = children::spawned(
        std::process::Command::new("sh")
            .args(["-c", "echo; exec sleep 600"])
            .stdin(inherited),
    );
    publisher.close().unwrap();
    drop(copy);
    drop(publisher);
    Arc::get_mut(&mut forked)
        .expect("one handle")
        .forge_pid(other_pid);
    raises_store(forked.r#use().map(|_| ()), "WORKSPACE_FOREIGN_PROCESS");
    // The publisher descriptor was closed once, but the other process still holds the
    // inherited open file description: the job stays locked.
    raises_store(s::claim_publisher(&ws, job, &forge::op()), "PUBLISHER_BUSY");
    holder.kill().unwrap();
    holder.wait().unwrap();
    let again = s::claim_publisher(&ws, job, &forge::op()).unwrap();
    assert_eq!(again.epoch, 2);
    again.close().unwrap();
    verify_store(&ws).unwrap();
    ws.close().unwrap();
}
