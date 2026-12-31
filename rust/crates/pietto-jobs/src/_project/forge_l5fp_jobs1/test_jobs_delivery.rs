//! `tests/test_jobs_delivery.py` (base `c32efdd`): S15 cooperative delivery on v5. Saved inputs
//! are real checked Arrow captures (the lane's `Synthetic` owner), so delivery's real
//! `_payloads` builds each sink row where Python installs ARROW_FREE_PAYLOAD_STEP; the owner's
//! row at position `p` is `(p * 10, None)`, the values of Python's `synthetic_row(p)`.
// `accept_sink` and `bridge` take an `Arc` of the single-thread sink and replay handles.
#![allow(clippy::arc_with_non_send_sync)]

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_plan::_project::project_sql_emission_parameters::PyValue;

use super::forge::{self, raises_store, verify_store};
use super::{Accept, capture_more, issue as s13_issue, s13_accept, small_store};
use crate::_project::project_job_capture::{self as c, CaptureSession};
use crate::_project::project_job_delivery as d;
use crate::_project::project_job_replay as r;
use crate::_project::project_job_sink as k;
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace::{self as w, JobResult};
use crate::py::IssuedOrWaiting;

/// The `setup` fixture: a v5 store, a reference sink beside it and the output's layout.
struct X {
    st: forge::Store,
    sink: Arc<k::Sink>,
    layout: String,
}

fn setup(tag: &str) -> X {
    let st = small_store(tag, w::FORMAT_V5);
    let root = std::path::Path::new(&st.workspace.root)
        .parent()
        .expect("scratch")
        .to_path_buf();
    let sink = sink(&root.join("sink"), "s15.reference", 1, 86400);
    let (output, refinement, _program) =
        pietto_exec::_project::project_execution::compiled_output(&st.binding, forge::supported())
            .expect("compiled_output");
    let layout = d::layout(&output, refinement.as_deref()).expect("layout");
    X { st, sink, layout }
}

/// `probe.sink(root, namespace=..., epoch=..., seconds=...)`.
pub(super) fn sink(
    root: &std::path::Path,
    namespace: &str,
    epoch: i128,
    seconds: i64,
) -> Arc<k::Sink> {
    Arc::new(forge::create_sink(root, namespace, epoch, seconds).expect("create_sink"))
}

/// `probe.synthetic_row(position, salt)`.
fn synthetic_row(position: i64, salt: i64) -> String {
    format!(
        "{{\"coordinates\":null,\"values\":[[\"int\",{}],[\"NoneType\",null]]}}",
        position * 10 + salt
    )
}

/// `effect(x, position, payload)`.
fn effect(x: &X, position: i64, payload: Option<String>) -> k::SinkEffect {
    k::SinkEffect {
        sink: x.sink.identity.clone(),
        namespace: x.sink.namespace.clone(),
        epoch: x.sink.epoch,
        retention: x.sink.retention.clone(),
        workspace: x.st.workspace.identity.clone(),
        generation: x.st.generation.clone(),
        position,
        layout: x.layout.clone(),
        payload: payload.unwrap_or_else(|| synthetic_row(position, 0)),
    }
}

/// `probe.effects(handle)`: (position, digest, commit, sequence) of every sink row.
pub(super) fn effects(handle: &k::Sink) -> Vec<(i64, String, String, i64)> {
    let connection = handle.r#use().expect("use");
    let mut statement = connection
        .prepare(
            "SELECT position, digest, commit_identity, sequence FROM effect ORDER BY workspace, generation, position",
        )
        .expect("prepare");
    (statement.query_map([], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    }))
    .expect("query")
    .collect::<Result<_, _>>()
    .expect("rows")
}

fn positions(handle: &k::Sink) -> Vec<i64> {
    effects(handle).into_iter().map(|row| row.0).collect()
}

/// `probe.accept_sink(handle)`.
fn accept_sink(handle: &Arc<k::Sink>) -> JobResult<Arc<d::SinkAcceptance>> {
    d::accept_sink(
        handle,
        &handle.identity,
        &handle.namespace,
        handle.epoch,
        &handle.retention,
        &"s15-sink".into(),
        600,
    )
}

/// `window(x, checkpoint)`: a fresh window acceptance (the latest checkpoint by default).
fn window(x: &X, checkpoint: Option<&str>) -> JobResult<Arc<d::WindowAcceptance>> {
    accept_window(&x.st.workspace, &x.st.job, &x.st.generation, checkpoint)
}

/// `probe.accept_window(workspace, job, generation, built, checkpoint)`.
fn accept_window(
    workspace: &w::Workspace,
    job: &str,
    generation: &str,
    checkpoint: Option<&str>,
) -> JobResult<Arc<d::WindowAcceptance>> {
    let latest = c::checkpoint_snapshot(workspace, job, generation, None)?.checkpoint;
    accept_window_at(workspace, job, generation, checkpoint.or(latest.as_deref()))
}

/// `probe.accept_window(..., checkpoint)` exactly as stated (`None` included).
fn accept_window_at(
    workspace: &w::Workspace,
    job: &str,
    generation: &str,
    checkpoint: Option<&str>,
) -> JobResult<Arc<d::WindowAcceptance>> {
    let built = &forge::small().built;
    d::accept_window(
        workspace,
        job,
        generation,
        checkpoint,
        &"s15-deliver".into(),
        "postgres_rows",
        &[PyValue::Int(1.into())],
        &built.pin,
        &built.producer,
        &built.compatibility,
        600,
        4096,
        None,
        forge::supported(),
    )
}

/// `probe.registered(...)`: register a stream, open a session and adopt the latest window.
pub(super) fn registered(
    workspace: &w::Workspace,
    job: &str,
    publisher: &Arc<s::Publisher>,
    generation: &str,
    handle: &Arc<k::Sink>,
) -> (String, Arc<d::StreamSession>) {
    let window = accept_window(workspace, job, generation, None).expect("window");
    let sink = accept_sink(handle).expect("accept_sink");
    let stream = forge::text(
        &d::register_stream(publisher, &window, &sink, &forge::op()).expect("register_stream"),
        "stream",
    );
    let session = d::open_stream(publisher, &stream, &sink, None, &forge::op()).expect("open");
    session.adopt(&window, &forge::op()).expect("adopt");
    (stream, session)
}

/// `stream_of(x, sizes)`: a complete capture of `sizes` and a registered stream.
fn stream_of(x: &X, sizes: &[i64]) -> (String, Arc<d::StreamSession>) {
    capture_more(&x.st, sizes, &[], None, true);
    registered(
        &x.st.workspace,
        &x.st.job,
        &x.st.publisher,
        &x.st.generation,
        &x.sink,
    )
}

/// `reopen(x, stream, read=read)`: a new session over the stream's latest window.
fn reopen(x: &X, stream: &str, read: bool) -> JobResult<Arc<d::StreamSession>> {
    let state = d::stream_state(&x.st.workspace, stream)?;
    let checkpoint = state.windows.last().expect("a window").1.clone();
    let window = if read {
        Some(window(x, Some(&checkpoint))?)
    } else {
        None
    };
    d::open_stream(
        &x.st.publisher,
        stream,
        &accept_sink(&x.sink)?,
        window.as_ref(),
        &forge::op(),
    )
}

/// `issue(session, rows)`: the next item, which must be issued.
fn issue(session: &d::StreamSession, rows: i64) -> Arc<d::Issued> {
    match session.next(rows, &forge::op()).expect("next") {
        IssuedOrWaiting::Issued(item) => item,
        IssuedOrWaiting::Waiting(waiting) => panic!("waiting: {waiting:?}"),
    }
}

/// `probe.deliver(session, rows)`: issue, send and confirm until the adopted windows are
/// drained; (start, stop, sorted statuses) per item and the final wait.
#[allow(clippy::type_complexity)]
pub(super) fn deliver(
    session: &d::StreamSession,
    rows: i64,
) -> (Vec<(i64, i64, Vec<String>)>, Arc<d::Waiting>) {
    let mut extents = Vec::new();
    loop {
        match session.next(rows, &forge::op()).expect("next") {
            IssuedOrWaiting::Waiting(waiting) => return (extents, waiting),
            IssuedOrWaiting::Issued(item) => {
                let mut statuses: Vec<String> =
                    session.send(&item).expect("send").into_values().collect();
                statuses.sort();
                session.confirm(&item, &forge::op()).expect("confirm");
                extents.push((item.start, item.stop, statuses));
            }
        }
    }
}

fn committed(n: usize) -> Vec<String> {
    vec!["COMMITTED".to_owned(); n]
}

/// `{position: status}` as `send` returns it.
fn statuses(pairs: &[(i64, &str)]) -> indexmap::IndexMap<i64, String> {
    pairs.iter().map(|(p, s)| (*p, (*s).to_owned())).collect()
}

/// The checkpoint a publish result names.
fn checkpoint_of(result: &s::OperationResult) -> String {
    forge::text(result, "checkpoint")
}

/// tests/test_jobs_delivery.py::test_v5_is_explicit_and_older_formats_refuse_delivery_unchanged
///
/// `register_stream(publisher, None, None)` is type-enforced (its acceptances are references,
/// and no window can be accepted before v5); `open_stream` takes a real sink acceptance here,
/// the refusal coming before either is read.
#[test]
fn test_v5_is_explicit_and_older_formats_refuse_delivery_unchanged() {
    let names = |format: &str| -> BTreeSet<String> {
        (w::expected_schema(format).expect("schema").into_iter())
            .map(|row| match &row[1] {
                rusqlite::types::Value::Text(name) => name.clone(),
                other => panic!("{other:?}"),
            })
            .collect()
    };
    let added: BTreeSet<String> = (names(w::FORMAT_V5).difference(&names(w::FORMAT_V4)))
        .filter(|n| !n.starts_with("sqlite_autoindex_"))
        .cloned()
        .collect();
    assert_eq!(
        added,
        [
            "sink_observation",
            "stream",
            "stream_issuance",
            "stream_retirement",
            "stream_session",
            "stream_window"
        ]
        .map(str::to_owned)
        .into()
    );
    let (v4, v5) = (
        w::expected_schema(w::FORMAT_V4).expect("v4"),
        w::expected_schema(w::FORMAT_V5).expect("v5"),
    );
    assert!(v4.iter().all(|row| v5.contains(row)) && v4.len() < v5.len());
    let base = forge::scratch("s15-v5");
    let root = base.join("v5");
    let workspace = forge::create_workspace(&root, w::DEFAULT_BUDGET, w::FORMAT_V5).expect("v5");
    let envelope = std::fs::read_to_string(root.join("workspace.json")).expect("envelope");
    assert_eq!(
        envelope.trim_end(),
        format!(
            "{{\"budget\":{},\"database\":\"store.sqlite\",\"features\":[\"result-chunks\",\"saved-replay\",\"extraction-resume\",\"cooperative-delivery\"],\"format\":\"pietto.job-workspace.v5\",\"identity\":\"{}\"}}",
            w::DEFAULT_BUDGET,
            workspace.identity
        )
    );
    let version: i64 = (workspace.r#use().expect("use"))
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("user_version");
    assert_eq!(version, 5);
    for feature in [
        "result-chunks",
        "saved-replay",
        "extraction-resume",
        "cooperative-delivery",
    ] {
        assert!(w::supports(&workspace, feature), "{feature}");
    }
    workspace.close().expect("close");
    forge::open_workspace(root.to_str().expect("UTF-8"), &workspace.identity)
        .expect("reopen")
        .close()
        .expect("close");
    let handle = sink(&base.join("sink"), "s15.reference", 1, 86400);
    let sink_acceptance = accept_sink(&handle).expect("accept_sink");
    for (format, version) in [
        (w::FORMAT, 1),
        (w::FORMAT_V2, 2),
        (w::FORMAT_V3, 3),
        (w::FORMAT_V4, 4),
    ] {
        let st = small_store(&format!("s15-v{version}"), format);
        let ws = &st.workspace;
        assert!(!w::supports(ws, "cooperative-delivery"));
        let code = "WORKSPACE_DELIVERY_FORMAT";
        raises_store(d::stream_state(ws, &w::new_identity("stm")), code);
        raises_store(
            d::find_stream(ws, &st.job, &st.generation, "x", "n", 1),
            code,
        );
        raises_store(
            d::open_stream(
                &st.publisher,
                &w::new_identity("stm"),
                &sink_acceptance,
                None,
                &forge::op(),
            ),
            code,
        );
        raises_store(
            d::retire_stream(&st.publisher, &w::new_identity("stm"), &forge::op()),
            code,
        );
        raises_store(accept_window_at(ws, &st.job, &st.generation, None), code);
        let connection = ws.r#use().expect("use");
        let found: i64 = (connection.query_row("PRAGMA user_version", [], |row| row.get(0)))
            .expect("user_version");
        assert_eq!(found, version);
        let mut statement = (connection)
            .prepare("SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name")
            .expect("prepare");
        let schema: Vec<Vec<rusqlite::types::Value>> = (statement.query_map([], |row| {
            (0..4)
                .map(|i| row.get::<_, rusqlite::types::Value>(i))
                .collect()
        }))
        .expect("query")
        .collect::<Result<_, _>>()
        .expect("rows");
        drop(statement);
        drop(connection);
        assert_eq!(schema, w::expected_schema(format).expect("schema"));
        verify_store(ws).expect("verify");
        st.publisher.close().expect("close");
        ws.close().expect("close");
    }
    handle.close().expect("close");
}

/// tests/test_jobs_delivery.py::test_sink_commits_once_and_reports_duplicates_and_conflicts
///
/// The forged `position=True` is type-enforced (`SinkEffect.position: i64`).
#[test]
fn test_sink_commits_once_and_reports_duplicates_and_conflicts() {
    let x = setup("s15-sink-once");
    capture_more(&x.st, &[2], &[], None, true);
    let first = x.sink.submit(&effect(&x, 0, None)).expect("submit");
    assert_eq!(
        (first.status.as_str(), first.kind.as_str(), first.sequence),
        ("COMMITTED", "submit", Some(1))
    );
    assert!(w::valid_identity(
        first.commit.as_deref().expect("commit"),
        "skc"
    ));
    let original = effect(&x, 0, None);
    assert_eq!(
        first.digest.as_deref(),
        Some(k::effect_digest(&original.layout, &original.payload).as_str())
    );
    let again = x.sink.submit(&effect(&x, 0, None)).expect("submit");
    assert_eq!(again.status, "DUPLICATE");
    assert_eq!(
        (&again.commit, again.sequence, &again.digest),
        (&first.commit, first.sequence, &first.digest)
    );
    let changed = x
        .sink
        .submit(&effect(&x, 0, Some(synthetic_row(0, 1))))
        .expect("submit");
    assert_eq!(
        (changed.status.as_str(), &changed.commit),
        ("CONFLICT", &first.commit)
    );
    // Equal values at two positions are two materialized effects.
    let same = synthetic_row(7, 0);
    let one = x
        .sink
        .submit(&effect(&x, 1, Some(same.clone())))
        .expect("one");
    let two = x.sink.submit(&effect(&x, 2, Some(same))).expect("two");
    assert_eq!(
        (one.status.as_str(), two.status.as_str()),
        ("COMMITTED", "COMMITTED")
    );
    assert!(one.commit != two.commit && one.digest == two.digest);
    let rows = effects(&x.sink);
    assert_eq!(rows.iter().map(|row| row.0).collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(
        rows.iter().map(|row| &row.2).collect::<BTreeSet<_>>().len(),
        3
    );
    let stored: String = (x.sink.r#use().expect("use"))
        .query_row("SELECT payload FROM effect WHERE position = 0", [], |row| {
            row.get(0)
        })
        .expect("payload");
    assert_eq!(stored, synthetic_row(0, 0)); // never overwritten
    for (payload, status) in [
        (synthetic_row(0, 0), "PRESENT_MATCHING"),
        (synthetic_row(0, 1), "PRESENT_CONFLICT"),
    ] {
        let found = x.sink.query(&effect(&x, 0, Some(payload))).expect("query");
        assert_eq!(
            (found.kind.as_str(), found.status.as_str(), &found.commit),
            ("query", status, &first.commit)
        );
    }
    assert_eq!(
        x.sink.query(&effect(&x, 9, None)).expect("query").status,
        "ACTIVE_NOT_FOUND"
    );
    // Another instance, namespace, epoch or retention contract is not this one.
    let overrides: [&dyn Fn(&mut k::SinkEffect); 4] = [
        &|e| e.sink = w::new_identity("snk"),
        &|e| e.namespace = "other".to_owned(),
        &|e| e.epoch = 2,
        &|e| e.retention = k::retention_descriptor(1, 2),
    ];
    for change in overrides {
        let mut submitted = effect(&x, 5, None);
        change(&mut submitted);
        assert_eq!(
            x.sink.submit(&submitted).expect("submit").status,
            "UNAVAILABLE"
        );
        let mut queried = effect(&x, 0, None);
        change(&mut queried);
        assert_eq!(
            x.sink.query(&queried).expect("query").status,
            "UNAVAILABLE_OR_UNKNOWN"
        );
    }
    assert_eq!(positions(&x.sink), [0, 1, 2]);
    let bad: [&dyn Fn(&mut k::SinkEffect); 3] = [
        &|e| e.workspace = "ws-1".to_owned(),
        &|e| e.generation = w::new_identity("job"),
        &|e| e.position = -1,
    ];
    for change in bad {
        let mut forged = effect(&x, 0, None);
        change(&mut forged);
        raises_store(x.sink.submit(&forged), "SINK_REQUEST");
    }
}

/// tests/test_jobs_delivery.py::test_windows_extend_only_by_confirmed_verified_checkpoints
#[test]
fn test_windows_extend_only_by_confirmed_verified_checkpoints() {
    let x = setup("s15-windows");
    let ws = &x.st.workspace;
    let (session, results) = capture_more(&x.st, &[2], &[2, 2], None, false);
    let (stream, delivery) = registered(ws, &x.st.job, &x.st.publisher, &x.st.generation, &x.sink);
    let facts = delivery.window().expect("window");
    assert_eq!((facts.start, facts.stop), (0, 2));
    let first = checkpoint_of(&results[0]);
    let staged = [stage(&session), stage(&session)];
    let later: Vec<_> = (staged.iter())
        .map(|item| session.publish(item, &forge::op()).expect("publish"))
        .collect();
    let newest = checkpoint_of(&later[1]);
    // [2, 6) needs [0, 2) confirmed first.
    raises_store(
        delivery.adopt(&window(&x, Some(&newest)).expect("window"), &forge::op()),
        "STREAM_WINDOW_UNCONFIRMED",
    );
    let (extents, waiting) = deliver(&delivery, 3);
    assert_eq!(extents, [(0, 2, committed(2))]);
    assert_eq!(
        (
            waiting.position,
            waiting.window,
            waiting.checkpoint.as_deref()
        ),
        (2, Some(1), Some(first.as_str()))
    );
    assert!(!waiting.complete_coverage && waiting.observed_end.is_none());
    for (checkpoint, code) in [
        (first.clone(), "STREAM_WINDOW_CURRENT"),
        (w::new_identity("ckp"), "CHECKPOINT_UNKNOWN"),
    ] {
        raises_store(
            window(&x, Some(&checkpoint)).and_then(|wd| delivery.adopt(&wd, &forge::op())),
            code,
        );
    }
    let middle = checkpoint_of(&later[0]);
    let adopted =
        (delivery.adopt(&window(&x, Some(&middle)).expect("window"), &forge::op())).expect("adopt");
    assert_eq!(
        (
            forge::int(&adopted, "start"),
            forge::int(&adopted, "stop"),
            forge::int(&adopted, "ordinal")
        ),
        (2, 4, 2)
    );
    // A regression to an older checkpoint is never an extension.
    let (extents, _) = deliver(&delivery, 3);
    assert_eq!(extents, [(2, 4, committed(2))]);
    raises_store(
        delivery.adopt(&window(&x, Some(&first)).expect("window"), &forge::op()),
        "STREAM_WINDOW_EXTENSION",
    );
    let operation = forge::op();
    let grown =
        (delivery.adopt(&window(&x, Some(&newest)).expect("window"), &operation)).expect("adopt");
    assert_eq!(
        (
            forge::int(&grown, "start"),
            forge::int(&grown, "stop"),
            forge::int(&grown, "ordinal")
        ),
        (4, 6, 3)
    );
    // Idempotent adoption returns the historical fact, not new permission.
    let again =
        (delivery.adopt(&window(&x, Some(&newest)).expect("window"), &operation)).expect("replay");
    assert_eq!(again.observation, "PREVIOUSLY_COMMITTED");
    assert_eq!(again.result, grown.result);
    let (extents, waiting) = deliver(&delivery, 4);
    assert_eq!(extents, [(4, 6, committed(2))]);
    assert_eq!(waiting.position, 6);
    let state = d::stream_state(ws, &stream).expect("state");
    let windows: Vec<_> = state.windows.iter().map(|wd| (wd.0, wd.3, wd.4)).collect();
    assert_eq!(windows, [(1, 0, 2), (2, 2, 4), (3, 4, 6)]);
    assert_eq!(
        (state.position, &state.observed[..], &state.unresolved[..]),
        (6, &[(0, 6)][..], &[][..])
    );
    let protected = c::protected_chunks(ws, &x.st.job).expect("protected");
    for item in &state.windows {
        let snapshot =
            c::checkpoint_snapshot(ws, &x.st.job, &x.st.generation, Some(&item.1)).expect("snap");
        assert!(
            snapshot
                .members
                .iter()
                .all(|m| protected.contains(&m.chunk))
        );
    }
    assert_eq!(positions(&x.sink), (0..6).collect::<Vec<_>>());
    verify_store(ws).expect("verify");
}

/// `s12.stage_frame(session, 2)` of a live capture: its owner's next checked batch.
fn stage(session: &CaptureSession) -> Arc<c::StagedChunk> {
    session.stage().expect("stage").expect("a chunk")
}

/// tests/test_jobs_delivery.py::test_graft_from_another_generation_is_refused
#[test]
fn test_graft_from_another_generation_is_refused() {
    let x = setup("s15-graft");
    let ws = &x.st.workspace;
    let (stream, delivery) = stream_of(&x, &[2]);
    let job = forge::text(
        &s::register_job(ws, &forge::small().template, &forge::op()).expect("register_job"),
        "job",
    );
    let publisher = s::claim_publisher(ws, &job, &forge::op()).expect("claim");
    let record = forge::text(
        &s::register_binding(&publisher, &x.st.binding, &forge::op()).expect("binding"),
        "binding",
    );
    let other = forge::generation(&publisher, &record, &x.st.binding);
    let foreign_store = forge::Store {
        workspace: Arc::clone(ws),
        job: job.clone(),
        publisher: Arc::clone(&publisher),
        binding: Arc::clone(&x.st.binding),
        record,
        generation: other.clone(),
    };
    capture_more(&foreign_store, &[2, 2], &[], None, true);
    publisher.close().expect("close");
    let foreign = (c::checkpoint_snapshot(ws, &job, &other, None).expect("snapshot"))
        .checkpoint
        .expect("checkpoint");
    deliver(&delivery, 2);
    raises_store(window(&x, Some(&foreign)), "CHECKPOINT_UNKNOWN");
    let graft = accept_window(ws, &job, &other, Some(&foreign)).expect("graft");
    raises_store(delivery.adopt(&graft, &forge::op()), "ACCEPTANCE_SUBJECT");
    raises_store(
        d::open_stream(
            &x.st.publisher,
            &stream,
            &accept_sink(&x.sink).expect("accept_sink"),
            Some(&graft),
            &forge::op(),
        ),
        "ACCEPTANCE_SUBJECT",
    );
    assert_eq!(
        d::stream_state(ws, &stream).expect("state").windows.len(),
        1
    );
}

/// tests/test_jobs_delivery.py::test_islands_beyond_a_hole_are_never_disclosed
#[test]
fn test_islands_beyond_a_hole_are_never_disclosed() {
    let x = setup("s15-islands");
    let ws = &x.st.workspace;
    let (session, results) = capture_more(&x.st, &[2, 2, 2], &[], Some(&[0, 2]), false);
    let frontiers: Vec<_> = results.iter().map(|p| forge::int(p, "frontier")).collect();
    assert_eq!(frontiers, [2, 2]);
    let (_stream, delivery) = registered(ws, &x.st.job, &x.st.publisher, &x.st.generation, &x.sink);
    let facts = delivery.window().expect("window");
    assert_eq!((facts.start, facts.stop), (0, 2));
    let (extents, waiting) = deliver(&delivery, 4);
    assert_eq!(extents, [(0, 2, committed(2))]);
    assert_eq!((&waiting.holes[..], waiting.position), (&[(2, 4)][..], 2));
    assert_eq!(positions(&x.sink), [0, 1]);
    let filled = session
        .publish(&session.staged()[0], &forge::op())
        .expect("publish");
    assert_eq!(forge::int(&filled, "frontier"), 6);
    delivery
        .adopt(
            &window(&x, Some(&checkpoint_of(&filled))).expect("window"),
            &forge::op(),
        )
        .expect("adopt");
    let (extents, waiting) = deliver(&delivery, 4);
    assert_eq!(extents, [(2, 6, committed(4))]);
    assert!(waiting.holes.is_empty());
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_delivery.py::test_empty_schema_differs_from_a_hole_at_zero
///
/// The empty result's wait carries the schema member's real Arrow schema (Python's
/// ARROW_FREE_SCHEMA_MEMBER label).
#[test]
fn test_empty_schema_differs_from_a_hole_at_zero() {
    let mut waits = Vec::new();
    for (name, sizes, order, eof) in [
        ("empty", &[][..], None, true),
        ("hole", &[2, 2][..], Some(&[1_usize][..]), false),
    ] {
        let st = small_store(&format!("s15-{name}"), w::FORMAT_V5);
        let base = std::path::Path::new(&st.workspace.root)
            .parent()
            .expect("scratch");
        let handle = sink(
            &base.join(format!("{name}-sink")),
            "s15.reference",
            1,
            86400,
        );
        capture_more(&st, sizes, &[], order, eof);
        let (_stream, delivery) = registered(
            &st.workspace,
            &st.job,
            &st.publisher,
            &st.generation,
            &handle,
        );
        match delivery.next(1, &forge::op()).expect("next") {
            IssuedOrWaiting::Waiting(waiting) => waits.push(waiting),
            IssuedOrWaiting::Issued(item) => panic!("{name}: issued {item:?}"),
        }
        assert!(effects(&handle).is_empty());
        verify_store(&st.workspace).expect("verify");
        handle.close().expect("close");
        st.publisher.close().expect("close");
        st.workspace.close().expect("close");
    }
    let (empty, hole) = (&waits[0], &waits[1]);
    assert!(empty.terminal == d::WAITING && hole.terminal == d::WAITING);
    assert!(empty.schema.is_some() && hole.schema.is_none());
    assert_eq!(
        (
            empty.position,
            &empty.holes[..],
            empty.observed_end,
            empty.complete_coverage
        ),
        (0, &[][..], Some(0), true)
    );
    assert_eq!(
        (hole.position, &hole.holes[..], hole.complete_coverage),
        (0, &[(0, 2)][..], false)
    );
}

/// tests/test_jobs_delivery.py::test_fixed_s13_consumers_keep_their_checkpoint_and_extent
#[test]
fn test_fixed_s13_consumers_keep_their_checkpoint_and_extent() {
    let x = setup("s15-fixed-s13");
    let ws = &x.st.workspace;
    let (session, results) = capture_more(&x.st, &[2], &[2], None, false);
    let acceptance = s13_accept(
        ws,
        &x.st.job,
        &x.st.generation,
        Accept {
            scope: Some("committed_prefix"),
            extent: Some(2),
            ..Accept::default()
        },
    )
    .expect("accept");
    r::register_consumer(&x.st.publisher, &acceptance, &forge::op(), None).expect("register");
    let (_stream, delivery) = registered(ws, &x.st.job, &x.st.publisher, &x.st.generation, &x.sink);
    deliver(&delivery, 2);
    let grown = session
        .publish(&stage(&session), &forge::op())
        .expect("publish");
    delivery
        .adopt(
            &window(&x, Some(&checkpoint_of(&grown))).expect("window"),
            &forge::op(),
        )
        .expect("adopt");
    deliver(&delivery, 2);
    let state = r::consumer_state(ws, &acceptance.consumer).expect("state");
    assert_eq!(
        (&state.checkpoint, state.extent, state.position),
        (&checkpoint_of(&results[0]), 2, 0)
    );
    let replay = r::open_replay(&x.st.publisher, &acceptance, &forge::op()).expect("replay");
    let (extents, end) = super::drain(&replay, 4);
    assert_eq!((extents, end.extent), (vec![(0, 2)], 2));
}

/// tests/test_jobs_delivery.py::test_keys_survive_sessions_and_batch_sizes_without_double_effects
#[test]
fn test_keys_survive_sessions_and_batch_sizes_without_double_effects() {
    let x = setup("s15-keys");
    let ws = &x.st.workspace;
    let (stream, first) = stream_of(&x, &[3, 3, 1]);
    let one = issue(&first, 1);
    first.send(&one).expect("send");
    first.confirm(&one, &forge::op()).expect("confirm");
    let two = issue(&first, 2);
    // Sink effects 1 and 2 committed, never confirmed locally.
    first.send(&two).expect("send");
    let keys: std::collections::HashMap<_, _> =
        two.effects.iter().map(|e| (e.position, e.key())).collect();
    let second = reopen(&x, &stream, true).expect("reopen");
    assert_eq!((second.position(), second.ordinal), (1, 2));
    let three = issue(&second, 3);
    assert_eq!(
        (three.start, three.stop, &three.prior),
        (1, 4, &BTreeSet::from([1, 2]))
    );
    assert!(
        (three.effects.iter())
            .filter(|e| keys.contains_key(&e.position))
            .all(|e| keys[&e.position] == e.key())
    );
    // Prior occurrences are reconciled by query, the new one is submitted.
    assert_eq!(
        second.send(&three).expect("send"),
        statuses(&[
            (1, "PRESENT_MATCHING"),
            (2, "PRESENT_MATCHING"),
            (3, "COMMITTED")
        ])
    );
    second.confirm(&three, &forge::op()).expect("confirm");
    let (extents, _waiting) = deliver(&second, 2);
    assert_eq!(extents, [(4, 6, committed(2)), (6, 7, committed(1))]);
    let rows = effects(&x.sink);
    assert_eq!(
        rows.iter().map(|row| row.0).collect::<Vec<_>>(),
        (0..7).collect::<Vec<_>>()
    );
    // One commit per occurrence.
    assert_eq!(
        rows.iter().map(|row| row.3).collect::<Vec<_>>(),
        (1..8).collect::<Vec<_>>()
    );
    assert_eq!(
        super::rows(
            ws,
            "SELECT position, basis FROM sink_observation ORDER BY position",
            &[]
        ),
        [
            (0, "REPLY"),
            (1, "QUERY"),
            (2, "QUERY"),
            (3, "REPLY"),
            (4, "REPLY"),
            (5, "REPLY"),
            (6, "REPLY")
        ]
        .map(|(p, b)| vec![super::i(p), super::t(b)])
    );
    let state = d::stream_state(ws, &stream).expect("state");
    assert_eq!((state.position, state.unresolved.len()), (7, 0));
    assert_eq!(verify_store(ws).expect("verify")["sink_observations"], 7);
}

/// tests/test_jobs_delivery.py::test_conflicting_sink_effects_are_never_confirmed
#[test]
fn test_conflicting_sink_effects_are_never_confirmed() {
    let x = setup("s15-conflict");
    let (stream, delivery) = stream_of(&x, &[3]);
    let planted = x
        .sink
        .submit(&effect(&x, 1, Some(synthetic_row(1, 5))))
        .expect("submit");
    assert_eq!(planted.status, "COMMITTED");
    let item = issue(&delivery, 3);
    let expected = statuses(&[(0, "COMMITTED"), (1, "CONFLICT"), (2, "COMMITTED")]);
    assert_eq!(delivery.send(&item).expect("send"), expected);
    delivery.confirm(&item, &forge::op()).expect("confirm");
    assert_eq!(delivery.position(), 1);
    assert!(delivery.pending().is_some_and(|p| Arc::ptr_eq(&p, &item)));
    assert_eq!(delivery.reconcile(&item).expect("reconcile"), expected);
    raises_store(delivery.next(1, &forge::op()), "DELIVERY_PENDING");
    raises_store(
        d::retire_stream(&x.st.publisher, &stream, &forge::op()),
        "STREAM_OBLIGATION_UNRESOLVED",
    );
    let state = d::stream_state(&x.st.workspace, &stream).expect("state");
    assert_eq!(
        (state.position, &state.unresolved[..], state.retired),
        (1, &[(1, 2)][..], false)
    );
    let stored: String = (x.sink.r#use().expect("use"))
        .query_row("SELECT payload FROM effect WHERE position = 1", [], |row| {
            row.get(0)
        })
        .expect("payload");
    assert_eq!(stored, synthetic_row(1, 5));
}

/// tests/test_jobs_delivery.py::test_protection_holds_until_explicit_retirement_and_deletes_nothing
#[test]
fn test_protection_holds_until_explicit_retirement_and_deletes_nothing() {
    let x = setup("s15-protection");
    let ws = &x.st.workspace;
    let (stream, delivery) = stream_of(&x, &[2, 2]);
    // Issued, never sent.
    delivery.next(2, &forge::op()).expect("next");
    let files = forge::files(ws, "referenced");
    raises_store(
        d::retire_stream(&x.st.publisher, &stream, &forge::op()),
        "STREAM_OBLIGATION_UNRESOLVED",
    );
    // A local close releases nothing.
    delivery.close();
    let state = d::stream_state(ws, &stream).expect("state");
    assert_eq!(&state.unresolved[..], &[(0, 2)]);
    assert!(!state.windows.iter().any(|wd| wd.5));
    let newer = reopen(&x, &stream, true).expect("reopen");
    let again = issue(&newer, 4);
    assert_eq!(again.prior, BTreeSet::from([0, 1]));
    newer.send(&again).expect("send");
    newer.confirm(&again, &forge::op()).expect("confirm");
    let operation = forge::op();
    let retired = d::retire_stream(&x.st.publisher, &stream, &operation).expect("retire");
    assert_eq!(
        (
            forge::int(&retired, "released"),
            forge::int(&retired, "position")
        ),
        (1, 4)
    );
    assert_eq!(
        (d::retire_stream(&x.st.publisher, &stream, &operation).expect("replay")).observation,
        "PREVIOUSLY_COMMITTED"
    );
    raises_store(
        d::retire_stream(&x.st.publisher, &stream, &forge::op()),
        "STREAM_RETIRED",
    );
    let state = d::stream_state(ws, &stream).expect("state");
    assert!(state.retired && state.windows.iter().all(|wd| wd.5));
    raises_store(reopen(&x, &stream, true), "STREAM_RETIRED");
    raises_store(
        window(&x, None).and_then(|wd| newer.adopt(&wd, &forge::op())),
        "STREAM_RETIRED",
    );
    raises_store(newer._live(None), "STREAM_RETIRED");
    // Release changes metadata only; every referenced file stays.
    assert_eq!(forge::files(ws, "referenced"), files);
    assert!(forge::files(ws, "missing").is_empty());
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_delivery.py::test_ambiguous_local_commits_leave_zero_or_one_queryable_effect
///
/// The lost reply is the test-only `COMMIT_FAULT` (Python patches `w.commit`).
#[test]
fn test_ambiguous_local_commits_leave_zero_or_one_queryable_effect() {
    for call in ["issue", "confirm", "adopt"] {
        for after in [false, true] {
            let x = setup("s15-ambiguous");
            let ws = &x.st.workspace;
            let (session, _results) = capture_more(&x.st, &[2], &[2], None, false);
            let (stream, delivery) =
                registered(ws, &x.st.job, &x.st.publisher, &x.st.generation, &x.sink);
            let mut item = None;
            let mut grown = None;
            if call == "confirm" {
                let issued = issue(&delivery, 2);
                delivery.send(&issued).expect("send");
                item = Some(issued);
            }
            if call == "adopt" {
                deliver(&delivery, 2);
                let published = session
                    .publish(&stage(&session), &forge::op())
                    .expect("publish");
                grown = Some(window(&x, Some(&checkpoint_of(&published))).expect("window"));
            }
            let operation = forge::op();
            w::COMMIT_FAULT.set(Some(after));
            let refused = match call {
                "issue" => delivery.next(2, &operation).map(|_| ()),
                "confirm" => {
                    (delivery.confirm(item.as_ref().expect("item"), &operation)).map(|_| ())
                }
                _ => (delivery.adopt(grown.as_ref().expect("window"), &operation)).map(|_| ()),
            };
            w::COMMIT_FAULT.set(None);
            raises_store(refused, "STORE_COMMIT_UNKNOWN");
            raises_store(d::stream_state(ws, &stream), "WORKSPACE_RETIRED");
            x.st.publisher.close().expect("close");
            let fresh = forge::open_workspace(&ws.root, &ws.identity).expect("reopen");
            let found = s::query_operation(&fresh, &operation, None, None).expect("query");
            assert_eq!(found.is_some(), after, "{call} {after}");
            let state = d::stream_state(&fresh, &stream).expect("state");
            match call {
                "issue" => {
                    assert_eq!(
                        (state.issuances.len(), state.position),
                        (usize::from(after), 0)
                    );
                    // Never sent guessed work.
                    assert!(effects(&x.sink).is_empty());
                }
                "confirm" => {
                    assert_eq!(state.position, if after { 2 } else { 0 });
                    assert_eq!(positions(&x.sink), [0, 1]);
                }
                _ => {
                    assert_eq!(
                        (state.windows.len(), state.position),
                        (1 + usize::from(after), 2)
                    );
                }
            }
            verify_store(&fresh).expect("verify");
            fresh.close().expect("close");
        }
    }
}

/// tests/test_jobs_delivery.py::test_s13_delivery_is_acknowledged_only_after_sink_confirmation
#[test]
fn test_s13_delivery_is_acknowledged_only_after_sink_confirmation() {
    let x = setup("s15-bridge");
    let ws = &x.st.workspace;
    let (stream, delivery) = stream_of(&x, &[2, 2, 2]);
    let acceptance = s13_accept(ws, &x.st.job, &x.st.generation, Accept::default()).expect("ok");
    r::register_consumer(&x.st.publisher, &acceptance, &forge::op(), None).expect("register");
    let replay =
        Arc::new(r::open_replay(&x.st.publisher, &acceptance, &forge::op()).expect("open"));
    let offered = s13_issue(&replay, 3);
    let item = delivery
        .bridge(&replay, &offered, &forge::op())
        .expect("bridge");
    assert_eq!(
        (
            item.start,
            item.stop,
            item.delivery.as_deref(),
            item.window.is_none()
        ),
        (0, 3, Some(offered.identity.as_str()), true)
    );
    raises_store(
        delivery.acknowledge(&item, &forge::op()),
        "STREAM_UNCONFIRMED",
    );
    assert_eq!(
        delivery.send(&item).expect("send"),
        statuses(&[(0, "COMMITTED"), (1, "COMMITTED"), (2, "COMMITTED")])
    );
    delivery.confirm(&item, &forge::op()).expect("confirm");
    let acknowledged = delivery
        .acknowledge(&item, &forge::op())
        .expect("acknowledge");
    assert_eq!(forge::int(&acknowledged, "position"), 3);
    assert_eq!(
        r::consumer_state(ws, &acceptance.consumer)
            .expect("state")
            .position,
        3
    );
    // A crash between confirmation and acknowledgement redelivers [3, 6) once confirmed: the
    // sink key prevents a second effect.
    let second = s13_issue(&replay, 3);
    let bridged = delivery
        .bridge(&replay, &second, &forge::op())
        .expect("bridge");
    delivery.send(&bridged).expect("send");
    delivery.confirm(&bridged, &forge::op()).expect("confirm");
    replay.close();
    let again = Arc::new(r::open_replay(&x.st.publisher, &acceptance, &forge::op()).expect("open"));
    let redelivered = s13_issue(&again, 3);
    assert_eq!(redelivered.occurrences(), second.occurrences());
    let fresh = reopen(&x, &stream, false).expect("reopen");
    let resent = fresh
        .bridge(&again, &redelivered, &forge::op())
        .expect("bridge");
    assert!(resent.confirmed() == BTreeSet::from([3, 4, 5]) && resent.resolved());
    assert!(fresh.send(&resent).expect("send").is_empty());
    fresh
        .acknowledge(&resent, &forge::op())
        .expect("acknowledge");
    assert_eq!(
        r::consumer_state(ws, &acceptance.consumer)
            .expect("state")
            .position,
        6
    );
    assert_eq!(positions(&x.sink), (0..6).collect::<Vec<_>>());
    raises_store(
        fresh.bridge(&again, &redelivered, &forge::op()),
        "DELIVERY_FOREIGN",
    );
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_delivery.py::test_stale_sessions_publishers_and_foreign_items_cannot_progress
///
/// `os.close(x.publisher._fd)` drops the publisher's lock descriptor; `x.publisher._closed =
/// True` marks the stale handle closed, as Python's cleanup does.
#[test]
fn test_stale_sessions_publishers_and_foreign_items_cannot_progress() {
    use std::sync::atomic::Ordering;
    let x = setup("s15-stale");
    let ws = &x.st.workspace;
    let (stream, old) = stream_of(&x, &[2, 2]);
    let item = issue(&old, 2);
    old.send(&item).expect("send");
    let newer = reopen(&x, &stream, true).expect("reopen");
    raises_store(old.confirm(&item, &forge::op()), "STREAM_SESSION_STALE");
    raises_store(
        window(&x, None).and_then(|wd| old.adopt(&wd, &forge::op())),
        "STREAM_SESSION_STALE",
    );
    raises_store(old.next(1, &forge::op()), "DELIVERY_PENDING");
    raises_store(newer.confirm(&item, &forge::op()), "ISSUANCE_FOREIGN");
    raises_store(newer.send(&item), "ISSUANCE_FOREIGN");
    raises_store(newer.reconcile(&item), "ISSUANCE_FOREIGN");
    raises_store(newer.acknowledge(&item, &forge::op()), "ISSUANCE_FOREIGN");
    // Old replies cannot be grafted: a new issuance compares its own digests.
    let mine = issue(&newer, 2);
    assert_eq!(mine.prior, BTreeSet::from([0, 1]));
    let operation = forge::op();
    assert_eq!(
        newer.send(&mine).expect("send"),
        statuses(&[(0, "PRESENT_MATCHING"), (1, "PRESENT_MATCHING")])
    );
    newer.confirm(&mine, &operation).expect("confirm");
    let later = issue(&newer, 2);
    newer.send(&later).expect("send");
    raises_store(newer.confirm(&later, &operation), "OPERATION_CONFLICT");
    // The lock is lost while the handle still exists.
    drop(x.st.publisher._fd.lock().expect("fd").take());
    let handle = forge::open_workspace(&ws.root, &ws.identity).expect("open");
    let claimed = s::claim_publisher(&handle, &x.st.job, &forge::op()).expect("claim");
    raises_store(newer.confirm(&later, &forge::op()), "PUBLISHER_STALE");
    let state = d::stream_state(&handle, &stream).expect("state");
    assert_eq!((state.position, &state.unresolved[..]), (2, &[(2, 4)][..]));
    claimed.close().expect("close");
    x.st.publisher._closed.store(true, Ordering::SeqCst);
    handle.close().expect("close");
}

/// `s12.tree(root)`: relative path, kind and size of every name under `root` (no content).
fn tree(root: &std::path::Path) -> Vec<(String, u32, u64)> {
    use std::os::unix::fs::MetadataExt;
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for item in std::fs::read_dir(&directory).expect("list") {
            let path = item.expect("entry").path();
            let state = std::fs::symlink_metadata(&path).expect("lstat");
            if state.is_dir() {
                pending.push(path.clone());
            }
            let relative = path.strip_prefix(root).expect("under root");
            found.push((
                relative.to_str().expect("UTF-8").to_owned(),
                state.mode() >> 12,
                state.size(),
            ));
        }
    }
    found.sort();
    found
}

/// `item.outcome(position)` with its detail as text (a reply's status).
fn outcome(item: &d::Issued, position: i64) -> Option<(String, String)> {
    item.outcome(position).map(|(status, detail)| {
        let detail = match detail {
            d::Detail::Text(text) => text,
            d::Detail::Reply(reply) => reply.status.clone(),
        };
        (status, detail)
    })
}

/// tests/test_jobs_delivery.py::test_a_runtime_without_v5_refuses_it_before_sqlite
///
/// Python removes v5 from the runtime's known formats and forbids `_connect`; the Rust
/// runtime knows v5 at compile time, so the workspace's envelope names a format this runtime
/// does not know (L5 ruling Q2(a)): refused before SQLite, every name unchanged.
#[test]
fn test_a_runtime_without_v5_refuses_it_before_sqlite() {
    let scratch = forge::scratch("s15-unknown-format");
    if !forge::qualified(&scratch) {
        return;
    }
    let root = scratch.join("v5");
    let workspace = forge::create_workspace(&root, w::DEFAULT_BUDGET, w::FORMAT_V5).expect("v5");
    workspace.close().expect("close");
    let envelope = root.join("workspace.json");
    let text = std::fs::read_to_string(&envelope).expect("envelope");
    let unknown = text.replace("job-workspace.v5", "job-workspace.v9");
    assert_ne!(unknown, text);
    std::fs::write(&envelope, unknown).expect("write");
    let before = tree(&root);
    raises_store(
        forge::open_workspace(root.to_str().expect("UTF-8"), &workspace.identity),
        "WORKSPACE_FORMAT",
    );
    assert_eq!(tree(&root), before);
    for bad in ["pietto.job-workspace.v9", "pietto.job-workspace.v5 "] {
        raises_store(
            w::create_workspace(
                scratch.join("other").to_str().expect("UTF-8"),
                w::DEFAULT_BUDGET,
                w::Number::Float(5.0),
                bad,
            ),
            "WORKSPACE_FORMAT",
        );
    }
    assert!(!scratch.join("other").exists());
}

/// tests/test_jobs_delivery.py::test_unqualified_profiles_refuse_sink_and_workspace_creation
///
/// Python empties `QUALIFIED_SQLITE`; the `forge-seam` profile patch `engine` does so for this
/// thread.
#[test]
fn test_unqualified_profiles_refuse_sink_and_workspace_creation() {
    let scratch = forge::scratch("s15-unqualified");
    w::PROFILE_PATCH.set(Some("engine"));
    let sink = k::create_sink(
        scratch.join("sink").to_str().expect("UTF-8"),
        "s15.reference",
        1,
        86400,
        w::DEFAULT_BUDGET,
        w::Number::Float(5.0),
    );
    let workspace = w::create_workspace(
        scratch.join("ws").to_str().expect("UTF-8"),
        w::DEFAULT_BUDGET,
        w::Number::Float(5.0),
        w::FORMAT_V5,
    );
    w::PROFILE_PATCH.set(None);
    raises_store(sink, "WORKSPACE_PROFILE");
    raises_store(workspace, "WORKSPACE_PROFILE");
    assert!(!scratch.join("sink").exists() && !scratch.join("ws").exists());
}

/// `d._json(value)` of a JSON text.
fn canonical(text: &str) -> String {
    let value = pyvalue::json_read::loads(&text.into(), &mut Default::default()).expect("JSON");
    k::_json(&value).expect("_json")
}

#[test]
fn saved_set_delivery_preserves_bytes_and_json_text() {
    use arrow_array::{ArrayRef, BinaryArray, RecordBatch, StringArray};

    let bytes = BinaryArray::from(vec![Some(&b"\0\xff"[..]), None, Some(&b""[..])]);
    let json = StringArray::from(vec![Some("[1, 2]"), Some("null"), None]);
    let batch = RecordBatch::try_from_iter([
        ("b", Arc::new(bytes) as ArrayRef),
        ("j", Arc::new(json) as ArrayRef),
    ])
    .expect("batch");
    let payloads = d::_payloads(&batch, None).expect("payloads");
    let layout = canonical(&format!(
        r#"{{"contract": "{}", "fields": [[0, "b", "builtin", "Bytes", "nullable", null], [1, "j", "builtin", "Json", "nullable", null]], "format": "{}", "multiplicity": ["bag"], "scheme": null}}"#,
        "0".repeat(64),
        k::LAYOUT
    ));
    let row = |values: &str| canonical(&format!(r#"{{"coordinates":null,"values":[{values}]}}"#));
    let expected = [
        row(r#"["bytes","00ff"],["str","[1, 2]"]"#),
        row(r#"["NoneType",null],["str","null"]"#),
        row(r#"["bytes",""],["NoneType",null]"#),
    ];
    assert_eq!(payloads.len(), expected.len());
    for (payload, want) in payloads.iter().zip(expected) {
        assert_eq!(payload.as_str(), Some(want.as_str()));
        k::check_effect(&layout, &want).expect("typed row");
    }
    for bad in [
        row(r#"["str","00ff"],["str","null"]"#),
        row(r#"["bytes","ff"],["str","[1,]"]"#),
        row(r#"["bytes","ff"],["bytes","6e756c6c"]"#),
    ] {
        raises_store(k::check_effect(&layout, &bad), "SINK_EFFECT");
    }
}

/// tests/test_jobs_delivery.py::test_sink_checks_exact_typed_rows_before_any_effect
#[test]
fn test_sink_checks_exact_typed_rows_before_any_effect() {
    let x = setup("s15-typed");
    capture_more(&x.st, &[1], &[], None, true);
    let small = window(&x, None).expect("window").layout.clone();
    let typed = canonical(&format!(
        r#"{{"contract": "{}", "fields": [[0, "b", "builtin", "Bool", "nullable", null], [1, "f", "builtin", "Float", "non_null", null], [2, "d", "builtin", "Decimal", "nullable", null], [3, "t", "builtin", "Timestamp", "nullable", ["timestamp", "x"]], [4, "date", "builtin", "Date", "nullable", null], [5, "u", "builtin", "UUID", "nullable", ["uuid", "big_endian", 16]], [6, "s", "builtin", "Text", "nullable", null], [7, "i", "builtin", "Instant", "nullable", null], [8, "e", "builtin", "Duration", "nullable", null]], "format": "{}", "multiplicity": ["bag"], "scheme": null}}"#,
        "0".repeat(64),
        k::LAYOUT
    ));
    let good = [
        r#"["bool", true]"#.to_owned(),
        r#"["float", "-0x0.0p+0"]"#.to_owned(),
        r#"["decimal", 0, [1, 2, 0], -2]"#.to_owned(),
        r#"["datetime", "2024-01-02T03:04:05.000006", 0]"#.to_owned(),
        r#"["date", "2024-01-02"]"#.to_owned(),
        format!(r#"["uuid", "{}"]"#, "00".repeat(16)),
        "[\"str\", \"h\u{e9}llo\u{2603}\"]".to_owned(),
        r#"["datetime_utc", "2024-01-02T03:04:05.000006+00:00"]"#.to_owned(),
        r#"["timedelta", -1]"#.to_owned(),
    ];
    let row = |values: &[String], coordinates: &str| {
        canonical(&format!(
            r#"{{"coordinates": {coordinates}, "values": [{}]}}"#,
            values.join(", ")
        ))
    };
    let with = |index: usize, value: &str| {
        let mut values = good.to_vec();
        values[index] = value.to_owned();
        values
    };
    k::check_effect(&typed, &row(&good, "null")).expect("good");
    k::check_effect(&typed, &row(&with(0, r#"["NoneType", null]"#), "null")).expect("NULL");
    // True and 1, -0.0 and 0.0 are distinct rows, never one value.
    assert_ne!(
        row(&good, "null"),
        row(&with(1, r#"["float", "0x0.0p+0"]"#), "null")
    );
    for values in [
        with(0, r#"["int", 1]"#),                                 // Int is not Bool
        with(1, r#"["NoneType", null]"#),                         // NULL in a non-null field
        with(1, r#"["float", "zz"]"#),                            // not a closed wire
        good[..5].to_vec(),                                       // arity
        with(4, r#"["datetime", "2024-01-02T00:00:00", 0]"#),     // a datetime is not a date
        with(5, &format!(r#"["bytes", "{}"]"#, "00".repeat(16))), // UUID is not bytes
        with(3, r#"["datetime_utc", "2024-01-02T03:04:05+00:00"]"#), // an Instant is no Timestamp
        with(7, r#"["datetime", "2024-01-02T03:04:05", 0]"#),     // nor the other way
        with(7, r#"["datetime_utc", "2024-01-02T03:04:05"]"#),    // a time without its offset
        with(7, r#"["datetime_utc", "2024-01-02T03:04:05+01:00"]"#), // another offset
        with(7, r#"["datetime_utc", "2024-01-02T03:04:05+00:00+00:00"]"#), // two offsets
        with(8, r#"["int", 1]"#),                                 // Int is not Duration
        with(8, r#"["timedelta", true]"#),                        // nor is True
    ] {
        raises_store(
            k::check_effect(&typed, &row(&values, "null")),
            "SINK_EFFECT",
        );
    }
    let python_dumps = format!(
        r#"{{"values": [{}], "coordinates": null}}"#,
        good.join(", ")
            .replace('\u{e9}', "\\u00e9")
            .replace('\u{2603}', "\\u2603")
    );
    for (layout, payload) in [
        (typed.clone(), row(&good, "null") + " "), // not canonical
        // A duplicate key is not canonical either.
        (
            typed.replacen("{\"contract\":", "{\"contract\":\"\",\"contract\":", 1),
            row(&good, "null"),
        ),
        (typed.clone(), python_dumps),
        (typed.clone(), row(&good, r#"[["int", 1]]"#)), // coordinates without a scheme
        (typed.replace(k::LAYOUT, "other"), row(&good, "null")),
        (small.clone(), row(&good, "null")),
        (typed.clone(), "x".repeat(k::MAX_EFFECT_BYTES + 1)),
    ] {
        raises_store(k::check_effect(&layout, &payload), "SINK_EFFECT");
    }
    raises_store(
        x.sink.submit(&effect(&x, 0, Some(row(&good, "null")))),
        "SINK_EFFECT",
    );
    assert!(effects(&x.sink).is_empty());
}

/// tests/test_jobs_delivery.py::test_retention_contract_is_fixed_and_expiry_is_not_absence
///
/// Python replaces the sink's and delivery's `_wall`; the test-only `WALL` seam sets this
/// thread's wall clock (L5 ruling Q2(b)).
#[test]
fn test_retention_contract_is_fixed_and_expiry_is_not_absence() {
    let x = setup("s15-retention");
    capture_more(&x.st, &[2], &[], None, true);
    assert_eq!(
        x.sink.submit(&effect(&x, 0, None)).expect("submit").status,
        "COMMITTED"
    );
    let now = x.sink.retained_until as f64;
    r::WALL.set(Some(now));
    assert_eq!(
        x.sink.submit(&effect(&x, 1, None)).expect("submit").status,
        "RETENTION_EXPIRED"
    );
    // Expired is not absence: a present effect is not reported as not found.
    for position in [0, 1] {
        assert_eq!(
            x.sink
                .query(&effect(&x, position, None))
                .expect("query")
                .status,
            "RETENTION_EXPIRED"
        );
    }
    raises_store(accept_sink(&x.sink), "RETENTION_EXPIRED");
    // Physical records remain without restoring the guarantee.
    assert_eq!(positions(&x.sink), [0]);
    r::WALL.set(Some(now - 1.0));
    let acceptance = accept_sink(&x.sink).expect("accept_sink");
    r::WALL.set(Some(now));
    raises_store(d::_accepted(&*acceptance), "RETENTION_EXPIRED");
    r::WALL.set(None);
}

/// tests/test_jobs_delivery.py::test_frontier_counts_only_contiguous_local_confirmations
///
/// Python wraps `Sink.submit` (`lost_after_commit`); the sink's test-only `fault::LOST` seam
/// commits those positions, then loses the reply (L5 ruling Q2(b)).
#[test]
fn test_frontier_counts_only_contiguous_local_confirmations() {
    let x = setup("s15-frontier");
    let ws = &x.st.workspace;
    let (stream, delivery) = stream_of(&x, &[3]);
    k::fault::LOST.set([1].into());
    let item = issue(&delivery, 3);
    assert_eq!(
        delivery.send(&item).expect("send"),
        statuses(&[(0, "COMMITTED"), (1, "UNKNOWN"), (2, "COMMITTED")])
    );
    assert_eq!(
        outcome(&item, 1),
        Some(("UNKNOWN".to_owned(), "INJECTED_LOST_REPLY".to_owned()))
    );
    let result = delivery.confirm(&item, &forge::op()).expect("confirm");
    // Sink effects 0, 1 and 2 exist; local confirmations 0 and 2 give frontier 1.
    assert_eq!(positions(&x.sink), [0, 1, 2]);
    assert_eq!(
        (
            forge::int(&result, "confirmed"),
            forge::int(&result, "position")
        ),
        (2, 1)
    );
    assert_eq!(
        d::stream_state(ws, &stream).expect("state").observed,
        [(0, 1), (2, 3)]
    );
    raises_store(delivery.next(1, &forge::op()), "DELIVERY_PENDING");
    raises_store(
        delivery.confirm(&item, &forge::op()),
        "STREAM_NOTHING_TO_CONFIRM",
    );
    k::fault::LOST.set(BTreeSet::new());
    assert_eq!(
        delivery.reconcile(&item).expect("reconcile")[&1],
        "PRESENT_MATCHING"
    );
    let filled = delivery.confirm(&item, &forge::op()).expect("confirm");
    assert_eq!(
        (
            forge::int(&filled, "confirmed"),
            forge::int(&filled, "position")
        ),
        (1, 3)
    );
    assert!(delivery.pending().is_none() && item.resolved());
    // The lost reply is never recorded as received: the hole was filled by a later query
    // observation.
    assert_eq!(outcome(&item, 1).expect("an outcome").0, "PRESENT_MATCHING");
    assert_eq!(
        super::rows(
            ws,
            "SELECT position, basis, status FROM sink_observation ORDER BY position",
            &[]
        ),
        [
            vec![super::i(0), super::t("REPLY"), super::t("COMMITTED")],
            vec![super::i(1), super::t("QUERY"), super::t("PRESENT_MATCHING")],
            vec![super::i(2), super::t("REPLY"), super::t("COMMITTED")],
        ]
    );
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_delivery.py::test_partial_batch_ambiguity_completes_with_another_batch_size
///
/// `lost_after_commit(..., {1}, absent={2})`: the sink's `fault::LOST` and `fault::ABSENT`.
#[test]
fn test_partial_batch_ambiguity_completes_with_another_batch_size() {
    let x = setup("s15-partial");
    let (stream, first) = stream_of(&x, &[2, 2]);
    k::fault::LOST.set([1].into());
    k::fault::ABSENT.set([2].into());
    let item = issue(&first, 4);
    assert_eq!(
        first.send(&item).expect("send"),
        statuses(&[
            (0, "COMMITTED"),
            (1, "UNKNOWN"),
            (2, "UNKNOWN"),
            (3, "COMMITTED")
        ])
    );
    first.confirm(&item, &forge::op()).expect("confirm");
    assert_eq!(first.position(), 1);
    k::fault::LOST.set(BTreeSet::new());
    k::fault::ABSENT.set(BTreeSet::new());
    let second = reopen(&x, &stream, true).expect("reopen");
    let again = issue(&second, 2);
    assert_eq!(
        (again.start, again.stop, again.prior.clone()),
        (1, 3, [1, 2].into())
    );
    // 1 is found committed; 2 is absent in the exact incarnation, so it is resubmitted once
    // with the same key and payload.
    assert_eq!(
        second.send(&again).expect("send"),
        statuses(&[(1, "PRESENT_MATCHING"), (2, "COMMITTED")])
    );
    assert_eq!(
        forge::int(
            &second.confirm(&again, &forge::op()).expect("confirm"),
            "position"
        ),
        4
    );
    assert!(matches!(
        second.next(2, &forge::op()).expect("next"),
        IssuedOrWaiting::Waiting(_)
    ));
    let found: Vec<(i64, i64)> = effects(&x.sink).into_iter().map(|r| (r.0, r.3)).collect();
    assert_eq!(found, [(0, 1), (1, 2), (2, 4), (3, 3)]);
    assert!(
        d::stream_state(&x.st.workspace, &stream)
            .expect("state")
            .unresolved
            .is_empty()
    );
    verify_store(&x.st.workspace).expect("verify");
}

/// tests/test_jobs_delivery.py::test_lost_reply_stays_unknown_and_reconciliation_is_bounded
///
/// Python replaces the sink's `commit` (it commits, then raises) and counts `Sink.query`
/// calls; the sink's test-only `fault::COMMIT_LOST` and `fault::QUERIES` seams.
#[test]
fn test_lost_reply_stays_unknown_and_reconciliation_is_bounded() {
    let mut x = setup("s15-lost");
    let (stream, delivery) = stream_of(&x, &[2]);
    k::fault::COMMIT_LOST.set(true);
    let item = issue(&delivery, 2);
    let sent = delivery.send(&item);
    k::fault::COMMIT_LOST.set(false);
    assert_eq!(
        sent.expect("send"),
        statuses(&[(0, "UNKNOWN"), (1, "UNKNOWN")])
    );
    assert_eq!(
        outcome(&item, 0),
        Some(("UNKNOWN".to_owned(), "SINK_COMMIT_UNKNOWN".to_owned()))
    );
    // the handle was retired
    assert_eq!(
        outcome(&item, 1),
        Some(("UNKNOWN".to_owned(), "SINK_RETIRED".to_owned()))
    );
    k::fault::QUERIES.set(Vec::new());
    // Still unavailable: one query per occurrence per explicit call, no retry.
    assert_eq!(
        delivery.reconcile(&item).expect("reconcile"),
        statuses(&[(0, "UNKNOWN"), (1, "UNKNOWN")])
    );
    assert_eq!(k::fault::QUERIES.take(), [0, 1]);
    assert_eq!(
        d::stream_state(&x.st.workspace, &stream)
            .expect("state")
            .position,
        0
    );
    // A fresh sink handle and acceptance: a new session queries and resubmits.
    x.sink.close().expect("close");
    x.sink = Arc::new(forge::open_sink(&x.sink.root, &x.sink.identity).expect("open_sink"));
    let fresh = reopen(&x, &stream, true).expect("reopen");
    let recovered = issue(&fresh, 2);
    assert_eq!(recovered.prior, [0, 1].into());
    assert_eq!(
        fresh.send(&recovered).expect("send"),
        statuses(&[(0, "PRESENT_MATCHING"), (1, "COMMITTED")])
    );
    fresh.confirm(&recovered, &forge::op()).expect("confirm");
    assert_eq!(fresh.position(), 2);
    assert_eq!(outcome(&item, 0).expect("an outcome").0, "UNKNOWN");
    assert_eq!(positions(&x.sink), [0, 1]);
    verify_store(&x.st.workspace).expect("verify");
}

/// tests/test_jobs_delivery.py::test_validity_is_bounded_by_clocks_and_sink_retention
///
/// Python replaces `_wall` and `_monotonic`; the test-only `WALL` sets this thread's wall
/// clock and `MONOTONIC_SHIFT` moves its monotonic clock by the same steps (L5 ruling Q2(b)).
#[test]
fn test_validity_is_bounded_by_clocks_and_sink_retention() {
    let x = setup("s15-validity");
    let mut wall = x.sink.retained_until as f64 - 100.0;
    r::WALL.set(Some(wall));
    let (stream, delivery) = stream_of(&x, &[2, 2]);
    let item = issue(&delivery, 2);
    // The sink contract ends before the session's own 600 s: nothing is sent.
    wall += 100.0;
    r::WALL.set(Some(wall));
    assert_eq!(
        delivery.send(&item).expect("send"),
        statuses(&[(0, "NOT_SENT")])
    );
    assert_eq!(
        outcome(&item, 0),
        Some(("NOT_SENT".to_owned(), "RETENTION_EXPIRED".to_owned()))
    );
    assert!(effects(&x.sink).is_empty());
    wall -= 50.0;
    r::WALL.set(Some(wall));
    // A wall-clock rollback cannot lengthen a session: the monotonic bound holds.
    r::MONOTONIC_SHIFT.set(601.0);
    raises_store(
        d::_accepted(&*delivery.window_acceptance().expect("a window")),
        "ACCEPTANCE_EXPIRED",
    );
    // Python's monotonic clock goes back to 50 s before the acceptance.
    r::MONOTONIC_SHIFT.set(-50.0);
    wall += 601.0;
    r::WALL.set(Some(wall));
    raises_store(d::_accepted(&*delivery.sink), "ACCEPTANCE_EXPIRED");
    r::MONOTONIC_SHIFT.set(0.0);
    r::WALL.set(None);
    assert_eq!(
        d::stream_state(&x.st.workspace, &stream)
            .expect("state")
            .unresolved,
        [(0, 2)]
    );
}

/// tests/test_jobs_delivery.py::test_an_unrelated_r1_cursor_proves_no_sink_effect
#[test]
fn test_an_unrelated_r1_cursor_proves_no_sink_effect() {
    let x = setup("s15-r1-cursor");
    let (ws, job, publisher) = (&x.st.workspace, &x.st.job, &x.st.publisher);
    let (stream, delivery) = stream_of(&x, &[2, 2]);
    let acceptance = s13_accept(ws, job, &x.st.generation, Accept::default()).expect("accept");
    r::register_consumer(publisher, &acceptance, &forge::op(), None).expect("register");
    let replay = r::open_replay(publisher, &acceptance, &forge::op()).expect("open_replay");
    super::drain(&replay, 4);
    assert_eq!(
        r::consumer_state(ws, &acceptance.consumer)
            .expect("consumer_state")
            .position,
        4
    );
    let state = d::stream_state(ws, &stream).expect("state");
    assert_eq!((state.position, state.observed.len()), (0, 0));
    assert!(effects(&x.sink).is_empty());
    let (extents, waiting) = deliver(&delivery, 4);
    assert_eq!(extents, [(0, 4, committed(4))]);
    assert_eq!(waiting.position, 4);
}

/// tests/test_jobs_delivery.py::test_bridge_refuses_a_saved_read_with_a_different_stored_output
///
/// Python changes the saved read acceptance's stored output after the replay issued; the
/// acceptance is immutable behind its `Arc` (type-enforced: `SavedReadAcceptance`), so the
/// same correspondence is broken on the other side of the comparison: a fresh session over the
/// stream whose stream facts name a different contract.
#[test]
fn test_bridge_refuses_a_saved_read_with_a_different_stored_output() {
    let x = setup("s15-bridge-output");
    let (ws, job, publisher) = (&x.st.workspace, &x.st.job, &x.st.publisher);
    let (stream, _delivery) = stream_of(&x, &[2, 2]);
    let acceptance = s13_accept(ws, job, &x.st.generation, Accept::default()).expect("accept");
    r::register_consumer(publisher, &acceptance, &forge::op(), None).expect("register");
    let replay =
        Arc::new(r::open_replay(publisher, &acceptance, &forge::op()).expect("open_replay"));
    let offered = s13_issue(&replay, 2);
    let mut session = reopen(&x, &stream, true).expect("reopen");
    Arc::get_mut(&mut session)
        .expect("the only handle")
        .facts
        .contract = "different-contract".to_owned();
    raises_store(
        session.bridge(&replay, &offered, &forge::op()),
        "ACCEPTANCE_SUBJECT",
    );
    replay.close();
}

/// tests/test_jobs_delivery.py::test_independent_history_replay_rejects_delivery_damage
#[test]
fn test_independent_history_replay_rejects_delivery_damage() {
    let cases = [
        ("window_stop", "WINDOW_HISTORY"),
        ("window_checkpoint", "WINDOW_HISTORY"),
        ("session_position", "STREAM_SESSION_HISTORY"),
        ("issuance_range", "STREAM_ISSUANCE_HISTORY"),
        ("issuance_digest", "STREAM_ISSUANCE_HISTORY"),
        ("observation_commit", "OBSERVATION_HISTORY"),
        ("observation_forged", "DELIVERY_ROWS"),
        ("observation_deleted", "OBSERVATION_HISTORY"),
        ("retirement_forged", "DELIVERY_ROWS"),
        ("stream_epoch", "STREAM_HISTORY"),
    ];
    for (damage, category) in cases {
        let x = setup("s15-history-damage");
        let (stream, delivery) = stream_of(&x, &[2, 2, 2]);
        let item = issue(&delivery, 2);
        delivery.send(&item).expect("send");
        delivery.confirm(&item, &forge::op()).expect("confirm");
        delivery.next(2, &forge::op()).expect("next"); // issued, never confirmed
        verify_store(&x.st.workspace).expect("verify");
        let publisher = &x.st.publisher;
        let statement = match damage {
            "window_stop" => "UPDATE stream_window SET stop = 4".to_owned(),
            "window_checkpoint" => "UPDATE stream_window SET checkpoint = (SELECT identity FROM checkpoint ORDER BY ordinal LIMIT 1)".to_owned(),
            "session_position" => "UPDATE stream_session SET position = 1".to_owned(),
            "issuance_range" => "UPDATE stream_issuance SET stop = 3 WHERE start = 0".to_owned(),
            "issuance_digest" => format!("UPDATE stream_issuance SET digest = '{}'", "0".repeat(64)),
            "observation_commit" => format!(
                "UPDATE sink_observation SET commit_identity = '{}' WHERE position = 1",
                w::new_identity("skc")
            ),
            "observation_forged" => format!(
                "INSERT INTO sink_observation SELECT stream, 2, issuance, session, basis, status, '{}', 9, digest, publisher_epoch FROM sink_observation WHERE position = 1",
                w::new_identity("skc")
            ),
            "observation_deleted" => "DELETE FROM sink_observation WHERE position = 0".to_owned(),
            "retirement_forged" => format!(
                "INSERT INTO stream_retirement VALUES ('{stream}', 2, {}, '{}')",
                publisher.epoch, publisher.instance
            ),
            _ => "UPDATE stream SET epoch = 2".to_owned(),
        };
        let connection = x.st.workspace.r#use().expect("use");
        connection
            .execute_batch(&format!(
                "PRAGMA foreign_keys = OFF; {statement}; PRAGMA foreign_keys = ON;"
            ))
            .expect(damage);
        drop(connection);
        raises_store(
            verify_store(&x.st.workspace),
            &format!("STORE_INVARIANT_{category}"),
        );
    }
}

/// A JSON text's object with its keys as written (`json.loads`).
fn object(text: &str) -> pyvalue::json::Value {
    pyvalue::json_read::loads(&text.into(), &mut Default::default()).expect("JSON")
}

/// tests/test_jobs_delivery.py::test_sink_identity_envelope_and_schema_are_closed
///
/// Python forbids `_connect` while the modified envelopes are refused; here every name under
/// the sink stays unchanged across those refusals (L5 ruling Q2(a)). `epoch=True` is
/// type-enforced (`create_sink`'s `epoch: i128`).
#[test]
fn test_sink_identity_envelope_and_schema_are_closed() {
    let scratch = forge::scratch("s15-sink-identity");
    if !forge::qualified(&scratch) {
        return;
    }
    let at = |name: &str| scratch.join(name).to_str().expect("UTF-8").to_owned();
    let handle = sink(&scratch.join("sink"), "orders.v1", 3, 60);
    let description = handle.describe().expect("describe");
    let retention = object(&handle.retention);
    assert_eq!(
        (
            description.identity.as_str(),
            description.namespace.as_str(),
            description.epoch
        ),
        (handle.identity.as_str(), "orders.v1", 3)
    );
    assert_eq!(
        (
            forge::field(&retention, "seconds"),
            forge::field(&retention, "format")
        ),
        (
            Some(&forge::int_json(60)),
            Some(&forge::str_json(k::RETENTION))
        )
    );
    assert_eq!(
        forge::field(&retention, "retained_until"),
        Some(&forge::int_json(description.retained_until))
    );
    let envelope_path = scratch.join("sink").join("sink.json");
    let envelope = std::fs::read_to_string(&envelope_path).expect("envelope");
    assert_eq!(
        canonical(&envelope),
        canonical(&format!(
            r#"{{"budget": {}, "database": "sink.sqlite", "epoch": 3, "format": "pietto.reference-sink.v1", "identity": "{}", "namespace": "orders.v1", "retention": {}}}"#,
            w::DEFAULT_BUDGET,
            handle.identity,
            handle.retention
        ))
    );
    {
        let connection = handle.r#use().expect("use");
        let pragma = |name: &str| -> rusqlite::types::Value {
            connection
                .query_row(&format!("PRAGMA {name}"), [], |r| r.get(0))
                .expect(name)
        };
        assert_eq!(pragma("application_id"), super::i(k::APPLICATION_ID));
        assert_eq!(pragma("journal_mode"), super::t("wal"));
        assert_eq!(pragma("synchronous"), super::i(2));
        assert_eq!(
            connection
                .limit(rusqlite::limits::Limit::SQLITE_LIMIT_ATTACHED)
                .expect("limit"),
            0
        );
    }
    let foreign = sink(&scratch.join("other"), "orders.v1", 3, 86400);
    foreign.close().expect("close");
    raises_store(
        k::create_sink(
            &at("sink"),
            "s15.reference",
            1,
            86400,
            w::DEFAULT_BUDGET,
            w::Number::Float(5.0),
        ),
        "SINK_EXISTS",
    );
    handle.close().expect("close");
    handle.close().expect("close twice");
    raises_store(handle.describe(), "SINK_CLOSED");
    let open = |expected: &str| k::open_sink(&at("sink"), expected, w::Number::Float(5.0));
    raises_store(open(&foreign.identity), "SINK_IDENTITY");
    raises_store(open(&format!("ws-{}", "0".repeat(32))), "SINK_IDENTITY");
    let mut reopened = open(&handle.identity).expect("open_sink");
    reopened.forge_pid(rustix::process::Pid::from_raw(1).expect("pid 1"));
    raises_store(reopened.describe(), "SINK_FOREIGN_PROCESS");
    reopened.forge_pid(rustix::process::getpid());
    reopened.close().expect("close");
    // Unknown or modified envelopes never reach SQLite and change nothing.
    let before = tree(&scratch.join("sink"));
    let original = std::fs::read(&envelope_path).expect("envelope");
    let retention_text = &handle.retention;
    let zero = retention_text.replace("\"seconds\":60", "\"seconds\":0");
    assert_ne!(&zero, retention_text);
    let document = |format: &str, epoch: i64, namespace: &str, retention: &str, extra: &str| {
        format!(
            "{{\"budget\":{},\"database\":\"sink.sqlite\",\"epoch\":{epoch},{extra}\"format\":\"{format}\",\"identity\":\"{}\",\"namespace\":\"{namespace}\",\"retention\":{retention}}}\n",
            w::DEFAULT_BUDGET,
            handle.identity,
        )
    };
    let v1 = "pietto.reference-sink.v1";
    for text in [
        document(
            "pietto.reference-sink.v2",
            3,
            "orders.v1",
            retention_text,
            "",
        ),
        document(v1, 0, "orders.v1", retention_text, ""),
        document(v1, 3, "bad name", retention_text, ""),
        document(v1, 3, "orders.v1", &zero, ""),
        document(v1, 3, "orders.v1", retention_text, "\"extra\":1,"),
    ] {
        std::fs::write(&envelope_path, text).expect("write");
        raises_store(open(&handle.identity), "SINK_FORMAT");
    }
    std::fs::write(&envelope_path, &original).expect("restore");
    assert_eq!(tree(&scratch.join("sink")), before);
    // A sink is not a job workspace and a workspace is not a sink.
    raises_store(
        forge::open_workspace(&at("sink"), &w::new_identity("ws")),
        "WORKSPACE_INCOMPLETE",
    );
    let workspace =
        forge::create_workspace(&scratch.join("workspace"), w::DEFAULT_BUDGET, w::FORMAT_V5)
            .expect("workspace");
    workspace.close().expect("close");
    raises_store(
        k::open_sink(&at("workspace"), &handle.identity, w::Number::Float(5.0)),
        "SINK_INCOMPLETE",
    );
    // An existing directory without a complete envelope is never initialized.
    std::fs::create_dir(scratch.join("empty")).expect("mkdir");
    std::fs::set_permissions(
        scratch.join("empty"),
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .expect("mode");
    raises_store(
        k::open_sink(&at("empty"), &handle.identity, w::Number::Float(5.0)),
        "SINK_INCOMPLETE",
    );
    raises_store(
        k::create_sink(
            &at("empty"),
            "s15.reference",
            1,
            86400,
            w::DEFAULT_BUDGET,
            w::Number::Float(5.0),
        ),
        "SINK_EXISTS",
    );
    assert_eq!(
        std::fs::read_dir(scratch.join("empty"))
            .expect("list")
            .count(),
        0
    );
    let stray = scratch.join("sink").join("stray");
    std::fs::write(&stray, b"").expect("stray");
    std::fs::set_permissions(&stray, std::os::unix::fs::PermissionsExt::from_mode(0o600))
        .expect("mode");
    raises_store(open(&handle.identity), "SINK_OBJECT");
    std::fs::remove_file(&stray).expect("unlink");
    for (namespace, epoch, seconds) in [
        ("", 1, 1),
        ("a b", 1, 1),
        ("n", 0, 1),
        ("n", 1 << 63, 1),
        ("n", 1, 0),
        ("n", 1, k::MAX_RETENTION_SECONDS + 1),
    ] {
        raises_store(
            k::create_sink(
                &at("bad"),
                namespace,
                epoch,
                seconds,
                w::DEFAULT_BUDGET,
                w::Number::Float(5.0),
            ),
            "SINK_CONTRACT",
        );
    }
    assert!(!scratch.join("bad").exists());
    // A database whose identity row was replaced is refused at open.
    let raw = rusqlite::Connection::open(scratch.join("sink").join("sink.sqlite")).expect("raw");
    raw.execute("UPDATE sink SET epoch = 4", []).expect("edit");
    drop(raw);
    raises_store(open(&handle.identity), "SINK_SCHEMA");
}

/// tests/test_jobs_delivery.py::test_acceptances_reject_every_wrong_correspondence
///
/// Type-enforced: `accept_sink(object(), ...)` (`&Arc<Sink>`), `values=(True,)` (a `PyValue`
/// bool is a distinct value, refused as BINDING_VECTOR the same way: kept), `copy.copy`
/// (neither acceptance is `Clone`; `__reduce_ex__` is pickling's refusal, asserted) and
/// `object.__new__(SinkAcceptance)` (private fields: only `accept_sink` builds one).
#[test]
fn test_acceptances_reject_every_wrong_correspondence() {
    let mut x = setup("s15-acceptances");
    let (ws, job, publisher) = (&x.st.workspace, &x.st.job, &x.st.publisher);
    capture_more(&x.st, &[2], &[], None, true);
    let handle = &x.sink;
    let refuse = |instance: &str,
                  namespace: &str,
                  epoch: i64,
                  retention: &str,
                  purpose: &str,
                  seconds: i64,
                  code: &str| {
        raises_store(
            d::accept_sink(
                handle,
                instance,
                namespace,
                epoch,
                retention,
                &purpose.into(),
                seconds,
            ),
            code,
        );
    };
    let (identity, space, epoch, kept) = (
        handle.identity.as_str(),
        handle.namespace.as_str(),
        handle.epoch,
        handle.retention.as_str(),
    );
    refuse(
        &w::new_identity("snk"),
        space,
        epoch,
        kept,
        "s15-sink",
        600,
        "SINK_DESTINATION",
    );
    refuse(
        identity,
        "other",
        epoch,
        kept,
        "s15-sink",
        600,
        "SINK_DESTINATION",
    );
    refuse(
        identity,
        space,
        2,
        kept,
        "s15-sink",
        600,
        "SINK_DESTINATION",
    );
    let other_retention = k::retention_descriptor(1, 2);
    refuse(
        identity,
        space,
        epoch,
        &other_retention,
        "s15-sink",
        600,
        "SINK_DESTINATION",
    );
    refuse(identity, space, epoch, kept, "", 600, "ACCEPTANCE_PURPOSE");
    refuse(
        identity,
        space,
        epoch,
        kept,
        "s15-sink",
        0,
        "ACCEPTANCE_BOUND",
    );
    let over = d::MAX_ACCEPTANCE_SECONDS + 1;
    refuse(
        identity,
        space,
        epoch,
        kept,
        "s15-sink",
        over,
        "ACCEPTANCE_BOUND",
    );
    let built = &forge::small().built;
    let latest = c::checkpoint_snapshot(ws, job, &x.st.generation, None)
        .expect("snapshot")
        .checkpoint
        .expect("a checkpoint");
    let one = [PyValue::Int(1.into())];
    let low: indexmap::IndexMap<String, PyValue> =
        [("low".to_owned(), PyValue::Int(1.into()))].into();
    let window_with =
        |checkpoint: &str,
         purpose: &str,
         route: &str,
         values: &[PyValue],
         pin: &str,
         producer: &str,
         batch_rows: i64,
         parameters: Option<&indexmap::IndexMap<String, PyValue>>| {
            d::accept_window(
                ws,
                job,
                &x.st.generation,
                Some(checkpoint),
                &purpose.into(),
                route,
                values,
                pin,
                producer,
                &built.compatibility,
                600,
                batch_rows,
                parameters,
                forge::supported(),
            )
        };
    let zero = "0".repeat(64);
    let (pin, producer) = (built.pin.as_str(), built.producer.as_str());
    let cases: [(JobResult<Arc<d::WindowAcceptance>>, &str); 9] = [
        (
            window_with(
                &latest,
                "s15-deliver",
                "postgres_rows",
                &one,
                &zero,
                producer,
                4096,
                None,
            ),
            "JOB_TRUST_INPUT",
        ),
        (
            window_with(
                &latest,
                "s15-deliver",
                "postgres_rows",
                &one,
                pin,
                "pietto-other",
                4096,
                None,
            ),
            "JOB_TRUST_INPUT",
        ),
        (
            window_with(
                &latest,
                "s15-deliver",
                "postgres_adbc",
                &one,
                pin,
                producer,
                4096,
                None,
            ),
            "ACCEPTANCE_ROUTE",
        ),
        (
            window_with(
                &latest,
                "s15-deliver",
                "postgres_rows",
                &[PyValue::Int(2.into())],
                pin,
                producer,
                4096,
                None,
            ),
            "BINDING_VECTOR",
        ),
        (
            window_with(
                &latest,
                "s15-deliver",
                "postgres_rows",
                &[PyValue::Bool(true)],
                pin,
                producer,
                4096,
                None,
            ),
            "BINDING_VECTOR",
        ),
        // The saved binding names no parameter, so any restated name differs.
        (
            window_with(
                &latest,
                "s15-deliver",
                "postgres_rows",
                &one,
                pin,
                producer,
                4096,
                Some(&low),
            ),
            "BINDING_VECTOR",
        ),
        (
            window_with(
                &latest,
                "s15-deliver",
                "postgres_rows",
                &one,
                pin,
                producer,
                0,
                None,
            ),
            "ACCEPTANCE_BATCH_ROWS",
        ),
        (
            window_with(
                &latest,
                "line\n",
                "postgres_rows",
                &one,
                pin,
                producer,
                4096,
                None,
            ),
            "ACCEPTANCE_PURPOSE",
        ),
        (
            window_with(
                "ckp-1",
                "s15-deliver",
                "postgres_rows",
                &one,
                pin,
                producer,
                4096,
                None,
            ),
            "CHECKPOINT_UNKNOWN",
        ),
    ];
    for (result, code) in cases {
        raises_store(result, code);
    }
    let (read, sink_acceptance) = (
        window(&x, None).expect("window"),
        accept_sink(handle).expect("accept_sink"),
    );
    raises_store(read.__reduce_ex__(4), "ACCEPTANCE_COPY");
    raises_store(sink_acceptance.__reduce_ex__(4), "ACCEPTANCE_COPY");
    let mut foreign = accept_sink(handle).expect("accept_sink");
    Arc::get_mut(&mut foreign)
        .expect("the only handle")
        .forge_pid(rustix::process::Pid::from_raw(1).expect("pid 1"));
    raises_store(
        d::register_stream(publisher, &read, &foreign, &forge::op()),
        "ACCEPTANCE_FOREIGN_PROCESS",
    );
    let other_job = forge::text(
        &s::register_job(ws, &forge::small().template, &forge::op()).expect("register_job"),
        "job",
    );
    let other = s::claim_publisher(ws, &other_job, &forge::op()).expect("claim_publisher");
    raises_store(
        d::register_stream(&other, &read, &sink_acceptance, &forge::op()),
        "ACCEPTANCE_SUBJECT",
    );
    other.close().expect("close");
    let stream = forge::text(
        &d::register_stream(publisher, &read, &sink_acceptance, &forge::op()).expect("register"),
        "stream",
    );
    raises_store(
        d::register_stream(
            publisher,
            &window(&x, None).expect("window"),
            &sink_acceptance,
            &forge::op(),
        ),
        "STREAM_EXISTS",
    );
    assert_eq!(
        d::find_stream(
            ws,
            job,
            &x.st.generation,
            &handle.identity,
            &handle.namespace,
            handle.epoch
        )
        .expect("find_stream"),
        Some(stream.clone())
    );
    // A replacement sink at the same place (same namespace and epoch) is another incarnation:
    // it cannot reopen the old registration.
    let root = std::path::PathBuf::from(&handle.root);
    handle.close().expect("close");
    std::fs::rename(&root, root.with_extension("old")).expect("rename");
    x.sink = sink(&root, "s15.reference", 1, 86400);
    let replaced = accept_sink(&x.sink).expect("accept_sink");
    let (ws, publisher) = (&x.st.workspace, &x.st.publisher);
    raises_store(
        d::open_stream(publisher, &stream, &replaced, None, &forge::op()),
        "SINK_DESTINATION",
    );
    // A deliberately different epoch is a different contract (new stream).
    let newer = sink(&root.with_file_name("newer"), "s15.reference", 2, 86400);
    let fresh = forge::text(
        &d::register_stream(
            publisher,
            &window(&x, None).expect("window"),
            &accept_sink(&newer).expect("accept_sink"),
            &forge::op(),
        )
        .expect("register"),
        "stream",
    );
    assert_ne!(fresh, stream);
    newer.close().expect("close");
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_delivery.py::test_authority_changes_refuse_new_sends_and_receipts
///
/// `expire` (Python's `_monotonic = inf`) is `MONOTONIC_SHIFT = inf`; `decode_issue` (Python
/// wraps `_rebatch`) is replay's test-only `HOOK` at its `rebatch` step (L5 ruling Q2(b)).
#[test]
fn test_authority_changes_refuse_new_sends_and_receipts() {
    for event in ["cancel", "release", "expire"] {
        for phase in ["before_issue", "decode_issue", "issue_send", "send_confirm"] {
            let x = setup("s15-authority");
            let (stream, delivery) = stream_of(&x, &[2, 2]);
            let code = match event {
                "cancel" => "JOB_STATE",
                "release" => "STREAM_RELEASED",
                _ => "ACCEPTANCE_EXPIRED",
            };
            let publisher = Arc::clone(&x.st.publisher);
            let retention = delivery.window().expect("a window").retention;
            let trigger = move || match event {
                "cancel" => {
                    s::cancel_job(&publisher, &forge::op()).expect("cancel");
                }
                "release" => {
                    c::release_retention(&publisher, &retention, &forge::op()).expect("release");
                }
                _ => r::MONOTONIC_SHIFT.set(f64::INFINITY),
            };
            let case = format!("{event}/{phase}");
            match phase {
                "before_issue" => {
                    trigger();
                    raises_store(delivery.next(2, &forge::op()), code);
                }
                "decode_issue" => {
                    r::HOOK.set(Some(Box::new(move |step| {
                        if step == "rebatch" {
                            trigger();
                        }
                        Ok(())
                    })));
                    let next = delivery.next(2, &forge::op());
                    r::HOOK.set(None);
                    raises_store(next, code);
                }
                "issue_send" => {
                    let item = issue(&delivery, 2);
                    trigger();
                    assert_eq!(
                        delivery.send(&item).expect("send"),
                        statuses(&[(0, "NOT_SENT")]),
                        "{case}"
                    );
                    assert_eq!(
                        outcome(&item, 0),
                        Some(("NOT_SENT".to_owned(), code.to_owned())),
                        "{case}"
                    );
                }
                _ => {
                    let item = issue(&delivery, 2);
                    assert_eq!(
                        delivery.send(&item).expect("send"),
                        statuses(&[(0, "COMMITTED"), (1, "COMMITTED")]),
                        "{case}"
                    );
                    trigger();
                    raises_store(delivery.confirm(&item, &forge::op()), code);
                    // The external effects stay; no compensation, no local progress.
                    assert_eq!(positions(&x.sink), [0, 1], "{case}");
                }
            }
            r::MONOTONIC_SHIFT.set(0.0);
            let state = d::stream_state(&x.st.workspace, &stream).expect("state");
            assert_eq!((state.position, state.observed.len()), (0, 0), "{case}");
            let issued = usize::from(!matches!(phase, "before_issue" | "decode_issue"));
            assert_eq!(state.issuances.len(), issued, "{case}");
            // Historical queries still observe without granting a send or a receipt.
            let found = x.sink.query(&effect(&x, 0, None)).expect("query");
            let expected = if phase == "send_confirm" {
                "PRESENT_MATCHING"
            } else {
                "ACTIVE_NOT_FOUND"
            };
            assert_eq!(found.status, expected, "{case}");
            assert!(
                (c::classify_files(&x.st.workspace).expect("classify").iter())
                    .any(|(key, names)| *key == "missing" && names.is_empty()),
                "{case}"
            );
            verify_store(&x.st.workspace).expect("verify");
        }
    }
}

/// tests/test_jobs_delivery.py::test_sink_busy_full_budget_and_close_failures_keep_state
///
/// The busy sink is a real second connection's write lock and the full workspace a sparse
/// foreign file (L5 ruling Q2(a): Python replaces `w.accounted_bytes`); the over-budget
/// admission, the full effect INSERT and the failing close are the sink's test-only
/// `fault::OVER_BUDGET`, `fault::FULL` and `fault::CLOSE_FAILS` (Q2(b): Python replaces
/// `Sink._admit` and the sink's connection).
#[test]
fn test_sink_busy_full_budget_and_close_failures_keep_state() {
    let mut x = setup("s15-sink-faults");
    let (stream, delivery) = stream_of(&x, &[2, 2]);
    let item = issue(&delivery, 4);
    let all = |status: &str| statuses(&(0..4).map(|p| (p, status)).collect::<Vec<_>>());
    let database = std::path::Path::new(&x.sink.root).join("sink.sqlite");
    let blocker = rusqlite::Connection::open(&database).expect("blocker");
    blocker
        .busy_timeout(std::time::Duration::ZERO)
        .expect("timeout");
    (x.sink.r#use().expect("use"))
        .execute_batch("PRAGMA busy_timeout = 100")
        .expect("busy_timeout");
    blocker.execute_batch("BEGIN IMMEDIATE").expect("lock");
    // The first row waits for the busy sink, and no later one is tried after it.
    let busy = (delivery.send(&item), delivery.reconcile(&item));
    blocker.execute_batch("ROLLBACK").expect("rollback");
    drop(blocker);
    let first = statuses(&[(0, "UNKNOWN")]);
    assert_eq!(busy.0.expect("send"), first);
    assert_eq!(busy.1.expect("reconcile"), first);
    let refused = Some(("UNKNOWN".to_owned(), "SINK_BUSY".to_owned()));
    assert_eq!(outcome(&item, 0), refused);
    // That the acceptance is over now says nothing new of the row that was refused.
    r::WALL.set(Some(r::_wall() + 601.0));
    let late = delivery.reconcile(&item);
    r::WALL.set(None);
    assert_eq!(late.expect("reconcile"), first);
    assert_eq!(outcome(&item, 0), refused);
    k::fault::OVER_BUDGET.set(true);
    let reconciled = delivery.reconcile(&item);
    k::fault::OVER_BUDGET.set(false);
    assert_eq!(reconciled.expect("reconcile"), all("UNKNOWN"));
    assert_eq!(
        outcome(&item, 3),
        Some(("UNKNOWN".to_owned(), "SINK_BUDGET".to_owned()))
    );
    k::fault::FULL.set(true);
    let reconciled = delivery.reconcile(&item);
    k::fault::FULL.set(false);
    assert_eq!(reconciled.expect("reconcile")[&0], "UNKNOWN");
    assert_eq!(
        outcome(&item, 0),
        Some(("UNKNOWN".to_owned(), "SINK_SPACE".to_owned()))
    );
    assert_eq!(
        delivery.reconcile(&item).expect("reconcile"),
        all("COMMITTED")
    );
    delivery.confirm(&item, &forge::op()).expect("confirm");
    // Local data admission keeps the control reserve; retirement still works.
    let ws = &x.st.workspace;
    let filler = std::path::Path::new(&ws.root)
        .join("chunks")
        .join("forge-budget-filler");
    let size = ws.budget - w::accounted_bytes(ws).expect("accounted") - w::CONTROL_RESERVE;
    (std::fs::File::create(&filler).expect("filler"))
        .set_len(u64::try_from(size).expect("size"))
        .expect("sparse");
    let reopened = reopen(&x, &stream, true);
    let retired = d::retire_stream(&x.st.publisher, &stream, &forge::op());
    std::fs::remove_file(&filler).expect("remove filler");
    raises_store(reopened, "WORKSPACE_BUDGET");
    retired.expect("retire_stream");
    assert!(d::stream_state(ws, &stream).expect("state").retired);
    k::fault::CLOSE_FAILS.set(true);
    let closed = x.sink.close();
    k::fault::CLOSE_FAILS.set(false);
    raises_store(closed, "SINK_CLOSE");
    let again = Arc::new(forge::open_sink(&x.sink.root, &x.sink.identity).expect("open_sink"));
    assert_eq!(positions(&again), [0, 1, 2, 3]);
    x.sink = again;
    verify_store(&x.st.workspace).expect("verify");
}

/// The relay's fixed window arguments (`trust` of the relay tests).
fn relay_window<'a>(
    built: &'a forge::Trust,
    purpose: &'a pyvalue::PyStr,
    values: &'a [PyValue],
) -> d::Window<'a> {
    d::Window {
        purpose,
        route: "postgres_rows",
        values,
        expected_pin: &built.pin,
        accepted_producer: &built.producer,
        accepted_compatibility: &built.compatibility,
        seconds: 600,
        batch_rows: 4096,
        parameters: None,
        supported: forge::supported(),
    }
}

/// tests/test_jobs_delivery.py::test_relay_delivers_before_the_source_ends_and_blocks_on_unknown
///
/// The source is the lane's `Synthetic` owner (real checked batches of 2, 2 and 1 rows; its
/// `pulls` count Python's replaced `stage` calls); the lost reply is `fault::LOST`.
/// `relay(session, object())` is type-enforced (`&CaptureSession`).
#[test]
fn test_relay_delivers_before_the_source_ends_and_blocks_on_unknown() {
    let x = setup("s15-relay");
    let publisher = &x.st.publisher;
    let attempt = s::open_attempt(publisher, &x.st.generation, &x.st.binding, &forge::op())
        .expect("open_attempt");
    let typed = super::owner(&x.st.binding, &[2, 2, 1]);
    let capture = c::begin_capture(
        publisher,
        &Arc::new(attempt),
        &super::dyn_owner(&typed),
        &forge::op(),
    )
    .expect("begin_capture");
    let pulls = || typed.borrow().pulls;
    let stream = forge::text(
        &d::register_stream(
            publisher,
            &window(&x, None).expect("window"),
            &accept_sink(&x.sink).expect("accept_sink"),
            &forge::op(),
        )
        .expect("register"),
        "stream",
    );
    let session = d::open_stream(
        publisher,
        &stream,
        &accept_sink(&x.sink).expect("accept_sink"),
        None,
        &forge::op(),
    )
    .expect("open_stream");
    let (purpose, values) = ("s15-deliver".into(), [PyValue::Int(1.into())]);
    let trust = relay_window(&forge::small().built, &purpose, &values);
    let relay = || d::relay(&session, &capture, 4, &trust).expect("relay");
    let steps: Vec<&str> = (0..2).map(|_| relay()).collect();
    assert_eq!(steps, ["COMMITTED_CHUNK", "DELIVERED"]);
    // Effects for [0, 2) are committed while the source has not ended.
    assert!(capture._terminal.borrow().is_none());
    assert_eq!(positions(&x.sink), [0, 1]);
    assert_eq!(pulls(), 1);
    k::fault::LOST.set([2].into());
    assert_eq!(relay(), "COMMITTED_CHUNK");
    assert_eq!(relay(), "BLOCKED");
    // Blocked: further relay steps pull no source batch.
    for _ in 0..3 {
        assert_eq!(relay(), "BLOCKED");
    }
    assert_eq!((pulls(), session.position()), (2, 2));
    k::fault::LOST.set(BTreeSet::new());
    let pending = session.pending().expect("pending");
    assert_eq!(
        session.reconcile(&pending).expect("reconcile")[&2],
        "PRESENT_MATCHING"
    );
    session.confirm(&pending, &forge::op()).expect("confirm");
    let mut results = Vec::new();
    loop {
        let step = relay();
        results.push(step);
        if matches!(step, "SOURCE_TERMINAL" | "BLOCKED") {
            break;
        }
    }
    assert_eq!(results, ["COMMITTED_CHUNK", "DELIVERED", "SOURCE_TERMINAL"]);
    assert_eq!(capture._terminal.borrow().as_deref(), Some("EOF"));
    assert_eq!(session.position(), 5);
    assert_eq!(positions(&x.sink), [0, 1, 2, 3, 4]);
    verify_store(&x.st.workspace).expect("verify");
}

/// tests/test_jobs_delivery.py::test_relay_never_pulls_past_an_unread_adopted_window
///
/// Python forbids `stage` (it records each call); the lane's owner counts its pulls, which
/// stay at the one staged chunk.
#[test]
fn test_relay_never_pulls_past_an_unread_adopted_window() {
    let x = setup("s15-relay-unread");
    let publisher = &x.st.publisher;
    let attempt = s::open_attempt(publisher, &x.st.generation, &x.st.binding, &forge::op())
        .expect("open_attempt");
    let typed = super::owner(&x.st.binding, &[2, 2]);
    let capture = c::begin_capture(
        publisher,
        &Arc::new(attempt),
        &super::dyn_owner(&typed),
        &forge::op(),
    )
    .expect("begin_capture");
    let staged = capture.stage().expect("stage").expect("a chunk");
    let first = capture.publish(&staged, &forge::op()).expect("publish");
    let pulled = typed.borrow().pulls;
    let stream = forge::text(
        &d::register_stream(
            publisher,
            &window(&x, None).expect("window"),
            &accept_sink(&x.sink).expect("accept_sink"),
            &forge::op(),
        )
        .expect("register"),
        "stream",
    );
    let session = d::open_stream(
        publisher,
        &stream,
        &accept_sink(&x.sink).expect("accept_sink"),
        None,
        &forge::op(),
    )
    .expect("open_stream");
    session
        .adopt(
            &window(&x, Some(&checkpoint_of(&first))).expect("window"),
            &forge::op(),
        )
        .expect("adopt");
    // A session without read permission for the adopted window cannot deliver it, so it must
    // not pull more of the source either.
    let bare = d::open_stream(
        publisher,
        &stream,
        &accept_sink(&x.sink).expect("accept_sink"),
        None,
        &forge::op(),
    )
    .expect("open_stream");
    let (purpose, values) = ("s15-deliver".into(), [PyValue::Int(1.into())]);
    raises_store(
        d::relay(
            &bare,
            &capture,
            2,
            &relay_window(&forge::small().built, &purpose, &values),
        ),
        "STREAM_READ_REQUIRED",
    );
    assert_eq!(typed.borrow().pulls, pulled);
    assert!(effects(&x.sink).is_empty());
    assert_eq!(
        d::stream_state(&x.st.workspace, &stream)
            .expect("state")
            .position,
        0
    );
}
