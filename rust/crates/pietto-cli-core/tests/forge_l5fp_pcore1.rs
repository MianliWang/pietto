//! Forged-input tests of lane l5fp-pcore1 whose consumer is the CLI: the Python test replaces the
//! completed-semantics builder inside `cli.main` with one that attaches a private single-match
//! request. No public input attaches one (INDEX §4, ruling Q2 (a)): the same project's public CLI
//! run is checked, and the request's warning goes through the CLI's own consumers (the project
//! JSON document and `_format_diagnostic`). Each test's first doc line names its Python function.
#![allow(clippy::arc_with_non_send_sync)] // the single-match records are not `Send`/`Sync`

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::_project::json_v2::{
    project_check_result_to_json_dict, render_project_json_document,
};
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, build_project_completed_semantic_result,
    with_project_single_match_requests,
};
use pietto_project_core::_project::project_single_match::{
    ProjectSingleMatchRequest, ProjectSingleMatchScope, ProjectSingleMatchUnit,
};
use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Conditions;

/// `_source("True", kind="left")`.
const LEFT_TRUE: &str = "shape Row:\n    id: Int\n    key: Int | None\n    allow_any: Bool | None\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nrelationship Link(l: Row, r: Row):\n    l.id == r.id\nquery result:\n    from lhs\n    let r = rhs\n    left join r on True\n    select:\n        id = lhs.id\n";

/// tests/test_semantic_join_single_match.py::test_real_cli_diagnostic_consumer_renders_private_warning_without_new_option
#[test]
fn test_real_cli_diagnostic_consumer_renders_private_warning_without_new_option() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("forge_l5fp_pcore1_cli_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a project dir");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("pietto.toml");
    std::fs::write(root.join("main.pietto"), LEFT_TRUE).expect("main.pietto");

    // The public run: no option attaches a request, and the check succeeds in both formats.
    for format in [None, Some("json")] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pietto"));
        command.args(["check", "--project"]).arg(&root);
        if let Some(format) = format {
            command.args(["--format", format]);
        }
        let out = command.output().expect("pietto runs");
        assert_eq!(out.status.code(), Some(0), "{format:?}");
        if format.is_some() {
            let document: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
            assert_eq!(document["schema_version"], 2);
            assert_eq!(document["ok"], true);
            assert!(out.stderr.is_empty());
        }
    }

    // The stub's completed result, through the CLI's consumers.
    let mut ast = Ast::new();
    let parsed = check_project_parse_only(
        &mut ast,
        &StrOrPath::Path(root.clone()),
        None,
        &BTreeSet::new(),
    );
    assert!(parsed.ok());
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantic");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(original) =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
    else {
        panic!("not concrete")
    };
    let condition = match &original.roots.join_conditions {
        Conditions::ProjectJoinConditionSet(set) => set.entries[0].clone(),
        Conditions::ProjectJoinConditionCompletion(completion) => completion.entries[0].clone(),
    };
    let request = Arc::new(ProjectSingleMatchRequest {
        owner: condition.r#use.owner.clone(),
        r#use: condition.r#use.clone(),
        scope: ProjectSingleMatchScope::DirectBinary,
        unit: ProjectSingleMatchUnit::ActualMatchedBagOccurrence,
        condition: None,
        input_pairs: None,
    });
    let observed = with_project_single_match_requests(&ast, &original, &[request]);
    assert!(observed.ok);
    let warning = observed.single_matches.entries[0]
        .diagnostic
        .as_ref()
        .expect("a warning");
    assert!(Arc::ptr_eq(&observed.diagnostics[0], warning));
    let rendered = render_project_json_document(&project_check_result_to_json_dict(
        &parsed,
        &observed.diagnostics,
        &Default::default(),
    ));
    let document: serde_json::Value = serde_json::from_str(&rendered).expect("JSON");
    assert_eq!(document["schema_version"], 2);
    assert_eq!(document["ok"], true);
    assert_eq!(document["diagnostics"][0]["severity"], "warning");
    let text = pietto_cli_core::cli::_format_diagnostic(warning, &pyvalue::PyStr::from("."));
    let text = text.as_str().expect("UTF-8");
    assert!(text.contains("PIE-S2337"), "{text}");
    assert!(text.to_lowercase().contains("warning"), "{text}");
}
