//! The PostgreSQL ADBC owner (`project_execution_postgres_adbc.PostgresADBCExecution`) through
//! its fault cases on a scripted PostgreSQL server (`scripted::postgres`), with the installed
//! adbc-driver-postgresql 1.13.0 library (`PIETTO_ADBC_LIBRARY`): the 0.2.3 tests `test_execution_postgres_adbc.py`, `test_execution_postgres_source_assurance.py`
//! and `test_execution_refinement_jit.py` drove these through fake statements, fake connections
//! and patched owner internals; the Rust owner reads the driver's real connection, so each case
//! is a script of server replies here and the assertion is the outcome the Python test asserted
//! (lane l5tscripted). The cases that load the driver are ignored unless it is given; in the
//! sandbox: `PIETTO_ADBC_LIBRARY=$S/oracle/venv-0.2.3-exec/lib/python3.13/site-packages/\
//! adbc_driver_postgresql/libadbc_driver_postgresql.so cargo test -p pietto-exec --test
//! postgres_scripted -- --include-ignored`.

// The tests that drive the route to the scripted server are `unix`: the route needs the null
// character device, and Windows refuses it
// (`forge_l5fp_exec2::test_windows_refuses_the_route_at_the_null_device`). On Windows their
// helpers are unused.
#![cfg_attr(not(unix), allow(dead_code, unused_imports))]

use crate::guard_fixture;
use crate::scripted;

use std::path::PathBuf;
use std::sync::atomic::AtomicI64;
use std::sync::{Arc, OnceLock};

use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{
    CompiledExecution, ExecutionFailure, ExecutionLimits, ExecutionOutcome, ExecutionRequest,
    PIN_CHECK, PostgresADBCDeploymentPremise, PostgresAccess, prepare_compiled_execution,
    prepare_execution,
};
use pietto_exec::_project::project_execution_postgres::{
    OwnerError, PostgresControl, PostgresExecution,
};
use pietto_exec::_project::project_execution_postgres_adbc::{AdbcControl, PostgresADBCExecution};
use pietto_exec::_project::project_execution_postgres_adbc_native::{
    CONTEXT_SQL, DRIVER_LIBRARY, JIT_OFF_SQL, read_control,
};
use pietto_exec::_project::project_execution_source::RetainedSourceRequirement;
use pietto_exec::_project::project_execution_template::{
    ExecutionTemplate, bind_values, named_values, prepare_live_template,
};
use pietto_exec::_project::project_guard_context::{
    GuardContextFace, GuardContextFaceMethods, GuardOwner,
};
use pietto_exec::_project::project_guard_preparation::prepare_guarded_output;
use pietto_exec::_project::project_guard_program::{
    GuardProgram, NativeGuardStatement, prepare_program, statement_for,
};
use pietto_exec::_project::project_guard_rendering::render_guard;
use pietto_exec::_project::project_guard_runtime::{
    GuardRequest, GuardRun, ObservedGuardRequest, prepare_guarded_execution,
};
use pietto_exec::_project::project_postgres_source_assurance::{SQL, SourceQualification, sql_of};
use pietto_exec::_project::project_public_execution::{
    prepare_attempt, prepare_postgres_adbc_attempt,
};
use pietto_exec::_project::project_refinement::{
    RefinedQuery, TieRefinement, prepare_compiled_refinement, prepare_refinement,
};
use pietto_exec::_project::project_refinement_enumeration::{
    CLOCK_SQL, PageRequest, RefinedExecutionRequest, prepare_refined_execution,
};
use pietto_exec::_project::project_refinement_rendering::{
    NativeStatement, ParameterUse, UseOwnerValue,
};
use pietto_exec::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PostgresAccessOrMySQLAccess,
};
use pietto_plan::_project::project_sql_emission_parameters::{PyValue, Slot};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pietto_sql::sql::server_limits::outgrows_jit;
use scripted::postgres::{
    Answer, BOOL, Cell, INT4, INT8, Reply, Rows, Server, Session, TEXT, World,
};

/// The source relation of [`bag`]'s project.
const RELATION: (&str, &str) = ("public", "phase66 parent only");

fn setup() {
    let _ = PIN_CHECK.set(|_, _, _| Ok(()));
    let _ = DRIVER_LIBRARY.set(|| {
        Ok(std::env::var_os("PIETTO_ADBC_LIBRARY")
            .expect("PIETTO_ADBC_LIBRARY")
            .into())
    });
}

/// The corpus project's `result` query.
fn artifact(case: &str) -> Artifact {
    artifact_in(&corpus(case))
}

fn corpus(case: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus/project")
        .join(case)
        .join("postgres")
}

/// The `result` query of the project in `dir`.
fn artifact_in(dir: &std::path::Path) -> Artifact {
    let case = dir.display();
    let Ok(context) = _prepare_emission_context(dir, &"contract.json".into()) else {
        panic!("{case}: no emission context")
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
        panic!("{case}: not an emission outcome")
    };
    Artifact::EmissionArtifact(outcome.artifact.clone().expect("verified"))
}

/// `from rows select id` over one BIGINT column.
fn bag() -> Artifact {
    artifact("G_scan_row_domains/view_rows")
}

/// [`bag`]'s project with `seen = now()` added to its select (the statement time it reads).
fn now_bag() -> Artifact {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    let dir = DIR.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("postgres_scripted_now");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let from = corpus("G_scan_row_domains/view_rows");
        for file in ["contract.json", "pietto.toml", "main.pietto"] {
            std::fs::copy(from.join(file), dir.join(file)).expect("copy");
        }
        let main = std::fs::read_to_string(dir.join("main.pietto")).expect("main");
        std::fs::write(dir.join("main.pietto"), main + "        seen = now()\n").expect("main");
        dir
    });
    artifact_in(dir)
}

/// [`bag`]'s project with the chain of steps, each reading the one before twice, that is the
/// largest at or below `MAX_JIT_NODES`, and the one a step longer, which passes it.
pub(crate) fn around_the_jit_limit() -> [Artifact; 2] {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "postgres_scripted_jit_{:?}",
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let from = corpus("G_scan_row_domains/view_rows");
    for file in ["contract.json", "pietto.toml"] {
        std::fs::copy(from.join(file), dir.join(file)).expect("copy");
    }
    let main = std::fs::read_to_string(from.join("main.pietto")).expect("main");
    let (head, select) = main.split_at(main.find("    select:").expect("select"));
    let mut steps = "    let a0 = id % 1000\n".to_owned();
    let mut held = None;
    for step in 1.. {
        steps += &format!("    let a{step} = (a{0} * 3 + a{0}) % 1000\n", step - 1);
        let select = select.replace("        id", &format!("        id = a{step}"));
        std::fs::write(dir.join("main.pietto"), format!("{head}{steps}{select}")).expect("main");
        let next = artifact_in(&dir);
        if outgrows_jit(&next.fields().rendered().sql) {
            return [held.expect("a chain below the limit"), next];
        }
        held = Some(next);
    }
    unreachable!()
}

/// `test_execution_postgres_adbc.access()` on the scripted server's port.
fn access(port: u16) -> Arc<PostgresAccess> {
    Arc::new(PostgresAccess {
        host: "127.0.0.1".to_owned(),
        port: i64::from(port),
        database: "db".to_owned(),
        user: "reader".to_owned(),
        password: "not-a-live-secret".to_owned(),
        sslmode: "disable".to_owned(),
        ca_file: None,
    })
}

fn premise(a: &Arc<PostgresAccess>, artifact: &Artifact) -> Arc<PostgresADBCDeploymentPremise> {
    Arc::new(PostgresADBCDeploymentPremise {
        access: a.clone(),
        sources: artifact.fields().sources().to_vec(),
        schemas: vec!["public".to_owned(), "pg_catalog".to_owned()],
        route: "postgres_adbc".to_owned(),
        basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
        verify_keys: false,
    })
}

/// `prepare_execution(artifact, a, limits=limits, route="postgres_adbc", postgres_adbc_deployment=p)`.
fn request(
    artifact: &Artifact,
    a: &Arc<PostgresAccess>,
    limits: ExecutionLimits,
) -> Arc<ExecutionRequest> {
    setup();
    prepare_execution(
        artifact,
        PostgresAccessOrMySQLAccess::PostgresAccess(a.clone()),
        Arc::new(limits),
        "stable",
        None,
        None,
        None,
        None,
        "postgres_adbc",
        Some(premise(a, artifact)),
        None,
    )
    .expect("a request")
}

fn owner(artifact: &Artifact, port: u16, limits: ExecutionLimits) -> PostgresADBCExecution {
    let request = request(artifact, &access(port), limits);
    PostgresADBCExecution::new(CompiledExecution::Plain(request)).expect("an owner")
}

fn raised(error: &OwnerError) -> (String, String) {
    match error {
        OwnerError::Raised(r) => (r.class.to_owned(), r.message.clone()),
        OwnerError::Driver(e) => (e.class.to_owned(), e.message.clone()),
    }
}

fn exec(code: &str) -> (String, String) {
    ("ExecutionError".to_owned(), code.to_owned())
}

fn big(n: i64) -> Cell {
    Cell::Int(n)
}

fn text(s: &str) -> Cell {
    Cell::Text(s.to_owned())
}

/// Rows whose column types follow the first row's cells (TEXT for a NULL), or `width` TEXT
/// columns for an empty result.
fn rows(width: usize, values: Vec<Vec<Cell>>) -> Rows {
    let oid = |c: &Cell| match c {
        Cell::Int(_) => INT8,
        Cell::Bool(_) => BOOL,
        Cell::Float(_) => scripted::postgres::FLOAT8,
        Cell::Numeric(_) => scripted::postgres::NUMERIC,
        Cell::Null | Cell::Text(_) => TEXT,
    };
    let cols = match values.first() {
        Some(row) => row.iter().map(oid).collect(),
        None => vec![TEXT; width],
    };
    Rows {
        cols: (cols.into_iter().enumerate())
            .map(|(i, t)| (format!("c{i}"), t))
            .collect(),
        rows: values,
    }
}

/// `catalog()`'s session context (`_pietto_execution_postgres_source`) on this server.
fn context(port: u16) -> Vec<Cell> {
    vec![
        big(180_006),
        text("db"),
        text("reader"),
        text("reader"),
        big(10),
        big(100),
        big(200),
        text("42"),
        text("repeatable read"),
        text("on"),
        text("UTF8"),
        text("pg_catalog"),
        text("UTC"),
        text("1"),
        text("ISO, MDY"),
        text("on"),
        text("127.0.0.1"),
        big(i64::from(port)),
        text("start"),
    ]
}

fn context_rows(context: Vec<Cell>) -> Rows {
    let mut r = rows(19, vec![context]);
    for at in [0, 6, 17] {
        if r.cols[at].1 == INT8 {
            r.cols[at].1 = INT4;
        }
    }
    r
}

/// `catalog()`'s replies for [`RELATION`] (one BIGINT column `id`).
fn catalog() -> Vec<Answer> {
    let f = Cell::Bool(false);
    let t = Cell::Bool(true);
    // (kind, arguments, width, rows)
    type Entry<'a> = (&'a str, Vec<&'a str>, usize, Vec<Vec<Cell>>);
    let mut entries: Vec<Entry> = vec![
        (
            "resolve",
            vec![RELATION.0, RELATION.1],
            1,
            vec![vec![big(50000)]],
        ),
        (
            "relation",
            vec!["50000"],
            13,
            vec![vec![
                big(50000),
                text(RELATION.0),
                text(RELATION.1),
                text("r"),
                text("p"),
                big(10),
                f.clone(),
                f.clone(),
                Cell::Null,
                big(2),
                text("heap"),
                big(3),
                f.clone(),
            ]],
        ),
        (
            "attributes",
            vec!["50000"],
            6,
            vec![vec![
                big(1),
                text("id"),
                big(20),
                big(0),
                text(""),
                Cell::Null,
            ]],
        ),
        ("children", vec!["50000"], 1, vec![]),
        ("rewrite", vec!["50000"], 1, vec![]),
        // The refinement capability's registry: a plain table read by its own SELECT.
        (
            "resolve",
            vec![RELATION.0, "registry"],
            1,
            vec![vec![big(50001)]],
        ),
        (
            "relation",
            vec!["50001"],
            13,
            vec![vec![
                big(50001),
                text(RELATION.0),
                text("registry"),
                text("r"),
                text("p"),
                big(10),
                f.clone(),
                f.clone(),
                Cell::Null,
                big(2),
                text("heap"),
                big(3),
                f.clone(),
            ]],
        ),
        (
            "attributes",
            vec!["50001"],
            6,
            [
                (1, "provider", 25, 100),
                (2, "version_tag", 25, 100),
                (3, "active", 20, 0),
                (4, "revision", 25, 100),
            ]
            .map(|(n, name, ty, coll)| {
                vec![big(n), text(name), big(ty), big(coll), text(""), Cell::Null]
            })
            .to_vec(),
        ),
        (
            "type",
            vec!["25"],
            11,
            vec![vec![
                big(25),
                text("pg_catalog"),
                text("text"),
                text("b"),
                big(0),
                big(0),
                big(46),
                big(47),
                big(2414),
                big(2415),
                f.clone(),
            ]],
        ),
        (
            "type",
            vec!["16"],
            11,
            vec![vec![
                big(16),
                text("pg_catalog"),
                text("bool"),
                text("b"),
                big(0),
                big(0),
                big(1242),
                big(1243),
                big(2436),
                big(2437),
                f.clone(),
            ]],
        ),
        (
            "collation",
            vec!["100"],
            7,
            vec![vec![
                big(100),
                text("pg_catalog"),
                text("default"),
                text("d"),
                t.clone(),
                big(-1),
                f.clone(),
            ]],
        ),
        ("children", vec!["50001"], 1, vec![]),
        ("rewrite", vec!["50001"], 1, vec![]),
        (
            "role",
            vec!["10"],
            5,
            vec![vec![
                big(10),
                text("reader"),
                f.clone(),
                t.clone(),
                f.clone(),
            ]],
        ),
        ("members", vec!["10"], 6, vec![]),
        (
            "type",
            vec!["20"],
            11,
            vec![vec![
                big(20),
                text("pg_catalog"),
                text("int8"),
                text("b"),
                big(0),
                big(0),
                big(460),
                big(461),
                big(2408),
                big(2409),
                f.clone(),
            ]],
        ),
    ];
    let functions = [
        (3, "heap_tableam_handler", "2281", 269, "v"),
        (460, "int8in", "2275", 20, "i"),
        (461, "int8out", "20", 2275, "i"),
        (2408, "int8recv", "2281", 20, "i"),
        (2409, "int8send", "20", 17, "i"),
        (46, "textin", "2275", 25, "i"),
        (47, "textout", "25", 2275, "i"),
        (2414, "textrecv", "2281", 25, "s"),
        (2415, "textsend", "25", 17, "i"),
        (1242, "boolin", "2275", 16, "i"),
        (1243, "boolout", "16", 2275, "i"),
        (2436, "boolrecv", "2281", 16, "i"),
        (2437, "boolsend", "16", 17, "i"),
    ];
    let oids: Vec<String> = functions.iter().map(|f| f.0.to_string()).collect();
    for ((oid, name, args, result, volatility), key) in functions.into_iter().zip(&oids) {
        entries.push((
            "function",
            vec![key.as_str()],
            15,
            vec![vec![
                big(oid),
                text("pg_catalog"),
                text(name),
                text("internal"),
                text(name),
                Cell::Null,
                text(args),
                big(result),
                text(volatility),
                f.clone(),
                text("f"),
                f.clone(),
                Cell::Null,
                big(0),
                f.clone(),
            ]],
        ));
    }
    (entries.into_iter())
        .map(|(kind, args, width, values)| {
            let params = args.iter().map(|a| Some((*a).to_owned())).collect();
            (
                sql_of(kind).expect("a catalog kind").to_owned(),
                Some(params),
                rows(width, values),
            )
        })
        .collect()
}

/// The healthy session for `artifact` on `port`: context, catalog, controls and two rows.
fn world(artifact: &Artifact, port: u16) -> World {
    let query = String::from_utf8(artifact.fields().rendered().sql.clone()).expect("UTF-8");
    let mut answers = catalog();
    answers.push((CONTEXT_SQL.to_owned(), None, context_rows(context(port))));
    answers.push((
        "SELECT pg_catalog.set_config('statement_timeout',$1,true)".to_owned(),
        None,
        rows(1, vec![vec![text("10s")]]),
    ));
    let relation = format!("\"{}\".\"{}\"", RELATION.0, RELATION.1);
    let id_cols = |values| {
        let mut r = rows(1, values);
        r.cols[0] = ("id".to_owned(), INT8);
        r
    };
    answers.extend([
        (
            format!("SELECT provider,version_tag,active,revision FROM \"{}\".\"registry\" LIMIT 2", RELATION.0),
            None,
            rows(
                4,
                vec![vec![
                    text("explicit-fixture-provider"),
                    text("v1"),
                    big(1),
                    text("r1"),
                ]],
            ),
        ),
        (
            "SELECT pg_catalog.pg_get_viewdef($1::regclass,true)".to_owned(),
            None,
            rows(1, vec![vec![text("explicit fixture view definition")]]),
        ),
        (format!("SELECT \"id\" FROM {relation} LIMIT 0"), None, id_cols(vec![])),
        (
            format!(
                "SELECT \"id\" FROM {relation} GROUP BY \"id\" HAVING \"id\" IS NULL OR COUNT(*)<>1 LIMIT 1"
            ),
            None,
            id_cols(vec![]),
        ),
        (
            format!("SELECT \"id\" AS \"__pietto_source_0\" FROM {relation} LIMIT 0"),
            None,
            {
                let mut r = id_cols(vec![]);
                r.cols[0].0 = "__pietto_source_0".to_owned();
                r
            },
        ),
        (
            "SELECT a.attname::text,c.collname::text FROM pg_catalog.pg_attribute a JOIN pg_catalog.pg_collation c ON c.oid=a.attcollation WHERE a.attrelid=$1::regclass AND a.attnum>0 AND NOT a.attisdropped ORDER BY a.attnum".to_owned(),
            None,
            rows(2, vec![]),
        ),
        (JIT_OFF_SQL.to_owned(), None, rows(1, vec![vec![text("off")]])),
    ]);
    let mut result = rows(1, vec![vec![big(1)], vec![big(2)]]);
    result.cols[0].0 = "id".to_owned();
    answers.push((query, None, result));
    World {
        password: "not-a-live-secret".to_owned(),
        answers,
    }
}

fn start(
    artifact: &Artifact,
    script: impl Fn(&mut Session, &str, &[Option<String>]) -> Option<Reply> + Send + Sync + 'static,
) -> Server {
    Server::start(|port| world(artifact, port), script)
}

/// Every batch's rows until the end, or the raise.
fn drain(owner: &mut PostgresADBCExecution, server: &Server) -> Result<usize, (String, String)> {
    let mut rows = 0;
    loop {
        match owner.__next__() {
            Ok(Some(batch)) => rows += batch._batch.as_ref().map_or(0, |b| b.num_rows()),
            Ok(None) => return Ok(rows),
            Err(e) => {
                eprintln!("{:?} after {:#?}", raised(&e), server.sql());
                return Err(raised(&e));
            }
        }
    }
}

/// The scripted server's healthy session carries a whole attempt: two rows, then COMMIT.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn a_healthy_scripted_session_delivers_and_commits() {
    let artifact = bag();
    let server = start(
        &artifact,
        |_: &mut Session, _: &str, _: &[Option<String>]| None,
    );
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    assert_eq!(drain(&mut owner, &server), Ok(2));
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
    assert_eq!(server.sql().last().map(String::as_str), Some("COMMIT"));
}

fn pg(a: &Arc<PostgresAccess>) -> PostgresAccessOrMySQLAccess {
    PostgresAccessOrMySQLAccess::PostgresAccess(a.clone())
}

fn limits() -> Arc<ExecutionLimits> {
    Arc::new(ExecutionLimits::default())
}

fn code<T>(result: Result<T, OwnerError>) -> (String, String) {
    match result {
        Ok(_) => panic!("no refusal"),
        Err(e) => raised(&e),
    }
}

/// `_pietto_execution_refinement.capabilities(artifact)` with the scripted world's token column.
fn capabilities(artifact: &Artifact) -> Vec<Arc<RetainedSourceRequirement>> {
    tokens(artifact, "id")
}

/// `_pietto_execution_refinement.capabilities(artifact)`, its token column `column`.
fn tokens(artifact: &Artifact, column: &str) -> Vec<Arc<RetainedSourceRequirement>> {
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
                token_columns: vec![column.to_owned()],
                role: "reader".to_owned(),
                provider_guarantee: "Fixture declaration only; fresh native admission is separate."
                    .to_owned(),
            })
        })
        .collect()
}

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

fn healthy()
-> impl Fn(&mut Session, &str, &[Option<String>]) -> Option<Reply> + Send + Sync + 'static {
    |_: &mut Session, _: &str, _: &[Option<String>]| None
}

/// The statements after the first `BEGIN`.
fn after_begin(server: &Server) -> Vec<String> {
    let sql = server.sql();
    let at = sql
        .iter()
        .position(|s| s.starts_with("BEGIN"))
        .expect("a BEGIN");
    sql[at..].to_vec()
}

// ---- test_execution_postgres_adbc.py ----

/// `test_explicit_route_and_premise_preserve_rows`: the Psycopg request belongs to the rows
/// owner only, the ADBC route needs its explicit premise and belongs to the ADBC owner only,
/// which opens nothing until iterated and then delivers the rows.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn explicit_route_and_premise_preserve_rows() {
    setup();
    let artifact = bag();
    let server = Server::start(|port| world(&artifact, port), healthy());
    let a = access(server.port);
    let old = prepare_execution(
        &artifact,
        pg(&a),
        limits(),
        "stable",
        None,
        None,
        None,
        None,
        "",
        None,
        None,
    )
    .expect("a rows request");
    let rows = PostgresExecution::new(CompiledExecution::Plain(old.clone())).expect("rows owner");
    assert!(Arc::ptr_eq(&rows.request, &old));
    assert_eq!(
        code(PostgresADBCExecution::new(CompiledExecution::Plain(old))),
        exec("EXECUTION_TARGET")
    );
    let refused = prepare_execution(
        &artifact,
        pg(&a),
        limits(),
        "stable",
        None,
        None,
        None,
        None,
        "postgres_adbc",
        None,
        None,
    );
    assert!(
        matches!(&refused, Err(r) if r.message.contains("PREMISE_REQUIRED")),
        "{:?}",
        refused.as_ref().err()
    );
    let request = self::request(&artifact, &a, ExecutionLimits::default());
    let mut owner =
        PostgresADBCExecution::new(CompiledExecution::Plain(request.clone())).expect("an owner");
    assert!(Arc::ptr_eq(&owner.request, &request) && owner.identity().is_none());
    assert_eq!(
        code(PostgresExecution::new(CompiledExecution::Plain(request))),
        exec("EXECUTION_TARGET")
    );
    assert!(server.logins().is_empty());
    assert_eq!(drain(&mut owner, &server), Ok(2));
}

/// `test_original_guarded_entry_shapes_need_same_explicit_premise`: each guarded shape needs
/// the explicit premise on the ADBC route and then belongs to the ADBC owner, unopened.
/// (`PostgresADBCExecution(ObservedGuardRequest(...))` is a type error here.)
#[test]
fn original_guarded_entry_shapes_need_same_explicit_premise() {
    setup();
    let cases = [
        (28, "no_request"),
        (0, "bag_one"),
        (24, "right_limit_0"),
        (52, "path_whole_positive"),
        (48, "refined_pages"),
        (50, "refined_violation_outside_page"),
    ];
    let a = access(5432);
    for (index, name) in cases {
        let preparation = guard_fixture::prepared(index, name, "postgres");
        let q = name.starts_with("refined").then(|| {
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
        let refused = prepare_guarded_execution(
            &preparation,
            pg(&a),
            limits(),
            "serializable",
            None,
            q.clone(),
            false,
            None,
            "postgres_adbc",
            None,
        );
        assert!(
            matches!(&refused, Err(r) if r.message.contains("PREMISE_REQUIRED")),
            "{name}: {:?}",
            refused.as_ref().err()
        );
        let p = premise(&a, &preparation.artifact);
        let r = prepare_guarded_execution(
            &preparation,
            pg(&a),
            limits(),
            "stable",
            None,
            q,
            false,
            None,
            "postgres_adbc",
            Some(p),
        )
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let owner = PostgresADBCExecution::new(CompiledExecution::Guarded(r.clone()))
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert!(
            owner
                .guarded_request
                .as_ref()
                .is_some_and(|g| Arc::ptr_eq(g, &r)),
            "{name}"
        );
        assert!(owner.identity().is_none(), "{name}");
    }
}

/// `test_unguarded_refinement_uses_same_access`.
#[test]
fn unguarded_refinement_uses_same_access() {
    setup();
    let artifact = bag();
    let q = refined(&artifact);
    let a = access(5432);
    let r = prepare_refined_execution(
        &q,
        pg(&a),
        limits(),
        "stable",
        None,
        "postgres_adbc",
        Some(premise(&a, &q.original)),
    )
    .expect("a refined request");
    let owner = PostgresADBCExecution::new(CompiledExecution::Refined(r.clone())).expect("owner");
    assert!(
        owner
            .refined_request
            .as_ref()
            .is_some_and(|x| Arc::ptr_eq(x, &r))
    );
}

/// `test_unknown_transaction_is_not_rolled_back_as_original`.
#[test]
fn unknown_transaction_is_not_rolled_back_as_original() {
    let artifact = bag();
    let mut owner = owner(&artifact, 5432, ExecutionLimits::default());
    owner.control().lock().transaction = "OPEN";
    let changed = OwnerError::from(pietto_plan::_project::project_sql_plan::Raised::new(
        "ExecutionError",
        "POSTGRES_ADBC_TRANSACTION_CHANGED",
    ));
    owner._failed(&changed, "context");
    assert_eq!(owner.outcome().transaction, "UNKNOWN");
}

/// `test_canceled_preparation_never_opens_native_connection`: a cancel observed before the
/// connection ends the attempt with `EXECUTION_CANCELED` and no login, database or connection.
#[test]
fn canceled_preparation_never_opens_native_connection() {
    let artifact = bag();
    let server = Server::start(|port| world(&artifact, port), healthy());
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    owner.cancel(false);
    assert_eq!(code(owner.open()), exec("EXECUTION_CANCELED"));
    assert!(owner.identity().is_none() && owner.control_joined());
    assert!(server.logins().is_empty() && server.events().is_empty());
}

/// `test_copy_checkpoint_is_consumed_before_context_and_rechecks_status`: the refresh after the
/// COPY submission checks the status with the completed COPY, then rereads the context; the
/// checkpoint is consumed, so the next refresh checks plainly.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn copy_checkpoint_is_consumed_before_context_and_rechecks_status() {
    let artifact = bag();
    let server = Server::start(|port| world(&artifact, port), healthy());
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    // Only the refresh after a COPY records the statuses: none before it.
    owner.open().map_err(|e| raised(&e)).expect("open");
    assert_eq!(owner._copy_status, None);
    assert!(
        owner
            .__next__()
            .map_err(|e| raised(&e))
            .expect("a batch")
            .is_some()
    );
    let statuses = owner._copy_status;
    let sql = after_begin(&server);
    let copy = sql
        .iter()
        .position(|s| s.starts_with("SELECT \"s0\""))
        .expect("the query");
    assert_eq!(sql[copy + 1], CONTEXT_SQL);
    assert_eq!(statuses.map(|s| s.1), Some("intrans"), "{statuses:?}");
    owner
        ._refresh()
        .map_err(|e| raised(&e))
        .expect("a plain refresh");
    assert_eq!(owner._copy_status, statuses);
    owner.close();
}

/// `test_finalization_timeout_retires_delivery_but_allows_cleanup_retry`: once finalization
/// starts, delivery is retired (`EXECUTION_RETIRED` from `next` and `_checkpoint`) and a second
/// close changes nothing. The live-timer half (close returning while the deadline thread still
/// runs) cannot arise here: the timer can outlive finalization only inside a cancel, which holds
/// the gate finalization takes first, so `_finish` always joins it.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn finalization_timeout_retires_delivery_but_allows_cleanup_retry() {
    let artifact = bag();
    let server = Server::start(|port| world(&artifact, port), healthy());
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    owner.open().map_err(|e| raised(&e)).expect("open");
    owner.close();
    let o = owner.outcome();
    assert!(owner.closed() && o.transaction == "ROLLBACK_ACK");
    assert!(owner.__next__().is_ok_and(|b| b.is_none()));
    assert_eq!(code(owner._checkpoint()), exec("EXECUTION_RETIRED"));
    let statements = server.sql().len();
    owner.close();
    assert_eq!(server.sql().len(), statements);
    assert_eq!(owner.outcome().transaction, "ROLLBACK_ACK");
}

/// `test_adbc_terminal_winner_and_late_cancel_are_fixed`.
#[test]
fn adbc_terminal_winner_and_late_cancel_are_fixed() {
    let artifact = bag();
    let mut owner = owner(&artifact, 5432, ExecutionLimits::default());
    let s = owner.cancel(false);
    assert_eq!(
        (s.requested, s.sent, s.observed, s.late),
        (true, false, false, false)
    );
    let canceled = OwnerError::from(pietto_plan::_project::project_sql_plan::Raised::new(
        "ExecutionError",
        "EXECUTION_CANCELED",
    ));
    owner._failed(&canceled, "query");
    assert!(owner.closed() && owner.control().lock().terminal == Some("CANCELLED"));
    assert!(owner.outcome().cancel_requested);
    let s = owner.cancel(false);
    assert_eq!(
        (s.requested, s.sent, s.observed, s.late),
        (false, false, false, true)
    );

    let other = self::owner(&artifact, 5432, ExecutionLimits::default());
    assert!(other._claim_terminal("FAILED"));
    other._deadline();
    let state = other.control();
    assert!(state.lock().terminal == Some("FAILED") && !state.lock().deadline_expired);

    let deadline = self::owner(&artifact, 5432, ExecutionLimits::default());
    let s = deadline._deadline();
    assert!(s.requested && !s.sent);
    let state = deadline.control();
    assert!(state.lock().terminal == Some("DEADLINE") && state.lock().deadline_expired);
    assert!(deadline.outcome().cancel_requested);
}

/// `test_raw_retention_accounts_for_delivery_guards_and_other_statement`: a raw count that is
/// the retained statement's own replaces it; any other command's adds to it. The largest
/// accepted raw count drops by the retained statement's bytes. A control read (`read_control`)
/// is another command: an owner whose limit leaves no byte beyond the retained statement
/// refuses one.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn raw_retention_accounts_for_delivery_guards_and_other_statement() {
    let artifact = bag();
    let server = Server::start(|port| world(&artifact, port), healthy());
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    let boundary = |owner: &PostgresADBCExecution, own: bool| {
        let (mut ok, mut over) = (0i64, owner.request.limits.max_bytes + 1);
        while over - ok > 1 {
            let mid = ok + (over - ok) / 2;
            if owner._check_total(mid, own).is_ok() {
                ok = mid;
            } else {
                over = mid;
            }
        }
        assert_eq!(
            code(owner._check_total(over, own)),
            exec("EXECUTION_RESOURCE_LIMIT")
        );
        ok
    };
    owner.open().map_err(|e| raised(&e)).expect("open");
    assert_eq!(boundary(&owner, true), boundary(&owner, false));
    assert!(
        owner
            .__next__()
            .map_err(|e| raised(&e))
            .expect("a batch")
            .is_some()
    );
    let (own, other) = (boundary(&owner, true), boundary(&owner, false));
    assert!(other < own, "{other} {own}");
    let max_bytes = owner.request.limits.max_bytes - other;
    owner.close();
    let server = Server::start(|port| world(&artifact, port), healthy());
    let limits = ExecutionLimits {
        max_bytes,
        ..ExecutionLimits::default()
    };
    let mut owner = self::owner(&artifact, server.port, limits);
    owner.open().map_err(|e| raised(&e)).expect("open");
    assert!(
        owner
            .__next__()
            .map_err(|e| raised(&e))
            .expect("a batch")
            .is_some()
    );
    assert_eq!(boundary(&owner, false), 0);
    assert_eq!(
        code(read_control(&owner, JIT_OFF_SQL, &[], &[], 1, false)),
        exec("EXECUTION_RESOURCE_LIMIT")
    );
    owner.close();
}

/// `test_finalization_verifies_initial_context_before_transaction_command`: finalization
/// rereads the context, then sends COMMIT (complete delivery) or ROLLBACK, then closes.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn finalization_verifies_initial_context_before_transaction_command() {
    for commit in [false, true] {
        let artifact = bag();
        let server = Server::start(|port| world(&artifact, port), healthy());
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        if commit {
            assert_eq!(drain(&mut owner, &server), Ok(2));
        } else {
            owner.open().map_err(|e| raised(&e)).expect("open");
            owner.close();
        }
        let command = if commit { "COMMIT" } else { "ROLLBACK" };
        let sql = server.sql();
        assert_eq!(
            sql[sql.len() - 2..],
            [CONTEXT_SQL.to_owned(), command.to_owned()]
        );
        assert_eq!(owner.outcome().transaction, format!("{command}_ACK"));
        assert!(owner.closed());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !server
            .events()
            .iter()
            .any(|e| matches!(e, scripted::postgres::Event::Gone(0)))
        {
            assert!(
                std::time::Instant::now() < deadline,
                "the connection stays open"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

/// The session context after BEGIN names a server of another version apart from a session that is
/// set another way, as one whose version comes in no type that the driver knows; each ends the
/// attempt before a source is read.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn native_context_names_another_server_version_apart_from_another_session() {
    for (at, other, reason) in [
        (0, big(170_010), "POSTGRES_ADBC_SERVER_VERSION"),
        (0, text("180006"), "POSTGRES_ADBC_NATIVE_CONTEXT"),
        (3, text("other"), "POSTGRES_ADBC_NATIVE_CONTEXT"),
    ] {
        let artifact = bag();
        let script = move |_: &mut Session, sql: &str, _: &[Option<String>]| {
            (sql == CONTEXT_SQL).then(|| {
                let mut row = context(5432);
                row[at] = other.clone();
                Reply::Rows(context_rows(row))
            })
        };
        let server = Server::start(|p| world(&artifact, p), script);
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        assert_eq!(code(owner.open()), exec(reason));
        let sql = after_begin(&server);
        assert!(
            !sql.iter().any(|s| s.starts_with("SELECT \"s0\"")),
            "{sql:?}"
        );
    }
}

/// `test_failure_cannot_attribute_foreign_rollback_to_original_attempt`: the server's context
/// changed (another transaction id) after the attempt opened; a failure then rereads it, sends
/// no ROLLBACK, leaves the transaction UNKNOWN and keeps its own primary.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn failure_cannot_attribute_foreign_rollback_to_original_attempt() {
    for reason in [
        "EXECUTION_REQUEST_CHANGED",
        "EXECUTION_CANCELED",
        "POSTGRES_ADBC_NATIVE_CONTEXT",
    ] {
        let artifact = bag();
        let foreign = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = foreign.clone();
        let port = Arc::new(std::sync::atomic::AtomicU16::new(0));
        let seen = port.clone();
        let script = move |_: &mut Session, sql: &str, _: &[Option<String>]| {
            (sql == CONTEXT_SQL && flag.load(std::sync::atomic::Ordering::SeqCst)).then(|| {
                let mut row = context(seen.load(std::sync::atomic::Ordering::SeqCst));
                row[7] = text("43");
                Reply::Rows(context_rows(row))
            })
        };
        let server = Server::start(|p| world(&artifact, p), script);
        port.store(server.port, std::sync::atomic::Ordering::SeqCst);
        let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
        owner.open().map_err(|e| raised(&e)).expect("open");
        foreign.store(true, std::sync::atomic::Ordering::SeqCst);
        let before = server.sql().len();
        let error = OwnerError::from(pietto_plan::_project::project_sql_plan::Raised::new(
            "ExecutionError",
            reason,
        ));
        owner._failed(&error, "original_failure");
        assert_eq!(server.sql()[before..], [CONTEXT_SQL.to_owned()], "{reason}");
        let o = owner.outcome();
        assert!(o.transaction == "UNKNOWN" && owner.closed(), "{reason}");
        let phase = |f: &pietto_exec::_project::project_execution::ExecutionFailure| match f {
            pietto_exec::_project::project_execution::ExecutionFailure::ExecutionFailureBase(b) => {
                b.phase.clone()
            }
            pietto_exec::_project::project_execution::ExecutionFailure::MySQLFailure(m) => {
                m.phase.clone()
            }
        };
        assert_eq!(
            o.primary.as_ref().map(phase).as_deref(),
            Some("original_failure")
        );
        assert_eq!(
            o.cleanup_failures.first().map(phase).as_deref(),
            Some("transaction")
        );
    }
}

/// `test_finalization_refuses_an_unestablished_transaction_identity`: the transaction began but
/// its context was never read (the read failed): finalization sends no SQL and the transaction
/// is UNKNOWN.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn finalization_refuses_an_unestablished_transaction_identity() {
    let artifact = bag();
    let script = |_: &mut Session, sql: &str, _: &[Option<String>]| {
        (sql == CONTEXT_SQL).then(|| Reply::Error("57P01".to_owned(), "terminating".to_owned()))
    };
    let server = Server::start(|p| world(&artifact, p), script);
    let mut owner = owner(&artifact, server.port, ExecutionLimits::default());
    assert!(owner.open().is_err());
    assert_eq!(
        after_begin(&server),
        [
            "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY",
            CONTEXT_SQL
        ]
    );
    assert!(owner.closed() && owner.outcome().transaction == "UNKNOWN");
}

// ---- test_execution_refinement_jit.py ----

/// The refinement's page statements: the first page (one parameter, the row limit) is `ids`
/// as `(id, 0, id)`; a later page is empty. Other statements go to `then`.
fn pages(
    ids: Vec<i64>,
    then: impl Fn(&mut Session, &str, &[Option<String>]) -> Option<Reply> + Send + Sync + 'static,
) -> impl Fn(&mut Session, &str, &[Option<String>]) -> Option<Reply> + Send + Sync + 'static {
    move |s: &mut Session, sql: &str, params: &[Option<String>]| {
        if !sql.starts_with("WITH \"__pietto_r2_source0\"") {
            return then(s, sql, params);
        }
        let values = if params.len() > 1 {
            Vec::new()
        } else {
            ids.clone()
        };
        let mut r = rows(
            3,
            values
                .iter()
                .map(|i| vec![big(*i), big(0), big(*i)])
                .collect(),
        );
        r.cols = ["id", "__pietto_r2_k0", "__pietto_r2_k1"]
            .map(|n| (n.to_owned(), INT8))
            .to_vec();
        Some(Reply::Rows(r))
    }
}

/// A refined ADBC owner over [`bag`] on `server`'s port.
fn refined_owner(artifact: &Artifact, port: u16) -> PostgresADBCExecution {
    let r = refined_request(artifact, port);
    PostgresADBCExecution::new(CompiledExecution::Refined(r)).expect("owner")
}

fn refined_request(artifact: &Artifact, port: u16) -> Arc<RefinedExecutionRequest> {
    setup();
    let q = refined(artifact);
    let a = access(port);
    prepare_refined_execution(
        &q,
        pg(&a),
        limits(),
        "stable",
        None,
        "postgres_adbc",
        Some(premise(&a, &q.original)),
    )
    .expect("a refined request")
}

const TIMEOUT: &str = "SELECT pg_catalog.set_config('statement_timeout',$1,true)";

fn is_page(sql: &str) -> bool {
    sql.starts_with("WITH \"__pietto_r2_source0\"")
}

/// `test_adbc_only_pages_turn_jit_off`, until V5-7 (2026-12-23) set the limit: each page, and a
/// query past the JIT limit, is submitted after its statement timeout and the JIT-off setting
/// read back; a query at or below the limit gets only its timeout.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn adbc_pages_and_queries_past_the_limit_turn_jit_off() {
    let artifact = bag();
    let server = Server::start(|port| world(&artifact, port), pages(vec![1, 2], healthy()));
    let mut owner = refined_owner(&artifact, server.port);
    assert_eq!(drain(&mut owner, &server), Ok(2));
    let sql = server.sql();
    let submitted: Vec<usize> = (0..sql.len()).filter(|i| is_page(&sql[*i])).collect();
    assert!(!submitted.is_empty());
    for at in submitted {
        assert_eq!(
            sql[at - 2..at],
            [TIMEOUT.to_owned(), JIT_OFF_SQL.to_owned()]
        );
    }
    let [held, past] = around_the_jit_limit();
    for (artifact, controls) in [
        (artifact, &[TIMEOUT][..]),
        (held, &[TIMEOUT]),
        (past, &[TIMEOUT, JIT_OFF_SQL]),
    ] {
        let server = Server::start(|port| world(&artifact, port), healthy());
        let mut owner = self::owner(&artifact, server.port, ExecutionLimits::default());
        assert_eq!(drain(&mut owner, &server), Ok(2));
        let sql = server.sql();
        let query = (sql.iter())
            .position(|s| s.as_bytes() == artifact.fields().rendered().sql)
            .expect("the query");
        assert_eq!(sql[query - controls.len()..query], *controls);
        let set = sql.iter().filter(|s| *s == JIT_OFF_SQL).count();
        assert_eq!(set, controls.len() - 1);
    }
}

/// A query past the JIT limit is not sent either when the setting reads back as `on`.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn adbc_query_past_the_limit_is_never_submitted_without_jit_off() {
    let [_, past] = around_the_jit_limit();
    let server = start(&past, |_: &mut Session, sql: &str, _: &[Option<String>]| {
        (sql == JIT_OFF_SQL).then(|| Reply::Rows(rows(1, vec![vec![text("on")]])))
    });
    let mut owner = self::owner(&past, server.port, ExecutionLimits::default());
    assert_eq!(
        drain(&mut owner, &server),
        Err(exec("POSTGRES_ADBC_NATIVE_CONTEXT"))
    );
    let query = &past.fields().rendered().sql;
    assert!(!server.sql().iter().any(|s| s.as_bytes() == query));
}

/// `test_adbc_page_is_never_submitted_without_jit_off`: a JIT setting read back as `on` ends
/// the attempt with `POSTGRES_ADBC_NATIVE_CONTEXT` before the page is sent.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn adbc_page_is_never_submitted_without_jit_off() {
    let artifact = bag();
    let on = |_: &mut Session, sql: &str, _: &[Option<String>]| {
        (sql == JIT_OFF_SQL).then(|| Reply::Rows(rows(1, vec![vec![text("on")]])))
    };
    let server = Server::start(|port| world(&artifact, port), pages(vec![1, 2], on));
    let mut owner = refined_owner(&artifact, server.port);
    assert_eq!(
        drain(&mut owner, &server),
        Err(exec("POSTGRES_ADBC_NATIVE_CONTEXT"))
    );
    let sql = server.sql();
    assert!(!sql.iter().any(|s| is_page(s)));
    let jit = sql
        .iter()
        .position(|s| s == JIT_OFF_SQL)
        .expect("the JIT read");
    assert_eq!(sql[jit - 1], TIMEOUT);
}

/// A forged guard context: only what `GuardRun::new` reads (its class, program, route and
/// `verify_owned`).
struct ForgedContext(Arc<GuardProgram>);
impl GuardContextFace for ForgedContext {}
impl GuardContextFaceMethods for ForgedContext {
    fn class(&self) -> &'static str {
        "ObservedGuardContext"
    }
    fn program(&self) -> &Arc<GuardProgram> {
        &self.0
    }
    fn route(&self) -> &str {
        "postgres_adbc"
    }
    fn verify_owned(&self, _: &dyn GuardOwner) -> Result<(), Raised> {
        Ok(())
    }
}

/// A forged guard owner with an unbounded byte budget.
struct ForgedOwner(AtomicI64);
impl GuardOwner for ForgedOwner {
    fn _remaining(&self) -> Result<f64, Raised> {
        Ok(60.0)
    }
    fn cancelled(&self) -> bool {
        false
    }
    fn max_bytes(&self) -> i64 {
        i64::MAX
    }
    fn guard_bytes(&self) -> &AtomicI64 {
        &self.0
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// One cell longer than the whole `max_bytes` among the owner's own reads is that budget's
/// `EXECUTION_RESOURCE_LIMIT` (PIE-R3004), as cells that only together pass it are, never R2's
/// `REFINEMENT_RESOURCE_LIMIT` (PIE-R3999 at the attempt).
#[test]
fn internal_metadata_bytes_cannot_escape_execution_budget() {
    let limits = ExecutionLimits {
        max_bytes: 32,
        ..ExecutionLimits::default()
    };
    let text = |n: usize| pietto_drivers::Value::Str("x".repeat(n).as_str().into());
    for row in [vec![text(33)], vec![text(16), text(16)]] {
        let owner = owner(&bag(), 5432, limits.clone());
        assert_eq!(
            code(owner._charge_internal(&[row], 0)),
            exec("EXECUTION_RESOURCE_LIMIT")
        );
    }
}

/// A guard statement argument longer than the whole `max_bytes`, as a caller's long text
/// parameter can be, is that budget's `GUARD_RESOURCE_LIMIT` (PIE-R3004), as arguments that only
/// together pass it are, never R2's `REFINEMENT_RESOURCE_LIMIT` (PIE-R3999); arguments of
/// exactly the budget are captured.
#[test]
fn a_guard_argument_longer_than_max_bytes_is_the_budget_refusal() {
    let preparation =
        guard_fixture::edited(0, "bag_one", "postgres", "-long-argument", str::to_owned);
    let program = prepare_program(&preparation, None, None).expect("a program");
    let native = render_guard(&statement_for(&program, "guard", None).expect("a statement"))
        .expect("a guard statement");
    let text = |n: usize| PyValue::Str("x".repeat(n).as_str().into());
    for (arguments, refused) in [
        (vec![text(65)], true),
        (vec![text(40), text(40)], true),
        (vec![text(32), text(32)], false),
    ] {
        let request = Arc::new(ObservedGuardRequest {
            program: program.clone(),
            limits: Arc::new(ExecutionLimits {
                max_bytes: 64,
                ..ExecutionLimits::default()
            }),
            isolation: "repeatable read".to_owned(),
            allow_guard_sql: true,
        });
        let owner = ForgedOwner(AtomicI64::new(0));
        let context = Arc::new(ForgedContext(program.clone()));
        let run = GuardRun::new(GuardRequest::Observed(request), context, &owner).expect("a run");
        let submission = NativeGuardStatement {
            statement: native.statement.clone(),
            sql: Vec::new(),
            uses: Vec::new(),
            arguments,
        };
        let got = (run._capture_submission(&owner, Arc::new(submission)))
            .map(|_| ())
            .map_err(|r| (r.class.to_owned(), r.message.clone()));
        let want = ("ValueError".to_owned(), "GUARD_RESOURCE_LIMIT".to_owned());
        assert_eq!(got, if refused { Err(want) } else { Ok(()) });
    }
}

/// Python's `guards=SimpleNamespace(native=native)`: a run of `program` on a forged context and
/// owner whose submission is `native`.
fn forged_guards(program: &Arc<GuardProgram>, native: NativeGuardStatement) -> Arc<GuardRun> {
    let owner = ForgedOwner(AtomicI64::new(0));
    let request = Arc::new(ObservedGuardRequest {
        program: program.clone(),
        limits: limits(),
        isolation: "repeatable read".to_owned(),
        allow_guard_sql: true,
    });
    let context = Arc::new(ForgedContext(program.clone()));
    let run = GuardRun::new(GuardRequest::Observed(request), context, &owner).expect("a run");
    run._capture_submission(&owner, Arc::new(native))
        .expect("a submission");
    Arc::new(run)
}

/// One forged `ParameterUse(domain, 0, 1, value)`.
fn forged_use(domain: &str, value: PyValue) -> Arc<ParameterUse> {
    Arc::new(ParameterUse {
        domain: domain.to_owned(),
        owner: UseOwnerValue::Index(0),
        index: 1,
        value,
        original: None,
    })
}

/// `test_guard_and_page_statements_send_each_parameter_with_its_type`, the page half on the
/// wire: the first page's only parameter, its row limit 256, is sent as a BIGINT (`int8`, OID
/// 20); a page use of any other domain is refused. The guard half is
/// [`guard_statements_send_each_parameter_with_its_type`].
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn guard_and_page_statements_send_each_parameter_with_its_type() {
    let artifact = bag();
    let server = Server::start(|port| world(&artifact, port), pages(vec![1, 2], healthy()));
    let mut owner = refined_owner(&artifact, server.port);
    assert_eq!(drain(&mut owner, &server), Ok(2));
    let page = server
        .sql()
        .into_iter()
        .find(|s| is_page(s))
        .expect("a page");
    let first = server
        .statements()
        .into_iter()
        .find(|(s, _)| is_page(s))
        .expect("a page");
    assert_eq!(first.1, [Some("256".to_owned())]);
    assert!(
        server.parse_types(&page).iter().all(|t| t == &[INT8]),
        "{:?}",
        server.parse_types(&page)
    );
    let last = owner.last_page.clone().expect("a last page");
    owner.last_page = Some(Arc::new(PageRequest {
        owner: last.owner,
        ordinal: last.ordinal,
        frontier: None,
        size: last.size,
        native: Arc::new(NativeStatement {
            statement: last.native.statement.clone(),
            sql: Vec::new(),
            uses: vec![forged_use("other", PyValue::Int(1.into()))],
            arguments: vec![PyValue::Int(1.into())],
        }),
    }));
    assert_eq!(
        code(owner._parameters("page")),
        exec("POSTGRES_ADBC_PARAMETER_TYPES")
    );
}

/// `test_guard_and_page_statements_send_each_parameter_with_its_type`, the guard half, on a
/// forged guard run (lead 09:18Z, port-forge; no driver): the guard statement of `DIRECT` with
/// `low: Int, label: Text | None` bound to `(3, None)`, without and with the compiled refinement,
/// sends `(3, None, 1, 1)` tagged `("Int", "Text", "Int", "Int")`; a guard use of the clock domain
/// is refused. 0.2.3 gives the same answers on the same record edits
/// (`stage2/prep/l5tscripted/dump_guard_parameters.py`).
#[test]
fn guard_statements_send_each_parameter_with_its_type() {
    let mut owner = owner(&bag(), 5432, ExecutionLimits::default());
    // `planned(tmp, body=body, policy="bind_safe_literals", wide_text=True)` is
    // the `source_text_wide` record with the test's body and policy.
    const IDENTITY: &str =
        r#"{\"key\": \"identifier_case\", \"scope\": \"statement\", \"value\": \"quoted_exact\"}"#;
    const PROTOCOL: &str = r#"{\"key\": \"parameter_protocol\", \"scope\": \"statement\", \"value\": \"postgres_extended\"}"#;
    let prepared =
        guard_fixture::edited(2, "source_text_wide", "postgres", "-parameters", |line| {
            (line.replacen(
                "query result:",
                "query result(low: Int, label: Text | None):",
                1,
            ))
            .replacen(
                "on lhs.id == r.id",
                "on lhs.id == r.id and lhs.id > low and r.key != label",
                1,
            )
            .replacen(IDENTITY, &format!("{IDENTITY}, {PROTOCOL}"), 1)
            .replacen(
                r#""options": {"wide_text": true}"#,
                r#""options": {"wide_text": true, "policy": "bind_safe_literals"}"#,
                1,
            )
        });
    let output = prepare_guarded_output(&prepared, None).expect("guarded output");
    let refined = prepare_refinement(
        &prepared.artifact,
        &tokens(&prepared.artifact, "key0"),
        &Arc::new(TieRefinement::default()),
        Some(output),
        None,
    )
    .expect("a refinement");
    let template = prepare_live_template(
        &prepared.artifact,
        Some(&prepared),
        Some(&refined),
        &supported(),
    )
    .expect("a template");
    let named: Vec<_> = (template.parameters.iter().cloned())
        .zip([PyValue::Int(3.into()), PyValue::None])
        .collect();
    let bound = bind_values(&template, &[], Some(&named)).expect("a binding");
    let guarded = bound.guarded.clone().expect("a guarded binding");
    let refinement =
        prepare_compiled_refinement(&bound.artifact, Some(bound.clone()), Some(&guarded))
            .expect("a compiled refinement");
    for refinement in [None, Some(refinement)] {
        let program =
            prepare_program(&guarded, Some(bound.clone()), refinement).expect("a program");
        let native = render_guard(&statement_for(&program, "guard", None).expect("a statement"))
            .expect("a guard statement");
        let sql = native.sql.clone();
        owner.refined_request = None;
        owner.guards = Some(forged_guards(&program, native));
        let (sent, arguments, tags) = owner._parameters("guard").expect("parameters");
        assert_eq!(sent, sql);
        assert_eq!(
            format!("{arguments:?}"),
            format!(
                "{:?}",
                [3, 0, 1, 1].map(|n| if n == 0 {
                    PyValue::None
                } else {
                    PyValue::Int(n.into())
                })
            )
        );
        assert_eq!(tags, ["Int", "Text", "Int", "Int"]);
    }
    let program = (owner.guards.as_ref())
        .map(|g| g.request.program().clone())
        .expect("a program");
    let statement = (owner.guards.as_ref())
        .and_then(|g| g.native())
        .expect("a native")
        .statement
        .clone();
    let clock = PyValue::Str(CLOCK.into());
    owner.guards = Some(forged_guards(
        &program,
        NativeGuardStatement {
            statement,
            sql: Vec::new(),
            uses: vec![forged_use("clock", clock.clone())],
            arguments: vec![clock],
        },
    ));
    assert_eq!(
        code(owner._parameters("guard")),
        exec("POSTGRES_ADBC_PARAMETER_TYPES")
    );
}

// ---- test_execution_postgres_source_assurance.py ----

/// `supported_compatibility()` for the tests: the schema's versions and a test code identity
/// (64 hex digits, as a digest is).
fn supported() -> Vec<CompiledValue> {
    let mut values: Vec<CompiledValue> = VERSIONS.iter().map(|v| CompiledValue::Int(*v)).collect();
    values.push(CompiledValue::str(&"5c".repeat(32)));
    values
}

/// The compiled request of `artifact`: `build_compiled`, `prepare_compiled_template`, its own
/// literal values bound, then `prepare_compiled_execution` on the ADBC route.
fn compiled_request(artifact: &Artifact, a: &Arc<PostgresAccess>) -> Arc<ExecutionRequest> {
    setup();
    let supported = supported();
    let template = prepare_live_template(artifact, None, None, &supported).expect("a template");
    let supplied: Vec<_> = (template.slots.iter())
        .map(|slot| {
            let value = match (&slot.original, template.artifact.fields()) {
                (Slot::Compiled(s), _) => s.site.position.literal.value.clone(),
                (Slot::Project(s), ArtifactFields::Project(p)) => {
                    (&p.arena.get(s.site.position.literal).value).into()
                }
                (Slot::Project(_), ArtifactFields::Compiled(_)) => panic!("a project slot"),
            };
            (slot.clone(), value)
        })
        .collect();
    let named = named_values(&template, None).expect("no header");
    let binding = bind_values(&template, &supplied, Some(&named)).expect("a binding");
    let premise = premise(a, &binding.artifact);
    match prepare_compiled_execution(
        &binding,
        pg(a),
        "postgres_adbc",
        limits(),
        "stable",
        None,
        Some(premise),
        None,
        false,
        &supported,
    ) {
        Ok(CompiledExecution::Plain(request)) => request,
        Ok(_) => panic!("not a plain request"),
        Err(e) => panic!("{e:?}"),
    }
}

/// `test_a_series_qualification_says_its_function_identity_is_fixed_by_emission` (D70.05): a
/// statement reading `generate_series` records that the function's identity is fixed by its
/// qualified emission and that no catalog check repeats it; without one the record names no
/// function. Both a compiled and an original ADBC request carry the fact, and beside a physical
/// root the relation facts are unchanged.
#[test]
fn a_series_qualification_says_its_function_identity_is_fixed_by_emission() {
    let a = access(5432);
    let series = artifact("Q_table_function_series/joined");
    let bag = artifact("G_emission_table_bag/bag");
    let items = || vec![("public".to_owned(), "items".to_owned())];
    let mut facts = Vec::new();
    for (request, roots) in [
        (compiled_request(&series, &a), vec![]),
        (request(&series, &a, ExecutionLimits::default()), items()),
        (request(&bag, &a, ExecutionLimits::default()), vec![]),
        (compiled_request(&bag, &a), items()),
    ] {
        let owner = PostgresADBCExecution::new(CompiledExecution::Plain(request)).expect("owner");
        let record =
            SourceQualification::new(0, owner.request.clone(), vec![], roots, vec![], vec![]);
        facts.push([
            record.relation_roots,
            record.relation_catalog,
            record.function_identity,
            record.function_catalog,
        ]);
    }
    assert_eq!(
        facts,
        [
            [
                "NONE",
                "NOT_CATALOG_CHECKED",
                "FIXED_BY_QUALIFIED_EMISSION",
                "NOT_CATALOG_CHECKED"
            ],
            [
                "PRESENT",
                "CHECKED",
                "FIXED_BY_QUALIFIED_EMISSION",
                "NOT_CATALOG_CHECKED"
            ],
            ["NONE", "NOT_CATALOG_CHECKED", "NONE", "NONE"],
            ["PRESENT", "CHECKED", "NONE", "NONE"],
        ]
        .map(|row| row.map(str::to_owned))
    );
}

// ---- test_execution_refinement_jit.py: the statement time (the ADBC route) ----

const CLOCK: &str = "2026-11-13 10:00:00.123456";

/// Answers the statement-time read with `readback` and stops the first page with an error.
fn clock_script(
    readback: String,
) -> impl Fn(&mut Session, &str, &[Option<String>]) -> Option<Reply> + Send + Sync + 'static {
    move |_: &mut Session, sql: &str, _: &[Option<String>]| {
        if sql == CLOCK_SQL {
            return Some(Reply::Rows(rows(1, vec![vec![text(&readback)]])));
        }
        is_page(sql).then(|| Reply::Error("XX000".to_owned(), "the script stops here".to_owned()))
    }
}

fn clock_reads(server: &Server) -> usize {
    server.sql().iter().filter(|s| *s == CLOCK_SQL).count()
}

/// A statement's text parameters and the parameter types of each Parse of it.
type Sent = (Vec<Option<String>>, Vec<Vec<u32>>);

/// The first page's parameters and its declared parameter types.
fn first_page(server: &Server) -> Option<Sent> {
    let (sql, params) = server.statements().into_iter().find(|(s, _)| is_page(s))?;
    Some((params, server.parse_types(&sql)))
}

/// `test_an_attempt_reads_its_statement_time_once_where_now_is_read` (the `postgres_adbc`
/// route): no read without `now()` or with a recovery's recorded time; otherwise exactly one
/// server read, which must be canonical Timestamp text, sent with the page as its Timestamp
/// parameter; a canceled read keeps its own code.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn an_attempt_reads_its_statement_time_once_where_now_is_read() {
    let plain = bag();
    let server = Server::start(
        |port| world(&plain, port),
        pages(vec![1, 2], clock_script(CLOCK.to_owned())),
    );
    let mut owner = refined_owner(&plain, server.port);
    assert_eq!(drain(&mut owner, &server), Ok(2));
    assert_eq!(clock_reads(&server), 0);

    let seen = now_bag();
    let server = Server::start(|port| world(&seen, port), clock_script(CLOCK.to_owned()));
    let mut owner = refined_owner(&seen, server.port);
    let stopped = drain(&mut owner, &server);
    assert!(
        matches!(&stopped, Err((_, message)) if message.contains("the script stops here")),
        "{stopped:?}"
    );
    assert_eq!(clock_reads(&server), 1);
    let page = first_page(&server).expect("a page");
    // The page's `(256, CLOCK)` tagged `("Int", "Timestamp")`: a Timestamp is canonical text
    // that the page's CAST reads (0.2.3 binds it as `pa.string()`).
    assert_eq!(page.0, [Some("256".to_owned()), Some(CLOCK.to_owned())]);
    assert_eq!(page.1, [[INT8, TEXT]]);

    let recorded = "2000-01-01 00:00:00.000000".to_owned();
    let server = Server::start(|port| world(&seen, port), clock_script(recorded));
    let r = refined_request(&seen, server.port);
    let r = Arc::new(RefinedExecutionRequest {
        execution: r.execution.clone(),
        refinement: r.refinement.clone(),
        live_r2: r.live_r2.clone(),
        clock: Some(CLOCK.to_owned()),
    });
    let mut owner = PostgresADBCExecution::new(CompiledExecution::Refined(r)).expect("owner");
    assert_eq!(drain(&mut owner, &server), stopped);
    assert_eq!(clock_reads(&server), 0);
    assert_eq!(first_page(&server).expect("a page"), page);

    for bad in [
        CLOCK.replace(' ', "T"),
        format!("{CLOCK}\n"),
        "infinity".to_owned(),
        format!("{CLOCK}+00:00"),
        format!("{CLOCK}Z"),
    ] {
        let server = Server::start(|port| world(&seen, port), clock_script(bad.clone()));
        let mut owner = refined_owner(&seen, server.port);
        assert_eq!(
            drain(&mut owner, &server),
            Err(exec("EXECUTION_CONTEXT")),
            "{bad:?}"
        );
        assert_eq!(clock_reads(&server), 1, "{bad:?}");
        assert_eq!(first_page(&server), None, "{bad:?}");
    }

    // A canceled read keeps its own code: the cancel arrives with the last source admission
    // read, so the statement time is never read.
    let control: Arc<OnceLock<Arc<AdbcControl>>> = Arc::new(OnceLock::new());
    let cancel = control.clone();
    let script = move |s: &mut Session, sql: &str, params: &[Option<String>]| {
        if sql.starts_with("SELECT a.attname::text,c.collname::text") {
            cancel.get().expect("the owner's control").cancel(false);
        }
        clock_script(CLOCK.to_owned())(s, sql, params)
    };
    let server = Server::start(|port| world(&seen, port), script);
    let mut owner = refined_owner(&seen, server.port);
    let _ = control.set(owner.control());
    assert_eq!(drain(&mut owner, &server), Err(exec("EXECUTION_CANCELED")));
    assert_eq!(clock_reads(&server), 0);
    assert_eq!(first_page(&server), None);
}

// ---- test_execution_refinement_jit.py: the statement time (the postgres_rows route) ----

/// The rows owner's session read after its `BEGIN`.
const SESSION_SQL: &str = "SELECT current_user,current_setting('transaction_isolation'),current_setting('transaction_read_only'),current_setting('client_encoding'),current_setting('search_path'),pg_backend_pid()";
/// `admit_postgres_sources`' session facts and its per-source collation read.
const SOURCES_SQL: &str = "SELECT current_setting('server_version_num'),current_setting('transaction_isolation'),current_setting('transaction_read_only'),current_setting('client_encoding')";
const COLLATIONS_SQL: &str = "SELECT a.attname,c.collname FROM pg_catalog.pg_attribute AS a JOIN pg_catalog.pg_collation AS c ON c.oid=a.attcollation WHERE a.attrelid=$1::regclass AND a.attnum>0 AND NOT a.attisdropped ORDER BY a.attnum";

/// [`world`] for pietto-drivers' client (the Psycopg owner's reads): its session read answers
/// the first connection's backend pid (200).
fn rows_world(artifact: &Artifact, port: u16) -> World {
    let mut w = world(artifact, port);
    let mut session = rows(
        6,
        vec![vec![
            text("reader"),
            text("repeatable read"),
            text("on"),
            text("UTF8"),
            text("pg_catalog"),
            big(200),
        ]],
    );
    session.cols[5].1 = INT4;
    w.answers.extend([
        (SESSION_SQL.to_owned(), None, session),
        (
            SOURCES_SQL.to_owned(),
            None,
            rows(
                4,
                vec![
                    ["180006", "repeatable read", "on", "UTF8"]
                        .map(text)
                        .to_vec(),
                ],
            ),
        ),
        (COLLATIONS_SQL.to_owned(), None, rows(2, vec![])),
    ]);
    w
}

/// A refined Psycopg-shaped owner (`PostgresExecution`) over `artifact` on `port`, with a
/// recovery's recorded statement time when `clock` is given. Its route is the plain `""`: the
/// `postgres_rows` route admits only compiled artifacts, and `_statement_clock` (Python's too)
/// never reads the route, which in the Python test only chooses this owner class.
fn rows_refined_owner(artifact: &Artifact, port: u16, clock: Option<&str>) -> PostgresExecution {
    setup();
    let q = refined(artifact);
    let r = prepare_refined_execution(&q, pg(&access(port)), limits(), "stable", None, "", None)
        .expect("a refined request");
    let r = Arc::new(RefinedExecutionRequest {
        execution: r.execution.clone(),
        refinement: r.refinement.clone(),
        live_r2: r.live_r2.clone(),
        clock: clock.map(str::to_owned),
    });
    PostgresExecution::new(CompiledExecution::Refined(r)).expect("owner")
}

/// [`drain`] of a rows owner.
fn drain_rows(owner: &mut PostgresExecution, server: &Server) -> Result<usize, (String, String)> {
    let mut rows = 0;
    loop {
        match owner.__next__() {
            Ok(Some(batch)) => rows += batch._batch.as_ref().map_or(0, |b| b.num_rows()),
            Ok(None) => return Ok(rows),
            Err(e) => {
                eprintln!("{:?} after {:#?}", raised(&e), server.sql());
                return Err(raised(&e));
            }
        }
    }
}

/// `test_an_attempt_reads_its_statement_time_once_where_now_is_read` (the `postgres_rows`
/// route, pietto-drivers' client): no read without `now()` or with a recovery's recorded time;
/// otherwise exactly one server read, which must be canonical Timestamp text and is the page's
/// statement time; a canceled attempt never reads it.
#[cfg(unix)] // the route needs the null character device
#[test]
fn an_attempt_reads_its_statement_time_once_where_now_is_read_postgres_rows() {
    if crate::forge::rerun_clean() {
        return;
    }
    let plain = bag();
    let server = Server::start(
        |port| rows_world(&plain, port),
        pages(vec![1, 2], clock_script(CLOCK.to_owned())),
    );
    let mut owner = rows_refined_owner(&plain, server.port, None);
    assert_eq!(drain_rows(&mut owner, &server), Ok(2));
    assert_eq!(clock_reads(&server), 0);

    let seen = now_bag();
    let server = Server::start(
        |port| rows_world(&seen, port),
        clock_script(CLOCK.to_owned()),
    );
    let mut owner = rows_refined_owner(&seen, server.port, None);
    let stopped = drain_rows(&mut owner, &server);
    assert!(
        matches!(&stopped, Err((_, message)) if message.contains("the script stops here")),
        "{stopped:?}"
    );
    assert_eq!(clock_reads(&server), 1);
    let page = first_page(&server).expect("a page");
    assert_eq!(page.0, [Some("256".to_owned()), Some(CLOCK.to_owned())]);

    let recorded = "2000-01-01 00:00:00.000000".to_owned();
    let server = Server::start(|port| rows_world(&seen, port), clock_script(recorded));
    let mut owner = rows_refined_owner(&seen, server.port, Some(CLOCK));
    assert_eq!(drain_rows(&mut owner, &server), stopped);
    assert_eq!(clock_reads(&server), 0);
    assert_eq!(first_page(&server).expect("a page"), page);

    for bad in [
        CLOCK.replace(' ', "T"),
        format!("{CLOCK}\n"),
        "infinity".to_owned(),
        format!("{CLOCK}+00:00"),
        format!("{CLOCK}Z"),
    ] {
        let server = Server::start(|port| rows_world(&seen, port), clock_script(bad.clone()));
        let mut owner = rows_refined_owner(&seen, server.port, None);
        assert_eq!(
            drain_rows(&mut owner, &server),
            Err(exec("EXECUTION_CONTEXT")),
            "{bad:?}"
        );
        assert_eq!(clock_reads(&server), 1, "{bad:?}");
        assert_eq!(first_page(&server), None, "{bad:?}");
    }

    // Python sets the owner's cancel event: here the cancel arrives with the last source
    // admission read, so the statement time is never read.
    let control: Arc<OnceLock<Arc<PostgresControl>>> = Arc::new(OnceLock::new());
    let cancel = control.clone();
    let script = move |s: &mut Session, sql: &str, params: &[Option<String>]| {
        if sql == COLLATIONS_SQL {
            cancel.get().expect("the owner's control").cancel(false);
        }
        clock_script(CLOCK.to_owned())(s, sql, params)
    };
    let server = Server::start(|port| rows_world(&seen, port), script);
    let mut owner = rows_refined_owner(&seen, server.port, None);
    let _ = control.set(owner.control());
    assert_eq!(
        drain_rows(&mut owner, &server),
        Err(exec("EXECUTION_CANCELED"))
    );
    assert_eq!(clock_reads(&server), 0);
    assert_eq!(first_page(&server), None);
}

// ---- the half after acceptance of the tamper guards (lead 2026-12-07T05:34Z) ----

/// `test_access_mutation_after_acceptance` and `test_premise_mutation_after_acceptance`, the
/// half after acceptance: once the request is prepared, the caller's access and premise reach
/// the server only as they were at construction. The request shares the premise, so the caller
/// cannot borrow it mutably (`Arc::get_mut` is None), and a write to the caller's access copies
/// it (`Arc::make_mut`): the attempt still logs in as `reader` to `db` with the constructed
/// password and delivers.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn access_and_premise_mutation_after_acceptance_never_reach_the_server() {
    let artifact = bag();
    let server = start(&artifact, healthy());
    setup();
    let mut a = access(server.port);
    let mut p = premise(&a, &artifact);
    let r = prepare_execution(
        &artifact,
        pg(&a),
        limits(),
        "stable",
        None,
        None,
        None,
        None,
        "postgres_adbc",
        Some(p.clone()),
        None,
    )
    .expect("a request");
    let mut owner = PostgresADBCExecution::new(CompiledExecution::Plain(r)).expect("owner");
    assert!(Arc::get_mut(&mut p).is_none());
    let caller = Arc::make_mut(&mut a);
    caller.host = "elsewhere".to_owned();
    caller.port = 1;
    caller.database = "other".to_owned();
    caller.user = "attacker".to_owned();
    caller.password = "/elsewhere.pem".to_owned();
    caller.sslmode = "require".to_owned();
    caller.ca_file = Some("/elsewhere.pem".to_owned());
    assert_eq!(drain(&mut owner, &server), Ok(2));
    let logins = server.logins();
    assert!(!logins.is_empty());
    for login in logins {
        assert_eq!(
            (
                login.param("user"),
                login.param("database"),
                login.password_ok
            ),
            (Some("reader"), Some("db"), true)
        );
    }
}

// ---- Phase87 S1: `verify_keys`, the owners' statement order ----

/// The key scan of [`keyed_template`]'s source: [`RELATION`]'s `unique(id)`.
const KEY_SCAN: &str = "SELECT 1 FROM \"public\".\"phase66 parent only\" WHERE (\"id\" IS NOT NULL) GROUP BY \"id\" HAVING (count(*) > 1) LIMIT 1";
const STATEMENT_TIMEOUT: &str = "SELECT pg_catalog.set_config('statement_timeout',$1,true)";

/// Each catalog read's column types, which the `postgres_rows` owner checks on its replies
/// (`project_postgres_source_assurance_verification::verify_native_reply`).
const CATALOG_TYPES: &[(&str, &[u32])] = &[
    ("resolve", &[INT8]),
    (
        "relation",
        &[
            INT8, TEXT, TEXT, TEXT, TEXT, INT8, BOOL, BOOL, TEXT, INT8, TEXT, INT8, BOOL,
        ],
    ),
    ("attributes", &[INT4, TEXT, INT8, INT8, TEXT, TEXT]),
    ("children", &[INT8, INT4, BOOL]),
    ("rewrite", &[INT8, TEXT, TEXT, BOOL, TEXT, TEXT]),
    (
        "function",
        &[
            INT8, TEXT, TEXT, TEXT, TEXT, TEXT, TEXT, INT8, TEXT, BOOL, TEXT, BOOL, TEXT, INT8,
            BOOL,
        ],
    ),
    (
        "type",
        &[
            INT8, TEXT, TEXT, TEXT, INT8, INT8, INT8, INT8, INT8, INT8, BOOL,
        ],
    ),
    ("collation", &[INT8, TEXT, TEXT, TEXT, BOOL, INT4, BOOL]),
    ("role", &[INT8, TEXT, BOOL, BOOL, BOOL]),
    ("members", &[INT8, INT8, INT8, BOOL, BOOL, BOOL]),
];

/// [`bag`]'s project with `unique(id)` declared and `result` counting its self-join's rows per
/// `id`: a joined aggregation, so `verify_keys` checks the key.
fn keyed_template() -> Arc<ExecutionTemplate> {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    let dir = DIR.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("postgres_scripted_keys");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let from = corpus("G_scan_row_domains/view_rows");
        for file in ["contract.json", "pietto.toml"] {
            std::fs::copy(from.join(file), dir.join(file)).expect("copy");
        }
        let main = "shape One:\n    id: Int\n    one_id = unique(id)\nsource rows: One = postgres.table(\"row.domain.locator.not.sql\")\nquery result:\n    from rows\n    let r2 = rows\n    inner join r2 on rows.id == r2.id\n    group by:\n        rows.id\n    select:\n        i = rows.id\n        n = count()\n";
        std::fs::write(dir.join("main.pietto"), main).expect("main");
        dir
    });
    setup();
    prepare_live_template(&artifact_in(dir), None, None, &supported()).expect("a template")
}

/// Open an owner, read at most `$batches` batches and close it: the rows read, or the raise, and
/// the outcome.
macro_rules! read_batches {
    ($owner:expr, $batches:expr) => {{
        let mut owner = $owner.expect("an owner");
        let mut rows = 0;
        let result = owner.open().and_then(|()| {
            for _ in 0..$batches {
                let Some(batch) = owner.__next__()? else {
                    break;
                };
                rows += batch._batch.as_ref().map_or(0, |b| b.num_rows());
            }
            Ok(rows)
        });
        owner.close();
        (result.map_err(|e| raised(&e)), owner.outcome())
    }};
}

/// One attempt of [`keyed_template`] on `route` with the switch `on`, as `execute()` prepares it,
/// against a healthy session whose key scan finds two equal rows when `duplicate`: the rows read
/// or the raise, and every statement the server saw.
fn keyed_attempt(
    route: &str,
    on: bool,
    duplicate: bool,
) -> (Result<usize, (String, String)>, Vec<String>) {
    let found = if duplicate {
        vec![vec![big(1)]]
    } else {
        Vec::new()
    };
    let (read, _, sql) = keyed_attempt_under(route, on, found, limits(), usize::MAX);
    (read, sql)
}

/// [`keyed_attempt`] under `limits`, whose key scan finds the rows `found`, closed after at most
/// `batches` batches, with its outcome.
fn keyed_attempt_under(
    route: &str,
    on: bool,
    found: Vec<Vec<Cell>>,
    limits: Arc<ExecutionLimits>,
    batches: usize,
) -> (
    Result<usize, (String, String)>,
    ExecutionOutcome,
    Vec<String>,
) {
    let template = keyed_template();
    let artifact = template.artifact.clone();
    let adbc = route == "postgres_adbc";
    let server = Server::start(
        move |port| {
            let mut w = if adbc {
                world(&artifact, port)
            } else {
                let mut w = rows_world(&artifact, port);
                for (sql, _, rows) in &mut w.answers {
                    let kind =
                        (CATALOG_TYPES.iter()).find(|(k, _)| sql_of(k) == Some(sql.as_str()));
                    if let Some((_, types)) = kind {
                        rows.cols = (types.iter().enumerate())
                            .map(|(i, t)| (format!("c{i}"), *t))
                            .collect();
                    }
                }
                w
            };
            let sql = String::from_utf8(artifact.fields().rendered().sql.clone()).expect("UTF-8");
            let counts = vec![vec![big(1), big(1)], vec![big(2), big(1)]];
            w.answers.splice(
                0..0,
                [
                    (KEY_SCAN.to_owned(), None, rows(1, found.clone())),
                    (sql, None, Rows::new(&[("i", INT8), ("n", INT8)], counts)),
                ],
            );
            w
        },
        // pietto-drivers deallocates its prepared statements after a ROLLBACK, as psycopg does.
        |_: &mut Session, sql: &str, _: &[Option<String>]| {
            (sql == "DEALLOCATE ALL").then(|| Reply::Command(sql.to_owned()))
        },
    );
    let a = access(server.port);
    let schemas = vec![RELATION.0.to_owned(), "pg_catalog".to_owned()];
    let supported = supported();
    let (read, outcome) = if adbc {
        read_batches!(
            prepare_postgres_adbc_attempt(
                &template, a, schemas, on, limits, "stable", None, None, &supported
            ),
            batches
        )
    } else {
        read_batches!(
            prepare_attempt(
                &template, a, route, schemas, on, limits, "stable", None, None, &supported
            ),
            batches
        )
    };
    (read, outcome, server.sql())
}

/// Off, an attempt sends no scan, even over a duplicate. On, it sends `scan` (the key scan and
/// what precedes it) as the last step of opening, after every qualifying read and before the
/// statement, and otherwise the statements it sends off. A row back fails the attempt as it opens
/// with `POSTGRES_SOURCE_UNIQUE`: after the scan the server sees no statement, only the owner's
/// context read and its rollback.
fn keyed_statement_order(route: &str, scan: &[&str]) {
    let statement = String::from_utf8(keyed_template().artifact.fields().rendered().sql.clone())
        .expect("UTF-8");
    let (off, off_sql) = keyed_attempt(route, false, true);
    assert_eq!(off, Ok(2), "{off_sql:#?}");
    assert!(!off_sql.iter().any(|s| s == KEY_SCAN), "{off_sql:#?}");

    let (on, on_sql) = keyed_attempt(route, true, false);
    assert_eq!(on, Ok(2), "{on_sql:#?}");
    let at = on_sql.iter().position(|s| s == KEY_SCAN).expect("a scan");
    let first = at + 1 - scan.len();
    let sent: Vec<&str> = on_sql[first..=at].iter().map(String::as_str).collect();
    assert_eq!(sent, scan, "{on_sql:#?}");
    let mut without = on_sql.clone();
    without.drain(first..=at);
    assert_eq!(without, off_sql);
    let catalog = |s: &String| SQL.iter().any(|(_, known)| *known == s.as_str());
    assert!(on_sql[..first].iter().any(catalog), "{on_sql:#?}");
    assert!(!on_sql[at..].iter().any(catalog), "{on_sql:#?}");
    assert!(
        on_sql.iter().position(|s| *s == statement) > Some(at),
        "{on_sql:#?}"
    );

    let (refused, refused_sql) = keyed_attempt(route, true, true);
    assert_eq!(
        refused,
        Err(exec("POSTGRES_SOURCE_UNIQUE")),
        "{refused_sql:#?}"
    );
    assert_eq!(refused_sql[..=at], on_sql[..=at]);
    let after: Vec<&str> = refused_sql[at + 1..].iter().map(String::as_str).collect();
    assert!(after.contains(&"ROLLBACK"), "{after:#?}");
    assert!(
        (after.iter()).all(|s| [CONTEXT_SQL, "ROLLBACK", "DEALLOCATE ALL"].contains(s)),
        "{after:#?}"
    );
}

/// Phase87 S1 on the `postgres_rows` owner (pietto-drivers' client), whose statement timeout of
/// the time left bounds each scan as it bounds the statement (the route has no deadline timer).
#[cfg(unix)] // the route needs the null character device
#[test]
fn verify_keys_scans_last_as_a_postgres_rows_attempt_opens() {
    if crate::forge::rerun_clean() {
        return;
    }
    keyed_statement_order("postgres_rows", &[STATEMENT_TIMEOUT, KEY_SCAN]);
}

/// Phase87 S1 on the `postgres_adbc` owner, whose deadline timer bounds each scan.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn verify_keys_scans_last_as_a_postgres_adbc_attempt_opens() {
    if crate::forge::rerun_clean() {
        return;
    }
    keyed_statement_order("postgres_adbc", &[KEY_SCAN]);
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

/// The context read before COMMIT counts under `max_bytes` as the other qualifying reads do: one
/// byte below the smallest budget that completes, only that last read crosses it, and the
/// attempt on `route` ends after its rows with `EXECUTION_RESOURCE_LIMIT` (PIE-R3004), never
/// `EXECUTION_FINALIZATION` (PIE-R3006, a failed COMMIT or ROLLBACK); COMMIT is never sent.
fn context_read_before_commit_counts_under_max_bytes(route: &str) {
    let attempt = |max_bytes| {
        let limits = ExecutionLimits {
            max_bytes,
            ..ExecutionLimits::default()
        };
        keyed_attempt_under(route, false, Vec::new(), Arc::new(limits), usize::MAX)
    };
    let complete = smallest_budget(|max_bytes| attempt(max_bytes).0.is_ok());
    let (rows, _, sql) = attempt(complete);
    assert_eq!(rows, Ok(2), "{sql:#?}");
    assert!(sql.iter().any(|s| s == "COMMIT"), "{sql:#?}");
    let (refused, _, refused_sql) = attempt(complete - 1);
    assert_eq!(
        refused,
        Err(exec("EXECUTION_RESOURCE_LIMIT")),
        "{refused_sql:#?}"
    );
    // The same statements up to the context read that COMMIT follows, then none.
    let commit = sql.iter().position(|s| s == "COMMIT").expect("COMMIT");
    assert_eq!(sql[commit - 1], CONTEXT_SQL);
    assert_eq!(refused_sql, sql[..commit]);
}

#[cfg(unix)] // the route needs the null character device
#[test]
fn the_context_read_before_commit_counts_under_max_bytes() {
    if crate::forge::rerun_clean() {
        return;
    }
    context_read_before_commit_counts_under_max_bytes("postgres_rows");
}

/// The same on `postgres_adbc`, whose reads count as the driver returns them.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn the_adbc_context_read_before_commit_counts_under_max_bytes() {
    if crate::forge::rerun_clean() {
        return;
    }
    context_read_before_commit_counts_under_max_bytes("postgres_adbc");
}

/// The context read before an early close's ROLLBACK counts under `max_bytes` too: one byte below
/// the smallest budget whose early close stops without a failure, nothing is raised, ROLLBACK is
/// never sent, and the primary failure carries the budget's word, which the public outcome
/// reports as PIE-R3004, not as a failed ROLLBACK (PIE-R3006).
fn context_read_of_an_early_close_counts_under_max_bytes(route: &str) {
    let attempt = |max_bytes| {
        let limits = ExecutionLimits {
            max_bytes,
            ..ExecutionLimits::default()
        };
        keyed_attempt_under(route, false, Vec::new(), Arc::new(limits), 1)
    };
    let enough = smallest_budget(|max_bytes| attempt(max_bytes).1.primary.is_none());
    let (rows, o, sql) = attempt(enough);
    assert_eq!(
        (rows, o.transaction.as_str()),
        (Ok(2), "ROLLBACK_ACK"),
        "{o:?}"
    );
    let (rows, o, refused_sql) = attempt(enough - 1);
    assert_eq!(rows, Ok(2), "{refused_sql:#?}");
    assert_eq!(
        (o.source.as_str(), o.transaction.as_str()),
        ("EARLY_CLOSE", "UNKNOWN")
    );
    let Some(ExecutionFailure::ExecutionFailureBase(primary)) = &o.primary else {
        panic!("no primary failure: {o:?}");
    };
    assert_eq!(
        (
            primary.phase.as_str(),
            primary.kind.as_str(),
            primary.detail
        ),
        (
            "transaction",
            "ExecutionError",
            Some("EXECUTION_RESOURCE_LIMIT")
        )
    );
    assert!(o.cleanup_failures.is_empty(), "{o:?}");
    // The same statements up to the context read that ROLLBACK follows, then none.
    let rollback = (sql.iter().position(|s| s == "ROLLBACK")).expect("ROLLBACK");
    assert_eq!(sql[rollback - 1], CONTEXT_SQL);
    assert_eq!(refused_sql, sql[..rollback]);
}

#[cfg(unix)] // the route needs the null character device
#[test]
fn the_context_read_of_an_early_close_counts_under_max_bytes() {
    if crate::forge::rerun_clean() {
        return;
    }
    context_read_of_an_early_close_counts_under_max_bytes("postgres_rows");
}

/// The same on `postgres_adbc`, whose reads count as the driver returns them.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn the_adbc_context_read_of_an_early_close_counts_under_max_bytes() {
    if crate::forge::rerun_clean() {
        return;
    }
    context_read_of_an_early_close_counts_under_max_bytes("postgres_adbc");
}

/// A key-scan cell longer than the whole `max_bytes`, which on `postgres_rows` is the only bound
/// of that read, is that budget's `EXECUTION_RESOURCE_LIMIT` (PIE-R3004), never R2's
/// `REFINEMENT_RESOURCE_LIMIT` (PIE-R3999 at the attempt): the budget lets every earlier read
/// pass, and the scan's one row holds a text one byte longer than it.
#[cfg(unix)] // the route needs the null character device
#[test]
fn a_key_scan_cell_longer_than_max_bytes_is_the_budget_refusal() {
    if crate::forge::rerun_clean() {
        return;
    }
    let max_bytes = 1 << 16;
    let limits = Arc::new(ExecutionLimits {
        max_bytes,
        ..ExecutionLimits::default()
    });
    let attempt =
        |found| keyed_attempt_under("postgres_rows", true, found, limits.clone(), usize::MAX);
    let (read, _, sql) = attempt(Vec::new());
    assert_eq!(read, Ok(2), "{sql:#?}");
    let long = "x".repeat(usize::try_from(max_bytes).expect("a length") + 1);
    let (refused, _, sql) = attempt(vec![vec![text(&long)]]);
    assert_eq!(refused, Err(exec("EXECUTION_RESOURCE_LIMIT")), "{sql:#?}");
}
