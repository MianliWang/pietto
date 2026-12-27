//! `request_collection_operations`, `admit_collection_route` and `_table_functions` against the
//! oracle over the VERIFIED emissions of the corpus projects that use collect, unnest or
//! generate_series (copied in-crate from `baseline/corpus/inputs/project`); the oracle facts are
//! `tools/exec2/dump_route_facts.py` (191f0eed).

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{ExecutionLimits, ExecutionRequest, PostgresAccess};
use pietto_exec::_project::project_execution_nested::{
    admit_collection_route, request_collection_operations,
};
use pietto_exec::_project::project_postgres_source_assurance::_table_functions;
use pietto_exec::py::{
    ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact,
    PostgresAccessOrMySQLAccess,
};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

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

fn render(value: &Value) -> String {
    match value {
        Value::Str(_) => format!("{:?}", s(value)),
        Value::Null => "None".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(render).collect::<Vec<_>>().join(",")
        ),
        other => panic!("unexpected {other:?}"),
    }
}

fn request(artifact: &Artifact, route: &str) -> ExecutionRequest {
    use pietto_emit::py::ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification;
    let ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a project artifact")
    };
    let contract = pietto_results::_project::project_result_contract::build_result_contract(
        &base.arena,
        &Verification::ProjectSQLPlanVerification(base.request.verification.clone()),
        base.request.scalar_meaning.as_ref(),
    )
    .unwrap_or_else(|_| panic!("a result contract"));
    ExecutionRequest {
        artifact: artifact.clone(),
        contract: Some(contract),
        access: PostgresAccessOrMySQLAccess::PostgresAccess(Arc::new(PostgresAccess {
            host: String::new(),
            port: 0,
            database: String::new(),
            user: String::new(),
            password: String::new(),
            sslmode: String::new(),
            ca_file: None,
        })),
        limits: Arc::new(ExecutionLimits::default()),
        isolation: String::new(),
        source_requirement: None,
        binding: None,
        projection: None,
        output: None,
        mysql_deployment: None,
        route: route.to_owned(),
        postgres_adbc_deployment: None,
        postgres_deployment: None,
        proven: Default::default(),
    }
}

#[test]
fn route_facts_match_the_oracle() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let corpus = manifest.join("tests/fixtures/corpus/project");
    let data = std::fs::read_to_string(manifest.join("tests/fixtures/route_facts.jsonl"))
        .expect("fixture");
    let (mut cells, mut failures) = (0, Vec::new());
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project"));
        let family = project.rsplit('/').next().expect("family").to_owned();
        let Ok(context) =
            _prepare_emission_context(&corpus.join(&project), &"contract.json".into())
        else {
            panic!("{project}: no emission context")
        };
        let Value::Array(wants) = get(&record, "artifacts") else {
            panic!("artifacts")
        };
        for want in wants {
            let Value::Int(owner) = get(want, "owner") else {
                panic!("owner")
            };
            let owner: usize = owner.decimal_unlimited().parse().expect("owner");
            let Outcome::EmissionOutcome(outcome) = _emit_owner(
                &context,
                &context.owners[owner],
                &family,
                ProjectSQLLiteralPolicy::PreserveLiterals,
                false,
            ) else {
                panic!("{project} owner {owner}: not an emission outcome")
            };
            let artifact =
                Artifact::EmissionArtifact(outcome.artifact.clone().expect("a verified artifact"));
            let Value::Object(facts) = get(want, "facts") else {
                panic!("facts")
            };
            for (route, expected) in facts {
                let Key::Str(route) = route else {
                    panic!("route")
                };
                let request = request(&artifact, route.as_str().expect("UTF-8"));
                let operations: Vec<String> = request_collection_operations(&request)
                    .iter()
                    .map(|o| format!("{o:?}"))
                    .collect();
                let admitted = match admit_collection_route(&request) {
                    Ok(()) => "None".to_owned(),
                    Err(error) => format!("{:?}", format!("ExecutionError:{}", error.0)),
                };
                let got = format!(
                    "[[{}],{admitted},{}]",
                    operations.join(","),
                    _table_functions(Some(&request))
                );
                cells += 1;
                if got != render(expected) {
                    failures.push(format!(
                        "{project} owner {owner} {route:?}: {got} != {}",
                        render(expected)
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {cells}:\n{}",
        failures.len(),
        failures.join("\n")
    );
    println!("route facts oracle: {cells}/{cells} facts equal");
}
