//! The MySQL rows owner (`project_execution_mysql.MySQLExecution`) through its fault cases on a
//! scripted MySQL server (`scripted::mysql`): the 0.2.3 tests `test_execution_mysql.py`,
//! `test_execution_mysql_source.py` and `test_execution_mysql_text_packet.py` drove these
//! through fake connections, fake cursors and patched owner internals; the Rust owner reads
//! pietto-drivers' real `Connection`, so each case is a script of server packets here and the
//! assertion is the outcome the Python test asserted (lane l5tscripted).

use crate::guard_fixture;
use crate::scripted;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use pietto_drivers::Value as Native;
use pietto_drivers::mysql::conn::{ConnectParams, Connection};
use pietto_emit::_project::project_premise_proof::RelationPremises;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::_project::project_sql_emission_rendering::{MysqlNeeds, mysql_hint};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_check_execution::{
    CheckRun, CheckedRule, ServerStatement, run_checks,
};
use pietto_exec::_project::project_execution::{
    CompiledExecution, ExecutionFailure, ExecutionLimits, ExecutionRequest, MySQLAccess,
    MySQLDeploymentPremise, PIN_CHECK, PostgresAccess, SECOND_RUN, Verify, prepare_execution,
};
use pietto_exec::_project::project_execution_mysql::{MySQLExecution, MySQLShared};
use pietto_exec::_project::project_execution_mysql_context::{
    CONTEXT_SQL, MySQLSourceQualification, admit_view_reads, mysql_text_packet_requirements,
};
use pietto_exec::_project::project_execution_mysql_control::MySQLControl;
use pietto_exec::_project::project_execution_mysql_native::{
    Channel, Control, MySQLError, NativeStatement, failure, read_control,
};
use pietto_exec::_project::project_execution_postgres::{OwnerError, PostgresExecution};
use pietto_exec::_project::project_execution_source::RetainedSourceRequirement;
use pietto_exec::_project::project_execution_template::{ExecutionTemplate, prepare_live_template};
use pietto_exec::_project::project_guard_preparation::prepare_guarded_output;
use pietto_exec::_project::project_guard_program::statement_for;
use pietto_exec::_project::project_guard_rendering::render_guard;
use pietto_exec::_project::project_guard_runtime::prepare_guarded_execution;
use pietto_exec::_project::project_premise_verification::{FailedPremise, PremiseSubject};
use pietto_exec::_project::project_public_execution::prepare_mysql_attempt;
use pietto_exec::_project::project_refinement::{RefinedQuery, TieRefinement, prepare_refinement};
use pietto_exec::_project::project_refinement_enumeration::prepare_refined_execution;
use pietto_exec::_project::project_refinement_rendering::render;
use pietto_exec::_project::project_refinement_verification::page_syntax;
use pietto_exec::py::{
    EmissionArtifactOrCompiledEmissionArtifact as Artifact, PostgresAccessOrMySQLAccess,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pietto_sql::sql::mysql_render::MYSQL_PINS;
use scripted::mysql::{
    BINARY, Bin, Cmd, DATE, DOUBLE, Event, IN_TRANS, LONGLONG, NEWDECIMAL, NOT_NULL, READ_ONLY,
    Relation, Reply, Server, Session, TINY, UTF8MB4_BIN, VAR_STRING, World, binary_head,
    binary_row, col, eof, err, ok, simple_result, text_result,
};

const SOURCE: (&str, &str) = ("phase66", "phase66 source é");

/// `next(owner)`'s raise.
fn next_err(owner: &mut MySQLExecution) -> MySQLError {
    match owner.__next__() {
        Err(error) => error,
        Ok(batch) => panic!("no raise: a batch {}", batch.is_some()),
    }
}

fn pins() {
    let _ = PIN_CHECK.set(|_, _, _| Ok(()));
}

/// `refined(tmp_path, "mysql", case, variant).original`: the corpus project's first query.
fn artifact(case: &str) -> Artifact {
    artifact_in(&corpus(case))
}

fn corpus(case: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus/project")
        .join(case)
        .join("mysql")
}

/// The `result` query of the project in `dir`.
fn artifact_in(dir: &Path) -> Artifact {
    let case = dir.display();
    let Ok(context) = _prepare_emission_context(dir, &"contract.json".into()) else {
        panic!("{case}: no emission context")
    };
    let Outcome::EmissionOutcome(outcome) = _emit_owner(
        &context,
        result_owner(&context),
        "mysql",
        ProjectSQLLiteralPolicy::PreserveLiterals,
        false,
    ) else {
        panic!("{case}: not an emission outcome")
    };
    Artifact::EmissionArtifact(outcome.artifact.clone().expect("verified"))
}

/// The cases' artifact. The Python tests used G_emission_table_bag's `table result`, whose
/// SQLSelect 0.2.3 cannot open on MySQL (`verify_mysql_text_packet_capacity` raises
/// AttributeError: 'SQLSelect' object has no attribute 'bodies', in the oracle as here); this
/// row query over the same source opens.
/// The project's `result` query (`build_case` emits that one).
fn result_owner(
    context: &pietto_emit::_project::project_sql_emission_cli::_EmissionContext,
) -> &Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence> {
    (context.owners.iter())
        .find(|o| o.identity.declared_name == "result")
        .expect("a result owner")
}

fn bag() -> Artifact {
    artifact("A_window_frame/rows")
}

/// `_pietto_execution_mysql_access.access()` on the scripted server's port and CA.
fn access(port: u16) -> Arc<MySQLAccess> {
    Arc::new(MySQLAccess {
        host: "127.0.0.1".to_owned(),
        port: i64::from(port),
        database: "phase66".to_owned(),
        user: "pietto_query".to_owned(),
        password: "not-a-live-secret".to_owned(),
        ca_file: scripted::ca_file(),
        account: "pietto_query@%".to_owned(),
        roles: "NONE".to_owned(),
        verify_identity: false,
        loopback_tls_exception: true,
        transaction_observation: "performance_schema_own_transaction".to_owned(),
    })
}

fn premise(access: &Arc<MySQLAccess>, artifact: &Artifact) -> Arc<MySQLDeploymentPremise> {
    Arc::new(MySQLDeploymentPremise {
        access: access.clone(),
        sources: artifact.fields().sources().to_vec(),
        schemas: vec!["phase66".to_owned()],
        basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
        verify: Verify::Trust,
    })
}

/// `prepare_execution(artifact, access, limits=limits[, mysql_deployment=premise])`.
fn request(
    artifact: &Artifact,
    a: &Arc<MySQLAccess>,
    limits: ExecutionLimits,
    with_premise: bool,
) -> Arc<ExecutionRequest> {
    pins();
    prepare_execution(
        artifact,
        PostgresAccessOrMySQLAccess::MySQLAccess(a.clone()),
        Arc::new(limits),
        "stable",
        None,
        None,
        None,
        with_premise.then(|| premise(a, artifact)),
        "",
        None,
        None,
    )
    .expect("a request")
}

/// `MySQLExecution(prepare_execution(artifact, access, limits=limits, mysql_deployment=...))`.
fn owner(artifact: &Artifact, port: u16, limits: ExecutionLimits) -> MySQLExecution {
    let request = request(artifact, &access(port), limits, true);
    MySQLExecution::new(CompiledExecution::Plain(request)).expect("an owner")
}

/// `_pietto_execution_refinement.capabilities(artifact)`.
fn capabilities(artifact: &Artifact) -> Vec<Arc<RetainedSourceRequirement>> {
    (artifact.fields().sources().iter())
        .map(|source| {
            Arc::new(RetainedSourceRequirement {
                source: source.clone(),
                provider: "explicit-fixture-provider".to_owned(),
                version: "v1".to_owned(),
                revision: "r1".to_owned(),
                registry_namespace: source.namespace.clone(),
                registry_name: "registry".to_owned(),
                definition: "explicit fixture view definition".to_owned(),
                token_columns: vec!["key0".to_owned()],
                role: "pietto_query".to_owned(),
                provider_guarantee: "Fixture declaration only; fresh native admission is separate."
                    .to_owned(),
            })
        })
        .collect()
}

/// `refined(tmp_path, "mysql", case, variant)`.
fn refined(artifact: &Artifact) -> Arc<RefinedQuery> {
    prepare_refinement(
        artifact,
        &capabilities(artifact),
        &Arc::new(TieRefinement::default()),
        None,
        None,
    )
    .expect("a refinement")
}

fn code(result: Result<(), MySQLError>) -> (String, String) {
    raised(&result.expect_err("a refusal"))
}

fn exec(code: &str) -> (String, String) {
    ("ExecutionError".to_owned(), code.to_owned())
}

/// The source and the row query's result as a healthy MySQL 8.4 serves them.
fn world(artifact: &Artifact) -> World {
    let columns = vec![
        col("order.id", LONGLONG, NOT_NULL, BINARY),
        col("flag value", TINY, 0, BINARY),
        col("text `\"é", VAR_STRING, NOT_NULL, UTF8MB4_BIN),
        col("amount value", NEWDECIMAL, NOT_NULL, BINARY),
        col("ratio value", DOUBLE, NOT_NULL, BINARY),
    ];
    let table = Relation {
        kind: "BASE TABLE".to_owned(),
        engine: Some("InnoDB".to_owned()),
        show: vec![
            "CREATE TABLE `phase66 source é` (\n  `order.id` bigint NOT NULL\n) ENGINE=InnoDB"
                .to_owned(),
        ],
        columns,
    };
    World {
        account: "pietto_query@%".to_owned(),
        roles: "NONE".to_owned(),
        database: "phase66".to_owned(),
        server_uuid: "5a1e0000-0000-4000-8000-000000000066".to_owned(),
        packet: 67_108_864,
        relations: HashMap::from([((SOURCE.0.to_owned(), SOURCE.1.to_owned()), table)]),
        registry: HashMap::new(),
        query: String::from_utf8(artifact.fields().rendered().sql.clone()).expect("UTF-8"),
        params: 0,
        result: vec![
            col("record_id", LONGLONG, NOT_NULL, BINARY),
            col("earliest", LONGLONG, NOT_NULL, BINARY),
            col("latest", LONGLONG, NOT_NULL, BINARY),
        ],
        rows: vec![row(1), row(2)],
        cut: None,
    }
}

fn row(id: i64) -> Vec<Bin> {
    vec![Bin::Int(id), Bin::Int(id), Bin::Int(id)]
}

fn healthy() -> impl Fn(&mut Session, &Cmd) -> Option<Reply> + Send + Sync + 'static {
    |_: &mut Session, _: &Cmd| None
}

fn raised(error: &MySQLError) -> (String, String) {
    match error {
        MySQLError::Raised(r) => (r.class.to_owned(), r.message.clone()),
        MySQLError::Driver(e) => (e.class.to_owned(), e.message.clone()),
    }
}

fn mysql_failure(
    failure: Option<&ExecutionFailure>,
) -> Option<(String, String, Option<String>, Option<i64>)> {
    match failure? {
        ExecutionFailure::MySQLFailure(f) => Some((
            f.phase.clone(),
            f.kind.clone(),
            f.sqlstate.clone(),
            f.vendor_code,
        )),
        ExecutionFailure::ExecutionFailureBase(f) => {
            Some((f.phase.clone(), f.kind.clone(), f.sqlstate.clone(), None))
        }
    }
}

/// The scripted server's healthy session carries a whole attempt: two rows, then COMMIT.
#[test]
fn a_healthy_scripted_session_delivers_and_commits() {
    let artifact = bag();
    let server = Server::start(world(&artifact), healthy());
    delivers_two_rows(
        &mut owner(&artifact, server.port, ExecutionLimits::default()),
        &server,
    );
}

/// `max_rows` counts what is delivered, not the rows of the catalog reads: this source has five
/// columns, which the qualification reads as five rows.
#[test]
fn a_row_limit_leaves_the_catalog_reads_alone() {
    let artifact = bag();
    let server = Server::start(world(&artifact), healthy());
    let limits = ExecutionLimits {
        max_rows: 2,
        ..ExecutionLimits::default()
    };
    delivers_two_rows(&mut owner(&artifact, server.port, limits), &server);
}

/// The owner's attempt delivers one batch of two rows, then ends: source EOF, COMMIT.
fn delivers_two_rows(owner: &mut MySQLExecution, server: &Server) {
    let batch = match owner.__next__() {
        Ok(batch) => batch,
        Err(e) => panic!("{:?} after {:#?}", raised(&e), server.events()),
    };
    assert_eq!(
        batch
            .expect("rows")
            ._batch
            .as_ref()
            .expect("open")
            .num_rows(),
        2
    );
    assert!(
        owner
            .__next__()
            .map_err(|e| raised(&e))
            .expect("the end")
            .is_none()
    );
    let o = owner.outcome();
    assert_eq!(
        (
            o.source.as_str(),
            o.transaction.as_str(),
            o.delivery.as_str(),
            o.rows
        ),
        ("EOF", "COMMIT_ACK", "COMPLETE", 2)
    );
    assert_eq!(server.queries(0).last().map(String::as_str), Some("COMMIT"));
}

/// Rows of one BIGINT column `v`, as `_scripted_statement` scripted them.
fn bigint_world(artifact: &Artifact, rows: &[i64]) -> World {
    let mut w = world(artifact);
    w.rows = rows.iter().map(|id| row(*id)).collect();
    w
}

/// The data connection's `COM_STMT_EXECUTE` answered by these packets (after the metadata).
fn on_execute(
    packets: Vec<Vec<u8>>,
    result: Vec<scripted::mysql::Col>,
) -> impl Fn(&mut Session, &Cmd) -> Option<Reply> + Send + Sync + 'static {
    move |s: &mut Session, cmd: &Cmd| match cmd {
        Cmd::Execute(_) => {
            let mut out = binary_head(&result, s.status());
            out.extend(packets.iter().cloned());
            Some(Reply::Packets(out))
        }
        _ => None,
    }
}

fn result_cols(artifact: &Artifact) -> Vec<scripted::mysql::Col> {
    world(artifact).result
}

// ---- test_execution_mysql.py ----

/// `test_exact_mysql_product_entry_shapes`: a guarded owner holds the guarded request's own
/// execution, refines exactly when the program does, opens nothing, and the PostgreSQL owner
/// refuses it. (`MySQLExecution(ObservedGuardRequest(...))` is a type error here:
/// `CompiledExecution` has no observed variant; the repr's secret is the shell's.)
#[test]
fn exact_mysql_product_entry_shapes() {
    pins();
    let cases = [
        (29, "no_request"),
        (1, "bag_one"),
        (25, "right_limit_0"),
        (27, "right_limit_1"),
        (53, "path_whole_positive"),
        (49, "refined_pages"),
        (51, "refined_violation_outside_page"),
    ];
    for (index, name) in cases {
        let preparation = guard_fixture::prepared(index, name, "mysql");
        let is_refined = name.starts_with("refined");
        let query = is_refined.then(|| {
            let output = prepare_guarded_output(&preparation, None).expect("guarded output");
            prepare_refinement(
                &preparation.artifact,
                &capabilities(&preparation.artifact),
                &Arc::new(TieRefinement::default()),
                Some(output),
                None,
            )
            .expect("a refinement")
        });
        let request = prepare_guarded_execution(
            &preparation,
            PostgresAccessOrMySQLAccess::MySQLAccess(access(3306)),
            Arc::new(ExecutionLimits::default()),
            "stable",
            None,
            query,
            false,
            None,
            "",
            None,
        )
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let owner = MySQLExecution::new(CompiledExecution::Guarded(request.clone()))
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert!(Arc::ptr_eq(&owner.request, &request.execution), "{name}");
        assert!((owner.guarded_request.as_ref()).is_some_and(|g| Arc::ptr_eq(g, &request)));
        assert_eq!(owner.refined_request.is_some(), is_refined, "{name}");
        assert!(
            owner.identity().is_none() && owner.control_joined(),
            "{name}"
        );
        let pg = PostgresExecution::new(CompiledExecution::Guarded(request));
        assert!(
            matches!(&pg, Err(OwnerError::Raised(r)) if r.message == "EXECUTION_TARGET"),
            "{name}"
        );
    }
}

/// A guarded run (`no_request`: no subject, so the data statement) verifies the owner's own guard
/// context at each step (`MySQLGuardContext::verify_owned`) and delivers its rows.
#[test]
fn guarded_run_verifies_its_own_context_and_delivers_rows() {
    pins();
    let preparation = guard_fixture::prepared(29, "no_request", "mysql");
    let artifact = &preparation.artifact;
    let guarded = |a: &Arc<MySQLAccess>| {
        prepare_guarded_execution(
            &preparation,
            PostgresAccessOrMySQLAccess::MySQLAccess(a.clone()),
            Arc::new(ExecutionLimits::default()),
            "stable",
            None,
            None,
            false,
            Some(premise(a, artifact)),
            "",
            None,
        )
        .expect("a guarded request")
    };
    let tables = ["phase66 lhs é", "phase66 rhs é"].map(|t| (t.to_owned(), None));
    let mut w = closure_world(artifact, &[], &tables, "utf8mb4_0900_bin", &HashMap::new());
    for relation in w.relations.values_mut() {
        relation.columns = vec![
            col("order.id", LONGLONG, NOT_NULL, BINARY),
            col("key value", LONGLONG, 0, BINARY),
        ];
    }
    let data = statement_for(&guarded(&access(3306)).program, "data", None)
        .and_then(|s| render_guard(&s))
        .expect("the data statement");
    w.query = String::from_utf8(data.sql).expect("UTF-8");
    w.result = vec![
        col("left_id", LONGLONG, NOT_NULL, BINARY),
        col("right_key", LONGLONG, 0, BINARY),
    ];
    w.rows = vec![
        vec![Bin::Int(1), Bin::Int(10)],
        vec![Bin::Int(2), Bin::Null],
    ];
    // Also where the first run of the guarded statement ends without memory for its tables.
    for failed in [0, 1] {
        let script = without_memory(OWN_TABLE, failed, Vec::new());
        let server = Server::start(w.clone(), script);
        let request = guarded(&access(server.port));
        let mut owner = MySQLExecution::new(CompiledExecution::Guarded(request)).expect("an owner");
        delivers_two_rows(&mut owner, &server);
        assert_eq!(owner.outcome().notes.len(), failed);
    }
}

/// A CTE whose last column tells its readers which rows it keeps has it in a guard statement
/// too, which names the columns of each CTE again. `render_guard` verifies what it writes.
#[test]
fn a_guard_statement_names_the_kept_column_of_a_cte() {
    let preparation = guard_fixture::edited(27, "right_limit_1", "mysql", "kept", |line| {
        let value = line.replace(
            r"    from rhs\n    select:\n        id\n        key\n    order by id\n    limit 1\n",
            r"    from rhs\n    where key != 0\n    select:\n        id\n        key = 100 / key\n",
        );
        let on = r"inner join r on lhs.id == r.id\n";
        let read = value.replace(on, &format!(r"{on}    where r.key > 5\n"));
        assert!(line.len() < value.len() && value.len() < read.len());
        read
    });
    let access = access(3306);
    let request = prepare_guarded_execution(
        &preparation,
        PostgresAccessOrMySQLAccess::MySQLAccess(access.clone()),
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        None,
        false,
        Some(premise(&access, &preparation.artifact)),
        "",
        None,
    )
    .expect("a guarded request");
    let written = preparation.artifact.fields().rendered().sql.clone();
    let written = String::from_utf8(written).expect("UTF-8");
    assert_eq!(written.matches(" AS `kept` FROM ").count(), 1, "{written}");
    for kind in ["data", "guard", "combined"] {
        let guard = statement_for(&request.program, kind, None).and_then(|s| render_guard(&s));
        let sql = String::from_utf8(guard.expect(kind).sql).expect("UTF-8");
        let marker = "`__pietto_guard_materialization`";
        let header = format!("`kept`, {marker}) AS (SELECT ");
        assert_eq!(sql.matches(&header).count(), 1, "{sql}");
        let read = format!("`b`.`kept`, MAX(1) OVER () AS {marker} FROM (");
        assert_eq!(sql.matches(&read).count(), 1, "{sql}");
    }
}

/// `test_ordinary_and_unguarded_refinement_keep_mysql_authority`.
#[test]
fn ordinary_and_unguarded_refinement_keep_mysql_authority() {
    pins();
    let q = refined(&bag());
    let a = access(3306);
    let limits = || Arc::new(ExecutionLimits::default());
    let mysql = || PostgresAccessOrMySQLAccess::MySQLAccess(a.clone());
    let requests = || {
        [
            CompiledExecution::Plain(request(&q.original, &a, ExecutionLimits::default(), false)),
            CompiledExecution::Refined(
                prepare_refined_execution(&q, mysql(), limits(), "stable", None, "", None)
                    .expect("a refined request"),
            ),
        ]
    };
    for request in requests() {
        let owner = MySQLExecution::new(request).expect("an owner");
        assert_eq!(
            owner.request.artifact.fields().rendered().sql,
            q.original.fields().rendered().sql
        );
        assert!(owner.guarded_request.is_none());
    }
    for request in requests() {
        let pg = PostgresExecution::new(request);
        assert!(matches!(&pg, Err(OwnerError::Raised(r)) if r.message == "EXECUTION_TARGET"));
    }
    let pg = Arc::new(PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port: 5432,
        database: "lab".to_owned(),
        user: "reader".to_owned(),
        password: "not-live".to_owned(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    });
    let refused = prepare_execution(
        &q.original,
        PostgresAccessOrMySQLAccess::PostgresAccess(pg),
        limits(),
        "stable",
        None,
        None,
        None,
        None,
        "",
        None,
        None,
    );
    assert!(matches!(&refused, Err(r) if r.message == "EXECUTION_TARGET"));
}

/// `test_mysql_native_connection_disables_attributes_and_trace_context`: both private sessions
/// (data and control) log in without CLIENT_CONNECT_ATTRS and send no attributes, and no
/// command carries query attributes (the trace context Connector/Python would propagate).
#[test]
fn mysql_native_connection_disables_attributes_and_trace_context() {
    let artifact = bag();
    let server = Server::start(world(&artifact), healthy());
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    owner.open().map_err(|e| raised(&e)).expect("open");
    owner.close();
    let logins = server.logins();
    assert_eq!(logins.iter().map(|l| l.conn).collect::<Vec<_>>(), [0, 1]);
    for login in &logins {
        assert_eq!(login.flags & scripted::mysql::CONNECT_ATTRS, 0, "{login:?}");
        assert!(!login.attributes, "{login:?}");
        assert_eq!(
            (login.user.as_str(), login.plugin.as_str()),
            ("pietto_query", "caching_sha2_password")
        );
    }
    assert!(
        server
            .queries(1)
            .iter()
            .any(|q| q.starts_with("SELECT t.THREAD_ID"))
    );
    assert!(
        !server
            .events()
            .iter()
            .any(|e| matches!(e, Event::Attributes(..)))
    );
}

/// `test_only_explain_plan_note_has_a_purpose_bound_exception`: a control read whose result
/// carries a warning is refused (`MYSQL_CONTROL_WARNING`) unless it is an EXPLAIN read with only
/// the plan note 1003, which is recorded as `explain_notes`.
#[test]
fn only_explain_plan_note_has_a_purpose_bound_exception() {
    let cases = [
        (true, ("Note", 1003, "rewritten plan"), true),
        (false, ("Note", 1003, "rewritten plan"), false),
        (true, ("Warning", 3135, "mode warning"), false),
        (true, ("Note", 9999, "unknown"), false),
    ];
    for (explain, (level, code, message), accepted) in cases {
        let control = if explain {
            Control::Explain
        } else {
            Control::Read
        };
        let artifact = bag();
        let script = move |s: &mut Session, cmd: &Cmd| match cmd {
            Cmd::Query(sql) if sql.starts_with("EXPLAIN SELECT ") => {
                Some(Reply::Packets(vec![ok(s.status(), 1)]))
            }
            Cmd::Query(sql) if sql == "SHOW WARNINGS" => Some(Reply::Packets(simple_result(
                &["Level", "Code", "Message"],
                &[vec![
                    Some(level.to_owned()),
                    Some(code.to_string()),
                    Some(message.to_owned()),
                ]],
                s.status(),
            ))),
            _ => None,
        };
        let server = Server::start(world(&artifact), script);
        let owner = owner(&artifact, server.port, ExecutionLimits::default());
        let mut connection = Connection::new();
        connection
            .connect(&ConnectParams {
                host: "127.0.0.1",
                port: server.port,
                database: "phase66",
                user: "pietto_query",
                password: "not-a-live-secret",
                connection_timeout: 5,
                read_timeout: 5,
                write_timeout: 2,
                ssl_ca: &scripted::ca_file(),
                verify_identity: false,
            })
            .expect("a connection");
        let read = read_control(
            &owner,
            &mut connection,
            Channel::Data,
            "EXPLAIN SELECT * FROM `v`",
            &[],
            control,
        );
        if accepted {
            let (metadata, rows) = read.map_err(|e| raised(&e)).expect("accepted");
            assert!(metadata.is_empty() && rows.is_empty());
            let notes = Native::List(vec![Native::List(vec![
                Native::Str("Note".into()),
                Native::Int(1003.into()),
            ])]);
            assert!(
                owner
                    .control_events()
                    .contains(&("explain_notes", vec![notes]))
            );
        } else {
            assert_eq!(
                raised(&read.expect_err("refused")),
                exec("MYSQL_CONTROL_WARNING")
            );
        }
    }
}

/// `test_native_submission_is_bound_to_original_authority`: on an open attempt a submission
/// whose SQL, purpose or arguments differ from the request's, or a statement the owner did not
/// submit, is refused before anything reaches the server.
#[test]
fn native_submission_is_bound_to_original_authority() {
    use pietto_plan::_project::project_sql_emission_parameters::PyValue;
    let artifact = bag();
    let sql = artifact.fields().rendered().sql.clone();
    let mut damaged = sql.clone();
    damaged.extend_from_slice(b"; SELECT 1");
    let damages: [(Vec<u8>, Vec<PyValue>, &'static str); 3] = [
        (damaged, Vec::new(), "query"),
        (sql.clone(), Vec::new(), "page"),
        (sql.clone(), vec![PyValue::Int(1.into())], "query"),
    ];
    for (sql, arguments, purpose) in damages {
        let server = Server::start(world(&artifact), healthy());
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        owner.open().map_err(|e| raised(&e)).expect("open");
        let refused = owner._submit(sql, arguments, purpose).map(|_| ());
        let (class, code) = code(refused);
        assert_eq!(class, "ExecutionError", "{code}");
        assert!(
            !server
                .commands(0)
                .iter()
                .any(|c| matches!(c, Cmd::Prepare(_)))
        );
        owner.close();
    }
    let server = Server::start(world(&artifact), healthy());
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    owner.open().map_err(|e| raised(&e)).expect("open");
    let foreign = NativeStatement::new(sql, Vec::new(), "query");
    assert_eq!(
        code(owner._verify_submission(&foreign)),
        exec("MYSQL_STATEMENT_OWNER")
    );
    owner.close();
}

/// `test_unstarted_control_thread_can_be_cleaned_without_a_join_error`.
#[test]
fn unstarted_control_thread_can_be_cleaned_without_a_join_error() {
    let artifact = bag();
    let owner = owner(&artifact, 3306, ExecutionLimits::default());
    let mut control = MySQLControl::new(owner.control(), "offline");
    control.interrupted().expect("an unstarted interrupt");
    control.join();
    assert!(control.thread.is_none() && control.joined());
}

/// `test_native_epoch_requires_same_server_and_explicit_control_context`: the control
/// connection's epoch must name the data session's server, account, role and database in the
/// full ten-column shape; otherwise `MYSQL_TRANSACTION_OBSERVATION_REQUIRED`.
#[test]
fn native_epoch_requires_same_server_and_explicit_control_context() {
    for changed in ["server", "account", "role", "database", "epoch_shape"] {
        let artifact = bag();
        let w = world(&artifact);
        let mut epoch = w.epoch("REPEATABLE READ");
        match changed {
            "epoch_shape" => {
                epoch.pop();
            }
            field => {
                let at = [("server", 6), ("account", 7), ("role", 8), ("database", 9)];
                let (_, i) = at.iter().find(|(f, _)| *f == field).expect("field");
                epoch[*i] = Some("foreign".to_owned());
            }
        }
        let names: Vec<String> = (0..epoch.len()).map(|i| format!("c{i}")).collect();
        let script = move |s: &mut Session, cmd: &Cmd| match cmd {
            Cmd::Query(sql) if s.conn == 1 && sql.starts_with("SELECT t.THREAD_ID") => {
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                Some(Reply::Packets(simple_result(
                    &names,
                    &[epoch.clone()],
                    s.status(),
                )))
            }
            _ => None,
        };
        let server = Server::start(w, script);
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        let refused = owner.open();
        assert_eq!(
            code(refused),
            exec("MYSQL_TRANSACTION_OBSERVATION_REQUIRED"),
            "{changed}"
        );
        let data_epochs = (server.queries(0).iter())
            .filter(|q| q.starts_with("SELECT t.THREAD_ID"))
            .count();
        assert!(
            data_epochs >= 1,
            "{changed}: the data epoch was admitted first"
        );
    }
}

/// The control connection finds no transaction of the data session: the server ended the session
/// where it has no thread of it or the transaction is over, and otherwise does not record
/// transactions.
#[test]
fn a_session_that_the_server_ended_is_missing() {
    for (state, thread, label) in [
        (None, false, "MYSQL_SESSION_MISSING"),
        (Some("ROLLED BACK"), true, "MYSQL_SESSION_MISSING"),
        (None, true, "MYSQL_TRANSACTION_OBSERVATION_REQUIRED"),
    ] {
        let artifact = bag();
        let w = world(&artifact);
        let epoch = state.map(|state| {
            let mut epoch = w.epoch("REPEATABLE READ");
            epoch[2] = Some(state.to_owned());
            epoch
        });
        let script = move |s: &mut Session, cmd: &Cmd| match cmd {
            Cmd::Query(sql) if s.conn == 1 && sql.starts_with("SELECT t.THREAD_ID") => {
                let names: Vec<String> = (0..10).map(|i| format!("c{i}")).collect();
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                let rows: Vec<_> = epoch.clone().into_iter().collect();
                Some(Reply::Packets(simple_result(&names, &rows, s.status())))
            }
            Cmd::Query(sql) if sql.starts_with("SELECT THREAD_ID") => {
                let rows = Vec::from_iter(thread.then(|| vec![Some("107".to_owned())]));
                Some(Reply::Packets(simple_result(&["id"], &rows, s.status())))
            }
            _ => None,
        };
        let server = Server::start(w, script);
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        assert_eq!(code(owner.open()), exec(label), "{state:?} {thread}");
    }
}

/// `test_observed_source_eof_does_not_complete_early_consumer_delivery`: the source's EOF was
/// read with the first batch, then the consumer closes: source EOF, delivery INCOMPLETE (the
/// open transaction is rolled back, where the offline Python owner had none). The terminal
/// STOPPED_EARLY without a primary failure is what the public `end` says.
#[test]
fn observed_source_eof_does_not_complete_early_consumer_delivery() {
    let artifact = bag();
    let server = Server::start(world(&artifact), healthy());
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    assert!(
        owner
            .__next__()
            .map_err(|e| raised(&e))
            .expect("a batch")
            .is_some()
    );
    owner.close();
    let o = owner.outcome();
    assert_eq!(
        (
            o.source.as_str(),
            o.delivery.as_str(),
            o.transaction.as_str()
        ),
        ("EOF", "INCOMPLETE", "ROLLBACK_ACK")
    );
    assert_eq!(owner.terminal(), Some("STOPPED_EARLY"));
    assert!(
        o.primary.is_none() && o.cleanup_failures.is_empty(),
        "{o:?}"
    );
}

/// `max_rows` counts the rows that are delivered, not those of the catalog: an attempt whose
/// catalog reads give more rows than that delivers its two rows under a limit of two, and a limit
/// of one refuses the batch, not the admission.
#[test]
fn max_rows_does_not_count_catalog_rows() {
    let artifact = bag();
    let attempt = |max_rows: i64| {
        let server = Server::start(world(&artifact), healthy());
        let limits = ExecutionLimits {
            max_rows,
            ..ExecutionLimits::default()
        };
        let owner = owner(&artifact, server.port, limits);
        (owner, server)
    };
    let (mut two, server) = attempt(2);
    delivers_two_rows(&mut two, &server);
    let (mut one, _server) = attempt(1);
    assert_eq!(one.open().map_err(|e| raised(&e)), Ok(()));
    let refused = one.__next__().map(|b| b.is_some());
    assert_eq!(
        refused.map_err(|e| raised(&e)),
        Err((
            "ResultError".to_owned(),
            "EXECUTION_RESOURCE_LIMIT".to_owned()
        ))
    );
    assert_eq!(one.outcome().rows, 0);
}

/// A last batch that its checks refuse leaves its rows out, so the attempt records no source EOF:
/// a saved capture would else count the batches before it as the whole result.
#[test]
fn a_refused_last_batch_is_not_the_end_of_the_source() {
    let artifact = bag();
    let mut w = bigint_world(&artifact, &[1, 2, 3]);
    w.rows[2] = vec![Bin::Null, Bin::Null, Bin::Null];
    let server = Server::start(w, healthy());
    let limits = ExecutionLimits {
        batch_rows: 2,
        ..ExecutionLimits::default()
    };
    let mut owner = owner(&artifact, server.port, limits);
    let first = owner.__next__().map_err(|e| raised(&e)).expect("a batch");
    assert!(first.is_some());
    assert_eq!(raised(&next_err(&mut owner)).1, "NULL");
    let o = owner.outcome();
    assert_eq!((o.source.as_str(), o.rows), ("INCOMPLETE", 2));
}

/// The session that the controller ended at the deadline: each check that finds it ended first
/// names the deadline's flag, not a lost session. `cancel(true)` is the controller's own call, so
/// the reader's pause needs no clock.
#[test]
fn a_reader_past_the_deadline_is_refused_for_the_deadline() {
    let artifact = bag();
    let server = Server::start(bigint_world(&artifact, &[1, 2, 3]), healthy());
    let limits = ExecutionLimits {
        batch_rows: 1,
        ..ExecutionLimits::default()
    };
    let mut owner = owner(&artifact, server.port, limits);
    let first = owner.__next__().map_err(|e| raised(&e)).expect("a batch");
    assert!(first.is_some());
    assert!(owner.cancel(true).requested);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !(owner.control_events().iter()).any(|(name, _)| *name == "owned_socket_shutdown") {
        assert!(std::time::Instant::now() < until, "the session stays open");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let canceled = exec("EXECUTION_CANCELED");
    let qualification = owner.qualification().expect("qualified").clone();
    let refused = qualification.verify(&owner).expect_err("an ended session");
    assert_eq!((refused.class.to_owned(), refused.message), canceled);
    assert_eq!(raised(&next_err(&mut owner)), canceled);
    assert!(owner.deadline_expired());
}

/// `test_mysql_terminal_owner_fact_is_first_winner`.
#[test]
fn mysql_terminal_owner_fact_is_first_winner() {
    let artifact = bag();
    let owner = owner(&artifact, 3306, ExecutionLimits::default());
    let s = owner.cancel(false);
    assert_eq!(
        (s.requested, s.sent, s.observed, s.late),
        (true, false, false, false)
    );
    assert_eq!(owner.terminal(), Some("CANCELLED"));
    assert!(owner.outcome().cancel_requested);
    let s = owner.cancel(true);
    assert_eq!(
        (s.requested, s.sent, s.observed, s.late),
        (false, false, false, true)
    );
    assert_eq!(owner.terminal(), Some("CANCELLED"));
    assert!(!owner.deadline_expired());
}

fn source_key() -> (String, String) {
    (SOURCE.0.to_owned(), SOURCE.1.to_owned())
}

/// The queries the data connection sent after `SELECT @@sql_quote_show_create`.
fn catalog_reads(server: &Server) -> Vec<String> {
    let queries = server.queries(0);
    let at = (queries.iter())
        .position(|q| q == "SELECT @@sql_quote_show_create")
        .expect("the lexical context read");
    queries[at + 1..].to_vec()
}

/// `test_explicit_premise_reaches_metadata_but_does_not_replace_qualification`: with the
/// premise, the reader still needs the catalog: a source the catalog does not list is
/// `MYSQL_SOURCE_RELATION_MISSING` after one TABLES read, and no qualification exists.
#[test]
fn explicit_premise_reaches_metadata_but_does_not_replace_qualification() {
    let artifact = bag();
    let mut w = world(&artifact);
    w.relations.clear();
    let server = Server::start(w, healthy());
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    assert_eq!(code(owner.open()), exec("MYSQL_SOURCE_RELATION_MISSING"));
    let reads = catalog_reads(&server);
    assert!(reads[0].contains("information_schema.TABLES"), "{reads:?}");
    assert!(
        !reads[1..]
            .iter()
            .any(|q| q.contains("information_schema") || q.starts_with("SHOW"))
    );
    assert!(owner.qualification().is_none());
    let assurance: HashMap<_, _> = owner.assurance().into_iter().collect();
    assert_eq!(
        assurance["native_lifetime_protection"].as_deref(),
        Some("NOT_DEMONSTRATED")
    );
    assert_eq!(
        assurance["premise_compliance"].as_deref(),
        Some("NOT_INDEPENDENTLY_VERIFIED")
    );
}

/// `test_data_only_qualification_and_cross_attempt_grafts_never_create_live_authority`: a
/// qualification rebuilt from an open attempt's data verifies for no attempt, and an attempt's
/// own qualification verifies for no other attempt.
#[test]
fn data_only_qualification_and_cross_attempt_grafts_never_create_live_authority() {
    use pietto_exec::_project::project_execution_source::ConnectionIdentity;
    let artifact = bag();
    let server = Server::start(world(&artifact), healthy());
    let mut first = owner(&artifact, server.port, ExecutionLimits::default());
    let mut second = owner(&artifact, server.port, ExecutionLimits::default());
    first.open().map_err(|e| raised(&e)).expect("first");
    second.open().map_err(|e| raised(&e)).expect("second");
    let live = first
        .qualification()
        .expect("first's qualification")
        .clone();
    live.verify(&first).expect("its own attempt");
    let data = MySQLSourceQualification {
        owner: first.id(),
        request: first.request.clone(),
        connection: ConnectionIdentity::fresh(),
        context: live.context.clone(),
        epoch: live.epoch.clone(),
        objects: live.objects.clone(),
        edges: live.edges.clone(),
        security: live.security.clone(),
        definition_stability: live.definition_stability.clone(),
        native_lifetime_protection: live.native_lifetime_protection.clone(),
        premise_compliance: live.premise_compliance.clone(),
    };
    let identity = ("ExecutionError", "MYSQL_SOURCE_QUALIFICATION_IDENTITY");
    for (q, o) in [(&data, &first), (&data, &second), (&*live, &second)] {
        let refused = q.verify(o).expect_err("no authority");
        assert_eq!((refused.class, refused.message.as_str()), identity);
    }
    first.close();
    second.close();
}

/// A view source whose definition selects from `outside`.`t`.
fn view_world(artifact: &Artifact, definer: &str, body: &str) -> World {
    let mut w = world(artifact);
    let head = format!("CREATE ALGORITHM=UNDEFINED DEFINER=`root`@`%` SQL SECURITY {definer} VIEW");
    let source = w.relations.remove(&source_key()).expect("source");
    w.relations.insert(
        source_key(),
        Relation {
            kind: "VIEW".to_owned(),
            engine: None,
            show: vec![
                format!("{head} `{}` AS {body}", SOURCE.1),
                "utf8mb4".to_owned(),
                "utf8mb4_0900_bin".to_owned(),
            ],
            columns: source.columns,
        },
    );
    w
}

/// `test_discovered_dependency_cannot_widen_accepted_scope`: a view source reading
/// `outside`.`t` is `MYSQL_DEPLOYMENT_PREMISE_SCOPE` after three reads, and the reader never
/// asks the catalog about `outside`.
#[test]
fn discovered_dependency_cannot_widen_accepted_scope() {
    let artifact = bag();
    let body = "select `t`.`id` AS `id` from `outside`.`t`";
    let server = Server::start(view_world(&artifact, "DEFINER", body), healthy());
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    assert_eq!(code(owner.open()), exec("MYSQL_DEPLOYMENT_PREMISE_SCOPE"));
    let reads = catalog_reads(&server);
    assert!(
        reads[0].contains("information_schema.TABLES") && reads[1].starts_with("SHOW CREATE VIEW")
    );
    assert!(
        !server.queries(0).iter().any(|q| q.contains("'outside'")),
        "{reads:?}"
    );
    assert!(owner.qualification().is_none());
}

/// A source view over `phase66`.`t` whose first column is `form`, and that table.
fn computing_world(artifact: &Artifact, form: &str, tail: &str) -> World {
    let columns = world(artifact).relations[&source_key()].columns.clone();
    let quoted = |name: &str| format!("`{}`", name.replace('`', "``"));
    let select: Vec<String> = (columns.iter().enumerate())
        .map(|(i, c)| {
            let read = if i == 0 {
                form.to_owned()
            } else {
                format!("`x`.{}", quoted(&c.name))
            };
            format!("{read} AS {}", quoted(&c.name))
        })
        .collect();
    let body = format!("select {} from `phase66`.`t` `x`{tail}", select.join(","));
    let mut w = view_world(artifact, "INVOKER", &body);
    let table = Relation {
        kind: "BASE TABLE".to_owned(),
        engine: Some("InnoDB".to_owned()),
        show: vec!["CREATE TABLE `t` (`id` bigint) ENGINE=InnoDB".to_owned()],
        columns,
    };
    w.relations
        .insert(("phase66".to_owned(), "t".to_owned()), table);
    w
}

/// A source view with a computed column, a LIMIT or a GROUP BY delivers where the statement reads it
/// once and has no outer JOIN; the session has the optimizer switches off that the view needs off, and
/// for a view that needs none it is left alone.
#[test]
fn source_view_that_computes_delivers_in_a_statement_without_an_outer_join() {
    let artifact = bag();
    let exists = " where exists(select 1 from `phase66`.`t` `y` where (`y`.`order.id` = 1))";
    for (form, tail, off) in [
        (
            "`x`.`order.id`",
            " where (current_user() = 'pietto_query@%')",
            Some("'index_merge_intersection=off'"),
        ),
        ("cast(1 as signed)", "", None),
        ("(`x`.`order.id` is null)", "", None),
        ("(`x`.`order.id` + 1)", "", None),
        ("1", "", None),
        (
            "(case when (`x`.`order.id` > 1) then 1 else 0 end)",
            "",
            None,
        ),
        ("coalesce(`x`.`order.id`,0)", " limit 3", None),
        ("count(0)", " group by `x`.`order.id`", None),
        (
            "count(0)",
            " group by (`x`.`order.id` + 1e0)",
            Some("'derived_condition_pushdown=off'"),
        ),
        (
            "(`x`.`order.id` + 1)",
            " where (`x`.`order.id` in (1,2))",
            Some("'index_merge_intersection=off'"),
        ),
        (
            "`x`.`order.id`",
            exists,
            Some(
                "'index_merge_intersection=off,materialization=off,duplicateweedout=off,block_nested_loop=off',\
                 optimizer_search_depth=62",
            ),
        ),
    ] {
        let server = Server::start(computing_world(&artifact, form, tail), healthy());
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        delivers_two_rows(&mut owner, &server);
        let queries = server.queries(0);
        let set: Vec<&str> = (queries.iter())
            .filter_map(|q| q.strip_prefix("SET SESSION optimizer_switch="))
            .collect();
        assert_eq!(set, off.into_iter().collect::<Vec<_>>(), "{form}{tail}");
    }
}

/// A lower view supplies the month. Only a comparison relying on its English
/// spelling needs the language of the data session, once for the whole attempt.
#[test]
fn a_view_reads_the_date_language_only_for_a_comparison_that_needs_it() {
    const READ: &str = "SELECT @@SESSION.lc_time_names";
    let artifact = bag();
    let mut base = computing_world(&artifact, "`x`.`order.id`", "");
    let outer = base.relations.get_mut(&source_key()).expect("outer");
    let mut below = outer.clone();
    below.show[0] = below.show[0].replace(SOURCE.1, "below").replacen(
        " AS select ",
        " AS select monthname(date'2024-03-05') AS `m`,",
        1,
    );
    below
        .columns
        .insert(0, col("m", VAR_STRING, 0, UTF8MB4_BIN));
    outer.show[0] = outer.show[0].replace("`phase66`.`t`", "`phase66`.`below`");
    base.relations
        .insert(("phase66".to_owned(), "below".to_owned()), below);

    let ai = "utf8mb4_0900_ai_ci";
    let de = Some("de_DE");
    let lexical = Some(("ViewSourceError", "MYSQL_VIEW_LEXICAL_CONTEXT"));
    let invalid = Some(("ExecutionError", "MYSQL_NATIVE_CONTEXT"));
    let twice = " where ((`x`.`m` = 'Marz') or (`x`.`m` = 'April'))";
    let fixed = " where ((`x`.`m` collate utf8mb4_0900_ai_ci) = 'Marz')";
    let year = " where (date_format(date'2024-03-05','%Y') = '2024')";
    let both = " where (`x`.`m` = 'MARCH')";
    for (tail, made, locale, reads, error) in [
        ("", ai, de, 0, None),
        (year, ai, de, 0, None),
        (fixed, ai, de, 0, None),
        (twice, "utf8mb4_0900_bin", de, 0, None),
        (" where (`x`.`m` = 'MARZ')", ai, de, 0, lexical),
        (twice, ai, Some("en_US"), 1, None),
        (twice, ai, de, 1, lexical),
        (" where (lower(`x`.`m`) = 'marz')", ai, de, 1, lexical),
        (twice, ai, None, 1, invalid),
        (both, ai, Some("en_US"), 1, lexical),
        (both, ai, de, 1, lexical),
    ] {
        let mut world = base.clone();
        if tail == both {
            // Either way we must refuse. The language decides which view fails first.
            let key = ("phase66".to_owned(), "below".to_owned());
            let inner = world.relations.get_mut(&key).expect("below");
            inner.show[0].push_str(" where (monthname(date'2024-03-05') = 'March')");
            inner.show[2] = made.to_owned();
        }
        let view = world.relations.get_mut(&source_key()).expect("outer");
        view.show[0].push_str(tail);
        view.show[2] = made.to_owned();
        let server = Server::start(world, move |s: &mut Session, cmd: &Cmd| match cmd {
            Cmd::Query(sql) if sql == READ => Some(Reply::Packets(simple_result(
                &["@@SESSION.lc_time_names"],
                &[vec![locale.map(str::to_owned)]],
                s.status(),
            ))),
            _ => None,
        });
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        if let Some((class, label)) = error {
            assert_eq!(
                code(owner.open()),
                (class.to_owned(), label.to_owned()),
                "{tail}"
            );
            assert!(owner.qualification().is_none());
            if error == lexical {
                let source = owner.failed_premise().expect("the outer view");
                assert_eq!((&*source.namespace, &*source.name), SOURCE);
                let refused = source.view.as_ref().expect("a view");
                let why = refused.explanation.as_deref().expect("reason");
                let first = if tail == both && locale == de {
                    "below"
                } else {
                    SOURCE.1
                };
                assert!(why.starts_with(&format!("view phase66.{first} ")), "{why}");
            }
        } else {
            owner.open().map_err(|e| raised(&e)).expect(tail);
            owner.close();
        }
        let mut seen = Vec::new();
        for event in server.events() {
            if let Event::Cmd(conn, Cmd::Query(sql)) = event
                && sql.to_ascii_lowercase().contains("lc_time_names")
            {
                seen.push((conn, sql));
            }
        }
        assert_eq!(seen, vec![(0, READ.to_owned()); reads], "{made} {tail}");
    }
}

/// The catalog derives IS_NULLABLE for expressions too. Only direct projections down to a table
/// may use it as evidence, including a projection through another projection.
#[test]
fn a_mysql_view_proves_only_plain_projections() {
    use pietto_exec::_project::project_premise_verification::mysql_facts;

    let artifact = bag();
    for (form, nested, proven) in [
        ("`x`.`order.id`", false, true),
        ("ifnull(`x`.`order.id`,1)", false, false),
        ("`x`.`order.id`", true, true),
        ("ifnull(`x`.`order.id`,1)", true, false),
    ] {
        let mut world = computing_world(&artifact, form, "");
        if nested {
            let mut root = computing_world(&artifact, "`x`.`order.id`", "");
            let outer = root.relations.get_mut(&source_key()).expect("outer");
            outer.show[0] = outer.show[0].replace("`phase66`.`t`", "`phase66`.`below`");
            let mut below = world
                .relations
                .insert(source_key(), outer.clone())
                .expect("inner");
            below.show[0] = below.show[0].replace(SOURCE.1, "below");
            world
                .relations
                .insert(("phase66".to_owned(), "below".to_owned()), below);
        }
        let server = Server::start(world, |session: &mut Session, cmd: &Cmd| {
            if let Cmd::Query(sql) = cmd
                && sql.contains("IS_NULLABLE")
            {
                let rows = ["order.id", "amount value"]
                    .map(|name| vec![Some(name.to_owned()), Some("NO".to_owned())]);
                return Some(Reply::Packets(simple_result(
                    &["COLUMN_NAME", "IS_NULLABLE"],
                    &rows,
                    session.status(),
                )));
            }
            if let Cmd::Query(sql) = cmd
                && sql.starts_with("SELECT COLUMN_NAME,COLLATION_NAME ")
            {
                let rows = [vec![
                    Some("text `\"é".to_owned()),
                    Some("utf8mb4_0900_bin".to_owned()),
                ]];
                return Some(Reply::Packets(simple_result(
                    &["COLUMN_NAME", "COLLATION_NAME"],
                    &rows,
                    session.status(),
                )));
            }
            None
        });
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        owner.open().map_err(|e| raised(&e)).expect(form);
        let facts = mysql_facts(
            &owner,
            &RelationPremises {
                namespace: SOURCE.0.into(),
                name: SOURCE.1.into(),
                non_null: vec!["order.id".into(), "amount value".into()],
                keys: Vec::new(),
                collations: vec![("text `\"é".to_owned(), "utf8mb4_0900_bin".to_owned())],
            },
        )
        .map_err(|e| raised(&e))
        .expect("facts");
        assert!(
            facts
                .collations
                .contains(&("text `\"é".to_owned(), "utf8mb4_0900_bin".to_owned()))
        );
        assert!(
            facts.not_null.iter().any(|name| name == "amount value"),
            "{form} {nested}"
        );
        assert_eq!(
            facts.not_null.iter().any(|name| name == "order.id"),
            proven,
            "{form} {nested}"
        );
    }
}

/// What a view holds decides which statements may read it: one that reads it again, one that reads a
/// computed column behind an outer JOIN, and a count or a test over a subquery.
#[test]
fn a_statement_is_refused_by_how_it_reads_a_source_view() {
    let artifact = bag();
    let exists = " where exists(select 1 from `phase66`.`t` `y`)";
    let left = "SELECT 1 FROM `phase66`.`t` AS `a` LEFT JOIN VIEW AS `b` ON (1)";
    let right = "SELECT 1 FROM VIEW AS `a` LEFT JOIN `phase66`.`t` AS `b` ON (1)";
    let twice = "SELECT 1 FROM VIEW AS `a` INNER JOIN VIEW AS `b` ON (1)";
    let both = "SELECT 1 FROM `phase66`.`t` AS `a` WHERE NOT EXISTS (SELECT 1 FROM VIEW AS `b`) AND EXISTS (SELECT 1 FROM VIEW AS `c`)";
    let none = "SELECT 1 FROM `phase66`.`t` AS `a` WHERE NOT EXISTS (SELECT 1 FROM VIEW AS `b`)";
    let on = " left join `phase66`.`t` `z` on((`z`.`order.id` = (select max(`y`.`order.id`) from `phase66`.`t` `y`)))";
    let counted = "SELECT COUNT(DISTINCT `a`.`order.id`) FROM VIEW AS `a`";
    let highest = "(select max(`y`.`order.id`) from `phase66`.`t` `y`)";
    let union = " union select `y`.* from `phase66`.`t` `y`";
    let all = " union all select `y`.* from `phase66`.`t` `y`";
    let equal =
        "SELECT 1 FROM `phase66`.`t` AS `a` JOIN VIEW AS `b` ON (`b`.`order.id` = `a`.`order.id`)";
    let lookup = "SELECT 1 FROM `phase66`.`t` AS `a` JOIN VIEW AS `b` ON (`b`.`order.id` = `a`.`order.id` OR `b`.`order.id` IS NULL)";
    let member = "SELECT 5 IN (SELECT `b`.`order.id` FROM VIEW AS `b`)";
    let absent = "SELECT 1 WHERE 5 NOT IN (SELECT `b`.`order.id` FROM VIEW AS `b`)";
    let miss = Some(("VIEW_EXPRESSION", "UNION DISTINCT"));
    for (form, tail, sql, refused) in [
        ("`x`.`order.id`", union, equal, None),
        ("`x`.`order.id`", all, lookup, None),
        ("`x`.`order.id`", union, lookup, miss),
        ("`x`.`order.id`", union, member, miss),
        ("`x`.`order.id`", union, absent, miss),
        (
            "`x`.`order.id`",
            union,
            "SELECT ' OR x IS NULL' FROM VIEW",
            None,
        ),
        (
            "1",
            "",
            left,
            Some(("VIEW_COMPUTED_COLUMN", "computes order.id")),
        ),
        (
            "cast(1 as signed)",
            "",
            left,
            Some(("VIEW_COMPUTED_COLUMN", "computes order.id")),
        ),
        (
            "(`x`.`order.id` is null)",
            "",
            left,
            Some(("VIEW_COMPUTED_COLUMN", "computes order.id")),
        ),
        ("(`x`.`order.id` + 1)", "", left, None),
        ("1", "", right, None),
        ("1", " limit 9", left, None),
        (
            "1",
            " limit 9",
            twice,
            Some(("VIEW_READ_TWICE", "its LIMIT may choose")),
        ),
        ("1", "", twice, None),
        ("abs(`x`.`order.id`)", exists, left, None),
        (
            "abs(`x`.`order.id`)",
            on,
            both,
            Some(("VIEW_EXPRESSION", "has a LEFT JOIN whose condition holds")),
        ),
        ("abs(`x`.`order.id`)", on, none, None),
        ("abs(`x`.`order.id`)", exists, both, None),
        ("abs(`x`.`order.id`)", "", counted, None),
        (
            highest,
            "",
            counted,
            Some(("VIEW_COMPUTED_COLUMN", "computes order.id in a subquery")),
        ),
        (highest, " limit 9", counted, None),
        (highest, "", right, None),
    ] {
        let server = Server::start(computing_world(&artifact, form, tail), healthy());
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        owner.open().map_err(|e| raised(&e)).expect(form);
        let name = format!("`{}`.`{}`", SOURCE.0, SOURCE.1.replace('`', "``"));
        let read = admit_view_reads(&mut owner, &sql.replace("VIEW", &name));
        match refused {
            None => read.map_err(|e| raised(&e)).expect(sql),
            Some((label, says)) => {
                assert_eq!(code(read), exec(&format!("MYSQL_SOURCE_{label}")), "{sql}");
                let premise = owner.failed_premise().expect("a source");
                let sentence = premise
                    .view
                    .as_ref()
                    .and_then(|view| view.explanation.clone());
                assert!(sentence.is_some_and(|text| text.contains(says)), "{sql}");
            }
        }
    }
}

/// MySQL shows a view over a table that is gone with a warning, which is no unknown failure.
#[test]
fn a_source_view_over_a_table_that_is_gone_names_the_view() {
    let artifact = bag();
    let script = |s: &mut Session, cmd: &Cmd| {
        let shown = matches!(cmd, Cmd::Query(sql) if sql.starts_with("SHOW CREATE VIEW "));
        shown.then(|| {
            let names = [
                "View",
                "Create View",
                "character_set_client",
                "collation_connection",
            ];
            let row = names.map(|_| Some(SOURCE.1.to_owned())).to_vec();
            let mut packets = simple_result(&names, &[row], s.status());
            packets.pop();
            packets.push(eof(s.status(), 1));
            Reply::Packets(packets)
        })
    };
    let server = Server::start(computing_world(&artifact, "1", ""), script);
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    assert_eq!(code(owner.open()), exec("MYSQL_SOURCE_METADATA_REQUIRED"));
    let premise = owner.failed_premise().expect("a source");
    assert_eq!((&*premise.namespace, &*premise.name), SOURCE);
    let sentence = premise
        .view
        .as_ref()
        .and_then(|view| view.explanation.clone());
    assert!(sentence.is_some_and(|text| text.contains("cannot open view")));
}

/// MySQL merges a view and sends the integers that it computes in the type of the expression, which need
/// not be the catalog's: read from a view, not from a table.
#[test]
fn an_integer_of_a_source_view_has_any_width() {
    let artifact = bag();
    for view in [true, false] {
        let mut world = if view {
            computing_world(&artifact, "if((`x`.`order.id` > 1),1,2)", "")
        } else {
            world(&artifact)
        };
        world.result[0] = col("record_id", TINY, NOT_NULL, BINARY);
        for row in &mut world.rows {
            row[0] = Bin::Tiny(1);
        }
        let server = Server::start(world, healthy());
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        if view {
            delivers_two_rows(&mut owner, &server);
        } else {
            let refused = owner.__next__().map(|_| ()).expect_err("a changed type");
            assert_eq!(raised(&refused).1, "EXECUTION_METADATA");
        }
    }
}

/// A call that is not in the lists ends the attempt with the function's name and a sentence that
/// names the view; so does a form that the reader does not know.
#[test]
fn source_view_with_a_refused_call_or_form_names_it() {
    let artifact = bag();
    for (form, tail, label, function, says) in [
        (
            "current_user()",
            "",
            "MYSQL_VIEW_UNQUALIFIED_CALL",
            Some("current_user"),
            "reads the server",
        ),
        (
            "1",
            " where exists(select current_user() from `phase66`.`t` `y`)",
            "MYSQL_VIEW_UNQUALIFIED_CALL",
            Some("current_user"),
            "reads the server",
        ),
        (
            "rand()",
            "",
            "MYSQL_VIEW_UNQUALIFIED_CALL",
            Some("rand"),
            "another value at each call",
        ),
        (
            "`phase66`.`twice`(1)",
            "",
            "MYSQL_VIEW_UNQUALIFIED_CALL",
            Some("phase66.twice"),
            "not MySQL's own",
        ),
        (
            "get_lock('a',0)",
            "",
            "MYSQL_VIEW_UNQUALIFIED_CALL",
            Some("get_lock"),
            "reads the server",
        ),
        (
            "1",
            " group by `x`.`order.id` with rollup",
            "MYSQL_VIEW_TRAILING_SYNTAX",
            None,
            "at WITH ROLLUP",
        ),
    ] {
        let server = Server::start(computing_world(&artifact, form, tail), healthy());
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        assert_eq!(code(owner.open()).1, label, "{form}");
        let premise = owner.failed_premise().expect("a source");
        assert_eq!((&*premise.namespace, &*premise.name), SOURCE);
        let view = premise.view.as_ref().expect("a view");
        assert_eq!(view.function.as_deref(), function);
        let sentence = view.explanation.as_deref().expect("a sentence");
        assert!(sentence.contains(says), "{sentence}");
        assert!(owner.qualification().is_none());
    }
}

/// MySQL reads an indexed generated column in place of its expression. One that does not hold the
/// value ends an attempt that names what the expression reads, before any row is asked for; the
/// failure names it, though the statement does not. The same holds for an index over an expression,
/// and for an account from which the catalog hides the column.
#[test]
fn an_indexed_generated_column_that_rounds_what_the_statement_reads_is_refused() {
    let artifact = bag();
    let (column, index) = ("the generated column balance of ", "the index b of ");
    for (balance, key, shown, refused) in [
        ("float", "`balance`", true, Some(column)),
        ("float", "`balance`", false, Some(column)),
        ("bigint", "`balance`", true, None),
        ("bigint", "`balance`", false, None),
        ("bigint", "(cast(`order.id` as float))", true, Some(index)),
        ("bigint", "(cast(`order.id` as double))", true, None),
    ] {
        let mut w = world(&artifact);
        let source = w.relations.get_mut(&source_key()).expect("source");
        let mut column = col("balance", DOUBLE, 0, BINARY);
        column.extra = "STORED GENERATED";
        source.columns.extend(shown.then_some(column));
        source.show = vec![format!(
            "CREATE TABLE `{}` (\n  `order.id` bigint NOT NULL,\n  `balance` {balance} \
             GENERATED ALWAYS AS (abs(`order.id`)) STORED,\n  KEY `b` ({key})\n) \
             ENGINE=InnoDB",
            SOURCE.1
        )];
        let server = Server::start(w, healthy());
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        let Some(named) = refused else {
            delivers_two_rows(&mut owner, &server);
            continue;
        };
        assert_eq!(code(owner.open()).1, "MYSQL_SOURCE_READ_TIME_GENERATED");
        let premise = owner.failed_premise().expect("the source");
        assert_eq!(
            (&*premise.namespace, &*premise.name),
            (SOURCE.0, SOURCE.1),
            "{premise:?}"
        );
        let view = premise.view.as_ref().expect("why");
        let why = view.explanation.as_deref().unwrap_or_default();
        assert!(why.starts_with(&format!("{named}phase66.")), "{why}");
    }
}

/// Set when the COMMIT reaches the scripted server (the deadline-after-ACK test below).
static COMMIT_SENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The `forge-hooks` replacement of `MySQLExecution._started`: the attempt's start moves two
/// minutes back once the COMMIT has reached the server.
fn moved_after_commit() -> std::time::Duration {
    let sent = COMMIT_SENT.load(std::sync::atomic::Ordering::SeqCst);
    std::time::Duration::from_secs(if sent { 120 } else { 0 })
}

/// `test_deadline_after_commit_ack_preserves_commit_but_refuses_completion`: the COMMIT's ACK
/// arrives after the attempt's deadline: the transaction stays COMMIT_ACK, but the delivery
/// fails with the deadline's TimeoutError. The Python test moved `owner._started` back past its
/// limit when its patched `read_control` saw COMMIT; here the server's script does the same when
/// the COMMIT arrives, through the owner's `forge-hooks` seam, so the deadline falls between the
/// COMMIT and its ACK however long the attempt took (within its 60 s) and whatever the host load.
#[test]
fn deadline_after_commit_ack_preserves_commit_but_refuses_completion() {
    use pietto_emit::_project::forge_hooks::patch;
    use std::sync::atomic::Ordering;
    let artifact = bag();
    COMMIT_SENT.store(false, Ordering::SeqCst);
    let script = |s: &mut Session, cmd: &Cmd| {
        if s.conn == 0 && matches!(cmd, Cmd::Query(sql) if sql == "COMMIT") {
            COMMIT_SENT.store(true, Ordering::SeqCst);
        }
        None
    };
    let server = Server::start(world(&artifact), script);
    let limits = ExecutionLimits {
        seconds: 60.0,
        ..ExecutionLimits::default()
    };
    let mut owner = owner(&artifact, server.port, limits);
    let _moved = patch(
        "MySQLExecution._started",
        moved_after_commit as fn() -> std::time::Duration,
    );
    assert!(
        owner
            .__next__()
            .map_err(|e| raised(&e))
            .expect("a batch")
            .is_some()
    );
    let end = next_err(&mut owner);
    let o = owner.outcome();
    assert_eq!(raised(&end), exec("EXECUTION_FINALIZATION"), "{o:?}");
    assert_eq!(
        (o.transaction.as_str(), o.delivery.as_str()),
        ("COMMIT_ACK", "FAILED")
    );
    let primary = mysql_failure(o.primary.as_ref()).expect("a primary failure");
    assert_eq!(
        (primary.0.as_str(), primary.1.as_str()),
        ("completion", "TimeoutError")
    );
    assert!(owner.deadline_expired() && o.cancel_requested);
    assert_eq!(server.queries(0).last().map(String::as_str), Some("COMMIT"));
}

/// `test_a_statement_error_keeps_the_transaction_and_is_rolled_back`: a statement error
/// (1242, 21000) leaves MySQL's transaction open; finalization checks the original epoch on the
/// control connection and sends ROLLBACK on the data connection.
#[test]
fn a_statement_error_keeps_the_transaction_and_is_rolled_back() {
    let artifact = bag();
    let script = |_: &mut Session, cmd: &Cmd| match cmd {
        Cmd::Execute(_) => Some(Reply::Packets(vec![err(
            1242,
            "21000",
            "Subquery returns more than 1 row",
        )])),
        _ => None,
    };
    let server = Server::start(world(&artifact), script);
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    let error = next_err(&mut owner);
    assert_eq!(error.errno(), Some(1242));
    assert!(
        server
            .queries(1)
            .last()
            .expect("a control read")
            .starts_with("SELECT t.THREAD_ID")
    );
    assert_eq!(
        server.queries(0).last().map(String::as_str),
        Some("ROLLBACK")
    );
    let o = owner.outcome();
    assert_eq!(
        (
            o.transaction.as_str(),
            o.delivery.as_str(),
            o.cleanup_failures.len()
        ),
        ("ROLLBACK_ACK", "FAILED", 0)
    );
    let primary = mysql_failure(o.primary.as_ref()).expect("a primary failure");
    assert_eq!(
        (primary.0.as_str(), primary.2.as_deref()),
        ("query", Some("21000"))
    );
}

/// The file by which MySQL names a temporary table of its own.
const OWN_TABLE: &str = "./tmp/#sql1_d_1fc3";

/// The first `failed` statements end with MySQL's error 1146 for `table`, each after `rows`.
fn without_memory(
    table: &'static str,
    failed: usize,
    rows: Vec<Vec<u8>>,
) -> impl Fn(&mut Session, &Cmd) -> Option<Reply> + Send + Sync + 'static {
    let left = std::sync::atomic::AtomicUsize::new(failed);
    let missing = err(1146, "42S02", &format!("Table '{table}' doesn't exist"));
    let result = result_cols(&bag());
    move |s: &mut Session, cmd: &Cmd| {
        use std::sync::atomic::Ordering;
        let fails = matches!(cmd, Cmd::Execute(_))
            && (left.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))).is_ok();
        fails.then(|| {
            let mut out = Vec::new();
            if !rows.is_empty() {
                out = binary_head(&result, s.status());
                out.extend(rows.iter().cloned());
            }
            out.push(missing.clone());
            Reply::Packets(out)
        })
    }
}

/// How many statements the data connection sent that `are` such.
fn sent(server: &Server, are: impl Fn(&Cmd) -> bool) -> usize {
    server.commands(0).iter().filter(|cmd| are(cmd)).count()
}

/// The attempt ends with MySQL's error 1146 of its first run and is rolled back.
fn runs_once(owner: &mut MySQLExecution, server: &Server) {
    assert_eq!(next_err(owner).errno(), Some(1146));
    assert_eq!(sent(server, |cmd| matches!(cmd, Cmd::Execute(_))), 1);
    assert!(
        !server
            .queries(0)
            .iter()
            .any(|sql| sql.contains("big_tables"))
    );
    let o = owner.outcome();
    assert_eq!(
        (o.transaction.as_str(), o.delivery.as_str(), &*o.notes),
        ("ROLLBACK_ACK", "FAILED", &[][..])
    );
}

/// The server had no memory for a temporary table of its own: before any batch the attempt runs
/// once more in its own session, in a new transaction and with every check, and says so.
#[test]
fn a_statement_without_memory_for_its_tables_runs_a_second_time() {
    let artifact = bag();
    // At once, or after rows that the client had received and handed to nobody.
    for rows in [Vec::new(), vec![binary_row(&row(7)); 3]] {
        let script = without_memory(OWN_TABLE, 1, rows);
        let server = Server::start(world(&artifact), script);
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        delivers_two_rows(&mut owner, &server);
        assert_eq!(owner.outcome().notes, [SECOND_RUN]);
        assert_eq!(owner.outcome().cleanup_failures, []);
        assert_eq!(server.logins().len(), 2);
        let own = ["ROLLBACK", "SET ", "START ", "COMMIT"];
        let own: Vec<_> = (server.queries(0).into_iter())
            .skip_while(|sql| !sql.contains("time_zone="))
            .skip(1)
            .filter(|sql| own.iter().any(|word| sql.starts_with(word)))
            .collect();
        let begin = [
            "SET SESSION TRANSACTION ISOLATION LEVEL REPEATABLE READ",
            "START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY",
        ];
        let again = ["ROLLBACK", "SET SESSION big_tables=ON"];
        assert_eq!(own, [&begin[..], &again, &begin, &["COMMIT"]].concat());
        let queries = server.queries(0);
        let catalog = |run: &[String]| {
            let reads = |sql: &&String| sql.starts_with("SHOW") || sql.contains("information_");
            run.iter().filter(reads).cloned().collect::<Vec<_>>()
        };
        let runs: Vec<_> = (queries.split(|sql| sql.starts_with("START ")))
            .map(catalog)
            .collect();
        assert!(!runs[1].is_empty() && runs[1] == runs[2], "{queries:#?}");
    }
}

/// A second failure of the same kind is the attempt's own.
#[test]
fn a_statement_runs_at_most_twice() {
    let artifact = bag();
    let server = Server::start(
        world(&artifact),
        without_memory(OWN_TABLE, usize::MAX, vec![]),
    );
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    assert_eq!(next_err(&mut owner).errno(), Some(1146));
    assert_eq!(sent(&server, |cmd| matches!(cmd, Cmd::Execute(_))), 2);
    let o = owner.outcome();
    assert_eq!(
        (o.transaction.as_str(), o.delivery.as_str(), &*o.notes),
        ("ROLLBACK_ACK", "FAILED", &[SECOND_RUN][..])
    );
}

/// No second run where the limits turn it off, a table of the user is missing or a batch was
/// handed out.
#[test]
fn a_statement_runs_once_where_a_second_run_does_not_help_or_is_too_late() {
    let artifact = bag();
    let off = ExecutionLimits {
        second_run: false,
        ..ExecutionLimits::default()
    };
    for (table, limits) in [
        (OWN_TABLE, off),
        ("phase66.#sql1_d_1fc3", ExecutionLimits::default()),
        ("phase66.orders", ExecutionLimits::default()),
    ] {
        let server = Server::start(world(&artifact), without_memory(table, 1, vec![]));
        runs_once(&mut owner(&artifact, server.port, limits), &server);
    }
    let rows = vec![binary_row(&row(7)); 2];
    let server = Server::start(world(&artifact), without_memory(OWN_TABLE, 1, rows));
    let limits = ExecutionLimits {
        batch_rows: 1,
        ..ExecutionLimits::default()
    };
    let mut owner = owner(&artifact, server.port, limits);
    assert!(
        owner
            .__next__()
            .map_err(|e| raised(&e))
            .expect("a batch")
            .is_some()
    );
    assert!(
        owner
            .__next__()
            .map_err(|e| raised(&e))
            .expect("a batch")
            .is_some()
    );
    runs_once(&mut owner, &server);
    assert_eq!(owner.outcome().rows, 2);
}

/// Where the account may not change the setting, the first run's failure stands.
#[test]
fn a_refused_setting_leaves_the_failure_of_the_first_run() {
    let artifact = bag();
    let first = without_memory(OWN_TABLE, 1, vec![]);
    let script = move |s: &mut Session, cmd: &Cmd| match cmd {
        Cmd::Query(sql) if sql.contains("big_tables") => {
            Some(Reply::Packets(vec![err(1227, "42000", "Access denied")]))
        }
        cmd => first(s, cmd),
    };
    let server = Server::start(world(&artifact), script);
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    assert_eq!(next_err(&mut owner).errno(), Some(1146));
    let o = owner.outcome();
    assert_eq!(
        (o.transaction.as_str(), &*o.notes, o.cleanup_failures.len()),
        ("ROLLBACK_ACK", &[][..], 0)
    );
}

/// Both runs share the deadline of the attempt, and a cancel ends the second as it ends the first.
#[test]
fn a_second_run_has_the_deadline_and_the_cancel_of_the_attempt() {
    for cancels in [false, true] {
        let artifact = bag();
        let owned = Arc::new(OnceLock::<Arc<MySQLShared>>::new());
        let (control, first) = (owned.clone(), without_memory(OWN_TABLE, 1, vec![]));
        let script = move |s: &mut Session, cmd: &Cmd| {
            first(s, cmd).or_else(|| {
                let second = matches!(cmd, Cmd::Execute(_));
                if second && cancels {
                    control.get().expect("the control").cancel(false);
                }
                second.then_some(Reply::Silent)
            })
        };
        let server = Server::start(world(&artifact), script);
        let limits = ExecutionLimits {
            seconds: if cancels { 30.0 } else { 3.0 },
            ..ExecutionLimits::default()
        };
        let mut owner = owner(&artifact, server.port, limits);
        let _ = owned.set(owner.control());
        let since = std::time::Instant::now();
        let error = next_err(&mut owner);
        assert!(since.elapsed() < std::time::Duration::from_secs(8));
        let terminal = if cancels { "CANCELLED" } else { "DEADLINE" };
        assert_eq!(owner.terminal(), Some(terminal), "{error:?}");
        assert_eq!(owner.deadline_expired(), !cancels);
        assert_eq!(owner.outcome().notes, [SECOND_RUN]);
        assert_eq!(sent(&server, |cmd| matches!(cmd, Cmd::Execute(_))), 2);
    }
}

/// The socket can report its timeout before the controller wakes up. Move only the
/// owner's clock so that the two events have a fixed order, even on a busy host.
#[test]
fn a_driver_timeout_at_the_attempt_deadline_keeps_the_deadline() {
    use pietto_drivers::mysql::errors::MyError;
    use pietto_emit::_project::forge_hooks::patch;
    use std::time::Duration;

    let artifact = bag();
    let socket = |class| MyError::client(class, Some(3024), "timed out");
    let statement = MyError::from_server(3024, Some("HY000"), "statement timed out");
    for (error, terminal) in [
        (socket("ReadTimeoutError"), "DEADLINE"),
        (socket("ConnectionTimeoutError"), "DEADLINE"),
        (socket("WriteTimeoutError"), "DEADLINE"),
        (statement, "FAILED"),
    ] {
        let server = Server::start(world(&artifact), healthy());
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        owner.open().expect("open");
        let _moved = patch(
            "MySQLExecution._started",
            (|| Duration::from_secs(120)) as fn() -> Duration,
        );
        let class = error.class;
        owner._failed(&error.into(), "query");
        assert_eq!(owner.terminal(), Some(terminal), "{class}");
        assert_eq!(owner.deadline_expired(), terminal == "DEADLINE");
        assert_eq!(owner.outcome().cancel_requested, terminal == "DEADLINE");
        let primary = mysql_failure(owner.outcome().primary.as_ref()).expect("driver failure");
        assert_eq!(primary.1, class);
        assert_eq!(primary.3, Some(3024));
    }
}

/// A read past the route's 10 seconds leaves the session busy: the attempt closes the connection
/// and sends it no other command, for a ping or a ROLLBACK would wait another 10 seconds.
#[test]
fn a_read_past_its_wait_closes_the_connection() {
    let artifact = bag();
    let script =
        |_: &mut Session, cmd: &Cmd| matches!(cmd, Cmd::Execute(_)).then_some(Reply::Silent);
    let server = Server::start(world(&artifact), script);
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    let error = next_err(&mut owner);
    assert_eq!(raised(&error).0, "ReadTimeoutError");
    assert_eq!(owner.terminal(), Some("FAILED"));
    assert!(!owner.deadline_expired());
    let sent = server.commands(0);
    assert!(matches!(sent.last(), Some(Cmd::Execute(_))), "{sent:#?}");
    let o = owner.outcome();
    assert_eq!(
        (
            o.transaction.as_str(),
            o.delivery.as_str(),
            o.cleanup.as_str(),
            o.cleanup_failures.len()
        ),
        ("UNKNOWN", "FAILED", "LOCAL_CLOSED_REMOTE_UNOBSERVED", 0)
    );
}

/// `test_catalog_persistent_table_does_not_qualify_temporary_shadow`.
#[test]
fn catalog_persistent_table_does_not_qualify_temporary_shadow() {
    let artifact = bag();
    let mut w = world(&artifact);
    let source = w.relations.get_mut(&source_key()).expect("source");
    source.show = vec![format!(
        "CREATE TEMPORARY TABLE `{}` (`id` bigint) ENGINE=MyISAM",
        SOURCE.1
    )];
    let server = Server::start(w, healthy());
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    assert_eq!(code(owner.open()), exec("MYSQL_SOURCE_PERSISTENT_IDENTITY"));
    assert!(owner.qualification().is_none());
}

fn view_text(below: &[&str]) -> String {
    (below.iter())
        .map(|b| format!("select `x`.`id` AS `id` from `{b}` `x`"))
        .collect::<Vec<_>>()
        .join(" union all ")
}

fn id_columns() -> Vec<scripted::mysql::Col> {
    vec![col("id", LONGLONG, NOT_NULL, BINARY)]
}

/// `_source_closure(root, shape, size)` as catalog objects in schema `phase66`: views (their
/// bodies, invoker security, `collation`) and tables (an exact SHOW CREATE byte length or none).
fn closure_world(
    artifact: &Artifact,
    views: &[(String, String)],
    tables: &[(String, Option<usize>)],
    collation: &str,
    engines: &HashMap<String, String>,
) -> World {
    let mut w = world(artifact);
    w.relations.clear();
    let head = "CREATE ALGORITHM=UNDEFINED DEFINER=`root`@`%` SQL SECURITY INVOKER";
    for (name, body) in views {
        let relation = Relation {
            kind: "VIEW".to_owned(),
            engine: None,
            show: vec![
                format!("{head} VIEW `{name}` AS {body}"),
                "utf8mb4".to_owned(),
                collation.to_owned(),
            ],
            columns: id_columns(),
        };
        w.relations
            .insert(("phase66".to_owned(), name.clone()), relation);
    }
    for (name, length) in tables {
        let engine = engines
            .get(name)
            .cloned()
            .unwrap_or_else(|| "InnoDB".to_owned());
        let mut text = format!("CREATE TABLE `{name}` (`id` bigint) ENGINE={engine}");
        if let Some(length) = length {
            let pad = length - text.len() - 11;
            text += &format!(" COMMENT='{}'", "a".repeat(pad));
            assert_eq!(text.len(), *length);
        }
        let relation = Relation {
            kind: "BASE TABLE".to_owned(),
            engine: Some(engine),
            show: vec![text],
            columns: id_columns(),
        };
        w.relations
            .insert(("phase66".to_owned(), name.clone()), relation);
    }
    w
}

#[derive(Clone, Copy, Debug)]
enum Shape {
    Chain(usize),
    /// `b1 -> ... -> bk -> a -> t`; the source reads `a` first or `b1` first.
    Diamond(usize, bool),
    Objects(usize),
    Bytes(usize),
}

#[allow(clippy::type_complexity)]
fn source_closure(
    root: &str,
    shape: Shape,
) -> (Vec<(String, String)>, Vec<(String, Option<usize>)>) {
    match shape {
        Shape::Bytes(size) => (Vec::new(), vec![(root.to_owned(), Some(size))]),
        Shape::Objects(size) => {
            let tables: Vec<String> = (0..size - 5).map(|i| format!("t{i}")).collect();
            let mut views: Vec<(String, String)> = (0..4)
                .map(|i| {
                    let below: Vec<&str> = tables
                        .iter()
                        .skip(i)
                        .step_by(4)
                        .map(String::as_str)
                        .collect();
                    (format!("g{i}"), view_text(&below))
                })
                .collect();
            views.push((root.to_owned(), view_text(&["g0", "g1", "g2", "g3"])));
            (views, tables.into_iter().map(|t| (t, None)).collect())
        }
        Shape::Chain(size) => {
            let mut path = vec![root.to_owned()];
            path.extend((1..size).map(|i| format!("d{i}")));
            path.push("t".to_owned());
            let views = path
                .windows(2)
                .map(|p| (p[0].clone(), view_text(&[&p[1]])))
                .collect();
            (views, vec![("t".to_owned(), None)])
        }
        Shape::Diamond(k, a_first) => {
            let mut path: Vec<String> = (1..=k).map(|i| format!("b{i}")).collect();
            path.push("a".to_owned());
            path.push("t".to_owned());
            let mut views: Vec<(String, String)> = path
                .windows(2)
                .map(|p| (p[0].clone(), view_text(&[&p[1]])))
                .collect();
            let below: [&str; 2] = if a_first { ["a", "b1"] } else { ["b1", "a"] };
            views.push((root.to_owned(), view_text(&below)));
            (views, vec![("t".to_owned(), None)])
        }
    }
}

/// `test_source_reader_bounds_hold_at_the_documented_numbers` (docs/execution.md#mysql-rows):
/// more than 128 tables and views, more than 262,144 bytes of SHOW CREATE text, and an object
/// more than 48 levels below a source are refused as the attempt reads the definitions. An
/// admitted closure is qualified with all its objects (the Python owner, with no connection,
/// stopped at the qualification's identity; here the attempt goes on to the source's columns,
/// which these fixture objects do not have).
#[test]
fn source_reader_bounds_hold_at_the_documented_numbers() {
    // The qualified object count, or the refusal's class and code.
    type Expected = Result<usize, (&'static str, &'static str)>;
    let cases: [(Shape, Expected); 10] = [
        (Shape::Chain(47), Ok(48)),
        (
            Shape::Chain(48),
            Err(("ViewSourceError", "MYSQL_VIEW_SECURITY_LIMIT")),
        ),
        (
            Shape::Chain(49),
            Err(("ExecutionError", "MYSQL_VIEW_DEPENDENCY_CYCLE")),
        ),
        (
            Shape::Diamond(47, true),
            Err(("ViewSourceError", "MYSQL_VIEW_SECURITY_LIMIT")),
        ),
        (
            Shape::Diamond(47, false),
            Err(("ExecutionError", "MYSQL_VIEW_DEPENDENCY_CYCLE")),
        ),
        (
            Shape::Diamond(48, true),
            Err(("ExecutionError", "MYSQL_VIEW_DEPENDENCY_CYCLE")),
        ),
        (Shape::Objects(128), Ok(128)),
        (
            Shape::Objects(129),
            Err(("ExecutionError", "MYSQL_VIEW_OBJECT_LIMIT")),
        ),
        (Shape::Bytes(262_144), Ok(1)),
        (
            Shape::Bytes(262_145),
            Err(("ExecutionError", "MYSQL_VIEW_DEFINITION_SIZE")),
        ),
    ];
    let artifact = bag();
    for (shape, expected) in cases {
        let (views, tables) = source_closure(SOURCE.1, shape);
        let w = closure_world(
            &artifact,
            &views,
            &tables,
            "utf8mb4_0900_bin",
            &HashMap::new(),
        );
        let server = Server::start(w, healthy());
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        let refused = raised(&owner.open().expect_err("refused"));
        match expected {
            Ok(objects) => {
                assert_eq!(refused, exec("MYSQL_SOURCE_COLUMN_MISSING"), "{shape:?}");
                let qualified = owner.qualification().map(|q| q.objects.len());
                assert_eq!(qualified, Some(objects), "{shape:?}");
            }
            Err((class, code)) => {
                assert_eq!(refused, (class.to_owned(), code.to_owned()), "{shape:?}");
                assert!(owner.qualification().is_none(), "{shape:?}");
            }
        }
    }
}

/// S_set_forms/union_all with its contract's sources kept or reversed.
fn union_artifact(reverse: bool) -> Artifact {
    use pyvalue::PyStr;
    use pyvalue::json::{DumpsOptions, Key, Value, dumps};
    use pyvalue::json_read::{Hooks, loads};
    let from = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus/project/S_set_forms/union_all/mysql");
    let root =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mysql_scripted/union_{reverse}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("project dir");
    for name in ["main.pietto", "pietto.toml"] {
        std::fs::copy(from.join(name), root.join(name)).expect(name);
    }
    let text = std::fs::read_to_string(from.join("contract.json")).expect("contract");
    let mut contract = loads(&PyStr::from(text.as_str()), &mut Hooks::default()).expect("JSON");
    let Value::Object(pairs) = &mut contract else {
        panic!("contract")
    };
    let sources = (pairs.iter_mut())
        .find(|(k, _)| *k == Key::Str(PyStr::from("sources")))
        .map(|(_, v)| v)
        .expect("sources");
    let Value::Array(items) = sources else {
        panic!("sources")
    };
    if reverse {
        items.reverse();
    }
    let options = DumpsOptions {
        ensure_ascii: false,
        sort_keys: true,
        compact: true,
        allow_nan: false,
    };
    let dumped = dumps(&contract, &options).expect("dumps");
    std::fs::write(root.join("contract.json"), dumped.as_str().expect("UTF-8")).expect("write");
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
        panic!("no emission context")
    };
    let Outcome::EmissionOutcome(outcome) = _emit_owner(
        &context,
        result_owner(&context),
        "mysql",
        ProjectSQLLiteralPolicy::PreserveLiterals,
        false,
    ) else {
        panic!("not an emission outcome")
    };
    Artifact::EmissionArtifact(outcome.artifact.clone().expect("verified"))
}

/// `test_source_reader_reads_sources_then_registry_relations_in_contract_order`
/// (docs/execution.md#mysql-rows): the reader takes the query's sources in contract order, then
/// each R2 source input's registry relation in the same order; the first refusal on that order
/// decides the code.
#[test]
fn source_reader_reads_sources_then_registry_relations_in_contract_order() {
    pins();
    for (reverse, refuse, count) in [(false, false, 4), (true, false, 4), (false, true, 2)] {
        let artifact = union_artifact(reverse);
        let names: Vec<String> = (artifact.fields().sources().iter())
            .map(|s| s.name.clone())
            .collect();
        let registry: Vec<String> = names.iter().map(|n| "registry ".to_owned() + n).collect();
        let order: Vec<String> = names.iter().chain(&registry).cloned().collect();
        let mut views = Vec::new();
        let mut engines = HashMap::new();
        if refuse {
            views.push(("phase66 set right é".to_owned(), view_text(&["t"])));
            engines.insert(
                "registry phase66 set left é".to_owned(),
                "MyISAM".to_owned(),
            );
        }
        let tables: Vec<(String, Option<usize>)> = (order.iter())
            .filter(|n| !views.iter().any(|(v, _)| v == *n))
            .chain(std::iter::once(&"t".to_owned()))
            .map(|n| (n.clone(), None))
            .collect();
        let w = closure_world(&artifact, &views, &tables, "latin1_bin", &engines);
        let server = Server::start(w, healthy());
        let a = access(server.port);
        let requirements: Vec<Arc<RetainedSourceRequirement>> = (capabilities(&artifact)
            .into_iter())
        .map(|c| {
            Arc::new(RetainedSourceRequirement {
                source: c.source.clone(),
                provider: c.provider.clone(),
                version: c.version.clone(),
                revision: c.revision.clone(),
                registry_namespace: c.registry_namespace.clone(),
                registry_name: "registry ".to_owned() + &c.source.name,
                definition: c.definition.clone(),
                token_columns: c.token_columns.clone(),
                role: c.role.clone(),
                provider_guarantee: c.provider_guarantee.clone(),
            })
        })
        .collect();
        let query = prepare_refinement(
            &artifact,
            &requirements,
            &Arc::new(TieRefinement::default()),
            None,
            None,
        )
        .expect("a refinement");
        let request = prepare_refined_execution(
            &query,
            PostgresAccessOrMySQLAccess::MySQLAccess(a.clone()),
            Arc::new(ExecutionLimits::default()),
            "stable",
            Some(premise(&a, &artifact)),
            "",
            None,
        )
        .expect("a refined request");
        let mut owner = MySQLExecution::new(CompiledExecution::Refined(request)).expect("an owner");
        let refused = raised(&owner.open().expect_err("refused"));
        let keys: Vec<Vec<String>> = (server.queries(0).iter())
            .filter(|q| q.contains("information_schema.TABLES"))
            .map(|q| scripted::literals(q))
            .collect();
        let expected: Vec<Vec<String>> = (order[..count].iter())
            .map(|n| vec!["phase66".to_owned(), n.clone()])
            .collect();
        assert_eq!(
            keys, expected,
            "reverse={reverse} refuse={refuse}: {refused:?}"
        );
        if refuse {
            assert_eq!(refused.1, "MYSQL_VIEW_LEXICAL_CONTEXT");
            assert!(owner.qualification().is_none());
        } else {
            assert_eq!(refused, exec("MYSQL_SOURCE_COLUMN_MISSING"));
            assert_eq!(owner.qualification().map(|q| q.objects.len()), Some(4));
        }
    }
}

/// How many of `commands` read rows of the source; each pins MySQL's optimizer switches once, so
/// no `optimizer_switch` of the session matters. The probe of its columns (`LIMIT 0`) reads none.
fn pinned_reads(commands: &[Cmd]) -> usize {
    let source = format!("`{}`", SOURCE.1);
    let texts = commands.iter().filter_map(|command| match command {
        Cmd::Query(sql) | Cmd::Prepare(sql) => Some(sql),
        _ => None,
    });
    let reads: Vec<&String> = texts
        .filter(|sql| sql.starts_with("SELECT ") || sql.starts_with("WITH "))
        .filter(|sql| sql.contains(&source) && !sql.ends_with(" LIMIT 0"))
        .collect();
    for sql in &reads {
        let hint = mysql_hint(MysqlNeeds::default().read_in(sql.as_bytes()));
        let pins = hint.strip_prefix("/*+ ").expect("a hint");
        assert_eq!(sql.matches("SET_VAR(").count(), 1, "{sql}");
        assert!(sql.contains(pins), "{sql}");
    }
    reads.len()
}

/// An R2 run whose source admission completes (`MySQLSourceAdmission::verify` at each page): the
/// source is an invoker view over `t`, its registry row, definition and injective token column
/// match the retained requirement, and the enumeration's one page delivers both rows. The read
/// of the tokens and the page are pinned.
#[test]
fn retained_source_admission_completes_and_pages_rows() {
    pins();
    let artifact = bag();
    let columns = world(&artifact).relations[&source_key()].columns.clone();
    let quoted = |name: &str| format!("`{}`", name.replace('`', "``"));
    let select: Vec<String> = (columns.iter())
        .map(|c| format!("`x`.{0} AS {0}", quoted(&c.name)))
        .collect();
    let body = format!("select {} from `phase66`.`t` `x`", select.join(","));
    let tables = ["t", "registry"].map(|t| (t.to_owned(), None));
    let views = [(SOURCE.1.to_owned(), body)];
    let mut w = closure_world(
        &artifact,
        &views,
        &tables,
        "utf8mb4_0900_bin",
        &HashMap::new(),
    );
    for name in [SOURCE.1, "t"] {
        let key = ("phase66".to_owned(), name.to_owned());
        w.relations.get_mut(&key).expect(name).columns = columns.clone();
    }
    let definition = w.relations[&source_key()].show[0].clone();
    let row = ["explicit-fixture-provider", "v1", "1", "r1"].map(|v| Some(v.to_owned()));
    (w.registry).insert(("phase66".to_owned(), "registry".to_owned()), row.to_vec());
    let requirements: Vec<_> = (capabilities(&artifact).into_iter())
        .map(|c| {
            Arc::new(RetainedSourceRequirement {
                definition: definition.clone(),
                token_columns: vec!["order.id".to_owned()],
                role: "pietto_query@%".to_owned(),
                ..Arc::try_unwrap(c).expect("a fresh requirement")
            })
        })
        .collect();
    let q = prepare_refinement(
        &artifact,
        &requirements,
        &Arc::new(TieRefinement::default()),
        None,
        None,
    )
    .expect("a refinement");
    let limits = ExecutionLimits::default();
    let (statement, controls) = page_syntax(&q, None, limits.batch_rows).expect("a page");
    let page = render(&Arc::new(statement), &q.original, &controls, None, None).expect("SQL");
    w.query = String::from_utf8(page.sql).expect("UTF-8");
    w.params = page.arguments.len();
    // The page's rows: the public columns, then its keys: the source's ordinal (0) and the token.
    let unit = q.units.last().expect("a unit");
    assert!(unit.order_names.is_empty());
    assert_eq!(unit.key_names, ["__pietto_r2_k0", "__pietto_r2_k1"]);
    (w.result).extend(
        unit.key_names
            .iter()
            .map(|n| col(n, LONGLONG, NOT_NULL, BINARY)),
    );
    w.rows = (1..=2)
        .map(|id| [id, id, id, 0, id].map(Bin::Int).to_vec())
        .collect();
    let refined = |server: &Server| {
        let a = access(server.port);
        let request = prepare_refined_execution(
            &q,
            PostgresAccessOrMySQLAccess::MySQLAccess(a.clone()),
            Arc::new(limits.clone()),
            "stable",
            Some(premise(&a, &artifact)),
            "",
            None,
        )
        .expect("a refined request");
        MySQLExecution::new(CompiledExecution::Refined(request)).expect("an owner")
    };
    // The registry is a source too. Qualification must fail before reading its row. Subsequent
    // pages may see another choice or clock. The page's own outer join can miss the row.
    for (form, tail, label) in [
        ("`x`.`order.id`", " limit 1", "VIEW_READ_TWICE"),
        ("`x`.`order.id`", " where (now() is not null)", "VIEW_CALL"),
        ("coalesce(`x`.`order.id`,1)", "", "VIEW_COMPUTED_COLUMN"),
    ] {
        let mut changed = w.clone();
        let view = computing_world(&artifact, form, tail);
        changed
            .relations
            .insert(source_key(), view.relations[&source_key()].clone());
        let server = Server::start(changed, healthy());
        assert_eq!(
            code(refined(&server).open()),
            exec(&format!("MYSQL_SOURCE_{label}")),
            "{form}{tail}"
        );
    }
    // What a refined attempt stores names its snapshot, so it never runs a second time.
    let server = Server::start(w.clone(), without_memory(OWN_TABLE, 1, Vec::new()));
    runs_once(&mut refined(&server), &server);
    let server = Server::start(w, healthy());
    let mut owner = refined(&server);
    delivers_two_rows(&mut owner, &server);
    let progress = owner.enumeration.as_ref().map(|e| e.progress());
    assert_eq!(progress, Some((2, 1, true, false)));
    assert!(pinned_reads(&server.commands(0)) >= 2);
}

/// `test_open_verification_is_inside_attempt_deadline_before_connect`: a deadline that passes
/// while the request is verified ends the attempt before any connection.
#[test]
fn open_verification_is_inside_attempt_deadline_before_connect() {
    let artifact = bag();
    let server = Server::start(world(&artifact), healthy());
    let limits = ExecutionLimits {
        seconds: 1e-9,
        ..ExecutionLimits::default()
    };
    let mut owner = owner(&artifact, server.port, limits);
    assert_eq!(
        raised(&owner.open().expect_err("the deadline")),
        ("TimeoutError".to_owned(), "EXECUTION_DEADLINE".to_owned())
    );
    assert!(server.logins().is_empty() && owner.control_joined());
    assert!(owner.outcome().delivery == "FAILED" && owner.deadline_expired());
}

/// `test_native_fetch_raises_a_server_error_that_follows_a_row`: an ERR after a row raises the
/// server's error (SQLSTATE and errno kept) instead of repeating the row, whatever the batch size.
#[test]
fn native_fetch_raises_a_server_error_that_follows_a_row() {
    for count in [2, 256] {
        let artifact = bag();
        let error = err(1690, "22003", "BIGINT out of range");
        let script = on_execute(vec![binary_row(&row(-1)), error], result_cols(&artifact));
        let server = Server::start(world(&artifact), script);
        let limits = ExecutionLimits {
            batch_rows: count,
            ..ExecutionLimits::default()
        };
        let mut owner = owner(&artifact, server.port, limits);
        let raised_error = next_err(&mut owner);
        let f = failure(&raised_error, "query");
        assert_eq!(
            mysql_failure(Some(&f)),
            Some((
                "query".to_owned(),
                "DataError".to_owned(),
                Some("22003".to_owned()),
                Some(1690)
            ))
        );
        let o = owner.outcome();
        assert_eq!((o.rows, o.delivery.as_str()), (0, "FAILED"), "{count}");
        assert_eq!(mysql_failure(o.primary.as_ref()), mysql_failure(Some(&f)));
    }
}

/// A row that the server splits over packets has 16 MiB and more, past every `batch_bytes`: it is
/// the resource limit of a row in one packet, not the driver's own `ValueError`.
#[test]
fn native_fetch_refuses_a_row_of_several_packets_for_the_limit() {
    let artifact = bag();
    let mut first = binary_row(&row(1));
    first.resize(16_777_215, b'x');
    let script = on_execute(vec![first, b"xyz".to_vec()], result_cols(&artifact));
    let server = Server::start(world(&artifact), script);
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    assert_eq!(
        raised(&next_err(&mut owner)),
        exec("EXECUTION_RESOURCE_LIMIT")
    );
    let o = owner.outcome();
    assert_eq!((o.rows, o.delivery.as_str()), (0, "FAILED"));
}

/// `test_native_rowset_read_raises_a_server_error_that_follows_its_rows`: a bounded rowset read
/// (a guard's or page's, at most 3 rows) raises the server's error that follows 3 rows, not
/// `MYSQL_ROWSET_ARITY`.
#[test]
fn native_rowset_read_raises_a_server_error_that_follows_its_rows() {
    let artifact = bag();
    let error = err(1242, "21000", "Subquery returns rows");
    let rows = [1, 2, 3].map(|i| binary_row(&row(i)));
    let mut packets = rows.to_vec();
    packets.push(error);
    let server = Server::start(
        world(&artifact),
        on_execute(packets, result_cols(&artifact)),
    );
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    owner.open().map_err(|e| raised(&e)).expect("open");
    let sql = artifact.fields().rendered().sql.clone();
    owner
        ._submit(sql, Vec::new(), "query")
        .map_err(|e| raised(&e))
        .expect("submitted");
    let error = owner._complete_rows(3).expect_err("the server error");
    assert_eq!(
        mysql_failure(Some(&failure(&error, "guard"))),
        Some((
            "guard".to_owned(),
            "DataError".to_owned(),
            Some("21000".to_owned()),
            Some(1242)
        ))
    );
    owner.close();
}

/// `test_native_fetch_stops_at_its_count_and_at_the_eof`: batches of 2 over 3 rows read 2 rows,
/// then 1 row and the read-only transaction's EOF.
#[test]
fn native_fetch_stops_at_its_count_and_at_the_eof() {
    let artifact = bag();
    let server = Server::start(bigint_world(&artifact, &[1, 2, 3]), healthy());
    let limits = ExecutionLimits {
        batch_rows: 2,
        ..ExecutionLimits::default()
    };
    let mut owner = owner(&artifact, server.port, limits);
    let mut sizes = Vec::new();
    while let Some(batch) = owner.__next__().map_err(|e| raised(&e)).expect("a step") {
        sizes.push(batch._batch.as_ref().expect("open").num_rows());
    }
    assert_eq!(sizes, [2, 1]);
    let o = owner.outcome();
    assert_eq!(
        (
            o.source.as_str(),
            o.delivery.as_str(),
            o.transaction.as_str()
        ),
        ("EOF", "COMPLETE", "COMMIT_ACK")
    );
    let _ = (IN_TRANS, READ_ONLY, eof(0, 0));
}

/// `test_cancel_after_request_verification_precedes_connection`: a cancel observed before the
/// connection ends the attempt with `EXECUTION_CANCELED` and no login.
#[test]
fn cancel_after_request_verification_precedes_connection() {
    let artifact = bag();
    let server = Server::start(world(&artifact), healthy());
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    owner.cancel(false);
    assert_eq!(code(owner.open()), exec("EXECUTION_CANCELED"));
    assert!(owner.outcome().delivery == "FAILED" && server.logins().is_empty());
}

/// What the server does with the statements of an attempt.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Late {
    /// The control connection's own statement gets no answer.
    Statement,
    /// The ping before `COMMIT` gets none.
    Ping,
    /// Each answer to the attempt's end and to the cancel takes 0.9 s.
    Each,
}

/// A deadline or a cancel ends an attempt within one bound of about two seconds, whatever still
/// waits for the server: a statement of the control connection, the statements of the cancel or
/// those of the attempt's end, one after the other. One that comes during the attempt's end
/// settles no other end.
#[test]
fn a_cancel_or_a_deadline_ends_an_attempt_on_a_silent_or_slow_server() {
    let cases = [
        (Late::Statement, false, false),
        (Late::Ping, true, false),
        (Late::Ping, true, true),
        (Late::Each, false, false),
        (Late::Each, true, false),
        (Late::Each, true, true),
    ];
    std::thread::scope(|scope| {
        for (late, ends, deadline) in cases {
            scope.spawn(move || late_answers(late, ends, deadline));
        }
    });
}

fn late_answers(late: Late, ends: bool, deadline: bool) {
    let case = format!("{late:?}, in the end {ends}, by the deadline {deadline}");
    let artifact = bag();
    let owned = Arc::new(OnceLock::<Arc<MySQLShared>>::new());
    let (control, (reached, wait)) = (owned.clone(), std::sync::mpsc::channel());
    let script = move |s: &mut Session, cmd: &Cmd| {
        let shared = control.get().expect("the control");
        let ending = shared.state().finalizing;
        let own =
            matches!(cmd, Cmd::Query(sql) if s.conn == 1 && sql.contains("performance_schema"));
        let hit = match late {
            Late::Statement => own,
            Late::Ping => matches!(cmd, Cmd::Ping) && s.conn == 0 && ending,
            Late::Each if ends => ending,
            Late::Each => own || shared.is_set(),
        };
        if hit {
            let _ = reached.send(());
        }
        if hit && late == Late::Each {
            std::thread::sleep(std::time::Duration::from_millis(900));
        }
        (hit && late != Late::Each).then_some(Reply::Silent)
    };
    let server = Server::start(bigint_world(&artifact, &[1]), script);
    let limits = ExecutionLimits {
        seconds: if deadline { 6.0 } else { 30.0 },
        ..ExecutionLimits::default()
    };
    let mut owner = owner(&artifact, server.port, limits);
    let _ = owned.set(owner.control());
    let control = owner.control();
    let since = std::time::Instant::now();
    let (signal, ended) = std::thread::scope(|scope| {
        let canceller = scope.spawn(move || {
            wait.recv().expect("a late answer");
            let since = std::time::Instant::now();
            ((!deadline).then(|| control.cancel(false)), since)
        });
        let mut read = 0;
        while matches!(owner.__next__(), Ok(Some(_))) {
            read += 1;
            // The end of the attempt meets its deadline.
            if deadline && read == 1 {
                std::thread::sleep(
                    std::time::Duration::from_millis(5000).saturating_sub(since.elapsed()),
                );
            }
        }
        let (signal, cancelled) = canceller.join().expect("the canceller");
        let from = if deadline {
            since + std::time::Duration::from_secs(6)
        } else {
            cancelled
        };
        (signal, from.elapsed())
    });
    assert!(
        ended < std::time::Duration::from_secs(3),
        "{case}: {ended:?}"
    );
    if let Some(signal) = signal {
        assert_eq!((signal.requested, signal.late), (!ends, ends), "{case}");
    }
    let terminal = if ends { "COMPLETE" } else { "CANCELLED" };
    assert_eq!(owner.terminal(), Some(terminal), "{case}");
    let outcome = owner.outcome();
    assert_eq!(outcome.transaction, "UNKNOWN", "{case}: {outcome:?}");
    assert!(outcome.primary.is_some(), "{case}: {outcome:?}");
    // A handle that its caller keeps holds no socket.
    let state = format!("{:?}", owner.control().state());
    let sockets = "data_socket: None, control_socket: None";
    assert!(state.contains(sockets), "{case}: {state}");
}

/// Without a cancel each statement of the end has the time that every read has.
#[test]
fn a_slow_end_of_a_complete_attempt_is_no_failure() {
    let artifact = bag();
    let owned = Arc::new(OnceLock::<Arc<MySQLShared>>::new());
    let control = owned.clone();
    let slow = move |s: &mut Session, cmd: &Cmd| {
        let ending = control.get().expect("the control").state().finalizing;
        if ending && matches!((s.conn, cmd), (0 | 1, Cmd::Ping)) {
            std::thread::sleep(std::time::Duration::from_millis(2500));
        }
        None
    };
    let server = Server::start(bigint_world(&artifact, &[1]), slow);
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    let _ = owned.set(owner.control());
    while matches!(owner.__next__(), Ok(Some(_))) {}
    let outcome = owner.outcome();
    assert_eq!(outcome.transaction, "COMMIT_ACK", "{outcome:?}");
    assert!(outcome.primary.is_none(), "{outcome:?}");
}

/// `test_registered_partial_control_connection_is_closed`: a control handshake cut after TLS
/// fails the attempt; the data connection is closed and the control thread joined.
#[test]
fn registered_partial_control_connection_is_closed() {
    let artifact = bag();
    let mut w = world(&artifact);
    w.cut = Some(1);
    let server = Server::start(w, healthy());
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    let error = owner.open().expect_err("the control handshake");
    assert!(matches!(error, MySQLError::Driver(_)), "{error:?}");
    assert!(owner.control_joined());
    let o = owner.outcome();
    assert!(o.primary.is_some() && o.delivery == "FAILED");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !server.events().iter().any(|e| matches!(e, Event::Gone(0))) {
        assert!(
            std::time::Instant::now() < deadline,
            "the data connection stays open"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// `test_internal_metadata_bytes_cannot_escape_execution_budget`: one value longer than the whole
/// `max_bytes` is refused as values that only together pass it are, `EXECUTION_RESOURCE_LIMIT`
/// (PIE-R3004; 0.2.3 raised R2's `REFINEMENT_RESOURCE_LIMIT`, PIE-R3999, for the first), and a
/// charge of exactly the budget is admitted.
#[test]
fn internal_metadata_bytes_cannot_escape_execution_budget() {
    let artifact = bag();
    let limits = ExecutionLimits {
        max_bytes: 32,
        ..ExecutionLimits::default()
    };
    let text = |n: usize| Native::Str("x".repeat(n).as_str().into());
    for row in [vec![text(33)], vec![text(16), text(16)]] {
        let owner = owner(&artifact, 3306, limits.clone());
        let refused = owner._charge_internal(&[row]).expect_err("over");
        assert_eq!(raised(&refused), exec("EXECUTION_RESOURCE_LIMIT"));
    }
    let owner = owner(&artifact, 3306, limits);
    assert!(owner._charge_internal(&[vec![text(24)]]).is_ok());
}

/// The context read counts under `max_bytes` with the other qualifying reads: a budget below one
/// value of it, here 32 bytes under a `@@sql_mode` of 59, fails the attempt as it opens with
/// `EXECUTION_RESOURCE_LIMIT` (PIE-R3004), never an unclassified error, and before any source is
/// read; the default budget admits the same session.
#[test]
fn context_read_counts_under_max_bytes() {
    let artifact = bag();
    for max_bytes in [32, ExecutionLimits::default().max_bytes] {
        let server = Server::start(world(&artifact), healthy());
        let limits = ExecutionLimits {
            max_bytes,
            ..ExecutionLimits::default()
        };
        let mut owner = owner(&artifact, server.port, limits);
        if max_bytes == 32 {
            assert_eq!(code(owner.open()), exec("EXECUTION_RESOURCE_LIMIT"));
            let catalog = |sql: &String| sql.contains("information_schema");
            assert!(!server.queries(0).iter().any(catalog));
        } else {
            delivers_two_rows(&mut owner, &server);
        }
    }
}

/// The smallest `max_bytes` under which an attempt `passes`.
fn smallest_budget(passes: impl Fn(i64) -> bool) -> i64 {
    let (mut over, mut enough) = (1, ExecutionLimits::default().max_bytes);
    while enough - over > 1 {
        let mid = over + (enough - over) / 2;
        if passes(mid) {
            enough = mid;
        } else {
            over = mid;
        }
    }
    enough
}

/// The epoch read before COMMIT counts under `max_bytes` as the other qualifying reads do: one
/// byte below the smallest budget that completes, only that last read crosses it, and the attempt
/// ends after its delivered batch with `EXECUTION_RESOURCE_LIMIT` (PIE-R3004), never
/// `EXECUTION_FINALIZATION` (PIE-R3006, a failed COMMIT or ROLLBACK); COMMIT is never sent.
#[test]
fn the_epoch_read_before_commit_counts_under_max_bytes() {
    let artifact = bag();
    let attempt = |max_bytes: i64| {
        let server = Server::start(world(&artifact), healthy());
        let limits = ExecutionLimits {
            max_bytes,
            ..ExecutionLimits::default()
        };
        let mut owner = owner(&artifact, server.port, limits);
        let end = loop {
            match owner.__next__() {
                Ok(Some(_)) => {}
                Ok(None) => break Ok(()),
                Err(e) => break Err(raised(&e)),
            }
        };
        (end, owner.outcome(), server.queries(0))
    };
    let complete = smallest_budget(|max_bytes| attempt(max_bytes).0.is_ok());
    let (end, o, queries) = attempt(complete);
    assert_eq!(end, Ok(()));
    assert_eq!(
        (o.transaction.as_str(), queries.last().map(String::as_str)),
        ("COMMIT_ACK", Some("COMMIT"))
    );
    let (end, o, queries) = attempt(complete - 1);
    assert_eq!(end, Err(exec("EXECUTION_RESOURCE_LIMIT")));
    assert_eq!(
        (o.source.as_str(), o.transaction.as_str(), o.rows),
        ("EOF", "UNKNOWN", 2)
    );
    assert_eq!(
        mysql_failure(o.primary.as_ref()).map(|f| (f.0, f.1)),
        Some(("transaction".to_owned(), "ExecutionError".to_owned()))
    );
    assert!(o.cleanup_failures.is_empty(), "{o:?}");
    assert!(!queries.iter().any(|q| q == "COMMIT"), "{queries:#?}");
}

/// The epoch read before an early close's ROLLBACK counts under `max_bytes` too: one byte below
/// the smallest budget whose early close stops without a failure, nothing is raised, ROLLBACK is
/// never sent, and the primary failure carries the budget's word, which the public outcome
/// reports as PIE-R3004, not as a failed ROLLBACK (PIE-R3006). The first batch holds every row:
/// a close with rows unread drops the connection and reads nothing.
#[test]
fn the_epoch_read_of_an_early_close_counts_under_max_bytes() {
    let artifact = bag();
    let attempt = |max_bytes: i64| {
        let server = Server::start(world(&artifact), healthy());
        let limits = ExecutionLimits {
            max_bytes,
            ..ExecutionLimits::default()
        };
        let mut owner = owner(&artifact, server.port, limits);
        let first = owner.__next__().map(|b| b.is_some());
        owner.close();
        (
            first.map_err(|e| raised(&e)),
            owner.outcome(),
            server.queries(0),
        )
    };
    let enough = smallest_budget(|max_bytes| attempt(max_bytes).1.primary.is_none());
    let (first, o, queries) = attempt(enough);
    assert_eq!((first, o.transaction.as_str()), (Ok(true), "ROLLBACK_ACK"));
    assert_eq!(queries.last().map(String::as_str), Some("ROLLBACK"));
    let (first, o, queries) = attempt(enough - 1);
    assert_eq!(first, Ok(true));
    assert_eq!(
        (o.source.as_str(), o.transaction.as_str(), o.rows),
        ("EOF", "UNKNOWN", 2)
    );
    assert_eq!(
        mysql_failure(o.primary.as_ref()).map(|f| (f.0, f.1)),
        Some(("transaction".to_owned(), "ExecutionError".to_owned()))
    );
    assert_eq!(
        o.primary.as_ref().and_then(ExecutionFailure::detail),
        Some("EXECUTION_RESOURCE_LIMIT")
    );
    assert!(o.cleanup_failures.is_empty(), "{o:?}");
    assert!(!queries.iter().any(|q| q == "ROLLBACK"), "{queries:#?}");
}

// ---- test_execution_mysql_source.py ----

/// `test_missing_native_lifetime_never_submits_source_sql`: without the deployment premise the
/// attempt is `MYSQL_DEPLOYMENT_PREMISE_REQUIRED` before any catalog SQL.
#[test]
fn missing_native_lifetime_never_submits_source_sql() {
    let artifact = bag();
    let server = Server::start(world(&artifact), healthy());
    let request = request(
        &artifact,
        &access(server.port),
        ExecutionLimits::default(),
        false,
    );
    let mut owner = MySQLExecution::new(CompiledExecution::Plain(request)).expect("an owner");
    assert_eq!(
        code(owner.open()),
        exec("MYSQL_DEPLOYMENT_PREMISE_REQUIRED")
    );
    let catalog = |q: &String| {
        q.contains("information_schema")
            || q.starts_with("SHOW")
            || q.contains("sql_quote_show_create")
    };
    assert!(
        !server.queries(0).iter().any(catalog),
        "{:?}",
        server.queries(0)
    );
}

// ---- test_execution_mysql_text_packet.py ----

/// `test_native_context_binds_packet_capacity_and_rejects_retry_mutation`: the first context
/// read binds `@@max_allowed_packet`; a later read with another value is
/// `MYSQL_PACKET_CAPACITY_CHANGED`.
#[test]
fn native_context_binds_packet_capacity_and_rejects_retry_mutation() {
    let artifact = bag();
    let w = world(&artifact);
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = reads.clone();
    let base = w.clone();
    let script = move |s: &mut Session, cmd: &Cmd| match cmd {
        Cmd::Query(sql) if sql == CONTEXT_SQL => {
            let n = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut row = base.context(s);
            row[15] = Some(if n == 0 { "64" } else { "63" }.to_owned());
            let names: Vec<String> = (0..row.len()).map(|i| format!("c{i}")).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            Some(Reply::Packets(simple_result(&names, &[row], s.status())))
        }
        _ => None,
    };
    let server = Server::start(w, script);
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    assert_eq!(code(owner.open()), exec("MYSQL_PACKET_CAPACITY_CHANGED"));
    assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert_eq!(owner.context.as_ref().map(Vec::len), Some(15));
}

/// A session whose internal temporary tables are `MEMORY` tables, or whose `sql_mode` is MySQL's
/// default, is `MYSQL_NATIVE_CONTEXT` before any source is read; Pietto's MySQL SQL takes
/// `TempTable` tables. The first setting is what the statement reads beyond 0.2.3's (RG-P65-3).
/// Another server version, and an `account` or `roles` that the access does not name, have labels
/// of their own.
#[test]
fn native_context_names_what_differs_before_any_source_is_read() {
    let older = "SELECT VERSION(),CURRENT_USER(),CURRENT_ROLE(),CONNECTION_ID(),DATABASE(),\
        @@transaction_isolation,@@character_set_client,@@character_set_connection,\
        @@character_set_results,@@collation_connection,@@sql_mode,@@time_zone,\
        @@lower_case_table_names,@@cte_max_recursion_depth,@@server_uuid,@@max_allowed_packet";
    let setting = ",@@internal_tmp_mem_storage_engine";
    assert_eq!(CONTEXT_SQL, format!("{older}{setting}"));
    let artifact = bag();
    for (at, value, label) in [
        (0, "8.4.11", "MYSQL_SERVER_VERSION"),
        (1, "reader@localhost", "MYSQL_SESSION_ACCOUNT"),
        (2, "`readers`@`%`", "MYSQL_SESSION_ACCOUNT"),
        (
            10,
            "ONLY_FULL_GROUP_BY,STRICT_TRANS_TABLES,NO_ZERO_IN_DATE,NO_ZERO_DATE,ERROR_FOR_DIVISION_BY_ZERO,NO_ENGINE_SUBSTITUTION",
            "MYSQL_NATIVE_CONTEXT",
        ),
        (16, "MEMORY", "MYSQL_NATIVE_CONTEXT"),
    ] {
        let w = world(&artifact);
        let base = w.clone();
        let script = move |s: &mut Session, cmd: &Cmd| match cmd {
            Cmd::Query(sql) if sql == CONTEXT_SQL => {
                let mut row = base.context(s);
                row[at] = Some(value.to_owned());
                let names: Vec<String> = (0..row.len()).map(|i| format!("c{i}")).collect();
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                Some(Reply::Packets(simple_result(&names, &[row], s.status())))
            }
            _ => None,
        };
        let server = Server::start(w, script);
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        assert_eq!(code(owner.open()), exec(label), "{value}");
        let catalog = |sql: &String| sql.contains("information_schema");
        assert!(!server.queries(0).iter().any(catalog));
    }
}

/// `sql_quote_show_create=OFF` is a setting of the server: no view is at fault.
#[test]
fn unquoted_show_create_is_a_refused_setting() {
    let artifact = bag();
    let script = |s: &mut Session, cmd: &Cmd| match cmd {
        Cmd::Query(sql) if sql == "SELECT @@sql_quote_show_create" => {
            let off = vec![Some("0".to_owned())];
            Some(Reply::Packets(simple_result(&["c0"], &[off], s.status())))
        }
        _ => None,
    };
    let server = Server::start(world(&artifact), script);
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    assert_eq!(code(owner.open()), exec("MYSQL_NATIVE_CONTEXT"));
}

/// A Text operation whose result can grow past its input.
fn growing_text_artifact(expression: &str) -> Artifact {
    text_artifact(expression, ProjectSQLLiteralPolicy::PreserveLiterals)
}

/// `growing_text_artifact` under `policy`: under bind-safe over a column `held` that a slot fills.
fn text_artifact(expression: &str, policy: ProjectSQLLiteralPolicy) -> Artifact {
    let from = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus/project/A_window_frame/rows/mysql");
    // A directory for each test: they run at the same time.
    let test = std::thread::current()
        .name()
        .map(|name| name.replace("::", "_"));
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test.expect("a named test thread"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("project dir");
    let read = |name: &str| std::fs::read_to_string(from.join(name)).expect(name);
    let mut contract = read("contract.json");
    let mut main = read("main.pietto") + &format!("        shout = {expression}\n");
    if policy == ProjectSQLLiteralPolicy::BindSafeLiterals {
        let protocol =
            r#"{"key":"parameter_protocol","scope":"statement","value":"mysql_prepared"}"#;
        contract = contract.replacen(
            "\"environment\":[",
            &format!("\"environment\":[{protocol},"),
            1,
        );
        let stage = "table stage:\n    from rows\n    select id, text, held = \"ab\"\n\n";
        let query = "query result:\n    from ";
        main = main.replacen(&format!("{query}rows"), &format!("{stage}{query}stage"), 1);
    }
    let files = [
        ("contract.json", contract),
        ("pietto.toml", read("pietto.toml")),
        ("main.pietto", main),
    ];
    for (name, text) in files {
        std::fs::write(root.join(name), text).expect(name);
    }
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
        panic!("no emission context")
    };
    let Outcome::EmissionOutcome(outcome) =
        _emit_owner(&context, result_owner(&context), "mysql", policy, false)
    else {
        panic!("not an emission outcome")
    };
    Artifact::EmissionArtifact(outcome.artifact.clone().expect("verified"))
}

/// `test_packet_premise_rejects_tiny_capacity_and_retains_exact_operation_identity`: a server
/// whose `max_allowed_packet` is below a growing Text operation's need is
/// `MYSQL_TEXT_PACKET_CAPACITY`; exactly the need admits the attempt. (The requirement's
/// operation identity is the artifact's own, immutable here: no retry can swap it.)
#[test]
fn packet_premise_rejects_tiny_capacity_and_retains_exact_operation_identity() {
    for expression in [
        "upper(text)",
        "concat(text, text)",
        "replace(text, text, text)",
    ] {
        let artifact = growing_text_artifact(expression);
        let probe = owner(&artifact, 3306, ExecutionLimits::default());
        let needs = mysql_text_packet_requirements(&probe)
            .map_err(|e| raised(&e))
            .expect("needs");
        let [(_, need)] = needs[..] else {
            panic!("one growing operation: {}", needs.len())
        };
        for (capacity, admitted) in [(need - 1, false), (need, true)] {
            let mut w = world(&artifact);
            w.packet = capacity;
            w.result
                .push(col("shout", VAR_STRING, NOT_NULL, UTF8MB4_BIN));
            let server = Server::start(w, healthy());
            let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
            let opened = owner.open();
            if admitted {
                opened.map_err(|e| raised(&e)).expect("admitted");
                owner.close();
            } else {
                assert_eq!(code(opened), exec("MYSQL_TEXT_PACKET_CAPACITY"));
            }
        }
    }
}

/// A growing Text past a VARCHAR, here of 64 * 64 * 64 characters, needs four bytes for each.
#[test]
fn packet_premise_holds_a_text_past_a_varchar() {
    let artifact = growing_text_artifact("replace(replace(text, text, text), \"a\", text)");
    let probe = owner(&artifact, 3306, ExecutionLimits::default());
    let needs = mysql_text_packet_requirements(&probe)
        .map_err(|e| raised(&e))
        .expect("needs");
    let mut needs: Vec<i64> = needs.iter().map(|(_, need)| *need).collect();
    needs.sort_unstable();
    assert_eq!(needs, [64 * 64 * 4, 64 * 64 * 64 * 4]);
}

/// MySQL gives NULL for a CAST to more characters than a packet has bytes, and beside a slot the
/// CAST is wider than the text.
#[test]
fn packet_premise_holds_the_cast_of_a_slot() {
    let policy = ProjectSQLLiteralPolicy::BindSafeLiterals;
    let artifact = text_artifact("concat(held, text)", policy);
    let probe = owner(&artifact, 3306, ExecutionLimits::default());
    let needs = mysql_text_packet_requirements(&probe)
        .map_err(|e| raised(&e))
        .expect("needs");
    assert_eq!(
        needs.iter().map(|(_, need)| *need).collect::<Vec<_>>(),
        [16383]
    );
}

/// `test_access_and_value_mutation_precede_any_connection` and
/// `test_explicit_deployment_declares_exact_access_and_source_scope`, the half after acceptance
/// (lead 2026-12-07T05:34Z): once the request is prepared, the caller's access and premise reach
/// the server only as they were at construction. The request shares the premise, so the caller
/// cannot borrow it mutably (`Arc::get_mut` is None), and a write to the caller's access copies
/// it (`Arc::make_mut`): the attempt still logs in as `pietto_query` to `phase66`, reads only the
/// constructed scope and commits.
#[test]
fn access_and_premise_mutation_after_acceptance_never_reach_the_server() {
    let artifact = bag();
    let server = Server::start(world(&artifact), healthy());
    pins();
    let mut a = access(server.port);
    let mut p = premise(&a, &artifact);
    let r = prepare_execution(
        &artifact,
        PostgresAccessOrMySQLAccess::MySQLAccess(a.clone()),
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        None,
        None,
        Some(p.clone()),
        "",
        None,
        None,
    )
    .expect("a request");
    let mut owner = MySQLExecution::new(CompiledExecution::Plain(r)).expect("an owner");
    assert!(Arc::get_mut(&mut p).is_none());
    let caller = Arc::make_mut(&mut a);
    caller.database = "elsewhere".to_owned();
    caller.user = "foreign".to_owned();
    caller.account = "foreign@%".to_owned();
    caller.roles = "foreign".to_owned();
    caller.transaction_observation = "caller_assertion".to_owned();
    while let Some(_batch) = owner.__next__().map_err(|e| raised(&e)).expect("a batch") {}
    let o = owner.outcome();
    assert_eq!(
        (o.transaction.as_str(), o.delivery.as_str(), o.rows),
        ("COMMIT_ACK", "COMPLETE", 2)
    );
    let logins = server.logins();
    assert!(!logins.is_empty());
    for login in logins {
        assert_eq!(
            (login.user.as_str(), login.database.as_str()),
            ("pietto_query", "phase66")
        );
    }
    assert!(
        !(server.queries(0).iter()).any(|q| q.contains("elsewhere") || q.contains("foreign")),
        "{:#?}",
        server.queries(0)
    );
}

/// tests/test_execution_compiled_postgres.py::test_mysql_finalizer_rechecks_original_epoch_after_primary
///
/// Lane l5fx-exec (L5 forge port). Python forged the owner's connections and patched
/// `read_control`; here the scripted control connection answers the finalizer's epoch read (its
/// last, counted by the run without a replacement) with the admitted epoch or a replacement
/// (EVENT_ID moved, as Python's 34 -> 35) once the data connection's thread has handled the
/// finalizer's statement close (`_finish` closes statements, then reads the epoch; the close gets
/// no reply, so the read waits for it). `_finish(commit)` is reached by the owner's public
/// paths: COMMIT after the EOF (commit, no primary), ROLLBACK after a statement error (no
/// commit, primary) and an early close (no commit, no primary). A replaced epoch never sees
/// COMMIT or ROLLBACK: the transaction is UNKNOWN, the refusal is the primary failure or, after
/// one, a cleanup failure. Python's fourth cell (commit after a primary) has no public path:
/// `complete` claims the terminal before `_finish(true)` and any earlier failure ends the attempt.
#[test]
fn mysql_finalizer_rechecks_original_epoch_after_primary() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Condvar, Mutex};
    for (commit, primary) in [(true, false), (false, true), (false, false)] {
        let mut finalizer = 0;
        for replacement in [false, true] {
            let case = format!("commit={commit} primary={primary} replacement={replacement}");
            let artifact = bag();
            let w = world(&artifact);
            let mut epoch = w.epoch("REPEATABLE READ");
            epoch[1] = Some("12".to_owned());
            let names: Vec<String> = (0..epoch.len()).map(|i| format!("c{i}")).collect();
            let reads = AtomicUsize::new(0);
            let close = (Mutex::new(false), Condvar::new());
            let script = move |s: &mut Session, cmd: &Cmd| match cmd {
                Cmd::CloseStmt(_) if s.conn == 0 => {
                    *close.0.lock().expect("close") = true;
                    close.1.notify_all();
                    None
                }
                Cmd::Execute(_) if primary => Some(Reply::Packets(vec![err(
                    1242,
                    "21000",
                    "Subquery returns more than 1 row",
                )])),
                Cmd::Query(sql) if s.conn == 1 && sql.starts_with("SELECT t.THREAD_ID") => {
                    let n = reads.fetch_add(1, Ordering::SeqCst) + 1;
                    // The close gets no reply and another thread serves it: wait for it, within the
                    // cleanup read's 2 s timeout (an owner reading first gets the admitted epoch).
                    let replaced = replacement && n == finalizer && {
                        let (done, handled) = &close;
                        let done = done.lock().expect("close");
                        let wait = std::time::Duration::from_secs(1);
                        *handled
                            .wait_timeout_while(done, wait, |done| !*done)
                            .expect("close")
                            .0
                    };
                    replaced.then(|| {
                        let names: Vec<&str> = names.iter().map(String::as_str).collect();
                        Reply::Packets(simple_result(&names, &[epoch.clone()], s.status()))
                    })
                }
                _ => None,
            };
            let server = Server::start(w, script);
            let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
            if primary {
                assert_eq!(next_err(&mut owner).errno(), Some(1242), "{case}");
            } else {
                let first = owner.__next__().map_err(|e| raised(&e));
                assert!(matches!(first, Ok(Some(_))), "{case}");
                if commit {
                    let end = owner.__next__().map_err(|e| raised(&e));
                    if replacement {
                        assert_eq!(end.err(), Some(exec("EXECUTION_FINALIZATION")), "{case}");
                    } else {
                        assert!(matches!(end, Ok(None)), "{case}");
                    }
                } else {
                    owner.close();
                }
            }
            let command = if commit { "COMMIT" } else { "ROLLBACK" };
            let control = server.queries(1);
            assert!(
                control
                    .last()
                    .is_some_and(|q| q.starts_with("SELECT t.THREAD_ID")),
                "{case}: {control:?}"
            );
            if !replacement {
                // The replacement run answers the same read, the control connection's last.
                finalizer = (control.iter())
                    .filter(|q| q.starts_with("SELECT t.THREAD_ID"))
                    .count();
            }
            let data = server.queries(0);
            assert_eq!(
                data.last().map(String::as_str) == Some(command),
                !replacement,
                "{case}: {data:?}"
            );
            if replacement {
                assert!(
                    !data.iter().any(|q| q == "COMMIT" || q == "ROLLBACK"),
                    "{case}: {data:?}"
                );
            }
            let o = owner.outcome();
            let transaction = if replacement {
                "UNKNOWN".to_owned()
            } else {
                format!("{command}_ACK")
            };
            assert_eq!(o.transaction, transaction, "{case}");
            let first_failure = mysql_failure(o.primary.as_ref());
            if primary {
                assert_eq!(
                    first_failure.map(|f| (f.0, f.2)),
                    Some(("query".to_owned(), Some("21000".to_owned()))),
                    "{case}"
                );
                assert_eq!(o.cleanup_failures.len(), usize::from(replacement), "{case}");
            } else if replacement {
                assert_eq!(
                    first_failure.map(|f| f.0),
                    Some("transaction".to_owned()),
                    "{case}"
                );
            } else {
                assert!(first_failure.is_none(), "{case}");
            }
            assert!(owner.control_joined(), "{case}");
        }
    }
}

// ---- the premises' verification, the owner's statement order ----

fn supported() -> Vec<CompiledValue> {
    let mut values: Vec<CompiledValue> = VERSIONS.iter().map(|v| CompiledValue::Int(*v)).collect();
    values.push(CompiledValue::str(&"5c".repeat(32)));
    values
}

/// [`bag`]'s source with `unique(ratio)` declared, and `result` summing its rows joined with
/// themselves in the groups of that key: it relies on `id` and `ratio` holding no NULL and on the key.
fn keyed_template() -> Arc<ExecutionTemplate> {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    keyed_template_in(&DIR, "ratio")
}

/// [`keyed_template`] whose key and groups are the field `key`, over a project in `dir`.
fn keyed_template_in(dir: &'static OnceLock<PathBuf>, key: &str) -> Arc<ExecutionTemplate> {
    let dir = dir.get_or_init(|| {
        let name = format!("mysql_scripted_keys_{key}");
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let from = corpus("A_window_frame/rows");
        for file in ["contract.json", "pietto.toml"] {
            std::fs::copy(from.join(file), dir.join(file)).expect("copy");
        }
        let main = format!("shape Row:\n    id: Int\n    flag: Bool | None\n    text: Text\n    money: Decimal(9, 2)\n    ratio: Float\n    row_key = unique({key})\nsource rows: Row = mysql.table(\"opaque.locator.not.sql\")\nquery result:\n    from rows\n    let r2 = rows\n    inner join r2 on rows.id == r2.id\n    group by:\n        rows.{key}\n    select:\n        i = max(rows.id)\n        n = sum(r2.id * 2)\n");
        std::fs::write(dir.join("main.pietto"), main).expect("main");
        dir
    });
    pins();
    prepare_live_template(&artifact_in(dir), None, None, &supported()).expect("a template")
}

/// [`keyed_template`]'s tests with the default limits' 20 s (the hint's 10 s cap): its NULL count,
/// its key's scan and the count that follows a duplicate.
const HEAD: &str = "SELECT /*+ MAX_EXECUTION_TIME(10000) SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */";
const NULL_COUNT: &str = " COUNT(CASE WHEN `order.id` IS NULL THEN 1 END), COUNT(CASE WHEN `ratio value` IS NULL THEN 1 END) FROM `phase66`.`phase66 source é`";
const KEY_GROUPS: &str = "FROM `phase66`.`phase66 source é` WHERE (`ratio value` IS NOT NULL) GROUP BY CASE WHEN `ratio value` = 0 THEN 0e0 ELSE `ratio value` END HAVING (count(*) > 1)";

/// What the scripted catalog proves of the source, and what its rows hold.
#[derive(Clone, Copy, Default)]
struct Held {
    not_null: bool,
    nulls: i64,
    duplicates: i64,
    /// Error 3024: its own `MAX_EXECUTION_TIME` ends each test of the data.
    bound: bool,
    stale: Option<Stale>,
}

/// How the catalog differs from the contract: no source, one without a column, as MySQL shows it
/// to a user who may read none, or a column of another name or type.
#[derive(Clone, Copy, Debug)]
enum Stale {
    Relation,
    Columns,
    Column(&'static str),
    Type(&'static str),
}

/// The rows that an attempt read, or its raise.
type Read = Result<usize, (String, String)>;

/// The parts of the source's one unique index, or none: the column and the length of a prefix.
type Index = &'static [(Option<&'static str>, Option<&'static str>)];

/// An index of the whole key of [`keyed_template`], which proves no `Float` key.
const RATIO: Index = &[(Some("ratio value"), None)];

/// A healthy session for `template`, a [`keyed_template`] whose source has the unique index
/// `index`, and its unopened owner; `script` answers a query first.
fn keyed_owner(
    template: &Arc<ExecutionTemplate>,
    index: Index,
    verify: Verify,
    held: Held,
    script: impl Fn(&mut Session, &str) -> Option<Reply> + Send + Sync + 'static,
) -> (Server, MySQLExecution) {
    let mut w = world(&template.artifact);
    w.result = vec![
        col("i", LONGLONG, NOT_NULL, BINARY),
        col("n", LONGLONG, NOT_NULL, BINARY),
    ];
    w.rows = vec![
        vec![Bin::Int(1), Bin::Int(1)],
        vec![Bin::Int(2), Bin::Int(1)],
    ];
    match held.stale {
        Some(Stale::Relation) => w.relations.clear(),
        Some(Stale::Columns) => w.relations.values_mut().for_each(|r| r.columns.clear()),
        Some(Stale::Column(name) | Stale::Type(name)) => {
            for column in w.relations.values_mut().flat_map(|r| &mut r.columns) {
                match held.stale {
                    Some(Stale::Column(_)) if column.name == name => {
                        column.name = "renamed".to_owned();
                    }
                    Some(_) if column.name == name => {
                        (column.catalog[0], column.catalog[1]) = (Some("float"), Some("float"));
                    }
                    _ => {}
                }
            }
        }
        None => {}
    }
    let server = Server::start(w, move |session: &mut Session, cmd: &Cmd| {
        let Cmd::Query(sql) = cmd else {
            return None;
        };
        if let Some(reply) = script(session, sql) {
            return Some(reply);
        }
        let cell = |value: &str| Some(value.to_owned());
        let (columns, rows): (&[&str], Vec<Vec<Option<String>>>) = if sql.contains("IS_NULLABLE") {
            let null = if held.not_null { "NO" } else { "YES" };
            let rows = ["order.id", "ratio value"]
                .map(|column| vec![cell(column), cell(null)])
                .to_vec();
            (&["COLUMN_NAME", "IS_NULLABLE"], rows)
        } else if sql.contains("NON_UNIQUE=0") {
            let part = |(column, length): &(Option<&str>, Option<&str>)| {
                vec![
                    cell("row_key"),
                    column.and_then(cell),
                    length.and_then(cell),
                ]
            };
            let rows = index.iter().map(part).collect();
            (&["INDEX_NAME", "COLUMN_NAME", "SUB_PART"], rows)
        } else if !sql.starts_with(HEAD) {
            return None;
        } else if held.bound {
            return Some(Reply::Packets(vec![err(
                3024,
                "HY000",
                "Query execution was interrupted, maximum statement execution time exceeded",
            )]));
        } else if sql.ends_with(" LIMIT 1") {
            let rows = vec![vec![cell("1")]; usize::from(held.duplicates > 0)];
            (&["1"], rows)
        } else if sql.contains(" COUNT(*) ") {
            (&["COUNT(*)"], vec![vec![Some(held.duplicates.to_string())]])
        } else {
            // The last field is the one that holds NULL.
            let counts = vec![cell("0"), Some(held.nulls.to_string())];
            (&["a", "b"], vec![counts])
        };
        Some(Reply::Packets(simple_result(
            columns,
            &rows,
            session.status(),
        )))
    });
    let owner = prepare_mysql_attempt(
        template,
        access(server.port),
        vec!["phase66".to_owned()],
        verify,
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        None,
        &supported(),
    );
    (server, owner.expect("an owner"))
}

/// One attempt of [`keyed_template`], as `execute()` prepares it, against a healthy session: the
/// rows read or the raise, the premise that failed, the data connection's commands and the owner's
/// `premise_scan_bound`.
fn keyed_attempt(verify: Verify, held: Held) -> (Read, Option<FailedPremise>, Vec<Cmd>, bool) {
    keyed_attempt_over(&keyed_template(), RATIO, verify, held)
}

/// [`keyed_attempt`] of `template`, whose source has the unique index `index`.
fn keyed_attempt_over(
    template: &Arc<ExecutionTemplate>,
    index: Index,
    verify: Verify,
    held: Held,
) -> (Read, Option<FailedPremise>, Vec<Cmd>, bool) {
    let (server, mut owner) = keyed_owner(template, index, verify, held, |_, _| None);
    let mut rows = 0;
    let result = owner.open().and_then(|()| {
        while let Some(batch) = owner.__next__()? {
            rows += batch._batch.as_ref().map_or(0, |b| b.num_rows());
        }
        Ok(rows)
    });
    let bound = owner.premise_scan_bound;
    owner.close();
    let premise = owner.failed_premise().cloned();
    let result = result.map_err(|e| raised(&e));
    (result, premise, server.commands(0), bound)
}

/// Under `trust` a `mysql_rows` attempt sends no premise statement, whatever the data holds. Under
/// the other modes the catalog's reads, and under `data` the tests of what they leave, each on its
/// own cursor (a ping first), are the last step of opening: after every qualifying read and before
/// the statement. A premise that fails ends the attempt as it opens, with only a rollback after
/// it; so does error 3024, the test's own bound, which leaves `premise_scan_bound` set (the public
/// layer's PIE-R3002).
#[test]
fn premises_verify_last_as_a_mysql_rows_attempt_opens() {
    let statement = String::from_utf8(keyed_template().artifact.fields().rendered().sql.clone())
        .expect("UTF-8");
    let premise = |c: &Cmd| {
        matches!(c, Cmd::Query(sql) if sql.starts_with("SELECT /*+ MAX_EXECUTION_TIME(")
            || sql.contains("IS_NULLABLE") || sql.contains("NON_UNIQUE=0"))
    };
    let prepared = |c: &Cmd| matches!(c, Cmd::Prepare(sql) if *sql == statement);
    let (null_count, scan, count) = (
        format!("{HEAD}{NULL_COUNT}"),
        format!("{HEAD} SQL_BIG_RESULT 1 AS `` {KEY_GROUPS} LIMIT 1"),
        format!("{HEAD} COUNT(*) FROM (SELECT SQL_BIG_RESULT 1 AS `` {KEY_GROUPS}) AS `d`"),
    );
    let (null_count, scan, count) = (null_count.as_str(), scan.as_str(), count.as_str());

    let broken = Held {
        nulls: 2,
        duplicates: 3,
        ..Held::default()
    };
    let (read, failed, trust_sent, bound) = keyed_attempt(Verify::Trust, broken);
    assert_eq!(
        (read, failed, bound),
        (Ok(2), None, false),
        "{trust_sent:#?}"
    );
    assert!(!trust_sent.iter().any(premise), "{trust_sent:#?}");

    let not_null = Held {
        not_null: true,
        ..Held::default()
    };
    let duplicates = Held {
        duplicates: 3,
        ..not_null
    };
    let ratio = |count| Some((PremiseSubject::Field("ratio value".to_owned()), count));
    let id = Some((PremiseSubject::Field("order.id".to_owned()), None));
    let columns = vec!["ratio value".to_owned()];
    let key = |count| Some((PremiseSubject::Key(columns.clone()), count));
    // (mode, what the relation holds, the label and premise that fail, the data statements)
    type Case<'a> = (
        Verify,
        Held,
        Option<&'a str>,
        Option<(PremiseSubject, Option<i64>)>,
        Vec<&'a str>,
    );
    let cases: Vec<Case> = vec![
        (
            Verify::Catalog,
            Held::default(),
            Some("NULL_UNPROVEN"),
            id,
            vec![],
        ),
        (
            Verify::Catalog,
            not_null,
            Some("KEY_UNPROVEN"),
            key(None),
            vec![],
        ),
        (
            Verify::Data,
            Held::default(),
            None,
            None,
            vec![null_count, scan],
        ),
        (Verify::Data, not_null, None, None, vec![scan]),
        (
            Verify::Data,
            broken,
            Some("NULL_FOUND"),
            ratio(Some(2)),
            vec![null_count],
        ),
        (
            Verify::Data,
            duplicates,
            Some("UNIQUE"),
            key(Some(3)),
            vec![scan, count],
        ),
    ];
    for (verify, held, label, failed, data) in cases {
        let (read, premise_failed, sent, bound) = keyed_attempt(verify, held);
        let expected = label.map_or(Ok(2), |l| Err(exec(&format!("MYSQL_SOURCE_{l}"))));
        assert_eq!((read, bound), (expected, false), "{verify:?} {sent:#?}");
        let premise_failed = premise_failed.map(|p| (p.subject, p.count));
        assert_eq!(premise_failed, failed, "{verify:?}");
        let first = sent.iter().position(premise).expect("a premise read") - 1;
        // A ping and a statement each: the catalog's two reads, then `data`.
        let last = first + 2 * (2 + data.len());
        let tests: Vec<&Cmd> = sent[first..last].iter().skip(5).step_by(2).collect();
        let expected: Vec<Cmd> = (data.iter())
            .map(|sql| Cmd::Query((*sql).to_owned()))
            .collect();
        assert_eq!(tests, expected.iter().collect::<Vec<_>>(), "{sent:#?}");
        assert!(
            (sent[first..last].iter().step_by(2)).all(|c| *c == Cmd::Ping),
            "{sent:#?}"
        );
        assert_eq!(sent[..first], trust_sent[..first], "{verify:?}");
        let after = &sent[last..];
        assert!(!after.iter().any(premise), "{sent:#?}");
        if label.is_none() {
            assert_eq!(after, &trust_sent[first..], "{verify:?}");
            assert!(after.iter().any(prepared), "{after:#?}");
        } else {
            assert!(
                after.contains(&Cmd::Query("ROLLBACK".to_owned())),
                "{after:#?}"
            );
            assert!(
                !(after.iter()).any(|c| prepared(c) || matches!(c, Cmd::Execute(_))),
                "{after:#?}"
            );
        }
    }

    let held = Held {
        bound: true,
        ..Held::default()
    };
    let (ended, failed, sent, bound) = keyed_attempt(Verify::Data, held);
    assert_eq!(
        (ended.map_err(|e| e.0), failed, bound),
        (Err("DatabaseError".to_owned()), None, true),
        "{sent:#?}"
    );
    assert_eq!(sent.iter().filter(|c| premise(c)).count(), 3, "{sent:#?}");
    assert!(!sent.iter().any(prepared), "{sent:#?}");
}

/// A key is proven by a unique index of whole columns of the key: in `STATISTICS` the part of a
/// prefix has a length, that of an expression no column, and one more column makes the index wider.
#[test]
fn a_mysql_key_is_proven_by_an_index_of_whole_columns_within_it() {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    const ID: (Option<&str>, Option<&str>) = (Some("order.id"), None);
    let template = keyed_template_in(&DIR, "id");
    let not_null = Held {
        not_null: true,
        ..Held::default()
    };
    let indexes: [(Index, bool); 6] = [
        (&[ID], true),
        (&[(Some("order.id"), Some("4"))], false),
        (&[(None, None)], false),
        (&[ID, (None, None)], false),
        (&[ID, (Some("ratio value"), None)], false),
        (&[], false),
    ];
    for (index, proven) in indexes {
        let (read, premise, sent, _) =
            keyed_attempt_over(&template, index, Verify::Catalog, not_null);
        let key = PremiseSubject::Key(vec!["order.id".to_owned()]);
        let expected = if proven {
            (Ok(2), None)
        } else {
            (Err(exec("MYSQL_SOURCE_KEY_UNPROVEN")), Some(key))
        };
        let got = (read, premise.map(|p| p.subject));
        assert_eq!(got, expected, "{index:?} {sent:#?}");
    }
}

/// A source that the catalog no longer has as the contract states it ends the attempt as it opens,
/// in every mode, before a probe of its columns or the statement; a trusted column's type is not
/// tested.
#[test]
fn stale_sources_end_a_mysql_rows_attempt() {
    let statement = String::from_utf8(keyed_template().artifact.fields().rendered().sql.clone())
        .expect("UTF-8");
    let ratio = "ratio value";
    let field = || PremiseSubject::Field(ratio.to_owned());
    for (stale, subject, label) in [
        (
            Stale::Relation,
            PremiseSubject::Relation,
            "RELATION_MISSING",
        ),
        (Stale::Columns, PremiseSubject::Relation, "RELATION_MISSING"),
        (Stale::Column(ratio), field(), "COLUMN_MISSING"),
        (Stale::Type(ratio), field(), "COLUMN_TYPE"),
    ] {
        for verify in [Verify::Data, Verify::Trust] {
            let held = Held {
                stale: Some(stale),
                ..Held::default()
            };
            let (read, premise, sent, _) = keyed_attempt(verify, held);
            if label == "COLUMN_TYPE" && verify == Verify::Trust {
                assert_eq!((read, premise), (Ok(2), None), "{sent:#?}");
                continue;
            }
            let refused = exec(&format!("MYSQL_SOURCE_{label}"));
            assert_eq!(read, Err(refused), "{stale:?} {verify:?}");
            let mut expected = FailedPremise::new("phase66", SOURCE.1, subject.clone());
            expected.types = (premise.as_ref()).and_then(|found| found.types.clone());
            assert_eq!(
                expected.types.is_some(),
                label == "COLUMN_TYPE",
                "{premise:?}"
            );
            assert_eq!(premise, Some(expected), "{stale:?} {verify:?}");
            assert!(
                !(sent.iter()).any(|c| matches!(c, Cmd::Prepare(sql) if *sql == statement)
                    || matches!(c, Cmd::Query(sql) if sql.ends_with(" LIMIT 0"))),
                "{sent:#?}"
            );
            assert!(
                sent.contains(&Cmd::Query("ROLLBACK".to_owned())),
                "{sent:#?}"
            );
        }
    }
}

/// [`keyed_template`] of an attempt whose rules read `columns`.
fn ruled_template(columns: &[&str]) -> Arc<ExecutionTemplate> {
    let mut template = keyed_template();
    let relation = (SOURCE.0.to_owned(), SOURCE.1.to_owned());
    let columns = columns.iter().map(|&column| column.to_owned()).collect();
    let found = Arc::get_mut(&mut template).expect("its only owner");
    found.rule_reads = vec![(relation, columns)];
    template
}

/// The columns that the rules read are compared with the catalog as their attempt opens, and no
/// other; what a rule relies on is not verified there.
#[test]
fn a_column_that_a_rule_reads_is_compared_as_a_mysql_rows_attempt_opens() {
    let amount = "amount value";
    let refused = Err(exec("MYSQL_SOURCE_COLUMN_TYPE"));
    for (read, expected) in [
        (&["order.id"][..], Ok(())),
        (&["order.id", amount], refused),
    ] {
        let held = Held {
            stale: Some(Stale::Type(amount)),
            ..Held::default()
        };
        let template = ruled_template(read);
        let (_server, mut owner) =
            keyed_owner(&template, RATIO, Verify::Catalog, held, |_, _| None);
        let opened = owner.open().map_err(|e| raised(&e));
        owner.close();
        assert_eq!(opened, expected, "{read:?}");
    }
}

/// The rules of `check()` in one attempt, whose request only names their source: each statement
/// follows the tests of what it relies on, and only the rows of a violated rule have a LIMIT. A
/// rule that breaks a premise, one whose statement reaches its own bound, one whose statement
/// gives a warning and one whose statement the server refuses fail alone, and the next rule runs
/// in the same transaction. A sampled date that no calendar has is the server's text. An error
/// that is no rule's own ends the attempt, whose failure names the rule.
#[test]
fn rules_run_in_one_transaction_of_mysql_rows() {
    let own = String::from_utf8(keyed_template().artifact.fields().rendered().sql.clone())
        .expect("UTF-8");
    let answer = |session: &mut Session, sql: &str| {
        let number = |n: &[&str]| {
            let rows: Vec<_> = n.iter().map(|n| vec![Some((*n).to_owned())]).collect();
            Reply::Packets(simple_result(&["n"], &rows, session.status()))
        };
        let refused = |code, text| Some(Reply::Packets(vec![err(code, "HY000", text)]));
        match sql.split_once(HEAD)?.1 {
            " none" => Some(number(&["0"])),
            " some" => Some(number(&["7"])),
            " warned" => {
                let Reply::Packets(mut packets) = number(&["0"]) else {
                    unreachable!("the packets of a result");
                };
                // The warnings of the last EOF packet.
                packets.last_mut().expect("an EOF")[1] = 1;
                Some(Reply::Packets(packets))
            }
            " rows LIMIT 2" => {
                let rows = ["2024-02-31", "2024-02-29"].map(|day| vec![Some(day.to_owned())]);
                let columns = [col("day", DATE, 0, BINARY)];
                Some(Reply::Packets(text_result(
                    &columns,
                    &rows,
                    session.status(),
                )))
            }
            " late" => refused(3024, "maximum statement execution time exceeded"),
            " refused" => refused(1690, "BIGINT value is out of range"),
            _ => None,
        }
    };
    let attempt = |names: &[&str], takes: bool| {
        let held = Held {
            nulls: 2,
            ..Held::default()
        };
        let template = ruled_template(&["order.id"]);
        let (server, mut owner) = keyed_owner(&template, RATIO, Verify::Data, held, answer);
        let ctes = "WITH `p0` (`c0`) AS (SELECT 'SELECT /*+ ') ";
        let statement = |name: &str, relies: bool| ServerStatement {
            sql: format!("{ctes}SELECT /*+ {MYSQL_PINS} */ {name}"),
            columns: vec![("day".to_owned(), "Date".to_owned())],
            relied: (relies.then(|| RelationPremises {
                namespace: SOURCE.0.to_owned(),
                name: SOURCE.1.to_owned(),
                non_null: vec!["order.id".to_owned(), "ratio value".to_owned()],
                keys: Vec::new(),
                collations: Vec::new(),
            }))
            .into_iter()
            .collect(),
            reads: Vec::new(),
            evidence: Vec::new(),
        };
        let rules = names.iter().map(|name| CheckedRule {
            name: (*name).to_owned(),
            kind: "check".to_owned(),
            count: statement(name.trim_end_matches('!'), name.ends_with('!')),
            rows: statement("rows", false),
        });
        let run = CheckRun::new(rules.collect(), 2);
        let ended = owner.open().and_then(|()| {
            run_checks(&mut owner, &run, Verify::Data, |owner, _, _, error| {
                takes.then(|| (raised(error).1, owner.premise_scan_bound))
            })
        });
        owner.close();
        let transaction = owner.outcome().transaction;
        let sent = server.commands(0);
        assert!(!sent.contains(&Cmd::Prepare(own.clone())), "{sent:#?}");
        let sent: Vec<String> = (sent.into_iter())
            .filter_map(|cmd| match cmd {
                Cmd::Query(sql) if ["COMMIT", "ROLLBACK"].contains(&sql.as_str()) => Some(sql),
                Cmd::Query(sql) => {
                    let (before, rest) = sql.split_once(HEAD)?;
                    assert!(before.is_empty() || before == ctes, "{sql}");
                    Some(rest.to_owned())
                }
                _ => None,
            })
            .collect();
        let counted: Vec<_> = (run.counted().into_iter())
            .map(|found| (found.violations, found.samples, found.failure))
            .collect();
        (ended, transaction, counted, run.running(), sent)
    };

    let names = ["none!", "late", "none", "warned", "refused", "some"];
    let (ended, transaction, counted, running, sent) = attempt(&names, true);
    assert!(ended.is_ok(), "{ended:?} {sent:#?}");
    assert_eq!((transaction.as_str(), running), ("COMMIT_ACK", None));
    let failure = |at: usize| counted[at].2.clone().expect("a failure");
    assert_eq!(failure(0), ("MYSQL_SOURCE_NULL_FOUND".to_owned(), false));
    assert!(failure(1).1 && !failure(4).1, "{counted:?}");
    assert_eq!(failure(3), ("MYSQL_SCAN_WARNING".to_owned(), false));
    let shown: Vec<_> = counted.iter().map(|found| found.0).collect();
    assert_eq!(shown, [None, None, Some(0), None, None, Some(7)]);
    let leap = pyvalue::datetime::Date {
        year: 2024,
        month: 2,
        day: 29,
    };
    let days = [
        vec![Native::Str("2024-02-31".into())],
        vec![Native::Date(leap)],
    ];
    assert_eq!(counted[5].1, days);
    let expected = [
        NULL_COUNT,
        " late",
        " none",
        " warned",
        " refused",
        " some",
        " rows LIMIT 2",
        "COMMIT",
    ];
    assert_eq!(sent, expected);

    let (ended, transaction, counted, running, sent) = attempt(&["none", "refused", "some"], false);
    assert!(ended.is_err(), "{sent:#?}");
    assert_eq!(transaction, "ROLLBACK_ACK");
    assert_eq!(running, Some(("refused".to_owned(), "check".to_owned())));
    assert_eq!(counted, [(Some(0), Vec::new(), None)]);
    assert_eq!(sent, [" none", " refused", "ROLLBACK"]);
}
