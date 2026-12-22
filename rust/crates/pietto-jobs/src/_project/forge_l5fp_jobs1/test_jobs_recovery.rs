//! `tests/test_jobs_recovery.py` (base `c32efdd`): S14 R2 storage protocol on v4 (initial
//! basis, barrier, continuation, R1 handoff). Owners are real compiled refined owners that
//! never connect (`r2::r2_owner`); their pages are real checked Arrow batches, so the saved
//! members, `_verify_saved` and the reconciliation's `_compare` run for real where Python
//! installs ARROW_FREE_MEMBER_CHECK and ARROW_FREE_PAGE_STEP. SYNTHETIC_OPEN_OWNER (`_fresh`'s
//! time, `describe`'s text) is the one labelled step left (`r2::synthetic`).

use std::sync::Arc;

use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pyvalue::json::Value as Json;

use super::forge::{self, raises_store, verify_store};
use super::r2::{
    Over, SYNTHETIC, accept, begin, change_description, compared, drive, extract, finish_stream,
    members, now_refined, now_setup, page, page_of, r2_owner, r2_row, recover, recover_with,
    refined, setup,
};
use super::{drain, i, issue, rows, t, takeover};
use crate::_project::project_job_capture as c;
use crate::_project::project_job_extraction as x;
use crate::_project::project_job_replay as r;
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace::{self as w, JobError, JobResult};
use pietto_results::_project::project_arrow_result::Value as Row;

/// pytest's `raises(JobStoreError, match=pattern)`: `re.search` on the code.
fn raises<T: std::fmt::Debug>(result: JobResult<T>, pattern: &str) {
    let regex = regex::Regex::new(pattern).expect("pattern");
    match result {
        Err(JobError::Store(e)) if regex.is_match(&e.0) => {}
        other => panic!("expected JobStoreError matching {pattern:?}, got {other:?}"),
    }
}

/// A JSON text (`json.loads`).
fn loads(text: &str) -> Json {
    pyvalue::json_read::loads(&text.into(), &mut Default::default()).expect("JSON")
}

fn text_of(value: &rusqlite::types::Value) -> &str {
    match value {
        rusqlite::types::Value::Text(text) => text,
        other => panic!("{other:?}"),
    }
}

fn count(workspace: &w::Workspace, sql: &str) -> i64 {
    match rows(workspace, sql, &[]).as_slice() {
        [row] => match row[0] {
            rusqlite::types::Value::Integer(n) => n,
            ref other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// A result field (`OperationResult.get`), None when absent or null.
fn get(result: &s::OperationResult, name: &str) -> Option<String> {
    match result.get(name) {
        Ok(Json::Str(text)) => Some(text.as_str().expect("UTF-8").to_owned()),
        _ => None,
    }
}

fn extents(found: &[(i64, i64, String)]) -> Vec<(i64, i64)> {
    found.iter().map(|(a, b, _)| (*a, *b)).collect()
}

/// tests/test_jobs_recovery.py::test_initial_basis_is_registered_with_the_first_capture
#[test]
fn test_initial_basis_is_registered_with_the_first_capture() {
    let st = setup("initial-basis");
    let (session, _owner, _) = extract(&st, &[2], None, false, None);
    let record = s::job_record(&st.workspace, &st.job).expect("job_record");
    let kinds = |kind: &str| {
        (record.operations.iter())
            .filter(|o| o.kind == kind)
            .count()
    };
    assert_eq!((kinds("begin_extraction"), kinds("begin_capture")), (1, 0));
    let found = rows(
        &st.workspace,
        "SELECT attempt, specification, qualification FROM extraction",
        &[],
    );
    let [row] = found.as_slice() else {
        panic!("{found:?}")
    };
    assert_eq!(row[0], t(&session.attempt.identity));
    assert_eq!(row[2], t(SYNTHETIC));
    let spec = loads(text_of(&row[1]));
    let field = |name: &str| forge::field(&spec, name).cloned();
    assert_eq!(
        field("version"),
        Some(forge::str_json("pietto.extraction-spec.v1"))
    );
    assert_eq!(
        (field("kind"), field("route"), field("isolation")),
        (
            Some(forge::str_json("REFINED")),
            Some(forge::str_json("postgres_rows")),
            Some(forge::str_json("stable"))
        )
    );
    assert_eq!(field("contract"), Some(forge::str_json(&session.contract)));
    let Some(Json::Array(sources)) = field("sources") else {
        panic!("sources")
    };
    assert!(!sources.is_empty());
    assert!(
        (sources.iter()).all(|source| matches!(source, Json::Array(items) if items.len() == 11))
    );
    // Only a generation whose query reads `now()` records a statement time.
    assert_eq!(field("statement_time"), None);
    let Some(Json::Str(scheme)) = field("scheme") else {
        panic!("scheme")
    };
    assert_eq!(
        forge::field(&loads(scheme.as_str().expect("UTF-8")), "choice"),
        Some(&forge::str_json("structural_occurrence_ascending"))
    );
    // One original capture per generation; a second begin cannot certify anything.
    raises_store(
        s::open_attempt(&st.publisher, &st.generation, &st.binding, &forge::op()),
        "ATTEMPT_OPEN",
    );
    assert_eq!(
        verify_store(&st.workspace).expect("verify")["extractions"],
        1
    );
}

/// tests/test_jobs_recovery.py::test_ordinary_capture_on_v4_has_no_continuation_rights
#[test]
fn test_ordinary_capture_on_v4_has_no_continuation_rights() {
    let st = setup("ordinary-v4");
    let attempt = Arc::new(
        s::open_attempt(&st.publisher, &st.generation, &st.binding, &forge::op())
            .expect("open_attempt"),
    );
    let owner = r2_owner(&st.binding, None);
    let session = c::begin_capture(
        &st.publisher,
        &attempt,
        &super::dyn_owner(&owner),
        &forge::op(),
    )
    .expect("begin_capture");
    let staged = super::r2::stage_refined(&session, &owner, 2).expect("stage_refined");
    session.publish(&staged, &forge::op()).expect("publish");
    let fresh = takeover(&st.workspace, &st.job, Some(&st.publisher));
    raises_store(
        accept(&st.workspace, &st.job, &st.generation, Over::default()),
        "EXTRACTION_UNKNOWN",
    );
    // R1 of the ordinary saved prefix still works on v4.
    let snapshot = c::checkpoint_snapshot(&st.workspace, &st.job, &st.generation, None)
        .expect("checkpoint_snapshot");
    let acceptance = s13_accept_refined(&st, "committed_prefix", None, None, None);
    r::register_consumer(&fresh, &acceptance, &forge::op(), None).expect("register_consumer");
    let replay = r::open_replay(&fresh, &acceptance, &forge::op()).expect("open_replay");
    let (extents, end) = drain(&replay, 1);
    assert_eq!(extents, [(0, 1), (1, 2)]);
    assert_eq!((end.extent, snapshot.frontier), (2, 2));
    verify_store(&st.workspace).expect("verify");
}

/// `s13.accept(workspace, job, generation, built, scope=scope, values=values, ...)` of the
/// refined template (its trust and fixed values).
fn s13_accept_refined(
    st: &forge::Store,
    scope: &'static str,
    checkpoint: Option<String>,
    consumer: Option<String>,
    extent: Option<i64>,
) -> Arc<r::SavedReadAcceptance> {
    let built = &super::r2::refined();
    let snapshot = c::checkpoint_snapshot(&st.workspace, &st.job, &st.generation, None)
        .expect("checkpoint_snapshot");
    r::accept_saved_read(
        &st.workspace,
        &st.job,
        &st.generation,
        &checkpoint.or(snapshot.checkpoint).expect("a checkpoint"),
        &consumer.unwrap_or_else(r::new_consumer),
        scope,
        extent.unwrap_or(snapshot.frontier),
        &"s13-read".into(),
        "postgres_rows",
        &built.values,
        &built.built.pin,
        &built.built.producer,
        &built.built.compatibility,
        600,
        4096,
        None,
        forge::supported(),
    )
    .expect("accept_saved_read")
}

/// tests/test_jobs_recovery.py::test_history_b_barrier_fills_hole_under_new_identity
///
/// `probe.COMPARED` is the test-only record of the real `_compare` calls.
#[test]
fn test_history_b_barrier_fills_hole_under_new_identity() {
    let st = setup("history-b");
    let (original, _, _) = extract(&st, &[2, 2, 2], Some(&[0, 2]), false, None);
    let (old, old_members) = members(&st, None);
    assert_eq!(extents(&old_members), [(0, 2), (4, 6)]);
    assert_eq!((old.frontier, old.holes.clone()), (2, vec![(2, 4)]));
    let (fresh, acceptance, attempt) = recover(&st, Some(&st.publisher));
    assert_eq!(
        (acceptance.frontier, acceptance.reach, acceptance.rows),
        (2, 6, 4)
    );
    let owner = r2_owner(&acceptance.binding, None);
    let session = begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
    let first = page(&session, &owner, 3).expect("page");
    assert_eq!(
        first.iter().map(|i| (i.start, i.stop)).collect::<Vec<_>>(),
        [(2, 3)]
    );
    assert!(!session.ready());
    // Candidates are durable files, never members or deliverable progress.
    raises_store(
        session.publish(&first[0], &forge::op()),
        "RECONCILIATION_REQUIRED",
    );
    let files = c::classify_files(&st.workspace).expect("classify_files");
    let orphans = &files
        .iter()
        .find(|(k, _)| *k == "orphans")
        .expect("orphans")
        .1;
    assert!(orphans.contains(&first[0].name));
    let second = page(&session, &owner, 3).expect("page");
    assert_eq!(
        second.iter().map(|i| (i.start, i.stop)).collect::<Vec<_>>(),
        [(3, 4)]
    );
    assert!(session.ready() && session.matched() == 4);
    assert_eq!(compared(), [(0, 0, 2), (1, 4, 6)]);
    raises_store(session.stage(), "RECONCILIATION_PENDING");
    session.reconcile(&forge::op()).expect("reconcile");
    for item in first.iter().chain(&second) {
        session.publish(item, &forge::op()).expect("publish");
    }
    let suffix = drive(&session, &owner, &[3], true);
    assert!(suffix.is_empty() && session.observed() == 9);
    assert_eq!(
        finish_stream(&session, &owner, "EOF").expect("finish_stream"),
        Some(Vec::new())
    );
    let ended = session.end(&forge::op()).expect("end");
    s::record_attempt(&fresh, &attempt, &*owner.borrow(), &forge::op()).expect("record_attempt");
    let (latest, latest_members) = members(&st, None);
    assert_eq!(
        (latest.frontier, latest.holes.clone(), latest.observed_end),
        (9, vec![], Some(9))
    );
    assert_eq!(get(&ended, "checkpoint"), latest.checkpoint);
    assert_ne!(latest.checkpoint, old.checkpoint);
    let producer = |stop: i64| {
        (latest_members.iter())
            .find(|(_, b, _)| *b == stop)
            .map(|(_, _, a)| a.clone())
            .expect("a member")
    };
    assert_eq!(producer(2), original.attempt.identity);
    assert_eq!(producer(6), original.attempt.identity);
    for stop in [3, 4, 9] {
        assert_eq!(producer(stop), attempt.identity);
    }
    // The frozen predecessor is unchanged: same members, frontier and identity.
    let (again, again_members) = members(&st, old.checkpoint.as_deref());
    assert_eq!((again_members, again.frontier), (old_members, 2));
    let state =
        x::extraction_state(&st.workspace, &st.job, &st.generation).expect("extraction_state");
    assert!(state.complete_coverage && state.known == Some(9));
    let first_row = &state.continuations[0];
    assert_eq!(
        (
            &first_row.0,
            &first_row.1,
            first_row.2,
            first_row.3,
            first_row.4,
            first_row.5
        ),
        (&attempt.identity, &old.checkpoint, 2, 6, 2, 4)
    );
    let layer = |name: &str| forge::layer(&latest, name);
    assert_eq!(layer("source"), forge::str_json("UNKNOWN"));
    assert_eq!(layer("attempt_terminal"), forge::str_json("INTERRUPTED"));
    let Json::Array(continuations) = layer("continuations") else {
        panic!("continuations")
    };
    let Json::Array(head) = &continuations[0] else {
        panic!("a continuation")
    };
    assert_eq!(
        head[..2],
        [
            forge::str_json(&attempt.identity),
            forge::str_json("OUTCOME")
        ]
    );
    assert_eq!(
        verify_store(&st.workspace).expect("verify")["continuation_ends"],
        1
    );
}

/// A source whose rows past position 4 changed since the saved capture.
fn changed_late(position: i64) -> Row {
    if position < 4 {
        return r2_row(position);
    }
    Row::Tuple(vec![
        Row::Int((position + 1).into()),
        Row::Int((position + 3).into()),
    ])
}

/// tests/test_jobs_recovery.py::test_late_island_mismatch_leaves_every_checkpoint_unchanged
///
/// Python replaces `_compare` to refuse member 1; here the source really changed under it
/// (`changed_late`), and the real comparison refuses.
#[test]
fn test_late_island_mismatch_leaves_every_checkpoint_unchanged() {
    let st = setup("late-island");
    extract(&st, &[2, 2, 2], Some(&[0, 2]), false, None);
    let before = rows(&st.workspace, "SELECT * FROM checkpoint", &[]);
    let (fresh, acceptance, attempt) = recover(&st, Some(&st.publisher));
    let owner = r2_owner(&acceptance.binding, None);
    let session = begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
    let candidate = page_of(&session, &owner, 3, changed_late).expect("page");
    raises_store(
        page_of(&session, &owner, 3, changed_late),
        "RECONCILIATION_MISMATCH",
    );
    assert_eq!(compared().last(), Some(&(1, 4, 6)));
    assert!(!session.ready());
    raises_store(session.reconcile(&forge::op()), "RECONCILIATION_INCOMPLETE");
    raises_store(session.stage(), "CAPTURE_FAILED");
    assert_eq!(rows(&st.workspace, "SELECT * FROM checkpoint", &[]), before);
    let files = c::classify_files(&st.workspace).expect("classify_files");
    let kind = |name: &str| &files.iter().find(|(k, _)| *k == name).expect("kind").1;
    assert!(kind("orphans").contains(&candidate[0].name) && kind("missing").is_empty());
    verify_store(&st.workspace).expect("verify");
}

/// tests/test_jobs_recovery.py::test_history_a_resume_with_new_page_size_and_no_saved_hole
#[test]
fn test_history_a_resume_with_new_page_size_and_no_saved_hole() {
    let st = setup("history-a");
    extract(&st, &[2], None, false, None);
    let (fresh, acceptance, attempt) = recover(&st, Some(&st.publisher));
    let owner = r2_owner(&acceptance.binding, None);
    let session = begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
    assert!(drive(&session, &owner, &[3, 1], true).is_empty());
    finish_stream(&session, &owner, "EOF").expect("finish_stream");
    session.end(&forge::op()).expect("end");
    let (_, found) = members(&st, None);
    assert_eq!(extents(&found), [(0, 2), (2, 3), (3, 4)]);
    verify_store(&st.workspace).expect("verify");
}

/// tests/test_jobs_recovery.py::test_no_saved_checkpoint_opens_the_barrier_at_position_zero
#[test]
fn test_no_saved_checkpoint_opens_the_barrier_at_position_zero() {
    let st = setup("no-saved");
    let (session, _, _) = extract(&st, &[2], Some(&[]), false, None);
    let (fresh, acceptance, attempt) = recover(&st, Some(&st.publisher));
    assert!(acceptance.checkpoint.is_none());
    assert_eq!((acceptance.frontier, acceptance.reach), (0, 0));
    let owner = r2_owner(&acceptance.binding, None);
    let continuation = begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
    assert!(continuation.ready());
    raises_store(continuation.stage(), "RECONCILIATION_PENDING");
    drive(&continuation, &owner, &[2, 1], true);
    finish_stream(&continuation, &owner, "EOF").expect("finish_stream");
    continuation.end(&forge::op()).expect("end");
    let (_, found) = members(&st, None);
    assert!(found.iter().all(|(_, _, a)| *a == attempt.identity) && !found.is_empty());
    // The original attempt's file was never adopted.
    assert!(!session._staged.borrow().is_empty());
    verify_store(&st.workspace).expect("verify");
}

/// tests/test_jobs_recovery.py::test_premature_end_and_early_barrier_are_refused
#[test]
fn test_premature_end_and_early_barrier_are_refused() {
    let st = setup("premature");
    extract(&st, &[2, 2], None, false, None);
    let (fresh, acceptance, attempt) = recover(&st, Some(&st.publisher));
    let owner = r2_owner(&acceptance.binding, None);
    let session = begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
    raises_store(session.reconcile(&forge::op()), "RECONCILIATION_INCOMPLETE");
    page(&session, &owner, 2).expect("page");
    raises_store(
        finish_stream(&session, &owner, "EOF"),
        "RECONCILIATION_PREMATURE_END",
    );
    raises_store(session.end(&forge::op()), "RECONCILIATION_INCOMPLETE");
    assert_eq!(
        count(&st.workspace, "SELECT count(*) FROM continuation_end"),
        0
    );
    verify_store(&st.workspace).expect("verify");
}

/// tests/test_jobs_recovery.py::test_known_extent_and_candidate_bounds
///
/// Python lowers `MAX_CANDIDATES` to 0; here the saved member sits past 64 two-row candidate
/// pages, and the next stage meets the real bound.
#[test]
fn test_known_extent_and_candidate_bounds() {
    let st = setup("known-extent");
    extract(&st, &[2, 2], Some(&[0]), true, None);
    let (fresh, acceptance, attempt) = recover(&st, Some(&st.publisher));
    assert_eq!(acceptance.known, Some(4));
    let owner = r2_owner(&acceptance.binding, None);
    let session = begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
    page(&session, &owner, 2).expect("page");
    raises_store(page(&session, &owner, 3), "RECONCILIATION_EXTENT");

    let st = setup("candidate-bound");
    let candidates = x::MAX_CANDIDATES;
    extract(&st, &[2 * candidates, 2], Some(&[1]), false, None);
    let (fresh, acceptance, attempt) = recover(&st, Some(&st.publisher));
    assert_eq!(acceptance.reach, 2 * candidates + 2);
    let owner = r2_owner(&acceptance.binding, None);
    let limited = begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
    for _ in 0..candidates {
        assert_eq!(page(&limited, &owner, 2).expect("page").len(), 1);
    }
    raises_store(limited.stage(), "RECONCILIATION_CANDIDATE_LIMIT");
}

/// tests/test_jobs_recovery.py::test_recovery_authority_is_fresh_and_exact
///
/// `pickle.dumps(acceptance)`: `__reduce_ex__` (the type has no `Clone`).
#[test]
fn test_recovery_authority_is_fresh_and_exact() {
    let st = setup("authority");
    let values = super::r2::refined().values.clone();
    extract(&st, &[2, 2], None, false, None);
    let head = c::checkpoint_snapshot(&st.workspace, &st.job, &st.generation, None)
        .expect("checkpoint_snapshot");
    let first = rows(
        &st.workspace,
        "SELECT identity FROM checkpoint ORDER BY ordinal LIMIT 1",
        &[],
    );
    let first = text_of(&first[0][0]).to_owned();
    let fresh = takeover(&st.workspace, &st.job, Some(&st.publisher));
    let plus_one: Vec<PyValue> = (values.iter())
        .map(|v| match v {
            PyValue::Int(i) => {
                PyValue::Int((i.decimal_unlimited().parse::<i64>().expect("i64") + 1).into())
            }
            other => panic!("{other:?}"),
        })
        .collect();
    let cases: Vec<(Over, &str)> = vec![
        (
            Over {
                checkpoint: Some(Some(first)),
                ..Over::default()
            },
            "CONTINUATION_PREDECESSOR",
        ),
        (
            Over {
                checkpoint: Some(None),
                ..Over::default()
            },
            "CONTINUATION_PREDECESSOR",
        ),
        (
            Over {
                values: Some(plus_one),
                ..Over::default()
            },
            "BINDING_VECTOR",
        ),
        // The saved binding names no parameter, so any restated name differs.
        (
            Over {
                parameters: Some(
                    [("low".to_owned(), PyValue::Int(1.into()))]
                        .into_iter()
                        .collect(),
                ),
                ..Over::default()
            },
            "BINDING_VECTOR",
        ),
        (
            Over {
                expected_pin: Some("0".repeat(64)),
                ..Over::default()
            },
            "JOB_TRUST_INPUT",
        ),
        (
            Over {
                purpose: Some(""),
                ..Over::default()
            },
            "ACCEPTANCE_PURPOSE",
        ),
        (
            Over {
                seconds: Some(0),
                ..Over::default()
            },
            "ACCEPTANCE_BOUND",
        ),
    ];
    for (over, code) in cases {
        raises_store(accept(&st.workspace, &st.job, &st.generation, over), code);
    }
    let acceptance =
        accept(&st.workspace, &st.job, &st.generation, Over::default()).expect("accept_recovery");
    assert_eq!(acceptance.checkpoint, head.checkpoint);
    raises_store(acceptance.__reduce_ex__(5), "ACCEPTANCE_COPY");
    let attempt = Arc::new(
        s::open_attempt(&fresh, &st.generation, &acceptance.binding, &forge::op())
            .expect("open_attempt"),
    );
    let changed = r2_owner(&acceptance.binding, None);
    change_description(&changed, "[\"CHANGED_FRESH_DESCRIPTION\"]");
    raises_store(
        begin(&fresh, &acceptance, &attempt, &changed),
        "EXTRACTION_QUALIFICATION_CHANGED",
    );
    raises_store(
        begin(&fresh, &acceptance, &attempt, &r2_owner(&st.binding, None)),
        "ATTEMPT_OWNER",
    );
    // Ownership changes: the old lock is released, a new publisher claims.
    // `os.close(fresh._fd)`: the lock descriptor goes, the handle stays open.
    drop(fresh._fd.lock().expect("fd").take());
    let other_handle =
        forge::open_workspace(&st.workspace.root, &st.workspace.identity).expect("open_workspace");
    let other = s::claim_publisher(&other_handle, &st.job, &forge::op()).expect("claim_publisher");
    raises_store(
        begin(
            &fresh,
            &acceptance,
            &attempt,
            &r2_owner(&acceptance.binding, None),
        ),
        "PUBLISHER_STALE",
    );
    other.close().expect("close");
    fresh
        ._closed
        .store(true, std::sync::atomic::Ordering::Relaxed);
    other_handle.close().expect("close");
    verify_store(&st.workspace).expect("verify");
}

/// tests/test_jobs_recovery.py::test_commit_ambiguity_is_queried_never_repeated
///
/// The lost reply is the test-only `COMMIT_FAULT` (Python patches `w.commit`).
#[test]
fn test_commit_ambiguity_is_queried_never_repeated() {
    let st = setup("commit-ambiguity");
    extract(&st, &[2], None, false, None);
    let (fresh, acceptance, attempt) = recover(&st, Some(&st.publisher));
    let owner = r2_owner(&acceptance.binding, None);
    let session = begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
    let staged = page(&session, &owner, 3).expect("page");
    session.reconcile(&forge::op()).expect("reconcile");
    let lost = forge::op();
    w::COMMIT_FAULT.set(Some(true));
    let published = session.publish(&staged[0], &lost);
    w::COMMIT_FAULT.set(None);
    raises_store(published, "STORE_COMMIT_UNKNOWN");
    let reopened =
        forge::open_workspace(&st.workspace.root, &st.workspace.identity).expect("open_workspace");
    let queried = s::query_operation(&reopened, &lost, None, None)
        .expect("query_operation")
        .expect("recorded");
    assert_eq!(queried.kind, "publish_chunk");
    let snapshot = c::checkpoint_snapshot(&reopened, &st.job, &st.generation, None)
        .expect("checkpoint_snapshot");
    assert_eq!(get(&queried, "checkpoint"), snapshot.checkpoint);
    assert_eq!(snapshot.committed, [(0, 2), (2, 3)]);
    verify_store(&reopened).expect("verify");
    reopened.close().expect("close");
}

/// tests/test_jobs_recovery.py::test_end_records_coverage_only_when_gap_free
#[test]
fn test_end_records_coverage_only_when_gap_free() {
    let st = setup("coverage");
    extract(&st, &[2], None, false, None);
    let (fresh, acceptance, attempt) = recover(&st, Some(&st.publisher));
    let owner = r2_owner(&acceptance.binding, None);
    let session = begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
    drive(&session, &owner, &[2, 2], false);
    finish_stream(&session, &owner, "EOF").expect("finish_stream");
    raises_store(session.end(&forge::op()), "CONTINUATION_COVERAGE");
    assert_eq!(
        count(&st.workspace, "SELECT count(*) FROM continuation_end"),
        0
    );
    verify_store(&st.workspace).expect("verify");
}

/// tests/test_jobs_recovery.py::test_verifier_and_reader_reject_grafted_and_damaged_history
#[test]
fn test_verifier_and_reader_reject_grafted_and_damaged_history() {
    let st = setup("grafted");
    extract(&st, &[2, 2], Some(&[0]), false, None);
    let (fresh, acceptance, attempt) = recover(&st, Some(&st.publisher));
    let owner = r2_owner(&acceptance.binding, None);
    let session = begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
    drive(&session, &owner, &[2, 2, 1], true);
    finish_stream(&session, &owner, "EOF").expect("finish_stream");
    session.end(&forge::op()).expect("end");
    verify_store(&st.workspace).expect("verify");
    drop(session);
    fresh.close().expect("close");
    st.workspace.close().expect("close");
    let root = std::path::PathBuf::from(&st.workspace.root);
    let edits = [
        ("reconciliation", "DELETE FROM reconciliation"),
        (
            "frontier",
            "UPDATE continuation SET frontier = 0, rows = rows",
        ),
        (
            "producer",
            "UPDATE chunk SET attempt = (SELECT attempt FROM extraction) WHERE attempt IN (SELECT attempt FROM continuation)",
        ),
        (
            "specification",
            "UPDATE extraction SET qualification = '[]'",
        ),
    ];
    for (name, edit) in edits {
        let copy = root.with_file_name(format!("damage-{name}"));
        super::test_jobs_publication::copy_tree(&root, &copy);
        let connection = rusqlite::Connection::open(copy.join("store.sqlite")).expect("connect");
        connection
            .execute_batch(&format!("PRAGMA foreign_keys = OFF; {edit};"))
            .expect("edit");
        drop(connection);
        let damaged = forge::open_workspace(copy.to_str().expect("UTF-8"), &st.workspace.identity)
            .expect("open_workspace");
        raises_store(verify_store(&damaged), "STORE_INVARIANT");
        damaged.close().expect("close");
    }
    assert!(root.join("store.sqlite").exists());
}

/// tests/test_jobs_recovery.py::test_r1_consumers_keep_their_checkpoint_and_read_the_recovered_result
#[test]
fn test_r1_consumers_keep_their_checkpoint_and_read_the_recovered_result() {
    let st = setup("r1-consumers");
    extract(&st, &[2, 2], Some(&[0]), false, None);
    let old = c::checkpoint_snapshot(&st.workspace, &st.job, &st.generation, None)
        .expect("checkpoint_snapshot");
    let early = s13_accept_refined(&st, "committed_prefix", None, None, None);
    let reader = takeover(&st.workspace, &st.job, Some(&st.publisher));
    r::register_consumer(&reader, &early, &forge::op(), None).expect("register_consumer");
    let replay = r::open_replay(&reader, &early, &forge::op()).expect("open_replay");
    let first = issue(&replay, 1);
    replay
        .acknowledge(&first, &forge::op())
        .expect("acknowledge");
    drop(replay);
    let (fresh, acceptance, attempt) = recover(&st, Some(&reader));
    let owner = r2_owner(&acceptance.binding, None);
    let session = begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
    drive(&session, &owner, &[2, 2, 1], true);
    finish_stream(&session, &owner, "EOF").expect("finish_stream");
    session.end(&forge::op()).expect("end");
    let state = r::consumer_state(&st.workspace, &early.consumer).expect("consumer_state");
    assert_eq!(
        (Some(state.checkpoint.clone()), state.extent, state.position),
        (old.checkpoint.clone(), 2, 1)
    );
    let latest = c::checkpoint_snapshot(&st.workspace, &st.job, &st.generation, None)
        .expect("checkpoint_snapshot");
    let late = s13_accept_refined(&st, "complete_capture", None, None, None);
    assert_eq!(
        (
            Some(late.checkpoint.clone()),
            late.extent,
            late.scope.as_str()
        ),
        (latest.checkpoint.clone(), 5, "complete_capture")
    );
    r::register_consumer(&fresh, &late, &forge::op(), None).expect("register_consumer");
    let (extents, end) = drain(
        &r::open_replay(&fresh, &late, &forge::op()).expect("open_replay"),
        2,
    );
    assert_eq!(extents, [(0, 2), (2, 4), (4, 5)]);
    assert_eq!(end.extent, 5);
    let continuations = (end.layers.iter())
        .find(|(k, _)| k == "continuations")
        .map(|(_, v)| v.clone())
        .expect("continuations");
    let Json::Array(continuations) = continuations else {
        panic!("continuations")
    };
    let Json::Array(head) = &continuations[0] else {
        panic!("a continuation")
    };
    assert_eq!(head[0], forge::str_json(&attempt.identity));
    let resumed = s13_accept_refined(
        &st,
        "committed_prefix",
        old.checkpoint.clone(),
        Some(early.consumer.clone()),
        Some(2),
    );
    let again = r::open_replay(&fresh, &resumed, &forge::op()).expect("open_replay");
    assert_eq!(again.position(), 1);
    assert_eq!(issue(&again, 2).occurrences(), [(st.generation.clone(), 1)]);
    verify_store(&st.workspace).expect("verify");
}

/// tests/test_jobs_recovery.py::test_every_admitted_r2_family_reconstructs_its_specification
///
/// Pure coverage over the same case list (`probe.r2_families` of both targets, from the
/// oracle's record, `families::cells`): each admitted cell is rebuilt from its source text
/// through its own builders; the live and loaded roots give one exact stable specification per
/// route (choice, coordinates, ordered source-use vector), serializable and ADBC ones differ, and
/// it is the oracle's text byte for byte but for `contract`: a compiled root's contract digest
/// covers its pin, whose producer identity holds the compatibility's code identity (the kit's
/// `supported()` is pietto-exec's recorded `7b87e7b4…`, the 0.2.3 oracle's is `b945c126…`), a
/// producer-identity field (R-W9-26), so only its form is compared.
#[test]
fn test_every_admitted_r2_family_reconstructs_its_specification() {
    use pietto_compiled::_project::project_compiled_build::build_compiled;
    use pietto_compiled::_project::project_compiled_loading::load_compiled;
    use pietto_compiled::ports::DescriptionCheckImpl;
    use pietto_exec::_project::project_execution::compiled_output;
    use pietto_exec::_project::project_execution_template::{
        bind_values, prepare_compiled_template, prepare_live_template,
    };
    use pietto_exec::ports::ExecArtifactPortImpl;
    use pietto_exec::py::ArtifactFields;

    let cells = super::families::cells();
    let count = |target: &str| cells.iter().filter(|c| c.target == target).count();
    assert_eq!((count("postgres"), count("mysql")), (62, 62));
    let excluded: Vec<_> = (cells.iter().filter(|c| c.excluded))
        .map(|c| (c.target.as_str(), c.id.as_str()))
        .collect();
    assert_eq!(
        excluded,
        [
            ("mysql", "V_join_full:null_keys"),
            ("mysql", "A_window_groups:exclude")
        ]
    );
    let supported = forge::supported();
    // MySQL now refuses a second read of a relation that picks among tied rows, which the
    // oracle admitted: these cells have no specification to reconstruct.
    let refused_on_mysql = [
        "S_set_boundaries:ordered_operands",
        "R2_repeated:tied_limit",
    ];
    let mut refused = 0;
    for cell in cells.iter().filter(|c| !c.excluded) {
        let label = format!("{}/{}/{}", cell.target, cell.group, cell.id);
        if cell.target == "mysql" && refused_on_mysql.contains(&cell.id.as_str()) {
            let blocker = ("PIE-B1003", "mysql_stored_relation_read_twice");
            let blockers = vec![(blocker.0.to_owned(), blocker.1.to_owned())];
            let refusal = super::families::refusal(cell);
            assert_eq!(refusal, ("BLOCKED".to_owned(), blockers), "{label}");
            refused += 1;
            continue;
        }
        let reference = super::families::fixture_reference(cell);
        let (artifact, query) = (&reference.artifact, &reference.query);
        let ArtifactFields::Project(base) = artifact.fields() else {
            panic!("a live artifact")
        };
        let loaded = pietto_project_base::_project::project_verification_scope::entry(|| {
            let built = build_compiled(
                &base.arena,
                base,
                reference.preparation.as_ref(),
                Some(query),
                &ExecArtifactPortImpl,
                supported.clone(),
                Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
            )
            .unwrap_or_else(|e| panic!("{label}: build_compiled {e:?}"));
            let root = load_compiled(
                &built.payload,
                &built.pin,
                &built.producer,
                &built.compatibility,
                supported,
                Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
                &ExecArtifactPortImpl,
            )
            .unwrap_or_else(|e| panic!("{label}: load_compiled {e:?}"));
            prepare_compiled_template(&root, supported)
        })
        .unwrap_or_else(|e| panic!("{label}: prepare_compiled_template {e:?}"));
        let live = prepare_live_template(
            artifact,
            reference.preparation.as_ref(),
            Some(query),
            supported,
        )
        .unwrap_or_else(|e| panic!("{label}: prepare_live_template {e:?}"));
        let values = super::families::fixed_values(artifact);
        assert_eq!(values.len(), cell.values, "{label}");
        let route = if cell.target == "mysql" {
            "mysql_rows"
        } else {
            "postgres_rows"
        };
        let mut texts = Vec::new();
        for template in [live, loaded] {
            let supplied: Vec<_> = (template.slots.iter().cloned())
                .zip(values.iter().cloned())
                .collect();
            assert_eq!(supplied.len(), template.slots.len(), "{label}: strict zip");
            let bound = bind_values(&template, &supplied, None)
                .unwrap_or_else(|e| panic!("{label}: bind_values {e:?}"));
            let (out, refinement, _program) = compiled_output(&bound, supported)
                .unwrap_or_else(|e| panic!("{label}: compiled_output {e:?}"));
            let refinement = refinement.expect("a refined output");
            let spec = |route: &str, isolation: &str| {
                x::specification(&refinement, &out, route, isolation, &Json::Null)
                    .unwrap_or_else(|e| panic!("{label}: specification {e:?}"))
            };
            let stable = spec(route, "stable");
            assert_ne!(spec(route, "serializable"), stable, "{label}");
            if cell.target == "postgres" {
                assert_ne!(spec("postgres_adbc", "stable"), stable, "{label}");
            }
            texts.push(stable);
        }
        assert_eq!(texts[0], texts[1], "{label}: live and loaded");
        let spec = loads(&texts[0]);
        let digest = |spec: &Json| match forge::field(spec, "contract") {
            Some(Json::Str(d)) => d.as_str().expect("UTF-8").to_owned(),
            other => panic!("{label}: contract {other:?}"),
        };
        let (ours, theirs) = (digest(&spec), digest(&loads(&cell.spec)));
        assert!(
            ours.len() == 64 && ours.bytes().all(|b| b.is_ascii_hexdigit()),
            "{label}"
        );
        assert_eq!(
            texts[0].replacen(&ours, &theirs, 1),
            cell.spec,
            "{label}: the oracle's specification"
        );
        let Some(Json::Array(sources)) = forge::field(&spec, "sources") else {
            panic!("{label}: sources")
        };
        let prefixes: Vec<_> = (sources.iter())
            .map(|s| match s {
                Json::Array(s) => [s[0].clone(), s[1].clone()],
                other => panic!("{other:?}"),
            })
            .collect();
        let expected: Vec<_> = (query.sources.iter())
            .map(|s| {
                [
                    forge::str_json(&s.source.namespace),
                    forge::str_json(&s.source.name),
                ]
            })
            .collect();
        assert_eq!(prefixes, expected, "{label}");
        let recorded: Vec<_> = (cell.sources.iter())
            .map(|[n, m]| [forge::str_json(n), forge::str_json(m)])
            .collect();
        assert_eq!(expected, recorded, "{label}: the oracle's source order");
        let Some(Json::Str(scheme)) = forge::field(&spec, "scheme") else {
            panic!("{label}: scheme")
        };
        let scheme = loads(scheme.as_str().expect("UTF-8"));
        assert_eq!(
            forge::field(&scheme, "choice"),
            Some(&forge::str_json(&query.policy.choice)),
            "{label}"
        );
        assert_eq!(query.policy.choice, cell.choice, "{label}");
    }
    assert_eq!(refused, refused_on_mysql.len());
}

/// tests/test_jobs_recovery.py::test_cancellation_expiry_replay_and_conflict_stop_progress
///
/// The expired acceptance is the test-only `MONOTONIC_SHIFT` (Python patches `_monotonic`).
#[test]
fn test_cancellation_expiry_replay_and_conflict_stop_progress() {
    let st = setup("cancellation");
    extract(&st, &[2], None, false, None);
    let (fresh, acceptance, attempt) = recover(&st, Some(&st.publisher));
    let owner = r2_owner(&acceptance.binding, None);
    let session = begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
    let staged = page(&session, &owner, 3).expect("page");
    assert!(session.ready());
    owner.borrow_mut().cancel = true;
    raises_store(session.reconcile(&forge::op()), "CONTINUATION_CANCELED");
    owner.borrow_mut().cancel = false;
    let barrier = forge::op();
    session.reconcile(&barrier).expect("reconcile");
    raises_store(session.reconcile(&forge::op()), "RECONCILIATION_RECORDED");
    // The same operation with a different request is a conflict, never a replay.
    session.forge_reconciled(false);
    session._observed.set(session._observed.get() + 1);
    raises_store(session.reconcile(&barrier), "OPERATION_CONFLICT");
    session._observed.set(session._observed.get() - 1);
    session.forge_reconciled(true);
    // An acceptance past its monotonic deadline stops the next write.
    r::MONOTONIC_SHIFT.set(acceptance.seconds as f64 + 1.0);
    let published = session.publish(&staged[0], &forge::op());
    r::MONOTONIC_SHIFT.set(0.0);
    raises_store(published, "ACCEPTANCE_EXPIRED");
    let found = rows(
        &st.workspace,
        "SELECT count(*) FROM chunk WHERE attempt = ?",
        &[&attempt.identity],
    );
    assert_eq!(found, [[i(0)]]);
    // A non-EOF end is still recorded as an honest provisional observation.
    finish_stream(&session, &owner, "EARLY_CLOSE").expect("finish_stream");
    let ended = session.end(&forge::op()).expect("end");
    assert_eq!(get(&ended, "checkpoint"), None);
    verify_store(&st.workspace).expect("verify");
}

/// tests/test_jobs_recovery.py::test_corrupt_or_missing_saved_bytes_are_refused_before_any_source
#[test]
fn test_corrupt_or_missing_saved_bytes_are_refused_before_any_source() {
    let st = setup("corrupt-saved");
    extract(&st, &[2, 2], None, false, None);
    let fresh = takeover(&st.workspace, &st.job, Some(&st.publisher));
    let snapshot = c::checkpoint_snapshot(&st.workspace, &st.job, &st.generation, None)
        .expect("checkpoint_snapshot");
    let chunks = std::path::Path::new(&st.workspace.root).join("chunks");
    let [first, second] = [0, 1].map(|n| chunks.join(&snapshot.members[n].file));
    let mut data = std::fs::read(&first).expect("read");
    *data.last_mut().expect("a byte") ^= 1;
    std::fs::write(&first, data).expect("write");
    raises_store(
        accept(&st.workspace, &st.job, &st.generation, Over::default()),
        "CHUNK_DIGEST",
    );
    std::fs::rename(&second, second.with_extension("moved")).expect("rename");
    raises(
        accept(&st.workspace, &st.job, &st.generation, Over::default()),
        "CHUNK_DIGEST|CHUNK_MISSING",
    );
    // Nothing was refetched or rewritten: the membership is unchanged.
    let again = c::checkpoint_snapshot(&st.workspace, &st.job, &st.generation, None)
        .expect("checkpoint_snapshot");
    assert_eq!(
        (again.checkpoint, again.members),
        (snapshot.checkpoint, snapshot.members)
    );
    fresh.close().expect("close");
}

/// tests/test_jobs_recovery.py::test_sessions_and_acceptances_never_cross_a_process
#[test]
fn test_sessions_and_acceptances_never_cross_a_process() {
    let st = setup("cross-process");
    extract(&st, &[2], None, false, None);
    let (fresh, mut acceptance, attempt) = recover(&st, Some(&st.publisher));
    let owner = r2_owner(&acceptance.binding, None);
    let mut session = begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
    let other = rustix::process::Pid::from_raw(1).expect("pid 1");
    session.forge_pid(other);
    raises_store(session.stage(), "CAPTURE_FOREIGN_PROCESS");
    drop(session);
    Arc::get_mut(&mut acceptance)
        .expect("the one handle")
        .forge_pid(other);
    raises_store(
        begin(
            &fresh,
            &acceptance,
            &attempt,
            &r2_owner(&acceptance.binding, None),
        ),
        "ACCEPTANCE_FOREIGN_PROCESS",
    );
}

/// tests/test_jobs_recovery.py::test_empty_refined_result_keeps_a_schema_member_with_empty_coordinates
///
/// Python stubs the fresh owner's schema and the saved chunk (`"SCHEMA"`); here the fresh owner
/// opens its real checked output and the saved schema member is read for real, so the schemas
/// compared are the real ones.
#[test]
fn test_empty_refined_result_keeps_a_schema_member_with_empty_coordinates() {
    for saved in [true, false] {
        let st = setup(&format!("empty-refined-{saved}"));
        let order: &[usize] = if saved { &[0] } else { &[] };
        extract(&st, &[], Some(order), saved, None);
        for row in rows(&st.workspace, "SELECT descriptor FROM chunk", &[]) {
            let descriptor = loads(text_of(&row[0]));
            assert_eq!(
                forge::field(&descriptor, "coordinates"),
                Some(&Json::Array(Vec::new()))
            );
        }
        let (fresh, acceptance, attempt) = recover(&st, Some(&st.publisher));
        assert_eq!(acceptance.known, saved.then_some(0));
        let owner = r2_owner(&acceptance.binding, None);
        let session = begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
        assert_eq!(session.ready(), !saved);
        if !saved {
            session.reconcile(&forge::op()).expect("reconcile");
        }
        // The fresh empty result's schema: the owner's opened checked output.
        crate::_project::project_job_capture::CaptureOwner::open(&mut *owner.borrow_mut())
            .expect("open");
        let staged = finish_stream(&session, &owner, "EOF")
            .expect("finish_stream")
            .expect("EOF");
        assert_eq!(staged.len(), usize::from(!saved));
        if saved {
            session.reconcile(&forge::op()).expect("reconcile");
        }
        for item in &staged {
            session.publish(item, &forge::op()).expect("publish");
        }
        let ended = session.end(&forge::op()).expect("end");
        let latest = c::checkpoint_snapshot(&st.workspace, &st.job, &st.generation, None)
            .expect("checkpoint_snapshot");
        assert_eq!(
            (latest.frontier, latest.observed_end, latest.holes.clone()),
            (0, Some(0), vec![])
        );
        assert_eq!(get(&ended, "checkpoint"), latest.checkpoint);
        assert_eq!(
            latest
                .members
                .iter()
                .map(|m| (m.start, m.stop))
                .collect::<Vec<_>>(),
            [(0, 0)]
        );
        verify_store(&st.workspace).expect("verify");
    }
}

/// One valid statement time, as the first attempt of a `now()` generation reads it.
const CLOCK: &str = "2026-11-13 10:00:00.123456";
const LATER: &str = "2026-11-13 10:00:01.000000";

/// The stored specification of the one extraction of a store.
fn stored_specification(st: &forge::Store) -> String {
    let found = rows(&st.workspace, "SELECT specification FROM extraction", &[]);
    text_of(&found[0][0]).to_owned()
}

/// `x.continuation_replay_request(workspace, job, generation, checkpoint=..., values=values,
/// **probe.trust(built))`.
fn replay_request(st: &forge::Store, built: &super::r2::Refined) -> JobResult<Json> {
    let snapshot = c::checkpoint_snapshot(&st.workspace, &st.job, &st.generation, None)?;
    x::continuation_replay_request(
        &st.workspace,
        &st.job,
        &st.generation,
        snapshot.checkpoint.as_deref(),
        &built.values,
        &built.built.pin,
        &built.built.producer,
        &built.built.compatibility,
        None,
        None,
        None,
        forge::supported(),
    )
}

/// tests/test_jobs_recovery.py::test_a_now_generation_records_the_time_every_recovery_binds
#[test]
fn test_a_now_generation_records_the_time_every_recovery_binds() {
    let st = now_setup("now-generation");
    let built = now_refined();
    extract(&st, &[2], None, false, Some(CLOCK));
    let text = stored_specification(&st);
    assert_eq!(
        forge::field(&loads(&text), "statement_time"),
        Some(&forge::str_json(CLOCK))
    );
    replay_request(&st, built).expect("continuation_replay_request");
    let (fresh, acceptance, attempt) = recover_with(&st, Some(&st.publisher), built);
    assert_eq!(acceptance.clock.as_deref(), Some(CLOCK));
    for clock in [Some(LATER), None] {
        let owner = r2_owner(&acceptance.binding, clock);
        raises(
            begin(&fresh, &acceptance, &attempt, &owner),
            "^EXTRACTION_SPECIFICATION$",
        );
    }
    begin(
        &fresh,
        &acceptance,
        &attempt,
        &r2_owner(&acceptance.binding, Some(CLOCK)),
    )
    .expect("begin_continuation");
    let (output, _refinement, _program) =
        pietto_exec::_project::project_execution::compiled_output(&st.binding, forge::supported())
            .expect("compiled_output");
    c::_recorded_refinement(&st.binding, &output, "postgres_rows", "stable", &text)
        .expect("_recorded_refinement");
    c::verified_stored_output(
        &st.workspace,
        &st.job,
        &st.generation,
        &st.binding,
        "postgres_rows",
        forge::supported(),
    )
    .expect("verified_stored_output");
    verify_store(&st.workspace).expect("verify");
    fresh.close().expect("close");
}

/// tests/test_jobs_recovery.py::test_every_recovery_reader_refuses_a_changed_statement_time
///
/// Python returns each damaged text from a replaced `_recovery_metadata`; here it is the stored
/// specification itself (an edit of the extraction row), which both readers read.
#[test]
fn test_every_recovery_reader_refuses_a_changed_statement_time() {
    let now = now_setup("changed-time-now");
    extract(&now, &[2], None, false, Some(CLOCK));
    let plain = setup("changed-time-plain");
    extract(&plain, &[2], None, false, None);
    let cases = [
        (&now, now_refined(), Some(CLOCK)),
        (&plain, refined(), None),
    ];
    for (st, _built, clock) in &cases {
        let (output, refinement, _program) =
            pietto_exec::_project::project_execution::compiled_output(
                &st.binding,
                forge::supported(),
            )
            .expect("compiled_output");
        let other = if clock.is_none() {
            forge::str_json(LATER)
        } else {
            Json::Null
        };
        raises(
            x::specification(
                &refinement.expect("refined"),
                &output,
                "postgres_rows",
                "stable",
                &other,
            ),
            "^EXTRACTION_SPECIFICATION$",
        );
    }
    let with_time = |text: &str, value: Option<&str>| -> String {
        let Json::Object(mut items) = loads(text) else {
            panic!("an object")
        };
        let at = (items.iter()).position(
            |(k, _)| matches!(k, pyvalue::json::Key::Str(k) if k.as_str() == Some("statement_time")),
        );
        match (value, at) {
            (None, Some(at)) => {
                items.remove(at);
            }
            (Some(value), Some(at)) => items[at].1 = forge::str_json(value),
            (Some(value), None) => {
                items.push((
                    pyvalue::json::Key::Str("statement_time".into()),
                    forge::str_json(value),
                ));
            }
            (None, None) => panic!("no time to delete"),
        }
        s::_json(&Json::Object(items))
            .expect("_json")
            .as_str()
            .expect("UTF-8")
            .to_owned()
    };
    let (now_text, plain_text) = (stored_specification(&now), stored_specification(&plain));
    let arabic = CLOCK.replace('1', "\u{0661}");
    let (iso, seconds, newline, offset, zulu) = (
        CLOCK.replace(' ', "T"),
        CLOCK[..19].to_owned(),
        format!("{CLOCK}\n"),
        format!("{CLOCK}+00:00"),
        format!("{CLOCK}Z"),
    );
    let mut damaged = Vec::new();
    for value in [
        None,
        Some(iso.as_str()),
        Some(seconds.as_str()),
        Some("2026-11-13 10:00:00.0"),
        Some("0999-12-31 23:59:59.000000"),
        Some(newline.as_str()),
        Some(arabic.as_str()),
        Some("infinity"),
        Some(offset.as_str()),
        Some(zulu.as_str()),
    ] {
        damaged.push((0, with_time(&now_text, value)));
    }
    damaged.push((1, with_time(&plain_text, Some(CLOCK))));
    for (case, text) in damaged {
        let (st, built, _clock) = &cases[case];
        super::raw_edit(
            &st.workspace.root,
            "UPDATE extraction SET specification = ?",
            &[&text],
        );
        raises(replay_request(st, built), "^EXTRACTION_SPECIFICATION$");
        let over = Over {
            built: Some(built),
            ..Over::default()
        };
        raises(
            accept(&st.workspace, &st.job, &st.generation, over),
            "^EXTRACTION_SPECIFICATION$",
        );
    }
}
