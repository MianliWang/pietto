//! Mirror of `pietto._project.project_query_block_ir_inspection` (`src/pietto/_project/project_query_block_ir_inspection.py`, 4767 lines; Pietto 191f0eed).
//!
//! Rust shape (RS-6 notes):
//! - The inspection holds `_runtime_sections(root)` as a [`_RuntimeSections`] (reached through
//!   `Deref`, so `inspection.operators` reads as in Python) beside the bundle's authorities. It is
//!   built only by [`_derive_project_query_block_ir_inspection`], so Python's
//!   `ProjectIRQueryBlockInspection.__post_init__` (every section `is` the recomputed one, the
//!   summary equals the recomputed one, the authority chain is the bundle's) holds by
//!   construction; so do the summary's `__post_init__` (exact scope, non-negative counts) and
//!   `_same_objects`. They are not repeated.
//! - `ProjectIRQueryBlockInspectionProduct.__post_init__` is [`ProjectIRQueryBlockInspectionProduct::new`].
//! - Python's `TypeError`/`ValueError` are `Err(PyError)`; functions that read the AST take
//!   `ast: &Ast` last (the core convention).
//! - The four unions are this crate's existing unions of the same members.
#![allow(clippy::too_many_arguments, clippy::type_complexity)] // Python signatures kept (RS-6)

use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Definition, Expr, LiteralValue, NodeId};
use pietto_ast::codec::encode_document;
use pietto_observe::_project::project_query_block_ir_pure_boundary::{
    PROJECT_FLAT_RELATIONAL_IR_INSPECTION_FORMAT, PROJECT_QUERY_BLOCK_IR_INSPECTION_FORMAT,
    PROJECT_QUERY_BLOCK_IR_PURE_ABSENT, ProjectQueryBlockIRPortableRef,
    ProjectQueryBlockIRPortableRefDomain, ProjectQueryBlockIRPureDocument,
    ProjectQueryBlockIRPureField, ProjectQueryBlockIRPureRecord, ProjectQueryBlockIRPureStatus,
    ProjectQueryBlockIRPureValue, ProjectQueryBlockIRRecordKind,
    evaluate_project_query_block_ir_document, project_query_block_ir_pure_boolean,
    project_query_block_ir_pure_enumeration, project_query_block_ir_pure_enumerations,
    project_query_block_ir_pure_integer, project_query_block_ir_pure_integers,
    project_query_block_ir_pure_ref, project_query_block_ir_pure_refs,
    project_query_block_ir_pure_text, project_query_block_ir_pure_texts,
};
use pietto_project_core::_project::existence_values::ProjectAnyValue;
use pietto_project_core::_project::model::{
    ProjectDeclarationOccurrenceIdentity, ProjectModuleRowFieldIdentity,
    ProjectNominalDeclarationIdentity,
};
use pietto_project_core::_project::module_catalog::{ProjectDeclarationOccurrence, occ_def_raw};
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::project_completion::{
    ProjectCompletion, ProjectCompletionDependency,
};
use pietto_project_core::_project::project_current_join_inputs::ProjectCurrentInputAuthority;
use pietto_project_core::_project::project_final_outputs::{
    ProjectCompletedOutputSource, ProjectConcreteEffectiveOutputEntry, ProjectDistinct,
    ProjectDistinctOrderProof, ProjectEffectiveOutputCompletion,
    ProjectEffectiveOutputCompletionEntry, ProjectFinalOutputRoot, ProjectRetainedTarget,
};
use pietto_project_core::_project::project_grain::{
    ProjectBaseGrainFactorIdentity, ProjectGrainDependencyFact, ProjectGrainDomainFactor,
    ProjectGrainFactorIdentity,
};
use pietto_project_core::_project::project_ir::{
    _declaration_identity, ProjectIRInputSlotOccurrence, ProjectIRInputSlotRef,
    ProjectIROutputValueOccurrence, ProjectIROutputValueRef, ProjectIRPlanNodeOccurrence,
    ProjectIRPlanNodeRef, ProjectIRSnapshotScope, ProjectIRUseRef,
};
use pietto_project_core::_project::project_ir_composition::ProjectIRProjectPlan;
use pietto_project_core::_project::project_ir_joins::ProjectIRJoinRegionStage;
use pietto_project_core::_project::project_ir_relational_properties::{
    ProjectIROutputCandidateKey, ProjectIROutputDeterminationResult,
    ProjectIROutputDeterminationStatus, ProjectIROutputFDIndex, ProjectIROutputFieldOccurrence,
    ProjectIROutputRelationalProperties, ProjectIROutputValueClass, ProjectIROutputValueFD,
    ProjectIRRelationalRowOutput,
};
use pietto_project_core::_project::project_ir_verification::ProjectIRReachabilityEntry;
use pietto_project_core::_project::project_join_conditions::{
    ProjectJoinCondition, ProjectJoinConditionEquality, ProjectJoinConditionKeyMatch,
};
use pietto_project_core::_project::project_multifact::ProjectMultiFactAnalysis;
use pietto_project_core::_project::project_phase62_verification::ProjectPhase62VerificationResult;
use pietto_project_core::_project::project_relationship_predicates::ProjectRelationshipPredicateExpression;
use pietto_project_core::_project::project_row_equivalence::{
    ProjectRowEquivalenceField, selected_field,
};
use pietto_project_core::_project::project_set_operations::ProjectSetOperandUse;
use pietto_project_core::_project::project_single_match::ProjectSingleMatchRoot;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_project_core::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput as Selected;
use pietto_semantic::semantic::existence_generators::{AnyUseInfo, AnyValueInfo};
use pietto_semantic::semantic::model::RelationshipCallInfo;
use pyvalue::PyError;
use pyvalue::json;
use pyvalue::json_read::{self, Hooks};

use crate::_project::project_query_block_ir::{
    _same_objects, _semantic_entry_identities, ProjectIRActiveRowOutput,
    ProjectIRCompletedQueryBlockOutput, ProjectIRCompletedSetOperationOutput,
    ProjectIRQueryBlockEntry, ProjectIRQueryBlockOperatorEvidence, ProjectIRQueryBlockOperatorKind,
    ProjectIRQueryBlockOperatorOccurrence, ProjectIRQueryBlockOutputEffect,
    ProjectIRQueryBlockRelationInputEdge, ProjectIRQueryBlockRelationOrdering,
    ProjectIRQueryBlockResultProperties, ProjectIRQueryBlockRowField, ProjectIRQueryBlockRowOutput,
    ProjectIRQueryBlockScalarOutput, ProjectIRQueryBlockSnapshot, ProjectIRQueryBlockTerminal,
    ProjectIRQueryBlockTerminalBlocker, ProjectIRQueryBlockTerminalReason,
    ProjectIRQueryBlockWindowEvidence, ProjectIRQueryBlockWindowHiddenEvidence,
    ProjectIRQueryBlockWindowPolicy, ProjectIRReboundExistingOutput,
    ProjectIRReusedEffectiveOutput, ProjectIRSingleMatchProofImage, ProjectIRSingleMatchRetention,
    extension_as,
};
use crate::_project::project_query_block_ir_algebra::ProjectIRComposedJoin;
use crate::_project::project_query_block_ir_verification::{
    _combined_parts, ProjectIRQueryBlockAnalysisBundle, ProjectIRQueryBlockCombinedUse,
    ProjectIRQueryBlockReverseUseEntry, ProjectIRQueryBlockVerificationResult,
    ProjectIRQueryBlockVerificationStatus,
};
use crate::py::{
    ProjectDistinctGrainOriginOrProjectSetGrainOrigin as SemanticOrigin,
    ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671 as GrainOrigin,
    PyId, type_error, value_error, zip_strict,
};

type R<T> = Result<T, PyError>;
type Value = ProjectQueryBlockIRPureValue;
type PortableRef = ProjectQueryBlockIRPortableRef;
type Domain = ProjectQueryBlockIRPortableRefDomain;
type Kind = ProjectQueryBlockIRRecordKind;
/// The document's record list (`list[ProjectQueryBlockIRPureRecord]`).
pub type Records = Vec<ProjectQueryBlockIRPureRecord>;

/// py: `_project/project_query_block_ir_inspection.py:182`
#[derive(Clone, PartialEq, Eq)]
pub enum ProjectIRQueryBlockInspectionOperator {
    ProjectIRLogicalOperatorOccurrence(
        Arc<
            pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorOccurrence,
        >,
    ),
    ProjectIRQueryBlockOperatorOccurrence(Arc<ProjectIRQueryBlockOperatorOccurrence>),
}
impl PyId for ProjectIRQueryBlockInspectionOperator {
    fn py_id(&self) -> usize {
        match self {
            Self::ProjectIRLogicalOperatorOccurrence(o) => o.py_id(),
            Self::ProjectIRQueryBlockOperatorOccurrence(o) => o.py_id(),
        }
    }
}
impl ProjectIRQueryBlockInspectionOperator {
    /// `operator.node`.
    pub fn node(&self) -> &Arc<ProjectIRPlanNodeOccurrence> {
        match self {
            Self::ProjectIRLogicalOperatorOccurrence(o) => &o.node,
            Self::ProjectIRQueryBlockOperatorOccurrence(o) => &o.node,
        }
    }
    /// `operator.kind.value`.
    pub fn kind_value(&self) -> &'static str {
        match self {
            Self::ProjectIRLogicalOperatorOccurrence(o) => o.kind.value(),
            Self::ProjectIRQueryBlockOperatorOccurrence(o) => match &o.kind {
                ProjectIRQueryBlockOperatorKind::ProjectIRLogicalOperatorKind(k) => k.value(),
                ProjectIRQueryBlockOperatorKind::ProjectIRQueryBlockOperatorExtensionKind(k) => {
                    k.value()
                }
            },
        }
    }
    /// `type(operator.evidence).__name__`.
    pub fn evidence_name(&self) -> &'static str {
        use ProjectIRQueryBlockOperatorEvidence as E;
        match self {
            Self::ProjectIRLogicalOperatorOccurrence(_) => "ProjectModuleRelationSemanticFacts",
            Self::ProjectIRQueryBlockOperatorOccurrence(o) => match &o.evidence {
                E::ProjectConcreteJoinedRowFilter(_) => "ProjectConcreteJoinedRowFilter",
                E::ProjectConcreteJoinedAggregation(_) => "ProjectConcreteJoinedAggregation",
                E::ProjectJoinedSatisfyingAnalysis(_) => "ProjectJoinedSatisfyingAnalysis",
                E::ProjectIRQueryBlockWindowEvidence(_) => "ProjectIRQueryBlockWindowEvidence",
                E::ProjectConcreteJoinedQualify(_) => "ProjectConcreteJoinedQualify",
                E::ProjectConcreteNoJoinReplay(_) => "ProjectConcreteNoJoinReplay",
                E::ProjectCompletedEffectiveOutput(_) => "ProjectCompletedEffectiveOutput",
                E::ProjectRelationOrdering(_) => "ProjectRelationOrdering",
                E::ProjectRelationLimit(_) => "ProjectRelationLimit",
                E::ProjectIRDistinctComparison(_) => "ProjectIRDistinctComparison",
                E::ProjectCompletedSetOutput(_) => "ProjectCompletedSetOutput",
                E::ProjectCompletedValuesOutput(_) => "ProjectCompletedValuesOutput",
            },
        }
    }
    /// `operator.evidence` when the operator is a query-block window operator.
    pub fn window(&self) -> Option<&Arc<ProjectIRQueryBlockWindowEvidence>> {
        match self {
            Self::ProjectIRQueryBlockOperatorOccurrence(o) => match &o.evidence {
                ProjectIRQueryBlockOperatorEvidence::ProjectIRQueryBlockWindowEvidence(w) => {
                    Some(w)
                }
                _ => None,
            },
            Self::ProjectIRLogicalOperatorOccurrence(_) => None,
        }
    }
}

/// py: `_project/project_query_block_ir_inspection.py:185`
pub type ProjectIRQueryBlockInspectionUse = ProjectIRQueryBlockCombinedUse;

/// py: `_project/project_query_block_ir_inspection.py:191`
pub type ProjectIRQueryBlockInspectionActiveOutput = ProjectIRActiveRowOutput;

/// py: `_project/project_query_block_ir_inspection.py:194`
pub type ProjectIRQueryBlockInspectionEffect = ProjectIRQueryBlockOutputEffect;

/// py: `_project/project_query_block_ir_inspection.py:200`
#[derive(Debug, Clone)]
pub struct ProjectIRQueryBlockInspectionSummary {
    pub scope: Arc<ProjectIRSnapshotScope>,
    pub owner_count: i64,
    pub entry_count: i64,
    pub terminal_count: i64,
    pub node_count: i64,
    pub output_count: i64,
    pub input_slot_count: i64,
    pub use_count: i64,
    pub operator_count: i64,
    pub row_field_count: i64,
    pub relational_property_count: i64,
    pub grain_origin_count: i64,
    pub analysis_entry_count: i64,
}
impl PartialEq for ProjectIRQueryBlockInspectionSummary {
    /// `scope` is `compare=False`.
    fn eq(&self, other: &Self) -> bool {
        (
            self.owner_count,
            self.entry_count,
            self.terminal_count,
            self.node_count,
            self.output_count,
            self.input_slot_count,
            self.use_count,
            self.operator_count,
            self.row_field_count,
            self.relational_property_count,
            self.grain_origin_count,
            self.analysis_entry_count,
        ) == (
            other.owner_count,
            other.entry_count,
            other.terminal_count,
            other.node_count,
            other.output_count,
            other.input_slot_count,
            other.use_count,
            other.operator_count,
            other.row_field_count,
            other.relational_property_count,
            other.grain_origin_count,
            other.analysis_entry_count,
        )
    }
}
impl Eq for ProjectIRQueryBlockInspectionSummary {}

/// The sections `_runtime_sections` computes (py: line 582), in its key order.
#[derive(Clone)]
pub struct _RuntimeSections {
    pub owners: Vec<Arc<ProjectDeclarationOccurrence>>,
    pub requirements: Vec<Arc<ProjectIRSingleMatchRetention>>,
    pub existence_uses: Vec<Arc<AnyUseInfo>>,
    pub scalar_existence_uses: Vec<Arc<AnyValueInfo>>,
    pub scalar_existence_values: Vec<Arc<ProjectAnyValue>>,
    pub predicate_expressions: Vec<Arc<ProjectRelationshipPredicateExpression>>,
    pub predicate_calls: Vec<Arc<RelationshipCallInfo>>,
    pub predicate_equalities: Vec<Arc<ProjectJoinConditionEquality>>,
    pub predicate_key_matches: Vec<Arc<ProjectJoinConditionKeyMatch>>,
    pub diagnostics: Vec<Arc<pietto_diag::errors::Diagnostic>>,
    pub dependencies: Vec<Arc<ProjectCompletionDependency>>,
    pub schedule: Vec<Arc<ProjectDeclarationOccurrence>>,
    pub entries: Vec<ProjectIRQueryBlockEntry>,
    pub reused_entries: Vec<Arc<ProjectIRReusedEffectiveOutput>>,
    pub rebound_entries: Vec<Arc<ProjectIRReboundExistingOutput>>,
    pub completed_entries: Vec<Arc<ProjectIRCompletedQueryBlockOutput>>,
    pub set_entries: Vec<Arc<ProjectIRCompletedSetOperationOutput>>,
    pub terminals: Vec<Arc<ProjectIRQueryBlockTerminal>>,
    pub terminal_blockers: Vec<ProjectIRQueryBlockTerminalBlocker>,
    pub active_outputs: Vec<ProjectIRQueryBlockInspectionActiveOutput>,
    pub active_properties: Vec<Arc<ProjectIRQueryBlockResultProperties>>,
    pub combined_nodes: Vec<Arc<ProjectIRPlanNodeOccurrence>>,
    pub combined_outputs: Vec<Arc<ProjectIROutputValueOccurrence>>,
    pub combined_input_slots: Vec<Arc<ProjectIRInputSlotOccurrence>>,
    pub combined_uses: Vec<ProjectIRQueryBlockInspectionUse>,
    pub slice14_nodes: Vec<Arc<ProjectIRPlanNodeOccurrence>>,
    pub slice14_outputs: Vec<Arc<ProjectIROutputValueOccurrence>>,
    pub slice14_input_slots: Vec<Arc<ProjectIRInputSlotOccurrence>>,
    pub slice14_uses: Vec<ProjectIRQueryBlockInspectionUse>,
    pub algebra_joins: Vec<Arc<ProjectIRComposedJoin>>,
    pub operators: Vec<ProjectIRQueryBlockInspectionOperator>,
    pub relation_inputs: Vec<Arc<ProjectIRQueryBlockRelationInputEdge>>,
    pub query_block_row_outputs: Vec<Arc<ProjectIRQueryBlockRowOutput>>,
    pub query_block_scalar_outputs: Vec<Arc<ProjectIRQueryBlockScalarOutput>>,
    pub query_block_row_fields: Vec<Arc<ProjectIRQueryBlockRowField>>,
    pub final_field_identities: Vec<Arc<ProjectModuleRowFieldIdentity>>,
    pub result_properties: Vec<Arc<ProjectIRQueryBlockResultProperties>>,
    pub relational_properties: Vec<Arc<ProjectIROutputRelationalProperties>>,
    pub relational_fields: Vec<Arc<ProjectIROutputFieldOccurrence>>,
    pub value_classes: Vec<Arc<ProjectIROutputValueClass>>,
    pub candidate_keys: Vec<Arc<ProjectIROutputCandidateKey>>,
    pub value_fds: Vec<Arc<ProjectIROutputValueFD>>,
    pub fd_indexes: Vec<Arc<ProjectIROutputFDIndex>>,
    pub grain_origins: Vec<GrainOrigin>,
    pub grain_factors: Vec<Arc<ProjectGrainDomainFactor>>,
    pub grain_dependencies: Vec<Arc<ProjectGrainDependencyFact>>,
    pub window_evidence: Vec<Arc<ProjectIRQueryBlockWindowEvidence>>,
    pub window_policies: Vec<Arc<ProjectIRQueryBlockWindowPolicy>>,
    pub selected_window_scalars: Vec<Arc<ProjectIRQueryBlockScalarOutput>>,
    pub hidden_window_evidence: Vec<ProjectIRQueryBlockWindowHiddenEvidence>,
    pub effect_evidence: Vec<ProjectIRQueryBlockInspectionEffect>,
}

/// py: `_project/project_query_block_ir_inspection.py:237`
pub struct ProjectIRQueryBlockInspection {
    pub analysis_bundle: Arc<ProjectIRQueryBlockAnalysisBundle>,
    pub summary: Arc<ProjectIRQueryBlockInspectionSummary>,
    pub verification: Arc<ProjectIRQueryBlockVerificationResult>,
    pub root: Arc<ProjectIRQueryBlockSnapshot>,
    pub completed: Arc<ProjectConcreteCompletedSemanticResult>,
    pub project_completion: Arc<ProjectCompletion>,
    pub effective_output_completion: Arc<ProjectEffectiveOutputCompletion>,
    pub phase62_verification: Arc<ProjectPhase62VerificationResult>,
    pub phase62_root: Arc<ProjectMultiFactAnalysis>,
    pub base_plan: Arc<ProjectIRProjectPlan>,
    pub join_stage: Arc<ProjectIRJoinRegionStage>,
    pub sections: _RuntimeSections,
    pub combined_reverse_uses: Vec<Arc<ProjectIRQueryBlockReverseUseEntry>>,
    pub combined_topological_order: Vec<Arc<ProjectIRPlanNodeOccurrence>>,
    pub combined_reachability: Vec<Arc<ProjectIRReachabilityEntry>>,
}
impl std::ops::Deref for ProjectIRQueryBlockInspection {
    type Target = _RuntimeSections;
    fn deref(&self) -> &_RuntimeSections {
        &self.sections
    }
}
impl PartialEq for ProjectIRQueryBlockInspection {
    /// Python identity (`eq=False`).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectIRQueryBlockInspection {}
impl ProjectIRQueryBlockInspection {
    /// py: line 318 (`_derive_project_query_block_ir_inspection` builds every field from the
    /// bundle by these rules, so only a forged copy can fail them).
    pub fn __post_init__(&self) -> R<()> {
        let bundle = &self.analysis_bundle;
        let root = bundle.root();
        let completed = &root.completed;
        if bundle.verification.status != ProjectIRQueryBlockVerificationStatus::Verified
            || !bundle.verification.issues.is_empty()
            || !Arc::ptr_eq(&self.verification, &bundle.verification)
            || !Arc::ptr_eq(&self.root, &root)
            || !Arc::ptr_eq(&self.completed, completed)
            || !Arc::ptr_eq(&self.project_completion, &completed.completion)
            || !Arc::ptr_eq(
                &self.effective_output_completion,
                &completed.effective_outputs,
            )
            || !Arc::ptr_eq(&self.phase62_verification, &completed.verification)
            || !Arc::ptr_eq(&self.phase62_root, &completed.verification.root)
            || !Arc::ptr_eq(&self.base_plan, &root.base_plan)
            || !Arc::ptr_eq(&self.join_stage, &root.join_stage)
            || !_same_objects(&self.combined_reverse_uses, &bundle.combined_reverse_uses)
            || !_same_objects(
                &self.combined_topological_order,
                &bundle.combined_topological_order,
            )
            || !_same_objects(&self.combined_reachability, &bundle.combined_reachability)
        {
            return Err(value_error(
                "Query-block inspection requires one exact VERIFIED analysis bundle.",
            ));
        }
        let expected = _runtime_sections(&root)?;
        macro_rules! sections {
            ($($name:ident),+ $(,)?) => {$(
                if !_same_objects(&self.sections.$name, &expected.$name) {
                    return Err(value_error(concat!(
                        "Query-block inspection sections must retain exact canonical objects: ",
                        stringify!($name),
                        "."
                    )));
                }
            )+};
        }
        sections!(
            owners,
            requirements,
            existence_uses,
            scalar_existence_uses,
            scalar_existence_values,
            predicate_expressions,
            predicate_calls,
            predicate_equalities,
            predicate_key_matches,
            diagnostics,
            dependencies,
            schedule,
            entries,
            reused_entries,
            rebound_entries,
            completed_entries,
            set_entries,
            terminals,
        );
        if self.terminal_blockers.len() != expected.terminal_blockers.len()
            || !(self.terminal_blockers.iter())
                .zip(&expected.terminal_blockers)
                .all(|(a, b)| _same_blocker(a, b))
        {
            return Err(value_error(
                "Query-block inspection sections must retain exact canonical objects: \
                 terminal_blockers.",
            ));
        }
        sections!(
            active_outputs,
            active_properties,
            combined_nodes,
            combined_outputs,
            combined_input_slots,
            combined_uses,
            slice14_nodes,
            slice14_outputs,
            slice14_input_slots,
            slice14_uses,
            algebra_joins,
            operators,
            relation_inputs,
            query_block_row_outputs,
            query_block_scalar_outputs,
            query_block_row_fields,
            final_field_identities,
            result_properties,
            relational_properties,
            relational_fields,
            value_classes,
            candidate_keys,
            value_fds,
            fd_indexes,
            grain_origins,
            grain_factors,
            grain_dependencies,
            window_evidence,
            window_policies,
            selected_window_scalars,
            hidden_window_evidence,
            effect_evidence,
        );
        let expected_summary = _inspection_summary(bundle, &expected);
        if *self.summary != *expected_summary
            || !Arc::ptr_eq(&self.summary.scope, &expected_summary.scope)
        {
            return Err(value_error(
                "Query-block inspection summary lost exact authority.",
            ));
        }
        Ok(())
    }
}

/// py: `_project/project_query_block_ir_inspection.py:362`
pub struct ProjectIRQueryBlockInspectionProduct {
    pub inspection: Arc<ProjectIRQueryBlockInspection>,
    pub document: Arc<ProjectQueryBlockIRPureDocument>,
    pub canonical_bytes: Vec<u8>,
}
impl ProjectIRQueryBlockInspectionProduct {
    /// py: line 367 (`__post_init__` derives `document` and `canonical_bytes`).
    pub fn new(inspection: Arc<ProjectIRQueryBlockInspection>, ast: &Ast) -> R<Arc<Self>> {
        let document = _project_query_block_ir_document(&inspection, ast)?;
        let outcome = evaluate_project_query_block_ir_document(&document);
        match outcome.canonical_bytes {
            Some(canonical_bytes) if outcome.status == ProjectQueryBlockIRPureStatus::Ok => {
                Ok(Arc::new(Self {
                    inspection,
                    document: Arc::new(document),
                    canonical_bytes,
                }))
            }
            _ => Err(value_error(format!(
                "Authority-derived query-block inspection must evaluate exactly: {} at {}:{}.",
                outcome.status.value(),
                py_optional(outcome.record_position),
                py_optional(outcome.field_position),
            ))),
        }
    }
}

/// `a is b` of two terminal blockers: a tuple blocker is the terminal's own tuple in Python, so
/// its items compare by identity.
fn _same_blocker(
    a: &ProjectIRQueryBlockTerminalBlocker,
    b: &ProjectIRQueryBlockTerminalBlocker,
) -> bool {
    use ProjectIRQueryBlockTerminalBlocker as B;
    match (a, b) {
        (B::SemanticEntry(a), B::SemanticEntry(b)) => a.py_id() == b.py_id(),
        (B::Terminal(a), B::Terminal(b)) => Arc::ptr_eq(a, b),
        (B::Terminals(a), B::Terminals(b)) => _same_objects(a, b),
        (B::SingleMatches(a), B::SingleMatches(b)) => _same_objects(a, b),
        (B::RowCompatibility(a), B::RowCompatibility(b)) => Arc::ptr_eq(a, b),
        (B::JoinRegions(a), B::JoinRegions(b)) => _same_objects(a, b),
        (B::JoinInputUses(a), B::JoinInputUses(b)) => _same_objects(a, b),
        _ => false,
    }
}

/// `f"{value}"` of an `int | None`.
fn py_optional(value: Option<usize>) -> String {
    value.map_or_else(|| "None".to_owned(), |v| v.to_string())
}

/// py: `_project/project_query_block_ir_inspection.py:391`
pub fn _entry_result_properties(
    entry: &ProjectIRQueryBlockEntry,
) -> R<Vec<Arc<ProjectIRQueryBlockResultProperties>>> {
    use ProjectIRQueryBlockEntry as E;
    Ok(match entry {
        E::ProjectIRReusedEffectiveOutput(e) => vec![e.active_properties.clone()],
        E::ProjectIRReboundExistingOutput(e) => e.row_properties.clone(),
        E::ProjectIRCompletedQueryBlockOutput(e) => e
            .join_properties
            .iter()
            .chain(&e.row_properties)
            .cloned()
            .collect(),
        E::ProjectIRCompletedSetOperationOutput(e) => vec![e.active_properties.clone()],
        E::ProjectIRQueryBlockTerminal(_) => Vec::new(),
        E::ProjectIRCompletedValuesOutput(_) => {
            return Err(type_error(
                "Query-block inspection encountered an unknown entry.",
            ));
        }
    })
}

/// py: `_project/project_query_block_ir_inspection.py:407`
pub fn _entry_operators(
    entry: &ProjectIRQueryBlockEntry,
) -> Vec<ProjectIRQueryBlockInspectionOperator> {
    use ProjectIRQueryBlockEntry as E;
    use ProjectIRQueryBlockInspectionOperator as O;
    match entry {
        E::ProjectIRReboundExistingOutput(e) => e
            .rebuilt_fragment
            .logical_stage
            .operators
            .iter()
            .map(|o| O::ProjectIRLogicalOperatorOccurrence(o.clone()))
            .collect(),
        E::ProjectIRCompletedQueryBlockOutput(e) => e
            .operators
            .iter()
            .map(|o| O::ProjectIRQueryBlockOperatorOccurrence(o.clone()))
            .collect(),
        E::ProjectIRCompletedSetOperationOutput(e) => {
            vec![O::ProjectIRQueryBlockOperatorOccurrence(e.operator.clone())]
        }
        _ => Vec::new(),
    }
}

/// py: `_project/project_query_block_ir_inspection.py:422`
pub fn _entry_effects(
    entry: &ProjectIRQueryBlockEntry,
) -> R<Vec<ProjectIRQueryBlockInspectionEffect>> {
    if let ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) = entry {
        return Ok(e
            .join_properties
            .iter()
            .map(|p| p.effect.clone())
            .chain(e.effects.iter().map(|x| {
                ProjectIRQueryBlockOutputEffect::ProjectIRQueryBlockEffectEvidence(x.clone())
            }))
            .collect());
    }
    Ok(_entry_result_properties(entry)?
        .iter()
        .map(|p| p.effect.clone())
        .collect())
}

/// py: `_project/project_query_block_ir_inspection.py:436`
pub fn _entry_relation_inputs(
    entry: &ProjectIRQueryBlockEntry,
) -> Vec<Arc<ProjectIRQueryBlockRelationInputEdge>> {
    match entry {
        ProjectIRQueryBlockEntry::ProjectIRReboundExistingOutput(e) => {
            vec![e.relation_input.clone()]
        }
        ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => {
            e.relation_input.iter().cloned().collect()
        }
        _ => Vec::new(),
    }
}

/// py: `_project/project_query_block_ir_inspection.py:446`
pub fn _entry_active_roots(
    entry: &ProjectIRQueryBlockEntry,
) -> Vec<(
    ProjectIRQueryBlockInspectionActiveOutput,
    Arc<ProjectIRQueryBlockResultProperties>,
)> {
    use ProjectIRActiveRowOutput as A;
    use ProjectIRQueryBlockEntry as E;
    match entry {
        E::ProjectIRReusedEffectiveOutput(e) => {
            vec![(
                A::ProjectIRRelationRowOutput(e.active_output.clone()),
                e.active_properties.clone(),
            )]
        }
        E::ProjectIRReboundExistingOutput(e) => {
            vec![(
                A::ProjectIRRelationRowOutput(e.active_output.clone()),
                e.active_properties.clone(),
            )]
        }
        E::ProjectIRCompletedQueryBlockOutput(e) => {
            vec![(
                A::ProjectIRQueryBlockRowOutput(e.active_output.clone()),
                e.active_properties.clone(),
            )]
        }
        E::ProjectIRCompletedSetOperationOutput(e) => {
            vec![(
                A::ProjectIRQueryBlockRowOutput(e.active_output.clone()),
                e.active_properties.clone(),
            )]
        }
        _ => Vec::new(),
    }
}

/// `any(owner.identity.module_path == module.path and owner.definition is use.owner ...)`.
fn _owned_any(
    root: &ProjectIRQueryBlockSnapshot,
    module_path: &pyvalue::PyStr,
    owner: pietto_ast::ast_nodes::NodeId,
) -> bool {
    root.owners
        .iter()
        .any(|o| o.identity.module_path == *module_path && occ_def_raw(&o.definition) == owner)
}

/// py: `_project/project_query_block_ir_inspection.py:467`
pub fn _existence_uses(root: &ProjectIRQueryBlockSnapshot) -> Vec<Arc<AnyUseInfo>> {
    root.completed
        .semantic_result
        .modules
        .iter()
        .filter_map(|module| module.parsed_input.as_ref().map(|parsed| (module, parsed)))
        .flat_map(|(module, parsed)| {
            parsed
                .existence_generators
                .iter()
                .filter(|u| _owned_any(root, &module.path, u.owner.raw()))
                .cloned()
                .collect::<Vec<_>>()
        })
        .collect()
}

/// py: `_project/project_query_block_ir_inspection.py:481`
pub fn _scalar_existence_uses(root: &ProjectIRQueryBlockSnapshot) -> Vec<Arc<AnyValueInfo>> {
    root.completed
        .semantic_result
        .modules
        .iter()
        .filter_map(|module| module.parsed_input.as_ref().map(|parsed| (module, parsed)))
        .flat_map(|(module, parsed)| {
            parsed
                .existence_values
                .iter()
                .filter(|u| _owned_any(root, &module.path, u.owner.raw()))
                .cloned()
                .collect::<Vec<_>>()
        })
        .collect()
}

/// py: `_project/project_query_block_ir_inspection.py:496`
pub fn _scalar_existence_values(
    root: &ProjectIRQueryBlockSnapshot,
) -> R<Vec<Arc<ProjectAnyValue>>> {
    let mut candidates: Vec<Arc<ProjectAnyValue>> = Vec::new();
    let mut retain = |roots: &[Arc<ProjectAnyValue>]| {
        let mut pending: Vec<Arc<ProjectAnyValue>> = roots.iter().rev().cloned().collect();
        while let Some(value) = pending.pop() {
            if !candidates
                .iter()
                .any(|previous| Arc::ptr_eq(previous, &value))
            {
                pending.extend(value.nested.iter().rev().cloned());
                candidates.push(value);
            }
        }
    };
    for entry in &root.entries {
        let ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
            continue;
        };
        if let Some(prefix) = &entry.join_prefix {
            for joined in &prefix.joins {
                retain(&joined.condition.environment.existence_values);
            }
        }
        for operator in &entry.operators {
            if let ProjectIRQueryBlockOperatorEvidence::ProjectConcreteJoinedRowFilter(evidence) =
                &operator.evidence
            {
                for value in &evidence.joined_semantics.namespaces.values {
                    retain(&value.existence_values);
                }
                if let Some(analysis) = &evidence.expression_analysis {
                    retain(&analysis.existence_values);
                }
            }
        }
        let semantic = &entry.semantic_entry;
        if let ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(replay) = &semantic.root {
            retain(&replay.let_scope.existence_values);
            if let Some(analysis) = &replay.r#where.expression_analysis {
                retain(&analysis.existence_values);
            }
        }
        for selected in &semantic.fields {
            match &selected.source {
                ProjectCompletedOutputSource::ProjectConcreteJoinedNamespaceExpression(s) => {
                    retain(&s.existence_values)
                }
                ProjectCompletedOutputSource::ProjectNoJoinScalarExpression(s) => {
                    retain(&s.existence_values)
                }
                _ => {}
            }
        }
    }
    let uses = _scalar_existence_uses(root);
    let result: Vec<_> = uses
        .iter()
        .flat_map(|u| {
            candidates
                .iter()
                .filter(|value| Arc::ptr_eq(&value.input.binding.origin, u))
                .cloned()
                .collect::<Vec<_>>()
        })
        .collect();
    if result.len() != candidates.len() {
        return Err(value_error(
            "Scalar ANY inspection lost canonical source occurrence authority.",
        ));
    }
    Ok(result)
}

/// py: `_project/project_query_block_ir_inspection.py:543`
pub fn _recorded_predicate(
    predicate: Option<&Arc<ProjectRelationshipPredicateExpression>>,
) -> bool {
    predicate.is_some_and(|p| !p.calls.is_empty() || !p.any_bindings.is_empty())
}

/// py: `_project/project_query_block_ir_inspection.py:549`
pub fn _inspected_condition(condition: &ProjectJoinCondition) -> bool {
    _recorded_predicate(condition.environment.predicate_expression.as_ref())
        || !condition.mandatory_equalities.is_empty()
}

/// py: `_project/project_query_block_ir_inspection.py:557`
pub fn _predicate_expressions(
    root: &ProjectIRQueryBlockSnapshot,
) -> R<Vec<Arc<ProjectRelationshipPredicateExpression>>> {
    use pietto_project_core::py::ProjectJoinConditionSetOrProjectJoinConditionCompletion as J;
    let joined = match &root.completed.roots.join_conditions {
        J::ProjectJoinConditionSet(set) => &set.predicate_expressions,
        J::ProjectJoinConditionCompletion(completion) => {
            &completion.historical.predicate_expressions
        }
    };
    let replayed = root
        .completed
        .effective_outputs
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ProjectEffectiveOutputCompletionEntry::ProjectCompletedEffectiveOutput(entry) => {
                match &entry.root {
                    ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(replay) => {
                        Some(&replay.predicate_expressions)
                    }
                    _ => None,
                }
            }
            _ => None,
        })
        .flatten();
    let all: Vec<_> = joined.iter().chain(replayed).collect();
    let result: Vec<_> = root
        .owners
        .iter()
        .flat_map(|owner| {
            all.iter()
                .filter(|value| {
                    Arc::ptr_eq(&value.owner, owner) && _recorded_predicate(Some(value))
                })
                .map(|value| Arc::clone(value))
                .collect::<Vec<_>>()
        })
        .collect();
    let distinct: std::collections::HashSet<_> = result
        .iter()
        .map(|value| (value.owner.py_id(), value.context))
        .collect();
    if distinct.len() != result.len() {
        return Err(value_error(
            "Predicate inspection requires one canonical record per context.",
        ));
    }
    Ok(result)
}

/// py: `_project/project_query_block_ir_inspection.py:582`
pub fn _runtime_sections(root: &Arc<ProjectIRQueryBlockSnapshot>) -> R<_RuntimeSections> {
    use ProjectIRQueryBlockEntry as E;
    let entries = root.entries.clone();
    let reused = entries
        .iter()
        .filter_map(|e| match e {
            E::ProjectIRReusedEffectiveOutput(e) => Some(e.clone()),
            _ => None,
        })
        .collect();
    let rebound = entries
        .iter()
        .filter_map(|e| match e {
            E::ProjectIRReboundExistingOutput(e) => Some(e.clone()),
            _ => None,
        })
        .collect();
    let completed: Vec<_> = entries
        .iter()
        .filter_map(|e| match e {
            E::ProjectIRCompletedQueryBlockOutput(e) => Some(e.clone()),
            _ => None,
        })
        .collect();
    let terminals: Vec<_> = entries
        .iter()
        .filter_map(|e| match e {
            E::ProjectIRQueryBlockTerminal(e) => Some(e.clone()),
            _ => None,
        })
        .collect();
    let active_pairs: Vec<_> = entries.iter().flat_map(_entry_active_roots).collect();
    let mut result_properties = Vec::new();
    for entry in &entries {
        result_properties.extend(_entry_result_properties(entry)?);
    }
    let relational: Vec<_> = result_properties
        .iter()
        .map(|p| p.relational.clone())
        .collect();
    let operators: Vec<_> = entries.iter().flat_map(_entry_operators).collect();
    let windows: Vec<_> = operators
        .iter()
        .filter_map(|o| o.window().cloned())
        .collect();
    let row_outputs: Vec<_> = entries
        .iter()
        .flat_map(|entry| match entry {
            E::ProjectIRCompletedQueryBlockOutput(e) => e.row_outputs.clone(),
            E::ProjectIRCompletedSetOperationOutput(e) => vec![e.active_output.clone()],
            _ => Vec::new(),
        })
        .collect();
    let scalar_outputs: Vec<_> = completed
        .iter()
        .flat_map(|e| e.scalar_outputs.iter().cloned())
        .collect();
    let predicates = _predicate_expressions(root)?;
    let mut joins: Vec<_> = completed
        .iter()
        .filter_map(|e| e.join_prefix.as_ref())
        .flat_map(|prefix| prefix.joins.iter().cloned())
        .collect();
    joins.sort_by_key(|joined| joined.node.r#ref.position);
    let conditions: Vec<_> = joins
        .iter()
        .map(|joined| joined.condition.clone())
        .filter(|condition| _inspected_condition(condition))
        .collect();
    let base = &root.base_plan.structural_stage;
    let (combined_nodes, combined_outputs, combined_uses) = _combined_parts(root);
    let slice14_uses: Vec<_> = root.structural.uses.iter().map(combined_use).collect();
    let mut effect_evidence = Vec::new();
    for entry in &entries {
        effect_evidence.extend(_entry_effects(entry)?);
    }
    Ok(_RuntimeSections {
        owners: root.owners.clone(),
        requirements: root.requirements.clone(),
        existence_uses: _existence_uses(root),
        scalar_existence_uses: _scalar_existence_uses(root),
        scalar_existence_values: _scalar_existence_values(root)?,
        predicate_calls: predicates
            .iter()
            .flat_map(|p| p.calls.iter().cloned())
            .collect(),
        predicate_expressions: predicates,
        predicate_equalities: conditions
            .iter()
            .flat_map(|c| c.mandatory_equalities.iter().cloned())
            .collect(),
        predicate_key_matches: conditions
            .iter()
            .flat_map(|c| c.key_matches.iter().cloned())
            .collect(),
        diagnostics: root.completed.diagnostics.clone(),
        dependencies: root.dependencies.clone(),
        schedule: root.schedule.clone(),
        reused_entries: reused,
        rebound_entries: rebound,
        set_entries: entries
            .iter()
            .filter_map(|e| match e {
                E::ProjectIRCompletedSetOperationOutput(e) => Some(e.clone()),
                _ => None,
            })
            .collect(),
        terminal_blockers: terminals.iter().map(|t| t.blocker.clone()).collect(),
        terminals,
        active_outputs: active_pairs.iter().map(|pair| pair.0.clone()).collect(),
        active_properties: active_pairs.iter().map(|pair| pair.1.clone()).collect(),
        combined_nodes,
        combined_outputs,
        combined_input_slots: base
            .input_slots
            .iter()
            .chain(&root.structural.input_slots)
            .cloned()
            .collect(),
        combined_uses,
        slice14_nodes: root.structural.nodes.clone(),
        slice14_outputs: root.structural.outputs.clone(),
        slice14_input_slots: root.structural.input_slots.clone(),
        slice14_uses,
        algebra_joins: completed
            .iter()
            .filter_map(|e| e.join_prefix.as_ref())
            .flat_map(|prefix| prefix.joins.iter().cloned())
            .collect(),
        operators,
        relation_inputs: entries.iter().flat_map(_entry_relation_inputs).collect(),
        query_block_row_fields: row_outputs
            .iter()
            .flat_map(|o| o.row_shape.fields.iter().cloned())
            .collect(),
        final_field_identities: row_outputs
            .iter()
            .flat_map(|o| {
                o.row_shape
                    .fields
                    .iter()
                    .filter_map(|f| f.final_identity.clone())
            })
            .collect(),
        query_block_row_outputs: row_outputs,
        relational_fields: relational
            .iter()
            .flat_map(|p| p.fields.iter().cloned())
            .collect(),
        value_classes: relational
            .iter()
            .flat_map(|p| p.value_classes.iter().cloned())
            .collect(),
        candidate_keys: relational
            .iter()
            .flat_map(|p| p.keys.iter().cloned())
            .collect(),
        value_fds: relational
            .iter()
            .flat_map(|p| p.fds.iter().cloned())
            .collect(),
        fd_indexes: relational.iter().map(|p| p.fd_index.clone()).collect(),
        grain_origins: root.grain_origins.origins.clone(),
        grain_factors: relational
            .iter()
            .flat_map(|p| p.grain.factors.iter().cloned())
            .collect(),
        grain_dependencies: relational
            .iter()
            .flat_map(|p| p.grain.dependencies.iter().cloned())
            .collect(),
        relational_properties: relational,
        result_properties,
        window_policies: completed
            .iter()
            .flat_map(|e| e.window_policies.iter().cloned())
            .collect(),
        selected_window_scalars: scalar_outputs
            .iter()
            .filter(|o| o.final_identity.is_none())
            .cloned()
            .collect(),
        hidden_window_evidence: windows
            .iter()
            .flat_map(|w| w.hidden.iter().cloned())
            .collect(),
        window_evidence: windows,
        query_block_scalar_outputs: scalar_outputs,
        effect_evidence,
        completed_entries: completed,
        entries,
    })
}

/// A structural-extension use as the combined-use union.
fn combined_use(
    item: &crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrenceEtc55a1aa,
) -> ProjectIRQueryBlockCombinedUse {
    use crate::py::ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrenceEtc55a1aa as U;
    use ProjectIRQueryBlockCombinedUse as C;
    match item {
        U::ProjectIRUseOccurrence(u) => C::ProjectIRUseOccurrence(u.clone()),
        U::ProjectIROperatorFlowUseOccurrence(u) => {
            C::ProjectIROperatorFlowUseOccurrence(u.clone())
        }
        U::ProjectIRJoinInputUseOccurrence(u) => C::ProjectIRJoinInputUseOccurrence(u.clone()),
        U::ProjectIRSetInputUseOccurrence(u) => C::ProjectIRSetInputUseOccurrence(u.clone()),
    }
}

/// py: `_project/project_query_block_ir_inspection.py:747`
pub fn _inspection_summary(
    bundle: &ProjectIRQueryBlockAnalysisBundle,
    sections: &_RuntimeSections,
) -> Arc<ProjectIRQueryBlockInspectionSummary> {
    let len = |n: usize| n as i64;
    Arc::new(ProjectIRQueryBlockInspectionSummary {
        scope: bundle.root().structural.starting_allocation.scope.clone(),
        owner_count: len(sections.owners.len()),
        entry_count: len(sections.entries.len()),
        terminal_count: len(sections.terminals.len()),
        node_count: len(sections.combined_nodes.len()),
        output_count: len(sections.combined_outputs.len()),
        input_slot_count: len(sections.combined_input_slots.len()),
        use_count: len(sections.combined_uses.len()),
        operator_count: len(sections.operators.len()),
        row_field_count: len(sections.query_block_row_fields.len()),
        relational_property_count: len(sections.relational_properties.len()),
        grain_origin_count: len(sections.grain_origins.len()),
        analysis_entry_count: len(bundle.combined_reverse_uses.len()
            + bundle.combined_topological_order.len()
            + bundle.combined_reachability.len()),
    })
}

/// py: `_project/project_query_block_ir_inspection.py:772`
pub fn _position<T: PyId>(values: &[T], subject: &impl PyId, label: &str) -> R<usize> {
    let id = subject.py_id();
    let mut matches = values
        .iter()
        .enumerate()
        .filter(|(_, item)| item.py_id() == id);
    match (matches.next(), matches.next()) {
        (Some((position, _)), None) => Ok(position),
        _ => Err(value_error(format!(
            "Portable projection requires one exact {label}."
        ))),
    }
}

/// py: `_project/project_query_block_ir_inspection.py:779` (positions are list indexes, so the
/// constructor's bound check always holds).
pub fn _portable_ref(domain: Domain, position: usize) -> PortableRef {
    PortableRef {
        domain,
        position: position as i128,
    }
}

/// A runtime ref (`ProjectIRPlanNodeRef | ProjectIROutputValueRef | ProjectIRInputSlotRef |
/// ProjectIRUseRef`) for [`_runtime_ref`].
pub trait RuntimeRef {
    const DOMAIN: Domain;
    fn position(&self) -> i64;
}
macro_rules! runtime_ref {
    ($($ty:ty => $domain:ident),+ $(,)?) => {$(
        impl RuntimeRef for $ty {
            const DOMAIN: Domain = Domain::$domain;
            fn position(&self) -> i64 {
                self.position
            }
        }
    )+};
}
runtime_ref! {
    ProjectIRPlanNodeRef => PlanNode,
    ProjectIROutputValueRef => OutputValue,
    ProjectIRInputSlotRef => InputSlot,
    ProjectIRUseRef => Use,
}

/// py: `_project/project_query_block_ir_inspection.py:786` (the exact ref type is the Rust type).
pub fn _runtime_ref<T: RuntimeRef>(value: &T) -> PortableRef {
    PortableRef {
        domain: T::DOMAIN,
        position: i128::from(value.position()),
    }
}

/// `project_query_block_ir_pure_ref(_runtime_ref(value))`.
fn rt<T: RuntimeRef>(value: &T) -> Value {
    project_query_block_ir_pure_ref(_runtime_ref(value))
}

/// py: `_project/project_query_block_ir_inspection.py:800`
pub fn _optional_ref(value: Option<PortableRef>) -> Value {
    value.map_or(
        PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
        project_query_block_ir_pure_ref,
    )
}

/// py: `_project/project_query_block_ir_inspection.py:810`
pub fn _optional_enumeration(value: Option<&str>) -> Value {
    value.map_or(PROJECT_QUERY_BLOCK_IR_PURE_ABSENT, enumeration)
}

/// py: `_project/project_query_block_ir_inspection.py:818`
pub fn _optional_integer(value: Option<i64>) -> Value {
    value.map_or(PROJECT_QUERY_BLOCK_IR_PURE_ABSENT, integer)
}

fn text(value: impl Into<pyvalue::PyStr>) -> Value {
    project_query_block_ir_pure_text(value.into())
}
fn enumeration(value: &str) -> Value {
    project_query_block_ir_pure_enumeration(value.into())
}
fn integer(value: impl Into<i128>) -> Value {
    project_query_block_ir_pure_integer(value.into())
}
fn index(value: usize) -> Value {
    project_query_block_ir_pure_integer(value as i128)
}
fn refs(values: Vec<PortableRef>) -> Value {
    project_query_block_ir_pure_refs(values)
}
fn one(value: PortableRef) -> Value {
    project_query_block_ir_pure_ref(value)
}

/// py: `_project/project_query_block_ir_inspection.py:826`
pub fn _record(records: &mut Records, kind: Kind, fields: Vec<(&str, Value)>) {
    records.push(ProjectQueryBlockIRPureRecord {
        kind,
        fields: fields
            .into_iter()
            .map(|(key, value)| ProjectQueryBlockIRPureField {
                key: key.into(),
                value,
            })
            .collect(),
    });
}

/// py: `_project/project_query_block_ir_inspection.py:842`
pub fn _owner_ref(
    inspection: &ProjectIRQueryBlockInspection,
    owner: &Arc<ProjectDeclarationOccurrence>,
) -> R<PortableRef> {
    Ok(_portable_ref(
        Domain::OwnerEntry,
        _position(&inspection.owners, owner, "owner")?,
    ))
}

/// py: `_project/project_query_block_ir_inspection.py:852`
pub fn _owner_identity_ref(
    inspection: &ProjectIRQueryBlockInspection,
    identity: &ProjectDeclarationOccurrenceIdentity,
) -> R<PortableRef> {
    let matches: Vec<_> = inspection
        .owners
        .iter()
        .filter(|owner| *_declaration_identity(owner) == *identity)
        .collect();
    if matches.len() != 1 {
        return Err(value_error(
            "Portable field identity requires one exact owner.",
        ));
    }
    _owner_ref(inspection, matches[0])
}

/// py: `_project/project_query_block_ir_inspection.py:864`
pub fn _operator_ref(
    inspection: &ProjectIRQueryBlockInspection,
    operator: &ProjectIRQueryBlockInspectionOperator,
) -> R<PortableRef> {
    Ok(_portable_ref(
        Domain::Operator,
        _position(&inspection.operators, operator, "operator")?,
    ))
}

/// py: `_project/project_query_block_ir_inspection.py:878`
pub fn _result_property_ref(
    inspection: &ProjectIRQueryBlockInspection,
    properties: &Arc<ProjectIRQueryBlockResultProperties>,
) -> R<PortableRef> {
    Ok(_portable_ref(
        Domain::RelationalProperty,
        _position(
            &inspection.result_properties,
            properties,
            "result properties",
        )?,
    ))
}

/// py: `_project/project_query_block_ir_inspection.py:892` (`getattr(properties.relational,
/// attribute)` is `local`).
pub fn _local_ref<T: PyId>(
    inspection: &ProjectIRQueryBlockInspection,
    properties: &Arc<ProjectIRQueryBlockResultProperties>,
    subject: &impl PyId,
    domain: Domain,
    local: impl Fn(&ProjectIROutputRelationalProperties) -> &[T],
    label: &str,
) -> R<PortableRef> {
    let property_position = _position(
        &inspection.result_properties,
        properties,
        "result properties",
    )?;
    let local_position = _position(local(&properties.relational), subject, label)?;
    let preceding: usize = inspection.result_properties[..property_position]
        .iter()
        .map(|item| local(&item.relational).len())
        .sum();
    Ok(_portable_ref(domain, preceding + local_position))
}

/// py: `_project/project_query_block_ir_inspection.py:915`
pub fn _field_ref(
    inspection: &ProjectIRQueryBlockInspection,
    properties: &Arc<ProjectIRQueryBlockResultProperties>,
    field: &Arc<ProjectIROutputFieldOccurrence>,
) -> R<PortableRef> {
    _local_ref(
        inspection,
        properties,
        field,
        Domain::RowField,
        |r| &r.fields,
        "relational field",
    )
}

/// py: `_project/project_query_block_ir_inspection.py:930`
pub fn _class_ref(
    inspection: &ProjectIRQueryBlockInspection,
    properties: &Arc<ProjectIRQueryBlockResultProperties>,
    value_class: &Arc<ProjectIROutputValueClass>,
) -> R<PortableRef> {
    _local_ref(
        inspection,
        properties,
        value_class,
        Domain::ValueClass,
        |r| &r.value_classes,
        "value class",
    )
}

/// py: `_project/project_query_block_ir_inspection.py:945`
pub fn _key_ref(
    inspection: &ProjectIRQueryBlockInspection,
    properties: &Arc<ProjectIRQueryBlockResultProperties>,
    key: &Arc<ProjectIROutputCandidateKey>,
) -> R<PortableRef> {
    _local_ref(
        inspection,
        properties,
        key,
        Domain::CandidateKey,
        |r| &r.keys,
        "candidate key",
    )
}

/// py: `_project/project_query_block_ir_inspection.py:960`
pub fn _fd_ref(
    inspection: &ProjectIRQueryBlockInspection,
    properties: &Arc<ProjectIRQueryBlockResultProperties>,
    fd: &Arc<ProjectIROutputValueFD>,
) -> R<PortableRef> {
    _local_ref(
        inspection,
        properties,
        fd,
        Domain::ValueFd,
        |r| &r.fds,
        "value FD",
    )
}

/// py: `_project/project_query_block_ir_inspection.py:975`
pub fn _factor_ref(
    inspection: &ProjectIRQueryBlockInspection,
    properties: &Arc<ProjectIRQueryBlockResultProperties>,
    factor: &Arc<ProjectGrainDomainFactor>,
) -> R<PortableRef> {
    _local_ref(
        inspection,
        properties,
        factor,
        Domain::GrainFactor,
        |r| &r.grain.factors,
        "grain factor",
    )
}

/// py: `_project/project_query_block_ir_inspection.py:1000`
pub fn _factor_identity_refs(
    inspection: &ProjectIRQueryBlockInspection,
    properties: &Arc<ProjectIRQueryBlockResultProperties>,
    identities: &[ProjectGrainFactorIdentity],
) -> R<Vec<PortableRef>> {
    identities
        .iter()
        .map(|identity| {
            let matches: Vec<_> = properties
                .relational
                .grain
                .factors
                .iter()
                .filter(|factor| factor.identity.py_id() == identity.py_id())
                .collect();
            if matches.len() != 1 {
                return Err(value_error(
                    "Portable grain dependency lost one exact factor.",
                ));
            }
            _factor_ref(inspection, properties, matches[0])
        })
        .collect()
}

/// py: `_project/project_query_block_ir_inspection.py:1018`
pub fn _entry_for_properties(
    inspection: &ProjectIRQueryBlockInspection,
    properties: &Arc<ProjectIRQueryBlockResultProperties>,
) -> R<ProjectIRQueryBlockEntry> {
    let mut matches = Vec::new();
    for entry in &inspection.entries {
        if _entry_result_properties(entry)?
            .iter()
            .any(|c| Arc::ptr_eq(c, properties))
        {
            matches.push(entry);
        }
    }
    if matches.len() != 1 {
        return Err(value_error(
            "Portable result properties require one exact entry.",
        ));
    }
    Ok(matches[0].clone())
}

/// py: `_project/project_query_block_ir_inspection.py:1032`
pub fn _entry_for_operator(
    inspection: &ProjectIRQueryBlockInspection,
    operator: &ProjectIRQueryBlockInspectionOperator,
) -> R<ProjectIRQueryBlockEntry> {
    let matches: Vec<_> = inspection
        .entries
        .iter()
        .filter(|entry| {
            _entry_operators(entry)
                .iter()
                .any(|c| c.py_id() == operator.py_id())
        })
        .collect();
    if matches.len() != 1 {
        return Err(value_error("Portable operator requires one exact entry."));
    }
    Ok(matches[0].clone())
}

/// `properties.output.occurrence`.
fn properties_occurrence(
    properties: &ProjectIRQueryBlockResultProperties,
) -> Arc<ProjectIROutputValueOccurrence> {
    crate::_project::project_query_block_ir::row_output_occurrence(&properties.output())
        .expect("AttributeError: result properties output has no occurrence")
}

/// py: `_project/project_query_block_ir_inspection.py:1046`
pub fn _entry_for_output(
    inspection: &ProjectIRQueryBlockInspection,
    output: &Arc<ProjectIROutputValueOccurrence>,
) -> R<Option<ProjectIRQueryBlockEntry>> {
    let mut matches = Vec::new();
    for entry in &inspection.entries {
        let hit = _entry_result_properties(entry)?
            .iter()
            .any(|p| Arc::ptr_eq(&properties_occurrence(p), output))
            || match entry {
                ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => e
                    .scalar_outputs
                    .iter()
                    .any(|item| Arc::ptr_eq(&item.occurrence, output)),
                ProjectIRQueryBlockEntry::ProjectIRReboundExistingOutput(e) => e
                    .rebuilt_fragment
                    .structural_stage
                    .outputs
                    .iter()
                    .any(|item| Arc::ptr_eq(item, output)),
                _ => false,
            };
        if hit {
            matches.push(entry);
        }
    }
    if matches.len() > 1 {
        return Err(value_error(
            "Portable output cannot belong to multiple entries.",
        ));
    }
    Ok(matches.first().map(|e| (*e).clone()))
}

/// py: `_project/project_query_block_ir_inspection.py:1074`
pub fn _entry_for_use(
    inspection: &ProjectIRQueryBlockInspection,
    r#use: &ProjectIRQueryBlockInspectionUse,
) -> R<Option<ProjectIRQueryBlockEntry>> {
    let id = r#use.py_id();
    let matches: Vec<_> = inspection
        .entries
        .iter()
        .filter(|entry| {
            _entry_relation_inputs(entry)
                .iter()
                .any(|edge| edge.r#use.py_id() == id)
                || match entry {
                    ProjectIRQueryBlockEntry::ProjectIRReboundExistingOutput(e) => e
                        .rebuilt_fragment
                        .structural_stage
                        .uses
                        .iter()
                        .any(|c| c.py_id() == id),
                    ProjectIRQueryBlockEntry::ProjectIRCompletedSetOperationOutput(e) => {
                        e.uses().iter().any(|c| c.py_id() == id)
                    }
                    ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => {
                        e.uses.iter().any(|c| c.py_id() == id)
                            || e.join_prefix
                                .as_ref()
                                .is_some_and(|p| p.uses().iter().any(|c| c.py_id() == id))
                    }
                    _ => false,
                }
        })
        .collect();
    if matches.len() > 1 {
        return Err(value_error(
            "Portable use cannot belong to multiple entries.",
        ));
    }
    Ok(matches.first().map(|e| (*e).clone()))
}

/// py: `_project/project_query_block_ir_inspection.py:1107`
pub fn _owner_fields(owner: &ProjectDeclarationOccurrence) -> Vec<(&'static str, Value)> {
    let identity = &owner.identity;
    vec![
        ("module_path", text(&identity.module_path)),
        ("module_position", integer(owner.module_position)),
        ("namespace", enumeration(identity.namespace.value())),
        (
            "declaration_kind",
            enumeration(identity.declaration_kind.value()),
        ),
        ("declared_name", text(&identity.declared_name)),
        ("declaration_position", integer(owner.declaration_position)),
    ]
}

/// py: `_project/project_query_block_ir_inspection.py:1133`
pub fn _entry_variant(entry: &ProjectIRQueryBlockEntry) -> R<&'static str> {
    use ProjectIRQueryBlockEntry as E;
    Ok(match entry {
        E::ProjectIRReusedEffectiveOutput(_) => "reused",
        E::ProjectIRReboundExistingOutput(_) => "rebound",
        E::ProjectIRCompletedQueryBlockOutput(_) => "completed",
        E::ProjectIRCompletedSetOperationOutput(_) => "set",
        E::ProjectIRQueryBlockTerminal(_) => "terminal",
        E::ProjectIRCompletedValuesOutput(_) => {
            return Err(type_error(
                "Portable projection encountered an unknown entry.",
            ));
        }
    })
}

/// `output.occurrence` of an active output.
fn active_occurrence(
    output: &ProjectIRQueryBlockInspectionActiveOutput,
) -> &Arc<ProjectIROutputValueOccurrence> {
    match output {
        ProjectIRActiveRowOutput::ProjectIRRelationRowOutput(o) => &o.occurrence,
        ProjectIRActiveRowOutput::ProjectIRQueryBlockRowOutput(o) => &o.occurrence,
    }
}

/// py: `_project/project_query_block_ir_inspection.py:1147`
pub fn _active_values(
    inspection: &ProjectIRQueryBlockInspection,
    entry: &ProjectIRQueryBlockEntry,
) -> R<(Value, Value)> {
    let roots = _entry_active_roots(entry);
    match roots.as_slice() {
        [] => Ok((
            PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
            PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
        )),
        [(output, properties)] => Ok((
            rt(&*active_occurrence(output).r#ref),
            one(_result_property_ref(inspection, properties)?),
        )),
        _ => Err(value_error(
            "Portable entry requires one explicit active root pair.",
        )),
    }
}

/// `type(blocker).__name__` of a terminal's blocker.
fn blocker_name(blocker: &ProjectIRQueryBlockTerminalBlocker) -> &'static str {
    use ProjectIRQueryBlockTerminalBlocker as B;
    match blocker {
        B::SemanticEntry(entry) => {
            use ProjectEffectiveOutputCompletionEntry as E;
            match entry {
                E::ProjectExistingEffectiveOutput(_) => "ProjectExistingEffectiveOutput",
                E::ProjectEffectiveOutputTerminal(_) => "ProjectEffectiveOutputTerminal",
                E::ProjectCompletedEffectiveOutput(_) => "ProjectCompletedEffectiveOutput",
                E::ProjectCompletedSetOutput(_) => "ProjectCompletedSetOutput",
                E::ProjectCompletedValuesOutput(_) => "ProjectCompletedValuesOutput",
                E::ProjectEffectiveOutputCompletionTerminal(_) => {
                    "ProjectEffectiveOutputCompletionTerminal"
                }
            }
        }
        B::Terminal(_) => "ProjectIRQueryBlockTerminal",
        B::RowCompatibility(_) => "ProjectIRQueryBlockRowCompatibility",
        B::Terminals(_) | B::SingleMatches(_) | B::JoinRegions(_) | B::JoinInputUses(_) => "tuple",
    }
}

/// py: `_project/project_query_block_ir_inspection.py:1163`
pub fn _terminal_values(
    inspection: &ProjectIRQueryBlockInspection,
    entry: &ProjectIRQueryBlockEntry,
) -> R<(Value, Value, Value, Value)> {
    let ProjectIRQueryBlockEntry::ProjectIRQueryBlockTerminal(entry) = entry else {
        return Ok((
            PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
            PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
            PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
            PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
        ));
    };
    let blocker_entry: Vec<_> = match &entry.blocker {
        ProjectIRQueryBlockTerminalBlocker::Terminal(blocker) => inspection
            .terminals
            .iter()
            .filter(|candidate| Arc::ptr_eq(candidate, blocker))
            .collect(),
        _ => Vec::new(),
    };
    if blocker_entry.len() > 1 {
        return Err(value_error("Portable terminal blocker is not unique."));
    }
    // An empty tuple holds only JOIN input uses vacuously, so every tuple blocker that is empty
    // also yields no uses: the result is the same.
    let blocker_uses: Vec<PortableRef> = match &entry.blocker {
        ProjectIRQueryBlockTerminalBlocker::JoinInputUses(uses) => {
            uses.iter().map(|u| _runtime_ref(&*u.r#ref)).collect()
        }
        _ => Vec::new(),
    };
    Ok((
        enumeration(entry.reason.value()),
        enumeration(blocker_name(&entry.blocker)),
        _optional_ref(match blocker_entry.first() {
            None => None,
            Some(blocker) => Some(_owner_ref(inspection, &blocker.owner())?),
        }),
        refs(blocker_uses),
    ))
}

/// py: `_project/project_query_block_ir_inspection.py:1204`
pub fn _entry_records(inspection: &ProjectIRQueryBlockInspection, records: &mut Records) -> R<()> {
    for (position, entry) in inspection.entries.iter().enumerate() {
        let (active_output, active_property) = _active_values(inspection, entry)?;
        let relation_inputs = _entry_relation_inputs(entry);
        if relation_inputs.len() > 1 {
            return Err(value_error(
                "Portable entry cannot retain multiple relation inputs.",
            ));
        }
        let relation_input = relation_inputs.first();
        let (terminal_reason, blocker_kind, blocker_entry, blocker_uses) =
            _terminal_values(inspection, entry)?;
        let owner = entry.owner();
        let mut fields = vec![("ref", one(_portable_ref(Domain::OwnerEntry, position)))];
        fields.extend(_owner_fields(&owner));
        fields.extend([
            ("variant", enumeration(_entry_variant(entry)?)),
            ("active_output", active_output),
            ("active_property", active_property),
            (
                "relation_input_owner",
                _optional_ref(match relation_input {
                    None => None,
                    Some(edge) => Some(_owner_ref(inspection, &edge.dependency.target)?),
                }),
            ),
            (
                "relation_input_use",
                _optional_ref(relation_input.map(|edge| _runtime_ref(&*edge.r#use.r#ref))),
            ),
            (
                "compatibility",
                _optional_enumeration(relation_input.map(|edge| edge.compatibility.status.value())),
            ),
            ("terminal_reason", terminal_reason),
            ("blocker_kind", blocker_kind),
            ("blocker_entry", blocker_entry),
            ("blocker_uses", blocker_uses),
        ]);
        _record(records, Kind::OwnerEntry, fields);
    }
    for (position, entry) in inspection.entries.iter().enumerate() {
        if let Some(let_position) = entry.owner().let_position {
            _record(
                records,
                Kind::OwnerLet,
                vec![
                    ("owner", one(_portable_ref(Domain::OwnerEntry, position))),
                    ("let_position", integer(let_position)),
                ],
            );
        }
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_inspection.py:1283`
pub fn _dependency_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
) -> R<()> {
    use pietto_project_core::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Ev;
    for dependency in &inspection.dependencies {
        let evidence_kind = match &dependency.evidence {
            Ev::ProjectResolvedModuleRelationReference(_) => {
                "ProjectResolvedModuleRelationReference"
            }
            Ev::ProjectRelationBindingOccurrence(_) => "ProjectRelationBindingOccurrence",
            Ev::ProjectResolvedSetOperand(_) => "ProjectResolvedSetOperand",
        };
        _record(
            records,
            Kind::Dependency,
            vec![
                (
                    "consumer",
                    one(_owner_ref(inspection, &dependency.consumer)?),
                ),
                ("target", one(_owner_ref(inspection, &dependency.target)?)),
                ("ordinal", integer(dependency.dependency_ordinal)),
                ("evidence_kind", enumeration(evidence_kind)),
            ],
        );
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_inspection.py:1316`
pub fn _stage_for_node(
    inspection: &ProjectIRQueryBlockInspection,
    node: &Arc<ProjectIRPlanNodeOccurrence>,
) -> R<&'static str> {
    if inspection
        .base_plan
        .structural_stage
        .nodes
        .iter()
        .any(|item| Arc::ptr_eq(item, node))
    {
        return Ok("phase61");
    }
    if inspection
        .algebra_joins
        .iter()
        .any(|item| Arc::ptr_eq(&item.node, node))
    {
        return Ok("phase64");
    }
    if inspection
        .slice14_nodes
        .iter()
        .any(|item| Arc::ptr_eq(item, node))
    {
        return Ok("phase63");
    }
    Err(value_error(
        "Portable node is outside the retained root chain.",
    ))
}

/// py: `_project/project_query_block_ir_inspection.py:1329`
pub fn _properties_for_output(
    inspection: &ProjectIRQueryBlockInspection,
    output: &Arc<ProjectIROutputValueOccurrence>,
) -> R<Option<Arc<ProjectIRQueryBlockResultProperties>>> {
    let matches: Vec<_> = inspection
        .result_properties
        .iter()
        .filter(|p| Arc::ptr_eq(&properties_occurrence(p), output))
        .collect();
    if matches.len() > 1 {
        return Err(value_error(
            "Portable output has multiple result-property carriers.",
        ));
    }
    Ok(matches.first().map(|p| Arc::clone(p)))
}

/// py: `_project/project_query_block_ir_inspection.py:1343`
pub fn _scalar_for_output(
    inspection: &ProjectIRQueryBlockInspection,
    output: &Arc<ProjectIROutputValueOccurrence>,
) -> R<Option<Arc<ProjectIRQueryBlockScalarOutput>>> {
    let matches: Vec<_> = inspection
        .query_block_scalar_outputs
        .iter()
        .filter(|s| Arc::ptr_eq(&s.occurrence, output))
        .collect();
    if matches.len() > 1 {
        return Err(value_error("Portable output has multiple scalar carriers."));
    }
    Ok(matches.first().map(|s| Arc::clone(s)))
}

/// `properties.output` as a query-block row output (`type(...) is ProjectIRQueryBlockRowOutput`).
fn query_block_output(
    properties: &ProjectIRQueryBlockResultProperties,
) -> Option<Arc<ProjectIRQueryBlockRowOutput>> {
    match &properties.relational.output {
        ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(e) => {
            extension_as::<ProjectIRQueryBlockRowOutput>(e)
        }
        _ => None,
    }
}

/// py: `_project/project_query_block_ir_inspection.py:1357`
pub fn _output_kind(
    inspection: &ProjectIRQueryBlockInspection,
    output: &Arc<ProjectIROutputValueOccurrence>,
) -> R<&'static str> {
    if _scalar_for_output(inspection, output)?.is_some() {
        return Ok("query_block_scalar");
    }
    if let Some(properties) = _properties_for_output(inspection, output)? {
        return Ok(if query_block_output(&properties).is_some() {
            "query_block_row"
        } else {
            "relation_row"
        });
    }
    if inspection
        .base_plan
        .structural_stage
        .outputs
        .iter()
        .any(|item| Arc::ptr_eq(item, output))
    {
        return Ok("phase61_output");
    }
    if let Some(ProjectIRQueryBlockEntry::ProjectIRReboundExistingOutput(_)) =
        _entry_for_output(inspection, output)?
    {
        return Ok("rebound_auxiliary");
    }
    Err(value_error("Slice-14 output lost its typed carrier."))
}

/// py: `_project/project_query_block_ir_inspection.py:1377`
pub fn _scalar_field_ref(
    inspection: &ProjectIRQueryBlockInspection,
    scalar: &ProjectIRQueryBlockScalarOutput,
) -> R<PortableRef> {
    let matches: Vec<_> = inspection
        .result_properties
        .iter()
        .filter(|p| p.relational.output.py_id() == scalar.row_output.py_id())
        .collect();
    if matches.len() != 1 {
        return Err(value_error(
            "Portable scalar requires one exact row property.",
        ));
    }
    let properties = matches[0];
    let field = py_index(&properties.relational.fields, scalar.field_position);
    _field_ref(inspection, properties, field)
}

/// `values[position]` (an out-of-range index is Python's `IndexError`: a crash, not control flow).
fn py_index<T>(values: &[T], position: i64) -> &T {
    usize::try_from(position)
        .ok()
        .and_then(|p| values.get(p))
        .expect("IndexError: tuple index out of range")
}

/// py: `_project/project_query_block_ir_inspection.py:1396`
pub fn _use_kind(r#use: &ProjectIRQueryBlockInspectionUse) -> &'static str {
    use ProjectIRQueryBlockCombinedUse as U;
    match r#use {
        U::ProjectIRSetInputUseOccurrence(_) => "set_input",
        U::ProjectIRJoinInputUseOccurrence(_) => "join_input",
        U::ProjectIROperatorFlowUseOccurrence(_) => "operator_flow",
        U::ProjectIRUseOccurrence(u) => u.role.value(),
    }
}

/// py: `_project/project_query_block_ir_inspection.py:1408`
pub fn _structural_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
) -> R<()> {
    for node in &inspection.combined_nodes {
        _record(
            records,
            Kind::Node,
            vec![
                ("ref", rt(&*node.r#ref)),
                ("stage", enumeration(_stage_for_node(inspection, node)?)),
            ],
        );
    }
    for output in &inspection.combined_outputs {
        let owner = _entry_for_output(inspection, output)?;
        let scalar = _scalar_for_output(inspection, output)?;
        let kind = _output_kind(inspection, output)?;
        _record(
            records,
            Kind::Output,
            vec![
                ("ref", rt(&*output.r#ref)),
                ("producer", rt(&*output.producer.r#ref)),
                ("kind", enumeration(kind)),
                (
                    "owner",
                    _optional_ref(match owner {
                        None => None,
                        Some(owner) => Some(_owner_ref(inspection, &owner.owner())?),
                    }),
                ),
                (
                    "row_field",
                    _optional_ref(match scalar {
                        None => None,
                        Some(scalar) => Some(_scalar_field_ref(inspection, &scalar)?),
                    }),
                ),
            ],
        );
    }
    for slot in &inspection.combined_input_slots {
        _record(
            records,
            Kind::InputSlot,
            vec![
                ("ref", rt(&*slot.r#ref)),
                ("consumer", rt(&*slot.consumer.r#ref)),
                ("ordinal", integer(slot.input_ordinal)),
            ],
        );
    }
    for r#use in &inspection.combined_uses {
        let owner = _entry_for_use(inspection, r#use)?;
        _record(
            records,
            Kind::Use,
            vec![
                ("ref", rt(&**r#use.r#ref())),
                ("output", rt(&*r#use.output().r#ref)),
                ("slot", rt(&*r#use.slot().r#ref)),
                ("kind", enumeration(_use_kind(r#use))),
                (
                    "owner",
                    _optional_ref(match owner {
                        None => None,
                        Some(owner) => Some(_owner_ref(inspection, &owner.owner())?),
                    }),
                ),
            ],
        );
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_inspection.py:1489`
pub fn _operator_properties(
    entry: &ProjectIRQueryBlockEntry,
    operator: &ProjectIRQueryBlockInspectionOperator,
) -> R<Arc<ProjectIRQueryBlockResultProperties>> {
    match entry {
        ProjectIRQueryBlockEntry::ProjectIRReboundExistingOutput(e) => {
            let position = _position(
                &e.rebuilt_fragment.logical_stage.operators,
                operator,
                "rebound operator",
            )?;
            Ok(py_index(&e.row_properties, position as i64).clone())
        }
        ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => {
            let position = _position(&e.operators, operator, "completed operator")?;
            Ok(py_index(&e.row_properties, position as i64).clone())
        }
        ProjectIRQueryBlockEntry::ProjectIRCompletedSetOperationOutput(e)
            if e.operator.py_id() == operator.py_id() =>
        {
            Ok(e.active_properties.clone())
        }
        _ => Err(type_error(
            "Portable operator requires a concrete allocating entry.",
        )),
    }
}

/// py: `_project/project_query_block_ir_inspection.py:1515`
pub fn _operator_provenance(entry: &ProjectIRQueryBlockEntry) -> R<&'static str> {
    match entry {
        ProjectIRQueryBlockEntry::ProjectIRReboundExistingOutput(_) => Ok("rebound_historical"),
        ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => Ok(
            if matches!(
                e.semantic_entry.root,
                ProjectFinalOutputRoot::ProjectConcreteNoJoinReplay(_)
            ) {
                "no_join_replay"
            } else {
                "joined"
            },
        ),
        ProjectIRQueryBlockEntry::ProjectIRCompletedSetOperationOutput(_) => Ok("set_operation"),
        _ => Err(type_error(
            "Portable operator provenance requires an allocating entry.",
        )),
    }
}

/// py: `_project/project_query_block_ir_inspection.py:1529`
pub fn _operator_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
) -> R<()> {
    for (position, operator) in inspection.operators.iter().enumerate() {
        let entry = _entry_for_operator(inspection, operator)?;
        let local_operators = _entry_operators(&entry);
        let ordinal = _position(&local_operators, operator, "entry operator")?;
        let properties = _operator_properties(&entry, operator)?;
        let window = operator.window();
        _record(
            records,
            Kind::Operator,
            vec![
                ("ref", one(_portable_ref(Domain::Operator, position))),
                ("owner", one(_owner_ref(inspection, &entry.owner())?)),
                ("ordinal", index(ordinal)),
                ("node", rt(&*operator.node().r#ref)),
                ("row_output", rt(&*properties_occurrence(&properties).r#ref)),
                ("kind", enumeration(operator.kind_value())),
                ("evidence_kind", enumeration(operator.evidence_name())),
                ("provenance", enumeration(_operator_provenance(&entry)?)),
                (
                    "selected_count",
                    index(window.map_or(0, |w| w.selected.len())),
                ),
                ("hidden_count", index(window.map_or(0, |w| w.hidden.len()))),
            ],
        );
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_inspection.py:1595`
pub fn _final_field_identity(
    properties: &ProjectIRQueryBlockResultProperties,
    field: &ProjectIROutputFieldOccurrence,
) -> Option<Arc<ProjectModuleRowFieldIdentity>> {
    use pietto_project_core::_project::project_ir_properties::ProjectIRCurrentRowShape as Shape;
    if let Some(output) = query_block_output(properties) {
        return py_index(&output.row_shape.fields, field.field_position)
            .final_identity
            .clone();
    }
    if let ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(output) =
        &properties.relational.output
    {
        // Only a `ProjectIRRowField` (a plain row shape's field) carries an anchor identity.
        if let Shape::ProjectIRRowShape(shape) = &output.row_shape {
            return Some(
                py_index(&shape.fields, field.field_position)
                    .anchor
                    .identity
                    .clone(),
            );
        }
    }
    None
}

/// py: `_project/project_query_block_ir_inspection.py:1609` (`type(...).__name__` of the field's
/// semantic source, introduction use and nulling JOINs).
pub fn _field_provenance(
    properties: &ProjectIRQueryBlockResultProperties,
    field_occurrence: &ProjectIROutputFieldOccurrence,
) -> (
    &'static str,
    Option<Arc<ProjectIRUseRef>>,
    Vec<Arc<ProjectIRPlanNodeRef>>,
) {
    use pietto_project_core::_project::project_ir_properties::ProjectIRCurrentRowShape as Shape;
    if let Some(output) = query_block_output(properties) {
        let query_field = py_index(&output.row_shape.fields, field_occurrence.field_position);
        return (
            semantic_source_name(&query_field.semantic_source),
            query_field
                .introduction_use
                .as_ref()
                .map(|u| crate::_project::project_query_block_ir::introduction_ref(u).clone()),
            query_field.nulling_joins.clone(),
        );
    }
    match &properties.relational.output {
        ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(output) => {
            let joined_field = py_index(&output.row_shape.fields, field_occurrence.field_position);
            (
                "ProjectIRJoinedRowField",
                Some(joined_field.introduction_use.r#ref.clone()),
                joined_field.nulling_joins.clone(),
            )
        }
        ProjectIRRelationalRowOutput::ProjectIRRelationRowOutput(output) => (
            match &output.row_shape {
                Shape::ProjectIRRowShape(_) => "ProjectIRRowField",
                Shape::ProjectIRStageRowShape(_) => "ProjectIRStageRowField",
            },
            None,
            Vec::new(),
        ),
        ProjectIRRelationalRowOutput::ProjectIRRelationalRowOutputExtension(_) => {
            panic!("AttributeError: relational row output has no inspected row shape")
        }
    }
}

/// `type(source).__name__` of a query-block row field's semantic source.
fn semantic_source_name(
    source: &crate::_project::project_query_block_ir::ProjectIRQueryBlockSemanticFieldSource,
) -> &'static str {
    use crate::_project::project_query_block_ir::ProjectIRQueryBlockSemanticFieldSource as S;
    match source {
        S::ProjectIROutputFieldOccurrence(_) => "ProjectIROutputFieldOccurrence",
        S::ProjectJoinedRowFieldSemantics(_) => "ProjectJoinedRowFieldSemantics",
        S::ProjectJoinedStageOutputOccurrence(_) => "ProjectJoinedStageOutputOccurrence",
        S::ProjectSelectedWindowResultBinding(_) => "ProjectSelectedWindowResultBinding",
        S::ProjectNoJoinGroupedOutput(_) => "ProjectNoJoinGroupedOutput",
        S::ProjectModuleWindowOutputFact(_) => "ProjectModuleWindowOutputFact",
        S::ProjectCompletedOutputField(_) => "ProjectCompletedOutputField",
        S::ProjectCompletedSetOutputField(_) => "ProjectCompletedSetOutputField",
        S::ProjectCompletedValuesOutputField(_) => "ProjectCompletedValuesOutputField",
        S::ProjectIRRowField(_) => "ProjectIRRowField",
        S::ProjectIRStageRowField(_) => "ProjectIRStageRowField",
    }
}

/// `entry.semantic_entry` of a concrete entry.
fn semantic_entry(
    entry: &crate::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry,
) -> crate::py::ProjectExistingEffectiveOutputOrProjectCompletedEffectiveOutputEtcc82587 {
    use crate::_project::project_query_block_ir::ProjectIRConcreteQueryBlockEntry as C;
    use crate::py::ProjectExistingEffectiveOutputOrProjectCompletedEffectiveOutputEtcc82587 as S;
    match entry {
        C::ProjectIRReusedEffectiveOutput(e) => {
            S::ProjectExistingEffectiveOutput(e.semantic_entry.clone())
        }
        C::ProjectIRReboundExistingOutput(e) => {
            S::ProjectExistingEffectiveOutput(e.semantic_entry.clone())
        }
        C::ProjectIRCompletedQueryBlockOutput(e) => {
            S::ProjectCompletedEffectiveOutput(e.semantic_entry.clone())
        }
        C::ProjectIRCompletedSetOperationOutput(e) => {
            S::ProjectCompletedSetOutput(e.semantic_entry.clone())
        }
        C::ProjectIRCompletedValuesOutput(e) => {
            S::ProjectCompletedValuesOutput(e.semantic_entry.clone())
        }
    }
}

/// py: `_project/project_query_block_ir_inspection.py:1640`
pub fn _field_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
    ast: &Ast,
) -> R<()> {
    let flat = _uses_flat_format(inspection, ast);
    for properties in &inspection.result_properties {
        let property_ref = _result_property_ref(inspection, properties)?;
        for field_occurrence in &properties.relational.fields {
            let mut identity = _final_field_identity(properties, field_occurrence);
            if identity.is_none() && flat {
                let active: Vec<_> = inspection
                    .entries
                    .iter()
                    .filter_map(|entry| entry.concrete())
                    .filter(|entry| Arc::ptr_eq(&entry.active_properties(), properties))
                    .collect();
                if let [active] = active.as_slice() {
                    let identities = _semantic_entry_identities(&semantic_entry(active))?;
                    identity = Some(py_index(&identities, field_occurrence.field_position).clone());
                }
            }
            let provenance = &field_occurrence.evidence.provenance;
            let (semantic_source_kind, introduction_use, nulling_joins) =
                _field_provenance(properties, field_occurrence);
            _record(
                records,
                Kind::RowField,
                vec![
                    (
                        "ref",
                        one(_field_ref(inspection, properties, field_occurrence)?),
                    ),
                    ("property", one(property_ref)),
                    ("field_position", integer(field_occurrence.field_position)),
                    ("name", text(&field_occurrence.evidence.name)),
                    (
                        "nullability",
                        enumeration(field_occurrence.effective_nullability.value()),
                    ),
                    (
                        "provenance",
                        enumeration(provenance.as_ref().map_or("absent", |p| p.kind.value())),
                    ),
                    ("semantic_source_kind", enumeration(semantic_source_kind)),
                    (
                        "introduction_use",
                        _optional_ref(introduction_use.map(|u| _runtime_ref(&*u))),
                    ),
                    (
                        "nulling_joins",
                        refs(nulling_joins.iter().map(|r| _runtime_ref(&**r)).collect()),
                    ),
                    (
                        "final_owner",
                        _optional_ref(match &identity {
                            None => None,
                            Some(identity) => {
                                Some(_owner_identity_ref(inspection, &identity.owner)?)
                            }
                        }),
                    ),
                    (
                        "final_kind",
                        _optional_enumeration(identity.as_ref().map(|i| i.kind.value())),
                    ),
                    (
                        "final_position",
                        _optional_integer(identity.as_ref().map(|i| i.field_position)),
                    ),
                    (
                        "final_name",
                        identity
                            .as_ref()
                            .map_or(PROJECT_QUERY_BLOCK_IR_PURE_ABSENT, |i| text(&i.name)),
                    ),
                ],
            );
        }
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_inspection.py:1744`
pub fn _ordering(
    properties: &ProjectIRQueryBlockResultProperties,
    ast: &Ast,
) -> (&'static str, Vec<String>) {
    match &properties.ordering {
        None => ("absent", Vec::new()),
        Some(ProjectIRQueryBlockRelationOrdering::ProjectIRProvidedRelationOrdering(ordering)) => (
            "historical",
            ordering
                .items
                .iter()
                .map(|item| {
                    ast.get(*item)
                        .direction
                        .clone()
                        .unwrap_or_else(|| "asc".to_owned())
                })
                .collect(),
        ),
        Some(ProjectIRQueryBlockRelationOrdering::ProjectRelationOrdering(ordering)) => (
            "relation",
            ordering
                .items
                .iter()
                .map(|item| item.direction.value().to_owned())
                .collect(),
        ),
    }
}

/// `type(identity.base if join else identity)`, as the base identity.
fn effect_values(effect: &ProjectIRQueryBlockInspectionEffect) -> [&'static str; 4] {
    match effect {
        ProjectIRQueryBlockOutputEffect::ProjectIREffectEvidence(e) => [
            e.determinism.value(),
            e.error_behavior.value(),
            e.side_effects.value(),
            e.evaluation_count.value(),
        ],
        ProjectIRQueryBlockOutputEffect::ProjectIRQueryBlockEffectEvidence(e) => [
            e.determinism.value(),
            e.error_behavior.value(),
            e.side_effects.value(),
            e.evaluation_count.value(),
        ],
    }
}

/// py: `_project/project_query_block_ir_inspection.py:1760`
pub fn _property_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
    ast: &Ast,
) -> R<()> {
    let origin_refs: Vec<_> = (0..inspection.grain_origins.len())
        .map(|position| _portable_ref(Domain::GrainOrigin, position))
        .collect();
    for properties in &inspection.result_properties {
        let relational = &properties.relational;
        let property_ref = _result_property_ref(inspection, properties)?;
        let entry = _entry_for_properties(inspection, properties)?;
        let (ordering_kind, directions) = _ordering(properties, ast);
        let local_factor_refs = relational
            .grain
            .factors
            .iter()
            .map(|factor| _factor_ref(inspection, properties, factor))
            .collect::<R<Vec<_>>>()?;
        let [determinism, error_behavior, side_effects, evaluation_count] =
            effect_values(&properties.effect);
        let field_refs = relational
            .fields
            .iter()
            .map(|f| _field_ref(inspection, properties, f))
            .collect::<R<Vec<_>>>()?;
        let class_refs = relational
            .value_classes
            .iter()
            .map(|c| _class_ref(inspection, properties, c))
            .collect::<R<Vec<_>>>()?;
        let key_refs = relational
            .keys
            .iter()
            .map(|k| _key_ref(inspection, properties, k))
            .collect::<R<Vec<_>>>()?;
        let fd_refs = relational
            .fds
            .iter()
            .map(|fd| _fd_ref(inspection, properties, fd))
            .collect::<R<Vec<_>>>()?;
        let universe_refs = relational
            .fd_index
            .universe
            .iter()
            .map(|c| _class_ref(inspection, properties, c))
            .collect::<R<Vec<_>>>()?;
        let fact_refs = relational
            .fd_index
            .facts
            .iter()
            .map(|fd| _fd_ref(inspection, properties, fd))
            .collect::<R<Vec<_>>>()?;
        let ordinal = _position(
            &_entry_result_properties(&entry)?,
            properties,
            "entry result properties",
        )?;
        _record(
            records,
            Kind::RelationalProperty,
            vec![
                ("ref", one(property_ref)),
                ("owner", one(_owner_ref(inspection, &entry.owner())?)),
                ("ordinal", index(ordinal)),
                ("output", rt(&*properties_occurrence(properties).r#ref)),
                ("multiplicity", enumeration(properties.multiplicity.value())),
                ("fields", refs(field_refs)),
                ("value_classes", refs(class_refs)),
                ("candidate_keys", refs(key_refs)),
                ("value_fds", refs(fd_refs)),
                ("fd_index_universe", refs(universe_refs)),
                ("fd_index_facts", refs(fact_refs)),
                ("grain_state", enumeration(relational.grain.state.value())),
                (
                    "grain_origins",
                    refs(
                        if relational.grain.origin_set.py_id()
                            == inspection.root.grain_origins.py_id()
                        {
                            origin_refs.clone()
                        } else {
                            Vec::new()
                        },
                    ),
                ),
                ("grain_factors", refs(local_factor_refs)),
                (
                    "active_grain_factors",
                    refs(_factor_identity_refs(
                        inspection,
                        properties,
                        &relational.grain.active,
                    )?),
                ),
                ("ordering_kind", enumeration(ordering_kind)),
                (
                    "order_directions",
                    project_query_block_ir_pure_enumerations(
                        directions.iter().map(|d| d.as_str().into()).collect(),
                    ),
                ),
                (
                    "cardinality_bound",
                    _optional_integer(properties.row_count_upper_bound()),
                ),
                ("determinism", enumeration(determinism)),
                ("error_behavior", enumeration(error_behavior)),
                ("side_effects", enumeration(side_effects)),
                ("evaluation_count", enumeration(evaluation_count)),
            ],
        );
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_inspection.py:1921`
pub fn _relational_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
) -> R<()> {
    let class_refs = |properties: &Arc<ProjectIRQueryBlockResultProperties>,
                      classes: &[Arc<ProjectIROutputValueClass>]|
     -> R<Value> {
        Ok(refs(
            classes
                .iter()
                .map(|c| _class_ref(inspection, properties, c))
                .collect::<R<Vec<_>>>()?,
        ))
    };
    for properties in &inspection.result_properties {
        let property_ref = _result_property_ref(inspection, properties)?;
        for value_class in &properties.relational.value_classes {
            let members = value_class
                .members
                .iter()
                .map(|m| _field_ref(inspection, properties, m))
                .collect::<R<Vec<_>>>()?;
            _record(
                records,
                Kind::ValueClass,
                vec![
                    ("ref", one(_class_ref(inspection, properties, value_class)?)),
                    ("property", one(property_ref)),
                    ("members", refs(members)),
                ],
            );
        }
    }
    for properties in &inspection.result_properties {
        let property_ref = _result_property_ref(inspection, properties)?;
        for key in &properties.relational.keys {
            _record(
                records,
                Kind::CandidateKey,
                vec![
                    ("ref", one(_key_ref(inspection, properties, key)?)),
                    ("property", one(property_ref)),
                    ("determinants", class_refs(properties, &key.determinants)?),
                    ("strength", enumeration(key.strength.value())),
                ],
            );
        }
    }
    for properties in &inspection.result_properties {
        let property_ref = _result_property_ref(inspection, properties)?;
        for fd in &properties.relational.fds {
            _record(
                records,
                Kind::ValueFd,
                vec![
                    ("ref", one(_fd_ref(inspection, properties, fd)?)),
                    ("property", one(property_ref)),
                    ("determinants", class_refs(properties, &fd.determinants)?),
                    ("dependents", class_refs(properties, &fd.dependents)?),
                    ("strength", enumeration(fd.strength.value())),
                ],
            );
        }
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_inspection.py:2014` (a compiled identity is not a base
/// identity: Python's `cast` lets it through and the caller's attribute reads fail).
pub fn _base_factor_identity(
    identity: &ProjectGrainFactorIdentity,
) -> ProjectBaseGrainFactorIdentity {
    use ProjectBaseGrainFactorIdentity as B;
    use ProjectGrainFactorIdentity as I;
    match identity {
        I::ProjectJoinGrainFactorIdentity(joined) => joined.base.clone(),
        I::ProjectSourceGrainFactorIdentity(i) => B::ProjectSourceGrainFactorIdentity(i.clone()),
        I::ProjectGroupedGrainFactorIdentity(i) => B::ProjectGroupedGrainFactorIdentity(i.clone()),
        I::ProjectDistinctGrainFactorIdentity(i) => {
            B::ProjectDistinctGrainFactorIdentity(i.clone())
        }
        I::ProjectSetGrainFactorIdentity(i) => B::ProjectSetGrainFactorIdentity(i.clone()),
        I::ProjectRelationGrainFactorIdentity(i) => {
            B::ProjectRelationGrainFactorIdentity(i.clone())
        }
        I::CompiledGrainFactorIdentity(_) => {
            panic!("AttributeError: a compiled grain factor has no base owner")
        }
    }
}

/// `base.owner` of a base grain factor identity.
fn base_owner(base: &ProjectBaseGrainFactorIdentity) -> &Arc<ProjectDeclarationOccurrenceIdentity> {
    use ProjectBaseGrainFactorIdentity as B;
    match base {
        B::ProjectSourceGrainFactorIdentity(i) => &i.owner,
        B::ProjectGroupedGrainFactorIdentity(i) => &i.owner,
        B::ProjectDistinctGrainFactorIdentity(i) => &i.owner,
        B::ProjectSetGrainFactorIdentity(i) => &i.owner,
        B::ProjectRelationGrainFactorIdentity(i) => &i.owner,
    }
}

/// `origin.factor`, `origin.operator` and `origin.kind.value` of a grain origin.
fn origin_parts(
    origin: &GrainOrigin,
) -> (
    Option<ProjectGrainFactorIdentity>,
    Arc<ProjectIRPlanNodeOccurrence>,
    &'static str,
) {
    use crate::py::ProjectDistinctGrainOriginOrProjectSetGrainOrigin as O;
    match origin {
        GrainOrigin::ProjectIRQueryBlockGrainOrigin(o) => (
            o.factor
                .clone()
                .map(ProjectGrainFactorIdentity::ProjectGroupedGrainFactorIdentity),
            o.operator(),
            o.kind.value(),
        ),
        GrainOrigin::ProjectIRQueryBlockRowDomainOrigin(o) => {
            let (factor, kind) = match &o.origin {
                O::ProjectDistinctGrainOrigin(d) => (
                    d.factor
                        .clone()
                        .map(ProjectGrainFactorIdentity::ProjectDistinctGrainFactorIdentity),
                    d.kind.value(),
                ),
                O::ProjectSetGrainOrigin(s) => (
                    s.factor
                        .clone()
                        .map(ProjectGrainFactorIdentity::ProjectSetGrainFactorIdentity),
                    s.kind.value(),
                ),
            };
            (factor, o.occurrence.node.clone(), kind)
        }
    }
}

/// py: `_project/project_query_block_ir_inspection.py:2024`
pub fn _grain_records(inspection: &ProjectIRQueryBlockInspection, records: &mut Records) -> R<()> {
    use ProjectGrainFactorIdentity as I;
    for (position, origin) in inspection.grain_origins.iter().enumerate() {
        let (factor_identity, operator, kind) = origin_parts(origin);
        let mut matching = Vec::new();
        for properties in &inspection.result_properties {
            for factor in &properties.relational.grain.factors {
                if factor_identity
                    .as_ref()
                    .is_some_and(|f| factor.identity.py_id() == f.py_id())
                {
                    matching.push(_factor_ref(inspection, properties, factor)?);
                }
            }
        }
        _record(
            records,
            Kind::GrainOrigin,
            vec![
                ("ref", one(_portable_ref(Domain::GrainOrigin, position))),
                ("operator", rt(&*operator.r#ref)),
                ("kind", enumeration(kind)),
                ("factors", refs(matching)),
            ],
        );
    }
    for properties in &inspection.result_properties {
        let property_ref = _result_property_ref(inspection, properties)?;
        let grain = &properties.relational.grain;
        for factor in &grain.factors {
            let identity = &factor.identity;
            let base = _base_factor_identity(identity);
            let grouped = match &base {
                ProjectBaseGrainFactorIdentity::ProjectGroupedGrainFactorIdentity(g) => Some(g),
                _ => None,
            };
            let joined = match identity {
                I::ProjectJoinGrainFactorIdentity(j) => Some(j),
                _ => None,
            };
            _record(
                records,
                Kind::GrainFactor,
                vec![
                    ("ref", one(_factor_ref(inspection, properties, factor)?)),
                    ("property", one(property_ref)),
                    ("kind", enumeration(identity.kind().value())),
                    (
                        "use_kind",
                        enumeration(if joined.is_some() { "join" } else { "direct" }),
                    ),
                    (
                        "owner",
                        _optional_ref(Some(_owner_identity_ref(inspection, base_owner(&base))?)),
                    ),
                    (
                        "operator",
                        _optional_ref(grouped.map(|g| _runtime_ref(&*g.operator))),
                    ),
                    (
                        "introduction_use",
                        _optional_ref(joined.map(|j| _runtime_ref(&*j.introduction_use))),
                    ),
                    (
                        "nulling_joins",
                        refs(joined.map_or_else(Vec::new, |j| {
                            j.nulling_joins.iter().map(|r| _runtime_ref(&**r)).collect()
                        })),
                    ),
                    (
                        "active",
                        project_query_block_ir_pure_boolean(
                            grain
                                .active
                                .iter()
                                .any(|item| item.py_id() == identity.py_id()),
                        ),
                    ),
                ],
            );
        }
    }
    for properties in &inspection.result_properties {
        let property_ref = _result_property_ref(inspection, properties)?;
        for dependency in &properties.relational.grain.dependencies {
            _record(
                records,
                Kind::GrainDependency,
                vec![
                    ("property", one(property_ref)),
                    (
                        "determinants",
                        refs(_factor_identity_refs(
                            inspection,
                            properties,
                            &dependency.determinants,
                        )?),
                    ),
                    (
                        "dependents",
                        refs(_factor_identity_refs(
                            inspection,
                            properties,
                            &dependency.dependents,
                        )?),
                    ),
                ],
            );
        }
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_inspection.py:2143`
pub fn _selected_scalar(
    entry: &ProjectIRCompletedQueryBlockOutput,
    evidence: &crate::_project::project_query_block_ir::ProjectIRQueryBlockWindowSelectedEvidence,
) -> R<Arc<ProjectIRQueryBlockScalarOutput>> {
    use crate::_project::project_query_block_ir::ProjectIRQueryBlockWindowSelectedEvidence as Ev;
    use crate::py::ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtc4531f8 as Src;
    let matches: Vec<_> = entry
        .scalar_outputs
        .iter()
        .filter(|scalar| match (evidence, &scalar.semantic_source) {
            (
                Ev::ProjectConcreteWindowComputation(c),
                Src::ProjectSelectedWindowResultBinding(b),
            ) => Arc::ptr_eq(&b.computation, c),
            (
                Ev::ProjectModuleWindowOutputFact(fact),
                Src::ProjectModuleWindowOutputFact(source),
            ) => Arc::ptr_eq(source, fact),
            _ => false,
        })
        .collect();
    if matches.len() != 1 {
        return Err(value_error(
            "Selected window evidence requires one exact scalar output.",
        ));
    }
    Ok(matches[0].clone())
}

/// py: `_project/project_query_block_ir_inspection.py:2165`
pub fn _window_records(inspection: &ProjectIRQueryBlockInspection, records: &mut Records) -> R<()> {
    use crate::_project::project_query_block_ir::ProjectIRQueryBlockWindowHiddenEvidence as H;
    use crate::_project::project_query_block_ir::ProjectIRQueryBlockWindowSelectedEvidence as S;
    let mut selected_records = Vec::new();
    let mut hidden_records = Vec::new();
    for operator in &inspection.operators {
        let Some(window) = operator.window() else {
            continue;
        };
        let entry = _entry_for_operator(inspection, operator)?;
        let ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(completed) = &entry else {
            return Err(value_error(
                "Window operator requires one exact completed entry.",
            ));
        };
        for (position, evidence) in window.selected.iter().enumerate() {
            let scalar = _selected_scalar(completed, evidence)?;
            let name = match evidence {
                S::ProjectConcreteWindowComputation(_) => "ProjectConcreteWindowComputation",
                S::ProjectModuleWindowOutputFact(_) => "ProjectModuleWindowOutputFact",
            };
            selected_records.push((operator, entry.clone(), position, scalar, name));
        }
        for (position, evidence) in window.hidden.iter().enumerate() {
            let name = match evidence {
                H::ProjectConcreteWindowComputation(_) => "ProjectConcreteWindowComputation",
                H::ProjectNoJoinHiddenWindowComputation(_) => {
                    "ProjectNoJoinHiddenWindowComputation"
                }
            };
            hidden_records.push((operator, entry.clone(), position, name));
        }
    }
    for (operator, entry, position, scalar, name) in selected_records {
        _record(
            records,
            Kind::WindowSelected,
            vec![
                ("operator", one(_operator_ref(inspection, operator)?)),
                ("owner", one(_owner_ref(inspection, &entry.owner())?)),
                ("ordinal", index(position)),
                ("output", rt(&*scalar.occurrence.r#ref)),
                ("row_field", one(_scalar_field_ref(inspection, &scalar)?)),
                ("evidence_kind", enumeration(name)),
            ],
        );
    }
    for (operator, entry, position, name) in hidden_records {
        _record(
            records,
            Kind::WindowHidden,
            vec![
                ("operator", one(_operator_ref(inspection, operator)?)),
                ("owner", one(_owner_ref(inspection, &entry.owner())?)),
                ("ordinal", index(position)),
                ("evidence_kind", enumeration(name)),
            ],
        );
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_inspection.py:2256`
pub fn _analysis_records(inspection: &ProjectIRQueryBlockInspection, records: &mut Records) {
    let mut position = 0;
    for entry in &inspection.combined_reverse_uses {
        _record(
            records,
            Kind::AnalysisReverseUse,
            vec![
                ("ref", one(_portable_ref(Domain::AnalysisEntry, position))),
                ("output", rt(&*entry.output.r#ref)),
                (
                    "uses",
                    refs(
                        entry
                            .uses
                            .iter()
                            .map(|u| _runtime_ref(&**u.r#ref()))
                            .collect(),
                    ),
                ),
            ],
        );
        position += 1;
    }
    for (topological_position, node) in inspection.combined_topological_order.iter().enumerate() {
        _record(
            records,
            Kind::AnalysisTopological,
            vec![
                ("ref", one(_portable_ref(Domain::AnalysisEntry, position))),
                ("position", index(topological_position)),
                ("node", rt(&*node.r#ref)),
            ],
        );
        position += 1;
    }
    for entry in &inspection.combined_reachability {
        _record(
            records,
            Kind::AnalysisReachability,
            vec![
                ("ref", one(_portable_ref(Domain::AnalysisEntry, position))),
                ("source", rt(&*entry.source.r#ref)),
                (
                    "reachable",
                    refs(
                        entry
                            .reachable
                            .iter()
                            .map(|n| _runtime_ref(&*n.r#ref))
                            .collect(),
                    ),
                ),
            ],
        );
        position += 1;
    }
}

/// py: `_project/project_query_block_ir_inspection.py:2333`
pub fn _project_query_block_ir_document(
    inspection: &ProjectIRQueryBlockInspection,
    ast: &Ast,
) -> R<ProjectQueryBlockIRPureDocument> {
    let start = &inspection.root.structural.starting_allocation;
    let end = &inspection.root.structural.ending_allocation;
    let flat = _uses_flat_format(inspection, ast);
    let marker = if flat {
        PROJECT_FLAT_RELATIONAL_IR_INSPECTION_FORMAT
    } else {
        PROJECT_QUERY_BLOCK_IR_INSPECTION_FORMAT
    };
    let mut records = Records::new();
    let schedule = inspection
        .schedule
        .iter()
        .map(|owner| _owner_ref(inspection, owner))
        .collect::<R<Vec<_>>>()?;
    _record(
        &mut records,
        Kind::Header,
        vec![
            ("format", text(marker)),
            (
                "verification",
                enumeration(inspection.verification.status.value()),
            ),
            ("node_start", integer(start.next_plan_node_position)),
            ("output_start", integer(start.next_output_value_position)),
            ("slot_start", integer(start.next_input_slot_position)),
            ("use_start", integer(start.next_use_position)),
            ("node_end", integer(end.next_plan_node_position)),
            ("output_end", integer(end.next_output_value_position)),
            ("slot_end", integer(end.next_input_slot_position)),
            ("use_end", integer(end.next_use_position)),
            ("schedule", refs(schedule)),
        ],
    );
    let records = &mut records;
    _entry_records(inspection, records)?;
    _dependency_records(inspection, records)?;
    _structural_records(inspection, records)?;
    _operator_records(inspection, records)?;
    _field_records(inspection, records, ast)?;
    _property_records(inspection, records, ast)?;
    _relational_records(inspection, records)?;
    _grain_records(inspection, records)?;
    _window_records(inspection, records)?;
    if flat {
        _algebra_records(inspection, records, ast)?;
    }
    _predicate_records(inspection, records, ast)?;
    _existence_records(inspection, records, ast)?;
    _scalar_any_records(inspection, records, ast)?;
    _predicate_any_scope_records(inspection, records, ast)?;
    let mut capabilities = Vec::new();
    let mut order_records = Records::new();
    _distinct_records(
        inspection,
        records,
        &mut capabilities,
        &mut order_records,
        ast,
    )?;
    _set_records(inspection, records, &mut capabilities, ast)?;
    _capability_records(inspection, records, &mut capabilities, ast)?;
    for kind in [Kind::OrderSource, Kind::OrderBinding, Kind::OrderProof] {
        records.extend(order_records.iter().filter(|r| r.kind == kind).cloned());
    }
    if flat {
        _requirement_records(inspection, records, ast)?;
    }
    _analysis_records(inspection, records);
    _record(records, Kind::End, Vec::new());
    Ok(ProjectQueryBlockIRPureDocument {
        format_marker: marker.into(),
        records: std::mem::take(records),
    })
}

/// py: `_project/project_query_block_ir_inspection.py:2427`
pub fn _derive_project_query_block_ir_inspection(
    bundle: &Arc<ProjectIRQueryBlockAnalysisBundle>,
) -> R<Arc<ProjectIRQueryBlockInspection>> {
    let verification = &bundle.verification;
    if verification.status != ProjectIRQueryBlockVerificationStatus::Verified
        || !verification.issues.is_empty()
    {
        return Err(value_error(
            "Query-block inspection requires one VERIFIED bundle.",
        ));
    }
    let root = bundle.root();
    let sections = _runtime_sections(&root)?;
    Ok(Arc::new(ProjectIRQueryBlockInspection {
        summary: _inspection_summary(bundle, &sections),
        analysis_bundle: bundle.clone(),
        verification: verification.clone(),
        completed: root.completed.clone(),
        project_completion: root.completed.completion.clone(),
        effective_output_completion: root.completed.effective_outputs.clone(),
        phase62_verification: root.completed.verification.clone(),
        phase62_root: root.completed.verification.root.clone(),
        base_plan: root.base_plan.clone(),
        join_stage: root.join_stage.clone(),
        root,
        sections,
        combined_reverse_uses: bundle.combined_reverse_uses.clone(),
        combined_topological_order: bundle.combined_topological_order.clone(),
        combined_reachability: bundle.combined_reachability.clone(),
    }))
}

/// py: `_project/project_query_block_ir_inspection.py:2461`
pub fn build_project_query_block_ir_inspection(
    bundle: &Arc<ProjectIRQueryBlockAnalysisBundle>,
    ast: &Ast,
) -> R<Arc<ProjectIRQueryBlockInspectionProduct>> {
    ProjectIRQueryBlockInspectionProduct::new(
        _derive_project_query_block_ir_inspection(bundle)?,
        ast,
    )
}

/// py: `_project/project_query_block_ir_inspection.py:2471`
pub fn serialize_project_query_block_ir_inspection(
    inspection: &ProjectIRQueryBlockInspection,
    ast: &Ast,
) -> R<Vec<u8>> {
    let outcome = evaluate_project_query_block_ir_document(&_project_query_block_ir_document(
        inspection, ast,
    )?);
    match outcome.canonical_bytes {
        Some(bytes) if outcome.status == ProjectQueryBlockIRPureStatus::Ok => Ok(bytes),
        _ => Err(value_error(format!(
            "Query-block inspection did not pass pure evaluation: {} at {}:{}.",
            outcome.status.value(),
            py_optional(outcome.record_position),
            py_optional(outcome.field_position),
        ))),
    }
}

/// py: `_project/project_query_block_ir_inspection.py:2496` (`_require_inspection` and the exact
/// ref type are the Rust types).
pub fn _require_ref(
    inspection: &ProjectIRQueryBlockInspection,
    scope: &Arc<ProjectIRSnapshotScope>,
) -> R<()> {
    if !Arc::ptr_eq(scope, &inspection.summary.scope) {
        return Err(value_error(
            "Query-block query refs require the inspected snapshot scope.",
        ));
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_inspection.py:2519`
pub fn _owner_matches(
    entry: &ProjectIRQueryBlockEntry,
    identity: &ProjectDeclarationOccurrenceIdentity,
) -> bool {
    *_declaration_identity(&entry.owner()) == *identity
}

/// py: `_project/project_query_block_ir_inspection.py:2528`
pub fn query_project_query_block_entries(
    inspection: &ProjectIRQueryBlockInspection,
    identity: &ProjectDeclarationOccurrenceIdentity,
) -> Vec<ProjectIRQueryBlockEntry> {
    inspection
        .entries
        .iter()
        .filter(|e| _owner_matches(e, identity))
        .cloned()
        .collect()
}

/// py: `_project/project_query_block_ir_inspection.py:2539`
pub fn query_project_query_block_active_roots(
    inspection: &ProjectIRQueryBlockInspection,
    identity: &ProjectDeclarationOccurrenceIdentity,
) -> Vec<(
    ProjectIRQueryBlockInspectionActiveOutput,
    Arc<ProjectIRQueryBlockResultProperties>,
)> {
    query_project_query_block_entries(inspection, identity)
        .iter()
        .flat_map(_entry_active_roots)
        .collect()
}

/// py: `_project/project_query_block_ir_inspection.py:2556`
pub fn query_project_query_block_nodes(
    inspection: &ProjectIRQueryBlockInspection,
    r#ref: &ProjectIRPlanNodeRef,
) -> R<Vec<Arc<ProjectIRPlanNodeOccurrence>>> {
    _require_ref(inspection, &r#ref.scope)?;
    Ok(inspection
        .combined_nodes
        .iter()
        .filter(|i| *i.r#ref == *r#ref)
        .cloned()
        .collect())
}

/// py: `_project/project_query_block_ir_inspection.py:2565`
pub fn query_project_query_block_outputs(
    inspection: &ProjectIRQueryBlockInspection,
    r#ref: &ProjectIROutputValueRef,
) -> R<Vec<Arc<ProjectIROutputValueOccurrence>>> {
    _require_ref(inspection, &r#ref.scope)?;
    Ok(inspection
        .combined_outputs
        .iter()
        .filter(|i| *i.r#ref == *r#ref)
        .cloned()
        .collect())
}

/// py: `_project/project_query_block_ir_inspection.py:2574`
pub fn query_project_query_block_input_slots(
    inspection: &ProjectIRQueryBlockInspection,
    r#ref: &ProjectIRInputSlotRef,
) -> R<Vec<Arc<ProjectIRInputSlotOccurrence>>> {
    _require_ref(inspection, &r#ref.scope)?;
    Ok(inspection
        .combined_input_slots
        .iter()
        .filter(|i| *i.r#ref == *r#ref)
        .cloned()
        .collect())
}

/// py: `_project/project_query_block_ir_inspection.py:2583`
pub fn query_project_query_block_uses(
    inspection: &ProjectIRQueryBlockInspection,
    r#ref: &ProjectIRUseRef,
) -> R<Vec<ProjectIRQueryBlockInspectionUse>> {
    _require_ref(inspection, &r#ref.scope)?;
    Ok(inspection
        .combined_uses
        .iter()
        .filter(|i| **i.r#ref() == *r#ref)
        .cloned()
        .collect())
}

/// py: `_project/project_query_block_ir_inspection.py:2592`
pub fn query_project_query_block_incoming_uses(
    inspection: &ProjectIRQueryBlockInspection,
    r#ref: &ProjectIRPlanNodeRef,
) -> R<Vec<ProjectIRQueryBlockInspectionUse>> {
    _require_ref(inspection, &r#ref.scope)?;
    Ok(inspection
        .combined_uses
        .iter()
        .filter(|i| *i.slot().consumer.r#ref == *r#ref)
        .cloned()
        .collect())
}

/// py: `_project/project_query_block_ir_inspection.py:2603`
pub fn query_project_query_block_outgoing_uses(
    inspection: &ProjectIRQueryBlockInspection,
    r#ref: &ProjectIRPlanNodeRef,
) -> R<Vec<ProjectIRQueryBlockInspectionUse>> {
    _require_ref(inspection, &r#ref.scope)?;
    Ok(inspection
        .combined_uses
        .iter()
        .filter(|i| *i.output().producer.r#ref == *r#ref)
        .cloned()
        .collect())
}

/// py: `_project/project_query_block_ir_inspection.py:2614`
pub fn query_project_query_block_operators(
    inspection: &ProjectIRQueryBlockInspection,
    r#ref: &ProjectIRPlanNodeRef,
) -> R<Vec<ProjectIRQueryBlockInspectionOperator>> {
    _require_ref(inspection, &r#ref.scope)?;
    Ok(inspection
        .operators
        .iter()
        .filter(|i| *i.node().r#ref == *r#ref)
        .cloned()
        .collect())
}

/// py: `_project/project_query_block_ir_inspection.py:2623`
pub fn query_project_query_block_final_fields(
    inspection: &ProjectIRQueryBlockInspection,
    identity: &Arc<ProjectModuleRowFieldIdentity>,
) -> Vec<Arc<ProjectIRQueryBlockRowField>> {
    inspection
        .query_block_row_fields
        .iter()
        .filter(|f| {
            f.final_identity
                .as_ref()
                .is_some_and(|i| Arc::ptr_eq(i, identity))
        })
        .cloned()
        .collect()
}

/// py: `_project/project_query_block_ir_inspection.py:2637`
pub fn query_project_query_block_terminals(
    inspection: &ProjectIRQueryBlockInspection,
    identity: &ProjectDeclarationOccurrenceIdentity,
) -> Vec<Arc<ProjectIRQueryBlockTerminal>> {
    inspection
        .terminals
        .iter()
        .filter(|t| *_declaration_identity(&t.owner()) == *identity)
        .cloned()
        .collect()
}

/// py: `_project/project_query_block_ir_inspection.py:2648`
pub fn query_project_query_block_relation_inputs(
    inspection: &ProjectIRQueryBlockInspection,
    identity: &ProjectDeclarationOccurrenceIdentity,
) -> Vec<Arc<ProjectIRQueryBlockRelationInputEdge>> {
    query_project_query_block_entries(inspection, identity)
        .iter()
        .flat_map(_entry_relation_inputs)
        .collect()
}

/// py: `_project/project_query_block_ir_inspection.py:2656`
pub fn query_project_query_block_grain_origins(
    inspection: &ProjectIRQueryBlockInspection,
    r#ref: &ProjectIRPlanNodeRef,
) -> R<Vec<GrainOrigin>> {
    _require_ref(inspection, &r#ref.scope)?;
    Ok(inspection
        .grain_origins
        .iter()
        .filter(|origin| *origin_parts(origin).1.r#ref == *r#ref)
        .cloned()
        .collect())
}

/// py: `_project/project_query_block_ir_inspection.py:2665`
pub fn query_project_query_block_grain_factors(
    inspection: &ProjectIRQueryBlockInspection,
    identity: &ProjectGrainFactorIdentity,
) -> R<Vec<Arc<ProjectGrainDomainFactor>>> {
    use ProjectGrainFactorIdentity as I;
    let scope = match identity {
        I::CompiledGrainFactorIdentity(_) => {
            return Err(type_error(
                "Grain-factor queries require an exact identity.",
            ));
        }
        I::ProjectGroupedGrainFactorIdentity(i) => Some(&i.operator.scope),
        I::ProjectJoinGrainFactorIdentity(i) => Some(&i.introduction_use.scope),
        _ => None,
    };
    if let Some(scope) = scope {
        _require_ref(inspection, scope).map_err(|_| {
            value_error("Grain-factor queries require the inspected snapshot scope.")
        })?;
    }
    Ok(inspection
        .grain_factors
        .iter()
        .filter(|f| f.identity.py_id() == identity.py_id())
        .cloned()
        .collect())
}

/// py: `_project/project_query_block_ir_inspection.py:2689`
pub fn query_project_query_block_reverse_uses(
    inspection: &ProjectIRQueryBlockInspection,
    r#ref: &ProjectIROutputValueRef,
) -> R<Vec<Arc<ProjectIRQueryBlockReverseUseEntry>>> {
    _require_ref(inspection, &r#ref.scope)?;
    Ok(inspection
        .combined_reverse_uses
        .iter()
        .filter(|i| *i.output.r#ref == *r#ref)
        .cloned()
        .collect())
}

/// py: `_project/project_query_block_ir_inspection.py:2700`
pub fn query_project_query_block_reachability(
    inspection: &ProjectIRQueryBlockInspection,
    r#ref: &ProjectIRPlanNodeRef,
) -> R<Vec<Arc<ProjectIRReachabilityEntry>>> {
    _require_ref(inspection, &r#ref.scope)?;
    Ok(inspection
        .combined_reachability
        .iter()
        .filter(|i| *i.source.r#ref == *r#ref)
        .cloned()
        .collect())
}

/// py: `_project/project_query_block_ir_inspection.py:4760` (`_has_set_outputs` and
/// `_has_distinct` of `project_final_outputs`, py: 8863-8876, read the owners' definitions here:
/// shortcut: the core's two helpers are still skeletons; call them once pcore5 ports them).
pub fn _uses_flat_format(inspection: &ProjectIRQueryBlockInspection, ast: &Ast) -> bool {
    let owners = &inspection.completed.effective_outputs.owners;
    let has_set_outputs = owners.iter().any(|o| {
        matches!(
            o.definition,
            OccDef::Definition(Definition::SetRelationDef(_))
        )
    });
    let has_distinct = owners.iter().any(|o| match o.definition {
        OccDef::Definition(Definition::TableDef(id)) => ast.get(id).distinct_clause.is_some(),
        OccDef::Definition(Definition::QueryDef(id)) => ast.get(id).distinct_clause.is_some(),
        _ => false,
    });
    !inspection.algebra_joins.is_empty()
        || !inspection.set_entries.is_empty()
        || !inspection.requirements.is_empty()
        || has_set_outputs
        || has_distinct
}

/// `value.raw()` of an AST-node union whose every variant holds one `Id`.
macro_rules! union_raw {
    ($value:expr, $ty:path { $($variant:ident),+ }) => {{
        use $ty as U;
        match &$value {
            $(U::$variant(id) => id.raw(),)+
        }
    }};
}

/// The class names the AST codec writes with a `"$"` key that are not `Node`s (no codec id;
/// `_authored_data` rejects them).
const NOT_NODES: [&str; 2] = ["WindowFunctionIdentity", "InlinedArgument"];

fn not_closed() -> PyError {
    type_error("Portable authored evidence requires a closed AST value.")
}

/// The codec's node objects in id order (preorder of first visits).
fn codec_nodes<'v>(value: &'v json::Value, out: &mut Vec<&'v json::Value>) {
    match value {
        json::Value::Object(pairs) => {
            if let Some((json::Key::Str(key), json::Value::Str(name))) = pairs.first()
                && key.as_str() == Some("$")
                && !NOT_NODES.contains(&name.as_str().unwrap_or(""))
            {
                out.push(value);
            }
            for (_, item) in pairs {
                codec_nodes(item, out);
            }
        }
        json::Value::Array(items) => items.iter().for_each(|item| codec_nodes(item, out)),
        _ => {}
    }
}

/// `_authored_data` of one codec value (`key` is the field that holds it: a `Span` field is
/// `span` or `*_span`).
fn authored(
    value: &json::Value,
    key: Option<&str>,
    nodes: &[&json::Value],
    module_path: &pyvalue::PyStr,
    include_occurrence: bool,
) -> R<json::Value> {
    use json::{Key, Value as J};
    let str_key = |name: &str| Key::Str(name.into());
    Ok(match value {
        J::Object(pairs) => {
            let Some((Key::Str(first), tag)) = pairs.first() else {
                return Err(not_closed());
            };
            match first.as_str() {
                Some("$ref") => {
                    let J::Int(id) = tag else {
                        return Err(not_closed());
                    };
                    let node = id
                        .decimal_unlimited()
                        .parse::<usize>()
                        .ok()
                        .and_then(|id| nodes.get(id))
                        .ok_or_else(not_closed)?;
                    authored(node, key, nodes, module_path, include_occurrence)?
                }
                Some("$") => {
                    let J::Str(name) = tag else {
                        return Err(not_closed());
                    };
                    if NOT_NODES.contains(&name.as_str().unwrap_or("")) {
                        return Err(not_closed());
                    }
                    let mut out = vec![(str_key("node"), J::Str(name.clone()))];
                    for (field, item) in &pairs[1..] {
                        let Key::Str(field_name) = field else {
                            return Err(not_closed());
                        };
                        let field_name = field_name.as_str().unwrap_or("");
                        // Inlined arguments are not a dataclass field.
                        if field_name == "$inlined" {
                            continue;
                        }
                        out.push((
                            field.clone(),
                            authored(
                                item,
                                Some(field_name),
                                nodes,
                                module_path,
                                include_occurrence,
                            )?,
                        ));
                    }
                    J::Object(out)
                }
                // A number written with a dot: its digits.
                Some("decimal") => J::Object(vec![(str_key("decimal_text"), tag.clone())]),
                // A date or datetime literal: not a closed AST value.
                _ => return Err(not_closed()),
            }
        }
        J::Array(items) if key.is_some_and(|k| k == "span" || k.ends_with("_span")) => {
            let [_, line, column, end_line, end_column, occurrence] = items.as_slice() else {
                return Err(not_closed());
            };
            let mut out = vec![
                (str_key("path"), J::Str(module_path.into())),
                (str_key("line"), line.clone()),
                (str_key("column"), column.clone()),
                (str_key("end_line"), end_line.clone()),
                (str_key("end_column"), end_column.clone()),
            ];
            if include_occurrence {
                out.push((str_key("occurrence"), occurrence.clone()));
            }
            J::Object(out)
        }
        J::Array(items) => J::Array(
            items
                .iter()
                .map(|item| authored(item, None, nodes, module_path, include_occurrence))
                .collect::<R<Vec<_>>>()?,
        ),
        J::Float(x) => J::Object(vec![(
            str_key("float_hex"),
            J::Str(pyvalue::float::hex(*x).as_str().into()),
        )]),
        other => other.clone(),
    })
}

/// py: `_project/project_query_block_ir_inspection.py:2711` (of one AST node, or `None`; the
/// node's fields are read through the `pietto-ast-1` codec, whose `$ref`s are expanded again).
pub fn _authored_data(
    ast: &Ast,
    value: Option<NodeId>,
    module_path: &pyvalue::PyStr,
    include_occurrence: bool,
) -> R<json::Value> {
    let Some(raw) = value else {
        return Ok(json::Value::Null);
    };
    let text =
        encode_document(ast, Some(raw)).unwrap_or_else(|error| panic!("RecursionError: {error}"));
    let document = json_read::loads(
        &pyvalue::PyStr::from(text.trim_end_matches('\n')),
        &mut Hooks::default(),
    )?;
    let json::Value::Object(pairs) = &document else {
        unreachable!("the codec writes an object")
    };
    let root = &pairs[1].1;
    let mut nodes = Vec::new();
    codec_nodes(root, &mut nodes);
    authored(root, None, &nodes, module_path, include_occurrence)
}

/// `json.dumps(value, ensure_ascii=False, allow_nan=False, separators=(",", ":"))`.
fn dumps_authored(value: &json::Value) -> R<pyvalue::PyStr> {
    json::dumps(
        value,
        &json::DumpsOptions {
            ensure_ascii: false,
            sort_keys: false,
            allow_nan: false,
            compact: true,
        },
    )
}

/// py: `_project/project_query_block_ir_inspection.py:2750`
pub fn _authored_text(
    ast: &Ast,
    value: Option<NodeId>,
    module_path: &pyvalue::PyStr,
) -> R<pyvalue::PyStr> {
    dumps_authored(&_authored_data(ast, value, module_path, false)?)
}

/// The record families' `syntax(value, path)`: the pure text of the authored data with occurrences.
fn syntax(ast: &Ast, value: impl Into<Option<NodeId>>, path: &pyvalue::PyStr) -> R<Value> {
    Ok(project_query_block_ir_pure_text(dumps_authored(
        &_authored_data(ast, value.into(), path, true)?,
    )?))
}

/// `node.span.path or fallback`.
fn span_path<'a>(ast: &'a Ast, node: NodeId, fallback: &'a pyvalue::PyStr) -> &'a pyvalue::PyStr {
    ast.node(node)
        .span()
        .and_then(|span| span.path.as_deref())
        .filter(|path| !path.is_empty())
        .unwrap_or(fallback)
}

/// `call_refs[id(call)]`-style lookups: the position of `subject` among `values` by identity.
fn id_position<T: PyId>(values: &[T], subject: &impl PyId) -> usize {
    let id = subject.py_id();
    values
        .iter()
        .position(|value| value.py_id() == id)
        .expect("KeyError: the identity map holds every retained value")
}

/// py: `_project/project_query_block_ir_inspection.py:2759`
pub fn _predicate_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
    ast: &Ast,
) -> R<()> {
    use pietto_project_core::_project::project_relationship_predicates::ProjectPredicateArgumentBinding as B;
    let expressions = &inspection.predicate_expressions;
    let call_values = &inspection.predicate_calls;
    let expression_ref =
        |value| _portable_ref(Domain::PredicateExpression, id_position(expressions, value));
    let call_ref = |value| _portable_ref(Domain::PredicateCall, id_position(call_values, value));
    let equalities = &inspection.predicate_equalities;
    let equality_ref =
        |value| _portable_ref(Domain::PredicateEquality, id_position(equalities, value));
    let matches = &inspection.predicate_key_matches;
    let match_ref = |value| _portable_ref(Domain::PredicateKeyMatch, id_position(matches, value));
    let mut joined: Vec<_> = inspection.algebra_joins.clone();
    joined.sort_by_key(|value| value.node.r#ref.position);
    joined.retain(|value| _inspected_condition(&value.condition));
    let input_keys: Vec<_> = joined
        .iter()
        .flat_map(|value| {
            value
                .condition
                .match_inputs
                .iter()
                .flat_map(move |(binding, properties)| {
                    properties.keys.iter().enumerate().map(move |(i, key)| {
                        (value.condition.clone(), binding.clone(), i, key.clone())
                    })
                })
        })
        .collect();
    let join_ref = |condition: &Arc<ProjectJoinCondition>| -> R<Value> {
        let values: Vec<_> = joined
            .iter()
            .filter(|v| Arc::ptr_eq(&v.condition, condition))
            .collect();
        if values.len() != 1 {
            return Err(value_error(
                "Predicate proof requires one exact JOIN image.",
            ));
        }
        Ok(rt(&*values[0].node.r#ref))
    };
    let key_ref = |condition: &Arc<ProjectJoinCondition>,
                   binding: &Arc<
        pietto_project_core::_project::project_relationship_uses::ProjectRelationBindingOccurrence,
    >,
                   key: &Arc<ProjectIROutputCandidateKey>|
     -> R<PortableRef> {
        let positions: Vec<_> = input_keys
            .iter()
            .enumerate()
            .filter(|(_, (c, b, _, k))| {
                Arc::ptr_eq(c, condition) && Arc::ptr_eq(b, binding) && Arc::ptr_eq(k, key)
            })
            .map(|(i, _)| i)
            .collect();
        if positions.len() != 1 {
            return Err(value_error(
                "Predicate key proof requires one exact input key.",
            ));
        }
        Ok(_portable_ref(Domain::PredicateInputKey, positions[0]))
    };
    for value in expressions {
        let path = &value.owner.identity.module_path;
        let role = match ast.kind(value.context).name() {
            "JoinOnClause" => "on",
            "WhereClause" => "where",
            "SelectItem" => "select",
            "LetBinding" => "let",
            other => panic!("KeyError: <class 'pietto.ast_nodes.{other}'>"),
        };
        _record(
            records,
            Kind::PredicateExpression,
            vec![
                ("ref", one(expression_ref(value))),
                ("owner", one(_owner_ref(inspection, &value.owner)?)),
                ("role", enumeration(role)),
                ("context", syntax(ast, value.context, path)?),
                ("authored", syntax(ast, value.authored.raw(), path)?),
                ("normalized", syntax(ast, value.expression.raw(), path)?),
                ("calls", refs(value.calls.iter().map(call_ref).collect())),
            ],
        );
    }
    for value in expressions {
        let path = &value.owner.identity.module_path;
        for call in &value.calls {
            let declaration = call.template.declaration.raw();
            let template_path = span_path(ast, declaration, path);
            let shapes = call
                .template
                .parameter_shapes
                .iter()
                .map(|shape| {
                    dumps_authored(&_authored_data(
                        ast,
                        Some(shape.raw()),
                        span_path(ast, shape.raw(), path),
                        true,
                    )?)
                })
                .collect::<R<Vec<_>>>()?;
            let mandatory = call
                .mandatory_equalities
                .iter()
                .map(|equality| {
                    dumps_authored(&_authored_data(ast, Some(equality.raw()), path, true)?)
                })
                .collect::<R<Vec<_>>>()?;
            _record(
                records,
                Kind::PredicateCall,
                vec![
                    ("ref", one(call_ref(call))),
                    ("expression", one(expression_ref(value))),
                    ("ordinal", integer(call.ordinal)),
                    ("call", syntax(ast, call.call.raw(), path)?),
                    ("template", syntax(ast, declaration, template_path)?),
                    ("shapes", project_query_block_ir_pure_texts(shapes)),
                    ("expanded", syntax(ast, call.expanded.raw(), path)?),
                    ("mandatory", project_query_block_ir_pure_texts(mandatory)),
                ],
            );
        }
    }
    for value in expressions {
        let path = &value.owner.identity.module_path;
        for (call, bindings) in crate::py::zip_strict(&value.calls, &value.argument_bindings)? {
            for (i, (argument, binding)) in crate::py::zip_strict(&call.arguments, bindings)?
                .into_iter()
                .enumerate()
            {
                let (ordinal, target_owner) = match binding {
                    B::ProjectAnyRowBinding(b) => (0, b.target()),
                    B::ProjectRelationBindingOccurrence(b) => (
                        b.identity.binding_position,
                        b.target
                            .as_ref()
                            .map(|symbol| symbol.target_occurrence.clone()),
                    ),
                    B::ProjectResolvedModuleRelationReference(b) => {
                        (0, Some(b.target_symbol.target_occurrence.clone()))
                    }
                };
                let Some(target_owner) = target_owner else {
                    return Err(value_error(
                        "Predicate argument lost its resolved relation target.",
                    ));
                };
                let relation = union_raw!(
                    argument.relation,
                    pietto_semantic::py::SourceDefOrTableDefOrQueryDef {
                        SourceDef,
                        TableDef,
                        QueryDef
                    }
                );
                let shape = argument.shape.raw();
                _record(
                    records,
                    Kind::PredicateArgument,
                    vec![
                        ("call", one(call_ref(call))),
                        ("ordinal", index(i)),
                        ("binding", integer(ordinal)),
                        ("target", one(_owner_ref(inspection, &target_owner)?)),
                        (
                            "parameter",
                            syntax(
                                ast,
                                argument.parameter.raw(),
                                span_path(ast, call.template.declaration.raw(), path),
                            )?,
                        ),
                        ("argument", syntax(ast, argument.argument.raw(), path)?),
                        ("occurrence", syntax(ast, argument.occurrence, path)?),
                        (
                            "relation",
                            syntax(ast, relation, span_path(ast, relation, path))?,
                        ),
                        ("shape", syntax(ast, shape, span_path(ast, shape, path))?),
                    ],
                );
            }
        }
    }
    for value in &joined {
        let condition = &value.condition;
        let predicate = condition.environment.predicate_expression.as_ref();
        let keys = condition
            .match_inputs
            .iter()
            .flat_map(|(b, p)| p.keys.iter().map(move |k| key_ref(condition, b, k)))
            .collect::<R<Vec<_>>>()?;
        _record(
            records,
            Kind::PredicateJoin,
            vec![
                ("node", join_ref(condition)?),
                (
                    "expression",
                    _optional_ref(if _recorded_predicate(predicate) {
                        predicate.map(expression_ref)
                    } else {
                        None
                    }),
                ),
                (
                    "equalities",
                    refs(
                        condition
                            .mandatory_equalities
                            .iter()
                            .map(equality_ref)
                            .collect(),
                    ),
                ),
                (
                    "bindings",
                    project_query_block_ir_pure_integers(
                        condition
                            .match_inputs
                            .iter()
                            .map(|(b, _)| i128::from(b.identity.binding_position))
                            .collect(),
                    ),
                ),
                (
                    "key_counts",
                    project_query_block_ir_pure_integers(
                        condition
                            .match_inputs
                            .iter()
                            .map(|(_, p)| p.keys.len() as i128)
                            .collect(),
                    ),
                ),
                ("keys", refs(keys)),
                (
                    "matches",
                    refs(condition.key_matches.iter().map(match_ref).collect()),
                ),
            ],
        );
    }
    for equality in equalities {
        let condition = upgrade(&equality.condition);
        _record(
            records,
            Kind::PredicateEquality,
            vec![
                ("ref", one(equality_ref(equality))),
                ("node", join_ref(&condition)?),
                ("position", integer(equality.conjunct_position)),
                (
                    "comparison",
                    syntax(
                        ast,
                        equality.comparison.raw(),
                        &condition.r#use.owner.identity.module_path,
                    )?,
                ),
                (
                    "left_binding",
                    integer(equality.left.binding.identity.binding_position),
                ),
                (
                    "left_field",
                    integer(equality.left.input_field.field_position()),
                ),
                (
                    "right_binding",
                    integer(equality.right.binding.identity.binding_position),
                ),
                (
                    "right_field",
                    integer(equality.right.input_field.field_position()),
                ),
                ("calls", refs(equality.calls.iter().map(call_ref).collect())),
            ],
        );
    }
    for (i, (condition, binding, ordinal, key)) in input_keys.iter().enumerate() {
        _record(
            records,
            Kind::PredicateInputKey,
            vec![
                ("ref", one(_portable_ref(Domain::PredicateInputKey, i))),
                ("node", join_ref(condition)?),
                ("binding", integer(binding.identity.binding_position)),
                ("ordinal", index(*ordinal)),
                ("strength", enumeration(key.strength.value())),
                (
                    "class_sizes",
                    project_query_block_ir_pure_integers(
                        key.determinants
                            .iter()
                            .map(|g| g.members.len() as i128)
                            .collect(),
                    ),
                ),
                (
                    "fields",
                    project_query_block_ir_pure_integers(
                        key.determinants
                            .iter()
                            .flat_map(|g| g.members.iter().map(|m| i128::from(m.field_position)))
                            .collect(),
                    ),
                ),
            ],
        );
    }
    for key_match in matches {
        let condition = upgrade(&key_match.condition);
        _record(
            records,
            Kind::PredicateKeyMatch,
            vec![
                ("ref", one(match_ref(key_match))),
                ("node", join_ref(&condition)?),
                (
                    "key",
                    one(key_ref(&condition, &key_match.binding, &key_match.key)?),
                ),
                (
                    "equalities",
                    refs(key_match.equalities.iter().map(equality_ref).collect()),
                ),
                ("minimum", enumeration(key_match.minimum.value())),
                ("maximum", enumeration(key_match.maximum.value())),
            ],
        );
    }
    Ok(())
}

/// A weak back-reference's target (alive while the inspection holds its root).
fn upgrade<T>(weak: &std::sync::Weak<T>) -> Arc<T> {
    weak.upgrade().expect("the back-reference's owner is alive")
}

/// py: `_project/project_query_block_ir_inspection.py:3043`
pub fn _existence_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
    ast: &Ast,
) -> R<()> {
    for (i, r#use) in inspection.existence_uses.iter().enumerate() {
        let owners: Vec<_> = inspection
            .owners
            .iter()
            .filter(|owner| occ_def_raw(&owner.definition) == r#use.owner.raw())
            .collect();
        if owners.len() != 1 {
            return Err(value_error("Inter-JOIN ANY requires one exact owner."));
        }
        let owner = owners[0];
        let path = &owner.identity.module_path;
        let matches: Vec<_> = inspection
            .algebra_joins
            .iter()
            .filter(|join| {
                join.condition.r#use.clause == r#use.clause
                    && Arc::ptr_eq(&join.condition.r#use.owner, owner)
            })
            .collect();
        if matches.len() > 1 {
            return Err(value_error(
                "Inter-JOIN ANY cannot have multiple JOIN images.",
            ));
        }
        _record(
            records,
            Kind::ExistenceUse,
            vec![
                ("ref", one(_portable_ref(Domain::ExistenceUse, i))),
                ("owner", one(_owner_ref(inspection, owner)?)),
                (
                    "authored_owner",
                    syntax(ast, r#use.authored_owner.raw(), path)?,
                ),
                (
                    "context",
                    syntax(
                        ast,
                        union_raw!(
                            r#use.context,
                            pietto_semantic::py::JoinFilterClauseOrWhereClause {
                                JoinFilterClause,
                                WhereClause
                            }
                        ),
                        path,
                    )?,
                ),
                ("any", syntax(ast, r#use.expression.raw(), path)?),
                ("clause", syntax(ast, r#use.clause.raw(), path)?),
                ("input_ordinal", integer(r#use.input_ordinal)),
                ("preceding_join_count", integer(r#use.preceding_join_count)),
                (
                    "node",
                    matches
                        .first()
                        .map_or(PROJECT_QUERY_BLOCK_IR_PURE_ABSENT, |join| {
                            rt(&*join.node.r#ref)
                        }),
                ),
            ],
        );
    }
    Ok(())
}

/// py: `_project/project_query_block_ir_inspection.py:3097`
pub fn _scalar_any_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
    ast: &Ast,
) -> R<()> {
    use pietto_project_core::py::ProjectAnyFieldOrProjectAnyLetValue as Candidate;
    use pietto_project_core::py::ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c as FieldBinding;
    let uses = &inspection.scalar_existence_uses;
    let values = &inspection.scalar_existence_values;
    let use_ref = |i| _portable_ref(Domain::ScalarAnyUse, i);
    let value_ref = |i| _portable_ref(Domain::ScalarAnyValue, i);
    let fields: Vec<_> = values
        .iter()
        .flat_map(|value| {
            value
                .fields
                .iter()
                .enumerate()
                .map(move |(i, item)| (value, i, item))
        })
        .collect();
    let references: Vec<_> = values
        .iter()
        .flat_map(|value| {
            value
                .references
                .iter()
                .enumerate()
                .map(move |(i, item)| (value, i, item))
        })
        .collect();
    let candidates: Vec<_> = references
        .iter()
        .flat_map(|(_, _, reference)| {
            reference
                .candidates
                .iter()
                .enumerate()
                .map(move |(i, item)| (*reference, i, item))
        })
        .collect();
    let field_ref = |i| _portable_ref(Domain::ScalarAnyField, i);
    let reference_ref = |i| _portable_ref(Domain::ScalarAnyReference, i);
    let candidate_ref = |i| _portable_ref(Domain::ScalarAnyCandidate, i);
    let optional_owner = |owner: Option<Arc<ProjectDeclarationOccurrence>>| -> R<Value> {
        Ok(match owner {
            None => PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
            Some(owner) => one(_owner_ref(inspection, &owner)?),
        })
    };
    let field_path = |field: Option<NodeId>, fallback: &pyvalue::PyStr| -> R<pyvalue::PyStr> {
        let Some(field) = field else {
            return Ok(fallback.clone());
        };
        let mut matches = Vec::new();
        for module in &inspection.root.completed.semantic_result.modules {
            let Some(parsed) = &module.parsed_input else {
                continue;
            };
            for definition in &ast.get(parsed.script).definitions {
                if let Definition::ShapeDef(shape) = definition
                    && ast
                        .get(*shape)
                        .fields()
                        .iter()
                        .any(|candidate| candidate.raw() == field)
                {
                    matches.push(module.path.clone());
                }
            }
        }
        if matches.len() != 1 {
            return Err(value_error(
                "ANY field definition requires one exact declaring module.",
            ));
        }
        Ok(matches.swap_remove(0))
    };
    let parents_of = |value: &Arc<ProjectAnyValue>| -> Vec<usize> {
        values
            .iter()
            .enumerate()
            .filter(|(_, parent)| parent.nested.iter().any(|child| Arc::ptr_eq(child, value)))
            .map(|(j, _)| j)
            .collect()
    };
    for (i, r#use) in uses.iter().enumerate() {
        let owner = inspection
            .owners
            .iter()
            .find(|owner| occ_def_raw(&owner.definition) == r#use.owner.raw())
            .expect("StopIteration: a scalar ANY use has its owner");
        let path = &owner.identity.module_path;
        let related: Vec<_> = values
            .iter()
            .enumerate()
            .filter(|(_, value)| Arc::ptr_eq(&value.input.binding.origin, r#use))
            .map(|(j, _)| value_ref(j))
            .collect();
        _record(
            records,
            Kind::ScalarAnyUse,
            vec![
                ("ref", one(use_ref(i))),
                ("owner", one(_owner_ref(inspection, owner)?)),
                (
                    "authored",
                    syntax(ast, r#use.authored_expression.raw(), path)?,
                ),
                (
                    "authored_owner",
                    syntax(ast, r#use.authored_owner.raw(), path)?,
                ),
                (
                    "authored_context",
                    syntax(ast, r#use.authored_context, path)?,
                ),
                ("current", syntax(ast, r#use.expression.raw(), path)?),
                ("context", syntax(ast, r#use.context, path)?),
                ("owner_definition", syntax(ast, r#use.owner.raw(), path)?),
                ("authored_prefix", integer(r#use.authored_join_count)),
                ("current_prefix", integer(r#use.join_prefix_count)),
                ("values", refs(related)),
            ],
        );
    }
    for (i, value) in values.iter().enumerate() {
        let use_index = _position(uses, &value.input.binding.origin, "scalar ANY origin")?;
        let parents = parents_of(value);
        if parents.len() > 1 {
            return Err(value_error(
                "Scalar ANY scope cannot have multiple parents.",
            ));
        }
        let path = &value.input.binding.owner.identity.module_path;
        let local_fields: Vec<_> = fields
            .iter()
            .enumerate()
            .filter(|(_, (owner, _, _))| Arc::ptr_eq(owner, value))
            .map(|(j, _)| field_ref(j))
            .collect();
        let local_refs: Vec<_> = references
            .iter()
            .enumerate()
            .filter(|(_, (owner, _, _))| Arc::ptr_eq(owner, value))
            .map(|(j, _)| reference_ref(j))
            .collect();
        let nested = value
            .nested
            .iter()
            .map(|child| Ok(value_ref(_position(values, child, "nested ANY value")?)))
            .collect::<R<Vec<_>>>()?;
        let input_names: Vec<pyvalue::PyStr> = match &value.input.schema {
            Some(schema) if !schema.is_unknown => {
                schema.fields.keys().map(|k| k.as_str().into()).collect()
            }
            _ => Vec::new(),
        };
        _record(
            records,
            Kind::ScalarAnyValue,
            vec![
                ("ref", one(value_ref(i))),
                ("use", one(use_ref(use_index))),
                (
                    "parent",
                    parents
                        .first()
                        .map_or(PROJECT_QUERY_BLOCK_IR_PURE_ABSENT, |j| one(value_ref(*j))),
                ),
                ("target", optional_owner(value.input.binding.target())?),
                ("context", syntax(ast, value.context, path)?),
                ("expression", syntax(ast, value.expression.raw(), path)?),
                ("type", text(&value.value_type.resolved_type.name)),
                (
                    "nullability",
                    enumeration(value.value_type.nullability.value()),
                ),
                ("field_count", index(local_fields.len())),
                (
                    "input_names",
                    project_query_block_ir_pure_texts(input_names),
                ),
                ("fields", refs(local_fields)),
                ("reference_count", index(local_refs.len())),
                ("references", refs(local_refs)),
                ("nested", refs(nested)),
            ],
        );
    }
    for (i, (value, ordinal, item)) in fields.iter().enumerate() {
        let value_index = _position(values, *value, "ANY value")?;
        let path = &value.input.binding.owner.identity.module_path;
        let evidence = item.evidence();
        let value_type = item.value_type();
        let definition = evidence.field_def.map(|f| f.raw());
        _record(
            records,
            Kind::ScalarAnyField,
            vec![
                ("ref", one(field_ref(i))),
                ("value", one(value_ref(value_index))),
                ("ordinal", index(*ordinal)),
                ("name", text(&evidence.name)),
                ("type", text(&value_type.resolved_type.name)),
                ("nullability", enumeration(value_type.nullability.value())),
                (
                    "definition",
                    syntax(ast, definition, &field_path(definition, path)?)?,
                ),
            ],
        );
    }
    let reference_items: Vec<_> = references
        .iter()
        .map(|(_, _, item)| Arc::clone(item))
        .collect();
    for (i, (value, ordinal, item)) in references.iter().enumerate() {
        let value_index = _position(values, *value, "ANY value")?;
        let path = &value.input.binding.owner.identity.module_path;
        let local: Vec<_> = candidates
            .iter()
            .enumerate()
            .filter(|(_, (owner, _, _))| Arc::ptr_eq(owner, item))
            .map(|(j, _)| candidate_ref(j))
            .collect();
        _record(
            records,
            Kind::ScalarAnyReference,
            vec![
                ("ref", one(reference_ref(i))),
                ("value", one(value_ref(value_index))),
                ("ordinal", index(*ordinal)),
                (
                    "expression",
                    syntax(
                        ast,
                        union_raw!(
                            item.expression,
                            pietto_project_core::py::NameExprOrDottedNameExpr {
                                NameExpr,
                                DottedNameExpr
                            }
                        ),
                        path,
                    )?,
                ),
                ("candidate_count", index(local.len())),
                ("candidates", refs(local)),
            ],
        );
    }
    for (i, (reference, ordinal, item)) in candidates.iter().enumerate() {
        let reference_index = _position(&reference_items, *reference, "ANY reference")?;
        let value = references[reference_index].0;
        let path = &value.input.binding.owner.identity.module_path;
        let mut local = None;
        let mut target = None;
        let mut position = None;
        let mut field_position = None;
        let mut let_expression = None;
        let mut input_names: Vec<pyvalue::PyStr> = Vec::new();
        let (kind, binding, name, field, field_name, value_type, field_module_path) = match item {
            Candidate::ProjectAnyLetValue(let_value) => {
                let_expression = Some(let_value.expression.raw());
                let binding_name = ast.get(let_value.binding).name.clone();
                (
                    "let",
                    Some(let_value.binding.raw()),
                    binding_name.clone(),
                    Some(let_value.binding.raw()),
                    binding_name,
                    let_value.value_type.clone(),
                    path.clone(),
                )
            }
            Candidate::ProjectAnyField(any_field) => {
                let evidence = any_field.evidence();
                let field = evidence.field_def.map(|f| f.raw());
                let binding = match &any_field.binding {
                    FieldBinding::ProjectAnyRowBinding(row) => {
                        local = Some(row.origin.clone());
                        target = row.target();
                        let mut scope = value.clone();
                        let mut visited = std::collections::HashSet::new();
                        while !Arc::ptr_eq(&scope.input.binding, row) {
                            if !visited.insert(scope.py_id()) {
                                return Err(value_error(
                                    "Scalar ANY scope cannot contain a cycle.",
                                ));
                            }
                            let parents = parents_of(&scope);
                            if parents.len() != 1 {
                                return Err(value_error(
                                    "Scalar ANY capture requires an exact enclosing scope.",
                                ));
                            }
                            scope = values[parents[0]].clone();
                        }
                        let positions: Vec<_> = scope
                            .fields
                            .iter()
                            .enumerate()
                            .filter(|(_, field_value)| {
                                Arc::ptr_eq(&field_value.evidence(), &evidence)
                            })
                            .map(|(j, _)| j)
                            .collect();
                        if positions.len() != 1 {
                            return Err(value_error(
                                "Scalar ANY capture requires one exact producer field.",
                            ));
                        }
                        position = Some(positions[0] as i64);
                        field_position = Some(positions[0] as i64);
                        input_names = scope
                            .fields
                            .iter()
                            .map(|f| f.evidence().name.as_str().into())
                            .collect();
                        Some(row.expression(ast).raw())
                    }
                    FieldBinding::ProjectRelationBindingOccurrence(occurrence) => {
                        target = occurrence
                            .target
                            .as_ref()
                            .map(|symbol| symbol.target_occurrence.clone());
                        position = Some(occurrence.identity.binding_position);
                        Some(union_raw!(
                            occurrence.site,
                            pietto_project_core::py::FromClauseOrJoinClause {
                                FromClause,
                                JoinClause
                            }
                        ))
                    }
                    FieldBinding::ProjectResolvedModuleRelationReference(reference) => {
                        target = Some(reference.target_symbol.target_occurrence.clone());
                        position = Some(0);
                        Some(reference.reference.from_clause.raw())
                    }
                };
                if local.is_none() {
                    let matching: Vec<_> = inspection
                        .root
                        .completed
                        .effective_outputs
                        .entries
                        .iter()
                        .filter(|entry| {
                            target
                                .as_ref()
                                .is_some_and(|t| Arc::ptr_eq(&entry.owner(), t))
                        })
                        .collect();
                    if matching.len() != 1 {
                        return Err(value_error(
                            "Scalar ANY capture requires one exact input producer.",
                        ));
                    }
                    let source_schema = entry_schema(matching[0])?;
                    input_names = source_schema
                        .fields
                        .keys()
                        .map(|k| k.as_str().into())
                        .collect();
                    let positions: Vec<_> = source_schema
                        .fields
                        .values()
                        .enumerate()
                        .filter(|(_, source)| Arc::ptr_eq(source, &evidence))
                        .map(|(j, _)| j)
                        .collect();
                    if positions.len() != 1 {
                        return Err(value_error(
                            "Scalar ANY capture lost its exact input field identity.",
                        ));
                    }
                    field_position = Some(positions[0] as i64);
                }
                (
                    "field",
                    binding,
                    any_field.binding_name(ast),
                    field,
                    evidence.name.clone(),
                    any_field.value_type(),
                    field_path(field, path)?,
                )
            }
        };
        _record(
            records,
            Kind::ScalarAnyCandidate,
            vec![
                ("ref", one(candidate_ref(i))),
                ("reference", one(reference_ref(reference_index))),
                ("ordinal", index(*ordinal)),
                ("kind", enumeration(kind)),
                ("binding", syntax(ast, binding, path)?),
                ("name", text(&name)),
                ("field_name", text(&field_name)),
                ("type", text(&value_type.resolved_type.name)),
                ("nullability", enumeration(value_type.nullability.value())),
                ("field", syntax(ast, field, &field_module_path)?),
                (
                    "local",
                    match local {
                        None => PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
                        Some(local) => one(use_ref(_position(uses, &local, "ANY local binding")?)),
                    },
                ),
                ("target", optional_owner(target)?),
                ("position", _optional_integer(position)),
                ("field_position", _optional_integer(field_position)),
                (
                    "input_names",
                    project_query_block_ir_pure_texts(input_names),
                ),
                (
                    "let_expression",
                    match let_expression {
                        None => PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
                        Some(expression) => syntax(ast, expression, path)?,
                    },
                ),
            ],
        );
    }
    Ok(())
}

/// `_entry_schema(entry)` of a completion entry (a terminal is not a concrete entry: Python's
/// `_entry_schema` then reads attributes it lacks).
fn entry_schema(
    entry: &ProjectEffectiveOutputCompletionEntry,
) -> R<Arc<pietto_project_core::_project::model::ProjectRowSchema>> {
    use ProjectEffectiveOutputCompletionEntry as E;
    use pietto_project_core::_project::project_final_outputs::{
        _entry_schema, ProjectConcreteEffectiveOutputEntry as C,
    };
    let concrete = match entry {
        E::ProjectExistingEffectiveOutput(e) => C::ProjectExistingEffectiveOutput(e.clone()),
        E::ProjectCompletedEffectiveOutput(e) => C::ProjectCompletedEffectiveOutput(e.clone()),
        E::ProjectCompletedSetOutput(e) => C::ProjectCompletedSetOutput(e.clone()),
        E::ProjectCompletedValuesOutput(e) => C::ProjectCompletedValuesOutput(e.clone()),
        _ => panic!("AttributeError: a terminal entry has no schema"),
    };
    Ok(_entry_schema(&concrete))
}

/// py: `_project/project_query_block_ir_inspection.py:3435`
pub fn _predicate_any_scope_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
    ast: &Ast,
) -> R<()> {
    let uses = &inspection.scalar_existence_uses;
    for (index_, record) in inspection.predicate_expressions.iter().enumerate() {
        let path = &record.owner.identity.module_path;
        for (ordinal, binding) in record.any_bindings.iter().enumerate() {
            let expression = binding.expression(ast);
            let images: Vec<_> = record
                .any_expressions
                .iter()
                .filter(|(before, _)| *before == expression)
                .map(|(_, after)| *after)
                .collect();
            if images.len() != 1 {
                return Err(value_error(
                    "Predicate ANY requires one exact normalized image.",
                ));
            }
            let origin = _position(uses, &binding.origin, "ANY predicate scope origin")?;
            let read = &binding.resolution.read;
            let target = binding.target();
            _record(
                records,
                Kind::PredicateAnyScope,
                vec![
                    (
                        "expression",
                        one(_portable_ref(Domain::PredicateExpression, index_)),
                    ),
                    ("ordinal", index(ordinal)),
                    ("use", one(_portable_ref(Domain::ScalarAnyUse, origin))),
                    (
                        "target",
                        match &target {
                            None => PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
                            Some(target) => one(_owner_ref(inspection, target)?),
                        },
                    ),
                    (
                        "relation",
                        match &target {
                            None => PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
                            Some(target) => syntax(
                                ast,
                                occ_def_raw(&target.definition),
                                &target.identity.module_path,
                            )?,
                        },
                    ),
                    ("position", enumeration(read.position.value())),
                    ("container_ordinal", integer(read.container_ordinal)),
                    ("read_ordinal", integer(read.ordinal)),
                    ("before", syntax(ast, expression.raw(), path)?),
                    ("after", syntax(ast, images[0].raw(), path)?),
                ],
            );
        }
    }
    Ok(())
}

/// `_authored_data(span, module_path, include_occurrence=...)` of a bare `Span`.
fn span_data(
    span: &pietto_ast::ast_nodes::Span,
    module_path: &pyvalue::PyStr,
    include_occurrence: bool,
) -> json::Value {
    let int = |n: u32| json::Value::Int(i64::from(n).into());
    let mut out = vec![
        (
            json::Key::Str("path".into()),
            json::Value::Str(module_path.into()),
        ),
        (json::Key::Str("line".into()), int(span.line)),
        (json::Key::Str("column".into()), int(span.column)),
        (json::Key::Str("end_line".into()), int(span.end_line)),
        (json::Key::Str("end_column".into()), int(span.end_column)),
    ];
    if include_occurrence {
        out.push((json::Key::Str("occurrence".into()), int(span.occurrence)));
    }
    json::Value::Object(out)
}

/// `json.dumps` of a dict built here, as `_algebra_records` writes it.
fn object(pairs: Vec<(&str, json::Value)>) -> json::Value {
    json::Value::Object(
        pairs
            .into_iter()
            .map(|(k, v)| (json::Key::Str(k.into()), v))
            .collect(),
    )
}

/// py: `_project/project_query_block_ir_inspection.py:3512`
pub fn _algebra_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
    ast: &Ast,
) -> R<()> {
    let int = |n: i64| json::Value::Int(n.into());
    let mut joins = inspection.algebra_joins.clone();
    joins.sort_by_key(|item| item.node.r#ref.position);
    for joined in &joins {
        let condition = &joined.condition;
        let join_use = &condition.r#use;
        let path = &join_use.owner.identity.module_path;
        _record(
            records,
            Kind::Algebra,
            vec![
                ("node", rt(&*joined.node.r#ref)),
                ("owner", one(_owner_ref(inspection, &join_use.owner)?)),
                ("output", rt(&*joined.output.occurrence.r#ref)),
                ("kind", enumeration(join_use.kind(ast).value())),
                (
                    "inputs",
                    refs(
                        joined
                            .inputs
                            .iter()
                            .map(|item| _runtime_ref(&*item.r#use.r#ref))
                            .collect(),
                    ),
                ),
                (
                    "span",
                    project_query_block_ir_pure_text(dumps_authored(&span_data(
                        &ast.get(join_use.clause).span,
                        path,
                        false,
                    ))?),
                ),
            ],
        );
    }
    for joined in &joins {
        let condition = &joined.condition;
        let module_path = &condition.r#use.owner.identity.module_path;
        let references = condition
            .references
            .iter()
            .map(|reference| {
                let candidates = reference
                    .candidates
                    .iter()
                    .map(|candidate| {
                        let evidence = candidate.input_field.evidence();
                        object(vec![
                            ("position", int(candidate.position)),
                            ("binding", int(candidate.binding.identity.binding_position)),
                            (
                                "field_position",
                                int(candidate.input_field.field_position()),
                            ),
                            ("name", json::Value::Str(evidence.name.as_str().into())),
                            (
                                "nullability",
                                json::Value::Str(candidate.nullability.value().into()),
                            ),
                            (
                                "type",
                                json::Value::Str(evidence.resolved_type.name.as_str().into()),
                            ),
                        ])
                    })
                    .collect();
                dumps_authored(&object(vec![
                    ("position", int(reference.position)),
                    (
                        "expression",
                        _authored_data(
                            ast,
                            Some(union_raw!(
                                reference.expression,
                                pietto_project_core::py::NameExprOrDottedNameExpr {
                                    NameExpr,
                                    DottedNameExpr
                                }
                            )),
                            module_path,
                            false,
                        )?,
                    ),
                    ("state", json::Value::Str(reference.state.value().into())),
                    (
                        "binding_candidates",
                        json::Value::Array(
                            reference
                                .binding_candidates
                                .iter()
                                .map(|b| int(b.identity.binding_position))
                                .collect(),
                        ),
                    ),
                    ("candidates", json::Value::Array(candidates)),
                    (
                        "target",
                        reference
                            .target
                            .as_ref()
                            .map_or(json::Value::Null, |t| int(t.position)),
                    ),
                ]))
            })
            .collect::<R<Vec<_>>>()?;
        let conjuncts = condition
            .conjuncts
            .iter()
            .map(|item| _authored_text(ast, Some(item.raw()), module_path))
            .collect::<R<Vec<_>>>()?;
        _record(
            records,
            Kind::Condition,
            vec![
                ("node", rt(&*joined.node.r#ref)),
                ("mode", enumeration(&condition.mode)),
                (
                    "scope",
                    _optional_enumeration(condition.scope.map(|s| s.value())),
                ),
                (
                    "expression",
                    match &condition.expression {
                        None => PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
                        Some(expression) => project_query_block_ir_pure_text(_authored_text(
                            ast,
                            Some(expression.raw()),
                            module_path,
                        )?),
                    },
                ),
                ("conjuncts", project_query_block_ir_pure_texts(conjuncts)),
                // No JOIN matches by a relationship's own condition.
                ("base", project_query_block_ir_pure_texts(Vec::new())),
                ("references", project_query_block_ir_pure_texts(references)),
            ],
        );
    }
    for joined in &joins {
        for (ordinal, item) in joined.inputs.iter().enumerate() {
            _record(
                records,
                Kind::InputCorrespondence,
                vec![
                    ("node", rt(&*joined.node.r#ref)),
                    ("ordinal", index(ordinal)),
                    ("use", rt(&*item.r#use.r#ref)),
                    (
                        "producer",
                        _optional_ref(match &item.producer {
                            None => None,
                            Some(producer) => Some(_owner_ref(inspection, producer)?),
                        }),
                    ),
                    ("output", rt(&*item.r#use.output.r#ref)),
                ],
            );
        }
    }
    Ok(())
}

fn jint(value: i64) -> json::Value {
    json::Value::Int(value.into())
}
fn jstr(value: impl Into<pyvalue::PyStr>) -> json::Value {
    json::Value::Str(value.into())
}
fn jposition(value: PortableRef) -> json::Value {
    json::Value::Int(pyvalue::PyInt::from(value.position))
}

/// `json.dumps(value, separators=(",", ":"))` (ASCII escapes).
fn dumps_ascii(value: &json::Value) -> R<pyvalue::PyStr> {
    json::dumps(
        value,
        &json::DumpsOptions {
            ensure_ascii: true,
            sort_keys: false,
            allow_nan: true,
            compact: true,
        },
    )
}

/// `project_query_block_ir_pure_text(_authored_text(span, module_path))` of a bare `Span`.
fn span_text(span: &pietto_ast::ast_nodes::Span, module_path: &pyvalue::PyStr) -> R<Value> {
    Ok(project_query_block_ir_pure_text(dumps_authored(
        &span_data(span, module_path, false),
    )?))
}

/// A closed semantic locator `_identity_data` reads: the three identity dataclasses (their exact
/// Rust types make py line 3676's `TypeError` unreachable).
pub trait PortableIdentity {
    /// `_identity_data(self)`: the dataclass fields in order.
    fn identity_data(&self) -> R<json::Value>;
}
impl PortableIdentity for ProjectNominalDeclarationIdentity {
    fn identity_data(&self) -> R<json::Value> {
        Ok(object(vec![
            ("module_path", jstr(&self.module_path)),
            ("namespace", jstr(self.namespace.value())),
            ("declaration_kind", jstr(self.declaration_kind.value())),
            ("declared_name", jstr(&self.declared_name)),
        ]))
    }
}
impl PortableIdentity for ProjectDeclarationOccurrenceIdentity {
    fn identity_data(&self) -> R<json::Value> {
        // A module declaration has no let position; only a relation let's locator carries one.
        // A table-function or Unnest locator has no portable form yet: fail closed.
        if self.table_function {
            return Err(type_error(
                "Portable identity has no table-function locator.",
            ));
        }
        if self.unnest_position.is_some() {
            return Err(type_error("Portable identity has no Unnest locator."));
        }
        let mut pairs = vec![
            ("identity", self.identity.identity_data()?),
            ("module_position", jint(self.module_position)),
            ("declaration_position", jint(self.declaration_position)),
        ];
        if let Some(position) = self.let_position {
            pairs.push(("let_position", jint(position)));
        }
        Ok(object(pairs))
    }
}
impl PortableIdentity for ProjectModuleRowFieldIdentity {
    fn identity_data(&self) -> R<json::Value> {
        Ok(object(vec![
            ("owner", self.owner.identity_data()?),
            ("kind", jstr(self.kind.value())),
            ("field_position", jint(self.field_position)),
            ("name", jstr(&self.name)),
        ]))
    }
}

/// py: `_project/project_query_block_ir_inspection.py:3646`
pub fn _identity_data(value: &impl PortableIdentity) -> R<json::Value> {
    value.identity_data()
}

/// `capability.selected.identity`.
fn selected_identity(selected: &Selected) -> &Arc<ProjectModuleRowFieldIdentity> {
    match selected {
        Selected::ProjectCompletedOutputField(item) => &item.identity,
        Selected::ProjectRowEquivalenceInput(item) => &item.identity,
    }
}

/// py: `_project/project_query_block_ir_inspection.py:3680`
pub fn _capability_data(capability: &ProjectRowEquivalenceField, ast: &Ast) -> R<json::Value> {
    use json::Value::{Array, Null};
    let selected = selected_field(&capability.selected);
    let resolved = &selected.resolved_type;
    let resolution = capability.resolution.as_deref();
    let mut properties = vec![
        (
            "selected",
            _identity_data(&**selected_identity(&capability.selected))?,
        ),
        ("kind", jstr(resolved.kind.value())),
        ("name", jstr(&resolved.name)),
        (
            "nominal",
            match resolution.and_then(|r| r.canonical_target_identity.as_deref()) {
                None => Null,
                Some(identity) => _identity_data(identity)?,
            },
        ),
        (
            "declared",
            match resolution {
                None => Null,
                Some(r) => _authored_data(
                    ast,
                    Some(r.reference.type_expr.raw()),
                    &r.reference.owner.identity.module_path,
                    false,
                )?,
            },
        ),
        (
            "aliases",
            Array(match resolution {
                None => Vec::new(),
                Some(r) => r
                    .alias_chain
                    .iter()
                    .map(|identity| _identity_data(&**identity))
                    .collect::<R<_>>()?,
            }),
        ),
        (
            "decimal",
            capability.decimal.as_ref().map_or(Null, |decimal| {
                Array(vec![jint(decimal.precision), jint(decimal.scale)])
            }),
        ),
        (
            "reason",
            capability
                .reason
                .map_or(Null, |reason| jstr(reason.value())),
        ),
        (
            "declaration_owner",
            match resolution {
                None => Null,
                Some(r) => _identity_data(&*_declaration_identity(&r.reference.owner))?,
            },
        ),
        (
            "declaration_role",
            resolution.map_or(Null, |r| jstr(r.reference.role.value())),
        ),
    ];
    // An unknown type alone cannot prove that a seed has a NULL edge key.
    if selected.is_untyped_none() {
        properties.push(("untyped_none", json::Value::Bool(true)));
    }
    Ok(object(properties))
}

/// The capability list `_distinct_records` and `_set_records` fill (`_capability_records`
/// appends the parents).
pub type Capabilities = Vec<(PortableRef, Arc<ProjectRowEquivalenceField>)>;

/// The positions of the row-domain grain origins of `operator` whose semantic origin `is_origin`.
fn row_domain_origins(
    inspection: &ProjectIRQueryBlockInspection,
    operator: &Arc<ProjectIRQueryBlockOperatorOccurrence>,
    is_origin: impl Fn(&SemanticOrigin) -> bool,
) -> Vec<usize> {
    inspection
        .grain_origins
        .iter()
        .enumerate()
        .filter(|(_, origin)| match origin {
            GrainOrigin::ProjectIRQueryBlockRowDomainOrigin(o) => {
                Arc::ptr_eq(&o.occurrence, operator) && is_origin(&o.origin)
            }
            GrainOrigin::ProjectIRQueryBlockGrainOrigin(_) => false,
        })
        .map(|(i, _)| i)
        .collect()
}

/// `type_evidence` refs `first .. first + count`.
fn type_refs(first: usize, count: usize) -> Value {
    refs(
        (first..first + count)
            .map(|i| _portable_ref(Domain::TypeEvidence, i))
            .collect(),
    )
}

/// py: `_project/project_query_block_ir_inspection.py:3712`
pub fn _distinct_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
    capabilities: &mut Capabilities,
    order_records: &mut Records,
    ast: &Ast,
) -> R<()> {
    for operator in &inspection.operators {
        let ProjectIRQueryBlockInspectionOperator::ProjectIRQueryBlockOperatorOccurrence(operator) =
            operator
        else {
            continue;
        };
        let ProjectIRQueryBlockOperatorEvidence::ProjectIRDistinctComparison(comparison) =
            &operator.evidence
        else {
            continue;
        };
        let semantic = &comparison.semantic;
        let incoming: Vec<_> = inspection
            .result_properties
            .iter()
            .filter(|p| {
                query_block_output(p).is_some_and(|o| Arc::ptr_eq(&o, &comparison.input_output))
            })
            .collect();
        if incoming.len() != 1 {
            return Err(value_error(
                "Portable DISTINCT requires its exact input property root.",
            ));
        }
        let properties = incoming[0];
        let fields = properties
            .relational
            .fields
            .iter()
            .map(|field| _field_ref(inspection, properties, field))
            .collect::<R<Vec<_>>>()?;
        let first = capabilities.len();
        for (field, evidence) in zip_strict(&fields, &semantic.equivalence.evidence)? {
            capabilities.push((*field, Arc::clone(evidence)));
        }
        let origins = row_domain_origins(
            inspection,
            operator,
            |origin| matches!(origin, SemanticOrigin::ProjectDistinctGrainOrigin(o) if Arc::ptr_eq(o, &semantic.origin)),
        );
        if origins.len() != 1 {
            return Err(value_error(
                "Portable DISTINCT requires its exact quotient origin.",
            ));
        }
        let order_proofs =
            _portable_order_evidence(inspection, operator, semantic, order_records, ast)?;
        _record(
            records,
            Kind::Distinct,
            vec![
                ("node", rt(&*operator.node.r#ref)),
                ("input", rt(&*comparison.input_output.occurrence.r#ref)),
                ("fields", refs(fields.clone())),
                ("types", type_refs(first, fields.len())),
                (
                    "origin",
                    one(_portable_ref(Domain::GrainOrigin, origins[0])),
                ),
                (
                    "nulls_equal",
                    project_query_block_ir_pure_boolean(semantic.uniqueness.nulls_equal),
                ),
                ("full_row_unique", project_query_block_ir_pure_boolean(true)),
                (
                    "clause",
                    project_query_block_ir_pure_text(_authored_text(
                        ast,
                        Some(semantic.clause.raw()),
                        &semantic.owner.identity.module_path,
                    )?),
                ),
                ("order_proofs", refs(order_proofs)),
            ],
        );
    }
    Ok(())
}

/// `type(source).__name__` of a retained ORDER target.
fn retained_target_name(source: &ProjectRetainedTarget, ast: &Ast) -> &'static str {
    use ProjectRetainedTarget as T;
    match source {
        T::None => "NoneType",
        T::EnvironmentField(_) => "ProjectScalarEnvironmentField",
        T::LetValue(_) => "ProjectJoinedLetValue",
        T::Expression(expression) => ast.node(expression.raw()).kind().name(),
        T::RowField(_) => "ProjectRowField",
        T::StageOutput(_) => "ProjectJoinedStageOutputOccurrence",
        T::SelectItem(_) => "SelectItem",
        T::GroupByItem(_) => "GroupByItem",
        T::SelectedWindow(_) => "ProjectSelectedWindowResultBinding",
        T::WindowOutput(_) => "ProjectModuleWindowOutputFact",
        T::CollectRead(_) => "ProjectModuleCollectReadFact",
        T::NestedCarry(_) => "ProjectModuleNestedCarryFact",
        T::LetBinding(_) => "LetBinding",
        T::LetOccurrence(_) => "ProjectJoinedLetOccurrence",
        T::JoinedWindowInput(_) => "ProjectJoinedWindowInputBinding",
        T::ClauseDependency(_) => "ProjectModuleClauseDependencyFact",
    }
}

/// `_portable_ref(domain, sum(record.kind is kind for record in records))`.
fn allocate(records: &Records, kind: Kind, domain: Domain) -> PortableRef {
    _portable_ref(domain, records.iter().filter(|r| r.kind == kind).count())
}

/// `_portable_order_evidence`'s `source_ref(source)`: the ORDER_SOURCE ref of `source`, recorded
/// on first use (`sources` keeps `source_objects` and `source_refs` together).
fn order_source_ref(
    inspection: &ProjectIRQueryBlockInspection,
    semantic: &ProjectDistinct,
    owner: PortableRef,
    sources: &mut Vec<(ProjectRetainedTarget, PortableRef)>,
    records: &mut Records,
    source: &ProjectRetainedTarget,
    ast: &Ast,
) -> R<PortableRef> {
    if let Some((_, known)) = sources.iter().find(|(original, _)| original.is(source)) {
        return Ok(*known);
    }
    let r#ref = allocate(records, Kind::OrderSource, Domain::OrderSource);
    sources.push((source.clone(), r#ref));
    // Only a row field is a relational field's evidence.
    let evidence = match source {
        ProjectRetainedTarget::EnvironmentField(field) => Some(&field.evidence),
        ProjectRetainedTarget::RowField(field) => Some(field),
        _ => None,
    };
    let mut field_refs = Vec::new();
    for properties in &inspection.result_properties {
        for field in &properties.relational.fields {
            if evidence.is_some_and(|e| Arc::ptr_eq(&field.evidence, e)) {
                field_refs.push(_field_ref(inspection, properties, field)?);
            }
        }
    }
    let syntax = match source {
        ProjectRetainedTarget::Expression(node) => Some(node.raw()),
        ProjectRetainedTarget::SelectItem(node) => Some(node.raw()),
        ProjectRetainedTarget::GroupByItem(node) => Some(node.raw()),
        ProjectRetainedTarget::LetBinding(node) => Some(node.raw()),
        _ => evidence.and_then(|e| e.field_def).map(|d| d.raw()),
    };
    let mut source_module = &semantic.owner.identity.module_path;
    if let Some(field_def) = evidence.and_then(|e| e.field_def) {
        let type_expr = ast.get(field_def).type_expr;
        let references: Vec<_> = semantic
            .equivalence
            .types
            .environments
            .iter()
            .flat_map(|environment| &environment.type_resolutions)
            .filter(|resolution| resolution.reference.type_expr == type_expr)
            .collect();
        if references.len() != 1 {
            return Err(value_error(
                "ORDER field source requires its exact declaration location.",
            ));
        }
        source_module = &references[0].reference.owner.identity.module_path;
    }
    _record(
        records,
        Kind::OrderSource,
        vec![
            ("ref", one(r#ref)),
            ("owner", one(owner)),
            ("source_kind", text(retained_target_name(source, ast))),
            ("fields", refs(field_refs)),
            (
                "site",
                match syntax {
                    None => PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
                    Some(node) => span_text(
                        ast.node(node).span().expect("an AST node's span"),
                        source_module,
                    )?,
                },
            ),
        ],
    );
    Ok(r#ref)
}

/// py: `_project/project_query_block_ir_inspection.py:3803`: the single adapter for the two
/// retained semantic ORDER proof variants.
pub fn _portable_order_evidence(
    inspection: &ProjectIRQueryBlockInspection,
    _operator: &Arc<ProjectIRQueryBlockOperatorOccurrence>,
    semantic: &ProjectDistinct,
    records: &mut Records,
    ast: &Ast,
) -> R<Vec<PortableRef>> {
    let owner = _owner_ref(inspection, &semantic.owner)?;
    let orderings: Vec<_> = inspection
        .operators
        .iter()
        .filter(|op| match (op, &semantic.ordering) {
            (ProjectIRQueryBlockInspectionOperator::ProjectIRQueryBlockOperatorOccurrence(o), Some(ordering)) => {
                matches!(&o.evidence, ProjectIRQueryBlockOperatorEvidence::ProjectRelationOrdering(e) if Arc::ptr_eq(e, ordering))
            }
            _ => false,
        })
        .collect();
    if semantic.order_proofs.is_empty() {
        return Ok(Vec::new());
    }
    let ordering = match &semantic.ordering {
        Some(ordering) if orderings.len() == 1 => ordering,
        _ => {
            return Err(value_error(
                "ORDER proofs require their exact ordering operator.",
            ));
        }
    };
    let module_path = &semantic.owner.identity.module_path;
    let mut sources = Vec::new();
    let mut result = Vec::new();
    for (ordinal, proof) in semantic.order_proofs.iter().enumerate() {
        let item = py_index(&ordering.items, ordinal as i64);
        if !Arc::ptr_eq(proof.item(), item) {
            return Err(value_error(
                "ORDER proof requires its exact closed item variant.",
            ));
        }
        let mut source_refs = |values: &[ProjectRetainedTarget]| {
            values
                .iter()
                .map(|value| {
                    order_source_ref(
                        inspection,
                        semantic,
                        owner,
                        &mut sources,
                        records,
                        value,
                        ast,
                    )
                })
                .collect::<R<Vec<_>>>()
        };
        let (mode, visible, targets, data) = match proof {
            ProjectDistinctOrderProof::Visible(_, visible, targets) => {
                let visible = source_refs(visible)?;
                ("visible", visible, source_refs(targets)?, None)
            }
            ProjectDistinctOrderProof::Determined(_, proof) => (
                "strict_fd",
                Vec::new(),
                Vec::new(),
                Some(_portable_fd_determination(inspection, proof)?),
            ),
        };
        let binding_ref = allocate(records, Kind::OrderBinding, Domain::OrderBinding);
        let proof_ref = allocate(records, Kind::OrderProof, Domain::OrderProof);
        let classes = |select: fn(&_PortableFDDetermination) -> &Vec<i64>| {
            refs(data.as_ref().map_or_else(Vec::new, |d| {
                select(d)
                    .iter()
                    .map(|&i| _portable_ref(Domain::ValueClass, i as usize))
                    .collect()
            }))
        };
        let common = vec![
            ("mode", enumeration(mode)),
            ("visible", refs(visible)),
            ("targets", refs(targets)),
            (
                "property",
                _optional_ref(
                    data.as_ref()
                        .map(|d| _portable_ref(Domain::RelationalProperty, d.property as usize)),
                ),
            ),
            ("seed", classes(|d| &d.seed)),
            ("requested", classes(|d| &d.requested)),
        ];
        let mut binding = vec![
            ("ref", one(binding_ref)),
            ("owner", one(owner)),
            ("ordering", rt(&*orderings[0].node().r#ref)),
            ("ordinal", index(ordinal)),
            (
                "item",
                project_query_block_ir_pure_text(_authored_text(
                    ast,
                    Some(item.item.raw()),
                    module_path,
                )?),
            ),
        ];
        binding.extend(common.iter().cloned());
        _record(records, Kind::OrderBinding, binding);
        let mut proof_fields = vec![("ref", one(proof_ref)), ("binding", one(binding_ref))];
        proof_fields.extend(common);
        proof_fields.push(("closure", classes(|d| &d.closure)));
        let steps = match &data {
            None => Vec::new(),
            Some(d) => d
                .steps
                .iter()
                .map(|step| {
                    dumps_ascii(&object(vec![
                        ("fact", jint(step.fact)),
                        (
                            "derived",
                            json::Value::Array(step.derived.iter().map(|&i| jint(i)).collect()),
                        ),
                    ]))
                })
                .collect::<R<_>>()?,
        };
        proof_fields.push(("steps", project_query_block_ir_pure_texts(steps)));
        _record(records, Kind::OrderProof, proof_fields);
        result.push(proof_ref);
    }
    Ok(result)
}

/// py: `_project/project_query_block_ir_inspection.py:3974`
#[derive(Debug, Clone, PartialEq)]
pub struct _PortableFDStep {
    pub fact: i64,
    pub derived: Vec<i64>,
}

/// py: `_project/project_query_block_ir_inspection.py:3979`
#[derive(Debug, Clone, PartialEq)]
pub struct _PortableFDDetermination {
    pub mode: String,
    pub property: i64,
    pub seed: Vec<i64>,
    pub requested: Vec<i64>,
    pub closure: Vec<i64>,
    pub steps: Vec<Arc<_PortableFDStep>>,
    pub status: String,
}

/// py: `_project/project_query_block_ir_inspection.py:3989` (the exact proof type is the Rust type).
pub fn _portable_fd_determination(
    inspection: &ProjectIRQueryBlockInspection,
    proof: &ProjectIROutputDeterminationResult,
) -> R<_PortableFDDetermination> {
    if proof.status != ProjectIROutputDeterminationStatus::Proven {
        return Err(value_error(
            "ORDER requires an already-proven retained FD witness.",
        ));
    }
    let index = &proof.seed.index;
    let matches: Vec<_> = inspection
        .result_properties
        .iter()
        .filter(|p| {
            Arc::ptr_eq(&p.relational.fd_index, index)
                || inspection.algebra_joins.iter().any(|join| {
                    Arc::ptr_eq(&join.source_properties.fd_index, index)
                        && matches!(&p.relational.output, ProjectIRRelationalRowOutput::ProjectIRJoinRowOutput(o) if Arc::ptr_eq(o, &join.output))
                })
        })
        .collect();
    if matches.len() != 1 {
        return Err(value_error(
            "ORDER proof requires its exact combined property image.",
        ));
    }
    let properties = matches[0];
    let own = Arc::ptr_eq(&properties.relational.fd_index, index);
    let mapped_class = |value: &Arc<ProjectIROutputValueClass>| {
        if own {
            return Ok(Arc::clone(value));
        }
        let positions = || value.members.iter().map(|member| member.field_position);
        let matches: Vec<_> = properties
            .relational
            .value_classes
            .iter()
            .filter(|item| {
                item.members
                    .iter()
                    .map(|m| m.field_position)
                    .eq(positions())
            })
            .collect();
        if matches.len() != 1 {
            return Err(value_error(
                "FD class requires its exact composed field image.",
            ));
        }
        Ok(Arc::clone(matches[0]))
    };
    let positions = |values: &[Arc<ProjectIROutputValueClass>]| {
        values
            .iter()
            .map(|value| {
                Ok(_class_ref(inspection, properties, &mapped_class(value)?)?.position as i64)
            })
            .collect::<R<Vec<_>>>()
    };
    let fact_position = |fact: &Arc<ProjectIROutputValueFD>| {
        if own {
            return Ok(_fd_ref(inspection, properties, fact)?.position as i64);
        }
        let determinants = fact
            .determinants
            .iter()
            .map(&mapped_class)
            .collect::<R<Vec<_>>>()?;
        let dependents = fact
            .dependents
            .iter()
            .map(&mapped_class)
            .collect::<R<Vec<_>>>()?;
        let matches: Vec<_> = properties
            .relational
            .fds
            .iter()
            .filter(|item| {
                item.strength == fact.strength
                    && _same_objects(&item.determinants, &determinants)
                    && _same_objects(&item.dependents, &dependents)
            })
            .collect();
        if matches.len() != 1 {
            return Err(value_error(
                "FD witness requires its exact composed fact image.",
            ));
        }
        Ok(_fd_ref(inspection, properties, matches[0])?.position as i64)
    };
    Ok(_PortableFDDetermination {
        mode: "strict_fd".into(),
        property: _result_property_ref(inspection, properties)?.position as i64,
        seed: positions(&proof.seed.classes)?,
        requested: positions(&proof.requested.classes)?,
        closure: positions(&proof.closure.classes.classes)?,
        steps: proof
            .closure
            .witness
            .iter()
            .map(|step| {
                Ok(Arc::new(_PortableFDStep {
                    fact: fact_position(&step.fact)?,
                    derived: positions(&step.derived)?,
                }))
            })
            .collect::<R<_>>()?,
        status: proof.status.value().into(),
    })
}

/// py: `_project/project_query_block_ir_inspection.py:4063`
pub fn _capability_field(
    inspection: &ProjectIRQueryBlockInspection,
    capability: &ProjectRowEquivalenceField,
) -> R<PortableRef> {
    let entries: Vec<_> = match &capability.selected {
        Selected::ProjectRowEquivalenceInput(selected) => {
            let ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(authority) =
                &selected.authority;
            let id = authority.entry.py_id();
            inspection
                .entries
                .iter()
                .filter(|entry| entry.concrete().is_some() && entry.semantic_entry_id() == id)
                .collect()
        }
        Selected::ProjectCompletedOutputField(selected) => inspection
            .entries
            .iter()
            .filter(|entry| {
                matches!(entry, ProjectIRQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e)
                    if e.semantic_entry.fields.iter().any(|field| Arc::ptr_eq(field, selected)))
            })
            .collect(),
    };
    if entries.len() != 1 {
        return Err(value_error(
            "Type parent requires its exact represented producer.",
        ));
    }
    let properties = entries[0]
        .concrete()
        .expect("a concrete entry")
        .active_properties();
    let field = py_index(
        &properties.relational.fields,
        selected_identity(&capability.selected).field_position,
    );
    _field_ref(inspection, &properties, field)
}

/// py: `_project/project_query_block_ir_inspection.py:4093`
pub fn _capability_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
    capabilities: &mut Capabilities,
    ast: &Ast,
) -> R<()> {
    let mut parent_rows: Vec<Vec<PortableRef>> = Vec::new();
    // Keep each root/input and each parent-use occurrence; never deduplicate uses.
    let mut ancestry: Vec<Vec<Arc<ProjectRowEquivalenceField>>> =
        vec![Vec::new(); capabilities.len()];
    let mut position = 0;
    while position < capabilities.len() {
        let capability = Arc::clone(&capabilities[position].1);
        let mut path = ancestry[position].clone();
        path.push(Arc::clone(&capability));
        if capability
            .parents
            .iter()
            .any(|parent| path.iter().any(|ancestor| Arc::ptr_eq(parent, ancestor)))
        {
            return Err(value_error("Type parent evidence cannot contain a cycle."));
        }
        ancestry.extend(capability.parents.iter().map(|_| path.clone()));
        let start = capabilities.len();
        for parent in &capability.parents {
            capabilities.push((_capability_field(inspection, parent)?, Arc::clone(parent)));
        }
        parent_rows.push(
            (start..start + capability.parents.len())
                .map(|i| _portable_ref(Domain::TypeEvidence, i))
                .collect(),
        );
        position += 1;
    }
    let mut sources = Records::new();
    for (position, ((field_ref, capability), parents)) in zip_strict(capabilities, &parent_rows)?
        .into_iter()
        .enumerate()
    {
        let cap_ref = _portable_ref(Domain::TypeEvidence, position);
        let mut source_ref = None;
        if let Some(expression) = capability.decimal_type_expr {
            let matches: Vec<_> = capability
                .types
                .environments
                .iter()
                .flat_map(|environment| &environment.type_resolutions)
                .filter(|resolution| resolution.reference.type_expr == expression)
                .collect();
            let decimal = match &capability.decimal {
                Some(decimal) if matches.len() == 1 => decimal,
                _ => {
                    return Err(value_error(
                        "Decimal source requires its exact terminal type authority.",
                    ));
                }
            };
            let reference = &matches[0].reference;
            let type_expr = ast.get(expression);
            let parameters: Vec<_> = type_expr
                .arguments
                .iter()
                .filter_map(|argument| match ast.get(*argument).value {
                    Expr::LiteralExpr(literal) => match &ast.get(literal).value {
                        LiteralValue::Int(value) => Some(value),
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            if type_expr.arguments.len() != 2 || parameters.len() != 2 {
                return Err(value_error(
                    "Decimal source must retain validated literal parameters.",
                ));
            }
            if *parameters[0] != pyvalue::PyInt::from(decimal.precision)
                || *parameters[1] != pyvalue::PyInt::from(decimal.scale)
            {
                return Err(value_error(
                    "Decimal recorded parameters disagree with retained validation.",
                ));
            }
            let path = &reference.owner.identity.module_path;
            let r#ref = _portable_ref(Domain::TypeParameterSource, sources.len());
            _record(
                &mut sources,
                Kind::TypeParameterSource,
                vec![
                    ("ref", one(r#ref)),
                    ("capability", one(cap_ref)),
                    (
                        "owner",
                        project_query_block_ir_pure_text(dumps_ascii(&_identity_data(
                            &*_declaration_identity(&reference.owner),
                        )?)?),
                    ),
                    ("role", enumeration(reference.role.value())),
                    ("type_name", enumeration(&type_expr.name)),
                    ("site", span_text(&type_expr.span, path)?),
                    (
                        "parameters",
                        project_query_block_ir_pure_integers(vec![
                            i128::from(decimal.precision),
                            i128::from(decimal.scale),
                        ]),
                    ),
                    (
                        "argument_sites",
                        project_query_block_ir_pure_texts(
                            type_expr
                                .arguments
                                .iter()
                                .map(|argument| {
                                    dumps_authored(&span_data(
                                        &ast.get(*argument).span,
                                        path,
                                        false,
                                    ))
                                })
                                .collect::<R<_>>()?,
                        ),
                    ),
                ],
            );
            source_ref = Some(r#ref);
        }
        _record(
            records,
            Kind::TypeEquivalence,
            vec![
                ("ref", one(cap_ref)),
                ("field", one(*field_ref)),
                (
                    "capability",
                    project_query_block_ir_pure_text(dumps_authored(&_capability_data(
                        capability, ast,
                    )?)?),
                ),
                ("parents", refs(parents.clone())),
                ("parameter_source", _optional_ref(source_ref)),
            ],
        );
    }
    records.extend(sources);
    Ok(())
}

/// py: `_project/project_query_block_ir_inspection.py:4223`
pub fn _set_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
    capabilities: &mut Capabilities,
    ast: &Ast,
) -> R<()> {
    for entry in &inspection.set_entries {
        let semantic = &entry.semantic_entry;
        let owner = semantic.owner();
        let body = match &owner.definition {
            OccDef::Definition(Definition::SetRelationDef(definition)) => {
                let body = ast.get(ast.get(*definition).body);
                body.quantifier.map(|quantifier| (body, quantifier))
            }
            _ => None,
        };
        let Some((body, quantifier)) = body else {
            return Err(value_error(
                "Set observation requires an explicit authored quantifier.",
            ));
        };
        let origins = row_domain_origins(
            inspection,
            &entry.operator,
            |origin| matches!((origin, &semantic.row_domain.set_origin), (SemanticOrigin::ProjectSetGrainOrigin(o), Some(set)) if Arc::ptr_eq(o, set)),
        );
        if origins.len() != 1 {
            return Err(value_error(
                "Set observation requires its exact row-domain origin.",
            ));
        }
        _record(
            records,
            Kind::Set,
            vec![
                ("node", rt(&*entry.operator.node.r#ref)),
                ("output", rt(&*entry.active_output.occurrence.r#ref)),
                ("kind", enumeration(body.kind.value())),
                ("quantifier", enumeration(quantifier.value())),
                ("operand_count", index(entry.operands.len())),
                (
                    "requires_equivalence",
                    project_query_block_ir_pure_boolean(semantic.root.requires_equivalence),
                ),
                (
                    "full_row_unique",
                    project_query_block_ir_pure_boolean(semantic.root.full_row_unique),
                ),
                (
                    "origin",
                    one(_portable_ref(Domain::GrainOrigin, origins[0])),
                ),
                (
                    "span",
                    span_text(&body.operator_span, &owner.identity.module_path)?,
                ),
            ],
        );
    }
    for entry in &inspection.set_entries {
        for (ordinal, operand) in entry.operands.iter().enumerate() {
            let properties = operand.producer.active_properties();
            let fields = properties
                .relational
                .fields
                .iter()
                .map(|field| _field_ref(inspection, &properties, field))
                .collect::<R<Vec<_>>>()?;
            let first = capabilities.len();
            for (field, evidence) in zip_strict(&fields, &operand.source.fields)? {
                capabilities.push((*field, Arc::clone(evidence)));
            }
            _record(
                records,
                Kind::SetOperand,
                vec![
                    ("node", rt(&*entry.operator.node.r#ref)),
                    ("ordinal", index(ordinal)),
                    ("use", rt(&*operand.r#use.r#ref)),
                    (
                        "producer",
                        one(_owner_ref(inspection, &operand.producer.owner())?),
                    ),
                    (
                        "output",
                        rt(&*operand.producer.active_output_occurrence().r#ref),
                    ),
                    ("fields", refs(fields.clone())),
                    ("types", type_refs(first, fields.len())),
                ],
            );
        }
    }
    for entry in &inspection.set_entries {
        let uses: Vec<_> = entry
            .operands
            .iter()
            .map(|o| Arc::clone(&o.source))
            .collect();
        let mapped_uses =
            |sources: Vec<(Arc<ProjectSetOperandUse>, Arc<ProjectRowEquivalenceField>)>| {
                sources
                    .iter()
                    .map(|(r#use, _)| {
                        let operand =
                            &entry.operands[_position(&uses, r#use, "set operand occurrence")?];
                        Ok(_runtime_ref(&*operand.r#use.r#ref))
                    })
                    .collect::<R<Vec<_>>>()
            };
        for (position, set_field) in entry.semantic_entry.fields.iter().enumerate() {
            let at = |properties: &Arc<ProjectIRQueryBlockResultProperties>| {
                _field_ref(
                    inspection,
                    properties,
                    py_index(&properties.relational.fields, position as i64),
                )
            };
            _record(
                records,
                Kind::SetFieldMap,
                vec![
                    ("node", rt(&*entry.operator.node.r#ref)),
                    ("position", index(position)),
                    ("output", one(at(&entry.active_properties)?)),
                    (
                        "inputs",
                        refs(
                            entry
                                .operands
                                .iter()
                                .map(|operand| at(&operand.producer.active_properties()))
                                .collect::<R<_>>()?,
                        ),
                    ),
                    (
                        "value_uses",
                        refs(mapped_uses(set_field.source.value_sources())?),
                    ),
                    (
                        "membership_uses",
                        refs(mapped_uses(set_field.source.membership_sources())?),
                    ),
                ],
            );
        }
    }
    Ok(())
}

/// The `(requirement, proof image)` rows of every retained proof, children after their parent.
fn collect_proofs(
    rows: &mut Vec<(
        Arc<ProjectIRSingleMatchRetention>,
        Arc<ProjectIRSingleMatchProofImage>,
    )>,
    requirement: &Arc<ProjectIRSingleMatchRetention>,
    proof: &Arc<ProjectIRSingleMatchProofImage>,
) {
    rows.push((Arc::clone(requirement), Arc::clone(proof)));
    for child in &proof.children {
        collect_proofs(rows, requirement, child);
    }
}

/// py: `_project/project_query_block_ir_inspection.py:4411`
pub fn _requirement_records(
    inspection: &ProjectIRQueryBlockInspection,
    records: &mut Records,
    ast: &Ast,
) -> R<()> {
    let mut proof_rows = Vec::new();
    for requirement in &inspection.requirements {
        for proof in &requirement.proofs {
            collect_proofs(&mut proof_rows, requirement, proof);
        }
    }
    let images: Vec<_> = proof_rows.iter().map(|row| Arc::clone(&row.1)).collect();
    let proof_ref = |proof: &Arc<ProjectIRSingleMatchProofImage>| {
        Ok(_portable_ref(
            Domain::Proof,
            _position(&images, proof, "proof image")?,
        ))
    };
    let requirement_ref = |requirement: &ProjectIRSingleMatchRetention| {
        _portable_ref(Domain::Requirement, requirement.position as usize)
    };
    for (position, diagnostic) in inspection.diagnostics.iter().enumerate() {
        let location = &diagnostic.location;
        _record(
            records,
            Kind::Diagnostic,
            vec![
                ("ref", one(_portable_ref(Domain::Diagnostic, position))),
                ("code", text(&diagnostic.code)),
                ("severity", enumeration(diagnostic.severity.value())),
                ("message", text(&diagnostic.message)),
                (
                    "path",
                    location
                        .path
                        .as_ref()
                        .map_or(PROJECT_QUERY_BLOCK_IR_PURE_ABSENT, text),
                ),
                ("line", integer(location.line)),
                ("column", integer(location.column)),
                ("end_line", _optional_integer(location.end_line)),
                ("end_column", _optional_integer(location.end_column)),
            ],
        );
    }
    for requirement in &inspection.requirements {
        let assessment = &requirement.assessment;
        let request = &assessment.request;
        _record(
            records,
            Kind::Requirement,
            vec![
                ("ref", one(requirement_ref(requirement))),
                (
                    "owner",
                    _optional_ref(
                        requirement
                            .owner_entry
                            .as_ref()
                            .map(|entry| _owner_ref(inspection, &entry.owner()))
                            .transpose()?,
                    ),
                ),
                ("scope", enumeration(request.scope.value())),
                ("unit", enumeration(request.unit.value())),
                ("state", enumeration(assessment.state.value())),
                (
                    "enforcement_required",
                    project_query_block_ir_pure_boolean(assessment.downstream_enforcement_required),
                ),
                (
                    "represented",
                    project_query_block_ir_pure_boolean(!requirement.boundaries.is_empty()),
                ),
                (
                    "joins",
                    refs(
                        requirement
                            .boundaries
                            .iter()
                            .map(|join| _runtime_ref(&*join.node.r#ref))
                            .collect(),
                    ),
                ),
                (
                    "inputs",
                    refs(
                        requirement
                            .input_pairs()
                            .iter()
                            .flat_map(|(left, right)| {
                                [_runtime_ref(&*left.r#ref), _runtime_ref(&*right.r#ref)]
                            })
                            .collect(),
                    ),
                ),
                (
                    "proofs",
                    refs(
                        requirement
                            .proofs
                            .iter()
                            .map(&proof_ref)
                            .collect::<R<_>>()?,
                    ),
                ),
                (
                    "diagnostic",
                    _optional_ref(
                        assessment
                            .diagnostic
                            .as_ref()
                            .map(|diagnostic| {
                                Ok(_portable_ref(
                                    Domain::Diagnostic,
                                    _position(
                                        &inspection.diagnostics,
                                        diagnostic,
                                        "request diagnostic",
                                    )?,
                                ))
                            })
                            .transpose()?,
                    ),
                ),
                (
                    "site",
                    match &assessment.condition {
                        None => PROJECT_QUERY_BLOCK_IR_PURE_ABSENT,
                        Some(condition) => project_query_block_ir_pure_text(_authored_text(
                            ast,
                            Some(condition.r#use.clause.raw()),
                            &condition.r#use.owner.identity.module_path,
                        )?),
                    },
                ),
                (
                    "problems",
                    project_query_block_ir_pure_texts(
                        assessment
                            .problems
                            .iter()
                            .map(|p| p.as_str().into())
                            .collect(),
                    ),
                ),
            ],
        );
    }
    for (requirement, proof) in &proof_rows {
        _record(
            records,
            Kind::Proof,
            vec![
                ("ref", one(proof_ref(proof)?)),
                ("requirement", one(requirement_ref(requirement))),
                ("kind", enumeration(proof.source.kind.value())),
                (
                    "joins",
                    refs(
                        proof
                            .boundaries
                            .iter()
                            .map(|join| _runtime_ref(&*join.node.r#ref))
                            .collect(),
                    ),
                ),
                (
                    "inputs",
                    refs(
                        proof
                            .boundaries
                            .iter()
                            .flat_map(|join| join.input_uses())
                            .map(|r#use| _runtime_ref(&*r#use.r#ref))
                            .collect(),
                    ),
                ),
                (
                    "producers",
                    refs(
                        proof
                            .producers
                            .iter()
                            .map(|entry| _owner_ref(inspection, &entry.owner()))
                            .collect::<R<_>>()?,
                    ),
                ),
                (
                    "premise_nodes",
                    refs(
                        proof
                            .premise_nodes
                            .iter()
                            .map(|node| _runtime_ref(&*node.r#ref))
                            .collect(),
                    ),
                ),
                (
                    "children",
                    refs(proof.children.iter().map(&proof_ref).collect::<R<_>>()?),
                ),
                (
                    "roots",
                    project_query_block_ir_pure_texts(
                        proof
                            .source
                            .roots
                            .iter()
                            .map(|root| {
                                dumps_authored(&_proof_root_data(
                                    root,
                                    requirement,
                                    proof,
                                    inspection,
                                    ast,
                                )?)
                            })
                            .collect::<R<_>>()?,
                    ),
                ),
            ],
        );
    }
    for entry in &inspection.terminals {
        if entry.reason != ProjectIRQueryBlockTerminalReason::ActiveInputsIrNonConcrete {
            continue;
        }
        let ProjectIRQueryBlockTerminalBlocker::Terminals(blockers) = &entry.blocker else {
            unreachable!("an active-inputs terminal is blocked by its input terminals")
        };
        for (ordinal, blocker) in blockers.iter().enumerate() {
            _record(
                records,
                Kind::TerminalInput,
                vec![
                    ("owner", one(_owner_ref(inspection, &entry.owner())?)),
                    ("ordinal", index(ordinal)),
                    ("blocker", one(_owner_ref(inspection, &blocker.owner())?)),
                ],
            );
        }
    }
    Ok(())
}

/// `type(root).__name__` of a retained single-match root.
fn root_name(root: &ProjectSingleMatchRoot) -> &'static str {
    use ProjectConcreteEffectiveOutputEntry as E;
    use ProjectSingleMatchRoot as Root;
    match root {
        Root::Entry(E::ProjectExistingEffectiveOutput(_)) => "ProjectExistingEffectiveOutput",
        Root::Entry(E::ProjectCompletedEffectiveOutput(_)) => "ProjectCompletedEffectiveOutput",
        Root::Entry(E::ProjectCompletedSetOutput(_)) => "ProjectCompletedSetOutput",
        Root::Entry(E::ProjectCompletedValuesOutput(_)) => "ProjectCompletedValuesOutput",
        Root::JoinInputUse(_) => "ProjectIRJoinInputUseOccurrence",
        Root::JoinedAggregation(_) => "ProjectConcreteJoinedAggregation",
        Root::NoJoinReplay(_) => "ProjectConcreteNoJoinReplay",
        Root::LogicalOperator(_) => "ProjectIRLogicalOperatorOccurrence",
        Root::RelationLimit(_) => "ProjectRelationLimit",
        Root::Condition(_) => "ProjectJoinCondition",
        Root::KeyMatch(_) => "ProjectJoinConditionKeyMatch",
        Root::Key(_) => "ProjectIROutputCandidateKey",
        Root::Equality(_) => "ProjectJoinConditionEquality",
    }
}

/// py: `_project/project_query_block_ir_inspection.py:4654` (the core's closed root family has no
/// `ProjectSingleMatchProof` or `ProjectCurrentBinaryJoin` root, so those branches are absent).
pub fn _proof_root_data(
    root: &ProjectSingleMatchRoot,
    requirement: &ProjectIRSingleMatchRetention,
    proof: &ProjectIRSingleMatchProofImage,
    inspection: &ProjectIRQueryBlockInspection,
    ast: &Ast,
) -> R<json::Value> {
    use ProjectSingleMatchRoot as Root;
    let position = |value: usize| jint(value as i64);
    let mut data = vec![("kind", jstr(root_name(root)))];
    match root {
        Root::Entry(ProjectConcreteEffectiveOutputEntry::ProjectCompletedValuesOutput(_)) => {
            return Err(type_error(
                "Proof observation requires a closed retained root family.",
            ));
        }
        Root::Entry(entry) => {
            let id = entry.py_id();
            let matches: Vec<_> = proof
                .producers
                .iter()
                .filter(|item| item.semantic_entry_id() == id)
                .collect();
            if matches.len() != 1 {
                return Err(value_error("Proof producer lost its exact IR entry image."));
            }
            data.push((
                "owner",
                jposition(_owner_ref(inspection, &matches[0].owner())?),
            ));
        }
        Root::KeyMatch(item) => data.push((
            "key_match",
            position(_position(
                &inspection.predicate_key_matches,
                item,
                "predicate key match",
            )?),
        )),
        Root::Equality(item) => data.push((
            "equality",
            position(_position(
                &inspection.predicate_equalities,
                item,
                "predicate equality",
            )?),
        )),
        Root::Key(key) => {
            let key_matches = proof
                .source
                .roots
                .iter()
                .filter_map(|item| match item {
                    Root::KeyMatch(found) if Arc::ptr_eq(&found.key, key) => Some(found),
                    _ => None,
                })
                .map(|found| {
                    Ok(position(_position(
                        &inspection.predicate_key_matches,
                        found,
                        "predicate key match",
                    )?))
                })
                .collect::<R<Vec<_>>>()?;
            if key_matches.is_empty() {
                return Err(value_error(
                    "Matched-key root lost its exact key-match proof.",
                ));
            }
            data.push(("key_matches", json::Value::Array(key_matches)));
        }
        Root::Condition(condition) => {
            data.push(("mode", jstr(&condition.mode)));
            data.push((
                "clause",
                _authored_data(
                    ast,
                    Some(condition.r#use.clause.raw()),
                    &condition.r#use.owner.identity.module_path,
                    false,
                )?,
            ));
        }
        Root::RelationLimit(limit) => {
            data.push(("owner", jposition(_owner_ref(inspection, &limit.owner)?)));
            data.push(("bound", jint(limit.row_count_upper_bound)));
            data.push((
                "clause",
                _authored_data(
                    ast,
                    Some(limit.clause.raw()),
                    &limit.owner.identity.module_path,
                    false,
                )?,
            ));
        }
        Root::JoinInputUse(r#use) => {
            // zip(..., strict=False) over the joins, strict over each JOIN's two uses.
            let mut uses = Vec::new();
            for (original, mapped) in requirement
                .assessment
                .joins
                .iter()
                .zip(&requirement.boundaries)
            {
                let mapped_uses = mapped.input_uses();
                for (old, new) in zip_strict(&original.input_uses, &mapped_uses)? {
                    if Arc::ptr_eq(old, r#use) {
                        uses.push(jint(new.r#ref.position));
                    }
                }
            }
            data.push(("uses", json::Value::Array(uses)));
        }
        Root::LogicalOperator(operator) => {
            data.push(("operator_kind", jstr(operator.kind.value())));
            data.push((
                "premise_nodes",
                json::Value::Array(
                    proof
                        .premise_nodes
                        .iter()
                        .map(|node| jint(node.r#ref.position))
                        .collect(),
                ),
            ));
        }
        Root::NoJoinReplay(replay) => {
            data.push(("owner", jposition(_owner_ref(inspection, &replay.owner)?)));
            data.push(("mode", jstr(replay.mode.value())));
        }
        Root::JoinedAggregation(aggregation) => {
            data.push((
                "owner",
                jposition(_owner_ref(
                    inspection,
                    &aggregation.input_filter.entry.owner,
                )?),
            ));
            data.push(("mode", jstr(aggregation.mode.value())));
        }
    }
    Ok(object(data))
}
