//! `tests/test_project_relation_cycle_diagnostics.py` (base `c32efdd`). Project check reaches
//! none of the single-file stages (`stages` is empty).

use super::test_project_json_v2_relation_cycle_diagnostics::{
    CYCLE, PRIVATE_FACTS, PROJECT_JSON_TOP_LEVEL_KEYS,
};
use super::{json, project_root, run, s, scratch, write};

/// tests/test_project_relation_cycle_diagnostics.py::test_project_text_check_reports_relation_cycle_diagnostic
#[test]
fn test_project_text_check_reports_relation_cycle_diagnostic() {
    let root = project_root(&scratch(), &["*.pietto"]);
    write(&root, "cycle_text.pietto", CYCLE);
    let result = run(&["check", "--project", s(&root)]);
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.out, "");
    assert!(
        result.err.contains("cycle_text.pietto:6:5 PIE-S2302 error"),
        "{result:?}"
    );
    assert!(
        result
            .err
            .contains("Relation cycle detected: first -> second -> first")
    );
    assert!(result.stages.is_empty(), "{result:?}");
}

/// tests/test_project_relation_cycle_diagnostics.py::test_project_json_v2_reports_cycle_diagnostic_without_private_facts
#[test]
fn test_project_json_v2_reports_cycle_diagnostic_without_private_facts() {
    let root = project_root(&scratch(), &["*.pietto"]);
    write(&root, "cycle_json.pietto", CYCLE);
    let result = run(&["check", "--project", s(&root), "--format", "json"]);
    assert_eq!(result.code, 1, "{result:?}");
    let document = result.json();
    assert_eq!(result.keys(), PROJECT_JSON_TOP_LEVEL_KEYS);
    assert_eq!(document["ok"], false);
    let diagnostics = document["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["code"], "PIE-S2302");
    assert_eq!(
        diagnostics[0]["message"],
        "Relation cycle detected: first -> second -> first"
    );
    assert_eq!(
        diagnostics[0]["location"],
        json!({"path": "cycle_json.pietto", "line": 6, "column": 5, "end_line": 6, "end_column": 15})
    );
    let serialized = document.to_string();
    for private_fact in PRIVATE_FACTS {
        assert!(!serialized.contains(private_fact), "{private_fact}");
    }
    assert!(result.stages.is_empty(), "{result:?}");
}
