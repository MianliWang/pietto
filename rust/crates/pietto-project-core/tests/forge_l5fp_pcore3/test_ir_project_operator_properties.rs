//! `tests/test_ir_project_operator_properties.py`: the logical operator stage's transfers, row-shape
//! compatibility and operator formation, over hand-built `_row_pipeline`s.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::model::{ProjectSemanticResult, ProjectSymbolKind};
use pietto_project_core::_project::module_attribution::ProjectModuleDependencyKind;
use pietto_project_core::_project::module_semantic_fact_preservation::{
    ProjectModuleFactOccurrenceRole, ProjectModuleRelationSemanticFacts,
};
use pietto_project_core::_project::project_ir::{
    ProjectIRConcreteRelationSubject, ProjectIRInputSlotOccurrence, ProjectIRInputSlotRef,
    ProjectIROperatorFlowUseOccurrence, ProjectIROutputAnchor, ProjectIROutputValueOccurrence,
    ProjectIROutputValueRef, ProjectIRPlanNodeOccurrence, ProjectIRPlanNodeRef,
    ProjectIRRelationAnchor, ProjectIRRelationSubject, ProjectIRResolvedRelationAnchor,
    ProjectIRSnapshotScope, ProjectIRStructuralStage, ProjectIRStructuralUseOccurrence,
    ProjectIRUseAnchor, ProjectIRUseOccurrence, ProjectIRUseRef,
};
use pietto_project_core::_project::project_ir_construction::{_final_row_shape, _relation_anchor};
use pietto_project_core::_project::project_ir_operators::{
    ProjectIREstablishedPropertyTransfer, ProjectIRLogicalOperatorKind as K,
    ProjectIRLogicalOperatorOccurrence, ProjectIRLogicalOperatorStage,
    ProjectIRPreservedPropertyTransfer, ProjectIRPropertyTransfer, ProjectIRRowShapeCompatibility,
    ProjectIRRowShapeCompatibilityStatus, project_ir_preserved_property_slots,
};
use pietto_project_core::_project::project_ir_properties::{
    ProjectIRCurrentOutput, ProjectIRCurrentRowShape, ProjectIREstimateBoundary,
    ProjectIRPropertyAvailability, ProjectIRPropertyStage, ProjectIRProvidedBagMultiplicity,
    ProjectIRProvidedClosedBindings, ProjectIRProvidedOutputShape, ProjectIRProvidedProperty,
    ProjectIRProvidedPropertySlot as Slot, ProjectIRRelationRowOutput, ProjectIRRequiredRowShape,
    ProjectIRRowShape, ProjectIRScalarFieldOutput, ProjectIRStageRowCheckpoint,
    ProjectIRStageRowCheckpointKind as Checkpoint, ProjectIRStageRowField, ProjectIRStageRowShape,
    ProjectIRUnavailableProvidedProperty,
};

use crate::forge::{Project, Stages, py_panic};

const SOURCE: &str = "shape Row:\n    id: Int\n    value: Int | None\n    category: Text | None\n\
source rows: Row = postgres.table(\"rows\")\n\
query full:\n    from rows\n    let floor = 0\n    let child = window base\n    let base = window(partition by group_name order by total desc)\n    where id > floor\n    group by:\n        category\n    select:\n        group_name = category\n        total = sum(value)\n        ranking = row_number() window child\n    having:\n        total > 0\n    order by:\n        ranking\n    limit 5\n\
query filtered:\n    from rows\n    where id > 0\n    select:\n        id\n        value\n        category\n\
query ordered:\n    from rows\n    select:\n        id\n        value\n        category\n    order by:\n        id desc\n    limit 3\n\
query grouped:\n    from rows\n    group by:\n        category\n    select:\n        group_name = category\n        total = sum(value)\n\
query literal_satisfying:\n    from rows\n    group by:\n        category\n    select:\n        group_name = category\n        total = sum(value)\n    having:\n        True\n\
query consumer:\n    from filtered\n    select:\n        id\n        value\n        category\n";

/// `_semantic_project(tmp_path)`.
fn semantic_project(name: &str) -> (Stages, Arc<ProjectSemanticResult>) {
    let (stages, semantic) = Project::new(name, &[("main.pietto", SOURCE)]).semantic();
    assert!(semantic.module_semantic_facts.is_some());
    assert!(semantic.module_attribution_facts.is_some());
    (stages, semantic)
}

/// `_fact(semantic, name)`.
fn fact(semantic: &ProjectSemanticResult, name: &str) -> Arc<ProjectModuleRelationSemanticFacts> {
    let facts = semantic.module_semantic_facts.as_ref().expect("facts");
    let matches: Vec<_> = (facts.environments.iter())
        .flat_map(|environment| environment.relation_facts.iter())
        .filter(|fact| fact.owner.identity.declared_name == name)
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

/// `_row_shape(semantic, fact)`: source-field origins of a source, relation-output fields
/// otherwise (the construction module's final row shape reads the same two authorities).
fn row_shape(
    semantic: &ProjectSemanticResult,
    fact: &Arc<ProjectModuleRelationSemanticFacts>,
) -> Arc<ProjectIRRowShape> {
    let attribution = semantic.module_attribution_facts.as_ref().expect("facts");
    _final_row_shape(fact, attribution, &_relation_anchor(fact))
}

/// `_node(scope, position, anchor)`.
fn node(
    scope: &Arc<ProjectIRSnapshotScope>,
    position: i64,
    anchor: &Arc<ProjectIRRelationAnchor>,
) -> Arc<ProjectIRPlanNodeOccurrence> {
    ProjectIRPlanNodeOccurrence::new(ProjectIRPlanNodeRef::new(scope, position), anchor.clone())
}

/// `_stage_shape(fact, kind)`.
fn stage_shape(
    fact: &Arc<ProjectModuleRelationSemanticFacts>,
    kind: Checkpoint,
) -> Arc<ProjectIRStageRowShape> {
    let checkpoint = ProjectIRStageRowCheckpoint::new(_relation_anchor(fact), fact.clone(), kind);
    let schema = checkpoint.state.schema.clone().expect("a schema");
    let fields = (schema.fields.values().enumerate())
        .map(|(position, field)| {
            ProjectIRStageRowField::new(checkpoint.clone(), position as i64, field.clone())
        })
        .collect();
    ProjectIRStageRowShape::new(checkpoint, fields)
}

/// `_operator_shape(fact, final_shape, kind)`.
fn operator_shape(
    fact: &Arc<ProjectModuleRelationSemanticFacts>,
    final_shape: &Arc<ProjectIRRowShape>,
    kind: K,
) -> ProjectIRCurrentRowShape {
    let checkpoint = match kind {
        _ if fact.owner.identity.declaration_kind == ProjectSymbolKind::Source => None,
        K::RelationInput | K::RowFilter => Some(Checkpoint::Input),
        K::GroupAggregate | K::ResultFilter => Some(Checkpoint::BaseResult),
        K::WindowEvaluation => Some(Checkpoint::Final),
        _ => None,
    };
    match checkpoint {
        None => ProjectIRCurrentRowShape::ProjectIRRowShape(final_shape.clone()),
        Some(checkpoint) => {
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(stage_shape(fact, checkpoint))
        }
    }
}

/// `_RowPipeline`.
struct Rows {
    nodes: Vec<Arc<ProjectIRPlanNodeOccurrence>>,
    output_occurrences: Vec<Arc<ProjectIROutputValueOccurrence>>,
    row_outputs: Vec<Arc<ProjectIRRelationRowOutput>>,
    input_slots: Vec<Arc<ProjectIRInputSlotOccurrence>>,
    flow_uses: Vec<ProjectIRStructuralUseOccurrence>,
}

impl Rows {
    fn outputs(&self) -> Vec<ProjectIRCurrentOutput> {
        (self.row_outputs.iter())
            .map(|output| ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output.clone()))
            .collect()
    }
}

/// `_row_pipeline(semantic, fact, kinds, scope, node_offset=, output_offset=, slot_offset=,
/// use_offset=)`.
fn row_pipeline(
    semantic: &ProjectSemanticResult,
    fact: &Arc<ProjectModuleRelationSemanticFacts>,
    kinds: &[K],
    scope: &Arc<ProjectIRSnapshotScope>,
    offsets: [usize; 4],
) -> Rows {
    let [node_offset, output_offset, slot_offset, use_offset] = offsets.map(|item| item as i64);
    let anchor = _relation_anchor(fact);
    let nodes: Vec<_> = (0..kinds.len() as i64)
        .map(|position| node(scope, node_offset + position, &anchor))
        .collect();
    let final_shape = row_shape(semantic, fact);
    let (output_occurrences, row_outputs): (Vec<_>, Vec<_>) = (nodes.iter().zip(kinds))
        .enumerate()
        .map(|(position, (node, kind))| {
            let shape = operator_shape(fact, &final_shape, *kind);
            let occurrence = ProjectIROutputValueOccurrence::new(
                ProjectIROutputValueRef::new(scope, output_offset + position as i64),
                node.clone(),
                ProjectIROutputAnchor::ProjectIRRelationAnchor(shape.relation()),
            );
            let output = ProjectIRRelationRowOutput::new(occurrence.clone(), shape);
            (occurrence, output)
        })
        .unzip();
    let input_slots: Vec<_> = (nodes[1..].iter().enumerate())
        .map(|(position, node)| {
            ProjectIRInputSlotOccurrence::new(
                ProjectIRInputSlotRef::new(scope, slot_offset + position as i64),
                node.clone(),
                0,
            )
        })
        .collect();
    let flow_uses = (output_occurrences.iter().zip(&input_slots).enumerate())
        .map(|(position, (output, slot))| {
            ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(
                ProjectIROperatorFlowUseOccurrence::new(
                    ProjectIRUseRef::new(scope, use_offset + position as i64),
                    output.clone(),
                    slot.clone(),
                ),
            )
        })
        .collect();
    Rows {
        nodes,
        output_occurrences,
        row_outputs,
        input_slots,
        flow_uses,
    }
}

fn subject(
    anchor: &Arc<ProjectIRRelationAnchor>,
    fact: &Arc<ProjectModuleRelationSemanticFacts>,
    root: &Arc<ProjectIRPlanNodeOccurrence>,
) -> ProjectIRRelationSubject {
    ProjectIRRelationSubject::ProjectIRConcreteRelationSubject(
        ProjectIRConcreteRelationSubject::new(anchor.clone(), fact.clone(), root.clone()),
    )
}

fn operator_occurrences(
    ast: &Ast,
    nodes: &[Arc<ProjectIRPlanNodeOccurrence>],
    kinds: &[K],
    evidences: &[&Arc<ProjectModuleRelationSemanticFacts>],
) -> Vec<Arc<ProjectIRLogicalOperatorOccurrence>> {
    assert!(nodes.len() == kinds.len() && kinds.len() == evidences.len());
    (nodes.iter().zip(kinds).zip(evidences))
        .map(|((node, kind), evidence)| {
            ProjectIRLogicalOperatorOccurrence::new(ast, node.clone(), *kind, (*evidence).clone())
        })
        .collect()
}

fn stage(
    ast: &Ast,
    property_stage: &Arc<ProjectIRPropertyStage>,
    operators: Vec<Arc<ProjectIRLogicalOperatorOccurrence>>,
    transfers: Vec<ProjectIRPropertyTransfer>,
    compatibilities: Vec<Arc<ProjectIRRowShapeCompatibility>>,
) -> Result<Arc<ProjectIRLogicalOperatorStage>, pyvalue::PyError> {
    py_panic(|| {
        ProjectIRLogicalOperatorStage::new(
            ast,
            property_stage.clone(),
            operators,
            transfers,
            compatibilities,
        )
    })
}

fn output_shape(output: ProjectIRCurrentOutput) -> ProjectIRProvidedProperty {
    ProjectIRProvidedProperty::ProjectIRProvidedOutputShape(Arc::new(
        ProjectIRProvidedOutputShape { output },
    ))
}

fn relation(output: &Arc<ProjectIRRelationRowOutput>) -> ProjectIRCurrentOutput {
    ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output.clone())
}

fn established(
    operator: &Arc<ProjectIRLogicalOperatorOccurrence>,
    property: &ProjectIRProvidedProperty,
) -> ProjectIRPropertyTransfer {
    ProjectIRPropertyTransfer::ProjectIREstablishedPropertyTransfer(
        ProjectIREstablishedPropertyTransfer::new(operator.clone(), property.clone()),
    )
}

const FILTERED_KINDS: [K; 3] = [K::RelationInput, K::RowFilter, K::FinalProjection];

/// tests/test_ir_project_operator_properties.py::test_row_filter_preserves_only_exact_caller_supplied_properties
#[test]
fn test_row_filter_preserves_only_exact_caller_supplied_properties() {
    let (stages, semantic) = semantic_project("opprops_filter");
    let ast = &stages.ast;
    let fact = fact(&semantic, "filtered");
    let shape = row_shape(&semantic, &fact);
    let scope = ProjectIRSnapshotScope::new();
    let rows = row_pipeline(&semantic, &fact, &FILTERED_KINDS, &scope, [0; 4]);
    let nodes = &rows.nodes;
    let (first_output, second_output) = (&rows.row_outputs[0], &rows.row_outputs[1]);
    let structural = ProjectIRStructuralStage::new(
        scope.clone(),
        nodes.clone(),
        rows.output_occurrences.clone(),
        rows.input_slots.clone(),
        rows.flow_uses.clone(),
        vec![subject(&shape.relation, &fact, &nodes[2])],
    );
    let triple = |output: &Arc<ProjectIRRelationRowOutput>| {
        vec![
            output_shape(relation(output)),
            ProjectIRProvidedProperty::ProjectIRProvidedBagMultiplicity(Arc::new(
                ProjectIRProvidedBagMultiplicity {
                    output: output.clone(),
                },
            )),
            ProjectIRProvidedProperty::ProjectIRProvidedClosedBindings(Arc::new(
                ProjectIRProvidedClosedBindings {
                    output: output.clone(),
                },
            )),
        ]
    };
    let first_properties = triple(first_output);
    let second_properties = triple(second_output);
    let property_stage = ProjectIRPropertyStage::new(
        structural,
        ProjectIREstimateBoundary::new(scope),
        rows.outputs(),
        [first_properties.clone(), second_properties.clone()].concat(),
        Vec::new(),
        Vec::new(),
    );
    let operators = operator_occurrences(ast, nodes, &FILTERED_KINDS, &[&fact; 3]);
    let filter_operator = &operators[1];
    let transfers: Vec<_> = (first_properties.iter())
        .map(|property| established(&operators[0], property))
        .chain(first_properties.iter().zip(&second_properties).map(
            |(input_property, output_property)| {
                ProjectIRPropertyTransfer::ProjectIRPreservedPropertyTransfer(
                    ProjectIRPreservedPropertyTransfer::new(
                        filter_operator.clone(),
                        input_property.clone(),
                        output_property.clone(),
                    ),
                )
            },
        ))
        .collect();
    let logical = stage(
        ast,
        &property_stage,
        operators.clone(),
        transfers.clone(),
        Vec::new(),
    )
    .expect("a logical stage");
    assert!(logical.transfers == transfers);
    assert_py_err!(
        stage(
            ast,
            &property_stage,
            operators.clone(),
            transfers[..transfers.len() - 1].to_vec(),
            Vec::new(),
        ),
        ValueError,
        "requires one exact transfer proof"
    );
    let preserved = project_ir_preserved_property_slots(K::RowFilter);
    assert!(preserved.contains(&Slot::RelationResultOrdering));
    assert!(preserved.contains(&Slot::CardinalityBounds));
    assert!(!preserved.contains(&Slot::LocalGrainEvidence));

    let unknown = ProjectIRUnavailableProvidedProperty::new(
        relation(first_output),
        Slot::FactDomains,
        ProjectIRPropertyAvailability::Unknown,
    );
    assert_py_err!(
        py_panic(|| ProjectIRPreservedPropertyTransfer::new(
            filter_operator.clone(),
            ProjectIRProvidedProperty::ProjectIRUnavailableProvidedProperty(unknown),
            second_properties[0].clone(),
        )),
        ValueError,
        "cannot preserve"
    );
}

/// tests/test_ir_project_operator_properties.py::test_one_operator_retains_distinct_relation_and_scalar_output_transfers
#[test]
fn test_one_operator_retains_distinct_relation_and_scalar_output_transfers() {
    let (stages, semantic) = semantic_project("opprops_scalar");
    let ast = &stages.ast;
    let fact = fact(&semantic, "filtered");
    let shape = row_shape(&semantic, &fact);
    let scope = ProjectIRSnapshotScope::new();
    let rows = row_pipeline(&semantic, &fact, &FILTERED_KINDS, &scope, [0; 4]);
    let nodes = &rows.nodes;
    let input_output = &rows.row_outputs[0];
    let relation_output = &rows.row_outputs[2];
    let scalar_occurrence = ProjectIROutputValueOccurrence::new(
        ProjectIROutputValueRef::new(&scope, rows.output_occurrences.len() as i64),
        nodes[2].clone(),
        ProjectIROutputAnchor::ProjectIRFieldAnchor(shape.fields[0].anchor.clone()),
    );
    let scalar_output =
        ProjectIRCurrentOutput::ProjectIRScalarFieldOutput(ProjectIRScalarFieldOutput::new(
            scalar_occurrence.clone(),
            shape.clone(),
            shape.fields[0].clone(),
        ));
    let structural = ProjectIRStructuralStage::new(
        scope.clone(),
        nodes.clone(),
        [rows.output_occurrences.clone(), vec![scalar_occurrence]].concat(),
        rows.input_slots.clone(),
        rows.flow_uses.clone(),
        vec![subject(&shape.relation, &fact, &nodes[2])],
    );
    let input_shape = output_shape(relation(input_output));
    let relation_shape = output_shape(relation(relation_output));
    let scalar_shape = output_shape(scalar_output.clone());
    let property_stage = ProjectIRPropertyStage::new(
        structural,
        ProjectIREstimateBoundary::new(scope),
        [rows.outputs(), vec![scalar_output]].concat(),
        vec![
            input_shape.clone(),
            relation_shape.clone(),
            scalar_shape.clone(),
        ],
        Vec::new(),
        Vec::new(),
    );
    let operators = operator_occurrences(ast, nodes, &FILTERED_KINDS, &[&fact; 3]);
    let transfers = vec![
        established(&operators[0], &input_shape),
        established(&operators[2], &relation_shape),
        established(&operators[2], &scalar_shape),
    ];
    let logical = stage(
        ast,
        &property_stage,
        operators.clone(),
        transfers.clone(),
        Vec::new(),
    )
    .expect("a logical stage");
    assert!(logical.transfers == transfers);
    assert_py_err!(
        py_panic(|| ProjectIRPreservedPropertyTransfer::new(
            operators[1].clone(),
            input_shape.clone(),
            scalar_shape.clone(),
        )),
        ValueError,
        "cannot preserve"
    );
}

/// `_compatibility_stage(semantic)`.
fn compatibility_stage(
    ast: &Ast,
    semantic: &ProjectSemanticResult,
) -> (
    Arc<ProjectIRLogicalOperatorStage>,
    Arc<ProjectIRRowShapeCompatibility>,
    Arc<ProjectIRRequiredRowShape>,
) {
    let filtered = fact(semantic, "filtered");
    let consumer = fact(semantic, "consumer");
    let filtered_shape = row_shape(semantic, &filtered);
    let consumer_shape = row_shape(semantic, &consumer);
    let consumer_anchor = consumer_shape.relation.clone();
    let scope = ProjectIRSnapshotScope::new();
    let consumer_kinds = [K::RelationInput, K::FinalProjection];
    let filtered_rows = row_pipeline(semantic, &filtered, &FILTERED_KINDS, &scope, [0; 4]);
    let consumer_rows = row_pipeline(
        semantic,
        &consumer,
        &consumer_kinds,
        &scope,
        [
            filtered_rows.nodes.len(),
            filtered_rows.output_occurrences.len(),
            filtered_rows.input_slots.len(),
            filtered_rows.flow_uses.len(),
        ],
    );
    let nodes = [filtered_rows.nodes.clone(), consumer_rows.nodes.clone()].concat();
    let filtered_output = filtered_rows.row_outputs[2].clone();
    let input_slot = ProjectIRInputSlotOccurrence::new(
        ProjectIRInputSlotRef::new(
            &scope,
            (filtered_rows.input_slots.len() + consumer_rows.input_slots.len()) as i64,
        ),
        consumer_rows.nodes[0].clone(),
        0,
    );
    let attribution = semantic.module_attribution_facts.as_ref().expect("facts");
    let dependency = (attribution.dependencies.iter())
        .find(|item| {
            item.kind == ProjectModuleDependencyKind::RelationReference
                && item.reference.owner == consumer_anchor.identity
                && item.target_declaration.as_ref() == Some(&filtered_shape.relation.identity)
        })
        .expect("a relation reference")
        .clone();
    let authority = ProjectIRResolvedRelationAnchor::new(
        consumer.resolution.clone().expect("a resolution"),
        dependency,
    );
    let r#use = ProjectIRUseOccurrence::new(
        ProjectIRUseRef::new(
            &scope,
            (filtered_rows.flow_uses.len() + consumer_rows.flow_uses.len()) as i64,
        ),
        filtered_rows.output_occurrences[2].clone(),
        input_slot.clone(),
        ProjectModuleFactOccurrenceRole::RelationInput,
        0,
        ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(authority.clone()),
    );
    let structural = ProjectIRStructuralStage::new(
        scope.clone(),
        nodes.clone(),
        [
            filtered_rows.output_occurrences.clone(),
            consumer_rows.output_occurrences.clone(),
        ]
        .concat(),
        [
            filtered_rows.input_slots.clone(),
            consumer_rows.input_slots.clone(),
            vec![input_slot.clone()],
        ]
        .concat(),
        [
            filtered_rows.flow_uses.clone(),
            consumer_rows.flow_uses.clone(),
            vec![ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(
                r#use,
            )],
        ]
        .concat(),
        vec![
            subject(&filtered_shape.relation, &filtered, &filtered_rows.nodes[2]),
            subject(&consumer_anchor, &consumer, &consumer_rows.nodes[1]),
        ],
    );
    let provided = Arc::new(ProjectIRProvidedOutputShape {
        output: relation(&filtered_output),
    });
    let required = ProjectIRRequiredRowShape::new(input_slot, filtered_shape, authority);
    let property_stage = ProjectIRPropertyStage::new(
        structural,
        ProjectIREstimateBoundary::new(scope),
        [filtered_rows.outputs(), consumer_rows.outputs()].concat(),
        vec![ProjectIRProvidedProperty::ProjectIRProvidedOutputShape(
            provided.clone(),
        )],
        vec![required.clone()],
        Vec::new(),
    );
    let kinds = [FILTERED_KINDS.to_vec(), consumer_kinds.to_vec()].concat();
    let evidences = [&filtered, &filtered, &filtered, &consumer, &consumer];
    let operators = operator_occurrences(ast, &nodes, &kinds, &evidences);
    let compatibility = ProjectIRRowShapeCompatibility::new(provided.clone(), required.clone());
    let logical = stage(
        ast,
        &property_stage,
        operators.clone(),
        vec![established(
            &operators[2],
            &ProjectIRProvidedProperty::ProjectIRProvidedOutputShape(provided),
        )],
        vec![compatibility.clone()],
    )
    .expect("a logical stage");
    (logical, compatibility, required)
}

/// tests/test_ir_project_operator_properties.py::test_row_shape_compatibility_is_exact_consumer_side_and_fail_closed
///
/// `not hasattr(logical, "provider_search")`: type-enforced (`ProjectIRLogicalOperatorStage` has no
/// such field).
#[test]
fn test_row_shape_compatibility_is_exact_consumer_side_and_fail_closed() {
    let (stages, semantic) = semantic_project("opprops_compat");
    let ast = &stages.ast;
    let (logical, compatibility, required) = compatibility_stage(ast, &semantic);
    assert!(compatibility.satisfied());
    assert_eq!(
        compatibility.status,
        ProjectIRRowShapeCompatibilityStatus::Satisfied
    );
    let detached_shape = replace!(&*required.row_shape;
        evidence = Arc::new((*required.row_shape.evidence).clone()))
    .expect("an equal copy");
    let detached_required =
        replace!(&*required; row_shape = Arc::new(detached_shape)).expect("an equal copy");
    let mismatch = ProjectIRRowShapeCompatibility::new(
        compatibility.provided.clone(),
        Arc::new(detached_required),
    );
    assert!(!mismatch.satisfied());
    assert_eq!(
        mismatch.status,
        ProjectIRRowShapeCompatibilityStatus::NotSatisfied
    );
    assert!(logical.compatibilities.len() == 1 && logical.compatibilities[0] == compatibility);
    assert_py_err!(
        stage(
            ast,
            &logical.property_stage,
            logical.operators.clone(),
            logical.transfers.clone(),
            Vec::new(),
        ),
        ValueError,
        "one exact compatibility result"
    );
}

/// tests/test_ir_project_operator_properties.py::test_operator_stage_rejects_foreign_duplicate_missing_and_wrong_order
///
/// `FrozenInstanceError` on `logical_stage.operators = ()`: type-enforced
/// (`Arc<ProjectIRLogicalOperatorStage>`, no interior mutability).
#[test]
fn test_operator_stage_rejects_foreign_duplicate_missing_and_wrong_order() {
    let (stages, semantic) = semantic_project("opprops_order");
    let ast = &stages.ast;
    let fact = fact(&semantic, "full");
    // `_empty_pipeline(semantic, fact, tuple(ProjectIRLogicalOperatorKind))`
    let kinds = K::ALL;
    let scope = ProjectIRSnapshotScope::new();
    let rows = row_pipeline(&semantic, &fact, kinds, &scope, [0; 4]);
    let anchor = _relation_anchor(&fact);
    let structural = ProjectIRStructuralStage::new(
        scope.clone(),
        rows.nodes.clone(),
        rows.output_occurrences.clone(),
        rows.input_slots.clone(),
        rows.flow_uses.clone(),
        vec![subject(&anchor, &fact, rows.nodes.last().expect("a node"))],
    );
    let property_stage = ProjectIRPropertyStage::new(
        structural.clone(),
        ProjectIREstimateBoundary::new(scope),
        rows.outputs(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let original = operator_occurrences(ast, &rows.nodes, kinds, &vec![&fact; kinds.len()]);
    let logical_stage = stage(
        ast,
        &property_stage,
        original.clone(),
        Vec::new(),
        Vec::new(),
    )
    .expect("a logical stage");

    let forged =
        |index: usize, node: Option<&Arc<ProjectIRPlanNodeOccurrence>>, kind: Option<K>| {
            let base = &original[index];
            let node = node.unwrap_or(&base.node).clone();
            Arc::new(
                replace!(&**base => ast; node = node, kind = kind.unwrap_or(base.kind))
                    .expect("a valid occurrence"),
            )
        };
    let with_head = |head: Vec<Arc<ProjectIRLogicalOperatorOccurrence>>| {
        let rest = &original[head.len()..];
        [head, rest.to_vec()].concat()
    };
    let duplicate = forged(1, Some(&original[0].node), None);
    assert_py_err!(
        stage(
            ast,
            &property_stage,
            with_head(vec![original[0].clone(), duplicate]),
            Vec::new(),
            Vec::new(),
        ),
        ValueError,
        "cannot select an operator winner"
    );
    assert_py_err!(
        stage(
            ast,
            &property_stage,
            original[..original.len() - 1].to_vec(),
            Vec::new(),
            Vec::new(),
        ),
        ValueError,
        "every structural node"
    );
    let wrong_order = with_head(vec![
        forged(0, None, Some(K::RowFilter)),
        forged(1, None, Some(K::RelationInput)),
    ]);
    assert_py_err!(
        stage(ast, &property_stage, wrong_order, Vec::new(), Vec::new()),
        ValueError,
        "exact stage order"
    );
    let foreign_node = node(&ProjectIRSnapshotScope::new(), 0, &original[0].node.anchor);
    let foreign = forged(0, Some(&foreign_node), None);
    assert_py_err!(
        stage(
            ast,
            &property_stage,
            with_head(vec![foreign]),
            Vec::new(),
            Vec::new()
        ),
        ValueError,
        "every structural node"
    );
    assert!(logical_stage.property_stage.structural.nodes == structural.nodes);
    assert!(Arc::ptr_eq(&logical_stage.property_stage, &property_stage));
}
