//! In-crate halves of the forbid ports of lane l5fp-plan2 (L5-FORGE-INDEX §4, Q2 (b)): Python
//! replaced report and plan stages with functions that fail if called; here the test-only
//! counters `project_sql_plan::constructions` and `project_sql_plan_requirements::calls` must
//! stay unchanged across the call under test. The public halves are in
//! `tests/forge_l5fp_plan2/`.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_ast::ast_nodes::Ast;
use pietto_project::_project::check::check_project_parse_only;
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
use pietto_qbir::_project::project_query_block_ir::build_project_query_block_ir;
use pietto_qbir::_project::project_query_block_ir_verification::{
    build_project_query_block_ir_analysis_bundle, verify_project_query_block_ir,
};

use crate::_project::project_sql_plan::build_project_sql_plan;
use crate::_project::project_sql_plan::constructions;
use crate::_project::project_sql_plan_inspection::inspect_project_sql_plan;
use crate::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use crate::_project::project_sql_plan_requirements::{
    build_project_sql_requirement_report, calls, inspect_project_sql_requirement_report,
    verify_project_sql_requirement_report,
};
use crate::_project::project_sql_plan_source_maps::{
    build_project_sql_source_map, inspect_project_sql_source_map, verify_project_sql_source_map,
};
use crate::_project::project_sql_plan_verification::{
    ProjectSQLPlanVerification, verify_project_sql_plan,
};
use crate::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use crate::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as Subject;

const BIND: ProjectSQLLiteralPolicy = ProjectSQLLiteralPolicy::BindSafeLiterals;

/// `corpus[name, BIND_SAFE_LITERALS]` up to its verified plan: the arena and the verification
/// (`tests/fixtures/{forge_l5fp_plan2,plan_reports}/<name>.pietto`; the joined cases with one direct-binary request
/// per join condition).
fn verified(name: &str) -> (Ast, Arc<ProjectSQLPlanVerification>) {
    verified_with(name, BIND)
}

/// `verified(name)` under `policy`.
fn verified_with(
    name: &str,
    policy: ProjectSQLLiteralPolicy,
) -> (Ast, Arc<ProjectSQLPlanVerification>) {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let own = fixtures.join(format!("forge_l5fp_plan2/{name}.pietto"));
    let path = match own.exists() {
        true => own,
        false => fixtures.join(format!("plan_reports/{name}.pietto")),
    };
    let source = std::fs::read_to_string(path).expect("source");
    let root = std::env::temp_dir().join(format!(
        "pietto_plan_l5fp_plan2_{}_{}",
        std::process::id(),
        CALLS.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).expect("dir");
    std::fs::write(
        root.join("pietto.toml"),
        "schema_version = 2\n[sources]\ninclude = [\"*.pietto\"]\n",
    )
    .expect("config");
    std::fs::write(root.join("main.pietto"), source).expect("source");
    let mut ast = Ast::new();
    let parsed = check_project_parse_only(
        &mut ast,
        &StrOrPath::Path(root.clone()),
        None,
        &BTreeSet::new(),
    );
    std::fs::remove_dir_all(&root).expect("cleanup");
    assert!(parsed.ok(), "{:?}", parsed.diagnostics);
    let semantic = build_empty_project_semantic_result(&mut ast, &parsed).expect("semantic");
    let ProjectCompletedSemanticResult::ProjectConcreteCompletedSemanticResult(mut completed) =
        build_project_completed_semantic_result(&mut ast, &semantic).expect("complete project")
    else {
        panic!("not concrete")
    };
    if ["join", "path", "partial_path", "set_membership"].contains(&name) {
        let entries = match &completed.roots.join_conditions {
            Conditions::ProjectJoinConditionSet(set) => set.entries.clone(),
            Conditions::ProjectJoinConditionCompletion(completion) => completion.entries.clone(),
        };
        let requests: Vec<_> = (entries.iter())
            .map(|condition| {
                Arc::new(ProjectSingleMatchRequest {
                    owner: condition.r#use.owner.clone(),
                    r#use: condition.r#use.clone(),
                    scope: ProjectSingleMatchScope::DirectBinary,
                    unit: ProjectSingleMatchUnit::ActualMatchedBagOccurrence,
                    condition: None,
                    input_pairs: None,
                })
            })
            .collect();
        completed = with_project_single_match_requests(&ast, &completed, &requests);
    }
    assert!(completed.ok, "{:?}", completed.diagnostics);
    let ir = build_project_query_block_ir(&completed, &ast).expect("ir");
    let bundle = build_project_query_block_ir_analysis_bundle(
        &verify_project_query_block_ir(&ir, &ast).expect("ir verification"),
    )
    .expect("bundle");
    let selected = (ir.owners.iter())
        .find(|o| o.identity.declared_name == "result")
        .expect("result")
        .clone();
    let plan = build_project_sql_plan(&ast, &completed, &bundle, &selected, policy).expect("plan");
    let checked =
        verify_project_sql_plan(&ast, &plan, &completed, &bundle, &selected, policy, None)
            .expect("verification");
    assert!(checked.verified(), "{:?}", checked.issues);
    (ast, checked)
}

/// The counts of `names`.
fn counts(names: &[&str]) -> Vec<usize> {
    names.iter().map(|name| calls::count(name)).collect()
}

/// tests/test_plan_demands.py::test_plan_verification_does_not_require_a_report
#[test]
fn test_plan_verification_does_not_require_a_report() {
    let names = [
        "build_project_sql_requirement_report",
        "verify_project_sql_requirement_report",
        "classify",
        "context_index",
        "index_members",
        "build_summary",
    ];
    let (ast, checked) = verified("row");
    let before = counts(&names);
    let again = verify_project_sql_plan(
        &ast,
        &checked.plan,
        &checked.completed,
        &checked.analysis_bundle,
        &checked.selected_owner,
        BIND,
        None,
    )
    .expect("verification");
    assert!(again.verified(), "{:?}", again.issues);
    assert_eq!(counts(&names), before, "plan verification read its report");
    assert!(matches!(checked.plan, Plan::ProjectSQLPlan(_)));
}

/// tests/test_plan_demands.py::test_no_downstream_construction_classification_or_provider_access
///
/// The plan constructors and the literal stage (`build`, `classify`) are counted here; the
/// upstream producers Python also forbade (semantic, IR, capability lookups) live in crates
/// below pietto-plan and are not observable from it (as l5fx-plan's forbid rows).
#[test]
fn test_no_downstream_construction_classification_or_provider_access() {
    let products: Vec<_> = [
        "literal_tags",
        "aggregate",
        "path",
        "hidden_order",
        "set_membership",
    ]
    .iter()
    .map(|name| {
        let (ast, source) = verified(name);
        let value = build_project_sql_requirement_report(&ast, &source).expect("report");
        let checked =
            verify_project_sql_requirement_report(&ast, &value, &source).expect("checked");
        assert!(checked.verified(), "{name}: {:?}", checked.issues);
        (ast, source, value, checked)
    })
    .collect();
    let literal = ["literals.build", "literals.classify"];
    let (plans, before) = (constructions::count(), counts(&literal));
    for (ast, source, _, _) in &products {
        let rebuilt = build_project_sql_requirement_report(ast, source).expect("rebuilt");
        let checked =
            verify_project_sql_requirement_report(ast, &rebuilt, source).expect("checked");
        assert!(checked.verified(), "{:?}", checked.issues);
    }
    assert_eq!(constructions::count(), plans, "the report built a plan");
    assert_eq!(
        counts(&literal),
        before,
        "the report rebuilt literal evidence"
    );
    let report = [
        "build_project_sql_requirement_report",
        "classify",
        "build_summary",
    ];
    let before = counts(&report);
    for (ast, source, value, checked) in &products {
        let again = verify_project_sql_requirement_report(ast, value, source).expect("again");
        assert!(again.verified(), "{:?}", again.issues);
        let view = inspect_project_sql_requirement_report(ast, checked).expect("view");
        assert!(std::ptr::eq(view.entries(), value.entries.as_slice()));
    }
    assert_eq!(
        counts(&report),
        before,
        "verification or inspection rebuilt the report"
    );
}

/// tests/test_plan_source_maps.py::test_no_reconstruction_source_reads_or_map_builders_in_independent_checks
///
/// Counted here: the plan and binding constructors (`constructions`), the target assessment
/// (`prepare_project_sql_target_request`, `build_project_sql_target_assessment`) and the map
/// stages. The other producers Python forbade (semantic, IR, capability lookups, parsing,
/// namespace resolution) live in crates below pietto-plan, and the source-map module holds no
/// file API (Python's `Path.read_text`/`read_bytes`).
#[test]
fn test_no_reconstruction_source_reads_or_map_builders_in_independent_checks() {
    let products: Vec<_> = [
        "literal_tags",
        "shared_window",
        "path",
        "hidden_order",
        "set_membership",
    ]
    .iter()
    .map(|name| {
        let (ast, source) = verified(name);
        let value = build_project_sql_source_map(&ast, &source).expect("map");
        let checked = verify_project_sql_source_map(&ast, &value, &source).expect("checked");
        assert!(checked.verified(), "{name}: {:?}", checked.issues);
        (ast, source, value, checked)
    })
    .collect();
    let upstream = [
        "target.prepare_project_sql_target_request",
        "target.build_project_sql_target_assessment",
    ];
    let (plans, before) = (constructions::count(), counts(&upstream));
    for (ast, source, _, _) in &products {
        let current = build_project_sql_source_map(ast, source).expect("current");
        let checked = verify_project_sql_source_map(ast, &current, source).expect("checked");
        assert!(checked.verified(), "{:?}", checked.issues);
    }
    assert_eq!(
        constructions::count(),
        plans,
        "the source map rebuilt a plan"
    );
    assert_eq!(
        counts(&upstream),
        before,
        "the source map assessed a target"
    );
    let builders = [
        "maps.build_project_sql_source_map",
        "maps._build_map",
        "maps.classify_origin",
        "maps.allocate_position",
    ];
    let before = counts(&builders);
    for (ast, source, value, checked) in &products {
        let again = verify_project_sql_source_map(ast, value, source).expect("again");
        assert!(again.verified(), "{:?}", again.issues);
        let Plan::ProjectSQLPlan(plan) = &source.plan else {
            panic!("no plan")
        };
        let view = inspect_project_sql_source_map(ast, checked).expect("view");
        let root = Subject::ProjectSQLPlanRef(plan.exports[0].r#ref.clone());
        let trace = view.explain(&root, true, None).expect("explain");
        assert!(!trace.origins.is_empty());
    }
    assert_eq!(
        counts(&builders),
        before,
        "an independent check rebuilt the map"
    );
}

/// tests/test_plan_source_maps.py::test_plan_and_report_remain_independent_optional_consumers
#[test]
fn test_plan_and_report_remain_independent_optional_consumers() {
    let names = [
        "maps.build_project_sql_source_map",
        "maps.verify_project_sql_source_map",
        "maps.membership",
        "maps.classify_origin",
    ];
    let (ast, checked) = verified("literal_tags");
    let before = counts(&names);
    let again = verify_project_sql_plan(
        &ast,
        &checked.plan,
        &checked.completed,
        &checked.analysis_bundle,
        &checked.selected_owner,
        BIND,
        None,
    )
    .expect("verification");
    assert!(again.verified(), "{:?}", again.issues);
    let value = build_project_sql_requirement_report(&ast, &checked).expect("report");
    let report = verify_project_sql_requirement_report(&ast, &value, &checked).expect("checked");
    assert!(report.verified(), "{:?}", report.issues);
    assert_eq!(
        counts(&names),
        before,
        "an optional product became a prerequisite"
    );
}

/// tests/test_plan_grouped.py::test_planning_and_verification_do_not_rebuild_semantics
///
/// Counted here: the aggregate record constructors (`plan.aggregate_records`, Python's
/// `__init__` of the five aggregate classes) and `scalar_nodes`/`scalar_children` across
/// verification and inspection. The semantic producers Python forbade during planning
/// (`aggregate_grouped_schema`, `aggregate_grouped_clause_facts`, `project_joined_aggregation`,
/// `project_scalar_namespaces`, `semantic.aggregates`) live in crates below pietto-plan and are
/// not observable from it; planning here only has to succeed.
#[test]
fn test_planning_and_verification_do_not_rebuild_semantics() {
    let preserve = ProjectSQLLiteralPolicy::PreserveLiterals;
    let (ast, checked) = verified_with("joined_aggregates", preserve);
    let Plan::ProjectSQLPlan(plan) = &checked.plan else {
        panic!("no plan")
    };
    let names = [
        "plan.aggregate_records",
        "row.scalar_nodes",
        "row.scalar_children",
    ];
    let before = counts(&names);
    let again = verify_project_sql_plan(
        &ast,
        &checked.plan,
        &checked.completed,
        &checked.analysis_bundle,
        &checked.selected_owner,
        preserve,
        None,
    )
    .expect("verification");
    assert!(again.verified(), "{:?}", again.issues);
    let view = inspect_project_sql_plan(&ast, &again).expect("view");
    assert!(std::ptr::eq(
        view.aggregations(),
        plan.aggregations.as_slice()
    ));
    assert_eq!(
        counts(&names),
        before,
        "verification rebuilt semantic authority"
    );
    assert!(
        counts(&names[..1])[0] > 0,
        "the aggregate records are counted"
    );
}

/// tests/test_plan_row_values.py::test_exact_stage_queries_and_no_construction_in_readers
///
/// Counted here: Python forbade `build_project_sql_plan`, `build_project_sql_bindings` and
/// `_blockers` (`constructions`) and `scalar_nodes`/`scalar_children` while verifying and
/// inspecting a fresh plan. The semantic producers it forbade while planning
/// (`module_semantic_fact_preservation`, `let_scope_facts`, `project_completed_semantics`,
/// `project_query_block_ir`, `semantic.expressions`) live in crates below pietto-plan and are
/// not observable from it; planning here only has to succeed. The stage queries are the public
/// half in `tests/forge_l5fp_plan2/test_plan_row_values.rs`.
#[test]
fn test_exact_stage_queries_and_no_construction_in_readers() {
    let preserve = ProjectSQLLiteralPolicy::PreserveLiterals;
    let (ast, checked) = verified_with("row", preserve);
    let Plan::ProjectSQLPlan(fresh) = &checked.plan else {
        panic!("no plan")
    };
    let names = ["row.scalar_nodes", "row.scalar_children"];
    let (plans, before) = (constructions::count(), counts(&names));
    let again = verify_project_sql_plan(
        &ast,
        &checked.plan,
        &checked.completed,
        &checked.analysis_bundle,
        &checked.selected_owner,
        preserve,
        None,
    )
    .expect("verification");
    assert!(again.verified(), "{:?}", again.issues);
    let view = inspect_project_sql_plan(&ast, &again).expect("view");
    assert!(Arc::ptr_eq(&view.plan, fresh));
    assert_eq!(constructions::count(), plans, "a reader built a plan");
    assert_eq!(counts(&names), before, "a reader rebuilt scalar nodes");
}
