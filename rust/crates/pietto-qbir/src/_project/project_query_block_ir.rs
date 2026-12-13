//! Mirror of `pietto._project.project_query_block_ir` (`src/pietto/_project/project_query_block_ir.py`, 5633 lines; Pietto 191f0eed).
//!
//! Raised `TypeError`/`ValueError` are `Err(PyError)` (the CLI emission route catches both);
//! Python's exact-type checks hold by construction and are not repeated.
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

use pietto_project_core::_project::model::{
    ProjectDeclarationOccurrenceIdentity, ProjectRowFieldNullability,
};
use pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence;
use pietto_project_core::_project::project_final_outputs::ProjectFinalOutputRoot;
use pietto_project_core::_project::project_grain::ProjectGrainOriginKind;
use pietto_project_core::_project::project_ir::{
    _declaration_identity, ProjectIRInputSlotOccurrence, ProjectIROutputAnchor,
    ProjectIRPlanNodeOccurrence, ProjectIRUseRef,
};
use pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind;
use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode;
use pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowMultiplicity;
use pyvalue::PyError;

use crate::py::{PyId, value_error};

/// The `ref` of a row field's introduction use.
pub(crate) fn introduction_ref(
    item: &crate::py::ProjectIRJoinInputUseOccurrenceOrProjectIRUseOccurrence,
) -> &Arc<ProjectIRUseRef> {
    use crate::py::ProjectIRJoinInputUseOccurrenceOrProjectIRUseOccurrence as U;
    match item {
        U::ProjectIRJoinInputUseOccurrence(u) => &u.r#ref,
        U::ProjectIRUseOccurrence(u) => &u.r#ref,
    }
}

/// The row-output extension as one of its concrete classes (`isinstance`).
pub(crate) fn extension_as<T: Send + Sync + 'static>(
    extension: &Arc<dyn pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutputExtension>,
) -> Option<Arc<T>> {
    let any: Arc<dyn std::any::Any + Send + Sync> = extension.clone();
    any.downcast::<T>().ok()
}

/// `output.occurrence` of a relational row output (a compiled row output is its own
/// occurrence and has none of the IR occurrence type).
pub(crate) fn row_output_occurrence(
    output: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput,
) -> Option<Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence>> {
    use pietto_project_core::_project::project_current_join_inputs::ProjectCurrentMaterializedInput;
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as R;
    match output {
        R::ProjectIRRelationRowOutput(o) => Some(o.occurrence.clone()),
        R::ProjectIRJoinRowOutput(o) => Some(o.occurrence.clone()),
        R::ProjectIRRelationalRowOutputExtension(e) => {
            extension_as::<ProjectIRQueryBlockRowOutput>(e)
                .map(|o| o.occurrence.clone())
                .or_else(|| {
                    extension_as::<ProjectCurrentMaterializedInput>(e).map(|o| o.occurrence.clone())
                })
        }
    }
}

/// `output.row_shape.relation` of a relational row output, where the shape has one.
pub(crate) fn row_output_relation(
    output: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput,
) -> Option<Arc<pietto_project_core::_project::project_ir::ProjectIRRelationAnchor>> {
    use pietto_project_core::_project::project_current_join_inputs::ProjectCurrentMaterializedInput;
    use pietto_project_core::_project::project_ir_properties::ProjectIRCurrentRowShape as Shape;
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as R;
    match output {
        R::ProjectIRRelationRowOutput(o) => match &o.row_shape {
            Shape::ProjectIRRowShape(s) => Some(s.relation.clone()),
            Shape::ProjectIRStageRowShape(_) => None,
        },
        R::ProjectIRJoinRowOutput(o) => Some(o.row_shape.relation.clone()),
        R::ProjectIRRelationalRowOutputExtension(e) => {
            extension_as::<ProjectIRQueryBlockRowOutput>(e)
                .map(|o| o.row_shape.relation.clone())
                .or_else(|| {
                    extension_as::<ProjectCurrentMaterializedInput>(e)
                        .map(|o| o.row_shape.relation.clone())
                })
        }
    }
}

/// The attributes every concrete entry shares (Python reads them by duck typing).
macro_rules! concrete_entry_attributes {
    ($($variant:ident),+) => {
        impl ProjectIRConcreteQueryBlockEntry {
            /// `id(entry.semantic_entry)`.
            pub fn semantic_entry_id(&self) -> usize {
                match self {
                    $(Self::$variant(e) => e.semantic_entry.py_id(),)+
                }
            }
            /// `entry.active_output.occurrence`.
            pub fn active_output_occurrence(
                &self,
            ) -> Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence> {
                match self {
                    $(Self::$variant(e) => e.active_output.occurrence.clone(),)+
                }
            }
            /// `entry.owner`.
            pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
                match self {
                    $(Self::$variant(e) => e.owner(),)+
                }
            }
            /// `entry.active_properties`.
            pub fn active_properties(&self) -> Arc<ProjectIRQueryBlockResultProperties> {
                match self {
                    $(Self::$variant(e) => e.active_properties.clone(),)+
                }
            }
            /// `id(entry)`.
            pub fn entry_id(&self) -> usize {
                match self {
                    $(Self::$variant(e) => e.py_id(),)+
                }
            }
        }
    };
}
concrete_entry_attributes!(
    ProjectIRReusedEffectiveOutput,
    ProjectIRReboundExistingOutput,
    ProjectIRCompletedQueryBlockOutput,
    ProjectIRCompletedSetOperationOutput,
    ProjectIRCompletedValuesOutput
);

impl ProjectIRQueryBlockAggregateOperator {
    /// `operator.node` of either operator carrier.
    pub fn node(&self) -> &Arc<ProjectIRPlanNodeOccurrence> {
        match self {
            Self::ProjectIRLogicalOperatorOccurrence(o) => &o.node,
            Self::ProjectIRQueryBlockOperatorOccurrence(o) => &o.node,
        }
    }
}

/// py: `_project/project_query_block_ir.py:229`
pub fn _same_objects<A: crate::py::PyId, B: crate::py::PyId>(actual: &[A], expected: &[B]) -> bool {
    crate::py::same_objects(actual, expected)
}

/// py: `_project/project_query_block_ir.py:235`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockOperatorExtensionKind {
    /// `QUALIFY`
    Qualify,
    /// `DISTINCT`
    Distinct,
    /// `SET_OPERATION`
    SetOperation,
    /// `VALUES`
    Values,
}
impl ProjectIRQueryBlockOperatorExtensionKind {
    pub const ALL: &'static [Self] = &[
        Self::Qualify,
        Self::Distinct,
        Self::SetOperation,
        Self::Values,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Qualify => "qualify",
            Self::Distinct => "distinct",
            Self::SetOperation => "set_operation",
            Self::Values => "values",
        }
    }
}
impl PartialOrd for ProjectIRQueryBlockOperatorExtensionKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRQueryBlockOperatorExtensionKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_query_block_ir.py:244`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectIRQueryBlockOperatorKind {
    ProjectIRLogicalOperatorKind(
        pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind,
    ),
    ProjectIRQueryBlockOperatorExtensionKind(
        crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorExtensionKind,
    ),
}

/// py: `_project/project_query_block_ir.py:249`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockWindowSelectedEvidence {
    ProjectConcreteWindowComputation(std::sync::Arc<pietto_project_core::_project::project_joined_windows::ProjectConcreteWindowComputation>),
    ProjectModuleWindowOutputFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>),
}

/// py: `_project/project_query_block_ir.py:252`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockWindowHiddenEvidence {
    ProjectConcreteWindowComputation(std::sync::Arc<pietto_project_core::_project::project_joined_windows::ProjectConcreteWindowComputation>),
    ProjectNoJoinHiddenWindowComputation(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinHiddenWindowComputation>),
}

/// py: `_project/project_query_block_ir.py:258`
pub struct ProjectIRQueryBlockWindowEvidence {
    pub completed_output: std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
    pub selected:
        Vec<crate::_project::project_query_block_ir::ProjectIRQueryBlockWindowSelectedEvidence>,
    pub hidden:
        Vec<crate::_project::project_query_block_ir::ProjectIRQueryBlockWindowHiddenEvidence>,
}
impl PartialEq for ProjectIRQueryBlockWindowEvidence {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockWindowEvidence {}
impl std::hash::Hash for ProjectIRQueryBlockWindowEvidence {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockWindowEvidence {
    /// py: line 269
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let (same_selected, same_hidden) = match &self.completed_output.root {
            ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => (
                _same_objects(&self.selected, &root.window_stage.computations),
                _same_objects(&self.hidden, &root.hidden_computations),
            ),
            ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => (
                _same_objects(&self.selected, &root.window_outputs),
                _same_objects(&self.hidden, &root.qualify.hidden_attempts),
            ),
        };
        if !same_selected || !same_hidden {
            return Err(value_error(
                "Window evidence must retain exact Slice-10/12 roots.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_query_block_ir.py:292`
pub struct ProjectIRDistinctComparison {
    pub semantic:
        std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectDistinct>,
    pub input_output:
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>,
}
impl PartialEq for ProjectIRDistinctComparison {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRDistinctComparison {}
impl std::hash::Hash for ProjectIRDistinctComparison {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRDistinctComparison {
    /// py: line 296
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let shape = &self.input_output.row_shape;
        let operator = &shape.operator;
        let fields = &shape.fields;
        let evidence_ok = match &operator.evidence {
            ProjectIRQueryBlockOperatorEvidence::ProjectCompletedEffectiveOutput(e) => e
                .row_domain
                .distinct
                .as_ref()
                .is_some_and(|d| Arc::ptr_eq(d, &self.semantic)),
            _ => false,
        };
        if operator.kind != ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(ProjectIRLogicalOperatorKind::FinalProjection)
            || !evidence_ok
            || fields.len() != self.semantic.fields.len()
            || fields.iter().zip(&self.semantic.fields).any(|(field, selected)| {
                !matches!(&field.semantic_source, ProjectIRQueryBlockSemanticFieldSource::ProjectCompletedOutputField(s) if Arc::ptr_eq(s, selected))
                    || !field.final_identity.as_ref().is_some_and(|i| Arc::ptr_eq(i, &selected.identity))
            })
        {
            return Err(value_error(
                "DISTINCT compares exactly its complete visible projection.",
            ));
        }
        Ok(())
    }
    /// py: line 320
    pub fn fields(&self) -> Vec<Arc<ProjectIRQueryBlockRowField>> {
        self.input_output.row_shape.fields.clone()
    }
}

/// py: `_project/project_query_block_ir.py:324`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockOperatorEvidence {
    ProjectConcreteJoinedRowFilter(std::sync::Arc<pietto_project_core::_project::project_joined_row_filter::ProjectConcreteJoinedRowFilter>),
    ProjectConcreteJoinedAggregation(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation>),
    ProjectJoinedSatisfyingAnalysis(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedSatisfyingAnalysis>),
    ProjectIRQueryBlockWindowEvidence(std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockWindowEvidence>),
    ProjectConcreteJoinedQualify(std::sync::Arc<pietto_project_core::_project::project_joined_qualify::ProjectConcreteJoinedQualify>),
    ProjectConcreteNoJoinReplay(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectConcreteNoJoinReplay>),
    ProjectCompletedEffectiveOutput(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput>),
    ProjectRelationOrdering(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectRelationOrdering>),
    ProjectRelationLimit(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectRelationLimit>),
    ProjectIRDistinctComparison(std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRDistinctComparison>),
    ProjectCompletedSetOutput(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectCompletedSetOutput>),
    ProjectCompletedValuesOutput(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutput>),
}

/// py: `_project/project_query_block_ir.py:341`
pub struct ProjectIRQueryBlockOperatorOccurrence {
    pub node:
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeOccurrence>,
    pub kind: crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorKind,
    pub evidence: crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorEvidence,
}
impl PartialEq for ProjectIRQueryBlockOperatorOccurrence {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockOperatorOccurrence {}
impl std::hash::Hash for ProjectIRQueryBlockOperatorOccurrence {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockOperatorOccurrence {
    /// py: line 352
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectIRQueryBlockOperatorEvidence as E;
        use ProjectIRQueryBlockOperatorExtensionKind as X;
        let is = |kind: X| {
            self.kind
                == ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind(kind)
        };
        if is(X::SetOperation) != matches!(self.evidence, E::ProjectCompletedSetOutput(_)) {
            return Err(value_error(
                "Set operator requires its exact non-SELECT semantic output.",
            ));
        }
        if is(X::Values) != matches!(self.evidence, E::ProjectCompletedValuesOutput(_)) {
            return Err(value_error(
                "VALUES operator requires its exact typed VALUES output.",
            ));
        }
        if is(X::Distinct) != matches!(self.evidence, E::ProjectIRDistinctComparison(_)) {
            return Err(value_error(
                "DISTINCT operator requires its exact visible comparison.",
            ));
        }
        if *_operator_evidence_owner(&self.evidence) != *self.node.anchor.identity {
            return Err(value_error(
                "Query-block operator evidence must match its owner.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_query_block_ir.py:393`
pub fn _operator_evidence_owner(
    evidence: &ProjectIRQueryBlockOperatorEvidence,
) -> Arc<ProjectDeclarationOccurrenceIdentity> {
    use ProjectIRQueryBlockOperatorEvidence as E;
    let owner = match evidence {
        E::ProjectConcreteJoinedRowFilter(e) => e.entry.owner.clone(),
        E::ProjectConcreteJoinedAggregation(e) => e.input_filter.entry.owner.clone(),
        E::ProjectJoinedSatisfyingAnalysis(e) => e.input_filter.entry.owner.clone(),
        E::ProjectIRQueryBlockWindowEvidence(e) => e.completed_output.owner.clone(),
        E::ProjectConcreteJoinedQualify(e) => e
            .window_stage
            .input_aggregation
            .input_filter
            .entry
            .owner
            .clone(),
        E::ProjectConcreteNoJoinReplay(e) => e.owner.clone(),
        E::ProjectCompletedEffectiveOutput(e) => e.owner.clone(),
        E::ProjectRelationOrdering(e) => e.owner.clone(),
        E::ProjectRelationLimit(e) => e.owner.clone(),
        E::ProjectIRDistinctComparison(e) => e.semantic.owner.clone(),
        E::ProjectCompletedSetOutput(e) => e.owner(),
        E::ProjectCompletedValuesOutput(e) => e.owner(),
    };
    _declaration_identity(&owner)
}

/// py: `_project/project_query_block_ir.py:425`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRQueryBlockAggregateOperator {
    ProjectIRLogicalOperatorOccurrence(
        std::sync::Arc<
            pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorOccurrence,
        >,
    ),
    ProjectIRQueryBlockOperatorOccurrence(
        std::sync::Arc<
            crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence,
        >,
    ),
}

/// py: `_project/project_query_block_ir.py:428`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRQueryBlockAggregateSemanticBasis {
    ProjectConcreteJoinedAggregation(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectConcreteJoinedAggregation>),
    ProjectConcreteNoJoinReplay(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectConcreteNoJoinReplay>),
    ProjectModuleRelationSemanticFacts(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleRelationSemanticFacts>),
}

/// py: `_project/project_query_block_ir.py:436`
pub struct ProjectIRQueryBlockAggregateEvaluationContext {
    pub operator: crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateOperator,
    pub semantic_basis:
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateSemanticBasis,
    pub mode:
        pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode,
    pub group_keys: Vec<ProjectIRAggregateGroupKey>,
    pub aggregate_outputs: Vec<ProjectIRAggregateOutput>,
}

/// One member of an aggregate context's `group_keys` (`tuple[object, ...]` in Python): the
/// group keys of each closed semantic basis.
#[derive(Clone)]
pub enum ProjectIRAggregateGroupKey {
    /// `ProjectConcreteJoinedAggregation.group_keys`.
    ProjectJoinedAnyGroupKey(
        pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAnyGroupKey,
    ),
    /// A replay's `GROUP_KEY_INPUT` dependency fact.
    ProjectRelationClauseDependencyFact(
        Arc<pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyFact>,
    ),
    /// `ProjectModuleRelationSemanticFacts.group_key_occurrences`.
    GroupByItem(pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem>),
}
impl ProjectIRAggregateGroupKey {
    /// `self is other`.
    pub fn is(&self, other: &Self) -> bool {
        use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAnyGroupKey as K;
        match (self, other) {
            (Self::ProjectJoinedAnyGroupKey(a), Self::ProjectJoinedAnyGroupKey(b)) => {
                match (a, b) {
                    (
                        K::ProjectJoinedGroupKeyOccurrence(a),
                        K::ProjectJoinedGroupKeyOccurrence(b),
                    ) => Arc::ptr_eq(a, b),
                    (
                        K::ProjectJoinedComputedGroupKeyOccurrence(a),
                        K::ProjectJoinedComputedGroupKeyOccurrence(b),
                    ) => Arc::ptr_eq(a, b),
                    _ => false,
                }
            }
            (
                Self::ProjectRelationClauseDependencyFact(a),
                Self::ProjectRelationClauseDependencyFact(b),
            ) => Arc::ptr_eq(a, b),
            (Self::GroupByItem(a), Self::GroupByItem(b)) => a == b,
            _ => false,
        }
    }
}

/// One member of an aggregate context's `aggregate_outputs` (`tuple[object, ...]` in Python).
#[derive(Clone)]
pub enum ProjectIRAggregateOutput {
    /// `ProjectConcreteJoinedAggregation.stage_outputs`.
    ProjectJoinedStageOutputOccurrence(
        Arc<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence>,
    ),
    /// A replay base schema field.
    ProjectRowField(Arc<pietto_project_core::_project::model::ProjectRowField>),
    /// `ProjectModuleRelationSemanticFacts.aggregate_result_facts`.
    ProjectAnyAggregateResultFact(pietto_project_core::_project::model::ProjectAnyAggregateResultFact),
}
impl ProjectIRAggregateOutput {
    /// `self is other`.
    pub fn is(&self, other: &Self) -> bool {
        use pietto_project_core::_project::model::ProjectAnyAggregateResultFact as F;
        match (self, other) {
            (
                Self::ProjectJoinedStageOutputOccurrence(a),
                Self::ProjectJoinedStageOutputOccurrence(b),
            ) => Arc::ptr_eq(a, b),
            (Self::ProjectRowField(a), Self::ProjectRowField(b)) => Arc::ptr_eq(a, b),
            (Self::ProjectAnyAggregateResultFact(a), Self::ProjectAnyAggregateResultFact(b)) => {
                match (a, b) {
                    (F::ProjectAggregateResultFact(a), F::ProjectAggregateResultFact(b)) => {
                        Arc::ptr_eq(a, b)
                    }
                    (
                        F::ProjectAggregateCompositionResultFact(a),
                        F::ProjectAggregateCompositionResultFact(b),
                    ) => Arc::ptr_eq(a, b),
                    _ => false,
                }
            }
            _ => false,
        }
    }
}
impl PartialEq for ProjectIRQueryBlockAggregateEvaluationContext {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockAggregateEvaluationContext {}
impl std::hash::Hash for ProjectIRQueryBlockAggregateEvaluationContext {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockAggregateEvaluationContext {
    /// py: line 449
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode as M;
        let group = match &self.operator {
            ProjectIRQueryBlockAggregateOperator::ProjectIRLogicalOperatorOccurrence(o) => {
                o.kind == ProjectIRLogicalOperatorKind::GroupAggregate
            }
            ProjectIRQueryBlockAggregateOperator::ProjectIRQueryBlockOperatorOccurrence(o) => {
                o.kind
                    == ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(
                        ProjectIRLogicalOperatorKind::GroupAggregate,
                    )
            }
        };
        if !group {
            return Err(value_error(
                "Aggregate context requires one exact group operator.",
            ));
        }
        let owner = _aggregate_basis_owner(&self.semantic_basis);
        if *self.operator.node().anchor.identity != *_declaration_identity(&owner) {
            return Err(value_error(
                "Aggregate context owner must match exact semantics.",
            ));
        }
        let (keys, outputs) = _aggregate_basis_values(&self.semantic_basis, self.mode)?;
        let same = self.group_keys.len() == keys.len()
            && self.group_keys.iter().zip(&keys).all(|(a, b)| a.is(b))
            && self.aggregate_outputs.len() == outputs.len()
            && self
                .aggregate_outputs
                .iter()
                .zip(&outputs)
                .all(|(a, b)| a.is(b));
        if !same {
            return Err(value_error(
                "Aggregate context must retain exact semantic members.",
            ));
        }
        match self.mode {
            M::Grouped if self.group_keys.is_empty() || self.aggregate_outputs.is_empty() => Err(
                value_error("GROUPED context requires keys and aggregate outputs."),
            ),
            M::Global if !self.group_keys.is_empty() || self.aggregate_outputs.is_empty() => Err(
                value_error("GLOBAL context requires aggregate outputs only."),
            ),
            M::Grouped | M::Global => Ok(()),
            _ => Err(value_error(
                "Absent aggregation cannot create a group context.",
            )),
        }
    }
    /// py: line 491
    pub fn grouped_operator_node(&self) -> Arc<ProjectIRPlanNodeOccurrence> {
        self.operator.node().clone()
    }
    /// py: line 495
    pub fn grouped_owner(&self) -> Arc<ProjectDeclarationOccurrenceIdentity> {
        self.operator.node().anchor.identity.clone()
    }
    /// py: line 499
    pub fn grouped_keys(&self) -> Vec<ProjectIRAggregateGroupKey> {
        self.group_keys.clone()
    }
}
/// Forwards to the inherent methods (py: lines 491-501 override the base's raising bodies).
impl pietto_project_core::_project::project_ir_evaluation_context::ProjectIRGroupedEvaluationContext
    for ProjectIRQueryBlockAggregateEvaluationContext
{
    fn grouped_operator_node(&self) -> Arc<ProjectIRPlanNodeOccurrence> {
        Self::grouped_operator_node(self)
    }
    fn grouped_owner(&self) -> Arc<ProjectDeclarationOccurrenceIdentity> {
        Self::grouped_owner(self)
    }
    fn grouped_keys(&self) -> Vec<pietto_project_core::py::Object> {
        // The trait's readers test emptiness only: one placeholder per group key.
        vec![pietto_project_core::py::Object; self.group_keys.len()]
    }
}

/// py: `_project/project_query_block_ir.py:503`
pub fn _aggregate_basis_owner(
    basis: &ProjectIRQueryBlockAggregateSemanticBasis,
) -> Arc<ProjectDeclarationOccurrence> {
    use ProjectIRQueryBlockAggregateSemanticBasis as B;
    match basis {
        B::ProjectConcreteJoinedAggregation(b) => b.input_filter.entry.owner.clone(),
        B::ProjectConcreteNoJoinReplay(b) => b.owner.clone(),
        B::ProjectModuleRelationSemanticFacts(b) => b.owner.clone(),
    }
}

/// py: `_project/project_query_block_ir.py:515`
pub fn _aggregate_basis_values(
    basis: &crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateSemanticBasis,
    mode: pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode,
) -> Result<
    (
        Vec<ProjectIRAggregateGroupKey>,
        Vec<ProjectIRAggregateOutput>,
    ),
    PyError,
> {
    use ProjectIRQueryBlockAggregateSemanticBasis as B;
    use pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind as D;
    let _ = mode; // Python takes the mode but reads only the basis.
    Ok(match basis {
        B::ProjectConcreteJoinedAggregation(b) => (
            b.group_keys
                .iter()
                .cloned()
                .map(ProjectIRAggregateGroupKey::ProjectJoinedAnyGroupKey)
                .collect(),
            b.stage_outputs
                .iter()
                .cloned()
                .map(ProjectIRAggregateOutput::ProjectJoinedStageOutputOccurrence)
                .collect(),
        ),
        B::ProjectConcreteNoJoinReplay(b) => {
            let Some(readiness) = &b.aggregate_readiness else {
                return Err(value_error(
                    "Replay aggregate context requires exact readiness.",
                ));
            };
            let keys = readiness
                .dependency_facts
                .iter()
                .filter(|fact| fact.kind == D::GroupKeyInput)
                .cloned()
                .map(ProjectIRAggregateGroupKey::ProjectRelationClauseDependencyFact)
                .collect();
            let Some(schema) = &b.base_state.schema else {
                return Err(value_error(
                    "Replay aggregate context requires a concrete base schema.",
                ));
            };
            let outputs = schema
                .fields
                .values()
                .cloned()
                .map(ProjectIRAggregateOutput::ProjectRowField)
                .collect();
            (keys, outputs)
        }
        B::ProjectModuleRelationSemanticFacts(b) => (
            b.group_key_occurrences
                .iter()
                .copied()
                .map(ProjectIRAggregateGroupKey::GroupByItem)
                .collect(),
            b.aggregate_result_facts
                .iter()
                .cloned()
                .map(ProjectIRAggregateOutput::ProjectAnyAggregateResultFact)
                .collect(),
        ),
    })
}

/// py: `_project/project_query_block_ir.py:547`
pub struct ProjectIRQueryBlockGrainOrigin {
    pub kind: pietto_project_core::_project::project_grain::ProjectGrainOriginKind,
    pub context: std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
    >,
    pub factor: Option<
        std::sync::Arc<
            pietto_project_core::_project::project_grain::ProjectGroupedGrainFactorIdentity,
        >,
    >,
}
impl PartialEq for ProjectIRQueryBlockGrainOrigin {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockGrainOrigin {}
impl std::hash::Hash for ProjectIRQueryBlockGrainOrigin {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockGrainOrigin {
    /// py: line 558
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectGrainOriginKind as K;
        if !matches!(self.kind, K::GroupedResult | K::GlobalAggregate) {
            return Err(value_error(
                "Query-block origin requires grouped/global kind.",
            ));
        }
        if self.kind == K::GroupedResult {
            let exact = self.context.mode == ProjectJoinedAggregationMode::Grouped
                && self.factor.as_ref().is_some_and(|factor| {
                    factor.context.py_id() == self.context.py_id()
                        && *factor.operator == *self.context.operator.node().r#ref
                        && *factor.owner == *self.context.grouped_owner()
                });
            if !exact {
                return Err(value_error(
                    "GROUPED origin requires its exact existing factor.",
                ));
            }
        } else if self.context.mode != ProjectJoinedAggregationMode::Global || self.factor.is_some()
        {
            return Err(value_error("GLOBAL origin has no grouped factor."));
        }
        Ok(())
    }
    /// py: line 583
    pub fn operator(&self) -> Arc<ProjectIRPlanNodeOccurrence> {
        self.context.operator.node().clone()
    }
}

/// py: `_project/project_query_block_ir.py:588`
pub struct ProjectIRQueryBlockRowDomainOrigin {
    pub occurrence: std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence,
    >,
    pub origin: crate::py::ProjectDistinctGrainOriginOrProjectSetGrainOrigin,
}
impl PartialEq for ProjectIRQueryBlockRowDomainOrigin {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockRowDomainOrigin {}
impl std::hash::Hash for ProjectIRQueryBlockRowDomainOrigin {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockRowDomainOrigin {
    /// py: line 592
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use crate::py::ProjectDistinctGrainOriginOrProjectSetGrainOrigin as O;
        use ProjectIRQueryBlockOperatorExtensionKind as X;
        let kind = |k: X| {
            self.occurrence.kind
                == ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind(k)
        };
        let valid = match (&self.occurrence.evidence, &self.origin) {
            (
                ProjectIRQueryBlockOperatorEvidence::ProjectIRDistinctComparison(e),
                O::ProjectDistinctGrainOrigin(origin),
            ) => kind(X::Distinct) && Arc::ptr_eq(&e.semantic.origin, origin),
            (
                ProjectIRQueryBlockOperatorEvidence::ProjectCompletedSetOutput(e),
                O::ProjectSetGrainOrigin(origin),
            ) => {
                kind(X::SetOperation)
                    && e.row_domain
                        .set_origin
                        .as_ref()
                        .is_some_and(|o| Arc::ptr_eq(o, origin))
            }
            _ => false,
        };
        if !valid {
            return Err(value_error(
                "Row-domain origin requires its exact semantic operator.",
            ));
        }
        Ok(())
    }
    /// py: line 609
    pub fn operator(&self) -> Arc<ProjectIRPlanNodeOccurrence> {
        self.occurrence.node.clone()
    }
    /// py: line 613
    pub fn kind(&self) -> ProjectGrainOriginKind {
        use crate::py::ProjectDistinctGrainOriginOrProjectSetGrainOrigin as O;
        match &self.origin {
            O::ProjectDistinctGrainOrigin(o) => o.kind,
            O::ProjectSetGrainOrigin(o) => o.kind,
        }
    }
    /// py: line 617
    pub fn factor(
        &self,
    ) -> Option<crate::py::ProjectDistinctGrainFactorIdentityOrProjectSetGrainFactorIdentityEtc2fe799>
    {
        use crate::py::ProjectDistinctGrainFactorIdentityOrProjectSetGrainFactorIdentityEtc2fe799 as F;
        use crate::py::ProjectDistinctGrainOriginOrProjectSetGrainOrigin as O;
        match &self.origin {
            O::ProjectDistinctGrainOrigin(o) => {
                o.factor.clone().map(F::ProjectDistinctGrainFactorIdentity)
            }
            O::ProjectSetGrainOrigin(o) => o.factor.clone().map(F::ProjectSetGrainFactorIdentity),
        }
    }
}

/// py: `_project/project_query_block_ir.py:624`
pub struct ProjectIRQueryBlockGrainOriginExtension {
    pub base: std::sync::Arc<pietto_project_core::_project::project_grain::ProjectGrainOriginSet>,
    pub origins:
        Vec<crate::py::ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671>,
}
impl PartialEq for ProjectIRQueryBlockGrainOriginExtension {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockGrainOriginExtension {}
impl std::hash::Hash for ProjectIRQueryBlockGrainOriginExtension {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockGrainOriginExtension {
    /// py: line 632
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use crate::py::ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671 as O;
        let positions: Vec<i64> = self
            .origins
            .iter()
            .map(|item| match item {
                O::ProjectIRQueryBlockGrainOrigin(o) => o.operator().r#ref.position,
                O::ProjectIRQueryBlockRowDomainOrigin(o) => o.operator().r#ref.position,
            })
            .collect();
        if positions.windows(2).any(|w| w[0] >= w[1]) {
            return Err(value_error(
                "Query-block origins must retain allocation order.",
            ));
        }
        Ok(())
    }
}
impl pietto_project_core::_project::project_grain::ProjectGrainOriginAuthority
    for ProjectIRQueryBlockGrainOriginExtension
{
}

/// py: `_project/project_query_block_ir.py:651`
#[derive(Clone)]
pub enum ProjectIRQueryBlockSemanticFieldSource {
    ProjectIROutputFieldOccurrence(std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>),
    ProjectJoinedRowFieldSemantics(std::sync::Arc<pietto_project_core::_project::project_joined_row_semantics::ProjectJoinedRowFieldSemantics>),
    ProjectJoinedStageOutputOccurrence(std::sync::Arc<pietto_project_core::_project::project_joined_aggregation::ProjectJoinedStageOutputOccurrence>),
    ProjectSelectedWindowResultBinding(std::sync::Arc<pietto_project_core::_project::project_joined_windows::ProjectSelectedWindowResultBinding>),
    ProjectNoJoinGroupedOutput(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectNoJoinGroupedOutput>),
    ProjectModuleWindowOutputFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>),
    ProjectCompletedOutputField(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectCompletedOutputField>),
    ProjectCompletedSetOutputField(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectCompletedSetOutputField>),
    ProjectCompletedValuesOutputField(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutputField>),
    ProjectIRRowField(std::sync::Arc<pietto_project_core::_project::project_ir_properties::ProjectIRRowField>),
    ProjectIRStageRowField(std::sync::Arc<pietto_project_core::_project::project_ir_properties::ProjectIRStageRowField>),
}

/// py: `_project/project_query_block_ir.py:667`
pub struct ProjectIRQueryBlockRowField {
    pub field_position: i64,
    pub evidence: std::sync::Arc<pietto_project_core::_project::model::ProjectRowField>,
    pub semantic_source:
        crate::_project::project_query_block_ir::ProjectIRQueryBlockSemanticFieldSource,
    pub effective_nullability: pietto_project_core::_project::model::ProjectRowFieldNullability,
    pub introduction_use:
        Option<crate::py::ProjectIRJoinInputUseOccurrenceOrProjectIRUseOccurrence>,
    pub nulling_joins:
        Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeRef>>,
    pub final_identity:
        Option<std::sync::Arc<pietto_project_core::_project::model::ProjectModuleRowFieldIdentity>>,
}
impl PartialEq for ProjectIRQueryBlockRowField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockRowField {}
impl std::hash::Hash for ProjectIRQueryBlockRowField {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockRowField {
    /// py: line 682
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.field_position < 0 {
            return Err(value_error(
                "Query-block field position must be non-negative.",
            ));
        }
        if !self.nulling_joins.is_empty()
            && self.effective_nullability != ProjectRowFieldNullability::Nullable
        {
            return Err(value_error(
                "Null-generated query-block fields must be nullable.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_query_block_ir.py:725`
pub struct ProjectIRQueryBlockRowShape {
    pub relation:
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRRelationAnchor>,
    pub producer:
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeOccurrence>,
    pub operator: std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence,
    >,
    pub fields:
        Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowField>>,
}
impl PartialEq for ProjectIRQueryBlockRowShape {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockRowShape {}
impl std::hash::Hash for ProjectIRQueryBlockRowShape {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockRowShape {
    /// py: line 733
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectIRQueryBlockOperatorExtensionKind as X;
        use ProjectIRQueryBlockOperatorKind as K;
        if self.producer.anchor != self.relation
            || !Arc::ptr_eq(&self.operator.node, &self.producer)
        {
            return Err(value_error(
                "Query-block row shape requires its exact operator node.",
            ));
        }
        if self
            .fields
            .iter()
            .enumerate()
            .any(|(position, item)| item.field_position != position as i64)
        {
            return Err(value_error(
                "Query-block fields must retain complete ordered positions.",
            ));
        }
        let r#final = matches!(
            self.operator.kind,
            K::ProjectIRLogicalOperatorKind(ProjectIRLogicalOperatorKind::FinalProjection)
                | K::ProjectIRQueryBlockOperatorExtensionKind(X::SetOperation | X::Values)
        );
        if self
            .fields
            .iter()
            .any(|item| item.final_identity.is_some() != r#final)
        {
            return Err(value_error(
                "Only FINAL_PROJECTION fields have final identity.",
            ));
        }
        let scope = &self.producer.r#ref.scope;
        let foreign = self.fields.iter().any(|field| {
            field
                .introduction_use
                .as_ref()
                .is_some_and(|u| !Arc::ptr_eq(&introduction_ref(u).scope, scope))
                || field
                    .nulling_joins
                    .iter()
                    .any(|r| !Arc::ptr_eq(&r.scope, scope))
        });
        if foreign {
            return Err(value_error(
                "Query-block field provenance requires one snapshot scope.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_query_block_ir.py:773`
pub struct ProjectIRQueryBlockRowOutput {
    pub occurrence:
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence>,
    pub row_shape:
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowShape>,
}
impl PartialEq for ProjectIRQueryBlockRowOutput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockRowOutput {}
impl std::hash::Hash for ProjectIRQueryBlockRowOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockRowOutput {
    /// py: line 779
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let exact = Arc::ptr_eq(&self.occurrence.producer, &self.row_shape.producer)
            && matches!(&self.occurrence.anchor, ProjectIROutputAnchor::ProjectIRRelationAnchor(a) if **a == *self.row_shape.relation);
        if !exact {
            return Err(value_error(
                "Query-block output must retain its exact producer row.",
            ));
        }
        Ok(())
    }
}
impl pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutputExtension for ProjectIRQueryBlockRowOutput {
    fn occurrence(&self) -> Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence> {
        self.occurrence.clone()
    }
    fn row_fields(&self) -> Vec<(Arc<pietto_project_core::_project::model::ProjectRowField>, ProjectRowFieldNullability)> {
        self.row_shape
            .fields
            .iter()
            .map(|field| (field.evidence.clone(), field.effective_nullability))
            .collect()
    }
    fn relation(&self) -> Arc<pietto_project_core::_project::project_ir::ProjectIRRelationAnchor> {
        self.row_shape.relation.clone()
    }
}

/// py: `_project/project_query_block_ir.py:793`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRActiveRowOutput {
    ProjectIRRelationRowOutput(
        std::sync::Arc<
            pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput,
        >,
    ),
    ProjectIRQueryBlockRowOutput(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>,
    ),
}

/// py: `_project/project_query_block_ir.py:796`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRQueryBlockInputRowOutput {
    ProjectIRRelationRowOutput(
        std::sync::Arc<
            pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput,
        >,
    ),
    ProjectIRJoinRowOutput(
        std::sync::Arc<
            pietto_project_core::_project::project_ir_properties::ProjectIRJoinRowOutput,
        >,
    ),
    ProjectIRQueryBlockRowOutput(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>,
    ),
}

/// py: `_project/project_query_block_ir.py:802`
pub struct ProjectIRQueryBlockScalarOutput {
    pub occurrence:
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence>,
    pub row_output:
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>,
    pub field_position: i64,
    pub semantic_source:
        crate::py::ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtc4531f8,
    pub final_identity:
        Option<std::sync::Arc<pietto_project_core::_project::model::ProjectModuleRowFieldIdentity>>,
}
impl PartialEq for ProjectIRQueryBlockScalarOutput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockScalarOutput {}
impl std::hash::Hash for ProjectIRQueryBlockScalarOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockScalarOutput {
    /// py: line 815
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use crate::py::ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtc4531f8 as S;
        use pietto_project_core::_project::project_ir::ProjectIROutputAnchor as A;
        if !Arc::ptr_eq(
            &self.occurrence.producer,
            &self.row_output.occurrence.producer,
        ) || !(0..self.row_output.row_shape.fields.len() as i64).contains(&self.field_position)
        {
            return Err(value_error(
                "Query-block scalar requires an exact owned row field.",
            ));
        }
        let anchor = &self.occurrence.anchor;
        match &self.final_identity {
            None => {
                let window = matches!(
                    self.semantic_source,
                    S::ProjectSelectedWindowResultBinding(_) | S::ProjectModuleWindowOutputFact(_)
                );
                let local = matches!(anchor, A::ProjectIRStageFieldAnchor(a)
                    if Arc::ptr_eq(&a.producer, &self.occurrence.producer)
                        && a.field_position == self.field_position);
                if !window || !local {
                    return Err(value_error(
                        "Window scalar requires one plan-local field anchor.",
                    ));
                }
            }
            Some(identity) => {
                let reused = matches!(&self.semantic_source, S::ProjectCompletedOutputField(s)
                    if Arc::ptr_eq(&s.identity, identity))
                    && matches!(anchor, A::ProjectIRFieldAnchor(a) if Arc::ptr_eq(&a.identity, identity));
                if !reused {
                    return Err(value_error(
                        "Final scalar must reuse the exact Slice-12 identity.",
                    ));
                }
            }
        }
        Ok(())
    }
}

/// py: `_project/project_query_block_ir.py:843`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockEffectOutput {
    ProjectIRQueryBlockRowOutput(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>,
    ),
    ProjectIRQueryBlockScalarOutput(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockScalarOutput>,
    ),
    ProjectIRJoinRowOutput(
        std::sync::Arc<
            pietto_project_core::_project::project_ir_properties::ProjectIRJoinRowOutput,
        >,
    ),
}

/// py: `_project/project_query_block_ir.py:851`
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRQueryBlockEffectEvidence {
    pub output: crate::_project::project_query_block_ir::ProjectIRQueryBlockEffectOutput,
    pub determinism:
        pietto_project_core::_project::project_ir_properties::ProjectIRDeterminismEvidence,
    pub error_behavior:
        pietto_project_core::_project::project_ir_properties::ProjectIRErrorBehaviorEvidence,
    pub side_effects:
        pietto_project_core::_project::project_ir_properties::ProjectIRSideEffectEvidence,
    pub evaluation_count:
        pietto_project_core::_project::project_ir_properties::ProjectIREvaluationCountEvidence,
}
impl ProjectIRQueryBlockEffectEvidence {
    /// py: line 872: the four `init=False` postures are UNKNOWN; the output's exact type holds by
    /// construction.
    pub fn new(output: ProjectIRQueryBlockEffectOutput) -> Self {
        use pietto_project_core::_project::project_ir_properties as p;
        Self {
            output,
            determinism: p::ProjectIRDeterminismEvidence::Unknown,
            error_behavior: p::ProjectIRErrorBehaviorEvidence::Unknown,
            side_effects: p::ProjectIRSideEffectEvidence::Unknown,
            evaluation_count: p::ProjectIREvaluationCountEvidence::Unknown,
        }
    }
}

/// py: `_project/project_query_block_ir.py:882`
pub struct ProjectIRQueryBlockWindowPolicy {
    pub output:
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockScalarOutput>,
    pub evidence:
        crate::_project::project_query_block_ir::ProjectIRQueryBlockWindowSelectedEvidence,
    pub policy: Arc<pietto_semantic::semantic::window_semantics::WindowFunctionFramePolicy>,
}
impl PartialEq for ProjectIRQueryBlockWindowPolicy {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockWindowPolicy {}
impl std::hash::Hash for ProjectIRQueryBlockWindowPolicy {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockWindowPolicy {
    /// py: line 893 (`__post_init__` derives the `init=False` `policy`).
    pub fn new(
        output: Arc<ProjectIRQueryBlockScalarOutput>,
        evidence: ProjectIRQueryBlockWindowSelectedEvidence,
    ) -> Result<Arc<Self>, PyError> {
        use crate::py::ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtc4531f8 as Src;
        use pietto_project_core::_project::project_joined_windows::_Computation as C;
        use pietto_project_core::_project::window_semantics::WindowAnalysis as A;
        if output.final_identity.is_some() {
            return Err(crate::py::type_error(
                "Window policy requires one stage-local scalar output.",
            ));
        }
        let (valid, policy) = match &evidence {
            ProjectIRQueryBlockWindowSelectedEvidence::ProjectConcreteWindowComputation(c) => (
                matches!(&output.semantic_source, Src::ProjectSelectedWindowResultBinding(s) if Arc::ptr_eq(&s.computation, c)),
                Some(match &c.analysis {
                    C::WindowComputationAnalysis(a) => {
                        a.validated_specification.function_policy.clone()
                    }
                    C::AggregateWindowComputation(a) => {
                        a.validated_specification.function_policy.clone()
                    }
                }),
            ),
            ProjectIRQueryBlockWindowSelectedEvidence::ProjectModuleWindowOutputFact(f) => (
                matches!(&output.semantic_source, Src::ProjectModuleWindowOutputFact(s) if Arc::ptr_eq(s, f))
                    && f.project_fact.is_some(),
                f.project_fact.as_ref().map(|fact| match &fact.analysis {
                    A::WindowExpressionAnalysis(a) => {
                        a.validated_specification.function_policy.clone()
                    }
                    A::AggregateWindowAnalysis(a) => {
                        a.validated_specification.function_policy.clone()
                    }
                }),
            ),
        };
        match (valid, policy) {
            (true, Some(policy)) => Ok(Arc::new(Self {
                output,
                evidence,
                policy,
            })),
            _ => Err(value_error(
                "Window policy must retain exact semantic authority.",
            )),
        }
    }
}

/// py: `_project/project_query_block_ir.py:922`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRQueryBlockRelationOrdering {
    ProjectIRProvidedRelationOrdering(
        std::sync::Arc<
            pietto_project_core::_project::project_ir_properties::ProjectIRProvidedRelationOrdering,
        >,
    ),
    ProjectRelationOrdering(
        std::sync::Arc<
            pietto_project_core::_project::project_final_outputs::ProjectRelationOrdering,
        >,
    ),
}

/// py: `_project/project_query_block_ir.py:925`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRQueryBlockCardinality {
    ProjectIRProvidedCardinalityUpperBound(std::sync::Arc<pietto_project_core::_project::project_ir_properties::ProjectIRProvidedCardinalityUpperBound>),
    ProjectRelationLimit(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectRelationLimit>),
}

/// py: `_project/project_query_block_ir.py:928`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRQueryBlockOutputEffect {
    ProjectIREffectEvidence(
        std::sync::Arc<
            pietto_project_core::_project::project_ir_properties::ProjectIREffectEvidence,
        >,
    ),
    ProjectIRQueryBlockEffectEvidence(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockEffectEvidence>,
    ),
}

/// py: `_project/project_query_block_ir.py:934`
pub struct ProjectIRQueryBlockResultProperties {
    pub relational: std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    pub multiplicity: pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowMultiplicity,
    pub ordering: Option<crate::_project::project_query_block_ir::ProjectIRQueryBlockRelationOrdering>,
    pub cardinality: Option<crate::_project::project_query_block_ir::ProjectIRQueryBlockCardinality>,
    pub effect: crate::_project::project_query_block_ir::ProjectIRQueryBlockOutputEffect,
}
impl PartialEq for ProjectIRQueryBlockResultProperties {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockResultProperties {}
impl std::hash::Hash for ProjectIRQueryBlockResultProperties {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockResultProperties {
    /// py: line 943
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectIRQueryBlockCardinality as C;
        use ProjectIRQueryBlockOutputEffect as E;
        use ProjectIRQueryBlockRelationOrdering as O;
        if self.multiplicity != ProjectJoinedRowMultiplicity::Bag {
            return Err(value_error(
                "Query-block result requires exact BAG relational facts.",
            ));
        }
        let output = self.relational.output.py_id();
        if let Some(O::ProjectIRProvidedRelationOrdering(o)) = &self.ordering
            && o.output.py_id() != output
        {
            return Err(value_error(
                "Historical ordering must belong to the exact output.",
            ));
        }
        if let Some(C::ProjectIRProvidedCardinalityUpperBound(c)) = &self.cardinality
            && c.output.py_id() != output
        {
            return Err(value_error(
                "Historical cardinality must belong to the exact output.",
            ));
        }
        match &self.effect {
            E::ProjectIREffectEvidence(e) if e.output.py_id() != output => Err(value_error(
                "Historical effect must belong to the exact output.",
            )),
            E::ProjectIRQueryBlockEffectEvidence(e) if e.output.py_id() != output => Err(
                value_error("Query-block effect must belong to the exact output."),
            ),
            _ => Ok(()),
        }
    }
    /// py: line 977
    pub fn output(
        &self,
    ) -> pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput
    {
        self.relational.output.clone()
    }
    /// py: line 981
    pub fn row_count_upper_bound(&self) -> Option<i64> {
        match &self.cardinality {
            Some(ProjectIRQueryBlockCardinality::ProjectIRProvidedCardinalityUpperBound(c)) => {
                Some(c.upper_bound)
            }
            Some(ProjectIRQueryBlockCardinality::ProjectRelationLimit(c)) => {
                Some(c.row_count_upper_bound)
            }
            None => None,
        }
    }
}

/// py: `_project/project_query_block_ir.py:989`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockRowCompatibilityStatus {
    /// `SATISFIED`
    Satisfied,
    /// `NOT_SATISFIED`
    NotSatisfied,
}
impl ProjectIRQueryBlockRowCompatibilityStatus {
    pub const ALL: &'static [Self] = &[Self::Satisfied, Self::NotSatisfied];
    pub fn value(self) -> &'static str {
        match self {
            Self::Satisfied => "satisfied",
            Self::NotSatisfied => "not_satisfied",
        }
    }
}
impl PartialOrd for ProjectIRQueryBlockRowCompatibilityStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRQueryBlockRowCompatibilityStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_query_block_ir.py:995`
pub struct ProjectIRQueryBlockRowCompatibility {
    pub output: crate::_project::project_query_block_ir::ProjectIRActiveRowOutput,
    pub target:
        std::sync::Arc<pietto_project_core::_project::model::ProjectDeclarationOccurrenceIdentity>,
    pub expected_identities:
        Vec<std::sync::Arc<pietto_project_core::_project::model::ProjectModuleRowFieldIdentity>>,
    pub required_fields: Vec<std::sync::Arc<pietto_project_core::_project::model::ProjectRowField>>,
    pub status: crate::_project::project_query_block_ir::ProjectIRQueryBlockRowCompatibilityStatus,
}
impl PartialEq for ProjectIRQueryBlockRowCompatibility {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockRowCompatibility {}
impl std::hash::Hash for ProjectIRQueryBlockRowCompatibility {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockRowCompatibility {
    /// py: line 1008
    /// `__post_init__` derives `status` (an `init=False` field).
    pub fn new(
        output: ProjectIRActiveRowOutput,
        target: Arc<ProjectDeclarationOccurrenceIdentity>,
        expected_identities: Vec<
            Arc<pietto_project_core::_project::model::ProjectModuleRowFieldIdentity>,
        >,
        required_fields: Vec<Arc<pietto_project_core::_project::model::ProjectRowField>>,
    ) -> Result<Arc<Self>, PyError> {
        use pietto_project_core::_project::project_ir_properties::ProjectIRCurrentRowShape as Shape;
        let actual_identities = _active_output_identities(&output)?;
        let (relation, actual_fields): (_, Vec<_>) = match &output {
            ProjectIRActiveRowOutput::ProjectIRRelationRowOutput(o) => match &o.row_shape {
                Shape::ProjectIRRowShape(s) => (
                    s.relation.clone(),
                    s.fields.iter().map(|f| f.evidence.clone()).collect(),
                ),
                // An empty stage row reaches `row_shape.relation`, an AttributeError in Python.
                Shape::ProjectIRStageRowShape(_) => {
                    panic!(
                        "AttributeError: 'ProjectIRStageRowShape' object has no attribute 'relation'"
                    )
                }
            },
            ProjectIRActiveRowOutput::ProjectIRQueryBlockRowOutput(o) => (
                o.row_shape.relation.clone(),
                o.row_shape
                    .fields
                    .iter()
                    .map(|f| f.evidence.clone())
                    .collect(),
            ),
        };
        let compatible = *relation.identity == *target
            && actual_identities == expected_identities
            && actual_fields.len() == required_fields.len()
            && actual_fields
                .iter()
                .zip(&required_fields)
                .all(|(actual, required)| {
                    actual.resolved_type == required.resolved_type
                        && actual.nullability == required.nullability
                });
        Ok(Arc::new(Self {
            output,
            target,
            expected_identities,
            required_fields,
            status: if compatible {
                ProjectIRQueryBlockRowCompatibilityStatus::Satisfied
            } else {
                ProjectIRQueryBlockRowCompatibilityStatus::NotSatisfied
            },
        }))
    }
    /// py: line 1055
    pub fn satisfied(&self) -> bool {
        self.status == ProjectIRQueryBlockRowCompatibilityStatus::Satisfied
    }
}

/// py: `_project/project_query_block_ir.py:1059`
pub fn _active_output_identities(
    output: &ProjectIRActiveRowOutput,
) -> Result<Vec<Arc<pietto_project_core::_project::model::ProjectModuleRowFieldIdentity>>, PyError>
{
    use pietto_project_core::_project::project_ir_properties::ProjectIRCurrentRowShape as Shape;
    let (identities, count): (Vec<_>, usize) = match output {
        ProjectIRActiveRowOutput::ProjectIRRelationRowOutput(o) => match &o.row_shape {
            Shape::ProjectIRRowShape(s) => (
                s.fields.iter().map(|f| f.anchor.identity.clone()).collect(),
                s.fields.len(),
            ),
            Shape::ProjectIRStageRowShape(s) => (Vec::new(), s.fields.len()),
        },
        ProjectIRActiveRowOutput::ProjectIRQueryBlockRowOutput(o) => (
            o.row_shape
                .fields
                .iter()
                .filter_map(
                    |field| match (&field.final_identity, &field.semantic_source) {
                        (Some(identity), _) => Some(identity.clone()),
                        (
                            None,
                            ProjectIRQueryBlockSemanticFieldSource::ProjectCompletedOutputField(s),
                        ) => Some(s.identity.clone()),
                        (None, _) => None,
                    },
                )
                .collect(),
            o.row_shape.fields.len(),
        ),
    };
    if identities.len() != count {
        return Err(value_error(
            "Active final output requires canonical field identities.",
        ));
    }
    Ok(identities)
}

/// py: `_project/project_query_block_ir.py:1085`
pub struct ProjectIRQueryBlockRelationInputEdge {
    pub dependency: std::sync::Arc<
        pietto_project_core::_project::project_completion::ProjectCompletionDependency,
    >,
    pub authority:
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRResolvedRelationAnchor>,
    pub producer: std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
    >,
    pub consumer:
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeOccurrence>,
    pub input_slot:
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRInputSlotOccurrence>,
    pub r#use: std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRUseOccurrence>,
    pub compatibility: std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockRowCompatibility,
    >,
}
impl PartialEq for ProjectIRQueryBlockRelationInputEdge {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockRelationInputEdge {}
impl std::hash::Hash for ProjectIRQueryBlockRelationInputEdge {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockRelationInputEdge {
    /// py: line 1108
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleFactOccurrenceRole as Role;
        use pietto_project_core::_project::project_ir::ProjectIRUseAnchor;
        use pietto_project_core::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Evidence;
        let output = self.producer.output();
        let resolution_exact = matches!(&self.dependency.evidence,
            Evidence::ProjectResolvedModuleRelationReference(e) if Arc::ptr_eq(e, &self.authority.resolution));
        if !resolution_exact
            || *self.authority.reference.owner != *self.consumer.anchor.identity
            || row_output_relation(&output).is_none_or(|r| *self.authority.target != *r.identity)
        {
            return Err(value_error(
                "Relation-input edge requires exact dependency authority.",
            ));
        }
        let occurrence = row_output_occurrence(&output);
        if !Arc::ptr_eq(&self.input_slot.consumer, &self.consumer)
            || self.input_slot.input_ordinal != 0
            || occurrence.is_none_or(|o| !Arc::ptr_eq(&self.r#use.output, &o))
            || !Arc::ptr_eq(&self.r#use.slot, &self.input_slot)
            || !matches!(&self.r#use.anchor, ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(a) if Arc::ptr_eq(a, &self.authority))
            || self.r#use.role != Role::RelationInput
            || self.r#use.source_order != 0
        {
            return Err(value_error(
                "Relation-input edge requires exact structural endpoints.",
            ));
        }
        if self.compatibility.output.py_id() != output.py_id() || !self.compatibility.satisfied() {
            return Err(value_error(
                "Relation-input edge requires proven row compatibility.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_query_block_ir.py:1137`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockTerminalReason {
    /// `SEMANTIC_OUTPUT_NON_CONCRETE`
    SemanticOutputNonConcrete,
    /// `ACTIVE_UPSTREAM_IR_NON_CONCRETE`
    ActiveUpstreamIrNonConcrete,
    /// `ACTIVE_UPSTREAM_ROW_INCOMPATIBLE`
    ActiveUpstreamRowIncompatible,
    /// `EFFECTIVE_JOIN_INPUT_REBIND_UNSUPPORTED`
    EffectiveJoinInputRebindUnsupported,
    /// `CURRENT_JOIN_COMPOSITION_UNSUPPORTED`
    CurrentJoinCompositionUnsupported,
    /// `ACTIVE_INPUTS_IR_NON_CONCRETE`
    ActiveInputsIrNonConcrete,
    /// `INVALID_SINGLE_MATCH`
    InvalidSingleMatch,
}
impl ProjectIRQueryBlockTerminalReason {
    pub const ALL: &'static [Self] = &[
        Self::SemanticOutputNonConcrete,
        Self::ActiveUpstreamIrNonConcrete,
        Self::ActiveUpstreamRowIncompatible,
        Self::EffectiveJoinInputRebindUnsupported,
        Self::CurrentJoinCompositionUnsupported,
        Self::ActiveInputsIrNonConcrete,
        Self::InvalidSingleMatch,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::SemanticOutputNonConcrete => "semantic_output_non_concrete",
            Self::ActiveUpstreamIrNonConcrete => "active_upstream_ir_non_concrete",
            Self::ActiveUpstreamRowIncompatible => "active_upstream_row_incompatible",
            Self::EffectiveJoinInputRebindUnsupported => "effective_join_input_rebind_unsupported",
            Self::CurrentJoinCompositionUnsupported => "current_join_composition_unsupported",
            Self::ActiveInputsIrNonConcrete => "active_inputs_ir_non_concrete",
            Self::InvalidSingleMatch => "invalid_single_match",
        }
    }
}
impl PartialOrd for ProjectIRQueryBlockTerminalReason {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRQueryBlockTerminalReason {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_query_block_ir.py:1149`
pub type ProjectIRQueryBlockSemanticEntry =
    pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry;

/// py: `_project/project_query_block_ir.py:1152`
pub fn _active_root_operator_kind(
    entry: &Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
) -> ProjectIRQueryBlockOperatorKind {
    use ProjectIRQueryBlockOperatorKind as K;
    if entry.limit.is_some() {
        K::ProjectIRLogicalOperatorKind(ProjectIRLogicalOperatorKind::Limit)
    } else if entry.ordering.is_some() {
        K::ProjectIRLogicalOperatorKind(ProjectIRLogicalOperatorKind::RelationOrdering)
    } else if entry.row_domain.distinct.is_some() {
        K::ProjectIRQueryBlockOperatorExtensionKind(
            ProjectIRQueryBlockOperatorExtensionKind::Distinct,
        )
    } else {
        K::ProjectIRLogicalOperatorKind(ProjectIRLogicalOperatorKind::FinalProjection)
    }
}

/// py: `_project/project_query_block_ir.py:1165`
pub struct ProjectIRReusedEffectiveOutput {
    pub semantic_entry: std::sync::Arc<
        pietto_project_core::_project::project_completion::ProjectExistingEffectiveOutput,
    >,
    pub starting_allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub ending_allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub active_output: std::sync::Arc<
        pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput,
    >,
    pub active_properties: std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
    >,
}
impl PartialEq for ProjectIRReusedEffectiveOutput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRReusedEffectiveOutput {}
impl std::hash::Hash for ProjectIRReusedEffectiveOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRReusedEffectiveOutput {
    /// py: line 1178
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let entry = &self.semantic_entry;
        if !Arc::ptr_eq(&self.ending_allocation, &self.starting_allocation)
            || !Arc::ptr_eq(&self.active_output, &entry.output)
            || !Arc::ptr_eq(&self.active_output, &entry.fragment.root_relation_output)
            || !Arc::ptr_eq(&self.active_properties.relational, &entry.properties)
            || self.active_properties.output().py_id() != self.active_output.py_id()
        {
            return Err(value_error(
                "Historical reuse requires exact roots and zero allocation.",
            ));
        }
        Ok(())
    }
    /// py: line 1192
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        self.semantic_entry.owner.clone()
    }
    /// py: line 1196
    pub fn output(
        &self,
    ) -> Arc<pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput> {
        self.active_output.clone()
    }
    /// py: line 1200
    pub fn result_properties(&self) -> Arc<ProjectIRQueryBlockResultProperties> {
        self.active_properties.clone()
    }
}

/// py: `_project/project_query_block_ir.py:1205`
pub struct ProjectIRReboundExistingOutput {
    pub semantic_entry: std::sync::Arc<pietto_project_core::_project::project_completion::ProjectExistingEffectiveOutput>,
    pub rebuilt_fragment: std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRConcreteSingleRelationFragment>,
    pub starting_allocation: std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState>,
    pub ending_allocation: std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState>,
    pub relation_input: std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRelationInputEdge>,
    pub aggregate_contexts: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext>>,
    pub row_properties: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties>>,
    pub active_output: std::sync::Arc<pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput>,
    pub active_properties: std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties>,
}
impl PartialEq for ProjectIRReboundExistingOutput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRReboundExistingOutput {}
impl std::hash::Hash for ProjectIRReboundExistingOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRReboundExistingOutput {
    /// py: line 1226
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let fragment = &self.rebuilt_fragment;
        let historical = &self.semantic_entry.fragment;
        if Arc::ptr_eq(fragment, historical)
            || !Arc::ptr_eq(&fragment.semantic_facts(), &historical.semantic_facts())
            || !Arc::ptr_eq(&fragment.starting_allocation, &self.starting_allocation)
            || !Arc::ptr_eq(
                &self.relation_input.consumer,
                &_relation_input_node(fragment)?,
            )
        {
            return Err(value_error(
                "Rebound output requires exact historical semantic roots.",
            ));
        }
        let (ending, built) = (&self.ending_allocation, &fragment.ending_allocation);
        if !Arc::ptr_eq(&ending.scope, &self.starting_allocation.scope)
            || ending.next_plan_node_position != built.next_plan_node_position
            || ending.next_output_value_position != built.next_output_value_position
            || ending.next_input_slot_position != built.next_input_slot_position + 1
            || ending.next_use_position != built.next_use_position + 1
            || self.relation_input.input_slot.r#ref.position != built.next_input_slot_position
            || self.relation_input.r#use.r#ref.position != built.next_use_position
        {
            return Err(value_error(
                "Rebound edge must continue the fragment allocation.",
            ));
        }
        let row_outputs = _fragment_row_outputs(fragment)?;
        if self.row_properties.len() != row_outputs.len()
            || self
                .row_properties
                .iter()
                .zip(&row_outputs)
                .any(|(item, output)| item.output().py_id() != output.py_id())
        {
            return Err(value_error(
                "Rebound properties must cover every operator row once.",
            ));
        }
        if !Arc::ptr_eq(&self.active_output, &fragment.root_relation_output)
            || !Arc::ptr_eq(&self.active_output.occurrence.producer, &fragment.root)
            || row_outputs
                .iter()
                .filter(|o| Arc::ptr_eq(o, &self.active_output))
                .count()
                != 1
        {
            return Err(value_error(
                "Rebound output requires an explicit active row root.",
            ));
        }
        if self.active_properties.output().py_id() != self.active_output.py_id()
            || self
                .row_properties
                .iter()
                .filter(|p| Arc::ptr_eq(p, &self.active_properties))
                .count()
                != 1
        {
            return Err(value_error(
                "Rebound output requires an explicit active property root.",
            ));
        }
        let group_operators: Vec<_> = fragment
            .logical_stage
            .operators
            .iter()
            .filter(|o| o.kind == ProjectIRLogicalOperatorKind::GroupAggregate)
            .collect();
        if self.aggregate_contexts.len() != group_operators.len()
            || self.aggregate_contexts.iter().zip(&group_operators).any(|(context, operator)| {
                !matches!(&context.operator, ProjectIRQueryBlockAggregateOperator::ProjectIRLogicalOperatorOccurrence(o) if Arc::ptr_eq(o, operator))
            })
        {
            return Err(value_error(
                "Rebound aggregate contexts must retain exact operators.",
            ));
        }
        Ok(())
    }
    /// py: line 1292
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        self.semantic_entry.owner.clone()
    }
    /// py: line 1296
    pub fn output(
        &self,
    ) -> Arc<pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput> {
        self.active_output.clone()
    }
    /// py: line 1300
    pub fn result_properties(&self) -> Arc<ProjectIRQueryBlockResultProperties> {
        self.active_properties.clone()
    }
}

/// py: `_project/project_query_block_ir.py:1305`
pub struct ProjectIRCompletedQueryBlockOutput {
    pub semantic_entry: std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput>,
    pub source_properties: std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    pub starting_allocation: std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState>,
    pub ending_allocation: std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState>,
    pub operators: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence>>,
    pub row_outputs: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>>,
    pub scalar_outputs: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockScalarOutput>>,
    pub input_slots: Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRInputSlotOccurrence>>,
    pub uses: Vec<crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrence>,
    pub aggregate_contexts: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext>>,
    pub window_policies: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockWindowPolicy>>,
    pub effects: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockEffectEvidence>>,
    pub row_properties: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties>>,
    pub active_output: std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>,
    pub active_properties: std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties>,
    pub relation_input: Option<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRelationInputEdge>>,
    pub join_prefix: Option<std::sync::Arc<crate::_project::project_query_block_ir_algebra::ProjectIRComposedJoinPrefix>>,
    pub join_properties: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties>>,
}
impl PartialEq for ProjectIRCompletedQueryBlockOutput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRCompletedQueryBlockOutput {}
impl std::hash::Hash for ProjectIRCompletedQueryBlockOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRCompletedQueryBlockOutput {
    /// py: line 1335
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.operators.is_empty()
            || self.operators.len() != self.row_outputs.len()
            || self
                .operators
                .iter()
                .zip(&self.row_outputs)
                .any(|(operator, output)| !Arc::ptr_eq(&output.occurrence.producer, &operator.node))
        {
            return Err(value_error(
                "Completed query-block output requires every operator row.",
            ));
        }
        if self.input_slots.len() != self.operators.len() || self.uses.len() != self.operators.len()
        {
            return Err(value_error(
                "Every completed unary operator requires one direct use.",
            ));
        }
        let mut positions: Vec<i64> = self
            .output_occurrences_unsorted()
            .iter()
            .map(|item| item.r#ref.position)
            .collect();
        positions.sort_unstable();
        let dense = (self.starting_allocation.next_output_value_position
            ..self.ending_allocation.next_output_value_position)
            .collect::<Vec<i64>>();
        if positions.windows(2).any(|w| w[0] == w[1]) || positions != dense {
            return Err(value_error(
                "Completed outputs must continue dense allocation.",
            ));
        }
        let owned: Vec<usize> = self
            .row_outputs
            .iter()
            .map(PyId::py_id)
            .chain(self.scalar_outputs.iter().map(PyId::py_id))
            .collect();
        if self
            .effects
            .iter()
            .any(|effect| !owned.contains(&effect.output.py_id()))
            || self.effects.len() != self.row_outputs.len() + self.scalar_outputs.len()
        {
            return Err(value_error(
                "Every completed output requires one unknown effect.",
            ));
        }
        if self.row_properties.len() != self.row_outputs.len()
            || self
                .row_properties
                .iter()
                .zip(&self.row_outputs)
                .any(|(properties, output)| properties.output().py_id() != output.py_id())
        {
            return Err(value_error(
                "Completed properties must cover every row output.",
            ));
        }
        let active_kind = _active_root_operator_kind(&self.semantic_entry);
        let active_operators: Vec<_> = self
            .operators
            .iter()
            .filter(|operator| operator.kind == active_kind)
            .collect();
        if active_operators.len() != 1
            || self
                .row_outputs
                .iter()
                .filter(|output| Arc::ptr_eq(output, &self.active_output))
                .count()
                != 1
            || !Arc::ptr_eq(
                &self.active_output.occurrence.producer,
                &active_operators[0].node,
            )
            || *self.active_output.row_shape.relation.identity
                != *_declaration_identity(&self.semantic_entry.owner)
        {
            return Err(value_error(
                "Completed output requires an explicit active row root.",
            ));
        }
        if self.active_properties.output().py_id() != self.active_output.py_id()
            || self
                .row_properties
                .iter()
                .filter(|properties| Arc::ptr_eq(properties, &self.active_properties))
                .count()
                != 1
        {
            return Err(value_error(
                "Completed output requires an explicit active property root.",
            ));
        }
        let relation_input = ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(
            ProjectIRLogicalOperatorKind::RelationInput,
        );
        match &self.semantic_entry.root {
            ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_) => {
                let exact = self.operators[0].kind == relation_input
                    && self.relation_input.as_ref().is_some_and(|edge| {
                        Arc::ptr_eq(&edge.consumer, &self.operators[0].node)
                            && Arc::ptr_eq(&edge.producer.relational, &self.source_properties)
                    });
                if !exact {
                    return Err(value_error(
                        "Replay output requires one exact RELATION_INPUT edge.",
                    ));
                }
            }
            ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_) => {
                if self.operators[0].kind == relation_input || self.relation_input.is_some() {
                    return Err(value_error(
                        "Joined tail cannot manufacture RELATION_INPUT.",
                    ));
                }
            }
        }
        if let Some(prefix) = &self.join_prefix {
            if !Arc::ptr_eq(&prefix.semantic_entry, &self.semantic_entry)
                || !Arc::ptr_eq(&prefix.starting_allocation, &self.starting_allocation)
                || self.join_properties.len() != prefix.joins.len()
                || self
                    .join_properties
                    .iter()
                    .zip(&prefix.joins)
                    .any(|(p, j)| p.output().py_id() != j.output.py_id())
                || !self.join_properties.iter().any(|p| {
                    Arc::ptr_eq(&p.relational, &self.source_properties)
                        && p.output().py_id() == prefix.final_join.output.py_id()
                })
            {
                return Err(value_error(
                    "Completed tail requires its exact composed JOIN prefix.",
                ));
            }
        } else if !self.join_properties.is_empty() {
            return Err(value_error(
                "JOIN properties require their exact composed prefix.",
            ));
        }
        if !Arc::ptr_eq(
            &self.ending_allocation.scope,
            &self.starting_allocation.scope,
        ) {
            return Err(value_error(
                "Completed query-block allocation requires one scope.",
            ));
        }
        Ok(())
    }
    /// The prefix, row and scalar occurrences in construction order.
    fn output_occurrences_unsorted(
        &self,
    ) -> Vec<Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence>> {
        let prefix = self
            .join_prefix
            .as_ref()
            .map(|p| p.outputs())
            .unwrap_or_default();
        prefix
            .into_iter()
            .chain(self.row_outputs.iter().map(|item| item.occurrence.clone()))
            .chain(
                self.scalar_outputs
                    .iter()
                    .map(|item| item.occurrence.clone()),
            )
            .collect()
    }
    /// py: line 1449
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        self.semantic_entry.owner.clone()
    }
    /// py: line 1453
    pub fn output(&self) -> Arc<ProjectIRQueryBlockRowOutput> {
        self.active_output.clone()
    }
    /// py: line 1457
    pub fn result_properties(&self) -> Arc<ProjectIRQueryBlockResultProperties> {
        self.active_properties.clone()
    }
    /// py: line 1461
    pub fn nodes(&self) -> Vec<Arc<ProjectIRPlanNodeOccurrence>> {
        let prefix = self
            .join_prefix
            .as_ref()
            .map(|p| p.nodes())
            .unwrap_or_default();
        prefix
            .into_iter()
            .chain(self.operators.iter().map(|item| item.node.clone()))
            .collect()
    }
    /// py: line 1468
    pub fn output_occurrences(
        &self,
    ) -> Vec<Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence>> {
        let mut items = self.output_occurrences_unsorted();
        items.sort_by_key(|item| item.r#ref.position);
        items
    }
}

/// py: `_project/project_query_block_ir.py:1482`
pub struct ProjectIRSetOperandInput {
    pub source:
        std::sync::Arc<pietto_project_core::_project::project_set_operations::ProjectSetOperandUse>,
    pub producer: crate::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
    pub r#use:
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRSetInputUseOccurrence>,
}
impl PartialEq for ProjectIRSetOperandInput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRSetOperandInput {}
impl std::hash::Hash for ProjectIRSetOperandInput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRSetOperandInput {
    /// py: line 1487
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.source.authority.entry.py_id() != self.producer.semantic_entry_id()
            || !Arc::ptr_eq(&self.source.authority.owner, &self.producer.owner())
            || !Arc::ptr_eq(
                &self.r#use.output,
                &self.producer.active_output_occurrence(),
            )
            || self.r#use.slot.input_ordinal != self.source.resolution.reference.operand_ordinal
        {
            return Err(value_error(
                "Set input requires its exact authored use and active producer.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_query_block_ir.py:1501`
pub struct ProjectIRCompletedSetOperationOutput {
    pub semantic_entry: std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedSetOutput,
    >,
    pub starting_allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub ending_allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub operator: std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence,
    >,
    pub operands:
        Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRSetOperandInput>>,
    pub active_output:
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>,
    pub active_properties: std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
    >,
}
impl PartialEq for ProjectIRCompletedSetOperationOutput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRCompletedSetOperationOutput {}
impl std::hash::Hash for ProjectIRCompletedSetOperationOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRCompletedSetOperationOutput {
    /// py: line 1510
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let fields_inexact = {
            let fields = &self.active_output.row_shape.fields;
            fields.len() != self.semantic_entry.fields.len()
        || fields.iter().zip(&self.semantic_entry.fields).any(|(field, semantic)| {
            !matches!(&field.semantic_source, ProjectIRQueryBlockSemanticFieldSource::ProjectCompletedSetOutputField(s) if Arc::ptr_eq(s, semantic))
                || !Arc::ptr_eq(&field.evidence, &semantic.field)
                || !field.final_identity.as_ref().is_some_and(|i| Arc::ptr_eq(i, &semantic.identity))
        })
        };
        if !matches!(&self.operator.evidence, ProjectIRQueryBlockOperatorEvidence::ProjectCompletedSetOutput(e) if Arc::ptr_eq(e, &self.semantic_entry))
            || self.operator.kind
                != ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind(
                    ProjectIRQueryBlockOperatorExtensionKind::SetOperation,
                )
            || !Arc::ptr_eq(&self.active_output.row_shape.operator, &self.operator)
            || self.active_properties.output().py_id() != self.active_output.py_id()
            || self.operands.len() != self.semantic_entry.root.uses.len()
            || self
                .operands
                .iter()
                .zip(&self.semantic_entry.root.uses)
                .any(|(item, source)| {
                    !Arc::ptr_eq(&item.source, source)
                        || !Arc::ptr_eq(&item.r#use.slot.consumer, &self.operator.node)
                })
            || fields_inexact
        {
            return Err(value_error(
                "Set IR requires complete exact non-SELECT output/input maps.",
            ));
        }
        Ok(())
    }
    /// py: line 1544
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        self.semantic_entry.owner()
    }
    /// py: line 1548
    pub fn output(&self) -> Arc<ProjectIRQueryBlockRowOutput> {
        self.active_output.clone()
    }
    /// py: line 1552
    pub fn result_properties(&self) -> Arc<ProjectIRQueryBlockResultProperties> {
        self.active_properties.clone()
    }
    /// py: line 1556
    pub fn nodes(&self) -> Vec<Arc<ProjectIRPlanNodeOccurrence>> {
        vec![self.operator.node.clone()]
    }
    /// py: line 1560
    pub fn output_occurrences(
        &self,
    ) -> Vec<Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence>> {
        vec![self.active_output.occurrence.clone()]
    }
    /// py: line 1564
    pub fn input_slots(&self) -> Vec<Arc<ProjectIRInputSlotOccurrence>> {
        self.operands
            .iter()
            .map(|item| item.r#use.slot.clone())
            .collect()
    }
    /// py: line 1568
    pub fn uses(
        &self,
    ) -> Vec<Arc<pietto_project_core::_project::project_ir::ProjectIRSetInputUseOccurrence>> {
        self.operands
            .iter()
            .map(|item| item.r#use.clone())
            .collect()
    }
}

/// py: `_project/project_query_block_ir.py:1573`
pub struct ProjectIRCompletedValuesOutput {
    pub semantic_entry: std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutput,
    >,
    pub starting_allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub ending_allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub operator: std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence,
    >,
    pub active_output:
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>,
    pub active_properties: std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
    >,
}
impl PartialEq for ProjectIRCompletedValuesOutput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRCompletedValuesOutput {}
impl std::hash::Hash for ProjectIRCompletedValuesOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRCompletedValuesOutput {
    /// py: line 1583
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let fields_inexact = {
            let fields = &self.active_output.row_shape.fields;
            fields.len() != self.semantic_entry.fields.len()
        || fields.iter().zip(&self.semantic_entry.fields).any(|(field, semantic)| {
            !matches!(&field.semantic_source, ProjectIRQueryBlockSemanticFieldSource::ProjectCompletedValuesOutputField(s) if Arc::ptr_eq(s, semantic))
                || !Arc::ptr_eq(&field.evidence, &semantic.field)
                || !field.final_identity.as_ref().is_some_and(|i| Arc::ptr_eq(i, &semantic.identity))
                || field.introduction_use.is_some()
        })
        };
        if !matches!(&self.operator.evidence, ProjectIRQueryBlockOperatorEvidence::ProjectCompletedValuesOutput(e) if Arc::ptr_eq(e, &self.semantic_entry))
            || self.operator.kind
                != ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind(
                    ProjectIRQueryBlockOperatorExtensionKind::Values,
                )
            || !Arc::ptr_eq(&self.active_output.row_shape.operator, &self.operator)
            || self.active_properties.output().py_id() != self.active_output.py_id()
            || fields_inexact
        {
            return Err(value_error(
                "VALUES IR requires its exact typed zero-input output.",
            ));
        }
        Ok(())
    }
    /// py: line 1607
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        self.semantic_entry.owner()
    }
    /// py: line 1611
    pub fn output(&self) -> Arc<ProjectIRQueryBlockRowOutput> {
        self.active_output.clone()
    }
    /// py: line 1615
    pub fn result_properties(&self) -> Arc<ProjectIRQueryBlockResultProperties> {
        self.active_properties.clone()
    }
    /// py: line 1619
    pub fn nodes(&self) -> Vec<Arc<ProjectIRPlanNodeOccurrence>> {
        vec![self.operator.node.clone()]
    }
    /// py: line 1623
    pub fn output_occurrences(
        &self,
    ) -> Vec<Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence>> {
        vec![self.active_output.occurrence.clone()]
    }
    /// py: line 1627
    pub fn input_slots(&self) -> Vec<Arc<ProjectIRInputSlotOccurrence>> {
        Vec::new()
    }
    /// py: line 1631
    pub fn uses(&self) {}
}

/// The terminal's `blocker` (an `object` field): the causal evidence each reason retains.
#[derive(Clone)]
pub enum ProjectIRQueryBlockTerminalBlocker {
    /// `SEMANTIC_OUTPUT_NON_CONCRETE`: the semantic entry itself.
    SemanticEntry(ProjectIRQueryBlockSemanticEntry),
    /// `ACTIVE_UPSTREAM_IR_NON_CONCRETE`: the upstream terminal.
    Terminal(Arc<ProjectIRQueryBlockTerminal>),
    /// `ACTIVE_INPUTS_IR_NON_CONCRETE`: the input terminals (a tuple).
    Terminals(Vec<Arc<ProjectIRQueryBlockTerminal>>),
    /// `INVALID_SINGLE_MATCH`: the invalid assessments (a tuple).
    SingleMatches(
        Vec<Arc<pietto_project_core::_project::project_single_match::ProjectSingleMatchAssessment>>,
    ),
    /// `ACTIVE_UPSTREAM_ROW_INCOMPATIBLE`: the unsatisfied compatibility.
    RowCompatibility(Arc<ProjectIRQueryBlockRowCompatibility>),
    /// `CURRENT_JOIN_COMPOSITION_UNSUPPORTED`: the regions (a tuple).
    JoinRegions(
        Vec<Arc<pietto_project_core::_project::project_current_joins::ProjectCurrentJoinRegion>>,
    ),
    /// `EFFECTIVE_JOIN_INPUT_REBIND_UNSUPPORTED`: the JOIN input uses (a tuple).
    JoinInputUses(
        Vec<Arc<pietto_project_core::_project::project_ir::ProjectIRJoinInputUseOccurrence>>,
    ),
}

/// py: `_project/project_query_block_ir.py:1636`
pub struct ProjectIRQueryBlockTerminal {
    pub semantic_entry: crate::_project::project_query_block_ir::ProjectIRQueryBlockSemanticEntry,
    pub reason: crate::_project::project_query_block_ir::ProjectIRQueryBlockTerminalReason,
    pub blocker: ProjectIRQueryBlockTerminalBlocker,
    pub starting_allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub ending_allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub output: (),
    pub result_properties: (),
}
impl PartialEq for ProjectIRQueryBlockTerminal {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockTerminal {}
impl std::hash::Hash for ProjectIRQueryBlockTerminal {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockTerminal {
    /// py: line 1651
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectIRQueryBlockTerminalBlocker as B;
        use ProjectIRQueryBlockTerminalReason as R;
        use pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as E;
        if !Arc::ptr_eq(&self.ending_allocation, &self.starting_allocation) {
            return Err(value_error("IR terminal must allocate zero Slice-14 refs."));
        }
        let completed = matches!(self.semantic_entry, E::ProjectCompletedEffectiveOutput(_));
        let valid = match (self.reason, &self.blocker) {
            (R::SemanticOutputNonConcrete, B::SemanticEntry(blocker)) => {
                matches!(
                    self.semantic_entry,
                    E::ProjectEffectiveOutputTerminal(_)
                        | E::ProjectEffectiveOutputCompletionTerminal(_)
                ) && blocker.py_id() == self.semantic_entry.py_id()
            }
            (R::ActiveUpstreamIrNonConcrete, B::Terminal(_)) => true,
            (R::ActiveInputsIrNonConcrete, B::Terminals(items)) => !items.is_empty(),
            (R::InvalidSingleMatch, B::SingleMatches(items)) => {
                let owner = self.owner();
                !items.is_empty()
                    && items.iter().all(|item| {
                        item.state
                            == pietto_project_core::_project::project_single_match::ProjectSingleMatchState::Invalid
                            && Arc::ptr_eq(&item.request.owner, &owner)
                    })
            }
            (R::ActiveUpstreamRowIncompatible, B::RowCompatibility(c)) => !c.satisfied(),
            (R::CurrentJoinCompositionUnsupported, B::JoinRegions(items)) => {
                completed && !items.is_empty()
            }
            (R::EffectiveJoinInputRebindUnsupported, B::JoinInputUses(items)) => {
                completed && !items.is_empty()
            }
            _ => false,
        };
        if !valid {
            return Err(value_error(
                "IR terminal reason must retain exact causal evidence.",
            ));
        }
        Ok(())
    }
    /// py: line 1736
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        use pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as E;
        match &self.semantic_entry {
            E::ProjectExistingEffectiveOutput(e) => e.owner.clone(),
            E::ProjectEffectiveOutputTerminal(e) => e.owner.clone(),
            E::ProjectCompletedEffectiveOutput(e) => e.owner.clone(),
            E::ProjectCompletedSetOutput(e) => e.owner(),
            E::ProjectCompletedValuesOutput(e) => e.owner(),
            E::ProjectEffectiveOutputCompletionTerminal(e) => e.owner.clone(),
        }
    }
}

/// py: `_project/project_query_block_ir.py:1740`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockEntry {
    ProjectIRReusedEffectiveOutput(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRReusedEffectiveOutput>,
    ),
    ProjectIRReboundExistingOutput(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRReboundExistingOutput>,
    ),
    ProjectIRCompletedQueryBlockOutput(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRCompletedQueryBlockOutput>,
    ),
    ProjectIRCompletedSetOperationOutput(
        std::sync::Arc<
            crate::_project::project_query_block_ir::ProjectIRCompletedSetOperationOutput,
        >,
    ),
    ProjectIRCompletedValuesOutput(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRCompletedValuesOutput>,
    ),
    ProjectIRQueryBlockTerminal(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockTerminal>,
    ),
}
impl ProjectIRQueryBlockEntry {
    /// `id(entry.semantic_entry)`.
    pub fn semantic_entry_id(&self) -> usize {
        match self {
            Self::ProjectIRReusedEffectiveOutput(e) => e.semantic_entry.py_id(),
            Self::ProjectIRReboundExistingOutput(e) => e.semantic_entry.py_id(),
            Self::ProjectIRCompletedQueryBlockOutput(e) => e.semantic_entry.py_id(),
            Self::ProjectIRCompletedSetOperationOutput(e) => e.semantic_entry.py_id(),
            Self::ProjectIRCompletedValuesOutput(e) => e.semantic_entry.py_id(),
            Self::ProjectIRQueryBlockTerminal(e) => e.semantic_entry.py_id(),
        }
    }
    /// The entry as a concrete entry; None for a terminal.
    pub fn concrete(&self) -> Option<ProjectIRConcreteQueryBlockEntry> {
        use ProjectIRConcreteQueryBlockEntry as C;
        Some(match self {
            Self::ProjectIRReusedEffectiveOutput(e) => C::ProjectIRReusedEffectiveOutput(e.clone()),
            Self::ProjectIRReboundExistingOutput(e) => C::ProjectIRReboundExistingOutput(e.clone()),
            Self::ProjectIRCompletedQueryBlockOutput(e) => {
                C::ProjectIRCompletedQueryBlockOutput(e.clone())
            }
            Self::ProjectIRCompletedSetOperationOutput(e) => {
                C::ProjectIRCompletedSetOperationOutput(e.clone())
            }
            Self::ProjectIRCompletedValuesOutput(e) => C::ProjectIRCompletedValuesOutput(e.clone()),
            Self::ProjectIRQueryBlockTerminal(_) => return None,
        })
    }
    /// `entry.owner`.
    pub fn owner(&self) -> Arc<ProjectDeclarationOccurrence> {
        match self {
            Self::ProjectIRReusedEffectiveOutput(e) => e.owner(),
            Self::ProjectIRReboundExistingOutput(e) => e.owner(),
            Self::ProjectIRCompletedQueryBlockOutput(e) => e.owner(),
            Self::ProjectIRCompletedSetOperationOutput(e) => e.owner(),
            Self::ProjectIRCompletedValuesOutput(e) => e.owner(),
            Self::ProjectIRQueryBlockTerminal(e) => e.owner(),
        }
    }
    /// `entry.output`: None exactly for a terminal.
    pub fn output(&self) -> Option<ProjectIRActiveRowOutput> {
        use ProjectIRActiveRowOutput as O;
        Some(match self {
            Self::ProjectIRReusedEffectiveOutput(e) => O::ProjectIRRelationRowOutput(e.output()),
            Self::ProjectIRReboundExistingOutput(e) => O::ProjectIRRelationRowOutput(e.output()),
            Self::ProjectIRCompletedQueryBlockOutput(e) => {
                O::ProjectIRQueryBlockRowOutput(e.output())
            }
            Self::ProjectIRCompletedSetOperationOutput(e) => {
                O::ProjectIRQueryBlockRowOutput(e.output())
            }
            Self::ProjectIRCompletedValuesOutput(e) => O::ProjectIRQueryBlockRowOutput(e.output()),
            Self::ProjectIRQueryBlockTerminal(_) => return None,
        })
    }
}

impl ProjectIRActiveRowOutput {
    /// The output as a relational row output.
    pub fn relational(
        &self,
    ) -> pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput
    {
        use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as R;
        match self {
            Self::ProjectIRRelationRowOutput(o) => R::ProjectIRRelationRowOutput(o.clone()),
            Self::ProjectIRQueryBlockRowOutput(o) => {
                R::ProjectIRRelationalRowOutputExtension(o.clone())
            }
        }
    }
    /// The output as a query-block input.
    pub fn input(&self) -> ProjectIRQueryBlockInputRowOutput {
        match self {
            Self::ProjectIRRelationRowOutput(o) => {
                ProjectIRQueryBlockInputRowOutput::ProjectIRRelationRowOutput(o.clone())
            }
            Self::ProjectIRQueryBlockRowOutput(o) => {
                ProjectIRQueryBlockInputRowOutput::ProjectIRQueryBlockRowOutput(o.clone())
            }
        }
    }
}

impl ProjectIRActiveRowOutput {
    /// `[item.evidence for item in output.row_shape.fields]`.
    pub fn field_evidence(
        &self,
    ) -> Vec<Arc<pietto_project_core::_project::model::ProjectRowField>> {
        match self {
            Self::ProjectIRRelationRowOutput(o) => current_shape_evidence(&o.row_shape),
            Self::ProjectIRQueryBlockRowOutput(o) => o
                .row_shape
                .fields
                .iter()
                .map(|f| f.evidence.clone())
                .collect(),
        }
    }
}

impl ProjectIRQueryBlockInputRowOutput {
    /// `[item.evidence for item in output.row_shape.fields]`.
    pub fn field_evidence(
        &self,
    ) -> Vec<Arc<pietto_project_core::_project::model::ProjectRowField>> {
        match self {
            Self::ProjectIRRelationRowOutput(o) => current_shape_evidence(&o.row_shape),
            Self::ProjectIRJoinRowOutput(o) => o
                .row_shape
                .fields
                .iter()
                .map(|f| f.evidence.clone())
                .collect(),
            Self::ProjectIRQueryBlockRowOutput(o) => o
                .row_shape
                .fields
                .iter()
                .map(|f| f.evidence.clone())
                .collect(),
        }
    }
}

pub(crate) fn current_shape_evidence(
    shape: &pietto_project_core::_project::project_ir_properties::ProjectIRCurrentRowShape,
) -> Vec<Arc<pietto_project_core::_project::model::ProjectRowField>> {
    use pietto_project_core::_project::project_ir_properties::ProjectIRCurrentRowShape as Shape;
    match shape {
        Shape::ProjectIRRowShape(s) => s.fields.iter().map(|f| f.evidence.clone()).collect(),
        Shape::ProjectIRStageRowShape(s) => s.fields.iter().map(|f| f.evidence.clone()).collect(),
    }
}

/// py: `_project/project_query_block_ir.py:1748`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRConcreteQueryBlockEntry {
    ProjectIRReusedEffectiveOutput(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRReusedEffectiveOutput>,
    ),
    ProjectIRReboundExistingOutput(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRReboundExistingOutput>,
    ),
    ProjectIRCompletedQueryBlockOutput(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRCompletedQueryBlockOutput>,
    ),
    ProjectIRCompletedSetOperationOutput(
        std::sync::Arc<
            crate::_project::project_query_block_ir::ProjectIRCompletedSetOperationOutput,
        >,
    ),
    ProjectIRCompletedValuesOutput(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRCompletedValuesOutput>,
    ),
}

/// py: `_project/project_query_block_ir.py:1758`
pub struct ProjectIRQueryBlockStructuralExtension {
    pub base_plan:
        std::sync::Arc<pietto_project_core::_project::project_ir_composition::ProjectIRProjectPlan>,
    pub join_stage:
        std::sync::Arc<pietto_project_core::_project::project_ir_joins::ProjectIRJoinRegionStage>,
    pub starting_allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub ending_allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub nodes:
        Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeOccurrence>>,
    pub outputs: Vec<
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence>,
    >,
    pub input_slots: Vec<
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRInputSlotOccurrence>,
    >,
    pub uses: Vec<crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrenceEtc55a1aa>,
}
impl PartialEq for ProjectIRQueryBlockStructuralExtension {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockStructuralExtension {}
impl std::hash::Hash for ProjectIRQueryBlockStructuralExtension {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockStructuralExtension {
    /// py: line 1780
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrenceEtc55a1aa as U;
        use pietto_project_core::_project::project_ir::{
            ProjectIRInputSlotOccurrence as Slot, ProjectIROutputValueOccurrence as Output,
        };
        if !Arc::ptr_eq(&self.join_stage.base_plan, &self.base_plan)
            || !Arc::ptr_eq(
                &self.starting_allocation,
                &self.join_stage.ending_allocation,
            )
        {
            return Err(value_error(
                "Query-block structure requires exact Phase-61/62 roots.",
            ));
        }
        if !Arc::ptr_eq(
            &self.ending_allocation.scope,
            &self.starting_allocation.scope,
        ) {
            return Err(value_error(
                "Query-block structure requires one snapshot scope.",
            ));
        }
        let parts = |item: &U| -> (i64, Arc<Output>, Arc<Slot>) {
            match item {
                U::ProjectIRUseOccurrence(u) => {
                    (u.r#ref.position, u.output.clone(), u.slot.clone())
                }
                U::ProjectIROperatorFlowUseOccurrence(u) => {
                    (u.r#ref.position, u.output.clone(), u.slot.clone())
                }
                U::ProjectIRJoinInputUseOccurrence(u) => {
                    (u.r#ref.position, u.output.clone(), u.slot.clone())
                }
                U::ProjectIRSetInputUseOccurrence(u) => {
                    (u.r#ref.position, u.output.clone(), u.slot.clone())
                }
            }
        };
        let (start, end) = (&self.starting_allocation, &self.ending_allocation);
        let dense =
            |positions: Vec<i64>, from: i64, to: i64| positions == (from..to).collect::<Vec<i64>>();
        let checks = [
            (
                dense(
                    self.nodes.iter().map(|i| i.r#ref.position).collect(),
                    start.next_plan_node_position,
                    end.next_plan_node_position,
                ),
                "node",
            ),
            (
                dense(
                    self.outputs.iter().map(|i| i.r#ref.position).collect(),
                    start.next_output_value_position,
                    end.next_output_value_position,
                ),
                "output",
            ),
            (
                dense(
                    self.input_slots.iter().map(|i| i.r#ref.position).collect(),
                    start.next_input_slot_position,
                    end.next_input_slot_position,
                ),
                "input-slot",
            ),
            (
                dense(
                    self.uses.iter().map(|i| parts(i).0).collect(),
                    start.next_use_position,
                    end.next_use_position,
                ),
                "use",
            ),
        ];
        if let Some((_, label)) = checks.iter().find(|(ok, _)| !ok) {
            return Err(value_error(format!(
                "Query-block {label} coordinates must be dense."
            )));
        }
        let structural = &self.base_plan.structural_stage;
        let node_available = |node: &Arc<ProjectIRPlanNodeOccurrence>| {
            structural
                .nodes
                .iter()
                .chain(&self.nodes)
                .any(|n| n == node)
        };
        let output_available = |output: &Arc<Output>| {
            structural
                .outputs
                .iter()
                .chain(&self.outputs)
                .any(|o| o == output)
        };
        if self
            .outputs
            .iter()
            .any(|output| !node_available(&output.producer))
            || self
                .input_slots
                .iter()
                .any(|slot| !self.nodes.iter().any(|n| *n == slot.consumer))
            || self.uses.iter().any(|item| {
                let (_, output, slot) = parts(item);
                !output_available(&output) || !self.input_slots.contains(&slot)
            })
        {
            return Err(value_error(
                "Query-block structure requires exact retained endpoints.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_query_block_ir.py:1851`
pub struct ProjectIRSingleMatchProofImage {
    pub source: std::sync::Arc<
        pietto_project_core::_project::project_single_match::ProjectSingleMatchProof,
    >,
    pub boundaries:
        Vec<std::sync::Arc<crate::_project::project_query_block_ir_algebra::ProjectIRComposedJoin>>,
    pub producers: Vec<crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry>,
    pub premise_nodes:
        Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeOccurrence>>,
    pub children: Vec<
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRSingleMatchProofImage>,
    >,
}
impl PartialEq for ProjectIRSingleMatchProofImage {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRSingleMatchProofImage {}
impl std::hash::Hash for ProjectIRSingleMatchProofImage {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_query_block_ir.py:1860`
pub struct ProjectIRSingleMatchRetention {
    pub position: i64,
    pub assessment: std::sync::Arc<
        pietto_project_core::_project::project_single_match::ProjectSingleMatchAssessment,
    >,
    pub owner_entry: Option<crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry>,
    pub boundaries:
        Vec<std::sync::Arc<crate::_project::project_query_block_ir_algebra::ProjectIRComposedJoin>>,
    pub proofs: Vec<
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRSingleMatchProofImage>,
    >,
}
impl PartialEq for ProjectIRSingleMatchRetention {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRSingleMatchRetention {}
impl std::hash::Hash for ProjectIRSingleMatchRetention {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRSingleMatchRetention {
    /// py: line 1868
    pub fn input_pairs(
        &self,
    ) -> Vec<(
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRJoinInputUseOccurrence>,
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRJoinInputUseOccurrence>,
    )> {
        self.boundaries
            .iter()
            .map(|join| (join.inputs[0].r#use.clone(), join.inputs[1].r#use.clone()))
            .collect()
    }
}

/// py: `_project/project_query_block_ir.py:1879`
pub struct ProjectIRExpressionBlockUse {
    pub r#use: std::sync::Arc<
        pietto_project_core::_project::project_completion::ProjectExpressionBlockUse,
    >,
    pub consumer: crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
    pub producer: crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
    pub output: Option<crate::_project::project_query_block_ir::ProjectIRActiveRowOutput>,
    pub column: Option<i64>,
}
impl PartialEq for ProjectIRExpressionBlockUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRExpressionBlockUse {}
impl std::hash::Hash for ProjectIRExpressionBlockUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRExpressionBlockUse {
    /// py: line 1896
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let terminal = matches!(
            self.producer,
            ProjectIRQueryBlockEntry::ProjectIRQueryBlockTerminal(_)
        );
        if !Arc::ptr_eq(&self.consumer.owner(), &self.r#use.consumer)
            || !Arc::ptr_eq(&self.producer.owner(), &self.r#use.target)
            || self.output.as_ref().map(PyId::py_id)
                != self.producer.output().as_ref().map(PyId::py_id)
            || self.output.is_none() != terminal
        {
            return Err(value_error(
                "IR expression block use requires its exact endpoints.",
            ));
        }
        if let Some(column) = self.column
            && !self.output.as_ref().is_some_and(|output| {
                0 <= column && (column as usize) < output.field_evidence().len()
            })
        {
            return Err(value_error(
                "IR expression block column is outside its output.",
            ));
        }
        Ok(())
    }
    /// py: line 1914
    pub fn expression(
        &self,
    ) -> pietto_project_core::_project::module_catalog::RelationReadExpression {
        self.r#use.evidence.read.expression
    }
    /// py: line 1918: the target's active output, whose `row_shape` is the schema.
    pub fn schema(&self) -> Option<ProjectIRActiveRowOutput> {
        self.output.clone()
    }
}

/// py: `_project/project_query_block_ir.py:1923`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRCaptureStage {
    /// `INPUT`
    Input,
    /// `JOINED`
    Joined,
    /// `LATERAL`
    Lateral,
}
impl ProjectIRCaptureStage {
    pub const ALL: &'static [Self] = &[Self::Input, Self::Joined, Self::Lateral];
    pub fn value(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Joined => "joined",
            Self::Lateral => "lateral",
        }
    }
}
impl PartialOrd for ProjectIRCaptureStage {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRCaptureStage {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_query_block_ir.py:1940`
pub struct ProjectIRCaptureCheckpoint {
    pub outer: crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
    pub read: crate::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence,
    pub stage: crate::_project::project_query_block_ir::ProjectIRCaptureStage,
    pub output: crate::_project::project_query_block_ir::ProjectIRQueryBlockInputRowOutput,
    pub bindings: Vec<(i64, Vec<i64>)>,
}
impl PartialEq for ProjectIRCaptureCheckpoint {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRCaptureCheckpoint {}
impl std::hash::Hash for ProjectIRCaptureCheckpoint {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRCaptureCheckpoint {
    /// py: line 1959
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use crate::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence as R;
        let expected = match &self.read {
            // A LATERAL read is the right input of one of the outer's JOINs.
            R::ProjectIRJoinInputCorrespondence(read) => lateral_checkpoint_row(&self.outer, read),
            R::ProjectIRExpressionBlockUse(read) => {
                if read.consumer.py_id() != self.outer.py_id() {
                    None
                } else {
                    capture_checkpoint_row(&self.outer)?
                }
            }
        };
        if !expected.is_some_and(|(stage, output, bindings)| {
            stage == self.stage && output == self.output && bindings == self.bindings
        }) {
            return Err(value_error(
                "Capture checkpoint must image its exact outer row.",
            ));
        }
        Ok(())
    }
    /// py: line 1978: the capturing let this checkpoint's read executes (Python casts a LATERAL
    /// read's producer, which may be None).
    pub fn producer(
        &self,
    ) -> Option<
        std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    > {
        use crate::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence as R;
        match &self.read {
            R::ProjectIRJoinInputCorrespondence(read) => read.producer.clone(),
            R::ProjectIRExpressionBlockUse(read) => Some(read.producer.owner()),
        }
    }
}

/// py: `_project/project_query_block_ir.py:1987`
pub struct ProjectIRCaptureUse {
    pub capture:
        std::sync::Arc<pietto_project_core::_project::project_completion::ProjectCaptureUse>,
    pub inner: crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
    pub checkpoint:
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRCaptureCheckpoint>,
    pub fields: Vec<i64>,
}
impl PartialEq for ProjectIRCaptureUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRCaptureUse {}
impl std::hash::Hash for ProjectIRCaptureUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRCaptureUse {
    /// py: line 1999
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let ordinal = self.capture.dependency.dependency_ordinal;
        // `dict(bindings).get(ordinal)`: the last pair with that key wins.
        let fields = self
            .checkpoint
            .bindings
            .iter()
            .rev()
            .find(|(b, _)| *b == ordinal);
        if !Arc::ptr_eq(&self.inner.owner(), &self.capture.inner)
            || !Arc::ptr_eq(&self.checkpoint.outer.owner(), &self.capture.outer)
            || !self
                .checkpoint
                .producer()
                .is_some_and(|p| Arc::ptr_eq(&p, &self.inner.owner()))
            || fields.is_none_or(|(_, fields)| *fields != self.fields)
        {
            return Err(value_error(
                "IR capture use requires its exact let and outer row.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_query_block_ir.py:2015`
pub struct ProjectIRCapturedField {
    pub expression: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::CapturedFieldExpr>,
    pub capture: std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRCaptureUse>,
    pub position: i64,
}
impl PartialEq for ProjectIRCapturedField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRCapturedField {}
impl std::hash::Hash for ProjectIRCapturedField {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRCapturedField {
    /// py: line 2022
    pub fn __post_init__(&self, ast: &pietto_ast::ast_nodes::Ast) -> Result<(), PyError> {
        let expression = ast.get(self.expression);
        if i64::from(expression.ordinal) != self.capture.capture.ordinal
            || !self.capture.fields.contains(&self.position)
            || _row_field_name(&self.capture.checkpoint.output, self.position) != expression.field
        {
            return Err(value_error(
                "Captured field must read its exact outer row field.",
            ));
        }
        Ok(())
    }
}

/// The composed JOIN prefix of a completed query-block entry (`not entry.join_prefix` is None).
fn completed_join_prefix(
    entry: &ProjectIRQueryBlockEntry,
) -> Option<&Arc<crate::_project::project_query_block_ir_algebra::ProjectIRComposedJoinPrefix>> {
    match entry {
        ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => e.join_prefix.as_ref(),
        _ => None,
    }
}

/// py: `_project/project_query_block_ir.py:2034`
pub fn _lateral_reads(
    entry: &crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
) -> Vec<
    std::sync::Arc<
        crate::_project::project_query_block_ir_algebra::ProjectIRJoinInputCorrespondence,
    >,
> {
    completed_join_prefix(entry)
        .map(|prefix| {
            prefix
                .joins
                .iter()
                .map(|join| join.inputs[1].clone())
                .collect()
        })
        .unwrap_or_default()
}

/// py: `_project/project_query_block_ir.py:2042`
pub fn _row_field_name(
    output: &crate::_project::project_query_block_ir::ProjectIRQueryBlockInputRowOutput,
    position: i64,
) -> String {
    output.field_evidence()[position as usize].name.clone()
}

/// py: `_project/project_query_block_ir.py:2046`: the right input of the outer JOIN that reads
/// one capturing let LATERAL.
pub fn lateral_read(
    entry: &crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
    r#use: &std::sync::Arc<pietto_project_core::_project::project_completion::ProjectCaptureUse>,
) -> Option<
    std::sync::Arc<
        crate::_project::project_query_block_ir_algebra::ProjectIRJoinInputCorrespondence,
    >,
> {
    let reads: Vec<_> = completed_join_prefix(entry)?
        .joins
        .iter()
        .map(|join| &join.inputs[1])
        .filter(|read| {
            read.producer
                .as_ref()
                .is_some_and(|p| Arc::ptr_eq(p, &r#use.inner))
        })
        .collect();
    match reads.as_slice() {
        [read] => Some((*read).clone()),
        _ => None,
    }
}

/// py: `_project/project_query_block_ir.py:2061`
pub fn lateral_checkpoint_row(
    entry: &crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
    read: &std::sync::Arc<
        crate::_project::project_query_block_ir_algebra::ProjectIRJoinInputCorrespondence,
    >,
) -> Option<(
    crate::_project::project_query_block_ir::ProjectIRCaptureStage,
    crate::_project::project_query_block_ir::ProjectIRQueryBlockInputRowOutput,
    Vec<(i64, Vec<i64>)>,
)> {
    // The JOIN's own output row restricted to the bindings left of it (fields stay ordered
    // left then right, so their positions are those of the left input row).
    let joins = &completed_join_prefix(entry)?.joins;
    let found: Vec<usize> = (0..joins.len())
        .filter(|&k| Arc::ptr_eq(&joins[k].inputs[1], read))
        .collect();
    let [k] = found.as_slice() else {
        return None;
    };
    // Binding 0 is introduced by the first JOIN's left use, binding j + 1 by JOIN j's right
    // use; the let's own fields are not part of the row.
    let mut introductions =
        std::collections::HashMap::from([(joins[0].inputs[0].r#use.py_id(), 0)]);
    for (j, join) in joins[..*k].iter().enumerate() {
        introductions.insert(join.inputs[1].r#use.py_id(), j as i64 + 1);
    }
    let output = joins[*k].output.clone();
    let mut bindings: Vec<(i64, Vec<i64>)> = Vec::new();
    for (position, item) in output.row_shape.fields.iter().enumerate() {
        match introductions.get(&item.introduction_use.py_id()) {
            Some(&binding) => push_binding_position(&mut bindings, binding, position as i64),
            None if !Arc::ptr_eq(&item.introduction_use, &read.r#use) => return None,
            None => {}
        }
    }
    Some((
        ProjectIRCaptureStage::Lateral,
        ProjectIRQueryBlockInputRowOutput::ProjectIRJoinRowOutput(output),
        bindings,
    ))
}

/// `bindings.setdefault(binding, []).append(position)` on an insertion-ordered dict.
fn push_binding_position(bindings: &mut Vec<(i64, Vec<i64>)>, binding: i64, position: i64) {
    match bindings.iter_mut().find(|(b, _)| *b == binding) {
        Some((_, positions)) => positions.push(position),
        None => bindings.push((binding, vec![position])),
    }
}

/// py: `_project/project_query_block_ir.py:2103`: the outer row a capture of `entry` reads, or
/// None when it has none.
pub fn capture_checkpoint_row(
    entry: &crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
) -> Result<
    Option<(
        crate::_project::project_query_block_ir::ProjectIRCaptureStage,
        crate::_project::project_query_block_ir::ProjectIRQueryBlockInputRowOutput,
        Vec<(i64, Vec<i64>)>,
    )>,
    PyError,
> {
    use ProjectIRQueryBlockEntry as E;
    use ProjectIRQueryBlockInputRowOutput as O;
    let whole_row = |count: usize| vec![(0, (0..count as i64).collect())];
    let fragment = match entry {
        E::ProjectIRReboundExistingOutput(e) => Some(e.rebuilt_fragment.clone()),
        E::ProjectIRReusedEffectiveOutput(e) => Some(e.semantic_entry.fragment.clone()),
        _ => None,
    };
    if let Some(fragment) = fragment {
        if fragment
            .logical_stage
            .operators
            .first()
            .is_none_or(|op| op.kind != ProjectIRLogicalOperatorKind::RelationInput)
        {
            return Ok(None);
        }
        let output = _fragment_row_outputs(&fragment)?[0].clone();
        let count = current_shape_evidence(&output.row_shape).len();
        return Ok(Some((
            ProjectIRCaptureStage::Input,
            O::ProjectIRRelationRowOutput(output),
            whole_row(count),
        )));
    }
    let E::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
        return Ok(None);
    };
    match (&entry.semantic_entry.root, &entry.join_prefix) {
        (ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_), _) => {
            if entry.operators[0].kind
                != ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(
                    ProjectIRLogicalOperatorKind::RelationInput,
                )
            {
                return Ok(None);
            }
            let output = entry.row_outputs[0].clone();
            let count = output.row_shape.fields.len();
            Ok(Some((
                ProjectIRCaptureStage::Input,
                O::ProjectIRQueryBlockRowOutput(output),
                whole_row(count),
            )))
        }
        (ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root), Some(prefix)) => {
            let output = prefix.final_join.output.clone();
            let environment = &root
                .window_stage
                .input_aggregation
                .input_filter
                .joined_semantics
                .namespaces
                .binding_environment;
            let bindings = environment
                .bindings
                .iter()
                .map(|visible| {
                    (
                        visible.binding.identity.binding_position,
                        visible.fields.iter().map(|item| item.position).collect(),
                    )
                })
                .collect();
            let fields = &output.row_shape.fields;
            if environment
                .bindings
                .iter()
                .flat_map(|v| &v.fields)
                .any(|item| {
                    usize::try_from(item.position)
                        .ok()
                        .and_then(|p| fields.get(p))
                        .is_none_or(|field| !Arc::ptr_eq(&field.evidence, &item.evidence))
                })
            {
                return Ok(None);
            }
            Ok(Some((
                ProjectIRCaptureStage::Joined,
                O::ProjectIRJoinRowOutput(output),
                bindings,
            )))
        }
        _ => Ok(None),
    }
}

/// py: `_project/project_query_block_ir.py:2176`
pub struct ProjectIRQueryBlockSnapshot {
    pub completed: std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    pub base_plan: std::sync::Arc<pietto_project_core::_project::project_ir_composition::ProjectIRProjectPlan>,
    pub join_stage: std::sync::Arc<pietto_project_core::_project::project_ir_joins::ProjectIRJoinRegionStage>,
    pub owners: Vec<std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>>,
    pub dependencies: Vec<std::sync::Arc<pietto_project_core::_project::project_completion::ProjectCompletionDependency>>,
    pub schedule: Vec<std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>>,
    pub entries: Vec<crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry>,
    pub grain_origins: std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOriginExtension>,
    pub structural: std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockStructuralExtension>,
    pub requirements: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRSingleMatchRetention>>,
    pub expression_uses: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRExpressionBlockUse>>,
    pub capture_uses: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRCaptureUse>>,
    pub captured_fields: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRCapturedField>>,
}
impl PartialEq for ProjectIRQueryBlockSnapshot {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockSnapshot {}
impl std::hash::Hash for ProjectIRQueryBlockSnapshot {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockSnapshot {
    /// py: line 2201 (the roots' tuple identities are element identities here: Rust keeps no
    /// shared tuple object).
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use crate::py::same_objects;
        use ProjectIRQueryBlockEntry as E;
        let completed = &self.completed;
        let root = &completed.verification.root;
        let effective = &completed.effective_outputs;
        if !Arc::ptr_eq(&root.evaluation.project_plan, &self.base_plan)
            || !Arc::ptr_eq(&root.join_regions, &self.join_stage)
            || !same_objects(&effective.owners, &self.owners)
            || !same_objects(&effective.dependencies, &self.dependencies)
            || !same_objects(&effective.schedule, &self.schedule)
        {
            return Err(value_error(
                "Query-block snapshot requires exact Slice-13 roots.",
            ));
        }
        let assessments = &completed.single_matches.entries;
        if self.requirements.len() != assessments.len()
            || crate::py::zip_strict(&self.requirements, assessments)?
                .into_iter()
                .enumerate()
                .any(|(i, (item, assessment))| {
                    item.position != i as i64 || !Arc::ptr_eq(&item.assessment, assessment)
                })
        {
            return Err(value_error(
                "Combined IR must retain every exact request occurrence.",
            ));
        }
        let ledger_error =
            || value_error("Query-block ledger requires one canonical entry per owner.");
        if self.entries.len() != self.owners.len() {
            return Err(ledger_error());
        }
        // `zip(entries, owners, effective.entries, strict=True)`: arguments 1-2 have one length.
        for ((entry, owner), semantic_entry) in self
            .entries
            .iter()
            .zip(&self.owners)
            .zip(&effective.entries)
        {
            let semantic_id = match entry {
                E::ProjectIRReusedEffectiveOutput(e) => e.semantic_entry.py_id(),
                E::ProjectIRReboundExistingOutput(e) => e.semantic_entry.py_id(),
                E::ProjectIRCompletedQueryBlockOutput(e) => e.semantic_entry.py_id(),
                E::ProjectIRCompletedSetOperationOutput(e) => e.semantic_entry.py_id(),
                E::ProjectIRCompletedValuesOutput(e) => e.semantic_entry.py_id(),
                E::ProjectIRQueryBlockTerminal(e) => e.semantic_entry.py_id(),
            };
            if !Arc::ptr_eq(&entry.owner(), owner) || semantic_id != semantic_entry.py_id() {
                return Err(ledger_error());
            }
        }
        if effective.entries.len() != self.owners.len() {
            let side = if effective.entries.len() < self.owners.len() {
                "shorter"
            } else {
                "longer"
            };
            return Err(value_error(format!(
                "zip() argument 3 is {side} than arguments 1-2"
            )));
        }
        if !Arc::ptr_eq(&self.grain_origins.base, &root.base_relational.origins) {
            return Err(value_error(
                "Query-block grain roots must retain Phase-61 authority.",
            ));
        }
        if !Arc::ptr_eq(&self.structural.base_plan, &self.base_plan)
            || !Arc::ptr_eq(&self.structural.join_stage, &self.join_stage)
        {
            return Err(value_error(
                "Query-block snapshot must retain its structural roots.",
            ));
        }
        let mut new_relational = Vec::new();
        for entry in &self.entries {
            match entry {
                E::ProjectIRReboundExistingOutput(e) => {
                    new_relational.extend(e.row_properties.iter().map(|p| p.relational.clone()))
                }
                E::ProjectIRCompletedQueryBlockOutput(e) => {
                    new_relational.extend(e.row_properties.iter().map(|p| p.relational.clone()))
                }
                _ => {}
            }
        }
        for entry in &self.entries {
            match entry {
                E::ProjectIRCompletedSetOperationOutput(e) => {
                    new_relational.push(e.active_properties.relational.clone())
                }
                E::ProjectIRCompletedValuesOutput(e) => {
                    new_relational.push(e.active_properties.relational.clone())
                }
                _ => {}
            }
        }
        if new_relational
            .iter()
            .any(|item| item.grain.origin_set.py_id() != self.grain_origins.py_id())
        {
            return Err(value_error(
                "Every new grain product requires one extension root.",
            ));
        }
        let uses = &completed.completion.topology.expression_uses;
        let entries: std::collections::HashMap<usize, &ProjectIRQueryBlockEntry> = self
            .entries
            .iter()
            .map(|entry| (entry.owner().py_id(), entry))
            .collect();
        // `entries[id(...)]` raises KeyError (not caught by the CLI) for an owner outside the
        // ledger: a panic here is that crash.
        let entry_of = |owner: &Arc<ProjectDeclarationOccurrence>| {
            entries
                .get(&owner.py_id())
                .map(|entry| entry.py_id())
                .expect("KeyError: query-block ledger owner")
        };
        if self.expression_uses.len() != uses.len()
            || crate::py::zip_strict(&self.expression_uses, uses)?
                .into_iter()
                .any(|(edge, r#use)| {
                    !Arc::ptr_eq(&edge.r#use, r#use)
                        || edge.consumer.py_id() != entry_of(&r#use.consumer)
                        || edge.producer.py_id() != entry_of(&r#use.target)
                })
        {
            return Err(value_error(
                "Query-block IR must retain every expression block use.",
            ));
        }
        let captures: std::collections::HashSet<usize> = self
            .capture_uses
            .iter()
            .map(|item| item.capture.py_id())
            .collect();
        let entry_get = |owner: &Arc<ProjectDeclarationOccurrence>| {
            entries.get(&owner.py_id()).map(|entry| entry.py_id())
        };
        if captures.len() != self.capture_uses.len()
            || self.capture_uses.iter().any(|edge| {
                entry_get(&edge.capture.inner) != Some(edge.inner.py_id())
                    || entry_get(&edge.capture.outer) != Some(edge.checkpoint.outer.py_id())
                    || !self
                        .expression_uses
                        .iter()
                        .map(PyId::py_id)
                        .chain(
                            _lateral_reads(&edge.checkpoint.outer)
                                .iter()
                                .map(PyId::py_id),
                        )
                        .any(|read| read == edge.checkpoint.read.py_id())
                    || !completed
                        .completion
                        .topology
                        .capture_uses
                        .iter()
                        .any(|r#use| Arc::ptr_eq(&edge.capture, r#use))
            })
            || self
                .captured_fields
                .iter()
                .any(|item| !captures.contains(&item.capture.capture.py_id()))
        {
            return Err(value_error(
                "Query-block IR capture edges must use exact entries.",
            ));
        }
        Ok(())
    }
    /// py: line 2322
    pub fn starting_allocation(
        &self,
    ) -> std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    > {
        self.structural.starting_allocation.clone()
    }
    /// py: line 2326
    pub fn ending_allocation(
        &self,
    ) -> std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    > {
        self.structural.ending_allocation.clone()
    }
    /// py: line 2329
    pub fn find_owner(
        &self,
        owner: &std::sync::Arc<
            pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
        >,
    ) -> Vec<crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry> {
        self.entries
            .iter()
            .filter(|entry| Arc::ptr_eq(&entry.owner(), owner))
            .cloned()
            .collect()
    }
}

/// py: `_project/project_query_block_ir.py:2339`
pub struct _PendingReuse {
    pub semantic_entry: std::sync::Arc<
        pietto_project_core::_project::project_completion::ProjectExistingEffectiveOutput,
    >,
    pub allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub active_output: std::sync::Arc<
        pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput,
    >,
}
impl PartialEq for _PendingReuse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _PendingReuse {}
impl std::hash::Hash for _PendingReuse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl _PendingReuse {
    /// py: line 2344
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !Arc::ptr_eq(&self.active_output, &self.semantic_entry.output) {
            return Err(value_error(
                "Pending reuse requires its explicit historical root.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_query_block_ir.py:2350`
pub struct _PendingRebound {
    pub semantic_entry: std::sync::Arc<pietto_project_core::_project::project_completion::ProjectExistingEffectiveOutput>,
    pub starting_allocation: std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState>,
    pub ending_allocation: std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState>,
    pub fragment: std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRConcreteSingleRelationFragment>,
    pub dependency: std::sync::Arc<pietto_project_core::_project::project_completion::ProjectCompletionDependency>,
    pub upstream_owner: std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    pub authority: std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRResolvedRelationAnchor>,
    pub slot: std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRInputSlotOccurrence>,
    pub r#use: std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRUseOccurrence>,
    pub compatibility: std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowCompatibility>,
    pub aggregate_contexts: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext>>,
    pub active_output: std::sync::Arc<pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput>,
}
impl PartialEq for _PendingRebound {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _PendingRebound {}
impl std::hash::Hash for _PendingRebound {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl _PendingRebound {
    /// py: line 2364
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !Arc::ptr_eq(&self.active_output, &self.fragment.root_relation_output) {
            return Err(value_error(
                "Pending rebound requires its explicit fragment root.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_query_block_ir.py:2370`
#[derive(Clone)]
pub struct _PendingCompleted {
    pub semantic_entry: std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput>,
    pub source_owner: Option<std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>>,
    pub source_relational: Option<std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>>,
    pub starting_allocation: std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState>,
    pub ending_allocation: std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState>,
    pub operators: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence>>,
    pub row_outputs: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>>,
    pub scalar_outputs: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockScalarOutput>>,
    pub slots: Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRInputSlotOccurrence>>,
    pub uses: Vec<crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrence>,
    pub aggregate_contexts: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext>>,
    pub window_policies: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockWindowPolicy>>,
    pub effects: Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockEffectEvidence>>,
    pub dependency: Option<std::sync::Arc<pietto_project_core::_project::project_completion::ProjectCompletionDependency>>,
    pub authority: Option<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRResolvedRelationAnchor>>,
    pub compatibility: Option<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowCompatibility>>,
    pub active_output: std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>,
    pub join_prefix: Option<std::sync::Arc<crate::_project::project_query_block_ir_algebra::ProjectIRComposedJoinPrefix>>,
}
impl PartialEq for _PendingCompleted {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _PendingCompleted {}
impl std::hash::Hash for _PendingCompleted {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_query_block_ir.py:2392`
pub struct _PendingSet {
    pub semantic_entry: std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedSetOutput,
    >,
    pub starting_allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub ending_allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub operator: std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence,
    >,
    pub active_output:
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>,
    pub uses: Vec<
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRSetInputUseOccurrence>,
    >,
}
impl PartialEq for _PendingSet {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _PendingSet {}
impl std::hash::Hash for _PendingSet {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_query_block_ir.py:2402`
pub struct _PendingTerminal {
    pub semantic_entry: crate::_project::project_query_block_ir::ProjectIRQueryBlockSemanticEntry,
    pub reason: crate::_project::project_query_block_ir::ProjectIRQueryBlockTerminalReason,
    pub blocker: _PendingBlocker,
    pub allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
}
impl PartialEq for _PendingTerminal {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _PendingTerminal {}
impl std::hash::Hash for _PendingTerminal {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl _PendingTerminal {
    /// py: line 2409
    pub fn output(&self) -> Option<ProjectIRActiveRowOutput> {
        None
    }
}

/// py: `_project/project_query_block_ir.py:2414`
pub struct _PendingValues {
    pub semantic_entry: std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutput,
    >,
    pub starting_allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub ending_allocation: std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    pub operator: std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence,
    >,
    pub active_output:
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>,
}
impl PartialEq for _PendingValues {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for _PendingValues {}
impl std::hash::Hash for _PendingValues {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_query_block_ir.py:2422`
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum _PendingEntry {
    PendingReuse(std::sync::Arc<crate::_project::project_query_block_ir::_PendingReuse>),
    PendingRebound(std::sync::Arc<crate::_project::project_query_block_ir::_PendingRebound>),
    PendingCompleted(std::sync::Arc<crate::_project::project_query_block_ir::_PendingCompleted>),
    PendingSet(std::sync::Arc<crate::_project::project_query_block_ir::_PendingSet>),
    PendingValues(std::sync::Arc<crate::_project::project_query_block_ir::_PendingValues>),
    PendingTerminal(std::sync::Arc<crate::_project::project_query_block_ir::_PendingTerminal>),
}

/// py: `_project/project_query_block_ir.py:2432`
pub fn _relation_input_node(
    fragment: &Arc<pietto_project_core::_project::project_ir_construction::ProjectIRConcreteSingleRelationFragment>,
) -> Result<Arc<ProjectIRPlanNodeOccurrence>, PyError> {
    let matches: Vec<_> = fragment
        .logical_stage
        .operators
        .iter()
        .filter(|o| o.kind == ProjectIRLogicalOperatorKind::RelationInput)
        .map(|o| o.node.clone())
        .collect();
    match <[_; 1]>::try_from(matches) {
        Ok([node]) => Ok(node),
        Err(_) => Err(value_error(
            "Rebound fragment requires one RELATION_INPUT node.",
        )),
    }
}

/// py: `_project/project_query_block_ir.py:2445`
pub fn _fragment_row_outputs(
    fragment: &Arc<pietto_project_core::_project::project_ir_construction::ProjectIRConcreteSingleRelationFragment>,
) -> Result<
    Vec<Arc<pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput>>,
    PyError,
> {
    use pietto_project_core::_project::project_ir_properties::ProjectIRCurrentOutput as O;
    let mut values = Vec::new();
    for operator in &fragment.logical_stage.operators {
        let matches: Vec<_> = fragment
            .property_stage
            .outputs
            .iter()
            .filter_map(|output| match output {
                O::ProjectIRRelationRowOutput(o)
                    if Arc::ptr_eq(&o.occurrence.producer, &operator.node) =>
                {
                    Some(o.clone())
                }
                _ => None,
            })
            .collect();
        match <[_; 1]>::try_from(matches) {
            Ok([output]) => values.push(output),
            Err(_) => {
                return Err(value_error(
                    "Historical operator requires one exact row output.",
                ));
            }
        }
    }
    Ok(values)
}

/// py: `_project/project_query_block_ir.py:2462`
pub fn _semantic_entry_identities(
    entry: &crate::py::ProjectExistingEffectiveOutputOrProjectCompletedEffectiveOutputEtcc82587,
) -> Result<
    Vec<std::sync::Arc<pietto_project_core::_project::model::ProjectModuleRowFieldIdentity>>,
    PyError,
> {
    use crate::py::ProjectExistingEffectiveOutputOrProjectCompletedEffectiveOutputEtcc82587 as E;
    use pietto_project_core::_project::project_ir_properties::ProjectIRCurrentRowShape as Shape;
    Ok(match entry {
        E::ProjectCompletedEffectiveOutput(e) => {
            e.fields.iter().map(|item| item.identity.clone()).collect()
        }
        E::ProjectCompletedSetOutput(e) => {
            e.fields.iter().map(|item| item.identity.clone()).collect()
        }
        E::ProjectCompletedValuesOutput(e) => {
            e.fields.iter().map(|item| item.identity.clone()).collect()
        }
        E::ProjectExistingEffectiveOutput(e) => match &e.output.row_shape {
            Shape::ProjectIRRowShape(shape) => shape
                .fields
                .iter()
                .map(|item| item.anchor.identity.clone())
                .collect(),
            // No stage field is a `ProjectIRRowField`.
            Shape::ProjectIRStageRowShape(shape) if !shape.fields.is_empty() => {
                return Err(value_error(
                    "Historical final output requires canonical field anchors.",
                ));
            }
            Shape::ProjectIRStageRowShape(_) => Vec::new(),
        },
    })
}

/// py: `_project/project_query_block_ir.py:2488`
pub fn _historical_cross_edge(
    plan: &std::sync::Arc<
        pietto_project_core::_project::project_ir_composition::ProjectIRProjectPlan,
    >,
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_completion::ProjectExistingEffectiveOutput,
    >,
) -> Result<
    std::sync::Arc<
        pietto_project_core::_project::project_ir_composition::ProjectIRCrossRelationEdge,
    >,
    PyError,
> {
    let matches: Vec<_> = plan
        .cross_relation_edges
        .iter()
        .filter(|edge| Arc::ptr_eq(&edge.consumer, &entry.fragment))
        .collect();
    match matches.as_slice() {
        [edge] => Ok((*edge).clone()),
        _ => Err(value_error(
            "Historical derived output requires one exact cross edge.",
        )),
    }
}

/// py: `_project/project_query_block_ir.py:2500`
pub fn _resolved_relation_anchor(
    dependency: &std::sync::Arc<
        pietto_project_core::_project::project_completion::ProjectCompletionDependency,
    >,
    plan: &std::sync::Arc<
        pietto_project_core::_project::project_ir_composition::ProjectIRProjectPlan,
    >,
) -> Result<
    std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRResolvedRelationAnchor>,
    PyError,
> {
    use pietto_project_core::_project::module_attribution::{
        ProjectModuleDependencyKind, ProjectModuleReferenceOccurrenceIdentity,
        ProjectModuleReferenceRole,
    };
    use pietto_project_core::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Evidence;
    let resolution = match (&dependency.evidence, dependency.dependency_ordinal) {
        (Evidence::ProjectResolvedModuleRelationReference(resolution), 0) => resolution.clone(),
        _ => {
            return Err(value_error(
                "RELATION_INPUT requires one exact resolution dependency.",
            ));
        }
    };
    let reference = Arc::new(ProjectModuleReferenceOccurrenceIdentity {
        owner: _declaration_identity(&dependency.consumer),
        role: ProjectModuleReferenceRole::RelationFrom,
        member_position: 0,
    });
    reference.__post_init__();
    let target = _declaration_identity(&dependency.target);
    let dependencies = plan.attribution.find_reference_dependencies(&reference);
    let matches: Vec<_> = dependencies
        .iter()
        .filter(|item| {
            item.kind == ProjectModuleDependencyKind::RelationReference
                && item.target_declaration.as_deref() == Some(&*target)
        })
        .collect();
    match (dependencies.len(), matches.as_slice()) {
        (1, [dependency]) => Ok(
            pietto_project_core::_project::project_ir::ProjectIRResolvedRelationAnchor::new(
                resolution,
                (*dependency).clone(),
            ),
        ),
        _ => Err(value_error(
            "RELATION_INPUT requires exact attribution provenance.",
        )),
    }
}

/// py: `_project/project_query_block_ir.py:2532`
pub fn _row_compatibility(
    output: &crate::_project::project_query_block_ir::ProjectIRActiveRowOutput,
    target: &std::sync::Arc<
        pietto_project_core::_project::model::ProjectDeclarationOccurrenceIdentity,
    >,
    expected_identities: &[std::sync::Arc<
        pietto_project_core::_project::model::ProjectModuleRowFieldIdentity,
    >],
    required_fields: &[std::sync::Arc<pietto_project_core::_project::model::ProjectRowField>],
) -> Result<
    std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowCompatibility>,
    PyError,
> {
    ProjectIRQueryBlockRowCompatibility::new(
        output.clone(),
        target.clone(),
        expected_identities.to_vec(),
        required_fields.to_vec(),
    )
}

/// py: `_project/project_query_block_ir.py:2547`
pub fn _historical_rebound_contexts(
    fragment: &std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRConcreteSingleRelationFragment>,
) -> Result<
    Vec<
        std::sync::Arc<
            crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
        >,
    >,
    PyError,
> {
    use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode as M;
    let semantic = fragment.semantic_facts();
    let operators: Vec<_> = fragment
        .logical_stage
        .operators
        .iter()
        .filter(|operator| operator.kind == ProjectIRLogicalOperatorKind::GroupAggregate)
        .collect();
    let operator = match operators.as_slice() {
        [] => return Ok(Vec::new()),
        [operator] => (*operator).clone(),
        _ => {
            return Err(value_error(
                "Historical fragment requires at most one aggregate stage.",
            ));
        }
    };
    let mode = if semantic.group_key_occurrences.is_empty() {
        M::Global
    } else {
        M::Grouped
    };
    let basis =
        ProjectIRQueryBlockAggregateSemanticBasis::ProjectModuleRelationSemanticFacts(semantic);
    let (group_keys, aggregate_outputs) = _aggregate_basis_values(&basis, mode)?;
    let context = ProjectIRQueryBlockAggregateEvaluationContext {
        operator: ProjectIRQueryBlockAggregateOperator::ProjectIRLogicalOperatorOccurrence(
            operator,
        ),
        semantic_basis: basis,
        mode,
        group_keys,
        aggregate_outputs,
    };
    context.__post_init__()?;
    Ok(vec![Arc::new(context)])
}

/// `cast(TableDef | QueryDef, owner.definition).satisfying_clause is not None`.
fn _definition_has_satisfying(
    ast: &pietto_ast::ast_nodes::Ast,
    owner: &ProjectDeclarationOccurrence,
) -> bool {
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    match owner.definition {
        O::Definition(D::TableDef(id)) => ast.get(id).satisfying_clause.is_some(),
        O::Definition(D::QueryDef(id)) => ast.get(id).satisfying_clause.is_some(),
        _ => panic!("AttributeError: definition has no attribute 'satisfying_clause'"),
    }
}

/// py: `_project/project_query_block_ir.py:2577`
pub fn _operator_specs(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<
    Vec<(
        crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorKind,
        crate::py::ProjectIRQueryBlockOperatorEvidenceOrProjectDistinct,
    )>,
    PyError,
> {
    use crate::py::ProjectIRQueryBlockOperatorEvidenceOrProjectDistinct as V;
    use ProjectIRLogicalOperatorKind as L;
    use ProjectIRQueryBlockOperatorEvidence as Ev;
    use ProjectIRQueryBlockOperatorKind as K;
    use pietto_project_core::_project::project_final_outputs::{
        ProjectNoJoinQualifyKind, ProjectNoJoinWhereKind,
    };
    use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode as M;
    use pietto_project_core::_project::project_joined_qualify::ProjectJoinedQualifyStageKind;
    use pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowFilterKind;
    let logical = K::ProjectIRLogicalOperatorKind;
    let ev = V::ProjectIRQueryBlockOperatorEvidence;
    let window = |selected, hidden| -> Result<_, PyError> {
        let evidence = ProjectIRQueryBlockWindowEvidence {
            completed_output: entry.clone(),
            selected,
            hidden,
        };
        evidence.__post_init__()?;
        Ok(ev(Ev::ProjectIRQueryBlockWindowEvidence(Arc::new(
            evidence,
        ))))
    };
    let mut values = Vec::new();
    match &entry.root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
            let window_stage = &root.window_stage;
            let aggregation = &window_stage.input_aggregation;
            let input_filter = &aggregation.input_filter;
            if input_filter.kind == ProjectJoinedRowFilterKind::AuthoredWhere {
                values.push((
                    logical(L::RowFilter),
                    ev(Ev::ProjectConcreteJoinedRowFilter(input_filter.clone())),
                ));
            }
            if aggregation.mode != M::Absent {
                values.push((
                    logical(L::GroupAggregate),
                    ev(Ev::ProjectConcreteJoinedAggregation(aggregation.clone())),
                ));
            }
            if let Some(satisfying) = &aggregation.satisfying {
                values.push((
                    logical(L::ResultFilter),
                    ev(Ev::ProjectJoinedSatisfyingAnalysis(satisfying.clone())),
                ));
            }
            if !window_stage.computations.is_empty() || !root.hidden_computations.is_empty() {
                values.push((
                    logical(L::WindowEvaluation),
                    window(
                        window_stage
                            .computations
                            .iter()
                            .cloned()
                            .map(ProjectIRQueryBlockWindowSelectedEvidence::ProjectConcreteWindowComputation)
                            .collect(),
                        root.hidden_computations
                            .iter()
                            .cloned()
                            .map(ProjectIRQueryBlockWindowHiddenEvidence::ProjectConcreteWindowComputation)
                            .collect(),
                    )?,
                ));
            }
            if root.kind == ProjectJoinedQualifyStageKind::AuthoredQualify {
                values.push((
                    K::ProjectIRQueryBlockOperatorExtensionKind(
                        ProjectIRQueryBlockOperatorExtensionKind::Qualify,
                    ),
                    ev(Ev::ProjectConcreteJoinedQualify(root.clone())),
                ));
            }
        }
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
            let replay = || ev(Ev::ProjectConcreteNoJoinReplay(root.clone()));
            values.push((logical(L::RelationInput), replay()));
            if root.r#where.kind == ProjectNoJoinWhereKind::AuthoredWhere {
                values.push((logical(L::RowFilter), replay()));
            }
            if root.mode != M::Absent {
                values.push((logical(L::GroupAggregate), replay()));
            }
            if _definition_has_satisfying(ast, &root.owner) {
                values.push((logical(L::ResultFilter), replay()));
            }
            if !root.window_outputs.is_empty() || !root.qualify.hidden_attempts.is_empty() {
                values.push((
                    logical(L::WindowEvaluation),
                    window(
                        root.window_outputs
                            .iter()
                            .cloned()
                            .map(ProjectIRQueryBlockWindowSelectedEvidence::ProjectModuleWindowOutputFact)
                            .collect(),
                        root.qualify
                            .hidden_attempts
                            .iter()
                            .cloned()
                            .map(ProjectIRQueryBlockWindowHiddenEvidence::ProjectNoJoinHiddenWindowComputation)
                            .collect(),
                    )?,
                ));
            }
            if root.qualify.kind == ProjectNoJoinQualifyKind::AuthoredQualify {
                values.push((
                    K::ProjectIRQueryBlockOperatorExtensionKind(
                        ProjectIRQueryBlockOperatorExtensionKind::Qualify,
                    ),
                    replay(),
                ));
            }
        }
    }
    values.push((
        logical(L::FinalProjection),
        ev(Ev::ProjectCompletedEffectiveOutput(entry.clone())),
    ));
    if let Some(distinct) = &entry.row_domain.distinct {
        values.push((
            K::ProjectIRQueryBlockOperatorExtensionKind(
                ProjectIRQueryBlockOperatorExtensionKind::Distinct,
            ),
            V::ProjectDistinct(distinct.clone()),
        ));
    }
    if let Some(ordering) = &entry.ordering {
        values.push((
            logical(L::RelationOrdering),
            ev(Ev::ProjectRelationOrdering(ordering.clone())),
        ));
    }
    if let Some(limit) = &entry.limit {
        values.push((
            logical(L::Limit),
            ev(Ev::ProjectRelationLimit(limit.clone())),
        ));
    }
    Ok(values)
}

/// py: `_project/project_query_block_ir.py:2657`
pub fn _shape_field_provenance(
    output: &crate::_project::project_query_block_ir::ProjectIRQueryBlockInputRowOutput,
    position: i64,
) -> (
    Option<crate::py::ProjectIRJoinInputUseOccurrenceOrProjectIRUseOccurrence>,
    Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeRef>>,
) {
    use crate::py::ProjectIRJoinInputUseOccurrenceOrProjectIRUseOccurrence as U;
    use ProjectIRQueryBlockInputRowOutput as O;
    let position = position as usize;
    match output {
        O::ProjectIRJoinRowOutput(o) => {
            let field = &o.row_shape.fields[position];
            (
                Some(U::ProjectIRJoinInputUseOccurrence(
                    field.introduction_use.clone(),
                )),
                field.nulling_joins.clone(),
            )
        }
        O::ProjectIRQueryBlockRowOutput(o) => {
            let field = &o.row_shape.fields[position];
            (field.introduction_use.clone(), field.nulling_joins.clone())
        }
        O::ProjectIRRelationRowOutput(_) => (None, Vec::new()),
    }
}

/// py: `_project/project_query_block_ir.py:2674`
pub fn _shape_field_source(
    output: &crate::_project::project_query_block_ir::ProjectIRQueryBlockInputRowOutput,
    position: i64,
    joined_sources: &[std::sync::Arc<
        pietto_project_core::_project::project_joined_row_semantics::ProjectJoinedRowFieldSemantics,
    >],
) -> Result<crate::_project::project_query_block_ir::ProjectIRQueryBlockSemanticFieldSource, PyError>
{
    use ProjectIRQueryBlockInputRowOutput as O;
    use ProjectIRQueryBlockSemanticFieldSource as S;
    use pietto_project_core::_project::project_ir_properties::ProjectIRCurrentRowShape as Shape;
    let position = position as usize;
    Ok(match output {
        O::ProjectIRJoinRowOutput(o) => {
            let _ = &o.row_shape.fields[position];
            if joined_sources.len() != o.row_shape.fields.len() {
                return Err(value_error(
                    "Joined input requires complete Slice-6 field semantics.",
                ));
            }
            S::ProjectJoinedRowFieldSemantics(joined_sources[position].clone())
        }
        O::ProjectIRQueryBlockRowOutput(o) => o.row_shape.fields[position].semantic_source.clone(),
        O::ProjectIRRelationRowOutput(o) => match &o.row_shape {
            Shape::ProjectIRRowShape(s) => S::ProjectIRRowField(s.fields[position].clone()),
            Shape::ProjectIRStageRowShape(s) => {
                S::ProjectIRStageRowField(s.fields[position].clone())
            }
        },
    })
}

/// py: `_project/project_query_block_ir.py:2694`
pub fn _preserved_query_fields(
    output: &crate::_project::project_query_block_ir::ProjectIRQueryBlockInputRowOutput,
    joined_sources: &[std::sync::Arc<
        pietto_project_core::_project::project_joined_row_semantics::ProjectJoinedRowFieldSemantics,
    >],
) -> Result<
    Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowField>>,
    PyError,
> {
    use ProjectIRQueryBlockInputRowOutput as O;
    let evidence = output.field_evidence();
    let mut values = Vec::new();
    for (position, field_evidence) in evidence.iter().enumerate() {
        let (introduction, nulling) = _shape_field_provenance(output, position as i64);
        let effective_nullability = match output {
            O::ProjectIRJoinRowOutput(o) => o.row_shape.fields[position].effective_nullability,
            O::ProjectIRQueryBlockRowOutput(o) => {
                o.row_shape.fields[position].effective_nullability
            }
            O::ProjectIRRelationRowOutput(_) => field_evidence.nullability,
        };
        let field = ProjectIRQueryBlockRowField {
            field_position: position as i64,
            evidence: field_evidence.clone(),
            semantic_source: _shape_field_source(output, position as i64, joined_sources)?,
            effective_nullability,
            introduction_use: introduction,
            nulling_joins: nulling,
            final_identity: None,
        };
        field.__post_init__()?;
        values.push(Arc::new(field));
    }
    Ok(values)
}

/// py: `_project/project_query_block_ir.py:2724`
pub fn _completed_field_for_source(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
    source: &impl PyId,
) -> Result<
    std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedOutputField,
    >,
    PyError,
> {
    let matches: Vec<_> = entry
        .fields
        .iter()
        .filter(|field| field.source.py_id() == source.py_id())
        .collect();
    match matches.as_slice() {
        [field] => Ok((*field).clone()),
        _ => Err(value_error(
            "Stage output requires one exact completed field source.",
        )),
    }
}

/// py: `_project/project_query_block_ir.py:2734`
pub fn _group_query_fields(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
) -> Result<
    Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowField>>,
    PyError,
> {
    use crate::py::ProjectIRJoinInputUseOccurrenceOrProjectIRUseOccurrence as U;
    use ProjectIRQueryBlockSemanticFieldSource as S;
    use pietto_project_core::_project::project_final_outputs::ProjectCompletedOutputSource as Src;
    use pietto_project_core::_project::project_joined_aggregation::{
        ProjectJoinedAnyGroupKey, ProjectJoinedStageOutputRole,
    };
    let sources: Vec<S> = match &entry.root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => root
            .window_stage
            .input_aggregation
            .stage_outputs
            .iter()
            .cloned()
            .map(S::ProjectJoinedStageOutputOccurrence)
            .collect(),
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_) => entry
            .fields
            .iter()
            .filter_map(|field| match &field.source {
                Src::ProjectNoJoinGroupedOutput(source) => {
                    Some(S::ProjectNoJoinGroupedOutput(source.clone()))
                }
                _ => None,
            })
            .collect(),
    };
    let mut values = Vec::new();
    for (position, source) in sources.into_iter().enumerate() {
        let (completed, introduction, nulling) = match &source {
            S::ProjectJoinedStageOutputOccurrence(stage) => {
                let completed = _completed_field_for_source(entry, stage)?;
                match (&stage.role, &stage.group_key) {
                    // A computed LET determinant is no single input field occurrence.
                    (
                        ProjectJoinedStageOutputRole::GroupKey,
                        Some(ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key)),
                    ) => {
                        let joined = &key.field_semantics.joined_field;
                        (
                            completed,
                            Some(U::ProjectIRJoinInputUseOccurrence(
                                joined.introduction_use.clone(),
                            )),
                            joined.nulling_joins.clone(),
                        )
                    }
                    _ => (completed, None, Vec::new()),
                }
            }
            S::ProjectNoJoinGroupedOutput(grouped) => (
                _completed_field_for_source(entry, grouped)?,
                None,
                Vec::new(),
            ),
            _ => unreachable!("group sources are stage outputs or replay grouped outputs"),
        };
        let field = ProjectIRQueryBlockRowField {
            field_position: position as i64,
            evidence: completed.field.clone(),
            semantic_source: source,
            effective_nullability: completed.field.nullability,
            introduction_use: introduction,
            nulling_joins: nulling,
            final_identity: None,
        };
        field.__post_init__()?;
        values.push(Arc::new(field));
    }
    if values.is_empty() {
        return Err(value_error(
            "Concrete aggregate stage requires exact output fields.",
        ));
    }
    Ok(values)
}

/// py: `_project/project_query_block_ir.py:2778`
pub fn _window_selected_sources(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
) -> Vec<crate::_project::project_query_block_ir::ProjectIRQueryBlockWindowSelectedEvidence> {
    use ProjectIRQueryBlockWindowSelectedEvidence as W;
    match &entry.root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => root
            .window_stage
            .computations
            .iter()
            .cloned()
            .map(W::ProjectConcreteWindowComputation)
            .collect(),
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => root
            .window_outputs
            .iter()
            .cloned()
            .map(W::ProjectModuleWindowOutputFact)
            .collect(),
    }
}

/// py: `_project/project_query_block_ir.py:2795`
pub fn _window_source_binding(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
    evidence: &crate::_project::project_query_block_ir::ProjectIRQueryBlockWindowSelectedEvidence,
) -> Result<
    crate::py::ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtcc7a31e,
    PyError,
> {
    use crate::py::ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtcc7a31e as B;
    match evidence {
        ProjectIRQueryBlockWindowSelectedEvidence::ProjectConcreteWindowComputation(
            computation,
        ) => {
            let ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) = &entry.root else {
                panic!("AttributeError: replay root has no attribute 'window_stage'");
            };
            let matches: Vec<_> = root
                .window_stage
                .selected_results
                .iter()
                .filter(|item| Arc::ptr_eq(&item.computation, computation))
                .collect();
            match matches.as_slice() {
                [binding] => Ok(B::ProjectSelectedWindowResultBinding((*binding).clone())),
                _ => Err(value_error(
                    "Selected computation requires one exact result binding.",
                )),
            }
        }
        ProjectIRQueryBlockWindowSelectedEvidence::ProjectModuleWindowOutputFact(fact) => {
            Ok(B::ProjectModuleWindowOutputFact(fact.clone()))
        }
    }
}

/// py: `_project/project_query_block_ir.py:2814`
pub fn _window_query_fields(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
    incoming: &[std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockRowField,
    >],
) -> Result<
    (
        Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowField>>,
        Vec<crate::py::ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtcc7a31e>,
    ),
    PyError,
> {
    use crate::py::ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtcc7a31e as B;
    use ProjectIRQueryBlockSemanticFieldSource as S;
    let mut selected_sources = Vec::new();
    let mut fields = incoming.to_vec();
    for (offset, evidence) in _window_selected_sources(entry).iter().enumerate() {
        let source = _window_source_binding(entry, evidence)?;
        let completed = _completed_field_for_source(entry, &source)?;
        let semantic_source = match &source {
            B::ProjectSelectedWindowResultBinding(b) => {
                S::ProjectSelectedWindowResultBinding(b.clone())
            }
            B::ProjectModuleWindowOutputFact(f) => S::ProjectModuleWindowOutputFact(f.clone()),
        };
        selected_sources.push(source);
        let field = ProjectIRQueryBlockRowField {
            field_position: (incoming.len() + offset) as i64,
            evidence: completed.field.clone(),
            semantic_source,
            effective_nullability: completed.field.nullability,
            introduction_use: None,
            nulling_joins: Vec::new(),
            final_identity: None,
        };
        field.__post_init__()?;
        fields.push(Arc::new(field));
    }
    Ok((fields, selected_sources))
}

/// py: `_project/project_query_block_ir.py:2842`
pub fn _direct_source_position(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
    source: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedOutputField,
    >,
    incoming_fields: &[std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockRowField,
    >],
    ast: &pietto_ast::ast_nodes::Ast,
) -> Option<i64> {
    use pietto_ast::ast_nodes::{Definition as D, Expr as X};
    use pietto_project_core::_project::model::ProjectRowFieldProvenanceKind;
    use pietto_project_core::_project::project_final_outputs::ProjectCompletedOutputSource as Src;
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as Res;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    let authority = &source.source;
    let positions = |keep: &dyn Fn(&ProjectIRQueryBlockRowField) -> bool| -> Vec<i64> {
        incoming_fields
            .iter()
            .filter(|field| keep(field))
            .map(|field| field.field_position)
            .collect()
    };
    let same_authority =
        |field: &ProjectIRQueryBlockRowField| field.semantic_source.py_id() == authority.py_id();
    let matches = match (&entry.root, authority) {
        (
            ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_),
            Src::ProjectConcreteJoinedNamespaceExpression(a),
        ) => {
            if !matches!(a.expression, X::NameExpr(_) | X::DottedNameExpr(_)) {
                return None;
            }
            let [Res::ProjectScalarReferenceResolution(resolution)] = a.resolutions.as_slice()
            else {
                return None;
            };
            let target = resolution.target.as_ref()?;
            positions(
                &|field| matches!(&field.semantic_source, ProjectIRQueryBlockSemanticFieldSource::ProjectJoinedRowFieldSemantics(s) if Arc::ptr_eq(&s.scalar_field, target)),
            )
        }
        (
            ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_),
            Src::ProjectJoinedStageOutputOccurrence(_) | Src::ProjectSelectedWindowResultBinding(_),
        ) => positions(&same_authority),
        (ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_), _) => return None,
        (
            ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root),
            Src::ProjectNoJoinScalarExpression(a),
        ) => {
            let provenance = source
                .field
                .provenance
                .as_ref()
                .map(|provenance| provenance.kind);
            // A `let` name that renames an input field reads that field.
            let expression = match a.expression {
                X::NameExpr(id)
                    if provenance == Some(ProjectRowFieldProvenanceKind::LetDerived) =>
                {
                    use pietto_project_core::py::NameExprOrDottedNameExpr as E;
                    match pietto_project_core::_project::aggregate_grouped_clause_facts::_effective_field_let_expression(
                        ast,
                        id,
                        &root.let_scope.binding_expressions,
                        &Default::default(),
                    )? {
                        E::NameExpr(id)
                            if root.let_scope.binding_expressions.contains_key(&ast.get(id).name) =>
                        {
                            return None;
                        }
                        E::NameExpr(id) => X::NameExpr(id),
                        E::DottedNameExpr(id) => X::DottedNameExpr(id),
                    }
                }
                _ if provenance != Some(ProjectRowFieldProvenanceKind::DirectProjection) => {
                    return None;
                }
                expression => expression,
            };
            let name = match expression {
                X::NameExpr(id) => ast.get(id).name.clone(),
                X::DottedNameExpr(id) => {
                    let parts = &ast.get(id).parts;
                    if parts.len() != 2 {
                        return None;
                    }
                    let from_clause = match root.owner.definition {
                        O::Definition(D::TableDef(def)) => ast.get(def).from_clause,
                        O::Definition(D::QueryDef(def)) => ast.get(def).from_clause,
                        _ => panic!("AttributeError: definition has no attribute 'from_clause'"),
                    };
                    let from_clause = ast.get(from_clause);
                    // `binding_name or source_name`: an empty binding name falls through too.
                    let binding = from_clause
                        .binding_name
                        .as_deref()
                        .filter(|name| !name.is_empty())
                        .unwrap_or(&from_clause.source_name);
                    if parts[0] != binding {
                        return None;
                    }
                    parts[1].clone()
                }
                _ => return None,
            };
            let target = root.input_schema.fields.get(&name)?;
            positions(&|field| Arc::ptr_eq(&field.evidence, target))
        }
        (
            ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_),
            Src::ProjectNoJoinGroupedOutput(_) | Src::ProjectModuleWindowOutputFact(_),
        ) => positions(&same_authority),
        (ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_), _) => return None,
    };
    match matches.as_slice() {
        [position] => Some(*position),
        _ => None,
    }
}

/// py: `_project/project_query_block_ir.py:2930`
pub fn _final_query_fields(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
    incoming: &[std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockRowField,
    >],
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<
    Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowField>>,
    PyError,
> {
    let mut values = Vec::new();
    for (position, completed) in entry.fields.iter().enumerate() {
        let (introduction, nulling) = match _direct_source_position(entry, completed, incoming, ast)
        {
            None => (None, Vec::new()),
            Some(direct) => {
                let direct = &incoming[direct as usize];
                (
                    direct.introduction_use.clone(),
                    direct.nulling_joins.clone(),
                )
            }
        };
        let field = ProjectIRQueryBlockRowField {
            field_position: position as i64,
            evidence: completed.field.clone(),
            semantic_source: ProjectIRQueryBlockSemanticFieldSource::ProjectCompletedOutputField(
                completed.clone(),
            ),
            effective_nullability: completed.field.nullability,
            introduction_use: introduction,
            nulling_joins: nulling,
            final_identity: Some(completed.identity.clone()),
        };
        field.__post_init__()?;
        values.push(Arc::new(field));
    }
    Ok(values)
}

/// py: `_project/project_query_block_ir.py:2957`
pub fn _joined_input_sources(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
) -> Vec<
    std::sync::Arc<
        pietto_project_core::_project::project_joined_row_semantics::ProjectJoinedRowFieldSemantics,
    >,
> {
    match &entry.root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => root
            .window_stage
            .input_aggregation
            .input_filter
            .fields
            .clone(),
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_) => Vec::new(),
    }
}

/// py: `_project/project_query_block_ir.py:2966`
pub fn _completed_aggregate_context(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
    operator: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence,
    >,
) -> Result<
    std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
    >,
    PyError,
> {
    use ProjectIRQueryBlockAggregateSemanticBasis as B;
    let (basis, mode) = match &entry.root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
            let aggregation = &root.window_stage.input_aggregation;
            (
                B::ProjectConcreteJoinedAggregation(aggregation.clone()),
                aggregation.mode,
            )
        }
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
            (B::ProjectConcreteNoJoinReplay(root.clone()), root.mode)
        }
    };
    let (group_keys, aggregate_outputs) = _aggregate_basis_values(&basis, mode)?;
    let context = ProjectIRQueryBlockAggregateEvaluationContext {
        operator: ProjectIRQueryBlockAggregateOperator::ProjectIRQueryBlockOperatorOccurrence(
            operator.clone(),
        ),
        semantic_basis: basis,
        mode,
        group_keys,
        aggregate_outputs,
    };
    context.__post_init__()?;
    Ok(Arc::new(context))
}

/// py: `_project/project_query_block_ir.py:2991`
pub fn _build_completed_structure(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
    input_output: &crate::_project::project_query_block_ir::ProjectIRQueryBlockInputRowOutput,
    allocation: &std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    source_owner: Option<
        &std::sync::Arc<
            pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
        >,
    >,
    source_relational: Option<&std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>>,
    dependency: Option<
        &std::sync::Arc<
            pietto_project_core::_project::project_completion::ProjectCompletionDependency,
        >,
    >,
    authority: Option<
        &std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRResolvedRelationAnchor>,
    >,
    compatibility: Option<
        &std::sync::Arc<
            crate::_project::project_query_block_ir::ProjectIRQueryBlockRowCompatibility,
        >,
    >,
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<std::sync::Arc<crate::_project::project_query_block_ir::_PendingCompleted>, PyError> {
    use crate::py::ProjectIRQueryBlockOperatorEvidenceOrProjectDistinct as V;
    use crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrence as U;
    use crate::py::ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtc4531f8 as ScalarSource;
    use crate::py::ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtcc7a31e as Selected;
    use ProjectIRLogicalOperatorKind as L;
    use ProjectIRQueryBlockOperatorKind as K;
    use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleFactOccurrenceRole;
    use pietto_project_core::_project::project_ir::{
        ProjectIRFieldAnchor, ProjectIRInputSlotRef, ProjectIROperatorFlowUseOccurrence,
        ProjectIROutputValueOccurrence, ProjectIROutputValueRef, ProjectIRPlanNodeRef,
        ProjectIRRelationAnchor, ProjectIRStageFieldAnchor, ProjectIRUseAnchor,
        ProjectIRUseOccurrence,
    };
    use pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState;
    let specs = _operator_specs(entry, ast)?;
    let relation = Arc::new(ProjectIRRelationAnchor {
        identity: _declaration_identity(&entry.owner),
    });
    let mut current = allocation.clone();
    let mut incoming = input_output.clone();
    let joined_sources = _joined_input_sources(entry);
    let mut operators = Vec::new();
    let mut row_outputs = Vec::new();
    let mut scalar_outputs = Vec::new();
    let mut slots = Vec::new();
    let mut uses = Vec::new();
    let mut contexts = Vec::new();
    let mut policies = Vec::new();
    let mut effects = Vec::new();
    let active_kind = _active_root_operator_kind(entry);
    let mut active_output: Option<Arc<ProjectIRQueryBlockRowOutput>> = None;
    for (kind, evidence) in specs {
        let node = Arc::new(ProjectIRPlanNodeOccurrence {
            r#ref: Arc::new(ProjectIRPlanNodeRef {
                scope: allocation.scope.clone(),
                position: current.next_plan_node_position,
            }),
            anchor: relation.clone(),
        });
        let evidence = match (&kind, evidence) {
            (
                K::ProjectIRQueryBlockOperatorExtensionKind(
                    ProjectIRQueryBlockOperatorExtensionKind::Distinct,
                ),
                evidence,
            ) => {
                let (
                    V::ProjectDistinct(semantic),
                    ProjectIRQueryBlockInputRowOutput::ProjectIRQueryBlockRowOutput(input),
                ) = (evidence, &incoming)
                else {
                    return Err(value_error(
                        "DISTINCT requires its exact completed projection input.",
                    ));
                };
                let comparison = ProjectIRDistinctComparison {
                    semantic,
                    input_output: input.clone(),
                };
                comparison.__post_init__()?;
                ProjectIRQueryBlockOperatorEvidence::ProjectIRDistinctComparison(Arc::new(
                    comparison,
                ))
            }
            (_, V::ProjectDistinct(_)) => {
                return Err(value_error(
                    "Raw DISTINCT evidence requires its IR comparison image.",
                ));
            }
            (_, V::ProjectIRQueryBlockOperatorEvidence(evidence)) => evidence,
        };
        let operator = ProjectIRQueryBlockOperatorOccurrence {
            node: node.clone(),
            kind: kind.clone(),
            evidence,
        };
        operator.__post_init__()?;
        let operator = Arc::new(operator);
        let incoming_fields = _preserved_query_fields(
            &incoming,
            if matches!(
                incoming,
                ProjectIRQueryBlockInputRowOutput::ProjectIRJoinRowOutput(_)
            ) {
                &joined_sources
            } else {
                &[]
            },
        )?;
        let mut selected_sources = Vec::new();
        let fields = match &kind {
            K::ProjectIRLogicalOperatorKind(L::GroupAggregate) => _group_query_fields(entry)?,
            K::ProjectIRLogicalOperatorKind(L::WindowEvaluation) => {
                let (fields, selected) = _window_query_fields(entry, &incoming_fields)?;
                selected_sources = selected;
                fields
            }
            K::ProjectIRLogicalOperatorKind(L::FinalProjection) => {
                _final_query_fields(entry, &incoming_fields, ast)?
            }
            _ => incoming_fields,
        };
        let field_count = fields.len();
        let row_occurrence = Arc::new(ProjectIROutputValueOccurrence {
            r#ref: Arc::new(ProjectIROutputValueRef {
                scope: allocation.scope.clone(),
                position: current.next_output_value_position,
            }),
            producer: node.clone(),
            anchor: ProjectIROutputAnchor::ProjectIRRelationAnchor(relation.clone()),
        });
        let row_shape = ProjectIRQueryBlockRowShape {
            relation: relation.clone(),
            producer: node.clone(),
            operator: operator.clone(),
            fields,
        };
        row_shape.__post_init__()?;
        let row_output = ProjectIRQueryBlockRowOutput {
            occurrence: row_occurrence,
            row_shape: Arc::new(row_shape),
        };
        row_output.__post_init__()?;
        let row_output = Arc::new(row_output);
        if kind == active_kind {
            if active_output.is_some() {
                return Err(value_error(
                    "Completed output cannot retain two active row roots.",
                ));
            }
            active_output = Some(row_output.clone());
        }
        let mut owned_scalars: Vec<Arc<ProjectIRQueryBlockScalarOutput>> = Vec::new();
        let scalar_occurrence = |offset: usize, anchor: ProjectIROutputAnchor| {
            Arc::new(ProjectIROutputValueOccurrence {
                r#ref: Arc::new(ProjectIROutputValueRef {
                    scope: allocation.scope.clone(),
                    position: current.next_output_value_position + offset as i64 + 1,
                }),
                producer: node.clone(),
                anchor,
            })
        };
        if kind == K::ProjectIRLogicalOperatorKind(L::WindowEvaluation) {
            let first_position = field_count - selected_sources.len();
            for (offset, source) in selected_sources.into_iter().enumerate() {
                let field_position = (first_position + offset) as i64;
                let occurrence = scalar_occurrence(
                    offset,
                    ProjectIROutputAnchor::ProjectIRStageFieldAnchor(Arc::new(
                        ProjectIRStageFieldAnchor {
                            producer: node.clone(),
                            field_position,
                        },
                    )),
                );
                let (semantic_source, evidence_item) = match source {
                    Selected::ProjectSelectedWindowResultBinding(binding) => (
                        ScalarSource::ProjectSelectedWindowResultBinding(binding.clone()),
                        ProjectIRQueryBlockWindowSelectedEvidence::ProjectConcreteWindowComputation(
                            binding.computation.clone(),
                        ),
                    ),
                    Selected::ProjectModuleWindowOutputFact(fact) => (
                        ScalarSource::ProjectModuleWindowOutputFact(fact.clone()),
                        ProjectIRQueryBlockWindowSelectedEvidence::ProjectModuleWindowOutputFact(
                            fact,
                        ),
                    ),
                };
                let scalar = ProjectIRQueryBlockScalarOutput {
                    occurrence,
                    row_output: row_output.clone(),
                    field_position,
                    semantic_source,
                    final_identity: None,
                };
                scalar.__post_init__()?;
                let scalar = Arc::new(scalar);
                owned_scalars.push(scalar.clone());
                policies.push(ProjectIRQueryBlockWindowPolicy::new(scalar, evidence_item)?);
            }
        } else if kind == K::ProjectIRLogicalOperatorKind(L::FinalProjection) {
            for (offset, completed) in entry.fields.iter().enumerate() {
                let occurrence = scalar_occurrence(
                    offset,
                    ProjectIROutputAnchor::ProjectIRFieldAnchor(Arc::new(ProjectIRFieldAnchor {
                        identity: completed.identity.clone(),
                    })),
                );
                let scalar = ProjectIRQueryBlockScalarOutput {
                    occurrence,
                    row_output: row_output.clone(),
                    field_position: offset as i64,
                    semantic_source: ScalarSource::ProjectCompletedOutputField(completed.clone()),
                    final_identity: Some(completed.identity.clone()),
                };
                scalar.__post_init__()?;
                owned_scalars.push(Arc::new(scalar));
            }
        }
        let slot = Arc::new(ProjectIRInputSlotOccurrence {
            r#ref: Arc::new(ProjectIRInputSlotRef {
                scope: allocation.scope.clone(),
                position: current.next_input_slot_position,
            }),
            consumer: node.clone(),
            input_ordinal: 0,
        });
        let use_ref = Arc::new(ProjectIRUseRef {
            scope: allocation.scope.clone(),
            position: current.next_use_position,
        });
        let r#use = if kind == K::ProjectIRLogicalOperatorKind(L::RelationInput) {
            let (Some(_), Some(authority)) = (dependency, authority) else {
                return Err(value_error(
                    "Replay RELATION_INPUT requires exact dependency roots.",
                ));
            };
            U::ProjectIRUseOccurrence(Arc::new(ProjectIRUseOccurrence {
                r#ref: use_ref,
                output: incoming.occurrence(),
                slot: slot.clone(),
                role: ProjectModuleFactOccurrenceRole::RelationInput,
                source_order: 0,
                anchor: ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(authority.clone()),
            }))
        } else {
            U::ProjectIROperatorFlowUseOccurrence(Arc::new(ProjectIROperatorFlowUseOccurrence {
                r#ref: use_ref,
                output: incoming.occurrence(),
                slot: slot.clone(),
            }))
        };
        operators.push(operator.clone());
        row_outputs.push(row_output.clone());
        scalar_outputs.extend(owned_scalars.iter().cloned());
        slots.push(slot);
        uses.push(r#use);
        effects.push(Arc::new(ProjectIRQueryBlockEffectEvidence::new(
            ProjectIRQueryBlockEffectOutput::ProjectIRQueryBlockRowOutput(row_output.clone()),
        )));
        effects.extend(owned_scalars.iter().map(|scalar| {
            Arc::new(ProjectIRQueryBlockEffectEvidence::new(
                ProjectIRQueryBlockEffectOutput::ProjectIRQueryBlockScalarOutput(scalar.clone()),
            ))
        }));
        if kind == K::ProjectIRLogicalOperatorKind(L::GroupAggregate) {
            contexts.push(_completed_aggregate_context(entry, &operator)?);
        }
        current = Arc::new(ProjectIRAllocationState {
            scope: allocation.scope.clone(),
            next_plan_node_position: current.next_plan_node_position + 1,
            next_output_value_position: current.next_output_value_position
                + 1
                + owned_scalars.len() as i64,
            next_input_slot_position: current.next_input_slot_position + 1,
            next_use_position: current.next_use_position + 1,
        });
        incoming = ProjectIRQueryBlockInputRowOutput::ProjectIRQueryBlockRowOutput(row_output);
    }
    let Some(active_output) = active_output else {
        return Err(value_error(
            "Completed output requires one constructed active row root.",
        ));
    };
    Ok(Arc::new(_PendingCompleted {
        semantic_entry: entry.clone(),
        source_owner: source_owner.cloned(),
        source_relational: source_relational.cloned(),
        starting_allocation: allocation.clone(),
        ending_allocation: current,
        operators,
        row_outputs,
        scalar_outputs,
        slots,
        uses,
        aggregate_contexts: contexts,
        window_policies: policies,
        effects,
        dependency: dependency.cloned(),
        authority: authority.cloned(),
        compatibility: compatibility.cloned(),
        active_output,
        join_prefix: None,
    }))
}

impl ProjectIRQueryBlockInputRowOutput {
    /// `output.occurrence`.
    pub fn occurrence(
        &self,
    ) -> Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence> {
        match self {
            Self::ProjectIRRelationRowOutput(o) => o.occurrence.clone(),
            Self::ProjectIRJoinRowOutput(o) => o.occurrence.clone(),
            Self::ProjectIRQueryBlockRowOutput(o) => o.occurrence.clone(),
        }
    }
}

/// py: `_project/project_query_block_ir.py:3217`
pub fn _pending_active_output(
    entry: &crate::_project::project_query_block_ir::_PendingEntry,
) -> Option<crate::_project::project_query_block_ir::ProjectIRActiveRowOutput> {
    use ProjectIRActiveRowOutput as O;
    match entry {
        _PendingEntry::PendingReuse(e) => {
            Some(O::ProjectIRRelationRowOutput(e.active_output.clone()))
        }
        _PendingEntry::PendingRebound(e) => {
            Some(O::ProjectIRRelationRowOutput(e.active_output.clone()))
        }
        _PendingEntry::PendingCompleted(e) => {
            Some(O::ProjectIRQueryBlockRowOutput(e.active_output.clone()))
        }
        _PendingEntry::PendingSet(e) => {
            Some(O::ProjectIRQueryBlockRowOutput(e.active_output.clone()))
        }
        _PendingEntry::PendingValues(e) => {
            Some(O::ProjectIRQueryBlockRowOutput(e.active_output.clone()))
        }
        _PendingEntry::PendingTerminal(_) => None,
    }
}

/// py: `_project/project_query_block_ir.py:3233`
pub fn _owner_for_output(
    owners: &[std::sync::Arc<
        pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    >],
    output: &std::sync::Arc<
        pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence,
    >,
) -> Result<
    Option<
        std::sync::Arc<pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence>,
    >,
    PyError,
> {
    let ProjectIROutputAnchor::ProjectIRRelationAnchor(anchor) = &output.anchor else {
        return Ok(None);
    };
    let matches: Vec<_> = owners
        .iter()
        .filter(|owner| *_declaration_identity(owner) == *anchor.identity)
        .collect();
    if matches.len() > 1 {
        return Err(value_error(
            "Output relation identity cannot select an owner winner.",
        ));
    }
    Ok(matches.first().map(|owner| (*owner).clone()))
}

/// py: `_project/project_query_block_ir.py:3249`
pub fn _historical_required_fields(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_completion::ProjectExistingEffectiveOutput,
    >,
) -> Result<Vec<std::sync::Arc<pietto_project_core::_project::model::ProjectRowField>>, PyError> {
    use pietto_project_core::_project::model::ProjectRelationRowSchemaStatus;
    let semantic = entry.fragment.semantic_facts();
    let schema = semantic.input_state.as_ref().and_then(|state| {
        if state.status == ProjectRelationRowSchemaStatus::Concrete {
            state.schema.as_ref().filter(|schema| !schema.is_unknown)
        } else {
            None
        }
    });
    let Some(schema) = schema else {
        return Err(value_error(
            "Historical rebound requires concrete INPUT row authority.",
        ));
    };
    Ok(schema.fields.values().cloned().collect())
}

/// py: `_project/project_query_block_ir.py:3263`
pub fn _build_rebound_pending(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_completion::ProjectExistingEffectiveOutput,
    >,
    dependency: &std::sync::Arc<
        pietto_project_core::_project::project_completion::ProjectCompletionDependency,
    >,
    upstream_owner: &std::sync::Arc<
        pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    >,
    active_output: &crate::_project::project_query_block_ir::ProjectIRActiveRowOutput,
    compatibility: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockRowCompatibility,
    >,
    plan: &std::sync::Arc<
        pietto_project_core::_project::project_ir_composition::ProjectIRProjectPlan,
    >,
    allocation: &std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<std::sync::Arc<crate::_project::project_query_block_ir::_PendingRebound>, PyError> {
    use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleFactOccurrenceRole;
    use pietto_project_core::_project::project_ir::{
        ProjectIRInputSlotRef, ProjectIRUseAnchor, ProjectIRUseOccurrence,
    };
    use pietto_project_core::_project::project_ir_construction::{
        ProjectIRAllocationState, ProjectIRSingleRelationFragment,
        build_project_ir_single_relation_fragment,
    };
    let fragment = match build_project_ir_single_relation_fragment(
        ast,
        &entry.fragment.semantic_facts(),
        &plan.attribution,
        allocation,
    ) {
        ProjectIRSingleRelationFragment::ProjectIRConcreteSingleRelationFragment(fragment) => {
            fragment
        }
        ProjectIRSingleRelationFragment::ProjectIRNonConcreteSingleRelationFragment(_) => {
            return Err(value_error(
                "Historical rebound requires concrete local semantics.",
            ));
        }
    };
    let authority = _resolved_relation_anchor(dependency, plan)?;
    let fragment_end = &fragment.ending_allocation;
    let slot = Arc::new(ProjectIRInputSlotOccurrence {
        r#ref: Arc::new(ProjectIRInputSlotRef {
            scope: allocation.scope.clone(),
            position: fragment_end.next_input_slot_position,
        }),
        consumer: _relation_input_node(&fragment)?,
        input_ordinal: 0,
    });
    let r#use = Arc::new(ProjectIRUseOccurrence {
        r#ref: Arc::new(ProjectIRUseRef {
            scope: allocation.scope.clone(),
            position: fragment_end.next_use_position,
        }),
        output: active_output.occurrence(),
        slot: slot.clone(),
        role: ProjectModuleFactOccurrenceRole::RelationInput,
        source_order: 0,
        anchor: ProjectIRUseAnchor::ProjectIRResolvedRelationAnchor(authority.clone()),
    });
    let ending = Arc::new(ProjectIRAllocationState {
        scope: allocation.scope.clone(),
        next_plan_node_position: fragment_end.next_plan_node_position,
        next_output_value_position: fragment_end.next_output_value_position,
        next_input_slot_position: fragment_end.next_input_slot_position + 1,
        next_use_position: fragment_end.next_use_position + 1,
    });
    let pending = _PendingRebound {
        semantic_entry: entry.clone(),
        starting_allocation: allocation.clone(),
        ending_allocation: ending,
        aggregate_contexts: _historical_rebound_contexts(&fragment)?,
        active_output: fragment.root_relation_output.clone(),
        fragment,
        dependency: dependency.clone(),
        upstream_owner: upstream_owner.clone(),
        authority,
        slot,
        r#use,
        compatibility: compatibility.clone(),
    };
    pending.__post_init__()?;
    Ok(Arc::new(pending))
}

impl ProjectIRActiveRowOutput {
    /// `output.occurrence`.
    pub fn occurrence(
        &self,
    ) -> Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence> {
        match self {
            Self::ProjectIRRelationRowOutput(o) => o.occurrence.clone(),
            Self::ProjectIRQueryBlockRowOutput(o) => o.occurrence.clone(),
        }
    }
}

/// A pending terminal's blocker (Python `object`): final evidence, or the pending upstream
/// terminal(s) that `_build_final_entries` swaps for their built terminals.
#[derive(Clone)]
pub enum _PendingBlocker {
    Final(ProjectIRQueryBlockTerminalBlocker),
    Upstream(Arc<_PendingTerminal>),
    Inputs(Vec<Arc<_PendingTerminal>>),
}

/// The pending terminal behind an entry whose active output is None.
fn _pending_terminal(entry: &_PendingEntry) -> Arc<_PendingTerminal> {
    match entry {
        _PendingEntry::PendingTerminal(terminal) => terminal.clone(),
        _ => unreachable!("only a pending terminal has no active output"),
    }
}

fn _terminal_pending(
    semantic_entry: &ProjectIRQueryBlockSemanticEntry,
    reason: ProjectIRQueryBlockTerminalReason,
    blocker: _PendingBlocker,
    allocation: &Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
) -> _PendingEntry {
    _PendingEntry::PendingTerminal(Arc::new(_PendingTerminal {
        semantic_entry: semantic_entry.clone(),
        reason,
        blocker,
        allocation: allocation.clone(),
    }))
}

/// py: `_project/project_query_block_ir.py:3325`
pub fn _build_pending_entries(
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<
    (
        Vec<crate::_project::project_query_block_ir::_PendingEntry>,
        indexmap::IndexMap<usize, crate::_project::project_query_block_ir::_PendingEntry>,
        std::sync::Arc<
            pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
        >,
    ),
    PyError,
> {
    use crate::py::ProjectExistingEffectiveOutputOrProjectCompletedEffectiveOutputEtcc82587 as C;
    use ProjectIRQueryBlockTerminalBlocker as B;
    use ProjectIRQueryBlockTerminalReason as R;
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as E;
    use pietto_project_core::_project::project_single_match::ProjectSingleMatchState;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as Def;
    let verification = &completed.verification;
    let overlay = &completed.effective_outputs;
    let plan = &verification.root.evaluation.project_plan;
    if !verification.verified()
        || !Arc::ptr_eq(&completed.completion, &overlay.base)
        || !Arc::ptr_eq(&completed.completion.verification, verification)
        || !crate::py::same_objects(&overlay.owners, &completed.completion.owners)
        || !crate::py::same_objects(&overlay.schedule, &completed.completion.schedule)
    {
        return Err(value_error(
            "Query-block construction requires exact Slice-13 roots.",
        ));
    }
    let semantic_by_owner: std::collections::HashMap<usize, &E> =
        crate::py::zip_strict(&overlay.owners, &overlay.entries)?
            .into_iter()
            .map(|(owner, entry)| (owner.py_id(), entry))
            .collect();
    let mut pending_by_owner: indexmap::IndexMap<usize, _PendingEntry> = indexmap::IndexMap::new();
    let mut current = verification.root.join_regions.ending_allocation.clone();
    let mut prefixes: Vec<
        Arc<crate::_project::project_query_block_ir_algebra::ProjectIRComposedJoinPrefix>,
    > = Vec::new();
    // Blocked owners are reported as zero-allocation terminals, never evaluated.
    for owner in overlay
        .schedule
        .iter()
        .chain(&completed.completion.topology.blocked_owners)
    {
        let semantic_entry = semantic_by_owner[&owner.py_id()];
        let invalid_requests: Vec<_> = completed
            .single_matches
            .entries
            .iter()
            .filter(|item| {
                Arc::ptr_eq(&item.request.owner, owner)
                    && item.state == ProjectSingleMatchState::Invalid
            })
            .cloned()
            .collect();
        if !invalid_requests.is_empty()
            && matches!(
                semantic_entry,
                E::ProjectExistingEffectiveOutput(_)
                    | E::ProjectCompletedEffectiveOutput(_)
                    | E::ProjectCompletedSetOutput(_)
                    | E::ProjectCompletedValuesOutput(_)
            )
        {
            pending_by_owner.insert(
                owner.py_id(),
                _terminal_pending(
                    semantic_entry,
                    R::InvalidSingleMatch,
                    _PendingBlocker::Final(B::SingleMatches(invalid_requests)),
                    &current,
                ),
            );
            continue;
        }
        let pending = match semantic_entry {
            E::ProjectEffectiveOutputTerminal(_)
            | E::ProjectEffectiveOutputCompletionTerminal(_) => _terminal_pending(
                semantic_entry,
                R::SemanticOutputNonConcrete,
                _PendingBlocker::Final(B::SemanticEntry(semantic_entry.clone())),
                &current,
            ),
            E::ProjectExistingEffectiveOutput(existing) => {
                if matches!(existing.owner.definition, Def::Definition(D::SourceDef(_))) {
                    _PendingEntry::PendingReuse(Arc::new(_PendingReuse {
                        semantic_entry: existing.clone(),
                        allocation: current.clone(),
                        active_output: existing.output.clone(),
                    }))
                } else {
                    let [dependency] = existing.dependencies.as_slice() else {
                        return Err(value_error(
                            "Historical no-JOIN output requires one dependency.",
                        ));
                    };
                    let upstream = pending_by_owner[&dependency.target.py_id()].clone();
                    match _pending_active_output(&upstream) {
                        None => _terminal_pending(
                            semantic_entry,
                            R::ActiveUpstreamIrNonConcrete,
                            _PendingBlocker::Upstream(_pending_terminal(&upstream)),
                            &current,
                        ),
                        Some(active_output) => {
                            let edge = _historical_cross_edge(plan, existing)?;
                            if Arc::ptr_eq(&edge.r#use.output, &active_output.occurrence()) {
                                _PendingEntry::PendingReuse(Arc::new(_PendingReuse {
                                    semantic_entry: existing.clone(),
                                    allocation: current.clone(),
                                    active_output: existing.output.clone(),
                                }))
                            } else {
                                let compatibility = _row_compatibility(
                                    &active_output,
                                    &edge.authority.target,
                                    &_active_output_identities(
                                        &ProjectIRActiveRowOutput::ProjectIRRelationRowOutput(
                                            edge.producer.root_relation_output.clone(),
                                        ),
                                    )?,
                                    &_historical_required_fields(existing)?,
                                )?;
                                if !compatibility.satisfied() {
                                    _terminal_pending(
                                        semantic_entry,
                                        R::ActiveUpstreamRowIncompatible,
                                        _PendingBlocker::Final(B::RowCompatibility(compatibility)),
                                        &current,
                                    )
                                } else {
                                    let pending = _build_rebound_pending(
                                        existing,
                                        dependency,
                                        &dependency.target,
                                        &active_output,
                                        &compatibility,
                                        plan,
                                        &current,
                                        ast,
                                    )?;
                                    current = pending.ending_allocation.clone();
                                    _PendingEntry::PendingRebound(pending)
                                }
                            }
                        }
                    }
                }
            }
            E::ProjectCompletedValuesOutput(values) => {
                let pending = _build_values_structure(values, &current)?;
                current = pending.ending_allocation.clone();
                _PendingEntry::PendingValues(pending)
            }
            E::ProjectCompletedSetOutput(set) => {
                let producers: Vec<&_PendingEntry> = set
                    .root
                    .uses
                    .iter()
                    .map(|item| &pending_by_owner[&item.authority.owner.py_id()])
                    .collect();
                let incoming: Vec<Option<ProjectIRActiveRowOutput>> = producers
                    .iter()
                    .map(|item| _pending_active_output(item))
                    .collect();
                if incoming.iter().any(Option::is_none) {
                    let blockers = producers
                        .iter()
                        .zip(&incoming)
                        .filter(|(_, output)| output.is_none())
                        .map(|(item, _)| _pending_terminal(item))
                        .collect();
                    _terminal_pending(
                        semantic_entry,
                        R::ActiveInputsIrNonConcrete,
                        _PendingBlocker::Inputs(blockers),
                        &current,
                    )
                } else {
                    let inputs: Vec<_> = incoming.into_iter().flatten().collect();
                    let pending = _build_set_structure(set, &inputs, &current)?;
                    current = pending.ending_allocation.clone();
                    _PendingEntry::PendingSet(pending)
                }
            }
            E::ProjectCompletedEffectiveOutput(entry) => match &entry.root {
                ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_) => {
                    // A joined tail reads its one current JOIN region: no authored
                    // JOIN joins by itself, so there is no historical region.
                    let regions: Vec<_> = overlay
                        .current_regions
                        .iter()
                        .filter(|region| Arc::ptr_eq(&region.ledger.owner, owner))
                        .collect();
                    let [region] = regions.as_slice() else {
                        return Err(value_error(
                            "Composed JOIN requires one exact semantic region.",
                        ));
                    };
                    let unavailable: Vec<_> = entry
                        .dependencies
                        .iter()
                        .map(|d| &pending_by_owner[&d.target.py_id()])
                        .filter(|item| _pending_active_output(item).is_none())
                        .map(_pending_terminal)
                        .collect();
                    if !unavailable.is_empty() {
                        _terminal_pending(
                            semantic_entry,
                            R::ActiveInputsIrNonConcrete,
                            _PendingBlocker::Inputs(unavailable),
                            &current,
                        )
                    } else {
                        let active: std::collections::HashMap<usize, _> = pending_by_owner
                            .iter()
                            .filter_map(|(identity, item)| {
                                _pending_active_output(item)
                                    .map(|output| (*identity, output.relational()))
                            })
                            .collect();
                        let prefix = crate::_project::project_query_block_ir_algebra::build_project_ir_join_prefix(
                            completed, entry, region, &active, &current, &prefixes,
                        )?;
                        let tail = _build_completed_structure(
                            entry,
                            &ProjectIRQueryBlockInputRowOutput::ProjectIRJoinRowOutput(
                                prefix.final_join.output.clone(),
                            ),
                            &prefix.ending_allocation,
                            None,
                            None,
                            None,
                            None,
                            None,
                            ast,
                        )?;
                        let mut pending = (*tail).clone();
                        pending.starting_allocation = current.clone();
                        pending.join_prefix = Some(prefix.clone());
                        prefixes.push(prefix);
                        current = pending.ending_allocation.clone();
                        _PendingEntry::PendingCompleted(Arc::new(pending))
                    }
                }
                ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
                    let [dependency] = entry.dependencies.as_slice() else {
                        return Err(value_error("No-JOIN replay requires one exact dependency."));
                    };
                    let upstream = pending_by_owner[&dependency.target.py_id()].clone();
                    match _pending_active_output(&upstream) {
                        None => _terminal_pending(
                            semantic_entry,
                            R::ActiveUpstreamIrNonConcrete,
                            _PendingBlocker::Upstream(_pending_terminal(&upstream)),
                            &current,
                        ),
                        Some(active_output) => {
                            let concrete = match semantic_by_owner[&dependency.target.py_id()] {
                                E::ProjectExistingEffectiveOutput(e) => {
                                    C::ProjectExistingEffectiveOutput(e.clone())
                                }
                                E::ProjectCompletedEffectiveOutput(e) => {
                                    C::ProjectCompletedEffectiveOutput(e.clone())
                                }
                                E::ProjectCompletedSetOutput(e) => {
                                    C::ProjectCompletedSetOutput(e.clone())
                                }
                                E::ProjectCompletedValuesOutput(e) => {
                                    C::ProjectCompletedValuesOutput(e.clone())
                                }
                                _ => {
                                    return Err(value_error(
                                        "Concrete replay requires concrete semantics.",
                                    ));
                                }
                            };
                            let authority = _resolved_relation_anchor(dependency, plan)?;
                            let required: Vec<_> =
                                root.input_schema.fields.values().cloned().collect();
                            let compatibility = _row_compatibility(
                                &active_output,
                                &authority.target,
                                &_semantic_entry_identities(&concrete)?,
                                &required,
                            )?;
                            if !compatibility.satisfied() {
                                _terminal_pending(
                                    semantic_entry,
                                    R::ActiveUpstreamRowIncompatible,
                                    _PendingBlocker::Final(B::RowCompatibility(compatibility)),
                                    &current,
                                )
                            } else {
                                let pending = _build_completed_structure(
                                    entry,
                                    &active_output.input(),
                                    &current,
                                    Some(&dependency.target),
                                    None,
                                    Some(dependency),
                                    Some(&authority),
                                    Some(&compatibility),
                                    ast,
                                )?;
                                current = pending.ending_allocation.clone();
                                _PendingEntry::PendingCompleted(pending)
                            }
                        }
                    }
                }
            },
        };
        pending_by_owner.insert(owner.py_id(), pending);
    }
    let entries = overlay
        .owners
        .iter()
        .map(|owner| pending_by_owner[&owner.py_id()].clone())
        .collect();
    Ok((entries, pending_by_owner, current))
}

/// py: `_project/project_query_block_ir.py:3609`
pub fn _grain_origin_extension(
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    pending_by_owner: &indexmap::IndexMap<
        usize,
        crate::_project::project_query_block_ir::_PendingEntry,
    >,
) -> Result<
    std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOriginExtension,
    >,
    PyError,
> {
    use crate::py::ProjectDistinctGrainOriginOrProjectSetGrainOrigin as G;
    use crate::py::ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671 as O;
    use pietto_project_core::_project::project_grain::ProjectGroupedGrainFactorIdentity;
    let scheduled: Vec<&_PendingEntry> = completed
        .effective_outputs
        .schedule
        .iter()
        .map(|owner| &pending_by_owner[&owner.py_id()])
        .collect();
    let mut origins: Vec<O> = Vec::new();
    for pending in &scheduled {
        let contexts = match pending {
            _PendingEntry::PendingRebound(p) => &p.aggregate_contexts,
            _PendingEntry::PendingCompleted(p) => &p.aggregate_contexts,
            _ => continue,
        };
        for context in contexts {
            let (kind, factor) = if context.mode == ProjectJoinedAggregationMode::Grouped {
                (
                    ProjectGrainOriginKind::GroupedResult,
                    Some(ProjectGroupedGrainFactorIdentity::new(
                        context.grouped_owner(),
                        context.operator.node().r#ref.clone(),
                        context.clone(),
                    )),
                )
            } else {
                (ProjectGrainOriginKind::GlobalAggregate, None)
            };
            let origin = ProjectIRQueryBlockGrainOrigin {
                kind,
                context: context.clone(),
                factor,
            };
            origin.__post_init__()?;
            origins.push(O::ProjectIRQueryBlockGrainOrigin(Arc::new(origin)));
        }
    }
    for pending in &scheduled {
        if let _PendingEntry::PendingCompleted(p) = pending {
            for operator in &p.operators {
                if let ProjectIRQueryBlockOperatorEvidence::ProjectIRDistinctComparison(
                    comparison,
                ) = &operator.evidence
                {
                    let origin = ProjectIRQueryBlockRowDomainOrigin {
                        occurrence: operator.clone(),
                        origin: G::ProjectDistinctGrainOrigin(comparison.semantic.origin.clone()),
                    };
                    origin.__post_init__()?;
                    origins.push(O::ProjectIRQueryBlockRowDomainOrigin(Arc::new(origin)));
                }
            }
        }
    }
    for pending in &scheduled {
        if let _PendingEntry::PendingSet(p) = pending {
            let Some(origin) = &p.semantic_entry.row_domain.set_origin else {
                return Err(value_error(
                    "Set IR requires its retained row-domain origin.",
                ));
            };
            let origin = ProjectIRQueryBlockRowDomainOrigin {
                occurrence: p.operator.clone(),
                origin: G::ProjectSetGrainOrigin(origin.clone()),
            };
            origin.__post_init__()?;
            origins.push(O::ProjectIRQueryBlockRowDomainOrigin(Arc::new(origin)));
        }
    }
    origins.sort_by_key(|item| match item {
        O::ProjectIRQueryBlockGrainOrigin(o) => o.operator().r#ref.position,
        O::ProjectIRQueryBlockRowDomainOrigin(o) => o.operator().r#ref.position,
    });
    let extension = ProjectIRQueryBlockGrainOriginExtension {
        base: completed.verification.root.base_relational.origins.clone(),
        origins,
    };
    extension.__post_init__()?;
    Ok(Arc::new(extension))
}

/// py: `_project/project_query_block_ir.py:3670`
pub fn _origin_for_context(
    origins: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOriginExtension,
    >,
    context: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
    >,
) -> Result<
    std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOrigin>,
    PyError,
> {
    use crate::py::ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671 as O;
    let matches: Vec<_> = origins
        .origins
        .iter()
        .filter_map(|item| match item {
            O::ProjectIRQueryBlockGrainOrigin(o) if Arc::ptr_eq(&o.context, context) => Some(o),
            _ => None,
        })
        .collect();
    let [origin] = matches.as_slice() else {
        return Err(value_error(
            "Aggregate context requires one exact new grain origin.",
        ));
    };
    Ok((*origin).clone())
}

type _Properties =
    Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>;
type _ValueClass =
    Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass>;
type _Images = indexmap::IndexMap<_ValueClass, Option<_ValueClass>>;

/// py: `_project/project_query_block_ir.py:3684`
pub fn _nested_field_positions(
    properties: &std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
) -> std::collections::BTreeSet<i64> {
    use pietto_project_core::_project::model::ProjectResolvedTypeKind;
    properties
        .fields
        .iter()
        .filter(|item| item.evidence.resolved_type.kind == ProjectResolvedTypeKind::NestedRelation)
        .map(|item| item.field_position)
        .collect()
}

/// py: `_project/project_query_block_ir.py:3696`
pub fn _class_for_position(
    properties: &std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    position: i64,
) -> Result<
    std::sync::Arc<
        pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass,
    >,
    PyError,
> {
    let matches: Vec<_> = properties
        .value_classes
        .iter()
        .filter(|value_class| {
            value_class
                .members
                .iter()
                .any(|m| m.field_position == position)
        })
        .collect();
    let [value_class] = matches.as_slice() else {
        return Err(value_error(
            "Field position requires one exact value class.",
        ));
    };
    Ok((*value_class).clone())
}

/// `(key.item, key.key_field)` of either group-key fact.
fn _group_key_fact_parts(
    key: &pietto_project_core::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact,
) -> (
    pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem>,
    Arc<pietto_project_core::_project::model::ProjectRowField>,
) {
    use pietto_project_core::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact as K;
    match key {
        K::ProjectGroupKeyFact(fact) => (fact.item, fact.key_field()),
        K::ProjectComputedGroupKeyFact(fact) => (fact.item, fact.key_field.clone()),
    }
}

/// `type(fact.target_occurrence) is ProjectComputedGroupKeyFact`.
fn _is_computed_key(
    fact: &pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyFact,
) -> bool {
    use pietto_project_core::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact as K;
    use pietto_project_core::py::ProjectAnyGroupKeyFactOrSelectItem as T;
    matches!(
        &fact.target_occurrence,
        T::ProjectAnyGroupKeyFact(K::ProjectComputedGroupKeyFact(_))
    )
}

/// py: `_project/project_query_block_ir.py:3710`
pub fn _group_input_classes(
    context: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
    >,
    incoming: &std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    join_prefix: Option<
        &std::sync::Arc<
            crate::_project::project_query_block_ir_algebra::ProjectIRComposedJoinPrefix,
        >,
    >,
) -> Result<
    Vec<
        std::sync::Arc<
            pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass,
        >,
    >,
    PyError,
>{
    use ProjectIRQueryBlockAggregateSemanticBasis as Basis;
    use pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleFactOccurrenceRole;
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as Rel;
    use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAnyGroupKey;
    let mut positions: Vec<i64> = Vec::new();
    match &context.semantic_basis {
        Basis::ProjectConcreteJoinedAggregation(basis) => {
            for key in &basis.group_keys {
                // A computed LET determinant names no input class: it asserts no
                // injectivity, so it never supports the reverse grain dependency.
                let ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key) = key else {
                    continue;
                };
                let joined_field = &key.field_semantics.joined_field;
                let query_output = match &incoming.output {
                    Rel::ProjectIRRelationalRowOutputExtension(e) => {
                        extension_as::<ProjectIRQueryBlockRowOutput>(e)
                    }
                    _ => None,
                };
                let matches: Vec<i64> = if let Some(output) = query_output {
                    output
                        .row_shape
                        .fields
                        .iter()
                        .filter(|field| {
                            matches!(&field.semantic_source,
                                ProjectIRQueryBlockSemanticFieldSource::ProjectJoinedRowFieldSemantics(s)
                                    if Arc::ptr_eq(s, &key.field_semantics))
                        })
                        .map(|field| field.field_position)
                        .collect()
                } else if let Some(prefix) = join_prefix {
                    let last = &prefix.final_join;
                    if !matches!(&incoming.output, Rel::ProjectIRJoinRowOutput(o) if Arc::ptr_eq(o, &last.output))
                    {
                        return Err(value_error(
                            "Grouped input must retain its exact JOIN image",
                        ));
                    }
                    let originals = &last.source.output.row_shape.fields;
                    let matches: Vec<usize> = originals
                        .iter()
                        .enumerate()
                        .filter(|(_, original)| Arc::ptr_eq(original, joined_field))
                        .map(|(i, _)| i)
                        .collect();
                    if let [i] = matches.as_slice() {
                        let original = &originals[*i];
                        let image = &last.output.row_shape.fields[*i];
                        let uses: Vec<_> = prefix
                            .joins
                            .iter()
                            .flat_map(|joined| joined.inputs.iter())
                            .filter(|value| Arc::ptr_eq(&value.source, &original.introduction_use))
                            .map(|value| &value.r#use)
                            .collect();
                        let expected_use =
                            uses.first().copied().unwrap_or(&original.introduction_use);
                        if uses.len() > 1
                            || !Arc::ptr_eq(&image.evidence, &original.evidence)
                            || !Arc::ptr_eq(&image.introduction_use, expected_use)
                        {
                            return Err(value_error(
                                "Group determinant lost its exact input-use image",
                            ));
                        }
                    }
                    matches.into_iter().map(|i| i as i64).collect()
                } else {
                    match &incoming.output {
                        Rel::ProjectIRJoinRowOutput(output) => output
                            .row_shape
                            .fields
                            .iter()
                            .enumerate()
                            .filter(|(_, member)| Arc::ptr_eq(member, joined_field))
                            .map(|(position, _)| position as i64)
                            .collect(),
                        _ => Vec::new(),
                    }
                };
                let [position] = matches.as_slice() else {
                    return Err(value_error(
                        "Joined group key requires one exact input field.",
                    ));
                };
                positions.push(*position);
            }
        }
        Basis::ProjectConcreteNoJoinReplay(_) => {
            for fact in &context.group_keys {
                let ProjectIRAggregateGroupKey::ProjectRelationClauseDependencyFact(fact) = fact
                else {
                    return Err(crate::py::type_error(
                        "Replay group key requires exact dependency evidence.",
                    ));
                };
                if _is_computed_key(fact) {
                    continue;
                }
                let matches: Vec<i64> = incoming
                    .fields
                    .iter()
                    .filter(|member| Arc::ptr_eq(&member.evidence, &fact.target_field))
                    .map(|member| member.field_position)
                    .collect();
                let [position] = matches.as_slice() else {
                    return Err(value_error(
                        "Replay group key requires one exact input field.",
                    ));
                };
                positions.push(*position);
            }
        }
        Basis::ProjectModuleRelationSemanticFacts(basis) => {
            let computed = _computed_key_fields(basis.aggregate_grouped_clause_readiness.as_ref());
            let targets = basis
                .clause_dependencies
                .iter()
                .filter(|fact| fact.role == ProjectModuleFactOccurrenceRole::GroupKey)
                .flat_map(|fact| fact.target_fields.iter())
                .filter(|target| !computed.iter().any(|field| Arc::ptr_eq(target, field)));
            for target in targets {
                let matches: Vec<i64> = incoming
                    .fields
                    .iter()
                    .filter(|member| Arc::ptr_eq(&member.evidence, target))
                    .map(|member| member.field_position)
                    .collect();
                let [position] = matches.as_slice() else {
                    return Err(value_error(
                        "Historical group key requires one exact input field.",
                    ));
                };
                positions.push(*position);
            }
        }
    }
    let mut selected: Vec<_ValueClass> = Vec::new();
    for value_class in &incoming.value_classes {
        if value_class
            .members
            .iter()
            .any(|m| positions.contains(&m.field_position))
            && !selected.contains(value_class)
        {
            selected.push(value_class.clone());
        }
    }
    Ok(selected)
}

/// py: `_project/project_query_block_ir.py:3811`
pub fn _computed_key_fields(
    readiness: Option<&std::sync::Arc<pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness>>,
) -> Vec<std::sync::Arc<pietto_project_core::_project::model::ProjectRowField>> {
    use pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind;
    let Some(readiness) = readiness else {
        return Vec::new();
    };
    readiness
        .dependency_facts
        .iter()
        .filter(|fact| {
            fact.kind == ProjectRelationClauseDependencyKind::GroupKeyInput
                && _is_computed_key(fact)
        })
        .map(|fact| fact.target_field.clone())
        .collect()
}

/// py: `_project/project_query_block_ir.py:3826`
pub fn _group_output_positions(
    output: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput,
    context: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
    >,
) -> Result<Vec<Vec<i64>>, PyError> {
    // The output positions that select each GROUP BY key, in GROUP BY order; a proper
    // projection need not expose a key.
    use ProjectIRQueryBlockAggregateSemanticBasis as Basis;
    use pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind;
    use pietto_project_core::_project::model::ProjectRowResultRole;
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as Rel;
    use pietto_project_core::py::ProjectAnyGroupKeyFactOrSelectItem as T;
    let basis = &context.semantic_basis;
    let (expected_keys, _) = _aggregate_basis_values(basis, context.mode)?;
    let same_keys = context.group_keys.len() == expected_keys.len()
        && context
            .group_keys
            .iter()
            .zip(&expected_keys)
            .all(|(a, b)| a.is(b));
    if !same_keys || expected_keys.is_empty() {
        return Err(value_error(
            "GROUPED output requires the complete exact determinant.",
        ));
    }
    let mut selected_keys: std::collections::HashMap<
        pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>,
        usize,
    > = std::collections::HashMap::new();
    let readiness = match basis {
        Basis::ProjectConcreteJoinedAggregation(_) => None,
        Basis::ProjectConcreteNoJoinReplay(b) => Some(b.aggregate_readiness.clone()),
        Basis::ProjectModuleRelationSemanticFacts(b) => {
            Some(b.aggregate_grouped_clause_readiness.clone())
        }
    };
    if let Some(readiness) = &readiness {
        let Some(readiness) = readiness else {
            return Err(value_error(
                "GROUPED projection requires retained clause authority.",
            ));
        };
        let dependencies: Vec<_> = readiness
            .dependency_facts
            .iter()
            .filter(|fact| fact.kind == ProjectRelationClauseDependencyKind::GroupKeyInput)
            .collect();
        if dependencies.len() != expected_keys.len() {
            return Err(value_error(
                "GROUPED projection requires every determinant component.",
            ));
        }
        for (index, dependency) in dependencies.iter().enumerate() {
            let T::ProjectAnyGroupKeyFact(key) = &dependency.target_occurrence else {
                return Err(value_error(
                    "GROUPED projection requires exact group-key facts.",
                ));
            };
            let (key_item, key_field) = _group_key_fact_parts(key);
            for (item, projected_key) in &readiness.finalization.group_projections {
                let (projected_item, projected_field) = _group_key_fact_parts(projected_key);
                if projected_item != key_item || !Arc::ptr_eq(&projected_field, &key_field) {
                    continue;
                }
                if selected_keys.contains_key(item) {
                    return Err(value_error(
                        "One projection cannot stand for two group keys.",
                    ));
                }
                selected_keys.insert(*item, index);
            }
        }
    }
    let readiness = readiness.flatten();
    let query_output = match output {
        Rel::ProjectIRRelationalRowOutputExtension(e) => {
            extension_as::<ProjectIRQueryBlockRowOutput>(e)
        }
        _ => None,
    };
    let mut positions: Vec<Vec<i64>> = vec![Vec::new(); expected_keys.len()];
    for (position, (evidence, _)) in output.row_fields().into_iter().enumerate() {
        if evidence.result_role != ProjectRowResultRole::GroupKey {
            continue;
        }
        let query_field = query_output
            .as_ref()
            .map(|o| o.row_shape.fields[position].clone());
        let matches: Vec<usize> = match basis {
            Basis::ProjectConcreteJoinedAggregation(basis) => {
                let Some(row_field) = query_field else {
                    return Err(value_error(
                        "Joined grouped output requires its stage field.",
                    ));
                };
                let source = match &row_field.semantic_source {
                    ProjectIRQueryBlockSemanticFieldSource::ProjectJoinedStageOutputOccurrence(
                        s,
                    ) if basis
                        .stage_outputs
                        .iter()
                        .any(|value| Arc::ptr_eq(value, s)) =>
                    {
                        s.clone()
                    }
                    _ => {
                        return Err(value_error(
                            "Joined grouped output lost its selected occurrence.",
                        ));
                    }
                };
                let group_key = source
                    .group_key
                    .clone()
                    .map(ProjectIRAggregateGroupKey::ProjectJoinedAnyGroupKey);
                expected_keys
                    .iter()
                    .enumerate()
                    .filter(|(_, key)| group_key.as_ref().is_some_and(|g| g.is(key)))
                    .map(|(i, _)| i)
                    .collect()
            }
            Basis::ProjectConcreteNoJoinReplay(_)
            | Basis::ProjectModuleRelationSemanticFacts(_) => {
                let item = if let Basis::ProjectModuleRelationSemanticFacts(basis) = basis {
                    let selected: Vec<_> = basis
                        .select_facts
                        .iter()
                        .filter(|fact| {
                            fact.field
                                .as_ref()
                                .is_some_and(|f| Arc::ptr_eq(f, &evidence))
                        })
                        .collect();
                    let [fact] = selected.as_slice() else {
                        return Err(value_error("Grouped field requires its exact selection."));
                    };
                    fact.item
                } else {
                    let source = match query_field.as_ref().map(|f| &f.semantic_source) {
                        Some(
                            ProjectIRQueryBlockSemanticFieldSource::ProjectNoJoinGroupedOutput(s),
                        ) => s,
                        _ => {
                            return Err(value_error(
                                "Replay grouped output requires its exact source.",
                            ));
                        }
                    };
                    if !readiness
                        .as_ref()
                        .is_some_and(|r| Arc::ptr_eq(r, &source.readiness))
                    {
                        return Err(value_error("Replay grouped output has foreign readiness."));
                    }
                    source.select_fact.item
                };
                selected_keys.get(&item).copied().into_iter().collect()
            }
        };
        let [component] = matches.as_slice() else {
            return Err(value_error(
                "Grouped output must image one exact determinant component.",
            ));
        };
        positions[*component].push(position as i64);
    }
    Ok(positions)
}

/// py: `_project/project_query_block_ir.py:3952`
///
/// The input value class each GROUP BY key of a no-JOIN grouped body is a
/// one-to-one image of, its WHERE and HAVING links (`group_key_links`) and the
/// class it compares itself; None for every key of a JOIN query, which has no
/// links.
pub fn _group_key_inputs(
    ast: &pietto_ast::ast_nodes::Ast,
    context: &ProjectIRQueryBlockAggregateEvaluationContext,
    incoming: &_Properties,
) -> Result<_GroupKeyInputs, PyError> {
    use ProjectIRQueryBlockAggregateSemanticBasis as Basis;
    use pietto_project_core::_project::aggregate_grouped_clause_facts::{
        ProjectRelationClauseDependencyKind, group_key_links,
    };
    let (readiness, scope) = match &context.semantic_basis {
        Basis::ProjectConcreteJoinedAggregation(basis) => {
            return Ok((vec![None; basis.group_keys.len()], None, None));
        }
        Basis::ProjectConcreteNoJoinReplay(b) => {
            (b.aggregate_readiness.clone(), Some(b.let_scope.clone()))
        }
        Basis::ProjectModuleRelationSemanticFacts(b) => (
            b.aggregate_grouped_clause_readiness.clone(),
            b.let_scope_facts.clone(),
        ),
    };
    let Some(readiness) = readiness else {
        return Err(value_error(
            "GROUPED projection requires retained clause authority.",
        ));
    };
    let (sources, equal, constant) = group_key_links(ast, &readiness, scope.as_deref());
    let input_class = |evidence: &Arc<pietto_project_core::_project::model::ProjectRowField>| {
        incoming
            .value_classes
            .iter()
            .find(|value| {
                value
                    .members
                    .iter()
                    .any(|member| Arc::ptr_eq(&member.evidence, evidence))
            })
            .cloned()
    };
    Ok((
        sources
            .iter()
            .map(|source| source.as_ref().and_then(input_class))
            .collect(),
        Some((equal, constant)),
        Some(
            readiness
                .dependency_facts
                .iter()
                .filter(|fact| fact.kind == ProjectRelationClauseDependencyKind::GroupKeyInput)
                .map(|fact| input_class(&fact.target_field))
                .collect(),
        ),
    ))
}

/// `_group_key_inputs`' result: each key's input image class, the keys' links and
/// the class each key compares.
pub type _GroupKeyInputs = (
    Vec<Option<_ValueClass>>,
    Option<(Vec<usize>, Vec<bool>)>,
    Option<Vec<Option<_ValueClass>>>,
);

/// py: `_project/project_query_block_ir.py:3917`
pub fn _grouped_relational_properties(
    ast: &pietto_ast::ast_nodes::Ast,
    incoming: &_Properties,
    output: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput,
    context: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
    >,
    origins: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOriginExtension,
    >,
    join_prefix: Option<
        &std::sync::Arc<
            crate::_project::project_query_block_ir_algebra::ProjectIRComposedJoinPrefix,
        >,
    >,
) -> Result<_Properties, PyError> {
    let origin = _origin_for_context(origins, context)?;
    let grouped = context.mode == ProjectJoinedAggregationMode::Grouped;
    if grouped && origin.factor.is_none() {
        return Err(value_error("GROUPED output requires one exact factor."));
    }
    let (key_inputs, links, compared) = if grouped {
        _group_key_inputs(ast, context, incoming)?
    } else {
        (Vec::new(), None, None)
    };
    let (input_group_classes, key_positions) = if grouped {
        (
            _group_input_classes(context, incoming, join_prefix)?,
            _group_output_positions(output, context)?,
        )
    } else {
        (Vec::new(), Vec::new())
    };
    resolved_grouped_relational_properties(
        incoming,
        output,
        context.mode,
        origin.factor.clone().map(
            pietto_project_core::_project::project_grain::ProjectGrainFactorIdentity::ProjectGroupedGrainFactorIdentity,
        ),
        &input_group_classes,
        &key_positions,
        &key_inputs,
        pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport::GroupedContext(
            context.clone(),
        ),
        pietto_project_core::py::Witness::of(&origin),
        origins.clone(),
        links,
        compared,
    )
}

/// py: `_project/project_query_block_ir.py:3986`. `witness` is the key's first support (the
/// grouped context, or the compiled aggregate record), `origin` its second.
/// `key_positions[i]` holds the output positions that select the i-th GROUP BY key and
/// `key_inputs[i]` the input class that key compares (None for none), as
/// `grouped_key_classes` reads them.
pub fn resolved_grouped_relational_properties(
    incoming: &_Properties,
    output: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput,
    mode: ProjectJoinedAggregationMode,
    factor: Option<pietto_project_core::_project::project_grain::ProjectGrainFactorIdentity>,
    input_group_classes: &[_ValueClass],
    key_positions: &[Vec<i64>],
    key_inputs: &[Option<_ValueClass>],
    witness: pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport,
    origin: pietto_project_core::py::Witness,
    origins: Arc<dyn pietto_project_core::_project::project_grain::ProjectGrainOriginAuthority>,
    key_links: Option<(Vec<usize>, Vec<bool>)>,
    key_compared: Option<Vec<Option<_ValueClass>>>,
) -> Result<_Properties, PyError> {
    use pietto_project_core::_project::project_grain::{
        ProjectGrainBasisState, ProjectGrainDependencyFact, ProjectGrainDomainFactor,
        ProjectGrainFactorIdentity,
    };
    use pietto_project_core::_project::project_ir_relational_properties::{
        _compile_output_fd_index, _field_occurrences, _key_fds, _singleton_classes,
        ProjectIROutputRelationalProperties, ProjectIRProvidedIntrinsicGrain, ProjectIRSupport,
        grouped_key_classes,
    };
    use pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength;
    let fields = _field_occurrences(output);
    let mut classes = _singleton_classes(output, &fields);
    let grain_witness = pietto_project_core::py::Witness::Tuple(vec![
        pietto_project_core::py::Witness::of(&incoming.grain),
        witness.witness(),
        origin.clone(),
    ]);
    let mut dependencies = incoming.grain.dependencies.clone();
    let dependency = |determinants: Vec<ProjectGrainFactorIdentity>,
                      dependents: Vec<ProjectGrainFactorIdentity>| {
        let fact = ProjectGrainDependencyFact {
            determinants,
            dependents,
        };
        fact.__post_init__();
        Arc::new(fact)
    };
    let (state, factors, active, keys) = if mode == ProjectJoinedAggregationMode::Grouped {
        let Some(factor) = factor else {
            return Err(value_error("GROUPED output requires one exact factor."));
        };
        let active = vec![factor];
        let mut factors = incoming.grain.factors.clone();
        factors.push(Arc::new(ProjectGrainDomainFactor {
            identity: active[0].clone(),
        }));
        if !incoming.grain.active.is_empty() {
            dependencies.push(dependency(incoming.grain.active.clone(), active.clone()));
            if incoming.keys.iter().any(|key| {
                key.strength == ProjectRowUniquenessStrength::Strict
                    && key
                        .determinants
                        .iter()
                        .all(|d| input_group_classes.contains(d))
            }) {
                dependencies.push(dependency(active.clone(), incoming.grain.active.clone()));
            }
        }
        // A nested GROUP BY key (D73.05) is in no value class (D-S04-3), so no
        // candidate key names its groups.
        let members: Vec<Vec<_>> = key_positions
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|position| fields[*position as usize].clone())
                    .collect()
            })
            .collect();
        let (grouped, keys) = grouped_key_classes(
            output,
            &fields,
            Some(&members),
            key_inputs,
            incoming,
            &[witness, ProjectIRSupport::Opaque(origin)],
            key_links
                .as_ref()
                .map(|(equal, constant)| (&equal[..], &constant[..])),
            key_compared.as_deref(),
        );
        classes = grouped;
        (ProjectGrainBasisState::Factorized, factors, active, keys)
    } else {
        (
            ProjectGrainBasisState::Global,
            incoming.grain.factors.clone(),
            Vec::new(),
            Vec::new(),
        )
    };
    let fds = _key_fds(output, &classes, &keys, Vec::new());
    let grain = ProjectIRProvidedIntrinsicGrain {
        output: output.clone(),
        state,
        factors,
        active,
        dependencies,
        origin_set: origins,
        witness: grain_witness,
    };
    grain.__post_init__();
    let value = ProjectIROutputRelationalProperties {
        fd_index: _compile_output_fd_index(output, &classes, &fds),
        output: output.clone(),
        fields,
        value_classes: classes,
        keys,
        fds,
        grain: Arc::new(grain),
    };
    value.__post_init__();
    Ok(Arc::new(value))
}

/// py: `_project/project_query_block_ir.py:4034` and its kernel
/// `resolved_imaged_relational_properties` (py 4055)
pub fn _imaged_relational_properties(
    incoming: &_Properties,
    output: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput,
    fields: Vec<Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>>,
    classes: Vec<_ValueClass>,
    images: &_Images,
    operator: pietto_project_core::py::Witness,
    origins: Arc<dyn pietto_project_core::_project::project_grain::ProjectGrainOriginAuthority>,
) -> _Properties {
    use pietto_project_core::_project::project_ir_relational_properties::{
        _compile_output_fd_index, _image_keys_and_fds, ProjectIROutputRelationalProperties,
        ProjectIRProvidedIntrinsicGrain,
    };
    let (keys, fds) = _image_keys_and_fds(
        incoming,
        output,
        &classes,
        images,
        Some(operator.clone()),
        false,
    );
    let grain = ProjectIRProvidedIntrinsicGrain {
        output: output.clone(),
        state: incoming.grain.state,
        factors: incoming.grain.factors.clone(),
        active: incoming.grain.active.clone(),
        dependencies: incoming.grain.dependencies.clone(),
        origin_set: origins,
        witness: pietto_project_core::py::Witness::Tuple(vec![
            pietto_project_core::py::Witness::of(&incoming.grain),
            operator,
        ]),
    };
    grain.__post_init__();
    let value = ProjectIROutputRelationalProperties {
        fd_index: _compile_output_fd_index(output, &classes, &fds),
        output: output.clone(),
        fields,
        value_classes: classes,
        keys,
        fds,
        grain: Arc::new(grain),
    };
    value.__post_init__();
    Arc::new(value)
}

/// py: `_project/project_query_block_ir.py:4093`
pub fn _query_projection_images(
    incoming: &_Properties,
    output: &std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowOutput>,
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
    >,
    fields: &[std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputFieldOccurrence>],
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<(Vec<_ValueClass>, _Images), PyError> {
    use pietto_project_core::_project::project_ir_relational_properties::{
        _projection_classes_from_sources, ProjectIRRelationalRowOutput as Rel,
    };
    let input_fields = match &incoming.output {
        Rel::ProjectIRRelationalRowOutputExtension(e) => {
            match extension_as::<ProjectIRQueryBlockRowOutput>(e) {
                Some(input) => input.row_shape.fields.clone(),
                None => {
                    return Err(crate::py::type_error(
                        "Completed projection requires an exact active input row.",
                    ));
                }
            }
        }
        Rel::ProjectIRJoinRowOutput(input) => _preserved_query_fields(
            &ProjectIRQueryBlockInputRowOutput::ProjectIRJoinRowOutput(input.clone()),
            &_joined_input_sources(entry),
        )?,
        Rel::ProjectIRRelationRowOutput(_) => {
            return Err(crate::py::type_error(
                "Completed projection requires an exact active input row.",
            ));
        }
    };
    let nested = _nested_field_positions(incoming);
    let mut source_classes = Vec::new();
    for completed in &entry.fields {
        let position = _direct_source_position(entry, completed, &input_fields, ast);
        // A nested field is in no value class (D-S04-3): a nested GROUP BY
        // key's visible output images none (D73.05).
        source_classes.push(match position {
            Some(position) if !nested.contains(&position) => {
                Some(_class_for_position(incoming, position)?)
            }
            _ => None,
        });
    }
    Ok(_projection_classes_from_sources(
        incoming,
        &Rel::ProjectIRRelationalRowOutputExtension(output.clone()),
        fields,
        &source_classes,
    ))
}

/// py: `_project/project_query_block_ir.py:4135`
pub fn _context_for_operator(
    contexts: &[std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
    >],
    operator: &crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateOperator,
) -> Result<
    std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateEvaluationContext,
    >,
    PyError,
> {
    let matches: Vec<_> = contexts
        .iter()
        .filter(|item| item.operator == *operator)
        .collect();
    let [context] = matches.as_slice() else {
        return Err(value_error(
            "GROUP_AGGREGATE requires one exact query-block context.",
        ));
    };
    Ok((*context).clone())
}

/// py: `_project/project_query_block_ir.py:4145`
pub fn _query_relational_properties(
    pending: &std::sync::Arc<crate::_project::project_query_block_ir::_PendingCompleted>,
    source: &_Properties,
    origins: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOriginExtension,
    >,
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<
    (
        Vec<
            std::sync::Arc<
                crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
            >,
        >,
        std::sync::Arc<
            crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
        >,
    ),
    PyError,
> {
    use ProjectIRLogicalOperatorKind as L;
    use ProjectIRQueryBlockOperatorKind as K;
    use pietto_project_core::_project::project_ir_relational_properties::{
        _field_occurrences, _preserving_classes, ProjectIRRelationalRowOutput as Rel,
        distinct_output_grain,
    };
    use pietto_project_core::py::ProjectDistinctGrainOriginOrCompiledGrainChange as DistinctOrigin;
    let mut current = source.clone();
    let mut relation_ordering = None;
    let mut cardinality = None;
    let mut results = Vec::new();
    let mut active_properties: Option<Arc<ProjectIRQueryBlockResultProperties>> = None;
    for (operator, output) in crate::py::zip_strict(&pending.operators, &pending.row_outputs)? {
        let row_output = Rel::ProjectIRRelationalRowOutputExtension(output.clone());
        let mut relational = if operator.kind == K::ProjectIRLogicalOperatorKind(L::GroupAggregate)
        {
            let context = _context_for_operator(
                &pending.aggregate_contexts,
                &ProjectIRQueryBlockAggregateOperator::ProjectIRQueryBlockOperatorOccurrence(
                    operator.clone(),
                ),
            )?;
            _grouped_relational_properties(
                ast,
                &current,
                &row_output,
                &context,
                origins,
                pending.join_prefix.as_ref(),
            )?
        } else {
            let fields = _field_occurrences(&row_output);
            let (classes, images) = if operator.kind
                == K::ProjectIRLogicalOperatorKind(L::FinalProjection)
            {
                _query_projection_images(&current, output, &pending.semantic_entry, &fields, ast)?
            } else {
                _preserving_classes(&current, &row_output, &fields)
            };
            let relational = _imaged_relational_properties(
                &current,
                &row_output,
                fields,
                classes,
                &images,
                pietto_project_core::py::Witness::of(operator),
                origins.clone(),
            );
            match &operator.evidence {
                ProjectIRQueryBlockOperatorEvidence::ProjectConcreteNoJoinReplay(root)
                    if operator.kind == K::ProjectIRLogicalOperatorKind(L::RowFilter) =>
                {
                    pietto_project_core::_project::project_ir_relational_properties::with_where_fixed(
                        ast,
                        &relational,
                        &root.owner,
                        Some(&root.let_scope),
                        pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport::Opaque(
                            pietto_project_core::py::Witness::of(operator),
                        ),
                    )
                }
                _ => relational,
            }
        };
        if operator.kind
            == K::ProjectIRQueryBlockOperatorExtensionKind(
                ProjectIRQueryBlockOperatorExtensionKind::Distinct,
            )
        {
            let ProjectIRQueryBlockOperatorEvidence::ProjectIRDistinctComparison(comparison) =
                &operator.evidence
            else {
                return Err(value_error(
                    "DISTINCT properties require exact comparison evidence.",
                ));
            };
            let grain = distinct_output_grain(
                &row_output,
                &DistinctOrigin::ProjectDistinctGrainOrigin(comparison.semantic.origin.clone()),
                pietto_project_core::py::Witness::of(comparison),
            );
            relational = pietto_project_core::_project::project_ir_relational_properties::with_distinct_row_key(
                &_with_origin_set(&relational, &grain, origins.clone()),
                pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport::Opaque(
                    pietto_project_core::py::Witness::of(comparison),
                ),
            );
        }
        if operator.kind == K::ProjectIRLogicalOperatorKind(L::RelationOrdering) {
            let Some(ordering) = &pending.semantic_entry.ordering else {
                return Err(value_error(
                    "ORDER operator requires exact Slice-12 ordering.",
                ));
            };
            relation_ordering = Some(
                ProjectIRQueryBlockRelationOrdering::ProjectRelationOrdering(ordering.clone()),
            );
        }
        if operator.kind == K::ProjectIRLogicalOperatorKind(L::Limit) {
            let Some(limit) = &pending.semantic_entry.limit else {
                return Err(value_error(
                    "LIMIT operator requires exact Slice-12 authority.",
                ));
            };
            if pietto_project_core::_project::project_ir_relational_properties::limit_at_most_one(
                ast,
                &limit.owner,
            ) {
                relational = pietto_project_core::_project::project_ir_relational_properties::with_at_most_one_row(
                    &relational,
                    pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport::Opaque(pietto_project_core::py::Witness::of(limit)),
                );
            }
            cardinality = Some(ProjectIRQueryBlockCardinality::ProjectRelationLimit(
                limit.clone(),
            ));
        }
        let effects: Vec<_> = pending
            .effects
            .iter()
            .filter(|item| item.output.py_id() == output.py_id())
            .collect();
        let [effect] = effects.as_slice() else {
            return Err(value_error(
                "Query-block row requires one unknown effect object.",
            ));
        };
        let result = ProjectIRQueryBlockResultProperties {
            relational: relational.clone(),
            multiplicity: ProjectJoinedRowMultiplicity::Bag,
            ordering: relation_ordering.clone(),
            cardinality: cardinality.clone(),
            effect: ProjectIRQueryBlockOutputEffect::ProjectIRQueryBlockEffectEvidence(
                (*effect).clone(),
            ),
        };
        result.__post_init__()?;
        let result = Arc::new(result);
        results.push(result.clone());
        if Arc::ptr_eq(output, &pending.active_output) {
            if active_properties.is_some() {
                return Err(value_error(
                    "Completed output cannot retain two property roots.",
                ));
            }
            active_properties = Some(result);
        }
        current = relational;
    }
    let Some(active_properties) = active_properties else {
        return Err(value_error(
            "Completed output requires one active property root.",
        ));
    };
    Ok((results, active_properties))
}

/// py: `_project/project_query_block_ir.py:4235` (the property class is the `select` filter:
/// it keeps one provided-property variant with its `output`)
pub fn _historical_provided<T>(
    fragment: &std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRConcreteSingleRelationFragment>,
    output: &std::sync::Arc<
        pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput,
    >,
    select: impl Fn(
        &pietto_project_core::_project::project_ir_properties::ProjectIRProvidedProperty,
    ) -> Option<(usize, T)>,
) -> Result<Option<T>, PyError> {
    let mut matches: Vec<T> = fragment
        .property_stage
        .provided
        .iter()
        .filter_map(select)
        .filter(|(item_output, _)| *item_output == output.py_id())
        .map(|(_, item)| item)
        .collect();
    if matches.len() > 1 {
        return Err(value_error(
            "Historical output cannot select a property winner.",
        ));
    }
    Ok(matches.pop())
}

/// py: `_project/project_query_block_ir.py:4253`
pub fn _historical_effect(
    fragment: &std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRConcreteSingleRelationFragment>,
    output: &std::sync::Arc<
        pietto_project_core::_project::project_ir_properties::ProjectIRRelationRowOutput,
    >,
) -> Result<
    std::sync::Arc<pietto_project_core::_project::project_ir_properties::ProjectIREffectEvidence>,
    PyError,
> {
    let matches: Vec<_> = fragment
        .property_stage
        .effects
        .iter()
        .filter(|item| item.output.py_id() == output.py_id())
        .collect();
    let [effect] = matches.as_slice() else {
        return Err(value_error(
            "Historical output requires one exact effect object.",
        ));
    };
    Ok((*effect).clone())
}

/// py: `_project/project_query_block_ir.py:4265`
pub fn _historical_result_properties(
    fragment: &std::sync::Arc<pietto_project_core::_project::project_ir_construction::ProjectIRConcreteSingleRelationFragment>,
    relational: &std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
) -> Result<
    std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties>,
    PyError,
> {
    use pietto_project_core::_project::project_ir_properties::ProjectIRProvidedProperty as P;
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as R;
    let R::ProjectIRRelationRowOutput(output) = &relational.output else {
        return Err(crate::py::type_error(
            "Historical properties require one relation-row output.",
        ));
    };
    let result = ProjectIRQueryBlockResultProperties {
        relational: relational.clone(),
        multiplicity: ProjectJoinedRowMultiplicity::Bag,
        ordering: _historical_provided(fragment, output, |item| match item {
            P::ProjectIRProvidedRelationOrdering(p) => Some((
                p.output.py_id(),
                ProjectIRQueryBlockRelationOrdering::ProjectIRProvidedRelationOrdering(p.clone()),
            )),
            _ => None,
        })?,
        cardinality: _historical_provided(fragment, output, |item| match item {
            P::ProjectIRProvidedCardinalityUpperBound(p) => Some((
                p.output.py_id(),
                ProjectIRQueryBlockCardinality::ProjectIRProvidedCardinalityUpperBound(p.clone()),
            )),
            _ => None,
        })?,
        effect: ProjectIRQueryBlockOutputEffect::ProjectIREffectEvidence(_historical_effect(
            fragment, output,
        )?),
    };
    result.__post_init__()?;
    Ok(Arc::new(result))
}

/// py: `_project/project_query_block_ir.py:4290`
pub fn _rebound_relational_properties(
    pending: &std::sync::Arc<crate::_project::project_query_block_ir::_PendingRebound>,
    source: &_Properties,
    origins: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOriginExtension,
    >,
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<
    (
        Vec<
            std::sync::Arc<
                crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
            >,
        >,
        std::sync::Arc<
            crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties,
        >,
    ),
    PyError,
> {
    use ProjectIRLogicalOperatorKind as L;
    use pietto_project_core::_project::project_ir_relational_properties::{
        _field_occurrences, _preserving_classes, _projection_images,
        ProjectIRRelationalRowOutput as Rel,
    };
    let mut current = source.clone();
    let mut values = Vec::new();
    let mut active_properties: Option<Arc<ProjectIRQueryBlockResultProperties>> = None;
    let row_outputs = _fragment_row_outputs(&pending.fragment)?;
    for (operator, output) in
        crate::py::zip_strict(&pending.fragment.logical_stage.operators, &row_outputs)?
    {
        let row_output = Rel::ProjectIRRelationRowOutput(output.clone());
        let relational = if operator.kind == L::GroupAggregate {
            let context = _context_for_operator(
                &pending.aggregate_contexts,
                &ProjectIRQueryBlockAggregateOperator::ProjectIRLogicalOperatorOccurrence(
                    operator.clone(),
                ),
            )?;
            _grouped_relational_properties(ast, &current, &row_output, &context, origins, None)?
        } else {
            let fields = _field_occurrences(&row_output);
            let (classes, images) = if operator.kind == L::FinalProjection {
                _projection_images(ast, &current, operator, &row_output, &fields)
            } else {
                _preserving_classes(&current, &row_output, &fields)
            };
            let relational = _imaged_relational_properties(
                &current,
                &row_output,
                fields,
                classes,
                &images,
                pietto_project_core::py::Witness::of(operator),
                origins.clone(),
            );
            let relational = if operator.kind == L::Limit && pietto_project_core::_project::project_ir_relational_properties::limit_at_most_one(ast, &operator.evidence.owner) {
                pietto_project_core::_project::project_ir_relational_properties::with_at_most_one_row(
                    &relational,
                    pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport::Opaque(pietto_project_core::py::Witness::of(operator)),
                )
            } else {
                relational
            };
            if operator.kind == L::RowFilter {
                pietto_project_core::_project::project_ir_relational_properties::with_where_fixed(
                    ast,
                    &relational,
                    &operator.evidence.owner,
                    operator.evidence.let_scope_facts.as_deref(),
                    pietto_project_core::_project::project_ir_relational_properties::ProjectIRSupport::Opaque(pietto_project_core::py::Witness::of(operator)),
                )
            } else {
                relational
            }
        };
        let result = _historical_result_properties(&pending.fragment, &relational)?;
        values.push(result.clone());
        if Arc::ptr_eq(output, &pending.active_output) {
            if active_properties.is_some() {
                return Err(value_error(
                    "Rebound output cannot retain two property roots.",
                ));
            }
            active_properties = Some(result);
        }
        current = relational;
    }
    let Some(active_properties) = active_properties else {
        return Err(value_error(
            "Rebound output requires one active property root.",
        ));
    };
    Ok((values, active_properties))
}

/// py: `_project/project_query_block_ir.py:4349`
pub fn _find_built_entry(
    built_by_owner: &indexmap::IndexMap<
        usize,
        crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
    >,
    owner: &std::sync::Arc<
        pietto_project_core::_project::module_catalog::ProjectDeclarationOccurrence,
    >,
) -> Result<crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry, PyError> {
    built_by_owner
        .get(&owner.py_id())
        .cloned()
        .ok_or_else(|| value_error("Active IR dependency must be built dependency-first."))
}

/// py: `_project/project_query_block_ir.py:4361`
pub fn _active_properties(
    entry: &crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
) -> Result<
    std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockResultProperties>,
    PyError,
> {
    use ProjectIRQueryBlockEntry as E;
    Ok(match entry {
        E::ProjectIRReusedEffectiveOutput(e) => e.active_properties.clone(),
        E::ProjectIRReboundExistingOutput(e) => e.active_properties.clone(),
        E::ProjectIRCompletedQueryBlockOutput(e) => e.active_properties.clone(),
        E::ProjectIRCompletedSetOperationOutput(e) => e.active_properties.clone(),
        E::ProjectIRCompletedValuesOutput(e) => e.active_properties.clone(),
        E::ProjectIRQueryBlockTerminal(_) => {
            return Err(value_error(
                "Active IR dependency requires a concrete output.",
            ));
        }
    })
}

/// `replace(relational, grain=replace(relational.grain, origin_set=origins))`.
fn _with_origin_set(
    relational: &Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    grain: &Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain>,
    origins: Arc<dyn pietto_project_core::_project::project_grain::ProjectGrainOriginAuthority>,
) -> Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>{
    use pietto_project_core::_project::project_ir_relational_properties::{
        ProjectIROutputRelationalProperties, ProjectIRProvidedIntrinsicGrain,
    };
    let grain = ProjectIRProvidedIntrinsicGrain {
        output: grain.output.clone(),
        state: grain.state,
        factors: grain.factors.clone(),
        active: grain.active.clone(),
        dependencies: grain.dependencies.clone(),
        origin_set: origins,
        witness: grain.witness.clone(),
    };
    grain.__post_init__();
    let value = ProjectIROutputRelationalProperties {
        output: relational.output.clone(),
        fields: relational.fields.clone(),
        value_classes: relational.value_classes.clone(),
        keys: relational.keys.clone(),
        fds: relational.fds.clone(),
        fd_index: relational.fd_index.clone(),
        grain: Arc::new(grain),
    };
    value.__post_init__();
    Arc::new(value)
}

/// The VALUES branch of `_build_final_entries` (py lines 4479-4504): singleton classes, no
/// keys or FDs, an UNKNOWN provided grain witnessed by the VALUES origin.
fn _values_relational_properties(
    pending: &Arc<_PendingValues>,
    origins: &Arc<ProjectIRQueryBlockGrainOriginExtension>,
) -> Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>{
    use pietto_project_core::_project::project_grain::ProjectGrainBasisState;
    use pietto_project_core::_project::project_ir_relational_properties::{
        _compile_output_fd_index, _field_occurrences, ProjectIROutputRelationalProperties,
        ProjectIROutputValueClass, ProjectIRProvidedIntrinsicGrain, ProjectIRRelationalRowOutput,
    };
    let output = ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(
        pending.active_output.clone(),
    );
    let fields = _field_occurrences(&output);
    let classes: Vec<_> = fields
        .iter()
        .map(|item| ProjectIROutputValueClass::new(&output, vec![item.clone()]))
        .collect();
    let grain = ProjectIRProvidedIntrinsicGrain {
        output: output.clone(),
        state: ProjectGrainBasisState::Unknown,
        factors: Vec::new(),
        active: Vec::new(),
        dependencies: Vec::new(),
        origin_set: origins.clone(),
        witness: pietto_project_core::py::Witness::of(&pending.semantic_entry.origin),
    };
    grain.__post_init__();
    let value = ProjectIROutputRelationalProperties {
        fd_index: _compile_output_fd_index(&output, &classes, &[]),
        output,
        fields,
        value_classes: classes,
        keys: Vec::new(),
        fds: Vec::new(),
        grain: Arc::new(grain),
    };
    value.__post_init__();
    Arc::new(value)
}

/// The built terminal of an upstream owner (Python passes the built entry as the blocker; the
/// terminal's own check then rejects any other entry).
fn _built_terminal(
    entry: ProjectIRQueryBlockEntry,
) -> Result<Arc<ProjectIRQueryBlockTerminal>, PyError> {
    match entry {
        ProjectIRQueryBlockEntry::ProjectIRQueryBlockTerminal(terminal) => Ok(terminal),
        _ => Err(value_error(
            "IR terminal reason must retain exact causal evidence.",
        )),
    }
}

/// py: `_project/project_query_block_ir.py:4382`
pub fn _build_final_entries(
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    pending_by_owner: &indexmap::IndexMap<
        usize,
        crate::_project::project_query_block_ir::_PendingEntry,
    >,
    origins: &std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOriginExtension,
    >,
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<
    (
        Vec<crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry>,
        indexmap::IndexMap<
            usize,
            crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
        >,
    ),
    PyError,
> {
    use crate::_project::project_query_block_ir_algebra::{
        _historical_refs, image_project_ir_join_properties, input_factor_images,
    };
    use crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationCoordinate as IrRef;
    use crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrence as U;
    use ProjectIRQueryBlockEntry as E;
    use ProjectIRQueryBlockTerminalBlocker as B;
    use ProjectIRQueryBlockTerminalReason as R;
    use pietto_project_core::_project::project_grain::{
        ProjectGrainFactorIdentity, ProjectGrainOriginAuthority,
    };
    use pietto_project_core::_project::project_ir_relational_properties::{
        ProjectIRRelationalRowOutput as Rel, transfer_set_properties,
    };
    use std::collections::HashMap;
    let bag = ProjectJoinedRowMultiplicity::Bag;
    let unknown_effect = |output: ProjectIRQueryBlockEffectOutput| {
        ProjectIRQueryBlockOutputEffect::ProjectIRQueryBlockEffectEvidence(Arc::new(
            ProjectIRQueryBlockEffectEvidence::new(output),
        ))
    };
    let mut built_by_owner: indexmap::IndexMap<usize, ProjectIRQueryBlockEntry> =
        indexmap::IndexMap::new();
    let ref_images: HashMap<usize, IrRef> = pending_by_owner
        .values()
        .filter_map(|pending| match pending {
            _PendingEntry::PendingCompleted(p) => p.join_prefix.as_ref(),
            _ => None,
        })
        .flat_map(|prefix| prefix.ref_images.iter())
        .map(|(source, target)| (source.py_id(), target.clone()))
        .collect();
    let mut factor_images: HashMap<usize, ProjectGrainFactorIdentity> = HashMap::new();
    let historical_refs = _historical_refs(completed);
    let origin_authority: Arc<dyn ProjectGrainOriginAuthority> = origins.clone();
    for owner in completed
        .effective_outputs
        .schedule
        .iter()
        .chain(&completed.completion.topology.blocked_owners)
    {
        let built = match &pending_by_owner[&owner.py_id()] {
            _PendingEntry::PendingTerminal(pending) => {
                let blocker = match (&pending.blocker, pending.reason) {
                    (_PendingBlocker::Upstream(item), R::ActiveUpstreamIrNonConcrete) => {
                        B::Terminal(_built_terminal(_find_built_entry(
                            &built_by_owner,
                            &item.semantic_entry.owner(),
                        )?)?)
                    }
                    (_, R::ActiveUpstreamIrNonConcrete) => {
                        return Err(value_error(
                            "Upstream IR terminal lost its pending blocker.",
                        ));
                    }
                    (_PendingBlocker::Inputs(items), R::ActiveInputsIrNonConcrete) => B::Terminals(
                        items
                            .iter()
                            .map(|item| {
                                _built_terminal(_find_built_entry(
                                    &built_by_owner,
                                    &item.semantic_entry.owner(),
                                )?)
                            })
                            .collect::<Result<_, _>>()?,
                    ),
                    (_, R::ActiveInputsIrNonConcrete) => {
                        return Err(value_error(
                            "Multi-input terminal requires every exact pending blocker.",
                        ));
                    }
                    (_PendingBlocker::Final(blocker), _) => blocker.clone(),
                    _ => {
                        return Err(value_error(
                            "IR terminal reason must retain exact causal evidence.",
                        ));
                    }
                };
                let terminal = ProjectIRQueryBlockTerminal {
                    semantic_entry: pending.semantic_entry.clone(),
                    reason: pending.reason,
                    blocker,
                    starting_allocation: pending.allocation.clone(),
                    ending_allocation: pending.allocation.clone(),
                    output: (),
                    result_properties: (),
                };
                terminal.__post_init__()?;
                E::ProjectIRQueryBlockTerminal(Arc::new(terminal))
            }
            _PendingEntry::PendingReuse(pending) => {
                let active_properties = _historical_result_properties(
                    &pending.semantic_entry.fragment,
                    &pending.semantic_entry.properties,
                )?;
                let built = ProjectIRReusedEffectiveOutput {
                    semantic_entry: pending.semantic_entry.clone(),
                    starting_allocation: pending.allocation.clone(),
                    ending_allocation: pending.allocation.clone(),
                    active_output: pending.active_output.clone(),
                    active_properties,
                };
                built.__post_init__()?;
                E::ProjectIRReusedEffectiveOutput(Arc::new(built))
            }
            _PendingEntry::PendingRebound(pending) => {
                let producer = _active_properties(&_find_built_entry(
                    &built_by_owner,
                    &pending.upstream_owner,
                )?)?;
                let (row_properties, active_properties) =
                    _rebound_relational_properties(pending, &producer.relational, origins, ast)?;
                let relation_input = ProjectIRQueryBlockRelationInputEdge {
                    dependency: pending.dependency.clone(),
                    authority: pending.authority.clone(),
                    producer,
                    consumer: _relation_input_node(&pending.fragment)?,
                    input_slot: pending.slot.clone(),
                    r#use: pending.r#use.clone(),
                    compatibility: pending.compatibility.clone(),
                };
                relation_input.__post_init__()?;
                let built = ProjectIRReboundExistingOutput {
                    semantic_entry: pending.semantic_entry.clone(),
                    rebuilt_fragment: pending.fragment.clone(),
                    starting_allocation: pending.starting_allocation.clone(),
                    ending_allocation: pending.ending_allocation.clone(),
                    relation_input: Arc::new(relation_input),
                    aggregate_contexts: pending.aggregate_contexts.clone(),
                    row_properties,
                    active_output: pending.active_output.clone(),
                    active_properties,
                };
                built.__post_init__()?;
                E::ProjectIRReboundExistingOutput(Arc::new(built))
            }
            _PendingEntry::PendingValues(pending) => {
                let active_properties = ProjectIRQueryBlockResultProperties {
                    relational: _values_relational_properties(pending, origins),
                    multiplicity: bag,
                    ordering: None,
                    cardinality: None,
                    effect: unknown_effect(
                        ProjectIRQueryBlockEffectOutput::ProjectIRQueryBlockRowOutput(
                            pending.active_output.clone(),
                        ),
                    ),
                };
                active_properties.__post_init__()?;
                let built = ProjectIRCompletedValuesOutput {
                    semantic_entry: pending.semantic_entry.clone(),
                    starting_allocation: pending.starting_allocation.clone(),
                    ending_allocation: pending.ending_allocation.clone(),
                    operator: pending.operator.clone(),
                    active_output: pending.active_output.clone(),
                    active_properties: Arc::new(active_properties),
                };
                built.__post_init__()?;
                E::ProjectIRCompletedValuesOutput(Arc::new(built))
            }
            _PendingEntry::PendingSet(pending) => {
                let operands =
                    crate::py::zip_strict(&pending.semantic_entry.root.uses, &pending.uses)?
                        .into_iter()
                        .map(|(source, r#use)| {
                            let producer =
                                _find_built_entry(&built_by_owner, &source.authority.owner)?
                                    .concrete()
                                    .expect("cast: a set operand's producer has an active output");
                            let operand = ProjectIRSetOperandInput {
                                source: source.clone(),
                                producer,
                                r#use: r#use.clone(),
                            };
                            operand.__post_init__()?;
                            Ok(Arc::new(operand))
                        })
                        .collect::<Result<Vec<_>, PyError>>()?;
                let Some(origin) = &pending.semantic_entry.row_domain.set_origin else {
                    return Err(value_error(
                        "Set IR requires exact semantic row-domain evidence.",
                    ));
                };
                let inputs: Vec<_> = operands
                    .iter()
                    .map(|item| item.producer.active_properties().relational.clone())
                    .collect();
                let relational = transfer_set_properties(
                    ast,
                    &Rel::ProjectIRRelationalRowOutputExtension(pending.active_output.clone()),
                    &inputs,
                    origin,
                );
                let relational = _with_origin_set(&relational, &relational.grain, origins.clone());
                let result = ProjectIRQueryBlockResultProperties {
                    relational,
                    multiplicity: bag,
                    ordering: None,
                    cardinality: None,
                    effect: unknown_effect(
                        ProjectIRQueryBlockEffectOutput::ProjectIRQueryBlockRowOutput(
                            pending.active_output.clone(),
                        ),
                    ),
                };
                result.__post_init__()?;
                let built = ProjectIRCompletedSetOperationOutput {
                    semantic_entry: pending.semantic_entry.clone(),
                    starting_allocation: pending.starting_allocation.clone(),
                    ending_allocation: pending.ending_allocation.clone(),
                    operator: pending.operator.clone(),
                    operands,
                    active_output: pending.active_output.clone(),
                    active_properties: Arc::new(result),
                };
                built.__post_init__()?;
                E::ProjectIRCompletedSetOperationOutput(Arc::new(built))
            }
            _PendingEntry::PendingCompleted(pending) => {
                let mut join_properties = Vec::new();
                let (source, producer) = match (&pending.join_prefix, &pending.source_owner) {
                    (Some(prefix), _) => {
                        let mut input_images: HashMap<
                            usize,
                            HashMap<usize, ProjectGrainFactorIdentity>,
                        > = HashMap::new();
                        for joined in &prefix.joins {
                            for input_image in &joined.inputs {
                                let Some(producer) = &input_image.producer else {
                                    continue;
                                };
                                let actual = _active_properties(&_find_built_entry(
                                    &built_by_owner,
                                    producer,
                                )?)?
                                .relational
                                .clone();
                                let (old_factors, new_factors) = (
                                    &input_image.source_properties.grain.factors,
                                    &actual.grain.factors,
                                );
                                if old_factors.len() != new_factors.len() {
                                    return Err(value_error(
                                        "Composed input lost complete active grain correspondence.",
                                    ));
                                }
                                for (old, new) in old_factors.iter().zip(new_factors) {
                                    factor_images
                                        .insert(old.identity.py_id(), new.identity.clone());
                                }
                                input_images.insert(
                                    input_image.source.r#ref.py_id(),
                                    input_factor_images(old_factors, new_factors)?,
                                );
                            }
                            join_properties.push(image_project_ir_join_properties(
                                &joined.source_properties,
                                &joined.output,
                                &origin_authority,
                                &ref_images,
                                &historical_refs,
                                &mut factor_images,
                                &input_images,
                            )?);
                        }
                        let sources: Vec<_> = join_properties
                            .iter()
                            .filter(|p| p.output.py_id() == prefix.final_join.output.py_id())
                            .collect();
                        let [source] = sources.as_slice() else {
                            return Err(value_error(
                                "Composed tail requires one explicit prefix property root.",
                            ));
                        };
                        ((*source).clone(), None)
                    }
                    (None, None) => {
                        let Some(source) = &pending.source_relational else {
                            return Err(value_error(
                                "Joined tail requires exact Phase-62 properties.",
                            ));
                        };
                        (source.clone(), None)
                    }
                    (None, Some(source_owner)) => {
                        let producer =
                            _active_properties(&_find_built_entry(&built_by_owner, source_owner)?)?;
                        (producer.relational.clone(), Some(producer))
                    }
                };
                let (row_properties, active_properties) =
                    _query_relational_properties(pending, &source, origins, ast)?;
                let relation_input = match producer {
                    None => None,
                    Some(producer) => {
                        let (Some(dependency), Some(authority), Some(compatibility)) = (
                            &pending.dependency,
                            &pending.authority,
                            &pending.compatibility,
                        ) else {
                            return Err(value_error(
                                "Replay input requires exact dependency evidence.",
                            ));
                        };
                        // cast(ProjectIRUseOccurrence, ...): the edge check rejects any other use.
                        let U::ProjectIRUseOccurrence(r#use) = &pending.uses[0] else {
                            return Err(value_error(
                                "Relation-input edge requires exact structural endpoints.",
                            ));
                        };
                        let edge = ProjectIRQueryBlockRelationInputEdge {
                            dependency: dependency.clone(),
                            authority: authority.clone(),
                            producer,
                            consumer: pending.operators[0].node.clone(),
                            input_slot: pending.slots[0].clone(),
                            r#use: r#use.clone(),
                            compatibility: compatibility.clone(),
                        };
                        edge.__post_init__()?;
                        Some(Arc::new(edge))
                    }
                };
                let join_properties = join_properties
                    .into_iter()
                    .map(|p| {
                        let Rel::ProjectIRJoinRowOutput(output) = &p.output else {
                            unreachable!("composed JOIN properties own a JOIN row output");
                        };
                        let effect = unknown_effect(
                            ProjectIRQueryBlockEffectOutput::ProjectIRJoinRowOutput(output.clone()),
                        );
                        let result = ProjectIRQueryBlockResultProperties {
                            relational: p,
                            multiplicity: bag,
                            ordering: None,
                            cardinality: None,
                            effect,
                        };
                        result.__post_init__()?;
                        Ok(Arc::new(result))
                    })
                    .collect::<Result<Vec<_>, PyError>>()?;
                let built = ProjectIRCompletedQueryBlockOutput {
                    semantic_entry: pending.semantic_entry.clone(),
                    source_properties: source,
                    starting_allocation: pending.starting_allocation.clone(),
                    ending_allocation: pending.ending_allocation.clone(),
                    operators: pending.operators.clone(),
                    row_outputs: pending.row_outputs.clone(),
                    scalar_outputs: pending.scalar_outputs.clone(),
                    input_slots: pending.slots.clone(),
                    uses: pending.uses.clone(),
                    aggregate_contexts: pending.aggregate_contexts.clone(),
                    window_policies: pending.window_policies.clone(),
                    effects: pending.effects.clone(),
                    row_properties,
                    active_output: pending.active_output.clone(),
                    active_properties,
                    relation_input,
                    join_prefix: pending.join_prefix.clone(),
                    join_properties,
                };
                built.__post_init__()?;
                E::ProjectIRCompletedQueryBlockOutput(Arc::new(built))
            }
        };
        built_by_owner.insert(owner.py_id(), built);
    }
    let entries = completed
        .effective_outputs
        .owners
        .iter()
        .map(|owner| built_by_owner[&owner.py_id()].clone())
        .collect();
    Ok((entries, built_by_owner))
}

/// py: `_project/project_query_block_ir.py:4674`
pub fn _entry_structural_nodes(
    entry: &crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
) -> Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeOccurrence>> {
    use ProjectIRQueryBlockEntry as E;
    match entry {
        E::ProjectIRReboundExistingOutput(e) => e.rebuilt_fragment.structural_stage.nodes.clone(),
        E::ProjectIRCompletedQueryBlockOutput(e) => e.nodes(),
        E::ProjectIRCompletedSetOperationOutput(e) => e.nodes(),
        E::ProjectIRCompletedValuesOutput(e) => e.nodes(),
        _ => Vec::new(),
    }
}

/// py: `_project/project_query_block_ir.py:4688`
pub fn _entry_structural_outputs(
    entry: &crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
) -> Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence>>
{
    use ProjectIRQueryBlockEntry as E;
    match entry {
        E::ProjectIRReboundExistingOutput(e) => e.rebuilt_fragment.structural_stage.outputs.clone(),
        E::ProjectIRCompletedQueryBlockOutput(e) => e.output_occurrences(),
        E::ProjectIRCompletedSetOperationOutput(e) => e.output_occurrences(),
        E::ProjectIRCompletedValuesOutput(e) => e.output_occurrences(),
        _ => Vec::new(),
    }
}

/// py: `_project/project_query_block_ir.py:4702`
pub fn _entry_structural_slots(
    entry: &crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
) -> Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRInputSlotOccurrence>> {
    use ProjectIRQueryBlockEntry as E;
    match entry {
        E::ProjectIRReboundExistingOutput(e) => {
            let mut slots = e.rebuilt_fragment.structural_stage.input_slots.clone();
            slots.push(e.relation_input.input_slot.clone());
            slots
        }
        E::ProjectIRCompletedQueryBlockOutput(e) => {
            let mut slots = e
                .join_prefix
                .as_ref()
                .map(|p| p.slots())
                .unwrap_or_default();
            slots.extend(e.input_slots.iter().cloned());
            slots
        }
        E::ProjectIRCompletedSetOperationOutput(e) => e.input_slots(),
        _ => Vec::new(),
    }
}

/// py: `_project/project_query_block_ir.py:4720`
pub fn _entry_structural_uses(
    entry: &crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
) -> Vec<crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrenceEtc55a1aa> {
    use crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrence as Own;
    use crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrenceEtc55a1aa as U;
    use ProjectIRQueryBlockEntry as E;
    use pietto_project_core::_project::project_ir::ProjectIRStructuralUseOccurrence as S;
    match entry {
        E::ProjectIRReboundExistingOutput(e) => e
            .rebuilt_fragment
            .structural_stage
            .uses
            .iter()
            .map(|item| match item {
                S::ProjectIRUseOccurrence(u) => U::ProjectIRUseOccurrence(u.clone()),
                S::ProjectIROperatorFlowUseOccurrence(u) => {
                    U::ProjectIROperatorFlowUseOccurrence(u.clone())
                }
            })
            .chain([U::ProjectIRUseOccurrence(e.relation_input.r#use.clone())])
            .collect(),
        E::ProjectIRCompletedQueryBlockOutput(e) => e
            .join_prefix
            .as_ref()
            .map(|p| p.uses())
            .unwrap_or_default()
            .into_iter()
            .map(U::ProjectIRJoinInputUseOccurrence)
            .chain(e.uses.iter().map(|item| match item {
                Own::ProjectIRUseOccurrence(u) => U::ProjectIRUseOccurrence(u.clone()),
                Own::ProjectIROperatorFlowUseOccurrence(u) => {
                    U::ProjectIROperatorFlowUseOccurrence(u.clone())
                }
            }))
            .collect(),
        E::ProjectIRCompletedSetOperationOutput(e) => e
            .uses()
            .into_iter()
            .map(U::ProjectIRSetInputUseOccurrence)
            .collect(),
        _ => Vec::new(),
    }
}

/// py: `_project/project_query_block_ir.py:4744`
pub fn _build_structural_extension(
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    built_by_owner: &indexmap::IndexMap<
        usize,
        crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry,
    >,
    ending_allocation: &std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
) -> Result<
    std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockStructuralExtension>,
    PyError,
> {
    let plan = &completed.verification.root.evaluation.project_plan;
    let join_stage = &completed.verification.root.join_regions;
    let scheduled: Vec<&ProjectIRQueryBlockEntry> = completed
        .effective_outputs
        .schedule
        .iter()
        .map(|owner| &built_by_owner[&owner.py_id()])
        .collect();
    let extension = ProjectIRQueryBlockStructuralExtension {
        base_plan: plan.clone(),
        join_stage: join_stage.clone(),
        starting_allocation: join_stage.ending_allocation.clone(),
        ending_allocation: ending_allocation.clone(),
        nodes: scheduled
            .iter()
            .flat_map(|e| _entry_structural_nodes(e))
            .collect(),
        outputs: scheduled
            .iter()
            .flat_map(|e| _entry_structural_outputs(e))
            .collect(),
        input_slots: scheduled
            .iter()
            .flat_map(|e| _entry_structural_slots(e))
            .collect(),
        uses: scheduled
            .iter()
            .flat_map(|e| _entry_structural_uses(e))
            .collect(),
    };
    extension.__post_init__()?;
    Ok(Arc::new(extension))
}

/// py: `_project/project_query_block_ir.py:4773`
pub fn build_project_query_block_ir(
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<
    std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockSnapshot>,
    PyError,
> {
    #[cfg(feature = "forge-counters")]
    pietto_semantic::forge_counters::hit("project_query_block_ir.build_project_query_block_ir");
    let verification = &completed.verification;
    let overlay = &completed.effective_outputs;
    let plan = &verification.root.evaluation.project_plan;
    let join_stage = &verification.root.join_regions;
    if !Arc::ptr_eq(&completed.roots.verification, verification)
        || !Arc::ptr_eq(&completed.roots.completion, &completed.completion)
        || !Arc::ptr_eq(&completed.roots.effective_outputs, overlay)
        || !Arc::ptr_eq(&overlay.base, &completed.completion)
        || !Arc::ptr_eq(&completed.completion.plan, plan)
        || !Arc::ptr_eq(&join_stage.base_plan, plan)
        || !Arc::ptr_eq(
            &join_stage.ending_allocation.scope,
            &plan.structural_stage.scope,
        )
    {
        return Err(value_error(
            "Query-block IR requires one exact completed snapshot root.",
        ));
    }
    let (pending_entries, pending_by_owner, ending) = _build_pending_entries(completed, ast)?;
    assert!(
        pending_entries.len() == overlay.owners.len(),
        "AssertionError: Pending IR ledger lost an effective owner."
    );
    let origins = _grain_origin_extension(completed, &pending_by_owner)?;
    let (entries, built_by_owner) =
        _build_final_entries(completed, &pending_by_owner, &origins, ast)?;
    let structural = _build_structural_extension(completed, &built_by_owner, &ending)?;
    let expression_uses = _build_expression_uses(completed, &entries, ast)?;
    let (capture_uses, captured_fields) =
        _build_capture_uses(completed, &entries, &expression_uses, ast)?;
    let requirements = _build_requirement_images(completed, &entries)?;
    let snapshot = ProjectIRQueryBlockSnapshot {
        completed: completed.clone(),
        base_plan: plan.clone(),
        join_stage: join_stage.clone(),
        owners: overlay.owners.clone(),
        dependencies: overlay.dependencies.clone(),
        schedule: overlay.schedule.clone(),
        entries,
        grain_origins: origins,
        structural,
        requirements,
        expression_uses,
        capture_uses,
        captured_fields,
    };
    snapshot.__post_init__()?;
    Ok(Arc::new(snapshot))
}

/// The node, operator and row output a VALUES or set-operation entry allocates (shared by
/// `_build_values_structure` and `_build_set_structure`).
fn _single_node_output(
    owner: &Arc<ProjectDeclarationOccurrence>,
    kind: ProjectIRQueryBlockOperatorExtensionKind,
    evidence: ProjectIRQueryBlockOperatorEvidence,
    fields: Vec<(
        Arc<pietto_project_core::_project::model::ProjectRowField>,
        ProjectIRQueryBlockSemanticFieldSource,
        Arc<pietto_project_core::_project::model::ProjectModuleRowFieldIdentity>,
    )>,
    allocation: &Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
) -> Result<
    (
        Arc<ProjectIRPlanNodeOccurrence>,
        Arc<ProjectIRQueryBlockOperatorOccurrence>,
        Arc<ProjectIRQueryBlockRowOutput>,
    ),
    PyError,
> {
    use pietto_project_core::_project::project_ir::{
        ProjectIROutputValueOccurrence, ProjectIROutputValueRef, ProjectIRPlanNodeRef,
        ProjectIRRelationAnchor,
    };
    let relation = Arc::new(ProjectIRRelationAnchor {
        identity: _declaration_identity(owner),
    });
    let node = Arc::new(ProjectIRPlanNodeOccurrence {
        r#ref: Arc::new(ProjectIRPlanNodeRef {
            scope: allocation.scope.clone(),
            position: allocation.next_plan_node_position,
        }),
        anchor: relation.clone(),
    });
    let operator = ProjectIRQueryBlockOperatorOccurrence {
        node: node.clone(),
        kind: ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind(kind),
        evidence,
    };
    operator.__post_init__()?;
    let operator = Arc::new(operator);
    let fields = fields
        .into_iter()
        .enumerate()
        .map(|(i, (evidence, semantic_source, identity))| {
            let field = ProjectIRQueryBlockRowField {
                field_position: i as i64,
                effective_nullability: evidence.nullability,
                evidence,
                semantic_source,
                introduction_use: None,
                nulling_joins: Vec::new(),
                final_identity: Some(identity),
            };
            field.__post_init__()?;
            Ok(Arc::new(field))
        })
        .collect::<Result<Vec<_>, PyError>>()?;
    let occurrence = Arc::new(ProjectIROutputValueOccurrence {
        r#ref: Arc::new(ProjectIROutputValueRef {
            scope: allocation.scope.clone(),
            position: allocation.next_output_value_position,
        }),
        producer: node.clone(),
        anchor: ProjectIROutputAnchor::ProjectIRRelationAnchor(relation.clone()),
    });
    let row_shape = ProjectIRQueryBlockRowShape {
        relation,
        producer: node.clone(),
        operator: operator.clone(),
        fields,
    };
    row_shape.__post_init__()?;
    let output = ProjectIRQueryBlockRowOutput {
        occurrence,
        row_shape: Arc::new(row_shape),
    };
    output.__post_init__()?;
    Ok((node, operator, Arc::new(output)))
}

/// py: `_project/project_query_block_ir.py:4829`
pub fn _build_values_structure(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutput,
    >,
    allocation: &std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
) -> Result<std::sync::Arc<crate::_project::project_query_block_ir::_PendingValues>, PyError> {
    use pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState;
    let (_, operator, output) = _single_node_output(
        &entry.owner(),
        ProjectIRQueryBlockOperatorExtensionKind::Values,
        ProjectIRQueryBlockOperatorEvidence::ProjectCompletedValuesOutput(entry.clone()),
        entry
            .fields
            .iter()
            .map(|source| {
                (
                    source.field.clone(),
                    ProjectIRQueryBlockSemanticFieldSource::ProjectCompletedValuesOutputField(
                        source.clone(),
                    ),
                    source.identity.clone(),
                )
            })
            .collect(),
        allocation,
    )?;
    Ok(Arc::new(_PendingValues {
        semantic_entry: entry.clone(),
        starting_allocation: allocation.clone(),
        ending_allocation: Arc::new(ProjectIRAllocationState {
            scope: allocation.scope.clone(),
            next_plan_node_position: allocation.next_plan_node_position + 1,
            next_output_value_position: allocation.next_output_value_position + 1,
            next_input_slot_position: allocation.next_input_slot_position,
            next_use_position: allocation.next_use_position,
        }),
        operator,
        active_output: output,
    }))
}

/// py: `_project/project_query_block_ir.py:4881`
pub fn _build_expression_uses(
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    entries: &[crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry],
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<
    Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRExpressionBlockUse>>,
    PyError,
> {
    // Image every completion expression edge onto its exact ledger entries.
    let by_owner: std::collections::HashMap<usize, &ProjectIRQueryBlockEntry> = entries
        .iter()
        .map(|entry| (entry.owner().py_id(), entry))
        .collect();
    let entry_of = |owner: &Arc<ProjectDeclarationOccurrence>| {
        (*by_owner
            .get(&owner.py_id())
            .expect("KeyError: expression block owner outside the ledger"))
        .clone()
    };
    let mut result = Vec::new();
    for r#use in &completed.completion.topology.expression_uses {
        let producer = entry_of(&r#use.target);
        let output = producer.output();
        let column = expression_block_column(ast, r#use.evidence.read.expression, output.as_ref());
        let edge = ProjectIRExpressionBlockUse {
            r#use: r#use.clone(),
            consumer: entry_of(&r#use.consumer),
            producer,
            output,
            column,
        };
        edge.__post_init__()?;
        result.push(Arc::new(edge));
    }
    Ok(result)
}

/// py: `_project/project_query_block_ir.py:4906`: the output column a read names: a scalar
/// read's one column of that name, a membership read's sole column; an existence read names none.
pub fn expression_block_column(
    ast: &pietto_ast::ast_nodes::Ast,
    expression: pietto_project_core::_project::module_catalog::RelationReadExpression,
    output: Option<&crate::_project::project_query_block_ir::ProjectIRActiveRowOutput>,
) -> Option<i64> {
    use pietto_project_core::_project::module_catalog::RelationReadExpression as X;
    let fields = output?.field_evidence();
    match expression {
        X::RelationScalarExpr(id) => {
            let name = &ast.get(id).column_name;
            let matches: Vec<usize> = (0..fields.len())
                .filter(|&p| fields[p].name == *name)
                .collect();
            match matches.as_slice() {
                [position] => Some(*position as i64),
                _ => None,
            }
        }
        X::RelationMembershipExpr(_) if fields.len() == 1 => Some(0),
        _ => None,
    }
}

/// py: `_project/project_query_block_ir.py:4925`: the single outer read of one capturing let.
pub fn capture_read(
    expression_uses: &[std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRExpressionBlockUse,
    >],
    r#use: &std::sync::Arc<pietto_project_core::_project::project_completion::ProjectCaptureUse>,
) -> Option<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRExpressionBlockUse>> {
    let reads: Vec<_> = expression_uses
        .iter()
        .filter(|edge| {
            Arc::ptr_eq(&edge.r#use.consumer, &r#use.outer)
                && Arc::ptr_eq(&edge.r#use.target, &r#use.inner)
        })
        .collect();
    match reads.as_slice() {
        [read] => Some((*read).clone()),
        _ => None,
    }
}

/// py: `_project/project_query_block_ir.py:4938`: image every capture edge onto its let and the
/// outer row of its read. A capture whose let or outer body has no active entry, whose outer
/// body has no single read of the let, or whose outer row is unavailable is not imaged.
pub fn _build_capture_uses(
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    entries: &[crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry],
    expression_uses: &[std::sync::Arc<
        crate::_project::project_query_block_ir::ProjectIRExpressionBlockUse,
    >],
    ast: &pietto_ast::ast_nodes::Ast,
) -> Result<
    (
        Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRCaptureUse>>,
        Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRCapturedField>>,
    ),
    PyError,
> {
    use crate::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence as R;
    use pietto_project_core::py::BlockRelationDefOrLetRelationDef as Block;
    let by_owner: std::collections::HashMap<usize, &ProjectIRQueryBlockEntry> = entries
        .iter()
        .map(|entry| (entry.owner().py_id(), entry))
        .collect();
    let mut checkpoints: std::collections::HashMap<usize, Arc<ProjectIRCaptureCheckpoint>> =
        std::collections::HashMap::new();
    let mut uses: Vec<Arc<ProjectIRCaptureUse>> = Vec::new();
    for r#use in &completed.completion.topology.capture_uses {
        let inner = by_owner.get(&r#use.inner.py_id()).copied();
        let outer = by_owner.get(&r#use.outer.py_id()).copied();
        let mut reader = capture_read(expression_uses, r#use).map(R::ProjectIRExpressionBlockUse);
        if reader.is_none()
            && let Some(outer) = outer
        {
            reader = lateral_read(outer, r#use).map(R::ProjectIRJoinInputCorrespondence);
        }
        let (Some(inner), Some(outer), Some(reader)) = (inner, outer, reader) else {
            continue;
        };
        if matches!(
            inner,
            ProjectIRQueryBlockEntry::ProjectIRQueryBlockTerminal(_)
        ) || matches!(
            outer,
            ProjectIRQueryBlockEntry::ProjectIRQueryBlockTerminal(_)
        ) {
            continue;
        }
        let checkpoint = match checkpoints.get(&reader.py_id()) {
            Some(checkpoint) => checkpoint.clone(),
            None => {
                let row = match &reader {
                    R::ProjectIRJoinInputCorrespondence(read) => {
                        lateral_checkpoint_row(outer, read)
                    }
                    R::ProjectIRExpressionBlockUse(_) => capture_checkpoint_row(outer)?,
                };
                let Some((stage, output, bindings)) = row else {
                    continue;
                };
                let key = reader.py_id();
                let checkpoint = ProjectIRCaptureCheckpoint {
                    outer: outer.clone(),
                    read: reader,
                    stage,
                    output,
                    bindings,
                };
                checkpoint.__post_init__()?;
                let checkpoint = Arc::new(checkpoint);
                checkpoints.insert(key, checkpoint.clone());
                checkpoint
            }
        };
        let ordinal = r#use.dependency.dependency_ordinal;
        let Some((_, fields)) = checkpoint
            .bindings
            .iter()
            .rev()
            .find(|(b, _)| *b == ordinal)
        else {
            continue;
        };
        let edge = ProjectIRCaptureUse {
            capture: r#use.clone(),
            inner: inner.clone(),
            fields: fields.clone(),
            checkpoint,
        };
        edge.__post_init__()?;
        uses.push(Arc::new(edge));
    }
    let mut captured: Vec<Arc<ProjectIRCapturedField>> = Vec::new();
    for edge in &uses {
        let reads = match edge.capture.inner.authored_block {
            Some(Block::LetRelationDef(r#let)) => {
                pietto_project_core::_project::relation_captures::captured_field_reads(ast, r#let)
            }
            // `cast(LetRelationDef, ...)` does not check: a block body is walked the same way.
            Some(Block::BlockRelationDef(block)) => {
                pietto_project_core::_project::relation_captures::_captured_reads(
                    ast,
                    &[ast.get(block).body.raw()],
                )
            }
            None => panic!("AttributeError: 'NoneType' object has no attribute 'body'"),
        };
        let output = &edge.checkpoint.output;
        for read in reads {
            let expression = ast.get(read);
            if i64::from(expression.ordinal) != edge.capture.ordinal {
                continue;
            }
            let positions: Vec<i64> = edge
                .fields
                .iter()
                .copied()
                .filter(|&position| _row_field_name(output, position) == expression.field)
                .collect();
            if let [position] = positions.as_slice() {
                let item = ProjectIRCapturedField {
                    expression: read,
                    capture: edge.clone(),
                    position: *position,
                };
                item.__post_init__(ast)?;
                captured.push(Arc::new(item));
            }
        }
    }
    let first_use = |item: &ProjectIRCapturedField| {
        uses.iter()
            .position(|edge| edge.inner.py_id() == item.capture.inner.py_id())
            .expect("StopIteration: captured field without its use")
    };
    captured.sort_by_key(|item| {
        let span = &ast.get(item.expression).span;
        (first_use(item), span.line, span.column)
    });
    Ok((uses, captured))
}

/// py: `_project/project_query_block_ir.py:5016`
pub fn _build_set_structure(
    entry: &std::sync::Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedSetOutput,
    >,
    inputs: &[crate::_project::project_query_block_ir::ProjectIRActiveRowOutput],
    allocation: &std::sync::Arc<
        pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState,
    >,
) -> Result<std::sync::Arc<crate::_project::project_query_block_ir::_PendingSet>, PyError> {
    use pietto_project_core::_project::project_ir::{
        ProjectIRInputSlotRef, ProjectIRSetInputUseOccurrence,
    };
    use pietto_project_core::_project::project_ir_construction::ProjectIRAllocationState;
    let (node, operator, output) = _single_node_output(
        &entry.owner(),
        ProjectIRQueryBlockOperatorExtensionKind::SetOperation,
        ProjectIRQueryBlockOperatorEvidence::ProjectCompletedSetOutput(entry.clone()),
        entry
            .fields
            .iter()
            .map(|source| {
                (
                    source.field.clone(),
                    ProjectIRQueryBlockSemanticFieldSource::ProjectCompletedSetOutputField(
                        source.clone(),
                    ),
                    source.identity.clone(),
                )
            })
            .collect(),
        allocation,
    )?;
    let uses = inputs
        .iter()
        .enumerate()
        .map(|(i, incoming)| {
            ProjectIRSetInputUseOccurrence::new(
                Arc::new(ProjectIRUseRef {
                    scope: allocation.scope.clone(),
                    position: allocation.next_use_position + i as i64,
                }),
                incoming.occurrence(),
                Arc::new(ProjectIRInputSlotOccurrence {
                    r#ref: Arc::new(ProjectIRInputSlotRef {
                        scope: allocation.scope.clone(),
                        position: allocation.next_input_slot_position + i as i64,
                    }),
                    consumer: node.clone(),
                    input_ordinal: i as i64,
                }),
            )
        })
        .collect();
    let count = inputs.len() as i64;
    Ok(Arc::new(_PendingSet {
        semantic_entry: entry.clone(),
        starting_allocation: allocation.clone(),
        ending_allocation: Arc::new(ProjectIRAllocationState {
            scope: allocation.scope.clone(),
            next_plan_node_position: allocation.next_plan_node_position + 1,
            next_output_value_position: allocation.next_output_value_position + 1,
            next_input_slot_position: allocation.next_input_slot_position + count,
            next_use_position: allocation.next_use_position + count,
        }),
        operator,
        active_output: output,
        uses,
    }))
}

/// py: `_project/project_query_block_ir.py:5091`
pub fn _build_requirement_images(
    completed: &std::sync::Arc<pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult>,
    entries: &[crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry],
) -> Result<
    Vec<std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRSingleMatchRetention>>,
    PyError,
> {
    use ProjectIRQueryBlockEntry as E;
    use pietto_project_core::_project::project_single_match::{
        ProjectSingleMatchProof, ProjectSingleMatchRoot as Root, ProjectSingleMatchState,
    };
    let composed: Vec<
        &Arc<crate::_project::project_query_block_ir_algebra::ProjectIRComposedJoin>,
    > = entries
        .iter()
        .filter_map(|entry| match entry {
            E::ProjectIRCompletedQueryBlockOutput(e) => e.join_prefix.as_ref(),
            _ => None,
        })
        .flat_map(|prefix| prefix.joins.iter())
        .collect();
    let mut result = Vec::new();
    for (position, assessment) in completed.single_matches.entries.iter().enumerate() {
        let owners: Vec<&ProjectIRQueryBlockEntry> = entries
            .iter()
            .filter(|entry| Arc::ptr_eq(&entry.owner(), &assessment.request.owner))
            .collect();
        let owner_entry = match owners.as_slice() {
            [entry] => Some((*entry).clone()),
            _ => None,
        };
        let represented = matches!(&owner_entry, Some(e) if !matches!(e, E::ProjectIRQueryBlockTerminal(_)))
            && assessment.state != ProjectSingleMatchState::Invalid;
        let boundaries = if represented {
            assessment
                .joins
                .iter()
                .map(|original| {
                    let matches: Vec<_> = composed
                        .iter()
                        .filter(|join| Arc::ptr_eq(&join.source, original))
                        .collect();
                    match matches.as_slice() {
                        [join] => Ok((**join).clone()),
                        _ => Err(value_error(
                            "Requirement boundary has no exact composed or retained image.",
                        )),
                    }
                })
                .collect::<Result<Vec<_>, PyError>>()?
        } else {
            Vec::new()
        };
        // `children` stays empty: a Rust proof root never holds a nested proof.
        let proof_image = |proof: &Arc<ProjectSingleMatchProof>| -> Result<Arc<ProjectIRSingleMatchProofImage>, PyError> {
            let retained = |id: usize| proof.roots.iter().any(|root| root.py_id() == id);
            let selected = if !represented {
                Vec::new()
            } else {
                let selected: Vec<_> = crate::py::zip_strict(&assessment.joins, &boundaries)?
                    .into_iter()
                    .filter(|(original, _)| {
                        proof.roots.iter().any(|root| match root {
                            Root::JoinInputUse(u) => Arc::ptr_eq(u, &original.input_uses[1]),
                            Root::Condition(c) => Arc::ptr_eq(c, &original.condition),
                            _ => false,
                        })
                    })
                    .map(|(_, mapped)| mapped.clone())
                    .collect();
                if selected.len() != 1 {
                    return Err(value_error(
                        "Proof must retain its exact single matching boundary.",
                    ));
                }
                selected
            };
            let producers: Vec<ProjectIRQueryBlockEntry> = proof
                .roots
                .iter()
                .flat_map(|root| {
                    entries
                        .iter()
                        .filter(move |entry| entry.semantic_entry_id() == root.py_id())
                })
                .cloned()
                .collect();
            let mut premise_nodes = Vec::new();
            for producer in &producers {
                match producer {
                    E::ProjectIRCompletedQueryBlockOutput(p) => premise_nodes.extend(
                        p.operators
                            .iter()
                            .filter(|operator| retained(operator.evidence.py_id()))
                            .map(|operator| operator.node.clone()),
                    ),
                    E::ProjectIRReusedEffectiveOutput(p) => premise_nodes.extend(
                        p.semantic_entry
                            .fragment
                            .logical_stage
                            .operators
                            .iter()
                            .filter(|operator| retained(operator.py_id()))
                            .map(|operator| operator.node.clone()),
                    ),
                    E::ProjectIRReboundExistingOutput(p) => {
                        for (old, new) in crate::py::zip_strict(
                            &p.semantic_entry.fragment.logical_stage.operators,
                            &p.rebuilt_fragment.logical_stage.operators,
                        )? {
                            if retained(old.py_id()) {
                                premise_nodes.push(new.node.clone());
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Arc::new(ProjectIRSingleMatchProofImage {
                source: proof.clone(),
                boundaries: selected,
                producers,
                premise_nodes,
                children: Vec::new(),
            }))
        };
        let proofs = assessment
            .proofs
            .iter()
            .map(proof_image)
            .collect::<Result<Vec<_>, PyError>>()?;
        result.push(Arc::new(ProjectIRSingleMatchRetention {
            position: position as i64,
            assessment: assessment.clone(),
            owner_entry,
            boundaries,
            proofs,
        }));
    }
    Ok(result)
}

pub use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;

/// py: `_project/project_query_block_ir.py:5208`
#[derive(Debug)]
pub struct CompiledIRField {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub owner: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub field_position: i64,
    pub evidence: std::sync::Arc<pietto_project_core::_project::model::ProjectRowField>,
    pub fact: std::sync::Arc<
        pietto_project_core::_project::project_completed_semantics::CompiledScalarFact,
    >,
}
impl PartialEq for CompiledIRField {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledIRField {}
impl std::hash::Hash for CompiledIRField {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledIRField {
    /// py: line 5216
    pub fn effective_nullability(
        &self,
    ) -> pietto_project_core::_project::model::ProjectRowFieldNullability {
        self.evidence.nullability
    }
}

/// py: `_project/project_query_block_ir.py:5221`
#[derive(Debug)]
pub struct CompiledIRRowOutput {
    pub node: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub fields: Vec<std::sync::Arc<crate::_project::project_query_block_ir::CompiledIRField>>,
}
impl PartialEq for CompiledIRRowOutput {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledIRRowOutput {}
impl std::hash::Hash for CompiledIRRowOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledIRRowOutput {
    /// py: line 5227 (the output is its own occurrence)
    pub fn occurrence(&self) -> &Self {
        self
    }
    /// py: line 5231 (the output is its own row shape)
    pub fn row_shape(&self) -> &Self {
        self
    }
}
/// The trait's `occurrence` and `relation` keep their panicking defaults: a compiled output is
/// its own occurrence and has no relation anchor, which the trait's types cannot carry.
impl pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutputExtension for CompiledIRRowOutput {
    fn row_fields(
        &self,
    ) -> Vec<(
        Arc<pietto_project_core::_project::model::ProjectRowField>,
        pietto_project_core::_project::model::ProjectRowFieldNullability,
    )> {
        self.fields
            .iter()
            .map(|field| (field.evidence.clone(), field.effective_nullability()))
            .collect()
    }
    fn compiled_node_kind(&self) -> Option<String> {
        Some(self.node.kind.clone())
    }
}

/// py: `_project/project_query_block_ir.py:5236`
#[derive(Debug)]
pub struct CompiledIRProperty {
    pub owner: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub kind: String,
    /// The property tuple (`("bag",)`, a result's `ordering`, `(limit,)`) as a record value.
    pub value: pietto_project_base::_project::project_compiled_schema::Value,
}
impl PartialEq for CompiledIRProperty {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledIRProperty {}
impl std::hash::Hash for CompiledIRProperty {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_query_block_ir.py:5243`
pub struct CompiledIRProperties {
    pub multiplicity: std::sync::Arc<crate::_project::project_query_block_ir::CompiledIRProperty>,
    pub ordering: std::sync::Arc<crate::_project::project_query_block_ir::CompiledIRProperty>,
    pub relational: std::sync::Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties>,
    pub cardinality: Option<std::sync::Arc<crate::_project::project_query_block_ir::CompiledIRProperty>>,
}
impl PartialEq for CompiledIRProperties {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledIRProperties {}
impl std::hash::Hash for CompiledIRProperties {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_query_block_ir.py:5251`
pub struct CompiledIROperator {
    pub r#ref: std::sync::Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >,
    pub owner: std::sync::Arc<
        pietto_project_core::_project::module_attribution::CompiledDeclarationOccurrence,
    >,
    pub kind: String,
    pub inputs: Vec<
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
    pub fields: Vec<std::sync::Arc<crate::_project::project_query_block_ir::CompiledIRField>>,
    pub record: std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Record>,
    pub properties: std::sync::Arc<crate::_project::project_query_block_ir::CompiledIRProperties>,
    pub output: std::sync::Arc<crate::_project::project_query_block_ir::CompiledIRRowOutput>,
}
impl PartialEq for CompiledIROperator {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledIROperator {}
impl std::hash::Hash for CompiledIROperator {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledIROperator {
    /// py: line 5263
    pub fn active_output(&self) -> &Arc<CompiledIRRowOutput> {
        &self.output
    }
    /// py: line 5267
    pub fn active_properties(&self) -> &Arc<CompiledIRProperties> {
        &self.properties
    }
}

/// py: `_project/project_query_block_ir.py:5272`
pub struct CompiledQueryBlockIR {
    pub completed: std::sync::Arc<
        pietto_project_core::_project::project_completed_semantics::CompiledCompletedSemanticResult,
    >,
    pub scope: crate::py::Object,
    pub references: indexmap::IndexMap<
        std::sync::Arc<pietto_project_base::_project::project_compiled_schema::Address>,
        std::sync::Arc<
            pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
        >,
    >,
    pub operators: Vec<std::sync::Arc<crate::_project::project_query_block_ir::CompiledIROperator>>,
    pub selected: std::sync::Arc<crate::_project::project_query_block_ir::CompiledIROperator>,
    pub grain_origin: Arc<pietto_project_core::_project::project_grain::CompiledGrainOrigin>,
}
impl PartialEq for CompiledQueryBlockIR {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledQueryBlockIR {}
impl std::hash::Hash for CompiledQueryBlockIR {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// py: `_project/project_query_block_ir.py:5281`
///
/// Unnest is a semantic input immediately before its consuming JOIN. The error is a
/// `CompiledError` category, or `TypeError`/`IndexError` for a layout that is no tuple of three.
pub fn compiled_operator_records(
    records: &indexmap::IndexMap<
        Arc<pietto_project_base::_project::project_compiled_schema::Address>,
        Arc<pietto_project_base::_project::project_compiled_schema::Record>,
    >,
) -> Result<
    Vec<Arc<pietto_project_base::_project::project_compiled_schema::Record>>,
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    use pietto_project_base::_project::project_compiled_schema::{
        CompiledError, SchemaError, Value,
    };
    use pietto_project_base::moved::_project::project_compiled_verification::RELATIONS;
    let unnests: Vec<_> = records
        .values()
        .filter(|record| record.address.kind == "unnest")
        .collect();
    // `by_join`: an insertion-ordered dict keyed by `layout[2]`.
    let mut by_join: Vec<(Value, Arc<_>)> = Vec::new();
    for record in &unnests {
        let key = match record.get("layout")? {
            Value::Tuple(items) => items.get(2).ok_or(SchemaError::Python("IndexError"))?,
            _ => return Err(SchemaError::Python("TypeError")),
        };
        match by_join.iter_mut().find(|(item, _)| item == key) {
            Some(entry) => entry.1 = (*record).clone(),
            None => by_join.push((key.clone(), (*record).clone())),
        }
    }
    if by_join.len() != unnests.len() {
        return Err(SchemaError::Compiled(CompiledError::new(
            "COMPILED_IR_UNNEST",
        )));
    }
    let mut result = Vec::new();
    for record in records.values() {
        if RELATIONS.contains(&record.address.kind.as_str()) {
            let address = Value::Address(record.address.clone());
            if let Some(position) = by_join.iter().position(|(key, _)| *key == address) {
                result.push(by_join.remove(position).1);
            }
            result.push(record.clone());
        }
    }
    if !by_join.is_empty() {
        return Err(SchemaError::Compiled(CompiledError::new(
            "COMPILED_IR_UNNEST",
        )));
    }
    Ok(result)
}

type _CompiledRecordMap = indexmap::IndexMap<
    Arc<pietto_project_base::_project::project_compiled_schema::Address>,
    Arc<pietto_project_base::_project::project_compiled_schema::Record>,
>;
type _CompiledReferences = indexmap::IndexMap<
    Arc<pietto_project_base::_project::project_compiled_schema::Address>,
    Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>,
>;
/// `by_address` / `built`: each built operator by its record address.
pub type CompiledBuiltOperators = std::collections::HashMap<
    pietto_project_base::_project::project_compiled_schema::Address,
    Arc<CompiledIROperator>,
>;

const _KEY_ERROR: pietto_project_base::_project::project_compiled_schema::SchemaError =
    pietto_project_base::_project::project_compiled_schema::SchemaError::Python("KeyError");

/// `mapping[value]` for a map keyed by address: a `KeyError` unless `value` is a present address.
fn _compiled_at<
    'a,
    K: std::borrow::Borrow<pietto_project_base::_project::project_compiled_schema::Address>
        + std::hash::Hash
        + Eq,
    V,
>(
    mapping: &'a indexmap::IndexMap<K, V>,
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> Result<&'a V, pietto_project_base::_project::project_compiled_schema::SchemaError> {
    value
        .address()
        .and_then(|address| mapping.get(address))
        .ok_or(_KEY_ERROR)
}

/// `built[value]`.
fn _built_at<'a>(
    built: &'a CompiledBuiltOperators,
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> Result<
    &'a Arc<CompiledIROperator>,
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    value
        .address()
        .and_then(|address| built.get(address))
        .ok_or(_KEY_ERROR)
}

/// The records of `kind` whose `field` equals `value`, in record order.
fn _records_with<'a>(
    records: &'a _CompiledRecordMap,
    kind: &str,
    field: &str,
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> Result<
    Vec<&'a Arc<pietto_project_base::_project::project_compiled_schema::Record>>,
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    let mut result = Vec::new();
    for record in records.values() {
        if record.address.kind == kind && record.get(field)? == value {
            result.push(record);
        }
    }
    Ok(result)
}

/// A record tuple's items (Python iterates it); `TypeError` for any other value.
fn _compiled_items(
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> Result<
    &[pietto_project_base::_project::project_compiled_schema::Value],
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    match value {
        pietto_project_base::_project::project_compiled_schema::Value::Tuple(items) => Ok(items),
        _ => Err(
            pietto_project_base::_project::project_compiled_schema::SchemaError::Python(
                "TypeError",
            ),
        ),
    }
}

fn _schema_error(
    error: PyError,
) -> pietto_project_base::_project::project_compiled_schema::SchemaError {
    pietto_project_base::_project::project_compiled_schema::SchemaError::Python(error.kind.name())
}

/// py: `_project/project_query_block_ir.py:5301`
///
/// Construct the explicit resolved-input branch, with fresh scoped references. The error is a
/// `CompiledError` category or the Python exception class (`KeyError`, `ValueError`, ...).
/// Python's exact-type `COMPILED_IR_ROOT` refusal has no Rust image (`completed` is typed).
pub fn build_compiled_query_block_ir(
    completed: &Arc<
        pietto_project_core::_project::project_completed_semantics::CompiledCompletedSemanticResult,
    >,
) -> Result<
    Arc<CompiledQueryBlockIR>,
    pietto_project_base::_project::project_compiled_schema::SchemaError,
> {
    use pietto_project_base::_project::project_compiled_schema::{
        Address, CompiledError, MAX_EDGES, MAX_RECORDS, SchemaError, Value,
    };
    use pietto_project_core::_project::model::{
        ProjectResolvedType, ProjectResolvedTypeKind, ProjectRowField, ProjectRowResultRole,
    };
    use pietto_project_core::_project::project_grain::CompiledGrainOrigin;
    use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference as Ref;
    use pietto_semantic::semantic::model::EffectiveNullability;
    completed.root.verify()?;
    let records = &completed.root.records;
    let new_ref = |kind: &str, position: i64| {
        Arc::new(Ref {
            scope: Default::default(),
            kind: kind.to_owned(),
            position,
        })
    };
    let references: _CompiledReferences = records
        .keys()
        .map(|a| (a.clone(), new_ref(&a.kind, a.position)))
        .collect();
    let declarations: std::collections::HashMap<&Address, _> = completed
        .declarations
        .iter()
        .map(|d| (&*d.address, d))
        .collect();
    let facts: std::collections::HashMap<&Address, _> =
        completed.facts.iter().map(|f| (&*f.address, f)).collect();
    let grain_origin = CompiledGrainOrigin {
        root: completed.root.clone(),
        scope: Default::default(),
        references: references.clone(),
    };
    grain_origin.__post_init__();
    let grain_origin = Arc::new(grain_origin);
    let mut operators: Vec<Arc<CompiledIROperator>> = Vec::new();
    let mut by_address = CompiledBuiltOperators::new();
    for record in compiled_operator_records(records)? {
        let address = &record.address;
        let here = Value::Address(address.clone());
        let owner_address = if address.kind == "source" {
            record.get("declaration")?
        } else {
            record.get("owner")?
        };
        let input_addresses: Vec<Value> = if address.kind == "unnest" {
            vec![
                _compiled_at(records, record.get("source")?)?
                    .get("owner")?
                    .clone(),
            ]
        } else {
            _records_with(records, "use", "consumer", &here)?
                .into_iter()
                .map(|r| r.get("producer").cloned())
                .collect::<Result<_, _>>()?
        };
        let inputs = input_addresses
            .iter()
            .map(|item| _compiled_at(&references, item).cloned())
            .collect::<Result<Vec<_>, _>>()?;
        let ports = _records_with(records, "port", "owner", &here)?;
        for (position, port) in ports.iter().enumerate() {
            if *port.get("ordinal")? != Value::Int(position as i64) {
                return Err(CompiledError::new("COMPILED_IR_PORT_ORDER").into());
            }
        }
        let mut fields = Vec::new();
        for (position, port) in ports.iter().enumerate() {
            let fact = *facts.get(&port.address).ok_or(_KEY_ERROR)?;
            let typed = &fact.value_type;
            // shortcut: a non-text label (Python keeps any object) fails as TypeError; the
            // verified description only carries text labels.
            let Value::Str(label) = port.get("label")? else {
                return Err(SchemaError::Python("TypeError"));
            };
            let resolved_type = match &fact.nested {
                // A Collect's port carries its S04 descriptor (I-S04-C1).
                Some(nested) => nested.clone(),
                None => Arc::new(ProjectResolvedType {
                    name: typed.resolved_type.name.clone(),
                    kind: ProjectResolvedTypeKind::Builtin,
                    symbol: None,
                    nested: None,
                }),
            };
            fields.push(Arc::new(CompiledIRField {
                r#ref: references[&port.address].clone(),
                owner: references[address].clone(),
                field_position: position as i64,
                evidence: Arc::new(ProjectRowField {
                    name: label.clone(),
                    resolved_type,
                    nullability: match typed.nullability {
                        EffectiveNullability::NonNull => ProjectRowFieldNullability::NonNull,
                        EffectiveNullability::Nullable => ProjectRowFieldNullability::Nullable,
                        EffectiveNullability::Unknown => ProjectRowFieldNullability::Unknown,
                    },
                    field_def: None,
                    provenance: None,
                    result_role: ProjectRowResultRole::OrdinaryRowValue,
                }),
                fact: fact.clone(),
            }));
        }
        let output = Arc::new(CompiledIRRowOutput {
            node: references[address].clone(),
            r#ref: new_ref("relation_output", operators.len() as i64),
            fields: fields.clone(),
        });
        let parents = input_addresses
            .iter()
            .map(|item| Ok(_built_at(&by_address, item)?.properties.relational.clone()))
            .collect::<Result<Vec<_>, SchemaError>>()?;
        let mut key_count: usize = parents.iter().map(|parent| parent.keys.len()).sum();
        if address.kind == "join" && parents.len() == 2 {
            key_count += parents[0].keys.len() * parents[1].keys.len();
        }
        if address.kind == "source" {
            key_count = _records_with(records, "source_unique", "source", &here)?.len();
        }
        let fd_edges: usize = parents
            .iter()
            .flat_map(|parent| &parent.fds)
            .map(|fd| fd.determinants.len() + fd.dependents.len())
            .sum();
        let estimate = key_count * fields.len().max(1) + fd_edges + fields.len() * fields.len();
        if estimate > MAX_EDGES || operators.len() + fields.len() > MAX_RECORDS {
            return Err(CompiledError::new("COMPILED_PROPERTY_EXPANSION").into());
        }
        let relational = compiled_relational_properties(
            completed,
            &record,
            &output,
            &by_address,
            &grain_origin,
            &references,
        )?;
        let r#ref = references[address].clone();
        let owner = (*owner_address
            .address()
            .and_then(|a| declarations.get(a))
            .ok_or(_KEY_ERROR)?)
        .clone();
        let property = |kind: &str, value: Value| {
            Arc::new(CompiledIRProperty {
                owner: r#ref.clone(),
                kind: kind.to_owned(),
                value,
            })
        };
        let is_result = address.kind == "result";
        let properties = CompiledIRProperties {
            multiplicity: property(
                "bag_multiplicity",
                Value::Tuple(vec![Value::Str("bag".to_owned())]),
            ),
            ordering: property(
                "ordering",
                if is_result {
                    record.get("ordering")?.clone()
                } else {
                    Value::Tuple(Vec::new())
                },
            ),
            relational,
            cardinality: if is_result {
                match record.get("limit")? {
                    Value::None => None,
                    limit => Some(property("cardinality", Value::Tuple(vec![limit.clone()]))),
                }
            } else {
                None
            },
        };
        let operator = Arc::new(CompiledIROperator {
            r#ref: r#ref.clone(),
            owner,
            kind: address.kind.clone(),
            inputs,
            fields,
            record: record.clone(),
            properties: Arc::new(properties),
            output,
        });
        operators.push(operator.clone());
        by_address.insert(address.clone(), operator);
    }
    let entry = records
        .get(&completed.root.description.query)
        .ok_or(_KEY_ERROR)?;
    let selected = _built_at(&by_address, entry.get("terminal")?)?.clone();
    Ok(Arc::new(CompiledQueryBlockIR {
        completed: completed.clone(),
        scope: Default::default(),
        references,
        operators,
        selected,
        grain_origin,
    }))
}

/// py: `_project/project_query_block_ir.py:5438`
///
/// Feed validated resolved inputs into the existing property kernels. Errors as
/// `build_compiled_query_block_ir`; the core kernels keep their own panics.
pub fn compiled_relational_properties(
    completed: &pietto_project_core::_project::project_completed_semantics::CompiledCompletedSemanticResult,
    record: &Arc<pietto_project_base::_project::project_compiled_schema::Record>,
    output: &Arc<CompiledIRRowOutput>,
    built: &CompiledBuiltOperators,
    origin: &Arc<pietto_project_core::_project::project_grain::CompiledGrainOrigin>,
    references: &_CompiledReferences,
) -> Result<_Properties, pietto_project_base::_project::project_compiled_schema::SchemaError> {
    use pietto_ast::ast_nodes::SetOperationKind;
    use pietto_project_base::_project::project_compiled_schema::{
        CompiledError, SchemaError, Value,
    };
    use pietto_project_core::_project::model::ProjectResolvedTypeKind;
    use pietto_project_core::_project::project_grain::{
        CompiledGrainChange, CompiledGrainFactorIdentity, ProjectGrainBasisState,
        ProjectGrainDomainFactor, ProjectGrainFactorIdentity, ProjectGrainFactorKind,
        ProjectGrainOriginAuthority,
    };
    use pietto_project_core::_project::project_ir_relational_properties::{
        _compile_output_fd_index, _field_occurrences, _frontier, _key_fds,
        _projection_classes_from_sources, _singleton_classes, ProjectIRFactProvenance,
        ProjectIROutputCandidateKey, ProjectIROutputRelationalProperties, ProjectIROutputValueFD,
        ProjectIRProvidedIntrinsicGrain, ProjectIRRelationalRowOutput as Rel, ProjectIRSupport,
        distinct_output_grain, transfer_resolved_set_properties,
    };
    use pietto_project_core::_project::project_row_keys::resolved_uniqueness_strength;
    use pietto_project_core::py::ProjectDistinctGrainOriginOrCompiledGrainChange as DistinctOrigin;
    let records = &completed.root.records;
    // A compiled record is no `_ADAPTERS` class, so the portable encoder fails closed on any
    // witness or support holding one; those stay `Witness::Unset`.
    let row_output = Rel::ProjectIRRelationalRowOutputExtension(output.clone());
    let fields = _field_occurrences(&row_output);
    let kind = record.address.kind.as_str();
    let origins: Arc<dyn ProjectGrainOriginAuthority> = origin.clone();
    let base_factor = |factor_kind| {
        let factor = CompiledGrainFactorIdentity {
            origin: origin.clone(),
            r#ref: references[&record.address].clone(),
            kind: factor_kind,
            base: None,
            introduction_use: None,
            nulling_joins: Vec::new(),
            source_factor: None,
        };
        factor.__post_init__();
        Arc::new(factor)
    };
    let provided = |state, factors: Vec<Arc<ProjectGrainDomainFactor>>, active| {
        let grain = ProjectIRProvidedIntrinsicGrain {
            output: row_output.clone(),
            state,
            factors,
            active,
            dependencies: Vec::new(),
            origin_set: origins.clone(),
            witness: Default::default(),
        };
        grain.__post_init__();
        Arc::new(grain)
    };
    let properties = |classes: Vec<_ValueClass>,
                      keys: Vec<Arc<ProjectIROutputCandidateKey>>,
                      fds: Vec<Arc<ProjectIROutputValueFD>>,
                      grain: Arc<ProjectIRProvidedIntrinsicGrain>| {
        let value = ProjectIROutputRelationalProperties {
            fd_index: _compile_output_fd_index(&row_output, &classes, &fds),
            output: row_output.clone(),
            fields: fields.clone(),
            value_classes: classes,
            keys,
            fds,
            grain,
        };
        value.__post_init__();
        Arc::new(value)
    };
    let here = Value::Address(record.address.clone());
    if kind == "source" {
        let classes = _singleton_classes(&row_output, &fields);
        let mut keys = Vec::new();
        for unique in _records_with(records, "source_unique", "source", &here)? {
            let mut selected = Vec::new();
            for class in &classes {
                let position = Value::Int(class.members[0].field_position);
                for a in _compiled_items(unique.get("fields")?)? {
                    if *_compiled_at(records, a)?.get("ordinal")? == position {
                        selected.push(class.clone());
                        break;
                    }
                }
            }
            if selected.is_empty() {
                // Python's ValueError from the strength kernel.
                return Err(SchemaError::Python("ValueError"));
            }
            let strength = resolved_uniqueness_strength(
                &selected
                    .iter()
                    .map(|c| c.members[0].effective_nullability)
                    .collect::<Vec<_>>(),
            );
            let key = ProjectIROutputCandidateKey {
                output: row_output.clone(),
                determinants: selected,
                strength,
                supports: vec![ProjectIRSupport::Opaque(Default::default())],
                alternative: false,
                // A compiled `unique(...)` record with an untraced support.
                provenance: ProjectIRFactProvenance::Unknown,
            };
            key.__post_init__();
            keys.push(Arc::new(key));
        }
        let retained = _frontier(&keys);
        let factor = ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(base_factor(
            ProjectGrainFactorKind::SourceDomain,
        ));
        let grain = provided(
            ProjectGrainBasisState::Factorized,
            vec![Arc::new(ProjectGrainDomainFactor {
                identity: factor.clone(),
            })],
            vec![factor],
        );
        let fds = _key_fds(&row_output, &classes, &retained, Vec::new());
        return Ok(properties(classes, retained, fds, grain));
    }
    if matches!(kind, "values" | "table_function" | "unnest") {
        // Fixed literal or generated rows carry no row identity: no key, FD or
        // grain claim.
        let classes = _singleton_classes(&row_output, &fields);
        let grain = provided(ProjectGrainBasisState::Unknown, Vec::new(), Vec::new());
        return Ok(properties(classes, Vec::new(), Vec::new(), grain));
    }
    if kind == "join" {
        use pietto_project_core::_project::project_completed_semantics::_plain_records;
        use pietto_project_core::_project::project_current_joins::compiled_join_properties;
        let producer =
            |address: &pietto_project_base::_project::project_compiled_schema::Address| {
                built
                    .get(address)
                    .unwrap_or_else(|| panic!("KeyError: compiled producer"))
                    .properties
                    .relational
                    .clone()
            };
        // shortcut: core's JOIN kernel reads plain records, so each JOIN copies the record map;
        // pass a shared copy if descriptions with many JOINs show up in profiles.
        return Ok(compiled_join_properties(
            &_plain_records(records),
            record,
            &row_output,
            &producer,
            &origins,
            references,
        ));
    }
    if kind == "set" {
        let operands = _compiled_items(record.get("operands")?)?;
        let inputs = operands
            .iter()
            .map(|a| {
                let producer = _compiled_at(records, a)?.get("producer")?;
                Ok(_built_at(built, producer)?.properties.relational.clone())
            })
            .collect::<Result<Vec<_>, SchemaError>>()?;
        let factor = if *record.get("quantifier")? == Value::Str("distinct".to_owned())
            || *record.get("kind")? == Value::Str("union".to_owned())
        {
            Some(base_factor(ProjectGrainFactorKind::SetDomain))
        } else {
            None
        };
        let change = CompiledGrainChange {
            origin: origin.clone(),
            witness: record.clone(),
            factor,
        };
        change.__post_init__();
        let set_kind = match record.get("kind")? {
            Value::Str(text) => SetOperationKind::from_value(text),
            _ => None,
        }
        .ok_or(SchemaError::Python("ValueError"))?;
        let subset_factor = change.factor.is_none().then(|| {
            ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(base_factor(
                ProjectGrainFactorKind::SetDomain,
            ))
        });
        // The change is the kernel's origin only for its factor: Python replaces the result's
        // `origin_set` with `origin` afterwards, so the kernel takes `origin` directly.
        return Ok(transfer_resolved_set_properties(
            &row_output,
            &inputs,
            origins,
            change
                .factor
                .clone()
                .map(ProjectGrainFactorIdentity::CompiledGrainFactorIdentity),
            set_kind,
            pietto_project_core::py::Witness::Unset,
            vec![pietto_project_core::py::Witness::Unset; operands.len()],
            Some(fields),
            subset_factor,
            *record.get("kind")? != Value::Str("except".to_owned())
                || !pietto_project_base::_project::project_compiled_schema::reads_inline_limit(
                    &pietto_project_core::_project::project_completed_semantics::_plain_records(
                        records,
                    ),
                    _compiled_at(records, &operands[0])?.get("producer")?,
                )?,
        ));
    }
    let input = record.get("input")?;
    let incoming = _built_at(built, input)?.properties.relational.clone();
    let mut class_by_port: std::collections::HashMap<
        &pietto_project_base::_project::project_compiled_schema::Address,
        Option<_ValueClass>,
    > = std::collections::HashMap::new();
    for port in _records_with(records, "port", "owner", input)? {
        let ordinal = port.get("ordinal")?;
        let matches: Vec<&_ValueClass> = incoming
            .value_classes
            .iter()
            .filter(|c| {
                c.members
                    .iter()
                    .any(|m| Value::Int(m.field_position) == *ordinal)
            })
            .collect();
        let Value::Int(position) = ordinal else {
            return Err(SchemaError::Python("TypeError"));
        };
        let field = usize::try_from(*position)
            .ok()
            .and_then(|position| incoming.fields.get(position))
            .ok_or(SchemaError::Python("IndexError"))?;
        // A nested field is in no value class (D-S04-3): a reader images none.
        let nested = field.evidence.resolved_type.kind == ProjectResolvedTypeKind::NestedRelation;
        if matches.len() != usize::from(!nested) {
            return Err(CompiledError::new("COMPILED_VALUE_CLASS").into());
        }
        class_by_port.insert(&port.address, matches.first().map(|c| (*c).clone()));
    }
    let class_of = |port: &Value| {
        port.address()
            .and_then(|address| class_by_port.get(address))
            .cloned()
            .ok_or(_KEY_ERROR)
    };
    if kind == "aggregate" {
        use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode as Mode;
        let mode = match record.get("mode")? {
            Value::Str(text) => Mode::ALL.iter().copied().find(|m| m.value() == text),
            _ => None,
        }
        .ok_or(SchemaError::Python("ValueError"))?;
        let keys = _compiled_items(record.get("keys")?)?;
        let mut sources: Vec<Option<Value>> = vec![None; keys.len()];
        let mut links = None;
        if *record.get("risk_law")? != Value::Str("current".to_owned()) && !keys.is_empty() {
            let zero =
                pietto_project_core::_project::project_completed_semantics::compiled_literals(
                    &completed.facts,
                );
            let (found, equal, constant) =
                pietto_project_base::_project::project_compiled_schema::compiled_group_key_links(
                    &pietto_project_core::_project::project_completed_semantics::_plain_records(
                        records,
                    ),
                    record,
                    &zero,
                )?;
            sources = found;
            links = Some((equal, constant));
        }
        let factor = (mode == Mode::Grouped).then(|| {
            ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(base_factor(
                ProjectGrainFactorKind::GroupDomain,
            ))
        });
        let mut input_group_classes = Vec::new();
        for a in keys {
            // A nested key's `None` class is no key determinant, so dropping it keeps the
            // kernel's subset test.
            input_group_classes.extend(class_of(_compiled_at(records, a)?.get("port")?)?);
        }
        let key_positions: Vec<Vec<i64>> = (0..keys.len() as i64).map(|i| vec![i]).collect();
        // Only a no-JOIN body's GROUP BY key reads an input key's class.
        let mut key_inputs = Vec::new();
        for port in &sources {
            key_inputs.push(match port {
                None => None,
                Some(port) => class_of(port)?,
            });
        }
        // The class each key compares itself, not through a closed form.
        let key_compared = match links {
            None => None,
            Some(_) => {
                let mut compared = Vec::new();
                for a in keys {
                    compared.push(class_of(_compiled_at(records, a)?.get("port")?)?);
                }
                Some(compared)
            }
        };
        return resolved_grouped_relational_properties(
            &incoming,
            &row_output,
            mode,
            factor,
            &input_group_classes,
            &key_positions,
            &key_inputs,
            ProjectIRSupport::Opaque(Default::default()),
            pietto_project_core::py::Witness::Unset,
            origins,
            links,
            key_compared,
        )
        .map_err(_schema_error);
    }
    let mut source_classes = Vec::new();
    for address in _compiled_items(record.get("outputs")?)? {
        let source = _compiled_at(records, _compiled_at(records, address)?.get("source")?)?;
        // A captured field reads the outer row, never this unit's own input.
        source_classes.push(
            if source.address.kind == "read"
                && *source.get("role")? != Value::Str("capture".to_owned())
            {
                class_of(source.get("port")?)?
            } else {
                None
            },
        );
    }
    let (classes, images) =
        _projection_classes_from_sources(&incoming, &row_output, &fields, &source_classes);
    let mut result = _imaged_relational_properties(
        &incoming,
        &row_output,
        fields.clone(),
        classes,
        &images,
        pietto_project_core::py::Witness::Unset,
        origins.clone(),
    );
    let mut fixed: indexmap::IndexMap<_ValueClass, bool> = indexmap::IndexMap::new();
    // Only a WHERE row fixes a port: copy the records for no other.
    let ports = if record.address.kind == "row" && *record.get("stage")? == Value::str("where") {
        pietto_project_base::_project::project_compiled_schema::compiled_where_fixed_ports(
            &pietto_project_core::_project::project_completed_semantics::_plain_records(records),
            record,
            &pietto_project_core::_project::project_completed_semantics::compiled_literals(
                &completed.facts,
            ),
        )?
    } else {
        indexmap::IndexMap::new()
    };
    for (port, value) in ports {
        let image = class_of(&port)?.and_then(|source| images.get(&source).cloned().flatten());
        if let Some(image) = image {
            let mark = fixed.entry(image).or_insert(false);
            *mark = *mark || value;
        }
    }
    result = pietto_project_core::_project::project_ir_relational_properties::with_fixed_classes(
        &result,
        &fixed,
        ProjectIRSupport::Opaque(pietto_project_core::py::Witness::of(record)),
    );
    let distinct = match record.get("distinct") {
        Ok(value) if kind == "result" => _compiled_truthy(value),
        Err(error) if kind == "result" => return Err(error),
        _ => false,
    };
    if distinct {
        let factor = (incoming.grain.state != ProjectGrainBasisState::Global)
            .then(|| base_factor(ProjectGrainFactorKind::DistinctDomain));
        let change = CompiledGrainChange {
            origin: origin.clone(),
            witness: record.clone(),
            factor,
        };
        change.__post_init__();
        let grain = distinct_output_grain(
            &row_output,
            &DistinctOrigin::CompiledGrainChange(Arc::new(change)),
            pietto_project_core::py::Witness::Unset,
        );
        result =
            pietto_project_core::_project::project_ir_relational_properties::with_distinct_row_key(
                &_with_origin_set(&result, &grain, origins),
                ProjectIRSupport::Opaque(pietto_project_core::py::Witness::Unset),
            );
    }
    // A capturing let's units render inline, without a layout position: its
    // `limit` bounds the rows of one outer row only.
    if kind == "result"
        && matches!(record.get("limit")?, Value::Int(limit) if *limit <= 1)
        && !pietto_project_base::_project::project_compiled_schema::unit_position(record)?.is_none()
    {
        result =
            pietto_project_core::_project::project_ir_relational_properties::with_at_most_one_row(
                &result,
                ProjectIRSupport::Opaque(pietto_project_core::py::Witness::of(record)),
            );
    }
    Ok(result)
}

/// Python truthiness of a record value.
fn _compiled_truthy(value: &pietto_project_base::_project::project_compiled_schema::Value) -> bool {
    use pietto_project_base::_project::project_compiled_schema::Value;
    match value {
        Value::None => false,
        Value::Bool(flag) => *flag,
        Value::Int(number) => *number != 0,
        Value::Str(text) => !text.is_empty(),
        Value::Path(text) => !text.is_empty(),
        Value::Tuple(items) => !items.is_empty(),
        Value::Address(_) | Value::Scalar(_) => true,
    }
}
