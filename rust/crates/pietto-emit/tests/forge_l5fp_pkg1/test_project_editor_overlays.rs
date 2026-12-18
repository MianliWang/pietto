use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::project_sql_emission::{EmissionOutcome, emit_project_sql};
use pietto_emit::_project::project_sql_emission_cli::emit_project;
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_plan::build_project_sql_plan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_verification::verify_project_sql_plan;
use pietto_project::_project::check::check_project_parse_only;
use pietto_project::py::StrOrPath;
use pietto_project_core::_project::model::build_empty_project_semantic_result;
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, build_project_completed_semantic_result,
};
use pietto_project_core::_project::trusted_source::ProjectSource;
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};
use pyvalue::PyStr;

use crate::forge::{Record, cases};
use crate::forge_l5fp_pkg1::FIXTURE;

/// `probe.CONFIG`.
const CONFIG: &str = "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n";

/// The test's `tmp_path / "project"`: the config, the modules and `contract.json`.
fn project(record: &Record, name: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("forge_l5fp_pkg1_{}_{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    std::fs::write(root.join("pietto.toml"), CONFIG).expect("config");
    for (file, body) in &record.files {
        std::fs::write(root.join(file), body).expect("module");
    }
    std::fs::write(root.join("contract.json"), &record.contract).expect("contract");
    root
}

fn policy(record: &Record) -> ProjectSQLLiteralPolicy {
    match record.policy.as_str() {
        "preserve_literals" => ProjectSQLLiteralPolicy::PreserveLiterals,
        "bind_safe_literals" => ProjectSQLLiteralPolicy::BindSafeLiterals,
        other => panic!("policy {other}"),
    }
}

/// `(outcome.status, [error.message for error in outcome.cli_errors])`.
fn summary(outcome: &EmissionOutcome) -> (String, Vec<String>) {
    let messages = (outcome.cli_errors.iter())
        .map(|error| error.message.as_str().expect("UTF-8").to_owned())
        .collect();
    (outcome.status.clone(), messages)
}

/// `forge::build_case`'s stages over `root`, parsed with `overlays` (Python's
/// `functools.partial(check.check_project_parse_only, overlays=sources)`), then
/// `emit_project_sql`; also whether every parsed source is an editor overlay.
fn emitted(
    root: &Path,
    record: &Record,
    overlays: Option<&IndexMap<PyStr, String>>,
) -> (Arc<EmissionOutcome>, bool) {
    let mut ast = Ast::new();
    let parsed = check_project_parse_only(
        &mut ast,
        &StrOrPath::Path(root.to_path_buf()),
        overlays,
        &BTreeSet::new(),
    );
    assert!(parsed.ok(), "{:?}", parsed.diagnostics);
    let overlaid = (parsed.trusted_source_snapshots.iter())
        .all(|source| matches!(source, ProjectSource::ProjectOverlaySource(_)));
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantic");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(completed) =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
    else {
        panic!("probe completion has no concrete root")
    };
    let ast = Arc::new(ast);
    let ir = build_project_query_block_ir(&completed, &ast).expect("ir");
    let bundle = build_project_query_block_ir_analysis_bundle(
        &verify_project_query_block_ir(&ir, &ast).expect("verified ir"),
    )
    .expect("bundle");
    let owners: Vec<_> = (ir.owners.iter())
        .filter(|owner| owner.identity.declared_name == "result")
        .collect();
    assert_eq!(owners.len(), 1, "probe selection is not unique");
    let policy = policy(record);
    let plan = build_project_sql_plan(&ast, &completed, &bundle, owners[0], policy).expect("plan");
    let checked =
        verify_project_sql_plan(&ast, &plan, &completed, &bundle, owners[0], policy, None)
            .expect("plan verification");
    (
        emit_project_sql(&ast, &checked, record.contract.as_bytes(), None, None),
        overlaid,
    )
}

/// tests/test_project_editor_overlays.py::test_emission_refuses_an_overlay_by_type_even_with_the_disk_text
///
/// INDEX §4 stub: Python patches `emission_cli.check_project_parse_only` to parse with every
/// module also an overlay of its own disk text. Here that parse result is built and fed to the
/// emission stages directly: `emit_project` over the disk is VERIFIED, the overlay parse is
/// INPUT_REJECTED at emission's `require_trusted_sources` ("Invalid current planning roots."),
/// and the same stages over the plain parse of the same text are VERIFIED, so the source kind
/// is the only difference.
#[test]
fn test_emission_refuses_an_overlay_by_type_even_with_the_disk_text() {
    let groups = cases(
        FIXTURE,
        "test_project_editor_overlays",
        "test_emission_refuses_an_overlay_by_type_even_with_the_disk_text",
    );
    let record = &groups[0].1[0];
    let root = project(record, "emission");
    let (outcome, _) = emit_project(
        &PyStr::from(root.to_str().expect("UTF-8 root")),
        &"main.pietto".into(),
        "table",
        &"result".into(),
        "postgres",
        &"contract.json".into(),
        policy(record),
        false,
    );
    let Outcome::EmissionOutcome(outcome) = outcome else {
        panic!("not a project emission")
    };
    assert_eq!(summary(&outcome), ("VERIFIED".to_owned(), vec![]));

    let sources: IndexMap<PyStr, String> = (record.files.iter())
        .map(|(file, body)| (PyStr::from(file.as_str()), body.clone()))
        .collect();
    let (refused, overlaid) = emitted(&root, record, Some(&sources));
    assert!(overlaid, "every module is read from its overlay");
    assert_eq!(
        summary(&refused),
        (
            "INPUT_REJECTED".to_owned(),
            vec!["Invalid current planning roots.".to_owned()]
        )
    );
    let (plain, overlaid) = emitted(&root, record, None);
    assert!(!overlaid);
    assert_eq!(summary(&plain), ("VERIFIED".to_owned(), vec![]));
    let _ = std::fs::remove_dir_all(&root);
}
