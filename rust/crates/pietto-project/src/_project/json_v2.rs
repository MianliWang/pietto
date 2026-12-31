//! Mirror of `pietto._project.json_v2` (`src/pietto/_project/json_v2.py`, 201 lines; Pietto 191f0eed).
//!
//! Only a `ProjectParseCheckResult` reaches these serializers (the CLI's one caller), so the
//! `ProjectDiscoveryResult` branches are left out. Documents are `pyvalue` JSON values.

use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pietto_cli_text::cli_json::{
    _location_to_json_dict, diagnostic_to_json_dict, json_int, json_object, json_opt_str, json_str,
    render_json_document,
};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_project_core::_project::model::{
    ProjectDiscoveryError, ProjectInput, ProjectParseCheckResult,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

use crate::py::ProjectParseCheckResultOrProjectSemanticResult;

/// py: `_project/json_v2.py:20`
pub type RelatedLocations = IndexMap<Arc<Diagnostic>, Vec<Arc<SourceLocation>>>;

/// py: `_project/json_v2.py:22`
pub const _PROJECT_JSON_V2_VERSION: i64 = 2;

/// py: `_project/json_v2.py:23`
pub const _COMMAND: &str = "check";

/// py: `_project/json_v2.py:24`
pub const _MODE: &str = "project";

/// py: `_project/json_v2.py:25`
pub const _JSON_INPUT_KIND: &str = "source";

/// py: `_project/json_v2.py:26`
pub const _JSON_INPUT_STATUSES: &[&str] = &["parsed", "error"];

/// py: `_project/json_v2.py:29`: one project JSON v2 check result.
///
/// # Panics
/// Python's `ValueError` for an input status no JSON v2 document reports, in a result without
/// errors.
pub fn project_check_result_to_json_dict(
    result: &Arc<ProjectParseCheckResult>,
    semantic_diagnostics: &[Arc<Diagnostic>],
    related_locations: &RelatedLocations,
) -> Value {
    let inputs = _inputs_to_json_list(result);
    let diagnostics = _diagnostics_to_json_list(result, semantic_diagnostics, related_locations);
    let counters = _check_counters(&inputs, &diagnostics);
    json_object([
        ("schema_version", json_int(_PROJECT_JSON_V2_VERSION)),
        ("command", json_str(_COMMAND)),
        ("mode", json_str(_MODE)),
        (
            "ok",
            Value::Bool(result.ok() && !_has_error_diagnostics(semantic_diagnostics)),
        ),
        ("project", _project_to_json_dict(result)),
        ("inputs", Value::Array(inputs)),
        ("diagnostics", Value::Array(diagnostics)),
        (
            "cli_errors",
            Value::Array(
                result
                    .errors
                    .iter()
                    .map(|error| _cli_error_to_json_dict(error))
                    .collect(),
            ),
        ),
        ("result", json_object([("check", counters)])),
    ])
}

/// py: `_project/json_v2.py:63`: the related locations the explicit-module graph, binding and
/// resolution owners computed for each diagnostic they emitted, in their order.
pub fn module_related_locations(
    result: &ProjectParseCheckResultOrProjectSemanticResult,
) -> RelatedLocations {
    type Pair<'a> = (Option<&'a Arc<Diagnostic>>, &'a [Arc<SourceLocation>]);
    let mut pairs: Vec<Pair<'_>> = Vec::new();
    let facts = match result {
        ProjectParseCheckResultOrProjectSemanticResult::ProjectParseCheckResult(parsed) => {
            &parsed.module_diagnostic_facts
        }
        ProjectParseCheckResultOrProjectSemanticResult::ProjectSemanticResult(semantic) => {
            &semantic.module_diagnostic_facts
        }
    };
    if let Some(facts) = facts {
        pairs.extend(
            facts
                .facts
                .iter()
                .map(|fact| (Some(&fact.diagnostic), fact.related_locations.as_slice())),
        );
    }
    if let ProjectParseCheckResultOrProjectSemanticResult::ProjectSemanticResult(semantic) = result
    {
        if let Some(resolutions) = &semantic.module_type_source_resolutions {
            pairs.extend(resolutions.issues.iter().map(|issue| {
                (
                    issue.diagnostic.as_ref(),
                    issue.related_locations.as_slice(),
                )
            }));
        }
        if let Some(resolutions) = &semantic.module_relation_resolutions {
            pairs.extend(resolutions.issues.iter().map(|issue| {
                (
                    issue.diagnostic.as_ref(),
                    issue.related_locations.as_slice(),
                )
            }));
        }
    }
    let mut related = RelatedLocations::new();
    for (diagnostic, locations) in pairs {
        let Some(diagnostic) = diagnostic.filter(|_| !locations.is_empty()) else {
            continue;
        };
        let merged: IndexSet<Arc<SourceLocation>> = related
            .get(diagnostic)
            .into_iter()
            .flatten()
            .chain(locations)
            .cloned()
            .collect();
        related.insert(Arc::clone(diagnostic), merged.into_iter().collect());
    }
    related
}

/// py: `_project/json_v2.py:94`: exactly one ASCII project JSON v2 document plus one newline.
///
/// # Panics
/// What `json.dumps` raises, which a check document never holds.
pub fn render_project_json_document(document: &Value) -> String {
    render_json_document(document).unwrap_or_else(|error| panic!("{error}"))
}

/// py: `_project/json_v2.py:100`
pub fn _project_to_json_dict(result: &ProjectParseCheckResult) -> Value {
    json_object([
        (
            "root",
            json_opt_str(result.root.as_ref().map(|root| &root.path)),
        ),
        (
            "config_path",
            json_opt_str(
                result
                    .config_path
                    .as_ref()
                    .map(|config| config.path.as_str()),
            ),
        ),
    ])
}

/// py: `_project/json_v2.py:111`
///
/// # Panics
/// As [`project_check_result_to_json_dict`].
pub fn _inputs_to_json_list(result: &ProjectParseCheckResult) -> Vec<Value> {
    let mut inputs = Vec::with_capacity(result.inputs.len());
    for project_input in &result.inputs {
        if !_JSON_INPUT_STATUSES.contains(&project_input.status.as_str()) {
            assert!(
                !result.errors.is_empty(),
                "ValueError: project input status is not JSON-reportable: {}",
                project_input.status
            );
            return Vec::new();
        }
        inputs.push(_input_to_json_dict(project_input));
    }
    inputs
}

/// py: `_project/json_v2.py:133`
pub fn _input_to_json_dict(project_input: &ProjectInput) -> Value {
    json_object([
        ("path", json_str(&project_input.path)),
        ("kind", json_str(_JSON_INPUT_KIND)),
        ("status", json_str(&project_input.status)),
    ])
}

/// py: `_project/json_v2.py:141`. `related_locations` are those of the semantic pass.
pub fn _diagnostics_to_json_list(
    result: &Arc<ProjectParseCheckResult>,
    semantic_diagnostics: &[Arc<Diagnostic>],
    related_locations: &RelatedLocations,
) -> Vec<Value> {
    // A check that stops before semantics carries its module facts.
    let mut related = module_related_locations(
        &ProjectParseCheckResultOrProjectSemanticResult::ProjectParseCheckResult(Arc::clone(
            result,
        )),
    );
    for (diagnostic, locations) in related_locations {
        related.insert(Arc::clone(diagnostic), locations.clone());
    }
    result
        .diagnostics
        .iter()
        .chain(semantic_diagnostics)
        .map(|diagnostic| {
            _diagnostic_to_json_dict(
                diagnostic,
                (related.get(diagnostic)).unwrap_or(&diagnostic.related),
            )
        })
        .collect()
}

/// py: `_project/json_v2.py:155`
pub fn _has_error_diagnostics(diagnostics: &[Arc<Diagnostic>]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
}

/// py: `_project/json_v2.py:159`
pub fn _diagnostic_to_json_dict(
    diagnostic: &Diagnostic,
    related_locations: &[Arc<SourceLocation>],
) -> Value {
    let Value::Object(mut fields) = diagnostic_to_json_dict(diagnostic, None) else {
        unreachable!("a diagnostic is a JSON object")
    };
    fields.push((
        Key::Str(PyStr::from("related_locations")),
        Value::Array(
            related_locations
                .iter()
                .map(|location| {
                    json_object([
                        ("message", Value::Null),
                        ("location", _location_to_json_dict(Some(location), None)),
                    ])
                })
                .collect(),
        ),
    ));
    Value::Object(fields)
}

/// `object[name]` of a JSON object this module built.
fn field<'v>(object: &'v Value, name: &str) -> &'v Value {
    let Value::Object(fields) = object else {
        unreachable!("a JSON v2 entry is an object")
    };
    let name = Key::Str(PyStr::from(name));
    fields
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
        .expect("a JSON v2 entry holds the field")
}

/// py: `_project/json_v2.py:171`: count the inputs with an error: a failed parse or read, or the
/// primary location of any error diagnostic, parse or semantic.
pub fn _check_counters(inputs: &[Value], diagnostics: &[Value]) -> Value {
    let error = json_str("error");
    let error_paths: Vec<&Value> = diagnostics
        .iter()
        .filter(|diagnostic| *field(diagnostic, "severity") == error)
        .filter_map(|diagnostic| match field(diagnostic, "location") {
            location @ Value::Object(_) => Some(field(location, "path")),
            _ => None,
        })
        .collect();
    let files_with_errors = inputs
        .iter()
        .filter(|input| {
            *field(input, "status") == error || error_paths.contains(&field(input, "path"))
        })
        .count();
    let count = |n: usize| json_int(i64::try_from(n).expect("a count"));
    json_object([
        ("files_total", count(inputs.len())),
        ("files_ok", count(inputs.len() - files_with_errors)),
        ("files_with_errors", count(files_with_errors)),
    ])
}

/// py: `_project/json_v2.py:196`
pub fn _cli_error_to_json_dict(error: &ProjectDiscoveryError) -> Value {
    json_object([
        ("kind", json_str(error.kind.value())),
        ("message", json_str(&error.message)),
        ("path", json_opt_str(error.path.as_ref())),
    ])
}
