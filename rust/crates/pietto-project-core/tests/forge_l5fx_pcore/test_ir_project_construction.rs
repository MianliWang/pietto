//! `tests/test_ir_project_construction.py`: the single-relation fragment builder.

use std::sync::Arc;

use pietto_project_core::_project::project_ir::{
    ProjectIRRelationConstructionState, ProjectIRRelationSubject, ProjectIRSnapshotScope,
    ProjectIRStructuralUseOccurrence,
};
use pietto_project_core::_project::project_ir_construction::{
    ProjectIRAllocationState, ProjectIRSingleRelationFragment,
    build_project_ir_single_relation_fragment,
};
use pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind;
use pietto_project_core::_project::project_ir_properties::{
    ProjectIRCurrentOutput, ProjectIRCurrentRowShape, ProjectIRProvidedPropertySlot,
};

use super::ir::{allocation, build, fact, semantic_project};
use super::sources::CONSTRUCTION_SOURCE;
use crate::forge::py_panic;

/// tests/test_ir_project_construction.py::test_allocation_and_result_carriers_are_private_frozen_and_source_is_one_leaf
///
/// Frozen, `__slots__`, keyword-only and `__all__ == ()` are type-enforced
/// (`ProjectIRAllocationState`, `ProjectIRConcreteSingleRelationFragment`,
/// `ProjectIRNonConcreteSingleRelationFragment`: declared fields, no setter).
#[test]
fn test_allocation_and_result_carriers_are_private_frozen_and_source_is_one_leaf() {
    let allocation = allocation();
    let (stages, semantic) =
        semantic_project("construction_leaf", &[("main.pietto", CONSTRUCTION_SOURCE)]);
    let ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(source) =
        build(&stages, &semantic, "rows", &allocation)
    else {
        panic!("concrete")
    };
    assert_eq!(
        (source.logical_stage.operators.iter())
            .map(|item| item.kind)
            .collect::<Vec<_>>(),
        [ProjectIRLogicalOperatorKind::RelationInput]
    );
    assert_eq!(source.structural_stage.nodes.len(), 1);
    let outputs = source.logical_stage.outputs();
    assert_eq!(outputs.len(), 1);
    assert!(source.structural_stage.input_slots.is_empty());
    assert!(source.structural_stage.uses.is_empty());
    assert!(source.final_scalar_outputs.is_empty());
    assert!(Arc::ptr_eq(
        &source.root,
        &source.logical_stage.operators[0].node
    ));
    let ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output) = &outputs[0] else {
        panic!("a relation row output")
    };
    assert!(Arc::ptr_eq(&source.root_relation_output, output));
    assert!(matches!(
        source.root_relation_output.row_shape,
        ProjectIRCurrentRowShape::ProjectIRRowShape(_)
    ));
    assert_eq!(
        (source.property_stage.provided.iter())
            .map(|property| property.property_slot())
            .collect::<Vec<_>>(),
        [
            ProjectIRProvidedPropertySlot::OutputShape,
            ProjectIRProvidedPropertySlot::Multiplicity,
            ProjectIRProvidedPropertySlot::FreeBindings,
        ]
    );
}

/// tests/test_ir_project_construction.py::test_non_concrete_is_zero_allocation_and_builder_does_not_follow_upstream
#[test]
fn test_non_concrete_is_zero_allocation_and_builder_does_not_follow_upstream() {
    let (stages, semantic) = semantic_project(
        "construction_terminal",
        &[("main.pietto", CONSTRUCTION_SOURCE)],
    );
    let start = ProjectIRAllocationState::new(ProjectIRSnapshotScope::new(), 9, 12, 4, 4);
    let ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(terminal) =
        build(&stages, &semantic, "broken", &start)
    else {
        panic!("non-concrete")
    };
    assert_eq!(
        terminal.subject.state,
        ProjectIRRelationConstructionState::Unknown
    );
    assert!(Arc::ptr_eq(&terminal.ending_allocation, &start));
    assert!(terminal.structural_stage.nodes.is_empty());
    assert!(terminal.structural_stage.outputs.is_empty());
    assert!(terminal.structural_stage.input_slots.is_empty());
    assert!(terminal.structural_stage.uses.is_empty());
    assert!(terminal.logical_stage.operators.is_empty());
    assert!(terminal.property_stage.provided.is_empty());
    // `terminal.root is None`: type-enforced (`root: ()`).

    let ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(consumer) =
        build(&stages, &semantic, "consumer", &allocation())
    else {
        panic!("concrete")
    };
    assert!(consumer.semantic_facts().resolution.is_some());
    assert!(Arc::ptr_eq(
        &consumer.attribution,
        semantic
            .module_attribution_facts
            .as_ref()
            .expect("attribution")
    ));
    assert_eq!(consumer.structural_stage.subjects.len(), 1);
    assert!(matches!(
        &consumer.structural_stage.subjects[0],
        ProjectIRRelationSubject::ProjectIRConcreteRelationSubject(subject)
            if Arc::ptr_eq(subject, &consumer.subject)
    ));
    assert!(consumer.structural_stage.uses.iter().all(|r#use| matches!(
        r#use,
        ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(_)
    )));

    let (_foreign_stages, foreign) = semantic_project(
        "construction_foreign",
        &[("main.pietto", CONSTRUCTION_SOURCE)],
    );
    let foreign_attribution = foreign
        .module_attribution_facts
        .clone()
        .expect("attribution");
    assert_py_err!(
        py_panic(|| build_project_ir_single_relation_fragment(
            &stages.ast,
            &fact(&semantic, "simple"),
            &foreign_attribution,
            &start,
        )),
        ValueError,
        "exact semantic root"
    );
}
