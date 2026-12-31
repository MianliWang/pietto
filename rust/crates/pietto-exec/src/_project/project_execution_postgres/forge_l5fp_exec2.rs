//! L5 forge ports of `tests/test_execution_query_lifecycle.py` (base `c32efdd`, lane l5fp-exec2)
//! that drive the Psycopg owner: compiled only under `cargo test`. Python installed a fake
//! connection and cursor (`_pietto_execution_postgres.install`); here the owner is the real one
//! over pietto-drivers' connection to the scripted PostgreSQL server (lane l5tscripted), on the
//! request Python's `request_` fixture builds: the product artifact and `prepare_execution` with
//! `batch_rows=2` on the legacy route `""`. The fake's injected `OSError`s are the server's
//! replies here (an error reply, a value no loader reads, a failed COMMIT).
//!
//! Type-enforced halves (L5-FORGE-INDEX §4, Q1): a connection close that raises
//! (`Connection::close(&mut self)` returns `()`), and a grafted `_connection`: Python's
//! `_connection is _owned_connection` check has no Rust pair, the owner holds the one private
//! `_connection` field (module doc of `project_execution_postgres.rs`).

// The tests that drive the route to the scripted server are `unix`: the route needs the null
// character device, and Windows refuses it (`test_windows_refuses_the_route_at_the_null_device`).
// On Windows their helpers are unused.
#![cfg_attr(not(unix), allow(dead_code, unused_imports))]

use std::sync::Arc;

use arrow_array::{Array, Int64Array};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_results::_project::project_arrow_interop::ManagedBatch;

use super::{OwnerError, PostgresExecution};
use crate::_project::project_execution::{
    CompiledExecution, ExecutionFailure, ExecutionLimits, ExecutionRequest, PIN_CHECK,
    PostgresAccess, prepare_execution,
};
use crate::_project::project_execution_source::{
    AdmissionRaise, RetainedSourceRequirement, admit_postgres_source,
};
use crate::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
use crate::py::PostgresAccessOrMySQLAccess as Access;

use super::forge;
use super::scripted;

use scripted::postgres::{BOOL, Cell, INT4, INT8, Reply, Rows, Server, Session, TEXT, World};

const SESSION_SQL: &str = "SELECT current_user,current_setting('transaction_isolation'),current_setting('transaction_read_only'),current_setting('client_encoding'),current_setting('search_path'),pg_backend_pid()";
const TIMEOUT_SQL: &str = "SELECT pg_catalog.set_config('statement_timeout',$1,true)";

type Script = dyn Fn(&mut Session, &str, &[Option<String>]) -> Option<Reply> + Send + Sync;

/// The scripted server: the session reply names `pietto_query`, the statement timeout is
/// acknowledged, and `script` answers first.
fn server(script: Box<Script>) -> Server {
    let _ = PIN_CHECK.set(|_, _, _| Ok(()));
    let text = |s: &str| Cell::Text(s.to_owned());
    let session = Rows::new(
        &[
            ("current_user", TEXT),
            ("transaction_isolation", TEXT),
            ("transaction_read_only", TEXT),
            ("client_encoding", TEXT),
            ("search_path", TEXT),
            ("pg_backend_pid", INT4),
        ],
        vec![
            [
                "pietto_query",
                "repeatable read",
                "on",
                "UTF8",
                "pg_catalog",
            ]
            .map(text)
            .into_iter()
            .chain([Cell::Int(123)])
            .collect(),
        ],
    );
    let answers = vec![
        (SESSION_SQL.to_owned(), None, session),
        (
            TIMEOUT_SQL.to_owned(),
            None,
            Rows::new(&[("set_config", TEXT)], vec![vec![text("10s")]]),
        ),
    ];
    Server::start(
        |_| World {
            password: "private".to_owned(),
            answers,
        },
        // pietto-drivers deallocates its prepared statements after a ROLLBACK, as psycopg does.
        move |session, sql, params| {
            (sql == "DEALLOCATE ALL")
                .then(|| Reply::Command(sql.to_owned()))
                .or_else(|| script(session, sql, params))
        },
    )
}

/// `product.build_source(directory, "postgres")`'s artifact and its statement.
fn product() -> (Artifact, String) {
    let outcome = forge::emission(
        &forge::product_source("postgres"),
        &forge::contract("postgres", forge::LOW, forge::HIGH, None),
        ProjectSQLLiteralPolicy::PreserveLiterals,
    );
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    let artifact = forge::artifact(&outcome);
    let sql = String::from_utf8(artifact.fields().rendered().sql.clone()).expect("UTF-8");
    (artifact, sql)
}

/// The `request_` fixture on `port`: `prepare_execution(artifact, access,
/// limits=ExecutionLimits(batch_rows=2))`.
fn request_on(artifact: &Artifact, port: u16) -> Arc<ExecutionRequest> {
    let access = Access::PostgresAccess(Arc::new(PostgresAccess {
        port: i64::from(port),
        ..forge::pg("test", "private")
    }));
    let limits = ExecutionLimits {
        batch_rows: 2,
        ..ExecutionLimits::default()
    };
    let request = prepare_execution(
        artifact,
        access,
        Arc::new(limits),
        "stable",
        None,
        None,
        None,
        None,
        "",
        None,
        None,
    );
    request.unwrap_or_else(|e| panic!("{e:?}"))
}

fn owner_on(artifact: &Artifact, port: u16) -> PostgresExecution {
    PostgresExecution::new(CompiledExecution::Plain(request_on(artifact, port))).expect("owner")
}

type Row = (i64, Option<i64>);

/// The fake connection's rows: two at `2**53 + 1` with a null `other`, then `(0, 0)`, `(-1, 1)`.
const ROWS: [Row; 4] = [
    (9_007_199_254_740_993, None),
    (9_007_199_254_740_993, None),
    (0, Some(0)),
    (-1, Some(1)),
];

fn reply(cells: Vec<Vec<Cell>>) -> Reply {
    Reply::Rows(Rows::new(&[("renamed", INT8), ("other", INT8)], cells))
}

fn cells(rows: &[Row]) -> Vec<Vec<Cell>> {
    (rows.iter())
        .map(|&(id, other)| vec![Cell::Int(id), other.map_or(Cell::Null, Cell::Int)])
        .collect()
}

/// The statement `sql` answers `rows`.
fn answering(sql: String, rows: Vec<Row>) -> Box<Script> {
    Box::new(move |_, s, _| (s == sql).then(|| reply(cells(&rows))))
}

fn values(batch: &ManagedBatch) -> Vec<Row> {
    let batch = batch._batch.as_ref().expect("an open batch");
    let column = |i: usize| {
        (batch.column(i).as_any().downcast_ref::<Int64Array>()).expect("an int64 column")
    };
    let (id, other) = (column(0), column(1));
    (0..batch.num_rows())
        .map(|r| (id.value(r), (!other.is_null(r)).then(|| other.value(r))))
        .collect()
}

/// `list(stream)` inside `with stream:`: every batch's rows, or the first exception.
fn drain(owner: &mut PostgresExecution) -> Result<Vec<Row>, OwnerError> {
    owner.__enter__()?;
    let mut rows = Vec::new();
    while let Some(mut batch) = owner.__next__()? {
        rows.extend(values(&batch));
        batch.close();
    }
    Ok(rows)
}

fn phase(failure: Option<&ExecutionFailure>) -> String {
    let Some(ExecutionFailure::ExecutionFailureBase(base)) = failure else {
        panic!("no PostgreSQL primary failure: {failure:?}")
    };
    base.phase.clone()
}

/// tests/test_execution_query_lifecycle.py::test_unknown_cardinality_exact_boundary_and_empty
#[cfg(unix)] // the route needs the null character device
#[test]
fn test_unknown_cardinality_exact_boundary_and_empty() {
    if forge::rerun_clean() {
        return;
    }
    let (artifact, sql) = product();
    for rows in [ROWS.to_vec(), vec![]] {
        let server = server(answering(sql.clone(), rows.clone()));
        let mut owner = owner_on(&artifact, server.port);
        let actual = drain(&mut owner).unwrap_or_else(|e| panic!("{e:?}"));
        owner.__exit__(None);
        assert_eq!(actual, rows);
        let out = owner.outcome();
        assert_eq!(
            (
                out.source.as_str(),
                out.transaction.as_str(),
                out.delivery.as_str(),
                out.cleanup.as_str()
            ),
            ("EOF", "COMMIT_ACK", "COMPLETE", "CLOSED")
        );
        assert!(out.rows == rows.len() as i64 && owner.closed() && owner.control_joined());
        let submitted: Vec<_> = (server.statements().into_iter())
            .filter(|(s, _)| *s == sql)
            .collect();
        assert_eq!(submitted, [(sql.clone(), vec![])]);
    }
}

/// tests/test_execution_query_lifecycle.py::test_failures_are_not_eof_success
///
/// The `execute`, `read` and `commit` cases; the `cleanup` case (a connection close that
/// raises) is type-enforced (module doc).
#[cfg(unix)] // the route needs the null character device
#[test]
fn test_failures_are_not_eof_success() {
    if forge::rerun_clean() {
        return;
    }
    let (artifact, sql) = product();
    for (fail, phase_name, transaction) in [
        ("execute", "execute", "ROLLBACK_ACK"),
        ("read", "check", "ROLLBACK_ACK"),
        ("commit", "transaction", "UNKNOWN"),
    ] {
        let data = sql.clone();
        let server = server(Box::new(move |_, s, _| {
            let error = |message: &str| Reply::Error("XX000".to_owned(), message.to_owned());
            match fail {
                "execute" if s == data => Some(error("injected execute failure")),
                // The second batch meets a value no loader reads.
                "read" if s == data => {
                    let mut rows = cells(&ROWS);
                    rows[2][0] = Cell::Text("injected later read".to_owned());
                    Some(reply(rows))
                }
                "commit" if s == "COMMIT" => Some(error("injected lost commit response")),
                _ => (s == data).then(|| reply(cells(&ROWS))),
            }
        }));
        let mut owner = owner_on(&artifact, server.port);
        let error = drain(&mut owner).expect_err("a failure");
        owner.__exit__(Some(&error));
        let out = owner.outcome();
        assert_eq!(
            (
                phase(out.primary.as_ref()).as_str(),
                out.transaction.as_str(),
                out.delivery.as_str()
            ),
            (phase_name, transaction, "FAILED"),
            "{fail}: {error:?}"
        );
        assert!(owner.closed() && owner.control_joined());
        if fail == "commit" {
            // A failed end of result surfaces as this one wrapper.
            let raised = forge::raised(Err::<(), _>(error));
            forge::check_raised(&raised, &["ExecutionError"], "^EXECUTION_FINALIZATION$");
        }
    }
}

/// tests/test_execution_query_lifecycle.py::test_early_close_consumer_failure_and_late_cancel
#[cfg(unix)] // the route needs the null character device
#[test]
fn test_early_close_consumer_failure_and_late_cancel() {
    if forge::rerun_clean() {
        return;
    }
    let (artifact, sql) = product();
    let server = server(answering(sql, ROWS.to_vec()));
    let mut owner = owner_on(&artifact, server.port);
    owner.__enter__().expect("open");
    owner.__next__().expect("a batch").expect("rows").close();
    owner.__exit__(None);
    let out = owner.outcome();
    assert_eq!(
        (
            out.source.as_str(),
            out.delivery.as_str(),
            out.transaction.as_str()
        ),
        ("EARLY_CLOSE", "INCOMPLETE", "ROLLBACK_ACK")
    );
    let late = owner.cancel(false);
    assert_eq!(
        (late.requested, late.sent, late.observed, late.late),
        (false, false, false, true)
    );
    let mut failed = owner_on(&artifact, server.port);
    failed.__enter__().expect("open");
    failed.__next__().expect("a batch").expect("rows").close();
    let consumer = Raised::new("RuntimeError", "injected consumer failure");
    failed.__exit__(Some(&OwnerError::Raised(consumer)));
    let outcome = failed.outcome();
    assert_eq!(phase(outcome.primary.as_ref()), "consumer");
    assert_eq!(outcome.delivery, "FAILED");
}

/// tests/test_execution_query_lifecycle.py::test_precancel_foreign_root_bad_strength_and_changed_request_refuse
///
/// Python's in-place `object.__setattr__(request_.limits, "max_rows", 100)` reaches the owner
/// through the request it shares; Rust's `ExecutionLimits` behind `Arc` has no interior
/// mutability, so the same change is the owner's public `request` replaced by a copy with
/// `max_rows=100`.
#[cfg(unix)] // the route needs the null character device
#[test]
fn test_precancel_foreign_root_bad_strength_and_changed_request_refuse() {
    if forge::rerun_clean() {
        return;
    }
    let (artifact, sql) = product();
    let server = server(answering(sql.clone(), ROWS.to_vec()));
    let request = request_on(&artifact, server.port);
    let mut stream =
        PostgresExecution::new(CompiledExecution::Plain(request.clone())).expect("owner");
    stream.cancel(false);
    forge::check_raised(&forge::raised(stream.open()), &["ExecutionError"], "");
    assert!(server.logins().is_empty() && stream.control_joined());
    let refused = |changed: ExecutionRequest| {
        forge::raised(PostgresExecution::new(CompiledExecution::Plain(Arc::new(
            changed,
        ))))
    };
    let mut isolated = forge::copy_request(&request);
    isolated.isolation = "read committed".to_owned();
    forge::check_raised(&refused(isolated), &["ExecutionError"], "ISOLATION");
    let (other, _) = product();
    let mut foreign = forge::copy_request(&request);
    foreign.artifact = request_on(&other, server.port).artifact.clone();
    forge::check_raised(
        &refused(foreign),
        &["ExecutionError", "ResultError", "ValueError"],
        "",
    );
    let mut unbounded = forge::copy_request(&request);
    unbounded.limits = Arc::new(ExecutionLimits {
        seconds: 1e308,
        ..(*request.limits).clone()
    });
    forge::check_raised(&refused(unbounded), &["ExecutionError"], "LIMITS");
    let mut stream =
        PostgresExecution::new(CompiledExecution::Plain(request.clone())).expect("owner");
    stream.open().expect("open");
    let mut changed = forge::copy_request(&request);
    changed.limits = Arc::new(ExecutionLimits {
        max_rows: 100,
        ..(*request.limits).clone()
    });
    stream.request = Arc::new(changed);
    forge::check_raised(
        &forge::raised(stream.__next__()),
        &["ExecutionError"],
        "CHANGED",
    );
    assert!(!server.sql().contains(&sql) && stream.closed());
}

/// tests/test_execution_query_lifecycle.py::test_explicit_access_refuses_ambient_libpq_redirect
///
/// The variable is set only in a child run of this one test (the test binary re-executed), as
/// Python's `monkeypatch.setenv` scopes it to the test: no login reaches the server.
#[test]
fn test_explicit_access_refuses_ambient_libpq_redirect() {
    const CHILD: &str = "PIETTO_FORGE_L5FP_EXEC2_AMBIENT";
    if std::env::var_os(CHILD).is_none() {
        let module = module_path!().split_once("::").expect("a crate path").1;
        let status = std::process::Command::new(std::env::current_exe().expect("the test binary"))
            .args([
                "--exact",
                &format!("{module}::test_explicit_access_refuses_ambient_libpq_redirect"),
                "--test-threads=1",
            ])
            .env(CHILD, "1")
            .env("PGHOSTADDR", "192.0.2.1")
            .status()
            .expect("the child run");
        assert!(status.success());
        return;
    }
    assert_eq!(std::env::var("PGHOSTADDR").as_deref(), Ok("192.0.2.1"));
    let (artifact, _) = product();
    let server = server(Box::new(|_, _, _| None));
    let mut stream = owner_on(&artifact, server.port);
    let refused = forge::raised(stream.open());
    forge::check_raised(&refused, &["ExecutionError"], "AMBIENT_CONNECTION");
    assert!(server.logins().is_empty());
}

/// Windows has no null character device, which the route names in libpq's TLS file options:
/// there `open` refuses `EXECUTION_NULL_DEVICE` before any login, as 0.2.3's
/// `Path("/dev/null").stat()` does. This crate's tests that drive the route to the scripted
/// server run where the device exists (`unix`).
#[cfg(windows)]
#[test]
fn test_windows_refuses_the_route_at_the_null_device() {
    if forge::rerun_clean() {
        return;
    }
    let (artifact, _) = product();
    let server = server(Box::new(|_, _, _| None));
    let mut stream = owner_on(&artifact, server.port);
    let refused = forge::raised(stream.open());
    forge::check_raised(&refused, &["ExecutionError"], "^EXECUTION_NULL_DEVICE$");
    assert!(server.logins().is_empty());
}

/// tests/test_execution_query_lifecycle.py::test_registry_boolean_and_extra_rows_cannot_admit_source
///
/// The registry reply is the server's: a boolean `active`, then two rows; the first statement
/// is the registry's `... LIMIT 2` and nothing follows it.
#[cfg(unix)] // the route needs the null character device
#[test]
fn test_registry_boolean_and_extra_rows_cannot_admit_source() {
    if forge::rerun_clean() {
        return;
    }
    let (artifact, _) = product();
    let source = artifact.fields().sources()[0].clone();
    let requirement = Arc::new(RetainedSourceRequirement {
        source,
        provider: "p".to_owned(),
        version: "v".to_owned(),
        revision: "r".to_owned(),
        registry_namespace: "public".to_owned(),
        registry_name: "versions".to_owned(),
        definition: "view".to_owned(),
        token_columns: vec!["id".to_owned()],
        role: "pietto_query".to_owned(),
        provider_guarantee: "retained complete domain".to_owned(),
    });
    let text = |s: &str| Cell::Text(s.to_owned());
    for (active, rows) in [
        (
            BOOL,
            vec![vec![text("p"), text("v"), Cell::Bool(true), text("r")]],
        ),
        (
            INT4,
            vec![vec![text("p"), text("v"), Cell::Int(1), text("r")]; 2],
        ),
    ] {
        let server = server(Box::new(move |_, sql, _| {
            sql.ends_with("LIMIT 2").then(|| {
                let columns = [
                    ("provider", TEXT),
                    ("version_tag", TEXT),
                    ("active", active),
                    ("revision", TEXT),
                ];
                Reply::Rows(Rows::new(&columns, rows.clone()))
            })
        }));
        let mut connection =
            super::_connect(&request_on(&artifact, server.port), || false).expect("a session");
        let refused = admit_postgres_source(&mut connection, &requirement, "pietto_query", 1);
        let Err(AdmissionRaise::Raised(raised)) = refused else {
            panic!("not refused by a check: {refused:?}")
        };
        forge::check_raised(&raised, &["SourceAdmissionError"], "VERSION_OR_RETENTION");
        let statements = server.sql();
        assert!(
            statements.last().is_some_and(|s| s.ends_with("LIMIT 2")),
            "{statements:#?}"
        );
        connection.close();
    }
}

/// tests/test_execution_query_lifecycle.py::test_injected_post_buffer_read_cancel_preserves_incomplete
///
/// inject (fault): Python's `Cursor.fetchmany` replacement is pietto-exec's `forge-hooks` seam
/// `Cursor.fetchmany` in `_read`: after the first batch it requests the cancel and answers the
/// server's cancel reply (`57014`, "canceling statement due to user request").
#[cfg(unix)] // the route needs the null character device
#[test]
fn test_injected_post_buffer_read_cancel_preserves_incomplete() {
    if forge::rerun_clean() {
        return;
    }
    use pietto_drivers::postgres::errors::PgError;
    use pietto_emit::_project::forge_hooks::patch;

    fn fail(stream: &PostgresExecution, _size: usize) -> Option<PgError> {
        // `cursor.position`: the rows this attempt has read.
        if stream.outcome().rows == 0 {
            return None;
        }
        stream.cancel(false);
        Some(PgError {
            class: "Canceled",
            sqlstate: Some("57014".to_owned()),
            message: "canceling statement due to user request".to_owned(),
        })
    }

    let (artifact, sql) = product();
    let server = server(answering(sql, ROWS.to_vec()));
    let mut stream = owner_on(&artifact, server.port);
    stream.__enter__().expect("open");
    stream.__next__().expect("a batch").expect("rows").close();
    let raised = {
        let _patch = patch::<super::FetchFault>("Cursor.fetchmany", fail);
        stream
            .__next__()
            .map(|_| ())
            .expect_err("the injected cancel")
    };
    // `pytest.raises(Canceled)`: the driver's own exception reaches the caller unchanged.
    assert!(
        matches!(&raised, OwnerError::Driver(e) if e.class == "Canceled"),
        "{raised:?}"
    );
    stream.__exit__(None);
    let out = stream.outcome();
    assert!(
        out.source == "FAILED" && out.delivery == "FAILED" && out.rows == 2,
        "{out:?}"
    );
    assert!(
        out.cancel_requested && !out.cancel_sent && out.cancel_observed,
        "{out:?}"
    );
    assert!(stream.closed() && stream.control_joined());
}

/// tests/test_execution_adbc.py::test_computed_general_request_and_control_after_payload
///
/// inject (spy): Python's `ExecutionPayloads` replacement is pietto-exec's `forge-hooks` seam
/// `ExecutionPayloads.accept` in `_next`: right after the real accept it cancels, or moves
/// `_started` back by `limits.seconds + 1`; `ManagedBatch.close` records the refused batch's
/// close (`closed == [True]`). The artifact is `build(.., "T_row_direct", "query_bind")` (the
/// corpus fixture, `bind_safe_literals`) with `prepare_output`'s general output; the server
/// answers the statement with one row in the output's column types. `close_fails=True` is
/// type-enforced: `ManagedBatch::close(&mut self)` returns `()`, so no cleanup failure exists.
#[cfg(unix)] // the route needs the null character device
#[test]
fn test_computed_general_request_and_control_after_payload() {
    if forge::rerun_clean() {
        return;
    }
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::time::Duration;

    use pietto_emit::_project::forge_hooks::patch;
    use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
    use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
    use pietto_results::_project::project_result_output::{Column, prepare_output};
    use pyvalue::json::Value as Json;

    use super::{AcceptSpy, CloseSpy};
    use crate::_project::project_execution::execution_arguments;
    use scripted::postgres::INT2;

    thread_local!(static CLOSED: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) });
    fn cancel(stream: &mut PostgresExecution) {
        stream.cancel(false);
    }
    fn deadline(stream: &mut PostgresExecution) {
        let back = Duration::from_secs_f64(stream.request.limits.seconds + 1.0);
        let started = stream._started.expect("a started attempt");
        stream._started = Some(started.checked_sub(back).expect("an earlier instant"));
    }
    fn closed(batch: &ManagedBatch) {
        CLOSED.with(|c| c.borrow_mut().push(batch._closed));
    }

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus/project/T_row_direct/query_bind/postgres");
    let Ok(context) = _prepare_emission_context(&dir, &"contract.json".into()) else {
        panic!("no emission context")
    };
    let owner = (context.owners.iter())
        .find(|o| o.identity.declared_name == "result")
        .expect("a result owner");
    let policy = ProjectSQLLiteralPolicy::BindSafeLiterals;
    let Outcome::EmissionOutcome(outcome) = _emit_owner(&context, owner, "postgres", policy, false)
    else {
        panic!("not an emission outcome")
    };
    assert_eq!(outcome.status, "VERIFIED");
    let artifact = Artifact::EmissionArtifact(outcome.artifact.clone().expect("verified"));
    let output = prepare_output(&artifact.held(), None).expect("output");
    // One row in the output's column types: `id = 1`, `flag = true`.
    let columns: Vec<(String, u32, Cell)> = (output.columns.iter())
        .map(|column| {
            let Column::Output(column) = column else {
                panic!("a scalar column")
            };
            let realization = column.realization.as_ref().expect("realization");
            let Some(Json::Str(kind)) = realization.storage.get("kind") else {
                panic!("a storage kind")
            };
            let value = match column.label.as_str() {
                "next_id" => 2,
                "twice" => 4,
                "missing" => 0,
                _ => 1,
            };
            let (oid, cell) = match kind.as_str().expect("UTF-8") {
                "pg_int2" => (INT2, Cell::Int(value)),
                "pg_int4" => (INT4, Cell::Int(value)),
                "pg_int8" => (INT8, Cell::Int(value)),
                "pg_bool" => (BOOL, Cell::Bool(value == 1)),
                other => panic!("{other}"),
            };
            (column.label.clone(), oid, cell)
        })
        .collect();
    let sql = String::from_utf8(artifact.fields().rendered().sql.clone()).expect("UTF-8");
    let server = server(Box::new(move |_, s, _| {
        (s == sql).then(|| {
            let names: Vec<(&str, u32)> =
                (columns.iter()).map(|(n, t, _)| (n.as_str(), *t)).collect();
            let row = (columns.iter()).map(|(_, _, c)| c.clone()).collect();
            Reply::Rows(Rows::new(&names, vec![row]))
        })
    }));
    let access = Access::PostgresAccess(Arc::new(PostgresAccess {
        port: i64::from(server.port),
        ..forge::pg("test", "private")
    }));
    let limits = Arc::new(ExecutionLimits::default());
    let request = prepare_execution(
        &artifact,
        access,
        limits,
        "stable",
        None,
        None,
        Some(output),
        None,
        "",
        None,
        None,
    );
    let request = request.unwrap_or_else(|e| panic!("{e:?}"));
    assert!(!execution_arguments(&request).expect("arguments").is_empty());
    let controls = [
        (cancel as AcceptSpy, "ExecutionError"),
        (deadline as AcceptSpy, "TimeoutError"),
    ];
    for (control, kind) in controls {
        CLOSED.with(|c| c.borrow_mut().clear());
        let mut stream =
            PostgresExecution::new(CompiledExecution::Plain(request.clone())).expect("owner");
        let _accept = patch::<AcceptSpy>("ExecutionPayloads.accept", control);
        let _close = patch::<CloseSpy>("ManagedBatch.close", closed);
        stream.__enter__().expect("open");
        let error = stream.__next__().map(|_| ()).expect_err("the control");
        stream.__exit__(Some(&error));
        forge::check_raised(&forge::raised(Err::<(), _>(error)), &[kind], "");
        assert_eq!(CLOSED.with(|c| c.borrow().clone()), [true], "{kind}");
        let out = stream.outcome();
        let Some(ExecutionFailure::ExecutionFailureBase(primary)) = out.primary.as_ref() else {
            panic!("no primary failure: {out:?}")
        };
        assert_eq!(
            (out.delivery.as_str(), primary.kind.as_str()),
            ("FAILED", kind)
        );
        assert!(out.cleanup_failures.is_empty(), "{out:?}");
        assert!(stream.closed() && stream.control_joined());
    }
}
