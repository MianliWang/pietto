//! `tests/test_cli_json.py` (base `c32efdd`).

use std::sync::Arc;

use pietto_cli_text::cli_json::{CliError, check_result_to_json_dict};
use pietto_diag::errors::{Diagnostic, Severity, SourceLocation, StrOrPath};
use pyvalue::PyStr;
use pyvalue::json::Value;

/// `_diagnostic(severity=severity, path=None)`.
fn diagnostic(severity: Severity) -> Arc<Diagnostic> {
    let location = SourceLocation::new(None, 2, 12, None, None);
    Arc::new(Diagnostic::new(
        "PIE-S2005",
        severity,
        "Implicit nullability",
        Arc::new(location),
        None,
    ))
}

/// `result["ok"]` of one serialized check result.
fn ok(document: &Value) -> &Value {
    let Value::Object(pairs) = document else {
        panic!("{document:?}")
    };
    let key = pyvalue::json::Key::Str(PyStr::from("ok"));
    &pairs.iter().find(|(k, _)| *k == key).expect("ok").1
}

/// tests/test_cli_json.py::test_check_result_ok_is_computed_from_diagnostics_and_cli_errors
#[test]
fn test_check_result_ok_is_computed_from_diagnostics_and_cli_errors() {
    let warning = diagnostic(Severity::Warning);
    let error = diagnostic(Severity::Error);
    let cli_error = Arc::new(CliError::new("file_read", "not found", None).expect("a stable kind"));
    let example = PyStr::from("example.pietto");
    let path = || Some(StrOrPath::Str(&example));

    assert_eq!(
        ok(&check_result_to_json_dict(None, &[], &[])),
        &Value::Bool(true)
    );
    assert_eq!(
        ok(&check_result_to_json_dict(path(), &[warning], &[])),
        &Value::Bool(true)
    );
    assert_eq!(
        ok(&check_result_to_json_dict(path(), &[error], &[])),
        &Value::Bool(false)
    );
    assert_eq!(
        ok(&check_result_to_json_dict(None, &[], &[cli_error])),
        &Value::Bool(false)
    );
}
