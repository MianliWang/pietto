//! `tests/test_jobs_recovery_histories.py` (base `c32efdd`): S14 process histories, real
//! SIGKILL cuts around the R2 protocol steps. Children are this test binary run again
//! (`children::forge_child`): each opens its own workspace, claims its own publisher, interrupts
//! older open attempts and takes its own fresh recovery acceptance; no live handle or candidate
//! file list crosses a process boundary as authority. Steps use the probe's labelled synthetic
//! replacements (`forge_seam::SYNTHETIC`: no Arrow, no database); every SQLite transaction,
//! fence, barrier, publication and the store verifier run for real. SIGKILL cuts are process
//! deaths at named protocol steps, not power-loss certificates.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use arrow_array::{ArrayRef, Int64Array, RecordBatch};
use pietto_exec::_project::project_execution_template::ExecutionBinding;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pyvalue::PyStr;
use pyvalue::json::Value as Json;

use super::children::{self, Config, barrier, hold};
use super::forge::{self, verify_store};
use crate::_project::forge_seam;
use crate::_project::project_job_capture::{self as c, CaptureSession, StagedChunk};
use crate::_project::project_job_extraction::{self as x, ContinuationSession, RecoveryAcceptance};
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace as w;

/// A child registration as `(key, value)` pairs (`probe.child_config`).
type Registration = Vec<(&'static str, String)>;

/// `s12.synthetic_frame(rows, contract=bytes.fromhex(contract))`.
fn frame(rows: i64, contract: &str) -> Vec<u8> {
    forge::synthetic_frame(rows, 64, &forge::unhex(contract))
}

/// `probe.synthetic()`: the labelled synthetic steps, in this thread.
fn synthetic() {
    forge_seam::SYNTHETIC.set(Some(frame));
}

/// The module-scoped `built` fixture: `probe.refined_template(...)` and its fixed values.
fn built() -> &'static (forge::Built, Vec<PyValue>) {
    static BUILT: OnceLock<(forge::Built, Vec<PyValue>)> = OnceLock::new();
    BUILT.get_or_init(forge::refined_template)
}

/// `stored(tmp_path, built)`: a v4 store (`probe.store`) registered for children; the parent
/// releases its publisher and handle.
fn stored(root: &Path) -> Registration {
    let (built, values) = built();
    let st = forge::store(
        &root.join("workspace"),
        &built.template,
        values,
        w::FORMAT_V4,
    );
    let values: Vec<String> = (values.iter())
        .map(|value| match value {
            PyValue::Int(i) => i.decimal_unlimited(),
            other => panic!("{other:?}"),
        })
        .collect();
    let registration = vec![
        ("workspace", st.workspace.root.clone()),
        ("identity", st.workspace.identity.clone()),
        ("job", st.job.clone()),
        ("record", st.record.clone()),
        ("generation", st.generation.clone()),
        ("pin", built.built.pin.clone()),
        ("producer", built.built.producer.clone()),
        ("values", values.join(",")),
        ("facts", root.join("facts.json").display().to_string()),
    ];
    st.publisher.close().expect("close");
    st.workspace.close().expect("close");
    registration
}

/// The registration as a child reads it.
fn config_of(registration: &Registration) -> Config {
    (registration.iter())
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

/// `tuple(config["values"])`.
fn values(config: &Config) -> Vec<PyValue> {
    (config["values"].split(','))
        .map(|v| PyValue::Int(v.parse::<i64>().expect("an int value").into()))
        .collect()
}

/// The child's `attach()`: open, load the job through its trust and bind the record. The
/// accepted compatibility is `supported_compatibility()`, the one the build recorded.
fn attach(config: &Config) -> (Arc<w::Workspace>, Arc<ExecutionBinding>) {
    assert!(forge::qualified(Path::new(&config["workspace"])));
    let workspace = forge::open_workspace(&config["workspace"], &config["identity"]).expect("open");
    let supported = forge::supported();
    let template = s::load_job(
        &workspace,
        &config["job"],
        &config["pin"],
        &config["producer"],
        supported,
        supported,
    )
    .expect("load_job");
    let binding =
        s::bind_record(&workspace, &config["job"], &template, &config["record"]).expect("bind");
    (workspace, binding)
}

/// `probe.owner(binding, batch_rows=batch_rows)`: a real compiled refined PostgresExecution
/// that never connects.
fn owner(
    binding: &Arc<ExecutionBinding>,
    batch_rows: i64,
) -> std::rc::Rc<std::cell::RefCell<dyn c::CaptureOwner>> {
    forge::as_owner(&forge::pg_owner(binding, batch_rows))
}

/// `probe.wires(start, rows)`.
fn wires(start: i64, rows: i64) -> Vec<Json> {
    (0..rows)
        .map(|i| {
            let wire = vec![forge::str_json("int"), forge::int_json(start + i)];
            Json::Array(vec![Json::Array(wire)])
        })
        .collect()
}

/// `probe.stage_refined(session, rows)`: ARROW_FREE_STORAGE_STEP of an original REFINED capture
/// with coordinates.
fn stage_refined(session: &CaptureSession, rows: i64) -> Arc<StagedChunk> {
    let workspace = session.publisher.r#use().expect("use");
    let (start, batches) = (session._observed.get(), i64::from(rows != 0));
    session._observed.set(start + rows);
    session._batches.set(session._batches.get() + batches);
    let frame = frame(rows, &session.contract);
    let coordinates = Some(wires(start, rows));
    (session._materialize(workspace, &frame, start, rows, batches, coordinates, None))
        .expect("stage_refined")
}

/// `probe.Slices()`: the carrier of a synthetic checked page (its slices are never encoded:
/// the synthetic `_encode` frames them).
fn slices(rows: i64) -> RecordBatch {
    let column: ArrayRef = Arc::new(Int64Array::from(vec![0; rows as usize]));
    RecordBatch::try_from_iter([("slice", column)]).expect("a carrier batch")
}

/// `probe.page(session, rows)`: the REAL `_step` over a synthetic checked page of `rows`.
fn page(session: &ContinuationSession, rows: i64) -> Vec<Arc<StagedChunk>> {
    let start = session.observed();
    let workspace = session.publisher.r#use().expect("use");
    (session._step(workspace, &slices(rows), rows, &wires(start, rows))).expect("page")
}

/// `probe.finish_stream(session)`: the owner's terminal as the real stream would report it,
/// then `_close_stream`.
fn finish_stream(session: &ContinuationSession) {
    session.owner.borrow_mut().close();
    *session._terminal.borrow_mut() = Some("EOF".to_owned());
    let workspace = session.publisher.r#use().expect("use");
    session._close_stream(workspace).expect("_close_stream");
}

/// `probe.drive(session, sizes)`: pages of `sizes`; reconcile as soon as ready and publish
/// what is staged.
fn drive(session: &ContinuationSession, sizes: &[i64]) {
    let mut pending = Vec::new();
    for &rows in sizes {
        if session.ready() && !session.reconciled() {
            session.reconcile(&forge::op()).expect("reconcile");
        }
        pending.extend(page(session, rows));
        if session.reconciled() {
            for item in pending.drain(..) {
                session.publish(&item, &forge::op()).expect("publish");
            }
        }
    }
    if session.ready() && !session.reconciled() {
        session.reconcile(&forge::op()).expect("reconcile");
    }
    if session.reconciled() {
        for item in session.staged() {
            session.publish(&item, &forge::op()).expect("publish");
        }
    }
}

/// `probe.recover(workspace, job, generation, built, values)`: takeover (the previous holder's
/// lock is gone; every open attempt is interrupted), a fresh acceptance of the current
/// checkpoint and a new attempt with its fresh binding.
fn recover(
    workspace: &Arc<w::Workspace>,
    config: &Config,
) -> (
    Arc<s::Publisher>,
    Arc<RecoveryAcceptance>,
    Arc<s::AttemptHandle>,
) {
    let (job, generation) = (&config["job"], &config["generation"]);
    let publisher = s::claim_publisher(workspace, job, &forge::op()).expect("claim_publisher");
    for item in s::job_record(workspace, job).expect("job_record").attempts {
        if item.terminal.is_none() {
            s::interrupt_attempt(&publisher, &item.identity, &forge::op())
                .expect("interrupt_attempt");
        }
    }
    let snapshot = c::checkpoint_snapshot(workspace, job, generation, None).expect("snapshot");
    let acceptance = x::accept_recovery(
        workspace,
        job,
        generation,
        snapshot.checkpoint.as_deref(),
        &PyStr::from("s14-recover"),
        &values(config),
        &config["pin"],
        &config["producer"],
        forge::supported(),
        600,
        None,
        None,
        None,
        forge::supported(),
    )
    .expect("accept_recovery");
    let attempt = s::open_attempt(&publisher, generation, &acceptance.binding, &forge::op());
    (
        publisher,
        acceptance,
        Arc::new(attempt.expect("open_attempt")),
    )
}

/// Arm the test-only cut of `stop_after`: the real commit, then `barrier("cut"); hold()`.
fn stop_after_commit() {
    *w::cut::ARMED.lock().expect("cut") = Some("K6_committed_before_reply".to_owned());
}

/// The Python `INITIAL` program: an original extraction; unless K1, three refined pages of
/// which the first and third are published (a hole at [2, 4)).
pub(super) fn initial_child(config: &Config) {
    synthetic();
    let (workspace, binding) = attach(config);
    let publisher = s::claim_publisher(&workspace, &config["job"], &forge::op()).expect("claim");
    let attempt = s::open_attempt(&publisher, &config["generation"], &binding, &forge::op());
    let attempt = Arc::new(attempt.expect("open_attempt"));
    let session = x::begin_extraction(&publisher, &attempt, &owner(&binding, 2), &forge::op())
        .expect("begin_extraction");
    if config["cut"] != "K1_after_basis" {
        let staged: Vec<_> = [2, 2, 2].map(|n| stage_refined(&session, n)).into();
        for index in [0, 2] {
            session
                .publish(&staged[index], &forge::op())
                .expect("publish");
        }
    }
    barrier("cut");
    hold();
}

/// The Python `RECOVERY` program: takeover, fresh acceptance, continuation with the cut named
/// by `config["cut"]`.
pub(super) fn recovery_child(config: &Config) {
    synthetic();
    let (workspace, _binding) = attach(config);
    let cut = config["cut"].as_str();
    let (publisher, acceptance, attempt) = recover(&workspace, config);
    let session = x::begin_continuation(
        &publisher,
        &acceptance,
        &attempt,
        &owner(&acceptance.binding, 3),
        Some(&forge::op()),
    )
    .expect("begin_continuation");
    let first = page(&session, 3);
    let candidates: Vec<String> = first.iter().map(|i| format!("\"{}\"", i.name)).collect();
    let facts = format!(
        "{{\"attempt\": \"{}\", \"candidates\": [{}]}}",
        attempt.identity,
        candidates.join(", ")
    );
    std::fs::write(&config["facts"], facts).expect("facts");
    if cut == "K2_candidates" {
        barrier("cut");
        hold();
    }
    let second = page(&session, 3);
    session.reconcile(&forge::op()).expect("reconcile");
    if cut == "K3_after_barrier" {
        barrier("cut");
        hold();
    }
    if cut == "K4_publish_reply_lost" {
        stop_after_commit();
        session
            .publish(&first[0], &config["operation"])
            .expect("publish");
    }
    for item in first.iter().chain(&second) {
        session.publish(item, &forge::op()).expect("publish");
    }
    drive(&session, &[1]);
    if cut == "K5_second_crash" {
        barrier("cut");
        hold();
    }
    finish_stream(&session);
    stop_after_commit();
    session.end(&config["operation"]).expect("end");
}

/// `cut(program, config, name, operation)`: run the child to its `cut` barrier and SIGKILL it.
fn cut(program: &str, registration: &Registration, name: &str, operation: &str, root: &Path) {
    let mut pairs: Vec<(&str, &str)> = (registration.iter())
        .map(|(k, v)| (*k, v.as_str()))
        .collect();
    pairs.extend([("cut", name), ("operation", operation)]);
    let process = children::child(program, &pairs, root);
    children::until(&process, "cut");
    assert_eq!(children::kill(process), Some(9), "{program} {name}");
}

/// `complete(config, compiled, values, sizes)`: a later process's takeover, fresh acceptance,
/// reconcile, publish and end.
fn complete(
    config: &Config,
    sizes: &[i64],
) -> (
    Arc<w::Workspace>,
    Arc<RecoveryAcceptance>,
    s::OperationResult,
) {
    let workspace = forge::open_workspace(&config["workspace"], &config["identity"]).expect("open");
    let (publisher, acceptance, attempt) = recover(&workspace, config);
    let session = x::begin_continuation(
        &publisher,
        &acceptance,
        &attempt,
        &owner(&acceptance.binding, 2),
        Some(&forge::op()),
    )
    .expect("begin_continuation");
    drive(&session, sizes);
    finish_stream(&session);
    let ended = session.end(&forge::op()).expect("end");
    {
        let owner = session.owner.borrow();
        s::record_attempt(&publisher, &attempt, &*owner, &forge::op()).expect("record_attempt");
    }
    publisher.close().expect("close");
    (workspace, acceptance, ended)
}

/// tests/test_jobs_recovery_histories.py::test_sigkill_cuts_recover_from_the_actual_committed_membership
#[test]
fn test_sigkill_cuts_recover_from_the_actual_committed_membership() {
    synthetic();
    for name in [
        "K1_after_basis",
        "K2_candidates",
        "K3_after_barrier",
        "K4_publish_reply_lost",
        "K5_second_crash",
        "K6_end_reply_lost",
    ] {
        let root = forge::scratch("recovery-cut");
        if !forge::qualified(&root) {
            return;
        }
        let registration = stored(&root);
        let config = config_of(&registration);
        let k1 = name == "K1_after_basis";
        let operation = forge::op();
        let initial = if k1 { name } else { "initial" };
        cut(
            "recovery_initial",
            &registration,
            initial,
            &operation,
            &root,
        );
        if !k1 {
            cut("recovery_recover", &registration, name, &operation, &root);
        }
        let facts = (!k1).then(|| {
            let text = std::fs::read_to_string(&config["facts"]).expect("facts");
            let text = PyStr::from(text.as_str());
            pyvalue::json_read::loads(&text, &mut Default::default()).expect("facts JSON")
        });
        let (job, generation) = (&config["job"], &config["generation"]);
        let workspace = forge::open_workspace(&config["workspace"], &config["identity"]);
        let workspace = workspace.expect("open_workspace");
        let queried = s::query_operation(&workspace, &operation, None, None).expect("query");
        let before = c::checkpoint_snapshot(&workspace, job, generation, None).expect("snapshot");
        let checkpoint = before.checkpoint.as_deref().map(forge::str_json);
        match name {
            // The SAME operation is queried: one committed effect, reply unknown.
            "K4_publish_reply_lost" | "K6_end_reply_lost" => {
                let queried = queried.expect("the committed operation");
                let kind = if name == "K4_publish_reply_lost" {
                    "publish_chunk"
                } else {
                    "end_continuation"
                };
                assert_eq!(queried.kind, kind, "{name}");
                assert_eq!(
                    queried.get("checkpoint").ok(),
                    checkpoint.as_ref(),
                    "{name}"
                );
                if name == "K4_publish_reply_lost" {
                    assert_eq!(before.committed, [(0, 2), (2, 3), (4, 6)], "{name}");
                }
            }
            _ => assert!(queried.is_none(), "{name}"),
        }
        if name == "K6_end_reply_lost" {
            let state = x::extraction_state(&workspace, job, generation).expect("state");
            assert!(state.complete_coverage && state.known == Some(7), "{name}");
            verify_store(&workspace).expect("verify_store");
            workspace.close().expect("close");
            continue;
        }
        workspace.close().expect("close");
        let (workspace, acceptance, ended) = complete(&config, &[2, 2, 2, 1]);
        assert_eq!(acceptance.checkpoint, before.checkpoint, "{name}");
        let state = x::extraction_state(&workspace, job, generation).expect("state");
        assert!(state.complete_coverage, "{name}");
        assert_eq!(state.known, Some(7), "{name}");
        assert_eq!(
            ended.get("observed").ok(),
            Some(&forge::int_json(7)),
            "{name}"
        );
        let snapshot = c::checkpoint_snapshot(&workspace, job, generation, None).expect("snapshot");
        assert_eq!(
            (snapshot.committed[0], snapshot.frontier),
            ((0, 2), 7),
            "{name}"
        );
        // Earlier candidate files stay unreferenced; nothing adopts them.
        if name == "K2_candidates" {
            let orphans = forge::files(&workspace, "orphans");
            let facts = facts.expect("facts");
            let Some(Json::Array(candidates)) = forge::field(&facts, "candidates") else {
                panic!("{facts:?}")
            };
            assert!(!candidates.is_empty());
            for candidate in candidates {
                let Json::Str(candidate) = candidate else {
                    panic!("{candidate:?}")
                };
                let candidate = candidate.as_str().expect("UTF-8");
                assert!(orphans.iter().any(|o| o == candidate), "{candidate}");
            }
        }
        assert!(forge::files(&workspace, "missing").is_empty(), "{name}");
        let record = s::job_record(&workspace, job).expect("job_record");
        let interrupted: Vec<_> = (record.attempts.iter())
            .filter(|a| a.terminal.as_deref() == Some("INTERRUPTED"))
            .collect();
        assert!(!interrupted.is_empty(), "{name}");
        for attempt in interrupted {
            let outcome = attempt.outcome.as_ref().expect("an outcome");
            let transaction = (outcome.iter())
                .find(|(k, _)| k.as_str() == Some("transaction"))
                .map(|(_, v)| v);
            assert_eq!(transaction, Some(&forge::str_json("UNKNOWN")), "{name}");
        }
        verify_store(&workspace).expect("verify_store");
        workspace.close().expect("close");
    }
}
