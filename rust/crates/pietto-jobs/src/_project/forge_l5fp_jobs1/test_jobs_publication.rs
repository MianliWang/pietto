//! `tests/test_jobs_publication.py` (base `c32efdd`): S16 complete publication on v6. Ordinary
//! captures are real checked Arrow chunks of the lane's `Synthetic` owner, whose terminal
//! fields `close_owner` sets (SYNTHETIC_CLOSED_OWNER); publication's member check is the real
//! `_verify` (Python installs ARROW_FREE_MEMBER_CHECK).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_project_base::_project::project_compiled_schema::MAX_DEPTH;
use pyvalue::json::Value as Json;

use super::forge::{self, raises_store, verify_store};
use super::owner::{Close, Synthetic};
use super::r2;
use super::test_jobs_delivery::{deliver, effects, registered, sink};
use super::{
    Accept, another, dyn_owner, i, owner, raw_edit, rows, s13_accept, small_store, t, takeover,
};
use crate::_project::project_job_capture::{self as c, CaptureSession};
use crate::_project::project_job_publication as p;
use crate::_project::project_job_replay as r;
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace::{self as w, JobError, JobResult};

/// The `setup` fixture: a v6 store of the small template.
fn setup(tag: &str) -> forge::Store {
    small_store(tag, w::FORMAT_V6)
}

/// `released(x, retention)`.
fn released(workspace: &w::Workspace, retention: &str) -> bool {
    !rows(
        workspace,
        "SELECT 1 FROM retention_release WHERE retention = ?",
        &[&retention],
    )
    .is_empty()
}

/// `preparations(x)`: every preparation retention of the job (released or not).
fn preparations(workspace: &w::Workspace) -> Vec<String> {
    (rows(workspace, "SELECT identity, scope FROM retention", &[]).into_iter())
        .filter_map(|row| match (&row[0], &row[1]) {
            (rusqlite::types::Value::Text(identity), rusqlite::types::Value::Text(scope))
                if scope.contains("\"purpose\":\"publication-preparation\"") =>
            {
                Some(identity.clone())
            }
            _ => None,
        })
        .collect()
}

/// An ordinary capture and its typed owner (`probe.ordinary`).
pub(super) struct Ordinary {
    pub(super) session: CaptureSession,
    pub(super) owner: Rc<RefCell<Synthetic>>,
}

impl Ordinary {
    pub(super) fn attempt(&self) -> &str {
        &self.session.attempt.identity
    }

    /// `probe.close_owner(session.owner, rows, **close)`.
    pub(super) fn close_owner(&self, rows: i64, close: Close) {
        self.owner.borrow_mut().close_owner(rows, close);
    }

    /// `session.end(...)` and `s.record_attempt(...)` after `close_owner`.
    pub(super) fn end_and_record(&self, publisher: &Arc<s::Publisher>) {
        self.session.end(&forge::op()).expect("end");
        let owner = self.owner.borrow();
        s::record_attempt(publisher, &self.session.attempt, &*owner, &forge::op())
            .expect("record_attempt");
    }

    /// Stage the source's `sizes` chunks (an empty source: its schema member), publish them
    /// in `order` and, with `end`, close the owner over the observed rows, end the capture and
    /// record the attempt outcome.
    pub(super) fn drive(
        self,
        publisher: &Arc<s::Publisher>,
        sizes: &[i64],
        order: Option<&[usize]>,
        end: Option<Close>,
    ) -> Self {
        let session = &self.session;
        let staged: Vec<_> = if sizes.is_empty() {
            // The empty result's schema member, at the owner's EOF.
            vec![session.stage().expect("stage").expect("schema member")]
        } else {
            (sizes.iter())
                .map(|_| session.stage().expect("stage").expect("a chunk"))
                .collect()
        };
        let order: Vec<usize> =
            order.map_or_else(|| (0..staged.len()).collect(), <[usize]>::to_vec);
        for index in order {
            session
                .publish(&staged[index], &forge::op())
                .expect("publish");
        }
        if let Some(close) = end {
            self.close_owner(session._observed.get(), close);
            self.end_and_record(publisher);
        }
        self
    }
}

/// `s12.capture(workspace, publisher, generation, binding)` over a typed owner whose source
/// yields `sizes`: a new attempt and its capture session.
pub(super) fn begin(
    publisher: &Arc<s::Publisher>,
    generation: &str,
    binding: &Arc<pietto_exec::_project::project_execution_template::ExecutionBinding>,
    sizes: &[i64],
) -> Ordinary {
    try_begin(publisher, generation, binding, sizes).expect("begin")
}

/// `begin`, which the store may refuse.
pub(super) fn try_begin(
    publisher: &Arc<s::Publisher>,
    generation: &str,
    binding: &Arc<pietto_exec::_project::project_execution_template::ExecutionBinding>,
    sizes: &[i64],
) -> JobResult<Ordinary> {
    let attempt = s::open_attempt(publisher, generation, binding, &forge::op())?;
    let typed = owner(binding, sizes);
    let session = c::begin_capture(
        publisher,
        &Arc::new(attempt),
        &dyn_owner(&typed),
        &forge::op(),
    )?;
    Ok(Ordinary {
        session,
        owner: typed,
    })
}

/// `probe.ordinary(publisher, generation, binding, sizes, order=order, end=end, **close)`:
/// with `end`, the owner is closed over the observed rows, the capture end and the attempt
/// outcome (with its v6 closing observation) recorded.
fn ordinary(
    publisher: &Arc<s::Publisher>,
    generation: &str,
    binding: &Arc<pietto_exec::_project::project_execution_template::ExecutionBinding>,
    sizes: &[i64],
    order: Option<&[usize]>,
    end: Option<Close>,
) -> Ordinary {
    begin(publisher, generation, binding, sizes).drive(publisher, sizes, order, end)
}

/// `probe.ordinary` with its default end.
fn ended(st: &forge::Store, generation: &str, sizes: &[i64]) -> Ordinary {
    ordinary(
        &st.publisher,
        generation,
        &st.binding,
        sizes,
        None,
        Some(Close::default()),
    )
}

/// `probe.accept`'s keyword overrides (`None`: the probe's own argument).
#[derive(Default)]
struct PubAccept {
    checkpoint: Option<&'static str>,
    closing: Option<&'static str>,
    purpose: Option<&'static str>,
    route: Option<&'static str>,
    isolation: Option<&'static str>,
    values: Option<Vec<PyValue>>,
    expected_pin: Option<String>,
    seconds: Option<i64>,
    parameters: Option<indexmap::IndexMap<String, PyValue>>,
    /// `built`: the trusted build (the small template's when `None`).
    trust: Option<&'static forge::Trust>,
}

/// `probe.accept(workspace, job, generation, built, closing, **overrides)`.
fn accept_with(
    workspace: &w::Workspace,
    job: &str,
    generation: &str,
    closing: &str,
    o: PubAccept,
) -> JobResult<Arc<p::PublicationAcceptance>> {
    let built = o.trust.unwrap_or(&forge::small().built);
    let latest = c::checkpoint_snapshot(workspace, job, generation, None)?.checkpoint;
    p::accept_publication(
        workspace,
        job,
        generation,
        o.checkpoint.or(latest.as_deref()).unwrap_or(""),
        o.closing.unwrap_or(closing),
        &o.purpose.unwrap_or("s16-publish").into(),
        o.route.unwrap_or("postgres_rows"),
        o.isolation.unwrap_or("stable"),
        &o.values.unwrap_or_else(|| vec![PyValue::Int(1.into())]),
        o.expected_pin.as_deref().unwrap_or(&built.pin),
        &built.producer,
        &built.compatibility,
        o.seconds.unwrap_or(600),
        o.parameters.as_ref(),
        forge::supported(),
    )
}

/// `probe.accept(workspace, job, generation, built, closing)`.
pub(super) fn accept(
    workspace: &w::Workspace,
    job: &str,
    generation: &str,
    closing: &str,
) -> JobResult<Arc<p::PublicationAcceptance>> {
    accept_with(workspace, job, generation, closing, PubAccept::default())
}

/// `probe.publish(...)`: accept, prepare and publish; (prepared, operation, result).
pub(super) fn publish(
    workspace: &w::Workspace,
    job: &str,
    publisher: &Arc<s::Publisher>,
    generation: &str,
    closing: &str,
) -> JobResult<(p::PreparedPublication, String, s::OperationResult)> {
    let acceptance = accept(workspace, job, generation, closing)?;
    let prepared = p::prepare_publication(publisher, &acceptance, &forge::op())?;
    let operation = forge::op();
    let result = p::publish_generation(publisher, &prepared, &operation)?;
    Ok((prepared, operation, result))
}

/// The features of a workspace envelope.
pub(super) fn features(root: &std::path::Path) -> String {
    let text = std::fs::read_to_string(root.join("workspace.json")).expect("workspace.json");
    let start = text.find("\"features\":").expect("features");
    let stop = start + text[start..].find(']').expect("]");
    text[start..=stop].to_owned()
}

/// `{row[1] for row in expected_schema(format)}`.
pub(super) fn schema_names(format: &str) -> std::collections::BTreeSet<String> {
    (w::expected_schema(format)
        .expect("expected_schema")
        .into_iter())
    .map(|row| match &row[1] {
        rusqlite::types::Value::Text(name) => name.clone(),
        other => panic!("{other:?}"),
    })
    .collect()
}

/// tests/test_jobs_publication.py::test_v6_is_an_explicit_closed_capability_set
#[test]
fn test_v6_is_an_explicit_closed_capability_set() {
    let (v5, v6) = (schema_names(w::FORMAT_V5), schema_names(w::FORMAT_V6));
    let added: Vec<_> = v6.difference(&v5).cloned().collect();
    for name in [
        "closing_observation",
        "publication",
        "attempt_subject",
        "retention_subject",
    ] {
        assert!(added.iter().any(|a| a == name), "{name}");
    }
    let (rows5, rows6) = (
        w::expected_schema(w::FORMAT_V5).expect("v5"),
        w::expected_schema(w::FORMAT_V6).expect("v6"),
    );
    assert!(rows5.iter().all(|row| rows6.contains(row)));
    let root = forge::scratch("s16-v6").join("v6");
    let workspace = forge::create_workspace(&root, w::DEFAULT_BUDGET, w::FORMAT_V6).expect("v6");
    assert!(w::supports(&workspace, "complete-publication"));
    assert_eq!(
        features(&root),
        r#""features":["result-chunks","saved-replay","extraction-resume","cooperative-delivery","complete-publication"]"#
    );
    let version: i64 = (workspace.r#use().expect("use"))
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("user_version");
    assert_eq!(version, 6);
    workspace.close().expect("close");
    let root_text = root.to_str().expect("UTF-8");
    forge::open_workspace(root_text, &workspace.identity)
        .expect("reopen")
        .close()
        .expect("close");
    let raw = std::fs::read(root.join("workspace.json")).expect("raw");
    let replace = |from: &str, to: &str| {
        String::from_utf8(raw.clone())
            .expect("UTF-8")
            .replacen(from, to, 1)
            .into_bytes()
    };
    for bad in [
        replace(",\"complete-publication\"", ""),
        replace("job-workspace.v6", "job-workspace.v7"),
    ] {
        raises_store(w::read_envelope(&bad), "WORKSPACE_FORMAT");
    }
    // Older formats: S16 refuses before any change; record_attempt is unchanged.
    let old = small_store("s16-v5", w::FORMAT_V5);
    let ws = &old.workspace;
    let before = rows(ws, "SELECT * FROM operation", &[]);
    raises_store(
        p::publication(ws, &old.job, &old.generation),
        "WORKSPACE_PUBLICATION_FORMAT",
    );
    let built = &forge::small().built;
    raises_store(
        p::accept_publication(
            ws,
            &old.job,
            &old.generation,
            &format!("ckp-{}", "0".repeat(32)),
            &format!("att-{}", "0".repeat(32)),
            &"s16".into(),
            "postgres_rows",
            "stable",
            &[PyValue::Int(1.into())],
            &built.pin,
            &built.producer,
            &built.compatibility,
            60,
            None,
            forge::supported(),
        ),
        "WORKSPACE_PUBLICATION_FORMAT",
    );
    assert_eq!(rows(ws, "SELECT * FROM operation", &[]), before);
    let session = ended(&old, &old.generation, &[2]);
    let record = s::job_record(ws, &old.job).expect("job_record");
    let terminal = record.operations.last().expect("an operation");
    assert_eq!(terminal.kind, "attempt_terminal");
    let request = rows(
        ws,
        "SELECT request FROM operation WHERE identity = ?",
        &[&terminal.operation],
    );
    let rusqlite::types::Value::Text(request) = &request[0][0] else {
        panic!("request")
    };
    assert!(!request.contains("\"observation\"") && session.session._observed.get() == 2);
    assert!(
        rows(ws, "SELECT name FROM sqlite_schema", &[])
            .iter()
            .all(|row| row[0] != t("closing_observation") && row[0] != t("publication"))
    );
    verify_store(ws).expect("verify");
    old.publisher.close().expect("close");
    ws.close().expect("close");
}

/// tests/test_jobs_publication.py::test_closing_observation_is_written_with_its_terminal
#[test]
fn test_closing_observation_is_written_with_its_terminal() {
    let st = setup("s16-closing");
    let ws = &st.workspace;
    let session = ended(&st, &st.generation, &[2, 1]);
    let attempt = session.attempt().to_owned();
    assert_eq!(
        rows(ws, "SELECT * FROM closing_observation", &[]),
        [vec![
            t(&attempt),
            t(&st.generation),
            t(&st.job),
            i(1),
            i(3),
            rusqlite::types::Value::Null,
            t("[]"),
            i(st.publisher.epoch),
        ]]
    );
    let record = s::job_record(ws, &st.job).expect("job_record");
    let operation = record.operations.last().expect("an operation");
    let request = rows(
        ws,
        "SELECT request FROM operation WHERE identity = ?",
        &[&operation.operation],
    );
    let rusqlite::types::Value::Text(request) = &request[0][0] else {
        panic!("request")
    };
    assert!(
        request.contains(r#""observation":{"cleanup":[],"closed":true,"failure":null,"rows":3}"#),
        "{request}"
    );
    // Categories only: phase and exception kind, never message text.
    let failed = ordinary(
        &st.publisher,
        &another(&st, &st.publisher),
        &st.binding,
        &[1],
        None,
        Some(Close {
            transaction: "UNKNOWN",
            primary: Some(("transaction", "OperationalError")),
            cleanup: "FAILED",
            cleanup_errors: vec![("connection_close", "OSError")],
            ..Close::default()
        }),
    );
    assert_eq!(
        rows(
            ws,
            "SELECT failure, cleanup FROM closing_observation WHERE attempt = ?",
            &[&failed.attempt()],
        ),
        [vec![
            t(r#"["transaction","OperationalError"]"#),
            t(r#"[["connection_close","OSError"]]"#),
        ]]
    );
    // NOT_EXECUTED and INTERRUPTED never have a closing observation.
    let third = another(&st, &st.publisher);
    let attempt3 =
        s::open_attempt(&st.publisher, &third, &st.binding, &forge::op()).expect("open_attempt");
    s::record_not_executed(&st.publisher, &attempt3, &forge::op()).expect("not executed");
    let fourth = another(&st, &st.publisher);
    s::open_attempt(&st.publisher, &fourth, &st.binding, &forge::op()).expect("open_attempt");
    let _fresh = takeover(ws, &st.job, Some(&st.publisher));
    assert_eq!(rows(ws, "SELECT * FROM closing_observation", &[]).len(), 2);
    let counts = verify_store(ws).expect("verify");
    assert_eq!(
        (counts["closing_observations"], counts["publications"]),
        (2, 0)
    );
}

/// tests/test_jobs_publication.py::test_ordinary_publication_commits_once_and_is_queryable
#[test]
fn test_ordinary_publication_commits_once_and_is_queryable() {
    let st = setup("s16-ordinary");
    let ws = &st.workspace;
    let session = ended(&st, &st.generation, &[2, 2, 1]);
    let closing = session.attempt().to_owned();
    assert!(
        p::publication(ws, &st.job, &st.generation)
            .expect("publication")
            .is_none()
    );
    let (prepared, operation, result) =
        publish(ws, &st.job, &st.publisher, &st.generation, &closing).expect("publish");
    assert_eq!(
        (result.observation.as_str(), prepared.state.get()),
        ("COMMITTED_THIS_CALL", "PUBLISHED")
    );
    let snapshot = c::checkpoint_snapshot(ws, &st.job, &st.generation, None).expect("snapshot");
    let found =
        (p::publication(ws, &st.job, &st.generation).expect("publication")).expect("published");
    assert_eq!(found.integrity, "RECORDED");
    assert_eq!(
        (
            Some(&found.checkpoint),
            found.extent,
            found.members,
            &found.closing
        ),
        (snapshot.checkpoint.as_ref(), 5, 3, &closing)
    );
    assert_eq!(
        (&found.operation, &found.retention),
        (&operation, &prepared.retention)
    );
    assert_eq!(
        found.descriptor,
        r#"{"basis":"CAPTURE","chunk":"pietto.result-chunk.v1","coordinates":null,"format":"pietto.publication.v1","kind":"ORDINARY","workspace":"pietto.job-workspace.v6"}"#
    );
    assert_eq!(
        p::publications(ws, &st.job).expect("publications"),
        std::slice::from_ref(&found)
    );
    let queried =
        (s::query_operation(ws, &operation, None, None).expect("query")).expect("an operation");
    assert_eq!(
        queried.get("retention").expect("retention"),
        &forge::str_json(&found.retention)
    );
    // Publication-owned protection: protected, never released by a generic release.
    let protected = c::protected_chunks(ws, &st.job).expect("protected");
    assert!(
        snapshot
            .members
            .iter()
            .all(|m| protected.contains(&m.chunk))
    );
    raises_store(
        c::release_retention(&st.publisher, &found.retention, &forge::op()),
        "RETENTION_PUBLISHED",
    );
    // Same operation replays the historical fact; nothing new is published.
    let again = p::publish_generation(&st.publisher, &prepared, &operation).expect("replay");
    assert_eq!(again.observation, "PREVIOUSLY_COMMITTED");
    assert_eq!(again.result, result.result);
    raises_store(
        p::publish_generation(&st.publisher, &prepared, &forge::op()),
        "GENERATION_PUBLISHED",
    );
    // A published generation takes no new attempt and no second publication.
    raises_store(
        s::open_attempt(&st.publisher, &st.generation, &st.binding, &forge::op()),
        "GENERATION_PUBLISHED",
    );
    raises_store(
        publish(ws, &st.job, &st.publisher, &st.generation, &closing),
        "GENERATION_PUBLISHED",
    );
    assert_eq!(rows(ws, "SELECT * FROM publication", &[]).len(), 1);
    let counts = verify_store(ws).expect("verify");
    assert_eq!(
        (counts["publications"], counts["closing_observations"]),
        (1, 1)
    );
}

/// tests/test_jobs_publication.py::test_empty_ordinary_result_publishes_its_schema_member
#[test]
fn test_empty_ordinary_result_publishes_its_schema_member() {
    let st = setup("s16-empty");
    let ws = &st.workspace;
    let session = ended(&st, &st.generation, &[]);
    let (_prepared, _operation, result) = publish(
        ws,
        &st.job,
        &st.publisher,
        &st.generation,
        session.attempt(),
    )
    .expect("publish");
    let found =
        (p::publication(ws, &st.job, &st.generation).expect("publication")).expect("published");
    assert_eq!(result.get("extent").expect("extent"), &forge::int_json(0));
    assert_eq!((found.extent, found.members), (0, 1));
    let snapshot = c::checkpoint_snapshot(ws, &st.job, &st.generation, None).expect("snapshot");
    let members: Vec<_> = (snapshot.members.iter())
        .map(|m| (m.start, m.stop, m.batches))
        .collect();
    assert_eq!(members, [(0, 0, 0)]);
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_publication.py::test_ineligible_closing_refuses_and_releases_its_preparation
#[test]
fn test_ineligible_closing_refuses_and_releases_its_preparation() {
    let base = Close::default;
    let cases: [(&str, Close, &str); 10] = [
        (
            "cleanup_failed",
            Close {
                cleanup: "FAILED",
                cleanup_errors: vec![("connection_close", "OSError")],
                ..base()
            },
            "PUBLICATION_CLEANUP",
        ),
        (
            "delivery_failed",
            Close {
                delivery: "FAILED",
                primary: Some(("consumer", "ValueError")),
                ..base()
            },
            "PUBLICATION_DELIVERY",
        ),
        (
            "early_close",
            Close {
                source: "EARLY_CLOSE",
                delivery: "INCOMPLETE",
                ..base()
            },
            "PUBLICATION_SOURCE",
        ),
        (
            "guard_unknown",
            Close {
                guards: Some(vec!["FULFILLED", "UNKNOWN"]),
                ..base()
            },
            "PUBLICATION_GUARDS",
        ),
        (
            "guard_violated",
            Close {
                guards: Some(vec!["VIOLATED"]),
                ..base()
            },
            "PUBLICATION_GUARDS",
        ),
        (
            "no_transaction",
            Close {
                opened: false,
                ..base()
            },
            "PUBLICATION_QUALIFICATION",
        ),
        (
            "not_qualified",
            Close {
                qualified: false,
                ..base()
            },
            "PUBLICATION_QUALIFICATION",
        ),
        (
            "primary",
            Close {
                primary: Some(("finalization", "ExecutionError")),
                ..base()
            },
            "PUBLICATION_PRIMARY",
        ),
        (
            "rollback",
            Close {
                transaction: "ROLLBACK_ACK",
                ..base()
            },
            "PUBLICATION_TRANSACTION",
        ),
        (
            "transaction_unknown",
            Close {
                transaction: "UNKNOWN",
                primary: Some(("transaction", "OperationalError")),
                ..base()
            },
            "PUBLICATION_TRANSACTION",
        ),
    ];
    for (case, close, code) in cases {
        let st = setup("s16-ineligible");
        let ws = &st.workspace;
        let session = ordinary(
            &st.publisher,
            &st.generation,
            &st.binding,
            &[2, 1],
            None,
            Some(close),
        );
        let acceptance = accept(ws, &st.job, &st.generation, session.attempt()).expect(case);
        raises_store(
            p::prepare_publication(&st.publisher, &acceptance, &forge::op()),
            code,
        );
        let preparation = preparations(ws);
        assert_eq!(preparation.len(), 1, "{case}");
        assert!(released(ws, &preparation[0]), "{case}");
        assert!(
            p::publication(ws, &st.job, &st.generation)
                .expect(case)
                .is_none()
        );
        verify_store(ws).expect(case);
    }
}

/// tests/test_jobs_publication.py::test_missing_closing_observation_and_count_mismatch_refuse
#[test]
fn test_missing_closing_observation_and_count_mismatch_refuse() {
    let st = setup("s16-missing");
    let ws = &st.workspace;
    // The publisher reports no native owner: NOT_EXECUTED is never a closing basis.
    let session = ordinary(&st.publisher, &st.generation, &st.binding, &[2], None, None);
    session.close_owner(session.session._observed.get(), Close::default());
    session.session.end(&forge::op()).expect("end");
    s::record_not_executed(&st.publisher, &session.session.attempt, &forge::op())
        .expect("not executed");
    raises_store(
        publish(
            ws,
            &st.job,
            &st.publisher,
            &st.generation,
            session.attempt(),
        ),
        "PUBLICATION_CLOSING_UNOBSERVED",
    );
    // Interrupted (a later epoch closed it): no observation can exist.
    let g2 = another(&st, &st.publisher);
    let session2 = ordinary(&st.publisher, &g2, &st.binding, &[2], None, None);
    let publisher = takeover(ws, &st.job, Some(&st.publisher));
    raises_store(
        publish(ws, &st.job, &publisher, &g2, session2.attempt()),
        "PUBLICATION_CLOSING_UNOBSERVED",
    );
    // The owner's own checked count disagrees with the captured extent.
    let g3 = another(&st, &publisher);
    let session3 = ordinary(&publisher, &g3, &st.binding, &[2], None, None);
    session3.close_owner(session3.session._observed.get() + 1, Close::default());
    session3.end_and_record(&publisher);
    raises_store(
        publish(ws, &st.job, &publisher, &g3, session3.attempt()),
        "PUBLICATION_EXTENT",
    );
    assert!(preparations(ws).iter().all(|item| released(ws, item)));
    assert!(
        p::publications(ws, &st.job)
            .expect("publications")
            .is_empty()
    );
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_publication.py::test_closing_rows_nested_past_the_store_bound_read_as_rows_that_are_not_json
#[test]
fn test_closing_rows_nested_past_the_store_bound_read_as_rows_that_are_not_json() {
    let st = setup("s16-nested");
    let ws = &st.workspace;
    let captured = ended(&st, &st.generation, &[2, 1]);
    // Neither the capture nor a continuation: only the facts read its outcome.
    let later = s::open_attempt(&st.publisher, &st.generation, &st.binding, &forge::op())
        .expect("open_attempt");
    s::record_not_executed(&st.publisher, &later, &forge::op()).expect("not executed");
    let cells = [
        ("outcome", "attempt_terminal", later.identity.clone()),
        (
            "failure",
            "closing_observation",
            captured.attempt().to_owned(),
        ),
        (
            "cleanup",
            "closing_observation",
            captured.attempt().to_owned(),
        ),
    ];
    let stored: Vec<_> = (cells.iter())
        .map(|(name, table, attempt)| {
            let sql = format!("SELECT {name} FROM {table} WHERE attempt = ?");
            rows(ws, &sql, &[attempt]).remove(0).remove(0)
        })
        .collect();
    let prepared = |index: usize, text: &str| -> String {
        let (name, table, attempt) = &cells[index];
        let sql = format!("UPDATE {table} SET {name} = ? WHERE attempt = ?");
        raw_edit(&ws.root, &sql, &[&text, attempt]);
        let result = accept(ws, &st.job, &st.generation, attempt).and_then(|acceptance| {
            p::prepare_publication(&st.publisher, &acceptance, &forge::op())
        });
        raw_edit(&ws.root, &sql, &[&stored[index], attempt]);
        match result {
            Ok(_) => "prepared".to_owned(),
            Err(JobError::Store(e)) => e.0,
            Err(JobError::Py(e)) if e.kind == pyvalue::PyErrorKind::JSONDecodeError => {
                "not JSON".to_owned()
            }
            Err(other) => panic!("{other:?}"),
        }
    };
    // Beside a string of brackets, so the row has more brackets than levels.
    let objects = |depth: usize| {
        format!(
            "{}{{}}{}",
            "{\"[{\":".repeat(depth - 1),
            "}".repeat(depth - 1)
        )
    };
    let all = |text: &str| {
        (0..3)
            .map(|index| prepared(index, text))
            .collect::<Vec<_>>()
    };
    assert_eq!(all("not json"), ["not JSON"; 3]);
    assert_eq!(
        all(&objects(MAX_DEPTH)),
        [
            "PUBLICATION_CLOSING_UNOBSERVED",
            "PUBLICATION_PRIMARY",
            "PUBLICATION_CLEANUP"
        ]
    );
    for depth in [MAX_DEPTH + 1, 100_000] {
        assert_eq!(all(&objects(depth)), ["not JSON"; 3]);
    }
    assert!(preparations(ws).iter().all(|item| released(ws, item)));
}

/// tests/test_jobs_publication.py::test_late_cancel_after_completed_work_is_not_a_failure
#[test]
fn test_late_cancel_after_completed_work_is_not_a_failure() {
    let st = setup("s16-late-cancel");
    let ws = &st.workspace;
    let session = ordinary(
        &st.publisher,
        &st.generation,
        &st.binding,
        &[2],
        None,
        Some(Close {
            cancel: (true, true, false),
            ..Close::default()
        }),
    );
    let record = s::job_record(ws, &st.job).expect("job_record");
    let outcome = record.attempts[0].outcome.as_ref().expect("an outcome");
    let cancel = (outcome.iter())
        .find(|(name, _)| name == "cancel")
        .map(|(_, value)| value.clone())
        .expect("cancel");
    assert_eq!(
        cancel,
        Json::Array(vec![Json::Bool(true), Json::Bool(true), Json::Bool(false)])
    );
    let (_prepared, _operation, result) = publish(
        ws,
        &st.job,
        &st.publisher,
        &st.generation,
        session.attempt(),
    )
    .expect("publish");
    assert_eq!(result.observation, "COMMITTED_THIS_CALL");
    verify_store(ws).expect("verify");
}

/// `mutate(x, member, how)`.
fn mutate(workspace: &w::Workspace, member: &c::Member, how: &str) {
    let path = std::path::Path::new(&workspace.root)
        .join("chunks")
        .join(&member.file);
    let data = std::fs::read(&path).expect("chunk");
    match how {
        "missing" => std::fs::remove_file(&path).expect("unlink"),
        "size" => {
            let mut grown = data;
            grown.push(0);
            std::fs::write(&path, grown).expect("append");
        }
        "digest" => {
            let mut flipped = data;
            *flipped.last_mut().expect("bytes") ^= 1;
            std::fs::write(&path, flipped).expect("flip");
        }
        "replaced" => {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::remove_file(&path).expect("unlink");
            let mut file = (std::fs::OpenOptions::new())
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
                .expect("create");
            file.write_all(&data).expect("write");
        }
        other => panic!("{other}"),
    }
}

/// tests/test_jobs_publication.py::test_late_member_damage_is_refused_before_visibility
#[test]
fn test_late_member_damage_is_refused_before_visibility() {
    for (how, code) in [
        ("missing", "CHUNK_MISSING"),
        ("size", "CHUNK_SIZE"),
        ("digest", "CHUNK_DIGEST"),
    ] {
        let st = setup("s16-damage");
        let ws = &st.workspace;
        let session = ended(&st, &st.generation, &[2, 2, 1]);
        let snapshot = c::checkpoint_snapshot(ws, &st.job, &st.generation, None).expect("snap");
        mutate(ws, snapshot.members.last().expect("members"), how);
        let acceptance = accept(ws, &st.job, &st.generation, session.attempt()).expect(how);
        raises_store(
            p::prepare_publication(&st.publisher, &acceptance, &forge::op()),
            code,
        );
        assert!(
            preparations(ws).iter().all(|item| released(ws, item)),
            "{how}"
        );
        assert!(
            p::publication(ws, &st.job, &st.generation)
                .expect(how)
                .is_none()
        );
    }
}

/// tests/test_jobs_publication.py::test_a_member_object_replaced_after_preparation_is_refused_at_commit
#[test]
fn test_a_member_object_replaced_after_preparation_is_refused_at_commit() {
    let st = setup("s16-replaced");
    let ws = &st.workspace;
    let session = ended(&st, &st.generation, &[2, 2]);
    let acceptance = accept(ws, &st.job, &st.generation, session.attempt()).expect("accept");
    let prepared =
        p::prepare_publication(&st.publisher, &acceptance, &forge::op()).expect("prepare");
    let snapshot = c::checkpoint_snapshot(ws, &st.job, &st.generation, None).expect("snapshot");
    // Identical bytes, a different file object.
    mutate(ws, &snapshot.members[0], "replaced");
    raises_store(
        p::publish_generation(&st.publisher, &prepared, &forge::op()),
        "CHUNK_OBJECT",
    );
    assert_eq!(prepared.state.get(), "REFUSED");
    assert!(released(ws, &prepared.retention));
    raises_store(
        p::publish_generation(&st.publisher, &prepared, &forge::op()),
        "PREPARED_USED",
    );
    assert!(
        p::publication(ws, &st.job, &st.generation)
            .expect("publication")
            .is_none()
    );
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_publication.py::test_cancel_before_publish_refuses_and_publish_before_cancel_keeps
#[test]
fn test_cancel_before_publish_refuses_and_publish_before_cancel_keeps() {
    let st = setup("s16-cancel");
    let ws = &st.workspace;
    // Publication first: a later cancellation retracts nothing.
    let first = ended(&st, &st.generation, &[2]);
    let (_prepared, operation, _) =
        publish(ws, &st.job, &st.publisher, &st.generation, first.attempt()).expect("publish");
    let g2 = another(&st, &st.publisher);
    let second = ended(&st, &g2, &[1]);
    let acceptance = accept(ws, &st.job, &g2, second.attempt()).expect("accept");
    let prepared =
        p::prepare_publication(&st.publisher, &acceptance, &forge::op()).expect("prepare");
    s::cancel_job(&st.publisher, &forge::op()).expect("cancel");
    // Cancellation first (for g2): the publication transaction refuses.
    raises_store(
        p::publish_generation(&st.publisher, &prepared, &forge::op()),
        "JOB_STATE",
    );
    assert!(released(ws, &prepared.retention));
    assert!(
        p::publication(ws, &st.job, &g2)
            .expect("publication")
            .is_none()
    );
    let kept = (p::publication(ws, &st.job, &st.generation).expect("publication")).expect("kept");
    assert_eq!(kept.operation, operation);
    assert!(!released(ws, &kept.retention));
    assert_eq!(
        s::job_record(ws, &st.job).expect("record").state,
        "CANCELLED"
    );
    raises_store(
        c::release_retention(&st.publisher, &kept.retention, &forge::op()),
        "RETENTION_PUBLISHED",
    );
    // New saved reads obey cancellation; the historical record does not change.
    let saved = s13_accept(ws, &st.job, &st.generation, Accept::default()).expect("accept");
    raises_store(
        r::register_consumer(&st.publisher, &saved, &forge::op(), None),
        "JOB_STATE",
    );
    assert_eq!(p::publications(ws, &st.job).expect("publications"), [kept]);
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_publication.py::test_stale_publisher_conflict_and_operation_replay
///
/// Python also reads the refusals' `__notes__` ("PUBLISHER_REVISION", "preparation
/// protection kept"); the Rust error carries no notes (no caller prints them), so the kept
/// protection is asserted from the store, as Python's next lines do.
#[test]
fn test_stale_publisher_conflict_and_operation_replay() {
    use std::sync::atomic::Ordering;
    let st = setup("s16-stale");
    let ws = &st.workspace;
    let session = ended(&st, &st.generation, &[2]);
    let closing = session.attempt().to_owned();
    let acceptance = accept(ws, &st.job, &st.generation, &closing).expect("accept");
    let one = p::prepare_publication(&st.publisher, &acceptance, &forge::op()).expect("one");
    let two = p::prepare_publication(&st.publisher, &acceptance, &forge::op()).expect("two");
    st.publisher.revision.fetch_sub(1, Ordering::SeqCst);
    raises_store(
        p::publish_generation(&st.publisher, &one, &forge::op()),
        "PUBLISHER_REVISION",
    );
    st.publisher.revision.fetch_add(1, Ordering::SeqCst);
    // Not even the release can pass a wrong revision: kept, never guessed.
    assert!(!released(ws, &one.retention) && !released(ws, &two.retention));
    let operation = forge::op();
    assert_eq!(
        (p::publish_generation(&st.publisher, &two, &operation).expect("publish")).observation,
        "COMMITTED_THIS_CALL"
    );
    raises_store(
        p::publish_generation(&st.publisher, &one, &operation),
        "PREPARED_USED",
    );
    // A different prepared subject under the same operation conflicts.
    let g2 = another(&st, &st.publisher);
    let other = ended(&st, &g2, &[1]);
    let four = p::prepare_publication(
        &st.publisher,
        &accept(ws, &st.job, &g2, other.attempt()).expect("accept"),
        &forge::op(),
    )
    .expect("four");
    raises_store(
        p::publish_generation(&st.publisher, &four, &operation),
        "OPERATION_CONFLICT",
    );
    assert!(released(ws, &four.retention));
    // A stale publisher (lock lost, a new claim) is not a cancellation.
    let five = p::prepare_publication(
        &st.publisher,
        &accept(ws, &st.job, &g2, other.attempt()).expect("accept"),
        &forge::op(),
    )
    .expect("five");
    std::fs::remove_file(
        std::path::Path::new(&ws.root)
            .join("locks")
            .join(format!("{}.lock", st.job)),
    )
    .expect("unlink the lock");
    let newer = s::claim_publisher(ws, &st.job, &forge::op()).expect("claim");
    raises_store(
        p::publish_generation(&st.publisher, &five, &forge::op()),
        "PUBLISHER_STALE",
    );
    assert!(!released(ws, &five.retention));
    st.publisher.close().expect("close");
    assert_eq!(s::job_record(ws, &st.job).expect("record").state, "ACTIVE");
    let generations: Vec<_> = (p::publications(ws, &st.job)
        .expect("publications")
        .into_iter())
    .map(|item| item.generation)
    .collect();
    assert_eq!(generations, std::slice::from_ref(&st.generation));
    verify_store(ws).expect("verify");
    newer.close().expect("close");
}

/// tests/test_jobs_publication.py::test_acceptance_and_prepared_bounds
///
/// `PreparedPublication.__new__` without `__init__` (PREPARED_UNKNOWN) is type-enforced: the
/// Rust type has a private `_pid`, so only `prepare_publication` makes one. The expired clock
/// is the test-only `MONOTONIC_SHIFT` (Python patches `p._monotonic`); the refusals' notes are
/// not carried (see `test_stale_publisher_conflict_and_operation_replay`).
#[test]
fn test_acceptance_and_prepared_bounds() {
    use crate::_project::project_job_replay::MONOTONIC_SHIFT;
    let st = setup("s16-bounds");
    let ws = &st.workspace;
    let session = ended(&st, &st.generation, &[2]);
    let closing = session.attempt().to_owned();
    let int = |v: i64| vec![PyValue::Int(v.into())];
    let cases: Vec<(PubAccept, &str)> = vec![
        (
            PubAccept {
                values: Some(int(2)),
                ..PubAccept::default()
            },
            "BINDING_VECTOR",
        ),
        (
            PubAccept {
                values: Some(vec![PyValue::Bool(true)]),
                ..PubAccept::default()
            },
            "BINDING_VECTOR",
        ),
        // The saved binding names no parameter, so any restated name differs.
        (
            PubAccept {
                parameters: Some([("low".to_owned(), PyValue::Int(1.into()))].into()),
                ..PubAccept::default()
            },
            "BINDING_VECTOR",
        ),
        (
            PubAccept {
                route: Some("mysql_rows"),
                ..PubAccept::default()
            },
            "ACCEPTANCE_ROUTE",
        ),
        (
            PubAccept {
                isolation: Some("serializable"),
                ..PubAccept::default()
            },
            "ACCEPTANCE_ISOLATION",
        ),
        (
            PubAccept {
                expected_pin: Some("0".repeat(64)),
                ..PubAccept::default()
            },
            "JOB_TRUST_INPUT",
        ),
        (
            PubAccept {
                checkpoint: Some("ckp-00000000000000000000000000000000"),
                ..PubAccept::default()
            },
            "CHECKPOINT_UNKNOWN",
        ),
        (
            PubAccept {
                closing: Some("nope"),
                ..PubAccept::default()
            },
            "PUBLICATION_BASIS",
        ),
        (
            PubAccept {
                purpose: Some(""),
                ..PubAccept::default()
            },
            "ACCEPTANCE_PURPOSE",
        ),
        (
            PubAccept {
                seconds: Some(0),
                ..PubAccept::default()
            },
            "ACCEPTANCE_BOUND",
        ),
    ];
    for (overrides, code) in cases {
        raises_store(
            accept_with(ws, &st.job, &st.generation, &closing, overrides),
            code,
        );
    }
    let acceptance = accept(ws, &st.job, &st.generation, &closing).expect("accept");
    raises_store(acceptance.__reduce_ex__(5), "ACCEPTANCE_COPY");
    let prepared =
        p::prepare_publication(&st.publisher, &acceptance, &forge::op()).expect("prepare");
    raises_store(prepared.__reduce_ex__(5), "PREPARED_COPY");
    // Expiry after slow validation: the commit transaction refuses.
    MONOTONIC_SHIFT.set(601.0);
    let expired = p::publish_generation(&st.publisher, &prepared, &forge::op());
    MONOTONIC_SHIFT.set(0.0);
    raises_store(expired, "ACCEPTANCE_EXPIRED");
    assert!(released(ws, &prepared.retention));
    // A released (or missing) preparation protection refuses.
    let again = p::prepare_publication(&st.publisher, &acceptance, &forge::op()).expect("again");
    c::release_retention(&st.publisher, &again.retention, &forge::op()).expect("release");
    raises_store(
        p::publish_generation(&st.publisher, &again, &forge::op()),
        "RETENTION_RELEASED",
    );
    let mut missing =
        p::prepare_publication(&st.publisher, &acceptance, &forge::op()).expect("missing");
    let own = std::mem::replace(&mut missing.retention, format!("ret-{}", "0".repeat(32)));
    raises_store(
        p::publish_generation(&st.publisher, &missing, &forge::op()),
        "RETENTION_UNKNOWN",
    );
    c::release_retention(&st.publisher, &own, &forge::op()).expect("release own");
    // Membership that no longer matches the prepared subject refuses at commit.
    let mut stale =
        p::prepare_publication(&st.publisher, &acceptance, &forge::op()).expect("stale");
    stale.members.pop();
    raises_store(
        p::publish_generation(&st.publisher, &stale, &forge::op()),
        "PUBLICATION_MEMBERSHIP",
    );
    assert!(released(ws, &stale.retention));
    // A newly opened attempt of the generation blocks; its terminal unblocks.
    let third = p::prepare_publication(&st.publisher, &acceptance, &forge::op()).expect("third");
    let extra = s::open_attempt(&st.publisher, &st.generation, &st.binding, &forge::op())
        .expect("open_attempt");
    raises_store(
        p::publish_generation(&st.publisher, &third, &forge::op()),
        "PUBLICATION_ATTEMPT_OPEN",
    );
    s::record_not_executed(&st.publisher, &extra, &forge::op()).expect("not executed");
    let fourth = p::prepare_publication(&st.publisher, &acceptance, &forge::op()).expect("fourth");
    p::publish_generation(&st.publisher, &fourth, &forge::op()).expect("publish");
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_publication.py::test_injected_faults_keep_the_primary_and_the_ambiguity
///
/// The full budget is a real file-system condition (L5 Q2(a)): a sparse foreign file whose
/// apparent size leaves the data reserve short and the control reserve intact (Python patches
/// `s.admit`). The lost COMMIT reply is the test-only `COMMIT_FAULT` (Python patches
/// `w.commit`); the busy writer is a real second connection.
#[test]
fn test_injected_faults_keep_the_primary_and_the_ambiguity() {
    let st = setup("s16-faults");
    let ws = &st.workspace;
    let session = ended(&st, &st.generation, &[2]);
    let closing = session.attempt().to_owned();
    let acceptance = accept(ws, &st.job, &st.generation, &closing).expect("accept");
    // Admission (ENOSPC-like budget) refuses before any transaction.
    let prepared = p::prepare_publication(&st.publisher, &acceptance, &forge::op()).expect("one");
    let filler = std::path::Path::new(&ws.root)
        .join("chunks")
        .join("forge-budget-filler");
    let size = ws.budget - w::accounted_bytes(ws).expect("accounted") - w::CONTROL_RESERVE / 2;
    (std::fs::File::create(&filler).expect("filler"))
        .set_len(u64::try_from(size).expect("size"))
        .expect("sparse");
    let full = p::publish_generation(&st.publisher, &prepared, &forge::op());
    std::fs::remove_file(&filler).expect("remove filler");
    raises_store(full, "WORKSPACE_BUDGET");
    assert!(released(ws, &prepared.retention));
    // A busy writer elsewhere: refused, and the release is also busy (kept).
    let prepared = p::prepare_publication(&st.publisher, &acceptance, &forge::op()).expect("two");
    let other = rusqlite::Connection::open(std::path::Path::new(&ws.root).join("store.sqlite"))
        .expect("connect");
    other
        .busy_timeout(std::time::Duration::ZERO)
        .expect("timeout");
    other.execute_batch("BEGIN IMMEDIATE").expect("begin");
    (ws.r#use().expect("use"))
        .busy_timeout(std::time::Duration::from_millis(10))
        .expect("busy_timeout");
    let busy = p::publish_generation(&st.publisher, &prepared, &forge::op());
    other.execute_batch("ROLLBACK").expect("rollback");
    drop(other);
    (ws.r#use().expect("use"))
        .busy_timeout(std::time::Duration::from_millis(5000))
        .expect("busy_timeout");
    raises_store(busy, "STORE_BUSY");
    assert!(!released(ws, &prepared.retention));
    // An uncertain COMMIT: nothing is released, the handle retires, query later.
    let prepared = p::prepare_publication(&st.publisher, &acceptance, &forge::op()).expect("three");
    let operation = forge::op();
    w::COMMIT_FAULT.set(Some(true));
    let lost = p::publish_generation(&st.publisher, &prepared, &operation);
    w::COMMIT_FAULT.set(None);
    raises_store(lost, "STORE_COMMIT_UNKNOWN");
    assert_eq!(prepared.state.get(), "UNKNOWN");
    raises_store(
        p::publication(ws, &st.job, &st.generation),
        "WORKSPACE_RETIRED",
    );
    let fresh = forge::open_workspace(&ws.root, &ws.identity).expect("reopen");
    let found =
        (p::publication(&fresh, &st.job, &st.generation).expect("publication")).expect("published");
    let queried =
        (s::query_operation(&fresh, &operation, None, None).expect("query")).expect("an operation");
    assert_eq!(found.operation, operation);
    assert_eq!(queried.kind, "publish_generation");
    assert_eq!(found.retention, prepared.retention);
    verify_store(&fresh).expect("verify");
    fresh.close().expect("close");
}

/// tests/test_jobs_publication.py::test_history_survives_cancel_corruption_and_current_read_refusal
///
/// The current read is publication's real member check `_verify` (Python's
/// ARROW_FREE_MEMBER_CHECK), over the acceptance the publication was made with.
#[test]
fn test_history_survives_cancel_corruption_and_current_read_refusal() {
    let st = setup("s16-history");
    let ws = &st.workspace;
    let session = ended(&st, &st.generation, &[2, 1]);
    let acceptance = accept(ws, &st.job, &st.generation, session.attempt()).expect("accept");
    let prepared =
        p::prepare_publication(&st.publisher, &acceptance, &forge::op()).expect("prepare");
    p::publish_generation(&st.publisher, &prepared, &forge::op()).expect("publish");
    let recorded = p::publication(ws, &st.job, &st.generation).expect("publication");
    s::cancel_job(&st.publisher, &forge::op()).expect("cancel");
    let snapshot = c::checkpoint_snapshot(ws, &st.job, &st.generation, None).expect("snapshot");
    mutate(ws, &snapshot.members[0], "digest");
    // The historical publication stays; a current read refuses separately.
    assert_eq!(
        p::publication(ws, &st.job, &st.generation).expect("publication"),
        recorded
    );
    raises_store(p::_verify(ws, &acceptance, &snapshot), "CHUNK_DIGEST");
    let protected = c::protected_chunks(ws, &st.job).expect("protected");
    assert!(
        snapshot
            .members
            .iter()
            .all(|m| protected.contains(&m.chunk))
    );
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_publication.py::test_r1_reads_a_publication_only_with_a_fresh_saved_read
///
/// `register_consumer(publisher, found)` with a `Publication` (ACCEPTANCE_UNKNOWN) is
/// type-enforced: the Rust parameter is a `&SavedReadAcceptance`.
#[test]
fn test_r1_reads_a_publication_only_with_a_fresh_saved_read() {
    let st = setup("s16-r1");
    let ws = &st.workspace;
    let session = ended(&st, &st.generation, &[2, 2, 1]);
    let early = s13_accept(ws, &st.job, &st.generation, Accept::default()).expect("early");
    r::register_consumer(&st.publisher, &early, &forge::op(), None).expect("register");
    publish(
        ws,
        &st.job,
        &st.publisher,
        &st.generation,
        session.attempt(),
    )
    .expect("publish");
    let found =
        (p::publication(ws, &st.job, &st.generation).expect("publication")).expect("published");
    let acceptance = s13_accept(
        ws,
        &st.job,
        &st.generation,
        Accept {
            checkpoint: Some(found.checkpoint.clone()),
            extent: Some(found.extent),
            scope: Some("complete_capture"),
            ..Accept::default()
        },
    )
    .expect("accept");
    r::register_consumer(&st.publisher, &acceptance, &forge::op(), None).expect("register");
    let replay = r::open_replay(&st.publisher, &acceptance, &forge::op()).expect("open_replay");
    let (extents, end) = super::drain(&replay, 2);
    assert_eq!(extents, [(0, 2), (2, 4), (4, 5)]);
    assert_eq!(end.extent, found.extent);
    let state = r::consumer_state(ws, &early.consumer).expect("state");
    assert_eq!(
        (&state.checkpoint, state.extent),
        (&early.checkpoint, early.extent)
    );
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_publication.py::test_core_lookups_import_no_arrow_and_no_driver
///
/// The lookups run on a fresh handle as Python's child process runs them; which modules a
/// lookup imports has no Rust counterpart (Arrow and the drivers are link-time dependencies,
/// as `project_arrow_result.rs`'s module docs record).
#[test]
fn test_core_lookups_import_no_arrow_and_no_driver() {
    let st = setup("s16-lookups");
    let ws = &st.workspace;
    let session = ended(&st, &st.generation, &[1]);
    publish(
        ws,
        &st.job,
        &st.publisher,
        &st.generation,
        session.attempt(),
    )
    .expect("publish");
    let fresh = forge::open_workspace(&ws.root, &ws.identity).expect("open");
    let found = p::publication(&fresh, &st.job, &st.generation).expect("publication");
    let listed = p::publications(&fresh, &st.job).expect("publications");
    fresh.close().expect("close");
    assert_eq!((found.is_some(), listed.len()), (true, 1));
}

/// A copy of a closed workspace directory (its files and one level of subdirectories).
pub(super) fn copy_tree(source: &std::path::Path, target: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir(target).expect("copy root");
    std::fs::set_permissions(target, std::fs::Permissions::from_mode(0o700)).expect("mode");
    for item in std::fs::read_dir(source).expect("list") {
        let item = item.expect("entry");
        let to = target.join(item.file_name());
        if item.file_type().expect("type").is_dir() {
            std::fs::create_dir(&to).expect("dir");
            std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o700)).expect("mode");
            for inner in std::fs::read_dir(item.path()).expect("list") {
                let inner = inner.expect("entry");
                let file = to.join(inner.file_name());
                std::fs::write(&file, std::fs::read(inner.path()).expect("read")).expect("write");
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600))
                    .expect("mode");
            }
        } else {
            std::fs::write(&to, std::fs::read(item.path()).expect("read")).expect("write");
            std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o600)).expect("mode");
        }
    }
}

/// tests/test_jobs_publication.py::test_verifier_rejects_coordinated_publication_damage
///
/// Python points the verifier's `read` at a damaged backup of the store; here the verifier
/// opens a damaged copy of the closed workspace.
#[test]
fn test_verifier_rejects_coordinated_publication_damage() {
    let damages = [
        (
            "closing_dropped",
            "DELETE FROM closing_observation",
            "INTEGRITY",
        ),
        (
            "closing_failure",
            "UPDATE closing_observation SET failure = '[\"read\",\"OSError\"]'",
            "CLOSING_HISTORY",
        ),
        (
            "closing_rows",
            "UPDATE closing_observation SET rows = rows + 1",
            "CLOSING_HISTORY",
        ),
        (
            "operation_result",
            "UPDATE operation SET result = replace(result, '\"extent\":5', '\"extent\":4') WHERE kind = 'publish_generation'",
            "PUBLICATION_HISTORY",
        ),
        (
            "outcome_relabel",
            "UPDATE attempt_terminal SET outcome = replace(outcome, 'COMMIT_ACK', 'UNKNOWN')",
            "TERMINAL_HISTORY",
        ),
        (
            "protection_released",
            "INSERT INTO retention_release(retention, publisher_epoch, publisher_instance) SELECT retention, 1, 'pub-x' FROM publication",
            "CAPTURE_ROWS",
        ),
        (
            "publication_checkpoint",
            "UPDATE publication SET checkpoint = (SELECT identity FROM checkpoint WHERE ordinal = 1)",
            "INTEGRITY",
        ),
        (
            "publication_dropped",
            "DELETE FROM publication",
            "PUBLICATION_HISTORY",
        ),
        (
            "publication_extent",
            "UPDATE publication SET extent = extent + 1",
            "PUBLICATION_HISTORY",
        ),
    ];
    for (damage, statement, code) in damages {
        let st = setup("s16-verifier");
        let ws = &st.workspace;
        let session = ended(&st, &st.generation, &[2, 2, 1]);
        publish(
            ws,
            &st.job,
            &st.publisher,
            &st.generation,
            session.attempt(),
        )
        .expect("publish");
        verify_store(ws).expect("verify");
        st.publisher.close().expect("close");
        ws.close().expect("close");
        let root = std::path::Path::new(&ws.root);
        let copy = root.with_file_name("copy");
        copy_tree(root, &copy);
        let connection = rusqlite::Connection::open(copy.join("store.sqlite")).expect("connect");
        connection
            .execute_batch(&format!("PRAGMA foreign_keys = OFF; {statement};"))
            .expect(damage);
        drop(connection);
        let damaged =
            forge::open_workspace(copy.to_str().expect("UTF-8"), &ws.identity).expect("open");
        let verified = verify_store(&damaged);
        damaged.close().expect("close");
        match verified {
            Err(JobError::Store(e)) if e.0.starts_with(&format!("STORE_INVARIANT_{code}")) => {}
            other => panic!("{damage}: expected STORE_INVARIANT_{code}, got {other:?}"),
        }
    }
}

/// tests/test_jobs_publication.py::test_holes_staging_and_open_attempts_never_publish_complete
#[test]
fn test_holes_staging_and_open_attempts_never_publish_complete() {
    let st = setup("s16-holes");
    let (ws, job, publisher) = (&st.workspace, &st.job, &st.publisher);
    // [0, 2) and [4, 6) committed; the [2, 4) file is durable but unpublished.
    let session = ordinary(
        publisher,
        &st.generation,
        &st.binding,
        &[2, 2, 2],
        Some(&[0, 2]),
        Some(Close::default()),
    );
    let snapshot = c::checkpoint_snapshot(ws, job, &st.generation, None).expect("snapshot");
    assert_eq!(
        (snapshot.holes.clone(), snapshot.observed_end),
        (vec![(2, 4)], Some(6))
    );
    assert!(!session.session.staged().is_empty());
    assert!(
        (c::classify_files(ws).expect("classify").iter())
            .any(|(key, names)| *key == "orphans" && !names.is_empty())
    );
    // A sink holding every effect of the committed prefix closes no hole.
    let root = std::path::Path::new(&ws.root).parent().expect("scratch");
    let handle = sink(&root.join("sink"), "s15.reference", 1, 86400);
    let (_stream, delivery) = registered(ws, job, publisher, &st.generation, &handle);
    deliver(&delivery, 2);
    delivery.close();
    let sunk = effects(&handle);
    assert_eq!(sunk.iter().map(|e| e.0).collect::<Vec<_>>(), [0, 1]);
    raises_store(
        publish(ws, job, publisher, &st.generation, session.attempt()),
        "PUBLICATION_COVERAGE",
    );
    assert_eq!(effects(&handle), sunk);
    handle.close().expect("close");
    // A full last batch is not an end: without the owner's terminal, refuse.
    let g2 = another(&st, publisher);
    let open = ordinary(publisher, &g2, &st.binding, &[2, 2], None, None);
    raises_store(
        publish(ws, job, publisher, &g2, open.attempt()),
        "PUBLICATION_CLOSING_UNOBSERVED",
    );
    open.close_owner(open.session._observed.get(), Close::default());
    open.end_and_record(publisher);
    publish(ws, job, publisher, &g2, open.attempt()).expect("publish");
    assert_eq!(
        (p::publications(ws, job).expect("publications").into_iter())
            .map(|item| item.generation)
            .collect::<Vec<_>>(),
        [g2]
    );
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_publication.py::test_protection_survives_reader_release_retirement_and_publisher_change
#[test]
fn test_protection_survives_reader_release_retirement_and_publisher_change() {
    let st = setup("s16-protection");
    let (ws, job) = (&st.workspace, &st.job);
    let session = ended(&st, &st.generation, &[2, 2]);
    // A reader and a stream protect the same checkpoint independently.
    let acceptance = s13_accept(ws, job, &st.generation, Accept::default()).expect("accept");
    let consumer =
        r::register_consumer(&st.publisher, &acceptance, &forge::op(), None).expect("register");
    let root = std::path::Path::new(&ws.root).parent().expect("scratch");
    let handle = sink(&root.join("sink"), "s15.reference", 1, 86400);
    let (stream, delivery) = registered(ws, job, &st.publisher, &st.generation, &handle);
    deliver(&delivery, 4);
    delivery.close();
    publish(ws, job, &st.publisher, &st.generation, session.attempt()).expect("publish");
    let found = p::publication(ws, job, &st.generation)
        .expect("publication")
        .expect("published");
    c::release_retention(
        &st.publisher,
        &forge::text(&consumer, "retention"),
        &forge::op(),
    )
    .expect("release");
    crate::_project::project_job_delivery::retire_stream(&st.publisher, &stream, &forge::op())
        .expect("retire_stream");
    let publisher = takeover(ws, job, Some(&st.publisher));
    let protected = c::protected_chunks(ws, job).expect("protected_chunks");
    let snapshot = c::checkpoint_snapshot(ws, job, &st.generation, None).expect("snapshot");
    assert!(
        snapshot
            .members
            .iter()
            .all(|m| protected.contains(&m.chunk))
    );
    assert!(!released(ws, &found.retention));
    raises_store(
        c::release_retention(&publisher, &found.retention, &forge::op()),
        "RETENTION_PUBLISHED",
    );
    handle.close().expect("close");
    verify_store(ws).expect("verify");
}

/// tests/test_jobs_publication.py::test_s15_effects_and_sink_state_stay_separate_from_publication
#[test]
fn test_s15_effects_and_sink_state_stay_separate_from_publication() {
    use crate::_project::project_job_delivery as d;
    let st = setup("s16-sink-separate");
    let (ws, job, publisher) = (&st.workspace, &st.job, &st.publisher);
    // Early provisional effects, then the source fails: publication refused.
    let failed = ordinary(publisher, &st.generation, &st.binding, &[2, 2], None, None);
    let root = std::path::Path::new(&ws.root).parent().expect("scratch");
    let handle = sink(&root.join("sink"), "s15.reference", 1, 86400);
    let (_stream, delivery) = registered(ws, job, publisher, &st.generation, &handle);
    deliver(&delivery, 2);
    delivery.close();
    failed.close_owner(
        failed.session._observed.get(),
        Close {
            source: "FAILED",
            delivery: "FAILED",
            transaction: "ROLLBACK_ACK",
            primary: Some(("read", "OperationalError")),
            ..Close::default()
        },
    );
    failed.end_and_record(publisher);
    let sunk = effects(&handle);
    raises_store(
        publish(ws, job, publisher, &st.generation, failed.attempt()),
        "PUBLICATION_SOURCE",
    );
    assert_eq!(effects(&handle), sunk);
    assert_eq!(sunk.len(), 4);
    // A complete local publication beside an unresolved stream on another generation.
    let g2 = another(&st, publisher);
    let done = ended(&st, &g2, &[2, 2, 1]);
    let other = sink(&root.join("sink2"), "s16.other", 1, 86400);
    let (stream2, delivery2) = registered(ws, job, publisher, &g2, &other);
    let issued = match delivery2.next(2, &forge::op()).expect("next") {
        crate::py::IssuedOrWaiting::Issued(item) => item,
        crate::py::IssuedOrWaiting::Waiting(waiting) => panic!("waiting: {waiting:?}"),
    };
    delivery2.send(&issued).expect("send"); // replies received, never confirmed locally
    let before = (
        d::stream_state(ws, &stream2).expect("state"),
        effects(&other),
    );
    let acks = rows(ws, "SELECT count(*) FROM acknowledgement", &[]);
    publish(ws, job, publisher, &g2, done.attempt()).expect("publish");
    assert_eq!(
        (
            d::stream_state(ws, &stream2).expect("state"),
            effects(&other)
        ),
        before
    );
    assert_eq!(
        (before.0.unresolved.clone(), before.0.position),
        (vec![(0, 2)], 0)
    );
    assert_eq!(rows(ws, "SELECT count(*) FROM acknowledgement", &[]), acks);
    delivery2.close();
    for item in [&handle, &other] {
        item.close().expect("close");
    }
    verify_store(ws).expect("verify");
}

/// The `recovered` fixture: SYNTHETIC_OPEN_OWNER and a v6 store of the refined template.
fn recovered(tag: &str) -> forge::Store {
    r2::synthetic();
    r2::store(tag, w::FORMAT_V6)
}

/// `publish_r2(x, closing)`: `probe.publish` with the refined build's trust and values.
fn publish_r2(
    st: &forge::Store,
    publisher: &Arc<s::Publisher>,
    closing: &str,
) -> JobResult<(p::PreparedPublication, String, s::OperationResult)> {
    let refined = r2::refined();
    let o = PubAccept {
        values: Some(refined.values.clone()),
        trust: Some(&refined.built),
        ..PubAccept::default()
    };
    let acceptance = accept_with(&st.workspace, &st.job, &st.generation, closing, o)?;
    let prepared = p::prepare_publication(publisher, &acceptance, &forge::op())?;
    let operation = forge::op();
    let result = p::publish_generation(publisher, &prepared, &operation)?;
    Ok((prepared, operation, result))
}

/// `continue_from(x, sizes, **close)`: takeover, a fresh recovery acceptance, a continuation
/// driven over `sizes` pages and its normal end with a recorded closing observation
/// (`probe.finish_continuation`). Returns the session, its owner, the end and the new publisher.
fn continue_from(
    st: &forge::Store,
    previous: &s::Publisher,
    sizes: &[i64],
    close: Close,
) -> (
    crate::_project::project_job_extraction::ContinuationSession,
    Rc<RefCell<Synthetic>>,
    s::OperationResult,
    Arc<s::Publisher>,
) {
    let (fresh, acceptance, attempt) = r2::recover(st, Some(previous));
    let owner = r2::r2_owner(&acceptance.binding, None);
    let session = r2::begin(&fresh, &acceptance, &attempt, &owner).expect("begin_continuation");
    r2::drive(&session, &owner, sizes, true);
    let eof = close.source == "EOF";
    owner.borrow_mut().close_owner(session.observed(), close);
    *session._terminal.borrow_mut() = eof.then(|| "EOF".to_owned());
    let staged = (session._close_stream(fresh.r#use().expect("use"))).expect("_close_stream");
    if session.ready() && !session.reconciled() {
        session.reconcile(&forge::op()).expect("reconcile");
    }
    for item in staged.unwrap_or_default() {
        session.publish(&item, &forge::op()).expect("publish");
    }
    let ended = session.end(&forge::op()).expect("end");
    s::record_attempt(&fresh, &session.attempt, &*owner.borrow(), &forge::op())
        .expect("record_attempt");
    (session, owner, ended, fresh)
}

/// A JSON text's member (`json.loads(text)[name]`).
fn member_of(text: &str, name: &str) -> Option<Json> {
    let value = pyvalue::json_read::loads(&text.into(), &mut Default::default()).expect("JSON");
    forge::field(&value, name).cloned()
}

/// tests/test_jobs_publication.py::test_r2_publication_binds_the_reconciled_closing_attempt
#[test]
fn test_r2_publication_binds_the_reconciled_closing_attempt() {
    let st = recovered("r2-binds");
    let (original, _, _) = r2::extract(&st, &[2, 2, 2], Some(&[0, 2]), false, None);
    let identity = original.attempt.identity.clone();
    // Before R2: the only attempt is open (crashed), then INTERRUPTED: refused.
    raises_store(
        publish_r2(&st, &st.publisher, &identity),
        "PUBLICATION_CLOSING_UNOBSERVED",
    );
    let (session, _owner, ended, publisher) =
        continue_from(&st, &st.publisher, &[3, 3, 3], Close::default());
    let history = rows(&st.workspace, "SELECT * FROM attempt_terminal", &[]);
    let closing = session.attempt.identity.clone();
    let old_terminal = rows(
        &st.workspace,
        "SELECT * FROM attempt_terminal WHERE attempt = ?",
        &[&identity],
    );
    let rusqlite::types::Value::Text(outcome) = &old_terminal[0][3] else {
        panic!("{old_terminal:?}")
    };
    let pairs =
        pyvalue::json_read::loads(&outcome.as_str().into(), &mut Default::default()).expect("JSON");
    // `dict(json.loads(...))`: an object, or a list of pairs.
    let source = match &pairs {
        Json::Array(pairs) => (pairs.iter()).find_map(|pair| match pair {
            Json::Array(kv) if kv[0] == forge::str_json("source") => Some(kv[1].clone()),
            _ => None,
        }),
        object => forge::field(object, "source").cloned(),
    };
    assert_eq!(source, Some(forge::str_json("UNKNOWN")));
    raises_store(
        publish_r2(&st, &publisher, &identity),
        "PUBLICATION_CLOSING_UNOBSERVED",
    );
    let (_prepared, _operation, result) = publish_r2(&st, &publisher, &closing).expect("publish");
    let found = p::publication(&st.workspace, &st.job, &st.generation)
        .expect("publication")
        .expect("published");
    assert_eq!(found.closing, closing);
    assert_eq!(
        Some(found.checkpoint.as_str()),
        ended.get("checkpoint").ok().and_then(|v| match v {
            Json::Str(s) => s.as_str(),
            _ => None,
        })
    );
    assert_eq!(found.extent, 9);
    assert_eq!(
        member_of(&found.descriptor, "basis"),
        Some(forge::str_json("CONTINUATION"))
    );
    assert_eq!(
        member_of(&found.descriptor, "coordinates"),
        Some(forge::str_json("pietto.coordinate-atoms.v1"))
    );
    let snapshot = c::checkpoint_snapshot(&st.workspace, &st.job, &st.generation, None)
        .expect("checkpoint_snapshot");
    let producer = |stop: i64| {
        (snapshot.members.iter())
            .find(|m| m.stop == stop)
            .map(|m| m.attempt.clone())
            .expect("a member")
    };
    assert_eq!((producer(2), producer(6)), (identity.clone(), identity));
    for stop in [3, 4, 9] {
        assert_eq!(producer(stop), closing);
    }
    // Old history is byte-identical: the INTERRUPTED UNKNOWN stays UNKNOWN.
    assert_eq!(
        rows(&st.workspace, "SELECT * FROM attempt_terminal", &[]),
        history
    );
    assert_eq!(forge::int(&result, "extent"), 9);
    verify_store(&st.workspace).expect("verify");
}

/// tests/test_jobs_publication.py::test_r2_without_continuation_uses_the_original_capture
#[test]
fn test_r2_without_continuation_uses_the_original_capture() {
    let st = recovered("r2-original");
    let (session, owner, _) = r2::extract(&st, &[2, 1], None, false, None);
    owner
        .borrow_mut()
        .close_owner(session.observed(), Close::default());
    session.end(&forge::op()).expect("end");
    s::record_attempt(
        &st.publisher,
        &session.attempt,
        &*owner.borrow(),
        &forge::op(),
    )
    .expect("record_attempt");
    publish_r2(&st, &st.publisher, &session.attempt.identity).expect("publish");
    let found = p::publication(&st.workspace, &st.job, &st.generation)
        .expect("publication")
        .expect("published");
    assert_eq!(
        member_of(&found.descriptor, "basis"),
        Some(forge::str_json("CAPTURE"))
    );
    verify_store(&st.workspace).expect("verify");
}

/// tests/test_jobs_publication.py::test_r2_incomplete_unrelated_and_changed_basis_refuse
#[test]
fn test_r2_incomplete_unrelated_and_changed_basis_refuse() {
    let st = recovered("r2-refuse");
    r2::extract(&st, &[2, 2], None, false, None);
    // An incomplete re-enumeration: the continuation ended early.
    let early = Close {
        source: "EARLY_CLOSE",
        delivery: "INCOMPLETE",
        ..Close::default()
    };
    let (session, _, ended, publisher) = continue_from(&st, &st.publisher, &[3], early);
    assert!(!matches!(ended.get("checkpoint"), Ok(Json::Str(_))));
    raises_store(
        publish_r2(&st, &publisher, &session.attempt.identity),
        "PUBLICATION_SOURCE",
    );
    // An unrelated later success (another generation's attempt) is no basis.
    let other = forge::generation(&publisher, &st.record, &st.binding);
    let (foreign, owner, _) =
        r2::extract_in(&publisher, &other, &st.binding, &[1], None, false, None);
    owner
        .borrow_mut()
        .close_owner(foreign.observed(), Close::default());
    foreign.end(&forge::op()).expect("end");
    s::record_attempt(&publisher, &foreign.attempt, &*owner.borrow(), &forge::op())
        .expect("record_attempt");
    raises_store(
        publish_r2(&st, &publisher, &foreign.attempt.identity),
        "PUBLICATION_BASIS",
    );
    // A complete continuation now succeeds; a changed stored specification (injected edit)
    // refuses any new acceptance.
    let (complete, _, _, publisher) = continue_from(&st, &publisher, &[3, 3], Close::default());
    super::raw_edit(
        &st.workspace.root,
        "UPDATE extraction SET specification = replace(specification, 'stable', 'serializable') WHERE generation = ?",
        &[&st.generation],
    );
    raises_store(
        publish_r2(&st, &publisher, &complete.attempt.identity),
        "EXTRACTION_SPECIFICATION",
    );
    assert!(
        p::publication(&st.workspace, &st.job, &st.generation)
            .expect("publication")
            .is_none()
    );
}
