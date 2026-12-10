//! `tests/test_ir_project_row_properties.py`: the property stage's row shapes, provided and
//! required domains, effects and estimate boundary, over the hand-built `_property_case`.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_project_core::_project::model::{
    ProjectModuleRowFieldIdentity, ProjectModuleRowFieldKind, ProjectRelationRowSchemaStatus,
    ProjectSemanticResult,
};
use pietto_project_core::_project::module_attribution::ProjectModuleDependencyKind;
use pietto_project_core::_project::module_semantic_fact_preservation::{
    ProjectModuleFactOccurrenceRole, ProjectModuleRelationSemanticFacts,
};
use pietto_project_core::_project::project_ir::{
    ProjectIRConcreteRelationSubject, ProjectIRFieldAnchor, ProjectIRInputSlotOccurrence,
    ProjectIRInputSlotRef, ProjectIROutputAnchor, ProjectIROutputValueOccurrence,
    ProjectIROutputValueRef, ProjectIRPlanNodeOccurrence, ProjectIRPlanNodeRef,
    ProjectIRRelationSubject, ProjectIRResolvedRelationAnchor, ProjectIRSnapshotScope,
    ProjectIRStructuralStage, ProjectIRStructuralUseOccurrence, ProjectIRUseAnchor,
    ProjectIRUseOccurrence, ProjectIRUseRef,
};
use pietto_project_core::_project::project_ir_construction::_relation_anchor;
use pietto_project_core::_project::project_ir_properties::{
    ProjectIRCurrentOutput, ProjectIRCurrentRowShape, ProjectIRDeterminismEvidence,
    ProjectIREffectEvidence, ProjectIRErrorBehaviorEvidence, ProjectIREstimateBoundary,
    ProjectIREvaluationCountEvidence, ProjectIRPropertyStage,
    ProjectIRProvidedCardinalityUpperBound, ProjectIRProvidedLocalGrainEvidence,
    ProjectIRProvidedOutputShape, ProjectIRProvidedProperty, ProjectIRProvidedRelationOrdering,
    ProjectIRRelationRowOutput, ProjectIRRequiredRowShape, ProjectIRRowField, ProjectIRRowShape,
    ProjectIRScalarFieldOutput, ProjectIRSideEffectEvidence,
};
use pietto_project_core::_project::window_semantics::WindowAnalysis;
use pietto_project_core::py::{GroupByItemOrOrderItemOrNameExprOrCallExpr as Occurrence, Never};

use crate::forge::{Project, Stages, py_panic, reversed};

const SOURCE: &str = "shape Row:\n    status: Text\n    gross: Int\n\
source rows: Row = postgres.table(\"rows\")\n\
query grouped:\n    from rows\n    group by:\n        status\n    select:\n        label = status\n        total = sum(gross)\n    order by:\n        total desc\n        label asc\n    limit 5\n\
query result:\n    from grouped\n    select:\n        label\n        total\n\
query ranked:\n    from rows\n    select:\n        rank = row_number() window(order by gross)\n";

/// `_relation_fact(semantic, name)`.
fn relation_fact(
    semantic: &ProjectSemanticResult,
    name: &str,
) -> Arc<ProjectModuleRelationSemanticFacts> {
    let facts = semantic.module_semantic_facts.as_ref().expect("facts");
    let matches: Vec<_> = (facts.environments.iter())
        .flat_map(|environment| environment.relation_facts.iter())
        .filter(|fact| fact.owner.identity.declared_name == name)
        .cloned()
        .collect();
    assert_eq!(matches.len(), 1, "{name}");
    matches[0].clone()
}

/// `_row_shape(semantic, fact)`: lineage field identities (or relation-output identities by
/// position when the lineage has none), zipped with the concrete schema's fields.
fn row_shape(
    semantic: &ProjectSemanticResult,
    fact: &Arc<ProjectModuleRelationSemanticFacts>,
) -> Arc<ProjectIRRowShape> {
    assert_eq!(fact.state.status, ProjectRelationRowSchemaStatus::Concrete);
    let schema = fact.state.schema.as_ref().expect("schema");
    let attribution = semantic.module_attribution_facts.as_ref().expect("facts");
    let relation = _relation_anchor(fact);
    let lineages = attribution.find_row_lineage(&relation.identity);
    assert_eq!(lineages.len(), 1);
    let evidence: Vec<_> = schema.fields.values().cloned().collect();
    let mut identities: Vec<_> = (lineages[0].fields.iter())
        .map(|item| item.field.clone())
        .collect();
    if identities.is_empty() {
        identities = (evidence.iter().enumerate())
            .map(|(position, field)| {
                let identity = ProjectModuleRowFieldIdentity {
                    owner: relation.identity.clone(),
                    kind: ProjectModuleRowFieldKind::RelationOutput,
                    field_position: position as i64,
                    name: field.name.clone(),
                };
                identity.__post_init__().expect("identity");
                Arc::new(identity)
            })
            .collect();
    }
    assert_eq!(identities.len(), evidence.len());
    ProjectIRRowShape::new(
        relation,
        fact.clone(),
        (identities.into_iter().zip(evidence))
            .map(|(identity, field)| {
                ProjectIRRowField::new(ProjectIRFieldAnchor::new(identity), field)
            })
            .collect(),
    )
}

/// `_PropertyCase`.
struct Case {
    stages: Stages,
    semantic: Arc<ProjectSemanticResult>,
    grouped_fact: Arc<ProjectModuleRelationSemanticFacts>,
    structural: Arc<ProjectIRStructuralStage>,
    outputs: Vec<ProjectIRCurrentOutput>,
    relation_output: Arc<ProjectIRRelationRowOutput>,
    scalar_outputs: Vec<ProjectIRCurrentOutput>,
    input_slot: Arc<ProjectIRInputSlotOccurrence>,
    required_authority: Arc<ProjectIRResolvedRelationAnchor>,
}

impl Case {
    fn ast(&self) -> &Ast {
        &self.stages.ast
    }

    /// `_estimate(case)`.
    fn estimate(&self) -> Arc<ProjectIREstimateBoundary> {
        ProjectIREstimateBoundary::new(self.structural.scope.clone())
    }

    fn shape(&self) -> Arc<ProjectIRRowShape> {
        match &self.relation_output.row_shape {
            ProjectIRCurrentRowShape::ProjectIRRowShape(shape) => shape.clone(),
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(_) => panic!("a final row shape"),
        }
    }

    fn stage(
        &self,
        outputs: Vec<ProjectIRCurrentOutput>,
        provided: Vec<ProjectIRProvidedProperty>,
    ) -> Result<Arc<ProjectIRPropertyStage>, pyvalue::PyError> {
        py_panic(|| {
            ProjectIRPropertyStage::new(
                self.structural.clone(),
                self.estimate(),
                outputs,
                provided,
                Vec::new(),
                Vec::new(),
            )
        })
    }
}

/// `_property_case(tmp_path)`.
fn property_case(name: &str) -> Case {
    let (stages, semantic) = Project::new(name, &[("main.pietto", SOURCE)]).semantic();
    assert!(semantic.module_semantic_facts.is_some());
    assert!(semantic.module_attribution_facts.is_some());
    let grouped_fact = relation_fact(&semantic, "grouped");
    let result_fact = relation_fact(&semantic, "result");
    let shape = row_shape(&semantic, &grouped_fact);
    let result_anchor = _relation_anchor(&result_fact);
    let scope = ProjectIRSnapshotScope::new();
    let producer = ProjectIRPlanNodeOccurrence::new(
        ProjectIRPlanNodeRef::new(&scope, 0),
        shape.relation.clone(),
    );
    let consumer = ProjectIRPlanNodeOccurrence::new(
        ProjectIRPlanNodeRef::new(&scope, 1),
        result_anchor.clone(),
    );
    let relation_occurrence = ProjectIROutputValueOccurrence::new(
        ProjectIROutputValueRef::new(&scope, 0),
        producer.clone(),
        ProjectIROutputAnchor::ProjectIRRelationAnchor(shape.relation.clone()),
    );
    let field_occurrences: Vec<_> = (shape.fields.iter().enumerate())
        .map(|(index, item)| {
            ProjectIROutputValueOccurrence::new(
                ProjectIROutputValueRef::new(&scope, index as i64 + 1),
                producer.clone(),
                ProjectIROutputAnchor::ProjectIRFieldAnchor(item.anchor.clone()),
            )
        })
        .collect();
    let input_slot =
        ProjectIRInputSlotOccurrence::new(ProjectIRInputSlotRef::new(&scope, 0), consumer, 0);
    let attribution = semantic.module_attribution_facts.as_ref().expect("facts");
    let dependency = (attribution.dependencies.iter())
        .find(|item| {
            item.kind == ProjectModuleDependencyKind::RelationReference
                && item.reference.owner == result_anchor.identity
                && item.target_declaration.as_ref() == Some(&shape.relation.identity)
        })
        .expect("a relation reference")
        .clone();
    let required_authority = ProjectIRResolvedRelationAnchor::new(
        result_fact.resolution.clone().expect("a resolution"),
        dependency,
    );
    let r#use = ProjectIRUseOccurrence::new(
        ProjectIRUseRef::new(&scope, 0),
        relation_occurrence.clone(),
        input_slot.clone(),
        ProjectModuleFactOccurrenceRole::RelationInput,
        0,
        ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(required_authority.clone()),
    );
    let structural = ProjectIRStructuralStage::new(
        scope,
        vec![producer.clone(), input_slot.consumer.clone()],
        std::iter::once(relation_occurrence.clone())
            .chain(field_occurrences.iter().cloned())
            .collect(),
        vec![input_slot.clone()],
        vec![ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(
            r#use,
        )],
        vec![ProjectIRRelationSubject::ProjectIRConcreteRelationSubject(
            ProjectIRConcreteRelationSubject::new(
                shape.relation.clone(),
                grouped_fact.clone(),
                producer,
            ),
        )],
    );
    let relation_output = ProjectIRRelationRowOutput::new(
        relation_occurrence,
        ProjectIRCurrentRowShape::ProjectIRRowShape(shape.clone()),
    );
    let scalar_outputs: Vec<_> = (field_occurrences.into_iter().zip(&shape.fields))
        .map(|(occurrence, item)| {
            ProjectIRCurrentOutput::ProjectIRScalarFieldOutput(ProjectIRScalarFieldOutput::new(
                occurrence,
                shape.clone(),
                item.clone(),
            ))
        })
        .collect();
    let outputs = std::iter::once(ProjectIRCurrentOutput::ProjectIRRelationRowOutput(
        relation_output.clone(),
    ))
    .chain(scalar_outputs.iter().cloned())
    .collect();
    Case {
        stages,
        semantic,
        grouped_fact,
        structural,
        outputs,
        relation_output,
        scalar_outputs,
        input_slot,
        required_authority,
    }
}

/// `replace(fact)`: an equal copy that is not the same object.
fn copy_of(
    fact: &Arc<ProjectModuleRelationSemanticFacts>,
) -> Arc<ProjectModuleRelationSemanticFacts> {
    Arc::new((**fact).clone())
}

/// tests/test_ir_project_row_properties.py::test_exact_ordered_row_shape_retains_field_identity_type_and_occurrences
///
/// `item.evidence.resolved_type is not None`: type-enforced (`ProjectRowField::resolved_type` is
/// an `Arc<ProjectResolvedType>`, never absent).
#[test]
fn test_exact_ordered_row_shape_retains_field_identity_type_and_occurrences() {
    let case = property_case("rowprops_order");
    let shape = case.shape();
    assert_eq!(
        (shape.fields.iter())
            .map(|item| item.anchor.identity.field_position)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(
        (shape.fields.iter())
            .map(|item| item.anchor.identity.name.as_str())
            .collect::<Vec<_>>(),
        ["label", "total"]
    );
    assert_eq!(
        (shape.fields.iter())
            .map(|item| item.evidence.name.as_str())
            .collect::<Vec<_>>(),
        ["label", "total"]
    );

    let scope = ProjectIRSnapshotScope::new();
    let node = ProjectIRPlanNodeOccurrence::new(
        ProjectIRPlanNodeRef::new(&scope, 0),
        shape.relation.clone(),
    );
    let occurrences: Vec<_> = (0..2)
        .map(|position| {
            ProjectIROutputValueOccurrence::new(
                ProjectIROutputValueRef::new(&scope, position),
                node.clone(),
                ProjectIROutputAnchor::ProjectIRRelationAnchor(shape.relation.clone()),
            )
        })
        .collect();
    let structural = ProjectIRStructuralStage::new(
        scope.clone(),
        vec![node.clone()],
        occurrences.clone(),
        Vec::new(),
        Vec::new(),
        vec![ProjectIRRelationSubject::ProjectIRConcreteRelationSubject(
            ProjectIRConcreteRelationSubject::new(
                shape.relation.clone(),
                shape.evidence.clone(),
                node,
            ),
        )],
    );
    let outputs: Vec<_> = (occurrences.into_iter())
        .map(|occurrence| {
            ProjectIRCurrentOutput::ProjectIRRelationRowOutput(ProjectIRRelationRowOutput::new(
                occurrence,
                ProjectIRCurrentRowShape::ProjectIRRowShape(shape.clone()),
            ))
        })
        .collect();
    let stage = ProjectIRPropertyStage::new(
        structural,
        ProjectIREstimateBoundary::new(scope),
        outputs,
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    assert_eq!(stage.outputs.len(), 2);
    assert!(stage.outputs[0] != stage.outputs[1]);
    let shape_of = |output: &ProjectIRCurrentOutput| match output {
        ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output) => output.row_shape.clone(),
        _ => panic!("a relation row output"),
    };
    assert!(shape_of(&stage.outputs[0]) == shape_of(&stage.outputs[1]));

    assert_py_err!(
        py_panic(|| ProjectIRRowShape::new(
            shape.relation.clone(),
            shape.evidence.clone(),
            reversed(&shape.fields),
        )),
        ValueError,
        "exact source order"
    );
}

/// tests/test_ir_project_row_properties.py::test_provided_and_required_domains_remain_separate_and_consumer_owned
///
/// `not hasattr(stage, "satisfied_requirements")` and the two `invalid carrier` refusals (a
/// provided property passed as required, a requirement passed as provided): type-enforced
/// (`ProjectIRPropertyStage::required: Vec<Arc<ProjectIRRequiredRowShape>>`, `provided:
/// Vec<ProjectIRProvidedProperty>`, no such field).
#[test]
fn test_provided_and_required_domains_remain_separate_and_consumer_owned() {
    let case = property_case("rowprops_domains");
    let provided = Arc::new(ProjectIRProvidedOutputShape {
        output: ProjectIRCurrentOutput::ProjectIRRelationRowOutput(case.relation_output.clone()),
    });
    let required = ProjectIRRequiredRowShape::new(
        case.input_slot.clone(),
        case.shape(),
        case.required_authority.clone(),
    );
    let stage = ProjectIRPropertyStage::new(
        case.structural.clone(),
        case.estimate(),
        case.outputs.clone(),
        vec![ProjectIRProvidedProperty::ProjectIRProvidedOutputShape(
            provided,
        )],
        vec![required],
        Vec::new(),
    );
    assert!(Arc::ptr_eq(
        &stage.required[0].input_slot.consumer,
        &case.input_slot.consumer
    ));
    assert_eq!(
        stage.required[0].authority.reference.owner,
        case.input_slot.consumer.anchor.identity
    );
}

/// tests/test_ir_project_row_properties.py::test_relation_ordering_and_local_grain_reuse_only_exact_current_evidence
///
/// `not hasattr(grain, "descriptor" | "compare" | "fanout")` and `evidence=(window,)` (`relation
/// semantic evidence`): type-enforced (`ProjectIRProvidedLocalGrainEvidence` has no such field;
/// `evidence: Arc<ProjectModuleRelationSemanticFacts>`).
#[test]
fn test_relation_ordering_and_local_grain_reuse_only_exact_current_evidence() {
    let case = property_case("rowprops_ordering");
    let role_facts = |role| -> Vec<Occurrence> {
        (case.grouped_fact.clause_dependencies.iter())
            .filter(|item| item.role == role)
            .map(|item| item.source_occurrence.clone())
            .collect()
    };
    let ordering_evidence = role_facts(ProjectModuleFactOccurrenceRole::GroupedOrder);
    let grain_evidence = role_facts(ProjectModuleFactOccurrenceRole::GroupKey);
    let ordering = ProjectIRProvidedRelationOrdering::new(
        case.ast(),
        case.relation_output.clone(),
        case.grouped_fact.clone(),
    );
    let grain = ProjectIRProvidedLocalGrainEvidence::new(
        case.relation_output.clone(),
        case.grouped_fact.clone(),
    );
    let provided = vec![
        ProjectIRProvidedProperty::ProjectIRProvidedRelationOrdering(ordering.clone()),
        ProjectIRProvidedProperty::ProjectIRProvidedLocalGrainEvidence(grain.clone()),
    ];
    let stage = case
        .stage(case.outputs.clone(), provided.clone())
        .expect("a stage");
    assert_eq!(
        (ordering.items.iter())
            .map(|item| case.ast().get(*item).direction.as_deref())
            .collect::<Vec<_>>(),
        [Some("desc"), Some("asc")]
    );
    assert_eq!(
        ordering_evidence,
        (ordering.items.iter())
            .map(|item| Occurrence::OrderItem(*item))
            .collect::<Vec<_>>()
    );
    assert_eq!(grain.occurrences.len(), 1);
    assert_eq!(
        grain_evidence,
        (grain.occurrences.iter())
            .map(|item| Occurrence::GroupByItem(*item))
            .collect::<Vec<_>>()
    );
    assert!(stage.provided == provided);
    assert_py_err!(
        py_panic(|| ProjectIRProvidedRelationOrdering::new(
            case.ast(),
            case.relation_output.clone(),
            copy_of(&case.grouped_fact),
        )),
        ValueError,
        "exact semantic authority"
    );

    let ranked = relation_fact(&case.semantic, "ranked");
    let window = &ranked.window_outputs[0];
    let window_project_fact = window.project_fact.as_ref().expect("a window fact");
    let WindowAnalysis::WindowExpressionAnalysis(analysis) = &window_project_fact.analysis else {
        panic!("a window expression analysis")
    };
    let order_fact = &analysis.order_binding_fact; // `is not None`: a required field
    assert!(!order_fact.bindings.is_empty());
}

/// tests/test_ir_project_row_properties.py::test_exact_cardinality_is_not_an_estimate_and_empty_estimates_are_legal
///
/// `provided=(estimates,)` (`invalid carrier`): type-enforced (`ProjectIRProvidedProperty` has no
/// estimate-boundary variant). `statistics=(object(),)` runs the boundary's `__post_init__`.
#[test]
fn test_exact_cardinality_is_not_an_estimate_and_empty_estimates_are_legal() {
    let case = property_case("rowprops_cardinality");
    let cardinality = ProjectIRProvidedCardinalityUpperBound::new(
        case.ast(),
        case.relation_output.clone(),
        case.grouped_fact.clone(),
    );
    let estimates = case.estimate();
    let stage = ProjectIRPropertyStage::new(
        case.structural.clone(),
        estimates.clone(),
        case.outputs.clone(),
        vec![
            ProjectIRProvidedProperty::ProjectIRProvidedCardinalityUpperBound(cardinality.clone()),
        ],
        Vec::new(),
        Vec::new(),
    );
    assert_eq!(cardinality.upper_bound, 5);
    assert!(estimates.statistics.is_empty());
    assert!(Arc::ptr_eq(&stage.estimates, &estimates));
    assert_py_err!(
        replace!(&*estimates; statistics = vec![Never]),
        ValueError,
        "no legitimate estimate producer"
    );
}

/// tests/test_ir_project_row_properties.py::test_effect_unknown_never_becomes_purity_and_does_not_change_identity
#[test]
fn test_effect_unknown_never_becomes_purity_and_does_not_change_identity() {
    let case = property_case("rowprops_effect");
    let output = ProjectIRCurrentOutput::ProjectIRRelationRowOutput(case.relation_output.clone());
    let effect = ProjectIREffectEvidence::new(
        output.clone(),
        ProjectIRDeterminismEvidence::Unknown,
        ProjectIRErrorBehaviorEvidence::Unknown,
        ProjectIRSideEffectEvidence::Unknown,
        ProjectIREvaluationCountEvidence::Unknown,
    );
    let stage = ProjectIRPropertyStage::new(
        case.structural.clone(),
        case.estimate(),
        case.outputs.clone(),
        Vec::new(),
        Vec::new(),
        vec![effect.clone()],
    );
    assert!(Arc::ptr_eq(
        &stage.effects[0].output.occurrence().r#ref,
        &case.relation_output.occurrence.r#ref
    ));
    assert_ne!(
        effect.determinism,
        ProjectIRDeterminismEvidence::Deterministic
    );
    assert_ne!(
        effect.error_behavior,
        ProjectIRErrorBehaviorEvidence::CannotError
    );
    assert_ne!(
        effect.side_effects,
        ProjectIRSideEffectEvidence::SideEffectFree
    );
    assert_ne!(
        effect.evaluation_count,
        ProjectIREvaluationCountEvidence::Insensitive
    );
    assert_py_err!(
        py_panic(|| ProjectIREffectEvidence::new(
            output,
            ProjectIRDeterminismEvidence::Deterministic,
            ProjectIRErrorBehaviorEvidence::Unknown,
            ProjectIRSideEffectEvidence::Unknown,
            ProjectIREvaluationCountEvidence::Unknown,
        )),
        ValueError,
        "only unknown effect evidence"
    );
}

/// tests/test_ir_project_row_properties.py::test_property_stage_fails_closed_on_scope_missing_duplicate_and_reorder
///
/// `outputs=list(...)` (`exact tuple`): type-enforced (`outputs: Vec<ProjectIRCurrentOutput>`, the
/// one sequence type).
#[test]
fn test_property_stage_fails_closed_on_scope_missing_duplicate_and_reorder() {
    let case = property_case("rowprops_stage");
    assert_py_err!(
        py_panic(|| ProjectIRPropertyStage::new(
            case.structural.clone(),
            ProjectIREstimateBoundary::new(ProjectIRSnapshotScope::new()),
            case.outputs.clone(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )),
        ValueError,
        "one snapshot scope"
    );
    let shape_property = ProjectIRProvidedProperty::ProjectIRProvidedOutputShape(Arc::new(
        ProjectIRProvidedOutputShape {
            output: ProjectIRCurrentOutput::ProjectIRRelationRowOutput(
                case.relation_output.clone(),
            ),
        },
    ));
    assert_py_err!(
        case.stage(
            case.outputs.clone(),
            vec![shape_property.clone(), shape_property]
        ),
        ValueError,
        "unique authority"
    );
    assert_py_err!(
        case.stage(reversed(&case.outputs), Vec::new()),
        ValueError,
        "structural output coordinates"
    );
    let detached_shape =
        replace!(&*case.shape(); evidence = copy_of(&case.grouped_fact)).expect("an equal copy");
    let detached_output = replace!(&*case.relation_output;
        row_shape = ProjectIRCurrentRowShape::ProjectIRRowShape(Arc::new(detached_shape)))
    .expect("an equal copy");
    let outputs = std::iter::once(ProjectIRCurrentOutput::ProjectIRRelationRowOutput(
        Arc::new(detached_output),
    ))
    .chain(case.scalar_outputs.iter().cloned())
    .collect();
    assert_py_err!(
        case.stage(outputs, Vec::new()),
        ValueError,
        "concrete subject authority"
    );
    let detached = replace!(&*case.relation_output;).expect("an equal copy");
    assert_py_err!(
        case.stage(
            case.outputs.clone(),
            vec![ProjectIRProvidedProperty::ProjectIRProvidedOutputShape(
                Arc::new(ProjectIRProvidedOutputShape {
                    output: ProjectIRCurrentOutput::ProjectIRRelationRowOutput(Arc::new(detached)),
                })
            )]
        ),
        ValueError,
        "retained output occurrences"
    );
    let result_shape = row_shape(&case.semantic, &relation_fact(&case.semantic, "result"));
    assert_py_err!(
        py_panic(|| ProjectIRRowShape::new(
            case.shape().relation.clone(),
            case.grouped_fact.clone(),
            result_shape.fields.clone(),
        )),
        ValueError,
        "belong to their relation"
    );
}

/// tests/test_ir_project_row_properties.py::test_property_composition_preserves_topology_and_is_hash_cwd_deterministic
///
/// `FrozenInstanceError` on `stage.outputs = ()`: type-enforced (`Arc<ProjectIRPropertyStage>`, no
/// interior mutability). The subprocess half (one `repr` under two hash seeds and two working
/// directories, with no temporary path and no `0x` address) is Rust's: no hash seed, no working
/// directory read and no address in the carrier, so two independent builds of the empty stage are
/// equal.
#[test]
fn test_property_composition_preserves_topology_and_is_hash_cwd_deterministic() {
    let case = property_case("rowprops_topology");
    let stage = case
        .stage(case.outputs.clone(), Vec::new())
        .expect("a stage");
    assert!(Arc::ptr_eq(&stage.structural, &case.structural));
    assert!(stage.structural.nodes == case.structural.nodes);
    assert!(stage.structural.outputs == case.structural.outputs);
    assert!(stage.structural.input_slots == case.structural.input_slots);
    assert!(stage.structural.uses == case.structural.uses);
    assert!(stage.structural.subjects == case.structural.subjects);

    let empty = || {
        let scope = ProjectIRSnapshotScope::new();
        let structural = ProjectIRStructuralStage::new(
            scope.clone(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        ProjectIRPropertyStage::new(
            structural,
            ProjectIREstimateBoundary::new(scope),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
    };
    let (first, second) = (empty(), empty());
    assert!(first.outputs == second.outputs && first.provided == second.provided);
    assert!(first.structural.nodes == second.structural.nodes);
}
