//! L5 forge ports of lane l5fp-qbir1 that set the Psycopg owner's private state:
//! `tests/test_execution_guard_lifecycle.py`'s `synthetic_owner` rows (base tree `c32efdd`),
//! compiled only under `cargo test` (L5-FORGE-INDEX §3). The other rows of the file are in
//! `tests/forge_l5fp_qbir1/test_execution_guard_lifecycle.rs`.
//!
//! `synthetic_owner` forges an open guarded owner: Python's `SimpleNamespace` connection
//! (`closed=False`, `backend_pid`, `transaction_status=2`) is a real connection to a scripted
//! server (`tests/scripted`) after `BEGIN` (INTRANS), and the owner's session, context,
//! transaction and guard context are set as Python sets them. The guard program is the
//! manifest's `bag_one` (`planned(tmp_path)`, `tests/guard_fixture`).

use std::sync::Arc;
use std::sync::atomic::Ordering;

use pietto_drivers::postgres::conn::{ConnectParams, Connection, Cursor, SslMode};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_results::_project::project_arrow_result::Value;
use pyvalue::PyInt;

use super::PostgresExecution;
use crate::_project::project_execution::{CompiledExecution, ExecutionLimits, PostgresAccess};
use crate::_project::project_execution_reader::{NativeMeta, PgColumnMeta};
use crate::_project::project_execution_source::ConnectionIdentity;
use crate::_project::project_guard_context::GuardContext;
use crate::_project::project_guard_runtime::{GuardRequest, GuardRun, prepare_guarded_execution};
use crate::py::PostgresAccessOrMySQLAccess as Access;

#[path = "../../../tests/guard_fixture/mod.rs"]
#[allow(dead_code)] // `prepared`: each test edits its own directory
mod guard_fixture;
use super::scripted;

// guard_fixture's JSON readers.
fn get<'a>(value: &'a pyvalue::json::Value, name: &str) -> Option<&'a pyvalue::json::Value> {
    match value {
        pyvalue::json::Value::Object(pairs) => (pairs.iter())
            .find(|(k, _)| *k == pyvalue::json::Key::Str(pyvalue::PyStr::from(name)))
            .map(|(_, v)| v),
        _ => None,
    }
}

fn s(value: &pyvalue::json::Value) -> String {
    match value {
        pyvalue::json::Value::Str(t) => t.as_str().expect("utf-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn int(value: &pyvalue::json::Value) -> i64 {
    match value {
        pyvalue::json::Value::Int(n) => n.decimal_unlimited().parse().expect("i64"),
        other => panic!("not an int: {other:?}"),
    }
}

/// `pytest.raises(ValueError, match=pattern)`: every refusal here is a plain `ValueError`.
fn refused<T>(result: Result<T, Raised>, pattern: &str) {
    let Err(raised) = result else {
        panic!("no exception raised")
    };
    assert_eq!(raised.class, "ValueError", "{raised:?}");
    let found = regex::Regex::new(pattern)
        .expect("pattern")
        .is_match(&raised.message);
    assert!(found, "{raised:?} does not match {pattern:?}");
}

/// A scripted PostgreSQL server: the handshake, then its healthy session (`BEGIN`).
fn server() -> scripted::postgres::Server {
    scripted::postgres::Server::start(
        |_| scripted::postgres::World {
            password: "not-live".to_owned(),
            answers: Vec::new(),
        },
        |_, _, _| None,
    )
}

/// `synthetic_owner(tmp_path, allow=allow)` on the scripted server at `port`; `variant` names
/// the program's own project directory.
fn synthetic_owner(variant: &str, allow: bool, port: u16) -> (PostgresExecution, Arc<GuardRun>) {
    let prepared = guard_fixture::edited(0, "bag_one", "postgres", variant, str::to_owned);
    let access = Arc::new(PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port: i64::from(port),
        database: "lab".to_owned(),
        user: "reader".to_owned(),
        password: "not-live".to_owned(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    });
    let request = prepare_guarded_execution(
        &prepared,
        Access::PostgresAccess(access),
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        None,
        allow,
        None,
        "",
        None,
    )
    .expect("a guarded request");
    let mut owner =
        PostgresExecution::new(CompiledExecution::Guarded(request.clone())).expect("an owner");
    let mut connection = Connection::connect(&ConnectParams {
        host: "127.0.0.1".to_owned(),
        port,
        dbname: "lab".to_owned(),
        user: "reader".to_owned(),
        password: "not-live".to_owned(),
        sslmode: SslMode::Disable,
        ca_file: None,
        channel_binding_required: false,
        require_scram: true,
        connect_timeout: 2,
        options: String::new(),
        application_name: "pietto_private_execution".to_owned(),
    })
    .expect("a scripted connection");
    Cursor::new()
        .execute(&mut connection, "BEGIN", None, None)
        .expect("BEGIN");
    let pid = i64::from(connection.backend_pid());
    let identity = ConnectionIdentity::of(&connection);
    *owner._connection.borrow_mut() = Some(connection);
    owner.session_id = Some(pid);
    owner.context = Some(
        ["reader", "repeatable read", "on", "UTF8", "pg_catalog"]
            .map(str::to_owned)
            .to_vec(),
    );
    owner.set_transaction("OPEN");
    let transaction = Arc::new(crate::py::Object);
    owner._guard_transaction = Some(transaction.clone());
    let context = Arc::new(GuardContext {
        program: request.program.clone(),
        route: "postgres_rows".to_owned(),
        session_id: pid,
        role: "reader".to_owned(),
        isolation: "repeatable read".to_owned(),
        environment: Vec::new(),
        sources: Vec::new(),
        owner: owner.id(),
        connection: identity,
        transaction,
        native_transaction: String::new(),
    });
    owner._guard_context = Some(context.clone());
    let run =
        Arc::new(GuardRun::new(GuardRequest::Guarded(request), context, &owner).expect("a run"));
    owner.guards = Some(run.clone());
    (owner, run)
}

/// The combined statement's header metadata: `SimpleNamespace(name=n, type_code=20,
/// precision=None, scale=None, null_ok=None)` of the channel, the status and the two public
/// columns.
fn metadata(run: &GuardRun) -> Vec<NativeMeta> {
    let prefix = &run.request.program().prefix;
    [
        format!("{prefix}channel"),
        format!("{prefix}g0"),
        "left_id".to_owned(),
        "right_key".to_owned(),
    ]
    .into_iter()
    .map(|name| {
        NativeMeta::Postgres(PgColumnMeta {
            name,
            type_code: 20,
            null_ok: None,
            precision: None,
            scale: None,
            display_size: None,
            internal_size: None,
        })
    })
    .collect()
}

fn n(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

/// The data row `(1, 0, 1, None)`.
fn data_row() -> Vec<Value> {
    vec![n(1), n(0), n(1), Value::None]
}

/// tests/test_execution_guard_lifecycle.py::test_status_precedes_public_delivery_and_receipt_is_transaction_local
#[test]
fn test_status_precedes_public_delivery_and_receipt_is_transaction_local() {
    let server = server();
    let (mut owner, run) = synthetic_owner("-l5fp-status", true, server.port);
    run.prepare_submission(&owner).expect("a submission");
    let metadata = metadata(&run);
    refused(
        run.public_rows(&owner, vec![data_row()]),
        "GUARD_FULFILLMENT_REQUIRED",
    );
    let public = (run.accept_header(
        &owner,
        &metadata,
        Some(&[n(0), n(0), Value::None, Value::None]),
    ))
    .expect("a status header");
    let names: Vec<_> = (public.iter())
        .map(|m| match m {
            NativeMeta::Postgres(m) => m.name.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(names, ["left_id", "right_key"]);
    let rows = (run.public_rows(&owner, vec![data_row(), data_row()])).expect("public rows");
    assert_eq!(
        format!("{rows:?}"),
        format!("{:?}", [[n(1), Value::None], [n(1), Value::None]])
    );
    for row in [
        vec![Value::Bool(true), n(0), n(1), Value::None],
        vec![n(1), Value::Bool(false), n(1), Value::None],
        vec![n(1), n(0), n(1), Value::None, n(2)],
    ] {
        refused(run.public_rows(&owner, vec![row]), "GUARD_DATA_CHANNEL");
    }
    owner._guard_transaction = Some(Arc::new(crate::py::Object));
    refused(
        run.public_rows(&owner, vec![data_row()]),
        "GUARD_CONTEXT_LIFETIME",
    );
}

/// A data row's channel, status or trailing value longer than the whole `max_bytes` is that
/// budget's `GUARD_RESOURCE_LIMIT` (PIE-R3004) from `charge_guard`, as values that only together
/// pass it are, never R2's `REFINEMENT_RESOURCE_LIMIT` (PIE-R3999 at the attempt); a row that
/// fills the budget exactly is delivered.
#[test]
fn a_data_row_value_longer_than_max_bytes_is_the_budget_refusal() {
    let server = server();
    let (mut owner, run) = synthetic_owner("-l5fp-long-value", true, server.port);
    run.prepare_submission(&owner).expect("a submission");
    let status = [n(0), n(0), Value::None, Value::None];
    (run.accept_header(&owner, &metadata(&run), Some(&status))).expect("a status header");
    // Room for one data row's channel and status (8 + 8 bytes each) after the guard's bytes.
    let max_bytes = owner._guard_bytes.load(Ordering::SeqCst) + 32;
    owner.request = Arc::new(crate::_project::project_execution::ExecutionRequest {
        limits: Arc::new(ExecutionLimits {
            max_bytes,
            ..ExecutionLimits::default()
        }),
        ..super::forge::copy_request(&owner.request)
    });
    let long = "x".repeat(usize::try_from(max_bytes).expect("a length") + 1);
    let row = vec![Value::Str(long.as_str().into()), n(0), n(1), Value::None];
    refused(run.public_rows(&owner, vec![row]), "^GUARD_RESOURCE_LIMIT$");
    let rows = (run.public_rows(&owner, vec![data_row()])).expect("public rows");
    assert_eq!(format!("{rows:?}"), format!("{:?}", [[n(1), Value::None]]));
}

/// tests/test_execution_guard_lifecycle.py::test_violation_and_no_additional_guard_sql_cannot_release_data
///
/// `run.native = replace(native, sql=native.sql + b" ")` (GUARD_STATEMENT_CHANGED) is
/// type-enforced: the run's statement is private (behind its lock, no setter) and an
/// `Arc<NativeGuardStatement>` cannot change.
#[test]
fn test_violation_and_no_additional_guard_sql_cannot_release_data() {
    let server = server();
    let (owner, run) = synthetic_owner("-l5fp-violation", true, server.port);
    run.prepare_submission(&owner).expect("a submission");
    refused(
        run.accept_header(
            &owner,
            &metadata(&run),
            Some(&[n(0), n(1), Value::None, Value::None]),
        ),
        "SINGLE_MATCH_VIOLATED",
    );
    assert_eq!(run.states(), ["VIOLATED"]);
    refused(run.public_rows(&owner, vec![data_row()]), "");
    let (owner, run) = synthetic_owner("-l5fp-forbidden", false, server.port);
    refused(
        run.prepare_submission(&owner),
        "GUARD_SQL_FORBIDDEN_UNFULFILLED",
    );
    assert!(run.native().is_none());
}

/// tests/test_execution_guard_lifecycle.py::test_cancel_after_independent_status_verification_cannot_fulfill
///
/// Python sets the cancel inside `verify_native_guard`, after `accept_header`'s `verify`. Nothing
/// `accept_header` runs before `_accept_status` reads the cancel (`verify`, `verify_owned`,
/// `verify_native_guard`, `terminal_order`, the column checks, `charge_guard`), so the cancel is
/// set first here and the attempt stops at the same checkpoint; `verify` passes with it set.
#[test]
fn test_cancel_after_independent_status_verification_cannot_fulfill() {
    let server = server();
    let (owner, run) = synthetic_owner("-l5fp-cancel", true, server.port);
    run.prepare_submission(&owner).expect("a submission");
    owner.control.event().store(true, Ordering::SeqCst);
    run.verify(&owner).expect("verify reads no cancel");
    refused(
        run.accept_header(
            &owner,
            &metadata(&run),
            Some(&[n(0), n(0), Value::None, Value::None]),
        ),
        "EXECUTION_CANCELED",
    );
    assert_eq!(run.states(), ["RUNNING"]);
    assert!(run.receipt().is_none());
    run.close();
    assert_eq!(run.states(), ["UNKNOWN"]);
}
