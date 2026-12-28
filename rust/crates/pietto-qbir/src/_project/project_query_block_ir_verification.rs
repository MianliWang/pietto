//! Mirror of `pietto._project.project_query_block_ir_verification` (`src/pietto/_project/project_query_block_ir_verification.py`, 6006 lines; Pietto 191f0eed).
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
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

pietto_project_core::project_str_enum! {
    /// py: `_project/project_query_block_ir_verification.py:221`
    ProjectIRQueryBlockVerificationStatus {
        /// `VERIFIED`
        Verified = "verified",
        /// `INVALID`
        Invalid = "invalid",
    }
}

pietto_project_core::project_str_enum! {
    /// py: `_project/project_query_block_ir_verification.py:226`
    indexed ProjectIRQueryBlockVerificationIssueKind {
        /// `ROOT_CONTINUITY`
        RootContinuity = "root_continuity",
        /// `ALLOCATION`
        Allocation = "allocation",
        /// `LEDGER`
        Ledger = "ledger",
        /// `EXPRESSION_BLOCK_USE`
        ExpressionBlockUse = "expression_block_use",
        /// `CAPTURE_USE`
        CaptureUse = "capture_use",
        /// `ACTIVE_ROOT`
        ActiveRoot = "active_root",
        /// `HISTORICAL_REUSE`
        HistoricalReuse = "historical_reuse",
        /// `JOIN_REUSE`
        JoinReuse = "join_reuse",
        /// `OPERATOR_SEQUENCE`
        OperatorSequence = "operator_sequence",
        /// `SEMANTIC_EVIDENCE`
        SemanticEvidence = "semantic_evidence",
        /// `STRUCTURAL_ENDPOINT`
        StructuralEndpoint = "structural_endpoint",
        /// `ROW_SHAPE`
        RowShape = "row_shape",
        /// `PROPERTIES`
        Properties = "properties",
        /// `GRAIN_ORIGIN`
        GrainOrigin = "grain_origin",
        /// `COMBINED_ACTUAL_USE_CYCLE`
        CombinedActualUseCycle = "combined_actual_use_cycle",
        /// `CURRENT_JOIN_COMPOSITION_UNSUPPORTED`
        CurrentJoinCompositionUnsupported = "current_join_composition_unsupported",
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
pyvalue::identity_eq!(ProjectIRQueryBlockVerificationResult);
impl ProjectIRQueryBlockVerificationResult {
    /// py: line 280
    pub fn __post_init__(&self) -> Result<(), PyError> {
        use crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry as E;
        if self
            .issues
            .windows(2)
            .any(|pair| pair[0].kind.index() >= pair[1].kind.index())
        {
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
                if group.is_empty() || nested.contains(&group[0]) {
                    return Ok(None);
                }
                let position = signatures
                    .iter()
                    .position(|signature| signature == group)
                    .ok_or_else(|| value_error("tuple.index(x): x not in tuple"))?;
                Ok(Some(position as i64))
            })
            .collect::<Result<_, PyError>>()?;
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

mod joins;
pub use joins::{
    _check_current_aggregate_result, _check_current_candidates, _check_current_join_properties,
    _check_current_protections, _check_current_readiness, _current_comparison_valid,
    _current_determination_valid, _current_factor_set_valid, _current_orphan_dependencies,
    _verify_composed_joins, _verify_current_proofs,
};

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

pietto_project_core::project_str_enum! {
    /// py: `_project/project_query_block_ir_verification.py:4132`
    ProjectIRQueryBlockAnalysisKind {
        /// `COMBINED_REVERSE_USE_INDEX`
        CombinedReverseUseIndex = "combined_reverse_use_index",
        /// `COMBINED_TOPOLOGICAL_ORDER`
        CombinedTopologicalOrder = "combined_topological_order",
        /// `COMBINED_REACHABILITY`
        CombinedReachability = "combined_reachability",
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
pyvalue::identity_eq!(ProjectIRQueryBlockReverseUseEntry);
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
pyvalue::identity_eq!(ProjectIRQueryBlockAnalysisBundle);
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

pietto_project_core::project_str_enum! {
    /// py: `_project/project_query_block_ir_verification.py:4262`
    ProjectIRQueryBlockOverlayRequirement {
        /// `PRESERVED`
        Preserved = "preserved",
        /// `REBUILD_REQUIRED`
        RebuildRequired = "rebuild_required",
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

mod inputs;
pub use inputs::{
    _authored_int, _unnest_root_valid, _verify_set_operations, _verify_single_match_retention,
    _verify_values, _zero_input_root_valid, GENERATE_SERIES, GENERATE_SERIES_ROWS,
    table_function_facts,
};

mod compiled;
pub use compiled::{
    _compiled_join_inputs, _verify_compiled_query_block_ir, compiled_join_property_signatures,
    verify_compiled_join_grain, verify_compiled_property_laws, verify_compiled_query_block_ir,
};
