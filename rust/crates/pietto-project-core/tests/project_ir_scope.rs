//! Snapshot-scope laws of the `ProjectIR` carriers, ported from 0.2.3's
//! `tests/test_ir_project_scope.py` (`test_snapshot_scope_and_nominal_ref_domains_are_exact`,
//! `test_foreign_scope_and_domain_composition_fail_closed`,
//! `test_structural_stage_rejects_duplicate_or_reordered_local_coordinates`). The `TypeError`
//! cases there (a bool position, a foreign scope object, an output ref as a plan-node ref) are
//! Rust types here, so only the `ValueError` laws and the identity domains remain to test.
//! Also the closed domains of `test_ir_project_output_identity.py`
//! (`test_identity_domain_and_legacy_lineage_kinds_are_not_widened`) and the transfer matrix of
//! `test_ir_project_operator_properties.py`
//! (`test_transfer_matrix_freezes_group_window_projection_bag_and_order_boundaries`).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use pietto_project_core::_project::model::{
    ProjectDeclarationOccurrenceIdentity, ProjectModuleRowFieldKind,
    ProjectNominalDeclarationIdentity, ProjectSymbolKind, ProjectSymbolNamespace,
};
use pietto_project_core::_project::module_attribution::{
    ProjectModuleProjectionKind, ProjectModuleRelationOutputFieldAttribution,
};
use pietto_project_core::_project::project_ir::{
    ProjectIROutputAnchor, ProjectIROutputValueOccurrence, ProjectIROutputValueRef,
    ProjectIRPlanNodeOccurrence, ProjectIRPlanNodeRef, ProjectIRRelationAnchor,
    ProjectIRSnapshotScope, ProjectIRStructuralStage,
};
use pietto_project_core::_project::project_ir_operators::{
    ProjectIRLogicalOperatorKind, project_ir_established_property_slots,
    project_ir_preserved_property_slots,
};
use pietto_project_core::_project::project_ir_properties::ProjectIRProvidedPropertySlot;

fn anchor(declaration_position: i64) -> Arc<ProjectIRRelationAnchor> {
    ProjectIRRelationAnchor::new(Arc::new(ProjectDeclarationOccurrenceIdentity {
        identity: Arc::new(ProjectNominalDeclarationIdentity {
            module_path: "main.pietto".to_owned().into(),
            namespace: ProjectSymbolNamespace::Relation,
            declaration_kind: ProjectSymbolKind::Query,
            declared_name: "result".to_owned(),
        }),
        module_position: 0,
        declaration_position,
        let_position: None,
        table_function: false,
        unnest_position: None,
    }))
}

fn node_ref(scope: &Arc<ProjectIRSnapshotScope>, position: i64) -> Arc<ProjectIRPlanNodeRef> {
    Arc::new(ProjectIRPlanNodeRef {
        scope: scope.clone(),
        position,
    })
}

fn node(
    scope: &Arc<ProjectIRSnapshotScope>,
    position: i64,
    declaration_position: i64,
) -> Arc<ProjectIRPlanNodeOccurrence> {
    ProjectIRPlanNodeOccurrence::new(node_ref(scope, position), anchor(declaration_position))
}

/// The `ValueError` text a carrier constructor panics with.
fn value_error(build: impl FnOnce()) -> String {
    let quiet = crate::thread_hook::thread_panic_hook(|_| {});
    let payload = catch_unwind(AssertUnwindSafe(build)).expect_err("accepted");
    drop(quiet);
    payload
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_else(|| payload.downcast_ref::<&str>().unwrap().to_string())
}

#[test]
fn snapshot_scope_and_nominal_ref_domains_are_exact() {
    let (first, second) = (
        Arc::new(ProjectIRSnapshotScope {}),
        Arc::new(ProjectIRSnapshotScope {}),
    );
    assert!(*first != *second);
    assert!(*node_ref(&first, 0) != *node_ref(&second, 0));
    assert!(*node_ref(&first, 0) == *node_ref(&first, 0));
}

#[test]
fn foreign_scope_and_domain_composition_fail_closed() {
    let (first, second) = (
        Arc::new(ProjectIRSnapshotScope {}),
        Arc::new(ProjectIRSnapshotScope {}),
    );
    let message = value_error(|| {
        ProjectIROutputValueOccurrence::new(
            Arc::new(ProjectIROutputValueRef {
                scope: second,
                position: 0,
            }),
            node(&first, 0, 0),
            ProjectIROutputAnchor::ProjectIRRelationAnchor(anchor(0)),
        );
    });
    assert_eq!(
        message,
        "ValueError: Output and producer require the same snapshot scope."
    );
}

#[test]
fn structural_stage_rejects_duplicate_or_reordered_local_coordinates() {
    let scope = Arc::new(ProjectIRSnapshotScope {});
    let stage =
        |nodes| ProjectIRStructuralStage::new(scope.clone(), nodes, vec![], vec![], vec![], vec![]);
    let (first, duplicate) = (node(&scope, 0, 0), node(&scope, 0, 0));
    let later = node(&scope, 1, 1);
    let dense = "plan-node coordinates must be dense and ordered.";
    let duplicated = value_error(|| {
        stage(vec![first.clone(), duplicate]);
    });
    assert!(duplicated.contains(dense), "{duplicated}");
    let retained = stage(vec![first.clone(), later.clone()]);
    assert!(
        retained
            .nodes
            .iter()
            .zip([&first, &later])
            .all(|(kept, item)| Arc::ptr_eq(kept, item))
    );
    let reordered = value_error(|| {
        stage(vec![later, first]);
    });
    assert!(reordered.contains(dense), "{reordered}");
}

#[test]
fn identity_domain_and_legacy_lineage_kinds_are_not_widened() {
    use ProjectModuleRowFieldKind as Row;
    assert_eq!(
        Row::ALL,
        [Row::ShapeField, Row::SourceField, Row::RelationOutput]
    );
    assert_eq!(
        ProjectModuleProjectionKind::ALL,
        [
            ProjectModuleProjectionKind::Direct,
            ProjectModuleProjectionKind::Renamed
        ]
    );
    // The exhaustive pattern compiles only while these are the attribution's only fields.
    let _fields = |value: &ProjectModuleRelationOutputFieldAttribution| {
        let ProjectModuleRelationOutputFieldAttribution {
            identity: _,
            relation: _,
            semantic_field: _,
        } = value;
    };
}

#[test]
fn transfer_matrix_freezes_group_window_projection_bag_and_order_boundaries() {
    use ProjectIRLogicalOperatorKind as Kind;
    use ProjectIRProvidedPropertySlot as Slot;
    assert_eq!(
        project_ir_established_property_slots(Kind::GroupAggregate),
        [
            Slot::OutputShape,
            Slot::Multiplicity,
            Slot::LocalGrainEvidence
        ]
    );
    let window = project_ir_preserved_property_slots(Kind::WindowEvaluation);
    assert!(window.contains(&Slot::Multiplicity));
    assert!(!window.contains(&Slot::RelationResultOrdering));
    let projection = project_ir_preserved_property_slots(Kind::FinalProjection);
    assert!(projection.contains(&Slot::Multiplicity));
    assert!(!projection.contains(&Slot::OutputShape));
}
