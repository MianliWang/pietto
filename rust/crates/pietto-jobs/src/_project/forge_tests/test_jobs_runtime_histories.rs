//! `tests/test_jobs_runtime_histories.py`: S17 process histories over a v8 workspace (one
//! coordinator per workspace across processes, a reader and a collector in two processes,
//! SIGKILL at each collection step, a coordinator's death, an inherited lease descriptor, a live
//! publisher's stage against a concurrent collector). Children are this test binary run again
//! (`children::forge_child`); the collection cuts are the test-only `cut` hooks standing in for
//! the Python child's replaced `commit`, `_unlink`, `_sync` and `_record_removals`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pietto_exec::_project::project_execution as ex;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_results::_project::project_arrow_result::Value as Row;
use pyvalue::json::Value as Json;

use super::children::{self, Config, barrier, emitted, finish, hold, kill, until};
use super::forge::{self, verify_store};
use crate::_project::project_job_capture as c;
use crate::_project::project_job_chunks as k;
use crate::_project::project_job_collection as col;
use crate::_project::project_job_runtime as rt;
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace as w;

/// The database name of the coordinator child's gated source.
const GATE_DATABASE: &str = "pietto_forge_gate";

/// The `setup` fixture: a v8 store over the small bundle template, or None (the test returns)
/// where the host's storage is not qualified.
fn setup(tag: &str) -> Option<(forge::Store, PathBuf)> {
    let root = forge::scratch(tag);
    if !forge::qualified(&root) {
        return None;
    }
    let values = [PyValue::Int(1.into())];
    let store = forge::store(
        &root.join("workspace"),
        &forge::small().template,
        &values,
        w::FORMAT_V8,
    );
    Some((store, root))
}

/// `rt.open_runtime(root, expected_identity=identity, policy=rt.Policy())`.
fn runtime_at(root: &str, identity: &str) -> w::JobResult<Arc<rt::Runtime>> {
    rt::open_runtime(
        root,
        identity,
        &rt::Policy::default(),
        w::Number::Float(5.0),
    )
}

/// `probe.open_runtime(x)`.
fn open_runtime(store: &forge::Store) -> w::JobResult<Arc<rt::Runtime>> {
    runtime_at(&store.workspace.root, &store.workspace.identity)
}

/// `probe.source()`: a never-connected PostgreSQL access to `database`.
fn source(database: &str) -> Arc<rt::NativeSource> {
    Arc::new(rt::NativeSource {
        route: "postgres_rows".to_owned(),
        access: pietto_exec::py::PostgresAccessOrMySQLAccess::PostgresAccess(Arc::new(
            ex::PostgresAccess {
                host: "127.0.0.1".to_owned(),
                port: 9,
                database: database.to_owned(),
                user: "pietto_query".to_owned(),
                password: "pw".to_owned(),
                sslmode: "disable".to_owned(),
                ca_file: None,
            },
        )),
        verify: pietto_exec::_project::project_execution::Verify::Trust,
        schemas: vec!["public".to_owned(), "pg_catalog".to_owned()],
        limits: ex::ExecutionLimits {
            batch_rows: 2,
            seconds: 600.0,
            ..ex::ExecutionLimits::default()
        },
        isolation: "stable".to_owned(),
        refinement: None,
        live_r2: None,
        witness: None,
        clock: None,
        supported: forge::supported().clone(),
    })
}

/// `probe.unit(x, mode)` for a source mode (CAPTURE, RELAY, RECOVER) at
/// `[root, workspace identity, job, generation]`.
fn unit_at(mode: &str, at: [&str; 4], database: &str) -> rt::Unit {
    let [root, identity, job, generation] = at;
    let built = &forge::small().built;
    let trust = rt::Trust {
        pin: built.pin.clone(),
        producer: built.producer.clone(),
        compatibility: built.compatibility.clone(),
        supported: forge::supported().clone(),
    };
    rt::Unit {
        values: vec![PyValue::Int(1.into())],
        seconds: 600,
        source: Some(source(database)),
        durable: 4 * 1024 * 1024,
        operations: 4096,
        ..rt::Unit::new(mode, root, identity, job, generation, Some(trust))
    }
}

/// `probe.unit(x, mode)`.
fn unit(store: &forge::Store, mode: &str) -> rt::Unit {
    let at = [
        store.workspace.root.as_str(),
        &store.workspace.identity,
        &store.job,
        &store.generation,
    ];
    unit_at(mode, at, "phase66")
}

/// `spawn(x, program, **extra)`: a child on the parent's registration plus `extra`.
fn spawn(
    store: &forge::Store,
    root: &Path,
    program: &str,
    extra: &[(&'static str, String)],
) -> children::Child {
    let mut config = children::registered(store);
    config.extend(extra.iter().cloned());
    let pairs: Vec<(&str, &str)> = config.iter().map(|(k, v)| (*k, v.as_str())).collect();
    children::child(program, &pairs, root)
}

/// `retired_capture(x)`: a complete, retired, unprotected generation (runtime closed after).
fn retired_capture(store: &forge::Store) -> c::CheckpointSnapshot {
    let opened = open_runtime(store).expect("open_runtime");
    let admission = (opened.grant(&store.job, Arc::new(unit(store, "CAPTURE")))).expect("grant");
    let session = forge::capture_of(store);
    *session.admission.borrow_mut() = Some(Arc::clone(&admission));
    let staged = [1, 2].map(|rows| super::staged(&session, rows));
    for item in &staged {
        session.publish(item, &forge::op()).expect("publish");
    }
    // `close_owner(session.owner, session.observed)`: the never-connected owner's own close.
    session.owner.borrow_mut().close();
    session.end(&forge::op()).expect("end");
    {
        let owner = session.owner.borrow();
        s::record_attempt(&store.publisher, &session.attempt, &*owner, &forge::op())
            .expect("record_attempt");
    }
    opened.release(&admission).expect("release");
    opened.close(60.0);
    col::retire_generation(&store.publisher, &store.generation, &forge::op())
        .expect("retire_generation");
    c::checkpoint_snapshot(&store.workspace, &store.job, &store.generation, None).expect("snapshot")
}

/// `collect(x)`: one pass of a fresh runtime.
fn collect(store: &forge::Store) -> col::CollectionReport {
    let opened = open_runtime(store).expect("open_runtime");
    let report = opened.collect(col::MAX_MEMBERS, col::MAX_BYTES, col::MAX_GENERATIONS);
    opened.close(60.0);
    report.expect("collect")
}

/// `present(x, snapshot)`: whether each member's chunk file is in `chunks/`.
fn present(store: &forge::Store, snapshot: &c::CheckpointSnapshot) -> Vec<bool> {
    let chunks = Path::new(&store.workspace.root).join("chunks");
    (snapshot.members.iter())
        .map(|m| chunks.join(&m.file).exists())
        .collect()
}

/// `probe.rows(x.workspace, sql)` of two text columns.
fn pairs(store: &forge::Store, sql: &str) -> Vec<(String, String)> {
    let connection = store.workspace.r#use().expect("use");
    let mut statement = connection.prepare(sql).expect("prepare");
    let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)));
    rows.expect("query").map(|row| row.expect("row")).collect()
}

/// The second fields of `items`, sorted.
fn bases(items: &[(String, String)]) -> Vec<String> {
    let mut bases: Vec<String> = items.iter().map(|(_, basis)| basis.clone()).collect();
    bases.sort();
    bases
}

/// `c.StoredOutput(job, generation, snapshot.contract, snapshot.scheme, None)`, through the
/// job's own trust.
fn output_of(workspace: &w::Workspace, job: &str, generation: &str) -> Arc<c::StoredOutput> {
    let built = &forge::small().built;
    let supported = forge::supported();
    c::stored_output(
        workspace,
        job,
        generation,
        &built.pin,
        &built.producer,
        &built.compatibility,
        supported,
    )
    .expect("stored_output")
}

/// The child's `runtime()` (the parent's storage check and its dev-build SQLite allowance hold
/// in this process too).
fn runtime_of(config: &Config) -> Arc<rt::Runtime> {
    assert!(forge::qualified(Path::new(&config["workspace"])));
    runtime_at(&config["workspace"], &config["identity"]).expect("runtime()")
}

/// The child's `attach()`.
fn attach(config: &Config) -> Arc<w::Workspace> {
    assert!(forge::qualified(Path::new(&config["workspace"])));
    forge::open_workspace(&config["workspace"], &config["identity"]).expect("attach()")
}

/// The child's `HOLD` program: open the runtime, report its epoch and hold it until killed.
pub(super) fn hold_child(config: &Config) {
    let opened = runtime_of(config);
    barrier("held");
    barrier(&format!("{{\"epoch\": {}}}", opened.owner.epoch));
    hold();
}

/// The child's `READER` program: hold a snapshot reader (its shared lease) until the parent's
/// release file appears.
pub(super) fn reader_child(config: &Config) {
    let workspace = attach(config);
    let (job, generation) = (&config["job"], &config["generation"]);
    let snapshot = c::checkpoint_snapshot(&workspace, job, generation, None).expect("snapshot");
    let output = output_of(&workspace, job, generation);
    let reader = c::SnapshotReader::new(&workspace, &snapshot, &output).expect("SnapshotReader");
    barrier("reading");
    let deadline = Instant::now() + Duration::from_secs(120);
    while !Path::new(&config["release"]).exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    reader.close();
    barrier("released");
}

/// The child's `CUT` program: collect with the named collection step armed (after the runtime
/// opens; opening commits no tombstone, so K1's commit hook is never reached earlier).
pub(super) fn cut_child(config: &Config) {
    let opened = runtime_of(config);
    *w::cut::ARMED.lock().expect("cut") = Some(config["cut"].clone());
    (opened.collect(col::MAX_MEMBERS, col::MAX_BYTES, col::MAX_GENERATIONS)).expect("collect");
    barrier("returned");
    hold();
}

/// The child's `COORDINATOR` program: a submitted capture whose source delivers one 2-row batch
/// and then blocks in its fetch (`probe.Plan(2, probe.Gate())`).
pub(super) fn coordinator_child(config: &Config) {
    let opened = runtime_of(config);
    // Python's fixture skips without the pinned extras; here they are the shell's answer.
    let _ = ex::PIN_CHECK.set(|_, _, _| Ok(()));
    let row = || Row::Tuple(vec![Row::Int(2.into()), Row::Int(3.into())]);
    crate::_project::forge_seam::gate(GATE_DATABASE, vec![vec![row(), row()]]);
    let at = [
        config["workspace"].as_str(),
        &config["identity"],
        &config["job"],
        &config["generation"],
    ];
    let handle = (opened.submit(Arc::new(unit_at("CAPTURE", at, GATE_DATABASE)))).expect("submit");
    let deadline = Instant::now() + Duration::from_secs(60);
    let entered = &crate::_project::forge_seam::GATE_ENTERED;
    while !entered.load(std::sync::atomic::Ordering::SeqCst) {
        assert!(Instant::now() < deadline, "the gate was never entered");
        std::thread::sleep(Duration::from_millis(5));
    }
    barrier("cut");
    barrier(&format!("{{\"admission\": \"{handle}\"}}"));
    hold();
}

/// The child's `INHERITED` program. Python forks a grandchild that keeps the lease's open file
/// description; with no `fork` under `forbid(unsafe_code)` the grandchild is a spawned process
/// inheriting a duplicate (not close-on-exec) of that description, and this process closes its
/// own lease as Python's parent does.
pub(super) fn inherited_child(config: &Config) {
    let workspace = attach(config);
    let lease =
        k::Lease::new(&workspace, &config["generation"], false, k::MAX_LEASE_WAIT).expect("Lease");
    let copy = rustix::io::dup(lease._fd.borrow().as_ref().expect("an open lease")).expect("dup");
    let mut grandchild = std::process::Command::new("sleep")
        .arg("600")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("the grandchild");
    drop(copy);
    lease.close();
    barrier("forked");
    barrier(&format!("{{\"grandchild\": {}}}", grandchild.id()));
    grandchild.wait().expect("waitpid");
    barrier("reaped");
}

/// tests/test_jobs_runtime_histories.py::test_one_coordinator_across_processes_and_replacement
#[test]
fn test_one_coordinator_across_processes_and_replacement() {
    let Some((store, root)) = setup("rt-one-coordinator") else {
        return;
    };
    let config = children::registered(&store);
    let config: Vec<(&str, &str)> = config.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let holder = children::child("runtime_hold", &config, &root);
    until(&holder, "held");
    let first = emitted(&holder);
    let epoch = forge::field(&first, "epoch").cloned();
    forge::raises_store(open_runtime(&store), "RUNTIME_BUSY");
    assert_eq!(kill(holder), Some(9), "-signal.SIGKILL");
    let replacement = open_runtime(&store).expect("open_runtime");
    assert_eq!(
        Some(forge::int_json(replacement.owner.epoch - 1)),
        epoch,
        "the replacement's epoch is the holder's plus one"
    );
    replacement.close(60.0);
}

/// tests/test_jobs_runtime_histories.py::test_live_publisher_stage_survives_a_concurrent_collector
///
/// `probe.arrow_free(monkeypatch)` installs the Arrow-free stage; here the session stages its
/// frame through `stage_frame` (ARROW_FREE_STORAGE_STEP) as the Python test does itself.
#[test]
fn test_live_publisher_stage_survives_a_concurrent_collector() {
    let Some((store, _root)) = setup("rt-live-publisher") else {
        return;
    };
    let opened = open_runtime(&store).expect("open_runtime");
    let admission = (opened.grant(&store.job, Arc::new(unit(&store, "CAPTURE")))).expect("grant");
    let session = forge::capture_of(&store);
    *session.admission.borrow_mut() = Some(Arc::clone(&admission));
    let staged = super::staged(&session, 2);
    let report =
        (opened.collect(col::MAX_MEMBERS, col::MAX_BYTES, col::MAX_GENERATIONS)).expect("collect");
    let blocked = (report.blocked.iter())
        .find(|(generation, _)| *generation == store.generation)
        .map(|(_, entries)| entries.clone())
        .expect("the generation is blocked");
    let entry = Json::Array(vec![
        forge::str_json(&staged.identity),
        forge::str_json("OWNER_LIVE"),
    ]);
    assert!(blocked.contains(&entry), "{blocked:?}");
    session.publish(&staged, &forge::op()).expect("publish");
    opened.release(&admission).expect("release");
    opened.close(60.0);
    let chunk = PathBuf::from(&store.workspace.root)
        .join("chunks")
        .join(&staged.name);
    assert!(chunk.exists());
}

/// tests/test_jobs_runtime_histories.py::test_reader_in_another_process_wins_then_collector
#[test]
fn test_reader_in_another_process_wins_then_collector() {
    let Some((store, root)) = setup("rt-reader-wins") else {
        return;
    };
    let snapshot = retired_capture(&store);
    let flag = root.join("release");
    let release = [("release", flag.display().to_string())];
    let reader = spawn(&store, &root, "runtime_reader", &release);
    until(&reader, "reading");
    let report = collect(&store);
    assert_eq!(report.busy, std::slice::from_ref(&store.generation));
    assert!(report.decided.is_empty(), "{report:?}");
    assert!(present(&store, &snapshot).iter().all(|alive| *alive));
    std::fs::write(&flag, "").expect("release");
    until(&reader, "released");
    finish(reader);
    let report = collect(&store);
    assert!(!report.decided.is_empty(), "{report:?}");
    assert!(!present(&store, &snapshot).iter().any(|alive| *alive));
    verify_store(&store.workspace).expect("verify_store");
}

/// tests/test_jobs_runtime_histories.py::test_collector_in_another_process_wins_then_reader_refuses
#[test]
fn test_collector_in_another_process_wins_then_reader_refuses() {
    let Some((store, root)) = setup("rt-collector-wins") else {
        return;
    };
    let snapshot = retired_capture(&store);
    let cut = [("cut", "K2_committed_before_unlink".to_owned())];
    let collector = spawn(&store, &root, "runtime_cut", &cut);
    until(&collector, "cut");
    let (sender, outcome) = std::sync::mpsc::channel();
    let at = (
        store.workspace.root.clone(),
        store.workspace.identity.clone(),
    );
    let (job, generation, held) = (
        store.job.clone(),
        store.generation.clone(),
        snapshot.clone(),
    );
    let thread = std::thread::spawn(move || {
        // This thread's own handle (SQLite connections never cross threads).
        let workspace = forge::open_workspace(&at.0, &at.1).expect("open_workspace");
        let output = output_of(&workspace, &job, &generation);
        let read = match c::SnapshotReader::new(&workspace, &held, &output) {
            Ok(reader) => {
                reader.close();
                "READ".to_owned()
            }
            Err(w::JobError::Store(error)) => error.0.clone(),
            Err(other) => panic!("{other:?}"),
        };
        workspace.close().expect("close");
        sender.send(read).expect("send");
    });
    std::thread::sleep(Duration::from_millis(500));
    // A bounded wait on the exclusive lease.
    assert!(!thread.is_finished() && outcome.try_recv().is_err());
    kill(collector);
    thread.join().expect("the reader thread");
    assert_eq!(outcome.recv().expect("an outcome"), "CHUNK_COLLECTED");
    // Decided, not yet removed.
    assert!(present(&store, &snapshot).iter().all(|alive| *alive));
    let report = collect(&store);
    assert_eq!(bases(&report.resumed), ["UNLINKED", "UNLINKED"]);
}

/// tests/test_jobs_runtime_histories.py::test_sigkill_at_each_collection_cut_reconciles_once
///
/// The five parametrized cuts run in this one test over the same case list.
#[test]
fn test_sigkill_at_each_collection_cut_reconciles_once() {
    for (cut, expected) in [
        ("K1_decision_uncommitted", (0, 0, [true, true])),
        ("K2_committed_before_unlink", (2, 0, [true, true])),
        ("K3_unlinked_before_sync", (2, 0, [false, false])),
        ("K4_synced_before_observation", (2, 0, [false, false])),
        ("K5_observed_before_reply", (2, 2, [false, false])),
    ] {
        let Some((store, root)) = setup("rt-collection-cut") else {
            return;
        };
        let snapshot = retired_capture(&store);
        let collector = spawn(&store, &root, "runtime_cut", &[("cut", cut.to_owned())]);
        until(&collector, "cut");
        assert_eq!(kill(collector), Some(9), "{cut}: -signal.SIGKILL");
        let tombstones = pairs(&store, "SELECT chunk, collection FROM tombstone");
        let removals = pairs(&store, "SELECT chunk, basis FROM removal");
        let alive = present(&store, &snapshot);
        assert_eq!(
            (tombstones.len(), removals.len(), alive),
            (expected.0, expected.1, expected.2.to_vec()),
            "{cut}"
        );
        if let Some((_, collection)) = tombstones.first() {
            let state = col::collection_state(&store.workspace, collection).expect("state");
            let state = state.expect("a collection state");
            assert!(state.0.3 == 2 && state.1.len() == 2, "{cut}: {state:?}");
        }
        let report = collect(&store);
        match cut {
            "K1_decision_uncommitted" => {
                assert!(!report.decided.is_empty(), "{cut}: {report:?}");
                assert_eq!(bases(&report.removed), ["UNLINKED"; 2], "{cut}");
            }
            "K2_committed_before_unlink" => {
                assert_eq!(bases(&report.resumed), ["UNLINKED"; 2], "{cut}");
            }
            // The dead collector's unlink was never observed durable by it.
            "K3_unlinked_before_sync" | "K4_synced_before_observation" => {
                assert_eq!(bases(&report.resumed), ["ABSENT"; 2], "{cut}");
            }
            _ => {
                assert!(
                    report.resumed.is_empty() && report.decided.is_empty(),
                    "{cut}"
                );
                assert_eq!(bases(&removals), ["UNLINKED"; 2], "{cut}");
            }
        }
        assert!(
            !present(&store, &snapshot).iter().any(|alive| *alive),
            "{cut}"
        );
        let again = collect(&store);
        assert!(
            again.decided.is_empty() && again.resumed.is_empty() && again.removed.is_empty(),
            "{cut}: {again:?}"
        );
        let counts = verify_store(&store.workspace).expect("verify_store");
        assert_eq!((counts["tombstones"], counts["removals"]), (2, 2), "{cut}");
    }
}

/// tests/test_jobs_runtime_histories.py::test_coordinator_death_replacement_reconciles_without_restart
#[test]
fn test_coordinator_death_replacement_reconciles_without_restart() {
    let Some((store, root)) = setup("rt-coordinator-death") else {
        return;
    };
    store.publisher.close().expect("close");
    let coordinator = spawn(&store, &root, "runtime_coordinator", &[]);
    until(&coordinator, "cut");
    let admission = match forge::field(&emitted(&coordinator), "admission") {
        Some(Json::Str(text)) => text.as_str().expect("UTF-8").to_owned(),
        other => panic!("{other:?}"),
    };
    kill(coordinator);
    let terminals = |record: &s::JobRecord| -> Vec<Option<String>> {
        record.attempts.iter().map(|a| a.terminal.clone()).collect()
    };
    let record = s::job_record(&store.workspace, &store.job).expect("job_record");
    assert_eq!(terminals(&record), [None]);
    let replacement = open_runtime(&store).expect("open_runtime");
    assert_eq!(replacement.owner.epoch, 2);
    let claimed: i64 = (store.workspace.r#use().expect("use"))
        .query_row("SELECT coalesce(sum(bytes), 0) FROM chunk_claim", [], |r| {
            r.get(0)
        })
        .expect("claimed");
    assert_eq!(
        replacement.reconcile().expect("reconcile"),
        [(admission.clone(), claimed)]
    );
    let fact = rt::admission_fact(&store.workspace, &admission).expect("admission_fact");
    let fact = fact.expect("a fact");
    assert_eq!(fact.settlement, Some((2, "RECONCILED".to_owned(), claimed)));
    // Nothing restarted: the attempt stays open until a publisher acts.
    let now = s::job_record(&store.workspace, &store.job).expect("job_record");
    assert_eq!(terminals(&now), [None]);
    let publisher = s::claim_publisher(&store.workspace, &store.job, &forge::op()).expect("claim");
    let attempt = &record.attempts[0].identity;
    s::interrupt_attempt(&publisher, attempt, &forge::op()).expect("interrupt_attempt");
    let now = s::job_record(&store.workspace, &store.job).expect("job_record");
    let outcome = now.attempts[0].outcome.clone().expect("an outcome");
    let layer = |name: &str| {
        (outcome.iter())
            .find(|(key, _)| key.as_str() == Some(name))
            .map(|(_, value)| value.clone())
    };
    let unknown = Some(forge::str_json("UNKNOWN"));
    assert_eq!(
        (layer("transaction"), layer("source")),
        (unknown.clone(), unknown)
    );
    col::retire_generation(&publisher, &store.generation, &forge::op()).expect("retire");
    publisher.close().expect("close");
    let report = replacement.collect(col::MAX_MEMBERS, col::MAX_BYTES, col::MAX_GENERATIONS);
    assert_eq!(report.expect("collect").decided[0].2, 1);
    replacement.close(60.0);
    verify_store(&store.workspace).expect("verify_store");
}

/// tests/test_jobs_runtime_histories.py::test_an_inherited_descriptor_keeps_the_subject_busy
///
/// The grandchild holds an inherited duplicate of the lease's open file description (spawned,
/// not forked: see `inherited_child`); the lock is the description's either way.
#[test]
fn test_an_inherited_descriptor_keeps_the_subject_busy() {
    let Some((store, root)) = setup("rt-inherited") else {
        return;
    };
    retired_capture(&store);
    let holder = spawn(&store, &root, "runtime_inherited", &[]);
    until(&holder, "forked");
    let grandchild = match forge::field(&emitted(&holder), "grandchild") {
        Some(Json::Int(pid)) => pid.decimal_unlimited().parse::<i32>().expect("a pid"),
        other => panic!("{other:?}"),
    };
    let report = collect(&store);
    assert_eq!(report.busy, std::slice::from_ref(&store.generation));
    assert!(report.decided.is_empty(), "{report:?}");
    let pid = rustix::process::Pid::from_raw(grandchild).expect("a pid");
    rustix::process::kill_process(pid, rustix::process::Signal::KILL).expect("SIGKILL");
    until(&holder, "reaped");
    finish(holder);
    assert!(!collect(&store).decided.is_empty());
    verify_store(&store.workspace).expect("verify_store");
}
