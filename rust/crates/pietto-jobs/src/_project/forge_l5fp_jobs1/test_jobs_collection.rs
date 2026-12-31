//! `tests/test_jobs_collection.py` (base `c32efdd`): S17 v7 boundary, explicit retirement,
//! protection roots and safe collection over a v7 workspace with an open runtime. Complete
//! captures (`captured`) are real checked Arrow chunks of the lane's `Synthetic` owner under a
//! granted admission, so publication's `_verify` and replay's `_rebatch` run for real; storage
//! mechanics stage ARROW_FREE_STORAGE_STEP frames (`stage_frame`) as Python does. Python's
//! replaced `k._unlink`, `k._sync`, `col._remove` and `col._record_removals` are the test-only
//! `chunks::fault` and `BEFORE_REMOVE` seams (L5 ruling Q2(b)); its lost `w.commit` reply is
//! `COMMIT_FAULT`.

use std::collections::BTreeSet;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_exec::_project::project_execution as ex;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_project_base::_project::project_compiled_schema::MAX_DEPTH;
use pyvalue::json::Value as Json;
use pyvalue::{PyErrorKind, PyStr};

use super::forge::{self, raises_store, verify_store};
use super::owner::Close;
use super::r2;
use super::test_jobs_publication::{
    Ordinary, accept as s16_accept, begin, copy_tree, features, publish as s16_publish,
    schema_names, try_begin,
};
use super::{Accept, drain, rows, s13_accept, stage_frame, t};
use crate::_project::project_job_capture::{self as c, StagedChunk};
use crate::_project::project_job_chunks::{self as k, fault};
use crate::_project::project_job_collection as col;
use crate::_project::project_job_publication as p;
use crate::_project::project_job_replay as r;
use crate::_project::project_job_runtime as rt;
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace::{self as w, JobError, JobResult};
use crate::_project::project_public_jobs::policy_for;

/// The `setup` fixture: a v8 store of the small template and a runtime open on it.
struct X {
    st: forge::Store,
    runtime: Arc<rt::Runtime>,
    root: PathBuf,
}

impl Drop for X {
    fn drop(&mut self) {
        let _report = self.runtime.close(5.0);
    }
}

/// `setup`: None (the test returns) where the host's storage is not qualified.
fn setup(tag: &str) -> Option<X> {
    let root = forge::scratch(tag);
    if !forge::qualified(&root) {
        return None;
    }
    let st = forge::store(
        &root.join("workspace"),
        &forge::small().template,
        &[PyValue::Int(1.into())],
        w::FORMAT_V8,
    );
    let runtime = open_runtime(&st);
    Some(X { st, runtime, root })
}

/// `probe.open_runtime(x, workers=3, connections=3)` (the default policy).
fn open_runtime(st: &forge::Store) -> Arc<rt::Runtime> {
    rt::open_runtime(
        &st.workspace.root,
        &st.workspace.identity,
        &rt::Policy::default(),
        w::Number::Float(5.0),
    )
    .expect("open_runtime")
}

/// `probe.source()`: a never-connected PostgreSQL access.
fn source() -> Arc<rt::NativeSource> {
    Arc::new(rt::NativeSource {
        route: "postgres_rows".to_owned(),
        access: pietto_exec::py::PostgresAccessOrMySQLAccess::PostgresAccess(Arc::new(
            ex::PostgresAccess {
                host: "127.0.0.1".to_owned(),
                port: 9,
                database: "phase66".to_owned(),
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

/// `probe.unit(x, "CAPTURE", generation, durable=durable)`.
fn unit(x: &X, generation: &str, durable: i64) -> Arc<rt::Unit> {
    let built = &forge::small().built;
    let trust = rt::Trust {
        pin: built.pin.clone(),
        producer: built.producer.clone(),
        compatibility: built.compatibility.clone(),
        supported: forge::supported().clone(),
    };
    let ws = &x.st.workspace;
    Arc::new(rt::Unit {
        values: vec![PyValue::Int(1.into())],
        seconds: 600,
        source: Some(source()),
        durable,
        operations: 4096,
        ..rt::Unit::new(
            "CAPTURE",
            &ws.root,
            &ws.identity,
            &x.st.job,
            generation,
            Some(trust),
        )
    })
}

/// `x.runtime.grant(x.job, probe.unit(x, "CAPTURE", generation))`.
fn grant(x: &X, generation: &str) -> Arc<rt::Admission> {
    (x.runtime
        .grant(&x.st.job, unit(x, generation, 4 * 1024 * 1024)))
    .expect("grant")
}

/// `s12.capture(...)` under `admission` (`session.admission = admission`); its source yields
/// `sizes` for `stage()`.
fn admitted(x: &X, generation: &str, admission: &Arc<rt::Admission>, sizes: &[i64]) -> Ordinary {
    let o = begin(&x.st.publisher, generation, &x.st.binding, sizes);
    *o.session.admission.borrow_mut() = Some(Arc::clone(admission));
    o
}

/// `captured(x, sizes, generation)`: a complete capture under a granted admission
/// (`probe.grant_capture`), the admission released.
fn captured(x: &X, sizes: &[i64], generation: Option<&str>) -> Ordinary {
    let generation = generation.unwrap_or(&x.st.generation);
    let admission = grant(x, generation);
    let o = admitted(x, generation, &admission, sizes).drive(
        &x.st.publisher,
        sizes,
        None,
        Some(Close::default()),
    );
    x.runtime.release(&admission).expect("release");
    o
}

/// `collect(x, **quanta)`.
fn collect(x: &X) -> JobResult<col::CollectionReport> {
    collect_by(x, col::MAX_MEMBERS, col::MAX_GENERATIONS)
}

fn collect_by(x: &X, members: i64, generations: i64) -> JobResult<col::CollectionReport> {
    x.runtime.collect(members, col::MAX_BYTES, generations)
}

/// `present(x, generation=generation)`: per member of the latest checkpoint, whether its file
/// is present.
fn present(x: &X, generation: Option<&str>) -> Vec<bool> {
    let generation = generation.unwrap_or(&x.st.generation);
    let snapshot = c::checkpoint_snapshot(&x.st.workspace, &x.st.job, generation, None)
        .expect("checkpoint_snapshot");
    let names = names(&x.st.workspace, "chunks");
    (snapshot.members.iter())
        .map(|m| names.contains(&m.file))
        .collect()
}

/// The names in one workspace directory.
fn names(workspace: &w::Workspace, directory: &str) -> BTreeSet<String> {
    (std::fs::read_dir(Path::new(&workspace.root).join(directory)).expect("list"))
        .map(|item| {
            item.expect("entry")
                .file_name()
                .into_string()
                .expect("UTF-8")
        })
        .collect()
}

/// `probe.files(root)`: (directory, name) of every chunk/staging name present.
fn files(workspace: &w::Workspace) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = (["chunks", "staging"].into_iter())
        .flat_map(|d| {
            names(workspace, d)
                .into_iter()
                .map(move |n| (d.to_owned(), n))
        })
        .collect();
    found.sort();
    found
}

/// `c.StoredOutput(...)` of the generation (the reader's output).
fn output(x: &X, generation: &str) -> Arc<c::StoredOutput> {
    let built = &forge::small().built;
    c::stored_output(
        &x.st.workspace,
        &x.st.job,
        generation,
        &built.pin,
        &built.producer,
        &built.compatibility,
        forge::supported(),
    )
    .expect("stored_output")
}

/// `reader(x, snapshot)`: a real SnapshotReader (its shared lease and fresh tombstone check).
fn reader(x: &X, snapshot: &c::CheckpointSnapshot) -> JobResult<c::SnapshotReader> {
    c::SnapshotReader::new(&x.st.workspace, snapshot, &output(x, &snapshot.generation))
}

/// `history(x)`: the row counts that collection never changes (operation excepted).
fn history(x: &X) -> Vec<(&'static str, i64)> {
    ([
        "chunk",
        "checkpoint",
        "checkpoint_member",
        "attempt",
        "operation",
    ]
    .into_iter())
    .map(|table| {
        (
            table,
            count(&x.st.workspace, &format!("SELECT count(*) FROM {table}")),
        )
    })
    .collect()
}

/// `history(x)` after one more operation.
fn one_more(before: &[(&'static str, i64)]) -> Vec<(&'static str, i64)> {
    (before.iter())
        .map(|&(table, n)| (table, n + i64::from(table == "operation")))
        .collect()
}

/// A single count.
fn count(workspace: &w::Workspace, sql: &str) -> i64 {
    match rows(workspace, sql, &[]).as_slice() {
        [row] => match row[0] {
            rusqlite::types::Value::Integer(n) => n,
            ref other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// The text column of every row.
fn texts(workspace: &w::Workspace, sql: &str) -> Vec<String> {
    (rows(workspace, sql, &[]).into_iter())
        .map(|row| match &row[0] {
            rusqlite::types::Value::Text(text) => text.clone(),
            other => panic!("{other:?}"),
        })
        .collect()
}

/// `dict(report.blocked)[generation]`, each reason as its compact JSON text.
fn reasons(report: &col::CollectionReport, generation: &str) -> Vec<String> {
    let (_g, items) = (report.blocked.iter())
        .find(|(g, _)| g == generation)
        .expect("blocked generation");
    items.iter().map(json).collect()
}

fn json(value: &Json) -> String {
    String::from_utf8(pyvalue::json::dumps_canonical(value).expect("dumps")).expect("UTF-8")
}

/// A reason's JSON text: `[subject, reason]` or `["ROOT", reason, subject]`.
fn reason(items: &[Option<&str>]) -> String {
    json(&Json::Array(
        (items.iter())
            .map(|item| item.map_or(Json::Null, |text| Json::Str(PyStr::from(text))))
            .collect(),
    ))
}

/// `c.classify_files(workspace)[name]`.
fn classified(workspace: &w::Workspace, name: &str) -> Vec<String> {
    (c::classify_files(workspace)
        .expect("classify_files")
        .into_iter())
    .find(|(key, _)| *key == name)
    .map(|(_, names)| names)
    .expect("a class")
}

/// `col.availability(...)`'s states, sorted.
fn states(x: &X, generation: &str) -> Vec<&'static str> {
    let mut found: Vec<_> = (col::availability(&x.st.workspace, &x.st.job, generation)
        .expect("availability")
        .into_iter())
    .map(|(_c, state, _p)| state)
    .collect();
    found.sort_unstable();
    found
}

/// `col.charged(workspace)[name]`.
fn charged(workspace: &w::Workspace, name: &str) -> i64 {
    (col::charged(workspace).expect("charged").into_iter())
        .find(|(key, _)| *key == name)
        .expect("a charge")
        .1
}

/// `col.retire_generation(x.publisher, generation, operation=op())`.
fn retire(x: &X, generation: &str) -> JobResult<s::OperationResult> {
    col::retire_generation(&x.st.publisher, generation, &forge::op())
}

/// `probe.generation_of(x.publisher, x.record, x.binding)`.
fn another(x: &X) -> String {
    forge::generation(&x.st.publisher, &x.st.record, &x.st.binding)
}

/// A new file written exclusively with `data` (`os.open(..., O_CREAT | O_EXCL, 0o600)`).
fn create(path: &Path, data: &[u8]) {
    use std::io::Write;
    (std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600))
    .open(path)
    .expect("create")
    .write_all(data)
    .expect("write");
}

/// The chunk file of a member under the workspace's `chunks` directory.
fn chunk_path(x: &X, member: &c::Member) -> PathBuf {
    Path::new(&x.st.workspace.root)
        .join("chunks")
        .join(&member.file)
}

/// The OS error a fault seam raises (`OSError(5, "EIO")`).
fn os_error<T: std::fmt::Debug>(result: JobResult<T>) {
    match result {
        Err(JobError::Os(e)) if e.raw_os_error() == Some(5) => {}
        other => panic!("expected OSError EIO, got {other:?}"),
    }
}

/// Run `body` with the chunk fault `name` armed in this thread.
fn with_fault<T>(name: &'static str, body: impl FnOnce() -> T) -> T {
    fault::ARMED.set(Some(name));
    let result = body();
    fault::ARMED.set(None);
    result
}

/// v8 is v7 with the reasons of failed runs. A v7 workspace is neither changed nor given one.
#[test]
fn v8_is_v7_with_the_reason_of_a_failed_run() {
    let root = forge::scratch("p2r-v8");
    if !forge::qualified(&root) {
        return;
    }
    let (v7, v8) = (schema_names(w::FORMAT_V7), schema_names(w::FORMAT_V8));
    let added: Vec<&str> = v8.difference(&v7).map(String::as_str).collect();
    assert_eq!(
        added,
        ["attempt_failure", "sqlite_autoindex_attempt_failure_2"]
    );
    let rows8 = w::expected_schema(w::FORMAT_V8).expect("v8");
    assert!((w::expected_schema(w::FORMAT_V7).expect("v7").iter()).all(|row| rows8.contains(row)));
    for (format, version) in [(w::FORMAT_V7, 7), (w::FORMAT_V8, 8)] {
        let at = root.join(format);
        let made = forge::create_workspace(&at, w::DEFAULT_BUDGET, format).expect("created");
        assert_eq!(w::supports(&made, "attempt-failure"), version == 8);
        made.close().expect("close");
        let before = std::fs::read(at.join("workspace.json")).expect("envelope");
        let opened = forge::open_workspace(at.to_str().expect("UTF-8"), &made.identity)
            .expect("each opens under its own version");
        assert_eq!(opened.format, format);
        let stored: i64 = (opened.r#use().expect("use"))
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .expect("user_version");
        assert_eq!(stored, version);
        opened.close().expect("close");
        assert_eq!(
            std::fs::read(at.join("workspace.json")).expect("envelope"),
            before
        );
        // An envelope that names the other version does not open the same store.
        let other = format!("pietto.job-workspace.v{}", 15 - version);
        let text = String::from_utf8(before).expect("ASCII");
        std::fs::write(at.join("workspace.json"), text.replace(format, &other)).expect("relabel");
        assert!(forge::open_workspace(at.to_str().expect("UTF-8"), &made.identity).is_err());
    }
}

/// tests/test_jobs_collection.py::test_v7_is_an_explicit_closed_capability_set
#[test]
fn test_v7_is_an_explicit_closed_capability_set() {
    let root = forge::scratch("s17-v7");
    if !forge::qualified(&root) {
        return;
    }
    let (v6, v7) = (schema_names(w::FORMAT_V6), schema_names(w::FORMAT_V7));
    let added: BTreeSet<&str> = v7.difference(&v6).map(String::as_str).collect();
    let mut expected: BTreeSet<&str> = [
        "runtime_owner",
        "admission",
        "admission_settlement",
        "chunk_claim",
        "chunk_claim_admission",
        "generation_retirement",
        "collection",
        "tombstone",
        "removal",
    ]
    .into();
    expected.extend(added.iter().filter(|n| n.starts_with("sqlite_autoindex_")));
    assert_eq!(added, expected);
    let (rows6, rows7) = (
        w::expected_schema(w::FORMAT_V6).expect("v6"),
        w::expected_schema(w::FORMAT_V7).expect("v7"),
    );
    assert!(rows6.iter().all(|row| rows7.contains(row)));
    let at = root.join("v7");
    let workspace = forge::create_workspace(&at, w::DEFAULT_BUDGET, w::FORMAT_V7).expect("v7");
    assert!(w::supports(&workspace, "bounded-job-runtime"));
    assert!(w::supports(&workspace, "concurrent-gc"));
    assert_eq!(
        features(&at),
        "\"features\":[\"result-chunks\",\"saved-replay\",\"extraction-resume\",\"cooperative-delivery\",\"complete-publication\",\"bounded-job-runtime\",\"concurrent-gc\"]"
    );
    let version: i64 = (workspace.r#use().expect("use"))
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .expect("user_version");
    assert_eq!(version, 7);
    workspace.close().expect("close");
    (forge::open_workspace(at.to_str().expect("UTF-8"), &workspace.identity).expect("open"))
        .close()
        .expect("close");
    let raw = std::fs::read(at.join("workspace.json")).expect("envelope");
    let replace = |from: &str, to: &str| -> Vec<u8> {
        String::from_utf8(raw.clone())
            .expect("ASCII")
            .replace(from, to)
            .into_bytes()
    };
    for bad in [
        replace(",\"concurrent-gc\"", ""),
        replace(",\"bounded-job-runtime\"", ""),
        replace("job-workspace.v7", "job-workspace.v9"),
        replace("job-workspace.v7", "job-workspace.v6"),
    ] {
        raises_store(w::read_envelope(&bad), "WORKSPACE_FORMAT");
    }
    // v6 and older: S17 refuses before any change; capture needs no admission.
    let old = forge::store(
        &root.join("v6"),
        &forge::small().template,
        &[PyValue::Int(1.into())],
        w::FORMAT_V6,
    );
    let before = rows(&old.workspace, "SELECT * FROM operation", &[]);
    raises_store(
        rt::claim_runtime(&old.workspace, &rt::Policy::default()),
        "WORKSPACE_RUNTIME_FORMAT",
    );
    raises_store(
        col::retire_generation(&old.publisher, &old.generation, &forge::op()),
        "WORKSPACE_COLLECTION_FORMAT",
    );
    raises_store(
        col::protection(&old.workspace, &old.job),
        "WORKSPACE_COLLECTION_FORMAT",
    );
    assert_eq!(rows(&old.workspace, "SELECT * FROM operation", &[]), before);
    let session = begin(&old.publisher, &old.generation, &old.binding, &[]).session;
    let staged = stage_frame(&session, 2, 64, None).expect("stage_frame");
    session.publish(&staged, &forge::op()).expect("publish");
    let life = Path::new(&old.workspace.root)
        .join("locks")
        .join(format!("{}.life", old.generation));
    assert!(!life.exists());
    let classes: BTreeSet<&str> = (c::classify_files(&old.workspace).expect("classify").iter())
        .map(|(key, _)| *key)
        .collect();
    assert_eq!(
        classes,
        ["referenced", "missing", "orphans", "staging", "foreign"].into()
    );
}

/// tests/test_jobs_collection.py::test_v7_capture_without_admission_refuses_before_any_file
///
/// `session.admission = object()` is type-enforced (`CaptureSession::admission` holds only an
/// `Arc<rt::Admission>`); a released admission, no authority either, stands in for it.
#[test]
fn test_v7_capture_without_admission_refuses_before_any_file() {
    let Some(x) = setup("s17-no-admission") else {
        return;
    };
    let session = begin(&x.st.publisher, &x.st.generation, &x.st.binding, &[]).session;
    raises_store(
        stage_frame(&session, 2, 64, None),
        "RUNTIME_ADMISSION_REQUIRED",
    );
    assert!(files(&x.st.workspace).is_empty());
    assert_eq!(
        count(&x.st.workspace, "SELECT count(*) FROM chunk_claim"),
        0
    );
    let released = grant(&x, &x.st.generation);
    x.runtime.release(&released).expect("release");
    *session.admission.borrow_mut() = Some(released);
    raises_store(
        session._claim(&x.st.workspace, &format!("chk-{}", "0".repeat(32)), 10),
        "RUNTIME_ADMISSION_REQUIRED",
    );
}

/// tests/test_jobs_collection.py::test_claims_precede_files_and_bind_publication
#[test]
fn test_claims_precede_files_and_bind_publication() {
    let Some(x) = setup("s17-claims") else {
        return;
    };
    let ws = &x.st.workspace;
    let admission = grant(&x, &x.st.generation);
    let session = admitted(&x, &x.st.generation, &admission, &[]).session;
    let staged = stage_frame(&session, 3, 64, None).expect("stage_frame");
    assert_eq!(
        rows(
            ws,
            "SELECT chunk, attempt, admission, bytes FROM chunk_claim",
            &[]
        ),
        [vec![
            t(&staged.identity),
            t(&session.attempt.identity),
            t(&admission.identity),
            super::i(staged.size),
        ]]
    );
    assert_eq!(files(ws), [("chunks".to_owned(), staged.name.clone())]);
    // The claim is bound into the publication transaction (exact object/size).
    let forged = Arc::new(StagedChunk {
        session: staged.session,
        identity: staged.identity.clone(),
        start: staged.start,
        stop: staged.stop,
        batches: staged.batches,
        name: staged.name.clone(),
        size: staged.size + 1,
        digest: staged.digest.clone(),
        descriptor: staged.descriptor.clone(),
        device: staged.device,
        inode: staged.inode,
        changed: staged.changed,
    });
    (session._staged.borrow_mut()).insert(staged.identity.clone(), Arc::clone(&forged));
    raises_store(session.publish(&forged, &forge::op()), "CHUNK_CLAIM");
    (session._staged.borrow_mut()).insert(staged.identity.clone(), Arc::clone(&staged));
    session.publish(&staged, &forge::op()).expect("publish");
    let fact = x.runtime.release(&admission).expect("release");
    assert_eq!(
        fact.settlement,
        Some((x.runtime.owner.epoch, "RELEASED".to_owned(), staged.size))
    );
    assert_eq!(verify_store(ws).expect("verify")["claims"], 1);
}

/// tests/test_jobs_collection.py::test_allowance_is_exact_per_admission
#[test]
fn test_allowance_is_exact_per_admission() {
    let Some(x) = setup("s17-allowance") else {
        return;
    };
    let ws = &x.st.workspace;
    let admission = (x.runtime.grant(&x.st.job, unit(&x, &x.st.generation, 1000))).expect("grant");
    let session = admitted(&x, &x.st.generation, &admission, &[]).session;
    let first = stage_frame(&session, 1, 64, None).expect("stage_frame");
    assert!(first.size < 1000);
    raises_store(stage_frame(&session, 1, 2000, None), "RUNTIME_ALLOWANCE");
    // Refused before the file exists: no name, no claim, an honest hole.
    assert_eq!(files(ws).len(), 1);
    assert_eq!(count(ws, "SELECT count(*) FROM chunk_claim"), 1);
    x.runtime.release(&admission).expect("release");
    raises_store(
        session._claim(ws, &format!("chk-{}", "1".repeat(32)), 10),
        "RUNTIME_ADMISSION_REQUIRED",
    );
}

/// The claims keep the files of a v7 or v8 workspace within its budget, and no call looks at the
/// files that are there. Captures go on until the store has no room for one or for its next step,
/// and each leaves a file that no checkpoint names. A collection gives the room of the files that
/// it removes back.
#[test]
fn test_claims_keep_the_files_within_the_budget() {
    const BUDGET: i64 = 2 * w::MIN_BUDGET;
    let policy = policy_for(BUDGET, 65536);
    for format in [w::FORMAT_V7, w::FORMAT_V8] {
        let root = forge::scratch("s17-budget");
        if !forge::qualified(&root) {
            return;
        }
        let path = root.join("workspace");
        let workspace = forge::create_workspace(&path, BUDGET, format).expect("create_workspace");
        let values = [PyValue::Int(1.into())];
        let st = forge::store_in(workspace, &forge::small().template, &values);
        let (at, identity) = (&st.workspace.root, &st.workspace.identity);
        let runtime = rt::open_runtime(at, identity, &policy, w::Number::Float(5.0));
        let runtime = runtime.expect("open_runtime");
        let x = X { st, runtime, root };
        let ws = &x.st.workspace;
        let generations: Vec<String> = (0..8).map(|_| another(&x)).collect();
        // Blocks of 1 MiB until one capture has claimed all that it may.
        let fill = |generation: &str, admission: &Arc<rt::Admission>| -> JobResult<()> {
            let o = try_begin(&x.st.publisher, generation, &x.st.binding, &[])?;
            *o.session.admission.borrow_mut() = Some(Arc::clone(admission));
            let mut last: Option<Arc<StagedChunk>> = None;
            loop {
                let staged = match stage_frame(&o.session, 1, 1 << 20, None) {
                    Err(e) if e.category() == Some("RUNTIME_ALLOWANCE") => break,
                    staged => staged?,
                };
                assert!(size_of(Path::new(&ws.root)) <= BUDGET, "{format}");
                if let Some(before) = last.replace(staged) {
                    o.session.publish(&before, &forge::op())?;
                }
            }
            // The budget also holds what an open admission has not claimed.
            verify_store(ws)?;
            o.close_owner(o.session._observed.get(), Close::default());
            o.end_and_record(&x.st.publisher);
            Ok(())
        };
        // A call that added the sizes of the files up would find the budget used.
        w::ACCOUNTED.set(Some(BUDGET));
        let mut next = generations.iter();
        let refused = loop {
            let generation = next.next().expect("the budget never refused");
            let wanted = unit(&x, generation, policy.durable);
            let filled = x.runtime.grant(&x.st.job, wanted).and_then(|admission| {
                let filled = fill(generation, &admission);
                x.runtime.release(&admission).expect("release");
                filled
            });
            if filled.is_err() {
                break filled;
            }
        };
        w::ACCOUNTED.set(None);
        raises_store(refused, "WORKSPACE_BUDGET");
        verify_store(ws).expect("verify");
        assert!(size_of(Path::new(&ws.root)) > policy.durable, "{format}");
        retire(&x, &generations[0]).expect("retire");
        assert!(!collect(&x).expect("collect").removed.is_empty());
        let wanted = unit(&x, next.next().expect("a generation"), policy.durable);
        let admission = x.runtime.grant(&x.st.job, wanted).expect("room again");
        x.runtime.release(&admission).expect("release");
        verify_store(ws).expect("verify");
    }
}

/// The bytes of every file below `path`.
fn size_of(path: &Path) -> i64 {
    let state = path.symlink_metadata().expect("a file");
    if !state.is_dir() {
        return state.len() as i64;
    }
    let below = std::fs::read_dir(path).expect("a directory");
    below
        .map(|item| size_of(&item.expect("entry").path()))
        .sum()
}

/// tests/test_jobs_collection.py::test_retirement_is_explicit_monotone_and_fenced
#[test]
fn test_retirement_is_explicit_monotone_and_fenced() {
    let Some(x) = setup("s17-retire") else {
        return;
    };
    let (ws, publisher) = (&x.st.workspace, &x.st.publisher);
    let admission = grant(&x, &x.st.generation);
    let o = admitted(&x, &x.st.generation, &admission, &[]);
    let staged = stage_frame(&o.session, 2, 64, None).expect("stage_frame");
    o.session.publish(&staged, &forge::op()).expect("publish");
    raises_store(retire(&x, &x.st.generation), "ATTEMPT_OPEN");
    o.close_owner(o.session._observed.get(), Close::default());
    o.end_and_record(publisher);
    x.runtime.release(&admission).expect("release");
    let before = history(&x);
    let operation = forge::op();
    let first = col::retire_generation(publisher, &x.st.generation, &operation).expect("retire");
    assert_eq!(first.observation, "COMMITTED_THIS_CALL");
    let again = col::retire_generation(publisher, &x.st.generation, &operation).expect("replay");
    assert_eq!(again.observation, "PREVIOUSLY_COMMITTED");
    raises_store(retire(&x, &x.st.generation), "GENERATION_RETIRED");
    // Production, new references and publication of it are refused.
    raises_store(
        s::open_attempt(publisher, &x.st.generation, &x.st.binding, &forge::op()),
        "GENERATION_RETIRED",
    );
    raises_store(
        c::retain_checkpoint(
            publisher,
            &x.st.generation,
            &forge::scope(&[("why", forge::str_json("s17"))]),
            &forge::op(),
            None,
        ),
        "GENERATION_RETIRED",
    );
    let acceptance =
        s13_accept(ws, &x.st.job, &x.st.generation, Accept::default()).expect("accept");
    raises_store(
        r::register_consumer(publisher, &acceptance, &forge::op(), None),
        "GENERATION_RETIRED",
    );
    let acceptance = s16_accept(ws, &x.st.job, &x.st.generation, o.attempt()).expect("accept");
    raises_store(
        p::prepare_publication(publisher, &acceptance, &forge::op()),
        "GENERATION_RETIRED",
    );
    assert_eq!(history(&x), one_more(&before));
    // Cancellation may coexist with retirement but never performs it.
    let other = another(&x);
    s::cancel_job(publisher, &forge::op()).expect("cancel");
    assert_eq!(
        forge::text(&retire(&x, &other).expect("retire"), "generation"),
        other
    );
    assert_eq!(verify_store(ws).expect("verify")["retirements"], 2);
}

/// tests/test_jobs_collection.py::test_publication_and_retirement_are_mutually_ordered
#[test]
fn test_publication_and_retirement_are_mutually_ordered() {
    let Some(x) = setup("s17-ordered") else {
        return;
    };
    let (ws, job, publisher) = (&x.st.workspace, &x.st.job, &x.st.publisher);
    let first = captured(&x, &[2, 2], None);
    s16_publish(ws, job, publisher, &x.st.generation, first.attempt()).expect("publish");
    raises_store(retire(&x, &x.st.generation), "GENERATION_PUBLISHED");
    // Retirement first: the later preparation (a new reference) refuses.
    let other = another(&x);
    let second = captured(&x, &[1], Some(&other));
    retire(&x, &other).expect("retire");
    raises_store(
        s16_publish(ws, job, publisher, &other, second.attempt()),
        "GENERATION_RETIRED",
    );
    // Publication survives cancel, reader close and every collection attempt.
    s::cancel_job(publisher, &forge::op()).expect("cancel");
    let report = collect(&x).expect("collect");
    let tombstoned: BTreeSet<String> = texts(ws, "SELECT chunk FROM tombstone")
        .into_iter()
        .collect();
    let snapshot = c::checkpoint_snapshot(ws, job, &x.st.generation, None).expect("snapshot");
    assert!(
        snapshot
            .members
            .iter()
            .all(|m| !tombstoned.contains(&m.chunk))
    );
    assert!(present(&x, None).iter().all(|p| *p));
    assert_eq!(report.decided[0].1, other);
    assert!(
        p::publication(ws, job, &x.st.generation)
            .expect("publication")
            .is_some()
    );
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_collection.py::test_latest_checkpoint_and_islands_protect_until_retirement
#[test]
fn test_latest_checkpoint_and_islands_protect_until_retirement() {
    let Some(x) = setup("s17-islands") else {
        return;
    };
    let ws = &x.st.workspace;
    let admission = grant(&x, &x.st.generation);
    let o = admitted(&x, &x.st.generation, &admission, &[]);
    let staged: Vec<_> = (0..3)
        .map(|_| stage_frame(&o.session, 2, 64, None).expect("stage_frame"))
        .collect();
    // An island after a hole: [0, 2) and [4, 6) published, [2, 4) never.
    o.session
        .publish(&staged[0], &forge::op())
        .expect("publish");
    o.session
        .publish(&staged[2], &forge::op())
        .expect("publish");
    o.close_owner(
        2,
        Close {
            source: "FAILED",
            transaction: "ROLLBACK_ACK",
            delivery: "FAILED",
            primary: Some(("read", "SIMULATED")),
            ..Close::default()
        },
    );
    *o.session._terminal.borrow_mut() = Some("FAILED".to_owned());
    o.end_and_record(&x.st.publisher);
    x.runtime.release(&admission).expect("release");
    let report = collect(&x).expect("collect");
    // The never-published staged file is abandoned (terminal attempt); the latest
    // checkpoint's members, including the island, are protected.
    assert_eq!(report.decided.iter().map(|d| d.2).collect::<Vec<_>>(), [1]);
    assert_eq!(
        texts(ws, "SELECT chunk FROM tombstone"),
        [staged[1].identity.clone()]
    );
    assert!(present(&x, None).iter().all(|p| *p));
    let protection = col::protection(ws, &x.st.job).expect("protection");
    let [generation] = protection.as_slice() else {
        panic!("{protection:?}");
    };
    assert_eq!(
        generation
            .roots
            .iter()
            .map(|r| r.0.as_str())
            .collect::<Vec<_>>(),
        ["LATEST"]
    );
    let members: BTreeSet<String> = (c::checkpoint_snapshot(ws, &x.st.job, &x.st.generation, None)
        .expect("snapshot"))
    .members
    .into_iter()
    .map(|m| m.chunk)
    .collect();
    assert_eq!(members, generation.protected);
    retire(&x, &x.st.generation).expect("retire");
    let report = collect(&x).expect("collect");
    let mut removed: Vec<&str> = report.removed.iter().map(|r| r.1.as_str()).collect();
    removed.sort_unstable();
    assert_eq!(removed, ["UNLINKED", "UNLINKED"]);
    assert!(present(&x, None).iter().all(|p| !*p));
    verify_store(ws).expect("verify");
}

/// A root that `test_each_root_protects_alone_and_together` holds.
enum Held {
    Release(String),
    Close(Box<c::SnapshotReader>),
}

/// tests/test_jobs_collection.py::test_each_root_protects_alone_and_together
#[test]
fn test_each_root_protects_alone_and_together() {
    for root in ["EXPLICIT", "CONSUMER", "PREPARATION", "READER", "ALL"] {
        let Some(x) = setup("s17-roots") else {
            return;
        };
        let (ws, job, publisher) = (&x.st.workspace, &x.st.job, &x.st.publisher);
        let first = captured(&x, &[2, 2], None);
        let mut roots = Vec::new();
        let any = |name: &str| root == name || root == "ALL";
        if any("EXPLICIT") {
            let held = c::retain_checkpoint(
                publisher,
                &x.st.generation,
                &forge::scope(&[("why", forge::str_json("s17"))]),
                &forge::op(),
                None,
            )
            .expect("retain");
            roots.push(Held::Release(held.retention.expect("a retention")));
        }
        if any("CONSUMER") {
            let acceptance =
                s13_accept(ws, job, &x.st.generation, Accept::default()).expect("accept");
            let result =
                r::register_consumer(publisher, &acceptance, &forge::op(), None).expect("register");
            roots.push(Held::Release(forge::text(&result, "retention")));
        }
        if any("PREPARATION") {
            let acceptance =
                s16_accept(ws, job, &x.st.generation, first.attempt()).expect("accept");
            let prepared =
                p::prepare_publication(publisher, &acceptance, &forge::op()).expect("prepare");
            roots.push(Held::Release(prepared.retention.clone()));
        }
        if any("READER") {
            let snapshot =
                c::checkpoint_snapshot(ws, job, &x.st.generation, None).expect("snapshot");
            roots.push(Held::Close(Box::new(
                reader(&x, &snapshot).expect("reader"),
            )));
        }
        retire(&x, &x.st.generation).expect("retire");
        let blocked = !collect(&x).expect("collect").blocked.is_empty();
        while !roots.is_empty() {
            let report = collect(&x).expect("collect");
            assert!(report.decided.is_empty(), "{root}");
            assert!(present(&x, None).iter().all(|p| *p), "{root}");
            assert!(!report.busy.is_empty() || blocked, "{root}");
            match roots.remove(0) {
                Held::Release(retention) => {
                    c::release_retention(publisher, &retention, &forge::op()).expect("release");
                }
                Held::Close(reader) => reader.close(),
            }
        }
        let report = collect(&x).expect("collect");
        assert!(!report.decided.is_empty(), "{root}");
        assert!(present(&x, None).iter().all(|p| !*p), "{root}");
        verify_store(ws).expect("verify");
    }
}

/// tests/test_jobs_collection.py::test_retired_generation_with_live_consumer_then_released
#[test]
fn test_retired_generation_with_live_consumer_then_released() {
    let Some(x) = setup("s17-consumer") else {
        return;
    };
    let (ws, job, publisher) = (&x.st.workspace, &x.st.job, &x.st.publisher);
    captured(&x, &[2, 1], None);
    let acceptance = s13_accept(ws, job, &x.st.generation, Accept::default()).expect("accept");
    let registered =
        r::register_consumer(publisher, &acceptance, &forge::op(), None).expect("register");
    retire(&x, &x.st.generation).expect("retire");
    // Existing valid fixed-scope use continues under the original rules.
    let replay = r::open_replay(publisher, &acceptance, &forge::op()).expect("open_replay");
    let (extents, end) = drain(&replay, 2);
    assert_eq!(extents, [(0, 2), (2, 3)]);
    assert_eq!(end.terminal, r::EXHAUSTED);
    replay.close();
    assert!(collect(&x).expect("collect").decided.is_empty());
    // A new consumer of a retired generation is refused.
    let fresh = s13_accept(ws, job, &x.st.generation, Accept::default()).expect("accept");
    raises_store(
        r::register_consumer(publisher, &fresh, &forge::op(), None),
        "GENERATION_RETIRED",
    );
    c::release_retention(
        publisher,
        &forge::text(&registered, "retention"),
        &forge::op(),
    )
    .expect("release");
    let report = collect(&x).expect("collect");
    assert_eq!(report.decided[0].2, 2);
    assert_eq!(
        states(&x, &x.st.generation),
        ["REMOVED_OBSERVED", "REMOVED_OBSERVED"]
    );
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_collection.py::test_retired_committed_generation_is_collected_with_history_intact
#[test]
fn test_retired_committed_generation_is_collected_with_history_intact() {
    let Some(x) = setup("s17-positive") else {
        return;
    };
    let (ws, job) = (&x.st.workspace, &x.st.job);
    let session = captured(&x, &[2, 1, 3], None);
    let snapshot = c::checkpoint_snapshot(ws, job, &x.st.generation, None).expect("snapshot");
    let sizes: i64 = snapshot.members.iter().map(|m| m.bytes).sum();
    let claimed = charged(ws, "claimed");
    let before = history(&x);
    retire(&x, &x.st.generation).expect("retire");
    assert_eq!(states(&x, &x.st.generation), ["RETIRED_UNPROTECTED"; 3]);
    let report = collect(&x).expect("collect");
    assert_eq!(report.decided.len(), 1);
    assert_eq!((report.decided[0].2, report.decided[0].3), (3, sizes));
    let mut removed: Vec<&str> = report.removed.iter().map(|r| r.1.as_str()).collect();
    removed.sort_unstable();
    assert_eq!(removed, ["UNLINKED"; 3]);
    assert!(files(ws).is_empty());
    assert_eq!(charged(ws, "removed"), sizes);
    assert_eq!(charged(ws, "claimed"), claimed);
    assert_eq!(charged(ws, "decided_unremoved"), 0);
    // History stays: chunks, checkpoints, members, attempts and operations.
    assert_eq!(history(&x), one_more(&before));
    let again = c::checkpoint_snapshot(ws, job, &x.st.generation, None).expect("snapshot");
    assert_eq!(again.members, snapshot.members);
    assert_eq!(classified(ws, "missing"), Vec::<String>::new());
    assert_eq!(classified(ws, "removed").len(), 3);
    assert_eq!(classified(ws, "referenced"), Vec::<String>::new());
    // Current use refuses explicitly; nothing is resurrected or refetched.
    raises_store(reader(&x, &again), "CHUNK_COLLECTED");
    let repeat = collect(&x).expect("collect");
    assert!(repeat.decided.is_empty() && repeat.removed.is_empty() && repeat.resumed.is_empty());
    let counts = verify_store(ws).expect("verify");
    assert_eq!(
        (
            counts["collections"],
            counts["tombstones"],
            counts["removals"]
        ),
        (1, 3, 3)
    );
    assert!(
        texts(ws, "SELECT attempt FROM attempt_terminal").contains(&session.attempt().to_owned())
    );
}

/// tests/test_jobs_collection.py::test_stale_snapshot_and_reader_orders_in_process
///
/// Python reads through the reader's private directory descriptor; here the chunks directory
/// is opened anew (the same file, read while the reader's lease is held).
#[test]
fn test_stale_snapshot_and_reader_orders_in_process() {
    let Some(x) = setup("s17-stale") else {
        return;
    };
    let ws = &x.st.workspace;
    captured(&x, &[2, 2], None);
    let snapshot = c::checkpoint_snapshot(ws, &x.st.job, &x.st.generation, None).expect("snapshot");
    retire(&x, &x.st.generation).expect("retire");
    // Reader first: the collector reports the subject busy and waits for nobody.
    let held = reader(&x, &snapshot).expect("reader");
    let member = &snapshot.members[0];
    let directory = ws.directory("chunks").expect("chunks");
    let data = k::read_chunk_file(
        std::os::fd::AsFd::as_fd(&directory),
        &member.file,
        member.bytes,
        &member.digest,
    )
    .expect("read_chunk_file");
    let report = collect(&x).expect("collect");
    assert_eq!(report.busy, std::slice::from_ref(&x.st.generation));
    assert!(report.decided.is_empty());
    held.close();
    // Collector first: the stale snapshot (taken earlier) is refused at use.
    assert!(!collect(&x).expect("collect").decided.is_empty());
    raises_store(reader(&x, &snapshot), "CHUNK_COLLECTED");
    assert_eq!(&data[..16], k::MAGIC);
}

/// tests/test_jobs_collection.py::test_busy_subject_does_not_block_other_generations
#[test]
fn test_busy_subject_does_not_block_other_generations() {
    let Some(x) = setup("s17-busy") else {
        return;
    };
    let other = another(&x);
    captured(&x, &[1], None);
    captured(&x, &[1], Some(&other));
    for generation in [&x.st.generation, &other] {
        retire(&x, generation).expect("retire");
    }
    let lease =
        k::Lease::new(&x.st.workspace, &x.st.generation, false, k::MAX_LEASE_WAIT).expect("lease");
    let report = collect(&x).expect("collect");
    lease.close();
    assert_eq!(report.busy, std::slice::from_ref(&x.st.generation));
    assert_eq!(
        report
            .decided
            .iter()
            .map(|d| d.1.clone())
            .collect::<Vec<_>>(),
        [other]
    );
    assert_eq!(
        (collect(&x).expect("collect").decided.iter())
            .map(|d| d.1.clone())
            .collect::<Vec<_>>(),
        std::slice::from_ref(&x.st.generation)
    );
}

/// tests/test_jobs_collection.py::test_fully_protected_workspace_reports_honest_reasons
#[test]
fn test_fully_protected_workspace_reports_honest_reasons() {
    let Some(x) = setup("s17-honest") else {
        return;
    };
    captured(&x, &[1, 1], None);
    let report = collect(&x).expect("collect");
    assert!(report.decided.is_empty() && report.removed.is_empty());
    let reasons = reasons(&report, &x.st.generation);
    assert!(reasons.contains(&reason(&[None, Some("NOT_RETIRED")])));
    assert!(
        reasons
            .iter()
            .any(|item| item.starts_with("[\"ROOT\",\"LATEST\","))
    );
}

/// tests/test_jobs_collection.py::test_live_stage_is_kept_abandoned_claim_is_collected
#[test]
fn test_live_stage_is_kept_abandoned_claim_is_collected() {
    let Some(x) = setup("s17-live") else {
        return;
    };
    let ws = &x.st.workspace;
    let admission = grant(&x, &x.st.generation);
    let o = admitted(&x, &x.st.generation, &admission, &[]);
    let live = stage_frame(&o.session, 2, 64, None).expect("stage_frame");
    let report = collect(&x).expect("collect");
    assert!(report.decided.is_empty());
    assert!(
        reasons(&report, &x.st.generation)
            .contains(&reason(&[Some(&live.identity), Some("OWNER_LIVE")]))
    );
    o.close_owner(2, Close::default());
    o.end_and_record(&x.st.publisher);
    x.runtime.release(&admission).expect("release");
    let report = collect(&x).expect("collect");
    assert_eq!(
        report.removed,
        [(live.identity.clone(), "UNLINKED".to_owned())]
    );
    match o.session.publish(&live, &forge::op()) {
        Err(JobError::Store(e)) if e.0 == "ATTEMPT_TERMINAL" || e.0 == "CHUNK_COLLECTED" => {}
        other => panic!("expected ATTEMPT_TERMINAL|CHUNK_COLLECTED, got {other:?}"),
    }
    assert_eq!(texts(ws, "SELECT basis FROM tombstone"), ["ABANDONED"]);
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_collection.py::test_aliases_are_removed_together_and_credited_once
#[test]
fn test_aliases_are_removed_together_and_credited_once() {
    let Some(x) = setup("s17-aliases") else {
        return;
    };
    let ws = &x.st.workspace;
    let admission = grant(&x, &x.st.generation);
    let o = admitted(&x, &x.st.generation, &admission, &[]);
    let session = &o.session;
    let identity = w::new_identity("chk");
    let descriptor = forge::scope(&[
        ("attempt", forge::str_json(&session.attempt.identity)),
        ("batches", forge::int_json(1)),
        ("binding", forge::str_json(&session.record)),
        ("chunk", forge::str_json(&identity)),
        ("contract", forge::str_json(&session.contract)),
        ("coordinates", Json::Null),
        ("generation", forge::str_json(&x.st.generation)),
        ("job", forge::str_json(&x.st.job)),
        ("kind", forge::str_json("ORDINARY")),
        ("rows", forge::int_json(1)),
        ("start", forge::int_json(0)),
        ("stop", forge::int_json(1)),
        ("terminal", Json::Null),
        ("workspace", forge::str_json(&ws.identity)),
    ]);
    let frame = forge::synthetic_frame(1, 64, &forge::unhex(&session.contract));
    let (_text, data) = k::encode_chunk(&descriptor, &frame).expect("encode_chunk");
    session
        ._claim(ws, &identity, i64::try_from(data.len()).expect("size"))
        .expect("claim");
    // The exact state of a death after link and before the staging unlink.
    let staged = Path::new(&ws.root)
        .join("staging")
        .join(format!("{identity}{}", k::STAGED));
    create(&staged, &data);
    std::fs::hard_link(
        &staged,
        Path::new(&ws.root)
            .join("chunks")
            .join(format!("{identity}{}", k::SUFFIX)),
    )
    .expect("link");
    let before = charged(ws, "removed");
    o.close_owner(0, Close::default());
    let owner = o.owner.borrow();
    s::record_attempt(&x.st.publisher, &session.attempt, &*owner, &forge::op())
        .expect("record_attempt");
    x.runtime.release(&admission).expect("release");
    let report = collect(&x).expect("collect");
    assert_eq!(report.removed, [(identity.clone(), "UNLINKED".to_owned())]);
    let objects = texts(ws, "SELECT objects FROM tombstone");
    let Json::Array(objects) = s::_stored(&objects[0]).expect("JSON") else {
        panic!("{objects:?}");
    };
    let mut directories: Vec<String> = Vec::new();
    let mut identities: BTreeSet<String> = BTreeSet::new();
    for object in &objects {
        let Json::Array(fields) = object else {
            panic!("{object:?}");
        };
        directories.push(json(&fields[0]));
        identities.insert(format!("{}/{}", json(&fields[2]), json(&fields[3])));
    }
    directories.sort();
    assert_eq!(directories, ["\"chunks\"", "\"staging\""]);
    assert_eq!(identities.len(), 1);
    assert!(files(ws).is_empty());
    assert_eq!(
        charged(ws, "removed") - before,
        i64::try_from(data.len()).expect("size")
    );
}

/// tests/test_jobs_collection.py::test_foreign_replaced_and_missing_objects_are_refused_and_preserved
#[test]
fn test_foreign_replaced_and_missing_objects_are_refused_and_preserved() {
    let Some(x) = setup("s17-foreign") else {
        return;
    };
    let ws = &x.st.workspace;
    captured(&x, &[1, 1], None);
    let snapshot = c::checkpoint_snapshot(ws, &x.st.job, &x.st.generation, None).expect("snapshot");
    // An unclaimed name is never a candidate (not even when unreferenced).
    let name = format!("chk-{}.chunk", "f".repeat(32));
    let foreign = Path::new(&ws.root).join("chunks").join(&name);
    create(&foreign, b"x");
    assert_eq!(classified(ws, "orphans"), [name]);
    // A committed file missing without a decision is corruption, also retired.
    std::fs::remove_file(chunk_path(&x, &snapshot.members[0])).expect("unlink");
    assert_eq!(
        classified(ws, "missing"),
        [snapshot.members[0].file.clone()]
    );
    let found = col::availability(ws, &x.st.job, &x.st.generation).expect("availability");
    let state = (found.iter())
        .find(|(chunk, _, _)| *chunk == snapshot.members[0].chunk)
        .expect("a state")
        .1;
    assert_eq!(state, "MISSING");
    retire(&x, &x.st.generation).expect("retire");
    // A replaced object (new inode under the old name) is refused too.
    let second = chunk_path(&x, &snapshot.members[1]);
    let data = std::fs::read(&second).expect("read");
    std::fs::remove_file(&second).expect("unlink");
    create(&second, &data);
    let report = collect(&x).expect("collect");
    assert!(report.refused.contains(&(
        snapshot.members[0].chunk.clone(),
        "CHUNK_MISSING".to_owned()
    )));
    // (the replaced file is a new, untracked object; it is decided with its current identity,
    // never trusted from before)
    assert!(foreign.exists());
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_collection.py::test_decided_object_replaced_before_unlink_is_refused
#[test]
fn test_decided_object_replaced_before_unlink_is_refused() {
    let Some(x) = setup("s17-swap") else {
        return;
    };
    let ws = &x.st.workspace;
    captured(&x, &[1], None);
    let snapshot = c::checkpoint_snapshot(ws, &x.st.job, &x.st.generation, None).expect("snapshot");
    retire(&x, &x.st.generation).expect("retire");
    let path = chunk_path(&x, &snapshot.members[0]);
    let swapped = path.clone();
    col::BEFORE_REMOVE.set(Some(Box::new(move || {
        let data = std::fs::read(&swapped).expect("read");
        std::fs::remove_file(&swapped).expect("unlink");
        create(&swapped, &data);
    })));
    let report = collect(&x);
    col::BEFORE_REMOVE.set(None);
    let report = report.expect("collect");
    assert!(!report.decided.is_empty() && report.removed.is_empty());
    assert_eq!(
        report.refused,
        [(
            snapshot.members[0].chunk.clone(),
            "COLLECTION_OBJECT".to_owned()
        )]
    );
    assert!(path.exists());
    let again = collect(&x).expect("collect");
    assert!(!again.refused.is_empty() && again.resumed.is_empty() && path.exists());
    assert_eq!(
        classified(ws, "collected"),
        [snapshot.members[0].file.clone()]
    );
}

/// tests/test_jobs_collection.py::test_injected_cuts_resume_exactly_the_pinned_set
#[test]
fn test_injected_cuts_resume_exactly_the_pinned_set() {
    let Some(x) = setup("s17-cuts") else {
        return;
    };
    let ws = &x.st.workspace;
    captured(&x, &[1, 1], None);
    retire(&x, &x.st.generation).expect("retire");
    // Decision committed, deletion fails before any unlink.
    os_error(with_fault("unlink", || collect(&x)));
    let decided = texts(ws, "SELECT collection FROM tombstone");
    assert_eq!(decided.len(), 2);
    assert_eq!(count(ws, "SELECT count(*) FROM removal"), 0);
    let pending = col::collection_state(ws, &decided[0])
        .expect("collection_state")
        .expect("pending");
    assert_eq!(pending.1[0].3, None);
    // Another candidate appears; a resume must not expand the pinned set.
    let other = another(&x);
    captured(&x, &[1], Some(&other));
    // After the unlink, the directory synchronization fails: nothing recorded.
    os_error(with_fault("sync", || collect(&x)));
    assert_eq!(count(ws, "SELECT count(*) FROM removal"), 0);
    assert_eq!(classified(ws, "collected_absent").len(), 2);
    let report = collect(&x).expect("collect");
    // The earlier unlink was not observed as durable by its caller: ABSENT.
    let mut resumed: Vec<&str> = report.resumed.iter().map(|r| r.1.as_str()).collect();
    resumed.sort_unstable();
    assert_eq!(resumed, ["ABSENT", "ABSENT"]);
    assert!(report.decided.is_empty()); // `other` is not retired
    let state = col::collection_state(ws, &decided[0])
        .expect("collection_state")
        .expect("a state");
    assert_eq!(state.0.3, 2);
    let bases: BTreeSet<Option<String>> = state.1.iter().map(|row| row.3.clone()).collect();
    assert_eq!(bases, [Some("ABSENT".to_owned())].into());
    assert!(
        col::collection_state(ws, &format!("gcd-{}", "0".repeat(32)))
            .expect("collection_state")
            .is_none()
    );
    verify_store(ws).expect("verify");
}

/// Whether a result is the store's JSON refusal (`json.JSONDecodeError`).
fn not_json<T: std::fmt::Debug>(result: &JobResult<T>) -> bool {
    matches!(result, Err(JobError::Py(e)) if e.kind == PyErrorKind::JSONDecodeError)
}

/// tests/test_jobs_collection.py::test_scope_and_pinned_rows_nested_past_the_store_bound_read_as_not_json
#[test]
fn test_scope_and_pinned_rows_nested_past_the_store_bound_read_as_not_json() {
    let Some(x) = setup("s17-nested") else {
        return;
    };
    let ws = &x.st.workspace;
    captured(&x, &[1, 1], None);
    let retention = c::retain_checkpoint(
        &x.st.publisher,
        &x.st.generation,
        &forge::scope(&[("why", forge::str_json("s17"))]),
        &forge::op(),
        None,
    )
    .expect("retain")
    .retention
    .expect("a retention");
    let change = |sql: &str, text: &str, key: &str| super::raw_edit(&ws.root, sql, &[&text, &key]);
    let arrays = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
    let scope = texts(ws, "SELECT scope FROM retention")[0].clone();
    let reason = |text: &str| -> String {
        change(
            "UPDATE retention SET scope = ? WHERE identity = ?",
            text,
            &retention,
        );
        let found = col::protection(ws, &x.st.job);
        change(
            "UPDATE retention SET scope = ? WHERE identity = ?",
            &scope,
            &retention,
        );
        if not_json(&found) {
            return "not JSON".to_owned();
        }
        (found.expect("protection").iter())
            .flat_map(|item| item.roots.iter())
            .find(|root| root.1.as_deref() == Some(retention.as_str()))
            .expect("the root")
            .0
            .clone()
    };
    // Beside a string of brackets, so the row has more brackets than levels.
    let scoped = |depth: usize| format!("{{\"why\":\"[{{\",\"x\":{}}}", arrays(depth - 1));
    assert_eq!(reason("not json"), "not JSON");
    assert_eq!(reason(&scoped(MAX_DEPTH)), "EXPLICIT");
    for depth in [MAX_DEPTH + 1, 100_000] {
        assert_eq!(reason(&scoped(depth)), "not JSON");
    }
    c::release_retention(&x.st.publisher, &retention, &forge::op()).expect("release");
    retire(&x, &x.st.generation).expect("retire");
    // Decision committed, deletion cut before any unlink: both members pinned.
    os_error(with_fault("unlink", || collect(&x)));
    let chunk = texts(ws, "SELECT chunk FROM tombstone ORDER BY chunk")[0].clone();
    let resumed = |text: &str| -> Result<Vec<String>, &'static str> {
        change(
            "UPDATE tombstone SET objects = ? WHERE chunk = ?",
            text,
            &chunk,
        );
        let report = collect(&x);
        if not_json(&report) {
            return Err("not JSON");
        }
        let mut bases: Vec<String> = (report.expect("collect").resumed.into_iter())
            .map(|r| r.1)
            .collect();
        bases.sort();
        Ok(bases)
    };
    // One alias whose name is absent, with its unused ctime nested.
    let pinned = |depth: usize| format!("[[\"chunks\",\"[{{\",0,0,{},0]]", arrays(depth - 2));
    for text in [
        "not json".to_owned(),
        pinned(MAX_DEPTH + 1),
        pinned(100_000),
    ] {
        assert_eq!(resumed(&text), Err("not JSON"));
    }
    assert_eq!(
        resumed(&pinned(MAX_DEPTH)),
        Ok(vec!["ABSENT".to_owned(), "UNLINKED".to_owned()])
    );
}

/// tests/test_jobs_collection.py::test_decision_commit_unknown_is_queried_not_repeated
#[test]
fn test_decision_commit_unknown_is_queried_not_repeated() {
    let Some(x) = setup("s17-unknown") else {
        return;
    };
    let ws = &x.st.workspace;
    captured(&x, &[2], None);
    retire(&x, &x.st.generation).expect("retire");
    // The first commit of the pass is lost after it happened.
    w::COMMIT_FAULT.set(Some(true));
    let lost = collect(&x);
    w::COMMIT_FAULT.set(None);
    raises_store(lost, "STORE_COMMIT_UNKNOWN");
    // The decision exists (COMMIT happened); the next pass resumes it.
    assert_eq!(count(ws, "SELECT count(*) FROM tombstone"), 1);
    let report = collect(&x).expect("collect");
    assert!(!report.resumed.is_empty() && report.decided.is_empty());
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_collection.py::test_verify_store_rejects_v7_damages
///
/// Python points the verifier's `read` at a damaged backup of the store; here the verifier
/// opens a damaged copy of the closed workspace.
#[test]
fn test_verify_store_rejects_v7_damages() {
    let cases: [(&str, Option<&str>); 7] = [
        ("unchanged_copy", None),
        (
            "protected_tombstone",
            Some("STORE_INVARIANT_TOMBSTONE_ROOTS"),
        ),
        ("retired_published", Some("STORE_INVARIANT_RETIREMENT_ROWS")),
        ("chunk_without_claim", Some("STORE_INVARIANT_CLAIM_HISTORY")),
        (
            "settlement_claimed",
            Some("STORE_INVARIANT_SETTLEMENT_ROWS"),
        ),
        ("over_allowance", Some("STORE_INVARIANT_ADMISSION_ROWS")),
        ("removal_runtime", Some("STORE_INVARIANT_INTEGRITY")),
    ];
    for (case, code) in cases {
        let Some(x) = setup("s17-damage") else {
            return;
        };
        let (ws, job, publisher) = (&x.st.workspace, &x.st.job, &x.st.publisher);
        let first = captured(&x, &[1, 1], None);
        s16_publish(ws, job, publisher, &x.st.generation, first.attempt()).expect("publish");
        let other = another(&x);
        captured(&x, &[1], Some(&other));
        retire(&x, &other).expect("retire");
        collect(&x).expect("collect");
        verify_store(ws).expect("verify");
        let member = (c::checkpoint_snapshot(ws, job, &x.st.generation, None).expect("snapshot"))
            .members[0]
            .clone();
        let forged = w::new_identity("gcd");
        let objects = format!("[[\"chunks\",\"{}\",1,1,1,{}]]", member.file, member.bytes);
        let statement = match case {
            "unchanged_copy" => String::new(),
            "protected_tombstone" => format!(
                "INSERT INTO collection(identity, job, generation, runtime, members) VALUES ('{forged}', '{job}', '{generation}', 1, 1); INSERT INTO tombstone(chunk, collection, generation, basis, objects, bytes) VALUES ('{chunk}', '{forged}', '{generation}', 'RETIRED', '{objects}', {bytes});",
                generation = x.st.generation,
                chunk = member.chunk,
                bytes = member.bytes,
            ),
            "retired_published" => format!(
                "INSERT INTO generation_retirement SELECT '{}', job, publisher_epoch, publisher_instance FROM generation_retirement LIMIT 1;",
                x.st.generation
            ),
            "chunk_without_claim" => {
                format!("DELETE FROM chunk_claim WHERE chunk = '{}';", member.chunk)
            }
            "settlement_claimed" => {
                "UPDATE admission_settlement SET claimed = claimed + 1;".to_owned()
            }
            "over_allowance" => "UPDATE admission SET durable = 1;".to_owned(),
            "removal_runtime" => "UPDATE removal SET runtime = 0;".to_owned(),
            other => panic!("{other}"),
        };
        let _report = x.runtime.close(5.0);
        publisher.close().expect("close");
        ws.close().expect("close");
        let root = Path::new(&ws.root);
        let copy = x
            .root
            .join(format!("damage-{}", &w::new_identity("op")[3..11]));
        copy_tree(root, &copy);
        let connection = rusqlite::Connection::open(copy.join("store.sqlite")).expect("connect");
        connection
            .execute_batch(&format!("PRAGMA foreign_keys = OFF; {statement}"))
            .expect(case);
        drop(connection);
        let damaged =
            forge::open_workspace(copy.to_str().expect("UTF-8"), &ws.identity).expect("open");
        let verified = verify_store(&damaged);
        damaged.close().expect("close");
        match (code, verified) {
            (None, Ok(counts)) => assert_eq!(counts["removals"], 1, "{case}"),
            (Some(code), Err(JobError::Store(e))) if e.0.starts_with(code) => {}
            (code, other) => panic!("{case}: expected {code:?}, got {other:?}"),
        }
    }
}

/// tests/test_jobs_collection.py::test_bounded_partial_deletion_keeps_each_member_state
#[test]
fn test_bounded_partial_deletion_keeps_each_member_state() {
    let Some(x) = setup("s17-bounded") else {
        return;
    };
    captured(&x, &[1, 1, 1], None);
    retire(&x, &x.st.generation).expect("retire");
    let first = collect_by(&x, 1, col::MAX_GENERATIONS).expect("collect");
    assert_eq!(first.decided.iter().map(|d| d.2).collect::<Vec<_>>(), [1]);
    assert_eq!(first.removed.len(), 1);
    assert_eq!(
        states(&x, &x.st.generation),
        [
            "REMOVED_OBSERVED",
            "RETIRED_UNPROTECTED",
            "RETIRED_UNPROTECTED"
        ]
    );
    let second = collect_by(&x, 2, col::MAX_GENERATIONS).expect("collect");
    assert_eq!(second.decided.iter().map(|d| d.2).collect::<Vec<_>>(), [2]);
    assert!(files(&x.st.workspace).is_empty());
    verify_store(&x.st.workspace).expect("verify");
}

/// tests/test_jobs_collection.py::test_a_symlink_at_a_claimed_name_is_refused_and_kept
#[test]
fn test_a_symlink_at_a_claimed_name_is_refused_and_kept() {
    let Some(x) = setup("s17-symlink") else {
        return;
    };
    let ws = &x.st.workspace;
    let admission = grant(&x, &x.st.generation);
    let o = admitted(&x, &x.st.generation, &admission, &[]);
    let identity = w::new_identity("chk");
    o.session._claim(ws, &identity, 100).expect("claim");
    let link = Path::new(&ws.root)
        .join("staging")
        .join(format!("{identity}{}", k::STAGED));
    std::os::unix::fs::symlink("/etc/hostname", &link).expect("symlink");
    o.close_owner(0, Close::default());
    let owner = o.owner.borrow();
    s::record_attempt(&x.st.publisher, &o.session.attempt, &*owner, &forge::op())
        .expect("record_attempt");
    x.runtime.release(&admission).expect("release");
    let report = collect(&x).expect("collect");
    assert_eq!(
        report.refused,
        [(identity.clone(), "COLLECTION_OBJECT".to_owned())]
    );
    assert!(link.is_symlink() && report.decided.is_empty());
    std::fs::remove_file(&link).expect("unlink");
}

/// tests/test_jobs_collection.py::test_storage_full_while_recording_removal_is_reconciled
#[test]
fn test_storage_full_while_recording_removal_is_reconciled() {
    let Some(x) = setup("s17-full") else {
        return;
    };
    captured(&x, &[1], None);
    retire(&x, &x.st.generation).expect("retire");
    raises_store(with_fault("record_removals", || collect(&x)), "STORE_FULL");
    assert_eq!(count(&x.st.workspace, "SELECT count(*) FROM removal"), 0);
    let resumed: Vec<String> = (collect(&x).expect("collect").resumed.into_iter())
        .map(|r| r.1)
        .collect();
    assert_eq!(resumed, ["ABSENT"]);
}

/// tests/test_jobs_collection.py::test_collection_yields_to_pending_control
#[test]
fn test_collection_yields_to_pending_control() {
    let Some(x) = setup("s17-yield") else {
        return;
    };
    captured(&x, &[1], None);
    retire(&x, &x.st.generation).expect("retire");
    let workspace =
        forge::open_workspace(&x.st.workspace.root, &x.st.workspace.identity).expect("open");
    let report = col::collect(
        &workspace,
        &x.runtime.owner,
        col::MAX_MEMBERS,
        col::MAX_BYTES,
        col::MAX_GENERATIONS,
        Some(&|| true),
    );
    workspace.close().expect("close");
    let report = report.expect("collect");
    assert!(report.yielded && report.decided.is_empty());
    assert!(!collect(&x).expect("collect").decided.is_empty());
}

/// `probe_rows(x, sql)`: one count through a fresh handle.
fn probe_count(root: &str, identity: &str, sql: &str) -> i64 {
    let workspace = forge::open_workspace(root, identity).expect("open");
    let found = (workspace.r#use().expect("use"))
        .query_row(sql, [], |r| r.get(0))
        .expect("count");
    workspace.close().expect("close");
    found
}

/// tests/test_jobs_collection.py::test_concurrent_last_root_release_never_crosses_a_root
#[test]
fn test_concurrent_last_root_release_never_crosses_a_root() {
    let Some(x) = setup("s17-race") else {
        return;
    };
    captured(&x, &[1, 1], None);
    let held = c::retain_checkpoint(
        &x.st.publisher,
        &x.st.generation,
        &forge::scope(&[("why", forge::str_json("race"))]),
        &forge::op(),
        None,
    )
    .expect("retain");
    retire(&x, &x.st.generation).expect("retire");
    let runtime = Arc::clone(&x.runtime);
    let (root, identity) = (x.st.workspace.root.clone(), x.st.workspace.identity.clone());
    let collector = std::thread::spawn(move || {
        let mut seen = Vec::new();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while std::time::Instant::now() < deadline {
            let report = (runtime.collect(col::MAX_MEMBERS, col::MAX_BYTES, col::MAX_GENERATIONS))
                .expect("collect");
            let released = probe_count(&root, &identity, "SELECT count(*) FROM retention_release");
            seen.push((!report.decided.is_empty(), released));
            if !report.decided.is_empty() {
                break;
            }
        }
        seen
    });
    std::thread::sleep(std::time::Duration::from_millis(200));
    c::release_retention(
        &x.st.publisher,
        held.retention.as_deref().expect("a retention"),
        &forge::op(),
    )
    .expect("release");
    let seen = collector.join().expect("collector");
    // Every decision observed the release already committed.
    assert!(seen.last().is_some_and(|last| last.0));
    assert!(
        seen.iter()
            .all(|(decided, released)| !decided || *released == 1)
    );
    verify_store(&x.st.workspace).expect("verify");
}

/// tests/test_jobs_collection.py::test_protected_generations_never_starve_a_collectable_one
#[test]
fn test_protected_generations_never_starve_a_collectable_one() {
    let Some(x) = setup("s17-starve") else {
        return;
    };
    for _ in 0..4 {
        let generation = another(&x);
        captured(&x, &[1], Some(&generation));
    }
    let target = another(&x);
    captured(&x, &[1], Some(&target));
    retire(&x, &target).expect("retire");
    let report = collect_by(&x, col::MAX_MEMBERS, 1).expect("collect");
    assert_eq!(
        report
            .decided
            .iter()
            .map(|d| d.1.clone())
            .collect::<Vec<_>>(),
        [target]
    );
}

/// tests/test_jobs_collection.py::test_pending_s15_window_is_protected_until_resolved
///
/// Python closes the sink handle so the issuance stays unresolved, then sets a fresh sink
/// acceptance on the same session; a session's acceptance is fixed here, so the sink is
/// unavailable through its test-only `fault::ABSENT` seam instead (every submit fails before
/// any effect, L5 ruling Q2(b)) and becomes available again on the same handle. The session's
/// real reader holds the generation's shared lease (Python's Arrow-free reader holds none), so
/// the pass reports it busy; the two roots are read where the blocked reasons come from
/// (`col::protection`, the same `_roots`), and the session closes before the deciding pass.
#[test]
fn test_pending_s15_window_is_protected_until_resolved() {
    use super::test_jobs_delivery::{registered, sink};
    use crate::_project::project_job_delivery as d;
    use crate::_project::project_job_sink as ks;
    let Some(x) = setup("s17-s15-window") else {
        return;
    };
    let (ws, job, publisher) = (&x.st.workspace, &x.st.job, &x.st.publisher);
    captured(&x, &[2], None);
    let handle = sink(&x.root.join("sink"), "s15.reference", 1, 86400);
    let (stream, session) = registered(ws, job, publisher, &x.st.generation, &handle);
    let window = session.window().expect("a window");
    // the sink becomes unavailable: the issuance stays unresolved
    ks::fault::ABSENT.set([0, 1].into());
    let item = match session.next(2, &forge::op()).expect("next") {
        crate::py::IssuedOrWaiting::Issued(item) => item,
        crate::py::IssuedOrWaiting::Waiting(waiting) => panic!("waiting: {waiting:?}"),
    };
    let outcomes = session.send(&item);
    ks::fault::ABSENT.set(BTreeSet::new());
    assert!((outcomes.expect("send").values()).all(|s| s == "UNKNOWN" || s == "NOT_SENT"));
    retire(&x, &x.st.generation).expect("retire");
    raises_store(
        c::release_retention(publisher, &window.retention, &forge::op()),
        "RETENTION_OBLIGATION",
    );
    raises_store(
        d::retire_stream(publisher, &stream, &forge::op()),
        "STREAM_OBLIGATION_UNRESOLVED",
    );
    let report = collect(&x).expect("collect");
    assert!(report.decided.is_empty());
    assert_eq!(report.busy, std::slice::from_ref(&x.st.generation));
    let protection = col::protection(ws, job).expect("protection");
    let roots = &protection[0].roots;
    let root = |reason: &str, subject: &str| {
        roots
            .iter()
            .any(|r| r.0 == reason && r.1.as_deref() == Some(subject))
    };
    assert!(root("UNRESOLVED_WINDOW", &stream));
    assert!(root("WINDOW", &window.retention));
    // Resolution through the sink, then the stream's own retirement.
    session.reconcile(&item).expect("reconcile");
    session.confirm(&item, &forge::op()).expect("confirm");
    d::retire_stream(publisher, &stream, &forge::op()).expect("retire_stream");
    session.close();
    assert!(!collect(&x).expect("collect").decided.is_empty());
    handle.close().expect("close");
    verify_store(ws).expect("verify");
}

/// `probe.unit(built, mode)` of the refined template (`s14.refined_template`'s trust).
fn r2_unit(st: &forge::Store, mode: &str) -> Arc<rt::Unit> {
    let built = &r2::refined().built;
    let trust = rt::Trust {
        pin: built.pin.clone(),
        producer: built.producer.clone(),
        compatibility: built.compatibility.clone(),
        supported: forge::supported().clone(),
    };
    let ws = &st.workspace;
    Arc::new(rt::Unit {
        values: vec![PyValue::Int(1.into())],
        seconds: 600,
        source: Some(source()),
        durable: 4 * 1024 * 1024,
        operations: 4096,
        ..rt::Unit::new(
            mode,
            &ws.root,
            &ws.identity,
            &st.job,
            &st.generation,
            Some(trust),
        )
    })
}

/// tests/test_jobs_collection.py::test_s14_continuation_inputs_and_candidates_are_protected
#[test]
fn test_s14_continuation_inputs_and_candidates_are_protected() {
    use crate::_project::project_job_extraction as x;
    let root = forge::scratch("s14-protected");
    if !forge::qualified(&root) {
        return;
    }
    r2::synthetic();
    let built = r2::refined();
    let st = forge::store(
        &root.join("ws"),
        &built.template,
        &built.values,
        w::FORMAT_V8,
    );
    let runtime = open_runtime(&st);
    let collect = || {
        (runtime.collect(col::MAX_MEMBERS, col::MAX_BYTES, col::MAX_GENERATIONS)).expect("collect")
    };
    let admission = (runtime.grant(&st.job, r2_unit(&st, "CAPTURE"))).expect("grant");
    let attempt = Arc::new(
        s::open_attempt(&st.publisher, &st.generation, &st.binding, &forge::op())
            .expect("open_attempt"),
    );
    let owner = r2::r2_owner(&st.binding, None);
    let session = x::begin_extraction(
        &st.publisher,
        &attempt,
        &super::dyn_owner(&owner),
        &forge::op(),
    )
    .expect("begin_extraction");
    *session.admission.borrow_mut() = Some(Arc::clone(&admission));
    let staged: Vec<_> = ([2, 2, 2].iter())
        .map(|&n| r2::stage_refined(&session, &owner, n).expect("stage_refined"))
        .collect();
    session.publish(&staged[0], &forge::op()).expect("publish");
    // An island after a hole.
    session.publish(&staged[2], &forge::op()).expect("publish");
    runtime.release(&admission).expect("release");
    // The original dies: a new publisher interrupts it (old UNKNOWN kept).
    st.publisher.close().expect("close");
    let (publisher, acceptance, attempt) = r2::recover(&st, None);
    let report = collect();
    // Old islands are the latest checkpoint; the dead attempt's unpublished stage is abandoned
    // (terminal INTERRUPTED) and only it is collected.
    let removed: Vec<&str> = report.removed.iter().map(|r| r.1.as_str()).collect();
    assert_eq!(removed, ["UNLINKED"]);
    assert_eq!(
        texts(&st.workspace, "SELECT chunk FROM tombstone"),
        [staged[1].identity.clone()]
    );
    let second = (runtime.grant(&st.job, r2_unit(&st, "RECOVER"))).expect("grant");
    let fresh = r2::r2_owner(&acceptance.binding, None);
    let continuation =
        r2::begin(&publisher, &acceptance, &attempt, &fresh).expect("begin_continuation");
    *continuation.admission.borrow_mut() = Some(Arc::clone(&second));
    let pending = r2::drive(&continuation, &fresh, &[2, 2], false);
    assert!(!pending.is_empty() && !continuation.reconciled());
    // Before the barrier: candidates are live claims, islands are roots. The continuation's
    // real comparison holds its saved reader's shared lease (Python skips `_compare`), so the
    // collector finds the generation busy and decides nothing; its decision under the lease
    // (`_candidates`) names each candidate OWNER_LIVE.
    let report = collect();
    assert!(report.decided.is_empty() && report.busy == [st.generation.clone()]);
    let (found, blocked) = w::read(&st.workspace, |c| {
        col::_candidates(c, &st.generation, col::MAX_MEMBERS)
    })
    .expect("_candidates");
    assert!(found.is_empty());
    let found: Vec<String> = blocked.iter().map(json).collect();
    for item in &pending {
        assert!(found.contains(&reason(&[Some(&item.identity), Some("OWNER_LIVE")])));
    }
    let present = names(&st.workspace, "chunks");
    for name in [&staged[0].name, &staged[2].name] {
        assert!(present.contains(name));
    }
    assert!(pending.iter().all(|item| present.contains(&item.name)));
    let record = s::job_record(&st.workspace, &st.job).expect("job_record");
    let outcome = &record.attempts[0];
    assert_eq!(outcome.terminal.as_deref(), Some("INTERRUPTED"));
    let transaction = (outcome.outcome.iter().flatten())
        .find(|(k, _)| k.as_str() == Some("transaction"))
        .map(|(_, v)| v.clone());
    assert_eq!(transaction, Some(forge::str_json("UNKNOWN")));
    continuation.close();
    runtime.release(&second).expect("release");
    verify_store(&st.workspace).expect("verify");
    let _report = runtime.close(5.0);
    publisher.close().expect("close");
    st.workspace.close().expect("close");
}
