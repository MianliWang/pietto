//! `tests/test_jobs_saved_replay.py` (base `c32efdd`): the S13 R1 replay protocol over a v3
//! workspace (fresh acceptance, fixed scope, issuance, explicit acknowledgement, fences,
//! expiry, faults and the independent history replay).
//!
//! Saved inputs are real checked Arrow captures: `forge_seam::Controlled` behind a real
//! compiled, never-connected `PostgresExecution` (one database name per capture), so replay
//! runs its real `_rebatch` where Python installs ARROW_FREE_REPLAY_STEP; positions, extents
//! and stored facts are the same. Python's `_rebatch`/`_covered` wrappers and its `_wall` and
//! `_monotonic` patches are the test-only seams `r::HOOK`, `r::WALL` and `r::MONOTONIC_SHIFT`
//! (ruling Q2(b)); its `w.commit` patch is `w::COMMIT_FAULT`.
//!
//! Python's `rows.closed is True` checks of a decoded batch that is never handed to the caller
//! have no Rust observation: such a batch is dropped inside `next`.

use pietto_exec::_project::project_execution::Verify;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use indexmap::IndexMap;
use pietto_exec::_project::project_execution as ex;
use pietto_exec::_project::project_execution_postgres::PostgresExecution;
use pietto_exec::_project::project_execution_template::{
    ExecutionBinding, ExecutionTemplate, bind_values, named_values,
};
use pietto_plan::_project::project_sql_emission_parameters::{
    Date, Datetime, DecimalValue, PyValue,
};
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pietto_results::_project::project_arrow_result::Value as Row;
use pyvalue::json::Value as Json;

use super::common::{rewritten, snapshot, tree};
use super::forge::{self, raises_store, verify_store};
use crate::_project::forge_seam;
use crate::_project::project_job_capture::{self as c, CaptureSession};
use crate::_project::project_job_replay as r;
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace::{self as w, JobError, JobResult};
use crate::py::DeliveryOrSavedScopeEnd;

fn op() -> String {
    forge::op()
}

fn one() -> Vec<PyValue> {
    vec![PyValue::Int(1.into())]
}

/// `probe.store(root, template)`: a v3 workspace with one job, publisher, binding and
/// generation, the slot bound to 1.
fn v3_store(root: &Path) -> forge::Store {
    forge::store(root, &forge::small().template, &one(), w::FORMAT_V3)
}

/// The `setup` fixture, or None (the test returns) where the host's storage is not qualified.
fn setup(tag: &str) -> Option<forge::Store> {
    let root = forge::scratch(tag);
    forge::qualified(&root).then(|| v3_store(&root.join("workspace")))
}

/// A never-connected compiled owner of `binding` (`probe.pg_owner`) whose access names
/// `database`.
fn pg_owner(binding: &Arc<ExecutionBinding>, batch_rows: i64, database: &str) -> PostgresExecution {
    let access = Arc::new(ex::PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port: 9,
        database: database.to_owned(),
        user: "pietto_query".to_owned(),
        password: "pw".to_owned(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    });
    let premise = Arc::new(ex::PostgresDeploymentPremise {
        access: Arc::clone(&access),
        sources: binding.artifact.fields().sources().to_vec(),
        schemas: vec!["public".to_owned(), "pg_catalog".to_owned()],
        route: "postgres_rows".to_owned(),
        profile: "finite_pg_v1".to_owned(),
        basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
        verify: Verify::Trust,
    });
    let limits = ex::ExecutionLimits {
        batch_rows,
        seconds: 5.0,
        ..ex::ExecutionLimits::default()
    };
    let request = ex::prepare_compiled_execution(
        binding,
        pietto_exec::py::PostgresAccessOrMySQLAccess::PostgresAccess(access),
        "postgres_rows",
        Arc::new(limits),
        "stable",
        Some(premise),
        None,
        None,
        false,
        forge::supported(),
    )
    .expect("prepare_compiled_execution");
    PostgresExecution::new(request).expect("PostgresExecution")
}

/// The small template's checked row at `position` (`renamed = id`, `other`).
fn row(position: i64) -> Row {
    Row::Tuple(vec![Row::Int((position * 10).into()), Row::None])
}

/// `probe.capture(workspace, publisher, generation, binding, sizes, order=order, eof=eof)`:
/// checked chunks of `sizes` rows published in `order`; `eof` takes the owner's EOF (an empty
/// result stages its schema member there) and ends the capture; the attempt stays open.
fn capture(
    st: &forge::Store,
    sizes: &[i64],
    order: Option<&[usize]>,
    eof: bool,
) -> (CaptureSession, Vec<s::OperationResult>) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let database = format!("l5fp_jobs2_replay_{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let mut start = 0;
    let batches = (sizes.iter())
        .map(|&size| {
            let rows = (start..start + size).map(row).collect();
            start += size;
            rows
        })
        .collect();
    forge_seam::control(&database, batches);
    // Python's storage step ignores the owner's batch rows; a checked batch cannot.
    let batch_rows = sizes.iter().copied().fold(2, i64::max);
    let owner = forge_seam::controlled(pg_owner(&st.binding, batch_rows, &database));
    let attempt =
        s::open_attempt(&st.publisher, &st.generation, &st.binding, &op()).expect("open_attempt");
    let session =
        c::begin_capture(&st.publisher, &Arc::new(attempt), &owner, &op()).expect("begin_capture");
    let mut staged: Vec<_> = (sizes.iter())
        .map(|_| session.stage().expect("stage").expect("a chunk"))
        .collect();
    if eof {
        staged.extend(session.stage().expect("stage EOF"));
    }
    let order: Vec<usize> = order.map_or_else(|| (0..staged.len()).collect(), <[usize]>::to_vec);
    let results = (order.iter())
        .map(|&i| session.publish(&staged[i], &op()).expect("publish"))
        .collect();
    if eof {
        session.end(&op()).expect("end");
    }
    (session, results)
}

/// `probe.accept`'s arguments; `None` fields take the latest snapshot's checkpoint and
/// frontier, a new consumer and the build's trust.
struct Accept {
    checkpoint: Option<String>,
    consumer: Option<String>,
    scope: &'static str,
    extent: Option<i64>,
    purpose: String,
    route: &'static str,
    values: Vec<PyValue>,
    parameters: Option<IndexMap<String, PyValue>>,
    seconds: i64,
    batch_rows: i64,
    pin: Option<String>,
    producer: Option<String>,
    compatibility: Option<Vec<CompiledValue>>,
    /// `supported_compatibility()`.
    supported: Option<Vec<CompiledValue>>,
}

impl Default for Accept {
    fn default() -> Self {
        Self {
            checkpoint: None,
            consumer: None,
            scope: "complete_capture",
            extent: None,
            purpose: "s13-read".to_owned(),
            route: "postgres_rows",
            values: one(),
            parameters: None,
            seconds: 600,
            batch_rows: 4096,
            pin: None,
            producer: None,
            compatibility: None,
            supported: None,
        }
    }
}

/// `probe.accept(workspace, job, generation, built, **overrides)`.
fn accept_in(
    workspace: &w::Workspace,
    job: &str,
    generation: &str,
    o: Accept,
) -> JobResult<Arc<r::SavedReadAcceptance>> {
    let snapshot = c::checkpoint_snapshot(workspace, job, generation, None)?;
    let built = &forge::small().built;
    r::accept_saved_read(
        workspace,
        job,
        generation,
        &o.checkpoint.or(snapshot.checkpoint).expect("a checkpoint"),
        &o.consumer.unwrap_or_else(r::new_consumer),
        o.scope,
        o.extent.unwrap_or(snapshot.frontier),
        &o.purpose.as_str().into(),
        o.route,
        &o.values,
        o.pin.as_deref().unwrap_or(&built.pin),
        o.producer.as_deref().unwrap_or(&built.producer),
        o.compatibility.as_deref().unwrap_or(&built.compatibility),
        o.seconds,
        o.batch_rows,
        o.parameters.as_ref(),
        o.supported.as_deref().unwrap_or(forge::supported()),
    )
}

/// The test's `accept(x, **overrides)`.
fn accept(st: &forge::Store, o: Accept) -> JobResult<Arc<r::SavedReadAcceptance>> {
    accept_in(&st.workspace, &st.job, &st.generation, o)
}

/// The test's `registered(x, sizes, **overrides)`.
fn registered(
    st: &forge::Store,
    sizes: &[i64],
    o: Accept,
) -> (Arc<r::SavedReadAcceptance>, s::OperationResult) {
    capture(st, sizes, None, true);
    let acceptance = accept(st, o).expect("accept");
    let result =
        r::register_consumer(&st.publisher, &acceptance, &op(), None).expect("register_consumer");
    (acceptance, result)
}

fn open(st: &forge::Store, acceptance: &Arc<r::SavedReadAcceptance>) -> r::ReplaySession {
    r::open_replay(&st.publisher, acceptance, &op()).expect("open_replay")
}

/// `probe.issue(replay, rows)`: the next item, which must be an issued delivery.
fn issue(replay: &r::ReplaySession, rows: i64) -> Arc<r::Delivery> {
    match replay.next(rows, &op()).expect("next") {
        DeliveryOrSavedScopeEnd::Delivery(item) => item,
        DeliveryOrSavedScopeEnd::SavedScopeEnd(end) => panic!("not a delivery: {end:?}"),
    }
}

/// `probe.end(replay)`: the next item, which must be the saved-scope end.
fn end(replay: &r::ReplaySession) -> Arc<r::SavedScopeEnd> {
    match replay.next(1, &op()).expect("next") {
        DeliveryOrSavedScopeEnd::SavedScopeEnd(end) => end,
        DeliveryOrSavedScopeEnd::Delivery(item) => panic!("not the end: {item:?}"),
    }
}

/// `probe.drain(replay, rows)`: issue and acknowledge until the saved scope ends.
fn drain(replay: &r::ReplaySession, rows: i64) -> (Vec<(i64, i64)>, Arc<r::SavedScopeEnd>) {
    let mut extents = Vec::new();
    loop {
        match replay.next(rows, &op()).expect("next") {
            DeliveryOrSavedScopeEnd::SavedScopeEnd(end) => return (extents, end),
            DeliveryOrSavedScopeEnd::Delivery(item) => {
                extents.push((item.start, item.stop));
                replay.acknowledge(&item, &op()).expect("acknowledge");
            }
        }
    }
}

fn state(workspace: &w::Workspace, consumer: &str) -> r::ConsumerState {
    r::consumer_state(workspace, consumer).expect("consumer_state")
}

/// `[i[2:] for i in state.issued]`.
fn issued(state: &r::ConsumerState) -> Vec<(i64, i64, bool)> {
    (state.issued.iter())
        .map(|(_, _, start, stop, acknowledged)| (*start, *stop, *acknowledged))
        .collect()
}

fn store_error(code: &str) -> JobError {
    JobError::store(code)
}

/// `PRAGMA user_version` and the `sqlite_schema` rows of a workspace.
fn schema(workspace: &w::Workspace) -> (i64, Vec<w::SchemaRow>) {
    w::read(workspace, |c| {
        let version = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let mut statement =
            c.prepare("SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name")?;
        let rows = statement
            .query_map([], |r| (0..4).map(|i| r.get(i)).collect())?
            .collect::<Result<_, _>>()?;
        Ok((version, rows))
    })
    .expect("schema")
}

/// tests/test_jobs_saved_replay.py::test_v3_is_explicit_and_v1_v2_refuse_replay_unchanged
///
/// Python passes `None` for the acceptance of `register_consumer` and `open_replay`; Rust
/// takes a real one, here a v3 workspace's, and the v1/v2 refusal still comes first.
#[test]
fn test_v3_is_explicit_and_v1_v2_refuse_replay_unchanged() {
    let dir = forge::scratch("replay-v3-explicit");
    if !forge::qualified(&dir) {
        return;
    }
    let v3 = forge::create_workspace(&dir.join("v3"), w::DEFAULT_BUDGET, w::FORMAT_V3).unwrap();
    let envelope = std::fs::read_to_string(dir.join("v3").join("workspace.json")).unwrap();
    assert_eq!(
        envelope.trim_end(),
        format!(
            "{{\"budget\":{},\"database\":\"store.sqlite\",\"features\":[\"result-chunks\",\"saved-replay\"],\"format\":\"pietto.job-workspace.v3\",\"identity\":\"{}\"}}",
            w::DEFAULT_BUDGET,
            v3.identity
        )
    );
    let (version, rows) = schema(&v3);
    assert_eq!(version, 3);
    let expected = w::expected_schema(w::FORMAT_V3).unwrap();
    assert_eq!(rows, expected);
    let v2 = w::expected_schema(w::FORMAT_V2).unwrap();
    assert!(v2.iter().all(|row| expected.contains(row)) && v2.len() < expected.len());
    assert!(w::supports(&v3, "result-chunks") && w::supports(&v3, "saved-replay"));
    v3.close().unwrap();
    let mut names: Vec<_> = std::fs::read_dir(dir.join("v3"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "chunks",
            "locks",
            "staging",
            "store.sqlite",
            "workspace.json"
        ]
    );
    let source = v3_store(&dir.join("source"));
    capture(&source, &[2], None, true);
    let foreign = accept(&source, Accept::default()).unwrap();
    let built = &forge::small().built;
    for (format, version) in [(w::FORMAT, 1), (w::FORMAT_V2, 2)] {
        let root = dir.join(format!("v{version}"));
        let st = forge::store(&root, &forge::small().template, &one(), format);
        assert!(!w::supports(&st.workspace, "saved-replay"));
        raises_store(
            r::consumer_state(&st.workspace, &r::new_consumer()),
            "WORKSPACE_REPLAY_FORMAT",
        );
        raises_store(
            r::register_consumer(&st.publisher, &foreign, &op(), None),
            "WORKSPACE_REPLAY_FORMAT",
        );
        raises_store(
            r::open_replay(&st.publisher, &foreign, &op()),
            "WORKSPACE_REPLAY_FORMAT",
        );
        raises_store(
            r::accept_saved_read(
                &st.workspace,
                &st.job,
                &st.generation,
                &w::new_identity("ckp"),
                &r::new_consumer(),
                "committed_prefix",
                0,
                &"p".into(),
                "postgres_rows",
                &one(),
                &built.pin,
                &built.producer,
                &built.compatibility,
                60,
                1,
                None,
                forge::supported(),
            ),
            "WORKSPACE_REPLAY_FORMAT",
        );
        let (seen, rows) = schema(&st.workspace);
        assert_eq!(seen, version);
        assert_eq!(rows, w::expected_schema(format).unwrap());
        verify_store(&st.workspace).unwrap();
        st.publisher.close().unwrap();
        st.workspace.close().unwrap();
        assert!(tree(&root).keys().all(|name| !name.contains("consumer")));
    }
    source.publisher.close().unwrap();
    source.workspace.close().unwrap();
}

/// tests/test_jobs_saved_replay.py::test_a_runtime_without_v3_refuses_it_before_sqlite
///
/// Python removes v3 from this runtime's `VERSIONS` and forbids `_connect`; Rust's versions
/// are fixed (ruling Q2(a)): the same refusal of an envelope whose format this runtime does
/// not know is observed with a v3 workspace whose envelope names a later format, and no file
/// of the tree (the SQLite store included) changes.
#[test]
fn test_a_runtime_without_v3_refuses_it_before_sqlite() {
    let dir = forge::scratch("replay-without-v3");
    if !forge::qualified(&dir) {
        return;
    }
    let root = dir.join("v3");
    let workspace = forge::create_workspace(&root, w::DEFAULT_BUDGET, w::FORMAT_V3).unwrap();
    workspace.close().unwrap();
    let path = root.join("workspace.json");
    let envelope = std::fs::read_to_string(&path).unwrap();
    let unknown = rewritten(&envelope, "format", "\"pietto.job-workspace.v9\"");
    assert_ne!(unknown, envelope);
    std::fs::write(&path, unknown).unwrap();
    let before = snapshot(&root);
    raises_store(
        forge::open_workspace(root.to_str().unwrap(), &workspace.identity),
        "WORKSPACE_FORMAT",
    );
    assert_eq!(snapshot(&root), before);
    let other = dir.join("other");
    for bad in ["pietto.job-workspace.v9", "pietto.job-workspace.v3 "] {
        raises_store(
            forge::create_workspace(&other, w::DEFAULT_BUDGET, bad),
            "WORKSPACE_FORMAT",
        );
    }
    assert!(!other.exists());
}

/// tests/test_jobs_saved_replay.py::test_required_example_resumes_at_the_acknowledged_frontier
#[test]
fn test_required_example_resumes_at_the_acknowledged_frontier() {
    let Some(x) = setup("replay-required-example") else {
        return;
    };
    let (acceptance, result) = registered(&x, &[2, 2, 2, 1], Accept::default());
    assert_eq!((acceptance.extent, forge::int(&result, "extent")), (7, 7));
    let first = open(&x, &acceptance);
    let one = issue(&first, 2);
    assert_eq!((one.start, one.stop), (0, 2));
    assert_eq!(
        one.occurrences(),
        [(x.generation.clone(), 0), (x.generation.clone(), 1)]
    );
    first.acknowledge(&one, &op()).unwrap();
    let offered = issue(&first, 2);
    assert_eq!((offered.start, offered.stop, first.position()), (2, 4, 2));
    // Session A never acknowledges [2, 4); B starts at the committed frontier.
    let second = open(&x, &acceptance);
    assert_eq!((second.position(), second.ordinal, second.start), (2, 2, 2));
    raises_store(first.acknowledge(&offered, &op()), "REPLAY_SESSION_STALE");
    raises_store(second.acknowledge(&offered, &op()), "DELIVERY_FOREIGN");
    let (extents, done) = drain(&second, 3);
    assert_eq!(extents, [(2, 5), (5, 7)]);
    assert_eq!(
        (
            done.terminal.as_str(),
            done.acknowledged,
            done.extent,
            done.verified
        ),
        ("SAVED_SCOPE_EXHAUSTED", 7, 7, (2, 7))
    );
    assert_eq!(
        (
            done.scope.as_str(),
            done.observed_end,
            &done.holes[..],
            done.schema.is_none()
        ),
        ("complete_capture", Some(7), &[][..], true)
    );
    // Historical remote layers stay UNKNOWN after local success.
    let layer = |name: &str| {
        (done.layers.iter())
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
            .expect(name)
    };
    assert_eq!(layer("attempt_terminal"), Json::Null);
    for name in ["source", "transaction", "delivery"] {
        assert_eq!(layer(name), forge::str_json("UNKNOWN"));
    }
    let seen = state(&x.workspace, &acceptance.consumer);
    assert_eq!(
        (seen.position, &seen.acknowledged[..]),
        (7, &[(0, 2), (2, 5), (5, 7)][..])
    );
    assert_eq!(
        issued(&seen),
        [(0, 2, true), (2, 4, false), (2, 5, true), (5, 7, true)]
    );
    let sessions: Vec<_> = seen.sessions.iter().map(|ss| (ss.1, ss.2)).collect();
    assert_eq!(sessions, [(1, 0), (2, 2)]);
    let identities: std::collections::BTreeSet<_> = seen.issued.iter().map(|i| &i.0).collect();
    assert_eq!(identities.len(), 4);
    let third = open(&x, &acceptance);
    let late = end(&third);
    assert_eq!((late.acknowledged, late.verified), (7, (7, 7)));
    let summary = verify_store(&x.workspace).unwrap();
    assert_eq!(
        (
            summary["consumers"],
            summary["sessions"],
            summary["issuances"],
            summary["acknowledgements"]
        ),
        (1, 3, 4, 3)
    );
}

/// tests/test_jobs_saved_replay.py::test_reading_yielding_the_end_and_close_never_acknowledge
///
/// Python's `True` and `2.0` row counts are the `i64` 1 and 2 here.
#[test]
fn test_reading_yielding_the_end_and_close_never_acknowledge() {
    let Some(x) = setup("replay-reading") else {
        return;
    };
    let (acceptance, _) = registered(&x, &[2, 2], Accept::default());
    let replay = open(&x, &acceptance);
    let whole = issue(&replay, 4);
    assert_eq!((whole.start, whole.stop), (0, 4));
    raises_store(replay.next(1, &op()), "DELIVERY_PENDING");
    assert!(replay.position() == 0 && !whole.batch.lock().unwrap()._closed);
    replay.close();
    replay.close();
    raises_store(replay.next(1, &op()), "REPLAY_CLOSED");
    let seen = state(&x.workspace, &acceptance.consumer);
    assert_eq!((seen.position, issued(&seen)), (0, vec![(0, 4, false)]));
    let again = open(&x, &acceptance);
    let redelivered = issue(&again, 4);
    assert_eq!(redelivered.occurrences(), whole.occurrences());
    assert_ne!(redelivered.identity, whole.identity);
    assert_ne!(
        (&redelivered.session, &redelivered.operation),
        (&whole.session, &whole.operation)
    );
    for bad in [0, 4097, 1, 2] {
        raises_store(again.next(bad, &op()), "DELIVERY_PENDING");
    }
    again.acknowledge(&redelivered, &op()).unwrap();
    for bad in [0, 4097, 1] {
        assert!(matches!(
            again.next(bad, &op()).unwrap(),
            DeliveryOrSavedScopeEnd::SavedScopeEnd(_)
        ));
    }
    assert_eq!(state(&x.workspace, &acceptance.consumer).position, 4);
}

/// tests/test_jobs_saved_replay.py::test_row_bounds_are_checked_before_reading
///
/// Python's `True`, `2.0` and `None` row counts are excluded by the type (`rows: i64`).
#[test]
fn test_row_bounds_are_checked_before_reading() {
    let Some(x) = setup("replay-row-bounds") else {
        return;
    };
    let (acceptance, _) = registered(
        &x,
        &[2, 2],
        Accept {
            batch_rows: 3,
            ..Accept::default()
        },
    );
    let replay = open(&x, &acceptance);
    for bad in [0, 4] {
        raises_store(replay.next(bad, &op()), "REPLAY_ROWS");
    }
    assert!(state(&x.workspace, &acceptance.consumer).issued.is_empty());
}

/// tests/test_jobs_saved_replay.py::test_acknowledgement_replays_only_its_fact_and_rejects_others
///
/// `dataclasses.replace(second, ...)`: a delivery with `second`'s fields, one changed (the
/// acknowledged `first`, no longer pending, carries them; Python's `replay` back-reference is
/// the `session` identity).
#[test]
fn test_acknowledgement_replays_only_its_fact_and_rejects_others() {
    let Some(x) = setup("replay-acknowledgement") else {
        return;
    };
    let (acceptance, _) = registered(&x, &[2, 2, 2], Accept::default());
    let replay = open(&x, &acceptance);
    let first = issue(&replay, 2);
    let operation = op();
    let committed = replay.acknowledge(&first, &operation).unwrap();
    let again = replay.acknowledge(&first, &operation).unwrap();
    assert_eq!(committed.observation, "COMMITTED_THIS_CALL");
    assert_eq!(again.observation, "PREVIOUSLY_COMMITTED");
    assert_eq!(
        (again.sequence, &again.result),
        (committed.sequence, &committed.result)
    );
    raises_store(replay.acknowledge(&first, &op()), "DELIVERY_ACKNOWLEDGED");
    let second = issue(&replay, 2);
    let revision = x.publisher.revision.load(Ordering::SeqCst);
    raises_store(
        replay.acknowledge(&second, &operation),
        "OPERATION_CONFLICT",
    );
    let mut forged = Arc::try_unwrap(first).expect("first is no longer pending");
    let copy = |forged: &mut r::Delivery| {
        forged.identity.clone_from(&second.identity);
        forged.session.clone_from(&second.session);
        (forged.start, forged.stop) = (second.start, second.stop);
    };
    for (change, code) in [
        ("stop", "CONSUMER_PROGRESS"),
        ("start", "CONSUMER_PROGRESS"),
        ("replay", "DELIVERY_FOREIGN"),
        ("identity", "DELIVERY_FOREIGN"),
    ] {
        copy(&mut forged);
        match change {
            "stop" => forged.stop = 6,
            "start" => forged.start = 3,
            "replay" => forged.session = w::new_identity("rps"),
            _ => forged.identity = w::new_identity("dlv"),
        }
        raises_store(replay.acknowledge(&forged, &op()), code);
    }
    assert_eq!(x.publisher.revision.load(Ordering::SeqCst), revision);
    replay.acknowledge(&second, &op()).unwrap();
    assert_eq!(replay.position(), 4);
    verify_store(&x.workspace).unwrap();
}

/// tests/test_jobs_saved_replay.py::test_scope_modes_pin_the_exact_checkpoint
#[test]
fn test_scope_modes_pin_the_exact_checkpoint() {
    let Some(x) = setup("replay-scope-modes") else {
        return;
    };
    let (_session, results) = capture(&x, &[2, 2, 2], Some(&[0, 2, 1]), true);
    let held = forge::text(&results[1], "checkpoint");
    let frontiers: Vec<_> = results.iter().map(|p| forge::int(p, "frontier")).collect();
    assert_eq!(frontiers, [2, 2, 6]);
    let pinned = |scope, extent| Accept {
        checkpoint: Some(held.clone()),
        scope,
        extent: Some(extent),
        ..Accept::default()
    };
    raises_store(accept(&x, pinned("complete_capture", 2)), "CONSUMER_SCOPE");
    raises_store(
        accept(&x, pinned("committed_prefix", 6)),
        "ACCEPTANCE_EXTENT",
    );
    let prefix = accept(&x, pinned("committed_prefix", 2)).unwrap();
    r::register_consumer(&x.publisher, &prefix, &op(), None).unwrap();
    let (extents, done) = drain(&open(&x, &prefix), 3);
    assert_eq!(extents, [(0, 2)]);
    assert_eq!(
        (
            done.extent,
            done.scope.as_str(),
            &done.holes[..],
            done.observed_end
        ),
        (2, "committed_prefix", &[(2, 4)][..], Some(6))
    );
    let whole = accept(&x, Accept::default()).unwrap();
    assert_eq!(
        (&whole.checkpoint, whole.extent),
        (&forge::text(&results[2], "checkpoint"), 6)
    );
    r::register_consumer(&x.publisher, &whole, &op(), None).unwrap();
    let (extents, done) = drain(&open(&x, &whole), 4);
    assert!(extents == [(0, 4), (4, 6)] && done.holes.is_empty());
    assert_eq!(state(&x.workspace, &prefix.consumer).checkpoint, held);
}

/// tests/test_jobs_saved_replay.py::test_complete_capture_needs_recorded_eof_and_known_end
#[test]
fn test_complete_capture_needs_recorded_eof_and_known_end() {
    let Some(x) = setup("replay-complete-capture") else {
        return;
    };
    let (session, _results) = capture(&x, &[2], None, false);
    let extent = |extent| Accept {
        extent: Some(extent),
        ..Accept::default()
    };
    raises_store(accept(&x, extent(2)), "CONSUMER_SCOPE");
    let prefix = accept(
        &x,
        Accept {
            scope: "committed_prefix",
            ..extent(2)
        },
    )
    .unwrap();
    r::register_consumer(&x.publisher, &prefix, &op(), None).unwrap();
    session.owner.borrow_mut().close();
    session.end(&op()).unwrap(); // the real early close is not EOF
    raises_store(accept(&x, extent(2)), "CONSUMER_SCOPE");
    let (extents, done) = drain(&open(&x, &prefix), 2);
    assert!(extents == [(0, 2)] && done.observed_end == Some(2));
}

/// tests/test_jobs_saved_replay.py::test_empty_schema_differs_from_a_hole_at_zero
///
/// Python's ARROW_FREE_REPLAY_STEP marks the schema member it would decode; here the real
/// `_rebatch` decodes it and the end carries its schema.
#[test]
fn test_empty_schema_differs_from_a_hole_at_zero() {
    let dir = forge::scratch("replay-empty-schema");
    if !forge::qualified(&dir) {
        return;
    }
    let mut ends = std::collections::BTreeMap::new();
    for (name, sizes, order, eof) in [
        ("empty", &[][..], None, true),
        ("hole", &[2, 2][..], Some(&[1][..]), false),
    ] {
        let st = v3_store(&dir.join(name));
        capture(&st, sizes, order, eof);
        let scope = if name == "empty" {
            "complete_capture"
        } else {
            "committed_prefix"
        };
        if name == "hole" {
            raises_store(
                accept(
                    &st,
                    Accept {
                        extent: Some(0),
                        ..Accept::default()
                    },
                ),
                "CONSUMER_SCOPE",
            );
        }
        let acceptance = accept(
            &st,
            Accept {
                scope,
                extent: Some(0),
                ..Accept::default()
            },
        )
        .unwrap();
        r::register_consumer(&st.publisher, &acceptance, &op(), None).unwrap();
        let replay = open(&st, &acceptance);
        ends.insert(name, end(&replay));
        assert!(state(&st.workspace, &acceptance.consumer).issued.is_empty());
        verify_store(&st.workspace).unwrap();
        st.publisher.close().unwrap();
        st.workspace.close().unwrap();
    }
    let (empty, hole) = (&ends["empty"], &ends["hole"]);
    let schema = empty.schema.as_ref().expect("the schema member's schema");
    let fields: Vec<_> = schema.fields().iter().map(|f| f.name().as_str()).collect();
    assert!(fields.len() == 2 && hole.schema.is_none(), "{fields:?}");
    assert_eq!(
        (
            empty.extent,
            &empty.holes[..],
            empty.observed_end,
            empty.verified
        ),
        (0, &[][..], Some(0), (0, 0))
    );
    assert_eq!(
        (
            hole.extent,
            &hole.holes[..],
            hole.observed_end,
            hole.scope.as_str()
        ),
        (0, &[(0, 2)][..], None, "committed_prefix")
    );
}

/// tests/test_jobs_saved_replay.py::test_fresh_acceptance_rejects_every_wrong_correspondence
///
/// Excluded by the types: `values=None` (`&[PyValue]`), `batch_rows=True` (`i64`) and
/// `object.__new__(SavedReadAcceptance)` (private fields: only `accept_saved_read` makes one,
/// so no unknown acceptance exists). `copy.copy` and `pickle.dumps` both reach
/// `__reduce_ex__`; the foreign process is the forge seam's `forge(pid=...)`.
#[test]
fn test_fresh_acceptance_rejects_every_wrong_correspondence() {
    let Some(x) = setup("replay-fresh-acceptance") else {
        return;
    };
    capture(&x, &[2], None, true);
    let d = Accept::default;
    let values = |values| Accept { values, ..d() };
    let purpose = |purpose: &str| Accept {
        purpose: purpose.to_owned(),
        ..d()
    };
    let cases: Vec<(Accept, &str)> = vec![
        (
            Accept {
                pin: Some("0".repeat(64)),
                ..d()
            },
            "JOB_TRUST_INPUT",
        ),
        (
            Accept {
                producer: Some("pietto-other".to_owned()),
                ..d()
            },
            "JOB_TRUST_INPUT",
        ),
        (
            Accept {
                compatibility: Some(vec![CompiledValue::Str("x".to_owned())]),
                ..d()
            },
            "JOB_TRUST_INPUT",
        ),
        (
            Accept {
                route: "postgres_adbc",
                ..d()
            },
            "ACCEPTANCE_ROUTE",
        ),
        (values(vec![PyValue::Int(2.into())]), "BINDING_VECTOR"),
        (values(vec![PyValue::Bool(true)]), "BINDING_VECTOR"),
        (values(vec![PyValue::Float(1.0)]), "BINDING_VECTOR"),
        (values(vec![]), "BINDING_VECTOR"),
        (
            Accept {
                parameters: Some(IndexMap::from([("low".to_owned(), PyValue::Int(1.into()))])),
                ..d()
            },
            "BINDING_VECTOR",
        ),
        (Accept { seconds: 0, ..d() }, "ACCEPTANCE_BOUND"),
        (
            Accept {
                batch_rows: 0,
                ..d()
            },
            "ACCEPTANCE_BATCH_ROWS",
        ),
        (
            Accept {
                seconds: r::MAX_ACCEPTANCE_SECONDS + 1,
                ..d()
            },
            "ACCEPTANCE_BOUND",
        ),
        (
            Accept {
                batch_rows: 4097,
                ..d()
            },
            "ACCEPTANCE_BATCH_ROWS",
        ),
        (purpose(""), "ACCEPTANCE_PURPOSE"),
        (purpose("line\n"), "ACCEPTANCE_PURPOSE"),
        (purpose(&"x".repeat(257)), "ACCEPTANCE_PURPOSE"),
        (
            Accept {
                consumer: Some("csm-1".to_owned()),
                ..d()
            },
            "CONSUMER_IDENTITY",
        ),
        (
            Accept {
                scope: "latest",
                ..d()
            },
            "CONSUMER_SCOPE",
        ),
        (
            Accept {
                extent: Some(-1),
                ..d()
            },
            "CONSUMER_SCOPE",
        ),
        (
            Accept {
                checkpoint: Some(w::new_identity("ckp")),
                ..d()
            },
            "CHECKPOINT_UNKNOWN",
        ),
        (
            Accept {
                extent: Some(1),
                ..d()
            },
            "ACCEPTANCE_EXTENT",
        ),
    ];
    for (overrides, code) in cases {
        raises_store(accept(&x, overrides), code);
    }
    raises_store(
        accept(
            &x,
            Accept {
                supported: Some(vec![CompiledValue::Str("changed".to_owned())]),
                ..d()
            },
        ),
        "JOB_COMPATIBILITY",
    );
    let acceptance = accept(&x, d()).unwrap();
    for protocol in [2, 5] {
        raises_store(acceptance.__reduce_ex__(protocol), "ACCEPTANCE_COPY");
    }
    let mut foreign = accept(&x, d()).unwrap();
    let pid = rustix::process::Pid::from_raw(1).expect("pid 1");
    Arc::get_mut(&mut foreign)
        .expect("one holder")
        .forge(None, Some(pid));
    raises_store(
        r::register_consumer(&x.publisher, &foreign, &op(), None),
        "ACCEPTANCE_FOREIGN_PROCESS",
    );
    let other_job = forge::text(
        &s::register_job(&x.workspace, &forge::small().template, &op()).unwrap(),
        "job",
    );
    let other = s::claim_publisher(&x.workspace, &other_job, &op()).unwrap();
    raises_store(
        r::register_consumer(&other, &acceptance, &op(), None),
        "ACCEPTANCE_SUBJECT",
    );
    other.close().unwrap();
    r::register_consumer(&x.publisher, &acceptance, &op(), None).unwrap();
    let stranger = accept(&x, d()).unwrap();
    raises_store(
        r::open_replay(&x.publisher, &stranger, &op()),
        "CONSUMER_UNKNOWN",
    );
    for changed in [
        purpose("audit"),
        Accept {
            scope: "committed_prefix",
            ..d()
        },
    ] {
        let changed = accept(
            &x,
            Accept {
                consumer: Some(acceptance.consumer.clone()),
                ..changed
            },
        )
        .unwrap();
        raises_store(
            r::open_replay(&x.publisher, &changed, &op()),
            "ACCEPTANCE_SUBJECT",
        );
    }
    let seen = state(&x.workspace, &acceptance.consumer);
    assert!(seen.sessions.is_empty() && seen.issued.is_empty() && seen.position == 0);
    assert_eq!(verify_store(&x.workspace).unwrap()["consumers"], 1);
}

/// tests/test_jobs_saved_replay.py::test_validity_is_bounded_by_wall_and_monotonic_clocks
///
/// Python's clocks are the test-only `r::WALL` and `r::MONOTONIC_SHIFT` (moved by the same
/// steps). Its `not_after=True` and `2.0e9` are excluded by the type (`Option<i64>`).
#[test]
fn test_validity_is_bounded_by_wall_and_monotonic_clocks() {
    let Some(x) = setup("replay-validity") else {
        return;
    };
    let wall = 2_000_000_000.0;
    r::WALL.set(Some(wall));
    let step = |wall: f64, mono: f64| {
        r::WALL.set(Some(wall));
        r::MONOTONIC_SHIFT.set(r::MONOTONIC_SHIFT.get() + mono);
    };
    capture(&x, &[2, 2], None, true);
    let sixty = || Accept {
        seconds: 60,
        ..Accept::default()
    };
    let acceptance = accept(&x, sixty()).unwrap();
    for bad in [wall as i64, 1, -5] {
        raises_store(
            r::register_consumer(&x.publisher, &acceptance, &op(), Some(bad)),
            "CONSUMER_EXPIRED",
        );
    }
    let limit = wall as i64 + 3600;
    r::register_consumer(&x.publisher, &acceptance, &op(), Some(limit)).unwrap();
    let replay = open(&x, &acceptance);
    let item = issue(&replay, 2);
    // A wall-clock rollback cannot lengthen the accepted session.
    step(wall - 10_000.0, 61.0);
    raises_store(replay.acknowledge(&item, &op()), "ACCEPTANCE_EXPIRED");
    raises_store(
        r::open_replay(&x.publisher, &acceptance, &op()),
        "ACCEPTANCE_EXPIRED",
    );
    let fresh = accept(
        &x,
        Accept {
            consumer: Some(acceptance.consumer.clone()),
            ..sixty()
        },
    )
    .unwrap();
    // A forward wall jump also ends it although little real time passed.
    step(wall - 10_000.0 + 61.0, 1.0);
    raises_store(
        r::open_replay(&x.publisher, &fresh, &op()),
        "ACCEPTANCE_EXPIRED",
    );
    step(limit as f64, 0.0);
    let late = accept(
        &x,
        Accept {
            consumer: Some(acceptance.consumer.clone()),
            ..Accept::default()
        },
    )
    .unwrap();
    raises_store(
        r::open_replay(&x.publisher, &late, &op()),
        "CONSUMER_EXPIRED",
    );
    let seen = state(&x.workspace, &acceptance.consumer);
    assert_eq!((seen.position, seen.not_after), (0, Some(limit)));
    assert_eq!(issued(&seen), [(0, 2, false)]);
}

/// tests/test_jobs_saved_replay.py::test_authority_changes_refuse_new_reads_and_progress
///
/// The `decode_offer` phase triggers the event inside the test-only `r::HOOK` after the real
/// decode (Python wraps `_rebatch`); `expire` is `r::MONOTONIC_SHIFT` at infinity.
#[test]
fn test_authority_changes_refuse_new_reads_and_progress() {
    for event in ["cancel", "release", "expire"] {
        for phase in ["before_open", "decode_offer", "offer_ack"] {
            let Some(x) = setup("replay-authority") else {
                return;
            };
            r::MONOTONIC_SHIFT.set(0.0);
            let (acceptance, result) = registered(&x, &[2, 2], Accept::default());
            let code = match event {
                "cancel" => "JOB_STATE",
                "release" => "CONSUMER_RELEASED",
                _ => "ACCEPTANCE_EXPIRED",
            };
            let retention = forge::text(&result, "retention");
            let (publisher, held) = (Arc::clone(&x.publisher), retention.clone());
            let trigger = move || match event {
                "cancel" => {
                    s::cancel_job(&publisher, &op()).unwrap();
                }
                "release" => {
                    c::release_retention(&publisher, &held, &op()).unwrap();
                }
                _ => r::MONOTONIC_SHIFT.set(f64::INFINITY),
            };
            let referenced = forge::files(&x.workspace, "referenced");
            match phase {
                "before_open" => {
                    trigger();
                    raises_store(r::open_replay(&x.publisher, &acceptance, &op()), code);
                }
                "decode_offer" => {
                    let replay = open(&x, &acceptance);
                    let mut trigger = Some(trigger);
                    r::HOOK.with(|h| {
                        *h.borrow_mut() = Some(Box::new(move |step| {
                            if step == "rebatch" {
                                trigger.take().expect("one decode")();
                            }
                            Ok(())
                        }));
                    });
                    raises_store(replay.next(2, &op()), code);
                    r::HOOK.with(|h| h.borrow_mut().take());
                }
                _ => {
                    let replay = open(&x, &acceptance);
                    let item = issue(&replay, 2);
                    trigger();
                    raises_store(replay.acknowledge(&item, &op()), code);
                    // Data already handed to the caller cannot be revoked from its memory.
                    assert!(!item.batch.lock().unwrap()._closed);
                }
            }
            let seen = state(&x.workspace, &acceptance.consumer);
            assert!(seen.position == 0 && seen.acknowledged.is_empty());
            assert_eq!(seen.issued.len(), usize::from(phase == "offer_ack"));
            assert_eq!(seen.released, event == "release", "{event} {phase}");
            // Control and observations stay truthful; nothing is collected or deleted.
            if event != "release" {
                c::release_retention(&x.publisher, &retention, &op()).unwrap();
            }
            assert_eq!(forge::files(&x.workspace, "referenced"), referenced);
            verify_store(&x.workspace).unwrap();
        }
    }
}

/// tests/test_jobs_saved_replay.py::test_stale_publisher_and_superseded_session_cannot_advance
#[test]
fn test_stale_publisher_and_superseded_session_cannot_advance() {
    let Some(x) = setup("replay-stale-publisher") else {
        return;
    };
    let (acceptance, _) = registered(&x, &[2, 2, 2], Accept::default());
    let replay = open(&x, &acceptance);
    let item = issue(&replay, 2);
    let newer = open(&x, &acceptance);
    raises_store(replay.acknowledge(&item, &op()), "REPLAY_SESSION_STALE");
    // The lock is lost while the handle still exists.
    drop(x.publisher._fd.lock().unwrap().take());
    let handle = forge::open_workspace(&x.workspace.root, &x.workspace.identity).unwrap();
    let other = s::claim_publisher(&handle, &x.job, &op()).unwrap();
    raises_store(newer.next(2, &op()), "PUBLISHER_STALE");
    raises_store(
        r::open_replay(&x.publisher, &acceptance, &op()),
        "PUBLISHER_STALE",
    );
    let fresh = accept_in(
        &handle,
        &x.job,
        &x.generation,
        Accept {
            consumer: Some(acceptance.consumer.clone()),
            ..Accept::default()
        },
    )
    .unwrap();
    let latest = r::open_replay(&other, &fresh, &op()).unwrap();
    assert_eq!((latest.position(), latest.ordinal), (0, 3));
    let (extents, done) = drain(&latest, 4);
    assert!(extents == [(0, 4), (4, 6)] && done.acknowledged == 6);
    verify_store(&handle).unwrap();
    other.close().unwrap();
    x.publisher._closed.store(true, Ordering::SeqCst);
    handle.close().unwrap();
}

/// tests/test_jobs_saved_replay.py::test_ambiguous_commit_leaves_zero_or_one_queryable_effect
#[test]
fn test_ambiguous_commit_leaves_zero_or_one_queryable_effect() {
    for call in ["issue", "acknowledge"] {
        for injection in ["before_commit", "after_commit"] {
            let Some(x) = setup("replay-ambiguous") else {
                return;
            };
            let (acceptance, _) = registered(&x, &[2, 2], Accept::default());
            let replay = open(&x, &acceptance);
            let item = (call == "acknowledge").then(|| issue(&replay, 2));
            let attempt = |operation: &str| match &item {
                None => replay.next(2, operation).map(|_| ()),
                Some(item) => replay.acknowledge(item, operation).map(|_| ()),
            };
            let operation = op();
            w::COMMIT_FAULT.set(Some(injection == "after_commit"));
            let failed = attempt(&operation);
            w::COMMIT_FAULT.set(None);
            raises_store(failed, "STORE_COMMIT_UNKNOWN");
            raises_store(attempt(&op()), "WORKSPACE_RETIRED");
            x.publisher.close().unwrap();
            let fresh = forge::open_workspace(&x.workspace.root, &x.workspace.identity).unwrap();
            let committed = injection == "after_commit";
            let found = s::query_operation(&fresh, &operation, None, None).unwrap();
            assert_eq!(found.is_some(), committed, "{call} {injection}");
            let seen = state(&fresh, &acceptance.consumer);
            if item.is_none() {
                assert!(seen.issued.len() == usize::from(committed) && seen.position == 0);
            } else {
                assert_eq!(seen.position, if committed { 2 } else { 0 });
                assert!(found.is_none_or(|found| forge::int(&found, "position") == 2));
            }
            let publisher = s::claim_publisher(&fresh, &x.job, &op()).unwrap();
            let again = accept_in(
                &fresh,
                &x.job,
                &x.generation,
                Accept {
                    consumer: Some(acceptance.consumer.clone()),
                    ..Accept::default()
                },
            )
            .unwrap();
            let resumed = r::open_replay(&publisher, &again, &op()).unwrap();
            assert_eq!(resumed.position(), seen.position);
            let (extents, done) = drain(&resumed, 2);
            assert!(done.acknowledged == 4 && extents[0].0 == seen.position);
            verify_store(&fresh).unwrap();
            publisher.close().unwrap();
            fresh.close().unwrap();
        }
    }
}

/// tests/test_jobs_saved_replay.py::test_busy_capacity_cleanup_and_close_failures_keep_state
///
/// Python's blocker is a second SQLite connection of this process holding `BEGIN IMMEDIATE`
/// (admitted first, R-W9-39; the kit's 5 s busy timeout instead of 0.2 s). Its
/// `accounted_bytes` patch is the test-only `w::ACCOUNTED`; its `_Connection` ROLLBACK and
/// close faults and its `_reached` raise are the `w::fault` points `rollback`, `close` and
/// `reached`. Python's note "rollback failed; workspace retired" has no Rust carrier: the
/// primary error comes back and the handle is retired.
#[test]
fn test_busy_capacity_cleanup_and_close_failures_keep_state() {
    let Some(x) = setup("replay-busy-capacity") else {
        return;
    };
    let (acceptance, result) = registered(&x, &[2, 2], Accept::default());
    let replay = open(&x, &acceptance);
    let root = x.workspace.root.clone();
    {
        let path = format!("{root}/store.sqlite");
        let held = pietto_drivers::in_process::admit(Path::new(&path)).expect("admit");
        let blocker = rusqlite::Connection::open(&path).expect("open");
        blocker
            .execute_batch("BEGIN IMMEDIATE")
            .expect("BEGIN IMMEDIATE");
        raises_store(replay.next(2, &op()), "STORE_BUSY");
        blocker.execute_batch("ROLLBACK").expect("ROLLBACK");
        drop(blocker);
        drop(held);
    }
    // Injected capacity: data admission keeps the control reserve.
    w::ACCOUNTED.set(Some(x.workspace.budget - w::CONTROL_RESERVE));
    let budget = replay.next(2, &op()).map(|_| ());
    let scope = forge::scope(&[("purpose", forge::str_json("control"))]);
    let held = c::retain_checkpoint(&x.publisher, &x.generation, &scope, &op(), None);
    w::ACCOUNTED.set(None);
    raises_store(budget, "WORKSPACE_BUDGET");
    let held = held
        .expect("retain_checkpoint")
        .retention
        .expect("retention");
    assert!(state(&x.workspace, &acceptance.consumer).issued.is_empty());
    let item = issue(&replay, 2);
    w::fault::install("rollback", &root, |_| {
        Some(store_error("injected ROLLBACK"))
    });
    w::fault::install("reached", &root, |_| {
        Some(JobError::Py(pyvalue::PyError {
            kind: pyvalue::PyErrorKind::ValueError,
            message: "primary".to_owned(),
        }))
    });
    let raised = replay.acknowledge(&item, &op());
    w::fault::clear(&root);
    assert!(
        matches!(&raised, Err(JobError::Py(e)) if e.message == "primary"),
        "{raised:?}"
    );
    assert!(x.workspace._retired());
    x.publisher.close().expect("publisher close");
    x.workspace.close().expect("workspace close");
    let again = forge::open_workspace(&root, &x.workspace.identity).expect("open");
    let seen = state(&again, &acceptance.consumer);
    assert!(seen.position == 0 && issued(&seen) == [(0, 2, false)]);
    let later = s::claim_publisher(&again, &x.job, &op()).expect("claim_publisher");
    c::release_retention(&later, &held, &op()).expect("release_retention");
    later.close().expect("later close");
    verify_store(&again).expect("verify_store");
    w::fault::install("close", &root, |_| Some(store_error("injected close")));
    let closed = again.close();
    w::fault::clear(&root);
    raises_store(closed, "STORE_CLOSE");
    let last = forge::open_workspace(&root, &x.workspace.identity).expect("open");
    assert!(!state(&last, &acceptance.consumer).released);
    assert_ne!(forge::text(&result, "retention"), held);
    last.close().expect("close");
}

/// tests/test_jobs_saved_replay.py::test_decode_failure_issues_nothing_and_keeps_the_session
///
/// Python replaces `_rebatch` with a CHUNK_DIGEST raise; here the test-only `r::HOOK` raises
/// it at the end of the real decode.
#[test]
fn test_decode_failure_issues_nothing_and_keeps_the_session() {
    let Some(x) = setup("replay-decode-failure") else {
        return;
    };
    let (acceptance, _) = registered(&x, &[2, 2], Accept::default());
    let replay = open(&x, &acceptance);
    r::HOOK.with(|h| *h.borrow_mut() = Some(Box::new(|_| Err(store_error("CHUNK_DIGEST")))));
    raises_store(replay.next(2, &op()), "CHUNK_DIGEST");
    r::HOOK.with(|h| h.borrow_mut().take());
    assert_eq!(replay.position(), 0);
    assert!(state(&x.workspace, &acceptance.consumer).issued.is_empty());
    let (extents, done) = drain(&replay, 2);
    assert!(extents == [(0, 2), (2, 4)] && done.verified == (0, 4));
}

/// tests/test_jobs_saved_replay.py::test_registration_is_atomic_replayable_and_protects_the_checkpoint
///
/// Python's `_covered` raise is the test-only `r::HOOK` at `covered`.
#[test]
fn test_registration_is_atomic_replayable_and_protects_the_checkpoint() {
    let Some(x) = setup("replay-registration") else {
        return;
    };
    capture(&x, &[2, 2], None, true);
    let acceptance = accept(&x, Accept::default()).unwrap();
    let retentions = verify_store(&x.workspace).unwrap()["retentions"];
    r::HOOK.with(|h| {
        *h.borrow_mut() = Some(Box::new(|step| {
            if step == "covered" {
                Err(store_error("INJECTED"))
            } else {
                Ok(())
            }
        }));
    });
    let injected = r::register_consumer(&x.publisher, &acceptance, &op(), None);
    r::HOOK.with(|h| h.borrow_mut().take());
    raises_store(injected, "INJECTED");
    assert_eq!(
        verify_store(&x.workspace).unwrap()["retentions"],
        retentions
    );
    let operation = op();
    let first = r::register_consumer(&x.publisher, &acceptance, &operation, None).unwrap();
    let again = r::register_consumer(&x.publisher, &acceptance, &operation, None).unwrap();
    assert_eq!(again.observation, "PREVIOUSLY_COMMITTED");
    assert_eq!(again.result, first.result);
    raises_store(
        r::register_consumer(&x.publisher, &acceptance, &op(), None),
        "CONSUMER_EXISTS",
    );
    let snapshot = c::checkpoint_snapshot(&x.workspace, &x.job, &x.generation, None).unwrap();
    let protected = c::protected_chunks(&x.workspace, &x.job).unwrap();
    assert!(
        snapshot
            .members
            .iter()
            .all(|m| protected.contains(&m.chunk))
    );
    let seen = state(&x.workspace, &acceptance.consumer);
    assert_eq!(
        (&seen.retention, seen.extent, seen.position),
        (&forge::text(&first, "retention"), 4, 0)
    );
    assert_eq!(
        (&seen.binding, seen.purpose.as_str(), seen.scope.as_str()),
        (&snapshot.binding, "s13-read", "complete_capture")
    );
    s::cancel_job(&x.publisher, &op()).unwrap();
    let late = accept(&x, Accept::default());
    raises_store(
        late.and_then(|late| r::register_consumer(&x.publisher, &late, &op(), None)),
        "JOB_STATE",
    );
    assert_eq!(
        verify_store(&x.workspace).unwrap()["retentions"],
        retentions + 1
    );
}

/// tests/test_jobs_saved_replay.py::test_independent_history_replay_rejects_cursor_damage
#[test]
fn test_independent_history_replay_rejects_cursor_damage() {
    for (damage, category) in [
        ("session_ordinal", "SESSION_HISTORY"),
        ("session_position", "SESSION_HISTORY"),
        ("issuance_epoch", "ISSUANCE_HISTORY"),
        ("consumer_extent", "CONSUMER_HISTORY"),
        ("consumer_scope", "CONSUMER_HISTORY"),
        ("forged_ack", "REPLAY_ROWS"),
        ("deleted_ack", "ACK_HISTORY"),
        ("gap", "INTEGRITY"),
    ] {
        let Some(x) = setup("replay-history-damage") else {
            return;
        };
        let (acceptance, _) = registered(&x, &[2, 2, 2], Accept::default());
        let replay = open(&x, &acceptance);
        let first = issue(&replay, 2);
        replay.acknowledge(&first, &op()).unwrap();
        replay.next(2, &op()).unwrap(); // issued, never acknowledged
        verify_store(&x.workspace).unwrap();
        let consumer = &acceptance.consumer;
        let epoch = x.publisher.epoch;
        let connection = x.workspace.r#use().unwrap();
        connection
            .execute_batch("PRAGMA foreign_keys = OFF")
            .unwrap();
        let (pending, session): (String, String) = connection
            .query_row(
                "SELECT identity, session FROM issuance WHERE start = 2",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let run = |sql: &str, parameters: &[&dyn rusqlite::ToSql]| {
            connection.execute(sql, parameters).unwrap();
        };
        match damage {
            "session_ordinal" => run("UPDATE replay_session SET ordinal = 5", &[]),
            "session_position" => run("UPDATE replay_session SET position = 1", &[]),
            "issuance_epoch" => run("UPDATE issuance SET publisher_epoch = 9", &[]),
            "consumer_extent" => run("UPDATE consumer SET extent = 4", &[]),
            "consumer_scope" => run("UPDATE consumer SET scope = 'committed_prefix'", &[]),
            "forged_ack" => run(
                "INSERT INTO acknowledgement VALUES (?, ?, ?, 2, 4, 2, ?)",
                &[&pending, consumer, &session, &epoch],
            ),
            "deleted_ack" => run("DELETE FROM acknowledgement", &[]),
            _ => {
                run(
                    "INSERT INTO issuance VALUES (?, ?, ?, 9, 4, 6, ?)",
                    &[&w::new_identity("dlv"), consumer, &session, &epoch],
                );
                run(
                    "INSERT INTO acknowledgement SELECT identity, consumer, session, 4, 6, 4, publisher_epoch FROM issuance WHERE ordinal = 9",
                    &[],
                );
            }
        }
        connection
            .execute_batch("PRAGMA foreign_keys = ON")
            .unwrap();
        drop(connection);
        raises_store(
            verify_store(&x.workspace),
            &format!("STORE_INVARIANT_{category}"),
        );
        if damage == "gap" {
            // The product's own derivation refuses a cursor gap as well.
            raises_store(
                r::consumer_state(&x.workspace, consumer),
                "CONSUMER_PROGRESS",
            );
            raises_store(
                r::open_replay(&x.publisher, &acceptance, &op()),
                "CONSUMER_PROGRESS",
            );
        }
    }
}

/// `probe.store(root, template, (), parameters=parameters)`: a v3 store whose binding names
/// the template's header values.
fn parameter_store(
    root: &Path,
    template: &Arc<ExecutionTemplate>,
    parameters: &IndexMap<String, PyValue>,
) -> forge::Store {
    let workspace = forge::create_workspace(root, w::DEFAULT_BUDGET, w::FORMAT_V3).unwrap();
    let job = forge::text(
        &s::register_job(&workspace, template, &op()).unwrap(),
        "job",
    );
    let publisher = s::claim_publisher(&workspace, &job, &op()).unwrap();
    let named = named_values(template, Some(parameters)).expect("named_values");
    let binding = bind_values(template, &[], Some(&named)).expect("bind_values");
    let record = forge::text(
        &s::register_binding(&publisher, &binding, &op()).unwrap(),
        "binding",
    );
    let generation = forge::generation(&publisher, &record, &binding);
    forge::Store {
        workspace,
        job,
        publisher,
        binding,
        record,
        generation,
    }
}

/// `probe.accept(workspace, job, generation, compiled, values=(), parameters=parameters)`.
fn accept_parameters(
    st: &forge::Store,
    built: &forge::Built,
    parameters: Option<IndexMap<String, PyValue>>,
) -> JobResult<Arc<r::SavedReadAcceptance>> {
    let trust = Accept {
        values: Vec::new(),
        parameters,
        pin: Some(built.built.pin.clone()),
        producer: Some(built.built.producer.clone()),
        compatibility: Some(built.built.compatibility.clone()),
        ..Accept::default()
    };
    accept(st, trust)
}

/// `{**saved, name: value}` (None removes `name`).
fn restating(
    saved: &IndexMap<String, PyValue>,
    name: &str,
    value: Option<PyValue>,
) -> IndexMap<String, PyValue> {
    let mut stated = saved.clone();
    match value {
        Some(value) => stated.insert(name.to_owned(), value),
        None => stated.shift_remove(name),
    };
    stated
}

/// tests/test_jobs_saved_replay.py::test_r1_restates_saved_parameters_one_by_one_with_the_same_type
#[test]
fn test_r1_restates_saved_parameters_one_by_one_with_the_same_type() {
    let dir = forge::scratch("replay-r1-parameters");
    if !forge::qualified(&dir) {
        return;
    }
    let built = forge::compiled_template(forge::PARAMETER_SOURCE);
    let saved = forge::saved_parameters();
    let st = parameter_store(&dir.join("workspace"), &built.template, &saved);
    capture(&st, &[2], None, true);
    let acceptance = accept_parameters(&st, &built, Some(saved.clone())).expect("accept");
    assert_eq!(acceptance.job, st.job);
    let int = |i: i64| PyValue::Int(i.into());
    let refused = [
        Some(restating(&saved, "low", Some(int(2)))),
        Some(restating(&saved, "low", Some(PyValue::Bool(true)))),
        Some(restating(&saved, "scale", Some(PyValue::Float(0.0)))),
        Some(restating(&saved, "note", Some(PyValue::Str("".into())))),
        Some(restating(&saved, "flag", Some(int(1)))),
        Some(restating(&saved, "flag", Some(PyValue::None))),
        Some(restating(&saved, "note", None)),
        Some(restating(&saved, "extra", Some(int(1)))),
        None,
    ];
    for parameters in refused {
        let result = accept_parameters(&st, &built, parameters.clone());
        assert!(
            matches!(&result, Err(JobError::Store(e)) if e.0 == "BINDING_VECTOR"),
            "{parameters:?}: {result:?}"
        );
    }
    verify_store(&st.workspace).unwrap();
    st.publisher.close().unwrap();
    st.workspace.close().unwrap();
}

/// tests/test_jobs_saved_replay.py::test_r1_and_verified_export_restate_typed_parameters_by_value
#[test]
fn test_r1_and_verified_export_restate_typed_parameters_by_value() {
    use crate::_project::project_public_verified_export::open_verified_export;

    let dir = forge::scratch("replay-r1-typed");
    if !forge::qualified(&dir) {
        return;
    }
    let built = forge::compiled_template(forge::TYPED_PARAMETER_SOURCE);
    let saved = forge::typed_parameters();
    let st = parameter_store(&dir.join("workspace"), &built.template, &saved);
    capture(&st, &[2], None, true);
    let decimal = |text: &str| {
        let value = pyvalue::decimal::PyDecimal::from_literal(text).expect("Decimal");
        PyValue::Decimal(DecimalValue::Finite(value))
    };
    let shorter = restating(&saved, "amount", Some(decimal("-12.5")));
    for stated in [saved.clone(), shorter.clone()] {
        let acceptance = accept_parameters(&st, &built, Some(stated)).expect("accept");
        assert_eq!(acceptance.job, st.job);
    }
    let day = Date::new(2024, 2, 29).expect("date");
    let midnight = Datetime {
        date: day,
        hour: 0,
        minute: 0,
        second: 0,
        microsecond: 0,
        utcoffset: None,
    };
    let PyValue::Datetime(at) = &saved["at"] else {
        panic!("at")
    };
    let later = Datetime {
        microsecond: 601,
        ..*at
    };
    let refused = [
        restating(&saved, "amount", Some(decimal("-12.51"))),
        restating(&saved, "day", Some(PyValue::Datetime(midnight))),
        restating(&saved, "at", Some(PyValue::Datetime(later))),
        restating(
            &saved,
            "key",
            Some(PyValue::Str("12345678-1234-5678-1234-567812345678".into())),
        ),
        restating(&saved, "key", Some(PyValue::None)),
    ];
    for parameters in &refused {
        let result = accept_parameters(&st, &built, Some(parameters.clone()));
        assert!(
            matches!(&result, Err(JobError::Store(e)) if e.0 == "BINDING_VECTOR"),
            "{parameters:?}: {result:?}"
        );
    }
    let snapshot = c::checkpoint_snapshot(&st.workspace, &st.job, &st.generation, None).unwrap();
    let checkpoint = snapshot.checkpoint.expect("a checkpoint");
    let export = |parameters: &IndexMap<String, PyValue>| {
        open_verified_export(
            &st.workspace,
            &st.job,
            &st.generation,
            &checkpoint,
            "complete_capture",
            snapshot.frontier,
            &"s09-export".into(),
            "postgres_rows",
            &[],
            &built.built.pin,
            &built.built.producer,
            &built.built.compatibility,
            600,
            4096,
            Some(parameters),
            forge::supported(),
        )
    };
    for parameters in &refused {
        let result = export(parameters);
        assert!(
            matches!(&result, Err(JobError::Store(e)) if e.0 == "BINDING_VECTOR"),
            "{parameters:?}"
        );
    }
    let (acceptance, reader) = export(&shorter).expect("open_verified_export");
    assert!(acceptance.job == st.job && reader.snapshot.generation == st.generation);
    reader.close();
    verify_store(&st.workspace).unwrap();
    st.publisher.close().unwrap();
    st.workspace.close().unwrap();
}
