//! `tests/test_parser_resource_budgets.py` (base `c32efdd`).

use super::{PARSE, json, run, s, scratch};

const SOURCE_LIMIT: usize = 1_048_576;
const TOKEN_LIMIT: usize = 200_000;
const EMIT_KEYS: [&str; 9] = [
    "schema_version",
    "command",
    "ok",
    "path",
    "diagnostics",
    "cli_errors",
    "dialect",
    "artifacts",
    "output",
];

/// `_write_oversized_source(tmp_path)`.
fn oversized_source(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("oversized.pietto");
    let mut bytes = b"#".to_vec();
    bytes.resize(SOURCE_LIMIT + 1, b'a');
    std::fs::write(&path, bytes).expect("the oversized source");
    path
}

/// The emit-sql v1 JSON refusal with `code` and no output written.
fn assert_budget_refusal(result: &super::Run, output: &std::path::Path, code: &str) {
    assert_eq!(result.code, 1, "{result:?}");
    assert!(!result.out.contains("Traceback"));
    let document = result.json();
    let mut keys: Vec<_> = document.as_object().expect("an object").keys().collect();
    keys.sort();
    let mut expected = EMIT_KEYS.to_vec();
    expected.sort_unstable();
    assert_eq!(keys, expected);
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["command"], "emit-sql");
    assert_eq!(document["ok"], false);
    assert_eq!(document["cli_errors"], json!([]));
    assert_eq!(document["artifacts"], json!([]));
    assert_eq!(
        document["output"],
        json!({"path": s(output), "written": false})
    );
    assert_eq!(document["diagnostics"][0]["code"], code);
    assert_eq!(document["diagnostics"][0]["severity"], "error");
    assert!(!output.exists());
    assert_eq!(result.stages, PARSE);
}

/// tests/test_parser_resource_budgets.py::test_emit_sql_source_budget_stops_before_later_stages
#[test]
fn test_emit_sql_source_budget_stops_before_later_stages() {
    let path = oversized_source(&scratch());
    let result = run(&["emit-sql", s(&path), "--dialect", "postgres"]);
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.out, "");
    assert!(result.err.contains("PIE-P1006 error:"), "{result:?}");
    assert!(!result.err.contains("Traceback"));
    assert_eq!(result.stages, PARSE);
}

/// tests/test_parser_resource_budgets.py::test_emit_sql_json_source_budget_preserves_v1_and_does_not_create_output
#[test]
fn test_emit_sql_json_source_budget_preserves_v1_and_does_not_create_output() {
    let dir = scratch();
    let path = oversized_source(&dir);
    let output = dir.join("out.sql");
    let result = run(&[
        "emit-sql",
        s(&path),
        "--dialect",
        "postgres",
        "--format=json",
        "--output",
        s(&output),
    ]);
    assert_budget_refusal(&result, &output, "PIE-P1006");
}

/// tests/test_parser_resource_budgets.py::test_emit_sql_json_token_budget_preserves_v1_and_output_safety
#[test]
fn test_emit_sql_json_token_budget_preserves_v1_and_output_safety() {
    let dir = scratch();
    let path = dir.join("too-many-tokens.pietto");
    std::fs::write(&path, "+".repeat(TOKEN_LIMIT + 1)).expect("the token source");
    let output = dir.join("out.sql");
    let result = run(&[
        "emit-sql",
        s(&path),
        "--dialect",
        "postgres",
        "--format",
        "json",
        "--output",
        s(&output),
    ]);
    assert_budget_refusal(&result, &output, "PIE-P1007");
}
