//! In-crate halves of the forbid ports of lane l5fx-plan (L5-FORGE-INDEX §4, Q2 (b)): Python
//! replaced functions with ones that fail if called, then built a plan or verified and
//! inspected one. Here `constructions` counts the calls of `build_project_sql_plan`,
//! `build_project_sql_bindings`, `_blockers` and the result stage `build`, and
//! `pietto_semantic::forge_counters` (feature `forge-counters`, dev-dependencies only) counts
//! the upstream functions by Python's `module.function` name; the guarded stage must add no
//! call to either. The public halves are in `tests/forge_l5fx_plan/`.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

use std::collections::{BTreeMap, BTreeSet};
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
use pietto_semantic::forge_counters::calls;

use crate::_project::project_sql_plan::constructions::count;
use crate::_project::project_sql_plan::{
    EXPRESSION_LIMIT, TOO_LARGE, build_project_sql_bindings, build_project_sql_plan,
};
use crate::_project::project_sql_plan_inspection::{
    inspect_project_sql_bindings, inspect_project_sql_plan,
};
use crate::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use crate::_project::project_sql_plan_verification::{
    verify_project_sql_bindings, verify_project_sql_plan,
};
use crate::py::ProjectSQLBindingsOrProjectSQLPlanUnavailable as Bindings;
use crate::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;

const POLICY: ProjectSQLLiteralPolicy = ProjectSQLLiteralPolicy::PreserveLiterals;

/// The upstream calls named in `forbidden` made since `before`.
fn new_calls(
    before: &BTreeMap<&'static str, usize>,
    forbidden: &[&'static str],
) -> Vec<(&'static str, usize)> {
    let now = calls();
    (forbidden.iter())
        .map(|name| {
            (
                *name,
                now.get(name).unwrap_or(&0) - before.get(name).unwrap_or(&0),
            )
        })
        .filter(|(_, added)| *added > 0)
        .collect()
}

/// The plan and bindings of the owner `result` of `source` (`joined`: one direct-binary
/// request per join condition): building the plan calls none of `build_forbidden`, and their
/// verification and inspection construct nothing and call none of `build_forbidden` or
/// `verify_forbidden`.
fn verify_without_construction(
    source: &str,
    joined: bool,
    build_forbidden: &[&'static str],
    verify_forbidden: &[&'static str],
) {
    let (ast, completed, bundle, selected) = roots(source, joined);
    let before = count();
    let upstream = calls();
    assert!(
        upstream.contains_key("project_query_block_ir.build_project_query_block_ir"),
        "the upstream counters see calls"
    );
    let plan = build_project_sql_plan(&ast, &completed, &bundle, &selected, POLICY).expect("plan");
    assert_eq!(
        new_calls(&upstream, build_forbidden),
        [],
        "plan building reconstructed"
    );
    let bindings =
        build_project_sql_bindings(&ast, &completed, &bundle, &selected).expect("bindings");
    assert!(
        matches!(plan, Plan::ProjectSQLPlan(_))
            && matches!(bindings, Bindings::ProjectSQLBindings(_))
    );
    let built = count();
    assert!(built > before, "the counter sees construction");
    let upstream = calls();
    let checked =
        verify_project_sql_plan(&ast, &plan, &completed, &bundle, &selected, POLICY, None)
            .expect("verification");
    assert!(checked.verified(), "{:?}", checked.issues);
    inspect_project_sql_plan(&ast, &checked).expect("inspection");
    let checked = verify_project_sql_bindings(&ast, &bindings, &completed, &bundle, &selected)
        .expect("binding verification");
    assert!(checked.verified(), "{:?}", checked.issues);
    inspect_project_sql_bindings(&ast, &checked).expect("binding inspection");
    assert_eq!(count(), built, "verification or inspection constructed");
    let forbidden = [build_forbidden, verify_forbidden].concat();
    assert_eq!(
        new_calls(&upstream, &forbidden),
        [],
        "verification reconstructed"
    );
}

/// The parsed, completed and analysed roots of `source` and its owner `result` (`joined`: one
/// direct-binary request per join condition).
fn roots(
    source: &str,
    joined: bool,
) -> (
    Ast,
    Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    Arc<pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle>,
    Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
){
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "pietto_plan_forge_{}_{}",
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
    if joined {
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
    (ast, completed, bundle, selected)
}

/// tests/test_plan_selected_scan.py::test_verifier_and_inspection_never_call_construction
#[test]
fn test_verifier_and_inspection_never_call_construction() {
    verify_without_construction(
        "shape Row:\n    id: Int\n    name: Text | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"public.users\")\nquery result:\n    from rows\n    select:\n        label = name\n        id\n",
        false,
        &[],
        &[
            "project_completed_semantics.build_project_completed_semantic_result",
            "project_query_block_ir.build_project_query_block_ir",
        ],
    );
}

/// tests/test_plan_named_producers.py::test_binding_verifier_and_context_do_not_call_allocators
#[test]
fn test_binding_verifier_and_context_do_not_call_allocators() {
    verify_without_construction(
        "shape Row:\n    id: Int\n    name: Text | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"public.users\")\ntable first:\n    from rows\n    select:\n        a = name\n        b = name\n        key = id\ntable second:\n    from first\n    select:\n        renamed = b\n        id = key\nquery result:\n    from second\n    select:\n        id\n        value = renamed\n",
        false,
        &[],
        &[],
    );
}

/// tests/test_plan_result_bounds.py::test_no_downstream_resolution_equivalence_or_fd_reconstruction
#[test]
fn test_no_downstream_resolution_equivalence_or_fd_reconstruction() {
    verify_without_construction(
        "shape Row:\n    value: Int\n    by_value = unique(value)\n    hidden: Float | None\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select distinct:\n        value\n        w = row_number() window(order by value)\n    qualify:\n        row_number() window(order by value) <= 2\n    order by:\n        value + value\n        hidden desc\n        value asc\n    limit 1\n",
        false,
        &[
            "project_final_outputs._distinct_ordering",
            "project_final_outputs._validate_distinct_order_proofs",
            "project_final_outputs._prepare_relation_order_inputs",
            "project_final_outputs._no_join_relation_ordering",
            "project_final_outputs._analyze_no_join_scalar",
            "project_ir_relational_properties.strictly_determines_output",
            "project_ir_relational_properties.strict_output_fd_closure",
            "semantic.expressions.infer_row_expression",
            "project_completed_semantics._completed_order_facts",
            "project_completed_semantics._completed_row_references",
            "module_semantic_fact_preservation._expression_reference_facts",
            "module_semantic_fact_preservation._order_expression_reference_facts",
            "module_semantic_fact_preservation._expression_reference_candidates",
            "row_expression_type_facts.build_project_row_expression_value_types",
            "ProjectRowEquivalence.__post_init__",
            "ProjectRowEquivalenceField.__post_init__",
        ],
        &[],
    );
}

/// tests/test_plan_join_scopes.py::test_no_semantic_or_proof_reconstruction_and_no_verifier_allocation
#[test]
fn test_no_semantic_or_proof_reconstruction_and_no_verifier_allocation() {
    verify_without_construction(
        "shape LeftRow:\n    id: Int\n    key = unique(id)\nshape RightRow:\n    id: Int\n    key = unique(id)\nsource lhs: LeftRow = postgres.table(\"lhs\")\nsource rhs: RightRow = postgres.table(\"rhs\")\nrelationship Link(l: LeftRow, r: RightRow):\n    l.id == r.id\nquery result:\n    from lhs\n    let mid = rhs\n    inner join mid on Link(lhs, mid)\n    let r = lhs\n    inner join r on Link(r, mid)\n    select:\n        id = lhs.id\n",
        true,
        &[
            "semantic.expressions.infer_row_expression",
            "project_scalar_namespaces.resolve_project_joined_namespace_reference",
            "project_scalar_namespaces.build_project_joined_let_namespaces",
            "project_scalar_namespaces.analyze_project_joined_namespace_expression",
            "project_single_match._single_boundary_proofs",
            "project_single_match._right_proofs",
            "project_join_conditions.build_project_join_conditions",
            "project_join_conditions.rebuild_project_join_condition",
            "project_query_block_ir.build_project_query_block_ir",
        ],
        &[],
    );
}

/// Phase88 88A (J3, D11): the rewriter and the independent check build nothing and call no FD
/// closure, row equivalence, single-match proof building, QBIR construction or key and FD
/// construction (where provenance is computed); plan building and verification never consult
/// effect catalog v1, which only the rewriter and the check read.
#[test]
fn test_rewriter_and_check_neither_search_nor_compute_provenance() {
    use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as E;
    use crate::_project::project_sql_plan_rewrites::{
        ProjectSQLRewrite, ProjectSQLRewriteEvidence as Evidence, ProjectSQLRewriteRecord,
        ProjectSQLRewriteRefusal, ProjectSQLRewriteRule, ProjectSQLRewriteRuleSet,
        check_project_sql_rewrite, rewrite_project_sql_plan,
    };
    use pietto_project_core::_project::project_ir_properties::ProjectIREffectCatalogOperation;
    const CATALOG: &str = "project_ir_properties.effect_catalog_v1";
    const FORBIDDEN: &[&str] = &[
        "project_ir_relational_properties.strict_output_fd_closure",
        "project_ir_relational_properties.strictly_determines_output",
        "ProjectRowEquivalence.__post_init__",
        "ProjectRowEquivalenceField.__post_init__",
        "ProjectRowEquivalenceInput.__post_init__",
        "project_single_match._single_boundary_proofs",
        "project_single_match._right_proofs",
        "project_query_block_ir.build_project_query_block_ir",
        "ProjectIROutputCandidateKey.__post_init__",
        "ProjectIROutputValueFD.__post_init__",
    ];
    let (ast, completed, bundle, selected) = roots(
        "shape Row:\n    id: Int\n    v: Int | None\nsource rows: Row = postgres.table(\"rows\")\nsource others: Row = postgres.table(\"others\")\ntable r:\n    from others\n    select:\n        v\ntable g:\n    from others\n    group by:\n        v\n    select:\n        v\n        n = count()\ntable d:\n    from g\n    select distinct:\n        v\nquery result:\n    from rows\n    where id > 0 and v not in r and v in d\n    select distinct:\n        id\n",
        false,
    );
    let upstream = calls();
    assert!(
        FORBIDDEN.iter().any(|name| upstream.contains_key(name)),
        "the upstream counters see key construction"
    );
    let plan = build_project_sql_plan(&ast, &completed, &bundle, &selected, POLICY).expect("plan");
    let checked =
        verify_project_sql_plan(&ast, &plan, &completed, &bundle, &selected, POLICY, None)
            .expect("verification");
    assert!(checked.verified(), "{:?}", checked.issues);
    assert_eq!(
        new_calls(&upstream, &[CATALOG]),
        [],
        "the default consulted the catalog"
    );
    let Plan::ProjectSQLPlan(plan) = plan else {
        panic!("plan unavailable")
    };
    let built = count();
    let upstream = calls();
    let rewrite = rewrite_project_sql_plan(&ast, &plan, ProjectSQLRewriteRuleSet::V1);
    // R1 certifies the WHERE's `not in`, R3 `d`'s DISTINCT over its GROUP BY key; the check
    // passes over their certificates.
    assert_eq!(rewrite.records.len(), 2, "R1's and R3's sites");
    assert_eq!(check_project_sql_rewrite(&ast, &plan, &rewrite), Ok(()));
    // A certificate that passes every shared check (so the check reads the catalog) and fails
    // R1's premises (another shape).
    let membership = (plan.expressions.iter())
        .find_map(|e| match e {
            E::ProjectSQLRelationMembership(m) => Some((e.r#ref().clone(), m.value.clone())),
            _ => None,
        })
        .expect("the WHERE's membership");
    let forged = ProjectSQLRewrite {
        rule_set: ProjectSQLRewriteRuleSet::V1,
        records: vec![Arc::new(ProjectSQLRewriteRecord {
            rule: ProjectSQLRewriteRule::R1,
            rule_set: ProjectSQLRewriteRuleSet::V1,
            occurrences: vec![membership.0],
            evidence: vec![
                Evidence::Plan(plan.filters[0].r#ref.clone()),
                Evidence::Effect(membership.1, ProjectIREffectCatalogOperation::FieldRead),
            ],
        })],
    };
    assert_eq!(
        check_project_sql_rewrite(&ast, &plan, &forged),
        Err(ProjectSQLRewriteRefusal::Premise)
    );
    assert!(
        new_calls(&upstream, &[CATALOG]).len() == 1,
        "the check reads the catalog"
    );
    assert_eq!(count(), built, "the rewriter or the check constructed");
    assert_eq!(
        new_calls(&upstream, FORBIDDEN),
        [],
        "the rewriter or the check searched"
    );
}

/// The plan stops at its limit, before it holds one expression more.
#[test]
fn a_plan_past_its_limit_of_expressions_is_refused() {
    let (ast, completed, bundle, selected) = roots(
        "shape Row:\n    id: Int\n\nsource rows: Row = postgres.table(\"app.rows\")\n\n\
         query result:\n    from rows\n    select v = id + id + id\n",
        false,
    );
    let build = || build_project_sql_plan(&ast, &completed, &bundle, &selected, POLICY);
    let Ok(Plan::ProjectSQLPlan(plan)) = build() else {
        panic!("a plan");
    };
    let count = plan.expressions.len();
    assert!(count >= 5, "{count}");
    EXPRESSION_LIMIT.set(count);
    assert!(build().is_ok());
    EXPRESSION_LIMIT.set(count - 1);
    assert_eq!(build().err().expect("past the limit").class, TOO_LARGE);
}
