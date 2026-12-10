//! `tests/test_cli_emit_sql_json.py` (base `c32efdd`).

use super::{
    IR, PARSE, SEMANTIC, SQL, artifact, diagnostic, json, run, s, scratch, stand_in_ir,
    stand_in_parse, stand_in_sql, write,
};
use crate::cli::_escape_cli_text;

pub(crate) const SOURCE: &str = "shape User:\n    id: UUID\n    email: Text\n    active: Bool\n\
                                 source users: User = postgres.table(\"users\")\n";

/// `_emit_json(path)`.
fn emit_json(path: &str) -> super::Run {
    run(&["emit-sql", path, "--dialect", "postgres", "--format=json"])
}

/// tests/test_cli_emit_sql_json.py::test_emit_sql_json_ir_error_stops_before_backend
#[test]
fn test_emit_sql_json_ir_error_stops_before_backend() {
    let path = write(&scratch(), "ir-error.pietto", SOURCE);
    stand_in_ir(vec![diagnostic(
        Some(s(&path)),
        "PIE-I1000",
        "missing semantic fact",
    )]);
    let result = emit_json(s(&path));
    assert_eq!(result.code, 1, "{result:?}");
    let document = result.json();
    assert_eq!(document["ok"], false);
    assert_eq!(document["diagnostics"][0]["code"], "PIE-I1000");
    assert_eq!(document["artifacts"], json!([]));
    assert_eq!(result.stages, IR);
}

/// tests/test_cli_emit_sql_json.py::test_emit_sql_json_preserves_backend_artifacts_with_diagnostics
#[test]
fn test_emit_sql_json_preserves_backend_artifacts_with_diagnostics() {
    let path = write(&scratch(), "mixed-result.pietto", SOURCE);
    stand_in_sql(
        vec![
            artifact("first", "SELECT 1"),
            artifact("second", "SELECT 2"),
        ],
        vec![diagnostic(
            Some(s(&path)),
            "PIE-B1000",
            "one relation unsupported",
        )],
    );
    let result = emit_json(s(&path));
    assert_eq!(result.code, 1, "{result:?}");
    let document = result.json();
    assert_eq!(document["ok"], false);
    let names: Vec<_> = (document["artifacts"].as_array().expect("artifacts").iter())
        .map(|a| a["name"].clone())
        .collect();
    assert_eq!(names, [json!("first"), json!("second")]);
    assert_eq!(document["diagnostics"][0]["code"], "PIE-B1000");
    assert_eq!(result.stages, SQL);
}

/// tests/test_cli_emit_sql_json.py::test_emit_sql_json_unsupported_dialect_is_structured_and_preserved
#[test]
fn test_emit_sql_json_unsupported_dialect_is_structured_and_preserved() {
    let path = write(&scratch(), "valid.pietto", SOURCE);
    let result = run(&["emit-sql", s(&path), "--dialect", "oracle", "--format=json"]);
    assert_eq!(result.code, 2, "{result:?}");
    let document = result.json();
    assert_eq!(document["ok"], false);
    assert_eq!(document["path"], s(&path));
    assert_eq!(document["dialect"], "oracle");
    assert_eq!(document["cli_errors"][0]["kind"], "unsupported_dialect");
    assert_eq!(document["cli_errors"][0]["path"], json!(null));
    assert!(result.stages.is_empty(), "{result:?}");
}

/// tests/test_cli_emit_sql_json.py::test_emit_sql_json_uses_raw_fields_and_json_encoding
#[test]
fn test_emit_sql_json_uses_raw_fields_and_json_encoding() {
    let unsafe_text = "line\nquote\"slash\\esc\x1bnul\x00del\x7funicode\u{96ea}";
    let path_text = s(&scratch().join(unsafe_text)).to_owned();
    let parsed = pietto_syntax::parser_api::parse_source(SOURCE, None);
    assert!(parsed.ast.is_some());
    stand_in_parse(Ok(parsed));
    let sql = format!("SELECT '{unsafe_text}'");
    stand_in_sql(
        vec![artifact(unsafe_text, &sql)],
        vec![diagnostic(None, "PIE-B1000", unsafe_text)],
    );
    let result = emit_json(&path_text);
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
    assert_eq!(serialized["location"]["path"], path_text.as_str());
    assert_eq!(document["artifacts"][0]["name"], unsafe_text);
    assert_eq!(document["artifacts"][0]["sql"], sql.as_str());
    assert_eq!(result.stages, SQL);
}

/// tests/test_cli_emit_sql_json.py::test_emit_sql_json_parser_error_stops_all_later_stages
#[test]
fn test_emit_sql_json_parser_error_stops_all_later_stages() {
    let path = write(&scratch(), "parser-error.pietto", "shape User {\n");
    let result = emit_json(s(&path));
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.json()["ok"], false);
    assert_eq!(result.stages, PARSE);
}

/// tests/test_cli_emit_sql_json.py::test_emit_sql_json_semantic_error_stops_ir_and_backend
#[test]
fn test_emit_sql_json_semantic_error_stops_ir_and_backend() {
    let path = write(
        &scratch(),
        "semantic-error.pietto",
        "shape User:\n    email: MissingType\n",
    );
    let result = emit_json(s(&path));
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.json()["ok"], false);
    assert_eq!(result.stages, SEMANTIC);
}
