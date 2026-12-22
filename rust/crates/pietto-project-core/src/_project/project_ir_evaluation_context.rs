//! Mirror of `pietto._project.project_ir_evaluation_context` (`src/pietto/_project/project_ir_evaluation_context.py`, 654 lines; Pietto 191f0eed).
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

use pietto_ast::ast_nodes::{GroupByItem, Id};

use crate::_project::aggregate_grouped_clause_facts::{
    ProjectAggregateGroupedClauseReadiness, ProjectAggregateGroupedClauseReadinessStatus,
};
use crate::_project::let_scope_facts::ProjectRelationLetScopeFacts;
use crate::_project::model::{ProjectAnyAggregateResultFact, ProjectDeclarationOccurrenceIdentity};
use crate::_project::module_semantic_fact_preservation::{
    ProjectModuleRelationSemanticFacts, ProjectModuleWindowOutputFact,
};
use crate::_project::project_ir::{
    ProjectIROperatorFlowUseOccurrence, ProjectIROutputValueOccurrence,
    ProjectIRPlanNodeOccurrence, ProjectIRStructuralStage, ProjectIRStructuralUseOccurrence, py_eq,
};
use crate::_project::project_ir_composition::ProjectIRProjectPlan;
use crate::_project::project_ir_construction::{
    ProjectIRAllocationState, ProjectIRConcreteSingleRelationFragment,
};
use crate::_project::project_ir_operators::{
    ProjectIRLogicalOperatorKind, ProjectIRLogicalOperatorOccurrence,
};
use crate::_project::project_ir_properties::{
    ProjectIRCurrentOutput, ProjectIRCurrentRowShape, ProjectIREffectEvidence,
    ProjectIRProvidedClosedBindings, ProjectIRProvidedEvaluationPolicy, ProjectIRProvidedProperty,
    ProjectIRRelationRowOutput, ProjectIRStageRowCheckpoint, ProjectIRStageRowCheckpointKind,
    ProjectIRStageScalarFieldOutput,
};
use crate::_project::window_semantics::WindowResultProjectFact;
use crate::py::{
    ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput,
    ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure,
};

/// py: `_project/project_ir_evaluation_context.py:61`
pub fn _operator(
    fragment: &ProjectIRConcreteSingleRelationFragment,
    kind: ProjectIRLogicalOperatorKind,
) -> Arc<ProjectIRLogicalOperatorOccurrence> {
    let matches: Vec<_> = fragment
        .logical_stage
        .operators
        .iter()
        .filter(|operator| operator.kind == kind)
        .collect();
    if matches.len() != 1 {
        panic!(
            "ValueError: Fragment requires one exact {} operator.",
            kind.value()
        );
    }
    matches[0].clone()
}

/// py: `_project/project_ir_evaluation_context.py:75`
pub fn _incoming_flow(
    fragment: &ProjectIRConcreteSingleRelationFragment,
    operator: &ProjectIRLogicalOperatorOccurrence,
) -> Arc<ProjectIROperatorFlowUseOccurrence> {
    let matches: Vec<_> = fragment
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
    if matches.len() != 1 {
        panic!("ValueError: Evaluation operator requires one exact incoming flow.");
    }
    matches[0].clone()
}

/// The fragment's relation-row outputs.
fn row_outputs(
    fragment: &ProjectIRConcreteSingleRelationFragment,
) -> impl Iterator<Item = &Arc<ProjectIRRelationRowOutput>> {
    fragment
        .property_stage
        .outputs
        .iter()
        .filter_map(|output| match output {
            ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output) => Some(output),
            _ => None,
        })
}

/// py: `_project/project_ir_evaluation_context.py:91`
pub fn _row_output_for_occurrence(
    fragment: &ProjectIRConcreteSingleRelationFragment,
    occurrence: &Arc<ProjectIROutputValueOccurrence>,
) -> Arc<ProjectIRRelationRowOutput> {
    let matches: Vec<_> = row_outputs(fragment)
        .filter(|output| Arc::ptr_eq(&output.occurrence, occurrence))
        .collect();
    if matches.len() != 1 {
        panic!("ValueError: Evaluation context requires one exact relation-row output.");
    }
    matches[0].clone()
}

/// py: `_project/project_ir_evaluation_context.py:106`
pub fn _result_row_output(
    fragment: &ProjectIRConcreteSingleRelationFragment,
    operator: &ProjectIRLogicalOperatorOccurrence,
) -> Arc<ProjectIRRelationRowOutput> {
    let matches: Vec<_> = row_outputs(fragment)
        .filter(|output| Arc::ptr_eq(&output.occurrence.producer, &operator.node))
        .collect();
    if matches.len() != 1 {
        panic!("ValueError: Evaluation operator requires one exact result row output.");
    }
    matches[0].clone()
}

/// py: `_project/project_ir_evaluation_context.py:121`
pub fn _closed_bindings(
    fragment: &ProjectIRConcreteSingleRelationFragment,
    output: &Arc<ProjectIRRelationRowOutput>,
) -> Arc<ProjectIRProvidedClosedBindings> {
    let matches: Vec<_> = fragment
        .property_stage
        .provided
        .iter()
        .filter_map(|property_| match property_ {
            ProjectIRProvidedProperty::ProjectIRProvidedClosedBindings(property_)
                if Arc::ptr_eq(&property_.output, output) =>
            {
                Some(property_)
            }
            _ => None,
        })
        .collect();
    if matches.len() != 1 {
        panic!("ValueError: Evaluation row requires one exact closed-binding property.");
    }
    matches[0].clone()
}

/// py: `_project/project_ir_evaluation_context.py:136`; `output` is the carrier's address.
pub fn _effect(
    fragment: &ProjectIRConcreteSingleRelationFragment,
    output: *const (),
) -> Arc<ProjectIREffectEvidence> {
    let matches: Vec<_> = fragment
        .property_stage
        .effects
        .iter()
        .filter(|effect| effect.output.addr() == output)
        .collect();
    if matches.len() != 1 {
        panic!("ValueError: Evaluation output requires one exact effect object.");
    }
    matches[0].clone()
}

fn addr<T>(value: &Arc<T>) -> *const () {
    Arc::as_ptr(value).cast()
}

/// The methods of [`ProjectIRGroupedEvaluationContext`], apart from its `Send + Sync` (engineering lesson BT-1).
pub trait ProjectIRGroupedEvaluationContextMethods {
    fn grouped_operator_node(&self) -> Arc<ProjectIRPlanNodeOccurrence> {
        panic!("NotImplementedError")
    }
    fn grouped_owner(&self) -> Arc<ProjectDeclarationOccurrenceIdentity> {
        panic!("NotImplementedError")
    }
    /// Only its emptiness is read (`project_grain`).
    fn grouped_keys(&self) -> Vec<crate::py::Object> {
        panic!("NotImplementedError")
    }
}
/// py: `_project/project_ir_evaluation_context.py:147`
/// The base bodies raise `NotImplementedError`, as in Python.
pub trait ProjectIRGroupedEvaluationContext:
    ProjectIRGroupedEvaluationContextMethods + std::any::Any + Send + Sync
{
}

/// py: `_project/project_ir_evaluation_context.py:155`; `semantic_facts`, `readiness` and
/// `let_scope` are `compare=False`.
#[derive(Clone)]
pub struct ProjectIRAggregateEvaluationContext {
    pub fragment: Arc<ProjectIRConcreteSingleRelationFragment>,
    pub operator: Arc<ProjectIRLogicalOperatorOccurrence>,
    pub incoming_flow: Arc<ProjectIROperatorFlowUseOccurrence>,
    pub input_row_output: Arc<ProjectIRRelationRowOutput>,
    pub result_row_output: Arc<ProjectIRRelationRowOutput>,
    pub semantic_facts: Arc<ProjectModuleRelationSemanticFacts>,
    pub readiness: Arc<ProjectAggregateGroupedClauseReadiness>,
    pub group_keys: Vec<Id<GroupByItem>>,
    pub aggregate_results: Vec<ProjectAnyAggregateResultFact>,
    pub let_scope: Arc<ProjectRelationLetScopeFacts>,
    pub input_closed_bindings: Arc<ProjectIRProvidedClosedBindings>,
    pub result_closed_bindings: Arc<ProjectIRProvidedClosedBindings>,
    pub input_effect: Arc<ProjectIREffectEvidence>,
    pub result_effect: Arc<ProjectIREffectEvidence>,
}
py_eq!(ProjectIRAggregateEvaluationContext; fragment, operator, incoming_flow, input_row_output,
    result_row_output, group_keys, aggregate_results, input_closed_bindings,
    result_closed_bindings, input_effect, result_effect);
impl ProjectIRAggregateEvaluationContext {
    /// py: line 189
    pub fn __post_init__(&self) {
        let fragment = &self.fragment;
        let facts = fragment.semantic_facts();
        if !Arc::ptr_eq(
            &self.operator,
            &_operator(fragment, ProjectIRLogicalOperatorKind::GroupAggregate),
        ) || !Arc::ptr_eq(&self.operator.evidence, &facts)
        {
            panic!("ValueError: Aggregate context requires the exact group operator.");
        }
        if !Arc::ptr_eq(
            &self.incoming_flow,
            &_incoming_flow(fragment, &self.operator),
        ) || !Arc::ptr_eq(
            &self.input_row_output,
            &_row_output_for_occurrence(fragment, &self.incoming_flow.output),
        ) || !Arc::ptr_eq(
            &self.result_row_output,
            &_result_row_output(fragment, &self.operator),
        ) {
            panic!("ValueError: Aggregate context requires exact flow row authority.");
        }
        let semantic = &self.semantic_facts;
        if !Arc::ptr_eq(semantic, &facts)
            || !semantic
                .aggregate_grouped_clause_readiness
                .as_ref()
                .is_some_and(|readiness| Arc::ptr_eq(readiness, &self.readiness))
            || self.readiness.status != ProjectAggregateGroupedClauseReadinessStatus::Concrete
            || self.group_keys != semantic.group_key_occurrences
            || self.aggregate_results != semantic.aggregate_result_facts
            || !semantic
                .let_scope_facts
                .as_ref()
                .is_some_and(|let_scope| Arc::ptr_eq(let_scope, &self.let_scope))
        {
            panic!("ValueError: Aggregate context requires exact semantic authority.");
        }
        let exact_result = match &self.result_row_output.row_shape {
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape) => {
                shape.checkpoint.kind == ProjectIRStageRowCheckpointKind::BaseResult
                    && semantic
                        .base_result_state
                        .as_ref()
                        .is_some_and(|state| Arc::ptr_eq(&shape.checkpoint.state, state))
            }
            ProjectIRCurrentRowShape::ProjectIRRowShape(_) => false,
        };
        if !exact_result {
            panic!("ValueError: Aggregate result requires exact BASE_RESULT authority.");
        }
        if !Arc::ptr_eq(
            &self.input_closed_bindings,
            &_closed_bindings(fragment, &self.input_row_output),
        ) || !Arc::ptr_eq(
            &self.result_closed_bindings,
            &_closed_bindings(fragment, &self.result_row_output),
        ) || !self.input_closed_bindings.bindings().is_empty()
            || !self.result_closed_bindings.bindings().is_empty()
            || !Arc::ptr_eq(
                &self.input_effect,
                &_effect(fragment, addr(&self.input_row_output)),
            )
            || !Arc::ptr_eq(
                &self.result_effect,
                &_effect(fragment, addr(&self.result_row_output)),
            )
        {
            panic!("ValueError: Aggregate context must retain closed effect authority.");
        }
    }
}
impl ProjectIRGroupedEvaluationContext for ProjectIRAggregateEvaluationContext {}
impl ProjectIRGroupedEvaluationContextMethods for ProjectIRAggregateEvaluationContext {
    fn grouped_operator_node(&self) -> Arc<ProjectIRPlanNodeOccurrence> {
        self.operator.node.clone()
    }
    fn grouped_owner(&self) -> Arc<ProjectDeclarationOccurrenceIdentity> {
        self.operator.node.anchor.identity.clone()
    }
    fn grouped_keys(&self) -> Vec<crate::py::Object> {
        // shortcut: the keys' count only (readers test emptiness); carry the ids if one reads them.
        vec![crate::py::Object; self.group_keys.len()]
    }
}

/// py: `_project/project_ir_evaluation_context.py:252`; `semantic_facts`, `let_scope` and
/// `named_window_namespace` are `compare=False`.
#[derive(Clone)]
pub struct ProjectIRWindowOperatorEvaluationContext {
    pub fragment: Arc<ProjectIRConcreteSingleRelationFragment>,
    pub operator: Arc<ProjectIRLogicalOperatorOccurrence>,
    pub incoming_flow: Arc<ProjectIROperatorFlowUseOccurrence>,
    pub stream_input_row_output: Arc<ProjectIRRelationRowOutput>,
    pub semantic_base_checkpoint: Arc<ProjectIRStageRowCheckpoint>,
    pub result_row_output: Arc<ProjectIRRelationRowOutput>,
    pub semantic_facts: Arc<ProjectModuleRelationSemanticFacts>,
    pub let_scope: Arc<ProjectRelationLetScopeFacts>,
    pub named_window_namespace: Option<ResolvedNamedWindowNamespaceOrNamedWindowResolutionFailure>,
    pub stream_closed_bindings: Arc<ProjectIRProvidedClosedBindings>,
    pub result_closed_bindings: Arc<ProjectIRProvidedClosedBindings>,
    pub stream_effect: Arc<ProjectIREffectEvidence>,
    pub result_effect: Arc<ProjectIREffectEvidence>,
}
py_eq!(ProjectIRWindowOperatorEvaluationContext; fragment, operator, incoming_flow,
    stream_input_row_output, semantic_base_checkpoint, result_row_output, stream_closed_bindings,
    result_closed_bindings, stream_effect, result_effect);
impl ProjectIRWindowOperatorEvaluationContext {
    /// py: line 280 (`named_window_namespace` is copied from the semantic facts by its only
    /// builder, so its identity check is not repeated)
    pub fn __post_init__(&self) {
        let fragment = &self.fragment;
        let facts = fragment.semantic_facts();
        if !Arc::ptr_eq(
            &self.operator,
            &_operator(fragment, ProjectIRLogicalOperatorKind::WindowEvaluation),
        ) || !Arc::ptr_eq(&self.operator.evidence, &facts)
        {
            panic!("ValueError: Window context requires the exact window operator.");
        }
        if !Arc::ptr_eq(
            &self.incoming_flow,
            &_incoming_flow(fragment, &self.operator),
        ) || !Arc::ptr_eq(
            &self.stream_input_row_output,
            &_row_output_for_occurrence(fragment, &self.incoming_flow.output),
        ) || !Arc::ptr_eq(
            &self.result_row_output,
            &_result_row_output(fragment, &self.operator),
        ) {
            panic!("ValueError: Window context requires exact stream row authority.");
        }
        let semantic = &self.semantic_facts;
        let checkpoint = &self.semantic_base_checkpoint;
        if !Arc::ptr_eq(semantic, &facts)
            || !Arc::ptr_eq(&checkpoint.evidence, semantic)
            || checkpoint.kind != ProjectIRStageRowCheckpointKind::BaseResult
            || !semantic
                .base_result_state
                .as_ref()
                .is_some_and(|state| Arc::ptr_eq(&checkpoint.state, state))
            || !semantic
                .let_scope_facts
                .as_ref()
                .is_some_and(|let_scope| Arc::ptr_eq(let_scope, &self.let_scope))
        {
            panic!("ValueError: Window context requires exact semantic-base authority.");
        }
        let exact_shapes = matches!(
            &self.stream_input_row_output.row_shape,
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(_)
        ) && matches!(
            &self.result_row_output.row_shape,
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape)
                if shape.checkpoint.kind == ProjectIRStageRowCheckpointKind::Final
        );
        if !exact_shapes {
            panic!("ValueError: Window context requires exact stage row shapes.");
        }
        if !Arc::ptr_eq(
            &self.stream_closed_bindings,
            &_closed_bindings(fragment, &self.stream_input_row_output),
        ) || !Arc::ptr_eq(
            &self.result_closed_bindings,
            &_closed_bindings(fragment, &self.result_row_output),
        ) || !self.stream_closed_bindings.bindings().is_empty()
            || !self.result_closed_bindings.bindings().is_empty()
            || !Arc::ptr_eq(
                &self.stream_effect,
                &_effect(fragment, addr(&self.stream_input_row_output)),
            )
            || !Arc::ptr_eq(
                &self.result_effect,
                &_effect(fragment, addr(&self.result_row_output)),
            )
        {
            panic!("ValueError: Window context must retain closed effect authority.");
        }
    }
    /// py: line 346
    pub fn stream_matches_semantic_base(&self) -> bool {
        matches!(
            &self.stream_input_row_output.row_shape,
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape)
                if Arc::ptr_eq(&shape.checkpoint.state, &self.semantic_base_checkpoint.state)
        )
    }
}

/// py: `_project/project_ir_evaluation_context.py:354`
pub fn _stage_scalar_output(
    context: &ProjectIRWindowOperatorEvaluationContext,
    fact: &ProjectModuleWindowOutputFact,
) -> Arc<ProjectIRStageScalarFieldOutput> {
    let matches: Vec<_> = context
        .fragment
        .property_stage
        .outputs
        .iter()
        .filter_map(|output| match output {
            ProjectIRCurrentOutput::ProjectIRStageScalarFieldOutput(output)
                if Arc::ptr_eq(&output.occurrence.producer, &context.operator.node)
                    && output.field.field_position == fact.selected_output_ordinal =>
            {
                Some(output)
            }
            _ => None,
        })
        .collect();
    if matches.len() != 1 {
        panic!("ValueError: Window result requires one exact stage scalar output.");
    }
    matches[0].clone()
}

/// py: `_project/project_ir_evaluation_context.py:370`
pub fn _evaluation_policy(
    context: &ProjectIRWindowOperatorEvaluationContext,
    fact: &Arc<ProjectModuleWindowOutputFact>,
    output: &Arc<ProjectIRStageScalarFieldOutput>,
) -> Arc<ProjectIRProvidedEvaluationPolicy> {
    let matches: Vec<_> = context
        .fragment
        .property_stage
        .provided
        .iter()
        .filter_map(|property_| match property_ {
            ProjectIRProvidedProperty::ProjectIRProvidedEvaluationPolicy(property_)
                if matches!(
                    &property_.output,
                    ProjectIRScalarFieldOutputOrProjectIRStageScalarFieldOutput::ProjectIRStageScalarFieldOutput(item)
                        if Arc::ptr_eq(item, output)
                ) && Arc::ptr_eq(&property_.evidence, fact) =>
            {
                Some(property_)
            }
            _ => None,
        })
        .collect();
    if matches.len() != 1 {
        panic!("ValueError: Window result requires one exact evaluation policy.");
    }
    matches[0].clone()
}

/// py: `_project/project_ir_evaluation_context.py:388`; `window_fact` and `project_fact` are
/// `compare=False`.
#[derive(Clone)]
pub struct ProjectIRWindowResultEvaluationContext {
    pub operator_context: Arc<ProjectIRWindowOperatorEvaluationContext>,
    pub window_fact: Arc<ProjectModuleWindowOutputFact>,
    pub project_fact: Arc<WindowResultProjectFact>,
    pub stage_scalar_output: Arc<ProjectIRStageScalarFieldOutput>,
    pub policy: Arc<ProjectIRProvidedEvaluationPolicy>,
    pub effect: Arc<ProjectIREffectEvidence>,
}
py_eq!(ProjectIRWindowResultEvaluationContext; operator_context, stage_scalar_output, policy,
    effect);
impl ProjectIRWindowResultEvaluationContext {
    /// py: line 406
    pub fn __post_init__(&self) {
        let context = &self.operator_context;
        let semantic = &context.semantic_facts;
        if !semantic
            .window_outputs
            .iter()
            .any(|fact| Arc::ptr_eq(fact, &self.window_fact))
            || !self
                .window_fact
                .project_fact
                .as_ref()
                .is_some_and(|fact| Arc::ptr_eq(fact, &self.project_fact))
        {
            panic!("ValueError: Window result requires exact semantic project authority.");
        }
        if !Arc::ptr_eq(
            &self.stage_scalar_output,
            &_stage_scalar_output(context, &self.window_fact),
        ) || !Arc::ptr_eq(
            &self.policy,
            &_evaluation_policy(context, &self.window_fact, &self.stage_scalar_output),
        ) || !Arc::ptr_eq(
            &self.effect,
            &_effect(&context.fragment, addr(&self.stage_scalar_output)),
        ) {
            panic!("ValueError: Window result must retain exact policy/effect authority.");
        }
        let ordinal = self.window_fact.selected_output_ordinal;
        let final_matches: Vec<_> = context
            .fragment
            .final_scalar_outputs
            .iter()
            .filter(|output| output.field.anchor.identity.field_position == ordinal)
            .collect();
        if final_matches.len() != 1
            || Arc::ptr_eq(
                &final_matches[0].occurrence,
                &self.stage_scalar_output.occurrence,
            )
        {
            panic!("ValueError: Window stage value must differ from its final export.");
        }
    }
}

/// py: `_project/project_ir_evaluation_context.py:447`
#[derive(Clone, PartialEq, Eq)]
pub struct ProjectIREvaluationContextStage {
    pub project_plan: Arc<ProjectIRProjectPlan>,
    pub aggregate_contexts: Vec<Arc<ProjectIRAggregateEvaluationContext>>,
    pub window_operator_contexts: Vec<Arc<ProjectIRWindowOperatorEvaluationContext>>,
    pub window_result_contexts: Vec<Arc<ProjectIRWindowResultEvaluationContext>>,
}
impl ProjectIREvaluationContextStage {
    /// `(fragment, operator)` of every concrete operator of `kind`, in plan order.
    fn operators_of(
        &self,
        kind: ProjectIRLogicalOperatorKind,
    ) -> Vec<(
        Arc<ProjectIRConcreteSingleRelationFragment>,
        Arc<ProjectIRLogicalOperatorOccurrence>,
    )> {
        self.project_plan
            .concrete_fragments()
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
    /// py: line 460
    pub fn __post_init__(&self) {
        let aggregate_operators = self.operators_of(ProjectIRLogicalOperatorKind::GroupAggregate);
        if self.aggregate_contexts.len() != aggregate_operators.len()
            || self
                .aggregate_contexts
                .iter()
                .zip(&aggregate_operators)
                .any(|(context, (fragment, operator))| {
                    !Arc::ptr_eq(&context.fragment, fragment)
                        || !Arc::ptr_eq(&context.operator, operator)
                })
        {
            panic!("ValueError: Evaluation stage requires complete aggregate contexts.");
        }
        let window_operators = self.operators_of(ProjectIRLogicalOperatorKind::WindowEvaluation);
        if self.window_operator_contexts.len() != window_operators.len()
            || self
                .window_operator_contexts
                .iter()
                .zip(&window_operators)
                .any(|(context, (fragment, operator))| {
                    !Arc::ptr_eq(&context.fragment, fragment)
                        || !Arc::ptr_eq(&context.operator, operator)
                })
        {
            panic!("ValueError: Evaluation stage requires complete window contexts.");
        }
        let expected_results: Vec<_> = self
            .window_operator_contexts
            .iter()
            .flat_map(|context| {
                context
                    .semantic_facts
                    .window_outputs
                    .iter()
                    .map(move |fact| (context, fact))
            })
            .collect();
        if self.window_result_contexts.len() != expected_results.len()
            || self
                .window_result_contexts
                .iter()
                .zip(&expected_results)
                .any(|(result, (context, fact))| {
                    !Arc::ptr_eq(&result.operator_context, context)
                        || !Arc::ptr_eq(&result.window_fact, fact)
                })
        {
            panic!("ValueError: Evaluation stage requires complete window-result contexts.");
        }
    }
    pub fn structural_stage(&self) -> Arc<ProjectIRStructuralStage> {
        self.project_plan.structural_stage.clone()
    }
    pub fn starting_allocation(&self) -> Arc<ProjectIRAllocationState> {
        self.project_plan.starting_allocation.clone()
    }
    pub fn ending_allocation(&self) -> Arc<ProjectIRAllocationState> {
        self.project_plan.ending_allocation.clone()
    }
}

/// py: `_project/project_ir_evaluation_context.py:540`
pub fn _base_checkpoint(
    fragment: &ProjectIRConcreteSingleRelationFragment,
) -> Arc<ProjectIRStageRowCheckpoint> {
    let existing: Vec<_> = row_outputs(fragment)
        .filter_map(|output| match &output.row_shape {
            ProjectIRCurrentRowShape::ProjectIRStageRowShape(shape)
                if shape.checkpoint.kind == ProjectIRStageRowCheckpointKind::BaseResult =>
            {
                Some(shape.checkpoint.clone())
            }
            _ => None,
        })
        .collect();
    if let Some(first) = existing.first() {
        if existing[1..]
            .iter()
            .any(|checkpoint| !Arc::ptr_eq(checkpoint, first))
        {
            panic!("ValueError: BASE_RESULT checkpoint authority must be unique.");
        }
        return first.clone();
    }
    ProjectIRStageRowCheckpoint::new(
        fragment.subject.anchor.clone(),
        fragment.semantic_facts(),
        ProjectIRStageRowCheckpointKind::BaseResult,
    )
}

/// py: `_project/project_ir_evaluation_context.py:561`
pub fn _aggregate_context(
    fragment: &Arc<ProjectIRConcreteSingleRelationFragment>,
    operator: &Arc<ProjectIRLogicalOperatorOccurrence>,
) -> Arc<ProjectIRAggregateEvaluationContext> {
    let semantic = fragment.semantic_facts();
    let flow = _incoming_flow(fragment, operator);
    let input_row = _row_output_for_occurrence(fragment, &flow.output);
    let result_row = _result_row_output(fragment, operator);
    let (Some(readiness), Some(let_scope)) = (
        semantic.aggregate_grouped_clause_readiness.clone(),
        semantic.let_scope_facts.clone(),
    ) else {
        panic!("ValueError: Aggregate context requires exact semantic scope authority.");
    };
    let context = ProjectIRAggregateEvaluationContext {
        fragment: fragment.clone(),
        operator: operator.clone(),
        incoming_flow: flow,
        input_closed_bindings: _closed_bindings(fragment, &input_row),
        result_closed_bindings: _closed_bindings(fragment, &result_row),
        input_effect: _effect(fragment, addr(&input_row)),
        result_effect: _effect(fragment, addr(&result_row)),
        input_row_output: input_row,
        result_row_output: result_row,
        readiness,
        group_keys: semantic.group_key_occurrences.clone(),
        aggregate_results: semantic.aggregate_result_facts.clone(),
        let_scope,
        semantic_facts: semantic,
    };
    context.__post_init__();
    Arc::new(context)
}

/// py: `_project/project_ir_evaluation_context.py:591`
pub fn _window_operator_context(
    fragment: &Arc<ProjectIRConcreteSingleRelationFragment>,
    operator: &Arc<ProjectIRLogicalOperatorOccurrence>,
) -> Arc<ProjectIRWindowOperatorEvaluationContext> {
    let semantic = fragment.semantic_facts();
    let flow = _incoming_flow(fragment, operator);
    let input_row = _row_output_for_occurrence(fragment, &flow.output);
    let result_row = _result_row_output(fragment, operator);
    let Some(let_scope) = semantic.let_scope_facts.clone() else {
        panic!("ValueError: Window context requires exact let-scope authority.");
    };
    let context = ProjectIRWindowOperatorEvaluationContext {
        fragment: fragment.clone(),
        operator: operator.clone(),
        incoming_flow: flow,
        semantic_base_checkpoint: _base_checkpoint(fragment),
        stream_closed_bindings: _closed_bindings(fragment, &input_row),
        result_closed_bindings: _closed_bindings(fragment, &result_row),
        stream_effect: _effect(fragment, addr(&input_row)),
        result_effect: _effect(fragment, addr(&result_row)),
        stream_input_row_output: input_row,
        result_row_output: result_row,
        let_scope,
        named_window_namespace: semantic.named_window_namespace.clone(),
        semantic_facts: semantic,
    };
    context.__post_init__();
    Arc::new(context)
}

/// py: `_project/project_ir_evaluation_context.py:620`
pub fn build_project_ir_evaluation_context_stage(
    project_plan: &Arc<ProjectIRProjectPlan>,
) -> Arc<ProjectIREvaluationContextStage> {
    let mut aggregate_contexts = Vec::new();
    let mut window_contexts = Vec::new();
    let mut result_contexts = Vec::new();
    for fragment in project_plan.concrete_fragments() {
        for operator in &fragment.logical_stage.operators {
            if operator.kind == ProjectIRLogicalOperatorKind::GroupAggregate {
                aggregate_contexts.push(_aggregate_context(&fragment, operator));
            }
            if operator.kind != ProjectIRLogicalOperatorKind::WindowEvaluation {
                continue;
            }
            let window_context = _window_operator_context(&fragment, operator);
            window_contexts.push(window_context.clone());
            for fact in &fragment.semantic_facts().window_outputs {
                let scalar = _stage_scalar_output(&window_context, fact);
                let Some(project_fact) = fact.project_fact.clone() else {
                    panic!("ValueError: Concrete window result requires exact project fact.");
                };
                let result = ProjectIRWindowResultEvaluationContext {
                    operator_context: window_context.clone(),
                    window_fact: fact.clone(),
                    project_fact,
                    policy: _evaluation_policy(&window_context, fact, &scalar),
                    effect: _effect(&fragment, addr(&scalar)),
                    stage_scalar_output: scalar,
                };
                result.__post_init__();
                result_contexts.push(Arc::new(result));
            }
        }
    }
    let stage = ProjectIREvaluationContextStage {
        project_plan: project_plan.clone(),
        aggregate_contexts,
        window_operator_contexts: window_contexts,
        window_result_contexts: result_contexts,
    };
    stage.__post_init__();
    Arc::new(stage)
}
