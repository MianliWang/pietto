//! `tests/test_cli_json.py` (base `c32efdd`), lane l5fp-front2.

use pietto_diag::errors::Severity;

use super::test_cli_check_json::located;
use super::{
    IR, PARSE, SEMANTIC, SQL, Value, artifact, diagnostic, fault_replace, json, run, s, scratch,
    stand_in_ir, stand_in_parse, stand_in_sql, tmp_files, write,
};
use crate::cli::_escape_cli_text;

const SOURCE: &str = "shape User:\n    id: UUID\n    email: Text\n\
                      source users: User = postgres.table(\"users\")\n";

fn relation() -> String {
    format!("{SOURCE}table user_emails:\n    from users\n    select:\n        id\n        email\n")
}

/// `_emit_json(path, output=output)`.
fn emit_json(path: &str, output: Option<&str>) -> super::Run {
    let mut arguments = vec!["emit-sql", path, "--dialect", "postgres", "--format=json"];
    if let Some(output) = output {
        arguments.extend(["--output", output]);
    }
    run(&arguments)
}

/// `_read_json_document(capsys, command=command)`.
fn document(result: &super::Run, command: &str) -> Value {
    let document = result.json();
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["command"], command);
    assert!(document.get("version").is_none());
    assert!(document.get("package_version").is_none());
    assert!(!result.out.contains("OK:"));
    document
}

/// tests/test_cli_json.py::test_emit_json_backend_and_usage_exit_matrix
#[test]
fn test_emit_json_backend_and_usage_exit_matrix() {
    let dir = scratch();
    let path = write(&dir, "backend.pietto", SOURCE);
    let output = dir.join("backend.sql");
    stand_in_sql(
        vec![artifact("partial", "SELECT 1")],
        vec![diagnostic(
            Some(s(&path)),
            "PIE-B1000",
            "unsupported backend case",
        )],
    );
    let result = emit_json(s(&path), Some(s(&output)));
    assert_eq!(result.code, 1, "{result:?}");
    let backend = document(&result, "emit-sql");
    assert_eq!(backend["ok"], false);
    assert_eq!(backend["cli_errors"], json!([]));
    assert_eq!(backend["artifacts"][0]["sql"], "SELECT 1");
    assert_eq!(
        backend["output"],
        json!({"path": s(&output), "written": false})
    );
    assert!(!output.exists());
    assert_eq!(result.stages, SQL);

    let missing = dir.join("missing.pietto");
    let result = emit_json(s(&missing), None);
    assert_eq!(result.code, 2, "{result:?}");
    assert_eq!(
        document(&result, "emit-sql")["cli_errors"][0]["kind"],
        "file_read"
    );

    let result = run(&["emit-sql", s(&path), "--dialect", "oracle", "--format=json"]);
    assert_eq!(result.code, 2, "{result:?}");
    let dialect_error = document(&result, "emit-sql");
    assert_eq!(dialect_error["dialect"], "oracle");
    assert_eq!(
        dialect_error["cli_errors"][0]["kind"],
        "unsupported_dialect"
    );
}

/// tests/test_cli_json.py::test_json_output_failure_matrix
#[test]
fn test_json_output_failure_matrix() {
    let dir = scratch();
    let path = write(&dir, "input.pietto", &relation());
    let same_bytes = std::fs::read(&path).expect("the input");

    let result = emit_json(s(&path), Some(s(&path)));
    assert_eq!(result.code, 2, "{result:?}");
    let rejected = document(&result, "emit-sql");
    assert_eq!(
        rejected["output"],
        json!({"path": s(&path), "written": false})
    );
    assert_eq!(rejected["cli_errors"][0]["kind"], "output_path");
    assert_eq!(std::fs::read(&path).expect("the input"), same_bytes);

    let output = write(&dir, "out.sql", "original SQL\n");
    fault_replace(std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        "replacement denied",
    ));
    let result = emit_json(s(&path), Some(s(&output)));
    assert_eq!(result.code, 2, "{result:?}");
    let write_error = document(&result, "emit-sql");
    assert_eq!(
        write_error["output"],
        json!({"path": s(&output), "written": false})
    );
    assert_eq!(write_error["cli_errors"][0]["kind"], "output_write");
    assert!(
        !write_error["artifacts"]
            .as_array()
            .expect("artifacts")
            .is_empty()
    );
    assert_eq!(
        std::fs::read_to_string(&output).expect("the output"),
        "original SQL\n"
    );
    assert!(tmp_files(&dir).is_empty());
}

/// tests/test_cli_json.py::test_json_stage_short_circuiting
#[test]
fn test_json_stage_short_circuiting() {
    let dir = scratch();
    let valid = write(&dir, "valid.pietto", SOURCE);
    let result = run(&["check", s(&valid), "--format=json"]);
    assert_eq!(result.code, 0, "{result:?}");
    assert_eq!(document(&result, "check")["ok"], true);
    assert_eq!(result.stages, SEMANTIC);

    let parser_error = write(&dir, "parser.pietto", "shape User {\n");
    let result = emit_json(s(&parser_error), None);
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(document(&result, "emit-sql")["ok"], false);
    assert_eq!(result.stages, PARSE);
}

/// tests/test_cli_json.py::test_emit_json_ir_error_stops_backend_and_output
#[test]
fn test_emit_json_ir_error_stops_backend_and_output() {
    let dir = scratch();
    let path = write(&dir, "ir-error.pietto", SOURCE);
    let output = dir.join("ir-error.sql");
    stand_in_ir(vec![diagnostic(
        Some(s(&path)),
        "PIE-I1000",
        "missing semantic fact",
    )]);
    let result = emit_json(s(&path), Some(s(&output)));
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(
        document(&result, "emit-sql")["output"],
        json!({"path": s(&output), "written": false})
    );
    assert!(!output.exists());
    assert_eq!(result.stages, IR);
}

/// tests/test_cli_json.py::test_emit_json_semantic_error_stops_ir_and_sql
#[test]
fn test_emit_json_semantic_error_stops_ir_and_sql() {
    let path = write(
        &scratch(),
        "semantic-error.pietto",
        "shape User:\n    email: MissingType\n",
    );
    let result = emit_json(s(&path), None);
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(
        document(&result, "emit-sql")["diagnostics"][0]["code"],
        "PIE-S2002"
    );
    assert_eq!(result.stages, SEMANTIC);
}

/// tests/test_cli_json.py::test_json_round_trips_malicious_text_as_structured_data
#[test]
fn test_json_round_trips_malicious_text_as_structured_data() {
    let unsafe_text = "line\nquote\"slash\\esc\x1bnul\x00del\x7funicode\u{96ea}";
    let path = format!("{}/{unsafe_text}", s(&scratch()));
    let sql = format!("SELECT '{unsafe_text}'");
    let real_parse = pietto_syntax::parser_api::parse_source(SOURCE, None);
    assert!(real_parse.ast.is_some());
    stand_in_parse(Ok(real_parse));
    stand_in_sql(
        vec![artifact(unsafe_text, &sql)],
        vec![located("PIE-B1000", Severity::Error, unsafe_text, 1, 1)],
    );
    let result = emit_json(&path, None);
    assert_eq!(result.code, 1, "{result:?}");
    let document = document(&result, "emit-sql");
    for raw in ['\x1b', '\x00', '\x7f', '\u{96ea}'] {
        assert!(!result.out.contains(raw), "{raw:?} in {}", result.out);
    }
    let serialized = &document["diagnostics"][0];
    assert_eq!(serialized["message"], unsafe_text);
    assert_ne!(
        serialized["message"],
        _escape_cli_text(unsafe_text).as_str()
    );
    assert_eq!(document["artifacts"][0]["sql"], sql.as_str());
    assert_eq!(result.stages, SQL);
}
