//! Differential test of the project config validators of `_project/model.py` against
//! `tools/oracle-dumps/dump_model_validators.py` (`tests/fixtures/model_validators.jsonl`).

use std::sync::Arc;

use pietto_project_core::_project::model::{
    _is_valid_project_root_package_path, _require_project_nonblank_text, _require_project_position,
    ProjectCapabilityEnvironmentConfig, ProjectConfig, ProjectRootPackageActivation,
    ProjectSourceConfig,
};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pyvalue::json::{Key, Value};
use pyvalue::{PyError, PyStr};

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("an object")
    };
    &pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(name)))
        .expect(name)
        .1
}
fn text(value: &Value) -> String {
    let Value::Str(s) = value else {
        panic!("a str: {value:?}")
    };
    s.as_str().expect("utf-8").to_owned()
}
fn int(value: &Value) -> i64 {
    let Value::Int(i) = value else {
        panic!("an int")
    };
    i.decimal_unlimited().parse().expect("an i64")
}
fn flag(value: &Value) -> bool {
    matches!(value, Value::Bool(true))
}
fn unit(result: Result<(), PyError>) -> Value {
    match result {
        Ok(()) => Value::Null,
        Err(e) => Value::Str(PyStr::from(
            format!("{}: {}", e.kind.name(), e.message).as_str(),
        )),
    }
}

#[test]
fn oracle_validators() {
    let data = include_str!("fixtures/model_validators.jsonl");
    let (mut cases, mut bad) = (0, Vec::new());
    for line in data.lines() {
        let case =
            pyvalue::json_read::loads(&PyStr::from(line), &mut Default::default()).expect("json");
        let Value::Array(args) = field(&case, "args") else {
            panic!("args")
        };
        let got = match text(field(&case, "fn")).as_str() {
            "root_path" => Value::Bool(_is_valid_project_root_package_path(&text(&args[0]))),
            "nonblank" => unit(_require_project_nonblank_text(&text(&args[0]), "Label")),
            "position" => unit(_require_project_position(int(&args[0]), "Label")),
            "package" => unit(
                ProjectRootPackageActivation {
                    path: text(&args[0]),
                    namespace: text(&args[1]),
                    name: text(&args[2]),
                    version: text(&args[3]),
                    sha256: Some(text(&args[4])),
                }
                .__post_init__(),
            ),
            "config" => {
                let mode = ProjectCompilationMode::ALL
                    .iter()
                    .copied()
                    .find(|m| m.value() == text(&args[1]))
                    .expect("a mode");
                let config = ProjectConfig {
                    schema_version: int(&args[0]),
                    sources: flag(&args[2]).then(|| {
                        Arc::new(ProjectSourceConfig {
                            include_patterns: Vec::new(),
                            exclude_patterns: Vec::new(),
                        })
                    }),
                    compilation_mode: mode,
                    root_package: flag(&args[3]).then(|| {
                        Arc::new(ProjectRootPackageActivation {
                            path: ".".into(),
                            namespace: "n".into(),
                            name: "n".into(),
                            version: "1".into(),
                            sha256: Some("x".into()),
                        })
                    }),
                    capability_environment: flag(&args[4]).then(|| {
                        Arc::new(ProjectCapabilityEnvironmentConfig {
                            profiles: Vec::new(),
                            targets: Vec::new(),
                        })
                    }),
                    contracts: Default::default(),
                };
                unit(config.__post_init__())
            }
            other => panic!("unknown fn {other}"),
        };
        cases += 1;
        if &got != field(&case, "out") {
            bad.push(format!("{line} -> {got:?}"));
        }
    }
    assert!(bad.is_empty(), "{} of {cases} differ: {bad:#?}", bad.len());
    assert_eq!(cases, 257);
}
