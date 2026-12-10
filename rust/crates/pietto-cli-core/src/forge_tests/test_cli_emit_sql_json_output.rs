//! `tests/test_cli_emit_sql_json_output.py` (base `c32efdd`).

use super::test_cli_emit_sql_json::SOURCE;
use super::{
    IR, SQL, artifact, diagnostic, fault_replace, json, run, s, scratch, stand_in_ir, stand_in_sql,
    tmp_files, write,
};

/// `RELATION`.
fn relation() -> String {
    format!(
        "{SOURCE}table active_users:\n    from users\n    where active == True\n    select:\n        \
         id\n        email\n"
    )
}

/// `_emit_json_output(path, output)`.
fn emit_json_output(path: &str, output: &str) -> super::Run {
    run(&[
        "emit-sql",
        path,
        "--dialect",
        "postgres",
        "--format=json",
        "--output",
        output,
    ])
}

/// tests/test_cli_emit_sql_json_output.py::test_emit_sql_json_ir_error_does_not_write_or_call_backend
#[test]
fn test_emit_sql_json_ir_error_does_not_write_or_call_backend() {
    let dir = scratch();
    let path = write(&dir, "ir-error.pietto", SOURCE);
    let output = dir.join("ir-error.sql");
    stand_in_ir(vec![diagnostic(
        Some(s(&path)),
        "PIE-I1000",
        "missing semantic fact",
    )]);
    let result = emit_json_output(s(&path), s(&output));
    assert_eq!(result.code, 1, "{result:?}");
    let document = result.json();
    assert_eq!(
        document["output"],
        json!({"path": s(&output), "written": false})
    );
    assert_eq!(document["diagnostics"][0]["code"], "PIE-I1000");
    assert!(!output.exists());
    assert_eq!(result.stages, IR);
}

/// tests/test_cli_emit_sql_json_output.py::test_emit_sql_json_backend_error_preserves_artifacts_and_old_output
#[test]
fn test_emit_sql_json_backend_error_preserves_artifacts_and_old_output() {
    let dir = scratch();
    let path = write(&dir, "backend-error.pietto", SOURCE);
    let output = write(&dir, "backend-error.sql", "original SQL\n");
    stand_in_sql(
        vec![artifact("partial", "SELECT 1")],
        vec![diagnostic(
            Some(s(&path)),
            "PIE-B1000",
            "unsupported backend case",
        )],
    );
    let result = emit_json_output(s(&path), s(&output));
    assert_eq!(result.code, 1, "{result:?}");
    let document = result.json();
    assert_eq!(document["ok"], false);
    assert_eq!(document["cli_errors"], json!([]));
    assert_eq!(
        document["output"],
        json!({"path": s(&output), "written": false})
    );
    assert_eq!(document["artifacts"][0]["sql"], "SELECT 1");
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "original SQL\n");
    assert_eq!(result.stages, SQL);
}

/// tests/test_cli_emit_sql_json_output.py::test_emit_sql_json_same_input_output_is_rejected_before_compilation
#[test]
fn test_emit_sql_json_same_input_output_is_rejected_before_compilation() {
    let path = write(&scratch(), "input.pietto", &relation());
    let original = std::fs::read(&path).unwrap();
    let result = emit_json_output(s(&path), s(&path));
    assert_eq!(result.code, 2, "{result:?}");
    let document = result.json();
    assert_eq!(
        document["output"],
        json!({"path": s(&path), "written": false})
    );
    assert_eq!(document["cli_errors"][0]["kind"], "output_path");
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert!(result.stages.is_empty(), "{result:?}");
}

/// tests/test_cli_emit_sql_json_output.py::test_emit_sql_json_replace_failure_preserves_old_output_and_cleans_temp
#[test]
fn test_emit_sql_json_replace_failure_preserves_old_output_and_cleans_temp() {
    let dir = scratch();
    let path = write(&dir, "input.pietto", &relation());
    let output = write(&dir, "out.sql", "original SQL\n");
    // `PermissionError("replacement denied")`: no errno.
    fault_replace(std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        "replacement denied",
    ));
    let result = emit_json_output(s(&path), s(&output));
    assert_eq!(result.code, 2, "{result:?}");
    let document = result.json();
    assert_eq!(document["ok"], false);
    assert_eq!(
        document["output"],
        json!({"path": s(&output), "written": false})
    );
    assert_eq!(
        document["cli_errors"],
        json!([{"kind": "output_write", "message": "Permission denied", "path": s(&output)}])
    );
    assert!(!document["artifacts"].as_array().unwrap().is_empty());
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "original SQL\n");
    assert!(tmp_files(&dir).is_empty());
}
