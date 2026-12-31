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

use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};

use pietto_drivers::Value as Native;
use pietto_drivers::postgres::conn::{ConnectParams, Connection, Cursor, RESULT_SIZE, SslMode};
use pietto_drivers::postgres::errors::PgError;
use pietto_emit::_project::project_premise_proof::{POSTGRES_COLLATIONS_SQL, RelationPremises};
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_check_execution::{
    CheckOwner, CheckRun, CheckedRule, ROLLBACK_TO_SAVEPOINT, SAVEPOINT, ServerStatement,
    run_checks,
};
use pietto_exec::_project::project_execution::{
    CompiledExecution, CompiledOwner, ExecutionFailure, ExecutionLimits, ExecutionOutcome,
    ExecutionRequest, PIN_CHECK, PostgresADBCDeploymentPremise, PostgresAccess, RowSecurity,
    Verify, prepare_compiled_execution, prepare_execution,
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
    GuardProgram, GuardStatement, NativeGuardStatement, prepare_program, statement_for,
};
use pietto_exec::_project::project_guard_rendering::render_guard;
use pietto_exec::_project::project_guard_runtime::{
    GuardRequest, GuardRun, ObservedGuardRequest, prepare_guarded_execution,
};
use pietto_exec::_project::project_postgres_source_assurance::{
    NOT_NULL_SQL, RELOADED_SQL, SERIAL_SQL, SourceQualification, UNIQUE_INDEXES_SQL, sql_of,
};
use pietto_exec::_project::project_postgres_source_assurance_verification::Closure;
use pietto_exec::_project::project_postgres_view_admission::Named;
use pietto_exec::_project::project_premise_verification::{
    FailedPremise, PremiseOwner, PremiseSubject, RefusedView,
};
use pietto_exec::_project::project_public_execution::{
    attempt_facts, prepare_attempt, prepare_postgres_adbc_attempt,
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
    Answer, BOOL, Cell, DATE, INT4, INT8, Reply, Rows, Server, Session, TEXT, TIMESTAMPTZ, World,
};

/// The source relation of [`bag`]'s project.
const RELATION: (&str, &str) = ("public", "phase66 parent only");
/// The first statement of an attempt on [`RELATION`].
const LOCK: &str = "LOCK TABLE \"public\".\"phase66 parent only\" IN ACCESS SHARE MODE";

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
        verify: Verify::Trust,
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
        (
            "column_types",
            vec!["50000"],
            5,
            vec![vec![
                text("id"),
                big(20),
                big(-1),
                text("bigint"),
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
            collations_sql(),
            None,
            rows(2, vec![]),
        ),
        (JIT_OFF_SQL.to_owned(), None, rows(1, vec![vec![text("off")]])),
        (SERIAL_SQL.to_owned(), None, rows(1, vec![vec![text("0")]])),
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
pub fn tokens(artifact: &Artifact, column: &str) -> Vec<Arc<RetainedSourceRequirement>> {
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

/// The query and a recoverable page both filter before the stored value and only once.
#[test]
fn a_postgres_page_counts_a_stored_filter_once() {
    use pietto_exec::_project::project_refinement_rendering::render;

    let steps: String = (0..12)
        .map(|i| format!("    let v{} = v{i} + v{i}\n", i + 1))
        .collect();
    let main = format!(
        "shape One:\n    id: Int\nsource rows: One = postgres.table(\"rows\")\nquery result:\n    from rows\n    let v0 = 100 / id\n{steps}    where id != 0 and v12 > 7\n    select id, v = v12\n"
    );
    let contract =
        std::fs::read_to_string(corpus("G_scan_row_domains/view_rows").join("contract.json"))
            .expect("the contract of bag");
    let artifact = crate::compiled_asof::emitted(&main, &contract, "postgres");
    let query = refined(&artifact);
    let page = render(&query.statement, &artifact, &[], None, None).expect("a page");
    let statement = artifact.fields().rendered().sql.clone();
    for (sql, guarded) in [(statement, true), (page.sql, false)] {
        let sql = String::from_utf8(sql).expect("UTF-8");
        let stored = sql
            .find(" AS MATERIALIZED (")
            .unwrap_or_else(|| panic!("no stored relation: {sql}"));
        // Only the query guards its projection. Both estimate the filter in WHERE.
        let (guard, tests) = sql.split_once(" WHERE ").expect("a filter");
        assert_eq!(tests.matches(" <> ").count(), 1, "{sql}");
        assert_eq!(guard.contains("CASE WHEN "), guarded, "{sql}");
        assert_eq!(guard.contains(" <> "), guarded, "{sql}");
        assert!(!sql[stored..].contains(" <> "), "{sql}");
        assert!(sql[stored..].contains(" > "), "{sql}");
    }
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
/// set another way, as one whose types the driver does not know because `quote_all_identifiers`
/// quotes the names that it looks for; each ends the attempt before a source is read, and its
/// transaction is rolled back.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn native_context_names_another_server_version_apart_from_another_session() {
    for (at, other, quoted, reason) in [
        (0, big(170_010), false, "POSTGRES_ADBC_SERVER_VERSION"),
        (0, big(180_006), true, "POSTGRES_ADBC_NATIVE_CONTEXT"),
        (3, text("other"), false, "POSTGRES_ADBC_NATIVE_CONTEXT"),
    ] {
        let artifact = bag();
        let script = move |_: &mut Session, sql: &str, _: &[Option<String>]| {
            if quoted && sql.contains("FROM pg_catalog.pg_type WHERE (typreceive != 0") {
                let named = |(oid, name): (u32, &str)| {
                    let receive = text(&format!("\"{name}recv\""));
                    vec![big(oid.into()), text(name), receive, big(0), big(0), big(0)]
                };
                let types = [(INT8, "int8"), (INT4, "int4"), (TEXT, "text")].map(named);
                return Some(Reply::Rows(rows(6, types.to_vec())));
            }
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
        let outcome = owner.outcome();
        assert_eq!(
            (
                &*outcome.transaction,
                &*outcome.cleanup,
                outcome.cleanup_failures.len()
            ),
            ("ROLLBACK_ACK", "LOCAL_CLOSED_REMOTE_UNOBSERVED", 0),
            "{reason} {outcome:?}"
        );
        assert_eq!(sql[sql.len() - 2..], [CONTEXT_SQL, "ROLLBACK"], "{reason}");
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
            LOCK,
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
/// `REFINEMENT_RESOURCE_LIMIT`.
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
/// together pass it are, never R2's `REFINEMENT_RESOURCE_LIMIT`; arguments of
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

/// The guard statement of `DIRECT`, with `header` and one more `condition`, bound to `values`:
/// without and with the compiled refinement.
fn parameter_guards(
    header: &str,
    condition: &str,
    values: &[PyValue],
) -> Vec<(Arc<GuardProgram>, Arc<GuardStatement>)> {
    // `planned(tmp, body=body, policy="bind_safe_literals", wide_text=True)` is
    // the `source_text_wide` record with the test's body and policy.
    const IDENTITY: &str =
        r#"{\"key\": \"identifier_case\", \"scope\": \"statement\", \"value\": \"quoted_exact\"}"#;
    const PROTOCOL: &str = r#"{\"key\": \"parameter_protocol\", \"scope\": \"statement\", \"value\": \"postgres_extended\"}"#;
    let prepared =
        guard_fixture::edited(2, "source_text_wide", "postgres", "-parameters", |line| {
            (line.replacen("query result:", &format!("query result({header}):"), 1))
                .replacen(
                    "on lhs.id == r.id",
                    &format!("on lhs.id == r.id and {condition}"),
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
        .zip(values.iter().cloned())
        .collect();
    let bound = bind_values(&template, &[], Some(&named)).expect("a binding");
    let guarded = bound.guarded.clone().expect("a guarded binding");
    let refinement =
        prepare_compiled_refinement(&bound.artifact, Some(bound.clone()), Some(&guarded))
            .expect("a compiled refinement");
    [None, Some(refinement)]
        .map(|refinement| {
            let program =
                prepare_program(&guarded, Some(bound.clone()), refinement).expect("a program");
            let statement = statement_for(&program, "guard", None).expect("a statement");
            (program, statement)
        })
        .into()
}

/// The text of `starts_with` holds its second operand twice: the guard statement binds both.
#[test]
fn a_guard_statement_binds_a_parameter_that_its_text_repeats() {
    let label = PyValue::Str("a".into());
    let values = [label];
    for (_, statement) in parameter_guards("label: Text", "starts_with(r.key, label)", &values) {
        let native = render_guard(&statement);
        assert!(native.is_ok(), "{:?}", native.err());
    }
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
    let guards = parameter_guards(
        "low: Int, label: Text | None",
        "lhs.id > low and r.key != label",
        &[PyValue::Int(3.into()), PyValue::None],
    );
    for (program, statement) in guards {
        let native = render_guard(&statement).expect("a guard statement");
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
        let record = SourceQualification::new(
            0,
            owner.request.clone(),
            vec![],
            roots,
            vec![],
            Closure::default(),
        );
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
        proven: Default::default(),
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
        if sql == collations_sql() {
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
/// `admit_postgres_sources`' session facts.
const SOURCES_SQL: &str = "SELECT current_setting('server_version_num'),current_setting('transaction_isolation'),current_setting('transaction_read_only'),current_setting('client_encoding')";

/// Each route's per-source collation read.
fn collations_sql() -> String {
    POSTGRES_COLLATIONS_SQL.replace("$1::oid", "$1::regclass")
}

/// The answer to [`SESSION_SQL`] of a session that `role` runs, with the first connection's backend
/// pid (200).
fn session_rows(role: &str) -> Rows {
    let mut session = rows(
        6,
        vec![vec![
            text(role),
            text("repeatable read"),
            text("on"),
            text("UTF8"),
            text("pg_catalog"),
            big(200),
        ]],
    );
    session.cols[5].1 = INT4;
    session
}

/// [`world`] for pietto-drivers' client (the Psycopg owner's reads).
fn rows_world(artifact: &Artifact, port: u16) -> World {
    let mut w = world(artifact, port);
    w.answers.extend([
        (SESSION_SQL.to_owned(), None, session_rows("reader")),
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
        proven: Default::default(),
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
        if sql == collations_sql() {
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

// ---- the premises' verification, the owners' statement order ----

/// The NULL test of [`keyed_template`]'s source, [`RELATION`]'s `id`.
const NULL_COUNT: &str =
    "SELECT count(*) FILTER (WHERE \"id\" IS NULL) FROM \"public\".\"phase66 parent only\"";
/// The scan of its `unique(id)`, and the count that follows a duplicate.
const KEY_SCAN: &str = "SELECT 1 FROM \"public\".\"phase66 parent only\" WHERE (\"id\" IS NOT NULL) GROUP BY \"id\" HAVING (count(*) > 1) LIMIT 1";
const KEY_COUNT: &str = "SELECT count(*) FROM (SELECT 1 FROM \"public\".\"phase66 parent only\" WHERE (\"id\" IS NOT NULL) GROUP BY \"id\" HAVING (count(*) > 1)) AS \"d\"";
const STATEMENT_TIMEOUT: &str = "SELECT pg_catalog.set_config('statement_timeout',$1,true)";

/// Each catalog read's column types. The rows owner checks these on its replies and ADBC
/// describes the statement before binding the catalog object that determines the rows.
const CATALOG_TYPES: &[(&str, &[u32])] = &[
    ("resolve", &[INT8]),
    (
        "relation",
        &[
            INT8, TEXT, TEXT, TEXT, TEXT, INT8, BOOL, BOOL, TEXT, INT8, TEXT, INT8, BOOL,
        ],
    ),
    ("attributes", &[INT4, TEXT, INT8, INT8, TEXT, TEXT]),
    ("column_types", &[TEXT, INT8, INT4, TEXT, TEXT]),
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
    (
        "operator",
        &[INT8, TEXT, TEXT, INT8, INT8, INT8, INT8, BOOL],
    ),
    ("populated", &[BOOL]),
    ("depends", &[TEXT, INT8]),
    ("function_name", &[TEXT]),
    ("operator_name", &[TEXT]),
    ("type_name", &[TEXT]),
    ("relation_name", &[TEXT]),
    ("role", &[INT8, TEXT, BOOL, BOOL, BOOL]),
    ("row_security", &[BOOL]),
    ("policies", &[TEXT, TEXT, BOOL, BOOL]),
    ("members", &[INT8, INT8, INT8, BOOL, BOOL, BOOL]),
];

/// [`bag`]'s project with `unique(id)` declared and `result` summing its self-join's rows per
/// `id`: it relies on `id` holding no NULL and on the key.
fn keyed_template() -> Arc<ExecutionTemplate> {
    static TEMPLATE: OnceLock<Arc<ExecutionTemplate>> = OnceLock::new();
    let query = "query result:\n    from rows\n    let r2 = rows\n    inner join r2 on rows.id == r2.id\n    group by:\n        rows.id\n    select:\n        i = rows.id\n        n = sum(rows.id)\n";
    (TEMPLATE.get_or_init(|| keyed_template_of("postgres_scripted_keys", query))).clone()
}

/// The template of `query`, named `result`, over [`bag`]'s source with `unique(id)` declared.
fn keyed_template_of(name: &str, query: &str) -> Arc<ExecutionTemplate> {
    keyed_template_as(name, query, None)
}

/// [`keyed_template_of`], whose contract names the role that reads the source.
fn keyed_template_as(name: &str, query: &str, role: Option<&str>) -> Arc<ExecutionTemplate> {
    keyed_template_over(name, query, &[("rows", RELATION.1, role)])
}

/// [`keyed_template_as`] over `sources`: the name of each, its relation and its role.
fn keyed_template_over(
    name: &str,
    query: &str,
    sources: &[(&str, &str, Option<&str>)],
) -> Arc<ExecutionTemplate> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let from = corpus("G_scan_row_domains/view_rows");
    std::fs::copy(from.join("pietto.toml"), dir.join("pietto.toml")).expect("copy");
    let contract = std::fs::read_to_string(from.join("contract.json")).expect("a contract");
    let (start, rest) = contract.split_once(r#""sources":["#).expect("the sources");
    let (own, end) = rest.split_once(r#"],"target""#).expect("the target");
    let mut source = "shape One:\n    id: Int\n    one_id = unique(id)\n".to_owned();
    let mut declared = Vec::new();
    for (name, relation, role) in sources {
        source += &format!("source {name}: One = postgres.table(\"row.domain.locator.not.sql\")\n");
        let premise = role.map_or_else(String::new, |role| {
            format!(r#"{{"key":"row_security","scope":"source","value":"{role}"}},"#)
        });
        declared.push(
            own.replace(r#""name":"rows""#, &format!(r#""name":"{name}""#))
                .replace(RELATION.1, relation)
                .replace(r#""premises":["#, &format!(r#""premises":[{premise}"#)),
        );
    }
    let contract = format!(r#"{start}"sources":[{}],"target"{end}"#, declared.join(","));
    std::fs::write(dir.join("contract.json"), contract).expect("contract");
    std::fs::write(dir.join("main.pietto"), source + query).expect("main");
    setup();
    prepare_live_template(&artifact_in(&dir), None, None, &supported()).expect("a template")
}

/// Open an owner, read at most `$batches` batches and close it: the rows read, or the raise, and
/// the outcome and the premise that failed.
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
        let (_, _, connected, outcome, _) = attempt_facts(&owner);
        (
            result.map_err(|e| raised(&e)),
            outcome,
            owner.failed_premise().cloned(),
            connected,
            CompiledOwner::row_security(&owner),
        )
    }};
}

/// What the scripted catalog proves of [`RELATION`], and what its rows hold.
#[derive(Clone, Copy, Default)]
struct Held {
    not_null: bool,
    unique: bool,
    nulls: i64,
    duplicates: i64,
    /// An inheritance child, and whether a constraint of its own keeps its `id` from NULL.
    child: Option<bool>,
    stale: Option<Stale>,
}

/// What the catalog says when [`RELATION`] has one inheritance child, a table like it.
fn child_catalog() -> Vec<Answer> {
    let of = |oid: &str| Some(vec![Some(oid.to_owned())]);
    let (relation, children) = (sql_of("relation"), sql_of("children"));
    let mut answers: Vec<Answer> = (catalog().into_iter())
        .filter(|(_, params, _)| *params == of("50000"))
        .map(|(sql, _, mut rows)| {
            if relation == Some(sql.as_str()) {
                rows.rows[0][0] = big(50002);
                rows.rows[0][2] = text("child");
            }
            (sql, of("50002"), rows)
        })
        .collect();
    let child = vec![vec![big(50002), Cell::Int(1), Cell::Bool(false)]];
    let children = children.expect("a catalog kind").to_owned();
    answers.push((children, of("50000"), rows(3, child)));
    answers
}

/// How the catalog differs from the contract: no [`RELATION`], another name for `id`, or `text`;
/// one more column, of an enum, whose type the catalog does not tell; `id` as such an enum, which a
/// function of the user turns into a text; or a view that hands `id` and an enum of a table on, and
/// that may filter by it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stale {
    Relation,
    Column,
    Type,
    MoreColumns,
    /// An enum (`e`) or a domain (`d`) of the user.
    UserType(&'static str),
    View {
        filters: bool,
    },
    /// The relation with this OID in the catalog of [`captured`].
    Captured(i64),
    /// The table `t_twice` of [`captured`], where the policy for the owner of the view that reads it
    /// again has no subquery, but perhaps one in its WITH CHECK.
    Checked(bool),
    /// The view `plain` of [`captured`], for which `pg_depend` names a function of the user.
    Depends,
    /// The table `f.a` of [`captured`] with row security, read itself or by the view `root`, whose
    /// one policy, `p`, holds the filter or the first output of the view `policy`.
    Secured {
        root: &'static str,
        active: bool,
        policy: &'static str,
        permissive: bool,
    },
    /// The inheritance child of [`RELATION`] with row security of its own.
    SecuredChild,
    /// Another `current_user` (2) or `session_user` (3) than the user that the route connects as.
    User(usize),
}

/// `answers` as the catalog of `stale` gives them.
fn stale_answers(answers: &mut Vec<Answer>, stale: Stale) {
    match stale {
        Stale::View { filters } => return view_answers(answers, filters),
        Stale::Captured(oid) => return captured_answers(answers, oid),
        Stale::Checked(asks) => {
            captured_answers(answers, captured_oid("t_twice"));
            for (sql, _, rows) in answers {
                if sql_of("policies") == Some(sql.as_str()) && rows.rows[0][0] == text("q") {
                    rows.rows[0][1] = text(&captured_expression("who"));
                    rows.rows[0][3] = Cell::Bool(asks);
                }
            }
            return;
        }
        Stale::Depends => {
            let plain = captured_oid("plain");
            captured_answers(answers, plain);
            let oid = Some(vec![Some(plain.to_string())]);
            for (sql, arguments, rows) in answers {
                if sql_of("depends") == Some(sql.as_str()) && *arguments == oid {
                    let own = (captured().answers.iter())
                        .find(|(kind, _, rows)| {
                            kind == "function_name" && rows[0][0] == text("f.twice(integer)")
                        })
                        .expect("a function of the user");
                    let own = own.1[0].parse().expect("an OID");
                    rows.rows.push(vec![text("pg_proc"), big(own)]);
                }
            }
            return;
        }
        Stale::Secured {
            root,
            active,
            policy,
            permissive,
        } => return secured_answers(answers, root, active, policy, permissive),
        Stale::User(at) => {
            for (sql, _, rows) in answers {
                if sql == CONTEXT_SQL {
                    rows.rows[0][at] = text("other");
                }
            }
            return;
        }
        _ => {}
    }
    let changed = |sql: &str, arguments: &Option<Vec<Option<String>>>, kind: &str, first: &str| {
        sql_of(kind) == Some(sql)
            && (arguments.as_ref()).is_some_and(|a| a[0].as_deref() == Some(first))
    };
    for (sql, arguments, rows) in answers {
        let (types, names) = (
            changed(sql, arguments, "column_types", "50000"),
            changed(sql, arguments, "attributes", "50000"),
        );
        match stale {
            Stale::SecuredChild if changed(sql, arguments, "relation", "50002") => {
                rows.rows[0][6] = Cell::Bool(true);
            }
            Stale::Relation => {
                let source = arguments.as_ref().is_some_and(|a| {
                    a.last()
                        .is_some_and(|name| name.as_deref() == Some(RELATION.1))
                });
                if sql_of("resolve") == Some(sql.as_str()) && source {
                    rows.rows.clear();
                }
            }
            Stale::Column if types => rows.rows[0][0] = text("renamed"),
            Stale::Column if names => rows.rows[0][1] = text("renamed"),
            Stale::Type if types => rows.rows[0][1] = big(25),
            Stale::Type if names => (rows.rows[0][2], rows.rows[0][3]) = (big(25), big(100)),
            Stale::MoreColumns if types => {
                (rows.rows).push(mood_column());
            }
            Stale::MoreColumns if names => {
                let row = [
                    big(2),
                    text("mood"),
                    big(60000),
                    big(0),
                    text("v"),
                    text("("),
                ];
                rows.rows.push(row.to_vec());
            }
            Stale::UserType(kind) if types => {
                rows.rows[0].splice(1.., mood_column().split_off(1));
                if kind != "e" {
                    rows.rows[0][4] = Cell::Null;
                }
            }
            Stale::UserType(_) if names => rows.rows[0][2] = big(60000),
            Stale::UserType(kind) if changed(sql, arguments, "type", "25") => {
                (*arguments, rows.rows[0]) = user_type(kind, &rows.rows[0]);
                rows.rows[0][10] = Cell::Bool(kind == "e");
            }
            _ => {}
        }
    }
}

/// PostgreSQL 18's rewrite tree of `select id, mood from app.more`, where `filters` with
/// `where mood`, which stands for any filter that reads it.
fn view_tree(filters: bool) -> String {
    let var = |number: i64, oid: i64| {
        format!(
            "{{VAR :varno 1 :varattno {number} :vartype {oid} :vartypmod -1 :varcollid 0 :varnullingrels (b) \
             :varlevelsup 0 :varreturningtype 0 :varnosyn 1 :varattnosyn {number} :location -1}}"
        )
    };
    let output = |number: i64, oid: i64, name: &str| {
        format!(
            "{{TARGETENTRY :expr {} :resno {number} :resname {name} :ressortgroupref 0 :resorigtbl 50002 \
             :resorigcol {number} :resjunk false}}",
            var(number, oid)
        )
    };
    let quals = if filters {
        var(2, 60000)
    } else {
        "<>".to_owned()
    };
    format!(
        "({{QUERY :commandType 1 :querySource 0 :canSetTag true :utilityStmt <> :resultRelation 0 :hasAggs false \
         :hasWindowFuncs false :hasTargetSRFs false :hasSubLinks false :hasDistinctOn false :hasRecursive false \
         :hasModifyingCTE false :hasForUpdate false :hasRowSecurity false :hasGroupRTE false :isReturn false \
         :cteList <> :rtable ({{RANGETBLENTRY :alias <> :eref {{ALIAS :aliasname more :colnames (\"id\" \"mood\")}} \
         :rtekind 0 :relid 50002 :inh true :relkind r :rellockmode 1 :perminfoindex 1 :tablesample <> :lateral false \
         :inFromCl true :securityQuals <>}}) :rteperminfos ({{RTEPERMISSIONINFO :relid 50002 :inh true \
         :requiredPerms 2 :checkAsUser 0 :selectedCols (b 8 9) :insertedCols (b) :updatedCols (b)}}) :jointree \
         {{FROMEXPR :fromlist ({{RANGETBLREF :rtindex 1}}) :quals {quals}}} :mergeActionList <> \
         :mergeTargetRelation 0 :mergeJoinCondition <> :targetList ({} {}) :override 0 :onConflict <> \
         :returningOldAlias <> :returningNewAlias <> :returningList <> :groupClause <> :groupDistinct false \
         :groupingSets <> :havingQual <> :windowClause <> :distinctClause <> :sortClause <> :limitOffset <> \
         :limitCount <> :limitOption 0 :rowMarks <> :setOperations <> :constraintDeps <> :withCheckOptions <> \
         :stmt_location -1 :stmt_len -1}})",
        output(1, 20, "id"),
        output(2, 60000, "mood"),
    )
}

/// The column `mood` of the enum 60000, as `column_types` tells it.
fn mood_column() -> Vec<Cell> {
    let labels = r#"["app", "mood", ["sad", "ok"]]"#;
    vec![
        text("mood"),
        big(60000),
        big(-1),
        text("app.mood"),
        text(labels),
    ]
}

/// The arguments and the row of the type read of the user's type 60000, an enum (`e`) or a domain
/// (`d`), from the row of another type.
fn user_type(kind: &str, row: &[Cell]) -> (Option<Vec<Option<String>>>, Vec<Cell>) {
    let own = [big(60000), text("app"), text("mood"), text(kind)];
    let row = own.into_iter().chain(row[4..].iter().cloned()).collect();
    (Some(vec![Some("60000".to_owned())]), row)
}

/// `answers` with [`RELATION`] as the view of [`view_tree`] and its table beside it.
fn view_answers(answers: &mut Vec<Answer>, filters: bool) {
    let of = |oid: &str| Some(vec![Some(oid.to_owned())]);
    let is = |sql: &str, kind: &str| sql_of(kind) == Some(sql);
    let mood = || {
        vec![
            big(2),
            text("mood"),
            big(60000),
            big(0),
            text(""),
            Cell::Null,
        ]
    };
    let mut table = Vec::new();
    for (sql, arguments, rows) in answers.iter_mut() {
        if filters && is(sql, "type") && *arguments == of("25") {
            (*arguments, rows.rows[0]) = user_type("e", &rows.rows[0]);
        }
        if *arguments != of("50000") {
            continue;
        }
        if is(sql, "attributes") {
            rows.rows.push(mood());
        }
        let mut own = rows.clone();
        if is(sql, "relation") {
            (own.rows[0][0], own.rows[0][2]) = (big(50002), text("more"));
            rows.rows[0][3] = text("v");
            (rows.rows[0][9], rows.rows[0][10], rows.rows[0][11]) =
                (big(0), Cell::Null, Cell::Null);
        }
        if is(sql, "column_types") {
            (rows.rows).push(mood_column());
        }
        table.push((sql.clone(), of("50002"), own));
        if is(sql, "rewrite") {
            rows.rows.push(vec![
                big(9),
                text("_RETURN"),
                text("1"),
                Cell::Bool(true),
                text("<>"),
                text(&view_tree(filters)),
            ]);
        }
    }
    answers.extend(table);
    let depends = sql_of("depends").expect("a catalog kind").to_owned();
    let none = Rows::new(&[("c0", TEXT), ("c1", INT8)], vec![]);
    answers.push((depends, of("50000"), none));
}

/// What the catalog of PostgreSQL 18.7 answers of the views, the materialized views and the
/// generated columns of `vectors/postgres_views.json.zst`, each with what a route says of it.
struct Captured {
    release: String,
    /// Its name, its OID, the verdict and the function or the operator that the refusal names.
    views: Vec<(String, i64, String, String)>,
    /// The tables with row security and the views over them: the name, the OID, the label of the
    /// refusal, or nothing, and what its text says. The policies are those of a role that is no
    /// superuser, under the OID of the session's role.
    tables: Vec<(String, i64, String, String)>,
    /// The kind of a catalog read, its arguments and its rows.
    answers: Vec<(String, Vec<String>, Vec<Vec<Cell>>)>,
}

fn captured() -> &'static Captured {
    use pyvalue::PyStr;
    use pyvalue::json::{Key, Value};
    static CAPTURED: OnceLock<Captured> = OnceLock::new();
    let list = |value: &Value| match value {
        Value::Array(items) => items.clone(),
        other => panic!("not a list: {other:?}"),
    };
    let string = |value: &Value| match value {
        Value::Str(text) => text.as_str().expect("UTF-8").to_owned(),
        Value::Int(number) => number.decimal_unlimited(),
        other => panic!("not a text: {other:?}"),
    };
    let cell = |value: &Value| match value {
        Value::Null => Cell::Null,
        Value::Bool(held) => Cell::Bool(*held),
        Value::Int(number) => big(number.decimal_unlimited().parse().expect("an i64")),
        other => text(&string(other)),
    };
    CAPTURED.get_or_init(|| {
        let document = PyStr::from(crate::vectors::stored("postgres_views.json.zst"));
        let document = pyvalue::json_read::loads(&document, &mut Default::default());
        let Ok(Value::Object(members)) = document else {
            panic!("an object")
        };
        let member = |name: &str| {
            let found = members
                .iter()
                .find(|(key, _)| *key == Key::Str(PyStr::from(name)));
            found.expect("a member").1.clone()
        };
        let view = |view: &Value| {
            let view: Vec<String> = list(view).iter().map(string).collect();
            let oid = view[1].parse().expect("an OID");
            (view[0].clone(), oid, view[2].clone(), view[3].clone())
        };
        let answer = |answer: &Value| {
            let [kind, arguments, rows] = &list(answer)[..] else {
                panic!("a read")
            };
            let row = |row: &Value| list(row).iter().map(cell).collect();
            (
                string(kind),
                list(arguments).iter().map(string).collect(),
                list(rows).iter().map(row).collect(),
            )
        };
        Captured {
            release: string(&member("release")),
            views: list(&member("views")).iter().map(view).collect(),
            tables: list(&member("tables")).iter().map(view).collect(),
            answers: list(&member("answers")).iter().map(answer).collect(),
        }
    })
}

/// `answers` with the relation `oid` of [`captured`] as [`RELATION`].
fn captured_answers(answers: &mut Vec<Answer>, oid: i64) {
    let sql = |kind: &str| sql_of(kind).expect("a catalog kind").to_owned();
    let answer = |kind: &str, arguments: Vec<Option<String>>, values: Vec<Vec<Cell>>| {
        let types = CATALOG_TYPES.iter().find(|(known, _)| *known == kind);
        let mut found = rows(1, values);
        found.cols = (types.expect("a catalog kind").1.iter().enumerate())
            .map(|(i, oid)| (format!("c{i}"), *oid))
            .collect();
        (sql(kind), Some(arguments), found)
    };
    let names = [RELATION.0, RELATION.1].map(|name| Some(name.to_owned()));
    let mut found = vec![answer("resolve", names.to_vec(), vec![vec![big(oid)]])];
    for (kind, arguments, values) in &captured().answers {
        let mut values = values.clone();
        if kind == "relation" && values[0][1] == text("f") {
            values[0][1] = text(RELATION.0);
            if values[0][0] == big(oid) {
                values[0][2] = text(RELATION.1);
            } else if let Cell::Text(name) = &values[0][2] {
                let names = [RELATION.0, name].map(|name| Some(name.to_owned()));
                let oid = values[0][0].clone();
                found.push(answer("resolve", names.to_vec(), vec![vec![oid]]));
            }
        }
        if kind == "policies" {
            // The archive is older than this column: as of policies with USING alone.
            values
                .iter_mut()
                .for_each(|row| row.push(Cell::Bool(false)));
        }
        let arguments = arguments.iter().cloned().map(Some).collect();
        found.push(answer(kind, arguments, values));
    }
    // The locks of what LOCK TABLE does not reach: a materialized view, and what a policy reads.
    let hold = format!("SELECT FROM \"{}\".\"{}\" LIMIT 0", RELATION.0, RELATION.1);
    found.push((hold, None, Rows::new(&[], vec![])));
    let kept = rows(1, vec![vec![Cell::Bool(false)]]);
    found.push((RELOADED_SQL.to_owned(), None, kept));
    answers.splice(0..0, found);
}

/// The OID of the relation `name` of [`captured`], a view without its `v_`.
fn captured_oid(name: &str) -> i64 {
    let view = format!("v_{name}");
    let named = |(kind, _, rows): &&(String, _, Vec<Vec<Cell>>)| {
        kind == "relation" && (rows[0][2] == text(name) || rows[0][2] == text(&view))
    };
    match captured().answers.iter().find(named) {
        Some((_, _, rows)) => match rows[0][0] {
            Cell::Int(oid) => oid,
            ref other => panic!("not an OID: {other:?}"),
        },
        None => panic!("no relation {name}"),
    }
}

/// The name of the captured function `oid`.
fn captured_function(oid: i64) -> String {
    let row = |(kind, arguments, _): &&(String, Vec<String>, _)| {
        kind == "function" && arguments[0] == oid.to_string()
    };
    let (_, _, rows) = captured().answers.iter().find(row).expect("a function");
    let Cell::Text(name) = &rows[0][2] else {
        panic!("no name")
    };
    name.clone()
}

/// The filter of the captured view `view`, or its first output: a real tree of PostgreSQL 18 over
/// the columns of `f.a`, as a policy of that table would hold it.
fn captured_expression(view: &str) -> String {
    let oid = captured_oid(view).to_string();
    let rule =
        |(kind, arguments, _): &&(String, Vec<String>, _)| kind == "rewrite" && arguments[0] == oid;
    let (_, _, rows) = captured().answers.iter().find(rule).expect("a view");
    let Cell::Text(tree) = &rows[0][5] else {
        panic!("no tree")
    };
    let start = (tree.find(":quals {").map(|at| at + 7))
        .or_else(|| tree.find(":expr {FUNCEXPR").map(|at| at + 6))
        .expect("an expression");
    let mut open = 0;
    let end = tree[start..].find(|c| {
        open += i32::from(c == '{') - i32::from(c == '}');
        open == 0
    });
    tree[start..=start + end.expect("a node")].to_owned()
}

/// `answers` as [`Stale::Secured`] says.
fn secured_answers(
    answers: &mut Vec<Answer>,
    root: &str,
    active: bool,
    policy: &str,
    permissive: bool,
) {
    captured_answers(answers, captured_oid(root));
    let table = captured_oid("a");
    for (sql, _, rows) in answers.iter_mut() {
        if sql_of("relation") == Some(sql.as_str()) && rows.rows[0][0] == big(table) {
            rows.rows[0][6] = Cell::Bool(true);
        }
    }
    let both = Some(vec![Some(table.to_string()), Some("10".to_owned())]);
    let answer = |kind: &str, columns: &[(&str, u32)], row: Vec<Cell>| {
        let sql = sql_of(kind).expect("a catalog kind").to_owned();
        (sql, both.clone(), Rows::new(columns, vec![row]))
    };
    let policy = vec![
        text("p"),
        text(&captured_expression(policy)),
        Cell::Bool(permissive),
        Cell::Bool(false),
    ];
    answers.insert(
        0,
        answer("row_security", &[("c0", BOOL)], vec![Cell::Bool(active)]),
    );
    let columns = [("c0", TEXT), ("c1", TEXT), ("c2", BOOL), ("c3", BOOL)];
    answers.insert(0, answer("policies", &columns, policy));
}

type Read = Result<usize, (String, String)>;

/// One attempt of [`keyed_template`] on `route`, as `execute()` prepares it, against a healthy
/// session: the rows read or the raise, the premise that failed, and every statement the server
/// saw.
fn keyed_attempt(
    route: &str,
    verify: Verify,
    held: Held,
) -> (Read, Option<FailedPremise>, Vec<String>) {
    let found = vec![vec![big(1)]; usize::from(held.duplicates > 0)];
    let (read, _, premise, sql, _) =
        keyed_attempt_under(route, verify, held, found, limits(), usize::MAX);
    (read, premise, sql)
}

/// The healthy session of [`keyed_template`] on `route`, whose key scan finds the rows `found`;
/// `script` answers first.
fn keyed_server(
    route: &str,
    held: Held,
    found: Vec<Vec<Cell>>,
    script: impl Fn(&mut Session, &str) -> Option<Reply> + Send + Sync + 'static,
) -> Server {
    keyed_server_of(&keyed_template(), route, held, found, script)
}

fn keyed_server_of(
    template: &ExecutionTemplate,
    route: &str,
    held: Held,
    found: Vec<Vec<Cell>>,
    script: impl Fn(&mut Session, &str) -> Option<Reply> + Send + Sync + 'static,
) -> Server {
    let artifact = template.artifact.clone();
    let adbc = route == "postgres_adbc";
    Server::start(
        move |port| {
            let mut w = if adbc {
                world(&artifact, port)
            } else {
                rows_world(&artifact, port)
            };
            if held.child.is_some() {
                w.answers.splice(0..0, child_catalog());
            }
            // Empty children and rewrite replies must describe the same columns as
            // the populated replies for an inheritance parent or a view.
            for (sql, _, rows) in &mut w.answers {
                let kind = (CATALOG_TYPES.iter()).find(|(k, _)| sql_of(k) == Some(sql.as_str()));
                if let Some((_, types)) = kind {
                    rows.cols = (types.iter().enumerate())
                        .map(|(i, t)| (format!("c{i}"), *t))
                        .collect();
                }
            }
            if let Some(stale) = held.stale {
                stale_answers(&mut w.answers, stale);
            }
            let sql = String::from_utf8(artifact.fields().rendered().sql.clone()).expect("UTF-8");
            let counts = vec![vec![big(1), big(1)], vec![big(2), big(1)]];
            let named = |held: bool| {
                let columns = vec![vec![text("id")]; usize::from(held)];
                Rows::new(&[("c0", TEXT)], columns)
            };
            let indexes = vec![vec![big(9), text("id")]; usize::from(held.unique)];
            w.answers.splice(
                0..0,
                [
                    (
                        NOT_NULL_SQL.to_owned(),
                        Some(vec![Some("50002".to_owned())]),
                        named(held.child == Some(true)),
                    ),
                    (NOT_NULL_SQL.to_owned(), None, named(held.not_null)),
                    (
                        UNIQUE_INDEXES_SQL.to_owned(),
                        None,
                        Rows::new(&[("c0", INT8), ("c1", TEXT)], indexes),
                    ),
                    (
                        NULL_COUNT.to_owned(),
                        None,
                        rows(1, vec![vec![big(held.nulls)]]),
                    ),
                    (KEY_SCAN.to_owned(), None, rows(1, found.clone())),
                    (
                        KEY_COUNT.to_owned(),
                        None,
                        rows(1, vec![vec![big(held.duplicates)]]),
                    ),
                    (sql, None, Rows::new(&[("i", INT8), ("n", INT8)], counts)),
                ],
            );
            w
        },
        move |session: &mut Session, sql: &str, _: &[Option<String>]| script(session, sql),
    )
}

/// [`keyed_attempt`] under `limits`, whose key scan finds the rows `found`, closed after at most
/// `batches` batches, with its outcome.
fn keyed_attempt_under(
    route: &str,
    verify: Verify,
    held: Held,
    found: Vec<Vec<Cell>>,
    limits: Arc<ExecutionLimits>,
    batches: usize,
) -> KeyedAttempt {
    keyed_attempt_of(
        &keyed_template(),
        route,
        verify,
        held,
        found,
        limits,
        batches,
    )
}

/// The rows or the error, the outcome, the premise that failed, what the server saw, and whose rows
/// the attempt read.
type KeyedAttempt = (
    Read,
    ExecutionOutcome,
    Option<FailedPremise>,
    Vec<String>,
    Vec<RowSecurity>,
);

fn keyed_attempt_of(
    template: &Arc<ExecutionTemplate>,
    route: &str,
    verify: Verify,
    held: Held,
    found: Vec<Vec<Cell>>,
    limits: Arc<ExecutionLimits>,
    batches: usize,
) -> KeyedAttempt {
    let adbc = route == "postgres_adbc";
    // pietto-drivers deallocates its prepared statements after a ROLLBACK, as psycopg does.
    let server = keyed_server_of(template, route, held, found, |_, sql| {
        (sql == "DEALLOCATE ALL").then(|| Reply::Command(sql.to_owned()))
    });
    let a = access(server.port);
    let schemas = vec![RELATION.0.to_owned(), "pg_catalog".to_owned()];
    let supported = supported();
    let (read, outcome, premise, _, secured) = if adbc {
        read_batches!(
            prepare_postgres_adbc_attempt(
                template, a, schemas, verify, limits, "stable", None, None, &supported
            ),
            batches
        )
    } else {
        read_batches!(
            prepare_attempt(
                template, a, route, schemas, verify, limits, "stable", None, None, &supported
            ),
            batches
        )
    };
    (read, outcome, premise, server.sql(), secured)
}

/// Under `trust` an attempt sends no premise statement, whatever the data holds. Under the other
/// modes the catalog's reads, and under `data` the tests of what they leave, each after
/// `bound`, are the last step of opening: after every qualifying read and before the statement,
/// beside the statements that `trust` sends. A premise that fails ends the attempt as it opens:
/// then the server sees no statement, only the owner's context read and its rollback.
fn premise_statement_order(route: &str, bound: &[&str]) {
    let statement = String::from_utf8(keyed_template().artifact.fields().rendered().sql.clone())
        .expect("UTF-8");
    let broken = Held {
        nulls: 2,
        duplicates: 3,
        ..Held::default()
    };
    let (read, premise, trust_sql) = keyed_attempt(route, Verify::Trust, broken);
    assert_eq!((read, premise), (Ok(2), None), "{trust_sql:#?}");
    let premises = [
        NOT_NULL_SQL,
        UNIQUE_INDEXES_SQL,
        NULL_COUNT,
        KEY_SCAN,
        KEY_COUNT,
    ];
    let sends = |sql: &[String]| sql.iter().any(|s| premises.contains(&s.as_str()));
    assert!(!sends(&trust_sql), "{trust_sql:#?}");

    let proven = Held {
        not_null: true,
        unique: true,
        ..Held::default()
    };
    let not_null = Held {
        not_null: true,
        ..Held::default()
    };
    let nulls = Held {
        nulls: 2,
        ..Held::default()
    };
    let duplicates = Held {
        duplicates: 3,
        ..Held::default()
    };
    let field = |count| Some((PremiseSubject::Field("id".to_owned()), count));
    let key = |count| Some((PremiseSubject::Key(vec!["id".to_owned()]), count));
    // (mode, what the relation holds, the label and premise that fail, the data statements)
    type Case<'a> = (
        Verify,
        Held,
        Option<&'a str>,
        Option<(PremiseSubject, Option<i64>)>,
        &'a [&'a str],
    );
    let cases: [Case; 9] = [
        (Verify::Catalog, proven, None, None, &[]),
        (Verify::Data, proven, None, None, &[]),
        (
            Verify::Catalog,
            Held::default(),
            Some("NULL_UNPROVEN"),
            field(None),
            &[],
        ),
        (
            Verify::Catalog,
            not_null,
            Some("KEY_UNPROVEN"),
            key(None),
            &[],
        ),
        (
            Verify::Data,
            Held::default(),
            None,
            None,
            &[NULL_COUNT, KEY_SCAN],
        ),
        (Verify::Data, not_null, None, None, &[KEY_SCAN]),
        (
            Verify::Data,
            nulls,
            Some("NULL_FOUND"),
            field(Some(2)),
            &[NULL_COUNT],
        ),
        (
            Verify::Data,
            duplicates,
            Some("UNIQUE"),
            key(Some(3)),
            &[NULL_COUNT, KEY_SCAN, KEY_COUNT],
        ),
        (
            Verify::Data,
            broken,
            Some("NULL_FOUND"),
            field(Some(2)),
            &[NULL_COUNT],
        ),
    ];
    for (verify, held, label, failed, data) in cases {
        let (read, premise, sql) = keyed_attempt(route, verify, held);
        let expected = label.map_or(Ok(2), |l| Err(exec(&format!("POSTGRES_SOURCE_{l}"))));
        assert_eq!(read, expected, "{verify:?} {sql:#?}");
        let expected = failed.map(|(subject, count)| FailedPremise {
            count,
            ..FailedPremise::new(RELATION.0, RELATION.1, subject)
        });
        assert_eq!(premise, expected, "{verify:?}");
        let mut block = vec![NOT_NULL_SQL, UNIQUE_INDEXES_SQL];
        for test in data {
            block.extend(bound);
            block.push(test);
        }
        let first = (sql.iter().position(|s| s == NOT_NULL_SQL)).expect("a catalog read");
        let last = first + block.len();
        assert_eq!(sql[first..last], block, "{verify:?} {sql:#?}");
        assert_eq!(sql[..first], trust_sql[..first], "{verify:?}");
        let after = &sql[last..];
        assert!(!sends(after), "{verify:?} {sql:#?}");
        if label.is_none() {
            assert_eq!(after, &trust_sql[first..], "{verify:?}");
            assert!(after.contains(&statement), "{verify:?}");
        } else {
            assert!(after.iter().any(|s| s == "ROLLBACK"), "{after:#?}");
            let ends = [CONTEXT_SQL, "ROLLBACK", "DEALLOCATE ALL"];
            assert!(
                after.iter().all(|s| ends.contains(&s.as_str())),
                "{verify:?} {after:#?}"
            );
        }
    }
}

/// The unique index of a table covers no row of its inheritance child, and its constraint may miss
/// there too: the table's own index and constraint prove no key, and a field only with the child's.
#[cfg(unix)] // the route needs the null character device
#[test]
fn a_table_with_an_inheritance_child_proves_no_key_and_a_field_only_with_the_child() {
    if crate::forge::rerun_clean() {
        return;
    }
    let attempt = |verify, child| {
        let held = Held {
            not_null: true,
            unique: true,
            child,
            ..Held::default()
        };
        let (read, premise, sql) = keyed_attempt("postgres_rows", verify, held);
        assert!(sql.iter().any(|s| s == NOT_NULL_SQL), "{sql:#?}");
        (read, premise.map(|p| p.subject))
    };
    let refused = |label: &str, subject| {
        let label = format!("POSTGRES_SOURCE_{label}_UNPROVEN");
        (Err(exec(&label)), Some(subject))
    };
    assert_eq!(attempt(Verify::Catalog, None), (Ok(2), None));
    assert_eq!(
        attempt(Verify::Catalog, Some(true)),
        refused("KEY", PremiseSubject::Key(vec!["id".to_owned()]))
    );
    assert_eq!(
        attempt(Verify::Catalog, Some(false)),
        refused("NULL", PremiseSubject::Field("id".to_owned()))
    );
    // The data of the table and its child has neither a NULL nor two equal keys.
    assert_eq!(attempt(Verify::Data, Some(false)), (Ok(2), None));
}

/// A source that the catalog no longer has as the contract states it ends the attempt as it opens,
/// in every mode, and the server never sees the statement; a trusted column's type is not tested.
fn stale_sources_end_the_attempt(route: &str) {
    let statement = String::from_utf8(keyed_template().artifact.fields().rendered().sql.clone())
        .expect("UTF-8");
    let id = || PremiseSubject::Field("id".to_owned());
    for (stale, subject, label) in [
        (
            Stale::Relation,
            PremiseSubject::Relation,
            "RELATION_MISSING",
        ),
        (Stale::Column, id(), "COLUMN_MISSING"),
        (Stale::Type, id(), "COLUMN_TYPE"),
    ] {
        for verify in [Verify::Catalog, Verify::Data, Verify::Trust] {
            let held = Held {
                not_null: true,
                unique: true,
                stale: Some(stale),
                ..Held::default()
            };
            let (read, premise, sql) = keyed_attempt(route, verify, held);
            if (stale, verify) == (Stale::Type, Verify::Trust) {
                assert_eq!((read, premise), (Ok(2), None), "{sql:#?}");
                continue;
            }
            let refused = exec(&format!("POSTGRES_SOURCE_{label}"));
            assert_eq!(read, Err(refused), "{stale:?} {verify:?}");
            let mut expected = FailedPremise::new(RELATION.0, RELATION.1, subject.clone());
            expected.types = (premise.as_ref()).and_then(|found| found.types.clone());
            assert_eq!(
                expected.types.is_some(),
                label == "COLUMN_TYPE",
                "{premise:?}"
            );
            assert_eq!(premise, Some(expected), "{stale:?} {verify:?}");
            assert!(!sql.contains(&statement), "{sql:#?}");
            assert!(sql.iter().any(|s| s == "ROLLBACK"), "{sql:#?}");
        }
    }
}

/// A column that nobody reads stops no attempt, whatever its type, its collation or its virtual
/// expression, and no catalog read asks for them; the same type of a column that is read does.
fn a_column_is_checked_where_it_is_read(route: &str) {
    for verify in [Verify::Catalog, Verify::Data, Verify::Trust] {
        let held = |stale| Held {
            not_null: true,
            unique: true,
            stale: Some(stale),
            ..Held::default()
        };
        let (read, premise, sql) = keyed_attempt(route, verify, held(Stale::MoreColumns));
        assert_eq!((read, premise), (Ok(2), None), "{sql:#?}");
        // A contract can state the enum, but not where a function of the user makes its text.
        for (kind, why) in [
            (
                "e",
                "has the enum type app.mood, which an extension brings, or for which you made an \
                 implicit cast, a cast to text or json by a function, or a default operator class: \
                 drop that cast or class, or leave the column out of the query",
            ),
            (
                "d",
                "has the type app.mood, which this query reads and no contract storage describes: \
                 leave the column out of the query",
            ),
        ] {
            let (read, premise, _) = keyed_attempt(route, verify, held(Stale::UserType(kind)));
            let (label, stated) = match verify {
                Verify::Trust => ("TYPE_NOT_QUALIFIED", None),
                _ => ("COLUMN_TYPE", Some("pg_int8".to_owned())),
            };
            assert_eq!(read, Err(exec(&format!("POSTGRES_SOURCE_{label}"))));
            let subject = PremiseSubject::Field("id".to_owned());
            let mut expected = FailedPremise::new(RELATION.0, RELATION.1, subject);
            expected.types = Some(("app.mood".to_owned(), stated));
            if kind == "d" || verify == Verify::Trust {
                expected.view = Some(Box::new(RefusedView {
                    function: None,
                    explanation: Some(format!("column id of {}.{} {why}", RELATION.0, RELATION.1)),
                }));
            }
            assert_eq!(premise, Some(expected), "{verify:?} {kind}");
        }
    }
    let of_view = |filters| {
        let held = Held {
            stale: Some(Stale::View { filters }),
            ..Held::default()
        };
        keyed_attempt(route, Verify::Trust, held)
    };
    // The view hands the column on to nobody; no catalog read asks for its type.
    let (read, premise, sql) = of_view(false);
    assert_eq!((read, premise), (Ok(2), None), "{sql:#?}");
    // It filters by the column, an enum, which only compares.
    let (read, premise, sql) = of_view(true);
    assert_eq!((read, premise), (Ok(2), None), "{sql:#?}");
}

/// Each view of [`captured`] as the source of a statement: the functions, the operators, the types
/// and the forms of its own text decide, wherever they stand in it.
fn a_view_is_judged_by_what_it_calls(route: &str) {
    let captured = captured();
    // Another server writes other trees: a new pin asks for a new capture.
    let pinned = include_str!("../../pietto-observe/src/release.rs");
    let release = captured.release.split(' ').next().unwrap_or_default();
    assert!(pinned.contains(&format!("\"{release}\"")));
    let once = "query result:\n    from rows\n    group by:\n        rows.id\n    select:\n        i = rows.id\n        n = sum(rows.id)\n";
    let own = "query one:\n    from rows\n    select id\nquery result:\n    from one\n    let r2 = one\n    inner join r2 on one.id == r2.id\n    group by:\n        one.id\n    select:\n        i = one.id\n        n = sum(one.id)\n";
    let name = |of: &str| format!("postgres_views_{of}_{route}");
    let once = keyed_template_of(&name("once"), once);
    let own = keyed_template_of(&name("own"), own);
    let twice = keyed_template();
    let attempt = |template: &Arc<ExecutionTemplate>, oid| {
        let held = Held {
            stale: Some(Stale::Captured(oid)),
            ..Held::default()
        };
        let found = Vec::new();
        let (read, _, premise, ..) = keyed_attempt_of(
            template,
            route,
            Verify::Trust,
            held,
            found,
            limits(),
            usize::MAX,
        );
        (read, premise)
    };
    let judge = |(view, oid, verdict, function): &(String, i64, String, String)| {
        let label = match verdict.as_str() {
            "ok" => {
                assert_eq!(attempt(&twice, *oid), (Ok(2), None), "{view}");
                return;
            }
            "many" => {
                for template in [&once, &own] {
                    assert_eq!(attempt(template, *oid), (Ok(2), None), "{view}");
                }
                let (read, premise) = attempt(&twice, *oid);
                assert_eq!(read, Err(exec("POSTGRES_SOURCE_VIEW_READ_TWICE")), "{view}");
                let said = premise.and_then(|premise| premise.view?.explanation);
                assert!(said.is_some_and(|said| said.contains(" twice, and ")));
                return;
            }
            // One read of the view, and a scan for each place that names the output.
            "output" => {
                let (read, premise) = attempt(&once, *oid);
                assert_eq!(read, Err(exec("POSTGRES_SOURCE_VIEW_READ_TWICE")), "{view}");
                let said = premise.and_then(|premise| premise.view?.explanation);
                let said = said.unwrap_or_default();
                assert!(said.starts_with("PostgreSQL may run a subquery of "));
                return;
            }
            "call" => "CALLABLE_NOT_QUALIFIED",
            "expr" => "NODE_NOT_QUALIFIED",
            "empty" => "VIEW_NOT_POPULATED",
            "source_collation_not_admitted" => "COLLATION_NOT_QUALIFIED",
            other => panic!("{view}: {other}"),
        };
        let (read, premise) = attempt(&once, *oid);
        assert_eq!(
            read,
            Err(exec(&format!("POSTGRES_SOURCE_{label}"))),
            "{view}"
        );
        let premise = premise.expect("the place of the refusal");
        let place = (premise.namespace.as_str(), premise.name.as_str());
        assert_eq!(place, RELATION, "{view}");
        if !function.is_empty() {
            let called = premise.view.as_ref().and_then(|v| v.function.as_ref());
            assert_eq!(called, Some(function), "{view}");
        }
        let said = premise.view.and_then(|v| v.explanation).unwrap_or_default();
        assert!(
            said.is_empty() == (label == "COLLATION_NOT_QUALIFIED"),
            "{view}: {said}"
        );
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    // Half of the processors: the tests beside this one measure time.
    let threads = std::thread::available_parallelism().map_or(1, |all| all.get().div_ceil(2));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(view) = captured.views.get(next.fetch_add(1, Ordering::SeqCst)) {
                    judge(view);
                }
            });
        }
    });
    let seen: std::collections::BTreeSet<&str> = (captured.views.iter())
        .map(|(_, _, verdict, _)| verdict.as_str())
        .collect();
    let kinds = ["call", "empty", "expr", "many", "ok", "output"];
    assert!(kinds.iter().all(|kind| seen.contains(kind)), "{seen:?}");
}

#[cfg(unix)] // the route needs the null character device
#[test]
fn a_postgres_rows_attempt_judges_a_view_by_what_it_calls() {
    if crate::forge::rerun_clean() {
        return;
    }
    a_view_is_judged_by_what_it_calls("postgres_rows");
}

#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn a_postgres_adbc_attempt_judges_a_view_by_what_it_calls() {
    if crate::forge::rerun_clean() {
        return;
    }
    a_view_is_judged_by_what_it_calls("postgres_adbc");
}

/// What an open attempt on `route` knows of another read of a view of [`captured`], and that a rule
/// of `check()` and the scan of `verify="data"` ask for it.
macro_rules! read_again {
    ($prepare:expr) => {{
        let mut owner = $prepare.expect("an owner");
        let opened = owner.open().map_err(|error| raised(&error));
        let reads = (owner.qualification()).map(|qualification| qualification.reads[0].clone());
        let relation = format!("\"{}\".\"{}\"", RELATION.0, RELATION.1);
        let rule =
            format!("SELECT 1 FROM {relation} AS \"a\" INNER JOIN {relation} AS \"b\" ON TRUE");
        let ruled = opened.is_ok().then(|| {
            owner.begin_checks().expect("a savepoint");
            owner.check_rows(&rule, 1).err().map(|error| raised(&error))
        });
        owner.close();
        (opened, reads, ruled.flatten())
    }};
}

fn a_view_says_what_another_read_answers(route: &str) {
    let once = "query result:\n    from rows\n    group by:\n        rows.id\n    select:\n        i = rows.id\n        n = sum(rows.id)\n";
    let once = keyed_template_of(&format!("postgres_views_again_{route}"), once);
    let attempt = |template: &Arc<ExecutionTemplate>, stale, verify| {
        let held = Held {
            stale: Some(stale),
            ..Held::default()
        };
        let server = keyed_server_of(template, route, held, Vec::new(), |_, sql| {
            (sql.starts_with("SAVEPOINT ") || sql == "DEALLOCATE ALL")
                .then(|| Reply::Command(sql.to_owned()))
        });
        let (a, limits, supported) = (access(server.port), limits(), supported());
        let schemas = vec![RELATION.0.to_owned(), "pg_catalog".to_owned()];
        if route == "postgres_adbc" {
            read_again!(prepare_postgres_adbc_attempt(
                template, a, schemas, verify, limits, "stable", None, None, &supported
            ))
        } else {
            read_again!(prepare_attempt(
                template, a, route, schemas, verify, limits, "stable", None, None, &supported
            ))
        }
    };
    let twice = Some(exec("POSTGRES_SOURCE_VIEW_READ_TWICE"));
    // The view, the relation that holds what may choose, and the function of another transaction.
    for (view, held, later) in [
        ("plain", None, None),
        ("now", None, Some("now")),
        ("date_trunc", None, Some("date_trunc")),
        ("cast_clock", None, Some("timestamptz_in")),
        ("current_date", None, Some("the time of the transaction")),
        ("limit", Some("limit"), None),
        ("below", Some("limit"), None),
        ("out_where", Some("out_where"), None),
        // A condition's EXISTS becomes a join, and beside an OR it has two plans.
        ("and_exists", Some("and_exists"), None),
        ("not_exists", Some("not_exists"), None),
        ("or_exists", Some("or_exists"), None),
        ("or_exists_view", Some("limit"), None),
        ("joined_limit", Some("joined_limit"), None),
        ("any_array", None, None),
        // The rows of an EXISTS are counted, and ties in the order of the values are equal.
        ("exists_limit", None, None),
        ("agg_self", None, None),
        ("agg_distinct", None, None),
    ] {
        let stale = Stale::Captured(captured_oid(view));
        let (opened, reads, ruled) = attempt(&once, stale, Verify::Trust);
        assert_eq!(opened, Ok(()), "{view}");
        let reads = reads.expect("qualified");
        let relations: Vec<_> = (reads.unsteady.iter())
            .map(|choice| {
                let copied = choice.copied || choice.twice;
                (choice.relation, copied, choice.split, choice.shared)
            })
            .collect();
        // One read computes it once, but for a subquery of an expression and beside a JOIN.
        let shared = !["limit", "below"].contains(&view);
        let held: Vec<_> = (held.iter())
            .map(|of| {
                (
                    captured_oid(of),
                    false,
                    view.starts_with("or_exists"),
                    shared,
                )
            })
            .collect();
        assert_eq!(relations, held, "{view}");
        assert_eq!(ruled == twice, !held.is_empty(), "{view}: {ruled:?}");
        let called = reads.later.map(|(_, of)| match of {
            Named::Function(oid) => captured_function(oid),
            Named::Word(word) => word,
            other => panic!("{view}: {other:?}"),
        });
        assert_eq!(called.as_deref(), later, "{view}");
    }
    // The query relies on the key, and the scan that tests it is a read before the statement's.
    let one = keyed_template_of(
        &format!("postgres_views_data_{route}"),
        "query one:\n    from rows\n    select id\nquery result:\n    from one\n    let r2 = one\n    inner join r2 on one.id == r2.id\n    group by:\n        one.id\n    select:\n        i = one.id\n        n = sum(one.id)\n",
    );
    let stale = |view| Stale::Captured(captured_oid(view));
    let (opened, ..) = attempt(&one, stale("limit"), Verify::Data);
    assert_eq!(opened.err(), twice);
    assert_eq!(attempt(&one, stale("limit"), Verify::Trust).0, Ok(()));
    assert_eq!(attempt(&one, stale("plain"), Verify::Data).0, Ok(()));
    // A function of the user that PostgreSQL recorded for the view, and no node of its query names.
    let (opened, ..) = attempt(&once, Stale::Depends, Verify::Trust);
    let refused = exec("POSTGRES_SOURCE_CALLABLE_NOT_QUALIFIED");
    assert_eq!(opened, Err(refused));
}

#[cfg(unix)] // the route needs the null character device
#[test]
fn a_postgres_rows_attempt_knows_what_another_read_answers() {
    if crate::forge::rerun_clean() {
        return;
    }
    a_view_says_what_another_read_answers("postgres_rows");
}

#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn a_postgres_adbc_attempt_knows_what_another_read_answers() {
    if crate::forge::rerun_clean() {
        return;
    }
    a_view_says_what_another_read_answers("postgres_adbc");
}

/// A table with row security is read as the role that the contract names and no other; the policies
/// that hold for the role are judged as a view is, and the owner says whose rows it saw.
fn a_secured_table_is_read_as_its_role(route: &str) {
    let query = "query result:\n    from rows\n    group by:\n        rows.id\n    select:\n        i = rows.id\n        n = sum(rows.id)\n";
    let template = |role: Option<&str>| {
        let name = format!("postgres_secured_{}_{route}", role.unwrap_or("none"));
        keyed_template_as(&name, query, role)
    };
    let (none, reader, other) = (
        template(None),
        template(Some("reader")),
        template(Some("app_owner")),
    );
    let attempt_under = |template: &Arc<ExecutionTemplate>, root, active, policy, permissive| {
        let held = Held {
            stale: Some(Stale::Secured {
                root,
                active,
                policy,
                permissive,
            }),
            ..Held::default()
        };
        let (verify, batches) = (Verify::Trust, usize::MAX);
        keyed_attempt_of(template, route, verify, held, vec![], limits(), batches)
    };
    let attempt =
        |template, root, active, policy| attempt_under(template, root, active, policy, true);
    let saw = |relation: &str, policies_of: Option<&str>, active| RowSecurity {
        relation: ("public".to_owned(), relation.to_owned()),
        role: "reader".to_owned(),
        policies_of: policies_of.map(str::to_owned),
        active,
    };
    let refused = |(read, _, premise, ..): KeyedAttempt| {
        let view = premise.expect("the source").view.expect("a sentence");
        let (_, label) = read.expect_err("a refusal");
        let label = label.trim_start_matches("POSTGRES_SOURCE_").to_owned();
        (label, view.function, view.explanation.unwrap_or_default())
    };
    let add =
        r#"add {"key":"row_security","scope":"source","value":"ROLE"} to the source's "premises""#;
    let (label, _, said) = refused(attempt(&none, "a", true, "who"));
    assert!(label == "RLS_NOT_QUALIFIED" && said.contains(add), "{said}");
    // Through a view too, and for a role that no policy binds.
    let (label, _, said) = refused(attempt(&none, "plain", false, "who"));
    assert!(label == "RLS_NOT_QUALIFIED" && said.starts_with("public.a has row security"));
    let (label, _, said) = refused(attempt(&other, "a", true, "who"));
    assert_eq!(label, "RLS_ROLE");
    assert!(
        said.contains("app_owner reads") && said.contains("role is reader"),
        "{said}"
    );
    for policy in ["who", "exists", "inrow", "any", "all"] {
        let (read, _, _, sql, secured) = attempt(&reader, "a", true, policy);
        assert_eq!(read, Ok(2), "{policy}");
        assert_eq!(secured, [saw(RELATION.1, Some("postgres"), true)]);
        // LOCK TABLE locks no table that a policy reads; a SELECT of no row does.
        let hold = format!("SELECT FROM \"{}\".\"{}\" LIMIT 0", RELATION.0, RELATION.1);
        assert_eq!(
            sql.iter().any(|s| s.contains(&hold)),
            policy != "who",
            "{sql:#?}"
        );
    }
    let (label, called, said) = refused(attempt(&reader, "a", true, "ownfn"));
    assert_eq!(
        (label.as_str(), called.as_deref()),
        ("POLICY_CALL_NOT_QUALIFIED", Some("f.twice(integer)"))
    );
    assert!(
        said.starts_with("policy p of public.") && said.contains("current_user"),
        "{said}"
    );
    // The policy of a role that reads past it is not judged.
    let (read, .., secured) = attempt(&reader, "a", false, "ownfn");
    assert_eq!(read, Ok(2));
    assert_eq!(secured, [saw(RELATION.1, Some("postgres"), false)]);
    // PostgreSQL shows a role no row where no permissive policy holds for it.
    let (label, _, said) = refused(attempt_under(&reader, "a", true, "who", false));
    assert_eq!(label, "RLS_NO_POLICY");
    assert!(said.contains("shows this role no row at all"), "{said}");
    let (read, ..) = attempt_under(&reader, "a", false, "who", false);
    assert_eq!(read, Ok(2));
    // A view that tests the role itself is named beside its table.
    let (read, .., secured) = attempt(&reader, "who", true, "who");
    assert_eq!(read, Ok(2));
    let table = saw("a", Some("postgres"), true);
    assert_eq!(secured, [table, saw(RELATION.1, None, true)]);
    let under = |stale| {
        let held = Held {
            stale: Some(stale),
            ..Held::default()
        };
        let (verify, batches) = (Verify::Trust, usize::MAX);
        keyed_attempt_of(&reader, route, verify, held, vec![], limits(), batches)
    };
    let twice = query.replace(
        "from rows\n",
        "from rows\n    let r2 = rows\n    inner join r2 on rows.id == r2.id\n",
    );
    let twice = keyed_template_as(
        &format!("postgres_secured_twice_{route}"),
        &twice,
        Some("reader"),
    );
    // Two sources, of which each needs the premise, whichever comes first.
    let beside = |more: &str, roles: [Option<&str>; 2], stale| {
        let query = query.replace(
            "from rows\n",
            "from rows\n    inner join more on rows.id == more.id\n",
        );
        let sources = [("rows", RELATION.1, roles[0]), ("more", more, roles[1])];
        let name = format!("postgres_secured_beside_{route}");
        let template = keyed_template_over(&name, &query, &sources);
        let held = Held {
            stale: Some(stale),
            ..Held::default()
        };
        let (verify, batches) = (Verify::Trust, usize::MAX);
        keyed_attempt_of(&template, route, verify, held, vec![], limits(), batches)
    };
    let role = Some("reader");
    let stale = |root| Stale::Secured {
        root,
        active: true,
        policy: "who",
        permissive: true,
    };
    let (read, .., secured) = beside(RELATION.1, [role, role], stale("a"));
    assert_eq!((read, secured.len()), (Ok(2), 1));
    for (root, roles) in [
        ("a", [role, None]),
        ("a", [None, role]),
        ("plain", [role, None]),
    ] {
        let (label, _, said) = refused(beside(RELATION.1, roles, stale(root)));
        assert_eq!(label, "RLS_NOT_QUALIFIED", "{root}: {roles:?}");
        assert!(said.contains(add), "{said}");
    }
    let open = Stale::Captured(captured_oid("a"));
    let (read, .., secured) = beside(RELATION.1, [role, None], open);
    assert_eq!((read, secured), (Ok(2), vec![]));
    // The first source reads the view before a policy of the second one's table asks for it.
    let cycle = Stale::Captured(captured_oid("v_twice"));
    // PostgreSQL counts a subquery in the WITH CHECK of a policy too, whatever the statement does.
    for found in [
        beside("t_twice", [role, role], cycle),
        under(Stale::Checked(true)),
    ] {
        let (label, _, said) = refused(found);
        assert_eq!(label, "CYCLE_OR_DEPTH");
        assert!(
            said.contains(" again, and PostgreSQL ends each query of it"),
            "{said}"
        );
    }
    let (read, .., secured) = under(Stale::Checked(false));
    assert_eq!((read, secured.len()), (Ok(2), 2));
    // The role of the contract is that of both names of the session.
    for at in [2, 3] {
        let (_, label) = under(Stale::User(at)).0.expect_err("another role");
        assert!(label.ends_with("_NATIVE_CONTEXT"), "{at}: {label}");
    }
    // Each policy of the captured tables: what it may hold, and whom it may read.
    for (table, oid, label, said) in &captured().tables {
        let found = under(Stale::Captured(*oid));
        if ["ok", "once"].contains(&label.as_str()) {
            assert_eq!(found.0, Ok(2), "{table}");
            let saw = saw(RELATION.1, Some("postgres"), true);
            assert_eq!(found.4, [saw], "{table}");
            // One read, by one process: each parallel worker would choose for itself.
            let serial = found.3.iter().any(|sql| sql == SERIAL_SQL);
            assert_eq!(serial, label == "once", "{table}");
            let held = Held {
                stale: Some(Stale::Captured(*oid)),
                ..Held::default()
            };
            let (verify, batches) = (Verify::Trust, usize::MAX);
            let found = keyed_attempt_of(&twice, route, verify, held, vec![], limits(), batches);
            if label == "ok" {
                assert_eq!(found.0, Ok(2), "{table}");
                continue;
            }
            let (refused, _, explanation) = refused(found);
            assert_eq!(refused, "VIEW_READ_TWICE", "{table}");
            assert!(explanation.contains(" each time: read "), "{explanation}");
            assert!(explanation.contains(said), "{table}: {explanation}");
            continue;
        }
        let (refused, _, explanation) = refused(found);
        assert!(refused.ends_with(label), "{table}: {refused}");
        assert!(explanation.contains(said), "{table}: {explanation}");
    }
    // The row security of a child does not hold for a query of its parent.
    let held = Held {
        child: Some(true),
        stale: Some(Stale::SecuredChild),
        ..Held::default()
    };
    let (read, .., secured) = keyed_attempt_of(
        &none,
        route,
        Verify::Trust,
        held,
        vec![],
        limits(),
        usize::MAX,
    );
    assert_eq!((read, secured), (Ok(2), vec![]));
}

#[cfg(unix)] // the route needs the null character device
#[test]
fn a_postgres_rows_attempt_reads_a_secured_table_as_its_role() {
    if crate::forge::rerun_clean() {
        return;
    }
    a_secured_table_is_read_as_its_role("postgres_rows");
}

#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn a_postgres_adbc_attempt_reads_a_secured_table_as_its_role() {
    if crate::forge::rerun_clean() {
        return;
    }
    a_secured_table_is_read_as_its_role("postgres_adbc");
}

#[cfg(unix)] // the route needs the null character device
#[test]
fn a_postgres_rows_attempt_checks_a_column_where_it_is_read() {
    if crate::forge::rerun_clean() {
        return;
    }
    a_column_is_checked_where_it_is_read("postgres_rows");
}

#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn a_postgres_adbc_attempt_checks_a_column_where_it_is_read() {
    if crate::forge::rerun_clean() {
        return;
    }
    a_column_is_checked_where_it_is_read("postgres_adbc");
}

#[cfg(unix)] // the route needs the null character device
#[test]
fn stale_sources_end_a_postgres_rows_attempt() {
    if crate::forge::rerun_clean() {
        return;
    }
    stale_sources_end_the_attempt("postgres_rows");
}

#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn stale_sources_end_a_postgres_adbc_attempt() {
    if crate::forge::rerun_clean() {
        return;
    }
    stale_sources_end_the_attempt("postgres_adbc");
}

/// On `postgres_rows` (pietto-drivers' client) the statement timeout of the time left bounds each
/// test of the data as it bounds the statement (the route has no deadline timer).
#[cfg(unix)] // the route needs the null character device
#[test]
fn premises_verify_last_as_a_postgres_rows_attempt_opens() {
    if crate::forge::rerun_clean() {
        return;
    }
    premise_statement_order("postgres_rows", &[STATEMENT_TIMEOUT]);
}

/// On `postgres_adbc` the owner's deadline timer bounds each test.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn premises_verify_last_as_a_postgres_adbc_attempt_opens() {
    if crate::forge::rerun_clean() {
        return;
    }
    premise_statement_order("postgres_adbc", &[]);
}

/// The rules of `check()` in one attempt of `route`, whose request only names their source: each
/// statement follows the tests of what it relies on, once in the attempt, and only the rows of a
/// violated rule have a LIMIT. A rule that breaks a premise, and one whose statement the server
/// refuses, fail alone: the transaction goes back to its savepoint and the next rule runs in it.
/// An error that is no rule's own ends the attempt, whose failure names the rule.
fn rules_run_in_one_transaction(route: &str, bound: &[&str]) {
    let held = Held {
        nulls: 2,
        ..Held::default()
    };
    let broken = |sql: &str| {
        (sql == "SELECT broken")
            .then(|| Reply::Error("22012".to_owned(), "division by zero".to_owned()))
    };
    let attempt = |held: Held, read: &[&str], verify, names: &[&str], own: bool| {
        let server = keyed_server(route, held, Vec::new(), move |session, sql| {
            if session.status == b'E' && !sql.starts_with("ROLLBACK") {
                let ended = "current transaction is aborted";
                return Some(Reply::Error("25P02".to_owned(), ended.to_owned()));
            }
            broken(sql).or_else(|| match sql {
                "DEALLOCATE ALL" => Some(Reply::Command(sql.to_owned())),
                "SELECT none" => Some(Reply::Rows(rows(1, vec![vec![big(0)]]))),
                "SELECT some" => Some(Reply::Rows(rows(1, vec![vec![big(7)]]))),
                "SELECT rows LIMIT 2" => {
                    let found = [(8, 0.5), (9, f64::INFINITY)];
                    let found = found.map(|(n, x)| vec![big(n), Cell::Float(x)]);
                    Some(Reply::Rows(rows(2, found.to_vec())))
                }
                _ => None,
            })
        });
        let statement = |sql: &str, relies: bool| ServerStatement {
            sql: sql.to_owned(),
            columns: [("n", "Int"), ("x", "Float")]
                .map(|(label, tag)| (label.to_owned(), tag.to_owned()))
                .to_vec(),
            relied: (relies.then(|| RelationPremises {
                namespace: RELATION.0.to_owned(),
                name: RELATION.1.to_owned(),
                non_null: vec!["id".to_owned()],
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
            count: statement(
                &format!("SELECT {}", name.trim_end_matches('!')),
                name.ends_with('!'),
            ),
            rows: statement("SELECT rows", false),
        });
        let run = CheckRun::<_, (String, String)>::new(rules.collect(), 2);
        let schemas = vec![RELATION.0.to_owned(), "pg_catalog".to_owned()];
        let (a, limits, supported) = (access(server.port), limits(), supported());
        let mut template = (*keyed_template()).clone();
        let relation = (RELATION.0.to_owned(), RELATION.1.to_owned());
        let read = read.iter().map(|&column| column.to_owned()).collect();
        template.rule_reads = vec![(relation, read)];
        let template = Arc::new(template);
        macro_rules! ran {
            ($owner:expr) => {{
                let mut owner = $owner.expect("an owner");
                let ended = owner.open().and_then(|()| {
                    run_checks(&mut owner, &run, verify, |_, _, _, error| {
                        own.then(|| raised(error))
                    })
                });
                owner.close();
                (ended.map_err(|e| raised(&e)), owner.outcome())
            }};
        }
        let (ended, outcome) = if route == "postgres_adbc" {
            ran!(prepare_postgres_adbc_attempt(
                &template, a, schemas, verify, limits, "stable", None, None, &supported
            ))
        } else {
            ran!(prepare_attempt(
                &template, a, route, schemas, verify, limits, "stable", None, None, &supported
            ))
        };
        (ended, outcome, run, server.sql())
    };
    let own = String::from_utf8(keyed_template().artifact.fields().rendered().sql.clone())
        .expect("UTF-8");
    let shown = |run: &CheckRun<ServerStatement, (String, String)>| {
        (run.counted().into_iter())
            .map(|found| (found.violations, found.samples.len(), found.failure))
            .collect::<Vec<_>>()
    };
    let after = |sql: &[String]| {
        let first = sql
            .iter()
            .position(|s| s == SAVEPOINT)
            .expect("a savepoint");
        assert!(!sql.contains(&own), "{sql:#?}");
        (sql[first..].iter())
            .filter(|s| ![CONTEXT_SQL, "DEALLOCATE ALL"].contains(&s.as_str()))
            .cloned()
            .collect::<Vec<_>>()
    };
    let data = |sql: &[&'static str]| {
        (sql.iter())
            .flat_map(|s| bound.iter().copied().chain([*s]))
            .collect::<Vec<_>>()
    };

    let names = ["none!", "none", "broken", "some", "none!"];
    let (ended, outcome, run, sql) = attempt(held, &["id"], Verify::Data, &names, true);
    assert_eq!(ended, Ok(()), "{sql:#?}");
    assert_eq!(outcome.transaction, "COMMIT_ACK");
    assert_eq!(run.running(), None);
    let null = Some(exec("POSTGRES_SOURCE_NULL_FOUND"));
    let counted = shown(&run);
    assert!(counted[2].2.is_some());
    assert_eq!(
        [&counted[..2], &counted[3..]].concat(),
        [
            (None, 0, null.clone()),
            (Some(0), 0, None),
            (Some(7), 2, None),
            (None, 0, null)
        ]
    );
    let samples = &run.counted()[3].samples;
    assert_eq!(
        samples[0],
        [Native::Int(8.into()), Native::Float(0.5)],
        "{samples:?}"
    );
    let premise = [&[NOT_NULL_SQL][..], &data(&[NULL_COUNT])].concat();
    let expected = [
        &[SAVEPOINT][..],
        &premise,
        &[ROLLBACK_TO_SAVEPOINT],
        &data(&["SELECT none", "SELECT broken"]),
        &[ROLLBACK_TO_SAVEPOINT],
        &data(&["SELECT some", "SELECT rows LIMIT 2"]),
        &[ROLLBACK_TO_SAVEPOINT, "COMMIT"],
    ];
    assert_eq!(after(&sql), expected.concat());

    // Without `alone`'s word the first error ends the attempt, whose aborted transaction does not
    // answer the context read before a ROLLBACK.
    let (ended, outcome, run, sql) = attempt(
        held,
        &["id"],
        Verify::Trust,
        &["none!", "broken", "none"],
        false,
    );
    assert!(ended.is_err(), "{sql:#?}");
    assert_eq!(outcome.transaction, "UNKNOWN");
    assert_eq!(
        run.running(),
        Some(("broken".to_owned(), "check".to_owned()))
    );
    assert_eq!(shown(&run), [(Some(0), 0, None)]);
    let expected = [&[SAVEPOINT][..], &data(&["SELECT none", "SELECT broken"])];
    assert_eq!(after(&sql), expected.concat());

    // The columns that the rules read are compared with the catalog, and no other.
    let stale = Held {
        stale: Some(Stale::Type),
        ..held
    };
    let refused = Err(exec("POSTGRES_SOURCE_COLUMN_TYPE"));
    for (read, expected) in [(&[][..], Ok(())), (&["id"], refused)] {
        let (ended, ..) = attempt(stale, read, Verify::Catalog, &["none"], true);
        assert_eq!(ended, expected, "{read:?}");
    }
}

#[cfg(unix)] // the route needs the null character device
#[test]
fn rules_run_in_one_transaction_of_postgres_rows() {
    if crate::forge::rerun_clean() {
        return;
    }
    rules_run_in_one_transaction("postgres_rows", &[STATEMENT_TIMEOUT]);
}

#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn rules_run_in_one_transaction_of_postgres_adbc() {
    if crate::forge::rerun_clean() {
        return;
    }
    rules_run_in_one_transaction("postgres_adbc", &[]);
}

/// An attempt locks its sources before the first statement that takes its snapshot, so no other
/// session reloads one in the middle of it. A role that the server refuses the lock starts the
/// transaction again, holds the source by a SELECT of no row after the catalog's reads, and the
/// attempt ends where another session reloaded the source in between.
fn sources_are_locked_before_the_snapshot(route: &str) {
    let begin = "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY";
    let hold = format!("SELECT FROM \"{}\".\"{}\" LIMIT 0", RELATION.0, RELATION.1);
    let attempt_over = |refusal: Option<&'static str>, reloaded: bool, view: Option<&str>| {
        let held = Held {
            not_null: true,
            unique: true,
            stale: view.map(|view| {
                let known = captured().views.iter().find(|(name, ..)| name == view);
                Stale::Captured(known.expect("a captured view").1)
            }),
            ..Held::default()
        };
        let empty = hold.clone();
        let server = keyed_server(route, held, Vec::new(), move |_, sql| {
            match (sql, refusal) {
                (LOCK, Some(state)) => Some(Reply::Error(state.to_owned(), "refused".to_owned())),
                (RELOADED_SQL, _) => Some(Reply::Rows(rows(1, vec![vec![Cell::Bool(reloaded)]]))),
                ("DEALLOCATE ALL", _) => Some(Reply::Command(sql.to_owned())),
                _ if sql == empty => Some(Reply::Rows(Rows::new(&[], Vec::new()))),
                _ => None,
            }
        });
        let (template, a, limits) = (keyed_template(), access(server.port), limits());
        let schemas = vec![RELATION.0.to_owned(), "pg_catalog".to_owned()];
        let (verify, supported) = (Verify::Data, supported());
        let (read, outcome, premise, connected, _) = if route == "postgres_adbc" {
            read_batches!(
                prepare_postgres_adbc_attempt(
                    &template, a, schemas, verify, limits, "stable", None, None, &supported
                ),
                usize::MAX
            )
        } else {
            read_batches!(
                prepare_attempt(
                    &template, a, route, schemas, verify, limits, "stable", None, None, &supported
                ),
                usize::MAX
            )
        };
        let sql = server.sql();
        let from = sql.iter().position(|s| s == begin).expect("a BEGIN");
        let state = match outcome.primary {
            Some(ExecutionFailure::ExecutionFailureBase(failed)) => failed.sqlstate.clone(),
            _ => None,
        };
        assert!(connected, "{state:?}");
        (read, premise, sql[from + 1..].to_vec(), state)
    };
    let attempt = |refusal, reloaded| attempt_over(refusal, reloaded, None);
    let sends = |sql: &[String], one: &str| sql.iter().any(|s| s == one);

    let (read, premise, sql, _) = attempt(None, true);
    assert_eq!((read, premise), (Ok(2), None), "{sql:#?}");
    assert_eq!(sql[0], LOCK);
    assert!(
        !sends(&sql, RELOADED_SQL) && !sends(&sql, &hold),
        "{sql:#?}"
    );

    let (read, premise, sql, _) = attempt(Some("42501"), false);
    assert_eq!((read, premise), (Ok(2), None), "{sql:#?}");
    assert_eq!(sql[..3], [LOCK, "ROLLBACK", begin]);
    let place = |one: &str| sql.iter().position(|s| s == one).expect("sent");
    let resolved = place(sql_of("resolve").expect("a statement"));
    assert!(resolved < place(&hold) && place(&hold) < place(RELOADED_SQL));

    let (read, premise, sql, _) = attempt(Some("42501"), true);
    let changed = exec("POSTGRES_SOURCE_RELATION_CHANGED");
    assert_eq!(read, Err(changed), "{sql:#?}");
    let expected = FailedPremise::new(RELATION.0, RELATION.1, PremiseSubject::Relation);
    assert_eq!(premise, Some(expected));

    // LOCK TABLE admits a view and passes over a materialized one below it.
    for (view, passed) in [("over_mv", true), ("mv", true), ("plain", false)] {
        let (read, _, sql, _) = attempt_over(None, false, Some(view));
        assert_eq!(read, Ok(2), "{view}: {sql:#?}");
        let (read, _, sql, _) = attempt_over(None, true, Some(view));
        assert_eq!(sends(&sql, &hold), passed, "{view}: {sql:#?}");
        let changed = exec("POSTGRES_SOURCE_RELATION_CHANGED");
        assert_eq!(read, if passed { Err(changed) } else { Ok(2) }, "{view}");
    }

    // A lock that another session holds until the statement timeout or the server's lock_timeout is
    // no refusal, and the attempt ends as one whose connection was made: the public layer then gives
    // the state's own code, not that of a failed connection.
    for held in ["57014", "55P03"] {
        let (read, premise, sql, state) = attempt(Some(held), false);
        assert!(read.is_err() && premise.is_none(), "{sql:#?}");
        assert_eq!(state.as_deref(), Some(held));
        assert!(!sends(&sql, begin), "{sql:#?}");
    }
}

#[cfg(unix)] // the route needs the null character device
#[test]
fn postgres_rows_locks_its_sources_before_the_snapshot() {
    if crate::forge::rerun_clean() {
        return;
    }
    sources_are_locked_before_the_snapshot("postgres_rows");
}

#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn postgres_adbc_locks_its_sources_before_the_snapshot() {
    if crate::forge::rerun_clean() {
        return;
    }
    sources_are_locked_before_the_snapshot("postgres_adbc");
}

/// A result past its budget is read to its end and dropped, and the session runs the next one.
#[test]
fn a_result_past_its_budget_is_not_held() {
    let server = keyed_server("postgres_rows", Held::default(), Vec::new(), |_, sql| {
        let many = || Reply::Rows(rows(1, vec![vec![text(&"x".repeat(1000))]; 50]));
        (sql == "SELECT many").then(many)
    });
    let to = access(server.port);
    let mut connection = Connection::connect(&ConnectParams {
        host: to.host.clone(),
        port: server.port,
        dbname: to.database.clone(),
        user: to.user.clone(),
        password: to.password.clone(),
        sslmode: SslMode::Disable,
        ca_file: None,
        channel_binding_required: false,
        require_scram: true,
        connect_timeout: 10,
        options: String::new(),
        application_name: "scripted".to_owned(),
    })
    .expect("a session");
    let mut cursor = Cursor::new();
    let error = cursor.execute_within(&mut connection, "SELECT many", 20_000);
    assert_eq!(error.expect_err("too large").class, RESULT_SIZE);
    let ran = cursor.execute_within(&mut connection, "SELECT many", 60_000);
    assert!(ran.is_ok() && cursor.fetchall().expect("the rows").len() == 50);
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
        let (read, _, _, sql, _) = keyed_attempt_under(
            route,
            Verify::Trust,
            Held::default(),
            Vec::new(),
            Arc::new(limits),
            usize::MAX,
        );
        (read, sql)
    };
    let complete = smallest_budget(|max_bytes| attempt(max_bytes).0.is_ok());
    let (rows, sql) = attempt(complete);
    assert_eq!(rows, Ok(2), "{sql:#?}");
    assert!(sql.iter().any(|s| s == "COMMIT"), "{sql:#?}");
    let (refused, refused_sql) = attempt(complete - 1);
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
        let (read, outcome, _, sql, _) = keyed_attempt_under(
            route,
            Verify::Trust,
            Held::default(),
            Vec::new(),
            Arc::new(limits),
            1,
        );
        (read, outcome, sql)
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
/// `REFINEMENT_RESOURCE_LIMIT`: the budget lets every earlier read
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
    let attempt = |found| {
        let (read, _, _, sql, _) = keyed_attempt_under(
            "postgres_rows",
            Verify::Data,
            Held::default(),
            found,
            limits.clone(),
            usize::MAX,
        );
        (read, sql)
    };
    let (read, sql) = attempt(Vec::new());
    assert_eq!(read, Ok(2), "{sql:#?}");
    let long = "x".repeat(usize::try_from(max_bytes).expect("a length") + 1);
    let (refused, sql) = attempt(vec![vec![text(&long)]]);
    assert_eq!(refused, Err(exec("EXECUTION_RESOURCE_LIMIT")), "{sql:#?}");
}

/// A statement of the opening that a busy server answers slowly ends where the attempt's time is
/// up or it is canceled. The first request to the server is lost, as one is that arrives between
/// two statements: the attempt sends it again until it ends.
fn a_slow_opening_ends(route: &str) {
    let template = keyed_template();
    let statement = template.artifact.fields().rendered().sql.clone();
    for (seconds, expected) in [(0.5, "DEADLINE"), (3600.0, "CANCELLED")] {
        let server = keyed_server(route, Held::default(), Vec::new(), |session, sql| {
            (sql_of("relation") == Some(sql) && session.canceled(2)).then(|| {
                let stopped = "canceling statement due to user request";
                Reply::Error("57014".to_owned(), stopped.to_owned())
            })
        });
        let limits = Arc::new(ExecutionLimits {
            seconds,
            ..ExecutionLimits::default()
        });
        let schemas = vec![RELATION.0.to_owned(), "pg_catalog".to_owned()];
        let (a, supported) = (access(server.port), supported());
        let slow = || {
            while !server
                .sql()
                .iter()
                .any(|sql| sql_of("relation") == Some(sql))
            {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        macro_rules! open {
            ($owner:expr) => {{
                let mut owner = $owner.expect("an owner");
                let control = owner.control();
                let result = std::thread::scope(|scope| {
                    if expected == "CANCELLED" {
                        scope.spawn(|| {
                            slow();
                            assert!(control.cancel(false).requested);
                        });
                    }
                    owner.open()
                });
                assert!(result.is_err());
                let terminal = control.lock().terminal;
                (terminal, owner.outcome())
            }};
        }
        let (terminal, outcome) = if route == "postgres_adbc" {
            open!(prepare_postgres_adbc_attempt(
                &template,
                a,
                schemas,
                Verify::Trust,
                limits,
                "stable",
                None,
                None,
                &supported
            ))
        } else {
            open!(prepare_attempt(
                &template,
                a,
                route,
                schemas,
                Verify::Trust,
                limits,
                "stable",
                None,
                None,
                &supported
            ))
        };
        assert_eq!(terminal, Some(expected));
        assert!(outcome.cancel_sent && outcome.rows == 0);
        assert!(!server.sql().iter().any(|sql| sql.as_bytes() == statement));
    }
}

#[cfg(unix)] // the route needs the null character device
#[test]
fn a_slow_opening_of_postgres_rows_ends() {
    if !crate::forge::rerun_clean() {
        a_slow_opening_ends("postgres_rows");
    }
}

#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn a_slow_opening_of_postgres_adbc_ends() {
    a_slow_opening_ends("postgres_adbc");
}

/// A server that takes the connection and says nothing: a cancel ends the attempt, and leaves the
/// connection attempt to its own limit.
#[cfg(unix)] // the route needs the null character device
#[test]
fn a_cancel_ends_an_attempt_that_is_still_connecting() {
    if crate::forge::rerun_clean() {
        return;
    }
    let silent = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = silent.local_addr().expect("address").port();
    let schemas = vec![RELATION.0.to_owned(), "pg_catalog".to_owned()];
    let mut owner = prepare_attempt(
        &keyed_template(),
        access(port),
        "postgres_rows",
        schemas,
        Verify::Trust,
        limits(),
        "stable",
        None,
        None,
        &supported(),
    )
    .expect("an owner");
    let control = owner.control();
    let error = std::thread::scope(|scope| {
        let held = scope.spawn(|| {
            let connection = silent.accept().expect("the attempt connects");
            control.cancel(false);
            connection
        });
        let error = owner.open().expect_err("the attempt ends");
        drop(held.join());
        error
    });
    assert_eq!(raised(&error), exec("EXECUTION_CANCELED"));
    assert_eq!(owner.outcome().transaction, "NOT_STARTED");
}

/// An attempt of `postgres_rows` over [`keyed_template`], with `seconds` for its deadline.
fn rows_attempt(port: u16, seconds: f64) -> PostgresExecution {
    let limits = Arc::new(ExecutionLimits {
        seconds,
        ..ExecutionLimits::default()
    });
    let schemas = vec![RELATION.0.to_owned(), "pg_catalog".to_owned()];
    prepare_attempt(
        &keyed_template(),
        access(port),
        "postgres_rows",
        schemas,
        Verify::Trust,
        limits,
        "stable",
        None,
        None,
        &supported(),
    )
    .expect("an owner")
}

/// A session that `postgres_rows` refuses, for the role that runs it or for a setting, is rolled
/// back before a source is read. One whose transaction is another by then gets no `ROLLBACK`.
#[cfg(unix)] // the route needs the null character device
#[test]
fn a_refused_session_of_postgres_rows_is_rolled_back() {
    if crate::forge::rerun_clean() {
        return;
    }
    for (role, at, other, replaced, reason) in [
        ("other", 2, "other", false, "EXECUTION_CONTEXT"),
        ("reader", 12, "EST", false, "POSTGRES_SOURCE_NATIVE_CONTEXT"),
        ("other", 2, "other", true, "EXECUTION_CONTEXT"),
        ("reader", 12, "EST", true, "POSTGRES_SOURCE_NATIVE_CONTEXT"),
    ] {
        let transaction = AtomicI64::new(42);
        let script = move |_: &mut Session, sql: &str| match sql {
            SESSION_SQL => Some(Reply::Rows(session_rows(role))),
            CONTEXT_SQL => {
                let mut row = context(5432);
                row[at] = text(other);
                let seen = transaction.fetch_add(i64::from(replaced), Ordering::SeqCst);
                row[7] = text(&seen.to_string());
                Some(Reply::Rows(context_rows(row)))
            }
            _ => None,
        };
        let server = keyed_server("postgres_rows", Held::default(), Vec::new(), script);
        let mut owner = rows_attempt(server.port, 20.0);
        assert_eq!(code(owner.open()), exec(reason));
        let outcome = owner.outcome();
        let ended = (
            &*outcome.transaction,
            &*outcome.cleanup,
            outcome.cleanup_failures.len(),
        );
        let mut sent = vec![LOCK, SESSION_SQL, CONTEXT_SQL, CONTEXT_SQL];
        if replaced {
            assert_eq!(ended, ("UNKNOWN", "FAILED", 1), "{reason}");
        } else {
            assert_eq!(ended, ("ROLLBACK_ACK", "CLOSED", 0), "{reason}");
            sent.push("ROLLBACK");
        }
        assert_eq!(after_begin(&server)[1..], sent, "{reason}");
    }
}

/// A way to the server on `port` that falls silent with its switch: it passes nothing on any more,
/// and takes a new connection without an answer.
fn silenced(port: u16) -> (u16, Arc<AtomicBool>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let own = listener.local_addr().expect("address").port();
    let silent = Arc::new(AtomicBool::new(false));
    let switch = silent.clone();
    std::thread::spawn(move || {
        for client in listener.incoming() {
            let client = client.expect("a connection");
            let server = std::net::TcpStream::connect(("127.0.0.1", port)).expect("the server");
            let both = [&client, &server].map(|s| s.try_clone().expect("a socket"));
            let [back, on] = both;
            for (mut from, mut to) in [(client, on), (server, back)] {
                let silent = silent.clone();
                std::thread::spawn(move || {
                    let mut bytes = [0; 4096];
                    while let Ok(n @ 1..) = from.read(&mut bytes) {
                        while silent.load(Ordering::SeqCst) {
                            std::thread::park();
                        }
                        if to.write_all(&bytes[..n]).is_err() {
                            break;
                        }
                    }
                    let _ = to.shutdown(std::net::Shutdown::Both);
                });
            }
        }
    });
    (own, switch)
}

/// A server that answers nothing any more, a cancel neither: the deadline and a cancel end the
/// attempt in its opening, in its statement and in its own end, and its transaction is unknown.
#[cfg(unix)] // the route needs the null character device
#[test]
fn a_silent_server_keeps_no_attempt_of_postgres_rows() {
    if crate::forge::rerun_clean() {
        return;
    }
    let statement = String::from_utf8(keyed_template().artifact.fields().rendered().sql.clone())
        .expect("UTF-8");
    let relation = sql_of("relation").expect("a catalog kind").to_owned();
    let mut cases = Vec::new();
    for (seconds, terminal) in [(1.0, "DEADLINE"), (3600.0, "CANCELLED")] {
        for silent_at in [Some(relation.clone()), Some(statement.clone()), None] {
            let switch = Arc::new(OnceLock::<Arc<AtomicBool>>::new());
            let (own, at) = (switch.clone(), silent_at.clone());
            let server = keyed_server(
                "postgres_rows",
                Held::default(),
                Vec::new(),
                move |_, sql| {
                    if at.as_deref() == Some(sql) {
                        let silent = own.get().expect("the switch");
                        silent.store(true, Ordering::SeqCst);
                    }
                    None
                },
            );
            let (port, silent) = silenced(server.port);
            let _ = switch.set(silent.clone());
            let (done, ended) = std::sync::mpsc::channel();
            let by_caller = terminal == "CANCELLED";
            let closes = silent_at.is_none();
            std::thread::spawn(move || {
                let mut owner = rows_attempt(port, seconds);
                let control = owner.control();
                let canceller = (by_caller && !closes).then(|| {
                    let (silent, control) = (silent.clone(), control.clone());
                    std::thread::spawn(move || {
                        while !silent.load(Ordering::SeqCst) {
                            std::thread::sleep(std::time::Duration::from_millis(5));
                        }
                        control.cancel(false)
                    })
                });
                let mut read = owner.open();
                if closes {
                    silent.store(true, Ordering::SeqCst);
                    if by_caller {
                        assert!(!control.cancel(false).sent);
                    }
                } else if read.is_ok() {
                    read = owner.__next__().map(|_| ());
                }
                owner.close();
                let signal = canceller.map(|c| c.join().expect("the canceller"));
                assert!(signal.is_none_or(|s| s.requested && !s.sent));
                let terminal = control.lock().terminal;
                let _ = done.send((read.is_ok(), terminal, owner.outcome()));
            });
            // The attempt that closes before its deadline ends by itself.
            let terminal = if closes && !by_caller {
                "STOPPED_EARLY"
            } else {
                terminal
            };
            cases.push((closes, terminal, ended));
        }
    }
    for (closes, expected, ended) in cases {
        let (opened, terminal, outcome) = ended
            .recv_timeout(std::time::Duration::from_secs(60))
            .expect("the attempt ends");
        assert_eq!((opened, terminal), (closes, Some(expected)), "{outcome:?}");
        assert_eq!(outcome.transaction, "UNKNOWN", "{outcome:?}");
    }
}

/// A network that fails while a cancel is on its way. Where the attempt's own connection breaks and
/// that of the cancel stays, the call that cancels returns, the attempt ends as one whose end on the
/// server nobody saw, no other cancel follows, and `close()` completes it once the cancel has its
/// end. Where the request gets lost after longer than anybody waits for it, another one follows.
#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn a_cancel_on_a_failing_network_keeps_no_attempt_of_postgres_adbc() {
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::sync::mpsc::channel;
    use std::time::Duration;
    setup();
    let statement = String::from_utf8(keyed_template().artifact.fields().rendered().sql.clone())
        .expect("UTF-8");
    let mut cases = Vec::new();
    for (seconds, terminal, lost) in [
        (3.0, "DEADLINE", false),
        (3600.0, "CANCELLED", false),
        (3.0, "DEADLINE", true),
        (3600.0, "CANCELLED", true),
    ] {
        let runs = Arc::new(AtomicBool::new(false));
        let (own, reached) = (statement.clone(), runs.clone());
        let route = "postgres_adbc";
        let server = keyed_server(route, Held::default(), Vec::new(), move |session, sql| {
            if sql != own {
                return None;
            }
            reached.store(true, Ordering::SeqCst);
            if !lost {
                std::thread::sleep(Duration::from_secs(3600));
            }
            let stopped = "canceling statement due to user request";
            (session.canceled(1)).then(|| Reply::Error("57014".to_owned(), stopped.to_owned()))
        });
        let network = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = network.local_addr().expect("address").port();
        let (release, held) = channel::<()>();
        let (sent, behind) = (runs.clone(), server.port);
        std::thread::spawn(move || {
            let (mut passed, mut first) = (Vec::new(), true);
            for client in network.incoming() {
                let mut client = client.expect("a connection");
                if first && sent.load(Ordering::SeqCst) {
                    // The cancel: it gets lost, or waits for an answer until the test releases it.
                    first = false;
                    let _ = client.read_exact(&mut [0; 16]);
                    if lost {
                        std::thread::sleep(Duration::from_secs(4));
                        continue;
                    }
                    for attempt in &passed {
                        let _ = TcpStream::shutdown(attempt, Shutdown::Both);
                    }
                    let _ = held.recv();
                    continue;
                }
                let server = TcpStream::connect(("127.0.0.1", behind)).expect("the server");
                let [a, b, c, d] = [&client, &server, &server, &client]
                    .map(|stream| stream.try_clone().expect("a socket"));
                for (mut from, mut to) in [(a, b), (c, d)] {
                    std::thread::spawn(move || {
                        let _ = std::io::copy(&mut from, &mut to);
                        let _ = to.shutdown(Shutdown::Write);
                    });
                }
                passed.push(client);
            }
        });
        let (done, ended) = channel();
        std::thread::spawn(move || {
            let limits = Arc::new(ExecutionLimits {
                seconds,
                ..ExecutionLimits::default()
            });
            let schemas = vec![RELATION.0.to_owned(), "pg_catalog".to_owned()];
            let mut owner = prepare_postgres_adbc_attempt(
                &keyed_template(),
                access(port),
                schemas,
                Verify::Trust,
                limits,
                "stable",
                None,
                None,
                &supported(),
            )
            .expect("an owner");
            let control = owner.control();
            let canceller = (terminal == "CANCELLED").then(|| {
                std::thread::spawn(move || {
                    while !runs.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    control.cancel(false)
                })
            });
            let read = owner.open().and_then(|()| owner.__next__());
            assert!(read.is_err());
            let signal = canceller.map(|c| c.join().expect("the canceller"));
            assert!(signal.is_none_or(|s| s.requested && !s.sent));
            let waiting = (owner.closed(), owner.outcome());
            drop(release);
            // Another cancel would be with the server by then.
            std::thread::sleep(Duration::from_millis(500));
            owner.close();
            let ended = owner.control().lock().terminal;
            let _ = done.send((ended, waiting, owner.closed()));
        });
        cases.push((terminal, lost, server, ended));
    }
    for (expected, lost, server, ended) in cases {
        let (terminal, (closed, outcome), later) = ended
            .recv_timeout(Duration::from_secs(60))
            .expect("the attempt ends");
        assert_eq!(terminal, Some(expected), "{outcome:?}");
        assert_eq!((closed, later), (lost, true), "{outcome:?}");
        let canceled = |e: &_| matches!(e, scripted::postgres::Event::Cancel(_));
        let cancels = server.events().into_iter().filter(canceled).count();
        assert_eq!(cancels, usize::from(lost), "{expected} {outcome:?}");
        assert_eq!(outcome.cancel_observed, lost, "{outcome:?}");
        let cleanup = if lost {
            "LOCAL_CLOSED_REMOTE_UNOBSERVED"
        } else {
            "FAILED_REMOTE_UNOBSERVED"
        };
        assert_eq!(
            (outcome.transaction.as_str(), outcome.cleanup.as_str()),
            ("UNKNOWN", cleanup),
            "{outcome:?}"
        );
    }
}

/// A cancel that comes while the attempt ends sends nothing and settles no other end, but the
/// attempt does not wait until its deadline for a server that answers its `COMMIT`, its `ROLLBACK`
/// or the read before them no more. An answer that is only slow still counts.
#[cfg(unix)] // the route needs the null character device
#[test]
fn a_cancel_during_the_end_of_postgres_rows_bounds_it() {
    if crate::forge::rerun_clean() {
        return;
    }
    let mut cases = Vec::new();
    for (at, early, answers) in [
        (CONTEXT_SQL, false, false),
        ("COMMIT", false, false),
        ("ROLLBACK", true, false),
        ("COMMIT", false, true),
        ("ROLLBACK", true, true),
    ] {
        let owned = Arc::new(OnceLock::<Arc<PostgresControl>>::new());
        let (control, (reached, wait)) = (owned.clone(), std::sync::mpsc::channel());
        let server = keyed_server(
            "postgres_rows",
            Held::default(),
            Vec::new(),
            move |_, sql| {
                if sql == at && control.get().expect("the control").lock().finalizing {
                    let _ = reached.send(());
                    let kept = if answers { 300 } else { 3_600_000 };
                    std::thread::sleep(std::time::Duration::from_millis(kept));
                }
                None
            },
        );
        let (done, ended) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut owner = rows_attempt(server.port, 3600.0);
            let control = owner.control();
            let _ = owned.set(control.clone());
            let canceller = std::thread::spawn(move || {
                wait.recv().expect("the attempt ends");
                control.cancel(false)
            });
            owner.open().expect("open");
            while !early && matches!(owner.__next__(), Ok(Some(_))) {}
            owner.close();
            let signal = canceller.join().expect("the canceller");
            let terminal = owner.control().lock().terminal;
            let _ = done.send((signal, terminal, owner.outcome()));
        });
        cases.push((at, early, answers, ended));
    }
    for (at, early, answers, ended) in cases {
        let (signal, terminal, outcome) = ended
            .recv_timeout(std::time::Duration::from_secs(60))
            .unwrap_or_else(|_| panic!("{at}: the attempt ends"));
        let expected = if early { "STOPPED_EARLY" } else { "COMPLETE" };
        assert_eq!(terminal, Some(expected), "{at} {outcome:?}");
        assert!(signal.late && !signal.requested, "{at} {signal:?}");
        assert!(!outcome.cancel_requested && !outcome.cancel_sent);
        let transaction = match (answers, early) {
            (false, _) => "UNKNOWN",
            (true, false) => "COMMIT_ACK",
            (true, true) => "ROLLBACK_ACK",
        };
        assert_eq!(outcome.transaction, transaction, "{at} {outcome:?}");
        assert_eq!(outcome.primary.is_none(), answers, "{at} {outcome:?}");
    }
}

/// A cancel gives the rest of an attempt one limit of time, however often the server answers: the
/// end of an attempt whose server takes 0.45 seconds an answer is given up, one that is a little
/// slow rolls back.
#[cfg(unix)] // the route needs the null character device
#[test]
fn a_cancel_of_postgres_rows_bounds_all_that_is_left() {
    if crate::forge::rerun_clean() {
        return;
    }
    let statement = String::from_utf8(keyed_template().artifact.fields().rendered().sql.clone())
        .expect("UTF-8");
    for (delay, transaction) in [(450, "UNKNOWN"), (50, "ROLLBACK_ACK")] {
        let (reached, wait) = std::sync::mpsc::channel();
        let (own, slow) = (statement.clone(), AtomicBool::new(false));
        let server = keyed_server(
            "postgres_rows",
            Held::default(),
            Vec::new(),
            move |_, sql| {
                if sql == own {
                    slow.store(true, Ordering::SeqCst);
                    let _ = reached.send(());
                }
                if slow.load(Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                }
                (sql == "DEALLOCATE ALL").then(|| Reply::Command(sql.to_owned()))
            },
        );
        let mut owner = rows_attempt(server.port, 3600.0);
        let control = owner.control();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                wait.recv().expect("the statement runs");
                assert!(control.cancel(false).requested);
            });
            assert!(owner.open().and_then(|()| owner.__next__()).is_err());
            owner.close();
        });
        let outcome = owner.outcome();
        assert_eq!(outcome.transaction, transaction, "{delay} ms {outcome:?}");
    }
}

/// An attempt that waits for its caller has no statement to cancel: long after its deadline or a
/// cancel it still has its session, and rolls back when it is closed or read.
#[cfg(unix)] // the route needs the null character device
#[test]
fn an_idle_attempt_of_postgres_rows_rolls_back_after_its_deadline() {
    if crate::forge::rerun_clean() {
        return;
    }
    std::thread::scope(|scope| {
        for (seconds, read) in [(1.0, false), (1.0, true), (3600.0, false), (3600.0, true)] {
            scope.spawn(move || {
                let found = Vec::new();
                let server = keyed_server("postgres_rows", Held::default(), found, |_, sql| {
                    (sql == "DEALLOCATE ALL").then(|| Reply::Command(sql.to_owned()))
                });
                let mut owner = rows_attempt(server.port, seconds);
                owner.open().expect("open");
                if seconds > 1.0 {
                    let signal = owner.control().cancel(false);
                    assert!(signal.requested && !signal.sent);
                }
                // The timer's thread repeats a cancel for three seconds before it ends.
                while !owner.control_joined() {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                if read {
                    owner.__next__().map(|_| ()).expect_err("the attempt ended");
                }
                owner.close();
                let outcome = owner.outcome();
                assert_eq!(outcome.primary.is_some(), read, "{outcome:?}");
                assert_eq!(
                    (outcome.transaction.as_str(), outcome.cleanup.as_str()),
                    ("ROLLBACK_ACK", "CLOSED"),
                    "{outcome:?}"
                );
                assert!(outcome.cancel_requested && !outcome.cancel_sent);
                let canceled = |e: &_| matches!(e, scripted::postgres::Event::Cancel(_));
                assert!(!server.events().iter().any(canceled));
            });
        }
    });
}

/// A query that joins `reads` grouped relations of [`RELATION`].
fn joined_reads(name: &str, reads: usize) -> Arc<ExecutionTemplate> {
    let mut query = String::new();
    for i in 0..reads {
        query += &format!(
            "table g{i}:\n    from rows\n    where id > {i}\n    group by id\n    select:\n        id\n        n = sum(id)\n"
        );
    }
    query += "query result:\n    from g0\n";
    for i in 1..reads {
        query += &format!("    inner join g{i} on g0.id == g{i}.id\n");
    }
    query += "    select:\n        i = g0.id\n        n = g0.n\n";
    keyed_template_of(name, &query)
}

/// An attempt sends as many statements for a query that reads its source in eight relations as for
/// one that reads it in four: what it asks of the server counts the sources, not the ways to them.
fn statements_count_the_sources(route: &str) {
    let sent = |reads: usize| {
        let template = joined_reads(&format!("postgres_scripted_{route}_{reads}"), reads);
        let (read, _, _, sql, _) = keyed_attempt_of(
            &template,
            route,
            Verify::Data,
            Held::default(),
            Vec::new(),
            limits(),
            usize::MAX,
        );
        assert_eq!(read, Ok(2));
        let own = String::from_utf8(template.artifact.fields().rendered().sql.clone());
        let own = own.expect("UTF-8");
        assert_eq!(sql.iter().filter(|sql| **sql == own).count(), 1);
        sql.into_iter()
            .filter(|sql| *sql != own)
            .collect::<Vec<_>>()
    };
    assert_eq!(sent(4), sent(8));
}

#[cfg(unix)] // the route needs the null character device
#[test]
fn statements_of_postgres_rows_count_the_sources() {
    if !crate::forge::rerun_clean() {
        statements_count_the_sources("postgres_rows");
    }
}

/// A batch relies on what the attempt proved before the first one: it reads a few records for each
/// relation of the query, where a check of the whole plan reads thousands.
#[cfg(unix)] // the route needs the null character device
#[test]
fn a_batch_of_postgres_rows_proves_nothing_again() {
    use pietto_project_base::_project::project_compiled_schema::visits;
    if crate::forge::rerun_clean() {
        return;
    }
    let second = |reads: usize| {
        let template = joined_reads(&format!("postgres_scripted_batch_{reads}"), reads);
        let visits = |batches: usize| {
            let before = visits::count();
            let limits = Arc::new(ExecutionLimits {
                batch_rows: 1,
                ..ExecutionLimits::default()
            });
            let (read, ..) = keyed_attempt_of(
                &template,
                "postgres_rows",
                Verify::Data,
                Held::default(),
                Vec::new(),
                limits,
                batches,
            );
            assert_eq!(read, Ok(batches));
            visits::count() - before
        };
        visits(1); // The template keeps its own first check.
        visits(2) - visits(1)
    };
    let (some, more) = (second(4), second(8));
    assert!(more <= 2 * some && more < 64, "{some} -> {more} records");
}

#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn statements_of_postgres_adbc_count_the_sources() {
    statements_count_the_sources("postgres_adbc");
}

/// The column that the check of a result names for a value outside its type.
fn refused_column<T>(read: Result<T, OwnerError>) -> Option<String> {
    match read {
        Ok(_) => None,
        Err(OwnerError::Raised(raised)) => {
            assert_eq!(
                (raised.class, &*raised.message),
                ("ResultError", "VALUE_DOMAIN")
            );
            Some(raised.column.expect("a column"))
        }
        Err(error) => panic!("{error:?}"),
    }
}

/// A date or a time outside the values of its type, such as an infinity, is refused by the check of
/// the result, which names its column; the batches before it arrive. The first and the last day of
/// the domain are values. A result with a list, which is `listed`, has a reader of its own.
fn a_date_outside_its_type_names_its_column(route: &str, listed: bool) {
    let [kids, list, items] = if listed { LIST } else { [""; 3] };
    let query = format!(
        "opened: Date = \"2024-01-01\"\n{kids}query result:\n{list}    from rows\n    select:\n        i = rows.id\n        day = opened\n        moment = instant(\"2024-01-01 00:00:00\", \"UTC\")\n{items}"
    );
    let template = keyed_template_of(&format!("postgres_scripted_dates_{route}_{listed}"), &query);
    let own = String::from_utf8(template.artifact.fields().rendered().sql.clone()).expect("UTF-8");
    let adbc = route == "postgres_adbc";
    // `postgres_adbc` reads the days and the microseconds since 2000-01-01 of a binary COPY.
    let stored = |written: &str, counted: i64| if adbc { big(counted) } else { text(written) };
    let mut good = vec![
        big(1),
        stored("2024-01-01", 8766),
        stored("2024-01-01 00:00:00+00", 757_382_400_000_000),
    ];
    if listed {
        good.extend([big(0), Cell::Null]);
    }
    let columns = described(&template, &[INT8, DATE, TIMESTAMPTZ]);
    let (first, last) = (i32::MIN.into(), i32::MAX.into());
    let past = 252_455_616_000_000_000; // 10000-01-01 in microseconds
    for (at, value, refused) in [
        (1, stored("1000-01-01", -365_242), false),
        (1, stored("9999-12-31", 2_921_939), false),
        (1, stored("0999-12-31", -365_243), true),
        (1, stored("infinity", last), true),
        (1, stored("-infinity", first), true),
        (1, stored("0044-03-15 BC", -746_117), true),
        (1, stored("10000-01-01", 2_921_940), true),
        (2, stored("infinity", i64::MAX), true),
        (2, stored("-infinity", i64::MIN), true),
        (2, stored("10000-01-01 00:00:00+00", past), true),
    ] {
        let case = format!("{route} {} {value:?}", columns[at].0);
        let mut second = good.clone();
        second[at] = value;
        let reply = Rows {
            cols: columns.clone(),
            rows: vec![good.clone(), second],
        };
        let own = own.clone();
        let server = keyed_server_of(
            &template,
            route,
            Held::default(),
            Vec::new(),
            move |_, sql| match sql {
                "DEALLOCATE ALL" => Some(Reply::Command(sql.to_owned())),
                ENCODING => Some(Reply::Rows(rows(1, vec![vec![text("UTF8")]]))),
                CLIENT_CHECK => Some(Reply::Rows(rows(1, vec![vec![text("1s")]]))),
                _ => (sql == own).then(|| Reply::Rows(reply.clone())),
            },
        );
        let a = access(server.port);
        let schemas = vec![RELATION.0.to_owned(), "pg_catalog".to_owned()];
        let (verify, supported) = (Verify::Trust, supported());
        let limits = Arc::new(ExecutionLimits {
            batch_rows: 1,
            ..ExecutionLimits::default()
        });
        macro_rules! second_batch {
            ($owner:expr) => {{
                let mut owner = $owner.expect("an owner");
                owner.__next__().expect("a batch").expect("the first row");
                let read = owner.__next__();
                owner.close();
                (read, owner.outcome().transaction.clone())
            }};
        }
        let (read, transaction) = if adbc {
            second_batch!(prepare_postgres_adbc_attempt(
                &template, a, schemas, verify, limits, "stable", None, None, &supported
            ))
        } else {
            second_batch!(prepare_attempt(
                &template, a, route, schemas, verify, limits, "stable", None, None, &supported
            ))
        };
        assert_eq!(transaction, "ROLLBACK_ACK", "{case}");
        let read = refused_column(read.map(|batch| batch.expect("a batch")));
        assert_eq!(read, refused.then(|| columns[at].0.clone()), "{case}");
    }
}

/// A page of a recoverable save is checked as a batch is, by both routes.
fn a_page_names_the_column_of_a_moment_outside_its_type(route: &str) {
    let from = corpus("G_scan_row_domains/view_rows");
    let file = |name: &str| std::fs::read_to_string(from.join(name)).expect("a file");
    let line = "        moment = instant(\"2024-01-01 00:00:00\", \"UTC\")\n";
    let main = file("main.pietto") + line;
    let artifact = crate::compiled_asof::emitted(&main, &file("contract.json"), "postgres");
    let past = 252_455_616_000_000_000; // 10000-01-01 in microseconds since 2000-01-01
    for (written, counted, refused) in [
        ("9999-12-31 23:59:59.499999+00", past - 500_001, false),
        ("10000-01-01 00:00:00+00", past, true),
        ("infinity", i64::MAX, true),
        ("-infinity", i64::MIN, true),
    ] {
        let adbc = route == "postgres_adbc";
        let moment = if adbc { big(counted) } else { text(written) };
        let columns = [
            ("id", INT8),
            ("moment", TIMESTAMPTZ),
            ("__pietto_r2_k0", INT8),
            ("__pietto_r2_k1", INT8),
        ];
        let page = Rows::new(&columns, vec![vec![big(1), moment, big(0), big(1)]]);
        let script = move |_: &mut Session, sql: &str, _: &[Option<String>]| {
            is_page(sql).then(|| Reply::Rows(page.clone()))
        };
        let read = if adbc {
            let server = Server::start(|port| world(&artifact, port), script);
            refined_owner(&artifact, server.port).__next__()
        } else {
            let server = Server::start(|port| rows_world(&artifact, port), script);
            rows_refined_owner(&artifact, server.port, None).__next__()
        };
        let read = refused_column(read.map(|page| page.expect("a page")));
        assert_eq!(
            read,
            refused.then(|| "moment".to_owned()),
            "{route} {written}"
        );
    }
}

#[cfg(unix)] // the route needs the null character device
#[test]
fn postgres_rows_names_the_column_of_a_date_outside_its_type() {
    if !crate::forge::rerun_clean() {
        a_date_outside_its_type_names_its_column("postgres_rows", false);
        a_date_outside_its_type_names_its_column("postgres_rows", true);
    }
}

#[cfg(unix)] // the route needs the null character device
#[test]
fn a_page_of_postgres_rows_names_the_column_of_a_moment_outside_its_type() {
    if !crate::forge::rerun_clean() {
        a_page_names_the_column_of_a_moment_outside_its_type("postgres_rows");
    }
}

#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn postgres_adbc_names_the_column_of_a_date_outside_its_type() {
    a_date_outside_its_type_names_its_column("postgres_adbc", false);
}

#[test]
#[ignore = "needs PIETTO_ADBC_LIBRARY (adbc-driver-postgresql 1.13.0)"]
fn a_page_of_postgres_adbc_names_the_column_of_a_moment_outside_its_type() {
    a_page_names_the_column_of_a_moment_outside_its_type("postgres_adbc");
}

// ---- results with lists ----

const ENCODING: &str = "SELECT current_setting('server_encoding')";
const CLIENT_CHECK: &str = "SELECT pg_catalog.set_config('client_connection_check_interval',CASE pg_catalog.current_setting('dynamic_shared_memory_type') WHEN 'windows' THEN '0' ELSE '1s' END,true)";

/// The list `items`: a query beside `result`, a clause of it, and a line of its select.
const LIST: [&str; 3] = [
    "query kids:\n    from rows\n    select:\n        parent = rows.id\n        k = rows.id\n",
    "    let items:\n        capture rows\n        from kids\n        where kids.parent == rows.id\n        select k\n        order by k\n",
    "        items = collect items\n",
];

/// Each row of [`bag`]'s source with the list of the rows that `kids` has of it.
fn list_template() -> Arc<ExecutionTemplate> {
    static TEMPLATE: OnceLock<Arc<ExecutionTemplate>> = OnceLock::new();
    let [kids, list, items] = LIST;
    let query = format!(
        "{kids}query result:\n{list}    from rows\n    select:\n        i = rows.id\n{items}"
    );
    (TEMPLATE.get_or_init(|| keyed_template_of("postgres_scripted_lists", &query))).clone()
}

/// The columns that the server describes for `template`: its values have the types `values`, and a
/// list is its count and the array of its numbers.
fn described(template: &ExecutionTemplate, values: &[u32]) -> Vec<(String, u32)> {
    use pietto_results::_project::project_result_output::{Column, prepare_output};
    let output = prepare_output(&template.artifact.held(), None).expect("an output");
    let mut values = values.iter();
    (output.columns.iter())
        .flat_map(|column| match column {
            Column::Output(column) => {
                vec![(column.label.clone(), *values.next().expect("a type"))]
            }
            Column::Nested(column) => vec![
                (column.aliases[0].clone(), INT8),
                (column.aliases[1].clone(), 1016),
            ],
        })
        .collect()
}

/// The answer to [`list_template`]'s statement whose rows are `rows`: `i`, the count of the list
/// and the text of its array.
fn list_rows(rows: Vec<Vec<Cell>>) -> Rows {
    static COLUMNS: OnceLock<Vec<(String, u32)>> = OnceLock::new();
    let cols = COLUMNS.get_or_init(|| described(&list_template(), &[INT8]));
    Rows {
        cols: cols.clone(),
        rows,
    }
}

/// A row whose list holds `items` as `text` writes each.
fn list_row(i: i64, items: usize, item: &str) -> Vec<Cell> {
    let array = if items == 0 {
        Cell::Null
    } else {
        text(&format!("{{{}}}", vec![item; items].join(",")))
    };
    vec![big(i), big(items as i64), array]
}

/// An owner of [`list_template`] under `limits`, whose server answers the statement with `reply`.
fn list_attempt(limits: ExecutionLimits, reply: Reply) -> (PostgresExecution, Server) {
    list_attempt_under(Verify::Trust, limits, reply)
}

fn list_attempt_under(
    verify: Verify,
    limits: ExecutionLimits,
    reply: Reply,
) -> (PostgresExecution, Server) {
    let template = list_template();
    let own = String::from_utf8(template.artifact.fields().rendered().sql.clone()).expect("UTF-8");
    let server = keyed_server_of(
        &template,
        "postgres_rows",
        Held::default(),
        Vec::new(),
        move |_, sql| match sql {
            "DEALLOCATE ALL" => Some(Reply::Command(sql.to_owned())),
            ENCODING => Some(Reply::Rows(rows(1, vec![vec![text("UTF8")]]))),
            CLIENT_CHECK => Some(Reply::Rows(rows(1, vec![vec![text("1s")]]))),
            _ => (sql == own).then(|| reply.clone()),
        },
    );
    let schemas = vec![RELATION.0.to_owned(), "pg_catalog".to_owned()];
    let owner = prepare_attempt(
        &template,
        access(server.port),
        "postgres_rows",
        schemas,
        verify,
        Arc::new(limits),
        "stable",
        None,
        None,
        &supported(),
    );
    (owner.expect("an owner"), server)
}

/// The rows of a batch, each the parent and its list.
type Lists = Vec<(i64, Vec<i64>)>;

fn lists(batch: &pietto_results::_project::project_arrow_interop::ManagedBatch) -> Lists {
    use arrow_array::cast::AsArray;
    use arrow_array::types::Int64Type;
    let batch = batch._batch.as_ref().expect("a batch");
    let lists = batch.column(1).as_list::<i32>();
    (batch.column(0).as_primitive::<Int64Type>().values().iter())
        .zip(lists.iter())
        .map(|(i, list)| {
            let list = list.expect("a list");
            let items = list.as_struct().column(0).as_primitive::<Int64Type>();
            (*i, items.values().to_vec())
        })
        .collect()
}

/// Every batch of an attempt with its bytes, until the end or a refusal.
fn list_batches(owner: &mut PostgresExecution) -> (Vec<(Lists, i64)>, Result<(), OwnerError>) {
    let mut batches = Vec::new();
    loop {
        match owner.__next__() {
            Ok(Some(batch)) => batches.push((lists(&batch), batch.usage.0.max(batch.usage.1))),
            Ok(None) => return (batches, Ok(())),
            Err(error) => return (batches, Err(error)),
        }
    }
}

/// More parents and longer lists than any count allowed before: each row arrives, in order, and a
/// batch ends before the row that would take it past `batch_bytes` or `batch_rows`. Between two
/// batches the attempt asks the server for nothing, and it counts nothing before the statement.
#[cfg(unix)] // the route needs the null character device
#[test]
fn lists_of_any_length_arrive_in_batches_of_bytes() {
    if crate::forge::rerun_clean() {
        return;
    }
    let sizes: Vec<usize> = (0..150).map(|n| [0, 1, 17, 40, 1100][n % 5]).collect();
    let expected: Lists = (sizes.iter().enumerate())
        .map(|(i, n)| ((i % 100) as i64, vec![42; *n]))
        .collect();
    let answer: Vec<_> = (expected.iter())
        .map(|(i, items)| list_row(*i, items.len(), "42"))
        .collect();
    let mut asked = Vec::new();
    for (batch_bytes, batch_rows) in [(1 << 20, 256), (12_000, 256), (12_000, 2)] {
        let limits = ExecutionLimits {
            batch_bytes,
            batch_rows,
            seconds: 60.0,
            ..Default::default()
        };
        let (mut owner, server) = list_attempt(limits, Reply::Rows(list_rows(answer.clone())));
        let (batches, end) = list_batches(&mut owner);
        end.expect("the end");
        assert!(batches.iter().all(|(rows, bytes)| {
            *bytes <= batch_bytes && (1..=batch_rows).contains(&(rows.len() as i64))
        }));
        // A row of 1,100 elements needs more than 8,800 bytes, so one stands in each batch.
        let least = if batch_bytes > 12_000 { 1 } else { 30 };
        assert!(batches.len() >= least, "{}", batches.len());
        let rows: Vec<_> = batches.into_iter().flat_map(|(rows, _)| rows).collect();
        assert_eq!(rows, expected);
        let outcome = owner.outcome();
        assert_eq!(
            (&*outcome.transaction, &*outcome.delivery, &*outcome.cleanup),
            ("COMMIT_ACK", "COMPLETE", "CLOSED")
        );
        let sql = server.sql();
        assert_eq!(sql.iter().filter(|sql| *sql == ENCODING).count(), 1);
        assert!(
            !sql.iter()
                .any(|sql| sql.contains("COUNT(*) FROM (SELECT 1"))
        );
        asked.push(sql.len());
    }
    assert_eq!(asked, [asked[0]; 3]);
}

/// The statement that sends lists has the time that is left and ends for a client that is gone.
/// A scan of the premises before it has at most 10 seconds, as in any attempt.
#[cfg(unix)] // the route needs the null character device
#[test]
fn only_the_statement_that_sends_lists_outlives_the_statement_limit() {
    if crate::forge::rerun_clean() {
        return;
    }
    let limits = ExecutionLimits {
        seconds: 60.0,
        ..Default::default()
    };
    let reply = Reply::Rows(list_rows(vec![list_row(1, 2, "42")]));
    let (mut owner, server) = list_attempt_under(Verify::Data, limits, reply);
    list_batches(&mut owner).1.expect("the end");
    let statements = server.statements();
    let before = |at: usize| (&*statements[at].0, statements[at].1.first().cloned());
    let at = |sql: &str| (statements.iter().position(|(s, _)| s == sql)).expect("the statement");
    let ten = Some(Some("10000".to_owned()));
    assert_eq!(before(at(NULL_COUNT) - 1), (STATEMENT_TIMEOUT, ten));
    let own = String::from_utf8(list_template().artifact.fields().rendered().sql.clone());
    let own = at(&own.expect("UTF-8"));
    assert_eq!(statements[own - 1].0, CLIENT_CHECK);
    let (sql, value) = before(own - 2);
    let left = value.flatten().expect("a value").parse::<i64>();
    assert_eq!(sql, STATEMENT_TIMEOUT);
    assert!((50_000..=60_000).contains(&left.expect("milliseconds")));
}

/// A row past `batch_bytes` is refused, by its own bytes before they are read, or by those of the
/// batch that it would make, and the caller reads both numbers. One of just as many bytes is not.
#[cfg(unix)] // the route needs the null character device
#[test]
fn a_row_past_the_bytes_of_a_batch_is_refused_by_its_size() {
    if crate::forge::rerun_clean() {
        return;
    }
    let refused_with = |size: &str, limit: &str, ways: &str| {
        exec(&format!(
            "COLLECTION_RESOURCE_LIMIT: a row of the result holds {size} bytes, more than \
             batch_bytes ({limit}){ways}"
        ))
    };
    let raise = ": raise batch_bytes in ExecutionLimits, up to 8 MiB, or collect fewer rows";
    let refusal = |size: &str, limit: &str| refused_with(size, limit, raise);
    let limits = |batch_bytes: i64| ExecutionLimits {
        batch_bytes,
        ..Default::default()
    };
    // Two bytes of cells, four of length for each cell, and the texts: 1, 2 and 2,001.
    let long = vec![
        list_row(1, 1, "1"),
        list_row(2, 80, "000000000000000000000042"),
    ];
    for (batch_bytes, refused) in [(2018, false), (2017, true)] {
        let reply = Reply::Rows(list_rows(long.clone()));
        let (mut owner, server) = list_attempt(limits(batch_bytes), reply);
        let (batches, end) = list_batches(&mut owner);
        let rows: usize = batches.iter().map(|(rows, _)| rows.len()).sum();
        let ended = owner.outcome().transaction;
        if refused {
            assert_eq!((rows, code(end)), (1, refusal("2,018", "2,017")));
            assert_eq!(ended, "ROLLBACK_ACK");
            assert!(!server.sql().iter().any(|sql| sql == "COMMIT"));
        } else {
            assert_eq!((rows, end.is_ok(), &*ended), (2, true, "COMMIT_ACK"));
        }
    }
    // The Arrow batch of 100 numbers of two digits is larger than their text: 8 bytes for `i`, two
    // offsets of 4, 800 for the numbers and a bit for each value that can be missing.
    let short = || Reply::Rows(list_rows(vec![list_row(1, 100, "42")]));
    let (batches, end) = list_batches(&mut list_attempt(limits(4096), short()).0);
    end.expect("the end");
    let bytes = batches[0].1;
    assert!(bytes > 800, "{bytes}");
    list_batches(&mut list_attempt(limits(bytes), short()).0)
        .1
        .expect("the end");
    let (batches, end) = list_batches(&mut list_attempt(limits(bytes - 1), short()).0);
    assert!(batches.is_empty());
    assert_eq!(
        code(end),
        refusal(&bytes.to_string(), &(bytes - 1).to_string())
    );
    // The server sends nothing of the row but its length, and the refusal does not wait for it.
    // No value of `batch_bytes` lets a row past 8 MiB through, so its refusal names none.
    let fewer = " and than the 8 MiB that it can be raised to: collect fewer rows, or read the \
                 elements as rows of a query of their own";
    for (batch_bytes, size, held, limit, ways) in [
        (1 << 20, 8_388_608, "8,388,608", "1,048,576", raise),
        (1 << 20, 8_388_609, "8,388,609", "1,048,576", fewer),
        (8 << 20, 1_000_000_000, "1,000,000,000", "8,388,608", fewer),
    ] {
        let reply = Reply::Stalled(list_rows(Vec::new()), size);
        let (mut owner, _server) = list_attempt(limits(batch_bytes), reply);
        let since = std::time::Instant::now();
        let (_, end) = list_batches(&mut owner);
        assert_eq!(code(end), refused_with(held, limit, ways));
        assert!(since.elapsed() < std::time::Duration::from_secs(8));
        assert_eq!(owner.outcome().transaction, "UNKNOWN");
    }
}

/// The elements of an attempt are counted as they arrive, whatever the batches.
#[cfg(unix)] // the route needs the null character device
#[test]
fn the_elements_of_an_attempt_have_a_limit_of_their_own() {
    if crate::forge::rerun_clean() {
        return;
    }
    let whole = |more: usize| {
        let mut rows = vec![list_row(1, 131_000, "7"); 8];
        rows.push(list_row(2, 576 + more, "7"));
        list_attempt(
            ExecutionLimits {
                batch_bytes: 2 << 20,
                ..Default::default()
            },
            Reply::Rows(list_rows(rows)),
        )
    };
    let (batches, end) = list_batches(&mut whole(0).0);
    end.expect("the end");
    assert_eq!(batches.iter().map(|(rows, _)| rows.len()).sum::<usize>(), 9);
    let (mut owner, _server) = whole(1);
    let (_, end) = list_batches(&mut owner);
    assert_eq!(
        code(end),
        exec(
            "COLLECTION_RESOURCE_LIMIT: the lists of the result hold more than 1,048,576 elements: \
             read fewer rows, or read the elements as rows of a query of their own"
        )
    );
    // `max_rows` counts the rows that arrive, not the elements, and those before it arrive.
    for (batch_rows, rows, refused) in [(1, 2, false), (1, 3, true), (256, 3, true)] {
        let limits = ExecutionLimits {
            max_rows: 2,
            batch_rows,
            ..Default::default()
        };
        let reply = Reply::Rows(list_rows(vec![list_row(1, 5, "7"); rows]));
        let (batches, end) = list_batches(&mut list_attempt(limits, reply).0);
        let arrived: usize = batches.iter().map(|(rows, _)| rows.len()).sum();
        assert_eq!((arrived, end.is_err()), (2, refused));
        if refused {
            assert_eq!(code(end), exec("EXECUTION_RESOURCE_LIMIT"));
        }
    }
}

/// The count and the array of a list agree, and each element is a value of its field: anything else
/// is refused with the column's name and without the text that arrived.
#[cfg(unix)] // the route needs the null character device
#[test]
fn a_list_that_is_not_what_it_counts_is_refused() {
    if crate::forge::rerun_clean() {
        return;
    }
    for (count, array, label) in [
        (big(2), text("{41}"), "EXECUTION_CARRIER"),
        (big(1), text("{41,42}"), "EXECUTION_CARRIER"),
        (big(0), text("{}"), "EXECUTION_CARRIER"),
        (big(1), Cell::Null, "EXECUTION_CARRIER"),
        (big(-1), Cell::Null, "EXECUTION_CARRIER"),
        (big(1), text("{{41}}"), "EXECUTION_CARRIER"),
        (big(1), text("{41"), "EXECUTION_CARRIER"),
        (big(1), text("{4l}"), "VALUE_DOMAIN"),
        (Cell::Null, Cell::Null, "NULL"),
        (big(1), text("{NULL}"), "NULL"),
        (big(1), text("{100}"), "VALUE_DOMAIN"),
    ] {
        let case = format!("{count:?} {array:?}");
        let rows = vec![list_row(1, 1, "41"), vec![big(2), count, array]];
        let limits = ExecutionLimits {
            batch_rows: 1,
            ..Default::default()
        };
        let (mut owner, _server) = list_attempt(limits, Reply::Rows(list_rows(rows)));
        let (batches, end) = list_batches(&mut owner);
        assert_eq!(batches.len(), 1, "{case}");
        let Err(OwnerError::Raised(raised)) = end else {
            panic!("{case}: {end:?}")
        };
        assert_eq!(
            (raised.class, &*raised.message, raised.column.as_deref()),
            ("ResultError", label, Some("items")),
            "{case}"
        );
        assert_eq!(owner.outcome().transaction, "ROLLBACK_ACK", "{case}");
    }
}

/// A caller that stops while the server still sends: the statement is canceled, what it sent is
/// dropped, and the transaction rolls back as after any early stop.
#[cfg(unix)] // the route needs the null character device
#[test]
fn an_early_stop_ends_the_statement_that_still_sends_lists() {
    if crate::forge::rerun_clean() {
        return;
    }
    let endless = || Reply::Endless(list_rows(vec![list_row(1, 300, "42"); 40]));
    let (mut owner, server) = list_attempt(ExecutionLimits::default(), endless());
    for _ in 0..2 {
        owner.__next__().expect("a batch").expect("a batch");
    }
    owner.close();
    let outcome = owner.outcome();
    assert_eq!(
        (&*outcome.transaction, &*outcome.delivery, &*outcome.cleanup),
        ("ROLLBACK_ACK", "INCOMPLETE", "CLOSED")
    );
    assert!(outcome.primary.is_none(), "{outcome:?}");
    let sql = server.sql();
    assert!(sql.iter().any(|sql| sql == "ROLLBACK") && !sql.iter().any(|sql| sql == "COMMIT"));
    // The deadline comes while the caller holds a batch: the next read says so.
    let limits = ExecutionLimits {
        seconds: 1.0,
        ..Default::default()
    };
    let (mut owner, server) = list_attempt(limits, endless());
    owner.__next__().expect("a batch").expect("a batch");
    std::thread::sleep(std::time::Duration::from_millis(1200));
    let since = std::time::Instant::now();
    assert!(owner.__next__().is_err());
    assert_eq!(attempt_facts(&owner).4, Some("DEADLINE"));
    assert!(since.elapsed() < std::time::Duration::from_secs(4));
    assert!(!server.sql().iter().any(|sql| sql == "COMMIT"));
}

/// A deadline or a cancel that comes while the caller works with a batch ends the statement and its
/// session at the server too, whose send waits for a client that reads nothing: the attempt is not
/// asked for anything before that.
#[cfg(unix)] // the route needs the null character device
#[test]
fn a_statement_that_sends_lists_ends_while_its_caller_works() {
    if crate::forge::rerun_clean() {
        return;
    }
    let wait = |milliseconds| std::thread::sleep(std::time::Duration::from_millis(milliseconds));
    for (seconds, terminal) in [(1.0, "DEADLINE"), (3600.0, "CANCELLED")] {
        let limits = ExecutionLimits {
            seconds,
            ..Default::default()
        };
        // Several megabytes for each look at the cancel: the kernel finds room for a little more
        // when the socket closes.
        let endless = Reply::Endless(list_rows(vec![list_row(1, 300, "42"); 5000]));
        let (mut owner, server) = list_attempt(limits, endless);
        owner.__next__().expect("a batch").expect("a batch");
        // The server has filled every buffer on the way at once.
        wait(1000);
        if terminal == "CANCELLED" {
            assert!(owner.control().cancel(false).sent);
        }
        let session = server.logins()[0].conn;
        let gone = |e: &_| matches!(e, scripted::postgres::Event::Gone(conn) if *conn == session);
        let ended = (0..300).any(|_| {
            wait(10);
            server.events().iter().any(gone)
        });
        assert!(ended, "{terminal}: the session is still there");
        assert!(owner.__next__().is_err());
        assert_eq!(attempt_facts(&owner).4, Some(terminal));
        let outcome = owner.outcome();
        assert_eq!(outcome.transaction, "UNKNOWN", "{outcome:?}");
        assert!(outcome.cancel_requested && outcome.cancel_sent);
    }
}

/// What the server meets after some of the rows comes behind their batches, as its own error.
#[cfg(unix)] // the route needs the null character device
#[test]
fn an_error_of_the_server_follows_the_lists_before_it() {
    if crate::forge::rerun_clean() {
        return;
    }
    let limits = ExecutionLimits {
        batch_rows: 1,
        ..Default::default()
    };
    for state in ["22012", "54000", "57P01"] {
        let rows = list_rows(vec![list_row(1, 3, "42"); 3]);
        let reply = Reply::Cut(rows, state.to_owned(), "the server's text".to_owned());
        let (mut owner, server) = list_attempt(limits.clone(), reply);
        let (batches, end) = list_batches(&mut owner);
        assert_eq!(batches.len(), 3);
        let Err(OwnerError::Driver(error)) = end else {
            panic!("{end:?}")
        };
        assert_eq!(error.sqlstate.as_deref(), Some(state));
        assert_eq!(owner.outcome().delivery, "FAILED");
        assert!(!server.sql().iter().any(|sql| sql == "COMMIT"));
    }
}

/// The server's encoding is the one thing that the attempt asks for a list.
#[cfg(unix)] // the route needs the null character device
#[test]
fn a_server_without_utf8_sends_no_list() {
    if crate::forge::rerun_clean() {
        return;
    }
    let template = list_template();
    let server = keyed_server_of(
        &template,
        "postgres_rows",
        Held::default(),
        Vec::new(),
        |_, sql| match sql {
            "DEALLOCATE ALL" => Some(Reply::Command(sql.to_owned())),
            ENCODING => Some(Reply::Rows(rows(1, vec![vec![text("LATIN1")]]))),
            _ => None,
        },
    );
    let owner = prepare_attempt(
        &template,
        access(server.port),
        "postgres_rows",
        vec![RELATION.0.to_owned(), "pg_catalog".to_owned()],
        Verify::Trust,
        limits(),
        "stable",
        None,
        None,
        &supported(),
    );
    let mut owner = owner.expect("an owner");
    assert_eq!(code(owner.open()), exec("POSTGRES_SOURCE_ENCODING"));
}

/// Both routes read `invalid_parameter_value` as a zone that the server lacks, whatever language it
/// has, and no other failure.
#[test]
fn both_routes_tell_a_missing_time_zone_by_its_state() {
    setup();
    let failure = |state: Option<&str>| {
        OwnerError::Driver(PgError {
            class: "DataError",
            sqlstate: state.map(str::to_owned),
            message: "Zeitzone »Asia/Thimbu« nicht erkannt".to_owned(),
        })
    };
    let (rows, adbc) = (
        rows_attempt(1, 1.0),
        owner(&bag(), 1, ExecutionLimits::default()),
    );
    for (state, lacks) in [(Some("22023"), true), (Some("22P02"), false), (None, false)] {
        let error = failure(state);
        assert_eq!(
            [rows.lacks_zone(&error), adbc.lacks_zone(&error)],
            [lacks, lacks],
            "{state:?}"
        );
    }
}
