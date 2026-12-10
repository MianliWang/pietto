//! `tests/test_ir_project_scope.py`: the structural `ProjectIR` carriers built from a project's
//! retained semantic and attribution facts, and the refusals of their constructors. Three rows of
//! the file are the crate's `tests/project_ir_scope.rs` (`existing` in `ported.tsv`).

use std::sync::Arc;

use pietto_project_core::_project::model::{
    ProjectDeclarationOccurrenceIdentity, ProjectRelationRowSchemaStatus, ProjectSemanticResult,
    ProjectSymbolKind, project_declaration_occurrence_identity,
};
use pietto_project_core::_project::module_attribution::{
    ProjectModuleAttributionFactSet, ProjectModuleDependencyFact, ProjectModuleDependencyKind,
    ProjectModuleReferenceRole,
};
use pietto_project_core::_project::module_relation_resolution::ProjectModuleRelationResolutionIssueStatus;
use pietto_project_core::_project::module_semantic_fact_preservation::{
    ProjectModuleFactOccurrenceRole, ProjectModuleRelationSemanticFacts,
    ProjectModuleSemanticFactSet,
};
use pietto_project_core::_project::project_ir::{
    ProjectIRConcreteRelationSubject, ProjectIRFieldAnchor, ProjectIRInputSlotOccurrence,
    ProjectIRInputSlotRef, ProjectIRNonConcreteRelationSubject, ProjectIROutputAnchor,
    ProjectIROutputValueOccurrence, ProjectIROutputValueRef, ProjectIRPlanNodeOccurrence,
    ProjectIRPlanNodeRef, ProjectIRRelationAnchor, ProjectIRRelationConstructionEvidence,
    ProjectIRRelationConstructionState as State, ProjectIRRelationSubject,
    ProjectIRResolvedFieldAnchor, ProjectIRResolvedRelationAnchor, ProjectIRSnapshotScope,
    ProjectIRStructuralStage, ProjectIRStructuralUseOccurrence, ProjectIRUseAnchor,
    ProjectIRUseOccurrence, ProjectIRUseRef,
};

use crate::forge::{Project, py_panic};

/// `_base_source()`.
const BASE: &str = "shape Row:\n    id: Int\n    amount: Int\nsource rows: Row = postgres.table(\"rows\")\nquery first:\n    from rows\n    select:\n        id\n        amount\nquery result:\n    from first\n    select:\n        first_id = id\n        second_id = id\n";

/// `_semantic_project(root, source)`: parsed (asserted ok) and its empty semantic result.
fn semantic_project(name: &str, source: &str) -> Arc<ProjectSemanticResult> {
    Project::new(name, &[("main.pietto", source)]).semantic().1
}

fn fact_set(semantic: &ProjectSemanticResult) -> &Arc<ProjectModuleSemanticFactSet> {
    semantic
        .module_semantic_facts
        .as_ref()
        .expect("semantic facts")
}

fn attribution(semantic: &ProjectSemanticResult) -> &Arc<ProjectModuleAttributionFactSet> {
    semantic
        .module_attribution_facts
        .as_ref()
        .expect("attribution facts")
}

/// Every relation fact of `name`, in environment order.
fn relation_facts(
    semantic: &ProjectSemanticResult,
    name: &str,
) -> Vec<Arc<ProjectModuleRelationSemanticFacts>> {
    (fact_set(semantic).environments.iter())
        .flat_map(|environment| environment.relation_facts.iter())
        .filter(|fact| fact.owner.identity.declared_name == name)
        .cloned()
        .collect()
}

/// `_relation_fact(semantic, name)`: the one fact of `name`.
fn relation_fact(
    semantic: &ProjectSemanticResult,
    name: &str,
) -> Arc<ProjectModuleRelationSemanticFacts> {
    let matches = relation_facts(semantic, name);
    assert_eq!(matches.len(), 1);
    matches[0].clone()
}

/// `_relation_anchor(fact)`.
fn relation_anchor(fact: &ProjectModuleRelationSemanticFacts) -> Arc<ProjectIRRelationAnchor> {
    ProjectIRRelationAnchor::new(project_declaration_occurrence_identity(&fact.owner))
}

/// The first dependency of `kind` owned by `owner` that `matches`.
fn dependencies(
    attribution: &ProjectModuleAttributionFactSet,
    kind: ProjectModuleDependencyKind,
    owner: &Arc<ProjectDeclarationOccurrenceIdentity>,
) -> Vec<Arc<ProjectModuleDependencyFact>> {
    (attribution.dependencies.iter())
        .filter(|item| item.kind == kind && &item.reference.owner == owner)
        .cloned()
        .collect()
}

fn node(
    scope: &Arc<ProjectIRSnapshotScope>,
    position: i64,
    anchor: &Arc<ProjectIRRelationAnchor>,
) -> Arc<ProjectIRPlanNodeOccurrence> {
    ProjectIRPlanNodeOccurrence::new(ProjectIRPlanNodeRef::new(scope, position), anchor.clone())
}

fn slot(
    scope: &Arc<ProjectIRSnapshotScope>,
    position: i64,
    consumer: &Arc<ProjectIRPlanNodeOccurrence>,
    input_ordinal: i64,
) -> Arc<ProjectIRInputSlotOccurrence> {
    ProjectIRInputSlotOccurrence::new(
        ProjectIRInputSlotRef::new(scope, position),
        consumer.clone(),
        input_ordinal,
    )
}

/// tests/test_ir_project_scope.py::test_private_carrier_inventory_is_frozen_slotted_and_stage_specific
///
/// Type-enforced: the carriers' field lists, `__slots__`, keyword-only constructors and frozen
/// assignment are the Rust structs (`ProjectIRPlanNodeRef { scope, position }`, ...: fixed fields,
/// no `__dict__`, immutable behind `Arc`); `__all__ == ()` is the crate's `_project` privacy.
#[test]
fn test_private_carrier_inventory_is_frozen_slotted_and_stage_specific() {
    assert_eq!(
        State::ALL,
        [
            State::Concrete,
            State::Unknown,
            State::Deferred,
            State::Blocked,
            State::Ambiguous,
        ]
    );
    let scope = ProjectIRSnapshotScope::new();
    assert_eq!(scope.__repr__(), "ProjectIRSnapshotScope()");
    assert!(!scope.__repr__().contains("0x"));
    let node_ref = ProjectIRPlanNodeRef::new(&scope, 0);
    assert_eq!(node_ref.position, 0);
}

/// tests/test_ir_project_scope.py::test_relation_resolution_and_field_anchors_wrap_exact_existing_identities
///
/// Type-enforced: `ProjectIRFieldAnchor(identity="id")` (`Arc<ProjectModuleRowFieldIdentity>`).
#[test]
fn test_relation_resolution_and_field_anchors_wrap_exact_existing_identities() {
    let semantic = semantic_project("scope_anchors", BASE);
    let first = relation_fact(&semantic, "first");
    let result = relation_fact(&semantic, "result");
    let first_anchor = relation_anchor(&first);
    let result_anchor = relation_anchor(&result);
    assert_eq!(first_anchor.identity.identity.declared_name, "first");
    assert_eq!(result_anchor.identity.identity.declared_name, "result");

    let resolution = result.resolution.clone().expect("a resolution");
    let attribution = attribution(&semantic);
    let relation_dependency = dependencies(
        attribution,
        ProjectModuleDependencyKind::RelationReference,
        &result_anchor.identity,
    )[0]
    .clone();
    let resolved_anchor =
        ProjectIRResolvedRelationAnchor::new(resolution, relation_dependency.clone());
    assert_eq!(
        resolved_anchor.reference.role,
        ProjectModuleReferenceRole::RelationFrom
    );
    assert_eq!(resolved_anchor.reference.owner, result_anchor.identity);
    assert_eq!(resolved_anchor.target, first_anchor.identity);

    let lineage = attribution.find_row_lineage(&first_anchor.identity);
    assert!(lineage.len() == 1 && !lineage[0].fields.is_empty());
    let field_identity = lineage[0].fields[0].field.clone();
    let field_anchor = ProjectIRFieldAnchor::new(field_identity.clone());
    assert!(Arc::ptr_eq(&field_anchor.identity, &field_identity));
    assert_eq!(field_anchor.identity.owner, first_anchor.identity);
    let field_dependency = (attribution.dependencies.iter())
        .find(|item| {
            item.kind == ProjectModuleDependencyKind::RowFieldReference
                && item.target_row_field.as_ref() == Some(&field_identity)
                && item.reference.owner == result_anchor.identity
        })
        .expect("a field dependency")
        .clone();
    let resolved_field = ProjectIRResolvedFieldAnchor::new(field_dependency.clone());
    assert!(Arc::ptr_eq(
        &resolved_field.reference,
        &field_dependency.reference
    ));
    assert!(Arc::ptr_eq(&resolved_field.target, &field_identity));
    assert!(resolved_field.dependency.origin_path.is_some());

    let shape_identity = (attribution.declarations.iter())
        .find(|item| item.identity.identity.declaration_kind == ProjectSymbolKind::Shape)
        .expect("a shape")
        .identity
        .clone();
    assert_py_err!(
        py_panic(|| ProjectIRRelationAnchor::new(shape_identity)),
        ValueError,
        "relation declaration"
    );
    assert_py_err!(
        py_panic(|| ProjectIRResolvedFieldAnchor::new(relation_dependency)),
        ValueError,
        "dependency provenance"
    );
}

/// tests/test_ir_project_scope.py::test_repeated_field_uses_retain_role_source_order_and_slot_ordinal
#[test]
fn test_repeated_field_uses_retain_role_source_order_and_slot_ordinal() {
    let semantic = semantic_project("scope_repeated", BASE);
    let first_anchor = relation_anchor(&relation_fact(&semantic, "first"));
    let result_anchor = relation_anchor(&relation_fact(&semantic, "result"));
    let attribution = attribution(&semantic);
    let field_identity = attribution.find_row_lineage(&first_anchor.identity)[0].fields[0]
        .field
        .clone();
    let field_anchor = ProjectIRFieldAnchor::new(field_identity.clone());
    let field_dependencies: Vec<_> = (attribution.dependencies.iter())
        .filter(|item| {
            item.kind == ProjectModuleDependencyKind::RowFieldReference
                && item.target_row_field.as_ref() == Some(&field_identity)
                && item.reference.owner == result_anchor.identity
        })
        .cloned()
        .collect();
    assert_eq!(field_dependencies.len(), 2);
    let resolved_fields: Vec<_> = (field_dependencies.iter())
        .map(|item| ProjectIRResolvedFieldAnchor::new(item.clone()))
        .collect();
    let scope = ProjectIRSnapshotScope::new();
    let producer = node(&scope, 0, &first_anchor);
    let consumer = node(&scope, 1, &result_anchor);
    let output = ProjectIROutputValueOccurrence::new(
        ProjectIROutputValueRef::new(&scope, 0),
        producer.clone(),
        ProjectIROutputAnchor::ProjectIRFieldAnchor(field_anchor),
    );
    let slots: Vec<_> = (0..2)
        .map(|ordinal| slot(&scope, ordinal, &consumer, ordinal))
        .collect();
    let uses: Vec<_> = (0..2)
        .map(|ordinal| {
            ProjectIRUseOccurrence::new(
                ProjectIRUseRef::new(&scope, ordinal),
                output.clone(),
                slots[ordinal as usize].clone(),
                ProjectModuleFactOccurrenceRole::SelectValue,
                ordinal,
                ProjectIRUseAnchor::ProjectIRResolvedFieldAnchor(
                    resolved_fields[ordinal as usize].clone(),
                ),
            )
        })
        .collect();
    assert!(uses[0] != uses[1]);
    assert!(Arc::ptr_eq(&uses[0].output, &output) && Arc::ptr_eq(&uses[1].output, &output));
    assert_eq!(
        uses.iter()
            .map(|item| item.input_ordinal())
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(
        uses.iter()
            .map(|item| item.source_order)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert!(
        uses.iter()
            .all(|item| item.role == ProjectModuleFactOccurrenceRole::SelectValue)
    );

    let structural =
        |uses: &[Arc<ProjectIRUseOccurrence>]| -> Vec<ProjectIRStructuralUseOccurrence> {
            (uses.iter())
                .map(|item| ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(item.clone()))
                .collect()
        };
    let nodes = vec![producer.clone(), consumer.clone()];
    let stage = ProjectIRStructuralStage::new(
        scope.clone(),
        nodes.clone(),
        vec![output.clone()],
        slots.clone(),
        structural(&uses),
        vec![],
    );
    assert!(stage.uses == structural(&uses));
    assert!(stage.free_outer_bindings().is_empty());
    let anchors: Vec<_> = (uses.iter())
        .map(|item| match &item.anchor {
            ProjectIRUseAnchor::ProjectIRResolvedFieldAnchor(anchor) => anchor.clone(),
            other => panic!("not a field anchor: {other:?}"),
        })
        .collect();
    assert!(anchors[0].reference != anchors[1].reference);
    assert!(anchors[0].target == anchors[1].target && anchors[1].target == field_identity);
    assert!(
        anchors
            .iter()
            .all(|item| item.dependency.origin_path.is_some())
    );

    let stage_of = |input_slots: Vec<Arc<ProjectIRInputSlotOccurrence>>,
                    uses: Vec<ProjectIRStructuralUseOccurrence>| {
        py_panic(|| {
            ProjectIRStructuralStage::new(
                scope.clone(),
                nodes.clone(),
                vec![output.clone()],
                input_slots,
                uses,
                vec![],
            )
        })
    };
    let zero_ordinal = replace!(&*slots[1]; input_ordinal = 0).expect("a slot");
    assert_py_err!(
        stage_of(vec![slots[0].clone(), Arc::new(zero_ordinal)], vec![]),
        ValueError,
        "input ordinals"
    );
    let winner = replace!(&*uses[1]; slot = slots[0].clone()).expect("a use");
    assert_py_err!(
        stage_of(
            slots.clone(),
            structural(&[uses[0].clone(), Arc::new(winner)])
        ),
        ValueError,
        "cannot select a use winner"
    );
    let reordered = replace!(&*uses[1]; source_order = 0).expect("a use");
    assert_py_err!(
        stage_of(
            slots.clone(),
            structural(&[uses[0].clone(), Arc::new(reordered)])
        ),
        ValueError,
        "source order"
    );
}

/// tests/test_ir_project_scope.py::test_relation_dependency_composes_output_use_and_consumer_slot
#[test]
fn test_relation_dependency_composes_output_use_and_consumer_slot() {
    let semantic = semantic_project("scope_relation_use", BASE);
    let first = relation_fact(&semantic, "first");
    let result = relation_fact(&semantic, "result");
    let first_anchor = relation_anchor(&first);
    let result_anchor = relation_anchor(&result);
    let relation_dependency = dependencies(
        attribution(&semantic),
        ProjectModuleDependencyKind::RelationReference,
        &result_anchor.identity,
    )[0]
    .clone();
    let resolution_anchor = ProjectIRResolvedRelationAnchor::new(
        result.resolution.clone().expect("a resolution"),
        relation_dependency,
    );
    let scope = ProjectIRSnapshotScope::new();
    let producer = node(&scope, 0, &first_anchor);
    let consumer = node(&scope, 1, &result_anchor);
    let output = ProjectIROutputValueOccurrence::new(
        ProjectIROutputValueRef::new(&scope, 0),
        producer,
        ProjectIROutputAnchor::ProjectIRRelationAnchor(first_anchor.clone()),
    );
    let input = slot(&scope, 0, &consumer, 0);
    let use_of = |position: i64, role: ProjectModuleFactOccurrenceRole| {
        py_panic(|| {
            ProjectIRUseOccurrence::new(
                ProjectIRUseRef::new(&scope, position),
                output.clone(),
                input.clone(),
                role,
                position,
                ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(resolution_anchor.clone()),
            )
        })
    };
    let use_ = use_of(0, ProjectModuleFactOccurrenceRole::RelationInput).expect("a use");
    assert!(Arc::ptr_eq(&use_.output, &output));
    assert!(Arc::ptr_eq(&use_.slot, &input));
    assert_eq!(use_.input_ordinal(), 0);
    let ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(anchor) = &use_.anchor else {
        panic!("not a resolved relation anchor")
    };
    assert_eq!(anchor.target, first_anchor.identity);
    assert_eq!(anchor.reference.owner, result_anchor.identity);
    assert!(anchor.dependency.origin_path.is_some());

    assert_py_err!(
        use_of(1, ProjectModuleFactOccurrenceRole::SelectValue),
        ValueError,
        "RELATION_INPUT"
    );
}

/// tests/test_ir_project_scope.py::test_concrete_and_typed_non_concrete_subjects_prevent_mixed_states
///
/// Type-enforced: binding `root=` to `ProjectIRNonConcreteRelationSubject` (the struct has no
/// `root` or `reason` field), and the absent `UnknownPlanNode`-style classes (no such types).
#[test]
fn test_concrete_and_typed_non_concrete_subjects_prevent_mixed_states() {
    let source = format!(
        "{BASE}source unknown = postgres.table(\"unknown\")\nquery pending:\n    from unknown\n    select:\n        id\n"
    );
    let semantic = semantic_project("scope_subjects", &source);
    let first = relation_fact(&semantic, "first");
    let pending = relation_fact(&semantic, "pending");
    assert_eq!(first.state.status, ProjectRelationRowSchemaStatus::Concrete);
    assert_eq!(
        pending.state.status,
        ProjectRelationRowSchemaStatus::Unknown
    );
    let first_anchor = relation_anchor(&first);
    let pending_anchor = relation_anchor(&pending);
    let scope = ProjectIRSnapshotScope::new();
    let root = node(&scope, 0, &first_anchor);
    let concrete = ProjectIRConcreteRelationSubject::new(first_anchor, first, root.clone());
    let evidence =
        ProjectIRRelationConstructionEvidence::ProjectModuleRelationSemanticFacts(pending);
    let terminal_of = |state: State| {
        py_panic(|| {
            ProjectIRNonConcreteRelationSubject::new(
                pending_anchor.clone(),
                state,
                evidence.clone(),
            )
        })
    };
    let terminal = terminal_of(State::Unknown).expect("a terminal");
    assert_eq!(concrete.state(), State::Concrete);
    assert_eq!(terminal.state, State::Unknown);
    assert_py_err!(
        terminal_of(State::Concrete),
        ValueError,
        "non-concrete state"
    );

    let subjects = vec![
        ProjectIRRelationSubject::ProjectIRConcreteRelationSubject(concrete),
        ProjectIRRelationSubject::ProjectIRNonConcreteRelationSubject(terminal),
    ];
    let stage =
        ProjectIRStructuralStage::new(scope, vec![root], vec![], vec![], vec![], subjects.clone());
    assert!(stage.subjects == subjects);
}

/// tests/test_ir_project_scope.py::test_all_non_concrete_states_require_matching_exact_evidence
#[test]
fn test_all_non_concrete_states_require_matching_exact_evidence() {
    let unknown = semantic_project(
        "scope_unknown",
        "source unknown = postgres.table(\"unknown\")\nquery result:\n    from unknown\n    select:\n        id\n",
    );
    let deferred = semantic_project(
        "scope_deferred",
        "shape Row:\n    amount: Int\nsource rows: Row = postgres.table(\"rows\")\nquery pending:\n    from rows\n    group by:\n        amount\n    select:\n        amount\nquery result:\n    from pending\n    select:\n        amount\n",
    );
    let blocked = semantic_project(
        "scope_blocked",
        "query result:\n    from missing\n    select:\n        id\n",
    );
    let ambiguous = semantic_project(
        "scope_ambiguous",
        "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nquery duplicate:\n    from rows\n    select:\n        id\nquery duplicate:\n    from rows\n    select:\n        id\nquery result:\n    from duplicate\n    select:\n        id\n",
    );
    let evidence = [
        (State::Unknown, relation_fact(&unknown, "result")),
        (State::Deferred, relation_fact(&deferred, "result")),
        (State::Blocked, relation_fact(&blocked, "result")),
    ];
    assert_eq!(
        evidence
            .iter()
            .map(|(_, item)| item.state.status.value())
            .collect::<Vec<_>>(),
        ["unknown", "deferred", "blocked"]
    );
    let terminal_of = |fact: &Arc<ProjectModuleRelationSemanticFacts>, state: State| {
        py_panic(|| {
            ProjectIRNonConcreteRelationSubject::new(
                relation_anchor(fact),
                state,
                ProjectIRRelationConstructionEvidence::ProjectModuleRelationSemanticFacts(
                    fact.clone(),
                ),
            )
        })
    };
    for (state, fact) in &evidence {
        assert_eq!(terminal_of(fact, *state).expect("a terminal").state, *state);
    }

    let duplicate_facts = relation_facts(&ambiguous, "duplicate");
    assert_eq!(duplicate_facts.len(), 2);
    let ambiguous_fact = &duplicate_facts[0];
    let issue = (fact_set(&ambiguous).issues.iter())
        .find(|item| {
            item.status == ProjectModuleRelationResolutionIssueStatus::AmbiguousLocalRelationName
                && item.occurrences.contains(&ambiguous_fact.owner)
        })
        .expect("an ambiguity issue")
        .clone();
    let terminal = ProjectIRNonConcreteRelationSubject::new(
        relation_anchor(ambiguous_fact),
        State::Ambiguous,
        ProjectIRRelationConstructionEvidence::ProjectModuleRelationResolutionIssue(issue),
    );
    assert_eq!(terminal.state, State::Ambiguous);

    assert_py_err!(
        terminal_of(&evidence[0].1, State::Blocked),
        ValueError,
        "does not support construction state"
    );
}
