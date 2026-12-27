//! Placeholders of this crate's generated skeleton (tools/skeleton): Python types with no Rust
//! mapping yet (`Any`, `object`, third-party types), the anonymous unions, and names from crates
//! that are not ported yet (`unported::<module>::<Name>`: swap the path for the real crate once it
//! lands; the name is the same) or that sit above this crate (`upward`: crate-dag section 4).
#![allow(
    non_camel_case_types,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)]

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectConcreteWindowComputationOrProjectModuleWindowOutputFact {
    ProjectConcreteWindowComputation(std::sync::Arc<pietto_project_core::_project::project_joined_windows::ProjectConcreteWindowComputation>),
    ProjectModuleWindowOutputFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectDistinctGrainFactorIdentityOrProjectSetGrainFactorIdentityEtc2fe799 {
    ProjectDistinctGrainFactorIdentity(
        std::sync::Arc<
            pietto_project_core::_project::project_grain::ProjectDistinctGrainFactorIdentity,
        >,
    ),
    ProjectSetGrainFactorIdentity(
        std::sync::Arc<pietto_project_core::_project::project_grain::ProjectSetGrainFactorIdentity>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectDistinctGrainOriginOrProjectSetGrainOrigin {
    ProjectDistinctGrainOrigin(
        std::sync::Arc<pietto_project_core::_project::project_grain::ProjectDistinctGrainOrigin>,
    ),
    ProjectSetGrainOrigin(
        std::sync::Arc<pietto_project_core::_project::project_grain::ProjectSetGrainOrigin>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectExistingEffectiveOutputOrProjectCompletedEffectiveOutputEtcc82587 {
    ProjectExistingEffectiveOutput(
        std::sync::Arc<
            pietto_project_core::_project::project_completion::ProjectExistingEffectiveOutput,
        >,
    ),
    ProjectCompletedEffectiveOutput(
        std::sync::Arc<
            pietto_project_core::_project::project_final_outputs::ProjectCompletedEffectiveOutput,
        >,
    ),
    ProjectCompletedSetOutput(
        std::sync::Arc<
            pietto_project_core::_project::project_final_outputs::ProjectCompletedSetOutput,
        >,
    ),
    ProjectCompletedValuesOutput(
        std::sync::Arc<
            pietto_project_core::_project::project_final_outputs::ProjectCompletedValuesOutput,
        >,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRCompletedQueryBlockOutputOrProjectIRReboundExistingOutputEtc7bb4e8 {
    ProjectIRCompletedQueryBlockOutput(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRCompletedQueryBlockOutput>,
    ),
    ProjectIRReboundExistingOutput(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRReboundExistingOutput>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence {
    ProjectIRExpressionBlockUse(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRExpressionBlockUse>,
    ),
    ProjectIRJoinInputCorrespondence(
        std::sync::Arc<
            crate::_project::project_query_block_ir_algebra::ProjectIRJoinInputCorrespondence,
        >,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRJoinInputUseOccurrenceOrProjectIRUseOccurrence {
    ProjectIRJoinInputUseOccurrence(
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRJoinInputUseOccurrence>,
    ),
    ProjectIRUseOccurrence(
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRUseOccurrence>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectIRLogicalOperatorKindOrProjectIRQueryBlockOperatorExtensionKindEtc4943c8 {
    ProjectIRLogicalOperatorKind(
        pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind,
    ),
    ProjectIRQueryBlockOperatorExtensionKind(
        crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorExtensionKind,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671 {
    ProjectIRQueryBlockGrainOrigin(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockGrainOrigin>,
    ),
    ProjectIRQueryBlockRowDomainOrigin(
        std::sync::Arc<crate::_project::project_query_block_ir::ProjectIRQueryBlockRowDomainOrigin>,
    ),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRQueryBlockOperatorEvidenceOrProjectDistinct {
    ProjectIRQueryBlockOperatorEvidence(
        crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorEvidence,
    ),
    ProjectDistinct(
        std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectDistinct>,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrence {
    ProjectIRUseOccurrence(
        std::sync::Arc<pietto_project_core::_project::project_ir::ProjectIRUseOccurrence>,
    ),
    ProjectIROperatorFlowUseOccurrence(
        std::sync::Arc<
            pietto_project_core::_project::project_ir::ProjectIROperatorFlowUseOccurrence,
        >,
    ),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrenceEtc55a1aa {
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

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtc4531f8 {
    ProjectSelectedWindowResultBinding(std::sync::Arc<pietto_project_core::_project::project_joined_windows::ProjectSelectedWindowResultBinding>),
    ProjectModuleWindowOutputFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>),
    ProjectCompletedOutputField(std::sync::Arc<pietto_project_core::_project::project_final_outputs::ProjectCompletedOutputField>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtcc7a31e {
    ProjectSelectedWindowResultBinding(std::sync::Arc<pietto_project_core::_project::project_joined_windows::ProjectSelectedWindowResultBinding>),
    ProjectModuleWindowOutputFact(std::sync::Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleWindowOutputFact>),
}

/// Python `Any`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Any;

/// Python `Object`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Object;

/// Python `PropertyT`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PropertyT;

/// Python `Type`: no Rust mapping in the skeleton.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Type;

pub mod unported {
    pub mod errors {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Copy, Default)]
        pub struct Diagnostic;
    }
}

/// Python's `id(x)` for the shared objects this crate keys maps on: the address of the shared
/// allocation (a union value forwards to the object it holds), so `a.py_id() == b.py_id()` is
/// `a is b` while both are alive.
pub trait PyId {
    fn py_id(&self) -> usize;
}

impl<T: ?Sized> PyId for std::sync::Arc<T> {
    fn py_id(&self) -> usize {
        std::sync::Arc::as_ptr(self) as *const () as usize
    }
}

/// `PyId` for a union enum whose every variant holds one shared object.
macro_rules! py_id_union {
    ($($ty:path { $($variant:ident),+ $(,)? })+) => {$(
        impl PyId for $ty {
            fn py_id(&self) -> usize {
                use $ty as U;
                match self {
                    $(U::$variant(inner) => inner.py_id(),)+
                }
            }
        }
    )+};
}

py_id_union! {
    crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockVerificationCoordinate {
        ProjectIRPlanNodeRef, ProjectIROutputValueRef, ProjectIRInputSlotRef, ProjectIRUseRef,
    }
    pietto_project_core::_project::project_grain::ProjectGrainFactorIdentity {
        ProjectSourceGrainFactorIdentity, ProjectGroupedGrainFactorIdentity,
        ProjectDistinctGrainFactorIdentity, ProjectSetGrainFactorIdentity,
        ProjectRelationGrainFactorIdentity, ProjectJoinGrainFactorIdentity,
        CompiledGrainFactorIdentity,
    }
    pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput {
        ProjectIRRelationRowOutput, ProjectIRJoinRowOutput, ProjectIRRelationalRowOutputExtension,
    }
    pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry {
        ProjectExistingEffectiveOutput, ProjectEffectiveOutputTerminal,
        ProjectCompletedEffectiveOutput, ProjectCompletedSetOutput, ProjectCompletedValuesOutput,
        ProjectEffectiveOutputCompletionTerminal,
    }
    pietto_project_core::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry {
        ProjectExistingEffectiveOutput, ProjectCompletedEffectiveOutput,
        ProjectCompletedSetOutput, ProjectCompletedValuesOutput,
    }
    pietto_project_core::_project::project_completion::ProjectEffectiveOutputEntry {
        ProjectExistingEffectiveOutput, ProjectEffectiveOutputTerminal,
    }
    pietto_project_core::_project::project_final_outputs::ProjectFinalOutputRoot {
        ProjectConcreteJoinedQualify, ProjectConcreteNoJoinReplay,
    }
    pietto_project_core::_project::project_joined_qualify::ProjectJoinedQualifyResult {
        ProjectConcreteJoinedQualify, ProjectNonConcreteJoinedQualify,
    }
    pietto_project_core::_project::project_joined_windows::ProjectJoinedWindowStageResult {
        ProjectConcreteJoinedWindowStage, ProjectNonConcreteJoinedWindowStage,
    }
    pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationResult {
        ProjectConcreteJoinedAggregation, ProjectNonConcreteJoinedAggregation,
    }
    pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowFilterResult {
        ProjectConcreteJoinedRowFilter, ProjectNonConcreteJoinedRowFilter,
    }
}

/// `TypeError(message)`.
pub fn type_error(message: impl Into<String>) -> pyvalue::PyError {
    pyvalue::PyError {
        kind: pyvalue::PyErrorKind::TypeError,
        message: message.into(),
    }
}

/// `ValueError(message)`.
pub fn value_error(message: impl Into<String>) -> pyvalue::PyError {
    pyvalue::PyError {
        kind: pyvalue::PyErrorKind::ValueError,
        message: message.into(),
    }
}

/// `zip(a, b, strict=True)`, with CPython's `ValueError` text on a length mismatch.
pub fn zip_strict<'a, A, B>(
    a: &'a [A],
    b: &'a [B],
) -> Result<Vec<(&'a A, &'a B)>, pyvalue::PyError> {
    match a.len().cmp(&b.len()) {
        std::cmp::Ordering::Less => Err(value_error("zip() argument 2 is longer than argument 1")),
        std::cmp::Ordering::Greater => {
            Err(value_error("zip() argument 2 is shorter than argument 1"))
        }
        std::cmp::Ordering::Equal => Ok(a.iter().zip(b).collect()),
    }
}

/// `all(x is y for x, y in zip(actual, expected, strict=True))` with equal lengths.
pub fn same_objects<A: PyId, B: PyId>(actual: &[A], expected: &[B]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(x, y)| x.py_id() == y.py_id())
}

py_id_union! {
    ProjectIRQueryBlockGrainOriginOrProjectIRQueryBlockRowDomainOriginEtc483671 {
        ProjectIRQueryBlockGrainOrigin, ProjectIRQueryBlockRowDomainOrigin,
    }
    crate::_project::project_query_block_ir::ProjectIRQueryBlockOutputEffect {
        ProjectIREffectEvidence, ProjectIRQueryBlockEffectEvidence,
    }
    crate::_project::project_query_block_ir::ProjectIRQueryBlockWindowSelectedEvidence {
        ProjectConcreteWindowComputation, ProjectModuleWindowOutputFact,
    }
    crate::_project::project_query_block_ir::ProjectIRQueryBlockWindowHiddenEvidence {
        ProjectConcreteWindowComputation, ProjectNoJoinHiddenWindowComputation,
    }
}

py_id_union! {
    crate::_project::project_query_block_ir::ProjectIRQueryBlockEffectOutput {
        ProjectIRQueryBlockRowOutput, ProjectIRQueryBlockScalarOutput, ProjectIRJoinRowOutput,
    }
    pietto_project_core::_project::project_ir_properties::ProjectIRCurrentOutput {
        ProjectIRScalarFieldOutput, ProjectIRStageScalarFieldOutput, ProjectIRRelationRowOutput,
    }
}

py_id_union! {
    crate::_project::project_query_block_ir::ProjectIRActiveRowOutput {
        ProjectIRRelationRowOutput, ProjectIRQueryBlockRowOutput,
    }
    crate::_project::project_query_block_ir::ProjectIRQueryBlockInputRowOutput {
        ProjectIRRelationRowOutput, ProjectIRJoinRowOutput, ProjectIRQueryBlockRowOutput,
    }
    crate::_project::project_query_block_ir::ProjectIRQueryBlockEntry {
        ProjectIRReusedEffectiveOutput, ProjectIRReboundExistingOutput,
        ProjectIRCompletedQueryBlockOutput, ProjectIRCompletedSetOperationOutput,
        ProjectIRCompletedValuesOutput, ProjectIRQueryBlockTerminal,
    }
    ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence {
        ProjectIRExpressionBlockUse, ProjectIRJoinInputCorrespondence,
    }
    pietto_project_core::_project::project_final_outputs::ProjectCompletedOutputSource {
        ProjectConcreteJoinedNamespaceExpression, ProjectJoinedStageOutputOccurrence,
        ProjectSelectedWindowResultBinding, ProjectNoJoinScalarExpression,
        ProjectNoJoinGroupedOutput, ProjectModuleWindowOutputFact, ProjectModuleCollectReadFact,
        ProjectModuleNestedCarryFact,
    }
    crate::_project::project_query_block_ir::ProjectIRQueryBlockSemanticFieldSource {
        ProjectIROutputFieldOccurrence, ProjectJoinedRowFieldSemantics,
        ProjectJoinedStageOutputOccurrence, ProjectSelectedWindowResultBinding,
        ProjectNoJoinGroupedOutput, ProjectModuleWindowOutputFact, ProjectCompletedOutputField,
        ProjectCompletedSetOutputField, ProjectCompletedValuesOutputField, ProjectIRRowField,
        ProjectIRStageRowField,
    }
    ProjectSelectedWindowResultBindingOrProjectModuleWindowOutputFactEtcc7a31e {
        ProjectSelectedWindowResultBinding, ProjectModuleWindowOutputFact,
    }
}
py_id_union! {
    pietto_project_core::_project::project_single_match::ProjectSingleMatchRoot {
        Entry, JoinInputUse, JoinedAggregation, NoJoinReplay, LogicalOperator, RelationLimit,
        Condition, KeyMatch, Key, Equality,
    }
    crate::_project::project_query_block_ir::ProjectIRQueryBlockOperatorEvidence {
        ProjectConcreteJoinedRowFilter, ProjectConcreteJoinedAggregation,
        ProjectJoinedSatisfyingAnalysis, ProjectIRQueryBlockWindowEvidence,
        ProjectConcreteJoinedQualify, ProjectConcreteNoJoinReplay, ProjectCompletedEffectiveOutput,
        ProjectRelationOrdering, ProjectRelationLimit, ProjectIRDistinctComparison,
        ProjectCompletedSetOutput, ProjectCompletedValuesOutput,
    }
}
py_id_union! {
    crate::_project::project_query_block_ir_verification::ProjectIRQueryBlockCombinedUse {
        ProjectIRUseOccurrence, ProjectIROperatorFlowUseOccurrence,
        ProjectIRJoinInputUseOccurrence, ProjectIRSetInputUseOccurrence,
    }
}
py_id_union! {
    pietto_project_core::_project::project_ir::ProjectIRStructuralUseOccurrence {
        ProjectIRUseOccurrence, ProjectIROperatorFlowUseOccurrence,
    }
    ProjectIRUseOccurrenceOrProjectIROperatorFlowUseOccurrence {
        ProjectIRUseOccurrence, ProjectIROperatorFlowUseOccurrence,
    }
}
