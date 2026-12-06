//! Mirror of `pietto.cli_json` (`src/pietto/cli_json.py`, 202 lines; Pietto 191f0eed).
//!
//! The JSON-compatible dicts are [`pyvalue::json::Value`] objects in Python's insertion order.
//! A `str | Path` argument is [`StrOrPath`]; `str()` of it is [`source_path`].

use pietto_diag::errors::{Diagnostic, Severity, SourceLocation, StrOrPath, source_path};
use pietto_sql::sql::model::SqlArtifact;
use pyvalue::json::{DumpsOptions, Key, Value, dumps};
use pyvalue::{PyError, PyErrorKind, PyInt, PyStr};

/// py: `cli_json.py:18`
pub const _SCHEMA_VERSION: i64 = 1;

/// py: `cli_json.py:19`
pub const _CLI_ERROR_KINDS: &[&str] = &[
    "file_read",
    "output_path",
    "output_write",
    "usage",
    "unsupported_dialect",
];

/// py: `cli_json.py:28`
pub const _SEVERITIES: &[&str] = &["error", "warning", "info"];

/// py: `cli_json.py:32` — one handled CLI error that is separate from compiler diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CliError {
    pub kind: String,
    pub message: PyStr,
    /// `str(path)` of the `str | Path` the error was built with (its only reader serializes it).
    pub path: Option<PyStr>,
}

impl CliError {
    /// `CliError(kind, message, path)` with `__post_init__` (py line 39): `ValueError` for an
    /// unstable kind.
    ///
    /// # Errors
    /// `ValueError: Unsupported CLI error kind: <kind>`.
    pub fn new(
        kind: &str,
        message: impl Into<PyStr>,
        path: Option<StrOrPath<'_>>,
    ) -> Result<Self, PyError> {
        if !_CLI_ERROR_KINDS.contains(&kind) {
            return Err(PyError {
                kind: PyErrorKind::ValueError,
                message: format!("Unsupported CLI error kind: {kind}"),
            });
        }
        Ok(Self {
            kind: kind.to_owned(),
            message: message.into(),
            path: source_path(path),
        })
    }
}

/// py: `cli_json.py:47` — the requested SQL output path and whether it was written.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OutputStatus {
    /// `str(path)` of the `str | Path` it was built with.
    pub path: PyStr,
    pub written: bool,
}

impl OutputStatus {
    pub fn new(path: StrOrPath<'_>, written: bool) -> Self {
        Self {
            path: source_path(Some(path)).unwrap_or_default(),
            written,
        }
    }
}

/// A Python `str` value.
pub fn json_str(text: impl Into<PyStr>) -> Value {
    Value::Str(text.into())
}

/// A Python `str | None` value.
pub fn json_opt_str<T: Into<PyStr>>(text: Option<T>) -> Value {
    text.map_or(Value::Null, json_str)
}

/// A Python `int` value.
pub fn json_int(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

/// A Python `int | None` value.
pub fn json_opt_int(value: Option<i64>) -> Value {
    value.map_or(Value::Null, json_int)
}

/// A Python dict literal with `str` keys, in insertion order.
pub fn json_object<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    Value::Object(
        pairs
            .into_iter()
            .map(|(key, value)| (Key::Str(PyStr::from(key)), value))
            .collect(),
    )
}

/// py: `cli_json.py:54` — serialize one diagnostic using the stable JSON v1 field set.
pub fn diagnostic_to_json_dict(
    diagnostic: &Diagnostic,
    fallback_path: Option<StrOrPath<'_>>,
) -> Value {
    json_object([
        ("code", json_str(&diagnostic.code)),
        ("severity", json_str(_severity_value(diagnostic.severity))),
        ("message", json_str(&diagnostic.message)),
        (
            "location",
            _location_to_json_dict(Some(&*diagnostic.location), fallback_path),
        ),
        ("suggestion", json_opt_str(diagnostic.suggestion.as_ref())),
    ])
}

/// py: `cli_json.py:74` — serialize one handled CLI error without inventing a diagnostic code.
pub fn cli_error_to_json_dict(error: &CliError) -> Value {
    json_object([
        ("kind", json_str(&error.kind)),
        ("message", json_str(&error.message)),
        ("path", json_opt_str(error.path.as_ref())),
    ])
}

/// py: `cli_json.py:84` — serialize one SQL artifact without changing its SQL text.
pub fn artifact_to_json_dict(artifact: &SqlArtifact) -> Value {
    json_object([
        ("kind", json_str(artifact.kind.value())),
        ("name", json_str(&artifact.name)),
        ("sql", json_str(&artifact.sql)),
    ])
}

fn diagnostics_to_json(
    diagnostics: &[std::sync::Arc<Diagnostic>],
    path: Option<StrOrPath<'_>>,
) -> Value {
    Value::Array(
        diagnostics
            .iter()
            .map(|diagnostic| diagnostic_to_json_dict(diagnostic, path))
            .collect(),
    )
}

fn cli_errors_to_json(cli_errors: &[std::sync::Arc<CliError>]) -> Value {
    Value::Array(
        cli_errors
            .iter()
            .map(|error| cli_error_to_json_dict(error))
            .collect(),
    )
}

/// py: `cli_json.py:94` — build one complete JSON-compatible check result.
pub fn check_result_to_json_dict(
    path: Option<StrOrPath<'_>>,
    diagnostics: &[std::sync::Arc<Diagnostic>],
    cli_errors: &[std::sync::Arc<CliError>],
) -> Value {
    json_object([
        ("schema_version", json_int(_SCHEMA_VERSION)),
        ("command", json_str("check")),
        ("ok", Value::Bool(_result_is_ok(diagnostics, cli_errors))),
        ("path", json_opt_str(_path_text(path))),
        ("diagnostics", diagnostics_to_json(diagnostics, path)),
        ("cli_errors", cli_errors_to_json(cli_errors)),
    ])
}

/// py: `cli_json.py:115` — build one complete JSON-compatible emit-sql result.
pub fn emit_sql_result_to_json_dict(
    path: Option<StrOrPath<'_>>,
    dialect: Option<&PyStr>,
    diagnostics: &[std::sync::Arc<Diagnostic>],
    cli_errors: &[std::sync::Arc<CliError>],
    artifacts: &[std::sync::Arc<SqlArtifact>],
    output: Option<&OutputStatus>,
) -> Value {
    json_object([
        ("schema_version", json_int(_SCHEMA_VERSION)),
        ("command", json_str("emit-sql")),
        ("ok", Value::Bool(_result_is_ok(diagnostics, cli_errors))),
        ("path", json_opt_str(_path_text(path))),
        ("dialect", json_opt_str(dialect)),
        ("diagnostics", diagnostics_to_json(diagnostics, path)),
        ("cli_errors", cli_errors_to_json(cli_errors)),
        (
            "artifacts",
            Value::Array(
                artifacts
                    .iter()
                    .map(|artifact| artifact_to_json_dict(artifact))
                    .collect(),
            ),
        ),
        ("output", _output_to_json_dict(output)),
    ])
}

/// py: `cli_json.py:142` — render exactly one ASCII JSON document followed by one newline.
///
/// # Errors
/// What `json.dumps` raises (an int over 4300 digits, a non-finite float is written, nesting
/// past the encoder's depth).
pub fn render_json_document(document: &Value) -> Result<String, PyError> {
    let text = dumps(document, &DumpsOptions::default())?;
    let mut out = text
        .as_str()
        .expect("ensure_ascii output is ASCII")
        .to_owned();
    out.push('\n');
    Ok(out)
}

/// py: `cli_json.py:148` — serialize one optional source location without fabricating
/// coordinates.
pub fn _location_to_json_dict(
    location: Option<&SourceLocation>,
    fallback_path: Option<StrOrPath<'_>>,
) -> Value {
    let Some(location) = location else {
        return Value::Null;
    };
    let path = match &location.path {
        Some(path) => Some(path.clone()),
        None => _path_text(fallback_path),
    };
    json_object([
        ("path", json_opt_str(path)),
        ("line", json_int(location.line)),
        ("column", json_int(location.column)),
        ("end_line", json_opt_int(location.end_line)),
        ("end_column", json_opt_int(location.end_column)),
    ])
}

/// py: `cli_json.py:167` — serialize optional SQL output status.
pub fn _output_to_json_dict(output: Option<&OutputStatus>) -> Value {
    match output {
        None => Value::Null,
        Some(output) => json_object([
            ("path", json_str(&output.path)),
            ("written", Value::Bool(output.written)),
        ]),
    }
}

/// py: `cli_json.py:178` — compute JSON semantic success independently from process exit codes.
pub fn _result_is_ok(
    diagnostics: &[std::sync::Arc<Diagnostic>],
    cli_errors: &[std::sync::Arc<CliError>],
) -> bool {
    cli_errors.is_empty()
        && diagnostics
            .iter()
            .all(|diagnostic| _severity_value(diagnostic.severity) != Severity::Error.value())
}

/// py: `cli_json.py:190` — the stable lowercase severity string. Python also takes a `str` and
/// raises `ValueError` outside [`_SEVERITIES`]; a Rust [`Diagnostic`] always holds a [`Severity`],
/// whose values all belong to it.
pub fn _severity_value(severity: Severity) -> &'static str {
    severity.value()
}

/// py: `cli_json.py:199` — normalize an optional path for JSON-compatible output.
pub fn _path_text(path: Option<StrOrPath<'_>>) -> Option<PyStr> {
    source_path(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unstable_cli_error_kind_is_a_value_error() {
        let error = CliError::new("crash", "m", None).unwrap_err();
        assert_eq!(
            error.to_string(),
            "ValueError: Unsupported CLI error kind: crash"
        );
        let ok = CliError::new(
            "usage",
            "m",
            Some(StrOrPath::Path(&PyStr::from("a//b/./c"))),
        )
        .unwrap();
        // str(Path(...)): the oracle's PurePosixPath and PureWindowsPath.
        let path = if cfg!(windows) { r"a\b\c" } else { "a/b/c" };
        assert_eq!(ok.path.as_ref().and_then(PyStr::as_str), Some(path));
    }

    #[test]
    fn check_document_bytes() {
        let doc = check_result_to_json_dict(
            Some(StrOrPath::Str(&PyStr::from("x.pietto"))),
            &[],
            &[std::sync::Arc::new(
                CliError::new("file_read", "caf\u{e9} \u{1F600}", None).unwrap(),
            )],
        );
        assert_eq!(
            render_json_document(&doc).unwrap(),
            "{\"schema_version\": 1, \"command\": \"check\", \"ok\": false, \"path\": \"x.pietto\", \
             \"diagnostics\": [], \"cli_errors\": [{\"kind\": \"file_read\", \"message\": \
             \"caf\\u00e9 \\ud83d\\ude00\", \"path\": null}]}\n"
        );
    }
}
