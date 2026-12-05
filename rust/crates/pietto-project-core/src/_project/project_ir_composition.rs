//! Mirror of `pietto._project.project_ir_composition` (`src/pietto/_project/project_ir_composition.py`, 523 lines; Pietto 191f0eed).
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

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::Ast;

use crate::_project::model::{ProjectDeclarationOccurrenceIdentity, ProjectSymbolKind};
use crate::_project::module_attribution::{
    ProjectModuleAttributionFactSet, ProjectModuleDependencyKind,
    ProjectModuleReferenceOccurrenceIdentity, ProjectModuleReferenceRole,
};
use crate::_project::module_semantic_fact_preservation::{
    ProjectModuleFactOccurrenceRole, ProjectModuleSemanticFactSet,
};
use crate::_project::project_ir::{
    _declaration_identity, ProjectIRInputSlotOccurrence, ProjectIRInputSlotRef,
    ProjectIRPlanNodeOccurrence, ProjectIRResolvedRelationAnchor, ProjectIRStructuralStage,
    ProjectIRStructuralUseOccurrence, ProjectIRUseAnchor, ProjectIRUseOccurrence, ProjectIRUseRef,
    py_eq,
};
use crate::_project::project_ir_construction::{
    ProjectIRAllocationState, ProjectIRConcreteSingleRelationFragment,
    ProjectIRNonConcreteSingleRelationFragment, ProjectIRSingleRelationFragment,
    build_project_ir_single_relation_fragment,
};
use crate::_project::project_ir_operators::{
    ProjectIRLogicalOperatorKind, ProjectIRRowShapeCompatibility,
    ProjectIRRowShapeCompatibilityStatus,
};
use crate::_project::project_ir_properties::{
    ProjectIRCurrentOutput, ProjectIRCurrentRowShape, ProjectIRProvidedOutputShape,
    ProjectIRProvidedProperty, ProjectIRRelationRowOutput, ProjectIRRequiredRowShape,
    ProjectIRStageRowCheckpointKind,
};

/// py: `_project/project_ir_composition.py:64`
pub fn _relation_input_node(
    fragment: &ProjectIRConcreteSingleRelationFragment,
) -> Arc<ProjectIRPlanNodeOccurrence> {
    let matches: Vec<_> = fragment
        .logical_stage
        .operators
        .iter()
        .filter(|operator| operator.kind == ProjectIRLogicalOperatorKind::RelationInput)
        .map(|operator| operator.node.clone())
        .collect();
    if matches.len() != 1 {
        panic!("ValueError: Concrete consumer requires one Relation Input node.");
    }
    matches[0].clone()
}

/// py: `_project/project_ir_composition.py:77`
pub fn _relation_input_output(
    fragment: &ProjectIRConcreteSingleRelationFragment,
) -> Arc<ProjectIRRelationRowOutput> {
    let input_node = _relation_input_node(fragment);
    let matches: Vec<_> = fragment
        .property_stage
        .outputs
        .iter()
        .filter_map(|output| match output {
            ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output)
                if Arc::ptr_eq(&output.occurrence.producer, &input_node) =>
            {
                Some(output.clone())
            }
            _ => None,
        })
        .collect();
    if matches.len() != 1 {
        panic!("ValueError: Concrete consumer requires one Relation Input row output.");
    }
    matches[0].clone()
}

/// py: `_project/project_ir_composition.py:92`
pub fn _root_shape_property(
    fragment: &ProjectIRConcreteSingleRelationFragment,
) -> Arc<ProjectIRProvidedOutputShape> {
    let root = Arc::as_ptr(&fragment.root_relation_output).cast::<()>();
    let matches: Vec<_> = fragment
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
        .collect();
    if matches.len() != 1 {
        panic!("ValueError: Producer root requires one exact provided row shape.");
    }
    matches[0].clone()
}

/// py: `_project/project_ir_composition.py:107`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIRCrossRelationEdge {
    pub producer: Arc<ProjectIRConcreteSingleRelationFragment>,
    pub consumer: Arc<ProjectIRConcreteSingleRelationFragment>,
    pub authority: Arc<ProjectIRResolvedRelationAnchor>,
    pub input_slot: Arc<ProjectIRInputSlotOccurrence>,
    pub r#use: Arc<ProjectIRUseOccurrence>,
    pub provided_row_shape: Arc<ProjectIRProvidedOutputShape>,
    pub required_row_shape: Arc<ProjectIRRequiredRowShape>,
    pub compatibility: Arc<ProjectIRRowShapeCompatibility>,
}
impl ProjectIRCrossRelationEdge {
    /// py: line 120
    pub fn __post_init__(&self) {
        let input_node = _relation_input_node(&self.consumer);
        let consumer_facts = self.consumer.semantic_facts();
        let resolution_exact = match &consumer_facts.resolution {
            Some(resolution) => Arc::ptr_eq(&self.authority.resolution, resolution),
            None => false,
        };
        let anchor_exact = matches!(
            &self.r#use.anchor,
            ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(anchor)
                if Arc::ptr_eq(anchor, &self.authority)
        );
        if !resolution_exact
            || self.authority.target != self.producer.subject.anchor.identity
            || self.authority.reference.owner != self.consumer.subject.anchor.identity
            || !Arc::ptr_eq(&self.input_slot.consumer, &input_node)
            || self.input_slot.input_ordinal != 0
            || !Arc::ptr_eq(
                &self.r#use.output,
                &self.producer.root_relation_output.occurrence,
            )
            || !Arc::ptr_eq(&self.r#use.slot, &self.input_slot)
            || self.r#use.role != ProjectModuleFactOccurrenceRole::RelationInput
            || self.r#use.source_order != 0
            || !anchor_exact
        {
            panic!("ValueError: Cross edge must retain exact resolved endpoints.");
        }
        let row_shape_exact = match &self.producer.root_relation_output.row_shape {
            ProjectIRCurrentRowShape::ProjectIRRowShape(shape) => {
                Arc::ptr_eq(&self.required_row_shape.row_shape, shape)
            }
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(_) => false,
        };
        if !Arc::ptr_eq(
            &self.provided_row_shape,
            &_root_shape_property(&self.producer),
        ) || !Arc::ptr_eq(&self.required_row_shape.input_slot, &self.input_slot)
            || !Arc::ptr_eq(&self.required_row_shape.authority, &self.authority)
            || !row_shape_exact
            || !Arc::ptr_eq(&self.compatibility.provided, &self.provided_row_shape)
            || !Arc::ptr_eq(&self.compatibility.required, &self.required_row_shape)
            || self.compatibility.status != ProjectIRRowShapeCompatibilityStatus::Satisfied
        {
            panic!("ValueError: Cross edge must retain exact row compatibility authority.");
        }
        let input_output = _relation_input_output(&self.consumer);
        let producer_state = &self.producer.semantic_facts().state;
        let input_exact = match &input_output.row_shape {
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape) => {
                shape.checkpoint.kind == ProjectIRStageRowCheckpointKind::Input
                    && Arc::ptr_eq(&shape.checkpoint.state, producer_state)
            }
            ProjectIRCurrentRowShape::ProjectIRRowShape(_) => false,
        };
        let consumer_input_exact = consumer_facts
            .input_state
            .as_ref()
            .is_some_and(|state| Arc::ptr_eq(state, producer_state));
        if !input_exact || !consumer_input_exact {
            panic!("ValueError: Consumer INPUT must reuse the producer final row state.");
        }
    }
}

/// py: `_project/project_ir_composition.py:178`; items are compared by identity (`is`).
pub fn _same_objects<T>(actual: &[T], expected: &[T], is: impl Fn(&T, &T) -> bool) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(item, expected_item)| is(item, expected_item))
}

/// py: `_project/project_ir_composition.py:185`
pub fn _require_acyclic(structural: &ProjectIRStructuralStage) {
    let mut indegree: HashMap<&Arc<ProjectIRPlanNodeOccurrence>, usize> =
        structural.nodes.iter().map(|node| (node, 0)).collect();
    let mut successors: HashMap<
        &Arc<ProjectIRPlanNodeOccurrence>,
        Vec<&Arc<ProjectIRPlanNodeOccurrence>>,
    > = structural
        .nodes
        .iter()
        .map(|node| (node, Vec::new()))
        .collect();
    for use_ in &structural.uses {
        let producer = &use_.output().producer;
        let consumer = &use_.slot().consumer;
        successors
            .get_mut(producer)
            .expect("KeyError: a use's producer is a stage node")
            .push(consumer);
        *indegree
            .get_mut(consumer)
            .expect("KeyError: a use's consumer is a stage node") += 1;
    }
    let mut ready: VecDeque<&Arc<ProjectIRPlanNodeOccurrence>> = structural
        .nodes
        .iter()
        .filter(|node| indegree[node] == 0)
        .collect();
    let mut visited = 0;
    while let Some(node) = ready.pop_front() {
        visited += 1;
        for consumer in successors[node].clone() {
            let count = indegree
                .get_mut(consumer)
                .expect("a successor is a stage node");
            *count -= 1;
            if *count == 0 {
                ready.push_back(consumer);
            }
        }
    }
    if visited != structural.nodes.len() {
        panic!("ValueError: Project IR actual-use graph must be acyclic.");
    }
}

/// py: `_project/project_ir_composition.py:207`; `semantic_facts` and `attribution` are
/// `compare=False`.
#[derive(Clone)]
pub struct ProjectIRProjectPlan {
    pub semantic_facts: Arc<ProjectModuleSemanticFactSet>,
    pub attribution: Arc<ProjectModuleAttributionFactSet>,
    pub starting_allocation: Arc<ProjectIRAllocationState>,
    pub ending_allocation: Arc<ProjectIRAllocationState>,
    pub fragments: Vec<ProjectIRSingleRelationFragment>,
    pub structural_stage: Arc<ProjectIRStructuralStage>,
    pub cross_relation_edges: Vec<Arc<ProjectIRCrossRelationEdge>>,
}
py_eq!(ProjectIRProjectPlan; starting_allocation, ending_allocation, fragments, structural_stage,
    cross_relation_edges);
impl ProjectIRProjectPlan {
    /// py: line 228
    pub fn __post_init__(&self) {
        if !Arc::ptr_eq(
            &self.attribution._authority.semantic_facts,
            &self.semantic_facts,
        ) {
            panic!("ValueError: Project plan requires exact attribution root authority.");
        }
        if !Arc::ptr_eq(
            &self.starting_allocation.scope,
            &self.ending_allocation.scope,
        ) || !Arc::ptr_eq(
            &self.structural_stage.scope,
            &self.starting_allocation.scope,
        ) {
            panic!("ValueError: Project plan requires one exact allocation scope.");
        }
        let canonical_facts: Vec<_> = self
            .semantic_facts
            .environments
            .iter()
            .flat_map(|environment| environment.relation_facts.iter())
            .collect();
        if self.fragments.len() != canonical_facts.len()
            || self
                .fragments
                .iter()
                .zip(&canonical_facts)
                .any(|(fragment, fact)| !Arc::ptr_eq(&fragment.semantic_facts(), fact))
        {
            panic!("ValueError: Project fragments must retain canonical semantic order.");
        }
        let stages: Vec<_> = self
            .fragments
            .iter()
            .map(|fragment| fragment.structural_stage())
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
                self.cross_relation_edges
                    .iter()
                    .map(|edge| edge.input_slot.clone()),
            )
            .collect();
        let expected_uses: Vec<_> = stages
            .iter()
            .flat_map(|s| s.uses.iter().cloned())
            .chain(self.cross_relation_edges.iter().map(|edge| {
                ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(edge.r#use.clone())
            }))
            .collect();
        let expected_subjects: Vec<_> = stages
            .iter()
            .flat_map(|s| s.subjects.iter().cloned())
            .collect();
        let structural = &self.structural_stage;
        if !(_same_objects(&structural.nodes, &expected_nodes, Arc::ptr_eq)
            && _same_objects(&structural.outputs, &expected_outputs, Arc::ptr_eq)
            && _same_objects(&structural.input_slots, &expected_slots, Arc::ptr_eq)
            && _same_objects(&structural.uses, &expected_uses, |a, b| a.is(b))
            && _same_objects(&structural.subjects, &expected_subjects, |a, b| a.is(b)))
        {
            panic!("ValueError: Project structure must reuse exact fragment and edge objects.");
        }
        let expected_consumers: Vec<_> = self
            .fragments
            .iter()
            .filter_map(|fragment| match fragment {
                ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(
                    fragment,
                ) if derived_consumer(fragment) => Some(fragment),
                _ => None,
            })
            .collect();
        if expected_consumers.len() != self.cross_relation_edges.len()
            || self
                .cross_relation_edges
                .iter()
                .zip(&expected_consumers)
                .any(|(edge, consumer)| !Arc::ptr_eq(&edge.consumer, consumer))
        {
            panic!("ValueError: Cross edges must retain canonical concrete-consumer order.");
        }
        _require_acyclic(structural);
    }
    pub fn concrete_fragments(&self) -> Vec<Arc<ProjectIRConcreteSingleRelationFragment>> {
        self.fragments
            .iter()
            .filter_map(|fragment| match fragment {
                ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(
                    fragment,
                ) => Some(fragment.clone()),
                _ => None,
            })
            .collect()
    }
    pub fn non_concrete_fragments(&self) -> Vec<Arc<ProjectIRNonConcreteSingleRelationFragment>> {
        self.fragments
            .iter()
            .filter_map(|fragment| match fragment {
                ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(
                    fragment,
                ) => Some(fragment.clone()),
                _ => None,
            })
            .collect()
    }
}

/// A concrete TABLE or QUERY fragment: the consumers of a cross-relation edge.
fn derived_consumer(fragment: &ProjectIRConcreteSingleRelationFragment) -> bool {
    matches!(
        fragment.semantic_facts().owner.identity.declaration_kind,
        ProjectSymbolKind::Table | ProjectSymbolKind::Query
    )
}

/// py: `_project/project_ir_composition.py:363`
pub fn _exact_relation_authority(
    consumer: &ProjectIRConcreteSingleRelationFragment,
    attribution: &ProjectModuleAttributionFactSet,
) -> Arc<ProjectIRResolvedRelationAnchor> {
    let semantic = consumer.semantic_facts();
    let Some(resolution) = &semantic.resolution else {
        panic!("ValueError: Concrete derived consumer requires exact resolution.");
    };
    let reference = Arc::new(ProjectModuleReferenceOccurrenceIdentity {
        owner: consumer.subject.anchor.identity.clone(),
        role: ProjectModuleReferenceRole::RelationFrom,
        member_position: 0,
    });
    reference.__post_init__();
    let target = _declaration_identity(&resolution.target_symbol.target_occurrence);
    let dependencies = attribution.find_reference_dependencies(&reference);
    let matches: Vec<_> = dependencies
        .iter()
        .filter(|dependency| {
            dependency.kind == ProjectModuleDependencyKind::RelationReference
                && dependency.target_declaration.as_ref() == Some(&target)
        })
        .collect();
    if dependencies.len() != 1 || matches.len() != 1 {
        panic!("ValueError: Concrete consumer requires one exact relation dependency.");
    }
    ProjectIRResolvedRelationAnchor::new(resolution.clone(), matches[0].clone())
}

/// py: `_project/project_ir_composition.py:392`
pub fn build_project_ir_project_plan(
    ast: &Ast,
    semantic_facts: &Arc<ProjectModuleSemanticFactSet>,
    attribution: &Arc<ProjectModuleAttributionFactSet>,
    allocation: &Arc<ProjectIRAllocationState>,
) -> Arc<ProjectIRProjectPlan> {
    if !Arc::ptr_eq(&attribution._authority.semantic_facts, semantic_facts) {
        panic!("ValueError: Project composition requires exact attribution authority.");
    }
    let scope = &allocation.scope;
    let mut fragments: Vec<ProjectIRSingleRelationFragment> = Vec::new();
    let mut current_allocation = allocation.clone();
    for semantic in semantic_facts
        .environments
        .iter()
        .flat_map(|environment| environment.relation_facts.iter())
    {
        let fragment = build_project_ir_single_relation_fragment(
            ast,
            semantic,
            attribution,
            &current_allocation,
        );
        current_allocation = fragment.ending_allocation();
        fragments.push(fragment);
    }
    let mut fragments_by_identity: IndexMap<
        Arc<ProjectDeclarationOccurrenceIdentity>,
        &ProjectIRSingleRelationFragment,
    > = IndexMap::new();
    for fragment in &fragments {
        let identity = fragment.subject_anchor().identity.clone();
        if fragments_by_identity.contains_key(&identity) {
            panic!("ValueError: Project relation subjects must be occurrence-unique.");
        }
        fragments_by_identity.insert(identity, fragment);
    }

    let mut edges: Vec<Arc<ProjectIRCrossRelationEdge>> = Vec::new();
    for fragment in &fragments {
        let ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(fragment) =
            fragment
        else {
            continue;
        };
        if !derived_consumer(fragment) {
            continue;
        }
        let authority = _exact_relation_authority(fragment, attribution);
        let Some(ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(
            producer,
        )) = fragments_by_identity.get(&authority.target).copied()
        else {
            panic!("ValueError: Concrete consumer requires one concrete producer fragment.");
        };
        let input_node = _relation_input_node(fragment);
        let edge_position = edges.len() as i64;
        let slot = ProjectIRInputSlotOccurrence::new(
            ProjectIRInputSlotRef::new(
                scope,
                current_allocation.next_input_slot_position + edge_position,
            ),
            input_node,
            0,
        );
        let use_ = ProjectIRUseOccurrence::new(
            ProjectIRUseRef::new(scope, current_allocation.next_use_position + edge_position),
            producer.root_relation_output.occurrence.clone(),
            slot.clone(),
            ProjectModuleFactOccurrenceRole::RelationInput,
            0,
            ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(authority.clone()),
        );
        let ProjectIRCurrentRowShape::ProjectIRRowShape(producer_shape) =
            &producer.root_relation_output.row_shape
        else {
            panic!("ValueError: Cross relation producer requires final semantic row shape.");
        };
        let provided = _root_shape_property(producer);
        let required =
            ProjectIRRequiredRowShape::new(slot.clone(), producer_shape.clone(), authority.clone());
        let compatibility = ProjectIRRowShapeCompatibility::new(provided.clone(), required.clone());
        let edge = ProjectIRCrossRelationEdge {
            producer: producer.clone(),
            consumer: fragment.clone(),
            authority,
            input_slot: slot,
            r#use: use_,
            provided_row_shape: provided,
            required_row_shape: required,
            compatibility,
        };
        edge.__post_init__();
        edges.push(Arc::new(edge));
    }

    let edge_count = edges.len() as i64;
    let ending_allocation = ProjectIRAllocationState::new(
        scope.clone(),
        current_allocation.next_plan_node_position,
        current_allocation.next_output_value_position,
        current_allocation.next_input_slot_position + edge_count,
        current_allocation.next_use_position + edge_count,
    );
    let stages: Vec<_> = fragments
        .iter()
        .map(|fragment| fragment.structural_stage())
        .collect();
    let structural = ProjectIRStructuralStage::new(
        scope.clone(),
        stages
            .iter()
            .flat_map(|s| s.nodes.iter().cloned())
            .collect(),
        stages
            .iter()
            .flat_map(|s| s.outputs.iter().cloned())
            .collect(),
        stages
            .iter()
            .flat_map(|s| s.input_slots.iter().cloned())
            .chain(edges.iter().map(|edge| edge.input_slot.clone()))
            .collect(),
        stages
            .iter()
            .flat_map(|s| s.uses.iter().cloned())
            .chain(edges.iter().map(|edge| {
                ProjectIRStructuralUseOccurrence::ProjectIRUseOccurrence(edge.r#use.clone())
            }))
            .collect(),
        stages
            .iter()
            .flat_map(|s| s.subjects.iter().cloned())
            .collect(),
    );
    let plan = ProjectIRProjectPlan {
        semantic_facts: semantic_facts.clone(),
        attribution: attribution.clone(),
        starting_allocation: allocation.clone(),
        ending_allocation,
        fragments,
        structural_stage: structural,
        cross_relation_edges: edges,
    };
    plan.__post_init__();
    Arc::new(plan)
}
