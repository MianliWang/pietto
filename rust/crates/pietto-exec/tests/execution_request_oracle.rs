//! Execution request preparation (`project_execution.prepare_execution`, `prepare_bound_execution`,
//! `verify_execution_request`'s structure check and `execution_arguments`) against the oracle:
//! every VERIFIED PostgreSQL/MySQL emission of every owner of pietto-emit's
//! `verification_mutants.jsonl`, `render_projects.jsonl` and `binding_projects.jsonl`, under the
//! cases of `tools/exec1/dump_execution_request.py` (191f0eed): the family's access, the
//! postgres_adbc route, the other family's access, caller-input, limits, isolation and route
//! refusals, and the bound request. A request is its native arguments, contract field count and
//! whether an output and a projection were prepared, or the exception. A case that reaches
//! another lane's named `todo!()` (results' port wiring of bound outputs) is pending.
//! The MySQL statements of eight input projects that read a relation that MySQL stores twice, which
//! round 4 of lane marker refused, are dropped from the fixtures by hand; five of them now read a
//! copy of the relation for each read, which these oracle facts do not hold.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{
    ExecutionLimits, ExecutionRequest, MySQLAccess, PostgresAccess, execution_arguments,
    prepare_bound_execution, prepare_execution,
};
use pietto_exec::_project::project_execution_template::{
    ExecutionTemplate, bind_values, prepare_template,
};
use pietto_exec::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PostgresAccessOrMySQLAccess as Access,
};
use pietto_plan::_project::project_sql_emission_parameters::{PyValue, Slot};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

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

fn text(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

fn list(items: impl IntoIterator<Item = Value>) -> Value {
    Value::Array(items.into_iter().collect())
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    Value::Object(
        pairs
            .into_iter()
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

/// `dump_execution_request.encode`.
fn encode(value: &PyValue) -> Value {
    let (kind, raw) = match value {
        PyValue::Int(v) => ("int", v.decimal_unlimited()),
        PyValue::Float(v) => ("float", pyvalue::float::hex(*v)),
        PyValue::Bool(v) => ("bool", if *v { "True" } else { "False" }.to_owned()),
        PyValue::Str(v) => return list([text("str"), Value::Str(v.clone())]),
        PyValue::None => ("none", String::new()),
        other => panic!("value {other:?}"),
    };
    list([text(kind), text(&raw)])
}

fn access(family: &str, change: &str) -> Access {
    let host = match change {
        "host_empty" => "",
        "remote" => "db.example",
        _ => "127.0.0.1",
    };
    let port = if change == "port_0" { 0 } else { 1 };
    if family == "postgres" {
        return Access::PostgresAccess(Arc::new(PostgresAccess {
            host: host.to_owned(),
            port: if port == 0 { 0 } else { 5432 },
            database: "d".to_owned(),
            user: "u".to_owned(),
            password: "p".to_owned(),
            sslmode: if change == "sslmode" {
                "verify-full"
            } else {
                "disable"
            }
            .to_owned(),
            ca_file: None,
        }));
    }
    Access::MySQLAccess(Arc::new(MySQLAccess {
        host: host.to_owned(),
        port: if port == 0 { 0 } else { 3306 },
        database: "d".to_owned(),
        user: "u".to_owned(),
        password: "p".to_owned(),
        ca_file: "/ca.pem".to_owned(),
        account: "u@%".to_owned(),
        roles: if change == "roles" { "" } else { "NONE" }.to_owned(),
        verify_identity: true,
        loopback_tls_exception: false,
        transaction_observation: "performance_schema_own_transaction".to_owned(),
    }))
}

/// One case of `dump_execution_request.cases`.
fn run(
    name: &str,
    family: &str,
    artifact: &Artifact,
    template: Option<&Arc<ExecutionTemplate>>,
) -> Result<Arc<ExecutionRequest>, Raised> {
    let other = if family == "postgres" {
        "mysql"
    } else {
        "postgres"
    };
    let limits = Arc::new(match name {
        "limits_rows" => ExecutionLimits {
            batch_rows: 0,
            ..ExecutionLimits::default()
        },
        "limits_seconds" => ExecutionLimits {
            seconds: f64::INFINITY,
            ..ExecutionLimits::default()
        },
        _ => ExecutionLimits::default(),
    });
    let isolation = if name == "isolation" {
        "read committed"
    } else {
        "stable"
    };
    let route = match name {
        "adbc" | "bound_adbc" => "postgres_adbc",
        "route" => "mysql_rows",
        _ => "",
    };
    let access = access(
        if name == "other_family" {
            other
        } else {
            family
        },
        name,
    );
    if name.starts_with("bound") {
        let template = template.expect("a template");
        let ArtifactFields::Project(a) = template.artifact.fields() else {
            panic!("a live template")
        };
        let originals: Vec<_> = (template.slots.iter())
            .map(|slot| {
                let Slot::Project(original) = &slot.original else {
                    panic!("a live slot")
                };
                let value = (&a.arena.get(original.site.position.literal).value).into();
                (slot.clone(), value)
            })
            .collect();
        let binding = bind_values(template, &originals, None)?;
        return prepare_bound_execution(
            &binding, access, limits, isolation, None, None, None, route, None, None,
        );
    }
    prepare_execution(
        artifact, access, limits, isolation, None, None, None, None, route, None, None,
    )
}

fn facts(result: Result<Arc<ExecutionRequest>, Raised>) -> Value {
    let request = match result {
        Ok(request) => request,
        Err(raised) => {
            return object(vec![(
                "error",
                list([text(raised.class), text(&raised.message)]),
            )]);
        }
    };
    match execution_arguments(&request) {
        Err(raised) => object(vec![(
            "error",
            list([text(raised.class), text(&raised.message)]),
        )]),
        Ok(arguments) => object(vec![
            ("arguments", list(arguments.iter().map(encode))),
            (
                "fields",
                Value::Int(PyInt::from(request.contract().shape.fields.len() as i64)),
            ),
            ("output", Value::Bool(request.output.is_some())),
            ("projection", Value::Bool(request.projection.is_some())),
        ]),
    }
}

#[test]
fn execution_requests_match_the_oracle() {
    let _floats = pietto_syntax::forge_float_literals::read();
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let projects: Vec<Value> = [
        "../pietto-emit/tests/fixtures/verification_mutants.jsonl",
        "tests/fixtures/render_projects.jsonl",
        "tests/fixtures/binding_projects.jsonl",
    ]
    .iter()
    .flat_map(|name| {
        std::fs::read_to_string(manifest.join(name))
            .expect("projects")
            .lines()
            .map(|line| loads(&PyStr::from(line), &mut Hooks::default()).expect("record"))
            .collect::<Vec<_>>()
    })
    .collect();
    let path = std::env::var("PIETTO_EXECUTION_REQUEST").map_or_else(
        |_| manifest.join("tests/fixtures/execution_request.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(path).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("execution_request");
    let _ = std::fs::remove_dir_all(&base);
    let (mut cases, mut failures) = (0, Vec::new());
    let mut pending: std::collections::BTreeMap<String, usize> = Default::default();
    let quiet = crate::thread_hook::thread_panic_hook(|_| {});
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project"));
        if items(get(&record, "artifacts")).is_empty() {
            continue;
        }
        let source = projects
            .iter()
            .find(|p| s(get(p, "project")) == project)
            .expect("project");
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
        let family = s(get(source, "family"));
        let policy = match s(get(source, "policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            panic!("{project}: no emission context")
        };
        for entry in items(get(&record, "artifacts")) {
            let Value::Int(owner) = get(entry, "owner") else {
                panic!("owner")
            };
            let owner: usize = owner.decimal_unlimited().parse().expect("owner");
            let Outcome::EmissionOutcome(outcome) =
                _emit_owner(&context, &context.owners[owner], &family, policy, false)
            else {
                panic!("{project} owner {owner}: not an emission outcome")
            };
            let artifact = Artifact::EmissionArtifact(outcome.artifact.clone().expect("artifact"));
            let template = prepare_template(&artifact).ok();
            let Value::Object(want) = get(entry, "cases") else {
                panic!("cases")
            };
            for (name, expected) in want {
                let Key::Str(name) = name else { panic!("name") };
                let name = name.as_str().expect("UTF-8");
                cases += 1;
                let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    facts(run(name, &family, &artifact, template.as_ref()))
                }));
                let got = match got {
                    Ok(got) => got,
                    Err(payload) => {
                        let message = (payload.downcast_ref::<String>().cloned())
                            .or_else(|| payload.downcast_ref::<&str>().map(|m| (*m).to_owned()))
                            .unwrap_or_default();
                        *pending.entry(message).or_default() += 1;
                        continue;
                    }
                };
                if format!("{got:?}") != format!("{expected:?}") {
                    failures.push(format!(
                        "{project} {owner} {name}:\n  got  {got:?}\n  want {expected:?}"
                    ));
                }
            }
        }
    }
    drop(quiet);
    eprintln!(
        "{cases} request cases, {} failures, {} pending",
        failures.len(),
        pending.values().sum::<usize>()
    );
    for (message, count) in &pending {
        eprintln!("  pending {count}: {message}");
    }
    assert!(
        failures.is_empty(),
        "{} of {cases} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(8)].join("\n")
    );
    assert!(cases >= 2000, "{cases} cases");
    assert!(pending.is_empty(), "pending: {pending:?}");
}
