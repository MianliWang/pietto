//! `tests/test_project_query_result.py` (base `c32efdd`), lane l5fp-pcore1: the rows whose
//! consumer is `cli.main`. The Python tests replace `build_empty_project_semantic_result` and
//! `build_project_completed_semantic_result` to record or forbid them (ruling Q2): here the run's
//! public output is the oracle's, `project-semantic` (`check_project_semantics`, which runs both
//! builders) shows whether the CLI reached them, and pietto-project-core's forge counter
//! `project_completed_semantics.build_project_completed_semantic_result` counts the completed
//! builder's calls on this thread.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::{
    ProjectSemanticResult, build_empty_project_semantic_result,
};
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticNonConcreteReason as Reason, ProjectCompletedSemanticResult,
    ProjectNonConcreteCompletedSemanticResult, build_project_completed_semantic_result,
};

use super::{Value, run, s, scratch, write};

/// `POSITIVE_SOURCE` of `_pietto_project_completion`.
const POSITIVE_SOURCE: &str =
    include_str!("../../../pietto-project-core/tests/forge_l5fp_pcore1/completion_positive.pietto");

const PROJECT_JSON_KEYS: [&str; 9] = [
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

/// The completed builder's calls on this thread so far.
fn completed_calls() -> usize {
    (pietto_semantic::forge_counters::calls())
        .get("project_completed_semantics.build_project_completed_semantic_result")
        .copied()
        .unwrap_or(0)
}

/// `_project(root, source, schema_version=...)`.
fn project(root: &Path, source: &str, schema_version: u8) -> String {
    write(
        root,
        "pietto.toml",
        &format!("schema_version = {schema_version}\n\n[sources]\ninclude = [\"*.pietto\"]\n"),
    );
    write(root, "main.pietto", source);
    s(root).to_owned()
}

/// `check_project_parse_only(root)` -> `build_empty_project_semantic_result` into `ast`.
fn semantic_at(ast: &mut Ast, root: &Path) -> Arc<ProjectSemanticResult> {
    let parsed = check_project_parse_only(
        ast,
        &StrOrPath::Path(root.to_path_buf()),
        None,
        &BTreeSet::new(),
    );
    build_empty_project_semantic_result(ast, &parsed).expect("a semantic result")
}

/// tests/test_project_query_result.py::test_explicit_project_cli_uses_completed_success_with_unchanged_text_and_json
///
/// Q2 (a): the recorded builders' results are rebuilt from the same root (the semantic result
/// alone is not ok, the completed one is), and the counter shows each CLI run entered the
/// completed builder once.
#[test]
fn test_explicit_project_cli_uses_completed_success_with_unchanged_text_and_json() {
    let dir = scratch().join("cli-success");
    let root = project(&dir, POSITIVE_SOURCE, 2);
    let mut ast = Ast::new();
    let semantic = semantic_at(&mut ast, &dir);
    assert!(!semantic.ok());
    let completed =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        completed
    else {
        panic!("not concrete")
    };
    assert!(completed.ok);

    let before = completed_calls();
    let text = run(&["check", "--project", &root]);
    assert_eq!(text.code, 0, "{text:?}");
    assert_eq!(text.out, "Project check OK: .\nFiles checked: 1\n");
    assert_eq!(text.err, "");
    assert!(text.project_semantic);
    assert_eq!(completed_calls(), before + 1);

    let json = run(&["check", "--project", &root, "--format", "json"]);
    assert_eq!(json.code, 0, "{json:?}");
    assert_eq!(json.keys(), PROJECT_JSON_KEYS);
    let document = json.json();
    assert_eq!(document["schema_version"], 2);
    assert_eq!(document["ok"], Value::Bool(true));
    assert_eq!(document["diagnostics"], Value::Array(Vec::new()));
    assert_eq!(completed_calls(), before + 2);
    for private in [
        "completion",
        "effective_outputs",
        "field identities",
        "ProjectIR",
        "terminal reason",
    ] {
        assert!(!json.out.contains(private), "{private}");
    }
}

/// tests/test_project_query_result.py::test_legacy_project_and_single_file_checks_never_enter_completed_builder
///
/// Q2 (a): the forbidden completed builder's counter is unchanged by all three runs.
#[test]
fn test_legacy_project_and_single_file_checks_never_enter_completed_builder() {
    let dir = scratch();
    let legacy = project(
        &dir.join("legacy"),
        "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\n",
        1,
    );
    let single = write(&dir, "single.pietto", "shape Row:\n    id: Int\n");
    let single = s(&single);
    let before = completed_calls();

    let legacy_text = run(&["check", "--project", &legacy]);
    assert_eq!(legacy_text.code, 0, "{legacy_text:?}");
    assert_eq!(legacy_text.out, "Project check OK: .\nFiles checked: 1\n");
    assert_eq!(legacy_text.err, "");

    let single_text = run(&["check", single]);
    assert_eq!(single_text.code, 0, "{single_text:?}");
    assert_eq!(single_text.out, format!("OK: {single}\n"));
    assert_eq!(single_text.err, "");
    assert!(!single_text.project_semantic);

    let single_json = run(&["check", single, "--format", "json"]);
    assert_eq!(single_json.code, 0, "{single_json:?}");
    let document = single_json.json();
    assert_eq!(document["schema_version"], 1);
    assert_eq!(document["command"], "check");
    assert!(document.get("mode").is_none());
    assert!(!single_json.project_semantic);
    assert_eq!(completed_calls(), before);
}

/// tests/test_project_query_result.py::test_parse_failure_runs_neither_semantic_builder
///
/// Q2 (a): the run never reaches `check_project_semantics`, where both builders run, and the
/// completed builder's counter is unchanged.
#[test]
fn test_parse_failure_runs_neither_semantic_builder() {
    let dir = scratch().join("parse-failure");
    let root = project(&dir, "shape Broken\n    id: Int\n", 2);
    let before = completed_calls();
    let result = run(&["check", "--project", &root]);
    assert_eq!(result.code, 1, "{result:?}");
    assert_eq!(result.out, "");
    assert!(result.err.contains("PIE-P1000"), "{result:?}");
    assert!(!result.project_semantic);
    assert_eq!(completed_calls(), before);
}

/// `(code, message, path, line, column)` of each JSON diagnostic (the Python test's `public`).
fn public(items: &Value) -> Vec<(String, String, String, i64, i64)> {
    (items.as_array().expect("diagnostics").iter())
        .map(|item| {
            let location = &item["location"];
            (
                item["code"].as_str().expect("a code").to_owned(),
                item["message"].as_str().expect("a message").to_owned(),
                location["path"].as_str().expect("a path").to_owned(),
                location["line"].as_i64().expect("a line"),
                location["column"].as_i64().expect("a column"),
            )
        })
        .collect()
}

fn fact(
    code: &str,
    message: &str,
    path: &str,
    line: i64,
    column: i64,
) -> (String, String, String, i64, i64) {
    (
        code.to_owned(),
        message.to_owned(),
        path.to_owned(),
        line,
        column,
    )
}

fn module(name: &str, target: &str, target_name: &str) -> String {
    format!(
        "shape {name}:\n    id: Int\nexport (\n    shape {name})\nfrom \"{target}\" import (\n    shape {target_name})\n"
    )
}

/// tests/test_project_query_result.py::test_module_import_cycles_are_a_typed_terminal_in_builder_check_and_emit_sql
///
/// Type-enforced: `result.verification is result.completion is result.effective_outputs is None`
/// (`()` fields of `ProjectNonConcreteCompletedSemanticResult`). The `positive` fixture's
/// semantic result is built into the same arena.
#[test]
#[allow(clippy::too_many_lines)]
fn test_module_import_cycles_are_a_typed_terminal_in_builder_check_and_emit_sql() {
    let dir = scratch();
    let root = dir.join("import-cycles");
    write(
        &root,
        "pietto.toml",
        "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n",
    );
    for (path, source) in [
        ("a.pietto", module("A", "b.pietto", "B")),
        ("b.pietto", module("B", "a.pietto", "A")),
        ("c.pietto", module("C", "d.pietto", "D")),
        ("d.pietto", module("D", "c.pietto", "C")),
        (
            "e.pietto",
            "shape E:\n    id: Int\nsource rows: E = postgres.table(\"e\")\nquery bad:\n    from rows\n    select:\n        nope\n".to_owned(),
        ),
        (
            "f.pietto",
            "shape F:\n    id: Int\nsource bad: F = mysql.table(\"\")\n".to_owned(),
        ),
        (
            "g.pietto",
            "shape G:\n    id: Int\n    k: Int\nsource rows: G = postgres.table(\"g\")\nquery p(id: Int, k: Int):\n    from rows\n    where id > k\n    select:\n        x = rows.id\nquery q:\n    from rows\n    where exists p\n    select:\n        id\nquery n:\n    from rows\n    where 1 == \"a\"\n    select:\n        id\n        v = scalar rows.nope\n".to_owned(),
        ),
        ("contract.json", "{}".to_owned()),
    ] {
        write(&root, path, &source);
    }
    let expected = vec![
        fact(
            "PIE-S2703",
            "Module import cycle detected: a.pietto -> b.pietto -> a.pietto",
            "b.pietto",
            5,
            6,
        ),
        fact(
            "PIE-S2703",
            "Module import cycle detected: c.pietto -> d.pietto -> c.pietto",
            "d.pietto",
            5,
            6,
        ),
        fact("PIE-S2102", "Unknown field: nope", "e.pietto", 7, 9),
        fact(
            "PIE-S2306",
            "Invalid source connector arguments for mysql.table",
            "f.pietto",
            3,
            17,
        ),
    ];

    let mut ast = Ast::new();
    let semantic = semantic_at(&mut ast, &root);
    let ProjectCompletedSemanticResult::ProjectNonConcreteCompletedSemanticResult(result) =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
    else {
        panic!("not a terminal")
    };
    assert_eq!(result.reason, Reason::ModuleImportCycle);
    assert_eq!(
        result.diagnostics[..semantic.diagnostics.len()],
        semantic.diagnostics[..]
    );
    assert!(!result.ok);
    let retained: Vec<_> = (result.diagnostics.iter())
        .map(|d| {
            let location = &d.location;
            fact(
                &d.code,
                d.message.as_str().expect("UTF-8"),
                location
                    .path
                    .as_ref()
                    .and_then(|p| p.as_str())
                    .expect("a path"),
                location.line,
                location.column,
            )
        })
        .collect();
    assert_eq!(retained, expected);
    let positive_dir = dir.join("positive");
    project(&positive_dir, POSITIVE_SOURCE, 2);
    let positive = semantic_at(&mut ast, &positive_dir);
    for (semantic_root, reason) in [
        (positive, result.reason),
        (semantic.clone(), Reason::LegacyFlatMode),
    ] {
        let Err(refused) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            ProjectNonConcreteCompletedSemanticResult::new(&mut ast, semantic_root, reason)
        })) else {
            panic!("{reason:?}: not refused")
        };
        let message = (refused.downcast_ref::<String>().cloned())
            .or_else(|| refused.downcast_ref::<&str>().map(|m| (*m).to_owned()))
            .unwrap_or_default();
        assert!(
            message.starts_with("ValueError: ") && message.contains("exact reason"),
            "{message}"
        );
    }

    let root_s = s(&root).to_owned();
    let text = run(&["check", "--project", &root_s]);
    assert_eq!(text.code, 1, "{text:?}");
    assert_eq!(text.out, "");
    let lines: String = (expected.iter())
        .map(|(code, message, path, line, column)| {
            format!("{path}:{line}:{column} {code} error: {message}\n")
        })
        .collect();
    assert_eq!(text.err, lines);
    let json = run(&["check", "--project", &root_s, "--format", "json"]);
    assert_eq!(json.code, 1, "{json:?}");
    assert_eq!(json.keys(), PROJECT_JSON_KEYS);
    let document = json.json();
    assert_eq!(document["ok"], Value::Bool(false));
    assert_eq!(public(&document["diagnostics"]), expected);

    let emit = run(&[
        "emit-sql",
        "--project",
        &root_s,
        "--module",
        "e.pietto",
        "--kind",
        "query",
        "--name",
        "bad",
        "--dialect",
        "postgres",
        "--emission-contract",
        "contract.json",
        "--format",
        "json",
    ]);
    assert_eq!(emit.code, 1, "{emit:?}");
    let emitted = emit.json();
    assert_eq!(emitted["status"], "BLOCKED");
    assert_eq!(emitted["artifact"], Value::Null);
    assert_eq!(public(&emitted["diagnostics"]), expected);

    // With every cycle fixed, the completed chain reports its own diagnostics after the
    // semantic and source connector ones.
    for (path, name) in [("b.pietto", "B"), ("d.pietto", "D")] {
        write(
            &root,
            path,
            &format!("shape {name}:\n    id: Int\nexport (\n    shape {name})\n"),
        );
    }
    let collision = "Query parameter name is also a field, let, relation, output or window name.";
    let fixed_run = run(&["check", "--project", &root_s, "--format", "json"]);
    assert_eq!(fixed_run.code, 1, "{fixed_run:?}");
    let fixed = public(&fixed_run.json()["diagnostics"]);
    let parameters = vec![
        fact("PIE-S2354", collision, "g.pietto", 5, 9),
        fact("PIE-S2354", collision, "g.pietto", 5, 18),
        fact(
            "PIE-S2356",
            "A query with parameters cannot be the input of another relation.",
            "g.pietto",
            12,
            11,
        ),
    ];
    assert_eq!(fixed[fixed.len() - 3..], parameters[..]);
    let in_g: Vec<_> = fixed
        .iter()
        .filter(|item| item.2 == "g.pietto")
        .cloned()
        .collect();
    let mut expected_g = vec![
        fact("PIE-S2102", "Unknown field: rows.nope", "g.pietto", 20, 13),
        fact(
            "PIE-S2105",
            "Invalid operands for operator ==: expected comparable operands, got Int and Text; \
             compare two values of one type; in a JOIN `on`, match keys of one type",
            "g.pietto",
            17,
            11,
        ),
    ];
    expected_g.extend(parameters);
    assert_eq!(in_g, expected_g);
    assert!(fixed.contains(&expected[3]));
}
