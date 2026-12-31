//! `tests/test_jobs_store.py` (base `c32efdd`): the S11 job store's identities, publisher
//! fence, layered history, trust inputs and damage refusals. Each test builds its store from
//! source text (`common::built(seed)`, the module's `built` fixture; `common::workspace`, the
//! `workspace` fixture). The commit-fault row needs the crate's `#[cfg(test)]` seam and lives
//! in `_project::forge_tests::test_jobs_store`.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use indexmap::IndexMap;
use pyvalue::json::Value as Json;

use super::common::{
    SENTINEL, a, b, bind, built, closed_owner, int, job_with_generation, mysql_template,
    open_owner, owner_outcome, raises_binding, raises_store_re, scalar, sql, store_category,
    tamper, with, workspace,
};
use super::forge::{self, op, raises_store, verify_store};
use super::jobs::_project::project_job_store as s;
use super::jobs::_project::project_job_workspace as w;
use super::jobs::_project::project_public_jobs as pj;
use pietto_exec::_project::project_execution::compiled_attempt_outcome;
use pietto_exec::_project::project_execution_binding_verification::atoms_eq;
use pietto_exec::_project::project_execution_template::{
    ExecutionBinding, ExecutionTemplate, bind_values, describe_compiled_binding, named_values,
};
use pietto_plan::_project::project_sql_emission_parameters::{DecimalValue, PyValue};
use pietto_project_base::_project::project_compiled_schema::{Value as CompiledValue, content_pin};

/// `dataclasses` equality of two job records (every field compared).
fn same_record(left: &s::JobRecord, right: &s::JobRecord) -> bool {
    format!("{left:?}") == format!("{right:?}")
}

/// `dict(outcome)` of a stored attempt, by key (a dict compares without order).
fn outcome_pairs(attempt: &s::AttemptRecord) -> Vec<(String, Json)> {
    sorted(
        (attempt.outcome.iter().flatten())
            .map(|(k, v)| (k.as_str().expect("UTF-8").to_owned(), v.clone()))
            .collect(),
    )
}

/// Pairs by key.
fn sorted(mut pairs: Vec<(String, Json)>) -> Vec<(String, Json)> {
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    pairs
}

/// The str member `name` of stored pairs.
fn member(pairs: &[(String, Json)], name: &str) -> String {
    match pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v) {
        Some(Json::Str(t)) => t.as_str().expect("UTF-8").to_owned(),
        other => panic!("{name}: {other:?}"),
    }
}

/// `pytest.raises(BindingError, match=...)` around a store call.
#[track_caller]
fn raises_job_binding<T: std::fmt::Debug>(result: w::JobResult<T>, pattern: &str) {
    match result {
        Err(w::JobError::Raised(e)) if e.class == "BindingError" && e.message.contains(pattern) => {
        }
        other => panic!("expected BindingError matching {pattern:?}, got {other:?}"),
    }
}

/// tests/test_jobs_store.py::test_illegal_or_foreign_bindings_do_not_mutate_the_job
#[test]
fn test_illegal_or_foreign_bindings_do_not_mutate_the_job() {
    let ws = workspace("illegal-bindings");
    let template = &built("1").template;
    let other = &built("True").template;
    let g = job_with_generation(&ws, template, &a(), "postgres_rows");
    let before = s::job_record(&ws, &g.job).unwrap();
    let foreign = bind(other, &a(), &a()).unwrap();
    raises_store(
        s::register_binding(&g.publisher, &foreign, &op()),
        "BINDING_ROOT",
    );
    let changed = bind(template, &b(), &b()).unwrap();
    raises_store(
        s::register_generation(
            &g.publisher,
            &g.record,
            &changed,
            "postgres_rows",
            "stable",
            &op(),
        ),
        "BINDING_VECTOR",
    );
    raises_store(
        s::open_attempt(&g.publisher, &g.generation, &changed, &op()),
        "BINDING_VECTOR",
    );
    // Route admissibility stays the S10 owner's own value-free category.
    raises_job_binding(
        s::register_generation(
            &g.publisher,
            &g.record,
            &g.binding,
            "mysql_rows",
            "stable",
            &op(),
        ),
        "COMPILED_DESCRIPTION_ROUTE",
    );
    let wide = with(
        a(),
        "Int",
        pietto_plan::_project::project_sql_emission_parameters::PyValue::Int(pyvalue::PyInt::from(
            1_u64 << 63,
        )),
    );
    raises_binding(bind(template, &wide, &a()).map(drop), "");
    let after = s::job_record(&ws, &g.job).unwrap();
    assert!(same_record(&after, &before));
    assert_eq!(
        verify_store(&ws).unwrap()["operations"],
        before.operations.len() as i64
    );
}

/// Two calls with one operation at one moment both find it unused. The later one to record it gets
/// the job of the other, writes nothing into it and does not claim it, also while the other does.
#[test]
fn a_second_call_with_one_operation_leaves_the_job_to_the_first() {
    let ws = workspace("one-operation");
    let template = &built("1").template;
    let binding = bind(template, &a(), &a()).unwrap();
    let operation = op();
    let register = || {
        let (route, isolation) = ("postgres_rows", "stable");
        pj::register_generation(&ws, template, &binding, route, isolation, &operation, None)
    };
    let (first, job, generation) = register().unwrap();
    assert_eq!(first.observation, "COMMITTED_THIS_CALL");
    assert!(w::valid_identity(&generation, "gen"));
    let publisher = s::claim_publisher(&ws, &job, &op()).unwrap();
    let before = s::job_record(&ws, &job).unwrap();
    for held in [true, false] {
        let (second, same, none) = register().unwrap();
        assert_eq!(second.observation, "PREVIOUSLY_COMMITTED", "{held}");
        assert_eq!((same, none), (job.clone(), String::new()), "{held}");
        assert!(same_record(&s::job_record(&ws, &job).unwrap(), &before));
        publisher.close().unwrap();
    }
    verify_store(&ws).unwrap();
}

/// tests/test_jobs_store.py::test_fresh_trust_inputs_and_separate_compatibility_dimensions
#[test]
fn test_fresh_trust_inputs_and_separate_compatibility_dimensions() {
    let ws = workspace("trust-inputs");
    let seeded = built("1");
    let job = forge::text(
        &s::register_job(&ws, &seeded.template, &op()).unwrap(),
        "job",
    );
    let (pin, producer, compatibility) = seeded.trust();
    let supported = forge::supported();
    let zero = "0".repeat(64);
    let mut other_code = compatibility.to_vec();
    other_code.pop();
    other_code.push(CompiledValue::str(&zero));
    for (p, pr, c) in [
        (zero.as_str(), producer, compatibility),
        (pin, "other", compatibility),
        (pin, producer, &other_code[..]),
    ] {
        raises_store(
            s::load_job(&ws, &job, p, pr, c, supported).map(drop),
            "JOB_TRUST_INPUT",
        );
    }
    // Python patches `supported_compatibility`; here it is the composition root's argument.
    let mut patched = supported.clone();
    patched.pop();
    patched.push(CompiledValue::str(&"f".repeat(64)));
    raises_store(
        s::load_job(&ws, &job, pin, producer, compatibility, &patched).map(drop),
        "JOB_COMPATIBILITY",
    );
    let raw: Vec<u8> = scalar(
        &ws,
        "SELECT bundle FROM job WHERE identity = ?",
        &[job.as_str()],
    );
    let edited = String::from_utf8(raw.clone()).unwrap();
    assert_eq!(edited.matches("id > 1").count(), 1);
    let edited = edited.replace("id > 1", "id > 2").into_bytes();
    let store = |bundle: &[u8], pin: &str| {
        w::write(&ws, |c| {
            c.execute(
                "UPDATE job SET bundle = ?, pin = ? WHERE identity = ?",
                rusqlite::params![bundle, pin, job],
            )?;
            Ok(())
        })
        .unwrap();
    };
    let refused = |pin: &str, word: &str| match s::load_job(
        &ws,
        &job,
        pin,
        producer,
        compatibility,
        supported,
    ) {
        Err(w::JobError::Raised(e)) if e.class == "CompiledError" && e.message == word => {}
        other => panic!("expected CompiledError {word}, got {:?}", other.map(drop)),
    };
    // Rewriting bytes alone: the caller's pin names other bytes.
    store(&edited, pin);
    refused(pin, "bundle_pin_mismatch");
    // Another query under a pin that the caller takes too: its producer is the genuine one's.
    let edited_pin = content_pin(&edited);
    store(&edited, &edited_pin);
    refused(&edited_pin, "bundle_producer_mismatch");
    let cut = &raw[..raw.len() - 1];
    store(cut, &content_pin(cut));
    refused(&content_pin(cut), "bundle_format_mismatch");
    // Rewriting the colocated pin too: the stored copy is not a trust anchor.
    store(&edited, &edited_pin);
    raises_store(
        s::load_job(&ws, &job, pin, producer, compatibility, supported).map(drop),
        "JOB_TRUST_INPUT",
    );
    store(&raw, pin);
    let fresh = s::load_job(&ws, &job, pin, producer, compatibility, supported).unwrap();
    let root = s::_template_root(&fresh).unwrap();
    assert_eq!(s::_bundle(&root).unwrap().pin, pin);
}

/// tests/test_jobs_store.py::test_stale_epoch_is_rejected_at_the_write_boundary
#[test]
fn test_stale_epoch_is_rejected_at_the_write_boundary() {
    let ws = workspace("stale-epoch");
    let template = &built("1").template;
    let g = job_with_generation(&ws, template, &a(), "postgres_rows");
    let old = &g.publisher;
    // A direct same-user edit removes the lock file; this bypasses OS exclusion, but the
    // durable epoch still fences the database write boundary.
    std::fs::remove_file(
        Path::new(&ws.root)
            .join("locks")
            .join(format!("{}.lock", g.job)),
    )
    .unwrap();
    let new = s::claim_publisher(&ws, &g.job, &op()).unwrap();
    assert_eq!(new.epoch, old.epoch + 1);
    let before = s::job_record(&ws, &g.job).unwrap();
    raises_store(
        s::register_binding(old, &g.binding, &op()),
        "PUBLISHER_STALE",
    );
    raises_store(
        s::register_generation(old, &g.record, &g.binding, "postgres_rows", "stable", &op()),
        "PUBLISHER_STALE",
    );
    raises_store(
        s::open_attempt(old, &g.generation, &g.binding, &op()),
        "PUBLISHER_STALE",
    );
    raises_store(s::cancel_job(old, &op()), "PUBLISHER_STALE");
    assert!(same_record(&s::job_record(&ws, &g.job).unwrap(), &before));
    let attempt = s::open_attempt(&new, &g.generation, &g.binding, &op()).unwrap();
    raises_store(
        s::record_not_executed(old, &attempt, &op()),
        "ATTEMPT_PUBLISHER",
    );
    new.revision.fetch_sub(1, Ordering::Relaxed);
    raises_store(
        s::record_not_executed(&new, &attempt, &op()),
        "PUBLISHER_REVISION",
    );
    new.revision.fetch_add(1, Ordering::Relaxed);
    let fd = (new._fd.lock().unwrap().as_ref())
        .expect("held")
        .try_clone()
        .unwrap();
    let forged = Arc::new(s::Publisher::new(
        Arc::clone(&ws),
        g.job.clone(),
        new.epoch,
        w::new_identity("pub"),
        new.revision.load(Ordering::Relaxed),
        fd,
    ));
    let handle = s::AttemptHandle {
        publisher: Arc::clone(&forged),
        identity: attempt.identity.clone(),
        generation: g.generation.clone(),
        ordinal: 1,
        route: "postgres_rows".to_owned(),
        isolation: "stable".to_owned(),
        binding: Arc::clone(&g.binding),
        reason: Default::default(),
    };
    raises_store(
        s::record_not_executed(&forged, &handle, &op()),
        "PUBLISHER_STALE",
    );
    forged.close().unwrap();
    s::record_not_executed(&new, &attempt, &op()).unwrap();
    verify_store(&ws).unwrap();
}

/// tests/test_jobs_store.py::test_handle_lifetime_and_wrong_owner
#[test]
fn test_handle_lifetime_and_wrong_owner() {
    let ws = workspace("handles");
    let template = &built("1").template;
    let g = job_with_generation(&ws, template, &a(), "postgres_rows");
    let o = job_with_generation(&ws, template, &a(), "postgres_rows");
    let attempt = s::open_attempt(&o.publisher, &o.generation, &o.binding, &op()).unwrap();
    raises_store(
        s::record_not_executed(&g.publisher, &attempt, &op()),
        "ATTEMPT_PUBLISHER",
    );
    raises_store(
        s::open_attempt(&g.publisher, &o.generation, &g.binding, &op()),
        "GENERATION_UNKNOWN",
    );
    raises_store(
        s::bind_record(&ws, &o.job, template, &g.record).map(drop),
        "BINDING_UNKNOWN",
    );
    let owner = closed_owner(&g.binding);
    raises_store(
        s::record_attempt(&o.publisher, &attempt, owner.compiled(), &op()),
        "ATTEMPT_OWNER",
    );
    g.publisher.close().unwrap();
    raises_store(s::cancel_job(&g.publisher, &op()), "PUBLISHER_CLOSED");
    // `publisher._pid = -1`: the same closed publisher as another process's handle.
    let p = &g.publisher;
    let foreign = s::Publisher {
        workspace: Arc::clone(&p.workspace),
        job: p.job.clone(),
        epoch: p.epoch,
        instance: p.instance.clone(),
        revision: p.revision.load(Ordering::Relaxed).into(),
        _fd: std::sync::Mutex::new(None),
        _pid: rustix::process::Pid::from_raw(i32::MAX).expect("a pid"),
        _closed: true.into(),
    };
    raises_store(s::cancel_job(&foreign, &op()), "PUBLISHER_FOREIGN_PROCESS");
}

/// tests/test_jobs_store.py::test_operation_identity_replay_conflict_and_query
#[test]
fn test_operation_identity_replay_conflict_and_query() {
    let ws = workspace("operation-identity");
    let template = &built("1").template;
    let operation = op();
    let first = s::register_job(&ws, template, &operation).unwrap();
    let replay = s::register_job(&ws, template, &operation).unwrap();
    assert_eq!(first.observation, "COMMITTED_THIS_CALL");
    assert_eq!(replay.observation, "PREVIOUSLY_COMMITTED");
    assert_eq!(
        (&replay.job, replay.sequence, &replay.result),
        (&first.job, first.sequence, &first.result)
    );
    let queried = s::query_operation(&ws, &operation, None, None)
        .unwrap()
        .expect("queried");
    assert_eq!(queried.observation, "QUERIED");
    assert_eq!((&queried.job, &queried.result), (&first.job, &first.result));
    let other = &built("True").template;
    raises_store(
        s::register_job(&ws, other, &operation),
        "OPERATION_CONFLICT",
    );
    let publisher = s::claim_publisher(&ws, &first.job, &op()).unwrap();
    raises_store(s::cancel_job(&publisher, &operation), "OPERATION_CONFLICT");
    let x = bind(template, &a(), &a()).unwrap();
    let y = bind(template, &b(), &b()).unwrap();
    let binding_operation = op();
    s::register_binding(&publisher, &x, &binding_operation).unwrap();
    raises_store(
        s::register_binding(&publisher, &y, &binding_operation),
        "OPERATION_CONFLICT",
    );
    let claim = op();
    publisher.close().unwrap();
    let again = s::claim_publisher(&ws, &first.job, &claim).unwrap();
    again.close().unwrap();
    raises_store(
        s::claim_publisher(&ws, &first.job, &claim),
        "PUBLISHER_CLAIM_REPLAYED",
    );
    assert!(
        s::query_operation(&ws, &op(), None, None)
            .unwrap()
            .is_none()
    );
    // `None` is type-enforced (`&str`).
    let bad = [
        "op-1".to_owned(),
        format!("job-{}", "0".repeat(32)),
        format!("op-{}", "G".repeat(32)),
    ];
    for bad in &bad {
        raises_store(
            s::query_operation(&ws, bad, None, None),
            "OPERATION_IDENTITY",
        );
    }
    assert_eq!(s::job_record(&ws, &first.job).unwrap().operations.len(), 4);
    verify_store(&ws).unwrap();
}

/// tests/test_jobs_store.py::test_layered_history_keeps_unknown_beside_later_attempts
#[test]
fn test_layered_history_keeps_unknown_beside_later_attempts() {
    let ws = workspace("layered-history");
    let template = &built("1").template;
    let g = job_with_generation(&ws, template, &a(), "postgres_rows");
    let first = &g.publisher;
    let interrupted = s::open_attempt(first, &g.generation, &g.binding, &op()).unwrap();
    raises_store(
        s::open_attempt(first, &g.generation, &g.binding, &op()),
        "ATTEMPT_OPEN",
    );
    first.close().unwrap();
    let second = s::claim_publisher(&ws, &g.job, &op()).unwrap();
    raises_store(
        s::record_not_executed(&second, &interrupted, &op()),
        "ATTEMPT_PUBLISHER",
    );
    s::interrupt_attempt(&second, &interrupted.identity, &op()).unwrap();
    raises_store(
        s::interrupt_attempt(&second, &interrupted.identity, &op()),
        "ATTEMPT_TERMINAL",
    );
    let fresh = s::bind_record(&ws, &g.job, template, &g.record).unwrap();
    let owner_attempt = s::open_attempt(&second, &g.generation, &fresh, &op()).unwrap();
    raises_store(
        s::interrupt_attempt(&second, &owner_attempt.identity, &op()),
        "ATTEMPT_PUBLISHER",
    );
    raises_store(
        s::record_attempt(
            &second,
            &owner_attempt,
            closed_owner(&g.binding).compiled(),
            &op(),
        ),
        "ATTEMPT_OWNER",
    );
    let owner = owner_outcome(
        &fresh,
        "postgres_rows",
        &format!("{SENTINEL}-password"),
        true,
    );
    let recorded = s::record_attempt(&second, &owner_attempt, owner.compiled(), &op()).unwrap();
    assert_eq!(forge::text(&recorded, "kind"), "OUTCOME");
    raises_store(
        s::interrupt_attempt(&second, &owner_attempt.identity, &op()),
        "ATTEMPT_TERMINAL",
    );
    let history = s::job_record(&ws, &g.job).unwrap();
    let layers: Vec<_> = (history.attempts.iter())
        .map(|a| {
            (
                a.ordinal,
                a.publisher_epoch,
                a.terminal.as_deref(),
                a.terminal_epoch,
            )
        })
        .collect();
    assert_eq!(
        layers,
        [
            (1, 1, Some("INTERRUPTED"), Some(2)),
            (2, 2, Some("OUTCOME"), Some(2))
        ]
    );
    let old = outcome_pairs(&history.attempts[0]);
    let expected = sorted(
        (s::INTERRUPTED.iter())
            .map(|(k, v)| ((*k).to_owned(), forge::str_json(v)))
            .collect(),
    );
    assert_eq!(old, expected);
    let new = outcome_pairs(&history.attempts[1]);
    assert_eq!(
        ["source", "transaction", "cleanup", "local_durable_result"].map(|k| member(&new, k)),
        ["FAILED", "NOT_STARTED", "CLOSED", "NOT_IMPLEMENTED"]
    );
    assert_eq!(
        member(&new, "remote_source_use_end"),
        "REMOTE_QUIESCENCE_UNCONFIRMED"
    );
    assert_eq!(member(&new, "binding_reference"), fresh.instance_reference);
    assert_eq!(verify_store(&ws).unwrap()["terminals"], 2);
}

/// `json.loads(json.dumps(asdict(compiled_attempt_outcome(owner))))`, in field order.
fn asdict_outcome(
    owner: &dyn pietto_exec::_project::project_execution::CompiledOwner,
) -> Vec<(String, Json)> {
    let o = compiled_attempt_outcome(owner).unwrap();
    let t = |v: &str| forge::str_json(v);
    let texts = |items: &[String]| Json::Array(items.iter().map(|i| t(i)).collect());
    let pairs = [
        ("binding_reference", t(&o.binding_reference)),
        ("route", t(&o.route)),
        ("structure", t(&o.structure)),
        ("deployment_acceptance", t(&o.deployment_acceptance)),
        ("source_qualification", t(&o.source_qualification)),
        ("transaction_opened", Json::Bool(o.transaction_opened)),
        ("guard_states", texts(&o.guard_states)),
        ("source", t(&o.source)),
        ("transaction", t(&o.transaction)),
        ("delivery", t(&o.delivery)),
        (
            "cancel",
            Json::Array(vec![
                Json::Bool(o.cancel.0),
                Json::Bool(o.cancel.1),
                Json::Bool(o.cancel.2),
            ]),
        ),
        ("cleanup", t(&o.cleanup)),
        ("remote_source_use_end", t(&o.remote_source_use_end)),
        ("premise_compliance", t(&o.premise_compliance)),
        (
            "native_definition_lifetime_exclusion",
            t(&o.native_definition_lifetime_exclusion),
        ),
        ("local_durable_result", t(&o.local_durable_result)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    sorted(pairs)
}

/// tests/test_jobs_store.py::test_every_route_owner_records_its_exact_closed_layers
///
/// Python forges `owner._closed = False` on a closed owner; the Rust owner's state is private
/// to pietto-exec, so the open owner is the real one before its `close()`.
#[test]
fn test_every_route_owner_records_its_exact_closed_layers() {
    for route in ["postgres_rows", "postgres_adbc", "mysql_rows"] {
        let template = if route == "mysql_rows" {
            mysql_template()
        } else {
            Arc::clone(&built("1").template)
        };
        let ws = workspace(&format!("route-{route}"));
        let g = job_with_generation(&ws, &template, &a(), route);
        let attempt = s::open_attempt(&g.publisher, &g.generation, &g.binding, &op()).unwrap();
        let mut owner = open_owner(&g.binding, route, "pw");
        raises_store(
            s::record_attempt(&g.publisher, &attempt, owner.compiled(), &op()),
            "ATTEMPT_OWNER_OPEN",
        );
        owner.close();
        s::record_attempt(&g.publisher, &attempt, owner.compiled(), &op()).unwrap();
        let record = s::job_record(&ws, &g.job).unwrap();
        let [stored] = record.attempts.as_slice() else {
            panic!("one attempt")
        };
        assert_eq!(
            outcome_pairs(stored),
            asdict_outcome(owner.compiled()),
            "{route}"
        );
        verify_store(&ws).unwrap();
        ws.close().unwrap();
    }
}

/// tests/test_jobs_store.py::test_cancellation_forbids_new_work_but_not_truthful_terminals
#[test]
fn test_cancellation_forbids_new_work_but_not_truthful_terminals() {
    let ws = workspace("cancellation");
    let template = &built("1").template;
    let g = job_with_generation(&ws, template, &a(), "postgres_rows");
    let p = &g.publisher;
    let attempt = s::open_attempt(p, &g.generation, &g.binding, &op()).unwrap();
    let cancelled = s::cancel_job(p, &op()).unwrap();
    let keys: Vec<_> = (cancelled.result.iter())
        .map(|(k, _)| k.as_str().expect("UTF-8"))
        .collect();
    assert_eq!(keys.len(), 2);
    assert!(keys.contains(&"revision") && keys.contains(&"state"));
    assert_eq!(forge::text(&cancelled, "state"), "CANCELLED");
    raises_store(s::register_binding(p, &g.binding, &op()), "JOB_STATE");
    raises_store(
        s::register_generation(p, &g.record, &g.binding, "postgres_rows", "stable", &op()),
        "JOB_STATE",
    );
    raises_store(
        s::open_attempt(p, &g.generation, &g.binding, &op()),
        "JOB_STATE",
    );
    raises_store(s::cancel_job(p, &op()), "JOB_STATE");
    s::record_attempt(p, &attempt, closed_owner(&g.binding).compiled(), &op()).unwrap();
    p.close().unwrap();
    let later = s::claim_publisher(&ws, &g.job, &op()).unwrap();
    raises_store(
        s::open_attempt(&later, &g.generation, &g.binding, &op()),
        "JOB_STATE",
    );
    let state = s::job_record(&ws, &g.job).unwrap();
    assert_eq!(
        (state.state.as_str(), state.publisher_epoch),
        ("CANCELLED", 2)
    );
    verify_store(&ws).unwrap();
}

/// `build_history(workspace, template)`: `(job, other, record, generation, attempt)`.
fn build_history(ws: &Arc<w::Workspace>) -> [String; 5] {
    let template = &built("1").template;
    let g = job_with_generation(ws, template, &a(), "postgres_rows");
    let attempt = s::open_attempt(&g.publisher, &g.generation, &g.binding, &op()).unwrap();
    s::record_attempt(
        &g.publisher,
        &attempt,
        closed_owner(&g.binding).compiled(),
        &op(),
    )
    .unwrap();
    let other = forge::text(&s::register_job(ws, template, &op()).unwrap(), "job");
    g.publisher.close().unwrap();
    [
        g.job,
        other,
        g.record,
        g.generation,
        attempt.identity.clone(),
    ]
}

/// A workspace with `build_history`, closed: its root, identity and history.
fn closed_history(tag: &str) -> (std::path::PathBuf, String, [String; 5]) {
    let ws = workspace(tag);
    let history = build_history(&ws);
    let (root, identity) = (std::path::PathBuf::from(&ws.root), ws.identity.clone());
    ws.close().unwrap();
    (root, identity, history)
}

/// tests/test_jobs_store.py::test_independent_checker_rejects_damage
#[test]
fn test_independent_checker_rejects_damage() {
    let cases = [
        ("epoch_without_claim", "JOB_STATE"),
        ("revision", "JOB_STATE"),
        ("state", "JOB_STATE|INTEGRITY"),
        ("generation_job", "INTEGRITY"),
        ("attempt_epoch", "ATTEMPT_HISTORY"),
        ("terminal_only", "TERMINAL_HISTORY"),
        ("missing_history", "OPERATION_SEQUENCE"),
        ("pin", "JOB_BUNDLE"),
        ("vector_reencoded_tag", "BINDING_VECTOR|BINDING_HISTORY"),
        (
            "description_swapped_slots",
            "GENERATION_DESCRIPTION|GENERATION_HISTORY",
        ),
        ("duplicate_terminal_kind", "TERMINAL_HISTORY"),
    ];
    for (damage, category) in cases {
        let (root, identity, [job, other, record, generation, attempt]) =
            closed_history(&format!("damage-{damage}"));
        let zero = "0".repeat(64);
        let (statement, parameters): (&str, Vec<&str>) = match damage {
            "epoch_without_claim" => (
                "UPDATE job SET publisher_epoch = publisher_epoch + 1 WHERE identity = ?",
                vec![job.as_str()],
            ),
            "revision" => (
                "UPDATE job SET revision = revision + 1 WHERE identity = ?",
                vec![job.as_str()],
            ),
            "state" => (
                "UPDATE job SET state = 'PAUSED' WHERE identity = ?",
                vec![job.as_str()],
            ),
            "generation_job" => (
                "UPDATE generation SET job = ? WHERE identity = ?",
                vec![other.as_str(), generation.as_str()],
            ),
            "attempt_epoch" => (
                "UPDATE attempt SET publisher_epoch = 2 WHERE identity = ?",
                vec![attempt.as_str()],
            ),
            "terminal_only" => (
                "UPDATE attempt_terminal SET outcome = replace(outcome, '\"transaction\":\"NOT_STARTED\"', '\"transaction\":\"COMMIT_ACK\"') WHERE attempt = ?",
                vec![attempt.as_str()],
            ),
            "missing_history" => ("DELETE FROM operation WHERE sequence = 3", vec![]),
            "pin" => (
                "UPDATE job SET pin = ? WHERE identity = ?",
                vec![zero.as_str(), job.as_str()],
            ),
            "vector_reencoded_tag" => (
                "UPDATE binding SET vector = replace(vector, '[\"Int\",\"5\"]', '[\"Bool\",true]') WHERE identity = ?",
                vec![record.as_str()],
            ),
            "description_swapped_slots" => (
                "UPDATE generation SET description = replace(description, '\"Int\"', '\"Text\"') WHERE identity = ?",
                vec![generation.as_str()],
            ),
            "duplicate_terminal_kind" => (
                "UPDATE attempt_terminal SET kind = 'INTERRUPTED' WHERE attempt = ?",
                vec![attempt.as_str()],
            ),
            other => panic!("{other}"),
        };
        tamper(
            &root,
            &[(statement, parameters.into_iter().map(sql).collect())],
        );
        let reopened = match forge::open_workspace(root.to_str().unwrap(), &identity) {
            Err(error) => {
                assert_eq!(error.category(), Some("WORKSPACE_SCHEMA"), "{damage}");
                continue;
            }
            Ok(reopened) => reopened,
        };
        raises_store_re(
            verify_store(&reopened),
            &format!("STORE_INVARIANT_({category})"),
        );
        reopened.close().unwrap();
    }
}

/// tests/test_jobs_store.py::test_damaged_stored_vector_is_a_typed_refusal
#[test]
fn test_damaged_stored_vector_is_a_typed_refusal() {
    let (root, identity, [job, _, record, _, _]) = closed_history("damaged-vector");
    let template = &built("1").template;
    for damaged in [r#"[["Int","05"],["Int","5"]]"#, "not-json", r#"[["Int"]]"#] {
        tamper(
            &root,
            &[(
                "UPDATE binding SET vector = ? WHERE identity = ?",
                vec![sql(damaged), sql(&record)],
            )],
        );
        let reopened = forge::open_workspace(root.to_str().unwrap(), &identity).unwrap();
        raises_store(
            s::bind_record(&reopened, &job, template, &record).map(drop),
            "BINDING_VECTOR",
        );
        reopened.close().unwrap();
    }
}

/// tests/test_jobs_store.py::test_record_and_size_bounds_fail_closed
///
/// Python lowers `LIMITS["job"]`, `MAX_ATTEMPT_ORDINAL`, `MAX_VECTOR_BYTES` and
/// `CONTROL_RESERVE`; here each bound is reached with real values (L5 Q2 (a)), one workspace
/// per bound, and each refusal leaves the job unchanged.
#[test]
fn test_record_and_size_bounds_fail_closed() {
    let seeded = built("1");
    let template = &seeded.template;
    // LIMITS["job"]: the next job past the limit is refused.
    let ws = workspace("bound-jobs");
    for _ in 0..s::limit_of("job") {
        s::register_job(&ws, template, &op()).unwrap();
    }
    raises_store(s::register_job(&ws, template, &op()), "STORE_LIMIT");
    ws.close().unwrap();
    // MAX_ATTEMPT_ORDINAL: one generation's attempts.
    let ws = workspace("bound-attempts");
    let g = job_with_generation(&ws, template, &a(), "postgres_rows");
    for _ in 0..s::MAX_ATTEMPT_ORDINAL {
        let attempt = s::open_attempt(&g.publisher, &g.generation, &g.binding, &op()).unwrap();
        s::record_not_executed(&g.publisher, &attempt, &op()).unwrap();
    }
    let before = s::job_record(&ws, &g.job).unwrap();
    raises_store(
        s::open_attempt(&g.publisher, &g.generation, &g.binding, &op()),
        "GENERATION_ATTEMPT_LIMIT",
    );
    // MAX_VECTOR_BYTES: a Text value whose stored vector passes the bound.
    let text = &built("\"seed\"").template;
    let big = with(
        a(),
        "Text",
        super::common::text(&"x".repeat(s::MAX_VECTOR_BYTES as usize)),
    );
    let job = forge::text(&s::register_job(&ws, text, &op()).unwrap(), "job");
    let publisher = s::claim_publisher(&ws, &job, &op()).unwrap();
    let binding = bind(text, &big, &big).unwrap();
    raises_store(
        s::register_binding(&publisher, &binding, &op()),
        "BINDING_VECTOR_SIZE",
    );
    publisher.close().unwrap();
    assert!(same_record(&s::job_record(&ws, &g.job).unwrap(), &before));
    ws.close().unwrap();
    // CONTROL_RESERVE: a data write that would leave less than the reserve is refused.
    let root = forge::scratch("bound-budget").join("workspace");
    let ws = forge::create_workspace(&root, w::MIN_BUDGET, w::FORMAT_V2).unwrap();
    let g = job_with_generation(&ws, template, &a(), "postgres_rows");
    let before = s::job_record(&ws, &g.job).unwrap();
    let jobs = |ws: &w::Workspace| -> i64 { scalar(ws, "SELECT count(*) FROM job", &[]) };
    let refused = loop {
        let count = jobs(&ws);
        match s::register_job(&ws, template, &op()) {
            Ok(_) => assert!(count < s::limit_of("job"), "the budget never refused"),
            Err(error) => break (count, store_category::<()>(Err(error))),
        }
    };
    assert_eq!(refused.1, "WORKSPACE_BUDGET");
    assert_eq!(jobs(&ws), refused.0);
    assert!(same_record(&s::job_record(&ws, &g.job).unwrap(), &before));
}

const TYPED_VECTOR: &str = concat!(
    r#"{"format":"pietto.binding-vector.v2","parameters":[["Date","2024-02-29"],"#,
    r#"["Timestamp","2024-01-02 03:04:05.000600"],"#,
    r#"["UUID","12345678-1234-5678-1234-567812345678"],["Decimal","-12.5"]],"#,
    r#""slots":[]}"#
);

/// `parameterized_generation(workspace, template, parameters, job)` (a new job when None): its
/// job, binding, binding record and generation (the publisher closed).
fn parameterized_generation(
    ws: &Arc<w::Workspace>,
    template: &Arc<ExecutionTemplate>,
    parameters: &IndexMap<String, PyValue>,
    job: Option<&str>,
) -> (String, Arc<ExecutionBinding>, String, String) {
    let job = job.map_or_else(
        || forge::text(&s::register_job(ws, template, &op()).unwrap(), "job"),
        str::to_owned,
    );
    let publisher = s::claim_publisher(ws, &job, &op()).unwrap();
    let named = named_values(template, Some(parameters)).expect("named_values");
    let binding = bind_values(template, &[], Some(&named)).expect("bind_values");
    let record = forge::text(
        &s::register_binding(&publisher, &binding, &op()).unwrap(),
        "binding",
    );
    let generation = forge::generation(&publisher, &record, &binding);
    publisher.close().unwrap();
    (job, binding, record, generation)
}

/// Each damaged vector written over the stored one (a fresh workspace per case): the
/// rebinding and the independent checker both refuse it.
fn refuses_damaged_vectors(
    tag: &str,
    source: &str,
    parameters: &IndexMap<String, PyValue>,
    damaged: &[(&str, String)],
) {
    let template = forge::compiled_template(source).template;
    for (id, vector) in damaged {
        let ws = workspace(&format!("{tag}-{id}"));
        let (root, identity) = (std::path::PathBuf::from(&ws.root), ws.identity.clone());
        let (job, _, record, _) = parameterized_generation(&ws, &template, parameters, None);
        ws.close().unwrap();
        tamper(
            &root,
            &[(
                "UPDATE binding SET vector = ? WHERE identity = ?",
                vec![sql(vector), sql(&record)],
            )],
        );
        let reopened = forge::open_workspace(root.to_str().unwrap(), &identity).unwrap();
        raises_store_re(
            s::bind_record(&reopened, &job, &template, &record).map(drop),
            "^BINDING_VECTOR$",
        );
        raises_store_re(
            verify_store(&reopened),
            "STORE_INVARIANT_(BINDING_VECTOR|BINDING_HISTORY)",
        );
        reopened.close().unwrap();
    }
}

/// tests/test_jobs_store.py::test_a_damaged_parameter_vector_is_a_typed_refusal
///
/// The tamper leaves the recording request as it was, so the checker refuses at the binding
/// history (Python's pattern admits it) before the header (parameter) part of the checker.
#[test]
fn test_a_damaged_parameter_vector_is_a_typed_refusal() {
    let v2 = |parameters: &str| {
        format!(r#"{{"format":"pietto.binding-vector.v2","parameters":{parameters},"slots":[]}}"#)
    };
    let damaged = [
        // The v1 list shape for a job whose bundle declares parameters.
        ("v1_shape", "[]".to_owned()),
        (
            "bool_as_int",
            v2(r#"[["Int","1"],["Float","0x0.0p+0"],["Text",null],["Int","1"]]"#),
        ),
        (
            "null_not_null",
            v2(r#"[["Int",null],["Float","-0x0.0p+0"],["Text",null],["Bool",true]]"#),
        ),
        (
            "null_other_tag",
            v2(r#"[["Int","1"],["Float","-0x0.0p+0"],["Bool",null],["Bool",true]]"#),
        ),
        (
            "short",
            v2(r#"[["Int","1"],["Float","-0x0.0p+0"],["Text",null]]"#),
        ),
        (
            "v3",
            v2(r#"[["Int","1"],["Float","-0x0.0p+0"],["Text",null],["Bool",true]]"#)
                .replace("v2", "v3"),
        ),
    ];
    refuses_damaged_vectors(
        "damaged-parameters",
        forge::PARAMETER_SOURCE,
        &forge::saved_parameters(),
        &damaged,
    );
}

/// tests/test_jobs_store.py::test_a_damaged_typed_parameter_vector_is_a_typed_refusal
///
/// As above: the checker refuses at the binding history (Python's pattern admits it).
#[test]
fn test_a_damaged_typed_parameter_vector_is_a_typed_refusal() {
    let cases = [
        (
            "decimal_trailing_zero",
            r#"["Decimal","-12.5"]"#,
            r#"["Decimal","-12.50"]"#,
        ),
        (
            "decimal_beyond_scale",
            r#"["Decimal","-12.5"]"#,
            r#"["Decimal","-12.555"]"#,
        ),
        (
            "decimal_exponent",
            r#"["Decimal","-12.5"]"#,
            r#"["Decimal","-1.25E+1"]"#,
        ),
        (
            "unhashable_tag",
            r#"["Decimal","-12.5"]"#,
            r#"[["Decimal"],"-12.5"]"#,
        ),
        (
            "date_not_a_day",
            r#"["Date","2024-02-29"]"#,
            r#"["Date","2023-02-29"]"#,
        ),
        (
            "date_before_the_civil_interval",
            r#"["Date","2024-02-29"]"#,
            r#"["Date","0999-02-28"]"#,
        ),
        (
            "date_as_timestamp",
            r#"["Date","2024-02-29"]"#,
            r#"["Timestamp","2024-02-29 00:00:00.000000"]"#,
        ),
        (
            "timestamp_t_separator",
            r#"["Timestamp","2024-01-02 03:04:05.000600"]"#,
            r#"["Timestamp","2024-01-02T03:04:05.000600"]"#,
        ),
        (
            "uuid_without_hyphens",
            r#"["UUID","12345678-1234-5678-1234-567812345678"]"#,
            r#"["UUID","12345678123456781234567812345678"]"#,
        ),
    ];
    let damaged: Vec<(&str, String)> = (cases.iter())
        .map(|(id, old, new)| {
            let damaged = TYPED_VECTOR.replace(old, new);
            assert_ne!(damaged, TYPED_VECTOR, "{id}");
            (*id, damaged)
        })
        .collect();
    refuses_damaged_vectors(
        "damaged-typed",
        forge::TYPED_PARAMETER_SOURCE,
        &forge::typed_parameters(),
        &damaged,
    );
}

/// tests/test_jobs_store.py::test_a_binding_with_parameters_stores_typed_values_and_their_description
#[test]
fn test_a_binding_with_parameters_stores_typed_values_and_their_description() {
    let template = forge::compiled_template(forge::PARAMETER_SOURCE).template;
    let ws = workspace("parameters-described");
    let saved = forge::saved_parameters();
    let (job, binding, record, generation) = parameterized_generation(&ws, &template, &saved, None);
    let vector: String = scalar(
        &ws,
        "SELECT vector FROM binding WHERE identity = ?",
        &[record.as_str()],
    );
    assert_eq!(
        vector,
        concat!(
            r#"{"format":"pietto.binding-vector.v2","parameters":[["Int","1"],"#,
            r#"["Float","-0x0.0p+0"],["Text",null],["Bool",true]],"slots":[]}"#
        )
    );
    let description = describe_compiled_binding(&binding, "postgres_rows").expect("describe");
    let str_ = |t: &str| CompiledValue::Str(t.to_owned());
    assert_eq!(
        description.interfaces.last(),
        Some(&CompiledValue::Tuple(vec![
            str_("parameter"),
            CompiledValue::Int(1)
        ]))
    );
    let found: Vec<Vec<CompiledValue>> = (description.parameters.iter())
        .map(|p| match p {
            CompiledValue::Tuple(p) => p[1..5].to_vec(),
            other => panic!("{other:?}"),
        })
        .collect();
    let expected: Vec<Vec<CompiledValue>> = [
        ("low", "Int", false, 0),
        ("scale", "Float", true, 1),
        ("note", "Text", true, 2),
        ("flag", "Bool", true, 3),
    ]
    .iter()
    .map(|&(label, tag, nullable, ordinal)| {
        let read = [CompiledValue::Int(ordinal), CompiledValue::Int(ordinal + 1)];
        vec![
            str_(label),
            str_(tag),
            CompiledValue::Bool(nullable),
            CompiledValue::Tuple(vec![CompiledValue::Tuple(read.to_vec())]),
        ]
    })
    .collect();
    assert_eq!(found, expected);
    let stored: String = scalar(
        &ws,
        "SELECT description FROM generation WHERE identity = ?",
        &[&generation],
    );
    let stored = pyvalue::json_read::loads(&stored.as_str().into(), &mut Default::default())
        .expect("json.loads");
    let Json::Array(pairs) = stored else {
        panic!("{stored:?}")
    };
    assert!(
        matches!(pairs.last(), Some(Json::Array(pair)) if pair[0] == Json::Str("parameters".into()))
    );
    let rebound = s::bind_record(&ws, &job, &template, &record).unwrap();
    let values: Vec<PyValue> = saved.values().cloned().collect();
    assert!(atoms_eq(&rebound.parameters, &values));
    // A new binding of the same job may use new values; each keeps its own.
    let mut changed = saved.clone();
    changed.insert("scale".to_owned(), PyValue::Float(0.0));
    changed.insert("note".to_owned(), super::common::text("x"));
    let (_, _, other_record, _) = parameterized_generation(&ws, &template, &changed, Some(&job));
    let other = s::bind_record(&ws, &job, &template, &other_record).unwrap();
    assert!(atoms_eq(
        &other.parameters,
        &[
            int(1),
            PyValue::Float(0.0),
            super::common::text("x"),
            PyValue::Bool(true)
        ]
    ));
    raises_store_re(
        s::restated(&template, &rebound, &[], Some(&changed)),
        "^BINDING_VECTOR$",
    );
    s::restated(&template, &rebound, &[], Some(&saved)).unwrap();
    verify_store(&ws).unwrap();
}

/// A saved job keeps the number of a Decimal slot: the same number, written with more digits,
/// restates it, and another number does not.
#[test]
fn test_a_saved_binding_holds_the_number_of_its_decimal_slot() {
    let decimal = |text: &str| match pyvalue::decimal::DecimalValue::parse(&text.into()) {
        Ok(pyvalue::decimal::DecimalValue::Finite(number)) => {
            PyValue::Decimal(DecimalValue::Finite(number))
        }
        other => panic!("{text}: {other:?}"),
    };
    let source = forge::SMALL_SOURCE.replace("id > 1", "id > 1.50");
    let template = forge::compiled_template(&source).template;
    let ws = workspace("decimal-slot");
    let choice = vec![("Decimal", decimal("2.5"))];
    let made = job_with_generation(&ws, &template, &choice, "postgres_rows");
    verify_store(&ws).unwrap();
    let saved = s::bind_record(&ws, &made.job, &template, &made.record).unwrap();
    for same in ["2.5", "2.500"] {
        s::restated(&template, &saved, &[decimal(same)], None).unwrap();
    }
    for other in [decimal("2.51"), int(2)] {
        raises_store_re(
            s::restated(&template, &saved, &[other], None),
            // `saved_binding_mismatch` in Python.
            "^BINDING_VECTOR$",
        );
    }
}

/// `json.dumps(text)[1:-1]` of an ASCII text: the text as a JSON string body.
fn json_body(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// tests/test_jobs_store.py::test_a_consistent_rewrite_of_a_parameterized_binding_is_refused
#[test]
fn test_a_consistent_rewrite_of_a_parameterized_binding_is_refused() {
    let full = r#"[["output",1],["meaning",1],["guard",1],["occurrence",1],["parameter",1]]"#;
    let interfaces = format!(r#"["interfaces",{full}]"#);
    let cases = [
        // A NUL is a valid scalar but no PostgreSQL Text value.
        (
            "postgres_text_nul",
            "binding",
            "vector",
            r#"["Text",null]"#.to_owned(),
            r#"["Text","\u0000"]"#.to_owned(),
            "BINDING_VECTOR",
        ),
        (
            "interfaces_cut",
            "generation",
            "description",
            interfaces.clone(),
            r#"["interfaces",[["parameter",1]]]"#.to_owned(),
            "GENERATION_DESCRIPTION",
        ),
        (
            "member_twice",
            "generation",
            "description",
            interfaces.clone(),
            format!("{interfaces},{interfaces}"),
            "GENERATION_DESCRIPTION",
        ),
    ];
    let template = forge::compiled_template(forge::PARAMETER_SOURCE).template;
    for (id, table, column, old, new, category) in cases {
        let ws = workspace(&format!("consistent-rewrite-{id}"));
        let (root, identity) = (std::path::PathBuf::from(&ws.root), ws.identity.clone());
        let (job, _, record, generation) =
            parameterized_generation(&ws, &template, &forge::saved_parameters(), None);
        let entity = if table == "binding" {
            &record
        } else {
            &generation
        };
        let stored: String = scalar(
            &ws,
            &format!("SELECT {column} FROM {table} WHERE identity = ?"),
            &[entity.as_str()],
        );
        assert_eq!(stored.matches(old.as_str()).count(), 1, "{id}");
        ws.close().unwrap();
        tamper(
            &root,
            &[
                (
                    &format!("UPDATE {table} SET {column} = ? WHERE identity = ?"),
                    vec![sql(&stored.replace(&old, &new)), sql(entity)],
                ),
                (
                    "UPDATE operation SET request = replace(request, ?, ?)",
                    vec![sql(&json_body(&old)), sql(&json_body(&new))],
                ),
            ],
        );
        let reopened = forge::open_workspace(root.to_str().unwrap(), &identity).unwrap();
        raises_store_re(
            verify_store(&reopened),
            &format!("^STORE_INVARIANT_{category}$"),
        );
        if table == "binding" {
            raises_store_re(
                s::bind_record(&reopened, &job, &template, &record).map(drop),
                "^BINDING_VECTOR$",
            );
        }
        reopened.close().unwrap();
    }
}
