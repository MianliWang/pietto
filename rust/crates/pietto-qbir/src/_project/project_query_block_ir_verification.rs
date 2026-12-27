//! Mirror of `pietto._project.project_query_block_ir_verification` (`src/pietto/_project/project_query_block_ir_verification.py`, 6006 lines; Pietto 191f0eed).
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

use pietto_ast::ast_nodes::{Ast, NodeId, NodeKind, RelationBody};
use pietto_project_core::_project::model::{ProjectResolvedTypeKind, ProjectRowFieldNullability};
use pietto_project_core::_project::module_catalog::{
    ProjectDeclarationOccurrence, RelationReadExpression, occ_def_raw,
};
use pietto_project_core::_project::project_completion::{
    ProjectCaptureUse, ProjectCompletionDependency, ProjectExistingEffectiveOutput,
};
use pietto_project_core::_project::project_final_outputs::{
    ProjectCompletedEffectiveOutput, ProjectCompletedOutputField, ProjectCompletedOutputSource,
    ProjectDistinct, ProjectEffectiveOutputCompletionEntry, ProjectFinalOutputRoot,
};
use pietto_project_core::_project::project_ir::ProjectIROutputAnchor;
use pietto_project_core::_project::project_ir::ProjectIRSnapshotScope;
use pietto_project_core::_project::project_ir::{
    ProjectIRInputSlotOccurrence, ProjectIRInputSlotRef, ProjectIRJoinInputUseOccurrence,
    ProjectIROperatorFlowUseOccurrence, ProjectIROutputValueOccurrence, ProjectIROutputValueRef,
    ProjectIRPlanNodeOccurrence, ProjectIRPlanNodeRef, ProjectIRSetInputUseOccurrence,
    ProjectIRUseOccurrence, ProjectIRUseRef,
};
use pietto_project_core::_project::project_ir_composition::ProjectIRCrossRelationEdge;
use pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind;
use pietto_project_core::_project::project_ir_properties::{
    ProjectIRCurrentOutput, ProjectIRJoinRowOutput, ProjectIRRelationRowOutput,
};
use pietto_project_core::_project::project_ir_relational_properties::{
    ProjectIROutputFieldOccurrence, ProjectIROutputRelationalProperties, ProjectIROutputValueClass,
    ProjectIRRelationalRowOutput,
};
use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAnyGroupKey;
use pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength;
use pietto_project_core::_project::row_expression_type_facts::project_row_field_to_semantic_value_type;
use pietto_project_core::py::BlockRelationDefOrLetRelationDef as Block;
use pietto_project_core::py::ValueTypeOrDiagnostic;
use pyvalue::PyError;

use crate::_project::project_query_block_ir::{
    _same_objects, ProjectIRActiveRowOutput, ProjectIRAggregateGroupKey, ProjectIRAggregateOutput,
    ProjectIRCaptureCheckpoint, ProjectIRCaptureStage, ProjectIRCompletedQueryBlockOutput,
    ProjectIRQueryBlockAggregateEvaluationContext, ProjectIRQueryBlockAggregateSemanticBasis,
    ProjectIRQueryBlockEntry, ProjectIRQueryBlockGrainOrigin, ProjectIRQueryBlockInputRowOutput,
    ProjectIRQueryBlockOperatorEvidence, ProjectIRQueryBlockOperatorExtensionKind,
    ProjectIRQueryBlockOperatorKind, ProjectIRQueryBlockOperatorOccurrence,
    ProjectIRQueryBlockResultProperties, ProjectIRQueryBlockRowOutput,
    ProjectIRQueryBlockSemanticFieldSource, ProjectIRQueryBlockSnapshot,
    ProjectIRQueryBlockTerminalBlocker, ProjectIRQueryBlockTerminalReason,
    ProjectIRQueryBlockWindowHiddenEvidence, ProjectIRQueryBlockWindowSelectedEvidence,
    ProjectIRReboundExistingOutput, current_shape_evidence, expression_block_column, extension_as,
    row_output_occurrence,
};
use crate::_project::project_query_block_ir_algebra::{
    ProjectIRComposedJoinPrefix, ProjectIRJoinInputCorrespondence, base_identity,
};
use pietto_project_core::_project::project_grain::ProjectGrainFactorIdentity;

/// An IR ref (a verification coordinate).
type IrRef = ProjectIRQueryBlockVerificationCoordinate;
use crate::py::{PyId, type_error, value_error, zip_strict};

/// A capture's outer row: its stage, output and `{binding: field positions}` (insertion-ordered).
pub type CaptureRow = (
    ProjectIRCaptureStage,
    ProjectIRQueryBlockInputRowOutput,
    Vec<(i64, Vec<i64>)>,
);

/// `bindings[binding] = positions` on an insertion-ordered dict.
fn set_binding(bindings: &mut Vec<(i64, Vec<i64>)>, binding: i64, positions: Vec<i64>) {
    match bindings.iter_mut().find(|(b, _)| *b == binding) {
        Some((_, old)) => *old = positions,
        None => bindings.push((binding, positions)),
    }
}

/// `values[position]` (Python indexing; an `IndexError` is the pass's `Err`).
fn py_index<T>(values: &[T], position: i64) -> Result<&T, PyError> {
    let index = if position < 0 {
        usize::try_from(values.len() as i64 + position).ok()
    } else {
        usize::try_from(position).ok()
    };
    index
        .and_then(|i| values.get(i))
        .ok_or_else(|| value_error("IndexError: tuple index out of range"))
}

/// `properties.output is output` for a relation row output.
fn relation_output_is(
    properties: &ProjectIRQueryBlockResultProperties,
    output: &Arc<ProjectIRRelationRowOutput>,
) -> bool {
    matches!(&properties.relational.output,
        ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(o) if Arc::ptr_eq(o, output))
}

/// `properties.output is output` for a query-block row output.
fn query_block_output_is(
    properties: &ProjectIRQueryBlockResultProperties,
    output: &Arc<ProjectIRQueryBlockRowOutput>,
) -> bool {
    matches!(&properties.relational.output,
        ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(o)
            if std::ptr::addr_eq(Arc::as_ptr(o), Arc::as_ptr(output)))
}

/// py: `_project/project_query_block_ir_verification.py:221`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockVerificationStatus {
    /// `VERIFIED`
    Verified,
    /// `INVALID`
    Invalid,
}
impl ProjectIRQueryBlockVerificationStatus {
    pub const ALL: &'static [Self] = &[Self::Verified, Self::Invalid];
    pub fn value(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Invalid => "invalid",
        }
    }
}
impl PartialOrd for ProjectIRQueryBlockVerificationStatus {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRQueryBlockVerificationStatus {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_query_block_ir_verification.py:226`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockVerificationIssueKind {
    /// `ROOT_CONTINUITY`
    RootContinuity,
    /// `ALLOCATION`
    Allocation,
    /// `LEDGER`
    Ledger,
    /// `EXPRESSION_BLOCK_USE`
    ExpressionBlockUse,
    /// `CAPTURE_USE`
    CaptureUse,
    /// `ACTIVE_ROOT`
    ActiveRoot,
    /// `HISTORICAL_REUSE`
    HistoricalReuse,
    /// `JOIN_REUSE`
    JoinReuse,
    /// `OPERATOR_SEQUENCE`
    OperatorSequence,
    /// `SEMANTIC_EVIDENCE`
    SemanticEvidence,
    /// `STRUCTURAL_ENDPOINT`
    StructuralEndpoint,
    /// `ROW_SHAPE`
    RowShape,
    /// `PROPERTIES`
    Properties,
    /// `GRAIN_ORIGIN`
    GrainOrigin,
    /// `COMBINED_ACTUAL_USE_CYCLE`
    CombinedActualUseCycle,
    /// `CURRENT_JOIN_COMPOSITION_UNSUPPORTED`
    CurrentJoinCompositionUnsupported,
}
impl ProjectIRQueryBlockVerificationIssueKind {
    pub const ALL: &'static [Self] = &[
        Self::RootContinuity,
        Self::Allocation,
        Self::Ledger,
        Self::ExpressionBlockUse,
        Self::CaptureUse,
        Self::ActiveRoot,
        Self::HistoricalReuse,
        Self::JoinReuse,
        Self::OperatorSequence,
        Self::SemanticEvidence,
        Self::StructuralEndpoint,
        Self::RowShape,
        Self::Properties,
        Self::GrainOrigin,
        Self::CombinedActualUseCycle,
        Self::CurrentJoinCompositionUnsupported,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::RootContinuity => "root_continuity",
            Self::Allocation => "allocation",
            Self::Ledger => "ledger",
            Self::ExpressionBlockUse => "expression_block_use",
            Self::CaptureUse => "capture_use",
            Self::ActiveRoot => "active_root",
            Self::HistoricalReuse => "historical_reuse",
            Self::JoinReuse => "join_reuse",
            Self::OperatorSequence => "operator_sequence",
            Self::SemanticEvidence => "semantic_evidence",
            Self::StructuralEndpoint => "structural_endpoint",
            Self::RowShape => "row_shape",
            Self::Properties => "properties",
            Self::GrainOrigin => "grain_origin",
            Self::CombinedActualUseCycle => "combined_actual_use_cycle",
            Self::CurrentJoinCompositionUnsupported => "current_join_composition_unsupported",
        }
    }
}
impl PartialOrd for ProjectIRQueryBlockVerificationIssueKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRQueryBlockVerificationIssueKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_query_block_ir_verification.py:245`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockVerificationCoordinate {
    ProjectIRPlanNodeRef(
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeRef>,
    ),
    ProjectIROutputValueRef(
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueRef>,
    ),
    ProjectIRInputSlotRef(
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRInputSlotRef>,
    ),
    ProjectIRUseRef(std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRUseRef>),
}

/// py: `_project/project_query_block_ir_verification.py:254` (its exact-type checks hold by
/// construction)
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectIRQueryBlockVerificationIssue {
    pub kind: crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationIssueKind,
    pub coordinate: Option<crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationCoordinate>,
}

/// py: `_project/project_query_block_ir_verification.py:271`
pub struct ProjectIRQueryBlockVerificationResult {
    pub root: std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockSnapshot>,
    pub status: crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationStatus,
    pub issues: Vec<std::sync::Arc<crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationIssue>>,
}
impl PartialEq for ProjectIRQueryBlockVerificationResult {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockVerificationResult {}
impl std::hash::Hash for ProjectIRQueryBlockVerificationResult {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockVerificationResult {
    /// py: line 280
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry as E;
        let positions: Vec<usize> = self
            .issues
            .iter()
            .map(|item| {
                ProjectIRQueryBlockVerificationIssueKind::ALL
                    .iter()
                    .position(|kind| *kind == item.kind)
                    .expect("every issue kind is listed")
            })
            .collect();
        if positions.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(value_error(
                "Query-block issues require one fixed ordered pass.",
            ));
        }
        if self.verified() != self.issues.is_empty() {
            return Err(value_error(
                "Query-block verification status and issues disagree.",
            ));
        }
        let regions = &self.root.completed.effective_outputs.current_regions;
        if self.verified()
            && self.root.entries.iter().any(|entry| {
                matches!(entry, E::ProjectIRCompletedQueryBlockOutput(e)
                    if e.join_prefix.is_none()
                        && regions.iter().any(|region| Arc::ptr_eq(&region.ledger.owner, &e.owner())))
            })
        {
            return Err(value_error(
                "Current JOIN requires retained composition before VERIFIED.",
            ));
        }
        Ok(())
    }
    /// py: line 315
    pub fn verified(&self) -> bool {
        self.status == ProjectIRQueryBlockVerificationStatus::Verified
    }
}

/// A verification subject (Python `object`): `_coordinate` maps it to the IR ref it names.
pub trait _Subject {
    fn coordinate(&self) -> Option<ProjectIRQueryBlockVerificationCoordinate>;
}
macro_rules! subject_ref {
    ($($ty:ty => $variant:ident via $($field:ident).*;)+) => {$(
        impl _Subject for Arc<$ty> {
            fn coordinate(&self) -> Option<ProjectIRQueryBlockVerificationCoordinate> {
                Some(ProjectIRQueryBlockVerificationCoordinate::$variant(self$(.$field)*.clone()))
            }
        }
    )+};
}
subject_ref! {
    ProjectIRPlanNodeRef => ProjectIRPlanNodeRef via;
    ProjectIROutputValueRef => ProjectIROutputValueRef via;
    ProjectIRInputSlotRef => ProjectIRInputSlotRef via;
    ProjectIRUseRef => ProjectIRUseRef via;
    ProjectIRPlanNodeOccurrence => ProjectIRPlanNodeRef via r#ref;
    ProjectIROutputValueOccurrence => ProjectIROutputValueRef via r#ref;
    ProjectIRInputSlotOccurrence => ProjectIRInputSlotRef via r#ref;
    ProjectIRUseOccurrence => ProjectIRUseRef via r#ref;
    ProjectIROperatorFlowUseOccurrence => ProjectIRUseRef via r#ref;
    ProjectIRJoinInputUseOccurrence => ProjectIRUseRef via r#ref;
    ProjectIRSetInputUseOccurrence => ProjectIRUseRef via r#ref;
    crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorOccurrence => ProjectIRPlanNodeRef via node.r#ref;
}
impl _Subject for ProjectIRQueryBlockCombinedUse {
    fn coordinate(&self) -> Option<ProjectIRQueryBlockVerificationCoordinate> {
        Some(ProjectIRQueryBlockVerificationCoordinate::ProjectIRUseRef(
            self.r#ref().clone(),
        ))
    }
}

/// py: `_project/project_query_block_ir_verification.py:319`
pub fn _coordinate(
    subject: Option<&dyn _Subject>,
) -> Option<
    crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationCoordinate,
> {
    subject.and_then(|subject| subject.coordinate())
}

/// py: `_project/project_query_block_ir_verification.py:348`
pub fn _record(
    issues: &mut Vec<
        std::sync::Arc<
            crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationIssue,
        >,
    >,
    kind: crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationIssueKind,
    subject: Option<&dyn _Subject>,
) {
    if issues.iter().any(|item| item.kind == kind) {
        return;
    }
    issues.push(Arc::new(ProjectIRQueryBlockVerificationIssue {
        kind,
        coordinate: _coordinate(subject),
    }));
}

/// py: `_project/project_query_block_ir_verification.py:369`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockCombinedUse {
    ProjectIRUseOccurrence(
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRUseOccurrence>,
    ),
    ProjectIROperatorFlowUseOccurrence(
        std::sync::Arc<
            pietto_project_core::_project::project_ir::ProjectIROperatorFlowUseOccurrence,
        >,
    ),
    ProjectIRJoinInputUseOccurrence(
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRJoinInputUseOccurrence>,
    ),
    ProjectIRSetInputUseOccurrence(
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRSetInputUseOccurrence>,
    ),
}

impl ProjectIRQueryBlockCombinedUse {
    /// `use.ref`.
    pub fn r#ref(&self) -> &Arc<ProjectIRUseRef> {
        match self {
            Self::ProjectIRUseOccurrence(u) => &u.r#ref,
            Self::ProjectIROperatorFlowUseOccurrence(u) => &u.r#ref,
            Self::ProjectIRJoinInputUseOccurrence(u) => &u.r#ref,
            Self::ProjectIRSetInputUseOccurrence(u) => &u.r#ref,
        }
    }
    /// `use.output`.
    pub fn output(&self) -> &Arc<ProjectIROutputValueOccurrence> {
        match self {
            Self::ProjectIRUseOccurrence(u) => &u.output,
            Self::ProjectIROperatorFlowUseOccurrence(u) => &u.output,
            Self::ProjectIRJoinInputUseOccurrence(u) => &u.output,
            Self::ProjectIRSetInputUseOccurrence(u) => &u.output,
        }
    }
    /// `use.slot`.
    pub fn slot(&self) -> &Arc<ProjectIRInputSlotOccurrence> {
        match self {
            Self::ProjectIRUseOccurrence(u) => &u.slot,
            Self::ProjectIROperatorFlowUseOccurrence(u) => &u.slot,
            Self::ProjectIRJoinInputUseOccurrence(u) => &u.slot,
            Self::ProjectIRSetInputUseOccurrence(u) => &u.slot,
        }
    }
}

/// py: `_project/project_query_block_ir_verification.py:377`
pub fn _combined_parts(
    root: &std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockSnapshot>,
) -> (
    Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeOccurrence>>,
    Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence>>,
    Vec<crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockCombinedUse>,
) {
    use ProjectIRQueryBlockCombinedUse as C;
    use pietto_project_core::_project::project_ir::ProjectIRStructuralUseOccurrence as S;
    let base = &root.base_plan.structural_stage;
    let base_uses = base.uses.iter().map(|item| match item {
        S::ProjectIRUseOccurrence(u) => C::ProjectIRUseOccurrence(u.clone()),
        S::ProjectIROperatorFlowUseOccurrence(u) => {
            C::ProjectIROperatorFlowUseOccurrence(u.clone())
        }
    });
    let new_uses = _combined_parts_new_uses(root);
    (
        base.nodes
            .iter()
            .chain(&root.structural.nodes)
            .cloned()
            .collect(),
        base.outputs
            .iter()
            .chain(&root.structural.outputs)
            .cloned()
            .collect(),
        base_uses.chain(new_uses).collect(),
    )
}

/// py: `_project/project_query_block_ir_verification.py:391` (successors are node positions)
pub fn _combined_topology(
    root: &std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockSnapshot>,
) -> Option<(
    Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeOccurrence>>,
    Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence>>,
    Vec<crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockCombinedUse>,
    Vec<Vec<usize>>,
    Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeOccurrence>>,
    Vec<
        std::sync::Arc<
            pietto_project_core::_project::project_ir_verification::ProjectIRReachabilityEntry,
        >,
    >,
)> {
    use pietto_project_core::_project::project_ir_verification::ProjectIRReachabilityEntry;
    use std::cmp::Reverse;
    use std::collections::{BinaryHeap, HashMap, HashSet};
    let (nodes, outputs, uses) = _combined_parts(root);
    let node_positions: HashMap<&Arc<ProjectIRPlanNodeRef>, usize> = nodes
        .iter()
        .enumerate()
        .map(|(position, node)| (&node.r#ref, position))
        .collect();
    let output_positions: HashMap<&Arc<ProjectIROutputValueRef>, usize> = outputs
        .iter()
        .enumerate()
        .map(|(position, output)| (&output.r#ref, position))
        .collect();
    if node_positions.len() != nodes.len() || output_positions.len() != outputs.len() {
        return None;
    }
    let mut successors: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    let mut indegree = vec![0usize; nodes.len()];
    for item in &uses {
        let (output, slot) = (item.output(), item.slot());
        let producer = *node_positions.get(&output.producer.r#ref)?;
        let consumer = *node_positions.get(&slot.consumer.r#ref)?;
        let output_position = *output_positions.get(&output.r#ref)?;
        if !Arc::ptr_eq(&nodes[producer], &output.producer)
            || !Arc::ptr_eq(&nodes[consumer], &slot.consumer)
            || !Arc::ptr_eq(&outputs[output_position], output)
        {
            return None;
        }
        successors[producer].push(consumer);
        indegree[consumer] += 1;
    }
    let mut ready: BinaryHeap<Reverse<(i64, usize)>> = nodes
        .iter()
        .zip(&indegree)
        .enumerate()
        .filter(|(_, (_, degree))| **degree == 0)
        .map(|(position, (node, _))| Reverse((node.r#ref.position, position)))
        .collect();
    let mut order = Vec::new();
    while let Some(Reverse((_, position))) = ready.pop() {
        order.push(nodes[position].clone());
        for &consumer in &successors[position] {
            indegree[consumer] -= 1;
            if indegree[consumer] == 0 {
                ready.push(Reverse((nodes[consumer].r#ref.position, consumer)));
            }
        }
    }
    if order.len() != nodes.len() {
        return None;
    }
    let mut reachability = Vec::new();
    for (source_position, source) in nodes.iter().enumerate() {
        let mut seen: HashSet<usize> = HashSet::new();
        let mut pending = successors[source_position].clone();
        while let Some(position) = pending.pop() {
            if seen.insert(position) {
                pending.extend(&successors[position]);
            }
        }
        let entry = ProjectIRReachabilityEntry {
            source: source.clone(),
            reachable: nodes
                .iter()
                .enumerate()
                .filter(|(position, _)| seen.contains(position))
                .map(|(_, node)| node.clone())
                .collect(),
        };
        entry.__post_init__();
        reachability.push(Arc::new(entry));
    }
    Some((nodes, outputs, uses, successors, order, reachability))
}

/// py: `_project/project_query_block_ir_verification.py:468`
pub fn _entry_for_owner(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    owner: &Arc<ProjectDeclarationOccurrence>,
) -> Option<ProjectIRQueryBlockEntry> {
    let mut matches = root
        .entries
        .iter()
        .filter(|entry| Arc::ptr_eq(&entry.owner(), owner));
    match (matches.next(), matches.next()) {
        (Some(entry), None) => Some(entry.clone()),
        _ => None,
    }
}

/// py: `_project/project_query_block_ir_verification.py:476`
pub fn _active_output(
    entry: Option<&ProjectIRQueryBlockEntry>,
) -> Option<Arc<ProjectIROutputValueOccurrence>> {
    entry
        .and_then(ProjectIRQueryBlockEntry::concrete)
        .map(|entry| entry.active_output_occurrence())
}

/// py: `_project/project_query_block_ir_verification.py:495`
pub fn _completed_active_operator(
    entry: &Arc<ProjectIRCompletedQueryBlockOutput>,
) -> Option<Arc<ProjectIRQueryBlockOperatorOccurrence>> {
    use ProjectIRQueryBlockOperatorEvidence as Ev;
    let semantic = &entry.semantic_entry;
    let (kind, matches_evidence): (ProjectIRQueryBlockOperatorKind, Box<dyn Fn(&Ev) -> bool>) =
        if let Some(limit) = &semantic.limit {
            (
                ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(
                    ProjectIRLogicalOperatorKind::Limit,
                ),
                Box::new(
                    move |e| matches!(e, Ev::ProjectRelationLimit(x) if Arc::ptr_eq(x, limit)),
                ),
            )
        } else if let Some(ordering) = &semantic.ordering {
            (
                ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(
                    ProjectIRLogicalOperatorKind::RelationOrdering,
                ),
                Box::new(
                    move |e| matches!(e, Ev::ProjectRelationOrdering(x) if Arc::ptr_eq(x, ordering)),
                ),
            )
        } else if let Some(distinct) = &semantic.row_domain.distinct {
            (
                ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind(
                    ProjectIRQueryBlockOperatorExtensionKind::Distinct,
                ),
                Box::new(
                    move |e| matches!(e, Ev::ProjectIRDistinctComparison(x) if Arc::ptr_eq(&x.semantic, distinct)),
                ),
            )
        } else {
            (
                ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(
                    ProjectIRLogicalOperatorKind::FinalProjection,
                ),
                Box::new(
                    move |e| matches!(e, Ev::ProjectCompletedEffectiveOutput(x) if Arc::ptr_eq(x, semantic)),
                ),
            )
        };
    let mut matches = entry
        .operators
        .iter()
        .filter(|operator| operator.kind == kind && matches_evidence(&operator.evidence));
    match (matches.next(), matches.next()) {
        (Some(operator), None) => Some(Arc::clone(operator)),
        _ => None,
    }
}

/// py: `_project/project_query_block_ir_verification.py:526`
pub fn _rebound_row_outputs(
    entry: &Arc<ProjectIRReboundExistingOutput>,
) -> Vec<Arc<ProjectIRRelationRowOutput>> {
    let fragment = &entry.rebuilt_fragment;
    let mut values = Vec::new();
    for operator in &fragment.logical_stage.operators {
        let matches: Vec<_> = fragment
            .property_stage
            .outputs
            .iter()
            .filter_map(|output| match output {
                ProjectIRCurrentOutput::ProjectIRRelationRowOutput(o)
                    if Arc::ptr_eq(&o.occurrence.producer, &operator.node) =>
                {
                    Some(o)
                }
                _ => None,
            })
            .collect();
        if matches.len() != 1 {
            return Vec::new();
        }
        values.push(Arc::clone(matches[0]));
    }
    values
}

/// py: `_project/project_query_block_ir_verification.py:543`
pub fn _verify_active_roots(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    _ast: &Ast,
) -> Result<(), PyError> {
    use ProjectIRQueryBlockEntry as E;
    for entry in &root.entries {
        let valid = match entry {
            E::ProjectIRReusedEffectiveOutput(entry) => {
                let fragment = &entry.semantic_entry.fragment;
                let historical = &root.completed.verification.root.base_relational.outputs;
                Arc::ptr_eq(&entry.active_output, &entry.semantic_entry.output)
                    && Arc::ptr_eq(&entry.active_output, &fragment.root_relation_output)
                    && Arc::ptr_eq(&entry.active_output.occurrence.producer, &fragment.root)
                    && Arc::ptr_eq(
                        &entry.active_properties.relational,
                        &entry.semantic_entry.properties,
                    )
                    && relation_output_is(&entry.active_properties, &entry.active_output)
                    && historical
                        .iter()
                        .filter(|p| Arc::ptr_eq(p, &entry.active_properties.relational))
                        .count()
                        == 1
            }
            E::ProjectIRReboundExistingOutput(entry) => {
                let row_outputs = _rebound_row_outputs(entry);
                let fragment = &entry.rebuilt_fragment;
                Arc::ptr_eq(&entry.active_output, &fragment.root_relation_output)
                    && Arc::ptr_eq(&entry.active_output.occurrence.producer, &fragment.root)
                    && row_outputs
                        .iter()
                        .filter(|o| Arc::ptr_eq(o, &entry.active_output))
                        .count()
                        == 1
                    && relation_output_is(&entry.active_properties, &entry.active_output)
                    && entry
                        .row_properties
                        .iter()
                        .filter(|p| Arc::ptr_eq(p, &entry.active_properties))
                        .count()
                        == 1
            }
            E::ProjectIRCompletedQueryBlockOutput(entry) => _completed_active_operator(entry)
                .is_some_and(|operator| {
                    entry
                        .row_outputs
                        .iter()
                        .filter(|o| Arc::ptr_eq(o, &entry.active_output))
                        .count()
                        == 1
                        && Arc::ptr_eq(&entry.active_output.occurrence.producer, &operator.node)
                        && query_block_output_is(&entry.active_properties, &entry.active_output)
                        && entry
                            .row_properties
                            .iter()
                            .filter(|p| Arc::ptr_eq(p, &entry.active_properties))
                            .count()
                            == 1
                }),
            E::ProjectIRCompletedSetOperationOutput(entry) => {
                Arc::ptr_eq(&entry.active_output.row_shape.operator, &entry.operator)
                    && matches!(&entry.operator.evidence,
                        ProjectIRQueryBlockOperatorEvidence::ProjectCompletedSetOutput(e)
                            if Arc::ptr_eq(e, &entry.semantic_entry))
                    && query_block_output_is(&entry.active_properties, &entry.active_output)
                    && Arc::ptr_eq(
                        &entry.active_output.occurrence.producer,
                        &entry.operator.node,
                    )
            }
            E::ProjectIRCompletedValuesOutput(entry) => {
                Arc::ptr_eq(&entry.active_output.row_shape.operator, &entry.operator)
                    && matches!(&entry.operator.evidence,
                        ProjectIRQueryBlockOperatorEvidence::ProjectCompletedValuesOutput(e)
                            if Arc::ptr_eq(e, &entry.semantic_entry))
                    && query_block_output_is(&entry.active_properties, &entry.active_output)
                    && Arc::ptr_eq(
                        &entry.active_output.occurrence.producer,
                        &entry.operator.node,
                    )
            }
            E::ProjectIRQueryBlockTerminal(_) => continue,
        };
        if !valid {
            _record(
                issues,
                ProjectIRQueryBlockVerificationIssueKind::ActiveRoot,
                _active_output(Some(entry))
                    .as_ref()
                    .map(|o| o as &dyn _Subject),
            );
            return Ok(());
        }
    }
    for entry in &root.entries {
        let relation_input = match entry {
            E::ProjectIRReboundExistingOutput(entry) => Some(&entry.relation_input),
            E::ProjectIRCompletedQueryBlockOutput(entry) => entry.relation_input.as_ref(),
            _ => None,
        };
        let Some(relation_input) = relation_input else {
            continue;
        };
        let upstream = _entry_for_owner(root, &relation_input.dependency.target)
            .and_then(|upstream| upstream.concrete());
        let valid = upstream.is_some_and(|upstream| {
            Arc::ptr_eq(
                &relation_input.r#use.output,
                &upstream.active_output_occurrence(),
            ) && Arc::ptr_eq(&relation_input.producer, &upstream.active_properties())
        });
        if !valid {
            _record(
                issues,
                ProjectIRQueryBlockVerificationIssueKind::ActiveRoot,
                Some(&relation_input.r#use),
            );
            return Ok(());
        }
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:659`
pub fn _verify_root_continuity(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
) -> bool {
    let completed = &root.completed;
    let verification = &completed.verification;
    let valid = Arc::ptr_eq(&completed.roots.verification, verification)
        && Arc::ptr_eq(&completed.roots.completion, &completed.completion)
        && Arc::ptr_eq(
            &completed.roots.effective_outputs,
            &completed.effective_outputs,
        )
        && Arc::ptr_eq(&completed.effective_outputs.base, &completed.completion)
        && Arc::ptr_eq(&completed.completion.verification, verification)
        && verification.verified()
        && Arc::ptr_eq(&verification.root.evaluation.project_plan, &root.base_plan)
        && Arc::ptr_eq(&verification.root.join_regions, &root.join_stage)
        && Arc::ptr_eq(&root.join_stage.base_plan, &root.base_plan)
        && Arc::ptr_eq(&root.structural.base_plan, &root.base_plan)
        && Arc::ptr_eq(&root.structural.join_stage, &root.join_stage)
        && Arc::ptr_eq(
            &root.structural.starting_allocation,
            &root.join_stage.ending_allocation,
        )
        && Arc::ptr_eq(
            &root.structural.starting_allocation.scope,
            &root.base_plan.structural_stage.scope,
        );
    if !valid {
        _record(
            issues,
            ProjectIRQueryBlockVerificationIssueKind::RootContinuity,
            None,
        );
    }
    valid
}

/// py: `_project/project_query_block_ir_verification.py:686`
pub fn _scheduled_entries(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
) -> Option<Vec<ProjectIRQueryBlockEntry>> {
    root.schedule
        .iter()
        .map(|owner| _entry_for_owner(root, owner))
        .collect()
}

/// py: `_project/project_query_block_ir_verification.py:698`
pub fn _new_entry_parts(
    entry: &ProjectIRQueryBlockEntry,
) -> (
    Vec<Arc<ProjectIRPlanNodeOccurrence>>,
    Vec<Arc<ProjectIROutputValueOccurrence>>,
    Vec<Arc<ProjectIRInputSlotOccurrence>>,
    Vec<ProjectIRQueryBlockCombinedUse>,
) {
    use crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrence as U;
    use ProjectIRQueryBlockCombinedUse as C;
    use ProjectIRQueryBlockEntry as E;
    use pietto_project_core::_project::project_ir::ProjectIRStructuralUseOccurrence as S;
    match entry {
        E::ProjectIRReboundExistingOutput(entry) => {
            let stage = &entry.rebuilt_fragment.structural_stage;
            let mut slots = stage.input_slots.clone();
            slots.push(Arc::clone(&entry.relation_input.input_slot));
            let mut uses: Vec<_> = stage
                .uses
                .iter()
                .map(|item| match item {
                    S::ProjectIRUseOccurrence(u) => C::ProjectIRUseOccurrence(u.clone()),
                    S::ProjectIROperatorFlowUseOccurrence(u) => {
                        C::ProjectIROperatorFlowUseOccurrence(u.clone())
                    }
                })
                .collect();
            uses.push(C::ProjectIRUseOccurrence(Arc::clone(
                &entry.relation_input.r#use,
            )));
            (stage.nodes.clone(), stage.outputs.clone(), slots, uses)
        }
        E::ProjectIRCompletedQueryBlockOutput(entry) => {
            let mut slots = entry
                .join_prefix
                .as_ref()
                .map_or_else(Vec::new, |p| p.slots());
            slots.extend(entry.input_slots.iter().cloned());
            let mut uses: Vec<_> = entry.join_prefix.as_ref().map_or_else(Vec::new, |p| {
                p.uses()
                    .into_iter()
                    .map(C::ProjectIRJoinInputUseOccurrence)
                    .collect()
            });
            uses.extend(entry.uses.iter().map(|item| match item {
                U::ProjectIRUseOccurrence(u) => C::ProjectIRUseOccurrence(u.clone()),
                U::ProjectIROperatorFlowUseOccurrence(u) => {
                    C::ProjectIROperatorFlowUseOccurrence(u.clone())
                }
            }));
            (entry.nodes(), entry.output_occurrences(), slots, uses)
        }
        E::ProjectIRCompletedSetOperationOutput(entry) => (
            entry.nodes(),
            entry.output_occurrences(),
            entry.input_slots(),
            entry
                .uses()
                .into_iter()
                .map(C::ProjectIRSetInputUseOccurrence)
                .collect(),
        ),
        E::ProjectIRCompletedValuesOutput(entry) => (
            entry.nodes(),
            entry.output_occurrences(),
            Vec::new(),
            Vec::new(),
        ),
        E::ProjectIRReusedEffectiveOutput(_) | E::ProjectIRQueryBlockTerminal(_) => {
            (Vec::new(), Vec::new(), Vec::new(), Vec::new())
        }
    }
}

/// py: `_project/project_query_block_ir_verification.py:734`
pub fn _verify_allocation(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    _ast: &Ast,
) -> Result<(), PyError> {
    use ProjectIRQueryBlockEntry as E;
    let structural = &root.structural;
    let start = &structural.starting_allocation;
    let end = &structural.ending_allocation;
    let scoped = |positions: Vec<(i64, &Arc<ProjectIRSnapshotScope>)>, first: i64, last: i64| {
        positions.iter().map(|(p, _)| *p).eq(first..last)
            && positions
                .iter()
                .all(|(_, scope)| Arc::ptr_eq(scope, &start.scope))
    };
    let structural_uses = _combined_parts_new_uses(root);
    let mut valid = scoped(
        structural
            .nodes
            .iter()
            .map(|i| (i.r#ref.position, &i.r#ref.scope))
            .collect(),
        start.next_plan_node_position,
        end.next_plan_node_position,
    ) && scoped(
        structural
            .outputs
            .iter()
            .map(|i| (i.r#ref.position, &i.r#ref.scope))
            .collect(),
        start.next_output_value_position,
        end.next_output_value_position,
    ) && scoped(
        structural
            .input_slots
            .iter()
            .map(|i| (i.r#ref.position, &i.r#ref.scope))
            .collect(),
        start.next_input_slot_position,
        end.next_input_slot_position,
    ) && scoped(
        structural_uses
            .iter()
            .map(|i| (i.r#ref().position, &i.r#ref().scope))
            .collect(),
        start.next_use_position,
        end.next_use_position,
    );
    match _scheduled_entries(root) {
        None => valid = false,
        Some(scheduled) => {
            let expected: Vec<_> = scheduled.iter().map(_new_entry_parts).collect();
            let nodes: Vec<_> = expected.iter().flat_map(|p| p.0.iter().cloned()).collect();
            let outputs: Vec<_> = expected.iter().flat_map(|p| p.1.iter().cloned()).collect();
            let slots: Vec<_> = expected.iter().flat_map(|p| p.2.iter().cloned()).collect();
            let uses: Vec<_> = expected.iter().flat_map(|p| p.3.iter().cloned()).collect();
            valid = valid
                && _same_objects(&structural.nodes, &nodes)
                && _same_objects(&structural.outputs, &outputs)
                && _same_objects(&structural.input_slots, &slots)
                && _same_objects(&structural_uses, &uses);
        }
    }
    for entry in &root.entries {
        let (starting, ending) = match entry {
            E::ProjectIRReusedEffectiveOutput(e) => (&e.starting_allocation, &e.ending_allocation),
            E::ProjectIRQueryBlockTerminal(e) => (&e.starting_allocation, &e.ending_allocation),
            E::ProjectIRReboundExistingOutput(e) => (&e.starting_allocation, &e.ending_allocation),
            E::ProjectIRCompletedQueryBlockOutput(e) => {
                (&e.starting_allocation, &e.ending_allocation)
            }
            E::ProjectIRCompletedSetOperationOutput(e) => {
                (&e.starting_allocation, &e.ending_allocation)
            }
            E::ProjectIRCompletedValuesOutput(e) => (&e.starting_allocation, &e.ending_allocation),
        };
        valid = valid
            && if matches!(
                entry,
                E::ProjectIRReusedEffectiveOutput(_) | E::ProjectIRQueryBlockTerminal(_)
            ) {
                Arc::ptr_eq(ending, starting)
            } else {
                Arc::ptr_eq(&starting.scope, &start.scope)
                    && Arc::ptr_eq(&ending.scope, &start.scope)
            };
    }
    if !valid {
        _record(
            issues,
            ProjectIRQueryBlockVerificationIssueKind::Allocation,
            None,
        );
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:811` (the tuples Python compares with `is`
/// are owned copies here, so they compare item by item; `completion.__post_init__()` is not
/// repeated: the completion was validated when it was built and is immutable)
pub fn _verify_ledger(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    _ast: &Ast,
) -> Result<(), PyError> {
    use std::collections::{HashMap, HashSet};
    let overlay = &root.completed.effective_outputs;
    let distinct_owners: HashSet<usize> = root.owners.iter().map(PyId::py_id).collect();
    let mut valid = _same_objects(&root.owners, &overlay.owners)
        && _same_objects(&root.dependencies, &overlay.dependencies)
        && _same_objects(&root.schedule, &overlay.schedule)
        && root.entries.len() == root.owners.len()
        && distinct_owners.len() == root.owners.len();
    if valid {
        let triples = zip_strict(&root.entries, &root.owners)?;
        if triples.len() != overlay.entries.len() {
            return Err(value_error(
                "zip() argument 3 is shorter than arguments 1-2",
            ));
        }
        valid = triples
            .iter()
            .zip(&overlay.entries)
            .all(|((entry, owner), semantic)| {
                Arc::ptr_eq(&entry.owner(), owner) && entry.semantic_entry_id() == semantic.py_id()
            });
    }
    let completion = &root.completed.completion;
    let blocked: HashSet<usize> = completion
        .topology
        .blocked_owners
        .iter()
        .map(PyId::py_id)
        .collect();
    let schedule_positions: HashMap<usize, usize> = root
        .schedule
        .iter()
        .enumerate()
        .map(|(position, owner)| (owner.py_id(), position))
        .collect();
    valid = valid
        && schedule_positions.len() + blocked.len() == root.owners.len()
        && !schedule_positions.keys().any(|id| blocked.contains(id));
    if valid {
        for dependency in &root.dependencies {
            if blocked.contains(&dependency.consumer.py_id()) {
                continue;
            }
            let target = schedule_positions
                .get(&dependency.target.py_id())
                .copied()
                .unwrap_or(root.schedule.len());
            let Some(&consumer) = schedule_positions.get(&dependency.consumer.py_id()) else {
                return Err(value_error("KeyError: an unscheduled consumer"));
            };
            if target >= consumer {
                valid = false;
                break;
            }
        }
    }
    valid = valid
        && root
            .entries
            .iter()
            .filter(|entry| blocked.contains(&entry.owner().py_id()))
            .all(|entry| {
                matches!(entry, ProjectIRQueryBlockEntry::ProjectIRQueryBlockTerminal(t)
                    if t.reason == ProjectIRQueryBlockTerminalReason::SemanticOutputNonConcrete
                        && matches!(&t.blocker, ProjectIRQueryBlockTerminalBlocker::SemanticEntry(s)
                            if s.py_id() == t.semantic_entry.py_id()))
            });
    if !valid {
        _record(
            issues,
            ProjectIRQueryBlockVerificationIssueKind::Ledger,
            None,
        );
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:861`
pub const _RELATION_READS: [NodeKind; 5] = [
    NodeKind::RelationExistsExpr,
    NodeKind::RelationMembershipExpr,
    NodeKind::RelationScalarExpr,
    NodeKind::AnyExpr,
    NodeKind::CollectRelationExpr,
];

/// py: `_project/project_query_block_ir_verification.py:872`: every relation-read node under one
/// owner's own clauses, re-walked here (in the walk's pop order).
pub fn _authored_relation_reads(ast: &Ast, definition: NodeId) -> Vec<NodeId> {
    use pietto_ast::ast_nodes::FieldValue;
    let mut found = Vec::new();
    let mut pending = vec![FieldValue::Node(definition)];
    while let Some(value) = pending.pop() {
        match value {
            FieldValue::Tuple(items) => pending.extend(items),
            FieldValue::Node(raw) => {
                if _RELATION_READS.contains(&ast.kind(raw)) {
                    found.push(raw);
                }
                pending.extend(ast.fields(raw).into_iter().map(|(_, value)| value));
            }
            FieldValue::Leaf => {}
        }
    }
    found
}

/// py: `_project/project_query_block_ir_verification.py:894`: a scalar read's one named output
/// column, a membership read's sole column; an existence read and a Collect read have none (the
/// closed read family makes Python's `-1` for another expression unreachable).
pub fn _read_column(
    ast: &Ast,
    expression: RelationReadExpression,
    output: Option<&ProjectIRActiveRowOutput>,
) -> Option<i64> {
    expression_block_column(ast, expression, output)
}

/// py: `_project/project_query_block_ir_verification.py:914`: re-derive every expression-to-block
/// edge from the authored owners.
pub fn _verify_expression_block_uses(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    ast: &Ast,
) -> Result<(), PyError> {
    use std::collections::{HashMap, HashSet};
    let completion = &root.completed.completion;
    let Some(resolutions) = &root.completed.semantic_result.module_relation_resolutions else {
        return Err(value_error(
            "Expression block uses require relation authority.",
        ));
    };
    let entries: HashMap<usize, &ProjectIRQueryBlockEntry> = root
        .entries
        .iter()
        .map(|entry| (entry.owner().py_id(), entry))
        .collect();
    let positions: HashMap<usize, usize> = root
        .schedule
        .iter()
        .enumerate()
        .map(|(i, owner)| (owner.py_id(), i))
        .collect();
    let blocked: HashSet<usize> = completion
        .topology
        .blocked_owners
        .iter()
        .map(PyId::py_id)
        .collect();
    let mut expected = Vec::new();
    let mut valid = true;
    for owner in &root.owners {
        let environments = resolutions.find_module_path(&owner.identity.module_path);
        if environments.len() != 1 {
            valid = false;
            break;
        }
        let reads: Vec<_> = environments[0]
            .expression_reads
            .iter()
            .filter(|item| Arc::ptr_eq(&item.read.owner, owner))
            .cloned()
            .collect();
        let authored: HashSet<NodeId> =
            _authored_relation_reads(ast, occ_def_raw(&owner.definition))
                .into_iter()
                .collect();
        let listed: Vec<NodeId> = reads
            .iter()
            .map(|item| item.read.expression.raw())
            .collect();
        let listed_set: HashSet<NodeId> = listed.iter().copied().collect();
        if listed.len() != listed_set.len()
            || listed_set != authored
            || !reads
                .iter()
                .map(|item| item.read.ordinal)
                .eq(0..reads.len() as i64)
        {
            valid = false;
            break;
        }
        expected.extend(
            reads
                .into_iter()
                .filter(|item| item.target_symbol.is_some()),
        );
    }
    let uses = &completion.topology.expression_uses;
    if !(valid && root.expression_uses.len() == expected.len() && expected.len() == uses.len()) {
        _record(
            issues,
            ProjectIRQueryBlockVerificationIssueKind::ExpressionBlockUse,
            None,
        );
        return Ok(());
    }
    let key = |owner: &Arc<ProjectDeclarationOccurrence>| {
        entries
            .get(&owner.py_id())
            .copied()
            .ok_or_else(|| value_error("KeyError: an expression block owner outside the ledger"))
    };
    for ((edge, r#use), item) in root.expression_uses.iter().zip(uses).zip(&expected) {
        let Some(symbol) = &item.target_symbol else {
            valid = false;
            break;
        };
        let holds = Arc::ptr_eq(&edge.r#use, r#use)
            && Arc::ptr_eq(&r#use.evidence, item)
            && Arc::ptr_eq(&r#use.consumer, &item.read.owner)
            && Arc::ptr_eq(&r#use.target, &symbol.target_occurrence)
            && edge.consumer == *key(&r#use.consumer)?
            && edge.producer == *key(&r#use.target)?
            && edge.output == edge.producer.output()
            && edge.column == _read_column(ast, item.read.expression, edge.output.as_ref())
            && (blocked.contains(&r#use.consumer.py_id())
                || blocked.contains(&r#use.target.py_id())
                || positions
                    .get(&r#use.target.py_id())
                    .ok_or_else(|| value_error("KeyError: an unscheduled target"))?
                    < positions
                        .get(&r#use.consumer.py_id())
                        .ok_or_else(|| value_error("KeyError: an unscheduled consumer"))?);
        if !holds {
            valid = false;
            break;
        }
    }
    if !valid {
        _record(
            issues,
            ProjectIRQueryBlockVerificationIssueKind::ExpressionBlockUse,
            None,
        );
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:981`
pub fn _capture_binding_name(
    ast: &Ast,
    dependency: &ProjectCompletionDependency,
) -> Option<String> {
    use pietto_project_core::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Evidence;
    match &dependency.evidence {
        Evidence::ProjectRelationBindingOccurrence(evidence) => Some(evidence.name.clone()),
        Evidence::ProjectResolvedModuleRelationReference(evidence) => {
            let source = ast.get(evidence.reference.from_clause);
            Some(
                source
                    .binding_name
                    .clone()
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| source.source_name.clone()),
            )
        }
        Evidence::ProjectResolvedSetOperand(_) => None,
    }
}

/// py: `_project/project_query_block_ir_verification.py:991`: the outer row stage, output and
/// binding fields, re-derived here.
pub fn _capture_outer_row(entry: &ProjectIRQueryBlockEntry) -> Result<Option<CaptureRow>, PyError> {
    use ProjectIRQueryBlockEntry as E;
    use ProjectIRQueryBlockInputRowOutput as O;
    let fragment = match entry {
        E::ProjectIRReusedEffectiveOutput(e) => Some(&e.semantic_entry.fragment),
        E::ProjectIRReboundExistingOutput(e) => Some(&e.rebuilt_fragment),
        _ => None,
    };
    if let Some(fragment) = fragment {
        let operator = fragment
            .logical_stage
            .operators
            .first()
            .ok_or_else(|| value_error("IndexError: tuple index out of range"))?;
        if operator.kind != ProjectIRLogicalOperatorKind::RelationInput {
            return Ok(None);
        }
        let outputs: Vec<_> = fragment
            .property_stage
            .outputs
            .iter()
            .filter(|output| Arc::ptr_eq(&output.occurrence().producer, &operator.node))
            .collect();
        let [output] = outputs.as_slice() else {
            return Ok(None);
        };
        let ProjectIRCurrentOutput::ProjectIRRelationRowOutput(output) = output else {
            return Err(type_error(
                "AttributeError: a scalar output has no row shape",
            ));
        };
        let width = current_shape_evidence(&output.row_shape).len() as i64;
        return Ok(Some((
            ProjectIRCaptureStage::Input,
            O::ProjectIRRelationRowOutput(Arc::clone(output)),
            vec![(0, (0..width).collect())],
        )));
    }
    let E::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
        return Ok(None);
    };
    match (&entry.semantic_entry.root, &entry.join_prefix) {
        (ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_), _) => {
            let first = entry
                .operators
                .first()
                .ok_or_else(|| value_error("IndexError: tuple index out of range"))?;
            if first.kind
                != ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(
                    ProjectIRLogicalOperatorKind::RelationInput,
                )
            {
                return Ok(None);
            }
            let output = entry
                .row_outputs
                .first()
                .ok_or_else(|| value_error("IndexError: tuple index out of range"))?;
            let width = output.row_shape.fields.len() as i64;
            Ok(Some((
                ProjectIRCaptureStage::Input,
                O::ProjectIRQueryBlockRowOutput(Arc::clone(output)),
                vec![(0, (0..width).collect())],
            )))
        }
        (ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root), Some(prefix)) => {
            let output = &prefix.final_join.output;
            let environment = &root
                .window_stage
                .input_aggregation
                .input_filter
                .joined_semantics
                .namespaces
                .binding_environment;
            let fields = &output.row_shape.fields;
            let mut bindings: Vec<(i64, Vec<i64>)> = Vec::new();
            let mut introductions: Vec<usize> = Vec::new();
            for visible in &environment.bindings {
                let positions: Vec<i64> = visible.fields.iter().map(|item| item.position).collect();
                let mut uses: Vec<usize> = Vec::new();
                for &i in &positions {
                    let id = py_index(fields, i)?.introduction_use.py_id();
                    if !uses.contains(&id) {
                        uses.push(id);
                    }
                }
                let mismatch = zip_strict(&positions, &visible.fields)?
                    .into_iter()
                    .map(|(&i, item)| {
                        Ok(!Arc::ptr_eq(&py_index(fields, i)?.evidence, &item.evidence))
                    })
                    .collect::<Result<Vec<bool>, PyError>>()?;
                if uses.len() > 1 || mismatch.contains(&true) {
                    return Ok(None);
                }
                introductions.extend(uses);
                set_binding(
                    &mut bindings,
                    visible.binding.identity.binding_position,
                    positions,
                );
            }
            let distinct: std::collections::HashSet<usize> =
                introductions.iter().copied().collect();
            if distinct.len() != introductions.len() {
                return Ok(None);
            }
            Ok(Some((
                ProjectIRCaptureStage::Joined,
                O::ProjectIRJoinRowOutput(Arc::clone(output)),
                bindings,
            )))
        }
        _ => Ok(None),
    }
}

/// py: `_project/project_query_block_ir_verification.py:1047`: the LATERAL read and row of one
/// capture, re-derived here (the let is the right input of the outer JOIN written at the let's
/// single JOIN read; its row is that JOIN's output restricted to the bindings left of it).
pub fn _lateral_outer_row(
    entry: &ProjectIRQueryBlockEntry,
    r#use: &ProjectCaptureUse,
    ast: &Ast,
) -> Result<Option<(Arc<ProjectIRJoinInputCorrespondence>, CaptureRow)>, PyError> {
    let ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
        return Ok(None);
    };
    let (Some(prefix), ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root)) =
        (&entry.join_prefix, &entry.semantic_entry.root)
    else {
        return Ok(None);
    };
    let let_name = match r#use.inner.authored_block {
        Some(Block::LetRelationDef(id)) => &ast.get(id).name,
        Some(Block::BlockRelationDef(id)) => &ast.get(id).name,
        None => {
            return Err(type_error(
                "AttributeError: 'NoneType' object has no attribute 'name'",
            ));
        }
    };
    let Some(Block::BlockRelationDef(outer)) = r#use.outer.authored_block else {
        return Err(type_error("AttributeError: the outer body is not a block"));
    };
    let RelationBody::SelectBody(clauses) = ast.get(outer).body else {
        return Err(type_error(
            "AttributeError: the outer body has no JOIN clauses",
        ));
    };
    let join_clauses = &ast.get(clauses).join_clauses;
    let joins = &prefix.joins;
    let found: Vec<usize> = (0..joins.len())
        .filter(|&k| {
            joins[k].inputs[1]
                .producer
                .as_ref()
                .is_some_and(|p| Arc::ptr_eq(p, &r#use.inner))
                && k < join_clauses.len()
                && joins[k].condition.r#use.clause == join_clauses[k]
                && ast.get(join_clauses[k]).target_relation_name == *let_name
        })
        .collect();
    let [k] = found.as_slice() else {
        return Ok(None);
    };
    let output = &joins[*k].output;
    let fields = &output.row_shape.fields;
    let environment = &root
        .window_stage
        .input_aggregation
        .input_filter
        .joined_semantics
        .namespaces
        .binding_environment;
    let mut bindings: Vec<(i64, Vec<i64>)> = Vec::new();
    for visible in &environment.bindings {
        let binding = visible.binding.identity.binding_position;
        if binding > *k as i64 {
            continue;
        }
        let positions: Vec<i64> = visible.fields.iter().map(|item| item.position).collect();
        for (&i, item) in zip_strict(&positions, &visible.fields)? {
            let field = usize::try_from(i).ok().and_then(|i| fields.get(i));
            if field.is_none_or(|field| !Arc::ptr_eq(&field.evidence, &item.evidence)) {
                return Ok(None);
            }
        }
        set_binding(&mut bindings, binding, positions);
    }
    Ok(Some((
        Arc::clone(&joins[*k].inputs[1]),
        (
            ProjectIRCaptureStage::Lateral,
            ProjectIRQueryBlockInputRowOutput::ProjectIRJoinRowOutput(Arc::clone(output)),
            bindings,
        ),
    )))
}

/// py: `_project/project_query_block_ir_verification.py:1095`: re-derive every capture edge,
/// stage checkpoint and captured field.
pub fn _verify_capture_uses(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    ast: &Ast,
) -> Result<(), PyError> {
    use crate::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence as Read;
    use pietto_project_core::_project::relation_captures::{
        captured_field_reads, null_extended_bindings, outer_row_bindings,
    };
    use std::collections::HashMap;
    let key_error = || value_error("KeyError");
    let completion = &root.completed.completion;
    let entries: HashMap<usize, &ProjectIRQueryBlockEntry> = root
        .entries
        .iter()
        .map(|entry| (entry.owner().py_id(), entry))
        .collect();
    let outers: HashMap<(&pyvalue::PyStr, i64), &Arc<ProjectDeclarationOccurrence>> = root
        .owners
        .iter()
        .filter(|owner| owner.let_position.is_none() && owner.unnest_position.is_none())
        .map(|owner| {
            (
                (&owner.identity.module_path, owner.declaration_position),
                owner,
            )
        })
        .collect();
    let dependencies: HashMap<(usize, i64), &Arc<ProjectCompletionDependency>> = root
        .dependencies
        .iter()
        .map(|edge| ((edge.consumer.py_id(), edge.dependency_ordinal), edge))
        .collect();
    let facts: HashMap<usize, _> = completion
        .plan
        .fragments
        .iter()
        .map(|fragment| {
            let facts = fragment.semantic_facts();
            (facts.owner.py_id(), facts)
        })
        .collect();
    let mut expected = Vec::new();
    for owner in &root.owners {
        let Some(Block::LetRelationDef(r#let)) = owner.authored_block else {
            continue;
        };
        let captures = &ast.get(r#let).captures;
        if captures.is_empty() {
            continue;
        }
        let outer = *outers
            .get(&(&owner.identity.module_path, owner.declaration_position))
            .ok_or_else(key_error)?;
        let Some(Block::BlockRelationDef(block)) = outer.authored_block else {
            return Err(type_error("AttributeError: the outer body is not a block"));
        };
        let positions: HashMap<String, i64> = outer_row_bindings(ast, block).into_iter().collect();
        for (ordinal, clause) in captures.iter().enumerate() {
            let name = &ast.get(*clause).name;
            let position = *positions.get(name).ok_or_else(key_error)?;
            if let Some(dependency) = dependencies.get(&(outer.py_id(), position)) {
                expected.push((owner, outer, ordinal as i64, *dependency, name));
            }
        }
    }
    let uses = &completion.topology.capture_uses;
    let mut valid = uses.len() == expected.len()
        && uses
            .iter()
            .zip(&expected)
            .all(|(r#use, (inner, outer, ordinal, dependency, name))| {
                Arc::ptr_eq(&r#use.inner, inner)
                    && Arc::ptr_eq(&r#use.outer, outer)
                    && r#use.ordinal == *ordinal
                    && Arc::ptr_eq(&r#use.dependency, dependency)
                    && _capture_binding_name(ast, dependency).as_ref() == Some(*name)
            });
    let mut imaged = Vec::new();
    if valid {
        for r#use in uses {
            let inner = *entries.get(&r#use.inner.py_id()).ok_or_else(key_error)?;
            let outer = *entries.get(&r#use.outer.py_id()).ok_or_else(key_error)?;
            let reads: Vec<_> = root
                .expression_uses
                .iter()
                .filter(|edge| {
                    Arc::ptr_eq(&edge.r#use.consumer, &r#use.outer)
                        && Arc::ptr_eq(&edge.r#use.target, &r#use.inner)
                })
                .map(|edge| Read::ProjectIRExpressionBlockUse(Arc::clone(edge)))
                .collect();
            let lateral = if reads.is_empty() {
                _lateral_outer_row(outer, r#use, ast)?
            } else {
                None
            };
            let terminal = |entry: &ProjectIRQueryBlockEntry| {
                matches!(
                    entry,
                    ProjectIRQueryBlockEntry::ProjectIRQueryBlockTerminal(_)
                )
            };
            let (read, row) = match lateral {
                Some((read, row)) => (Read::ProjectIRJoinInputCorrespondence(read), Some(row)),
                None if reads.len() != 1 || terminal(inner) || terminal(outer) => continue,
                None => (reads[0].clone(), _capture_outer_row(outer)?),
            };
            let Some((stage, output, bindings)) = row else {
                continue;
            };
            if terminal(inner) {
                continue;
            }
            let Some((_, fields)) = bindings
                .iter()
                .find(|(b, _)| *b == r#use.dependency.dependency_ordinal)
                .cloned()
            else {
                continue;
            };
            imaged.push((r#use, inner, outer, read, stage, output, bindings, fields));
        }
    }
    valid = valid && root.capture_uses.len() == imaged.len();
    let mut checkpoints: HashMap<usize, Arc<ProjectIRCaptureCheckpoint>> = HashMap::new();
    let mut captured = Vec::new();
    let pairs = if valid {
        zip_strict(&root.capture_uses, &imaged)?
    } else {
        Vec::new()
    };
    for (edge, (r#use, inner, outer, read, stage, output, bindings, fields)) in pairs {
        let checkpoint = &edge.checkpoint;
        let shared = checkpoints
            .entry(read.py_id())
            .or_insert_with(|| Arc::clone(checkpoint))
            .clone();
        let Some(Block::BlockRelationDef(outer_definition)) = outer.owner().authored_block else {
            return Err(type_error("AttributeError: the outer body is not a block"));
        };
        let r#let = match r#use.inner.authored_block {
            Some(Block::LetRelationDef(r#let)) => Some(r#let),
            _ => None,
        };
        let nulled = null_extended_bindings(ast, outer_definition, r#let);
        let RelationBody::SelectBody(body) = ast.get(outer_definition).body else {
            return Err(type_error(
                "AttributeError: the outer body has no JOIN clauses",
            ));
        };
        let joined = !ast.get(body).join_clauses.is_empty();
        let ordinal = r#use.dependency.dependency_ordinal;
        let as_map = |items: &[(i64, Vec<i64>)]| -> std::collections::BTreeMap<i64, Vec<i64>> {
            items.iter().cloned().collect()
        };
        let mut nulling_ok = true;
        if *stage != ProjectIRCaptureStage::Input {
            for &i in fields.iter() {
                let nulling = match &output {
                    ProjectIRQueryBlockInputRowOutput::ProjectIRJoinRowOutput(o) => {
                        !py_index(&o.row_shape.fields, i)?.nulling_joins.is_empty()
                    }
                    _ => return Err(type_error("AttributeError: no nulling JOINs")),
                };
                if nulling && !nulled.contains(&ordinal) {
                    nulling_ok = false;
                    break;
                }
            }
        }
        valid = valid
            && Arc::ptr_eq(&edge.capture, r#use)
            && edge.inner == **inner
            && Arc::ptr_eq(&shared, checkpoint)
            && checkpoint.outer == **outer
            && checkpoint.read.py_id() == read.py_id()
            && checkpoint.stage == *stage
            && (*stage == ProjectIRCaptureStage::Lateral
                || (*stage == ProjectIRCaptureStage::Joined) == joined)
            && checkpoint.output.py_id() == output.py_id()
            && as_map(&checkpoint.bindings) == as_map(bindings)
            && edge.fields == *fields
            && nulling_ok;
        let environment = &facts
            .get(&r#use.inner.py_id())
            .ok_or_else(key_error)?
            .captured_value_types;
        let reads = match r#use.inner.authored_block {
            Some(Block::LetRelationDef(r#let)) => captured_field_reads(ast, r#let),
            Some(Block::BlockRelationDef(block)) => {
                pietto_project_core::_project::relation_captures::_captured_reads(
                    ast,
                    &[ast.get(block).body.raw()],
                )
            }
            None => {
                return Err(type_error(
                    "AttributeError: 'NoneType' object has no attribute 'body'",
                ));
            }
        };
        let evidence = output.field_evidence();
        for read_node in reads {
            let node = ast.get(read_node);
            if i64::from(node.ordinal) != r#use.ordinal {
                continue;
            }
            let named: Vec<i64> = fields
                .iter()
                .copied()
                .filter(|&i| py_index(&evidence, i).is_ok_and(|e| e.name == node.field))
                .collect();
            let [position] = named.as_slice() else {
                continue;
            };
            let field = py_index(&evidence, *position)?;
            // As check types a captured field: one typed by a shape is that shape, and an output of
            // a relation over a JOIN may still be None, or unknown to be, where completion proves
            // that it is not.
            let expected =
                |nullability| project_row_field_to_semantic_value_type(field, nullability, true);
            use ProjectRowFieldNullability::{NonNull, Nullable, Unknown};
            let nullability = if nulled.contains(&ordinal) {
                Nullable
            } else {
                field.nullability
            };
            let wider: &[_] = if nullability == NonNull {
                &[Nullable, Unknown]
            } else {
                &[]
            };
            valid = valid
                && matches!(environment.get(&read_node),
                    Some(ValueTypeOrDiagnostic::ValueType(value))
                        if (wider.iter().chain([&nullability]))
                            .any(|nullability| *value == expected(*nullability)));
            captured.push((read_node, Arc::clone(edge), *position));
        }
    }
    let mut order: HashMap<usize, usize> = HashMap::new();
    for (i, edge) in root.capture_uses.iter().enumerate().rev() {
        order.insert(edge.inner.py_id(), i);
    }
    let mut keyed = Vec::new();
    for item in captured {
        let span = &ast.get(item.0).span;
        let first = *order.get(&item.1.inner.py_id()).ok_or_else(key_error)?;
        keyed.push(((first, span.line, span.column), item));
    }
    keyed.sort_by_key(|(key, _)| *key);
    valid = valid
        && root.captured_fields.len() == keyed.len()
        && root
            .captured_fields
            .iter()
            .zip(&keyed)
            .all(|(item, (_, (node, edge, i)))| {
                item.expression == *node && Arc::ptr_eq(&item.capture, edge) && item.position == *i
            });
    if !valid {
        _record(
            issues,
            ProjectIRQueryBlockVerificationIssueKind::CaptureUse,
            None,
        );
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:1249`
pub fn _historical_edge(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    semantic: &ProjectExistingEffectiveOutput,
) -> Option<Arc<ProjectIRCrossRelationEdge>> {
    let mut matches = root
        .base_plan
        .cross_relation_edges
        .iter()
        .filter(|edge| Arc::ptr_eq(&edge.consumer, &semantic.fragment));
    match (matches.next(), matches.next()) {
        (Some(edge), None) => Some(Arc::clone(edge)),
        _ => None,
    }
}

/// py: `_project/project_query_block_ir_verification.py:1261`
pub fn _verify_historical_reuse(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    _ast: &Ast,
) -> Result<(), PyError> {
    use ProjectIRQueryBlockVerificationIssueKind as K;
    for entry in &root.entries {
        match entry {
            ProjectIRQueryBlockEntry::ProjectIRReusedEffectiveOutput(entry) => {
                let semantic = &entry.semantic_entry;
                if !Arc::ptr_eq(&entry.active_output, &semantic.output)
                    || !Arc::ptr_eq(&entry.active_properties.relational, &semantic.properties)
                    || !Arc::ptr_eq(&entry.ending_allocation, &entry.starting_allocation)
                {
                    _record(
                        issues,
                        K::HistoricalReuse,
                        Some(&semantic.output.occurrence),
                    );
                    return Ok(());
                }
                if semantic.dependencies.is_empty() {
                    continue;
                }
                if semantic.dependencies.len() != 1 {
                    _record(issues, K::HistoricalReuse, None);
                    return Ok(());
                }
                let producer = _entry_for_owner(root, &semantic.dependencies[0].target);
                let edge = _historical_edge(root, semantic);
                let active = _active_output(producer.as_ref());
                let same = match (&edge, &active) {
                    (Some(edge), Some(active)) => Arc::ptr_eq(&edge.r#use.output, active),
                    _ => false,
                };
                if !same {
                    _record(
                        issues,
                        K::HistoricalReuse,
                        edge.as_ref().map(|edge| &edge.r#use as &dyn _Subject),
                    );
                    return Ok(());
                }
            }
            ProjectIRQueryBlockEntry::ProjectIRReboundExistingOutput(entry) => {
                let semantic = &entry.semantic_entry;
                let edge = _historical_edge(root, semantic);
                let producer = _entry_for_owner(root, &entry.relation_input.dependency.target);
                let active = _active_output(producer.as_ref());
                let invalid = match (&edge, &active) {
                    (None, _) | (_, None) => true,
                    (Some(edge), Some(active)) => {
                        Arc::ptr_eq(&edge.r#use.output, active)
                            || Arc::ptr_eq(&entry.rebuilt_fragment, &semantic.fragment)
                            || !Arc::ptr_eq(
                                &entry.rebuilt_fragment.semantic_facts(),
                                &semantic.fragment.semantic_facts(),
                            )
                            || !Arc::ptr_eq(&entry.relation_input.r#use.output, active)
                            || !Arc::ptr_eq(
                                &entry.relation_input.producer.relational.output.occurrence(),
                                active,
                            )
                            || !entry.relation_input.compatibility.satisfied()
                    }
                };
                if invalid {
                    _record(
                        issues,
                        K::HistoricalReuse,
                        Some(&entry.relation_input.r#use),
                    );
                    return Ok(());
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:1321`
pub fn _joined_external_uses(
    entry: &ProjectCompletedEffectiveOutput,
) -> Vec<Arc<ProjectIRJoinInputUseOccurrence>> {
    let ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) = &entry.root else {
        return Vec::new();
    };
    let row_source = root
        .window_stage
        .input_aggregation
        .input_filter
        .joined_semantics
        .row_source();
    let region = &row_source.region;
    region
        .joins
        .iter()
        .flat_map(|join| join.input_uses.iter())
        .filter(|r#use| {
            !region
                .joins
                .iter()
                .any(|join| Arc::ptr_eq(&r#use.output.producer, &join.node))
        })
        .cloned()
        .collect()
}

/// py: `_project/project_query_block_ir_verification.py:1337`
pub fn _owner_for_external_use(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    r#use: &ProjectIRJoinInputUseOccurrence,
) -> Option<Arc<ProjectDeclarationOccurrence>> {
    let ProjectIROutputAnchor::ProjectIRRelationAnchor(anchor) = &r#use.output.anchor else {
        return None;
    };
    let mut matches = root
        .owners
        .iter()
        .filter(|owner| *anchor.identity.identity == *owner.identity);
    match (matches.next(), matches.next()) {
        (Some(owner), None) => Some(Arc::clone(owner)),
        _ => None,
    }
}

/// py: `_project/project_query_block_ir_verification.py:1350`
pub fn _stale_external_uses(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    semantic: &ProjectCompletedEffectiveOutput,
) -> Vec<Arc<ProjectIRJoinInputUseOccurrence>> {
    _joined_external_uses(semantic)
        .into_iter()
        .filter(|r#use| {
            let active = _owner_for_external_use(root, r#use)
                .and_then(|owner| _entry_for_owner(root, &owner));
            !_active_output(active.as_ref()).is_some_and(|o| Arc::ptr_eq(&o, &r#use.output))
        })
        .collect()
}

/// py: `_project/project_query_block_ir_verification.py:1363`
pub fn _verify_join_reuse(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    _ast: &Ast,
) -> Result<(), PyError> {
    use ProjectEffectiveOutputCompletionEntry as S;
    use ProjectIRQueryBlockEntry as E;
    use ProjectIRQueryBlockTerminalReason as Reason;
    use ProjectIRQueryBlockVerificationIssueKind as K;
    for entry in &root.entries {
        let semantic = match entry {
            E::ProjectIRCompletedQueryBlockOutput(e) => Arc::clone(&e.semantic_entry),
            E::ProjectIRQueryBlockTerminal(t) => match &t.semantic_entry {
                S::ProjectCompletedEffectiveOutput(s) => Arc::clone(s),
                _ => continue,
            },
            _ => continue,
        };
        let ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(joined) = &semantic.root else {
            continue;
        };
        match entry {
            E::ProjectIRCompletedQueryBlockOutput(e) if e.join_prefix.is_some() => continue,
            E::ProjectIRQueryBlockTerminal(t)
                if matches!(
                    t.reason,
                    Reason::InvalidSingleMatch
                        | Reason::ActiveInputsIrNonConcrete
                        | Reason::ActiveUpstreamIrNonConcrete
                ) =>
            {
                continue;
            }
            _ => {}
        }
        let stale = _stale_external_uses(root, &semantic);
        match entry {
            E::ProjectIRCompletedQueryBlockOutput(e) => {
                let final_output = &joined
                    .window_stage
                    .input_aggregation
                    .input_filter
                    .joined_semantics
                    .final_output();
                let same = matches!(&e.source_properties.output,
                    ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(o) if Arc::ptr_eq(o, final_output));
                if !stale.is_empty() || !same {
                    _record(
                        issues,
                        K::JoinReuse,
                        stale.first().map(|u| u as &dyn _Subject),
                    );
                    return Ok(());
                }
            }
            E::ProjectIRQueryBlockTerminal(t)
                if t.reason == Reason::EffectiveJoinInputRebindUnsupported =>
            {
                let same = matches!(&t.blocker,
                    ProjectIRQueryBlockTerminalBlocker::JoinInputUses(uses) if _same_objects(uses, &stale));
                if stale.is_empty() || !same {
                    _record(issues, K::JoinReuse, None);
                    return Ok(());
                }
            }
            _ if stale.is_empty() => {
                _record(issues, K::JoinReuse, None);
                return Ok(());
            }
            _ => {}
        }
    }
    Ok(())
}

/// An expected operator's evidence (Python `object`): compared by identity, except DISTINCT's
/// semantic and WINDOW_EVALUATION's `(selected, hidden)` tuple.
#[derive(Clone)]
pub enum _ExpectedEvidence {
    Evidence(ProjectIRQueryBlockOperatorEvidence),
    Distinct(Arc<ProjectDistinct>),
    Window(
        Vec<ProjectIRQueryBlockWindowSelectedEvidence>,
        Vec<ProjectIRQueryBlockWindowHiddenEvidence>,
    ),
}

/// `use` of a completed entry as a combined use (it carries `slot` and `output`).
fn entry_use(
    item: &crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrence,
) -> ProjectIRQueryBlockCombinedUse {
    use crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrence as U;
    match item {
        U::ProjectIRUseOccurrence(u) => {
            ProjectIRQueryBlockCombinedUse::ProjectIRUseOccurrence(u.clone())
        }
        U::ProjectIROperatorFlowUseOccurrence(u) => {
            ProjectIRQueryBlockCombinedUse::ProjectIROperatorFlowUseOccurrence(u.clone())
        }
    }
}

/// py: `_project/project_query_block_ir_verification.py:1416`
pub fn _expected_operator_specs(
    semantic: &Arc<ProjectCompletedEffectiveOutput>,
    ast: &Ast,
) -> Result<Vec<(ProjectIRQueryBlockOperatorKind, _ExpectedEvidence)>, PyError> {
    use _ExpectedEvidence as X;
    use ProjectIRLogicalOperatorKind as L;
    use ProjectIRQueryBlockOperatorEvidence as Ev;
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::_project::project_final_outputs::{
        ProjectNoJoinQualifyKind, ProjectNoJoinWhereKind,
    };
    use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode as M;
    use pietto_project_core::_project::project_joined_qualify::ProjectJoinedQualifyStageKind;
    use pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowFilterKind;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    let logical = ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind;
    let extension = ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind;
    let mut values = Vec::new();
    match &semantic.root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) => {
            let window = &root.window_stage;
            let aggregation = &window.input_aggregation;
            let input_filter = &aggregation.input_filter;
            if input_filter.kind == ProjectJoinedRowFilterKind::AuthoredWhere {
                values.push((
                    logical(L::RowFilter),
                    X::Evidence(Ev::ProjectConcreteJoinedRowFilter(input_filter.clone())),
                ));
            }
            if aggregation.mode != M::Absent {
                values.push((
                    logical(L::GroupAggregate),
                    X::Evidence(Ev::ProjectConcreteJoinedAggregation(aggregation.clone())),
                ));
            }
            if let Some(satisfying) = &aggregation.satisfying {
                values.push((
                    logical(L::ResultFilter),
                    X::Evidence(Ev::ProjectJoinedSatisfyingAnalysis(satisfying.clone())),
                ));
            }
            if !window.computations.is_empty() || !root.hidden_computations.is_empty() {
                values.push((
                    logical(L::WindowEvaluation),
                    X::Window(
                        window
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
                    ),
                ));
            }
            if root.kind == ProjectJoinedQualifyStageKind::AuthoredQualify {
                values.push((
                    extension(ProjectIRQueryBlockOperatorExtensionKind::Qualify),
                    X::Evidence(Ev::ProjectConcreteJoinedQualify(root.clone())),
                ));
            }
        }
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
            let replay = || X::Evidence(Ev::ProjectConcreteNoJoinReplay(root.clone()));
            values.push((logical(L::RelationInput), replay()));
            if root.r#where.kind == ProjectNoJoinWhereKind::AuthoredWhere {
                values.push((logical(L::RowFilter), replay()));
            }
            if root.mode != M::Absent {
                values.push((logical(L::GroupAggregate), replay()));
            }
            let satisfying = match root.owner.definition {
                O::Definition(D::TableDef(id)) => ast.get(id).satisfying_clause.is_some(),
                O::Definition(D::QueryDef(id)) => ast.get(id).satisfying_clause.is_some(),
                _ => {
                    return Err(type_error(
                        "Replay operator sequence requires a derived owner.",
                    ));
                }
            };
            if satisfying {
                values.push((logical(L::ResultFilter), replay()));
            }
            if !root.window_outputs.is_empty() || !root.qualify.hidden_attempts.is_empty() {
                values.push((
                    logical(L::WindowEvaluation),
                    X::Window(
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
                    ),
                ));
            }
            if root.qualify.kind == ProjectNoJoinQualifyKind::AuthoredQualify {
                values.push((
                    extension(ProjectIRQueryBlockOperatorExtensionKind::Qualify),
                    replay(),
                ));
            }
        }
    }
    values.push((
        logical(L::FinalProjection),
        X::Evidence(Ev::ProjectCompletedEffectiveOutput(semantic.clone())),
    ));
    if let Some(distinct) = &semantic.row_domain.distinct {
        values.push((
            extension(ProjectIRQueryBlockOperatorExtensionKind::Distinct),
            X::Distinct(distinct.clone()),
        ));
    }
    if let Some(ordering) = &semantic.ordering {
        values.push((
            logical(L::RelationOrdering),
            X::Evidence(Ev::ProjectRelationOrdering(ordering.clone())),
        ));
    }
    if let Some(limit) = &semantic.limit {
        values.push((
            logical(L::Limit),
            X::Evidence(Ev::ProjectRelationLimit(limit.clone())),
        ));
    }
    Ok(values)
}

/// py: `_project/project_query_block_ir_verification.py:1482`
pub fn _evidence_matches(
    operator: &Arc<ProjectIRQueryBlockOperatorOccurrence>,
    semantic: &Arc<ProjectCompletedEffectiveOutput>,
    expected: &_ExpectedEvidence,
) -> bool {
    use ProjectIRQueryBlockOperatorEvidence as Ev;
    match expected {
        _ExpectedEvidence::Distinct(expected) => {
            matches!(&operator.evidence,
                Ev::ProjectIRDistinctComparison(e) if Arc::ptr_eq(&e.semantic, expected))
                && semantic
                    .row_domain
                    .distinct
                    .as_ref()
                    .is_some_and(|d| Arc::ptr_eq(d, expected))
        }
        _ExpectedEvidence::Window(selected, hidden) => {
            matches!(&operator.evidence,
                Ev::ProjectIRQueryBlockWindowEvidence(e)
                    if Arc::ptr_eq(&e.completed_output, semantic)
                        && _same_objects(&e.selected, selected)
                        && _same_objects(&e.hidden, hidden))
        }
        _ExpectedEvidence::Evidence(expected) => operator.evidence.py_id() == expected.py_id(),
    }
}

/// py: `_project/project_query_block_ir_verification.py:1514`
pub fn _verify_operator_sequence(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    ast: &Ast,
) -> Result<(), PyError> {
    use ProjectIRQueryBlockEntry as E;
    use ProjectIRQueryBlockVerificationIssueKind as K;
    let logical = ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind;
    for entry in &root.entries {
        let entry = match entry {
            E::ProjectIRReboundExistingOutput(entry) => {
                let original = &entry.semantic_entry.fragment.logical_stage.operators;
                let rebuilt = &entry.rebuilt_fragment.logical_stage.operators;
                let valid = original.len() == rebuilt.len()
                    && rebuilt.iter().zip(original).all(|(actual, retained)| {
                        actual.kind == retained.kind
                            && Arc::ptr_eq(&actual.evidence, &retained.evidence)
                            && *actual.node.anchor.identity == *retained.node.anchor.identity
                    });
                if !valid {
                    // A logical operator occurrence names no coordinate.
                    _record(issues, K::OperatorSequence, None);
                    return Ok(());
                }
                continue;
            }
            E::ProjectIRCompletedQueryBlockOutput(entry) => entry,
            _ => continue,
        };
        let expected = _expected_operator_specs(&entry.semantic_entry, ast)?;
        if entry.operators.len() != expected.len()
            || !entry
                .operators
                .iter()
                .zip(&expected)
                .all(|(item, (kind, _))| item.kind == *kind)
        {
            _record(
                issues,
                K::OperatorSequence,
                entry.operators.first().map(|o| o as &dyn _Subject),
            );
            return Ok(());
        }
        let kinds: Vec<ProjectIRQueryBlockOperatorKind> = entry
            .operators
            .iter()
            .map(|item| item.kind.clone())
            .collect();
        if matches!(
            entry.semantic_entry.root,
            ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_)
        ) && kinds.contains(&logical(ProjectIRLogicalOperatorKind::RelationInput))
        {
            _record(
                issues,
                K::OperatorSequence,
                Some(py_index(&entry.operators, 0)? as &dyn _Subject),
            );
            return Ok(());
        }
        let qualify_positions: Vec<usize> = kinds
            .iter()
            .enumerate()
            .filter(|(_, kind)| {
                **kind
                    == ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind(
                        ProjectIRQueryBlockOperatorExtensionKind::Qualify,
                    )
            })
            .map(|(position, _)| position)
            .collect();
        if let Some(&first) = qualify_positions.first() {
            let invalid = qualify_positions.len() != 1
                || first == 0
                || kinds[first - 1] != logical(ProjectIRLogicalOperatorKind::WindowEvaluation)
                || *py_index(&kinds, first as i64 + 1)?
                    != logical(ProjectIRLogicalOperatorKind::FinalProjection);
            if invalid {
                _record(
                    issues,
                    K::OperatorSequence,
                    Some(&entry.operators[first] as &dyn _Subject),
                );
                return Ok(());
            }
        }
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:1580`
pub fn _verify_semantic_evidence(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    ast: &Ast,
) -> Result<(), PyError> {
    use crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateOperator as A;
    use crate::py::ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtc4531f8 as Source;
    use ProjectIRLogicalOperatorKind as L;
    use ProjectIRQueryBlockOperatorEvidence as Ev;
    use ProjectIRQueryBlockVerificationIssueKind as K;
    let logical = ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind;
    for entry in &root.entries {
        let ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
            continue;
        };
        let semantic = &entry.semantic_entry;
        let expected = _expected_operator_specs(semantic, ast)?;
        if expected.len() != entry.operators.len()
            || entry
                .operators
                .iter()
                .zip(&expected)
                .any(|(operator, (_, evidence))| !_evidence_matches(operator, semantic, evidence))
        {
            _record(
                issues,
                K::SemanticEvidence,
                entry.operators.first().map(|o| o as &dyn _Subject),
            );
            return Ok(());
        }
        let group_operators: Vec<&Arc<ProjectIRQueryBlockOperatorOccurrence>> = entry
            .operators
            .iter()
            .filter(|item| item.kind == logical(L::GroupAggregate))
            .collect();
        if group_operators.len() != entry.aggregate_contexts.len()
            || entry
                .aggregate_contexts
                .iter()
                .zip(&group_operators)
                .any(|(context, operator)| {
                    !matches!(&context.operator,
                        A::ProjectIRQueryBlockOperatorOccurrence(o) if Arc::ptr_eq(o, operator))
                })
        {
            _record(
                issues,
                K::SemanticEvidence,
                group_operators.first().map(|o| *o as &dyn _Subject),
            );
            return Ok(());
        }
        for operator in &entry.operators {
            if operator.kind
                == ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind(
                    ProjectIRQueryBlockOperatorExtensionKind::Distinct,
                )
            {
                let incoming: Vec<Arc<ProjectIROutputValueOccurrence>> = entry
                    .uses
                    .iter()
                    .map(entry_use)
                    .filter(|r#use| Arc::ptr_eq(&r#use.slot().consumer, &operator.node))
                    .map(|r#use| r#use.output().clone())
                    .collect();
                let valid = match &operator.evidence {
                    Ev::ProjectIRDistinctComparison(comparison) => {
                        let input = &comparison.input_output;
                        let fields = comparison.fields();
                        incoming.len() == 1
                            && Arc::ptr_eq(&incoming[0], &input.occurrence)
                            && entry
                                .row_outputs
                                .iter()
                                .any(|output| Arc::ptr_eq(output, input))
                            && input.row_shape.operator.kind == logical(L::FinalProjection)
                            && matches!(&input.row_shape.operator.evidence,
                                Ev::ProjectCompletedEffectiveOutput(e) if Arc::ptr_eq(e, semantic))
                            && fields.len() == semantic.fields.len()
                            && fields
                                .iter()
                                .zip(&semantic.fields)
                                .all(|(field, selected)| {
                                    field.semantic_source.py_id() == selected.py_id()
                                        && field
                                            .final_identity
                                            .as_ref()
                                            .is_some_and(|i| Arc::ptr_eq(i, &selected.identity))
                                })
                    }
                    _ => false,
                };
                if !valid {
                    _record(issues, K::SemanticEvidence, Some(operator as &dyn _Subject));
                    return Ok(());
                }
            }
            let owned: Vec<_> = entry
                .scalar_outputs
                .iter()
                .filter(|scalar| Arc::ptr_eq(&scalar.occurrence.producer, &operator.node))
                .collect();
            let valid = if operator.kind == logical(L::WindowEvaluation) {
                matches!(&operator.evidence,
                    Ev::ProjectIRQueryBlockWindowEvidence(e) if owned.len() == e.selected.len())
            } else if operator.kind == logical(L::FinalProjection) {
                owned.len() == semantic.fields.len()
                    && owned
                        .iter()
                        .zip(&semantic.fields)
                        .all(|(scalar, completed)| {
                            matches!(&scalar.semantic_source,
                            Source::ProjectCompletedOutputField(f) if Arc::ptr_eq(f, completed))
                                && scalar
                                    .final_identity
                                    .as_ref()
                                    .is_some_and(|i| Arc::ptr_eq(i, &completed.identity))
                        })
            } else {
                owned.is_empty()
            };
            if !valid {
                _record(issues, K::SemanticEvidence, Some(operator as &dyn _Subject));
                return Ok(());
            }
        }
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:1697` (a `zip(strict=True)` length
/// mismatch in the entry loops is recorded as invalid: the pass records the same coordinate-free
/// issue either way)
pub fn _verify_structural_endpoints(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    _ast: &Ast,
) -> Result<(), PyError> {
    use pietto_project_core::_project::project_ir::ProjectIRStructuralUseOccurrence as S;
    use pietto_project_core::_project::project_ir_verification::{
        _verify_cross_relation_endpoints, _verify_operator_flow,
    };
    use std::collections::HashSet;
    let (nodes, outputs, uses) = _combined_parts(root);
    let slots: Vec<Arc<ProjectIRInputSlotOccurrence>> = root
        .base_plan
        .structural_stage
        .input_slots
        .iter()
        .chain(&root.structural.input_slots)
        .cloned()
        .collect();
    // Each historical use reads exactly the output its Phase-62 owner names: a relation read its
    // edge producer's root at the edge slot and an operator flow its previous operator's row.
    let mut historical = Vec::new();
    _verify_cross_relation_endpoints(&root.base_plan, &mut historical);
    _verify_operator_flow(&root.base_plan, &mut historical);
    let node_ids: HashSet<usize> = nodes.iter().map(PyId::py_id).collect();
    let output_ids: HashSet<usize> = outputs.iter().map(PyId::py_id).collect();
    let slot_ids: HashSet<usize> = slots.iter().map(PyId::py_id).collect();
    let mut valid = historical.is_empty()
        && nodes.iter().map(|n| &n.r#ref).collect::<HashSet<_>>().len() == nodes.len()
        && outputs.iter().map(|o| &o.r#ref).collect::<HashSet<_>>().len() == outputs.len()
        && slots.iter().map(|s| &s.r#ref).collect::<HashSet<_>>().len() == slots.len()
        && uses.iter().map(|u| u.r#ref()).collect::<HashSet<_>>().len() == uses.len()
        && outputs.iter().all(|o| node_ids.contains(&o.producer.py_id()))
        && slots.iter().all(|s| node_ids.contains(&s.consumer.py_id()))
        && uses.iter().all(|u| {
            output_ids.contains(&u.output().py_id()) && slot_ids.contains(&u.slot().py_id())
        })
        // Base-plan relation reads follow declaration order, so a read of a later declaration
        // points backwards; acyclicity covers them.
        && root.base_plan.structural_stage.uses.iter().all(|u| match u {
            S::ProjectIRUseOccurrence(_) => true,
            S::ProjectIROperatorFlowUseOccurrence(u) => {
                u.output.producer.r#ref.position < u.slot.consumer.r#ref.position
            }
        })
        && _combined_parts_new_uses(root).iter().all(|u| {
            u.output().producer.r#ref.position < u.slot().consumer.r#ref.position
        })
        && uses.iter().map(|u| &u.slot().r#ref).collect::<HashSet<_>>().len() == uses.len();
    for entry in &root.entries {
        // Each new operator reads exactly the row before it.
        match entry {
            ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) if valid => {
                let mut incoming = vec![entry.source_properties.output.occurrence()];
                incoming.extend(
                    entry.row_outputs[..entry.row_outputs.len().saturating_sub(1)]
                        .iter()
                        .map(|o| o.occurrence.clone()),
                );
                valid = entry.operators.len() == entry.input_slots.len()
                    && entry.operators.len() == entry.uses.len()
                    && entry.operators.len() == incoming.len()
                    && (0..entry.operators.len()).all(|i| {
                        let r#use = entry_use(&entry.uses[i]);
                        let slot = &entry.input_slots[i];
                        Arc::ptr_eq(r#use.slot(), slot)
                            && Arc::ptr_eq(&slot.consumer, &entry.operators[i].node)
                            && slot.input_ordinal == 0
                            && Arc::ptr_eq(r#use.output(), &incoming[i])
                    });
            }
            ProjectIRQueryBlockEntry::ProjectIRReboundExistingOutput(entry) if valid => {
                let fragment = &entry.rebuilt_fragment;
                let operators = fragment.logical_stage.operators.get(1..).unwrap_or(&[]);
                let fragment_uses = &fragment.structural_stage.uses;
                let row_outputs = _rebound_row_outputs(entry);
                let incoming = &row_outputs[..row_outputs.len().saturating_sub(1)];
                valid = operators.len() == fragment_uses.len()
                    && operators.len() == incoming.len()
                    && (0..operators.len()).all(|i| {
                        let (slot, output) = match &fragment_uses[i] {
                            S::ProjectIRUseOccurrence(u) => (&u.slot, &u.output),
                            S::ProjectIROperatorFlowUseOccurrence(u) => (&u.slot, &u.output),
                        };
                        Arc::ptr_eq(&slot.consumer, &operators[i].node)
                            && Arc::ptr_eq(output, &incoming[i].occurrence)
                    });
            }
            _ => {}
        }
    }
    if !valid {
        _record(
            issues,
            ProjectIRQueryBlockVerificationIssueKind::StructuralEndpoint,
            None,
        );
    }
    Ok(())
}

/// `root.structural.uses` as combined uses.
fn _combined_parts_new_uses(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
) -> Vec<ProjectIRQueryBlockCombinedUse> {
    use crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrenceEtc55a1aa as U;
    use ProjectIRQueryBlockCombinedUse as C;
    root.structural
        .uses
        .iter()
        .map(|item| match item {
            U::ProjectIRUseOccurrence(u) => C::ProjectIRUseOccurrence(u.clone()),
            U::ProjectIROperatorFlowUseOccurrence(u) => {
                C::ProjectIROperatorFlowUseOccurrence(u.clone())
            }
            U::ProjectIRJoinInputUseOccurrence(u) => C::ProjectIRJoinInputUseOccurrence(u.clone()),
            U::ProjectIRSetInputUseOccurrence(u) => C::ProjectIRSetInputUseOccurrence(u.clone()),
        })
        .collect()
}

/// py: `_project/project_query_block_ir_verification.py:1769`
pub fn _verify_row_shapes(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    _ast: &Ast,
) -> Result<(), PyError> {
    use ProjectIRQueryBlockVerificationIssueKind as K;
    for entry in &root.entries {
        let ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
            continue;
        };
        for (operator, output) in entry.operators.iter().zip(&entry.row_outputs) {
            let fields = &output.row_shape.fields;
            if !Arc::ptr_eq(&output.row_shape.operator, operator)
                || !fields
                    .iter()
                    .map(|f| f.field_position)
                    .eq(0..fields.len() as i64)
                || fields.iter().any(|field| {
                    !field.nulling_joins.is_empty()
                        && field.effective_nullability != ProjectRowFieldNullability::Nullable
                })
            {
                _record(issues, K::RowShape, Some(&output.occurrence));
                return Ok(());
            }
            let valid = if operator.kind
                == ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(
                    ProjectIRLogicalOperatorKind::FinalProjection,
                ) {
                let completed_fields = &entry.semantic_entry.fields;
                fields.len() == completed_fields.len()
                    && fields
                        .iter()
                        .zip(completed_fields)
                        .all(|(field, completed)| {
                            Arc::ptr_eq(&field.evidence, &completed.field)
                                && field.semantic_source.py_id() == completed.py_id()
                                && field
                                    .final_identity
                                    .as_ref()
                                    .is_some_and(|i| Arc::ptr_eq(i, &completed.identity))
                        })
            } else {
                fields.iter().all(|field| field.final_identity.is_none())
            };
            if !valid {
                _record(issues, K::RowShape, Some(&output.occurrence));
                return Ok(());
            }
        }
        zip_strict(&entry.operators, &entry.row_outputs)?;
    }
    Ok(())
}

/// `ProjectIROutputRelationalProperties` (shared).
type Props = Arc<ProjectIROutputRelationalProperties>;
/// A completed or rebound entry (the property passes' owner).
use crate::py::ProjectIRCompletedQueryBlockOutputOrProjectIRReboundExistingOutputEtc7bb4e8 as OwnerEntry;

/// `{value_class: position for position, value_class in enumerate(classes)}` (identity keys;
/// a repeated class keeps its last position).
fn class_positions(
    classes: &[Arc<ProjectIROutputValueClass>],
) -> indexmap::IndexMap<Arc<ProjectIROutputValueClass>, i64> {
    classes
        .iter()
        .enumerate()
        .map(|(position, item)| (item.clone(), position as i64))
        .collect()
}

/// `positions[item]` (a `KeyError` is the pass's `Err`).
fn class_position(
    positions: &indexmap::IndexMap<Arc<ProjectIROutputValueClass>, i64>,
    item: &Arc<ProjectIROutputValueClass>,
) -> Result<i64, PyError> {
    positions
        .get(item)
        .copied()
        .ok_or_else(|| value_error("KeyError: ProjectIROutputValueClass"))
}

/// `values.sort(key=min)` on non-empty signatures, then the tuple.
fn sorted_by_min(mut values: Vec<Vec<i64>>) -> Vec<Vec<i64>> {
    values.sort_by_key(|value| value.iter().min().copied());
    values
}

/// `expression` is a `NameExpr` or `DottedNameExpr`.
fn is_name(expression: pietto_ast::ast_nodes::Expr) -> bool {
    matches!(
        expression,
        pietto_ast::ast_nodes::Expr::NameExpr(_) | pietto_ast::ast_nodes::Expr::DottedNameExpr(_)
    )
}

/// `(class position, selected ordinal)` of each rebound select fact that names exactly one input
/// class (py 2129-2148 and 2250-2268).
fn rebound_projection_matches(
    entry: &ProjectIRReboundExistingOutput,
    incoming: &Props,
    output_count: i64,
    ast: &Ast,
) -> Vec<(usize, i64)> {
    let semantic = entry.rebuilt_fragment.semantic_facts();
    let mut values = Vec::new();
    for fact in &semantic.select_facts {
        if fact.selected_output_ordinal >= output_count {
            continue;
        }
        let sources =
            pietto_project_core::_project::project_ir_relational_properties::historical_select_source(
                ast, fact, &semantic,
            );
        let matches: Vec<usize> = incoming
            .value_classes
            .iter()
            .enumerate()
            .filter(|(_, value_class)| {
                value_class.members.iter().any(|member| {
                    sources
                        .iter()
                        .any(|source| Arc::ptr_eq(source, &member.evidence))
                })
            })
            .map(|(position, _)| position)
            .collect();
        if matches.len() == 1 {
            values.push((matches[0], fact.selected_output_ordinal));
        }
    }
    values
}

/// `len(entry.active_output.row_shape.fields)` of a rebound entry.
fn rebound_output_count(entry: &ProjectIRReboundExistingOutput) -> i64 {
    ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(entry.active_output.clone())
        .row_fields()
        .len() as i64
}

/// py: `_project/project_query_block_ir_verification.py:1825`
pub fn _class_signatures(properties: &Props) -> Vec<Vec<i64>> {
    properties
        .value_classes
        .iter()
        .map(|value_class| {
            value_class
                .members
                .iter()
                .map(|member| member.field_position)
                .collect()
        })
        .collect()
}

/// py: `_project/project_query_block_ir_verification.py:1834`. A nested relation has no
/// equality, so it is in no value class (D-S04-3).
pub fn _nested_positions(properties: &Props) -> std::collections::BTreeSet<i64> {
    properties
        .fields
        .iter()
        .filter(|field| {
            field.evidence.resolved_type.kind == ProjectResolvedTypeKind::NestedRelation
        })
        .map(|field| field.field_position)
        .collect()
}

/// py: `_project/project_query_block_ir_verification.py:1844` (`min()` of an empty class is
/// CPython's `ValueError`)
pub fn _property_shape_valid(properties: &Props) -> Result<bool, PyError> {
    let row_fields = properties.output.row_fields();
    let fields = &properties.fields;
    if fields.len() != row_fields.len()
        || fields.iter().enumerate().any(|(position, field)| {
            field.field_position != position as i64
                || !Arc::ptr_eq(&field.evidence, &row_fields[position].0)
        })
    {
        return Ok(false);
    }
    let nested = _nested_positions(properties);
    let classed: Vec<&Arc<ProjectIROutputFieldOccurrence>> = fields
        .iter()
        .filter(|field| !nested.contains(&field.field_position))
        .collect();
    let members: Vec<&Arc<ProjectIROutputFieldOccurrence>> = properties
        .value_classes
        .iter()
        .flat_map(|value_class| value_class.members.iter())
        .collect();
    if members.len() != classed.len()
        || members
            .iter()
            .map(|member| member.py_id())
            .collect::<std::collections::HashSet<_>>()
            .len()
            != classed.len()
        || !classed
            .iter()
            .all(|field| members.iter().any(|member| Arc::ptr_eq(member, field)))
    {
        return Ok(false);
    }
    let minimums = properties
        .value_classes
        .iter()
        .map(|value_class| {
            value_class
                .members
                .iter()
                .map(|member| member.field_position)
                .min()
                .ok_or_else(|| value_error("min() iterable argument is empty"))
        })
        .collect::<Result<Vec<i64>, PyError>>()?;
    let mut sorted = minimums.clone();
    sorted.sort();
    Ok(minimums == sorted)
}

/// py: `_project/project_query_block_ir_verification.py:1877`. Dependencies that nothing has read
/// do not exist: no check computes them.
pub fn _fd_index_valid(properties: &Props) -> Result<bool, PyError> {
    use pietto_project_core::_project::project_value_fds::Mask;
    if properties.fd_index_deferred() {
        return Ok(true);
    }
    let index = &properties.fd_index;
    let classes = &properties.value_classes;
    let positions = class_positions(classes);
    if !index.output.is(&properties.output)
        || !_same_objects(&index.universe, classes)
        || !_same_objects(&index.facts, &properties.fds)
        || index.positions != positions
    {
        return Ok(false);
    }
    let sum = |items: &[Arc<ProjectIROutputValueClass>]| -> Result<Mask, PyError> {
        let places: Result<Vec<_>, PyError> = (items.iter())
            .map(|item| Ok(class_position(&positions, item)? as usize))
            .collect();
        Ok(Mask::sum(places?))
    };
    for (rules, strength) in [
        (&index.strict_rules, ProjectRowUniquenessStrength::Strict),
        (&index.lax_rules, ProjectRowUniquenessStrength::Lax),
    ] {
        let facts: Vec<_> = properties
            .fds
            .iter()
            .filter(|fact| fact.strength == strength)
            .collect();
        if rules.len() != facts.len() {
            return Ok(false);
        }
        for (rule, fact) in rules.iter().zip(facts) {
            if !Arc::ptr_eq(&rule.fact, fact)
                || rule.lhs_mask != sum(&fact.determinants)?
                || rule.rhs_mask != sum(&fact.dependents)?
            {
                return Ok(false);
            }
        }
    }
    let expected_incidents: Vec<Vec<i64>> = (0..classes.len())
        .map(|position| {
            index
                .strict_rules
                .iter()
                .enumerate()
                .filter(|(_, rule)| rule.lhs_mask.has(position))
                .map(|(rule_position, _)| rule_position as i64)
                .collect()
        })
        .collect();
    Ok(index.incidents == expected_incidents)
}

/// py: `_project/project_query_block_ir_verification.py:1927`
pub fn _preserved_class_signatures(incoming: &Props, output_count: i64) -> Vec<Vec<i64>> {
    let mut values = Vec::new();
    let mut used = std::collections::HashSet::new();
    for value_class in &incoming.value_classes {
        let members: Vec<i64> = value_class
            .members
            .iter()
            .map(|member| member.field_position)
            .filter(|position| *position < output_count)
            .collect();
        if !members.is_empty() {
            used.extend(members.iter().copied());
            values.push(members);
        }
    }
    values.extend(
        (0..output_count)
            .filter(|position| !used.contains(position))
            .map(|position| vec![position]),
    );
    sorted_by_min(values)
}

/// py: `_project/project_query_block_ir_verification.py:1949`
pub fn _input_class_position(incoming: &Props, field_position: i64) -> Option<i64> {
    let matches: Vec<i64> = incoming
        .value_classes
        .iter()
        .enumerate()
        .filter(|(_, value_class)| {
            value_class
                .members
                .iter()
                .any(|member| member.field_position == field_position)
        })
        .map(|(position, _)| position as i64)
        .collect();
    (matches.len() == 1).then(|| matches[0])
}

/// py: `_project/project_query_block_ir_verification.py:1963`
pub fn _query_input_semantic_source(
    entry: &Arc<ProjectIRCompletedQueryBlockOutput>,
    incoming: &Props,
    field_position: i64,
) -> Result<ProjectIRQueryBlockSemanticFieldSource, PyError> {
    match &incoming.output {
        ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(extension) => {
            if let Some(output) = extension_as::<ProjectIRQueryBlockRowOutput>(extension) {
                return Ok(py_index(&output.row_shape.fields, field_position)?
                    .semantic_source
                    .clone());
            }
        }
        ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(_) => {
            let ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(root) =
                &entry.semantic_entry.root
            else {
                return Err(type_error(
                    "JOIN input requires exact joined semantic authority.",
                ));
            };
            let fields = &root.window_stage.input_aggregation.input_filter.fields;
            return Ok(
                ProjectIRQueryBlockSemanticFieldSource::ProjectJoinedRowFieldSemantics(
                    py_index(fields, field_position)?.clone(),
                ),
            );
        }
        ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(_) => {}
    }
    Err(type_error(
        "Completed query-block source requires an exact row output.",
    ))
}

/// py: `_project/project_query_block_ir_verification.py:1980` (callers pass a completed output
/// field, the only type Python does not return `None` for)
pub fn _direct_query_input_position(
    entry: &Arc<ProjectIRCompletedQueryBlockOutput>,
    completed: &Arc<ProjectCompletedOutputField>,
    incoming: &Props,
    ast: &Ast,
) -> Result<Option<i64>, PyError> {
    use ProjectCompletedOutputSource as A;
    use ProjectIRQueryBlockSemanticFieldSource as S;
    use pietto_ast::ast_nodes::{Definition as D, Expr};
    use pietto_project_core::_project::model::ProjectRowFieldProvenanceKind;
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as J;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    let authority = &completed.source;
    let sourced = |id: usize| -> Result<Vec<i64>, PyError> {
        let mut matches = Vec::new();
        for field in &incoming.fields {
            if _query_input_semantic_source(entry, incoming, field.field_position)?.py_id() == id {
                matches.push(field.field_position);
            }
        }
        Ok(matches)
    };
    let matches: Vec<i64> = match &entry.semantic_entry.root {
        ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_) => match authority {
            A::ProjectConcreteJoinedNamespaceExpression(authority) => {
                if !is_name(authority.expression) || authority.resolutions.len() != 1 {
                    return Ok(None);
                }
                let J::ProjectScalarReferenceResolution(resolution) = &authority.resolutions[0]
                else {
                    return Ok(None);
                };
                let Some(target) = &resolution.target else {
                    return Ok(None);
                };
                let mut matches = Vec::new();
                for field in &incoming.fields {
                    if let S::ProjectJoinedRowFieldSemantics(source) =
                        _query_input_semantic_source(entry, incoming, field.field_position)?
                        && Arc::ptr_eq(&source.scalar_field, target)
                    {
                        matches.push(field.field_position);
                    }
                }
                matches
            }
            A::ProjectJoinedStageOutputOccurrence(_) | A::ProjectSelectedWindowResultBinding(_) => {
                sourced(authority.py_id())?
            }
            _ => return Ok(None),
        },
        ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(root) => {
            match authority {
                A::ProjectNoJoinScalarExpression(authority) => {
                    let provenance = completed.field.provenance.as_ref().map(|p| p.kind);
                    // A `let` name that renames an input field reads that field.
                    let expression = match authority.expression {
                        Expr::NameExpr(id)
                            if provenance == Some(ProjectRowFieldProvenanceKind::LetDerived) =>
                        {
                            use pietto_project_core::py::NameExprOrDottedNameExpr as E;
                            match pietto_project_core::_project::aggregate_grouped_clause_facts::_effective_field_let_expression(
                                    ast,
                                    id,
                                    &root.let_scope.binding_expressions,
                                    &Default::default(),
                                ) {
                                    None => return Ok(None),
                                    Some(E::NameExpr(id))
                                        if root
                                            .let_scope
                                            .binding_expressions
                                            .contains_key(&ast.get(id).name) =>
                                    {
                                        return Ok(None);
                                    }
                                    Some(E::NameExpr(id)) => Expr::NameExpr(id),
                                    Some(E::DottedNameExpr(id)) => Expr::DottedNameExpr(id),
                                }
                        }
                        expression => {
                            if provenance != Some(ProjectRowFieldProvenanceKind::DirectProjection)
                                || !is_name(expression)
                            {
                                return Ok(None);
                            }
                            expression
                        }
                    };
                    let name = match expression {
                        Expr::NameExpr(id) => ast.get(id).name.clone(),
                        Expr::DottedNameExpr(id) => {
                            let parts = &ast.get(id).parts;
                            let from = match root.owner.definition {
                                O::Definition(D::TableDef(d)) => ast.get(d).from_clause,
                                O::Definition(D::QueryDef(d)) => ast.get(d).from_clause,
                                _ => return Ok(None),
                            };
                            if parts.len() != 2 {
                                return Ok(None);
                            }
                            let from = ast.get(from);
                            let qualifier = from
                                .binding_name
                                .as_deref()
                                .filter(|name| !name.is_empty())
                                .unwrap_or(&from.source_name);
                            if parts[0] != qualifier {
                                return Ok(None);
                            }
                            parts[1].clone()
                        }
                        _ => return Ok(None),
                    };
                    let target = root.input_schema.fields.get(&name);
                    incoming
                        .fields
                        .iter()
                        .filter(|field| target.is_some_and(|t| Arc::ptr_eq(&field.evidence, t)))
                        .map(|field| field.field_position)
                        .collect()
                }
                A::ProjectNoJoinGroupedOutput(_) | A::ProjectModuleWindowOutputFact(_) => {
                    sourced(authority.py_id())?
                }
                _ => return Ok(None),
            }
        }
    };
    Ok((matches.len() == 1).then(|| matches[0]))
}

/// py: `_project/project_query_block_ir_verification.py:2093`
pub fn _query_projection_class_signatures(
    entry: &Arc<ProjectIRCompletedQueryBlockOutput>,
    incoming: &Props,
    ast: &Ast,
) -> Result<Vec<Vec<i64>>, PyError> {
    let mut members_by_class: Vec<Vec<i64>> = vec![Vec::new(); incoming.value_classes.len()];
    let mut assigned = std::collections::HashSet::new();
    for (output_position, completed) in entry.semantic_entry.fields.iter().enumerate() {
        let Some(input_position) = _direct_query_input_position(entry, completed, incoming, ast)?
        else {
            continue;
        };
        let Some(class_position) = _input_class_position(incoming, input_position) else {
            // A nested GROUP BY key (D73.05) is in no class (D-S04-3).
            if _nested_positions(incoming).contains(&input_position) {
                continue;
            }
            return Ok(Vec::new());
        };
        members_by_class[class_position as usize].push(output_position as i64);
        assigned.insert(output_position as i64);
    }
    let mut values: Vec<Vec<i64>> = members_by_class
        .into_iter()
        .filter(|items| !items.is_empty())
        .collect();
    values.extend(
        (0..entry.semantic_entry.fields.len() as i64)
            .filter(|position| !assigned.contains(position))
            .map(|position| vec![position]),
    );
    Ok(sorted_by_min(values))
}

/// py: `_project/project_query_block_ir_verification.py:2121`
pub fn _historical_projection_class_signatures(
    entry: &Arc<ProjectIRReboundExistingOutput>,
    incoming: &Props,
    ast: &Ast,
) -> Vec<Vec<i64>> {
    let output_count = rebound_output_count(entry);
    let mut members_by_class: Vec<Vec<i64>> = vec![Vec::new(); incoming.value_classes.len()];
    let mut assigned = std::collections::HashSet::new();
    for (class_position, ordinal) in rebound_projection_matches(entry, incoming, output_count, ast)
    {
        members_by_class[class_position].push(ordinal);
        assigned.insert(ordinal);
    }
    let mut values: Vec<Vec<i64>> = members_by_class
        .into_iter()
        .filter(|items| !items.is_empty())
        .collect();
    values.extend(
        (0..output_count)
            .filter(|position| !assigned.contains(position))
            .map(|position| vec![position]),
    );
    sorted_by_min(values)
}

/// py: `_project/project_query_block_ir_verification.py:2157`
pub type _KeySignature = (
    Vec<i64>,
    pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength,
);

/// py: `_project/project_query_block_ir_verification.py:2158`
pub type _FDSignature = (
    Vec<i64>,
    Vec<i64>,
    pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength,
);

/// py: `_project/project_query_block_ir_verification.py:2163`
pub type _VerifiedOperator =
    crate::_project::project_query_block_ir_inspection::ProjectIRQueryBlockInspectionOperator;

/// `operator.kind` of a verified operator.
fn verified_kind(operator: &_VerifiedOperator) -> ProjectIRQueryBlockOperatorKind {
    match operator {
        _VerifiedOperator::ProjectIRLogicalOperatorOccurrence(o) => {
            ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(o.kind)
        }
        _VerifiedOperator::ProjectIRQueryBlockOperatorOccurrence(o) => o.kind.clone(),
    }
}

/// py: `_project/project_query_block_ir_verification.py:2168`
pub fn _actual_key_signatures(properties: &Props) -> Result<Vec<_KeySignature>, PyError> {
    let positions = class_positions(&properties.value_classes);
    properties
        .keys
        .iter()
        .map(|key| {
            Ok((
                key.determinants
                    .iter()
                    .map(|item| class_position(&positions, item))
                    .collect::<Result<_, _>>()?,
                key.strength,
            ))
        })
        .collect()
}

/// Whether the dependencies of `properties`, if anything has read them, are the expected ones.
fn _fds_match(properties: &Props, expected: &[_FDSignature]) -> Result<bool, PyError> {
    Ok(properties.fd_index_deferred() || _actual_fd_signatures(properties)? == expected)
}

/// py: `_project/project_query_block_ir_verification.py:2184`
pub fn _actual_fd_signatures(properties: &Props) -> Result<Vec<_FDSignature>, PyError> {
    let positions = class_positions(&properties.value_classes);
    properties
        .fds
        .iter()
        .map(|fact| {
            Ok((
                fact.determinants
                    .iter()
                    .map(|item| class_position(&positions, item))
                    .collect::<Result<_, _>>()?,
                fact.dependents
                    .iter()
                    .map(|item| class_position(&positions, item))
                    .collect::<Result<_, _>>()?,
                fact.strength,
            ))
        })
        .collect()
}

/// py: `_project/project_query_block_ir_verification.py:2201`
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn _frontier_key_signatures(values: &[_KeySignature]) -> Vec<_KeySignature> {
    use pietto_project_core::_project::project_value_fds::Mask;
    // Repeated positions count once, but keep the first signature verbatim.
    let mut merged: indexmap::IndexMap<(Mask, ProjectRowUniquenessStrength), &_KeySignature> =
        indexmap::IndexMap::new();
    for value in values {
        let fields: Mask = value.0.iter().map(|item| *item as usize).collect();
        merged.entry((fields, value.1)).or_insert(value);
    }
    // At one strength, distinct sets of equal size cannot hide each other.
    let mut groups = merged
        .keys()
        .map(|(fields, strength)| (fields.count(), *strength));
    if let Some(first) = groups.next()
        && groups.all(|group| group == first)
    {
        return merged.into_values().cloned().collect();
    }
    merged
        .iter()
        .enumerate()
        .filter(|(index, (key, _))| {
            let (fields, strength) = key;
            !merged.keys().enumerate().any(|(i, other)| {
                i != *index
                    && (!other.0.is_zero() || fields.is_zero())
                    && fields.covers(&other.0)
                    && (other.1 == ProjectRowUniquenessStrength::Strict || other.1 == *strength)
            })
        })
        .map(|(_, (_, value))| (*value).clone())
        .collect()
}

/// `facts`, then one of each key over the other classes, each once at its first position.
/// Independently: a key adds none where those before it over a part of its own fields together
/// give every class. Of more than `CHAINED_KEYS` keys also none where they lead there in several
/// steps. LAX facts count for a LAX key only.
pub fn _with_key_fd_signatures(
    facts: Vec<_FDSignature>,
    keys: &[_KeySignature],
    width: usize,
) -> Vec<_FDSignature> {
    _with_ended_key_fd_signatures(facts, keys, width, false)
}

/// `_with_key_fd_signatures`; where the keys end, no key leaves its fact to several steps, each
/// STRICT one states only the classes that one step leaves out, and a LAX one, whose fact no
/// proof reads, states nothing.
fn _with_ended_key_fd_signatures(
    facts: Vec<_FDSignature>,
    keys: &[_KeySignature],
    width: usize,
    ends: bool,
) -> Vec<_FDSignature> {
    use pietto_project_core::_project::project_ir_relational_properties::CHAINED_KEYS;
    use pietto_project_core::_project::project_value_fds::Mask;
    let chained = !ends && keys.len() > CHAINED_KEYS;
    let bits = |items: &[i64]| items.iter().map(|item| *item as usize).collect::<Mask>();
    let strict = ProjectRowUniquenessStrength::Strict;
    let mut all: indexmap::IndexMap<_FDSignature, (Mask, Mask)> = facts
        .into_iter()
        .map(|fact| {
            let sides = (bits(&fact.0), bits(&fact.1));
            (fact, sides)
        })
        .collect();
    for (determinants, strength) in keys {
        if ends && *strength != strict {
            continue;
        }
        let own = bits(determinants);
        let mut reached = (all.iter())
            .filter(|((from, _, given), (part, _))| {
                (*given == strict || given == strength)
                    && own.covers(part)
                    && (!from.is_empty() || determinants.is_empty())
            })
            .fold(own.clone(), |reached, (_, (_, to))| reached.or(to));
        let next = |reached: &Mask| {
            all.iter()
                .find(|((_, _, given), (from, to))| {
                    chained
                        && (*given == strict || given == strength)
                        && reached.covers(from)
                        && !reached.covers(to)
                })
                .map(|(_, (_, to))| reached.or(to))
        };
        while let Some(more) = next(&reached) {
            reached = more;
        }
        if (reached.count() as usize) < width {
            let given = if ends { &reached } else { &own };
            let dependents: Vec<i64> = (0..width as i64)
                .filter(|position| !given.has(*position as usize))
                .collect();
            let fact = (determinants.clone(), dependents, *strength);
            let sides = (bits(&fact.0), bits(&fact.1));
            all.insert(fact, sides);
        }
    }
    all.into_keys().collect()
}

/// py: `_at_most_one_row_signatures`. Independently: at most one row is keyed by no column,
/// which determines every value class.
pub fn _at_most_one_row_signatures(
    keys: &[_KeySignature],
    fds: &[_FDSignature],
    width: usize,
) -> (Vec<_KeySignature>, Vec<_FDSignature>) {
    let strict = ProjectRowUniquenessStrength::Strict;
    let fds = _with_key_fd_signatures(fds.to_vec(), &[(Vec::new(), strict)], width);
    let mut keys = keys.to_vec();
    keys.push((Vec::new(), strict));
    (_frontier_key_signatures(&keys), fds)
}

/// py: `_fixed_class_signatures`. Independently: of the rows a WHERE keeps whose conjuncts fix
/// the value classes at `fixed` (to one value, true, or only to NULL, false), a key holds
/// without them, a LAX key only without those fixed to a value, and determines the other
/// classes.
pub fn _fixed_class_signatures(
    keys: &[_KeySignature],
    fds: &[_FDSignature],
    fixed: &indexmap::IndexMap<i64, bool>,
    width: usize,
) -> (Vec<_KeySignature>, Vec<_FDSignature>) {
    let strict = ProjectRowUniquenessStrength::Strict;
    let reduced: Vec<_KeySignature> = keys
        .iter()
        .filter_map(|(determinants, strength)| {
            let rest: Vec<i64> = determinants
                .iter()
                .copied()
                .filter(|p| {
                    !fixed
                        .get(p)
                        .is_some_and(|value| *value || *strength == strict)
                })
                .collect();
            (rest.len() < determinants.len()).then_some((rest, *strength))
        })
        .collect();
    if reduced.is_empty() {
        return (keys.to_vec(), fds.to_vec());
    }
    let fds = _with_key_fd_signatures(fds.to_vec(), &reduced, width);
    let mut keys = keys.to_vec();
    keys.extend(reduced);
    (_frontier_key_signatures(&keys), fds)
}

/// Whether the rows of an operator have the SELECT items: those of a projection do, and in a plan
/// of the project itself those of a window step.
fn selects(kind: &ProjectIRQueryBlockOperatorKind, entry: &OwnerEntry) -> bool {
    use ProjectIRLogicalOperatorKind as L;
    let ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(kind) = kind else {
        return false;
    };
    let rebound = matches!(entry, OwnerEntry::ProjectIRReboundExistingOutput(_));
    *kind == L::FinalProjection || *kind == L::WindowEvaluation && rebound
}

/// py: `_project/project_query_block_ir_verification.py:2225`
pub fn _mapped_class_signatures(
    kind: &ProjectIRQueryBlockOperatorKind,
    owner_entry: &OwnerEntry,
    incoming: &Props,
    output_count: i64,
    ast: &Ast,
) -> Result<Vec<Option<Vec<i64>>>, PyError> {
    if selects(kind, owner_entry) {
        let mut members: Vec<Vec<i64>> = vec![Vec::new(); incoming.value_classes.len()];
        match owner_entry {
            OwnerEntry::ProjectIRCompletedQueryBlockOutput(entry) => {
                for (output_position, completed) in entry.semantic_entry.fields.iter().enumerate() {
                    let Some(input_position) =
                        _direct_query_input_position(entry, completed, incoming, ast)?
                    else {
                        continue;
                    };
                    if let Some(class_position) = _input_class_position(incoming, input_position) {
                        members[class_position as usize].push(output_position as i64);
                    }
                }
            }
            OwnerEntry::ProjectIRReboundExistingOutput(entry) => {
                for (class_position, ordinal) in
                    rebound_projection_matches(entry, incoming, output_count, ast)
                {
                    members[class_position].push(ordinal);
                }
            }
        }
        return Ok(members
            .into_iter()
            .map(|items| (!items.is_empty()).then_some(items))
            .collect());
    }
    Ok(incoming
        .value_classes
        .iter()
        .map(|value_class| {
            let items: Vec<i64> = value_class
                .members
                .iter()
                .map(|member| member.field_position)
                .filter(|position| *position < output_count)
                .collect();
            (!items.is_empty()).then_some(items)
        })
        .collect())
}

/// py: `_project/project_query_block_ir_verification.py:2285`
pub fn _expected_imaged_key_fd_signatures(
    incoming: &Props,
    output: &Props,
    images: &[Option<Vec<i64>>],
    coalesced: bool,
) -> Result<(Vec<_KeySignature>, Vec<_FDSignature>), PyError> {
    let class_signatures = _class_signatures(output);
    let mut target_positions = std::collections::HashMap::new();
    for (position, signature) in class_signatures.iter().enumerate() {
        target_positions.insert(signature, position as i64);
    }
    let image_positions: Vec<Option<i64>> = images
        .iter()
        .map(|image| {
            image
                .as_ref()
                .and_then(|i| target_positions.get(i).copied())
        })
        .collect();
    let incoming_positions = class_positions(&incoming.value_classes);
    let image_of = |item: &Arc<ProjectIROutputValueClass>| -> Result<Option<i64>, PyError> {
        Ok(*py_index(
            &image_positions,
            class_position(&incoming_positions, item)?,
        )?)
    };
    let class_count = output.value_classes.len() as i64;
    let coalesce = |values: &[i64], excluded: &[i64]| -> Vec<i64> {
        (0..class_count)
            .filter(|position| values.contains(position) && !excluded.contains(position))
            .collect()
    };
    let mut candidates: Vec<_KeySignature> = Vec::new();
    for key in &incoming.keys {
        let mapped = key
            .determinants
            .iter()
            .map(&image_of)
            .collect::<Result<Vec<_>, _>>()?;
        let Some(mut determinants) = mapped.into_iter().collect::<Option<Vec<i64>>>() else {
            continue;
        };
        if coalesced {
            determinants = coalesce(&determinants, &[]);
        }
        let mut strict = true;
        for position in &determinants {
            if !py_index(&output.value_classes, *position)?
                .members
                .iter()
                .all(|member| member.effective_nullability == ProjectRowFieldNullability::NonNull)
            {
                strict = false;
                break;
            }
        }
        let strength = if strict {
            ProjectRowUniquenessStrength::Strict
        } else {
            key.strength
        };
        candidates.push((determinants, strength));
    }
    let keys = _frontier_key_signatures(&candidates);
    let mut facts: Vec<_FDSignature> = Vec::new();
    if output.fd_index_deferred() {
        return Ok((keys, facts));
    }
    for fact in &incoming.fds {
        let mapped = fact
            .determinants
            .iter()
            .map(&image_of)
            .collect::<Result<Vec<_>, _>>()?;
        let Some(mut determinants) = mapped.into_iter().collect::<Option<Vec<i64>>>() else {
            continue;
        };
        let mut dependents: Vec<i64> = fact
            .dependents
            .iter()
            .map(&image_of)
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect();
        if coalesced {
            determinants = coalesce(&determinants, &[]);
            dependents = coalesce(&dependents, &determinants);
        }
        if !dependents.is_empty() {
            facts.push((determinants, dependents, fact.strength));
        }
    }
    let facts = _with_key_fd_signatures(facts, &keys, output.value_classes.len());
    Ok((keys, facts))
}

/// `left is right` for two JOIN group keys.
fn joined_key_is(left: &ProjectJoinedAnyGroupKey, right: &ProjectJoinedAnyGroupKey) -> bool {
    ProjectIRAggregateGroupKey::ProjectJoinedAnyGroupKey(left.clone()).is(
        &ProjectIRAggregateGroupKey::ProjectJoinedAnyGroupKey(right.clone()),
    )
}

/// `key.item` of a grouped-schema key fact.
fn group_key_fact_item(
    key: &pietto_project_core::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact,
) -> pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem> {
    use pietto_project_core::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact as K;
    match key {
        K::ProjectGroupKeyFact(key) => key.item,
        K::ProjectComputedGroupKeyFact(key) => key.item,
    }
}

/// `(group_by_clause, select_items)` of a TABLE or QUERY owner definition; `None` otherwise.
fn derived_clauses(
    ast: &Ast,
    definition: &pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652,
) -> Option<(
    Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByClause>>,
    Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>>,
)> {
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    match *definition {
        O::Definition(D::TableDef(id)) => {
            let node = ast.get(id);
            Some((node.group_by_clause, node.select_items.clone()))
        }
        O::Definition(D::QueryDef(id)) => {
            let node = ast.get(id);
            Some((node.group_by_clause, node.select_items.clone()))
        }
        _ => None,
    }
}

/// `readiness.definition is definition`.
fn readiness_definition_is(
    readiness: &pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectAggregateGroupedClauseReadiness,
    definition: &pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652,
) -> bool {
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as O;
    use pietto_project_core::py::TableDefOrQueryDef as R;
    match (&readiness.definition, definition) {
        (R::TableDef(a), O::Definition(D::TableDef(b))) => a == b,
        (R::QueryDef(a), O::Definition(D::QueryDef(b))) => a == b,
        _ => false,
    }
}

/// py: `_project/project_query_block_ir_verification.py:2375`. Independently check determinant
/// authority and its visible occurrence image.
pub fn _group_key_positions(
    properties: &Props,
    context: &Arc<ProjectIRQueryBlockAggregateEvaluationContext>,
    ast: &Ast,
) -> Option<Vec<Vec<i64>>> {
    // Independently check determinant authority and its visible occurrence image: the output
    // positions that select each GROUP BY key.
    use ProjectIRQueryBlockAggregateSemanticBasis as B;
    use pietto_ast::ast_nodes::{GroupByItem, Id, SelectItem};
    use pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind as D;
    use pietto_project_core::_project::model::ProjectRowResultRole;
    use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedStageOutputRole;
    use pietto_project_core::py::{
        GroupByItemOrExpressionOrOrderItem as Item, ProjectAnyGroupKeyFactOrSelectItem as Target,
    };
    use std::collections::HashMap;
    let basis = &context.semantic_basis;
    let mut readiness = None;
    let definition;
    let items: Vec<Item>;
    let keys: Vec<ProjectIRAggregateGroupKey>;
    let outputs: Vec<ProjectIRAggregateOutput>;
    // Joined: `id(stage output) -> key`; replay and facts: `id(select item) -> key`.
    let mut selected_outputs: HashMap<usize, usize> = HashMap::new();
    let mut selected_items: HashMap<Id<SelectItem>, usize> = HashMap::new();
    match basis {
        B::ProjectConcreteJoinedAggregation(basis) => {
            definition = basis.input_filter.entry.owner.definition.clone();
            if basis.mode != context.mode {
                return None;
            }
            let joined_keys = &basis.group_keys;
            items = joined_keys
                .iter()
                .map(|key| match key {
                    ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(k) => {
                        Item::GroupByItem(k.item)
                    }
                    ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(k) => {
                        Item::GroupByItem(k.item)
                    }
                })
                .collect();
            let invalid = joined_keys.iter().enumerate().any(|(i, key)| match key {
                ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(k) => {
                    k.source_ordinal != i as i64
                        || !Arc::ptr_eq(&k.input_filter, &basis.input_filter)
                        || !basis
                            .input_filter
                            .fields
                            .iter()
                            .any(|row_field| Arc::ptr_eq(&k.field_semantics, row_field))
                }
                ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(k) => {
                    k.source_ordinal != i as i64
                        || !Arc::ptr_eq(&k.input_filter, &basis.input_filter)
                }
            });
            if invalid {
                return None;
            }
            for output in &basis.stage_outputs {
                if output.role == ProjectJoinedStageOutputRole::GroupKey {
                    let matches: Vec<usize> = joined_keys
                        .iter()
                        .enumerate()
                        .filter(|(_, key)| {
                            output
                                .group_key
                                .as_ref()
                                .is_some_and(|group_key| joined_key_is(group_key, key))
                        })
                        .map(|(i, _)| i)
                        .collect();
                    if matches.len() != 1 {
                        return None;
                    }
                    selected_outputs.insert(output.py_id(), matches[0]);
                }
            }
            keys = joined_keys
                .iter()
                .cloned()
                .map(ProjectIRAggregateGroupKey::ProjectJoinedAnyGroupKey)
                .collect();
            outputs = basis
                .stage_outputs
                .iter()
                .cloned()
                .map(ProjectIRAggregateOutput::ProjectJoinedStageOutputOccurrence)
                .collect();
        }
        B::ProjectConcreteNoJoinReplay(_) | B::ProjectModuleRelationSemanticFacts(_) => {
            let readiness_value;
            match basis {
                B::ProjectConcreteNoJoinReplay(basis) => {
                    definition = basis.owner.definition.clone();
                    readiness_value = basis.aggregate_readiness.clone();
                    outputs = basis
                        .base_state
                        .schema
                        .as_ref()
                        .map_or_else(Vec::new, |schema| {
                            schema
                                .fields
                                .values()
                                .cloned()
                                .map(ProjectIRAggregateOutput::ProjectRowField)
                                .collect()
                        });
                    if basis.mode != context.mode {
                        return None;
                    }
                }
                B::ProjectModuleRelationSemanticFacts(basis) => {
                    definition = basis.owner.definition.clone();
                    readiness_value = basis.aggregate_grouped_clause_readiness.clone();
                    outputs = basis
                        .aggregate_result_facts
                        .iter()
                        .cloned()
                        .map(ProjectIRAggregateOutput::ProjectAnyAggregateResultFact)
                        .collect();
                }
                B::ProjectConcreteJoinedAggregation(_) => return None,
            }
            let (_, select_items) = derived_clauses(ast, &definition)?;
            let current = readiness_value.filter(|r| readiness_definition_is(r, &definition))?;
            let dependencies: Vec<_> = current
                .dependency_facts
                .iter()
                .filter(|fact| fact.kind == D::GroupKeyInput)
                .cloned()
                .collect();
            items = dependencies
                .iter()
                .map(|fact| fact.source_occurrence.clone())
                .collect();
            keys = match basis {
                B::ProjectConcreteNoJoinReplay(_) => dependencies
                    .iter()
                    .cloned()
                    .map(ProjectIRAggregateGroupKey::ProjectRelationClauseDependencyFact)
                    .collect(),
                B::ProjectModuleRelationSemanticFacts(basis) => basis
                    .group_key_occurrences
                    .iter()
                    .copied()
                    .map(ProjectIRAggregateGroupKey::GroupByItem)
                    .collect(),
                B::ProjectConcreteJoinedAggregation(_) => return None,
            };
            for (i, fact) in dependencies.iter().enumerate() {
                let Target::ProjectAnyGroupKeyFact(key) = &fact.target_occurrence else {
                    return None;
                };
                if items[i] != Item::GroupByItem(group_key_fact_item(key))
                    || !Arc::ptr_eq(&key.key_field(), &fact.target_field)
                {
                    return None;
                }
                for (item, projected_key) in &current.finalization.group_projections {
                    if group_key_fact_item(projected_key) != group_key_fact_item(key)
                        || !Arc::ptr_eq(&projected_key.key_field(), &key.key_field())
                    {
                        continue;
                    }
                    if selected_items.contains_key(item) || !select_items.contains(item) {
                        return None;
                    }
                    selected_items.insert(*item, i);
                }
            }
            readiness = Some(current);
        }
    }
    let (clause, _) = derived_clauses(ast, &definition)?;
    let clause = clause?;
    if keys.is_empty()
        || items.iter().collect::<std::collections::HashSet<_>>().len() != items.len()
    {
        return None;
    }
    let clause_items: &Vec<Id<GroupByItem>> = &ast.get(clause).items;
    if items.len() != clause_items.len()
        || items
            .iter()
            .zip(clause_items)
            .any(|(a, b)| *a != Item::GroupByItem(*b))
    {
        return None;
    }
    if context.group_keys.len() != keys.len()
        || context.group_keys.iter().zip(&keys).any(|(a, b)| !a.is(b))
    {
        return None;
    }
    if context.aggregate_outputs.len() != outputs.len()
        || context
            .aggregate_outputs
            .iter()
            .zip(&outputs)
            .any(|(a, b)| !a.is(b))
    {
        return None;
    }
    let query_block_fields = match &properties.output {
        ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(extension) => {
            extension_as::<ProjectIRQueryBlockRowOutput>(extension)
                .map(|output| output.row_shape.fields.clone())
        }
        _ => None,
    };
    let mut positions: Vec<Vec<i64>> = vec![Vec::new(); keys.len()];
    for (position, (evidence, _)) in properties.output.row_fields().iter().enumerate() {
        if evidence.result_role != ProjectRowResultRole::GroupKey {
            continue;
        }
        let row_field = query_block_fields.as_ref().map(|fields| &fields[position]);
        let index = match basis {
            B::ProjectConcreteJoinedAggregation(_) => {
                *selected_outputs.get(&row_field?.semantic_source.py_id())?
            }
            B::ProjectConcreteNoJoinReplay(_) => {
                let ProjectIRQueryBlockSemanticFieldSource::ProjectNoJoinGroupedOutput(source) =
                    &row_field?.semantic_source
                else {
                    return None;
                };
                if !readiness
                    .as_ref()
                    .is_some_and(|r| Arc::ptr_eq(&source.readiness, r))
                {
                    return None;
                }
                *selected_items.get(&source.select_fact.item)?
            }
            B::ProjectModuleRelationSemanticFacts(basis) => {
                let selections: Vec<_> = basis
                    .select_facts
                    .iter()
                    .filter(|fact| {
                        fact.field
                            .as_ref()
                            .is_some_and(|f| Arc::ptr_eq(f, evidence))
                    })
                    .collect();
                if selections.len() != 1 {
                    return None;
                }
                *selected_items.get(&selections[0].item)?
            }
        };
        positions[index].push(position as i64);
    }
    Some(positions)
}

/// py: `_project/project_query_block_ir_verification.py:2514`
///
/// The input position each GROUP BY key of a no-JOIN grouped body is a one-to-one image of,
/// and the keys' WHERE and HAVING links; None positions and no links for a JOIN query. Not
/// independent: the builder reads the same `group_key_links`.
pub fn _group_key_input_positions(
    ast: &Ast,
    context: &ProjectIRQueryBlockAggregateEvaluationContext,
    incoming: &Props,
) -> Option<_GroupKeyInputPositions> {
    use ProjectIRQueryBlockAggregateSemanticBasis as B;
    let (readiness, scope) = match &context.semantic_basis {
        B::ProjectConcreteJoinedAggregation(basis) => {
            return Some((vec![None; basis.group_keys.len()], None));
        }
        B::ProjectConcreteNoJoinReplay(basis) => (
            basis.aggregate_readiness.clone(),
            Some(basis.let_scope.clone()),
        ),
        B::ProjectModuleRelationSemanticFacts(basis) => (
            basis.aggregate_grouped_clause_readiness.clone(),
            basis.let_scope_facts.clone(),
        ),
    };
    let readiness = readiness?;
    let (sources, equal, constant) =
        pietto_project_core::_project::aggregate_grouped_clause_facts::group_key_links(
            ast,
            &readiness,
            scope.as_deref(),
        );
    let mut values = Vec::new();
    for source in &sources {
        let matches: Vec<i64> = incoming
            .fields
            .iter()
            .filter(|item| {
                source
                    .as_ref()
                    .is_some_and(|s| Arc::ptr_eq(&item.evidence, s))
            })
            .map(|item| item.field_position)
            .collect();
        if matches.len() > 1 {
            return None;
        }
        values.push(matches.first().copied());
    }
    Some((values, Some((equal, constant))))
}

/// `_group_key_input_positions`' result.
pub type _GroupKeyInputPositions = (Vec<Option<i64>>, Option<(Vec<usize>, Vec<bool>)>);

/// py: `_project/project_query_block_ir_verification.py:2584`
///
/// Independently: the input position each GROUP BY key of a no-JOIN grouped body compares
/// itself, not through a closed form; None for a computed key and for every key of a JOIN
/// query.
pub fn _group_key_compared_positions(
    context: &ProjectIRQueryBlockAggregateEvaluationContext,
    incoming: &Props,
) -> Option<Vec<Option<i64>>> {
    use ProjectIRQueryBlockAggregateSemanticBasis as B;
    use pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind as D;
    let readiness = match &context.semantic_basis {
        B::ProjectConcreteJoinedAggregation(basis) => {
            return Some(vec![None; basis.group_keys.len()]);
        }
        B::ProjectConcreteNoJoinReplay(basis) => basis.aggregate_readiness.clone(),
        B::ProjectModuleRelationSemanticFacts(basis) => {
            basis.aggregate_grouped_clause_readiness.clone()
        }
    }?;
    let mut values = Vec::new();
    for fact in &readiness.dependency_facts {
        if fact.kind != D::GroupKeyInput {
            continue;
        }
        let matches: Vec<i64> = incoming
            .fields
            .iter()
            .filter(|item| Arc::ptr_eq(&item.evidence, &fact.target_field))
            .map(|item| item.field_position)
            .collect();
        if matches.len() > 1 {
            return None;
        }
        values.push(matches.first().copied());
    }
    Some(values)
}

/// py: `_project/project_query_block_ir_verification.py:2542`
///
/// One class per GROUP BY key holding every output that selects it.
pub fn _grouped_class_signatures(
    groups: &[Vec<i64>],
    count: i64,
    nested: &std::collections::BTreeSet<i64>,
) -> Vec<Vec<i64>> {
    let grouped: std::collections::BTreeSet<i64> = groups.iter().flatten().copied().collect();
    let mut values: Vec<Vec<i64>> = Vec::new();
    for group in groups {
        if !group.is_empty() && !nested.contains(&group[0]) && !values.contains(group) {
            values.push(group.clone());
        }
    }
    values.extend(
        (0..count)
            .filter(|position| !grouped.contains(position) && !nested.contains(position))
            .map(|position| vec![position]),
    );
    values.sort_by_key(|group| group.iter().copied().min());
    values
}

/// py: `_project/project_query_block_ir_verification.py:2613`
///
/// Each GROUP BY key's outputs, with those of every key WHERE or HAVING makes it equal to.
pub fn _linked_groups(
    groups: &[Vec<i64>],
    links: Option<&(Vec<usize>, Vec<bool>)>,
) -> Vec<Vec<i64>> {
    let Some((equal, _)) = links else {
        return groups.to_vec();
    };
    (0..groups.len())
        .map(|index| {
            let mut linked: Vec<i64> = groups
                .iter()
                .enumerate()
                .filter(|(other, _)| equal[*other] == equal[index])
                .flat_map(|(_, group)| group.iter().copied())
                .collect();
            linked.sort_unstable();
            linked
        })
        .collect()
}

/// py: `_project/project_query_block_ir_verification.py:2650`
///
/// Independently: the groups' own keys. Keys that are equal or images of one input class
/// determine each other; each set of them that WHERE or HAVING does not fix needs one
/// selected class, every choice a key up to 16 choices; with every set fixed, all the
/// classes and then none.
pub fn _grouped_key_signatures(
    images: &[Option<i64>],
    classes: &[Option<usize>],
    constant: &[bool],
    equal: &[usize],
) -> Vec<_KeySignature> {
    let mut units: Vec<Vec<usize>> = Vec::new();
    for index in 0..images.len() {
        let (joined, kept): (Vec<Vec<usize>>, Vec<Vec<usize>>) =
            units.into_iter().partition(|unit| {
                unit.iter().any(|other| {
                    equal[*other] == equal[index]
                        || (classes[*other].is_some() && classes[*other] == classes[index])
                })
            });
        units = kept;
        let mut unit: Vec<usize> = std::iter::once(index)
            .chain(joined.into_iter().flatten())
            .collect();
        unit.sort_unstable();
        units.push(unit);
    }
    units.sort_by_key(|unit| unit.iter().copied().min());
    let options: Vec<Vec<i64>> = units
        .iter()
        .filter(|unit| !unit.iter().any(|i| constant[*i]))
        .map(|unit| {
            let mut option: Vec<i64> = Vec::new();
            for image in unit.iter().filter_map(|i| images[*i]) {
                if !option.contains(&image) {
                    option.push(image);
                }
            }
            option
        })
        .collect();
    if images.is_empty() || options.iter().any(Vec::is_empty) {
        return Vec::new();
    }
    let strict = ProjectRowUniquenessStrength::Strict;
    if options.is_empty() && images.iter().all(Option::is_some) {
        let every: std::collections::BTreeSet<i64> = images.iter().flatten().copied().collect();
        return vec![(every.into_iter().collect(), strict), (Vec::new(), strict)];
    }
    pietto_project_core::_project::project_ir_relational_properties::_key_choices(&options)
        .into_iter()
        .map(|choice| {
            let set: std::collections::BTreeSet<i64> = choice.into_iter().collect();
            (set.into_iter().collect(), strict)
        })
        .collect()
}

/// py: `_project/project_query_block_ir_verification.py:2701`
///
/// Independently: the groups' keys `groups` and the keys of a no-JOIN body's input keys
/// whose every class a GROUP BY key images, first the image `main` gave, by the first
/// selected key comparing each class itself (`compared`, None where not selected). Past
/// `GROUPED_KEY_CHOICES` choices only the first of the groups' and of each input key that is
/// no alternative: which true keys stay is a choice no proof rests on, so the flags are read
/// from the input's keys.
pub fn _grouped_choice_signatures(
    groups: Vec<_KeySignature>,
    images: &[Option<i64>],
    sources: &[Option<i64>],
    compared: &[Option<i64>],
    incoming_keys: &[Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputCandidateKey>],
) -> Vec<_KeySignature> {
    use pietto_project_core::_project::project_ir_relational_properties::{
        _key_choices, GROUPED_KEY_CHOICES,
    };
    let imaged_by = |positions: &[Option<i64>],
                     d: &pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputValueClass| {
        images
            .iter()
            .zip(positions)
            .filter_map(|(image, position)| match (image, position) {
                (Some(image), Some(position))
                    if d.members.iter().any(|m| m.field_position == *position) =>
                {
                    Some(*image)
                }
                _ => None,
            })
            .collect::<Vec<i64>>()
    };
    let mut groups = groups;
    let mut imaged: Vec<(&Arc<_>, Vec<Vec<i64>>)> = Vec::new();
    for unique in incoming_keys {
        let options: Vec<Vec<i64>> = unique
            .determinants
            .iter()
            .map(|d| {
                let mut option = Vec::new();
                for image in imaged_by(sources, d) {
                    if !option.contains(&image) {
                        option.push(image);
                    }
                }
                option
            })
            .collect();
        let first: Vec<Option<i64>> = unique
            .determinants
            .iter()
            .map(|d| imaged_by(compared, d).first().copied())
            .collect();
        let mut choices: Vec<Vec<i64>> = Vec::new();
        let leading = first.iter().copied().collect::<Option<Vec<i64>>>();
        let rest = if options.iter().all(|option| !option.is_empty()) {
            _key_choices(&options)
        } else {
            Vec::new()
        };
        for choice in leading.into_iter().chain(rest) {
            if !choices.contains(&choice) {
                choices.push(choice);
            }
        }
        if !choices.is_empty() {
            imaged.push((unique, choices));
        }
    }
    if groups.len()
        + imaged
            .iter()
            .map(|(_, choices)| choices.len())
            .sum::<usize>()
        > GROUPED_KEY_CHOICES
    {
        groups.truncate(1);
        imaged = imaged
            .into_iter()
            .filter(|(unique, _)| !unique.alternative)
            .map(|(unique, mut choices)| {
                choices.truncate(1);
                (unique, choices)
            })
            .collect();
    }
    for (unique, choices) in imaged {
        for choice in choices {
            let set: std::collections::BTreeSet<i64> = choice.into_iter().collect();
            groups.push((set.into_iter().collect(), unique.strength));
        }
    }
    _frontier_key_signatures(&groups)
}

/// py: `_project/project_query_block_ir_verification.py:2521`. Use existing input classes and
/// keys; no FD or grain inference.
pub fn _group_input_has_key(
    context: &Arc<ProjectIRQueryBlockAggregateEvaluationContext>,
    incoming: &Props,
    root: &Arc<ProjectIRQueryBlockSnapshot>,
) -> Option<bool> {
    use ProjectIRQueryBlockAggregateSemanticBasis as B;
    use pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyKind as D;
    use pietto_project_core::_project::aggregate_grouped_schema::ProjectAnyGroupKeyFact as K;
    use pietto_project_core::py::ProjectAnyGroupKeyFactOrSelectItem as Target;
    let mut positions: Vec<i64> = Vec::new();
    match &context.semantic_basis {
        B::ProjectConcreteJoinedAggregation(basis) => {
            let entries = root.find_owner(&basis.input_filter.entry.owner);
            let [ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry)] =
                entries.as_slice()
            else {
                return None;
            };
            let prefix = &entry.join_prefix;
            let query_block = match &incoming.output {
                ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(extension) => {
                    extension_as::<ProjectIRQueryBlockRowOutput>(extension)
                }
                _ => None,
            };
            for key in &basis.group_keys {
                // Independently: a computed determinant is never an input key.
                let ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(key) = key else {
                    continue;
                };
                let joined_field = &key.field_semantics.joined_field;
                let joined_matches = |output: &ProjectIRJoinRowOutput| -> Vec<usize> {
                    output
                        .row_shape
                        .fields
                        .iter()
                        .enumerate()
                        .filter(|(_, item)| Arc::ptr_eq(item, joined_field))
                        .map(|(i, _)| i)
                        .collect()
                };
                let matches: Vec<usize> = if let Some(output) = &query_block {
                    output
                        .row_shape
                        .fields
                        .iter()
                        .enumerate()
                        .filter(|(_, item)| {
                            item.semantic_source.py_id() == key.field_semantics.py_id()
                        })
                        .map(|(i, _)| i)
                        .collect()
                } else if let Some(prefix) = prefix {
                    let final_output = &prefix.final_join.output;
                    if !matches!(&incoming.output,
                        ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(o) if Arc::ptr_eq(o, final_output))
                    {
                        return None;
                    }
                    joined_matches(&prefix.final_join.source.output)
                } else {
                    match &incoming.output {
                        ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(output) => {
                            joined_matches(output)
                        }
                        _ => Vec::new(),
                    }
                };
                if matches.len() != 1 {
                    return None;
                }
                positions.push(matches[0] as i64);
            }
        }
        basis => {
            let readiness = match basis {
                B::ProjectConcreteNoJoinReplay(basis) => basis.aggregate_readiness.clone(),
                B::ProjectModuleRelationSemanticFacts(basis) => {
                    basis.aggregate_grouped_clause_readiness.clone()
                }
                B::ProjectConcreteJoinedAggregation(_) => None,
            }?;
            for fact in &readiness.dependency_facts {
                if fact.kind != D::GroupKeyInput {
                    continue;
                }
                if matches!(
                    &fact.target_occurrence,
                    Target::ProjectAnyGroupKeyFact(K::ProjectComputedGroupKeyFact(_))
                ) {
                    // Independently: a computed determinant is never an input key.
                    if incoming
                        .fields
                        .iter()
                        .any(|item| Arc::ptr_eq(&item.evidence, &fact.target_field))
                    {
                        return None;
                    }
                    continue;
                }
                let matches: Vec<i64> = incoming
                    .fields
                    .iter()
                    .filter(|item| Arc::ptr_eq(&item.evidence, &fact.target_field))
                    .map(|item| item.field_position)
                    .collect();
                if matches.len() != 1 {
                    return None;
                }
                positions.push(matches[0]);
            }
        }
    }
    let classes: Vec<&Arc<ProjectIROutputValueClass>> = incoming
        .value_classes
        .iter()
        .filter(|value| {
            value
                .members
                .iter()
                .any(|member| positions.contains(&member.field_position))
        })
        .collect();
    Some(incoming.keys.iter().any(|key| {
        key.strength == ProjectRowUniquenessStrength::Strict
            && key
                .determinants
                .iter()
                .all(|determinant| classes.iter().any(|value| Arc::ptr_eq(determinant, value)))
    }))
}

/// py: `_project/project_query_block_ir_verification.py:2600` (the caller holds an exact
/// context)
pub fn _group_properties_valid(
    properties: &Props,
    context: &Arc<ProjectIRQueryBlockAggregateEvaluationContext>,
    incoming: &Props,
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    ast: &Ast,
) -> Result<bool, PyError> {
    use crate::py::ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671 as Origin;
    use ProjectIRQueryBlockAggregateSemanticBasis as B;
    use pietto_project_core::_project::project_grain::{
        ProjectGrainBasisState, ProjectGrainFactorIdentity, ProjectGrainOriginKind,
    };
    use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode as M;
    let basis = &context.semantic_basis;
    if context.mode == M::Global {
        let outputs: Vec<ProjectIRAggregateOutput> = match basis {
            B::ProjectConcreteJoinedAggregation(basis) => {
                if basis.mode != M::Global {
                    return Ok(false);
                }
                basis
                    .stage_outputs
                    .iter()
                    .cloned()
                    .map(ProjectIRAggregateOutput::ProjectJoinedStageOutputOccurrence)
                    .collect()
            }
            B::ProjectConcreteNoJoinReplay(basis) => {
                let outputs = basis
                    .base_state
                    .schema
                    .as_ref()
                    .map_or_else(Vec::new, |schema| {
                        schema
                            .fields
                            .values()
                            .cloned()
                            .map(ProjectIRAggregateOutput::ProjectRowField)
                            .collect()
                    });
                if basis.mode != M::Global {
                    return Ok(false);
                }
                outputs
            }
            B::ProjectModuleRelationSemanticFacts(basis) => {
                if !derived_clauses(ast, &basis.owner.definition)
                    .is_some_and(|(clause, _)| clause.is_none())
                {
                    return Ok(false);
                }
                basis
                    .aggregate_result_facts
                    .iter()
                    .cloned()
                    .map(ProjectIRAggregateOutput::ProjectAnyAggregateResultFact)
                    .collect()
            }
        };
        if !context.group_keys.is_empty()
            || outputs.is_empty()
            || context.aggregate_outputs.len() != outputs.len()
            || context
                .aggregate_outputs
                .iter()
                .zip(&outputs)
                .any(|(a, b)| !a.is(b))
        {
            return Ok(false);
        }
    }
    let origin_matches: Vec<&Arc<ProjectIRQueryBlockGrainOrigin>> = root
        .grain_origins
        .origins
        .iter()
        .filter_map(|origin| match origin {
            Origin::ProjectIRQueryBlockGrainOrigin(o) if Arc::ptr_eq(&o.context, context) => {
                Some(o)
            }
            _ => None,
        })
        .collect();
    let [origin] = origin_matches.as_slice() else {
        return Ok(false);
    };
    if context.mode == M::Grouped && context.has_sets(ast) {
        let grain = &properties.grain;
        return Ok(origin.kind == ProjectGrainOriginKind::GroupedResult
            && origin.factor.as_ref().is_some_and(|factor| {
                let own =
                    ProjectGrainFactorIdentity::ProjectGroupedGrainFactorIdentity(factor.clone());
                grain.active == [own.clone()]
                    && grain.factors.len() == incoming.grain.factors.len() + 1
                    && grain
                        .factors
                        .last()
                        .is_some_and(|last| last.identity == own)
            })
            && (grain.factors.iter().zip(&incoming.grain.factors))
                .all(|(a, b)| Arc::ptr_eq(a, b))
            && grain.state == ProjectGrainBasisState::Factorized
            && grain.dependencies.len() == incoming.grain.dependencies.len()
            && (grain.dependencies.iter().zip(&incoming.grain.dependencies))
                .all(|(a, b)| Arc::ptr_eq(a, b))
            && properties.keys.is_empty()
            && properties.fds.is_empty());
    }
    if context.mode == M::Grouped {
        let (Some(groups), Some((sources, links))) = (
            _group_key_positions(properties, context, ast),
            _group_key_input_positions(ast, context, incoming),
        ) else {
            return Ok(false);
        };
        let selected: std::collections::BTreeSet<i64> = groups.iter().flatten().copied().collect();
        if sources.len() != groups.len() || selected.len() != groups.iter().map(Vec::len).sum() {
            return Ok(false);
        }
        let count = groups.len();
        let (equal, constant): (Vec<usize>, Vec<bool>) = links
            .clone()
            .unwrap_or_else(|| ((0..count).collect(), vec![false; count]));
        let nested = _nested_positions(properties);
        let linked = _linked_groups(&groups, links.as_ref());
        let signatures =
            _grouped_class_signatures(&linked, properties.fields.len() as i64, &nested);
        // A nested GROUP BY key (D73.05) is in no value class, so no candidate key or FD
        // names the groups.
        let images: Vec<Option<i64>> = linked
            .iter()
            .map(|group| {
                (!group.is_empty() && !nested.contains(&group[0])).then(|| {
                    signatures
                        .iter()
                        .position(|signature| signature == group)
                        .expect("ValueError: tuple.index(x): x not in tuple")
                        as i64
                })
            })
            .collect();
        let source_classes: Vec<Option<usize>> = sources
            .iter()
            .map(|source| {
                source.and_then(|source| {
                    incoming
                        .value_classes
                        .iter()
                        .position(|value| value.members.iter().any(|m| m.field_position == source))
                })
            })
            .collect();
        let Some(compared) = _group_key_compared_positions(context, incoming) else {
            return Ok(false);
        };
        if compared.len() != count {
            return Ok(false);
        }
        let compared: Vec<Option<i64>> = compared
            .iter()
            .zip(&groups)
            .map(|(c, g)| if g.is_empty() { None } else { *c })
            .collect();
        let key = _grouped_choice_signatures(
            _grouped_key_signatures(&images, &source_classes, &constant, &equal),
            &images,
            &sources,
            &compared,
            &incoming.keys,
        );
        let expected_fds = _with_key_fd_signatures(Vec::new(), &key, signatures.len());
        let Some(input_has_key) = _group_input_has_key(context, incoming, root) else {
            return Ok(false);
        };
        let Some(factor) = &origin.factor else {
            return Ok(false);
        };
        let factor_identity =
            ProjectGrainFactorIdentity::ProjectGroupedGrainFactorIdentity(factor.clone());
        let grain = &properties.grain;
        let incoming_grain = &incoming.grain;
        let dependencies = &grain.dependencies;
        let prefix = &incoming_grain.dependencies;
        let active = !incoming_grain.active.is_empty();
        if dependencies.len()
            != prefix.len() + usize::from(active) * (1 + usize::from(input_has_key))
            || dependencies
                .iter()
                .zip(prefix)
                .any(|(actual, expected)| !Arc::ptr_eq(actual, expected))
        {
            return Ok(false);
        }
        let tail = &dependencies[prefix.len()..];
        let mut expected_edges: Vec<(Vec<usize>, Vec<usize>)> = Vec::new();
        let incoming_active: Vec<usize> = incoming_grain.active.iter().map(PyId::py_id).collect();
        if active {
            expected_edges.push((incoming_active.clone(), vec![factor.py_id()]));
            if input_has_key {
                expected_edges.push((vec![factor.py_id()], incoming_active.clone()));
            }
        }
        if tail
            .iter()
            .zip(&expected_edges)
            .any(|(edge, (left, right))| {
                edge.determinants.len() != left.len()
                    || edge.dependents.len() != right.len()
                    || edge
                        .determinants
                        .iter()
                        .zip(left)
                        .any(|(a, b)| a.py_id() != *b)
                    || edge
                        .dependents
                        .iter()
                        .zip(right)
                        .any(|(a, b)| a.py_id() != *b)
            })
        {
            return Ok(false);
        }
        zip_strict(tail, &expected_edges)?;
        let factors = &grain.factors;
        if factors.len() != incoming_grain.factors.len() + 1
            || factors
                .iter()
                .zip(&incoming_grain.factors)
                .any(|(a, b)| !Arc::ptr_eq(a, b))
            || factors[incoming_grain.factors.len()].identity.py_id() != factor.py_id()
        {
            return Ok(false);
        }
        let grain_valid = origin.kind == ProjectGrainOriginKind::GroupedResult
            && grain.state == ProjectGrainBasisState::Factorized
            && grain.active == [factor_identity.clone()]
            && incoming_grain
                .active
                .iter()
                .all(|item| !grain.active.contains(item))
            && (incoming_grain.active.is_empty()
                || grain.dependencies.iter().any(|dependency| {
                    dependency.determinants == incoming_grain.active
                        && dependency.dependents == [factor_identity.clone()]
                }));
        return Ok(_actual_key_signatures(properties)? == key
            && _actual_fd_signatures(properties)? == expected_fds
            && grain_valid);
    }
    Ok(context.mode == M::Global
        && origin.kind == ProjectGrainOriginKind::GlobalAggregate
        && origin.factor.is_none()
        && properties.grain.state == ProjectGrainBasisState::Global
        && properties.grain.active.is_empty()
        && properties.keys.is_empty()
        && properties.fds.is_empty())
}

/// py: `_project/project_query_block_ir_verification.py:2739`
pub fn _entry_property_inputs(
    entry: &OwnerEntry,
) -> (
    Vec<_VerifiedOperator>,
    Vec<Arc<ProjectIRQueryBlockResultProperties>>,
    Props,
) {
    match entry {
        OwnerEntry::ProjectIRCompletedQueryBlockOutput(entry) => (
            entry
                .operators
                .iter()
                .cloned()
                .map(_VerifiedOperator::ProjectIRQueryBlockOperatorOccurrence)
                .collect(),
            entry.row_properties.clone(),
            entry.source_properties.clone(),
        ),
        OwnerEntry::ProjectIRReboundExistingOutput(entry) => (
            entry
                .rebuilt_fragment
                .logical_stage
                .operators
                .iter()
                .cloned()
                .map(_VerifiedOperator::ProjectIRLogicalOperatorOccurrence)
                .collect(),
            entry.row_properties.clone(),
            entry.relation_input.producer.relational.clone(),
        ),
    }
}

/// py: `_project/project_query_block_ir_verification.py:2757`
pub fn _operator_context(
    entry: &OwnerEntry,
    operator: &_VerifiedOperator,
) -> Option<Arc<ProjectIRQueryBlockAggregateEvaluationContext>> {
    use crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateOperator as A;
    let contexts = match entry {
        OwnerEntry::ProjectIRCompletedQueryBlockOutput(entry) => &entry.aggregate_contexts,
        OwnerEntry::ProjectIRReboundExistingOutput(entry) => &entry.aggregate_contexts,
    };
    let matches: Vec<_> = contexts
        .iter()
        .filter(|context| {
            let id = match &context.operator {
                A::ProjectIRLogicalOperatorOccurrence(o) => o.py_id(),
                A::ProjectIRQueryBlockOperatorOccurrence(o) => o.py_id(),
            };
            id == operator.py_id()
        })
        .collect();
    (matches.len() == 1).then(|| matches[0].clone())
}

/// py: `_project/project_query_block_ir_verification.py:2771`
pub fn _expected_class_signatures(
    entry: &OwnerEntry,
    kind: &ProjectIRQueryBlockOperatorKind,
    incoming: &Props,
    output: &Props,
    ast: &Ast,
    context: Option<&Arc<ProjectIRQueryBlockAggregateEvaluationContext>>,
) -> Result<Vec<Vec<i64>>, PyError> {
    let logical = ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind;
    let signatures = if *kind == logical(ProjectIRLogicalOperatorKind::GroupAggregate) {
        let groups = context
            .filter(|context| context.mode == pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode::Grouped && !context.has_sets(ast))
            .and_then(|context| _group_key_positions(output, context, ast));
        match groups {
            None => (0..output.fields.len() as i64)
                .map(|position| vec![position])
                .collect(),
            Some(groups) => {
                let found =
                    context.and_then(|context| _group_key_input_positions(ast, context, incoming));
                _grouped_class_signatures(
                    &_linked_groups(&groups, found.as_ref().and_then(|found| found.1.as_ref())),
                    output.fields.len() as i64,
                    &std::collections::BTreeSet::new(),
                )
            }
        }
    } else if selects(kind, entry) {
        match entry {
            OwnerEntry::ProjectIRCompletedQueryBlockOutput(entry) => {
                _query_projection_class_signatures(entry, incoming, ast)?
            }
            OwnerEntry::ProjectIRReboundExistingOutput(entry) => {
                _historical_projection_class_signatures(entry, incoming, ast)
            }
        }
    } else {
        _preserved_class_signatures(incoming, output.fields.len() as i64)
    };
    let nested = _nested_positions(output);
    Ok(signatures
        .into_iter()
        .map(|signature| {
            signature
                .into_iter()
                .filter(|position| !nested.contains(position))
                .collect::<Vec<i64>>()
        })
        .filter(|members| !members.is_empty())
        .collect())
}

/// py: `_project/project_query_block_ir_verification.py:2800`. shortcut: the DISTINCT grain
/// witness is read from the operator's comparison (what the builder passes as `witness=`), since
/// core types `grain.witness` as the `Object` placeholder; read the grain once core carries it.
pub fn _properties_are_imaged(
    entry: &OwnerEntry,
    operator: &_VerifiedOperator,
    kind: &ProjectIRQueryBlockOperatorKind,
    incoming: &Props,
    output: &Props,
    ast: &Ast,
) -> Result<bool, PyError> {
    use pietto_project_core::_project::project_grain::ProjectGrainBasisState;
    let images = _mapped_class_signatures(kind, entry, incoming, output.fields.len() as i64, ast)?;
    let (mut expected_keys, expected_fds) =
        _expected_imaged_key_fd_signatures(incoming, output, &images, false)?;
    let (grain, incoming_grain) = (&output.grain, &incoming.grain);
    let mut grain_valid = grain.state == incoming_grain.state
        && grain.factors == incoming_grain.factors
        && grain.active == incoming_grain.active
        && grain.dependencies == incoming_grain.dependencies;
    let owner = match entry {
        OwnerEntry::ProjectIRCompletedQueryBlockOutput(entry) => &entry.semantic_entry.owner,
        OwnerEntry::ProjectIRReboundExistingOutput(entry) => &entry.semantic_entry.owner,
    };
    let joined = |identity: &ProjectGrainFactorIdentity| {
        matches!(
            identity,
            ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(_)
        )
    };
    if *kind
        == ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(
            ProjectIRLogicalOperatorKind::FinalProjection,
        )
        && (incoming_grain.factors.iter()).any(|factor| joined(&factor.identity))
    {
        // Independently: no factor of the relation's own JOINs leaves its output. A joined row
        // is one factor that names this very relation, any other row keeps its active factors.
        let unit = if incoming_grain.active.iter().any(joined) {
            matches!(&grain.active[..],
            [ProjectGrainFactorIdentity::ProjectRelationGrainFactorIdentity(item)]
                if item.kind == pg::ProjectGrainFactorKind::RelationDomain
                    && *item.owner
                        == *pietto_project_core::_project::project_ir::_declaration_identity(
                            owner,
                        ))
        } else {
            grain.active == incoming_grain.active
        };
        grain_valid = unit
            && grain.state == incoming_grain.state
            && (grain.factors.iter().map(|factor| &factor.identity)).eq(&grain.active)
            && grain.dependencies.is_empty();
    }
    if *kind
        == ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind(
            ProjectIRQueryBlockOperatorExtensionKind::Distinct,
        )
    {
        let OwnerEntry::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
            return Ok(false);
        };
        // Independently: a SELECT DISTINCT row with no nested field is a key.
        if !output.value_classes.is_empty() && _nested_positions(output).is_empty() {
            expected_keys.push((
                (0..output.value_classes.len() as i64).collect(),
                ProjectRowUniquenessStrength::Strict,
            ));
            expected_keys = _frontier_key_signatures(&expected_keys);
        }
        let Some(distinct) = &entry.semantic_entry.row_domain.distinct else {
            return Ok(false);
        };
        let factor = distinct.origin.factor.as_ref().map(PyId::py_id);
        let comparison = match operator {
            _VerifiedOperator::ProjectIRQueryBlockOperatorOccurrence(o) => match &o.evidence {
                ProjectIRQueryBlockOperatorEvidence::ProjectIRDistinctComparison(c) => Some(c),
                _ => None,
            },
            _VerifiedOperator::ProjectIRLogicalOperatorOccurrence(_) => None,
        };
        let expected: Vec<usize> = factor.into_iter().collect();
        grain_valid = comparison.is_some_and(|comparison| {
            Arc::ptr_eq(&comparison.semantic, distinct)
                && matches!(&incoming.output,
                    ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(o)
                        if std::ptr::addr_eq(Arc::as_ptr(o), Arc::as_ptr(&comparison.input_output)))
        }) && grain.dependencies.is_empty()
            && grain.state
                == if factor.is_none() {
                    ProjectGrainBasisState::Global
                } else {
                    ProjectGrainBasisState::Factorized
                }
            && grain
                .active
                .iter()
                .map(PyId::py_id)
                .eq(expected.iter().copied())
            && grain
                .factors
                .iter()
                .map(|f| f.identity.py_id())
                .eq(expected.iter().copied());
    }
    let mut expected_fds = expected_fds;
    if *kind
        == ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(
            ProjectIRLogicalOperatorKind::Limit,
        )
        && pietto_project_core::_project::project_ir_relational_properties::limit_at_most_one(
            ast, owner,
        )
    {
        (expected_keys, expected_fds) =
            _at_most_one_row_signatures(&expected_keys, &expected_fds, output.value_classes.len());
    }
    if *kind
        == ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(
            ProjectIRLogicalOperatorKind::RowFilter,
        )
    {
        use pietto_project_core::_project::project_final_outputs::ProjectFinalOutputRoot as Root;
        let facts = match entry {
            OwnerEntry::ProjectIRReboundExistingOutput(entry) => {
                let facts = entry.rebuilt_fragment.semantic_facts();
                Some((facts.owner.clone(), facts.let_scope_facts.clone()))
            }
            OwnerEntry::ProjectIRCompletedQueryBlockOutput(entry) => {
                match &entry.semantic_entry.root {
                    Root::ProjectConcreteNoJoinReplay(root) => {
                        Some((root.owner.clone(), Some(root.let_scope.clone())))
                    }
                    _ => None,
                }
            }
        };
        let mut fixed: indexmap::IndexMap<i64, bool> = indexmap::IndexMap::new();
        if let Some((owner, scope)) = &facts {
            for (field, value) in
                pietto_project_core::_project::aggregate_grouped_clause_facts::where_fixed_fields(
                    ast,
                    owner,
                    scope.as_deref(),
                )
            {
                for (position, value_class) in output.value_classes.iter().enumerate() {
                    if value_class
                        .members
                        .iter()
                        .any(|member| Arc::ptr_eq(&member.evidence, &field))
                    {
                        let mark = fixed.entry(position as i64).or_insert(false);
                        *mark = *mark || value;
                    }
                }
            }
        }
        (expected_keys, expected_fds) = _fixed_class_signatures(
            &expected_keys,
            &expected_fds,
            &fixed,
            output.value_classes.len(),
        );
    }
    Ok(_actual_key_signatures(output)? == expected_keys
        && _fds_match(output, &expected_fds)?
        && grain_valid)
}

/// `result.ordering is expected` (`None is None` holds).
fn ordering_is(
    actual: Option<&crate::_project::project_query_block_ir::ProjectIRQueryBlockRelationOrdering>,
    expected: Option<
        &Arc<pietto_project_core::_project::project_final_outputs::ProjectRelationOrdering>,
    >,
) -> bool {
    use crate::_project::project_query_block_ir::ProjectIRQueryBlockRelationOrdering as O;
    match (actual, expected) {
        (None, None) => true,
        (Some(O::ProjectRelationOrdering(a)), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// `result.cardinality is expected` (`None is None` holds).
fn cardinality_is(
    actual: Option<&crate::_project::project_query_block_ir::ProjectIRQueryBlockCardinality>,
    expected: Option<
        &Arc<pietto_project_core::_project::project_final_outputs::ProjectRelationLimit>,
    >,
) -> bool {
    use crate::_project::project_query_block_ir::ProjectIRQueryBlockCardinality as C;
    match (actual, expected) {
        (None, None) => true,
        (Some(C::ProjectRelationLimit(a)), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_query_block_ir_verification.py:2856`
pub fn _verify_properties(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    ast: &Ast,
) -> Result<(), PyError> {
    use crate::_project::project_query_block_ir::ProjectIRQueryBlockOutputEffect as Effect;
    use ProjectIRQueryBlockVerificationIssueKind as K;
    use pietto_project_core::_project::project_ir_properties::{
        ProjectIRDeterminismEvidence, ProjectIRErrorBehaviorEvidence,
        ProjectIREvaluationCountEvidence, ProjectIRSideEffectEvidence,
    };
    use pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowMultiplicity;
    let logical = ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind;
    for ledger_entry in &root.entries {
        let entry = match ledger_entry {
            ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => {
                OwnerEntry::ProjectIRCompletedQueryBlockOutput(e.clone())
            }
            ProjectIRQueryBlockEntry::ProjectIRReboundExistingOutput(e) => {
                OwnerEntry::ProjectIRReboundExistingOutput(e.clone())
            }
            _ => continue,
        };
        let (operators, property_rows, mut current) = _entry_property_inputs(&entry);
        let mut expected_ordering = None;
        let mut expected_cardinality = None;
        for (operator, result) in operators.iter().zip(&property_rows) {
            let output = &result.relational;
            let kind = verified_kind(operator);
            let occurrence = output.output.occurrence();
            if result.multiplicity != ProjectJoinedRowMultiplicity::Bag
                || !_property_shape_valid(output)?
                || !_fd_index_valid(output)?
                || !std::ptr::addr_eq(
                    Arc::as_ptr(&output.grain.origin_set),
                    Arc::as_ptr(&root.grain_origins),
                )
            {
                _record(issues, K::Properties, Some(&occurrence));
                return Ok(());
            }
            let context = if kind == logical(ProjectIRLogicalOperatorKind::GroupAggregate) {
                _operator_context(&entry, operator)
            } else {
                None
            };
            let class_signatures =
                _expected_class_signatures(&entry, &kind, &current, output, ast, context.as_ref())?;
            if _class_signatures(output) != class_signatures {
                _record(issues, K::Properties, Some(&occurrence));
                return Ok(());
            }
            let valid = if kind == logical(ProjectIRLogicalOperatorKind::GroupAggregate) {
                match _operator_context(&entry, operator) {
                    Some(context) => {
                        _group_properties_valid(output, &context, &current, root, ast)?
                    }
                    None => false,
                }
            } else {
                _properties_are_imaged(&entry, operator, &kind, &current, output, ast)?
            };
            if !valid {
                _record(issues, K::Properties, Some(&occurrence));
                return Ok(());
            }
            if let OwnerEntry::ProjectIRCompletedQueryBlockOutput(entry) = &entry {
                if kind == logical(ProjectIRLogicalOperatorKind::RelationOrdering) {
                    expected_ordering = entry.semantic_entry.ordering.clone();
                }
                if kind == logical(ProjectIRLogicalOperatorKind::Limit) {
                    expected_cardinality = entry.semantic_entry.limit.clone();
                }
                let effect_valid = matches!(&result.effect,
                    Effect::ProjectIRQueryBlockEffectEvidence(effect)
                        if effect.determinism == ProjectIRDeterminismEvidence::Unknown
                            && effect.error_behavior == ProjectIRErrorBehaviorEvidence::Unknown
                            && effect.side_effects == ProjectIRSideEffectEvidence::Unknown
                            && effect.evaluation_count == ProjectIREvaluationCountEvidence::Unknown);
                if !ordering_is(result.ordering.as_ref(), expected_ordering.as_ref())
                    || !cardinality_is(result.cardinality.as_ref(), expected_cardinality.as_ref())
                    || !effect_valid
                {
                    _record(issues, K::Properties, Some(&occurrence));
                    return Ok(());
                }
            }
            current = output.clone();
        }
        zip_strict(&operators, &property_rows)?;
        if let OwnerEntry::ProjectIRCompletedQueryBlockOutput(entry) = &entry
            && (!ordering_is(
                entry.active_properties.ordering.as_ref(),
                entry.semantic_entry.ordering.as_ref(),
            ) || !cardinality_is(
                entry.active_properties.cardinality.as_ref(),
                entry.semantic_entry.limit.as_ref(),
            ))
        {
            _record(issues, K::Properties, Some(&entry.active_output.occurrence));
            return Ok(());
        }
    }
    Ok(())
}

/// `origin.operator` of a query-block grain or row-domain origin.
fn origin_operator(
    origin: &crate::py::ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671,
) -> Arc<ProjectIRPlanNodeOccurrence> {
    use crate::py::ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671 as O;
    match origin {
        O::ProjectIRQueryBlockGrainOrigin(o) => o.operator(),
        O::ProjectIRQueryBlockRowDomainOrigin(o) => o.operator(),
    }
}

/// py: `_project/project_query_block_ir_verification.py:2963`
pub fn _verify_grain_origins(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    _ast: &Ast,
) -> Result<(), PyError> {
    use crate::_project::project_query_block_ir::ProjectIRQueryBlockAggregateOperator as A;
    use crate::py::ProjectDistinctGrainOriginOrProjectSetGrainOrigin as DomainOrigin;
    use crate::py::ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671 as O;
    use ProjectIRQueryBlockOperatorEvidence as Ev;
    use pietto_project_core::_project::project_grain::ProjectGrainOriginKind;
    use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode as M;
    let mut contexts: Vec<Arc<ProjectIRQueryBlockAggregateEvaluationContext>> = Vec::new();
    for owner in &root.schedule {
        match _entry_for_owner(root, owner) {
            Some(ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry)) => {
                contexts.extend(entry.aggregate_contexts.iter().cloned());
            }
            Some(ProjectIRQueryBlockEntry::ProjectIRReboundExistingOutput(entry)) => {
                contexts.extend(entry.aggregate_contexts.iter().cloned());
            }
            _ => {}
        }
    }
    let all = &root.grain_origins.origins;
    let origins: Vec<&Arc<ProjectIRQueryBlockGrainOrigin>> = all
        .iter()
        .filter_map(|origin| match origin {
            O::ProjectIRQueryBlockGrainOrigin(o) => Some(o),
            O::ProjectIRQueryBlockRowDomainOrigin(_) => None,
        })
        .collect();
    let domain_origins: Vec<_> = all
        .iter()
        .filter_map(|origin| match origin {
            O::ProjectIRQueryBlockRowDomainOrigin(o) => Some(o),
            O::ProjectIRQueryBlockGrainOrigin(_) => None,
        })
        .collect();
    let mut expected_domains: Vec<Arc<ProjectIRQueryBlockOperatorOccurrence>> = Vec::new();
    for owner in &root.schedule {
        for entry in root.find_owner(owner) {
            let operators = match &entry {
                ProjectIRQueryBlockEntry::ProjectIRCompletedSetOperationOutput(e) => {
                    vec![e.operator.clone()]
                }
                ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => {
                    e.operators.clone()
                }
                _ => Vec::new(),
            };
            expected_domains.extend(operators.into_iter().filter(|operator| {
                matches!(
                    operator.evidence,
                    Ev::ProjectIRDistinctComparison(_) | Ev::ProjectCompletedSetOutput(_)
                )
            }));
        }
    }
    let positions: Vec<i64> = all
        .iter()
        .map(|origin| origin_operator(origin).r#ref.position)
        .collect();
    let grain_positions: Vec<i64> = origins
        .iter()
        .map(|origin| origin.operator().r#ref.position)
        .collect();
    let is_sorted = |values: &[i64]| values.windows(2).all(|pair| pair[0] <= pair[1]);
    let valid = all.len() == origins.len() + domain_origins.len()
        && domain_origins.len() == expected_domains.len()
        && domain_origins
            .iter()
            .zip(&expected_domains)
            .all(|(origin, operator)| {
                Arc::ptr_eq(&origin.occurrence, operator)
                    && match (&origin.origin, &operator.evidence) {
                        (
                            DomainOrigin::ProjectDistinctGrainOrigin(o),
                            Ev::ProjectIRDistinctComparison(e),
                        ) => Arc::ptr_eq(o, &e.semantic.origin),
                        (
                            DomainOrigin::ProjectSetGrainOrigin(o),
                            Ev::ProjectCompletedSetOutput(e),
                        ) => e
                            .row_domain
                            .set_origin
                            .as_ref()
                            .is_some_and(|s| Arc::ptr_eq(o, s)),
                        _ => false,
                    }
            })
        && is_sorted(&positions)
        && Arc::ptr_eq(
            &root.grain_origins.base,
            &root.completed.verification.root.base_relational.origins,
        )
        && origins.len() == contexts.len()
        && origins.iter().zip(&contexts).all(|(origin, context)| {
            let context_node = match &context.operator {
                A::ProjectIRLogicalOperatorOccurrence(o) => &o.node,
                A::ProjectIRQueryBlockOperatorOccurrence(o) => &o.node,
            };
            Arc::ptr_eq(&origin.context, context)
                && origin.operator().r#ref.position == context_node.r#ref.position
                && ((context.mode == M::Grouped
                    && origin.kind == ProjectGrainOriginKind::GroupedResult
                    && origin.factor.as_ref().is_some_and(|factor| {
                        std::ptr::addr_eq(Arc::as_ptr(&factor.context), Arc::as_ptr(context))
                    }))
                    || (context.mode == M::Global
                        && origin.kind == ProjectGrainOriginKind::GlobalAggregate
                        && origin.factor.is_none()))
        })
        && is_sorted(&grain_positions);
    if !valid {
        _record(
            issues,
            ProjectIRQueryBlockVerificationIssueKind::GrainOrigin,
            None,
        );
    }
    Ok(())
}

use std::collections::HashSet;

use pietto_project_core::_project::project_current_joins as cj;
use pietto_project_core::_project::project_grain as pg;
use pietto_project_core::_project::project_joined_aggregation as ja;
use pietto_project_core::_project::project_joined_row_semantics::ProjectConcreteJoinedRowSemantics;
use pietto_project_core::_project::project_multifact as mf;
use pietto_project_core::_project::project_once::ProjectReads;
use pietto_project_core::_project::project_value_fds::Mask;
use pietto_project_core::py::ProjectIRJoinInputUseOccurrenceOrCompiledGrainUse as IntroductionUse;

/// py: `_project/project_query_block_ir_verification.py:3048`
pub fn _current_factor_set_valid(
    value: &Arc<pg::ProjectGrainFactorSet>,
    index: &Arc<pg::ProjectGrainDependencyIndex>,
    factors: &[ProjectGrainFactorIdentity],
) -> bool {
    Arc::ptr_eq(&value.universe, &index.universe)
        && _same_objects(&value.factors, factors)
        && value.matches_mask()
}

/// py: `_project/project_query_block_ir_verification.py:3057`
pub fn _current_determination_valid(
    value: &Arc<mf::ProjectFactGrainDetermination>,
    index: &Arc<pg::ProjectGrainDependencyIndex>,
    seed: &[ProjectGrainFactorIdentity],
    requested: &[ProjectGrainFactorIdentity],
) -> bool {
    use mf::ProjectFactGrainDirectionStatus as D;
    if !(Arc::ptr_eq(&value.index, index)
        && _current_factor_set_valid(&value.seed, index, seed)
        && _current_factor_set_valid(&value.requested, index, requested))
    {
        return false;
    }
    let Ok(expected) = pg::grain_dependency_closure(index, &value.seed) else {
        return false;
    };
    _current_factor_set_valid(&value.closure, index, &expected.factors)
        && value.status
            == if expected.mask.covers(&value.requested.mask) {
                D::Proven
            } else {
                D::NotProven
            }
}

/// py: `_project/project_query_block_ir_verification.py:3076`
pub fn _current_comparison_valid(
    value: &Arc<mf::ProjectFactGrainComparison>,
    index: &Arc<pg::ProjectGrainDependencyIndex>,
    left: &Arc<mf::ProjectFactContextualGrain>,
    right: &Arc<mf::ProjectFactContextualGrain>,
) -> bool {
    _current_comparison_of(value, index, left, right)
        && _current_determination_valid(&value.left_to_right, index, &left.factors, &right.factors)
        && _current_determination_valid(&value.right_to_left, index, &right.factors, &left.factors)
}

/// [`_current_comparison_valid`] but for the two directions.
fn _current_comparison_of(
    value: &Arc<mf::ProjectFactGrainComparison>,
    index: &Arc<pg::ProjectGrainDependencyIndex>,
    left: &Arc<mf::ProjectFactContextualGrain>,
    right: &Arc<mf::ProjectFactContextualGrain>,
) -> bool {
    Arc::ptr_eq(&value.left, left)
        && Arc::ptr_eq(&value.right, right)
        && Arc::ptr_eq(&value.index, index)
        && value.status
            == mf::_comparison_status(value.left_to_right.status, value.right_to_left.status)
}

/// py: `_project/project_query_block_ir_verification.py:3092`
///
/// Python first rejects cyclic `source_factor` ancestry; an `Arc` chain cannot be cyclic.
pub fn _check_current_candidates(
    region: &Arc<mf::ProjectCurrentMultiFactRegion>,
) -> Result<(), PyError> {
    let final_ = &region.region.final_properties;
    let evidence = region.evidence()?;
    let (basis, index) = (&final_.relational.grain, &evidence.grain_index);
    if !(Arc::ptr_eq(&region.final_properties, final_)
        && _same_objects(&index.universe.factors, &basis.factors)
        && _same_objects(&index.facts, &basis.dependencies)
        && index.matches_facts())
    {
        return Err(value_error(
            "Current grain index lost its exact final authority.",
        ));
    }
    // `grounds`: an insertion-ordered dict keyed by the ordered factor tuple.
    let mut grounds: Vec<(Vec<ProjectGrainFactorIdentity>, Vec<_>)> = Vec::new();
    for (kind, evidence, factors, allow_empty) in mf::current_candidate_grounds(&region.region)? {
        if !factors.is_empty() || allow_empty {
            let ordered = mf::_factor_set(index, &factors)?.factors.clone();
            match grounds.iter_mut().find(|(key, _)| *key == ordered) {
                Some((_, authorities)) => authorities.push((kind, evidence)),
                None => grounds.push((ordered, vec![(kind, evidence)])),
            }
        }
    }
    if evidence.actual_candidates.len() != grounds.len() {
        return Err(value_error(
            "Current candidates must retain every factor bucket.",
        ));
    }
    for (candidate, (factors, authorities)) in evidence.actual_candidates.iter().zip(&grounds) {
        if !(_current_factor_set_valid(&candidate.factors, index, factors)
            && candidate.authorities.len() == authorities.len()
            && candidate
                .authorities
                .iter()
                .zip(authorities)
                .all(|(actual, (kind, evidence))| {
                    actual.kind == *kind && _same_objects(&actual.evidence, evidence)
                }))
        {
            return Err(value_error(
                "Current candidates lost ordered input/output grounds.",
            ));
        }
    }
    Ok(())
}

/// What the pairs of aggregates of one region are checked against. Aggregates whose grains have the
/// same factors are one class, and their pairs share their proofs: each is checked once for its
/// two classes.
struct CurrentPairs<'a> {
    evidence: &'a mf::ProjectCurrentGrainEvidence,
    classes: Vec<usize>,
    /// The factors of each class, and what they determine.
    factors: Vec<Arc<pg::ProjectGrainFactorSet>>,
    closures: Vec<Arc<pg::ProjectGrainFactorSet>>,
    dominators: Vec<Mask>,
    /// The determinations that hold: the address of each, of its seed's factors and of the
    /// requested ones. The region and the pairs keep them all alive.
    determinations: HashSet<[usize; 3]>,
    /// The common grains that hold, by address and classes.
    common: HashSet<(usize, usize, usize)>,
}

impl<'a> CurrentPairs<'a> {
    fn new(
        evidence: &'a mf::ProjectCurrentGrainEvidence,
        links: &[Arc<ja::ProjectJoinedAggregateGrainLinkage>],
    ) -> Result<Self, PyError> {
        let index = &evidence.grain_index;
        let grains = links.iter().map(|link| &link.contextual_grain);
        let (classes, factors) = mf::grain_classes(index, grains)?;
        let closures = (factors.iter())
            .map(|factors| pg::grain_dependency_closure(index, factors))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            evidence,
            classes,
            factors,
            closures,
            dominators: mf::_candidate_dominator_masks(index, &evidence.actual_candidates)?,
            determinations: HashSet::new(),
            common: HashSet::new(),
        })
    }

    fn determination_valid(
        &mut self,
        value: &Arc<mf::ProjectFactGrainDetermination>,
        seed: usize,
        requested: &Arc<pg::ProjectGrainFactorSet>,
    ) -> bool {
        let (index, seed) = (&self.evidence.grain_index, &self.factors[seed]);
        let key = [
            Arc::as_ptr(value) as usize,
            Arc::as_ptr(seed) as usize,
            Arc::as_ptr(requested) as usize,
        ];
        self.determinations.contains(&key)
            || _current_determination_valid(value, index, &seed.factors, &requested.factors)
                && self.determinations.insert(key)
    }

    fn comparison_valid(
        &mut self,
        pair: &ja::ProjectJoinedAggregatePairLinkage,
        (left, right): (usize, usize),
    ) -> bool {
        let value = &pair.grain_comparison;
        let (left_grain, right_grain) = (&pair.left.contextual_grain, &pair.right.contextual_grain);
        let (left, right) = (self.classes[left], self.classes[right]);
        let requested = (self.factors[left].clone(), self.factors[right].clone());
        _current_comparison_of(value, &self.evidence.grain_index, left_grain, right_grain)
            && self.determination_valid(&value.left_to_right, left, &requested.1)
            && self.determination_valid(&value.right_to_left, right, &requested.0)
    }
}

/// py: `_project/project_query_block_ir_verification.py:3153`
fn _check_current_common(
    pair: &ja::ProjectJoinedAggregatePairLinkage,
    pairs: &mut CurrentPairs<'_>,
    (left, right): (usize, usize),
) -> Result<(), PyError> {
    use mf::ProjectCommonGrainStatus as S;
    let result = &pair.common_grain;
    let (left, right) = (pairs.classes[left], pairs.classes[right]);
    let checked = (Arc::as_ptr(result) as usize, left, right);
    if pairs.common.contains(&checked) {
        return Ok(());
    }
    let actual = &pairs.evidence.actual_candidates;
    let positions: Vec<usize> = (actual.iter().enumerate())
        .filter(|(_, candidate)| {
            [left, right]
                .iter()
                .all(|&class| pairs.closures[class].mask.covers(&candidate.factors.mask))
        })
        .map(|(position, _)| position)
        .collect();
    let common_mask: Mask = positions.iter().copied().collect();
    if !(_same_objects(&result.actual_candidates, actual)
        && result.common_candidates.len() == positions.len())
    {
        return Err(value_error(
            "Common grain must retain the complete actual candidates.",
        ));
    }
    for (evidence, &position) in result.common_candidates.iter().zip(&positions) {
        let candidate = &actual[position];
        if !(Arc::ptr_eq(&evidence.candidate, candidate)
            && Arc::ptr_eq(&evidence.left_to_candidate.requested, &candidate.factors)
            && Arc::ptr_eq(&evidence.right_to_candidate.requested, &candidate.factors)
            && pairs.determination_valid(&evidence.left_to_candidate, left, &candidate.factors)
            && pairs.determination_valid(&evidence.right_to_candidate, right, &candidate.factors))
        {
            return Err(value_error(
                "Common grain must retain exact candidate determinations.",
            ));
        }
    }
    let retained: Vec<_> = result
        .common_candidates
        .iter()
        .zip(&positions)
        .filter(|(_, position)| pairs.dominators[**position].and(&common_mask).is_zero())
        .map(|(evidence, _)| evidence.clone())
        .collect();
    let expected_status = match retained.len() {
        0 => S::None,
        1 => S::Unique,
        _ => S::Ambiguous,
    };
    if !_same_objects(&result.candidates, &retained) || result.status != expected_status {
        return Err(value_error(
            "Common grain cannot omit candidates or select a winner.",
        ));
    }
    pairs.common.insert(checked);
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:3216`
pub fn _check_current_join_properties(
    region: &Arc<cj::ProjectCurrentJoinRegion>,
) -> Result<(), PyError> {
    use pietto_ast::ast_nodes::AuthoredJoinKind as J;
    use pietto_project_core::_project::project_ir_properties::{
        ProjectIRPropertyAvailability as Av, ProjectIRProvidedPropertySlot as Slot,
    };
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as R;
    use pietto_project_core::py::ProjectIRProvidedNullExtensionOrProjectIRJoinUnavailableProperty as Null;
    if region.joins.is_empty()
        || !region
            .join_properties
            .last()
            .is_some_and(|last| Arc::ptr_eq(&region.final_properties, last))
    {
        return Err(value_error(
            "Current region lost its final JOIN properties.",
        ));
    }
    let mut previous: Option<&Arc<cj::ProjectCurrentJoinProperties>> = None;
    for (join, properties) in zip_strict(&region.joins, &region.join_properties)? {
        if !std::ptr::eq(properties.join.as_ptr(), Arc::as_ptr(join))
            || !matches!(&properties.relational.output,
                R::ProjectIRJoinRowOutput(output) if Arc::ptr_eq(output, &join.output))
            || previous.is_some_and(|previous| !Arc::ptr_eq(&join.left_input, &previous.relational))
            || !join
                .properties
                .get()
                .is_some_and(|retained| std::ptr::eq(retained.as_ptr(), Arc::as_ptr(properties)))
            || !_property_shape_valid(&properties.relational)?
            || !_fd_index_valid(&properties.relational)?
        {
            return Err(value_error(
                "Current JOIN properties require exact input/output roots.",
            ));
        }
        let fields = &join.output.row_shape.fields;
        let left_only = matches!(join.kind, J::Semi | J::Anti);
        let right_fields: &[_] = if left_only {
            &[]
        } else {
            &join.right_input.fields
        };
        let inputs: Vec<_> = join.left_input.fields.iter().chain(right_fields).collect();
        if fields.len() != inputs.len() {
            return Err(value_error(
                "Current JOIN must retain every surviving row occurrence.",
            ));
        }
        let id = |value: &Arc<_>| Arc::as_ptr(value) as *const () as usize;
        let rejected: std::collections::HashSet<(usize, usize)> = join
            .condition
            .null_rejections
            .iter()
            .map(|proof| (id(&proof.field.binding), proof.field.input_field.id()))
            .collect();
        for (position, (retained, incoming)) in fields.iter().zip(&inputs).enumerate() {
            let is_right = position >= join.left_input.fields.len();
            let (introduction, mut nulling_refs) = match (&join.left_input.output, is_right) {
                (R::ProjectIRJoinRowOutput(output), false) => {
                    let previous_field = py_index(&output.row_shape.fields, position as i64)?;
                    (
                        previous_field.introduction_use.clone(),
                        previous_field.nulling_joins.clone(),
                    )
                }
                _ => (
                    py_index(&join.input_uses, i64::from(is_right))?.clone(),
                    Vec::new(),
                ),
            };
            let null_extended = if is_right {
                matches!(join.kind, J::Left | J::Full)
            } else {
                matches!(join.kind, J::Right | J::Full)
            };
            if null_extended {
                nulling_refs.push(join.node.r#ref.clone());
            }
            let (binding, original) = py_index(&join.field_inputs, position as i64)?;
            let nullability = cj::resolved_join_field_nullability(
                join.kind,
                incoming.effective_nullability,
                !nulling_refs.is_empty(),
                rejected.contains(&(binding.as_ref().map_or(0, id), original.id())),
            );
            if retained.field_position != position as i64
                || !Arc::ptr_eq(&retained.evidence, &incoming.evidence)
                || !Arc::ptr_eq(&retained.introduction_use, &introduction)
                || !_same_objects(&retained.nulling_joins, &nulling_refs)
                || retained.effective_nullability != nullability
            {
                return Err(value_error(
                    "JOIN field must retain its exact input and NULL proof.",
                ));
            }
        }
        let nulling = fields.iter().any(|field| !field.nulling_joins.is_empty());
        let valid_null = match &properties.null_extension {
            Null::ProjectIRProvidedNullExtension(extension) => {
                nulling
                    && Arc::ptr_eq(&extension.output, &join.output)
                    && _same_objects(&extension.fields, fields)
            }
            Null::ProjectIRJoinUnavailableProperty(unavailable) => {
                !nulling
                    && Arc::ptr_eq(&unavailable.output, &join.output)
                    && unavailable.property_slot == Slot::NullExtension
                    && unavailable.availability == Av::NotApplicable
            }
        };
        let ordering = &properties.ordering;
        if !valid_null
            || !(Arc::ptr_eq(&ordering.output, &join.output)
                && ordering.property_slot == Slot::RelationResultOrdering
                && ordering.availability == Av::Unknown)
        {
            return Err(value_error(
                "Current JOIN NULL/order properties cannot borrow an output.",
            ));
        }
        previous = Some(properties);
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:3316`
pub fn _check_current_readiness(
    readiness: &Arc<ProjectConcreteJoinedRowSemantics>,
    region: &Arc<cj::ProjectCurrentJoinRegion>,
) -> Result<(), PyError> {
    use pietto_project_core::_project::project_scalar_references::ProjectScalarSourceField as Source;
    let bridge = &readiness.property_bridge;
    let environment = &readiness.namespaces.binding_environment;
    let relational = bridge.relational();
    let scalar_fields: Vec<_> = readiness
        .fields
        .iter()
        .map(|member| member.scalar_field.clone())
        .collect();
    if !(Arc::ptr_eq(&bridge.row_source, &environment.row_source)
        && Arc::ptr_eq(&bridge.multifact_region.region, region)
        && Arc::ptr_eq(&bridge.properties, &region.final_properties)
        && readiness.fields.len() == relational.fields.len()
        && _same_objects(&scalar_fields, &environment.scalar_environment.fields))
    {
        return Err(value_error(
            "Current readiness lost its exact JOIN property bridge.",
        ));
    }
    let mut uses = Vec::new();
    for join in &region.joins {
        let inputs = [join.left_input.clone(), join.right_input.clone()];
        for (use_, properties) in zip_strict(&join.input_uses, &inputs)? {
            uses.push((use_.clone(), properties.clone()));
        }
    }
    let last = region
        .joins
        .last()
        .ok_or_else(|| value_error("IndexError: tuple index out of range"))?;
    let joined_fields = zip_strict(&readiness.fields, &last.output.row_shape.fields)?;
    for ((member, joined), property_field) in zip_strict(&joined_fields, &relational.fields)? {
        if !(Arc::ptr_eq(&member.joined_field, joined)
            && Arc::ptr_eq(&member.property_field, property_field)
            && matches!(&member.scalar_field.source_field,
                Source::ProjectIRJoinedRowField(field) if Arc::ptr_eq(field, joined))
            && property_field.effective_nullability == joined.effective_nullability
            && member.scalar_field.value_type
                == project_row_field_to_semantic_value_type(
                    &joined.evidence,
                    joined.effective_nullability,
                    false,
                )
            && member.input_field.output.py_id() == member.input_properties.output.py_id()
            && Arc::ptr_eq(&member.input_field.evidence, &joined.evidence)
            && member
                .input_properties
                .fields
                .iter()
                .any(|item| Arc::ptr_eq(&member.input_field, item))
            && uses.iter().any(|(use_, properties)| {
                Arc::ptr_eq(&joined.introduction_use, use_)
                    && Arc::ptr_eq(&member.input_properties, properties)
            }))
        {
            return Err(value_error(
                "Current field lost its exact input introduction.",
            ));
        }
    }
    _check_current_candidates(&bridge.multifact_region)
}

/// The fields `_check_current_protections` and `_check_current_aggregate_result` read on
/// either aggregation result variant.
struct _AggregationView<'a> {
    filter_id: usize,
    mode: Option<ja::ProjectJoinedAggregationMode>,
    group_protections: &'a [Arc<ja::ProjectJoinedGroupProtection>],
    grain_linkages: &'a [Arc<ja::ProjectJoinedAggregateGrainLinkage>],
    pair_linkages: &'a [Arc<ja::ProjectJoinedAggregatePairLinkage>],
    terminal: Option<&'a Arc<ja::ProjectNonConcreteJoinedAggregation>>,
}

fn _aggregation_view(result: &ja::ProjectJoinedAggregationResult) -> _AggregationView<'_> {
    use ja::ProjectJoinedAggregationResult as A;
    match result {
        A::ProjectConcreteJoinedAggregation(r) => _AggregationView {
            filter_id: r.input_filter.py_id(),
            mode: Some(r.mode),
            group_protections: &r.group_protections,
            grain_linkages: &r.grain_linkages,
            pair_linkages: &r.pair_linkages,
            terminal: None,
        },
        A::ProjectNonConcreteJoinedAggregation(r) => _AggregationView {
            filter_id: r.input_filter.py_id(),
            mode: r.mode,
            group_protections: &r.group_protections,
            grain_linkages: &r.grain_linkages,
            pair_linkages: &r.pair_linkages,
            terminal: Some(r),
        },
    }
}

/// py: `_project/project_query_block_ir_verification.py:3366`
pub fn _check_current_protections(
    ast: &Ast,
    clause: Option<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByClause>>,
    result: &ja::ProjectJoinedAggregationResult,
    keys: &[ProjectJoinedAnyGroupKey],
    region: &Arc<mf::ProjectCurrentMultiFactRegion>,
) -> Result<(), PyError> {
    let view = _aggregation_view(result);
    let group_issue = view.terminal.is_some_and(|r| {
        r.group_key_results.iter().any(|key| {
            matches!(
                key,
                ja::ProjectJoinedGroupKeyResult::ProjectJoinedGroupKeyIssue(_)
            )
        })
    });
    let members = if view.mode == Some(ja::ProjectJoinedAggregationMode::Grouped) && !group_issue {
        ja::_protection_members(&ja::keys_of_every_set(ast, clause, keys))
    } else {
        Vec::new()
    };
    if view.group_protections.len() != members.len() {
        return Err(value_error(
            "Current group protections must cover every input root.",
        ));
    }
    for (protection, (properties, introduction, direct, computed)) in
        view.group_protections.iter().zip(&members)
    {
        let classes: Vec<_> = direct
            .iter()
            .map(|key| ja::_value_class_for_input_field(properties, &key.field_semantics))
            .collect::<Result<_, _>>()?;
        let (seed, strict_keys, determinations, factors) = ja::resolved_group_protection(
            properties,
            &IntroductionUse::ProjectIRJoinInputUseOccurrence(introduction.clone()),
            &region.final_properties.relational.grain,
            &classes,
        )?;
        if !(protection.input_filter.py_id() == view.filter_id
            && Arc::ptr_eq(&protection.input_properties, properties)
            && Arc::ptr_eq(&protection.introduction_use, introduction)
            && _same_objects(&protection.group_keys, direct)
            && _same_objects(&protection.computed_keys, computed)
            && Arc::ptr_eq(&protection.seed.index, &properties.fd_index)
            && protection.seed == seed
            && _same_objects(&protection.strict_keys, &strict_keys)
            && protection.determinations.len() == determinations.len()
            && protection
                .determinations
                .iter()
                .zip(&determinations)
                .all(|(actual, expected)| {
                    Arc::ptr_eq(&actual.seed, &protection.seed)
                        && Arc::ptr_eq(&actual.requested.index, &properties.fd_index)
                        && actual.requested == expected.requested
                        && actual.closure == expected.closure
                        && actual.status == expected.status
                })
            && _same_objects(&protection.protected_factors, &factors))
        {
            return Err(value_error(
                "Current group protection lost its complete STRICT-key proof.",
            ));
        }
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:3424`
pub fn _current_orphan_dependencies(
    aggregate: &Arc<ja::ProjectJoinedAggregateOccurrence>,
    keys: &[ProjectJoinedAnyGroupKey],
    region: &Arc<mf::ProjectCurrentMultiFactRegion>,
    ast: &Ast,
) -> Result<Vec<Arc<pg::ProjectGrainDependencyFact>>, PyError> {
    let arguments = &ast.get(aggregate.call).arguments;
    // Every Rust region JOIN is a `ProjectCurrentBinaryJoin`.
    if arguments.is_empty() || region.region.joins.is_empty() {
        return Ok(Vec::new());
    }
    let input_filter = &aggregate.input_filter;
    let occurrences: Vec<_> = keys
        .iter()
        .filter(|key| {
            matches!(
                key,
                ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(_)
            )
        })
        .cloned()
        .collect();
    let groups = ja::_protection_members(&occurrences);
    let mut grouped_holder = |target: ja::UseKey| -> Result<bool, PyError> {
        for (properties, use_, direct, _) in &groups {
            if Arc::as_ptr(use_) as ja::UseKey == target
                && ja::_grouped_nullable_key(
                    properties,
                    &direct
                        .iter()
                        .map(|key| {
                            ja::_value_class_for_input_field(properties, &key.field_semantics)
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                    &ja::_current_non_null_classes(input_filter, properties, use_),
                )
            {
                return Ok(true);
            }
        }
        Ok(false)
    };
    let joins: Vec<_> = region
        .region
        .joins
        .iter()
        .map(|join| ja::_region_join(ast, &region.region, join))
        .collect::<Result<_, _>>()?;
    let mut unread = ja::current_unread(input_filter, &input_filter.namespace, arguments[0]);
    let held = ja::current_held(input_filter);
    ja::resolved_orphan_free_dependencies(
        &region.final_properties.relational.grain,
        &joins,
        &region.orphans,
        &mut |nulls, maybe| unread.unread(ast, nulls, maybe),
        &mut grouped_holder,
        &mut |nulls, maybe| held.held(ast, nulls, maybe),
    )
}

/// `type(actual) is type(expected)` plus identical reference expression, environment and target.
fn _same_resolution(
    actual: &pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution,
    expected: &pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution,
) -> bool {
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as N;
    let target = match (actual, expected) {
        (N::ProjectJoinedLetReferenceResolution(a), N::ProjectJoinedLetReferenceResolution(e)) => {
            Arc::ptr_eq(&a.target, &e.target)
        }
        (N::ProjectScalarReferenceResolution(a), N::ProjectScalarReferenceResolution(e)) => {
            _same_optional(&a.target, &e.target)
        }
        _ => return false,
    };
    target
        && actual.reference().expression == expected.reference().expression
        && Arc::ptr_eq(
            &actual.reference().environment,
            &expected.reference().environment,
        )
}

/// `actual is expected` for optional shared objects.
fn _same_optional<T>(actual: &Option<Arc<T>>, expected: &Option<Arc<T>>) -> bool {
    match (actual, expected) {
        (None, None) => true,
        (Some(actual), Some(expected)) => Arc::ptr_eq(actual, expected),
        _ => false,
    }
}

/// py: `_project/project_query_block_ir_verification.py:3464`
pub fn _check_current_aggregate_result(
    result: &ja::ProjectJoinedAggregationResult,
    readiness: &Arc<ProjectConcreteJoinedRowSemantics>,
    reads: &mut ProjectReads,
    ast: &Ast,
) -> Result<(), PyError> {
    use ja::ProjectJoinedAggregationNonConcreteReason as Reason;
    use ja::ProjectJoinedAggregationResult as A;
    use ja::{ProjectJoinedAggregateResult as AggR, ProjectJoinedGroupKeyResult as KeyR};
    use pietto_ast::ast_nodes::{Expr, NameOrDotted};
    use pietto_project_core::_project::project_grain::ProjectGrainBasisState as State;
    use pietto_project_core::_project::project_ir_joins::JoinUseRef;
    use pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowFilterResult as F;
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as N;
    use pietto_project_core::py::{NameExprOrDottedNameExpr, TableDefOrQueryDef as Def};
    use pietto_semantic::semantic::aggregates as sa;
    use std::collections::HashMap;
    let view = _aggregation_view(result);
    let terminal = view.terminal;
    let (input_filter, joined) = match result {
        A::ProjectConcreteJoinedAggregation(r) => {
            (Some(&r.input_filter), &r.input_filter.joined_semantics)
        }
        A::ProjectNonConcreteJoinedAggregation(r) => match &r.input_filter {
            F::ProjectConcreteJoinedRowFilter(f) => (Some(f), &f.joined_semantics),
            F::ProjectNonConcreteJoinedRowFilter(f) => (None, &f.joined_semantics),
        },
    };
    if !Arc::ptr_eq(joined, readiness) {
        return Err(value_error(
            "Current aggregate lost its retained row semantics.",
        ));
    }
    let input_filter = match (input_filter, terminal) {
        (Some(input_filter), _) => input_filter,
        (None, terminal) => {
            if !terminal.is_some_and(|r| {
                r.reason == Reason::UpstreamFilterNonConcrete
                    && r.mode.is_none()
                    && r.group_key_results.is_empty()
                    && r.aggregate_results.is_empty()
                    && r.stage_outputs.is_empty()
                    && r.selected_output_issues.is_empty()
                    && r.group_protections.is_empty()
                    && r.grain_linkages.is_empty()
                    && r.pair_linkages.is_empty()
                    && r.grain_blocker.is_none()
                    && r.satisfying.is_none()
                    && r.diagnostics.is_empty()
            }) {
                return Err(value_error(
                    "Upstream filter terminal cannot publish partial aggregate proof.",
                ));
            }
            return Ok(());
        }
    };
    let region = readiness.multifact_region();
    let (basis, index) = (
        &region.final_properties.relational.grain,
        &region.evidence()?.grain_index,
    );
    let definition = ja::_definition(input_filter)?;
    let key_results: Vec<KeyR> = match result {
        A::ProjectConcreteJoinedAggregation(r) => r
            .group_keys
            .iter()
            .map(|key| match key {
                ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(k) => {
                    KeyR::ProjectJoinedGroupKeyOccurrence(k.clone())
                }
                ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(k) => {
                    KeyR::ProjectJoinedComputedGroupKeyOccurrence(k.clone())
                }
            })
            .collect(),
        A::ProjectNonConcreteJoinedAggregation(r) => r.group_key_results.clone(),
    };
    let aggregate_results: Vec<AggR> = match result {
        A::ProjectConcreteJoinedAggregation(r) => r
            .aggregates
            .iter()
            .map(|item| AggR::ProjectJoinedAggregateOccurrence(item.clone()))
            .collect(),
        A::ProjectNonConcreteJoinedAggregation(r) => r.aggregate_results.clone(),
    };
    let (group_by, select_items) = match definition {
        Def::TableDef(id) => (ast.get(id).group_by_clause, &ast.get(id).select_items),
        Def::QueryDef(id) => (ast.get(id).group_by_clause, &ast.get(id).select_items),
    };
    let expected_keys: &[_] = match group_by {
        None => &[],
        Some(clause) => &ast.get(clause).items,
    };
    let mut expected_aggregates = Vec::new();
    for (position, &item) in select_items.iter().enumerate() {
        let expression = ast.get(item).expression;
        if matches!(expression, Expr::WindowExpr(_))
            || !sa::contains_semantic_aggregate(ast, expression)
        {
            continue;
        }
        let calls = match sa::aggregate_composition_leaves(ast, expression) {
            Some(parts) => parts
                .into_iter()
                .filter(|part| sa::is_semantic_aggregate_call(ast, *part))
                .collect(),
            None => vec![expression],
        };
        expected_aggregates.extend(calls.into_iter().map(|call| (position as i64, item, call)));
    }
    let key_header = |key: &KeyR| match key {
        KeyR::ProjectJoinedGroupKeyOccurrence(k) => {
            (k.input_filter.clone(), k.item, k.source_ordinal)
        }
        KeyR::ProjectJoinedComputedGroupKeyOccurrence(k) => {
            (k.input_filter.clone(), k.item, k.source_ordinal)
        }
        KeyR::ProjectJoinedGroupKeyIssue(k) => (k.input_filter.clone(), k.item, k.source_ordinal),
    };
    let aggregate_header = |item: &AggR| match item {
        AggR::ProjectJoinedAggregateOccurrence(a) => (
            a.input_filter.clone(),
            a.item,
            a.selected_output_ordinal,
            Some(a.call),
        ),
        AggR::ProjectJoinedAggregateIssue(a) => (
            a.input_filter.clone(),
            a.item,
            a.selected_output_ordinal,
            None,
        ),
    };
    if view.mode != Some(ja::_mode(ast, &definition))
        || key_results.len() != expected_keys.len()
        || key_results
            .iter()
            .zip(expected_keys)
            .enumerate()
            .any(|(position, (key, item))| {
                let (filter, key_item, ordinal) = key_header(key);
                !Arc::ptr_eq(&filter, input_filter)
                    || key_item != *item
                    || ordinal != position as i64
            })
        || aggregate_results.len() != expected_aggregates.len()
        || aggregate_results.iter().zip(&expected_aggregates).any(
            |(item, (position, source, call))| {
                let (filter, item_source, ordinal, item_call) = aggregate_header(item);
                !Arc::ptr_eq(&filter, input_filter)
                    || item_source != *source
                    || ordinal != *position
                    || item_call.is_some_and(|item_call| Expr::CallExpr(item_call) != *call)
            },
        )
    {
        return Err(value_error(
            "Current aggregate evidence must retain authored occurrence order.",
        ));
    }
    let keys: Vec<ProjectJoinedAnyGroupKey> = key_results
        .iter()
        .filter_map(|key| match key {
            KeyR::ProjectJoinedGroupKeyOccurrence(k) => Some(
                ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(k.clone()),
            ),
            KeyR::ProjectJoinedComputedGroupKeyOccurrence(k) => {
                Some(ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(k.clone()))
            }
            KeyR::ProjectJoinedGroupKeyIssue(_) => None,
        })
        .collect();
    let aggregates: Vec<_> = aggregate_results
        .iter()
        .filter_map(|item| match item {
            AggR::ProjectJoinedAggregateOccurrence(a) => Some(a.clone()),
            AggR::ProjectJoinedAggregateIssue(_) => None,
        })
        .collect();
    if !_same_objects(&input_filter.fields, &readiness.fields)
        || !Arc::ptr_eq(&input_filter.namespace, &readiness.post_let)
    {
        return Err(value_error(
            "Current filter must retain every exact input field.",
        ));
    }
    for key in &keys {
        let (item, actual) = match key {
            ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(k) => {
                (k.item, k.resolutions.clone())
            }
            ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(k) => (
                k.item,
                vec![N::ProjectJoinedLetReferenceResolution(
                    k.resolutions.0.clone(),
                )],
            ),
        };
        let expression = match ast.get(item).key {
            NameOrDotted::NameExpr(id) => NameExprOrDottedNameExpr::NameExpr(id),
            NameOrDotted::DottedNameExpr(id) => NameExprOrDottedNameExpr::DottedNameExpr(id),
        };
        let (resolutions, source_field, computed_key) =
            ja::_direct_field_resolution(ast, input_filter, &expression, true)?;
        if actual.len() != resolutions.len()
            || actual
                .iter()
                .zip(&resolutions)
                .any(|(actual, expected)| !_same_resolution(actual, expected))
        {
            return Err(value_error(
                "Current group key lost its exact resolved reference path.",
            ));
        }
        let valid_key = match key {
            ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(k) => {
                !computed_key
                    && source_field
                        .as_ref()
                        .is_some_and(|field| Arc::ptr_eq(&k.field_semantics, field))
                    && resolutions
                        .last()
                        .is_some_and(|last| k.effective_expression == last.reference().expression)
            }
            ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(k) => {
                computed_key
                    && resolutions.len() == 1
                    && _same_objects(
                        &k.field_dependencies,
                        &ja::_let_field_dependencies(ast, input_filter, &k.let_value())?,
                    )
            }
        };
        if !valid_key {
            return Err(value_error("Current group key borrowed field semantics."));
        }
    }
    for aggregate in &aggregates {
        let call = Expr::CallExpr(aggregate.call);
        if sa::semantic_aggregate_call_name(ast, call).as_deref()
            != Some(aggregate.function_name.as_str())
        {
            return Err(value_error(
                "Current aggregate lost its exact canonical function.",
            ));
        }
        let arguments = &ast.get(aggregate.call).arguments;
        let dependencies = match arguments.first() {
            Some(&first) => {
                let Some(analysis) = aggregate.argument_analysis.as_ref().filter(|analysis| {
                    analysis.expression == first
                        && Arc::ptr_eq(&analysis.namespace, &input_filter.namespace)
                }) else {
                    return Err(value_error(
                        "Current aggregate lost its exact argument analysis.",
                    ));
                };
                // A distinct-tuple count reads its other fields as written.
                let mut dependencies = ja::_resolved_field_dependencies(
                    ast,
                    input_filter,
                    &input_filter.namespace,
                    analysis.normalized_expression(),
                    &analysis.existence_values,
                )?;
                if sa::is_count_distinct_tuple(ast, call) {
                    for &member in &arguments[1..] {
                        dependencies.extend(ja::_resolved_field_dependencies(
                            ast,
                            input_filter,
                            &input_filter.namespace,
                            member,
                            &[],
                        )?);
                    }
                }
                dependencies
            }
            None => {
                if aggregate.argument_analysis.is_some() {
                    return Err(value_error(
                        "Zero-argument aggregate cannot retain argument analysis.",
                    ));
                }
                Vec::new()
            }
        };
        if aggregate.field_dependencies.len() != dependencies.len()
            || aggregate.field_dependencies.iter().zip(&dependencies).any(
                |(dependency, (reference, resolution, let_path, source_field))| {
                    !Arc::ptr_eq(&dependency.input_filter, input_filter)
                        || dependency.item != aggregate.item
                        || dependency.selected_output_ordinal != aggregate.selected_output_ordinal
                        || !Arc::ptr_eq(&dependency.reference, &dependency.resolution.reference)
                        || dependency.reference.expression != reference.expression
                        || !Arc::ptr_eq(&dependency.reference.environment, &reference.environment)
                        || !_same_optional(&dependency.resolution.target, &resolution.target)
                        || !_same_objects(&dependency.let_path, let_path)
                        || !Arc::ptr_eq(&dependency.field_semantics, source_field)
                },
            )
        {
            return Err(value_error(
                "Current aggregate must retain every ordered field read.",
            ));
        }
    }
    _check_current_protections(ast, group_by, result, &keys, &region)?;
    // Asked again of the relations, not taken from what the build found.
    // Only aggregates that read every row need no key of an input whose rows have none.
    let mut unnamed = false;
    if basis.state == State::Unknown {
        for aggregate in &aggregates {
            unnamed |= !ja::reads_every_row(ast, aggregate)?;
        }
    }
    let calls = if unnamed || view.grain_linkages.iter().any(|link| link.read_once) {
        ja::calls_read_once(ast, input_filter, reads)
    } else {
        HashMap::new()
    };
    let unnamed = unnamed && !ja::unnamed_rows_read_once(ast, &aggregates, &calls);
    let link_aggregates: &[_] = if basis.state == State::Unknown {
        &[]
    } else {
        &aggregates
    };
    let linked: Vec<_> = view
        .grain_linkages
        .iter()
        .map(|link| link.aggregate.clone())
        .collect();
    if !_same_objects(&linked, link_aggregates) {
        return Err(value_error(
            "Current aggregate grain links must cover every retained aggregate.",
        ));
    }
    let protected_factors: Vec<_> = view
        .group_protections
        .iter()
        .flat_map(|protection| protection.protected_factors.iter().cloned())
        .collect();
    let protected = ja::_ordered_factors(&basis.active, &protected_factors)?;
    let computed = if view.grain_linkages.is_empty() {
        Vec::new()
    } else {
        let reads: Vec<_> = keys
            .iter()
            .filter_map(|key| match key {
                ProjectJoinedAnyGroupKey::ProjectJoinedComputedGroupKeyOccurrence(k) => Some(k),
                ProjectJoinedAnyGroupKey::ProjectJoinedGroupKeyOccurrence(_) => None,
            })
            .flat_map(|key| key.field_dependencies.iter())
            .map(|read| {
                (
                    read.input_properties.grain.clone(),
                    IntroductionUse::ProjectIRJoinInputUseOccurrence(read.introduction_use()),
                )
            })
            .collect();
        ja::computed_key_factors(basis, &reads)?
    };
    let joins: Vec<_> = region
        .region
        .joins
        .iter()
        .map(|join| {
            let uses: Vec<_> = join
                .input_uses
                .iter()
                .map(|use_| JoinUseRef::Project(use_.r#ref.clone()))
                .collect();
            (join.clone(), uses)
        })
        .collect();
    for link in view.grain_linkages {
        let aggregate = &link.aggregate;
        let reads: Vec<_> = aggregate
            .field_dependencies
            .iter()
            .map(|dependency| {
                (
                    dependency.field_semantics.input_properties.grain.clone(),
                    IntroductionUse::ProjectIRJoinInputUseOccurrence(
                        dependency.field_semantics.introduction_use(),
                    ),
                )
            })
            .collect();
        let arguments = if link.read_once && calls.get(&aggregate.call) == Some(&true) {
            basis.active.clone()
        } else if let Some(values) = ja::argument_values(ast, aggregate, true)? {
            ja::conditional_factors(index, basis, &values, &protected)?
        } else {
            ja::resolved_argument_factors(
                basis,
                &aggregate.function_name,
                !ast.get(aggregate.call).arguments.is_empty(),
                &reads,
            )?
        };
        let combined = ja::_ordered_factors(
            &basis.active,
            &arguments
                .iter()
                .chain(&protected)
                .cloned()
                .collect::<Vec<_>>(),
        )?;
        if !(Arc::ptr_eq(&link.multifact_region, &region)
            && Arc::ptr_eq(&link.final_grain, basis)
            && _same_objects(&link.argument_factors, &arguments)
            && _same_objects(&link.group_protection_factors, &protected)
            && _same_objects(&link.computed_key_factors, &computed)
            && _current_factor_set_valid(&link.combined_seed, index, &combined))
        {
            return Err(value_error(
                "Current aggregate grain link lost its exact roots or seed.",
            ));
        }
        let closure = ja::aggregate_closure(
            index,
            &_current_orphan_dependencies(aggregate, &keys, &region, ast)?,
            &link.combined_seed,
            &basis.active,
        )?;
        let (context, full) = (&link.contextual_grain, &link.final_comparison.right);
        let state = if closure.factors.is_empty() {
            State::Global
        } else {
            State::Factorized
        };
        if !(_current_factor_set_valid(&link.closure, index, &closure.factors)
            && Arc::ptr_eq(&context.authority, basis)
            && context.evidence.py_id() == aggregate.py_id()
            && context.state == state
            && _same_objects(&context.factors, &closure.factors)
            && Arc::ptr_eq(&full.authority, basis)
            && full.evidence.py_id() == region.final_properties.py_id()
            && full.state == basis.state
            && _same_objects(&full.factors, &basis.active)
            && _current_comparison_valid(&link.final_comparison, index, context, full))
        {
            return Err(value_error(
                "Current aggregate contextual grain lost its closure proof.",
            ));
        }
        let exposures = ja::resolved_multiplicity_exposures(&link.final_comparison, &joins)?;
        let (risks, requirements) = if exposures.is_empty() {
            (Vec::new(), Vec::new())
        } else {
            (
                vec![mf::ProjectMultiFactMultiplicityRisk::FanoutRisk],
                vec![mf::ProjectMultiFactRequirement::AggregateAlgebraRequired],
            )
        };
        if link.multiplicity_exposures.len() != exposures.len()
            || link.multiplicity_exposures.iter().zip(&exposures).any(
                |(exposure, (join, factors))| {
                    !Arc::ptr_eq(&exposure.join, join)
                        || !_same_objects(&exposure.factor_additions, factors)
                },
            )
            || link.multiplicity_risks != risks
            || link.requirements != requirements
        {
            return Err(value_error(
                "Current aggregate fanout must retain every exact exposure.",
            ));
        }
    }
    let pairs: Vec<_> = view
        .grain_linkages
        .iter()
        .enumerate()
        .flat_map(|(position, left)| {
            (view.grain_linkages.iter().enumerate())
                .skip(position + 1)
                .map(move |(other, right)| ((position, other), left, right))
        })
        .collect();
    if view.pair_linkages.len() != pairs.len() {
        return Err(value_error(
            "Current aggregate pairs must retain every ordered pair.",
        ));
    }
    let links = if pairs.is_empty() {
        &[]
    } else {
        view.grain_linkages
    };
    let mut checks = CurrentPairs::new(region.evidence()?, links)?;
    for (pair, &(positions, left, right)) in view.pair_linkages.iter().zip(&pairs) {
        if !(Arc::ptr_eq(&pair.left, left)
            && Arc::ptr_eq(&pair.right, right)
            && checks.comparison_valid(pair, positions))
        {
            return Err(value_error(
                "Current aggregate pair lost its exact participants.",
            ));
        }
        _check_current_common(pair, &mut checks, positions)?;
        let (structural, finer, chasms) = ja::resolved_pair_shape(
            &left.contextual_grain,
            &right.contextual_grain,
            &pair.grain_comparison,
            &pair.common_grain,
        );
        let mut risks = Vec::new();
        if !left.multiplicity_exposures.is_empty() || !right.multiplicity_exposures.is_empty() {
            risks.push(mf::ProjectMultiFactMultiplicityRisk::FanoutRisk);
        }
        if !chasms.is_empty() {
            risks.push(mf::ProjectMultiFactMultiplicityRisk::CrossFactMultiplication);
        }
        let required = structural == mf::ProjectMultiFactStructuralAlignment::ReaggregationRequired
            || !risks.is_empty();
        let finer_valid = match (&pair.finer, finer) {
            (None, None) => true,
            (Some(actual), Some(side)) => Arc::ptr_eq(actual, if side == 0 { left } else { right }),
            _ => false,
        };
        let requirements = if required {
            vec![mf::ProjectMultiFactRequirement::AggregateAlgebraRequired]
        } else {
            Vec::new()
        };
        if !(pair.structural == structural
            && finer_valid
            && _same_objects(&pair.chasm_candidates, &chasms)
            && pair.multiplicity_risks == risks
            && pair.requirements == requirements)
        {
            return Err(value_error(
                "Current aggregate pair cannot omit risks or choose candidates.",
            ));
        }
    }
    let has_risk = view
        .grain_linkages
        .iter()
        .any(|link| !link.requirements.is_empty())
        || view
            .pair_linkages
            .iter()
            .any(|pair| !pair.requirements.is_empty());
    if let Some(r) = terminal {
        let expected = if key_results
            .iter()
            .any(|key| matches!(key, KeyR::ProjectJoinedGroupKeyIssue(_)))
        {
            Some(Reason::GroupKeyNonConcrete)
        } else if aggregate_results
            .iter()
            .any(|item| matches!(item, AggR::ProjectJoinedAggregateIssue(_)))
        {
            Some(Reason::AggregateNonConcrete)
        } else if !r.selected_output_issues.is_empty() {
            Some(Reason::SelectedOutputNonConcrete)
        } else if unnamed {
            Some(Reason::IntrinsicGrainNonConcrete)
        } else if has_risk {
            Some(Reason::AggregateAlgebraRequired)
        } else if r.satisfying.as_ref().is_some_and(|satisfying| {
            satisfying.status == ja::ProjectJoinedSatisfyingStatus::NonConcrete
        }) {
            Some(Reason::SatisfyingNonConcrete)
        } else {
            None
        };
        let blocker_valid = if expected == Some(Reason::IntrinsicGrainNonConcrete) {
            r.grain_blocker
                .as_ref()
                .is_some_and(|blocker| Arc::ptr_eq(blocker, basis))
        } else {
            r.grain_blocker.is_none()
        };
        if Some(r.reason) != expected || !blocker_valid {
            return Err(value_error(
                "Current aggregate terminal lost its actual blocking proof.",
            ));
        }
    } else if has_risk || unnamed {
        return Err(value_error(
            "Concrete aggregate cannot retain unresolved risk.",
        ));
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:3885`
///
/// Check retained current proofs even when their owner allocates no IR.
pub fn _verify_current_proofs(
    root: &std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<std::sync::Arc<
        crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationIssue,
    >>,
    ast: &Ast,
) -> Result<(), PyError> {
    use pietto_project_core::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43 as Readiness;
    use pietto_project_core::py::ProjectCurrentMaterializedInputOrProjectCurrentJoinRegion as Event;
    let overlay = &root.completed.effective_outputs;
    let (regions, readiness_values) = (&overlay.current_regions, &overlay.current_readiness);
    let region_owners: Vec<_> = regions
        .iter()
        .map(|region| region.ledger.owner.clone())
        .collect();
    let scheduled: Vec<_> = overlay
        .schedule
        .iter()
        .filter(|owner| {
            regions
                .iter()
                .any(|region| Arc::ptr_eq(&region.ledger.owner, owner))
        })
        .cloned()
        .collect();
    let events: Vec<_> = overlay
        .allocation_events
        .iter()
        .filter_map(|event| match event {
            Event::ProjectCurrentJoinRegion(region) => Some(region.clone()),
            Event::ProjectCurrentMaterializedInput(_) => None,
        })
        .collect();
    if !(regions.len() == readiness_values.len()
        && _same_objects(&region_owners, &scheduled)
        && _same_objects(regions, &events))
    {
        _record(
            issues,
            ProjectIRQueryBlockVerificationIssueKind::SemanticEvidence,
            None,
        );
        return Ok(());
    }
    let mut tails = overlay.current_tails.iter();
    let mut reads = ProjectReads::default();
    for (region, readiness) in regions.iter().zip(readiness_values) {
        let tail = match readiness {
            Readiness::ProjectConcreteJoinedRowSemantics(_) => tails.next(),
            Readiness::ProjectNonConcreteJoinedRowSemantics(_) => None,
        };
        if _current_region_proofs(root, region, readiness, tail, &mut reads, ast).is_err() {
            _record(
                issues,
                ProjectIRQueryBlockVerificationIssueKind::SemanticEvidence,
                None,
            );
        }
    }
    if tails.next().is_some() {
        _record(
            issues,
            ProjectIRQueryBlockVerificationIssueKind::SemanticEvidence,
            None,
        );
    }
    Ok(())
}

/// The `try` body of `_verify_current_proofs` for one region (any `Err` is recorded).
fn _current_region_proofs(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    region: &Arc<cj::ProjectCurrentJoinRegion>,
    readiness: &pietto_project_core::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43,
    tail: Option<
        &Arc<pietto_project_core::_project::project_joined_qualify::ProjectJoinedQualifySet>,
    >,
    reads: &mut ProjectReads,
    ast: &Ast,
) -> Result<(), PyError> {
    use ja::ProjectJoinedAggregationResult as A;
    use pietto_project_core::_project::project_final_outputs::{
        ProjectCompletionBlocker as Blocker, ProjectEffectiveOutputCompletionEntry as E,
        ProjectEffectiveOutputCompletionTerminalReason as Reason,
    };
    use pietto_project_core::_project::project_joined_qualify::ProjectJoinedQualifyResult as Q;
    use pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowFilterResult as F;
    use pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowStageResult as WS;
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedLetNamespaceResult as NS;
    use pietto_project_core::py::ProjectConcreteJoinedRowSemanticsOrProjectNonConcreteJoinedRowSemanticsEtc7d2e43 as Readiness;
    use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Operative;
    let overlay = &root.completed.effective_outputs;
    let owners: Vec<_> = root
        .entries
        .iter()
        .filter(|entry| Arc::ptr_eq(&entry.owner(), &region.ledger.owner))
        .collect();
    let operative = match &overlay.operative_conditions {
        Some(Operative::ProjectJoinConditionSet(set)) => &set.entries,
        Some(Operative::ProjectJoinConditionCompletion(completion)) => &completion.entries,
        None => {
            return Err(value_error(
                "AttributeError: 'NoneType' object has no attribute 'entries'",
            ));
        }
    };
    let region_operative: Vec<_> = operative
        .iter()
        .filter(|condition| Arc::ptr_eq(&condition.ledger, &region.ledger))
        .cloned()
        .collect();
    if owners.len() != 1
        || !overlay
            .condition_authority
            .as_ref()
            .is_some_and(|authority| Arc::ptr_eq(&region.conditions, authority))
        || !_same_objects(&region.operative, &region_operative)
    {
        return Err(value_error(
            "Current proofs require one exact retained owner and condition root.",
        ));
    }
    let ir_entry = owners[0];
    // `owners[0].semantic_entry` when it is a completion terminal or a completed output; only a
    // terminal IR entry or a completed query-block output can hold one.
    let (completion_terminal, completed) = match ir_entry {
        ProjectIRQueryBlockEntry::ProjectIRQueryBlockTerminal(entry) => match &entry.semantic_entry
        {
            E::ProjectEffectiveOutputCompletionTerminal(semantic) => (Some(semantic.clone()), None),
            E::ProjectCompletedEffectiveOutput(semantic) => (None, Some(semantic.clone())),
            _ => (None, None),
        },
        ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) => {
            (None, Some(entry.semantic_entry.clone()))
        }
        _ => (None, None),
    };
    if completion_terminal.is_some()
        && !matches!(ir_entry, ProjectIRQueryBlockEntry::ProjectIRQueryBlockTerminal(entry)
            if entry.reason == ProjectIRQueryBlockTerminalReason::SemanticOutputNonConcrete
                && matches!(&entry.blocker, ProjectIRQueryBlockTerminalBlocker::SemanticEntry(blocker)
                    if blocker.py_id() == entry.semantic_entry.py_id())
                && Arc::ptr_eq(&entry.ending_allocation, &entry.starting_allocation))
    {
        return Err(value_error(
            "Current semantic terminal must retain its exact zero-allocation blocker.",
        ));
    }
    let environment = match readiness {
        Readiness::ProjectConcreteJoinedRowSemantics(r) => &r.namespaces.binding_environment,
        Readiness::ProjectNonConcreteJoinedRowSemantics(r) => match &r.namespaces {
            NS::ProjectConcreteJoinedLetNamespaces(n) => &n.binding_environment,
            NS::ProjectNonConcreteJoinedLetNamespaces(n) => &n.binding_environment,
        },
    };
    let source = &environment.row_source;
    if !Arc::ptr_eq(&source.region, region)
        || !Arc::ptr_eq(&source.base_verification, &overlay.base.verification)
    {
        return Err(value_error(
            "Current readiness cannot borrow a region root.",
        ));
    }
    _check_current_join_properties(region)?;
    let readiness = match readiness {
        Readiness::ProjectConcreteJoinedRowSemantics(readiness) => readiness,
        Readiness::ProjectNonConcreteJoinedRowSemantics(readiness) => {
            if !completion_terminal.as_ref().is_some_and(|semantic| {
                semantic
                    .current_region
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, region))
                    && semantic.joined_qualify.is_none()
                    && semantic.reason == Reason::CurrentJoinTailNonConcrete
                    && matches!(&semantic.blocker,
                        Blocker::ProjectNonConcreteJoinedRowSemantics(blocker)
                            if Arc::ptr_eq(blocker, readiness))
            }) {
                return Err(value_error(
                    "Current readiness terminal lost its exact blocker.",
                ));
            }
            return Ok(());
        }
    };
    _check_current_readiness(readiness, region)?;
    let Some(tail) = tail.filter(|tail| tail.results.len() == 1) else {
        return Err(value_error(
            "Current owner must retain its exact local tail.",
        ));
    };
    let aggregation_set = &tail.window_set.aggregation_set;
    let stage_inputs: Vec<usize> = tail
        .window_set
        .results
        .iter()
        .map(|stage| match stage {
            WS::ProjectConcreteJoinedWindowStage(s) => s.input_aggregation.py_id(),
            WS::ProjectNonConcreteJoinedWindowStage(s) => s.input_aggregation.py_id(),
        })
        .collect();
    let tail_stages: Vec<usize> = tail
        .results
        .iter()
        .map(|result| match result {
            Q::ProjectConcreteJoinedQualify(q) => q.window_stage.py_id(),
            Q::ProjectNonConcreteJoinedQualify(q) => q.window_stage.py_id(),
        })
        .collect();
    if stage_inputs
        != aggregation_set
            .results
            .iter()
            .map(PyId::py_id)
            .collect::<Vec<_>>()
        || tail_stages
            != tail
                .window_set
                .results
                .iter()
                .map(PyId::py_id)
                .collect::<Vec<_>>()
    {
        return Err(value_error(
            "Current tail must retain complete aggregate/window stage order.",
        ));
    }
    let filters = &aggregation_set.filter_set;
    if !Arc::ptr_eq(&filters.completion, &overlay.base)
        || !filters
            .current_semantics
            .as_ref()
            .is_some_and(|semantics| Arc::ptr_eq(semantics, readiness))
        || aggregation_set.results.len() != filters.results.len()
    {
        return Err(value_error(
            "Current aggregate inventory lost its filter roots.",
        ));
    }
    let (qualifier, base_entry) = match (&completion_terminal, &completed) {
        (Some(semantic), _) => {
            if !semantic
                .current_region
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, region))
            {
                return Err(value_error("Current terminal lost its exact region."));
            }
            match &semantic.joined_qualify {
                Some(Q::ProjectNonConcreteJoinedQualify(qualifier)) => {
                    if semantic.reason != Reason::JoinedQualifyNonConcrete
                        || !matches!(&semantic.blocker,
                            Blocker::ProjectNonConcreteJoinedQualify(blocker)
                                if Arc::ptr_eq(blocker, qualifier))
                    {
                        return Err(value_error(
                            "Current terminal must retain its exact QUALIFY blocker.",
                        ));
                    }
                    (qualifier.py_id(), &semantic.base_entry)
                }
                Some(Q::ProjectConcreteJoinedQualify(qualifier))
                    if matches!(
                        semantic.reason,
                        Reason::DistinctNonConcrete
                            | Reason::ProjectionNonConcrete
                            | Reason::OrderNonConcrete
                            | Reason::LimitNonConcrete
                    ) =>
                {
                    (qualifier.py_id(), &semantic.base_entry)
                }
                _ => {
                    return Err(value_error(
                        "Current finalization terminal requires its concrete tail.",
                    ));
                }
            }
        }
        (None, Some(semantic)) => (semantic.root.py_id(), &semantic.base_entry),
        (None, None) => {
            return Err(value_error(
                "Current tail requires a completed or terminal owner.",
            ));
        }
    };
    if qualifier != tail.results[0].py_id() {
        return Err(value_error(
            "Current owner lost its exact retained tail result.",
        ));
    }
    for (result, input_filter) in aggregation_set.results.iter().zip(&filters.results) {
        let (filter_set, result_filter) = match result {
            A::ProjectConcreteJoinedAggregation(r) => (&r.filter_set, r.input_filter.py_id()),
            A::ProjectNonConcreteJoinedAggregation(r) => (&r.filter_set, r.input_filter.py_id()),
        };
        let entry = match input_filter {
            F::ProjectConcreteJoinedRowFilter(f) => &f.entry,
            F::ProjectNonConcreteJoinedRowFilter(f) => &f.entry,
        };
        if !Arc::ptr_eq(filter_set, filters)
            || result_filter != input_filter.py_id()
            || entry.py_id() != base_entry.py_id()
        {
            return Err(value_error(
                "Current aggregate results must retain complete filter order.",
            ));
        }
        _check_current_aggregate_result(result, readiness, reads, ast)?;
    }
    Ok(())
}

/// One verification pass: it appends its issues; a raised `AttributeError`, `IndexError`,
/// `KeyError`, `TypeError` or `ValueError` is its `Err` (the pass's issue kind is recorded).
pub type _VerificationPass = fn(
    &Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockSnapshot>,
    &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    &Ast,
) -> Result<(), PyError>;

/// py: `_project/project_query_block_ir_verification.py:4042`
pub fn verify_project_query_block_ir(
    root: &std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockSnapshot>,
    ast: &Ast,
) -> Result<
    std::sync::Arc<
        crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationResult,
    >,
    PyError,
> {
    use ProjectIRQueryBlockVerificationIssueKind as K;
    let passes: [(_VerificationPass, K); 18] = [
        (_verify_allocation, K::Allocation),
        (_verify_ledger, K::Ledger),
        (_verify_expression_block_uses, K::ExpressionBlockUse),
        (_verify_capture_uses, K::CaptureUse),
        (_verify_active_roots, K::ActiveRoot),
        (_verify_historical_reuse, K::HistoricalReuse),
        (_verify_join_reuse, K::JoinReuse),
        (_verify_composed_joins, K::JoinReuse),
        (_verify_set_operations, K::SemanticEvidence),
        (_verify_values, K::SemanticEvidence),
        (_verify_single_match_retention, K::SemanticEvidence),
        (_verify_operator_sequence, K::OperatorSequence),
        (_verify_semantic_evidence, K::SemanticEvidence),
        (_verify_current_proofs, K::SemanticEvidence),
        (_verify_structural_endpoints, K::StructuralEndpoint),
        (_verify_row_shapes, K::RowShape),
        (_verify_properties, K::Properties),
        (_verify_grain_origins, K::GrainOrigin),
    ];
    let mut issues = Vec::new();
    if _verify_root_continuity(root, &mut issues) {
        for (verification_pass, issue_kind) in passes {
            if verification_pass(root, &mut issues, ast).is_err() {
                _record(&mut issues, issue_kind, None);
            }
        }
        if _combined_topology(root).is_none() {
            _record(&mut issues, K::CombinedActualUseCycle, None);
        }
    }
    let result = ProjectIRQueryBlockVerificationResult {
        root: root.clone(),
        status: if issues.is_empty() {
            ProjectIRQueryBlockVerificationStatus::Verified
        } else {
            ProjectIRQueryBlockVerificationStatus::Invalid
        },
        issues,
    };
    result.__post_init__()?;
    Ok(Arc::new(result))
}

/// py: `_project/project_query_block_ir_verification.py:4132`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockAnalysisKind {
    /// `COMBINED_REVERSE_USE_INDEX`
    CombinedReverseUseIndex,
    /// `COMBINED_TOPOLOGICAL_ORDER`
    CombinedTopologicalOrder,
    /// `COMBINED_REACHABILITY`
    CombinedReachability,
}
impl ProjectIRQueryBlockAnalysisKind {
    pub const ALL: &'static [Self] = &[
        Self::CombinedReverseUseIndex,
        Self::CombinedTopologicalOrder,
        Self::CombinedReachability,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::CombinedReverseUseIndex => "combined_reverse_use_index",
            Self::CombinedTopologicalOrder => "combined_topological_order",
            Self::CombinedReachability => "combined_reachability",
        }
    }
}
impl PartialOrd for ProjectIRQueryBlockAnalysisKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRQueryBlockAnalysisKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_query_block_ir_verification.py:4139`
#[derive(Debug)]
pub struct ProjectIRQueryBlockReverseUseEntry {
    pub output:
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence>,
    pub uses:
        Vec<crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockCombinedUse>,
}
impl PartialEq for ProjectIRQueryBlockReverseUseEntry {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockReverseUseEntry {}
impl std::hash::Hash for ProjectIRQueryBlockReverseUseEntry {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockReverseUseEntry {
    /// py: line 4143
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self
            .uses
            .iter()
            .any(|item| !Arc::ptr_eq(item.output(), &self.output))
        {
            return Err(value_error(
                "Combined reverse uses must retain exact direct uses.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_query_block_ir_verification.py:4163`
pub fn _derive_reverse_uses(
    root: &std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockSnapshot>,
) -> Result<
    Vec<
        std::sync::Arc<
            crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockReverseUseEntry,
        >,
    >,
    PyError,
>{
    let (_, outputs, uses) = _combined_parts(root);
    outputs
        .into_iter()
        .map(|output| {
            let entry = ProjectIRQueryBlockReverseUseEntry {
                uses: uses
                    .iter()
                    .filter(|item| Arc::ptr_eq(item.output(), &output))
                    .cloned()
                    .collect(),
                output,
            };
            entry.__post_init__()?;
            Ok(Arc::new(entry))
        })
        .collect()
}

/// py: `_project/project_query_block_ir_verification.py:4176`
pub fn _same_reverse_uses(
    actual: &[std::sync::Arc<
        crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockReverseUseEntry,
    >],
    expected: &[std::sync::Arc<
        crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockReverseUseEntry,
    >],
) -> bool {
    actual.len() == expected.len()
        && actual.iter().zip(expected).all(|(item, retained)| {
            Arc::ptr_eq(&item.output, &retained.output)
                && crate::py::same_objects(&item.uses, &retained.uses)
        })
}

/// py: `_project/project_query_block_ir_verification.py:4190`
pub fn _same_reachability(
    actual: &[std::sync::Arc<
        pietto_project_core::_project::project_ir_verification::ProjectIRReachabilityEntry,
    >],
    expected: &[std::sync::Arc<
        pietto_project_core::_project::project_ir_verification::ProjectIRReachabilityEntry,
    >],
) -> bool {
    actual.len() == expected.len()
        && actual.iter().zip(expected).all(|(item, retained)| {
            Arc::ptr_eq(&item.source, &retained.source)
                && crate::py::same_objects(&item.reachable, &retained.reachable)
        })
}

/// py: `_project/project_query_block_ir_verification.py:4205`
pub struct ProjectIRQueryBlockAnalysisBundle {
    pub verification: std::sync::Arc<crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationResult>,
    pub combined_reverse_uses: Vec<std::sync::Arc<crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockReverseUseEntry>>,
    pub combined_topological_order: Vec<std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRPlanNodeOccurrence>>,
    pub combined_reachability: Vec<std::sync::Arc<pietto_project_core::_project::project_ir_verification::ProjectIRReachabilityEntry>>,
}
impl PartialEq for ProjectIRQueryBlockAnalysisBundle {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockAnalysisBundle {}
impl std::hash::Hash for ProjectIRQueryBlockAnalysisBundle {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectIRQueryBlockAnalysisBundle {
    /// py: line 4211
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if !self.verification.verified() || !self.verification.issues.is_empty() {
            return Err(value_error(
                "Query-block analyses require one VERIFIED result.",
            ));
        }
        let Some((_, _, _, _, expected_order, expected_reachability)) =
            _combined_topology(&self.verification.root)
        else {
            return Err(value_error(
                "Verified combined topology must remain acyclic.",
            ));
        };
        if !_same_reverse_uses(
            &self.combined_reverse_uses,
            &_derive_reverse_uses(&self.verification.root)?,
        ) || !crate::py::same_objects(&self.combined_topological_order, &expected_order)
            || !_same_reachability(&self.combined_reachability, &expected_reachability)
        {
            return Err(value_error(
                "Query-block analyses must retain fresh graph products.",
            ));
        }
        Ok(())
    }
    /// py: line 4237
    pub fn root(
        &self,
    ) -> std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockSnapshot> {
        self.verification.root.clone()
    }
}

/// py: `_project/project_query_block_ir_verification.py:4241`
pub fn build_project_query_block_ir_analysis_bundle(
    verification: &std::sync::Arc<
        crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationResult,
    >,
) -> Result<
    std::sync::Arc<
        crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle,
    >,
    PyError,
> {
    if !verification.verified() {
        return Err(value_error(
            "Only VERIFIED query-block IR may produce analyses.",
        ));
    }
    let Some((_, _, _, _, order, reachability)) = _combined_topology(&verification.root) else {
        return Err(value_error(
            "Verified query-block topology must remain acyclic.",
        ));
    };
    let bundle = ProjectIRQueryBlockAnalysisBundle {
        verification: verification.clone(),
        combined_reverse_uses: _derive_reverse_uses(&verification.root)?,
        combined_topological_order: order,
        combined_reachability: reachability,
    };
    bundle.__post_init__()?;
    Ok(Arc::new(bundle))
}

/// py: `_project/project_query_block_ir_verification.py:4262`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockOverlayRequirement {
    /// `PRESERVED`
    Preserved,
    /// `REBUILD_REQUIRED`
    RebuildRequired,
}
impl ProjectIRQueryBlockOverlayRequirement {
    pub const ALL: &'static [Self] = &[Self::Preserved, Self::RebuildRequired];
    pub fn value(self) -> &'static str {
        match self {
            Self::Preserved => "preserved",
            Self::RebuildRequired => "rebuild_required",
        }
    }
}
impl PartialOrd for ProjectIRQueryBlockOverlayRequirement {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectIRQueryBlockOverlayRequirement {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `_project/project_query_block_ir_verification.py:4267`
pub static _OVERLAY_DOMAINS:
    &[pietto_project_core::_project::project_ir_verification::ProjectIRChangeDomain] = {
    use pietto_project_core::_project::project_ir_verification::ProjectIRChangeDomain as D;
    &[
        D::Topology,
        D::OperatorSemantics,
        D::OutputSemantics,
        D::Properties,
        D::Effects,
        D::EvaluationContext,
        D::Provenance,
    ]
};

/// The invalidated and preserved analyses and the overlay requirement these changes imply.
fn _expected_invalidation(
    changed_domains: &[pietto_project_core::_project::project_ir_verification::ProjectIRChangeDomain],
    completed_semantic_root_changed: bool,
) -> (
    Vec<ProjectIRQueryBlockAnalysisKind>,
    Vec<ProjectIRQueryBlockAnalysisKind>,
    ProjectIRQueryBlockOverlayRequirement,
) {
    use pietto_project_core::_project::project_ir_verification::ProjectIRChangeDomain as D;
    let invalidated = if completed_semantic_root_changed || changed_domains.contains(&D::Topology) {
        ProjectIRQueryBlockAnalysisKind::ALL.to_vec()
    } else {
        Vec::new()
    };
    let preserved = ProjectIRQueryBlockAnalysisKind::ALL
        .iter()
        .copied()
        .filter(|item| !invalidated.contains(item))
        .collect();
    let overlay = if completed_semantic_root_changed
        || changed_domains
            .iter()
            .any(|item| _OVERLAY_DOMAINS.contains(item))
    {
        ProjectIRQueryBlockOverlayRequirement::RebuildRequired
    } else {
        ProjectIRQueryBlockOverlayRequirement::Preserved
    };
    (invalidated, preserved, overlay)
}

/// py: `_project/project_query_block_ir_verification.py:4281`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectIRQueryBlockAnalysisInvalidation {
    pub changed_domains:
        Vec<pietto_project_core::_project::project_ir_verification::ProjectIRChangeDomain>,
    pub completed_semantic_root_changed: bool,
    pub invalidated:
        Vec<crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisKind>,
    pub preserved:
        Vec<crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisKind>,
    pub overlay:
        crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockOverlayRequirement,
    pub verification:
        pietto_project_core::_project::project_ir_verification::ProjectIRVerificationRequirement,
}
impl ProjectIRQueryBlockAnalysisInvalidation {
    /// py: line 4292
    pub fn __post_init__(&self) -> Result<(), PyError> {
        let domains = &self.changed_domains;
        let unique: std::collections::HashSet<_> = domains.iter().collect();
        if unique.len() != domains.len()
            || domains
                .windows(2)
                .any(|pair| pair[0].index() > pair[1].index())
            || (domains.is_empty() && !self.completed_semantic_root_changed)
        {
            return Err(value_error(
                "Query-block invalidation requires explicit changed roots.",
            ));
        }
        let (invalidated, preserved, overlay) =
            _expected_invalidation(domains, self.completed_semantic_root_changed);
        if self.invalidated != invalidated || self.preserved != preserved || self.overlay != overlay
        {
            return Err(value_error(
                "Query-block invalidation disagrees with dependencies.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_query_block_ir_verification.py:4333`
///
/// Conservatively invalidate the overlay and detachable graph analyses.
pub fn assess_project_query_block_ir_invalidation(
    changed_domains: &[pietto_project_core::_project::project_ir_verification::ProjectIRChangeDomain],
    completed_semantic_root_changed: bool,
) -> Result<
    std::sync::Arc<
        crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisInvalidation,
    >,
    PyError,
>{
    let (invalidated, preserved, overlay) =
        _expected_invalidation(changed_domains, completed_semantic_root_changed);
    let value = ProjectIRQueryBlockAnalysisInvalidation {
        changed_domains: changed_domains.to_vec(),
        completed_semantic_root_changed,
        invalidated,
        preserved,
        overlay,
        verification:
            pietto_project_core::_project::project_ir_verification::ProjectIRVerificationRequirement::RerunRequired,
    };
    value.__post_init__()?;
    Ok(Arc::new(value))
}

/// One factor's image across a prefix's inputs: `None` is Python's `_NO_IMAGE` (two inputs image
/// the same historical factor differently).
type FactorImages = std::collections::HashMap<usize, Option<ProjectGrainFactorIdentity>>;
/// One input's factor images (`id(old) -> new`).
type ScopedImages = std::collections::HashMap<usize, ProjectGrainFactorIdentity>;

/// The nested `factor_matches` of `_verify_composed_joins` (py 4488).
struct ComposedFactors<'a> {
    factor_images: &'a FactorImages,
    input_images: &'a std::collections::HashMap<usize, ScopedImages>,
    ref_images: &'a std::collections::HashMap<usize, IrRef>,
    /// The ids of the base plan's references.
    historical_refs: &'a HashSet<usize>,
    /// The JOIN factors that match, by id: a factor is the source of one in each later JOIN.
    matched: std::cell::RefCell<HashSet<(usize, usize)>>,
}

impl ComposedFactors<'_> {
    /// `ref_images.get(id(ref), ref if ref is historical else None)`.
    fn ref_image(&self, original: &IrRef) -> Option<IrRef> {
        let id = original.py_id();
        self.ref_images
            .get(&id)
            .cloned()
            .or_else(|| self.historical_refs.contains(&id).then(|| original.clone()))
    }

    fn matches(
        &self,
        old: &ProjectGrainFactorIdentity,
        new: &ProjectGrainFactorIdentity,
        scope: Option<&ScopedImages>,
    ) -> bool {
        let id = old.py_id();
        let known = match scope.and_then(|scope| scope.get(&id)) {
            Some(known) => Some(Some(known.clone())),
            None => self.factor_images.get(&id).cloned(),
        };
        if let Some(known) = known {
            return known.is_some_and(|known| known.py_id() == new.py_id());
        }
        let pair = (id, new.py_id());
        let ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(old) = old else {
            return pair.0 == pair.1;
        };
        let ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(new) = new else {
            return false;
        };
        if self.matched.borrow().contains(&pair) {
            return true;
        }
        #[cfg(feature = "forge-counters")]
        pietto_semantic::forge_counters::hit("ComposedFactors.matches");
        let inner = self.input_images.get(&old.introduction_use.py_id());
        let introduction = self.ref_image(&IrRef::ProjectIRUseRef(old.introduction_use.clone()));
        let nulling: Vec<Option<IrRef>> = old
            .nulling_joins
            .iter()
            .map(|r| self.ref_image(&IrRef::ProjectIRPlanNodeRef(r.clone())))
            .collect();
        let matches = introduction.is_some_and(|i| i.py_id() == new.introduction_use.py_id())
            && new.nulling_joins.len() == nulling.len()
            && new
                .nulling_joins
                .iter()
                .zip(&nulling)
                .all(|(a, b)| b.as_ref().is_some_and(|b| b.py_id() == a.py_id()))
            && self.matches(&base_identity(&old.base), &base_identity(&new.base), inner)
            && match (&old.source_factor, &new.source_factor) {
                (None, None) => true,
                (Some(o), Some(n)) => self.matches(
                    &ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(o.clone()),
                    &ProjectGrainFactorIdentity::ProjectJoinGrainFactorIdentity(n.clone()),
                    inner,
                ),
                _ => false,
            };
        if matches {
            self.matched.borrow_mut().insert(pair);
        }
        matches
    }

    /// py: `factor_tuple_matches`.
    fn tuple_matches(
        &self,
        old: &[ProjectGrainFactorIdentity],
        new: &[ProjectGrainFactorIdentity],
    ) -> bool {
        old.len() == new.len() && old.iter().zip(new).all(|(a, b)| self.matches(a, b, None))
    }
}

/// py: `_project/project_query_block_ir_verification.py:4366`. Independently check semantic
/// membership and every composed binary image.
pub fn _verify_composed_joins(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    _ast: &Ast,
) -> Result<(), PyError> {
    use ProjectIRQueryBlockVerificationIssueKind as K;
    use pietto_project_core::_project::project_current_join_inputs::materialized_input;
    use pietto_project_core::_project::project_ir::{
        _declaration_identity, ProjectIRStructuralUseOccurrence as S,
    };
    use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as Operative;
    use std::collections::HashMap;
    let prefixes: Vec<&Arc<ProjectIRComposedJoinPrefix>> = root
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => {
                e.join_prefix.as_ref()
            }
            _ => None,
        })
        .collect();
    let ref_images: HashMap<usize, IrRef> = prefixes
        .iter()
        .flat_map(|prefix| prefix.ref_images.iter())
        .map(|(source, target)| (source.py_id(), target.clone()))
        .collect();
    let use_images: HashMap<usize, Arc<ProjectIRJoinInputUseOccurrence>> = prefixes
        .iter()
        .flat_map(|prefix| prefix.joins.iter())
        .flat_map(|join| join.inputs.iter())
        .map(|item| (item.source.py_id(), item.r#use.clone()))
        .collect();
    // Every joined tail reads a composed JOIN prefix: no authored JOIN joins by itself, so no
    // historical JOIN is retained.
    if root.entries.iter().any(|entry| {
        matches!(entry, ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e)
            if e.join_prefix.is_none()
                && matches!(e.semantic_entry.root, ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(_)))
    }) {
        _record(issues, K::JoinReuse, None);
    }
    let base = &root.base_plan.structural_stage;
    let historical_refs: HashSet<usize> = base
        .nodes
        .iter()
        .map(|node| node.r#ref.py_id())
        .chain(base.uses.iter().map(|item| match item {
            S::ProjectIRUseOccurrence(u) => u.r#ref.py_id(),
            S::ProjectIROperatorFlowUseOccurrence(u) => u.r#ref.py_id(),
        }))
        .collect();
    let operative = match &root.completed.effective_outputs.operative_conditions {
        None => {
            if !prefixes.is_empty() {
                _record(issues, K::JoinReuse, None);
            }
            return Ok(());
        }
        Some(Operative::ProjectJoinConditionSet(set)) => &set.entries,
        Some(Operative::ProjectJoinConditionCompletion(set)) => &set.entries,
    };
    for entry in &root.entries {
        let ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
            continue;
        };
        let semantic = &entry.semantic_entry;
        let regions: Vec<_> = root
            .completed
            .effective_outputs
            .current_regions
            .iter()
            .filter(|region| Arc::ptr_eq(&region.ledger.owner, &semantic.owner))
            .collect();
        let Some(prefix) = &entry.join_prefix else {
            if !regions.is_empty() {
                _record(issues, K::JoinReuse, None);
            }
            continue;
        };
        if !Arc::ptr_eq(&prefix.semantic_entry, semantic)
            || !Arc::ptr_eq(&prefix.starting_allocation, &entry.starting_allocation)
        {
            _record(issues, K::JoinReuse, None);
            continue;
        }
        let mut valid = regions.len() == 1
            && Arc::ptr_eq(&prefix.region, regions[0])
            && prefix.joins.len() == prefix.region.joins.len()
            && prefix.region.joins.len() == entry.join_properties.len()
            && match &semantic.root {
                ProjectFinalOutputRoot::ProjectConcreteJoinedQualify(joined) => {
                    prefix
                        .joins
                        .iter()
                        .any(|join| Arc::ptr_eq(join, &prefix.final_join))
                        && Arc::ptr_eq(
                            &prefix.final_join.source.output,
                            &joined
                                .window_stage
                                .input_aggregation
                                .input_filter
                                .joined_semantics
                                .final_output(),
                        )
                        && matches!(&entry.source_properties.output,
                            ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(o)
                                if Arc::ptr_eq(o, &prefix.final_join.output))
                }
                ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_) => false,
            };
        let mut expected_pairs: Vec<(IrRef, IrRef)> = Vec::new();
        // Each input's images, and the one image across the inputs: two inputs may share one
        // historical factor that their producers no longer share, so a factor a JOIN introduces
        // at an input is imaged through that input.
        let mut factor_images: FactorImages = HashMap::new();
        let mut input_images: HashMap<usize, ScopedImages> = HashMap::new();
        for joined in &prefix.joins {
            for image in &joined.inputs {
                let Some(producer) = &image.producer else {
                    continue;
                };
                let Some(producer_entry) =
                    _entry_for_owner(root, producer).and_then(|entry| entry.concrete())
                else {
                    valid = false;
                    continue;
                };
                let old_factors = &image.source_properties.grain.factors;
                let active = producer_entry.active_properties();
                let new_factors = &active.relational.grain.factors;
                valid = valid && old_factors.len() == new_factors.len();
                let scoped = input_images.entry(image.source.r#ref.py_id()).or_default();
                for (old, new) in zip_strict(old_factors, new_factors)? {
                    let (old, new) = (&old.identity, &new.identity);
                    // A finished relation keeps its name; every other base factor was rebuilt.
                    if [old, new].into_iter().any(|factor| {
                        matches!(
                            factor,
                            ProjectGrainFactorIdentity::ProjectRelationGrainFactorIdentity(_)
                        )
                    }) {
                        valid = valid && old == new;
                    }
                    let id = old.py_id();
                    if scoped
                        .get(&id)
                        .is_some_and(|prior| prior.py_id() != new.py_id())
                    {
                        valid = false;
                    }
                    scoped.insert(id, new.clone());
                    let image = match factor_images.get(&id) {
                        None => Some(new.clone()),
                        Some(Some(prior)) if prior.py_id() == new.py_id() => Some(new.clone()),
                        Some(_) => None,
                    };
                    factor_images.insert(id, image);
                }
            }
        }
        let factors = ComposedFactors {
            factor_images: &factor_images,
            input_images: &input_images,
            ref_images: &ref_images,
            historical_refs: &historical_refs,
            matched: std::cell::RefCell::default(),
        };
        if prefix.joins.len() != prefix.region.joins.len()
            || prefix.joins.len() != entry.join_properties.len()
        {
            return Err(value_error("zip() argument 2 is shorter than argument 1"));
        }
        let mut previous: HashMap<usize, Arc<ProjectIRJoinRowOutput>> = HashMap::new();
        for ((joined, original), result_properties) in prefix
            .joins
            .iter()
            .zip(&prefix.region.joins)
            .zip(&entry.join_properties)
        {
            let properties = &result_properties.relational;
            let conditions: Vec<_> = operative
                .iter()
                .filter(|c| {
                    Arc::ptr_eq(&c.ledger, &prefix.region.ledger)
                        && Arc::ptr_eq(&c.r#use, &original.r#use)
                })
                .collect();
            let sources: Vec<_> = prefix
                .region
                .join_properties
                .iter()
                .filter(|p| std::ptr::eq(p.join.as_ptr(), Arc::as_ptr(original)))
                .map(|p| p.relational.clone())
                .collect();
            valid = valid
                && Arc::ptr_eq(&joined.source, original)
                && conditions.len() == 1
                && Arc::ptr_eq(&joined.condition, conditions[0])
                && sources.len() == 1
                && Arc::ptr_eq(&joined.source_properties, &sources[0]);
            valid = valid
                && joined.inputs.len() == 2
                && matches!(&properties.output,
                    ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(o) if Arc::ptr_eq(o, &joined.output))
                && Arc::ptr_eq(&joined.output.occurrence.producer, &joined.node);
            expected_pairs.push((
                IrRef::ProjectIRPlanNodeRef(original.node.r#ref.clone()),
                IrRef::ProjectIRPlanNodeRef(joined.node.r#ref.clone()),
            ));
            let original_sources = [&original.left_input, &original.right_input];
            for (ordinal, image) in joined.inputs.iter().enumerate() {
                let source = *py_index(&original_sources, ordinal as i64)?;
                valid = valid
                    && Arc::ptr_eq(
                        &image.source,
                        py_index(&original.input_uses, ordinal as i64)?,
                    )
                    && Arc::ptr_eq(&image.source_properties, source)
                    && image.r#use.slot.input_ordinal == ordinal as i64
                    && Arc::ptr_eq(&image.r#use.slot.consumer, &joined.node);
                if let Some(local) = previous.get(&source.output.py_id()) {
                    valid = valid
                        && image.producer.is_none()
                        && Arc::ptr_eq(&image.r#use.output, &local.occurrence);
                } else {
                    let expected_owners: Vec<Arc<ProjectDeclarationOccurrence>> =
                        if let Some(materialized) = materialized_input(&source.output) {
                            vec![materialized.authority.owner()]
                        } else {
                            let occurrence =
                                row_output_occurrence(&source.output).ok_or_else(|| {
                                    value_error("AttributeError: output has no 'occurrence'")
                                })?;
                            match &occurrence.anchor {
                                ProjectIROutputAnchor::ProjectIRRelationAnchor(anchor) => root
                                    .owners
                                    .iter()
                                    .filter(|owner| {
                                        *_declaration_identity(owner) == *anchor.identity
                                    })
                                    .cloned()
                                    .collect(),
                                _ => Vec::new(),
                            }
                        };
                    valid = valid
                        && expected_owners.len() == 1
                        && image
                            .producer
                            .as_ref()
                            .is_some_and(|p| Arc::ptr_eq(p, &expected_owners[0]));
                    let output = image.producer.as_ref().and_then(|producer| {
                        _active_output(_entry_for_owner(root, producer).as_ref())
                    });
                    valid = valid && output.is_some_and(|o| Arc::ptr_eq(&image.r#use.output, &o));
                }
                expected_pairs.push((
                    IrRef::ProjectIRUseRef(image.source.r#ref.clone()),
                    IrRef::ProjectIRUseRef(image.r#use.r#ref.clone()),
                ));
                expected_pairs.push((
                    IrRef::ProjectIRInputSlotRef(image.source.slot.r#ref.clone()),
                    IrRef::ProjectIRInputSlotRef(image.r#use.slot.r#ref.clone()),
                ));
            }
            expected_pairs.push((
                IrRef::ProjectIROutputValueRef(original.output.occurrence.r#ref.clone()),
                IrRef::ProjectIROutputValueRef(joined.output.occurrence.r#ref.clone()),
            ));
            let (old_fields, new_fields) = (
                &original.output.row_shape.fields,
                &joined.output.row_shape.fields,
            );
            valid = valid && new_fields.len() == old_fields.len();
            for (old, new) in zip_strict(old_fields, new_fields)? {
                let introduction = use_images.get(&old.introduction_use.py_id());
                let nulling: Vec<Option<IrRef>> = old
                    .nulling_joins
                    .iter()
                    .map(|r| factors.ref_image(&IrRef::ProjectIRPlanNodeRef(r.clone())))
                    .collect();
                valid = valid
                    && new.field_position == old.field_position
                    && Arc::ptr_eq(&new.evidence, &old.evidence)
                    && new.effective_nullability == old.effective_nullability
                    && introduction.is_some_and(|i| Arc::ptr_eq(&new.introduction_use, i))
                    && new.nulling_joins.len() == nulling.len()
                    && new
                        .nulling_joins
                        .iter()
                        .zip(&nulling)
                        .all(|(a, b)| b.as_ref().is_some_and(|b| b.py_id() == a.py_id()));
            }
            let source_properties = &joined.source_properties;
            // shortcut: `grain.witness is joined.source_properties` is not checked: core types
            // the witness as the `Object` placeholder (the builder passes the source); check it
            // once core carries the witness.
            valid = valid
                && _property_shape_valid(properties)?
                && _fd_index_valid(properties)?
                && _class_signatures(properties) == _class_signatures(source_properties)
                && _actual_key_signatures(properties)?
                    == _actual_key_signatures(source_properties)?
                && (properties.fd_index_deferred()
                    || _actual_fd_signatures(properties)?
                        == _actual_fd_signatures(source_properties)?)
                && properties.grain.state == source_properties.grain.state
                && std::ptr::addr_eq(
                    Arc::as_ptr(&properties.grain.origin_set),
                    Arc::as_ptr(&root.grain_origins),
                );
            let (old_grain, new_grain) = (&source_properties.grain, &properties.grain);
            let identities = |grain: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRProvidedIntrinsicGrain| -> Vec<ProjectGrainFactorIdentity> {
                grain.factors.iter().map(|f| f.identity.clone()).collect()
            };
            valid = valid
                && factors.tuple_matches(&identities(old_grain), &identities(new_grain))
                && factors.tuple_matches(&old_grain.active, &new_grain.active)
                && old_grain.dependencies.len() == new_grain.dependencies.len()
                && old_grain
                    .dependencies
                    .iter()
                    .zip(&new_grain.dependencies)
                    .all(|(a, b)| {
                        factors.tuple_matches(&a.determinants, &b.determinants)
                            && factors.tuple_matches(&a.dependents, &b.dependents)
                    });
            previous.insert(original.output.py_id(), joined.output.clone());
        }
        valid = valid
            && expected_pairs.len() == prefix.ref_images.len()
            && expected_pairs
                .iter()
                .zip(&prefix.ref_images)
                .all(|((a, b), (c, d))| a.py_id() == c.py_id() && b.py_id() == d.py_id());
        if !valid {
            _record(issues, K::JoinReuse, None);
        }
    }
    Ok(())
}

/// `type(actual) is ProjectIRQueryBlockRowField` row checks shared by VALUES and set
/// operations (py 4709-4721, 4895-4907): each output field is its semantic field, unjoined. A
/// `zip(strict=True)` length mismatch is CPython's `ValueError` after the shorter side.
fn zero_input_fields_valid<F>(
    fields: &[Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowField>],
    expected: &[Arc<F>],
    field: impl Fn(
        &F,
    ) -> (
        &Arc<pietto_project_core::_project::model::ProjectRowField>,
        &Arc<pietto_project_core::_project::model::ProjectModuleRowFieldIdentity>,
    ),
) -> Result<bool, PyError> {
    let mut valid = true;
    for (position, (actual, expected)) in fields.iter().zip(expected).enumerate() {
        let (row_field, identity) = field(expected);
        valid = valid
            && actual.semantic_source.py_id() == expected.py_id()
            && Arc::ptr_eq(&actual.evidence, row_field)
            && actual
                .final_identity
                .as_ref()
                .is_some_and(|i| Arc::ptr_eq(i, identity))
            && actual.field_position == position as i64
            && actual.effective_nullability == row_field.nullability
            && actual.introduction_use.is_none()
            && actual.nulling_joins.is_empty();
    }
    zip_strict(fields, expected)?;
    Ok(valid)
}

/// py: `_project/project_query_block_ir_verification.py:4681`. A VALUES producer has no use,
/// singleton classes and no key, FD or grain. shortcut: `grain.witness is semantic.origin` is
/// not checked (core types the witness as the `Object` placeholder; the builder passes the
/// origin); check it once core carries the witness.
pub fn _verify_values(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    ast: &Ast,
) -> Result<(), PyError> {
    use pietto_project_core::_project::project_grain::ProjectGrainBasisState;
    for entry in &root.entries {
        let ProjectIRQueryBlockEntry::ProjectIRCompletedValuesOutput(entry) = entry else {
            continue;
        };
        let semantic = &entry.semantic_entry;
        let result = &entry.active_properties.relational;
        let fields = &entry.active_output.row_shape.fields;
        let valid = matches!(&entry.operator.evidence,
                ProjectIRQueryBlockOperatorEvidence::ProjectCompletedValuesOutput(e) if Arc::ptr_eq(e, semantic))
            && entry.operator.kind
                == ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind(
                    ProjectIRQueryBlockOperatorExtensionKind::Values,
                )
            && fields.len() == semantic.fields.len()
            && _property_shape_valid(result)?
            && _fd_index_valid(result)?
            && result.keys.is_empty()
            && result.fds.is_empty()
            && _class_signatures(result)
                == (0..result.fields.len() as i64)
                    .map(|i| vec![i])
                    .collect::<Vec<_>>()
            && result.grain.state == ProjectGrainBasisState::Unknown
            && result.grain.factors.is_empty()
            && result.grain.dependencies.is_empty()
            && std::ptr::addr_eq(
                Arc::as_ptr(&result.grain.origin_set),
                Arc::as_ptr(&root.grain_origins),
            )
            && _zero_input_root_valid(semantic, entry, ast)
            && _unnest_root_valid(root, semantic)?;
        let valid = zero_input_fields_valid(fields, &semantic.fields, |f| (&f.field, &f.identity))?
            && valid;
        if !valid {
            _record(
                issues,
                ProjectIRQueryBlockVerificationIssueKind::SemanticEvidence,
                Some(&entry.active_output.occurrence),
            );
        }
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:4730`. An Unnest occurrence's rows are
/// its one typed input fact's element fields, in child order (D-S05-7); no other relation has
/// an Unnest root.
pub fn _unnest_root_valid(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    semantic: &Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutput,
    >,
) -> Result<bool, PyError> {
    use pietto_project_core::py::{
        DefinitionOrValuesRelationDefEtcab6652 as O,
        ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as Root,
    };
    let owner = &semantic.base_entry.owner;
    let unnest = matches!(owner.definition, O::UnnestRelationDef(_));
    let Root::ProjectUnnestRelation(relation) = &semantic.root else {
        return Ok(!unnest);
    };
    if !unnest {
        return Ok(false);
    }
    let facts = root
        .completed
        .completion
        .plan
        .semantic_facts
        .find_owner(owner);
    let fact = &relation.fact;
    let elements = fact
        .nested_type
        .as_ref()
        .map_or(&[][..], |nested| &nested.element_fields[..]);
    if !(matches!(owner.definition, O::UnnestRelationDef(d) if d == relation.definition)
        && owner.unnest == Some(fact.query_let)
        && facts.len() == 1
        && facts[0]
            .unnest_occurrence
            .as_ref()
            .is_some_and(|f| Arc::ptr_eq(f, fact))
        && fact.diagnostic.is_none()
        && relation.diagnostics.is_empty()
        && elements.len() == semantic.fields.len()
        && !semantic.fields.is_empty())
    {
        return Ok(false);
    }
    for ((field, element), identity) in semantic
        .fields
        .iter()
        .zip(elements)
        .zip(&fact.element_fields)
    {
        if !Arc::ptr_eq(&field.field, &element.field) || *field.identity != **identity {
            return Ok(false);
        }
    }
    zip_strict(&semantic.fields, &fact.element_fields)?;
    Ok(true)
}

/// py: `_project/project_query_block_ir_verification.py:4760`. The one admitted table
/// function, re-derived here without the semantic owner.
pub const GENERATE_SERIES: &str =
    "pg_catalog.generate_series(pg_catalog.int8,pg_catalog.int8,pg_catalog.int8)";

/// py: `_project/project_query_block_ir_verification.py:4763`
pub const GENERATE_SERIES_ROWS: i64 = 1048576;

/// py: `_project/project_query_block_ir_verification.py:4766`. A fixed int64 literal written
/// directly, or with one sign on it.
pub fn _authored_int(ast: &Ast, expression: pietto_ast::ast_nodes::Expr) -> Option<i64> {
    use pietto_ast::ast_nodes::{Expr, LiteralValue};
    let mut sign: i128 = 1;
    let mut expression = expression;
    if let Expr::UnaryExpr(id) = expression {
        let unary = ast.get(id);
        if unary.operator == "-" || unary.operator == "+" {
            sign = if unary.operator == "-" { -1 } else { 1 };
            expression = unary.operand;
        }
    }
    let Expr::LiteralExpr(id) = expression else {
        return None;
    };
    let LiteralValue::Int(value) = &ast.get(id).value else {
        return None;
    };
    // Beyond i128 is far outside int64 either way.
    let value: i128 = value.decimal_unlimited().parse().ok()?;
    i64::try_from(value * sign).ok()
}

/// py: `_project/project_query_block_ir_verification.py:4781`. Identity, three values and rows
/// of one admitted call, from its AST alone: `None` unless the call is exactly the admitted
/// `generate_series` with three fixed int64 values, a nonzero step and at most the D70.07 row
/// bound (a non-table-function `authored` is the caller's `None`).
pub fn table_function_facts(
    ast: &Ast,
    authored: pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
) -> Option<(&'static str, (i64, i64, i64), i64)> {
    use pietto_ast::ast_nodes::NameOrDotted;
    let authored = ast.get(authored);
    let source = ast.get(authored.source);
    let call = ast.get(source.call);
    let values: Vec<Option<i64>> = call
        .arguments
        .iter()
        .map(|argument| _authored_int(ast, *argument))
        .collect();
    let NameOrDotted::NameExpr(callee) = call.callee else {
        return None;
    };
    if ast.get(callee).name != "generate_series"
        || authored.name != source.binding_name
        || values.len() != 3
    {
        return None;
    }
    let [Some(start), Some(stop), Some(step)] = values[..] else {
        return None;
    };
    if step == 0 {
        return None;
    }
    let rows =
        pietto_project_core::_project::project_table_function::series_row_count(start, stop, step)
            .ok()?;
    if rows > i128::from(GENERATE_SERIES_ROWS) {
        return None;
    }
    Some((GENERATE_SERIES, (start, stop, step), rows as i64))
}

/// py: `_project/project_query_block_ir_verification.py:4812`. A table-function root is
/// re-derived from its call; effects stay local. Its occurrence evidence is exactly the admitted
/// function's: deterministic and side-effect free, with error behavior and evaluation count
/// unknown. The output-level effect evidence stays unknown on every axis.
pub fn _zero_input_root_valid(
    semantic: &Arc<
        pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutput,
    >,
    entry: &Arc<crate::_project::project_query_block_ir::ProjectIRCompletedValuesOutput>,
    ast: &Ast,
) -> bool {
    use crate::_project::project_query_block_ir::ProjectIRQueryBlockOutputEffect as Effect;
    use pietto_project_core::_project::project_ir_properties::{
        ProjectIRDeterminismEvidence as Det, ProjectIRErrorBehaviorEvidence as Err,
        ProjectIREvaluationCountEvidence as Count, ProjectIRSideEffectEvidence as Side,
    };
    use pietto_project_core::py::{
        DefinitionOrValuesRelationDefEtcab6652 as O,
        ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as Root,
    };
    let definition = semantic.base_entry.owner.definition.clone();
    let Root::ProjectTableFunctionRelation(relation) = &semantic.root else {
        return !matches!(definition, O::TableFunctionRelationDef(_));
    };
    let O::TableFunctionRelationDef(authored) = definition else {
        // `table_function_facts` of another definition is `None`.
        return false;
    };
    let Some(facts) = table_function_facts(ast, authored) else {
        return false;
    };
    let Some(signature) = &relation.signature else {
        return false;
    };
    let unknown = match &entry.active_properties.effect {
        Effect::ProjectIRQueryBlockEffectEvidence(e) => {
            e.determinism == Det::Unknown
                && e.error_behavior == Err::Unknown
                && e.side_effects == Side::Unknown
                && e.evaluation_count == Count::Unknown
        }
        Effect::ProjectIREffectEvidence(e) => {
            e.determinism == Det::Unknown
                && e.error_behavior == Err::Unknown
                && e.side_effects == Side::Unknown
                && e.evaluation_count == Count::Unknown
        }
    };
    relation.diagnostics.is_empty()
        && signature.identity == facts.0
        && relation.arguments == [facts.1.0, facts.1.1, facts.1.2]
        && relation.row_count == facts.2
        && signature.determinism == Det::Deterministic.value()
        && signature.side_effects == Side::SideEffectFree.value()
        && signature.error_behavior == Err::Unknown.value()
        && signature.evaluation_count == Count::Unknown.value()
        && relation.columns.len() == 1
        && relation.columns[0].name == ast.get(authored).name
        && relation.columns[0].logical_type == "Int"
        && !relation.columns[0].nullable
        && unknown
}

/// py: `_project/project_query_block_ir_verification.py:4847`. Check N-ary authored uses and
/// subset/alternative images, without building IR. shortcut: the grain `witness` (the operation,
/// or it with the left input's properties) is not checked: core types it as the `Object`
/// placeholder; check it once core carries the witness.
pub fn _verify_set_operations(
    root: &Arc<ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<Arc<ProjectIRQueryBlockVerificationIssue>>,
    ast: &Ast,
) -> Result<(), PyError> {
    use pietto_project_core::_project::project_grain::ProjectGrainBasisState as State;
    use std::collections::BTreeSet;
    for entry in &root.entries {
        let ProjectIRQueryBlockEntry::ProjectIRCompletedSetOperationOutput(entry) = entry else {
            continue;
        };
        let semantic = &entry.semantic_entry;
        let operation = &semantic.root;
        let origin = &semantic.row_domain.set_origin;
        let result = &entry.active_properties.relational;
        let fields = &entry.active_output.row_shape.fields;
        let mut valid = matches!(&entry.operator.evidence,
                ProjectIRQueryBlockOperatorEvidence::ProjectCompletedSetOutput(e) if Arc::ptr_eq(e, semantic))
            && entry.operator.kind
                == ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind(
                    ProjectIRQueryBlockOperatorExtensionKind::SetOperation,
                )
            && entry.operands.len() == operation.uses.len()
            && fields.len() == semantic.fields.len()
            && _property_shape_valid(result)?
            && _fd_index_valid(result)?
            && std::ptr::addr_eq(
                Arc::as_ptr(&result.grain.origin_set),
                Arc::as_ptr(&root.grain_origins),
            );
        let mut inputs: Vec<Props> = Vec::new();
        for (ordinal, (image, source)) in entry.operands.iter().zip(&operation.uses).enumerate() {
            let producer = _entry_for_owner(root, &source.authority.owner);
            valid = valid
                && Arc::ptr_eq(&image.source, source)
                && producer.as_ref().is_some_and(|p| {
                    p.py_id() == image.producer.entry_id()
                        && p.semantic_entry_id() == source.authority.entry.py_id()
                })
                && _active_output(producer.as_ref())
                    .is_some_and(|o| Arc::ptr_eq(&image.r#use.output, &o))
                && Arc::ptr_eq(&image.r#use.slot.consumer, &entry.operator.node)
                && image.r#use.slot.input_ordinal == ordinal as i64;
            inputs.push(image.producer.active_properties().relational.clone());
        }
        zip_strict(&entry.operands, &operation.uses)?;
        valid = zero_input_fields_valid(fields, &semantic.fields, |f| (&f.field, &f.identity))?
            && valid;
        let multiplicity = operation.multiplicity.value();
        let kind = multiplicity.split('_').next().unwrap_or(multiplicity);
        let subsets: &[Props] = match kind {
            "union" => &[],
            "intersect" => &inputs,
            _ => &inputs[..inputs.len().min(1)],
        };
        let mut groups: Vec<BTreeSet<i64>> = (0..result.fields.len() as i64)
            .map(|i| BTreeSet::from([i]))
            .collect();
        for incoming in subsets {
            for value_class in &incoming.value_classes {
                let members: BTreeSet<i64> = value_class
                    .members
                    .iter()
                    .map(|field| field.field_position)
                    .collect();
                let (overlap, rest): (Vec<_>, Vec<_>) = groups
                    .into_iter()
                    .partition(|group| !group.is_disjoint(&members));
                if overlap.is_empty() {
                    valid = false;
                    groups = rest;
                    continue;
                }
                groups = rest;
                groups.push(overlap.into_iter().flatten().collect());
            }
        }
        groups.sort_by_key(|group| group.first().copied());
        let signatures: Vec<Vec<i64>> = groups
            .iter()
            .map(|group| group.iter().copied().collect())
            .collect();
        valid = valid && _class_signatures(result) == signatures;
        let mut keys: Vec<_KeySignature> = Vec::new();
        let mut facts: Vec<_FDSignature> = Vec::new();
        for incoming in subsets {
            let images: Vec<Option<Vec<i64>>> = incoming
                .value_classes
                .iter()
                .map(|value_class| {
                    signatures
                        .iter()
                        .find(|signature| {
                            value_class
                                .members
                                .iter()
                                .all(|member| signature.contains(&member.field_position))
                        })
                        .cloned()
                })
                .collect();
            let (imaged_keys, imaged_fds) =
                _expected_imaged_key_fd_signatures(incoming, result, &images, true)?;
            keys.extend(imaged_keys);
            facts.extend(imaged_fds);
        }
        let mut expected_keys = _frontier_key_signatures(&keys);
        let mut expected_fds =
            _with_key_fd_signatures(facts, &expected_keys, result.value_classes.len());
        // Independently: an EXCEPT of its own left relation keeps no row where
        // both reads give the same rows.
        let first = &operation.uses[0].authority;
        if kind == "except"
            && operation.uses[1..]
                .iter()
                .any(|item| Arc::ptr_eq(&item.authority.owner, &first.owner))
            && !pietto_project_core::_project::project_ir_relational_properties::reads_capturing_limit(
                ast,
                &first.owner,
                &first.completion,
            )
        {
            (expected_keys, expected_fds) = _at_most_one_row_signatures(
                &expected_keys,
                &expected_fds,
                result.value_classes.len(),
            );
        }
        valid = valid
            && _actual_key_signatures(result)? == expected_keys
            && _actual_fd_signatures(result)? == expected_fds;
        let grain = &result.grain;
        match origin {
            None => valid = false,
            Some(origin) => {
                if let Some(factor) = &origin.factor {
                    valid = valid
                        && grain.state == State::Factorized
                        && grain.active.len() == 1
                        && grain.active[0].py_id() == factor.py_id()
                        && grain.factors.len() == 1
                        && grain.factors[0].identity.py_id() == factor.py_id()
                        && grain.dependencies.is_empty();
                } else {
                    let left = &py_index(&inputs, 0)?.grain;
                    let global_input = left.state == State::Global
                        || (kind == "intersect"
                            && inputs.iter().any(|p| p.grain.state == State::Global));
                    let retained = left.state == State::Factorized
                        && py_index(&inputs, 0)?
                            .keys
                            .iter()
                            .any(|key| key.strength == ProjectRowUniquenessStrength::Strict);
                    // Independently: a keyless subset of a factorized input is its own row
                    // domain.
                    let fresh = !global_input && !retained && left.state == State::Factorized;
                    let expected_state = if global_input {
                        State::Global
                    } else if retained || fresh {
                        State::Factorized
                    } else {
                        State::Unknown
                    };
                    valid = valid && grain.state == expected_state;
                    if global_input {
                        valid = valid
                            && grain.factors.is_empty()
                            && grain.active.is_empty()
                            && grain.dependencies.is_empty();
                    } else if fresh {
                        let identities: Vec<ProjectGrainFactorIdentity> =
                            grain.factors.iter().map(|f| f.identity.clone()).collect();
                        valid = valid
                            && grain.active.len() == 1
                            && matches!(&grain.active[0],
                                ProjectGrainFactorIdentity::ProjectSetGrainFactorIdentity(factor)
                                    if Arc::ptr_eq(&factor.origin(), origin))
                            && _same_objects(&identities, &grain.active)
                            && grain.dependencies.is_empty();
                    } else {
                        let active: &[ProjectGrainFactorIdentity] =
                            if retained { &left.active } else { &[] };
                        valid = valid
                            && _same_objects(&grain.factors, &left.factors)
                            && _same_objects(&grain.active, active)
                            && _same_objects(&grain.dependencies, &left.dependencies);
                    }
                }
            }
        }
        if !valid {
            _record(
                issues,
                ProjectIRQueryBlockVerificationIssueKind::SemanticEvidence,
                Some(&entry.operator as &dyn _Subject),
            );
        }
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_verification.py:5023`
pub fn _verify_single_match_retention(
    root: &std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockSnapshot>,
    issues: &mut Vec<std::sync::Arc<
        crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationIssue,
    >>,
    _ast: &Ast,
) -> Result<(), PyError> {
    use ProjectIRQueryBlockEntry as E;
    use ProjectIRQueryBlockTerminalReason as R;
    use ProjectIRQueryBlockVerificationIssueKind as K;
    use pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as S;
    use pietto_project_core::_project::project_single_match::{
        ProjectSingleMatchProof, ProjectSingleMatchRoot as Root, ProjectSingleMatchState,
    };
    let source = &root.completed.single_matches;
    if !Arc::ptr_eq(&source.root, &root.completed.effective_outputs)
        || root.requirements.len() != source.entries.len()
    {
        _record(issues, K::SemanticEvidence, None);
        return Ok(());
    }
    for (position, (retained, assessment)) in
        root.requirements.iter().zip(&source.entries).enumerate()
    {
        let owner = _entry_for_owner(root, &assessment.request.owner);
        let invalid = assessment.state == ProjectSingleMatchState::Invalid;
        let mut valid = retained.position == position as i64
            && Arc::ptr_eq(&retained.assessment, assessment)
            && matches!((&retained.owner_entry, &owner),
                (Some(retained), Some(owner)) if retained.py_id() == owner.py_id());
        let represented = matches!(&owner, Some(owner) if !matches!(owner, E::ProjectIRQueryBlockTerminal(_)))
            && !invalid;
        if invalid {
            valid = valid
                && matches!(&owner, Some(E::ProjectIRQueryBlockTerminal(terminal))
                    if matches!(terminal.reason, R::InvalidSingleMatch | R::SemanticOutputNonConcrete));
        }
        let mut expected_boundaries = Vec::new();
        if represented {
            for original in &assessment.joins {
                let candidates: Vec<_> = match &owner {
                    Some(E::ProjectIRCompletedQueryBlockOutput(owner)) => owner
                        .join_prefix
                        .iter()
                        .flat_map(|prefix| prefix.joins.iter())
                        .filter(|join| Arc::ptr_eq(&join.source, original))
                        .collect(),
                    _ => Vec::new(),
                };
                match candidates.as_slice() {
                    [join] => expected_boundaries.push((*join).clone()),
                    _ => valid = false,
                }
            }
        }
        valid = valid
            && _same_objects(&retained.boundaries, &expected_boundaries)
            && retained.proofs.len() == assessment.proofs.len();
        // `children` must be empty: a Rust proof root never holds a nested proof.
        let check_proof = |image: &Arc<
            crate::_project::project_query_block_ir::ProjectIRSingleMatchProofImage,
        >,
                           proof: &Arc<ProjectSingleMatchProof>|
         -> Result<bool, PyError> {
            if !Arc::ptr_eq(&image.source, proof) {
                return Ok(false);
            }
            let retains = |id: usize| proof.roots.iter().any(|item| item.py_id() == id);
            let mut selected = Vec::new();
            if represented {
                for (original, mapped) in zip_strict(&assessment.joins, &expected_boundaries)? {
                    let boundary = original.input_uses.get(1);
                    if proof.roots.iter().any(|item| match item {
                        Root::JoinInputUse(item) => {
                            boundary.is_some_and(|use_| Arc::ptr_eq(item, use_))
                        }
                        Root::Condition(item) => Arc::ptr_eq(item, &original.condition),
                        _ => false,
                    }) {
                        selected.push(mapped.clone());
                    }
                }
                if selected.len() != 1 {
                    return Ok(false);
                }
            }
            let producers: Vec<_> = proof
                .roots
                .iter()
                .flat_map(|item| {
                    root.entries
                        .iter()
                        .filter(move |entry| entry.semantic_entry_id() == item.py_id())
                })
                .cloned()
                .collect();
            let mut nodes = Vec::new();
            for producer in &producers {
                match producer {
                    E::ProjectIRCompletedQueryBlockOutput(producer) => nodes.extend(
                        producer
                            .operators
                            .iter()
                            .filter(|operator| retains(operator.evidence.py_id()))
                            .map(|operator| operator.node.clone()),
                    ),
                    E::ProjectIRReusedEffectiveOutput(producer) => nodes.extend(
                        producer
                            .semantic_entry
                            .fragment
                            .logical_stage
                            .operators
                            .iter()
                            .filter(|operator| retains(operator.py_id()))
                            .map(|operator| operator.node.clone()),
                    ),
                    E::ProjectIRReboundExistingOutput(producer) => {
                        let original_ops =
                            &producer.semantic_entry.fragment.logical_stage.operators;
                        let rebuilt_ops = &producer.rebuilt_fragment.logical_stage.operators;
                        if original_ops.len() != rebuilt_ops.len() {
                            return Ok(false);
                        }
                        nodes.extend(
                            original_ops
                                .iter()
                                .zip(rebuilt_ops)
                                .filter(|(operator, _)| retains(operator.py_id()))
                                .map(|(_, rebuilt)| rebuilt.node.clone()),
                        );
                    }
                    _ => {}
                }
            }
            Ok(_same_objects(&image.boundaries, &selected)
                && _same_objects(&image.producers, &producers)
                && _same_objects(&image.premise_nodes, &nodes)
                && image.children.is_empty())
        };
        if valid {
            for (image, proof) in retained.proofs.iter().zip(&assessment.proofs) {
                if !check_proof(image, proof)? {
                    valid = false;
                    break;
                }
            }
        }
        if let Some(diagnostic) = &assessment.diagnostic {
            valid = valid
                && root
                    .completed
                    .diagnostics
                    .iter()
                    .any(|item| Arc::ptr_eq(item, diagnostic));
        }
        if !valid {
            _record(issues, K::SemanticEvidence, None);
        }
    }
    for entry in &root.entries {
        let E::ProjectIRQueryBlockTerminal(terminal) = entry else {
            continue;
        };
        if terminal.reason == R::InvalidSingleMatch {
            let owner = entry.owner();
            let invalid: Vec<_> = source
                .entries
                .iter()
                .filter(|item| {
                    Arc::ptr_eq(&item.request.owner, &owner)
                        && item.state == ProjectSingleMatchState::Invalid
                })
                .cloned()
                .collect();
            if invalid.is_empty()
                || !matches!(&terminal.blocker,
                    ProjectIRQueryBlockTerminalBlocker::SingleMatches(items) if _same_objects(items, &invalid))
            {
                _record(issues, K::SemanticEvidence, None);
            }
        }
        if terminal.reason == R::ActiveInputsIrNonConcrete {
            let dependencies = match &terminal.semantic_entry {
                S::ProjectExistingEffectiveOutput(e) => e.dependencies.clone(),
                S::ProjectEffectiveOutputTerminal(e) => e.dependencies.clone(),
                S::ProjectCompletedEffectiveOutput(e) => e.dependencies.clone(),
                S::ProjectCompletedSetOutput(e) => e.dependencies(),
                S::ProjectCompletedValuesOutput(e) => e.dependencies(),
                S::ProjectEffectiveOutputCompletionTerminal(e) => e.dependencies.clone(),
            };
            let expected: Vec<_> = dependencies
                .iter()
                .filter_map(
                    |dependency| match _entry_for_owner(root, &dependency.target) {
                        Some(E::ProjectIRQueryBlockTerminal(target)) => Some(target),
                        _ => None,
                    },
                )
                .collect();
            if expected.is_empty()
                || !matches!(&terminal.blocker,
                    ProjectIRQueryBlockTerminalBlocker::Terminals(items) if _same_objects(items, &expected))
            {
                _record(issues, K::SemanticEvidence, None);
            }
        }
    }
    Ok(())
}

mod compiled {
    //! The compiled-IR family (py 5205-6006): checks return `CompiledError("COMPILED_" + ..)`
    //! through `need`, or the Python exception class a malformed record graph raises.
    use std::collections::HashMap;
    use std::sync::Arc;

    use pietto_project_base::_project::project_compiled_schema::{
        Address, Record, Records, SchemaError, Value, compiled_grouping_sets,
    };
    use pietto_project_base::moved::_project::project_compiled_verification::need as need_;
    use pietto_project_core::_project::model::{
        ProjectResolvedTypeKind, ProjectRowFieldNullability,
    };
    use pietto_project_core::_project::project_grain::{
        CompiledGrainFactorIdentity, ProjectGrainBasisState, ProjectGrainFactorIdentity,
        ProjectGrainFactorKind,
    };
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as Rel;
    use pietto_project_core::_project::project_row_keys::{
        ProjectRowUniquenessStrength as Strength, resolved_uniqueness_strength,
    };
    use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
    use pyvalue::PyError;

    use super::{
        _FDSignature, _KeySignature, _actual_fd_signatures, _actual_key_signatures,
        _class_signatures, _expected_imaged_key_fd_signatures, _fd_index_valid, _fds_match,
        _frontier_key_signatures, _grouped_choice_signatures, _grouped_class_signatures,
        _grouped_key_signatures, _linked_groups, _nested_positions, _property_shape_valid,
        _with_ended_key_fd_signatures, _with_key_fd_signatures, Props,
    };
    use crate::_project::project_query_block_ir::{
        CompiledBuiltOperators, CompiledIROperator, CompiledQueryBlockIR, compiled_operator_records,
    };

    type R<T> = Result<T, SchemaError>;
    const KEY_ERROR: SchemaError = SchemaError::Python("KeyError");

    fn need(condition: bool, category: &str) -> R<()> {
        need_(condition, category).map_err(SchemaError::from)
    }
    fn py(error: PyError) -> SchemaError {
        SchemaError::Python(error.kind.name())
    }
    fn at<'a, K: std::borrow::Borrow<Address> + std::hash::Hash + Eq, V>(
        mapping: &'a indexmap::IndexMap<K, V>,
        value: &Value,
    ) -> R<&'a V> {
        value
            .address()
            .and_then(|address| mapping.get(address))
            .ok_or(KEY_ERROR)
    }
    fn built_at<'a>(
        built: &'a CompiledBuiltOperators,
        value: &Value,
    ) -> R<&'a Arc<CompiledIROperator>> {
        value
            .address()
            .and_then(|address| built.get(address))
            .ok_or(KEY_ERROR)
    }
    fn items(value: &Value) -> R<&[Value]> {
        match value {
            Value::Tuple(items) => Ok(items),
            _ => Err(SchemaError::Python("TypeError")),
        }
    }
    fn is_str(value: &Value, text: &str) -> bool {
        matches!(value, Value::Str(item) if item == text)
    }
    fn truthy(value: &Value) -> bool {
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
    fn same_ref(a: &Arc<CompiledIRReference>, b: &Arc<CompiledIRReference>) -> bool {
        Arc::ptr_eq(a, b)
    }
    fn same_refs(a: &[Arc<CompiledIRReference>], b: &[Arc<CompiledIRReference>]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b))
    }
    fn same_option<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
        match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
    fn compiled_identity(
        identity: &ProjectGrainFactorIdentity,
    ) -> R<&Arc<CompiledGrainFactorIdentity>> {
        match identity {
            ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(item) => Ok(item),
            // An authored identity has no compiled `base`/`ref` fields.
            _ => Err(SchemaError::Python("AttributeError")),
        }
    }
    fn subset(items: &[i64], of: &[i64]) -> bool {
        items.iter().all(|item| of.contains(item))
    }
    fn same_set(a: &[i64], b: &[i64]) -> bool {
        subset(a, b) && subset(b, a)
    }
    fn non_null(properties: &Props, positions: &[i64]) -> R<bool> {
        for position in positions {
            let value = usize::try_from(*position)
                .ok()
                .and_then(|position| properties.value_classes.get(position))
                .ok_or(SchemaError::Python("IndexError"))?;
            if !value
                .members
                .iter()
                .all(|m| m.effective_nullability == ProjectRowFieldNullability::NonNull)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
    /// py: `_project/project_query_block_ir_verification.py:5205`. Check every resolved operator,
    /// ordered input and retained field against its owner. Python's exact-type checks
    /// (`IR_ROOT`, `IR_SEMANTICS`, `IR_PROPERTIES`) are the Rust types. shortcut: the compiled
    /// scope is still `py::Object` (no identity), so the `scope is root.scope` checks wait for
    /// core's scope type, as in `CompiledGrainFactorIdentity::__post_init__`.
    pub fn _verify_compiled_query_block_ir(
        port: &dyn pietto_project_core::ports::CompletionPort,
        root: &Arc<CompiledQueryBlockIR>,
    ) -> R<Arc<CompiledQueryBlockIR>> {
        let completed = &root.completed;
        pietto_project_core::_project::project_completed_semantics::verify_compiled_semantics(
            port, completed,
        )?;
        let records = &completed.root.records;
        need(
            root.references.len() == records.len()
                && root.references.keys().all(|a| records.contains_key(&**a)),
            "IR_REFERENCE_INVENTORY",
        )?;
        for (address, reference) in &root.references {
            need(
                reference.kind == address.kind && reference.position == address.position,
                "IR_REFERENCE",
            )?;
        }
        let expected = compiled_operator_records(records)?;
        need(
            root.operators.len() == expected.len(),
            "IR_OPERATOR_INVENTORY",
        )?;
        let owners: std::collections::HashMap<&Address, _> = completed
            .declarations
            .iter()
            .map(|d| (&*d.address, d))
            .collect();
        let facts: std::collections::HashMap<&Address, _> =
            completed.facts.iter().map(|f| (&*f.address, f)).collect();
        need(facts.len() == completed.facts.len(), "IR_FACT_INVENTORY")?;
        for (actual, record) in root.operators.iter().zip(&expected) {
            let address = &record.address;
            let here = Value::Address(address.clone());
            let declaration = record.get(if address.kind == "source" {
                "declaration"
            } else {
                "owner"
            })?;
            need(
                same_ref(
                    &actual.r#ref,
                    root.references.get(address).ok_or(KEY_ERROR)?,
                ) && Arc::ptr_eq(&actual.record, record)
                    && Arc::ptr_eq(
                        &actual.owner,
                        declaration
                            .address()
                            .and_then(|a| owners.get(a))
                            .ok_or(KEY_ERROR)?,
                    )
                    && actual.kind == address.kind,
                "IR_OPERATOR",
            )?;
            let inputs: Vec<Arc<CompiledIRReference>> = if address.kind == "unnest" {
                vec![
                    at(
                        &root.references,
                        at(records, record.get("source")?)?.get("owner")?,
                    )?
                    .clone(),
                ]
            } else {
                records
                    .with("use", "consumer", &here)?
                    .into_iter()
                    .map(|r| Ok(at(&root.references, r.get("producer")?)?.clone()))
                    .collect::<R<_>>()?
            };
            need(same_refs(&actual.inputs, &inputs), "IR_INPUTS")?;
            let ports = records.with("port", "owner", &here)?;
            need(actual.fields.len() == ports.len(), "IR_FIELDS")?;
            for (position, (retained, port)) in actual.fields.iter().zip(&ports).enumerate() {
                let fact = *facts.get(&port.address).ok_or(KEY_ERROR)?;
                need(
                    same_ref(
                        &retained.r#ref,
                        root.references.get(&port.address).ok_or(KEY_ERROR)?,
                    ) && same_ref(&retained.owner, &actual.r#ref)
                        && retained.field_position == position as i64
                        && Arc::ptr_eq(&retained.fact, fact)
                        && Arc::ptr_eq(&fact.root, &completed.root),
                    "IR_FIELD_OWNER",
                )?;
                let evidence = &retained.evidence;
                need(
                    evidence.field_def.is_none()
                        && match &fact.nested {
                            None => {
                                let kind = match fact.value_type.resolved_type.kind {
                                    pietto_semantic::semantic::model::TypeKind::Enum => {
                                        ProjectResolvedTypeKind::Enum
                                    }
                                    _ => ProjectResolvedTypeKind::Builtin,
                                };
                                evidence.resolved_type.kind == kind
                            }
                            Some(nested) => Arc::ptr_eq(&evidence.resolved_type, nested),
                        }
                        && Value::Str(evidence.name.clone()) == *port.get("label")?
                        && evidence.resolved_type.name == fact.value_type.resolved_type.name
                        && evidence.nullability.value() == fact.value_type.nullability.value(),
                    "IR_FIELD_FACT",
                )?;
            }
        }
        need(
            Arc::ptr_eq(&root.grain_origin.root, &completed.root),
            "IR_GRAIN_ORIGIN",
        )?;
        for (position, operator) in root.operators.iter().enumerate() {
            let output = &operator.output;
            // Python holds one fields tuple; Rust holds copies of its items.
            need(
                same_ref(&output.node, &operator.r#ref)
                    && output.r#ref.kind == "relation_output"
                    && output.r#ref.position == position as i64
                    && output.fields.len() == operator.fields.len()
                    && output
                        .fields
                        .iter()
                        .zip(&operator.fields)
                        .all(|(a, b)| Arc::ptr_eq(a, b)),
                "IR_OUTPUT",
            )?;
            let props = &operator.properties;
            need(
                same_ref(&props.multiplicity.owner, &operator.r#ref)
                    && props.multiplicity.kind == "bag_multiplicity"
                    && props.multiplicity.value == Value::Tuple(vec![Value::Str("bag".to_owned())]),
                "IR_MULTIPLICITY",
            )?;
            let expected_order = if operator.kind == "result" {
                operator.record.get("ordering")?.clone()
            } else {
                Value::Tuple(Vec::new())
            };
            need(
                same_ref(&props.ordering.owner, &operator.r#ref)
                    && props.ordering.kind == "ordering"
                    && props.ordering.value == expected_order,
                "IR_ORDERING",
            )?;
            let relational = &props.relational;
            let row_output = Rel::ProjectIRRelationalRowOutputExtension(output.clone());
            need(
                relational.output.is(&row_output)
                    && _property_shape_valid(relational).map_err(py)?
                    && _fd_index_valid(relational).map_err(py)?,
                "IR_RELATIONAL",
            )?;
            need(
                relational.grain.output.is(&row_output)
                    && std::ptr::addr_eq(
                        Arc::as_ptr(&relational.grain.origin_set),
                        Arc::as_ptr(&root.grain_origin),
                    ),
                "IR_GRAIN_ROOT",
            )?;
            for factor in &relational.grain.factors {
                let ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(identity) =
                    &factor.identity
                else {
                    need(false, "IR_GRAIN_FACTOR")?;
                    continue;
                };
                need(
                    Arc::ptr_eq(&identity.origin, &root.grain_origin),
                    "IR_GRAIN_FACTOR",
                )?;
                identity.__post_init__();
            }
            let expected_limit = if operator.kind == "result" {
                operator.record.get("limit")?.clone()
            } else {
                Value::None
            };
            need(
                props.cardinality.is_none() == (expected_limit == Value::None),
                "IR_CARDINALITY",
            )?;
            if let Some(cardinality) = &props.cardinality {
                need(
                    same_ref(&cardinality.owner, &operator.r#ref)
                        && cardinality.kind == "cardinality"
                        && cardinality.value == Value::Tuple(vec![expected_limit]),
                    "IR_CARDINALITY",
                )?;
            }
        }
        verify_compiled_property_laws(root)?;
        let terminal = at(
            records,
            &Value::Address(completed.root.description.query.clone()),
        )?
        .get("terminal")?;
        let mut selected = false;
        for item in &root.operators {
            if Arc::ptr_eq(&root.selected, item)
                && same_ref(&item.r#ref, at(&root.references, terminal)?)
            {
                selected = true;
                break;
            }
        }
        need(selected, "IR_SELECTED")?;
        Ok(root.clone())
    }

    /// py: `_project/project_query_block_ir_verification.py:5404`. The complete IR check;
    /// repeated checks of these exact objects inside one top-level call rely on the completed one.
    pub fn verify_compiled_query_block_ir(
        port: &dyn pietto_project_core::ports::CompletionPort,
        root: &Arc<CompiledQueryBlockIR>,
    ) -> R<Arc<CompiledQueryBlockIR>> {
        let subject: pietto_project_base::_project::project_verification_scope::Subject =
            root.clone();
        pietto_project_base::_project::project_verification_scope::once(
            "project_query_block_ir_verification._verify_compiled_query_block_ir",
            &[subject],
            || _verify_compiled_query_block_ir(port, root).map(|_| ()),
        )?;
        Ok(root.clone())
    }

    /// A factor that a JOIN introduced.
    fn joined_factor(identity: &ProjectGrainFactorIdentity) -> bool {
        matches!(identity,
            ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(item) if item.base.is_some())
    }

    /// `base_grain` of `verify_compiled_property_laws`.
    fn base_grain(
        operator: &CompiledIROperator,
        kind: Option<ProjectGrainFactorKind>,
        state: ProjectGrainBasisState,
        incoming: Option<&Props>,
    ) -> R<Option<Arc<CompiledGrainFactorIdentity>>> {
        let actual = &operator.properties.relational.grain;
        let Some(kind) = kind else {
            need(
                actual.state == state && actual.active.is_empty(),
                "PROPERTY_GLOBAL",
            )?;
            return Ok(None);
        };
        need(
            actual.state == state && actual.active.len() == 1,
            "PROPERTY_BASE_GRAIN",
        )?;
        let factor = compiled_identity(&actual.active[0])?;
        need(
            factor.base.is_none()
                && same_ref(&factor.r#ref, &operator.r#ref)
                && factor.kind == kind
                && factor.introduction_use.is_none(),
            "PROPERTY_BASE_FACTOR",
        )?;
        let mut expected: Vec<ProjectGrainFactorIdentity> = incoming
            .map(|incoming| {
                incoming
                    .grain
                    .factors
                    .iter()
                    .map(|f| f.identity.clone())
                    .collect()
            })
            .unwrap_or_default();
        expected.push(actual.active[0].clone());
        need(
            actual
                .factors
                .iter()
                .map(|f| &f.identity)
                .eq(expected.iter()),
            "PROPERTY_BASE_FACTORS",
        )?;
        Ok(Some(factor.clone()))
    }

    /// py: `_project/project_query_block_ir_verification.py:5410`. Independent signatures from
    /// resolved inputs; never call property builders.
    pub fn verify_compiled_property_laws(root: &CompiledQueryBlockIR) -> R<()> {
        let records = &root.completed.root.records;
        let mut built = CompiledBuiltOperators::new();
        // The literals of the whole query: read once, at the first WHERE or GROUP BY.
        let literals = std::cell::LazyCell::new(|| {
            pietto_project_core::_project::project_completed_semantics::compiled_literals(
                &root.completed.facts,
            )
        });
        for operator in &root.operators {
            let record = &operator.record;
            let kind = operator.kind.as_str();
            let actual = &operator.properties.relational;
            let width = actual.fields.len() as i64;
            let singletons = |skip: &std::collections::BTreeSet<i64>| -> Vec<Vec<i64>> {
                (0..width)
                    .filter(|i| !skip.contains(i))
                    .map(|i| vec![i])
                    .collect()
            };
            let (keys, fds): (Vec<_KeySignature>, Vec<_FDSignature>) = match kind {
                "source" => {
                    need(
                        _class_signatures(actual) == singletons(&Default::default()),
                        "PROPERTY_SOURCE_CLASSES",
                    )?;
                    let mut candidates = Vec::new();
                    let here = Value::Address(record.address.clone());
                    for unique in records.with("source_unique", "source", &here)? {
                        let mut indices = Vec::new();
                        for i in 0..width {
                            for a in items(unique.get("fields")?)? {
                                if *at(records, a)?.get("ordinal")? == Value::Int(i) {
                                    indices.push(i);
                                    break;
                                }
                            }
                        }
                        let nullabilities: Vec<_> = indices
                            .iter()
                            .map(|i| actual.fields[*i as usize].effective_nullability)
                            .collect();
                        candidates.push((
                            indices,
                            resolved_uniqueness_strength(&nullabilities)
                                .map_err(|_| SchemaError::Python("ValueError"))?,
                        ));
                    }
                    let keys = _frontier_key_signatures(&candidates);
                    let fds =
                        _with_key_fd_signatures(Vec::new(), &keys, actual.value_classes.len());
                    base_grain(
                        operator,
                        Some(ProjectGrainFactorKind::SourceDomain),
                        ProjectGrainBasisState::Factorized,
                        None,
                    )?;
                    need(
                        actual.grain.dependencies.is_empty(),
                        "PROPERTY_SOURCE_DEPENDENCIES",
                    )?;
                    (keys, fds)
                }
                "row" | "window" | "result" => {
                    let incoming = &built_at(&built, record.get("input")?)?
                        .properties
                        .relational;
                    // The outputs that read each field of the input.
                    let mut readers: HashMap<&Value, Vec<i64>> = HashMap::new();
                    for (i, output) in items(record.get("outputs")?)?.iter().enumerate() {
                        let source = at(records, at(records, output)?.get("source")?)?;
                        if source.address.kind == "read" && !is_str(source.get("role")?, "capture")
                        {
                            let ordinal = at(records, source.get("port")?)?.get("ordinal")?;
                            readers.entry(ordinal).or_default().push(i as i64);
                        }
                    }
                    let mut images: Vec<Option<Vec<i64>>> = Vec::new();
                    for value in &incoming.value_classes {
                        let mut image: Vec<i64> = (value.members.iter())
                            .filter_map(|m| readers.get(&Value::Int(m.field_position)))
                            .flatten()
                            .copied()
                            .collect();
                        image.sort_unstable();
                        images.push((!image.is_empty()).then_some(image));
                    }
                    let groups: Vec<Vec<i64>> = images.iter().flatten().cloned().collect();
                    // A Collect's nested field is in no value class (D-S04-3).
                    let mut used = _nested_positions(actual);
                    used.extend(groups.iter().flatten().copied());
                    let mut expected_classes = groups;
                    expected_classes.extend(singletons(&used));
                    expected_classes.sort_by_key(|group| group.iter().min().copied());
                    need(
                        _class_signatures(actual) == expected_classes,
                        "PROPERTY_IMAGE_CLASSES",
                    )?;
                    let (keys, fds) =
                        _expected_imaged_key_fd_signatures(incoming, actual, &images, false)
                            .map_err(py)?;
                    let classes = _class_signatures(actual);
                    let mut fixed: indexmap::IndexMap<i64, bool> = indexmap::IndexMap::new();
                    if kind == "row" && is_str(record.get("stage")?, "where") {
                        for (port, value) in
                            pietto_project_base::_project::project_compiled_schema::compiled_where_fixed_ports(
                                records, record, &literals,
                            )?
                        {
                            let ordinal = at(records, &port)?.get("ordinal")?;
                            let image = images
                                .iter()
                                .zip(&incoming.value_classes)
                                .find(|(_, group)| {
                                    group
                                        .members
                                        .iter()
                                        .any(|m| Value::Int(m.field_position) == *ordinal)
                                })
                                .and_then(|(image, _)| image.as_ref());
                            if let Some(image) = image {
                                let position = classes
                                    .iter()
                                    .position(|class| class == image)
                                    .ok_or(SchemaError::Python("ValueError"))?;
                                let mark = fixed.entry(position as i64).or_insert(false);
                                *mark = *mark || value;
                            }
                        }
                    }
                    let (mut keys, fds) = super::_fixed_class_signatures(
                        &keys,
                        &fds,
                        &fixed,
                        actual.value_classes.len(),
                    );
                    if kind == "result"
                        && truthy(record.get("distinct")?)
                        && !actual.value_classes.is_empty()
                        && _nested_positions(actual).is_empty()
                    {
                        // Independently: a SELECT DISTINCT row is a key.
                        keys.push((
                            (0..actual.value_classes.len() as i64).collect(),
                            Strength::Strict,
                        ));
                        keys = _frontier_key_signatures(&keys);
                    }
                    if kind == "result" && truthy(record.get("distinct")?) {
                        let factor_kind = (incoming.grain.state != ProjectGrainBasisState::Global)
                            .then_some(ProjectGrainFactorKind::DistinctDomain);
                        let state = if factor_kind.is_none() {
                            ProjectGrainBasisState::Global
                        } else {
                            ProjectGrainBasisState::Factorized
                        };
                        base_grain(operator, factor_kind, state, None)?;
                        need(
                            actual.grain.dependencies.is_empty(),
                            "PROPERTY_DISTINCT_DEPENDENCIES",
                        )?;
                    } else if kind == "row"
                        && is_str(record.get("stage")?, "projection")
                        && (incoming.grain.factors.iter()).any(|f| joined_factor(&f.identity))
                    {
                        // Independently: no factor of the unit's own JOINs leaves its projection.
                        if incoming.grain.active.iter().any(joined_factor) {
                            base_grain(
                                operator,
                                Some(ProjectGrainFactorKind::RelationDomain),
                                incoming.grain.state,
                                None,
                            )?;
                        }
                        need(
                            actual.grain.state == incoming.grain.state
                                && (actual.grain.active == incoming.grain.active
                                    || incoming.grain.active.iter().any(joined_factor))
                                && (actual.grain.factors.iter().map(|f| &f.identity))
                                    .eq(&actual.grain.active)
                                && actual.grain.dependencies.is_empty(),
                            "PROPERTY_IMAGE_GRAIN",
                        )?;
                    } else {
                        need(
                            actual.grain.state == incoming.grain.state
                                && actual.grain.factors == incoming.grain.factors
                                && actual.grain.active == incoming.grain.active
                                && actual.grain.dependencies == incoming.grain.dependencies,
                            "PROPERTY_IMAGE_GRAIN",
                        )?;
                    }
                    (keys, fds)
                }
                "aggregate" => {
                    let incoming = &built_at(&built, record.get("input")?)?
                        .properties
                        .relational;
                    let group_keys = items(record.get("keys")?)?;
                    let count = group_keys.len() as i64;
                    let nested = _nested_positions(actual);
                    // Only a no-JOIN body's GROUP BY keys have links and input images.
                    let mut ports: Vec<Option<Value>> = vec![None; group_keys.len()];
                    let mut links = None;
                    // The groups of several sets have no key, no equal keys and no dependency.
                    let several_sets =
                        !compiled_grouping_sets(records, &record.address)?.is_empty();
                    if count > 0 && record.get("risk_law")?.is_none() && !several_sets {
                        let (found, equal, constant) =
                            pietto_project_base::_project::project_compiled_schema::compiled_group_key_links(
                                records,
                                record,
                                &literals,
                            )?;
                        ports = found;
                        links = Some((equal, constant));
                    }
                    let linked = _linked_groups(
                        &(0..count).map(|i| vec![i]).collect::<Vec<_>>(),
                        links.as_ref(),
                    );
                    let signatures = _grouped_class_signatures(&linked, width, &nested);
                    need(
                        _class_signatures(actual) == signatures,
                        "PROPERTY_GROUP_CLASSES",
                    )?;
                    let mut keys = Vec::new();
                    if count > 0 && !several_sets {
                        // A nested GROUP BY key (D73.05) is in no value class: only a key of the
                        // input that the other keys hold names the groups.
                        let images: Vec<Option<i64>> = linked
                            .iter()
                            .map(|group| {
                                if nested.contains(&group[0]) {
                                    return Ok(None);
                                }
                                signatures
                                    .iter()
                                    .position(|signature| signature == group)
                                    .map(|i| i as i64)
                                    .ok_or(SchemaError::Python("ValueError"))
                                    .map(Some)
                            })
                            .collect::<R<_>>()?;
                        let ordinal = |port: &Value| -> R<i64> {
                            match at(records, port)?.get("ordinal")? {
                                Value::Int(position) => Ok(*position),
                                _ => Err(SchemaError::Python("TypeError")),
                            }
                        };
                        let sources: Vec<Option<i64>> = ports
                            .iter()
                            .map(|port| port.as_ref().map(ordinal).transpose())
                            .collect::<R<_>>()?;
                        let source_classes: Vec<Option<usize>> = sources
                            .iter()
                            .zip(&images)
                            .map(|(source, image)| match source {
                                Some(source) if image.is_some() => incoming
                                    .value_classes
                                    .iter()
                                    .position(|c| {
                                        c.members.iter().any(|m| m.field_position == *source)
                                    })
                                    .map(Some)
                                    .ok_or(SchemaError::Python("RuntimeError")),
                                _ => Ok(None),
                            })
                            .collect::<R<_>>()?;
                        // The input position each key of a no-JOIN body compares itself.
                        let compared: Vec<Option<i64>> = group_keys
                            .iter()
                            .map(|a| {
                                (links.is_some())
                                    .then(|| ordinal(at(records, a)?.get("port")?))
                                    .transpose()
                            })
                            .collect::<R<_>>()?;
                        let (equal, constant) = links.clone().unwrap_or_else(|| {
                            (
                                (0..group_keys.len()).collect(),
                                vec![false; group_keys.len()],
                            )
                        });
                        keys = _grouped_choice_signatures(
                            _grouped_key_signatures(&images, &source_classes, &constant, &equal),
                            &images,
                            &sources,
                            &compared,
                            &incoming.keys,
                        );
                    }
                    let fds =
                        _with_key_fd_signatures(Vec::new(), &keys, actual.value_classes.len());
                    if count > 0 {
                        let factor = base_grain(
                            operator,
                            Some(ProjectGrainFactorKind::GroupDomain),
                            ProjectGrainBasisState::Factorized,
                            Some(incoming),
                        )?
                        .map(ProjectGrainFactorIdentity::CompiledGrainFactorIdentity)
                        .expect("a base factor");
                        let grouped_positions = group_keys
                            .iter()
                            .map(|a| {
                                Ok(at(records, at(records, a)?.get("port")?)?
                                    .get("ordinal")?
                                    .clone())
                            })
                            .collect::<R<Vec<_>>>()?;
                        let grouped_classes: Vec<_> = incoming
                            .value_classes
                            .iter()
                            .filter(|c| {
                                c.members.iter().any(|m| {
                                    grouped_positions.contains(&Value::Int(m.field_position))
                                })
                            })
                            .collect();
                        let determines = incoming.keys.iter().any(|k| {
                            k.strength == Strength::Strict
                                && k.determinants.iter().all(|d| grouped_classes.contains(&d))
                        });
                        let active = &incoming.grain.active;
                        let mut edges = Vec::new();
                        if !active.is_empty() && !several_sets {
                            edges.push((active.clone(), vec![factor.clone()]));
                            if determines {
                                edges.push((vec![factor], active.clone()));
                            }
                        }
                        let prefix = &incoming.grain.dependencies;
                        let dependencies = &actual.grain.dependencies;
                        need(
                            dependencies.len() >= prefix.len()
                                && dependencies[..prefix.len()] == prefix[..]
                                && dependencies[prefix.len()..]
                                    .iter()
                                    .map(|d| (d.determinants.clone(), d.dependents.clone()))
                                    .eq(edges),
                            "PROPERTY_GROUP_DEPENDENCIES",
                        )?;
                    } else {
                        base_grain(operator, None, ProjectGrainBasisState::Global, None)?;
                        need(
                            actual.grain.factors == incoming.grain.factors
                                && actual.grain.dependencies == incoming.grain.dependencies,
                            "PROPERTY_GLOBAL_GRAIN",
                        )?;
                    }
                    (keys, fds)
                }
                "set" => {
                    let inputs = items(record.get("operands")?)?
                        .iter()
                        .map(|a| {
                            Ok(built_at(&built, at(records, a)?.get("producer")?)?
                                .properties
                                .relational
                                .clone())
                        })
                        .collect::<R<Vec<_>>>()?;
                    let set_kind = record.get("kind")?;
                    let subset: &[Props] = if is_str(set_kind, "union") {
                        &[]
                    } else if is_str(set_kind, "intersect") {
                        &inputs
                    } else {
                        &inputs[..inputs.len().min(1)]
                    };
                    let mut groups: Vec<Vec<i64>> = (0..width).map(|i| vec![i]).collect();
                    for incoming in subset {
                        for c in &incoming.value_classes {
                            let positions: Vec<i64> =
                                c.members.iter().map(|m| m.field_position).collect();
                            let (hit, rest): (Vec<_>, Vec<_>) = groups
                                .into_iter()
                                .partition(|g| g.iter().any(|i| positions.contains(i)));
                            let mut merged: Vec<i64> = hit.into_iter().flatten().collect();
                            merged.sort_unstable();
                            groups = rest;
                            groups.push(merged);
                        }
                    }
                    // `min()` of an empty group is CPython's ValueError.
                    if groups.iter().any(Vec::is_empty) {
                        return Err(SchemaError::Python("ValueError"));
                    }
                    groups.sort_by_key(|g| g[0]);
                    let classes = groups;
                    need(_class_signatures(actual) == classes, "PROPERTY_SET_CLASSES")?;
                    let (mut candidates, mut inherited) = (Vec::new(), Vec::new());
                    for incoming in subset {
                        let images = incoming
                            .value_classes
                            .iter()
                            .map(|c| {
                                classes
                                    .iter()
                                    .find(|g| g.contains(&c.members[0].field_position))
                                    .cloned()
                                    // `next()` exhausted inside a generator is a RuntimeError.
                                    .ok_or(SchemaError::Python("RuntimeError"))
                                    .map(Some)
                            })
                            .collect::<R<Vec<_>>>()?;
                        let (mapped_keys, mapped_fds) =
                            _expected_imaged_key_fd_signatures(incoming, actual, &images, true)
                                .map_err(py)?;
                        candidates.extend(mapped_keys);
                        inherited.extend(mapped_fds);
                    }
                    let keys = _frontier_key_signatures(&candidates);
                    let fds = _with_key_fd_signatures(inherited, &keys, classes.len());
                    if is_str(record.get("quantifier")?, "distinct") || is_str(set_kind, "union") {
                        base_grain(
                            operator,
                            Some(ProjectGrainFactorKind::SetDomain),
                            ProjectGrainBasisState::Factorized,
                            None,
                        )?;
                        need(
                            actual.grain.dependencies.is_empty(),
                            "PROPERTY_SET_DEPENDENCIES",
                        )?;
                    } else {
                        let first = inputs.first().ok_or(SchemaError::Python("IndexError"))?;
                        let left = &first.grain;
                        let expected_state = if left.state == ProjectGrainBasisState::Global
                            || (is_str(set_kind, "intersect")
                                && inputs
                                    .iter()
                                    .any(|i| i.grain.state == ProjectGrainBasisState::Global))
                        {
                            ProjectGrainBasisState::Global
                        } else if left.state == ProjectGrainBasisState::Factorized
                            && first.keys.iter().any(|k| k.strength == Strength::Strict)
                        {
                            left.state
                        } else {
                            ProjectGrainBasisState::Unknown
                        };
                        // A keyless subset of a factorized input is its own row domain.
                        let fresh = expected_state == ProjectGrainBasisState::Unknown
                            && left.state == ProjectGrainBasisState::Factorized;
                        if fresh {
                            base_grain(
                                operator,
                                Some(ProjectGrainFactorKind::SetDomain),
                                ProjectGrainBasisState::Factorized,
                                None,
                            )?;
                            need(
                                actual.grain.dependencies.is_empty(),
                                "PROPERTY_SET_DEPENDENCIES",
                            )?;
                        } else if expected_state == ProjectGrainBasisState::Global {
                            need(actual.grain.state == expected_state, "PROPERTY_SET_GRAIN")?;
                            need(
                                actual.grain.active.is_empty()
                                    && actual.grain.factors.is_empty()
                                    && actual.grain.dependencies.is_empty(),
                                "PROPERTY_SET_GLOBAL",
                            )?;
                        } else {
                            need(actual.grain.state == expected_state, "PROPERTY_SET_GRAIN")?;
                            let active: &[ProjectGrainFactorIdentity] =
                                if expected_state == ProjectGrainBasisState::Factorized {
                                    &left.active
                                } else {
                                    &[]
                                };
                            need(
                                actual.grain.factors == left.factors
                                    && actual.grain.dependencies == left.dependencies
                                    && actual.grain.active == active,
                                "PROPERTY_SET_SUBSET",
                            )?;
                        }
                    }
                    (keys, fds)
                }
                "join" => {
                    let signatures =
                        compiled_join_property_signatures(root, records, operator, &built)?;
                    verify_compiled_join_grain(root, records, operator, &built)?;
                    signatures
                }
                "values" | "table_function" | "unnest" => {
                    let expected_inputs = if kind == "unnest" {
                        vec![
                            at(
                                &root.references,
                                at(records, record.get("source")?)?.get("owner")?,
                            )?
                            .clone(),
                        ]
                    } else {
                        Vec::new()
                    };
                    need(
                        same_refs(&operator.inputs, &expected_inputs)
                            && _class_signatures(actual) == singletons(&Default::default())
                            && actual.grain.state == ProjectGrainBasisState::Unknown
                            && actual.grain.factors.is_empty()
                            && actual.grain.active.is_empty()
                            && actual.grain.dependencies.is_empty(),
                        "PROPERTY_VALUES",
                    )?;
                    (Vec::new(), Vec::new())
                }
                _ => return Err(SchemaError::Python("ValueError")),
            };
            let at_most_one = if kind == "result" {
                matches!(record.get("limit")?, Value::Int(limit) if *limit <= 1)
                    && !pietto_project_base::_project::project_compiled_schema::unit_position(
                        record,
                    )?
                    .is_none()
            } else if kind == "set" && *record.get("kind")? == Value::Str("except".to_owned()) {
                let operands = record
                    .get("operands")?
                    .tuple()
                    .ok_or(SchemaError::Python("TypeError"))?;
                let first = at(
                    records,
                    operands.first().ok_or(SchemaError::Python("IndexError"))?,
                )?
                .get("producer")?;
                let mut repeated = false;
                for a in &operands[1..] {
                    if at(records, a)?.get("producer")? == first {
                        repeated = true;
                        break;
                    }
                }
                repeated
                    && !pietto_project_base::_project::project_compiled_schema::reads_inline_limit(
                        records, first,
                    )?
            } else {
                false
            };
            let (keys, fds) = if at_most_one {
                // Independently: a LIMIT of 0 or 1 outside a capturing let, or an
                // EXCEPT of its own left relation whose reads give the same rows,
                // keeps at most one row.
                super::_at_most_one_row_signatures(&keys, &fds, actual.value_classes.len())
            } else {
                (keys, fds)
            };
            need(
                _actual_key_signatures(actual).map_err(py)? == keys
                    && _fds_match(actual, &fds).map_err(py)?,
                "PROPERTY_KEY_FD_DERIVATION",
            )?;
            built.insert(record.address.clone(), operator.clone());
        }
        Ok(())
    }

    /// The tuple `_compiled_join_inputs` returns (its `parents` are read through `left`/`right`).
    pub struct CompiledJoinInputs<'a> {
        pub uses: Vec<&'a Arc<Record>>,
        pub left: Props,
        pub right: Props,
        pub matched: (Vec<i64>, Vec<i64>),
        pub forward: bool,
        pub reverse: bool,
    }

    /// The value-class indices of `incoming` with a member at one of `positions`.
    fn matched_classes(incoming: &Props, positions: &[Value]) -> Vec<i64> {
        incoming
            .value_classes
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.members
                    .iter()
                    .any(|m| positions.contains(&Value::Int(m.field_position)))
            })
            .map(|(i, _)| i as i64)
            .collect()
    }

    /// py: `_project/project_query_block_ir_verification.py:5727`
    pub fn _compiled_join_inputs<'a>(
        root: &'a CompiledQueryBlockIR,
        plain: &Records,
        operator: &'a CompiledIROperator,
        built: &CompiledBuiltOperators,
    ) -> R<CompiledJoinInputs<'a>> {
        let records = &root.completed.root.records;
        let record = &operator.record;
        let uses = items(record.get("inputs")?)?
            .iter()
            .map(|a| at(records, a))
            .collect::<R<Vec<_>>>()?;
        use pietto_project_core::_project::project_current_joins::compiled_join_input_properties;
        for u in &uses {
            built_at(built, u.get("producer")?)?;
        }
        let producer = |address: &Address| {
            built
                .get(address)
                .map(|operator| operator.properties.relational.clone())
                .ok_or(KEY_ERROR)
        };
        let parents = uses
            .iter()
            .map(|u| compiled_join_input_properties(plain, &u.address, &producer))
            .collect::<R<Vec<_>>>()?;
        let [left, right] =
            <[Props; 2]>::try_from(parents).map_err(|_| SchemaError::Python("ValueError"))?;
        let mut matched = Vec::new();
        for (side, incoming) in [&left, &right].into_iter().enumerate() {
            let name = if side == 0 { "left" } else { "right" };
            let mut positions = Vec::new();
            for a in items(record.get("equalities")?)? {
                let read = at(records, at(records, a)?.get(name)?)?;
                positions.push(at(records, read.get("port")?)?.get("ordinal")?.clone());
            }
            matched.push(matched_classes(incoming, &positions));
        }
        let left_keys = _actual_key_signatures(&left).map_err(py)?;
        // The right input's keys bound the right side, as `key_matches` reaches
        // them (PL.61 (1)).
        let right_keys = _actual_key_signatures(&right).map_err(py)?;
        let mut forward =
            !matched[1].is_empty() && right_keys.iter().any(|k| subset(&k.0, &matched[1]));
        let mut reverse =
            !matched[0].is_empty() && left_keys.iter().any(|k| subset(&k.0, &matched[0]));
        use pietto_project_base::_project::project_compiled_schema::is_join_law;
        if is_join_law(record.get("law")?) {
            use pietto_project_base::_project::project_compiled_schema::predicate_equalities;
            reverse = !matched[0].is_empty()
                && left_keys.iter().any(|k| same_set(&k.0, &matched[0]))
                && reverse;
            // Modern key bounds come only from the ON's positive equalities, written
            // by hand or in a mandatory predicate call's body. Keep these separate
            // from the retained legacy equalities.
            let mut predicate_positions: [Vec<Value>; 2] = [Vec::new(), Vec::new()];
            for equality in predicate_equalities(plain, record)? {
                let operands = items(equality.get("operands")?)?;
                let [first, second] = operands else {
                    return Err(SchemaError::Python("ValueError"));
                };
                for (lhs, rhs) in [(first, second), (second, first)] {
                    let (Some(l), Some(r)) = (lhs.address(), rhs.address()) else {
                        return Err(SchemaError::Python("AttributeError"));
                    };
                    if l.kind == "read"
                        && r.kind == "read"
                        && *at(records, lhs)?.get("use")? == Value::Address(uses[0].address.clone())
                        && *at(records, rhs)?.get("use")? == Value::Address(uses[1].address.clone())
                    {
                        for (side, read) in [lhs, rhs].into_iter().enumerate() {
                            let ordinal = at(records, at(records, read)?.get("port")?)?
                                .get("ordinal")?
                                .clone();
                            if !predicate_positions[side].contains(&ordinal) {
                                predicate_positions[side].push(ordinal);
                            }
                        }
                    }
                }
            }
            let predicate_left = matched_classes(&left, &predicate_positions[0]);
            let predicate_right = matched_classes(&right, &predicate_positions[1]);
            forward |= !predicate_right.is_empty()
                && right_keys.iter().any(|k| subset(&k.0, &predicate_right));
            reverse |= !predicate_left.is_empty()
                && left_keys.iter().any(|k| subset(&k.0, &predicate_left));
            forward |= right.grain.state == ProjectGrainBasisState::Global;
            reverse |= left.grain.state == ProjectGrainBasisState::Global;
        }
        let right_matched = matched.pop().expect("two sides");
        let left_matched = matched.pop().expect("two sides");
        Ok(CompiledJoinInputs {
            uses,
            left,
            right,
            matched: (left_matched, right_matched),
            forward,
            reverse,
        })
    }

    /// py: `_project/project_query_block_ir_verification.py:5792`
    pub fn compiled_join_property_signatures(
        root: &CompiledQueryBlockIR,
        plain: &Records,
        operator: &CompiledIROperator,
        built: &CompiledBuiltOperators,
    ) -> R<(Vec<_KeySignature>, Vec<_FDSignature>)> {
        let CompiledJoinInputs {
            left,
            right,
            forward,
            reverse,
            ..
        } = _compiled_join_inputs(root, plain, operator, built)?;
        let actual = &operator.properties.relational;
        let kind = operator.record.get("kind")?;
        let is = |names: &[&str]| names.iter().any(|name| is_str(kind, name));
        let left_only = is(&["semi", "anti"]);
        let offset = left.value_classes.len() as i64;
        let mut classes = _class_signatures(&left);
        if !left_only {
            let shift = left.fields.len() as i64;
            classes.extend(
                _class_signatures(&right)
                    .into_iter()
                    .map(|c| c.into_iter().map(|i| i + shift).collect::<Vec<_>>()),
            );
        }
        need(
            _class_signatures(actual) == classes,
            "PROPERTY_JOIN_CLASSES",
        )?;
        let (left_null, right_null) = (is(&["right", "full"]), is(&["left", "full"]));
        let mapped_keys =
            |parent: &Props, shift: i64, weaken: bool| -> R<Vec<(Vec<i64>, Strength, bool)>> {
                let mut result = Vec::new();
                let signatures = _actual_key_signatures(parent).map_err(py)?;
                if signatures.len() != parent.keys.len() {
                    return Err(SchemaError::Python("ValueError"));
                }
                for (key, (positions, strength)) in parent.keys.iter().zip(signatures) {
                    // Independently: a NULL-extended side's key over no column holds
                    // for its matched rows only and does not transfer.
                    if weaken && positions.is_empty() {
                        continue;
                    }
                    // In output order, as a JOIN images an input's key.
                    let mut image: Vec<i64> = positions.iter().map(|i| i + shift).collect();
                    image.sort_unstable();
                    let strength = if weaken {
                        Strength::Lax
                    } else if non_null(actual, &image)? {
                        Strength::Strict
                    } else {
                        strength
                    };
                    result.push((image, strength, key.alternative));
                }
                Ok(result)
            };
        let left_keys = mapped_keys(&left, 0, left_null)?;
        let right_keys = if left_only {
            Vec::new()
        } else {
            mapped_keys(&right, offset, right_null)?
        };
        let mut candidates: Vec<_KeySignature> = if left_only || forward {
            left_keys.iter().map(|k| (k.0.clone(), k.1)).collect()
        } else {
            Vec::new()
        };
        if !left_only && reverse {
            candidates.extend(right_keys.iter().map(|k| (k.0.clone(), k.1)));
        }
        if !left_only {
            // Which keys are alternatives, a choice among true keys that no proof
            // rests on, the inputs' keys say; past the budgets only the others pair,
            // and then only the first of them, a strict one before any other.
            use pietto_project_core::_project::project_ir_relational_properties as limits;
            let mut sides = [&left_keys, &right_keys].map(|keys| keys.iter().collect::<Vec<_>>());
            if sides[0].len() * sides[1].len() > limits::JOIN_ALTERNATIVE_PAIRS {
                sides.iter_mut().for_each(|keys| keys.retain(|key| !key.2));
            }
            if sides[0].len() * sides[1].len() > limits::JOIN_KEY_PAIRS {
                for keys in &mut sides {
                    let strict = keys.iter().position(|key| key.1 == Strength::Strict);
                    *keys = vec![keys[strict.unwrap_or(0)]];
                }
            }
            for lhs in &sides[0] {
                for rhs in &sides[1] {
                    let determinants: Vec<i64> = (0..classes.len() as i64)
                        .filter(|i| lhs.0.contains(i) || rhs.0.contains(i))
                        .collect();
                    let strict = (lhs.1 == Strength::Strict && rhs.1 == Strength::Strict)
                        || non_null(actual, &determinants)?;
                    candidates.push((
                        determinants,
                        if strict {
                            Strength::Strict
                        } else {
                            Strength::Lax
                        },
                    ));
                }
            }
        }
        let keys = _frontier_key_signatures(&candidates);
        let mut fds: Vec<_FDSignature> = Vec::new();
        if actual.fd_index_deferred() {
            return Ok((keys, fds));
        }
        // A side's keys end where the JOIN may repeat its rows or NULL-extends them.
        let left_ends = left_null || !(left_only || forward);
        let mut sides = vec![(&left, 0, left_null, left_ends)];
        if !left_only {
            sides.push((&right, offset, right_null, right_null || !reverse));
        }
        for (parent, shift, weaken, ends) in sides {
            let mut stated = _actual_fd_signatures(parent).map_err(py)?;
            if ends {
                let keys = _actual_key_signatures(parent).map_err(py)?;
                let width = parent.value_classes.len();
                stated = _with_ended_key_fd_signatures(stated, &keys, width, true);
            }
            for (determinants, dependent, strength) in stated {
                if weaken && determinants.is_empty() {
                    continue;
                }
                let strength =
                    if weaken && (is(&["right", "full"]) || !non_null(parent, &determinants)?) {
                        Strength::Lax
                    } else {
                        strength
                    };
                // In output order, as a JOIN images an input's FD.
                let sorted = |items: &[i64]| {
                    let mut items: Vec<i64> = items.iter().map(|i| i + shift).collect();
                    items.sort_unstable();
                    items
                };
                fds.push((sorted(&determinants), sorted(&dependent), strength));
            }
        }
        let fds = _with_key_fd_signatures(fds, &keys, classes.len());
        Ok((keys, fds))
    }

    /// py: `_project/project_query_block_ir_verification.py:5891`
    pub fn verify_compiled_join_grain(
        root: &CompiledQueryBlockIR,
        plain: &Records,
        operator: &CompiledIROperator,
        built: &CompiledBuiltOperators,
    ) -> R<()> {
        let refs = &root.references;
        let record = &operator.record;
        let CompiledJoinInputs {
            uses,
            left,
            right,
            forward,
            reverse,
            ..
        } = _compiled_join_inputs(root, plain, operator, built)?;
        let actual = &operator.properties.relational.grain;
        let kind = record.get("kind")?;
        let is = |names: &[&str]| names.iter().any(|name| is_str(kind, name));
        let left_only = is(&["semi", "anti"]);
        let named_left = uses[0]
            .get("producer")?
            .address()
            .ok_or(SchemaError::Python("AttributeError"))?
            .kind
            != "join";
        let left_nulling: Vec<Arc<CompiledIRReference>> = if is(&["right", "full"]) {
            vec![operator.r#ref.clone()]
        } else {
            Vec::new()
        };
        let right_nulling: Vec<Arc<CompiledIRReference>> = if is(&["left", "full"]) {
            vec![operator.r#ref.clone()]
        } else {
            Vec::new()
        };
        let expected_count = left.grain.factors.len()
            + if left_only {
                0
            } else {
                right.grain.factors.len()
            };
        need(
            actual.factors.len() == expected_count,
            "PROPERTY_JOIN_FACTORS",
        )?;
        // `images[side][old] = new`, keyed by identity equality.
        let mut images: [Vec<(ProjectGrainFactorIdentity, ProjectGrainFactorIdentity)>; 2] =
            [Vec::new(), Vec::new()];
        let mut position = 0;
        for (side, parent) in [&left, &right].into_iter().enumerate() {
            if side == 1 && left_only {
                continue;
            }
            for old_factor in &parent.grain.factors {
                let old_identity = &old_factor.identity;
                let new_identity = &actual.factors[position].identity;
                position += 1;
                let ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(new) = new_identity
                else {
                    return need(false, "PROPERTY_JOIN_FACTOR_TYPE");
                };
                let old = compiled_identity(old_identity)?;
                let old_join = old.base.is_some();
                let reuse = side == 0 && old_join && !named_left && left_nulling.is_empty();
                if reuse {
                    need(Arc::ptr_eq(new, old), "PROPERTY_JOIN_FACTOR_REUSE")?;
                } else {
                    let keep_intro =
                        side == 0 && old_join && !left_nulling.is_empty() && !named_left;
                    let introduction = if keep_intro {
                        old.introduction_use.clone()
                    } else {
                        Some(refs.get(&uses[side].address).ok_or(KEY_ERROR)?.clone())
                    };
                    let nulling: Vec<Arc<CompiledIRReference>> = if side == 0 {
                        if keep_intro {
                            old.nulling_joins
                                .iter()
                                .chain(&left_nulling)
                                .cloned()
                                .collect()
                        } else {
                            left_nulling.clone()
                        }
                    } else {
                        right_nulling.clone()
                    };
                    let source = old_join.then(|| old.clone());
                    let base = if old_join {
                        old.base.clone()
                    } else {
                        Some(old.clone())
                    };
                    need(
                        same_option(&new.base, &base)
                            && same_option(&new.introduction_use, &introduction)
                            && same_refs(&new.nulling_joins, &nulling)
                            && same_option(&new.source_factor, &source),
                        "PROPERTY_JOIN_FACTOR_IMAGE",
                    )?;
                }
                match images[side].iter_mut().find(|(key, _)| key == old_identity) {
                    Some(entry) => entry.1 = new_identity.clone(),
                    None => images[side].push((old_identity.clone(), new_identity.clone())),
                }
            }
        }
        let image =
            |side: usize, factor: &ProjectGrainFactorIdentity| -> R<ProjectGrainFactorIdentity> {
                images[side]
                    .iter()
                    .find(|(key, _)| key == factor)
                    .map(|(_, value)| value.clone())
                    .ok_or(KEY_ERROR)
            };
        let images_of = |side: usize,
                         factors: &[ProjectGrainFactorIdentity]|
         -> R<Vec<ProjectGrainFactorIdentity>> {
            factors.iter().map(|f| image(side, f)).collect()
        };
        let left_active = images_of(0, &left.grain.active)?;
        let right_active = if left_only {
            Vec::new()
        } else {
            images_of(1, &right.grain.active)?
        };
        need(
            actual
                .active
                .iter()
                .eq(left_active.iter().chain(&right_active)),
            "PROPERTY_JOIN_ACTIVE",
        )?;
        let mut edges = Vec::new();
        for (side, parent) in [&left, &right].into_iter().enumerate() {
            if side == 1 && left_only {
                continue;
            }
            for d in &parent.grain.dependencies {
                edges.push((
                    images_of(side, &d.determinants)?,
                    images_of(side, &d.dependents)?,
                ));
            }
        }
        let source_active = &left_active;
        // No left-to-right edge when the JOIN NULL-extends its left side.
        if !left_only
            && forward
            && left_nulling.is_empty()
            && !source_active.is_empty()
            && !right_active.is_empty()
        {
            edges.push((source_active.clone(), right_active.clone()));
        }
        if !left_only
            && reverse
            && right_nulling.is_empty()
            && !right_active.is_empty()
            && !source_active.is_empty()
        {
            edges.push((right_active.clone(), source_active.clone()));
        }
        if !reverse && right_nulling.is_empty() && !right_active.is_empty() {
            use pietto_project_core::_project::project_current_joins::compiled_local_reverse_sources;
            let producer = |address: &Address| {
                built
                    .get(address)
                    .map(|operator| operator.properties.relational.clone())
                    .ok_or(KEY_ERROR)
            };
            for (source, _) in
                compiled_local_reverse_sources(plain, record, &left, &producer, refs)?
            {
                if !source.is_empty() {
                    edges.push((right_active.clone(), images_of(0, &source)?));
                }
            }
        }
        need(
            actual
                .dependencies
                .iter()
                .map(|d| (d.determinants.clone(), d.dependents.clone()))
                .eq(edges),
            "PROPERTY_JOIN_DEPENDENCIES",
        )?;
        use ProjectGrainBasisState as G;
        let expected_state = if left_only {
            left.grain.state
        } else if left.grain.state == G::Unknown || right.grain.state == G::Unknown {
            G::Unknown
        } else if !actual.active.is_empty() {
            G::Factorized
        } else if is(&["full"]) {
            G::Unknown
        } else {
            G::Global
        };
        need(actual.state == expected_state, "PROPERTY_JOIN_GRAIN")
    }
}
pub use compiled::{
    _compiled_join_inputs, _verify_compiled_query_block_ir, compiled_join_property_signatures,
    verify_compiled_join_grain, verify_compiled_property_laws, verify_compiled_query_block_ir,
};
