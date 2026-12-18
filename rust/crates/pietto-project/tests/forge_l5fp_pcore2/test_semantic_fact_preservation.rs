//! `tests/test_semantic_fact_preservation.py`: the rows whose Python test monkeypatches an
//! internal predicate.

use pietto_project_core::_project::model::{
    ProjectRelationRowSchemaReason, ProjectRelationRowSchemaStatus,
};
use pietto_project_core::_project::module_semantic_fact_preservation::{
    _WindowAnalysis, forge_hooks,
};
use pietto_project_core::_project::project_completed_semantics::{
    ProjectCompletedSemanticResult, build_project_completed_semantic_result,
};

/// tests/test_semantic_fact_preservation.py::test_a_window_result_that_no_project_column_carries_fails_closed
///
/// The monkeypatched `_window_fact_matches_source` (an inject stub) is
/// `forge_hooks::WINDOW_FACT_MATCHES_SOURCE` (Q2 (b), feature `forge-hooks`).
#[test]
fn test_a_window_result_that_no_project_column_carries_fails_closed() {
    let source = "shape Row:\n    id: Int\n    amount: Int\n    category: Text | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        id\n        rn = row_number() window(\n            order by\n                id)\n";
    let project = crate::forge::Project::new(
        "unmatched-window-result",
        &[
            (
                "pietto.toml",
                "schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n",
            ),
            ("main.pietto", source),
        ],
    );
    *forge_hooks::WINDOW_FACT_MATCHES_SOURCE
        .lock()
        .expect("the hook") = Some(false);
    let (mut stages, semantic) = project.semantic();
    let completed = build_project_completed_semantic_result(&mut stages.ast, &semantic)
        .expect("complete project");
    *forge_hooks::WINDOW_FACT_MATCHES_SOURCE
        .lock()
        .expect("the hook") = None;
    // Python reads `.diagnostics` of whichever completed result comes back.
    let diagnostics = match &completed {
        ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(result) => {
            &result.diagnostics
        }
        ProjectCompletedSemanticResult::ProjectNonConcreteCompletedSemanticResult(result) => {
            &result.diagnostics
        }
    };
    assert_eq!(
        (diagnostics.iter())
            .map(|item| (
                item.code.as_str(),
                item.message.as_str().expect("a message"),
                item.location.line,
                item.location.column,
            ))
            .collect::<Vec<_>>(),
        [(
            "PIE-S2333",
            "Project relation semantic completion is unavailable: result",
            6,
            1,
        )]
    );
    let facts = semantic.module_semantic_facts.as_ref().expect("facts");
    let relations: Vec<_> = (facts.environments.iter())
        .flat_map(|environment| environment.relation_facts.iter())
        .filter(|fact| {
            fact.owner.identity.module_path.as_str() == Some("main.pietto")
                && fact.owner.identity.declared_name == "result"
        })
        .collect();
    assert_eq!(relations.len(), 1);
    let relation = relations[0];
    assert_eq!(
        (relation.state.status, relation.state.reason),
        (
            ProjectRelationRowSchemaStatus::Unknown,
            ProjectRelationRowSchemaReason::InvalidWindowOutput
        )
    );
    assert_eq!(relation.window_outputs.len(), 1);
    let output = &relation.window_outputs[0];
    let Some(_WindowAnalysis::WindowExpressionUnsupported(analysis)) = &output.analysis else {
        panic!("an unsupported analysis");
    };
    assert_eq!(analysis.reason, "window result has no project row column");
    assert!(output.project_fact.is_none());
    assert!(output.retained_project_fact.is_none());
    assert!(output.diagnostics.is_empty());
}
