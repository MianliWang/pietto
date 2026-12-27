//! `tests/test_semantic_window_computation.py`: the joined window stage of a project
//! (`project_joined_windows`): forged namespaces, resolutions and dependencies, and the stage's
//! exact internal objects (l5tsem4's `port-crate` rows). Rows of this lane only; the common
//! kernel rows are in pietto-semantic `tests/forge_l5fp_pcore1.rs`.

use std::sync::Arc;

use pietto_ast::ast_nodes::{Definition, Id, NameExpr, WindowExpr};
use pietto_diag::errors::Severity;
use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleCandidateBucketStatus;
use pietto_project_core::_project::project_completion::ProjectEffectiveOutputEntry;
use pietto_project_core::_project::project_ir_properties::ProjectIRPropertyAvailability;
use pietto_project_core::_project::project_joined_aggregation::{
    ProjectJoinedAggregationResult, ProjectJoinedSelectedOutputIssueKind,
};
use pietto_project_core::_project::project_joined_row_filter::{
    ProjectJoinedRowFilterResult, ProjectJoinedRowMultiplicity,
};
use pietto_project_core::_project::project_joined_windows::{
    _Computation, ProjectConcreteJoinedWindowStage, ProjectConcreteWindowComputation,
    ProjectHiddenWindowComputationResult, ProjectJoinedWindowInputBindingKind,
    ProjectJoinedWindowInputNamespace, ProjectJoinedWindowStageKind,
    ProjectJoinedWindowStageNonConcreteReason, ProjectJoinedWindowStageResult,
    ProjectNonConcreteJoinedWindowStage, ProjectNonConcreteWindowComputation,
    ProjectWindowComputationResult, ProjectWindowComputationSiteKind,
    ProjectWindowDependencyOccurrence, analyze_hidden_project_window_computation,
};
use pietto_project_core::_project::window_semantics::WindowDependencyRole;
use pietto_project_core::py::{
    DefinitionOrValuesRelationDefEtcab6652 as OccDef, NameExprOrDottedNameExpr,
    ProjectConcreteJoinedAggregationOrProjectConcreteJoinedWindowStageEtc863fda as Root,
    ProjectJoinedWindowInputNamespaceOrProjectJoinedWindowInputBindingEtcfe7e2a as Target,
};
use pietto_semantic::semantic::window_semantics::WindowComponentOrigin;

use super::sm;
use crate::forge::py_panic;

/// `WINDOW_SOURCE`: `_pietto_project_join_aggregate.PROJECT_SOURCE` plus the file's windows.
const WINDOW_SOURCE: &str = include_str!("window_computation.pietto");

/// The owner name of a stage result (`result.input_aggregation.input_filter.entry.owner`).
fn owner_name(result: &ProjectJoinedWindowStageResult) -> String {
    let entry = match result {
        ProjectJoinedWindowStageResult::ProjectConcreteJoinedWindowStage(stage) => {
            stage.input_aggregation.input_filter.entry.clone()
        }
        ProjectJoinedWindowStageResult::ProjectNonConcreteJoinedWindowStage(stage) => {
            match &stage.input_aggregation {
                ProjectJoinedAggregationResult::ProjectConcreteJoinedAggregation(a) => {
                    a.input_filter.entry.clone()
                }
                ProjectJoinedAggregationResult::ProjectNonConcreteJoinedAggregation(a) => {
                    match &a.input_filter {
                        ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(f) => {
                            f.entry.clone()
                        }
                        ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(f) => {
                            f.entry.clone()
                        }
                    }
                }
            }
        }
    };
    entry.owner.identity.declared_name.clone()
}

/// The stage results of `name`.
fn results(one: &sm::One, name: &str) -> Vec<ProjectJoinedWindowStageResult> {
    (one.completed.effective_outputs.current_tails.iter())
        .flat_map(|tail| tail.window_set.results.iter())
        .filter(|result| owner_name(result) == name)
        .cloned()
        .collect()
}

/// `_stage(built, name)`: the one stage result of `name`.
fn result(one: &sm::One, name: &str) -> ProjectJoinedWindowStageResult {
    let matches = results(one, name);
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

/// `_stage(built, name)`, asserted non-concrete.
fn refused(one: &sm::One, name: &str) -> Arc<ProjectNonConcreteJoinedWindowStage> {
    match result(one, name) {
        ProjectJoinedWindowStageResult::ProjectNonConcreteJoinedWindowStage(stage) => stage,
        ProjectJoinedWindowStageResult::ProjectConcreteJoinedWindowStage(_) => {
            panic!("concrete: {name}")
        }
    }
}

/// `_codes(result)`: the error codes of a stage's diagnostics.
fn codes(stage: &ProjectNonConcreteJoinedWindowStage) -> Vec<String> {
    (stage.diagnostics.iter())
        .filter(|diagnostic| diagnostic.severity == Severity::Error)
        .map(|diagnostic| diagnostic.code.clone())
        .collect()
}

/// `stage.computations[index].site.expression`.
fn selected_expression(stage: &ProjectConcreteJoinedWindowStage, index: usize) -> Id<WindowExpr> {
    stage.computations[index].site.expression
}

/// `a is b` over two tuples of shared objects.
fn same<T>(a: &[Arc<T>], b: &[Arc<T>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// The window analysis of a concrete computation (`computation.analysis`).
fn analysis(
    computation: &ProjectConcreteWindowComputation,
) -> &Arc<pietto_semantic::semantic::window_semantics::WindowComputationAnalysis> {
    match &computation.analysis {
        _Computation::WindowComputationAnalysis(analysis) => analysis,
        _Computation::AggregateWindowComputation(_) => panic!("an aggregate window"),
    }
}

/// `_stage(built, name)`, asserted concrete.
fn stage(one: &sm::One, name: &str) -> Arc<ProjectConcreteJoinedWindowStage> {
    let matches: Vec<_> = (one.completed.effective_outputs.current_tails.iter())
        .flat_map(|tail| tail.window_set.results.iter())
        .filter_map(|result| match result {
            ProjectJoinedWindowStageResult::ProjectConcreteJoinedWindowStage(stage)
                if stage
                    .input_aggregation
                    .input_filter
                    .entry
                    .owner
                    .identity
                    .declared_name
                    == name =>
            {
                Some(stage.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

/// `replace(computation, ...)`: a field-for-field copy the test changes.
fn copy(c: &ProjectConcreteWindowComputation) -> ProjectConcreteWindowComputation {
    ProjectConcreteWindowComputation {
        site: c.site.clone(),
        input_namespace: c.input_namespace.clone(),
        resolutions: c.resolutions.clone(),
        analysis: c.analysis.clone(),
        dependencies: c.dependencies.clone(),
        semantic_provenance: c.semantic_provenance.clone(),
        diagnostics: c.diagnostics.clone(),
    }
}

/// tests/test_semantic_window_computation.py::test_exact_namespace_and_dependency_carriers_reject_lossy_grafts
#[test]
fn test_exact_namespace_and_dependency_carriers_reject_lossy_grafts() {
    let one = sm::completed("window_lossy_grafts", WINDOW_SOURCE);
    let ast = &one.ast;
    let stage = stage(&one, "window_joined_ok");
    let pre = &stage.pre_window;
    assert_py_err!(
        ProjectJoinedWindowInputNamespace::new(ast, &pre.aggregation, pre.bindings[1..].to_vec()),
        ValueError,
        "complete and ordered"
    );
    let computation = &stage.computations[0];
    let forged = ProjectConcreteWindowComputation {
        resolutions: computation.resolutions[1..].to_vec(),
        ..copy(computation)
    };
    assert_py_err!(
        py_panic(|| forged.__post_init__(ast)),
        ValueError,
        "cover exact input occurrences"
    );
    let cloned_namespace =
        ProjectJoinedWindowInputNamespace::new(ast, &pre.aggregation, pre.bindings.clone())
            .expect("valid window namespace");
    let relation = &computation.dependencies[0];
    assert_eq!(relation.role, WindowDependencyRole::RelationInput);
    let grafted = ProjectWindowDependencyOccurrence {
        site: relation.site.clone(),
        global_ordinal: relation.global_ordinal,
        role_ordinal: relation.role_ordinal,
        role: relation.role,
        expression: relation.expression,
        target: Target::ProjectJoinedWindowInputNamespace(cloned_namespace),
        location: relation.location.clone(),
    };
    // Python's `replace(relation_dependency, target=...)` runs outside `pytest.raises`: it holds.
    grafted.__post_init__(ast);
    let mut dependencies = computation.dependencies.clone();
    dependencies[0] = Arc::new(grafted);
    let forged = ProjectConcreteWindowComputation {
        dependencies,
        ..copy(computation)
    };
    assert_py_err!(
        py_panic(|| forged.__post_init__(ast)),
        ValueError,
        "exact role and targets"
    );
}

/// tests/test_semantic_window_computation.py::test_selected_and_hidden_site_identity_domains_are_exact
#[test]
fn test_selected_and_hidden_site_identity_domains_are_exact() {
    let mut one = sm::completed("window_site_identity", WINDOW_SOURCE);
    let stage = stage(&one, "window_joined_ok");
    let selected = stage.computations[0].clone();
    let OccDef::Definition(Definition::QueryDef(definition)) =
        stage.input_aggregation.input_filter.entry.owner.definition
    else {
        panic!("not a QueryDef")
    };
    let ast = &one.ast;
    assert_eq!(
        selected.site.kind,
        ProjectWindowComputationSiteKind::SelectedOutput
    );
    assert!(
        matches!(&selected.site.root, Root::ProjectConcreteJoinedAggregation(root) if Arc::ptr_eq(root, &stage.input_aggregation))
    );
    assert_eq!(
        selected.site.item,
        Some(ast.get(definition).select_items[1])
    );
    let occurrence = selected.site.occurrence.clone().expect("an occurrence");
    assert!(Arc::ptr_eq(
        &occurrence,
        &stage.selected_results[0].occurrence
    ));
    assert_eq!(
        occurrence.source_id,
        stage.named_namespace.query_block.source_id
    );
    assert_eq!(occurrence.relation_name, ast.get(definition).name);
    assert_eq!(occurrence.selected_output_ordinal, 1);
    assert_eq!(occurrence.span, ast.get(selected.site.expression).span);

    let hidden =
        analyze_hidden_project_window_computation(&mut one.ast, &stage, selected.site.expression);
    let ProjectHiddenWindowComputationResult::ProjectConcreteWindowComputation(hidden) = hidden
    else {
        panic!("hidden is not concrete")
    };
    assert_eq!(
        hidden.site.kind,
        ProjectWindowComputationSiteKind::HiddenInline
    );
    assert!(
        matches!(&hidden.site.root, Root::ProjectConcreteJoinedWindowStage(root) if Arc::ptr_eq(root, &stage))
    );
    assert_eq!(hidden.site.item, None);
    assert_eq!(hidden.site.selected_output_ordinal, None);
    assert!(hidden.site.occurrence.is_none());
    assert!(
        !stage
            .computations
            .iter()
            .any(|item| Arc::ptr_eq(item, &hidden))
    );
    assert!(same(
        &stage.post_window.selected_results,
        &stage.selected_results
    ));
}

/// tests/test_semantic_window_computation.py::test_exact_query_block_and_named_dag_are_reused
#[test]
fn test_exact_query_block_and_named_dag_are_reused() {
    let one = sm::completed("window_named_dag", WINDOW_SOURCE);
    let ast = &one.ast;
    let stage = stage(&one, "window_named_ok");
    let bridge = &stage
        .input_aggregation
        .input_filter
        .namespace
        .binding_environment
        .scalar_environment
        .query_block
        .owner_bridge;
    let named = &stage.named_namespace;
    assert!(Arc::ptr_eq(&named.query_block, &bridge.query_block));
    let declared = |declaration: Id<pietto_ast::ast_nodes::NamedWindowDeclaration>| {
        ast.get(declaration).name.clone()
    };
    assert_eq!(
        (named.templates.iter())
            .map(|item| declared(item.declaration))
            .collect::<Vec<_>>(),
        ["framed", "alias", "ordered", "later"]
    );
    let order: Vec<_> = (named.resolution_order.iter())
        .map(|occurrence| {
            let template = (named.templates.iter())
                .find(|template| Arc::ptr_eq(&template.occurrence, occurrence))
                .expect("a template");
            declared(template.declaration)
        })
        .collect();
    assert_eq!(order, ["ordered", "alias", "framed", "later"]);
    let [direct, extended, framed] = &stage.computations[..] else {
        panic!("three computations")
    };
    for computation in [direct, extended, framed] {
        assert!(computation.analysis.resolved_named_use().is_some());
    }
    let alias = named.template_for_name(ast, "alias").expect("alias");
    let ordered = named.template_for_name(ast, "ordered").expect("ordered");
    let framed_template = named.template_for_name(ast, "framed").expect("framed");
    let target = |computation: &ProjectConcreteWindowComputation| {
        computation
            .semantic_provenance
            .named_target
            .clone()
            .expect("a named target")
    };
    assert!(Arc::ptr_eq(&target(direct), &alias.occurrence));
    assert!(Arc::ptr_eq(&target(extended), &ordered.occurrence));
    assert!(Arc::ptr_eq(&target(framed), &framed_template.occurrence));
    let provenance = &framed.semantic_provenance;
    assert_eq!(provenance.order_origin, WindowComponentOrigin::Inherited);
    assert_eq!(provenance.frame_origin, WindowComponentOrigin::Inherited);
    assert_eq!(provenance.order_origin.value(), "inherited");
    let frame_provenance = (framed_template.frame_provenance.clone()).expect("frame provenance");
    assert_eq!(frame_provenance.origin.value(), "locally_authored");
    assert!(provenance.nth_direction.is_some() && provenance.nth_direction_is_explicit);
    assert!(provenance.null_treatment.is_some() && provenance.null_treatment_is_explicit);
}

/// tests/test_semantic_window_computation.py::test_named_namespace_failures_precede_function_computation
#[test]
fn test_named_namespace_failures_precede_function_computation() {
    let one = sm::completed("window_named_failures", WINDOW_SOURCE);
    for (name, code) in [
        ("window_named_conflict", "PIE-S2113"),
        ("window_named_dangling", "PIE-S2111"),
        ("window_named_cycle", "PIE-S2112"),
    ] {
        let result = refused(&one, name);
        assert_eq!(
            result.reason,
            ProjectJoinedWindowStageNonConcreteReason::NamedNamespaceNonConcrete,
            "{name}"
        );
        // `type(result.named_failure) is NamedWindowResolutionFailure`: the field's Rust type.
        assert!(result.named_failure.is_some(), "{name}");
        assert!(result.attempts.is_empty(), "{name}");
        // `result.post_window is None`: the non-concrete stage's `post_window` is `()`.
        assert_eq!(codes(&result), [code], "{name}");
    }
}

/// tests/test_semantic_window_computation.py::test_joined_input_is_occurrence_safe_and_let_admission_is_bounded
#[test]
fn test_joined_input_is_occurrence_safe_and_let_admission_is_bounded() {
    let mut one = sm::completed("window_joined_input", WINDOW_SOURCE);
    let good = stage(&one, "window_joined_ok");
    assert!(good.named_namespace.declarations.is_empty());
    let bindings = &good.pre_window.bindings;
    let lets: Vec<_> = (bindings.iter())
        .filter(|binding| binding.kind == ProjectJoinedWindowInputBindingKind::FieldBackedLet)
        .map(|binding| binding.name.as_str())
        .collect();
    assert_eq!(lets, ["direct", "chain"]);
    assert!(!bindings.iter().any(|binding| binding.name == "computed"));
    assert!(
        bindings
            .iter()
            .any(|binding| binding.qualifier.as_deref() == Some("event") && binding.name == "id")
    );
    assert!(
        !bindings
            .iter()
            .any(|binding| binding.qualifier.as_deref() == Some("events"))
    );
    let order_item = analysis(&good.computations[0]).order_bindings[0].order_item;
    let order_expression = one.ast.get(order_item).expression;
    let span = (one.ast.node(order_expression.raw()).span().cloned()).expect("a span");
    let bare = NameExprOrDottedNameExpr::NameExpr(one.ast.push(NameExpr {
        span,
        name: "account_id".to_owned(),
    }));
    let bare_unique = good.pre_window.candidates(&one.ast, &bare);
    assert!(bare_unique.len() == 1 && bare_unique[0].name == "account_id");

    for name in ["window_ambiguous", "window_relation_fallback"] {
        refused(&one, name);
    }
    // A key that is computed belongs to a query of its own, which has the JOIN.
    assert!(results(&one, "window_computed_let").is_empty());
    let ambiguous = refused(&one, "window_ambiguous");
    assert_eq!(
        ambiguous.reason,
        ProjectJoinedWindowStageNonConcreteReason::SelectedComputationNonConcrete
    );
    let ProjectWindowComputationResult::ProjectNonConcreteWindowComputation(attempt) =
        &ambiguous.attempts[0]
    else {
        panic!("the first attempt is concrete")
    };
    let resolution = (attempt.resolutions.iter())
        .find(|item| {
            matches!(item.expression, NameExprOrDottedNameExpr::NameExpr(name) if one.ast.get(name).name == "id")
        })
        .expect("the bare id read");
    assert_eq!(
        resolution.status,
        ProjectModuleCandidateBucketStatus::Ambiguous
    );
    assert_eq!(resolution.candidates.len(), 2);
    assert!(resolution.target.is_none());
}

/// tests/test_semantic_window_computation.py::test_grouped_inputs_are_exact_stage_outputs_and_group_key_let_aliases
#[test]
fn test_grouped_inputs_are_exact_stage_outputs_and_group_key_let_aliases() {
    let one = sm::completed("window_grouped_inputs", WINDOW_SOURCE);
    let good = stage(&one, "window_grouped_ok");
    let bindings = &good.pre_window.bindings;
    assert_eq!(
        bindings.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(),
        ["event_id", "total", "key", "key_chain"]
    );
    assert_eq!(
        bindings.iter().map(|b| b.kind).collect::<Vec<_>>(),
        [
            ProjectJoinedWindowInputBindingKind::GroupKey,
            ProjectJoinedWindowInputBindingKind::AggregateResult,
            ProjectJoinedWindowInputBindingKind::GroupKeyBackedLet,
            ProjectJoinedWindowInputBindingKind::GroupKeyBackedLet,
        ]
    );
    assert!(bindings.iter().all(|b| b.qualifier.is_none()));
    let targets: Vec<_> = (good.computations.iter())
        .flat_map(|computation| computation.dependencies.iter())
        .filter(|dependency| dependency.role != WindowDependencyRole::RelationInput)
        .map(|dependency| match &dependency.target {
            Target::ProjectJoinedWindowInputBinding(binding) => binding.name.clone(),
            _ => panic!("a non-binding target"),
        })
        .collect();
    assert_eq!(
        targets,
        ["key_chain", "total", "total", "total", "event_id"]
    );
    // Each needs a query of its own for its groups: the first is refused there, as its key is
    // no GROUP BY key.
    for name in ["window_grouped_raw_input", "window_grouped_qualified_input"] {
        assert!(results(&one, name).is_empty(), "{name}");
    }
}

/// tests/test_semantic_window_computation.py::test_global_and_upstream_terminals_remain_fail_closed
#[test]
fn test_global_and_upstream_terminals_remain_fail_closed() {
    let one = sm::completed("window_global_upstream", WINDOW_SOURCE);
    let absent = stage(&one, "global_safe");
    assert_eq!(absent.kind, ProjectJoinedWindowStageKind::Absent);
    assert!(absent.computations.is_empty());
    assert!(absent.post_window.selected_results.is_empty());
    let global = refused(&one, "window_global");
    assert_eq!(
        global.reason,
        ProjectJoinedWindowStageNonConcreteReason::UpstreamAggregationNonConcrete
    );
    assert!(global.attempts.is_empty());
    let ProjectJoinedAggregationResult::ProjectNonConcreteJoinedAggregation(aggregation) =
        &global.input_aggregation
    else {
        panic!("a concrete aggregation")
    };
    assert_eq!(
        (aggregation.selected_output_issues.iter())
            .map(|issue| issue.kind)
            .collect::<Vec<_>>(),
        [ProjectJoinedSelectedOutputIssueKind::MixedGlobalRowProjection]
    );
    let upstream = refused(&one, "upstream_filter_blocked");
    assert_eq!(
        upstream.reason,
        ProjectJoinedWindowStageNonConcreteReason::UpstreamAggregationNonConcrete
    );
    let again = refused(&one, "upstream_filter_blocked");
    assert!(upstream.input_aggregation == again.input_aggregation);
}

/// tests/test_semantic_window_computation.py::test_same_pre_window_namespace_blocks_sequential_and_projection_alias_leaks
#[test]
fn test_same_pre_window_namespace_blocks_sequential_and_projection_alias_leaks() {
    let one = sm::completed("window_sequential", WINDOW_SOURCE);
    let ast = &one.ast;
    let last_read = |attempt: &ProjectNonConcreteWindowComputation, name: &str| {
        let last = attempt.resolutions.last().expect("a resolution");
        assert_eq!(last.status, ProjectModuleCandidateBucketStatus::Absent);
        assert!(
            matches!(last.expression, NameExprOrDottedNameExpr::NameExpr(id) if ast.get(id).name == name)
        );
    };
    let sequential = refused(&one, "window_sequential");
    assert_eq!(sequential.attempts.len(), 2);
    let pre_window = sequential
        .pre_window
        .clone()
        .expect("a pre-window namespace");
    let ProjectWindowComputationResult::ProjectConcreteWindowComputation(first) =
        &sequential.attempts[0]
    else {
        panic!("the first attempt is not concrete")
    };
    let ProjectWindowComputationResult::ProjectNonConcreteWindowComputation(later) =
        &sequential.attempts[1]
    else {
        panic!("the later attempt is concrete")
    };
    assert!(Arc::ptr_eq(&first.input_namespace, &pre_window));
    assert!(Arc::ptr_eq(&later.input_namespace, &pre_window));
    last_read(later, "ranked");
    assert!(sequential.selected_results.is_empty());

    let projection = refused(&one, "window_projection_alias");
    let ProjectWindowComputationResult::ProjectNonConcreteWindowComputation(attempt) =
        &projection.attempts[0]
    else {
        panic!("the projection attempt is concrete")
    };
    last_read(attempt, "ordinary");
}

/// tests/test_semantic_window_computation.py::test_selected_results_and_dependencies_preserve_source_order_and_multiplicity
#[test]
fn test_selected_results_and_dependencies_preserve_source_order_and_multiplicity() {
    let one = sm::completed("window_selected_order", WINDOW_SOURCE);
    let stage = stage(&one, "window_joined_ok");
    let results = &stage.selected_results;
    assert_eq!(
        results
            .iter()
            .map(|r| r.output_name.as_str())
            .collect::<Vec<_>>(),
        ["ranked", "navigated", "framed"]
    );
    assert_eq!(
        results
            .iter()
            .map(|r| r.selected_output_ordinal)
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert!(stage.post_window.input_candidates("ordinary").is_empty());
    assert!(same(
        &stage.post_window.selected_candidates("ranked"),
        &results[..1]
    ));
    let roles = |index: usize| {
        (stage.computations[index].dependencies.iter())
            .map(|item| item.role)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        roles(0),
        [
            WindowDependencyRole::RelationInput,
            WindowDependencyRole::WindowPartition,
            WindowDependencyRole::WindowOrder,
        ]
    );
    assert_eq!(
        roles(1),
        [
            WindowDependencyRole::WindowArgument,
            WindowDependencyRole::WindowDefault,
            WindowDependencyRole::WindowOrder,
        ]
    );
    assert_eq!(
        (stage.computations[1].dependencies.iter())
            .map(|item| item.global_ordinal)
            .collect::<Vec<_>>(),
        [0, 1, 2]
    );
}

/// tests/test_semantic_window_computation.py::test_hidden_inline_reuses_kernel_but_never_becomes_nameable
#[test]
fn test_hidden_inline_reuses_kernel_but_never_becomes_nameable() {
    let mut one = sm::completed("window_hidden_inline", WINDOW_SOURCE);
    let stage = stage(&one, "window_joined_ok");
    let named = self::stage(&one, "window_named_ok");
    let mut hidden = Vec::new();
    for index in 0..3 {
        let result = analyze_hidden_project_window_computation(
            &mut one.ast,
            &stage,
            selected_expression(&stage, index),
        );
        let ProjectHiddenWindowComputationResult::ProjectConcreteWindowComputation(result) = result
        else {
            panic!("hidden {index} is not concrete")
        };
        assert!(result.site.occurrence.is_none());
        assert_eq!(result.site.item, None);
        assert_eq!(result.site.selected_output_ordinal, None);
        hidden.push(result);
    }
    assert!(analysis(&hidden[1]).navigation.is_some());
    assert!(analysis(&hidden[2]).frame_value.is_some());
    assert!(same(
        &stage.post_window.selected_results,
        &stage.selected_results
    ));
    let rejected = analyze_hidden_project_window_computation(
        &mut one.ast,
        &stage,
        named.computations[0].site.expression,
    );
    // `rejected.site is None and rejected.occurrence is None`: both fields are `()`.
    assert!(matches!(
        rejected,
        ProjectHiddenWindowComputationResult::ProjectNonConcreteHiddenWindowComputation(_)
    ));
    let global_stage = self::stage(&one, "global_safe");
    let hidden_global = analyze_hidden_project_window_computation(
        &mut one.ast,
        &global_stage,
        selected_expression(&stage, 0),
    );
    let ProjectHiddenWindowComputationResult::ProjectNonConcreteWindowComputation(hidden_global) =
        hidden_global
    else {
        panic!("the global hidden window is not a refused computation")
    };
    let failure = (hidden_global.semantic_failure.clone()).expect("a semantic failure");
    assert_eq!(
        failure.reason,
        "a query with aggregates and no GROUP BY admits no hidden QUALIFY window"
    );
    assert!(hidden_global.site.occurrence.is_none());
    // `hidden_global.result_binding is None`: the field is `()`.
}

/// tests/test_semantic_window_computation.py::test_window_stage_preserves_rows_grain_properties_and_ledger
#[test]
fn test_window_stage_preserves_rows_grain_properties_and_ledger() {
    let one = sm::completed("window_preservation", WINDOW_SOURCE);
    let stage = stage(&one, "window_joined_ok");
    let preservation = &stage.preservation;
    let input = &stage.input_aggregation.input_filter.preservation;
    assert!(Arc::ptr_eq(&preservation.input_filter_preservation, input));
    assert_eq!(preservation.multiplicity, ProjectJoinedRowMultiplicity::Bag);
    assert!(Arc::ptr_eq(
        &preservation.intrinsic_grain(),
        &input.input_property_bridge.grain()
    ));
    let ordering = preservation.relation_ordering();
    assert!(Arc::ptr_eq(
        &ordering,
        &input.input_property_bridge.ordering()
    ));
    assert_eq!(
        ordering.availability,
        ProjectIRPropertyAvailability::Unknown
    );
    assert!(!preservation.filters_rows);
    assert!(!preservation.establishes_relation_order);
    let entry = &stage.input_aggregation.input_filter.entry;
    assert!(one.completed.completion.entries.iter().any(|item| matches!(
        item,
        ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal) if Arc::ptr_eq(terminal, entry)
    )));
}

/// tests/test_semantic_window_computation.py::test_collection_is_one_for_one_in_canonical_slice9_order
#[test]
fn test_collection_is_one_for_one_in_canonical_slice9_order() {
    let one = sm::completed("window_collection", WINDOW_SOURCE);
    let completion = &one.completed.completion;
    let stage_sets: Vec<_> = (one.completed.effective_outputs.current_tails.iter())
        .map(|tail| tail.window_set.clone())
        .collect();
    assert!(!stage_sets.is_empty());
    for stages in stage_sets {
        let aggregations = &stages.aggregation_set;
        let filters = &aggregations.filter_set;
        assert!(Arc::ptr_eq(&filters.completion, completion));
        assert!(!filters.results.is_empty());
        let current = filters
            .current_semantics
            .clone()
            .expect("current semantics");
        let owner = &current.namespaces.binding_environment.ledger.owner;
        let expected: Vec<_> = (completion.entries.iter())
            .filter_map(|entry| match entry {
                ProjectEffectiveOutputEntry::ProjectEffectiveOutputTerminal(terminal)
                    if Arc::ptr_eq(&terminal.owner, owner) =>
                {
                    Some(terminal.clone())
                }
                _ => None,
            })
            .collect();
        assert!(!expected.is_empty());
        let filter_roots: Vec<_> = (filters.results.iter())
            .map(|result| match result {
                ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(f) => {
                    (f.entry.clone(), f.current_semantics.clone())
                }
                ProjectJoinedRowFilterResult::ProjectNonConcreteJoinedRowFilter(f) => {
                    (f.entry.clone(), f.current_semantics.clone())
                }
            })
            .collect();
        assert!(same(
            &filter_roots
                .iter()
                .map(|(entry, _)| entry.clone())
                .collect::<Vec<_>>(),
            &expected
        ));
        assert!(
            filter_roots
                .iter()
                .all(|(_, semantics)| semantics.as_ref().is_some_and(|s| Arc::ptr_eq(s, &current)))
        );
        assert_eq!(stages.results.len(), aggregations.results.len());
        assert_eq!(aggregations.results.len(), filters.results.len());
        for ((stage, aggregate), input_filter) in (stages.results.iter())
            .zip(&aggregations.results)
            .zip(&filters.results)
        {
            assert!(stage.has_input_aggregation(aggregate));
            let same_filter = match (aggregate, input_filter) {
                (
                    ProjectJoinedAggregationResult::ProjectConcreteJoinedAggregation(a),
                    ProjectJoinedRowFilterResult::ProjectConcreteJoinedRowFilter(f),
                ) => Arc::ptr_eq(&a.input_filter, f),
                (ProjectJoinedAggregationResult::ProjectNonConcreteJoinedAggregation(a), f) => {
                    a.input_filter == *f
                }
                _ => false,
            };
            assert!(same_filter);
        }
    }
}
