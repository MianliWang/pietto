//! Mirror of `pietto._project.project_sql_plan_verification` (`src/pietto/_project/project_sql_plan_verification.py`, 8048 lines; Pietto 191f0eed).
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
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
        project_sql_plan_aggregation as aggregation, project_sql_plan_literals as literals,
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
        E::Witness2(w) => origins::set_witness_id(w),
        E::Witness3(w) => origins::values_witness_id(w),
        E::Witness4(w) => origins::result_witness_id(w),
        E::Witness5(w) => origins::window_witness_id(w),
        E::Qualify(q) => qualify(q),
        E::Witness6(w) => origins::aggregate_witness_id(w),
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
        E::ProjectSQLJoinWitness(w) => origins::join_witness_id(w),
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

pietto_project_core::project_str_enum! {
    /// py: `_project/project_sql_plan_verification.py:236`
    ProjectSQLPlanVerificationIssue {
        /// `LITERAL_TRANSPORT`
        LiteralTransport = "literal_transport",
        /// `QUERY_PARAMETERS`
        QueryParameters = "query_parameters",
        /// `NON_CONCRETE`
        NonConcrete = "non_concrete",
        /// `ROOT_CONTINUITY`
        RootContinuity = "root_continuity",
        /// `UNSUPPORTED_SHAPE`
        UnsupportedShape = "unsupported_shape",
        /// `STRUCTURE`
        Structure = "structure",
        /// `PORTS_AND_PROJECTIONS`
        PortsAndProjections = "ports_and_projections",
        /// `ORIGINS`
        Origins = "origins",
        /// `DEMANDS`
        Demands = "demands",
        /// `SYMBOLS`
        Symbols = "symbols",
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
    for (source, demand) in bindings.sources.iter().zip(&mut demands) {
        let owner = source.source.owner();
        expected.push(spec(
            id(demand),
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
pyvalue::identity_eq!(ProjectSQLBindingVerification);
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
                        let qualify = window_view.as_ref().and_then(|view| view.qualify.as_ref());
                        let expected_effects = match (qualify, &aggregate) {
                            (Some(qualify), _) if kind == Stage::Qualify => {
                                windows::qualify_effects(qualify)?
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

mod rows;
pub use rows::{_SiteInputs, _row_expressions, _row_origins_and_demands, _row_symbols};

mod origins;
pub use origins::{
    _aggregate_origins_and_demands, _join_origins_and_demands, _literal_origins_and_demands,
    _nested_origins_and_demands, _result_origins_and_demands, _set_origins_and_demands,
    _values_origins_and_demands, _window_origins_and_demands,
};
use origins::{at, demand_id, filter_site};

mod results;
pub use results::{
    _equivalence_links, _order_input_linkage, _result_structure, _supplied_strict_proof,
};

mod relations;
use relations::_decimal_follows;
pub use relations::{
    _collected_field, _nested_exports, _nested_structure, _set_structure, _set_type_evidence,
    _table_function_body, _unnest_structure, _values_structure,
};

mod literals;
use literals::same_option;
pub use literals::{
    _literal_schema, _numeric_reason, _query_parameters, verify_fixed_literal_envelope,
};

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
pyvalue::identity_eq!(ProjectSQLPlanVerification);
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

mod compiled;
pub use compiled::{
    _verify_compiled_collects, _verify_compiled_match_inventory, _verify_compiled_sql_plan,
    _verify_compiled_unnests, CompiledSQLPlanVerification, verify_compiled_sql_plan,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_zip2_raises_like_python() {
        assert!(strict_zip2(2, 2).is_ok());
        for (first, second, comparison) in [(1, 2, "longer"), (2, 1, "shorter")] {
            assert_eq!(
                strict_zip2(first, second).map_err(|error| (error.class, error.message)),
                Err((
                    "ValueError",
                    format!("zip() argument 2 is {comparison} than argument 1"),
                )),
            );
        }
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
