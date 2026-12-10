//! `tests/test_project_json_v2_relation_cycle_diagnostics.py` (base `c32efdd`). Project check
//! reaches none of the single-file stages (`stages` is empty): the forbidden `analyze`,
//! `build_ir`, SQL backends and metadata builders.

use super::{Value, json, project_root, run, s, scratch, write};

pub(crate) const PROJECT_JSON_TOP_LEVEL_KEYS: [&str; 9] = [
    "schema_version",
    "command",
    "mode",
    "ok",
    "project",
    "inputs",
    "diagnostics",
    "cli_errors",
    "result",
];
pub(crate) const CYCLE: &str = "table first:\n    from second\n    select:\n        id\n\
                                table second:\n    from first\n    select:\n        id\n";
pub(crate) const PRIVATE_FACTS: [&str; 12] = [
    "ProjectRelationDependencyGraph",
    "ProjectRelationDependencyNode",
    "ProjectRelationDependencyEdge",
    "ProjectRelationDependencySource",
    "ProjectRelationDependencyCycle",
    "relation_dependency_graph",
    "cycles",
    "nodes",
    "edges",
    "origin",
    "target",
    "dependency_source",
];

/// `_assert_cycle_diagnostic_json(diagnostic, path=, line=, column=, end_line=, end_column=)`.
fn assert_cycle_diagnostic(diagnostic: &Value, path: &str, at: [i64; 4]) {
    assert_eq!(diagnostic["code"], "PIE-S2302");
    assert_eq!(diagnostic["severity"], "error");
    assert_eq!(
        diagnostic["message"],
        "Relation cycle detected: first -> second -> first"
    );
    let [line, column, end_line, end_column] = at;
    assert_eq!(
        diagnostic["location"],
        json!({"path": path, "line": line, "column": column, "end_line": end_line, "end_column": end_column})
    );
    assert_eq!(diagnostic["suggestion"], json!(null));
    assert_eq!(diagnostic["related_locations"], json!([]));
}

/// tests/test_project_json_v2_relation_cycle_diagnostics.py::test_project_json_v2_cycle_diagnostic_envelope_and_counters
#[test]
fn test_project_json_v2_cycle_diagnostic_envelope_and_counters() {
    let root = project_root(&scratch(), &["*.pietto"]);
    write(&root, "cycle_json.pietto", CYCLE);
    let result = run(&["check", "--project", s(&root), "--format", "json"]);
    assert_eq!(result.code, 1, "{result:?}");
    let document = result.json();
    assert_eq!(result.keys(), PROJECT_JSON_TOP_LEVEL_KEYS);
    assert_eq!(document["schema_version"], 2);
    assert_eq!(document["command"], "check");
    assert_eq!(document["mode"], "project");
    assert_eq!(document["ok"], false);
    assert_eq!(
        document["inputs"],
        json!([{"path": "cycle_json.pietto", "kind": "source", "status": "parsed"}])
    );
    assert_eq!(document["cli_errors"], json!([]));
    assert_eq!(
        document["result"],
        json!({"check": {"files_total": 1, "files_ok": 0, "files_with_errors": 1}})
    );
    let diagnostics = document["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(diagnostics.len(), 1);
    assert_cycle_diagnostic(&diagnostics[0], "cycle_json.pietto", [6, 5, 6, 15]);
    let serialized = document.to_string();
    assert!(!serialized.contains(s(&root)));
    for private_fact in PRIVATE_FACTS {
        assert!(!serialized.contains(private_fact), "{private_fact}");
    }
    assert!(result.stages.is_empty(), "{result:?}");
}

/// tests/test_project_json_v2_relation_cycle_diagnostics.py::test_project_json_v2_unresolved_relation_and_cycle_diagnostics_order
#[test]
fn test_project_json_v2_unresolved_relation_and_cycle_diagnostics_order() {
    let root = project_root(&scratch(), &["*.pietto"]);
    write(
        &root,
        "a_broken.pietto",
        "query broken:\n    from missing_relation\n    select:\n        id\n",
    );
    write(
        &root,
        "b_first.pietto",
        "table first:\n    from second\n    select:\n        id\n",
    );
    write(
        &root,
        "c_second.pietto",
        "table second:\n    from first\n    select:\n        id\n",
    );
    let result = run(&["check", "--project", s(&root), "--format", "json"]);
    assert_eq!(result.code, 1, "{result:?}");
    let document = result.json();
    assert_eq!(result.keys(), PROJECT_JSON_TOP_LEVEL_KEYS);
    assert_eq!(document["ok"], false);
    assert_eq!(
        document["inputs"],
        json!([
            {"path": "a_broken.pietto", "kind": "source", "status": "parsed"},
            {"path": "b_first.pietto", "kind": "source", "status": "parsed"},
            {"path": "c_second.pietto", "kind": "source", "status": "parsed"},
        ])
    );
    assert_eq!(
        document["result"],
        json!({"check": {"files_total": 3, "files_ok": 1, "files_with_errors": 2}})
    );
    assert_eq!(document["cli_errors"], json!([]));
    let diagnostics = document["diagnostics"].as_array().expect("diagnostics");
    let pairs: Vec<_> = (diagnostics.iter())
        .map(|d| (d["code"].clone(), d["message"].clone()))
        .collect();
    assert_eq!(
        pairs,
        [
            (
                json!("PIE-S2301"),
                json!("Unknown relation: missing_relation")
            ),
            (
                json!("PIE-S2302"),
                json!("Relation cycle detected: first -> second -> first")
            ),
        ]
    );
    assert_eq!(diagnostics[0]["location"]["path"], "a_broken.pietto");
    assert_cycle_diagnostic(&diagnostics[1], "c_second.pietto", [2, 5, 2, 15]);
    assert!(result.stages.is_empty(), "{result:?}");
}

/// tests/test_project_json_v2_relation_cycle_diagnostics.py::test_project_text_and_json_cycle_diagnostics_align
#[test]
fn test_project_text_and_json_cycle_diagnostics_align() {
    let message = "Relation cycle detected: first -> second -> first";
    let text_root = project_root(&scratch().join("text"), &["*.pietto"]);
    write(&text_root, "cycle_text.pietto", CYCLE);
    let json_root = project_root(&scratch().join("json"), &["*.pietto"]);
    write(&json_root, "cycle_json.pietto", CYCLE);

    let text = run(&["check", "--project", s(&text_root)]);
    assert_eq!(text.code, 1, "{text:?}");
    assert_eq!(text.out, "");
    assert!(
        text.err.contains("cycle_text.pietto:6:5 PIE-S2302 error"),
        "{text:?}"
    );
    assert!(text.err.contains(message));
    assert!(text.stages.is_empty(), "{text:?}");

    let result = run(&["check", "--project", s(&json_root), "--format", "json"]);
    assert_eq!(result.code, 1, "{result:?}");
    let document = result.json();
    let pairs: Vec<_> = (document["diagnostics"]
        .as_array()
        .expect("diagnostics")
        .iter())
    .map(|d| (d["code"].clone(), d["message"].clone()))
    .collect();
    assert_eq!(pairs, [(json!("PIE-S2302"), json!(message))]);
    assert!(result.stages.is_empty(), "{result:?}");
}
