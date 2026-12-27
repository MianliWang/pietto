//! `tests/test_jobs_capture.py` (base `c32efdd`): the S12 capture protocol (lineage, fence,
//! holes, idempotency, retention, damage) over the Arrow-free storage step. Each test builds its
//! store from source text (`forge::small_store`, the module's `setup` fixture: the small
//! compiled template, slot bound to 1, a v2 workspace).

use std::sync::Arc;

use pyvalue::json::{Key, Value as Json};

use super::forge::{self, int, raises_store, str_json, verify_store};
use super::{stage_frame, staged};
use crate::_project::project_job_capture::{self as c, CaptureSession, StagedChunk};
use crate::_project::project_job_chunks as k;
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace as w;

/// `finish(publisher, session)`: close the never-connected owner and record its exact closed
/// layers.
fn finish(publisher: &Arc<s::Publisher>, session: &CaptureSession) -> s::OperationResult {
    session.owner.borrow_mut().close();
    let owner = session.owner.borrow();
    s::record_attempt(publisher, &session.attempt, &*owner, &forge::op()).expect("record_attempt")
}

fn snapshot(
    store: &forge::Store,
    generation: &str,
    checkpoint: Option<&str>,
) -> c::CheckpointSnapshot {
    c::checkpoint_snapshot(&store.workspace, &store.job, generation, checkpoint).expect("snapshot")
}

fn chunks_of(snapshot: &c::CheckpointSnapshot) -> Vec<String> {
    snapshot.members.iter().map(|m| m.chunk.clone()).collect()
}

/// A crafted staged chunk of `b`'s file and session with another extent.
fn crafted(b: &StagedChunk, start: i64, stop: i64) -> Arc<StagedChunk> {
    Arc::new(StagedChunk {
        session: b.session,
        identity: w::new_identity("chk"),
        start,
        stop,
        batches: 1,
        name: b.name.clone(),
        size: b.size,
        digest: b.digest.clone(),
        descriptor: b.descriptor.clone(),
        device: b.device,
        inode: b.inode,
        changed: b.changed,
    })
}

fn purpose(text: &str) -> Json {
    forge::scope(&[("purpose", str_json(text))])
}

/// tests/test_jobs_capture.py::test_required_hole_history_and_immutable_checkpoints
#[test]
fn test_required_hole_history_and_immutable_checkpoints() {
    let st = forge::small_store("capture-holes");
    let session = forge::capture_of(&st);
    let (first, second, third) = (
        staged(&session, 2),
        staged(&session, 2),
        staged(&session, 2),
    );
    assert_eq!(
        [first.as_ref(), second.as_ref(), third.as_ref()].map(|x| (x.start, x.stop)),
        [(0, 2), (2, 4), (4, 6)]
    );
    let one = session.publish(&first, &forge::op()).unwrap();
    let three = session.publish(&third, &forge::op()).unwrap();
    assert_eq!(
        (
            int(&three, "ordinal"),
            int(&three, "frontier"),
            int(&three, "members")
        ),
        (2, 2, 2)
    );
    let current = snapshot(&st, &st.generation, None);
    assert_eq!(current.committed, [(0, 2), (4, 6)]);
    assert_eq!((current.frontier, current.holes.clone()), (2, vec![(2, 4)]));
    assert!(current.integrity == "RECORDED" && current.observed_end.is_none());
    let two = session.publish(&second, &forge::op()).unwrap();
    assert_eq!(
        (
            int(&two, "ordinal"),
            int(&two, "frontier"),
            int(&two, "members")
        ),
        (3, 6, 3)
    );
    for (result, frontier, committed) in [
        (&one, 2, vec![(0, 2)]),
        (&three, 2, vec![(0, 2), (4, 6)]),
        (&two, 6, vec![(0, 2), (2, 4), (4, 6)]),
    ] {
        let old = snapshot(
            &st,
            &st.generation,
            Some(&forge::text(result, "checkpoint")),
        );
        assert_eq!((old.frontier, old.committed), (frontier, committed));
    }
    session.owner.borrow_mut().close();
    session.end(&forge::op()).unwrap();
    let last = snapshot(&st, &st.generation, None);
    assert_eq!(
        (last.observed_end, last.holes.clone(), last.ordinal),
        (Some(6), vec![], 3)
    );
    let unknown = str_json("UNKNOWN");
    let expected = [
        ("attempt_terminal", Json::Null),
        ("source", unknown.clone()),
        ("transaction", unknown.clone()),
        ("delivery", unknown.clone()),
        ("cancel", unknown.clone()),
        ("cleanup", unknown.clone()),
        ("remote_source_use_end", unknown),
        ("publication", str_json("NOT_IMPLEMENTED_BY_S12")),
        ("consumer_ack", str_json("NOT_IMPLEMENTED_BY_S12")),
    ];
    assert_eq!(last.layers.len(), expected.len());
    for (name, value) in expected {
        assert_eq!(forge::layer(&last, name), value, "{name}");
    }
    assert_eq!(last.session_source.as_deref(), Some("EARLY_CLOSE"));
    let summary = verify_store(&st.workspace).unwrap();
    assert_eq!(
        (
            summary["captures"],
            summary["chunks"],
            summary["checkpoints"]
        ),
        (1, 3, 3)
    );
    assert_eq!(forge::files(&st.workspace, "referenced").len(), 3);
    for name in ["orphans", "staging", "missing"] {
        assert!(forge::files(&st.workspace, name).is_empty(), "{name}");
    }
}

/// A generation's chunks have a bound of their own: past it the workspace is not full.
#[test]
fn a_chunk_past_the_bound_of_its_generation_is_refused_as_that() {
    let st = forge::small_store("capture-chunk-limit");
    let session = forge::capture_of(&st);
    let [first, last, past] = [(); 3].map(|()| staged(&session, 2));
    session.publish(&first, &forge::op()).unwrap();
    // Copies of the first chunk, far behind it, up to one below the bound.
    w::write(&st.workspace, |c| {
        Ok(c.execute(
            "WITH RECURSIVE n(i) AS (VALUES (1) UNION ALL SELECT i + 1 FROM n WHERE i < ?) \
             INSERT INTO chunk SELECT identity || i, job, generation, attempt, 1000 + i, 1001 + i, \
             batches, file || i, bytes, digest, descriptor, publisher_epoch, publisher_instance \
             FROM chunk, n",
            [c::MAX_CHUNKS_PER_GENERATION - 2],
        )?)
    })
    .unwrap();
    session.publish(&last, &forge::op()).unwrap();
    raises_store(
        session.publish(&past, &forge::op()),
        "GENERATION_CHUNK_LIMIT",
    );
}

/// tests/test_jobs_capture.py::test_schema_only_chunk_stands_alone_and_extents_never_overlap
#[test]
fn test_schema_only_chunk_stands_alone_and_extents_never_overlap() {
    let st = forge::small_store("capture-schema-only");
    let session = forge::capture_of(&st);
    let empty = stage_frame(&session, 0, 64, Some("EOF")).unwrap();
    assert_eq!((empty.start, empty.stop, empty.batches), (0, 0, 0));
    let result = session.publish(&empty, &forge::op()).unwrap();
    assert_eq!((int(&result, "frontier"), int(&result, "members")), (0, 1));
    let late = staged(&session, 2);
    raises_store(session.publish(&late, &forge::op()), "CAPTURE_OVERLAP");
    // A second generation: data first, then a crafted overlapping extent.
    finish(&st.publisher, &session);
    let other = forge::generation(&st.publisher, &st.record, &st.binding);
    let second = forge::capture(&st.publisher, &other, &st.binding);
    let (a, b) = (staged(&second, 2), staged(&second, 2));
    second.publish(&a, &forge::op()).unwrap();
    let before = snapshot(&st, &other, None);
    let overlapping = crafted(&b, 1, 3);
    second
        ._staged
        .borrow_mut()
        .insert(overlapping.identity.clone(), Arc::clone(&overlapping));
    raises_store(
        second.publish(&overlapping, &forge::op()),
        "CAPTURE_OVERLAP",
    );
    raises_store(second.publish(&a, &forge::op()), "CAPTURE_STAGED_FOREIGN");
    raises_store(session.publish(&b, &forge::op()), "CAPTURE_STAGED_FOREIGN");
    assert_eq!(snapshot(&st, &other, None), before);
    second.owner.borrow_mut().close();
    second.end(&forge::op()).unwrap();
    second
        ._staged
        .borrow_mut()
        .shift_remove(&overlapping.identity);
    let beyond = crafted(&b, 4, 6);
    second
        ._staged
        .borrow_mut()
        .insert(beyond.identity.clone(), Arc::clone(&beyond));
    raises_store(second.publish(&beyond, &forge::op()), "CAPTURE_EXTENT");
    second._staged.borrow_mut().shift_remove(&beyond.identity);
    assert_eq!(
        int(&second.publish(&b, &forge::op()).unwrap(), "frontier"),
        4
    );
    assert_eq!(verify_store(&st.workspace).unwrap()["chunks"], 3);
}

/// tests/test_jobs_capture.py::test_one_original_capture_attempt_per_generation
#[test]
fn test_one_original_capture_attempt_per_generation() {
    let st = forge::small_store("capture-one-attempt");
    let template = &forge::small().template;
    let attempt = Arc::new(
        s::open_attempt(&st.publisher, &st.generation, &st.binding, &forge::op()).unwrap(),
    );
    let owner = forge::pg_owner(&st.binding, 2);
    // Same vector, different live binding.
    let rebound = s::bind_record(&st.workspace, &st.job, template, &st.record).unwrap();
    let wrong = forge::pg_owner(&rebound, 2);
    raises_store(
        c::begin_capture(
            &st.publisher,
            &attempt,
            &forge::as_owner(&wrong),
            &forge::op(),
        ),
        "ATTEMPT_OWNER",
    );
    let closed = forge::pg_owner(&st.binding, 2);
    closed.borrow_mut().close();
    raises_store(
        c::begin_capture(
            &st.publisher,
            &attempt,
            &forge::as_owner(&closed),
            &forge::op(),
        ),
        "CAPTURE_OWNER_STATE",
    );
    let impostor = Arc::new(s::Publisher::new(
        Arc::clone(&st.workspace),
        st.job.clone(),
        st.publisher.epoch,
        st.publisher.instance.clone(),
        st.publisher
            .revision
            .load(std::sync::atomic::Ordering::Relaxed),
        std::fs::File::open("/dev/null").unwrap().into(),
    ));
    let fake = Arc::new(s::AttemptHandle {
        publisher: impostor,
        identity: attempt.identity.clone(),
        generation: st.generation.clone(),
        ordinal: 1,
        route: "postgres_rows".to_owned(),
        isolation: "stable".to_owned(),
        binding: Arc::clone(&st.binding),
        reason: Default::default(),
    });
    raises_store(
        c::begin_capture(&st.publisher, &fake, &forge::as_owner(&owner), &forge::op()),
        "ATTEMPT_PUBLISHER",
    );
    let session = c::begin_capture(
        &st.publisher,
        &attempt,
        &forge::as_owner(&owner),
        &forge::op(),
    )
    .unwrap();
    staged(&session, 2);
    finish(&st.publisher, &session);
    let first = session.staged()[0].clone();
    raises_store(session.publish(&first, &forge::op()), "ATTEMPT_TERMINAL");
    let later = Arc::new(
        s::open_attempt(&st.publisher, &st.generation, &st.binding, &forge::op()).unwrap(),
    );
    let later_owner = forge::pg_owner(&st.binding, 2);
    raises_store(
        c::begin_capture(
            &st.publisher,
            &later,
            &forge::as_owner(&later_owner),
            &forge::op(),
        ),
        "CAPTURE_EXISTS",
    );
    later_owner.borrow_mut().close();
    s::record_attempt(&st.publisher, &later, &*later_owner.borrow(), &forge::op()).unwrap();
    let current = snapshot(&st, &st.generation, None);
    assert_eq!(
        (current.attempt.as_str(), current.members.len()),
        (attempt.identity.as_str(), 0)
    );
    assert_eq!(
        forge::layer(&current, "attempt_terminal"),
        str_json("OUTCOME")
    );
    assert_eq!(
        forge::files(&st.workspace, "orphans"),
        [first.name.as_str()]
    );
    verify_store(&st.workspace).unwrap();
}

/// tests/test_jobs_capture.py::test_cancellation_and_publisher_change_refuse_new_progress
#[test]
fn test_cancellation_and_publisher_change_refuse_new_progress() {
    let st = forge::small_store("capture-cancellation");
    let session = forge::capture_of(&st);
    let (first, paused) = (staged(&session, 2), staged(&session, 2));
    session.publish(&first, &forge::op()).unwrap();
    // Ownership changes while `paused` is durable but unpublished.
    session.owner.borrow_mut().close();
    drop(st.publisher._fd.lock().unwrap().take());
    let other_handle = forge::open_workspace(&st.workspace.root, &st.workspace.identity).unwrap();
    let other = s::claim_publisher(&other_handle, &st.job, &forge::op()).unwrap();
    raises_store(session.publish(&paused, &forge::op()), "PUBLISHER_STALE");
    raises_store(session.end(&forge::op()), "PUBLISHER_STALE");
    let seen = c::checkpoint_snapshot(&other_handle, &st.job, &st.generation, None).unwrap();
    assert_eq!((seen.frontier, seen.members.len()), (2, 1));
    assert_eq!(
        forge::files(&other_handle, "orphans"),
        [paused.name.as_str()]
    );
    s::interrupt_attempt(&other, &session.attempt.identity, &forge::op()).unwrap();
    let seen = c::checkpoint_snapshot(&other_handle, &st.job, &st.generation, None).unwrap();
    assert_eq!(forge::layer(&seen, "source"), str_json("UNKNOWN"));
    s::cancel_job(&other, &forge::op()).unwrap();
    let record = s::job_record(&other_handle, &st.job).unwrap();
    let Json::Str(first_binding) = &record.bindings[0] else {
        panic!("binding identity")
    };
    raises_store(
        s::register_generation(
            &other,
            first_binding.as_str().unwrap(),
            &st.binding,
            "postgres_rows",
            "stable",
            &forge::op(),
        ),
        "JOB_STATE",
    );
    // Retention and release remain truthful control operations.
    let held = c::retain_checkpoint(
        &other,
        &st.generation,
        &purpose("audit"),
        &forge::op(),
        None,
    )
    .unwrap();
    c::release_retention(&other, held.retention.as_deref().unwrap(), &forge::op()).unwrap();
    verify_store(&other_handle).unwrap();
    other.close().unwrap();
    st.publisher
        ._closed
        .store(true, std::sync::atomic::Ordering::Relaxed);
    other_handle.close().unwrap();
}

/// tests/test_jobs_capture.py::test_cancelled_job_refuses_publication_before_metadata
#[test]
fn test_cancelled_job_refuses_publication_before_metadata() {
    let st = forge::small_store("capture-cancelled");
    let session = forge::capture_of(&st);
    let pending = staged(&session, 2);
    s::cancel_job(&st.publisher, &forge::op()).unwrap();
    raises_store(session.publish(&pending, &forge::op()), "JOB_STATE");
    assert!(snapshot(&st, &st.generation, None).members.is_empty());
    session.owner.borrow_mut().close();
    assert_eq!(int(&session.end(&forge::op()).unwrap(), "observed"), 2);
    assert_eq!(snapshot(&st, &st.generation, None).holes, [(0, 2)]);
}

/// tests/test_jobs_capture.py::test_final_object_identity_is_rechecked_at_publication
#[test]
fn test_final_object_identity_is_rechecked_at_publication() {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let st = forge::small_store("capture-object");
    let session = forge::capture_of(&st);
    let (replaced, removed) = (staged(&session, 2), staged(&session, 2));
    let root = std::path::Path::new(&st.workspace.root).join("chunks");
    let data = std::fs::read(root.join(&replaced.name)).unwrap();
    std::fs::remove_file(root.join(&replaced.name)).unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(root.join(&replaced.name))
        .unwrap()
        .write_all(&data)
        .unwrap();
    std::fs::set_permissions(
        root.join(&replaced.name),
        std::fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    raises_store(session.publish(&replaced, &forge::op()), "CHUNK_OBJECT");
    std::fs::remove_file(root.join(&removed.name)).unwrap();
    raises_store(session.publish(&removed, &forge::op()), "CHUNK_MISSING");
    assert!(snapshot(&st, &st.generation, None).members.is_empty());
    assert_eq!(verify_store(&st.workspace).unwrap()["chunks"], 0);
}

/// tests/test_jobs_capture.py::test_ambiguous_commit_has_zero_or_one_queryable_effect
///
/// Python replaces `project_job_workspace.commit`; Rust has no seam, so the test-only
/// `COMMIT_FAULT` (ruling Q2(b)) fails each commit of this thread as a lost reply.
#[test]
fn test_ambiguous_commit_has_zero_or_one_queryable_effect() {
    for injection in ["before_commit", "after_commit"] {
        let st = forge::small_store("capture-ambiguous");
        let session = forge::capture_of(&st);
        let pending = staged(&session, 2);
        let operation = forge::op();
        w::COMMIT_FAULT.set(Some(injection == "after_commit"));
        let published = session.publish(&pending, &operation);
        w::COMMIT_FAULT.set(None);
        raises_store(published, "STORE_COMMIT_UNKNOWN");
        raises_store(session.publish(&pending, &operation), "WORKSPACE_RETIRED");
        let fresh = forge::open_workspace(&st.workspace.root, &st.workspace.identity).unwrap();
        let found = s::query_operation(&fresh, &operation, None, None).unwrap();
        let seen = c::checkpoint_snapshot(&fresh, &st.job, &st.generation, None).unwrap();
        if injection == "before_commit" {
            assert!(found.is_none() && seen.members.is_empty());
            assert_eq!(forge::files(&fresh, "orphans"), [pending.name.as_str()]);
        } else {
            let found = found.expect("the committed operation");
            assert_eq!(found.observation, "QUERIED");
            assert_eq!(
                (found.kind.as_str(), forge::text(&found, "chunk")),
                ("publish_chunk", pending.identity.clone())
            );
            assert_eq!(chunks_of(&seen), [pending.identity.as_str()]);
            assert_eq!(seen.checkpoint, Some(forge::text(&found, "checkpoint")));
        }
        verify_store(&fresh).unwrap();
        fresh.close().unwrap();
    }
}

/// tests/test_jobs_capture.py::test_operation_identity_replays_and_conflicts_exactly
#[test]
fn test_operation_identity_replays_and_conflicts_exactly() {
    let st = forge::small_store("capture-operation");
    let session = forge::capture_of(&st);
    let (first, second) = (staged(&session, 2), staged(&session, 2));
    let operation = forge::op();
    session.publish(&first, &operation).unwrap();
    let revision = st
        .publisher
        .revision
        .load(std::sync::atomic::Ordering::Relaxed);
    raises_store(session.publish(&second, &operation), "OPERATION_CONFLICT");
    assert_eq!(
        st.publisher
            .revision
            .load(std::sync::atomic::Ordering::Relaxed),
        revision
    );
    assert_eq!(
        chunks_of(&snapshot(&st, &st.generation, None)),
        [first.identity.as_str()]
    );
    let retain = forge::op();
    let held = c::retain_checkpoint(
        &st.publisher,
        &st.generation,
        &purpose("read"),
        &retain,
        None,
    )
    .unwrap();
    let again = c::retain_checkpoint(
        &st.publisher,
        &st.generation,
        &purpose("read"),
        &retain,
        None,
    )
    .unwrap();
    assert!(again.retention == held.retention && again.members == held.members);
    raises_store(
        c::retain_checkpoint(
            &st.publisher,
            &st.generation,
            &purpose("other"),
            &retain,
            None,
        ),
        "OPERATION_CONFLICT",
    );
    finish(&st.publisher, &session);
    let replay = forge::op();
    // `_other_generation(publisher, binding)`.
    let record = s::job_record(&st.publisher.workspace, &st.publisher.job).unwrap();
    let Json::Str(record) = &record.bindings[0] else {
        panic!("binding identity")
    };
    let other = forge::generation(&st.publisher, record.as_str().unwrap(), &st.binding);
    let attempt =
        Arc::new(s::open_attempt(&st.publisher, &other, &st.binding, &forge::op()).unwrap());
    let owner = forge::pg_owner(&st.binding, 2);
    c::begin_capture(&st.publisher, &attempt, &forge::as_owner(&owner), &replay).unwrap();
    let owner = forge::pg_owner(&st.binding, 2);
    raises_store(
        c::begin_capture(&st.publisher, &attempt, &forge::as_owner(&owner), &replay),
        "CAPTURE_REPLAYED",
    );
}

/// tests/test_jobs_capture.py::test_retention_references_protected_set_and_release
#[test]
fn test_retention_references_protected_set_and_release() {
    let st = forge::small_store("capture-retention");
    let session = forge::capture_of(&st);
    let p_x = forge::scope(&[("p", str_json("x"))]);
    raises_store(
        c::retain_checkpoint(&st.publisher, &st.generation, &p_x, &forge::op(), None),
        "CHECKPOINT_UNKNOWN",
    );
    let a = staged(&session, 2);
    session.publish(&a, &forge::op()).unwrap();
    let read = forge::scope(&[
        ("purpose", str_json("read")),
        ("minimum", forge::int_json(1)),
    ]);
    let held =
        c::retain_checkpoint(&st.publisher, &st.generation, &read, &forge::op(), None).unwrap();
    assert!(held.retention.is_some() && chunks_of(&held) == [a.identity.clone()]);
    let b = staged(&session, 2);
    session.publish(&b, &forge::op()).unwrap();
    let both = std::collections::BTreeSet::from([a.identity.clone(), b.identity.clone()]);
    assert_eq!(c::protected_chunks(&st.workspace, &st.job).unwrap(), both);
    let bad = [
        Json::Object(vec![]),
        forge::scope(&[("p", Json::Float(1.5))]),
        Json::Object(vec![(Key::Int(1.into()), str_json("x"))]),
        str_json("read"),
        forge::scope(&[("p", str_json(&"x".repeat(5000)))]),
    ];
    for scope in &bad {
        raises_store(
            c::retain_checkpoint(&st.publisher, &st.generation, scope, &forge::op(), None),
            "RETENTION_SCOPE",
        );
    }
    let retention = held.retention.clone().unwrap();
    c::release_retention(&st.publisher, &retention, &forge::op()).unwrap();
    raises_store(
        c::release_retention(&st.publisher, &retention, &forge::op()),
        "RETENTION_RELEASED",
    );
    raises_store(
        c::release_retention(&st.publisher, &w::new_identity("ret"), &forge::op()),
        "RETENTION_UNKNOWN",
    );
    // Latest members remain protected; nothing was deleted by any release.
    assert_eq!(c::protected_chunks(&st.workspace, &st.job).unwrap(), both);
    assert_eq!(forge::files(&st.workspace, "referenced").len(), 2);
    let old = c::retain_checkpoint(
        &st.publisher,
        &st.generation,
        &purpose("crash"),
        &forge::op(),
        held.checkpoint.as_deref(),
    )
    .unwrap();
    let old_retention = old.retention.clone().unwrap();
    // A foreign job cannot release it, a later publisher of this job can.
    let template = &forge::small().template;
    let foreign_job = forge::text(
        &s::register_job(&st.workspace, template, &forge::op()).unwrap(),
        "job",
    );
    let foreign = s::claim_publisher(&st.workspace, &foreign_job, &forge::op()).unwrap();
    raises_store(
        c::release_retention(&foreign, &old_retention, &forge::op()),
        "RETENTION_UNKNOWN",
    );
    foreign.close().unwrap();
    st.publisher.close().unwrap();
    let later = s::claim_publisher(&st.workspace, &st.job, &forge::op()).unwrap();
    assert_eq!(c::protected_chunks(&st.workspace, &st.job).unwrap(), both);
    c::release_retention(&later, &old_retention, &forge::op()).unwrap();
    verify_store(&st.workspace).unwrap();
    later.close().unwrap();
}

/// `_first_checkpoint(connection, generation)`.
fn first_checkpoint(connection: &rusqlite::Connection, generation: &str) -> String {
    connection
        .query_row(
            "SELECT identity FROM checkpoint WHERE generation = ? AND ordinal = 1",
            [generation],
            |r| r.get(0),
        )
        .unwrap()
}

/// tests/test_jobs_capture.py::test_recorded_metadata_damage_refuses_without_erasing_history
#[test]
fn test_recorded_metadata_damage_refuses_without_erasing_history() {
    let st = forge::small_store("capture-damage");
    let session = forge::capture_of(&st);
    for _ in 0..2 {
        session.publish(&staged(&session, 2), &forge::op()).unwrap();
    }
    st.workspace.close().unwrap();
    let database = std::path::Path::new(&st.workspace.root).join("store.sqlite");
    let raw = rusqlite::Connection::open(&database).unwrap();
    raw.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
    let first = first_checkpoint(&raw, &st.generation);
    raw.execute(
        "UPDATE checkpoint SET frontier = 4 WHERE identity = ?",
        [&first],
    )
    .unwrap();
    drop(raw);
    let reopened = forge::open_workspace(&st.workspace.root, &st.workspace.identity).unwrap();
    let first = first_checkpoint(&reopened.r#use().unwrap(), &st.generation);
    raises_store(
        c::checkpoint_snapshot(&reopened, &st.job, &st.generation, Some(&first)),
        "CHECKPOINT_MEMBERS",
    );
    let latest = c::checkpoint_snapshot(&reopened, &st.job, &st.generation, None).unwrap();
    assert_eq!(latest.frontier, 4);
    raises_store(
        verify_store(&reopened),
        "STORE_INVARIANT_CHECKPOINT_HISTORY",
    );
    assert!(s::job_record(&reopened, &st.job).unwrap().operations.len() >= 6);
    reopened.close().unwrap();
}

/// tests/test_jobs_capture.py::test_independent_history_replay_rejects_row_damage
#[test]
fn test_independent_history_replay_rejects_row_damage() {
    for (damage, category) in [
        ("descriptor", "CHUNK_HISTORY"),
        ("member", "CHECKPOINT_HISTORY"),
        ("epoch", "CHUNK_HISTORY"),
        ("end", "END_HISTORY"),
        ("retention", "RETENTION_HISTORY"),
    ] {
        let st = forge::small_store("capture-replay-damage");
        let session = forge::capture_of(&st);
        let (a, b) = (staged(&session, 2), staged(&session, 2));
        session.publish(&a, &forge::op()).unwrap();
        session.publish(&b, &forge::op()).unwrap();
        session.owner.borrow_mut().close();
        session.end(&forge::op()).unwrap();
        let p_x = forge::scope(&[("p", str_json("x"))]);
        let held =
            c::retain_checkpoint(&st.publisher, &st.generation, &p_x, &forge::op(), None).unwrap();
        verify_store(&st.workspace).unwrap();
        {
            let connection = st.workspace.r#use().unwrap();
            connection
                .execute_batch("PRAGMA foreign_keys = OFF")
                .unwrap();
            match damage {
                "descriptor" => {
                    let parsed = pyvalue::json_read::loads(
                        &pyvalue::PyStr::from(b.descriptor.as_str()),
                        &mut Default::default(),
                    )
                    .unwrap();
                    let Json::Object(mut pairs) = parsed else {
                        panic!("descriptor")
                    };
                    for (key, value) in &mut pairs {
                        if *key == Key::Str("start".into()) {
                            *value = forge::int_json(3);
                        }
                    }
                    let text = k::canonical(&Json::Object(pairs)).unwrap();
                    connection
                        .execute(
                            "UPDATE chunk SET descriptor = ? WHERE identity = ?",
                            [&text, &b.identity],
                        )
                        .unwrap();
                }
                "member" => {
                    connection
                        .execute(
                            "DELETE FROM checkpoint_member WHERE chunk = ? AND checkpoint = ?",
                            [&a.identity, held.checkpoint.as_ref().unwrap()],
                        )
                        .unwrap();
                }
                "epoch" => {
                    connection
                        .execute(
                            "UPDATE chunk SET publisher_epoch = 9 WHERE identity = ?",
                            [&a.identity],
                        )
                        .unwrap();
                }
                "end" => {
                    connection
                        .execute_batch("UPDATE capture_end SET observed = 3")
                        .unwrap();
                }
                _ => {
                    let first = first_checkpoint(&connection, &st.generation);
                    connection
                        .execute(
                            "UPDATE retention SET checkpoint = ? WHERE identity = ?",
                            [&first, held.retention.as_ref().unwrap()],
                        )
                        .unwrap();
                }
            }
            connection
                .execute_batch("PRAGMA foreign_keys = ON")
                .unwrap();
        }
        raises_store(
            verify_store(&st.workspace),
            &format!("STORE_INVARIANT_{category}"),
        );
    }
}

/// tests/test_jobs_capture.py::test_data_admission_keeps_the_control_reserve
#[test]
fn test_data_admission_keeps_the_control_reserve() {
    let built = forge::small();
    let root = forge::scratch("capture-admission").join("small");
    let workspace = forge::create_workspace(&root, w::MIN_BUDGET, w::FORMAT_V2).unwrap();
    let job = forge::text(
        &s::register_job(&workspace, &built.template, &forge::op()).unwrap(),
        "job",
    );
    let publisher = s::claim_publisher(&workspace, &job, &forge::op()).unwrap();
    let binding = forge::bind(
        &built.template,
        &[pietto_plan::_project::project_sql_emission_parameters::PyValue::Int(1.into())],
    );
    let record = forge::text(
        &s::register_binding(&publisher, &binding, &forge::op()).unwrap(),
        "binding",
    );
    let generation = forge::generation(&publisher, &record, &binding);
    let session = forge::capture(&publisher, &generation, &binding);
    session.publish(&staged(&session, 2), &forge::op()).unwrap();
    let room = w::MIN_BUDGET - w::accounted_bytes(&workspace).unwrap() - w::CONTROL_RESERVE;
    raises_store(
        stage_frame(&session, 2, (room / 3 + 1) as usize, None),
        "WORKSPACE_BUDGET",
    );
    assert!(forge::files(&workspace, "staging").is_empty());
    session.owner.borrow_mut().close();
    assert_eq!(
        session.end(&forge::op()).unwrap().observation,
        "COMMITTED_THIS_CALL"
    );
    let p_x = forge::scope(&[("p", str_json("x"))]);
    let held = c::retain_checkpoint(&publisher, &generation, &p_x, &forge::op(), None).unwrap();
    c::release_retention(&publisher, held.retention.as_deref().unwrap(), &forge::op()).unwrap();
    publisher.close().unwrap();
    workspace.close().unwrap();
}

/// tests/test_jobs_capture.py::test_handles_and_sessions_are_process_and_owner_bound
///
/// Python forges `session._pid = -1`; a Rust `Pid` is positive, so the forged pid is another
/// process's (`i32::MAX`, never this test's).
#[test]
fn test_handles_and_sessions_are_process_and_owner_bound() {
    let st = forge::small_store("capture-process");
    let mut session = forge::capture_of(&st);
    assert_eq!(
        session.__repr__(),
        format!("CaptureSession(generation='{}')", st.generation)
    );
    raises_store(session.end(&forge::op()), "CAPTURE_OWNER_OPEN");
    // Early local close is a real owner terminal, not EOF: no schema chunk.
    session.owner.borrow_mut().close();
    assert!(
        session.stage().unwrap().is_none() && session.terminal().as_deref() == Some("EARLY_CLOSE")
    );
    assert!(session.stage().unwrap().is_none());
    let pending = staged(&session, 2);
    let shown = format!("{pending:?}");
    assert!(!shown.contains("digest") && !shown.contains("descriptor"));
    let own = session._pid;
    session._pid = rustix::process::Pid::from_raw(i32::MAX).unwrap();
    raises_store(session.stage(), "CAPTURE_FOREIGN_PROCESS");
    raises_store(
        session.publish(&pending, &forge::op()),
        "CAPTURE_FOREIGN_PROCESS",
    );
    session._pid = own;
    session.end(&forge::op()).unwrap();
    raises_store(session.stage(), "CAPTURE_ENDED");
    raises_store(session.end(&forge::op()), "CAPTURE_ENDED");
    // After the end, an already staged in-extent chunk may still close a hole.
    assert_eq!(
        int(
            &session.publish(&pending, &forge::op()).unwrap(),
            "frontier"
        ),
        2
    );
    s::record_attempt(
        &st.publisher,
        &session.attempt,
        &*session.owner.borrow(),
        &forge::op(),
    )
    .unwrap();
    let layers = snapshot(&st, &st.generation, None);
    assert_eq!(
        (
            forge::layer(&layers, "attempt_terminal"),
            forge::layer(&layers, "source")
        ),
        (str_json("OUTCOME"), str_json("EARLY_CLOSE"))
    );
    assert_eq!(
        forge::layer(&layers, "transaction"),
        str_json("NOT_STARTED")
    );
    assert_eq!(
        forge::layer(&layers, "cancel"),
        Json::Array(vec![
            Json::Bool(false),
            Json::Bool(false),
            Json::Bool(false)
        ])
    );
}
