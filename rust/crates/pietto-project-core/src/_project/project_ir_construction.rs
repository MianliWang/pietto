//! Mirror of `pietto._project.project_ir_construction` (`src/pietto/_project/project_ir_construction.py`, 743 lines; Pietto 191f0eed).
//!
//! As in `project_ir`: exact-type checks hold by construction; value invariants panic with the
//! Python message.
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, Definition};

use crate::_project::model::{ProjectRelationRowSchemaStatus, ProjectSymbolKind};
use crate::_project::module_attribution::ProjectModuleAttributionFactSet;
use crate::_project::module_semantic_fact_preservation::{
    ProjectModuleRelationSemanticFacts, ProjectModuleWindowOutputFact,
};
use crate::_project::project_ir::{
    _declaration_identity, _semantic_facts_have_ambiguity, ProjectIRConcreteRelationSubject,
    ProjectIRFieldAnchor, ProjectIRInputSlotOccurrence, ProjectIRInputSlotRef,
    ProjectIRNonConcreteRelationSubject, ProjectIROperatorFlowUseOccurrence, ProjectIROutputAnchor,
    ProjectIROutputValueOccurrence, ProjectIROutputValueRef, ProjectIRPlanNodeOccurrence,
    ProjectIRPlanNodeRef, ProjectIRRelationAnchor, ProjectIRRelationConstructionEvidence,
    ProjectIRRelationConstructionState, ProjectIRRelationSubject, ProjectIRSnapshotScope,
    ProjectIRStageFieldAnchor, ProjectIRStructuralStage, ProjectIRStructuralUseOccurrence,
    ProjectIRUseRef, py_eq,
};
use crate::_project::project_ir_operators::{
    _expected_operator_kinds, ProjectIREstablishedPropertyTransfer, ProjectIRLogicalOperatorKind,
    ProjectIRLogicalOperatorOccurrence, ProjectIRLogicalOperatorStage,
    ProjectIRPreservedPropertyTransfer, ProjectIRPropertyTransfer,
    project_ir_established_property_slots, project_ir_preserved_property_slots,
};
use crate::_project::project_ir_properties::{
    ProjectIRCurrentOutput, ProjectIRCurrentRowShape, ProjectIRDeterminismEvidence,
    ProjectIREffectEvidence, ProjectIRErrorBehaviorEvidence, ProjectIREstimateBoundary,
    ProjectIREvaluationCountEvidence, ProjectIRPropertyStage, ProjectIRProvidedBagMultiplicity,
    ProjectIRProvidedCardinalityUpperBound, ProjectIRProvidedClosedBindings,
    ProjectIRProvidedEvaluationPolicy, ProjectIRProvidedLocalGrainEvidence,
    ProjectIRProvidedOutputShape, ProjectIRProvidedProperty, ProjectIRProvidedPropertySlot,
    ProjectIRProvidedRelationOrdering, ProjectIRRelationRowOutput, ProjectIRRowField,
    ProjectIRRowShape, ProjectIRScalarFieldOutput, ProjectIRSideEffectEvidence,
    ProjectIRStageRowCheckpoint, ProjectIRStageRowCheckpointKind, ProjectIRStageRowField,
    ProjectIRStageRowShape, ProjectIRStageScalarFieldOutput,
};
use crate::py::{
    DefinitionOrValuesRelationDefEtcab6652,
    ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput,
};

/// py: `_project/project_ir_construction.py:85`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRAllocationState {
    pub scope: Arc<ProjectIRSnapshotScope>,
    pub next_plan_node_position: i64,
    pub next_output_value_position: i64,
    pub next_input_slot_position: i64,
    pub next_use_position: i64,
}
impl ProjectIRAllocationState {
    pub fn new(
        scope: Arc<ProjectIRSnapshotScope>,
        next_plan_node_position: i64,
        next_output_value_position: i64,
        next_input_slot_position: i64,
        next_use_position: i64,
    ) -> Arc<Self> {
        let value = Self {
            scope,
            next_plan_node_position,
            next_output_value_position,
            next_input_slot_position,
            next_use_position,
        };
        value.__post_init__();
        Arc::new(value)
    }
    /// py: line 95
    pub fn __post_init__(&self) {
        if [
            self.next_plan_node_position,
            self.next_output_value_position,
            self.next_input_slot_position,
            self.next_use_position,
        ]
        .iter()
        .any(|value| *value < 0)
        {
            panic!("TypeError: Project IR allocation coordinates must be non-negative integers.");
        }
    }
}

/// py: `_project/project_ir_construction.py:110`; `attribution` is `compare=False`.
#[derive(Clone)]
pub struct ProjectIRConcreteSingleRelationFragment {
    pub subject: Arc<ProjectIRConcreteRelationSubject>,
    pub attribution: Arc<ProjectModuleAttributionFactSet>,
    pub starting_allocation: Arc<ProjectIRAllocationState>,
    pub ending_allocation: Arc<ProjectIRAllocationState>,
    pub structural_stage: Arc<ProjectIRStructuralStage>,
    pub property_stage: Arc<ProjectIRPropertyStage>,
    pub logical_stage: Arc<ProjectIRLogicalOperatorStage>,
    pub root: Arc<ProjectIRPlanNodeOccurrence>,
    pub root_relation_output: Arc<ProjectIRRelationRowOutput>,
    pub final_scalar_outputs: Vec<Arc<ProjectIRScalarFieldOutput>>,
}
py_eq!(ProjectIRConcreteSingleRelationFragment; subject, starting_allocation, ending_allocation,
    structural_stage, property_stage, logical_stage, root, root_relation_output,
    final_scalar_outputs);
impl ProjectIRConcreteSingleRelationFragment {
    /// py: line 130
    pub fn __post_init__(&self, ast: &Ast) {
        _reject_concrete_authored_join(ast, &self.subject.evidence);
        if !(Arc::ptr_eq(
            &self.starting_allocation.scope,
            &self.ending_allocation.scope,
        ) && Arc::ptr_eq(&self.ending_allocation.scope, &self.structural_stage.scope))
        {
            panic!("ValueError: Concrete fragment requires one exact allocation scope.");
        }
        if !Arc::ptr_eq(&self.property_stage.structural, &self.structural_stage)
            || !Arc::ptr_eq(&self.logical_stage.property_stage, &self.property_stage)
        {
            panic!("ValueError: Concrete fragment stages must retain exact composition.");
        }
        let root_output = Arc::as_ptr(&self.root_relation_output).cast::<()>();
        if !Arc::ptr_eq(&self.root, &self.subject.root)
            || !Arc::ptr_eq(&self.root_relation_output.occurrence.producer, &self.root)
            || !self
                .property_stage
                .outputs
                .iter()
                .any(|output| output.addr() == root_output)
        {
            panic!("ValueError: Concrete fragment must expose its exact root output.");
        }
        if self.final_scalar_outputs.iter().any(|output| {
            let addr = Arc::as_ptr(output).cast::<()>();
            !self
                .property_stage
                .outputs
                .iter()
                .any(|retained| retained.addr() == addr)
        }) {
            panic!("TypeError: Concrete fragment requires exact final scalar outputs.");
        }
    }
    pub fn semantic_facts(&self) -> Arc<ProjectModuleRelationSemanticFacts> {
        self.subject.evidence.clone()
    }
    pub fn snapshot_scope(&self) -> Arc<ProjectIRSnapshotScope> {
        self.structural_stage.scope.clone()
    }
}

/// py: `_project/project_ir_construction.py:182`; `attribution` is `compare=False`.
#[derive(Clone)]
pub struct ProjectIRNonConcreteSingleRelationFragment {
    pub subject: Arc<ProjectIRNonConcreteRelationSubject>,
    pub attribution: Arc<ProjectModuleAttributionFactSet>,
    pub starting_allocation: Arc<ProjectIRAllocationState>,
    pub ending_allocation: Arc<ProjectIRAllocationState>,
    pub structural_stage: Arc<ProjectIRStructuralStage>,
    pub property_stage: Arc<ProjectIRPropertyStage>,
    pub logical_stage: Arc<ProjectIRLogicalOperatorStage>,
    pub root: (),
    pub root_relation_output: (),
    pub final_scalar_outputs: Vec<Arc<ProjectIRScalarFieldOutput>>,
}
py_eq!(ProjectIRNonConcreteSingleRelationFragment; subject, starting_allocation,
    ending_allocation, structural_stage, property_stage, logical_stage, final_scalar_outputs);
impl ProjectIRNonConcreteSingleRelationFragment {
    /// py: line 204
    pub fn __post_init__(&self) {
        if !Arc::ptr_eq(&self.ending_allocation, &self.starting_allocation) {
            panic!("ValueError: Non-concrete fragment must consume zero allocation.");
        }
        let structural = &self.structural_stage;
        if !Arc::ptr_eq(&structural.scope, &self.starting_allocation.scope)
            || !Arc::ptr_eq(&self.property_stage.structural, structural)
            || !Arc::ptr_eq(&self.logical_stage.property_stage, &self.property_stage)
            || !structural.nodes.is_empty()
            || !structural.outputs.is_empty()
            || !structural.input_slots.is_empty()
            || !structural.uses.is_empty()
            || !self.logical_stage.operators.is_empty()
            || !self.property_stage.provided.is_empty()
            || !self.property_stage.required.is_empty()
            || !self.property_stage.effects.is_empty()
        {
            panic!("ValueError: Non-concrete fragment must retain an empty IR terminal.");
        }
    }
    pub fn semantic_facts(&self) -> Arc<ProjectModuleRelationSemanticFacts> {
        match &self.subject.evidence {
            ProjectIRRelationConstructionEvidence::ProjectModuleRelationSemanticFacts(evidence) => {
                evidence.clone()
            }
            ProjectIRRelationConstructionEvidence::ProjectModuleRelationResolutionIssue(_) => {
                panic!("TypeError: Builder terminal requires semantic-fact evidence.")
            }
        }
    }
    pub fn snapshot_scope(&self) -> Arc<ProjectIRSnapshotScope> {
        self.structural_stage.scope.clone()
    }
}

/// py: `_project/project_ir_construction.py:239`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRSingleRelationFragment {
    ProjectIRConcreteSingleRelationFragment(Arc<ProjectIRConcreteSingleRelationFragment>),
    ProjectIRNonConcreteSingleRelationFragment(Arc<ProjectIRNonConcreteSingleRelationFragment>),
}

impl ProjectIRSingleRelationFragment {
    pub fn semantic_facts(&self) -> Arc<ProjectModuleRelationSemanticFacts> {
        match self {
            Self::ProjectIRConcreteSingleRelationFragment(fragment) => fragment.semantic_facts(),
            Self::ProjectIRNonConcreteSingleRelationFragment(fragment) => fragment.semantic_facts(),
        }
    }
    pub fn structural_stage(&self) -> Arc<ProjectIRStructuralStage> {
        match self {
            Self::ProjectIRConcreteSingleRelationFragment(fragment) => {
                fragment.structural_stage.clone()
            }
            Self::ProjectIRNonConcreteSingleRelationFragment(fragment) => {
                fragment.structural_stage.clone()
            }
        }
    }
    pub fn ending_allocation(&self) -> Arc<ProjectIRAllocationState> {
        match self {
            Self::ProjectIRConcreteSingleRelationFragment(fragment) => {
                fragment.ending_allocation.clone()
            }
            Self::ProjectIRNonConcreteSingleRelationFragment(fragment) => {
                fragment.ending_allocation.clone()
            }
        }
    }
    /// `fragment.subject.anchor`
    pub fn subject_anchor(&self) -> Arc<ProjectIRRelationAnchor> {
        match self {
            Self::ProjectIRConcreteSingleRelationFragment(fragment) => {
                fragment.subject.anchor.clone()
            }
            Self::ProjectIRNonConcreteSingleRelationFragment(fragment) => {
                fragment.subject.anchor.clone()
            }
        }
    }
}

/// py: `_project/project_ir_construction.py:244`
pub fn _reject_concrete_authored_join(ast: &Ast, semantic: &ProjectModuleRelationSemanticFacts) {
    let joins = match &semantic.owner.definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SetRelationDef(_)) => {
            panic!("ValueError: Set syntax cannot construct a concrete relation fragment.")
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
            !ast.get(*id).join_clauses.is_empty()
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
            !ast.get(*id).join_clauses.is_empty()
        }
        _ => false,
    };
    if joins {
        panic!("ValueError: Authored JOIN cannot construct a concrete relation fragment.");
    }
}

/// py: `_project/project_ir_construction.py:257`
pub fn _require_exact_attribution_root(
    semantic: &Arc<ProjectModuleRelationSemanticFacts>,
    attribution: &ProjectModuleAttributionFactSet,
) {
    let matches = attribution
        ._authority
        .semantic_facts
        .find_owner(&semantic.owner);
    if matches.len() != 1 || !Arc::ptr_eq(&matches[0], semantic) {
        panic!("ValueError: Project IR builder requires one exact semantic root.");
    }
}

/// py: `_project/project_ir_construction.py:265`
pub fn _relation_anchor(
    semantic: &ProjectModuleRelationSemanticFacts,
) -> Arc<ProjectIRRelationAnchor> {
    ProjectIRRelationAnchor::new(_declaration_identity(&semantic.owner))
}

/// py: `_project/project_ir_construction.py:271`
pub fn _final_row_shape(
    semantic: &Arc<ProjectModuleRelationSemanticFacts>,
    attribution: &ProjectModuleAttributionFactSet,
    relation: &Arc<ProjectIRRelationAnchor>,
) -> Arc<ProjectIRRowShape> {
    let semantic_fields: Vec<_> = match &semantic.state.schema {
        Some(schema) if semantic.state.status == ProjectRelationRowSchemaStatus::Concrete => {
            schema.fields.values().cloned().collect()
        }
        _ => panic!("ValueError: Final Project IR row shape requires concrete semantics."),
    };
    let identities: Vec<_> =
        if semantic.owner.identity.declaration_kind == ProjectSymbolKind::Source {
            attribution
                .source_field_origins
                .iter()
                .filter(|origin| origin.source_field.owner == relation.identity)
                .map(|origin| origin.source_field.clone())
                .collect()
        } else {
            let outputs = attribution.find_relation_output_fields(&relation.identity);
            if outputs
                .iter()
                .any(|output| !Arc::ptr_eq(&output.relation, semantic))
            {
                panic!("ValueError: Final output attribution must reuse semantic authority.");
            }
            outputs
                .iter()
                .map(|output| output.identity.clone())
                .collect()
        };
    if identities.len() != semantic_fields.len() {
        panic!("ValueError: Final row identity authority must be complete.");
    }
    ProjectIRRowShape::new(
        relation.clone(),
        semantic.clone(),
        identities
            .into_iter()
            .zip(semantic_fields)
            .map(|(identity, semantic_field)| {
                ProjectIRRowField::new(ProjectIRFieldAnchor::new(identity), semantic_field)
            })
            .collect(),
    )
}

/// py: `_project/project_ir_construction.py:315`
pub fn _stage_row_shape(
    semantic: &Arc<ProjectModuleRelationSemanticFacts>,
    relation: &Arc<ProjectIRRelationAnchor>,
    kind: ProjectIRStageRowCheckpointKind,
) -> Arc<ProjectIRStageRowShape> {
    let checkpoint = ProjectIRStageRowCheckpoint::new(relation.clone(), semantic.clone(), kind);
    let schema = match &checkpoint.state.schema {
        Some(schema) if checkpoint.state.status == ProjectRelationRowSchemaStatus::Concrete => {
            schema.clone()
        }
        _ => panic!("ValueError: Canonical operator requires a concrete row checkpoint."),
    };
    let fields = schema
        .fields
        .values()
        .enumerate()
        .map(|(position, semantic_field)| {
            ProjectIRStageRowField::new(checkpoint.clone(), position as i64, semantic_field.clone())
        })
        .collect();
    ProjectIRStageRowShape::new(checkpoint, fields)
}

/// py: `_project/project_ir_construction.py:342`
pub fn _row_shape_for_operator(
    semantic: &Arc<ProjectModuleRelationSemanticFacts>,
    kind: ProjectIRLogicalOperatorKind,
    final_shape: &Arc<ProjectIRRowShape>,
    stage_shapes: &mut IndexMap<ProjectIRStageRowCheckpointKind, Arc<ProjectIRStageRowShape>>,
) -> ProjectIRCurrentRowShape {
    use ProjectIRLogicalOperatorKind as K;
    use ProjectIRStageRowCheckpointKind as C;
    let final_ = || ProjectIRCurrentRowShape::ProjectIRRowShape(final_shape.clone());
    if semantic.owner.identity.declaration_kind == ProjectSymbolKind::Source {
        return final_();
    }
    let checkpoint_kind = match kind {
        K::RelationInput | K::RowFilter => C::Input,
        K::GroupAggregate | K::ResultFilter => C::BaseResult,
        K::WindowEvaluation => C::Final,
        K::FinalProjection | K::RelationOrdering | K::Limit => return final_(),
    };
    let shape = stage_shapes
        .entry(checkpoint_kind)
        .or_insert_with(|| _stage_row_shape(semantic, &final_shape.relation, checkpoint_kind));
    ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape.clone())
}

/// py: `_project/project_ir_construction.py:375`
pub fn _unknown_effect(output: &ProjectIRCurrentOutput) -> Arc<ProjectIREffectEvidence> {
    ProjectIREffectEvidence::new(
        output.clone(),
        ProjectIRDeterminismEvidence::Unknown,
        ProjectIRErrorBehaviorEvidence::Unknown,
        ProjectIRSideEffectEvidence::Unknown,
        ProjectIREvaluationCountEvidence::Unknown,
    )
}

type SlotProperties = IndexMap<ProjectIRProvidedPropertySlot, ProjectIRProvidedProperty>;

/// py: `_project/project_ir_construction.py:385`
pub fn _row_properties(
    ast: &Ast,
    kind: ProjectIRLogicalOperatorKind,
    output: &Arc<ProjectIRRelationRowOutput>,
    semantic: &Arc<ProjectModuleRelationSemanticFacts>,
    previous: &SlotProperties,
) -> SlotProperties {
    use ProjectIRProvidedProperty as P;
    use ProjectIRProvidedPropertySlot as S;
    let mut properties = SlotProperties::new();
    properties.insert(
        S::OutputShape,
        P::ProjectIRProvidedOutputShape(Arc::new(ProjectIRProvidedOutputShape {
            output: ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output.clone()),
        })),
    );
    properties.insert(
        S::Multiplicity,
        P::ProjectIRProvidedBagMultiplicity(Arc::new(ProjectIRProvidedBagMultiplicity {
            output: output.clone(),
        })),
    );
    properties.insert(
        S::FreeBindings,
        P::ProjectIRProvidedClosedBindings(Arc::new(ProjectIRProvidedClosedBindings {
            output: output.clone(),
        })),
    );
    let preserved = project_ir_preserved_property_slots(kind);
    let carried = |slot: S| preserved.contains(&slot) && previous.contains_key(&slot);
    if (kind == ProjectIRLogicalOperatorKind::GroupAggregate
        && !semantic.group_key_occurrences.is_empty())
        || carried(S::LocalGrainEvidence)
    {
        properties.insert(
            S::LocalGrainEvidence,
            P::ProjectIRProvidedLocalGrainEvidence(ProjectIRProvidedLocalGrainEvidence::new(
                output.clone(),
                semantic.clone(),
            )),
        );
    }
    if kind == ProjectIRLogicalOperatorKind::RelationOrdering || carried(S::RelationResultOrdering)
    {
        properties.insert(
            S::RelationResultOrdering,
            P::ProjectIRProvidedRelationOrdering(ProjectIRProvidedRelationOrdering::new(
                ast,
                output.clone(),
                semantic.clone(),
            )),
        );
    }
    if kind == ProjectIRLogicalOperatorKind::Limit || carried(S::CardinalityBounds) {
        properties.insert(
            S::CardinalityBounds,
            P::ProjectIRProvidedCardinalityUpperBound(ProjectIRProvidedCardinalityUpperBound::new(
                ast,
                output.clone(),
                semantic.clone(),
            )),
        );
    }
    properties
}

/// py: `_project/project_ir_construction.py:436`
pub fn _property_transfer(
    operator: &Arc<ProjectIRLogicalOperatorOccurrence>,
    output_property: &ProjectIRProvidedProperty,
    previous: &SlotProperties,
) -> ProjectIRPropertyTransfer {
    let slot = output_property.property_slot();
    if project_ir_established_property_slots(operator.kind).contains(&slot) {
        return ProjectIRPropertyTransfer::ProjectIREstablishedPropertyTransfer(
            ProjectIREstablishedPropertyTransfer::new(operator.clone(), output_property.clone()),
        );
    }
    if project_ir_preserved_property_slots(operator.kind).contains(&slot) {
        let Some(input_property) = previous.get(&slot) else {
            panic!("ValueError: Preserved property requires exact predecessor authority.");
        };
        return ProjectIRPropertyTransfer::ProjectIRPreservedPropertyTransfer(
            ProjectIRPreservedPropertyTransfer::new(
                operator.clone(),
                input_property.clone(),
                output_property.clone(),
            ),
        );
    }
    panic!("ValueError: Canonical builder cannot prove the supplied property.");
}

/// py: `_project/project_ir_construction.py:459`
pub fn _construction_state(
    semantic: &ProjectModuleRelationSemanticFacts,
) -> ProjectIRRelationConstructionState {
    if _semantic_facts_have_ambiguity(semantic) {
        return ProjectIRRelationConstructionState::Ambiguous;
    }
    match semantic.state.status {
        ProjectRelationRowSchemaStatus::Unknown => ProjectIRRelationConstructionState::Unknown,
        ProjectRelationRowSchemaStatus::Deferred => ProjectIRRelationConstructionState::Deferred,
        ProjectRelationRowSchemaStatus::Blocked => ProjectIRRelationConstructionState::Blocked,
        ProjectRelationRowSchemaStatus::Concrete => panic!("KeyError: concrete construction state"),
    }
}

/// py: `_project/project_ir_construction.py:471`
pub fn _build_non_concrete_fragment(
    ast: &Ast,
    semantic: &Arc<ProjectModuleRelationSemanticFacts>,
    attribution: &Arc<ProjectModuleAttributionFactSet>,
    allocation: &Arc<ProjectIRAllocationState>,
) -> Arc<ProjectIRNonConcreteSingleRelationFragment> {
    let subject = ProjectIRNonConcreteRelationSubject::new(
        _relation_anchor(semantic),
        _construction_state(semantic),
        ProjectIRRelationConstructionEvidence::ProjectModuleRelationSemanticFacts(semantic.clone()),
    );
    let structural = ProjectIRStructuralStage::new(
        allocation.scope.clone(),
        vec![],
        vec![],
        vec![],
        vec![],
        vec![ProjectIRRelationSubject::ProjectIRNonConcreteRelationSubject(subject.clone())],
    );
    let property_stage = ProjectIRPropertyStage::new(
        structural.clone(),
        ProjectIREstimateBoundary::new(allocation.scope.clone()),
        vec![],
        vec![],
        vec![],
        vec![],
    );
    let logical =
        ProjectIRLogicalOperatorStage::new(ast, property_stage.clone(), vec![], vec![], vec![]);
    let value = ProjectIRNonConcreteSingleRelationFragment {
        subject,
        attribution: attribution.clone(),
        starting_allocation: allocation.clone(),
        ending_allocation: allocation.clone(),
        structural_stage: structural,
        property_stage,
        logical_stage: logical,
        root: (),
        root_relation_output: (),
        final_scalar_outputs: vec![],
    };
    value.__post_init__();
    Arc::new(value)
}

/// py: `_project/project_ir_construction.py:500`
pub fn build_project_ir_single_relation_fragment(
    ast: &Ast,
    semantic: &Arc<ProjectModuleRelationSemanticFacts>,
    attribution: &Arc<ProjectModuleAttributionFactSet>,
    allocation: &Arc<ProjectIRAllocationState>,
) -> ProjectIRSingleRelationFragment {
    _require_exact_attribution_root(semantic, attribution);
    if semantic.state.status != ProjectRelationRowSchemaStatus::Concrete {
        return ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(
            _build_non_concrete_fragment(ast, semantic, attribution, allocation),
        );
    }
    _reject_concrete_authored_join(ast, semantic);
    let scope = &allocation.scope;

    let relation = _relation_anchor(semantic);
    let final_shape = _final_row_shape(semantic, attribution, &relation);
    let kinds = _expected_operator_kinds(ast, semantic);
    let nodes: Vec<Arc<ProjectIRPlanNodeOccurrence>> = (0..kinds.len())
        .map(|position| {
            ProjectIRPlanNodeOccurrence::new(
                ProjectIRPlanNodeRef::new(
                    scope,
                    allocation.next_plan_node_position + position as i64,
                ),
                relation.clone(),
            )
        })
        .collect();
    let operators: Vec<Arc<ProjectIRLogicalOperatorOccurrence>> = nodes
        .iter()
        .zip(&kinds)
        .map(|(node, kind)| {
            ProjectIRLogicalOperatorOccurrence::new(ast, node.clone(), *kind, semantic.clone())
        })
        .collect();

    let mut next_output = allocation.next_output_value_position;
    let mut occurrences: Vec<Arc<ProjectIROutputValueOccurrence>> = Vec::new();
    let mut output_models: Vec<ProjectIRCurrentOutput> = Vec::new();
    let mut outputs_by_operator: Vec<Vec<ProjectIRCurrentOutput>> = Vec::new();
    let mut row_outputs: Vec<Arc<ProjectIRRelationRowOutput>> = Vec::new();
    let mut final_scalars: Vec<Arc<ProjectIRScalarFieldOutput>> = Vec::new();
    let mut window_facts_by_output: IndexMap<i64, Arc<ProjectModuleWindowOutputFact>> =
        IndexMap::new();
    let mut stage_shapes: IndexMap<ProjectIRStageRowCheckpointKind, Arc<ProjectIRStageRowShape>> =
        IndexMap::new();

    for operator in &operators {
        let row_shape =
            _row_shape_for_operator(semantic, operator.kind, &final_shape, &mut stage_shapes);
        let row_occurrence = ProjectIROutputValueOccurrence::new(
            ProjectIROutputValueRef::new(scope, next_output),
            operator.node.clone(),
            ProjectIROutputAnchor::ProjectIRRelationAnchor(relation.clone()),
        );
        next_output += 1;
        let row_output = ProjectIRRelationRowOutput::new(row_occurrence.clone(), row_shape.clone());
        let mut owned = vec![ProjectIRCurrentOutput::ProjectIRRelationRowOutput(
            row_output.clone(),
        )];
        occurrences.push(row_occurrence);
        output_models.push(owned[0].clone());
        row_outputs.push(row_output);

        if operator.kind == ProjectIRLogicalOperatorKind::WindowEvaluation {
            let ProjectIRCurrentRowShape::ProjectIRStageRowShape(row_shape) = &row_shape else {
                panic!("ValueError: Window operator requires its exact stage row shape.");
            };
            for window_fact in &semantic.window_outputs {
                let field_position = window_fact.selected_output_ordinal;
                let Some(stage_field) = row_shape.fields.get(field_position as usize) else {
                    panic!("ValueError: Window stage field authority must be complete.");
                };
                let scalar_occurrence = ProjectIROutputValueOccurrence::new(
                    ProjectIROutputValueRef::new(scope, next_output),
                    operator.node.clone(),
                    ProjectIROutputAnchor::ProjectIRStageFieldAnchor(
                        ProjectIRStageFieldAnchor::new(operator.node.clone(), field_position),
                    ),
                );
                next_output += 1;
                let scalar_output = ProjectIRCurrentOutput::ProjectIRStageScalarFieldOutput(
                    ProjectIRStageScalarFieldOutput::new(
                        scalar_occurrence.clone(),
                        row_shape.clone(),
                        stage_field.clone(),
                    ),
                );
                window_facts_by_output
                    .insert(scalar_occurrence.r#ref.position, window_fact.clone());
                occurrences.push(scalar_occurrence);
                output_models.push(scalar_output.clone());
                owned.push(scalar_output);
            }
        }

        if operator.kind == ProjectIRLogicalOperatorKind::FinalProjection {
            for final_field in &final_shape.fields {
                let scalar_occurrence = ProjectIROutputValueOccurrence::new(
                    ProjectIROutputValueRef::new(scope, next_output),
                    operator.node.clone(),
                    ProjectIROutputAnchor::ProjectIRFieldAnchor(final_field.anchor.clone()),
                );
                next_output += 1;
                let scalar_output = ProjectIRScalarFieldOutput::new(
                    scalar_occurrence.clone(),
                    final_shape.clone(),
                    final_field.clone(),
                );
                occurrences.push(scalar_occurrence);
                output_models.push(ProjectIRCurrentOutput::ProjectIRScalarFieldOutput(
                    scalar_output.clone(),
                ));
                owned.push(ProjectIRCurrentOutput::ProjectIRScalarFieldOutput(
                    scalar_output.clone(),
                ));
                final_scalars.push(scalar_output);
            }
        }
        outputs_by_operator.push(owned);
    }

    let slots: Vec<Arc<ProjectIRInputSlotOccurrence>> = nodes
        .iter()
        .skip(1)
        .enumerate()
        .map(|(position, node)| {
            ProjectIRInputSlotOccurrence::new(
                ProjectIRInputSlotRef::new(
                    scope,
                    allocation.next_input_slot_position + position as i64,
                ),
                node.clone(),
                0,
            )
        })
        .collect();
    let flow_uses: Vec<ProjectIRStructuralUseOccurrence> = row_outputs
        .iter()
        .zip(&slots)
        .enumerate()
        .map(|(position, (row_output, slot))| {
            ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(
                ProjectIROperatorFlowUseOccurrence::new(
                    ProjectIRUseRef::new(scope, allocation.next_use_position + position as i64),
                    row_output.occurrence.clone(),
                    slot.clone(),
                ),
            )
        })
        .collect();
    let root = nodes
        .last()
        .expect("a concrete relation has operators")
        .clone();
    let subject =
        ProjectIRConcreteRelationSubject::new(relation.clone(), semantic.clone(), root.clone());
    let slot_count = slots.len() as i64;
    let use_count = flow_uses.len() as i64;
    let node_count = nodes.len() as i64;
    let structural = ProjectIRStructuralStage::new(
        scope.clone(),
        nodes,
        occurrences,
        slots,
        flow_uses,
        vec![ProjectIRRelationSubject::ProjectIRConcreteRelationSubject(
            subject.clone(),
        )],
    );

    let mut provided: Vec<ProjectIRProvidedProperty> = Vec::new();
    let mut transfers: Vec<ProjectIRPropertyTransfer> = Vec::new();
    let mut effects: Vec<Arc<ProjectIREffectEvidence>> = Vec::new();
    let mut previous_row_properties = SlotProperties::new();
    for (operator, owned_outputs) in operators.iter().zip(&outputs_by_operator) {
        let ProjectIRCurrentOutput::ProjectIRRelationRowOutput(row_output) = &owned_outputs[0]
        else {
            panic!("AssertionError: operator row output lost first position");
        };
        let current_row_properties = _row_properties(
            ast,
            operator.kind,
            row_output,
            semantic,
            &previous_row_properties,
        );
        for slot in ProjectIRProvidedPropertySlot::ALL {
            let Some(property_) = current_row_properties.get(slot) else {
                continue;
            };
            provided.push(property_.clone());
            transfers.push(_property_transfer(
                operator,
                property_,
                &previous_row_properties,
            ));
        }
        effects.push(_unknown_effect(&owned_outputs[0]));

        for scalar_output in &owned_outputs[1..] {
            let shape_property = ProjectIRProvidedProperty::ProjectIRProvidedOutputShape(Arc::new(
                ProjectIRProvidedOutputShape {
                    output: scalar_output.clone(),
                },
            ));
            provided.push(shape_property.clone());
            transfers.push(_property_transfer(
                operator,
                &shape_property,
                &previous_row_properties,
            ));
            if let ProjectIRCurrentOutput::ProjectIRStageScalarFieldOutput(stage_output) =
                scalar_output
            {
                let Some(window_fact) =
                    window_facts_by_output.get(&stage_output.occurrence.r#ref.position)
                else {
                    panic!("ValueError: Stage scalar requires exact window authority.");
                };
                let policy = ProjectIRProvidedProperty::ProjectIRProvidedEvaluationPolicy(
                    ProjectIRProvidedEvaluationPolicy::new(
                        ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput::ProjectIRStageScalarFieldOutput(
                            stage_output.clone(),
                        ),
                        window_fact.clone(),
                    ),
                );
                provided.push(policy.clone());
                transfers.push(_property_transfer(
                    operator,
                    &policy,
                    &previous_row_properties,
                ));
            }
            effects.push(_unknown_effect(scalar_output));
        }
        previous_row_properties = current_row_properties;
    }

    let property_stage = ProjectIRPropertyStage::new(
        structural.clone(),
        ProjectIREstimateBoundary::new(scope.clone()),
        output_models,
        provided,
        vec![],
        effects,
    );
    let logical = ProjectIRLogicalOperatorStage::new(
        ast,
        property_stage.clone(),
        operators,
        transfers,
        vec![],
    );
    let ending_allocation = ProjectIRAllocationState::new(
        scope.clone(),
        allocation.next_plan_node_position + node_count,
        next_output,
        allocation.next_input_slot_position + slot_count,
        allocation.next_use_position + use_count,
    );
    let value = ProjectIRConcreteSingleRelationFragment {
        subject,
        attribution: attribution.clone(),
        starting_allocation: allocation.clone(),
        ending_allocation,
        structural_stage: structural,
        property_stage,
        logical_stage: logical,
        root,
        root_relation_output: row_outputs
            .last()
            .expect("one row output per operator")
            .clone(),
        final_scalar_outputs: final_scalars,
    };
    value.__post_init__(ast);
    ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(Arc::new(value))
}
