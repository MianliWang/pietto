//! `tests/test_cli_check_json.py` (base `c32efdd`), lane l5fp-front2.

use std::sync::Arc;

use pietto_diag::errors::{Diagnostic, Severity, SourceLocation};
use pietto_syntax::parser_api::{ParseResult, ReadError};
use pyvalue::PyStr;

use super::{PARSE, SEMANTIC, json, run, s, scratch, stand_in_parse, stand_in_semantic, write};
use crate::cli::_escape_cli_text;

/// `Diagnostic(code, severity, message, SourceLocation(path=None, line, column))`.
pub(crate) fn located(
    code: &str,
    severity: Severity,
    message: &str,
    line: i64,
    column: i64,
) -> Arc<Diagnostic> {
    let location = SourceLocation::new(None, line, column, None, None);
    Arc::new(Diagnostic::new(
        code,
        severity,
        message,
        Arc::new(location),
        None,
    ))
}

/// `ParseResult(ast=None, diagnostics=(diagnostic,))`.
pub(crate) fn no_ast(diagnostic: Arc<Diagnostic>) -> ParseResult {
    ParseResult {
        changes: Vec::new(),
        ast: None,
        nodes: pietto_ast::ast_nodes::Ast::new(),
        diagnostics: vec![diagnostic],
        source: None,
    }
}

/// tests/test_cli_check_json.py::test_check_json_directory_input_reported_as_permission_error_is_a_directory
#[test]
fn test_check_json_directory_input_reported_as_permission_error_is_a_directory() {
    let directory = scratch().join("models");
    std::fs::create_dir(&directory).expect("a directory");
    // The Windows C runtime reports opening a directory as EACCES (ERROR_ACCESS_DENIED).
    let eacces = if cfg!(windows) { 5 } else { 13 };
    stand_in_parse(Err(ReadError::Os(std::io::Error::from_raw_os_error(
        eacces,
    ))));
    let result = run(&["check", s(&directory), "--format", "json"]);
    assert_eq!(result.code, 2, "{result:?}");
    assert_eq!(
        result.json()["cli_errors"],
        json!([{"kind": "file_read", "message": "Is a directory (errno 13)", "path": s(&directory)}])
    );
    assert_eq!(result.stages, PARSE);
}

/// tests/test_cli_check_json.py::test_check_json_uses_raw_fields_and_json_encoding
#[test]
fn test_check_json_uses_raw_fields_and_json_encoding() {
    let path = scratch().join("line\nesc\x1bdel\x7fsnow\u{96ea}.pietto");
    let message = "quote\" slash\\ line\nesc\x1bnul\x00del\x7fsnow\u{96ea}";
    stand_in_parse(Ok(no_ast(located(
        "PIE-S2002",
        Severity::Error,
        message,
        1,
        2,
    ))));
    let result = run(&["check", s(&path), "--format", "json"]);
    assert_eq!(result.code, 1, "{result:?}");
    for raw in ['\x1b', '\x00', '\x7f', '\u{96ea}'] {
        assert!(!result.out.contains(raw), "{raw:?} in {}", result.out);
    }
    let document = result.json();
    assert_eq!(document["path"], s(&path));
    assert_eq!(document["diagnostics"][0]["message"], message);
    assert_eq!(document["diagnostics"][0]["location"]["path"], s(&path));
}

/// tests/test_cli_check_json.py::test_check_json_stops_before_ir_and_sql
#[test]
fn test_check_json_stops_before_ir_and_sql() {
    let path = write(&scratch(), "valid.pietto", "");
    let result = run(&["check", s(&path), "--format", "json"]);
    assert_eq!(result.code, 0, "{result:?}");
    assert_eq!(result.json()["ok"], true);
    assert_eq!(result.stages, SEMANTIC);
}

/// tests/test_cli_check_json.py::test_check_json_preserves_parser_then_semantic_diagnostic_order
#[test]
fn test_check_json_preserves_parser_then_semantic_diagnostic_order() {
    let path = write(&scratch(), "ordered.pietto", "");
    let parser_warning = located("PIE-P1000", Severity::Warning, "parser warning", 1, 1);
    let semantic_warning = located("PIE-S2005", Severity::Warning, "semantic warning", 2, 1);
    let mut real_parse =
        pietto_syntax::parser_api::parse_file(&PyStr::from(s(&path))).expect("a parse");
    assert!(real_parse.ast.is_some());
    // The stand-in semantic result: a real model, the one warning.
    let mut nodes = pietto_syntax::parser_api::parse_source("", None);
    let real_semantic = pietto_semantic::semantic::analyzer::analyze(
        &mut nodes.nodes,
        nodes.ast.expect("an AST"),
        None,
    );
    stand_in_semantic(pietto_semantic::semantic::model::SemanticResult {
        model: Arc::clone(&real_semantic.model),
        diagnostics: vec![semantic_warning],
        script: real_semantic.script,
        models: Vec::new(),
    });
    real_parse.diagnostics = vec![parser_warning];
    stand_in_parse(Ok(real_parse));
    let result = run(&["check", s(&path), "--format", "json"]);
    assert_eq!(result.code, 0, "{result:?}");
    assert_eq!(result.codes(), ["PIE-P1000", "PIE-S2005"]);
    assert_eq!(result.stages, SEMANTIC);
}

/// tests/test_cli_check_json.py::test_check_json_location_can_be_null
///
/// type-enforced: `Diagnostic.location: Arc<SourceLocation>` cannot hold Python's forged `None`;
/// the serializer's absent-location branch still writes `null` with the diagnostic's keys.
#[test]
fn test_check_json_location_can_be_null() {
    assert_eq!(
        pietto_cli_text::cli_json::_location_to_json_dict(None, None),
        pyvalue::json::Value::Null
    );
    let path = scratch().join("location-null.pietto");
    stand_in_parse(Ok(no_ast(located(
        "PIE-P1000",
        Severity::Error,
        "location unavailable",
        1,
        1,
    ))));
    let result = run(&["check", s(&path), "--format=json"]);
    assert_eq!(result.code, 1, "{result:?}");
    let serialized = &result.json()["diagnostics"][0];
    let mut keys: Vec<&str> = (serialized.as_object().expect("an object").keys())
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["code", "location", "message", "severity", "suggestion"]
    );
}

/// tests/test_cli_check_json.py::test_check_json_controls_and_unicode_round_trip_as_raw_values
#[test]
fn test_check_json_controls_and_unicode_round_trip_as_raw_values() {
    let unsafe_text = "line\nquote\"slash\\esc\x1bnul\x00del\x7funicode\u{96ea}";
    let path_text = s(&scratch().join(unsafe_text)).to_owned();
    stand_in_parse(Ok(no_ast(located(
        "PIE-P1000",
        Severity::Error,
        unsafe_text,
        1,
        1,
    ))));
    let result = run(&["check", &path_text, "--format=json"]);
    assert_eq!(result.code, 1, "{result:?}");
    for raw in ['\x1b', '\x00', '\x7f', '\u{96ea}'] {
        assert!(!result.out.contains(raw), "{raw:?} in {}", result.out);
    }
    let document = result.json();
    assert_eq!(document["path"], path_text.as_str());
    let serialized = &document["diagnostics"][0];
    assert_eq!(serialized["message"], unsafe_text);
    assert_ne!(
        serialized["message"],
        _escape_cli_text(unsafe_text).as_str()
    );
    assert_eq!(serialized["suggestion"], json!(null));
    let location = &serialized["location"];
    assert_eq!(location["path"], path_text.as_str());
    assert_eq!(location["end_line"], json!(null));
    assert_eq!(location["end_column"], json!(null));
}

/// tests/test_cli_check_json.py::test_check_json_parser_error_short_circuits_later_stages
#[test]
fn test_check_json_parser_error_short_circuits_later_stages() {
    let path = write(&scratch(), "parser-error.pietto", "shape User {\n");
    let result = run(&["check", s(&path), "--format=json"]);
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.json()["ok"], false);
    assert_eq!(result.stages, PARSE);
}

/// tests/test_cli_check_json.py::test_check_json_semantic_error_never_enters_ir_or_sql
#[test]
fn test_check_json_semantic_error_never_enters_ir_or_sql() {
    let path = write(
        &scratch(),
        "semantic-error.pietto",
        "shape User:\n    email: MissingType\n",
    );
    let result = run(&["check", s(&path), "--format=json"]);
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.json()["ok"], false);
    assert_eq!(result.stages, SEMANTIC);
}
