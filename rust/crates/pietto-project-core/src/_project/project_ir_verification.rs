//! Mirror of `pietto._project.project_ir_verification` (`src/pietto/_project/project_ir_verification.py`, 2607 lines; Pietto 191f0eed).
//!
//! An independent re-check: a failed check records an issue (never panics). Python's
//! exact-type checks hold by construction in Rust and are not repeated (`_fragment_type`,
//! `_PROVIDED_TYPES` and the `type(...)` arms are gone).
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

use pietto_ast::ast_nodes::{Ast, Definition, Expr, LiteralValue};

use crate::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadinessStatus;
use crate::_project::model::{
    ProjectDeclarationOccurrenceIdentity, ProjectRelationRowSchemaStatus, ProjectSymbolKind,
    project_declaration_occurrence_identity,
};
use crate::_project::module_semantic_fact_preservation::{
    ProjectModuleCandidateBucketStatus, ProjectModuleFactOccurrenceRole,
    ProjectModuleRelationSemanticFacts,
};
use crate::_project::project_ir::{
    ProjectIRInputSlotOccurrence, ProjectIRInputSlotRef, ProjectIROutputAnchor,
    ProjectIROutputValueOccurrence, ProjectIROutputValueRef, ProjectIRPlanNodeOccurrence,
    ProjectIRPlanNodeRef, ProjectIRRelationConstructionEvidence,
    ProjectIRRelationConstructionState, ProjectIRRelationSubject, ProjectIRStructuralStage,
    ProjectIRStructuralUseOccurrence, ProjectIRUseAnchor, ProjectIRUseRef, py_eq,
};
use crate::_project::project_ir_composition::{ProjectIRCrossRelationEdge, ProjectIRProjectPlan};
use crate::_project::project_ir_construction::{
    ProjectIRConcreteSingleRelationFragment, ProjectIRSingleRelationFragment,
};
use crate::_project::project_ir_evaluation_context::ProjectIREvaluationContextStage;
use crate::_project::project_ir_operators::{
    ProjectIRLogicalOperatorKind, ProjectIRLogicalOperatorOccurrence, ProjectIRPropertyTransfer,
    ProjectIRRowShapeCompatibilityStatus,
};
use crate::_project::project_ir_properties::{
    ProjectIRCurrentOutput, ProjectIRCurrentRowShape, ProjectIRDeterminismEvidence,
    ProjectIRErrorBehaviorEvidence, ProjectIREvaluationCountEvidence, ProjectIRProvidedOutputShape,
    ProjectIRProvidedProperty, ProjectIRProvidedPropertySlot, ProjectIRRelationRowOutput,
    ProjectIRSideEffectEvidence, ProjectIRStageRowCheckpointKind,
};
use crate::_project::window_semantics::WindowAnalysis;
use crate::py::{
    DefinitionOrValuesRelationDefEtcab6652, GroupByItemOrOrderItemOrNameExprOrCallExpr,
    ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput,
};
use pietto_semantic::semantic::relation_limits::MAX_RELATION_LIMIT;

/// py: `_project/project_ir_verification.py:110`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRVerificationStatus {
    Verified,
    Invalid,
}
impl ProjectIRVerificationStatus {
    pub const ALL: &'static [Self] = &[Self::Verified, Self::Invalid];
    pub fn value(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Invalid => "invalid",
        }
    }
}
impl PartialOrd for ProjectIRVerificationStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRVerificationStatus {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_ir_verification.py:117`; declaration order is the fixed pass order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRVerificationIssueKind {
    SnapshotScope,
    RefCoordinate,
    StructuralEndpoint,
    InputSlotAttachment,
    FragmentComposition,
    OperatorLegality,
    OperatorFlow,
    CrossRelationEndpoint,
    RowCompatibility,
    PropertyAttachment,
    PropertyTransfer,
    EffectAttachment,
    NonConcreteTerminal,
    EvaluationContext,
    ActualUseCycle,
    ProvenanceReachability,
}
impl ProjectIRVerificationIssueKind {
    pub const ALL: &'static [Self] = &[
        Self::SnapshotScope,
        Self::RefCoordinate,
        Self::StructuralEndpoint,
        Self::InputSlotAttachment,
        Self::FragmentComposition,
        Self::OperatorLegality,
        Self::OperatorFlow,
        Self::CrossRelationEndpoint,
        Self::RowCompatibility,
        Self::PropertyAttachment,
        Self::PropertyTransfer,
        Self::EffectAttachment,
        Self::NonConcreteTerminal,
        Self::EvaluationContext,
        Self::ActualUseCycle,
        Self::ProvenanceReachability,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::SnapshotScope => "snapshot_scope",
            Self::RefCoordinate => "ref_coordinate",
            Self::StructuralEndpoint => "structural_endpoint",
            Self::InputSlotAttachment => "input_slot_attachment",
            Self::FragmentComposition => "fragment_composition",
            Self::OperatorLegality => "operator_legality",
            Self::OperatorFlow => "operator_flow",
            Self::CrossRelationEndpoint => "cross_relation_endpoint",
            Self::RowCompatibility => "row_compatibility",
            Self::PropertyAttachment => "property_attachment",
            Self::PropertyTransfer => "property_transfer",
            Self::EffectAttachment => "effect_attachment",
            Self::NonConcreteTerminal => "non_concrete_terminal",
            Self::EvaluationContext => "evaluation_context",
            Self::ActualUseCycle => "actual_use_cycle",
            Self::ProvenanceReachability => "provenance_reachability",
        }
    }
    /// `tuple(ProjectIRVerificationIssueKind).index(self)`
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|item| *item == self)
            .unwrap_or_default()
    }
}
impl PartialOrd for ProjectIRVerificationIssueKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRVerificationIssueKind {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_ir_verification.py:139`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRVerificationCoordinate {
    ProjectIRPlanNodeRef(Arc<ProjectIRPlanNodeRef>),
    ProjectIROutputValueRef(Arc<ProjectIROutputValueRef>),
    ProjectIRUseRef(Arc<ProjectIRUseRef>),
    ProjectIRInputSlotRef(Arc<ProjectIRInputSlotRef>),
}

/// py: `_project/project_ir_verification.py:147`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRVerificationIssue {
    pub kind: ProjectIRVerificationIssueKind,
    pub coordinate: Option<ProjectIRVerificationCoordinate>,
}

/// py: `_project/project_ir_verification.py:166`; `stage` is `compare=False`.
#[derive(Clone)]
pub struct ProjectIRVerificationResult {
    pub stage: Arc<ProjectIREvaluationContextStage>,
    pub status: ProjectIRVerificationStatus,
    pub issues: Vec<Arc<ProjectIRVerificationIssue>>,
}
py_eq!(ProjectIRVerificationResult; status, issues);
impl ProjectIRVerificationResult {
    /// py: line 177
    pub fn __post_init__(&self) {
        if self
            .issues
            .windows(2)
            .any(|pair| pair[0].kind.index() > pair[1].kind.index())
        {
            panic!("ValueError: Verification issues must retain fixed pass order.");
        }
        if (self.status == ProjectIRVerificationStatus::Verified) == !self.issues.is_empty() {
            panic!("ValueError: Verification status and issue collection disagree.");
        }
    }
    pub fn verified(&self) -> bool {
        self.status == ProjectIRVerificationStatus::Verified
    }
}

/// py: `_project/project_ir_verification.py:199`; items are compared by identity (`is`).
pub fn _same_objects<T>(actual: &[T], expected: &[T], is: impl Fn(&T, &T) -> bool) -> bool {
    actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| is(a, b))
}

/// py: `_project/project_ir_verification.py:206`; the count of `_identity_indices`.
pub fn _identity_indices<T>(values: &[Arc<T>], target: &Arc<T>) -> usize {
    values
        .iter()
        .filter(|value| Arc::ptr_eq(value, target))
        .count()
}

/// `_coordinate` (py: line 210) of the subjects the passes record.
pub mod at {
    use super::*;
    pub fn node(node: &ProjectIRPlanNodeOccurrence) -> Option<ProjectIRVerificationCoordinate> {
        Some(ProjectIRVerificationCoordinate::ProjectIRPlanNodeRef(
            node.r#ref.clone(),
        ))
    }
    pub fn output(
        output: &ProjectIROutputValueOccurrence,
    ) -> Option<ProjectIRVerificationCoordinate> {
        Some(ProjectIRVerificationCoordinate::ProjectIROutputValueRef(
            output.r#ref.clone(),
        ))
    }
    pub fn slot(slot: &ProjectIRInputSlotOccurrence) -> Option<ProjectIRVerificationCoordinate> {
        Some(ProjectIRVerificationCoordinate::ProjectIRInputSlotRef(
            slot.r#ref.clone(),
        ))
    }
    pub fn use_ref(r#ref: &Arc<ProjectIRUseRef>) -> Option<ProjectIRVerificationCoordinate> {
        Some(ProjectIRVerificationCoordinate::ProjectIRUseRef(
            r#ref.clone(),
        ))
    }
    pub fn edge(edge: &ProjectIRCrossRelationEdge) -> Option<ProjectIRVerificationCoordinate> {
        use_ref(&edge.r#use.r#ref)
    }
    pub fn operator(
        operator: &ProjectIRLogicalOperatorOccurrence,
    ) -> Option<ProjectIRVerificationCoordinate> {
        node(&operator.node)
    }
    /// A concrete fragment is its root; a non-concrete one has no coordinate.
    pub fn fragment(
        fragment: &ProjectIRSingleRelationFragment,
    ) -> Option<ProjectIRVerificationCoordinate> {
        match fragment {
            ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(fragment) => {
                node(&fragment.root)
            }
            ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(_) => None,
        }
    }
    pub fn concrete(
        fragment: &ProjectIRConcreteSingleRelationFragment,
    ) -> Option<ProjectIRVerificationCoordinate> {
        node(&fragment.root)
    }
}

/// py: `_project/project_ir_verification.py:243`
pub fn _record(
    issues: &mut Vec<Arc<ProjectIRVerificationIssue>>,
    kind: ProjectIRVerificationIssueKind,
    coordinate: Option<ProjectIRVerificationCoordinate>,
) {
    issues.push(Arc::new(ProjectIRVerificationIssue { kind, coordinate }));
}

type Issues = Vec<Arc<ProjectIRVerificationIssue>>;
use ProjectIRVerificationIssueKind as Kind;

/// py: `_project/project_ir_verification.py:253`
pub fn _verify_scopes_and_coordinates(plan: &ProjectIRProjectPlan, issues: &mut Issues) {
    let structural = &plan.structural_stage;
    let (start, end) = (&plan.starting_allocation, &plan.ending_allocation);
    if !Arc::ptr_eq(&start.scope, &structural.scope) || !Arc::ptr_eq(&end.scope, &structural.scope)
    {
        _record(issues, Kind::SnapshotScope, None);
        return;
    }
    type Coordinates<'a> = Vec<(
        &'a Arc<crate::_project::project_ir::ProjectIRSnapshotScope>,
        i64,
        Option<ProjectIRVerificationCoordinate>,
    )>;
    let collections: [(Coordinates, i64, i64); 4] = [
        (
            structural
                .nodes
                .iter()
                .map(|v| (&v.r#ref.scope, v.r#ref.position, at::node(v)))
                .collect(),
            start.next_plan_node_position,
            end.next_plan_node_position,
        ),
        (
            structural
                .outputs
                .iter()
                .map(|v| (&v.r#ref.scope, v.r#ref.position, at::output(v)))
                .collect(),
            start.next_output_value_position,
            end.next_output_value_position,
        ),
        (
            structural
                .input_slots
                .iter()
                .map(|v| (&v.r#ref.scope, v.r#ref.position, at::slot(v)))
                .collect(),
            start.next_input_slot_position,
            end.next_input_slot_position,
        ),
        (
            structural
                .uses
                .iter()
                .map(|v| (&v.r#ref().scope, v.r#ref().position, at::use_ref(v.r#ref())))
                .collect(),
            start.next_use_position,
            end.next_use_position,
        ),
    ];
    for (values, first, stop) in collections {
        let expected = (stop - first).max(0) as usize;
        if values.len() != expected {
            _record(issues, Kind::RefCoordinate, None);
        }
        for (index, (scope, position, coordinate)) in values.into_iter().enumerate() {
            if !Arc::ptr_eq(scope, &structural.scope) {
                _record(issues, Kind::SnapshotScope, coordinate);
                continue;
            }
            if index >= expected || position != first + index as i64 {
                _record(issues, Kind::RefCoordinate, coordinate);
            }
        }
    }
    for fragment in &plan.fragments {
        let (stage, starting, ending) = match fragment {
            ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(f) => (
                &f.structural_stage,
                &f.starting_allocation,
                &f.ending_allocation,
            ),
            ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(f) => (
                &f.structural_stage,
                &f.starting_allocation,
                &f.ending_allocation,
            ),
        };
        if !Arc::ptr_eq(&stage.scope, &structural.scope)
            || !Arc::ptr_eq(&starting.scope, &structural.scope)
            || !Arc::ptr_eq(&ending.scope, &structural.scope)
        {
            _record(issues, Kind::SnapshotScope, at::fragment(fragment));
        }
    }
}

/// py: `_project/project_ir_verification.py:320`
pub fn _verify_structural_endpoints(structural: &ProjectIRStructuralStage, issues: &mut Issues) {
    for output in &structural.outputs {
        let anchor_ok = match &output.anchor {
            ProjectIROutputAnchor::ProjectIRRelationAnchor(anchor) => {
                *anchor == output.producer.anchor
            }
            ProjectIROutputAnchor::ProjectIRFieldAnchor(anchor) => {
                anchor.identity.owner == output.producer.anchor.identity
            }
            ProjectIROutputAnchor::ProjectIRStageFieldAnchor(anchor) => {
                Arc::ptr_eq(&anchor.producer, &output.producer)
            }
        };
        if _identity_indices(&structural.nodes, &output.producer) != 1 || !anchor_ok {
            _record(issues, Kind::StructuralEndpoint, at::output(output));
        }
    }
    for slot in &structural.input_slots {
        if _identity_indices(&structural.nodes, &slot.consumer) != 1 {
            _record(issues, Kind::StructuralEndpoint, at::slot(slot));
        }
    }
    for use_ in &structural.uses {
        let coordinate = at::use_ref(use_.r#ref());
        if _identity_indices(&structural.outputs, use_.output()) != 1
            || _identity_indices(&structural.input_slots, use_.slot()) != 1
        {
            _record(issues, Kind::StructuralEndpoint, coordinate);
            continue;
        }
        let valid = match use_ {
            ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(use_) => {
                use_.output.relation_anchor().is_some()
                    && use_.output.producer.anchor == use_.slot.consumer.anchor
                    && !Arc::ptr_eq(&use_.output.producer, &use_.slot.consumer)
                    && use_.slot.input_ordinal == 0
            }
            ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(use_) => {
                let consumer = &use_.slot.consumer.anchor.identity;
                match (&use_.anchor, &use_.output.anchor) {
                    (
                        ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(anchor),
                        ProjectIROutputAnchor::ProjectIRRelationAnchor(output),
                    ) => {
                        use_.role == ProjectModuleFactOccurrenceRole::RelationInput
                            && anchor.target == output.identity
                            && &anchor.reference.owner == consumer
                    }
                    (
                        ProjectIRUseAnchor::ProjectIRResolvedFieldAnchor(anchor),
                        ProjectIROutputAnchor::ProjectIRFieldAnchor(output),
                    ) => {
                        use_.role != ProjectModuleFactOccurrenceRole::RelationInput
                            && anchor.target == output.identity
                            && &anchor.reference.owner == consumer
                    }
                    _ => false,
                }
            }
        };
        if !valid {
            _record(issues, Kind::StructuralEndpoint, coordinate);
        }
    }
}

/// py: `_project/project_ir_verification.py:402`
pub fn _verify_slot_attachments(structural: &ProjectIRStructuralStage, issues: &mut Issues) {
    let mut keys = Vec::new();
    for slot in &structural.input_slots {
        keys.push((slot.consumer.r#ref.clone(), slot.input_ordinal));
        if structural
            .uses
            .iter()
            .filter(|use_| Arc::ptr_eq(use_.slot(), slot))
            .count()
            != 1
        {
            _record(issues, Kind::InputSlotAttachment, at::slot(slot));
        }
    }
    let unique: std::collections::HashSet<_> = keys.iter().collect();
    if unique.len() != keys.len() {
        _record(issues, Kind::InputSlotAttachment, None);
    }
}

/// py: `_project/project_ir_verification.py:419`
pub fn _canonical_semantic_facts(
    plan: &ProjectIRProjectPlan,
) -> Vec<Arc<ProjectModuleRelationSemanticFacts>> {
    plan.semantic_facts
        .environments
        .iter()
        .flat_map(|environment| environment.relation_facts.iter().cloned())
        .collect()
}

/// py: `_project/project_ir_verification.py:429`
pub fn _semantic_identity(
    evidence: &ProjectModuleRelationSemanticFacts,
) -> Arc<ProjectDeclarationOccurrenceIdentity> {
    project_declaration_occurrence_identity(&evidence.owner)
}

/// py: `_project/project_ir_verification.py:436`
pub fn _semantic_has_ambiguity(evidence: &ProjectModuleRelationSemanticFacts) -> bool {
    crate::_project::project_ir::_semantic_facts_have_ambiguity(evidence)
}

/// py: `_project/project_ir_verification.py:453`
pub fn _subject_valid(fragment: &ProjectIRSingleRelationFragment) -> bool {
    match fragment {
        ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(fragment) => {
            let subject = &fragment.subject;
            let facts = fragment.semantic_facts();
            Arc::ptr_eq(&subject.evidence, &facts)
                && subject.anchor.identity == _semantic_identity(&facts)
                && facts.state.status == ProjectRelationRowSchemaStatus::Concrete
                && Arc::ptr_eq(&subject.root, &fragment.root)
                && subject.root.anchor == subject.anchor
        }
        ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(fragment) => {
            let subject = &fragment.subject;
            let ProjectIRRelationConstructionEvidence::ProjectModuleRelationSemanticFacts(evidence) =
                &subject.evidence
            else {
                return false;
            };
            if subject.anchor.identity != _semantic_identity(evidence) {
                return false;
            }
            let expected = if _semantic_has_ambiguity(evidence) {
                Some(ProjectIRRelationConstructionState::Ambiguous)
            } else {
                match evidence.state.status {
                    ProjectRelationRowSchemaStatus::Unknown => {
                        Some(ProjectIRRelationConstructionState::Unknown)
                    }
                    ProjectRelationRowSchemaStatus::Deferred => {
                        Some(ProjectIRRelationConstructionState::Deferred)
                    }
                    ProjectRelationRowSchemaStatus::Blocked => {
                        Some(ProjectIRRelationConstructionState::Blocked)
                    }
                    ProjectRelationRowSchemaStatus::Concrete => None,
                }
            };
            Some(subject.state) == expected
        }
    }
}

/// py: `_project/project_ir_verification.py:501`
pub fn _verify_fragment_composition(plan: &ProjectIRProjectPlan, issues: &mut Issues) {
    if !Arc::ptr_eq(
        &plan.attribution._authority.semantic_facts,
        &plan.semantic_facts,
    ) {
        _record(issues, Kind::FragmentComposition, None);
    }
    let canonical = _canonical_semantic_facts(plan);
    if plan.fragments.len() != canonical.len()
        || plan
            .fragments
            .iter()
            .zip(&canonical)
            .any(|(fragment, fact)| !Arc::ptr_eq(&fragment.semantic_facts(), fact))
    {
        _record(issues, Kind::FragmentComposition, None);
    }
    let mut current = plan.starting_allocation.clone();
    for fragment in &plan.fragments {
        let valid = _subject_valid(fragment)
            && match fragment {
                ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(f) => {
                    let common = Arc::ptr_eq(&f.attribution, &plan.attribution)
                        && Arc::ptr_eq(&f.starting_allocation, &current)
                        && Arc::ptr_eq(&f.property_stage.structural, &f.structural_stage)
                        && Arc::ptr_eq(&f.logical_stage.property_stage, &f.property_stage)
                        && f.structural_stage.subjects
                            == [ProjectIRRelationSubject::ProjectIRConcreteRelationSubject(
                                f.subject.clone(),
                            )];
                    let final_operator = f.logical_stage.operators.iter().find(|operator| {
                        operator.kind == ProjectIRLogicalOperatorKind::FinalProjection
                    });
                    let expected_scalars: Vec<_> = f
                        .property_stage
                        .outputs
                        .iter()
                        .filter_map(|output| match (output, final_operator) {
                            (
                                ProjectIRCurrentOutput::ProjectIRScalarFieldOutput(output),
                                Some(op),
                            ) if Arc::ptr_eq(&output.occurrence.producer, &op.node) => {
                                Some(output.clone())
                            }
                            _ => None,
                        })
                        .collect();
                    let root_output = Arc::as_ptr(&f.root_relation_output).cast::<()>();
                    common
                        && Arc::ptr_eq(&f.subject.root, &f.root)
                        && Arc::ptr_eq(&f.root_relation_output.occurrence.producer, &f.root)
                        && f.property_stage
                            .outputs
                            .iter()
                            .any(|output| output.addr() == root_output)
                        && _same_objects(&f.final_scalar_outputs, &expected_scalars, Arc::ptr_eq)
                }
                ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(f) => {
                    Arc::ptr_eq(&f.attribution, &plan.attribution)
                        && Arc::ptr_eq(&f.starting_allocation, &current)
                        && Arc::ptr_eq(&f.property_stage.structural, &f.structural_stage)
                        && Arc::ptr_eq(&f.logical_stage.property_stage, &f.property_stage)
                        && f.structural_stage.subjects
                            == [
                                ProjectIRRelationSubject::ProjectIRNonConcreteRelationSubject(
                                    f.subject.clone(),
                                ),
                            ]
                        && Arc::ptr_eq(&f.ending_allocation, &f.starting_allocation)
                }
            };
        if !valid {
            _record(issues, Kind::FragmentComposition, at::fragment(fragment));
        }
        current = fragment.ending_allocation();
    }
    let stages: Vec<_> = plan
        .fragments
        .iter()
        .map(|f| f.structural_stage())
        .collect();
    let expected_nodes: Vec<_> = stages
        .iter()
        .flat_map(|s| s.nodes.iter().cloned())
        .collect();
    let expected_outputs: Vec<_> = stages
        .iter()
        .flat_map(|s| s.outputs.iter().cloned())
        .collect();
    let expected_slots: Vec<_> = stages
        .iter()
        .flat_map(|s| s.input_slots.iter().cloned())
        .chain(
            plan.cross_relation_edges
                .iter()
                .map(|edge| edge.input_slot.clone()),
        )
        .collect();
    let expected_uses: Vec<_> = stages
        .iter()
        .flat_map(|s| s.uses.iter().cloned())
        .chain(plan.cross_relation_edges.iter().map(|edge| {
            ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(edge.r#use.clone())
        }))
        .collect();
    let expected_subjects: Vec<_> = stages
        .iter()
        .flat_map(|s| s.subjects.iter().cloned())
        .collect();
    let structural = &plan.structural_stage;
    if !(_same_objects(&structural.nodes, &expected_nodes, Arc::ptr_eq)
        && _same_objects(&structural.outputs, &expected_outputs, Arc::ptr_eq)
        && _same_objects(&structural.input_slots, &expected_slots, Arc::ptr_eq)
        && _same_objects(&structural.uses, &expected_uses, |a, b| a.is(b))
        && _same_objects(&structural.subjects, &expected_subjects, |a, b| a.is(b)))
    {
        _record(issues, Kind::FragmentComposition, None);
    }
    let expected_consumers: Vec<_> = plan
        .concrete_fragments()
        .into_iter()
        .filter(|fragment| {
            matches!(
                fragment.semantic_facts().owner.identity.declaration_kind,
                ProjectSymbolKind::Table | ProjectSymbolKind::Query
            )
        })
        .collect();
    if plan.cross_relation_edges.len() != expected_consumers.len()
        || plan
            .cross_relation_edges
            .iter()
            .zip(&expected_consumers)
            .any(|(edge, consumer)| !Arc::ptr_eq(&edge.consumer, consumer))
    {
        _record(issues, Kind::FragmentComposition, None);
    }
    let edges = plan.cross_relation_edges.len() as i64;
    let end = &plan.ending_allocation;
    if (
        end.next_plan_node_position,
        end.next_output_value_position,
        end.next_input_slot_position,
        end.next_use_position,
    ) != (
        current.next_plan_node_position,
        current.next_output_value_position,
        current.next_input_slot_position + edges,
        current.next_use_position + edges,
    ) {
        _record(issues, Kind::FragmentComposition, None);
    }
}

/// py: `_project/project_ir_verification.py:638`
pub fn _independent_operator_kinds(
    ast: &Ast,
    evidence: &ProjectModuleRelationSemanticFacts,
) -> Option<Vec<ProjectIRLogicalOperatorKind>> {
    use ProjectIRLogicalOperatorKind as K;
    let (where_clause, satisfying, select_items, order_by, limit) = match &evidence.owner.definition
    {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SourceDef(_)) => {
            return evidence
                .resolution
                .is_none()
                .then(|| vec![K::RelationInput]);
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
            let n = ast.get(*id);
            (
                n.where_clause.is_some(),
                n.satisfying_clause.is_some(),
                n.select_items.len(),
                n.order_by_clause.is_some(),
                n.limit_clause,
            )
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
            let n = ast.get(*id);
            (
                n.where_clause.is_some(),
                n.satisfying_clause.is_some(),
                n.select_items.len(),
                n.order_by_clause.is_some(),
                n.limit_clause,
            )
        }
        _ => return None,
    };
    evidence.resolution.as_ref()?;
    let mut kinds = vec![K::RelationInput];
    if where_clause {
        kinds.push(K::RowFilter);
    }
    if let Some(readiness) = &evidence.aggregate_grouped_clause_readiness {
        if readiness.status != ProjectAggregateGroupedClauseReadinessStatus::Concrete {
            return None;
        }
        kinds.push(K::GroupAggregate);
    }
    if satisfying {
        if evidence.clause_dependencies.iter().any(|item| {
            item.role == ProjectModuleFactOccurrenceRole::Satisfying
                && item.status != ProjectModuleCandidateBucketStatus::Concrete
        }) {
            return None;
        }
        kinds.push(K::ResultFilter);
    }
    if !evidence.window_outputs.is_empty() {
        if evidence.window_outputs.iter().any(|item| {
            item.status != ProjectModuleCandidateBucketStatus::Concrete
                || item.project_fact.is_none()
        }) {
            return None;
        }
        kinds.push(K::WindowEvaluation);
    }
    if evidence.select_facts.len() != select_items {
        return None;
    }
    kinds.push(K::FinalProjection);
    if order_by {
        kinds.push(K::RelationOrdering);
    }
    if static_limit(ast, limit).is_some() {
        kinds.push(K::Limit);
    }
    Some(kinds)
}

/// The validated static LIMIT value of a `limit_clause`, if any.
fn static_limit(
    ast: &Ast,
    limit: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LimitClause>>,
) -> Option<i64> {
    let Expr::LiteralExpr(id) = ast.get(limit?).expression else {
        return None;
    };
    let LiteralValue::Int(value) = &ast.get(id).value else {
        return None;
    };
    value
        .decimal_unlimited()
        .parse::<i64>()
        .ok()
        .filter(|value| (0..=MAX_RELATION_LIMIT).contains(value))
}

/// py: `_project/project_ir_verification.py:700`
pub fn _operator_row_outputs(
    fragment: &ProjectIRConcreteSingleRelationFragment,
    operator: &ProjectIRLogicalOperatorOccurrence,
) -> Vec<Arc<ProjectIRRelationRowOutput>> {
    fragment
        .property_stage
        .outputs
        .iter()
        .filter_map(|output| match output {
            ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output)
                if Arc::ptr_eq(&output.occurrence.producer, &operator.node) =>
            {
                Some(output.clone())
            }
            _ => None,
        })
        .collect()
}

/// py: `_project/project_ir_verification.py:712`
pub fn _row_shape_matches_operator(
    operator: &ProjectIRLogicalOperatorOccurrence,
    output: &ProjectIRRelationRowOutput,
) -> bool {
    use ProjectIRLogicalOperatorKind as K;
    use ProjectIRStageRowCheckpointKind as C;
    let evidence = &operator.evidence;
    let final_shape = || {
        matches!(&output.row_shape, ProjectIRCurrentRowShape::ProjectIRRowShape(shape)
            if Arc::ptr_eq(&shape.evidence, evidence))
    };
    if let DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::SourceDef(_)) =
        &evidence.owner.definition
    {
        return final_shape();
    }
    let expected = match operator.kind {
        K::RelationInput | K::RowFilter => C::Input,
        K::GroupAggregate | K::ResultFilter => C::BaseResult,
        K::WindowEvaluation => C::Final,
        K::FinalProjection | K::RelationOrdering | K::Limit => return final_shape(),
    };
    let expected_state = match expected {
        C::Input => evidence.input_state.clone(),
        C::BaseResult => evidence.base_result_state.clone(),
        C::Final => Some(evidence.state.clone()),
    };
    matches!(&output.row_shape, ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape)
        if shape.checkpoint.kind == expected
            && Arc::ptr_eq(&shape.checkpoint.evidence, evidence)
            && expected_state.is_some_and(|state| Arc::ptr_eq(&shape.checkpoint.state, &state)))
}

/// py: `_project/project_ir_verification.py:754`
pub fn _verify_operator_legality(ast: &Ast, plan: &ProjectIRProjectPlan, issues: &mut Issues) {
    for fragment in plan.concrete_fragments() {
        let operators = &fragment.logical_stage.operators;
        let facts = fragment.semantic_facts();
        let expected = _independent_operator_kinds(ast, &facts);
        let kinds: Vec<_> = operators.iter().map(|operator| operator.kind).collect();
        let valid = expected.as_ref() == Some(&kinds)
            && operators.len() == fragment.structural_stage.nodes.len()
            && operators
                .iter()
                .zip(&fragment.structural_stage.nodes)
                .all(|(operator, node)| {
                    Arc::ptr_eq(&operator.node, node) && Arc::ptr_eq(&operator.evidence, &facts)
                })
            && operators
                .last()
                .is_some_and(|last| Arc::ptr_eq(&fragment.root, &last.node));
        if !valid {
            _record(issues, Kind::OperatorLegality, at::concrete(&fragment));
        }
        for operator in operators {
            let rows = _operator_row_outputs(&fragment, operator);
            if rows.len() != 1 || !_row_shape_matches_operator(operator, &rows[0]) {
                _record(issues, Kind::OperatorLegality, at::operator(operator));
            }
        }
    }
}

/// py: `_project/project_ir_verification.py:794`
pub fn _verify_operator_flow(plan: &ProjectIRProjectPlan, issues: &mut Issues) {
    let flow_uses: Vec<_> = plan
        .structural_stage
        .uses
        .iter()
        .filter_map(|use_| match use_ {
            ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(use_) => {
                Some(use_)
            }
            ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(_) => None,
        })
        .collect();
    let mut retained = Vec::new();
    for fragment in plan.concrete_fragments() {
        let pipeline = &fragment.logical_stage.operators;
        let rows: Vec<_> = pipeline
            .iter()
            .map(|operator| {
                let outputs = _operator_row_outputs(&fragment, operator);
                (outputs.len() == 1).then(|| outputs[0].clone())
            })
            .collect();
        let Some(first) = pipeline.first() else {
            continue;
        };
        if flow_uses
            .iter()
            .any(|use_| Arc::ptr_eq(&use_.slot.consumer, &first.node))
        {
            _record(issues, Kind::OperatorFlow, at::operator(first));
        }
        for ((previous, current), output) in pipeline.iter().zip(pipeline.iter().skip(1)).zip(&rows)
        {
            let incoming: Vec<_> = flow_uses
                .iter()
                .filter(|use_| Arc::ptr_eq(&use_.slot.consumer, &current.node))
                .collect();
            let exact = output.as_ref().is_some_and(|output| {
                incoming.len() == 1
                    && Arc::ptr_eq(&incoming[0].output, &output.occurrence)
                    && Arc::ptr_eq(&incoming[0].output.producer, &previous.node)
            });
            if exact {
                retained.push(*incoming[0]);
            } else {
                _record(issues, Kind::OperatorFlow, at::operator(current));
            }
        }
    }
    if retained.len() != flow_uses.len()
        || flow_uses
            .iter()
            .any(|use_| !retained.iter().any(|expected| Arc::ptr_eq(use_, expected)))
    {
        _record(issues, Kind::OperatorFlow, None);
    }
}

/// py: `_project/project_ir_verification.py:849`
pub fn _relation_input_operator(
    fragment: &ProjectIRConcreteSingleRelationFragment,
) -> Option<Arc<ProjectIRLogicalOperatorOccurrence>> {
    let matches: Vec<_> = fragment
        .logical_stage
        .operators
        .iter()
        .filter(|operator| operator.kind == ProjectIRLogicalOperatorKind::RelationInput)
        .collect();
    (matches.len() == 1).then(|| matches[0].clone())
}

/// py: `_project/project_ir_verification.py:860`
pub fn _relation_input_row(
    fragment: &ProjectIRConcreteSingleRelationFragment,
) -> Option<Arc<ProjectIRRelationRowOutput>> {
    let operator = _relation_input_operator(fragment)?;
    let matches = _operator_row_outputs(fragment, &operator);
    (matches.len() == 1).then(|| matches[0].clone())
}

/// py: `_project/project_ir_verification.py:870`
pub fn _root_shape_properties(
    fragment: &ProjectIRConcreteSingleRelationFragment,
) -> Vec<Arc<ProjectIRProvidedOutputShape>> {
    let root = Arc::as_ptr(&fragment.root_relation_output).cast::<()>();
    fragment
        .property_stage
        .provided
        .iter()
        .filter_map(|property_| match property_ {
            ProjectIRProvidedProperty::ProjectIRProvidedOutputShape(property_)
                if property_.output.addr() == root =>
            {
                Some(property_.clone())
            }
            _ => None,
        })
        .collect()
}

/// py: `_project/project_ir_verification.py:881`
pub fn _verify_cross_relation_endpoints(plan: &ProjectIRProjectPlan, issues: &mut Issues) {
    let structural = &plan.structural_stage;
    let semantic_uses: Vec<_> = structural
        .uses
        .iter()
        .filter_map(|use_| match use_ {
            ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(use_) => Some(use_.clone()),
            ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(_) => None,
        })
        .collect();
    let edge_uses: Vec<_> = plan
        .cross_relation_edges
        .iter()
        .map(|edge| edge.r#use.clone())
        .collect();
    if !_same_objects(&semantic_uses, &edge_uses, Arc::ptr_eq) {
        _record(issues, Kind::CrossRelationEndpoint, None);
    }
    let concrete = plan.concrete_fragments();
    for edge in &plan.cross_relation_edges {
        let input_operator = _relation_input_operator(&edge.consumer);
        let consumer_facts = edge.consumer.semantic_facts();
        let valid = concrete.iter().any(|f| Arc::ptr_eq(&edge.producer, f))
            && concrete.iter().any(|f| Arc::ptr_eq(&edge.consumer, f))
            && input_operator
                .is_some_and(|operator| Arc::ptr_eq(&edge.input_slot.consumer, &operator.node))
            && consumer_facts
                .resolution
                .as_ref()
                .is_some_and(|resolution| Arc::ptr_eq(&edge.authority.resolution, resolution))
            && edge.authority.target == edge.producer.subject.anchor.identity
            && edge.authority.reference.owner == edge.consumer.subject.anchor.identity
            && edge.input_slot.input_ordinal == 0
            && Arc::ptr_eq(
                &edge.r#use.output,
                &edge.producer.root_relation_output.occurrence,
            )
            && Arc::ptr_eq(&edge.r#use.slot, &edge.input_slot)
            && edge.r#use.role == ProjectModuleFactOccurrenceRole::RelationInput
            && edge.r#use.source_order == 0
            && matches!(&edge.r#use.anchor, ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(anchor)
                if Arc::ptr_eq(anchor, &edge.authority))
            && structural
                .input_slots
                .iter()
                .any(|slot| Arc::ptr_eq(&edge.input_slot, slot))
            && semantic_uses
                .iter()
                .any(|use_| Arc::ptr_eq(&edge.r#use, use_));
        if !valid {
            _record(issues, Kind::CrossRelationEndpoint, at::edge(edge));
        }
    }
}

/// py: `_project/project_ir_verification.py:923`
pub fn _verify_row_compatibility(plan: &ProjectIRProjectPlan, issues: &mut Issues) {
    for edge in &plan.cross_relation_edges {
        let roots = _root_shape_properties(&edge.producer);
        let input_row = _relation_input_row(&edge.consumer);
        let producer_state = &edge.producer.semantic_facts().state;
        let producer_shape_exact = match &edge.producer.root_relation_output.row_shape {
            ProjectIRCurrentRowShape::ProjectIRRowShape(shape) => {
                Arc::ptr_eq(&edge.required_row_shape.row_shape, shape)
            }
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(_) => false,
        };
        let compatible = roots.len() == 1
            && Arc::ptr_eq(&edge.provided_row_shape, &roots[0])
            && Arc::ptr_eq(&edge.required_row_shape.input_slot, &edge.input_slot)
            && Arc::ptr_eq(&edge.required_row_shape.authority, &edge.authority)
            && producer_shape_exact
            && Arc::ptr_eq(&edge.compatibility.provided, &edge.provided_row_shape)
            && Arc::ptr_eq(&edge.compatibility.required, &edge.required_row_shape)
            && edge.compatibility.status == ProjectIRRowShapeCompatibilityStatus::Satisfied
            && input_row.is_some_and(|row| {
                matches!(&row.row_shape, ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape)
                    if shape.checkpoint.kind == ProjectIRStageRowCheckpointKind::Input
                        && Arc::ptr_eq(&shape.checkpoint.state, producer_state))
            })
            && edge
                .consumer
                .semantic_facts()
                .input_state
                .as_ref()
                .is_some_and(|state| Arc::ptr_eq(state, producer_state));
        if !compatible {
            _record(issues, Kind::RowCompatibility, at::edge(edge));
        }
    }
}

/// py: `_project/project_ir_verification.py:970` (the same table as the operators module's)
pub fn _preserved_slots(kind: ProjectIRLogicalOperatorKind) -> Vec<ProjectIRProvidedPropertySlot> {
    crate::_project::project_ir_operators::project_ir_preserved_property_slots(kind)
}

/// py: `_project/project_ir_verification.py:996` (the same table as the operators module's)
pub fn _established_slots(
    kind: ProjectIRLogicalOperatorKind,
) -> Vec<ProjectIRProvidedPropertySlot> {
    crate::_project::project_ir_operators::project_ir_established_property_slots(kind)
}

/// py: `_project/project_ir_verification.py:1027`
pub fn _row_shape_payload_valid(shape: &ProjectIRCurrentRowShape) -> bool {
    match shape {
        ProjectIRCurrentRowShape::ProjectIRRowShape(shape) => {
            let state = &shape.evidence.state;
            let Some(schema) = &state.schema else {
                return false;
            };
            if shape.relation.identity != _semantic_identity(&shape.evidence)
                || state.status != ProjectRelationRowSchemaStatus::Concrete
                || shape.fields.len() != schema.fields.len()
            {
                return false;
            }
            shape
                .fields
                .iter()
                .zip(schema.fields.values())
                .enumerate()
                .all(|(index, (field, expected))| {
                    field.anchor.identity.owner == shape.relation.identity
                        && field.anchor.identity.field_position == index as i64
                        && field.anchor.identity.name == expected.name
                        && Arc::ptr_eq(&field.evidence, expected)
                })
        }
        ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape) => {
            let checkpoint = &shape.checkpoint;
            let expected_state = match checkpoint.kind {
                ProjectIRStageRowCheckpointKind::Input => checkpoint.evidence.input_state.clone(),
                ProjectIRStageRowCheckpointKind::BaseResult => {
                    checkpoint.evidence.base_result_state.clone()
                }
                ProjectIRStageRowCheckpointKind::Final => Some(checkpoint.evidence.state.clone()),
            };
            let Some(schema) = &checkpoint.state.schema else {
                return false;
            };
            if checkpoint.relation.identity != _semantic_identity(&checkpoint.evidence)
                || !expected_state.is_some_and(|state| Arc::ptr_eq(&checkpoint.state, &state))
                || checkpoint.state.status != ProjectRelationRowSchemaStatus::Concrete
                || shape.fields.len() != schema.fields.len()
            {
                return false;
            }
            shape
                .fields
                .iter()
                .zip(schema.fields.values())
                .enumerate()
                .all(|(index, (field, expected))| {
                    Arc::ptr_eq(&field.checkpoint, checkpoint)
                        && field.field_position == index as i64
                        && Arc::ptr_eq(&field.evidence, expected)
                })
        }
    }
}

/// py: `_project/project_ir_verification.py:1083`
pub fn _current_output_payload_valid(output: &ProjectIRCurrentOutput) -> bool {
    match output {
        ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output) => {
            let relation = output.row_shape.relation();
            output.occurrence.relation_anchor() == Some(&relation)
                && output.occurrence.producer.anchor == relation
                && _row_shape_payload_valid(&output.row_shape)
        }
        ProjectIRCurrentOutput::ProjectIRScalarFieldOutput(output) => {
            matches!(&output.occurrence.anchor, ProjectIROutputAnchor::ProjectIRFieldAnchor(anchor)
                if *anchor == output.field.anchor)
                && output.occurrence.producer.anchor == output.row_shape.relation
                && output
                    .row_shape
                    .fields
                    .iter()
                    .any(|field| Arc::ptr_eq(field, &output.field))
                && _row_shape_payload_valid(&ProjectIRCurrentRowShape::ProjectIRRowShape(
                    output.row_shape.clone(),
                ))
        }
        ProjectIRCurrentOutput::ProjectIRStageScalarFieldOutput(output) => {
            let occurrence = &output.occurrence;
            matches!(&occurrence.anchor, ProjectIROutputAnchor::ProjectIRStageFieldAnchor(anchor)
                if Arc::ptr_eq(&anchor.producer, &occurrence.producer)
                    && anchor.field_position == output.field.field_position)
                && Arc::ptr_eq(&output.field.checkpoint, &output.row_shape.checkpoint)
                && occurrence.producer.anchor == output.row_shape.relation()
                && _row_shape_payload_valid(&ProjectIRCurrentRowShape::ProjectIRStageRowShape(
                    output.row_shape.clone(),
                ))
        }
    }
}

/// The `TableDef`/`QueryDef` of a definition.
fn derived(
    ast: &Ast,
    definition: &DefinitionOrValuesRelationDefEtcab6652,
) -> Option<(
    Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderByClause>>,
    Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByClause>>,
    Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::LimitClause>>,
)> {
    match definition {
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::TableDef(id)) => {
            let n = ast.get(*id);
            Some((n.order_by_clause, n.group_by_clause, n.limit_clause))
        }
        DefinitionOrValuesRelationDefEtcab6652::Definition(Definition::QueryDef(id)) => {
            let n = ast.get(*id);
            Some((n.order_by_clause, n.group_by_clause, n.limit_clause))
        }
        _ => None,
    }
}

/// py: `_project/project_ir_verification.py:1113`
pub fn _provided_property_payload_valid(ast: &Ast, property_: &ProjectIRProvidedProperty) -> bool {
    use ProjectIRProvidedProperty as P;
    match property_ {
        P::ProjectIRProvidedOutputShape(_) | P::ProjectIRProvidedBagMultiplicity(_) => true,
        P::ProjectIRProvidedClosedBindings(property_) => property_.bindings().is_empty(),
        P::ProjectIRProvidedRelationOrdering(property_) => {
            let Some((Some(order_by), group_by, _)) =
                derived(ast, &property_.evidence.owner.definition)
            else {
                return false;
            };
            if !Arc::ptr_eq(&property_.evidence, &property_.output.row_shape.evidence())
                || property_.items != ast.get(order_by).items
            {
                return false;
            }
            if group_by.is_none() {
                return true;
            }
            let facts: Vec<_> = property_
                .evidence
                .clause_dependencies
                .iter()
                .filter(|item| item.role == ProjectModuleFactOccurrenceRole::GroupedOrder)
                .collect();
            facts.len() == property_.items.len()
                && facts
                    .iter()
                    .zip(&property_.items)
                    .enumerate()
                    .all(|(index, (fact, item))| {
                        fact.status == ProjectModuleCandidateBucketStatus::Concrete
                            && fact.source_ordinal == index as i64
                            && fact.source_occurrence
                                == GroupByItemOrOrderItemOrNameExprOrCallExpr::OrderItem(*item)
                    })
        }
        P::ProjectIRProvidedLocalGrainEvidence(property_) => {
            Arc::ptr_eq(&property_.evidence, &property_.output.row_shape.evidence())
                && !property_.evidence.group_key_occurrences.is_empty()
                && property_.occurrences == property_.evidence.group_key_occurrences
        }
        P::ProjectIRProvidedCardinalityUpperBound(property_) => {
            let Some((_, _, limit)) = derived(ast, &property_.evidence.owner.definition) else {
                return false;
            };
            Arc::ptr_eq(&property_.evidence, &property_.output.row_shape.evidence())
                && static_limit(ast, limit) == Some(property_.upper_bound)
        }
        P::ProjectIRProvidedEvaluationPolicy(property_) => {
            let evidence = &property_.evidence;
            let (position, name, row_evidence) = match &property_.output {
                ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput::ProjectIRScalarFieldOutput(o) => (
                    o.field.anchor.identity.field_position,
                    o.field.anchor.identity.name.clone(),
                    o.row_shape.evidence.clone(),
                ),
                ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput::ProjectIRStageScalarFieldOutput(o) => (
                    o.field.field_position,
                    o.field.evidence.name.clone(),
                    o.row_shape.evidence(),
                ),
            };
            let Some(project_fact) = &evidence.project_fact else {
                return false;
            };
            if evidence.status != ProjectModuleCandidateBucketStatus::Concrete
                || !row_evidence
                    .window_outputs
                    .iter()
                    .any(|item| Arc::ptr_eq(item, evidence))
            {
                return false;
            }
            let policy = match &project_fact.analysis {
                WindowAnalysis::WindowExpressionAnalysis(a) => {
                    &a.validated_specification.function_policy
                }
                WindowAnalysis::AggregateWindowAnalysis(a) => {
                    &a.validated_specification.function_policy
                }
            };
            evidence.selected_output_ordinal == position
                && evidence.output_name.as_deref() == Some(name.as_str())
                && property_.policy == *policy
        }
        P::ProjectIRUnavailableProvidedProperty(property_) => {
            property_.property_slot != ProjectIRProvidedPropertySlot::OutputShape
        }
    }
}

/// py: `_project/project_ir_verification.py:1213`: the operators module's law without its
/// scalar `field` comparison; identity item matches are equality for AST ids.
pub fn _property_semantics_match(
    input_property: &ProjectIRProvidedProperty,
    output_property: &ProjectIRProvidedProperty,
) -> bool {
    use ProjectIRProvidedProperty as P;
    let (input_output, output_output) = (input_property.output(), output_property.output());
    if std::mem::discriminant(&input_output) != std::mem::discriminant(&output_output)
        || !Arc::ptr_eq(&input_output.evidence(), &output_output.evidence())
    {
        return false;
    }
    match (input_property, output_property) {
        (P::ProjectIRProvidedOutputShape(_), P::ProjectIRProvidedOutputShape(_)) => {
            match (&input_output, &output_output) {
                (
                    ProjectIRCurrentOutput::ProjectIRScalarFieldOutput(a),
                    ProjectIRCurrentOutput::ProjectIRScalarFieldOutput(b),
                ) => a.row_shape == b.row_shape,
                (
                    ProjectIRCurrentOutput::ProjectIRStageScalarFieldOutput(a),
                    ProjectIRCurrentOutput::ProjectIRStageScalarFieldOutput(b),
                ) => a.row_shape == b.row_shape,
                (
                    ProjectIRCurrentOutput::ProjectIRRelationRowOutput(a),
                    ProjectIRCurrentOutput::ProjectIRRelationRowOutput(b),
                ) => a.row_shape == b.row_shape,
                _ => false,
            }
        }
        (P::ProjectIRProvidedBagMultiplicity(_), P::ProjectIRProvidedBagMultiplicity(_))
        | (P::ProjectIRProvidedClosedBindings(_), P::ProjectIRProvidedClosedBindings(_)) => true,
        (P::ProjectIRProvidedRelationOrdering(a), P::ProjectIRProvidedRelationOrdering(b)) => {
            a.items == b.items
        }
        (P::ProjectIRProvidedLocalGrainEvidence(a), P::ProjectIRProvidedLocalGrainEvidence(b)) => {
            a.occurrences == b.occurrences
        }
        (
            P::ProjectIRProvidedCardinalityUpperBound(a),
            P::ProjectIRProvidedCardinalityUpperBound(b),
        ) => b.upper_bound <= a.upper_bound,
        (P::ProjectIRProvidedEvaluationPolicy(a), P::ProjectIRProvidedEvaluationPolicy(b)) => {
            a.policy == b.policy
        }
        (
            P::ProjectIRUnavailableProvidedProperty(a),
            P::ProjectIRUnavailableProvidedProperty(b),
        ) => a.availability == b.availability,
        _ => false,
    }
}

/// py: `_project/project_ir_verification.py:1264`
pub fn _incoming_flow_row(
    fragment: &ProjectIRConcreteSingleRelationFragment,
    operator: &ProjectIRLogicalOperatorOccurrence,
) -> Option<Arc<ProjectIRRelationRowOutput>> {
    let incoming: Vec<_> = fragment
        .structural_stage
        .uses
        .iter()
        .filter_map(|use_| match use_ {
            ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(use_)
                if Arc::ptr_eq(&use_.slot.consumer, &operator.node) =>
            {
                Some(use_)
            }
            _ => None,
        })
        .collect();
    if incoming.len() != 1 {
        return None;
    }
    let matches: Vec<_> = fragment
        .property_stage
        .outputs
        .iter()
        .filter_map(|output| match output {
            ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output)
                if Arc::ptr_eq(&output.occurrence, &incoming[0].output) =>
            {
                Some(output.clone())
            }
            _ => None,
        })
        .collect();
    (matches.len() == 1).then(|| matches[0].clone())
}

/// py: `_project/project_ir_verification.py:1285`
pub fn _verify_property_attachments(ast: &Ast, plan: &ProjectIRProjectPlan, issues: &mut Issues) {
    use ProjectIRProvidedProperty as P;
    for fragment in plan.concrete_fragments() {
        let stage = &fragment.property_stage;
        let valid = Arc::ptr_eq(&stage.structural, &fragment.structural_stage)
            && stage.outputs.len() == stage.structural.outputs.len()
            && stage.outputs.iter().all(_current_output_payload_valid)
            && stage
                .outputs
                .iter()
                .zip(&stage.structural.outputs)
                .all(|(output, occurrence)| Arc::ptr_eq(output.occurrence(), occurrence))
            && stage.required.is_empty()
            && Arc::ptr_eq(&stage.estimates.scope, &stage.structural.scope)
            && stage.estimates.statistics.is_empty();
        if !valid {
            _record(issues, Kind::PropertyAttachment, at::concrete(&fragment));
        }
        let mut keys: Vec<(i64, usize)> = Vec::new();
        for property_ in &stage.provided {
            let output = property_.output();
            if !stage
                .outputs
                .iter()
                .any(|item| item.addr() == output.addr())
            {
                // `_coordinate(property_.output)`: an output model has no coordinate
                _record(issues, Kind::PropertyAttachment, None);
                continue;
            }
            if !_provided_property_payload_valid(ast, property_) {
                _record(
                    issues,
                    Kind::PropertyAttachment,
                    at::output(output.occurrence()),
                );
            }
            keys.push((
                output.occurrence().r#ref.position,
                property_.property_slot().index(),
            ));
            if let P::ProjectIRProvidedLocalGrainEvidence(grain) = property_ {
                let group_keys = &output.evidence().group_key_occurrences;
                if group_keys.is_empty() || grain.occurrences != *group_keys {
                    _record(
                        issues,
                        Kind::PropertyAttachment,
                        at::output(output.occurrence()),
                    );
                }
            }
        }
        let unique: std::collections::HashSet<_> = keys.iter().collect();
        if unique.len() != keys.len() || keys.windows(2).any(|pair| pair[0] > pair[1]) {
            _record(issues, Kind::PropertyAttachment, at::concrete(&fragment));
        }
        for output in &stage.outputs {
            let count = |test: &dyn Fn(&ProjectIRProvidedProperty) -> bool| {
                stage
                    .provided
                    .iter()
                    .filter(|item| test(item) && item.output().addr() == output.addr())
                    .count()
            };
            if count(&|item| matches!(item, P::ProjectIRProvidedOutputShape(_))) != 1 {
                _record(
                    issues,
                    Kind::PropertyAttachment,
                    at::output(output.occurrence()),
                );
            }
            if let ProjectIRCurrentOutput::ProjectIRRelationRowOutput(_) = output {
                let bags = count(&|item| matches!(item, P::ProjectIRProvidedBagMultiplicity(_)));
                let closed: Vec<_> = stage
                    .provided
                    .iter()
                    .filter_map(|item| match item {
                        P::ProjectIRProvidedClosedBindings(item)
                            if Arc::as_ptr(&item.output).cast::<()>() == output.addr() =>
                        {
                            Some(item)
                        }
                        _ => None,
                    })
                    .collect();
                if bags != 1 || closed.len() != 1 || !closed[0].bindings().is_empty() {
                    _record(
                        issues,
                        Kind::PropertyAttachment,
                        at::output(output.occurrence()),
                    );
                }
            }
            if let ProjectIRCurrentOutput::ProjectIRStageScalarFieldOutput(_) = output
                && count(&|item| matches!(item, P::ProjectIRProvidedEvaluationPolicy(_))) != 1
            {
                _record(
                    issues,
                    Kind::PropertyAttachment,
                    at::output(output.occurrence()),
                );
            }
        }
    }
}

/// py: `_project/project_ir_verification.py:1406`
pub fn _verify_property_transfers(plan: &ProjectIRProjectPlan, issues: &mut Issues) {
    for fragment in plan.concrete_fragments() {
        let provided = &fragment.property_stage.provided;
        let transfers = &fragment.logical_stage.transfers;
        let mut keys: Vec<(i64, i64, usize)> = Vec::new();
        for transfer in transfers {
            let output_property = transfer.output_property();
            let operator = transfer.operator();
            let occurrence = output_property.occurrence().clone();
            let mut valid = fragment
                .logical_stage
                .operators
                .iter()
                .any(|item| Arc::ptr_eq(operator, item))
                && provided.iter().any(|item| output_property.is(item))
                && Arc::ptr_eq(&occurrence.producer, &operator.node);
            valid = valid
                && match transfer {
                    ProjectIRPropertyTransfer::ProjectIRPreservedPropertyTransfer(transfer) => {
                        let input_row = _incoming_flow_row(&fragment, &transfer.operator);
                        _preserved_slots(operator.kind).contains(&output_property.property_slot())
                            && provided.iter().any(|item| transfer.input_property.is(item))
                            && input_row.is_some_and(|row| {
                                transfer.input_property.output().addr()
                                    == Arc::as_ptr(&row).cast::<()>()
                            })
                            && transfer.input_property.property_slot()
                                == output_property.property_slot()
                            && _property_semantics_match(&transfer.input_property, &output_property)
                    }
                    ProjectIRPropertyTransfer::ProjectIREstablishedPropertyTransfer(_) => {
                        !matches!(
                            output_property,
                            ProjectIRProvidedProperty::ProjectIRUnavailableProvidedProperty(_)
                        ) && _established_slots(operator.kind)
                            .contains(&output_property.property_slot())
                    }
                    ProjectIRPropertyTransfer::ProjectIRUnavailablePropertyTransfer(_) => true,
                };
            if !valid {
                _record(issues, Kind::PropertyTransfer, at::output(&occurrence));
            }
            keys.push((
                operator.node.r#ref.position,
                occurrence.r#ref.position,
                output_property.property_slot().index(),
            ));
        }
        let unique: std::collections::HashSet<_> = keys.iter().collect();
        if unique.len() != keys.len()
            || keys.windows(2).any(|pair| pair[0] > pair[1])
            || provided.iter().any(|property_| {
                transfers
                    .iter()
                    .filter(|transfer| transfer.output_property().is(property_))
                    .count()
                    != 1
            })
        {
            _record(issues, Kind::PropertyTransfer, at::concrete(&fragment));
        }
    }
}

/// py: `_project/project_ir_verification.py:1491`
pub fn _verify_effect_attachments(plan: &ProjectIRProjectPlan, issues: &mut Issues) {
    for fragment in plan.concrete_fragments() {
        let effects = &fragment.property_stage.effects;
        let outputs = &fragment.property_stage.outputs;
        if effects.len() != outputs.len() {
            _record(issues, Kind::EffectAttachment, at::concrete(&fragment));
        }
        for output in outputs {
            let matches: Vec<_> = effects
                .iter()
                .filter(|effect| effect.output.addr() == output.addr())
                .collect();
            if matches.len() != 1 {
                _record(
                    issues,
                    Kind::EffectAttachment,
                    at::output(output.occurrence()),
                );
                continue;
            }
            let effect = matches[0];
            if effect.determinism != ProjectIRDeterminismEvidence::Unknown
                || effect.error_behavior != ProjectIRErrorBehaviorEvidence::Unknown
                || effect.side_effects != ProjectIRSideEffectEvidence::Unknown
                || effect.evaluation_count != ProjectIREvaluationCountEvidence::Unknown
            {
                _record(
                    issues,
                    Kind::EffectAttachment,
                    at::output(output.occurrence()),
                );
            }
        }
    }
}

/// py: `_project/project_ir_verification.py:1529`
pub fn _verify_non_concrete_terminals(plan: &ProjectIRProjectPlan, issues: &mut Issues) {
    for fragment in plan.non_concrete_fragments() {
        let structural = &fragment.structural_stage;
        let property_stage = &fragment.property_stage;
        let logical = &fragment.logical_stage;
        let valid = structural.subjects
            == [
                ProjectIRRelationSubject::ProjectIRNonConcreteRelationSubject(
                    fragment.subject.clone(),
                ),
            ]
            && Arc::ptr_eq(&fragment.ending_allocation, &fragment.starting_allocation)
            && structural.nodes.is_empty()
            && structural.outputs.is_empty()
            && structural.input_slots.is_empty()
            && structural.uses.is_empty()
            && property_stage.outputs.is_empty()
            && property_stage.provided.is_empty()
            && property_stage.required.is_empty()
            && property_stage.effects.is_empty()
            && logical.operators.is_empty()
            && logical.transfers.is_empty()
            && logical.compatibilities.is_empty()
            && fragment.final_scalar_outputs.is_empty();
        if !valid {
            _record(issues, Kind::NonConcreteTerminal, None);
        }
    }
}

/// py: `_project/project_ir_verification.py:1560`
pub fn _one_incoming_flow(
    fragment: &ProjectIRConcreteSingleRelationFragment,
    operator: &ProjectIRLogicalOperatorOccurrence,
) -> Option<Arc<crate::_project::project_ir::ProjectIROperatorFlowUseOccurrence>> {
    let matches: Vec<_> = fragment
        .structural_stage
        .uses
        .iter()
        .filter_map(|use_| match use_ {
            ProjectIRStructuralUseOccurrence::ProjectIROperatorFlowUseOccurrence(use_)
                if Arc::ptr_eq(&use_.slot.consumer, &operator.node) =>
            {
                Some(use_.clone())
            }
            _ => None,
        })
        .collect();
    (matches.len() == 1).then(|| matches[0].clone())
}

/// py: `_project/project_ir_verification.py:1573`
pub fn _row_for_occurrence(
    fragment: &ProjectIRConcreteSingleRelationFragment,
    occurrence: &Arc<ProjectIROutputValueOccurrence>,
) -> Option<Arc<ProjectIRRelationRowOutput>> {
    let matches: Vec<_> = fragment
        .property_stage
        .outputs
        .iter()
        .filter_map(|output| match output {
            ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output)
                if Arc::ptr_eq(&output.occurrence, occurrence) =>
            {
                Some(output.clone())
            }
            _ => None,
        })
        .collect();
    (matches.len() == 1).then(|| matches[0].clone())
}

/// py: `_project/project_ir_verification.py:1586`
pub fn _result_row(
    fragment: &ProjectIRConcreteSingleRelationFragment,
    operator: &ProjectIRLogicalOperatorOccurrence,
) -> Option<Arc<ProjectIRRelationRowOutput>> {
    let matches = _operator_row_outputs(fragment, operator);
    (matches.len() == 1).then(|| matches[0].clone())
}

/// py: `_project/project_ir_verification.py:1594`
pub fn _closed_property(
    fragment: &ProjectIRConcreteSingleRelationFragment,
    output: &Arc<ProjectIRRelationRowOutput>,
) -> Option<Arc<crate::_project::project_ir_properties::ProjectIRProvidedClosedBindings>> {
    let matches: Vec<_> = fragment
        .property_stage
        .provided
        .iter()
        .filter_map(|property_| match property_ {
            ProjectIRProvidedProperty::ProjectIRProvidedClosedBindings(property_)
                if Arc::ptr_eq(&property_.output, output) =>
            {
                Some(property_.clone())
            }
            _ => None,
        })
        .collect();
    (matches.len() == 1).then(|| matches[0].clone())
}

/// py: `_project/project_ir_verification.py:1607`; `output` is the carrier's address.
pub fn _effect_for_output(
    fragment: &ProjectIRConcreteSingleRelationFragment,
    output: *const (),
) -> Option<Arc<crate::_project::project_ir_properties::ProjectIREffectEvidence>> {
    let matches: Vec<_> = fragment
        .property_stage
        .effects
        .iter()
        .filter(|effect| effect.output.addr() == output)
        .collect();
    (matches.len() == 1).then(|| matches[0].clone())
}

/// `a is b` for two optional carriers.
fn same<T>(a: &Arc<T>, b: &Option<Arc<T>>) -> bool {
    b.as_ref().is_some_and(|b| Arc::ptr_eq(a, b))
}

/// py: `_project/project_ir_verification.py:1617`
pub fn _verify_aggregate_context(
    context: &crate::_project::project_ir_evaluation_context::ProjectIRAggregateEvaluationContext,
    fragment: &Arc<ProjectIRConcreteSingleRelationFragment>,
    operator: &Arc<ProjectIRLogicalOperatorOccurrence>,
) -> bool {
    let Some(flow) = _one_incoming_flow(fragment, operator) else {
        return false;
    };
    let (Some(input_row), Some(result_row)) = (
        _row_for_occurrence(fragment, &flow.output),
        _result_row(fragment, operator),
    ) else {
        return false;
    };
    let facts = fragment.semantic_facts();
    Arc::ptr_eq(&context.fragment, fragment)
        && Arc::ptr_eq(&context.operator, operator)
        && Arc::ptr_eq(&context.incoming_flow, &flow)
        && Arc::ptr_eq(&context.input_row_output, &input_row)
        && Arc::ptr_eq(&context.result_row_output, &result_row)
        && Arc::ptr_eq(&context.semantic_facts, &facts)
        && same(
            &context.readiness,
            &facts.aggregate_grouped_clause_readiness,
        )
        && context.group_keys == facts.group_key_occurrences
        && context.aggregate_results == facts.aggregate_result_facts
        && same(&context.let_scope, &facts.let_scope_facts)
        && matches!(&result_row.row_shape, ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape)
            if shape.checkpoint.kind == ProjectIRStageRowCheckpointKind::BaseResult
                && same(&shape.checkpoint.state, &facts.base_result_state))
        && same(
            &context.input_closed_bindings,
            &_closed_property(fragment, &input_row),
        )
        && same(
            &context.result_closed_bindings,
            &_closed_property(fragment, &result_row),
        )
        && context.input_closed_bindings.bindings().is_empty()
        && context.result_closed_bindings.bindings().is_empty()
        && same(
            &context.input_effect,
            &_effect_for_output(fragment, Arc::as_ptr(&input_row).cast()),
        )
        && same(
            &context.result_effect,
            &_effect_for_output(fragment, Arc::as_ptr(&result_row).cast()),
        )
}

/// py: `_project/project_ir_verification.py:1655`
pub fn _verify_window_context(
    context: &crate::_project::project_ir_evaluation_context::ProjectIRWindowOperatorEvaluationContext,
    fragment: &Arc<ProjectIRConcreteSingleRelationFragment>,
    operator: &Arc<ProjectIRLogicalOperatorOccurrence>,
) -> bool {
    let Some(flow) = _one_incoming_flow(fragment, operator) else {
        return false;
    };
    let (Some(input_row), Some(result_row)) = (
        _row_for_occurrence(fragment, &flow.output),
        _result_row(fragment, operator),
    ) else {
        return false;
    };
    let facts = fragment.semantic_facts();
    let base = &context.semantic_base_checkpoint;
    Arc::ptr_eq(&context.fragment, fragment)
        && Arc::ptr_eq(&context.operator, operator)
        && Arc::ptr_eq(&context.incoming_flow, &flow)
        && Arc::ptr_eq(&context.stream_input_row_output, &input_row)
        && Arc::ptr_eq(&context.result_row_output, &result_row)
        && Arc::ptr_eq(&context.semantic_facts, &facts)
        && Arc::ptr_eq(&base.evidence, &facts)
        && base.kind == ProjectIRStageRowCheckpointKind::BaseResult
        && same(&base.state, &facts.base_result_state)
        && same(&context.let_scope, &facts.let_scope_facts)
        && context.named_window_namespace == facts.named_window_namespace
        && matches!(
            &input_row.row_shape,
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(_)
        )
        && matches!(&result_row.row_shape, ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape)
            if shape.checkpoint.kind == ProjectIRStageRowCheckpointKind::Final)
        && same(
            &context.stream_closed_bindings,
            &_closed_property(fragment, &input_row),
        )
        && same(
            &context.result_closed_bindings,
            &_closed_property(fragment, &result_row),
        )
        && context.stream_closed_bindings.bindings().is_empty()
        && context.result_closed_bindings.bindings().is_empty()
        && same(
            &context.stream_effect,
            &_effect_for_output(fragment, Arc::as_ptr(&input_row).cast()),
        )
        && same(
            &context.result_effect,
            &_effect_for_output(fragment, Arc::as_ptr(&result_row).cast()),
        )
}

/// py: `_project/project_ir_verification.py:1696`
pub fn _stage_scalar_for_fact(
    context: &crate::_project::project_ir_evaluation_context::ProjectIRWindowOperatorEvaluationContext,
    output_ordinal: i64,
) -> Option<Arc<crate::_project::project_ir_properties::ProjectIRStageScalarFieldOutput>> {
    let matches: Vec<_> = context
        .fragment
        .property_stage
        .outputs
        .iter()
        .filter_map(|output| match output {
            ProjectIRCurrentOutput::ProjectIRStageScalarFieldOutput(output)
                if Arc::ptr_eq(&output.occurrence.producer, &context.operator.node)
                    && output.field.field_position == output_ordinal =>
            {
                Some(output.clone())
            }
            _ => None,
        })
        .collect();
    (matches.len() == 1).then(|| matches[0].clone())
}

/// py: `_project/project_ir_verification.py:1710`
pub fn _policy_for_scalar(
    context: &crate::_project::project_ir_evaluation_context::ProjectIRWindowOperatorEvaluationContext,
    scalar: &Arc<crate::_project::project_ir_properties::ProjectIRStageScalarFieldOutput>,
    fact: &Arc<crate::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>,
) -> Option<Arc<crate::_project::project_ir_properties::ProjectIRProvidedEvaluationPolicy>> {
    let matches: Vec<_> = context
        .fragment
        .property_stage
        .provided
        .iter()
        .filter_map(|property_| match property_ {
            ProjectIRProvidedProperty::ProjectIRProvidedEvaluationPolicy(property_)
                if matches!(&property_.output,
                    ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput::ProjectIRStageScalarFieldOutput(item)
                        if Arc::ptr_eq(item, scalar))
                    && Arc::ptr_eq(&property_.evidence, fact) =>
            {
                Some(property_.clone())
            }
            _ => None,
        })
        .collect();
    (matches.len() == 1).then(|| matches[0].clone())
}

/// `(fragment, operator)` of every concrete operator of `kind`, in plan order.
fn operators_of(
    plan: &ProjectIRProjectPlan,
    kind: ProjectIRLogicalOperatorKind,
) -> Vec<(
    Arc<ProjectIRConcreteSingleRelationFragment>,
    Arc<ProjectIRLogicalOperatorOccurrence>,
)> {
    plan.concrete_fragments()
        .into_iter()
        .flat_map(|fragment| {
            fragment
                .logical_stage
                .operators
                .iter()
                .filter(|operator| operator.kind == kind)
                .map(|operator| (fragment.clone(), operator.clone()))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// py: `_project/project_ir_verification.py:1725`
pub fn _verify_evaluation_contexts(stage: &ProjectIREvaluationContextStage, issues: &mut Issues) {
    let plan = &stage.project_plan;
    let aggregate_expected = operators_of(plan, ProjectIRLogicalOperatorKind::GroupAggregate);
    if stage.aggregate_contexts.len() != aggregate_expected.len() {
        _record(issues, Kind::EvaluationContext, None);
    }
    for (index, (fragment, operator)) in aggregate_expected.iter().enumerate() {
        if stage
            .aggregate_contexts
            .get(index)
            .is_none_or(|context| !_verify_aggregate_context(context, fragment, operator))
        {
            _record(issues, Kind::EvaluationContext, at::operator(operator));
        }
    }
    let window_expected = operators_of(plan, ProjectIRLogicalOperatorKind::WindowEvaluation);
    if stage.window_operator_contexts.len() != window_expected.len() {
        _record(issues, Kind::EvaluationContext, None);
    }
    for (index, (fragment, operator)) in window_expected.iter().enumerate() {
        if stage
            .window_operator_contexts
            .get(index)
            .is_none_or(|context| !_verify_window_context(context, fragment, operator))
        {
            _record(issues, Kind::EvaluationContext, at::operator(operator));
        }
    }
    let result_expected: Vec<_> = window_expected
        .iter()
        .flat_map(|(fragment, operator)| {
            fragment
                .semantic_facts()
                .window_outputs
                .iter()
                .map(|fact| (fragment.clone(), operator.clone(), fact.clone()))
                .collect::<Vec<_>>()
        })
        .collect();
    if stage.window_result_contexts.len() != result_expected.len() {
        _record(issues, Kind::EvaluationContext, None);
    }
    for (index, (fragment, operator, fact)) in result_expected.iter().enumerate() {
        let Some(result) = stage.window_result_contexts.get(index) else {
            _record(issues, Kind::EvaluationContext, at::operator(operator));
            continue;
        };
        let operator_context = &result.operator_context;
        let scalar = _stage_scalar_for_fact(operator_context, fact.selected_output_ordinal);
        let policy = scalar
            .as_ref()
            .and_then(|scalar| _policy_for_scalar(operator_context, scalar, fact));
        let final_matches: Vec<_> = fragment
            .final_scalar_outputs
            .iter()
            .filter(|output| {
                output.field.anchor.identity.field_position == fact.selected_output_ordinal
            })
            .collect();
        let valid = stage
            .window_operator_contexts
            .iter()
            .any(|context| Arc::ptr_eq(operator_context, context))
            && Arc::ptr_eq(&operator_context.fragment, fragment)
            && Arc::ptr_eq(&operator_context.operator, operator)
            && Arc::ptr_eq(&result.window_fact, fact)
            && same(&result.project_fact, &fact.project_fact)
            && scalar.as_ref().is_some_and(|scalar| {
                Arc::ptr_eq(&result.stage_scalar_output, scalar)
                    && same(&result.policy, &policy)
                    && same(
                        &result.effect,
                        &_effect_for_output(fragment, Arc::as_ptr(scalar).cast()),
                    )
                    && final_matches.len() == 1
                    && !Arc::ptr_eq(&final_matches[0].occurrence, &scalar.occurrence)
            });
        if !valid {
            _record(
                issues,
                Kind::EvaluationContext,
                at::output(&result.stage_scalar_output.occurrence),
            );
        }
    }
}

/// py: `_project/project_ir_verification.py:1822`
pub fn _graph_successors(structural: &ProjectIRStructuralStage) -> Option<Vec<Vec<usize>>> {
    let mut successors = vec![Vec::new(); structural.nodes.len()];
    let index_of = |node: &Arc<ProjectIRPlanNodeOccurrence>| {
        let matches: Vec<_> = structural
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, item)| Arc::ptr_eq(item, node))
            .map(|(index, _)| index)
            .collect();
        (matches.len() == 1).then(|| matches[0])
    };
    for use_ in &structural.uses {
        let producer = index_of(&use_.output().producer)?;
        let consumer = index_of(&use_.slot().consumer)?;
        successors[producer].push(consumer);
    }
    Some(successors)
}

/// py: `_project/project_ir_verification.py:1836`: Kahn's order, ready nodes by
/// `(ref.position, index)`.
pub fn _fresh_topological_order(
    structural: &ProjectIRStructuralStage,
) -> Option<Vec<Arc<ProjectIRPlanNodeOccurrence>>> {
    use std::cmp::Reverse;
    let successors = _graph_successors(structural)?;
    let mut indegree = vec![0usize; structural.nodes.len()];
    for items in &successors {
        for consumer in items {
            indegree[*consumer] += 1;
        }
    }
    let mut ready = std::collections::BinaryHeap::new();
    for (index, (node, degree)) in structural.nodes.iter().zip(&indegree).enumerate() {
        if *degree == 0 {
            ready.push(Reverse((node.r#ref.position, index)));
        }
    }
    let mut order = Vec::new();
    while let Some(Reverse((_, index))) = ready.pop() {
        order.push(structural.nodes[index].clone());
        for consumer in &successors[index] {
            indegree[*consumer] -= 1;
            if indegree[*consumer] == 0 {
                ready.push(Reverse((
                    structural.nodes[*consumer].r#ref.position,
                    *consumer,
                )));
            }
        }
    }
    (order.len() == structural.nodes.len()).then_some(order)
}

/// py: `_project/project_ir_verification.py:1864`
pub fn _verify_actual_use_acyclicity(plan: &ProjectIRProjectPlan, issues: &mut Issues) {
    if _graph_successors(&plan.structural_stage).is_some()
        && _fresh_topological_order(&plan.structural_stage).is_none()
    {
        _record(issues, Kind::ActualUseCycle, None);
    }
}

/// py: `_project/project_ir_verification.py:1874`
pub fn _verify_provenance_reachability(plan: &ProjectIRProjectPlan, issues: &mut Issues) {
    use crate::_project::module_attribution::{
        ProjectModuleDependencyKind, ProjectModuleReferenceRole,
    };
    for edge in &plan.cross_relation_edges {
        let dependency = &edge.authority.dependency;
        let producer = &edge.producer.subject.anchor.identity;
        let valid = dependency.kind == ProjectModuleDependencyKind::RelationReference
            && plan
                .attribution
                .dependencies
                .iter()
                .any(|retained| Arc::ptr_eq(dependency, retained))
            && dependency.origin_path.as_ref().is_some_and(|origin| {
                plan.attribution
                    .origins
                    .iter()
                    .any(|retained| Arc::ptr_eq(origin, retained))
                    && origin.target_occurrence == *producer
                    && origin.owning_module_path
                        == edge.consumer.subject.anchor.identity.identity.module_path
            })
            && dependency.reference == edge.authority.reference
            && dependency.target_declaration.as_ref() == Some(producer)
            && edge.authority.reference.role == ProjectModuleReferenceRole::RelationFrom;
        if !valid {
            _record(issues, Kind::ProvenanceReachability, at::edge(edge));
        }
    }
}

/// py: `_project/project_ir_verification.py:1905`
pub fn verify_project_ir_stage(
    ast: &Ast,
    stage: &Arc<ProjectIREvaluationContextStage>,
) -> Arc<ProjectIRVerificationResult> {
    let mut issues = Issues::new();
    let plan = &stage.project_plan;
    _verify_scopes_and_coordinates(plan, &mut issues);
    _verify_structural_endpoints(&plan.structural_stage, &mut issues);
    _verify_slot_attachments(&plan.structural_stage, &mut issues);
    _verify_fragment_composition(plan, &mut issues);
    _verify_operator_legality(ast, plan, &mut issues);
    _verify_operator_flow(plan, &mut issues);
    _verify_cross_relation_endpoints(plan, &mut issues);
    _verify_row_compatibility(plan, &mut issues);
    _verify_property_attachments(ast, plan, &mut issues);
    _verify_property_transfers(plan, &mut issues);
    _verify_effect_attachments(plan, &mut issues);
    _verify_non_concrete_terminals(plan, &mut issues);
    _verify_evaluation_contexts(stage, &mut issues);
    _verify_actual_use_acyclicity(plan, &mut issues);
    _verify_provenance_reachability(plan, &mut issues);
    let result = ProjectIRVerificationResult {
        stage: stage.clone(),
        status: if issues.is_empty() {
            ProjectIRVerificationStatus::Verified
        } else {
            ProjectIRVerificationStatus::Invalid
        },
        issues,
    };
    result.__post_init__();
    Arc::new(result)
}

macro_rules! str_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident = $value:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name { $($variant),+ }
        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];
            pub fn value(self) -> &'static str {
                match self { $(Self::$variant => $value),+ }
            }
            /// `tuple(<enum>).index(self)`
            pub fn index(self) -> usize {
                Self::ALL.iter().position(|item| *item == self).unwrap_or_default()
            }
        }
        impl PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }
        impl Ord for $name {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                self.value().cmp(other.value())
            }
        }
    };
}

str_enum!(
    /// py: `_project/project_ir_verification.py:1947`
    ProjectIRAnalysisKind {
        ReverseUseIndex = "reverse_use_index",
        TopologicalOrder = "topological_order",
        Reachability = "reachability",
        SemanticEquivalenceCandidates = "semantic_equivalence_candidates",
    }
);
str_enum!(
    /// py: `_project/project_ir_verification.py:1956`
    ProjectIRChangeDomain {
        Topology = "topology",
        OperatorSemantics = "operator_semantics",
        OutputSemantics = "output_semantics",
        Properties = "properties",
        Effects = "effects",
        EvaluationContext = "evaluation_context",
        Provenance = "provenance",
        Estimates = "estimates",
    }
);
str_enum!(
    /// py: `_project/project_ir_verification.py:1969`
    ProjectIRVerificationRequirement {
        RerunRequired = "rerun_required",
    }
);

/// py: `_project/project_ir_verification.py:1976`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRReverseUseEntry {
    pub output: Arc<ProjectIROutputValueOccurrence>,
    pub uses: Vec<ProjectIRStructuralUseOccurrence>,
}
impl ProjectIRReverseUseEntry {
    /// py: line 1982
    pub fn __post_init__(&self) {
        if self
            .uses
            .iter()
            .any(|use_| !Arc::ptr_eq(use_.output(), &self.output))
        {
            panic!("ValueError: Reverse-use entry requires exact matching uses.");
        }
    }
}

/// py: `_project/project_ir_verification.py:1995`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRReachabilityEntry {
    pub source: Arc<ProjectIRPlanNodeOccurrence>,
    pub reachable: Vec<Arc<ProjectIRPlanNodeOccurrence>>,
}
impl ProjectIRReachabilityEntry {
    /// py: line 2001
    pub fn __post_init__(&self) {
        if self
            .reachable
            .iter()
            .any(|node| Arc::ptr_eq(node, &self.source))
        {
            panic!("ValueError: Acyclic reachability cannot contain its source.");
        }
    }
}

str_enum!(
    /// py: `_project/project_ir_verification.py:2012`
    ProjectIRSemanticDimension {
        SchemaTypes = "schema_types",
        Values = "values",
        BagMultiplicity = "bag_multiplicity",
        NullEmptyBehavior = "null_empty_behavior",
        CardinalityGuarantees = "cardinality_guarantees",
        Ordering = "ordering",
        EffectsErrorBehavior = "effects_error_behavior",
        EvaluationCount = "evaluation_count",
        PolicyContext = "policy_context",
        RequiredCapabilities = "required_capabilities",
        ProvenanceTraceability = "provenance_traceability",
    }
);
str_enum!(
    /// py: `_project/project_ir_verification.py:2028`
    ProjectIRSemanticDimensionStatus {
        Evidenced = "evidenced",
        Incompatible = "incompatible",
        NotProven = "not_proven",
    }
);

/// py: `_project/project_ir_verification.py:2037`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRSemanticDimensionAssessment {
    pub dimension: ProjectIRSemanticDimension,
    pub status: ProjectIRSemanticDimensionStatus,
}

str_enum!(
    /// py: `_project/project_ir_verification.py:2050`
    ProjectIRSemanticEquivalenceStatus {
        KnownIncompatible = "known_incompatible",
        CandidateNotDisproven = "candidate_not_disproven",
        RewriteEquivalenceProven = "rewrite_equivalence_proven",
    }
);

/// The equivalence status the dimension statuses imply (py: lines 2088 and 2427).
fn equivalence_status(
    dimensions: &[Arc<ProjectIRSemanticDimensionAssessment>],
) -> ProjectIRSemanticEquivalenceStatus {
    use ProjectIRSemanticDimensionStatus as D;
    if dimensions.iter().any(|item| item.status == D::Incompatible) {
        ProjectIRSemanticEquivalenceStatus::KnownIncompatible
    } else if dimensions.iter().all(|item| item.status == D::Evidenced) {
        ProjectIRSemanticEquivalenceStatus::RewriteEquivalenceProven
    } else {
        ProjectIRSemanticEquivalenceStatus::CandidateNotDisproven
    }
}

/// py: `_project/project_ir_verification.py:2059`; `left` and `right` are `compare=False`.
#[derive(Clone)]
pub struct ProjectIRSemanticEquivalenceAssessment {
    pub left: Arc<ProjectIRConcreteSingleRelationFragment>,
    pub right: Arc<ProjectIRConcreteSingleRelationFragment>,
    pub dimensions: Vec<Arc<ProjectIRSemanticDimensionAssessment>>,
    pub status: ProjectIRSemanticEquivalenceStatus,
}
py_eq!(ProjectIRSemanticEquivalenceAssessment; dimensions, status);
impl ProjectIRSemanticEquivalenceAssessment {
    /// py: line 2075
    pub fn __post_init__(&self) {
        if Arc::ptr_eq(&self.left, &self.right) {
            panic!("ValueError: Semantic assessment requires distinct fragments.");
        }
        if self.dimensions.len() != ProjectIRSemanticDimension::ALL.len()
            || self
                .dimensions
                .iter()
                .zip(ProjectIRSemanticDimension::ALL)
                .any(|(item, dimension)| item.dimension != *dimension)
        {
            panic!("ValueError: Semantic assessment requires every canonical dimension.");
        }
        if self.status != equivalence_status(&self.dimensions) {
            panic!("ValueError: Semantic-equivalence status disagrees with evidence.");
        }
    }
}

str_enum!(
    /// py: `_project/project_ir_verification.py:2105`
    ProjectIRRewriteReadinessStatus {
        Admissible = "admissible",
        Blocked = "blocked",
    }
);

/// py: `_project/project_ir_verification.py:2113`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRRewriteReadiness {
    pub assessment: Arc<ProjectIRSemanticEquivalenceAssessment>,
    pub status: ProjectIRRewriteReadinessStatus,
    pub blockers: Vec<ProjectIRSemanticDimension>,
}

/// The blockers and readiness an assessment implies (py: lines 2127 and 2452).
fn readiness_of(
    assessment: &ProjectIRSemanticEquivalenceAssessment,
) -> (
    Vec<ProjectIRSemanticDimension>,
    ProjectIRRewriteReadinessStatus,
) {
    let blockers: Vec<_> = assessment
        .dimensions
        .iter()
        .filter(|evidence| evidence.status != ProjectIRSemanticDimensionStatus::Evidenced)
        .map(|evidence| evidence.dimension)
        .collect();
    let status = if blockers.is_empty()
        && assessment.status == ProjectIRSemanticEquivalenceStatus::RewriteEquivalenceProven
    {
        ProjectIRRewriteReadinessStatus::Admissible
    } else {
        ProjectIRRewriteReadinessStatus::Blocked
    };
    (blockers, status)
}

impl ProjectIRRewriteReadiness {
    /// py: line 2120
    pub fn __post_init__(&self) {
        if (self.blockers.clone(), self.status) != readiness_of(&self.assessment) {
            panic!("ValueError: Rewrite readiness disagrees with semantic evidence.");
        }
    }
}

/// py: `_project/project_ir_verification.py:2141`
pub fn _analysis_dependencies(kind: ProjectIRAnalysisKind) -> Vec<ProjectIRChangeDomain> {
    use ProjectIRChangeDomain as D;
    match kind {
        ProjectIRAnalysisKind::ReverseUseIndex
        | ProjectIRAnalysisKind::TopologicalOrder
        | ProjectIRAnalysisKind::Reachability => vec![D::Topology],
        ProjectIRAnalysisKind::SemanticEquivalenceCandidates => vec![
            D::Topology,
            D::OperatorSemantics,
            D::OutputSemantics,
            D::Properties,
            D::Effects,
            D::EvaluationContext,
            D::Provenance,
        ],
    }
}

/// `(invalidated, preserved)` for the changed domains.
fn invalidation_of(
    changed_domains: &[ProjectIRChangeDomain],
) -> (Vec<ProjectIRAnalysisKind>, Vec<ProjectIRAnalysisKind>) {
    ProjectIRAnalysisKind::ALL
        .iter()
        .copied()
        .partition(|kind| {
            _analysis_dependencies(*kind)
                .iter()
                .any(|domain| changed_domains.contains(domain))
        })
}

/// py: `_project/project_ir_verification.py:2162`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRAnalysisInvalidation {
    pub changed_domains: Vec<ProjectIRChangeDomain>,
    pub invalidated: Vec<ProjectIRAnalysisKind>,
    pub preserved: Vec<ProjectIRAnalysisKind>,
    pub verification: ProjectIRVerificationRequirement,
}
impl ProjectIRAnalysisInvalidation {
    /// py: line 2173
    pub fn __post_init__(&self) {
        let domains = &self.changed_domains;
        let unique: std::collections::HashSet<_> = domains.iter().collect();
        if domains.is_empty()
            || unique.len() != domains.len()
            || domains
                .windows(2)
                .any(|pair| pair[0].index() > pair[1].index())
        {
            panic!("ValueError: Changed domains must be explicit, unique, and canonical.");
        }
        if (self.invalidated.clone(), self.preserved.clone()) != invalidation_of(domains) {
            panic!("ValueError: Analysis invalidation disagrees with dependencies.");
        }
    }
}

/// py: `_project/project_ir_verification.py:2205`
pub fn assess_project_ir_analysis_invalidation(
    changed_domains: &[ProjectIRChangeDomain],
) -> Arc<ProjectIRAnalysisInvalidation> {
    let (invalidated, preserved) = invalidation_of(changed_domains);
    let value = ProjectIRAnalysisInvalidation {
        changed_domains: changed_domains.to_vec(),
        invalidated,
        preserved,
        verification: ProjectIRVerificationRequirement::RerunRequired,
    };
    value.__post_init__();
    Arc::new(value)
}

/// py: `_project/project_ir_verification.py:2224`
pub fn _derive_reverse_uses(
    stage: &ProjectIREvaluationContextStage,
) -> Vec<Arc<ProjectIRReverseUseEntry>> {
    let structural = &stage.project_plan.structural_stage;
    structural
        .outputs
        .iter()
        .map(|output| {
            let entry = ProjectIRReverseUseEntry {
                output: output.clone(),
                uses: structural
                    .uses
                    .iter()
                    .filter(|use_| Arc::ptr_eq(use_.output(), output))
                    .cloned()
                    .collect(),
            };
            entry.__post_init__();
            Arc::new(entry)
        })
        .collect()
}

/// py: `_project/project_ir_verification.py:2237`
pub fn _derive_reachability(
    structural: &ProjectIRStructuralStage,
) -> Vec<Arc<ProjectIRReachabilityEntry>> {
    let Some(successors) = _graph_successors(structural) else {
        panic!("ValueError: Verified structural endpoints are required for reachability.");
    };
    (0..structural.nodes.len())
        .map(|source| {
            let mut reachable = vec![false; structural.nodes.len()];
            let mut pending: std::collections::VecDeque<usize> =
                successors[source].iter().copied().collect();
            while let Some(current) = pending.pop_front() {
                if reachable[current] {
                    continue;
                }
                reachable[current] = true;
                pending.extend(successors[current].iter().copied());
            }
            let entry = ProjectIRReachabilityEntry {
                source: structural.nodes[source].clone(),
                reachable: structural
                    .nodes
                    .iter()
                    .zip(&reachable)
                    .filter(|(_, reached)| **reached)
                    .map(|(node, _)| node.clone())
                    .collect(),
            };
            entry.__post_init__();
            Arc::new(entry)
        })
        .collect()
}

/// py: `_project/project_ir_verification.py:2266`
pub fn _final_root_shape(
    fragment: &ProjectIRConcreteSingleRelationFragment,
) -> Arc<crate::_project::project_ir_properties::ProjectIRRowShape> {
    match &fragment.root_relation_output.row_shape {
        ProjectIRCurrentRowShape::ProjectIRRowShape(shape) => shape.clone(),
        ProjectIRCurrentRowShape::ProjectIRStageRowShape(_) => {
            panic!("ValueError: Concrete root requires a final semantic row shape.")
        }
    }
}

/// py: `_project/project_ir_verification.py:2275`
pub fn _schema_signature(
    fragment: &ProjectIRConcreteSingleRelationFragment,
) -> Vec<(
    String,
    Arc<crate::_project::model::ProjectResolvedType>,
    crate::_project::model::ProjectRowFieldNullability,
    crate::_project::model::ProjectRowResultRole,
)> {
    _final_root_shape(fragment)
        .fields
        .iter()
        .map(|field| {
            let evidence = &field.evidence;
            (
                evidence.name.clone(),
                evidence.resolved_type.clone(),
                evidence.nullability,
                evidence.result_role,
            )
        })
        .collect()
}

/// py: `_project/project_ir_verification.py:2289`; `kind` is `type(property_) is property_type`.
pub fn _root_properties(
    fragment: &ProjectIRConcreteSingleRelationFragment,
    kind: fn(&ProjectIRProvidedProperty) -> bool,
) -> Vec<ProjectIRProvidedProperty> {
    let root = Arc::as_ptr(&fragment.root_relation_output).cast::<()>();
    fragment
        .property_stage
        .provided
        .iter()
        .filter(|property_| kind(property_) && property_.output().addr() == root)
        .cloned()
        .collect()
}

/// py: `_project/project_ir_verification.py:2301`
pub fn _dimension_statuses(
    left: &ProjectIRConcreteSingleRelationFragment,
    right: &ProjectIRConcreteSingleRelationFragment,
) -> Vec<Arc<ProjectIRSemanticDimensionAssessment>> {
    use ProjectIRProvidedProperty as P;
    use ProjectIRSemanticDimensionStatus as D;
    let schema = if _schema_signature(left) == _schema_signature(right) {
        D::Evidenced
    } else {
        D::Incompatible
    };
    let bag_of = |f| _root_properties(f, |p| matches!(p, P::ProjectIRProvidedBagMultiplicity(_)));
    let bag = if bag_of(left).len() == 1 && bag_of(right).len() == 1 {
        D::Evidenced
    } else {
        D::Incompatible
    };
    let bound = |f| -> Vec<i64> {
        _root_properties(f, |p| {
            matches!(p, P::ProjectIRProvidedCardinalityUpperBound(_))
        })
        .iter()
        .filter_map(|p| match p {
            P::ProjectIRProvidedCardinalityUpperBound(p) => Some(p.upper_bound),
            _ => None,
        })
        .collect()
    };
    let (left_bound, right_bound) = (bound(left), bound(right));
    let cardinality = if left_bound.is_empty() && right_bound.is_empty() {
        D::NotProven
    } else if left_bound.len() == 1 && right_bound.len() == 1 && left_bound[0] == right_bound[0] {
        D::Evidenced
    } else {
        D::Incompatible
    };
    let order = |f| -> Vec<Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::OrderItem>>> {
        _root_properties(f, |p| matches!(p, P::ProjectIRProvidedRelationOrdering(_)))
            .iter()
            .filter_map(|p| match p {
                P::ProjectIRProvidedRelationOrdering(p) => Some(p.items.clone()),
                _ => None,
            })
            .collect()
    };
    let (left_order, right_order) = (order(left), order(right));
    let ordering = if left_order.is_empty() && right_order.is_empty() {
        D::NotProven
    } else if left_order.len() == 1 && right_order.len() == 1 && left_order[0] == right_order[0] {
        D::Evidenced
    } else {
        D::Incompatible
    };
    let (left_effects, right_effects) =
        (&left.property_stage.effects, &right.property_stage.effects);
    let axes =
        |effects: &Vec<Arc<crate::_project::project_ir_properties::ProjectIREffectEvidence>>| {
            effects
                .iter()
                .map(|e| (e.determinism, e.error_behavior, e.side_effects))
                .collect::<Vec<_>>()
        };
    let effects = if axes(left_effects) != axes(right_effects) {
        D::Incompatible
    } else if left_effects.iter().any(|e| {
        e.determinism == ProjectIRDeterminismEvidence::Unknown
            || e.error_behavior == ProjectIRErrorBehaviorEvidence::Unknown
            || e.side_effects == ProjectIRSideEffectEvidence::Unknown
    }) {
        D::NotProven
    } else {
        D::Evidenced
    };
    let counts =
        |effects: &Vec<Arc<crate::_project::project_ir_properties::ProjectIREffectEvidence>>| {
            effects
                .iter()
                .map(|e| e.evaluation_count)
                .collect::<Vec<_>>()
        };
    let (left_counts, right_counts) = (counts(left_effects), counts(right_effects));
    let evaluation_count = if left_counts != right_counts {
        D::Incompatible
    } else if left_counts.contains(&ProjectIREvaluationCountEvidence::Unknown) {
        D::NotProven
    } else {
        D::Evidenced
    };
    let policies = |f: &ProjectIRConcreteSingleRelationFragment| {
        f.property_stage
            .provided
            .iter()
            .filter_map(|p| match p {
                P::ProjectIRProvidedEvaluationPolicy(p) => Some(p.policy.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let policy = if policies(left) == policies(right) {
        D::Evidenced
    } else {
        D::Incompatible
    };
    let statuses = [
        schema,
        D::NotProven,
        bag,
        D::NotProven,
        cardinality,
        ordering,
        effects,
        evaluation_count,
        policy,
        D::NotProven,
        D::NotProven,
    ];
    ProjectIRSemanticDimension::ALL
        .iter()
        .zip(statuses)
        .map(|(dimension, status)| {
            Arc::new(ProjectIRSemanticDimensionAssessment {
                dimension: *dimension,
                status,
            })
        })
        .collect()
}

/// py: `_project/project_ir_verification.py:2416`
pub fn _derive_equivalence_assessments(
    stage: &ProjectIREvaluationContextStage,
) -> Vec<Arc<ProjectIRSemanticEquivalenceAssessment>> {
    let fragments = stage.project_plan.concrete_fragments();
    let mut assessments = Vec::new();
    for (left_index, left) in fragments.iter().enumerate() {
        for right in &fragments[left_index + 1..] {
            let dimensions = _dimension_statuses(left, right);
            let assessment = ProjectIRSemanticEquivalenceAssessment {
                left: left.clone(),
                right: right.clone(),
                status: equivalence_status(&dimensions),
                dimensions,
            };
            assessment.__post_init__();
            assessments.push(Arc::new(assessment));
        }
    }
    assessments
}

/// py: `_project/project_ir_verification.py:2448`
pub fn _rewrite_readiness(
    assessment: &Arc<ProjectIRSemanticEquivalenceAssessment>,
) -> Arc<ProjectIRRewriteReadiness> {
    let (blockers, status) = readiness_of(assessment);
    let value = ProjectIRRewriteReadiness {
        assessment: assessment.clone(),
        status,
        blockers,
    };
    value.__post_init__();
    Arc::new(value)
}

/// py: `_project/project_ir_verification.py:2469`
pub fn _reverse_uses_match(
    actual: &[Arc<ProjectIRReverseUseEntry>],
    expected: &[Arc<ProjectIRReverseUseEntry>],
) -> bool {
    _same_objects(actual, expected, |item, expected_item| {
        Arc::ptr_eq(&item.output, &expected_item.output)
            && _same_objects(&item.uses, &expected_item.uses, |a, b| a.is(b))
    })
}

/// py: `_project/project_ir_verification.py:2483`
pub fn _reachability_matches(
    actual: &[Arc<ProjectIRReachabilityEntry>],
    expected: &[Arc<ProjectIRReachabilityEntry>],
) -> bool {
    _same_objects(actual, expected, |item, expected_item| {
        Arc::ptr_eq(&item.source, &expected_item.source)
            && _same_objects(&item.reachable, &expected_item.reachable, Arc::ptr_eq)
    })
}

/// py: `_project/project_ir_verification.py:2497`
pub fn _equivalence_matches(
    actual: &[Arc<ProjectIRSemanticEquivalenceAssessment>],
    expected: &[Arc<ProjectIRSemanticEquivalenceAssessment>],
) -> bool {
    _same_objects(actual, expected, |item, expected_item| {
        Arc::ptr_eq(&item.left, &expected_item.left)
            && Arc::ptr_eq(&item.right, &expected_item.right)
            && item.dimensions == expected_item.dimensions
            && item.status == expected_item.status
    })
}

/// py: `_project/project_ir_verification.py:2511`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRAnalysisBundle {
    pub verification: Arc<ProjectIRVerificationResult>,
    pub reverse_uses: Vec<Arc<ProjectIRReverseUseEntry>>,
    pub topological_order: Vec<Arc<ProjectIRPlanNodeOccurrence>>,
    pub reachability: Vec<Arc<ProjectIRReachabilityEntry>>,
    pub equivalence_assessments: Vec<Arc<ProjectIRSemanticEquivalenceAssessment>>,
    pub rewrite_readiness: Vec<Arc<ProjectIRRewriteReadiness>>,
}
impl ProjectIRAnalysisBundle {
    /// py: line 2521
    pub fn __post_init__(&self) {
        if !self.verification.verified() || !self.verification.issues.is_empty() {
            panic!("ValueError: Analyses require a freshly verified exact stage.");
        }
        let stage = &self.verification.stage;
        let structural = &stage.project_plan.structural_stage;
        let fresh_order = _fresh_topological_order(structural).unwrap_or_default();
        if !_reverse_uses_match(&self.reverse_uses, &_derive_reverse_uses(stage))
            || !_same_objects(&self.topological_order, &fresh_order, Arc::ptr_eq)
            || !_reachability_matches(&self.reachability, &_derive_reachability(structural))
            || !_equivalence_matches(
                &self.equivalence_assessments,
                &_derive_equivalence_assessments(stage),
            )
            || self.rewrite_readiness.len() != self.equivalence_assessments.len()
            || self
                .rewrite_readiness
                .iter()
                .zip(&self.equivalence_assessments)
                .any(|(readiness, assessment)| !Arc::ptr_eq(&readiness.assessment, assessment))
        {
            panic!("ValueError: Analysis bundle must retain fresh canonical products.");
        }
    }
    pub fn stage(&self) -> Arc<ProjectIREvaluationContextStage> {
        self.verification.stage.clone()
    }
}

/// py: `_project/project_ir_verification.py:2567`
pub fn derive_project_ir_topological_order(
    verification: &ProjectIRVerificationResult,
) -> Vec<Arc<ProjectIRPlanNodeOccurrence>> {
    if !verification.verified() {
        panic!("ValueError: Only a VERIFIED exact stage may produce analyses.");
    }
    let plan = &verification.stage.project_plan;
    let Some(topological) = _fresh_topological_order(&plan.structural_stage) else {
        panic!("ValueError: Verified ordinary Project IR must remain acyclic.");
    };
    for fragment in plan.concrete_fragments() {
        _final_root_shape(&fragment);
    }
    topological
}

/// py: `_project/project_ir_verification.py:2592`
pub fn build_project_ir_analysis_bundle(
    verification: &Arc<ProjectIRVerificationResult>,
) -> Arc<ProjectIRAnalysisBundle> {
    let topological = derive_project_ir_topological_order(verification);
    let stage = &verification.stage;
    let equivalence = _derive_equivalence_assessments(stage);
    let bundle = ProjectIRAnalysisBundle {
        verification: verification.clone(),
        reverse_uses: _derive_reverse_uses(stage),
        topological_order: topological,
        reachability: _derive_reachability(&stage.project_plan.structural_stage),
        rewrite_readiness: equivalence.iter().map(_rewrite_readiness).collect(),
        equivalence_assessments: equivalence,
    };
    bundle.__post_init__();
    Arc::new(bundle)
}
