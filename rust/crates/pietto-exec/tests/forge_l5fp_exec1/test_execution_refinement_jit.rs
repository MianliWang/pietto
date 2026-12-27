//! tests/test_execution_refinement_jit.py's Psycopg rows (base tree `c32efdd`): Python reduced a
//! `PostgresExecution` to the state its page path reads and logged a fake cursor; here the owner
//! is real, on route `postgres_rows` (its deployment premise) or the legacy route `""`, and talks
//! to the scripted PostgreSQL server (`tests/scripted`), whose statement log is the cursor's.
//! The world is `postgres_scripted.rs`'s ADBC world (context, catalog, admission) plus the
//! Psycopg session read. The ADBC rows of the file are l5tscripted's (`postgres_scripted.rs`).

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_premise_proof::POSTGRES_COLLATIONS_SQL;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{
    CompiledExecution, ExecutionLimits, PIN_CHECK, PostgresAccess, PostgresDeploymentPremise,
    Verify, prepare_compiled_execution, prepare_execution,
};
use pietto_exec::_project::project_execution_postgres::PostgresExecution;
use pietto_exec::_project::project_execution_postgres_adbc_native::{CONTEXT_SQL, JIT_OFF_SQL};
use pietto_exec::_project::project_execution_source::RetainedSourceRequirement;
use pietto_exec::_project::project_execution_template::{
    ExecutionBinding, bind_values, prepare_live_template,
};
use pietto_exec::_project::project_guard_context::{
    GuardContextFace, GuardContextFaceMethods, GuardOwner,
};
use pietto_exec::_project::project_guard_program::{GuardProgram, prepare_program};
use pietto_exec::_project::project_guard_runtime::{GuardRequest, GuardRun, ObservedGuardRequest};
use pietto_exec::_project::project_postgres_source_assurance::sql_of;
use pietto_exec::_project::project_refinement::{
    RefinedQuery, TieRefinement, prepare_compiled_refinement, prepare_refinement,
};
use pietto_exec::_project::project_refinement_enumeration::{
    RefinedExecutionRequest, prepare_refined_execution, verify_refined_execution,
};
use pietto_exec::py::{
    EmissionArtifactOrCompiledEmissionArtifact as Artifact, PostgresAccessOrMySQLAccess,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;

use crate::forge::{check_raised, raised, supported};
use crate::forge_l5fp_exec1::forge_l5fp_exec1::common::{DIRECT, Options, guarded};
use crate::postgres_scripted::around_the_jit_limit;
use crate::scripted::postgres::{
    Answer, BOOL, Cell, INT4, INT8, Reply, Rows, Server, Session, TEXT, World,
};

/// The source relation of [`bag`]'s project.
const RELATION: (&str, &str) = ("public", "phase66 parent only");
const TIMEOUT: &str = "SELECT pg_catalog.set_config('statement_timeout',$1,true)";
/// The Psycopg owner's session read after its `BEGIN`.
const SESSION_SQL: &str = "SELECT current_user,current_setting('transaction_isolation'),current_setting('transaction_read_only'),current_setting('client_encoding'),current_setting('search_path'),pg_backend_pid()";

/// `project_postgres_source_assurance_verification`'s result column types of the session
/// context and of each catalog query.
const CONTEXT_TYPES: &[u32] = &[
    23, 25, 25, 25, 20, 20, 23, 25, 25, 25, 25, 25, 25, 25, 25, 25, 25, 23, 25,
];
const CATALOG_TYPES: &[(&str, &[u32])] = &[
    ("resolve", &[20]),
    (
        "relation",
        &[20, 25, 25, 25, 25, 20, 16, 16, 25, 20, 25, 20, 16],
    ),
    ("attributes", &[23, 25, 20, 20, 25, 25]),
    ("column_types", &[25, 20, 23, 25, 25]),
    ("children", &[20, 23, 16]),
    ("rewrite", &[20, 25, 25, 16, 25, 25]),
    (
        "function",
        &[20, 25, 25, 25, 25, 25, 25, 20, 25, 16, 25, 16, 25, 20, 16],
    ),
    ("type", &[20, 25, 25, 25, 20, 20, 20, 20, 20, 20, 16]),
    ("operator", &[20, 25, 25, 20, 20, 20, 20, 16]),
    ("collation", &[20, 25, 25, 25, 16, 23, 16]),
    ("role", &[20, 25, 16, 16, 16]),
    ("members", &[20, 20, 20, 16, 16, 16]),
];

type Script = Box<dyn Fn(&mut Session, &str, &[Option<String>]) -> Option<Reply> + Send + Sync>;

/// The corpus bag (`G_scan_row_domains/view_rows`: `from rows select id` over one BIGINT).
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
        Cell::Float(_) => crate::scripted::postgres::FLOAT8,
        Cell::Numeric(_) => crate::scripted::postgres::NUMERIC,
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
        r.cols[at].1 = INT4;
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

/// The healthy Psycopg session for `artifact` on `port`: the session read, context, catalog,
/// admission, controls and two rows.
fn world(artifact: &Artifact, port: u16) -> World {
    let query = String::from_utf8(artifact.fields().rendered().sql.clone()).expect("UTF-8");
    let mut answers = catalog();
    let session = vec![
        text("reader"),
        text("repeatable read"),
        text("on"),
        text("UTF8"),
        text("pg_catalog"),
        big(200),
    ];
    let mut session = rows(6, vec![session]);
    session.cols[5].1 = INT4;
    answers.push((SESSION_SQL.to_owned(), None, session));
    answers.push((CONTEXT_SQL.to_owned(), None, context_rows(context(port))));
    answers.push((TIMEOUT.to_owned(), None, rows(1, vec![vec![text("10s")]])));
    let relation = format!("\"{}\".\"{}\"", RELATION.0, RELATION.1);
    let id_cols = |name: &str| {
        let mut r = rows(1, vec![]);
        r.cols[0] = (name.to_owned(), INT8);
        r
    };
    answers.extend([
        (
            "SELECT current_setting('server_version_num'),current_setting('transaction_isolation'),current_setting('transaction_read_only'),current_setting('client_encoding')".to_owned(),
            None,
            rows(4, vec![["180006", "repeatable read", "on", "UTF8"].map(text).to_vec()]),
        ),
        (
            format!("SELECT provider,version_tag,active,revision FROM \"{}\".\"registry\" LIMIT 2", RELATION.0),
            None,
            rows(4, vec![vec![text("explicit-fixture-provider"), text("v1"), big(1), text("r1")]]),
        ),
        (
            "SELECT pg_catalog.pg_get_viewdef($1::regclass,true)".to_owned(),
            None,
            rows(1, vec![vec![text("explicit fixture view definition")]]),
        ),
        (format!("SELECT \"id\" FROM {relation} LIMIT 0"), None, id_cols("id")),
        (
            format!("SELECT \"id\" FROM {relation} GROUP BY \"id\" HAVING \"id\" IS NULL OR COUNT(*)<>1 LIMIT 1"),
            None,
            id_cols("id"),
        ),
        (
            format!("SELECT \"id\" AS \"__pietto_source_0\" FROM {relation} LIMIT 0"),
            None,
            id_cols("__pietto_source_0"),
        ),
        (
            POSTGRES_COLLATIONS_SQL.replace("$1::oid", "$1::regclass"),
            None,
            rows(2, vec![]),
        ),
        (JIT_OFF_SQL.to_owned(), None, rows(1, vec![vec![text("off")]])),
    ]);
    let mut result = rows(1, vec![vec![big(1)], vec![big(2)]]);
    result.cols[0].0 = "id".to_owned();
    answers.push((query, None, result));
    // The Psycopg route checks each catalog reply's columns and their types (the
    // verification's `expected_types` and `CONTEXT_TYPES`); the ADBC world's are its cells' (one
    // TEXT column for an empty reply).
    for (sql, _, reply) in &mut answers {
        let types = if *sql == CONTEXT_SQL {
            Some(CONTEXT_TYPES)
        } else {
            (CATALOG_TYPES.iter())
                .find(|(kind, _)| sql_of(kind).into_iter().any(|s| s == sql))
                .map(|(_, types)| *types)
        };
        if let Some(types) = types {
            reply.cols = (types.iter().enumerate())
                .map(|(i, oid)| (format!("c{i}"), *oid))
                .collect();
        }
    }
    World {
        password: "not-a-live-secret".to_owned(),
        answers,
    }
}

fn is_page(sql: &str) -> bool {
    sql.starts_with("WITH \"__pietto_r2_source0\"")
}

/// The refinement's pages: the first (one parameter, the row limit `n`) is full, `(i, 0, i)` for
/// `i` in `1..=n`, so a second page follows; that one (the frontier as parameters) is empty.
/// Other statements go to `then`.
fn pages(then: Script) -> Script {
    Box::new(
        move |s: &mut Session, sql: &str, params: &[Option<String>]| {
            if !is_page(sql) {
                return then(s, sql, params);
            }
            let limit = params
                .first()
                .cloned()
                .flatten()
                .and_then(|n| n.parse().ok());
            let ids: Vec<i64> = if params.len() > 1 {
                Vec::new()
            } else {
                (1..=limit.unwrap_or(2)).collect()
            };
            let mut r = rows(
                3,
                ids.iter().map(|i| vec![big(*i), big(0), big(*i)]).collect(),
            );
            r.cols = ["id", "__pietto_r2_k0", "__pietto_r2_k1"]
                .map(|n| (n.to_owned(), INT8))
                .to_vec();
            Some(Reply::Rows(r))
        },
    )
}

/// The bag as the compiled query that route `postgres_rows` admits (it refuses a project
/// artifact): the live template of `artifact` (the project `refinement` own root, if any), bound
/// (no slots).
fn compiled(artifact: &Artifact, refinement: Option<&Arc<RefinedQuery>>) -> Arc<ExecutionBinding> {
    let template =
        prepare_live_template(artifact, None, refinement, &supported()).expect("a live template");
    bind_values(&template, &[], None).expect("a binding")
}

fn start(script: Script, artifact: &Artifact) -> Server {
    let _ = PIN_CHECK.set(|_, _, _| Ok(()));
    let world_of = artifact.clone();
    Server::start(move |port| world(&world_of, port), script)
}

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

/// `test_execution_postgres_rows`' explicit premise for route `postgres_rows`.
fn premise(a: &Arc<PostgresAccess>, artifact: &Artifact) -> Arc<PostgresDeploymentPremise> {
    Arc::new(PostgresDeploymentPremise {
        access: a.clone(),
        sources: artifact.fields().sources().to_vec(),
        schemas: vec!["public".to_owned(), "pg_catalog".to_owned()],
        route: "postgres_rows".to_owned(),
        profile: "finite_pg_v1".to_owned(),
        basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
        verify: Verify::Trust,
    })
}

/// `_pietto_execution_refinement.capabilities(artifact)` with the world's token column `id`.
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
                token_columns: vec!["id".to_owned()],
                role: "reader".to_owned(),
                provider_guarantee: "Fixture declaration only; fresh native admission is separate."
                    .to_owned(),
            })
        })
        .collect()
}

/// A refined Psycopg owner on `route` (pages of two rows): the compiled bag with its premise on
/// `postgres_rows`,
/// the project bag on the legacy route `""`.
fn refined_owner(port: u16, route: &str) -> PostgresExecution {
    let project = bag();
    let query = prepare_refinement(
        &project,
        &capabilities(&project),
        &Arc::new(TieRefinement::default()),
        None,
        None,
    )
    .expect("a refinement");
    let a = access(port);
    let pg = PostgresAccessOrMySQLAccess::PostgresAccess(a.clone());
    // Two-row pages: the first is full, so a second follows.
    let limits = Arc::new(ExecutionLimits {
        batch_rows: 2,
        ..ExecutionLimits::default()
    });
    let request = if route.is_empty() {
        prepare_refined_execution(&query, pg, limits, "stable", None, "", None)
            .expect("a refined request")
    } else {
        let binding = compiled(&project, Some(&query));
        let query = prepare_compiled_refinement(&binding.artifact, Some(binding.clone()), None)
            .expect("a compiled refinement");
        let binding = Some(binding);
        let execution = prepare_execution(
            &query.original,
            pg,
            limits,
            "stable",
            None,
            binding,
            Some(query.output.clone()),
            None,
            route,
            None,
            Some(premise(&a, &query.original)),
        )
        .expect("a request");
        let request = Arc::new(RefinedExecutionRequest {
            execution,
            refinement: query.clone(),
            live_r2: None,
            clock: None,
            proven: Default::default(),
        });
        verify_refined_execution(&request, None).expect("a refined request");
        request
    };
    PostgresExecution::new(CompiledExecution::Refined(request)).expect("an owner")
}

/// A plain Psycopg owner over the compiled `binding` on route `postgres_rows`.
fn plain_owner(binding: &Arc<ExecutionBinding>, port: u16) -> PostgresExecution {
    let a = access(port);
    let request = prepare_compiled_execution(
        binding,
        PostgresAccessOrMySQLAccess::PostgresAccess(a.clone()),
        "postgres_rows",
        Arc::new(ExecutionLimits::default()),
        "stable",
        Some(premise(&a, &binding.artifact)),
        None,
        None,
        true,
        &supported(),
    )
    .expect("a request");
    PostgresExecution::new(request).expect("an owner")
}
/// Every batch until the end; the raise, if any.
fn drain(owner: &mut PostgresExecution, server: &Server) -> Result<usize, Raised> {
    let mut batches = 0;
    loop {
        match owner.__next__() {
            Ok(Some(_)) => batches += 1,
            Ok(None) => return Ok(batches),
            Err(e) => {
                let r = raised(Err::<(), _>(e));
                eprintln!("{r:?} after {:#?}", server.sql());
                return Err(r);
            }
        }
    }
}

/// tests/test_execution_refinement_jit.py::test_psycopg_every_page_follows_its_controls
///
/// Both cases: route `postgres_rows` submits each page after its statement timeout and the
/// JIT-off setting read back; the legacy route `""` after its timeout only, and never turns JIT
/// off. Python's forged second page (`progress=(2, 1, False)` after a committed first page) is
/// the real second page here (the frontier as parameters).
#[test]
fn test_psycopg_every_page_follows_its_controls() {
    if crate::forge::rerun_clean() {
        return;
    }
    for (route, controls) in [
        ("postgres_rows", &[TIMEOUT, JIT_OFF_SQL][..]),
        ("", &[TIMEOUT][..]),
    ] {
        let server = start(pages(Box::new(|_, _, _| None)), &bag());
        let mut owner = refined_owner(server.port, route);
        let delivered = drain(&mut owner, &server).map_err(|r| r.message);
        assert!(delivered.is_ok_and(|n| n > 0), "{route:?}");
        let sql = server.sql();
        let submitted: Vec<usize> = (0..sql.len()).filter(|i| is_page(&sql[*i])).collect();
        assert_eq!(submitted.len(), 2, "{route:?}: {sql:#?}");
        for at in submitted {
            assert_eq!(sql[at - controls.len()..at], *controls, "{route:?}");
        }
        assert_eq!(
            sql.iter().filter(|s| *s == JIT_OFF_SQL).count(),
            if route.is_empty() { 0 } else { 2 }
        );
    }
}

/// tests/test_execution_refinement_jit.py::test_psycopg_page_is_never_submitted_without_jit_off
///
/// A JIT setting read back as `on` refuses the attempt `EXECUTION_CONTEXT` after the timeout
/// and the JIT read, before the page; the attempt is finished (rolled back) without one.
#[test]
fn test_psycopg_page_is_never_submitted_without_jit_off() {
    if crate::forge::rerun_clean() {
        return;
    }
    let on: Script = Box::new(|_, sql, _| {
        (sql == JIT_OFF_SQL).then(|| Reply::Rows(rows(1, vec![vec![text("on")]])))
    });
    let server = start(pages(on), &bag());
    let mut owner = refined_owner(server.port, "postgres_rows");
    let refused = drain(&mut owner, &server).expect_err("refused");
    check_raised(&refused, &["ExecutionError"], "^EXECUTION_CONTEXT$");
    let sql = server.sql();
    assert!(!sql.iter().any(|s| is_page(s)), "{sql:#?}");
    let jit = (sql.iter().position(|s| s == JIT_OFF_SQL)).expect("the JIT read");
    assert_eq!(sql[jit - 1], TIMEOUT);
    assert!(sql[jit + 1..].iter().any(|s| s == "ROLLBACK"), "{sql:#?}");
    assert!(!sql[jit + 1..].iter().any(|s| s == "COMMIT"), "{sql:#?}");
}

/// Python's `guards=SimpleNamespace(context=SimpleNamespace(separate_allowed=True), ...)`: a
/// guard context that allows a separate statement and verifies any owner.
struct SeparateContext(Arc<GuardProgram>);
impl GuardContextFace for SeparateContext {}
impl GuardContextFaceMethods for SeparateContext {
    fn class(&self) -> &'static str {
        "ObservedGuardContext"
    }
    fn program(&self) -> &Arc<GuardProgram> {
        &self.0
    }
    fn route(&self) -> &str {
        "postgres_rows"
    }
    fn separate_allowed(&self) -> bool {
        true
    }
    fn verify_owned(&self, _: &dyn GuardOwner) -> Result<(), Raised> {
        Ok(())
    }
}

/// tests/test_execution_refinement_jit.py::test_psycopg_query_and_separate_guard_keep_the_server_jit,
/// until V5-7 (2026-12-23) set the limit
///
/// On route `postgres_rows` the plain query is submitted after its statement timeout only, and
/// a separate guard statement (a pending subject, Python's `DYNAMIC`) with no control at all:
/// neither turns the server's JIT off, as each is at or below the JIT limit. Past it the query
/// is submitted after the setting is read back as well, and not at all where it reads `on`.
/// Python stubbed `prepare_submission`; here the guard run renders the `DIRECT` program's own
/// guard statement, which the server refuses (Python's `Submitted`).
#[test]
fn test_psycopg_query_and_separate_guard_keep_the_server_jit_up_to_the_limit() {
    if crate::forge::rerun_clean() {
        return;
    }
    let [held, past] = around_the_jit_limit();
    for (artifact, controls) in [
        (bag(), &[TIMEOUT][..]),
        (held, &[TIMEOUT]),
        (past.clone(), &[TIMEOUT, JIT_OFF_SQL]),
    ] {
        let binding = compiled(&artifact, None);
        let server = start(Box::new(|_, _, _| None), &binding.artifact);
        let mut query = plain_owner(&binding, server.port);
        assert_eq!(drain(&mut query, &server).map_err(|r| r.message), Ok(1));
        let sql = server.sql();
        let rendered = &binding.artifact.fields().rendered().sql;
        let at = (sql.iter().position(|s| s.as_bytes() == rendered)).expect("the query");
        assert_eq!(sql[at - controls.len()..at], *controls);
        let set = sql.iter().filter(|s| *s == JIT_OFF_SQL).count();
        assert_eq!(set, controls.len() - 1);
    }

    let binding = compiled(&past, None);
    let on: Script = Box::new(|_, sql, _| {
        (sql == JIT_OFF_SQL).then(|| Reply::Rows(rows(1, vec![vec![text("on")]])))
    });
    let server = start(on, &binding.artifact);
    let mut query = plain_owner(&binding, server.port);
    let refused = drain(&mut query, &server).expect_err("refused");
    check_raised(&refused, &["ExecutionError"], "^EXECUTION_CONTEXT$");
    let rendered = &binding.artifact.fields().rendered().sql;
    assert!(!server.sql().iter().any(|s| s.as_bytes() == rendered));

    // The guard's own statement stores each step of the side whose rows it counts, with every
    // column that a later step reads, so a long chain passes the limit and none doubles.
    let chain: String = (1..=60)
        .map(|step| format!("    let a{step} = a{} + id\n", step - 1))
        .collect();
    let all: String = (0..=60).map(|step| format!(" + a{step}")).collect();
    let long = format!(
        "table steps:\n    from rhs\n    let a0 = id % 1000\n{chain}    select:\n        id = id{all}\n        key\n{}",
        DIRECT.replace("let r = rhs", "let r = steps")
    );
    let binding = compiled(&bag(), None);
    for (body, controls) in [(DIRECT, &[][..]), (&long, &[JIT_OFF_SQL])] {
        let server = start(Box::new(|_, _, _| None), &binding.artifact);
        let mut guard = plain_owner(&binding, server.port);
        guard
            .open()
            .map_err(|e| raised(Err::<(), _>(e)))
            .expect("open");
        let program = prepare_program(
            &guarded("jit", "postgres", body, &Options::default()),
            None,
            None,
        )
        .expect("a program");
        let request = GuardRequest::Observed(Arc::new(ObservedGuardRequest {
            program: program.clone(),
            limits: Arc::new(ExecutionLimits::default()),
            isolation: "repeatable read".to_owned(),
            allow_guard_sql: true,
        }));
        let run =
            GuardRun::new(request, Arc::new(SeparateContext(program)), &guard).expect("a run");
        assert!(run.states().iter().all(|s| *s != "STATIC"));
        let run = Arc::new(run);
        guard.guards = Some(run.clone());
        let before = server.sql().len();
        let failed = guard._fulfill_separate_guards();
        assert!(failed.is_err());
        let native = run.native().expect("a submitted guard");
        let sent = server.sql()[before..].to_vec();
        let at = controls.len();
        assert_eq!(sent[..at], *controls);
        assert_eq!(sent[at].as_bytes(), &native.sql[..], "{sent:#?}");
        assert!(!sent[at..].iter().any(|s| s == JIT_OFF_SQL || s == TIMEOUT));
    }
}
