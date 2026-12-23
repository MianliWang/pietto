//! The recorded worlds of pietto-emit's `forge_l5fp_emit2` fixture, emitted through the CLI's
//! owner path (`_prepare_emission_context`, `_emit_owner`: `build_case`'s pipeline), and the
//! compiled round trip.
//! The fixtures' MySQL texts carry the statement's optimizer hint, added by hand.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::_project::project_compiled_loading::load_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_sql_emission::{
    EmissionOutcome, serialize_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_exec::py::{ArtifactFields, EmissionArtifactOrCompiledEmissionArtifact as Artifact};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::module_catalog::occ_def_name;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

use crate::forge::{project, supported};

/// One recorded `build_case` call.
pub struct Record {
    pub files: Vec<(String, String)>,
    pub contract: String,
    pub policy: String,
}

pub fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    (pairs.iter())
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("no {name}"))
}

pub fn text(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn json(path: PathBuf) -> Vec<Value> {
    let data = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    (data.lines())
        .filter(|line| !line.is_empty())
        .map(|line| loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON"))
        .collect()
}

/// The recorded calls of `tests/<file>.py::<function>`, grouped by case id (`[...]`, or empty)
/// in recording order.
pub fn cases(file: &str, function: &str) -> Vec<(String, Vec<Record>)> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../pietto-emit/tests/fixtures/forge_l5fp_emit2.jsonl");
    let node = format!("tests/{file}.py::{function}");
    let mut groups: Vec<(String, Vec<Record>)> = Vec::new();
    for record in json(path) {
        let test = text(field(&record, "test"));
        let Some(id) = test.strip_prefix(&node) else {
            continue;
        };
        if !(id.is_empty() || id.starts_with('[')) {
            continue;
        }
        let Value::Object(files) = field(&record, "files") else {
            panic!("files")
        };
        let record = Record {
            files: (files.iter())
                .map(|(name, body)| {
                    let Key::Str(name) = name else { panic!("name") };
                    (name.as_str().expect("UTF-8").to_owned(), text(body))
                })
                .collect(),
            contract: text(field(&record, "contract")),
            policy: text(field(&record, "policy")),
        };
        match groups.iter_mut().find(|(seen, _)| seen == id) {
            Some((_, calls)) => calls.push(record),
            None => groups.push((id.to_owned(), vec![record])),
        }
    }
    assert!(!groups.is_empty(), "no recorded call of {node}");
    groups
}

/// `tests/fixtures/forge_l5fp_emit2_expected.json[table][key]`.
pub fn expected(table: &str, key: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/forge_l5fp_emit2_expected.json");
    let data = std::fs::read_to_string(&path).expect("expected tables");
    let all = loads(&PyStr::from(data.as_str()), &mut Hooks::default()).expect("JSON");
    field(field(&all, table), key).clone()
}

/// `build_case`: the owner named `result` emitted under the record's contract and policy.
pub fn emit(record: &Record) -> Arc<EmissionOutcome> {
    let mut files: Vec<(&str, &str)> = (record.files.iter())
        .map(|(name, body)| (name.as_str(), body.as_str()))
        .collect();
    files.push(("contract.json", record.contract.as_str()));
    let root = project(&files);
    let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
        panic!("no emission context")
    };
    let owners: Vec<_> = (context.owners.iter())
        .filter(|o| occ_def_name(&context.ast, &o.definition) == Some("result"))
        .collect();
    assert_eq!(owners.len(), 1, "probe selection is not unique");
    let family = if record
        .contract
        .replace(' ', "")
        .contains(r#""family":"mysql""#)
    {
        "mysql"
    } else {
        "postgres"
    };
    let policy = match record.policy.as_str() {
        "preserve_literals" => ProjectSQLLiteralPolicy::PreserveLiterals,
        "bind_safe_literals" => ProjectSQLLiteralPolicy::BindSafeLiterals,
        other => panic!("policy {other}"),
    };
    let Outcome::EmissionOutcome(outcome) = _emit_owner(&context, owners[0], family, policy, false)
    else {
        panic!("not an emission outcome")
    };
    let _ = std::fs::remove_dir_all(&root);
    outcome
}

/// `json.loads(serialize_project_sql_emission(outcome))`.
pub fn document(outcome: &Arc<EmissionOutcome>) -> Value {
    let bytes = serialize_project_sql_emission(outcome).expect("serialized");
    let text = std::str::from_utf8(&bytes).expect("UTF-8");
    loads(&PyStr::from(text), &mut Hooks::default()).expect("document")
}

/// `{column["label"]: column for column in document["columns"]}` in column order.
pub fn columns(document: &Value) -> Vec<(String, Value)> {
    let Value::Array(columns) = field(document, "columns") else {
        panic!("columns")
    };
    (columns.iter())
        .map(|column| (text(field(column, "label")), column.clone()))
        .collect()
}

/// `artifact.rendered.sql` of a live or compiled artifact.
pub fn sql_of(artifact: &Artifact) -> Vec<u8> {
    match artifact.fields() {
        ArtifactFields::Project(base) => base.rendered.sql.clone(),
        ArtifactFields::Compiled(base) => base.rendered.sql.clone(),
    }
}

/// `build_compiled(artifact)` then `load_compiled(built.payload, expected_pin=built.pin,
/// accepted_producer=built.producer, accepted_compatibility=built.compatibility)`.
pub fn round_trip(artifact: &Artifact) -> Arc<CompiledProjectInput> {
    let ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a live artifact")
    };
    let check = || Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl));
    let built = build_compiled(
        &base.arena,
        base,
        None,
        None,
        &ExecArtifactPortImpl,
        supported(),
        check(),
    )
    .unwrap_or_else(|_| panic!("build_compiled"));
    load_compiled(
        &built.payload,
        &built.pin,
        &built.producer,
        &built.compatibility,
        &supported(),
        check(),
        &ExecArtifactPortImpl,
    )
    .unwrap_or_else(|_| panic!("load_compiled"))
}
