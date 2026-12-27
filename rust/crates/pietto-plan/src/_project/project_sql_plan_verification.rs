//! Mirror of `pietto._project.project_sql_plan_verification` (`src/pietto/_project/project_sql_plan_verification.py`, 8048 lines; Pietto 191f0eed).
#![allow(clippy::mutable_key_type)] // plan refs hash by address (Python identity): interior mutability never moves a key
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

use pietto_ast::ast_nodes::{
    Ast, Definition, Expr, Id, LiteralOrigin, LiteralValue, NameOrDotted, NodeId, NodeKind,
    QueryParameter,
};
use pietto_diag::errors::Severity;
use pietto_project_core::_project::model::ProjectResolvedTypeKind;
use pietto_project_core::_project::module_catalog::{ProjectDeclarationOccurrence, occ_def_raw};
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::project_completion::ProjectCompletionDependency;
use pietto_project_core::_project::project_row_equivalence::{
    ProjectRowEquivalenceField, column_type, selected_field, untyped_none,
};
use pietto_project_core::_project::row_expression_type_facts::project_row_field_to_semantic_value_type;
use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as OccDef;
use pietto_qbir::_project::project_query_block_ir::{
    _active_output_identities, ProjectIRActiveRowOutput, ProjectIRCaptureStage,
    ProjectIRCaptureUse, ProjectIRConcreteQueryBlockEntry, ProjectIRQueryBlockEntry,
};
use pietto_qbir::_project::project_query_block_ir_verification::ProjectIRQueryBlockAnalysisBundle;
use pietto_qbir::py::PyId;
use pietto_semantic::semantic::expressions::query_parameter_value_type;
use pietto_semantic::semantic::model::{TypeKind, ValueTypeKind};
use pietto_semantic::semantic::relation_limits::{MAX_RELATION_LIMIT, resolved_limit};
use pietto_semantic::semantic::source_connectors::EXPLICIT_MODULE_CONNECTORS;

use crate::_project::project_sql_plan::{
    _binding_label, _binding_origin, _dependency_site, _dependency_symbol, _field_site,
    _nested_port, _operators, _origin_index, _owner_key, _require_roots, _root_inventory,
    ProjectSQLBindings, ProjectSQLBoundaryReason, ProjectSQLCapture, ProjectSQLCause,
    ProjectSQLInputEdge, ProjectSQLInputUse, ProjectSQLOrigin, ProjectSQLOriginEvidence,
    ProjectSQLOriginProvenance, ProjectSQLOriginRole, ProjectSQLPlan, ProjectSQLPlanRef,
    ProjectSQLPlanRefKind, ProjectSQLPlanScope, ProjectSQLPort, ProjectSQLSymbolNamespace, Raised,
    entry_owner, operator_kind, select_def,
};
use crate::_project::project_sql_plan_literals::{
    ProjectSQLFixedEnvelope, ProjectSQLLiteralPolicy, ProjectSQLLiteralPosition,
};
use crate::_project::project_sql_plan_requirements::demand_ref;
use crate::py::{
    ProjectSQLBindingsOrProjectSQLPlanUnavailable, ProjectSQLPlanOrProjectSQLPlanUnavailable,
    ProjectSQLPlanScopeOrProjectSQLPlanRef,
};

/// py: `_project/project_sql_plan_verification.py:185`
pub const _KNOWN_EXPRESSIONS: &[NodeKind] = &[
    NodeKind::LiteralExpr,
    NodeKind::NameExpr,
    NodeKind::DottedNameExpr,
    NodeKind::CallExpr,
    NodeKind::UnaryExpr,
    NodeKind::ConditionalExpr,
    NodeKind::MembershipExpr,
    NodeKind::RelationExistsExpr,
    NodeKind::AnyExpr,
    NodeKind::RelationScalarExpr,
    NodeKind::RelationMembershipExpr,
    NodeKind::CapturedFieldExpr,
    NodeKind::CastExpr,
    NodeKind::BinaryExpr,
    NodeKind::ComparisonExpr,
    NodeKind::BetweenExpr,
    NodeKind::IsNullExpr,
    NodeKind::WindowExpr,
];

/// py: `_project/project_sql_plan_verification.py:207`
pub const _KNOWN_DEFINITIONS: &[NodeKind] = &[
    NodeKind::TypeDef,
    NodeKind::EnumDef,
    NodeKind::ShapeDef,
    NodeKind::ConstraintDef,
    NodeKind::DeriveDef,
    NodeKind::SourceDef,
    NodeKind::TableDef,
    NodeKind::QueryDef,
    NodeKind::SetRelationDef,
    NodeKind::ValuesRelationDef,
    NodeKind::TableFunctionRelationDef,
    NodeKind::UnnestRelationDef,
];

/// py: `_project/project_sql_plan_verification.py:225`
/// The expected origin as the identities `_origin_matches` compares with `is`:
/// `id()` of the shared subject, owner, evidence and antecedents, the cause node.
pub struct _OriginSpec {
    pub subject: usize,
    pub role: ProjectSQLOriginRole,
    pub provenance: ProjectSQLOriginProvenance,
    pub owner: usize,
    pub cause: NodeId,
    pub evidence: usize,
    pub antecedents: Vec<usize>,
}

/// `id()` of a shared object.
fn id<T: ?Sized>(value: &Arc<T>) -> usize {
    value.py_id()
}

/// `id()` of the object a union holding shared objects holds.
macro_rules! union_id {
    ($value:expr; $ty:path { $($variant:ident),+ $(,)? }) => {{
        use $ty as U;
        match $value {
            $(U::$variant(inner) => id(inner),)+
        }
    }};
}

/// A site union's member as the general site union (the variant names agree).
macro_rules! as_site {
    ($value:expr; $ty:path { $($variant:ident),+ $(,)? }) => {{
        use $ty as U;
        match $value {
            $(U::$variant(inner) => {
                crate::_project::project_sql_plan_expressions::ProjectSQLSite::$variant(inner.clone())
            })+
        }
    }};
}

/// The node a union of node ids holds.
macro_rules! union_raw {
    ($value:expr; $ty:path { $($variant:ident),+ $(,)? }) => {{
        use $ty as U;
        match $value {
            $(U::$variant(inner) => inner.raw(),)+
        }
    }};
}

fn subject_id(subject: &ProjectSQLPlanScopeOrProjectSQLPlanRef) -> usize {
    union_id!(subject; ProjectSQLPlanScopeOrProjectSQLPlanRef { ProjectSQLPlanScope, ProjectSQLPlanRef })
}

/// `origin.cause` as its node.
pub fn cause_raw(cause: &ProjectSQLCause) -> NodeId {
    union_raw!(cause; ProjectSQLCause {
        SetOperationBody, ValuesBody, ValuesColumn, ValuesRelationDef, TableFunctionFromClause,
        TableFunctionRelationDef, UnnestRelationDef, DistinctClause, OrderByClause, LimitClause,
        JoinOnClause, SourceDef, TableDef, QueryDef, SetRelationDef, FromClause, JoinClause,
        SetOperand, SelectItem, LetBinding, WhereClause, Expression, SatisfyingClause, GroupByItem,
        CaptureClause, QualifyClause, OrderItem,
    })
}

fn field_site_raw(site: &crate::py::SourceDefOrTableDefEtc2e8a6a) -> NodeId {
    union_raw!(site; crate::py::SourceDefOrTableDefEtc2e8a6a {
        SourceDef, TableDef, QueryDef, SetRelationDef, SelectItem, ValuesColumn,
        TableFunctionRelationDef, UnnestRelationDef,
    })
}

fn dependency_site_raw(site: &crate::py::FromClauseOrJoinClauseOrSetOperand) -> NodeId {
    union_raw!(site; crate::py::FromClauseOrJoinClauseOrSetOperand { FromClause, JoinClause, SetOperand })
}

/// `id(origin.evidence)`.
pub fn evidence_id(evidence: &ProjectSQLOriginEvidence) -> usize {
    use crate::_project::project_sql_plan_expressions::{
        ProjectSQLOrdinaryEvidence, ProjectSQLScalarEvidence,
    };
    use crate::_project::{
        project_sql_plan_aggregation as aggregation, project_sql_plan_joins as joins,
        project_sql_plan_literals as literals, project_sql_plan_results as results,
        project_sql_plan_sets as sets, project_sql_plan_values as values,
        project_sql_plan_windows as windows,
    };
    use ProjectSQLOriginEvidence as E;
    let qualify = |q: &windows::Qualify| union_id!(q; windows::Qualify { ProjectNoJoinQualify, ProjectConcreteJoinedQualify });
    let aggregate_evidence = |e: &aggregation::Evidence| {
        union_id!(e; aggregation::Evidence {
            ProjectAggregateCompositionResultFact, ProjectAggregateExpressionAnalysis,
            ProjectConcreteJoinedNamespaceExpression, ProjectJoinedSatisfyingAnalysis,
            SatisfyingResultPredicateInfo,
        })
    };
    match evidence {
        E::Witness(w) => union_id!(w; literals::Witness {
            ProjectSQLLiteralSite, ProjectSQLLiteralSlot, ProjectSQLFixedLiteralValue,
            ProjectSQLBindUse,
        }),
        E::Witness2(w) => union_id!(w; sets::Witness {
            ProjectSQLSetBody, ProjectSQLSetOperand, ProjectSQLSetInput, ProjectSQLSetColumn,
        }),
        E::Witness3(w) => {
            union_id!(w; values::Witness { ProjectSQLValuesBody, ProjectSQLValuesColumn })
        }
        E::Witness4(w) => union_id!(w; results::Witness {
            ProjectSQLResultBoundary, ProjectSQLResultPort, ProjectSQLDistinct,
            ProjectSQLQuotientField, ProjectSQLOrder, ProjectSQLOrderItem,
            ProjectSQLOrderExpression, ProjectSQLOrderUse, ProjectSQLHiddenOrderRequirement,
            ProjectSQLResultLimit, ProjectSQLResultExport,
        }),
        E::Witness5(w) => union_id!(w; windows::Witness {
            ProjectSQLWindow, ProjectSQLWindowUse, ProjectSQLWindowArgument,
            ProjectSQLWindowPolicy, ProjectSQLWindowProjection,
        }),
        E::Qualify(q) => qualify(q),
        E::Witness6(w) => union_id!(w; aggregation::Witness {
            ProjectSQLAggregation, ProjectSQLGroupKey, ProjectSQLAggregate,
            ProjectSQLAggregateProjection, ProjectSQLAggregateRisk,
        }),
        E::Evidence(e) => aggregate_evidence(e),
        E::GroupKey(k) => union_id!(k; aggregation::GroupKey {
            ProjectGroupKeyFact, ProjectComputedGroupKeyFact, ProjectJoinedGroupKeyOccurrence,
            ProjectJoinedComputedGroupKeyOccurrence,
        }),
        E::Output(o) => union_id!(o; aggregation::Output {
            ProjectAggregateSelectedResult, ProjectGroupedSelectedResult,
            ProjectJoinedStageOutputOccurrence,
        }),
        E::Risk(r) => union_id!(r; aggregation::Risk {
            ProjectJoinedGroupProtection, ProjectJoinedAggregateGrainLinkage,
            ProjectJoinedAggregatePairLinkage,
        }),
        E::ProjectSQLScalarEvidence(s) => match s {
            ProjectSQLScalarEvidence::ProjectSQLOrdinaryEvidence(o) => {
                union_id!(o; ProjectSQLOrdinaryEvidence {
                    ProjectModuleLetBindingFact, ProjectModuleSelectExpressionFact,
                    ProjectModuleWhereFact, ProjectNoJoinScalarExpression,
                })
            }
            ProjectSQLScalarEvidence::ProjectModuleNestedCarryFact(x) => id(x),
            ProjectSQLScalarEvidence::ProjectJoinedLetValue(x) => id(x),
            ProjectSQLScalarEvidence::ProjectConcreteJoinedNamespaceExpression(x) => id(x),
            ProjectSQLScalarEvidence::ProjectJoinCondition(x) => id(x),
            ProjectSQLScalarEvidence::Evidence(e) => aggregate_evidence(e),
            ProjectSQLScalarEvidence::Qualify(q) => qualify(q),
        },
        E::ProjectSQLJoinWitness(w) => union_id!(w; joins::ProjectSQLJoinWitness {
            ProjectSQLJoin, ProjectSQLJoinInput, ProjectSQLJoinPort, ProjectSQLRelationshipMatch,
            ProjectSQLJoinTail, ProjectSQLSingleMatch, ProjectSQLSingleMatchProof,
        }),
        E::ProjectIRQueryBlockEntry(e) => e.py_id(),
        E::ProjectDeclarationOccurrence(x) => id(x),
        E::ProjectCompletionDependency(x) => id(x),
        E::ProjectExpressionBlockUse(x) => id(x),
        E::ProjectCaptureUse(x) => id(x),
        E::ProjectModuleSelectFact(x) => id(x),
        E::ProjectIROutputFieldOccurrence(x) => id(x),
        E::ProjectModuleLetBindingFact(x) => id(x),
        E::ProjectModuleWhereFact(x) => id(x),
        E::ProjectModuleSelectExpressionFact(x) => id(x),
        E::ProjectNoJoinScalarExpression(x) => id(x),
        E::ValueType(x) => id(x),
        E::ProjectRowField(x) => id(x),
        E::ProjectSQLCollect(x) => id(x),
        E::ProjectSQLUnnest(x) => id(x),
    }
}

/// `id(entry)` of a concrete entry (the shared object its variant holds).
fn entry_id(entry: &ProjectIRConcreteQueryBlockEntry) -> usize {
    union_id!(entry; ProjectIRConcreteQueryBlockEntry {
        ProjectIRReusedEffectiveOutput, ProjectIRReboundExistingOutput,
        ProjectIRCompletedQueryBlockOutput, ProjectIRCompletedSetOperationOutput,
        ProjectIRCompletedValuesOutput,
    })
}

/// `entry.active_output` (every concrete entry's `output` property returns it).
fn active_output(entry: &ProjectIRConcreteQueryBlockEntry) -> ProjectIRActiveRowOutput {
    use ProjectIRActiveRowOutput as O;
    use ProjectIRConcreteQueryBlockEntry as E;
    match entry {
        E::ProjectIRReusedEffectiveOutput(e) => {
            O::ProjectIRRelationRowOutput(e.active_output.clone())
        }
        E::ProjectIRReboundExistingOutput(e) => {
            O::ProjectIRRelationRowOutput(e.active_output.clone())
        }
        E::ProjectIRCompletedQueryBlockOutput(e) => {
            O::ProjectIRQueryBlockRowOutput(e.active_output.clone())
        }
        E::ProjectIRCompletedSetOperationOutput(e) => {
            O::ProjectIRQueryBlockRowOutput(e.active_output.clone())
        }
        E::ProjectIRCompletedValuesOutput(e) => {
            O::ProjectIRQueryBlockRowOutput(e.active_output.clone())
        }
    }
}

/// `edge.use.output` of any input edge.
fn edge_output(
    edge: &ProjectSQLInputEdge,
) -> &Arc<pietto_project_core::_project::project_ir::ProjectIROutputValueOccurrence> {
    use ProjectSQLInputEdge as E;
    match edge {
        E::ProjectIRCrossRelationEdge(e) => &e.r#use.output,
        E::ProjectIRQueryBlockRelationInputEdge(e) => &e.r#use.output,
        E::ProjectIRSetOperandInput(e) => &e.r#use.output,
        E::ProjectIRJoinInputCorrespondence(e) => &e.r#use.output,
    }
}

fn edge_id(edge: &ProjectSQLInputEdge) -> usize {
    union_id!(edge; ProjectSQLInputEdge {
        ProjectIRCrossRelationEdge, ProjectIRQueryBlockRelationInputEdge, ProjectIRSetOperandInput,
        ProjectIRJoinInputCorrespondence,
    })
}

/// `isinstance(owner.definition, SourceDef)`.
fn is_source(owner: &ProjectDeclarationOccurrence) -> bool {
    matches!(
        owner.definition,
        OccDef::Definition(Definition::SourceDef(_))
    )
}

/// `dict[key]`: a miss is Python's `KeyError`.
fn key<'a, K: std::hash::Hash + Eq, V>(
    map: &'a indexmap::IndexMap<K, V>,
    k: &K,
) -> Result<&'a V, Raised> {
    map.get(k).ok_or_else(|| Raised::new("KeyError", ""))
}

/// py: `_project/project_sql_plan_verification.py:236`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectSQLPlanVerificationIssue {
    /// `LITERAL_TRANSPORT`
    LiteralTransport,
    /// `QUERY_PARAMETERS`
    QueryParameters,
    /// `NON_CONCRETE`
    NonConcrete,
    /// `ROOT_CONTINUITY`
    RootContinuity,
    /// `UNSUPPORTED_SHAPE`
    UnsupportedShape,
    /// `STRUCTURE`
    Structure,
    /// `PORTS_AND_PROJECTIONS`
    PortsAndProjections,
    /// `ORIGINS`
    Origins,
    /// `DEMANDS`
    Demands,
    /// `SYMBOLS`
    Symbols,
}
impl ProjectSQLPlanVerificationIssue {
    pub const ALL: &'static [Self] = &[
        Self::LiteralTransport,
        Self::QueryParameters,
        Self::NonConcrete,
        Self::RootContinuity,
        Self::UnsupportedShape,
        Self::Structure,
        Self::PortsAndProjections,
        Self::Origins,
        Self::Demands,
        Self::Symbols,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::LiteralTransport => "literal_transport",
            Self::QueryParameters => "query_parameters",
            Self::NonConcrete => "non_concrete",
            Self::RootContinuity => "root_continuity",
            Self::UnsupportedShape => "unsupported_shape",
            Self::Structure => "structure",
            Self::PortsAndProjections => "ports_and_projections",
            Self::Origins => "origins",
            Self::Demands => "demands",
            Self::Symbols => "symbols",
        }
    }
}
impl PartialOrd for ProjectSQLPlanVerificationIssue {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ProjectSQLPlanVerificationIssue {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// Python's `except (AttributeError, IndexError, KeyError, TypeError, ValueError)`.
fn caught(raised: &Raised) -> bool {
    matches!(
        raised.class,
        "AttributeError" | "IndexError" | "KeyError" | "TypeError" | "ValueError"
    )
}

/// py: `_project/project_sql_plan_verification.py:249`
/// Equal length and pairwise identity; the `tuple` type check is the Rust slice.
pub fn _same<T>(actual: &[Arc<T>], expected: &[Arc<T>]) -> bool {
    actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// py: `_project/project_sql_plan_verification.py:257`
pub fn _ref(
    r#ref: &ProjectSQLPlanRef,
    scope: &Arc<ProjectSQLPlanScope>,
    kind: ProjectSQLPlanRefKind,
    position: usize,
) -> bool {
    Arc::ptr_eq(&r#ref.scope, scope)
        && r#ref.kind == kind
        && i64::try_from(position).is_ok_and(|position| r#ref.position == position)
}

/// py: `_project/project_sql_plan_verification.py:267`
/// The element class check is the Rust element type; `ref_of` reads `value.ref`.
pub fn _inventory<T>(
    values: &[T],
    ref_of: impl Fn(&T) -> &Arc<ProjectSQLPlanRef>,
    scope: &Arc<ProjectSQLPlanScope>,
    kind: ProjectSQLPlanRefKind,
) -> bool {
    values
        .iter()
        .enumerate()
        .all(|(i, value)| _ref(ref_of(value), scope, kind, i))
}

/// py: `_project/project_sql_plan_verification.py:275`
pub fn _origin_matches(
    origin: &ProjectSQLOrigin,
    spec: &_OriginSpec,
    scope: &Arc<ProjectSQLPlanScope>,
    position: usize,
) -> bool {
    _ref(
        &origin.r#ref,
        scope,
        ProjectSQLPlanRefKind::Origin,
        position,
    ) && subject_id(&origin.subject) == spec.subject
        && origin.role == spec.role
        && origin.provenance == spec.provenance
        && id(&origin.owner) == spec.owner
        && cause_raw(&origin.cause) == spec.cause
        && evidence_id(&origin.evidence) == spec.evidence
        && origin.antecedents.len() == spec.antecedents.len()
        && origin
            .antecedents
            .iter()
            .zip(&spec.antecedents)
            .all(|(a, b)| id(a) == *b)
}

/// `origins` equal `expected` position by position (the closing check of each
/// `_*_origins*` family).
fn origins_match(
    origins: &[Arc<ProjectSQLOrigin>],
    expected: &[_OriginSpec],
    scope: &Arc<ProjectSQLPlanScope>,
) -> bool {
    origins.len() == expected.len()
        && origins
            .iter()
            .zip(expected)
            .enumerate()
            .all(|(i, (o, spec))| _origin_matches(o, spec, scope, i))
}

/// py: `_project/project_sql_plan_verification.py:294`
pub fn _binding_structure(
    ast: &Ast,
    bindings: &ProjectSQLBindings,
    entries: &[ProjectIRConcreteQueryBlockEntry],
    dependencies: &[Arc<ProjectCompletionDependency>],
    edges: &[ProjectSQLInputEdge],
) -> Result<bool, Raised> {
    use ProjectSQLPlanRefKind as K;
    let scope = &bindings.scope;
    let definitions = &bindings.definitions;
    if !_inventory(definitions, |d| &d.r#ref, scope, K::Definition)
        || definitions.len() != entries.len()
        || definitions
            .iter()
            .zip(entries)
            .any(|(d, e)| entry_id(&d.entry) != entry_id(e))
    {
        return Ok(false);
    }
    if definitions.iter().any(|d| {
        !_KNOWN_DEFINITIONS.contains(&ast.kind(occ_def_raw(&entry_owner(&d.entry).definition)))
    }) {
        return Ok(false);
    }
    let by_owner: indexmap::IndexMap<_, _> = definitions
        .iter()
        .map(|d| (_owner_key(&entry_owner(&d.entry)), d))
        .collect();
    let source_defs: Vec<_> = definitions
        .iter()
        .filter(|d| is_source(&entry_owner(&d.entry)))
        .collect();
    if bindings.sources.len() != source_defs.len() {
        return Ok(false);
    }
    for (source, definition) in bindings.sources.iter().zip(&source_defs) {
        let owner = entry_owner(&definition.entry);
        let OccDef::Definition(Definition::SourceDef(declaration)) = owner.definition else {
            return Ok(false);
        };
        let Expr::CallExpr(connector) = ast.get(declaration).connector else {
            return Ok(false);
        };
        let call = ast.get(connector);
        if call.arguments.len() != 1 {
            return Ok(false);
        }
        let Expr::LiteralExpr(argument) = call.arguments[0] else {
            return Ok(false);
        };
        if !matches!(ast.get(argument).value, LiteralValue::Str(_)) {
            return Ok(false);
        }
        let spelling = match call.callee {
            NameOrDotted::NameExpr(name) => ast.get(name).name.clone(),
            NameOrDotted::DottedNameExpr(dotted) => ast.get(dotted).parts.join("."),
        };
        let ProjectIRConcreteQueryBlockEntry::ProjectIRReusedEffectiveOutput(entry) =
            &definition.entry
        else {
            return Ok(false);
        };
        let module = usize::try_from(owner.module_position)
            .ok()
            .and_then(|p| scope.completed.semantic_result.modules.get(p))
            .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
        if !Arc::ptr_eq(&source.r#ref, &definition.r#ref)
            || !Arc::ptr_eq(&source.source, entry)
            || source.declaration != declaration
            || source.connector != connector
            || !EXPLICIT_MODULE_CONNECTORS.contains(&spelling.as_str())
            || !Arc::ptr_eq(&source.module, module)
        {
            return Ok(false);
        }
    }
    if !_inventory(&bindings.input_uses, |u| &u.r#ref, scope, K::InputUse)
        || bindings.input_uses.len() != dependencies.len()
    {
        return Ok(false);
    }
    let origins = _origin_index(scope)?;
    // zip(strict=True) over three: a short `edges` raises ValueError (caught).
    if edges.len() != dependencies.len() {
        return Err(Raised::value_error(
            "zip() argument 3 is shorter than arguments 1-2",
        ));
    }
    for ((r#use, dep), edge) in bindings.input_uses.iter().zip(dependencies).zip(edges) {
        let producer = key(&by_owner, &_owner_key(&dep.target))?;
        let consumer = key(&by_owner, &_owner_key(&dep.consumer))?;
        if !Arc::ptr_eq(&r#use.dependency, dep)
            || edge_id(&r#use.edge) != edge_id(edge)
            || !Arc::ptr_eq(&r#use.producer, &producer.r#ref)
            || !Arc::ptr_eq(&r#use.consumer, &consumer.r#ref)
            || producer.r#ref.position >= consumer.r#ref.position
            || !Arc::ptr_eq(
                edge_output(edge),
                &producer.entry.active_output_occurrence(),
            )
            || !Arc::ptr_eq(&r#use.binding, &_dependency_symbol(dep)?)
            || !Arc::ptr_eq(
                &r#use.origin_path,
                &_binding_origin(&r#use.binding, &origins)?,
            )
        {
            return Ok(false);
        }
    }
    if !_inventory(&bindings.boundaries, |b| &b.r#ref, scope, K::Boundary)
        || bindings.boundaries.len() != bindings.input_uses.len()
    {
        return Ok(false);
    }
    for (boundary, r#use) in bindings.boundaries.iter().zip(&bindings.input_uses) {
        let expected = if is_source(&r#use.dependency.target) {
            ProjectSQLBoundaryReason::SourceInput
        } else {
            ProjectSQLBoundaryReason::NamedInput
        };
        if !Arc::ptr_eq(&boundary.r#use, r#use) || boundary.reason != expected {
            return Ok(false);
        }
    }
    // Every retained expression edge of a closure consumer, in ledger order;
    // each reads its whole active producer, never an input slot.
    let root = scope.analysis_bundle.root();
    let expected_reads: Vec<_> = root
        .expression_uses
        .iter()
        .filter(|edge| by_owner.contains_key(&_owner_key(&edge.r#use.consumer)))
        .collect();
    if !_inventory(
        &bindings.expression_block_uses,
        |u| &u.r#ref,
        scope,
        K::ExpressionBlockUse,
    ) || bindings.expression_block_uses.len() != expected_reads.len()
    {
        return Ok(false);
    }
    for (block_use, edge) in bindings.expression_block_uses.iter().zip(expected_reads) {
        let producer = key(&by_owner, &_owner_key(&edge.r#use.target))?;
        let consumer = key(&by_owner, &_owner_key(&edge.r#use.consumer))?;
        // `edge.use.evidence.read.expression is edge.use.expression` holds by
        // definition (the property reads that field), so it is not re-checked.
        if !Arc::ptr_eq(&block_use.edge, edge)
            || !Arc::ptr_eq(&block_use.producer, &producer.r#ref)
            || !Arc::ptr_eq(&block_use.consumer, &consumer.r#ref)
            || producer.r#ref.position >= consumer.r#ref.position
            || edge.producer.py_id() != entry_id(&producer.entry)
            || edge.consumer.py_id() != entry_id(&consumer.entry)
            || edge.output.as_ref().map(PyId::py_id) != Some(active_output(&producer.entry).py_id())
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// py: `_project/project_sql_plan_verification.py:410`
pub fn _binding_ports(_ast: &Ast, bindings: &ProjectSQLBindings) -> Result<bool, Raised> {
    use ProjectSQLPlanRefKind as K;
    let scope = &bindings.scope;
    let (mut source_ports, mut all_exports, mut input_ports) = (Vec::new(), Vec::new(), Vec::new());
    for definition in &bindings.definitions {
        let entry = &definition.entry;
        let output = active_output(entry);
        let identities = _active_output_identities(&output)?;
        let properties = entry.active_properties();
        let fields = &properties.relational.fields;
        if definition.exports.len() != fields.len() {
            return Ok(false);
        }
        let source = is_source(&entry_owner(entry));
        let (target, kind) = if source {
            (&mut source_ports, K::SourcePort)
        } else {
            (&mut all_exports, K::Export)
        };
        // zip(strict=True): the exports already match the fields in length.
        if identities.len() != fields.len() {
            return Err(Raised::value_error(if identities.len() < fields.len() {
                "zip() argument 3 is shorter than arguments 1-2"
            } else {
                "zip() argument 3 is longer than arguments 1-2"
            }));
        }
        for (position, ((port, actual), identity)) in definition
            .exports
            .iter()
            .zip(fields)
            .zip(&identities)
            .enumerate()
        {
            let position = i64::try_from(position).ok();
            if !_ref(&port.r#ref, scope, kind, target.len())
                || !Arc::ptr_eq(&port.owner, &definition.r#ref)
                || !Arc::ptr_eq(&port.field, actual)
                || !Arc::ptr_eq(&port.identity, identity)
                || port.producer_port.is_some()
                || actual.output.py_id() != output.py_id()
                || Some(actual.field_position) != position
                || Some(identity.field_position) != position
            {
                return Ok(false);
            }
            target.push(port.clone());
        }
    }
    let definitions: indexmap::IndexMap<_, _> =
        bindings.definitions.iter().map(|d| (&d.r#ref, d)).collect();
    for r#use in &bindings.input_uses {
        let producer = key(&definitions, &&r#use.producer)?;
        if r#use.ports.len() != producer.exports.len() {
            return Ok(false);
        }
        for (port, export) in r#use.ports.iter().zip(&producer.exports) {
            if !_ref(&port.r#ref, scope, K::InputPort, input_ports.len())
                || !Arc::ptr_eq(&port.owner, &r#use.r#ref)
                || !port
                    .producer_port
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(p, &export.r#ref))
                || !Arc::ptr_eq(&port.field, &export.field)
                || !Arc::ptr_eq(&port.identity, &export.identity)
            {
                return Ok(false);
            }
            input_ports.push(port.clone());
        }
    }
    Ok(_same(&bindings.source_ports, &source_ports)
        && _same(&bindings.input_ports, &input_ports)
        && _same(&bindings.all_exports, &all_exports))
}

/// py: `_project/project_sql_plan_verification.py:470`
pub fn _symbols(bindings: &ProjectSQLBindings) -> Result<bool, Raised> {
    use ProjectSQLSymbolNamespace as N;
    let scope = &bindings.scope;
    if !_inventory(
        &bindings.symbols,
        |s| &s.r#ref,
        scope,
        ProjectSQLPlanRefKind::Symbol,
    ) {
        return Ok(false);
    }
    let mut uses: indexmap::IndexMap<&Arc<ProjectSQLPlanRef>, Vec<&Arc<ProjectSQLInputUse>>> =
        bindings
            .definitions
            .iter()
            .map(|d| (&d.r#ref, Vec::new()))
            .collect();
    for r#use in &bindings.input_uses {
        uses.get_mut(&r#use.consumer)
            .ok_or_else(|| Raised::new("KeyError", ""))?
            .push(r#use);
    }
    let mut expected = Vec::new();
    for definition in &bindings.definitions {
        let local = &uses[&definition.r#ref];
        for (i, u) in local.iter().enumerate() {
            expected.push((
                &definition.r#ref,
                N::RelationUse,
                i,
                &u.r#ref,
                _binding_label(&u.dependency)?,
            ));
        }
        let ports = local
            .iter()
            .flat_map(|u| u.ports.iter())
            .chain(definition.exports.iter());
        for (i, p) in ports.enumerate() {
            expected.push((
                &definition.r#ref,
                N::FieldPort,
                i,
                &p.r#ref,
                p.identity.name.clone(),
            ));
        }
    }
    Ok(expected.len() == bindings.symbols.len()
        && bindings.symbols.iter().zip(&expected).all(
            |(s, (scope, namespace, position, subject, label))| {
                Arc::ptr_eq(&s.scope, scope)
                    && s.namespace == *namespace
                    && i64::try_from(*position).is_ok_and(|position| s.position == position)
                    && Arc::ptr_eq(&s.subject, subject)
                    && s.label == *label
            },
        ))
}

/// py: `_project/project_sql_plan_verification.py:515`
pub fn _binding_origins(ast: &Ast, bindings: &ProjectSQLBindings) -> Result<bool, Raised> {
    use ProjectSQLOriginProvenance as P;
    use ProjectSQLOriginRole as R;
    let scope = &bindings.scope;
    let spec = |subject: usize,
                role,
                provenance,
                owner: &Arc<ProjectDeclarationOccurrence>,
                cause: NodeId,
                evidence: usize,
                antecedents: Vec<usize>| _OriginSpec {
        subject,
        role,
        provenance,
        owner: id(owner),
        cause,
        evidence,
        antecedents,
    };
    let owner = &scope.selected_owner;
    let mut expected = vec![spec(
        id(scope),
        R::SelectedOwner,
        P::GeneratedStructure,
        owner,
        occ_def_raw(&owner.definition),
        id(owner),
        vec![],
    )];
    let definitions: indexmap::IndexMap<_, _> =
        bindings.definitions.iter().map(|d| (&d.r#ref, d)).collect();
    let uses: indexmap::IndexMap<_, _> =
        bindings.input_uses.iter().map(|u| (&u.r#ref, u)).collect();
    let ports: indexmap::IndexMap<_, _> = bindings
        .definitions
        .iter()
        .flat_map(|d| d.exports.iter())
        .chain(&bindings.input_ports)
        .map(|p| (&p.r#ref, p))
        .collect();
    for definition in &bindings.definitions {
        let entry = &definition.entry;
        let owner = entry_owner(entry);
        expected.push(spec(
            id(&definition.r#ref),
            R::Definition,
            P::GeneratedStructure,
            &owner,
            occ_def_raw(&owner.definition),
            entry_id(entry),
            vec![],
        ));
        let role = if is_source(&owner) {
            R::SourcePort
        } else {
            R::StageExport
        };
        for (i, port) in definition.exports.iter().enumerate() {
            expected.push(spec(
                id(&port.r#ref),
                role,
                P::Value,
                &owner,
                field_site_raw(&_field_site(ast, entry, i as i64)?),
                id(&port.field),
                vec![id(&definition.r#ref)],
            ));
        }
    }
    for s in &bindings.sources {
        let owner = s.source.owner();
        expected.push(spec(
            id(&s.r#ref),
            R::SourceDescriptor,
            P::GeneratedStructure,
            &owner,
            s.declaration.raw(),
            id(&owner),
            vec![],
        ));
    }
    for r#use in &bindings.input_uses {
        let dep = &r#use.dependency;
        let provenance = if matches!(dep.evidence, pietto_project_core::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c::ProjectResolvedModuleRelationReference(_)) {
            P::GeneratedStructure
        } else {
            P::Membership
        };
        let site = dependency_site_raw(&_dependency_site(dep));
        expected.push(spec(
            id(&r#use.r#ref),
            R::InputUse,
            provenance,
            &dep.consumer,
            site,
            id(dep),
            vec![id(&r#use.producer)],
        ));
        for p in &r#use.ports {
            // `cast(ProjectSQLPlanRef, p.producer_port)`: a missing port is `id(None)`.
            let producer_port = p.producer_port.as_ref().map_or(0, id);
            expected.push(spec(
                id(&p.r#ref),
                R::InputPort,
                P::Value,
                &dep.consumer,
                site,
                id(&p.field),
                vec![id(&r#use.r#ref), producer_port],
            ));
        }
    }
    for boundary in &bindings.boundaries {
        let dep = &boundary.r#use.dependency;
        expected.push(spec(
            id(&boundary.r#ref),
            R::Boundary,
            P::GeneratedStructure,
            &dep.consumer,
            dependency_site_raw(&_dependency_site(dep)),
            id(dep),
            vec![id(&boundary.r#use.r#ref)],
        ));
    }
    for block_use in &bindings.expression_block_uses {
        let edge = &block_use.edge.r#use;
        expected.push(spec(
            id(&block_use.r#ref),
            R::ExpressionBlockUse,
            P::GeneratedStructure,
            &edge.consumer,
            edge.evidence.read.expression.raw(),
            id(edge),
            vec![id(&block_use.producer)],
        ));
    }
    for symbol in &bindings.symbols {
        let owner = entry_owner(&key(&definitions, &&symbol.scope)?.entry);
        let (cause, evidence) = if symbol.namespace == ProjectSQLSymbolNamespace::RelationUse {
            let dep = &key(&uses, &&symbol.subject)?.dependency;
            (dependency_site_raw(&_dependency_site(dep)), id(dep))
        } else {
            let port = key(&ports, &&symbol.subject)?;
            let cause = match uses.get(&port.owner) {
                Some(r#use) => dependency_site_raw(&_dependency_site(&r#use.dependency)),
                None => field_site_raw(&_field_site(
                    ast,
                    &key(&definitions, &&port.owner)?.entry,
                    port.field.field_position,
                )?),
            };
            (cause, id(&port.field))
        };
        expected.push(spec(
            id(&symbol.r#ref),
            R::Symbol,
            P::GeneratedStructure,
            &owner,
            cause,
            evidence,
            vec![id(&symbol.subject)],
        ));
    }
    if bindings.demands.len() != bindings.sources.len() + _scalar_exports(bindings).len() {
        return Ok(false);
    }
    let mut demands = bindings.demands.iter().map(demand_ref);
    for source in &bindings.sources {
        let owner = source.source.owner();
        expected.push(spec(
            id(demands.next().expect("one demand per source")),
            R::Demand,
            P::GeneratedStructure,
            &owner,
            source.declaration.raw(),
            id(&owner),
            vec![id(&source.r#ref)],
        ));
    }
    for definition in &bindings.definitions {
        let owner = entry_owner(&definition.entry);
        if is_source(&owner) {
            continue;
        }
        for (j, port) in definition.exports.iter().enumerate() {
            if _nested_port(port) {
                continue;
            }
            // Python's `bindings.demands[i]` past the end is an IndexError.
            let demand = demands
                .next()
                .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
            expected.push(spec(
                id(demand),
                R::Demand,
                P::TypeProof,
                &owner,
                field_site_raw(&_field_site(ast, &definition.entry, j as i64)?),
                id(&port.field),
                vec![id(&port.r#ref)],
            ));
        }
    }
    Ok(origins_match(&bindings.origins, &expected, scope))
}

/// py: `_project/project_sql_plan_verification.py:700`
/// The exports with an export representation demand: every one but a nested
/// export, whose representation is its COLLECT_EXPORT demand.
pub fn _scalar_exports(bindings: &ProjectSQLBindings) -> Vec<Arc<ProjectSQLPort>> {
    bindings
        .all_exports
        .iter()
        .filter(|p| !_nested_port(p))
        .cloned()
        .collect()
}

/// py: `_project/project_sql_plan_verification.py:706`
pub fn _binding_demands(_ast: &Ast, bindings: &ProjectSQLBindings) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan::ProjectSQLDemand as Demand;
    let scalar_exports = _scalar_exports(bindings);
    if bindings.demands.len() != bindings.sources.len() + scalar_exports.len() {
        return Ok(false);
    }
    let origins: Vec<_> = bindings
        .origins
        .iter()
        .filter(|o| o.role == ProjectSQLOriginRole::Demand)
        .collect();
    if origins.len() != bindings.demands.len() {
        return Ok(false);
    }
    let subject_is = |origin: &ProjectSQLOrigin, r#ref: &Arc<ProjectSQLPlanRef>| matches!(&origin.subject, ProjectSQLPlanScopeOrProjectSQLPlanRef::ProjectSQLPlanRef(s) if Arc::ptr_eq(s, r#ref));
    for (i, (demand, origin)) in bindings.demands.iter().zip(&origins).enumerate() {
        // Each position admits one demand class; any other class fails this check
        // whichever of the Python conditions reports it first.
        let valid = if i < bindings.sources.len() {
            let source = &bindings.sources[i];
            matches!(demand, Demand::ProjectSQLSourceRealizationDemand(d)
                if _ref(&d.r#ref, &bindings.scope, ProjectSQLPlanRefKind::Demand, i)
                    && Arc::ptr_eq(&d.origin, &origin.r#ref)
                    && subject_is(origin, &d.r#ref)
                    && Arc::ptr_eq(&d.source, source)
                    && Arc::ptr_eq(&d.subject, &source.r#ref))
        } else {
            let port = &scalar_exports[i - bindings.sources.len()];
            matches!(demand, Demand::ProjectSQLExportRepresentationDemand(d)
                if _ref(&d.r#ref, &bindings.scope, ProjectSQLPlanRefKind::Demand, i)
                    && Arc::ptr_eq(&d.origin, &origin.r#ref)
                    && subject_is(origin, &d.r#ref)
                    && Arc::ptr_eq(&d.subject, &port.r#ref)
                    && Arc::ptr_eq(&d.field, &port.field)
                    && Arc::ptr_eq(&d.logical_type, &port.field.evidence.resolved_type)
                    && d.nullability == port.field.effective_nullability)
        };
        if !valid {
            return Ok(false);
        }
    }
    Ok(true)
}

/// py: `_project/project_sql_plan_verification.py:745`
pub fn _verify_bindings(
    ast: &Ast,
    bindings: &ProjectSQLBindingsOrProjectSQLPlanUnavailable,
    completed: &Arc<ProjectConcreteCompletedSemanticResult>,
    bundle: &Arc<ProjectIRQueryBlockAnalysisBundle>,
    selected: &Arc<ProjectDeclarationOccurrence>,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use ProjectSQLPlanVerificationIssue as Issue;
    let ProjectSQLBindingsOrProjectSQLPlanUnavailable::ProjectSQLBindings(bindings) = bindings
    else {
        return Ok(vec![Issue::NonConcrete]);
    };
    let roots = (|| -> Result<_, Raised> {
        _require_roots(completed, bundle, selected)?;
        let scope = &bindings.scope;
        if !Arc::ptr_eq(&scope.completed, completed)
            || !Arc::ptr_eq(&scope.analysis_bundle, bundle)
            || !Arc::ptr_eq(&scope.selected_owner, selected)
            || !completed.ok
            || completed
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Error)
        {
            return Ok(None);
        }
        _root_inventory(scope).map(Some)
    })();
    let (entries, dependencies, edges) = match roots {
        Ok(Some(inventory)) => inventory,
        Ok(None) => return Ok(vec![Issue::RootContinuity]),
        // This handler names no IndexError: that one escapes to the caller.
        Err(raised) if caught(&raised) && raised.class != "IndexError" => {
            return Ok(vec![Issue::RootContinuity]);
        }
        Err(raised) => return Err(raised),
    };
    let checks: [(Issue, &dyn Fn() -> Result<bool, Raised>); 5] = [
        (Issue::Structure, &|| {
            _binding_structure(ast, bindings, &entries, &dependencies, &edges)
        }),
        (Issue::PortsAndProjections, &|| {
            _binding_ports(ast, bindings)
        }),
        (Issue::Symbols, &|| _symbols(bindings)),
        (Issue::Origins, &|| _binding_origins(ast, bindings)),
        (Issue::Demands, &|| _binding_demands(ast, bindings)),
    ];
    let mut issues = Vec::new();
    for (issue, check) in checks {
        let valid = match check() {
            Ok(valid) => valid,
            Err(raised) if caught(&raised) => false,
            Err(raised) => return Err(raised),
        };
        if !valid {
            issues.push(issue);
        }
    }
    Ok(issues)
}

/// py: `_project/project_sql_plan_verification.py:785`
pub struct ProjectSQLBindingVerification {
    pub bindings: ProjectSQLBindingsOrProjectSQLPlanUnavailable,
    pub completed: Arc<ProjectConcreteCompletedSemanticResult>,
    pub analysis_bundle: Arc<ProjectIRQueryBlockAnalysisBundle>,
    pub selected_owner: Arc<ProjectDeclarationOccurrence>,
    pub issues: Vec<ProjectSQLPlanVerificationIssue>,
}
impl PartialEq for ProjectSQLBindingVerification {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLBindingVerification {}
impl std::hash::Hash for ProjectSQLBindingVerification {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLBindingVerification {
    /// py: lines 785-799 (the dataclass `__init__` and its `__post_init__`).
    pub fn new(
        ast: &Ast,
        bindings: ProjectSQLBindingsOrProjectSQLPlanUnavailable,
        completed: Arc<ProjectConcreteCompletedSemanticResult>,
        analysis_bundle: Arc<ProjectIRQueryBlockAnalysisBundle>,
        selected_owner: Arc<ProjectDeclarationOccurrence>,
    ) -> Result<Self, Raised> {
        let issues = _verify_bindings(
            ast,
            &bindings,
            &completed,
            &analysis_bundle,
            &selected_owner,
        )?;
        Ok(Self {
            bindings,
            completed,
            analysis_bundle,
            selected_owner,
            issues,
        })
    }
    /// py: line 802
    pub fn verified(&self) -> bool {
        self.issues.is_empty()
    }
}

/// py: `_project/project_sql_plan_verification.py:806`
pub fn verify_project_sql_bindings(
    ast: &Ast,
    bindings: &ProjectSQLBindingsOrProjectSQLPlanUnavailable,
    completed: &Arc<ProjectConcreteCompletedSemanticResult>,
    analysis_bundle: &Arc<ProjectIRQueryBlockAnalysisBundle>,
    selected_owner: &Arc<ProjectDeclarationOccurrence>,
) -> Result<Arc<ProjectSQLBindingVerification>, Raised> {
    ProjectSQLBindingVerification::new(
        ast,
        bindings.clone(),
        completed.clone(),
        analysis_bundle.clone(),
        selected_owner.clone(),
    )
    .map(Arc::new)
}

/// A concrete entry as the general entry union (same shared object).
fn block_entry(entry: &ProjectIRConcreteQueryBlockEntry) -> ProjectIRQueryBlockEntry {
    use ProjectIRConcreteQueryBlockEntry as C;
    use ProjectIRQueryBlockEntry as E;
    match entry {
        C::ProjectIRReusedEffectiveOutput(e) => E::ProjectIRReusedEffectiveOutput(e.clone()),
        C::ProjectIRReboundExistingOutput(e) => E::ProjectIRReboundExistingOutput(e.clone()),
        C::ProjectIRCompletedQueryBlockOutput(e) => {
            E::ProjectIRCompletedQueryBlockOutput(e.clone())
        }
        C::ProjectIRCompletedSetOperationOutput(e) => {
            E::ProjectIRCompletedSetOperationOutput(e.clone())
        }
        C::ProjectIRCompletedValuesOutput(e) => E::ProjectIRCompletedValuesOutput(e.clone()),
    }
}

/// `id(entry)` of any query-block entry.
fn block_entry_id(entry: &ProjectIRQueryBlockEntry) -> usize {
    union_id!(entry; ProjectIRQueryBlockEntry {
        ProjectIRReusedEffectiveOutput, ProjectIRReboundExistingOutput,
        ProjectIRCompletedQueryBlockOutput, ProjectIRCompletedSetOperationOutput,
        ProjectIRCompletedValuesOutput, ProjectIRQueryBlockTerminal,
    })
}

/// The DISTINCT, ORDER BY and LIMIT clauses of a TableDef or QueryDef.
fn result_clauses(ast: &Ast, definition: &OccDef) -> (bool, bool, bool) {
    use pietto_project_core::py::TableDefOrQueryDef as R;
    match crate::_project::project_sql_plan_windows::relation_definition(definition) {
        Some(R::TableDef(id)) => {
            let node = ast.get(id);
            (
                node.distinct_clause.is_some(),
                node.order_by_clause.is_some(),
                node.limit_clause.is_some(),
            )
        }
        Some(R::QueryDef(id)) => {
            let node = ast.get(id);
            (
                node.distinct_clause.is_some(),
                node.order_by_clause.is_some(),
                node.limit_clause.is_some(),
            )
        }
        None => (false, false, false),
    }
}

/// py: `_project/project_sql_plan_verification.py:820`
/// Operator kinds compare as their str values (both kind enums are StrEnums).
pub fn _projection_shape(
    ast: &Ast,
    entry: &ProjectIRConcreteQueryBlockEntry,
    aggregate: bool,
    window: Option<&crate::_project::project_sql_plan_windows::ProjectSQLWindowAuthority>,
) -> bool {
    use pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind as L;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorExtensionKind as X;
    let owner = entry.owner();
    let Some(definition) = select_def(ast, &owner.definition) else {
        return false;
    };
    let (distinct, order, limit) = result_clauses(ast, &owner.definition);
    let mut expected = Vec::new();
    if definition.join_clauses.is_empty() {
        expected.push(L::RelationInput.value());
    }
    if definition.where_clause.is_some() {
        expected.push(L::RowFilter.value());
    }
    if aggregate {
        expected.push(L::GroupAggregate.value());
        if definition.satisfying_clause.is_some() {
            expected.push(L::ResultFilter.value());
        }
    } else if definition.group_by_clause.is_some() || definition.satisfying_clause.is_some() {
        return false;
    }
    if let Some(window) = window {
        expected.push(L::WindowEvaluation.value());
        if window.qualify.is_some() {
            expected.push(X::Qualify.value());
        }
    }
    expected.push(L::FinalProjection.value());
    if distinct {
        expected.push(X::Distinct.value());
    }
    if order {
        expected.push(L::RelationOrdering.value());
    }
    if limit {
        expected.push(L::Limit.value());
    }
    _operators(&block_entry(entry))
        .iter()
        .map(operator_kind)
        .eq(expected)
}

/// `id()` of the field a JOIN port union holds.
fn port_field_id(
    field: &crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField,
) -> usize {
    union_id!(field; crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField {
        ProjectIROutputFieldOccurrence, ProjectIRJoinedRowField,
    })
}

/// `id()` of the key a JOIN port union holds.
fn port_key_id(
    key: &crate::py::ProjectJoinConditionFieldOrProjectIROutputFieldOccurrenceEtcaab6cf,
) -> usize {
    union_id!(key; crate::py::ProjectJoinConditionFieldOrProjectIROutputFieldOccurrenceEtcaab6cf {
        ProjectJoinConditionField, ProjectIROutputFieldOccurrence, ProjectIRJoinedRowField,
    })
}

/// `values[start:start + len]` (a slice past the end is short, as in Python).
fn window_of<T>(values: &[T], start: usize, len: usize) -> &[T] {
    let n = values.len();
    &values[start.min(n)..start.saturating_add(len).min(n)]
}

/// py: `_project/project_sql_plan_verification.py:852`
pub fn _join_structure(ast: &Ast, plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLExpressionRole;
    use crate::_project::project_sql_plan_joins::{
        self as joining, ProjectSQLJoinPortKind, ProjectSQLJoinRows,
    };
    use crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
    use ProjectSQLPlanRefKind as K;
    use pietto_ast::ast_nodes::AuthoredJoinKind as J;
    use pietto_project_core::_project::project_join_conditions::ProjectJoinConditionState;
    use pietto_project_core::_project::project_scalar_references::ProjectScalarSourceField as S;
    use pietto_qbir::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence as Read;
    let scope = &plan.scope;
    if !(_inventory(&plan.joins, |v| &v.r#ref, scope, K::Join)
        && _inventory(&plan.join_inputs, |v| &v.r#ref, scope, K::JoinInput)
        && _inventory(&plan.join_ports, |v| &v.r#ref, scope, K::JoinPort)
        && _inventory(
            &plan.relationship_matches,
            |v| &v.r#ref,
            scope,
            K::RelationshipMatch,
        )
        && _inventory(&plan.join_tails, |v| &v.r#ref, scope, K::JoinTail)
        && _inventory(&plan.single_matches, |v| &v.r#ref, scope, K::SingleMatch)
        && _inventory(
            &plan.single_match_proofs,
            |v| &v.r#ref,
            scope,
            K::SingleMatchProof,
        ))
    {
        return Ok(false);
    }
    let definitions: std::collections::HashMap<usize, _> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (id(&entry_owner(&d.entry)), d))
        .collect();
    let bindings: std::collections::HashMap<usize, _> = plan
        .bindings
        .input_uses
        .iter()
        .map(|u| (edge_id(&u.edge), u))
        .collect();
    let rows = |kind: J| match kind {
        J::Inner => ProjectSQLJoinRows::MatchedPairs,
        J::Left => ProjectSQLJoinRows::LeftPreserved,
        J::Cross => ProjectSQLJoinRows::CartesianPairs,
        J::Right => ProjectSQLJoinRows::RightPreserved,
        J::Full => ProjectSQLJoinRows::BothPreserved,
        J::Semi => ProjectSQLJoinRows::LeftExists,
        J::Anti => ProjectSQLJoinRows::LeftNotExists,
    };
    let mut by_image: std::collections::HashMap<usize, &Arc<joining::ProjectSQLJoin>> =
        std::collections::HashMap::new();
    let ports_by_ref: std::collections::HashMap<usize, &Arc<joining::ProjectSQLJoinPort>> =
        plan.join_ports.iter().map(|p| (id(&p.r#ref), p)).collect();
    let port_of = |r: &Arc<ProjectSQLPlanRef>| {
        ports_by_ref
            .get(&id(r))
            .copied()
            .ok_or_else(|| Raised::new("KeyError", ""))
    };
    let mut lateral: Vec<&Arc<ProjectSQLCapture>> = Vec::new();
    let (mut joins_position, mut input_position, mut port_position, mut tail_position) =
        (0, 0, 0, 0);
    for definition in &plan.bindings.definitions {
        let entry = block_entry(&definition.entry);
        let images = joining::join_images(&entry)?;
        if images.is_empty() {
            continue;
        }
        let owner = entry_owner(&definition.entry);
        for (position, image) in images.iter().enumerate() {
            let value = at(&plan.joins, joins_position)?;
            joins_position += 1;
            if !Arc::ptr_eq(&value.source, image)
                || !Arc::ptr_eq(&value.definition, &definition.r#ref)
                || value.position != position as i64
                || value.kind != image.source.r#use.kind(ast)
                || value.rows != rows(value.kind)
            {
                return Ok(false);
            }
            let local_inputs = window_of(&plan.join_inputs, input_position, 2);
            input_position += 2;
            if local_inputs.len() != 2
                || !Arc::ptr_eq(&value.inputs.0, &local_inputs[0].r#ref)
                || !Arc::ptr_eq(&value.inputs.1, &local_inputs[1].r#ref)
            {
                return Ok(false);
            }
            let mut match_ports: Vec<&Arc<joining::ProjectSQLJoinPort>> = Vec::new();
            let keys = joining::condition_field_keys(image)?;
            crate::_project::project_sql_plan::strict_zip(&[
                local_inputs.len(),
                image.inputs.len(),
            ])?;
            for (ordinal, (given, source)) in local_inputs.iter().zip(&image.inputs).enumerate() {
                let previous = joining::input_predecessor(source, &images[..position])?;
                // `upstream`: the producer's exports or the earlier JOIN's output ports, as (ref, field).
                let (upstream, producer_ref, previous_ref): (
                    Vec<(Arc<ProjectSQLPlanRef>, F)>,
                    _,
                    _,
                ) = if let Some(producer) = &source.producer {
                    let producer = definitions
                        .get(&id(producer))
                        .ok_or_else(|| Raised::new("KeyError", ""))?;
                    if !Arc::ptr_eq(
                        &source.r#use.output,
                        &producer.entry.active_output_occurrence(),
                    ) {
                        return Ok(false);
                    }
                    (
                        producer
                            .exports
                            .iter()
                            .map(|p| {
                                (
                                    p.r#ref.clone(),
                                    F::ProjectIROutputFieldOccurrence(p.field.clone()),
                                )
                            })
                            .collect(),
                        Some(&producer.r#ref),
                        None,
                    )
                } else {
                    let previous = previous.ok_or_else(|| Raised::new("KeyError", "None"))?;
                    let previous_plan = by_image
                        .get(&id(&previous))
                        .copied()
                        .ok_or_else(|| Raised::new("KeyError", ""))?;
                    let mut upstream = Vec::new();
                    for r in &previous_plan.outputs {
                        let port = port_of(r)?;
                        upstream.push((port.r#ref.clone(), port.field.clone()));
                    }
                    (upstream, None, Some(&previous_plan.r#ref))
                };
                let bound = bindings.get(&id(source)).map(|u| &u.r#ref);
                if !Arc::ptr_eq(&given.join, &value.r#ref)
                    || !Arc::ptr_eq(&given.source, source)
                    || given.ordinal != ordinal as i64
                    || !same_option(&given.producer, &producer_ref.cloned())
                    || !same_option(&given.predecessor, &previous_ref.cloned())
                    || !same_option(&given.binding_use, &bound.cloned())
                    || upstream.len() != source.source_properties.fields.len()
                {
                    return Ok(false);
                }
                let expected_ports = window_of(&plan.join_ports, port_position, upstream.len());
                port_position += upstream.len();
                if expected_ports.len() != upstream.len()
                    || given.ports.len() != expected_ports.len()
                    || given
                        .ports
                        .iter()
                        .zip(expected_ports)
                        .any(|(a, p)| !Arc::ptr_eq(a, &p.r#ref))
                {
                    return Ok(false);
                }
                let local_keys = at(&keys, ordinal)?;
                crate::_project::project_sql_plan::strict_zip(&[
                    expected_ports.len(),
                    upstream.len(),
                    source.source_properties.fields.len(),
                    local_keys.len(),
                ])?;
                for (i, (((port, (previous_port, field)), original), key)) in expected_ports
                    .iter()
                    .zip(&upstream)
                    .zip(&source.source_properties.fields)
                    .zip(local_keys)
                    .enumerate()
                {
                    let nulling: &[_] = match field {
                        F::ProjectIRJoinedRowField(f) => &f.nulling_joins,
                        F::ProjectIROutputFieldOccurrence(_) => &[],
                    };
                    if !Arc::ptr_eq(&port.block, &value.r#ref)
                        || port.kind != ProjectSQLJoinPortKind::Match
                        || port.position != i as i64
                        || !same_option(&port.input, &Some(given.r#ref.clone()))
                        || !Arc::ptr_eq(&port.source, previous_port)
                        || port_field_id(&port.original) != id(original)
                        || port_field_id(&port.field) != port_field_id(field)
                        || port_key_id(&port.key)
                            != key.as_ref().map_or_else(|| port_field_id(field), id)
                        || !_same(&port.nulling, nulling)
                    {
                        return Ok(false);
                    }
                }
                match_ports.extend(expected_ports);
            }
            // A right input executing a capturing let reads this JOIN's left
            // input ports (LATERAL); its records are completed here only.
            let right = at(&image.inputs, 1)?;
            for capture in &plan.captures {
                if !matches!(&capture.edge.checkpoint.read, Read::ProjectIRJoinInputCorrespondence(read) if Arc::ptr_eq(read, right))
                {
                    continue;
                }
                let mut left = Vec::new();
                for r in &local_inputs[0].ports {
                    left.push(port_of(r)?.clone());
                }
                if !Arc::ptr_eq(&capture.read, &local_inputs[1].r#ref)
                    || !Arc::ptr_eq(&capture.block, &value.r#ref)
                    || !Arc::ptr_eq(&capture.outer, &definition.r#ref)
                    || !_lateral_capture_ports(&capture.edge, &left)
                        .is_some_and(|p| _same(&capture.ports, &p))
                {
                    return Ok(false);
                }
                lateral.push(capture);
            }
            // No authored JOIN matches by relationship equalities.
            if !value.equalities.is_empty() {
                return Ok(false);
            }
            let condition = &image.condition;
            if !condition.ready
                || condition.state != ProjectJoinConditionState::Ready
                || condition
                    .environment
                    .fields
                    .iter()
                    .enumerate()
                    .any(|(i, f)| f.position != i as i64)
            {
                return Ok(false);
            }
            if condition.expression.is_none() {
                if value.on.is_some() || value.site.is_some() {
                    return Ok(false);
                }
            } else {
                let Some(site) = &value.site else {
                    return Ok(false);
                };
                if !Arc::ptr_eq(&site.owner, &owner)
                    || !Arc::ptr_eq(&site.block, &value.r#ref)
                    || site.role != ProjectSQLExpressionRole::Match
                    || site.ordinal != condition.r#use.identity.join_position
                    || ast.get(condition.r#use.clause).on_clause != Some(site.occurrence)
                    || !Arc::ptr_eq(&site.evidence, condition)
                    || !_same(&site.references, &condition.references)
                    || value.on.is_none()
                {
                    return Ok(false);
                }
            }
            let current_fields = &image.output.row_shape.fields;
            let outputs = window_of(&plan.join_ports, port_position, current_fields.len());
            port_position += outputs.len();
            if outputs.len() != current_fields.len()
                || value.outputs.len() != outputs.len()
                || value
                    .outputs
                    .iter()
                    .zip(outputs)
                    .any(|(a, p)| !Arc::ptr_eq(a, &p.r#ref))
            {
                return Ok(false);
            }
            let originals = &image.source.output.row_shape.fields;
            crate::_project::project_sql_plan::strict_zip(&[
                outputs.len(),
                originals.len(),
                current_fields.len(),
            ])?;
            for (i, ((port, original), current)) in outputs
                .iter()
                .zip(originals)
                .zip(current_fields)
                .enumerate()
            {
                if !Arc::ptr_eq(&port.block, &value.r#ref)
                    || port.kind != ProjectSQLJoinPortKind::Output
                    || port.position != i as i64
                    || port.input.is_some()
                    || !Arc::ptr_eq(&port.source, &at(&match_ports, i)?.r#ref)
                    || port_field_id(&port.original) != id(original)
                    || port_field_id(&port.field) != id(current)
                    || port_key_id(&port.key) != id(current)
                    || !_same(&port.nulling, &current.nulling_joins)
                {
                    return Ok(false);
                }
            }
            let properties = match &definition.entry {
                ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e)
                    if e.join_prefix.is_some() =>
                {
                    e.join_properties
                        .iter()
                        .find(|p| p.output().py_id() == id(&image.output))
                        .map(|p| p.relational.clone())
                }
                _ => Some(image.source_properties.clone()),
            };
            if !properties.is_some_and(|p| Arc::ptr_eq(&value.properties, &p)) {
                return Ok(false);
            }
            by_image.insert(id(image), value);
        }
        let tail = at(&plan.join_tails, tail_position)?;
        tail_position += 1;
        let Some(source) = joining::joined_tail(&entry) else {
            return Ok(false);
        };
        let final_output = source.joined_semantics.final_output();
        let finals: Vec<_> = images
            .iter()
            .filter(|image| Arc::ptr_eq(&image.source.output, &final_output))
            .collect();
        let [only] = finals[..] else {
            return Ok(false);
        };
        let last = by_image
            .get(&id(only))
            .copied()
            .ok_or_else(|| Raised::new("KeyError", ""))?;
        let fields = &source
            .joined_semantics
            .namespaces
            .binding_environment
            .visible_fields;
        let old_fields = &last.source.source.output.row_shape.fields;
        crate::_project::project_sql_plan::strict_zip(&[old_fields.len(), last.outputs.len()])?;
        let field_ports: std::collections::HashMap<usize, &Arc<ProjectSQLPlanRef>> =
            old_fields.iter().map(id).zip(&last.outputs).collect();
        let mut tail_ports = Vec::new();
        for field in fields {
            let key = union_id!(&field.source_field; S { ProjectIRRowField, ProjectIRStageRowField, ProjectIRJoinedRowField });
            tail_ports.push(
                field_ports
                    .get(&key)
                    .copied()
                    .ok_or_else(|| Raised::new("KeyError", ""))?
                    .clone(),
            );
        }
        if !Arc::ptr_eq(&tail.definition, &definition.r#ref)
            || !Arc::ptr_eq(&tail.source, &source)
            || !Arc::ptr_eq(&tail.join, &last.r#ref)
            || !_same(&tail.fields, fields)
            || !_same(&tail.ports, &tail_ports)
        {
            return Ok(false);
        }
    }
    if (
        joins_position,
        input_position,
        port_position,
        0,
        tail_position,
    ) != (
        plan.joins.len(),
        plan.join_inputs.len(),
        plan.join_ports.len(),
        plan.relationship_matches.len(),
        plan.join_tails.len(),
    ) {
        return Ok(false);
    }
    let seen: std::collections::HashSet<usize> = lateral.iter().map(|c| id(c)).collect();
    let expected: std::collections::HashSet<usize> = plan
        .captures
        .iter()
        .filter(|c| c.edge.checkpoint.stage == ProjectIRCaptureStage::Lateral)
        .map(id)
        .collect();
    if seen != expected || lateral.len() != seen.len() {
        return Ok(false);
    }
    _single_matches(plan)
}

/// py: `_project/project_sql_plan_verification.py:1123`
/// A LATERAL JOIN's own image of one capture's left input MATCH ports.
pub fn _lateral_capture_ports(
    edge: &ProjectIRCaptureUse,
    left: &[Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoinPort>],
) -> Option<Vec<Arc<ProjectSQLPlanRef>>> {
    use crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
    if edge.checkpoint.stage != ProjectIRCaptureStage::Lateral {
        return None;
    }
    let fields = edge.checkpoint.output.field_evidence();
    edge.fields
        .iter()
        .map(|&position| {
            let i = usize::try_from(position).ok()?;
            let (port, field) = (left.get(i)?, fields.get(i)?);
            let evidence = match &port.field {
                F::ProjectIROutputFieldOccurrence(f) => &f.evidence,
                F::ProjectIRJoinedRowField(f) => &f.evidence,
            };
            (port.kind == crate::_project::project_sql_plan_joins::ProjectSQLJoinPortKind::Match
                && port.position == position
                && Arc::ptr_eq(evidence, field))
            .then(|| port.r#ref.clone())
        })
        .collect()
}

/// `values[i]` with Python's negative indexes; past either end is `IndexError`.
fn py_index<T>(values: &[T], i: i64) -> Result<&T, Raised> {
    let n = i64::try_from(values.len()).unwrap_or(i64::MAX);
    usize::try_from(if i < 0 { i + n } else { i })
        .ok()
        .and_then(|j| values.get(j))
        .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))
}

/// py: `_project/project_sql_plan_verification.py:1143`
pub fn _single_matches(plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_joins::ProjectSQLJoin;
    use pietto_qbir::_project::project_query_block_ir_algebra::ProjectIRComposedJoin;
    let root = plan.scope.analysis_bundle.root();
    let entries: std::collections::HashSet<usize> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| entry_id(&d.entry))
        .collect();
    let expected: Vec<_> = root
        .requirements
        .iter()
        .filter(|s| {
            s.owner_entry
                .as_ref()
                .is_some_and(|e| entries.contains(&block_entry_id(e)))
        })
        .collect();
    if expected.len() != plan.single_matches.len() {
        return Ok(false);
    }
    let definitions: std::collections::HashMap<usize, &Arc<ProjectSQLPlanRef>> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (entry_id(&d.entry), &d.r#ref))
        .collect();
    let proofs: std::collections::HashMap<usize, _> = plan
        .single_match_proofs
        .iter()
        .map(|p| (id(&p.r#ref), p))
        .collect();
    let mut visited = Vec::new();
    // `j.source.source is source` never holds: a boundary is a composed JOIN, not its semantic JOIN.
    let join_for = |source: &Arc<ProjectIRComposedJoin>| -> Result<&Arc<ProjectSQLJoin>, Raised> {
        let mut matches = plan.joins.iter().filter(|j| Arc::ptr_eq(&j.source, source));
        match (matches.next(), matches.next()) {
            (Some(join), None) => Ok(join),
            _ => Err(Raised::value_error(
                "Obligation requires one retained matching boundary.",
            )),
        }
    };
    for (value, retained) in plan.single_matches.iter().zip(expected) {
        let assessment = &retained.assessment;
        let joins = retained
            .boundaries
            .iter()
            .map(join_for)
            .collect::<Result<Vec<_>, _>>()?;
        if !Arc::ptr_eq(&value.source, retained)
            || !Arc::ptr_eq(&value.request, &assessment.request)
            || !Arc::ptr_eq(&value.assessment, assessment)
            || !same_option(&value.diagnostic, &assessment.diagnostic)
            || value.downstream_enforcement_required != assessment.downstream_enforcement_required
            || value.joins.len() != joins.len()
            || value
                .joins
                .iter()
                .zip(&joins)
                .any(|(a, j)| !Arc::ptr_eq(a, &j.r#ref))
            || value.input_pairs.len() != joins.len()
            || value.input_pairs.iter().zip(&joins).any(|(pair, join)| {
                !Arc::ptr_eq(&pair.0, &join.inputs.0) || !Arc::ptr_eq(&pair.1, &join.inputs.1)
            })
            || value.proofs.len() != retained.proofs.len()
        {
            return Ok(false);
        }
        let mut pending: Vec<_> = retained
            .proofs
            .iter()
            .zip(&value.proofs)
            .rev()
            .map(|(source, r)| (source.clone(), r.clone(), None))
            .collect();
        while let Some((source, r, parent)) = pending.pop() {
            let proof = *proofs
                .get(&id(&r))
                .ok_or_else(|| Raised::new("KeyError", ""))?;
            visited.push(proof.clone());
            let joins = source
                .boundaries
                .iter()
                .map(join_for)
                .collect::<Result<Vec<_>, _>>()?;
            let mut producers = Vec::new();
            for entry in &source.producers {
                producers.push(
                    (*definitions
                        .get(&block_entry_id(entry))
                        .ok_or_else(|| Raised::new("KeyError", ""))?)
                    .clone(),
                );
            }
            if !Arc::ptr_eq(&proof.source, &source)
                || !Arc::ptr_eq(&proof.obligation, &value.r#ref)
                || !same_option(&proof.parent, &parent)
                || proof.joins.len() != joins.len()
                || proof
                    .joins
                    .iter()
                    .zip(&joins)
                    .any(|(a, j)| !Arc::ptr_eq(a, &j.r#ref))
                || !_same(&proof.producers, &producers)
                || proof.children.len() != source.children.len()
            {
                return Ok(false);
            }
            pending.extend(
                source
                    .children
                    .iter()
                    .zip(&proof.children)
                    .rev()
                    .map(|(child, r)| (child.clone(), r.clone(), Some(proof.r#ref.clone()))),
            );
        }
    }
    Ok(_same(&visited, &plan.single_match_proofs))
}

/// py: `_project/project_sql_plan_verification.py:1220`
/// The expected site `_whole_plan` hands to `_row_site`: `(role, ordinal, occurrence,
/// evidence, references)`, the occurrence as its node (`None`: an absent clause) and the
/// references as their identities.
pub struct _RowSiteSpec {
    pub role: crate::_project::project_sql_plan_expressions::ProjectSQLExpressionRole,
    pub ordinal: i64,
    pub occurrence: Option<NodeId>,
    pub evidence: Option<crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence>,
    pub references: Vec<Ident>,
}

/// `id(evidence)` of a site's scalar evidence.
fn scalar_evidence_id(
    evidence: &crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence,
) -> usize {
    evidence_id(&ProjectSQLOriginEvidence::ProjectSQLScalarEvidence(
        evidence.clone(),
    ))
}

/// `id()` of each of a site's references, in order.
fn site_reference_idents(
    site: &crate::_project::project_sql_plan_expressions::ProjectSQLSite,
) -> Vec<Ident> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLSite as S;
    use crate::_project::project_sql_plan_windows::Reference as W;
    use crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29 as JR;
    match site {
        S::ProjectSQLExpressionSite(s) => {
            s.references.iter().map(|r| Ident::Shared(id(r))).collect()
        }
        S::ProjectSQLJoinedSite(s) => s
            .references
            .iter()
            .map(|r| match r {
                JR::ProjectJoinedNamespaceReferenceResolution(j) => joined_resolution_ident(j),
                JR::ProjectScalarReferenceResolution(x) => Ident::Shared(id(x)),
            })
            .collect(),
        S::ProjectSQLMatchSite(s) => s.references.iter().map(|r| Ident::Shared(id(r))).collect(),
        S::ProjectSQLAggregateSite(s) => s.references.iter().map(reference_ident).collect(),
        S::ProjectSQLQualifySite(s) => s
            .references
            .iter()
            .map(|r| {
                Ident::Shared(union_id!(r; W {
                    ProjectNoJoinQualifyReferenceResolution, ProjectQualifyReferenceResolution,
                    ProjectNoJoinHiddenWindowComputation, ProjectConcreteWindowComputation,
                }))
            })
            .collect(),
    }
}

/// `id()` of a joined namespace reference resolution.
fn joined_resolution_ident(
    resolution: &pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution,
) -> Ident {
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as J;
    match resolution {
        J::ProjectJoinedLetReferenceResolution(x) => Ident::Shared(id(x)),
        J::ProjectScalarReferenceResolution(x) => Ident::Shared(id(x)),
    }
}

/// `site.occurrence` of any site, as its node.
fn site_occurrence(site: &crate::_project::project_sql_plan_expressions::ProjectSQLSite) -> NodeId {
    use crate::_project::project_sql_plan_expressions::ProjectSQLSite as S;
    use crate::py::{
        LetBindingOrWhereClauseOrSelectItemOrOrderItem as R, SelectItemOrSatisfyingClause as A,
    };
    match site {
        S::ProjectSQLExpressionSite(s) => {
            union_raw!(&s.occurrence; R { LetBinding, WhereClause, SelectItem, OrderItem })
        }
        S::ProjectSQLJoinedSite(s) => {
            union_raw!(&s.occurrence; R { LetBinding, WhereClause, SelectItem, OrderItem })
        }
        S::ProjectSQLMatchSite(s) => s.occurrence.raw(),
        S::ProjectSQLAggregateSite(s) => {
            union_raw!(&s.occurrence; A { SelectItem, SatisfyingClause })
        }
        S::ProjectSQLQualifySite(s) => s.occurrence.raw(),
    }
}

/// The AGGREGATE_ARGUMENT evidence `aggregation.argument_evidence` reads, as site evidence.
fn argument_scalar_evidence(
    source: &crate::_project::project_sql_plan_aggregation::Aggregate,
) -> Option<crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence> {
    use crate::_project::project_sql_plan_aggregation::Evidence as A;
    use crate::_project::project_sql_plan_expressions::ProjectSQLScalarEvidence as S;
    use crate::py::ProjectAggregateExpressionAnalysisOrProjectConcreteJoinedNamespaceExpressionEtc1cda53 as E;
    crate::_project::project_sql_plan_aggregation::argument_evidence(source).map(|e| match e {
        E::ProjectAggregateExpressionAnalysis(x) => {
            S::Evidence(A::ProjectAggregateExpressionAnalysis(x))
        }
        E::ProjectConcreteJoinedNamespaceExpression(x) => {
            S::Evidence(A::ProjectConcreteJoinedNamespaceExpression(x))
        }
    })
}

/// py: `_project/project_sql_plan_verification.py:1220`
pub fn _row_site(
    ast: &Ast,
    site: &crate::_project::project_sql_plan_expressions::ProjectSQLSite,
    entry: &ProjectIRConcreteQueryBlockEntry,
    authority: &crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority,
    block: &crate::_project::project_sql_plan::ProjectSQLSelectBlock,
    spec: &_RowSiteSpec,
    bindings: &[Id<pietto_ast::ast_nodes::LetBinding>],
) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_aggregation::{self as aggregation, Evidence as A};
    use crate::_project::project_sql_plan_expressions::{
        ProjectSQLExpressionRole as Role, ProjectSQLOrdinaryEvidence as O,
        ProjectSQLScalarEvidence as Ev, ProjectSQLSite as S,
    };
    use crate::_project::project_sql_plan_windows::{self as windows, Qualify};
    use crate::py::ProjectModuleRelationSemanticFactsOrProjectConcreteNoJoinReplayEtc8c0b18 as Root;
    use crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority as Rows;
    use pietto_project_core::_project::project_scalar_namespaces::ProjectScalarNamespaceStage;
    let owner = entry.owner();
    let (role, ordinal) = (spec.role, spec.ordinal);
    let occurrence_node = spec.occurrence;
    let (site_owner, site_block, site_role, site_ordinal, site_occurrence) = match site {
        S::ProjectSQLExpressionSite(s) => (
            &s.owner,
            &s.block,
            s.role,
            s.ordinal,
            union_raw!(&s.occurrence; crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem { LetBinding, WhereClause, SelectItem, OrderItem }),
        ),
        S::ProjectSQLJoinedSite(s) => (
            &s.owner,
            &s.block,
            s.role,
            s.ordinal,
            union_raw!(&s.occurrence; crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem { LetBinding, WhereClause, SelectItem, OrderItem }),
        ),
        S::ProjectSQLMatchSite(s) => (&s.owner, &s.block, s.role, s.ordinal, s.occurrence.raw()),
        S::ProjectSQLAggregateSite(s) => (
            &s.owner,
            &s.block,
            s.role,
            s.ordinal,
            union_raw!(&s.occurrence; crate::py::SelectItemOrSatisfyingClause { SelectItem, SatisfyingClause }),
        ),
        S::ProjectSQLQualifySite(s) => (&s.owner, &s.block, s.role, s.ordinal, s.occurrence.raw()),
    };
    let Some(evidence) = &spec.evidence else {
        return Ok(false);
    };
    if !Arc::ptr_eq(site_owner, &owner)
        || !Arc::ptr_eq(site_block, &block.r#ref)
        || site_role != role
        || site_ordinal != ordinal
        || Some(site_occurrence) != occurrence_node
        || scalar_evidence_id(&site.evidence()) != scalar_evidence_id(evidence)
        || site_reference_idents(site) != spec.references
    {
        return Ok(false);
    }
    // From here `occurrence` is the site's own (equal) node.
    let occurrence = site_occurrence;
    let expression_of = |node: NodeId| child_node(ast, node, "expression");
    match site {
        S::ProjectSQLQualifySite(site) => {
            let view = windows::authority(entry)?;
            if let Ev::Qualify(Qualify::ProjectNoJoinQualify(evidence)) = evidence {
                let valid = match (&view, &evidence.input_context) {
                    (Some(view), Some(context)) => match &view.root {
                        Root::ProjectConcreteNoJoinReplay(root) => {
                            Arc::ptr_eq(&context.owner, &owner)
                                && Arc::ptr_eq(&context.scope, &root.window_scope)
                                && Arc::ptr_eq(&context.input_schema, &root.input_schema)
                                && Arc::ptr_eq(&context.let_scope, &root.let_scope)
                                && root
                                    .base_state
                                    .schema
                                    .as_ref()
                                    .is_some_and(|s| Arc::ptr_eq(s, &context.base_schema))
                                && windows::project_targets_valid(
                                    ast,
                                    &crate::py::WindowComputationInputOrProjectNoJoinWindowInput::ProjectNoJoinWindowInput(context.clone()),
                                )
                        }
                        _ => false,
                    },
                    _ => false,
                };
                if !valid {
                    return Ok(false);
                }
            }
            if role != Role::Qualify {
                return Ok(false);
            }
            let Some(view) = view else {
                return Ok(false);
            };
            let qualify_id = view.qualify.as_ref().map(
                |q| union_id!(q; Qualify { ProjectNoJoinQualify, ProjectConcreteJoinedQualify }),
            );
            if qualify_id != Some(scalar_evidence_id(evidence))
                || optional_child(ast, occ_def_raw(&owner.definition), "qualify_clause")?
                    != Some(occurrence)
            {
                return Ok(false);
            }
            let original = aggregation::authority(ast, &block.r#ref.scope.completed, entry)?;
            Ok(site.aggregate.is_none() == original.is_none())
        }
        S::ProjectSQLAggregateSite(site) => match role {
            Role::Select => {
                let Ev::Evidence(A::ProjectAggregateCompositionResultFact(evidence)) = evidence
                else {
                    return Ok(false);
                };
                let crate::py::SelectItemOrSatisfyingClause::SelectItem(item) = site.occurrence
                else {
                    return Ok(false);
                };
                if site.expression.raw() != evidence.expression.raw()
                    || ast.get(item).expression.raw() != evidence.expression.raw()
                {
                    return Ok(false);
                }
                let items = select_items_of(ast, occ_def_raw(&owner.definition))?;
                if *py_index(&items, ordinal)? != item {
                    return Ok(false);
                }
                let leaves: Vec<Ident> = aggregation::composition_references(ast, evidence)
                    .iter()
                    .map(|e| Ident::Node(e.raw()))
                    .collect();
                Ok(site.authority.outputs.iter().any(|output| {
                    aggregation::composition_fact(output).is_some_and(|f| Arc::ptr_eq(&f, evidence))
                }) && site_reference_idents(&S::ProjectSQLAggregateSite(site.clone())) == leaves)
            }
            Role::AggregateArgument => {
                let evidence_id = scalar_evidence_id(evidence);
                let sources: Vec<_> = site
                    .authority
                    .aggregates
                    .iter()
                    .filter(|source| {
                        let item = match source {
                            aggregation::Aggregate::ProjectAggregateExpressionAnalysis(x) => x.item,
                            aggregation::Aggregate::ProjectJoinedAggregateOccurrence(x) => x.item,
                        };
                        item.raw() == occurrence
                            && argument_scalar_evidence(source)
                                .is_some_and(|e| scalar_evidence_id(&e) == evidence_id)
                    })
                    .collect();
                let [source] = sources.as_slice() else {
                    return Ok(false);
                };
                let call = aggregation::aggregate_call(ast, source);
                if ast.kind(occurrence) != NodeKind::SelectItem
                    || ast.get(call).arguments.is_empty()
                {
                    return Ok(false);
                }
                let authored: Vec<Expr> = aggregation::call_arguments(ast, call)
                    .into_iter()
                    .chain(
                        ast.get(call)
                            .aggregate_order_by
                            .iter()
                            .map(|item| ast.get(*item).expression),
                    )
                    .collect();
                let analysis = match evidence {
                    Ev::Evidence(A::ProjectAggregateExpressionAnalysis(x)) => Some(x),
                    _ => None,
                };
                let joined = match evidence {
                    Ev::Evidence(A::ProjectConcreteJoinedNamespaceExpression(x))
                    | Ev::ProjectConcreteJoinedNamespaceExpression(x) => Some(x),
                    _ => None,
                };
                // Python builds the whole normalized tuple before comparing.
                let mut normalized = Vec::new();
                for (index, expression) in authored.iter().enumerate() {
                    normalized.push(match analysis {
                        Some(a) if index == 0 && a.predicate_expression.is_some() => {
                            a.effective_argument.map(|e| e.raw())
                        }
                        _ if joined.is_some() => Some(
                            crate::_project::project_sql_plan::_aggregate_child(
                                ast,
                                call,
                                *expression,
                                evidence,
                            )?
                            .raw(),
                        ),
                        _ => Some(expression.raw()),
                    });
                }
                if !normalized.contains(&Some(site.expression.raw())) {
                    return Ok(false);
                }
                if let Some(analysis) = analysis {
                    let Rows::ProjectSQLRowAuthority(rows) = authority else {
                        return Ok(false);
                    };
                    let definition = union_raw!(&analysis.definition; pietto_project_core::py::TableDefOrQueryDef { TableDef, QueryDef });
                    return Ok(definition == occ_def_raw(&owner.definition)
                        && analysis.item.raw() == occurrence
                        && Arc::ptr_eq(&analysis.input_schema, &rows.input_schema)
                        && Arc::ptr_eq(&analysis.let_scope, &rows.let_scope));
                }
                Ok(match (authority, joined) {
                    (Rows::ProjectSQLJoinedRowAuthority(rows), Some(joined)) => {
                        Arc::ptr_eq(&joined.namespace, &rows.namespaces.post_let)
                    }
                    _ => false,
                })
            }
            _ => {
                let satisfying = site.authority.satisfying.as_ref().map(|s| {
                    union_id!(s; crate::py::ProjectJoinedSatisfyingAnalysisOrSatisfyingResultPredicateInfo {
                        ProjectJoinedSatisfyingAnalysis, SatisfyingResultPredicateInfo,
                    })
                });
                Ok(role == Role::Satisfying
                    && site.expression.raw() == expression_of(occurrence)?
                    && satisfying == Some(scalar_evidence_id(evidence)))
            }
        },
        _ => match authority {
            Rows::ProjectSQLJoinedRowAuthority(rows) => {
                let S::ProjectSQLJoinedSite(site) = site else {
                    return Ok(false);
                };
                let namespace = match evidence {
                    Ev::ProjectJoinedLetValue(x) => Some(&x.namespace),
                    Ev::ProjectConcreteJoinedNamespaceExpression(x)
                    | Ev::Evidence(A::ProjectConcreteJoinedNamespaceExpression(x)) => {
                        Some(&x.namespace)
                    }
                    Ev::ProjectModuleNestedCarryFact(x) => x.namespace.as_ref(),
                    _ => return Err(Raised::new("AttributeError", "namespace")),
                };
                if !namespace.is_some_and(|n| Arc::ptr_eq(&site.namespace, n))
                    || !Arc::ptr_eq(
                        &site.namespace.binding_environment,
                        &rows.binding_environment,
                    )
                {
                    return Ok(false);
                }
                if let Ev::ProjectJoinedLetValue(evidence) = evidence {
                    let namespaces = &rows.namespaces;
                    return Ok(Arc::ptr_eq(
                        &evidence.occurrence,
                        py_index(&namespaces.occurrences, ordinal)?,
                    ) && Arc::ptr_eq(
                        &evidence.namespace,
                        py_index(&namespaces.binding_namespaces, ordinal)?,
                    ) && evidence.occurrence.binding.raw() == occurrence
                        && site.namespace.binding_ordinal == Some(ordinal)
                        && site.namespace.stage == ProjectScalarNamespaceStage::LetBinding
                        && _same(
                            &site.namespace.let_values,
                            window_of(&rows.lets, 0, usize::try_from(ordinal).unwrap_or(0)),
                        ));
                }
                if !(namespace.is_some_and(|n| Arc::ptr_eq(n, &rows.namespaces.post_let))
                    && site.namespace.stage == ProjectScalarNamespaceStage::PostLet
                    && site.namespace.binding_ordinal.is_none()
                    && _same(&site.namespace.let_values, &rows.lets))
                {
                    return Ok(false);
                }
                let expression = match evidence {
                    Ev::ProjectConcreteJoinedNamespaceExpression(x)
                    | Ev::Evidence(A::ProjectConcreteJoinedNamespaceExpression(x)) => {
                        x.expression.raw()
                    }
                    // Python's `expression` property: the carried SELECT item's expression.
                    Ev::ProjectModuleNestedCarryFact(x) => expression_of(x.select_fact.item.raw())?,
                    _ => return Err(Raised::new("AttributeError", "expression")),
                };
                Ok(expression == expression_of(occurrence)?)
            }
            Rows::ProjectSQLRowAuthority(rows) => {
                let S::ProjectSQLExpressionSite(site) = site else {
                    return Ok(false);
                };
                let prefix = if role == Role::Let {
                    window_of(bindings, 0, usize::try_from(ordinal).unwrap_or(0))
                } else {
                    bindings
                };
                if !Arc::ptr_eq(&site.input_schema, &rows.input_schema)
                    || !Arc::ptr_eq(&site.let_scope, &rows.let_scope)
                    || site.let_prefix != prefix
                {
                    return Ok(false);
                }
                Ok(match evidence {
                    Ev::ProjectSQLOrdinaryEvidence(O::ProjectNoJoinScalarExpression(e)) => {
                        Arc::ptr_eq(&e.owner, &owner)
                            && Arc::ptr_eq(&e.input_schema, &rows.input_schema)
                            && Arc::ptr_eq(&e.let_scope, &rows.let_scope)
                            && e.expression.raw() == expression_of(occurrence)?
                    }
                    Ev::ProjectSQLOrdinaryEvidence(O::ProjectModuleLetBindingFact(e)) => {
                        let name = &ast
                            .get(
                                ast.cast::<pietto_ast::ast_nodes::LetBinding>(occurrence)
                                    .ok_or_else(|| Raised::new("AttributeError", "name"))?,
                            )
                            .name;
                        Arc::ptr_eq(&e.scope_facts, &rows.let_scope)
                            && match (&e.value_type, rows.let_scope.value_types.get(name)) {
                                (None, None) => true,
                                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                                _ => false,
                            }
                    }
                    Ev::ProjectModuleNestedCarryFact(e) => {
                        use pietto_project_core::_project::module_semantic_fact_preservation::ProjectNestedCarryReference as N;
                        let reference = match &e.reference {
                            N::ProjectModuleExpressionReferenceFact(x) => id(x),
                            N::ProjectScalarReferenceResolution(x) => id(x),
                        };
                        Arc::ptr_eq(&e.owner, &owner)
                            && e.namespace.is_none()
                            && e.select_fact.item.raw() == occurrence
                            && spec.references == [Ident::Shared(reference)]
                    }
                    Ev::ProjectSQLOrdinaryEvidence(O::ProjectModuleSelectExpressionFact(e)) => {
                        Arc::ptr_eq(&e.owner(), &owner)
                            && e.input_schema
                                .as_ref()
                                .is_some_and(|s| Arc::ptr_eq(s, &rows.input_schema))
                            && Arc::ptr_eq(&e.let_scope, &rows.let_scope)
                    }
                    Ev::ProjectSQLOrdinaryEvidence(O::ProjectModuleWhereFact(e)) => {
                        Arc::ptr_eq(&e.owner, &owner)
                            && Arc::ptr_eq(&e.input_schema, &rows.input_schema)
                            && Arc::ptr_eq(&e.let_scope, &rows.let_scope)
                    }
                    _ => return Err(Raised::new("AttributeError", "owner")),
                })
            }
        },
    }
}

/// py: `_project/project_sql_plan_verification.py:1395`
/// shortcut: union members compare with their derived `==` (variant, then the inner `==`:
/// identity for `eq=False` classes, the node for AST ids); both sides are read from one
/// retained authority, so this is Python's `is` verdict. Upgrade to per-union ids if a
/// member class ever gets value equality and two equal copies can meet here.
pub fn _aggregate_authority_matches(
    actual: &crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
    expected: &crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
) -> bool {
    actual.source == expected.source
        && actual.mode == expected.mode
        && actual.context == expected.context
        && Arc::ptr_eq(&actual.properties, &expected.properties)
        && actual.satisfying == expected.satisfying
        && actual.keys == expected.keys
        && actual.aggregates == expected.aggregates
        && actual.output_keys == expected.output_keys
        && actual.outputs == expected.outputs
        && actual.risks == expected.risks
        && actual.satisfying_references == expected.satisfying_references
        && actual.key_references == expected.key_references
        && actual.argument_references == expected.argument_references
}

/// `id()` of a value that is either an AST node or a shared record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ident {
    Node(NodeId),
    Shared(usize),
}

/// `id()` of a group-key source.
fn group_key_ident(key: &crate::_project::project_sql_plan_aggregation::GroupKey) -> Ident {
    Ident::Shared(
        union_id!(key; crate::_project::project_sql_plan_aggregation::GroupKey {
            ProjectGroupKeyFact, ProjectComputedGroupKeyFact, ProjectJoinedGroupKeyOccurrence,
            ProjectJoinedComputedGroupKeyOccurrence,
        }),
    )
}

/// `id()` of a stage-port key.
fn stage_key_ident(key: &crate::py::ProjectRowFieldOrLetBindingEtc4210bf) -> Ident {
    use crate::_project::project_sql_plan_aggregation::ResultKey;
    use crate::_project::project_sql_plan_windows::Source;
    use crate::py::ProjectRowFieldOrLetBindingEtc4210bf as Key;
    match key {
        Key::ProjectRowField(x) => Ident::Shared(id(x)),
        Key::LetBinding(x) => Ident::Node(x.raw()),
        Key::ProjectScalarEnvironmentField(x) => Ident::Shared(id(x)),
        Key::ProjectJoinedLetOccurrence(x) => Ident::Shared(id(x)),
        Key::ResultKey(ResultKey::GroupKey(k)) => group_key_ident(k),
        Key::ResultKey(ResultKey::SelectItem(x)) => Ident::Node(x.raw()),
        Key::ResultKey(ResultKey::CallExpr(x)) => Ident::Node(x.raw()),
        Key::Source(s) => Ident::Shared(union_id!(s; Source {
            ProjectModuleWindowOutputFact, ProjectConcreteWindowComputation,
            ProjectNoJoinHiddenWindowComputation,
        })),
    }
}

/// `id()` of an aggregate result key.
fn result_key_ident(key: &crate::_project::project_sql_plan_aggregation::ResultKey) -> Ident {
    use crate::_project::project_sql_plan_aggregation::ResultKey;
    match key {
        ResultKey::GroupKey(k) => group_key_ident(k),
        ResultKey::SelectItem(x) => Ident::Node(x.raw()),
        ResultKey::CallExpr(x) => Ident::Node(x.raw()),
    }
}

/// `id()` of an aggregate reference.
fn reference_ident(reference: &crate::_project::project_sql_plan_aggregation::Reference) -> Ident {
    use crate::_project::project_sql_plan_aggregation::Reference as F;
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as J;
    match reference {
        F::Expression(e) => Ident::Node(e.raw()),
        F::ProjectModuleExpressionReferenceFact(x) => Ident::Shared(id(x)),
        F::ProjectJoinedNamespaceReferenceResolution(J::ProjectJoinedLetReferenceResolution(x)) => {
            Ident::Shared(id(x))
        }
        F::ProjectJoinedNamespaceReferenceResolution(J::ProjectScalarReferenceResolution(x)) => {
            Ident::Shared(id(x))
        }
        F::ProjectRelationClauseDependencyFact(x) => Ident::Shared(id(x)),
        F::ProjectJoinedSatisfyingOutputReference(x) => Ident::Shared(id(x)),
        F::ProjectJoinedSatisfyingAggregateReference(x) => Ident::Shared(id(x)),
    }
}

/// `id()` of a stage port's type evidence.
fn type_evidence_id(evidence: &crate::py::ProjectRowFieldOrValueType) -> usize {
    union_id!(evidence; crate::py::ProjectRowFieldOrValueType { ProjectRowField, ValueType })
}

/// The node a child-node field of `raw` holds (`getattr(node, name)`).
fn child_node(ast: &Ast, raw: NodeId, name: &str) -> Result<NodeId, Raised> {
    ast.fields(raw)
        .into_iter()
        .find_map(|(field, value)| match value {
            pietto_ast::ast_nodes::FieldValue::Node(id) if field == name => Some(id),
            _ => None,
        })
        .ok_or_else(|| Raised::new("AttributeError", name))
}

/// `getattr(node, name)` for an optional child-node field: `None` when it holds no node.
fn optional_child(ast: &Ast, raw: NodeId, name: &str) -> Result<Option<NodeId>, Raised> {
    ast.fields(raw)
        .into_iter()
        .find(|(field, _)| *field == name)
        .map(|(_, value)| match value {
            pietto_ast::ast_nodes::FieldValue::Node(id) => Some(id),
            _ => None,
        })
        .ok_or_else(|| Raised::new("AttributeError", name))
}

/// py: `_project/project_sql_plan_verification.py:1424`
pub fn _aggregate_structure(ast: &Ast, plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_aggregation::{
        self as aggregation, Aggregate, GroupKey, ProjectSQLAggregateEmptyInput, Reference,
    };
    use crate::_project::project_sql_plan_expressions::{
        self as row, ProjectSQLExpressionRole as Role, ProjectSQLSite, ProjectSQLStageKind,
        ProjectSQLStagePortKind,
    };
    use ProjectSQLPlanRefKind as K;
    use pietto_project_core::_project::module_semantic_fact_preservation::{
        ProjectModuleCandidateBucketStatus, ProjectModuleFactOccurrenceRole,
    };
    use pietto_project_core::_project::project_joined_aggregation::ProjectJoinedAggregationMode;
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as J;
    let scope = &plan.scope;
    if !(_inventory(&plan.aggregations, |v| &v.r#ref, scope, K::Aggregation)
        && _inventory(&plan.group_keys, |v| &v.r#ref, scope, K::GroupKey)
        && _inventory(&plan.aggregates, |v| &v.r#ref, scope, K::Aggregate)
        && _inventory(
            &plan.aggregate_projections,
            |v| &v.r#ref,
            scope,
            K::AggregateProjection,
        )
        && _inventory(&plan.aggregate_risks, |v| &v.r#ref, scope, K::AggregateRisk))
    {
        return Ok(false);
    }
    let ports: std::collections::HashMap<_, _> = plan
        .stage_ports
        .iter()
        .map(|p| (p.r#ref.clone(), p))
        .collect();
    let blocks: std::collections::HashMap<_, _> =
        plan.blocks.iter().map(|b| (b.r#ref.clone(), b)).collect();
    let stages: std::collections::HashMap<_, _> = plan
        .aggregations
        .iter()
        .map(|a| (a.definition.clone(), a))
        .collect();
    if stages.len() != plan.aggregations.len() {
        return Ok(false);
    }
    let aggregate_item = |source: &Aggregate| match source {
        Aggregate::ProjectAggregateExpressionAnalysis(x) => x.item,
        Aggregate::ProjectJoinedAggregateOccurrence(x) => x.item,
    };
    let aggregate_type = |source: &Aggregate| match source {
        Aggregate::ProjectAggregateExpressionAnalysis(x) => x.result_value_type.clone(),
        Aggregate::ProjectJoinedAggregateOccurrence(x) => x.result_value_type.clone(),
    };
    let aggregate_id = |source: &Aggregate| union_id!(source; Aggregate { ProjectAggregateExpressionAnalysis, ProjectJoinedAggregateOccurrence });
    let (mut key_count, mut value_count, mut projection_count, mut risk_count, mut stage_count) =
        (0_usize, 0_usize, 0_usize, 0_usize, 0_usize);
    for definition in &plan.bindings.definitions {
        let entry = &definition.entry;
        let owner = entry.owner();
        let authored = occ_def_raw(&owner.definition);
        let original = aggregation::authority(ast, &scope.completed, entry)?;
        if let Some(original) = &original {
            let key_node = |key: &GroupKey| {
                let item = match key {
                    GroupKey::ProjectGroupKeyFact(x) => x.item,
                    GroupKey::ProjectComputedGroupKeyFact(x) => x.item,
                    GroupKey::ProjectJoinedGroupKeyOccurrence(x) => x.item,
                    GroupKey::ProjectJoinedComputedGroupKeyOccurrence(x) => x.item,
                };
                ast.get(item).key.raw()
            };
            if original
                .keys
                .iter()
                .any(|k| !_KNOWN_EXPRESSIONS.contains(&ast.kind(key_node(k))))
                || original.aggregates.iter().any(|v| {
                    !_KNOWN_EXPRESSIONS
                        .contains(&ast.kind(ast.get(aggregate_item(v)).expression.raw()))
                })
            {
                return Ok(false);
            }
        }
        let stage = stages.get(&definition.r#ref);
        let Some(original) = original else {
            if stage.is_some() {
                return Ok(false);
            }
            continue;
        };
        let Some(stage) = stage else {
            return Ok(false);
        };
        if !_aggregate_authority_matches(&stage.authority, &original) {
            return Ok(false);
        }
        if !plan
            .aggregations
            .get(stage_count)
            .is_some_and(|s| Arc::ptr_eq(s, stage))
        {
            return Ok(false);
        }
        stage_count += 1;
        let Some(block) = blocks.get(&stage.block) else {
            return Ok(false);
        };
        if !Arc::ptr_eq(&block.definition, &definition.r#ref)
            || block.kind != ProjectSQLStageKind::Aggregate
            || stage.mode != original.mode
            || !_same(&stage.inputs, &block.inputs)
        {
            return Ok(false);
        }
        let clause = crate::_project::project_sql_plan::select_def(ast, &owner.definition)
            .and_then(|definition| definition.group_by_clause);
        let sets = pietto_semantic::semantic::grouping_sets::sets_of(ast, clause);
        let empty = if original.mode == ProjectJoinedAggregationMode::Global
            || sets.iter().any(Vec::is_empty)
        {
            ProjectSQLAggregateEmptyInput::OneGlobalRow
        } else {
            ProjectSQLAggregateEmptyInput::NoGroups
        };
        if stage.empty_input != empty || stage.sets != sets {
            return Ok(false);
        }
        let keys = window_of(&plan.group_keys, key_count, original.keys.len());
        key_count += original.keys.len();
        let values = window_of(&plan.aggregates, value_count, original.aggregates.len());
        value_count += original.aggregates.len();
        if keys.len() != original.keys.len()
            || values.len() != original.aggregates.len()
            || values.is_empty()
        {
            return Ok(false);
        }
        let results: Vec<_> = keys
            .iter()
            .map(|k| k.result.clone())
            .chain(values.iter().map(|v| v.result.clone()))
            .collect();
        if !_same(
            &stage.keys,
            &keys.iter().map(|k| k.r#ref.clone()).collect::<Vec<_>>(),
        ) || !_same(
            &stage.aggregates,
            &values.iter().map(|v| v.r#ref.clone()).collect::<Vec<_>>(),
        ) || !_same(&stage.results, &results)
        {
            return Ok(false);
        }
        // `definition.group_by_clause.items`, read only when a key is checked (as Python does).
        let group_items = || -> Result<Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::GroupByItem>>, Raised> {
            let clause = child_node(ast, authored, "group_by_clause")?;
            let clause = ast
                .cast::<pietto_ast::ast_nodes::GroupByClause>(clause)
                .ok_or_else(|| Raised::new("AttributeError", "items"))?;
            Ok(ast.get(clause).items.clone())
        };
        if original.keys.len() != original.key_references.len() {
            return Err(Raised::value_error(
                "zip() argument 3 is shorter than argument 2",
            ));
        }
        for (i, ((key, source), refs)) in keys
            .iter()
            .zip(&original.keys)
            .zip(&original.key_references)
            .enumerate()
        {
            let (incoming, result) = (ports.get(&key.input), ports.get(&key.result));
            let (Some(reference), Some(incoming), Some(result)) = (refs.first(), incoming, result)
            else {
                return Ok(false);
            };
            if !Arc::ptr_eq(&key.aggregation, &stage.r#ref)
                || key.position != i as i64
                || group_key_ident(&key.source) != group_key_ident(source)
                || reference_ident(&key.reference) != reference_ident(reference)
            {
                return Ok(false);
            }
            match source {
                GroupKey::ProjectGroupKeyFact(_) | GroupKey::ProjectComputedGroupKeyFact(_) => {
                    let Reference::ProjectModuleExpressionReferenceFact(fact) = reference else {
                        return Ok(false);
                    };
                    if !Arc::ptr_eq(&fact.owner, &owner)
                        || fact.role
                            != pietto_project_core::py::Role::ProjectModuleFactOccurrenceRole(
                                ProjectModuleFactOccurrenceRole::GroupKey,
                            )
                        || fact.container_ordinal != i as i64
                        || fact.dependency_ordinal != 0
                        || fact.status != ProjectModuleCandidateBucketStatus::Concrete
                    {
                        return Ok(false);
                    }
                    let refused = match source {
                        // The determinant reads exactly its own established LET port.
                        GroupKey::ProjectComputedGroupKeyFact(computed) => {
                            fact.input_field.is_some() || fact.let_candidates != [computed.binding]
                        }
                        GroupKey::ProjectGroupKeyFact(plain) => fact
                            .input_field
                            .as_ref()
                            .is_some_and(|f| !Arc::ptr_eq(f, &plain.input_field)),
                        _ => false,
                    };
                    if refused {
                        return Ok(false);
                    }
                }
                GroupKey::ProjectJoinedGroupKeyOccurrence(joined) => {
                    let crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4::ProjectConcreteJoinedAggregation(concrete) = &original.source else {
                        return Ok(false);
                    };
                    let resolved = matches!(
                        refs.last(),
                        Some(Reference::ProjectJoinedNamespaceReferenceResolution(J::ProjectScalarReferenceResolution(r)))
                            if r.target.as_ref().is_some_and(|t| Arc::ptr_eq(t, &joined.field_semantics.scalar_field))
                    );
                    if joined.source_ordinal != i as i64
                        || !Arc::ptr_eq(&joined.input_filter, &concrete.input_filter)
                        || !resolved
                    {
                        return Ok(false);
                    }
                }
                GroupKey::ProjectJoinedComputedGroupKeyOccurrence(joined) => {
                    let crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4::ProjectConcreteJoinedAggregation(concrete) = &original.source else {
                        return Ok(false);
                    };
                    // The determinant reads exactly its own established LET port.
                    let own = matches!(
                        refs.as_slice(),
                        [Reference::ProjectJoinedNamespaceReferenceResolution(J::ProjectJoinedLetReferenceResolution(r))]
                            if Arc::ptr_eq(r, &joined.resolutions.0)
                    );
                    if joined.source_ordinal != i as i64
                        || !Arc::ptr_eq(&joined.input_filter, &concrete.input_filter)
                        || !own
                    {
                        return Ok(false);
                    }
                }
            }
            let target = row::reference_key(reference)?;
            let evidence = match source {
                GroupKey::ProjectGroupKeyFact(x) => id(&x.input_field),
                GroupKey::ProjectComputedGroupKeyFact(x) => id(&x.value_type),
                GroupKey::ProjectJoinedGroupKeyOccurrence(x) => id(&x.value_type),
                GroupKey::ProjectJoinedComputedGroupKeyOccurrence(x) => id(&x.value_type),
            };
            if !Arc::ptr_eq(&incoming.block, &block.r#ref)
                || incoming.kind != ProjectSQLStagePortKind::Input
                || target.as_ref().map(stage_key_ident) != Some(stage_key_ident(&incoming.key))
                || !Arc::ptr_eq(&result.block, &block.r#ref)
                || result.kind != ProjectSQLStagePortKind::Export
                || stage_key_ident(&result.key) != group_key_ident(source)
                || !Arc::ptr_eq(&result.source, &key.r#ref)
                || type_evidence_id(&result.type_evidence) != evidence
            {
                return Ok(false);
            }
            let item = match source {
                GroupKey::ProjectGroupKeyFact(x) => x.item,
                GroupKey::ProjectComputedGroupKeyFact(x) => x.item,
                GroupKey::ProjectJoinedGroupKeyOccurrence(x) => x.item,
                GroupKey::ProjectJoinedComputedGroupKeyOccurrence(x) => x.item,
            };
            let expected = *group_items()?
                .get(i)
                .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))?;
            if item != expected
                || row::reference_expression(ast, reference)?.raw() != ast.get(item).key.raw()
            {
                return Ok(false);
            }
        }
        for (i, (value, source)) in values.iter().zip(&original.aggregates).enumerate() {
            let call = aggregation::aggregate_call(ast, source);
            let Some(result) = ports.get(&value.result) else {
                return Ok(false);
            };
            if aggregate_id(&value.source) != aggregate_id(source)
                || !Arc::ptr_eq(&value.aggregation, &stage.r#ref)
                || value.position != i as i64
                || value.arguments.len() != aggregation::call_arguments(ast, call).len()
                || value.order_by.len() != ast.get(call).aggregate_order_by.len()
                || !Arc::ptr_eq(&value.value_type, &aggregate_type(source))
            {
                return Ok(false);
            }
            let key = match aggregation::aggregate_key(ast, source) {
                crate::py::SelectItemOrCallExpr::SelectItem(x) => Ident::Node(x.raw()),
                crate::py::SelectItemOrCallExpr::CallExpr(x) => Ident::Node(x.raw()),
            };
            if !Arc::ptr_eq(&result.block, &block.r#ref)
                || result.kind != ProjectSQLStagePortKind::Export
                || stage_key_ident(&result.key) != key
                || !Arc::ptr_eq(&result.source, &value.r#ref)
                || type_evidence_id(&result.type_evidence) != id(&aggregate_type(source))
            {
                return Ok(false);
            }
        }
        let mut expected_sites: Vec<(Role, i64, Option<NodeId>)> = Vec::new();
        for source in &original.aggregates {
            let call = aggregation::aggregate_call(ast, source);
            let children =
                aggregation::arguments(ast, source)?.len() + ast.get(call).aggregate_order_by.len();
            for _ in 0..children {
                let ordinal = expected_sites.len() as i64;
                expected_sites.push((
                    Role::AggregateArgument,
                    ordinal,
                    Some(aggregate_item(source).raw()),
                ));
            }
        }
        if original.satisfying.is_some() {
            expected_sites.push((
                Role::Satisfying,
                0,
                optional_child(ast, authored, "satisfying_clause")?,
            ));
        }
        let select_items = select_items_of(ast, authored)?;
        for (index, item) in select_items.iter().enumerate() {
            let expression = ast.get(*item).expression.raw();
            if original.outputs.iter().any(|o| {
                aggregation::composition_fact(o).is_some_and(|f| f.expression.raw() == expression)
            }) {
                expected_sites.push((Role::Select, index as i64, Some(item.raw())));
            }
        }
        let sites: Vec<_> = plan
            .expression_sites
            .iter()
            .filter_map(|site| match site {
                ProjectSQLSite::ProjectSQLAggregateSite(s)
                    if Arc::ptr_eq(&s.aggregation, &stage.r#ref) =>
                {
                    Some(s)
                }
                _ => None,
            })
            .collect();
        if sites.len() != expected_sites.len() {
            return Ok(false);
        }
        for (site, (role, i, occurrence)) in sites.iter().zip(&expected_sites) {
            let site_occurrence = union_raw!(&site.occurrence; crate::py::SelectItemOrSatisfyingClause { SelectItem, SatisfyingClause });
            if !Arc::ptr_eq(&site.authority, &stage.authority)
                || !Arc::ptr_eq(&site.owner, &owner)
                || site.role != *role
                || site.ordinal != *i
                || Some(site_occurrence) != *occurrence
            {
                return Ok(false);
            }
        }
        let Some(rows) = row::row_authority(ast, &scope.completed, entry)? else {
            return Ok(false);
        };
        let selections = match &rows {
            crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority::ProjectSQLRowAuthority(r) => &r.selections,
            crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority::ProjectSQLJoinedRowAuthority(r) => &r.selections,
        };
        if definition.exports.len() != selections.len() {
            return Err(Raised::value_error(
                "zip() argument 2 is shorter than argument 1",
            ));
        }
        let selected: Vec<_> = definition
            .exports
            .iter()
            .zip(selections)
            .filter(|(_, semantic)| {
                ast.kind(ast.get(semantic.item).expression.raw()) != NodeKind::WindowExpr
            })
            .collect();
        if original.outputs.len() != original.output_keys.len()
            || original.outputs.len() != selected.len()
        {
            return Err(Raised::value_error(
                "zip() arguments have different lengths",
            ));
        }
        let direct: Vec<_> = original
            .outputs
            .iter()
            .zip(&original.output_keys)
            .zip(selected)
            .filter(|((source, _), _)| aggregation::composition_fact(source).is_none())
            .collect();
        let projections = window_of(&plan.aggregate_projections, projection_count, direct.len());
        projection_count += direct.len();
        if projections.len() != direct.len() {
            return Ok(false);
        }
        let output_id = |o: &aggregation::Output| {
            union_id!(o; aggregation::Output {
                ProjectAggregateSelectedResult, ProjectGroupedSelectedResult,
                ProjectJoinedStageOutputOccurrence,
            })
        };
        for (projection, ((source, key), (export, semantic))) in projections.iter().zip(direct) {
            let (Some(port), Some(projection_block)) =
                (ports.get(&projection.input), blocks.get(&projection.block))
            else {
                return Ok(false);
            };
            if !Arc::ptr_eq(&projection_block.definition, &definition.r#ref)
                || projection_block.kind != ProjectSQLStageKind::Projection
                || !Arc::ptr_eq(&projection.aggregation, &stage.r#ref)
                || !Arc::ptr_eq(&projection.semantic, semantic)
                || output_id(&projection.source) != output_id(source)
                || !Arc::ptr_eq(&projection.export, &export.r#ref)
                || !Arc::ptr_eq(&port.block, &projection.block)
                || port.kind != ProjectSQLStagePortKind::Input
                || stage_key_ident(&port.key) != result_key_ident(key)
            {
                return Ok(false);
            }
            let expected_field = match entry {
                ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => {
                    let fields = &e.semantic_entry.fields;
                    Some(
                        py_index(fields, semantic.selected_output_ordinal)?
                            .field
                            .clone(),
                    )
                }
                _ => semantic.field.clone(),
            };
            if !expected_field.is_some_and(|f| Arc::ptr_eq(&f, &export.field.evidence)) {
                return Ok(false);
            }
        }
        let risks = window_of(&plan.aggregate_risks, risk_count, original.risks.len());
        risk_count += original.risks.len();
        let risk_id = |r: &aggregation::Risk| {
            union_id!(r; aggregation::Risk {
                ProjectJoinedGroupProtection, ProjectJoinedAggregateGrainLinkage,
                ProjectJoinedAggregatePairLinkage,
            })
        };
        if risks.len() != original.risks.len()
            || risks.iter().zip(&original.risks).any(|(r, source)| {
                !Arc::ptr_eq(&r.aggregation, &stage.r#ref) || risk_id(&r.source) != risk_id(source)
            })
        {
            return Ok(false);
        }
    }
    Ok((
        stage_count,
        key_count,
        value_count,
        projection_count,
        risk_count,
    ) == (
        plan.aggregations.len(),
        plan.group_keys.len(),
        plan.aggregates.len(),
        plan.aggregate_projections.len(),
        plan.aggregate_risks.len(),
    ))
}

/// `definition.select_items` of a TABLE or QUERY body.
fn select_items_of(
    ast: &Ast,
    authored: NodeId,
) -> Result<Vec<pietto_ast::ast_nodes::Id<pietto_ast::ast_nodes::SelectItem>>, Raised> {
    ast.fields(authored)
        .into_iter()
        .find_map(|(field, value)| match value {
            pietto_ast::ast_nodes::FieldValue::Tuple(items) if field == "select_items" => Some(
                items
                    .into_iter()
                    .filter_map(|item| match item {
                        pietto_ast::ast_nodes::FieldValue::Node(id) => {
                            ast.cast::<pietto_ast::ast_nodes::SelectItem>(id)
                        }
                        _ => None,
                    })
                    .collect(),
            ),
            _ => None,
        })
        .ok_or_else(|| Raised::new("AttributeError", "select_items"))
}

/// `id()` of an IR operator occurrence.
fn operator_id(
    o: &crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c,
) -> usize {
    union_id!(o; crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c {
        ProjectIRLogicalOperatorOccurrence, ProjectIRQueryBlockOperatorOccurrence,
    })
}

/// `strict=True` zip's end check over two lengths (Python's ValueError text).
fn strict_zip2(first: usize, second: usize) -> Result<(), Raised> {
    match first.cmp(&second) {
        std::cmp::Ordering::Equal => Ok(()),
        std::cmp::Ordering::Less => Err(Raised::value_error(
            "zip() argument 2 is longer than argument 1",
        )),
        std::cmp::Ordering::Greater => Err(Raised::value_error(
            "zip() argument 2 is shorter than argument 1",
        )),
    }
}

/// py: `_project/project_sql_plan_verification.py:1729`
pub fn _window_structure(ast: &Ast, plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_aggregation as aggregation;
    use crate::_project::project_sql_plan_expressions::{
        self as row, ProjectSQLStageKind, ProjectSQLStagePortKind,
    };
    use crate::_project::project_sql_plan_windows::{
        self as windows, Analysis, FrameValue, InputContext as C, InputUse as U, Navigation,
        Selected, Source,
    };
    use crate::py::ProjectModuleRelationSemanticFactsOrProjectConcreteNoJoinReplayEtc8c0b18 as Root;
    use crate::py::WindowInputBindingOrProjectJoinedWindowInputBinding as B;
    use ProjectSQLPlanRefKind as K;
    use pietto_project_core::_project::model::ProjectRowResultRole as ResultRole;
    use pietto_project_core::_project::window_semantics::WindowDependencyRole as R;
    use pietto_project_core::py::ProjectJoinedWindowInputNamespaceOrProjectJoinedWindowInputBindingEtcfe7e2a as Target;
    use pietto_project_core::py::ProjectRowFieldOrLetBindingOrSelectItem as RowTarget;
    use pietto_project_core::py::WindowComputationAnalysisOrAggregateWindowComputationEtc306895 as Hidden;
    use pietto_semantic::semantic::window_input_analysis::WindowInputOriginKind as Origin;
    use std::collections::HashMap;
    let source_id = |s: &Source| {
        union_id!(s; Source {
            ProjectModuleWindowOutputFact, ProjectConcreteWindowComputation,
            ProjectNoJoinHiddenWindowComputation,
        })
    };
    let selected_id = |s: &Selected| union_id!(s; Selected { ProjectModuleWindowOutputFact, ProjectSelectedWindowResultBinding });
    let context_id = |c: &C| {
        union_id!(c; C {
            WindowComputationInput, ProjectNoJoinWindowInput, ProjectJoinedWindowInputNamespace,
        })
    };
    let use_id = |u: &U| {
        union_id!(u; U {
            WindowDependencyOccurrence, ProjectWindowDependencyOccurrence,
            ProjectNoJoinHiddenWindowInputUse,
        })
    };
    let binding_id =
        |b: &B| union_id!(b; B { WindowInputBinding, ProjectJoinedWindowInputBinding });
    let target_ident = |t: &RowTarget| match t {
        RowTarget::ProjectRowField(x) => Ident::Shared(id(x)),
        RowTarget::LetBinding(x) => Ident::Node(x.raw()),
        RowTarget::SelectItem(x) => Ident::Node(x.raw()),
    };
    let policy_id = |p: &crate::py::ProjectIRProvidedEvaluationPolicyOrProjectIRQueryBlockWindowPolicyEtcfa6346| {
        union_id!(p; crate::py::ProjectIRProvidedEvaluationPolicyOrProjectIRQueryBlockWindowPolicyEtcfa6346 {
            ProjectIRProvidedEvaluationPolicy, ProjectIRQueryBlockWindowPolicy,
        })
    };
    let effect_id = |e: &crate::py::ProjectIREffectEvidenceOrProjectIRQueryBlockEffectEvidence| {
        union_id!(e; crate::py::ProjectIREffectEvidenceOrProjectIRQueryBlockEffectEvidence {
            ProjectIREffectEvidence, ProjectIRQueryBlockEffectEvidence,
        })
    };
    let navigation_id = |n: &Navigation| union_id!(n; Navigation { NavigationWindowSemanticFact, NavigationWindowComputation });
    let frame_value_id = |f: &FrameValue| union_id!(f; FrameValue { FrameValueWindowSemanticFact, FrameValueWindowComputation });
    let scope = &plan.scope;
    if !(_inventory(&plan.windows, |v| &v.r#ref, scope, K::Window)
        && _inventory(&plan.window_uses, |v| &v.r#ref, scope, K::WindowUse)
        && _inventory(
            &plan.window_arguments,
            |v| &v.r#ref,
            scope,
            K::WindowArgument,
        )
        && _inventory(&plan.window_policies, |v| &v.r#ref, scope, K::WindowPolicy)
        && _inventory(
            &plan.window_projections,
            |v| &v.r#ref,
            scope,
            K::WindowProjection,
        ))
    {
        return Ok(false);
    }
    let ports: HashMap<_, _> = plan
        .stage_ports
        .iter()
        .map(|p| (p.r#ref.clone(), p))
        .collect();
    let blocks: HashMap<_, _> = plan.blocks.iter().map(|b| (b.r#ref.clone(), b)).collect();
    let (
        mut window_position,
        mut use_position,
        mut argument_position,
        mut policy_position,
        mut projection_position,
    ) = (0_usize, 0_usize, 0_usize, 0_usize, 0_usize);
    for definition in &plan.bindings.definitions {
        let entry = &definition.entry;
        let Some(view) = windows::authority(entry)? else {
            continue;
        };
        let aggregate = aggregation::authority(ast, &scope.completed, entry)?;
        let owner = entry.owner();
        let selected: HashMap<usize, &Selected> = view
            .selected
            .iter()
            .map(|item| (source_id(&windows::selected_source(item)), item))
            .collect();
        let mut local_windows: HashMap<usize, &Arc<windows::ProjectSQLWindow>> = HashMap::new();
        for (position, source) in windows::sources(&view).into_iter().enumerate() {
            let value = at(&plan.windows, window_position)?;
            window_position += 1;
            let block = blocks.get(&value.block);
            let original_analysis = windows::analysis(&source)?;
            let context = windows::input_context(ast, &source)?;
            let effective = windows::effective(&source)?;
            let window = ast.get(effective);
            let Some(block) = block else {
                return Ok(false);
            };
            // shortcut: `value.function is effective.identity` compares the identity by value (the
            // builder copies the AST's frozen identity value); upgrade if the AST shares it.
            if !Arc::ptr_eq(&block.definition, &definition.r#ref)
                || block.kind != ProjectSQLStageKind::Window
                || !Arc::ptr_eq(&value.definition, &definition.r#ref)
                || value.position != position as i64
                || source_id(&value.source) != source_id(&source)
                || context_id(&value.context) != context_id(&context)
                || value.selected.as_ref().map(selected_id)
                    != selected.get(&source_id(&source)).map(|s| selected_id(s))
                || value.authored != windows::authored(&source)?
                || value.effective != effective
                || *value.function != window.identity
                || !Arc::ptr_eq(&value.value_type, &windows::result_type(&source)?)
                || !_same(&value.inputs, &block.inputs)
            {
                return Ok(false);
            }
            match &source {
                Source::ProjectModuleWindowOutputFact(fact) => {
                    use pietto_project_core::_project::module_semantic_fact_preservation::_WindowAnalysis as M;
                    use pietto_project_core::_project::window_semantics::WindowAnalysis as W;
                    let C::WindowComputationInput(input) = &context else {
                        return Ok(false);
                    };
                    let fact_analysis = fact.analysis.as_ref().map(|a| {
                        union_id!(a; M {
                            WindowExpressionAnalysis, AggregateWindowAnalysis,
                            WindowExpressionUnsupported,
                        })
                    });
                    let input_analysis = union_id!(&input.analysis; W {
                        WindowExpressionAnalysis, AggregateWindowAnalysis,
                    });
                    if !Arc::ptr_eq(&fact.owner, &owner) || fact_analysis != Some(input_analysis) {
                        return Ok(false);
                    }
                    let Some(crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority::ProjectSQLRowAuthority(rows)) =
                        row::row_authority(ast, &scope.completed, entry)?
                    else {
                        return Ok(false);
                    };
                    if !input
                        .project_schema
                        .as_ref()
                        .is_some_and(|s| Arc::ptr_eq(s, &rows.input_schema))
                    {
                        return Ok(false);
                    }
                    let input_definition = union_raw!(&input.definition; pietto_project_core::py::TableDefOrQueryDef { TableDef, QueryDef });
                    if input.item != fact.item || input_definition != occ_def_raw(&owner.definition)
                    {
                        return Ok(false);
                    }
                }
                Source::ProjectNoJoinHiddenWindowComputation(hidden) => {
                    let (
                        Root::ProjectConcreteNoJoinReplay(root),
                        C::ProjectNoJoinWindowInput(input),
                    ) = (&view.root, &context)
                    else {
                        return Ok(false);
                    };
                    let computed = match &hidden.analysis {
                        Some(Hidden::WindowComputationAnalysis(a)) => a.expression,
                        Some(Hidden::AggregateWindowComputation(a)) => a.expression,
                        _ => return Ok(false),
                    };
                    if !Arc::ptr_eq(&input.owner, &owner)
                        || !Arc::ptr_eq(&input.scope, &root.window_scope)
                        || !Arc::ptr_eq(&input.input_schema, &root.input_schema)
                        || !Arc::ptr_eq(&input.let_scope, &root.let_scope)
                        || !root
                            .base_state
                            .schema
                            .as_ref()
                            .is_some_and(|s| Arc::ptr_eq(s, &input.base_schema))
                        || hidden.expression != effective
                        || computed != effective
                    {
                        return Ok(false);
                    }
                }
                Source::ProjectConcreteWindowComputation(computation) => {
                    let Root::ProjectConcreteJoinedQualify(root) = &view.root else {
                        return Ok(false);
                    };
                    if !Arc::ptr_eq(&computation.input_namespace, &root.window_stage.pre_window) {
                        return Ok(false);
                    }
                }
            }
            let Some(result) = ports.get(&value.result) else {
                return Ok(false);
            };
            if !Arc::ptr_eq(&result.block, &block.r#ref)
                || result.kind != ProjectSQLStagePortKind::Export
                || !Arc::ptr_eq(&result.source, &value.r#ref)
                || stage_key_ident(&result.key) != Ident::Shared(source_id(&source))
                || type_evidence_id(&result.type_evidence) != id(&value.value_type)
            {
                return Ok(false);
            }
            // Independently enumerate admitted direct source roles, not the builder ledger.
            let call = ast.get(window.call);
            let spec = ast.get(window.spec);
            let kind = |e: &Expr| ast.kind(e.raw());
            if call.arguments.iter().any(|e| {
                !_KNOWN_EXPRESSIONS.contains(&kind(e)) && kind(e) != NodeKind::ParameterRefExpr
            }) || spec
                .partition_by
                .iter()
                .chain(spec.order_by.iter().map(|item| &ast.get(*item).expression))
                .any(|e| !_KNOWN_EXPRESSIONS.contains(&kind(e)))
            {
                return Ok(false);
            }
            // An aggregate over a window reads its argument as a value too.
            let name = window.identity.name.as_str();
            let value_dependent = matches!(
                name,
                "lag"
                    | "lead"
                    | "first_value"
                    | "last_value"
                    | "nth_value"
                    | "sum"
                    | "count"
                    | "avg"
                    | "min"
                    | "max"
            );
            let named = |e: &Expr| matches!(e, Expr::NameExpr(_) | Expr::DottedNameExpr(_));
            let arguments: Vec<NodeId> = match call.arguments.first() {
                Some(first) if value_dependent && named(first) => vec![first.raw()],
                _ => Vec::new(),
            };
            let defaults: Vec<NodeId> = match call.arguments.get(2) {
                Some(third)
                    if matches!(name, "lag" | "lead")
                        && call.arguments.len() == 3
                        && named(third) =>
                {
                    vec![third.raw()]
                }
                _ => Vec::new(),
            };
            let mut expected: Vec<(R, NodeId)> = Vec::new();
            if arguments.is_empty() && defaults.is_empty() {
                expected.push((R::RelationInput, window.call.raw()));
            }
            expected.extend(arguments.iter().map(|e| (R::WindowArgument, *e)));
            expected.extend(defaults.iter().map(|e| (R::WindowDefault, *e)));
            expected.extend(
                spec.partition_by
                    .iter()
                    .map(|e| (R::WindowPartition, e.raw())),
            );
            expected.extend(
                spec.order_by
                    .iter()
                    .map(|item| (R::WindowOrder, ast.get(*item).expression.raw())),
            );
            let originals = windows::input_uses(ast, &source)?;
            let uses = window_of(&plan.window_uses, use_position, expected.len());
            use_position += expected.len();
            if originals.len() != expected.len()
                || uses.len() != expected.len()
                || !_same(
                    &value.uses,
                    &uses.iter().map(|u| u.r#ref.clone()).collect::<Vec<_>>(),
                )
            {
                return Ok(false);
            }
            let mut role_positions: HashMap<R, i64> = HashMap::new();
            for (ordinal, ((r#use, original), (role, expression))) in
                uses.iter().zip(&originals).zip(&expected).enumerate()
            {
                let role_position = role_positions.get(role).copied().unwrap_or(0);
                role_positions.insert(*role, role_position + 1);
                let (original_expression, original_role, global_ordinal, role_ordinal) =
                    match original {
                        U::WindowDependencyOccurrence(o) => (
                            o.expression.map(|e| e.raw()),
                            o.role,
                            o.global_ordinal,
                            o.role_ordinal,
                        ),
                        U::ProjectWindowDependencyOccurrence(o) => (
                            Some(o.expression.raw()),
                            o.role,
                            o.global_ordinal,
                            o.role_ordinal,
                        ),
                        U::ProjectNoJoinHiddenWindowInputUse(o) => (
                            Some(o.expression.raw()),
                            o.role,
                            o.global_ordinal,
                            o.role_ordinal,
                        ),
                    };
                if !Arc::ptr_eq(&r#use.window, &value.r#ref)
                    || use_id(&r#use.source) != use_id(original)
                    || r#use.expression.raw() != *expression
                    || original_expression != Some(*expression)
                    || r#use.role != *role
                    || original_role != *role
                    || r#use.position != ordinal as i64
                    || global_ordinal != ordinal as i64
                    || r#use.role_position != role_position
                    || role_ordinal != role_position
                    || !same_option(&r#use.value_type, &windows::use_type(&source, original)?)
                {
                    return Ok(false);
                }
                let binding: Option<B> = match original {
                    U::ProjectWindowDependencyOccurrence(_) if *role == R::RelationInput => None,
                    U::ProjectWindowDependencyOccurrence(o) => match &o.target {
                        Target::ProjectJoinedWindowInputBinding(b) => {
                            Some(B::ProjectJoinedWindowInputBinding(b.clone()))
                        }
                        // The binding is the namespace itself: never a use's binding.
                        Target::ProjectJoinedWindowInputNamespace(_) => return Ok(false),
                    },
                    U::WindowDependencyOccurrence(o) => {
                        o.binding.clone().map(B::WindowInputBinding)
                    }
                    U::ProjectNoJoinHiddenWindowInputUse(o) => {
                        o.binding.clone().map(B::WindowInputBinding)
                    }
                };
                if let U::WindowDependencyOccurrence(o) = original {
                    let expected_result_role = o.binding.as_ref().and_then(|b| match b.origin {
                        Origin::GroupKey => Some(ResultRole::GroupKey),
                        Origin::AggregateResult => Some(ResultRole::AggregateResult),
                        _ => None,
                    });
                    if o.target_result_role != expected_result_role {
                        return Ok(false);
                    }
                }
                if r#use.binding.as_ref().map(binding_id) != binding.as_ref().map(binding_id) {
                    return Ok(false);
                }
                if *role == R::RelationInput {
                    if r#use.binding.is_some()
                        || r#use.input.is_some()
                        || r#use.value_type.is_some()
                    {
                        return Ok(false);
                    }
                    if let U::ProjectWindowDependencyOccurrence(o) = original {
                        let target = union_id!(&o.target; Target {
                            ProjectJoinedWindowInputNamespace, ProjectJoinedWindowInputBinding,
                        });
                        if target != context_id(&context) {
                            return Ok(false);
                        }
                    }
                    continue;
                }
                let (Some(binding), Some(use_type)) = (&binding, &r#use.value_type) else {
                    return Ok(false);
                };
                let binding_type = match binding {
                    B::WindowInputBinding(b) => &b.value_type,
                    B::ProjectJoinedWindowInputBinding(b) => &b.value_type,
                };
                if binding_type != use_type {
                    return Ok(false);
                }
                let binding = binding_id(binding);
                match original {
                    U::ProjectWindowDependencyOccurrence(o) => {
                        let (
                            Source::ProjectConcreteWindowComputation(computation),
                            C::ProjectJoinedWindowInputNamespace(namespace),
                        ) = (&source, &context)
                        else {
                            return Ok(false);
                        };
                        if !Arc::ptr_eq(&o.site, &computation.site)
                            || !namespace.bindings.iter().any(|c| id(c) == binding)
                        {
                            return Ok(false);
                        }
                    }
                    U::ProjectNoJoinHiddenWindowInputUse(o) => {
                        let (
                            Source::ProjectNoJoinHiddenWindowComputation(hidden),
                            C::ProjectNoJoinWindowInput(input),
                        ) = (&source, &context)
                        else {
                            return Ok(false);
                        };
                        if !Arc::ptr_eq(&o.context, input) || o.hidden != hidden.expression {
                            return Ok(false);
                        }
                        let candidates = &input.scope.bindings;
                        strict_zip2(candidates.len(), input.targets.len())?;
                        let pairs: Vec<_> = candidates
                            .iter()
                            .zip(&input.targets)
                            .filter(|(c, _)| id(c) == binding)
                            .map(|(_, t)| target_ident(t))
                            .collect();
                        if pairs.len() != 1 || o.target.as_ref().map(target_ident) != Some(pairs[0])
                        {
                            return Ok(false);
                        }
                    }
                    U::WindowDependencyOccurrence(o) => {
                        let C::WindowComputationInput(input) = &context else {
                            return Ok(false);
                        };
                        if !o
                            .computation
                            .as_ref()
                            .is_some_and(|c| Arc::ptr_eq(c, input))
                            || !input.scope.bindings.iter().any(|c| id(c) == binding)
                        {
                            return Ok(false);
                        }
                    }
                }
                let key = windows::input_target(ast, &source, original, aggregate.as_deref())?;
                let Some(port) = r#use.input.as_ref().and_then(|i| ports.get(i)) else {
                    return Ok(false);
                };
                if !Arc::ptr_eq(&port.block, &block.r#ref)
                    || port.kind != ProjectSQLStagePortKind::Input
                    || key.as_ref().map(stage_key_ident) != Some(stage_key_ident(&port.key))
                    || !block.inputs.iter().any(|r| Arc::ptr_eq(r, &port.r#ref))
                {
                    return Ok(false);
                }
            }
            let arguments = window_of(
                &plan.window_arguments,
                argument_position,
                call.arguments.len(),
            );
            argument_position += call.arguments.len();
            if !_same(
                &value.arguments,
                &arguments
                    .iter()
                    .map(|a| a.r#ref.clone())
                    .collect::<Vec<_>>(),
            ) || arguments.len() != call.arguments.len()
            {
                return Ok(false);
            }
            for (ordinal, (argument, expression)) in
                arguments.iter().zip(&call.arguments).enumerate()
            {
                let matched: Vec<_> = uses
                    .iter()
                    .filter(|u| u.expression.raw() == expression.raw())
                    .collect();
                if !Arc::ptr_eq(&argument.window, &value.r#ref)
                    || argument.position != ordinal as i64
                    || argument.expression.raw() != expression.raw()
                    || argument.role != windows::argument_role(ast, &source, ordinal as i64)?
                    || !same_option(
                        &argument.value_type,
                        &windows::argument_type(&source, ordinal as i64)?,
                    )
                    || matched.len() > 1
                    || argument.r#use.as_ref().map(id) != matched.first().map(|u| id(&u.r#ref))
                {
                    return Ok(false);
                }
            }
            let policy = at(&plan.window_policies, policy_position)?;
            policy_position += 1;
            let (ir_operator, ir_policy, ir_effect) = windows::ir_evidence(&source, entry)?;
            let parts = windows::components(&source)?;
            let (specification, named_use) = match &original_analysis {
                Analysis::WindowExpressionAnalysis(a) => {
                    (&a.validated_specification, &a.resolved_named_use)
                }
                Analysis::AggregateWindowAnalysis(a) => {
                    (&a.validated_specification, &a.resolved_named_use)
                }
                Analysis::WindowComputationAnalysis(a) => {
                    (&a.validated_specification, &a.resolved_named_use)
                }
                Analysis::AggregateWindowComputation(a) => {
                    (&a.validated_specification, &a.resolved_named_use)
                }
            };
            // shortcut: `specification.argument_expressions is call.arguments` compares the
            // tuples element-wise (Rust copies the node list); upgrade if the AST shares it.
            let arguments_match = policy.specification.argument_expressions.len()
                == call.arguments.len()
                && policy
                    .specification
                    .argument_expressions
                    .iter()
                    .zip(&call.arguments)
                    .all(|(a, b)| a.raw() == b.raw());
            if !Arc::ptr_eq(&policy.r#ref, &value.policy)
                || operator_id(&policy.ir_operator) != operator_id(&ir_operator)
                || policy.ir_policy.as_ref().map(policy_id) != ir_policy.as_ref().map(policy_id)
                || effect_id(&policy.ir_effect) != effect_id(&ir_effect)
                || !block
                    .operators
                    .iter()
                    .any(|o| operator_id(o) == operator_id(&ir_operator))
                || !Arc::ptr_eq(&policy.window, &value.r#ref)
                || !Arc::ptr_eq(&policy.specification, specification)
                || !_same(&policy.partitions, &parts.partitions)
                || !_same(&policy.orders, &parts.orders)
                || !same_option(&policy.modifiers, &parts.modifiers)
                || !same_option(&policy.named_use, named_use)
                || !same_option(&policy.namespace, &view.named)
                || policy.ranking != parts.ranking
                || policy.distribution != parts.distribution
                || policy.bucket_count != parts.bucket_count
                || policy.navigation.as_ref().map(navigation_id)
                    != parts.navigation.as_ref().map(navigation_id)
                || policy.frame_value.as_ref().map(frame_value_id)
                    != parts.frame_value.as_ref().map(frame_value_id)
                || !arguments_match
            {
                return Ok(false);
            }
            if let Some(named_use) = &policy.named_use {
                let Some(namespace) = &policy.namespace else {
                    return Ok(false);
                };
                if named_use.composed.expression != value.authored {
                    return Ok(false);
                }
                let template = &named_use.composed.target_template;
                if !namespace.templates.iter().any(|t| Arc::ptr_eq(t, template)) {
                    return Ok(false);
                }
            }
            local_windows.insert(source_id(&source), value);
        }
        let Some(rows) = row::row_authority(ast, &scope.completed, entry)? else {
            return Ok(false);
        };
        let selections = match &rows {
            crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority::ProjectSQLRowAuthority(r) => &r.selections,
            crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority::ProjectSQLJoinedRowAuthority(r) => &r.selections,
        };
        let selected_by_item: HashMap<NodeId, &Selected> = view
            .selected
            .iter()
            .map(|item| {
                let node = match item {
                    Selected::ProjectModuleWindowOutputFact(s) => s.item.raw(),
                    Selected::ProjectSelectedWindowResultBinding(s) => s.item.raw(),
                };
                (node, item)
            })
            .collect();
        for (semantic, export) in selections.iter().zip(&definition.exports) {
            let Some(selected_result) = selected_by_item.get(&semantic.item.raw()) else {
                continue;
            };
            let projection = at(&plan.window_projections, projection_position)?;
            projection_position += 1;
            let value = *local_windows
                .get(&source_id(&windows::selected_source(selected_result)))
                .ok_or_else(|| Raised::new("KeyError", ""))?;
            let port = ports.get(&projection.input);
            let block = blocks.get(&projection.block);
            let field = match entry {
                ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => Some(
                    py_index(&e.semantic_entry.fields, semantic.selected_output_ordinal)?
                        .field
                        .clone(),
                ),
                _ => semantic.field.clone(),
            };
            let (Some(port), Some(block)) = (port, block) else {
                return Ok(false);
            };
            if !Arc::ptr_eq(&projection.window, &value.r#ref)
                || selected_id(&projection.source) != selected_id(selected_result)
                || !Arc::ptr_eq(&projection.semantic, semantic)
                || !Arc::ptr_eq(&projection.export, &export.r#ref)
                || !field.is_some_and(|f| Arc::ptr_eq(&f, &export.field.evidence))
                || block.kind != ProjectSQLStageKind::Projection
                || !Arc::ptr_eq(&block.definition, &definition.r#ref)
                || !Arc::ptr_eq(&port.block, &block.r#ref)
                || port.kind != ProjectSQLStagePortKind::Input
                || stage_key_ident(&port.key) != Ident::Shared(source_id(&value.source))
            {
                return Ok(false);
            }
        }
        strict_zip2(selections.len(), definition.exports.len())?;
    }
    Ok((
        window_position,
        use_position,
        argument_position,
        policy_position,
        projection_position,
    ) == (
        plan.windows.len(),
        plan.window_uses.len(),
        plan.window_arguments.len(),
        plan.window_policies.len(),
        plan.window_projections.len(),
    ))
}

/// py: `_project/project_sql_plan_verification.py:2125`
pub fn _whole_plan(
    ast: &Ast,
    plan: &ProjectSQLPlan,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan::{_aggregate_child, ProjectSQLDefinition, as_entry};
    use crate::_project::project_sql_plan_aggregation::{
        self as aggregation, Aggregate, Evidence as A,
    };
    use crate::_project::project_sql_plan_expressions::{
        self as row, ProjectSQLExpressionRole as Role, ProjectSQLOrdinaryEvidence as O,
        ProjectSQLScalarEvidence as Ev, ProjectSQLSite as S, ProjectSQLStageKind as Stage,
        ProjectSQLStagePortKind,
    };
    use crate::_project::project_sql_plan_joins::ProjectSQLJoinPortKind;
    use crate::_project::project_sql_plan_results as results;
    use crate::_project::project_sql_plan_windows as windows;
    use crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as Op;
    use crate::py::ProjectJoinedNamespaceReferenceResolutionOrProjectScalarReferenceResolutionEtc63aa29 as JR;
    use crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority as Rows;
    use ProjectSQLPlanRefKind as K;
    use ProjectSQLPlanVerificationIssue as Issue;
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::_project::let_scope_facts::ProjectLetScopeFactsStatus;
    use pietto_project_core::_project::project_ir_operators::ProjectIRLogicalOperatorKind as L;
    use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockOperatorKind as Q;
    use std::collections::{HashMap, HashSet};
    type Ref = Arc<ProjectSQLPlanRef>;
    let key_error = || Raised::new("KeyError", "");
    let structure = || Ok(vec![Issue::Structure]);
    let ports_and_projections = || Ok(vec![Issue::PortsAndProjections]);
    let scope = &plan.scope;
    let bindings = &plan.bindings;
    let composed = |kind: NodeKind| {
        matches!(
            kind,
            NodeKind::SetRelationDef
                | NodeKind::ValuesRelationDef
                | NodeKind::TableFunctionRelationDef
                | NodeKind::UnnestRelationDef
        )
    };
    let definition_kind =
        |d: &ProjectSQLDefinition| ast.kind(occ_def_raw(&d.entry.owner().definition));
    let joined_reference = |r: &JR| match r {
        JR::ProjectJoinedNamespaceReferenceResolution(j) => joined_resolution_ident(j),
        JR::ProjectScalarReferenceResolution(x) => Ident::Shared(id(x)),
    };
    let site_id = |s: &S| {
        union_id!(s; S {
            ProjectSQLExpressionSite, ProjectSQLJoinedSite, ProjectSQLMatchSite,
            ProjectSQLAggregateSite, ProjectSQLQualifySite,
        })
    };
    let logical = |op: &Op| match op {
        Op::ProjectIRLogicalOperatorOccurrence(o) => Some(o.kind),
        Op::ProjectIRQueryBlockOperatorOccurrence(o) => match &o.kind {
            Q::ProjectIRLogicalOperatorKind(k) => Some(*k),
            _ => None,
        },
    };
    let definitions: Vec<&Arc<ProjectSQLDefinition>> = bindings
        .definitions
        .iter()
        .filter(|d| !is_source(&d.entry.owner()))
        .collect();
    for d in &definitions {
        if composed(definition_kind(d)) {
            continue;
        }
        let aggregate = aggregation::authority(ast, &scope.completed, &d.entry)?;
        let window = windows::authority(&d.entry)?;
        if !_projection_shape(ast, &d.entry, aggregate.is_some(), window.as_deref()) {
            return Ok(vec![Issue::UnsupportedShape]);
        }
    }
    if !Arc::ptr_eq(scope, &bindings.scope)
        || !_same(&plan.sources, &bindings.sources)
        || !_same(&plan.input_uses, &bindings.input_uses)
        || !_same(&plan.source_ports, &bindings.source_ports)
        || !_same(&plan.input_ports, &bindings.input_ports)
        || !_same(&plan.all_exports, &bindings.all_exports)
        || !_same(&plan.boundaries, &bindings.boundaries)
        || !_same(&plan.expression_block_uses, &bindings.expression_block_uses)
    {
        return structure();
    }
    let selected: Vec<_> = definitions
        .iter()
        .filter(|d| Arc::ptr_eq(&d.entry.owner(), &scope.selected_owner))
        .collect();
    if selected.len() != 1 || !_same(&plan.exports, &selected[0].exports) {
        return ports_and_projections();
    }
    if !(_inventory(&plan.blocks, |v| &v.r#ref, scope, K::SelectBlock)
        && _inventory(
            &plan.expression_sites,
            |v| v.r#ref(),
            scope,
            K::ExpressionSite,
        )
        && _inventory(&plan.stage_ports, |v| &v.r#ref, scope, K::StagePort)
        && _inventory(&plan.let_values, |v| &v.r#ref, scope, K::LetValue)
        && _inventory(&plan.filters, |v| &v.r#ref, scope, K::Filter)
        && _inventory(&plan.projections, |v| &v.r#ref, scope, K::Projection)
        && _inventory(&plan.operands, |v| &v.r#ref, scope, K::Operand)
        && _inventory(&plan.captures, |v| &v.r#ref, scope, K::Capture)
        && _inventory(&plan.collects, |v| &v.r#ref, scope, K::Collect)
        && _inventory(&plan.unnests, |v| &v.r#ref, scope, K::Unnest))
        || !_capture_inventory(plan)
        || !_inventory(&plan.expressions, |v| v.r#ref(), scope, K::Expression)
    {
        return structure();
    }
    if !_join_structure(ast, plan)?
        || !_aggregate_structure(ast, plan)?
        || !_window_structure(ast, plan)?
        || !_result_structure(ast, plan)?
        || !_set_structure(ast, plan)?
        || !_values_structure(ast, plan)?
        || !_nested_structure(ast, plan)?
        || !_unnest_structure(plan)?
    {
        return structure();
    }
    if !_nested_exports(plan)? {
        return ports_and_projections();
    }
    let mut join_by_definition: HashMap<Ref, Vec<_>> = definitions
        .iter()
        .map(|d| (d.r#ref.clone(), Vec::new()))
        .collect();
    for joined in &plan.joins {
        join_by_definition
            .get_mut(&joined.definition)
            .ok_or_else(key_error)?
            .push(joined);
    }
    let tails: HashMap<Ref, _> = plan
        .join_tails
        .iter()
        .map(|t| (t.definition.clone(), t))
        .collect();
    let boundaries: HashMap<Ref, _> = bindings
        .boundaries
        .iter()
        .map(|b| (b.r#use.consumer.clone(), b))
        .collect();
    let mut uses: HashMap<Ref, Vec<_>> = definitions
        .iter()
        .map(|d| (d.r#ref.clone(), Vec::new()))
        .collect();
    for r#use in &plan.input_uses {
        uses.get_mut(&r#use.consumer)
            .ok_or_else(key_error)?
            .push(r#use);
    }
    let ports: HashMap<Ref, _> = plan
        .stage_ports
        .iter()
        .map(|p| (p.r#ref.clone(), p))
        .collect();
    let expressions: HashMap<Ref, _> = plan
        .expressions
        .iter()
        .map(|e| (e.r#ref().clone(), e))
        .collect();
    let symbols: HashMap<Ref, Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>> =
        window_of(&plan.symbols, bindings.symbols.len(), plan.symbols.len())
            .iter()
            .map(|s| (s.subject.clone(), s.clone()))
            .collect();
    let binding_symbols: HashMap<Ref, _> = bindings
        .symbols
        .iter()
        .map(|s| (s.subject.clone(), s))
        .collect();
    if ports.len() != plan.stage_ports.len() || expressions.len() != plan.expressions.len() {
        return structure();
    }
    // Consume the authored stage ledger; a missing whole site cannot verify vacuously.
    let (mut block_position, mut site_position, mut port_position) = (0_usize, 0_usize, 0_usize);
    let (mut let_position, mut filter_position, mut projection_position) =
        (0_usize, 0_usize, 0_usize);
    let mut site_specs: Vec<(S, _SiteInputs)> = Vec::new();
    let mut root_by_site: HashMap<Ref, Option<Ref>> = HashMap::new();
    let orderings = results::order_index(&plan.scope.completed)?;
    let key_sources: HashMap<NodeId, Ref> = plan
        .result_ports
        .iter()
        .filter(|p| p.role == results::ProjectSQLResultPortRole::Projection)
        .filter_map(|p| match p.key {
            results::ProjectSQLResultPortKey::OrderKey(key) => Some((key.raw(), p.source.clone())),
            _ => None,
        })
        .collect();
    for definition in &definitions {
        let entry = &definition.entry;
        let owner = entry.owner();
        let authored_raw = occ_def_raw(&owner.definition);
        if composed(ast.kind(authored_raw)) {
            continue;
        }
        let (let_clause, where_clause, satisfying_clause, qualify_clause) = match &owner.definition
        {
            OccDef::Definition(D::TableDef(x)) => {
                let d = ast.get(*x);
                (
                    d.let_clause,
                    d.where_clause,
                    d.satisfying_clause,
                    d.qualify_clause,
                )
            }
            OccDef::Definition(D::QueryDef(x)) => {
                let d = ast.get(*x);
                (
                    d.let_clause,
                    d.where_clause,
                    d.satisfying_clause,
                    d.qualify_clause,
                )
            }
            _ => return Ok(vec![Issue::UnsupportedShape]),
        };
        let Some(authority) = row::row_authority(ast, &scope.completed, entry)? else {
            return Ok(vec![Issue::UnsupportedShape]);
        };
        let aggregate = aggregation::authority(ast, &scope.completed, entry)?;
        let window_view = windows::authority(entry)?;
        let aggregate_stage = plan
            .aggregations
            .iter()
            .find(|a| Arc::ptr_eq(&a.definition, &definition.r#ref));
        let expected_bindings: Vec<Id<pietto_ast::ast_nodes::LetBinding>> = let_clause
            .map(|c| ast.get(c).bindings.clone())
            .unwrap_or_default();
        let select_items = select_items_of(ast, authored_raw)?;
        let (selections, evidence_count, reference_count) = match &authority {
            Rows::ProjectSQLRowAuthority(r) => (
                &r.selections,
                r.selected_evidence.len(),
                r.selected_references.len(),
            ),
            Rows::ProjectSQLJoinedRowAuthority(r) => (
                &r.selections,
                r.selected_evidence.len(),
                r.selected_references.len(),
            ),
        };
        if selections.len() != definition.exports.len()
            || (aggregate.is_none() && evidence_count != selections.len())
            || (aggregate.is_none() && reference_count != selections.len())
            || selections.len() != select_items.len()
            || selections
                .iter()
                .zip(&select_items)
                .any(|(f, i)| f.item != *i)
            || selections
                .iter()
                .enumerate()
                .any(|(i, f)| f.selected_output_ordinal != i as i64)
        {
            return structure();
        }
        // (source, key, id of the type evidence) of each carried port.
        let mut carries: Vec<(Ref, Ident, usize)>;
        let mut predecessor: Ref;
        let boundary_id: usize;
        let mut input_use = None;
        let mut original: HashMap<usize, &Arc<ProjectSQLPort>> = HashMap::new();
        match &authority {
            Rows::ProjectSQLJoinedRowAuthority(rows) => {
                if rows.lets.len() != expected_bindings.len()
                    || rows
                        .lets
                        .iter()
                        .zip(&expected_bindings)
                        .any(|(v, b)| v.occurrence.binding != *b)
                    || rows
                        .lets
                        .iter()
                        .enumerate()
                        .any(|(i, v)| v.occurrence.source_ordinal != i as i64)
                {
                    return structure();
                }
                let boundary = *tails.get(&definition.r#ref).ok_or_else(key_error)?;
                strict_zip2(boundary.ports.len(), boundary.fields.len())?;
                carries = boundary
                    .ports
                    .iter()
                    .zip(&boundary.fields)
                    .map(|(port, field)| {
                        (
                            port.clone(),
                            Ident::Shared(id(field)),
                            id(&field.value_type),
                        )
                    })
                    .collect();
                predecessor = boundary.join.clone();
                boundary_id = id(boundary);
                for joined in join_by_definition
                    .get(&definition.r#ref)
                    .ok_or_else(key_error)?
                {
                    let Some(site) = &joined.site else {
                        continue;
                    };
                    if !matches!(at(&plan.expression_sites, site_position)?, S::ProjectSQLMatchSite(s) if Arc::ptr_eq(s, site))
                    {
                        return structure();
                    }
                    site_position += 1;
                    let inputs: Vec<_> = plan
                        .join_ports
                        .iter()
                        .filter(|p| {
                            Arc::ptr_eq(&p.block, &joined.r#ref)
                                && p.kind == ProjectSQLJoinPortKind::Match
                        })
                        .cloned()
                        .collect();
                    site_specs.push((
                        S::ProjectSQLMatchSite(site.clone()),
                        _SiteInputs::Join(inputs),
                    ));
                    root_by_site.insert(site.r#ref.clone(), joined.on.clone());
                }
            }
            Rows::ProjectSQLRowAuthority(rows) => {
                let let_scope = &rows.let_scope;
                let scope_definition = let_scope.definition.as_ref().map(|d| {
                    union_raw!(d; pietto_project_core::_project::let_scope_facts::_DerivedRelation { TableDef, QueryDef })
                });
                let definition_uses = uses.get(&definition.r#ref).ok_or_else(key_error)?;
                if !matches!(
                    let_scope.status,
                    ProjectLetScopeFactsStatus::Absent | ProjectLetScopeFactsStatus::Concrete
                ) || let_scope.bindings != expected_bindings
                    || scope_definition != Some(authored_raw)
                    || !let_scope
                        .input_schema
                        .as_ref()
                        .is_some_and(|s| Arc::ptr_eq(s, &rows.input_schema))
                    || rows.lets.len() != expected_bindings.len()
                    || rows
                        .lets
                        .iter()
                        .zip(&expected_bindings)
                        .any(|(f, b)| f.binding != *b)
                    || rows
                        .lets
                        .iter()
                        .enumerate()
                        .any(|(i, f)| f.binding_ordinal != i as i64)
                    || definition_uses.len() != 1
                {
                    return structure();
                }
                let r#use = definition_uses[0];
                let boundary = *boundaries.get(&definition.r#ref).ok_or_else(key_error)?;
                let mut keys: Vec<Arc<pietto_project_core::_project::model::ProjectRowField>> =
                    r#use
                        .ports
                        .iter()
                        .map(|p| p.field.evidence.clone())
                        .collect();
                if let ProjectIRConcreteQueryBlockEntry::ProjectIRReboundExistingOutput(e) = entry {
                    let compatibility = &e.relation_input.compatibility;
                    let output = union_id!(&compatibility.output; ProjectIRActiveRowOutput {
                        ProjectIRRelationRowOutput, ProjectIRQueryBlockRowOutput,
                    });
                    let relational = |o: &pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput| {
                        use pietto_project_core::_project::project_ir_relational_properties::ProjectIRRelationalRowOutput as R;
                        match o {
                            R::ProjectIRRelationRowOutput(x) => id(x),
                            R::ProjectIRJoinRowOutput(x) => id(x),
                            R::ProjectIRRelationalRowOutputExtension(x) => {
                                Arc::as_ptr(x) as *const () as usize
                            }
                        }
                    };
                    let fields: Vec<_> = rows.input_schema.fields.values().cloned().collect();
                    if !matches!(&r#use.edge, ProjectSQLInputEdge::ProjectIRQueryBlockRelationInputEdge(x) if Arc::ptr_eq(x, &e.relation_input))
                        || !compatibility.satisfied()
                        || output != relational(&e.relation_input.producer.relational.output)
                        || !_same(&compatibility.required_fields, &fields)
                        || compatibility.required_fields.len() != r#use.ports.len()
                        || r#use
                            .ports
                            .iter()
                            .any(|p| relational(&p.field.output) != output)
                    {
                        return ports_and_projections();
                    }
                    keys = compatibility.required_fields.clone();
                }
                strict_zip2(keys.len(), r#use.ports.len())?;
                original = keys
                    .iter()
                    .zip(&r#use.ports)
                    .map(|(k, p)| (id(k), p))
                    .collect();
                if rows
                    .input_schema
                    .fields
                    .values()
                    .map(id)
                    .collect::<HashSet<_>>()
                    != original.keys().copied().collect()
                {
                    return ports_and_projections();
                }
                carries = keys
                    .iter()
                    .zip(&r#use.ports)
                    .map(|(key, port)| {
                        (
                            port.r#ref.clone(),
                            Ident::Shared(id(key)),
                            id(&port.field.evidence),
                        )
                    })
                    .collect();
                predecessor = r#use.r#ref.clone();
                boundary_id = id(boundary);
                input_use = Some(r#use);
            }
        }
        let mut stage_kinds = vec![Stage::Let; expected_bindings.len()];
        if where_clause.is_some() {
            stage_kinds.push(Stage::Where);
        }
        if let Some(aggregate) = &aggregate {
            stage_kinds.push(Stage::Aggregate);
            if aggregate.satisfying.is_some() {
                stage_kinds.push(Stage::Satisfying);
            }
        }
        if let Some(view) = &window_view {
            stage_kinds.push(Stage::Window);
            if view.qualify.is_some() {
                stage_kinds.push(Stage::Qualify);
            }
        }
        stage_kinds.push(Stage::Projection);
        let operators = _operators(&as_entry(entry));
        for (local_position, &kind) in stage_kinds.iter().enumerate() {
            let block = at(&plan.blocks, block_position)?;
            block_position += 1;
            let expected_operators: Vec<&Op> = operators
                .iter()
                .filter(|op| {
                    let (logical_kind, value) = (logical(op), operator_kind(op));
                    (logical_kind == Some(L::RelationInput) && local_position == 0)
                        || (logical_kind == Some(L::RowFilter) && kind == Stage::Where)
                        || (logical_kind == Some(L::GroupAggregate) && kind == Stage::Aggregate)
                        || (logical_kind == Some(L::ResultFilter) && kind == Stage::Satisfying)
                        || (kind == Stage::Window && value == "window_evaluation")
                        || (kind == Stage::Qualify && value == "qualify")
                        || (logical_kind == Some(L::FinalProjection) && kind == Stage::Projection)
                })
                .collect();
            let block_boundary = union_id!(&block.boundary; crate::py::ProjectSQLBoundaryOrProjectSQLJoinTail {
                ProjectSQLBoundary, ProjectSQLJoinTail,
            });
            if !Arc::ptr_eq(&block.definition, &definition.r#ref)
                || entry_id(&block.selected) != entry_id(entry)
                || block.position != local_position as i64
                || block.kind != kind
                || !Arc::ptr_eq(&block.predecessor, &predecessor)
                || block_boundary != boundary_id
                || block.operators.len() != expected_operators.len()
                || block
                    .operators
                    .iter()
                    .zip(&expected_operators)
                    .any(|(a, b)| operator_id(a) != operator_id(b))
            {
                return structure();
            }
            let incoming = window_of(&plan.stage_ports, port_position, carries.len());
            port_position += carries.len();
            if !_same(
                &block.inputs,
                &incoming.iter().map(|p| p.r#ref.clone()).collect::<Vec<_>>(),
            ) || incoming.len() != carries.len()
            {
                return ports_and_projections();
            }
            for (port, (source, key, type_evidence)) in incoming.iter().zip(&carries) {
                if !Arc::ptr_eq(&port.block, &block.r#ref)
                    || port.kind != ProjectSQLStagePortKind::Input
                    || !Arc::ptr_eq(&port.source, source)
                    || stage_key_ident(&port.key) != *key
                    || type_evidence_id(&port.type_evidence) != *type_evidence
                {
                    return ports_and_projections();
                }
            }
            let shared = |values: &[Arc<pietto_project_core::_project::module_semantic_fact_preservation::ProjectModuleExpressionReferenceFact>]| {
                values.iter().map(|r| Ident::Shared(id(r))).collect::<Vec<_>>()
            };
            let mut specs: Vec<_RowSiteSpec> = Vec::new();
            match kind {
                Stage::Let => match &authority {
                    Rows::ProjectSQLJoinedRowAuthority(rows) => {
                        let fact = py_index(&rows.lets, local_position as i64)?;
                        if !Arc::ptr_eq(&fact.occurrence.owner, &owner)
                            || !Arc::ptr_eq(
                                &fact.namespace,
                                py_index(
                                    &rows.namespaces.binding_namespaces,
                                    local_position as i64,
                                )?,
                            )
                        {
                            return structure();
                        }
                        specs.push(_RowSiteSpec {
                            role: Role::Let,
                            ordinal: local_position as i64,
                            occurrence: Some(fact.occurrence.binding.raw()),
                            evidence: Some(Ev::ProjectJoinedLetValue(fact.clone())),
                            references: fact
                                .resolutions
                                .iter()
                                .map(joined_resolution_ident)
                                .collect(),
                        });
                    }
                    Rows::ProjectSQLRowAuthority(rows) => {
                        let fact = py_index(&rows.lets, local_position as i64)?;
                        if !Arc::ptr_eq(&fact.owner, &owner)
                            || !Arc::ptr_eq(&fact.scope_facts, &rows.let_scope)
                            || fact.binding_ordinal != local_position as i64
                        {
                            return structure();
                        }
                        specs.push(_RowSiteSpec {
                            role: Role::Let,
                            ordinal: local_position as i64,
                            occurrence: Some(fact.binding.raw()),
                            evidence: Some(Ev::ProjectSQLOrdinaryEvidence(
                                O::ProjectModuleLetBindingFact(fact.clone()),
                            )),
                            references: shared(&fact.references),
                        });
                    }
                },
                Stage::Where => {
                    let (evidence, references) = match &authority {
                        Rows::ProjectSQLRowAuthority(rows) => (
                            rows.r#where.as_ref().map(|w| match w {
                                crate::py::ProjectModuleWhereFactOrProjectNoJoinScalarExpression::ProjectModuleWhereFact(x) => {
                                    Ev::ProjectSQLOrdinaryEvidence(O::ProjectModuleWhereFact(x.clone()))
                                }
                                crate::py::ProjectModuleWhereFactOrProjectNoJoinScalarExpression::ProjectNoJoinScalarExpression(x) => {
                                    Ev::ProjectSQLOrdinaryEvidence(O::ProjectNoJoinScalarExpression(x.clone()))
                                }
                            }),
                            shared(&rows.where_references),
                        ),
                        Rows::ProjectSQLJoinedRowAuthority(rows) => (
                            rows.r#where
                                .clone()
                                .map(Ev::ProjectConcreteJoinedNamespaceExpression),
                            rows.where_references.iter().map(joined_resolution_ident).collect(),
                        ),
                    };
                    let (Some(evidence), Some(clause)) = (evidence, where_clause) else {
                        return structure();
                    };
                    specs.push(_RowSiteSpec {
                        role: Role::Where,
                        ordinal: 0,
                        occurrence: Some(clause.raw()),
                        evidence: Some(evidence),
                        references,
                    });
                }
                Stage::Aggregate => {
                    let aggregate = aggregate
                        .as_ref()
                        .ok_or_else(|| Raised::new("AssertionError", ""))?;
                    let mut ordinal = 0_i64;
                    for (source, refs) in aggregate
                        .aggregates
                        .iter()
                        .zip(&aggregate.argument_references)
                    {
                        let call = aggregation::aggregate_call(ast, source);
                        let item = match source {
                            Aggregate::ProjectAggregateExpressionAnalysis(x) => x.item,
                            Aggregate::ProjectJoinedAggregateOccurrence(x) => x.item,
                        };
                        let children: Vec<Expr> = aggregation::arguments(ast, source)?
                            .into_iter()
                            .chain(
                                ast.get(call)
                                    .aggregate_order_by
                                    .iter()
                                    .map(|i| ast.get(*i).expression),
                            )
                            .collect();
                        if children.is_empty() {
                            if !refs.is_empty() {
                                return structure();
                            }
                            continue;
                        }
                        let Some(evidence) = argument_scalar_evidence(source) else {
                            return structure();
                        };
                        if children.len() == 1 && ast.get(call).aggregate_order_by.is_empty() {
                            specs.push(_RowSiteSpec {
                                role: Role::AggregateArgument,
                                ordinal,
                                occurrence: Some(item.raw()),
                                evidence: Some(evidence),
                                references: refs.iter().map(reference_ident).collect(),
                            });
                            ordinal += 1;
                            continue;
                        }
                        let mut reference_position = 0_usize;
                        for child in children {
                            let expression = _aggregate_child(ast, call, child, &evidence)?;
                            let leaves: Vec<Expr> =
                                row::scalar_nodes(ast, expression, &[], &|_| false)?
                                    .into_iter()
                                    .filter(|n| {
                                        matches!(n, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                                    })
                                    .collect();
                            let child_references =
                                window_of(refs, reference_position, leaves.len());
                            if child_references.len() != leaves.len() {
                                return structure();
                            }
                            for (reference, leaf) in child_references.iter().zip(&leaves) {
                                if row::reference_expression(ast, reference)?.raw() != leaf.raw() {
                                    return structure();
                                }
                            }
                            reference_position += leaves.len();
                            specs.push(_RowSiteSpec {
                                role: Role::AggregateArgument,
                                ordinal,
                                occurrence: Some(item.raw()),
                                evidence: Some(evidence.clone()),
                                references: child_references.iter().map(reference_ident).collect(),
                            });
                            ordinal += 1;
                        }
                        if reference_position != refs.len() {
                            return structure();
                        }
                    }
                    strict_zip2(
                        aggregate.aggregates.len(),
                        aggregate.argument_references.len(),
                    )?;
                }
                Stage::Satisfying => {
                    let aggregate = aggregate
                        .as_ref()
                        .ok_or_else(|| Raised::new("AssertionError", ""))?;
                    let clause =
                        satisfying_clause.ok_or_else(|| Raised::new("AssertionError", ""))?;
                    specs.push(_RowSiteSpec {
                        role: Role::Satisfying,
                        ordinal: 0,
                        occurrence: Some(clause.raw()),
                        evidence: aggregate.satisfying.as_ref().map(|s| match s {
                            crate::py::ProjectJoinedSatisfyingAnalysisOrSatisfyingResultPredicateInfo::ProjectJoinedSatisfyingAnalysis(x) => {
                                Ev::Evidence(A::ProjectJoinedSatisfyingAnalysis(x.clone()))
                            }
                            crate::py::ProjectJoinedSatisfyingAnalysisOrSatisfyingResultPredicateInfo::SatisfyingResultPredicateInfo(x) => {
                                Ev::Evidence(A::SatisfyingResultPredicateInfo(x.clone()))
                            }
                        }),
                        references: aggregate.satisfying_references.iter().map(reference_ident).collect(),
                    });
                }
                Stage::Window => {}
                Stage::Qualify => {
                    let qualify = window_view
                        .as_ref()
                        .and_then(|v| v.qualify.as_ref())
                        .ok_or_else(|| Raised::new("AssertionError", ""))?;
                    specs.push(_RowSiteSpec {
                        role: Role::Qualify,
                        ordinal: 0,
                        occurrence: qualify_clause.map(|c| c.raw()),
                        evidence: Some(Ev::Qualify(qualify.clone())),
                        references: windows::qualifier_references(ast, qualify)?
                            .iter()
                            .map(|r| {
                                Ident::Shared(union_id!(r; windows::Reference {
                                    ProjectNoJoinQualifyReferenceResolution,
                                    ProjectQualifyReferenceResolution,
                                    ProjectNoJoinHiddenWindowComputation,
                                    ProjectConcreteWindowComputation,
                                }))
                            })
                            .collect(),
                    });
                }
                Stage::Projection => {
                    if let Some(aggregate) = &aggregate {
                        let mut compositions = HashMap::new();
                        for output in &aggregate.outputs {
                            if let Some(fact) = aggregation::composition_fact(output) {
                                compositions.insert(fact.expression.raw(), fact);
                            }
                        }
                        for (i, selection) in selections.iter().enumerate() {
                            let Some(fact) =
                                compositions.get(&ast.get(selection.item).expression.raw())
                            else {
                                continue;
                            };
                            specs.push(_RowSiteSpec {
                                role: Role::Select,
                                ordinal: i as i64,
                                occurrence: Some(selection.item.raw()),
                                evidence: Some(Ev::Evidence(
                                    A::ProjectAggregateCompositionResultFact(fact.clone()),
                                )),
                                references: aggregation::composition_references(ast, fact)
                                    .iter()
                                    .map(|e| Ident::Node(e.raw()))
                                    .collect(),
                            });
                        }
                    } else {
                        let selected: Vec<(Option<Ev>, Vec<Ident>)> = match &authority {
                            Rows::ProjectSQLRowAuthority(r) => r
                                .selected_evidence
                                .iter()
                                .zip(&r.selected_references)
                                .map(|(e, refs)| {
                                    use crate::py::ProjectModuleSelectExpressionFactOrProjectNoJoinScalarExpressionEtc5a9c26 as E;
                                    let e = e.as_ref().map(|e| match e {
                                        E::ProjectModuleSelectExpressionFact(x) => Ev::ProjectSQLOrdinaryEvidence(O::ProjectModuleSelectExpressionFact(x.clone())),
                                        E::ProjectNoJoinScalarExpression(x) => Ev::ProjectSQLOrdinaryEvidence(O::ProjectNoJoinScalarExpression(x.clone())),
                                        E::ProjectModuleNestedCarryFact(x) => Ev::ProjectModuleNestedCarryFact(x.clone()),
                                    });
                                    (e, shared(refs))
                                })
                                .collect(),
                            Rows::ProjectSQLJoinedRowAuthority(r) => r
                                .selected_evidence
                                .iter()
                                .zip(&r.selected_references)
                                .map(|(e, refs)| {
                                    use crate::py::ProjectConcreteJoinedNamespaceExpressionOrProjectModuleNestedCarryFactEtc5bca2f as E;
                                    let e = e.as_ref().map(|e| match e {
                                        E::ProjectConcreteJoinedNamespaceExpression(x) => Ev::ProjectConcreteJoinedNamespaceExpression(x.clone()),
                                        E::ProjectModuleNestedCarryFact(x) => Ev::ProjectModuleNestedCarryFact(x.clone()),
                                    });
                                    (e, refs.iter().map(joined_reference).collect())
                                })
                                .collect(),
                        };
                        for (i, (fact, (evidence, references))) in
                            selections.iter().zip(selected).enumerate()
                        {
                            if matches!(
                                ast.get(fact.item).expression,
                                Expr::WindowExpr(_) | Expr::CollectRelationExpr(_)
                            ) {
                                continue;
                            }
                            specs.push(_RowSiteSpec {
                                role: Role::Select,
                                ordinal: i as i64,
                                occurrence: Some(fact.item.raw()),
                                evidence,
                                references,
                            });
                        }
                    }
                    for (i, item, evidence) in results::projected_keys(ast, entry, &orderings)? {
                        let (evidence, references) = match evidence {
                            results::KeyEvidence::Row(evidence, references) => {
                                (evidence, shared(&references))
                            }
                            results::KeyEvidence::Joined(evidence) => (
                                Ev::ProjectConcreteJoinedNamespaceExpression(evidence.clone()),
                                evidence
                                    .resolutions
                                    .iter()
                                    .map(joined_resolution_ident)
                                    .collect(),
                            ),
                        };
                        specs.push(_RowSiteSpec {
                            role: Role::Order,
                            ordinal: i as i64,
                            occurrence: Some(item.item.raw()),
                            evidence: Some(evidence),
                            references,
                        });
                    }
                }
            }
            let mut local_sites: Vec<S> = Vec::new();
            for spec in &specs {
                let site = at(&plan.expression_sites, site_position)?.clone();
                site_position += 1;
                if !_row_site(
                    ast,
                    &site,
                    entry,
                    &authority,
                    block,
                    spec,
                    &expected_bindings,
                )? {
                    return structure();
                }
                if let S::ProjectSQLQualifySite(q) = &site
                    && q.aggregate.as_ref().map(id) != aggregate_stage.map(|a| id(&a.authority))
                {
                    return structure();
                }
                site_specs.push((site.clone(), _SiteInputs::Stage(incoming.to_vec())));
                local_sites.push(site);
            }
            match kind {
                Stage::Projection => {
                    if !_same(
                        &block.exports,
                        &definition
                            .exports
                            .iter()
                            .map(|p| p.r#ref.clone())
                            .collect::<Vec<_>>(),
                    ) {
                        return ports_and_projections();
                    }
                    for site in &local_sites {
                        // A projected ORDER BY key is the source of its hidden port.
                        let key = site_occurrence(site);
                        if ast.kind(key) == NodeKind::OrderItem {
                            root_by_site
                                .insert(site.r#ref().clone(), key_sources.get(&key).cloned());
                            continue;
                        }
                        let i = match site {
                            S::ProjectSQLExpressionSite(s) => s.ordinal,
                            S::ProjectSQLJoinedSite(s) => s.ordinal,
                            S::ProjectSQLMatchSite(s) => s.ordinal,
                            S::ProjectSQLAggregateSite(s) => s.ordinal,
                            S::ProjectSQLQualifySite(s) => s.ordinal,
                        };
                        let export = py_index(&definition.exports, i)?;
                        let projection = at(&plan.projections, projection_position)?;
                        projection_position += 1;
                        root_by_site
                            .insert(site.r#ref().clone(), Some(projection.expression.clone()));
                        let mut direct = None;
                        if let S::ProjectSQLExpressionSite(s) = site
                            && s.references.len() == 1
                        {
                            let occurrence = union_raw!(&s.occurrence; crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem { LetBinding, WhereClause, SelectItem, OrderItem });
                            let expression = child_node(ast, occurrence, "expression")?;
                            if matches!(
                                ast.kind(expression),
                                NodeKind::NameExpr | NodeKind::DottedNameExpr
                            ) {
                                direct = s.references[0]
                                    .input_field
                                    .as_ref()
                                    .and_then(|f| original.get(&id(f)).copied());
                            }
                        }
                        let semantic = py_index(selections, i)?;
                        let field = match entry {
                            ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => {
                                Some(py_index(&e.semantic_entry.fields, i)?.field.clone())
                            }
                            _ => semantic.field.clone(),
                        };
                        let projection_site = union_id!(&projection.site; crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 {
                            ProjectSQLExpressionSite, ProjectSQLJoinedSite, ProjectSQLAggregateSite,
                        });
                        if projection_site != site_id(site)
                            || !Arc::ptr_eq(&projection.block, &block.r#ref)
                            || projection.input_use.as_ref().map(id)
                                != input_use.map(|u| id(&u.r#ref))
                            || !Arc::ptr_eq(&projection.export, &export.r#ref)
                            || !Arc::ptr_eq(&projection.semantic, semantic)
                            || !field.is_some_and(|f| Arc::ptr_eq(&f, &export.field.evidence))
                            || projection.input_port.as_ref().map(id)
                                != direct.map(|d| id(&d.r#ref))
                            || !same_option(
                                &projection.source_port,
                                &direct.and_then(|d| d.producer_port.clone()),
                            )
                        {
                            return ports_and_projections();
                        }
                        let symbol = match direct {
                            None => None,
                            Some(d) => {
                                Some(id(*binding_symbols.get(&d.r#ref).ok_or_else(key_error)?))
                            }
                        };
                        if projection.symbol.as_ref().map(id) != symbol {
                            return ports_and_projections();
                        }
                    }
                }
                Stage::Aggregate => {
                    let stage = aggregate_stage.ok_or_else(|| Raised::new("AssertionError", ""))?;
                    let outgoing = window_of(&plan.stage_ports, port_position, stage.results.len());
                    port_position += stage.results.len();
                    if !_same(&block.exports, &stage.results)
                        || !_same(
                            &outgoing.iter().map(|p| p.r#ref.clone()).collect::<Vec<_>>(),
                            &stage.results,
                        )
                    {
                        return ports_and_projections();
                    }
                    for site in &local_sites {
                        let occurrence = site_occurrence(site);
                        let site_evidence = scalar_evidence_id(&site.evidence());
                        let matches: Vec<_> = plan
                            .aggregates
                            .iter()
                            .filter(|a| {
                                let item = match &a.source {
                                    Aggregate::ProjectAggregateExpressionAnalysis(x) => x.item,
                                    Aggregate::ProjectJoinedAggregateOccurrence(x) => x.item,
                                };
                                Arc::ptr_eq(&a.aggregation, &stage.r#ref)
                                    && item.raw() == occurrence
                                    && argument_scalar_evidence(&a.source)
                                        .is_some_and(|e| scalar_evidence_id(&e) == site_evidence)
                            })
                            .collect();
                        let [value] = matches.as_slice() else {
                            return structure();
                        };
                        let children: Vec<Ref> = value
                            .arguments
                            .iter()
                            .chain(&value.order_by)
                            .cloned()
                            .collect();
                        let Some(evidence) = argument_scalar_evidence(&value.source) else {
                            return structure();
                        };
                        let call = aggregation::aggregate_call(ast, &value.source);
                        let authored_children: Vec<Expr> =
                            aggregation::arguments(ast, &value.source)?
                                .into_iter()
                                .chain(
                                    ast.get(call)
                                        .aggregate_order_by
                                        .iter()
                                        .map(|i| ast.get(*i).expression),
                                )
                                .collect();
                        let S::ProjectSQLAggregateSite(aggregate_site) = site else {
                            return Err(Raised::new("AttributeError", "expression"));
                        };
                        let mut positions = Vec::new();
                        for (position, expression) in authored_children.iter().enumerate() {
                            if _aggregate_child(ast, call, *expression, &evidence)?.raw()
                                == aggregate_site.expression.raw()
                            {
                                positions.push(position);
                            }
                        }
                        if positions.len() != 1
                            || children.len() != authored_children.len()
                            || positions[0] >= children.len()
                        {
                            return structure();
                        }
                        root_by_site
                            .insert(site.r#ref().clone(), Some(children[positions[0]].clone()));
                    }
                    carries = outgoing
                        .iter()
                        .map(|p| {
                            (
                                p.r#ref.clone(),
                                stage_key_ident(&p.key),
                                type_evidence_id(&p.type_evidence),
                            )
                        })
                        .collect();
                }
                _ => {
                    let first = window_of(&plan.stage_ports, port_position, incoming.len());
                    port_position += incoming.len();
                    if first.len() != incoming.len() {
                        return ports_and_projections();
                    }
                    for (port, previous) in first.iter().zip(incoming) {
                        if !Arc::ptr_eq(&port.block, &block.r#ref)
                            || port.kind != ProjectSQLStagePortKind::Export
                            || stage_key_ident(&port.key) != stage_key_ident(&previous.key)
                            || !Arc::ptr_eq(&port.source, &previous.r#ref)
                            || type_evidence_id(&port.type_evidence)
                                != type_evidence_id(&previous.type_evidence)
                        {
                            return ports_and_projections();
                        }
                    }
                    let mut outgoing: Vec<&Arc<row::ProjectSQLStagePort>> = first.iter().collect();
                    if kind == Stage::Let {
                        let value = at(&plan.let_values, let_position)?;
                        let_position += 1;
                        let port = at(&plan.stage_ports, port_position)?;
                        port_position += 1;
                        let site = at(&local_sites, 0)?;
                        root_by_site.insert(site.r#ref().clone(), Some(value.expression.clone()));
                        let expected_key = match site {
                            S::ProjectSQLJoinedSite(s) => match &s.evidence {
                                crate::py::ProjectJoinedLetValueOrProjectConcreteJoinedNamespaceExpressionEtcf43155::ProjectJoinedLetValue(v) => Ident::Shared(id(&v.occurrence)),
                                _ => Ident::Node(site_occurrence(site)),
                            },
                            _ => Ident::Node(site_occurrence(site)),
                        };
                        let value_site = union_id!(&value.site; crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite {
                            ProjectSQLExpressionSite, ProjectSQLJoinedSite,
                        });
                        let let_type = match &authority {
                            Rows::ProjectSQLRowAuthority(r) => {
                                py_index(&r.lets, local_position as i64)?
                                    .value_type
                                    .as_ref()
                                    .map(id)
                            }
                            Rows::ProjectSQLJoinedRowAuthority(r) => {
                                Some(id(&py_index(&r.lets, local_position as i64)?.value_type))
                            }
                        };
                        if value_site != site_id(site)
                            || !Arc::ptr_eq(&value.port, &port.r#ref)
                            || !Arc::ptr_eq(&port.block, &block.r#ref)
                            || port.kind != ProjectSQLStagePortKind::Export
                            || stage_key_ident(&port.key) != expected_key
                            || !Arc::ptr_eq(&port.source, &value.expression)
                            || Some(type_evidence_id(&port.type_evidence)) != let_type
                        {
                            return ports_and_projections();
                        }
                        outgoing.push(port);
                    } else if kind == Stage::Window {
                        let local_windows: Vec<_> = plan
                            .windows
                            .iter()
                            .filter(|w| Arc::ptr_eq(&w.block, &block.r#ref))
                            .collect();
                        let results =
                            window_of(&plan.stage_ports, port_position, local_windows.len());
                        port_position += local_windows.len();
                        if !_same(
                            &results.iter().map(|p| p.r#ref.clone()).collect::<Vec<_>>(),
                            &local_windows
                                .iter()
                                .map(|w| w.result.clone())
                                .collect::<Vec<_>>(),
                        ) {
                            return structure();
                        }
                        outgoing.extend(results);
                    } else {
                        let item = at(&plan.filters, filter_position)?;
                        filter_position += 1;
                        let site = at(&local_sites, 0)?;
                        root_by_site.insert(site.r#ref().clone(), Some(item.predicate.clone()));
                        let filter_site = union_id!(&item.site; crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 {
                            ProjectSQLExpressionSite, ProjectSQLJoinedSite, ProjectSQLAggregateSite,
                            ProjectSQLQualifySite,
                        });
                        if filter_site != site_id(site) {
                            return structure();
                        }
                        let expected_effects = match (&window_view, &aggregate) {
                            (Some(view), _) if kind == Stage::Qualify && view.qualify.is_some() => {
                                windows::qualify_effects(view.qualify.as_ref().expect("checked"))?
                            }
                            (_, Some(aggregate)) if kind == Stage::Satisfying => {
                                aggregation::satisfying_effects(aggregate)
                            }
                            _ => pietto_project_core::_project::project_joined_row_filter::_SQL_ROW_RETENTION_EFFECTS.clone(),
                        };
                        // shortcut: Python compares the effects tuple by identity; Rust copies the
                        // list, so its members are compared by identity instead.
                        if !_same(&item.retention_effects, &expected_effects) {
                            return structure();
                        }
                        let predicate = *expressions.get(&item.predicate).ok_or_else(key_error)?;
                        if predicate.value_type().kind != ValueTypeKind::Known
                            || predicate.value_type().resolved_type.name != "Bool"
                        {
                            return structure();
                        }
                    }
                    if !_same(
                        &block.exports,
                        &outgoing.iter().map(|p| p.r#ref.clone()).collect::<Vec<_>>(),
                    ) {
                        return ports_and_projections();
                    }
                    carries = outgoing
                        .iter()
                        .map(|p| {
                            (
                                p.r#ref.clone(),
                                stage_key_ident(&p.key),
                                type_evidence_id(&p.type_evidence),
                            )
                        })
                        .collect();
                }
            }
            predecessor = block.r#ref.clone();
        }
    }
    if (
        block_position,
        site_position,
        port_position,
        let_position,
        filter_position,
        projection_position,
    ) != (
        plan.blocks.len(),
        plan.expression_sites.len(),
        plan.stage_ports.len(),
        plan.let_values.len(),
        plan.filters.len(),
        plan.projections.len(),
    ) {
        return structure();
    }
    if !_row_expressions(ast, plan, &site_specs, &root_by_site, &symbols)? {
        return ports_and_projections();
    }
    if !_row_symbols(ast, plan)? {
        return Ok(vec![Issue::Symbols]);
    }
    _row_origins_and_demands(ast, plan)
}

/// py: `_project/project_sql_plan_verification.py:2837`
/// An existence read is a non-NULL Bool; a three-valued membership read is a
/// NULLABLE Bool; a scalar read is its read column's type made NULLABLE, since a
/// read of no row is NULL.
pub fn _block_read_type(
    ast: &Ast,
    value: &crate::_project::project_sql_plan_expressions::ProjectSQLExpression,
    edge: &pietto_qbir::_project::project_query_block_ir::ProjectIRExpressionBlockUse,
) -> Result<Option<Arc<pietto_semantic::semantic::model::ValueType>>, Raised> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
    use pietto_semantic::semantic::model::EffectiveNullability as N;
    let bool_read = |value_type: &Arc<pietto_semantic::semantic::model::ValueType>, nullability| {
        (value_type.resolved_type.name == "Bool" && value_type.nullability == nullability)
            .then(|| value_type.clone())
    };
    Ok(match value {
        X::ProjectSQLRelationExists(v) => {
            if edge.column.is_some() {
                None
            } else {
                bool_read(&v.value_type, N::NonNull)
            }
        }
        X::ProjectSQLRelationMembership(v) => bool_read(&v.value_type, N::Nullable),
        X::ProjectSQLRelationScalar(v) => {
            let (Some(column), Some(output)) = (edge.column, &edge.output) else {
                return Ok(None);
            };
            let fields = output.field_evidence();
            let column = py_index(&fields, column)?;
            if column.name != ast.get(v.expression).column_name {
                return Ok(None);
            }
            Some(project_row_field_to_semantic_value_type(
                column,
                pietto_project_core::_project::model::ProjectRowFieldNullability::Nullable,
                false,
            ))
        }
        // `value.expression.column_name` on any other read.
        _ => return Err(Raised::new("AttributeError", "column_name")),
    })
}

/// py: `_project/project_sql_plan_verification.py:2866`
/// One capture record per imaged capture of the statement, in IR order.
pub fn _capture_inventory(plan: &ProjectSQLPlan) -> bool {
    let root = plan.scope.analysis_bundle.root();
    let owners: std::collections::HashMap<usize, &Arc<ProjectSQLPlanRef>> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (id(&entry_owner(&d.entry)), &d.r#ref))
        .collect();
    let expected: Vec<_> = root
        .capture_uses
        .iter()
        .filter(|e| {
            owners.contains_key(&id(&e.capture.inner)) && owners.contains_key(&id(&e.capture.outer))
        })
        .collect();
    plan.captures.len() == expected.len()
        && plan.captures.iter().zip(expected).all(|(capture, edge)| {
            Arc::ptr_eq(&capture.edge, edge)
                && Arc::ptr_eq(&capture.inner, owners[&id(&edge.capture.inner)])
                && Arc::ptr_eq(&capture.outer, owners[&id(&edge.capture.outer)])
                && capture.ports.len() == edge.fields.len()
        })
}

/// py: `_project/project_sql_plan_verification.py:2885`
/// The read site's own image of one capture's outer row ports.
pub fn _capture_ports(
    ast: &Ast,
    edge: &ProjectIRCaptureUse,
    incoming: &[Arc<crate::_project::project_sql_plan_expressions::ProjectSQLStagePort>],
) -> Result<Option<Vec<Arc<ProjectSQLPlanRef>>>, Raised> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLStagePortKind;
    use crate::py::ProjectRowFieldOrLetBindingEtc4210bf as Key;
    // `getattr(port.key, "name" | "position" | "evidence", None)`.
    let name = |key: &Key| match key {
        Key::ProjectRowField(f) => Some(f.name.clone()),
        Key::LetBinding(b) => Some(ast.get(*b).name.clone()),
        _ => None,
    };
    let environment = |key: &Key| match key {
        Key::ProjectScalarEnvironmentField(f) => Some((f.position, id(&f.evidence))),
        _ => None,
    };
    let fields = edge.checkpoint.output.field_evidence();
    let mut result = Vec::new();
    for &position in &edge.fields {
        let port = if edge.checkpoint.stage == ProjectIRCaptureStage::Input {
            let Some(port) = usize::try_from(position).ok().and_then(|i| incoming.get(i)) else {
                return Ok(None);
            };
            if name(&port.key).as_ref() != Some(&py_index(&fields, position)?.name) {
                return Ok(None);
            }
            port
        } else {
            let evidence = id(py_index(&fields, position)?);
            let mut matches = incoming
                .iter()
                .filter(|item| environment(&item.key) == Some((position, evidence)));
            match (matches.next(), matches.next()) {
                (Some(port), None) => port,
                _ => return Ok(None),
            }
        };
        if port.kind != ProjectSQLStagePortKind::Input {
            return Ok(None);
        }
        result.push(port.r#ref.clone());
    }
    Ok(Some(result))
}

/// py: `_project/project_sql_plan_verification.py:2912`
pub fn _row_expressions(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    site_specs: &[(
        crate::_project::project_sql_plan_expressions::ProjectSQLSite,
        _SiteInputs,
    )],
    root_by_site: &std::collections::HashMap<
        Arc<ProjectSQLPlanRef>,
        Option<Arc<ProjectSQLPlanRef>>,
    >,
    symbols: &std::collections::HashMap<
        Arc<ProjectSQLPlanRef>,
        Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>,
    >,
) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan::{
        _callable_symbol, _normalized_scalar_expression, existence_values, expression_types,
        listed_reads,
    };
    use crate::_project::project_sql_plan_aggregation as aggregation;
    use crate::_project::project_sql_plan_aggregation::{Evidence as A, Reference as R};
    use crate::_project::project_sql_plan_expressions as row;
    use crate::_project::project_sql_plan_expressions::{
        ProjectSQLExpression as X, ProjectSQLExpressionRole as Role,
        ProjectSQLOrdinaryEvidence as O, ProjectSQLScalarEvidence as E, ProjectSQLSite as S,
    };
    use crate::_project::project_sql_plan_windows as windows;
    use crate::_project::project_sql_plan_windows::Reference as W;
    use pietto_project_core::_project::module_semantic_fact_preservation::{
        ProjectModuleCandidateBucketStatus as Status, ProjectModuleFactOccurrenceRole as FactRole,
        ProjectModuleOrderReferenceRole as OrderRole, ProjectModuleWhereReferenceRole as WhereRole,
    };
    use pietto_project_core::_project::project_join_conditions::ProjectJoinReferenceState;
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as N;
    use pietto_project_core::_project::project_scalar_references::_name_expr;
    use pietto_project_core::py::Role as ReferenceRole;
    use pietto_semantic::semantic::model::EffectiveNullability;
    use std::collections::{HashMap, HashSet};
    let key_error = || Raised::new("KeyError", "");
    // `roles[site.role]`.
    let roles = |role: Role| -> Result<ReferenceRole, Raised> {
        Ok(match role {
            Role::Let => ReferenceRole::ProjectModuleFactOccurrenceRole(FactRole::LetValue),
            Role::Select => ReferenceRole::ProjectModuleFactOccurrenceRole(FactRole::SelectValue),
            Role::Where => ReferenceRole::ProjectModuleWhereReferenceRole(WhereRole::WhereValue),
            Role::Order => ReferenceRole::ProjectModuleOrderReferenceRole(OrderRole::OrderValue),
            _ => return Err(key_error()),
        })
    };
    let consumer_of = |owner: &Arc<ProjectDeclarationOccurrence>| {
        plan.bindings
            .definitions
            .iter()
            .filter(|d| Arc::ptr_eq(&entry_owner(&d.entry), owner))
            .map(|d| d.r#ref.clone())
            .collect::<Vec<_>>()
    };

    let mut position = 0usize;
    let mut operand_position = 0usize;
    let mut read_uses: Vec<Arc<crate::_project::project_sql_plan::ProjectSQLExpressionBlockUse>> =
        Vec::new();
    let mut read_captures: Vec<Arc<ProjectSQLCapture>> = Vec::new();
    // All aggregates of one selection use the same reference ordinals, even when
    // only one argument expands a relationship. Require its exact parent record.
    let mut selections = HashMap::new();
    for (site, _) in site_specs {
        if let S::ProjectSQLAggregateSite(site) = site
            && let A::ProjectAggregateExpressionAnalysis(analysis) = &site.evidence
            && let Some(predicate) = &analysis.predicate_expression
            && ast.get(analysis.item).expression != Expr::CallExpr(analysis.call(ast))
        {
            let Some(parent) = &predicate.parent else {
                return Ok(false);
            };
            if !Arc::ptr_eq(&parent.owner, &site.owner)
                || parent.context != analysis.item.raw()
                || parent.authored != ast.get(analysis.item).expression
                || selections
                    .insert((id(&site.owner), analysis.item), parent)
                    .is_some_and(|prior| !Arc::ptr_eq(prior, parent))
            {
                return Ok(false);
            }
        }
    }
    for (site, incoming) in site_specs {
        let aggregate_site = match site {
            S::ProjectSQLAggregateSite(s) => Some(s),
            _ => None,
        };
        let qualify_site = match site {
            S::ProjectSQLQualifySite(s) => Some(s),
            _ => None,
        };
        let result_site =
            aggregate_site.is_some_and(|s| matches!(s.role, Role::Satisfying | Role::Select));
        let evidence = site.evidence();
        let site_references: Vec<SiteRef> = match site {
            S::ProjectSQLExpressionSite(s) => s
                .references
                .iter()
                .map(|r| SiteRef::Row(R::ProjectModuleExpressionReferenceFact(r.clone())))
                .collect(),
            S::ProjectSQLJoinedSite(s) => s
                .references
                .iter()
                .map(|r| SiteRef::Row(row::joined_reference(r)))
                .collect(),
            S::ProjectSQLMatchSite(s) => s.references.iter().cloned().map(SiteRef::Match).collect(),
            S::ProjectSQLAggregateSite(s) => aggregation::site_references(ast, s)?
                .into_iter()
                .map(SiteRef::Row)
                .collect(),
            S::ProjectSQLQualifySite(s) => {
                s.references.iter().cloned().map(SiteRef::Window).collect()
            }
        };
        let expansions = match aggregate_site {
            Some(s) => aggregation::site_expansions(ast, s)?,
            None => indexmap::IndexMap::new(),
        };
        let atomic: HashSet<NodeId> = if result_site || qualify_site.is_some() {
            site_references
                .iter()
                .map(|r| r.expression(ast).map(|e| e.raw()))
                .collect::<Result<_, _>>()?
        } else {
            HashSet::new()
        };
        let reference_type = if qualify_site.is_some() {
            "ProjectSQLWindowReference"
        } else if result_site {
            "ProjectSQLResultReference"
        } else if matches!(site, S::ProjectSQLMatchSite(_)) {
            "ProjectSQLMatchReference"
        } else if matches!(site, S::ProjectSQLJoinedSite(_))
            || (aggregate_site.is_some()
                && matches!(
                    &evidence,
                    E::Evidence(A::ProjectConcreteJoinedNamespaceExpression(_))
                ))
        {
            "ProjectSQLJoinedReference"
        } else {
            "ProjectSQLReference"
        };
        let call_type = if aggregate_site.is_some_and(|s| s.role == Role::AggregateArgument) {
            "ProjectSQLAggregateArgumentCall"
        } else {
            "ProjectSQLScalarCall"
        };
        // Traverse actual source independently of the expression allocator.
        let source_expression = match site {
            S::ProjectSQLAggregateSite(s) => Some(s.expression),
            S::ProjectSQLMatchSite(s) => s.evidence.expression,
            _ => Some(match &evidence {
                E::ProjectSQLOrdinaryEvidence(O::ProjectNoJoinScalarExpression(v)) => {
                    v.normalized_expression(ast)
                }
                E::ProjectConcreteJoinedNamespaceExpression(v) => v.normalized_expression(),
                E::ProjectJoinedLetValue(v) => v.normalized_expression(),
                E::ProjectSQLOrdinaryEvidence(O::ProjectModuleLetBindingFact(f)) => *f
                    .scope_facts
                    .binding_expressions
                    .get(&ast.get(f.binding).name)
                    .ok_or_else(key_error)?,
                _ => occurrence_expression(ast, site)?,
            }),
        };
        // A list operation (S06) reads a collected field of its own row; its
        // body and test are its children, over its element.
        let module_facts = match site {
            S::ProjectSQLExpressionSite(s) => s.references.clone(),
            S::ProjectSQLAggregateSite(s) => s
                .references
                .iter()
                .filter_map(|r| match r {
                    R::ProjectModuleExpressionReferenceFact(f) => Some(f.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        let listed = listed_reads(&module_facts);
        let nested = |read: Expr| listed.contains(&read.raw());
        let Some(source_expression) = source_expression else {
            return Ok(false);
        };
        let mut pending = vec![source_expression];
        let mut nodes: Vec<Expr> = Vec::new();
        let mut seen_expanded = HashSet::new();
        let mut lists: HashMap<NodeId, (String, Expr, Option<Expr>, Option<Expr>)> = HashMap::new();
        while let Some(mut node) = pending.pop() {
            if !expansions.is_empty() {
                node = *expansions.get(&node).unwrap_or(&node);
                if !seen_expanded.insert(node.raw()) {
                    continue;
                }
            }
            if !_KNOWN_EXPRESSIONS.contains(&node.kind())
                && !matches!(node, Expr::ParameterRefExpr(_))
            {
                return Ok(false);
            }
            nodes.push(node);
            let is_atomic = atomic.contains(&node.raw());
            let parts = if is_atomic {
                None
            } else {
                row::list_parts(ast, node, &nested)
            };
            let children: Vec<Expr> = if let Some(parts) = parts {
                let children = [parts.2, parts.3].into_iter().flatten().collect();
                lists.insert(node.raw(), parts);
                children
            } else if is_atomic {
                Vec::new()
            } else {
                match node {
                    Expr::AnyExpr(id) => vec![ast.get(id).predicate],
                    Expr::BinaryExpr(id) => vec![ast.get(id).left, ast.get(id).right],
                    Expr::ComparisonExpr(id) => vec![ast.get(id).left, ast.get(id).right],
                    Expr::CallExpr(id) => ast.get(id).arguments.clone(),
                    Expr::UnaryExpr(id) => vec![ast.get(id).operand],
                    Expr::IsNullExpr(id) => vec![ast.get(id).value],
                    Expr::BetweenExpr(id) => {
                        let n = ast.get(id);
                        vec![n.value, n.lower, n.upper]
                    }
                    Expr::ConditionalExpr(id) => {
                        let n = ast.get(id);
                        vec![n.when_true, n.condition, n.when_false]
                    }
                    Expr::MembershipExpr(id) => {
                        let n = ast.get(id);
                        std::iter::once(n.value)
                            .chain(n.options.iter().copied())
                            .collect()
                    }
                    Expr::CastExpr(id) => vec![ast.get(id).value],
                    Expr::RelationMembershipExpr(id) => vec![ast.get(id).value],
                    Expr::LiteralExpr(_)
                    | Expr::NameExpr(_)
                    | Expr::DottedNameExpr(_)
                    | Expr::RelationExistsExpr(_)
                    | Expr::RelationScalarExpr(_)
                    | Expr::CapturedFieldExpr(_)
                    | Expr::ParameterRefExpr(_) => Vec::new(),
                    _ => return Ok(false),
                }
            };
            pending.extend(children.into_iter().rev());
        }
        let values = window_of(&plan.expressions, position, nodes.len());
        position += nodes.len();
        if values.len() != nodes.len()
            || !root_by_site
                .get(site.r#ref())
                .ok_or_else(key_error)?
                .as_ref()
                .is_some_and(|root| Arc::ptr_eq(root, values[0].r#ref()))
        {
            return Ok(false);
        }
        let let_type = match &evidence {
            E::ProjectSQLOrdinaryEvidence(O::ProjectModuleLetBindingFact(f)) => {
                Some(f.value_type.as_ref())
            }
            E::ProjectJoinedLetValue(v) => Some(Some(&v.value_type)),
            _ => None,
        };
        if let Some(expected) = let_type
            && !expected.is_some_and(|t| Arc::ptr_eq(t, values[0].value_type()))
        {
            return Ok(false);
        }
        let mut local: HashMap<NodeId, &X> = HashMap::new();
        for (node, value) in nodes.iter().zip(values) {
            local.insert(node.raw(), value);
        }
        if local.len() != nodes.len() {
            return Ok(false);
        }
        for (alias, expanded) in &expansions {
            let value = *local.get(&expanded.raw()).ok_or_else(key_error)?;
            local.insert(alias.raw(), value);
        }
        let local_ref = |node: Expr| {
            local
                .get(&node.raw())
                .map(|v| v.r#ref().clone())
                .ok_or_else(key_error)
        };
        let typed = match aggregate_site {
            Some(s) => aggregation::site_types(ast, s),
            None => expression_types(ast, &evidence)?,
        };
        let checked_values: indexmap::IndexMap<NodeId, _> = existence_values(&evidence)
            .into_iter()
            .map(|item| (item.expression.raw(), item))
            .collect();
        let checked_references: HashMap<NodeId, _> = checked_values
            .values()
            .flat_map(|item| item.references.iter())
            .map(|r| (_name_expr(&r.expression).raw(), r.clone()))
            .collect();
        let checked_bindings: HashMap<usize, _> = checked_values
            .values()
            .map(|item| (id(&item.input.binding), item.clone()))
            .collect();
        let mut references = site_references.iter();
        // `environment = {id(port.key): port for port in incoming}`: a later port of the same
        // key replaces an earlier one.
        let environment: Vec<(Ident, &Arc<ProjectSQLPlanRef>)> = match incoming {
            _SiteInputs::Stage(ports) => ports
                .iter()
                .map(|p| (stage_key_ident(&p.key), &p.r#ref))
                .collect(),
            _SiteInputs::Join(ports) => ports
                .iter()
                .map(|p| {
                    (
                        Ident::Shared(union_id!(&p.key; crate::py::ProjectJoinConditionFieldOrProjectIROutputFieldOccurrenceEtcaab6cf {
                            ProjectJoinConditionField, ProjectIROutputFieldOccurrence,
                            ProjectIRJoinedRowField,
                        })),
                        &p.r#ref,
                    )
                })
                .collect(),
        };
        let port_of = |key: Option<Ident>| {
            key.and_then(|key| {
                environment
                    .iter()
                    .rev()
                    .find(|(k, _)| *k == key)
                    .map(|(_, r)| (*r).clone())
            })
        };
        let mut reference_position: i64 = 0;
        let mut elements: HashMap<NodeId, (Expr, String)> = HashMap::new();
        for owner in &nodes {
            let Some(parts) = lists.get(&owner.raw()) else {
                continue;
            };
            if parts.0 == "len" {
                continue;
            }
            // `owner.arguments[0].binding_name`: a sum or any operation's generator.
            let generator = pietto_semantic::semantic::aggregates::list_generator_of(ast, *owner)
                .ok_or_else(|| Raised::new("AttributeError", "binding_name"))?;
            let binding = &ast.get(generator).binding_name;
            for child in [parts.2, parts.3].into_iter().flatten() {
                for leaf in row::scalar_nodes(ast, child, &[], &|_| false)? {
                    if let Expr::DottedNameExpr(dotted) = leaf
                        && let [first, second] = ast.get(dotted).parts.as_slice()
                        && first == binding
                    {
                        elements.insert(leaf.raw(), (*owner, second.clone()));
                    }
                }
            }
        }
        for (&node, value) in nodes.iter().zip(values) {
            let raw = node.raw();
            let null_predicate = checked_values.values().any(|checked| {
                let predicate = checked.predicate(ast);
                predicate == node
                    && matches!(predicate, Expr::LiteralExpr(l) if matches!(ast.get(l).value, LiteralValue::None))
            });
            let expected = if lists.contains_key(&raw) {
                Some("ProjectSQLListOperation")
            } else if elements.contains_key(&raw) {
                Some("ProjectSQLElementReference")
            } else if checked_references.contains_key(&raw) {
                Some("ProjectSQLAnyReference")
            } else if atomic.contains(&raw) {
                Some(reference_type)
            } else {
                match node {
                    Expr::LiteralExpr(_) if matches!(value, X::ProjectSQLBoundLiteral(_)) => {
                        Some("ProjectSQLBoundLiteral")
                    }
                    Expr::LiteralExpr(_) => Some("ProjectSQLLiteral"),
                    Expr::ParameterRefExpr(_) => Some("ProjectSQLParameterRead"),
                    Expr::NameExpr(_) | Expr::DottedNameExpr(_) => Some(reference_type),
                    Expr::UnaryExpr(_) => Some("ProjectSQLUnary"),
                    Expr::BinaryExpr(_) => Some("ProjectSQLBinary"),
                    Expr::ComparisonExpr(_) => Some("ProjectSQLComparison"),
                    Expr::IsNullExpr(_) => Some("ProjectSQLIsNull"),
                    Expr::BetweenExpr(_) => Some("ProjectSQLBetween"),
                    Expr::ConditionalExpr(_) => Some("ProjectSQLConditional"),
                    Expr::MembershipExpr(_) => Some("ProjectSQLMembership"),
                    Expr::AnyExpr(_) => Some("ProjectSQLAny"),
                    Expr::RelationExistsExpr(_) => Some("ProjectSQLRelationExists"),
                    Expr::RelationScalarExpr(_) => Some("ProjectSQLRelationScalar"),
                    Expr::RelationMembershipExpr(_) => Some("ProjectSQLRelationMembership"),
                    Expr::CapturedFieldExpr(_) => Some("ProjectSQLCapturedField"),
                    Expr::CastExpr(_) => Some("ProjectSQLCast"),
                    Expr::CallExpr(_) => Some(call_type),
                    _ => None,
                }
            };
            let nested_carry = matches!(
                &evidence,
                E::ProjectModuleNestedCarryFact(f) if f.expression(ast) == node
            );
            if expected != Some(class_name(value))
                || value.site() != *site
                || value.expression() != node
                || !typed
                    .get(&node)
                    .is_some_and(|t| Arc::ptr_eq(value.value_type(), t))
                || (value.value_type().kind != ValueTypeKind::Known
                    && !null_predicate
                    && !nested_carry)
            {
                return Ok(false);
            }
            let children: Vec<Arc<ProjectSQLPlanRef>> = match value {
                X::ProjectSQLReference(_)
                | X::ProjectSQLJoinedReference(_)
                | X::ProjectSQLMatchReference(_)
                | X::ProjectSQLResultReference(_)
                | X::ProjectSQLWindowReference(_) => {
                    let Some(reference) = references.next() else {
                        return Ok(false);
                    };
                    if value_reference_ident(value) != Some(reference.ident())
                        || reference.expression(ast)? != node
                    {
                        return Ok(false);
                    }
                    if let Some(q) = qualify_site {
                        let expected = windows::qualifier_references(ast, &q.evidence)?;
                        if q.references.len() != expected.len()
                            || q.references.iter().zip(&expected).any(|(a, b)| {
                                window_reference_ident(a) != window_reference_ident(b)
                            })
                        {
                            return Ok(false);
                        }
                        let SiteRef::Window(window) = reference else {
                            return Ok(false);
                        };
                        let pool: Vec<usize> = match (window, &q.evidence) {
                            (
                                W::ProjectNoJoinHiddenWindowComputation(_)
                                | W::ProjectConcreteWindowComputation(_),
                                windows::Qualify::ProjectNoJoinQualify(v),
                            ) => v.hidden_attempts.iter().map(id).collect(),
                            (
                                W::ProjectNoJoinHiddenWindowComputation(_)
                                | W::ProjectConcreteWindowComputation(_),
                                windows::Qualify::ProjectConcreteJoinedQualify(v),
                            ) => v.hidden_computations.iter().map(id).collect(),
                            (_, windows::Qualify::ProjectNoJoinQualify(v)) => {
                                v.references.iter().map(id).collect()
                            }
                            (_, windows::Qualify::ProjectConcreteJoinedQualify(v)) => {
                                v.references.iter().map(id).collect()
                            }
                        };
                        if !pool
                            .iter()
                            .any(|&p| Ident::Shared(p) == window_reference_ident(window))
                        {
                            return Ok(false);
                        }
                    } else if let (true, Some(s)) = (result_site, aggregate_site) {
                        use crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 as Original;
                        let SiteRef::Row(reference) = reference else {
                            return Ok(false);
                        };
                        let original = &s.authority.source;
                        match reference {
                            R::Expression(expression) => {
                                if !aggregation::site_compositions(s).iter().any(|fact| {
                                    aggregation::composition_references(ast, fact)
                                        .contains(expression)
                                }) {
                                    return Ok(false);
                                }
                            }
                            R::ProjectJoinedSatisfyingOutputReference(r) => {
                                let Original::ProjectConcreteJoinedAggregation(o) = original else {
                                    return Ok(false);
                                };
                                if !o.stage_outputs.iter().any(|x| Arc::ptr_eq(&r.output, x)) {
                                    return Ok(false);
                                }
                            }
                            R::ProjectJoinedSatisfyingAggregateReference(r) => {
                                let Original::ProjectConcreteJoinedAggregation(o) = original else {
                                    return Ok(false);
                                };
                                if !o.aggregates.iter().any(|x| Arc::ptr_eq(&r.aggregate, x)) {
                                    return Ok(false);
                                }
                            }
                            R::ProjectRelationClauseDependencyFact(r) => {
                                if !_dependency_target_matches(original, r) {
                                    return Ok(false);
                                }
                            }
                            _ => return Ok(false),
                        }
                    } else if let (
                        Some(s),
                        E::Evidence(A::ProjectAggregateExpressionAnalysis(analysis)),
                    ) = (aggregate_site, &evidence)
                    {
                        let SiteRef::Row(R::ProjectModuleExpressionReferenceFact(reference)) =
                            reference
                        else {
                            return Ok(false);
                        };
                        let call = analysis.call(ast);
                        let authored: Vec<Expr> = aggregation::call_arguments(ast, call)
                            .into_iter()
                            .chain(
                                ast.get(call)
                                    .aggregate_order_by
                                    .iter()
                                    .map(|item| ast.get(*item).expression),
                            )
                            .collect();
                        let mut positions = Vec::new();
                        for (i, expression) in authored.iter().enumerate() {
                            if _normalized_scalar_expression(ast, *expression, &evidence)?
                                == s.expression
                            {
                                positions.push(i);
                            }
                        }
                        let [first] = positions.as_slice() else {
                            return Ok(false);
                        };
                        let mut dependency_base: i64 = 0;
                        for expression in &authored[..*first] {
                            let normalized =
                                _normalized_scalar_expression(ast, *expression, &evidence)?;
                            dependency_base += row::scalar_nodes(ast, normalized, &[], &|_| false)?
                                .iter()
                                .filter(|c| {
                                    matches!(c, Expr::NameExpr(_) | Expr::DottedNameExpr(_))
                                })
                                .count() as i64;
                        }
                        let item_expression = ast.get(analysis.item).expression;
                        if Expr::CallExpr(call) != item_expression {
                            let item_expression = selections
                                .get(&(id(&s.owner), analysis.item))
                                .map_or(item_expression, |record| record.expression);
                            let leaves = pietto_project_core::_project::row_expression_type_facts::scalar_field_reference_leaves(
                                ast,
                                item_expression,
                            );
                            let positions: Vec<usize> = leaves
                                .iter()
                                .enumerate()
                                .filter(|(_, leaf)| **leaf == reference.expression)
                                .map(|(i, _)| i)
                                .collect();
                            let [first] = positions.as_slice() else {
                                return Ok(false);
                            };
                            dependency_base = *first as i64 - reference_position;
                        }
                        let definition = union_raw!(&analysis.definition; pietto_project_core::py::TableDefOrQueryDef {
                            TableDef, QueryDef,
                        });
                        let occurrence = site_occurrence(site);
                        if !Arc::ptr_eq(&reference.owner, &s.owner)
                            || reference.role
                                != ReferenceRole::ProjectModuleFactOccurrenceRole(
                                    FactRole::SelectValue,
                                )
                            || !usize::try_from(reference.container_ordinal)
                                .ok()
                                .map(|i| {
                                    select_items_of(ast, definition)
                                        .map(|items| items.get(i).map(|item| item.raw()))
                                })
                                .transpose()?
                                .flatten()
                                .is_some_and(|item| item == occurrence)
                            || reference.dependency_ordinal != dependency_base + reference_position
                            || reference.status != Status::Concrete
                            || !reference.selected_output_candidates.is_empty()
                            || reference
                                .let_candidates
                                .iter()
                                .any(|b| !analysis.let_scope.bindings.contains(b))
                        {
                            return Ok(false);
                        }
                    } else if let S::ProjectSQLExpressionSite(s) = site {
                        let SiteRef::Row(R::ProjectModuleExpressionReferenceFact(reference)) =
                            reference
                        else {
                            return Ok(false);
                        };
                        if !Arc::ptr_eq(&reference.owner, &s.owner)
                            || reference.role != roles(s.role)?
                            || reference.container_ordinal != s.ordinal
                            || reference.dependency_ordinal != reference_position
                            || reference.status != Status::Concrete
                            || !reference.selected_output_candidates.is_empty()
                            || reference
                                .let_candidates
                                .iter()
                                .any(|b| !s.let_prefix.contains(b))
                        {
                            return Ok(false);
                        }
                    } else if let S::ProjectSQLMatchSite(s) = site {
                        let SiteRef::Match(reference) = reference else {
                            return Ok(false);
                        };
                        let Some(target) = &reference.target else {
                            return Ok(false);
                        };
                        if !Arc::ptr_eq(&reference.environment, &s.evidence.environment)
                            || reference.position != reference_position
                            || reference.state != ProjectJoinReferenceState::Resolved
                            || !(reference.candidates.len() == 1
                                && Arc::ptr_eq(&reference.candidates[0], target))
                            || !s
                                .evidence
                                .environment
                                .fields
                                .iter()
                                .any(|f| Arc::ptr_eq(f, target))
                            || !Arc::ptr_eq(value.value_type(), &target.value_type)
                        {
                            return Ok(false);
                        }
                    } else {
                        let SiteRef::Row(R::ProjectJoinedNamespaceReferenceResolution(resolution)) =
                            reference
                        else {
                            return Ok(false);
                        };
                        let namespace = match (site, &evidence) {
                            (
                                S::ProjectSQLAggregateSite(_),
                                E::Evidence(A::ProjectConcreteJoinedNamespaceExpression(e)),
                            ) => &e.namespace,
                            (S::ProjectSQLJoinedSite(s), _) => &s.namespace,
                            _ => return Ok(false),
                        };
                        let occurrence = match resolution {
                            N::ProjectJoinedLetReferenceResolution(r) => &r.reference,
                            N::ProjectScalarReferenceResolution(r) => &r.reference,
                        };
                        if !Arc::ptr_eq(
                            &occurrence.environment,
                            &namespace.binding_environment.scalar_environment,
                        ) {
                            return Ok(false);
                        }
                        let target_type = match resolution {
                            N::ProjectJoinedLetReferenceResolution(r) => {
                                if !Arc::ptr_eq(&r.namespace, namespace)
                                    || !namespace
                                        .let_values
                                        .iter()
                                        .any(|v| Arc::ptr_eq(v, &r.target))
                                {
                                    return Ok(false);
                                }
                                &r.target.value_type
                            }
                            N::ProjectScalarReferenceResolution(r) => {
                                let Some(target) = &r.target else {
                                    return Ok(false);
                                };
                                if r.status != Status::Concrete
                                    || !(r.candidates.len() == 1
                                        && Arc::ptr_eq(&r.candidates[0], target))
                                    || !namespace
                                        .visible_fields()
                                        .iter()
                                        .any(|f| Arc::ptr_eq(f, target))
                                {
                                    return Ok(false);
                                }
                                &target.value_type
                            }
                        };
                        if !Arc::ptr_eq(value.value_type(), target_type) {
                            return Ok(false);
                        }
                    }
                    let key = if let Some(q) = qualify_site {
                        let SiteRef::Window(window) = reference else {
                            return Err(Raised::new("AssertionError", ""));
                        };
                        Some(stage_key_ident(&windows::qualify_target(
                            ast,
                            &q.evidence,
                            window,
                            q.aggregate.as_deref(),
                        )?))
                    } else if let (true, Some(s)) = (result_site, aggregate_site) {
                        let SiteRef::Row(r) = reference else {
                            return Ok(false);
                        };
                        Some(result_key_ident(&aggregation::result_key(ast, s, r)?))
                    } else {
                        reference.key()?
                    };
                    let Some(port) = port_of(key) else {
                        return Ok(false);
                    };
                    let (Some(value_port), Some(symbol)) = (value.port(), value_symbol(value))
                    else {
                        return Ok(false);
                    };
                    if !Arc::ptr_eq(value_port, &port)
                        || !symbols.get(&port).is_some_and(|s| Arc::ptr_eq(s, symbol))
                        || !Arc::ptr_eq(&symbol.scope, site_block(site))
                    {
                        return Ok(false);
                    }
                    reference_position += 1;
                    Vec::new()
                }
                X::ProjectSQLListOperation(v) => {
                    // Its one row read is the collected field at its own input port.
                    let (operation, read, body, condition) =
                        lists.get(&raw).ok_or_else(key_error)?.clone();
                    let reference = references.next();
                    let key = match reference {
                        Some(r) => r.key()?,
                        None => None,
                    };
                    let port = port_of(key);
                    let (
                        S::ProjectSQLExpressionSite(s),
                        Some(SiteRef::Row(R::ProjectModuleExpressionReferenceFact(reference))),
                        Some(port),
                    ) = (site, reference, port)
                    else {
                        return Ok(false);
                    };
                    if _name_expr(&reference.expression) != read
                        || !Arc::ptr_eq(&v.reference, reference)
                        || !Arc::ptr_eq(&reference.owner, &s.owner)
                        || reference.role != roles(s.role)?
                        || reference.container_ordinal != s.ordinal
                        || reference.dependency_ordinal != reference_position
                        || reference.status != Status::Concrete
                        || !Arc::ptr_eq(&v.port, &port)
                        || !symbols
                            .get(&port)
                            .is_some_and(|x| Arc::ptr_eq(x, &v.symbol))
                        || !Arc::ptr_eq(&v.symbol.scope, &s.block)
                        || v.operation != operation
                        || !same_option(&v.body, &body.map(local_ref).transpose()?)
                        || !same_option(&v.condition, &condition.map(local_ref).transpose()?)
                    {
                        return Ok(false);
                    }
                    reference_position += 1;
                    [body, condition]
                        .into_iter()
                        .flatten()
                        .map(local_ref)
                        .collect::<Result<_, _>>()?
                }
                X::ProjectSQLElementReference(v) => {
                    let (owner, name) = elements.get(&raw).ok_or_else(key_error)?;
                    let parts = lists.get(&owner.raw()).ok_or_else(key_error)?;
                    let names: Vec<&String> = module_facts
                        .iter()
                        .find(|r| _name_expr(&r.expression) == parts.1 && r.input_field.is_some())
                        .and_then(|r| r.input_field.as_ref())
                        .and_then(|field| field.resolved_type.nested.as_ref())
                        .map(|n| {
                            n.element_fields
                                .iter()
                                .map(|item| &item.field.name)
                                .collect()
                        })
                        .unwrap_or_default();
                    if !Arc::ptr_eq(&v.operation, &local_ref(*owner)?)
                        || names.iter().filter(|n| **n == name).count() != 1
                        || Some(v.position)
                            != names.iter().position(|n| *n == name).map(|i| i as i64)
                    {
                        return Ok(false);
                    }
                    Vec::new()
                }
                X::ProjectSQLAny(v) => {
                    let uses: Vec<_> = plan
                        .bindings
                        .expression_block_uses
                        .iter()
                        .filter(|u| Arc::ptr_eq(&u.r#ref, &v.r#use))
                        .collect();
                    let Some(checked) = checked_values.get(&raw) else {
                        return Ok(false);
                    };
                    if !Arc::ptr_eq(&v.evidence, checked)
                        || !checked.diagnostics.is_empty()
                        || uses.len() != 1
                    {
                        return Ok(false);
                    }
                    let r#use = uses[0];
                    let consumers = consumer_of(site.owner());
                    let binding = &checked.input.binding;
                    if consumers.len() != 1
                        || !Arc::ptr_eq(&r#use.consumer, &consumers[0])
                        || r#use.expression(ast) != Expr::AnyExpr(binding.expression(ast))
                        || !binding
                            .target()
                            .is_some_and(|t| Arc::ptr_eq(&r#use.r#use().target, &t))
                    {
                        return Ok(false);
                    }
                    if !Arc::ptr_eq(&v.value_type, &checked.value_type)
                        || v.value_type.resolved_type.name != "Bool"
                        || v.value_type.nullability != EffectiveNullability::NonNull
                    {
                        return Ok(false);
                    }
                    let predicate = local_ref(checked.predicate(ast))?;
                    if !Arc::ptr_eq(&v.predicate, &predicate) {
                        return Ok(false);
                    }
                    read_uses.push(r#use.clone());
                    vec![predicate]
                }
                X::ProjectSQLAnyReference(v) => {
                    use pietto_project_core::py::ProjectAnyFieldOrProjectAnyLetValue as T;
                    use pietto_project_core::py::ProjectAnyRowBindingOrProjectRelationBindingOccurrenceEtc091b0c as B;
                    use pietto_project_core::py::ProjectJoinedLetValueOrProjectRelationLetScopeFacts as L;
                    let Some(checked) = checked_references.get(&raw) else {
                        return Ok(false);
                    };
                    let Some(target) = checked
                        .target()
                        .filter(|_| Arc::ptr_eq(&v.reference, checked))
                    else {
                        return Ok(false);
                    };
                    if let T::ProjectAnyField(field) = &target
                        && let B::ProjectAnyRowBinding(binding) = &field.binding
                    {
                        let uses: Vec<_> = plan
                            .bindings
                            .expression_block_uses
                            .iter()
                            .filter(|u| v.r#use.as_ref().is_some_and(|x| Arc::ptr_eq(&u.r#ref, x)))
                            .collect();
                        let Some(schema) = checked_bindings
                            .get(&id(binding))
                            .and_then(|scope| scope.input.schema.as_ref())
                        else {
                            return Ok(false);
                        };
                        if uses.len() != 1
                            || uses[0].expression(ast) != Expr::AnyExpr(binding.expression(ast))
                            || v.port.is_some()
                        {
                            return Ok(false);
                        }
                        let evidence = field.evidence();
                        let positions: Vec<usize> = schema
                            .fields
                            .values()
                            .enumerate()
                            .filter(|(_, f)| Arc::ptr_eq(f, &evidence))
                            .map(|(i, _)| i)
                            .collect();
                        if positions.len() != 1 || v.position != Some(positions[0] as i64) {
                            return Ok(false);
                        }
                    } else {
                        let key = match &target {
                            T::ProjectAnyField(field) => Ident::Shared(
                                union_id!(&field.source_field; pietto_project_core::py::ProjectRowFieldOrProjectJoinConditionFieldEtc1f7dc7 {
                                    ProjectRowField, ProjectJoinConditionField, ProjectScalarEnvironmentField,
                                }),
                            ),
                            T::ProjectAnyLetValue(value) => match &value.authority {
                                L::ProjectJoinedLetValue(joined) => {
                                    Ident::Shared(id(&joined.occurrence))
                                }
                                L::ProjectRelationLetScopeFacts(_) => {
                                    Ident::Node(value.binding.raw())
                                }
                            },
                        };
                        let Some(port) = port_of(Some(key)) else {
                            return Ok(false);
                        };
                        if !v.port.as_ref().is_some_and(|p| Arc::ptr_eq(p, &port))
                            || v.r#use.is_some()
                            || v.position.is_some()
                        {
                            return Ok(false);
                        }
                    }
                    Vec::new()
                }
                X::ProjectSQLAggregateArgumentCall(v) => {
                    let children: Vec<_> = ast
                        .get(v.expression)
                        .arguments
                        .iter()
                        .map(|a| local_ref(*a))
                        .collect::<Result<_, _>>()?;
                    if !_same(&v.arguments, &children)
                        || Some(&v.callee_symbol) != _callable_symbol(ast, v.expression).as_ref()
                    {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLScalarCall(v) => {
                    let children: Vec<_> = ast
                        .get(v.expression)
                        .arguments
                        .iter()
                        .map(|a| local_ref(*a))
                        .collect::<Result<_, _>>()?;
                    if v.arguments != children
                        || Some(&v.callee_symbol) != _callable_symbol(ast, v.expression).as_ref()
                    {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLLiteral(_) | X::ProjectSQLBoundLiteral(_) => Vec::new(),
                X::ProjectSQLParameterRead(v) => {
                    let read = ast.get(v.expression);
                    if !pietto_project_core::_project::query_parameters::reads_header(
                        site.owner(),
                        &plan.scope.selected_owner,
                    ) || !plan
                        .parameters
                        .get(read.ordinal as usize)
                        .is_some_and(|p| Arc::ptr_eq(&v.parameter, p))
                        || ast.get(v.parameter.declaration).name != read.name
                        || *v.value_type
                            != *query_parameter_value_type(
                                &read.type_name,
                                read.nullability,
                                read.decimal,
                            )
                        || *v.value_type != *v.parameter.value_type
                    {
                        return Ok(false);
                    }
                    Vec::new()
                }
                X::ProjectSQLUnary(v) => {
                    let children = vec![local_ref(ast.get(v.expression).operand)?];
                    if !Arc::ptr_eq(&v.operand, &children[0]) {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLBinary(v) => {
                    let n = ast.get(v.expression);
                    let children = vec![local_ref(n.left)?, local_ref(n.right)?];
                    if !Arc::ptr_eq(&v.left, &children[0]) || !Arc::ptr_eq(&v.right, &children[1]) {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLComparison(v) => {
                    let n = ast.get(v.expression);
                    let children = vec![local_ref(n.left)?, local_ref(n.right)?];
                    if !Arc::ptr_eq(&v.left, &children[0]) || !Arc::ptr_eq(&v.right, &children[1]) {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLIsNull(v) => {
                    let children = vec![local_ref(ast.get(v.expression).value)?];
                    if !Arc::ptr_eq(&v.value, &children[0]) {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLConditional(v) => {
                    let n = ast.get(v.expression);
                    let children = vec![
                        local_ref(n.when_true)?,
                        local_ref(n.condition)?,
                        local_ref(n.when_false)?,
                    ];
                    if !Arc::ptr_eq(&v.when_true, &children[0])
                        || !Arc::ptr_eq(&v.condition, &children[1])
                        || !Arc::ptr_eq(&v.when_false, &children[2])
                    {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLMembership(v) => {
                    let n = ast.get(v.expression);
                    let children: Vec<_> = std::iter::once(n.value)
                        .chain(n.options.iter().copied())
                        .map(local_ref)
                        .collect::<Result<_, _>>()?;
                    if !Arc::ptr_eq(&v.value, &children[0]) || v.options[..] != children[1..] {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLCast(v) => {
                    let children = vec![local_ref(ast.get(v.expression).value)?];
                    if !Arc::ptr_eq(&v.value, &children[0]) {
                        return Ok(false);
                    }
                    children
                }
                X::ProjectSQLRelationExists(_)
                | X::ProjectSQLRelationScalar(_)
                | X::ProjectSQLRelationMembership(_) => {
                    // The read names exactly the block use retained for this node,
                    // consumed by this site's own definition, in WHERE or SELECT.
                    let use_ref = match value {
                        X::ProjectSQLRelationExists(v) => &v.r#use,
                        X::ProjectSQLRelationScalar(v) => &v.r#use,
                        X::ProjectSQLRelationMembership(v) => &v.r#use,
                        _ => unreachable!("matched above"),
                    };
                    let block_use = plan
                        .bindings
                        .expression_block_uses
                        .iter()
                        .find(|u| Arc::ptr_eq(&u.r#ref, use_ref));
                    let consumer = consumer_of(site.owner()).into_iter().next();
                    let Some(block_use) = block_use else {
                        return Ok(false);
                    };
                    if block_use.expression(ast) != node
                        || !consumer
                            .as_ref()
                            .is_some_and(|c| Arc::ptr_eq(&block_use.consumer, c))
                        || !matches!(
                            site,
                            S::ProjectSQLExpressionSite(_) | S::ProjectSQLJoinedSite(_)
                        )
                        || !matches!(site.role(), Role::Where | Role::Select)
                        || _block_read_type(ast, value, &block_use.edge)?.as_deref()
                            != Some(&**value.value_type())
                    {
                        return Ok(false);
                    }
                    read_uses.push(block_use.clone());
                    // A read of a capturing let completes each of its capture
                    // records with this block's own outer row ports.
                    for capture in &plan.captures {
                        if read_edge_id(&capture.edge.checkpoint.read) != id(&block_use.edge) {
                            continue;
                        }
                        if !Arc::ptr_eq(&capture.read, value.r#ref())
                            || !Arc::ptr_eq(&capture.block, site_block(site))
                            || !consumer
                                .as_ref()
                                .is_some_and(|c| Arc::ptr_eq(&capture.outer, c))
                        {
                            return Ok(false);
                        }
                        // A JOIN's MATCH ports reach no read here: the site is a row site.
                        let ports = match incoming {
                            _SiteInputs::Stage(ports) => _capture_ports(ast, &capture.edge, ports)?,
                            _SiteInputs::Join(_) => None,
                        };
                        if ports.as_deref() != Some(capture.ports.as_slice()) {
                            return Ok(false);
                        }
                        read_captures.push(capture.clone());
                    }
                    if let X::ProjectSQLRelationMembership(v) = value {
                        let children = vec![local_ref(ast.get(v.expression).value)?];
                        if !Arc::ptr_eq(&v.value, &children[0]) {
                            return Ok(false);
                        }
                        children
                    } else {
                        Vec::new()
                    }
                }
                X::ProjectSQLCapturedField(v) => {
                    // The read names the imaged capture of its own let's line and
                    // the one outer row field of that line with its name.
                    let captured = plan
                        .scope
                        .analysis_bundle
                        .root()
                        .captured_fields
                        .iter()
                        .find(|item| item.expression == v.expression)
                        .cloned();
                    let capture = plan
                        .captures
                        .iter()
                        .find(|c| Arc::ptr_eq(&c.r#ref, &v.capture));
                    let (Some(captured), Some(capture)) = (captured, capture) else {
                        return Ok(false);
                    };
                    if !Arc::ptr_eq(&capture.edge, &captured.capture)
                        || !Arc::ptr_eq(&capture.r#use().inner, site.owner())
                        || capture.r#use().ordinal != i64::from(ast.get(v.expression).ordinal)
                        || v.position != captured.position
                        || !capture.edge.fields.contains(&v.position)
                        || !matches!(site, S::ProjectSQLExpressionSite(_))
                        || !matches!(site.role(), Role::Where | Role::Select)
                    {
                        return Ok(false);
                    }
                    Vec::new()
                }
                X::ProjectSQLBetween(v) => {
                    let n = ast.get(v.expression);
                    let children = vec![
                        local_ref(n.value)?,
                        local_ref(n.lower)?,
                        local_ref(n.upper)?,
                    ];
                    if !Arc::ptr_eq(&v.value, &children[0])
                        || !Arc::ptr_eq(&v.lower, &children[1])
                        || !Arc::ptr_eq(&v.upper, &children[2])
                    {
                        return Ok(false);
                    }
                    children
                }
            };
            for (i, child) in children.iter().enumerate() {
                let operand = at(&plan.operands, operand_position)?;
                operand_position += 1;
                if operand.site != *site
                    || !Arc::ptr_eq(&operand.parent, value.r#ref())
                    || operand.position != i as i64
                    || !Arc::ptr_eq(&operand.child, child)
                {
                    return Ok(false);
                }
            }
        }
        if references.next().is_some() {
            return Ok(false);
        }
    }
    // Every retained expression block use but a Collect read is read by
    // exactly one expression, and every capture record of such a read is
    // completed by its let's single read; a Collect read is its COLLECT's.
    let uses = &plan.bindings.expression_block_uses;
    let is_collect = |u: &&Arc<crate::_project::project_sql_plan::ProjectSQLExpressionBlockUse>| {
        matches!(u.expression(ast), Expr::CollectRelationExpr(_))
    };
    let scalar_uses: Vec<usize> = uses.iter().filter(|u| !is_collect(u)).map(id).collect();
    if read_uses.len() != scalar_uses.len()
        || read_uses.iter().map(id).collect::<HashSet<_>>()
            != scalar_uses.into_iter().collect::<HashSet<_>>()
    {
        return Ok(false);
    }
    let collect_edges: HashSet<usize> = uses
        .iter()
        .filter(is_collect)
        .map(|u| id(&u.edge))
        .collect();
    let captures: Vec<usize> = plan
        .captures
        .iter()
        .filter(|c| {
            c.edge.checkpoint.stage != ProjectIRCaptureStage::Lateral
                && !collect_edges.contains(&read_edge_id(&c.edge.checkpoint.read))
        })
        .map(id)
        .collect();
    if read_captures.len() != captures.len()
        || read_captures.iter().map(id).collect::<HashSet<_>>()
            != captures.into_iter().collect::<HashSet<_>>()
    {
        return Ok(false);
    }
    Ok(position == plan.expressions.len() && operand_position == plan.operands.len())
}

/// One `site_references` entry of `_row_expressions`, in the type its site kind carries.
enum SiteRef {
    Row(crate::_project::project_sql_plan_aggregation::Reference),
    Match(
        Arc<pietto_project_core::_project::project_join_conditions::ProjectJoinConditionReference>,
    ),
    Window(crate::_project::project_sql_plan_windows::Reference),
}

impl SiteRef {
    /// `id(reference)`.
    fn ident(&self) -> Ident {
        match self {
            SiteRef::Row(r) => reference_ident(r),
            SiteRef::Match(r) => Ident::Shared(id(r)),
            SiteRef::Window(r) => window_reference_ident(r),
        }
    }

    /// `row.reference_expression(reference)`.
    fn expression(&self, ast: &Ast) -> Result<Expr, Raised> {
        Ok(match self {
            SiteRef::Row(r) => {
                crate::_project::project_sql_plan_expressions::reference_expression(ast, r)?
            }
            SiteRef::Match(r) => {
                pietto_project_core::_project::project_scalar_references::_name_expr(&r.expression)
            }
            SiteRef::Window(r) => {
                crate::_project::project_sql_plan_windows::reference_expression(r)
            }
        })
    }

    /// `id(row.reference_key(reference))` (`None`: no port has it).
    fn key(&self) -> Result<Option<Ident>, Raised> {
        Ok(match self {
            SiteRef::Row(r) => crate::_project::project_sql_plan_expressions::reference_key(r)?
                .as_ref()
                .map(stage_key_ident),
            SiteRef::Match(r) => r.target.as_ref().map(|t| Ident::Shared(id(t))),
            // shortcut: a QUALIFY site keys its reads by `qualify_target`; only a malformed plan
            // asks a window reference for `reference_key` (Python may raise there).
            SiteRef::Window(_) => None,
        })
    }
}

/// `id()` of a QUALIFY reference.
fn window_reference_ident(
    reference: &crate::_project::project_sql_plan_windows::Reference,
) -> Ident {
    Ident::Shared(
        union_id!(reference; crate::_project::project_sql_plan_windows::Reference {
            ProjectNoJoinQualifyReferenceResolution, ProjectQualifyReferenceResolution,
            ProjectNoJoinHiddenWindowComputation, ProjectConcreteWindowComputation,
        }),
    )
}

/// `id(value.reference)` of a reading plan expression.
fn value_reference_ident(
    value: &crate::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Option<Ident> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
    Some(match value {
        X::ProjectSQLReference(v) => Ident::Shared(id(&v.reference)),
        X::ProjectSQLJoinedReference(v) => joined_resolution_ident(&v.reference),
        X::ProjectSQLMatchReference(v) => Ident::Shared(id(&v.reference)),
        X::ProjectSQLResultReference(v) => reference_ident(&v.reference),
        X::ProjectSQLWindowReference(v) => window_reference_ident(&v.reference),
        _ => return None,
    })
}

/// `value.symbol` of a reading plan expression.
fn value_symbol(
    value: &crate::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> Option<&Arc<crate::_project::project_sql_plan::ProjectSQLSymbol>> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
    match value {
        X::ProjectSQLReference(v) => Some(&v.symbol),
        X::ProjectSQLJoinedReference(v) => Some(&v.symbol),
        X::ProjectSQLMatchReference(v) => Some(&v.symbol),
        X::ProjectSQLResultReference(v) => Some(&v.symbol),
        X::ProjectSQLWindowReference(v) => Some(&v.symbol),
        X::ProjectSQLListOperation(v) => Some(&v.symbol),
        _ => None,
    }
}

/// `type(value).__name__` of a plan expression.
fn class_name(
    value: &crate::_project::project_sql_plan_expressions::ProjectSQLExpression,
) -> &'static str {
    use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
    match value {
        X::ProjectSQLLiteral(_) => "ProjectSQLLiteral",
        X::ProjectSQLBoundLiteral(_) => "ProjectSQLBoundLiteral",
        X::ProjectSQLParameterRead(_) => "ProjectSQLParameterRead",
        X::ProjectSQLReference(_) => "ProjectSQLReference",
        X::ProjectSQLJoinedReference(_) => "ProjectSQLJoinedReference",
        X::ProjectSQLMatchReference(_) => "ProjectSQLMatchReference",
        X::ProjectSQLUnary(_) => "ProjectSQLUnary",
        X::ProjectSQLBinary(_) => "ProjectSQLBinary",
        X::ProjectSQLComparison(_) => "ProjectSQLComparison",
        X::ProjectSQLIsNull(_) => "ProjectSQLIsNull",
        X::ProjectSQLBetween(_) => "ProjectSQLBetween",
        X::ProjectSQLConditional(_) => "ProjectSQLConditional",
        X::ProjectSQLMembership(_) => "ProjectSQLMembership",
        X::ProjectSQLAny(_) => "ProjectSQLAny",
        X::ProjectSQLAnyReference(_) => "ProjectSQLAnyReference",
        X::ProjectSQLRelationExists(_) => "ProjectSQLRelationExists",
        X::ProjectSQLRelationScalar(_) => "ProjectSQLRelationScalar",
        X::ProjectSQLRelationMembership(_) => "ProjectSQLRelationMembership",
        X::ProjectSQLCapturedField(_) => "ProjectSQLCapturedField",
        X::ProjectSQLCast(_) => "ProjectSQLCast",
        X::ProjectSQLScalarCall(_) => "ProjectSQLScalarCall",
        X::ProjectSQLListOperation(_) => "ProjectSQLListOperation",
        X::ProjectSQLElementReference(_) => "ProjectSQLElementReference",
        X::ProjectSQLResultReference(_) => "ProjectSQLResultReference",
        X::ProjectSQLWindowReference(_) => "ProjectSQLWindowReference",
        X::ProjectSQLAggregateArgumentCall(_) => "ProjectSQLAggregateArgumentCall",
    }
}

/// `site.block` of any site.
fn site_block(
    site: &crate::_project::project_sql_plan_expressions::ProjectSQLSite,
) -> &Arc<ProjectSQLPlanRef> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLSite as S;
    match site {
        S::ProjectSQLExpressionSite(s) => &s.block,
        S::ProjectSQLJoinedSite(s) => &s.block,
        S::ProjectSQLMatchSite(s) => &s.block,
        S::ProjectSQLAggregateSite(s) => &s.block,
        S::ProjectSQLQualifySite(s) => &s.block,
    }
}

/// `site.occurrence.expression` of a row or QUALIFY site.
fn occurrence_expression(
    ast: &Ast,
    site: &crate::_project::project_sql_plan_expressions::ProjectSQLSite,
) -> Result<Expr, Raised> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLSite as S;
    use crate::py::LetBindingOrWhereClauseOrSelectItemOrOrderItem as Occ;
    let occurrence = match site {
        S::ProjectSQLExpressionSite(s) => &s.occurrence,
        S::ProjectSQLJoinedSite(s) => &s.occurrence,
        S::ProjectSQLQualifySite(s) => return Ok(ast.get(s.occurrence).expression),
        // A MATCH or aggregate site's source expression is read by its own branch.
        _ => return Err(Raised::new("AttributeError", "expression")),
    };
    Ok(match occurrence {
        Occ::LetBinding(id) => ast.get(*id).expression,
        Occ::WhereClause(id) => ast.get(*id).expression,
        Occ::SelectItem(id) => ast.get(*id).expression,
        Occ::OrderItem(id) => ast.get(*id).expression,
    })
}

/// `id(capture.edge.checkpoint.read)`.
fn read_edge_id(
    read: &pietto_qbir::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence,
) -> usize {
    union_id!(read; pietto_qbir::py::ProjectIRExpressionBlockUseOrProjectIRJoinInputCorrespondence {
        ProjectIRExpressionBlockUse, ProjectIRJoinInputCorrespondence,
    })
}

/// A satisfying clause dependency names the one selected result of its target item, with
/// that result's field and aggregate fact (py: `_row_expressions`, lines 3240-3270).
fn _dependency_target_matches(
    original: &crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4,
    reference: &pietto_project_core::_project::aggregate_grouped_clause_facts::ProjectRelationClauseDependencyFact,
) -> bool {
    use crate::py::ProjectAggregateGroupedClauseReadinessOrProjectConcreteJoinedAggregationEtc15dfb4 as Original;
    use pietto_project_core::_project::model::ProjectAnyAggregateResultFact as F;
    use pietto_project_core::py::ProjectAggregateSchemaFactsOrProjectGroupedSchemaFacts as C;
    use pietto_project_core::py::ProjectAnyGroupKeyFactOrSelectItem as T;
    let Original::ProjectAggregateGroupedClauseReadiness(original) = original else {
        return false;
    };
    let Some(candidate) = &original.finalization.candidate else {
        return false;
    };
    // `item is reference.target_occurrence`: the result keys are selected items.
    let target = match &reference.target_occurrence {
        T::SelectItem(item) => Some(*item),
        T::ProjectAnyGroupKeyFact(_) => None,
    };
    let targets: Vec<(
        &Arc<pietto_project_core::_project::model::ProjectRowField>,
        Option<&F>,
    )> = match candidate {
        C::ProjectAggregateSchemaFacts(c) => c
            .selected_results
            .iter()
            .filter(|(item, _)| Some(**item) == target)
            .map(|(_, o)| (&o.field, Some(&o.fact)))
            .collect(),
        C::ProjectGroupedSchemaFacts(c) => c
            .selected_results
            .iter()
            .filter(|(item, _)| Some(**item) == target)
            .map(|(_, o)| (&o.field, o.aggregate_fact.as_ref()))
            .collect(),
    };
    let fact_id = |fact: &F| match fact {
        F::ProjectAggregateResultFact(x) => id(x),
        F::ProjectAggregateCompositionResultFact(x) => id(x),
    };
    let [(field, fact)] = targets.as_slice() else {
        return false;
    };
    Arc::ptr_eq(&reference.target_field, field)
        && reference.aggregate_result_fact.as_ref().map(fact_id) == fact.map(fact_id)
}

/// The ports a row site reads (`_whole_plan`'s `incoming`): a SELECT block's stage inputs, or
/// a JOIN's MATCH ports for its ON site.
pub enum _SiteInputs {
    Stage(Vec<Arc<crate::_project::project_sql_plan_expressions::ProjectSQLStagePort>>),
    Join(Vec<Arc<crate::_project::project_sql_plan_joins::ProjectSQLJoinPort>>),
}

/// py: `_project/project_sql_plan_verification.py:3827`
pub fn _row_symbols(ast: &Ast, plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_expressions::{ProjectSQLStagePort, stage_key_label};
    use crate::_project::project_sql_plan_joins::ProjectSQLJoinPort;
    use crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
    /// A JOIN port or a stage port, in the order the symbols name them.
    enum Port<'a> {
        Join(&'a Arc<ProjectSQLJoinPort>),
        Stage(&'a Arc<ProjectSQLStagePort>),
    }
    let prefix = plan.bindings.symbols.len();
    if !_same(
        &plan.symbols[..prefix.min(plan.symbols.len())],
        &plan.bindings.symbols,
    ) {
        return Ok(false);
    }
    let mut expected_ports = Vec::new();
    for definition in &plan.bindings.definitions {
        for join in plan
            .joins
            .iter()
            .filter(|j| Arc::ptr_eq(&j.definition, &definition.r#ref))
        {
            expected_ports.extend(
                plan.join_ports
                    .iter()
                    .filter(|p| Arc::ptr_eq(&p.block, &join.r#ref))
                    .map(Port::Join),
            );
        }
        for block in plan
            .blocks
            .iter()
            .filter(|b| Arc::ptr_eq(&b.definition, &definition.r#ref))
        {
            expected_ports.extend(
                plan.stage_ports
                    .iter()
                    .filter(|p| Arc::ptr_eq(&p.block, &block.r#ref))
                    .map(Port::Stage),
            );
        }
    }
    if expected_ports.len() != plan.stage_ports.len() + plan.join_ports.len()
        || plan.symbols.len() != prefix + expected_ports.len()
    {
        return Ok(false);
    }
    let mut positions: std::collections::HashMap<usize, i64> = plan
        .blocks
        .iter()
        .map(|b| id(&b.r#ref))
        .chain(plan.joins.iter().map(|j| id(&j.r#ref)))
        .map(|r| (r, 0))
        .collect();
    for (i, (symbol, port)) in plan.symbols[prefix..]
        .iter()
        .zip(&expected_ports)
        .enumerate()
    {
        let (r#ref, block, label) = match port {
            Port::Join(p) => {
                let name = match &p.field {
                    F::ProjectIROutputFieldOccurrence(f) => f.evidence.name.clone(),
                    F::ProjectIRJoinedRowField(f) => f.evidence.name.clone(),
                };
                (&p.r#ref, &p.block, name)
            }
            Port::Stage(p) => (&p.r#ref, &p.block, stage_key_label(ast, &p.key)?),
        };
        let position = positions
            .get_mut(&id(block))
            .ok_or_else(|| Raised::new("KeyError", ""))?;
        if !_ref(
            &symbol.r#ref,
            &plan.scope,
            ProjectSQLPlanRefKind::Symbol,
            prefix + i,
        ) || !Arc::ptr_eq(&symbol.scope, block)
            || !Arc::ptr_eq(&symbol.subject, r#ref)
            || symbol.namespace != ProjectSQLSymbolNamespace::FieldPort
            || symbol.position != *position
            || symbol.label != label
        {
            return Ok(false);
        }
        *position += 1;
    }
    Ok(true)
}

/// py: `_project/project_sql_plan_verification.py:3874`
pub fn _row_origins_and_demands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan::ProjectSQLDemand as D;
    use crate::_project::project_sql_plan_expressions::{
        ProjectSQLExpression as X, ProjectSQLSite as S,
    };
    use ProjectSQLOriginProvenance as P;
    use ProjectSQLOriginRole as R;
    use std::collections::HashMap;
    let missing = || Raised::new("KeyError", "");
    let bindings = &plan.bindings;
    let join_by_ref: HashMap<usize, _> = plan.joins.iter().map(|j| (id(&j.r#ref), j)).collect();
    let blocks: HashMap<usize, _> = plan.blocks.iter().map(|b| (id(&b.r#ref), b)).collect();
    let expressions: HashMap<usize, &X> = plan
        .expressions
        .iter()
        .map(|e| (id(e.r#ref()), e))
        .collect();
    let ports: HashMap<usize, _> = plan.stage_ports.iter().map(|p| (id(&p.r#ref), p)).collect();
    let exports: HashMap<usize, _> = plan.all_exports.iter().map(|p| (id(&p.r#ref), p)).collect();
    let block_of = |r: &Arc<ProjectSQLPlanRef>| blocks.get(&id(r)).copied().ok_or_else(missing);
    let expression_of =
        |r: &Arc<ProjectSQLPlanRef>| expressions.get(&id(r)).copied().ok_or_else(missing);
    let definition_of = |owner: &Arc<ProjectDeclarationOccurrence>| occ_def_raw(&owner.definition);
    let spec = |subject: &Arc<ProjectSQLPlanRef>,
                role: R,
                provenance: P,
                owner: &Arc<ProjectDeclarationOccurrence>,
                cause: NodeId,
                evidence: usize,
                antecedents: Vec<usize>| _OriginSpec {
        subject: id(subject),
        role,
        provenance,
        owner: id(owner),
        cause,
        evidence,
        antecedents,
    };
    let mut specs: Vec<_OriginSpec> = Vec::new();
    for block in &plan.blocks {
        let owner = entry_owner(&block.selected);
        let mut antecedents = vec![id(&block.predecessor)];
        if let crate::py::ProjectSQLBoundaryOrProjectSQLJoinTail::ProjectSQLJoinTail(tail) =
            &block.boundary
        {
            antecedents.push(id(&tail.r#ref));
        }
        specs.push(spec(
            &block.r#ref,
            R::SelectBlock,
            P::GeneratedStructure,
            &owner,
            definition_of(&owner),
            entry_id(&block.selected),
            antecedents,
        ));
    }
    for port in &plan.stage_ports {
        use crate::py::ProjectRowFieldOrLetBindingEtc4210bf as Key;
        let owner = entry_owner(&block_of(&port.block)?.selected);
        let cause = match &port.key {
            Key::ProjectJoinedLetOccurrence(occurrence) => occurrence.binding.raw(),
            Key::LetBinding(binding) => binding.raw(),
            _ => child_node(ast, definition_of(&owner), "from_clause")?,
        };
        specs.push(spec(
            &port.r#ref,
            R::StagePort,
            P::Value,
            &owner,
            cause,
            type_evidence_id(&port.type_evidence),
            vec![id(&port.source)],
        ));
    }
    for site in &plan.expression_sites {
        let antecedents = match site {
            S::ProjectSQLMatchSite(s) => {
                let inputs = &join_by_ref.get(&id(&s.block)).ok_or_else(missing)?.inputs;
                vec![id(&inputs.0), id(&inputs.1)]
            }
            _ => vec![id(site_block(site))],
        };
        specs.push(spec(
            site.r#ref(),
            R::ExpressionSite,
            P::TypeProof,
            site.owner(),
            site_occurrence(site),
            scalar_evidence_id(&site.evidence()),
            antecedents,
        ));
    }
    for value in &plan.expressions {
        let dependency = match value {
            X::ProjectSQLAnyReference(v) => v.r#use.as_ref().or(v.port.as_ref()),
            X::ProjectSQLReference(_)
            | X::ProjectSQLJoinedReference(_)
            | X::ProjectSQLMatchReference(_)
            | X::ProjectSQLResultReference(_)
            | X::ProjectSQLWindowReference(_) => value.port(),
            X::ProjectSQLAny(v) => Some(&v.r#use),
            X::ProjectSQLRelationExists(v) => Some(&v.r#use),
            X::ProjectSQLRelationScalar(v) => Some(&v.r#use),
            X::ProjectSQLRelationMembership(v) => Some(&v.r#use),
            X::ProjectSQLCapturedField(v) => Some(&v.capture),
            _ => None,
        };
        let site = value.site();
        specs.push(spec(
            value.r#ref(),
            R::Expression,
            P::Value,
            site.owner(),
            value.node(),
            id(value.value_type()),
            std::iter::once(id(site.r#ref()))
                .chain(dependency.map(id))
                .collect(),
        ));
    }
    for capture in &plan.captures {
        let r#use = capture.r#use();
        specs.push(spec(
            &capture.r#ref,
            R::Capture,
            P::GeneratedStructure,
            &r#use.inner,
            r#use.clause(ast).raw(),
            id(&r#use),
            std::iter::once(id(&capture.read))
                .chain(capture.ports.iter().map(id))
                .collect(),
        ));
    }
    for operand in &plan.operands {
        specs.push(spec(
            &operand.r#ref,
            R::Operand,
            P::Value,
            operand.site.owner(),
            expression_of(&operand.parent)?.node(),
            id(expression_of(&operand.child)?.value_type()),
            vec![id(&operand.parent), id(&operand.child)],
        ));
    }
    for value in &plan.let_values {
        let site = as_site!(&value.site; crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSite {
            ProjectSQLExpressionSite, ProjectSQLJoinedSite,
        });
        specs.push(spec(
            &value.r#ref,
            R::LetValue,
            P::Value,
            site.owner(),
            site_occurrence(&site),
            scalar_evidence_id(&site.evidence()),
            vec![id(&value.expression), id(&value.port)],
        ));
    }
    for item in &plan.filters {
        let site = filter_site(&item.site);
        specs.push(spec(
            &item.r#ref,
            R::Filter,
            P::Membership,
            site.owner(),
            site_occurrence(&site),
            scalar_evidence_id(&site.evidence()),
            vec![id(site_block(&site)), id(&item.predicate)],
        ));
    }
    for projection in &plan.projections {
        let site = as_site!(&projection.site; crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtce96421 {
            ProjectSQLExpressionSite, ProjectSQLJoinedSite, ProjectSQLAggregateSite,
        });
        let item = projection.semantic.item.raw();
        specs.push(spec(
            &projection.r#ref,
            R::Projection,
            P::Value,
            site.owner(),
            item,
            id(&projection.semantic),
            vec![id(&projection.expression)],
        ));
        specs.push(spec(
            &projection.export,
            R::Export,
            P::Value,
            site.owner(),
            item,
            id(&exports
                .get(&id(&projection.export))
                .ok_or_else(missing)?
                .field),
            vec![id(&projection.r#ref)],
        ));
    }
    for symbol in plan.symbols.iter().skip(bindings.symbols.len()) {
        let Some(port) = ports.get(&id(&symbol.subject)) else {
            continue;
        };
        let owner = entry_owner(&block_of(&port.block)?.selected);
        specs.push(spec(
            &symbol.r#ref,
            R::Symbol,
            P::GeneratedStructure,
            &owner,
            definition_of(&owner),
            type_evidence_id(&port.type_evidence),
            vec![id(&port.r#ref)],
        ));
    }
    let prefix = bindings.origins.len();
    if !_same(window_of(&plan.origins, 0, prefix), &bindings.origins) {
        return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
    }
    let mut source_origins: HashMap<usize, &Arc<ProjectSQLPlanRef>> = HashMap::new();
    for (i, spec) in specs.iter().enumerate() {
        let origin = at(&plan.origins, prefix + i)?;
        if !_origin_matches(origin, spec, &plan.scope, prefix + i) {
            return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
        }
        source_origins.insert(spec.subject, &origin.r#ref);
    }
    let demand_prefix = bindings.demands.len();
    let leading = window_of(&plan.demands, 0, demand_prefix);
    if leading.len() != demand_prefix
        || leading
            .iter()
            .zip(&bindings.demands)
            .any(|(a, b)| demand_id(a) != demand_id(b))
    {
        return Ok(vec![ProjectSQLPlanVerificationIssue::Demands]);
    }
    let subject_count =
        plan.expressions.len() + plan.stage_ports.len() + plan.filters.len() + plan.blocks.len();
    let join_count = plan.joins.len()
        + plan.join_inputs.len()
        + plan.join_ports.len()
        + plan.relationship_matches.len()
        + plan.join_tails.len()
        + plan.single_matches.len()
        + plan.single_match_proofs.len();
    let aggregate_count = plan.aggregations.len()
        + plan.group_keys.len()
        + plan.aggregates.len()
        + plan.aggregate_projections.len()
        + plan.aggregate_risks.len();
    let window_count = plan.windows.len()
        + plan.window_uses.len()
        + plan.window_arguments.len()
        + plan.window_policies.len()
        + plan.window_projections.len();
    let result_count = plan.result_boundaries.len()
        + plan.result_ports.len()
        + plan.distincts.len()
        + plan.quotient_fields.len()
        + plan.orders.len()
        + plan.order_items.len()
        + plan.order_expressions.len()
        + plan.order_uses.len()
        + plan.hidden_order_requirements.len()
        + plan.result_limits.len()
        + plan.result_exports.len();
    let mut set_count = plan.set_bodies.len()
        + plan.set_operands.len()
        + plan.set_inputs.len()
        + plan.set_columns.len();
    let set_demands = set_count
        + plan.set_bodies.len()
        + plan
            .set_bodies
            .iter()
            .filter(|b| b.requires_equivalence)
            .count()
        + plan.values_bodies.len()
        + plan.values_columns.len();
    set_count += plan.values_bodies.len() + plan.values_columns.len();
    let carried = crate::_project::project_sql_plan_nested::carried_projections(plan).len();
    if plan.demands.len()
        != demand_prefix
            + subject_count
            + join_count
            + aggregate_count
            + window_count
            + result_count
            + set_demands
            + 3 * plan.collects.len()
            + carried
            + 2 * plan.unnests.len()
            + plan.bind_uses.len()
        || plan.origins.len()
            != prefix
                + specs.len()
                + subject_count
                + 2 * join_count
                + plan.join_ports.len()
                + 2 * aggregate_count
                + plan.aggregate_projections.len()
                + 2 * window_count
                + plan.window_projections.len()
                + 2 * result_count
                + set_count
                + set_demands
                + 5 * plan.collects.len()
                + carried
                + 3 * plan.unnests.len()
                + plan.literal_sites.len()
                + plan.literal_slots.len()
                + plan.fixed_envelope.values.len()
                + 2 * plan.bind_uses.len()
    {
        return Ok(vec![ProjectSQLPlanVerificationIssue::Demands]);
    }
    let mut operand_types: HashMap<usize, Vec<Arc<pietto_semantic::semantic::model::ValueType>>> =
        plan.expressions
            .iter()
            .map(|e| (id(e.r#ref()), Vec::new()))
            .collect();
    for operand in &plan.operands {
        let child = expression_of(&operand.child)?.value_type().clone();
        operand_types
            .get_mut(&id(&operand.parent))
            .ok_or_else(missing)?
            .push(child);
    }
    let source_origin = |r: &Arc<ProjectSQLPlanRef>| {
        source_origins
            .get(&id(r))
            .map(|o| id(o))
            .ok_or_else(missing)
    };
    // `subjects = (*plan.expressions, *plan.stage_ports, *plan.filters, *plan.blocks)`.
    for i in 0..subject_count {
        let demand = at(&plan.demands, demand_prefix + i)?;
        let origin_position = prefix + specs.len() + i;
        let origin = at(&plan.origins, origin_position)?;
        let demand_ref = crate::_project::project_sql_plan_requirements::demand_ref(demand);
        let subject_ref = if i < plan.expressions.len() {
            plan.expressions[i].r#ref()
        } else if i < plan.expressions.len() + plan.stage_ports.len() {
            &plan.stage_ports[i - plan.expressions.len()].r#ref
        } else if i < plan.expressions.len() + plan.stage_ports.len() + plan.filters.len() {
            &plan.filters[i - plan.expressions.len() - plan.stage_ports.len()].r#ref
        } else {
            &plan.blocks[i - plan.expressions.len() - plan.stage_ports.len() - plan.filters.len()]
                .r#ref
        };
        if !_ref(
            demand_ref,
            &plan.scope,
            ProjectSQLPlanRefKind::Demand,
            demand_prefix + i,
        ) || !Arc::ptr_eq(
            crate::_project::project_sql_plan_requirements::demand_subject(demand),
            subject_ref,
        ) || !Arc::ptr_eq(
            crate::_project::project_sql_plan_requirements::demand_origin(demand),
            &origin.r#ref,
        ) {
            return Ok(vec![ProjectSQLPlanVerificationIssue::Demands]);
        }
        let (valid, expected) = if i < plan.expressions.len() {
            let value = &plan.expressions[i];
            let site = value.site();
            let valid = match demand {
                D::ProjectSQLExpressionDemand(d) => {
                    d.site == site
                        && d.expression == value.expression()
                        && Arc::ptr_eq(&d.value_type, value.value_type())
                        && _same(
                            &d.operand_types,
                            operand_types.get(&id(value.r#ref())).ok_or_else(missing)?,
                        )
                }
                _ => false,
            };
            let expected = spec(
                demand_ref,
                R::Demand,
                P::TypeProof,
                site.owner(),
                value.node(),
                id(value.value_type()),
                vec![source_origin(value.r#ref())?],
            );
            (valid, expected)
        } else if i < plan.expressions.len() + plan.stage_ports.len() {
            let port = &plan.stage_ports[i - plan.expressions.len()];
            let owner = entry_owner(&block_of(&port.block)?.selected);
            let valid = match demand {
                D::ProjectSQLStageValueDemand(d) => {
                    Arc::ptr_eq(&d.block, &port.block)
                        && type_evidence_id(&d.type_evidence)
                            == type_evidence_id(&port.type_evidence)
                }
                _ => false,
            };
            let expected = spec(
                demand_ref,
                R::Demand,
                P::TypeProof,
                &owner,
                definition_of(&owner),
                type_evidence_id(&port.type_evidence),
                vec![source_origin(&port.r#ref)?],
            );
            (valid, expected)
        } else if i < subject_count - plan.blocks.len() {
            let item = &plan.filters[i - plan.expressions.len() - plan.stage_ports.len()];
            let site = filter_site(&item.site);
            let valid = match demand {
                // shortcut: Python compares the effects tuple by identity; Rust copies the list,
                // so its members are compared by identity instead.
                D::ProjectSQLFilterDemand(d) => {
                    filter_site(&d.site) == site
                        && Arc::ptr_eq(&d.value_type, expression_of(&item.predicate)?.value_type())
                        && _same(&d.retention_effects, &item.retention_effects)
                }
                _ => false,
            };
            let expected = spec(
                demand_ref,
                R::Demand,
                P::Membership,
                site.owner(),
                site_occurrence(&site),
                scalar_evidence_id(&site.evidence()),
                vec![source_origin(&item.r#ref)?],
            );
            (valid, expected)
        } else {
            let block = &plan.blocks[i - (subject_count - plan.blocks.len())];
            let owner = entry_owner(&block.selected);
            let valid = match demand {
                D::ProjectSQLScopeDemand(d) => {
                    Arc::ptr_eq(&d.predecessor, &block.predecessor)
                        && _same(&d.inputs, &block.inputs)
                        && _same(&d.exports, &block.exports)
                }
                _ => false,
            };
            let expected = spec(
                demand_ref,
                R::Demand,
                P::GeneratedStructure,
                &owner,
                definition_of(&owner),
                entry_id(&block.selected),
                vec![source_origin(&block.r#ref)?],
            );
            (valid, expected)
        };
        if !valid {
            return Ok(vec![ProjectSQLPlanVerificationIssue::Demands]);
        }
        if !_origin_matches(origin, &expected, &plan.scope, origin_position) {
            return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
        }
    }
    _join_origins_and_demands(
        ast,
        plan,
        prefix + specs.len() + subject_count,
        demand_prefix + subject_count,
    )
}

/// `id(demand)`.
fn demand_id(demand: &crate::_project::project_sql_plan::ProjectSQLDemand) -> usize {
    union_id!(demand; crate::_project::project_sql_plan::ProjectSQLDemand {
        ProjectSQLLiteralDemand, ProjectSQLSetDemand, ProjectSQLValuesDemand,
        ProjectSQLResultDemand, ProjectSQLSourceRealizationDemand,
        ProjectSQLExportRepresentationDemand, ProjectSQLExpressionDemand,
        ProjectSQLStageValueDemand, ProjectSQLFilterDemand, ProjectSQLScopeDemand,
        ProjectSQLJoinDemand, ProjectSQLAggregateDemand, ProjectSQLWindowDemand,
        ProjectSQLCollectionDemand,
    })
}

/// A filter's site as the general site union.
fn filter_site(
    site: &crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2,
) -> crate::_project::project_sql_plan_expressions::ProjectSQLSite {
    as_site!(site; crate::py::ProjectSQLExpressionSiteOrProjectSQLJoinedSiteEtceee0e2 {
        ProjectSQLExpressionSite, ProjectSQLJoinedSite, ProjectSQLAggregateSite,
        ProjectSQLQualifySite,
    })
}

/// One witness's origin, its demand and the demand's origin, read first as Python reads
/// them (`origin, demand_origin = plan.origins[i:i + 2]; demand = plan.demands[j]`), then
/// checked in its order; `Some(issue)` stops the family. `spec` is the witness's own origin.
fn paired_witness<K: PartialEq>(
    plan: &ProjectSQLPlan,
    origin_position: usize,
    demand_position: usize,
    spec: _OriginSpec,
    kind: K,
    view: impl Fn(&crate::_project::project_sql_plan::ProjectSQLDemand) -> Option<DemandView<K>>,
) -> Result<Option<ProjectSQLPlanVerificationIssue>, Raised> {
    use ProjectSQLPlanVerificationIssue as Issue;
    let [origin, demand_origin] = window_of(&plan.origins, origin_position, 2) else {
        return Err(Raised::value_error(
            "not enough values to unpack (expected 2)",
        ));
    };
    let demand = at(&plan.demands, demand_position)?;
    if !_origin_matches(origin, &spec, &plan.scope, origin_position) {
        return Ok(Some(Issue::Origins));
    }
    let Some(demand) = view(demand).filter(|d| {
        _ref(
            &d.r#ref,
            &plan.scope,
            ProjectSQLPlanRefKind::Demand,
            demand_position,
        ) && id(&d.subject) == spec.subject
            && d.kind == kind
            && d.witness == spec.evidence
            && Arc::ptr_eq(&d.origin, &demand_origin.r#ref)
    }) else {
        return Ok(Some(Issue::Demands));
    };
    let demand_spec = _OriginSpec {
        subject: id(&demand.r#ref),
        role: ProjectSQLOriginRole::Demand,
        antecedents: vec![id(&origin.r#ref)],
        ..spec
    };
    if !_origin_matches(
        demand_origin,
        &demand_spec,
        &plan.scope,
        origin_position + 1,
    ) {
        return Ok(Some(Issue::Origins));
    }
    Ok(None)
}

/// py: `_project/project_sql_plan_verification.py:4264`
pub fn _join_origins_and_demands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    origin_start: usize,
    demand_start: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan::ProjectSQLDemand as D;
    use crate::_project::project_sql_plan_joins::{
        ProjectSQLJoinDemandKind as Kind, ProjectSQLJoinPortKind, ProjectSQLJoinWitness as W,
    };
    use ProjectSQLOriginProvenance as P;
    use ProjectSQLOriginRole as R;
    use std::collections::HashMap;
    let missing = || Raised::new("KeyError", "");
    let joins: HashMap<usize, _> = plan.joins.iter().map(|j| (id(&j.r#ref), j)).collect();
    let ports: HashMap<usize, _> = plan.join_ports.iter().map(|p| (id(&p.r#ref), p)).collect();
    let obligations: HashMap<usize, _> = plan
        .single_matches
        .iter()
        .map(|v| (id(&v.r#ref), v))
        .collect();
    let join_of = |r: &Arc<ProjectSQLPlanRef>| joins.get(&id(r)).copied().ok_or_else(missing);
    let witnesses: Vec<W> = (plan.joins.iter().cloned().map(W::ProjectSQLJoin))
        .chain(plan.join_inputs.iter().cloned().map(W::ProjectSQLJoinInput))
        .chain(plan.join_ports.iter().cloned().map(W::ProjectSQLJoinPort))
        .chain(plan.join_tails.iter().cloned().map(W::ProjectSQLJoinTail))
        .chain(
            plan.single_matches
                .iter()
                .cloned()
                .map(W::ProjectSQLSingleMatch),
        )
        .chain(
            plan.single_match_proofs
                .iter()
                .cloned()
                .map(W::ProjectSQLSingleMatchProof),
        )
        .collect();
    let witness_id = |w: &W| {
        union_id!(w; W {
            ProjectSQLJoin, ProjectSQLJoinInput, ProjectSQLJoinPort, ProjectSQLRelationshipMatch,
            ProjectSQLJoinTail, ProjectSQLSingleMatch, ProjectSQLSingleMatchProof,
        })
    };
    let ids = |refs: &[&Arc<ProjectSQLPlanRef>]| refs.iter().map(|r| id(r)).collect::<Vec<_>>();
    for (i, witness) in witnesses.iter().enumerate() {
        // (subject, kind, role, provenance, owner, cause, antecedents)
        let (subject, kind, role, provenance, owner, cause, antecedents) = match witness {
            W::ProjectSQLJoin(w) => {
                let r#use = &w.source.condition.r#use;
                let mut antecedents: Vec<usize> = w.equalities.iter().map(id).collect();
                antecedents.splice(0..0, [id(&w.inputs.0), id(&w.inputs.1)]);
                antecedents.extend(w.on.as_ref().map(id));
                (
                    &w.r#ref,
                    Kind::JoinRows,
                    R::Join,
                    P::Membership,
                    id(&r#use.owner),
                    r#use.clause.raw(),
                    antecedents,
                )
            }
            W::ProjectSQLJoinInput(w) => {
                let r#use = &join_of(&w.join)?.source.condition.r#use;
                let antecedent = match &w.producer {
                    Some(producer) => Some(id(producer)),
                    None => w.predecessor.as_ref().map(id),
                };
                // `(None,)` names no plan ref; 0 is no address.
                let antecedents = vec![antecedent.unwrap_or(0)];
                (
                    &w.r#ref,
                    Kind::MatchInput,
                    R::JoinInput,
                    P::Membership,
                    id(&r#use.owner),
                    r#use.clause.raw(),
                    antecedents,
                )
            }
            W::ProjectSQLJoinPort(w) => {
                let matching = w.kind == ProjectSQLJoinPortKind::Match;
                let r#use = &join_of(&w.block)?.source.condition.r#use;
                let (kind, provenance, antecedents) = if matching {
                    (
                        Kind::MatchField,
                        P::Membership,
                        vec![id(&w.source), w.input.as_ref().map_or(0, id)],
                    )
                } else {
                    (Kind::OutputField, P::Value, ids(&[&w.source, &w.block]))
                };
                (
                    &w.r#ref,
                    kind,
                    R::JoinPort,
                    provenance,
                    id(&r#use.owner),
                    r#use.clause.raw(),
                    antecedents,
                )
            }
            W::ProjectSQLJoinTail(w) => {
                let owner = join_of(&w.join)?.source.condition.r#use.owner.clone();
                let mut antecedents = vec![id(&w.join)];
                antecedents.extend(w.ports.iter().map(id));
                (
                    &w.r#ref,
                    Kind::PostMatchScope,
                    R::JoinTail,
                    P::GeneratedStructure,
                    id(&owner),
                    occ_def_raw(&owner.definition),
                    antecedents,
                )
            }
            W::ProjectSQLSingleMatch(w) => {
                let antecedents = w.joins.iter().chain(&w.proofs).map(id).collect();
                (
                    &w.r#ref,
                    Kind::SingleMatch,
                    R::SingleMatch,
                    P::TypeProof,
                    id(&w.request.owner),
                    w.request.r#use.clause.raw(),
                    antecedents,
                )
            }
            W::ProjectSQLSingleMatchProof(w) => {
                let request = &obligations
                    .get(&id(&w.obligation))
                    .ok_or_else(missing)?
                    .request;
                let antecedents = w
                    .joins
                    .iter()
                    .chain(&w.producers)
                    .chain(&w.children)
                    .map(id)
                    .collect();
                (
                    &w.r#ref,
                    Kind::ProofContext,
                    R::SingleMatchProof,
                    P::TypeProof,
                    id(&request.owner),
                    request.r#use.clause.raw(),
                    antecedents,
                )
            }
            W::ProjectSQLRelationshipMatch(_) => unreachable!("not in the witness inventory"),
        };
        let evidence = witness_id(witness);
        let spec = _OriginSpec {
            subject: id(subject),
            role,
            provenance,
            owner,
            cause,
            evidence,
            antecedents,
        };
        let view = |demand: &D| match demand {
            D::ProjectSQLJoinDemand(d) => Some(DemandView {
                r#ref: d.r#ref.clone(),
                subject: d.subject.clone(),
                kind: d.kind,
                witness: witness_id(&d.witness),
                origin: d.origin.clone(),
            }),
            _ => None,
        };
        if let Some(issue) = paired_witness(
            plan,
            origin_start + 2 * i,
            demand_start + i,
            spec,
            kind,
            view,
        )? {
            return Ok(vec![issue]);
        }
    }
    let offset = origin_start + 2 * witnesses.len();
    let symbols: Vec<_> = plan
        .symbols
        .get(plan.bindings.symbols.len()..)
        .unwrap_or(&[])
        .iter()
        .filter(|s| ports.contains_key(&id(&s.subject)))
        .collect();
    for (i, symbol) in symbols.iter().enumerate() {
        let port = ports[&id(&symbol.subject)];
        let r#use = &join_of(&port.block)?.source.condition.r#use;
        let spec = _OriginSpec {
            subject: id(&symbol.r#ref),
            role: R::Symbol,
            provenance: P::GeneratedStructure,
            owner: id(&r#use.owner),
            cause: r#use.clause.raw(),
            evidence: id(port),
            antecedents: vec![id(&port.r#ref)],
        };
        if !_origin_matches(
            at(&plan.origins, offset + i)?,
            &spec,
            &plan.scope,
            offset + i,
        ) {
            return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
        }
    }
    _aggregate_origins_and_demands(
        ast,
        plan,
        offset + symbols.len(),
        demand_start + witnesses.len(),
    )
}

/// py: `_project/project_sql_plan_verification.py:4414`
pub fn _aggregate_origins_and_demands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    mut origin_position: usize,
    mut demand_position: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan::ProjectSQLDemand as D;
    use crate::_project::project_sql_plan_aggregation::{
        Aggregate, GroupKey, ProjectSQLAggregateDemandKind as Kind, Witness as W,
    };
    use ProjectSQLOriginProvenance as P;
    use ProjectSQLOriginRole as R;
    use std::collections::HashMap;
    let missing = || Raised::new("KeyError", "");
    let stages: HashMap<usize, _> = plan
        .aggregations
        .iter()
        .map(|a| (id(&a.r#ref), a))
        .collect();
    let blocks: HashMap<usize, _> = plan.blocks.iter().map(|b| (id(&b.r#ref), b)).collect();
    let exports: HashMap<usize, _> = plan.all_exports.iter().map(|p| (id(&p.r#ref), p)).collect();
    let witness_id = |w: &W| {
        union_id!(w; W {
            ProjectSQLAggregation, ProjectSQLGroupKey, ProjectSQLAggregate,
            ProjectSQLAggregateProjection, ProjectSQLAggregateRisk,
        })
    };
    let witnesses = (plan
        .aggregations
        .iter()
        .cloned()
        .map(W::ProjectSQLAggregation))
    .chain(plan.group_keys.iter().cloned().map(W::ProjectSQLGroupKey))
    .chain(plan.aggregates.iter().cloned().map(W::ProjectSQLAggregate))
    .chain(
        plan.aggregate_projections
            .iter()
            .cloned()
            .map(W::ProjectSQLAggregateProjection),
    )
    .chain(
        plan.aggregate_risks
            .iter()
            .cloned()
            .map(W::ProjectSQLAggregateRisk),
    );
    for witness in witnesses {
        let stage = match &witness {
            W::ProjectSQLAggregation(w) => w.clone(),
            W::ProjectSQLGroupKey(w) => {
                (*stages.get(&id(&w.aggregation)).ok_or_else(missing)?).clone()
            }
            W::ProjectSQLAggregate(w) => {
                (*stages.get(&id(&w.aggregation)).ok_or_else(missing)?).clone()
            }
            W::ProjectSQLAggregateProjection(w) => {
                (*stages.get(&id(&w.aggregation)).ok_or_else(missing)?).clone()
            }
            W::ProjectSQLAggregateRisk(w) => {
                (*stages.get(&id(&w.aggregation)).ok_or_else(missing)?).clone()
            }
        };
        let owner = blocks
            .get(&id(&stage.block))
            .ok_or_else(missing)?
            .selected
            .owner();
        let (subject, kind, role, provenance, cause, antecedents) = match &witness {
            W::ProjectSQLAggregation(w) => (
                &w.r#ref,
                Kind::GroupingAndEmptyInput,
                R::Aggregation,
                P::Membership,
                occ_def_raw(&owner.definition),
                vec![id(&w.block)],
            ),
            W::ProjectSQLGroupKey(w) => {
                let item = match &w.source {
                    GroupKey::ProjectGroupKeyFact(s) => s.item,
                    GroupKey::ProjectComputedGroupKeyFact(s) => s.item,
                    GroupKey::ProjectJoinedGroupKeyOccurrence(s) => s.item,
                    GroupKey::ProjectJoinedComputedGroupKeyOccurrence(s) => s.item,
                };
                (
                    &w.r#ref,
                    Kind::GroupComparison,
                    R::GroupKey,
                    P::Value,
                    item.raw(),
                    vec![id(&w.aggregation), id(&w.input)],
                )
            }
            W::ProjectSQLAggregate(w) => {
                let item = match &w.source {
                    Aggregate::ProjectAggregateExpressionAnalysis(s) => s.item,
                    Aggregate::ProjectJoinedAggregateOccurrence(s) => s.item,
                };
                let antecedents = std::iter::once(&w.aggregation)
                    .chain(&w.arguments)
                    .chain(&w.order_by)
                    .map(id)
                    .collect();
                (
                    &w.r#ref,
                    Kind::AggregateOperation,
                    R::Aggregate,
                    P::Value,
                    item.raw(),
                    antecedents,
                )
            }
            W::ProjectSQLAggregateProjection(w) => (
                &w.r#ref,
                Kind::ResultProjection,
                R::AggregateProjection,
                P::Value,
                w.semantic.item.raw(),
                vec![id(&w.aggregation), id(&w.input)],
            ),
            W::ProjectSQLAggregateRisk(w) => (
                &w.r#ref,
                Kind::RetainedRisk,
                R::AggregateRisk,
                P::TypeProof,
                occ_def_raw(&owner.definition),
                vec![id(&w.aggregation)],
            ),
        };
        let evidence = witness_id(&witness);
        let spec = _OriginSpec {
            subject: id(subject),
            role,
            provenance,
            owner: id(&owner),
            cause,
            evidence,
            antecedents,
        };
        let view = |demand: &D| match demand {
            D::ProjectSQLAggregateDemand(d) => Some(DemandView {
                r#ref: d.r#ref.clone(),
                subject: d.subject.clone(),
                kind: d.kind,
                witness: witness_id(&d.witness),
                origin: d.origin.clone(),
            }),
            _ => None,
        };
        if let Some(issue) =
            paired_witness(plan, origin_position, demand_position, spec, kind, view)?
        {
            return Ok(vec![issue]);
        }
        origin_position += 2;
        demand_position += 1;
        if let W::ProjectSQLAggregateProjection(w) = &witness {
            let spec = _OriginSpec {
                subject: id(&w.export),
                role: R::Export,
                provenance: P::Value,
                owner: id(&owner),
                cause: w.semantic.item.raw(),
                evidence: id(&exports.get(&id(&w.export)).ok_or_else(missing)?.field),
                antecedents: vec![id(&w.r#ref)],
            };
            if !_origin_matches(
                at(&plan.origins, origin_position)?,
                &spec,
                &plan.scope,
                origin_position,
            ) {
                return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
            }
            origin_position += 1;
        }
    }
    _window_origins_and_demands(ast, plan, origin_position, demand_position)
}

/// py: `_project/project_sql_plan_verification.py:4528`
pub fn _window_origins_and_demands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    mut origin_position: usize,
    mut demand_position: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan::ProjectSQLDemand as D;
    use crate::_project::project_sql_plan_windows::{
        ProjectSQLWindowDemandKind as Kind, Witness as W,
    };
    use ProjectSQLOriginProvenance as P;
    use ProjectSQLOriginRole as R;
    use std::collections::HashMap;
    let missing = || Raised::new("KeyError", "");
    let values: HashMap<usize, _> = plan.windows.iter().map(|w| (id(&w.r#ref), w)).collect();
    let blocks: HashMap<usize, _> = plan.blocks.iter().map(|b| (id(&b.r#ref), b)).collect();
    let exports: HashMap<usize, _> = plan.all_exports.iter().map(|p| (id(&p.r#ref), p)).collect();
    let witness_id = |w: &W| {
        union_id!(w; W {
            ProjectSQLWindow, ProjectSQLWindowUse, ProjectSQLWindowArgument, ProjectSQLWindowPolicy,
            ProjectSQLWindowProjection,
        })
    };
    let witnesses = (plan.windows.iter().cloned().map(W::ProjectSQLWindow))
        .chain(plan.window_uses.iter().cloned().map(W::ProjectSQLWindowUse))
        .chain(
            plan.window_arguments
                .iter()
                .cloned()
                .map(W::ProjectSQLWindowArgument),
        )
        .chain(
            plan.window_policies
                .iter()
                .cloned()
                .map(W::ProjectSQLWindowPolicy),
        )
        .chain(
            plan.window_projections
                .iter()
                .cloned()
                .map(W::ProjectSQLWindowProjection),
        );
    for witness in witnesses {
        let window_ref = match &witness {
            W::ProjectSQLWindow(_) => None,
            W::ProjectSQLWindowUse(w) => Some(&w.window),
            W::ProjectSQLWindowArgument(w) => Some(&w.window),
            W::ProjectSQLWindowPolicy(w) => Some(&w.window),
            W::ProjectSQLWindowProjection(w) => Some(&w.window),
        };
        let value = match (&witness, window_ref) {
            (W::ProjectSQLWindow(w), _) => w.clone(),
            (_, Some(r)) => (*values.get(&id(r)).ok_or_else(missing)?).clone(),
            _ => unreachable!("every other witness names its window"),
        };
        let owner = blocks
            .get(&id(&value.block))
            .ok_or_else(missing)?
            .selected
            .owner();
        let with = |first: &Arc<ProjectSQLPlanRef>, second: &Option<Arc<ProjectSQLPlanRef>>| {
            std::iter::once(id(first))
                .chain(second.as_ref().map(id))
                .collect::<Vec<_>>()
        };
        let (subject, kind, role, provenance, cause, antecedents) = match &witness {
            W::ProjectSQLWindow(w) => (
                &w.r#ref,
                Kind::InputBagAndResult,
                R::Window,
                P::Membership,
                w.authored.raw(),
                std::iter::once(&w.block).chain(&w.inputs).map(id).collect(),
            ),
            W::ProjectSQLWindowUse(w) => (
                &w.r#ref,
                Kind::InputUse,
                R::WindowUse,
                P::Value,
                w.expression.raw(),
                with(&w.window, &w.input),
            ),
            W::ProjectSQLWindowArgument(w) => (
                &w.r#ref,
                Kind::Argument,
                R::WindowArgument,
                P::Value,
                w.expression.raw(),
                with(&w.window, &w.r#use),
            ),
            W::ProjectSQLWindowPolicy(w) => (
                &w.r#ref,
                Kind::Policy,
                R::WindowPolicy,
                P::TypeProof,
                value.authored.raw(),
                vec![id(&w.window)],
            ),
            W::ProjectSQLWindowProjection(w) => (
                &w.r#ref,
                Kind::Projection,
                R::WindowProjection,
                P::Value,
                w.semantic.item.raw(),
                vec![id(&w.window), id(&w.input)],
            ),
        };
        let evidence = witness_id(&witness);
        let spec = _OriginSpec {
            subject: id(subject),
            role,
            provenance,
            owner: id(&owner),
            cause,
            evidence,
            antecedents,
        };
        let view = |demand: &D| match demand {
            D::ProjectSQLWindowDemand(d) => Some(DemandView {
                r#ref: d.r#ref.clone(),
                subject: d.subject.clone(),
                kind: d.kind,
                witness: witness_id(&d.witness),
                origin: d.origin.clone(),
            }),
            _ => None,
        };
        if let Some(issue) =
            paired_witness(plan, origin_position, demand_position, spec, kind, view)?
        {
            return Ok(vec![issue]);
        }
        origin_position += 2;
        demand_position += 1;
        if let W::ProjectSQLWindowProjection(w) = &witness {
            let spec = _OriginSpec {
                subject: id(&w.export),
                role: R::Export,
                provenance: P::Value,
                owner: id(&owner),
                cause: w.semantic.item.raw(),
                evidence: id(&exports.get(&id(&w.export)).ok_or_else(missing)?.field),
                antecedents: vec![id(&w.r#ref)],
            };
            if !_origin_matches(
                at(&plan.origins, origin_position)?,
                &spec,
                &plan.scope,
                origin_position,
            ) {
                return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
            }
            origin_position += 1;
        }
    }
    _result_origins_and_demands(ast, plan, origin_position, demand_position)
}

/// py: `_project/project_sql_plan_verification.py:4643`
pub fn _order_input_linkage(
    ast: &Ast,
    order: Option<
        &pietto_project_core::_project::project_final_outputs::ProjectRelationOrderingResult,
    >,
    entry: &ProjectIRConcreteQueryBlockEntry,
    rows: Option<&crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority>,
    _aggregate: Option<
        &crate::_project::project_sql_plan_aggregation::ProjectSQLAggregationAuthority,
    >,
    window: Option<&crate::_project::project_sql_plan_windows::ProjectSQLWindowAuthority>,
) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_expressions as row;
    use crate::_project::project_sql_plan_windows::Selected;
    use crate::py::ProjectModuleRelationSemanticFactsOrProjectConcreteNoJoinReplayEtc8c0b18 as Root;
    use crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority as Rows;
    use ProjectIRConcreteQueryBlockEntry as E;
    use pietto_project_core::_project::module_semantic_fact_preservation::{
        ProjectModuleCandidateBucketStatus as Status, ProjectModuleOrderReferenceRole,
    };
    use pietto_project_core::_project::project_final_outputs::{
        ProjectCompletedOutputSource as Output, ProjectFinalOutputRoot as FinalRoot,
        ProjectNoJoinScalarStatus, ProjectRelationOrderSource as S,
        ProjectRelationOrderingResult as Ordering, ProjectRetainedTarget as T,
    };
    use pietto_project_core::_project::project_scalar_namespaces::ProjectJoinedNamespaceReferenceResolution as J;
    use pietto_project_core::_project::project_scalar_references::_source_field_parts;
    use pietto_project_core::py::ProjectModuleExpressionReferenceFactOrProjectScalarReferenceResolutionEtc47d45b as Res;
    let name_raw = |e: &pietto_project_core::py::NameExprOrDottedNameExpr| union_raw!(e; pietto_project_core::py::NameExprOrDottedNameExpr { NameExpr, DottedNameExpr });
    let Some(Ordering::ProjectRelationOrdering(order)) = order else {
        return Ok(false);
    };
    let owner = entry.owner();
    if !Arc::ptr_eq(&order.owner, &owner)
        || optional_child(ast, occ_def_raw(&owner.definition), "order_by_clause")?
            != Some(order.clause.raw())
    {
        return Ok(false);
    }
    let Some(inputs) = &order.inputs else {
        return Ok(false);
    };
    let clause_items = &ast.get(order.clause).items;
    if order.items.len() != clause_items.len() || inputs.len() != order.items.len() {
        return Ok(false);
    }
    let source_root = match entry {
        E::ProjectIRCompletedQueryBlockOutput(e) => match &e.semantic_entry.root {
            FinalRoot::ProjectConcreteNoJoinReplay(r) => {
                Root::ProjectConcreteNoJoinReplay(r.clone())
            }
            FinalRoot::ProjectConcreteJoinedQualify(r) => {
                Root::ProjectConcreteJoinedQualify(r.clone())
            }
        },
        E::ProjectIRReusedEffectiveOutput(e) => {
            Root::ProjectModuleRelationSemanticFacts(e.semantic_entry.fragment.semantic_facts())
        }
        E::ProjectIRReboundExistingOutput(e) => {
            Root::ProjectModuleRelationSemanticFacts(e.semantic_entry.fragment.semantic_facts())
        }
        _ => return Err(Raised::new("AttributeError", "fragment")),
    };
    for (ordinal, ((item, original), uses)) in
        order.items.iter().zip(clause_items).zip(inputs).enumerate()
    {
        let ordinal = ordinal as i64;
        let original_node = ast.get(*original);
        if !Arc::ptr_eq(&item.owner, &owner)
            || item.clause != order.clause
            || item.source_ordinal != ordinal
            || item.item != *original
            || item.expression.raw() != original_node.expression.raw()
            || item.direction.value() != original_node.direction.as_deref().unwrap_or("asc")
            || item.value_type.kind != ValueTypeKind::Known
        {
            return Ok(false);
        }
        let source = &item.source;
        let names = || -> Result<Vec<NodeId>, Raised> {
            Ok(row::scalar_nodes(ast, item.expression, &[], &|_| false)?
                .into_iter()
                .filter(|n| matches!(n, Expr::NameExpr(_) | Expr::DottedNameExpr(_)))
                .map(|n| n.raw())
                .collect())
        };
        let expected: Vec<NodeId> = match source {
            S::ProjectNoJoinScalarExpression(s) => {
                if s.expression.raw() != item.expression.raw()
                    || !s
                        .value_type
                        .as_ref()
                        .is_some_and(|t| Arc::ptr_eq(t, &item.value_type))
                {
                    return Ok(false);
                }
                let expected = names()?;
                let Some(Rows::ProjectSQLRowAuthority(rows)) = rows else {
                    return Ok(false);
                };
                if !Arc::ptr_eq(&s.owner, &owner)
                    || !Arc::ptr_eq(&s.input_schema, &rows.input_schema)
                    || !Arc::ptr_eq(&s.let_scope, &rows.let_scope)
                    || s.status != ProjectNoJoinScalarStatus::Concrete
                {
                    return Ok(false);
                }
                expected
            }
            S::ProjectConcreteJoinedNamespaceExpression(s) => {
                if s.expression.raw() != item.expression.raw()
                    || !Arc::ptr_eq(&s.value_type, &item.value_type)
                {
                    return Ok(false);
                }
                let expected = names()?;
                let Some(Rows::ProjectSQLJoinedRowAuthority(rows)) = rows else {
                    return Ok(false);
                };
                if !Arc::ptr_eq(&s.namespace, &rows.namespaces.post_let) {
                    return Ok(false);
                }
                expected
            }
            S::ProjectModuleWindowOutputFact(s) => {
                if !window.is_some_and(|w| {
                    w.selected.iter().any(|selected| {
                        matches!(selected, Selected::ProjectModuleWindowOutputFact(x) if Arc::ptr_eq(x, s))
                    })
                }) {
                    return Ok(false);
                }
                vec![item.expression.raw()]
            }
            S::ProjectSelectedWindowResultBinding(s) => {
                if !window.is_some_and(|w| {
                    w.selected.iter().any(|selected| {
                        matches!(selected, Selected::ProjectSelectedWindowResultBinding(x) if Arc::ptr_eq(x, s))
                    })
                }) {
                    return Ok(false);
                }
                vec![item.expression.raw()]
            }
            S::ProjectJoinedWindowInputBinding(s) => {
                let Root::ProjectConcreteJoinedQualify(root) = &source_root else {
                    return Ok(false);
                };
                if !root
                    .window_stage
                    .post_window
                    .pre_window
                    .bindings
                    .iter()
                    .any(|t| Arc::ptr_eq(t, s))
                {
                    return Ok(false);
                }
                vec![item.expression.raw()]
            }
            S::ProjectModuleSelectFact(s) => {
                let Expr::NameExpr(name) = item.expression else {
                    return Ok(false);
                };
                let name = ast.get(name).name.as_str();
                let index = usize::try_from(s.selected_output_ordinal).ok();
                // The output at that position of the relation's own SELECT, with its type.
                let output = match entry {
                    E::ProjectIRCompletedQueryBlockOutput(e) => index
                        .and_then(|i| e.semantic_entry.fields.get(i))
                        .filter(|f| {
                            matches!(
                                f.source,
                                Output::ProjectNoJoinScalarExpression(_)
                                    | Output::ProjectConcreteJoinedNamespaceExpression(_)
                            )
                        })
                        .map(|f| (&f.select_fact, &f.field)),
                    _ => match &source_root {
                        Root::ProjectModuleRelationSemanticFacts(facts) => index
                            .and_then(|i| facts.select_facts.get(i))
                            .filter(|f| f.aggregate_result_fact.is_none())
                            .and_then(|f| Some((f, f.field.as_ref()?))),
                        _ => None,
                    },
                };
                // An input field or a `let` name of the relation comes before its outputs.
                let input = match rows {
                    Some(Rows::ProjectSQLRowAuthority(rows)) => {
                        rows.input_schema.fields.contains_key(name)
                            || rows.let_scope.value_types.contains_key(name)
                    }
                    Some(Rows::ProjectSQLJoinedRowAuthority(rows)) => {
                        let scope = &rows.namespaces.post_let;
                        (scope.binding_environment.bindings.iter())
                            .flat_map(|binding| &binding.fields)
                            .any(|field| field.evidence.name == name)
                            || (scope.let_values.iter())
                                .any(|value| ast.get(value.occurrence.binding).name == name)
                    }
                    None => return Ok(false),
                };
                if input
                    || !Arc::ptr_eq(&s.owner, &owner)
                    || s.output_name.as_deref() != Some(name)
                    || !output.is_some_and(|(fact, field)| {
                        Arc::ptr_eq(fact, s)
                            && *project_row_field_to_semantic_value_type(
                                field,
                                field.nullability,
                                false,
                            ) == *item.value_type
                    })
                {
                    return Ok(false);
                }
                vec![item.expression.raw()]
            }
            S::ProjectModuleClauseDependencyFact(s) => {
                let dependencies = match &source_root {
                    Root::ProjectConcreteJoinedQualify(_) => return Ok(false),
                    Root::ProjectConcreteNoJoinReplay(r) => &r.clause_dependencies,
                    Root::ProjectModuleRelationSemanticFacts(f) => &f.clause_dependencies,
                };
                let occurrence = union_raw!(&s.source_occurrence; pietto_project_core::py::GroupByItemOrOrderItemOrNameExprOrCallExpr {
                    GroupByItem, OrderItem, NameExpr, CallExpr,
                });
                if !Arc::ptr_eq(&s.owner, &owner)
                    || s.source_ordinal != ordinal
                    || s.status != Status::Concrete
                    || !dependencies.iter().any(|f| Arc::ptr_eq(f, s))
                    || occurrence != item.item.raw()
                    || s.target_occurrences.len() != 1
                {
                    return Ok(false);
                }
                vec![item.expression.raw()]
            }
        };
        if uses.len() != expected.len()
            || uses
                .iter()
                .zip(&expected)
                .any(|(u, e)| u.expression.raw() != *e)
        {
            return Ok(false);
        }
        let types = crate::_project::project_sql_plan_results::order_types(item);
        for (position, r#use) in uses.iter().enumerate() {
            let position = position as i64;
            if !Arc::ptr_eq(&r#use.item, item)
                || r#use.position != position
                || !types
                    .get(&r#use.expression)
                    .is_some_and(|t| Arc::ptr_eq(t, &r#use.value_type))
            {
                return Ok(false);
            }
            let resolution = &r#use.resolution;
            match source {
                S::ProjectModuleSelectFact(s) => {
                    let Res::ProjectModuleSelectFact(verified) = resolution else {
                        return Ok(false);
                    };
                    if !Arc::ptr_eq(verified, s)
                        || !r#use.target.is(&T::SelectItem(s.item))
                        || !r#use.determination_target.is(&T::SelectItem(s.item))
                        || !Arc::ptr_eq(&r#use.value_type, &item.value_type)
                    {
                        return Ok(false);
                    }
                }
                S::ProjectNoJoinScalarExpression(s) => {
                    let Res::ProjectModuleExpressionReferenceFact(resolution) = resolution else {
                        return Ok(false);
                    };
                    if !Arc::ptr_eq(&resolution.owner, &owner)
                        || name_raw(&resolution.expression) != r#use.expression.raw()
                        || resolution.role
                            != pietto_project_core::py::Role::ProjectModuleOrderReferenceRole(
                                ProjectModuleOrderReferenceRole::OrderValue,
                            )
                        || resolution.container_ordinal != ordinal
                        || resolution.dependency_ordinal != position
                        || resolution.status != Status::Concrete
                    {
                        return Ok(false);
                    }
                    let target = match &resolution.input_field {
                        Some(field) => {
                            if !s
                                .input_schema
                                .fields
                                .values()
                                .any(|f| Arc::ptr_eq(f, field))
                            {
                                return Ok(false);
                            }
                            T::RowField(field.clone())
                        }
                        None => {
                            if resolution.let_candidates.len() != 1
                                || !s.let_scope.bindings.contains(&resolution.let_candidates[0])
                            {
                                return Ok(false);
                            }
                            T::LetBinding(resolution.let_candidates[0])
                        }
                    };
                    let determination = match &target {
                        T::LetBinding(binding) => T::Expression(ast.get(*binding).expression),
                        other => other.clone(),
                    };
                    if !r#use.target.is(&target) || !r#use.determination_target.is(&determination) {
                        return Ok(false);
                    }
                }
                S::ProjectConcreteJoinedNamespaceExpression(s) => {
                    let (resolution_id, determination, target, reference) = match resolution {
                        Res::ProjectJoinedLetReferenceResolution(r) => (
                            id(r),
                            T::LetValue(r.target.clone()),
                            T::LetOccurrence(r.target.occurrence.clone()),
                            &r.reference,
                        ),
                        Res::ProjectScalarReferenceResolution(r) => {
                            let target = r.target.clone().map_or(T::None, T::EnvironmentField);
                            (id(r), target.clone(), target, &r.reference)
                        }
                        _ => return Ok(false),
                    };
                    let at_position = usize::try_from(position)
                        .ok()
                        .and_then(|p| s.resolutions.get(p))
                        .map(|r| match r {
                            J::ProjectJoinedLetReferenceResolution(x) => id(x),
                            J::ProjectScalarReferenceResolution(x) => id(x),
                        });
                    if s.resolutions.len() != uses.len()
                        || at_position != Some(resolution_id)
                        || !r#use.determination_target.is(&determination)
                        || !r#use.target.is(&target)
                    {
                        return Ok(false);
                    }
                    let target_type = match resolution {
                        Res::ProjectJoinedLetReferenceResolution(r) => Some(&r.target.value_type),
                        Res::ProjectScalarReferenceResolution(r) => {
                            r.target.as_ref().map(|t| &t.value_type)
                        }
                        _ => None,
                    };
                    if name_raw(&reference.expression) != r#use.expression.raw()
                        || !Arc::ptr_eq(
                            &reference.environment,
                            &s.namespace.binding_environment.scalar_environment,
                        )
                        || !target_type.is_some_and(|t| Arc::ptr_eq(t, &r#use.value_type))
                    {
                        return Ok(false);
                    }
                    match resolution {
                        Res::ProjectJoinedLetReferenceResolution(r) => {
                            if !Arc::ptr_eq(&r.namespace, &s.namespace)
                                || !s
                                    .namespace
                                    .let_values
                                    .iter()
                                    .any(|v| Arc::ptr_eq(v, &r.target))
                            {
                                return Ok(false);
                            }
                        }
                        Res::ProjectScalarReferenceResolution(r) => {
                            let Some(target) = &r.target else {
                                return Ok(false);
                            };
                            if r.status != Status::Concrete
                                || target.position < 0
                                || r.candidates.len() != 1
                                || !Arc::ptr_eq(&r.candidates[0], target)
                                || !s
                                    .namespace
                                    .visible_fields()
                                    .iter()
                                    .any(|f| Arc::ptr_eq(f, target))
                            {
                                return Ok(false);
                            }
                            let (original_position, original_field, _) =
                                _source_field_parts(&target.source_field);
                            if target.position != original_position
                                || !Arc::ptr_eq(&target.evidence, &original_field)
                            {
                                return Ok(false);
                            }
                        }
                        _ => {}
                    }
                }
                _ => {
                    let same = match (resolution, source) {
                        (
                            Res::ProjectModuleClauseDependencyFact(a),
                            S::ProjectModuleClauseDependencyFact(b),
                        ) => Arc::ptr_eq(a, b),
                        (
                            Res::ProjectModuleWindowOutputFact(a),
                            S::ProjectModuleWindowOutputFact(b),
                        ) => Arc::ptr_eq(a, b),
                        (
                            Res::ProjectJoinedWindowInputBinding(a),
                            S::ProjectJoinedWindowInputBinding(b),
                        ) => Arc::ptr_eq(a, b),
                        (
                            Res::ProjectSelectedWindowResultBinding(a),
                            S::ProjectSelectedWindowResultBinding(b),
                        ) => Arc::ptr_eq(a, b),
                        _ => false,
                    };
                    if !same {
                        return Ok(false);
                    }
                    let (target, determination) = match source {
                        S::ProjectJoinedWindowInputBinding(s) => (
                            T::JoinedWindowInput(s.clone()),
                            s.stage_output.clone().map_or(T::None, T::StageOutput),
                        ),
                        S::ProjectModuleClauseDependencyFact(s) => {
                            let target = match at(&s.target_occurrences, 0)? {
                                pietto_project_core::py::SelectItemOrGroupByItem::SelectItem(x) => {
                                    T::SelectItem(*x)
                                }
                                pietto_project_core::py::SelectItemOrGroupByItem::GroupByItem(
                                    x,
                                ) => T::GroupByItem(*x),
                            };
                            (target.clone(), target)
                        }
                        S::ProjectModuleWindowOutputFact(s) => {
                            (T::WindowOutput(s.clone()), T::WindowOutput(s.clone()))
                        }
                        S::ProjectSelectedWindowResultBinding(s) => {
                            (T::SelectedWindow(s.clone()), T::SelectedWindow(s.clone()))
                        }
                        _ => return Ok(false),
                    };
                    if !r#use.target.is(&target) || !r#use.determination_target.is(&determination) {
                        return Ok(false);
                    }
                }
            }
        }
    }
    Ok(true)
}

/// py: `_project/project_sql_plan_verification.py:4867`
/// Check this supplied derivation; never search the FD graph for another proof.
pub fn _supplied_strict_proof(
    proof: &pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputDeterminationResult,
    properties: &pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
    seed_targets: &[pietto_project_core::_project::project_final_outputs::ProjectRetainedTarget],
    requested_targets: &[pietto_project_core::_project::project_final_outputs::ProjectRetainedTarget],
    target_index: &crate::_project::project_sql_plan_results::ClassTargetIndex,
) -> bool {
    use crate::_project::project_sql_plan_results::{ValueClassRef, class_targets};
    use pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputDeterminationStatus;
    use pietto_project_core::_project::project_row_keys::ProjectRowUniquenessStrength;
    use pietto_project_core::_project::project_value_fds::Mask;
    use std::collections::{HashMap, HashSet};
    if proof.status != ProjectIROutputDeterminationStatus::Proven {
        return false;
    }
    let index = &properties.fd_index;
    if properties
        .fields
        .iter()
        .enumerate()
        .any(|(position, field)| {
            field.field_position != position as i64 || !field.output.is(&properties.output)
        })
    {
        return false;
    }
    if index
        .universe
        .iter()
        .enumerate()
        .any(|(position, group)| index.positions.get(group) != Some(&(position as i64)))
        || index.positions.len() != index.universe.len()
    {
        return false;
    }
    let seed = class_targets(target_index, seed_targets);
    let requested = class_targets(target_index, requested_targets);
    if requested.iter().any(Option::is_none)
        || !Arc::ptr_eq(&proof.seed.index, index)
        || !Arc::ptr_eq(&proof.requested.index, index)
        || !Arc::ptr_eq(&proof.closure.seed, &proof.seed)
        || !Arc::ptr_eq(&proof.closure.classes.index, index)
    {
        return false;
    }
    let among = |targets: &[Option<ValueClassRef>]| -> Vec<ValueClassRef> {
        index
            .universe
            .iter()
            .filter(|group| targets.iter().flatten().any(|t| Arc::ptr_eq(t, group)))
            .cloned()
            .collect()
    };
    if !_same(&proof.seed.classes, &among(&seed))
        || !_same(&proof.requested.classes, &among(&requested))
    {
        return false;
    }
    let mut known: HashSet<usize> = proof.seed.classes.iter().map(id).collect();
    let universe: HashMap<usize, &ValueClassRef> = index
        .universe
        .iter()
        .map(|group| (id(group), group))
        .collect();
    if !_same(&index.universe, &properties.value_classes) || !_same(&index.facts, &properties.fds) {
        return false;
    }
    for step in &proof.closure.witness {
        let fact = &step.fact;
        if !index.facts.iter().any(|value| Arc::ptr_eq(value, fact))
            || fact.strength != ProjectRowUniquenessStrength::Strict
            || !index
                .strict_rules
                .iter()
                .any(|rule| Arc::ptr_eq(&rule.fact, fact))
            || index
                .lax_rules
                .iter()
                .any(|rule| Arc::ptr_eq(&rule.fact, fact))
            || !fact.output.is(&properties.output)
            || fact
                .determinants
                .iter()
                .any(|group| !known.contains(&id(group)))
        {
            return false;
        }
        let derived: Vec<ValueClassRef> = fact
            .dependents
            .iter()
            .filter(|group| !known.contains(&id(group)))
            .cloned()
            .collect();
        if !_same(&step.derived, &derived)
            || derived.is_empty()
            || fact
                .determinants
                .iter()
                .chain(&fact.dependents)
                .any(|group| {
                    !universe
                        .get(&id(group))
                        .is_some_and(|u| Arc::ptr_eq(u, group))
                })
        {
            return false;
        }
        known.extend(derived.iter().map(id));
    }
    let closure: Vec<ValueClassRef> = index
        .universe
        .iter()
        .filter(|group| known.contains(&id(group)))
        .cloned()
        .collect();
    if !_same(&proof.closure.classes.classes, &closure)
        || proof
            .requested
            .classes
            .iter()
            .any(|group| !known.contains(&id(group)))
    {
        return false;
    }
    [&proof.seed, &proof.requested, &proof.closure.classes]
        .iter()
        .all(|classes| {
            let mask = index
                .universe
                .iter()
                .enumerate()
                .filter(|(_, group)| classes.classes.iter().any(|m| Arc::ptr_eq(m, group)))
                .fold(Mask::default(), |mask, (i, _)| mask.add(&Mask::bit(i)));
            classes.mask == mask
        })
}

/// py: `_project/project_sql_plan_verification.py:4964`
pub fn _equivalence_links(
    ast: &Ast,
    distinct: &crate::_project::project_sql_plan_results::ProjectSQLDistinct,
    entry: &ProjectIRConcreteQueryBlockEntry,
    completed: &ProjectConcreteCompletedSemanticResult,
) -> Result<bool, Raised> {
    use pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceField;
    use pietto_project_core::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput as Selected;
    use pietto_project_core::py::TableDefOrQueryDef as R;
    // `entry.semantic_entry.row_domain`: only a completed query block has one.
    let ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(entry) = entry else {
        return Err(Raised::new("AttributeError", "row_domain"));
    };
    let source = &distinct.source;
    let semantic = &entry.semantic_entry;
    let owner = entry.owner();
    let (distinct_clause, select_items) =
        match crate::_project::project_sql_plan_windows::relation_definition(&owner.definition) {
            Some(R::TableDef(d)) => (ast.get(d).distinct_clause, ast.get(d).select_items.len()),
            Some(R::QueryDef(d)) => (ast.get(d).distinct_clause, ast.get(d).select_items.len()),
            None => return Err(Raised::new("AttributeError", "distinct_clause")),
        };
    // shortcut: the tuple identities `source.fields is semantic.fields` and
    // `equivalence.fields is source.fields` are compared element-wise (Rust copies tuples).
    if !semantic
        .row_domain
        .distinct
        .as_ref()
        .is_some_and(|d| Arc::ptr_eq(d, source))
        || !Arc::ptr_eq(&source.owner, &owner)
        || source.root != semantic.root
        || Some(source.clause) != distinct_clause
        || !_same(&source.fields, &semantic.fields)
        || !_same(&source.equivalence.fields, &source.fields)
        || !Arc::ptr_eq(&source.equivalence.types, &source.types)
        || !completed
            .semantic_result
            .module_type_source_resolutions
            .as_ref()
            .is_some_and(|t| Arc::ptr_eq(t, &source.types))
    {
        return Ok(false);
    }
    let fields = &source.equivalence.evidence;
    if source
        .fields
        .iter()
        .enumerate()
        .any(|(position, selected)| {
            !Arc::ptr_eq(&selected.owner, &owner)
                || selected.selected_output_ordinal != position as i64
                || selected.identity.field_position != position as i64
        })
    {
        return Ok(false);
    }
    if fields.is_empty()
        || fields.len() != source.fields.len()
        || fields.len() != select_items
        || distinct.global_input != source.global_input
        || !Arc::ptr_eq(&distinct.input_domain, &source.input_domain)
        || !Arc::ptr_eq(&distinct.origin, &source.origin)
        || !Arc::ptr_eq(&distinct.uniqueness, &source.uniqueness)
        || !source
            .uniqueness
            .distinct
            .upgrade()
            .is_some_and(|d| Arc::ptr_eq(&d, source))
        || !source.uniqueness.nulls_equal
        || !source
            .origin
            .witness
            .upgrade()
            .is_some_and(|d| Arc::ptr_eq(&d, source))
    {
        return Ok(false);
    }
    // (id, type_sources, field) of either selected class.
    let parts = |selected: &Selected| match selected {
        Selected::ProjectCompletedOutputField(s) => {
            (id(s), s.type_sources.clone(), s.field.clone())
        }
        Selected::ProjectRowEquivalenceInput(s) => (id(s), s.type_sources.clone(), s.field.clone()),
    };
    let mut pending: Vec<(Arc<ProjectRowEquivalenceField>, Selected)> = fields
        .iter()
        .zip(&source.fields)
        .map(|(value, selected)| {
            (
                value.clone(),
                Selected::ProjectCompletedOutputField(selected.clone()),
            )
        })
        .collect();
    let mut seen = std::collections::HashSet::new();
    let resolutions: std::collections::HashSet<usize> = source
        .types
        .environments
        .iter()
        .flat_map(|e| e.type_resolutions.iter().map(id))
        .collect();
    while let Some((value, selected)) = pending.pop() {
        let (selected_id, type_sources, field) = parts(&selected);
        if !seen.insert((id(&value), selected_id)) {
            continue;
        }
        // shortcut: `value.parents is selected.type_sources` is compared element-wise.
        if parts(&value.selected).0 != selected_id
            || !Arc::ptr_eq(&value.types, &source.types)
            || value.reason.is_some() && !untyped_none(&value)
            || !_same(&value.parents, &type_sources)
        {
            return Ok(false);
        }
        if value
            .resolution
            .as_ref()
            .is_some_and(|r| !resolutions.contains(&id(r)))
        {
            return Ok(false);
        }
        if let Some(field_def) = field.field_def {
            match &value.resolution {
                Some(resolution)
                    if resolution.reference.type_expr == ast.get(field_def).type_expr => {}
                _ => return Ok(false),
            }
        }
        if !_decimal_follows(&value, &field) {
            return Ok(false);
        }
        pending.extend(
            value
                .parents
                .iter()
                .map(|parent| (parent.clone(), parent.selected.clone())),
        );
    }
    Ok(true)
}

/// py: `_project/project_sql_plan_verification.py:5052`
pub fn _result_structure(ast: &Ast, plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan::{_operators, as_entry, strict_zip};
    use crate::_project::project_sql_plan_aggregation as aggregation;
    use crate::_project::project_sql_plan_expressions::{self as row, ProjectSQLStageKind};
    use crate::_project::project_sql_plan_results::KeyPlace as Place;
    use crate::_project::project_sql_plan_results::{
        self as results, ProjectSQLResultKind as Kind, ProjectSQLResultPort as Port,
        ProjectSQLResultPortKey as PortKey, ProjectSQLResultPortRole as Role,
    };
    use crate::_project::project_sql_plan_windows as windows;
    use crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c as Op;
    use ProjectSQLPlanRefKind as K;
    use pietto_ast::ast_nodes::Definition as D;
    use pietto_project_core::_project::project_final_outputs::{
        ProjectDistinctOrderProof as Proof, ProjectRelationOrderSource as OrderSource,
        ProjectRelationOrderingResult as Ordering, ProjectRetainedTarget as Target,
    };
    use pietto_qbir::_project::project_query_block_ir::{
        ProjectIRConcreteQueryBlockEntry as E, ProjectIRQueryBlockCardinality as Cardinality,
        ProjectIRQueryBlockOperatorEvidence as Evidence,
        ProjectIRQueryBlockSemanticFieldSource as FieldSource,
    };
    use std::collections::{HashMap, HashSet};
    type Ref = Arc<ProjectSQLPlanRef>;
    let key_error = || Raised::new("KeyError", "");
    // `take(name, count)`: the next `count` records of one inventory.
    fn take<'a, T>(values: &'a [T], cursor: &mut usize, count: usize) -> Result<&'a [T], Raised> {
        let start = *cursor;
        *cursor += count;
        let taken = window_of(values, start, count);
        if taken.len() != count {
            return Err(Raised::value_error("Incomplete result inventory"));
        }
        Ok(taken)
    }
    let refs = |ports: &[Arc<Port>]| ports.iter().map(|p| p.r#ref.clone()).collect::<Vec<_>>();
    let port_key = |key: &PortKey| match key {
        PortKey::Port(p) => Ident::Shared(id(p)),
        PortKey::Stage(k) => stage_key_ident(k),
        PortKey::OrderKey(item) => Ident::Node(item.raw()),
        PortKey::ValuesField(f) => Ident::Shared(id(f)),
        PortKey::SetField(f) => Ident::Shared(id(f)),
    };
    // `id(target)` of a retained target (`None` is Python's `None`, one shared id).
    let target_ident = |t: &Target| match t {
        Target::None => Ident::Shared(0),
        Target::EnvironmentField(x) => Ident::Shared(id(x)),
        Target::LetValue(x) => Ident::Shared(id(x)),
        Target::Expression(x) => Ident::Node(x.raw()),
        Target::RowField(x) => Ident::Shared(id(x)),
        Target::StageOutput(x) => Ident::Shared(id(x)),
        Target::SelectItem(x) => Ident::Node(x.raw()),
        Target::GroupByItem(x) => Ident::Node(x.raw()),
        Target::SelectedWindow(x) => Ident::Shared(id(x)),
        Target::WindowOutput(x) => Ident::Shared(id(x)),
        Target::CollectRead(x) => Ident::Shared(id(x)),
        Target::NestedCarry(x) => Ident::Shared(id(x)),
        Target::LetBinding(x) => Ident::Node(x.raw()),
        Target::LetOccurrence(x) => Ident::Shared(id(x)),
        Target::JoinedWindowInput(x) => Ident::Shared(id(x)),
        Target::ClauseDependency(x) => Ident::Shared(id(x)),
    };
    let same_targets =
        |a: &[Target], b: &[Target]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.is(y));
    // shortcut: Python compares the proof tuple by identity; Rust clones the enum, so its
    // members are compared by identity instead (same verdict for proofs read from one ProjectDistinct).
    let same_proof = |a: Option<&Proof>, b: Option<&Proof>| match (a, b) {
        (None, None) => true,
        (Some(Proof::Visible(i, s, r)), Some(Proof::Visible(j, t, q))) => {
            Arc::ptr_eq(i, j) && same_targets(s, t) && same_targets(r, q)
        }
        (Some(Proof::Determined(i, d)), Some(Proof::Determined(j, e))) => {
            Arc::ptr_eq(i, j) && Arc::ptr_eq(d, e)
        }
        _ => false,
    };
    let properties_id =
        |p: &crate::py::ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage| {
            union_id!(p; crate::py::ProjectIRQueryBlockResultPropertiesOrProjectIRPropertyStage {
                ProjectIRQueryBlockResultProperties, ProjectIRPropertyStage,
            })
        };
    let scope = &plan.scope;
    let orderings = results::order_index(&scope.completed)?;
    let key_values = results::projected_key_values(plan);
    let mut class_indexes: HashMap<usize, results::ClassTargetIndex> = HashMap::new();
    if !(_inventory(
        &plan.result_boundaries,
        |v| &v.r#ref,
        scope,
        K::ResultBoundary,
    ) && _inventory(&plan.result_ports, |v| &v.r#ref, scope, K::ResultPort)
        && _inventory(&plan.distincts, |v| &v.r#ref, scope, K::Distinct)
        && _inventory(&plan.quotient_fields, |v| &v.r#ref, scope, K::QuotientField)
        && _inventory(&plan.orders, |v| &v.r#ref, scope, K::Order)
        && _inventory(&plan.order_items, |v| &v.r#ref, scope, K::OrderItem)
        && _inventory(
            &plan.order_expressions,
            |v| &v.r#ref,
            scope,
            K::OrderExpression,
        )
        && _inventory(&plan.order_uses, |v| &v.r#ref, scope, K::OrderUse)
        && _inventory(
            &plan.hidden_order_requirements,
            |v| &v.r#ref,
            scope,
            K::HiddenOrderRequirement,
        )
        && _inventory(&plan.result_limits, |v| &v.r#ref, scope, K::ResultLimit)
        && _inventory(&plan.result_exports, |v| &v.r#ref, scope, K::ResultExport))
    {
        return Ok(false);
    }
    let (mut c_boundaries, mut c_ports, mut c_distincts, mut c_quotients, mut c_orders) =
        (0_usize, 0_usize, 0_usize, 0_usize, 0_usize);
    let (mut c_items, mut c_expressions, mut c_uses, mut c_hidden, mut c_limits, mut c_exports) =
        (0_usize, 0_usize, 0_usize, 0_usize, 0_usize, 0_usize);
    let projections: HashMap<Ref, Ref> = plan
        .projections
        .iter()
        .map(|p| (p.export.clone(), p.r#ref.clone()))
        .chain(
            plan.aggregate_projections
                .iter()
                .map(|p| (p.export.clone(), p.r#ref.clone())),
        )
        .chain(
            plan.window_projections
                .iter()
                .map(|p| (p.export.clone(), p.r#ref.clone())),
        )
        .chain(
            plan.collects
                .iter()
                .map(|p| (p.export.clone(), p.r#ref.clone())),
        )
        .collect();
    let blocks: HashMap<Ref, _> = plan
        .blocks
        .iter()
        .filter(|b| b.kind == ProjectSQLStageKind::Projection)
        .map(|b| (b.definition.clone(), b))
        .collect();
    let stage_ports: HashMap<Ref, _> = plan
        .stage_ports
        .iter()
        .map(|p| (p.r#ref.clone(), p))
        .collect();
    let set_bodies: HashMap<Ref, _> = plan
        .set_bodies
        .iter()
        .map(|b| (b.definition.clone(), b))
        .collect();
    let set_columns: HashMap<Ref, Ref> = plan
        .set_columns
        .iter()
        .map(|c| (c.r#ref.clone(), c.output.clone()))
        .collect();
    let values_bodies: HashMap<Ref, _> = plan
        .values_bodies
        .iter()
        .map(|b| (b.definition.clone(), b))
        .collect();
    let values_columns: HashMap<Ref, Ref> = plan
        .values_columns
        .iter()
        .map(|c| (c.r#ref.clone(), c.output.clone()))
        .collect();
    for definition in &plan.bindings.definitions {
        let entry = &definition.entry;
        let owner = entry.owner();
        let kind = ast.kind(occ_def_raw(&owner.definition));
        if !_KNOWN_DEFINITIONS.contains(&kind) {
            return Ok(false);
        }
        if matches!(
            kind,
            NodeKind::SetRelationDef
                | NodeKind::ValuesRelationDef
                | NodeKind::TableFunctionRelationDef
        ) {
            // (body ref, outputs, columns, column outputs, the entry's semantic fields as
            // (id, id of `.field`)).
            let (body_ref, body_outputs, body_columns, columns_by_ref, semantics): (
                &Ref,
                &[Ref],
                &[Ref],
                &HashMap<Ref, Ref>,
                Vec<(usize, usize)>,
            ) = if kind == NodeKind::SetRelationDef {
                let E::ProjectIRCompletedSetOperationOutput(e) = entry else {
                    return Ok(false);
                };
                let body = *set_bodies.get(&definition.r#ref).ok_or_else(key_error)?;
                let semantics = e
                    .semantic_entry
                    .fields
                    .iter()
                    .map(|f| (id(f), id(&f.field)))
                    .collect();
                (
                    &body.r#ref,
                    &body.outputs,
                    &body.columns,
                    &set_columns,
                    semantics,
                )
            } else {
                let E::ProjectIRCompletedValuesOutput(e) = entry else {
                    return Ok(false);
                };
                let body = *values_bodies.get(&definition.r#ref).ok_or_else(key_error)?;
                let semantics = e
                    .semantic_entry
                    .fields
                    .iter()
                    .map(|f| (id(f), id(&f.field)))
                    .collect();
                (
                    &body.r#ref,
                    &body.outputs,
                    &body.columns,
                    &values_columns,
                    semantics,
                )
            };
            let outputs = take(&plan.result_ports, &mut c_ports, definition.exports.len())?;
            if !_same(body_outputs, &refs(outputs)) || body_columns.len() != outputs.len() {
                return Ok(false);
            }
            for (i, (((port, canonical), column_ref), (semantic, field))) in outputs
                .iter()
                .zip(&definition.exports)
                .zip(body_columns)
                .zip(&semantics)
                .enumerate()
            {
                let column_output = columns_by_ref.get(column_ref).ok_or_else(key_error)?;
                if !Arc::ptr_eq(&port.definition, &definition.r#ref)
                    || !Arc::ptr_eq(&port.boundary, body_ref)
                    || port.role != Role::Output
                    || port.position != i as i64
                    || !port
                        .canonical
                        .as_ref()
                        .is_some_and(|c| Arc::ptr_eq(c, canonical))
                    || port_key(&port.key) != Ident::Shared(*semantic)
                    || type_evidence_id(&port.type_evidence) != *field
                    || !Arc::ptr_eq(&port.source, column_ref)
                    || !Arc::ptr_eq(column_output, &port.r#ref)
                {
                    return Ok(false);
                }
            }
            strict_zip(&[
                outputs.len(),
                definition.exports.len(),
                body_columns.len(),
                semantics.len(),
            ])?;
            let exports = take(&plan.result_exports, &mut c_exports, outputs.len())?;
            if exports.iter().zip(&definition.exports).zip(outputs).any(
                |((image, canonical), port)| {
                    !Arc::ptr_eq(&image.definition, &definition.r#ref)
                        || !Arc::ptr_eq(&image.canonical, canonical)
                        || !Arc::ptr_eq(&image.port, &port.r#ref)
                },
            ) {
                return Ok(false);
            }
            continue;
        }
        let (distinct_clause, order_by_clause, limit_clause) = match &owner.definition {
            OccDef::Definition(D::TableDef(x)) => {
                let d = ast.get(*x);
                (d.distinct_clause, d.order_by_clause, d.limit_clause)
            }
            OccDef::Definition(D::QueryDef(x)) => {
                let d = ast.get(*x);
                (d.distinct_clause, d.order_by_clause, d.limit_clause)
            }
            _ => continue,
        };
        if let Some(clause) = order_by_clause
            && ast.get(clause).items.iter().any(|item| {
                !_KNOWN_EXPRESSIONS.contains(&ast.kind(ast.get(*item).expression.raw()))
            })
        {
            return Ok(false);
        }
        let mut expected_kinds = Vec::new();
        if distinct_clause.is_some() {
            expected_kinds.push("distinct");
        }
        if order_by_clause.is_some() {
            expected_kinds.push("relation_ordering");
        }
        if limit_clause.is_some() {
            expected_kinds.push("limit");
        }
        let operators: Vec<Op> = _operators(&as_entry(entry))
            .into_iter()
            .filter(|op| {
                matches!(
                    operator_kind(op),
                    "distinct" | "relation_ordering" | "limit"
                )
            })
            .collect();
        if operators.iter().map(operator_kind).collect::<Vec<_>>() != expected_kinds {
            return Ok(false);
        }
        let projection = *blocks.get(&definition.r#ref).ok_or_else(key_error)?;
        let aggregate = aggregation::authority(ast, &scope.completed, entry)?;
        let aggregate = aggregate.as_deref();
        let rows = row::row_authority(ast, &scope.completed, entry)?;
        let window = windows::authority(entry)?;
        // `Ordering::None` is Python's `None` result.
        let order = results::ordering(entry, &orderings).filter(|o| !matches!(o, Ordering::None));
        let quotient = results::distinct(entry);
        if quotient.is_none() != distinct_clause.is_none()
            || (order_by_clause.is_some()
                && !_order_input_linkage(
                    ast,
                    order.as_ref(),
                    entry,
                    rows.as_ref(),
                    aggregate,
                    window.as_deref(),
                )?)
        {
            return Ok(false);
        }
        let mut pre_projection: HashMap<Ident, &Arc<row::ProjectSQLStagePort>> = HashMap::new();
        for p in &projection.inputs {
            let port = *stage_ports.get(p).ok_or_else(key_error)?;
            pre_projection.insert(stage_key_ident(&port.key), port);
        }
        // (source, canonical, key, id of the type evidence)
        let mut specs: Vec<(Ref, Option<Arc<ProjectSQLPort>>, Ident, usize)> = Vec::new();
        for p in &definition.exports {
            let source = projections.get(&p.r#ref).ok_or_else(key_error)?;
            specs.push((
                source.clone(),
                Some(p.clone()),
                Ident::Shared(id(p)),
                id(&p.field.evidence),
            ));
        }
        if let (Some(order), None) = (&order, &quotient) {
            let Ordering::ProjectRelationOrdering(order) = order else {
                return Err(Raised::new("AttributeError", "inputs"));
            };
            let inputs = order
                .inputs
                .as_ref()
                .ok_or_else(|| Raised::new("TypeError", "'NoneType' object is not iterable"))?;
            for item in &order.items {
                if results::key_place(ast, item, false) != Some(Place::Projected) {
                    continue;
                }
                specs.push((
                    key_values.get(&item.item).ok_or_else(key_error)?.clone(),
                    None,
                    Ident::Node(item.item.raw()),
                    id(&item.value_type),
                ));
            }
            let mut seen: HashSet<Option<Ident>> = HashSet::new();
            for (item, uses) in order.items.iter().zip(inputs) {
                if results::key_place(ast, item, false).is_some() {
                    continue;
                }
                for r#use in uses {
                    let key = results::order_key(r#use, aggregate)?
                        .as_ref()
                        .map(stage_key_ident);
                    if results::composition_order(r#use, aggregate)? || !seen.insert(key) {
                        continue;
                    }
                    let (Some(key), Some(source)) = (key, key.and_then(|k| pre_projection.get(&k)))
                    else {
                        return Err(key_error());
                    };
                    specs.push((
                        source.r#ref.clone(),
                        None,
                        key,
                        type_evidence_id(&source.type_evidence),
                    ));
                }
            }
        }
        let mut carried = take(&plan.result_ports, &mut c_ports, specs.len())?;
        for (i, (port, (source, canonical, key, evidence))) in
            carried.iter().zip(&specs).enumerate()
        {
            if !Arc::ptr_eq(&port.definition, &definition.r#ref)
                || !Arc::ptr_eq(&port.boundary, &projection.r#ref)
                || port.role != Role::Projection
                || port.position != i as i64
                || !Arc::ptr_eq(&port.source, source)
                || !same_option(&port.canonical, canonical)
                || port_key(&port.key) != *key
                || type_evidence_id(&port.type_evidence) != *evidence
            {
                return Ok(false);
            }
        }
        let mut predecessor = projection.r#ref.clone();
        let targets = results::selected_targets(ast, &scope.completed, entry)?;
        for (position, operator) in operators.iter().enumerate() {
            let boundary = &take(&plan.result_boundaries, &mut c_boundaries, 1)?[0];
            if !Arc::ptr_eq(&boundary.definition, &definition.r#ref)
                || boundary.position != position as i64
                || boundary.kind.value() != operator_kind(operator)
                || !Arc::ptr_eq(&boundary.predecessor, &predecessor)
                || operator_id(&boundary.operator) != operator_id(operator)
                || properties_id(&boundary.properties)
                    != properties_id(&results::result_properties(entry, operator)?)
            {
                return Ok(false);
            }
            let inputs = take(&plan.result_ports, &mut c_ports, carried.len())?;
            let visible: Vec<&Arc<Port>> =
                inputs.iter().filter(|p| p.canonical.is_some()).collect();
            let outputs = take(&plan.result_ports, &mut c_ports, visible.len())?;
            if !_same(&boundary.inputs, &refs(inputs))
                || !_same(&boundary.outputs, &refs(outputs))
                || visible.len() != definition.exports.len()
                || visible
                    .iter()
                    .zip(&definition.exports)
                    .any(|(p, e)| !p.canonical.as_ref().is_some_and(|c| Arc::ptr_eq(c, e)))
            {
                return Ok(false);
            }
            let carried_sources: Vec<&Arc<Port>> = carried.iter().collect();
            for (role, values, sources) in [
                (Role::Input, inputs, &carried_sources),
                (Role::Output, outputs, &visible),
            ] {
                for (i, (port, original)) in values.iter().zip(sources.iter()).enumerate() {
                    if !Arc::ptr_eq(&port.definition, &definition.r#ref)
                        || !Arc::ptr_eq(&port.boundary, &boundary.r#ref)
                        || port.role != role
                        || port.position != i as i64
                        || !Arc::ptr_eq(&port.source, &original.r#ref)
                        || !same_option(&port.canonical, &original.canonical)
                        || port_key(&port.key) != port_key(&original.key)
                        || type_evidence_id(&port.type_evidence)
                            != type_evidence_id(&original.type_evidence)
                    {
                        return Ok(false);
                    }
                }
            }
            match boundary.kind {
                Kind::Distinct => {
                    let Some(quotient) = &quotient else {
                        return Ok(false);
                    };
                    let value = &take(&plan.distincts, &mut c_distincts, 1)?[0];
                    let compared = matches!(operator, Op::ProjectIRQueryBlockOperatorOccurrence(o)
                        if matches!(&o.evidence, Evidence::ProjectIRDistinctComparison(c) if Arc::ptr_eq(c, &value.comparison)));
                    if !Arc::ptr_eq(&value.boundary, &boundary.r#ref)
                        || !_equivalence_links(ast, value, entry, &scope.completed)?
                        || !compared
                        || !Arc::ptr_eq(&value.comparison.semantic, quotient)
                        || inputs.len() != definition.exports.len()
                    {
                        return Ok(false);
                    }
                    let comparison = &value.comparison;
                    let projection_ops: Vec<Op> = _operators(&as_entry(entry))
                        .into_iter()
                        .filter(|op| operator_kind(op) == "final_projection")
                        .collect();
                    let fields = comparison.fields();
                    if projection_ops.len() != 1
                        || !matches!(&projection_ops[0], Op::ProjectIRQueryBlockOperatorOccurrence(o)
                            if Arc::ptr_eq(o, &comparison.input_output.row_shape.operator))
                        || fields.len() != quotient.fields.len()
                        || fields.iter().zip(&quotient.fields).any(|(field, selected)| {
                            !matches!(&field.semantic_source, FieldSource::ProjectCompletedOutputField(s) if Arc::ptr_eq(s, selected))
                                || !field
                                    .final_identity
                                    .as_ref()
                                    .is_some_and(|i| Arc::ptr_eq(i, &selected.identity))
                        })
                    {
                        return Ok(false);
                    }
                    let quotient_fields =
                        take(&plan.quotient_fields, &mut c_quotients, inputs.len())?;
                    if !_same(
                        &value.fields,
                        &quotient_fields
                            .iter()
                            .map(|f| f.r#ref.clone())
                            .collect::<Vec<_>>(),
                    ) {
                        return Ok(false);
                    }
                    let evidence = &quotient.equivalence.evidence;
                    for (i, (((field, incoming), outgoing), evidence)) in quotient_fields
                        .iter()
                        .zip(inputs)
                        .zip(outputs)
                        .zip(evidence)
                        .enumerate()
                    {
                        if !Arc::ptr_eq(&field.distinct, &value.r#ref)
                            || field.position != i as i64
                            || !Arc::ptr_eq(&field.canonical, at(&definition.exports, i)?)
                            || !Arc::ptr_eq(&field.input, &incoming.r#ref)
                            || !Arc::ptr_eq(&field.output, &outgoing.r#ref)
                            || !Arc::ptr_eq(&field.equivalence, evidence)
                        {
                            return Ok(false);
                        }
                    }
                    strict_zip(&[
                        quotient_fields.len(),
                        inputs.len(),
                        outputs.len(),
                        evidence.len(),
                    ])?;
                }
                Kind::Order => {
                    let Some(Ordering::ProjectRelationOrdering(order)) = &order else {
                        return Ok(false);
                    };
                    let Some(order_inputs) = &order.inputs else {
                        return Ok(false);
                    };
                    let value = &take(&plan.orders, &mut c_orders, 1)?[0];
                    if !Arc::ptr_eq(&value.boundary, &boundary.r#ref)
                        || !Arc::ptr_eq(&value.source, order)
                    {
                        return Ok(false);
                    }
                    if matches!(entry, E::ProjectIRCompletedQueryBlockOutput(_))
                        && !matches!(operator, Op::ProjectIRQueryBlockOperatorOccurrence(o)
                            if matches!(&o.evidence, Evidence::ProjectRelationOrdering(x) if Arc::ptr_eq(x, order)))
                    {
                        return Ok(false);
                    }
                    let mut visible_targets: HashMap<Ident, Vec<Ref>> = HashMap::new();
                    for (original_targets, port) in targets.iter().zip(inputs) {
                        for target in original_targets {
                            visible_targets
                                .entry(target_ident(target))
                                .or_default()
                                .push(port.r#ref.clone());
                        }
                    }
                    let helpers: HashMap<Ident, &Arc<Port>> = inputs
                        .iter()
                        .filter(|p| p.canonical.is_none())
                        .map(|p| (port_key(&p.key), p))
                        .collect();
                    let items = take(&plan.order_items, &mut c_items, order.items.len())?;
                    if !_same(
                        &value.items,
                        &items.iter().map(|i| i.r#ref.clone()).collect::<Vec<_>>(),
                    ) {
                        return Ok(false);
                    }
                    for (i, ((item, source), original_uses)) in
                        items.iter().zip(&order.items).zip(order_inputs).enumerate()
                    {
                        let proof = match &quotient {
                            None => None,
                            Some(quotient) => Some(py_index(&quotient.order_proofs, i as i64)?),
                        };
                        if !Arc::ptr_eq(&item.ordering, &value.r#ref)
                            || item.position != i as i64
                            || !Arc::ptr_eq(&item.source, source)
                            || !same_proof(item.determination.as_ref(), proof)
                        {
                            return Ok(false);
                        }
                        let mut requirement = None;
                        if let Some(proof) = proof {
                            if !Arc::ptr_eq(proof.item(), source) {
                                return Ok(false);
                            }
                            let mut visible_sources: Vec<Target> =
                                targets.iter().flatten().cloned().collect();
                            // An output that the key names is a value of the merged row.
                            if let OrderSource::ProjectModuleSelectFact(output) = &source.source {
                                let output = Target::SelectItem(output.item);
                                if !visible_targets.contains_key(&target_ident(&output)) {
                                    visible_sources.push(output);
                                }
                            }
                            let requested_sources: Vec<Target> = original_uses
                                .iter()
                                .map(|u| u.determination_target.clone())
                                .collect();
                            match proof {
                                Proof::Visible(_, shown, requested) => {
                                    if !same_targets(shown, &visible_sources)
                                        || !same_targets(requested, &requested_sources)
                                        || requested_sources.iter().any(|t| {
                                            (visible_sources.iter())
                                                .all(|v| target_ident(v) != target_ident(t))
                                        })
                                    {
                                        return Ok(false);
                                    }
                                }
                                Proof::Determined(_, determination) => {
                                    let Some(quotient) = &quotient else {
                                        return Ok(false);
                                    };
                                    let hidden =
                                        &take(&plan.hidden_order_requirements, &mut c_hidden, 1)?
                                            [0];
                                    let Some(properties) = results::proof_properties(quotient)
                                    else {
                                        return Ok(false);
                                    };
                                    let target_index =
                                        class_indexes.entry(id(&properties)).or_insert_with(|| {
                                            results::class_target_index(&properties)
                                        });
                                    // shortcut: `requirement.requested is proof[1].requested.classes`
                                    // compares the tuples element-wise (Rust copies the list).
                                    if !Arc::ptr_eq(&hidden.item, &item.r#ref)
                                        || !Arc::ptr_eq(&hidden.scope, &boundary.r#ref)
                                        || !Arc::ptr_eq(&hidden.source, source)
                                        || !Arc::ptr_eq(&hidden.proof, determination)
                                        || !Arc::ptr_eq(&hidden.properties, &properties)
                                        || !Arc::ptr_eq(&hidden.value_type, &source.value_type)
                                        || !_supplied_strict_proof(
                                            determination,
                                            &properties,
                                            &visible_sources,
                                            &requested_sources,
                                            target_index,
                                        )
                                        || !_same(
                                            &hidden.requested,
                                            &determination.requested.classes,
                                        )
                                    {
                                        return Ok(false);
                                    }
                                    let mut by_class: HashMap<usize, Vec<Ref>> = HashMap::new();
                                    for (original_targets, port) in targets.iter().zip(inputs) {
                                        for group in
                                            results::class_targets(target_index, original_targets)
                                                .into_iter()
                                                .flatten()
                                        {
                                            by_class
                                                .entry(id(&group))
                                                .or_default()
                                                .push(port.r#ref.clone());
                                        }
                                    }
                                    if hidden.determinants.len() != determination.seed.classes.len()
                                        || hidden
                                            .determinants
                                            .iter()
                                            .zip(&determination.seed.classes)
                                            .any(|((group, ports), expected)| {
                                                !Arc::ptr_eq(group, expected)
                                                    || !_same(
                                                        ports,
                                                        by_class
                                                            .get(&id(expected))
                                                            .map(Vec::as_slice)
                                                            .unwrap_or(&[]),
                                                    )
                                                    || ports.is_empty()
                                            })
                                        || hidden.input_images.len() != original_uses.len()
                                    {
                                        return Ok(false);
                                    }
                                    for ((r#use, image), original) in
                                        hidden.input_images.iter().zip(original_uses)
                                    {
                                        if !Arc::ptr_eq(r#use, original) {
                                            return Ok(false);
                                        }
                                        let key = results::order_key(original, aggregate)?;
                                        let previous = key
                                            .as_ref()
                                            .map(stage_key_ident)
                                            .and_then(|k| pre_projection.get(&k))
                                            .ok_or_else(key_error)?;
                                        if !Arc::ptr_eq(image, &previous.r#ref) {
                                            return Ok(false);
                                        }
                                    }
                                    requirement = Some(hidden);
                                }
                            }
                        }
                        let place = match requirement {
                            Some(_) => None,
                            None => results::key_place(ast, source, quotient.is_some()),
                        };
                        let key_port = match place {
                            Some(Place::Selected(position)) => Some(at(inputs, position)?),
                            Some(Place::Projected) => Some(
                                *helpers
                                    .get(&Ident::Node(source.item.raw()))
                                    .ok_or_else(key_error)?,
                            ),
                            None => None,
                        };
                        let original_uses: &[_] = match key_port {
                            Some(_) => &[],
                            None => original_uses,
                        };
                        let uses = take(&plan.order_uses, &mut c_uses, original_uses.len())?;
                        if !_same(
                            &item.uses,
                            &uses.iter().map(|u| u.r#ref.clone()).collect::<Vec<_>>(),
                        ) {
                            return Ok(false);
                        }
                        for (j, (r#use, original)) in uses.iter().zip(original_uses).enumerate() {
                            let expected_ports: Vec<Ref> = if quotient.is_some()
                                || results::composition_order(original, aggregate)?
                            {
                                if requirement.is_some() {
                                    Vec::new()
                                } else {
                                    visible_targets
                                        .get(&target_ident(&original.determination_target))
                                        .cloned()
                                        .unwrap_or_default()
                                }
                            } else {
                                let key = results::order_key(original, aggregate)?;
                                let helper = key
                                    .as_ref()
                                    .map(stage_key_ident)
                                    .and_then(|k| helpers.get(&k))
                                    .ok_or_else(key_error)?;
                                vec![helper.r#ref.clone()]
                            };
                            if requirement.is_none() && expected_ports.is_empty() {
                                return Ok(false);
                            }
                            if !Arc::ptr_eq(&r#use.item, &item.r#ref)
                                || r#use.position != j as i64
                                || !Arc::ptr_eq(&r#use.source, original)
                                || !Arc::ptr_eq(&r#use.scope, &boundary.r#ref)
                                || !_same(&r#use.ports, &expected_ports)
                                || r#use.requirement.as_ref().map(id)
                                    != requirement.map(|r| id(&r.r#ref))
                            {
                                return Ok(false);
                            }
                        }
                        let leaves: Vec<Expr> = match key_port {
                            Some(_) => vec![source.expression],
                            None => original_uses.iter().map(|u| u.expression).collect(),
                        };
                        let nodes = row::scalar_nodes(ast, source.expression, &leaves, &|_| false)?;
                        let expressions =
                            take(&plan.order_expressions, &mut c_expressions, nodes.len())?;
                        let by_expression: HashMap<NodeId, _> = expressions
                            .iter()
                            .map(|e| (e.expression.raw(), e))
                            .collect();
                        let by_use: HashMap<NodeId, _> = uses
                            .iter()
                            .map(|u| (u.source.expression.raw(), u))
                            .collect();
                        let value_ref = match (requirement, key_port) {
                            (Some(requirement), _) => &requirement.r#ref,
                            (None, Some(port)) => &port.r#ref,
                            (None, None) => &item.expression,
                        };
                        if by_expression.len() != nodes.len()
                            || !Arc::ptr_eq(&item.expression, &at(expressions, 0)?.r#ref)
                            || !Arc::ptr_eq(&item.value, value_ref)
                        {
                            return Ok(false);
                        }
                        let types = results::order_types(source);
                        for (j, (expression, node)) in expressions.iter().zip(&nodes).enumerate() {
                            let r#use = by_use.get(&node.raw());
                            let children: Vec<Ref> = match r#use {
                                Some(_) => Vec::new(),
                                None if key_port.is_some() => Vec::new(),
                                None => row::scalar_children(ast, *node, &|_| false)?
                                    .iter()
                                    .map(|child| {
                                        by_expression
                                            .get(&child.raw())
                                            .map(|e| e.r#ref.clone())
                                            .ok_or_else(key_error)
                                    })
                                    .collect::<Result<_, _>>()?,
                            };
                            if !Arc::ptr_eq(&expression.item, &item.r#ref)
                                || expression.position != j as i64
                                || expression.expression.raw() != node.raw()
                                || !types
                                    .get(node)
                                    .is_some_and(|t| Arc::ptr_eq(t, &expression.value_type))
                                || expression.value_type.kind != ValueTypeKind::Known
                                || !_same(&expression.operands, &children)
                                || expression.r#use.as_ref().map(id) != r#use.map(|u| id(&u.r#ref))
                                || !matches!(
                                    ast.kind(node.raw()),
                                    NodeKind::NameExpr
                                        | NodeKind::DottedNameExpr
                                        | NodeKind::LiteralExpr
                                        | NodeKind::ParameterRefExpr
                                        | NodeKind::UnaryExpr
                                        | NodeKind::BinaryExpr
                                        | NodeKind::ComparisonExpr
                                        | NodeKind::BetweenExpr
                                        | NodeKind::IsNullExpr
                                        | NodeKind::CallExpr
                                        | NodeKind::ConditionalExpr
                                        | NodeKind::MembershipExpr
                                        | NodeKind::CastExpr
                                )
                            {
                                return Ok(false);
                            }
                        }
                    }
                    strict_zip(&[items.len(), order.items.len(), order_inputs.len()])?;
                }
                Kind::Limit => {
                    let value = &take(&plan.result_limits, &mut c_limits, 1)?[0];
                    let source = &entry.active_properties().cardinality;
                    let Some(clause) = limit_clause else {
                        return Ok(false);
                    };
                    let expression = ast.get(clause).expression;
                    let Some((operand, limit)) = resolved_limit(ast, expression) else {
                        return Ok(false);
                    };
                    let expected = limit.unwrap_or(MAX_RELATION_LIMIT);
                    let source_id = source.as_ref().map(|c| {
                        union_id!(c; Cardinality { ProjectIRProvidedCardinalityUpperBound, ProjectRelationLimit })
                    });
                    let value_source_id = union_id!(&value.source; crate::py::ProjectRelationLimitOrProjectIRProvidedCardinalityUpperBound {
                        ProjectRelationLimit, ProjectIRProvidedCardinalityUpperBound,
                    });
                    if !Arc::ptr_eq(&value.boundary, &boundary.r#ref)
                        || Some(value_source_id) != source_id
                        || value.clause != clause
                        || value.operand != operand
                        || value.value != limit
                        || value.maximum != MAX_RELATION_LIMIT
                        || limit.is_none()
                            != value.parameter.as_ref().is_some_and(|read| {
                                read.verified(
                                    ast,
                                    &plan.parameters,
                                    &value.r#ref,
                                    &owner,
                                    expression,
                                )
                            })
                        || limit.is_some() && value.parameter.is_some()
                    {
                        return Ok(false);
                    }
                    let bound = match source {
                        Some(Cardinality::ProjectRelationLimit(s)) => {
                            let evidenced = matches!(operator, Op::ProjectIRQueryBlockOperatorOccurrence(o)
                                if matches!(&o.evidence, Evidence::ProjectRelationLimit(x) if Arc::ptr_eq(x, s)));
                            if !Arc::ptr_eq(&s.owner, &owner)
                                || s.clause != clause
                                || s.operand != value.operand
                                || s.value != value.value
                                || s.row_count_upper_bound != expected
                                || !evidenced
                            {
                                return Ok(false);
                            }
                            s.row_count_upper_bound
                        }
                        Some(Cardinality::ProjectIRProvidedCardinalityUpperBound(s)) => {
                            let facts = match entry {
                                E::ProjectIRReusedEffectiveOutput(e) => {
                                    Some(e.semantic_entry.fragment.semantic_facts())
                                }
                                E::ProjectIRReboundExistingOutput(e) => {
                                    Some(e.semantic_entry.fragment.semantic_facts())
                                }
                                _ => None,
                            };
                            if !facts.is_some_and(|f| Arc::ptr_eq(&s.evidence, &f))
                                || !Arc::ptr_eq(&s.evidence.owner, &owner)
                            {
                                return Ok(false);
                            }
                            s.upper_bound
                        }
                        None => return Ok(false),
                    };
                    if value.row_count_upper_bound != bound || bound != expected {
                        return Ok(false);
                    }
                }
            }
            carried = outputs;
            predecessor = boundary.r#ref.clone();
        }
        let exports = take(
            &plan.result_exports,
            &mut c_exports,
            definition.exports.len(),
        )?;
        for ((export, canonical), port) in exports.iter().zip(&definition.exports).zip(carried) {
            if !Arc::ptr_eq(&export.definition, &definition.r#ref)
                || !Arc::ptr_eq(&export.canonical, canonical)
                || !Arc::ptr_eq(&export.port, &port.r#ref)
            {
                return Ok(false);
            }
        }
        strict_zip(&[exports.len(), definition.exports.len(), carried.len()])?;
    }
    Ok(c_boundaries == plan.result_boundaries.len()
        && c_ports == plan.result_ports.len()
        && c_distincts == plan.distincts.len()
        && c_quotients == plan.quotient_fields.len()
        && c_orders == plan.orders.len()
        && c_items == plan.order_items.len()
        && c_expressions == plan.order_expressions.len()
        && c_uses == plan.order_uses.len()
        && c_hidden == plan.hidden_order_requirements.len()
        && c_limits == plan.result_limits.len()
        && c_exports == plan.result_exports.len())
}

/// py: `_project/project_sql_plan_verification.py:5608`
pub fn _result_origins_and_demands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    mut origin_position: usize,
    mut demand_position: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan::ProjectSQLDemand as D;
    use crate::_project::project_sql_plan_results::{self as results, Witness as W};
    let context = results::origin_context(plan);
    let witness_id = |w: &W| {
        union_id!(w; W {
            ProjectSQLResultBoundary, ProjectSQLResultPort, ProjectSQLDistinct, ProjectSQLQuotientField,
            ProjectSQLOrder, ProjectSQLOrderItem, ProjectSQLOrderExpression, ProjectSQLOrderUse,
            ProjectSQLHiddenOrderRequirement, ProjectSQLResultLimit, ProjectSQLResultExport,
        })
    };
    let witness_ref = |w: &W| -> Arc<ProjectSQLPlanRef> {
        match w {
            W::ProjectSQLResultBoundary(x) => x.r#ref.clone(),
            W::ProjectSQLResultPort(x) => x.r#ref.clone(),
            W::ProjectSQLDistinct(x) => x.r#ref.clone(),
            W::ProjectSQLQuotientField(x) => x.r#ref.clone(),
            W::ProjectSQLOrder(x) => x.r#ref.clone(),
            W::ProjectSQLOrderItem(x) => x.r#ref.clone(),
            W::ProjectSQLOrderExpression(x) => x.r#ref.clone(),
            W::ProjectSQLOrderUse(x) => x.r#ref.clone(),
            W::ProjectSQLHiddenOrderRequirement(x) => x.r#ref.clone(),
            W::ProjectSQLResultLimit(x) => x.r#ref.clone(),
            W::ProjectSQLResultExport(x) => x.r#ref.clone(),
        }
    };
    let witnesses = (plan
        .result_boundaries
        .iter()
        .cloned()
        .map(W::ProjectSQLResultBoundary))
    .chain(
        plan.result_ports
            .iter()
            .cloned()
            .map(W::ProjectSQLResultPort),
    )
    .chain(plan.distincts.iter().cloned().map(W::ProjectSQLDistinct))
    .chain(
        plan.quotient_fields
            .iter()
            .cloned()
            .map(W::ProjectSQLQuotientField),
    )
    .chain(plan.orders.iter().cloned().map(W::ProjectSQLOrder))
    .chain(plan.order_items.iter().cloned().map(W::ProjectSQLOrderItem))
    .chain(
        plan.order_expressions
            .iter()
            .cloned()
            .map(W::ProjectSQLOrderExpression),
    )
    .chain(plan.order_uses.iter().cloned().map(W::ProjectSQLOrderUse))
    .chain(
        plan.hidden_order_requirements
            .iter()
            .cloned()
            .map(W::ProjectSQLHiddenOrderRequirement),
    )
    .chain(
        plan.result_limits
            .iter()
            .cloned()
            .map(W::ProjectSQLResultLimit),
    )
    .chain(
        plan.result_exports
            .iter()
            .cloned()
            .map(W::ProjectSQLResultExport),
    );
    for witness in witnesses {
        let (definition, cause, antecedents, kind, provenance) =
            results::origin_parts(&witness, &context)?;
        let owner = context
            .definitions
            .get(&definition)
            .ok_or_else(|| Raised::new("KeyError", ""))?;
        let r#ref = witness_ref(&witness);
        let spec = witness_spec(
            &r#ref,
            role_of(&r#ref)?,
            provenance,
            id(owner),
            cause,
            witness_id(&witness),
            &antecedents,
        );
        let view = |demand: &D| match demand {
            D::ProjectSQLResultDemand(d) => Some(DemandView {
                r#ref: d.r#ref.clone(),
                subject: d.subject.clone(),
                kind: d.kind,
                witness: witness_id(&d.witness),
                origin: d.origin.clone(),
            }),
            _ => None,
        };
        if let Some(issue) =
            paired_witness(plan, origin_position, demand_position, spec, kind, view)?
        {
            return Ok(vec![issue]);
        }
        origin_position += 2;
        demand_position += 1;
    }
    _set_origins_and_demands(ast, plan, origin_position, demand_position)
}

/// `id()` of any completion-ledger entry.
fn completion_entry_id(
    entry: &pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
) -> usize {
    union_id!(entry; pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry {
        ProjectExistingEffectiveOutput, ProjectEffectiveOutputTerminal, ProjectCompletedEffectiveOutput,
        ProjectCompletedSetOutput, ProjectCompletedValuesOutput, ProjectEffectiveOutputCompletionTerminal,
    })
}

/// `id()` of a concrete effective-output entry.
fn concrete_effective_id(
    entry: &pietto_project_core::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry,
) -> usize {
    union_id!(entry; pietto_project_core::_project::project_final_outputs::ProjectConcreteEffectiveOutputEntry {
        ProjectExistingEffectiveOutput, ProjectCompletedEffectiveOutput, ProjectCompletedSetOutput,
        ProjectCompletedValuesOutput,
    })
}

/// `id()` of a base effective-output entry.
fn base_entry_id(
    entry: &pietto_project_core::_project::project_completion::ProjectEffectiveOutputEntry,
) -> usize {
    union_id!(entry; pietto_project_core::_project::project_completion::ProjectEffectiveOutputEntry {
        ProjectExistingEffectiveOutput, ProjectEffectiveOutputTerminal,
    })
}

/// py: `_project/project_sql_plan_verification.py:5670`
/// Check retained type-parent links iteratively, including UNION ALL's non-equality cases.
/// `entries` is Python's mixed map: `id(entry)` and `id(entry.owner)` both name the entry;
/// `resolutions` holds the ids of the type root's resolutions.
pub fn _set_type_evidence(
    ast: &Ast,
    evidence: &Arc<
        pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceField,
    >,
    completed: &ProjectConcreteCompletedSemanticResult,
    entries: &std::collections::HashMap<
        usize,
        pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry,
    >,
    identities: &std::collections::HashMap<
        (usize, i64),
        Arc<pietto_project_core::_project::model::ProjectModuleRowFieldIdentity>,
    >,
    resolutions: &std::collections::HashSet<usize>,
    checked: &mut std::collections::HashSet<usize>,
) -> Result<bool, Raised> {
    use pietto_project_core::_project::project_current_join_inputs::ProjectCurrentInputAuthority as A;
    use pietto_project_core::_project::project_final_outputs::{
        ProjectConcreteEffectiveOutputEntry as Source,
        ProjectEffectiveOutputCompletionEntry as Entry,
    };
    use pietto_project_core::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput as Selected;
    let mut pending = vec![(evidence.clone(), false)];
    let mut active = std::collections::HashSet::new();
    let types = &completed.semantic_result.module_type_source_resolutions;
    while let Some((value, closing)) = pending.pop() {
        if closing {
            active.remove(&id(&value));
            checked.insert(id(&value));
            continue;
        }
        if active.contains(&id(&value)) {
            return Ok(false);
        }
        if checked.contains(&id(&value)) {
            continue;
        }
        if !types.as_ref().is_some_and(|t| Arc::ptr_eq(&value.types, t))
            || !(value.type_concrete() || untyped_none(&value))
        {
            return Ok(false);
        }
        let (selected_type_sources, selected_field) = match &value.selected {
            Selected::ProjectRowEquivalenceInput(selected) => {
                let A::ProjectEffectiveJoinInputAuthority(authority) = &selected.authority;
                let source = &authority.entry;
                let source_id = concrete_effective_id(source);
                if !Arc::ptr_eq(&authority.completion, &completed.completion)
                    || !entries
                        .get(&source_id)
                        .is_some_and(|e| completion_entry_id(e) == source_id)
                {
                    return Ok(false);
                }
                let Ok(position) = usize::try_from(selected.field_position) else {
                    return Ok(false);
                };
                // (`original.field` or `.evidence`, `original.type_sources`); None past the end.
                let original = match source {
                    Source::ProjectExistingEffectiveOutput(s) => s
                        .properties
                        .fields
                        .get(position)
                        .map(|o| (o.evidence.clone(), Vec::new())),
                    Source::ProjectCompletedEffectiveOutput(s) => s
                        .fields
                        .get(position)
                        .map(|o| (o.field.clone(), o.type_sources.clone())),
                    Source::ProjectCompletedSetOutput(s) => s
                        .fields
                        .get(position)
                        .map(|o| (o.field.clone(), o.type_sources())),
                    Source::ProjectCompletedValuesOutput(s) => s
                        .fields
                        .get(position)
                        .map(|o| (o.field.clone(), o.type_sources())),
                };
                let Some((original_field, parents)) = original else {
                    return Ok(false);
                };
                // shortcut: `selected.original is original` is not checked: pietto-project-core
                // types `ProjectRowEquivalenceInput.original` as an opaque `Object`; upgrade once typed.
                let identity = identities
                    .get(&(source_id, selected.field_position))
                    .ok_or_else(|| Raised::new("KeyError", ""))?;
                if !Arc::ptr_eq(&selected.field, &original_field)
                    || !Arc::ptr_eq(&selected.identity, identity)
                    || !_same(&selected.type_sources, &parents)
                {
                    return Ok(false);
                }
                (&selected.type_sources, &selected.field)
            }
            Selected::ProjectCompletedOutputField(selected) => {
                let found = match entries.get(&id(&selected.owner)) {
                    Some(Entry::ProjectCompletedEffectiveOutput(source)) => {
                        source.fields.iter().any(|f| Arc::ptr_eq(f, selected))
                    }
                    _ => false,
                };
                if !found {
                    return Ok(false);
                }
                (&selected.type_sources, &selected.field)
            }
        };
        // shortcut: `value.parents is selected.type_sources` is compared element-wise (Rust copies
        // the tuple); upgrade if a builder ever shares a different tuple of the same members.
        if !_same(&value.parents, selected_type_sources) {
            return Ok(false);
        }
        if value
            .resolution
            .as_ref()
            .is_some_and(|r| !resolutions.contains(&id(r)))
        {
            return Ok(false);
        }
        if let Some(field_def) = selected_field.field_def {
            match &value.resolution {
                Some(resolution)
                    if resolution.reference.type_expr == ast.get(field_def).type_expr => {}
                _ => return Ok(false),
            }
        }
        if !_decimal_follows(&value, selected_field) {
            return Ok(false);
        }
        active.insert(id(&value));
        pending.push((value.clone(), true));
        pending.extend(
            value
                .parents
                .iter()
                .rev()
                .map(|parent| (parent.clone(), false)),
        );
    }
    Ok(true)
}

/// Whether the size of a Decimal is that of its declaration, the computed one of `field`, or one
/// that holds each parent's values.
fn _decimal_follows(
    value: &pietto_project_core::_project::project_row_equivalence::ProjectRowEquivalenceField,
    field: &pietto_project_core::_project::model::ProjectRowField,
) -> bool {
    let Some(decimal) = &value.decimal else {
        return true;
    };
    if value.parents.is_empty() {
        return value.decimal_type_expr.is_some()
            || (field.resolved_type.digits.0).is_some_and(|digits| {
                (digits.precision, digits.scale) == (decimal.precision, decimal.scale)
            });
    }
    // The digits of each parent, 19 for an Int; one that is only None has none.
    let int = |parent: &ProjectRowEquivalenceField| {
        let own = &selected_field(&parent.selected).resolved_type;
        own.name == "Int" && own.kind == ProjectResolvedTypeKind::Builtin
    };
    let parents: Option<Vec<_>> = (value.parents.iter())
        .filter(|parent| !untyped_none(parent))
        .map(|parent| match &parent.decimal {
            Some(own) => Some((own.precision - own.scale, own.scale, own.precision)),
            None => int(parent).then_some((19, 0, 19)),
        })
        .collect();
    parents.is_some_and(|parents| {
        let most = |part: fn(&(i64, i64, i64)) -> i64| parents.iter().map(part).max();
        let (whole, places, widest) = (most(|own| own.0), most(|own| own.1), most(|own| own.2));
        let (Some(whole), Some(places), Some(widest)) = (whole, places, widest) else {
            return false;
        };
        decimal.scale == places && decimal.precision == (whole + places).min(widest.max(38))
    })
}

/// py: `_project/project_sql_plan_verification.py:5765`
pub fn _set_structure(ast: &Ast, plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_results::ProjectSQLResultPortKey as Key;
    use ProjectSQLPlanRefKind as K;
    use pietto_ast::ast_nodes::{SetOperationKind, SetOperationQuantifier};
    use pietto_project_core::_project::model::ProjectRowResultRole;
    use pietto_project_core::_project::project_final_outputs::ProjectEffectiveOutputCompletionEntry as Entry;
    use pietto_project_core::py::ProjectCompletedOutputFieldOrProjectRowEquivalenceInput as Selected;
    use pietto_project_core::py::ProjectResolvedModuleRelationReferenceOrProjectRelationBindingOccurrenceEtc16094c as Evidence;
    use pietto_qbir::_project::project_query_block_ir::{
        ProjectIRQueryBlockOperatorEvidence as OpEvidence,
        ProjectIRQueryBlockSemanticFieldSource as FieldSource,
    };
    let scope_ref = &plan.scope;
    if !(_inventory(&plan.set_bodies, |v| &v.r#ref, scope_ref, K::SetBody)
        && _inventory(&plan.set_operands, |v| &v.r#ref, scope_ref, K::SetOperand)
        && _inventory(&plan.set_inputs, |v| &v.r#ref, scope_ref, K::SetInput)
        && _inventory(&plan.set_columns, |v| &v.r#ref, scope_ref, K::SetColumn))
    {
        return Ok(false);
    }
    if plan.bindings.definitions.iter().any(|d| {
        !_KNOWN_DEFINITIONS.contains(&ast.kind(occ_def_raw(&entry_owner(&d.entry).definition)))
    }) {
        return Ok(false);
    }
    let definitions: Vec<_> = plan
        .bindings
        .definitions
        .iter()
        .filter(|d| {
            matches!(
                entry_owner(&d.entry).definition,
                OccDef::Definition(Definition::SetRelationDef(_))
            )
        })
        .collect();
    if plan.set_bodies.len() != definitions.len() {
        return Ok(false);
    }
    let completed = &plan.scope.completed;
    let by_entry: std::collections::HashMap<usize, _> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (entry_id(&d.entry), d))
        .collect();
    let uses: std::collections::HashMap<usize, _> = plan
        .input_uses
        .iter()
        .map(|u| (edge_id(&u.edge), u))
        .collect();
    let terminals = crate::_project::project_sql_plan_results::terminal_index(plan)?;
    let result_ports: indexmap::IndexMap<_, _> =
        plan.result_ports.iter().map(|p| (&p.r#ref, p)).collect();
    let ledger = &completed.effective_outputs.entries;
    let mut entries: std::collections::HashMap<usize, Entry> = ledger
        .iter()
        .map(|e| (completion_entry_id(e), e.clone()))
        .collect();
    entries.extend(ledger.iter().map(|e| (id(&e.owner()), e.clone())));
    let identities: std::collections::HashMap<(usize, i64), _> = plan
        .bindings
        .definitions
        .iter()
        .flat_map(|d| {
            let semantic = d.entry.semantic_entry_id();
            d.exports
                .iter()
                .enumerate()
                .map(move |(i, port)| ((semantic, i as i64), port.identity.clone()))
        })
        .collect();
    let Some(type_root) = &completed.semantic_result.module_type_source_resolutions else {
        return Ok(false);
    };
    let resolutions: std::collections::HashSet<usize> = type_root
        .environments
        .iter()
        .flat_map(|e| e.type_resolutions.iter().map(id))
        .collect();
    let mut checked_types = std::collections::HashSet::new();
    let completion = &completed.completion;
    let scheduled: Vec<_> = completion
        .topology
        .blocked_owners
        .iter()
        .chain(&completion.schedule)
        .collect();
    let positions: std::collections::HashMap<usize, usize> = scheduled
        .iter()
        .enumerate()
        .map(|(i, owner)| (id(owner), i))
        .collect();
    let actual_by_owner: std::collections::HashMap<usize, &Entry> =
        ledger.iter().map(|e| (id(&e.owner()), e)).collect();
    let (mut operand_cursor, mut input_cursor, mut column_cursor) = (0, 0, 0);
    for (body, definition) in plan.set_bodies.iter().zip(&definitions) {
        let ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedSetOperationOutput(entry) =
            &definition.entry
        else {
            return Ok(false);
        };
        let semantic = &entry.semantic_entry;
        let operation = &semantic.root;
        let owner = entry.owner();
        let OccDef::Definition(Definition::SetRelationDef(authored)) = owner.definition else {
            return Ok(false);
        };
        let ast_body = ast.get(ast.get(authored).body);
        let scope = &operation.scope;
        let properties = &entry.active_properties;
        let (kind, quantifier) = (body.kind, body.quantifier);
        if !Arc::ptr_eq(&body.definition, &definition.r#ref)
            || !Arc::ptr_eq(&body.source, entry)
            || !Arc::ptr_eq(&body.operation, operation)
            || !Arc::ptr_eq(&operation.owner, &owner)
            || !Arc::ptr_eq(&scope.completion, completion)
            || base_entry_id(&scope.base_entry) != base_entry_id(&semantic.base_entry())
            || !completion.entries.iter().any(|c| base_entry_id(c) == base_entry_id(&scope.base_entry))
            || kind != ast_body.kind
            || Some(quantifier) != ast_body.quantifier
            || body.multiplicity != operation.multiplicity
            || body.multiplicity.value() != format!("{}_{}", kind.value(), quantifier.value())
            || body.fold != "source_order_left_fold"
            || body.requires_equivalence != operation.requires_equivalence
            || body.requires_equivalence
                != ((kind, quantifier) != (SetOperationKind::Union, SetOperationQuantifier::All))
            || body.full_row_unique != operation.full_row_unique
            || body.full_row_unique != (quantifier == SetOperationQuantifier::Distinct)
            || !Arc::ptr_eq(&body.row_domain, &semantic.row_domain)
            || !Arc::ptr_eq(&body.properties, properties)
            || !same_option(&body.uniqueness, &semantic.uniqueness)
            || body.uniqueness.is_none() == body.full_row_unique
            || properties.ordering.is_some()
            || properties.cardinality.is_some()
            || properties.output().py_id() != id(&entry.active_output)
            || !matches!(&entry.operator.evidence, OpEvidence::ProjectCompletedSetOutput(e) if Arc::ptr_eq(e, semantic))
            || operator_kind(&crate::py::ProjectIRLogicalOperatorOccurrenceOrProjectIRQueryBlockOperatorOccurrenceEtcacc49c::ProjectIRQueryBlockOperatorOccurrence(entry.operator.clone())) != "set_operation"
            || !Arc::ptr_eq(&entry.active_output.row_shape.operator, &entry.operator)
        {
            return Ok(false);
        }
        if let Some(uniqueness) = &body.uniqueness
            && (!uniqueness
                .output
                .upgrade()
                .is_some_and(|o| Arc::ptr_eq(&o, semantic))
                || !uniqueness.nulls_equal)
        {
            return Ok(false);
        }
        match &body.row_domain.set_origin {
            Some(origin)
                if Arc::ptr_eq(&origin.witness, operation)
                    && body.row_domain.kind.value() == "set" => {}
            _ => return Ok(false),
        }
        let position = *positions
            .get(&id(&owner))
            .ok_or_else(|| Raised::new("KeyError", ""))?;
        let mut expected_available = Vec::new();
        for scheduled_owner in &scheduled[..position.min(scheduled.len())] {
            expected_available.push(completion_entry_id(
                actual_by_owner
                    .get(&id(scheduled_owner))
                    .ok_or_else(|| Raised::new("KeyError", ""))?,
            ));
        }
        if !scope
            .available
            .iter()
            .map(completion_entry_id)
            .eq(expected_available)
            || scope.references.len() != operation.uses.len()
            || scope
                .references
                .iter()
                .zip(&operation.uses)
                .any(|(r, u)| !Arc::ptr_eq(r, &u.resolution))
        {
            return Ok(false);
        }
        let dependencies = semantic.dependencies();
        let (arity, width) = (ast_body.operands.len(), definition.exports.len());
        if arity < 2
            || operation.uses.len() != arity
            || entry.operands.len() != arity
            || dependencies.len() != arity
            || operation.columns.len() != width
            || semantic.fields.len() != width
            || body.columns.len() != width
            || body.outputs.len() != width
        {
            return Ok(false);
        }
        let operands = window_of(&plan.set_operands, operand_cursor, arity);
        operand_cursor += arity;
        if operands.len() != arity
            || body.operands.len() != arity
            || body
                .operands
                .iter()
                .zip(operands)
                .any(|(a, o)| !Arc::ptr_eq(a, &o.r#ref))
        {
            return Ok(false);
        }
        let mut input_rows = Vec::new();
        for (i, ((((operand, image), original), source_ast), dependency)) in operands
            .iter()
            .zip(&entry.operands)
            .zip(&operation.uses)
            .zip(&ast_body.operands)
            .zip(&dependencies)
            .enumerate()
        {
            let r#use = uses.get(&id(image)).copied();
            let producer = by_entry.get(&entry_id(&image.producer)).copied();
            let authority = &original.authority;
            let reference = &original.resolution.reference;
            let (Some(r#use), Some(producer)) = (r#use, producer) else {
                return Ok(false);
            };
            let producer_owner = image.producer.owner();
            if !Arc::ptr_eq(&operand.body, &body.r#ref)
                || operand.position != i as i64
                || !Arc::ptr_eq(&operand.source, image)
                || !Arc::ptr_eq(&operand.r#use, r#use)
                || !Arc::ptr_eq(&operand.producer, &producer.r#ref)
                || !Arc::ptr_eq(&r#use.producer, &producer.r#ref)
                || !Arc::ptr_eq(&r#use.consumer, &definition.r#ref)
                || !Arc::ptr_eq(&r#use.dependency, dependency)
                || edge_id(&r#use.edge) != id(image)
                || !Arc::ptr_eq(&image.source, original)
                || !Arc::ptr_eq(&original.scope, scope)
                || !Arc::ptr_eq(&original.dependency, dependency)
                || !matches!(&dependency.evidence, Evidence::ProjectResolvedSetOperand(e) if Arc::ptr_eq(e, &original.resolution))
                || dependency.dependency_ordinal != i as i64
                || !Arc::ptr_eq(&reference.owner, &owner)
                || reference.operand != *source_ast
                || reference.operand_ordinal != i as i64
                || concrete_effective_id(&authority.entry) != image.producer.semantic_entry_id()
                || !Arc::ptr_eq(&authority.owner, &producer_owner)
                || !Arc::ptr_eq(&authority.completion, completion)
                || !original
                    .resolution
                    .target_symbol()
                    .is_some_and(|s| Arc::ptr_eq(&s, &r#use.binding))
                || !Arc::ptr_eq(&r#use.binding.target_occurrence, &producer_owner)
                || !Arc::ptr_eq(
                    &image.r#use.output,
                    &image.producer.active_output_occurrence(),
                )
                || !Arc::ptr_eq(&image.r#use.slot.consumer, &entry.operator.node)
                || image.r#use.slot.input_ordinal != i as i64
                || original.fields.len() != width
                || r#use.ports.len() != width
                || producer.exports.len() != width
            {
                return Ok(false);
            }
            let local = window_of(&plan.set_inputs, input_cursor, width);
            input_cursor += width;
            if local.len() != width
                || operand.fields.len() != width
                || operand
                    .fields
                    .iter()
                    .zip(local)
                    .any(|(a, f)| !Arc::ptr_eq(a, &f.r#ref))
            {
                return Ok(false);
            }
            for (j, (((field_image, binding), canonical), evidence)) in local
                .iter()
                .zip(&r#use.ports)
                .zip(&producer.exports)
                .zip(&original.fields)
                .enumerate()
            {
                let Selected::ProjectRowEquivalenceInput(selected) = &evidence.selected else {
                    return Ok(false);
                };
                let pietto_project_core::_project::project_current_join_inputs::ProjectCurrentInputAuthority::ProjectEffectiveJoinInputAuthority(selected_authority) = &selected.authority;
                let terminal = terminals.get(&canonical.r#ref).map(|t| {
                    union_id!(t; crate::py::ProjectSQLPortOrProjectSQLResultPort { ProjectSQLPort, ProjectSQLResultPort })
                });
                let field_terminal = union_id!(&field_image.terminal; crate::py::ProjectSQLPortOrProjectSQLResultPort {
                    ProjectSQLPort, ProjectSQLResultPort,
                });
                if !Arc::ptr_eq(&field_image.operand, &operand.r#ref)
                    || field_image.position != j as i64
                    || !Arc::ptr_eq(&field_image.binding, binding)
                    || !same_option(&binding.producer_port, &Some(canonical.r#ref.clone()))
                    || terminal != Some(field_terminal)
                    || !Arc::ptr_eq(&field_image.evidence, evidence)
                    || !Arc::ptr_eq(selected_authority, authority)
                    || selected.field_position != j as i64
                    || !Arc::ptr_eq(&selected.identity, &canonical.identity)
                    || !Arc::ptr_eq(&selected.field, &canonical.field.evidence)
                    || (body.requires_equivalence
                        && evidence.reason.is_some()
                        && !untyped_none(evidence))
                    || !_set_type_evidence(
                        ast,
                        evidence,
                        completed,
                        &entries,
                        &identities,
                        &resolutions,
                        &mut checked_types,
                    )?
                {
                    return Ok(false);
                }
            }
            input_rows.push(local);
        }
        let columns = window_of(&plan.set_columns, column_cursor, width);
        column_cursor += width;
        if columns.len() != width
            || body.columns.len() != width
            || body
                .columns
                .iter()
                .zip(columns)
                .any(|(a, c)| !Arc::ptr_eq(a, &c.r#ref))
        {
            return Ok(false);
        }
        let ir_fields = &entry.active_output.row_shape.fields;
        crate::_project::project_sql_plan::strict_zip(&[
            columns.len(),
            operation.columns.len(),
            semantic.fields.len(),
            definition.exports.len(),
            ir_fields.len(),
        ])?;
        for (i, ((((column, source), field_image), canonical), ir_field)) in columns
            .iter()
            .zip(&operation.columns)
            .zip(&semantic.fields)
            .zip(&definition.exports)
            .zip(ir_fields)
            .enumerate()
        {
            let members = input_rows
                .iter()
                .map(|fields| at(fields, i).map(|f| f.r#ref.clone()))
                .collect::<Result<Vec<_>, _>>()?;
            let evidence = operation
                .uses
                .iter()
                .map(|u| at(&u.fields, i).cloned())
                .collect::<Result<Vec<_>, _>>()?;
            let output = *result_ports
                .get(&column.output)
                .ok_or_else(|| Raised::new("KeyError", ""))?;
            let first = at(&evidence, 0)?;
            let Selected::ProjectRowEquivalenceInput(first_selected) = &first.selected else {
                // Unreachable: the operand loop refused any other selected class.
                return Ok(false);
            };
            let value_inputs: &[_] = if kind == SetOperationKind::Except {
                &members[..members.len().min(1)]
            } else {
                &members
            };
            if !Arc::ptr_eq(&column.body, &body.r#ref)
                || column.position != i as i64
                || !Arc::ptr_eq(&column.source, source)
                || source.position != i as i64
                || source.kind != kind
                // shortcut: `source.uses is operation.uses` is compared element-wise (Rust copies the tuple).
                || !_same(&source.uses, &operation.uses)
                || !_same(&source.inputs, &evidence)
                || !Arc::ptr_eq(&column.semantic, field_image)
                || !Arc::ptr_eq(&column.field, &canonical.field)
                || !_same(&column.inputs, &members)
                || !_same(&column.value_inputs, value_inputs)
                || !output.canonical.as_ref().is_some_and(|c| Arc::ptr_eq(c, canonical))
                || !matches!(&output.key, Key::SetField(k) if Arc::ptr_eq(k, field_image))
                || !Arc::ptr_eq(&output.source, &column.r#ref)
                || !Arc::ptr_eq(&output.boundary, &body.r#ref)
                || !Arc::ptr_eq(at(&body.outputs, i)?, &output.r#ref)
                || !Arc::ptr_eq(&field_image.root, operation)
                || !Arc::ptr_eq(&field_image.source, source)
                || !Arc::ptr_eq(&field_image.owner, &owner)
                || field_image.output_position != i as i64
                || !Arc::ptr_eq(&field_image.identity, &canonical.identity)
                || Arc::ptr_eq(&field_image.identity, &first_selected.identity)
                || field_image.output_name != first_selected.identity.name
                || !Arc::ptr_eq(&field_image.identity.owner.identity, &owner.identity)
                || !Arc::ptr_eq(&field_image.field, &canonical.field.evidence)
                || !Arc::ptr_eq(&field_image.field.resolved_type, &source.resolved_type)
                || field_image.field.nullability != source.nullability
                || canonical.field.effective_nullability != source.nullability
                || field_image.field.result_role != ProjectRowResultRole::OrdinaryRowValue
                || !_same(&field_image.type_sources(), &source.inputs)
                || !matches!(&ir_field.semantic_source, FieldSource::ProjectCompletedSetOutputField(f) if Arc::ptr_eq(f, field_image))
                || !ir_field.final_identity.as_ref().is_some_and(|f| Arc::ptr_eq(f, &field_image.identity))
                || !Arc::ptr_eq(&ir_field.evidence, &field_image.field)
                || column_type(&evidence).ok().as_ref() != Some(&*source.resolved_type)
            {
                return Ok(false);
            }
        }
    }
    Ok(operand_cursor == plan.set_operands.len()
        && input_cursor == plan.set_inputs.len()
        && column_cursor == plan.set_columns.len())
}

/// py: `_project/project_sql_plan_verification.py:6099`
pub fn _set_origins_and_demands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    mut origin_position: usize,
    mut demand_position: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan::ProjectSQLDemand as D;
    use crate::_project::project_sql_plan_sets::{self as sets, Witness as W};
    let context = sets::origin_context(plan);
    let owners = definition_owners(plan);
    let witnesses = (plan.set_bodies.iter().cloned().map(W::ProjectSQLSetBody))
        .chain(
            plan.set_operands
                .iter()
                .cloned()
                .map(W::ProjectSQLSetOperand),
        )
        .chain(plan.set_inputs.iter().cloned().map(W::ProjectSQLSetInput))
        .chain(plan.set_columns.iter().cloned().map(W::ProjectSQLSetColumn));
    for witness in witnesses {
        let (definition, cause, antecedents, provenance, kinds) =
            sets::origin_parts(ast, &witness, &context)?;
        let r#ref = match &witness {
            W::ProjectSQLSetBody(x) => &x.r#ref,
            W::ProjectSQLSetOperand(x) => &x.r#ref,
            W::ProjectSQLSetInput(x) => &x.r#ref,
            W::ProjectSQLSetColumn(x) => &x.r#ref,
        };
        let owner = id(key(&owners, &definition)?);
        let evidence = evidence_id(&ProjectSQLOriginEvidence::Witness2(witness.clone()));
        let origin = at(&plan.origins, origin_position)?;
        let spec = witness_spec(
            r#ref,
            role_of(r#ref)?,
            provenance,
            owner,
            cause,
            evidence,
            &antecedents,
        );
        if !_origin_matches(origin, &spec, &plan.scope, origin_position) {
            return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
        }
        origin_position += 1;
        for kind in kinds {
            let view = |demand: &D| match demand {
                D::ProjectSQLSetDemand(d) => Some(DemandView {
                    r#ref: d.r#ref.clone(),
                    subject: d.subject.clone(),
                    kind: d.kind,
                    witness: evidence_id(&ProjectSQLOriginEvidence::Witness2(d.witness.clone())),
                    origin: d.origin.clone(),
                }),
                _ => None,
            };
            let expected = WitnessDemand {
                subject: r#ref,
                kind,
                witness: evidence,
                provenance: ProjectSQLOriginProvenance::TypeProof,
                owner,
                cause,
                antecedents: vec![id(&origin.r#ref)],
            };
            if let Some(issue) = witness_demand(
                plan,
                &mut origin_position,
                &mut demand_position,
                view,
                expected,
            )? {
                return Ok(vec![issue]);
            }
        }
    }
    _values_origins_and_demands(ast, plan, origin_position, demand_position)
}

/// `{definition.ref: definition.entry.owner}` over the plan's definitions.
fn definition_owners(
    plan: &ProjectSQLPlan,
) -> indexmap::IndexMap<Arc<ProjectSQLPlanRef>, Arc<ProjectDeclarationOccurrence>> {
    plan.bindings
        .definitions
        .iter()
        .map(|d| (d.r#ref.clone(), entry_owner(&d.entry)))
        .collect()
}

/// `values[i]`: past the end is Python's `IndexError`.
fn at<T>(values: &[T], i: usize) -> Result<&T, Raised> {
    values
        .get(i)
        .ok_or_else(|| Raised::new("IndexError", "tuple index out of range"))
}

/// `ProjectSQLOriginRole(ref.kind.value)`: a witness ref's kind names its origin role.
fn role_of(r#ref: &ProjectSQLPlanRef) -> Result<ProjectSQLOriginRole, Raised> {
    let value = r#ref.kind.value();
    ProjectSQLOriginRole::ALL
        .iter()
        .copied()
        .find(|role| role.value() == value)
        .ok_or_else(|| {
            Raised::value_error(&format!("'{value}' is not a valid ProjectSQLOriginRole"))
        })
}

/// A witness's own origin spec.
fn witness_spec(
    r#ref: &Arc<ProjectSQLPlanRef>,
    role: ProjectSQLOriginRole,
    provenance: ProjectSQLOriginProvenance,
    owner: usize,
    cause: NodeId,
    evidence: usize,
    antecedents: &[Arc<ProjectSQLPlanRef>],
) -> _OriginSpec {
    _OriginSpec {
        subject: id(r#ref),
        role,
        provenance,
        owner,
        cause,
        evidence,
        antecedents: antecedents.iter().map(id).collect(),
    }
}

/// The fields every witness demand class shares, as one family's `type(demand) is ...` arm reads
/// them (`witness` as its `id()`).
struct DemandView<K> {
    r#ref: Arc<ProjectSQLPlanRef>,
    subject: Arc<ProjectSQLPlanRef>,
    kind: K,
    witness: usize,
    origin: Arc<ProjectSQLPlanRef>,
}

/// What one witness demand and its origin must be.
struct WitnessDemand<'a, K> {
    subject: &'a Arc<ProjectSQLPlanRef>,
    kind: K,
    witness: usize,
    provenance: ProjectSQLOriginProvenance,
    owner: usize,
    cause: NodeId,
    antecedents: Vec<usize>,
}

/// The demand at the cursors and its origin (the shared loop body of the set, VALUES and
/// nested families); `Some(issue)` stops the family.
fn witness_demand<K: PartialEq>(
    plan: &ProjectSQLPlan,
    origin_position: &mut usize,
    demand_position: &mut usize,
    view: impl Fn(&crate::_project::project_sql_plan::ProjectSQLDemand) -> Option<DemandView<K>>,
    expected: WitnessDemand<'_, K>,
) -> Result<Option<ProjectSQLPlanVerificationIssue>, Raised> {
    use ProjectSQLPlanVerificationIssue as Issue;
    let demand = at(&plan.demands, *demand_position)?;
    let demand_origin = at(&plan.origins, *origin_position)?;
    let Some(demand) = view(demand).filter(|d| {
        _ref(
            &d.r#ref,
            &plan.scope,
            ProjectSQLPlanRefKind::Demand,
            *demand_position,
        ) && Arc::ptr_eq(&d.subject, expected.subject)
            && d.kind == expected.kind
            && d.witness == expected.witness
            && Arc::ptr_eq(&d.origin, &demand_origin.r#ref)
    }) else {
        return Ok(Some(Issue::Demands));
    };
    let spec = _OriginSpec {
        subject: id(&demand.r#ref),
        role: ProjectSQLOriginRole::Demand,
        provenance: expected.provenance,
        owner: expected.owner,
        cause: expected.cause,
        evidence: expected.witness,
        antecedents: expected.antecedents,
    };
    if !_origin_matches(demand_origin, &spec, &plan.scope, *origin_position) {
        return Ok(Some(Issue::Origins));
    }
    *origin_position += 1;
    *demand_position += 1;
    Ok(None)
}

/// py: `_project/project_sql_plan_verification.py:6172`
pub fn _values_origins_and_demands(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    mut origin_position: usize,
    mut demand_position: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan::ProjectSQLDemand as D;
    use crate::_project::project_sql_plan_values::{self as valuesplan, Witness as W};
    let bodies = plan
        .values_bodies
        .iter()
        .map(|body| (body.r#ref.clone(), body.clone()))
        .collect();
    let owners = definition_owners(plan);
    let witnesses = (plan
        .values_bodies
        .iter()
        .cloned()
        .map(W::ProjectSQLValuesBody))
    .chain(
        plan.values_columns
            .iter()
            .cloned()
            .map(W::ProjectSQLValuesColumn),
    );
    for witness in witnesses {
        let (definition, cause, antecedents, provenance, kinds) =
            valuesplan::origin_parts(ast, &witness, &bodies)?;
        let r#ref = match &witness {
            W::ProjectSQLValuesBody(x) => &x.r#ref,
            W::ProjectSQLValuesColumn(x) => &x.r#ref,
        };
        let owner = id(key(&owners, &definition)?);
        let evidence = evidence_id(&ProjectSQLOriginEvidence::Witness3(witness.clone()));
        let origin = at(&plan.origins, origin_position)?;
        let spec = witness_spec(
            r#ref,
            role_of(r#ref)?,
            provenance,
            owner,
            cause,
            evidence,
            &antecedents,
        );
        if !_origin_matches(origin, &spec, &plan.scope, origin_position) {
            return Ok(vec![ProjectSQLPlanVerificationIssue::Origins]);
        }
        origin_position += 1;
        for kind in kinds {
            let view = |demand: &D| match demand {
                D::ProjectSQLValuesDemand(d) => Some(DemandView {
                    r#ref: d.r#ref.clone(),
                    subject: d.subject.clone(),
                    kind: d.kind,
                    witness: evidence_id(&ProjectSQLOriginEvidence::Witness3(d.witness.clone())),
                    origin: d.origin.clone(),
                }),
                _ => None,
            };
            let expected = WitnessDemand {
                subject: r#ref,
                kind,
                witness: evidence,
                provenance: ProjectSQLOriginProvenance::TypeProof,
                owner,
                cause,
                antecedents: vec![id(&origin.r#ref)],
            };
            if let Some(issue) = witness_demand(
                plan,
                &mut origin_position,
                &mut demand_position,
                view,
                expected,
            )? {
                return Ok(vec![issue]);
            }
        }
    }
    _nested_origins_and_demands(ast, plan, origin_position, demand_position)
}

/// py: `_project/project_sql_plan_verification.py:6240`
/// Each Collect read's origin, its export's and its three demands, then each Unnest's
/// origin and its two demands, after the VALUES family and before the literals.
pub fn _nested_origins_and_demands(
    _ast: &Ast,
    plan: &ProjectSQLPlan,
    mut origin_position: usize,
    mut demand_position: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan::ProjectSQLDemand as D;
    use crate::_project::project_sql_plan_nested::{
        self as nested, ProjectSQLCollectionDemandKind as Kind,
    };
    use crate::py::{
        ProjectSQLCollectOrProjectSQLUnnest as Witness,
        ProjectSQLProjectionOrProjectSQLAggregateProjection as Projection,
    };
    use ProjectSQLOriginProvenance as P;
    use ProjectSQLOriginRole as R;
    use ProjectSQLPlanVerificationIssue as Issue;
    let owners = definition_owners(plan);
    let blocks: indexmap::IndexMap<_, _> = plan.blocks.iter().map(|b| (&b.r#ref, b)).collect();
    let exports: indexmap::IndexMap<_, _> =
        plan.all_exports.iter().map(|p| (&p.r#ref, p)).collect();
    // `(found,) = (...)`: exactly one origin has the subject, else ValueError.
    let subject_origin = |subject: &Arc<ProjectSQLPlanRef>| -> Result<usize, Raised> {
        let mut found = plan.origins.iter().filter(|o| {
            matches!(&o.subject, ProjectSQLPlanScopeOrProjectSQLPlanRef::ProjectSQLPlanRef(s) if Arc::ptr_eq(s, subject))
        });
        match (found.next(), found.next()) {
            (Some(origin), None) => Ok(id(&origin.r#ref)),
            (None, _) => Err(Raised::value_error(
                "not enough values to unpack (expected 1, got 0)",
            )),
            (Some(_), Some(_)) => Err(Raised::value_error(
                "too many values to unpack (expected 1)",
            )),
        }
    };
    let view = |demand: &D| match demand {
        D::ProjectSQLCollectionDemand(d) => Some(DemandView {
            r#ref: d.r#ref.clone(),
            subject: d.subject.clone(),
            kind: d.kind,
            witness: union_id!(&d.witness; Witness { ProjectSQLCollect, ProjectSQLUnnest }),
            origin: d.origin.clone(),
        }),
        _ => None,
    };
    for value in &plan.collects {
        let block = key(&blocks, &&value.block)?;
        let owner = id(key(&owners, &block.definition)?);
        let cause = value.semantic.item.raw();
        let witness = id(value);
        let (antecedents, kinds) = nested::origin_parts(&Witness::ProjectSQLCollect(value.clone()));
        let original = at(&plan.origins, origin_position)?;
        let spec = witness_spec(
            &value.r#ref,
            R::Collect,
            P::Membership,
            owner,
            cause,
            witness,
            &antecedents,
        );
        if !_origin_matches(original, &spec, &plan.scope, origin_position) {
            return Ok(vec![Issue::Origins]);
        }
        let export_origin = at(&plan.origins, origin_position + 1)?;
        let export = key(&exports, &&value.export)?;
        let spec = _OriginSpec {
            subject: id(&value.export),
            role: R::Export,
            provenance: P::Value,
            owner,
            cause,
            evidence: id(&export.field),
            antecedents: vec![id(&value.r#ref)],
        };
        if !_origin_matches(export_origin, &spec, &plan.scope, origin_position + 1) {
            return Ok(vec![Issue::Origins]);
        }
        origin_position += 2;
        // Python builds `extra` for every kind before the first demand.
        let limit = nested::collect_limit(plan, value)?;
        let mut order = vec![
            id(&original.r#ref),
            subject_origin(&nested::collect_order(plan, value)?.r#ref)?,
        ];
        if let Some(limit) = &limit {
            order.push(subject_origin(&limit.r#ref)?);
        }
        for (kind, subject, provenance) in kinds {
            let antecedents = match kind {
                Kind::Collect => vec![id(&original.r#ref)],
                Kind::CollectOrder => order.clone(),
                Kind::CollectExport => vec![id(&export_origin.r#ref)],
                // `extra[kind]`: a Collect read has no Unnest demand.
                _ => return Err(Raised::new("KeyError", kind.value())),
            };
            let expected = WitnessDemand {
                subject: &subject,
                kind,
                witness,
                provenance,
                owner,
                cause,
                antecedents,
            };
            if let Some(issue) = witness_demand(
                plan,
                &mut origin_position,
                &mut demand_position,
                view,
                expected,
            )? {
                return Ok(vec![issue]);
            }
        }
    }
    for projection in nested::carried_projections(plan) {
        let (export, item) = match &projection {
            Projection::ProjectSQLProjection(p) => (&p.export, p.semantic.item),
            Projection::ProjectSQLAggregateProjection(p) => (&p.export, p.semantic.item),
        };
        let value = match nested::collect_of(plan, export) {
            Ok(value) => value,
            Err(raised) if raised.class == "ValueError" => return Ok(vec![Issue::Demands]),
            Err(raised) => return Err(raised),
        };
        let expected = WitnessDemand {
            subject: export,
            kind: Kind::CollectExport,
            witness: id(&value),
            provenance: P::TypeProof,
            owner: id(&nested::carried_owner(&projection)),
            cause: item.raw(),
            antecedents: plan
                .origins
                .iter()
                .filter(|o| {
                    o.role == R::Export
                        && matches!(&o.subject, ProjectSQLPlanScopeOrProjectSQLPlanRef::ProjectSQLPlanRef(s) if Arc::ptr_eq(s, export))
                })
                .map(|o| id(&o.r#ref))
                .collect(),
        };
        if let Some(issue) = witness_demand(
            plan,
            &mut origin_position,
            &mut demand_position,
            view,
            expected,
        )? {
            return Ok(vec![issue]);
        }
    }
    let joins: indexmap::IndexMap<_, _> = plan.joins.iter().map(|j| (&j.r#ref, j)).collect();
    for value in &plan.unnests {
        let condition = &key(&joins, &&value.join)?.source.condition;
        let owner = id(&condition.r#use.owner);
        let cause = condition.r#use.clause.raw();
        let witness = id(value);
        let (antecedents, kinds) = nested::origin_parts(&Witness::ProjectSQLUnnest(value.clone()));
        let original = at(&plan.origins, origin_position)?;
        let spec = witness_spec(
            &value.r#ref,
            R::Unnest,
            P::Membership,
            owner,
            cause,
            witness,
            &antecedents,
        );
        if !_origin_matches(original, &spec, &plan.scope, origin_position) {
            return Ok(vec![Issue::Origins]);
        }
        origin_position += 1;
        let source = vec![id(&original.r#ref), subject_origin(&value.collect)?];
        for (kind, subject, provenance) in kinds {
            let antecedents = match kind {
                Kind::UnnestRows => vec![id(&original.r#ref)],
                Kind::UnnestSource => source.clone(),
                // `extra[kind]`: an Unnest has no Collect demand.
                _ => return Err(Raised::new("KeyError", kind.value())),
            };
            let expected = WitnessDemand {
                subject: &subject,
                kind,
                witness,
                provenance,
                owner,
                cause,
                antecedents,
            };
            if let Some(issue) = witness_demand(
                plan,
                &mut origin_position,
                &mut demand_position,
                view,
                expected,
            )? {
                return Ok(vec![issue]);
            }
        }
    }
    _literal_origins_and_demands(plan, origin_position, demand_position)
}

/// py: `_project/project_sql_plan_verification.py:6404`
/// C4: a producer export carries its nested element field itself, or, when the
/// producer's completion rebuilt its row (as SELECT DISTINCT and QUALIFY do), the
/// rebuilt field of that same output, with the same type.
pub fn _collected_field(
    evidence: &Arc<pietto_project_core::_project::model::ProjectRowField>,
    element: &pietto_project_core::_project::model::ProjectNestedRelationElementField,
    completed: Option<
        &pietto_project_core::_project::project_final_outputs::ProjectCompletedOutputField,
    >,
) -> bool {
    Arc::ptr_eq(evidence, &element.field)
        || completed.is_some_and(|completed| {
            Arc::ptr_eq(&completed.field, evidence)
                && completed.identity == element.identity
                && evidence.resolved_type == element.field.resolved_type
                && evidence.nullability == element.field.nullability
        })
}

/// py: `_project/project_sql_plan_verification.py:6417`
/// CollectV1: the i-th Collect block use is the i-th COLLECT, the projection of
/// its nested export, re-derived from that use and the one Collect read fact
/// (C1-C6, C8).
pub fn _nested_structure(ast: &Ast, plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_expressions::{ProjectSQLStageKind, row_authority};
    use crate::_project::project_sql_plan_nested as nested;
    use crate::py::ProjectSQLRowAuthorityOrProjectSQLJoinedRowAuthority as Authority;
    use pietto_project_core::_project::model::ProjectRowFieldNullability;
    use pietto_project_core::_project::module_catalog::RelationReadExpression;
    use pietto_project_core::_project::module_semantic_fact_preservation::_occurrence_identity;
    let uses: Vec<_> = plan
        .expression_block_uses
        .iter()
        .filter_map(|u| match u.edge.r#use.evidence.read.expression {
            RelationReadExpression::CollectRelationExpr(expression) => Some((u, expression)),
            _ => None,
        })
        .collect();
    if plan.collects.len() != uses.len() {
        return Ok(false);
    }
    let definitions: indexmap::IndexMap<_, _> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (&d.r#ref, d))
        .collect();
    let blocks: indexmap::IndexMap<_, _> = plan.blocks.iter().map(|b| (&b.r#ref, b)).collect();
    let boundaries: indexmap::IndexMap<_, _> = plan
        .result_boundaries
        .iter()
        .map(|b| (&b.r#ref, b))
        .collect();
    let stage_ports: indexmap::IndexMap<_, _> =
        plan.stage_ports.iter().map(|p| (&p.r#ref, p)).collect();
    let captures: indexmap::IndexMap<_, _> = plan.captures.iter().map(|c| (&c.r#ref, c)).collect();
    let root = plan.scope.analysis_bundle.root();
    // `entry.semantic_entry` when it is a ProjectCompletedEffectiveOutput.
    let completed_output = |entry: &ProjectIRConcreteQueryBlockEntry| match entry {
        ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedQueryBlockOutput(e) => {
            Some(e.semantic_entry.clone())
        }
        _ => None,
    };
    for (value, (r#use, expression)) in plan.collects.iter().zip(uses) {
        let parent = key(&definitions, &&r#use.consumer)?;
        let producer = key(&definitions, &&r#use.producer)?;
        let (semantic, fact) = (&value.semantic, &value.fact);
        let Some(authority) = row_authority(ast, &plan.scope.completed, &parent.entry)? else {
            return Ok(false);
        };
        let selections = match &authority {
            Authority::ProjectSQLRowAuthority(a) => &a.selections,
            Authority::ProjectSQLJoinedRowAuthority(a) => &a.selections,
        };
        let ordinal = semantic.selected_output_ordinal;
        let Some(index) = usize::try_from(ordinal)
            .ok()
            .filter(|&i| i < parent.exports.len())
        else {
            return Ok(false);
        };
        if !Arc::ptr_eq(py_index(selections, ordinal)?, semantic)
            || ast.get(semantic.item).expression != Expr::CollectRelationExpr(expression)
            || !Arc::ptr_eq(&value.r#use, &r#use.r#ref)
            || !Arc::ptr_eq(&value.producer, &r#use.producer)
            || !Arc::ptr_eq(
                fact,
                &nested::collect_read(
                    ast,
                    &plan.scope.completed,
                    &entry_owner(&parent.entry),
                    expression,
                )?,
            )
            || !Arc::ptr_eq(&fact.read, &r#use.edge.r#use.evidence)
            || fact.diagnostic.is_some()
        {
            return Ok(false);
        }
        let Some(nested_type) = &fact.nested_type else {
            return Ok(false);
        };
        let export = &parent.exports[index];
        if !Arc::ptr_eq(&value.export, &export.r#ref)
            || !same_option(
                &export.field.evidence.resolved_type.nested,
                &fact.nested_type,
            )
            || export.field.effective_nullability != ProjectRowFieldNullability::NonNull
            || completed_output(&parent.entry).is_some_and(|semantic_entry| {
                py_index(&semantic_entry.fields, ordinal)
                    .map_or(true, |field| field.source.py_id() != id(fact))
            })
        {
            return Ok(false);
        }
        let (children, element_fields) = (&producer.exports, &nested_type.element_fields);
        let rebuilt = completed_output(&producer.entry)
            .filter(|rebuilt| rebuilt.fields.len() == children.len());
        if nested_type.element_relation != _occurrence_identity(&entry_owner(&producer.entry))
            || children.is_empty()
            || children.len() != element_fields.len()
            || value.children.len() != children.len()
            || value
                .children
                .iter()
                .zip(children)
                .any(|(a, p)| !Arc::ptr_eq(a, &p.r#ref))
            || !children
                .iter()
                .zip(element_fields)
                .enumerate()
                .all(|(i, (port, element))| {
                    _collected_field(
                        &port.field.evidence,
                        element,
                        rebuilt.as_ref().map(|r| &*r.fields[i]),
                    )
                })
        {
            return Ok(false);
        }
        let Some(block) = blocks.get(&value.block) else {
            return Ok(false);
        };
        if !Arc::ptr_eq(&block.definition, &parent.r#ref)
            || block.kind != ProjectSQLStageKind::Projection
            || !block
                .exports
                .iter()
                .any(|item| Arc::ptr_eq(item, &value.export))
        {
            return Ok(false);
        }
        // A captured let completes one capture per capture line at this read.
        let edges: Vec<_> = root
            .capture_uses
            .iter()
            .filter(|e| e.checkpoint.read.py_id() == id(&r#use.edge))
            .collect();
        let incoming = block
            .inputs
            .iter()
            .map(|r| key(&stage_ports, &r).map(|p| (*p).clone()))
            .collect::<Result<Vec<_>, _>>()?;
        if !edges.is_empty() == fact.closed || value.captures.len() != edges.len() {
            return Ok(false);
        }
        for (capture_ref, edge) in value.captures.iter().zip(edges) {
            let Some(capture) = captures.get(capture_ref) else {
                return Ok(false);
            };
            let ports = _capture_ports(ast, edge, &incoming)?;
            if !Arc::ptr_eq(&capture.r#ref, capture_ref)
                || !Arc::ptr_eq(&capture.edge, edge)
                || !Arc::ptr_eq(&capture.read, &value.r#ref)
                || !Arc::ptr_eq(&capture.block, &block.r#ref)
                || !Arc::ptr_eq(&capture.inner, &producer.r#ref)
                || !Arc::ptr_eq(&capture.outer, &parent.r#ref)
                || !matches!(
                    edge.checkpoint.stage,
                    ProjectIRCaptureStage::Input | ProjectIRCaptureStage::Joined
                )
                || !ports.is_some_and(|ports| _same(&capture.ports, &ports))
            {
                return Ok(false);
            }
        }
        // The element order is the producer's own ORDER (D71.03).
        let order = nested::collect_order(plan, value)?;
        nested::collect_limit(plan, value)?;
        if !Arc::ptr_eq(
            &key(&boundaries, &&order.boundary)?.definition,
            &value.producer,
        ) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// py: `_project/project_sql_plan_verification.py:6534`
/// UnnestV1: each Unnest occurrence is the right input of exactly one CROSS, INNER or
/// LEFT JOIN, at most one per body, and its UNNEST record, in JOIN order, is re-derived
/// from that JOIN, its left row and the occurrence's one input fact (U1-U6).
pub fn _unnest_structure(plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_joins::ProjectSQLJoinRows as Rows;
    use crate::py::ProjectIROutputFieldOccurrenceOrProjectIRJoinedRowField as F;
    use pietto_ast::ast_nodes::AuthoredJoinKind as J;
    use pietto_project_core::_project::module_semantic_fact_preservation::_occurrence_identity;
    use pietto_project_core::_project::project_current_joins::resolved_join_field_nullability;
    use pietto_project_core::_project::project_joined_row_filter::ProjectJoinedRowMultiplicity;
    use std::collections::{HashMap, HashSet};
    let missing = || Raised::new("KeyError", "");
    let rows = |kind: J| match kind {
        J::Cross => Some(Rows::CartesianPairs),
        J::Inner => Some(Rows::MatchedPairs),
        J::Left => Some(Rows::LeftPreserved),
        _ => None,
    };
    let definitions: HashMap<usize, _> = plan
        .bindings
        .definitions
        .iter()
        .map(|d| (id(&d.r#ref), d))
        .collect();
    let inputs: HashMap<usize, _> = plan.join_inputs.iter().map(|v| (id(&v.r#ref), v)).collect();
    let ports: HashMap<usize, _> = plan.join_ports.iter().map(|v| (id(&v.r#ref), v)).collect();
    let collects: HashMap<usize, _> = plan.collects.iter().map(|v| (id(&v.r#ref), v)).collect();
    let is_unnest = |d: &crate::_project::project_sql_plan::ProjectSQLDefinition| {
        entry_owner(&d.entry).unnest.is_some()
    };
    let occurrences: HashSet<usize> = plan
        .bindings
        .definitions
        .iter()
        .filter(|d| is_unnest(d))
        .map(|d| id(&d.r#ref))
        .collect();
    let mut read = Vec::new();
    for join in &plan.joins {
        let right = *inputs.get(&id(&join.inputs.1)).ok_or_else(missing)?;
        if right
            .producer
            .as_ref()
            .is_some_and(|p| occurrences.contains(&id(p)))
        {
            read.push((
                join,
                *inputs.get(&id(&join.inputs.0)).ok_or_else(missing)?,
                right,
            ));
        }
    }
    let producers: HashSet<usize> = read
        .iter()
        .filter_map(|(_, _, right)| right.producer.as_ref().map(id))
        .collect();
    let bodies: HashSet<usize> = read
        .iter()
        .map(|(join, _, _)| id(&join.definition))
        .collect();
    let mut unnest_uses = HashSet::new();
    for r#use in &plan.input_uses {
        if is_unnest(definitions.get(&id(&r#use.producer)).ok_or_else(missing)?) {
            unnest_uses.insert(Some(id(&r#use.r#ref)));
        }
    }
    let read_uses: HashSet<Option<usize>> = read
        .iter()
        .map(|(_, _, right)| right.binding_use.as_ref().map(id))
        .collect();
    if plan.unnests.len() != read.len()
        || read.len() != occurrences.len()
        || producers != occurrences
        || bodies.len() != read.len()
        // Its JOIN's binding is the only use of an Unnest's rows.
        || unnest_uses != read_uses
    {
        return Ok(false);
    }
    for (value, (join, left, right)) in plan.unnests.iter().zip(&read) {
        let producer = right.producer.as_ref().ok_or_else(missing)?;
        let definition = *definitions.get(&id(producer)).ok_or_else(missing)?;
        let owner = entry_owner(&definition.entry);
        let semantic = &value.semantic;
        let facts = plan
            .scope
            .completed
            .completion
            .plan
            .semantic_facts
            .find_owner(&owner);
        let body_owner = entry_owner(
            &definitions
                .get(&id(&join.definition))
                .ok_or_else(missing)?
                .entry,
        );
        let Some(nested_type) = &semantic.nested_type else {
            return Ok(false);
        };
        if !Arc::ptr_eq(&value.join, &join.r#ref)
            || !Arc::ptr_eq(&value.input, &right.r#ref)
            || !Arc::ptr_eq(&value.definition, &definition.r#ref)
            || right.ordinal != 1
            || rows(join.kind) != Some(join.rows)
            || facts.len() != 1
            || !facts[0]
                .unnest_occurrence
                .as_ref()
                .is_some_and(|f| Arc::ptr_eq(f, semantic))
            || *semantic.occurrence != *_occurrence_identity(&owner)
            || *semantic.owner != *_occurrence_identity(&body_owner)
        {
            return Ok(false);
        }
        let left_fields = &join.source.source.left_fields;
        crate::_project::project_sql_plan::strict_zip(&[left.ports.len(), left_fields.len()])?;
        let mut sources = Vec::new();
        for (port, (binding, _)) in left.ports.iter().zip(left_fields) {
            let Some(binding) = binding else { continue };
            if Some(binding.identity.binding_position) != semantic.source_binding_position {
                continue;
            }
            let evidence = match &ports.get(&id(port)).ok_or_else(missing)?.field {
                F::ProjectIROutputFieldOccurrence(f) => &f.evidence,
                F::ProjectIRJoinedRowField(f) => &f.evidence,
            };
            if evidence
                .resolved_type
                .nested
                .as_ref()
                .is_some_and(|n| Arc::ptr_eq(n, nested_type))
                && (semantic.source_field.as_ref()).is_some_and(|field| field.name == evidence.name)
            {
                sources.push(port.clone());
            }
        }
        let collect = collects.get(&id(&value.collect));
        let tail = join.outputs.get(left.ports.len()..).unwrap_or(&[]);
        if !(sources.len() == 1 && Arc::ptr_eq(&sources[0], &value.source))
            || !collect.is_some_and(|c| {
                semantic
                    .collect_read
                    .as_ref()
                    .is_some_and(|r| Arc::ptr_eq(&c.fact, r))
            })
            || !_same(&value.outputs, tail)
            || value.outputs.len() != nested_type.element_fields.len()
        {
            return Ok(false);
        }
        // U4: a LEFT JOIN nulls every element field; CROSS and INNER keep the
        // element's nullability, except that an INNER JOIN's own `on` narrows
        // a nullable element it proves cannot be NULL, as for any JOIN input.
        let node = &join.source.node.r#ref;
        let binary = &join.source.source;
        let rejected: HashSet<(Option<usize>, usize)> = binary
            .condition
            .null_rejections
            .iter()
            .map(|proof| (Some(id(&proof.field.binding)), proof.field.input_field.id()))
            .collect();
        let origins = binary.field_inputs.get(left.ports.len()..).unwrap_or(&[]);
        if origins.len() != value.outputs.len() {
            return Ok(false);
        }
        for ((r, element), (binding, original)) in value
            .outputs
            .iter()
            .zip(&nested_type.element_fields)
            .zip(origins)
        {
            let port = *ports.get(&id(r)).ok_or_else(missing)?;
            let (evidence, nullability) = match &port.field {
                F::ProjectIROutputFieldOccurrence(f) => (&f.evidence, f.effective_nullability),
                F::ProjectIRJoinedRowField(f) => (&f.evidence, f.effective_nullability),
            };
            let nulled = port.nulling.iter().any(|item| Arc::ptr_eq(item, node));
            if !Arc::ptr_eq(evidence, &element.field)
                || nulled != (join.kind == J::Left)
                || nullability
                    != resolved_join_field_nullability(
                        join.kind,
                        element.field.nullability,
                        nulled,
                        rejected.contains(&(binding.as_ref().map(id), original.id())),
                    )
            {
                return Ok(false);
            }
        }
        // Element rows are a bag without keys, dependencies, order or bound.
        let properties = definition.entry.active_properties();
        if properties.multiplicity != ProjectJoinedRowMultiplicity::Bag
            || !properties.relational.keys.is_empty()
            || !properties.relational.fds.is_empty()
            || properties.ordering.is_some()
            || properties.cardinality.is_some()
            || !join.properties.keys.is_empty()
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// py: `_project/project_sql_plan_verification.py:6653`
/// Each nested export is its Collect's own or a verified carry.
pub fn _nested_exports(plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
    use crate::_project::project_sql_plan_nested as nested;
    use crate::py::ProjectSQLProjectionOrProjectSQLAggregateProjection as Projection;
    use std::collections::HashSet;
    let collected: Vec<usize> = plan.collects.iter().map(|v| id(&v.export)).collect();
    let carried = nested::carried_projections(plan);
    let carried_export = |p: &Projection| match p {
        Projection::ProjectSQLProjection(p) => p.export.clone(),
        Projection::ProjectSQLAggregateProjection(p) => p.export.clone(),
    };
    let projected: HashSet<usize> = (plan.projections.iter().map(|p| id(&p.export)))
        .chain(plan.aggregate_projections.iter().map(|p| id(&p.export)))
        .chain(plan.window_projections.iter().map(|p| id(&p.export)))
        .collect();
    let collect_uses: HashSet<usize> = plan.collects.iter().map(|v| id(&v.r#use)).collect();
    let exports: indexmap::IndexMap<_, _> =
        plan.all_exports.iter().map(|p| (&p.r#ref, p)).collect();
    for projection in &carried {
        let export = carried_export(projection);
        let value = match nested::collect_of(plan, &export) {
            Ok(value) => value,
            Err(raised) if raised.class == "ValueError" => return Ok(false),
            Err(raised) => return Err(raised),
        };
        let nested_type = &key(&exports, &&export)?.field.evidence.resolved_type.nested;
        if !same_option(nested_type, &value.fact.nested_type) {
            return Ok(false);
        }
    }
    // `getattr(value, "use", None)`: the expressions that read a block use.
    let read_use = |e: &X| match e {
        X::ProjectSQLRelationExists(e) => Some(id(&e.r#use)),
        X::ProjectSQLRelationScalar(e) => Some(id(&e.r#use)),
        X::ProjectSQLRelationMembership(e) => Some(id(&e.r#use)),
        X::ProjectSQLAny(e) => Some(id(&e.r#use)),
        X::ProjectSQLAnyReference(e) => e.r#use.as_ref().map(id),
        X::ProjectSQLBoundLiteral(e) => Some(id(&e.r#use)),
        _ => None,
    };
    let nested_ports: HashSet<usize> = plan
        .all_exports
        .iter()
        .filter(|p| _nested_port(p))
        .map(|p| id(&p.r#ref))
        .collect();
    let expected: HashSet<usize> = collected
        .iter()
        .copied()
        .chain(carried.iter().map(|p| id(&carried_export(p))))
        .collect();
    Ok(
        collected.iter().collect::<HashSet<_>>().len() == collected.len()
            && !collected.iter().any(|r| projected.contains(r))
            && nested_ports == expected
            && !plan
                .expressions
                .iter()
                .any(|e| read_use(e).is_some_and(|u| collect_uses.contains(&u))),
    )
}

/// py: `_project/project_sql_plan_verification.py:6689`
/// Each VALUES definition owns one body whose columns are its declared header.
/// A `zip(strict=True)` length mismatch is `false` here: `_verify` maps its
/// ValueError and a `false` to the same STRUCTURE issue.
pub fn _values_structure(ast: &Ast, plan: &ProjectSQLPlan) -> Result<bool, Raised> {
    use crate::py::ProjectValuesRelationOrProjectTableFunctionRelation as Body;
    use ProjectSQLPlanRefKind as K;
    use pietto_project_core::py::{
        ProjectValuesColumnOrProjectUnnestColumn as Column,
        ProjectValuesRelationOrProjectTableFunctionRelationEtce9cafe as Root,
    };
    if !_inventory(
        &plan.values_bodies,
        |b| &b.r#ref,
        &plan.scope,
        K::ValuesBody,
    ) || !_inventory(
        &plan.values_columns,
        |c| &c.r#ref,
        &plan.scope,
        K::ValuesColumn,
    ) {
        return Ok(false);
    }
    let definitions: Vec<_> = plan
        .bindings
        .definitions
        .iter()
        .filter(|d| {
            matches!(
                entry_owner(&d.entry).definition,
                OccDef::ValuesRelationDef(_) | OccDef::TableFunctionRelationDef(_)
            )
        })
        .collect();
    if definitions.len() != plan.values_bodies.len() {
        return Ok(false);
    }
    let uses: std::collections::HashSet<usize> =
        plan.input_uses.iter().map(|u| id(&u.consumer)).collect();
    let ports: indexmap::IndexMap<_, _> = plan.result_ports.iter().map(|p| (&p.r#ref, p)).collect();
    let mut column_cursor = 0;
    for (definition, body) in definitions.iter().zip(&plan.values_bodies) {
        let ProjectIRConcreteQueryBlockEntry::ProjectIRCompletedValuesOutput(entry) =
            &definition.entry
        else {
            return Ok(false);
        };
        let semantic = &entry.semantic_entry;
        let owner = entry.owner();
        let (root_id, root_definition, root_columns, diagnostics) = match &semantic.root {
            Root::ProjectValuesRelation(r) => (
                id(r),
                r.definition.raw(),
                r.columns.len(),
                r.diagnostics.len(),
            ),
            Root::ProjectTableFunctionRelation(r) => (
                id(r),
                r.definition.raw(),
                r.columns.len(),
                r.diagnostics.len(),
            ),
            Root::ProjectUnnestRelation(r) => (
                id(r),
                r.definition.raw(),
                r.columns.len(),
                r.diagnostics.len(),
            ),
        };
        let body_relation = union_id!(&body.relation; Body {
            ProjectValuesRelation, ProjectTableFunctionRelation,
        });
        let shape = match &owner.definition {
            OccDef::TableFunctionRelationDef(authored) => {
                _table_function_body(ast, body, *authored)?
            }
            // shortcut: the rows are compared by value (Rust copies the tuple); Python
            // checks `is` against the relation's own rows.
            _ => {
                matches!(&semantic.root, Root::ProjectValuesRelation(r) if body.rows == r.rows)
                    && body.function.is_none()
                    && body.arguments.is_empty()
                    && body.row_count.is_none()
            }
        };
        if !Arc::ptr_eq(&body.definition, &definition.r#ref)
            || !Arc::ptr_eq(&body.source, entry)
            || body_relation != root_id
            || root_definition != occ_def_raw(&owner.definition)
            || diagnostics != 0
            || !shape
            || !Arc::ptr_eq(&body.properties, &entry.active_properties)
            || uses.contains(&id(&definition.r#ref))
            || body.columns.len() != root_columns
            || body.outputs.len() != root_columns
            || definition.exports.len() != root_columns
        {
            return Ok(false);
        }
        let sources = match &semantic.root {
            Root::ProjectValuesRelation(r) => &r.columns,
            Root::ProjectTableFunctionRelation(r) => &r.columns,
            // A body relation is never an Unnest: the identity check above refused it.
            Root::ProjectUnnestRelation(_) => return Ok(false),
        };
        let end = column_cursor + body.columns.len();
        let columns = plan.values_columns.get(column_cursor..end).unwrap_or(&[]);
        column_cursor = end;
        if columns.len() != body.columns.len() || semantic.fields.len() != body.columns.len() {
            return Ok(false);
        }
        for (i, (((((column, r#ref), output), source), field), canonical)) in columns
            .iter()
            .zip(&body.columns)
            .zip(&body.outputs)
            .zip(sources)
            .zip(&semantic.fields)
            .zip(&definition.exports)
            .enumerate()
        {
            let port = ports.get(output);
            if !Arc::ptr_eq(&column.r#ref, r#ref)
                || !Arc::ptr_eq(&column.body, &body.r#ref)
                || usize::try_from(column.position) != Ok(i)
                || !Arc::ptr_eq(&column.source, source)
                || !Arc::ptr_eq(&column.semantic, field)
                || !Arc::ptr_eq(&column.field, &canonical.field)
                || !Arc::ptr_eq(&column.output, output)
                || !port.is_some_and(|port| Arc::ptr_eq(&port.source, &column.r#ref))
                || !matches!(&field.source, Column::ProjectValuesColumn(s) if Arc::ptr_eq(s, source))
            {
                return Ok(false);
            }
        }
    }
    Ok(column_cursor == plan.values_columns.len())
}

/// py: `_project/project_sql_plan_verification.py:6773`
/// Independently re-derive identity, the three values and the row bound.
pub fn _table_function_body(
    ast: &Ast,
    body: &crate::_project::project_sql_plan_values::ProjectSQLValuesBody,
    authored: Id<pietto_ast::ast_nodes::TableFunctionRelationDef>,
) -> Result<bool, Raised> {
    let Some((function, (first, second, third), row_count)) =
        pietto_qbir::_project::project_query_block_ir_verification::table_function_facts(
            ast, authored,
        )
    else {
        return Ok(false);
    };
    Ok(body.function.as_deref() == Some(function)
        && body.arguments == [first, second, third]
        && body.row_count == Some(row_count)
        && body.rows.is_empty()
        && body.columns.len() == 1)
}

/// py: `_project/project_sql_plan_verification.py:6789`
/// Independently check roles/types/transport against pure retained traversal.
pub fn _literal_schema(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    policy: ProjectSQLLiteralPolicy,
) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_expressions::ProjectSQLExpression as X;
    use crate::_project::project_sql_plan_literals::{
        ProjectSQLLiteralDisposition as Disposition, ProjectSQLLiteralReason as Why,
        ProjectSQLLiteralRole as R, ProjectSQLLiteralTag, positions, same_value, text_places,
    };
    use ProjectSQLPlanRefKind as K;
    let scope = &plan.scope;
    if !Arc::ptr_eq(scope, &plan.bindings.scope)
        || plan.literal_policy != policy
        || !_inventory(&plan.literal_sites, |s| &s.r#ref, scope, K::LiteralSite)
        || !_inventory(&plan.literal_slots, |s| &s.r#ref, scope, K::LiteralSlot)
        || !_inventory(&plan.bind_uses, |u| &u.r#ref, scope, K::BindUse)
    {
        return Ok(false);
    }
    // A list operation's body and test (S06) lie under its generator.
    if plan.literal_sites.iter().any(|site| {
        site.position.ancestry.iter().any(|(parent, _)| {
            !_KNOWN_EXPRESSIONS.contains(&parent.kind())
                && !matches!(parent, Expr::GeneratorExpr(_))
        })
    }) {
        return Ok(false);
    }
    let expected = positions(ast, plan)?;
    if expected.len() != plan.literal_sites.len() {
        return Ok(false);
    }
    let specialized_role = |role: R| {
        matches!(
            role,
            R::AggregateArgument
                | R::Satisfying
                | R::Qualify
                | R::WindowArgument
                | R::WindowPartition
                | R::WindowOrder
                | R::Frame
                | R::Order
                | R::Limit
                | R::Connector
                | R::Type
        )
    };
    let specialized: std::collections::HashSet<_> = expected
        .iter()
        .filter(|p| specialized_role(p.role))
        .map(|p| p.literal)
        .collect();
    // The literals of the source that the query reads once.
    let mut once = std::collections::BTreeSet::new();
    let mut written = std::collections::BTreeSet::new();
    if policy != ProjectSQLLiteralPolicy::PreserveLiterals {
        for position in &expected {
            let literal = ast.written_literal(position.literal);
            if written.insert(literal.clone()) {
                once.insert(literal);
            } else {
                once.remove(&literal);
            }
        }
    }
    let mut reasons = Vec::with_capacity(expected.len());
    // Where the constants and the `def` literals stand that some read has in the text.
    let mut kept: std::collections::BTreeSet<_> = text_places(ast, plan).collect();
    for (site, position) in plan.literal_sites.iter().zip(&expected) {
        let actual = &site.position;
        // shortcut: the span is compared by value (a Rust span is a copied value, not an
        // object); its `occurrence` still tells copied text apart.
        if !Arc::ptr_eq(&actual.definition, &position.definition)
            || !Arc::ptr_eq(&actual.owner, &position.owner)
            || actual.context != position.context
            || !Arc::ptr_eq(&actual.context_ref, &position.context_ref)
            || actual.role != position.role
            || actual.literal != position.literal
            || !same_option(&actual.value_type, &position.value_type)
            || actual.evidence != position.evidence
            || !same_option(&actual.expression, &position.expression)
            || site.span != ast.get(position.literal).span
            || actual.ancestry != position.ancestry
        {
            return Ok(false);
        }
        // Do not use the builder's classifier, type solver or host-value typing.
        let value = &ast.get(position.literal).value;
        let known = position
            .value_type
            .as_ref()
            .filter(|t| t.kind == ValueTypeKind::Known);
        let builtin = known
            .map(|t| &t.resolved_type)
            .filter(|r| r.kind == TypeKind::Builtin && r.definition.is_none());
        let tag = builtin.and_then(|r| {
            ProjectSQLLiteralTag::ALL
                .iter()
                .copied()
                .find(|tag| tag.value() == r.name)
        });
        let mut reason = if position.role == R::WindowArgument {
            Some(Why::Specialized)
        } else if matches!(value, LiteralValue::None) {
            let label = known.is_some_and(|t| t.resolved_type.kind == TypeKind::Enum);
            Some(if builtin.is_some() || label {
                Why::TypedNull
            } else {
                Why::Null
            })
        } else if position.counts_as_any_int(ast) {
            Some(Why::DeclaredType)
        } else if policy == ProjectSQLLiteralPolicy::PreserveLiterals {
            Some(Why::Policy)
        } else if specialized_role(position.role)
            || ast
                .literal_origin(position.literal.raw())
                .is_some_and(LiteralOrigin::is_fixed)
            || (matches!(value, LiteralValue::Int(n) if n.digit_count() == 19 && *n == i64::MIN.into())
                && ast.replaced_literal(position.literal.raw()).is_none())
        {
            Some(Why::Specialized)
        } else if !matches!(position.role, R::Select | R::Let | R::Where | R::On)
            || position.expression.is_none()
        {
            Some(Why::UnknownContext)
        } else if position
            .ancestry
            .iter()
            .any(|(parent, _)| matches!(parent, Expr::CallExpr(_)))
        {
            Some(Why::CallArgument)
        } else if position.ancestry.iter().any(|(parent, _)| {
            !matches!(
                parent,
                Expr::UnaryExpr(_)
                    | Expr::BinaryExpr(_)
                    | Expr::ComparisonExpr(_)
                    | Expr::IsNullExpr(_)
                    | Expr::BetweenExpr(_)
                    | Expr::ConditionalExpr(_)
                    | Expr::MembershipExpr(_)
                    | Expr::RelationMembershipExpr(_)
                    | Expr::AnyExpr(_)
                    | Expr::CastExpr(_)
            )
        }) {
            Some(Why::UnknownContext)
        } else if known.is_none() {
            Some(Why::TypeUnavailable)
        } else if let Some(tag) = tag {
            if tag == ProjectSQLLiteralTag::Float
                && value.binary64().is_some_and(|x| !x.is_finite())
            {
                Some(Why::Nonfinite)
            } else if !same_value(tag, value, value) {
                Some(Why::ValueRepresentation)
            } else {
                _numeric_reason(ast, position, tag)
            }
        } else {
            Some(Why::NonBuiltin)
        };
        if reason.is_none() && specialized.contains(&position.literal) {
            reason = Some(Why::Specialized);
        }
        if reason.is_none() && !once.contains(&ast.written_literal(position.literal)) {
            reason = Some(Why::RepeatedOperand);
        }
        if reason.is_some() {
            kept.extend(ast.declared_places(position.literal));
        }
        reasons.push(reason);
    }
    let mut bound = Vec::new();
    let mut transports = indexmap::IndexMap::new();
    for ((site, position), mut reason) in plan.literal_sites.iter().zip(&expected).zip(reasons) {
        let declared = ast.declared_places(position.literal);
        if reason.is_none() && declared.iter().any(|place| kept.contains(place)) {
            reason = Some(Why::RepeatedOperand);
        }
        let disposition = if reason.is_none() {
            Disposition::Bound
        } else {
            Disposition::PreservedWithReason
        };
        if site.reason != reason || site.disposition != disposition {
            return Ok(false);
        }
        if let Some(expression) = &position.expression {
            if transports.contains_key(expression) {
                return Ok(false);
            }
            transports.insert(expression, site);
        }
        if reason.is_none() {
            bound.push(site);
        }
    }
    if bound.len() != plan.literal_slots.len() || bound.len() != plan.bind_uses.len() {
        return Ok(false);
    }
    let mut uses = indexmap::IndexMap::new();
    for ((site, slot), r#use) in bound.iter().zip(&plan.literal_slots).zip(&plan.bind_uses) {
        let position = &site.position;
        if !Arc::ptr_eq(&slot.site, site)
            || !position
                .value_type
                .as_ref()
                .is_some_and(|t| Arc::ptr_eq(&slot.value_type, t))
            || slot.tag.value() != slot.value_type.resolved_type.name
            || slot.decimal != _slot_decimal(position, slot.tag)
            || !Arc::ptr_eq(&r#use.slot, slot)
            || !position
                .expression
                .as_ref()
                .is_some_and(|e| Arc::ptr_eq(&r#use.expression, e))
        {
            return Ok(false);
        }
        uses.insert(&r#use.expression, r#use);
    }
    let mut seen = std::collections::HashSet::new();
    for expression in &plan.expressions {
        // `isinstance(expression.expression, LiteralExpr)`: only these can carry one.
        let literal = match expression {
            X::ProjectSQLLiteral(_) | X::ProjectSQLBoundLiteral(_) => true,
            X::ProjectSQLResultReference(e) => matches!(e.expression, Expr::LiteralExpr(_)),
            X::ProjectSQLWindowReference(e) => matches!(e.expression, Expr::LiteralExpr(_)),
            _ => false,
        };
        if !literal {
            continue;
        }
        let r#ref = expression.r#ref();
        if !transports.contains_key(r#ref) {
            return Ok(false);
        }
        let valid = match (uses.get(r#ref), expression) {
            (None, X::ProjectSQLLiteral(_)) => true,
            (Some(r#use), X::ProjectSQLBoundLiteral(e)) => Arc::ptr_eq(&e.r#use, r#use),
            _ => false,
        };
        if !valid {
            return Ok(false);
        }
        seen.insert(r#ref);
    }
    // `seen` is a subset of the transports, so equal sizes are set equality.
    Ok(seen.len() == transports.len())
}

/// The expression that reads a literal through its signs, and the operand that the literal is.
fn _literal_reader(position: &ProjectSQLLiteralPosition) -> Option<(Expr, i64)> {
    let mut reader = None;
    for (around, operand) in &position.ancestry {
        if !matches!(around, Expr::UnaryExpr(_)) {
            reader = Some((*around, *operand));
        }
    }
    reader
}

/// Whether a comparison reads a literal.
fn _literal_compared(position: &ProjectSQLLiteralPosition) -> bool {
    use pietto_ast::ast_nodes::NodeKind as K;
    let comparisons = [K::ComparisonExpr, K::BetweenExpr, K::MembershipExpr];
    _literal_reader(position).is_some_and(|(reader, _)| comparisons.contains(&reader.kind()))
}

/// The digits (before the point, after it) that an expression around a literal has beside a
/// Decimal.
fn _exact_digits(position: &ProjectSQLLiteralPosition, node: Expr) -> Option<(i64, i64)> {
    let typed = position.types.get(&node)?;
    match typed.digits.0 {
        Some(digits) => Some((digits.precision - digits.scale, digits.scale)),
        None => (typed.resolved_type.name == "Int").then_some((19, 0)),
    }
}

/// The type of a slot: that of a Decimal's digits, but none where a comparison reads it.
fn _slot_decimal(
    position: &ProjectSQLLiteralPosition,
    tag: crate::_project::project_sql_plan_literals::ProjectSQLLiteralTag,
) -> Option<(i64, i64)> {
    use crate::_project::project_sql_plan_literals::ProjectSQLLiteralTag as T;
    let typed = tag == T::Decimal && !_literal_compared(position);
    let (whole, places) = _exact_digits(position, Expr::LiteralExpr(position.literal))?;
    typed.then_some((whole + places, places))
}

/// Why a number stays in the text beside other numbers: independently of the builder, from the
/// expressions around it.
#[must_use]
pub fn _numeric_reason(
    ast: &Ast,
    position: &ProjectSQLLiteralPosition,
    tag: crate::_project::project_sql_plan_literals::ProjectSQLLiteralTag,
) -> Option<crate::_project::project_sql_plan_literals::ProjectSQLLiteralReason> {
    use crate::_project::project_sql_plan_literals::{
        ProjectSQLLiteralReason as Why, ProjectSQLLiteralTag as T,
    };
    let is = |node: Expr, name: &str| {
        (position.types.get(&node)).is_some_and(|typed| {
            typed.kind == ValueTypeKind::Known
                && typed.resolved_type.kind == TypeKind::Builtin
                && typed.resolved_type.name == name
        })
    };
    if tag == T::Decimal && _literal_compared(position) {
        let digits = _exact_digits(position, Expr::LiteralExpr(position.literal));
        if digits.is_none_or(|(whole, places)| whole > 35 || places > 30) {
            return Some(Why::ValueRepresentation);
        }
    }
    if tag == T::Int
        && let Some((reader, operand)) = _literal_reader(position)
        && is(reader, "Decimal")
        && (operand != 1 || !matches!(reader, Expr::ConditionalExpr(_)))
    {
        return Some(Why::CountedDigits);
    }
    // More digits than 38 and than each operand has: the exact value may not fit.
    let too_many = |whole: i64, places: i64, operands: [(i64, i64); 2]| {
        let widest = operands.iter().map(|(whole, places)| whole + places).max();
        whole + places > widest.unwrap_or(0).max(38)
    };
    // Floats keep numbers of 15 digits apart, and one of these from each whole number.
    let few_digits = |left: (i64, i64), right: (i64, i64)| {
        let few = |side: (i64, i64)| side.0 + side.1 <= 15;
        few((left.0.max(right.0), left.1.max(right.1)))
            || left.1 == 0 && few(right)
            || right.1 == 0 && few(left)
    };
    for &(around, operand) in &position.ancestry {
        let twice = match around {
            // A test for each bound, so that an exact one beside a Float stays exact.
            Expr::BetweenExpr(id) if operand == 0 => {
                let node = ast.get(id);
                let number = |node: Expr| match node {
                    Expr::LiteralExpr(id) => Some(&ast.get(id).value),
                    _ => None,
                };
                // A bound that is None has no value to keep exact.
                let exact = |node: Expr| {
                    !matches!(number(node), Some(LiteralValue::None))
                        && (is(node, "Int") || is(node, "Decimal"))
                };
                let bounds = [node.lower, node.upper];
                exact(node.value)
                    && bounds.iter().any(|bound| is(*bound, "Float"))
                    && (bounds.iter().filter(|bound| exact(**bound))).any(|bound| {
                        // The digits of a whole number are its own.
                        let digits = |node: Expr| match number(node) {
                            Some(LiteralValue::Int(value)) if is(node, "Int") => {
                                Some((i64::try_from(value.digit_count()).ok()?, 0))
                            }
                            _ => _exact_digits(position, node),
                        };
                        (digits(node.value).zip(digits(*bound)))
                            .is_none_or(|(value, bound)| !few_digits(value, bound))
                    })
            }
            Expr::BinaryExpr(id) => {
                let node = ast.get(id);
                match (node.operator.as_str(), is(around, "Decimal")) {
                    ("/" | "%", decimal) => decimal || tag == T::Decimal,
                    ("*", false) => tag == T::Decimal && is(around, "Float"),
                    (operator, true) => {
                        let left = _exact_digits(position, node.left);
                        let right = _exact_digits(position, node.right);
                        left.zip(right).is_none_or(|(l, r)| match operator {
                            "*" => too_many(l.0 + r.0, l.1 + r.1, [l, r]),
                            _ => too_many(l.0.max(r.0) + 1, l.1.max(r.1), [l, r]),
                        })
                    }
                    _ => false,
                }
            }
            Expr::ConditionalExpr(id) if is(around, "Decimal") => {
                let node = ast.get(id);
                let branches = [node.when_true, node.when_false];
                match branches.map(|branch| _exact_digits(position, branch)) {
                    [Some(a), Some(b)] => too_many(a.0.max(b.0), a.1.max(b.1), [a, b]),
                    _ => true,
                }
            }
            Expr::CastExpr(_) => is(around, "Decimal"),
            _ => false,
        };
        if twice {
            return Some(Why::RepeatedOperand);
        }
    }
    None
}

/// `a is b` for two optional shared objects.
fn same_option<T: ?Sized>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// py: `_project/project_sql_plan_verification.py:6999`
/// Check a supplied immutable envelope against the rooted fixed schema/source;
/// `literal_policy` defaults to `PRESERVE_LITERALS` in Python. `Err` only for an
/// exception class the Python handler does not name.
pub fn verify_fixed_literal_envelope(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    envelope: &ProjectSQLFixedEnvelope,
    literal_policy: ProjectSQLLiteralPolicy,
) -> Result<bool, Raised> {
    use crate::_project::project_sql_plan_literals::same_value;
    let checked = (|| -> Result<bool, Raised> {
        if !_literal_schema(ast, plan, literal_policy)?
            || !Arc::ptr_eq(&envelope.scope, &plan.scope)
            || envelope.policy != literal_policy
            || !_same(&envelope.slots, &plan.literal_slots)
            || !_inventory(
                &envelope.values,
                |v| &v.r#ref,
                &plan.scope,
                ProjectSQLPlanRefKind::FixedLiteralValue,
            )
            || envelope.values.len() != plan.literal_slots.len()
        {
            return Ok(false);
        }
        Ok(plan
            .literal_slots
            .iter()
            .zip(&envelope.values)
            .all(|(slot, value)| {
                Arc::ptr_eq(&value.slot, slot)
                    && value.tag == slot.tag
                    && same_value(
                        value.tag,
                        &value.value,
                        &ast.get(slot.site.position.literal).value,
                    )
            }))
    })();
    match checked {
        Err(raised) if caught(&raised) => Ok(false),
        other => other,
    }
}

/// py: `_project/project_sql_plan_verification.py:7038`
pub fn _literal_origins_and_demands(
    plan: &ProjectSQLPlan,
    mut origin_position: usize,
    mut demand_position: usize,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use crate::_project::project_sql_plan::ProjectSQLDemand as D;
    use crate::_project::project_sql_plan_literals::{
        ProjectSQLLiteralRequirement, Witness, context_index, demand_contexts, origin_parts,
    };
    use ProjectSQLPlanVerificationIssue as Issue;
    let index_error = || Raised::new("IndexError", "tuple index out of range");
    let origin_at = |i: usize| plan.origins.get(i).ok_or_else(index_error);
    let witness_ref = |w: &Witness| match w {
        Witness::ProjectSQLLiteralSite(x) => x.r#ref.clone(),
        Witness::ProjectSQLLiteralSlot(x) => x.r#ref.clone(),
        Witness::ProjectSQLFixedLiteralValue(x) => x.r#ref.clone(),
        Witness::ProjectSQLBindUse(x) => x.r#ref.clone(),
    };
    let witnesses = plan
        .literal_sites
        .iter()
        .cloned()
        .map(Witness::ProjectSQLLiteralSite)
        .chain(
            plan.literal_slots
                .iter()
                .cloned()
                .map(Witness::ProjectSQLLiteralSlot),
        )
        .chain(
            plan.fixed_envelope
                .values
                .iter()
                .cloned()
                .map(Witness::ProjectSQLFixedLiteralValue),
        )
        .chain(
            plan.bind_uses
                .iter()
                .cloned()
                .map(Witness::ProjectSQLBindUse),
        );
    let mut original_refs = indexmap::IndexMap::new();
    for witness in witnesses {
        let (site, antecedents, provenance) = origin_parts(&witness);
        let r#ref = witness_ref(&witness);
        // `R(witness.ref.kind.value)`: each literal ref kind names its origin role.
        let role = ProjectSQLOriginRole::ALL
            .iter()
            .copied()
            .find(|role| role.value() == r#ref.kind.value())
            .ok_or_else(|| Raised::value_error("not a valid ProjectSQLOriginRole"))?;
        let original = origin_at(origin_position)?;
        let spec = _OriginSpec {
            subject: id(&r#ref),
            role,
            provenance,
            owner: id(&site.position.owner),
            cause: site.position.literal.raw(),
            evidence: evidence_id(&ProjectSQLOriginEvidence::Witness(witness)),
            antecedents: antecedents.iter().map(id).collect(),
        };
        if !_origin_matches(original, &spec, &plan.scope, origin_position) {
            return Ok(vec![Issue::Origins]);
        }
        original_refs.insert(r#ref, original.r#ref.clone());
        origin_position += 1;
    }
    if plan.bind_uses.len() != plan.fixed_envelope.values.len() {
        return Ok(vec![Issue::LiteralTransport]);
    }
    let contexts = context_index(plan);
    for (r#use, value) in plan.bind_uses.iter().zip(&plan.fixed_envelope.values) {
        let demand = plan.demands.get(demand_position).ok_or_else(index_error)?;
        let origin = origin_at(origin_position)?;
        let site = &r#use.slot.site;
        let D::ProjectSQLLiteralDemand(demand) = demand else {
            return Ok(vec![Issue::Demands]);
        };
        if !_ref(
            &demand.r#ref,
            &plan.scope,
            ProjectSQLPlanRefKind::Demand,
            demand_position,
        ) || !Arc::ptr_eq(&demand.subject, &r#use.r#ref)
            || !Arc::ptr_eq(&demand.r#use, r#use)
            || !Arc::ptr_eq(&demand.value, value)
            || !_same(&demand.contexts, &demand_contexts(site, &contexts)?)
            || demand.requirements != ProjectSQLLiteralRequirement::ALL
            || !Arc::ptr_eq(&demand.origin, &origin.r#ref)
        {
            return Ok(vec![Issue::Demands]);
        }
        let spec = _OriginSpec {
            subject: id(&demand.r#ref),
            role: ProjectSQLOriginRole::Demand,
            provenance: ProjectSQLOriginProvenance::TypeProof,
            owner: id(&site.position.owner),
            cause: site.position.literal.raw(),
            evidence: id(r#use),
            antecedents: vec![
                id(key(&original_refs, &r#use.r#ref)?),
                id(key(&original_refs, &r#use.slot.r#ref)?),
                id(key(&original_refs, &value.r#ref)?),
            ],
        };
        if !_origin_matches(origin, &spec, &plan.scope, origin_position) {
            return Ok(vec![Issue::Origins]);
        }
        origin_position += 1;
        demand_position += 1;
    }
    Ok(
        if origin_position == plan.origins.len() && demand_position == plan.demands.len() {
            vec![]
        } else {
            vec![Issue::Demands]
        },
    )
}

/// The `parameters` of a `QueryDef` owner; `None` for every other definition.
fn query_parameters_of(
    ast: &Ast,
    owner: &ProjectDeclarationOccurrence,
) -> Option<Vec<Id<QueryParameter>>> {
    use pietto_project_core::py::DefinitionOrValuesRelationDefEtcab6652 as D;
    match owner.definition {
        D::Definition(Definition::QueryDef(id)) => Some(ast.get(id).parameters.clone()),
        _ => None,
    }
}

/// py: `_project/project_sql_plan_verification.py:7117`
/// Only the selected query declares parameters; each is its header entry.
pub fn _query_parameters(
    ast: &Ast,
    plan: &ProjectSQLPlan,
    selected: &Arc<ProjectDeclarationOccurrence>,
) -> Result<bool, Raised> {
    if plan.bindings.definitions.iter().any(|d| {
        let owner = entry_owner(&d.entry);
        !Arc::ptr_eq(&owner, selected)
            && query_parameters_of(ast, &owner).is_some_and(|p| !p.is_empty())
    }) {
        return Ok(false);
    }
    let declared = query_parameters_of(ast, selected).unwrap_or_default();
    if plan.parameters.len() != declared.len() {
        return Ok(false);
    }
    for (ordinal, (actual, parameter)) in plan.parameters.iter().zip(&declared).enumerate() {
        let r#type = ast.get(ast.get(*parameter).r#type);
        if !Arc::ptr_eq(&actual.owner, selected)
            || i64::try_from(ordinal).ok() != Some(actual.ordinal)
            || actual.declaration != *parameter
            || actual.tag != r#type.name
            || *actual.value_type
                != *query_parameter_value_type(&r#type.name, r#type.nullability, actual.decimal)
        {
            return Ok(false);
        }
    }
    for policy in &plan.window_policies {
        let Some(definition) = plan
            .windows
            .iter()
            .find(|window| Arc::ptr_eq(&window.r#ref, &policy.window))
            .and_then(|window| {
                (plan.bindings.definitions.iter())
                    .find(|definition| Arc::ptr_eq(&definition.r#ref, &window.definition))
            })
        else {
            return Ok(false);
        };
        let owner = entry_owner(&definition.entry);
        let offsets: Vec<Expr> =
            crate::_project::project_sql_plan_windows::frame_offsets(ast, &policy.specification)
                .into_iter()
                .filter(|offset| matches!(offset, Expr::ParameterRefExpr(_)))
                .collect();
        if policy.frame_parameters.len() != offsets.len()
            || !(policy.frame_parameters.iter().zip(offsets)).all(|(read, offset)| {
                read.verified(ast, &plan.parameters, &policy.r#ref, &owner, offset)
            })
        {
            return Ok(false);
        }
    }
    // A window argument read names its declaration by header position.
    Ok(plan.window_arguments.iter().all(|argument| {
        let Expr::ParameterRefExpr(read) = argument.expression else {
            return argument.parameter.is_none();
        };
        let read = ast.get(read);
        let Some(parameter) = &argument.parameter else {
            return false;
        };
        let declaration = ast.get(parameter.declaration);
        (read.ordinal as usize) < declared.len()
            && Arc::ptr_eq(parameter, &plan.parameters[read.ordinal as usize])
            && declaration.name == read.name
            && parameter.tag == read.type_name
            && ast.get(declaration.r#type).nullability == read.nullability
    }))
}

/// py: `_project/project_sql_plan_verification.py:7161`
pub fn _verify(
    ast: &Ast,
    plan: &ProjectSQLPlanOrProjectSQLPlanUnavailable,
    completed: &Arc<ProjectConcreteCompletedSemanticResult>,
    bundle: &Arc<ProjectIRQueryBlockAnalysisBundle>,
    selected: &Arc<ProjectDeclarationOccurrence>,
    policy: ProjectSQLLiteralPolicy,
    envelope: Option<&Arc<ProjectSQLFixedEnvelope>>,
) -> Result<Vec<ProjectSQLPlanVerificationIssue>, Raised> {
    use ProjectSQLPlanVerificationIssue as Issue;
    let ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan) = plan else {
        return Ok(vec![Issue::NonConcrete]);
    };
    let result = (|| -> Result<_, Raised> {
        let bindings = ProjectSQLBindingsOrProjectSQLPlanUnavailable::ProjectSQLBindings(
            plan.bindings.clone(),
        );
        let issues = _verify_bindings(ast, &bindings, completed, bundle, selected)?;
        if !issues.is_empty() {
            return Ok(issues);
        }
        if !_query_parameters(ast, plan, selected)? {
            return Ok(vec![Issue::QueryParameters]);
        }
        let issues = _whole_plan(ast, plan)?;
        if !issues.is_empty() {
            return Ok(issues);
        }
        match envelope {
            Some(envelope)
                if Arc::ptr_eq(envelope, &plan.fixed_envelope)
                    && verify_fixed_literal_envelope(ast, plan, envelope, policy)? =>
            {
                Ok(Vec::new())
            }
            _ => Ok(vec![Issue::LiteralTransport]),
        }
    })();
    match result {
        Err(raised) if caught(&raised) => Ok(vec![Issue::Structure]),
        other => other,
    }
}

/// py: `_project/project_sql_plan_verification.py:7195`
pub struct ProjectSQLPlanVerification {
    pub plan: ProjectSQLPlanOrProjectSQLPlanUnavailable,
    pub completed: Arc<ProjectConcreteCompletedSemanticResult>,
    pub analysis_bundle: Arc<ProjectIRQueryBlockAnalysisBundle>,
    pub selected_owner: Arc<ProjectDeclarationOccurrence>,
    pub literal_policy: ProjectSQLLiteralPolicy,
    pub envelope: Option<Arc<ProjectSQLFixedEnvelope>>,
    pub issues: Vec<ProjectSQLPlanVerificationIssue>,
}
impl PartialEq for ProjectSQLPlanVerification {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for ProjectSQLPlanVerification {}
impl std::hash::Hash for ProjectSQLPlanVerification {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl ProjectSQLPlanVerification {
    /// py: lines 7195-7225 (the dataclass `__init__` and its `__post_init__`). Every argument is
    /// part of the mark, so a changed input checks again; `ast` is not (Python's check reads it
    /// through the plan).
    pub fn new(
        ast: &Ast,
        plan: ProjectSQLPlanOrProjectSQLPlanUnavailable,
        completed: Arc<ProjectConcreteCompletedSemanticResult>,
        analysis_bundle: Arc<ProjectIRQueryBlockAnalysisBundle>,
        selected_owner: Arc<ProjectDeclarationOccurrence>,
        literal_policy: ProjectSQLLiteralPolicy,
        envelope: Option<Arc<ProjectSQLFixedEnvelope>>,
    ) -> Result<Self, Raised> {
        let envelope = match (envelope, &plan) {
            (None, ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan)) => {
                Some(plan.fixed_envelope.clone())
            }
            (envelope, _) => envelope,
        };
        use pietto_project_base::_project::project_verification_scope::{Subject, once};
        /// py: `_PlanRefused` (the issues), or what the complete check raised.
        enum Refused {
            Issues(Vec<ProjectSQLPlanVerificationIssue>),
            Raised(Raised),
        }
        thread_local! {
            /// The policy members and `None`: Python's singletons, one identity per value
            /// (marks are per thread).
            static CONSTANTS: [Subject; 3] = [
                Arc::new(ProjectSQLLiteralPolicy::PreserveLiterals),
                Arc::new(ProjectSQLLiteralPolicy::BindSafeLiterals),
                Arc::new(()),
            ];
        }
        let constant = |index: usize| CONSTANTS.with(|constants| constants[index].clone());
        let subjects: [Subject; 6] = [
            match &plan {
                ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlan(plan) => plan.clone(),
                ProjectSQLPlanOrProjectSQLPlanUnavailable::ProjectSQLPlanUnavailable(plan) => {
                    plan.clone()
                }
            },
            completed.clone(),
            analysis_bundle.clone(),
            selected_owner.clone(),
            constant(match literal_policy {
                ProjectSQLLiteralPolicy::PreserveLiterals => 0,
                ProjectSQLLiteralPolicy::BindSafeLiterals => 1,
            }),
            envelope
                .clone()
                .map_or_else(|| constant(2), |envelope| envelope as Subject),
        ];
        let checked = once(
            "project_sql_plan_verification._verify_project_sql_plan",
            &subjects,
            || {
                let issues = _verify(
                    ast,
                    &plan,
                    &completed,
                    &analysis_bundle,
                    &selected_owner,
                    literal_policy,
                    envelope.as_ref(),
                )
                .map_err(Refused::Raised)?;
                if issues.is_empty() {
                    Ok(())
                } else {
                    Err(Refused::Issues(issues))
                }
            },
        );
        let issues = match checked {
            Ok(()) => Vec::new(),
            Err(Refused::Issues(issues)) => issues,
            Err(Refused::Raised(raised)) => return Err(raised),
        };
        Ok(Self {
            plan,
            completed,
            analysis_bundle,
            selected_owner,
            literal_policy,
            envelope,
            issues,
        })
    }
    /// py: line 7228
    pub fn verified(&self) -> bool {
        self.issues.is_empty()
    }
}

/// py: `_project/project_sql_plan_verification.py:7232`
/// `literal_policy` defaults to `PRESERVE_LITERALS` in Python.
pub fn verify_project_sql_plan(
    ast: &Ast,
    plan: &ProjectSQLPlanOrProjectSQLPlanUnavailable,
    completed: &Arc<ProjectConcreteCompletedSemanticResult>,
    analysis_bundle: &Arc<ProjectIRQueryBlockAnalysisBundle>,
    selected_owner: &Arc<ProjectDeclarationOccurrence>,
    literal_policy: ProjectSQLLiteralPolicy,
    envelope: Option<&Arc<ProjectSQLFixedEnvelope>>,
) -> Result<Arc<ProjectSQLPlanVerification>, Raised> {
    ProjectSQLPlanVerification::new(
        ast,
        plan.clone(),
        completed.clone(),
        analysis_bundle.clone(),
        selected_owner.clone(),
        literal_policy,
        envelope.cloned(),
    )
    .map(Arc::new)
}

/// py: `_project/project_sql_plan_verification.py:7252`
pub struct CompiledSQLPlanVerification {
    pub plan: std::sync::Arc<crate::_project::project_sql_plan::CompiledSQLPlan>,
    pub completed: std::sync::Arc<
        pietto_project_core::_project::project_completed_semantics::CompiledCompletedSemanticResult,
    >,
    pub selected_owner: std::sync::Arc<
        pietto_project_core::_project::module_attribution::CompiledDeclarationOccurrence,
    >,
}
impl PartialEq for CompiledSQLPlanVerification {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledSQLPlanVerification {}
impl std::hash::Hash for CompiledSQLPlanVerification {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}
impl CompiledSQLPlanVerification {
    /// py: line 7258
    pub fn literal_policy(
        &self,
    ) -> crate::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy {
        self.plan.literal_policy
    }
    /// py: line 7262
    pub fn verified(&self) -> bool {
        true
    }
}

type CompiledResult<T> =
    Result<T, pietto_project_base::_project::project_compiled_schema::SchemaError>;

/// `records[value]` of the compiled root (a missing or non-address key is a KeyError).
fn compiled_record<'a>(
    records: &'a crate::_project::project_sql_plan::CompiledRecords,
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> CompiledResult<&'a Arc<pietto_project_base::_project::project_compiled_schema::Record>> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    value
        .address()
        .and_then(|address| records.get(address))
        .ok_or(SchemaError::Python("KeyError"))
}

/// `refs[value]` of the compiled plan.
fn compiled_reference<'a>(
    refs: &'a crate::_project::project_sql_plan::CompiledRefs,
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> CompiledResult<
    &'a Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>,
> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    value
        .address()
        .and_then(|address| refs.get(address))
        .ok_or(SchemaError::Python("KeyError"))
}

/// `tuple(value)` of a record field (checked records hold tuples there).
fn compiled_items(
    value: &pietto_project_base::_project::project_compiled_schema::Value,
) -> CompiledResult<&[pietto_project_base::_project::project_compiled_schema::Value]> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    value.tuple().ok_or(SchemaError::Python("TypeError"))
}

/// `a is b` over two reference tuples, length first.
fn same_references(
    actual: &[Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >],
    expected: &[Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >],
) -> bool {
    actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// `value == text` for a record value.
fn value_is(
    value: &pietto_project_base::_project::project_compiled_schema::Value,
    text: &str,
) -> bool {
    matches!(value, pietto_project_base::_project::project_compiled_schema::Value::Str(s) if s == text)
}

/// py: `_project/project_sql_plan_verification.py:7266`
///
/// # Errors
/// `CompiledError("COMPILED_PLAN_…")` (or a lower layer's) for a failed check, or the Python
/// exception class a malformed record graph raises.
/// `port` is the completion port the compiled IR verifier reads (emit's `CompletionPortImpl`).
pub fn _verify_compiled_sql_plan(
    port: &dyn pietto_project_core::ports::CompletionPort,
    plan: &Arc<crate::_project::project_sql_plan::CompiledSQLPlan>,
) -> CompiledResult<Arc<CompiledSQLPlanVerification>> {
    use crate::_project::project_sql_emission_parameters::{
        HEADER_PHYSICAL, Original, PHYSICAL, Parameter, Slot, parameter_physical, same_value,
    };
    use crate::_project::project_sql_plan_expressions::CompiledPlanValue as V;
    use pietto_ir::ir::model::SymbolNamespace;
    use pietto_project_base::_project::project_compiled_schema::{
        Address, SchemaError, Value, selected_relations,
    };
    use pietto_project_base::moved::_project::project_compiled_verification::need;
    use std::collections::{HashMap, HashSet};

    let same = |left: &crate::_project::project_sql_emission_parameters::PyValue,
                right: &crate::_project::project_sql_emission_parameters::PyValue| {
        same_value(left, right).map_err(|error| SchemaError::Python(error.class))
    };
    pietto_qbir::_project::project_query_block_ir_verification::verify_compiled_query_block_ir(
        port, &plan.ir,
    )?;
    let ir = &plan.ir;
    let root = &ir.completed.root;
    let records = &root.records;
    let query = Value::Address(root.description.query.clone());
    let active = selected_relations(records, compiled_record(records, &query)?)?;
    // `plan.scope is ir.scope` holds by type; `plan.references is ir.references` compares the
    // plan's copy of the map entry by entry.
    need(
        plan.references.len() == ir.references.len()
            && plan
                .references
                .iter()
                .zip(&ir.references)
                .all(|((a, x), (b, y))| a == b && Arc::ptr_eq(x, y)),
        "PLAN_SCOPE",
    )?;
    need(
        plan.definitions.len() == ir.operators.len(),
        "PLAN_DEFINITIONS",
    )?;
    let mut expected_ports: indexmap::IndexMap<
        Address,
        &Arc<crate::_project::project_sql_plan::CompiledSQLPort>,
    > = indexmap::IndexMap::new();
    let mut expected_sources = Vec::new();
    for (definition, operator) in plan.definitions.iter().zip(&ir.operators) {
        need(
            Arc::ptr_eq(&definition.r#ref, &operator.r#ref)
                && Arc::ptr_eq(&definition.entry, operator),
            "PLAN_DEFINITION",
        )?;
        need(
            definition.exports.len() == operator.fields.len(),
            "PLAN_EXPORTS",
        )?;
        for (port, retained) in definition.exports.iter().zip(&operator.fields) {
            let address = Address::new(&retained.r#ref.kind, retained.r#ref.position);
            need(
                Arc::ptr_eq(&port.r#ref, &retained.r#ref)
                    && Arc::ptr_eq(&port.owner, &operator.r#ref)
                    && Arc::ptr_eq(&port.field, retained)
                    && port.identity.name == retained.evidence.name,
                "PLAN_PORT",
            )?;
            need(!expected_ports.contains_key(&address), "PLAN_PORT_ALIAS")?;
            expected_ports.insert(address, port);
        }
        if operator.kind == "source"
            && active.contains(&Value::Address(operator.record.address.clone()))
        {
            expected_sources.push(operator);
        }
    }
    need(
        plan.ports.len() == expected_ports.len()
            && expected_ports
                .iter()
                .all(|(k, v)| plan.ports.get(k).is_some_and(|p| Arc::ptr_eq(p, v))),
        "PLAN_PORT_INVENTORY",
    )?;
    need(plan.sources.len() == expected_sources.len(), "PLAN_SOURCES")?;
    for (source, operator) in plan.sources.iter().zip(&expected_sources) {
        need(
            Arc::ptr_eq(&source.r#ref, &operator.r#ref) && Arc::ptr_eq(&source.source, operator),
            "PLAN_SOURCE",
        )?;
    }
    let entry = compiled_record(records, &query)?;
    let exports = entry.get("exports")?;
    let mut output = exports
        .tuple()
        .is_some_and(|e| e.len() == plan.exports.len());
    if output {
        for (port, address) in plan.exports.iter().zip(compiled_items(exports)?) {
            let expected = address
                .address()
                .and_then(|a| plan.ports.get(a))
                .ok_or(SchemaError::Python("KeyError"))?;
            if !Arc::ptr_eq(port, expected) {
                output = false;
                break;
            }
        }
    }
    need(output, "PLAN_OUTPUT")?;
    let facts: indexmap::IndexMap<
        &Address,
        &Arc<pietto_project_core::_project::project_completed_semantics::CompiledScalarFact>,
    > = ir
        .completed
        .facts
        .iter()
        .map(|f| (&*f.address, f))
        .collect();
    let expression_kinds = [
        "literal",
        "null_literal",
        "parameter_read",
        "read",
        "operation",
    ];
    let expected_expressions: HashSet<&Address> = facts
        .keys()
        .copied()
        .filter(|a| expression_kinds.contains(&a.kind.as_str()))
        .collect();
    need(
        plan.expressions.len() == expected_expressions.len()
            && plan
                .expressions
                .keys()
                .all(|a| expected_expressions.contains(&**a)),
        "PLAN_EXPRESSION_INVENTORY",
    )?;
    let declared: Vec<_> = records
        .values()
        .filter(|r| r.address.kind == "parameter")
        .collect();
    need(
        plan.parameters.len() == declared.len()
            && plan
                .parameters
                .iter()
                .zip(&declared)
                .all(|(parameter, record)| {
                    let decimal = parameter.decimal.map_or(Value::None, |(p, s)| {
                        Value::Tuple(vec![Value::Int(p), Value::Int(s)])
                    });
                    Value::Tuple(vec![
                        Value::Int(parameter.ordinal),
                        Value::str(&parameter.label),
                        Value::str(&parameter.tag),
                        Value::Bool(parameter.nullable),
                        decimal,
                    ]) == Value::Tuple(record.values.get(1..).unwrap_or_default().to_vec())
                }),
        "PLAN_PARAMETERS",
    )?;
    let parameter_of: HashMap<
        &Address,
        &Arc<crate::_project::project_sql_plan_expressions::CompiledQueryParameter>,
    > = declared
        .iter()
        .map(|r| &r.address)
        .zip(&plan.parameters)
        .collect();
    // shortcut: Python walks this set in hash order; facts order picks the same failure unless two
    // identities fail differently (a KeyError and a check), which only a forged plan has.
    let expected_identities: Vec<&Address> = facts
        .iter()
        .filter(|(a, f)| a.kind == "operation" && f.operator.is_some())
        .map(|(a, _)| *a)
        .collect();
    need(
        plan.expression_identities.len() == expected_identities.len()
            && expected_identities
                .iter()
                .all(|a| plan.expression_identities.contains_key(*a)),
        "PLAN_EXPRESSION_IDENTITIES",
    )?;
    for address in &expected_identities {
        let fact = facts[address];
        let Some((role, token)) = &fact.operator else {
            continue;
        };
        let identity = &plan.expression_identities[*address];
        let reference = plan
            .references
            .get(*address)
            .ok_or(SchemaError::Python("KeyError"))?;
        let negated = matches!(
            (role.as_str(), token.as_str()),
            ("membership", "not_in") | ("null_test", "is_not_null")
        );
        need(
            Arc::ptr_eq(&identity.r#ref, reference)
                && Arc::ptr_eq(&identity.value_type, &fact.value_type)
                && identity.expression.operator.as_deref() == Some(token.as_str())
                && identity.expression.negated == negated
                && if role == "scalar_call" {
                    identity.callee_symbol.as_ref().is_some_and(|s| {
                        s.namespace == SymbolNamespace::Callable && s.name == *token
                    })
                } else {
                    identity.callee_symbol.is_none()
                },
            "PLAN_EXPRESSION_IDENTITY",
        )?;
    }
    let sites: Vec<_> = records
        .values()
        .filter(|r| r.address.kind == "site")
        .collect();
    let slots: Vec<_> = records
        .values()
        .filter(|r| r.address.kind == "slot")
        .collect();
    need(
        plan.literal_sites.len() == sites.len() && plan.literal_slots.len() == slots.len(),
        "PLAN_LITERAL_INVENTORY",
    )?;
    let mut bound: HashSet<Value> = HashSet::new();
    for slot in &slots {
        bound.insert(slot.get("literal")?.clone());
    }
    for (address, expression) in &plan.expressions {
        let fact = facts[&**address];
        let key = Value::Address((**address).clone());
        let kind_ok = match expression {
            V::CompiledBoundLiteral(_) => bound.contains(&key),
            V::CompiledLiteral(_) => {
                !bound.contains(&key) && matches!(address.kind.as_str(), "literal" | "null_literal")
            }
            V::CompiledParameterRead(_) => {
                !bound.contains(&key) && address.kind == "parameter_read"
            }
            V::CompiledPlanValueBase(_) => {
                !bound.contains(&key)
                    && !matches!(
                        address.kind.as_str(),
                        "literal" | "null_literal" | "parameter_read"
                    )
            }
        };
        let mut ok = kind_ok;
        if ok {
            let reference = plan
                .references
                .get(&**address)
                .ok_or(SchemaError::Python("KeyError"))?;
            ok = Arc::ptr_eq(expression.r#ref(), reference)
                && Arc::ptr_eq(expression.value_type(), &fact.value_type);
        }
        if ok && address.kind == "parameter_read" {
            ok = match expression {
                V::CompiledParameterRead(read) => {
                    let declared = compiled_record(records, &key)?.get("parameter")?;
                    let parameter = declared
                        .address()
                        .and_then(|a| parameter_of.get(a))
                        .ok_or(SchemaError::Python("KeyError"))?;
                    Arc::ptr_eq(&read.parameter, parameter)
                }
                _ => false,
            };
        }
        need(ok, "PLAN_EXPRESSION")?;
        let primitive = expression.expression();
        need(
            same(&primitive.value, &fact.value)?
                && primitive.operator.as_deref() == fact.operator.as_ref().map(|(_, t)| t.as_str())
                && primitive.negated
                    == (fact
                        .operator
                        .as_ref()
                        .is_some_and(|(r, t)| r == "null_test" && t == "is_not_null")),
            "PLAN_SCALAR",
        )?;
        let operands = match expression {
            V::CompiledLiteral(v) => &v.operands,
            V::CompiledBoundLiteral(v) => &v.operands,
            V::CompiledParameterRead(v) => &v.operands,
            V::CompiledPlanValueBase(v) => &v.operands,
        };
        let mut same_operands = operands.len() == fact.operands.len();
        if same_operands {
            for (a, b) in operands.iter().zip(&fact.operands) {
                let reference = plan
                    .references
                    .get(&**b)
                    .ok_or(SchemaError::Python("KeyError"))?;
                if !Arc::ptr_eq(a, reference) {
                    same_operands = false;
                    break;
                }
            }
        }
        need(same_operands, "PLAN_OPERANDS")?;
    }
    for (site, record) in plan.literal_sites.iter().zip(&sites) {
        need(
            Arc::ptr_eq(
                &site.r#ref,
                compiled_reference(&plan.references, &Value::Address(record.address.clone()))?,
            ),
            "PLAN_SITE",
        )?;
        let site_address = Value::Address(record.address.clone());
        let originals = [
            records.with("literal", "site", &site_address)?,
            records.with("null_literal", "site", &site_address)?,
        ]
        .concat();
        need(originals.len() == 1, "PLAN_SITE_LITERAL")?;
        let original = originals[0];
        let literal = &site.position.literal;
        let literal_ok = if original.address.kind == "literal" {
            let expression = plan
                .expressions
                .get(&original.address)
                .ok_or(SchemaError::Python("KeyError"))?;
            Arc::ptr_eq(literal, expression.expression())
        } else {
            matches!(
                literal.value,
                crate::_project::project_sql_emission_parameters::PyValue::None
            ) && literal.operator.is_none()
                && !literal.negated
        };
        let ok = literal_ok
            && Arc::ptr_eq(
                &site.position.expression,
                compiled_reference(&plan.references, &Value::Address(original.address.clone()))?,
            )
            && value_is(record.get("role")?, site.position.role.value())
            && site.position.ancestry == *record.get("ancestry")?
            && value_is(record.get("disposition")?, site.disposition.value())
            && match site.reason {
                None => matches!(record.get("reason")?, Value::None),
                Some(reason) => value_is(record.get("reason")?, reason.value()),
            };
        need(ok, "PLAN_SITE_CORRESPONDENCE")?;
    }
    for (slot, record) in plan.literal_slots.iter().zip(&slots) {
        // `plan.references[record.get("site")]` is read once per site, so never without one.
        let here: Vec<_> = if plan.literal_sites.is_empty() {
            Vec::new()
        } else {
            let site_ref = compiled_reference(&plan.references, record.get("site")?)?;
            plan.literal_sites
                .iter()
                .filter(|s| Arc::ptr_eq(&s.r#ref, site_ref))
                .collect()
        };
        need(
            here.len() == 1
                && Arc::ptr_eq(&slot.site, here[0])
                && Arc::ptr_eq(
                    &slot.r#ref,
                    compiled_reference(&plan.references, &Value::Address(record.address.clone()))?,
                )
                && value_is(record.get("tag")?, slot.tag.value())
                && slot.decimal
                    == pietto_project_core::_project::project_completed_semantics::compiled_slot_digits(
                        records, record,
                    )?,
            "PLAN_SLOT",
        )?;
        let expression = record
            .get("literal")?
            .address()
            .and_then(|a| plan.expressions.get(a))
            .ok_or(SchemaError::Python("KeyError"))?;
        let V::CompiledBoundLiteral(bound_literal) = expression else {
            return Err(SchemaError::Python("AttributeError"));
        };
        need(
            Arc::ptr_eq(&bound_literal.r#use.slot, slot)
                && Arc::ptr_eq(&bound_literal.r#use.expression, &bound_literal.r#ref),
            "PLAN_BOUND_EXPRESSION",
        )?;
    }
    need(
        plan.fixed_envelope.values.len() == slots.len(),
        "PLAN_FIXED_VALUES",
    )?;
    for (fixed, slot) in plan.fixed_envelope.values.iter().zip(&plan.literal_slots) {
        need(
            Arc::ptr_eq(&fixed.slot, slot)
                && fixed.tag == slot.tag
                && same(&fixed.value, &slot.site.position.literal.value)?,
            "PLAN_FIXED_VALUE",
        )?;
    }
    let family = compiled_record(records, &Value::Address(Address::new("target", 0)))?
        .get("family")?
        .clone();
    // `PHYSICAL[family].get(tag) or HEADER_PHYSICAL[family].get(tag)`: an unknown family is a KeyError.
    let physical = |tag: &str| -> CompiledResult<Option<&'static str>> {
        let known = |table: &[(&str, &[(&str, &str)])]| matches!(&family, Value::Str(name) if table.iter().any(|(n, _)| n == name));
        let Value::Str(name) = &family else {
            return Err(SchemaError::Python("KeyError"));
        };
        if !known(PHYSICAL) {
            return Err(SchemaError::Python("KeyError"));
        }
        if let Some(found) = crate::_project::project_sql_emission_parameters::physical(name, tag) {
            return Ok(Some(found));
        }
        if !known(HEADER_PHYSICAL) {
            return Err(SchemaError::Python("KeyError"));
        }
        Ok(parameter_physical(name, tag))
    };
    let uses: Vec<_> = records
        .values()
        .filter(|r| r.address.kind == "native_use")
        .collect();
    need(
        plan.parameter_uses.len() == uses.len(),
        "PLAN_PARAMETER_INVENTORY",
    )?;
    // `allocated`: the owners in first-use order, by identity.
    #[derive(Clone)]
    enum Key {
        Parameter(Arc<crate::_project::project_sql_plan_expressions::CompiledQueryParameter>),
        Slot(Arc<crate::_project::project_sql_plan::CompiledLiteralSlot>),
    }
    let same_key = |a: &Key, b: &Key| match (a, b) {
        (Key::Parameter(a), Key::Parameter(b)) => Arc::ptr_eq(a, b),
        (Key::Slot(a), Key::Slot(b)) => Arc::ptr_eq(a, b),
        _ => false,
    };
    let mut allocated: Vec<Key> = Vec::new();
    let mut owned: HashSet<Address> = HashSet::new();
    for (r#use, record) in plan.parameter_uses.iter().zip(&uses) {
        let owner = record
            .get("slot")?
            .address()
            .ok_or(SchemaError::Python("AttributeError"))?;
        let (original, slot, parameter, key, tag) = if owner.kind == "parameter_read" {
            // One native occurrence per writing of a read; reads of one parameter share $n.
            owned.insert(owner.clone());
            let original = plan
                .expressions
                .get(owner)
                .ok_or(SchemaError::Python("KeyError"))?;
            let V::CompiledParameterRead(read) = original else {
                return Err(SchemaError::Python("AttributeError"));
            };
            let parameter = read.parameter.clone();
            let tag = parameter.tag.clone();
            (
                original,
                None,
                Some(parameter.clone()),
                Key::Parameter(parameter),
                tag,
            )
        } else {
            let slot = compiled_index(&plan.literal_slots, owner.position)?.clone();
            let literal =
                compiled_record(records, &Value::Address(owner.clone()))?.get("literal")?;
            let original = literal
                .address()
                .and_then(|a| plan.expressions.get(a))
                .ok_or(SchemaError::Python("KeyError"))?;
            let tag = slot.tag.value().to_owned();
            (original, Some(slot.clone()), None, Key::Slot(slot), tag)
        };
        if !allocated.iter().any(|s| same_key(s, &key)) {
            allocated.push(key.clone());
        }
        let expected_index = if value_is(&family, "mysql") {
            r#use.ordinal + 1
        } else {
            allocated
                .iter()
                .position(|s| same_key(s, &key))
                .unwrap_or_default() as i64
                + 1
        };
        need(
            r#use.original == Original::Compiled(original.clone())
                && r#use.slot == slot.map(Slot::Compiled)
                && r#use.parameter == parameter.map(Parameter::Compiled)
                && r#use.ordinal == record.address.position
                && r#use.server_index == expected_index
                && Value::Int(expected_index) == *record.get("index")?
                && physical(&tag)? == Some(r#use.physical_type.as_str()),
            "PLAN_PARAMETER_USE",
        )?;
    }
    let reads: HashSet<&Address> = plan
        .expressions
        .keys()
        .map(|a| &**a)
        .filter(|a| a.kind == "parameter_read")
        .collect();
    need(
        plan.literal_slots.iter().all(|slot| {
            allocated
                .iter()
                .any(|s| matches!(s, Key::Slot(s) if Arc::ptr_eq(s, slot)))
        }) && owned.len() == reads.len()
            && owned.iter().all(|a| reads.contains(a)),
        "PLAN_SLOT_USE_CLOSURE",
    )?;
    need(
        value_is(
            compiled_record(records, &Value::Address(Address::new("policy", 0)))?
                .get("literal_policy")?,
            plan.literal_policy.value(),
        ),
        "PLAN_LITERAL_POLICY",
    )?;
    crate::_project::project_sql_plan_windows::verify_compiled_window_policies(plan)?;
    crate::_project::project_sql_plan_requirements::verify_compiled_semantic_references(plan)?;
    _verify_compiled_match_inventory(plan)?;
    let block: Arc<dyn pietto_project_core::ports::CompiledIrBlock> = ir.clone();
    pietto_project_core::_project::project_joined_aggregation::verify_compiled_aggregate_evidence(
        &block,
        &plan.aggregate_evidence,
    )?;
    let expected_risks: Vec<_> = plan
        .aggregate_evidence
        .iter()
        .flat_map(|evidence| {
            let stage = evidence.stage.r#ref().clone();
            evidence
                .risks()
                .into_iter()
                .map(move |risk| (stage.clone(), risk))
        })
        .collect();
    need(
        plan.aggregate_risks.len() == expected_risks.len(),
        "PLAN_AGGREGATE_RISKS",
    )?;
    for (i, (risk, (stage, source))) in plan.aggregate_risks.iter().zip(&expected_risks).enumerate()
    {
        need(
            risk.r#ref.kind == "aggregate_risk"
                && risk.r#ref.position == i as i64
                && Arc::ptr_eq(&risk.aggregation, stage)
                && risk.source == *source,
            "PLAN_AGGREGATE_RISK",
        )?;
    }
    _verify_compiled_collects(plan)?;
    _verify_compiled_unnests(plan)?;
    Ok(Arc::new(CompiledSQLPlanVerification {
        plan: plan.clone(),
        completed: ir.completed.clone(),
        selected_owner: ir.selected.owner.clone(),
    }))
}

/// `sequence[index]` with Python's negative indexing.
fn compiled_index<T>(items: &[T], index: i64) -> CompiledResult<&T> {
    use pietto_project_base::_project::project_compiled_schema::SchemaError;
    let len = items.len() as i64;
    let at = if index < 0 { index + len } else { index };
    usize::try_from(at)
        .ok()
        .and_then(|at| items.get(at))
        .ok_or(SchemaError::Python("IndexError"))
}

/// `len(actual) == len(expected) and all(a is refs[b] ...)`: a missing reference is a KeyError
/// once the walk reaches it.
fn references_match(
    actual: &[Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >],
    expected: &[pietto_project_base::_project::project_compiled_schema::Value],
    refs: &crate::_project::project_sql_plan::CompiledRefs,
) -> CompiledResult<bool> {
    if actual.len() != expected.len() {
        return Ok(false);
    }
    for (a, b) in actual.iter().zip(expected) {
        if !Arc::ptr_eq(a, compiled_reference(refs, b)?) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `tuple(refs[value] for value in values)`.
fn references_of<'a>(
    values: &[pietto_project_base::_project::project_compiled_schema::Value],
    refs: &'a crate::_project::project_sql_plan::CompiledRefs,
) -> CompiledResult<
    Vec<&'a Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>>,
> {
    values
        .iter()
        .map(|value| compiled_reference(refs, value))
        .collect()
}

/// py: `_project/project_sql_plan_verification.py:7636`
/// Each compiled Collect record against its own records: one per Collect operation, in operation
/// order, never deleted, copied, reordered or grafted from another root.
///
/// # Errors
/// `CompiledError("COMPILED_PLAN_COLLECT…")`, or where Python's record reads raise.
pub fn _verify_compiled_collects(
    plan: &crate::_project::project_sql_plan::CompiledSQLPlan,
) -> CompiledResult<()> {
    use pietto_project_base::_project::project_compiled_schema::{COLLECT_OPERATOR, Record, Value};
    use pietto_project_base::moved::_project::project_compiled_verification::need;
    let (records, refs) = (&plan.ir.completed.root.records, &plan.references);
    let addresses = |found: Vec<&Arc<Record>>| -> Vec<Value> {
        (found.iter())
            .map(|r| Value::Address(r.address.clone()))
            .collect()
    };
    let mut operations = Vec::new();
    for r in records.values() {
        if r.address.kind == "operation"
            && r.get("operator")?
                .is_pair(COLLECT_OPERATOR.0, COLLECT_OPERATOR.1)
        {
            operations.push(r);
        }
    }
    need(
        plan.collects.len() == operations.len(),
        "PLAN_COLLECT_INVENTORY",
    )?;
    for (collect, operation) in plan.collects.iter().zip(&operations) {
        let address = Value::Address(operation.address.clone());
        let uses = records.with("expression_block_use", "operation", &address)?;
        let ports = addresses(records.with("port", "source", &address)?);
        need(uses.len() == 1 && ports.len() == 1, "PLAN_COLLECT")?;
        let r#use = uses[0];
        let use_address = Value::Address(r#use.address.clone());
        let producer = r#use.get("producer")?;
        let children = addresses(records.with("port", "owner", producer)?);
        let captures = addresses(records.with("capture_use", "read", &use_address)?);
        need(
            Arc::ptr_eq(&collect.r#ref, compiled_reference(refs, &address)?)
                && Arc::ptr_eq(
                    &collect.block,
                    compiled_reference(refs, r#use.get("consumer")?)?,
                )
                && Arc::ptr_eq(&collect.export, compiled_reference(refs, &ports[0])?)
                && Arc::ptr_eq(&collect.r#use, compiled_reference(refs, &use_address)?)
                && Arc::ptr_eq(&collect.producer, compiled_reference(refs, producer)?)
                && !children.is_empty()
                && references_match(&collect.children, &children, refs)?
                && references_match(&collect.captures, &captures, refs)?,
            "PLAN_COLLECT",
        )?;
    }
    Ok(())
}

/// py: `_project/project_sql_plan_verification.py:7699`
/// Rebind each private Unnest to its one JOIN and collection port.
///
/// # Errors
/// `CompiledError("COMPILED_PLAN_UNNEST…")`, or where Python's record reads raise.
pub fn _verify_compiled_unnests(
    plan: &crate::_project::project_sql_plan::CompiledSQLPlan,
) -> CompiledResult<()> {
    use pietto_project_base::_project::project_compiled_schema::{
        SchemaError, Value, collection_source,
    };
    use pietto_project_base::moved::_project::project_compiled_verification::need;
    let (records, refs) = (&plan.ir.completed.root.records, &plan.references);
    let described: Vec<_> = records
        .values()
        .filter(|r| r.address.kind == "unnest")
        .collect();
    need(
        plan.unnests.len() == described.len(),
        "PLAN_UNNEST_INVENTORY",
    )?;
    for (image, record) in plan.unnests.iter().zip(&described) {
        let [owner, position, source, fields, outputs, layout] = record.values.as_slice() else {
            return Err(SchemaError::Python("ValueError"));
        };
        let address = Value::Address(record.address.clone());
        let joint = match layout.tuple() {
            Some(items) if items.len() == 5 => Some(&items[2]),
            _ => None,
        };
        let joins: Vec<_> = records
            .values()
            .filter(|r| {
                r.address.kind == "join"
                    && joint.is_some_and(|j| *j == Value::Address(r.address.clone()))
            })
            .collect();
        let right = match joins.first() {
            None => None,
            Some(join) => Some(compiled_record(
                records,
                compiled_index(compiled_items(join.get("inputs")?)?, 1)?,
            )?),
        };
        let source_record = source.address().and_then(|a| records.get(a));
        let source_operation = collection_source(records, source)?;
        let mut internal = Vec::new();
        if let Some(join) = joins.first() {
            let join_address = Value::Address(join.address.clone());
            for r in records.with("port", "owner", &join_address)? {
                let found = r.get("source")? == source || {
                    let value = compiled_record(records, r.get("source")?)?;
                    value.address.kind == "join_value"
                        && *value.get("owner")? == join_address
                        && compiled_record(records, value.get("input")?)?.get("port")? == source
                        && compiled_record(records, value.get("input")?)?.get("use")?
                            == compiled_index(compiled_items(join.get("inputs")?)?, 0)?
                };
                if found {
                    internal.push(r);
                }
            }
        }
        // shortcut: a non-tuple `fields`/`outputs` raises TypeError here, before the earlier
        // checks of the chain; the description verifier rejects such an unnest record first.
        let fields_list = compiled_items(fields)?;
        let outputs_list = compiled_items(outputs)?;
        let layout_items = layout.tuple().unwrap_or_default();
        let ok = Arc::ptr_eq(&image.r#ref, compiled_reference(refs, &address)?)
            && Arc::ptr_eq(&image.owner, compiled_reference(refs, owner)?)
            && Value::Int(image.position) == *position
            && Arc::ptr_eq(&image.source, compiled_reference(refs, source)?)
            && {
                let expected = references_of(fields_list, refs)?;
                image.fields.len() == expected.len()
                    && image
                        .fields
                        .iter()
                        .zip(&expected)
                        .all(|(a, b)| Arc::ptr_eq(a, b))
            }
            && {
                let expected = references_of(outputs_list, refs)?;
                image.outputs.len() == expected.len()
                    && image
                        .outputs
                        .iter()
                        .zip(&expected)
                        .all(|(a, b)| Arc::ptr_eq(a, b))
            }
            && Value::Tuple(image.layout.clone()) == *layout
            && matches!(position, Value::Int(_))
            && fields_list.len() == outputs_list.len()
            && !fields_list.is_empty()
            && layout_items.len() == 5
            && matches!(layout_items[0], Value::Str(_))
            && matches!(&layout_items[1], Value::Tuple(items) if items.len() == fields_list.len())
            && Value::Tuple(layout_items[3..].to_vec())
                == Value::Tuple(vec![Value::Int(1), Value::None])
            && match source_record {
                Some(r) => {
                    let logical = r.get("logical")?;
                    logical.is_pair("collection", "non_null")
                        || logical.is_pair("collection", "nullable")
                }
                None => false,
            }
            && match source_operation {
                Some(o) if o.get("operator")?.is_pair("collect", "collect") => Arc::ptr_eq(
                    &image.collect,
                    compiled_reference(refs, &Value::Address(o.address.clone()))?,
                ),
                _ => false,
            }
            && joins.len() == 1
            && match right {
                Some(right) => {
                    *right.get("producer")? == address
                        && *right.get("ordinal")? == Value::Int(1)
                        && *right.get("ports")? == Value::Tuple(outputs_list.to_vec())
                }
                None => false,
            }
            && internal.len() == 1
            && {
                let join = joins[0];
                let ports = compiled_record(
                    records,
                    compiled_index(compiled_items(join.get("inputs")?)?, 0)?,
                )?
                .get("ports")?;
                let index = compiled_items(ports)?
                    .iter()
                    .position(|p| p == source)
                    .ok_or(SchemaError::Python("ValueError"))?;
                Value::Address(internal[0].address.clone())
                    == *compiled_index(compiled_items(join.get("outputs")?)?, index as i64)?
            }
            && {
                let mut all = true;
                for (field, output) in fields_list.iter().zip(outputs_list) {
                    let output_record = compiled_record(records, output)?;
                    if !(*compiled_record(records, field)?.get("source")? == address
                        && *output_record.get("owner")? == address
                        && output_record.get("source")? == field)
                    {
                        all = false;
                        break;
                    }
                }
                all
            };
        need(ok, "PLAN_UNNEST")?;
    }
    Ok(())
}

/// py: `_project/project_sql_plan_verification.py:7787`
/// The complete plan check, once for a plan.
///
/// # Errors
/// As [`_verify_compiled_sql_plan`].
pub fn verify_compiled_sql_plan(
    port: &dyn pietto_project_core::ports::CompletionPort,
    plan: &Arc<crate::_project::project_sql_plan::CompiledSQLPlan>,
) -> CompiledResult<Arc<CompiledSQLPlanVerification>> {
    (plan.proven).once(
        "project_sql_plan_verification._verify_compiled_sql_plan",
        || _verify_compiled_sql_plan(port, plan).map(|_| ()),
    )?;
    Ok(Arc::new(CompiledSQLPlanVerification {
        plan: plan.clone(),
        completed: plan.ir.completed.clone(),
        selected_owner: plan.ir.selected.owner.clone(),
    }))
}

/// One expected proof: kind, boundary joins, retained roots and child grounds.
struct MatchGround {
    kind: pietto_project_core::_project::project_single_match::ProjectSingleMatchProofKind,
    joins: Vec<pietto_project_base::_project::project_compiled_schema::Value>,
    roots: Vec<pietto_project_core::_project::project_single_match::CompiledSingleMatchRoot>,
    children: Vec<MatchGround>,
}

/// py: `_project/project_sql_plan_verification.py:7793`
/// Check request multiplicity, current proof grounds and every proof image.
///
/// # Errors
/// `CompiledError("COMPILED_PLAN_MATCH…"/"…PROOF…")`, or where Python's record reads raise.
pub fn _verify_compiled_match_inventory(
    plan: &Arc<crate::_project::project_sql_plan::CompiledSQLPlan>,
) -> CompiledResult<()> {
    use pietto_project_base::_project::project_compiled_schema::{
        Address, SchemaError, Value, predicate_calls, predicate_equalities, selected_relations,
    };
    use pietto_project_base::moved::_project::project_compiled_verification::need;
    use pietto_project_core::_project::project_join_conditions::resolved_matching_keys;
    use pietto_project_core::_project::project_single_match::{
        _compiled_right_bounds, CompiledSingleMatchRoot as Root,
        ProjectSingleMatchProofKind as Kind, ProjectSingleMatchScope as Scope,
        ProjectSingleMatchState as State,
    };
    use std::collections::HashMap;

    let (ir, refs) = (&plan.ir, &plan.references);
    let records = &ir.completed.root.records;
    let shared = |record: &pietto_project_base::_project::project_compiled_schema::Record| {
        records
            .get(&record.address)
            .cloned()
            .ok_or(SchemaError::Python("KeyError"))
    };
    let mut operators: HashMap<
        &Address,
        &Arc<pietto_qbir::_project::project_query_block_ir::CompiledIROperator>,
    > = HashMap::new();
    for operator in &ir.operators {
        operators.insert(&operator.record.address, operator);
    }
    let mut ordered = Vec::new();
    for (index, request) in ir.completed.single_match_requests.iter().enumerate() {
        match request.r#use.get("position")? {
            Value::Int(key) => ordered.push((*key, index, request)),
            _ => return Err(SchemaError::Python("TypeError")),
        }
    }
    ordered.sort_by_key(|(key, index, _)| (*key, *index));
    need(
        plan.all_single_matches.len() == ordered.len(),
        "PLAN_MATCH_INVENTORY",
    )?;
    let in_classes = |keys: &[Arc<pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputCandidateKey>],
                      right: &pietto_project_core::_project::project_ir_relational_properties::ProjectIROutputRelationalProperties,
                      positions: &[Value]| {
        resolved_matching_keys(
            keys,
            &right
                .value_classes
                .iter()
                .filter(|c| c.members.iter().any(|m| positions.contains(&Value::Int(m.field_position))))
                .cloned()
                .collect::<Vec<_>>(),
        )
    };
    let boundary_grounds = |address: &Value| -> CompiledResult<Vec<MatchGround>> {
        let record = compiled_record(records, address)?;
        let uses = compiled_items(record.get("inputs")?)?;
        let right_use = compiled_record(records, compiled_index(uses, 1)?)?;
        let producer = right_use.get("producer")?;
        let right = &producer
            .address()
            .and_then(|a| operators.get(a))
            .ok_or(SchemaError::Python("KeyError"))?
            .properties
            .relational;
        // The keys of the right input, as `key_matches` reaches them (PL.61 (1)).
        let right_keys = right.keys.clone();
        let mut grounds = Vec::new();
        let declared = record.get("equalities")?;
        if !compiled_items(declared)?.is_empty() {
            let mut positions = Vec::new();
            for a in compiled_items(declared)? {
                let right_read =
                    compiled_record(records, compiled_record(records, a)?.get("right")?)?;
                positions.push(
                    compiled_record(records, right_read.get("port")?)?
                        .get("ordinal")?
                        .clone(),
                );
            }
            let keys = in_classes(&right_keys, right, &positions);
            if !keys.is_empty() {
                let kind = if record.get("predicate")?.is_none() {
                    Kind::Relationship
                } else {
                    Kind::Refinement
                };
                let mut roots = vec![
                    Root::Record(record.clone()),
                    Root::Record(right_use.clone()),
                ];
                roots.extend(keys.into_iter().map(Root::Key));
                for a in compiled_items(declared)? {
                    roots.push(Root::Record(compiled_record(records, a)?.clone()));
                }
                grounds.push(MatchGround {
                    kind,
                    joins: vec![address.clone()],
                    roots,
                    children: Vec::new(),
                });
            }
        }
        let equalities = predicate_equalities(records, record)?
            .into_iter()
            .map(&shared)
            .collect::<CompiledResult<Vec<_>>>()?;
        let mut calls = Vec::new();
        for call in predicate_calls(records, record)? {
            if value_is(call.get("role")?, "on") {
                calls.push(shared(call)?);
            }
        }
        let mut positions = Vec::new();
        for equality in &equalities {
            let operands = compiled_items(equality.get("operands")?)?;
            let [first, second] = operands else {
                return Err(SchemaError::Python("ValueError"));
            };
            for (left, right_read) in [(first, second), (second, first)] {
                let (Some(l), Some(r)) = (left.address(), right_read.address()) else {
                    return Err(SchemaError::Python("AttributeError"));
                };
                if l.kind == "read"
                    && r.kind == "read"
                    && compiled_record(records, left)?.get("use")? == compiled_index(uses, 0)?
                    && compiled_record(records, right_read)?.get("use")? == compiled_index(uses, 1)?
                {
                    let port = compiled_record(
                        records,
                        compiled_record(records, right_read)?.get("port")?,
                    )?;
                    positions.push(port.get("ordinal")?.clone());
                }
            }
        }
        for key in in_classes(&right_keys, right, &positions) {
            let mut roots = vec![
                Root::Record(record.clone()),
                Root::Record(right_use.clone()),
                Root::Key(key),
            ];
            roots.extend(calls.iter().cloned().map(Root::Record));
            roots.extend(equalities.iter().cloned().map(Root::Record));
            grounds.push(MatchGround {
                kind: Kind::MatchedKey,
                joins: vec![address.clone()],
                roots,
                children: Vec::new(),
            });
        }
        let producer = producer.address().ok_or(SchemaError::Python("KeyError"))?;
        for (kind, bounds) in _compiled_right_bounds(&**ir, producer)? {
            let mut roots = vec![Root::Record(right_use.clone())];
            roots.extend(bounds.into_iter().map(Root::Record));
            grounds.push(MatchGround {
                kind,
                joins: vec![address.clone()],
                roots,
                children: Vec::new(),
            });
        }
        Ok(grounds)
    };
    let same_roots = |actual: &[Root], expected: &[Root]| {
        actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| a == b)
    };
    let mut assessments: HashMap<
        &Address,
        &Arc<pietto_project_core::_project::project_single_match::CompiledSingleMatchAssessment>,
    > = HashMap::new();
    let mut all_images: Vec<&Arc<crate::_project::project_sql_plan::CompiledSQLSingleMatchProof>> =
        Vec::new();
    for (position, (obligation, (_, _, request))) in
        plan.all_single_matches.iter().zip(&ordered).enumerate()
    {
        need(
            obligation.r#ref.kind == "single_match"
                && obligation.r#ref.position == position as i64
                && Arc::ptr_eq(&obligation.request, request),
            "PLAN_MATCH",
        )?;
        let assessment = &obligation.assessment;
        need(
            Arc::ptr_eq(&assessment.request, request),
            "PLAN_MATCH_ASSESSMENT",
        )?;
        need(
            assessments
                .get(&request.address)
                .is_none_or(|a| Arc::ptr_eq(a, assessment)),
            "PLAN_MATCH_ALIAS",
        )?;
        assessments.insert(&request.address, assessment);
        let all = compiled_items(request.r#use.get("boundaries")?)?;
        let boundaries: Vec<Value> = if request.scope == Scope::PathHop {
            let hop = request
                .hop
                .as_ref()
                .and_then(Value::tuple)
                .ok_or(SchemaError::Python("TypeError"))?;
            let Value::Int(index) = compiled_index(hop, 1)? else {
                return Err(SchemaError::Python("TypeError"));
            };
            vec![compiled_index(all, *index)?.clone()]
        } else {
            all.to_vec()
        };
        let mut pairs = Vec::new();
        for a in &boundaries {
            pairs.push(compiled_record(records, a)?.get("inputs")?.clone());
        }
        let ok = assessment.joins.len() == boundaries.len()
            && assessment
                .joins
                .iter()
                .zip(&boundaries)
                .all(|(j, b)| Value::Address(j.clone()) == *b)
            && assessment.input_pairs == pairs
            && {
                let expected = references_of(&boundaries, refs)?;
                obligation.joins.len() == expected.len()
                    && obligation
                        .joins
                        .iter()
                        .zip(&expected)
                        .all(|(a, b)| Arc::ptr_eq(a, b))
            }
            && obligation.input_pairs.len() == pairs.len()
            && {
                let mut all_same = true;
                for (actual, expected) in obligation.input_pairs.iter().zip(&pairs) {
                    let expected = references_of(compiled_items(expected)?, refs)?;
                    if !(actual.len() == expected.len()
                        && actual.iter().zip(&expected).all(|(a, b)| Arc::ptr_eq(a, b)))
                    {
                        all_same = false;
                        break;
                    }
                }
                all_same
            };
        need(ok, "PLAN_MATCH_INPUTS")?;
        let groups = boundaries
            .iter()
            .map(&boundary_grounds)
            .collect::<CompiledResult<Vec<_>>>()?;
        let grounds: Vec<MatchGround> = if request.scope == Scope::WholePath {
            if groups.iter().all(|g| !g.is_empty()) {
                let mut roots: Vec<Root> = request.path.iter().cloned().map(Root::Record).collect();
                for a in &boundaries {
                    roots.push(Root::Record(compiled_record(records, a)?.clone()));
                }
                vec![MatchGround {
                    kind: Kind::WholePath,
                    joins: boundaries.clone(),
                    roots,
                    children: groups.into_iter().flatten().collect(),
                }]
            } else {
                Vec::new()
            }
        } else {
            groups
                .into_iter()
                .next()
                .ok_or(SchemaError::Python("IndexError"))?
        };
        need(
            assessment.proofs.len() == grounds.len()
                && assessment.state
                    == if grounds.is_empty() {
                        State::LegalUnproved
                    } else {
                        State::Proved
                    }
                && obligation.downstream_enforcement_required == grounds.is_empty(),
            "PLAN_MATCH_STATE",
        )?;
        type Pending<'g> = (
            &'g Arc<pietto_project_core::_project::project_single_match::CompiledSingleMatchProof>,
            &'g MatchGround,
            Option<&'g Arc<pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference>>,
        );
        let mut pending: Vec<Pending> = assessment
            .proofs
            .iter()
            .zip(&grounds)
            .rev()
            .map(|(p, g)| (p, g, None))
            .collect();
        let mut top_refs = Vec::new();
        while let Some((proof, ground, parent)) = pending.pop() {
            need(
                proof.kind == ground.kind
                    && proof.boundaries.len() == ground.joins.len()
                    && proof
                        .boundaries
                        .iter()
                        .zip(&ground.joins)
                        .all(|(a, b)| Value::Address(a.clone()) == *b)
                    && same_roots(&proof.roots, &ground.roots)
                    && proof.children.len() == ground.children.len(),
                "PLAN_PROOF_GROUNDS",
            )?;
            let index = all_images.len();
            need(
                index < plan.all_single_match_proofs.len(),
                "PLAN_PROOF_INVENTORY",
            )?;
            let image = &plan.all_single_match_proofs[index];
            need(
                image.r#ref.kind == "single_match_proof"
                    && image.r#ref.position == index as i64
                    && Arc::ptr_eq(&image.obligation, &obligation.r#ref)
                    && match (&image.parent, parent) {
                        (None, None) => true,
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        _ => false,
                    }
                    && Arc::ptr_eq(&image.source, proof)
                    && {
                        let expected = references_of(&ground.joins, refs)?;
                        image.joins.len() == expected.len()
                            && image
                                .joins
                                .iter()
                                .zip(&expected)
                                .all(|(a, b)| Arc::ptr_eq(a, b))
                    },
                "PLAN_PROOF_IMAGE",
            )?;
            all_images.push(image);
            if parent.is_none() {
                top_refs.push(image.r#ref.clone());
            }
            pending.extend(
                proof
                    .children
                    .iter()
                    .zip(&ground.children)
                    .rev()
                    .map(|(child, expected)| (child, expected, Some(&image.r#ref))),
            );
        }
        need(
            same_references(&obligation.proofs, &top_refs),
            "PLAN_MATCH_PROOFS",
        )?;
    }
    need(
        all_images.len() == plan.all_single_match_proofs.len(),
        "PLAN_PROOF_INVENTORY",
    )?;
    for image in &all_images {
        let children: Vec<_> = all_images
            .iter()
            .filter(|child| {
                child
                    .parent
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(p, &image.r#ref))
            })
            .map(|child| child.r#ref.clone())
            .collect();
        need(
            same_references(&image.children, &children),
            "PLAN_PROOF_CHILDREN",
        )?;
    }
    let query = Value::Address(ir.completed.root.description.query.clone());
    let active = selected_relations(records, compiled_record(records, &query)?)?;
    let selected_by = |joins: &[Arc<
        pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference,
    >]| {
        joins
            .iter()
            .any(|j| active.contains(&Value::Address(Address::new(&j.kind, j.position))))
    };
    let selected: Vec<_> = plan
        .all_single_matches
        .iter()
        .filter(|o| selected_by(&o.joins))
        .collect();
    let proof_selection: Vec<_> = plan
        .all_single_match_proofs
        .iter()
        .filter(|p| selected_by(&p.joins))
        .collect();
    need(
        plan.single_matches.len() == selected.len()
            && plan
                .single_matches
                .iter()
                .zip(&selected)
                .all(|(a, b)| Arc::ptr_eq(a, b))
            && plan.single_match_proofs.len() == proof_selection.len()
            && plan
                .single_match_proofs
                .iter()
                .zip(&proof_selection)
                .all(|(a, b)| Arc::ptr_eq(a, b)),
        "PLAN_SELECTED_OBLIGATIONS",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_zip2_raises_like_python() {
        assert!(strict_zip2(2, 2).is_ok());
        let longer = strict_zip2(1, 2).unwrap_err();
        assert_eq!(longer.class, "ValueError");
        assert_eq!(longer.message, "zip() argument 2 is longer than argument 1");
        let shorter = strict_zip2(2, 1).unwrap_err();
        assert_eq!(
            shorter.message,
            "zip() argument 2 is shorter than argument 1"
        );
    }

    #[test]
    fn window_of_clamps_like_a_python_slice() {
        let values = [1, 2, 3];
        assert_eq!(window_of(&values, 1, 2), &[2, 3]);
        assert_eq!(window_of(&values, 2, 5), &[3]);
        assert!(window_of(&values, 7, 2).is_empty());
        assert!(window_of(&values, usize::MAX, 2).is_empty());
    }

    #[test]
    fn py_index_follows_python_indexing() {
        let values = [10, 20, 30];
        assert_eq!(py_index(&values, 0).ok(), Some(&10));
        assert_eq!(py_index(&values, -1).ok(), Some(&30));
        assert_eq!(
            py_index(&values, 3).map_err(|e| e.class).err(),
            Some("IndexError")
        );
        assert_eq!(
            py_index(&values, -4).map_err(|e| e.class).err(),
            Some("IndexError")
        );
    }

    #[test]
    fn same_option_is_identity() {
        let (a, b) = (Arc::new(1), Arc::new(1));
        assert!(same_option::<i32>(&None, &None));
        assert!(same_option(&Some(a.clone()), &Some(a.clone())));
        assert!(!same_option(&Some(a.clone()), &Some(b)));
        assert!(!same_option(&Some(a), &None));
    }
}
