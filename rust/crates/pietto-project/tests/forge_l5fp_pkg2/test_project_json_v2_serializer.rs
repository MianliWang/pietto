//! `tests/test_project_json_v2_serializer.py`: the project JSON v2 check document.
//!
//! Python also serializes a `ProjectDiscoveryResult`; the Rust serializer takes only a
//! `ProjectParseCheckResult` (type-enforced, INDEX Q1), so a discovery failure is the parse check
//! result that carries its root, configuration path and errors and no inputs. Python compares the
//! document as a dict; here its rendering is compared byte for byte with Python's `json.dumps` of
//! the same dict (key order included).

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_project::_project::json_v2::{
    project_check_result_to_json_dict, render_project_json_document,
};
use pietto_project_core::_project::model::{
    ProjectConfigPath, ProjectDiscoveryError, ProjectDiscoveryErrorKind, ProjectInput,
    ProjectParseCheckResult, ProjectRoot,
};
use pietto_project_core::_project::module_carrier::ProjectCompilationMode;
use pyvalue::PyStr;

fn result(
    root: Option<&str>,
    config_path: Option<&str>,
    inputs: &[(&str, &str)],
    errors: Vec<Arc<ProjectDiscoveryError>>,
    diagnostics: Vec<Arc<Diagnostic>>,
) -> Arc<ProjectParseCheckResult> {
    Arc::new(ProjectParseCheckResult {
        root: root.map(|path| {
            Arc::new(ProjectRoot {
                path: PyStr::from(path),
            })
        }),
        config_path: config_path.map(|path| {
            Arc::new(ProjectConfigPath {
                path: path.to_owned(),
            })
        }),
        inputs: inputs
            .iter()
            .map(|(path, status)| {
                Arc::new(ProjectInput {
                    path: PyStr::from(*path),
                    status: (*status).to_owned(),
                })
            })
            .collect(),
        errors,
        diagnostics,
        parsed_inputs: Vec::new(),
        compilation_mode: ProjectCompilationMode::LegacyFlat,
        modules: Vec::new(),
        pinned_root: None,
        selected_input_index: None,
        trusted_source_snapshots: Vec::new(),
        module_diagnostic_facts: None,
        package_compilation: None,
    })
}

fn diagnostic(code: &str, message: &str, path: &str, line: i64, column: i64) -> Arc<Diagnostic> {
    Arc::new(Diagnostic {
        code: code.to_owned(),
        severity: Severity::Error,
        message: PyStr::from(message),
        location: Arc::new(SourceLocation {
            path: Some(PyStr::from(path)),
            line,
            column,
            end_line: None,
            end_column: None,
        }),
        suggestion: None,
        fixes: Vec::new(),
        related: Vec::new(),
    })
}

fn error(
    kind: ProjectDiscoveryErrorKind,
    message: &str,
    path: Option<&str>,
) -> Arc<ProjectDiscoveryError> {
    Arc::new(ProjectDiscoveryError {
        kind,
        message: message.to_owned(),
        path: path.map(PyStr::from),
    })
}

fn rendered(result: &Arc<ProjectParseCheckResult>, semantic: &[Arc<Diagnostic>]) -> String {
    render_project_json_document(&project_check_result_to_json_dict(
        result,
        semantic,
        &IndexMap::new(),
    ))
}

/// tests/test_project_json_v2_serializer.py::test_project_json_v2_success_shape_and_rendering_are_locked
#[test]
fn test_project_json_v2_success_shape_and_rendering_are_locked() {
    let result = result(
        Some("."),
        Some("pietto.toml"),
        &[
            ("models/users.pietto", "parsed"),
            ("reports/broken.pietto", "error"),
        ],
        Vec::new(),
        vec![diagnostic(
            "PIE-P1000",
            "mismatched input",
            "reports/broken.pietto",
            1,
            7,
        )],
    );
    let text = rendered(&result, &[]);
    assert_eq!(
        text,
        concat!(
            r#"{"schema_version": 2, "command": "check", "mode": "project", "ok": false, "project": {"root": ".", "config_path": "pietto.toml"}, "inputs": [{"path": "models/users.pietto", "kind": "source", "status": "parsed"}, {"path": "reports/broken.pietto", "kind": "source", "status": "error"}], "diagnostics": [{"code": "PIE-P1000", "severity": "error", "message": "mismatched input", "location": {"path": "reports/broken.pietto", "line": 1, "column": 7, "end_line": null, "end_column": null}, "suggestion": null, "related_locations": []}], "cli_errors": [], "result": {"check": {"files_total": 2, "files_ok": 1, "files_with_errors": 1}}}"#,
            "\n"
        )
    );
    assert!(text.ends_with('\n') && !text.ends_with("\n\n"));
}

/// tests/test_project_json_v2_serializer.py::test_project_json_v2_appends_semantic_diagnostics_without_shape_change
#[test]
fn test_project_json_v2_appends_semantic_diagnostics_without_shape_change() {
    let result = result(
        Some("."),
        Some("pietto.toml"),
        &[("models/users.pietto", "parsed")],
        Vec::new(),
        Vec::new(),
    );
    let semantic = [diagnostic(
        "PIE-S2301",
        "Unknown relation: missing",
        "models/users.pietto",
        2,
        5,
    )];
    assert_eq!(
        rendered(&result, &semantic),
        concat!(
            r#"{"schema_version": 2, "command": "check", "mode": "project", "ok": false, "project": {"root": ".", "config_path": "pietto.toml"}, "inputs": [{"path": "models/users.pietto", "kind": "source", "status": "parsed"}], "diagnostics": [{"code": "PIE-S2301", "severity": "error", "message": "Unknown relation: missing", "location": {"path": "models/users.pietto", "line": 2, "column": 5, "end_line": null, "end_column": null}, "suggestion": null, "related_locations": []}], "cli_errors": [], "result": {"check": {"files_total": 1, "files_ok": 0, "files_with_errors": 1}}}"#,
            "\n"
        )
    );
}

/// tests/test_project_json_v2_serializer.py::test_project_json_v2_root_failure_uses_nullable_project_identity
#[test]
fn test_project_json_v2_root_failure_uses_nullable_project_identity() {
    let result = result(
        None,
        None,
        &[],
        vec![error(
            ProjectDiscoveryErrorKind::ProjectRoot,
            "Project root must be an existing directory.",
            None,
        )],
        Vec::new(),
    );
    assert_eq!(
        rendered(&result, &[]),
        concat!(
            r#"{"schema_version": 2, "command": "check", "mode": "project", "ok": false, "project": {"root": null, "config_path": null}, "inputs": [], "diagnostics": [], "cli_errors": [{"kind": "project_root", "message": "Project root must be an existing directory.", "path": null}], "result": {"check": {"files_total": 0, "files_ok": 0, "files_with_errors": 0}}}"#,
            "\n"
        )
    );
}

/// tests/test_project_json_v2_serializer.py::test_project_json_v2_config_failure_keeps_attributable_config_path
#[test]
fn test_project_json_v2_config_failure_keeps_attributable_config_path() {
    for message in [
        "Project configuration file is required.",
        "Project configuration path must be a regular file.",
    ] {
        let result = result(
            Some("."),
            Some("pietto.toml"),
            &[],
            vec![error(
                ProjectDiscoveryErrorKind::ConfigRead,
                message,
                Some("pietto.toml"),
            )],
            Vec::new(),
        );
        let expected = r#"{"schema_version": 2, "command": "check", "mode": "project", "ok": false, "project": {"root": ".", "config_path": "pietto.toml"}, "inputs": [], "diagnostics": [], "cli_errors": [{"kind": "config_read", "message": "MSG", "path": "pietto.toml"}], "result": {"check": {"files_total": 0, "files_ok": 0, "files_with_errors": 0}}}"#
            .replace("MSG", message);
        assert_eq!(rendered(&result, &[]), expected + "\n");
    }
}

/// tests/test_project_json_v2_serializer.py::test_project_json_v2_fails_closed_for_non_parse_discovery_inputs
///
/// Type-enforced (INDEX Q1): the refusal is for a `ProjectDiscoveryResult` that carries inputs,
/// and `project_check_result_to_json_dict` takes only `&Arc<ProjectParseCheckResult>`. The test
/// keeps the runtime part the Rust serializer has: an input status no JSON v2 document reports,
/// in a result without errors, is refused (Python's `ValueError`, a panic here).
#[test]
#[should_panic(expected = "project input status is not JSON-reportable: selected")]
fn test_project_json_v2_fails_closed_for_non_parse_discovery_inputs() {
    let result = result(
        Some("."),
        Some("pietto.toml"),
        &[("models/users.pietto", "selected")],
        Vec::new(),
        Vec::new(),
    );
    let _ = rendered(&result, &[]);
}
