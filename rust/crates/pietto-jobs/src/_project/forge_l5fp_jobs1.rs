//! L5 forge ports of lane l5fp-jobs1 (`test_jobs_{collection,delivery,publication,recovery,
//! saved_replay_histories}.py`, base `c32efdd`): compiled only under `cargo test`, in-crate
//! because nearly every test reaches a private runtime field (`_observed`, `_staged`, `_pid`)
//! or a test-only seam (`COMMIT_FAULT`, the `cut` hooks). The builders are the jobs group's
//! (`tests/forge/`, included by path; the crate is `jobs` to it); this lane's own helpers sit
//! here. One submodule per Python file; each test's first doc line names its Python original.
//!
//! Saved inputs are real checked Arrow captures: the owner is a real compiled
//! `PostgresExecution` that never connects, behind `owner::Synthetic` (its service read returns
//! fixed rows, as `forge_seam::Controlled`'s does), so replay and publication run their real
//! `_rebatch` and `_verify` where Python's tests install ARROW_FREE_REPLAY_STEP and
//! ARROW_FREE_MEMBER_CHECK. Positions, extents and stored facts are the same.

use pietto_exec::_project::project_execution::Verify;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use pietto_exec::_project::project_execution as ex;
use pietto_exec::_project::project_execution_postgres::PostgresExecution;
use pietto_exec::_project::project_execution_template::ExecutionBinding;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_results::_project::project_arrow_result::Value as Row;

use crate as jobs;
use jobs::_project::project_job_capture::{self as c, CaptureOwner, CaptureSession, StagedChunk};
use jobs::_project::project_job_replay as r;
use jobs::_project::project_job_store as s;
use jobs::_project::project_job_workspace::{self as w, JobResult};
use jobs::py::DeliveryOrSavedScopeEnd;

use owner::Synthetic;

// The kit is `forge_tests`'s too, but its module is private there; this lane keeps its own.
#[allow(clippy::duplicate_mod)]
#[path = "../../tests/forge/mod.rs"]
mod forge;

mod children;
mod families;
mod owner;
mod r2;
mod test_jobs_collection;
mod test_jobs_delivery;
mod test_jobs_publication;
mod test_jobs_recovery;
mod test_jobs_saved_replay_histories;

/// `s12.stage_frame(session, rows, size=size, terminal=terminal)`: ARROW_FREE_STORAGE_STEP
/// (an opaque frame; positions advance as the checked producer step assigns them).
fn stage_frame(
    session: &CaptureSession,
    rows: i64,
    size: usize,
    terminal: Option<&str>,
) -> JobResult<Arc<StagedChunk>> {
    let workspace = session.publisher.r#use()?;
    let (start, batches) = (session._observed.get(), i64::from(rows != 0));
    session._observed.set(start + rows);
    session._batches.set(session._batches.get() + batches);
    let frame = forge::synthetic_frame(rows, size, &forge::unhex(&session.contract));
    session._materialize(workspace, &frame, start, rows, batches, None, terminal)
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

/// The small template's checked row at `position` (`renamed = id`, `other`): the values of
/// `probe.synthetic_row(position)` (ARROW_FREE_PAYLOAD_STEP), so the real `_payloads` gives
/// the same sink payload text.
fn row(position: i64) -> Row {
    Row::Tuple(vec![Row::Int((position * 10).into()), Row::None])
}

/// A capture owner (`probe.pg_owner(binding)`, batch rows 2) whose source yields one fetch of
/// `size` checked rows per entry of `sizes` (positions numbered from 0), then EOF with an
/// acknowledged COMMIT; the typed handle sets its terminal fields (`close_owner`).
fn owner(binding: &Arc<ExecutionBinding>, sizes: &[i64]) -> Rc<RefCell<Synthetic>> {
    let mut start = 0;
    let batches = (sizes.iter())
        .map(|&size| {
            let rows = (start..start + size).map(row).collect();
            start += size;
            rows
        })
        .collect();
    // `probe.pg_owner` fetches 2 rows; Python's storage step ignores it, a checked batch cannot.
    let batch_rows = sizes.iter().copied().fold(2, i64::max);
    Rc::new(RefCell::new(Synthetic::new(
        pg_owner(binding, batch_rows, "phase66"),
        batches,
    )))
}

/// The capture owner of a typed handle.
fn dyn_owner(owner: &Rc<RefCell<Synthetic>>) -> Rc<RefCell<dyn CaptureOwner>> {
    owner.clone()
}

/// `s13.store(root, template)`: a v3 workspace with one job, publisher, binding and
/// generation, the slot bound to 1.
fn s13_store(tag: &str) -> forge::Store {
    small_store(tag, w::FORMAT_V3)
}

/// `s13.capture(workspace, publisher, generation, binding, sizes, order=order, eof=eof)`:
/// checked chunks of `sizes` rows published in `order`; `eof` takes the owner's EOF and ends
/// the capture (the attempt stays open, so its remote layers stay UNKNOWN).
fn s13_capture(
    st: &forge::Store,
    sizes: &[i64],
    order: Option<&[usize]>,
    eof: bool,
) -> (CaptureSession, Vec<s::OperationResult>) {
    capture_more(st, sizes, &[], order, eof)
}

/// `s13.capture` whose source has `extra` further batches after `sizes`, which the caller
/// stages later (Python's `s12.stage_frame(session, rows)` on the open capture); `eof` needs
/// no `extra`.
fn capture_more(
    st: &forge::Store,
    sizes: &[i64],
    extra: &[i64],
    order: Option<&[usize]>,
    eof: bool,
) -> (CaptureSession, Vec<s::OperationResult>) {
    assert!(!eof || extra.is_empty(), "EOF ends the source");
    let attempt = s::open_attempt(&st.publisher, &st.generation, &st.binding, &forge::op())
        .expect("open_attempt");
    let owner = dyn_owner(&owner(&st.binding, &[sizes, extra].concat()));
    let session = c::begin_capture(&st.publisher, &Arc::new(attempt), &owner, &forge::op())
        .expect("begin_capture");
    let mut staged: Vec<_> = (sizes.iter())
        .map(|_| session.stage().expect("stage").expect("a chunk"))
        .collect();
    if eof {
        // The owner's EOF; an empty result stages its schema member here.
        staged.extend(session.stage().expect("stage EOF"));
    }
    let order: Vec<usize> = order.map_or_else(|| (0..staged.len()).collect(), <[usize]>::to_vec);
    let results = (order.iter())
        .map(|&i| session.publish(&staged[i], &forge::op()).expect("publish"))
        .collect();
    if eof {
        session.end(&forge::op()).expect("end");
    }
    (session, results)
}

/// `s13.trust(built)` and the fixed arguments of `s13.accept`; `None` fields take the
/// latest snapshot's checkpoint and frontier and a new consumer.
#[derive(Default)]
struct Accept {
    checkpoint: Option<String>,
    consumer: Option<String>,
    scope: Option<&'static str>,
    extent: Option<i64>,
}

/// `s13.accept(workspace, job, generation, built, **overrides)`.
fn s13_accept(
    workspace: &w::Workspace,
    job: &str,
    generation: &str,
    overrides: Accept,
) -> JobResult<Arc<r::SavedReadAcceptance>> {
    let snapshot = c::checkpoint_snapshot(workspace, job, generation, None)?;
    let built = &forge::small().built;
    r::accept_saved_read(
        workspace,
        job,
        generation,
        &(overrides.checkpoint)
            .or(snapshot.checkpoint)
            .expect("a checkpoint"),
        &overrides.consumer.unwrap_or_else(r::new_consumer),
        overrides.scope.unwrap_or("complete_capture"),
        overrides.extent.unwrap_or(snapshot.frontier),
        &"s13-read".into(),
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

/// `s13.issue(replay, rows)`: the next item, which must be an issued delivery.
fn issue(replay: &r::ReplaySession, rows: i64) -> Arc<r::Delivery> {
    match replay.next(rows, &forge::op()).expect("next") {
        DeliveryOrSavedScopeEnd::Delivery(item) => item,
        DeliveryOrSavedScopeEnd::SavedScopeEnd(end) => panic!("not a delivery: {end:?}"),
    }
}

/// `s13.drain(replay, rows)`: issue and acknowledge until the saved scope ends.
fn drain(replay: &r::ReplaySession, rows: i64) -> (Vec<(i64, i64)>, Arc<r::SavedScopeEnd>) {
    let mut extents = Vec::new();
    loop {
        match replay.next(rows, &forge::op()).expect("next") {
            DeliveryOrSavedScopeEnd::SavedScopeEnd(end) => return (extents, end),
            DeliveryOrSavedScopeEnd::Delivery(item) => {
                extents.push((item.start, item.stop));
                replay
                    .acknowledge(&item, &forge::op())
                    .expect("acknowledge");
            }
        }
    }
}

/// `probe.rows(workspace, sql, parameters)`: every row, every column.
fn rows(
    workspace: &w::Workspace,
    sql: &str,
    parameters: &[&dyn rusqlite::ToSql],
) -> Vec<Vec<rusqlite::types::Value>> {
    let connection = workspace.r#use().expect("use");
    let mut statement = connection.prepare(sql).expect("prepare");
    let width = statement.column_count();
    (statement.query_map(parameters, |row| {
        (0..width)
            .map(|i| row.get::<_, rusqlite::types::Value>(i))
            .collect()
    }))
    .expect("query")
    .collect::<Result<_, _>>()
    .expect("rows")
}

/// A text cell.
fn t(text: &str) -> rusqlite::types::Value {
    rusqlite::types::Value::Text(text.to_owned())
}

/// An integer cell.
fn i(value: i64) -> rusqlite::types::Value {
    rusqlite::types::Value::Integer(value)
}

/// A raw edit of the store file from another connection (`sqlite3.connect(...)`).
fn raw_edit(workspace_root: &str, sql: &str, parameters: &[&dyn rusqlite::ToSql]) {
    let connection =
        rusqlite::Connection::open(std::path::Path::new(workspace_root).join("store.sqlite"))
            .expect("connect");
    connection.execute(sql, parameters).expect("edit");
}

/// `r2.takeover(workspace, job, previous)`: a new process's publisher; the previous holder's
/// lock is gone (closed here, as process death would) and every open attempt is interrupted.
fn takeover(
    workspace: &Arc<w::Workspace>,
    job: &str,
    previous: Option<&s::Publisher>,
) -> Arc<s::Publisher> {
    if let Some(previous) = previous {
        previous.close().expect("close");
    }
    let publisher = s::claim_publisher(workspace, job, &forge::op()).expect("claim_publisher");
    for item in s::job_record(workspace, job).expect("job_record").attempts {
        if item.terminal.is_none() {
            s::interrupt_attempt(&publisher, &item.identity, &forge::op()).expect("interrupt");
        }
    }
    publisher
}

/// `probe.store(root, template, format=format)` of the small template, the slot bound to 1.
fn small_store(tag: &str, format: &str) -> forge::Store {
    let root = forge::scratch(tag).join("workspace");
    forge::store(
        &root,
        &forge::small().template,
        &[PyValue::Int(1.into())],
        format,
    )
}

/// `s.register_generation(publisher, record, binding, ...)`: a further generation.
fn another(st: &forge::Store, publisher: &s::Publisher) -> String {
    forge::generation(publisher, &st.record, &st.binding)
}
