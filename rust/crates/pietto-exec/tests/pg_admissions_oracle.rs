//! PostgreSQL source admissions over a live server (`project_execution_source`:
//! `admit_postgres_source`, `SourceAdmission.verify`, `admit_postgres_sources`,
//! `SourceAdmissions.verify` with a connection) against the oracle:
//! `tools/exec1/dump_pg_admissions.py` (191f0eed, psycopg 3.3.9) writes every case with its inputs
//! and facts, this test replays each one on the same server through pietto-drivers and compares.
//! It needs the server: `tools/exec1/pg_admissions.sh` runs both sides on one container under
//! engine-slot (`PIETTO_PG_ADMISSIONS`, `PIETTO_PG_PORT`, `PIETTO_PG_PASSWORD`) and also compares
//! the server's statement logs; without them the test does nothing.
#![recursion_limit = "1024"]

use std::path::PathBuf;
use std::sync::Arc;

use pietto_drivers::postgres::adapt::Param;
use pietto_drivers::postgres::conn::{ConnectParams, Connection, Cursor, SslMode};
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution_reader::NativeMeta;
use pietto_exec::_project::project_execution_source::{
    AdmissionRaise, RetainedSourceRequirement, TokenType, admit_postgres_source,
    admit_postgres_sources,
};
use pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

const OPTIONS: &str = "-c statement_timeout=10000 -c client_encoding=UTF8 -c search_path=pg_catalog -c extra_float_digits=1 -c DateStyle=ISO,MDY -c timezone=UTC -c standard_conforming_strings=on";
const DEFINITION: &str = "SELECT pg_catalog.pg_get_viewdef($1::regclass,true)";
const PROJECTS: [&str; 5] = [
    "../pietto-emit/tests/fixtures/verification_mutants.jsonl",
    "tests/fixtures/render_projects.jsonl",
    "tests/fixtures/binding_projects.jsonl",
    "tests/fixtures/compiled_binding_projects.jsonl",
    "tests/fixtures/row_bounds_projects.jsonl",
];

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .expect(name)
        .1
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn items(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array")
    };
    items
}

fn int(value: &Value) -> i64 {
    let Value::Int(value) = value else {
        panic!("not an int: {value:?}")
    };
    value.decimal_unlimited().parse().expect("int")
}

fn text(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

fn number(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

fn list(items: impl IntoIterator<Item = Value>) -> Value {
    Value::Array(items.into_iter().collect())
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(
        (pairs.into_iter())
            .map(|(k, v)| (Key::Str(PyStr::from(k)), v))
            .collect(),
    )
}

fn optional(value: Option<i64>) -> Value {
    value.map_or(Value::Null, number)
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// The dump's `outcome`: "ok", `[class, sqlstate]` for a driver exception, else `[class, text]`.
fn outcome<T>(result: &Result<T, AdmissionRaise>) -> Value {
    match result {
        Ok(_) => text("ok"),
        Err(AdmissionRaise::Raised(raised)) => raised_value(raised),
        Err(AdmissionRaise::Driver(error)) => list([
            text(error.class),
            error.sqlstate.as_deref().map_or(Value::Null, text),
        ]),
    }
}

fn raised_value(raised: &Raised) -> Value {
    list([text(raised.class), text(&raised.message)])
}

fn checked(result: Result<(), Raised>) -> Value {
    result.map_or_else(|raised| raised_value(&raised), |()| text("ok"))
}

/// The dump's `enc` of a registry or environment value.
fn enc(value: &PyValue) -> Value {
    match value {
        PyValue::Str(t) => list([text("str"), Value::Str(t.clone())]),
        PyValue::Int(i) => list([text("int"), text(&i.decimal_unlimited())]),
        PyValue::Bool(b) => list([text("bool"), text(if *b { "True" } else { "False" })]),
        other => panic!("value {other:?}"),
    }
}

fn rows(rows: &[Vec<PyValue>]) -> Value {
    list(rows.iter().map(|row| list(row.iter().map(enc))))
}

fn connect(port: u16, password: &str, application: &str) -> Connection {
    Connection::connect(&ConnectParams {
        host: "127.0.0.1".to_owned(),
        port,
        dbname: "pietto".to_owned(),
        user: "postgres".to_owned(),
        password: password.to_owned(),
        sslmode: SslMode::Disable,
        ca_file: None,
        channel_binding_required: false,
        require_scram: true,
        connect_timeout: 10,
        options: OPTIONS.to_owned(),
        application_name: application.to_owned(),
    })
    .expect("connect")
}

fn statement(connection: &mut Connection, sql: &str) {
    Cursor::new()
        .execute(connection, sql, None, None)
        .expect(sql);
}

/// One case's facts in the dump's (sorted) key order.
fn run(
    admin: &mut Connection,
    other: &Connection,
    (port, password): (u16, &str),
    sources: &[Arc<pietto_emit::_project::project_sql_emission_contract::BoundSource>],
    setup: &str,
    case: &Value,
) -> Value {
    let tweak = s(get(case, "tweak"));
    let sql = if tweak.is_empty() {
        setup.to_owned()
    } else {
        format!("{setup}\n{tweak}")
    };
    Cursor::new()
        .execute(admin, &sql, None, Some(false))
        .expect("setup");
    for source in sources {
        let relation = quoted(&source.namespace) + "." + &quoted(&source.name);
        let mut cursor = Cursor::new();
        let params = [Param::Str(PyStr::from(relation.as_str()))];
        if cursor
            .execute(admin, DEFINITION, Some(&params), None)
            .is_ok()
        {
            cursor.fetchone().expect("definition");
        }
    }
    let requirements: Vec<Arc<RetainedSourceRequirement>> = (sources.iter())
        .zip(items(get(case, "requirements")))
        .map(|(source, r)| {
            let f = items(r);
            Arc::new(RetainedSourceRequirement {
                source: source.clone(),
                provider: s(&f[0]),
                version: s(&f[1]),
                revision: s(&f[2]),
                registry_namespace: s(&f[3]),
                registry_name: s(&f[4]),
                definition: s(&f[5]),
                token_columns: items(&f[6]).iter().map(s).collect(),
                role: s(&f[7]),
                provider_guarantee: s(&f[8]),
            })
        })
        .collect();
    let reads: Vec<Vec<String>> = (items(get(case, "reads")).iter())
        .map(|r| items(r).iter().map(s).collect())
        .collect();
    let role = s(get(case, "role"));
    let isolation = s(get(case, "isolation"));
    let mut conn = connect(port, password, "pietto_private_execution");
    let mut facts = Vec::new();
    statement(&mut conn, &format!("BEGIN ISOLATION LEVEL {isolation}"));
    let mut single = Vec::new();
    let mut admitted = None;
    for _ in 0..int(get(case, "repeat")) {
        let result = admit_postgres_source(&mut conn, &requirements[0], &role, 7);
        single.push(outcome(&result));
        if let Ok(admission) = result {
            admitted = Some(admission);
        }
    }
    facts.push(("single", list(single)));
    if let Some(a) = admitted {
        let r = &a.registry;
        facts.push((
            "single_admitted",
            list([
                number(a.session_id),
                text(&a.definition),
                list(a.token_type_oids.iter().map(|o| number(*o))),
                rows(r),
            ]),
        ));
        let copy = Arc::new(copy_of(&requirements[0]));
        facts.push((
            "single_verify",
            list([
                checked(a.verify(&conn, &requirements[0])),
                checked(a.verify(other, &requirements[0])),
                checked(a.verify(&conn, &copy)),
            ]),
        ));
    }
    statement(&mut conn, "ROLLBACK");
    statement(&mut conn, &format!("BEGIN ISOLATION LEVEL {isolation}"));
    let vector = admit_postgres_sources(&mut conn, &requirements, &reads, &role, 7);
    facts.push(("vector", outcome(&vector)));
    let mut verified = Vec::new();
    if let Ok(v) = &vector {
        let observations = v.observations.iter().map(|o| {
            list([
                text(&o.route),
                number(o.session_id),
                text(&o.role),
                rows(&o.registry),
                text(&o.definition),
                list(o.token_types.iter().map(|t| match t {
                    TokenType::Postgres(oid) => number(*oid),
                    other => panic!("token {other:?}"),
                })),
                rows(&o.collision_rows),
                list(o.schema.iter().map(|m| match m {
                    NativeMeta::Postgres(m) => list([
                        text(&m.name),
                        number(m.type_code),
                        optional(m.precision),
                        optional(m.scale),
                        m.null_ok.map_or(Value::Null, Value::Bool),
                    ]),
                    other => panic!("meta {other:?}"),
                })),
                list(o.collations.iter().map(|(a, c)| list([text(a), text(c)]))),
                list(o.terminals.iter().map(|t| text(t))),
            ])
        });
        facts.push((
            "vector_admitted",
            list([
                text(&v.route),
                number(v.session_id),
                text(&v.role),
                list(v.environment.iter().map(enc)),
                list(observations),
            ]),
        ));
        let mut other_reads = reads.clone();
        other_reads[0] = if reads[0].is_empty() {
            vec!["x".to_owned()]
        } else {
            Vec::new()
        };
        verified.extend([
            checked(v.verify(Some(&conn), &requirements, &reads)),
            checked(v.verify(None, &requirements, &reads)),
            checked(v.verify(Some(other), &requirements, &reads)),
            checked(v.verify(Some(&conn), &requirements, &other_reads)),
        ]);
    }
    statement(&mut conn, "ROLLBACK");
    conn.close();
    if let Ok(v) = &vector {
        verified.push(checked(v.verify(Some(&conn), &requirements, &reads)));
        facts.push(("vector_verify", list(verified)));
    }
    object(facts)
}

/// A fresh requirement with the same fields (`dataclasses.replace(requirement)`).
fn copy_of(r: &RetainedSourceRequirement) -> RetainedSourceRequirement {
    RetainedSourceRequirement {
        source: r.source.clone(),
        provider: r.provider.clone(),
        version: r.version.clone(),
        revision: r.revision.clone(),
        registry_namespace: r.registry_namespace.clone(),
        registry_name: r.registry_name.clone(),
        definition: r.definition.clone(),
        token_columns: r.token_columns.clone(),
        role: r.role.clone(),
        provider_guarantee: r.provider_guarantee.clone(),
    }
}

#[test]
#[ignore = "needs a PostgreSQL server (engine-slot) and its oracle facts"]
fn pg_admissions_match_the_oracle() {
    let path = std::env::var("PIETTO_PG_ADMISSIONS")
        .expect("PIETTO_PG_ADMISSIONS (tools/exec1/pg_admissions.sh)");
    let port: u16 = std::env::var("PIETTO_PG_PORT")
        .expect("PIETTO_PG_PORT")
        .parse()
        .expect("port");
    let password = std::env::var("PIETTO_PG_PASSWORD").expect("PIETTO_PG_PASSWORD");
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let projects: Vec<Value> = (PROJECTS.iter())
        .flat_map(|name| {
            std::fs::read_to_string(manifest.join(name))
                .expect("projects")
                .lines()
                .map(|line| loads(&PyStr::from(line), &mut Hooks::default()).expect("record"))
                .collect::<Vec<_>>()
        })
        .collect();
    let base = PathBuf::from(std::env::var("CARGO_TARGET_TMPDIR").expect("CARGO_TARGET_TMPDIR"))
        .join("pg_admissions");
    let _ = std::fs::remove_dir_all(&base);
    let mut admin = connect(port, &password, "pietto_oracle_admin");
    let other = connect(port, &password, "pietto_oracle_other");
    let data = std::fs::read_to_string(path).expect("dump");
    let (mut cases, mut failures) = (0, Vec::new());
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let number = usize::try_from(int(get(&record, "record"))).expect("record");
        let source = &projects[number];
        let project = s(get(source, "project"));
        let root = base.join(number.to_string());
        let Value::Object(files) = get(source, "files") else {
            panic!("files")
        };
        for (name, content) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, s(content)).expect("file");
        }
        let policy = match s(get(source, "policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            panic!("{project}: no emission context")
        };
        let owner = usize::try_from(int(get(&record, "owner"))).expect("owner");
        let Outcome::EmissionOutcome(emitted) =
            _emit_owner(&context, &context.owners[owner], "postgres", policy, false)
        else {
            panic!("{project} owner {owner}: not an emission outcome")
        };
        let artifact = Artifact::EmissionArtifact(emitted.artifact.clone().expect("artifact"));
        let mut sources: Vec<Arc<_>> = Vec::new();
        for bound in artifact.fields().sources() {
            if !sources.iter().any(|seen| Arc::ptr_eq(seen, bound)) {
                sources.push(bound.clone());
            }
        }
        let names: Vec<String> = sources.iter().map(|b| b.name.clone()).collect();
        let want_names: Vec<String> = items(get(&record, "sources")).iter().map(s).collect();
        assert_eq!(names, want_names, "{project}");
        let setup = s(get(&record, "setup"));
        let Value::Object(want) = get(&record, "cases") else {
            panic!("cases")
        };
        for (name, case) in want {
            cases += 1;
            let got = run(
                &mut admin,
                &other,
                (port, &password),
                &sources,
                &setup,
                case,
            );
            let (got, want) = (format!("{got:?}"), format!("{:?}", get(case, "facts")));
            if got != want {
                failures.push(format!(
                    "{project} owner {owner} {name:?}:\n  got  {got}\n  want {want}"
                ));
            }
        }
    }
    eprintln!("{cases} pg admission cases, {} differ", failures.len());
    for failure in &failures {
        eprintln!("{}", failure.lines().next().unwrap_or_default());
    }
    assert!(
        failures.is_empty(),
        "{} of {cases} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(5)].join("\n")
    );
    assert!(cases >= 850, "{cases} cases");
}
