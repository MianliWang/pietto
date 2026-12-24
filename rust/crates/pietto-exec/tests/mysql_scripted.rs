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
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::_project::project_sql_emission_rendering::{MysqlNeeds, mysql_hint, plans_again};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{
    CompiledExecution, ExecutionFailure, ExecutionLimits, ExecutionRequest, MySQLAccess,
    MySQLDeploymentPremise, PIN_CHECK, PostgresAccess, prepare_execution,
};
use pietto_exec::_project::project_execution_mysql::MySQLExecution;
use pietto_exec::_project::project_execution_mysql_context::{
    CONTEXT_SQL, MySQLSourceQualification, mysql_text_packet_requirements,
};
use pietto_exec::_project::project_execution_mysql_control::MySQLControl;
use pietto_exec::_project::project_execution_mysql_native::{
    Channel, MySQLError, NativeStatement, failure, read_control,
};
use pietto_exec::_project::project_execution_postgres::{OwnerError, PostgresExecution};
use pietto_exec::_project::project_execution_source::RetainedSourceRequirement;
use pietto_exec::_project::project_execution_template::{ExecutionTemplate, prepare_live_template};
use pietto_exec::_project::project_guard_preparation::prepare_guarded_output;
use pietto_exec::_project::project_guard_program::statement_for;
use pietto_exec::_project::project_guard_rendering::render_guard;
use pietto_exec::_project::project_guard_runtime::prepare_guarded_execution;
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
use scripted::mysql::{
    BINARY, Bin, Cmd, DOUBLE, Event, IN_TRANS, LONGLONG, NEWDECIMAL, NOT_NULL, READ_ONLY, Relation,
    Reply, Server, Session, TINY, UTF8MB4_BIN, VAR_STRING, World, binary_head, binary_row, col,
    eof, err, ok, simple_result,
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
        verify_keys: false,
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
    let server = Server::start(w, healthy());
    let request = guarded(&access(server.port));
    let mut owner = MySQLExecution::new(CompiledExecution::Guarded(request)).expect("an owner");
    delivers_two_rows(&mut owner, &server);
}

/// A CTE whose last column tells its readers which rows it keeps has it in a guard statement
/// too, which names the columns of each CTE again. `render_guard` verifies what it writes.
#[test]
fn a_guard_statement_names_the_kept_column_of_a_cte() {
    let preparation = guard_fixture::edited(27, "right_limit_1", "mysql", "kept", |line| {
        let value = line.replace(
            r"    from rhs\n    select:\n        id\n        key\n    limit 1\n",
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
    assert_eq!(written.matches("`kept`) AS (").count(), 1, "{written}");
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
            false,
            explain,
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
    control.join().expect("an unstarted join");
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
/// `MYSQL_SOURCE_METADATA_REQUIRED` after one TABLES read, and no qualification exists.
#[test]
fn explicit_premise_reaches_metadata_but_does_not_replace_qualification() {
    let artifact = bag();
    let mut w = world(&artifact);
    w.relations.clear();
    let server = Server::start(w, healthy());
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    assert_eq!(code(owner.open()), exec("MYSQL_SOURCE_METADATA_REQUIRED"));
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

/// A source view with a column that MySQL may compute for a row that an outer JOIN adds without a
/// partner, such as `cast(1 as signed)` or a NULL test, is `MYSQL_VIEW_COMPUTED_COLUMN` as the
/// attempt opens; a view whose column is a bare literal or an operation over a column delivers.
#[test]
fn source_view_with_a_computed_column_is_refused() {
    let artifact = bag();
    let columns = world(&artifact).relations[&source_key()].columns.clone();
    let quoted = |name: &str| format!("`{}`", name.replace('`', "``"));
    for (form, refused) in [
        ("cast(1 as signed)", true),
        ("(`x`.`order.id` is null)", true),
        ("(`x`.`order.id` + 1)", false),
        ("1", false),
    ] {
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
        let body = format!("select {} from `phase66`.`t` `x`", select.join(","));
        let mut w = view_world(&artifact, "INVOKER", &body);
        let table = Relation {
            kind: "BASE TABLE".to_owned(),
            engine: Some("InnoDB".to_owned()),
            show: vec!["CREATE TABLE `t` (`id` bigint) ENGINE=InnoDB".to_owned()],
            columns: columns.clone(),
        };
        w.relations
            .insert(("phase66".to_owned(), "t".to_owned()), table);
        let server = Server::start(w, healthy());
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        if refused {
            assert_eq!(code(owner.open()).1, "MYSQL_VIEW_COMPUTED_COLUMN", "{form}");
            assert!(owner.qualification().is_none());
        } else {
            delivers_two_rows(&mut owner, &server);
        }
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
                assert_eq!(
                    refused,
                    exec("MYSQL_SOURCE_COLUMN_METADATA_REQUIRED"),
                    "{shape:?}"
                );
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
        let w = closure_world(&artifact, &views, &tables, "utf8mb4_0900_ai_ci", &engines);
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
            assert_eq!(refused, exec("MYSQL_SOURCE_COLUMN_METADATA_REQUIRED"));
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
        let again = plans_again(sql.as_bytes());
        let hint = mysql_hint(MysqlNeeds {
            again,
            ..MysqlNeeds::default()
        });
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
    let server = Server::start(w, healthy());
    let a = access(server.port);
    let request = prepare_refined_execution(
        &q,
        PostgresAccessOrMySQLAccess::MySQLAccess(a.clone()),
        Arc::new(limits),
        "stable",
        Some(premise(&a, &artifact)),
        "",
        None,
    )
    .expect("a refined request");
    let mut owner = MySQLExecution::new(CompiledExecution::Refined(request)).expect("an owner");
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
    let from = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus/project/A_window_frame/rows/mysql");
    // A directory for each test: they run at the same time.
    let test = std::thread::current()
        .name()
        .map(|name| name.replace("::", "_"));
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test.expect("a named test thread"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("project dir");
    for name in ["contract.json", "pietto.toml"] {
        std::fs::copy(from.join(name), root.join(name)).expect(name);
    }
    let main = std::fs::read_to_string(from.join("main.pietto")).expect("main");
    std::fs::write(
        root.join("main.pietto"),
        format!("{main}        shout = {expression}\n"),
    )
    .expect("main");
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

// ---- Phase87 S2: `verify_keys`, the owner's statement order ----

fn supported() -> Vec<CompiledValue> {
    let mut values: Vec<CompiledValue> = VERSIONS.iter().map(|v| CompiledValue::Int(*v)).collect();
    values.push(CompiledValue::str(&"5c".repeat(32)));
    values
}

/// [`bag`]'s source with `unique(id)` and `unique(text, ratio)` declared, and `result` counting
/// its self-join's rows per `id`: a joined aggregation, so `verify_keys` checks both keys.
fn keyed_template() -> Arc<ExecutionTemplate> {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    let dir = DIR.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("mysql_scripted_keys");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let from = corpus("A_window_frame/rows");
        for file in ["contract.json", "pietto.toml"] {
            std::fs::copy(from.join(file), dir.join(file)).expect("copy");
        }
        let main = "shape Row:\n    id: Int\n    flag: Bool | None\n    text: Text\n    money: Decimal(9, 2)\n    ratio: Float\n    row_id = unique(id)\n    row_text_ratio = unique(text, ratio)\nsource rows: Row = mysql.table(\"opaque.locator.not.sql\")\nquery result:\n    from rows\n    let r2 = rows\n    inner join r2 on rows.id == r2.id\n    group by:\n        rows.id\n    select:\n        i = rows.id\n        n = count()\n";
        std::fs::write(dir.join("main.pietto"), main).expect("main");
        dir
    });
    pins();
    prepare_live_template(&artifact_in(dir), None, None, &supported()).expect("a template")
}

/// [`keyed_template`]'s scans with the default limits' 20 s (the hint's 10 s cap), in key order.
const KEY_SCANS: [&str; 2] = [
    "SELECT /*+ MAX_EXECUTION_TIME(10000) SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ SQL_BIG_RESULT 1 FROM `phase66`.`phase66 source é` WHERE (`order.id` IS NOT NULL) GROUP BY `order.id` HAVING (count(*) > 1) LIMIT 1",
    "SELECT /*+ MAX_EXECUTION_TIME(10000) SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ SQL_BIG_RESULT 1 FROM `phase66`.`phase66 source é` WHERE (`text ``\"é` IS NOT NULL) AND (`ratio value` IS NOT NULL) GROUP BY `text ``\"é` COLLATE utf8mb4_0900_bin, CASE WHEN `ratio value` = 0 THEN 0e0 ELSE `ratio value` END HAVING (count(*) > 1) LIMIT 1",
];

/// What the scripted server answers a key scan.
#[derive(Clone, Copy)]
enum Scan {
    /// A row: two rows are equal under the key.
    Found,
    Clean,
    /// Error 3024: the scan's own `MAX_EXECUTION_TIME` ended it.
    Bound,
}

/// One attempt of [`keyed_template`] with the switch `on`, as `execute()` prepares it, against a
/// healthy session that answers each key scan with `scan`: the rows read or the raise, the data
/// connection's commands and the owner's `key_scan_bound`.
fn keyed_attempt(on: bool, scan: Scan) -> (Result<usize, (String, String)>, Vec<Cmd>, bool) {
    let template = keyed_template();
    let mut w = world(&template.artifact);
    w.result = vec![
        col("i", LONGLONG, NOT_NULL, BINARY),
        col("n", LONGLONG, NOT_NULL, BINARY),
    ];
    w.rows = vec![
        vec![Bin::Int(1), Bin::Int(1)],
        vec![Bin::Int(2), Bin::Int(1)],
    ];
    let server = Server::start(w, move |session: &mut Session, cmd: &Cmd| match cmd {
        Cmd::Query(sql) if sql.starts_with("SELECT /*+ MAX_EXECUTION_TIME(") => {
            let status = session.status();
            Some(Reply::Packets(match scan {
                Scan::Found => simple_result(&["1"], &[vec![Some("1".to_owned())]], status),
                Scan::Clean => simple_result(&["1"], &[], status),
                Scan::Bound => vec![err(
                    3024,
                    "HY000",
                    "Query execution was interrupted, maximum statement execution time exceeded",
                )],
            }))
        }
        _ => None,
    });
    let mut owner = prepare_mysql_attempt(
        &template,
        access(server.port),
        vec!["phase66".to_owned()],
        on,
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        None,
        &supported(),
    )
    .expect("an owner");
    let mut rows = 0;
    let result = owner.open().and_then(|()| {
        while let Some(batch) = owner.__next__()? {
            rows += batch._batch.as_ref().map_or(0, |b| b.num_rows());
        }
        Ok(rows)
    });
    let bound = owner.key_scan_bound;
    owner.close();
    (result.map_err(|e| raised(&e)), server.commands(0), bound)
}

/// Phase87 S2 on the `mysql_rows` owner. Off, an attempt sends no scan, even over a duplicate.
/// On, it sends each key's scan (`unique(id)`, then `unique(text, ratio)` with its `COLLATE` and
/// `CASE`), each on its own cursor (a ping first), as the last step of opening: after every
/// qualifying read and before the statement, and otherwise what it sends off. A row back fails
/// the attempt as it opens with `MYSQL_SOURCE_UNIQUE`: after that scan the data connection sends
/// no statement, only its rollback. The server's error 3024 (the scan's own bound) fails it too
/// and leaves `key_scan_bound` set, which the public layer reports as PIE-R3002.
#[test]
fn verify_keys_scans_last_as_a_mysql_rows_attempt_opens() {
    let statement = String::from_utf8(keyed_template().artifact.fields().rendered().sql.clone())
        .expect("UTF-8");
    let scan =
        |c: &Cmd| matches!(c, Cmd::Query(sql) if sql.starts_with("SELECT /*+ MAX_EXECUTION_TIME("));
    let prepared = |c: &Cmd| matches!(c, Cmd::Prepare(sql) if *sql == statement);

    let (off, off_sent, bound) = keyed_attempt(false, Scan::Found);
    assert_eq!((off, bound), (Ok(2), false), "{off_sent:#?}");
    assert!(!off_sent.iter().any(scan), "{off_sent:#?}");

    let (on, on_sent, bound) = keyed_attempt(true, Scan::Clean);
    assert_eq!((on, bound), (Ok(2), false), "{on_sent:#?}");
    let first = on_sent.iter().position(scan).expect("a scan") - 1;
    let block: Vec<Cmd> = KEY_SCANS
        .iter()
        .flat_map(|sql| [Cmd::Ping, Cmd::Query((*sql).to_owned())])
        .collect();
    let last = first + block.len() - 1;
    assert_eq!(on_sent[first..=last], block, "{on_sent:#?}");
    assert_eq!(pinned_reads(&on_sent), KEY_SCANS.len() + 1);
    let mut without = on_sent.clone();
    without.drain(first..=last);
    assert_eq!(without, off_sent);
    let catalog = |c: &Cmd| matches!(c, Cmd::Query(sql) if sql.contains("information_schema") || sql.starts_with("SHOW CREATE "));
    assert!(on_sent[..first].iter().any(catalog), "{on_sent:#?}");
    assert!(!on_sent[last..].iter().any(catalog), "{on_sent:#?}");
    assert!(
        on_sent.iter().position(prepared) > Some(last),
        "{on_sent:#?}"
    );

    let (refused, refused_sent, bound) = keyed_attempt(true, Scan::Found);
    assert_eq!(
        (refused, bound),
        (Err(exec("MYSQL_SOURCE_UNIQUE")), false),
        "{refused_sent:#?}"
    );
    assert_eq!(refused_sent[..first + 2], on_sent[..first + 2]);
    let after = &refused_sent[first + 2..];
    assert!(
        after.contains(&Cmd::Query("ROLLBACK".to_owned())),
        "{after:#?}"
    );
    assert!(
        !after
            .iter()
            .any(|c| prepared(c) || scan(c) || matches!(c, Cmd::Execute(_))),
        "{after:#?}"
    );

    let (ended, ended_sent, bound) = keyed_attempt(true, Scan::Bound);
    assert_eq!(
        (ended.map_err(|e| e.0), bound),
        (Err("DatabaseError".to_owned()), true),
        "{ended_sent:#?}"
    );
    assert_eq!(ended_sent[..first + 2], on_sent[..first + 2]);
    assert!(
        !ended_sent[first + 2..]
            .iter()
            .any(|c| prepared(c) || scan(c)),
        "{ended_sent:#?}"
    );
}
