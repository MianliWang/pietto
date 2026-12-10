//! `tests/test_project_json_v2_semantic_diagnostics.py`: project JSON v2 computes no semantics after
//! parser or project errors. Python forbids `build_empty_project_semantic_result`; here a second,
//! parsed file with a semantic error would add PIE-S2301 to the document if semantics ran, and
//! [`crate::forge_l5fx_pcore::deep`], which that builder refuses alone, would add PIE-S2006 (0.2.3's documents:
//! `stage2/prep/l5fx-pcore/cli_oracle.txt`).

use crate::forge_l5fx_pcore::{SEMANTIC_ERROR, check, deep_project, project};

const PARSE_ERROR: &str = r#"{"code": "PIE-P1000", "severity": "error", "message": "Missing ':' before end of line.", "location": {"path": "bad.pietto", "line": 1, "column": 13, "end_line": null, "end_column": null}, "suggestion": null, "related_locations": []}"#;
const READ_ERROR: &str = r#"[{"kind": "source_read", "message": "Project source file must be valid UTF-8.", "path": "bad.pietto"}]"#;

fn document(inputs: &str, diagnostics: &str, cli_errors: &str, counts: (u8, u8)) -> String {
    format!(
        "{{\"schema_version\": 2, \"command\": \"check\", \"mode\": \"project\", \"ok\": false, \
         \"project\": {{\"root\": \".\", \"config_path\": \"pietto.toml\"}}, \"inputs\": [{inputs}], \
         \"diagnostics\": {diagnostics}, \"cli_errors\": {cli_errors}, \"result\": {{\"check\": \
         {{\"files_total\": {}, \"files_ok\": {}, \"files_with_errors\": 1}}}}}}\n",
        counts.0, counts.1
    )
}

const RECURSION: &str = r#"{"code": "PIE-S2006", "severity": "error", "message": "Semantic analysis recursion limit exceeded while processing source.", "location": {"path": "deep.pietto", "line": 1, "column": 1, "end_line": 12, "end_column": 11}, "suggestion": null, "related_locations": []}"#;
const DEEP: &str = r#"{"path": "deep.pietto", "kind": "source", "status": "parsed"}"#;
const BAD: &str = r#"{"path": "bad.pietto", "kind": "source", "status": "error"}"#;
const ZZ: &str = r#"{"path": "zz.pietto", "kind": "source", "status": "parsed"}"#;

/// tests/test_project_json_v2_semantic_diagnostics.py::test_project_json_v2_does_not_compute_semantics_after_parser_errors
#[test]
fn test_project_json_v2_does_not_compute_semantics_after_parser_errors() {
    let bad: (&str, &[u8]) = ("bad.pietto", b"shape Broken\n    id: Int\n");
    let alone = project("json_parse_error", &[bad]);
    let diagnostics = format!("[{PARSE_ERROR}]");
    assert_eq!(
        check(&alone, &["--format", "json"]),
        (1, document(BAD, &diagnostics, "[]", (1, 0)), String::new())
    );
    let with_semantic_error = project(
        "json_parse_error_semantic",
        &[bad, ("zz.pietto", SEMANTIC_ERROR.as_bytes())],
    );
    assert_eq!(
        check(&with_semantic_error, &["--format", "json"]),
        (
            1,
            document(&format!("{BAD}, {ZZ}"), &diagnostics, "[]", (2, 1)),
            String::new()
        )
    );
    let refused = deep_project("json_deep", &[]);
    assert_eq!(
        check(&refused, &["--format", "json"]),
        (
            1,
            document(DEEP, &format!("[{RECURSION}]"), "[]", (1, 0)),
            String::new()
        )
    );
    let with_deep = deep_project("json_parse_error_deep", &[bad]);
    assert_eq!(
        check(&with_deep, &["--format", "json"]),
        (
            1,
            document(&format!("{BAD}, {DEEP}"), &diagnostics, "[]", (2, 1)),
            String::new()
        )
    );
}

/// tests/test_project_json_v2_semantic_diagnostics.py::test_project_json_v2_does_not_compute_semantics_after_project_errors
#[test]
fn test_project_json_v2_does_not_compute_semantics_after_project_errors() {
    let bad: (&str, &[u8]) = ("bad.pietto", b"\xff");
    let alone = project("json_project_error", &[bad]);
    assert_eq!(
        check(&alone, &["--format", "json"]),
        (2, document(BAD, "[]", READ_ERROR, (1, 0)), String::new())
    );
    let with_semantic_error = project(
        "json_project_error_semantic",
        &[bad, ("zz.pietto", SEMANTIC_ERROR.as_bytes())],
    );
    assert_eq!(
        check(&with_semantic_error, &["--format", "json"]),
        (
            2,
            document(&format!("{BAD}, {ZZ}"), "[]", READ_ERROR, (2, 1)),
            String::new()
        )
    );
    let with_deep = deep_project("json_project_error_deep", &[bad]);
    assert_eq!(
        check(&with_deep, &["--format", "json"]),
        (
            2,
            document(&format!("{BAD}, {DEEP}"), "[]", READ_ERROR, (2, 1)),
            String::new()
        )
    );
}
