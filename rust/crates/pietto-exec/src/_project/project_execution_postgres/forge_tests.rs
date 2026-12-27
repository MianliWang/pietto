//! L5 forge ports that reach the Psycopg owner's private state (`_catalog_bytes`, `_payloads`,
//! `_started`, `_next`), and the server halves of the bound-query forge ports, on the scripted
//! PostgreSQL server (lane l5tscripted): compiled only under `cargo test`. The builders are the
//! integration tests' (`tests/forge/mod.rs`, `tests/scripted/mod.rs`), included by path
//! (L5-FORGE-INDEX §3).

// The tests that drive the route to the scripted server are `unix`: the route needs the null
// character device, and Windows refuses it
// (`forge_l5fp_exec2::test_windows_refuses_the_route_at_the_null_device`). On Windows their
// helpers are unused.
#![cfg_attr(not(unix), allow(dead_code, unused_imports))]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use pietto_emit::_project::project_premise_proof::POSTGRES_COLLATIONS_SQL;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;

use super::PostgresExecution;
use crate::_project::project_execution::{
    CompiledExecution, ExecutionLimits, ExecutionRequest, PIN_CHECK, PostgresAccess,
    prepare_compiled_execution,
};
use crate::_project::project_execution_reader::{ExecutionPayloads, bind_stored_output};
use crate::_project::project_refinement::{TieRefinement, prepare_refinement};
use crate::_project::project_refinement_enumeration::{Enumeration, prepare_refined_execution};
use crate::py::{
    EmissionArtifactOrCompiledEmissionArtifact as Artifact, PostgresAccessOrMySQLAccess as Access,
};

use super::forge;
use super::scripted;

use scripted::postgres::{Answer, Cell, INT4, INT8, Reply, Rows, Server, Session, TEXT, World};

/// The Psycopg owner's session read after its `BEGIN`, and its statement timeout.
const SESSION_SQL: &str = "SELECT current_user,current_setting('transaction_isolation'),current_setting('transaction_read_only'),current_setting('client_encoding'),current_setting('search_path'),pg_backend_pid()";
const TIMEOUT_SQL: &str = "SELECT pg_catalog.set_config('statement_timeout',$1,true)";

fn text(s: &str) -> Cell {
    Cell::Text(s.to_owned())
}

fn ints(names: &[&str], rows: Vec<Vec<Cell>>) -> Rows {
    Rows::new(&names.iter().map(|n| (*n, INT8)).collect::<Vec<_>>(), rows)
}

/// `_pietto_execution_postgres.Connection` as a scripted server: its session reply names the
/// role `pietto_query` (the fake's), then `answers`, then `script` for what they leave.
fn server(
    answers: Vec<Answer>,
    script: impl Fn(&mut Session, &str, &[Option<String>]) -> Option<Reply> + Send + Sync + 'static,
) -> Server {
    let _ = PIN_CHECK.set(|_, _, _| Ok(()));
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
    let mut all = vec![
        (SESSION_SQL.to_owned(), None, session),
        (
            TIMEOUT_SQL.to_owned(),
            None,
            Rows::new(&[("set_config", TEXT)], vec![vec![text("10s")]]),
        ),
    ];
    all.extend(answers);
    Server::start(
        |_| World {
            password: "private".to_owned(),
            answers: all,
        },
        script,
    )
}

/// `forge::pg("test", "private")` on `server`'s port as `user`.
fn on(server: &Server, user: &str) -> Access {
    Access::PostgresAccess(Arc::new(PostgresAccess {
        port: i64::from(server.port),
        user: user.to_owned(),
        ..forge::pg("test", "private")
    }))
}

fn rendered(artifact: &Artifact) -> String {
    String::from_utf8(artifact.fields().rendered().sql.clone()).expect("UTF-8")
}

/// The corpus bag (`G_scan_row_domains/view_rows`: `from rows select id` over the one BIGINT
/// column of `public."phase66 parent only"`).
fn bag() -> Artifact {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus/project/G_scan_row_domains/view_rows/postgres");
    let Ok(context) = _prepare_emission_context(&dir, &"contract.json".into()) else {
        panic!("no emission context")
    };
    let owner = (context.owners.iter())
        .find(|o| o.identity.declared_name == "result")
        .expect("a result owner");
    let Outcome::EmissionOutcome(outcome) = _emit_owner(
        &context,
        owner,
        "postgres",
        ProjectSQLLiteralPolicy::PreserveLiterals,
        false,
    ) else {
        panic!("not an emission outcome")
    };
    Artifact::EmissionArtifact(outcome.artifact.clone().expect("verified"))
}

/// The enumeration a refined owner admitted live on the scripted server (the bag's source, one
/// token column `key0`) once its pages committed `ids` and the next page came back empty.
fn live_enumeration(ids: Vec<i64>) -> Arc<Enumeration> {
    let bag = bag();
    let relation = "\"public\".\"phase66 parent only\"";
    let texts = |names: &[&str], rows: &[&[&str]]| {
        let cols: Vec<_> = names.iter().map(|n| (*n, TEXT)).collect();
        Rows::new(
            &cols,
            (rows.iter())
                .map(|r| r.iter().copied().map(text).collect())
                .collect(),
        )
    };
    let registry = Rows::new(
        &[
            ("provider", TEXT),
            ("version_tag", TEXT),
            ("active", INT8),
            ("revision", TEXT),
        ],
        vec![vec![
            text("explicit-fixture-provider"),
            text("v1"),
            Cell::Int(1),
            text("r1"),
        ]],
    );
    let answers = vec![
        (
            "SELECT current_setting('server_version_num'),current_setting('transaction_isolation'),current_setting('transaction_read_only'),current_setting('client_encoding')".to_owned(),
            None,
            texts(&["v", "i", "r", "e"], &[&["180006", "repeatable read", "on", "UTF8"]]),
        ),
        (
            "SELECT provider,version_tag,active,revision FROM \"public\".\"registry\" LIMIT 2".to_owned(),
            None,
            registry,
        ),
        (
            "SELECT pg_catalog.pg_get_viewdef($1::regclass,true)".to_owned(),
            None,
            texts(&["pg_get_viewdef"], &[&["explicit fixture view definition"]]),
        ),
        (format!("SELECT \"key0\" FROM {relation} LIMIT 0"), None, ints(&["key0"], vec![])),
        (
            format!("SELECT \"key0\" FROM {relation} GROUP BY \"key0\" HAVING \"key0\" IS NULL OR COUNT(*)<>1 LIMIT 1"),
            None,
            ints(&["key0"], vec![]),
        ),
        (
            format!("SELECT \"id\" AS \"__pietto_source_0\" FROM {relation} LIMIT 0"),
            None,
            ints(&["__pietto_source_0"], vec![]),
        ),
        (
            POSTGRES_COLLATIONS_SQL.replace("$1::oid", "$1::regclass"),
            None,
            texts(&["attname", "collname"], &[]),
        ),
    ];
    let pages = move |_: &mut Session, sql: &str, params: &[Option<String>]| {
        sql.starts_with("WITH \"__pietto_r2_source0\"").then(|| {
            // A page after the frontier carries it as parameters: the end.
            let values = if params.len() > 1 { &[][..] } else { &ids[..] };
            let rows = (values.iter())
                .map(|i| vec![Cell::Int(*i), Cell::Int(0), Cell::Int(*i)])
                .collect();
            Reply::Rows(ints(&["id", "__pietto_r2_k0", "__pietto_r2_k1"], rows))
        })
    };
    let server = server(answers, pages);
    let tie = Arc::new(TieRefinement::default());
    let query = prepare_refinement(&bag, &forge::capabilities(&bag, 1), &tie, None, None)
        .expect("a refinement");
    let limits = Arc::new(ExecutionLimits::default());
    let request = prepare_refined_execution(
        &query,
        on(&server, "pietto_query"),
        limits,
        "stable",
        None,
        "",
        None,
    )
    .expect("a refined request");
    let mut owner = PostgresExecution::new(CompiledExecution::Refined(request)).expect("owner");
    while (owner.__next__())
        .unwrap_or_else(|e| {
            panic!(
                "{:?} after {:#?}",
                forge::raised(Err::<(), _>(e)),
                server.sql()
            )
        })
        .is_some()
    {}
    owner.enumeration.clone().expect("an admitted enumeration")
}

/// tests/test_execution_compiled_postgres.py::test_new_pg_metadata_shares_the_existing_result_budget
///
/// Each category is below the cap, yet their combined accepted work exceeds it; the legacy
/// route keeps its original accounting. Python's `refined` mode replaced `enumeration` by a
/// namespace of `_bytes=60`; here it is an enumeration admitted live on the scripted server
/// whose committed pages are the refined measure, and the cap is the three categories' sum as
/// Python's 30 + 10 + 60 = 100.
#[cfg(unix)] // the route needs the null character device
#[test]
fn test_new_pg_metadata_shares_the_existing_result_budget() {
    if forge::rerun_clean() {
        return;
    }
    let original = forge::template();
    let live = forge::live_template(&original);
    let binding = forge::bind(&live, &vec![2; live.slots.len()]);
    let a = Arc::new(forge::pg("phase66", "unused-fixture"));
    for mode in ["public", "refined", "pending_page"] {
        let enumeration = (mode == "refined").then(|| live_enumeration(vec![1, 2]));
        let measure = enumeration.as_ref().map_or(60, |e| e.bytes());
        assert!(measure > 0, "{mode}");
        let premise = forge::pg_premise(
            &a,
            &binding.artifact,
            &["public", "pg_catalog"],
            "postgres_rows",
        );
        let request = prepare_compiled_execution(
            &binding,
            Access::PostgresAccess(a.clone()),
            "postgres_rows",
            Arc::new(ExecutionLimits {
                max_bytes: 40 + measure,
                ..ExecutionLimits::default()
            }),
            "stable",
            Some(Arc::new(premise)),
            None,
            None,
            true,
            &forge::supported(),
        )
        .expect("accepted");
        let mut owner = PostgresExecution::new(request).expect("owner");
        owner._catalog_bytes = 30;
        owner._guard_bytes.store(10, Ordering::SeqCst);
        // The producer binding without native metadata: only the stream's byte count is read.
        let output = owner.request.output.as_ref().expect("a compiled output");
        let producer = bind_stored_output(output, "postgres_rows").expect("producer");
        let mut payloads =
            ExecutionPayloads::new(&owner.request, None, Some(producer)).expect("payloads");
        payloads.bytes = if mode == "public" { 60 } else { 0 };
        owner._payloads = Some(payloads);
        owner.enumeration = enumeration;
        let pending = if mode == "pending_page" { 60 } else { 0 };
        owner._check_profile_bytes(pending).expect(mode);
        owner._catalog_bytes += 1;
        let refused = forge::raised(owner._check_profile_bytes(pending));
        forge::check_raised(&refused, &["ExecutionError"], "RESOURCE_LIMIT");
        owner.request = Arc::new(ExecutionRequest {
            route: String::new(),
            ..forge::copy_request(&owner.request)
        });
        owner._check_profile_bytes(pending).expect(mode);
    }
}

/// A catalog or key-scan cell longer than the whole `max_bytes`, which off `postgres_rows` is the
/// only bound of those reads, is that budget's `EXECUTION_RESOURCE_LIMIT` (PIE-R3004), never R2's
/// `REFINEMENT_RESOURCE_LIMIT`; a cell of exactly the budget is read.
#[cfg(unix)] // the route needs the null character device
#[test]
fn a_catalog_cell_longer_than_max_bytes_is_the_budget_refusal() {
    if forge::rerun_clean() {
        return;
    }
    let accepted = forge::bind(&forge::template(), &[2]);
    for (length, refused) in [(65, true), (64, false)] {
        let cell = Rows::new(&[("v", TEXT)], vec![vec![text(&"x".repeat(length))]]);
        let server = server(
            vec![(super::CONTEXT_SQL.to_owned(), None, cell)],
            |_, _, _| None,
        );
        let request =
            forge::prepare_bound(&accepted, on(&server, "pietto_query")).expect("accepted");
        let request = Arc::new(ExecutionRequest {
            limits: Arc::new(ExecutionLimits {
                max_bytes: 64,
                ..ExecutionLimits::default()
            }),
            ..forge::copy_request(&request)
        });
        let mut owner = PostgresExecution::new(CompiledExecution::Plain(request)).expect("owner");
        owner.__enter__().expect("open");
        // The scripted session reply names pid 123; the profile read checks the real one.
        let pid = owner
            .connection()
            .as_ref()
            .map(|c| i64::from(c.backend_pid()));
        owner.session_id = pid;
        let read = owner._profile_read(super::CONTEXT_SQL, &[], false);
        if refused {
            let refused = forge::raised(read);
            forge::check_raised(&refused, &["ExecutionError"], "^EXECUTION_RESOURCE_LIMIT$");
        } else {
            read.expect("a read");
        }
        owner.__exit__(None);
    }
}

/// tests/test_execution_bound_query.py::test_cancel_during_binding_reverification_prevents_submission
///
/// Python set the cancel (or moved `_started` past the deadline) inside `execution_arguments`,
/// after `_verify`; a plain bound request's `_verify` reads neither, so setting them before
/// `_next` reaches the same checkpoint. The attempt stops there: no statement timeout, no
/// cursor, no submission (the connection step after it is never reached).
#[test]
fn test_cancel_during_binding_reverification_prevents_submission() {
    for control in ["cancel", "deadline"] {
        let accepted = forge::bind(&forge::template(), &[2]);
        let request = forge::prepare_bound(&accepted, forge::pg_access()).expect("accepted");
        let mut owner = PostgresExecution::new(CompiledExecution::Plain(request)).expect("owner");
        owner._started = Some(Instant::now());
        if control == "cancel" {
            owner.control.cancel(false);
        } else {
            let past = Duration::from_secs_f64(owner.request.limits.seconds + 1.0);
            owner._started = Instant::now().checked_sub(past);
            assert!(owner._started.is_some());
        }
        let mut phase = "execute";
        let refused = forge::raised(owner._next(&mut phase));
        if control == "cancel" {
            forge::check_raised(&refused, &["ExecutionError"], "^EXECUTION_CANCELED$");
        } else {
            forge::check_raised(&refused, &["TimeoutError"], "^EXECUTION_DEADLINE$");
        }
        assert!(!owner._submitted && owner._cursor.is_none() && owner._payloads.is_none());
    }
}

/// tests/test_execution_bound_query.py::test_binding_does_not_reuse_target_or_role_authority
///
/// The server half (the target refusal and the role's acceptance at preparation are in
/// `tests/forge_l5fx_exec/test_execution_bound_query.rs`): the binding accepted for
/// `foreign_role` logs in as that role, the server's session reply names `pietto_query`, and
/// the attempt is refused `EXECUTION_CONTEXT` before the bound statement reaches the server;
/// the connection is closed and the control joined.
#[cfg(unix)] // the route needs the null character device
#[test]
fn test_binding_does_not_reuse_target_or_role_authority() {
    if forge::rerun_clean() {
        return;
    }
    let accepted = forge::bind(&forge::template(), &[2]);
    let sql = rendered(&accepted.artifact);
    let server = server(vec![], |_, _, _| None);
    let request = forge::prepare_bound(&accepted, on(&server, "foreign_role")).expect("accepted");
    let mut owner = PostgresExecution::new(CompiledExecution::Plain(request)).expect("owner");
    let refused = forge::raised(owner.__enter__());
    forge::check_raised(&refused, &["ExecutionError"], "^EXECUTION_CONTEXT$");
    assert!(owner.connection().is_none() && owner.control_joined());
    let users: Vec<_> = (server.logins().iter())
        .map(|l| l.param("user").map(str::to_owned))
        .collect();
    assert_eq!(users, [Some("foreign_role".to_owned())]);
    assert!(
        server.sql().iter().any(|s| s == SESSION_SQL),
        "{:#?}",
        server.sql()
    );
    assert!(!server.sql().contains(&sql) && server.parse_types(&sql).is_empty());
}

/// tests/test_execution_bound_query.py::test_row_order_limit_and_complete_correspondence
///
/// The server half (the SQL shape and the projection forgeries are in
/// `tests/forge_l5fx_exec/test_execution_bound_query.rs`): the ordered, limited bound statement
/// reads no row, so the stream ends at once with rows 0 and source EOF.
#[cfg(unix)] // the route needs the null character device
#[test]
fn test_row_order_limit_and_complete_correspondence() {
    if forge::rerun_clean() {
        return;
    }
    let source =
        forge::default_source("postgres") + "    order by:\n        id desc\n    limit 2\n";
    let template = forge::template_with(Some(&source), "postgres", None, None);
    let accepted = forge::bind(&template, &[2]);
    let sql = rendered(&accepted.artifact);
    let empty = ints(&["renamed", "other"], vec![]);
    let server = server(vec![(sql.clone(), None, empty)], |_, _, _| None);
    let request = forge::prepare_bound(&accepted, on(&server, "pietto_query")).expect("accepted");
    let mut owner = PostgresExecution::new(CompiledExecution::Plain(request)).expect("owner");
    owner.__enter__().expect("open");
    assert!(owner.__next__().expect("the end").is_none());
    owner.__exit__(None);
    let outcome = owner.outcome();
    assert_eq!((outcome.rows, outcome.source.as_str()), (0, "EOF"));
    let submitted: Vec<_> = (server.statements().into_iter())
        .filter(|(s, _)| *s == sql)
        .map(|(_, p)| p)
        .collect();
    assert_eq!(
        submitted,
        [vec![Some("2".to_owned())]],
        "{:#?}",
        server.sql()
    );
}

/// A server's 57014 is the deadline's when the attempt's time is up, whether or not the timer has
/// fired, and the statement limit's before that. A cancel that came first stays one.
#[test]
fn a_statement_that_the_time_left_ended_ended_at_the_deadline() {
    use super::OwnerError;
    use crate::_project::project_public_execution::AttemptOwner;
    use pietto_drivers::postgres::errors::PgError;
    for (past, cancelled, expected) in [
        (true, false, (true, Some("DEADLINE"))),
        (false, false, (false, Some("FAILED"))),
        (true, true, (false, Some("CANCELLED"))),
    ] {
        let error = OwnerError::Driver(PgError {
            class: "QueryCanceled",
            sqlstate: Some("57014".to_owned()),
            message: "canceling statement due to statement timeout".to_owned(),
        });
        let bound = forge::bind(&forge::template(), &[2]);
        let request = forge::prepare_bound(&bound, forge::pg_access()).expect("accepted");
        let mut owner = PostgresExecution::new(CompiledExecution::Plain(request)).expect("owner");
        let taken = owner.request.limits.seconds + if past { 1.0 } else { -5.0 };
        owner._started = Instant::now().checked_sub(Duration::from_secs_f64(taken));
        assert!(owner._started.is_some());
        if cancelled {
            owner.control.cancel(false);
        }
        owner.fail(&error, "read", &[]);
        let (deadline, _, terminal) = owner.attempt_state();
        assert_eq!((deadline, terminal), expected);
    }
}
