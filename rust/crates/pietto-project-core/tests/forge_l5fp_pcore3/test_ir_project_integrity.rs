//! `tests/test_ir_project_integrity.py`: the independent verifier over controlled corruptions of
//! a valid evaluation-context stage, and the analysis bundle's admission.
//!
//! Python's `_unsafe(value, **changes)` (`copy` plus `object.__setattr__`) is a clone with plain
//! field assignment here: no validator runs.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::project_ir::{
    ProjectIROutputValueOccurrence, ProjectIRSnapshotScope, ProjectIRStructuralStage,
    ProjectIRStructuralUseOccurrence, ProjectIRUseAnchor,
};
use pietto_project_core::_project::project_ir_composition::{
    ProjectIRCrossRelationEdge, ProjectIRProjectPlan, build_project_ir_project_plan,
};
use pietto_project_core::_project::project_ir_construction::{
    ProjectIRAllocationState, ProjectIRConcreteSingleRelationFragment,
    ProjectIRSingleRelationFragment,
};
use pietto_project_core::_project::project_ir_evaluation_context::{
    ProjectIREvaluationContextStage, build_project_ir_evaluation_context_stage,
};
use pietto_project_core::_project::project_ir_operators::{
    ProjectIRLogicalOperatorKind, ProjectIRLogicalOperatorStage,
    ProjectIRRowShapeCompatibilityStatus,
};
use pietto_project_core::_project::project_ir_properties::{
    ProjectIRCurrentOutput, ProjectIRPropertyStage, ProjectIRProvidedProperty,
};
use pietto_project_core::_project::project_ir_verification::{
    ProjectIRVerificationIssueKind as Kind, ProjectIRVerificationStatus,
    build_project_ir_analysis_bundle, verify_project_ir_stage,
};

use crate::forge::{Project, Stages, py_panic};

const SOURCE: &str = "shape Row:\n    id: Int\n    amount: Int | None\n    category: Text | None\n\
shape Other:\n    key: Int\n\
source rows: Row = postgres.table(\"rows\")\n\
source other: Other = postgres.table(\"other\")\n\
query chained:\n    from same_a\n    select:\n        id\n\
query same_a:\n    from rows\n    select:\n        id\n\
query same_b:\n    from rows\n    select:\n        id\n\
query ordered:\n    from rows\n    select:\n        id\n    order by:\n        id\n\
query unordered:\n    from rows\n    select:\n        id\n\
query window_row:\n    from rows\n    select:\n        id\n        ranking = row_number() window(order by id)\n\
query window_rank:\n    from rows\n    select:\n        id\n        ranking = rank() window(order by id)\n\
query aggregate_only:\n    from rows\n    select:\n        total = sum(amount)\n\
query grouped:\n    from rows\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\n\
query full:\n    from rows\n    let adjusted = amount + id\n    let child = window base\n    let base = window(partition by category order by total desc)\n    where id > 0\n    group by:\n        category\n    select:\n        category\n        total = sum(adjusted)\n        ranking = row_number() window child\n    having:\n        sum(adjusted) > 0\n\
query other_result:\n    from other\n    select:\n        key\n\
query broken:\n    from rows\n    select:\n        missing\n";

type Stage = Arc<ProjectIREvaluationContextStage>;

/// `_build_stage(_semantic_project(tmp_path))`.
fn build_stage(name: &str) -> (Stages, Stage) {
    let (stages, semantic) = Project::new(name, &[("main.pietto", SOURCE)]).semantic();
    let plan = build_project_ir_project_plan(
        &stages.ast,
        semantic.module_semantic_facts.as_ref().expect("facts"),
        semantic
            .module_attribution_facts
            .as_ref()
            .expect("attribution"),
        &ProjectIRAllocationState::new(ProjectIRSnapshotScope::new(), 0, 0, 0, 0),
    );
    let stage = build_project_ir_evaluation_context_stage(&plan);
    (stages, stage)
}

/// `_fragment(stage, name)`.
fn fragment(stage: &Stage, name: &str) -> ProjectIRSingleRelationFragment {
    let matches: Vec<_> = (stage.project_plan.fragments.iter())
        .filter(|fragment| fragment.semantic_facts().owner.identity.declared_name == name)
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

/// `_concrete(stage, name)`.
fn concrete(stage: &Stage, name: &str) -> Arc<ProjectIRConcreteSingleRelationFragment> {
    match fragment(stage, name) {
        ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(fragment) => {
            fragment
        }
        ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(_) => {
            panic!("{name} is concrete")
        }
    }
}

/// `_with_plan(stage, **changes)`.
fn with_plan(stage: &Stage, change: impl FnOnce(&mut ProjectIRProjectPlan)) -> Stage {
    let mut plan = (*stage.project_plan).clone();
    change(&mut plan);
    let mut result = (**stage).clone();
    result.project_plan = Arc::new(plan);
    Arc::new(result)
}

/// `_with_structural(stage, **changes)`.
fn with_structural(stage: &Stage, change: impl FnOnce(&mut ProjectIRStructuralStage)) -> Stage {
    let mut structural = (*stage.project_plan.structural_stage).clone();
    change(&mut structural);
    with_plan(stage, |plan| plan.structural_stage = Arc::new(structural))
}

/// `_with_fragment(stage, original, replacement)`, the original found by identity.
fn with_fragment(
    stage: &Stage,
    original: &Arc<ProjectIRConcreteSingleRelationFragment>,
    replacement: ProjectIRSingleRelationFragment,
) -> Stage {
    with_plan(stage, |plan| {
        for fragment in &mut plan.fragments {
            if matches!(fragment,
                ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(item)
                    if Arc::ptr_eq(item, original))
            {
                *fragment = replacement.clone();
            }
        }
    })
}

/// A concrete fragment with its property stage changed, and its logical stage re-pointed at the
/// changed property stage (the `_missing_property` family).
fn with_property_stage(
    stage: &Stage,
    name: &str,
    change: impl FnOnce(&mut ProjectIRPropertyStage),
) -> Stage {
    let fragment = concrete(stage, name);
    let mut property_stage = (*fragment.property_stage).clone();
    change(&mut property_stage);
    let property_stage = Arc::new(property_stage);
    let mut logical_stage = (*fragment.logical_stage).clone();
    logical_stage.property_stage = property_stage.clone();
    let mut replacement = (*fragment).clone();
    replacement.property_stage = property_stage;
    replacement.logical_stage = Arc::new(logical_stage);
    with_fragment(
        stage,
        &fragment,
        ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(Arc::new(
            replacement,
        )),
    )
}

/// A concrete fragment with its logical stage changed.
fn with_logical_stage(
    stage: &Stage,
    name: &str,
    change: impl FnOnce(&mut ProjectIRLogicalOperatorStage),
) -> Stage {
    let fragment = concrete(stage, name);
    let mut logical_stage = (*fragment.logical_stage).clone();
    change(&mut logical_stage);
    let mut replacement = (*fragment).clone();
    replacement.logical_stage = Arc::new(logical_stage);
    with_fragment(
        stage,
        &fragment,
        ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(Arc::new(
            replacement,
        )),
    )
}

/// The plan's structural uses with `edge.use` replaced, and the edge list with `edge` replaced.
fn with_edge(
    stage: &Stage,
    edge: &Arc<ProjectIRCrossRelationEdge>,
    replacement: ProjectIRCrossRelationEdge,
) -> Stage {
    let replacement = Arc::new(replacement);
    with_plan(stage, |plan| {
        let mut structural = (*plan.structural_stage).clone();
        for item in &mut structural.uses {
            if matches!(item, ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(r#use)
                if Arc::ptr_eq(r#use, &edge.r#use))
            {
                *item = ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(
                    replacement.r#use.clone(),
                );
            }
        }
        plan.structural_stage = Arc::new(structural);
        for item in &mut plan.cross_relation_edges {
            if Arc::ptr_eq(item, edge) {
                *item = replacement.clone();
            }
        }
    })
}

fn use_output(r#use: &ProjectIRStructuralUseOccurrence) -> &Arc<ProjectIROutputValueOccurrence> {
    match r#use {
        ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(r#use) => &r#use.output,
        ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(r#use) => {
            &r#use.output
        }
    }
}

fn foreign_snapshot(stage: &Stage) -> Stage {
    with_structural(stage, |structural| {
        let node = &structural.nodes[0];
        let mut r#ref = (*node.r#ref).clone();
        r#ref.scope = ProjectIRSnapshotScope::new();
        let mut replacement = (**node).clone();
        replacement.r#ref = Arc::new(r#ref);
        structural.nodes[0] = Arc::new(replacement);
    })
}

fn missing_output(stage: &Stage) -> Stage {
    with_structural(stage, |structural| {
        let used = (structural.outputs.iter())
            .find(|output| {
                (structural.uses.iter()).any(|r#use| Arc::ptr_eq(use_output(r#use), output))
            })
            .expect("a used output")
            .clone();
        structural
            .outputs
            .retain(|output| !Arc::ptr_eq(output, &used));
    })
}

fn bad_use_endpoint(stage: &Stage) -> Stage {
    with_structural(stage, |structural| {
        let slot = structural.input_slots.last().expect("a slot").clone();
        structural.uses[0] = match &structural.uses[0] {
            ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(r#use) => {
                let mut replacement = (**r#use).clone();
                replacement.slot = slot;
                ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(Arc::new(replacement))
            }
            ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(r#use) => {
                let mut replacement = (**r#use).clone();
                replacement.slot = slot;
                ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(Arc::new(
                    replacement,
                ))
            }
        };
    })
}

fn output_at(
    output: &Arc<ProjectIROutputValueOccurrence>,
    position: i64,
) -> Arc<ProjectIROutputValueOccurrence> {
    let mut r#ref = (*output.r#ref).clone();
    r#ref.position = position;
    let mut replacement = (**output).clone();
    replacement.r#ref = Arc::new(r#ref);
    Arc::new(replacement)
}

fn duplicate_coordinate(stage: &Stage) -> Stage {
    with_structural(stage, |structural| {
        let position = structural.outputs[0].r#ref.position;
        structural.outputs[1] = output_at(&structural.outputs[1], position);
    })
}

fn gapped_coordinate(stage: &Stage) -> Stage {
    with_structural(stage, |structural| {
        let last = structural.outputs.last().expect("an output").clone();
        *structural.outputs.last_mut().expect("an output") =
            output_at(&last, last.r#ref.position + 1);
    })
}

fn wrong_operator_order(stage: &Stage) -> Stage {
    with_logical_stage(stage, "full", |logical| logical.operators.swap(0, 1))
}

fn wrong_flow_adjacency(stage: &Stage) -> Stage {
    let fragment = concrete(stage, "full");
    let operators = &fragment.logical_stage.operators;
    let group = (operators.iter())
        .find(|operator| operator.kind == ProjectIRLogicalOperatorKind::GroupAggregate)
        .expect("a group operator");
    let input_row = (fragment.property_stage.outputs.iter())
        .find_map(|output| match output {
            ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output)
                if Arc::ptr_eq(&output.occurrence.producer, &operators[0].node) =>
            {
                Some(output.occurrence.clone())
            }
            _ => None,
        })
        .expect("the input row");
    with_structural(stage, |structural| {
        for r#use in &mut structural.uses {
            if let ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(flow) =
                r#use
                && Arc::ptr_eq(&flow.slot.consumer, &group.node)
            {
                let mut replacement = (**flow).clone();
                replacement.output = input_row.clone();
                *r#use = ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(
                    Arc::new(replacement),
                );
                break;
            }
        }
    })
}

fn wrong_cross_endpoint(stage: &Stage) -> Stage {
    let edge = stage.project_plan.cross_relation_edges[0].clone();
    let wrong = concrete(stage, "other_result");
    let mut r#use = (*edge.r#use).clone();
    r#use.output = wrong.root_relation_output.occurrence.clone();
    let mut replacement = (*edge).clone();
    replacement.r#use = Arc::new(r#use);
    with_edge(stage, &edge, replacement)
}

fn broken_compatibility(stage: &Stage) -> Stage {
    with_plan(stage, |plan| {
        let edge = &plan.cross_relation_edges[0];
        let mut compatibility = (*edge.compatibility).clone();
        compatibility.status = ProjectIRRowShapeCompatibilityStatus::NotSatisfied;
        let mut replacement = (**edge).clone();
        replacement.compatibility = Arc::new(compatibility);
        plan.cross_relation_edges[0] = Arc::new(replacement);
    })
}

fn missing_property(stage: &Stage) -> Stage {
    with_property_stage(stage, "same_a", |property_stage| {
        property_stage.provided.remove(0);
    })
}

fn missing_bag_property(stage: &Stage) -> Stage {
    let fragment = concrete(stage, "same_a");
    let root = fragment.root_relation_output.clone();
    with_property_stage(stage, "same_a", |property_stage| {
        let before = property_stage.provided.len();
        property_stage.provided.retain(|property| {
            !matches!(property,
                ProjectIRProvidedProperty::ProjectIRProvidedBagMultiplicity(bag)
                    if Arc::ptr_eq(&bag.output, &root))
        });
        assert_eq!(property_stage.provided.len(), before - 1);
    })
}

fn missing_transfer(stage: &Stage) -> Stage {
    with_logical_stage(stage, "same_a", |logical| {
        logical.transfers.remove(0);
    })
}

fn missing_final_scalar(stage: &Stage) -> Stage {
    let fragment = concrete(stage, "same_a");
    let mut replacement = (*fragment).clone();
    replacement.final_scalar_outputs = Vec::new();
    with_fragment(
        stage,
        &fragment,
        ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(Arc::new(
            replacement,
        )),
    )
}

fn wrong_effect(stage: &Stage) -> Stage {
    with_property_stage(stage, "same_a", |property_stage| {
        let mut effect = (*property_stage.effects[0]).clone();
        effect.output = property_stage.outputs[1].clone();
        property_stage.effects[0] = Arc::new(effect);
    })
}

fn wrong_policy(stage: &Stage) -> Stage {
    let policy_of = |name| {
        (concrete(stage, name).property_stage.provided.iter())
            .find_map(|property| match property {
                ProjectIRProvidedProperty::ProjectIRProvidedEvaluationPolicy(policy) => {
                    Some(policy.clone())
                }
                _ => None,
            })
            .expect("a policy")
    };
    let (policy, other_policy) = (policy_of("window_row"), policy_of("window_rank"));
    let mut replacement = (*policy).clone();
    replacement.policy = other_policy.policy.clone();
    let replacement = Arc::new(replacement);
    with_property_stage(stage, "window_row", |property_stage| {
        for property in &mut property_stage.provided {
            if matches!(property,
                ProjectIRProvidedProperty::ProjectIRProvidedEvaluationPolicy(item)
                    if Arc::ptr_eq(item, &policy))
            {
                *property = ProjectIRProvidedProperty::ProjectIRProvidedEvaluationPolicy(
                    replacement.clone(),
                );
            }
        }
    })
}

fn missing_evaluation_context(stage: &Stage) -> Stage {
    let mut result = (**stage).clone();
    result.aggregate_contexts.pop();
    Arc::new(result)
}

fn duplicate_evaluation_context(stage: &Stage) -> Stage {
    let mut result = (**stage).clone();
    result
        .aggregate_contexts
        .push(result.aggregate_contexts[0].clone());
    Arc::new(result)
}

fn non_concrete_with_ir(stage: &Stage) -> Stage {
    let ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(terminal) =
        fragment(stage, "broken")
    else {
        panic!("broken is non-concrete")
    };
    let concrete = concrete(stage, "same_a");
    let mut replacement = (*terminal).clone();
    replacement.ending_allocation = concrete.ending_allocation.clone();
    replacement.structural_stage = concrete.structural_stage.clone();
    replacement.property_stage = concrete.property_stage.clone();
    replacement.logical_stage = concrete.logical_stage.clone();
    let replacement = ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(
        Arc::new(replacement),
    );
    with_plan(stage, |plan| {
        for fragment in &mut plan.fragments {
            if matches!(fragment,
                ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(item)
                    if Arc::ptr_eq(item, &terminal))
            {
                *fragment = replacement.clone();
            }
        }
    })
}

fn actual_use_cycle(stage: &Stage) -> Stage {
    let edge = (stage.project_plan.cross_relation_edges.iter())
        .find(|edge| edge.consumer.semantic_facts().owner.identity.declared_name == "chained")
        .expect("the chained edge")
        .clone();
    let mut r#use = (*edge.r#use).clone();
    r#use.output = edge.consumer.root_relation_output.occurrence.clone();
    let mut replacement = (*edge).clone();
    replacement.r#use = Arc::new(r#use);
    with_edge(stage, &edge, replacement)
}

fn detached_provenance(stage: &Stage) -> Stage {
    let edge = stage.project_plan.cross_relation_edges[0].clone();
    let mut authority = (*edge.authority).clone();
    authority.dependency = Arc::new((*authority.dependency).clone());
    let authority = Arc::new(authority);
    let mut r#use = (*edge.r#use).clone();
    r#use.anchor = ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(authority.clone());
    let mut replacement = (*edge).clone();
    replacement.authority = authority;
    replacement.r#use = Arc::new(r#use);
    with_edge(stage, &edge, replacement)
}

fn kinds(ast: &Ast, stage: &Stage) -> (ProjectIRVerificationStatus, Vec<Kind>) {
    let result = verify_project_ir_stage(ast, stage);
    let kinds = result.issues.iter().map(|issue| issue.kind).collect();
    (result.status, kinds)
}

/// tests/test_ir_project_integrity.py::test_valid_stage_verifies_independently_and_carriers_are_private_frozen
///
/// Frozen, `__slots__`, keyword-only and `__all__ == ()` of the nine carriers, and
/// `FrozenInstanceError` on `result.issues = ()`: type-enforced (`Arc<ProjectIRVerificationResult>`
/// and the other carriers: declared fields, no interior mutability). The source-text half reads
/// the Rust mirror.
#[test]
fn test_valid_stage_verifies_independently_and_carriers_are_private_frozen() {
    let (stages, stage) = build_stage("integrity_valid");
    let result = verify_project_ir_stage(&stages.ast, &stage);
    assert!(Arc::ptr_eq(&result.stage, &stage));
    assert_eq!(result.status, ProjectIRVerificationStatus::Verified);
    assert!(result.issues.is_empty());
    assert!(result.verified());
    let source = include_str!("../../src/_project/project_ir_verification.rs");
    assert!(!source.contains("_expected_operator_kinds"));
    assert!(!source.contains("_require_acyclic"));
}

/// tests/test_ir_project_integrity.py::test_independent_verifier_detects_controlled_corruption
#[test]
fn test_independent_verifier_detects_controlled_corruption() {
    type Corrupt = fn(&Stage) -> Stage;
    let cases: [(Corrupt, Kind, &str); 19] = [
        (foreign_snapshot, Kind::SnapshotScope, "foreign_snapshot"),
        (missing_output, Kind::StructuralEndpoint, "missing_output"),
        (
            bad_use_endpoint,
            Kind::StructuralEndpoint,
            "bad_use_endpoint",
        ),
        (
            duplicate_coordinate,
            Kind::RefCoordinate,
            "duplicate_coordinate",
        ),
        (gapped_coordinate, Kind::RefCoordinate, "gapped_coordinate"),
        (
            wrong_operator_order,
            Kind::OperatorLegality,
            "wrong_operator_order",
        ),
        (
            wrong_flow_adjacency,
            Kind::OperatorFlow,
            "wrong_flow_adjacency",
        ),
        (
            wrong_cross_endpoint,
            Kind::CrossRelationEndpoint,
            "wrong_cross_endpoint",
        ),
        (
            broken_compatibility,
            Kind::RowCompatibility,
            "broken_compatibility",
        ),
        (
            missing_property,
            Kind::PropertyAttachment,
            "missing_property",
        ),
        (missing_transfer, Kind::PropertyTransfer, "missing_transfer"),
        (
            missing_final_scalar,
            Kind::FragmentComposition,
            "missing_final_scalar",
        ),
        (wrong_effect, Kind::EffectAttachment, "wrong_effect"),
        (wrong_policy, Kind::PropertyAttachment, "wrong_policy"),
        (
            missing_evaluation_context,
            Kind::EvaluationContext,
            "missing_evaluation_context",
        ),
        (
            duplicate_evaluation_context,
            Kind::EvaluationContext,
            "duplicate_evaluation_context",
        ),
        (
            non_concrete_with_ir,
            Kind::NonConcreteTerminal,
            "non_concrete_with_ir",
        ),
        (actual_use_cycle, Kind::ActualUseCycle, "actual_use_cycle"),
        (
            detached_provenance,
            Kind::ProvenanceReachability,
            "detached_provenance",
        ),
    ];
    let (stages, stage) = build_stage("integrity_corrupt");
    for (corrupt, expected, label) in cases {
        let result = verify_project_ir_stage(&stages.ast, &corrupt(&stage));
        assert_eq!(
            result.status,
            ProjectIRVerificationStatus::Invalid,
            "{label}"
        );
        assert!(!result.verified(), "{label}");
        assert!(
            result.issues.iter().any(|issue| issue.kind == expected),
            "{label}: {:?}",
            result
                .issues
                .iter()
                .map(|issue| issue.kind)
                .collect::<Vec<_>>()
        );
    }
}

/// tests/test_ir_project_integrity.py::test_same_scope_stale_analysis_and_noncanonical_issue_order_are_rejected
#[test]
fn test_same_scope_stale_analysis_and_noncanonical_issue_order_are_rejected() {
    let (stages, stage) = build_stage("integrity_stale");
    let result = verify_project_ir_stage(&stages.ast, &stage);
    let bundle = build_project_ir_analysis_bundle(&result);
    let mut stale = (*bundle.reachability[0]).clone();
    stale.reachable = Vec::new();
    let mut reachability = bundle.reachability.clone();
    reachability[0] = Arc::new(stale);
    assert_py_err!(
        replace!(&*bundle; reachability = reachability),
        ValueError,
        "fresh canonical"
    );

    let corrupted = missing_evaluation_context(&bad_use_endpoint(&stage));
    let (_, issues) = kinds(&stages.ast, &corrupted);
    assert!(issues.contains(&Kind::InputSlotAttachment));
    let order: Vec<_> = issues.iter().map(|kind| kind.index()).collect();
    let mut sorted = order.clone();
    sorted.sort();
    assert_eq!(order, sorted);
}

/// tests/test_ir_project_integrity.py::test_bag_or_effect_corruption_is_invalid_before_equivalence_analysis
#[test]
fn test_bag_or_effect_corruption_is_invalid_before_equivalence_analysis() {
    let (stages, stage) = build_stage("integrity_bag");
    for corrupted in [missing_bag_property(&stage), wrong_effect(&stage)] {
        let result = verify_project_ir_stage(&stages.ast, &corrupted);
        assert_eq!(result.status, ProjectIRVerificationStatus::Invalid);
        assert_py_err!(
            py_panic(|| build_project_ir_analysis_bundle(&result)),
            ValueError,
            "VERIFIED"
        );
    }
}

/// tests/test_ir_project_integrity.py::test_invalid_or_cyclic_ir_cannot_produce_analysis_or_recursion_semantics
///
/// `forbidden.isdisjoint(vars(verification))` reads the Rust mirror's source.
#[test]
fn test_invalid_or_cyclic_ir_cannot_produce_analysis_or_recursion_semantics() {
    let (stages, stage) = build_stage("integrity_cycle");
    let corrupted = actual_use_cycle(&stage);
    let result = verify_project_ir_stage(&stages.ast, &corrupted);
    assert_eq!(result.status, ProjectIRVerificationStatus::Invalid);
    assert!(
        result
            .issues
            .iter()
            .any(|issue| issue.kind == Kind::ActualUseCycle)
    );
    assert_py_err!(
        py_panic(|| build_project_ir_analysis_bundle(&result)),
        ValueError,
        "VERIFIED"
    );
    let source = include_str!("../../src/_project/project_ir_verification.rs");
    for name in [
        "OptimizationMemo",
        "ChosenTargetPlan",
        "Fixpoint",
        "RecursiveRelation",
        "WorkingTable",
        "DeltaRelation",
        "SemiNaive",
    ] {
        assert!(!source.contains(name), "{name}");
    }
}
