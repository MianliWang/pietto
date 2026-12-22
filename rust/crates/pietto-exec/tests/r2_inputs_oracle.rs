//! `retained_requirements` against the oracle over every VERIFIED PostgreSQL/MySQL emission of
//! the projects in pietto-emit's `verification_mutants.jsonl`; the declarations, their variants
//! and the oracle facts are `tools/exec2/dump_r2_inputs.py` (191f0eed).
//! The MySQL statements of eight input projects that read a relation that MySQL stores twice, which
//! round 4 of lane marker refused, are dropped from the fixtures by hand; five of them now read a
//! copy of the relation for each read, which these oracle facts do not hold.

use std::collections::HashMap;
use std::path::PathBuf;

use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_public_r2_proposal::{R2SourceInput, retained_requirements};
use pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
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
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(render).collect::<Vec<_>>().join(",")
        ),
        other => panic!("unexpected {other:?}"),
    }
}

/// The dump's VARIANTS, applied to the first declaration.
fn variant(key: &str, input: &mut R2SourceInput) {
    let tokens = |n: usize| (0..n).map(|i| format!("t{i}")).collect::<Vec<_>>();
    match key {
        "valid" => {}
        "no_tokens" => input.token_columns = Vec::new(),
        "dup_tokens" => input.token_columns = vec!["tok".into(), "tok".into()],
        "many_tokens" => input.token_columns = tokens(17),
        "sixteen_tokens" => input.token_columns = tokens(16),
        "bad_token" => input.token_columns = vec!["a b".into()],
        "quote_token" => input.token_columns = vec!["a\"b".into()],
        "long_token" => input.token_columns = vec!["x".repeat(64)],
        "bad_registry" => input.registry_name = "re\0g".into(),
        "empty_registry" => input.registry_namespace = String::new(),
        "empty_provider" => input.provider = String::new(),
        "nul_role" => input.role = "ro\0le".into(),
        "empty_guarantee" => input.provider_guarantee = String::new(),
        "empty_definition" => input.definition = String::new(),
        "wrong_name" => input.name = "zz_not_a_source".into(),
        "wrong_namespace" => input.namespace = "zz_ns".into(),
        other => panic!("unknown variant {other}"),
    }
}

fn fact(artifact: &Artifact, inputs: &[R2SourceInput]) -> String {
    match retained_requirements(artifact, inputs) {
        Ok(requirements) => {
            let mut text = String::from("[\"ok\"");
            for r in requirements {
                let tokens: Vec<String> =
                    r.token_columns.iter().map(|t| format!("{t:?}")).collect();
                text.push_str(&format!(
                    ",[{:?},{:?},{:?},[{}]]",
                    r.source.namespace,
                    r.source.name,
                    r.provider,
                    tokens.join(",")
                ));
            }
            text + "]"
        }
        Err(error) => format!("[\"raise\",{:?},{:?}]", error.class, error.message),
    }
}

#[test]
fn retained_requirements_match_the_oracle() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let projects: HashMap<String, Value> = std::fs::read_to_string(
        manifest.join("../pietto-emit/tests/fixtures/verification_mutants.jsonl"),
    )
    .expect("projects")
    .lines()
    .map(|line| {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        (s(get(&record, "project")), record)
    })
    .collect();
    let data =
        std::fs::read_to_string(manifest.join("tests/fixtures/r2_inputs.jsonl")).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("r2_inputs");
    let _ = std::fs::remove_dir_all(&base);
    let (mut cells, mut failures) = (0, Vec::new());
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project"));
        let source = &projects[&project];
        let root = base.join(number.to_string());
        let Value::Object(files) = get(source, "files") else {
            panic!("files")
        };
        for (name, text) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, s(text)).expect("file");
        }
        let family = s(get(source, "family"));
        let policy = match s(get(source, "policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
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
            let Outcome::EmissionOutcome(outcome) =
                _emit_owner(&context, &context.owners[owner], &family, policy, false)
            else {
                panic!("{project} owner {owner}: not an emission outcome")
            };
            let artifact =
                Artifact::EmissionArtifact(outcome.artifact.clone().expect("a verified artifact"));
            let valid: Vec<R2SourceInput> = artifact
                .fields()
                .sources()
                .iter()
                .map(|s| R2SourceInput {
                    namespace: s.namespace.clone(),
                    name: s.name.clone(),
                    provider: "pietto-test".into(),
                    version: "1".into(),
                    revision: "r1".into(),
                    registry_namespace: "registry".into(),
                    registry_name: "tokens".into(),
                    definition: "SELECT 1".into(),
                    token_columns: vec!["tok".into()],
                    role: "primary".into(),
                    provider_guarantee: "exact".into(),
                })
                .collect();
            let Value::Object(facts) = get(want, "facts") else {
                panic!("facts")
            };
            for (key, expected) in facts {
                let Key::Str(key) = key else { panic!("key") };
                let key = key.as_str().expect("UTF-8");
                let inputs: Vec<R2SourceInput> = match key {
                    "reversed" => valid.iter().rev().cloned().collect(),
                    "dropped" => valid[..valid.len().saturating_sub(1)].to_vec(),
                    "extra" => valid.iter().chain(valid.first()).cloned().collect(),
                    _ => {
                        let mut inputs = valid.clone();
                        if let Some(first) = inputs.first_mut() {
                            variant(key, first);
                        }
                        inputs
                    }
                };
                cells += 1;
                let got = fact(&artifact, &inputs);
                if got != render(expected) {
                    failures.push(format!(
                        "{project} owner {owner} {key}: {got} != {}",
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
    println!("r2 inputs oracle: {cells}/{cells} facts equal");
}
