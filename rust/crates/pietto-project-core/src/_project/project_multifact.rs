//! Bind aggregate occurrences and compare their local grain with retained JOIN evidence.
#![deny(clippy::panic, clippy::expect_used, clippy::unwrap_used)]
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

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use indexmap::IndexMap;
use pietto_ast::ast_nodes::AuthoredJoinKind;
use pietto_project_base::_project::project_compiled_schema::{
    Address, CompiledError, Record, Value,
};

use crate::_project::aggregate_grouped_schema::ProjectAggregateExpressionAnalysis;
use crate::_project::model::{ProjectAnyAggregateResultFact, value_error};
use crate::_project::module_semantic_fact_preservation::ProjectModuleSelectFact;
use crate::_project::project_current_joins::{
    ProjectCurrentBinaryJoin, ProjectCurrentJoinProperties, ProjectCurrentJoinRegion,
};
use crate::_project::project_grain::{
    _compile_grain_dependency_index, _factor_mask, CompiledGrainFactorIdentity,
    ProjectGrainBasisState, ProjectGrainDependencyIndex, ProjectGrainFactorIdentity,
    ProjectGrainFactorSet, ProjectGrainFactorUniverse, ProjectJoinGrainFactorIdentity,
    grain_dependency_closure,
};
use crate::_project::project_ir::{ProjectIROutputValueRef, ProjectIRPlanNodeRef, py_eq};
use crate::_project::project_ir_evaluation_context::{
    ProjectIRAggregateEvaluationContext, ProjectIREvaluationContextStage,
};
use crate::_project::project_ir_joins::{
    _base_factor, _introduction_use, _is_join_factor, JoinUseRef, ProjectIRJoinRegionStage,
    ProjectIRNonConcreteJoinRegion,
};
use crate::_project::project_ir_properties::{
    ProjectIRRelationRowOutput, ProjectIRScalarFieldOutput,
};
use crate::_project::project_ir_relational_properties::{
    ProjectIRGrainComparisonStatus, ProjectIRGrainDirectionStatus, ProjectIROutputFieldOccurrence,
    ProjectIROutputRelationalProperties, ProjectIROutputValueClass,
    ProjectIRProvidedIntrinsicGrain, ProjectIRRelationalPropertyStage,
    ProjectIRRelationalRowOutput,
};
use crate::_project::project_relationship_uses::{
    ProjectNonConcreteJoinUse, ProjectRelationBindingOccurrence,
};
use crate::_project::project_value_fds::Mask;
use crate::moved::_project::project_query_block_ir::CompiledIRReference;
use crate::ports::{CompiledIrBlock, CompiledIrOperator};
use crate::py::{
    ProjectAggregateResultFactOrProjectAggregateLeafFact as AnalysisFact,
    ProjectBaseGrainFactorIdentityOrCompiledGrainFactorIdentity as BaseFactor,
    ProjectIRJoinInputUseOccurrenceOrCompiledGrainUse as IntroductionUse,
};
use pietto_project_base::moved::_project::project_compiled_verification::need;
use pietto_semantic::semantic::join_rows::{JoinSide, OrphanRows};
use pyvalue::PyError;

/// py: `_project/project_multifact.py:65`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectFactJoinInputSide {
    /// `LEFT`
    Left,
    /// `RIGHT`
    Right,
}
impl ProjectFactJoinInputSide {
    pub const ALL: &'static [Self] = &[Self::Left, Self::Right];
    pub fn value(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}
impl PartialOrd for ProjectFactJoinInputSide {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectFactJoinInputSide {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_multifact.py:70`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectCommonGrainStatus {
    /// `UNIQUE`
    Unique,
    /// `AMBIGUOUS`
    Ambiguous,
    /// `NONE`
    None,
    /// `UNKNOWN`
    Unknown,
    /// `CONFLICT`
    Conflict,
}
impl ProjectCommonGrainStatus {
    pub const ALL: &'static [Self] = &[
        Self::Unique,
        Self::Ambiguous,
        Self::None,
        Self::Unknown,
        Self::Conflict,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::Unique => "unique",
            Self::Ambiguous => "ambiguous",
            Self::None => "none",
            Self::Unknown => "unknown",
            Self::Conflict => "conflict",
        }
    }
}
impl PartialOrd for ProjectCommonGrainStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectCommonGrainStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_multifact.py:78`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectActualGrainAuthorityKind {
    /// `FACT_LOCALITY`
    FactLocality,
    /// `JOIN_LEFT_INPUT`
    JoinLeftInput,
    /// `JOIN_RIGHT_INPUT`
    JoinRightInput,
    /// `JOIN_SOURCE_SLICE`
    JoinSourceSlice,
    /// `JOIN_OUTPUT`
    JoinOutput,
}
impl ProjectActualGrainAuthorityKind {
    pub const ALL: &'static [Self] = &[
        Self::FactLocality,
        Self::JoinLeftInput,
        Self::JoinRightInput,
        Self::JoinSourceSlice,
        Self::JoinOutput,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::FactLocality => "fact_locality",
            Self::JoinLeftInput => "join_left_input",
            Self::JoinRightInput => "join_right_input",
            Self::JoinSourceSlice => "join_source_slice",
            Self::JoinOutput => "join_output",
        }
    }
}
impl PartialOrd for ProjectActualGrainAuthorityKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectActualGrainAuthorityKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_multifact.py:86`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectMultiFactStructuralAlignment {
    /// `EXACTLY_ALIGNED`
    ExactlyAligned,
    /// `STRUCTURALLY_ALIGNABLE`
    StructurallyAlignable,
    /// `REAGGREGATION_REQUIRED`
    ReaggregationRequired,
    /// `AMBIGUOUS_PATH`
    AmbiguousPath,
    /// `INSUFFICIENT_EVIDENCE`
    InsufficientEvidence,
    /// `INCOMPATIBLE`
    Incompatible,
}
impl ProjectMultiFactStructuralAlignment {
    pub const ALL: &'static [Self] = &[
        Self::ExactlyAligned,
        Self::StructurallyAlignable,
        Self::ReaggregationRequired,
        Self::AmbiguousPath,
        Self::InsufficientEvidence,
        Self::Incompatible,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::ExactlyAligned => "exactly_aligned",
            Self::StructurallyAlignable => "structurally_alignable",
            Self::ReaggregationRequired => "reaggregation_required",
            Self::AmbiguousPath => "ambiguous_path",
            Self::InsufficientEvidence => "insufficient_evidence",
            Self::Incompatible => "incompatible",
        }
    }
}
impl PartialOrd for ProjectMultiFactStructuralAlignment {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectMultiFactStructuralAlignment {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_multifact.py:95`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectMultiFactMultiplicityRisk {
    /// `FANOUT_RISK`
    FanoutRisk,
    /// `CROSS_FACT_MULTIPLICATION`
    CrossFactMultiplication,
}
impl ProjectMultiFactMultiplicityRisk {
    pub const ALL: &'static [Self] = &[Self::FanoutRisk, Self::CrossFactMultiplication];
    pub fn value(self) -> &'static str {
        match self {
            Self::FanoutRisk => "fanout_risk",
            Self::CrossFactMultiplication => "cross_fact_multiplication",
        }
    }
}
impl PartialOrd for ProjectMultiFactMultiplicityRisk {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectMultiFactMultiplicityRisk {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_multifact.py:100`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectMultiFactRequirement {
    /// `AGGREGATE_ALGEBRA_REQUIRED`
    AggregateAlgebraRequired,
}
impl ProjectMultiFactRequirement {
    pub const ALL: &'static [Self] = &[Self::AggregateAlgebraRequired];
    pub fn value(self) -> &'static str {
        match self {
            Self::AggregateAlgebraRequired => "aggregate_algebra_required",
        }
    }
}
impl PartialOrd for ProjectMultiFactRequirement {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectMultiFactRequirement {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_multifact.py:104`
pub use crate::_project::project_ir_relational_properties::ProjectIRGrainDirectionStatus as ProjectFactGrainDirectionStatus;

/// A Python `object` field kept only for `is` checks (grain evidence, authority evidence).
pub type Evidence = Arc<dyn std::any::Any + Send + Sync>;

/// Python `evidence is value`.
pub fn evidence_is<T: ?Sized>(evidence: &Evidence, value: &Arc<T>) -> bool {
    std::ptr::addr_eq(Arc::as_ptr(evidence), Arc::as_ptr(value))
}

/// Python `all(a is b for a, b in zip(actual, expected, strict=True))` with equal lengths.
pub fn _same_arcs<T: ?Sized>(actual: &[Arc<T>], expected: &[Arc<T>]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(item, retained)| Arc::ptr_eq(item, retained))
}

/// Python `a is b` on two aggregate result facts.
pub fn same_aggregate_result(
    a: &ProjectAnyAggregateResultFact,
    b: &ProjectAnyAggregateResultFact,
) -> bool {
    use ProjectAnyAggregateResultFact as R;
    match (a, b) {
        (R::ProjectAggregateResultFact(a), R::ProjectAggregateResultFact(b)) => Arc::ptr_eq(a, b),
        (
            R::ProjectAggregateCompositionResultFact(a),
            R::ProjectAggregateCompositionResultFact(b),
        ) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// Python `select_fact.aggregate_result_fact is outer`.
pub fn selects_result(
    select_fact: &ProjectModuleSelectFact,
    outer: &ProjectAnyAggregateResultFact,
) -> bool {
    select_fact
        .aggregate_result_fact
        .as_ref()
        .is_some_and(|item| same_aggregate_result(item, outer))
}

/// `outer.leaves if isinstance(outer, ProjectAggregateCompositionResultFact) else (outer,)`.
pub fn _leaves(outer: &ProjectAnyAggregateResultFact) -> Vec<AnalysisFact> {
    match outer {
        ProjectAnyAggregateResultFact::ProjectAggregateCompositionResultFact(composition) => {
            composition
                .leaves
                .iter()
                .cloned()
                .map(AnalysisFact::ProjectAggregateLeafFact)
                .collect()
        }
        ProjectAnyAggregateResultFact::ProjectAggregateResultFact(result) => {
            vec![AnalysisFact::ProjectAggregateResultFact(result.clone())]
        }
    }
}

/// Python `analysis.fact is leaf`.
pub fn same_analysis_fact(a: &AnalysisFact, b: &AnalysisFact) -> bool {
    match (a, b) {
        (
            AnalysisFact::ProjectAggregateResultFact(a),
            AnalysisFact::ProjectAggregateResultFact(b),
        ) => Arc::ptr_eq(a, b),
        (AnalysisFact::ProjectAggregateLeafFact(a), AnalysisFact::ProjectAggregateLeafFact(b)) => {
            Arc::ptr_eq(a, b)
        }
        _ => false,
    }
}

fn _relation_row(output: &Arc<ProjectIRRelationRowOutput>) -> ProjectIRRelationalRowOutput {
    ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(output.clone())
}

fn _option_is<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// py: `_project/project_multifact.py:107`
pub fn _same_object_index<K: std::hash::Hash + Eq, V>(
    supplied: &IndexMap<K, Vec<Arc<V>>>,
    expected: &IndexMap<K, Vec<Arc<V>>>,
) -> bool {
    supplied.keys().eq(expected.keys())
        && expected
            .iter()
            .all(|(key, values)| _same_arcs(&supplied[key], values))
}

/// py: `_project/project_multifact.py:122`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectAggregateFactIdentity {
    pub aggregate_node: Arc<ProjectIRPlanNodeRef>,
    pub aggregate_result_position: i64,
}
impl ProjectAggregateFactIdentity {
    /// py: line 126
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.aggregate_result_position < 0 {
            return Err(value_error(
                "Aggregate fact result position must be non-negative.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_multifact.py:136`
///
/// Actual aggregate leaves in source order, retaining their outer selection.
pub fn _aggregate_fact_primitives(
    context: &Arc<ProjectIRAggregateEvaluationContext>,
) -> Result<
    Vec<(
        ProjectAnyAggregateResultFact,
        Arc<ProjectAggregateExpressionAnalysis>,
    )>,
    PyError,
> {
    let analyses = &context.readiness.finalization.analyses;
    let mut result = Vec::new();
    for outer in &context.aggregate_results {
        let selected: Vec<_> = context
            .semantic_facts
            .select_facts
            .iter()
            .filter(|item| selects_result(item, outer))
            .collect();
        if selected.len() != 1 {
            return Err(value_error(
                "Aggregate primitive requires one exact outer selection.",
            ));
        }
        for leaf in _leaves(outer) {
            let matches: Vec<_> = analyses
                .iter()
                .filter(|analysis| {
                    same_analysis_fact(&analysis.fact, &leaf) && analysis.item == selected[0].item
                })
                .collect();
            if matches.len() != 1 {
                return Err(value_error(
                    "Aggregate primitive requires one exact leaf analysis.",
                ));
            }
            result.push((outer.clone(), matches[0].clone()));
        }
    }
    let inventory: Vec<_> = result
        .iter()
        .map(|(_, analysis)| analysis.clone())
        .collect();
    if !_same_arcs(&inventory, analyses) {
        return Err(value_error(
            "Aggregate primitive inventory must retain every actual leaf.",
        ));
    }
    Ok(result)
}

/// py: `_project/project_multifact.py:175`
#[derive(Clone)]
pub struct ProjectAggregateFactOccurrence {
    pub identity: Arc<ProjectAggregateFactIdentity>,
    pub context: Arc<ProjectIRAggregateEvaluationContext>,
    pub aggregate_result: ProjectAnyAggregateResultFact,
    pub aggregate: Arc<ProjectAggregateExpressionAnalysis>,
    pub select_fact: Arc<ProjectModuleSelectFact>,
    pub selected_output_ordinal: i64,
    pub stage_scalar_output: Arc<ProjectIROutputFieldOccurrence>,
    pub final_scalar_output: Arc<ProjectIRScalarFieldOutput>,
    pub input_row_properties: Arc<ProjectIROutputRelationalProperties>,
    pub result_row_properties: Arc<ProjectIROutputRelationalProperties>,
    pub home_relation_properties: Arc<ProjectIROutputRelationalProperties>,
    pub home_field: Arc<ProjectIROutputFieldOccurrence>,
    pub home_value_class: Arc<ProjectIROutputValueClass>,
    pub source_intrinsic_grain: Arc<ProjectIRProvidedIntrinsicGrain>,
    pub result_intrinsic_grain: Arc<ProjectIRProvidedIntrinsicGrain>,
}
impl ProjectAggregateFactOccurrence {
    /// py: line 204
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let position = self.identity.aggregate_result_position as usize;
        let primitives = _aggregate_fact_primitives(&self.context)?;
        if *self.identity.aggregate_node != *self.context.operator.node.r#ref
            || position >= primitives.len()
            || !same_aggregate_result(&primitives[position].0, &self.aggregate_result)
            || !Arc::ptr_eq(&primitives[position].1, &self.aggregate)
        {
            return Err(value_error(
                "Aggregate fact requires its exact context result.",
            ));
        }
        let select_matches: Vec<_> = self
            .context
            .semantic_facts
            .select_facts
            .iter()
            .filter(|item| selects_result(item, &self.aggregate_result))
            .collect();
        let Some(selected_field) = self.select_fact.field.as_ref().filter(|_| {
            select_matches.len() == 1
                && Arc::ptr_eq(select_matches[0], &self.select_fact)
                && self.selected_output_ordinal == self.select_fact.selected_output_ordinal
        }) else {
            return Err(value_error(
                "Aggregate fact requires one exact selected output.",
            ));
        };
        let ordinal = self.selected_output_ordinal;
        let stage_field =
            project_aggregate_stage_field(&self.result_row_properties, &self.select_fact);
        if !self
            .input_row_properties
            .output
            .is(&_relation_row(&self.context.input_row_output))
            || !self
                .result_row_properties
                .output
                .is(&_relation_row(&self.context.result_row_output))
            || !self
                .home_relation_properties
                .output
                .is(&_relation_row(&self.context.fragment.root_relation_output))
            || !self
                .stage_scalar_output
                .output
                .is(&_relation_row(&self.context.result_row_output))
            || !stage_field.is_some_and(|field| Arc::ptr_eq(&field, &self.stage_scalar_output))
            || !self
                .home_field
                .output
                .is(&self.home_relation_properties.output)
            || self.home_field.field_position != ordinal
            || !Arc::ptr_eq(&self.home_field.evidence, selected_field)
        {
            return Err(value_error(
                "Aggregate fact requires exact stage and home fields.",
            ));
        }
        let final_matches: Vec<_> = self
            .context
            .fragment
            .final_scalar_outputs
            .iter()
            .filter(|output| output.field.anchor.identity.field_position == ordinal)
            .collect();
        if final_matches.len() != 1
            || !Arc::ptr_eq(final_matches[0], &self.final_scalar_output)
            || !Arc::ptr_eq(
                &self.final_scalar_output.field.evidence,
                &self.home_field.evidence,
            )
            || Arc::ptr_eq(
                &self.final_scalar_output.occurrence,
                &self.stage_scalar_output.output.occurrence(),
            )
        {
            return Err(value_error(
                "Aggregate fact requires its exact final scalar export.",
            ));
        }
        let value_matches: Vec<_> = self
            .home_relation_properties
            .value_classes
            .iter()
            .filter(|value_class| {
                value_class
                    .members
                    .iter()
                    .any(|member| Arc::ptr_eq(member, &self.home_field))
            })
            .collect();
        if value_matches.len() != 1 || !Arc::ptr_eq(value_matches[0], &self.home_value_class) {
            return Err(value_error(
                "Aggregate fact requires one exact home value class.",
            ));
        }
        let home = &self.home_relation_properties.grain;
        if !Arc::ptr_eq(
            &self.source_intrinsic_grain,
            &self.input_row_properties.grain,
        ) || !Arc::ptr_eq(
            &self.result_intrinsic_grain,
            &self.result_row_properties.grain,
        ) || home.state != self.result_intrinsic_grain.state
            || home.active != self.result_intrinsic_grain.active
            || home.dependencies != self.result_intrinsic_grain.dependencies
        {
            return Err(value_error(
                "Aggregate fact requires exact source/result/home grain.",
            ));
        }
        Ok(())
    }
    /// py: line 277
    pub fn aggregate_result_position(&self) -> i64 {
        self.identity.aggregate_result_position
    }
}

/// py: `_project/project_multifact.py:282`
#[derive(Clone)]
pub struct ProjectFactContextualGrain {
    pub authority: Arc<ProjectIRProvidedIntrinsicGrain>,
    pub state: ProjectGrainBasisState,
    pub factors: Vec<ProjectGrainFactorIdentity>,
    pub evidence: Evidence,
}
impl ProjectFactContextualGrain {
    /// Construct and check (`__post_init__`).
    pub fn new(
        authority: Arc<ProjectIRProvidedIntrinsicGrain>,
        state: ProjectGrainBasisState,
        factors: Vec<ProjectGrainFactorIdentity>,
        evidence: Evidence,
    ) -> Result<Arc<Self>, PyError> {
        let value = Self {
            authority,
            state,
            factors,
            evidence,
        };
        value.__post_init__()?;
        Ok(Arc::new(value))
    }
    /// py: line 290
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !matches!(
            self.state,
            ProjectGrainBasisState::Factorized | ProjectGrainBasisState::Global
        ) {
            return Err(value_error(
                "Concrete contextual grain must be FACTORIZED or GLOBAL.",
            ));
        }
        let active = &self.authority.active;
        if self.factors.iter().any(|factor| !active.contains(factor)) {
            return Err(value_error(
                "Contextual factors require the exact active universe.",
            ));
        }
        if !self
            .factors
            .iter()
            .eq(active.iter().filter(|factor| self.factors.contains(factor)))
        {
            return Err(value_error(
                "Contextual factors must retain authority order.",
            ));
        }
        if (self.state == ProjectGrainBasisState::Global && !self.factors.is_empty())
            || (self.state == ProjectGrainBasisState::Factorized && self.factors.is_empty())
        {
            return Err(value_error(
                "Contextual grain state and active factors disagree.",
            ));
        }
        Ok(())
    }
}

fn _direction(proven: bool) -> ProjectFactGrainDirectionStatus {
    if proven {
        ProjectFactGrainDirectionStatus::Proven
    } else {
        ProjectFactGrainDirectionStatus::NotProven
    }
}

/// The comparison status both directions derive (py: the four-entry status table).
pub fn _comparison_status(
    left_to_right: ProjectFactGrainDirectionStatus,
    right_to_left: ProjectFactGrainDirectionStatus,
) -> ProjectIRGrainComparisonStatus {
    use ProjectFactGrainDirectionStatus::{NotProven, Proven};
    match (left_to_right, right_to_left) {
        (Proven, Proven) => ProjectIRGrainComparisonStatus::Equal,
        (Proven, NotProven) => ProjectIRGrainComparisonStatus::LeftFiner,
        (NotProven, Proven) => ProjectIRGrainComparisonStatus::RightFiner,
        (NotProven, NotProven) => ProjectIRGrainComparisonStatus::Incomparable,
    }
}

/// py: `_project/project_multifact.py:314`
#[derive(Clone)]
pub struct ProjectFactGrainDetermination {
    pub index: Arc<ProjectGrainDependencyIndex>,
    pub seed: Arc<ProjectGrainFactorSet>,
    pub requested: Arc<ProjectGrainFactorSet>,
    pub closure: Arc<ProjectGrainFactorSet>,
    pub status: ProjectIRGrainDirectionStatus,
}
impl ProjectFactGrainDetermination {
    /// py: line 321
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !(Arc::ptr_eq(&self.seed.universe, &self.requested.universe)
            && Arc::ptr_eq(&self.requested.universe, &self.closure.universe)
            && Arc::ptr_eq(&self.closure.universe, &self.index.universe))
        {
            return Err(value_error(
                "Grain determination requires one exact universe.",
            ));
        }
        let expected = grain_dependency_closure(&self.index, &self.seed)?;
        if self.closure.factors != expected.factors
            || self.closure.mask != expected.mask
            || !self.requested.matches_mask()
        {
            return Err(value_error(
                "Grain determination closure must replay exactly.",
            ));
        }
        if self.status != _direction(self.closure.mask.covers(&self.requested.mask)) {
            return Err(value_error(
                "Grain determination status must match its closure.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_multifact.py:343`
#[derive(Clone)]
pub struct ProjectFactGrainComparison {
    pub left: Arc<ProjectFactContextualGrain>,
    pub right: Arc<ProjectFactContextualGrain>,
    pub index: Arc<ProjectGrainDependencyIndex>,
    pub left_to_right: Arc<ProjectFactGrainDetermination>,
    pub right_to_left: Arc<ProjectFactGrainDetermination>,
    pub status: ProjectIRGrainComparisonStatus,
}
impl ProjectFactGrainComparison {
    /// py: line 351
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !Arc::ptr_eq(&self.left_to_right.index, &self.index)
            || !Arc::ptr_eq(&self.right_to_left.index, &self.index)
            || self.left_to_right.seed.factors != self.left.factors
            || self.left_to_right.requested.factors != self.right.factors
            || self.right_to_left.seed.factors != self.right.factors
            || self.right_to_left.requested.factors != self.left.factors
        {
            return Err(value_error(
                "Grain comparison requires two exact directions.",
            ));
        }
        if self.status != _comparison_status(self.left_to_right.status, self.right_to_left.status) {
            return Err(value_error(
                "Grain comparison must derive from both directions.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_multifact.py:384` (`eq=False`: identity)
pub struct ProjectCurrentMultiplicityExposure {
    pub join: Arc<ProjectCurrentBinaryJoin>,
    pub factor_additions: Vec<Arc<ProjectJoinGrainFactorIdentity>>,
}
impl PartialEq for ProjectCurrentMultiplicityExposure {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentMultiplicityExposure {}
impl std::hash::Hash for ProjectCurrentMultiplicityExposure {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentMultiplicityExposure {
    /// py: line 388
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.factor_additions.is_empty()
            || self.factor_additions.iter().any(|item| {
                !self
                    .join
                    .input_uses
                    .iter()
                    .any(|use_| item.introduction_use == use_.r#ref)
            })
        {
            return Err(value_error(
                "Current multiplicity exposure requires exact input factors.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_multifact.py:406`
#[derive(Clone)]
pub struct ProjectAggregateFactHomeLocality {
    pub fact: Arc<ProjectAggregateFactOccurrence>,
    pub home_relation_properties: Arc<ProjectIROutputRelationalProperties>,
    pub home_field: Arc<ProjectIROutputFieldOccurrence>,
    pub contextual_grain: Arc<ProjectFactContextualGrain>,
}
impl ProjectAggregateFactHomeLocality {
    /// py: line 414
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let grain = &self.fact.result_intrinsic_grain;
        if !Arc::ptr_eq(
            &self.home_relation_properties,
            &self.fact.home_relation_properties,
        ) || !Arc::ptr_eq(&self.home_field, &self.fact.home_field)
            || !Arc::ptr_eq(&self.contextual_grain.authority, grain)
            || self.contextual_grain.state != grain.state
            || self.contextual_grain.factors != grain.active
            || !evidence_is(&self.contextual_grain.evidence, &self.fact)
        {
            return Err(value_error(
                "Home locality requires exact fact result authority.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_multifact.py:428`
pub type ProjectAggregateFactLocality = Arc<ProjectAggregateFactHomeLocality>;

/// py: `_project/project_multifact.py:432` (`evidence` is `compare=False`)
#[derive(Clone)]
pub struct ProjectActualGrainAuthority {
    pub kind: ProjectActualGrainAuthorityKind,
    pub evidence: Vec<Evidence>,
}
py_eq!(ProjectActualGrainAuthority; hash; kind);
impl ProjectActualGrainAuthority {
    /// py: line 436
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.evidence.is_empty() {
            return Err(value_error(
                "Actual grain authority requires retained evidence.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_multifact.py:444`
#[derive(Clone)]
pub struct ProjectActualGrainCandidate {
    pub factors: Arc<ProjectGrainFactorSet>,
    pub authorities: Vec<Arc<ProjectActualGrainAuthority>>,
}
py_eq!(ProjectActualGrainCandidate; hash; factors, authorities);
impl ProjectActualGrainCandidate {
    /// py: line 448
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.authorities.is_empty() {
            return Err(value_error(
                "Actual grain candidate requires factors and authority.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_multifact.py:458`
#[derive(Clone)]
pub struct ProjectCommonGrainCandidateEvidence {
    pub candidate: Arc<ProjectActualGrainCandidate>,
    pub left_to_candidate: Arc<ProjectFactGrainDetermination>,
    pub right_to_candidate: Arc<ProjectFactGrainDetermination>,
}
impl ProjectCommonGrainCandidateEvidence {
    /// py: line 463
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !Arc::ptr_eq(&self.left_to_candidate.requested, &self.candidate.factors)
            || !Arc::ptr_eq(&self.right_to_candidate.requested, &self.candidate.factors)
            || self.left_to_candidate.status != ProjectFactGrainDirectionStatus::Proven
            || self.right_to_candidate.status != ProjectFactGrainDirectionStatus::Proven
        {
            return Err(value_error(
                "Common candidate must be reached by both facts.",
            ));
        }
        Ok(())
    }
}

fn _common_status(candidates: usize) -> ProjectCommonGrainStatus {
    match candidates {
        0 => ProjectCommonGrainStatus::None,
        1 => ProjectCommonGrainStatus::Unique,
        _ => ProjectCommonGrainStatus::Ambiguous,
    }
}

/// py: `_project/project_multifact.py:476`
#[derive(Clone)]
pub struct ProjectCommonGrainResult {
    pub status: ProjectCommonGrainStatus,
    pub actual_candidates: Vec<Arc<ProjectActualGrainCandidate>>,
    pub common_candidates: Vec<Arc<ProjectCommonGrainCandidateEvidence>>,
    pub candidates: Vec<Arc<ProjectCommonGrainCandidateEvidence>>,
}
impl ProjectCommonGrainResult {
    /// Construct and check (`__post_init__`).
    pub fn new(
        status: ProjectCommonGrainStatus,
        actual_candidates: Vec<Arc<ProjectActualGrainCandidate>>,
        common_candidates: Vec<Arc<ProjectCommonGrainCandidateEvidence>>,
        candidates: Vec<Arc<ProjectCommonGrainCandidateEvidence>>,
    ) -> Result<Arc<Self>, PyError> {
        let value = Self {
            status,
            actual_candidates,
            common_candidates,
            candidates,
        };
        value.__post_init__()?;
        Ok(Arc::new(value))
    }
    /// py: line 482
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let actual: HashSet<_> = self.actual_candidates.iter().map(Arc::as_ptr).collect();
        let common: HashSet<_> = self.common_candidates.iter().map(Arc::as_ptr).collect();
        if (self.common_candidates.iter())
            .any(|item| !actual.contains(&Arc::as_ptr(&item.candidate)))
            || (self.candidates.iter()).any(|item| !common.contains(&Arc::as_ptr(item)))
        {
            return Err(value_error(
                "Common grain candidates must retain actual authority.",
            ));
        }
        if !matches!(
            self.status,
            ProjectCommonGrainStatus::Unknown | ProjectCommonGrainStatus::Conflict
        ) && self.status != _common_status(self.candidates.len())
        {
            return Err(value_error(
                "Common grain status must match retained candidates.",
            ));
        }
        Ok(())
    }
    /// py: line 521
    pub fn candidate(&self) -> Option<Arc<ProjectActualGrainCandidate>> {
        (self.candidates.len() == 1).then(|| self.candidates[0].candidate.clone())
    }
}

/// The structural alignment and finer side two contextual grains prove (shared by
/// `_build_alignment` and `ProjectMultiFactAlignment.__post_init__`).
fn _structural<'a>(
    left: &'a ProjectAggregateFactLocality,
    right: &'a ProjectAggregateFactLocality,
    comparison: &ProjectFactGrainComparison,
    common: &ProjectCommonGrainResult,
) -> (
    ProjectMultiFactStructuralAlignment,
    Option<&'a ProjectAggregateFactLocality>,
) {
    use ProjectMultiFactStructuralAlignment as S;
    if left.contextual_grain.state == right.contextual_grain.state
        && left.contextual_grain.factors == right.contextual_grain.factors
    {
        return (S::ExactlyAligned, None);
    }
    match comparison.status {
        ProjectIRGrainComparisonStatus::Equal => (S::StructurallyAlignable, None),
        ProjectIRGrainComparisonStatus::LeftFiner => (S::ReaggregationRequired, Some(left)),
        ProjectIRGrainComparisonStatus::RightFiner => (S::ReaggregationRequired, Some(right)),
        _ if matches!(
            common.status,
            ProjectCommonGrainStatus::Unique | ProjectCommonGrainStatus::Ambiguous
        ) =>
        {
            (S::ReaggregationRequired, None)
        }
        _ => (S::Incompatible, None),
    }
}

/// py: `_project/project_multifact.py:526`
#[derive(Clone)]
pub struct ProjectMultiFactAlignment {
    pub left: ProjectAggregateFactLocality,
    pub right: ProjectAggregateFactLocality,
    pub structural: ProjectMultiFactStructuralAlignment,
    pub grain_comparison: Option<Arc<ProjectFactGrainComparison>>,
    pub common_grain: Arc<ProjectCommonGrainResult>,
    pub finer: Option<ProjectAggregateFactLocality>,
    pub multiplicity_risks: Vec<ProjectMultiFactMultiplicityRisk>,
    pub requirements: Vec<ProjectMultiFactRequirement>,
}
impl ProjectMultiFactAlignment {
    /// py: line 536
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectMultiFactStructuralAlignment as S;
        if Arc::ptr_eq(&self.left, &self.right) {
            return Err(value_error(
                "Multi-fact alignment requires two distinct localities.",
            ));
        }
        if self.multiplicity_risks.iter().collect::<HashSet<_>>().len()
            != self.multiplicity_risks.len()
        {
            return Err(value_error(
                "Multiplicity risks must be a distinct exact tuple.",
            ));
        }
        if self.requirements.iter().collect::<HashSet<_>>().len() != self.requirements.len() {
            return Err(value_error(
                "Alignment requirements must be a distinct exact tuple.",
            ));
        }
        if matches!(self.structural, S::AmbiguousPath | S::InsufficientEvidence) {
            if self.grain_comparison.is_some() || self.finer.is_some() {
                return Err(value_error(
                    "Non-comparable alignment cannot retain a winner.",
                ));
            }
        } else if self.structural != S::Incompatible && self.grain_comparison.is_none() {
            return Err(value_error(
                "Concrete structural alignment requires grain evidence.",
            ));
        }
        let algebra = self
            .requirements
            .contains(&ProjectMultiFactRequirement::AggregateAlgebraRequired);
        if self.structural == S::ReaggregationRequired && !algebra {
            return Err(value_error(
                "Reaggregation requires aggregate algebra authority.",
            ));
        }
        if !self.multiplicity_risks.is_empty() && !algebra {
            return Err(value_error(
                "Multiplicity risk requires aggregate algebra authority.",
            ));
        }
        if let Some(comparison) = &self.grain_comparison {
            if !Arc::ptr_eq(&comparison.left, &self.left.contextual_grain)
                || !Arc::ptr_eq(&comparison.right, &self.right.contextual_grain)
            {
                return Err(value_error(
                    "Alignment comparison must retain exact localities.",
                ));
            }
            let (expected_structural, expected_finer) =
                _structural(&self.left, &self.right, comparison, &self.common_grain);
            let finer_is = match (&self.finer, expected_finer) {
                (Some(actual), Some(expected)) => Arc::ptr_eq(actual, expected),
                (None, None) => true,
                _ => false,
            };
            if self.structural != expected_structural || !finer_is {
                return Err(value_error(
                    "Alignment structure must replay exact grain proof.",
                ));
            }
        }
        // Two home localities expose no JOIN multiplicity.
        if !self.multiplicity_risks.is_empty() {
            return Err(value_error(
                "Alignment risks must replay exact locality evidence.",
            ));
        }
        let expected_requirements = if self.structural == S::ReaggregationRequired {
            vec![ProjectMultiFactRequirement::AggregateAlgebraRequired]
        } else {
            Vec::new()
        };
        if self.requirements != expected_requirements {
            return Err(value_error(
                "Alignment requirements must derive independently.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_multifact.py:636`
#[derive(Clone)]
pub struct ProjectMultiFactNonConcreteRegionSubject {
    pub region: Arc<ProjectIRNonConcreteJoinRegion>,
    pub blockers: Vec<Arc<ProjectNonConcreteJoinUse>>,
    pub identifiable_facts: Vec<Arc<ProjectAggregateFactOccurrence>>,
    pub structural: ProjectMultiFactStructuralAlignment,
}
impl ProjectMultiFactNonConcreteRegionSubject {
    /// py: line 646
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use ProjectMultiFactStructuralAlignment as S;
        if !_same_arcs(&self.blockers, &self.region.blockers)
            || !matches!(self.structural, S::AmbiguousPath | S::InsufficientEvidence)
        {
            return Err(value_error(
                "Non-concrete multi-fact subject requires exact blockers.",
            ));
        }
        // No blocker is an ambiguous relationship path: no JOIN resolves one.
        if self.structural != S::InsufficientEvidence {
            return Err(value_error(
                "Non-concrete classification must retain exact cause.",
            ));
        }
        Ok(())
    }
}

type FactsBy<K> = IndexMap<Arc<K>, Vec<Arc<ProjectAggregateFactOccurrence>>>;

/// The context and home indexes of a fact catalog, in catalog order.
fn _fact_indexes(
    evaluation: &ProjectIREvaluationContextStage,
    facts: &[Arc<ProjectAggregateFactOccurrence>],
) -> (
    FactsBy<ProjectIRPlanNodeRef>,
    FactsBy<ProjectIROutputValueRef>,
) {
    let by_context = evaluation
        .aggregate_contexts
        .iter()
        .map(|context| {
            (
                context.operator.node.r#ref.clone(),
                facts
                    .iter()
                    .filter(|fact| Arc::ptr_eq(&fact.context, context))
                    .cloned()
                    .collect(),
            )
        })
        .collect();
    let mut by_home: FactsBy<ProjectIROutputValueRef> = IndexMap::new();
    for fact in facts {
        by_home
            .entry(
                fact.home_relation_properties
                    .output
                    .occurrence()
                    .r#ref
                    .clone(),
            )
            .or_default()
            .push(fact.clone());
    }
    (by_context, by_home)
}

/// The `i < j` same-context home locality pairs.
fn _home_pairs(
    facts: &[Arc<ProjectAggregateFactOccurrence>],
    home_localities: &[Arc<ProjectAggregateFactHomeLocality>],
) -> Vec<(usize, usize)> {
    (0..home_localities.len())
        .flat_map(|left| ((left + 1)..home_localities.len()).map(move |right| (left, right)))
        .filter(|(left, right)| Arc::ptr_eq(&facts[*left].context, &facts[*right].context))
        .collect()
}

/// py: `_project/project_multifact.py:666`
#[derive(Clone)]
pub struct ProjectMultiFactAnalysis {
    pub evaluation: Arc<ProjectIREvaluationContextStage>,
    pub base_relational: Arc<ProjectIRRelationalPropertyStage>,
    pub join_regions: Arc<ProjectIRJoinRegionStage>,
    pub facts: Vec<Arc<ProjectAggregateFactOccurrence>>,
    pub home_localities: Vec<Arc<ProjectAggregateFactHomeLocality>>,
    pub non_concrete_regions: Vec<Arc<ProjectMultiFactNonConcreteRegionSubject>>,
    pub home_alignments: Vec<Arc<ProjectMultiFactAlignment>>,
    pub facts_by_context: FactsBy<ProjectIRPlanNodeRef>,
    pub facts_by_home_output: FactsBy<ProjectIROutputValueRef>,
}
impl ProjectMultiFactAnalysis {
    /// py: line 687
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !_shared_roots(&self.evaluation, &self.base_relational, &self.join_regions) {
            return Err(value_error(
                "Multi-fact analysis requires exact shared roots.",
            ));
        }
        let mut expected_fact_roots = Vec::new();
        for context in &self.evaluation.aggregate_contexts {
            for (position, (result, aggregate)) in
                _aggregate_fact_primitives(context)?.into_iter().enumerate()
            {
                expected_fact_roots.push((context.clone(), position as i64, result, aggregate));
            }
        }
        if self.facts.len() != expected_fact_roots.len()
            || self.facts.iter().zip(&expected_fact_roots).any(
                |(fact, (context, position, result, aggregate))| {
                    !Arc::ptr_eq(&fact.context, context)
                        || fact.aggregate_result_position() != *position
                        || !same_aggregate_result(&fact.aggregate_result, result)
                        || !Arc::ptr_eq(&fact.aggregate, aggregate)
                },
            )
        {
            return Err(value_error(
                "Aggregate fact catalog must cover every result once.",
            ));
        }
        if self.home_localities.len() != self.facts.len()
            || self
                .home_localities
                .iter()
                .zip(&self.facts)
                .any(|(locality, fact)| !Arc::ptr_eq(&locality.fact, fact))
        {
            return Err(value_error(
                "Every aggregate fact requires one home locality.",
            ));
        }
        // Every JOIN region is non-concrete: no authored JOIN joins by itself.
        let regions: Vec<_> = self
            .non_concrete_regions
            .iter()
            .map(|item| item.region.clone())
            .collect();
        if !_same_arcs(&regions, &self.join_regions.regions) {
            return Err(value_error(
                "Multi-fact analysis must retain every JOIN region.",
            ));
        }
        let pairs = _home_pairs(&self.facts, &self.home_localities);
        if self.home_alignments.len() != pairs.len()
            || self
                .home_alignments
                .iter()
                .zip(&pairs)
                .any(|(alignment, (left, right))| {
                    !Arc::ptr_eq(&alignment.left, &self.home_localities[*left])
                        || !Arc::ptr_eq(&alignment.right, &self.home_localities[*right])
                })
        {
            return Err(value_error(
                "Home alignments must retain deterministic i < j order.",
            ));
        }
        let (by_context, by_home) = _fact_indexes(&self.evaluation, &self.facts);
        if !_same_object_index(&self.facts_by_context, &by_context) {
            return Err(value_error(
                "Multi-fact context facts index must be complete.",
            ));
        }
        if !_same_object_index(&self.facts_by_home_output, &by_home) {
            return Err(value_error("Multi-fact home facts index must be complete."));
        }
        Ok(())
    }
}

/// The exact shared roots every Phase-62 construction requires.
fn _shared_roots(
    evaluation: &Arc<ProjectIREvaluationContextStage>,
    base_relational: &Arc<ProjectIRRelationalPropertyStage>,
    join_regions: &Arc<ProjectIRJoinRegionStage>,
) -> bool {
    Arc::ptr_eq(&base_relational.origins.evaluation, evaluation)
        && Arc::ptr_eq(&join_regions.base_plan, &evaluation.project_plan)
        && Arc::ptr_eq(&join_regions.base_relational, base_relational)
}

type PropertiesByOutput =
    IndexMap<Arc<ProjectIROutputValueRef>, Arc<ProjectIROutputRelationalProperties>>;

/// py: `_project/project_multifact.py:768`
pub fn _properties_for_output(
    properties: &PropertiesByOutput,
    output: &Arc<ProjectIRRelationRowOutput>,
) -> Result<Arc<ProjectIROutputRelationalProperties>, PyError> {
    Ok(match properties.get(&output.occurrence.r#ref) {
        Some(item) if item.output.is(&_relation_row(output)) => item.clone(),
        _ => {
            return Err(value_error(
                "Aggregate fact output requires one relational property.",
            ));
        }
    })
}

/// py: `_project/project_multifact.py:778`
///
/// The one aggregate-stage field of a selected aggregate, or None. The stage row is the
/// pre-window result, so a selected window before the aggregate shifts its final ordinal
/// but not its stage field.
pub fn project_aggregate_stage_field(
    properties: &Arc<ProjectIROutputRelationalProperties>,
    select_fact: &Arc<ProjectModuleSelectFact>,
) -> Option<Arc<ProjectIROutputFieldOccurrence>> {
    let field = select_fact.field.as_ref()?;
    let matches: Vec<_> = properties
        .fields
        .iter()
        .filter(|item| Arc::ptr_eq(&item.evidence, field))
        .collect();
    (matches.len() == 1).then(|| matches[0].clone())
}

/// py: `_project/project_multifact.py:794`
pub fn _build_fact(
    base_properties: &PropertiesByOutput,
    context: &Arc<ProjectIRAggregateEvaluationContext>,
    aggregate_result_position: i64,
    aggregate_result: &ProjectAnyAggregateResultFact,
    aggregate: &Arc<ProjectAggregateExpressionAnalysis>,
) -> Result<Arc<ProjectAggregateFactOccurrence>, PyError> {
    let select_matches: Vec<_> = context
        .semantic_facts
        .select_facts
        .iter()
        .filter(|item| selects_result(item, aggregate_result))
        .collect();
    if select_matches.len() != 1 || select_matches[0].field.is_none() {
        return Err(value_error(
            "Aggregate result requires one exact selected field.",
        ));
    }
    let select_fact = select_matches[0].clone();
    let ordinal = select_fact.selected_output_ordinal;
    let input_properties = _properties_for_output(base_properties, &context.input_row_output)?;
    let result_properties = _properties_for_output(base_properties, &context.result_row_output)?;
    let home_properties =
        _properties_for_output(base_properties, &context.fragment.root_relation_output)?;
    let stage_scalar = project_aggregate_stage_field(&result_properties, &select_fact);
    let (Some(stage_scalar), Some(home_field)) = (
        stage_scalar,
        home_properties.fields.get(ordinal as usize).cloned(),
    ) else {
        return Err(value_error(
            "Aggregate selected ordinal is outside exact row authority.",
        ));
    };
    let final_matches: Vec<_> = context
        .fragment
        .final_scalar_outputs
        .iter()
        .filter(|output| output.field.anchor.identity.field_position == ordinal)
        .collect();
    let value_matches: Vec<_> = home_properties
        .value_classes
        .iter()
        .filter(|value_class| {
            value_class
                .members
                .iter()
                .any(|member| Arc::ptr_eq(member, &home_field))
        })
        .collect();
    if final_matches.len() != 1 || value_matches.len() != 1 {
        return Err(value_error(
            "Aggregate fact requires exact final field/value authority.",
        ));
    }
    let home_value_class = value_matches[0].clone();
    let identity = ProjectAggregateFactIdentity {
        aggregate_node: context.operator.node.r#ref.clone(),
        aggregate_result_position,
    };
    identity.__post_init__()?;
    let fact = ProjectAggregateFactOccurrence {
        identity: Arc::new(identity),
        context: context.clone(),
        aggregate_result: aggregate_result.clone(),
        aggregate: aggregate.clone(),
        select_fact,
        selected_output_ordinal: ordinal,
        stage_scalar_output: stage_scalar,
        final_scalar_output: final_matches[0].clone(),
        source_intrinsic_grain: input_properties.grain.clone(),
        result_intrinsic_grain: result_properties.grain.clone(),
        input_row_properties: input_properties,
        result_row_properties: result_properties,
        home_relation_properties: home_properties,
        home_field,
        home_value_class,
    };
    fact.__post_init__()?;
    Ok(Arc::new(fact))
}

/// py: `_project/project_multifact.py:858`
pub fn _grain_index(
    authority: &Arc<ProjectIRProvidedIntrinsicGrain>,
) -> Result<Arc<ProjectGrainDependencyIndex>, PyError> {
    let universe = ProjectGrainFactorUniverse::new(authority.factors.clone())?;
    _compile_grain_dependency_index(&universe, &authority.dependencies)
}

/// py: `_project/project_multifact.py:865`
pub fn _factor_set(
    index: &Arc<ProjectGrainDependencyIndex>,
    factors: &[ProjectGrainFactorIdentity],
) -> Result<Arc<ProjectGrainFactorSet>, PyError> {
    let mask = _factor_mask(&index.positions, factors)
        .map_err(|_| value_error("Fact grain factors require the exact comparison universe."))?;
    Ok(ProjectGrainFactorSet::selected(&index.universe, mask))
}

/// py: `_project/project_multifact.py:880`
pub fn _determine(
    index: &Arc<ProjectGrainDependencyIndex>,
    seed: &Arc<ProjectGrainFactorSet>,
    requested: &Arc<ProjectGrainFactorSet>,
) -> Result<Arc<ProjectFactGrainDetermination>, PyError> {
    if !Arc::ptr_eq(&seed.universe, &index.universe)
        || !Arc::ptr_eq(&requested.universe, &index.universe)
    {
        return Err(value_error("Grain determination requires one exact index."));
    }
    let closure = grain_dependency_closure(index, seed)?;
    let status = _direction(closure.mask.covers(&requested.mask));
    let value = ProjectFactGrainDetermination {
        index: index.clone(),
        seed: seed.clone(),
        requested: requested.clone(),
        closure,
        status,
    };
    value.__post_init__()?;
    Ok(Arc::new(value))
}

/// py: `_project/project_multifact.py:902`
pub fn _compare_grains(
    index: &Arc<ProjectGrainDependencyIndex>,
    left: &Arc<ProjectFactContextualGrain>,
    right: &Arc<ProjectFactContextualGrain>,
) -> Result<Arc<ProjectFactGrainComparison>, PyError> {
    let left_set = _factor_set(index, &left.factors)?;
    let right_set = _factor_set(index, &right.factors)?;
    let left_to_right = _determine(index, &left_set, &right_set)?;
    let right_to_left = _determine(index, &right_set, &left_set)?;
    _comparison(index, left, right, left_to_right, right_to_left)
}

fn _comparison(
    index: &Arc<ProjectGrainDependencyIndex>,
    left: &Arc<ProjectFactContextualGrain>,
    right: &Arc<ProjectFactContextualGrain>,
    left_to_right: Arc<ProjectFactGrainDetermination>,
    right_to_left: Arc<ProjectFactGrainDetermination>,
) -> Result<Arc<ProjectFactGrainComparison>, PyError> {
    let value = ProjectFactGrainComparison {
        left: left.clone(),
        right: right.clone(),
        index: index.clone(),
        status: _comparison_status(left_to_right.status, right_to_left.status),
        left_to_right,
        right_to_left,
    };
    value.__post_init__()?;
    Ok(Arc::new(value))
}

/// py: `_project/project_multifact.py:939`
pub fn _home_locality(
    fact: &Arc<ProjectAggregateFactOccurrence>,
) -> Result<Arc<ProjectAggregateFactHomeLocality>, PyError> {
    let grain = &fact.result_intrinsic_grain;
    let contextual = ProjectFactContextualGrain::new(
        grain.clone(),
        grain.state,
        grain.active.clone(),
        fact.clone(),
    )?;
    let value = ProjectAggregateFactHomeLocality {
        fact: fact.clone(),
        home_relation_properties: fact.home_relation_properties.clone(),
        home_field: fact.home_field.clone(),
        contextual_grain: contextual,
    };
    value.__post_init__()?;
    Ok(Arc::new(value))
}

/// Python `id(factor)`: the factor object's address.
pub fn _factor_id(factor: &ProjectGrainFactorIdentity) -> *const () {
    use ProjectGrainFactorIdentity as G;
    match factor {
        G::ProjectSourceGrainFactorIdentity(item) => Arc::as_ptr(item).cast(),
        G::ProjectGroupedGrainFactorIdentity(item) => Arc::as_ptr(item).cast(),
        G::ProjectDistinctGrainFactorIdentity(item) => Arc::as_ptr(item).cast(),
        G::ProjectSetGrainFactorIdentity(item) => Arc::as_ptr(item).cast(),
        G::ProjectRelationGrainFactorIdentity(item) => Arc::as_ptr(item).cast(),
        G::ProjectJoinGrainFactorIdentity(item) => Arc::as_ptr(item).cast(),
        G::CompiledGrainFactorIdentity(item) => Arc::as_ptr(item).cast(),
    }
}

/// `factor.source_factor` of a JOIN factor (`_is_join_factor`).
fn _source_factor(factor: &ProjectGrainFactorIdentity) -> Option<ProjectGrainFactorIdentity> {
    use ProjectGrainFactorIdentity as G;
    match factor {
        G::ProjectJoinGrainFactorIdentity(item) => item
            .source_factor
            .clone()
            .map(G::ProjectJoinGrainFactorIdentity),
        G::CompiledGrainFactorIdentity(item) => item
            .source_factor
            .clone()
            .map(G::CompiledGrainFactorIdentity),
        _ => None,
    }
}

/// `factor.base` of a JOIN factor, as a factor identity.
pub fn _base_identity(factor: &ProjectGrainFactorIdentity) -> ProjectGrainFactorIdentity {
    match _base_factor(factor) {
        BaseFactor::ProjectBaseGrainFactorIdentity(base) => base.identity(),
        BaseFactor::CompiledGrainFactorIdentity(base) => {
            ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(base)
        }
    }
}

/// `introduction_use.ref` of a current or compiled JOIN input use.
fn _use_ref(introduction_use: &IntroductionUse) -> JoinUseRef {
    match introduction_use {
        IntroductionUse::ProjectIRJoinInputUseOccurrence(item) => {
            JoinUseRef::Project(item.r#ref.clone())
        }
        IntroductionUse::CompiledGrainUse(item) => JoinUseRef::Compiled(item.r#ref.clone()),
    }
}

/// py: `_project/project_multifact.py:956`
pub fn _localized_input_factors(
    grain: &Arc<ProjectIRProvidedIntrinsicGrain>,
    introduction_use: &IntroductionUse,
    final_grain: &Arc<ProjectIRProvidedIntrinsicGrain>,
) -> Result<Vec<ProjectGrainFactorIdentity>, PyError> {
    try_localized_input_factors(grain, introduction_use, final_grain)
        .ok_or_else(|| value_error("JOIN input grain requires one exact contextual factor."))
}

/// `_localized_input_factors`, `None` where Python raises its `ValueError` (which
/// `project_completed_semantics._fanout_clause` catches).
#[allow(clippy::mutable_key_type)] // identities hash by value; no lock is read
pub fn try_localized_input_factors(
    grain: &Arc<ProjectIRProvidedIntrinsicGrain>,
    introduction_use: &IntroductionUse,
    final_grain: &Arc<ProjectIRProvidedIntrinsicGrain>,
) -> Option<Vec<ProjectGrainFactorIdentity>> {
    let carried_join_output = match &grain.output {
        ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(_) => true,
        ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(output) => {
            output.compiled_node_kind().as_deref() == Some("join")
        }
        ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(_) => false,
    };
    let use_ref = _use_ref(introduction_use);
    // Index each final factor once by its value, its base and every source occurrence it
    // retains, so a grain of F factors costs O(F * depth) rather than O(F^2 * depth); the
    // exact predicate below still decides each indexed candidate, in final-grain order.
    let wanted: HashSet<*const ()> = grain.active.iter().map(_factor_id).collect();
    let mut by_value: HashMap<ProjectGrainFactorIdentity, Vec<usize>> = HashMap::new();
    let mut by_source: HashMap<*const (), Vec<usize>> = HashMap::new();
    for (position, retained) in final_grain.active.iter().enumerate() {
        by_value.entry(retained.clone()).or_default().push(position);
        if _is_join_factor(retained) {
            by_value
                .entry(_base_identity(retained))
                .or_default()
                .push(position);
            let mut source = _source_factor(retained);
            while let Some(item) = source {
                if wanted.contains(&_factor_id(&item)) {
                    by_source
                        .entry(_factor_id(&item))
                        .or_default()
                        .push(position);
                }
                source = if _is_join_factor(&item) {
                    _source_factor(&item)
                } else {
                    None
                };
            }
        }
    }
    let mut localized = Vec::new();
    for factor in &grain.active {
        let positions: BTreeSet<usize> = by_value
            .get(factor)
            .into_iter()
            .chain(by_source.get(&_factor_id(factor)))
            .flatten()
            .copied()
            .collect();
        let retains_source = |retained: &ProjectGrainFactorIdentity| {
            let mut source = _source_factor(retained);
            while let Some(item) = source.as_ref().filter(|item| _is_join_factor(item)) {
                if _factor_id(item) == _factor_id(factor) {
                    return true;
                }
                source = _source_factor(item);
            }
            source.is_some_and(|item| _factor_id(&item) == _factor_id(factor))
        };
        let factor_is_join = _is_join_factor(factor);
        let matches: Vec<_> = positions
            .into_iter()
            .map(|position| &final_grain.active[position])
            .filter(|retained| {
                (factor_is_join && *retained == factor)
                    || (_is_join_factor(retained)
                        && retains_source(retained)
                        && _introduction_use(retained)
                            == if carried_join_output && factor_is_join {
                                _introduction_use(factor)
                            } else {
                                use_ref.clone()
                            })
                    || (!factor_is_join
                        && _is_join_factor(retained)
                        && _base_identity(retained) == *factor
                        && _introduction_use(retained) == use_ref)
            })
            .collect();
        if matches.len() != 1 {
            return None;
        }
        localized.push(matches[0].clone());
    }
    Some(localized)
}

/// py: `_project/project_multifact.py:1033`
pub fn _add_actual_candidate(
    candidates: &mut Vec<Arc<ProjectActualGrainCandidate>>,
    index: &Arc<ProjectGrainDependencyIndex>,
    kind: ProjectActualGrainAuthorityKind,
    evidence: Vec<Evidence>,
    factors: &[ProjectGrainFactorIdentity],
    allow_empty: bool,
) -> Result<(), PyError> {
    if factors.is_empty() && !allow_empty {
        return Ok(());
    }
    let factor_set = _factor_set(index, factors)?;
    let authority = ProjectActualGrainAuthority { kind, evidence };
    authority.__post_init__()?;
    let authority = Arc::new(authority);
    let existing = candidates
        .iter()
        .position(|candidate| candidate.factors.factors == factor_set.factors);
    let candidate = match existing {
        None => ProjectActualGrainCandidate {
            factors: factor_set,
            authorities: vec![authority],
        },
        Some(position) => {
            let existing = &candidates[position];
            let mut authorities = existing.authorities.clone();
            authorities.push(authority);
            ProjectActualGrainCandidate {
                factors: existing.factors.clone(),
                authorities,
            }
        }
    };
    candidate.__post_init__()?;
    match existing {
        None => candidates.push(Arc::new(candidate)),
        Some(position) => candidates[position] = Arc::new(candidate),
    }
    Ok(())
}

/// One current candidate ground: `(kind, evidence, factors, allow_empty)`.
pub type ProjectCurrentCandidateGround = (
    ProjectActualGrainAuthorityKind,
    Vec<Evidence>,
    Vec<ProjectGrainFactorIdentity>,
    bool,
);

/// py: `_project/project_multifact.py:1069`
///
/// Every current input/output authority in JOIN order, before factor grouping.
pub fn current_candidate_grounds(
    region: &Arc<ProjectCurrentJoinRegion>,
) -> Result<Vec<ProjectCurrentCandidateGround>, PyError> {
    let grain = &region.final_properties.relational.grain;
    if region.joins.len() != region.join_properties.len() {
        return Err(value_error("Every JOIN requires its properties."));
    }
    let mut grounds = Vec::new();
    for (join_position, (join, join_properties)) in
        region.joins.iter().zip(&region.join_properties).enumerate()
    {
        if join.input_uses.len() != 2 {
            return Err(value_error("Current grain requires both JOIN inputs."));
        }
        for (position, kind, properties) in [
            (
                0,
                ProjectActualGrainAuthorityKind::JoinLeftInput,
                &join.left_input,
            ),
            (
                1,
                ProjectActualGrainAuthorityKind::JoinRightInput,
                &join.right_input,
            ),
        ] {
            if (position == 1
                && matches!(join.kind, AuthoredJoinKind::Semi | AuthoredJoinKind::Anti))
                || properties.grain.state == ProjectGrainBasisState::Unknown
            {
                continue;
            }
            let introduction = &join.input_uses[position];
            let factors = _localized_input_factors(
                &properties.grain,
                &IntroductionUse::ProjectIRJoinInputUseOccurrence(introduction.clone()),
                grain,
            )?;
            grounds.push((
                kind,
                vec![
                    join.clone() as Evidence,
                    introduction.clone() as Evidence,
                    properties.grain.clone() as Evidence,
                ],
                factors,
                properties.grain.state == ProjectGrainBasisState::Global,
            ));
        }
        let current = &join_properties.relational.grain;
        if current.state == ProjectGrainBasisState::Unknown {
            continue;
        }
        let current_factors = if Arc::ptr_eq(current, grain) {
            current.active.clone()
        } else {
            _localized_input_factors(
                current,
                &IntroductionUse::ProjectIRJoinInputUseOccurrence(
                    region
                        .joins
                        .get(join_position + 1)
                        .and_then(|next| next.input_uses.first())
                        .ok_or_else(|| {
                            value_error("Intermediate JOIN grain requires the next input.")
                        })?
                        .clone(),
                ),
                grain,
            )?
        };
        grounds.push((
            ProjectActualGrainAuthorityKind::JoinOutput,
            vec![join.clone() as Evidence, current.clone() as Evidence],
            current_factors,
            current.state == ProjectGrainBasisState::Global,
        ));
    }
    Ok(grounds)
}

/// py: `_project/project_multifact.py:1132` (`eq=False`: identity)
///
/// Current row-grain evidence for the existing tail safety consumers only.
pub struct ProjectCurrentMultiFactRegion {
    pub region: Arc<ProjectCurrentJoinRegion>,
    pub final_properties: Arc<ProjectCurrentJoinProperties>,
    evidence: std::sync::OnceLock<Result<ProjectCurrentGrainEvidence, PyError>>,
    pub orphans: RegionOrphans,
}

/// What the JOINs of one region say by themselves, worked out once for all aggregates over them: the
/// inputs that are NULL beside a row without a match, and the factors of each side in the final
/// grain.
#[derive(Default)]
pub struct RegionOrphans {
    pub rows: OrphanRows,
    factors: Mutex<HashMap<JoinSide, Option<Vec<ProjectGrainFactorIdentity>>>>,
}

impl RegionOrphans {
    /// The factors of `side`, as `find` gives them.
    ///
    /// # Errors
    /// Those of `find`.
    pub fn factors(
        &self,
        side: JoinSide,
        find: impl FnOnce() -> Result<Option<Vec<ProjectGrainFactorIdentity>>, PyError>,
    ) -> Result<Option<Vec<ProjectGrainFactorIdentity>>, PyError> {
        let known = || self.factors.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(factors) = known().get(&side) {
            return Ok(factors.clone());
        }
        let factors = find()?;
        known().insert(side, factors.clone());
        Ok(factors)
    }
}

pub struct ProjectCurrentGrainEvidence {
    pub grain_index: Arc<ProjectGrainDependencyIndex>,
    pub actual_candidates: Vec<Arc<ProjectActualGrainCandidate>>,
}
impl PartialEq for ProjectCurrentMultiFactRegion {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectCurrentMultiFactRegion {}
impl std::hash::Hash for ProjectCurrentMultiFactRegion {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectCurrentMultiFactRegion {
    pub fn new(region: Arc<ProjectCurrentJoinRegion>) -> Self {
        Self {
            final_properties: region.final_properties.clone(),
            region,
            evidence: Default::default(),
            orphans: RegionOrphans::default(),
        }
    }

    // Neither comparison nor localization is needed to check a plain projection.
    pub fn evidence(&self) -> Result<&ProjectCurrentGrainEvidence, PyError> {
        self.evidence
            .get_or_init(|| {
                let index = _grain_index(&self.final_properties.relational.grain)?;
                let mut candidates = Vec::new();
                for (kind, evidence, factors, allow_empty) in
                    current_candidate_grounds(&self.region)?
                {
                    _add_actual_candidate(
                        &mut candidates,
                        &index,
                        kind,
                        evidence,
                        &factors,
                        allow_empty,
                    )?;
                }
                Ok(ProjectCurrentGrainEvidence {
                    grain_index: index,
                    actual_candidates: candidates,
                })
            })
            .as_ref()
            .map_err(Clone::clone)
    }
}

/// For each candidate, what each seed proves of it.
type Determinations = Vec<Vec<Arc<ProjectFactGrainDetermination>>>;

/// py: `_project/project_multifact.py:1163`
fn _candidate_determinations(
    index: &Arc<ProjectGrainDependencyIndex>,
    seeds: &[Arc<ProjectGrainFactorSet>],
    candidates: &[Arc<ProjectActualGrainCandidate>],
) -> Result<Determinations, PyError> {
    if candidates.iter().collect::<HashSet<_>>().len() != candidates.len() {
        return Err(value_error(
            "Candidate determinations require distinct candidates.",
        ));
    }
    candidates
        .iter()
        .map(|candidate| {
            seeds
                .iter()
                .map(|seed| _determine(index, seed, &candidate.factors))
                .collect()
        })
        .collect()
}

/// py: `_project/project_multifact.py:1179` (Python's unbounded `int` masks are [`Mask`]s).
pub fn _candidate_dominator_masks(
    index: &Arc<ProjectGrainDependencyIndex>,
    candidates: &[Arc<ProjectActualGrainCandidate>],
) -> Result<Vec<Mask>, PyError> {
    let closures = candidates
        .iter()
        .map(|source| grain_dependency_closure(index, &source.factors))
        .collect::<Result<Vec<_>, _>>()?;
    let reaches = |source: usize, target: usize| {
        (closures[source].mask).covers(&candidates[target].factors.mask)
    };
    Ok((0..candidates.len())
        .map(|candidate| {
            (0..candidates.len())
                .filter(|&other| reaches(other, candidate) && !reaches(candidate, other))
                .collect()
        })
        .collect())
}

/// The class of each grain, one for all grains with the same factors, and the factors of each class.
///
/// # Errors
/// A factor of a grain is outside the index.
pub fn grain_classes<'a>(
    index: &Arc<ProjectGrainDependencyIndex>,
    grains: impl Iterator<Item = &'a Arc<ProjectFactContextualGrain>>,
) -> Result<(Vec<usize>, Vec<Arc<ProjectGrainFactorSet>>), PyError> {
    let (mut classes, mut factors) = (Vec::new(), Vec::new());
    let mut known: HashMap<Mask, usize> = HashMap::new();
    for grain in grains {
        let set = _factor_set(index, &grain.factors)?;
        let class = *known.entry(set.mask.clone()).or_insert(factors.len());
        if class == factors.len() {
            factors.push(set);
        }
        classes.push(class);
    }
    Ok((classes, factors))
}

/// What some contextual grains of one region prove about each other. A comparison and a common grain
/// rest on the factors of the two grains alone, so grains with the same factors, as the aggregates
/// of an admitted query have, are one class and share one proof.
pub struct GrainPairs {
    index: Arc<ProjectGrainDependencyIndex>,
    candidates: Vec<Arc<ProjectActualGrainCandidate>>,
    classes: Vec<usize>,
    factors: Vec<Arc<ProjectGrainFactorSet>>,
    determinations: Determinations,
    dominators: Vec<Mask>,
    directions: HashMap<(usize, usize), Arc<ProjectFactGrainDetermination>>,
    common: HashMap<(usize, usize), Arc<ProjectCommonGrainResult>>,
}

impl GrainPairs {
    /// # Errors
    /// A factor of a grain is outside the index.
    pub fn new<'a>(
        index: &Arc<ProjectGrainDependencyIndex>,
        candidates: &[Arc<ProjectActualGrainCandidate>],
        grains: impl Iterator<Item = &'a Arc<ProjectFactContextualGrain>>,
    ) -> Result<Self, PyError> {
        let (classes, factors) = grain_classes(index, grains)?;
        // One grain has no pair to prove.
        let candidates = if classes.len() < 2 { &[] } else { candidates };
        Ok(Self {
            index: index.clone(),
            candidates: candidates.to_vec(),
            determinations: _candidate_determinations(index, &factors, candidates)?,
            dominators: _candidate_dominator_masks(index, candidates)?,
            classes,
            factors,
            directions: HashMap::new(),
            common: HashMap::new(),
        })
    }

    fn direction(
        &mut self,
        seed: usize,
        requested: usize,
    ) -> Result<Arc<ProjectFactGrainDetermination>, PyError> {
        if let Some(known) = self.directions.get(&(seed, requested)) {
            return Ok(known.clone());
        }
        let direction = _determine(&self.index, &self.factors[seed], &self.factors[requested])?;
        (self.directions).insert((seed, requested), direction.clone());
        Ok(direction)
    }

    /// The comparison of the grains at two positions, `left` and `right`.
    ///
    /// # Errors
    /// A grain is not the one at its position.
    pub fn comparison(
        &mut self,
        (left_position, left): (usize, &Arc<ProjectFactContextualGrain>),
        (right_position, right): (usize, &Arc<ProjectFactContextualGrain>),
    ) -> Result<Arc<ProjectFactGrainComparison>, PyError> {
        let classes = (self.classes[left_position], self.classes[right_position]);
        let left_to_right = self.direction(classes.0, classes.1)?;
        let right_to_left = self.direction(classes.1, classes.0)?;
        _comparison(&self.index, left, right, left_to_right, right_to_left)
    }

    /// The common grain of the grains at two positions.
    ///
    /// # Errors
    /// The candidates are not the index's.
    pub fn common(
        &mut self,
        left: usize,
        right: usize,
    ) -> Result<Arc<ProjectCommonGrainResult>, PyError> {
        let classes = (self.classes[left], self.classes[right]);
        if let Some(known) = self.common.get(&classes) {
            return Ok(known.clone());
        }
        let common = _indexed_common_grain(
            &self.candidates,
            &self.determinations,
            &self.dominators,
            classes.0,
            classes.1,
        )?;
        self.common.insert(classes, common.clone());
        Ok(common)
    }
}

/// py: `_project/project_multifact.py:1202`
pub fn _indexed_common_grain(
    actual_candidates: &[Arc<ProjectActualGrainCandidate>],
    determinations: &Determinations,
    dominator_masks: &[Mask],
    left_position: usize,
    right_position: usize,
) -> Result<Arc<ProjectCommonGrainResult>, PyError> {
    if actual_candidates.len() != dominator_masks.len()
        || actual_candidates.len() != determinations.len()
    {
        return Err(value_error(
            "Common grain requires one index entry per candidate.",
        ));
    }
    let mut common = Vec::new();
    let mut common_positions = Vec::new();
    let mut common_mask = Mask::default();
    for (candidate_position, candidate) in actual_candidates.iter().enumerate() {
        let items = &determinations[candidate_position];
        let (left_to_candidate, right_to_candidate) = (items.get(left_position))
            .zip(items.get(right_position))
            .ok_or_else(|| value_error("Common grain requires both candidate determinations."))?;
        if left_to_candidate.status == ProjectFactGrainDirectionStatus::Proven
            && right_to_candidate.status == ProjectFactGrainDirectionStatus::Proven
        {
            common_mask.set(candidate_position);
            common_positions.push(candidate_position);
            let evidence = ProjectCommonGrainCandidateEvidence {
                candidate: candidate.clone(),
                left_to_candidate: left_to_candidate.clone(),
                right_to_candidate: right_to_candidate.clone(),
            };
            evidence.__post_init__()?;
            common.push(Arc::new(evidence));
        }
    }
    let retained: Vec<_> = common_positions
        .iter()
        .zip(&common)
        .filter(|(position, _)| dominator_masks[**position].and(&common_mask).is_zero())
        .map(|(_, evidence)| evidence.clone())
        .collect();
    ProjectCommonGrainResult::new(
        _common_status(retained.len()),
        actual_candidates.to_vec(),
        common,
        retained,
    )
}

/// py: `_project/project_multifact.py:1253`
pub fn _common_grain(
    index: &Arc<ProjectGrainDependencyIndex>,
    left: &Arc<ProjectFactContextualGrain>,
    right: &Arc<ProjectFactContextualGrain>,
    actual_candidates: &[Arc<ProjectActualGrainCandidate>],
) -> Result<Arc<ProjectCommonGrainResult>, PyError> {
    GrainPairs::new(index, actual_candidates, [left, right].into_iter())?.common(0, 1)
}

/// py: `_project/project_multifact.py:1274`
pub fn _build_alignment(
    left: &ProjectAggregateFactLocality,
    right: &ProjectAggregateFactLocality,
    index: &Arc<ProjectGrainDependencyIndex>,
    actual_candidates: &[Arc<ProjectActualGrainCandidate>],
) -> Result<Arc<ProjectMultiFactAlignment>, PyError> {
    let comparison = _compare_grains(index, &left.contextual_grain, &right.contextual_grain)?;
    let common = _common_grain(
        index,
        &left.contextual_grain,
        &right.contextual_grain,
        actual_candidates,
    )?;
    let (structural, finer) = _structural(left, right, &comparison, &common);
    let finer = finer.cloned();
    let requirements = if structural == ProjectMultiFactStructuralAlignment::ReaggregationRequired {
        vec![ProjectMultiFactRequirement::AggregateAlgebraRequired]
    } else {
        Vec::new()
    };
    let value = ProjectMultiFactAlignment {
        left: left.clone(),
        right: right.clone(),
        structural,
        grain_comparison: Some(comparison),
        common_grain: common,
        finer,
        multiplicity_risks: Vec::new(),
        requirements,
    };
    value.__post_init__()?;
    Ok(Arc::new(value))
}

/// py: `_project/project_multifact.py:1326`
pub fn _home_alignments(
    facts: &[Arc<ProjectAggregateFactOccurrence>],
    home_localities: &[Arc<ProjectAggregateFactHomeLocality>],
) -> Result<Vec<Arc<ProjectMultiFactAlignment>>, PyError> {
    if facts.len() != home_localities.len() {
        return Err(value_error(
            "Every aggregate fact requires one home locality.",
        ));
    }
    let mut contexts: Vec<&Arc<ProjectIRPlanNodeRef>> = Vec::new();
    for fact in facts {
        if !contexts.contains(&&fact.identity.aggregate_node) {
            contexts.push(&fact.identity.aggregate_node);
        }
    }
    let mut alignments = Vec::new();
    for context in contexts {
        let positions: Vec<usize> = facts
            .iter()
            .enumerate()
            .filter(|(_, fact)| fact.identity.aggregate_node == *context)
            .map(|(position, _)| position)
            .collect();
        if positions.len() < 2 {
            continue;
        }
        let first = &home_localities[positions[0]];
        let index = _grain_index(&first.contextual_grain.authority)?;
        let mut candidates = Vec::new();
        for position in &positions {
            let locality = &home_localities[*position];
            if !Arc::ptr_eq(
                &locality.contextual_grain.authority,
                &first.contextual_grain.authority,
            ) {
                return Err(value_error(
                    "Same-context facts require one result grain authority.",
                ));
            }
            _add_actual_candidate(
                &mut candidates,
                &index,
                ProjectActualGrainAuthorityKind::FactLocality,
                vec![locality.clone() as Evidence],
                &locality.contextual_grain.factors,
                locality.contextual_grain.state == ProjectGrainBasisState::Global,
            )?;
        }
        for (offset, left_position) in positions.iter().enumerate() {
            for right_position in &positions[offset + 1..] {
                alignments.push(_build_alignment(
                    &home_localities[*left_position],
                    &home_localities[*right_position],
                    &index,
                    &candidates,
                )?);
            }
        }
    }
    Ok(alignments)
}

/// py: `_project/project_multifact.py:1375`
pub fn _binding_identifies_fact(
    binding: &Arc<ProjectRelationBindingOccurrence>,
    fact: &Arc<ProjectAggregateFactOccurrence>,
) -> bool {
    binding
        .output
        .as_ref()
        .is_some_and(|output| Arc::ptr_eq(output, &fact.home_relation_properties))
        || binding.target.as_ref().is_some_and(|target| {
            Arc::ptr_eq(
                &target.target_occurrence,
                &fact.context.semantic_facts.owner,
            )
        })
}

/// py: `_project/project_multifact.py:1388`
pub fn _non_concrete_subject(
    region: &Arc<ProjectIRNonConcreteJoinRegion>,
    facts: &[Arc<ProjectAggregateFactOccurrence>],
) -> Result<Arc<ProjectMultiFactNonConcreteRegionSubject>, PyError> {
    let identifiable = facts
        .iter()
        .filter(|fact| {
            region
                .ledger
                .bindings
                .iter()
                .any(|binding| _binding_identifies_fact(binding, fact))
        })
        .cloned()
        .collect();
    let value = ProjectMultiFactNonConcreteRegionSubject {
        region: region.clone(),
        blockers: region.blockers.clone(),
        identifiable_facts: identifiable,
        structural: ProjectMultiFactStructuralAlignment::InsufficientEvidence,
    };
    value.__post_init__()?;
    Ok(Arc::new(value))
}

/// py: `_project/project_multifact.py:1409`
///
/// Build exact aggregate facts and useful home/JOIN-local alignments.
pub fn build_project_multifact_analysis(
    evaluation: &Arc<ProjectIREvaluationContextStage>,
    base_relational: &Arc<ProjectIRRelationalPropertyStage>,
    join_regions: &Arc<ProjectIRJoinRegionStage>,
) -> Result<Arc<ProjectMultiFactAnalysis>, PyError> {
    if !_shared_roots(evaluation, base_relational, join_regions) {
        return Err(value_error(
            "Multi-fact construction requires exact shared roots.",
        ));
    }
    let base_properties: PropertiesByOutput = base_relational
        .outputs
        .iter()
        .map(|item| (item.output.occurrence().r#ref.clone(), item.clone()))
        .collect();
    if base_properties.len() != base_relational.outputs.len() {
        return Err(value_error(
            "Multi-fact property indexes require distinct outputs.",
        ));
    }
    let mut facts = Vec::new();
    for context in &evaluation.aggregate_contexts {
        for (position, (result, aggregate)) in
            _aggregate_fact_primitives(context)?.into_iter().enumerate()
        {
            facts.push(_build_fact(
                &base_properties,
                context,
                position as i64,
                &result,
                &aggregate,
            )?);
        }
    }
    let home_localities: Vec<_> = facts.iter().map(_home_locality).collect::<Result<_, _>>()?;
    let (facts_by_context, facts_by_home) = _fact_indexes(evaluation, &facts);
    let non_concrete_regions = join_regions
        .regions
        .iter()
        .map(|region| _non_concrete_subject(region, &facts))
        .collect::<Result<_, _>>()?;
    let value = ProjectMultiFactAnalysis {
        evaluation: evaluation.clone(),
        base_relational: base_relational.clone(),
        join_regions: join_regions.clone(),
        home_alignments: _home_alignments(&facts, &home_localities)?,
        facts,
        home_localities,
        non_concrete_regions,
        facts_by_context,
        facts_by_home_output: facts_by_home,
    };
    value.__post_init__()?;
    Ok(Arc::new(value))
}

/// py: `_project/project_multifact.py:1475`
///
/// Query two exact fact localities without creating a global pair table.
pub fn analyze_project_fact_locality_pair(
    analysis: &Arc<ProjectMultiFactAnalysis>,
    left: &ProjectAggregateFactLocality,
    right: &ProjectAggregateFactLocality,
) -> Result<Arc<ProjectMultiFactAlignment>, PyError> {
    if Arc::ptr_eq(left, right) {
        return Err(value_error(
            "Pair query requires two distinct fact localities.",
        ));
    }
    let retained = &analysis.home_localities;
    if !retained.iter().any(|item| Arc::ptr_eq(left, item))
        || !retained.iter().any(|item| Arc::ptr_eq(right, item))
    {
        return Err(value_error(
            "Pair query localities must belong to the exact analysis.",
        ));
    }
    for alignment in &analysis.home_alignments {
        if Arc::ptr_eq(&alignment.left, left) && Arc::ptr_eq(&alignment.right, right) {
            return Ok(alignment.clone());
        }
    }
    if Arc::ptr_eq(&left.fact.context, &right.fact.context) {
        let existing = analysis
            .home_alignments
            .iter()
            .find(|item| Arc::ptr_eq(&item.left, right) && Arc::ptr_eq(&item.right, left))
            .ok_or_else(|| {
                value_error("Two facts from one context require a retained alignment.")
            })?;
        let index = match &existing.grain_comparison {
            Some(comparison) => comparison.index.clone(),
            None => _grain_index(&left.contextual_grain.authority)?,
        };
        return _build_alignment(
            left,
            right,
            &index,
            &existing.common_grain.actual_candidates,
        );
    }
    let value = ProjectMultiFactAlignment {
        left: left.clone(),
        right: right.clone(),
        structural: ProjectMultiFactStructuralAlignment::Incompatible,
        grain_comparison: None,
        common_grain: ProjectCommonGrainResult::new(
            ProjectCommonGrainStatus::None,
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )?,
        finer: None,
        multiplicity_risks: Vec::new(),
        requirements: Vec::new(),
    };
    value.__post_init__()?;
    Ok(Arc::new(value))
}

/// `record.get(name)` as an address (Python reads the field and indexes with it).
fn _record_address<'a>(record: &'a Record, name: &str) -> Result<&'a Address, CompiledError> {
    record
        .get(name)
        .ok()
        .and_then(Value::address)
        .ok_or_else(|| CompiledError::new("COMPILED_GRAIN_USE_PRODUCER"))
}

/// `ir.references[address]`.
fn _reference(
    ir: &dyn CompiledIrBlock,
    address: &Address,
) -> Result<Arc<CompiledIRReference>, CompiledError> {
    ir.references()
        .get(address)
        .cloned()
        .ok_or_else(|| CompiledError::new("COMPILED_GRAIN_USE"))
}

/// Python `a is b` on two compiled operators.
pub fn _same_operator(a: &Arc<dyn CompiledIrOperator>, b: &Arc<dyn CompiledIrOperator>) -> bool {
    std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b))
}

/// py: `_project/project_multifact.py:1530` (`eq=False`: identity)
pub struct CompiledGrainUse {
    pub ir: Arc<dyn CompiledIrBlock>,
    pub r#ref: Arc<CompiledIRReference>,
    pub producer: Arc<dyn CompiledIrOperator>,
}
impl std::fmt::Debug for CompiledGrainUse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompiledGrainUse")
            .field("ref", &self.r#ref)
            .finish_non_exhaustive()
    }
}
impl PartialEq for CompiledGrainUse {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledGrainUse {}
impl std::hash::Hash for CompiledGrainUse {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledGrainUse {
    /// Construct and check (`__post_init__`).
    pub fn new(
        ir: Arc<dyn CompiledIrBlock>,
        r#ref: Arc<CompiledIRReference>,
        producer: Arc<dyn CompiledIrOperator>,
    ) -> Result<Arc<Self>, CompiledError> {
        let value = Self {
            ir,
            r#ref,
            producer,
        };
        value.__post_init__()?;
        Ok(Arc::new(value))
    }
    /// py: line 1535
    pub fn __post_init__(&self) -> Result<(), CompiledError> {
        let address = Address::new(&self.r#ref.kind, self.r#ref.position);
        if self.r#ref.kind != "use"
            || !self
                .ir
                .references()
                .get(&address)
                .is_some_and(|item| Arc::ptr_eq(item, &self.r#ref))
        {
            return Err(CompiledError::new("COMPILED_GRAIN_USE"));
        }
        let record = self
            .ir
            .completed()
            .root
            .records
            .get(&address)
            .ok_or_else(|| CompiledError::new("COMPILED_GRAIN_USE"))?;
        let producer = _reference(&*self.ir, _record_address(record, "producer")?)?;
        if !self.ir.operators().iter().any(|operator| {
            _same_operator(operator, &self.producer) && Arc::ptr_eq(operator.r#ref(), &producer)
        }) {
            return Err(CompiledError::new("COMPILED_GRAIN_USE_PRODUCER"));
        }
        Ok(())
    }
}

/// py: `_project/project_multifact.py:1559` (`eq=False`: identity)
pub struct CompiledMultiplicityExposure {
    pub join: Arc<dyn CompiledIrOperator>,
    pub factor_additions: Vec<Arc<CompiledGrainFactorIdentity>>,
}
impl PartialEq for CompiledMultiplicityExposure {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledMultiplicityExposure {}
impl std::hash::Hash for CompiledMultiplicityExposure {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledMultiplicityExposure {
    /// py: line 1563
    pub fn __post_init__(&self) -> Result<(), CompiledError> {
        if self.join.kind() != "join" || self.factor_additions.is_empty() {
            return Err(CompiledError::new("COMPILED_MULTIPLICITY_EXPOSURE"));
        }
        if self
            .factor_additions
            .iter()
            .any(|factor| factor.base.is_none() || !Arc::ptr_eq(&factor.r#ref, self.join.r#ref()))
        {
            return Err(CompiledError::new("COMPILED_MULTIPLICITY_EXPOSURE"));
        }
        Ok(())
    }
}

/// py: `_project/project_multifact.py:1583` (`eq=False`: identity)
pub struct CompiledMultiFactRegion {
    pub ir: Arc<dyn CompiledIrBlock>,
    pub joins: Vec<Arc<dyn CompiledIrOperator>>,
    pub uses: IndexMap<Address, Arc<CompiledGrainUse>>,
    pub final_properties: Arc<ProjectIROutputRelationalProperties>,
    pub grain_index: Arc<ProjectGrainDependencyIndex>,
    pub actual_candidates: Vec<Arc<ProjectActualGrainCandidate>>,
}
impl PartialEq for CompiledMultiFactRegion {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledMultiFactRegion {}
impl std::hash::Hash for CompiledMultiFactRegion {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// Each JOIN of a compiled region with its `(use address, producer)` inputs.
pub type CompiledRegionInputs = Vec<(
    Arc<dyn CompiledIrOperator>,
    Vec<(Address, Arc<dyn CompiledIrOperator>)>,
)>;

/// py: `_project/project_multifact.py:1592`
///
/// Read one same-declaration JOIN region, never enter a named producer.
pub fn compiled_region_inputs(
    ir: &Arc<dyn CompiledIrBlock>,
    stage: &Arc<dyn CompiledIrOperator>,
) -> Result<CompiledRegionInputs, CompiledError> {
    if stage.kind() != "aggregate" {
        return Err(CompiledError::new("COMPILED_AGGREGATE_REGION_INPUT"));
    }
    let operators = ir.operators();
    let joins: Vec<_> = operators
        .iter()
        .filter(|operator| {
            operator.kind() == "join" && Arc::ptr_eq(operator.owner(), stage.owner())
        })
        .cloned()
        .collect();
    let records = &ir.completed().root.records;
    let by_address: HashMap<&Address, &Arc<dyn CompiledIrOperator>> = operators
        .iter()
        .map(|operator| (&operator.record().address, operator))
        .collect();
    need(
        !joins.is_empty() && stage.record().get("risk_law").is_ok_and(|v| !v.is_none()),
        "AGGREGATE_REGION",
    )?;
    need(
        by_address.len() == operators.len(),
        "AGGREGATE_REGION_INPUT",
    )?;
    let mut inputs = Vec::with_capacity(joins.len());
    for join in joins {
        let invalid = || CompiledError::new("COMPILED_AGGREGATE_REGION_INPUT");
        let addresses = join
            .record()
            .get("inputs")
            .ok()
            .and_then(Value::tuple)
            .ok_or_else(invalid)?;
        need(addresses.len() == 2, "AGGREGATE_REGION_INPUT")?;
        let mut pairs = Vec::with_capacity(2);
        for item in addresses {
            let address = item.address().ok_or_else(invalid)?;
            let producer = _record_address(records.get(address).ok_or_else(invalid)?, "producer")?;
            let producer = by_address.get(producer).ok_or_else(invalid)?;
            pairs.push((address.clone(), (*producer).clone()));
        }
        inputs.push((join, pairs));
    }
    Ok(inputs)
}

fn _semi_or_anti(join: &Arc<dyn CompiledIrOperator>) -> bool {
    matches!(join.record().get("kind"), Ok(Value::Str(kind)) if kind == "semi" || kind == "anti")
}

/// py: `_project/project_multifact.py:1625`
pub fn build_compiled_region(
    ir: &Arc<dyn CompiledIrBlock>,
    stage: &Arc<dyn CompiledIrOperator>,
) -> Result<Arc<CompiledMultiFactRegion>, CompiledError> {
    let inputs = compiled_region_inputs(ir, stage)?;
    let joins: Vec<_> = inputs.iter().map(|(join, _)| join.clone()).collect();
    let final_properties = joins
        .last()
        .ok_or_else(|| CompiledError::new("COMPILED_AGGREGATE_REGION"))?
        .relational()
        .clone();
    let final_grain = &final_properties.grain;
    let index = _grain_index(final_grain)
        .map_err(|_| CompiledError::new("COMPILED_AGGREGATE_GRAIN_INDEX"))?;
    let mut uses = IndexMap::new();
    for (address, producer) in inputs.iter().flat_map(|(_, pairs)| pairs) {
        let item =
            CompiledGrainUse::new(ir.clone(), _reference(&**ir, address)?, producer.clone())?;
        need(
            uses.insert(address.clone(), item).is_none(),
            "AGGREGATE_REGION_USES",
        )?;
    }
    let mut candidates = Vec::new();
    for (position, (join, pairs)) in inputs.iter().enumerate() {
        for (side, (address, producer)) in pairs.iter().enumerate() {
            let properties = producer.relational();
            if (side == 1 && _semi_or_anti(join))
                || properties.grain.state == ProjectGrainBasisState::Unknown
            {
                continue;
            }
            let use_ = uses
                .get(address)
                .ok_or_else(|| CompiledError::new("COMPILED_AGGREGATE_REGION_USE"))?;
            let factors = _localized_input_factors(
                &properties.grain,
                &IntroductionUse::CompiledGrainUse(use_.clone()),
                final_grain,
            )
            .map_err(|_| CompiledError::new("COMPILED_AGGREGATE_CANDIDATE"))?;
            _add_actual_candidate(
                &mut candidates,
                &index,
                if side == 0 {
                    ProjectActualGrainAuthorityKind::JoinLeftInput
                } else {
                    ProjectActualGrainAuthorityKind::JoinRightInput
                },
                vec![
                    join.clone() as Evidence,
                    use_.clone() as Evidence,
                    properties.grain.clone() as Evidence,
                ],
                &factors,
                properties.grain.state == ProjectGrainBasisState::Global,
            )
            .map_err(|_| CompiledError::new("COMPILED_AGGREGATE_CANDIDATE"))?;
        }
        let current = &join.relational().grain;
        if current.state == ProjectGrainBasisState::Unknown {
            continue;
        }
        let factors = if Arc::ptr_eq(current, final_grain) {
            current.active.clone()
        } else {
            _localized_input_factors(
                current,
                &IntroductionUse::CompiledGrainUse(
                    uses.get(
                        &inputs
                            .get(position + 1)
                            .and_then(|pair| pair.1.first())
                            .ok_or_else(|| CompiledError::new("COMPILED_AGGREGATE_REGION_INPUT"))?
                            .0,
                    )
                    .cloned()
                    .ok_or_else(|| CompiledError::new("COMPILED_AGGREGATE_REGION_USE"))?,
                ),
                final_grain,
            )
            .map_err(|_| CompiledError::new("COMPILED_AGGREGATE_CANDIDATE"))?
        };
        _add_actual_candidate(
            &mut candidates,
            &index,
            ProjectActualGrainAuthorityKind::JoinOutput,
            vec![join.clone() as Evidence, current.clone() as Evidence],
            &factors,
            current.state == ProjectGrainBasisState::Global,
        )
        .map_err(|_| CompiledError::new("COMPILED_AGGREGATE_CANDIDATE"))?;
    }
    Ok(Arc::new(CompiledMultiFactRegion {
        ir: ir.clone(),
        joins,
        uses,
        final_properties,
        grain_index: index,
        actual_candidates: candidates,
    }))
}

/// py: `_project/project_multifact.py:1682`
///
/// Check all candidate grounds from actual current inputs, not a saved list.
#[allow(clippy::mutable_key_type)] // identities hash by value; no lock is read
pub fn verify_compiled_region(
    region: &Arc<CompiledMultiFactRegion>,
    ir: &Arc<dyn CompiledIrBlock>,
    stage: &Arc<dyn CompiledIrOperator>,
) -> Result<(), CompiledError> {
    let inputs = compiled_region_inputs(ir, stage)?;
    let joins: Vec<_> = inputs.iter().map(|(join, _)| join.clone()).collect();
    need(
        std::ptr::addr_eq(Arc::as_ptr(&region.ir), Arc::as_ptr(ir))
            && region.joins.len() == joins.len()
            && region
                .joins
                .iter()
                .zip(&joins)
                .all(|(a, b)| _same_operator(a, b))
            && Arc::ptr_eq(
                &region.final_properties,
                joins
                    .last()
                    .ok_or_else(|| CompiledError::new("COMPILED_AGGREGATE_REGION"))?
                    .relational(),
            ),
        "AGGREGATE_REGION",
    )?;
    need(
        region.uses.keys().eq(inputs
            .iter()
            .flat_map(|(_, pairs)| pairs.iter().map(|(address, _)| address))),
        "AGGREGATE_REGION_USES",
    )?;
    for (_, pairs) in &inputs {
        for (address, producer) in pairs {
            let use_ = region
                .uses
                .get(address)
                .ok_or_else(|| CompiledError::new("COMPILED_AGGREGATE_REGION_USE"))?;
            need(
                std::ptr::addr_eq(Arc::as_ptr(&use_.ir), Arc::as_ptr(ir))
                    && Arc::ptr_eq(&use_.r#ref, &_reference(&**ir, address)?)
                    && _same_operator(&use_.producer, producer),
                "AGGREGATE_REGION_USE",
            )?;
        }
    }
    let (grain, index) = (&region.final_properties.grain, &region.grain_index);
    need(
        index
            .universe
            .factors
            .iter()
            .map(|factor| &factor.identity)
            .eq(grain.factors.iter().map(|factor| &factor.identity)),
        "AGGREGATE_GRAIN_UNIVERSE",
    )?;
    need(
        index.facts == grain.dependencies,
        "AGGREGATE_GRAIN_DEPENDENCIES",
    )?;
    need(index.matches_facts(), "AGGREGATE_GRAIN_INDEX")?;
    let mut expected = Vec::new();
    for (position, (join, pairs)) in inputs.iter().enumerate() {
        for (side, (address, producer)) in pairs.iter().enumerate() {
            let local = &producer.relational().grain;
            if (side == 1 && _semi_or_anti(join)) || local.state == ProjectGrainBasisState::Unknown
            {
                continue;
            }
            let use_ = region
                .uses
                .get(address)
                .ok_or_else(|| CompiledError::new("COMPILED_AGGREGATE_REGION_USE"))?;
            let factors = _localized_input_factors(
                local,
                &IntroductionUse::CompiledGrainUse(use_.clone()),
                grain,
            )
            .map_err(|_| CompiledError::new("COMPILED_AGGREGATE_CANDIDATE"))?;
            if !factors.is_empty() || local.state == ProjectGrainBasisState::Global {
                expected.push((
                    factors,
                    if side == 0 {
                        ProjectActualGrainAuthorityKind::JoinLeftInput
                    } else {
                        ProjectActualGrainAuthorityKind::JoinRightInput
                    },
                    vec![
                        join.clone() as Evidence,
                        use_.clone() as Evidence,
                        local.clone() as Evidence,
                    ],
                ));
            }
        }
        let local = &join.relational().grain;
        if local.state == ProjectGrainBasisState::Unknown {
            continue;
        }
        let factors = if Arc::ptr_eq(local, grain) {
            local.active.clone()
        } else {
            _localized_input_factors(
                local,
                &IntroductionUse::CompiledGrainUse(
                    region
                        .uses
                        .get(
                            &inputs
                                .get(position + 1)
                                .and_then(|pair| pair.1.first())
                                .ok_or_else(|| {
                                    CompiledError::new("COMPILED_AGGREGATE_REGION_INPUT")
                                })?
                                .0,
                        )
                        .cloned()
                        .ok_or_else(|| CompiledError::new("COMPILED_AGGREGATE_REGION_USE"))?,
                ),
                grain,
            )
            .map_err(|_| CompiledError::new("COMPILED_AGGREGATE_CANDIDATE"))?
        };
        if !factors.is_empty() || local.state == ProjectGrainBasisState::Global {
            expected.push((
                factors,
                ProjectActualGrainAuthorityKind::JoinOutput,
                vec![join.clone() as Evidence, local.clone() as Evidence],
            ));
        }
    }
    let mut groups: IndexMap<Vec<ProjectGrainFactorIdentity>, Vec<_>> = IndexMap::new();
    for (factors, kind, evidence) in expected {
        groups.entry(factors).or_default().push((kind, evidence));
    }
    need(
        region.actual_candidates.len() == groups.len(),
        "AGGREGATE_CANDIDATE_INVENTORY",
    )?;
    for (candidate, (factors, authorities)) in region.actual_candidates.iter().zip(&groups) {
        need(
            Arc::ptr_eq(&candidate.factors.universe, &index.universe)
                && candidate.factors.factors == *factors
                && candidate.authorities.len() == authorities.len(),
            "AGGREGATE_CANDIDATE",
        )?;
        for (actual, (kind, evidence)) in candidate.authorities.iter().zip(authorities) {
            need(
                actual.kind == *kind
                    && actual.evidence.len() == evidence.len()
                    && actual
                        .evidence
                        .iter()
                        .zip(evidence)
                        .all(|(a, b)| std::ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b))),
                "AGGREGATE_CANDIDATE_AUTHORITY",
            )?;
        }
    }
    Ok(())
}

/// py: `_project/project_multifact.py:1796`
///
/// Independently check both directions against the actual dependency graph.
pub fn verify_compiled_grain_comparison(
    value: &Arc<ProjectFactGrainComparison>,
    index: &Arc<ProjectGrainDependencyIndex>,
    left: &Arc<ProjectFactContextualGrain>,
    right: &Arc<ProjectFactContextualGrain>,
) -> Result<(), CompiledError> {
    need(
        Arc::ptr_eq(&value.left, left) && Arc::ptr_eq(&value.right, right),
        "GRAIN_COMPARISON_ROOT",
    )?;
    for (direction, seed, requested) in [
        (&value.left_to_right, left, right),
        (&value.right_to_left, right, left),
    ] {
        need(
            Arc::ptr_eq(&direction.index, index)
                && Arc::ptr_eq(&direction.seed.universe, &index.universe)
                && direction.seed.factors == seed.factors
                && Arc::ptr_eq(&direction.requested.universe, &index.universe)
                && direction.requested.factors == requested.factors
                && direction.requested.matches_mask(),
            "GRAIN_COMPARISON_DIRECTION",
        )?;
        let closure = grain_dependency_closure(index, &direction.seed)
            .map_err(|_| CompiledError::new("COMPILED_AGGREGATE_GRAIN_INDEX"))?;
        let expected = _direction(closure.mask.covers(&direction.requested.mask));
        need(
            Arc::ptr_eq(&direction.closure.universe, &index.universe)
                && direction.closure.factors == closure.factors
                && direction.closure.mask == closure.mask
                && direction.status == expected,
            "GRAIN_COMPARISON_CLOSURE",
        )?;
    }
    value
        .__post_init__()
        .map_err(|_| CompiledError::new("COMPILED_GRAIN_COMPARISON_DIRECTION"))?;
    Ok(())
}
