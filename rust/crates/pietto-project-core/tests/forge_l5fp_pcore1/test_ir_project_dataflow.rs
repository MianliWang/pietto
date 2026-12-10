//! `tests/test_ir_project_dataflow.py`: the intra-relation dataflow carriers (semantic row
//! checkpoints, operator-flow uses, the logical operator stage's flow topology and preserved
//! property transfers) over hand-built `_pipeline`s.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::model::{
    ProjectRelationRowSchemaStatus, ProjectSemanticResult, ProjectSymbolKind,
};
use pietto_project_core::_project::module_attribution::ProjectModuleDependencyKind;
use pietto_project_core::_project::module_semantic_fact_preservation::{
    ProjectModuleFactOccurrenceRole, ProjectModuleRelationSemanticFacts,
};
use pietto_project_core::_project::project_ir::{
    ProjectIRConcreteRelationSubject, ProjectIRInputSlotOccurrence, ProjectIRInputSlotRef,
    ProjectIROperatorFlowUseOccurrence, ProjectIROutputAnchor, ProjectIROutputValueOccurrence,
    ProjectIROutputValueRef, ProjectIRPlanNodeOccurrence, ProjectIRPlanNodeRef,
    ProjectIRRelationSubject, ProjectIRResolvedRelationAnchor, ProjectIRSnapshotScope,
    ProjectIRStructuralStage, ProjectIRStructuralUseOccurrence, ProjectIRUseAnchor,
    ProjectIRUseOccurrence, ProjectIRUseRef,
};
use pietto_project_core::_project::project_ir_construction::{_final_row_shape, _relation_anchor};
use pietto_project_core::_project::project_ir_operators::{
    ProjectIREstablishedPropertyTransfer, ProjectIRLogicalOperatorKind as K,
    ProjectIRLogicalOperatorOccurrence, ProjectIRLogicalOperatorStage,
    ProjectIRPreservedPropertyTransfer, ProjectIRPropertyTransfer,
};
use pietto_project_core::_project::project_ir_properties::{
    ProjectIRCurrentOutput, ProjectIRCurrentRowShape, ProjectIREstimateBoundary,
    ProjectIRPropertyStage, ProjectIRProvidedBagMultiplicity, ProjectIRProvidedProperty,
    ProjectIRRelationRowOutput, ProjectIRStageRowCheckpoint,
    ProjectIRStageRowCheckpointKind as Checkpoint, ProjectIRStageRowField, ProjectIRStageRowShape,
};

use crate::forge::{Project, Stages, py_panic};

/// `_source()`.
const SOURCE: &str = "shape Row:\n    id: Int\n    amount: Int | None\n    category: Text | None\n\
source rows: Row = postgres.table(\"rows\")\n\
query simple:\n    from rows\n    select:\n        id\n        amount\n\
query group_window:\n    from rows\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\n        ranking = row_number() window(order by total desc)\n\
query full:\n    from rows\n    let floor = 0\n    where id > floor\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\n        ranking = row_number() window(order by total desc)\n    having:\n        total > 0\n    order by:\n        ranking\n    limit 5\n\
query broken:\n    from rows\n    select:\n        missing\n";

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

/// `_shape_for_operator(fact, final_shape, kind)`.
fn shape_for_operator(
    semantic: &ProjectSemanticResult,
    fact: &Arc<ProjectModuleRelationSemanticFacts>,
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
        None => ProjectIRCurrentRowShape::ProjectIRRowShape(_final_row_shape(
            fact,
            semantic.module_attribution_facts.as_ref().expect("facts"),
            &_relation_anchor(fact),
        )),
        Some(checkpoint) => {
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(stage_shape(fact, checkpoint))
        }
    }
}

/// `_Pipeline`.
struct Pipeline {
    structural: Arc<ProjectIRStructuralStage>,
    property_stage: Arc<ProjectIRPropertyStage>,
    operators: Vec<Arc<ProjectIRLogicalOperatorOccurrence>>,
    logical: Arc<ProjectIRLogicalOperatorStage>,
    row_outputs: Vec<Arc<ProjectIRRelationRowOutput>>,
    flow_uses: Vec<Arc<ProjectIROperatorFlowUseOccurrence>>,
}

fn flows(
    uses: &[Arc<ProjectIROperatorFlowUseOccurrence>],
) -> Vec<ProjectIRStructuralUseOccurrence> {
    (uses.iter())
        .map(|item| {
            ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(item.clone())
        })
        .collect()
}

/// `_pipeline(semantic, fact, kinds)`.
fn pipeline(
    ast: &Ast,
    semantic: &ProjectSemanticResult,
    fact: &Arc<ProjectModuleRelationSemanticFacts>,
    kinds: &[K],
) -> Pipeline {
    let scope = ProjectIRSnapshotScope::new();
    let relation = _relation_anchor(fact);
    let nodes: Vec<_> = (0..kinds.len() as i64)
        .map(|position| {
            ProjectIRPlanNodeOccurrence::new(
                ProjectIRPlanNodeRef::new(&scope, position),
                relation.clone(),
            )
        })
        .collect();
    let (occurrences, row_outputs): (Vec<_>, Vec<_>) = (nodes.iter().zip(kinds))
        .enumerate()
        .map(|(position, (node, kind))| {
            let occurrence = ProjectIROutputValueOccurrence::new(
                ProjectIROutputValueRef::new(&scope, position as i64),
                node.clone(),
                ProjectIROutputAnchor::ProjectIRRelationAnchor(relation.clone()),
            );
            let shape = shape_for_operator(semantic, fact, *kind);
            (
                occurrence.clone(),
                ProjectIRRelationRowOutput::new(occurrence, shape),
            )
        })
        .unzip();
    let slots: Vec<_> = (nodes[1..].iter().enumerate())
        .map(|(position, node)| {
            ProjectIRInputSlotOccurrence::new(
                ProjectIRInputSlotRef::new(&scope, position as i64),
                node.clone(),
                0,
            )
        })
        .collect();
    let flow_uses: Vec<_> = (occurrences.iter().zip(&slots).enumerate())
        .map(|(position, (output, slot))| {
            ProjectIROperatorFlowUseOccurrence::new(
                ProjectIRUseRef::new(&scope, position as i64),
                output.clone(),
                slot.clone(),
            )
        })
        .collect();
    let structural = ProjectIRStructuralStage::new(
        scope.clone(),
        nodes.clone(),
        occurrences,
        slots,
        flows(&flow_uses),
        vec![ProjectIRRelationSubject::ProjectIRConcreteRelationSubject(
            ProjectIRConcreteRelationSubject::new(
                relation,
                fact.clone(),
                nodes.last().expect("a node").clone(),
            ),
        )],
    );
    let property_stage = ProjectIRPropertyStage::new(
        structural.clone(),
        ProjectIREstimateBoundary::new(scope),
        (row_outputs.iter())
            .map(|output| ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output.clone()))
            .collect(),
        vec![],
        vec![],
        vec![],
    );
    let operators: Vec<_> = (nodes.iter().zip(kinds))
        .map(|(node, kind)| {
            ProjectIRLogicalOperatorOccurrence::new(ast, node.clone(), *kind, fact.clone())
        })
        .collect();
    let logical = ProjectIRLogicalOperatorStage::new(
        ast,
        property_stage.clone(),
        operators.clone(),
        vec![],
        vec![],
    );
    Pipeline {
        structural,
        property_stage,
        operators,
        logical,
        row_outputs,
        flow_uses,
    }
}

fn field_names(
    state: &pietto_project_core::_project::model::ProjectRelationRowSchemaState,
) -> Vec<&str> {
    let schema = state.schema.as_ref().expect("a schema");
    schema.fields.keys().map(String::as_str).collect()
}

/// tests/test_ir_project_dataflow.py::test_semantic_input_base_result_and_final_checkpoints_are_exact
#[test]
fn test_semantic_input_base_result_and_final_checkpoints_are_exact() {
    let (_stages, semantic) = semantic_project("dataflow_checkpoints");
    let rows = fact(&semantic, "rows");
    let simple = fact(&semantic, "simple");
    let group_window = fact(&semantic, "group_window");
    let readiness = (group_window.aggregate_grouped_clause_readiness.clone()).expect("readiness");

    assert!(rows.input_state.is_none());
    assert!(rows.base_result_state.is_none());
    let simple_input = simple.input_state.as_ref().expect("an input state");
    assert!(Arc::ptr_eq(simple_input, &rows.state));
    assert!(Arc::ptr_eq(
        simple.base_result_state.as_ref().expect("a base"),
        &simple.state
    ));
    assert_eq!(field_names(simple_input), ["id", "amount", "category"]);
    assert_eq!(field_names(&simple.state), ["id", "amount"]);

    let group_base = group_window.base_result_state.as_ref().expect("a base");
    assert!(Arc::ptr_eq(
        group_window.input_state.as_ref().expect("an input"),
        &rows.state
    ));
    assert!(Arc::ptr_eq(group_base, &readiness.finalization.state));
    assert!(!Arc::ptr_eq(group_base, &group_window.state));
    assert_eq!(field_names(group_base), ["category", "total"]);
    assert_eq!(
        field_names(&group_window.state),
        ["category", "total", "ranking"]
    );

    let broken = fact(&semantic, "broken");
    assert!(Arc::ptr_eq(
        broken.input_state.as_ref().expect("an input"),
        &rows.state
    ));
    assert!(Arc::ptr_eq(
        broken.base_result_state.as_ref().expect("a base"),
        &broken.state
    ));
    assert_eq!(broken.state.status, ProjectRelationRowSchemaStatus::Unknown);
    assert_py_err!(
        py_panic(|| stage_shape(&broken, Checkpoint::BaseResult)),
        ValueError,
        "concrete checkpoint"
    );
}

/// tests/test_ir_project_dataflow.py::test_semantic_use_and_operator_flow_use_keep_separate_authority
///
/// Type-enforced: the flow use's field list `("ref", "output", "slot")` and the absent
/// `source_order`/`anchor` (`ProjectIROperatorFlowUseOccurrence` has exactly those three fields).
#[test]
fn test_semantic_use_and_operator_flow_use_keep_separate_authority() {
    let (stages, semantic) = semantic_project("dataflow_flow_use");
    let simple = fact(&semantic, "simple");
    let pipeline = pipeline(
        &stages.ast,
        &semantic,
        &simple,
        &[K::RelationInput, K::FinalProjection],
    );
    let flow = &pipeline.flow_uses[0];
    assert!(Arc::ptr_eq(
        &flow.output,
        &pipeline.row_outputs[0].occurrence
    ));
    assert!(Arc::ptr_eq(
        &flow.slot.consumer,
        &pipeline.operators[1].node
    ));

    let attribution = semantic.module_attribution_facts.as_ref().expect("facts");
    let owner = _relation_anchor(&simple).identity.clone();
    let dependency = (attribution.dependencies.iter())
        .find(|item| {
            item.kind == ProjectModuleDependencyKind::RelationReference
                && item.reference.owner == owner
        })
        .expect("a relation dependency")
        .clone();
    let semantic_anchor = ProjectIRResolvedRelationAnchor::new(
        simple.resolution.clone().expect("a resolution"),
        dependency,
    );
    assert_py_err!(
        py_panic(|| {
            ProjectIRUseOccurrence::new(
                ProjectIRUseRef::new(&pipeline.structural.scope, 1),
                pipeline.row_outputs[0].occurrence.clone(),
                flow.slot.clone(),
                ProjectModuleFactOccurrenceRole::RelationInput,
                0,
                ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(semantic_anchor),
            )
        }),
        ValueError,
        "exact endpoints"
    );
}

/// tests/test_ir_project_dataflow.py::test_flow_topology_rejects_missing_skipped_cross_relation_and_tuple_drift
#[test]
fn test_flow_topology_rejects_missing_skipped_cross_relation_and_tuple_drift() {
    let (stages, semantic) = semantic_project("dataflow_topology");
    let ast = &stages.ast;
    let full = fact(&semantic, "full");
    let pipeline = pipeline(ast, &semantic, &full, K::ALL);
    let structural = &pipeline.structural;
    let logical_of = |structural: ProjectIRStructuralStage| {
        let property_stage = replace!(&*pipeline.property_stage; structural = Arc::new(structural))
            .expect("a property stage");
        replace!(&*pipeline.logical => ast; property_stage = Arc::new(property_stage))
    };

    let missing =
        replace!(&**structural; uses = structural.uses[..structural.uses.len() - 1].to_vec())
            .expect("a structural stage");
    assert_py_err!(logical_of(missing), ValueError, "topology must agree");

    let rewired = replace!(&*pipeline.flow_uses[1]; output = pipeline.flow_uses[0].output.clone())
        .expect("a flow use");
    let mut uses = pipeline.flow_uses.clone();
    uses[1] = Arc::new(rewired);
    let rewired = replace!(&**structural; uses = flows(&uses)).expect("a structural stage");
    assert_py_err!(logical_of(rewired), ValueError, "topology must agree");

    let mut wrong_order = pipeline.operators.clone();
    wrong_order[0] = Arc::new(
        replace!(&*pipeline.operators[0] => ast; kind = K::RowFilter).expect("an operator"),
    );
    wrong_order[1] = Arc::new(
        replace!(&*pipeline.operators[1] => ast; kind = K::RelationInput).expect("an operator"),
    );
    assert_py_err!(
        replace!(&*pipeline.logical => ast; operators = wrong_order),
        ValueError,
        "exact stage order"
    );

    let simple = fact(&semantic, "simple");
    let foreign_node = ProjectIRPlanNodeOccurrence::new(
        ProjectIRPlanNodeRef::new(&structural.scope, structural.nodes.len() as i64),
        _relation_anchor(&simple),
    );
    let foreign_slot = ProjectIRInputSlotOccurrence::new(
        ProjectIRInputSlotRef::new(&structural.scope, structural.input_slots.len() as i64),
        foreign_node,
        0,
    );
    assert_py_err!(
        py_panic(|| {
            ProjectIROperatorFlowUseOccurrence::new(
                ProjectIRUseRef::new(&structural.scope, structural.uses.len() as i64),
                pipeline.row_outputs[0].occurrence.clone(),
                foreign_slot,
            )
        }),
        ValueError,
        "within one relation"
    );
}

/// tests/test_ir_project_dataflow.py::test_preserved_property_uses_exact_flow_predecessor
#[test]
fn test_preserved_property_uses_exact_flow_predecessor() {
    let (stages, semantic) = semantic_project("dataflow_preserved");
    let ast = &stages.ast;
    let simple = fact(&semantic, "simple");
    let pipeline = pipeline(
        ast,
        &semantic,
        &simple,
        &[K::RelationInput, K::FinalProjection],
    );
    let bag = |output: &Arc<ProjectIRRelationRowOutput>| {
        ProjectIRProvidedProperty::ProjectIRProvidedBagMultiplicity(Arc::new(
            ProjectIRProvidedBagMultiplicity {
                output: output.clone(),
            },
        ))
    };
    let (input_bag, final_bag) = (bag(&pipeline.row_outputs[0]), bag(&pipeline.row_outputs[1]));
    let property_stage =
        replace!(&*pipeline.property_stage; provided = vec![input_bag.clone(), final_bag.clone()])
            .expect("a property stage");
    let established = ProjectIRPropertyTransfer::ProjectIREstablishedPropertyTransfer(
        ProjectIREstablishedPropertyTransfer::new(pipeline.operators[0].clone(), input_bag.clone()),
    );
    let preserved = ProjectIRPreservedPropertyTransfer::new(
        pipeline.operators[1].clone(),
        input_bag,
        final_bag.clone(),
    );
    let transfers = vec![
        established.clone(),
        ProjectIRPropertyTransfer::ProjectIRPreservedPropertyTransfer(preserved.clone()),
    ];
    let logical = ProjectIRLogicalOperatorStage::new(
        ast,
        Arc::new(property_stage),
        pipeline.operators.clone(),
        transfers.clone(),
        vec![],
    );
    assert!(logical.transfers == transfers);

    let wrong_input = replace!(&*preserved; input_property = final_bag).expect("a transfer");
    assert_py_err!(
        replace!(&*logical => ast; transfers = vec![
            established,
            ProjectIRPropertyTransfer::ProjectIRPreservedPropertyTransfer(Arc::new(wrong_input)),
        ]),
        ValueError,
        "exact flow predecessor"
    );
}
