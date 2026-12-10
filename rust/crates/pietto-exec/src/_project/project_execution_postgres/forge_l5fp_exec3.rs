//! L5 forge ports of `tests/test_execution_api_postgres_rows.py` (base `c32efdd`, lane
//! l5fp-exec3) that reach the Psycopg owner's private state: compiled only under `cargo test`.
//! Python drove a `_terminal_owner`/`_reduced_owner` whose cursor, connection, guard and timer
//! were stand-ins; here the owner is the real one over pietto-drivers' connection to the
//! scripted PostgreSQL server (lane l5tscripted), a bound template on the legacy route `""` (the
//! route Python's reduced owners set), and a stand-in's blocking is the script's.
//!
//! Type-enforced halves (L5-FORGE-INDEX §4, Q1): an interrupt raised by a cleanup step. In Rust
//! a step cannot raise: `GuardRun::close(&self)`, `Cursor::close(&mut self)` and
//! `Connection::close(&mut self)` return `()`, the timer join is a bounded poll of
//! `JoinHandle::is_finished`, and a `KeyboardInterrupt` reaches the shell only between calls into
//! the owner (`_handle.rs`'s `_run`).

use std::net::TcpListener;
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use pietto_plan::_project::project_sql_plan::Raised;

use super::{OwnerError, PostgresExecution};
use crate::_project::project_execution::{
    CompiledExecution, ExecutionFailure, ExecutionLimits, PIN_CHECK, PostgresAccess,
    prepare_bound_execution,
};
use crate::py::PostgresAccessOrMySQLAccess as Access;

use super::forge;
use super::scripted;

use scripted::postgres::{Cell, Event, INT4, INT8, Reply, Rows, Server, Session, TEXT, World};

const SESSION_SQL: &str = "SELECT current_user,current_setting('transaction_isolation'),current_setting('transaction_read_only'),current_setting('client_encoding'),current_setting('search_path'),pg_backend_pid()";
const TIMEOUT_SQL: &str = "SELECT pg_catalog.set_config('statement_timeout',$1,true)";
/// Python's `SESSION`: the options after the statement timeout on `postgres_rows`.
const SESSION: &str = "-c client_encoding=UTF8 -c search_path=pg_catalog -c extra_float_digits=1 -c DateStyle=ISO,MDY -c timezone=UTC -c standard_conforming_strings=on";
const SENTINEL: &str = "pietto-s10-loader-sentinel-4f1c";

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

fn access_on(port: u16) -> Access {
    Access::PostgresAccess(Arc::new(PostgresAccess {
        port: i64::from(port),
        user: "pietto_query".to_owned(),
        ..forge::pg("test", "private")
    }))
}

/// The bound template's statement and an owner of it on `port` (route `route`).
fn bound(port: u16, limits: ExecutionLimits, route: &str) -> (String, PostgresExecution) {
    let accepted = forge::bind(&forge::template(), &[2]);
    let sql = String::from_utf8(accepted.artifact.fields().rendered().sql.clone()).expect("UTF-8");
    let request = prepare_bound_execution(
        &accepted,
        access_on(port),
        Arc::new(limits),
        "stable",
        None,
        None,
        None,
        route,
        None,
        None,
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    let owner = PostgresExecution::new(CompiledExecution::Plain(request)).expect("owner");
    (sql, owner)
}

fn one_row_batches() -> ExecutionLimits {
    ExecutionLimits {
        batch_rows: 1,
        ..ExecutionLimits::default()
    }
}

/// The bound statement's two result columns.
fn rows(cells: Vec<Vec<Cell>>) -> Reply {
    Reply::Rows(Rows::new(&[("renamed", INT8), ("other", INT8)], cells))
}

fn good() -> Vec<Cell> {
    vec![Cell::Int(1), Cell::Int(2)]
}

/// A row whose first value no loader reads: its text carries the sentinel.
fn bad() -> Vec<Cell> {
    vec![
        Cell::Text(format!("invalid literal for int(): {SENTINEL}")),
        Cell::Int(2),
    ]
}

fn terminal(owner: &PostgresExecution) -> Option<&'static str> {
    owner.control.lock().terminal
}

fn cancels(server: &Server) -> usize {
    (server.events().iter())
        .filter(|e| matches!(e, Event::Cancel(_)))
        .count()
}

/// A failure's `(phase, cause)`.
fn pk(failure: &ExecutionFailure) -> (String, String) {
    let ExecutionFailure::ExecutionFailureBase(base) = failure else {
        panic!("not a PostgreSQL failure: {failure:?}")
    };
    (base.phase.clone(), base.kind.clone())
}

fn kinds(owner: &PostgresExecution) -> Vec<(String, String)> {
    owner.outcome().cleanup_failures.iter().map(pk).collect()
}

fn primary(owner: &PostgresExecution) -> Option<(String, String)> {
    owner.outcome().primary.as_ref().map(pk)
}

/// The bound template's statement (the session's own `set_config` also has a `$1`).
fn is_bound(sql: &str) -> bool {
    sql.contains("$1") && sql != TIMEOUT_SQL
}

/// tests/test_execution_api_postgres_rows.py::test_each_statement_is_limited_to_exactly_10_seconds
///
/// The session's options are `_connect`'s for a `postgres_rows` request (the scripted server
/// records the startup parameters); `_reduced_owner`'s `_remaining` stub is the remaining time
/// handed to the owner's `set_statement_timeout`, and the real statement's last
/// `set_config` comes right before it is submitted. The refined page sets it at the same call
/// (`_refined_page`, before the page's submission).
#[test]
fn test_each_statement_is_limited_to_exactly_10_seconds() {
    if forge::rerun_clean() {
        return;
    }
    for (seconds, limit) in [(60.0, 10000), (20.0, 10000), (4.0, 4000)] {
        let server = server(Box::new(|_, sql, _| is_bound(sql).then(|| rows(vec![]))));
        let limits = ExecutionLimits {
            seconds,
            ..ExecutionLimits::default()
        };
        // `_connect` reads the request's route, access and limits only.
        let (_, legacy) = bound(server.port, limits.clone(), "");
        let mut request = forge::copy_request(&legacy.request);
        request.route = "postgres_rows".to_owned();
        let mut connection = super::_connect(&request).expect("a session");
        connection.close();
        let logins = server.logins();
        assert_eq!(
            logins[0].param("options"),
            Some(format!("-c statement_timeout={limit} {SESSION}").as_str())
        );

        let (sql, mut owner) = bound(server.port, limits, "");
        owner.__enter__().expect("open");
        owner.set_statement_timeout(seconds).expect("set");
        let reduced = server.statements().pop().expect("a statement");
        assert_eq!(
            reduced,
            (TIMEOUT_SQL.to_owned(), vec![Some(limit.to_string())])
        );
        assert!(owner.__next__().expect("the end").is_none());
        let statements = server.statements();
        let at = statements
            .iter()
            .position(|(s, _)| *s == sql)
            .expect("submitted");
        assert_eq!(statements[at - 1].0, TIMEOUT_SQL, "{statements:#?}");
        let last: i64 = (statements[at - 1].1[0].as_deref())
            .expect("a value")
            .parse()
            .expect("ms");
        assert!(0 < last && last <= limit);
    }
}

/// tests/test_execution_api_postgres_rows.py::test_finalization_records_each_interrupt_then_reraises_it
///
/// The `transaction` case: the COMMIT fails, so the transaction is `UNKNOWN`, the failure is the
/// primary one in phase `transaction`, cleanup is `CLOSED`, and the timer is joined last. The
/// other five cases (an interrupt from guard close, statement close, connection close or
/// discard, control join) are type-enforced (module doc).
#[test]
fn test_finalization_records_each_interrupt_then_reraises_it() {
    if forge::rerun_clean() {
        return;
    }
    let server = server(Box::new(|_, sql, _| {
        (sql == "COMMIT").then(|| Reply::Error("57P01".to_owned(), "terminating".to_owned()))
    }));
    let (_, mut owner) = bound(server.port, ExecutionLimits::default(), "");
    owner.__enter__().expect("open");
    owner._finish(true);
    let outcome = owner.outcome();
    assert_eq!(
        (
            owner.closed(),
            outcome.transaction.as_str(),
            outcome.cleanup.as_str()
        ),
        (true, "UNKNOWN", "CLOSED")
    );
    assert_eq!(kinds(&owner), []);
    let (phase, _) = primary(&owner).expect("a primary failure");
    assert_eq!(phase, "transaction");
    assert!(owner.control_joined());
}

/// tests/test_execution_api_postgres_rows.py::test_consumer_interrupt_survives_all_interrupting_cleanup_steps
///
/// The consumer's interrupt is recorded as the primary failure (`consumer`), the delivery
/// fails and the owner finishes; recording again changes nothing. Cleanup steps that interrupt
/// are type-enforced (module doc), so the cleanup itself completes (`ROLLBACK_ACK`, `CLOSED`).
#[test]
fn test_consumer_interrupt_survives_all_interrupting_cleanup_steps() {
    if forge::rerun_clean() {
        return;
    }
    let server = server(Box::new(|_, _, _| None));
    let (_, mut owner) = bound(server.port, ExecutionLimits::default(), "");
    owner.__enter__().expect("open");
    let original = OwnerError::Raised(Raised::new("KeyboardInterrupt", "consumer"));
    owner.__exit__(Some(&original));
    let settled = owner.outcome();
    assert_eq!(
        primary(&owner),
        Some(("consumer".to_owned(), "KeyboardInterrupt".to_owned()))
    );
    assert_eq!(
        (
            settled.delivery.as_str(),
            settled.transaction.as_str(),
            settled.cleanup.as_str()
        ),
        ("FAILED", "ROLLBACK_ACK", "CLOSED")
    );
    owner.__exit__(Some(&original));
    assert_eq!(owner.outcome(), settled);
}

/// The script's gate: the statement `on` waits at `entered` (the test sees it running), then at
/// `release` before the script's reply.
fn gated(
    on: &'static str,
    reply: impl Fn() -> Option<Reply> + Send + Sync + 'static,
) -> (Arc<Barrier>, Box<Script>) {
    let barrier = Arc::new(Barrier::new(2));
    let gate = barrier.clone();
    let script = Box::new(
        move |_: &mut Session, sql: &str, params: &[Option<String>]| {
            if sql != on && !(on == "<bound>" && is_bound(sql)) {
                return None;
            }
            // The server also asks the script at Describe (no parameters): only the execution waits.
            if on != "<bound>" || !params.is_empty() {
                gate.wait();
                gate.wait();
            }
            reply()
        },
    );
    (barrier, script)
}

/// tests/test_execution_api_postgres_rows.py::test_cancel_owns_the_active_statement_until_bounded_driver_cancel_returns
///
/// The canceller runs while the statement executes on the server: the cancel request is sent
/// once (one CancelRequest naming the backend), and the owner ends `CANCELLED`, rolled back and
/// closed, with the cancel observed by no server reply. The overlap Python excluded is excluded
/// by the lock: `PostgresControl::cancel` holds the control state across `cancel_safe`, and
/// `_finish` takes that state before it closes the statement.
#[test]
fn test_cancel_owns_the_active_statement_until_bounded_driver_cancel_returns() {
    if forge::rerun_clean() {
        return;
    }
    let (barrier, script) = gated("<bound>", || Some(rows(vec![good()])));
    let server = server(script);
    let (_, mut owner) = bound(server.port, ExecutionLimits::default(), "");
    owner.__enter__().expect("open");
    let control = owner.control();
    let canceller = std::thread::spawn(move || {
        barrier.wait();
        let signal = control.cancel(false);
        barrier.wait();
        signal
    });
    let refused = forge::raised(owner.__next__());
    forge::check_raised(&refused, &["ExecutionError"], "^EXECUTION_CANCELED$");
    let signal = canceller.join().expect("canceller");
    assert!(signal.requested && signal.sent && !signal.observed && !signal.late);
    let outcome = owner.outcome();
    assert_eq!(terminal(&owner), Some("CANCELLED"));
    assert_eq!(
        (
            outcome.cancel_requested,
            outcome.cancel_sent,
            outcome.cancel_observed
        ),
        (true, true, false)
    );
    assert_eq!(
        (outcome.transaction.as_str(), outcome.cleanup.as_str()),
        ("ROLLBACK_ACK", "CLOSED"),
        "{outcome:?} {:#?}",
        server.events()
    );
    assert_eq!(cancels(&server), 1);
}

/// tests/test_execution_api_postgres_rows.py::test_cancel_wins_before_a_blocked_read_can_publish_eof_completion
///
/// A one-row batch is read, then the caller cancels while the statement's rows are being read
/// (nothing to send to the server), then the read reaches the end: the earlier manual winner
/// stays, the attempt is refused `EXECUTION_CANCELED` and rolled back, never committed.
#[test]
fn test_cancel_wins_before_a_blocked_read_can_publish_eof_completion() {
    if forge::rerun_clean() {
        return;
    }
    let server = server(Box::new(|_, sql, _| {
        is_bound(sql).then(|| rows(vec![good()]))
    }));
    let (_, mut owner) = bound(server.port, one_row_batches(), "");
    owner.__enter__().expect("open");
    let mut batch = owner.__next__().expect("a batch").expect("one row");
    batch.close();
    let signal = owner.control().cancel(false);
    assert!(signal.requested && !signal.sent && !signal.observed && !signal.late);
    let refused = forge::raised(owner.__next__());
    forge::check_raised(&refused, &["ExecutionError"], "^EXECUTION_CANCELED$");
    assert_eq!(terminal(&owner), Some("CANCELLED"));
    let outcome = owner.outcome();
    assert_eq!(
        outcome.transaction,
        "ROLLBACK_ACK",
        "{outcome:?} {:#?}",
        server.events()
    );
    assert_eq!(cancels(&server), 0);
    assert!(!server.sql().iter().any(|s| s == "COMMIT"));
}

/// tests/test_execution_api_postgres_rows.py::test_a_collected_fields_loader_text_never_leaves_the_fetch
///
/// The second fetch meets a value no loader reads. Python's `_payloads=SimpleNamespace(nested=)`
/// is the owned payloads' `nested` set after the first batch. Nested: `ResultError`
/// `EXECUTION_CARRIER`, no driver text anywhere, primary `(read, ResultError)`; flat: the
/// driver's own exception, primary `(read, its class)`.
#[test]
fn test_a_collected_fields_loader_text_never_leaves_the_fetch() {
    if forge::rerun_clean() {
        return;
    }
    for nested in [true, false] {
        let server = server(Box::new(|_, sql, _| {
            is_bound(sql).then(|| rows(vec![good(), bad()]))
        }));
        let (_, mut owner) = bound(server.port, one_row_batches(), "");
        owner.__enter__().expect("open");
        owner.__next__().expect("a batch").expect("one row").close();
        owner._payloads.as_mut().expect("payloads").nested = nested;
        let Err(raised) = owner.__next__() else {
            panic!("no failure")
        };
        let text = format!("{raised:?}");
        if nested {
            let OwnerError::Raised(r) = &raised else {
                panic!("{raised:?}")
            };
            assert_eq!(
                (r.class, r.message.as_str()),
                ("ResultError", "EXECUTION_CARRIER")
            );
            assert!(!text.contains(SENTINEL));
            assert_eq!(
                primary(&owner),
                Some(("read".to_owned(), "ResultError".to_owned()))
            );
        } else {
            let OwnerError::Driver(error) = &raised else {
                panic!("{raised:?}")
            };
            assert!(error.sqlstate.is_none());
            assert_eq!(
                primary(&owner),
                Some(("read".to_owned(), error.class.to_owned()))
            );
        }
    }
}

/// tests/test_execution_api_postgres_rows.py::test_a_server_state_during_a_nested_fetch_keeps_its_exception
///
/// The server answers the statement `57014`: the driver reads the whole reply at submission, so
/// the server state arrives there, and it keeps its own exception (`QueryCanceled`, SQLSTATE
/// `57014`), never `EXECUTION_CARRIER`; the fetch's own branch keeps any error with a SQLSTATE
/// for the same reason (`_read`).
#[test]
fn test_a_server_state_during_a_nested_fetch_keeps_its_exception() {
    if forge::rerun_clean() {
        return;
    }
    let server = server(Box::new(|_, sql, _| {
        is_bound(sql).then(|| {
            Reply::Error(
                "57014".to_owned(),
                "canceling statement due to statement timeout".to_owned(),
            )
        })
    }));
    let (_, mut owner) = bound(server.port, ExecutionLimits::default(), "");
    owner.__enter__().expect("open");
    let Err(OwnerError::Driver(error)) = owner.__next__() else {
        panic!("not the driver's exception")
    };
    assert_eq!(
        (error.class, error.sqlstate.as_deref()),
        ("QueryCanceled", Some("57014"))
    );
}

/// tests/test_execution_api_postgres_rows.py::test_cancel_after_empty_fetch_before_eof_claim_never_commits
///
/// The cancel lands while the statement runs and the statement then returns no row: the empty
/// read cannot claim the end, so the attempt is `CANCELLED` and no COMMIT is sent. (The handle's
/// code for a `CANCELLED` end, `PIE-R3009`, is `_handle::_outcome`'s, ported over the stub
/// owner in `pietto-execution`'s `forge_l5fp_exec3`.)
#[test]
fn test_cancel_after_empty_fetch_before_eof_claim_never_commits() {
    if forge::rerun_clean() {
        return;
    }
    let (barrier, script) = gated("<bound>", || Some(rows(vec![])));
    let server = server(script);
    let (_, mut owner) = bound(server.port, one_row_batches(), "");
    owner.__enter__().expect("open");
    let control = owner.control();
    let canceller = std::thread::spawn(move || {
        barrier.wait();
        control.cancel(false);
        barrier.wait();
    });
    let refused = forge::raised(owner.__next__());
    canceller.join().expect("canceller");
    forge::check_raised(&refused, &["ExecutionError"], "^EXECUTION_CANCELED$");
    assert_eq!(terminal(&owner), Some("CANCELLED"));
    assert!(!server.sql().iter().any(|s| s == "COMMIT"));
}

/// tests/test_execution_api_postgres_rows.py::test_primary_failure_claim_blocks_a_late_deadline_during_its_cleanup
///
/// The read fails, the owner claims `FAILED` and rolls back; the ROLLBACK waits on the server
/// while the deadline fires: the deadline is late and changes nothing.
#[test]
fn test_primary_failure_claim_blocks_a_late_deadline_during_its_cleanup() {
    if forge::rerun_clean() {
        return;
    }
    let barrier = Arc::new(Barrier::new(2));
    let gate = barrier.clone();
    let server = server(Box::new(move |_, sql, _| {
        if sql == "ROLLBACK" {
            gate.wait();
            gate.wait();
            return None;
        }
        is_bound(sql).then(|| rows(vec![bad()]))
    }));
    let (_, mut owner) = bound(server.port, one_row_batches(), "");
    owner.__enter__().expect("open");
    let control = owner.control();
    let timer = std::thread::spawn(move || {
        barrier.wait();
        let signal = control.cancel(true);
        barrier.wait();
        signal
    });
    let Err(OwnerError::Driver(error)) = owner.__next__() else {
        panic!("not the read failure")
    };
    let signal = timer.join().expect("timer");
    assert!(signal.late && !signal.requested);
    assert_eq!(terminal(&owner), Some("FAILED"));
    assert!(!owner.control.lock().deadline_expired);
    assert_eq!(
        primary(&owner),
        Some(("read".to_owned(), error.class.to_owned()))
    );
}

/// tests/test_execution_api_postgres_rows.py::test_locally_elapsed_deadline_claims_deadline_without_requesting_cancel
///
/// `_started` lies a deadline in the past (Python's `monotonic` patch): the next step claims
/// `DEADLINE` from the clock alone; no cancel is requested, sent or observed, the control's
/// `deadline_expired` stays false (only the timer sets it) and the transaction rolls back.
#[test]
fn test_locally_elapsed_deadline_claims_deadline_without_requesting_cancel() {
    if forge::rerun_clean() {
        return;
    }
    let server = server(Box::new(|_, _, _| None));
    let limits = ExecutionLimits {
        seconds: 1.0,
        ..one_row_batches()
    };
    let (_, mut owner) = bound(server.port, limits, "");
    owner.__enter__().expect("open");
    owner._started = Instant::now().checked_sub(Duration::from_secs(2));
    assert!(owner._started.is_some());
    let expired = forge::raised(owner.__next__());
    forge::check_raised(&expired, &["TimeoutError"], "^EXECUTION_DEADLINE$");
    let outcome = owner.outcome();
    assert_eq!(terminal(&owner), Some("DEADLINE"));
    assert!(!owner.control.lock().deadline_expired);
    assert_eq!(
        (
            outcome.cancel_requested,
            outcome.cancel_sent,
            outcome.cancel_observed
        ),
        (false, false, false)
    );
    assert_eq!(outcome.transaction, "ROLLBACK_ACK");
    assert_eq!(cancels(&server), 0);
}

/// tests/test_execution_api_postgres_rows.py::test_failed_driver_cancel_keeps_manual_winner_and_records_its_cleanup
///
/// The session runs through a one-connection relay, so the cancel request (a new connection to
/// the same address) is refused: the manual winner stays `CANCELLED`, nothing was sent, and the
/// failed cancel is recorded as a cleanup failure in phase `cancel`. Python's stand-in owner was
/// mid-statement (`_source` `EXECUTING`); here the control's source is set so.
#[test]
fn test_failed_driver_cancel_keeps_manual_winner_and_records_its_cleanup() {
    if forge::rerun_clean() {
        return;
    }
    let server = server(Box::new(|_, _, _| None));
    let relay = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = relay.local_addr().expect("address").port();
    let upstream = server.port;
    std::thread::spawn(move || {
        let (client, _) = relay.accept().expect("accept");
        drop(relay);
        let server = std::net::TcpStream::connect(("127.0.0.1", upstream)).expect("upstream");
        let (mut c, mut s) = (
            client.try_clone().expect("clone"),
            server.try_clone().expect("clone"),
        );
        std::thread::spawn(move || std::io::copy(&mut c, &mut s));
        let (mut c, mut s) = (client, server);
        let _ = std::io::copy(&mut s, &mut c);
    });
    let (_, mut owner) = bound(port, ExecutionLimits::default(), "");
    owner.__enter__().expect("open");
    owner.control.lock().source = "EXECUTING";
    let signal = owner.control().cancel(false);
    assert!(signal.requested && !signal.sent && !signal.observed && !signal.late);
    owner._finish(false);
    let outcome = owner.outcome();
    assert_eq!(terminal(&owner), Some("CANCELLED"));
    assert_eq!(
        (
            outcome.cancel_requested,
            outcome.cancel_sent,
            outcome.cancel_observed
        ),
        (true, false, false)
    );
    let failures = kinds(&owner);
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(failures[0].0, "cancel");
    assert_eq!(cancels(&server), 0);
}
