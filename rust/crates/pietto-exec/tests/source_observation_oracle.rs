//! Source observations (`project_execution_source`: `verify_source_observations`,
//! `admit_observed_sources`, `SourceAdmissions.verify` without a connection) against the oracle:
//! `tools/exec1/dump_source_observations.py` (191f0eed) over every VERIFIED PostgreSQL/MySQL
//! emission with sources of pietto-emit's `verification_mutants.jsonl`, `render_projects.jsonl`
//! and `binding_projects.jsonl`, one per source signature and route: each source's requirement,
//! the honest observation of the route and mutants of the first source (context, vector,
//! identity, registry, domain, tokens, terminals, schema, native metadata, collations). A case
//! records its complete inputs; the outcome is the verification's, then admission and
//! `verify(None, ...)` with the same and with other read columns.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution_reader::{
    AdbcColumnMeta, MySQLColumnMeta, NativeMeta, PgColumnMeta,
};
use pietto_exec::_project::project_execution_source::{
    ObservedSource, RetainedSourceRequirement, TokenType, admit_observed_sources,
    verify_source_observations,
};
use pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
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

fn int(value: &Value) -> i64 {
    let Value::Int(value) = value else {
        panic!("not an int: {value:?}")
    };
    value.decimal_unlimited().parse().expect("int")
}

fn optional<T>(value: &Value, read: impl Fn(&Value) -> T) -> Option<T> {
    match value {
        Value::Null => None,
        value => Some(read(value)),
    }
}

fn strings(value: &Value) -> Vec<String> {
    items(value).iter().map(s).collect()
}

/// A dump value `[type, text]` (`enc`).
fn py_value(value: &Value) -> PyValue {
    let pair = items(value);
    let (kind, body) = (s(&pair[0]), s(&pair[1]));
    match kind.as_str() {
        "str" => PyValue::Str(PyStr::from(body.as_str())),
        "int" => PyValue::Int(PyInt::parse(&PyStr::from(body.as_str())).expect("int")),
        "bool" => PyValue::Bool(body == "True"),
        other => panic!("value kind {other}"),
    }
}

/// `enc_meta`: the PostgreSQL 7-tuple as its `PgColumnMeta`, the MySQL 9-tuple, the ADBC dict.
fn meta(value: &Value) -> NativeMeta {
    let Value::Object(pairs) = value else {
        panic!("meta")
    };
    let (Key::Str(kind), fields) = &pairs[0] else {
        panic!("kind")
    };
    let f = items(fields);
    match kind.as_str().expect("UTF-8") {
        "pg" => NativeMeta::Postgres(PgColumnMeta {
            name: s(&f[0]),
            type_code: int(&f[1]),
            null_ok: None,
            precision: optional(&f[2], int),
            scale: optional(&f[3], int),
            display_size: None,
            internal_size: None,
        }),
        "mysql" => NativeMeta::MySQL(MySQLColumnMeta {
            name: s(&f[0]),
            type_code: int(&f[1]),
            null_ok: optional(&f[2], int),
            flags: int(&f[3]),
            column_length: 0,
            decimals: 0,
            charset: int(&f[4]),
        }),
        "adbc" => NativeMeta::Adbc(AdbcColumnMeta {
            ordinal: int(&f[0]),
            name: s(&f[1]),
            r#type: s(&f[2]),
            metadata: crate::adbc_metadata(
                &s(&f[2]),
                (items(&f[3]).iter())
                    .map(|pair| (s(&items(pair)[0]), s(&items(pair)[1])))
                    .collect(),
            ),
            nullable: optional(&f[4], |v| matches!(v, Value::Bool(true))),
        }),
        other => panic!("meta kind {other}"),
    }
}

fn token(value: &Value) -> TokenType {
    match value {
        Value::Int(_) => TokenType::Postgres(int(value)),
        Value::Str(_) => TokenType::Adbc(s(value)),
        Value::Array(pair) => TokenType::MySQL(int(&pair[0]), int(&pair[1])),
        other => panic!("token {other:?}"),
    }
}

fn outcome(result: Result<(), Raised>) -> Value {
    match result {
        Ok(()) => text("ok"),
        Err(raised) => list([text(raised.class), text(&raised.message)]),
    }
}

fn requirement(
    source: &Arc<pietto_emit::_project::project_sql_emission_contract::BoundSource>,
    tokens: Vec<String>,
) -> Arc<RetainedSourceRequirement> {
    Arc::new(RetainedSourceRequirement {
        source: source.clone(),
        provider: "prov".to_owned(),
        version: "v1".to_owned(),
        revision: "r1".to_owned(),
        registry_namespace: "reg".to_owned(),
        registry_name: "registry".to_owned(),
        definition: "SELECT 1".to_owned(),
        token_columns: tokens,
        role: "reader".to_owned(),
        provider_guarantee: "guarantee".to_owned(),
    })
}

/// One case's facts in the dump's key order (`inputs` left out).
fn run(
    requirements: &[Arc<RetainedSourceRequirement>],
    inputs: &Value,
) -> Vec<(&'static str, Value)> {
    let copy = requirement(
        &requirements[0].source,
        requirements[0].token_columns.clone(),
    );
    let route = s(get(inputs, "route"));
    let (session, role) = (int(get(inputs, "session_id")), s(get(inputs, "role")));
    let reads: Vec<Vec<String>> = items(get(inputs, "reads")).iter().map(strings).collect();
    let observations: Vec<Arc<ObservedSource>> = (items(get(inputs, "observations")).iter())
        .map(|o| {
            let rows = |name| -> Vec<Vec<PyValue>> {
                (items(get(o, name)).iter())
                    .map(|row| items(row).iter().map(py_value).collect())
                    .collect()
            };
            Arc::new(ObservedSource {
                requirement: match get(o, "requirement") {
                    Value::Str(_) => copy.clone(),
                    index => requirements[usize::try_from(int(index)).expect("index")].clone(),
                },
                route: s(get(o, "route")),
                session_id: int(get(o, "session_id")),
                role: s(get(o, "role")),
                registry: rows("registry"),
                definition: s(get(o, "definition")),
                token_types: items(get(o, "token_types")).iter().map(token).collect(),
                collision_rows: rows("collision_rows"),
                schema: items(get(o, "schema")).iter().map(meta).collect(),
                collations: (items(get(o, "collations")).iter())
                    .map(|c| (s(&items(c)[0]), s(&items(c)[1])))
                    .collect(),
                terminals: strings(get(o, "terminals")),
            })
        })
        .collect();
    let verified =
        verify_source_observations(requirements, &reads, &observations, &route, session, &role);
    let mut facts = Vec::new();
    if verified.is_ok() {
        let environment = vec![
            PyValue::Str(PyStr::from("16.4")),
            PyValue::Str(PyStr::from("repeatable read")),
            PyValue::Bool(true),
            PyValue::Str(PyStr::from("UTF8")),
        ];
        match admit_observed_sources(
            requirements,
            &reads,
            &observations,
            &route,
            session,
            &role,
            environment,
        ) {
            Err(raised) => facts.push(("admit", outcome(Err(raised)))),
            Ok(admitted) => {
                facts.push(("admit", text("ok")));
                let environment = (admitted.environment.iter()).map(|v| match v {
                    PyValue::Str(t) => Value::Str(t.clone()),
                    PyValue::Bool(b) => Value::Bool(*b),
                    other => panic!("environment {other:?}"),
                });
                facts.push((
                    "admitted",
                    list([
                        text(&admitted.route),
                        Value::Int(PyInt::from(admitted.session_id)),
                        text(&admitted.role),
                        list(environment),
                    ]),
                ));
                let mut other = reads.clone();
                other[0] = if reads[0].is_empty() {
                    vec!["x".to_owned()]
                } else {
                    Vec::new()
                };
                facts.push((
                    "verify_other_reads",
                    outcome(admitted.verify(None, requirements, &other)),
                ));
                facts.push((
                    "verify_same",
                    outcome(admitted.verify(None, requirements, &reads)),
                ));
            }
        }
    }
    facts.push(("verify", outcome(verified)));
    facts.sort_by_key(|(key, _)| *key);
    facts
}

#[test]
fn source_observations_match_the_oracle() {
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
    let data = std::fs::read_to_string(manifest.join("tests/fixtures/source_observations.jsonl"))
        .expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("source_observations");
    let _ = std::fs::remove_dir_all(&base);
    let (mut cases, mut failures) = (0, Vec::new());
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project"));
        let source = (projects.iter())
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
        let policy = match s(get(source, "policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            panic!("{project}: no emission context")
        };
        let owner = usize::try_from(int(get(&record, "owner"))).expect("owner");
        let Outcome::EmissionOutcome(emitted) = _emit_owner(
            &context,
            &context.owners[owner],
            &s(get(source, "family")),
            policy,
            false,
        ) else {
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
        assert_eq!(names, strings(get(&record, "sources")), "{project}");
        let requirements: Vec<_> = (sources.iter())
            .zip(items(get(&record, "tokens")))
            .map(|(bound, tokens)| requirement(bound, strings(tokens)))
            .collect();
        let Value::Object(want) = get(&record, "cases") else {
            panic!("cases")
        };
        for (name, expected) in want {
            cases += 1;
            let got = run(&requirements, get(expected, "inputs"));
            let Value::Object(pairs) = expected else {
                panic!("case")
            };
            let wanted: Vec<_> = (pairs.iter())
                .filter(|(key, _)| *key != Key::Str(PyStr::from("inputs")))
                .collect();
            let got_text = format!(
                "{:?}",
                got.iter()
                    .map(|(k, v)| (Key::Str(PyStr::from(*k)), v.clone()))
                    .collect::<Vec<_>>()
            );
            let want_text = format!(
                "{:?}",
                wanted
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect::<Vec<_>>()
            );
            if got_text != want_text {
                failures.push(format!(
                    "{project} {} {name:?}:\n  got  {got_text}\n  want {want_text}",
                    s(get(&record, "route"))
                ));
            }
        }
    }
    eprintln!(
        "{cases} source observation cases, {} failures",
        failures.len()
    );
    for failure in &failures {
        eprintln!("{}", failure.lines().next().unwrap_or_default());
    }
    assert!(
        failures.is_empty(),
        "{} of {cases} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(5)].join("\n")
    );
    assert!(cases >= 1800, "{cases} cases");
}
