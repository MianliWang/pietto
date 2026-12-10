//! `tests/test_ir_project_composition.py`: the project plan, its actual-use graph and edges.

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_project_core::_project::project_ir::{
    ProjectIRInputSlotOccurrence, ProjectIRInputSlotRef, ProjectIROperatorFlowUseOccurrence,
    ProjectIROutputAnchor, ProjectIROutputValueOccurrence, ProjectIROutputValueRef,
    ProjectIRPlanNodeOccurrence, ProjectIRPlanNodeRef, ProjectIRSnapshotScope,
    ProjectIRStructuralStage, ProjectIRStructuralUseOccurrence, ProjectIRUseRef,
};
use pietto_project_core::_project::project_ir_composition::_require_acyclic;

use super::ir::{build_plan, declared, semantic_project};
use super::sources::COMPOSITION_FILES;
use crate::forge::py_panic;

/// tests/test_ir_project_composition.py::test_non_concrete_cycles_remain_terminals_and_do_not_erase_concrete_component
#[test]
fn test_non_concrete_cycles_remain_terminals_and_do_not_erase_concrete_component() {
    let (stages, semantic) = semantic_project(
        "composition_cycles",
        &[(
            "main.pietto",
            "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\n\
             query okay:\n    from rows\n    select:\n        id\n\
             query a:\n    from b\n    select:\n        id\n\
             query b:\n    from a\n    select:\n        id\n",
        )],
    );
    let plan = build_plan(&stages, &semantic);
    let non_concrete = plan.non_concrete_fragments();
    assert_eq!(
        (non_concrete.iter())
            .map(|f| declared(&f.semantic_facts()))
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert!(
        non_concrete
            .iter()
            .all(|f| f.structural_stage.nodes.is_empty())
    );
    assert_eq!(
        (plan.cross_relation_edges.iter())
            .map(|edge| declared(&edge.consumer.semantic_facts()))
            .collect::<Vec<_>>(),
        ["okay"]
    );
    assert_eq!(
        (plan.concrete_fragments().iter())
            .map(|f| declared(&f.semantic_facts()))
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["okay".to_owned(), "rows".to_owned()])
    );
    py_panic(|| _require_acyclic(&plan.structural_stage)).expect("acyclic");
}

/// tests/test_ir_project_composition.py::test_owner_local_source_order_rejects_wrong_value_without_global_renumbering
#[test]
fn test_owner_local_source_order_rejects_wrong_value_without_global_renumbering() {
    let (stages, semantic) = semantic_project("composition_source_order", COMPOSITION_FILES);
    let plan = build_plan(&stages, &semantic);
    let semantic_uses: Vec<_> = (plan.structural_stage.uses.iter())
        .filter_map(|r#use| match r#use {
            ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(r#use) => Some(r#use.clone()),
            _ => None,
        })
        .collect();
    assert!(semantic_uses.len() > 1);
    assert!(semantic_uses.iter().all(|r#use| r#use.source_order == 0));
    let wrong = Arc::new(replace!(&*semantic_uses[0]; source_order = 1).expect("a valid use"));
    let uses: Vec<_> = (plan.structural_stage.uses.iter())
        .map(|r#use| match r#use {
            ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(item)
                if Arc::ptr_eq(item, &semantic_uses[0]) =>
            {
                ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(wrong.clone())
            }
            other => other.clone(),
        })
        .collect();
    assert_py_err!(
        replace!(&*plan.structural_stage; uses = uses),
        ValueError,
        "source order"
    );
}

/// tests/test_ir_project_composition.py::test_project_actual_use_graph_is_acyclic_and_does_not_trust_ref_order
#[test]
fn test_project_actual_use_graph_is_acyclic_and_does_not_trust_ref_order() {
    let (stages, semantic) = semantic_project("composition_acyclic", COMPOSITION_FILES);
    let plan = build_plan(&stages, &semantic);
    py_panic(|| _require_acyclic(&plan.structural_stage)).expect("acyclic");
    assert!(
        (plan.cross_relation_edges.iter())
            .any(|edge| edge.producer.root.r#ref.position > edge.input_slot.consumer.r#ref.position)
    );
    let fragment = (plan.concrete_fragments().into_iter())
        .find(|fragment| fragment.logical_stage.operators.len() > 1)
        .expect("a multi-operator fragment");
    let scope = ProjectIRSnapshotScope::new();
    let anchor = fragment.subject.anchor.clone();
    let nodes: Vec<_> = (0..2)
        .map(|position| {
            ProjectIRPlanNodeOccurrence::new(
                ProjectIRPlanNodeRef::new(&scope, position),
                anchor.clone(),
            )
        })
        .collect();
    let outputs: Vec<_> = (nodes.iter().enumerate())
        .map(|(position, node)| {
            ProjectIROutputValueOccurrence::new(
                ProjectIROutputValueRef::new(&scope, position as i64),
                node.clone(),
                ProjectIROutputAnchor::ProjectIRRelationAnchor(anchor.clone()),
            )
        })
        .collect();
    let slots: Vec<_> = (0..2usize)
        .map(|position| {
            ProjectIRInputSlotOccurrence::new(
                ProjectIRInputSlotRef::new(&scope, position as i64),
                nodes[1 - position].clone(),
                0,
            )
        })
        .collect();
    let uses: Vec<_> = (outputs.iter().zip(&slots).enumerate())
        .map(|(position, (output, slot))| {
            ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(
                ProjectIROperatorFlowUseOccurrence::new(
                    ProjectIRUseRef::new(&scope, position as i64),
                    output.clone(),
                    slot.clone(),
                ),
            )
        })
        .collect();
    let cyclic = ProjectIRStructuralStage::new(scope, nodes, outputs, slots, uses, Vec::new());
    assert_py_err!(
        py_panic(|| _require_acyclic(&cyclic)),
        ValueError,
        "must be acyclic"
    );
}

/// tests/test_ir_project_composition.py::test_project_plan_carriers_are_private_frozen_and_fragments_follow_semantic_order
///
/// Frozen, `__slots__`, keyword-only and `__all__ == ()` are type-enforced
/// (`ProjectIRCrossRelationEdge`, `ProjectIRProjectPlan`: declared fields, no setter).
#[test]
fn test_project_plan_carriers_are_private_frozen_and_fragments_follow_semantic_order() {
    let (stages, semantic) = semantic_project("composition_order", COMPOSITION_FILES);
    let plan = build_plan(&stages, &semantic);
    let facts = semantic.module_semantic_facts.as_ref().expect("facts");
    let canonical: Vec<_> = (facts.environments.iter())
        .flat_map(|environment| environment.relation_facts.iter())
        .collect();
    assert_eq!(plan.fragments.len(), canonical.len());
    assert!(
        (plan.fragments.iter().zip(&canonical))
            .all(|(fragment, fact)| Arc::ptr_eq(&fragment.semantic_facts(), fact))
    );
    assert!(
        (plan.fragments.iter())
            .all(|f| Arc::ptr_eq(&f.structural_stage().scope, &plan.starting_allocation.scope))
    );
    assert!(
        (plan.concrete_fragments().iter())
            .all(|f| Arc::ptr_eq(&f.logical_stage.property_stage, &f.property_stage))
    );
    assert!(Arc::ptr_eq(
        &plan.attribution,
        semantic
            .module_attribution_facts
            .as_ref()
            .expect("attribution")
    ));
    let expected_nodes: Vec<_> = (plan.fragments.iter())
        .flat_map(|fragment| fragment.structural_stage().nodes.clone())
        .collect();
    assert_eq!(plan.structural_stage.nodes.len(), expected_nodes.len());
    assert!(
        (plan.structural_stage.nodes.iter().zip(&expected_nodes))
            .all(|(actual, expected)| Arc::ptr_eq(actual, expected))
    );
    assert_eq!(
        (plan.structural_stage.subjects.iter())
            .map(|subject| subject.anchor().identity.clone())
            .collect::<Vec<_>>(),
        (plan.fragments.iter())
            .map(|fragment| fragment.subject_anchor().identity.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        (facts.dependency_order.iter().take(3))
            .map(|identity| identity.path.as_str().expect("utf-8"))
            .collect::<Vec<_>>(),
        ["c.pietto", "b.pietto", "a.pietto"]
    );
    assert!(plan.fragments.len() > 1);
    assert_ne!(
        plan.fragments[0].subject_anchor().identity.module_position,
        plan.fragments[plan.fragments.len() - 1]
            .subject_anchor()
            .identity
            .module_position
    );
}
