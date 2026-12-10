//! `tests/test_jobs_publication_histories.py` (base `c32efdd`): S16 publication histories
//! across processes over a v6 workspace. The capture is real: its owner is the never-connected
//! PostgreSQL owner behind the `forge_seam` controlled source (real Arrow chunks, then its EOF
//! and acknowledged COMMIT), where Python stages ARROW_FREE_STORAGE_STEP frames, closes the
//! owner synthetically and patches `_verify`. Children are this test binary run again
//! (`children::forge_child`).

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_results::_project::project_arrow_result::Value as Row;
use pyvalue::PyStr;

use super::children::{self, Config, barrier, emitted, finish, until};
use super::forge::{self, raises_store, verify_store};
use crate::_project::project_job_capture as c;
use crate::_project::project_job_publication as p;
use crate::_project::project_job_store as s;
use crate::_project::project_job_workspace as w;

/// The database `forge::pg_owner` names; this binary submits no runtime unit to it, so its
/// control reaches only the owners these tests wrap.
const DATABASE: &str = "phase66";

/// A child registration as `(key, value)` pairs (`probe.child_config`).
type Registration = Vec<(&'static str, String)>;

/// `ready(tmp_path, built)`: a v6 store whose generation is complete and closed (not yet
/// published); the parent then releases its own publisher and handle. The capture is
/// `probe.ordinary(publisher, generation, binding, [2, 2, 1])`.
fn ready(tag: &str) -> Option<(Registration, PathBuf)> {
    let root = forge::scratch(tag);
    if !forge::qualified(&root) {
        return None;
    }
    let values = [PyValue::Int(1.into())];
    let store = forge::store(
        &root.join("workspace"),
        &forge::small().template,
        &values,
        w::FORMAT_V6,
    );
    let row = |id: i64| Row::Tuple(vec![Row::Int(id.into()), Row::Int((id + 1).into())]);
    let batches = vec![vec![row(2), row(3)], vec![row(4), row(5)], vec![row(6)]];
    crate::_project::forge_seam::control(DATABASE, batches);
    let attempt = s::open_attempt(
        &store.publisher,
        &store.generation,
        &store.binding,
        &forge::op(),
    )
    .expect("open_attempt");
    let owner = Rc::try_unwrap(forge::pg_owner(&store.binding, 2)).ok();
    let owner = crate::_project::forge_seam::controlled(owner.expect("one owner").into_inner());
    let session = c::begin_capture(&store.publisher, &Arc::new(attempt), &owner, &forge::op())
        .expect("begin_capture");
    let staged: Vec<_> = (0..3)
        .map(|_| session.stage().expect("stage").expect("a chunk"))
        .collect();
    for item in &staged {
        session.publish(item, &forge::op()).expect("publish");
    }
    // The source's end: its EOF and acknowledged COMMIT close the owner.
    assert!(session.stage().expect("stage").is_none());
    session.end(&forge::op()).expect("end");
    {
        let owner = session.owner.borrow();
        s::record_attempt(&store.publisher, &session.attempt, &*owner, &forge::op())
            .expect("record_attempt");
    }
    let snapshot = c::checkpoint_snapshot(&store.workspace, &store.job, &store.generation, None)
        .expect("snapshot");
    let mut config = children::registered(&store);
    config.extend([
        ("closing", session.attempt.identity.clone()),
        ("checkpoint", snapshot.checkpoint.expect("a checkpoint")),
    ]);
    store.publisher.close().expect("close");
    store.workspace.close().expect("close");
    Some((config, root))
}

/// The registration as the child reads it.
fn config_of(registration: &Registration) -> Config {
    (registration.iter())
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

/// `probe.child(program, config)`.
fn spawn(program: &str, registration: &Registration, root: &Path) -> children::Child {
    let pairs: Vec<(&str, &str)> = (registration.iter())
        .map(|(k, v)| (*k, v.as_str()))
        .collect();
    children::child(program, &pairs, root)
}

/// `fresh(config)`.
fn fresh(config: &Config) -> Arc<w::Workspace> {
    assert!(forge::qualified(Path::new(&config["workspace"])));
    forge::open_workspace(&config["workspace"], &config["identity"]).expect("open_workspace")
}

/// The child's `acceptance(workspace)` (`purpose` is the caller's).
fn acceptance(
    workspace: &w::Workspace,
    config: &Config,
    purpose: &str,
) -> Arc<p::PublicationAcceptance> {
    let built = &forge::small().built;
    p::accept_publication(
        workspace,
        &config["job"],
        &config["generation"],
        &config["checkpoint"],
        &config["closing"],
        &PyStr::from(purpose),
        "postgres_rows",
        "stable",
        &[PyValue::Int(1.into())],
        &config["pin"],
        &config["producer"],
        &built.compatibility,
        600,
        None,
        forge::supported(),
    )
    .expect("accept_publication")
}

/// The child's `attach()`: a workspace and a claimed publisher.
fn attach(config: &Config) -> (Arc<w::Workspace>, Arc<s::Publisher>) {
    let workspace = fresh(config);
    let publisher = s::claim_publisher(&workspace, &config["job"], &s::new_operation());
    (workspace, publisher.expect("claim_publisher"))
}

/// `[found.checkpoint, found.extent, found.members, found.retention, operation]`, as one
/// comparable text.
fn fresh_view(found: &p::Publication, operation: &str) -> String {
    format!(
        "{:?}",
        (
            &found.checkpoint,
            found.extent,
            found.members,
            &found.retention,
            operation
        )
    )
}

/// `json.dumps(text)` for the texts these children emit.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The child's `PUBLISH` program.
pub(super) fn publish_child(config: &Config) {
    let (workspace, publisher) = attach(config);
    let accepted = acceptance(&workspace, config, "s16-child");
    let prepared = p::prepare_publication(&publisher, &accepted, &s::new_operation())
        .expect("prepare_publication");
    let result = p::publish_generation(&publisher, &prepared, &config["operation"])
        .expect("publish_generation");
    let observation = result.observation;
    // `last(finish(child))`: the parent skips the test harness's own lines up to here.
    barrier("emit");
    barrier(&format!(
        "{{\"observation\": {}, \"retention\": {}}}",
        quoted(&observation),
        quoted(&prepared.retention)
    ));
}

/// The child's `CLAIM` program (with `cancel`, the claimed publisher cancels the job).
pub(super) fn claim_child(config: &Config) {
    let workspace = fresh(config);
    barrier("emit");
    match s::claim_publisher(&workspace, &config["job"], &s::new_operation()) {
        Err(w::JobError::Store(error)) => barrier(&format!("{{\"claim\": {}}}", quoted(&error.0))),
        Err(other) => panic!("{other:?}"),
        Ok(publisher) => {
            if config.contains_key("cancel") {
                s::cancel_job(&publisher, &s::new_operation()).expect("cancel_job");
            }
            let epoch = publisher.epoch;
            barrier(&format!("{{\"claim\": \"CLAIMED\", \"epoch\": {epoch}}}"));
        }
    }
}

/// The child's `READER` program: a read transaction that holds its snapshot across the
/// parent's publication, then a fresh read.
pub(super) fn reader_child(config: &Config) {
    let workspace = fresh(config);
    let count = |connection: &rusqlite::Connection| -> i64 {
        (connection.query_row("SELECT count(*) FROM publication", [], |r| r.get(0))).expect("count")
    };
    let (before, held) = {
        let connection = workspace.r#use().expect("use");
        connection.execute_batch("BEGIN").expect("BEGIN");
        let before = count(&connection);
        barrier("snapshot");
        let deadline = Instant::now() + Duration::from_secs(120);
        while !Path::new(&config["go"]).exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let held = count(&connection);
        connection.execute_batch("COMMIT").expect("COMMIT");
        (before, held)
    };
    let found = p::publication(&workspace, &config["job"], &config["generation"]);
    let fresh = match found.expect("publication") {
        None => "null".to_owned(),
        Some(found) => quoted(&fresh_view(&found, &found.operation)),
    };
    let protected = c::protected_chunks(&workspace, &config["job"]).expect("protected_chunks");
    let protected: Vec<String> = protected.iter().map(|chunk| quoted(chunk)).collect();
    barrier(&format!(
        "{{\"before\": {before}, \"held\": {held}, \"fresh\": {fresh}, \"protected\": [{}]}}",
        protected.join(", ")
    ));
}

/// tests/test_jobs_publication_histories.py::test_old_snapshot_sees_nothing_and_a_fresh_one_sees_everything
#[test]
fn test_old_snapshot_sees_nothing_and_a_fresh_one_sees_everything() {
    let Some((mut registration, root)) = ready("pub-old-snapshot") else {
        return;
    };
    let go = root.join("go");
    registration.push(("go", go.display().to_string()));
    let config = config_of(&registration);
    let workspace = fresh(&config);
    let publisher = s::claim_publisher(&workspace, &config["job"], &forge::op()).expect("claim");
    let reader = spawn("publication_reader", &registration, &root);
    let accepted = acceptance(&workspace, &config, "s16-parent");
    let prepared = p::prepare_publication(&publisher, &accepted, &forge::op()).expect("prepare");
    until(&reader, "snapshot");
    let operation = forge::op();
    p::publish_generation(&publisher, &prepared, &operation).expect("publish_generation");
    std::fs::File::create_new(&go).expect("go");
    let seen = emitted(&reader);
    finish(reader);
    publisher.close().expect("close");
    let found = p::publication(&workspace, &config["job"], &config["generation"]);
    let found = found.expect("publication").expect("a publication");
    // The held snapshot keeps its older view; a fresh one sees the whole record.
    let zero = Some(forge::int_json(0));
    assert_eq!(
        (
            forge::field(&seen, "before").cloned(),
            forge::field(&seen, "held").cloned()
        ),
        (zero.clone(), zero)
    );
    assert_eq!(
        forge::field(&seen, "fresh"),
        Some(&forge::str_json(&fresh_view(&found, &operation)))
    );
    let Some(pyvalue::json::Value::Array(protected)) = forge::field(&seen, "protected") else {
        panic!("{seen:?}");
    };
    let snapshot = c::checkpoint_snapshot(&workspace, &config["job"], &config["generation"], None)
        .expect("snapshot");
    for member in &snapshot.members {
        assert!(
            protected.contains(&forge::str_json(&member.chunk)),
            "{}",
            member.chunk
        );
    }
    workspace.close().expect("close");
}

/// tests/test_jobs_publication_histories.py::test_publish_before_cancel_across_processes
#[test]
fn test_publish_before_cancel_across_processes() {
    let Some((mut registration, root)) = ready("pub-before-cancel") else {
        return;
    };
    let operation = forge::op();
    registration.push(("operation", operation.clone()));
    let publish = spawn("publication_publish", &registration, &root);
    until(&publish, "emit");
    let published = emitted(&publish);
    finish(publish);
    assert_eq!(
        forge::field(&published, "observation"),
        Some(&forge::str_json("COMMITTED_THIS_CALL"))
    );
    let mut cancel = registration.clone();
    cancel.push(("cancel", "True".to_owned()));
    let claim = spawn("publication_claim", &cancel, &root);
    until(&claim, "emit");
    let cancelled = emitted(&claim);
    finish(claim);
    assert_eq!(
        forge::field(&cancelled, "claim"),
        Some(&forge::str_json("CLAIMED"))
    );
    let config = config_of(&registration);
    let workspace = fresh(&config);
    let found = p::publication(&workspace, &config["job"], &config["generation"]);
    let found = found.expect("publication").expect("a publication");
    assert_eq!(found.operation, operation);
    assert_eq!(
        forge::field(&published, "retention"),
        Some(&forge::str_json(&found.retention))
    );
    let record = s::job_record(&workspace, &config["job"]).expect("job_record");
    assert_eq!(record.state, "CANCELLED");
    let publisher = s::claim_publisher(&workspace, &config["job"], &forge::op()).expect("claim");
    raises_store(
        c::release_retention(&publisher, &found.retention, &forge::op()),
        "RETENTION_PUBLISHED",
    );
    publisher.close().expect("close");
    let protected = c::protected_chunks(&workspace, &config["job"]).expect("protected_chunks");
    let snapshot = c::checkpoint_snapshot(&workspace, &config["job"], &config["generation"], None)
        .expect("snapshot");
    for member in &snapshot.members {
        assert!(protected.contains(&member.chunk), "{}", member.chunk);
    }
    verify_store(&workspace).expect("verify_store");
    workspace.close().expect("close");
}
